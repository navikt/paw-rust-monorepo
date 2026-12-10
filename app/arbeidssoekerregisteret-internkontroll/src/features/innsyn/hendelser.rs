//! Steg 4: arbeidssøker-ID → alle hendelser i hendelsesloggen.
//!
//! Gir hvor hendelsene ligger. Innholdet hentes i `innhold.rs`.

use sqlx::PgConnection;

use super::{melding::Melding, typer::Topic};
use types::arbeidssoeker_id::ArbeidssoekerId;

#[tracing::instrument(skip_all)]
pub async fn finn_hendelser(
    conn: &mut PgConnection,
    hendelselogg: Topic,
    arbeidssoeker_id: ArbeidssoekerId,
) -> Result<Vec<Melding>, sqlx::Error> {
    sqlx::query_as(
        r#"
        SELECT id,
               record_partition AS partisjon,
               record_offset AS "offset",
               record_timestamp_ms AS kafka_tidspunkt
        FROM record_metadata
        WHERE topic_id = $1
          AND arbeidssoeker_id = $2
        "#,
    )
    .bind(hendelselogg.id)
    .bind(arbeidssoeker_id.0)
    .fetch_all(conn)
    .await
}
