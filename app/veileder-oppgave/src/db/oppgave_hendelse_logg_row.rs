use sqlx::FromRow;
use time::OffsetDateTime;

#[derive(Debug, FromRow)]
pub struct OppgaveHendelseLoggRow {
    pub status: String,
    pub melding: String,
    pub tidspunkt: OffsetDateTime,
}

#[derive(Debug, FromRow)]
pub struct OppgaveHendelseLoggBatchRow {
    pub oppgave_id: i64,
    pub status: String,
    pub melding: String,
    pub tidspunkt: OffsetDateTime,
}
