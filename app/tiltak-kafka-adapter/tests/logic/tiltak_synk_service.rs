use crate::support::config::{app_config, synk_config};
use crate::support::processor::TestBatchProcessor;
use crate::support::test_data::{
    TestData, count_tiltak_synk_by_status, finn_tiltak_synk_by_periode_id, for_timer_siden,
    init_pool, opprett_arbeidssoeker, opprett_komplett, opprett_komplett_batch,
};
use std::ops::ControlFlow;
use serde_env_field::EnvField;
use tiltak_kafka_adapter::logic::batch::process::BatchOutcome;
use tiltak_kafka_adapter::logic::service::tiltak_synk::{Gjenoppretting, TiltakSynkService};
use tiltak_kafka_adapter::model::dao::tiltak_synk;
use tiltak_kafka_adapter::model::dao::tiltak_synk::BatchTiltakSynkRow;
use tiltak_kafka_adapter::model::status::SynkStatus;
use uuid::Uuid;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn init_manglende_oppretter_venter() {
    let pool = init_pool().await;
    let config = synk_config();
    let test_data = TestData::from_scratch();
    opprett_arbeidssoeker(&pool, &test_data).await;
    let service = TiltakSynkService::new(pool.clone(), app_config(config.clone()));

    assert_eq!(service.init_manglende(&Uuid::new_v4()).await.unwrap(), 1);
    assert_eq!(service.init_manglende(&Uuid::new_v4()).await.unwrap(), 0);
    let row = finn_tiltak_synk_by_periode_id(&pool, &test_data.periode_id).await;
    assert_eq!(row.status, SynkStatus::Venter);
    assert_eq!(row.antall_feil, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn feilet_gaar_til_venter_eller_avbrutt_og_hengende_aktive_frigis() {
    let pool = init_pool().await;
    let mut config = synk_config();
    config.maks_feil_per_kjoering = 5;
    let service = TiltakSynkService::new(pool.clone(), app_config(config.clone()));

    let feilet_ni_ganger = TestData::from_antall_feil(9);
    let feilet_ti_ganger = TestData::from_antall_feil(10);
    let mut aktiv_gammel = TestData::from_status(SynkStatus::Aktiv);
    aktiv_gammel.status_endret = for_timer_siden(3);
    let aktiv_ny = TestData::from_status(SynkStatus::Aktiv);

    opprett_komplett(&pool, &feilet_ni_ganger).await;
    opprett_komplett(&pool, &feilet_ti_ganger).await;
    opprett_komplett(&pool, &aktiv_gammel).await;
    opprett_komplett(&pool, &aktiv_ny).await;

    let resultat = service.prosesser_feilede().await.unwrap();

    assert_eq!(
        resultat,
        Gjenoppretting {
            avbrutt: 1,
            til_venter: 1,
            hengende_aktive: 1
        }
    );

    let feilet_ni_ganger_row =
        finn_tiltak_synk_by_periode_id(&pool, &feilet_ni_ganger.periode_id).await;
    let feilet_ti_ganger_row =
        finn_tiltak_synk_by_periode_id(&pool, &feilet_ti_ganger.periode_id).await;
    let aktiv_gammel_row = finn_tiltak_synk_by_periode_id(&pool, &aktiv_gammel.periode_id).await;
    let aktiv_ny_row = finn_tiltak_synk_by_periode_id(&pool, &aktiv_ny.periode_id).await;

    assert_eq!(feilet_ni_ganger_row.status, SynkStatus::Venter);
    assert_eq!(feilet_ni_ganger_row.antall_feil, 9);
    assert_eq!(feilet_ti_ganger_row.status, SynkStatus::Avbrutt);
    assert_eq!(feilet_ti_ganger_row.antall_feil, 10);
    assert_eq!(aktiv_gammel_row.status, SynkStatus::Venter);
    assert_eq!(aktiv_gammel_row.antall_feil, 0);
    assert_eq!(aktiv_ny_row.status, SynkStatus::Aktiv);
    assert_eq!(aktiv_ny_row.antall_feil, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn avbrutt_og_ferdig_gaar_til_venter_etter_ventetid() {
    let pool = init_pool().await;
    let mut config = synk_config();
    config.maks_feil_per_kjoering = 5;
    let service = TiltakSynkService::new(pool.clone(), app_config(config.clone()));

    let mut avbrutt_gammel = TestData::from_status(SynkStatus::Avbrutt);
    avbrutt_gammel.sist_kjoert = for_timer_siden(3);
    avbrutt_gammel.antall_feil = 5;
    let mut avbrutt_ny = TestData::from_status(SynkStatus::Avbrutt);
    avbrutt_ny.sist_kjoert = for_timer_siden(1);
    avbrutt_ny.antall_feil = 5;
    let mut ferdig_gammel = TestData::from_status(SynkStatus::Ferdig);
    ferdig_gammel.sist_kjoert = for_timer_siden(3);
    let mut ferdig_ny = TestData::from_status(SynkStatus::Ferdig);
    ferdig_ny.sist_kjoert = for_timer_siden(1);

    opprett_komplett(&pool, &avbrutt_gammel).await;
    opprett_komplett(&pool, &avbrutt_ny).await;
    opprett_komplett(&pool, &ferdig_gammel).await;
    opprett_komplett(&pool, &ferdig_ny).await;

    let avbrutte_count = service.prosesser_avbrutte().await.unwrap();
    let ferdige_count = service.prosesser_ferdige().await.unwrap();

    assert_eq!(avbrutte_count, 1);
    assert_eq!(ferdige_count, 1);

    let avbrutt_gammel_row =
        finn_tiltak_synk_by_periode_id(&pool, &avbrutt_gammel.periode_id).await;
    let avbrutt_ny_row = finn_tiltak_synk_by_periode_id(&pool, &avbrutt_ny.periode_id).await;
    let ferdig_gammel_row = finn_tiltak_synk_by_periode_id(&pool, &ferdig_gammel.periode_id).await;
    let ferdig_ny_row = finn_tiltak_synk_by_periode_id(&pool, &ferdig_ny.periode_id).await;

    assert_eq!(avbrutt_gammel_row.status, SynkStatus::Venter);
    assert_eq!(avbrutt_gammel_row.antall_feil, 0);
    assert_eq!(avbrutt_ny_row.status, SynkStatus::Avbrutt);
    assert_eq!(avbrutt_ny_row.antall_feil, 5);
    assert_eq!(ferdig_gammel_row.status, SynkStatus::Venter);
    assert_eq!(ferdig_gammel_row.antall_feil, 0);
    assert_eq!(ferdig_ny_row.status, SynkStatus::Ferdig);
    assert_eq!(ferdig_ny_row.antall_feil, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn resultat_og_frigi_respekterer_synk_id() {
    let pool = init_pool().await;
    let config = synk_config();
    let service = TiltakSynkService::new(pool.clone(), app_config(config.clone()));

    let synk_id = Uuid::new_v4();
    let mut ferdig = TestData::from_status(SynkStatus::Aktiv);
    ferdig.synk_id = synk_id;
    let mut feilet = TestData::from_status(SynkStatus::Aktiv);
    feilet.synk_id = synk_id;
    let mut frigitt = TestData::from_status(SynkStatus::Aktiv);
    frigitt.synk_id = synk_id;
    let annen = TestData::from_status(SynkStatus::Aktiv);

    opprett_komplett(&pool, &ferdig).await;
    opprett_komplett(&pool, &feilet).await;
    opprett_komplett(&pool, &frigitt).await;
    opprett_komplett(&pool, &annen).await;

    let mut tx = pool.begin().await.unwrap();
    let ferdig_count =
        tiltak_synk::update_resultat(&mut tx, &ferdig.periode_id, &synk_id, &SynkStatus::Ferdig)
            .await
            .unwrap();
    let feilet_count =
        tiltak_synk::update_resultat(&mut tx, &feilet.periode_id, &synk_id, &SynkStatus::Feilet)
            .await
            .unwrap();
    tx.commit().await.unwrap();
    let aktive_frigitt_count = service.frigi_aktive(&synk_id).await.unwrap();

    assert_eq!(ferdig_count, 1);
    assert_eq!(feilet_count, 1);
    assert_eq!(aktive_frigitt_count, 1);

    let ferdig_row = finn_tiltak_synk_by_periode_id(&pool, &ferdig.periode_id).await;
    let feilet_row = finn_tiltak_synk_by_periode_id(&pool, &feilet.periode_id).await;
    let frigitt_row = finn_tiltak_synk_by_periode_id(&pool, &frigitt.periode_id).await;
    let annen_row = finn_tiltak_synk_by_periode_id(&pool, &annen.periode_id).await;

    assert_eq!(ferdig_row.status, SynkStatus::Ferdig);
    assert_eq!(ferdig_row.antall_feil, 0);
    assert_eq!(feilet_row.status, SynkStatus::Feilet);
    assert_eq!(feilet_row.antall_feil, 1);
    assert_eq!(frigitt_row.status, SynkStatus::Venter);
    assert_eq!(frigitt_row.antall_feil, 0);
    assert_eq!(annen_row.status, SynkStatus::Aktiv);
    assert_eq!(annen_row.antall_feil, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn behandler_alle_batcher_til_ingen_venter() {
    let pool = init_pool().await;
    let mut config = synk_config();
    config.batch_min_size = EnvField::from(10);
    let service = TiltakSynkService::new(pool.clone(), app_config(config.clone()));

    opprett_komplett_batch(&pool, 25, SynkStatus::Venter).await;

    let mut batcher = Vec::new();

    let slutt = service
        .prosesser_ventende(
            &Uuid::new_v4(),
            i64::MAX,
            &mut TestBatchProcessor(|rader: Vec<_>| {
                batcher.push(rader.len());
                ControlFlow::Continue(())
            }),
        )
        .await
        .unwrap();

    assert_eq!(slutt, BatchOutcome::IngenVentende);
    assert_eq!(batcher, vec![10, 10, 5]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn avslutter_uten_aa_vente_naar_alle_venter_er_laast_av_annen_instans() {
    let pool = init_pool().await;
    let config = synk_config();
    let service = TiltakSynkService::new(pool.clone(), app_config(config.clone()));

    opprett_komplett_batch(&pool, 3, SynkStatus::Venter).await;

    let mut annen_instans = pool.begin().await.unwrap();
    let laaste = tiltak_synk::select_batch(&mut annen_instans, &Uuid::new_v4(), 10)
        .await
        .unwrap();
    assert_eq!(laaste.len(), 3);

    let slutt = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        service.prosesser_ventende(
            &Uuid::new_v4(),
            i64::MAX,
            &mut TestBatchProcessor(|_| panic!("skal ikke behandle noe")),
        ),
    )
    .await
    .expect("Batchløkken skal ikke vente på låste rader")
    .unwrap();

    assert_eq!(slutt, BatchOutcome::IngenVentende);
    annen_instans.commit().await.unwrap();

    let aktiv_count = count_tiltak_synk_by_status(&pool, &SynkStatus::Aktiv).await;
    assert_eq!(aktiv_count, 3);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stopper_naar_behandling_ber_om_det() {
    let pool = init_pool().await;
    let config = synk_config();
    let service = TiltakSynkService::new(pool.clone(), app_config(config.clone()));

    opprett_komplett_batch(&pool, 25, SynkStatus::Venter).await;

    let mut kall = 0;

    let slutt = service
        .prosesser_ventende(
            &Uuid::new_v4(),
            i64::MAX,
            &mut TestBatchProcessor(|_| {
                kall += 1;
                ControlFlow::Break(())
            }),
        )
        .await
        .unwrap();

    assert_eq!(slutt, BatchOutcome::Stoppet);
    assert_eq!(kall, 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hengende_aktiv_frigis_etter_aktiv_timeout() {
    let pool = init_pool().await;
    let mut config = synk_config();
    config.aktiv_timeout = std::time::Duration::from_mins(30);
    let service = TiltakSynkService::new(pool.clone(), app_config(config.clone()));

    let mut aktiv_en_time = TestData::from_status(SynkStatus::Aktiv);
    aktiv_en_time.status_endret = for_timer_siden(1);
    let aktiv_ny = TestData::from_status(SynkStatus::Aktiv);
    opprett_komplett(&pool, &aktiv_en_time).await;
    opprett_komplett(&pool, &aktiv_ny).await;

    let resultat = service.prosesser_feilede().await.unwrap();

    assert_eq!(resultat.hengende_aktive, 1);
    let en_time_row = finn_tiltak_synk_by_periode_id(&pool, &aktiv_en_time.periode_id).await;
    let ny_row = finn_tiltak_synk_by_periode_id(&pool, &aktiv_ny.periode_id).await;
    assert_eq!(en_time_row.status, SynkStatus::Venter);
    assert_eq!(ny_row.status, SynkStatus::Aktiv);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stopper_naar_kvoten_er_brukt() {
    let pool = init_pool().await;
    let mut config = synk_config();
    config.batch_min_size = EnvField::from(10);
    let service = TiltakSynkService::new(pool.clone(), app_config(config.clone()));

    opprett_komplett_batch(&pool, 25, SynkStatus::Venter).await;

    let mut batcher = Vec::new();

    let slutt = service
        .prosesser_ventende(
            &Uuid::new_v4(),
            15,
            &mut TestBatchProcessor(|rader: Vec<_>| {
                batcher.push(rader.len());
                ControlFlow::Continue(())
            }),
        )
        .await
        .unwrap();

    assert_eq!(slutt, BatchOutcome::KvoteBrukt);
    assert_eq!(batcher, vec![10, 5]);
    assert_eq!(
        count_tiltak_synk_by_status(&pool, &SynkStatus::Venter).await,
        10
    );
    assert_eq!(
        count_tiltak_synk_by_status(&pool, &SynkStatus::Aktiv).await,
        15
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn kvoten_tar_eldste_sist_kjoert_foerst() {
    let pool = init_pool().await;
    let config = synk_config();
    let service = TiltakSynkService::new(pool.clone(), app_config(config.clone()));

    let mut eldst = TestData::from_status(SynkStatus::Venter);
    eldst.sist_kjoert = for_timer_siden(30);
    let mut mellom = TestData::from_status(SynkStatus::Venter);
    mellom.sist_kjoert = for_timer_siden(20);
    let mut nyest = TestData::from_status(SynkStatus::Venter);
    nyest.sist_kjoert = for_timer_siden(10);
    for v in [&nyest, &eldst, &mellom] {
        opprett_komplett(&pool, v).await;
    }

    let mut behandlet = Vec::new();
    let slutt = service
        .prosesser_ventende(
            &Uuid::new_v4(),
            2,
            &mut TestBatchProcessor(|rader: Vec<BatchTiltakSynkRow>| {
                behandlet.extend(rader.into_iter().map(|rad| rad.periode_id));
                ControlFlow::Continue(())
            }),
        )
        .await
        .unwrap();

    assert_eq!(slutt, BatchOutcome::KvoteBrukt);
    behandlet.sort();
    let mut forventet = vec![eldst.periode_id, mellom.periode_id];
    forventet.sort();
    assert_eq!(behandlet, forventet);
    let nyest_row = finn_tiltak_synk_by_periode_id(&pool, &nyest.periode_id).await;
    assert_eq!(nyest_row.status, SynkStatus::Venter);
    assert_eq!(nyest_row.antall_feil, 0);
}
