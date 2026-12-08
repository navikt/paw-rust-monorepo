use std::convert::Infallible;
use std::time::Instant;

use axum::{
    Form, Router,
    body::Body,
    extract::{Query, RawQuery, State},
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};
use futures::{StreamExt, stream};
use serde::Deserialize;
use tokio::sync::mpsc;

use crate::{
    ViewerState, html as vis,
    kafka_les::{
        Filter, Hendelse, Partisjonsvalg, Startpunkt, Søk, hent_offsets, start_sok, unike_topics,
    },
};

pub fn routes(state: ViewerState) -> Router {
    Router::new()
        .route("/", get(forside).post(skjema))
        .route("/sok", post(søk))
        .route("/offset", post(vis_offset))
        .route("/trace", get(trace_lenke))
        .route("/tema", post(lagre_tema))
        .route("/static/app.css", get(css))
        .route("/static/tema.js", get(js))
        .route("/static/historikk.js", get(historikk_js))
        .with_state(state)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Offsetkolonne {
    Vis,
    #[default]
    Skjult,
}

impl Offsetkolonne {
    pub fn query(self) -> &'static str {
        match self {
            Self::Vis => "?offsets=vis",
            Self::Skjult => "",
        }
    }
}

#[derive(Debug, Default, Deserialize)]
struct Visningsparam {
    #[serde(default)]
    offsets: Offsetkolonne,
}

#[derive(Clone, Debug)]
pub struct Søkeparam {
    pub topics: Vec<String>,
    pub partisjon: String,
    pub partisjon_modus: String,
    pub startpunkt: String,
    pub fra_offset: String,
    pub maks_treff: String,
    pub modus: String,
    pub trace_id: String,
    pub regex: String,
    pub offsetkolonne: Offsetkolonne,
}

impl Default for Søkeparam {
    fn default() -> Self {
        Self {
            topics: Vec::new(),
            partisjon: "0".into(),
            partisjon_modus: "en".into(),
            startpunkt: "offset".into(),
            fra_offset: "0".into(),
            maks_treff: "100".into(),
            modus: "antall".into(),
            trace_id: String::new(),
            regex: String::new(),
            offsetkolonne: Offsetkolonne::Skjult,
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
                "startpunkt" => param.startpunkt = verdi,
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

async fn forside(
    State(state): State<ViewerState>,
    Query(visning): Query<Visningsparam>,
    headers: HeaderMap,
) -> Html<String> {
    let param = Søkeparam {
        offsetkolonne: visning.offsets,
        ..Søkeparam::default()
    };
    Html(vis::side(&state.gyldige_topics, &param, tema(&headers)))
}

/// Viser skjemaet med innsendte verdier uten å søke. Brukes av «Avbryt».
async fn skjema(
    State(state): State<ViewerState>,
    Query(visning): Query<Visningsparam>,
    headers: HeaderMap,
    body: String,
) -> Result<Html<String>, StatusCode> {
    let mut param = normaliser_partisjon(Søkeparam::fra_skjema(&body)?)?;
    param.offsetkolonne = visning.offsets;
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

fn sjekk_tall(partisjon: i32, maks_treff: usize) -> Result<(), StatusCode> {
    (partisjon >= 0 && maks_treff > 0)
        .then_some(())
        .ok_or(StatusCode::BAD_REQUEST)
}

fn startpunkt(param: &Søkeparam, maks_treff: usize) -> Result<Startpunkt, StatusCode> {
    match param.startpunkt.as_str() {
        "offset" => {
            let fra_offset: i64 = tall(&param.fra_offset)?;
            (fra_offset >= 0)
                .then_some(Startpunkt::Offset(fra_offset))
                .ok_or(StatusCode::BAD_REQUEST)
        }
        "slutten" => u64::try_from(maks_treff)
            .map(Startpunkt::Slutten)
            .map_err(|_| StatusCode::BAD_REQUEST),
        _ => Err(StatusCode::BAD_REQUEST),
    }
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
    Query(visning): Query<Visningsparam>,
    headers: HeaderMap,
    body: String,
) -> Result<Response, StatusCode> {
    let mut param = Søkeparam::fra_skjema(&body)?;
    param.offsetkolonne = visning.offsets;
    kjør_søk(state, &headers, param).await
}

const OFFSET_VARSEL: &str = "Velg minst ett topic for å vise offset.";

async fn vis_offset(
    State(state): State<ViewerState>,
    headers: HeaderMap,
    body: String,
) -> Result<Html<String>, StatusCode> {
    let mut param = normaliser_partisjon(Søkeparam::fra_skjema(&body)?)?;
    param.offsetkolonne = Offsetkolonne::Vis;
    for topic in &param.topics {
        sjekk_topic(&state.gyldige_topics, topic)?;
    }
    param.topics = unike_topics(param.topics);
    if param.topics.is_empty() {
        return Ok(Html(vis::side_med_varsel(
            &state.gyldige_topics,
            &param,
            tema(&headers),
            Some(OFFSET_VARSEL),
            None,
        )));
    }
    let offsets = hent_offsets(
        param.topics.clone(),
        state.kafka_config.clone(),
        state.semaphore.clone(),
    )
    .await;
    Ok(Html(vis::side_med_varsel(
        &state.gyldige_topics,
        &param,
        tema(&headers),
        None,
        Some(&offsets),
    )))
}

const TRACE_VARSEL: &str = "Søket startet ikke automatisk fordi lenken kom fra et annet nettsted \
     eller via innlogging. Kontroller valgene og trykk Søk.";

/// Lenke fra andre Nav-apper, for eksempel internkontroll:
/// `/trace?trace_id=…&topic=…&topic=…&partisjon=…`. Uten `partisjon` søkes
/// alle partisjoner. Søket starter bare automatisk når nettleseren oppgir at
/// lenken kom fra samme nettsted eller ble åpnet direkte. Ellers vises
/// skjemaet ferdig utfylt, slik at andre nettsteder ikke kan starte søk.
async fn trace_lenke(
    State(state): State<ViewerState>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Result<Response, StatusCode> {
    let param = trace_param(query.as_deref().unwrap_or_default(), &state.gyldige_topics)?;
    if kan_starte_automatisk(&headers) {
        return kjør_søk(state, &headers, param).await;
    }
    Ok(Html(vis::side_med_varsel(
        &state.gyldige_topics,
        &param,
        tema(&headers),
        Some(TRACE_VARSEL),
        None,
    ))
    .into_response())
}

fn trace_param(query: &str, gyldige: &[String]) -> Result<Søkeparam, StatusCode> {
    let mut param = Søkeparam {
        modus: "trace".into(),
        partisjon_modus: "alle".into(),
        ..Søkeparam::default()
    };
    for (nokkel, verdi) in decode_query(query)? {
        match nokkel.as_str() {
            "trace_id" => param.trace_id = verdi,
            "topic" => param.topics.push(verdi),
            "partisjon" => {
                param.partisjon = verdi;
                param.partisjon_modus = "en".into();
            }
            _ => return Err(StatusCode::BAD_REQUEST),
        }
    }
    sjekk_trace_id(&param.trace_id)?;
    if param.topics.is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    for topic in &param.topics {
        sjekk_topic(gyldige, topic)?;
    }
    param.topics = unike_topics(param.topics);
    normaliser_partisjon(param)
}

fn kan_starte_automatisk(headers: &HeaderMap) -> bool {
    matches!(
        headers
            .get("sec-fetch-site")
            .and_then(|verdi| verdi.to_str().ok()),
        Some("same-origin" | "same-site" | "none")
    )
}

async fn kjør_søk(
    state: ViewerState,
    headers: &HeaderMap,
    param: Søkeparam,
) -> Result<Response, StatusCode> {
    let param = normaliser_partisjon(param)?;
    let partisjon = partisjonsvalg(&param)?;
    let maks_treff: usize = tall(&param.maks_treff)?;
    sjekk_tall(partisjon.as_partisjon().unwrap_or(0), maks_treff)?;
    let startpunkt = startpunkt(&param, maks_treff)?;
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
    let offsets = match param.offsetkolonne {
        Offsetkolonne::Vis => Some(
            hent_offsets(
                param.topics.clone(),
                state.kafka_config.clone(),
                state.semaphore.clone(),
            )
            .await,
        ),
        Offsetkolonne::Skjult => None,
    };
    let prefix = vis::side_start(
        &state.gyldige_topics,
        &param,
        tema(headers),
        offsets.as_deref(),
    );
    let (tx, rx) = mpsc::channel(24);
    let start = Instant::now();
    let topics = param.topics.clone();
    let sok = Søk {
        topics: param.topics,
        partisjon,
        startpunkt,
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
                .send(vis::status(status_indeks, navn, partisjon, hendelse))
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

async fn historikk_js() -> impl axum::response::IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        vis::HISTORIKK_JS,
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

    const TRACE: &str = "0af7651916cd43dd8448eb211c80319c";

    fn topics() -> Vec<String> {
        vec!["paw.a-v1".into(), "paw.b-v1".into()]
    }

    fn headers(sec_fetch_site: Option<&'static str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        if let Some(verdi) = sec_fetch_site {
            headers.insert("sec-fetch-site", verdi.parse().unwrap());
        }
        headers
    }

    #[test]
    fn leser_tracelenke_med_kjent_partisjon_og_flere_topics() {
        let param = trace_param(
            &format!("trace_id={TRACE}&topic=paw.a-v1&topic=paw.b-v1&topic=paw.a-v1&partisjon=2"),
            &topics(),
        )
        .unwrap();
        assert_eq!(param.modus, "trace");
        assert_eq!(param.trace_id, TRACE);
        assert_eq!(param.topics, ["paw.a-v1", "paw.b-v1"]);
        assert_eq!(param.partisjon_modus, "en");
        assert_eq!(param.partisjon, "2");
        assert_eq!(partisjonsvalg(&param).unwrap(), Partisjonsvalg::En(2));
        assert_eq!(param.startpunkt, "offset");
        assert_eq!(param.fra_offset, "0");
        assert_eq!(param.maks_treff, "100");
    }

    #[test]
    fn tracelenke_uten_partisjon_soker_i_alle_partisjoner() {
        let param = trace_param(&format!("topic=paw.b-v1&trace_id={TRACE}"), &topics()).unwrap();
        assert_eq!(partisjonsvalg(&param).unwrap(), Partisjonsvalg::Alle);
        assert_eq!(param.partisjon_modus, "alle");
    }

    #[test]
    fn avviser_ugyldige_tracelenker() {
        let gyldig = format!("trace_id={TRACE}&topic=paw.a-v1");
        for query in [
            String::new(),
            "topic=paw.a-v1".into(),
            "trace_id=0AF7651916CD43DD8448EB211C80319C&topic=paw.a-v1".into(),
            "trace_id=0af7651916cd43dd&topic=paw.a-v1".into(),
            format!("trace_id={TRACE}"),
            format!("trace_id={TRACE}&topic=paw.ukjent-v1"),
            format!("{gyldig}&topic=paw.ukjent-v1"),
            format!("{gyldig}&partisjon=-1"),
            format!("{gyldig}&partisjon=abc"),
            format!("{gyldig}&modus=regex"),
            format!("{gyldig}&fra_offset=10"),
            format!("{gyldig}&topic=%ZZ"),
        ] {
            assert_eq!(
                trace_param(&query, &topics()).unwrap_err(),
                StatusCode::BAD_REQUEST,
                "{query}"
            );
        }
    }

    #[test]
    fn starter_tracesok_bare_fra_samme_nettsted_eller_direkte_navigasjon() {
        for verdi in ["same-origin", "same-site", "none"] {
            assert!(kan_starte_automatisk(&headers(Some(verdi))), "{verdi}");
        }
        for verdi in [Some("cross-site"), Some("SAME-SITE"), None] {
            assert!(!kan_starte_automatisk(&headers(verdi)), "{verdi:?}");
        }
    }

    #[tokio::test]
    async fn tracelenke_fra_annet_nettsted_viser_utfylt_skjema_uten_a_soke() {
        use schema_registry_converter::async_impl::{
            avro::AvroDecoder, schema_registry::SrSettings,
        };

        let state = ViewerState {
            kafka_config: paw_rust_base::config::read_toml_config(include_str!(
                "../config/local/kafka_config.toml"
            ))
            .unwrap(),
            gyldige_topics: std::sync::Arc::new(topics()),
            avro: std::sync::Arc::new(AvroDecoder::new(SrSettings::new(
                "http://localhost:8081".into(),
            ))),
            semaphore: std::sync::Arc::new(tokio::sync::Semaphore::new(1)),
        };
        let response = trace_lenke(
            State(state.clone()),
            headers(Some("cross-site")),
            RawQuery(Some(format!("trace_id={TRACE}&topic=paw.b-v1&partisjon=3"))),
        )
        .await
        .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let html = String::from_utf8(
            axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(html.contains("<p class=\"varsel\" role=\"status\">Søket startet ikke automatisk"));
        assert!(html.contains("value=\"trace\" checked"));
        assert!(html.contains(&format!(
            "name=\"trace_id\" pattern=\"[0-9a-f]{{32}}\" size=\"34\" value=\"{TRACE}\""
        )));
        assert!(html.contains("value=\"paw.b-v1\" checked"));
        assert!(!html.contains("value=\"paw.a-v1\" checked"));
        assert!(html.contains("value=\"en\" selected"));
        assert!(html.contains("name=\"partisjon\" type=\"number\" min=\"0\" value=\"3\""));
        assert!(html.ends_with(vis::sideslutt()));
        assert_eq!(state.semaphore.available_permits(), 1);

        assert_eq!(
            trace_lenke(
                State(state),
                headers(Some("same-site")),
                RawQuery(Some("trace_id=ugyldig&topic=paw.b-v1".into())),
            )
            .await
            .unwrap_err(),
            StatusCode::BAD_REQUEST
        );
    }

    #[tokio::test]
    async fn leverer_fremdriftsregler_som_eksternt_stylesheet() {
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
        assert_eq!(param.startpunkt, "offset");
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
    fn leser_startpunkt_og_bruker_maks_treff_fra_slutten() {
        let fra_offset = Søkeparam::fra_skjema("startpunkt=offset&fra_offset=12").unwrap();
        assert_eq!(startpunkt(&fra_offset, 5), Ok(Startpunkt::Offset(12)));

        let slutten = Søkeparam::fra_skjema("startpunkt=slutten&fra_offset=").unwrap();
        assert_eq!(slutten.startpunkt, "slutten");
        assert_eq!(startpunkt(&slutten, 5), Ok(Startpunkt::Slutten(5)));

        for ugyldig in [
            "startpunkt=ukjent",
            "startpunkt=offset&fra_offset=-1",
            "startpunkt=offset&fra_offset=abc",
        ] {
            let param = Søkeparam::fra_skjema(ugyldig).unwrap();
            assert_eq!(startpunkt(&param, 5), Err(StatusCode::BAD_REQUEST));
        }
    }

    #[test]
    fn leser_offsetkolonne_fra_query_og_avviser_ukjent_verdi() {
        let les = |uri: &str| {
            Query::<Visningsparam>::try_from_uri(&uri.parse().unwrap()).map(|q| q.0.offsets)
        };
        assert_eq!(les("/").unwrap(), Offsetkolonne::Skjult);
        assert_eq!(les("/?offsets=vis").unwrap(), Offsetkolonne::Vis);
        assert_eq!(les("/?offsets=skjult").unwrap(), Offsetkolonne::Skjult);
        assert!(les("/?offsets=ukjent").is_err());
    }

    #[tokio::test]
    async fn temabytte_beholder_apen_offsetkolonne() {
        let response = lagre_tema(
            Query(Visningsparam {
                offsets: Offsetkolonne::Vis,
            }),
            Ok(Form(TemaSkjema {
                tema: vis::Tema::Lys,
            })),
        )
        .await
        .unwrap();
        assert_eq!(
            response.headers().get(header::LOCATION).unwrap(),
            "/?offsets=vis"
        );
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
    Query(visning): Query<Visningsparam>,
    skjema: Result<Form<TemaSkjema>, axum::extract::rejection::FormRejection>,
) -> Result<Response, StatusCode> {
    let Form(TemaSkjema { tema }) = skjema.map_err(|_| StatusCode::BAD_REQUEST)?;
    let cookie = format!(
        "tema={}; Path=/; Max-Age=31536000; SameSite=Lax; HttpOnly; Secure",
        tema.as_str()
    );
    Response::builder()
        .status(StatusCode::SEE_OTHER)
        .header(header::LOCATION, format!("/{}", visning.offsets.query()))
        .header(header::SET_COOKIE, cookie)
        .body(Body::empty())
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}
