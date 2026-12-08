use serde::Serialize;
use time::OffsetDateTime;
use uuid::Uuid;

#[serde_with::skip_serializing_none]
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Periode {
    pub id: Uuid,
    #[serde(with = "::types::time::utc")]
    pub startet: OffsetDateTime,
    #[serde(default, with = "::types::time::optional_utc")]
    pub avsluttet: Option<OffsetDateTime>,
}
