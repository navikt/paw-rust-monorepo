//! Enkel visualisering for teamet. Serveres av appen selv under `/stats`,
//! som er stien i ingressen. `/internal` nås derfor ikke utenfra.
//!
//! Rutene her skal bare vise aggregater og topic/partisjon/offset, aldri
//! personopplysninger som `periode_id` eller `arbeidssoeker_id`. Derfor logges
//! bare visning av hele siden, ikke fragmentene. Sensitive data skal ligge bak
//! egne endepunkter med detaljert logging av hvem som så hva. Funndetaljene er
//! et slikt endepunkt: hver visning logges med NAV-ident og funn, og
//! fødselsnummer byttes ut med bokstaver før visning.

pub mod auth;
mod detaljer;
mod faner;
pub(crate) mod html;
pub mod kafka_viewer;
mod pseudonym;
mod sikkerhet;
mod sporringer;

use std::sync::Arc;

use axum::{
    Extension, Form, Router,
    extract::{Query, State},
    http::{HeaderMap, StatusCode, header},
    middleware,
    response::IntoResponse,
    routing::{get, post},
};
use maud::Markup;
use oauth2::principal::Principal;
use paw_oauth2_resource_server::oauth2::{middleware::oauth2_server_layer, state::AuthState};
use sqlx::{PgConnection, PgPool};

use crate::features::innlesing::metadata::record_metadata_id::RecordMetadataId;
use crate::features::innsyn::{self, http::InnsynState};
use crate::features::regler::{
    nivaa::Nivaa, regel::alle_regler, regel_katalog::RegelId, regelversjon::Regelversjon,
};
use detaljer::FunnNokkel;
use html::{Fane, Tema, TemaSkjema, Valg};
use kafka_viewer::KafkaViewerLenker;

const OPPDATER_JS: &str = include_str!("static/oppdater.js");
const APP_CSS: &str = include_str!("static/app.css");

#[derive(Clone)]
pub struct VisState {
    pub pg_pool: PgPool,
    pub hwm_version: i16,
    /// Lenker trace-ID-er til Kafka-viewer. `None` viser dem som tekst.
    pub kafka_viewer: Option<KafkaViewerLenker>,
    /// Innsynsuttrekk. `None` gir fanen uten rutene for nedlasting.
    pub innsyn: Option<InnsynState>,
}

pub fn routes(state: VisState, auth_state: Option<Arc<AuthState>>) -> Router {
    let mut router = Router::new()
        .route("/stats", get(side))
        .route("/stats/", get(side))
        .route("/stats/funn", get(funn_detaljer))
        .route("/stats/fragment/fane", get(fane_fragment))
        .route("/stats/fragment/toppfelt", get(toppfelt_fragment))
        .route("/stats/tema", post(lagre_tema))
        .route("/stats/static/oppdater.js", get(js))
        .route("/stats/static/app.css", get(css));
    if let Some(innsyn) = state.innsyn.clone() {
        // Før auth-lagene, så nedlasting krever innlogging som resten.
        router = router.merge(innsyn::http::routes(innsyn));
    }
    if let Some(auth_state) = auth_state {
        // Sist lagt til kjører først: OAuth2 validerer tokenet, deretter
        // sjekkes det at det er en Nav-ansatt.
        router = router
            .route_layer(middleware::from_fn(auth::krev_nav_ansatt))
            .route_layer(oauth2_server_layer(auth_state));
    }
    sikkerhet::sikkerhetslag(router).with_state(state)
}

fn valider(valg: &Valg) -> Result<(), StatusCode> {
    match valg.regel {
        Some(r) if RegelId::fra_i16(r).is_none() => Err(StatusCode::BAD_REQUEST),
        _ => Ok(()),
    }
}

/// Hele siden. Hver visning logges med NAV-ident. Automatisk oppdatering går
/// til fragmentrutene og logges ikke.
async fn side(
    State(state): State<VisState>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    Query(valg): Query<Valg>,
) -> Result<Markup, StatusCode> {
    valider(&valg)?;
    if let Some(Extension(Principal::NavAnsatt(ansatt))) = &principal {
        tracing::info!(
            nav_ident = ansatt.ident.as_ref(),
            fane = valg.fane.as_str(),
            "Visualisering vist"
        );
    }
    let mut tx = sporringer::lesetransaksjon(&state.pg_pool)
        .await
        .map_err(intern_feil)?;
    let toppfelt_data = sporringer::hent_toppfelt(&mut tx)
        .await
        .map_err(intern_feil)?;
    let toppfelt = faner::toppfelt(&toppfelt_data, time::OffsetDateTime::now_utc());
    let innhold = fane_innhold(
        &mut tx,
        state.hwm_version,
        &valg,
        toppfelt_data.stream_ms,
        state.kafka_viewer.as_ref(),
        principal
            .as_ref()
            .and_then(|Extension(principal)| match principal {
                Principal::NavAnsatt(ansatt) => Some(ansatt.ident.as_ref()),
                _ => None,
            }),
    )
    .await?;
    let tema = Tema::fra_cookie_header(headers.get(header::COOKIE).and_then(|v| v.to_str().ok()));
    let infoboks = html::infoboks_for_principal(
        principal.as_ref().map(|Extension(principal)| principal),
        state.innsyn.as_ref().map(|innsyn| innsyn.uttrekkstilgang),
    );
    Ok(html::side(
        &valg,
        tema,
        &toppfelt_data,
        toppfelt,
        innhold,
        infoboks.as_ref(),
    ))
}

/// Lagrer temavalget i en cookie og sender tilbake til siden. Målet er fast,
/// så ruten kan ikke brukes til å sende brukeren videre til andre steder.
/// Ugyldig skjema gir 400.
async fn lagre_tema(
    skjema: Result<Form<TemaSkjema>, axum::extract::rejection::FormRejection>,
) -> Result<impl IntoResponse, StatusCode> {
    let Form(TemaSkjema { tema }) = skjema.map_err(|_| StatusCode::BAD_REQUEST)?;
    let cookie = format!(
        "tema={}; Path=/stats; Max-Age=31536000; SameSite=Lax; HttpOnly; Secure",
        tema.as_str()
    );
    Ok((
        StatusCode::SEE_OTHER,
        [
            (header::LOCATION, "/stats/".to_string()),
            (header::SET_COOKIE, cookie),
        ],
    ))
}

/// Ett funn med meldingene regelen brukte. Logges med NAV-ident og hvilket
/// funn som ble åpnet. Meldingene hentes bare via `funn.meldinger`, så siden
/// kan ikke brukes til å slå opp andre meldinger. Ukjent funn gir 404.
async fn funn_detaljer(
    State(state): State<VisState>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    nokkel: Result<Query<FunnNokkel>, axum::extract::rejection::QueryRejection>,
) -> Result<Markup, StatusCode> {
    let Query(nokkel) = nokkel.map_err(|_| StatusCode::BAD_REQUEST)?;
    let regel = RegelId::fra_i16(nokkel.regel).ok_or(StatusCode::BAD_REQUEST)?;
    let versjon = Regelversjon::new(nokkel.versjon);
    let mut tx = sporringer::lesetransaksjon(&state.pg_pool)
        .await
        .map_err(intern_feil)?;
    let funn = sporringer::hent_funn_detaljer(&mut tx, regel, versjon, nokkel.melding)
        .await
        .map_err(intern_feil)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let meldinger = sporringer::hent_detaljmeldinger(&mut tx, &funn.meldinger)
        .await
        .map_err(intern_feil)?;
    let kontekst = hent_kontekst(&mut tx, regel, nokkel.melding).await?;
    if let Some(Extension(Principal::NavAnsatt(ansatt))) = &principal {
        tracing::info!(
            nav_ident = ansatt.ident.as_ref(),
            regel = nokkel.regel,
            regelversjon = nokkel.versjon,
            melding = %nokkel.melding,
            nivaa = kontekst.as_ref().map_or("ingen", |k| match k.nivaa {
                sporringer::KontekstNivaa::Trace => "trace",
                sporringer::KontekstNivaa::Periode => "periode",
            }),
            antall_vist = meldinger.len() + kontekst.as_ref().map_or(0, |k| k.antall_vist()),
            "Funndetaljer vist"
        );
    }
    let tema = Tema::fra_cookie_header(headers.get(header::COOKIE).and_then(|v| v.to_str().ok()));
    let infoboks = html::infoboks_for_principal(
        principal.as_ref().map(|Extension(principal)| principal),
        state.innsyn.as_ref().map(|innsyn| innsyn.uttrekkstilgang),
    );
    Ok(html::enkel_side(
        "Funndetaljer",
        tema,
        detaljer::funn_detaljer(
            regel,
            versjon,
            &funn,
            meldinger,
            kontekst,
            state.kafka_viewer.as_ref(),
        ),
        infoboks.as_ref(),
    ))
}

/// Meldinger rundt meldingen funnet gjelder, for regler på trace- eller
/// periodenivå. Nivå og meldingstyper kommer fra regelen. `sentrum` er
/// nøkkelen til et funn som finnes, så subjektet kommer fra databasen.
async fn hent_kontekst(
    tx: &mut PgConnection,
    regel: RegelId,
    sentrum: RecordMetadataId,
) -> Result<Option<detaljer::KontekstVisning>, StatusCode> {
    let Some(regel) = alle_regler().into_iter().find(|r| r.id() == regel) else {
        return Ok(None);
    };
    let (nivaa, vindu) = match regel.nivaa() {
        Nivaa::Trace => (sporringer::KontekstNivaa::Trace, KONTEKST_VINDU_TRACE),
        Nivaa::Periode => (sporringer::KontekstNivaa::Periode, KONTEKST_VINDU_PERIODE),
        Nivaa::Melding | Nivaa::Arbeidssoeker => return Ok(None),
    };
    let Some(sentrum) = sporringer::hent_detaljmeldinger(&mut *tx, &[sentrum])
        .await
        .map_err(intern_feil)?
        .pop()
    else {
        return Ok(None);
    };
    let kontekst = sporringer::hent_kontekst(tx, nivaa, sentrum.id, regel.kontekst_typer(), vindu)
        .await
        .map_err(intern_feil)?;
    Ok(Some(detaljer::KontekstVisning {
        nivaa,
        sentrum,
        kontekst,
    }))
}

/// Antall meldinger på hver side av meldingen funnet gjelder. En trace er én
/// operasjon, så den trenger et mindre utsnitt enn en periode.
const KONTEKST_VINDU_PERIODE: i64 = 100;
const KONTEKST_VINDU_TRACE: i64 = 25;

async fn fane_fragment(
    State(state): State<VisState>,
    principal: Option<Extension<Principal>>,
    Query(valg): Query<Valg>,
) -> Result<Markup, StatusCode> {
    valider(&valg)?;
    let mut tx = sporringer::lesetransaksjon(&state.pg_pool)
        .await
        .map_err(intern_feil)?;
    let stream_ms = if valg.fane == Fane::Oversikt {
        sporringer::hent_toppfelt(&mut tx)
            .await
            .map_err(intern_feil)?
            .stream_ms
    } else {
        None
    };
    fane_innhold(
        &mut tx,
        state.hwm_version,
        &valg,
        stream_ms,
        state.kafka_viewer.as_ref(),
        principal
            .as_ref()
            .and_then(|Extension(principal)| match principal {
                Principal::NavAnsatt(ansatt) => Some(ansatt.ident.as_ref()),
                _ => None,
            }),
    )
    .await
}

async fn toppfelt_fragment(State(state): State<VisState>) -> Result<Markup, StatusCode> {
    let mut tx = sporringer::lesetransaksjon(&state.pg_pool)
        .await
        .map_err(intern_feil)?;
    let toppfelt = sporringer::hent_toppfelt(&mut tx)
        .await
        .map_err(intern_feil)?;
    Ok(faner::toppfelt(&toppfelt, time::OffsetDateTime::now_utc()))
}

async fn fane_innhold(
    tx: &mut PgConnection,
    hwm_version: i16,
    valg: &Valg,
    stream_ms: Option<i64>,
    kafka_viewer: Option<&KafkaViewerLenker>,
    nav_ident: Option<&str>,
) -> Result<Markup, StatusCode> {
    let html = match valg.fane {
        Fane::Oversikt => {
            let regler = sporringer::hent_regel_status(&mut *tx, hwm_version)
                .await
                .map_err(intern_feil)?;
            let topics = sporringer::hent_topic_status(&mut *tx)
                .await
                .map_err(intern_feil)?;
            faner::oversikt(&regler, &topics, stream_ms)
        }
        Fane::Funn => {
            let antall = sporringer::hent_funn_antall(&mut *tx)
                .await
                .map_err(intern_feil)?;
            let regel = valg.regel.and_then(RegelId::fra_i16);
            let rader = sporringer::hent_funn(&mut *tx, regel, valg.alvorlighet)
                .await
                .map_err(intern_feil)?;
            faner::funn(valg, &antall, &rader, kafka_viewer)
        }
        Fane::Signatur => {
            let antall = sporringer::hent_signatur_antall(&mut *tx)
                .await
                .map_err(intern_feil)?;
            let feil = sporringer::hent_siste_signaturfeil(&mut *tx)
                .await
                .map_err(intern_feil)?;
            faner::signatur(&antall, &feil, kafka_viewer)
        }
        Fane::Innsyn => innsyn::side::fane(nav_ident),
        Fane::Trace => {
            let rader = sporringer::hent_mangler_trace_id(&mut *tx)
                .await
                .map_err(intern_feil)?;
            faner::trace(&rader)
        }
    };
    Ok(html)
}

fn intern_feil(e: sqlx::Error) -> StatusCode {
    tracing::error!("Henting av data til visualisering feilet: {e}");
    StatusCode::INTERNAL_SERVER_ERROR
}

async fn js() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "text/javascript")], OPPDATER_JS)
}

async fn css() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "text/css")], APP_CSS)
}

#[cfg(test)]
mod tests;
