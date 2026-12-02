use std::convert::Infallible;
use std::time::Instant;

use axum::{
    Form, Router,
    body::Body,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{Html, Response},
    routing::{get, post},
};
use futures::{StreamExt, stream};
use serde::Deserialize;
use tokio::sync::mpsc;

use crate::{
    ViewerState, html as vis,
    kafka_les::{Filter, Hendelse, Søk, start_sok},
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
    let param = Søkeparam::fra_skjema(&body)?;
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

fn bygg_regex(mønster: &str) -> Result<regex::Regex, StatusCode> {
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
    let param = Søkeparam::fra_skjema(&body)?;
    let partisjon: i32 = tall(&param.partisjon)?;
    let fra_offset: i64 = tall(&param.fra_offset)?;
    let maks_treff: usize = tall(&param.maks_treff)?;
    sjekk_tall(partisjon, fra_offset, maks_treff)?;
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
        while let Some(hendelse) = hendelser.recv().await {
            let (indeks, hendelse) = match hendelse {
                Hendelse::Treff(record) => {
                    records.push(record);
                    continue;
                }
                event @ Hendelse::Ferdig {
                    indeks, skannet, ..
                } => {
                    totalt_skannet += skannet;
                    (indeks, event)
                }
                event @ (Hendelse::Fremdrift { indeks, .. } | Hendelse::Feil { indeks }) => {
                    (indeks, event)
                }
            };
            let navn = topics.get(indeks).map_or("", String::as_str);
            if tx
                .send(vis::status(indeks, navn, fra_offset, hendelse))
                .await
                .is_err()
            {
                return;
            }
        }
        let oppsummering = vis::oppsummering(start.elapsed(), totalt_skannet, records.len() as u64);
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

async fn css() -> impl axum::response::IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
        vis::css(),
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
        assert_eq!(param.fra_offset, "0");
        assert_eq!(param.maks_treff, "100");
        assert_eq!(param.modus, "antall");
        assert_eq!(param.regex, "");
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
