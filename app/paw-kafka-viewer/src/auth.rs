use std::error::Error;
use std::time::Duration;

use axum::{
    Router,
    extract::Request,
    http::{HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use oauth2::principal::Principal;
use paw_oauth2_resource_server::oauth2::{
    config::AuthConfig, middleware::oauth2_server_layer, state::AuthState,
};
use paw_rust_base::config::read_toml_config;
use tower_http::set_header::SetResponseHeaderLayer;

/// Alle ruter krever gyldig Entra-token for en Nav-ansatt. Gruppen sjekkes av
/// Entra (`allowAllUsers: false`). Bare bygg med featuren `local` slipper auth.
pub async fn beskytt(router: Router, auth_config_toml: &str) -> Result<Router, Box<dyn Error>> {
    let router = if cfg!(feature = "local") {
        tracing::warn!("Bygget med feature local: kjører uten auth");
        router
    } else {
        let config: AuthConfig = read_toml_config(auth_config_toml)?;
        let http_client = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()?;
        let auth_state = AuthState::new(config, http_client)
            .await
            .map_err(|e| e.to_string())?;
        router
            .route_layer(middleware::from_fn(krev_nav_ansatt))
            .route_layer(oauth2_server_layer(auth_state))
    };
    Ok(sikkerhetslag(router))
}

async fn krev_nav_ansatt(request: Request, next: Next) -> Response {
    match request.extensions().get::<Principal>() {
        Some(Principal::NavAnsatt(_)) => next.run(request).await,
        _ => StatusCode::FORBIDDEN.into_response(),
    }
}

fn sikkerhetslag(router: Router) -> Router {
    router
        .layer(SetResponseHeaderLayer::overriding(
            header::X_FRAME_OPTIONS,
            HeaderValue::from_static("DENY"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(
                "default-src 'none'; script-src 'self'; style-src 'self'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'",
            ),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-store"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::REFERRER_POLICY,
            HeaderValue::from_static("no-referrer"),
        ))
}
