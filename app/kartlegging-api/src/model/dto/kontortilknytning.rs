use crate::model::dao::kontortilknytning::KontortilknytningRow;
use crate::model::parse::{EnumTypeParseError, enum_type_not_found};
use serde::{Deserialize, Serialize};
use std::str::FromStr;
use strum::{AsRefStr, EnumString};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default, EnumString, AsRefStr)]
#[strum(
    serialize_all = "SCREAMING_SNAKE_CASE",
    parse_err_fn = enum_type_not_found,
    parse_err_ty = EnumTypeParseError
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum KontorType {
    Arbeidsoppfolging,
    Arena,
    GeografiskTilknytning,
    #[serde(other)]
    #[default]
    UkjentVerdi,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Kontortilknytning {
    pub kontor_id: String,
    pub kontor_navn: String,
    pub kontor_type: KontorType,
}

impl From<&KontortilknytningRow> for Kontortilknytning {
    fn from(row: &KontortilknytningRow) -> Self {
        let kontor_type = KontorType::from_str(row.kontor_type.as_str())
            .expect("Malformed KontorType enum value");
        Kontortilknytning {
            kontor_id: row.kontor_id.clone(),
            kontor_navn: row.kontor_navn.clone(),
            kontor_type,
        }
    }
}
