use crate::model::parse::{EnumTypeParseError, enum_type_not_found};
use serde::{Deserialize, Serialize};
use std::fmt;
use strum::{AsRefStr, EnumString};
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bekreftelse {
    pub id: Uuid,
    #[serde(with = "::types::time::utc")]
    pub gjelder_fra: OffsetDateTime,
    #[serde(with = "::types::time::utc")]
    pub gjelder_til: OffsetDateTime,
    pub har_jobbet: bool,
    pub vil_fortsette: bool,
    pub bekreftelsesloesning: Bekreftelsesloesning,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, EnumString, AsRefStr)]
#[strum(
    serialize_all = "SCREAMING_SNAKE_CASE",
    parse_err_fn = enum_type_not_found,
    parse_err_ty = EnumTypeParseError
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Bekreftelsesloesning {
    UkjentVerdi,
    Arbeidssoekerregisteret,
    Dagpenger,
    FriskmeldtTilArbeidsformidling,
}

impl fmt::Display for Bekreftelsesloesning {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{:?}", self.as_ref().to_string())
    }
}
