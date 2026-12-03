use chrono::{DateTime, Utc};
use uuid::Uuid;

pub mod clients;
pub mod config;
pub mod mocks;
pub mod processor;
pub mod producer;
pub mod test_data;
mod test_kafka_producer;

pub fn uuid(s: &str) -> Uuid {
    Uuid::parse_str(s).expect("Malformed UUID")
}

pub fn timestamp(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s)
        .expect("Malformed timestamp")
        .to_utc()
}
