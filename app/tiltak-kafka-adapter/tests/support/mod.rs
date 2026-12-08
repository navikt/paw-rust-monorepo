use time::OffsetDateTime;
use types::time::parse_rfc3339;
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

pub fn timestamp(s: &str) -> OffsetDateTime {
    parse_rfc3339(s).expect("Malformed timestamp")
}
