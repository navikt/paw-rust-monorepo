//! Steg 2b: arbeidssøker-ID → identitetsnumre fra sammenslåinger.
//!
//! Når to arbeidssøker-ID-er slås sammen, står de flyttede identitetsnumrene
//! bare i innholdet i hendelsen, ikke i `record_metadata`. Steget finner
//! hendelsene, henter innholdet (`innhold.rs`) og leser identitetsnumrene.

use std::collections::BTreeSet;

use interne_hendelser::InterneHendelser;
use sqlx::PgConnection;
use types::identitetsnummer::Identitetsnummer;

use super::{
    identitetsnumre::{IdentitetsnumreFeil, til_identitetsnumre},
    innhold::{InnholdFeil, hent_innhold},
    typer::Topic,
};
use crate::features::innlesing::metadata::{
    payload::Meldingstype, record_metadata_id::RecordMetadataId,
};
use types::arbeidssoeker_id::ArbeidssoekerId;

#[derive(Debug, thiserror::Error)]
pub enum SammenslaaingFeil {
    #[error("sammenslåingshendelse {0} kan ikke leses")]
    Ulesbar(RecordMetadataId),
    #[error(transparent)]
    Innhold(#[from] InnholdFeil),
    #[error(transparent)]
    Identitetsnumre(#[from] IdentitetsnumreFeil),
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

#[tracing::instrument(skip_all)]
pub async fn finn_identitetsnumre_fra_sammenslaainger(
    conn: &mut PgConnection,
    hendelselogg: Topic,
    arbeidssoeker_id: ArbeidssoekerId,
) -> Result<BTreeSet<Identitetsnummer>, SammenslaaingFeil> {
    let mut identitetsnumre = BTreeSet::new();
    for id in finn_sammenslaainger(&mut *conn, hendelselogg, arbeidssoeker_id).await? {
        let innhold = hent_innhold(&mut *conn, id)
            .await?
            .ok_or(SammenslaaingFeil::Ulesbar(id))?;
        let verdier =
            identitetsnumre_i_sammenslaaing(&innhold).ok_or(SammenslaaingFeil::Ulesbar(id))?;
        identitetsnumre.extend(til_identitetsnumre(verdier)?);
    }
    Ok(identitetsnumre)
}

/// Sammenslåingshendelsene på arbeidssøker-ID-en.
async fn finn_sammenslaainger(
    conn: &mut PgConnection,
    hendelselogg: Topic,
    arbeidssoeker_id: ArbeidssoekerId,
) -> Result<Vec<RecordMetadataId>, sqlx::Error> {
    sqlx::query_scalar(
        r#"
        SELECT id
        FROM record_metadata
        WHERE topic_id = $1
          AND arbeidssoeker_id = $2
          AND (meldingstype = $3 OR meldingstype = $4)
        "#,
    )
    .bind(hendelselogg.id)
    .bind(arbeidssoeker_id.0)
    .bind(Meldingstype::HendelseIdentitetsnummerSammenslaatt)
    .bind(Meldingstype::HendelseArbeidssoekerIdFlettetInn)
    .fetch_all(conn)
    .await
}

/// Identitetsnumrene en sammenslåingshendelse nevner. `None` når innholdet
/// ikke er en sammenslåingshendelse.
pub fn identitetsnumre_i_sammenslaaing(innhold: &[u8]) -> Option<Vec<String>> {
    match serde_json::from_slice::<InterneHendelser>(innhold).ok()? {
        InterneHendelser::IdentitetsnummerSammenslaatt(h) => Some(
            std::iter::once(h.identitetsnummer)
                .chain(h.flyttede_identitetsnumre)
                .collect(),
        ),
        InterneHendelser::ArbeidssoekerIdFlettetInn(h) => Some(
            std::iter::once(h.identitetsnummer)
                .chain(h.kilde.identitetsnummer)
                .collect(),
        ),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn innhold_som_ikke_er_en_sammenslaaing_gir_none() {
        assert_eq!(identitetsnumre_i_sammenslaaing(b"ikke json"), None);
        assert_eq!(identitetsnumre_i_sammenslaaing(b"{}"), None);
    }
}
