use crate::leesah::opplysninger::common::adresse::{
    Matrikkeladresse, UkjentBosted, UtenlandskAdresse, Vegadresse,
};
use avro_types::date::EpochDate;
use serde::{Deserialize, Serialize};
use serde_with::serde_as;

#[serde_as]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bostedsadresse {
    #[serde_as(as = "Option<EpochDate>")]
    pub angitt_flyttedato: Option<time::Date>,
    #[serde_as(as = "Option<EpochDate>")]
    pub gyldig_fra_og_med: Option<time::Date>,
    #[serde_as(as = "Option<EpochDate>")]
    pub gyldig_til_og_med: Option<time::Date>,
    pub co_adressenavn: Option<String>,
    pub vegadresse: Option<Vegadresse>,
    pub matrikkeladresse: Option<Matrikkeladresse>,
    pub utenlandsk_adresse: Option<UtenlandskAdresse>,
    pub ukjent_bosted: Option<UkjentBosted>,
}
