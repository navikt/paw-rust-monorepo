use crate::model::dto::profilering::ProfilertTil;
use serde::Serialize;
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Egenvurdering {
    pub id: Uuid,
    pub egenvurdert_til: ProfilertTil,
    #[serde(with = "::types::time::utc")]
    pub tidspunkt: OffsetDateTime,
}
