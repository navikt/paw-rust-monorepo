use std::{sync::Arc, time::Duration};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use chrono::{DateTime, Utc};
use rdkafka::{
    ClientConfig,
    consumer::{BaseConsumer, Consumer},
    message::{BorrowedMessage, Headers, Message, Timestamp},
    topic_partition_list::{Offset, TopicPartitionList},
};
use schema_registry_converter::async_impl::{avro::AvroDecoder, schema_registry::SrSettings};
use tokio::{
    runtime::Handle,
    sync::{Semaphore, mpsc},
};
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
    pub topics: Vec<String>,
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
    Fremdrift {
        indeks: usize,
        offset: i64,
        high: i64,
    },
    Ferdig {
        indeks: usize,
        skannet: u64,
        treff: usize,
    },
    Feil {
        indeks: usize,
    },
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
                for indeks in 0..sok.topics.len() {
                    if ut.send(Hendelse::Feil { indeks }).await.is_err() {
                        return;
                    }
                }
                return;
            }
        };
        let handle = tokio::runtime::Handle::current();
        let skanning =
            tokio::task::spawn_blocking(move || skann(sok, kafka_config, avro, ut, handle));
        if skanning.await.is_err() {
            warn!("Kafka-skanning stoppet");
        }
        drop(permit);
    });
    mottaker
}

#[derive(Clone)]
struct TopicSøk {
    high: i64,
    posisjon: Offset,
    skannet: u64,
    treff: usize,
    ferdig: bool,
    tildelt: bool,
}

fn modus(filter: &Filter) -> &'static str {
    match filter {
        Filter::Alle => "antall",
        Filter::TraceId(_) => "trace",
        Filter::Regex(_) => "regex",
    }
}

fn nådd_slutten(posisjon: Offset, high: i64) -> bool {
    matches!(posisjon, Offset::Offset(pos) if pos >= high)
}

fn send(ut: &mpsc::Sender<Hendelse>, hendelse: Hendelse) -> bool {
    ut.blocking_send(hendelse).is_ok()
}

fn send_feil_for_aktive(sok: &Søk, ut: &mpsc::Sender<Hendelse>, tilstander: &mut [TopicSøk]) {
    for (indeks, tilstand) in tilstander.iter_mut().enumerate() {
        if tilstand.ferdig {
            continue;
        }
        tilstand.ferdig = true;
        let til_offset = match tilstand.posisjon {
            Offset::Offset(posisjon) => tilstand.high.max(posisjon),
            _ => tilstand.high,
        };
        logg_ferdig(sok, indeks, til_offset, tilstand.treff);
        if !send(ut, Hendelse::Feil { indeks }) {
            return;
        }
    }
}

fn logg_ferdig(sok: &Søk, indeks: usize, til_offset: i64, treff: usize) {
    info!(
        topic = %sok.topics[indeks],
        partisjon = sok.partisjon,
        fra_offset = sok.fra_offset,
        til_offset,
        modus = modus(&sok.filter),
        antall_treff = treff,
        "Kafka-søk ferdig"
    );
}

fn fullfør(
    sok: &Søk,
    consumer: &BaseConsumer,
    tilstander: &mut [TopicSøk],
    ut: &mpsc::Sender<Hendelse>,
    indeks: usize,
    til_offset: i64,
) -> bool {
    if indeks >= tilstander.len() || tilstander[indeks].ferdig {
        return true;
    }
    if tilstander[indeks].tildelt {
        let mut tpl = TopicPartitionList::new();
        tpl.add_partition(&sok.topics[indeks], sok.partisjon);
        if consumer.pause(&tpl).is_err() {
            warn!("Kafka-partisjon kunne ikke settes på pause");
        }
    }
    let tilstand = &mut tilstander[indeks];
    tilstand.ferdig = true;
    logg_ferdig(sok, indeks, til_offset, tilstand.treff);
    send(
        ut,
        Hendelse::Ferdig {
            indeks,
            skannet: tilstand.skannet,
            treff: tilstand.treff,
        },
    )
}

fn posisjon_for(posisjoner: &TopicPartitionList, topic: &str, partisjon: i32) -> Offset {
    posisjoner
        .elements()
        .iter()
        .find(|element| element.topic() == topic && element.partition() == partisjon)
        .map_or(Offset::Invalid, |element| element.offset())
}

fn behandle_melding(
    message: &BorrowedMessage<'_>,
    sok: &Søk,
    avro: &AvroDecoder<'static>,
    handle: &Handle,
) -> Option<RåRecord> {
    if let Filter::TraceId(trace_id) = &sok.filter
        && !message.headers().is_some_and(|headers| {
            (0..headers.count()).any(|indeks| {
                let header = headers.get(indeks);
                header.key == "traceparent" && traceparent_har_trace_id(header.value, trace_id)
            })
        })
    {
        return None;
    }

    let dekodet_verdi = handle.block_on(dekod(message.payload(), avro));
    if let Filter::Regex(regex) = &sok.filter
        && !regex.is_match(&dekodet_verdi.søketekst())
    {
        return None;
    }
    let headere = message.headers().map_or_else(Vec::new, |headers| {
        (0..headers.count())
            .map(|indeks| headers.get(indeks))
            .map(|header| Header {
                navn: header.key.to_owned(),
                verdi: tekst_eller_base64(header.value),
            })
            .collect()
    });
    let tidspunkt = tidspunkt(message.timestamp());
    Some(RåRecord {
        topic: message.topic().to_owned(),
        tidspunkt_ms: tidspunkt.as_deref().and_then(|t| {
            DateTime::parse_from_rfc3339(t)
                .ok()
                .map(|d| d.timestamp_millis())
        }),
        offset: message.offset(),
        partisjon: message.partition(),
        tidspunkt,
        headere,
        nokkel: handle.block_on(dekod(message.key(), avro)).visning(),
        verdi: dekodet_verdi.visning(),
    })
}

fn skann(
    sok: Søk,
    kafka_config: KafkaConfig,
    avro: Arc<AvroDecoder<'static>>,
    ut: mpsc::Sender<Hendelse>,
    handle: tokio::runtime::Handle,
) {
    let mut tilstander = vec![
        TopicSøk {
            high: sok.fra_offset,
            posisjon: Offset::Invalid,
            skannet: 0,
            treff: 0,
            ferdig: false,
            tildelt: false,
        };
        sok.topics.len()
    ];
    let resultat = (|| -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let mut client_config: ClientConfig = kafka_config.rdkafka_client_config()?;
        client_config
            .set(
                "group.id",
                format!("paw-kafka-viewer-{}", uuid::Uuid::new_v4()),
            )
            .set("enable.auto.commit", "false");
        let consumer: BaseConsumer = match client_config.create() {
            Ok(consumer) => consumer,
            Err(_) => {
                send_feil_for_aktive(&sok, &ut, &mut tilstander);
                return Ok(());
            }
        };
        let mut assignments = TopicPartitionList::new();
        for (indeks, topic) in sok.topics.iter().enumerate() {
            let Ok((low, high)) =
                consumer.fetch_watermarks(topic, sok.partisjon, Duration::from_secs(10))
            else {
                tilstander[indeks].ferdig = true;
                if !send(&ut, Hendelse::Feil { indeks }) {
                    return Ok(());
                }
                logg_ferdig(&sok, indeks, sok.fra_offset, 0);
                continue;
            };
            let start = sok.fra_offset.max(low);
            tilstander[indeks].high = high;
            if start < high && sok.maks_treff > 0 {
                assignments.add_partition_offset(topic, sok.partisjon, Offset::Offset(start))?;
                tilstander[indeks].tildelt = true;
            } else if !fullfør(&sok, &consumer, &mut tilstander, &ut, indeks, high) {
                return Ok(());
            }
        }
        if !assignments.elements().is_empty() && consumer.assign(&assignments).is_err() {
            send_feil_for_aktive(&sok, &ut, &mut tilstander);
            return Ok(());
        }

        let mut siste_sjekk = std::time::Instant::now();
        let mut siste_fremdrift = std::time::Instant::now();
        while tilstander.iter().any(|tilstand| !tilstand.ferdig) {
            let resultat_poll = consumer.poll(Duration::from_millis(100));
            let ingen_melding = resultat_poll.is_none();
            match resultat_poll {
                Some(Ok(message)) => {
                    let indeks = sok.topics.iter().position(|topic| topic == message.topic());
                    if let Some(indeks) = indeks
                        && !tilstander[indeks].ferdig
                    {
                        tilstander[indeks].skannet += 1;
                        if let Some(record) = behandle_melding(&message, &sok, &avro, &handle) {
                            tilstander[indeks].treff += 1;
                            if !send(&ut, Hendelse::Treff(record)) {
                                return Ok(());
                            }
                            let til_offset = message.offset().saturating_add(1);
                            if tilstander[indeks].treff >= sok.maks_treff
                                && !fullfør(
                                    &sok,
                                    &consumer,
                                    &mut tilstander,
                                    &ut,
                                    indeks,
                                    til_offset,
                                )
                            {
                                return Ok(());
                            }
                        }
                        if !tilstander[indeks].ferdig
                            && message.offset().saturating_add(1) >= tilstander[indeks].high
                        {
                            let high = tilstander[indeks].high;
                            if !fullfør(&sok, &consumer, &mut tilstander, &ut, indeks, high) {
                                return Ok(());
                            }
                        }
                    }
                }
                Some(Err(_)) => {
                    send_feil_for_aktive(&sok, &ut, &mut tilstander);
                    return Ok(());
                }
                None => {}
            }

            if ingen_melding || siste_sjekk.elapsed() >= Duration::from_millis(100) {
                let Ok(posisjoner) = consumer.position() else {
                    send_feil_for_aktive(&sok, &ut, &mut tilstander);
                    return Ok(());
                };
                siste_sjekk = std::time::Instant::now();
                for (indeks, topic) in sok.topics.iter().enumerate() {
                    if tilstander[indeks].ferdig {
                        continue;
                    }
                    let posisjon = posisjon_for(&posisjoner, topic, sok.partisjon);
                    if let Offset::Offset(_) = posisjon {
                        tilstander[indeks].posisjon = posisjon;
                    }
                    if nådd_slutten(posisjon, tilstander[indeks].high) {
                        let til_offset = match posisjon {
                            Offset::Offset(offset) => offset,
                            _ => tilstander[indeks].high,
                        };
                        if !fullfør(&sok, &consumer, &mut tilstander, &ut, indeks, til_offset) {
                            return Ok(());
                        }
                    }
                }
                if siste_fremdrift.elapsed() >= Duration::from_secs(2) {
                    for (indeks, tilstand) in tilstander.iter().enumerate() {
                        if tilstand.ferdig {
                            continue;
                        }
                        let offset = match tilstand.posisjon {
                            Offset::Offset(offset) => offset,
                            _ => sok.fra_offset,
                        };
                        if !send(
                            &ut,
                            Hendelse::Fremdrift {
                                indeks,
                                offset,
                                high: tilstand.high,
                            },
                        ) {
                            return Ok(());
                        }
                    }
                    siste_fremdrift = std::time::Instant::now();
                }
            }
        }
        Ok(())
    })();
    if resultat.is_err() {
        warn!("Kafka-konsument kunne ikke lese topic-partisjon");
        send_feil_for_aktive(&sok, &ut, &mut tilstander);
    }
}

enum Dekodet {
    Avro(serde_json::Value),
    Tekst(String),
    Rå(String),
}

impl Dekodet {
    fn søketekst(&self) -> std::borrow::Cow<'_, str> {
        match self {
            Self::Avro(json) => json.as_str().map_or_else(
                || std::borrow::Cow::Owned(serde_json::to_string(json).unwrap_or_default()),
                std::borrow::Cow::Borrowed,
            ),
            Self::Tekst(tekst) | Self::Rå(tekst) => std::borrow::Cow::Borrowed(tekst),
        }
    }

    fn visning(self) -> String {
        match self {
            Self::Avro(json) => serde_json::to_string_pretty(&json).unwrap_or_default(),
            Self::Rå(pretty) => pretty,
            Self::Tekst(tekst) => serde_json::from_str::<serde_json::Value>(&tekst)
                .ok()
                .and_then(|json| serde_json::to_string_pretty(&json).ok())
                .unwrap_or(tekst),
        }
    }
}

async fn dekod(bytes: Option<&[u8]>, avro: &AvroDecoder<'static>) -> Dekodet {
    let Some(bytes) = bytes else {
        return Dekodet::Tekst(String::new());
    };
    if bytes.len() >= 5 && bytes[0] == 0 {
        if let Ok(decoded) = avro.decode(Some(bytes)).await
            && let Ok(json) = serde_json::Value::try_from(decoded.value)
        {
            return Dekodet::Avro(json);
        }
        return Dekodet::Rå("[Avro-dekoding feilet]".into());
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => Dekodet::Tekst(text.to_owned()),
        Err(_) => Dekodet::Rå(STANDARD.encode(bytes)),
    }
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

fn traceparent_har_trace_id(verdi: Option<&[u8]>, trace_id: &str) -> bool {
    verdi.is_some_and(|verdi| verdi.split(|byte| *byte == b'-').nth(1) == Some(trace_id.as_bytes()))
}

#[cfg(test)]
mod tester {
    use super::*;

    #[test]
    fn finner_trace_id_i_traceparent() {
        let traceparent = b"00-0123456789abcdef0123456789abcdef-0123456789abcdef-01";
        assert!(traceparent_har_trace_id(
            Some(traceparent),
            "0123456789abcdef0123456789abcdef"
        ));
        assert!(!traceparent_har_trace_id(
            Some(traceparent),
            "fedcba9876543210fedcba9876543210"
        ));
    }

    #[test]
    fn sjekker_om_posisjon_har_nådd_slutten() {
        assert!(nådd_slutten(Offset::Offset(10), 10));
        assert!(!nådd_slutten(Offset::Offset(9), 10));
        assert!(!nådd_slutten(Offset::Invalid, 10));
    }

    #[test]
    fn dekodet_soeketekst_og_visning() {
        let objekt = Dekodet::Avro(serde_json::json!({"melding": "hei"}));
        assert_eq!(objekt.søketekst(), r#"{"melding":"hei"}"#);
        assert_eq!(objekt.visning(), "{\n  \"melding\": \"hei\"\n}");

        let streng = Dekodet::Avro(serde_json::Value::String("hei".into()));
        assert_eq!(streng.søketekst(), "hei");
        assert_eq!(streng.visning(), "\"hei\"");
    }
}
