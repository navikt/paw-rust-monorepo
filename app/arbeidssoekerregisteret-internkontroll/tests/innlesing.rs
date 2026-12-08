//! Innlesing ende til ende: melding inn, record_metadata og eventuell backup i databasen.
//! Oppsettet speiler app_runner, slik at topics, dekodere og backup-krav er de ekte.

mod common;

use arbeidssoekerregisteret_internkontroll::features::innlesing::record::kafka_record_oppslag::hent_kafka_record;
use arbeidssoekerregisteret_internkontroll::features::innlesing::{
    message_processor::InternkontrollMessageProcessor,
    metadata::{meldinger::Dekodere, signing_keys::SigningKeyDbIds},
    topic_catalog::subscribed_topics,
};
use common::melding::Melding;
use common::{TestApp, topic_navn};
use paw_kafka::signing::{RecordVerifier, SIGNATURE_HEADER, SIGNING_KEY_ID_HEADER};
use paw_kafka::topics::Topic;
use paw_rust_base::env::RuntimeEnv;
use paw_test::hendelse_builder::StartetBuilder;
use rdkafka::message::OwnedMessage;
use rdkafka::{Message, Timestamp};
use test_data_generator::eksterne_hendelser::create_dummy_start_periode;
use uuid::Uuid;

const TRACE: &str = "0af7651916cd43dd8448eb211c80319c";

async fn bruk_innebygde_signeringsnokler(app: &mut TestApp) {
    let katalog = subscribed_topics(RuntimeEnv::Local);
    let verifier = RecordVerifier::from_embedded_keys().unwrap();
    let mut conn = app.pool.acquire().await.unwrap();
    let signing_key_id_map = SigningKeyDbIds::new_from_db(verifier.key_ids(), &mut conn)
        .await
        .unwrap();
    app.processor = InternkontrollMessageProcessor::new(
        katalog.signing_required_catalog(),
        verifier,
        app.topic_ids.clone(),
        Dekodere::new(katalog.topic_names_mapping(), app.sr_settings.clone()),
        katalog,
        signing_key_id_map,
    );
}

fn frist_ms() -> i64 {
    let timestamp = ::types::time::parse_rfc3339("2026-10-01T00:00:00Z").unwrap();
    i64::try_from(timestamp.unix_timestamp_nanos().div_euclid(1_000_000)).unwrap()
}

fn melding_med_mismatch(partisjon: i32, tidspunkt_ms: i64) -> Melding<StartetBuilder> {
    Melding::ny(StartetBuilder::default())
        .partisjon(partisjon)
        .tidspunkt_ms(tidspunkt_ms)
        .header(SIGNATURE_HEADER, b"MAYCAQECAQE".to_vec())
        .header(
            SIGNING_KEY_ID_HEADER,
            b"prod-paw-api-inngang-ecdsa-v1".to_vec(),
        )
}

#[tokio::test]
async fn signaturstatus_for_manglende_og_feil_signatur_ved_fristen() {
    let mut app = TestApp::start().await;
    bruk_innebygde_signeringsnokler(&mut app).await;
    let frist_ms = frist_ms();
    let tilfeller = [
        (0, -1, false, "unsigned_before_required"),
        (1, -1, true, "unsigned_before_required"),
        (2, 0, false, "missing_signature"),
        (3, 0, true, "signature_mismatch"),
        (4, 1, false, "missing_signature"),
        (5, 1, true, "signature_mismatch"),
    ];

    for (partisjon, delta_ms, mismatch, _) in tilfeller {
        let timestamp_ms = frist_ms + delta_ms;
        let melding = if mismatch {
            melding_med_mismatch(partisjon, timestamp_ms)
        } else {
            Melding::ny(StartetBuilder::default())
                .partisjon(partisjon)
                .tidspunkt_ms(timestamp_ms)
        };
        app.les_inn(melding).await;
    }

    let statuser: Vec<(i32, String)> = sqlx::query_as(
        "SELECT record_partition, signature_status::text FROM record_metadata ORDER BY record_partition",
    )
    .fetch_all(&app.pool)
    .await
    .unwrap();
    assert_eq!(
        statuser,
        tilfeller
            .into_iter()
            .map(|(partisjon, _, _, status)| (partisjon, status.to_string()))
            .collect::<Vec<_>>()
    );
}

#[tokio::test]
async fn gammel_melding_bruker_referansetidens_signaturkrav() {
    let mut app = TestApp::start().await;
    bruk_innebygde_signeringsnokler(&mut app).await;
    let frist_ms = frist_ms();
    app.les_inn(
        Melding::ny(StartetBuilder::default())
            .partisjon(0)
            .tidspunkt_ms(frist_ms + 1),
    )
    .await;
    app.les_inn(
        Melding::ny(StartetBuilder::default())
            .partisjon(0)
            .tidspunkt_ms(frist_ms - 1),
    )
    .await;
    app.les_inn(melding_med_mismatch(0, frist_ms - 1)).await;

    let rader: Vec<(i64, i64, String)> = sqlx::query_as(
        "SELECT record_offset, record_timestamp_ms, signature_status::text
         FROM record_metadata ORDER BY record_offset",
    )
    .fetch_all(&app.pool)
    .await
    .unwrap();
    assert_eq!(
        rader,
        vec![
            (0, frist_ms + 1, "missing_signature".into()),
            (1, frist_ms - 1, "missing_signature".into()),
            (2, frist_ms - 1, "signature_mismatch".into()),
        ]
    );
}

#[tokio::test]
async fn meldinger_lagres_med_metadata_og_backup_etter_topic() {
    let app = TestApp::start().await;
    let pool = &app.pool;

    let startet = StartetBuilder {
        arbeidssoeker_id: 42,
        ..Default::default()
    };
    let periode_id = startet.hendelse_id;
    let startet = app
        .les_inn(
            Melding::ny(startet)
                .offset(0)
                .tidspunkt_ms(1_000)
                .header("traceparent", format!("00-{TRACE}-b7ad6b7169203331-01")),
        )
        .await;
    let ugyldig = OwnedMessage::new(
        Some(b"ikke json".to_vec()),
        None,
        topic_navn(&Topic::Hendelselogg).into(),
        Timestamp::CreateTime(1_100),
        0,
        1,
        None,
    );
    app.les_inn_raa(&ugyldig).await;
    let periode = create_dummy_start_periode("12345678901", periode_id, None);
    app.les_inn(Melding::ny(periode).offset(2).tidspunkt_ms(1_200))
        .await;

    type Rad = (
        i64,
        String,
        String,
        Option<String>,
        Option<Uuid>,
        Option<i64>,
        Option<Uuid>,
        bool,
    );
    let rader: Vec<Rad> = sqlx::query_as(
        "SELECT m.record_offset, m.signature_status::text, m.payload_status::text, m.meldingstype::text,
                m.periode_id, m.arbeidssoeker_id, m.trace_id, r.metadata_id IS NOT NULL
         FROM record_metadata m LEFT JOIN kafka_record r ON r.metadata_id = m.id
         ORDER BY m.record_offset",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    let usignert = || "unsigned_before_required".to_string();
    assert_eq!(
        rader,
        vec![
            (
                0,
                usignert(),
                "ok".into(),
                Some("hendelse_startet".into()),
                Some(periode_id),
                Some(42),
                Uuid::parse_str(TRACE).ok(),
                true
            ),
            (
                1,
                usignert(),
                "ugyldig".into(),
                None,
                None,
                None,
                None,
                true
            ),
            (
                2,
                usignert(),
                "ok".into(),
                Some("periode_startet".into()),
                Some(periode_id),
                None,
                None,
                false
            ),
        ]
    );

    let mut conn = pool.acquire().await.unwrap();
    let lagret = hent_kafka_record(&mut conn, app.topic_id(&Topic::Hendelselogg), 0, 0)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(lagret.payload(), startet.payload());
    assert_eq!(
        lagret.headers().map(rdkafka::message::Headers::count),
        Some(1)
    );
}

type Person = (Option<String>, Option<i64>, Option<String>, Option<String>);

async fn person(app: &TestApp, topic: &Topic) -> Person {
    sqlx::query_as(
        "SELECT identitetsnummer, utfoert_tidspunkt_ms, utfoert_av_type::text, utfoert_av_id
         FROM record_metadata WHERE topic_id = $1",
    )
    .bind(app.topic_id(topic))
    .fetch_one(&app.pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn hvem_det_gjelder_og_hvem_som_utfoerte_lagres_i_millisekunder() {
    let app = TestApp::start().await;
    app.les_inn(StartetBuilder {
        identitetsnummer: "11111111111".into(),
        utfoert_av_id: "Z123456".into(),
        bruker_type: interne_hendelser::vo::BrukerType::Veileder,
        tidspunkt: paw_test::hendelse_builder::rfc3339("2024-01-01T12:00:00.123Z"),
        ..Default::default()
    })
    .await;
    app.les_inn(create_dummy_start_periode(
        "22222222222",
        Uuid::new_v4(),
        Some(paw_test::hendelse_builder::rfc3339(
            "2024-01-01T12:00:00.456Z",
        )),
    ))
    .await;

    assert_eq!(
        person(&app, &Topic::Hendelselogg).await,
        (
            Some("11111111111".into()),
            Some(1_704_110_400_123),
            Some("veileder".into()),
            Some("Z123456".into())
        )
    );
    let (identitetsnummer, tidspunkt_ms, _, _) = person(&app, &Topic::Periode).await;
    assert_eq!(identitetsnummer.as_deref(), Some("22222222222"));
    assert_eq!(tidspunkt_ms, Some(1_704_110_400_456));
}
