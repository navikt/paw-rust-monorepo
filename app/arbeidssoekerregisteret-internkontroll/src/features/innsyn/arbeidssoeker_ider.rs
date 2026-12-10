//! Steg 1: identitetsnummer → arbeidssøker-ID-er.
//!
//! Innlesingen lagrer identitetsnummer og arbeidssøker-ID fra hendelsesloggen
//! i `record_metadata`.

use std::collections::BTreeSet;

use sqlx::PgConnection;
use types::identitetsnummer::Identitetsnummer;

use super::typer::Topic;
use types::arbeidssoeker_id::ArbeidssoekerId;

/// Alle arbeidssøker-ID-er som står på en hendelse med dette identitetsnummeret.
#[tracing::instrument(skip_all)]
pub async fn finn_arbeidssoeker_ider(
    conn: &mut PgConnection,
    hendelselogg: Topic,
    identitetsnummer: &Identitetsnummer,
) -> Result<BTreeSet<ArbeidssoekerId>, sqlx::Error> {
    let ider: Vec<i64> = sqlx::query_scalar(
        r#"
        SELECT DISTINCT arbeidssoeker_id
        FROM record_metadata
        WHERE topic_id = $1
          AND identitetsnummer = $2
          AND arbeidssoeker_id IS NOT NULL
        "#,
    )
    .bind(hendelselogg.id)
    .bind(identitetsnummer.as_ref())
    .fetch_all(conn)
    .await?;
    Ok(ider.into_iter().map(ArbeidssoekerId).collect())
}
