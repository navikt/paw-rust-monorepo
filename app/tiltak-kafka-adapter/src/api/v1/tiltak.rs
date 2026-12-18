use crate::model::state::RouterState;
use axum::extract::State;
use axum::http::Uri;
use axum::routing::post;
use axum::{Json, Router};
use mulighetsrommet::tiltakshistorikk::{TiltakshistorikkV1Request, TiltakshistorikkV1Response};
use mulighetsrommet_client::client::MulighetsrommetClient;
use paw_error_handling::problem_details::ProblemDetails;
use paw_oauth2_resource_server::oauth2::middleware::oauth2_server_layer;
use paw_oauth2_resource_server::oauth2::state::AuthState;
use paw_observability::http_metrics::http_metrics_layer;
use paw_observability::http_tracing::otel_trace_layer;
use std::sync::Arc;

pub(crate) const API_TILTAK_PATH: &str = "/api/v1/tiltak";

pub(crate) fn routes(
    auth_state: Arc<AuthState>,
    mulighetsrommet_client: Arc<MulighetsrommetClient>,
) -> Router {
    Router::new()
        .route(API_TILTAK_PATH, post(finn_tiltak))
        .route_layer(oauth2_server_layer(auth_state))
        .route_layer(http_metrics_layer())
        .route_layer(otel_trace_layer())
        .with_state(RouterState::new(mulighetsrommet_client))
}

#[allow(clippy::result_large_err)]
#[tracing::instrument(skip_all)]
async fn finn_tiltak(
    State(state): State<RouterState>,
    uri: Uri,
    Json(request): Json<TiltakshistorikkV1Request>,
) -> Result<Json<TiltakshistorikkV1Response>, ProblemDetails> {
    let path = uri.path().to_owned();
    let response = state
        .mulighetsrommet_client
        .hent_historikk(&request.identer)
        .await
        .map_err(|e| {
            tracing::error!("Feil ved spørring: {}", e);
            ProblemDetails::internal_server_error(&path, Some("Request feilet".to_string()))
        })?;
    Ok(Json(response))
}
