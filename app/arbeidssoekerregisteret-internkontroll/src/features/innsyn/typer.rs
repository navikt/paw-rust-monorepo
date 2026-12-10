//! Typer for innsyn som ikke finnes andre steder. Egne typer gjør at et
//! topic-ID, en partisjon og en offset ikke kan forveksles med hverandre.

use std::fmt;

/// Primærnøkkelen i tabellen `topic`, som `record_metadata.topic_id` peker på.
#[derive(Debug, Clone, Copy, PartialEq, Eq, sqlx::Type)]
#[sqlx(transparent)]
pub struct TopicId(i16);

/// Partisjonsnummer i Kafka.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, sqlx::Type)]
#[sqlx(transparent)]
pub struct Partisjon(i32);

impl Partisjon {
    pub const fn new(verdi: i32) -> Self {
        Self(verdi)
    }

    pub const fn verdi(self) -> i32 {
        self.0
    }
}

impl fmt::Display for Partisjon {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// Offset i en Kafka-partisjon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, sqlx::Type)]
#[sqlx(transparent)]
pub struct Offset(i64);

impl Offset {
    pub const fn new(verdi: i64) -> Self {
        Self(verdi)
    }

    pub const fn verdi(self) -> i64 {
        self.0
    }
}

impl fmt::Display for Offset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// Kafka-tidspunktet til en melding, i millisekunder siden epoken, som i
/// `record_metadata.record_timestamp_ms`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, sqlx::Type)]
#[sqlx(transparent)]
pub struct KafkaTidspunkt(i64);

/// Et topic med både navnet i Kafka og ID-en i databasen.
#[derive(Debug, Clone, Copy)]
pub struct Topic {
    pub navn: &'static str,
    pub id: TopicId,
}
