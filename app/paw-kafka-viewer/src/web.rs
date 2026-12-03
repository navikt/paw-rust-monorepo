use std::convert::Infallible;
use std::time::Instant;

use axum::{
    Form, Router,
    body::Body,
    extract::{Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{Html, Response},
    routing::{get, post},
};
use futures::{StreamExt, stream};
use serde::Deserialize;
use tokio::sync::mpsc;

use crate::{
    ViewerState, html as vis,
    kafka_les::{Filter, Hendelse, Partisjonsvalg, Søk, start_sok, unike_topics},
};

pub fn routes(state: ViewerState) -> Router {
    Router::new()
        .route("/", get(forside).post(skjema))
        .route("/sok", post(søk))
        .route("/tema", post(lagre_tema))
        .route("/static/app.css", get(css))
        .route("/static/tema.js", get(js))
        .with_state(state)
}

#[derive(Clone, Debug)]
pub struct Søkeparam {
    pub topics: Vec<String>,
    pub partisjon: String,
    pub partisjon_modus: String,
    pub fra_offset: String,
    pub maks_treff: String,
    pub modus: String,
    pub trace_id: String,
    pub regex: String,
}

impl Default for Søkeparam {
    fn default() -> Self {
        Self {
            topics: Vec::new(),
            partisjon: "0".into(),
            partisjon_modus: "en".into(),
            fra_offset: "0".into(),
            maks_treff: "100".into(),
            modus: "antall".into(),
            trace_id: String::new(),
            regex: String::new(),
        }
    }
}

impl Søkeparam {
    fn fra_skjema(body: &str) -> Result<Self, StatusCode> {
        let mut param = Self::default();
        for (nokkel, verdi) in decode_query(body)? {
            match nokkel.as_str() {
                "topic" => param.topics.push(verdi),
                "partisjon" => param.partisjon = verdi,
                "partisjon_modus" => param.partisjon_modus = verdi,
                "fra_offset" => param.fra_offset = verdi,
                "maks_treff" => param.maks_treff = verdi,
                "modus" => param.modus = verdi,
                "trace_id" => param.trace_id = verdi,
                "regex" => param.regex = verdi,
                _ => {}
            }
        }
        Ok(param)
    }
}

async fn forside(State(state): State<ViewerState>, headers: HeaderMap) -> Html<String> {
    Html(vis::side(
        &state.gyldige_topics,
        &Søkeparam::default(),
        tema(&headers),
    ))
}

/// Viser skjemaet med innsendte verdier uten å søke. Brukes av «Avbryt».
async fn skjema(
    State(state): State<ViewerState>,
    headers: HeaderMap,
    body: String,
) -> Result<Html<String>, StatusCode> {
    let param = normaliser_partisjon(Søkeparam::fra_skjema(&body)?)?;
    Ok(Html(vis::side(
        &state.gyldige_topics,
        &param,
        tema(&headers),
    )))
}

const MAKS_REGEX_LENGDE: usize = 1000;
const REGEX_STØRRELSE: usize = 1 << 20;

fn sjekk_topic(gyldige: &[String], topic: &str) -> Result<(), StatusCode> {
    gyldige
        .iter()
        .any(|t| t == topic)
        .then_some(())
        .ok_or(StatusCode::BAD_REQUEST)
}

fn sjekk_trace_id(trace_id: &str) -> Result<(), StatusCode> {
    (trace_id.len() == 32
        && trace_id
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
    .then_some(())
    .ok_or(StatusCode::BAD_REQUEST)
}

fn sjekk_tall(partisjon: i32, fra_offset: i64, maks_treff: usize) -> Result<(), StatusCode> {
    (partisjon >= 0 && fra_offset >= 0 && maks_treff > 0)
        .then_some(())
        .ok_or(StatusCode::BAD_REQUEST)
}

fn partisjonsvalg(param: &Søkeparam) -> Result<Partisjonsvalg, StatusCode> {
    match param.partisjon_modus.as_str() {
        "en" => {
            if param.partisjon == "alle" {
                return Ok(Partisjonsvalg::Alle);
            }
            let partisjon = tall(&param.partisjon)?;
            (partisjon >= 0)
                .then_some(Partisjonsvalg::En(partisjon))
                .ok_or(StatusCode::BAD_REQUEST)
        }
        "alle" => Ok(Partisjonsvalg::Alle),
        _ => Err(StatusCode::BAD_REQUEST),
    }
}

fn normaliser_partisjon(mut param: Søkeparam) -> Result<Søkeparam, StatusCode> {
    match partisjonsvalg(&param)? {
        Partisjonsvalg::En(partisjon) => {
            param.partisjon = partisjon.to_string();
            param.partisjon_modus = "en".into();
        }
        Partisjonsvalg::Alle => {
            param.partisjon = "0".into();
            param.partisjon_modus = "alle".into();
        }
    }
    Ok(param)
}

fn skannet_i_hendelse(hendelse: &Hendelse) -> u64 {
    match hendelse {
        Hendelse::Ferdig { skannet, .. } | Hendelse::Feil { skannet, .. } => *skannet,
        Hendelse::Fremdrift { .. } | Hendelse::Treff(_) => 0,
    }
}

pub(crate) fn bygg_regex(mønster: &str) -> Result<regex::Regex, StatusCode> {
    if mønster.is_empty() || mønster.len() > MAKS_REGEX_LENGDE {
        return Err(StatusCode::BAD_REQUEST);
    }
    regex::RegexBuilder::new(mønster)
        .size_limit(REGEX_STØRRELSE)
        .dfa_size_limit(REGEX_STØRRELSE)
        .build()
        .map_err(|_| StatusCode::BAD_REQUEST)
}

fn tall<T: std::str::FromStr>(verdi: &str) -> Result<T, StatusCode> {
    verdi.trim().parse().map_err(|_| StatusCode::BAD_REQUEST)
}

async fn søk(
    State(state): State<ViewerState>,
    headers: HeaderMap,
    body: String,
) -> Result<Response, StatusCode> {
    let param = normaliser_partisjon(Søkeparam::fra_skjema(&body)?)?;
    let partisjon = partisjonsvalg(&param)?;
    let fra_offset: i64 = tall(&param.fra_offset)?;
    let maks_treff: usize = tall(&param.maks_treff)?;
    sjekk_tall(
        partisjon.as_partisjon().unwrap_or(0),
        fra_offset,
        maks_treff,
    )?;
    if param.topics.is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    for topic in &param.topics {
        sjekk_topic(&state.gyldige_topics, topic)?;
    }
    let filter = match param.modus.as_str() {
        "antall" => Filter::Alle,
        "trace" => {
            sjekk_trace_id(&param.trace_id)?;
            Filter::TraceId(param.trace_id.clone())
        }
        "regex" => Filter::Regex(bygg_regex(&param.regex)?),
        _ => return Err(StatusCode::BAD_REQUEST),
    };
    let mut param = param;
    param.topics = unike_topics(param.topics);
    let prefix = vis::side_start(&state.gyldige_topics, &param, tema(&headers));
    let (tx, rx) = mpsc::channel(24);
    let start = Instant::now();
    let topics = param.topics.clone();
    let sok = Søk {
        topics: param.topics,
        partisjon,
        fra_offset,
        maks_treff,
        filter,
    };
    let mut hendelser = start_sok(sok, state.kafka_config, state.avro, state.semaphore);
    tokio::spawn(async move {
        let mut records = Vec::new();
        let mut totalt_skannet = 0;
        let mut ufullstendig = false;
        loop {
            let hendelse = tokio::select! {
                _ = tx.closed() => return,
                event = hendelser.recv() => event,
            };
            let Some(hendelse) = hendelse else {
                break;
            };
            totalt_skannet += skannet_i_hendelse(&hendelse);
            let (indeks, partisjon, status_indeks, hendelse) = match hendelse {
                Hendelse::Treff(record) => {
                    records.push(record);
                    continue;
                }
                event @ Hendelse::Ferdig {
                    indeks,
                    partisjon,
                    status_indeks,
                    ..
                } => (indeks, partisjon, status_indeks, event),
                event @ Hendelse::Feil {
                    indeks,
                    partisjon,
                    status_indeks,
                    ..
                } => {
                    ufullstendig = true;
                    (indeks, partisjon, status_indeks, event)
                }
                event @ Hendelse::Fremdrift {
                    indeks,
                    partisjon,
                    status_indeks,
                    ..
                } => (indeks, partisjon, status_indeks, event),
            };
            let navn = topics.get(indeks).map_or("", String::as_str);
            if tx
                .send(vis::status(
                    status_indeks,
                    navn,
                    partisjon,
                    fra_offset,
                    hendelse,
                ))
                .await
                .is_err()
            {
                return;
            }
        }
        let oppsummering = vis::oppsummering(
            start.elapsed(),
            totalt_skannet,
            records.len() as u64,
            ufullstendig,
        );
        let _ = tx.send(oppsummering + &vis::sortert_treff(records)).await;
    });
    Ok(stream_response(prefix, rx))
}

fn stream_response(prefix: String, events: mpsc::Receiver<String>) -> Response {
    let stream = stream::once(async move { Ok::<_, Infallible>(prefix) })
        .chain(stream::unfold(events, |mut receiver| async move {
            receiver
                .recv()
                .await
                .map(|fragment| (Ok::<_, Infallible>(fragment), receiver))
        }))
        .chain(stream::once(async {
            Ok::<_, Infallible>(vis::sideslutt().into())
        }));
    Response::builder()
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .body(Body::from_stream(stream))
        .expect("gyldig HTML-respons")
}

async fn js() -> impl axum::response::IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        vis::TEMA_JS,
    )
}

#[derive(Deserialize)]
struct CssParam {
    status_indeks: Option<usize>,
}

async fn css(Query(param): Query<CssParam>) -> impl axum::response::IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
        param
            .status_indeks
            .map_or_else(|| vis::css().to_owned(), vis::status_css),
    )
}

fn decode_query(query: &str) -> Result<Vec<(String, String)>, StatusCode> {
    query
        .split('&')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let (key, value) = part.split_once('=').unwrap_or((part, ""));
            Ok((url_decode(key)?, url_decode(value)?))
        })
        .collect()
}

fn url_decode(value: &str) -> Result<String, StatusCode> {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                decoded.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let high = hex(bytes[index + 1]).ok_or(StatusCode::BAD_REQUEST)?;
                let low = hex(bytes[index + 2]).ok_or(StatusCode::BAD_REQUEST)?;
                decoded.push((high << 4) | low);
                index += 3;
            }
            b'%' => return Err(StatusCode::BAD_REQUEST),
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(decoded).map_err(|_| StatusCode::BAD_REQUEST)
}

fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn leverer_fremdriftsregler_som_eksternt_stylesheet() {
        use axum::response::IntoResponse;

        for (uri, forventet) in [
            ("/static/app.css", vis::css().to_owned()),
            ("/static/app.css?status_indeks=70", vis::status_css(70)),
        ] {
            let query = Query::<CssParam>::try_from_uri(&uri.parse().unwrap()).unwrap();
            let response = css(query).await.into_response();
            assert_eq!(
                response.headers()[header::CONTENT_TYPE],
                "text/css; charset=utf-8"
            );
            let body = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap();
            assert_eq!(body.as_ref(), forventet.as_bytes());
        }

        for verdi in ["-1", "abc", "70%7Dbody%7Bdisplay:none"] {
            let uri = format!("/static/app.css?status_indeks={verdi}")
                .parse()
                .unwrap();
            assert!(Query::<CssParam>::try_from_uri(&uri).is_err());
        }
    }

    #[test]
    fn avviser_ugyldig_input() {
        let gyldige = vec!["paw.a-v1".to_string()];
        assert!(sjekk_topic(&gyldige, "paw.b-v1").is_err());
        assert!(sjekk_trace_id("ABCDEF0123456789abcdef0123456789").is_err());
        assert!(sjekk_trace_id("abcdef0123456789abcdef0123456789").is_ok());
        assert!(bygg_regex(&"a".repeat(1001)).is_err());
    }

    #[test]
    fn leser_sokeparametre_fra_skjema() {
        let param =
            Søkeparam::fra_skjema("topic=paw+one&topic=paw%2Etwo&trace_id=abc%20123").unwrap();

        assert_eq!(param.topics, ["paw one", "paw.two"]);
        assert_eq!(param.trace_id, "abc 123");
        assert_eq!(param.partisjon, "0");
        assert_eq!(param.partisjon_modus, "en");
        assert_eq!(param.fra_offset, "0");
        assert_eq!(param.maks_treff, "100");
        assert_eq!(param.modus, "antall");
        assert_eq!(param.regex, "");
    }

    #[test]
    fn leser_tall_alle_og_avviser_ugyldig_partisjon() {
        for (value, expected) in [("0", Partisjonsvalg::En(0)), ("12", Partisjonsvalg::En(12))] {
            let param = Søkeparam::fra_skjema(&format!("partisjon={value}")).unwrap();
            assert_eq!(partisjonsvalg(&param).unwrap(), expected);
        }
        let all = Søkeparam::fra_skjema("partisjon_modus=alle&partisjon=0").unwrap();
        assert_eq!(partisjonsvalg(&all).unwrap(), Partisjonsvalg::Alle);
        let legacy_all = Søkeparam::fra_skjema("partisjon=alle").unwrap();
        assert_eq!(partisjonsvalg(&legacy_all).unwrap(), Partisjonsvalg::Alle);
        for invalid in ["-1", "abc", "2147483648"] {
            let param = Søkeparam::fra_skjema(&format!("partisjon={invalid}")).unwrap();
            assert_eq!(partisjonsvalg(&param), Err(StatusCode::BAD_REQUEST));
        }
    }

    #[test]
    fn normaliserer_alle_for_sok_og_avbryt_og_avviser_ukjent_modus() {
        let legacy =
            normaliser_partisjon(Søkeparam::fra_skjema("partisjon=alle").unwrap()).unwrap();
        assert_eq!(legacy.partisjon_modus, "alle");
        assert_eq!(legacy.partisjon, "0");

        let empty_number =
            normaliser_partisjon(Søkeparam::fra_skjema("partisjon_modus=alle&partisjon=").unwrap())
                .unwrap();
        assert_eq!(empty_number.partisjon_modus, "alle");
        assert_eq!(empty_number.partisjon, "0");

        for invalid in ["partisjon_modus=ukjent", "partisjon=ALLE"] {
            let param = Søkeparam::fra_skjema(invalid).unwrap();
            assert!(matches!(
                normaliser_partisjon(param),
                Err(StatusCode::BAD_REQUEST)
            ));
        }
    }

    #[test]
    fn summerer_skannede_meldinger_fra_feilede_partisjoner() {
        let event = Hendelse::Feil {
            indeks: 0,
            partisjon: Some(2),
            status_indeks: 0,
            skannet: 7,
            årsak: crate::kafka_les::Feilårsak::Lesing,
        };
        assert_eq!(skannet_i_hendelse(&event), 7);
    }
}

fn tema(headers: &HeaderMap) -> vis::Tema {
    vis::Tema::fra_cookie_header(headers.get(header::COOKIE).and_then(|v| v.to_str().ok()))
}

#[derive(Deserialize)]
struct TemaSkjema {
    tema: vis::Tema,
}

async fn lagre_tema(
    skjema: Result<Form<TemaSkjema>, axum::extract::rejection::FormRejection>,
) -> Result<Response, StatusCode> {
    let Form(TemaSkjema { tema }) = skjema.map_err(|_| StatusCode::BAD_REQUEST)?;
    let cookie = format!(
        "tema={}; Path=/; Max-Age=31536000; SameSite=Lax; HttpOnly; Secure",
        tema.as_str()
    );
    Response::builder()
        .status(StatusCode::SEE_OTHER)
        .header(header::LOCATION, "/")
        .header(header::SET_COOKIE, cookie)
        .body(Body::empty())
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}
