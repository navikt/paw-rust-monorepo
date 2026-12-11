use errors::app::AppError;
use errors::database::DatabaseError;
use kartlegging_api::api::build_router;
use kartlegging_api::config::{
    HTTP_TIMEOUT, read_app_config, read_auth_config, read_database_config, read_kafka_config,
    read_otel_tracing_config, read_paw_key_gen_client_config,
    read_paw_tilgangskontroll_v2_client_config, read_pdl_client_config, read_token_client_config,
};
use kartlegging_api::kafka::consumer::{create_kafka_consumer, kafka_consumer_task};
use kartlegging_api::kafka::hwm::hwm_pause_task::hwm_pause_timeout_task;
use kartlegging_api::logic::metrics::setup_metrics;
use kartlegging_api::logic::metrics::task::metrics_task;
use kartlegging_api::logic::process::message_process::KartleggingMessageProcessor;
use kartlegging_api::logic::service::arbeidssoeker_service::ArbeidssoekerService;
use nais_schema_registry::config::create_schema_registry_settings;
use paw_kafka::error::KafkaError;
use paw_key_gen_client::client::PawKeyGenClient;
use paw_oauth2_resource_server::oauth2::state::AuthState;
use paw_observability::health::simple_app_state;
use paw_observability::otel::setup_otel;
use paw_rust_base::axum::server::{
    async_task_handler, shutdown_handler, shutdown_signal_task, web_server_task,
};
use paw_rust_base::panic_logger::register_panic_logger;
use paw_sqlx::postgres::init_db;
use paw_tilgangskontroll_v2_client::client::PawTilgangskontrollV2Client;
use pdl_client::client::PDLClient;
use reqwest::Client;
use std::sync::Arc;
use texas_client::token_client::create_token_client;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    register_panic_logger();
    paw_rust_base::tls::install_crypto_provider();

    let app_config = Arc::new(read_app_config()?);
    let otel_tracing_config = read_otel_tracing_config()?;
    let database_config = read_database_config()?;
    let auth_config = read_auth_config()?;
    let kafka_config = Arc::new(read_kafka_config()?);
    let token_client_config = read_token_client_config()?;
    let key_gen_client_config = read_paw_key_gen_client_config()?;
    let pdl_client_config = read_pdl_client_config()?;
    let paw_tilgangskontroll_v2_client_config = read_paw_tilgangskontroll_v2_client_config()?;

    setup_otel(otel_tracing_config)?;
    setup_metrics();

    let http_client = Client::builder()
        .timeout(HTTP_TIMEOUT)
        .build()
        .map_err(|_| AppError::AppInitFailed("Kunne ikke opprette HTTP-klient".to_string()))?;

    let app_state = Arc::new(simple_app_state::AppState::new());
    let auth_state = AuthState::new(auth_config, http_client.clone())
        .await
        .map_err(|e| anyhow::anyhow!(e.to_string()))?;

    let pg_pool = init_db(&database_config).await?;

    tracing::info!("Migrerer endringer for databasen");
    sqlx::migrate!("./migrations")
        .set_ignore_missing(true)
        .run(&pg_pool)
        .await
        .map_err(DatabaseError::MigrateSchema)?;

    let token_client = Arc::new(create_token_client(
        token_client_config,
        http_client.clone(),
    ));
    let key_gen_client = Arc::new(PawKeyGenClient::from_config(
        key_gen_client_config,
        http_client.clone(),
        token_client.clone(),
    ));
    let pdl_client = Arc::new(PDLClient::from_config(
        pdl_client_config,
        http_client.clone(),
        token_client.clone(),
    ));
    let paw_tilgangskontroll_v2_client = Arc::new(PawTilgangskontrollV2Client::from_config(
        paw_tilgangskontroll_v2_client_config,
        http_client.clone(),
        token_client.clone(),
    ));

    let arbeidssoeker_service = ArbeidssoekerService::new(key_gen_client, pdl_client);

    let schema_registry_settings = create_schema_registry_settings()?;

    let consumer = Arc::new(
        create_kafka_consumer(
            app_state.clone(),
            pg_pool.clone(),
            app_config.clone(),
            kafka_config.clone(),
        )
        .map_err(|e| KafkaError::CreateConsumer(e.to_string()))?,
    );
    let message_processor = KartleggingMessageProcessor::new(
        app_config.clone(),
        schema_registry_settings,
        arbeidssoeker_service,
    )?;
    let consumer_task = kafka_consumer_task(
        app_config.clone(),
        kafka_config.clone(),
        pg_pool.clone(),
        consumer.clone(),
        message_processor,
    );
    let timeout_task = hwm_pause_timeout_task(
        app_config.clone(),
        kafka_config.clone(),
        pg_pool.clone(),
        consumer.clone(),
        app_state.clone(),
    );

    let router = build_router(
        app_state.clone(),
        pg_pool.clone(),
        auth_state,
        paw_tilgangskontroll_v2_client,
    );
    let server_task = web_server_task(router).await;

    let metrics_task = metrics_task(app_config.clone(), pg_pool.clone());

    let signal_task = shutdown_signal_task();

    app_state.set_has_started(true);

    tokio::select! {
        result = server_task => async_task_handler("Webserver", result),
        result = consumer_task => async_task_handler("KafkaConsumer", result),
        result = timeout_task => async_task_handler("HwmPauseTimeout", result),
        result = metrics_task => async_task_handler("Metrics", result),
        signal = signal_task => shutdown_handler(signal),
    }?;

    Ok(())
}
