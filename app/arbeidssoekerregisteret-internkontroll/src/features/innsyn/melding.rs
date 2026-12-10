//! Én melding slik `record_metadata` beskriver den: hvor den ligger i Kafka og
//! når den ble skrevet. Innholdet hentes for seg, i `innhold.rs` eller fra Kafka.
//! Stegene leser `Melding` direkte fra SQL; kolonnene får feltnavnene med `AS`.

use sqlx::FromRow;

use super::typer::{KafkaTidspunkt, Offset, Partisjon};
use crate::features::innlesing::metadata::record_metadata_id::RecordMetadataId;

#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct Melding {
    pub id: RecordMetadataId,
    pub partisjon: Partisjon,
    pub offset: Offset,
    /// Brukes bare til sortering.
    pub kafka_tidspunkt: Option<KafkaTidspunkt>,
}

/// Sorterer på Kafka-tidspunkt, så partisjon og offset, og fjerner
/// duplikater. En melding kan bli funnet to ganger når den treffer flere ID-er.
pub fn sorter(meldinger: &mut Vec<Melding>) {
    meldinger.sort_by_key(|m| (m.kafka_tidspunkt, m.partisjon, m.offset));
    meldinger.dedup_by_key(|m| m.id);
}
