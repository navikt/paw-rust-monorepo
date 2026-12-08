use crate::model::dto::bekreftelse::Bekreftelsesloesning;
use crate::model::dto::kontortilknytning::Kontortilknytning;
use crate::model::dto::profilering::ProfilertTil;
use crate::model::dto::tiltak::Tiltak;
use serde::Serialize;
use time::OffsetDateTime;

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
    pub arbeidssoeker_siden: Option<OffsetDateTime>,
    #[serde(default, with = "::types::time::optional_utc")]
    pub siste_periode_startet: Option<OffsetDateTime>,
    pub egenvurdert_til: Option<ProfilertTil>,
    pub bekreftelse_paa_vegne_av: Vec<Bekreftelsesloesning>,
    pub siste_relevante_tiltak: Option<Tiltak>,
    pub kontortilknytninger: Vec<Kontortilknytning>,
}

impl ArbeidssoekerV2 {
    pub fn new(
        id: i64,
        aktor_id: String,
        identitetsnummer: String,
        fornavn: Option<String>,
        mellomnavn: Option<String>,
        etternavn: Option<String>,
        arbeidssoeker_siden: Option<OffsetDateTime>,
        siste_periode_startet: Option<OffsetDateTime>,
        egenvurdert_til: Option<ProfilertTil>,
        bekreftelse_paa_vegne_av: Vec<Bekreftelsesloesning>,
        siste_relevante_tiltak: Option<Tiltak>,
        kontortilknytninger: Vec<Kontortilknytning>,
    ) -> Self {
        Self {
            id,
            aktor_id,
            identitetsnummer,
            fornavn,
            mellomnavn,
            etternavn,
            arbeidssoeker_siden,
            siste_periode_startet,
            egenvurdert_til,
            bekreftelse_paa_vegne_av,
            siste_relevante_tiltak,
            kontortilknytninger,
        }
    }
}
