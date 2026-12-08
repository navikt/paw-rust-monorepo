use avro_types::date::EpochDate;
use serde::{Deserialize, Serialize};
use serde_with::serde_as;
use time::Date;

#[serde_as]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Statsborgerskap {
    pub land: String,
    #[serde_as(as = "Option<EpochDate>")]
    pub gyldig_fom: Option<Date>,
    #[serde_as(as = "Option<EpochDate>")]
    pub gyldig_tom: Option<Date>,
    #[serde_as(as = "Option<EpochDate>")]
    pub bekreftelsesdato: Option<Date>,
}
