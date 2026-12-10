//! Gjør innholdet i meldinger om til JSON for uttrekket. Hvert element har
//! `melding`, eller `meldingBase64` og `merknad` når innholdet ikke kan leses,
//! så ingenting faller ut. Hvor meldingen lå i Kafka, tas ikke med.

use base64::{Engine, engine::general_purpose::STANDARD};
use schema_registry_converter::async_impl::avro::AvroDecoder;
use schema_registry_converter::error::SRCError;
use schema_registry_converter::schema_registry_common::{BytesResult, get_bytes_result};
use serde_json::{Value, json};

#[derive(Debug, thiserror::Error)]
pub enum JsonFeil {
    #[error("schema registry: {0}")]
    SchemaRegistry(SRCError),
}

/// Samme tekst som innlesingen bruker for å skille ugyldig innhold fra andre feil.
const UGYLDIGE_AVRO_BYTES: &str = "Could not transform bytes using schema";

/// JSON-innhold, som i hendelsesloggen.
pub fn json_melding(innhold: Option<&[u8]>) -> Value {
    let innhold =
        innhold.map(|innhold| serde_json::from_slice::<Value>(innhold).map_err(|_| innhold));
    element(innhold)
}

/// Avro-innhold, som bekreftelser og egenvurderinger. Bare innhold som ikke
/// er gyldig Avro gir base64. Andre feil fra schema registry stopper uttrekket.
pub async fn avro_melding(avro: &AvroDecoder, innhold: Option<&[u8]>) -> Result<Value, JsonFeil> {
    let innhold = match innhold {
        None => None,
        Some(innhold) if !matches!(get_bytes_result(Some(innhold)), BytesResult::Valid(..)) => {
            Some(Err(innhold))
        }
        Some(innhold) => Some(match avro.decode(Some(innhold)).await {
            Ok(dekodet) => Value::try_from(dekodet.value).map_err(|_| innhold),
            Err(feil) if feil.error == UGYLDIGE_AVRO_BYTES => Err(innhold),
            Err(feil) => return Err(JsonFeil::SchemaRegistry(feil)),
        }),
    };
    Ok(element(innhold))
}

/// Innhold som allerede er kontrollert og gjort om til JSON, som profileringer
/// hentet fra Kafka.
pub fn kontrollert_melding(innhold: Value) -> Value {
    element(Some(Ok(innhold)))
}

fn element(innhold: Option<Result<Value, &[u8]>>) -> Value {
    match innhold {
        Some(Ok(verdi)) => json!({ "melding": verdi }),
        Some(Err(bytes)) => json!({
            "meldingBase64": STANDARD.encode(bytes),
            "merknad": "Innholdet kunne ikke leses og er gjengitt som base64.",
        }),
        None => json!({
            "melding": null,
            "merknad": "Meldingen var tom (tombstone).",
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_innhold_kommer_med_uten_kafka_felter() {
        let verdi = json_melding(Some(br#"{"a":1}"#));
        assert_eq!(verdi, json!({ "melding": { "a": 1 } }));
    }

    #[test]
    fn ugyldig_innhold_kommer_med_som_base64() {
        let verdi = json_melding(Some(b"ikke json"));
        assert_eq!(verdi["meldingBase64"], json!(STANDARD.encode(b"ikke json")));
        assert!(verdi.get("melding").is_none());
    }

    #[test]
    fn tombstone_er_merket() {
        let verdi = json_melding(None);
        assert_eq!(verdi["melding"], Value::Null);
        assert_eq!(verdi["merknad"], json!("Meldingen var tom (tombstone)."));
    }
}
