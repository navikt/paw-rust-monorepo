use avro_types::date::EpochDate;
use serde::{Deserialize, Serialize};
use serde_with::serde_as;
use time::Date;

#[serde_as]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Foedselsdato {
    pub foedselsaar: Option<i32>,
    #[serde(default)]
    #[serde_as(as = "Option<EpochDate>")]
    pub foedselsdato: Option<Date>,
}

#[cfg(test)]
mod tests {
    use super::Foedselsdato;

    #[test]
    fn missing_birth_date_defaults_to_none() {
        let value: Foedselsdato = serde_json::from_str("{}").unwrap();

        assert_eq!(value.foedselsdato, None);
    }

    #[test]
    fn epoch_date_numeric_fixture_roundtrips() {
        let value: Foedselsdato = serde_json::from_str(r#"{"foedselsdato":1}"#).unwrap();

        assert_eq!(
            serde_json::to_string(&value).unwrap(),
            r#"{"foedselsaar":null,"foedselsdato":1}"#
        );
    }
}
