//! Steg 2: arbeidssøker-ID → identitetsnumre.
//!
//! Identitetsnummeret på hver hendelse i hendelsesloggen med denne
//! arbeidssøker-ID-en, fra `record_metadata`.

use std::collections::BTreeSet;

use sqlx::PgConnection;
use types::identitetsnummer::Identitetsnummer;

use super::typer::Topic;
use types::arbeidssoeker_id::ArbeidssoekerId;

#[derive(Debug, thiserror::Error)]
pub enum IdentitetsnumreFeil {
    /// Stopper uttrekket heller enn å hoppe over et identitetsnummer.
    #[error("hendelsesloggen har et identitetsnummer som ikke er 11 siffer")]
    Ugyldig,
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

#[tracing::instrument(skip_all)]
pub async fn finn_identitetsnumre(
    conn: &mut PgConnection,
    hendelselogg: Topic,
    arbeidssoeker_id: ArbeidssoekerId,
) -> Result<BTreeSet<Identitetsnummer>, IdentitetsnumreFeil> {
    let identitetsnumre: Vec<String> = sqlx::query_scalar(
        r#"
        SELECT DISTINCT identitetsnummer
        FROM record_metadata
        WHERE topic_id = $1
          AND arbeidssoeker_id = $2
          AND identitetsnummer IS NOT NULL
        "#,
    )
    .bind(hendelselogg.id)
    .bind(arbeidssoeker_id.0)
    .fetch_all(conn)
    .await?;
    til_identitetsnumre(identitetsnumre)
}

/// Gjør tekst om til [`Identitetsnummer`]. Én ugyldig verdi gir feil.
pub fn til_identitetsnumre(
    verdier: impl IntoIterator<Item = String>,
) -> Result<BTreeSet<Identitetsnummer>, IdentitetsnumreFeil> {
    verdier
        .into_iter()
        .map(|verdi| Identitetsnummer::new(verdi).ok_or(IdentitetsnumreFeil::Ugyldig))
        .collect()
}
