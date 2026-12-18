use crate::model::dto::kontortilknytning::Kontortilknytning;
use crate::model::dto::ledighetsperiode::{Ledighetsperiode, LedighetsperiodeKompakt};
use serde::Serialize;

#[serde_with::skip_serializing_none]
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Arbeidssoeker {
    pub id: i64,
    pub aktor_id: String,
    pub identitetsnummer: String,
    pub fornavn: Option<String>,
    pub mellomnavn: Option<String>,
    pub etternavn: Option<String>,
    pub ledighetsperioder: Vec<Ledighetsperiode>,
    pub kontortilknytninger: Vec<Kontortilknytning>,
}

impl Arbeidssoeker {
    pub fn from_identer(id: i64, aktor_id: String, identitetsnummer: String) -> Self {
        Self {
            id,
            aktor_id,
            identitetsnummer,
            fornavn: None,
            mellomnavn: None,
            etternavn: None,
            ledighetsperioder: Vec::new(),
            kontortilknytninger: Vec::new(),
        }
    }
}

#[serde_with::skip_serializing_none]
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArbeidssoekerKompakt {
    pub id: i64,
    pub aktor_id: String,
    pub identitetsnummer: String,
    pub fornavn: Option<String>,
    pub mellomnavn: Option<String>,
    pub etternavn: Option<String>,
    pub ledighetsperioder: Vec<LedighetsperiodeKompakt>,
    pub kontortilknytninger: Vec<Kontortilknytning>,
}
