mod common;

use arbeidssoekerregisteret_internkontroll::features::regler::{
    periode_startet_lik_foerste::PeriodeStartetLikFoerste, regel::Regel,
};
use common::{TestApp, melding::Melding};
use eksterne_hendelser::periode::Periode;
use paw_kafka::topics::Topic;
use paw_test::hendelse_builder::rfc3339;
use test_data_generator::eksterne_hendelser::create_dummy_start_periode;
use uuid::Uuid;

const T: i64 = 1_704_110_400_000;
const FNR: &str = "12345678901";
const TIDSPUNKT: &str = "2024-01-01T12:00:00.123Z";

fn periode(periode_id: Uuid, tidspunkt: &str) -> Periode {
    create_dummy_start_periode(FNR, periode_id, Some(rfc3339(tidspunkt)))
}

fn regel() -> Vec<Box<dyn Regel>> {
    vec![Box::new(PeriodeStartetLikFoerste)]
}

#[tokio::test]
async fn foerste_periode_startet_gir_ikke_funn() {
    let app = TestApp::start().await;
    app.les_inn(Melding::ny(periode(Uuid::new_v4(), TIDSPUNKT)).tidspunkt_ms(T))
        .await;

    app.kjor_regler(regel()).await;

    assert!(app.funn().await.is_empty());
}

#[tokio::test]
async fn senere_periode_startet_innenfor_toleransen_gir_ikke_funn() {
    for tidspunkt in ["2024-01-01T12:00:01.123Z", "2024-01-01T11:59:59.123Z"] {
        let app = TestApp::start().await;
        let id = Uuid::new_v4();
        app.les_inn(Melding::ny(periode(id, TIDSPUNKT)).tidspunkt_ms(T))
            .await;
        app.les_inn(Melding::ny(periode(id, tidspunkt)).tidspunkt_ms(T + 1))
            .await;

        app.kjor_regler(regel()).await;

        assert!(app.funn().await.is_empty(), "tidspunkt: {tidspunkt}");
    }
}

#[tokio::test]
async fn senere_periode_startet_med_stoerre_avvik_peker_paa_begge_meldinger() {
    let app = TestApp::start().await;
    let id = Uuid::new_v4();
    app.les_inn(Melding::ny(periode(id, TIDSPUNKT)).tidspunkt_ms(T))
        .await;
    app.les_inn(Melding::ny(periode(id, "2024-01-01T12:00:01.623Z")).tidspunkt_ms(T + 1))
        .await;

    app.kjor_regler(regel()).await;

    let periode_topic = common::topic_navn(&Topic::Periode).to_string();
    assert_eq!(
        app.funn_grunnlag().await,
        [(
            vec![(periode_topic.clone(), 1), (periode_topic, 0)],
            serde_json::json!({ "tidsavvik_ms": 1500 })
        )]
    );
    assert_eq!(app.funn().await[0].2, 1);
}

#[tokio::test]
async fn korrekt_senere_melding_sletter_ikke_tidligere_funn() {
    let app = TestApp::start().await;
    let id = Uuid::new_v4();
    app.les_inn(Melding::ny(periode(id, TIDSPUNKT)).tidspunkt_ms(T))
        .await;
    app.les_inn(Melding::ny(periode(id, "2024-01-01T12:00:01.623Z")).tidspunkt_ms(T + 1))
        .await;
    app.les_inn(Melding::ny(periode(id, TIDSPUNKT)).tidspunkt_ms(T + 2))
        .await;

    app.kjor_regler(regel()).await;

    let periode_topic = common::topic_navn(&Topic::Periode).to_string();
    assert_eq!(app.funn().await, [(periode_topic, 1, 1)]);
}

#[tokio::test]
async fn sammenligner_med_foerste_og_ikke_forrige_melding() {
    let app = TestApp::start().await;
    let id = Uuid::new_v4();
    app.les_inn(Melding::ny(periode(id, TIDSPUNKT)).tidspunkt_ms(T))
        .await;
    app.les_inn(Melding::ny(periode(id, "2024-01-01T12:00:00.623Z")).tidspunkt_ms(T + 1))
        .await;
    app.les_inn(Melding::ny(periode(id, "2024-01-01T12:00:01.623Z")).tidspunkt_ms(T + 2))
        .await;

    app.kjor_regler(regel()).await;

    let periode_topic = common::topic_navn(&Topic::Periode).to_string();
    assert_eq!(
        app.funn_grunnlag().await,
        [(
            vec![(periode_topic.clone(), 2), (periode_topic, 0)],
            serde_json::json!({ "tidsavvik_ms": 1500 })
        )]
    );
}

#[tokio::test]
async fn ulik_utfoert_av_med_likt_tidspunkt_gir_ikke_funn() {
    let app = TestApp::start().await;
    let id = Uuid::new_v4();
    let mut foerste = periode(id, TIDSPUNKT);
    foerste.startet.utfoert_av.id = "Z123456".into();
    app.les_inn(Melding::ny(foerste).tidspunkt_ms(T)).await;
    app.les_inn(Melding::ny(periode(id, TIDSPUNKT)).tidspunkt_ms(T + 1))
        .await;

    app.kjor_regler(regel()).await;

    assert!(app.funn().await.is_empty());
}
