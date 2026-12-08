//! Jackson (`JavaTimeModule`) skriver `Instant` som desimale sekunder, for eksempel
//! `1770897349.305000000`. Heltall leses som sekunder (Jacksons standard), og
//! ISO-8601-tekst godtas også.

use serde::{Deserialize, Deserializer, Serializer, de};
use time::{Duration, OffsetDateTime};

pub fn serialize<S: Serializer>(dt: &OffsetDateTime, serializer: S) -> Result<S::Ok, S::Error> {
    let secs = dt.unix_timestamp() as f64 + f64::from(dt.nanosecond()) / 1_000_000_000.0;
    serializer.serialize_f64(secs)
}

pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<OffsetDateTime, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Instant {
        Seconds(i64),
        Fractional(f64),
        Text(String),
    }

    match Instant::deserialize(deserializer)? {
        Instant::Seconds(secs) => OffsetDateTime::from_unix_timestamp(secs).ok(),
        Instant::Fractional(secs) => from_fractional_seconds(secs),
        Instant::Text(text) => types::time::parse_rfc3339(&text).ok(),
    }
    .ok_or_else(|| de::Error::custom("ugyldig Instant"))
}

fn from_fractional_seconds(secs: f64) -> Option<OffsetDateTime> {
    if !secs.is_finite() {
        return None;
    }

    let whole = secs.floor();
    if whole < i64::MIN as f64 || whole >= 9_223_372_036_854_775_808.0 {
        return None;
    }
    let nanos = (((secs - whole) * 1_000_000_000.0).round() as u32).min(999_999_999);
    OffsetDateTime::from_unix_timestamp(whole as i64)
        .ok()?
        .checked_add(Duration::nanoseconds(i64::from(nanos)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Deserialize)]
    struct Wrapper(#[serde(with = "crate::instant")] OffsetDateTime);

    #[test]
    fn negative_fractional_seconds_are_preserved() {
        let value: Wrapper = serde_json::from_str("-0.5").unwrap();
        let expected = OffsetDateTime::from_unix_timestamp(-1)
            .unwrap()
            .checked_add(Duration::milliseconds(500))
            .unwrap();
        assert_eq!(value.0, expected);
    }

    #[test]
    fn timestamp_overflow_returns_error() {
        for value in ["1e100", "9223372036854775807"] {
            assert!(serde_json::from_str::<Wrapper>(value).is_err());
        }
    }
}
