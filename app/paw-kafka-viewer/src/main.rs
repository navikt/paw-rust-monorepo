mod auth;
mod html;
mod kafka_les;
mod web;

use std::{error::Error, sync::Arc};

use axum::Router;
use paw_kafka::{
    kafka_config::KafkaConfig,
    topics::{self, Topic},
};
use paw_observability::{health::simple_app_state::AppState, otel::setup_nais_otel};
use paw_rust_base::{
    await_signal::await_signal, config::read_toml_config, env::runtime_env,
    panic_logger::register_panic_logger, read_config_file,
};
use schema_registry_converter::async_impl::avro::AvroDecoder;
use serde::Deserialize;
use tokio::sync::Semaphore;
use tracing::info;

#[derive(Clone)]
pub(crate) struct ViewerState {
    pub kafka_config: KafkaConfig,
    pub gyldige_topics: Arc<Vec<String>>,
    pub avro: Arc<AvroDecoder<'static>>,
    pub semaphore: Arc<Semaphore>,
}

#[derive(Deserialize, Default)]
struct TopicsConfig {
    #[serde(default)]
    ekstra_topics: Vec<String>,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    register_panic_logger();
    paw_rust_base::tls::install_crypto_provider();
    setup_nais_otel().unwrap();

    let kafka_config: KafkaConfig = read_toml_config(read_config_file!("kafka_config.toml"))?;
    let topics_config: TopicsConfig = read_toml_config(read_config_file!("topics_config.toml"))?;
    let runtime = runtime_env();
    let mut gyldige_topics: Vec<String> = [
        Topic::Periode,
        Topic::Opplysninger,
        Topic::Profilering,
        Topic::PaaVegneAv,
        Topic::Bekreftelse,
        Topic::Hendelselogg,
        Topic::BekreftelseHendelseLogg,
        Topic::Egenvurdering,
    ]
    .iter()
    .map(|topic| topics::get_topic(&runtime, topic).to_owned())
    .collect();
    gyldige_topics.extend(topics_config.ekstra_topics);
    gyldige_topics.sort();
    gyldige_topics.dedup();

    let avro = AvroDecoder::new(kafka_les::create_schema_registry_settings(&runtime)?);
    let state = ViewerState {
        kafka_config,
        gyldige_topics: Arc::new(gyldige_topics),
        avro: Arc::new(avro),
        semaphore: Arc::new(Semaphore::new(4)),
    };
    let app_state = Arc::new(AppState::new());
    let router_uten_internal: Router = web::routes(state);
    let beskyttet =
        auth::beskytt(router_uten_internal, read_config_file!("auth_config.toml")).await?;
    let router = paw_observability::server::routes(app_state.clone()).merge(beskyttet);
    let http_server_task = tokio::spawn(async move {
        let listener = tokio::net::TcpListener::bind("0.0.0.0:8080").await?;
        axum::serve(listener, router).await
    });
    let signal = await_signal();
    app_state.set_has_started(true);
    info!("Kafka-viewer startet");
    tokio::select! {
        result = http_server_task => match result {
            Ok(Ok(())) => info!("HTTP-serveren stoppet"),
            Ok(Err(e)) => return Err(Box::new(e) as Box<dyn Error>),
            Err(e) => return Err(Box::new(e) as Box<dyn Error>),
        },
        signal = signal => info!("Mottok signal: {}", signal?),
    }
    Ok(())
}
