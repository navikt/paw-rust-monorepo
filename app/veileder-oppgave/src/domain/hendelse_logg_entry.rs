use crate::domain::hendelse_logg_status::HendelseLoggStatus;
use time::OffsetDateTime;

#[derive(Debug, Clone, PartialEq)]
pub struct HendelseLoggEntry {
    pub status: HendelseLoggStatus,
    pub melding: String,
    pub tidspunkt: OffsetDateTime,
}

impl HendelseLoggEntry {
    pub fn new(status: HendelseLoggStatus, melding: String, tidspunkt: OffsetDateTime) -> Self {
        Self {
            status,
            melding,
            tidspunkt,
        }
    }
}
