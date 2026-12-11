use serde::Serialize;
use time::{Date, OffsetDateTime};

#[serde_with::skip_serializing_none]
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LedighetKompaktV2 {
    #[serde(default, with = "::types::time::optional_utc")]
    pub periode_startet: Option<OffsetDateTime>,
    #[serde(default, with = "::types::time::optional_utc")]
    pub aktiv_periode_startet: Option<OffsetDateTime>,
    #[serde(default, with = "::types::time::optional_date")]
    pub ikke_jobbet_siden: Option<Date>,
    #[serde(default, with = "::types::time::optional_date")]
    pub helt_ledig_siden: Option<Date>,
}
