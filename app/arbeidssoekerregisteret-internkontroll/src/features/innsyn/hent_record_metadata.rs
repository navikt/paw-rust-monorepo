use sqlx::PgConnection;

use super::{melding::Melding, typer::Topic};
use types::{arbeidssoeker_id::ArbeidssoekerId, arbeidssoekerperiode_id::ArbeidssoekerperiodeId};

#[tracing::instrument(skip_all)]
pub async fn finn_metadata_for_arbeidssoeker_id(
    conn: &mut PgConnection,
    topic: Topic,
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
    .bind(topic.id)
    .bind(arbeidssoeker_id.0)
    .fetch_all(conn)
    .await
}

#[tracing::instrument(skip_all)]
pub async fn finn_metadata_for_periode_id(
    conn: &mut PgConnection,
    topic: Topic,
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
    .bind(topic.id)
    .bind(periode_id.0)
    .fetch_all(conn)
    .await
}
