use crate::kafka::factory::create_kafka_producer;
use crate::model::hendelse::{TiltakshistorikkHendelse, kafka_key};
use paw_kafka::kafka_config::KafkaConfig;
use rdkafka::error::KafkaError;
use rdkafka::producer::{FutureProducer, FutureRecord};
use rdkafka::util::Timeout;
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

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

pub trait HendelseProducer {
    fn send(
        &self,
        arbeidssoeker_id: i64,
        melding: Melding<'_>,
    ) -> impl Future<Output = Result<Leveranse, SendFeil>> + Send;
}

pub struct KafkaHendelseProducer {
    producer: FutureProducer,
    topic: String,
    publiser_timeout: Duration,
}

impl KafkaHendelseProducer {
    pub fn new(
        kafka_config: &KafkaConfig,
        topic: String,
        publiser_timeout: Duration,
    ) -> anyhow::Result<Arc<Self>> {
        let producer = create_kafka_producer(kafka_config, publiser_timeout)?;
        Ok(Arc::new(Self {
            producer,
            topic,
            publiser_timeout,
        }))
    }
}

impl HendelseProducer for KafkaHendelseProducer {
    #[tracing::instrument(skip_all)]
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

        let record = match payload.as_ref() {
            Some(p) => FutureRecord::<[u8], Vec<u8>>::to(&self.topic)
                .key(&key[..])
                .payload(p),
            None => FutureRecord::<[u8], Vec<u8>>::to(&self.topic).key(&key[..]),
        };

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
