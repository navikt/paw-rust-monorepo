//! Integrasjonstester for uttrekk av innsyn fra den innleste meldingshistorikken.

mod common;

use std::{
    io::{Cursor, Read},
    sync::{Arc, Mutex},
    time::Duration,
};

use arbeidssoekerregisteret_internkontroll::features::{
    innlesing::metadata::record_metadata_id::RecordMetadataId,
    innsyn::hent_record_metadata::{
        finn_metadata_for_arbeidssoeker_id, finn_metadata_for_periode_id,
    },
};
use arbeidssoekerregisteret_internkontroll::features::{
    innsyn::{
        arbeidssoeker_ider::finn_arbeidssoeker_ider,
        http::InnsynState,
        innhold::{InnholdFeil, hent_innhold},
        kafka_henting::{KafkaHentingFeil, Plassering, hent_fra_kafka},
        melding::Melding as LagretMelding,
        perioder::finn_periode_ider,
        person::finn_person,
        profilering_kontroll::{ProfileringKontrollFeil, kontroller_profilering},
        sporingslogg::Sporingslogg,
        topics::{TopicFeil, Topicnavn, finn_topics},
        typer::{Offset, Partisjon},
        uttrekk,
    },
    visualisering::{VisState, routes},
};
use axum::{
    Extension, Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
};
use bekreftelse_interne_hendelser::BekreftelseHendelse;
use common::{
    TestApp,
    melding::{Innhold, Melding},
    topic_navn,
};
use eksterne_hendelser::profilering::Profilering;
use interne_hendelser::{InterneHendelser, vo::BrukerType};
use kafka_broker_testcontainer::kafka_broker::setup_kafka_broker_container;
use oauth2::principal::{NavAnsatt, Principal};
use paw_kafka::{kafka_config::KafkaConfig, topics::Topic};
use paw_rust_base::env::RuntimeEnv;
use paw_test::hendelse_builder::StartetBuilder;
use rdkafka::{
    ClientConfig, Message,
    producer::{FutureProducer, FutureRecord},
    util::Timeout,
};
use schema_registry_converter::async_impl::avro::AvroDecoder;
use serde_env_field::EnvField;
use serde_json::{Value, json};
use sqlx::postgres::PgPoolOptions;
use test_data_generator::eksterne_hendelser::{
    create_dummy_bekreftelse, create_dummy_egenvurdering, create_dummy_profilering,
    create_dummy_start_periode,
};
use tower::ServiceExt;
use types::arbeidssoeker_id::ArbeidssoekerId;
use types::{
    arbeidssoekerperiode_id::ArbeidssoekerperiodeId, identitetsnummer::Identitetsnummer,
    nav_ident::NavIdent,
};
use uuid::Uuid;
use zip::ZipArchive;

const A: &str = "11111111111";
const B: &str = "22222222222";
const C: &str = "33333333333";
const UKJENT: &str = "44444444444";
const T: i64 = 1_704_110_400_000;

fn identitetsnummer(verdi: &str) -> Identitetsnummer {
    Identitetsnummer::new(verdi.to_string()).unwrap()
}

#[derive(Clone, Copy)]
enum Sammenslaaing {
    ArbeidssoekerIdFlettetInn,
    IdentitetsnummerSammenslaatt,
}

fn startet(arbeidssoeker_id: i64, identitetsnummer: &str, hendelse_id: Uuid) -> StartetBuilder {
    StartetBuilder {
        hendelse_id,
        arbeidssoeker_id,
        identitetsnummer: identitetsnummer.to_string(),
        bruker_type: BrukerType::Sluttbruker,
        utfoert_av_id: identitetsnummer.to_string(),
        ..Default::default()
    }
}

fn sammenslaatt(variant: Sammenslaaing) -> InterneHendelser {
    let metadata = json!({
        "tidspunkt": 1_704_110_400.0,
        "utfoertAv": { "type": "SLUTTBRUKER", "id": B, "sikkerhetsnivaa": null },
        "kilde": "syntetisk-test",
        "aarsak": "test",
        "tidspunktFraKilde": null
    });
    let hendelse = match variant {
        Sammenslaaing::ArbeidssoekerIdFlettetInn => json!({
            "hendelseType": "intern.v1.arbeidssoeker_id_flettet_inn",
            "identitetsnummer": B,
            "id": 2,
            "hendelseId": Uuid::new_v4(),
            "metadata": metadata,
            "kilde": {
                "arbeidssoekerId": 1,
                "identitetsnummer": [A]
            }
        }),
        Sammenslaaing::IdentitetsnummerSammenslaatt => json!({
            "hendelseType": "intern.v1.identitetsnummer_sammenslaatt",
            "id": 1,
            "hendelseId": Uuid::new_v4(),
            "identitetsnummer": B,
            "metadata": metadata,
            "flyttedeIdentitetsnumre": [A],
            "flyttetTilArbeidssoekerId": 2
        }),
    };
    serde_json::from_value(hendelse).unwrap()
}

async fn seed_person(app: &TestApp, variant: Sammenslaaing) -> (Uuid, Uuid, Uuid) {
    let a_periode = Uuid::new_v4();
    let b_periode = Uuid::new_v4();
    let c_periode = Uuid::new_v4();
    app.les_inn(Melding::ny(startet(1, A, a_periode)).tidspunkt_ms(T + 30))
        .await;
    app.les_inn(Melding::ny(startet(2, B, b_periode)).tidspunkt_ms(T + 10))
        .await;
    app.les_inn(Melding::ny(startet(3, C, c_periode)).tidspunkt_ms(T + 5))
        .await;
    app.les_inn(Melding::ny(sammenslaatt(variant)).tidspunkt_ms(T + 20))
        .await;
    (a_periode, b_periode, c_periode)
}

fn bekreftelse_hendelse(arbeidssoeker_id: i64, periode_id: Uuid) -> BekreftelseHendelse {
    serde_json::from_value(json!({
        "hendelseType": "bekreftelse.melding_mottatt",
        "hendelseId": Uuid::new_v4(),
        "periodeId": periode_id,
        "arbeidssoekerId": arbeidssoeker_id,
        "hendelseTidspunkt": 1_704_110_400,
        "bekreftelseId": Uuid::new_v4()
    }))
    .unwrap()
}

async fn seed_innsyn_data(app: &TestApp) -> (Uuid, Uuid) {
    let (_, b_periode, c_periode) =
        seed_person(app, Sammenslaaing::ArbeidssoekerIdFlettetInn).await;
    app.les_inn(Melding::ny(bekreftelse_hendelse(2, b_periode)).tidspunkt_ms(T + 40))
        .await;
    app.les_inn(Melding::ny(bekreftelse_hendelse(3, c_periode)).tidspunkt_ms(T + 45))
        .await;
    let bekreftelse =
        create_dummy_bekreftelse(B, b_periode, Uuid::new_v4(), None, None, true, true);
    app.les_inn(Melding::ny(bekreftelse).tidspunkt_ms(T + 50))
        .await;
    let annen_bekreftelse =
        create_dummy_bekreftelse(C, c_periode, Uuid::new_v4(), None, None, true, true);
    app.les_inn(Melding::ny(annen_bekreftelse).tidspunkt_ms(T + 55))
        .await;
    (b_periode, c_periode)
}

#[tokio::test]
async fn finn_person_finner_begge_ider_via_arbeidssoeker_id_flettet_inn() {
    let app = TestApp::start().await;
    seed_person(&app, Sammenslaaing::ArbeidssoekerIdFlettetInn).await;

    let mut conn = app.pool.acquire().await.unwrap();
    let topicnavn = Topicnavn::for_miljo(&RuntimeEnv::Local);
    let topics = finn_topics(&mut conn, &topicnavn).await.unwrap();
    let person = finn_person(&mut conn, topics.hendelselogg, &identitetsnummer(B))
        .await
        .unwrap();
    assert_eq!(
        person.identitetsnumre,
        [identitetsnummer(A), identitetsnummer(B)].into()
    );
    assert_eq!(
        person.arbeidssoeker_ider,
        [ArbeidssoekerId(1), ArbeidssoekerId(2)].into()
    );
    assert!(!person.identitetsnumre.contains(&identitetsnummer(C)));
    assert!(!person.arbeidssoeker_ider.contains(&ArbeidssoekerId(3)));
}

#[tokio::test]
async fn finn_person_finner_begge_ider_via_identitetsnummer_sammenslaatt() {
    let app = TestApp::start().await;
    seed_person(&app, Sammenslaaing::IdentitetsnummerSammenslaatt).await;

    let mut conn = app.pool.acquire().await.unwrap();
    let topicnavn = Topicnavn::for_miljo(&RuntimeEnv::Local);
    let topics = finn_topics(&mut conn, &topicnavn).await.unwrap();
    let person = finn_person(&mut conn, topics.hendelselogg, &identitetsnummer(B))
        .await
        .unwrap();
    assert_eq!(
        person.identitetsnumre,
        [identitetsnummer(A), identitetsnummer(B)].into()
    );
    assert_eq!(
        person.arbeidssoeker_ider,
        [ArbeidssoekerId(1), ArbeidssoekerId(2)].into()
    );
}

#[tokio::test]
async fn finn_person_soek_paa_kildeident_gir_bare_kildeid_naar_sammenslaaingen_ligger_paa_maalid() {
    let app = TestApp::start().await;
    seed_person(&app, Sammenslaaing::ArbeidssoekerIdFlettetInn).await;

    let mut conn = app.pool.acquire().await.unwrap();
    let topicnavn = Topicnavn::for_miljo(&RuntimeEnv::Local);
    let topics = finn_topics(&mut conn, &topicnavn).await.unwrap();
    let person = finn_person(&mut conn, topics.hendelselogg, &identitetsnummer(A))
        .await
        .unwrap();
    // Kjent begrensning: sammenslåingen er lagret på ID 2, så søk på kilde-ID 1 finner den ikke.
    assert_eq!(person.identitetsnumre, [identitetsnummer(A)].into());
    assert_eq!(person.arbeidssoeker_ider, [ArbeidssoekerId(1)].into());
}

#[tokio::test]
async fn finn_periode_ider_tar_bare_med_startet_hendelse_fra_hendelsesloggen() {
    let app = TestApp::start().await;
    let startet_id = Uuid::new_v4();
    let avsluttet_id = Uuid::new_v4();
    app.les_inn(Melding::ny(startet(1, A, startet_id)).tidspunkt_ms(T))
        .await;
    let avsluttet: InterneHendelser = serde_json::from_value(json!({
        "hendelseType": "intern.v1.avsluttet",
        "hendelseId": Uuid::new_v4(),
        "id": 1,
        "identitetsnummer": A,
        "metadata": {
            "tidspunkt": 1_704_110_400.0,
            "utfoertAv": { "type": "SLUTTBRUKER", "id": A, "sikkerhetsnivaa": null },
            "kilde": "syntetisk-test",
            "aarsak": "test",
            "tidspunktFraKilde": null
        },
        "opplysninger": [],
        "periodeId": avsluttet_id
    }))
    .unwrap();
    app.les_inn(Melding::ny(avsluttet).tidspunkt_ms(T + 1))
        .await;
    app.les_inn(Melding::ny(create_dummy_start_periode(
        A,
        Uuid::new_v4(),
        None,
    )))
    .await;

    let mut conn = app.pool.acquire().await.unwrap();
    let topicnavn = Topicnavn::for_miljo(&RuntimeEnv::Local);
    let topics = finn_topics(&mut conn, &topicnavn).await.unwrap();
    assert_eq!(
        finn_periode_ider(&mut conn, topics.hendelselogg, &identitetsnummer(A))
            .await
            .unwrap(),
        [ArbeidssoekerperiodeId(startet_id)].into()
    );
}

#[tokio::test]
async fn uttrekk_ignorerer_bekreftelseshendelser_og_periodetopicet() {
    let app = TestApp::start().await;
    let periode_id = Uuid::new_v4();
    app.les_inn(Melding::ny(startet(9, B, periode_id))).await;

    let bekreftelseslogg_hendelse = bekreftelse_hendelse(9, periode_id);
    let bekreftelseslogg_id =
        serde_json::to_value(&bekreftelseslogg_hendelse).unwrap()["hendelseId"]
            .as_str()
            .unwrap()
            .to_string();
    app.les_inn(Melding::ny(bekreftelseslogg_hendelse)).await;

    let periode_topic_id = Uuid::new_v4();
    app.les_inn(Melding::ny(create_dummy_start_periode(
        UKJENT,
        periode_topic_id,
        None,
    )))
    .await;

    let topicnavn = Topicnavn::for_miljo(&RuntimeEnv::Local);
    let mut conn = app.pool.acquire().await.unwrap();
    let topics = finn_topics(&mut conn, &topicnavn).await.unwrap();
    assert!(
        finn_arbeidssoeker_ider(&mut conn, topics.hendelselogg, &identitetsnummer(UKJENT))
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        finn_periode_ider(&mut conn, topics.hendelselogg, &identitetsnummer(UKJENT))
            .await
            .unwrap()
            .is_empty()
    );

    let avro = AvroDecoder::new(app.sr_settings.clone());
    let kafka_config = KafkaConfig::new("innsyn-test", "PLAINTEXT");
    assert!(
        uttrekk::lag_uttrekk(
            &mut conn,
            &topicnavn,
            &avro,
            &kafka_config,
            &identitetsnummer(UKJENT)
        )
        .await
        .unwrap()
        .is_none()
    );
    let uttrekk = uttrekk::lag_uttrekk(
        &mut conn,
        &topicnavn,
        &avro,
        &kafka_config,
        &identitetsnummer(B),
    )
    .await
    .unwrap()
    .unwrap();
    let dokumenter = [
        uttrekk.hendelser,
        uttrekk.bekreftelser,
        uttrekk.profileringer,
    ];
    let samlet = serde_json::to_string(&dokumenter).unwrap();
    assert!(!samlet.contains(&bekreftelseslogg_id));
    assert!(!samlet.contains(&periode_topic_id.to_string()));
    assert!(
        dokumenter
            .iter()
            .all(|dokument| dokument.get("bekreftelseHendelseslogg").is_none())
    );
}

#[tokio::test]
async fn hent_innhold_uten_kafka_record_gir_mangler() {
    let app = TestApp::start().await;
    let mut conn = app.pool.acquire().await.unwrap();
    let id = RecordMetadataId::new(i64::MAX);
    assert!(matches!(
        hent_innhold(&mut conn, id).await,
        Err(InnholdFeil::Mangler(manglende)) if manglende == id
    ));
}

#[tokio::test]
async fn finn_topics_med_ukjent_navn_gir_topicfeil_ukjent() {
    let app = TestApp::start().await;
    let mut conn = app.pool.acquire().await.unwrap();
    let mut topicnavn = Topicnavn::for_miljo(&RuntimeEnv::Local);
    topicnavn.hendelselogg = "ukjent-hendelseslogg";
    assert!(matches!(
        finn_topics(&mut conn, &topicnavn).await,
        Err(TopicFeil::Ukjent("ukjent-hendelseslogg"))
    ));
}

#[tokio::test]
async fn hendelser_inkluderer_personens_meldinger_sortert_og_utelater_c() {
    let app = TestApp::start().await;
    seed_innsyn_data(&app).await;
    let mut tx = uttrekk::lesetransaksjon(&app.pool).await.unwrap();
    let topicnavn = Topicnavn::for_miljo(&RuntimeEnv::Local);
    let topics = finn_topics(&mut tx, &topicnavn).await.unwrap();
    let person = finn_person(&mut tx, topics.hendelselogg, &identitetsnummer(B))
        .await
        .unwrap();
    let (dokument, antall) =
        uttrekk::hendelser(&mut tx, topics.hendelselogg, &person.arbeidssoeker_ider)
            .await
            .unwrap();
    assert_eq!(antall, 3);

    let meldinger = dokument["hendelseslogg"].as_array().unwrap();
    assert_eq!(meldinger.len(), 3);
    assert!(meldinger.iter().all(Value::is_object));
    for melding in meldinger {
        for felt in ["partisjon", "offset", "kafkaTidspunkt"] {
            assert!(melding.get(felt).is_none(), "{felt} skal ikke være med");
        }
    }
    assert_eq!(meldinger[0]["identitetsnummer"], json!(B));
    assert_eq!(
        meldinger[1]["hendelseType"],
        json!("intern.v1.arbeidssoeker_id_flettet_inn")
    );
    assert_eq!(meldinger[2]["identitetsnummer"], json!(A));
    assert!(!serde_json::to_string(&dokument).unwrap().contains(C));

    assert!(dokument.get("bekreftelseHendelseslogg").is_none());

    let avro = AvroDecoder::new(app.sr_settings.clone());
    let kafka_config = KafkaConfig::new("innsyn-test", "PLAINTEXT");
    assert!(
        uttrekk::lag_uttrekk(
            &mut tx,
            &topicnavn,
            &avro,
            &kafka_config,
            &identitetsnummer(UKJENT)
        )
        .await
        .unwrap()
        .is_none()
    );
}

#[tokio::test]
async fn bekreftelser_finner_avro_melding_for_personens_periode() {
    let app = TestApp::start().await;
    let (b_periode, c_periode) = seed_innsyn_data(&app).await;
    let topicnavn = Topicnavn::for_miljo(&RuntimeEnv::Local);
    let decoder = AvroDecoder::new(app.sr_settings.clone());

    let mut tx = uttrekk::lesetransaksjon(&app.pool).await.unwrap();
    let topics = finn_topics(&mut tx, &topicnavn).await.unwrap();
    let person = finn_person(&mut tx, topics.hendelselogg, &identitetsnummer(B))
        .await
        .unwrap();
    let periode_ider = uttrekk::finn_alle_periode_ider(&mut tx, topics.hendelselogg, &person)
        .await
        .unwrap();
    assert!(periode_ider.contains(&ArbeidssoekerperiodeId(b_periode)));
    let (dokument, antall) =
        uttrekk::bekreftelser(&mut tx, topics.bekreftelse, &decoder, &periode_ider)
            .await
            .unwrap();
    assert_eq!(antall, 1);
    let meldinger = dokument["bekreftelser"].as_array().unwrap();
    assert_eq!(meldinger.len(), 1);
    assert_eq!(meldinger[0]["periodeId"], json!(b_periode));
    assert_ne!(meldinger[0]["periodeId"], json!(c_periode));
}

#[tokio::test]
async fn profileringer_og_egenvurderinger_begrenser_seg_til_personens_perioder() {
    let app = TestApp::start().await;
    let (_, b_periode, c_periode) =
        seed_person(&app, Sammenslaaing::ArbeidssoekerIdFlettetInn).await;
    let profilering: Profilering =
        create_dummy_profilering(B, b_periode, Uuid::new_v4(), Uuid::new_v4());
    let annen_profilering = create_dummy_profilering(C, c_periode, Uuid::new_v4(), Uuid::new_v4());
    let egenvurdering = create_dummy_egenvurdering(B, b_periode, profilering.id, Uuid::new_v4());
    let annen_egenvurdering =
        create_dummy_egenvurdering(C, c_periode, annen_profilering.id, Uuid::new_v4());
    app.les_inn(Melding::ny(profilering)).await;
    app.les_inn(Melding::ny(annen_profilering)).await;
    app.les_inn(Melding::ny(egenvurdering)).await;
    app.les_inn(Melding::ny(annen_egenvurdering)).await;

    let mut tx = uttrekk::lesetransaksjon(&app.pool).await.unwrap();
    let topicnavn = Topicnavn::for_miljo(&RuntimeEnv::Local);
    let topics = finn_topics(&mut tx, &topicnavn).await.unwrap();
    let person = finn_person(&mut tx, topics.hendelselogg, &identitetsnummer(B))
        .await
        .unwrap();
    let periode_ider = uttrekk::finn_alle_periode_ider(&mut tx, topics.hendelselogg, &person)
        .await
        .unwrap();
    assert!(periode_ider.contains(&ArbeidssoekerperiodeId(b_periode)));
    assert!(!periode_ider.contains(&ArbeidssoekerperiodeId(c_periode)));

    let mut profileringer = Vec::new();
    let mut egenvurderinger = Vec::new();
    for periode_id in periode_ider {
        profileringer.extend(
            finn_metadata_for_periode_id(&mut tx, topics.profilering, &periode_id)
                .await
                .unwrap(),
        );
        egenvurderinger.extend(
            finn_metadata_for_periode_id(&mut tx, topics.egenvurdering, &periode_id)
                .await
                .unwrap(),
        );
    }
    assert_eq!(profileringer.len(), 1);
    assert_eq!(egenvurderinger.len(), 1);
}

#[derive(Default)]
struct Kall {
    meldinger: Mutex<Vec<(String, String, String)>>,
    feiler: bool,
}

impl Sporingslogg for Kall {
    fn logg_blokkerende(
        &self,
        melding: &str,
        aktor: &NavIdent,
        sluttbruker: &Identitetsnummer,
    ) -> Result<(), String> {
        self.meldinger.lock().unwrap().push((
            melding.to_string(),
            aktor.as_ref().to_string(),
            sluttbruker.as_ref().to_string(),
        ));
        if self.feiler {
            Err("syntetisk feil".to_string())
        } else {
            Ok(())
        }
    }
}

fn kafka_config(brokers: &str) -> KafkaConfig {
    KafkaConfig {
        brokers: EnvField::from(brokers.to_string()),
        ..KafkaConfig::new("innsyn-integrasjonstest", "PLAINTEXT")
    }
}

fn innsyn_router(app: &TestApp, sporingslogg: Arc<Kall>, kafka_config: KafkaConfig) -> Router {
    innsyn_router_med_pool(app, app.pool.clone(), sporingslogg, kafka_config)
}

fn innsyn_router_med_pool(
    app: &TestApp,
    innsyn_pool: sqlx::PgPool,
    sporingslogg: Arc<Kall>,
    kafka_config: KafkaConfig,
) -> Router {
    routes(
        VisState {
            pg_pool: app.pool.clone(),
            hwm_version: 1,
            kafka_viewer: None,
            innsyn: Some(InnsynState {
                uttrekkstilgang: arbeidssoekerregisteret_internkontroll::features::innsyn::http::Uttrekkstilgang::KrevGruppe(Uuid::from_u128(42)),
                pg_pool: innsyn_pool,
                topicnavn: Topicnavn::for_miljo(&RuntimeEnv::Local),
                avro: Arc::new(AvroDecoder::new(app.sr_settings.clone())),
                kafka_config,
                sporingslogg,
            }),
        },
        None,
    )
    .layer(Extension(Principal::NavAnsatt(NavAnsatt {
        oid: "synthetic-oid".to_string(),
        ident: NavIdent::new("Z123456".to_string()),
        name: None,
        roles: vec![],
        groups: vec![Uuid::from_u128(42).to_string()],
    })))
}

/// Alle filene i zip-filen, med navn.
type Zip = std::collections::BTreeMap<String, Vec<u8>>;

async fn zip_innhold(response: axum::response::Response) -> Zip {
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers().get(header::CONTENT_TYPE).unwrap(),
        "application/zip"
    );
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let mut arkiv = ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut filer = Zip::new();
    for indeks in 0..arkiv.len() {
        let mut fil = arkiv.by_index(indeks).unwrap();
        let mut innhold = Vec::new();
        fil.read_to_end(&mut innhold).unwrap();
        filer.insert(fil.name().unwrap().to_string(), innhold);
    }
    filer
}

async fn zip_json_filer(
    response: axum::response::Response,
) -> (std::collections::BTreeMap<String, Value>, Zip) {
    let zip = zip_innhold(response).await;
    assert_eq!(
        zip.keys().collect::<Vec<_>>(),
        [
            "bekreftelser.json",
            "hendelser.json",
            "profileringer.json",
            "tidslinje.csv"
        ]
    );

    let mut filer = std::collections::BTreeMap::new();
    for navn in ["hendelser.json", "bekreftelser.json", "profileringer.json"] {
        let innhold = std::str::from_utf8(&zip[navn]).unwrap();
        assert!(
            innhold.starts_with("{\n  \"utrekk-info\": {"),
            "{navn} skal starte med utrekk-info"
        );
        if navn == "hendelser.json" {
            assert!(innhold.contains("\n  },\n  \"doc\": {"));
            assert!(
                innhold.find("\n  \"doc\": {").unwrap()
                    < innhold.find("\n  \"hendelseslogg\": [").unwrap()
            );
            for hendelsestype in [
                "intern.v1.startet",
                "intern.v1.avsluttet",
                "intern.v1.avvist",
                "intern.v1.opplysninger_om_arbeidssoeker",
            ] {
                assert!(innhold.contains(&format!("\"{hendelsestype}\"")));
            }
        }
        let dokument = serde_json::from_str(innhold).unwrap();
        filer.insert(navn.to_string(), dokument);
    }
    (filer, zip)
}

/// CSV-filene i zip-filen som (kolonner, rader).
type CsvFil = (Vec<String>, Vec<Vec<String>>);

fn les_csv(navn: &str, innhold: &[u8]) -> CsvFil {
    let innhold = innhold
        .strip_prefix(b"\xEF\xBB\xBF")
        .unwrap_or_else(|| panic!("{navn} skal starte med BOM"));
    let mut rader = csv::ReaderBuilder::new()
        .delimiter(b';')
        .has_headers(false)
        .from_reader(innhold)
        .into_records()
        .map(|rad| rad.unwrap().iter().map(str::to_string).collect::<Vec<_>>());
    let kolonner = rader.next().unwrap_or_default();
    let rader: Vec<_> = rader.collect();
    for rad in &rader {
        assert_eq!(rad.len(), kolonner.len(), "{navn}");
    }
    (kolonner, rader)
}

async fn zip_csv_filer(
    response: axum::response::Response,
) -> (std::collections::BTreeMap<String, CsvFil>, Zip) {
    let zip = zip_innhold(response).await;
    assert_eq!(
        zip.keys().collect::<Vec<_>>(),
        [
            "bekreftelser.csv",
            "egenvurderinger.csv",
            "hendelser.csv",
            "profileringer.csv",
            "tidslinje.csv"
        ]
    );
    let filer = zip
        .iter()
        .map(|(navn, innhold)| (navn.clone(), les_csv(navn, innhold)))
        .collect();
    (filer, zip)
}

/// Tidslinjen har én rad per melding, eldste først, og hver Ref peker på en
/// melding med samme tidspunkt: linjen der meldingen starter i JSON, eller
/// raden i Excel for CSV.
fn assert_tidslinje(zip: &Zip, antall_meldinger: usize) {
    let (kolonner, rader) = les_csv("tidslinje.csv", &zip["tidslinje.csv"]);
    assert_eq!(kolonner, ["Når", "Hva", "Hvem", "Ref"]);
    assert_eq!(rader.len(), antall_meldinger);
    let tidspunkter: Vec<_> = rader
        .iter()
        .map(|rad| {
            time::OffsetDateTime::parse(&rad[0], &time::format_description::well_known::Rfc3339)
                .unwrap()
        })
        .collect();
    assert!(tidspunkter.is_sorted(), "{rader:?}");

    let mut refs = std::collections::BTreeSet::new();
    for rad in &rader {
        assert!(
            refs.insert(rad[3].clone()),
            "Ref brukt to ganger: {}",
            rad[3]
        );
        let (fil, nummer) = rad[3].split_once(':').unwrap();
        let nummer: usize = nummer.parse().unwrap();
        let melding: Value = if fil.ends_with(".json") {
            let linjer: Vec<_> = std::str::from_utf8(&zip[fil]).unwrap().lines().collect();
            let slutt = (nummer - 1..linjer.len())
                .find(|&i| matches!(linjer[i], "    }" | "    },"))
                .unwrap();
            let tekst = linjer[nummer - 1..=slutt].join("\n");
            serde_json::from_str(tekst.trim_end_matches(',')).unwrap()
        } else {
            let (kolonner, rader) = les_csv(fil, &zip[fil]);
            let rad = &rader[nummer - 2];
            Value::Object(
                kolonner
                    .iter()
                    .zip(rad)
                    .map(|(k, v)| (k.replace('.', "/"), json!(v)))
                    .collect(),
            )
        };
        let tidspunkt = [
            "/metadata/tidspunkt",
            "/opplysningerOmArbeidssoeker/metadata/tidspunkt",
            "/svar/sendtInnAv/tidspunkt",
            "/sendtInnAv/tidspunkt",
        ]
        .iter()
        .find_map(|sti| {
            melding
                .pointer(sti)
                .or_else(|| melding.get(&sti[1..]))
                .filter(|v| !v.as_str().is_some_and(str::is_empty))
        })
        .unwrap_or_else(|| panic!("fant ikke tidspunkt for {}", rad[3]));
        assert_eq!(tidspunkt, &json!(rad[0]), "{}", rad[3]);
    }
}

/// Alle enkeltverdier i en melding som tekst, uten `null` og tom tekst.
fn verdier(verdi: &Value, ut: &mut Vec<String>) {
    match verdi {
        Value::Object(felt) => felt.values().for_each(|v| verdier(v, ut)),
        Value::Array(liste) => liste.iter().for_each(|v| verdier(v, ut)),
        Value::Null => {}
        Value::String(tekst) if tekst.is_empty() => {}
        Value::String(tekst) => ut.push(tekst.clone()),
        annet => ut.push(annet.to_string()),
    }
}

/// Hver verdi i JSON-meldingen står i nøyaktig én celle i CSV-raden, og ingen
/// celle har JSON.
fn assert_samme_innhold(navn: &str, json: &Value, csv: &CsvFil) {
    let meldinger = json.as_array().unwrap();
    let (kolonner, rader) = csv;
    assert_eq!(rader.len(), meldinger.len(), "{navn}");
    let mut unike = kolonner.clone();
    unike.sort();
    unike.dedup();
    assert_eq!(unike.len(), kolonner.len(), "{navn} har like kolonnenavn");
    for (melding, rad) in meldinger.iter().zip(rader) {
        let mut forventet = Vec::new();
        verdier(melding, &mut forventet);
        forventet.sort();
        let mut celler: Vec<_> = rad.iter().filter(|c| !c.is_empty()).cloned().collect();
        celler.sort();
        assert_eq!(celler, forventet, "{navn}");
        for celle in &celler {
            assert!(
                !celle.starts_with('{') && !celle.starts_with('['),
                "{navn}: {celle}"
            );
        }
    }
}

fn celle<'a>(csv: &'a CsvFil, rad: usize, kolonne: &str) -> &'a str {
    let (kolonner, rader) = csv;
    let indeks = kolonner.iter().position(|k| k == kolonne).unwrap();
    &rader[rad][indeks]
}

fn assert_innsyn_filename(response: &axum::response::Response) {
    let disposition = response
        .headers()
        .get(header::CONTENT_DISPOSITION)
        .unwrap()
        .to_str()
        .unwrap();
    let dato = disposition
        .strip_prefix("attachment; filename=\"innsyn-")
        .and_then(|navn| navn.strip_suffix(".zip\""))
        .unwrap();
    assert_eq!(dato.len(), 16);
    assert!(dato[..8].chars().all(|c| c.is_ascii_digit()));
    assert_eq!(&dato[8..9], "T");
    assert!(dato[9..15].chars().all(|c| c.is_ascii_digit()));
    assert_eq!(&dato[15..], "Z");
}

const AARSAK: &str = "PAW-1234";

async fn post(router: &Router, path: &str, identitetsnummer: &str) -> axum::response::Response {
    post_skjema(
        router,
        path,
        &format!("identitetsnummer={identitetsnummer}&aarsak={AARSAK}"),
    )
    .await
}

async fn post_skjema(router: &Router, path: &str, skjema: &str) -> axum::response::Response {
    let request = Request::post(path)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(skjema.to_string()))
        .unwrap();
    router.clone().oneshot(request).await.unwrap()
}

#[tokio::test]
async fn http_innsyn_validerer_sporingslogg_og_lager_nedlastinger() {
    let app = TestApp::start().await;
    seed_innsyn_data(&app).await;

    let sporingslogg = Arc::new(Kall::default());
    let router = innsyn_router(&app, sporingslogg.clone(), kafka_config("localhost:9092"));
    let response = post(&router, "/stats/innsyn/uttrekk", B).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_innsyn_filename(&response);
    let disposition = response
        .headers()
        .get(header::CONTENT_DISPOSITION)
        .unwrap()
        .to_str()
        .unwrap();
    assert!(!disposition.contains(B));
    let (filer, _) = zip_json_filer(response).await;
    assert_eq!(
        filer["hendelser.json"]["utrekk-info"]["uttrekk"],
        json!("hendelser")
    );
    assert_eq!(
        filer["hendelser.json"]["utrekk-info"]["identitetsnummer"],
        json!(B)
    );
    assert_eq!(
        filer["hendelser.json"]["utrekk-info"]["identitetsnumre"],
        json!([A, B])
    );
    assert_eq!(
        filer["bekreftelser.json"]["utrekk-info"]["uttrekk"],
        json!("bekreftelser")
    );
    assert_eq!(
        filer["profileringer.json"]["utrekk-info"]["uttrekk"],
        json!("profileringer")
    );
    let generert = &filer["hendelser.json"]["utrekk-info"]["generert"];
    assert_eq!(
        filer["bekreftelser.json"]["utrekk-info"]["generert"],
        *generert
    );
    assert_eq!(
        filer["profileringer.json"]["utrekk-info"]["generert"],
        *generert
    );
    assert_eq!(
        filer["hendelser.json"]["doc"],
        json!({
            "intern.v1.startet": "En arbeidssøkerperiode starter hvis ingen periode allerede er aktiv.",
            "intern.v1.avsluttet": "En arbeidssøkerperiode avsluttes.",
            "intern.v1.avvist": "Et forsøk på å starte en arbeidssøkerperiode avvises.",
            "intern.v1.opplysninger_om_arbeidssoeker": "Opplysninger om arbeidssøkeren sendes inn."
        })
    );
    for navn in ["hendelser.json", "bekreftelser.json", "profileringer.json"] {
        assert!(filer[navn].get("arbeidssoekerIder").is_none());
        assert!(filer[navn].get("periodeIder").is_none());
    }
    assert_eq!(
        sporingslogg.meldinger.lock().unwrap().as_slice(),
        [(
            format!("Uttrekk av data: {AARSAK}"),
            "Z123456".to_string(),
            B.to_string()
        )]
    );

    let feilende_sporingslogg = Arc::new(Kall {
        feiler: true,
        ..Default::default()
    });
    let innsyn_pool =
        PgPoolOptions::new().connect_lazy_with(app.pool.connect_options().as_ref().clone());
    let router = innsyn_router_med_pool(
        &app,
        innsyn_pool.clone(),
        feilende_sporingslogg.clone(),
        kafka_config("localhost:9092"),
    );
    let response = post(&router, "/stats/innsyn/uttrekk", B).await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(feilende_sporingslogg.meldinger.lock().unwrap().len(), 1);
    assert_eq!(innsyn_pool.size(), 0);

    let ugyldig_sporingslogg = Arc::new(Kall::default());
    let router = innsyn_router(
        &app,
        ugyldig_sporingslogg.clone(),
        kafka_config("localhost:9092"),
    );
    let response = post(&router, "/stats/innsyn/uttrekk", "123").await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    for skjema in [
        format!("identitetsnummer={B}"),
        format!("identitetsnummer={B}&aarsak="),
        format!("identitetsnummer={B}&aarsak=%20%20"),
        format!("identitetsnummer={B}&aarsak=Innsyn%20for%20{B}"),
        format!("identitetsnummer={B}&aarsak=PAW-1%0Afalsk%20linje"),
        format!("identitetsnummer={B}&aarsak={}", "a".repeat(201)),
    ] {
        let response = post_skjema(&router, "/stats/innsyn/uttrekk", &skjema).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{skjema}");
    }
    assert_eq!(ugyldig_sporingslogg.meldinger.lock().unwrap().len(), 0);

    let ukjent_sporingslogg = Arc::new(Kall::default());
    let router = innsyn_router(
        &app,
        ukjent_sporingslogg.clone(),
        kafka_config("localhost:9092"),
    );
    let response = post(&router, "/stats/innsyn/uttrekk", UKJENT).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(ukjent_sporingslogg.meldinger.lock().unwrap().len(), 1);

    let bekreftelseslogg = Arc::new(Kall::default());
    let router = innsyn_router(&app, bekreftelseslogg, kafka_config("localhost:9092"));
    let response = post(&router, "/stats/innsyn/uttrekk", B).await;
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn http_innsyn_avviser_skjema_fra_andre_nettsteder_foer_sporingslogg() {
    let app = TestApp::start().await;
    seed_innsyn_data(&app).await;
    let sporingslogg = Arc::new(Kall::default());
    let router = innsyn_router(&app, sporingslogg.clone(), kafka_config("localhost:9092"));
    for verdi in ["cross-site", "same-site", "none"] {
        let request = Request::post("/stats/innsyn/uttrekk")
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .header("sec-fetch-site", verdi)
            .body(Body::from(format!("identitetsnummer={B}&aarsak={AARSAK}")))
            .unwrap();
        let response = router.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{verdi}");
    }
    assert_eq!(sporingslogg.meldinger.lock().unwrap().len(), 0);

    let request = Request::post("/stats/innsyn/uttrekk")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header("sec-fetch-site", "same-origin")
        .body(Body::from(format!("identitetsnummer={B}&aarsak={AARSAK}")))
        .unwrap();
    let response = router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(sporingslogg.meldinger.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn http_innsyn_uleselig_melding_gir_trygg_500_uten_zip() {
    let app = TestApp::start().await;
    seed_person(&app, Sammenslaaing::ArbeidssoekerIdFlettetInn).await;

    let topicnavn = Topicnavn::for_miljo(&RuntimeEnv::Local);
    let mut conn = app.pool.acquire().await.unwrap();
    let topics = finn_topics(&mut conn, &topicnavn).await.unwrap();
    let person = finn_person(&mut conn, topics.hendelselogg, &identitetsnummer(B))
        .await
        .unwrap();
    let arbeidssoeker_id = *person.arbeidssoeker_ider.iter().next().unwrap();
    let id = finn_metadata_for_arbeidssoeker_id(&mut conn, topics.hendelselogg, arbeidssoeker_id)
        .await
        .unwrap()[0]
        .id;
    sqlx::query("UPDATE kafka_record SET record_value = $1 WHERE metadata_id = $2")
        .bind(b"private unreadable payload".to_vec())
        .bind(id)
        .execute(&mut *conn)
        .await
        .unwrap();
    drop(conn);

    let router = innsyn_router(
        &app,
        Arc::new(Kall::default()),
        kafka_config("localhost:9092"),
    );
    let response = post(&router, "/stats/innsyn/uttrekk", B).await;
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_ne!(
        response.headers().get(header::CONTENT_TYPE).unwrap(),
        "application/zip"
    );
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let text = String::from_utf8(body.to_vec()).unwrap();
    assert!(text.contains(&format!(
        "Uttrekket ble ikke laget fordi en melding ikke kunne leses. Oppgi record_metadata_id {id} ved feilsøking."
    )));
    assert!(!text.contains("private unreadable payload"));
}

#[tokio::test]
async fn kafka_henting_med_ny_tildeling_gir_aldri_forhaandshentede_meldinger() {
    // Etter første tildeling har librdkafka hentet mange meldinger etter
    // offseten inn i interne buffere. Ny tildeling på samme partisjon skal
    // forkaste dem (versjonsbarriere i librdkafka). Gjør den ikke det, gir
    // `hent_fra_kafka` feil offset tilbake og testen feiler.
    let (_kafka, kafka_brokers) = {
        let container = setup_kafka_broker_container(9092).await.unwrap();
        let brokers = format!("localhost:{}", container.port);
        (container, brokers)
    };
    let topic = "innsyn-test-ny-tildeling";
    let producer: FutureProducer = ClientConfig::new()
        .set("bootstrap.servers", &kafka_brokers)
        .set("security.protocol", "PLAINTEXT")
        .set("message.timeout.ms", "10000")
        .create()
        .unwrap();
    let mut produsert = Vec::new();
    for i in 0..50 {
        let payload = format!("melding-{i}");
        let levert = producer
            .send(
                FutureRecord::to(topic)
                    .key("innsyn-integrasjonstest")
                    .payload(&payload)
                    .partition(0),
                Timeout::After(Duration::from_secs(10)),
            )
            .await
            .unwrap();
        produsert.push((levert.offset, payload.into_bytes()));
    }

    // Hopper fram og tilbake, og henter samme offset to ganger på rad.
    let rekkefoelge = [30, 0, 49, 31, 1, 25, 25, 10];
    let plasseringer = rekkefoelge
        .iter()
        .map(|&i| Plassering {
            topic,
            partisjon: Partisjon::new(0),
            offset: Offset::new(produsert[i].0),
        })
        .collect();
    let hentet = hent_fra_kafka(kafka_config(&kafka_brokers), plasseringer)
        .await
        .unwrap();
    let forventet: Vec<_> = rekkefoelge
        .iter()
        .map(|&i| Some(produsert[i].1.clone()))
        .collect();
    assert_eq!(hentet, forventet);
}

#[tokio::test]
async fn kafka_henting_kontrollerer_profilering_og_lager_zip_uttrekk() {
    let app = TestApp::start().await;
    let (_kafka, kafka_brokers) = {
        let container = setup_kafka_broker_container(9092).await.unwrap();
        let brokers = format!("localhost:{}", container.port);
        (container, brokers)
    };
    let kafka_config = kafka_config(&kafka_brokers);
    let (b_periode, _) = seed_innsyn_data(&app).await;
    let profilering = create_dummy_profilering(B, b_periode, Uuid::new_v4(), Uuid::new_v4());
    let payload = profilering.payload(&app.sr_settings).await;
    let topic = topic_navn(&Topic::Profilering);
    let producer: FutureProducer = ClientConfig::new()
        .set("bootstrap.servers", &kafka_brokers)
        .set("security.protocol", "PLAINTEXT")
        .set("message.timeout.ms", "10000")
        .create()
        .unwrap();
    let delivery = producer
        .send(
            FutureRecord::to(topic)
                .key("innsyn-integrasjonstest")
                .payload(&payload)
                .partition(0),
            Timeout::After(Duration::from_secs(10)),
        )
        .await
        .unwrap();
    let partisjon = delivery.partition;
    let offset = delivery.offset;
    assert_eq!(partisjon, 0);

    let lagret = app
        .les_inn(
            Melding::ny(profilering.clone())
                .partisjon(partisjon)
                .offset(offset),
        )
        .await;
    assert_eq!(lagret.partition(), partisjon);
    assert_eq!(lagret.offset(), offset);

    let plassering = Plassering {
        topic,
        partisjon: Partisjon::new(partisjon),
        offset: Offset::new(offset),
    };
    let hentet = hent_fra_kafka(kafka_config.clone(), vec![plassering])
        .await
        .unwrap();
    assert_eq!(hentet, vec![Some(payload.clone())]);

    let manglende_offset = hent_fra_kafka(
        kafka_config.clone(),
        vec![Plassering {
            offset: Offset::new(offset + 10),
            ..plassering
        }],
    )
    .await
    .expect_err("offset uten melding skal feile");
    println!("Feil for ikke-eksisterende Kafka-offset: {manglende_offset:?}");
    assert!(matches!(
        manglende_offset,
        KafkaHentingFeil::Tidsavbrudd { .. }
            | KafkaHentingFeil::FeilOffset { .. }
            | KafkaHentingFeil::Kafka { .. }
    ));

    let avro = AvroDecoder::new(app.sr_settings.clone());
    let lagret_profilering = LagretMelding {
        id: RecordMetadataId::new(0),
        partisjon: Partisjon::new(partisjon),
        offset: Offset::new(offset),
        kafka_tidspunkt: None,
    };
    let riktig_periode = ArbeidssoekerperiodeId(b_periode);
    let avkodet =
        kontroller_profilering(&avro, &lagret_profilering, &riktig_periode, Some(&payload))
            .await
            .unwrap()
            .unwrap();
    assert_eq!(avkodet["periodeId"], json!(b_periode));

    let annen_periode = ArbeidssoekerperiodeId(Uuid::new_v4());
    assert!(matches!(
        kontroller_profilering(&avro, &lagret_profilering, &annen_periode, Some(&payload)).await,
        Err(ProfileringKontrollFeil::AnnenPeriode { .. })
    ));
    assert_eq!(
        kontroller_profilering(&avro, &lagret_profilering, &riktig_periode, None)
            .await
            .unwrap(),
        None
    );
    assert!(matches!(
        kontroller_profilering(&avro, &lagret_profilering, &riktig_periode, Some(&[])).await,
        Err(ProfileringKontrollFeil::Ulesbar(id)) if id == RecordMetadataId::new(0)
    ));

    let egenvurdering = create_dummy_egenvurdering(B, b_periode, profilering.id, Uuid::new_v4());
    app.les_inn(Melding::ny(egenvurdering)).await;

    let topicnavn = Topicnavn::for_miljo(&RuntimeEnv::Local);
    let avro = AvroDecoder::new(app.sr_settings.clone());
    let mut tx = uttrekk::lesetransaksjon(&app.pool).await.unwrap();
    let uttrekk = uttrekk::lag_uttrekk(
        &mut tx,
        &topicnavn,
        &avro,
        &kafka_config,
        &identitetsnummer(B),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(
        uttrekk.profileringer["profileringer"][0]["periodeId"],
        json!(b_periode)
    );
    assert_eq!(
        uttrekk.profileringer["egenvurderinger"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        uttrekk.profileringer["egenvurderinger"][0]["periodeId"],
        json!(b_periode)
    );

    let sporingslogg = Arc::new(Kall::default());
    let router = innsyn_router(&app, sporingslogg.clone(), kafka_config);
    let response = post(&router, "/stats/innsyn/uttrekk", B).await;
    assert_innsyn_filename(&response);
    let (filer, json_zip) = zip_json_filer(response).await;
    let antall_meldinger = ["hendelseslogg", "bekreftelser"]
        .iter()
        .zip(["hendelser.json", "bekreftelser.json"])
        .chain([
            (&"profileringer", "profileringer.json"),
            (&"egenvurderinger", "profileringer.json"),
        ])
        .map(|(liste, fil)| filer[fil][*liste].as_array().unwrap().len())
        .sum();
    assert!(antall_meldinger >= 3);
    assert_tidslinje(&json_zip, antall_meldinger);
    assert_eq!(
        filer["profileringer.json"]["profileringer"][0]["periodeId"],
        json!(b_periode)
    );
    assert_eq!(
        filer["profileringer.json"]["egenvurderinger"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(sporingslogg.meldinger.lock().unwrap().len(), 1);

    let response = post_skjema(
        &router,
        "/stats/innsyn/uttrekk",
        &format!("identitetsnummer={B}&aarsak={AARSAK}&format=csv"),
    )
    .await;
    assert_innsyn_filename(&response);
    let (csv, csv_zip) = zip_csv_filer(response).await;
    assert_tidslinje(&csv_zip, antall_meldinger);
    for (csv_navn, json_navn, liste) in [
        ("hendelser.csv", "hendelser.json", "hendelseslogg"),
        ("bekreftelser.csv", "bekreftelser.json", "bekreftelser"),
        ("profileringer.csv", "profileringer.json", "profileringer"),
        (
            "egenvurderinger.csv",
            "profileringer.json",
            "egenvurderinger",
        ),
    ] {
        assert_samme_innhold(csv_navn, &filer[json_navn][liste], &csv[csv_navn]);
    }
    assert!(!csv["hendelser.csv"].1.is_empty());
    for (csv_navn, liste) in [
        ("profileringer.csv", "profileringer"),
        ("egenvurderinger.csv", "egenvurderinger"),
    ] {
        let tidspunkt = filer["profileringer.json"][liste][0]["sendtInnAv"]["tidspunkt"]
            .as_str()
            .unwrap();
        assert!(tidspunkt.ends_with('Z'), "{tidspunkt}");
        assert_eq!(celle(&csv[csv_navn], 0, "sendtInnAv.tidspunkt"), tidspunkt);
    }
    assert_eq!(sporingslogg.meldinger.lock().unwrap().len(), 2);

    let response = post_skjema(
        &router,
        "/stats/innsyn/uttrekk",
        &format!("identitetsnummer={B}&aarsak={AARSAK}&format=xml"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(sporingslogg.meldinger.lock().unwrap().len(), 2);
}
