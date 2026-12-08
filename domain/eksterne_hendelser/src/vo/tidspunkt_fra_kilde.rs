use crate::vo::avvikstype::AvviksType;
use serde::{Deserialize, Serialize};
use serde_with::{TimestampMilliSeconds, serde_as};
use time::OffsetDateTime;

#[serde_as]
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TidspunktFraKilde {
    #[serde_as(as = "TimestampMilliSeconds<i64>")]
    pub tidspunkt: OffsetDateTime,
    pub avviks_type: AvviksType,
}
