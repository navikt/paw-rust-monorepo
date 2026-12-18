use anyhow::Result;
use paw_kafka::hwm::rebalance::hwm_rebalance_handler::HwmRebalanceHandler;
use paw_kafka::kafka_config::KafkaConfig;
use paw_observability::health::simple_app_state::AppState;
use rdkafka::consumer::{Consumer, StreamConsumer};
use sqlx::PgPool;
use std::sync::Arc;

#[allow(unused)]
pub fn create_consumer(
    app_state: Arc<AppState>,
    pg_pool: PgPool,
    kafka_config: KafkaConfig,
    topics: &[&str],
) -> Result<StreamConsumer<HwmRebalanceHandler>> {
    let hwm_version = *kafka_config.hwm_version;
    let config = kafka_config.rdkafka_client_config()?;
    let context = HwmRebalanceHandler {
        pg_pool,
        app_state,
        version: hwm_version,
        sender: None,
    };
    let consumer: StreamConsumer<HwmRebalanceHandler> = config.create_with_context(context)?;
    consumer.subscribe(topics)?;
    Ok(consumer)
}
