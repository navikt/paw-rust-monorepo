//! Steg 3: identitetsnummer → periode-ID-er.
//!
//! Hver periode starter med en startet-hendelse i hendelsesloggen.
//! Periode-ID-en er hendelse-ID-en til startet-hendelsen, og innlesingen
//! lagrer den i `record_metadata.periode_id`.

use std::collections::BTreeSet;

use sqlx::PgConnection;
use types::{arbeidssoekerperiode_id::ArbeidssoekerperiodeId, identitetsnummer::Identitetsnummer};
use uuid::Uuid;

use super::typer::Topic;
use crate::features::innlesing::metadata::payload::Meldingstype;

#[tracing::instrument(skip_all)]
pub async fn finn_periode_ider(
    conn: &mut PgConnection,
    hendelselogg: Topic,
    identitetsnummer: &Identitetsnummer,
) -> Result<BTreeSet<ArbeidssoekerperiodeId>, sqlx::Error> {
    let ider: Vec<Uuid> = sqlx::query_scalar(
        r#"
        SELECT DISTINCT periode_id
        FROM record_metadata
        WHERE topic_id = $1
          AND identitetsnummer = $2
          AND meldingstype = $3
          AND periode_id IS NOT NULL
        "#,
    )
    .bind(hendelselogg.id)
    .bind(identitetsnummer.as_ref())
    .bind(Meldingstype::HendelseStartet)
    .fetch_all(conn)
    .await?;
    Ok(ider.into_iter().map(ArbeidssoekerperiodeId).collect())
}
