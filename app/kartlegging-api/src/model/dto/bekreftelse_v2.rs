use crate::model::dto::bekreftelse::Bekreftelsesloesning;
use serde::Serialize;
use time::OffsetDateTime;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BekreftelseKompaktV2 {
    #[serde(with = "::types::time::utc")]
    pub siste_levert: OffsetDateTime,
    pub paa_vegne_av: Vec<Bekreftelsesloesning>,
}
