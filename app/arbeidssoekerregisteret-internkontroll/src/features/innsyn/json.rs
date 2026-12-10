//! Gjør innholdet i meldinger om til rå JSON for uttrekket. Hvor meldingen lå i
//! Kafka, tas ikke med.

use std::error::Error;

use crate::features::innlesing::metadata::record_metadata_id::RecordMetadataId;
use schema_registry_converter::async_impl::avro::AvroDecoder;
use schema_registry_converter::error::SRCError;
use schema_registry_converter::schema_registry_common::{BytesResult, get_bytes_result};
use serde_json::Value;

#[derive(Debug, thiserror::Error)]
pub enum JsonFeil {
    #[error("melding {0} kan ikke leses")]
    Ulesbar(RecordMetadataId),
    #[error("feil ved avlesing av Avro-skjema")]
    SchemaRegistry,
}

/// Samme tekst som innlesingen bruker for å skille ugyldig innhold fra andre feil.
const UGYLDIGE_AVRO_BYTES: &str = "Could not transform bytes using schema";

/// JSON-innhold, som i hendelsesloggen.
pub fn json_melding(
    id: RecordMetadataId,
    innhold: Option<&[u8]>,
) -> Result<Option<Value>, JsonFeil> {
    let Some(innhold) = innhold else {
        return Ok(None);
    };
    let mut verdi = serde_json::from_slice::<Value>(innhold).map_err(|_| JsonFeil::Ulesbar(id))?;
    if !verdi.is_object() {
        return Err(JsonFeil::Ulesbar(id));
    }
    konverter_tidspunkter(&mut verdi);
    Ok(Some(verdi))
}

/// Avro-innhold, som bekreftelser og egenvurderinger. Uleselig innhold stopper
/// uttrekket. Schema registry-feil gir en generell uttrekksfeil.
pub async fn avro_melding(
    avro: &AvroDecoder,
    id: RecordMetadataId,
    innhold: Option<&[u8]>,
) -> Result<Option<Value>, JsonFeil> {
    let Some(innhold) = innhold else {
        return Ok(None);
    };
    if !matches!(get_bytes_result(Some(innhold)), BytesResult::Valid(..)) {
        return Err(JsonFeil::Ulesbar(id));
    }
    let dekodet = match avro.decode(Some(innhold)).await {
        Ok(dekodet) => dekodet,
        Err(feil) if er_avro_payloadfeil(&feil) => return Err(JsonFeil::Ulesbar(id)),
        Err(_) => return Err(JsonFeil::SchemaRegistry),
    };
    Value::try_from(dekodet.value)
        .map(Some)
        .map_err(|_| JsonFeil::Ulesbar(id))
}

/// Innhold som allerede er kontrollert og gjort om til JSON, som profileringer
/// hentet fra Kafka. Formaterer profileringens Avro-tidspunkter før eksport.
pub fn profilering_melding(mut innhold: Value) -> Value {
    konverter_innsendt_tidspunkter(&mut innhold);
    innhold
}

/// Skiller Avro-datadekodingsfeil fra registry-, nettverks- og skjemafeil.
pub fn er_avro_payloadfeil(feil: &SRCError) -> bool {
    feil.error == UGYLDIGE_AVRO_BYTES
        && feil
            .source()
            .is_some_and(|kilde| kilde.downcast_ref::<apache_avro::Error>().is_some())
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

/// Formaterer tidspunktene i en dekodet egenvurdering.
pub fn konverter_egenvurdering_tidspunkter(melding: &mut Value) {
    konverter_innsendt_tidspunkter(melding);
}

/// Formaterer tidsfeltene i en bekreftelse slik de vises i `bekreftelser.json`.
pub fn konverter_bekreftelse_tidspunkter(melding: &mut Value) {
    for path in [
        &["svar", "sendtInnAv", "tidspunkt"][..],
        &["svar", "gjelderFra"][..],
        &["svar", "gjelderTil"][..],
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
    use serde_json::json;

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
        let mut melding = json;

        konverter_bekreftelse_tidspunkter(&mut melding);

        assert_eq!(
            melding["svar"]["sendtInnAv"]["tidspunkt"],
            json!("2025-06-05T17:17:45.741Z")
        );
        assert_eq!(
            melding["svar"]["gjelderFra"],
            json!("2025-06-05T17:17:45.741Z")
        );
        assert_eq!(
            melding["svar"]["gjelderTil"],
            json!("2025-06-05T17:17:45.741Z")
        );
    }

    #[test]
    fn bekreftelsesdatoer_beholder_ugyldige_og_andre_verdier() {
        let mut melding = json!({
            "svar": {
                "sendtInnAv": {"tidspunkt": null},
                "gjelderFra": "1749143865741",
                "gjelderTil": 1749143865741.0,
                "annet": 1749143865741_i64
            }
        });

        konverter_bekreftelse_tidspunkter(&mut melding);

        assert_eq!(melding["svar"]["sendtInnAv"]["tidspunkt"], Value::Null);
        assert_eq!(melding["svar"]["gjelderFra"], json!("1749143865741"));
        assert_eq!(melding["svar"]["gjelderTil"], json!(1749143865741.0));
        assert_eq!(melding["svar"]["annet"], json!(1749143865741_i64));
        assert!(melding.get("annet").is_none());

        let mut manglende = json!({ "svar": {} });
        konverter_bekreftelse_tidspunkter(&mut manglende);
        assert_eq!(manglende, json!({ "svar": {} }));
    }

    #[test]
    fn bekreftelsesdatoer_beholder_i64_utenfor_tidsintervallet() {
        let mut melding = json!({
            "svar": {
                "sendtInnAv": {"tidspunkt": i64::MIN},
                "gjelderFra": i64::MAX,
                "gjelderTil": 1749143865741_i64
            }
        });

        konverter_bekreftelse_tidspunkter(&mut melding);

        assert_eq!(melding["svar"]["sendtInnAv"]["tidspunkt"], json!(i64::MIN));
        assert_eq!(melding["svar"]["gjelderFra"], json!(i64::MAX));
        assert_eq!(
            melding["svar"]["gjelderTil"],
            json!("2025-06-05T17:17:45.741Z")
        );
    }

    #[test]
    fn json_innhold_kommer_med_uten_kafka_felter() {
        let verdi = json_melding(RecordMetadataId::new(1), Some(br#"{"a":1}"#))
            .unwrap()
            .unwrap();
        assert_eq!(verdi, json!({ "a": 1 }));
    }

    #[test]
    fn uleselig_payload_gir_id_uten_payload_i_feilen() {
        let id = RecordMetadataId::new(7);
        let feil = json_melding(id, Some(b"privat payload")).unwrap_err();
        assert!(matches!(feil, JsonFeil::Ulesbar(feil_id) if feil_id == id));
        assert_eq!(feil.to_string(), "melding 7 kan ikke leses");
        assert!(!format!("{feil:?}").contains("privat payload"));
    }

    #[test]
    fn tombstone_utelates_mens_tom_payload_er_uleselig() {
        let id = RecordMetadataId::new(8);
        assert!(json_melding(id, None).unwrap().is_none());
        assert!(matches!(
            json_melding(id, Some(b"")),
            Err(JsonFeil::Ulesbar(feil_id)) if feil_id == id
        ));
    }

    #[test]
    fn json_null_er_uleselig_hendelse_ikke_tombstone() {
        let id = RecordMetadataId::new(9);
        assert!(matches!(
            json_melding(id, Some(b"null")),
            Err(JsonFeil::Ulesbar(feil_id)) if feil_id == id
        ));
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
            verdi["sendtInnAv"]["tidspunkt"],
            json!("2025-06-05T17:17:45.741Z")
        );
        assert_eq!(
            verdi["sendtInnAv"]["tidspunktFraKilde"]["tidspunkt"],
            json!("2025-06-05T17:17:45.741Z")
        );
        assert_eq!(verdi["sendtInnAv"]["annet"], json!(1749143865741_i64));
        assert_eq!(verdi["annet"], json!(1749143865741_i64));
    }

    #[test]
    fn egenvurdering_tidspunkter_formateres_direkte() {
        let mut verdi = json!({
            "sendtInnAv": {
                "tidspunkt": 1749143865741_i64,
                "tidspunktFraKilde": { "tidspunkt": null },
                "annet": 1749143865741_i64
            },
            "annet": 1749143865741_i64
        });

        konverter_egenvurdering_tidspunkter(&mut verdi);

        assert_eq!(
            verdi["sendtInnAv"]["tidspunkt"],
            json!("2025-06-05T17:17:45.741Z")
        );
        assert_eq!(
            verdi["sendtInnAv"]["tidspunktFraKilde"]["tidspunkt"],
            Value::Null
        );
        assert_eq!(verdi["sendtInnAv"]["annet"], json!(1749143865741_i64));
        assert_eq!(verdi["annet"], json!(1749143865741_i64));
    }

    #[test]
    fn json_melding_formaterer_bruktidspunkt_uten_falske_nanosekunder() {
        let verdi = json_melding(
            RecordMetadataId::new(1),
            Some(br#"{"metadata":{"tidspunkt":1749143865.74177}}"#),
        )
        .unwrap()
        .unwrap();

        assert_eq!(
            verdi["metadata"]["tidspunkt"],
            json!("2025-06-05T17:17:45.74177Z")
        );
    }

    #[test]
    fn json_melding_formaterer_heltall_millisekunder() {
        let verdi = json_melding(
            RecordMetadataId::new(1),
            Some(
                br#"{"metadata":{"tidspunkt":1749143865741,"tidspunktFraKilde":{"tidspunkt":1749143865741}}}"#,
            ),
        )
        .unwrap()
        .unwrap();

        assert_eq!(
            verdi["metadata"]["tidspunkt"],
            json!("2025-06-05T17:17:45.741Z")
        );
        assert_eq!(
            verdi["metadata"]["tidspunktFraKilde"]["tidspunkt"],
            json!("2025-06-05T17:17:45.741Z")
        );
    }

    #[test]
    fn json_melding_formaterer_nestede_tidspunkt() {
        let verdi = json_melding(
            RecordMetadataId::new(1),
            Some(
                br#"{"opplysningerOmArbeidssoeker":{"metadata":{"tidspunkt":1749143865.74177,"tidspunktFraKilde":{"tidspunkt":1749143865741}}}}"#,
            ),
        )
        .unwrap()
        .unwrap();

        assert_eq!(
            verdi["opplysningerOmArbeidssoeker"]["metadata"]["tidspunkt"],
            json!("2025-06-05T17:17:45.74177Z")
        );
        assert_eq!(
            verdi["opplysningerOmArbeidssoeker"]["metadata"]["tidspunktFraKilde"]["tidspunkt"],
            json!("2025-06-05T17:17:45.741Z")
        );
    }

    #[test]
    fn json_melding_beholder_ugyldige_og_andre_tall() {
        let verdi = json_melding(RecordMetadataId::new(1), Some(
            br#"{"metadata":{"tidspunkt":null,"tidspunktFraKilde":{"tidspunkt":"1749143865.74177"}},"opplysningerOmArbeidssoeker":{"metadata":{"tidspunkt":9223372036854775807}},"annetTall":1749143865.74177}"#,
        ))
        .unwrap()
        .unwrap();

        assert_eq!(verdi["metadata"]["tidspunkt"], Value::Null);
        assert_eq!(
            verdi["metadata"]["tidspunktFraKilde"]["tidspunkt"],
            json!("1749143865.74177")
        );
        assert_eq!(
            verdi["opplysningerOmArbeidssoeker"]["metadata"]["tidspunkt"],
            json!(9223372036854775807_i64)
        );
        assert_eq!(verdi["annetTall"], json!(1749143865.74177));
    }
}
