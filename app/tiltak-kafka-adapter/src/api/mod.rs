mod v1;
use axum::Router;
use mulighetsrommet_client::client::MulighetsrommetClient;
use paw_oauth2_resource_server::oauth2::state::AuthState;
use paw_observability::health::simple_app_state::AppState;
use std::sync::Arc;

pub fn build_router(
    app_state: Arc<AppState>,
    auth_state: Arc<AuthState>,
    mulighetsrommet_client: Arc<MulighetsrommetClient>,
) -> Router {
    let health_routes = paw_observability::server::routes(app_state);
    let tiltak_routes = v1::tiltak::routes(auth_state, mulighetsrommet_client);
    health_routes.merge(tiltak_routes)
}
