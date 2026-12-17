use serde::Serialize;
use time::{Date, OffsetDateTime};

#[serde_with::skip_serializing_none]
#[derive(Debug, Clone, Serialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LedighetV2 {
    #[serde(default, with = "::types::time::optional_utc")]
    pub periode_startet: Option<OffsetDateTime>,
    #[serde(default, with = "::types::time::optional_utc")]
    pub aktiv_periode_startet: Option<OffsetDateTime>,
    #[serde(default, with = "::types::time::optional_date")]
    pub ikke_jobbet_siden: Option<Date>,
    #[serde(default, with = "::types::time::optional_date")]
    pub helt_ledig_siden: Option<Date>,
    #[serde(with = "::types::time::optional_utc")]
    pub siste_bekreftelse_levert: Option<OffsetDateTime>,
}
