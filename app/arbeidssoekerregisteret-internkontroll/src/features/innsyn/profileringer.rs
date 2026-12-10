//! Steg 6: periode-ID → alle profileringer.
//!
//! Internkontroll lagrer ikke innholdet i profileringer, bare hvor de ligger.
//! Innholdet hentes fra Kafka i steg 8.

use sqlx::PgConnection;
use types::arbeidssoekerperiode_id::ArbeidssoekerperiodeId;

use super::{melding::Melding, typer::Topic};

#[tracing::instrument(skip_all)]
pub async fn finn_profileringer(
    conn: &mut PgConnection,
    profilering: Topic,
    periode_id: &ArbeidssoekerperiodeId,
) -> Result<Vec<Melding>, sqlx::Error> {
    sqlx::query_as(
        r#"
        SELECT id,
               record_partition AS partisjon,
               record_offset AS "offset",
               record_timestamp_ms AS kafka_tidspunkt
        FROM record_metadata
        WHERE topic_id = $1
          AND periode_id = $2
        "#,
    )
    .bind(profilering.id)
    .bind(periode_id.0)
    .fetch_all(conn)
    .await
}
