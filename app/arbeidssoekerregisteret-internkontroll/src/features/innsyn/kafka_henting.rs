//! Steg 8: (topic, partisjon, offset) → meldingen fra Kafka.
//!
//! Henter nøyaktig de meldingene steg 6 fant, uten å søke gjennom topicet.
//! Consumeren har en tilfeldig `group.id`, committer aldri og blir kastet
//! etter bruk, så den påvirker ikke innlesingen.
//!
//! Kontrollen her: meldingen Kafka gir tilbake, skal ha nøyaktig den offseten
//! vi ba om. Kompaktering eller retention kan gi hull, og da gir Kafka neste
//! melding. Den kan gjelde en annen person, så uttrekket stoppes.

use std::time::{Duration, Instant};

use paw_kafka::kafka_config::KafkaConfig;
use rdkafka::{
    ClientConfig, Message, TopicPartitionList,
    consumer::{BaseConsumer, Consumer},
};

use super::typer::{Offset, Partisjon};

/// Hvor lenge vi venter på én melding.
const TIDSAVBRUDD: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Plassering {
    pub topic: &'static str,
    pub partisjon: Partisjon,
    pub offset: Offset,
}

#[derive(Debug, thiserror::Error)]
pub enum KafkaHentingFeil {
    #[error("kunne ikke lage Kafka-consumer: {0}")]
    Oppsett(String),
    #[error("Kafka-feil ved henting fra partisjon {partisjon}, offset {offset}: {feil}")]
    Kafka {
        partisjon: Partisjon,
        offset: Offset,
        feil: String,
    },
    #[error("fikk ingen melding fra partisjon {partisjon}, offset {offset} innen {TIDSAVBRUDD:?}")]
    Tidsavbrudd {
        partisjon: Partisjon,
        offset: Offset,
    },
    #[error("ba om offset {forventet} på partisjon {partisjon}, men fikk {fikk}")]
    FeilOffset {
        partisjon: Partisjon,
        forventet: Offset,
        fikk: Offset,
    },
    #[error("hentingen ble avbrutt: {0}")]
    Avbrutt(String),
}

/// Henter innholdet for hver plassering, i samme rekkefølge. `None` betyr at
/// meldingen er en tombstone.
pub async fn hent_fra_kafka(
    kafka_config: KafkaConfig,
    plasseringer: Vec<Plassering>,
) -> Result<Vec<Option<Vec<u8>>>, KafkaHentingFeil> {
    if plasseringer.is_empty() {
        return Ok(Vec::new());
    }
    tokio::task::spawn_blocking(move || {
        let consumer = ny_consumer(&kafka_config)?;
        plasseringer
            .iter()
            .map(|plassering| hent_en(&consumer, plassering))
            .collect()
    })
    .await
    .map_err(|feil| KafkaHentingFeil::Avbrutt(feil.to_string()))?
}

fn ny_consumer(kafka_config: &KafkaConfig) -> Result<BaseConsumer, KafkaHentingFeil> {
    let mut config: ClientConfig = kafka_config
        .rdkafka_client_config()
        .map_err(|feil| KafkaHentingFeil::Oppsett(feil.to_string()))?;
    config
        .set(
            "group.id",
            format!("internkontroll-innsyn-{}", uuid::Uuid::new_v4()),
        )
        .set("enable.auto.commit", "false")
        // Finnes ikke offseten lenger, skal Kafka gi feil, ikke hoppe til
        // første eller siste melding.
        .set("auto.offset.reset", "error");
    config
        .create()
        .map_err(|feil| KafkaHentingFeil::Oppsett(feil.to_string()))
}

fn hent_en(
    consumer: &BaseConsumer,
    plassering: &Plassering,
) -> Result<Option<Vec<u8>>, KafkaHentingFeil> {
    let Plassering {
        topic,
        partisjon,
        offset,
    } = *plassering;
    let kafka_feil = |feil: rdkafka::error::KafkaError| KafkaHentingFeil::Kafka {
        partisjon,
        offset,
        feil: feil.to_string(),
    };

    let mut tildeling = TopicPartitionList::new();
    tildeling
        .add_partition_offset(
            topic,
            partisjon.verdi(),
            rdkafka::Offset::Offset(offset.verdi()),
        )
        .map_err(kafka_feil)?;
    consumer.assign(&tildeling).map_err(kafka_feil)?;

    let frist = Instant::now() + TIDSAVBRUDD;
    loop {
        let gjenstaar = frist.saturating_duration_since(Instant::now());
        if gjenstaar.is_zero() {
            return Err(KafkaHentingFeil::Tidsavbrudd { partisjon, offset });
        }
        let Some(resultat) = consumer.poll(gjenstaar) else {
            continue;
        };
        let melding = resultat.map_err(kafka_feil)?;
        if melding.topic() != topic || melding.partition() != partisjon.verdi() {
            continue;
        }
        let fikk = Offset::new(melding.offset());
        if fikk != offset {
            return Err(KafkaHentingFeil::FeilOffset {
                partisjon,
                forventet: offset,
                fikk,
            });
        }
        return Ok(melding.payload().map(<[u8]>::to_vec));
    }
}
