//! Steg 7: periode-ID → alle egenvurderinger.
//!
//! Egenvurderingen er personens svar på profileringen. Gir hvor
//! egenvurderingene ligger. Innholdet (Avro) hentes i `innhold.rs`.

use sqlx::PgConnection;
use types::arbeidssoekerperiode_id::ArbeidssoekerperiodeId;

use super::{melding::Melding, typer::Topic};

#[tracing::instrument(skip_all)]
pub async fn finn_egenvurderinger(
    conn: &mut PgConnection,
    egenvurdering: Topic,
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
    .bind(egenvurdering.id)
    .bind(periode_id.0)
    .fetch_all(conn)
    .await
}
