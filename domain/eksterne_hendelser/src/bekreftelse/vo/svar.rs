use crate::vo::metadata::BekreftelseMetadata;
use serde::{Deserialize, Serialize};
use serde_with::{TimestampMilliSeconds, serde_as};
use time::OffsetDateTime;

#[serde_as]
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Svar {
    pub sendt_inn_av: BekreftelseMetadata,
    #[serde_as(as = "TimestampMilliSeconds<i64>")]
    pub gjelder_fra: OffsetDateTime,
    #[serde_as(as = "TimestampMilliSeconds<i64>")]
    pub gjelder_til: OffsetDateTime,
    pub har_jobbet_i_denne_perioden: bool,
    pub vil_fortsette_som_arbeidssoeker: bool,
}
