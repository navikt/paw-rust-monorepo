use eksterne_hendelser::bekreftelse::vo::bekreftelsesloesning::Bekreftelsesloesning;
use nais_schema_registry::config::create_schema_registry_settings;
use paw_avro_serde::serde::AvroSerializer;
use paw_kafka::kafka_config::KafkaConfig;
use paw_kafka::topics::{Topic, get_topic};
use paw_rust_base::config::read_toml_config;
use paw_rust_base::env::RuntimeEnv;
use pdl_hendelser::leesah::Endringstype;
use rdkafka::message::ToBytes;
use rdkafka::producer::future_producer::Delivery;
use rdkafka::producer::{FutureProducer, FutureRecord};
use schema_registry_converter::schema_registry_common::SubjectNameStrategy;
use serde::Serialize;
use std::str::FromStr;
use std::time::Duration;
use test_data_generator::dab_oppfolgingsperiode::create_dummy_start_oppfolgingsperiode;
use test_data_generator::eksterne_hendelser::{
    create_dummy_avslutt_periode, create_dummy_bekreftelse, create_dummy_egenvurdering,
    create_dummy_opplysninger, create_dummy_profilering, create_dummy_start_paavegneav,
    create_dummy_start_periode, create_dummy_stopp_paavegneav,
};
use test_data_generator::pdl_hendelser::{create_dummy_navn, create_dummy_personhendelse_navn};
use test_data_generator::tiltak::create_dummy_tiltak_hendelse_1;
use time::OffsetDateTime;
use types::time::parse_rfc3339;
use uuid::Uuid;

#[ignore]
#[tokio::test]
async fn send_start_perioder() -> anyhow::Result<()> {
    let producer = TestKafkaProducer::new()?;
    let topic = get_topic(&RuntimeEnv::Local, &Topic::Periode);
    let data = TestData::gen_test_data();
    for d in data {
        let message =
            create_dummy_start_periode(d.identitetsnummer, d.periode_id, d.periode_startet);
        println!(
            "Sender melding ({}): {:?}",
            OffsetDateTime::now_utc(),
            message
        );
        producer
            .send_paw_avro_messages(topic, Some(&d.key.to_be_bytes().to_vec()), Some(message))
            .await?;
    }
    Ok(())
}

#[ignore]
#[tokio::test]
async fn send_avslutt_perioder() -> anyhow::Result<()> {
    let producer = TestKafkaProducer::new()?;
    let topic = get_topic(&RuntimeEnv::Local, &Topic::Periode);
    let data = TestData::gen_test_data();
    for d in data {
        if d.periode_avsluttet.is_some() {
            let message = create_dummy_avslutt_periode(
                d.identitetsnummer,
                d.periode_id,
                d.periode_startet,
                d.periode_avsluttet,
            );
            println!(
                "Sender melding ({}): {:?}",
                OffsetDateTime::now_utc(),
                message
            );
            producer
                .send_paw_avro_messages(topic, Some(&d.key.to_be_bytes().to_vec()), Some(message))
                .await?;
        }
    }
    Ok(())
}

#[ignore]
#[tokio::test]
async fn send_opplysninger() -> anyhow::Result<()> {
    let producer = TestKafkaProducer::new()?;
    let topic = get_topic(&RuntimeEnv::Local, &Topic::Opplysninger);
    let data = TestData::gen_test_data();
    for d in data {
        let message =
            create_dummy_opplysninger(d.identitetsnummer, d.periode_id, d.opplysninger_id);
        println!(
            "Sender melding ({}): {:?}",
            OffsetDateTime::now_utc(),
            message
        );
        producer
            .send_paw_avro_messages(topic, Some(&d.key.to_be_bytes().to_vec()), Some(message))
            .await?;
    }
    Ok(())
}

#[ignore]
#[tokio::test]
async fn send_profileringer() -> anyhow::Result<()> {
    let producer = TestKafkaProducer::new()?;
    let topic = get_topic(&RuntimeEnv::Local, &Topic::Profilering);
    let data = TestData::gen_test_data();
    for d in data {
        let message = create_dummy_profilering(
            d.identitetsnummer,
            d.periode_id,
            d.opplysninger_id,
            d.profilering_id,
        );
        println!(
            "Sender melding ({}): {:?}",
            OffsetDateTime::now_utc(),
            message
        );
        producer
            .send_paw_avro_messages(topic, Some(&d.key.to_be_bytes().to_vec()), Some(message))
            .await?;
    }
    Ok(())
}

#[ignore]
#[tokio::test]
async fn send_egenvurderinger() -> anyhow::Result<()> {
    let producer = TestKafkaProducer::new()?;
    let topic = get_topic(&RuntimeEnv::Local, &Topic::Egenvurdering);
    let data = TestData::gen_test_data();
    for d in data {
        let message = create_dummy_egenvurdering(
            d.identitetsnummer,
            d.periode_id,
            d.profilering_id,
            d.egenvurdering_id,
        );
        println!(
            "Sender melding timestamp: {} key: {}, value: {:?}",
            OffsetDateTime::now_utc(),
            d.key,
            message
        );
        producer
            .send_paw_avro_messages(topic, Some(&d.key.to_be_bytes().to_vec()), Some(message))
            .await?;
    }
    Ok(())
}

#[ignore]
#[tokio::test]
async fn send_bekreftelser() -> anyhow::Result<()> {
    let producer = TestKafkaProducer::new()?;
    let topic = get_topic(&RuntimeEnv::Local, &Topic::Bekreftelse);
    let data = TestData::gen_test_data();
    for d in data {
        let message = create_dummy_bekreftelse(
            d.identitetsnummer,
            d.periode_id,
            d.bekreftelse_id,
            d.bekreftelse_gjelder_fra,
            d.bekreftelse_gjelder_til,
            false,
            true,
        );
        println!(
            "Sender melding timestamp: {} key: {}, value: {:?}",
            OffsetDateTime::now_utc(),
            d.key,
            message
        );
        producer
            .send_paw_avro_messages(topic, Some(&d.key.to_be_bytes().to_vec()), Some(message))
            .await?;
    }
    Ok(())
}

#[ignore]
#[tokio::test]
async fn send_start_paavegneav() -> anyhow::Result<()> {
    let producer = TestKafkaProducer::new()?;
    let topic = get_topic(&RuntimeEnv::Local, &Topic::PaaVegneAv);
    let data = TestData::gen_test_data();
    for d in data {
        let message = create_dummy_start_paavegneav(
            d.periode_id,
            Bekreftelsesloesning::Arbeidssoekerregisteret,
        );
        println!(
            "Sender melding timestamp: {} key: {}, value: {:?}",
            OffsetDateTime::now_utc(),
            d.key,
            message
        );
        producer
            .send_paw_avro_messages(topic, Some(&d.key.to_be_bytes().to_vec()), Some(message))
            .await?;
    }
    Ok(())
}

#[ignore]
#[tokio::test]
async fn send_stopp_paavegneav() -> anyhow::Result<()> {
    let producer = TestKafkaProducer::new()?;
    let topic = get_topic(&RuntimeEnv::Local, &Topic::PaaVegneAv);
    let data = TestData::gen_test_data();
    for d in data {
        let message = create_dummy_stopp_paavegneav(
            d.periode_id,
            Bekreftelsesloesning::Arbeidssoekerregisteret,
        );
        println!(
            "Sender melding timestamp: {} key: {}, value: {:?}",
            OffsetDateTime::now_utc(),
            d.key,
            message
        );
        producer
            .send_paw_avro_messages(topic, Some(&d.key.to_be_bytes().to_vec()), Some(message))
            .await?;
    }
    Ok(())
}

#[ignore]
#[tokio::test]
async fn send_start_oppfolgingsperioder() -> anyhow::Result<()> {
    let producer = TestKafkaProducer::new()?;
    let topic = "poao.siste-oppfolgingsperiode-v3";
    let data = TestData::gen_test_data();
    for d in data {
        let message = create_dummy_start_oppfolgingsperiode(
            d.oppfolgingsperiode_id,
            d.aktor_id,
            d.identitetsnummer,
            "1234",
        );
        println!(
            "Sender melding timestamp: {} key: {}, value: {:?}",
            OffsetDateTime::now_utc(),
            d.key,
            message
        );
        producer
            .send_json_messages(topic, Some(&d.key.to_be_bytes().to_vec()), Some(message))
            .await?;
    }
    Ok(())
}

#[ignore]
#[tokio::test]
async fn send_pdl_leesah_personhendelse() -> anyhow::Result<()> {
    let producer = TestKafkaProducer::new()?;
    let topic = "pdl.leesah-v1";
    let data = TestData::gen_test_data();
    for d in data {
        let navn = create_dummy_navn(d.fornavn, None, d.etternavn);
        let message = create_dummy_personhendelse_navn(
            vec![d.identitetsnummer],
            Endringstype::Opprettet,
            Some(navn),
        );
        println!(
            "Sender melding timestamp: {} key: {}, value: {:?}",
            OffsetDateTime::now_utc(),
            d.aktor_id,
            message
        );
        let key_strategy = SubjectNameStrategy::TopicNameStrategy(topic.to_string(), true);
        let value_strategy = SubjectNameStrategy::TopicNameStrategy(topic.to_string(), false);
        let key = producer
            .avro_serializer
            .serialize(d.aktor_id, &key_strategy)
            .await?;
        let payload = producer
            .avro_serializer
            .serialize(&message, &value_strategy)
            .await?;
        let record = FutureRecord::to(topic).key(&key).payload(&payload);
        producer.send_message(record).await;
    }
    Ok(())
}

#[ignore]
#[tokio::test]
async fn send_tiltak() -> anyhow::Result<()> {
    let producer = TestKafkaProducer::new()?;
    let topic = get_topic(&RuntimeEnv::Local, &Topic::Arbeidsmarkedstiltak);
    let data = TestData::gen_test_data();
    for d in data {
        let message = create_dummy_tiltak_hendelse_1(d.identitetsnummer);
        println!(
            "Sender melding timestamp: {} key: {}, value: {:?}",
            OffsetDateTime::now_utc(),
            d.key,
            message
        );
        producer
            .send_json_messages(
                topic,
                Some(&d.arbeidssoeker_id.to_be_bytes().to_vec()),
                Some(message),
            )
            .await?;
    }
    Ok(())
}

#[allow(unused)]
struct TestData {
    key: i64,
    arbeidssoeker_id: i64,
    aktor_id: &'static str,
    identitetsnummer: &'static str,
    fornavn: &'static str,
    etternavn: &'static str,
    periode_id: Uuid,
    periode_startet: Option<OffsetDateTime>,
    periode_avsluttet: Option<OffsetDateTime>,
    opplysninger_id: Uuid,
    profilering_id: Uuid,
    egenvurdering_id: Uuid,
    bekreftelse_id: Uuid,
    bekreftelse_gjelder_fra: Option<OffsetDateTime>,
    bekreftelse_gjelder_til: Option<OffsetDateTime>,
    oppfolgingsperiode_id: Uuid,
    tiltak_id: Uuid,
}

impl TestData {
    fn gen_test_data() -> Vec<TestData> {
        vec![TestData {
            key: -1017012345,
            arbeidssoeker_id: 1017012345,
            aktor_id: "101701234500",
            identitetsnummer: "01017012345",
            fornavn: "Ola",
            etternavn: "Nordmann",
            periode_id: Uuid::from_str("07206f7d-0323-483f-961b-bd571ff384df").unwrap(),
            periode_startet: Some(parse_rfc3339("2026-02-01T12:00:00Z").unwrap()),
            periode_avsluttet: Some(parse_rfc3339("2026-01-31T12:00:00Z").unwrap()),
            opplysninger_id: Uuid::from_str("e1c3d0e2-4b7b-4f1a-ae3b-2f5c6d7e8f9a").unwrap(),
            profilering_id: Uuid::from_str("da5f8f47-0a48-4553-98b6-aa4afa9cb059").unwrap(),
            egenvurdering_id: Uuid::from_str("c3d0e2e1-4b7b-4f1a-ae3b-2f5c6d7e8f9a").unwrap(),
            bekreftelse_id: Uuid::from_str("8b9311e6-ab49-41fa-adb9-e5a743370cdc").unwrap(),
            bekreftelse_gjelder_fra: Some(parse_rfc3339("2025-12-16T12:00:00Z").unwrap()),
            bekreftelse_gjelder_til: Some(parse_rfc3339("2025-12-31T12:00:00Z").unwrap()),
            oppfolgingsperiode_id: Uuid::from_str("6c34d105-b9cd-471f-b2b4-2812466f1c66").unwrap(),
            tiltak_id: Uuid::from_str("feaf2d19-537a-4dd3-9e1e-9617b6f69ad6").unwrap(),
        }]
    }
}

struct TestKafkaProducer {
    producer: FutureProducer,
    avro_serializer: AvroSerializer,
}

impl TestKafkaProducer {
    fn new() -> anyhow::Result<Self> {
        let kafka_config = Self::read_kafka_config()?;
        let config = kafka_config.rdkafka_client_config()?;
        let producer: FutureProducer = config.create()?;
        let schema_registry_settings = create_schema_registry_settings()?;
        let avro_serializer = AvroSerializer::new(schema_registry_settings.clone());
        Ok(Self {
            producer,
            avro_serializer,
        })
    }

    fn read_kafka_config() -> anyhow::Result<KafkaConfig> {
        let content = include_str!("kafka_config.toml");
        Ok(read_toml_config::<KafkaConfig>(content)?)
    }

    #[allow(unused)]
    async fn send_paw_avro_messages(
        &self,
        topic: &str,
        key: Option<&Vec<u8>>,
        message: Option<impl Serialize>,
    ) -> anyhow::Result<()> {
        match message {
            Some(m) => {
                let naming_strategy =
                    SubjectNameStrategy::TopicNameStrategy(topic.to_string(), false);
                let payload = self
                    .avro_serializer
                    .serialize(m, &naming_strategy)
                    .await
                    .expect("Failed to serialize message");
                let record = match key {
                    Some(k) => FutureRecord::<Vec<u8>, Vec<u8>>::to(topic)
                        .key(k)
                        .payload(&payload),
                    None => FutureRecord::<Vec<u8>, Vec<u8>>::to(topic).payload(&payload),
                };
                self.send_message(record).await
            }
            None => {
                let record = match key {
                    Some(k) => FutureRecord::<Vec<u8>, Vec<u8>>::to(topic).key(k),
                    None => FutureRecord::<Vec<u8>, Vec<u8>>::to(topic),
                };
                self.send_message(record).await
            }
        };

        Ok(())
    }

    #[allow(unused)]
    async fn send_json_messages(
        &self,
        topic: &str,
        key: Option<&Vec<u8>>,
        message: Option<impl Serialize>,
    ) -> anyhow::Result<()> {
        match message {
            Some(m) => {
                let payload = serde_json::to_vec(&m)?;
                let record = match key {
                    Some(k) => FutureRecord::<Vec<u8>, Vec<u8>>::to(topic)
                        .key(k)
                        .payload(&payload),
                    None => FutureRecord::<Vec<u8>, Vec<u8>>::to(topic).payload(&payload),
                };
                self.send_message(record).await
            }
            None => {
                let record = match key {
                    Some(k) => FutureRecord::<Vec<u8>, Vec<u8>>::to(topic).key(k),
                    None => FutureRecord::<Vec<u8>, Vec<u8>>::to(topic),
                };
                self.send_message(record).await
            }
        };

        Ok(())
    }

    #[allow(unused)]
    async fn send_message<K, P>(&self, record: FutureRecord<'_, K, P>) -> Delivery
    where
        K: ToBytes + ?Sized,
        P: ToBytes + ?Sized,
    {
        self.producer
            .send(record, Duration::ZERO)
            .await
            .expect("Failed to send message")
    }
}
