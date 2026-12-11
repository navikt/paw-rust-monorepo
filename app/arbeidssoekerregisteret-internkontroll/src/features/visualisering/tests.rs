use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode, header},
};
use jsonwebtoken::{DecodingKey, EncodingKey, Header, encode};
use paw_oauth2_resource_server::oauth2::{
    oidc::JwksCache,
    state::{AuthState, IssuerState},
};
use tower::ServiceExt;

use super::{VisState, routes};
use crate::features::innsyn::{
    http::{InnsynState, Uttrekkstilgang},
    sporingslogg::Sporingslogg,
    topics::Topicnavn,
};
use paw_kafka::kafka_config::KafkaConfig;
use paw_rust_base::env::RuntimeEnv;
use schema_registry_converter::async_impl::{avro::AvroDecoder, schema_registry::SrSettings};
use types::{identitetsnummer::Identitetsnummer, nav_ident::NavIdent};

const NOKKEL: &str = "test-hemmelighet-som-bare-brukes-i-tester";
const UTSTEDER: &str = "https://issuer.invalid";
const KLIENT: &str = "internkontroll";

/// Alle ruter i visualiseringen. Ny rute skal legges til her, slik at testene
/// under sjekker at den er beskyttet.
const RUTER: &[&str] = &[
    "/stats",
    "/stats/",
    "/stats/?fane=funn",
    "/stats/funn?regel=5&versjon=2&melding=1",
    "/stats/fragment/fane?fane=trace",
    "/stats/fragment/toppfelt",
    "/stats/static/oppdater.js",
    "/stats/static/app.css",
];

fn state() -> VisState {
    VisState {
        pg_pool: sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgres://unused:unused@localhost/unused")
            .unwrap(),
        hwm_version: 1,
        kafka_viewer: None,
        innsyn: Some(innsyn_state()),
    }
}

/// Sporingslogg som feiler testen om den brukes: auth skal avvise før handleren.
struct SkalIkkeBrukes;

impl Sporingslogg for SkalIkkeBrukes {
    fn logg_blokkerende(&self, _: &str, _: &NavIdent, _: &Identitetsnummer) -> Result<(), String> {
        panic!("sporingsloggen skal ikke nås uten gyldig token")
    }
}

fn innsyn_state() -> InnsynState {
    InnsynState {
        uttrekkstilgang: Uttrekkstilgang::Dev,
        pg_pool: sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgres://unused:unused@localhost/unused")
            .unwrap(),
        topicnavn: Topicnavn::for_miljo(&RuntimeEnv::Local),
        avro: Arc::new(AvroDecoder::new(SrSettings::new(
            "http://unused.invalid".to_owned(),
        ))),
        kafka_config: KafkaConfig::new("unused", "PLAINTEXT"),
        sporingslogg: Arc::new(SkalIkkeBrukes),
    }
}

fn auth_state() -> Arc<AuthState> {
    Arc::new(AuthState {
        azure: Some(IssuerState {
            cache: tokio::sync::RwLock::new(JwksCache {
                keys: HashMap::from([(
                    "test-key".to_owned(),
                    DecodingKey::from_secret(NOKKEL.as_bytes()).unwrap(),
                )]),
                fetched_at: Instant::now(),
            }),
            well_known_url: "http://unused.invalid".to_owned(),
            expected_issuer: UTSTEDER.to_owned(),
            client_id: KLIENT.to_owned(),
            http_client: reqwest::Client::new(),
        }),
        tokenx: None,
        idporten: None,
        maskinporten: None,
    })
}

fn token(claims: serde_json::Value) -> String {
    let header = Header {
        kid: Some("test-key".to_owned()),
        ..Header::default()
    };
    let mut claims = claims;
    claims["iss"] = UTSTEDER.into();
    claims["aud"] = KLIENT.into();
    claims["exp"] = (SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
        + 3600)
        .into();
    encode(
        &header,
        &claims,
        &EncodingKey::from_secret(NOKKEL.as_bytes()).unwrap(),
    )
    .unwrap()
}

fn nav_ansatt_token() -> String {
    token(serde_json::json!({ "oid": "ansatt-oid", "NAVident": "Z999999" }))
}

fn system_token() -> String {
    token(serde_json::json!({ "oid": "system-oid", "roles": ["access_as_application"] }))
}

async fn get_med(app: &Router, sti: &str, token: Option<&str>) -> axum::response::Response {
    let mut req = Request::get(sti);
    if let Some(token) = token {
        req = req.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    app.clone()
        .oneshot(req.body(Body::empty()).unwrap())
        .await
        .unwrap()
}

#[tokio::test]
async fn alle_ruter_krever_token() {
    let app = routes(state(), Some(auth_state()));
    for sti in RUTER {
        for token in [None, Some("ugyldig")] {
            let response = get_med(&app, sti, token).await;
            assert_eq!(
                response.status(),
                StatusCode::UNAUTHORIZED,
                "{sti} {token:?}"
            );
            assert_eq!(response.headers()[header::X_FRAME_OPTIONS], "DENY", "{sti}");
        }
    }
}

#[tokio::test]
async fn systemtoken_avvises() {
    let app = routes(state(), Some(auth_state()));
    let token = system_token();
    for sti in RUTER {
        let response = get_med(&app, sti, Some(&token)).await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{sti}");
    }
}

#[tokio::test]
async fn nav_ansatt_slipper_inn() {
    let app = routes(state(), Some(auth_state()));
    let token = nav_ansatt_token();
    for sti in ["/stats/static/oppdater.js", "/stats/static/app.css"] {
        let response = get_med(&app, sti, Some(&token)).await;
        assert_eq!(response.status(), StatusCode::OK, "{sti}");
    }
}

#[tokio::test]
async fn sikkerhetsheadere_settes() {
    let app = routes(state(), None);
    let response = get_med(&app, "/stats/static/app.css", None).await;
    assert_eq!(response.status(), StatusCode::OK);
    let h = response.headers();
    assert_eq!(h[header::X_FRAME_OPTIONS], "DENY");
    assert_eq!(h[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    assert_eq!(h[header::CACHE_CONTROL], "no-store");
    let csp = h[header::CONTENT_SECURITY_POLICY].to_str().unwrap();
    assert!(csp.starts_with("default-src 'none'"));
    assert!(csp.contains("script-src 'self'"));
    assert!(!csp.contains("unsafe"));
}

#[tokio::test]
async fn ugyldige_valg_avvises_foer_databasen() {
    let app = routes(state(), None);
    for sti in [
        "/stats/?fane=ukjent",
        "/stats/?fane=funn&regel=999",
        "/stats/?fane=funn&regel=abc",
        "/stats/?fane=funn&alvorlighet=alvorlig",
        "/stats/fragment/fane?fane=ukjent",
        "/stats/fragment/fane?fane=funn&regel=999",
    ] {
        let response = get_med(&app, sti, None).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{sti}");
    }
}

async fn post_tema(app: &Router, body: &str, token: Option<&str>) -> axum::response::Response {
    let mut req = Request::post("/stats/tema")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    if let Some(token) = token {
        req = req.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    app.clone()
        .oneshot(req.body(Body::from(body.to_owned())).unwrap())
        .await
        .unwrap()
}

#[tokio::test]
async fn tema_krever_nav_ansatt() {
    let app = routes(state(), Some(auth_state()));
    assert_eq!(
        post_tema(&app, "tema=mork", None).await.status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        post_tema(&app, "tema=mork", Some(&system_token()))
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    let response = post_tema(&app, "tema=mork", Some(&nav_ansatt_token())).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
}

#[tokio::test]
async fn tema_settes_i_cookie_og_sender_tilbake() {
    let app = routes(state(), None);
    for tema in ["lys", "mork", "auto"] {
        let response = post_tema(&app, &format!("tema={tema}"), None).await;
        assert_eq!(response.status(), StatusCode::SEE_OTHER, "{tema}");
        assert_eq!(response.headers()[header::LOCATION], "/stats/");
        assert_eq!(
            response.headers()[header::SET_COOKIE],
            format!("tema={tema}; Path=/stats; Max-Age=31536000; SameSite=Lax; HttpOnly; Secure")
        );
    }
}

#[tokio::test]
async fn ugyldig_tema_avvises() {
    let app = routes(state(), None);
    for body in [
        "tema=ukjent",
        "tema=",
        "",
        "tema=lys%3B%20Domain%3Devil",
        "annet=lys",
    ] {
        let response = post_tema(&app, body, None).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{body:?}");
        assert!(response.headers().get(header::SET_COOKIE).is_none());
    }
}

const INNSYN_RUTER: &[&str] = &["/stats/innsyn/uttrekk"];

async fn post_innsyn(app: &Router, sti: &str, token: Option<&str>) -> axum::response::Response {
    let mut req =
        Request::post(sti).header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    if let Some(token) = token {
        req = req.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    app.clone()
        .oneshot(
            req.body(Body::from("identitetsnummer=12345678901&aarsak=PAW-1"))
                .unwrap(),
        )
        .await
        .unwrap()
}

#[tokio::test]
async fn innsyn_krever_nav_ansatt() {
    let app = routes(state(), Some(auth_state()));
    for sti in INNSYN_RUTER {
        for token in [None, Some("ugyldig")] {
            let response = post_innsyn(&app, sti, token).await;
            assert_eq!(
                response.status(),
                StatusCode::UNAUTHORIZED,
                "{sti} {token:?}"
            );
        }
        let response = post_innsyn(&app, sti, Some(&system_token())).await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{sti}");
    }
}

#[tokio::test]
async fn innsyn_uten_innlogget_ansatt_avvises_foer_sporingslogg() {
    // Uten auth-lag (som i tester) finnes ingen NAV-ident. Da skal svaret
    // være 403 uten at sporingsloggen eller databasen brukes.
    let app = routes(state(), None);
    for sti in INNSYN_RUTER {
        let response = post_innsyn(&app, sti, None).await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{sti}");
    }
}

const TEST_GRUPPE: &str = "8b853860-1dea-4259-9b82-b36489101b02";

#[derive(Default)]
struct StoppVedSporingslogg(AtomicUsize);

impl Sporingslogg for StoppVedSporingslogg {
    fn logg_blokkerende(&self, _: &str, _: &NavIdent, _: &Identitetsnummer) -> Result<(), String> {
        self.0.fetch_add(1, Ordering::Relaxed);
        Err("syntetisk feil før datauthenting".to_owned())
    }
}

#[tokio::test]
async fn innsyn_sjekker_gruppe_fra_validert_token_foer_sporingslogg() {
    let ansatt = |claims: serde_json::Value| {
        let mut claims = claims;
        claims["oid"] = "ansatt-oid".into();
        claims["NAVident"] = "Z999999".into();
        token(claims)
    };
    let riktig = ansatt(serde_json::json!({"groups": [TEST_GRUPPE]}));
    let feil = ansatt(serde_json::json!({"groups": [format!("{TEST_GRUPPE}-ekstra")]}));
    let uten = nav_ansatt_token();
    let overage = ansatt(serde_json::json!({"hasgroups": true}));
    let feil_type = ansatt(serde_json::json!({"groups": TEST_GRUPPE}));
    let prod = RuntimeEnv::ProdGcp;
    for (miljo, gruppe, token, skal_na_sporingslogg) in [
        (&prod, Some(TEST_GRUPPE), &riktig, true),
        (&prod, Some(TEST_GRUPPE), &feil, false),
        (&prod, Some(TEST_GRUPPE), &uten, false),
        (&prod, Some(TEST_GRUPPE), &overage, false),
        (&prod, Some(TEST_GRUPPE), &feil_type, false),
        (&prod, None, &riktig, false),
        (&prod, Some("ugyldig"), &riktig, false),
        (&RuntimeEnv::DevGcp, None, &uten, true),
        (
            &RuntimeEnv::UnknownEnv("ukjent".into()),
            None,
            &riktig,
            false,
        ),
    ] {
        let logg = Arc::new(StoppVedSporingslogg::default());
        let mut state = state();
        let innsyn = state.innsyn.as_mut().unwrap();
        innsyn.uttrekkstilgang = Uttrekkstilgang::for_miljo(miljo, gruppe);
        innsyn.sporingslogg = logg.clone();
        let pool = innsyn.pg_pool.clone();
        let app = routes(state, Some(auth_state()));
        let response = post_innsyn(&app, INNSYN_RUTER[0], Some(token)).await;
        let forventet = if skal_na_sporingslogg {
            StatusCode::SERVICE_UNAVAILABLE
        } else {
            StatusCode::FORBIDDEN
        };
        assert_eq!(response.status(), forventet, "{miljo}");
        assert_eq!(
            logg.0.load(Ordering::Relaxed),
            usize::from(skal_na_sporingslogg)
        );
        assert_eq!(pool.size(), 0);
    }
}

#[cfg(not(feature = "local"))]
#[test]
fn manglende_naismiljo_gir_ikke_lokalt_unntak() {
    assert!(matches!(
        Uttrekkstilgang::for_miljo(&RuntimeEnv::Local, Some(TEST_GRUPPE)),
        Uttrekkstilgang::Stengt
    ));
}
