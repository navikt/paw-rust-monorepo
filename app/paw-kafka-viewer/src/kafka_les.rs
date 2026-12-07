use std::{sync::Arc, time::Duration};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use chrono::{DateTime, Utc};
use rdkafka::{
    ClientConfig,
    consumer::{BaseConsumer, Consumer},
    error::KafkaError,
    message::{BorrowedMessage, Headers, Message, Timestamp},
    topic_partition_list::{Offset, TopicPartitionList},
    types::RDKafkaErrorCode,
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
    pub partisjon: Partisjonsvalg,
    pub startpunkt: Startpunkt,
    pub maks_treff: usize,
    pub filter: Filter,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Startpunkt {
    Offset(i64),
    Slutten(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Partisjonsvalg {
    En(i32),
    Alle,
}

impl Partisjonsvalg {
    pub fn as_partisjon(self) -> Option<i32> {
        match self {
            Self::En(partisjon) => Some(partisjon),
            Self::Alle => None,
        }
    }
}

pub fn unike_topics(topics: Vec<String>) -> Vec<String> {
    let mut sett = std::collections::HashSet::new();
    topics
        .into_iter()
        .filter(|topic| sett.insert(topic.clone()))
        .collect()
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
        partisjon: Option<i32>,
        status_indeks: usize,
        start: i64,
        offset: i64,
        high: i64,
    },
    Ferdig {
        indeks: usize,
        partisjon: Option<i32>,
        status_indeks: usize,
        skannet: u64,
        treff: usize,
    },
    Feil {
        indeks: usize,
        partisjon: Option<i32>,
        status_indeks: usize,
        skannet: u64,
        årsak: Feilårsak,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feilårsak {
    Oppstartsfrist,
    Metadata,
    Watermarks,
    Lesing,
}

impl Feilårsak {
    pub fn melding(self) -> &'static str {
        match self {
            Self::Oppstartsfrist => "Tidsfristen for Kafka-oppstart utløp",
            Self::Metadata => "Kafka-metadata kunne ikke hentes",
            Self::Watermarks => "Kafka-offset kunne ikke hentes",
            Self::Lesing => "Kafka-lesingen feilet",
        }
    }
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
    avro: Arc<AvroDecoder>,
    semaphore: Arc<Semaphore>,
) -> mpsc::Receiver<Hendelse> {
    let (ut, mottaker) = mpsc::channel(24);
    tokio::spawn(async move {
        let permit = tokio::select! {
            _ = ut.closed() => return,
            permit = semaphore.acquire_owned() => match permit {
                Ok(permit) => permit,
                Err(_) => {
                    for indeks in 0..sok.topics.len() {
                        if ut.send(Hendelse::Feil {
                            indeks,
                            partisjon: None,
                            status_indeks: indeks,
                            skannet: 0,
                            årsak: Feilårsak::Lesing,
                        }).await.is_err() {
                            return;
                        }
                    }
                    return;
                }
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

const OPPSTARTSFRIST: Duration = Duration::from_secs(10);
const MAKS_KALLVENTING: Duration = Duration::from_millis(500);
const RETRY_PAUSE: Duration = Duration::from_millis(25);

enum Oppstartsfeil<E> {
    Avbrutt,
    Frist,
    Feil(E),
}

fn kall_med_retry<T, E>(
    deadline: std::time::Instant,
    mut now: impl FnMut() -> std::time::Instant,
    mut lukket: impl FnMut() -> bool,
    mut tidsavbrudd: impl FnMut(&E) -> bool,
    mut vent: impl FnMut(Duration),
    mut kall: impl FnMut(Duration) -> Result<T, E>,
) -> Result<T, Oppstartsfeil<E>> {
    loop {
        if lukket() {
            return Err(Oppstartsfeil::Avbrutt);
        }
        let remaining = deadline.saturating_duration_since(now());
        if remaining.is_zero() {
            return Err(Oppstartsfeil::Frist);
        }
        match kall(remaining.min(MAKS_KALLVENTING)) {
            Ok(value) => {
                return if lukket() {
                    Err(Oppstartsfeil::Avbrutt)
                } else {
                    Ok(value)
                };
            }
            Err(error) if tidsavbrudd(&error) => {
                let pause = deadline.saturating_duration_since(now()).min(RETRY_PAUSE);
                if pause.is_zero() {
                    return Err(Oppstartsfeil::Frist);
                }
                vent(pause);
            }
            Err(error) => return Err(Oppstartsfeil::Feil(error)),
        }
    }
}

fn transient_timeout(error: &KafkaError) -> bool {
    matches!(
        error,
        KafkaError::MetadataFetch(
            RDKafkaErrorCode::OperationTimedOut
                | RDKafkaErrorCode::BrokerTransportFailure
                | RDKafkaErrorCode::AllBrokersDown
                | RDKafkaErrorCode::Resolve
        )
    )
}

type Feilboks = Box<dyn std::error::Error + Send + Sync>;

fn ny_consumer(kafka_config: &KafkaConfig) -> Result<BaseConsumer, Feilboks> {
    let mut client_config: ClientConfig = kafka_config.rdkafka_client_config()?;
    client_config
        .set(
            "group.id",
            format!("paw-kafka-viewer-{}", uuid::Uuid::new_v4()),
        )
        .set("enable.auto.commit", "false");
    Ok(client_config.create()?)
}

enum Oppslagsfeil {
    Avbrutt,
    Feil(Feilårsak),
}

fn hent_partisjoner(
    consumer: &BaseConsumer,
    topic: &str,
    deadline: std::time::Instant,
    lukket: impl FnMut() -> bool,
) -> Result<Vec<i32>, Oppslagsfeil> {
    let metadata = match kall_med_retry(
        deadline,
        std::time::Instant::now,
        lukket,
        transient_timeout,
        std::thread::sleep,
        |timeout| consumer.fetch_metadata(Some(topic), timeout),
    ) {
        Ok(metadata) => metadata,
        Err(Oppstartsfeil::Avbrutt) => return Err(Oppslagsfeil::Avbrutt),
        Err(Oppstartsfeil::Frist) => {
            warn!(topic, "Kafka-metadatafrist utløpt");
            return Err(Oppslagsfeil::Feil(Feilårsak::Oppstartsfrist));
        }
        Err(Oppstartsfeil::Feil(_)) => {
            warn!(topic, "Kunne ikke hente Kafka-metadata");
            return Err(Oppslagsfeil::Feil(Feilårsak::Metadata));
        }
    };
    let Some(topic_metadata) = metadata.topics().iter().find(|item| item.name() == topic) else {
        warn!(topic, "Kafka-metadata mangler valgt topic");
        return Err(Oppslagsfeil::Feil(Feilårsak::Metadata));
    };
    if topic_metadata.error().is_some() || topic_metadata.partitions().is_empty() {
        warn!(topic, "Kafka-metadata kunne ikke identifisere partisjoner");
        return Err(Oppslagsfeil::Feil(Feilårsak::Metadata));
    }
    Ok(topic_metadata
        .partitions()
        .iter()
        .map(|partition| partition.id())
        .collect())
}

fn hent_watermarks(
    consumer: &BaseConsumer,
    topic: &str,
    partition: i32,
    deadline: std::time::Instant,
    lukket: impl FnMut() -> bool,
) -> Result<(i64, i64), Oppslagsfeil> {
    match kall_med_retry(
        deadline,
        std::time::Instant::now,
        lukket,
        transient_timeout,
        std::thread::sleep,
        |timeout| consumer.fetch_watermarks(topic, partition, timeout),
    ) {
        Ok(watermarks) => Ok(watermarks),
        Err(Oppstartsfeil::Avbrutt) => Err(Oppslagsfeil::Avbrutt),
        Err(Oppstartsfeil::Frist) => {
            warn!(topic, partisjon = partition, "Kafka-watermarkfrist utløpt");
            Err(Oppslagsfeil::Feil(Feilårsak::Oppstartsfrist))
        }
        Err(Oppstartsfeil::Feil(_)) => {
            warn!(
                topic,
                partisjon = partition,
                "Kunne ikke hente Kafka-watermarks"
            );
            Err(Oppslagsfeil::Feil(Feilårsak::Watermarks))
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartisjonOffset {
    pub partisjon: i32,
    pub low: i64,
    pub high: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TopicOffsets {
    pub topic: String,
    pub resultat: Result<Vec<PartisjonOffset>, Feilårsak>,
}

fn offsets_med_feil(topics: Vec<String>, årsak: Feilårsak) -> Vec<TopicOffsets> {
    topics
        .into_iter()
        .map(|topic| TopicOffsets {
            topic,
            resultat: Err(årsak),
        })
        .collect()
}

pub async fn hent_offsets(
    topics: Vec<String>,
    kafka_config: KafkaConfig,
    semaphore: Arc<Semaphore>,
) -> Vec<TopicOffsets> {
    let Ok(permit) = semaphore.acquire_owned().await else {
        return offsets_med_feil(topics, Feilårsak::Lesing);
    };
    let topics_ved_feil = topics.clone();
    let resultat = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        les_offsets(topics, &kafka_config)
    })
    .await;
    match resultat {
        Ok(Ok(offsets)) => offsets,
        Ok(Err(_)) | Err(_) => {
            warn!("Kafka-offsetoppslag stoppet med feil");
            offsets_med_feil(topics_ved_feil, Feilårsak::Lesing)
        }
    }
}

fn les_offsets(
    topics: Vec<String>,
    kafka_config: &KafkaConfig,
) -> Result<Vec<TopicOffsets>, Feilboks> {
    let consumer = ny_consumer(kafka_config)?;
    let deadline = std::time::Instant::now() + OPPSTARTSFRIST;
    Ok(topics
        .into_iter()
        .map(|topic| {
            let resultat = offsets_for_topic(&consumer, &topic, deadline);
            TopicOffsets { topic, resultat }
        })
        .collect())
}

fn offsets_for_topic(
    consumer: &BaseConsumer,
    topic: &str,
    deadline: std::time::Instant,
) -> Result<Vec<PartisjonOffset>, Feilårsak> {
    let tilårsak = |feil| match feil {
        Oppslagsfeil::Feil(årsak) => årsak,
        Oppslagsfeil::Avbrutt => Feilårsak::Lesing,
    };
    let partisjoner = hent_partisjoner(consumer, topic, deadline, || false).map_err(tilårsak)?;
    valgte_partisjoner(partisjoner, Partisjonsvalg::Alle)
        .into_iter()
        .map(|partisjon| {
            hent_watermarks(consumer, topic, partisjon, deadline, || false)
                .map(|(low, high)| PartisjonOffset {
                    partisjon,
                    low,
                    high,
                })
                .map_err(tilårsak)
        })
        .collect()
}

#[derive(Clone, Debug)]
struct PartisjonSøk {
    topic_indeks: usize,
    partisjon: i32,
    status_indeks: usize,
    start: i64,
    high: i64,
    posisjon: i64,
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

fn innenfor_snapshot(offset: i64, high: i64) -> bool {
    offset < high
}

fn start_offset(startpunkt: Startpunkt, low: i64, high: i64) -> i64 {
    match startpunkt {
        Startpunkt::Offset(fra) => fra.max(low),
        Startpunkt::Slutten(antall) => {
            let antall = i64::try_from(antall).unwrap_or(i64::MAX);
            high.saturating_sub(antall).max(low)
        }
    }
}

fn valgte_partisjoner(mut partitions: Vec<i32>, selection: Partisjonsvalg) -> Vec<i32> {
    partitions.sort_unstable();
    partitions.dedup();
    partitions
        .into_iter()
        .filter(|partition| match selection {
            Partisjonsvalg::En(selected) => selected == *partition,
            Partisjonsvalg::Alle => true,
        })
        .collect()
}

fn topic_grense_nådd(treff: usize, maks_treff: usize) -> bool {
    treff >= maks_treff
}

fn aktive_for_topic(states: &[PartisjonSøk], topic_index: usize) -> Vec<usize> {
    states
        .iter()
        .enumerate()
        .filter(|(_, state)| state.topic_indeks == topic_index && !state.ferdig)
        .map(|(index, _)| index)
        .collect()
}

fn partisjon_tom(start: i64, high: i64) -> bool {
    start >= high
}

fn send(ut: &mpsc::Sender<Hendelse>, hendelse: Hendelse) -> bool {
    ut.blocking_send(hendelse).is_ok()
}

fn logg_ferdig(sok: &Søk, state: &PartisjonSøk) {
    info!(
        topic = %sok.topics[state.topic_indeks],
        partisjon = state.partisjon,
        fra_offset = state.start,
        til_offset = state.posisjon,
        modus = modus(&sok.filter),
        antall_treff = state.treff,
        "Kafka-søk ferdig"
    );
}

fn send_feil(
    ut: &mpsc::Sender<Hendelse>,
    topic: usize,
    partition: Option<i32>,
    key: usize,
    scanned: u64,
    reason: Feilårsak,
) -> bool {
    send(
        ut,
        Hendelse::Feil {
            indeks: topic,
            partisjon: partition,
            status_indeks: key,
            skannet: scanned,
            årsak: reason,
        },
    )
}

fn fullføringshendelse(state: &mut PartisjonSøk) -> Option<Hendelse> {
    if state.ferdig {
        return None;
    }
    state.ferdig = true;
    Some(Hendelse::Ferdig {
        indeks: state.topic_indeks,
        partisjon: Some(state.partisjon),
        status_indeks: state.status_indeks,
        skannet: state.skannet,
        treff: state.treff,
    })
}

fn feiltilstandshendelse(state: &mut PartisjonSøk, årsak: Feilårsak) -> Option<Hendelse> {
    if state.ferdig {
        return None;
    }
    state.ferdig = true;
    Some(Hendelse::Feil {
        indeks: state.topic_indeks,
        partisjon: Some(state.partisjon),
        status_indeks: state.status_indeks,
        skannet: state.skannet,
        årsak,
    })
}

fn globale_feilhendelser(sok: &Søk, states: &mut [PartisjonSøk]) -> Vec<Hendelse> {
    if states.is_empty() {
        return sok
            .topics
            .iter()
            .enumerate()
            .map(|(indeks, _)| Hendelse::Feil {
                indeks,
                partisjon: None,
                status_indeks: indeks,
                skannet: 0,
                årsak: Feilårsak::Lesing,
            })
            .collect();
    }
    states
        .iter_mut()
        .filter_map(|state| feiltilstandshendelse(state, Feilårsak::Lesing))
        .collect()
}

fn fullfør(
    sok: &Søk,
    consumer: &BaseConsumer,
    states: &mut [PartisjonSøk],
    ut: &mpsc::Sender<Hendelse>,
    index: usize,
) -> bool {
    if index >= states.len() || states[index].ferdig {
        return true;
    }
    if states[index].tildelt {
        let mut tpl = TopicPartitionList::new();
        tpl.add_partition(
            &sok.topics[states[index].topic_indeks],
            states[index].partisjon,
        );
        if consumer.pause(&tpl).is_err() {
            warn!(topic = %sok.topics[states[index].topic_indeks], partisjon = states[index].partisjon, "Kafka-partisjon kunne ikke settes på pause");
        }
    }
    let state = &mut states[index];
    let Some(event) = fullføringshendelse(state) else {
        return true;
    };
    logg_ferdig(sok, state);
    send(ut, event)
}

fn posisjon_for(posisjoner: &TopicPartitionList, topic: &str, partition: i32) -> Offset {
    posisjoner
        .elements()
        .iter()
        .find(|element| element.topic() == topic && element.partition() == partition)
        .map_or(Offset::Invalid, |element| element.offset())
}

fn behandle_melding(
    message: &BorrowedMessage<'_>,
    sok: &Søk,
    avro: &AvroDecoder,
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
    let tidspunkt_ms = tidspunkt_ms(message.timestamp());
    let tidspunkt = tidspunkt_ms
        .and_then(DateTime::<Utc>::from_timestamp_millis)
        .map(|date| date.to_rfc3339());
    Some(RåRecord {
        topic: message.topic().to_owned(),
        tidspunkt_ms,
        offset: message.offset(),
        partisjon: message.partition(),
        tidspunkt,
        headere,
        nokkel: handle.block_on(dekod_nokkel(message.key(), avro)),
        verdi: dekodet_verdi.visning(),
    })
}

fn skann(
    sok: Søk,
    kafka_config: KafkaConfig,
    avro: Arc<AvroDecoder>,
    ut: mpsc::Sender<Hendelse>,
    handle: tokio::runtime::Handle,
) {
    let sok = Søk {
        topics: unike_topics(sok.topics),
        ..sok
    };
    let mut states = Vec::new();
    if skann_indre(&sok, &kafka_config, &avro, &ut, &handle, &mut states).is_err() {
        warn!("Kafka-skanningen stoppet med feil");
        for event in globale_feilhendelser(&sok, &mut states) {
            if let Hendelse::Feil {
                indeks,
                partisjon: Some(partisjon),
                ..
            } = &event
            {
                warn!(topic = %sok.topics[*indeks], partisjon, "Kafka-partisjon ble avsluttet med feil");
            }
            if !send(&ut, event) {
                break;
            }
        }
    }
}

fn skann_indre(
    sok: &Søk,
    kafka_config: &KafkaConfig,
    avro: &AvroDecoder,
    ut: &mpsc::Sender<Hendelse>,
    handle: &Handle,
    states: &mut Vec<PartisjonSøk>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let consumer = ny_consumer(kafka_config)?;
    let mut assignments = TopicPartitionList::new();
    let mut hits_per_topic = vec![0; sok.topics.len()];
    let mut next_status = 0;
    let deadline = std::time::Instant::now() + OPPSTARTSFRIST;
    for (topic_index, topic) in sok.topics.iter().enumerate() {
        if ut.is_closed() {
            return Ok(());
        }
        let partition_ids = match hent_partisjoner(&consumer, topic, deadline, || ut.is_closed()) {
            Ok(partition_ids) => partition_ids,
            Err(Oppslagsfeil::Avbrutt) => return Ok(()),
            Err(Oppslagsfeil::Feil(årsak)) => {
                if !send_feil(ut, topic_index, None, next_status, 0, årsak) {
                    return Ok(());
                }
                next_status += 1;
                continue;
            }
        };
        let partition_ids = valgte_partisjoner(partition_ids, sok.partisjon);
        if partition_ids.is_empty() {
            let status = next_status;
            next_status += 1;
            if !send_feil(
                ut,
                topic_index,
                sok.partisjon.as_partisjon(),
                status,
                0,
                Feilårsak::Metadata,
            ) {
                return Ok(());
            }
            continue;
        }
        for partition in partition_ids {
            if ut.is_closed() {
                return Ok(());
            }
            let status_index = next_status;
            next_status += 1;
            let (low, high) =
                match hent_watermarks(&consumer, topic, partition, deadline, || ut.is_closed()) {
                    Ok(watermarks) => watermarks,
                    Err(Oppslagsfeil::Avbrutt) => return Ok(()),
                    Err(Oppslagsfeil::Feil(årsak)) => {
                        if !send_feil(ut, topic_index, Some(partition), status_index, 0, årsak) {
                            return Ok(());
                        }
                        continue;
                    }
                };
            let start = start_offset(sok.startpunkt, low, high);
            let state = PartisjonSøk {
                topic_indeks: topic_index,
                partisjon: partition,
                status_indeks: status_index,
                start,
                high,
                posisjon: start,
                skannet: 0,
                treff: 0,
                ferdig: partisjon_tom(start, high),
                tildelt: !partisjon_tom(start, high),
            };
            if state.tildelt {
                assignments.add_partition_offset(topic, partition, Offset::Offset(start))?;
            } else {
                logg_ferdig(sok, &state);
                if !send(
                    ut,
                    Hendelse::Ferdig {
                        indeks: topic_index,
                        partisjon: Some(partition),
                        status_indeks: status_index,
                        skannet: 0,
                        treff: 0,
                    },
                ) {
                    return Ok(());
                }
            }
            states.push(state);
        }
    }
    consumer.assign(&assignments)?;

    let mut last_check = std::time::Instant::now();
    let mut last_progress = std::time::Instant::now();
    while states.iter().any(|state| !state.ferdig) {
        if ut.is_closed() {
            return Ok(());
        }
        let resultat_poll = consumer.poll(Duration::from_millis(100));
        let ingen_melding = resultat_poll.is_none();
        match resultat_poll {
            Some(Ok(message)) => {
                let state_index = states.iter().position(|state| {
                    !state.ferdig
                        && sok.topics[state.topic_indeks] == message.topic()
                        && state.partisjon == message.partition()
                });
                if let Some(state_index) = state_index
                    && innenfor_snapshot(message.offset(), states[state_index].high)
                {
                    let topic_index = states[state_index].topic_indeks;
                    states[state_index].skannet += 1;
                    states[state_index].posisjon = message.offset().saturating_add(1);
                    if let Some(record) = behandle_melding(&message, sok, avro, handle) {
                        hits_per_topic[topic_index] += 1;
                        states[state_index].treff += 1;
                        if !send(ut, Hendelse::Treff(record)) {
                            return Ok(());
                        }
                        if topic_grense_nådd(hits_per_topic[topic_index], sok.maks_treff) {
                            let to_finish = aktive_for_topic(states, topic_index);
                            let mut to_pause = TopicPartitionList::new();
                            for index in &to_finish {
                                to_pause.add_partition(
                                    &sok.topics[topic_index],
                                    states[*index].partisjon,
                                );
                            }
                            if !to_pause.elements().is_empty() && consumer.pause(&to_pause).is_err()
                            {
                                warn!(topic = %sok.topics[topic_index], "Kafka-partisjoner kunne ikke settes på pause");
                            }
                            for index in to_finish {
                                states[index].tildelt = false;
                                if !fullfør(sok, &consumer, states, ut, index) {
                                    return Ok(());
                                }
                            }
                        }
                    }
                    let high = states[state_index].high;
                    if !states[state_index].ferdig
                        && message.offset().saturating_add(1) >= high
                        && !fullfør(sok, &consumer, states, ut, state_index)
                    {
                        return Ok(());
                    }
                }
            }
            Some(Err(e)) => return Err(Box::new(e)),
            None => {}
        }

        if ingen_melding || last_check.elapsed() >= Duration::from_millis(100) {
            let posisjoner = consumer.position()?;
            last_check = std::time::Instant::now();
            for index in 0..states.len() {
                if states[index].ferdig {
                    continue;
                }
                let state = &states[index];
                let posisjon = posisjon_for(
                    &posisjoner,
                    &sok.topics[state.topic_indeks],
                    state.partisjon,
                );
                if let Offset::Offset(offset) = posisjon {
                    states[index].posisjon = offset;
                }
                if nådd_slutten(posisjon, states[index].high)
                    && !fullfør(sok, &consumer, states, ut, index)
                {
                    return Ok(());
                }
            }
            if last_progress.elapsed() >= Duration::from_secs(2) {
                for state in states.iter() {
                    if state.ferdig {
                        continue;
                    }
                    let offset = state.posisjon;
                    if !send(
                        ut,
                        Hendelse::Fremdrift {
                            indeks: state.topic_indeks,
                            partisjon: Some(state.partisjon),
                            status_indeks: state.status_indeks,
                            start: state.start,
                            offset,
                            high: state.high,
                        },
                    ) {
                        return Ok(());
                    }
                }
                last_progress = std::time::Instant::now();
            }
        }
    }
    Ok(())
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

async fn dekod_nokkel(bytes: Option<&[u8]>, avro: &AvroDecoder) -> String {
    if let Some(bytes) = bytes
        && let Ok(bytes) = <[u8; 8]>::try_from(bytes)
    {
        return i64::from_be_bytes(bytes).to_string();
    }
    dekod(bytes, avro).await.visning()
}

async fn dekod(bytes: Option<&[u8]>, avro: &AvroDecoder) -> Dekodet {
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

fn tidspunkt_ms(timestamp: Timestamp) -> Option<i64> {
    match timestamp {
        Timestamp::CreateTime(ms) | Timestamp::LogAppendTime(ms) => Some(ms),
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

    #[tokio::test]
    async fn dekoder_aatte_byte_nokler_som_signert_big_endian_i64() {
        let avro = AvroDecoder::new(SrSettings::new("http://localhost:8081".into()));
        for verdi in [i64::MIN, -7032, -1, 0, 1, 42, i64::MAX] {
            assert_eq!(
                dekod_nokkel(Some(&verdi.to_be_bytes()), &avro).await,
                verdi.to_string()
            );
        }
        assert_eq!(
            dekod_nokkel(Some(b"12345678"), &avro).await,
            i64::from_be_bytes(*b"12345678").to_string()
        );
        assert_eq!(dekod(Some(b"12345678"), &avro).await.visning(), "12345678");
    }

    #[tokio::test]
    async fn andre_nokkellengder_beholder_eksisterende_dekoding() {
        let avro = AvroDecoder::new(SrSettings::new("http://localhost:8081".into()));
        for bytes in [
            None,
            Some(b"".as_slice()),
            Some(b"tekst".as_slice()),
            Some(b"123456789".as_slice()),
            Some(b"\xff\xfe\xfd".as_slice()),
        ] {
            assert_eq!(
                dekod_nokkel(bytes, &avro).await,
                dekod(bytes, &avro).await.visning()
            );
        }
    }

    fn state(topic: usize, partition: i32, status: usize, hits: usize) -> PartisjonSøk {
        PartisjonSøk {
            topic_indeks: topic,
            partisjon: partition,
            status_indeks: status,
            start: 0,
            high: 10,
            posisjon: 4 + partition as i64,
            skannet: hits as u64 + 2,
            treff: hits,
            ferdig: false,
            tildelt: true,
        }
    }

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
    fn velger_partisjoner_per_topic_og_fjerner_duplikater() {
        assert_eq!(
            valgte_partisjoner(vec![2, 0, 2, 1], Partisjonsvalg::Alle),
            [0, 1, 2]
        );
        assert_eq!(
            valgte_partisjoner(vec![2, 0, 2, 1], Partisjonsvalg::En(2)),
            [2]
        );
        assert_eq!(
            unike_topics(vec!["a".into(), "b".into(), "a".into()]),
            ["a", "b"]
        );
    }

    #[test]
    fn beregner_offset_og_snapshot_for_hver_partisjon() {
        assert_eq!(start_offset(Startpunkt::Offset(4), 8, 20), 8);
        assert_eq!(start_offset(Startpunkt::Offset(10), 8, 20), 10);
        assert!(innenfor_snapshot(19, 20));
        assert!(!innenfor_snapshot(20, 20));
        assert!(partisjon_tom(20, 20));
        assert!(partisjon_tom(21, 20));
        assert!(!partisjon_tom(19, 20));
    }

    #[test]
    fn startpunkt_fra_slutten_gir_siste_n_offsets_innenfor_low() {
        assert_eq!(start_offset(Startpunkt::Slutten(5), 0, 20), 15);
        assert_eq!(start_offset(Startpunkt::Slutten(5), 18, 20), 18);
        assert_eq!(start_offset(Startpunkt::Slutten(100), 3, 20), 3);
        assert_eq!(start_offset(Startpunkt::Slutten(u64::MAX), 0, 20), 0);
        assert!(partisjon_tom(start_offset(Startpunkt::Slutten(5), 7, 7), 7));
    }

    #[test]
    fn treffgrense_fullfor_bare_topicets_partisjoner() {
        let mut states = vec![state(0, 0, 0, 1), state(0, 1, 1, 1), state(1, 0, 2, 0)];
        let events: Vec<_> = aktive_for_topic(&states, 0)
            .into_iter()
            .filter_map(|index| fullføringshendelse(&mut states[index]))
            .collect();
        let hits: Vec<_> = events
            .iter()
            .filter_map(|event| match event {
                Hendelse::Ferdig { treff, .. } => Some(*treff),
                _ => None,
            })
            .collect();
        assert_eq!(hits, [1, 1]);
        assert_eq!(hits.iter().sum::<usize>(), 2);
        assert!(topic_grense_nådd(hits.iter().sum(), 2));
        assert!(aktive_for_topic(&states, 0).is_empty());
        assert_eq!(aktive_for_topic(&states, 1), [2]);
        assert!(fullføringshendelse(&mut states[0]).is_none());
    }

    #[test]
    fn feil_pa_en_partisjon_beholder_de_andre_aktive() {
        let mut states = vec![state(0, 0, 0, 1), state(0, 1, 1, 0)];
        let event = feiltilstandshendelse(&mut states[0], Feilårsak::Lesing).unwrap();
        assert!(matches!(event, Hendelse::Feil { skannet: 3, .. }));
        assert_eq!(aktive_for_topic(&states, 0), [1]);
    }

    #[test]
    fn global_bootstrapfeil_merkes_for_hvert_topic_uten_partisjoner() {
        let sok = Søk {
            topics: vec!["a".into(), "b".into()],
            partisjon: Partisjonsvalg::En(0),
            startpunkt: Startpunkt::Offset(0),
            maks_treff: 10,
            filter: Filter::Alle,
        };
        let events = globale_feilhendelser(&sok, &mut []);
        assert_eq!(events.len(), 2);
        assert!(events.iter().all(|event| matches!(
            event,
            Hendelse::Feil {
                partisjon: None,
                skannet: 0,
                ..
            }
        )));
    }

    #[test]
    fn bootstrap_retryer_timeout_og_stopper_pa_frist_eller_lukket_mottaker() {
        use std::cell::Cell;

        #[derive(Debug, PartialEq, Eq)]
        enum FakeError {
            Timeout,
        }

        let start = std::time::Instant::now();
        let now = Cell::new(start);
        let calls = Cell::new(0);
        let result = kall_med_retry(
            start + Duration::from_secs(2),
            || now.get(),
            || false,
            |error| *error == FakeError::Timeout,
            |duration| now.set(now.get() + duration),
            |_| {
                calls.set(calls.get() + 1);
                if calls.get() == 1 {
                    Err(FakeError::Timeout)
                } else {
                    Ok("ready")
                }
            },
        );
        assert!(matches!(result, Ok("ready")));
        assert_eq!(calls.get(), 2);

        let now = Cell::new(start);
        let calls = Cell::new(0);
        let result = kall_med_retry(
            start + Duration::from_millis(10),
            || now.get(),
            || false,
            |error| *error == FakeError::Timeout,
            |_| now.set(start + Duration::from_millis(10)),
            |_| {
                calls.set(calls.get() + 1);
                Err::<(), _>(FakeError::Timeout)
            },
        );
        assert!(matches!(result, Err(Oppstartsfeil::Frist)));
        assert_eq!(calls.get(), 1);

        let closed = Cell::new(false);
        let calls = Cell::new(0);
        let result = kall_med_retry(
            start + Duration::from_secs(1),
            || start,
            || closed.get(),
            |error| *error == FakeError::Timeout,
            |_| {},
            |_| {
                calls.set(calls.get() + 1);
                closed.set(true);
                Err::<(), _>(FakeError::Timeout)
            },
        );
        assert!(matches!(result, Err(Oppstartsfeil::Avbrutt)));
        assert_eq!(calls.get(), 1);

        assert!(!transient_timeout(&KafkaError::MetadataFetch(
            RDKafkaErrorCode::Authentication
        )));
        assert!(!transient_timeout(&KafkaError::MetadataFetch(
            RDKafkaErrorCode::UnknownTopic
        )));
        assert!(transient_timeout(&KafkaError::MetadataFetch(
            RDKafkaErrorCode::OperationTimedOut
        )));
    }

    #[test]
    fn lukket_mottaker_avviser_hendelse() {
        let (sender, receiver) = mpsc::channel(1);
        drop(receiver);
        assert!(!send(
            &sender,
            Hendelse::Feil {
                indeks: 0,
                partisjon: Some(1),
                status_indeks: 0,
                skannet: 0,
                årsak: Feilårsak::Lesing,
            }
        ));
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
