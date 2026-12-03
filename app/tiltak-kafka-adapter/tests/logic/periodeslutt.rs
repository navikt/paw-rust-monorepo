use crate::support::clients::ClientFactory;
use crate::support::mocks::create_mocks_from_test_data;
use crate::support::producer::{SendtMelding, TestProducer};
use crate::support::test_data::{TestData, count_tiltak_deltakelse, init_pool, opprett_komplett};
use crate::support::{timestamp, uuid};
use schema_registry_converter::async_impl::schema_registry::SrSettings;
use sqlx::PgPool;
use std::sync::Arc;
use std::time::Duration;
use tiltak_kafka_adapter::logic::process::periode::PeriodeProcessor;
use tiltak_kafka_adapter::model::dao::arbeidssoeker;
use tiltak_kafka_adapter::model::dao::tiltak_deltakelse::{
    self, TiltakDeltakelseRow, TiltakOpphav,
};

const ARBEIDSSOEKER_ID: i64 = 12345;

async fn opprett_med_kontrollrader(pool: &PgPool, v: &TestData) {
    opprett_komplett(pool, v).await;
    let mut tx = pool.begin().await.unwrap();
    tiltak_deltakelse::erstatt(
        &mut tx,
        &v.periode_id,
        &[TiltakDeltakelseRow::new(
            uuid("a2da27f2-f06d-487c-b045-7538a06f0732"),
            timestamp("2026-11-27T10:00:00Z"),
            TiltakOpphav::Arena,
        )],
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn count_arbeidssoekere(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM arbeidssoekere")
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn avslutt(
    pool: &PgPool,
    v: &TestData,
    server_url: String,
    producer: Arc<TestProducer>,
) -> anyhow::Result<u64> {
    let key_gen_client = ClientFactory::new(server_url).create_key_gen_client();
    let processor = PeriodeProcessor::new(
        SrSettings::new("whatever".to_string()),
        key_gen_client,
        producer,
    );

    let mut tx = pool.begin().await?;
    let resultat = processor
        .periode_avsluttet(&mut tx, &v.periode_id, &v.identitetsnummer)
        .await;
    if resultat.is_ok() {
        tx.commit().await?;
    }
    resultat
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn periodeslutt_med_kontrollrader_sender_tombstone() {
    let pool = init_pool().await;
    let v = TestData::from_identitetsnummer("01017012345");
    opprett_med_kontrollrader(&pool, &v).await;
    let mocks = create_mocks_from_test_data(&vec![v.clone()]).await;
    let producer = TestProducer::new(None);

    avslutt(&pool, &v, mocks.server.url(), producer.clone())
        .await
        .unwrap();

    assert_eq!(
        producer.sendt(),
        vec![SendtMelding {
            arbeidssoeker_id: ARBEIDSSOEKER_ID,
            antall_deltakelser: None,
        }]
    );
    assert_eq!(count_arbeidssoekere(&pool).await, 0);
    assert_eq!(count_tiltak_deltakelse(&pool).await, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn periodeslutt_uten_kontrollrader_sender_ingenting() {
    let pool = init_pool().await;
    let v = TestData::from_identitetsnummer("01017012345");
    opprett_komplett(&pool, &v).await;
    let mocks = create_mocks_from_test_data(&vec![v.clone()]).await;
    let producer = TestProducer::new(None);

    avslutt(&pool, &v, mocks.server.url(), producer.clone())
        .await
        .unwrap();

    assert!(producer.sendt().is_empty());
    assert_eq!(count_arbeidssoekere(&pool).await, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sendefeil_ved_periodeslutt_ruller_tilbake() {
    let pool = init_pool().await;
    let v = TestData::from_identitetsnummer("01017012345");
    opprett_med_kontrollrader(&pool, &v).await;
    let mocks = create_mocks_from_test_data(&vec![v.clone()]).await;

    let resultat = avslutt(&pool, &v, mocks.server.url(), TestProducer::feilende()).await;

    assert!(resultat.is_err());
    assert_eq!(count_arbeidssoekere(&pool).await, 1);
    assert_eq!(count_tiltak_deltakelse(&pool).await, 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn periodeslutt_venter_paa_pagaende_synk() {
    let pool = init_pool().await;
    let v = TestData::from_identitetsnummer("01017012345");
    opprett_komplett(&pool, &v).await;
    let mocks = create_mocks_from_test_data(&vec![v.clone()]).await;

    let mut synk_tx = pool.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM arbeidssoekere WHERE periode_id = $1 FOR UPDATE")
        .bind(v.periode_id)
        .execute(&mut *synk_tx)
        .await
        .unwrap();

    let konsument = {
        let pool = pool.clone();
        let v = v.clone();
        let url = mocks.server.url();
        tokio::spawn(async move {
            let producer = TestProducer::new(None);
            avslutt(&pool, &v, url, producer).await.unwrap()
        })
    };

    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!konsument.is_finished(), "Konsumenten ventet ikke på låsen");
    assert_eq!(count_arbeidssoekere(&pool).await, 1);

    synk_tx.commit().await.unwrap();
    let slettet = tokio::time::timeout(Duration::from_secs(5), konsument)
        .await
        .expect("Konsumenten ble ikke ferdig etter at låsen ble sluppet")
        .unwrap();

    assert_eq!(slettet, 1);
    assert_eq!(count_arbeidssoekere(&pool).await, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn periodeslutt_under_foerste_synk_sender_tombstone() {
    let pool = init_pool().await;
    let v = TestData::from_identitetsnummer("01017012345");
    opprett_komplett(&pool, &v).await;
    let mocks = create_mocks_from_test_data(&vec![v.clone()]).await;
    let producer = TestProducer::new(None);

    let mut synk_tx = pool.begin().await.unwrap();
    arbeidssoeker::select_for_update(&mut synk_tx, &v.periode_id)
        .await
        .unwrap()
        .expect("Arbeidssøkeren finnes");
    tiltak_deltakelse::erstatt(
        &mut synk_tx,
        &v.periode_id,
        &[TiltakDeltakelseRow::new(
            uuid("a2da27f2-f06d-487c-b045-7538a06f0732"),
            timestamp("2026-11-27T10:00:00Z"),
            TiltakOpphav::Arena,
        )],
    )
    .await
    .unwrap();

    let konsument = {
        let pool = pool.clone();
        let v = v.clone();
        let url = mocks.server.url();
        let producer = producer.clone();
        tokio::spawn(async move { avslutt(&pool, &v, url, producer).await.unwrap() })
    };

    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!konsument.is_finished(), "Konsumenten ventet ikke på låsen");

    synk_tx.commit().await.unwrap();
    tokio::time::timeout(Duration::from_secs(5), konsument)
        .await
        .expect("Konsumenten ble ikke ferdig etter at låsen ble sluppet")
        .unwrap();

    assert_eq!(
        producer.sendt(),
        vec![SendtMelding {
            arbeidssoeker_id: ARBEIDSSOEKER_ID,
            antall_deltakelser: None,
        }]
    );
    assert_eq!(count_arbeidssoekere(&pool).await, 0);
    assert_eq!(count_tiltak_deltakelse(&pool).await, 0);
}
