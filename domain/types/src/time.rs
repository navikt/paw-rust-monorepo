//! Shared time parsing, formatting, and Serde adapters.

use std::fmt;

use ::time::{
    Date, OffsetDateTime, UtcOffset,
    format_description::{FormatItem, well_known::Rfc3339},
    macros::format_description,
};

const DATE_FORMAT: &[FormatItem<'static>] = format_description!("[year]-[month]-[day]");

/// Errors returned by the shared time parsing helpers.
#[derive(Debug)]
pub enum Error {
    /// The input is not a valid RFC 3339 timestamp.
    Parse(::time::error::Parse),
    /// The Unix timestamp is outside the range supported by `time`.
    UnixTimestamp(::time::error::ComponentRange),
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse(error) => write!(formatter, "invalid RFC 3339 timestamp: {error}"),
            Self::UnixTimestamp(error) => write!(formatter, "invalid Unix timestamp: {error}"),
        }
    }
}

impl std::error::Error for Error {}

/// Parses an RFC 3339 timestamp and normalizes it to UTC.
pub fn parse_rfc3339(value: &str) -> Result<OffsetDateTime, Error> {
    let parsed = if value.get(17..19) == Some("60") {
        // Preserve Chrono's input acceptance while clamping leap seconds explicitly.
        let mut normalized = value.to_owned();
        normalized.replace_range(17..19, "59");
        OffsetDateTime::parse(&normalized, &Rfc3339).map(|datetime| {
            datetime
                .replace_nanosecond(999_999_999)
                .expect("999_999_999 is a valid nanosecond")
        })
    } else {
        OffsetDateTime::parse(value, &Rfc3339)
    };
    parsed
        .map(|datetime| datetime.to_offset(UtcOffset::UTC))
        .map_err(Error::Parse)
}

/// Converts Unix milliseconds to a UTC timestamp.
pub fn from_unix_millis(value: i64) -> Result<OffsetDateTime, Error> {
    OffsetDateTime::from_unix_timestamp_nanos(i128::from(value) * 1_000_000)
        .map_err(Error::UnixTimestamp)
}

/// Formats a timestamp in UTC using Chrono Serde's 0/3/6/9-digit fraction precision.
pub fn format_rfc3339(value: OffsetDateTime) -> String {
    format!("{}Z", format_datetime(value.to_offset(UtcOffset::UTC)))
}

/// Formats a timestamp in UTC with exactly nine fractional digits.
pub fn format_rfc3339_nanos(value: OffsetDateTime) -> String {
    let value = value.to_offset(UtcOffset::UTC);
    format!("{}.{:09}Z", date_time_prefix(value), value.nanosecond())
}

/// Formats a timestamp with Chrono `to_rfc3339` precision and a numeric UTC offset.
pub fn format_rfc3339_offset(value: OffsetDateTime) -> String {
    format!(
        "{}{}",
        format_datetime(value),
        format_offset(value.offset())
    )
}

fn format_datetime(value: OffsetDateTime) -> String {
    format!(
        "{}{}",
        date_time_prefix(value),
        fraction(value.nanosecond())
    )
}

fn format_offset(offset: UtcOffset) -> String {
    let seconds = offset.whole_seconds();
    let sign = if seconds < 0 { '-' } else { '+' };
    let absolute = seconds.unsigned_abs();
    format!(
        "{sign}{:02}:{:02}",
        absolute / 3_600,
        (absolute % 3_600) / 60
    )
}

fn date_time_prefix(value: OffsetDateTime) -> String {
    let date = value.date();
    let time = value.time();
    format!(
        "{}-{:02}-{:02}T{:02}:{:02}:{:02}",
        format_year(date.year()),
        u8::from(date.month()),
        date.day(),
        time.hour(),
        time.minute(),
        time.second()
    )
}

fn format_year(year: i32) -> String {
    match year {
        0..=9_999 => format!("{year:04}"),
        i32::MIN..=-1 => format!("-{:04}", year.unsigned_abs()),
        _ => format!("+{year}"),
    }
}

fn format_date(value: Date) -> String {
    format!(
        "{}-{:02}-{:02}",
        format_year(value.year()),
        u8::from(value.month()),
        value.day()
    )
}

fn fraction(nanosecond: u32) -> String {
    let digits: usize = if nanosecond == 0 {
        return String::new();
    } else if nanosecond.is_multiple_of(1_000_000) {
        3
    } else if nanosecond.is_multiple_of(1_000) {
        6
    } else {
        9
    };
    format!(".{:0digits$}", nanosecond / 10_u32.pow(9 - digits as u32))
}

/// Serde adapters for UTC RFC 3339 timestamps.
pub mod utc {
    use ::time::OffsetDateTime;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S>(value: &OffsetDateTime, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&super::format_rfc3339(*value))
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<OffsetDateTime, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        super::parse_rfc3339(&value).map_err(serde::de::Error::custom)
    }
}

/// Serde adapters for optional UTC RFC 3339 timestamps.
pub mod optional_utc {
    use ::time::OffsetDateTime;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S>(value: &Option<OffsetDateTime>, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        value
            .as_ref()
            .map(|value| super::format_rfc3339(*value))
            .serialize(serializer)
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Option<OffsetDateTime>, D::Error>
    where
        D: Deserializer<'de>,
    {
        Option::<String>::deserialize(deserializer)?
            .map(|value| super::parse_rfc3339(&value).map_err(serde::de::Error::custom))
            .transpose()
    }
}

/// Serde adapters for `YYYY-MM-DD` dates.
pub mod date {
    use ::time::Date;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S>(value: &Date, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&super::format_date(*value))
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Date, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Date::parse(&value, super::DATE_FORMAT).map_err(serde::de::Error::custom)
    }
}

/// Serde adapters for optional `YYYY-MM-DD` dates.
pub mod optional_date {
    use ::time::Date;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S>(value: &Option<Date>, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        value
            .as_ref()
            .map(|value| super::format_date(*value))
            .serialize(serializer)
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Option<Date>, D::Error>
    where
        D: Deserializer<'de>,
    {
        Option::<String>::deserialize(deserializer)?
            .map(|value| Date::parse(&value, super::DATE_FORMAT).map_err(serde::de::Error::custom))
            .transpose()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::{Deserialize, Serialize};

    #[test]
    fn normalizes_utc_offsets_and_leap_seconds() {
        let cases = [
            ("2024-01-02T03:04:05Z", "2024-01-02T03:04:05Z"),
            ("2024-01-02T03:04:05+00:00", "2024-01-02T03:04:05Z"),
            ("2024-01-02T05:04:05+02:00", "2024-01-02T03:04:05Z"),
            ("2024-01-01T21:34:05-05:30", "2024-01-02T03:04:05Z"),
            ("2024-01-02t03:04:05z", "2024-01-02T03:04:05Z"),
            ("2024-01-02 03:04:05Z", "2024-01-02T03:04:05Z"),
            ("2024-01-02T03:04:05-00:00", "2024-01-02T03:04:05Z"),
            ("2016-12-31T23:59:60Z", "2016-12-31T23:59:59.999999999Z"),
            (
                "2016-12-31T23:59:60+00:00",
                "2016-12-31T23:59:59.999999999Z",
            ),
            (
                "2017-01-01T00:59:60+01:00",
                "2016-12-31T23:59:59.999999999Z",
            ),
            ("2024-01-01T12:34:60Z", "2024-01-01T12:34:59.999999999Z"),
        ];
        for (input, expected) in cases {
            assert_eq!(
                format_rfc3339(parse_rfc3339(input).unwrap()),
                expected,
                "{input}"
            );
        }
    }

    #[test]
    fn formats_golden_fraction_precision_and_offsets() {
        for (input, expected) in [
            ("2024-01-02T03:04:05Z", "2024-01-02T03:04:05Z"),
            ("2024-01-02T03:04:05.123Z", "2024-01-02T03:04:05.123Z"),
            ("2024-01-02T03:04:05.123456Z", "2024-01-02T03:04:05.123456Z"),
            (
                "2024-01-02T03:04:05.123456789Z",
                "2024-01-02T03:04:05.123456789Z",
            ),
        ] {
            assert_eq!(
                format_rfc3339(parse_rfc3339(input).expect("valid input")),
                expected
            );
        }

        let value = parse_rfc3339("2024-01-02T03:04:05.123Z").expect("valid input");
        assert_eq!(
            format_rfc3339_nanos(value),
            "2024-01-02T03:04:05.123000000Z"
        );
        assert_eq!(
            format_rfc3339_offset(value),
            "2024-01-02T03:04:05.123+00:00"
        );
    }

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Dates {
        #[serde(with = "date")]
        date: Date,
        #[serde(default, with = "optional_date")]
        optional: Option<Date>,
    }

    #[test]
    fn date_and_optional_date_have_golden_serde_behavior() {
        let date = Date::parse("2024-02-29", DATE_FORMAT).expect("valid date");
        let value = Dates {
            date,
            optional: None,
        };
        assert_eq!(
            serde_json::to_string(&value).unwrap(),
            r#"{"date":"2024-02-29","optional":null}"#
        );
        assert_eq!(
            serde_json::from_str::<Dates>(r#"{"date":"2024-02-29"}"#).unwrap(),
            value
        );
        assert!(serde_json::from_str::<Dates>("{}").is_err());

        for (year, expected) in [(-1, "-0001"), (10_000, "+10000")] {
            let date = Date::from_calendar_date(year, ::time::Month::January, 2).unwrap();
            let value = Dates {
                date,
                optional: Some(date),
            };
            assert_eq!(
                serde_json::to_string(&value).unwrap(),
                format!("{{\"date\":\"{expected}-01-02\",\"optional\":\"{expected}-01-02\"}}")
            );
        }
    }

    #[test]
    fn unix_milliseconds_cover_negative_and_extreme_values() {
        assert_eq!(
            format_rfc3339(from_unix_millis(-1).unwrap()),
            "1969-12-31T23:59:59.999Z"
        );
        assert!(from_unix_millis(i64::MIN).is_err());
        assert!(from_unix_millis(i64::MAX).is_err());
    }

    #[test]
    fn rejects_invalid_and_out_of_range_rfc3339() {
        for input in [
            "2024-02-30T03:04:05Z",
            "2024-01-02T25:04:05Z",
            "2024-01-02T03:04:05+24:00",
            "10000-01-02T03:04:05Z",
            "-0001-01-02T03:04:05Z",
        ] {
            assert!(parse_rfc3339(input).is_err(), "{input}");
        }
    }
}
