use crate::support::test_data::{TestData, init_pool, opprett_komplett};
use tiltak_kafka_adapter::model::dao::arbeidssoeker;
use tiltak_kafka_adapter::model::dao::tiltak_deltakelse::{self, TiltakDeltakelseRow};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn erstatt_og_select_rundtur() {
    let pool = init_pool().await;
    let test_data = TestData::from_scratch();
    opprett_komplett(&pool, &test_data).await;
    let rader = vec![
        TiltakDeltakelseRow {
            deltakelse_id: "deltakelse-1".to_string(),
            oppdatert_tidspunkt: "2026-11-27T10:00:00Z".to_string(),
        },
        TiltakDeltakelseRow {
            deltakelse_id: "deltakelse-2".to_string(),
            oppdatert_tidspunkt: "2026-11-27T11:00:00Z".to_string(),
        },
    ];

    let mut tx = pool.begin().await.unwrap();
    let antall = tiltak_deltakelse::erstatt(&mut tx, &test_data.periode_id, &rader)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let mut tx = pool.begin().await.unwrap();
    let lagrede_rader = tiltak_deltakelse::select_by_periode_id(&mut tx, &test_data.periode_id)
        .await
        .unwrap();
    let count = tiltak_deltakelse::count(&mut tx).await.unwrap();
    tx.commit().await.unwrap();

    assert_eq!(antall, 2);
    assert_eq!(lagrede_rader, rader);
    assert_eq!(count, 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn erstatt_med_tom_liste_sletter_rader() {
    let pool = init_pool().await;
    let test_data = TestData::from_scratch();
    opprett_komplett(&pool, &test_data).await;
    let rader = vec![TiltakDeltakelseRow {
        deltakelse_id: "deltakelse-1".to_string(),
        oppdatert_tidspunkt: "2026-11-27T10:00:00Z".to_string(),
    }];

    let mut tx = pool.begin().await.unwrap();
    tiltak_deltakelse::erstatt(&mut tx, &test_data.periode_id, &rader)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let mut tx = pool.begin().await.unwrap();
    let antall = tiltak_deltakelse::erstatt(&mut tx, &test_data.periode_id, &[])
        .await
        .unwrap();
    let lagrede_rader = tiltak_deltakelse::select_by_periode_id(&mut tx, &test_data.periode_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    assert_eq!(antall, 0);
    assert!(lagrede_rader.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sletting_av_arbeidssoeker_cascaderer_tiltak_deltakelser() {
    let pool = init_pool().await;
    let test_data = TestData::from_scratch();
    opprett_komplett(&pool, &test_data).await;
    let rader = vec![TiltakDeltakelseRow {
        deltakelse_id: "deltakelse-1".to_string(),
        oppdatert_tidspunkt: "2026-11-27T10:00:00Z".to_string(),
    }];

    let mut tx = pool.begin().await.unwrap();
    tiltak_deltakelse::erstatt(&mut tx, &test_data.periode_id, &rader)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let mut tx = pool.begin().await.unwrap();
    arbeidssoeker::delete_by_periode_id(&mut tx, &test_data.periode_id)
        .await
        .unwrap();
    let count = tiltak_deltakelse::count(&mut tx).await.unwrap();
    tx.commit().await.unwrap();

    assert_eq!(count, 0);
}
