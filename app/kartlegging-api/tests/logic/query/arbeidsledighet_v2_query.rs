use kartlegging_api::logic::query::arbeidsledighet_v2_query::{
    finn_for_identitetsnummer_query_request, finn_for_kontortilknytning_query_request,
};
use kartlegging_api::model::dto::arbeidssoeker_v2::ArbeidssoekerV2;
use kartlegging_api::model::dto::ledighet_v2::LedighetV2;
use kartlegging_api::model::dto::request::{
    IdentitetsnummerQueryRequest, TilknyttetKontorQueryRequest,
};
use mulighetsrommet::vo::{ArenaStatus, TiltakshistorikkOpphav};
use postgres_testcontainer::postgres::setup_postgres_container;
use sqlx::PgPool;
use time::macros::{date, datetime};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

const KONTOR_OSLO: &str = "0301";
const KONTOR_ANNET: &str = "0402";

async fn init_db() -> PgPool {
    let guard = setup_postgres_container()
        .await
        .expect("Kunne ikke starte Postgres-container");
    sqlx::migrate!("./migrations")
        .run(&guard.pg_pool)
        .await
        .expect("Kunne ikke kjøre migreringer");
    guard.pg_pool
}

fn fnr(arbeidssoeker_id: i64) -> String {
    format!("{:011}", 99_000_000_000 + arbeidssoeker_id)
}

fn aktor_id(arbeidssoeker_id: i64) -> String {
    format!("aktor-{arbeidssoeker_id}")
}

async fn insert_arbeidssoeker(
    pool: &PgPool,
    arbeidssoeker_id: i64,
    kontor_id: &str,
    arbeidssoeker_fra: OffsetDateTime,
) {
    sqlx::query(
        r#"
        INSERT INTO arbeidssoekere (id, aktor_id, identitetsnummer, fornavn, etternavn, inserted_timestamp)
        VALUES ($1, $2, $3, 'Test', 'Testesen', now())
        "#,
    )
    .bind(arbeidssoeker_id)
    .bind(aktor_id(arbeidssoeker_id))
    .bind(fnr(arbeidssoeker_id))
    .execute(pool)
    .await
    .expect("Kunne ikke lagre arbeidssøker");

    sqlx::query(
        r#"
        INSERT INTO kartlegginger (periode_id, arbeidssoeker_id, arbeidssoeker_fra, arbeidsledig_fra, inserted_timestamp)
        VALUES ($1, $2, $3, $3, now())
        "#,
    )
    .bind(Uuid::new_v4())
    .bind(arbeidssoeker_id)
    .bind(arbeidssoeker_fra)
    .execute(pool)
    .await
    .expect("Kunne ikke lagre kartlegging");

    sqlx::query(
        r#"
        INSERT INTO kontortilknytninger (id, aktor_id, identitetsnummer, kontor_id, kontor_navn, kontor_type, tidspunkt, inserted_timestamp)
        VALUES ($1, $2, $3, $4, $5, 'ARBEIDSOPPFOLGING', now(), now())
        "#,
    )
    .bind(Uuid::new_v4())
    .bind(aktor_id(arbeidssoeker_id))
    .bind(fnr(arbeidssoeker_id))
    .bind(kontor_id)
    .bind(format!("Nav {kontor_id}"))
    .execute(pool)
    .await
    .expect("Kunne ikke lagre kontortilknytning");
}

async fn insert_tiltak(
    pool: &PgPool,
    arbeidssoeker_id: i64,
    tittel: &str,
    status: ArenaStatus,
    start_dato: Option<Date>,
) {
    sqlx::query(
        r#"
        INSERT INTO tiltak (id, arbeidssoeker_id, identitetsnummer, tittel, type, status, opphav,
                            start_dato, slutt_dato, opprettet_tidspunkt, oppdatert_tidspunkt, inserted_timestamp)
        VALUES ($1, $2, $3, $4, 'ARBEIDSTRENING', $5, $6, $7, NULL, now(), now(), now())
        "#,
    )
    .bind(Uuid::new_v4())
    .bind(arbeidssoeker_id)
    .bind(fnr(arbeidssoeker_id))
    .bind(tittel)
    .bind(status.as_ref())
    .bind(TiltakshistorikkOpphav::Arena.as_ref())
    .bind(start_dato)
    .execute(pool)
    .await
    .expect("Kunne ikke lagre tiltak");
}

fn finn(arbeidssoekere: &[ArbeidssoekerV2], arbeidssoeker_id: i64) -> &ArbeidssoekerV2 {
    arbeidssoekere
        .iter()
        .find(|a| a.id == arbeidssoeker_id)
        .unwrap_or_else(|| panic!("Fant ikke arbeidssøker {arbeidssoeker_id}"))
}

fn siste_tiltak_tittel(arbeidssoeker: &ArbeidssoekerV2) -> Option<&str> {
    arbeidssoeker
        .siste_relevante_tiltak
        .as_ref()
        .map(|t| t.tittel.as_str())
}

async fn finn_for_identitetsnummer(pool: &PgPool, arbeidssoeker_id: i64) -> Vec<ArbeidssoekerV2> {
    let request = IdentitetsnummerQueryRequest {
        identitetsnummer: fnr(arbeidssoeker_id),
        paging: None,
    };
    let mut tx = pool.begin().await.expect("Kunne ikke starte transaksjon");
    finn_for_identitetsnummer_query_request(&mut tx, &request)
        .await
        .expect("Query feilet")
        .arbeidssoekere
}

async fn finn_for_kontor(pool: &PgPool, kontor_id: &str) -> Vec<ArbeidssoekerV2> {
    let request = TilknyttetKontorQueryRequest {
        kontor_id: kontor_id.to_string(),
        kontor_type: None,
        ledig_siden: None,
        paging: None,
    };
    let mut tx = pool.begin().await.expect("Kunne ikke starte transaksjon");
    finn_for_kontortilknytning_query_request(&mut tx, &request)
        .await
        .expect("Query feilet")
        .arbeidssoekere
}

#[tokio::test]
async fn identitetsnummer_gir_kun_egne_data_og_nyeste_tiltak() {
    let pool = init_db().await;
    let start = datetime!(2025-06-01 08:00 UTC);
    insert_arbeidssoeker(&pool, 1, KONTOR_OSLO, start).await;
    insert_arbeidssoeker(&pool, 2, KONTOR_ANNET, start).await;
    insert_tiltak(
        &pool,
        1,
        "as1-eldst",
        ArenaStatus::Fullfort,
        Some(date!(2024 - 01 - 01)),
    )
    .await;
    insert_tiltak(
        &pool,
        1,
        "as1-nyest",
        ArenaStatus::Gjennomfores,
        Some(date!(2026 - 01 - 01)),
    )
    .await;
    insert_tiltak(&pool, 1, "as1-uten-dato", ArenaStatus::Gjennomfores, None).await;
    insert_tiltak(
        &pool,
        2,
        "as2-enda-nyere",
        ArenaStatus::Gjennomfores,
        Some(date!(2026 - 06 - 01)),
    )
    .await;

    let arbeidssoekere = finn_for_identitetsnummer(&pool, 1).await;

    assert_eq!(arbeidssoekere.len(), 1);
    let as1 = &arbeidssoekere[0];
    assert_eq!(as1.id, 1);
    assert_eq!(as1.aktor_id, aktor_id(1));
    assert_eq!(
        as1.ledighet,
        Some(LedighetV2 {
            periode_startet: Some(start),
            aktiv_periode_startet: Some(start),
            ikke_jobbet_siden: Some(start.date()),
            helt_ledig_siden: Some(OffsetDateTime::now_utc().date()),
            siste_bekreftelse_levert: None
        })
    );
    assert_eq!(as1.kontortilknytninger.len(), 1);
    assert_eq!(as1.kontortilknytninger[0].kontor_id, KONTOR_OSLO);
    assert_eq!(siste_tiltak_tittel(as1), Some("as1-nyest"));
}

#[tokio::test]
async fn identitetsnummer_uten_tiltak_gir_ingen_siste_relevante_tiltak() {
    let pool = init_db().await;
    insert_arbeidssoeker(&pool, 1, KONTOR_OSLO, datetime!(2025-06-01 08:00 UTC)).await;
    insert_arbeidssoeker(&pool, 2, KONTOR_OSLO, datetime!(2025-06-01 08:00 UTC)).await;
    insert_tiltak(
        &pool,
        2,
        "as2",
        ArenaStatus::Gjennomfores,
        Some(date!(2026 - 01 - 01)),
    )
    .await;

    let arbeidssoekere = finn_for_identitetsnummer(&pool, 1).await;

    assert_eq!(arbeidssoekere.len(), 1);
    assert!(arbeidssoekere[0].siste_relevante_tiltak.is_none());
}

#[tokio::test]
async fn identitetsnummer_ukjent_gir_tom_respons() {
    let pool = init_db().await;
    insert_arbeidssoeker(&pool, 1, KONTOR_OSLO, datetime!(2025-06-01 08:00 UTC)).await;

    let arbeidssoekere = finn_for_identitetsnummer(&pool, 42).await;

    assert!(arbeidssoekere.is_empty());
}

#[tokio::test]
async fn kontortilknytning_gir_kun_arbeidssoekere_paa_kontoret_med_egne_tiltak() {
    let pool = init_db().await;
    insert_arbeidssoeker(&pool, 1, KONTOR_OSLO, datetime!(2025-01-01 08:00 UTC)).await;
    insert_arbeidssoeker(&pool, 2, KONTOR_OSLO, datetime!(2025-02-01 08:00 UTC)).await;
    insert_arbeidssoeker(&pool, 3, KONTOR_ANNET, datetime!(2025-03-01 08:00 UTC)).await;
    insert_tiltak(
        &pool,
        1,
        "as1-gammel",
        ArenaStatus::Fullfort,
        Some(date!(2023 - 01 - 01)),
    )
    .await;
    insert_tiltak(
        &pool,
        1,
        "as1-nyest",
        ArenaStatus::Gjennomfores,
        Some(date!(2025 - 01 - 01)),
    )
    .await;
    insert_tiltak(
        &pool,
        2,
        "as2-nyest",
        ArenaStatus::Gjennomfores,
        Some(date!(2025 - 06 - 01)),
    )
    .await;
    insert_tiltak(
        &pool,
        2,
        "as2-gammel",
        ArenaStatus::Fullfort,
        Some(date!(2024 - 06 - 01)),
    )
    .await;
    insert_tiltak(
        &pool,
        3,
        "as3-nyest",
        ArenaStatus::Gjennomfores,
        Some(date!(2026 - 06 - 01)),
    )
    .await;

    let arbeidssoekere = finn_for_kontor(&pool, KONTOR_OSLO).await;

    let mut ider: Vec<i64> = arbeidssoekere.iter().map(|a| a.id).collect();
    ider.sort();
    assert_eq!(ider, vec![1, 2]);

    let as1 = finn(&arbeidssoekere, 1);
    assert_eq!(as1.kontortilknytninger.len(), 1);
    assert_eq!(as1.kontortilknytninger[0].kontor_id, KONTOR_OSLO);
    assert_eq!(siste_tiltak_tittel(as1), Some("as1-nyest"));

    let as2 = finn(&arbeidssoekere, 2);
    assert_eq!(as2.aktor_id, aktor_id(2));
    assert_eq!(siste_tiltak_tittel(as2), Some("as2-nyest"));
}
