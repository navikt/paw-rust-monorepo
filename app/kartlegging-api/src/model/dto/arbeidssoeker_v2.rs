use crate::model::dto::bekreftelse::Bekreftelsesloesning;
use crate::model::dto::kontortilknytning::Kontortilknytning;
use crate::model::dto::profilering::ProfilertTil;
use crate::model::dto::tiltak::Tiltak;
use serde::Serialize;
use time::{Date, OffsetDateTime};

#[serde_with::skip_serializing_none]
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArbeidssoekerV2 {
    pub id: i64,
    pub aktor_id: String,
    pub identitetsnummer: String,
    pub fornavn: Option<String>,
    pub mellomnavn: Option<String>,
    pub etternavn: Option<String>,
    #[serde(default, with = "::types::time::optional_utc")]
    pub periode_startet: Option<OffsetDateTime>,
    #[serde(default, with = "::types::time::optional_utc")]
    pub aktiv_periode_startet: Option<OffsetDateTime>,
    #[serde(default, with = "::types::time::optional_utc")]
    pub siste_bekreftelse_levert: Option<OffsetDateTime>,
    #[serde(default, with = "::types::time::optional_date")]
    pub ikke_jobbet_siden: Option<Date>,
    #[serde(default, with = "::types::time::optional_date")]
    pub helt_ledig_siden: Option<Date>,
    pub egenvurdert_til: Option<ProfilertTil>,
    pub bekreftelse_paa_vegne_av: Vec<Bekreftelsesloesning>,
    pub siste_relevante_tiltak: Option<Tiltak>,
    pub kontortilknytninger: Vec<Kontortilknytning>,
}
