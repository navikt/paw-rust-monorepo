use serde::{Deserialize, Serialize};
use strum::{AsRefStr, EnumString};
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, EnumString, AsRefStr)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[strum(serialize_all = "SCREAMING_SNAKE_CASE")]
pub enum TiltakType {
    #[serde(untagged)]
    #[strum(default, transparent)]
    Annet(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, EnumString, AsRefStr)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[strum(serialize_all = "SCREAMING_SNAKE_CASE")]
pub enum TiltakStatus {
    Paagaaende,
    Fullfoert,
    #[serde(untagged)]
    #[strum(default, transparent)]
    Annet(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, EnumString, AsRefStr)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[strum(serialize_all = "SCREAMING_SNAKE_CASE")]
pub enum TiltakOpphav {
    Arena,
    TeamKomet,
    TeamTiltak,
    #[serde(untagged)]
    #[strum(default, transparent)]
    Ukjent(String),
}
