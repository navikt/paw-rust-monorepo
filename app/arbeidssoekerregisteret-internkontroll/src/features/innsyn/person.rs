//! Personen bak et identitetsnummer: alle identitetsnumre og arbeidssøker-ID-er,
//! funnet ved å gjenta steg 1, 2 og 2b til det ikke dukker opp noe nytt.
//!
//! Eksempel: identitetsnummer A gir ID 1 (steg 1). ID 1 har også hendelser med
//! B (steg 2). B gir ID 2, som har hendelser med A og B. Ingenting nytt, så
//! personen er {A, B} og {1, 2}.

use std::collections::BTreeSet;

use sqlx::PgConnection;
use types::identitetsnummer::Identitetsnummer;

use super::{
    arbeidssoeker_ider::finn_arbeidssoeker_ider,
    identitetsnumre::{IdentitetsnumreFeil, finn_identitetsnumre},
    sammenslaainger::{SammenslaaingFeil, finn_identitetsnumre_fra_sammenslaainger},
    typer::Topic,
};
use types::arbeidssoeker_id::ArbeidssoekerId;

/// Øvre grense for identitetsnumre per person. Blir den nådd, er noe galt i
/// dataene, og uttrekket stoppes i stedet for å ta med andre personer.
pub const MAKS_IDENTITETSNUMRE: usize = 20;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Person {
    pub identitetsnumre: BTreeSet<Identitetsnummer>,
    pub arbeidssoeker_ider: BTreeSet<ArbeidssoekerId>,
}

#[derive(Debug, thiserror::Error)]
pub enum PersonFeil {
    #[error("fant mer enn {MAKS_IDENTITETSNUMRE} identitetsnumre, uttrekket er stoppet")]
    ForMangeIdentitetsnumre,
    #[error(transparent)]
    Identitetsnumre(#[from] IdentitetsnumreFeil),
    #[error(transparent)]
    Sammenslaaing(#[from] SammenslaaingFeil),
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

#[tracing::instrument(skip_all)]
pub async fn finn_person(
    conn: &mut PgConnection,
    hendelselogg: Topic,
    identitetsnummer: &Identitetsnummer,
) -> Result<Person, PersonFeil> {
    let mut person = Person::default();
    let mut ikke_sjekket = vec![identitetsnummer.clone()];
    while let Some(identitetsnummer) = ikke_sjekket.pop() {
        if !person.identitetsnumre.insert(identitetsnummer.clone()) {
            continue;
        }
        if person.identitetsnumre.len() > MAKS_IDENTITETSNUMRE {
            return Err(PersonFeil::ForMangeIdentitetsnumre);
        }
        // Steg 1
        let arbeidssoeker_ider =
            finn_arbeidssoeker_ider(&mut *conn, hendelselogg, &identitetsnummer).await?;
        for arbeidssoeker_id in arbeidssoeker_ider {
            if !person.arbeidssoeker_ider.insert(arbeidssoeker_id) {
                continue;
            }
            // Steg 2 og 2b
            let mut funnet =
                finn_identitetsnumre(&mut *conn, hendelselogg, arbeidssoeker_id).await?;
            funnet.extend(
                finn_identitetsnumre_fra_sammenslaainger(
                    &mut *conn,
                    hendelselogg,
                    arbeidssoeker_id,
                )
                .await?,
            );
            ikke_sjekket.extend(
                funnet
                    .into_iter()
                    .filter(|i| !person.identitetsnumre.contains(i)),
            );
        }
    }
    Ok(person)
}
