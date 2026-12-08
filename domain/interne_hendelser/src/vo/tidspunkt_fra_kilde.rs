use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use super::{AvviksType, unix_timestamp};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TidspunktFraKilde {
    #[serde(with = "unix_timestamp")]
    pub tidspunkt: OffsetDateTime,
    pub avviks_type: AvviksType,
}
