//! Innholdet i én lagret melding, fra `kafka_record`. Brukes for topicene der
//! internkontroll lagrer innholdet: hendelsesloggen, bekreftelser og
//! egenvurderinger.

use sqlx::PgConnection;

use crate::features::innlesing::metadata::record_metadata_id::RecordMetadataId;

#[derive(Debug, thiserror::Error)]
pub enum InnholdFeil {
    /// Topicet skal ha lagret innhold. Mangler det, stoppes uttrekket.
    #[error("innholdet i melding {0} er ikke lagret")]
    Mangler(RecordMetadataId),
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

/// `None` betyr at meldingen er en tombstone (tomt innhold i Kafka).
#[tracing::instrument(skip_all)]
pub async fn hent_innhold(
    conn: &mut PgConnection,
    id: RecordMetadataId,
) -> Result<Option<Vec<u8>>, InnholdFeil> {
    let rad: Option<Option<Vec<u8>>> = sqlx::query_scalar(
        r#"
        SELECT record_value
        FROM kafka_record
        WHERE metadata_id = $1
        "#,
    )
    .bind(id)
    .fetch_optional(conn)
    .await?;
    rad.ok_or(InnholdFeil::Mangler(id))
}
