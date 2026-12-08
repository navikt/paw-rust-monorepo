use crate::leesah::opplysninger::common::adresse::{Matrikkeladresse, UkjentBosted, Vegadresse};
use avro_types::date::EpochDate;
use serde::{Deserialize, Serialize};
use serde_with::serde_as;

#[serde_as]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeltBosted {
    #[serde_as(as = "EpochDate")]
    pub startdato_for_kontrakt: time::Date,
    #[serde_as(as = "Option<EpochDate>")]
    pub sluttdato_for_kontrakt: Option<time::Date>,
    pub co_adressenavn: Option<String>,
    pub vegadresse: Option<Vegadresse>,
    pub matrikkeladresse: Option<Matrikkeladresse>,
    pub ukjent_bosted: Option<UkjentBosted>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manglende_sluttdato_for_kontrakt_blir_none() {
        let json = r#"{"startdatoForKontrakt":19723}"#;
        let delt_bosted: DeltBosted = serde_json::from_str(json).unwrap();

        assert_eq!(
            delt_bosted.startdato_for_kontrakt,
            time::macros::date!(2024 - 01 - 01)
        );
        assert_eq!(delt_bosted.sluttdato_for_kontrakt, None);
    }
}
