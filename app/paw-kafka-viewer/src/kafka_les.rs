use std::{sync::Arc, time::Duration};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use chrono::{DateTime, Utc};
use rdkafka::{
    ClientConfig,
    consumer::{BaseConsumer, Consumer},
    message::{Headers, Message, Timestamp},
    topic_partition_list::{Offset, TopicPartitionList},
};
use schema_registry_converter::async_impl::{avro::AvroDecoder, schema_registry::SrSettings};
use tokio::sync::{Semaphore, mpsc};
use tracing::{info, warn};

use paw_kafka::kafka_config::KafkaConfig;
use paw_rust_base::env::RuntimeEnv;

#[derive(Clone)]
pub enum Filter {
    Alle,
    TraceId(String),
    Regex(regex::Regex),
}

pub struct Søk {
    pub topic: String,
    pub partisjon: i32,
    pub fra_offset: i64,
    pub maks_treff: usize,
    pub filter: Filter,
}

#[derive(Clone)]
pub struct Header {
    pub navn: String,
    pub verdi: String,
}

pub struct RåRecord {
    pub topic: String,
    pub tidspunkt_ms: Option<i64>,
    pub offset: i64,
    pub partisjon: i32,
    pub tidspunkt: Option<String>,
    pub headere: Vec<Header>,
    pub nokkel: String,
    pub verdi: String,
}

pub enum Hendelse {
    Treff(RåRecord),
    Fremdrift { offset: i64, high: i64 },
    Ferdig { skannet: u64, treff: usize },
    Feil,
}

#[derive(Debug, thiserror::Error)]
pub enum SchemaRegistryConfigError {
    #[error("missing environment variable {0}")]
    MissingEnvVar(&'static str),
    #[error("invalid schema registry settings: {0}")]
    Invalid(String),
}

fn env_var(name: &'static str) -> Result<String, SchemaRegistryConfigError> {
    std::env::var(name).map_err(|_| SchemaRegistryConfigError::MissingEnvVar(name))
}

pub fn create_schema_registry_settings(
    runtime_env: &RuntimeEnv,
) -> Result<SrSettings, SchemaRegistryConfigError> {
    match runtime_env {
        RuntimeEnv::Local => {
            let url = std::env::var("KAFKA_SCHEMA_REGISTRY")
                .unwrap_or_else(|_| "http://localhost:8081".into());
            Ok(SrSettings::new(url))
        }
        _ => {
            let password = env_var("KAFKA_SCHEMA_REGISTRY_PASSWORD")?;
            SrSettings::new_builder(env_var("KAFKA_SCHEMA_REGISTRY")?)
                .set_basic_authorization(&env_var("KAFKA_SCHEMA_REGISTRY_USER")?, Some(&password))
                .build()
                .map_err(|e| SchemaRegistryConfigError::Invalid(e.to_string()))
        }
    }
}

enum RåHendelse {
    Record(
        i64,
        i32,
        Option<String>,
        Vec<Header>,
        Option<Vec<u8>>,
        Option<Vec<u8>>,
    ),
    Fremdrift(i64, i64),
    Ferdig(u64, i64, i64),
    Feil,
}

pub fn start_sok(
    sok: Søk,
    kafka_config: KafkaConfig,
    avro: Arc<AvroDecoder<'static>>,
    semaphore: Arc<Semaphore>,
) -> mpsc::Receiver<Hendelse> {
    let (ut, mottaker) = mpsc::channel(24);
    tokio::spawn(async move {
        let permit = match semaphore.acquire_owned().await {
            Ok(permit) => permit,
            Err(_) => {
                let _ = ut.send(Hendelse::Feil).await;
                return;
            }
        };
        let (rå_ut, mut rå_mottaker) = mpsc::channel(24);
        let skann_sok = sok.clone_for_skann();
        let skann = tokio::task::spawn_blocking(move || skann(skann_sok, kafka_config, rå_ut));
        let mut treff = 0;
        let mut siste_offset = sok.fra_offset;
        let mut high = sok.fra_offset;
        let mut skannet = 0;
        let modus = match &sok.filter {
            Filter::Alle => "antall",
            Filter::TraceId(_) => "trace",
            Filter::Regex(_) => "regex",
        };
        while let Some(hendelse) = rå_mottaker.recv().await {
            match hendelse {
                RåHendelse::Record(offset, partisjon, tidspunkt, headere, nokkel, verdi) => {
                    siste_offset = offset;
                    let body = dekod(verdi.as_deref(), &avro).await;
                    if let Filter::Regex(regex) = &sok.filter
                        && !regex.is_match(&body.0)
                    {
                        continue;
                    }
                    treff += 1;
                    let record = RåRecord {
                        topic: sok.topic.clone(),
                        tidspunkt_ms: tidspunkt.as_deref().and_then(|t| {
                            DateTime::parse_from_rfc3339(t)
                                .ok()
                                .map(|d| d.timestamp_millis())
                        }),
                        offset,
                        partisjon,
                        tidspunkt,
                        headere,
                        nokkel: dekod_bytes(nokkel.as_deref(), &avro).await.1,
                        verdi: body.1,
                    };
                    if ut.send(Hendelse::Treff(record)).await.is_err() {
                        break;
                    }
                    if treff >= sok.maks_treff {
                        break;
                    }
                }
                RåHendelse::Fremdrift(offset, high_offset) => {
                    high = high_offset;
                    if ut
                        .send(Hendelse::Fremdrift {
                            offset,
                            high: high_offset,
                        })
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
                RåHendelse::Ferdig(antall, high_offset, siste) => {
                    skannet = antall;
                    high = high_offset;
                    siste_offset = siste;
                    break;
                }
                RåHendelse::Feil => {
                    let _ = ut.send(Hendelse::Feil).await;
                    break;
                }
            }
        }
        drop(rå_mottaker);
        if let Err(error) = skann.await {
            warn!("Kafka-skanning stoppet: {error}");
        }
        info!(
            topic = %sok.topic,
            partisjon = sok.partisjon,
            fra_offset = sok.fra_offset,
            til_offset = high.max(siste_offset),
            modus,
            antall_treff = treff,
            "Kafka-søk ferdig"
        );
        let _ = ut.send(Hendelse::Ferdig { skannet, treff }).await;
        drop(permit);
    });
    mottaker
}

trait KlonSøk {
    fn clone_for_skann(&self) -> Søk;
}

impl KlonSøk for Søk {
    fn clone_for_skann(&self) -> Søk {
        Søk {
            topic: self.topic.clone(),
            partisjon: self.partisjon,
            fra_offset: self.fra_offset,
            maks_treff: self.maks_treff,
            filter: self.filter.clone(),
        }
    }
}

fn skann(sok: Søk, kafka_config: KafkaConfig, ut: mpsc::Sender<RåHendelse>) {
    let resultat = (|| -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let mut client_config: ClientConfig = kafka_config.rdkafka_client_config()?;
        client_config
            .set(
                "group.id",
                format!("paw-kafka-viewer-{}", uuid::Uuid::new_v4()),
            )
            .set("enable.auto.commit", "false")
            .set("enable.partition.eof", "true");
        let consumer: BaseConsumer = client_config.create()?;
        let (low, high) =
            consumer.fetch_watermarks(&sok.topic, sok.partisjon, Duration::from_secs(10))?;
        let start = sok.fra_offset.max(low);
        if start >= high || sok.maks_treff == 0 {
            let _ = ut.blocking_send(RåHendelse::Ferdig(0, high, start));
            return Ok(());
        }
        let mut assignments = TopicPartitionList::new();
        assignments.add_partition_offset(&sok.topic, sok.partisjon, Offset::Offset(start))?;
        consumer.assign(&assignments)?;

        let mut offset = start;
        let mut skannet = 0;
        let mut treff = 0;
        let mut siste_fremdrift = std::time::Instant::now();
        while offset < high {
            match consumer.poll(Duration::from_millis(100)) {
                Some(Ok(message)) => {
                    let message_offset = message.offset();
                    if message_offset < offset {
                        continue;
                    }
                    offset = message_offset.saturating_add(1);
                    skannet += 1;
                    let headers = message.headers().map_or_else(Vec::new, |headers| {
                        (0..headers.count())
                            .map(|index| headers.get(index))
                            .map(|header| Header {
                                navn: header.key.to_owned(),
                                verdi: tekst_eller_base64(header.value),
                            })
                            .collect()
                    });
                    if let Filter::TraceId(trace_id) = &sok.filter {
                        if !har_trace_id(&headers, trace_id) {
                            continue;
                        }
                        treff += 1;
                    }
                    if ut
                        .blocking_send(RåHendelse::Record(
                            message_offset,
                            message.partition(),
                            tidspunkt(message.timestamp()),
                            headers,
                            message.key().map(ToOwned::to_owned),
                            message.payload().map(ToOwned::to_owned),
                        ))
                        .is_err()
                    {
                        return Ok(());
                    }
                    if matches!(&sok.filter, Filter::TraceId(_)) && treff >= sok.maks_treff {
                        break;
                    }
                }
                Some(Err(rdkafka::error::KafkaError::PartitionEOF(_))) => break,
                Some(Err(_)) => {
                    let _ = ut.blocking_send(RåHendelse::Feil);
                    return Ok(());
                }
                None => {}
            }
            if siste_fremdrift.elapsed() >= Duration::from_secs(2) {
                if ut
                    .blocking_send(RåHendelse::Fremdrift(offset, high))
                    .is_err()
                {
                    return Ok(());
                }
                siste_fremdrift = std::time::Instant::now();
            }
        }
        let _ = ut.blocking_send(RåHendelse::Ferdig(skannet, high, offset));
        Ok(())
    })();
    if let Err(_error) = resultat {
        warn!("Kafka-konsument kunne ikke lese topic-partisjon");
        let _ = ut.blocking_send(RåHendelse::Feil);
    }
}

async fn dekod_bytes(bytes: Option<&[u8]>, avro: &AvroDecoder<'static>) -> (String, String) {
    let Some(bytes) = bytes else {
        return (String::new(), String::new());
    };
    if bytes.len() >= 5 && bytes[0] == 0 {
        if let Ok(decoded) = avro.decode(Some(bytes)).await
            && let Ok(json) = serde_json::Value::try_from(decoded.value)
        {
            let pretty = serde_json::to_string_pretty(&json).unwrap_or_default();
            let body = json.as_str().map_or_else(|| pretty.clone(), str::to_owned);
            return (body, pretty);
        }
        return (
            "[Avro-dekoding feilet]".into(),
            "[Avro-dekoding feilet]".into(),
        );
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => match serde_json::from_str::<serde_json::Value>(text) {
            Ok(json) => {
                let pretty = serde_json::to_string_pretty(&json).unwrap_or_default();
                (text.to_owned(), pretty)
            }
            Err(_) => (text.to_owned(), text.to_owned()),
        },
        Err(_) => {
            let encoded = STANDARD.encode(bytes);
            (encoded.clone(), encoded)
        }
    }
}

async fn dekod(bytes: Option<&[u8]>, avro: &AvroDecoder<'static>) -> (String, String) {
    dekod_bytes(bytes, avro).await
}

fn tidspunkt(timestamp: Timestamp) -> Option<String> {
    match timestamp {
        Timestamp::CreateTime(ms) | Timestamp::LogAppendTime(ms) => {
            DateTime::<Utc>::from_timestamp_millis(ms).map(|date| date.to_rfc3339())
        }
        Timestamp::NotAvailable => None,
    }
}

fn tekst_eller_base64(value: Option<&[u8]>) -> String {
    let Some(value) = value else {
        return String::new();
    };
    std::str::from_utf8(value)
        .map(str::to_owned)
        .unwrap_or_else(|_| STANDARD.encode(value))
}

fn har_trace_id(headere: &[Header], trace_id: &str) -> bool {
    headere.iter().any(|header| {
        header.navn == "traceparent" && header.verdi.split('-').nth(1) == Some(trace_id)
    })
}

#[cfg(test)]
mod tester {
    use super::*;

    #[test]
    fn finner_trace_id_i_traceparent() {
        let headere = vec![Header {
            navn: "traceparent".into(),
            verdi: "00-0123456789abcdef0123456789abcdef-0123456789abcdef-01".into(),
        }];
        assert!(har_trace_id(&headere, "0123456789abcdef0123456789abcdef"));
        assert!(!har_trace_id(&headere, "fedcba9876543210fedcba9876543210"));
    }
}
