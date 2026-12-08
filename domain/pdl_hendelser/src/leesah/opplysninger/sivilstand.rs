use avro_types::date::EpochDate;
use serde::{Deserialize, Serialize};
use serde_with::serde_as;
use time::Date;

#[serde_as]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sivilstand {
    #[serde(rename = "type")]
    pub sivilstand_type: String,
    #[serde_as(as = "Option<EpochDate>")]
    pub gyldig_fra_og_med: Option<Date>,
    pub relatert_ved_sivilstand: Option<String>,
    #[serde_as(as = "Option<EpochDate>")]
    pub bekreftelsesdato: Option<Date>,
}
