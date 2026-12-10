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
    element(innhold.map(|innhold| {
        innhold.map(|mut verdi| {
            konverter_tidspunkter(&mut verdi);
            verdi
        })
    }))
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
/// hentet fra Kafka. Formaterer profileringens Avro-tidspunkter før eksport.
pub fn profilering_melding(mut innhold: Value) -> Value {
    konverter_innsendt_tidspunkter(&mut innhold);
    element(Some(Ok(innhold)))
}

/// Formaterer `sendtInnAv`-tidspunktene i rå JSON.
pub fn konverter_innsendt_tidspunkter(melding: &mut Value) {
    for path in [
        &["sendtInnAv", "tidspunkt"][..],
        &["sendtInnAv", "tidspunktFraKilde", "tidspunkt"][..],
    ] {
        let Some(tidspunkt) = path
            .iter()
            .try_fold(&mut *melding, |verdi, felt| verdi.get_mut(*felt))
        else {
            continue;
        };
        konverter_unix_millis_felt(tidspunkt);
    }
}

/// Formaterer tidspunktene i en egenvurdering etter at Avro-meldingen er pakket.
pub fn konverter_egenvurdering_tidspunkter(melding: &mut Value) {
    if let Some(innhold) = melding.get_mut("melding") {
        konverter_innsendt_tidspunkter(innhold);
    }
}

/// Formaterer tidsfeltene i en bekreftelse slik de vises i `bekreftelser.json`.
pub fn konverter_bekreftelse_tidspunkter(melding: &mut Value) {
    for path in [
        &["melding", "svar", "sendtInnAv", "tidspunkt"][..],
        &["melding", "svar", "gjelderFra"][..],
        &["melding", "svar", "gjelderTil"][..],
    ] {
        let Some(tidspunkt) = path
            .iter()
            .try_fold(&mut *melding, |verdi, felt| verdi.get_mut(*felt))
        else {
            continue;
        };
        konverter_unix_millis_felt(tidspunkt);
    }
}

fn konverter_unix_millis_felt(tidspunkt: &mut Value) {
    let Some(millis) = tidspunkt.as_i64() else {
        return;
    };
    let Ok(tid) = ::types::time::from_unix_millis(millis) else {
        return;
    };
    let Ok(tekst) = tid.format(&time::format_description::well_known::Rfc3339) else {
        return;
    };

    *tidspunkt = Value::String(tekst);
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

fn konverter_tidspunkter(melding: &mut Value) {
    konverter_metadata(melding);
    if let Some(opplysninger) = melding.get_mut("opplysningerOmArbeidssoeker") {
        konverter_metadata(opplysninger);
    }
}

fn konverter_metadata(verdi: &mut Value) {
    let Some(metadata) = verdi.get_mut("metadata") else {
        return;
    };

    konverter_tidspunkt(metadata.get_mut("tidspunkt"));
    if let Some(tidspunkt_fra_kilde) = metadata.get_mut("tidspunktFraKilde") {
        konverter_tidspunkt(tidspunkt_fra_kilde.get_mut("tidspunkt"));
    }
}

fn konverter_tidspunkt(tidspunkt: Option<&mut Value>) {
    let Some(tidspunkt) = tidspunkt else {
        return;
    };
    if !tidspunkt.is_number() {
        return;
    }

    let Ok(tid) = interne_hendelser::vo::unix_timestamp::deserialize(tidspunkt.clone()) else {
        return;
    };
    let nanosekunder = tid.unix_timestamp_nanos();
    let avrundede_mikrosekunder = if nanosekunder >= 0 {
        (nanosekunder + 500) / 1_000
    } else {
        (nanosekunder - 500) / 1_000
    };
    let avrundede_nanosekunder = avrundede_mikrosekunder * 1_000;
    let Ok(tid) = time::OffsetDateTime::from_unix_timestamp_nanos(avrundede_nanosekunder) else {
        return;
    };
    let Ok(tekst) = tid.format(&time::format_description::well_known::Rfc3339) else {
        return;
    };

    *tidspunkt = Value::String(tekst);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn konverterer_tidspunkter_fra_dekodet_avro_bekreftelse() {
        use apache_avro::types::Value as AvroValue;

        let schema = apache_avro::Schema::parse_str(
            r#"
            {
              "type": "record",
              "name": "Bekreftelse",
              "fields": [{
                "name": "svar",
                "type": {
                  "type": "record",
                  "name": "Svar",
                  "fields": [
                    {
                      "name": "sendtInnAv",
                      "type": {
                        "type": "record",
                        "name": "SendtInnAv",
                        "fields": [{
                          "name": "tidspunkt",
                          "type": {"type": "long", "logicalType": "timestamp-millis"}
                        }]
                      }
                    },
                    {"name": "gjelderFra", "type": {"type": "long", "logicalType": "timestamp-millis"}},
                    {"name": "gjelderTil", "type": {"type": "long", "logicalType": "timestamp-millis"}}
                  ]
                }
              }]
            }
            "#,
        )
        .expect("gyldig Avro-skjema");
        let verdi = AvroValue::Record(vec![(
            "svar".into(),
            AvroValue::Record(vec![
                (
                    "sendtInnAv".into(),
                    AvroValue::Record(vec![(
                        "tidspunkt".into(),
                        AvroValue::TimestampMillis(1_749_143_865_741),
                    )]),
                ),
                (
                    "gjelderFra".into(),
                    AvroValue::TimestampMillis(1_749_143_865_741),
                ),
                (
                    "gjelderTil".into(),
                    AvroValue::TimestampMillis(1_749_143_865_741),
                ),
            ]),
        )]);
        let mut writer = apache_avro::Writer::new(&schema, Vec::new()).expect("Avro-skriver");
        writer.append_value(verdi).expect("Avro-koding");
        let encoded = writer.into_inner().expect("Avro-koding");
        let decoded = apache_avro::Reader::new(&encoded[..])
            .expect("Avro-leser")
            .next()
            .expect("Avro-record")
            .expect("Avro-dekoding");
        let json = Value::try_from(decoded).expect("Avro til JSON");
        let mut melding = json!({ "melding": json });

        konverter_bekreftelse_tidspunkter(&mut melding);

        assert_eq!(
            melding["melding"]["svar"]["sendtInnAv"]["tidspunkt"],
            json!("2025-06-05T17:17:45.741Z")
        );
        assert_eq!(
            melding["melding"]["svar"]["gjelderFra"],
            json!("2025-06-05T17:17:45.741Z")
        );
        assert_eq!(
            melding["melding"]["svar"]["gjelderTil"],
            json!("2025-06-05T17:17:45.741Z")
        );
    }

    #[test]
    fn bekreftelsesdatoer_beholder_ugyldige_og_andre_verdier() {
        let mut melding = json!({
            "melding": {
                "svar": {
                    "sendtInnAv": {"tidspunkt": null},
                    "gjelderFra": "1749143865741",
                    "gjelderTil": 1749143865741.0,
                    "annet": 1749143865741_i64
                },
                "annet": 1749143865741_i64
            }
        });

        konverter_bekreftelse_tidspunkter(&mut melding);

        assert_eq!(
            melding["melding"]["svar"]["sendtInnAv"]["tidspunkt"],
            Value::Null
        );
        assert_eq!(
            melding["melding"]["svar"]["gjelderFra"],
            json!("1749143865741")
        );
        assert_eq!(
            melding["melding"]["svar"]["gjelderTil"],
            json!(1749143865741.0)
        );
        assert_eq!(
            melding["melding"]["svar"]["annet"],
            json!(1749143865741_i64)
        );
        assert_eq!(melding["melding"]["annet"], json!(1749143865741_i64));

        let mut manglende = json!({ "melding": { "svar": {} } });
        konverter_bekreftelse_tidspunkter(&mut manglende);
        assert_eq!(manglende, json!({ "melding": { "svar": {} } }));
    }

    #[test]
    fn bekreftelsesdatoer_beholder_i64_utenfor_tidsintervallet() {
        let mut melding = json!({
            "melding": {
                "svar": {
                    "sendtInnAv": {"tidspunkt": i64::MIN},
                    "gjelderFra": i64::MAX,
                    "gjelderTil": 1749143865741_i64
                }
            }
        });

        konverter_bekreftelse_tidspunkter(&mut melding);

        assert_eq!(
            melding["melding"]["svar"]["sendtInnAv"]["tidspunkt"],
            json!(i64::MIN)
        );
        assert_eq!(melding["melding"]["svar"]["gjelderFra"], json!(i64::MAX));
        assert_eq!(
            melding["melding"]["svar"]["gjelderTil"],
            json!("2025-06-05T17:17:45.741Z")
        );
    }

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
    fn profilering_melding_formaterer_bare_avro_tidsfelter() {
        let verdi = profilering_melding(json!({
            "sendtInnAv": {
                "tidspunkt": 1749143865741_i64,
                "tidspunktFraKilde": { "tidspunkt": 1749143865741_i64 },
                "annet": 1749143865741_i64
            },
            "annet": 1749143865741_i64
        }));

        assert_eq!(
            verdi["melding"]["sendtInnAv"]["tidspunkt"],
            json!("2025-06-05T17:17:45.741Z")
        );
        assert_eq!(
            verdi["melding"]["sendtInnAv"]["tidspunktFraKilde"]["tidspunkt"],
            json!("2025-06-05T17:17:45.741Z")
        );
        assert_eq!(
            verdi["melding"]["sendtInnAv"]["annet"],
            json!(1749143865741_i64)
        );
        assert_eq!(verdi["melding"]["annet"], json!(1749143865741_i64));
    }

    #[test]
    fn egenvurdering_tidspunkter_formateres_i_wrappet_melding() {
        let mut verdi = element(Some(Ok(json!({
            "sendtInnAv": {
                "tidspunkt": 1749143865741_i64,
                "tidspunktFraKilde": { "tidspunkt": null },
                "annet": 1749143865741_i64
            },
            "annet": 1749143865741_i64
        }))));

        konverter_egenvurdering_tidspunkter(&mut verdi);

        assert_eq!(
            verdi["melding"]["sendtInnAv"]["tidspunkt"],
            json!("2025-06-05T17:17:45.741Z")
        );
        assert_eq!(
            verdi["melding"]["sendtInnAv"]["tidspunktFraKilde"]["tidspunkt"],
            Value::Null
        );
        assert_eq!(
            verdi["melding"]["sendtInnAv"]["annet"],
            json!(1749143865741_i64)
        );
        assert_eq!(verdi["melding"]["annet"], json!(1749143865741_i64));

        let mut tombstone = element(None);
        konverter_egenvurdering_tidspunkter(&mut tombstone);
        assert_eq!(
            tombstone,
            json!({
                "melding": null,
                "merknad": "Meldingen var tom (tombstone)."
            })
        );
    }

    #[test]
    fn tombstone_er_merket() {
        let verdi = json_melding(None);
        assert_eq!(verdi["melding"], Value::Null);
        assert_eq!(verdi["merknad"], json!("Meldingen var tom (tombstone)."));
    }

    #[test]
    fn json_melding_formaterer_bruktidspunkt_uten_falske_nanosekunder() {
        let verdi = json_melding(Some(br#"{"metadata":{"tidspunkt":1749143865.74177}}"#));

        assert_eq!(
            verdi["melding"]["metadata"]["tidspunkt"],
            json!("2025-06-05T17:17:45.74177Z")
        );
    }

    #[test]
    fn json_melding_formaterer_heltall_millisekunder() {
        let verdi = json_melding(Some(
            br#"{"metadata":{"tidspunkt":1749143865741,"tidspunktFraKilde":{"tidspunkt":1749143865741}}}"#,
        ));

        assert_eq!(
            verdi["melding"]["metadata"]["tidspunkt"],
            json!("2025-06-05T17:17:45.741Z")
        );
        assert_eq!(
            verdi["melding"]["metadata"]["tidspunktFraKilde"]["tidspunkt"],
            json!("2025-06-05T17:17:45.741Z")
        );
    }

    #[test]
    fn json_melding_formaterer_nestede_tidspunkt() {
        let verdi = json_melding(Some(
            br#"{"opplysningerOmArbeidssoeker":{"metadata":{"tidspunkt":1749143865.74177,"tidspunktFraKilde":{"tidspunkt":1749143865741}}}}"#,
        ));

        assert_eq!(
            verdi["melding"]["opplysningerOmArbeidssoeker"]["metadata"]["tidspunkt"],
            json!("2025-06-05T17:17:45.74177Z")
        );
        assert_eq!(
            verdi["melding"]["opplysningerOmArbeidssoeker"]["metadata"]["tidspunktFraKilde"]["tidspunkt"],
            json!("2025-06-05T17:17:45.741Z")
        );
    }

    #[test]
    fn json_melding_beholder_ugyldige_og_andre_tall() {
        let verdi = json_melding(Some(
            br#"{"metadata":{"tidspunkt":null,"tidspunktFraKilde":{"tidspunkt":"1749143865.74177"}},"opplysningerOmArbeidssoeker":{"metadata":{"tidspunkt":9223372036854775807}},"annetTall":1749143865.74177}"#,
        ));

        assert_eq!(verdi["melding"]["metadata"]["tidspunkt"], Value::Null);
        assert_eq!(
            verdi["melding"]["metadata"]["tidspunktFraKilde"]["tidspunkt"],
            json!("1749143865.74177")
        );
        assert_eq!(
            verdi["melding"]["opplysningerOmArbeidssoeker"]["metadata"]["tidspunkt"],
            json!(9223372036854775807_i64)
        );
        assert_eq!(verdi["melding"]["annetTall"], json!(1749143865.74177));
    }
}
