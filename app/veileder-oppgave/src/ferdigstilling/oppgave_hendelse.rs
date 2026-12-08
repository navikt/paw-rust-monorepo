use serde::{Deserialize, Deserializer, Serialize, Serializer};
use strum::{Display, EnumString};
use time::{Date, Month, PrimitiveDateTime};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OppgaveHendelseMelding {
    pub hendelse: OppgaveHendelse,
    pub utfort_av: Option<OppgaveUtfortAv>,
    pub oppgave: EksternOppgave,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OppgaveHendelse {
    pub hendelsestype: OppgaveHendelsetype,
    #[serde(
        deserialize_with = "deserialize_jackson_datetime",
        serialize_with = "serialize_datetime"
    )]
    pub tidspunkt: PrimitiveDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OppgaveUtfortAv {
    pub nav_ident: Option<String>,
    pub enhetsnr: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EksternOppgave {
    pub oppgave_id: i64,
    pub versjon: i32,
    pub tilordning: Option<OppgaveTilordning>,
    pub kategorisering: Option<OppgaveKategorisering>,
    pub behandlingsperiode: Option<OppgaveBehandlingsperiode>,
    pub bruker: Option<OppgaveBruker>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OppgaveTilordning {
    pub enhetsnr: Option<String>,
    pub enhetsmappe_id: Option<i64>,
    pub nav_ident: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OppgaveKategorisering {
    pub tema: String,
    pub oppgavetype: String,
    pub behandlingstema: Option<String>,
    pub behandlingstype: Option<String>,
    pub prioritet: OppgavePrioritet,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OppgaveBehandlingsperiode {
    #[serde(
        deserialize_with = "deserialize_jackson_date",
        serialize_with = "::types::time::date::serialize"
    )]
    pub aktiv: Date,
    #[serde(
        default,
        deserialize_with = "deserialize_jackson_date_option",
        serialize_with = "::types::time::optional_date::serialize"
    )]
    pub frist: Option<Date>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OppgaveBruker {
    pub ident: String,
    pub ident_type: OppgaveIdentType,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, Display, EnumString)]
#[strum(serialize_all = "SCREAMING_SNAKE_CASE")]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OppgaveHendelsetype {
    OppgaveOpprettet,
    OppgaveEndret,
    OppgaveFerdigstilt,
    OppgaveFeilregistrert,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, Display, EnumString)]
#[strum(serialize_all = "SCREAMING_SNAKE_CASE")]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OppgavePrioritet {
    Hoy,
    Normal,
    Lav,
    Kritisk,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, Display, EnumString)]
#[strum(serialize_all = "SCREAMING_SNAKE_CASE")]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OppgaveIdentType {
    #[strum(serialize = "FOLKEREGISTERIDENT")]
    #[serde(rename = "FOLKEREGISTERIDENT")]
    FolkeregisterIdent,
    #[strum(serialize = "NPID")]
    #[serde(rename = "NPID")]
    NpId,
    #[strum(serialize = "ORGNR")]
    #[serde(rename = "ORGNR")]
    OrgNr,
    #[strum(serialize = "SAMHANDLERNR")]
    #[serde(rename = "SAMHANDLERNR")]
    SamhandlerNr,
}

fn serialize_datetime<S: Serializer>(
    value: &PrimitiveDateTime,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    let formatted = ::types::time::format_rfc3339(value.assume_utc());
    serializer.serialize_str(formatted.trim_end_matches('Z'))
}

/// Jackson serialiserer LocalDateTime som array: [år, måned, dag, time, minutt, sekund, nano]
fn deserialize_jackson_datetime<'de, D>(deserializer: D) -> Result<PrimitiveDateTime, D::Error>
where
    D: Deserializer<'de>,
{
    let arr: Vec<i64> = Vec::deserialize(deserializer)?;
    let (aar, mnd, dag, hour, min, sek, nano) = match arr.as_slice() {
        [aar, mnd, dag, hour, min, sek, nano] => (*aar, *mnd, *dag, *hour, *min, *sek, *nano),
        [aar, mnd, dag, hour, min, sek] => (*aar, *mnd, *dag, *hour, *min, *sek, 0),
        [aar, mnd, dag, hour, min] => (*aar, *mnd, *dag, *hour, *min, 0, 0),
        _ => {
            return Err(serde::de::Error::custom(format!(
                "Forventet 5-7 elementer i datetime-array, fikk {}",
                arr.len()
            )));
        }
    };
    let datetime = i32::try_from(aar)
        .ok()
        .and_then(|year| {
            u8::try_from(mnd)
                .ok()
                .and_then(|month| Month::try_from(month).ok())
                .and_then(|month| {
                    u8::try_from(dag)
                        .ok()
                        .and_then(|day| Date::from_calendar_date(year, month, day).ok())
                })
        })
        .and_then(|date| {
            let hour = u8::try_from(hour).ok()?;
            let minute = u8::try_from(min).ok()?;
            let second = u8::try_from(sek).ok()?;
            let nanosecond = u32::try_from(nano).ok()?;
            time::Time::from_hms_nano(hour, minute, second, nanosecond)
                .ok()
                .map(|time| PrimitiveDateTime::new(date, time))
        });
    datetime.ok_or_else(|| serde::de::Error::custom(format!("Ugyldig datetime-array: {:?}", arr)))
}

/// Jackson serialiserer LocalDate som array: [år, måned, dag]
fn deserialize_jackson_date<'de, D>(deserializer: D) -> Result<Date, D::Error>
where
    D: Deserializer<'de>,
{
    let arr: Vec<i32> = Vec::deserialize(deserializer)?;
    let [aar, mnd, dag] = arr.as_slice() else {
        return Err(serde::de::Error::custom(format!(
            "Forventet 3 elementer i date-array, fikk {}",
            arr.len()
        )));
    };
    u8::try_from(*mnd)
        .ok()
        .and_then(|month| Month::try_from(month).ok())
        .and_then(|month| {
            u8::try_from(*dag)
                .ok()
                .and_then(|day| Date::from_calendar_date(*aar, month, day).ok())
        })
        .ok_or_else(|| serde::de::Error::custom(format!("Ugyldig date-array: {:?}", arr)))
}

fn deserialize_jackson_date_option<'de, D>(deserializer: D) -> Result<Option<Date>, D::Error>
where
    D: Deserializer<'de>,
{
    let arr: Option<Vec<i32>> = Option::deserialize(deserializer)?;
    arr.map(|arr| {
        let [aar, mnd, dag] = arr.as_slice() else {
            return Err(serde::de::Error::custom(format!(
                "Forventet 3 elementer i date-array, fikk {}",
                arr.len()
            )));
        };
        u8::try_from(*mnd)
            .ok()
            .and_then(|month| Month::try_from(month).ok())
            .and_then(|month| {
                u8::try_from(*dag)
                    .ok()
                    .and_then(|day| Date::from_calendar_date(*aar, month, day).ok())
            })
            .ok_or_else(|| serde::de::Error::custom(format!("Ugyldig date-array: {:?}", arr)))
    })
    .transpose()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_deserialize_oppgave_hendelse_melding() {
        let json = r#"
        {
            "hendelse": {
                "hendelsestype": "OPPGAVE_OPPRETTET",
                "tidspunkt": [2023, 2, 23, 8, 58, 23, 832000000]
            },
            "utfortAv": {
                "navIdent": "Z991459",
                "enhetsnr": "2990"
            },
            "oppgave": {
                "oppgaveId": 125046,
                "versjon": 1,
                "tilordning": {
                    "enhetsnr": "2990",
                    "enhetsmappeId": null,
                    "navIdent": "Z991459"
                },
                "kategorisering": {
                    "tema": "SYK",
                    "oppgavetype": "BEH_HENV",
                    "behandlingstema": null,
                    "behandlingstype": "ae0160",
                    "prioritet": "NORMAL"
                },
                "behandlingsperiode": {
                    "aktiv": [2023, 2, 23],
                    "frist": [2023, 2, 23]
                },
                "bruker": {
                    "ident": "12345678901",
                    "identType": "FOLKEREGISTERIDENT"
                }
            }
        }
        "#;

        let melding: OppgaveHendelseMelding = serde_json::from_str(json).unwrap();

        let serialized = serde_json::to_value(&melding).unwrap();
        assert_eq!(
            serialized["hendelse"]["tidspunkt"],
            "2023-02-23T08:58:23.832"
        );
        assert_eq!(
            serialized["oppgave"]["behandlingsperiode"]["aktiv"],
            "2023-02-23"
        );
        assert_eq!(
            serialized["oppgave"]["behandlingsperiode"]["frist"],
            "2023-02-23"
        );

        assert_eq!(
            melding.hendelse.hendelsestype,
            OppgaveHendelsetype::OppgaveOpprettet
        );
        assert_eq!(
            melding.hendelse.tidspunkt,
            PrimitiveDateTime::new(
                Date::from_calendar_date(2023, Month::February, 23).unwrap(),
                time::Time::from_hms_nano(8, 58, 23, 832_000_000).unwrap(),
            )
        );

        let utfort_av = melding.utfort_av.unwrap();
        assert_eq!(utfort_av.nav_ident, Some("Z991459".to_string()));
        assert_eq!(utfort_av.enhetsnr, Some("2990".to_string()));

        let oppgave = melding.oppgave;
        assert_eq!(oppgave.oppgave_id, 125046);
        assert_eq!(oppgave.versjon, 1);

        let tilordning = oppgave.tilordning.unwrap();
        assert_eq!(tilordning.enhetsnr, Some("2990".to_string()));
        assert_eq!(tilordning.enhetsmappe_id, None);
        assert_eq!(tilordning.nav_ident, Some("Z991459".to_string()));

        let kategorisering = oppgave.kategorisering.unwrap();
        assert_eq!(kategorisering.tema, "SYK");
        assert_eq!(kategorisering.oppgavetype, "BEH_HENV");
        assert_eq!(kategorisering.behandlingstema, None);
        assert_eq!(kategorisering.behandlingstype, Some("ae0160".to_string()));
        assert_eq!(kategorisering.prioritet, OppgavePrioritet::Normal);

        let behandlingsperiode = oppgave.behandlingsperiode.unwrap();
        assert_eq!(
            behandlingsperiode.aktiv,
            Date::from_calendar_date(2023, Month::February, 23).unwrap()
        );
        assert_eq!(
            behandlingsperiode.frist,
            Some(Date::from_calendar_date(2023, Month::February, 23).unwrap())
        );

        let bruker = oppgave.bruker.unwrap();
        assert_eq!(bruker.ident, "12345678901");
        assert_eq!(bruker.ident_type, OppgaveIdentType::FolkeregisterIdent);
    }

    #[test]
    fn test_deserialize_med_nullable_felter() {
        let json = r#"
        {
            "hendelse": {
                "hendelsestype": "OPPGAVE_FERDIGSTILT",
                "tidspunkt": [2023, 3, 1, 12, 0]
            },
            "utfortAv": null,
            "oppgave": {
                "oppgaveId": 99999,
                "versjon": 3,
                "tilordning": null,
                "kategorisering": null,
                "behandlingsperiode": null,
                "bruker": null
            }
        }
        "#;

        let melding: OppgaveHendelseMelding = serde_json::from_str(json).unwrap();

        assert_eq!(
            melding.hendelse.hendelsestype,
            OppgaveHendelsetype::OppgaveFerdigstilt
        );
        assert_eq!(
            melding.hendelse.tidspunkt,
            PrimitiveDateTime::new(
                Date::from_calendar_date(2023, Month::March, 1).unwrap(),
                time::Time::from_hms(12, 0, 0).unwrap(),
            )
        );
        assert_eq!(melding.utfort_av, None);
        assert_eq!(melding.oppgave.oppgave_id, 99999);
        assert_eq!(melding.oppgave.tilordning, None);
        assert_eq!(melding.oppgave.kategorisering, None);
        assert_eq!(melding.oppgave.behandlingsperiode, None);
        assert_eq!(melding.oppgave.bruker, None);
    }

    #[test]
    fn test_deserialize_jackson_datetime_array_lengder() {
        let json_5 = r#"{"hendelsestype":"OPPGAVE_OPPRETTET","tidspunkt":[2023,3,1,12,0]}"#;
        let h5: OppgaveHendelse = serde_json::from_str(json_5).unwrap();
        assert_eq!(
            h5.tidspunkt,
            PrimitiveDateTime::new(
                Date::from_calendar_date(2023, Month::March, 1).unwrap(),
                time::Time::from_hms(12, 0, 0).unwrap(),
            )
        );

        let json_6 = r#"{"hendelsestype":"OPPGAVE_OPPRETTET","tidspunkt":[2023,3,1,12,30,45]}"#;
        let h6: OppgaveHendelse = serde_json::from_str(json_6).unwrap();
        assert_eq!(
            h6.tidspunkt,
            PrimitiveDateTime::new(
                Date::from_calendar_date(2023, Month::March, 1).unwrap(),
                time::Time::from_hms(12, 30, 45).unwrap(),
            )
        );

        let json_7 =
            r#"{"hendelsestype":"OPPGAVE_OPPRETTET","tidspunkt":[2023,3,1,12,30,45,500000000]}"#;
        let h7: OppgaveHendelse = serde_json::from_str(json_7).unwrap();
        assert_eq!(
            h7.tidspunkt,
            PrimitiveDateTime::new(
                Date::from_calendar_date(2023, Month::March, 1).unwrap(),
                time::Time::from_hms_nano(12, 30, 45, 500_000_000).unwrap(),
            )
        );
    }
}
