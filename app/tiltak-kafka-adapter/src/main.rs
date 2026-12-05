use errors::database::DatabaseError;
use mulighetsrommet_client::client::MulighetsrommetClient;
use nais_schema_registry::config::create_schema_registry_settings;
use paw_kafka::error::KafkaError;
use paw_kafka::hwm::kafka_connection::create_kafka_consumer;
use paw_key_gen_client::client::PawKeyGenClient;
use paw_oauth2_resource_server::oauth2::state::AuthState;
use paw_observability::health::simple_app_state::AppState;
use paw_observability::otel::setup_otel;
use paw_rust_base::axum::server::{
    async_task_handler, shutdown_handler, shutdown_signal_task, web_server_task,
};
use paw_rust_base::panic_logger::register_panic_logger;
use paw_sqlx::postgres::init_db;
use reqwest::Client;
use std::sync::Arc;
use texas_client::token_client::create_token_client;
use tiltak_kafka_adapter::api::build_router;
use tiltak_kafka_adapter::config::{
    HTTP_TIMEOUT, read_app_config, read_auth_config, read_database_config, read_kafka_config,
    read_mulighetsrommet_client_config, read_otel_tracing_config, read_paw_key_gen_client_config,
    read_signing_config, read_token_client_config,
};
use tiltak_kafka_adapter::kafka::factory::create_record_signer;
use tiltak_kafka_adapter::kafka::producer::KafkaHendelseProducer;
use tiltak_kafka_adapter::kafka::task::kafka_consumer_task;
use tiltak_kafka_adapter::logic::batch::task::tiltak_synk_task;
use tiltak_kafka_adapter::logic::batch::tiltak_synk::TiltakSynkJobb;
use tiltak_kafka_adapter::logic::metrics::task::metrics_task;
use tiltak_kafka_adapter::logic::process::root::RootProcessor;
use tiltak_kafka_adapter::logic::service::tiltak_synk::TiltakSynkService;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    register_panic_logger();
    paw_rust_base::tls::install_crypto_provider();

    let app_config = Arc::new(read_app_config()?);
    let auth_config = read_auth_config()?;
    let otel_tracing_config = read_otel_tracing_config()?;
    let database_config = read_database_config()?;
    let kafka_config = read_kafka_config()?;
    let schema_registry_settings = create_schema_registry_settings()?;
    let token_client_config = read_token_client_config()?;
    let key_gen_client_config = read_paw_key_gen_client_config()?;
    let mulighetsrommet_client_config = read_mulighetsrommet_client_config()?;
    let signing_config = read_signing_config()?;

    let http_client = Client::builder().timeout(HTTP_TIMEOUT).build()?;

    let app_state = Arc::new(AppState::new());
    let auth_state = AuthState::new(auth_config, http_client.clone())
        .await
        .map_err(|e| anyhow::anyhow!(e.to_string()))?;

    setup_otel(otel_tracing_config)?;

    let record_signer = create_record_signer(&signing_config)?;

    let pg_pool = init_db(&database_config).await?;

    tracing::info!("Migrerer endringer for databasen");
    sqlx::migrate!("./migrations")
        .run(&pg_pool)
        .await
        .map_err(DatabaseError::MigrateSchema)?;

    let tiltak_synk_service = TiltakSynkService::new(pg_pool.clone(), app_config.clone());
    let producer = KafkaHendelseProducer::new(
        &kafka_config,
        app_config.kafka.paw_arbeidsmarkedstiltak_topic.to_string(),
        app_config.synk.publiser_timeout,
        record_signer,
    )?;
    let consumer = Arc::new(
        create_kafka_consumer(
            app_state.clone(),
            pg_pool.clone(),
            &kafka_config,
            app_config.clone().kafka.consumer_topics().as_slice(),
        )
        .map_err(|e| KafkaError::CreateConsumer(e.to_string()))?,
    );

    let token_client = Arc::new(create_token_client(
        token_client_config,
        http_client.clone(),
    ));
    let key_gen_client = Arc::new(PawKeyGenClient::from_config(
        key_gen_client_config,
        http_client.clone(),
        token_client.clone(),
    ));
    let processor = RootProcessor::new(
        app_config.clone(),
        schema_registry_settings,
        key_gen_client.clone(),
        producer.clone(),
    )?;
    let consumer_task = kafka_consumer_task(
        *kafka_config.clone().hwm_version,
        pg_pool.clone(),
        consumer.clone(),
        processor,
    );

    let mulighetsrommet_client = MulighetsrommetClient::from_config(
        mulighetsrommet_client_config,
        http_client.clone(),
        token_client.clone(),
    );
    let tiltak_synk_jobb = TiltakSynkJobb::new(
        app_config.clone(),
        pg_pool.clone(),
        tiltak_synk_service,
        key_gen_client,
        mulighetsrommet_client.clone(),
        producer,
    );
    let synk_task = tiltak_synk_task(app_config.clone(), tiltak_synk_jobb);

    let metrics_task = metrics_task(app_config.clone(), pg_pool.clone());

    let router = build_router(
        app_state.clone(),
        auth_state,
        mulighetsrommet_client.clone(),
    );
    let server_task = web_server_task(router).await;

    let signal_task = shutdown_signal_task();

    app_state.set_has_started(true);

    tokio::select! {
        result = server_task => async_task_handler("Webserver", result),
        result = consumer_task => async_task_handler("KafkaConsumer", result),
        result = metrics_task => async_task_handler("Metrics", result),
        result = synk_task => async_task_handler("TiltakSynk", result),
        signal = signal_task => shutdown_handler(signal),
    }?;

    pg_pool.close().await;

    Ok(())
}
