use crate::support::clients::ClientFactory;
use crate::support::config::{app_config, synk_config};
use crate::support::mocks::{
    ErrorRequest, create_mocks_from_http_status, create_mocks_from_test_data,
    create_mocks_med_historikk,
};
use crate::support::producer::{SendtMelding, TestProducer};
use crate::support::test_data::{
    TestData, count_tiltak_deltakelse, count_tiltak_synk_by_status, finn_tiltak_synk_by_periode_id,
    init_pool, opprett_komplett, sett_ferdige_til_venter,
};
use crate::support::timestamp;
use chrono::{DateTime, Utc};
use serde_env_field::EnvField;
use sqlx::PgPool;
use std::sync::Arc;
use tiltak_kafka_adapter::config::SynkConfig;
use tiltak_kafka_adapter::logic::batch::process::{BatchOutcome, BatchResult};
use tiltak_kafka_adapter::logic::batch::tiltak_synk::TiltakSynkJobb;
use tiltak_kafka_adapter::logic::service::tiltak_synk::TiltakSynkService;
use tiltak_kafka_adapter::model::status::SynkStatus;
use uuid::Uuid;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hele_kjoeringen_fra_init_til_ferdig() {
    let pool = init_pool().await;

    let fnr_list = vec!["01017012345", "02017012345", "03017012345"];
    let ventende: Vec<TestData> = fnr_list
        .iter()
        .map(|&f| TestData::from_identitetsnummer(f))
        .collect();

    for v in &ventende {
        opprett_komplett(&pool, v).await;
    }

    let config = synk_config();
    let mocks = create_mocks_from_test_data(&ventende).await;

    let sender = TestProducer::new(None);
    let jobb = create_tiltak_synk_jobb(&pool, &config, mocks.server.url(), sender.clone());

    let kjoering = jobb.run(Uuid::new_v4()).await;

    assert_eq!(
        kjoering,
        BatchResult {
            synkronisert: 3,
            feilet: 0,
            frigitt: 0,
            kvote: 100,
            outcome: Some(BatchOutcome::IngenVentende),
        }
    );

    assert_eq!(sender.antall_sendt(), 3);

    for v in &ventende {
        let row = finn_tiltak_synk_by_periode_id(&pool, &v.periode_id).await;
        assert_eq!(row.status, SynkStatus::Ferdig);
        assert_eq!(row.antall_feil, 0);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn feilstatus_fra_mulighetsrommet_gir_feilet() {
    let pool = init_pool().await;

    let responses = vec![
        ErrorRequest::new("01017012345", 401),
        ErrorRequest::new("02017012345", 403),
        ErrorRequest::new("03017012345", 500),
    ];
    let ventende: Vec<TestData> = responses
        .iter()
        .map(|e| TestData::from_identitetsnummer(e.ident.as_str()))
        .collect();

    for v in &ventende {
        opprett_komplett(&pool, v).await;
    }

    let mut config = synk_config();
    config.maks_feil_per_kjoering = 3;
    let mocks = create_mocks_from_http_status(responses).await;

    let sender = TestProducer::new(None);
    let jobb = create_tiltak_synk_jobb(&pool, &config, mocks.server.url(), sender.clone());

    let kjoering = jobb.run(Uuid::new_v4()).await;

    assert_eq!(
        kjoering,
        BatchResult {
            synkronisert: 0,
            feilet: 3,
            frigitt: 0,
            kvote: 100,
            outcome: Some(BatchOutcome::Stoppet),
        }
    );

    assert_eq!(sender.antall_sendt(), 0);

    for v in &ventende {
        let row = finn_tiltak_synk_by_periode_id(&pool, &v.periode_id).await;
        assert_eq!(row.status, SynkStatus::Feilet);
        assert_eq!(row.antall_feil, 1);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn slettet_periode_under_kjoering_telles_ikke() {
    let pool = init_pool().await;

    let fnr_list = vec!["01017012345", "02017012345"];
    let ventende: Vec<TestData> = fnr_list
        .iter()
        .map(|&f| TestData::from_identitetsnummer(f))
        .collect();

    for v in &ventende {
        opprett_komplett(&pool, v).await;
    }

    let config = synk_config();
    let mocks = create_mocks_from_test_data(&ventende).await;
    let sender = TestProducer::new(Some(pool.clone()));
    let jobb = create_tiltak_synk_jobb(&pool, &config, mocks.server.url(), sender.clone());

    let kjoering = jobb.run(Uuid::new_v4()).await;

    assert_eq!(kjoering.synkronisert, 1);
    assert_eq!(kjoering.feilet, 0);
    assert_eq!(kjoering.outcome, Some(BatchOutcome::IngenVentende));
    assert_eq!(sender.antall_sendt(), 1);
    assert_eq!(
        count_tiltak_synk_by_status(&pool, &SynkStatus::Ferdig).await,
        1
    );
    let rader: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tiltak_synk")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rader, 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stopper_ved_maks_feil_og_frigir_resten() {
    let pool = init_pool().await;

    let ventende = TestData::batch_of_venter(15);
    let mut responses = Vec::new();
    for v in &ventende {
        responses.push(ErrorRequest::new(v.identitetsnummer.as_str(), 404));
        opprett_komplett(&pool, v).await;
    }

    let mut config = synk_config();
    config.batch_min_size = EnvField::from(4);
    config.batch_size_factor = 24.0;
    let mocks = create_mocks_from_http_status(responses).await;
    let jobb = create_tiltak_synk_jobb(&pool, &config, mocks.server.url(), TestProducer::new(None));

    let kjoering = jobb.run(Uuid::new_v4()).await;

    let feilet_count = count_tiltak_synk_by_status(&pool, &SynkStatus::Feilet).await;
    let venter_count = count_tiltak_synk_by_status(&pool, &SynkStatus::Venter).await;
    let aktiv_count = count_tiltak_synk_by_status(&pool, &SynkStatus::Aktiv).await;

    assert_eq!(kjoering.feilet, 10);
    assert_eq!(kjoering.frigitt, 2);
    assert_eq!(kjoering.outcome, Some(BatchOutcome::Stoppet));
    assert_eq!(feilet_count, 10);
    assert_eq!(venter_count, 5);
    assert_eq!(aktiv_count, 0);
}

const T1: &str = "2026-01-01T00:00:00Z";
const T2: &str = "2026-01-02T00:00:00Z";
const ARBEIDSSOEKER_ID: i64 = 12345;

async fn kjoer(
    pool: &PgPool,
    test_data: &TestData,
    deltakelser: &[(Uuid, DateTime<Utc>)],
    sender: Arc<TestProducer>,
) -> BatchResult {
    let mocks = create_mocks_med_historikk(test_data, deltakelser).await;
    let jobb = create_tiltak_synk_jobb(pool, &synk_config(), mocks.server.url(), sender);
    jobb.run(Uuid::new_v4()).await
}

fn verdi(antall_deltakelser: usize) -> SendtMelding {
    SendtMelding {
        arbeidssoeker_id: ARBEIDSSOEKER_ID,
        antall_deltakelser: Some(antall_deltakelser),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn foerste_synk_publiserer_og_lagrer_kontrollrader() {
    let pool = init_pool().await;
    let v = TestData::from_identitetsnummer("01017012345");
    opprett_komplett(&pool, &v).await;
    let sender = TestProducer::new(None);

    let id_1 = Uuid::new_v4();
    let id_2 = Uuid::new_v4();
    let oppdatert_1 = timestamp(T1);
    let kjoering = kjoer(
        &pool,
        &v,
        &[(id_1, oppdatert_1), (id_2, oppdatert_1)],
        sender.clone(),
    )
    .await;

    assert_eq!(kjoering.synkronisert, 1);
    assert_eq!(sender.sendt(), vec![verdi(2)]);
    assert_eq!(count_tiltak_deltakelse(&pool).await, 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ingen_historikk_og_ingen_kontrollrader_sender_ingenting() {
    let pool = init_pool().await;
    let v = TestData::from_identitetsnummer("01017012345");
    opprett_komplett(&pool, &v).await;
    let sender = TestProducer::new(None);

    let kjoering = kjoer(&pool, &v, &[], sender.clone()).await;

    assert_eq!(kjoering.synkronisert, 1);
    assert!(sender.sendt().is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn andre_synk_uten_endring_publiserer_ikke() {
    let pool = init_pool().await;
    let v = TestData::from_identitetsnummer("01017012345");
    opprett_komplett(&pool, &v).await;
    let sender = TestProducer::new(None);

    let id_1 = Uuid::new_v4();
    let oppdatert_1 = timestamp(T1);
    kjoer(&pool, &v, &[(id_1, oppdatert_1)], sender.clone()).await;
    assert_eq!(sett_ferdige_til_venter(&pool).await, 1);
    let kjoering = kjoer(&pool, &v, &[(id_1, oppdatert_1)], sender.clone()).await;

    assert_eq!(kjoering.synkronisert, 1);
    assert_eq!(sender.sendt(), vec![verdi(1)]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn endret_tidspunkt_publiserer_paa_nytt() {
    let pool = init_pool().await;
    let v = TestData::from_identitetsnummer("01017012345");
    opprett_komplett(&pool, &v).await;
    let sender = TestProducer::new(None);

    let id_1 = Uuid::new_v4();
    let oppdatert_1 = timestamp(T1);
    let oppdatert_2 = timestamp(T2);
    kjoer(&pool, &v, &[(id_1, oppdatert_1)], sender.clone()).await;
    sett_ferdige_til_venter(&pool).await;
    kjoer(&pool, &v, &[(id_1, oppdatert_2)], sender.clone()).await;

    assert_eq!(sender.sendt(), vec![verdi(1), verdi(1)]);
    assert_eq!(count_tiltak_deltakelse(&pool).await, 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn alt_borte_gir_tombstone_og_sletter_kontrollrader() {
    let pool = init_pool().await;
    let v = TestData::from_identitetsnummer("01017012345");
    opprett_komplett(&pool, &v).await;
    let sender = TestProducer::new(None);

    let id_1 = Uuid::new_v4();
    let oppdatert_1 = timestamp(T1);
    kjoer(&pool, &v, &[(id_1, oppdatert_1)], sender.clone()).await;
    sett_ferdige_til_venter(&pool).await;
    let kjoering = kjoer(&pool, &v, &[], sender.clone()).await;

    assert_eq!(kjoering.synkronisert, 1);
    assert_eq!(
        sender.sendt(),
        vec![
            verdi(1),
            SendtMelding {
                arbeidssoeker_id: ARBEIDSSOEKER_ID,
                antall_deltakelser: None,
            },
        ]
    );
    assert_eq!(count_tiltak_deltakelse(&pool).await, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sendefeil_gir_feilet_uten_kontrollrader() {
    let pool = init_pool().await;
    let v = TestData::from_identitetsnummer("01017012345");
    opprett_komplett(&pool, &v).await;

    let id_1 = Uuid::new_v4();
    let oppdatert_1 = timestamp(T1);
    let kjoering = kjoer(&pool, &v, &[(id_1, oppdatert_1)], TestProducer::feilende()).await;

    assert_eq!(kjoering.feilet, 1);
    let row = finn_tiltak_synk_by_periode_id(&pool, &v.periode_id).await;
    assert_eq!(row.status, SynkStatus::Feilet);
    assert_eq!(count_tiltak_deltakelse(&pool).await, 0);
}

fn create_tiltak_synk_jobb(
    pool: &PgPool,
    config: &SynkConfig,
    mockito_server_url: String,
    sender: Arc<TestProducer>,
) -> Arc<TiltakSynkJobb<TestProducer>> {
    let client_factory = ClientFactory::new(mockito_server_url);
    let config = app_config(config.clone());
    let tiltak_synk_service = TiltakSynkService::new(pool.clone(), config.clone());
    let key_gen_client = client_factory.create_key_gen_client();
    let mulighetsrommet_client = client_factory.create_mulighetsrommet_client();
    TiltakSynkJobb::new(
        config,
        pool.clone(),
        tiltak_synk_service,
        key_gen_client,
        mulighetsrommet_client,
        sender,
    )
}
