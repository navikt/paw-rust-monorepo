use serde::{Deserialize, Deserializer, Serializer, de};
use time::OffsetDateTime;

pub fn serialize<S>(dt: &OffsetDateTime, serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    let timestamp = dt.unix_timestamp() as f64 + (dt.nanosecond() as f64 / 1_000_000_000.0);
    serializer.serialize_f64(timestamp)
}

pub fn deserialize<'de, D>(deserializer: D) -> Result<OffsetDateTime, D::Error>
where
    D: Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Timestamp {
        Millis(i64),
        Seconds(f64),
    }

    match Timestamp::deserialize(deserializer)? {
        Timestamp::Millis(millis) => {
            ::types::time::from_unix_millis(millis).map_err(de::Error::custom)
        }
        Timestamp::Seconds(secs) => {
            if !secs.is_finite() {
                return Err(de::Error::custom("Invalid timestamp"));
            }

            let whole_seconds = secs.floor();
            if whole_seconds < i64::MIN as f64 || whole_seconds >= i64::MAX as f64 {
                return Err(de::Error::custom("Invalid timestamp"));
            }

            let whole_seconds = whole_seconds as i64;
            let nanoseconds = ((secs - whole_seconds as f64) * 1_000_000_000.0).round() as i128;
            let timestamp_nanos = i128::from(whole_seconds) * 1_000_000_000 + nanoseconds;
            OffsetDateTime::from_unix_timestamp_nanos(timestamp_nanos).map_err(de::Error::custom)
        }
    }
}
