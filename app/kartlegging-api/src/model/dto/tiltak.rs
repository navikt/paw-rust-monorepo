use crate::model::dao::tiltak::TiltakRow;
use crate::model::parse::{EnumTypeParseError, enum_type_not_found};
use mulighetsrommet::vo::{ArenaStatus, TeamKometStatusType, TeamTiltakStatus};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::str::FromStr;
use strum::{AsRefStr, EnumIter, EnumString};
use time::Date;

#[serde_with::skip_serializing_none]
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tiltak {
    pub tittel: String,
    #[serde(rename = "type")]
    pub tiltak_type: String,
    pub status: TiltakStatus,
    pub opphav: TiltakOpphav,
    #[serde(default, with = "::types::time::optional_date")]
    pub start_dato: Option<Date>,
    #[serde(default, with = "::types::time::optional_date")]
    pub slutt_dato: Option<Date>,
}

impl Tiltak {
    pub fn new(
        tittel: String,
        tiltak_type: String,
        status: TiltakStatus,
        opphav: TiltakOpphav,
        start_dato: Option<Date>,
        slutt_dato: Option<Date>,
    ) -> Self {
        Self {
            tittel,
            tiltak_type,
            status,
            opphav,
            start_dato,
            slutt_dato,
        }
    }
}

impl From<&TiltakRow> for Tiltak {
    fn from(row: &TiltakRow) -> Self {
        let status = TiltakStatus::fra_opphav_status(&row.status).expect("Malformed TiltakStatus");
        let opphav = TiltakOpphav::from_str(&row.opphav).expect("Malformed TiltakOpphav");
        Self {
            tittel: row.tittel.clone(),
            tiltak_type: row.tiltak_type.clone(),
            status,
            opphav,
            start_dato: row.start_dato.clone(),
            slutt_dato: row.slutt_dato.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, EnumString, AsRefStr)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[strum(serialize_all = "SCREAMING_SNAKE_CASE")]
pub enum TiltakType {
    #[serde(untagged)]
    #[strum(default, transparent)]
    Annet(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, EnumString, AsRefStr, EnumIter)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[strum(serialize_all = "SCREAMING_SNAKE_CASE")]
pub enum TiltakStatus {
    Paagaaende,
    Fullfoert,
}

impl TiltakStatus {
    pub fn til_opphav_statuser() -> Vec<String> {
        let mut statuser = HashSet::<&str>::new();
        statuser.insert(ArenaStatus::Gjennomfores.as_ref());
        statuser.insert(ArenaStatus::Fullfort.as_ref());
        statuser.insert(TeamKometStatusType::Deltar.as_ref());
        statuser.insert(TeamKometStatusType::Fullfort.as_ref());
        statuser.insert(TeamTiltakStatus::Paabegynt.as_ref());
        statuser.insert(TeamTiltakStatus::Gjennomfores.as_ref());
        statuser.insert(TeamTiltakStatus::Avsluttet.as_ref());
        statuser.iter().map(|s| s.to_string()).collect()
    }

    pub fn fra_opphav_status(status: &str) -> anyhow::Result<Self, EnumTypeParseError> {
        let paagaaende = [
            ArenaStatus::Gjennomfores.as_ref(),
            TeamKometStatusType::Deltar.as_ref(),
            TeamTiltakStatus::Paabegynt.as_ref(),
            TeamTiltakStatus::Gjennomfores.as_ref(),
        ];
        let fullfoert = [
            ArenaStatus::Fullfort.as_ref(),
            TeamKometStatusType::Fullfort.as_ref(),
            TeamTiltakStatus::Avsluttet.as_ref(),
        ];
        if paagaaende.contains(&status) {
            Ok(Self::Paagaaende)
        } else if fullfoert.contains(&status) {
            Ok(Self::Fullfoert)
        } else {
            Err(enum_type_not_found(status))
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, EnumString, AsRefStr)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[strum(serialize_all = "SCREAMING_SNAKE_CASE")]
pub enum TiltakOpphav {
    Arena,
    TeamKomet,
    TeamTiltak,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fra_kildestatus_gir_paagaaende() {
        for status in [
            ArenaStatus::Gjennomfores.as_ref(),
            TeamKometStatusType::Deltar.as_ref(),
            TeamTiltakStatus::Paabegynt.as_ref(),
            TeamTiltakStatus::Gjennomfores.as_ref(),
        ] {
            assert_eq!(
                TiltakStatus::fra_opphav_status(status),
                Ok(TiltakStatus::Paagaaende),
                "{status}"
            );
        }
    }

    #[test]
    fn fra_kildestatus_gir_fullfoert() {
        for status in [
            ArenaStatus::Fullfort.as_ref(),
            TeamKometStatusType::Fullfort.as_ref(),
            TeamTiltakStatus::Avsluttet.as_ref(),
        ] {
            assert_eq!(
                TiltakStatus::fra_opphav_status(status),
                Ok(TiltakStatus::Fullfoert),
                "{status}"
            );
        }
    }

    #[test]
    fn fra_kildestatus_feiler_for_andre_statuser() {
        for status in [
            ArenaStatus::DeltakelseAvbrutt.as_ref(),
            TeamKometStatusType::HarSluttet.as_ref(),
            TeamTiltakStatus::Avbrutt.as_ref(),
            TiltakStatus::Paagaaende.as_ref(),
            "",
        ] {
            assert_eq!(
                TiltakStatus::fra_opphav_status(status),
                Err(EnumTypeParseError::UkjentType(status.to_string()))
            );
        }
    }
}
