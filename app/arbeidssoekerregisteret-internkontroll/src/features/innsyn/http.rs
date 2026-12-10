//! Ruten for nedlasting. Rekkefølgen i [`last_ned`] er viktig:
//! 0. skjemaet kommer fra vår egen side, 1. hvem spør (NAV-ident),
//! 2. gyldig identitetsnummer og årsak, 3. sporingslogg (stopp ved feil),
//! 4. uttrekk, 5. zip-fil.

use std::sync::Arc;

use axum::{
    Extension, Form, Router,
    extract::{State, rejection::FormRejection},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::post,
};
use oauth2::principal::Principal;
use paw_kafka::kafka_config::KafkaConfig;
use schema_registry_converter::async_impl::avro::AvroDecoder;
use serde::Deserialize;
use sqlx::PgPool;
use time::{OffsetDateTime, macros::format_description};
use types::{identitetsnummer::Identitetsnummer, nav_ident::NavIdent};

use super::{
    aarsak::Aarsak,
    json::JsonFeil,
    profilering_kontroll::ProfileringKontrollFeil,
    side,
    sporingslogg::{self, Sporingslogg},
    topics::Topicnavn,
    uttrekk::{self, Uttrekk, UttrekkFeil},
    zip,
};
use crate::features::visualisering::html::{Tema, enkel_side};

#[derive(Clone)]
pub struct InnsynState {
    pub pg_pool: PgPool,
    pub topicnavn: Topicnavn,
    pub avro: Arc<AvroDecoder>,
    pub kafka_config: KafkaConfig,
    pub sporingslogg: Arc<dyn Sporingslogg>,
}

/// Ruten må legges inn før auth-lagene i visualiseringen, så den krever innlogging.
pub fn routes<S: Clone + Send + Sync + 'static>(state: InnsynState) -> Router<S> {
    Router::new()
        .route(side::STI_UTTREKK, post(last_ned))
        .with_state(state)
}

#[derive(Deserialize)]
pub struct Skjema {
    identitetsnummer: String,
    aarsak: String,
}

async fn last_ned(
    State(state): State<InnsynState>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    skjema: Result<Form<Skjema>, FormRejection>,
) -> Response {
    let tema = Tema::fra_cookie_header(headers.get(header::COOKIE).and_then(|v| v.to_str().ok()));
    let feilside = |status: StatusCode, tekst: &str| {
        (status, enkel_side("Innsyn", tema, side::feil(tekst))).into_response()
    };

    // 0. Bare skjema fra vår egen side. Nettlesere sender `Sec-Fetch-Site`;
    // mangler den, slippes forespørselen gjennom.
    if headers
        .get("sec-fetch-site")
        .is_some_and(|verdi| verdi != "same-origin")
    {
        return StatusCode::FORBIDDEN.into_response();
    }

    // 1. Hvem spør
    let Some(aktor) = aktor(principal.as_ref().map(|Extension(p)| p)) else {
        return StatusCode::FORBIDDEN.into_response();
    };
    let nav_ident = aktor.as_ref().to_string();

    // 2. Gyldig identitetsnummer og årsak. Mellomrom fra innliming fjernes
    // fra identitetsnummeret.
    let Ok(Form(skjema)) = skjema else {
        return feilside(
            StatusCode::BAD_REQUEST,
            "Fyll ut både identitetsnummer og årsak.",
        );
    };
    let Some(identitetsnummer) = Identitetsnummer::new(
        skjema
            .identitetsnummer
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect(),
    ) else {
        return feilside(
            StatusCode::BAD_REQUEST,
            "Identitetsnummeret må være 11 siffer.",
        );
    };
    let aarsak = match Aarsak::new(&skjema.aarsak) {
        Ok(aarsak) => aarsak,
        Err(feil) => return feilside(StatusCode::BAD_REQUEST, &feil.to_string()),
    };

    // 3. Sporingslogg før noe hentes
    if let Err(feil) = sporingslogg::logg(
        state.sporingslogg.clone(),
        aarsak.sporingsmelding(),
        aktor,
        identitetsnummer.clone(),
    )
    .await
    {
        tracing::error!(%feil, "Innsynsuttrekk stoppet");
        return feilside(
            StatusCode::SERVICE_UNAVAILABLE,
            "Sporingsloggen svarte ikke, så uttrekket er stoppet. Ingen data er hentet. Prøv igjen senere.",
        );
    }

    // 4. Uttrekk
    let uttrekk = match hent(&state, &identitetsnummer).await {
        Ok(Some(uttrekk)) => uttrekk,
        Ok(None) => {
            tracing::info!(nav_ident, "Innsyn: fant ingen arbeidssøker-ID");
            return feilside(
                StatusCode::NOT_FOUND,
                "Fant ingen arbeidssøker-ID for identitetsnummeret i hendelsesloggen.",
            );
        }
        Err(feil) => {
            let uleselig_id = match &feil {
                UttrekkFeil::UlesbarMelding(id)
                | UttrekkFeil::Json(JsonFeil::Ulesbar(id))
                | UttrekkFeil::ProfileringKontroll(ProfileringKontrollFeil::Ulesbar(id)) => {
                    Some(id)
                }
                _ => None,
            };
            if let Some(id) = uleselig_id {
                tracing::error!(
                    record_metadata_id = %id,
                    "Innsynsuttrekk stoppet fordi en melding ikke kunne leses"
                );
                let tekst = format!(
                    "Uttrekket ble ikke laget fordi en melding ikke kunne leses. Oppgi record_metadata_id {id} ved feilsøking."
                );
                return feilside(StatusCode::INTERNAL_SERVER_ERROR, &tekst);
            }
            tracing::error!(nav_ident, %feil, "Innsynsuttrekk feilet");
            return feilside(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Uttrekket feilet. Ingen fil er laget. Se loggen for detaljer.",
            );
        }
    };

    // 5. Zip-fil
    let innhold = match zip::pakk(&uttrekk.filer()) {
        Ok(innhold) => innhold,
        Err(feil) => {
            tracing::error!(nav_ident, %feil, "Kunne ikke lage zip-fil for innsyn");
            return feilside(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Kunne ikke lage zip-filen.",
            );
        }
    };
    tracing::info!(
        nav_ident,
        antall_meldinger = uttrekk.antall_meldinger,
        "Innsynsuttrekk levert"
    );
    (
        [
            (header::CONTENT_TYPE, "application/zip".to_string()),
            (header::CONTENT_DISPOSITION, filnavn_header()),
        ],
        innhold,
    )
        .into_response()
}

async fn hent(
    state: &InnsynState,
    identitetsnummer: &Identitetsnummer,
) -> Result<Option<Uttrekk>, UttrekkFeil> {
    let mut tx = uttrekk::lesetransaksjon(&state.pg_pool).await?;
    uttrekk::lag_uttrekk(
        &mut tx,
        &state.topicnavn,
        &state.avro,
        &state.kafka_config,
        identitetsnummer,
    )
    .await
}

/// NAV-identen til den som tar ut. Bygg med `local` har ingen innlogging, og
/// bruker en fast test-ident når principal mangler. Den grenen finnes ikke i
/// andre bygg.
fn aktor(principal: Option<&Principal>) -> Option<NavIdent> {
    match principal {
        Some(Principal::NavAnsatt(ansatt)) => Some(ansatt.ident.clone()),
        #[cfg(feature = "local")]
        None => Some(NavIdent::new("Z999999".to_string())),
        _ => None,
    }
}

/// Filnavnet har ikke identitetsnummeret, fordi det blir liggende i
/// nedlastingslisten i nettleseren.
fn filnavn_header() -> String {
    let tidspunkt = OffsetDateTime::now_utc()
        .format(format_description!(
            "[year][month][day]T[hour][minute][second]Z"
        ))
        .unwrap_or_default();
    format!("attachment; filename=\"innsyn-{tidspunkt}.zip\"")
}
