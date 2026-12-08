use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serializer};
use serde_with::{DeserializeAs, SerializeAs};
use time::{Date, Duration, macros::date};

/// `serde_with`-adapter for Epoch `date`: antall dager siden 1970-01-01 som `i32`.
pub struct EpochDate;

pub const EPOCH_DATE: Date = date!(1970 - 01 - 01);

impl SerializeAs<Date> for EpochDate {
    fn serialize_as<S: Serializer>(source: &Date, serializer: S) -> Result<S::Ok, S::Error> {
        let days = i32::try_from((*source - EPOCH_DATE).whole_days())
            .map_err(serde::ser::Error::custom)?;
        serializer.serialize_i32(days)
    }
}

impl<'de> DeserializeAs<'de, Date> for EpochDate {
    fn deserialize_as<D: Deserializer<'de>>(deserializer: D) -> Result<Date, D::Error> {
        let days = i32::deserialize(deserializer)?;
        EPOCH_DATE
            .checked_add(Duration::days(i64::from(days)))
            .ok_or_else(|| D::Error::custom("Epoch date utenfor gyldig område"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Serialize;
    use serde_with::serde_as;

    #[serde_as]
    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Wrapper(#[serde_as(as = "EpochDate")] Date);

    #[test]
    fn dager_siden_epoch() {
        for (dato, dager) in [
            (date!(1970 - 01 - 01), 0),
            (date!(1970 - 01 - 02), 1),
            (date!(1969 - 12 - 31), -1),
            (date!(2026 - 10 - 28), 20_754),
        ] {
            let value = apache_avro::to_value(Wrapper(dato)).unwrap();
            assert_eq!(value, apache_avro::types::Value::Int(dager));
            let tilbake: Wrapper =
                apache_avro::from_value(&apache_avro::types::Value::Date(dager)).unwrap();
            assert_eq!(tilbake.0, dato);
        }
    }

    #[test]
    fn avro_dato_utenfor_gyldig_omraade_gir_feil() {
        assert!(
            apache_avro::from_value::<Wrapper>(&apache_avro::types::Value::Date(i32::MAX)).is_err()
        );
    }
}
