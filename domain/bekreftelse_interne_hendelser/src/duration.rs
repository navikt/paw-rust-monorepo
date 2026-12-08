//! Jackson (`JavaTimeModule`) skriver `Duration` som desimale sekunder, for eksempel
//! `86400.000000000`. Heltall leses som sekunder.

use serde::{Deserialize, Deserializer, Serializer, de};
use time::Duration;

pub fn serialize<S: Serializer>(duration: &Duration, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_f64(duration.as_seconds_f64())
}

pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Duration, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Duration {
        Seconds(i64),
        Fractional(f64),
    }

    match Duration::deserialize(deserializer)? {
        Duration::Seconds(secs) => Some(time::Duration::seconds(secs)),
        Duration::Fractional(secs) => from_fractional_seconds(secs),
    }
    .ok_or_else(|| de::Error::custom("ugyldig Duration"))
}

fn from_fractional_seconds(secs: f64) -> Option<time::Duration> {
    if !secs.is_finite() {
        return None;
    }

    let whole = secs.floor();
    if whole < i64::MIN as f64 || whole >= 9_223_372_036_854_775_808.0 {
        return None;
    }
    let nanos = (((secs - whole) * 1_000_000_000.0).round() as u32).min(999_999_999);
    time::Duration::seconds(whole as i64).checked_add(time::Duration::nanoseconds(i64::from(nanos)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Deserialize)]
    struct Wrapper(#[serde(with = "crate::duration")] time::Duration);

    #[test]
    fn negative_fractional_seconds_are_preserved() {
        let value: Wrapper = serde_json::from_str("-0.5").unwrap();
        assert_eq!(value.0, time::Duration::milliseconds(-500));
    }

    #[test]
    fn duration_overflow_returns_error() {
        assert!(serde_json::from_str::<Wrapper>("1e100").is_err());
    }
}
