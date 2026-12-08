use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use super::{Bruker, TidspunktFraKilde, unix_timestamp};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Metadata {
    #[serde(with = "unix_timestamp")]
    pub tidspunkt: OffsetDateTime,
    pub utfoert_av: Bruker,
    pub kilde: String,
    pub aarsak: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tidspunkt_fra_kilde: Option<TidspunktFraKilde>,
}
