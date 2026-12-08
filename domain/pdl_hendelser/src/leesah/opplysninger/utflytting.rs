use avro_types::date::EpochDate;
use serde::{Deserialize, Serialize};
use serde_with::serde_as;
use time::Date;

#[serde_as]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UtflyttingFraNorge {
    pub tilflyttingsland: Option<String>,
    pub tilflyttingssted_i_utlandet: Option<String>,
    #[serde_as(as = "Option<EpochDate>")]
    pub utflyttingsdato: Option<Date>,
}
