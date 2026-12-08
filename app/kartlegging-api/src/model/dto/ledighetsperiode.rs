use crate::model::dao::ledighetsperiode_kompakt::LedighetsperiodeKompaktRow;
use crate::model::dto::bekreftelse::{Bekreftelse, Bekreftelsesloesning};
use crate::model::dto::egenvurdering::Egenvurdering;
use crate::model::dto::opplysninger::Opplysninger;
use crate::model::dto::periode::Periode;
use crate::model::dto::profilering::{Profilering, ProfilertTil};
use serde::Serialize;
use std::str::FromStr;
use time::OffsetDateTime;
use uuid::Uuid;

#[serde_with::skip_serializing_none]
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Ledighetsperiode {
    #[serde(default, with = "::types::time::optional_utc")]
    pub ledig_siden: Option<OffsetDateTime>,
    pub periode: Option<Periode>,
    pub opplysninger: Option<Opplysninger>,
    pub profilering: Option<Profilering>,
    pub egenvurdering: Option<Egenvurdering>,
    pub bekreftelse: Option<Bekreftelse>,
    pub bekreftelse_paa_vegne_av: Vec<Bekreftelsesloesning>,
}

#[serde_with::skip_serializing_none]
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LedighetsperiodeKompakt {
    pub periode_id: Uuid,
    #[serde(default, with = "::types::time::optional_utc")]
    pub ledig_siden: Option<OffsetDateTime>,
    #[serde(with = "::types::time::utc")]
    pub periode_startet: OffsetDateTime,
    #[serde(default, with = "::types::time::optional_utc")]
    pub periode_avsluttet: Option<OffsetDateTime>,
    pub egenvurdert_til: Option<ProfilertTil>,
    pub bekreftelse_har_jobbet: Option<bool>,
    pub bekreftelse_vil_fortsette: Option<bool>,
    pub bekreftelse_paa_vegne_av: Vec<Bekreftelsesloesning>,
}

impl From<&LedighetsperiodeKompaktRow> for LedighetsperiodeKompakt {
    fn from(row: &LedighetsperiodeKompaktRow) -> Self {
        let egenvurdert_til = row
            .egenvurdert_til
            .clone()
            .map(|s| ProfilertTil::from_str(&s).expect("Malformed ProfilertTil enum value"));
        let bekreftelse_paa_vegne_av = if row.bekreftelse_paa_vegne_av.is_empty() {
            // Legge til default på-vegne-av
            vec![Bekreftelsesloesning::Arbeidssoekerregisteret]
        } else {
            row.bekreftelse_paa_vegne_av
                .iter()
                .map(|s| Bekreftelsesloesning::from_str(s).unwrap())
                .collect()
        };
        Self {
            periode_id: row.periode_id,
            ledig_siden: row.arbeidsledig_fra,
            periode_startet: row.arbeidssoeker_fra,
            periode_avsluttet: row.arbeidssoeker_til,
            egenvurdert_til,
            bekreftelse_har_jobbet: row.bekreftelse_har_jobbet,
            bekreftelse_vil_fortsette: row.bekreftelse_vil_fortsette,
            bekreftelse_paa_vegne_av,
        }
    }
}
