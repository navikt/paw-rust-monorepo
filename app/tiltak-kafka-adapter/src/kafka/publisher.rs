use crate::model::hendelse::{TiltakshistorikkHendelse, kafka_key};
use mulighetsrommet::tiltakshistorikk::TiltakshistorikkV1Response;
use rdkafka::ClientConfig;
use rdkafka::error::KafkaError;
use rdkafka::producer::{FutureProducer, FutureRecord};
use rdkafka::util::Timeout;
use std::future::Future;
use std::time::Duration;
use uuid::Uuid;

pub trait TiltakshistorikkPublisher {
    fn publiser(
        &self,
        periode_id: &Uuid,
        historikk: &TiltakshistorikkV1Response,
    ) -> impl Future<Output = anyhow::Result<()>> + Send;
}

pub struct LoggPublisher;

impl TiltakshistorikkPublisher for LoggPublisher {
    async fn publiser(
        &self,
        periode_id: &Uuid,
        historikk: &TiltakshistorikkV1Response,
    ) -> anyhow::Result<()> {
        tracing::info!(
            periode_id = %periode_id,
            antall_deltakelser = historikk.historikk.len(),
            "Hentet tiltakshistorikk"
        );
        Ok(())
    }
}

pub enum Melding<'a> {
    Verdi(&'a TiltakshistorikkHendelse),
    Tombstone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Leveranse {
    pub partition: i32,
    pub offset: i64,
}

#[derive(Debug, thiserror::Error)]
pub enum SendFeil {
    #[error("Kunne ikke serialisere hendelse: {0}")]
    Serialisering(#[from] serde_json::Error),
    #[error("Kafka-levering feilet: {0}")]
    Kafka(#[from] KafkaError),
}

pub trait HendelseSender {
    fn send(
        &self,
        arbeidssoeker_id: i64,
        melding: Melding<'_>,
    ) -> impl Future<Output = Result<Leveranse, SendFeil>> + Send;
}

const KONSUMENT_INNSTILLINGER: [&str; 13] = [
    "group.id",
    "session.timeout.ms",
    "auto.offset.reset",
    "enable.auto.commit",
    "fetch.max.bytes",
    "max.partition.fetch.bytes",
    "queued.min.messages",
    "queued.max.messages.kbytes",
    "fetch.min.bytes",
    "fetch.wait.max.ms",
    "fetch.queue.backoff.ms",
    "receive.message.max.bytes",
    "statistics.interval.ms",
];

pub fn producer_config(mut config: ClientConfig, publiser_timeout: Duration) -> ClientConfig {
    for key in KONSUMENT_INNSTILLINGER {
        config.remove(key);
    }
    config
        .set("acks", "all")
        .set("enable.idempotence", "true")
        .set(
            "message.timeout.ms",
            publiser_timeout.as_millis().to_string(),
        )
        .set("queue.buffering.max.kbytes", "1024")
        .set("queue.buffering.max.messages", "1000")
        .set("linger.ms", "0")
        .set("compression.type", "zstd");
    config
}

pub struct KafkaSender {
    producer: FutureProducer,
    topic: String,
    publiser_timeout: Duration,
}

impl KafkaSender {
    pub fn new(
        client_config: ClientConfig,
        topic: String,
        publiser_timeout: Duration,
    ) -> anyhow::Result<Self> {
        let producer = producer_config(client_config, publiser_timeout).create()?;
        Ok(Self {
            producer,
            topic,
            publiser_timeout,
        })
    }
}

impl HendelseSender for KafkaSender {
    #[tracing::instrument(skip_all, fields(tombstone = matches!(melding, Melding::Tombstone)))]
    async fn send(
        &self,
        arbeidssoeker_id: i64,
        melding: Melding<'_>,
    ) -> Result<Leveranse, SendFeil> {
        let key = kafka_key(arbeidssoeker_id);
        let payload = match melding {
            Melding::Verdi(hendelse) => Some(hendelse.payload()?),
            Melding::Tombstone => None,
        };
        let mut record = FutureRecord::<[u8], Vec<u8>>::to(&self.topic).key(&key[..]);
        if let Some(payload) = payload.as_ref() {
            record = record.payload(payload);
        }
        let delivery = self
            .producer
            .send(record, Timeout::After(self.publiser_timeout))
            .await
            .map_err(|(err, _)| SendFeil::Kafka(err))?;
        tracing::debug!(
            partition = delivery.partition,
            offset = delivery.offset,
            "Melding levert"
        );
        Ok(Leveranse {
            partition: delivery.partition,
            offset: delivery.offset,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn producer_config_fjerner_konsumentinnstillinger_og_setter_levering() {
        let mut client_config = ClientConfig::new();
        client_config
            .set("bootstrap.servers", "localhost:9092")
            .set("group.id", "gruppe")
            .set("enable.auto.commit", "false");

        let config = producer_config(client_config, Duration::from_secs(10));

        assert_eq!(config.get("group.id"), None);
        assert_eq!(config.get("enable.auto.commit"), None);
        assert_eq!(config.get("bootstrap.servers"), Some("localhost:9092"));
        assert_eq!(config.get("acks"), Some("all"));
        assert_eq!(config.get("enable.idempotence"), Some("true"));
        assert_eq!(config.get("message.timeout.ms"), Some("10000"));
    }
}
