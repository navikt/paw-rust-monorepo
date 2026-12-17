use crate::model::dto::bekreftelse::Bekreftelsesloesning;
use crate::model::dto::kontortilknytning::Kontortilknytning;
use crate::model::dto::ledighet_v2::LedighetV2;
use crate::model::dto::profilering::ProfilertTil;
use crate::model::dto::tiltak::Tiltak;
use serde::Serialize;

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
    pub egenvurdering: Option<ProfilertTil>,
    pub ledighet: Option<LedighetV2>,
    pub siste_relevante_tiltak: Option<Tiltak>,
    pub bekreftelseloesninger: Vec<Bekreftelsesloesning>,
    pub kontortilknytninger: Vec<Kontortilknytning>,
}
