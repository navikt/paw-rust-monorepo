use paw_kafka::kafka_config::KafkaConfig;
use rdkafka::ClientConfig;
use rdkafka::producer::FutureProducer;
use std::time::Duration;

pub fn create_kafka_producer(
    kafka_config: &KafkaConfig,
    publiser_timeout: Duration,
) -> anyhow::Result<FutureProducer> {
    let client_config = kafka_config.rdkafka_client_config()?;
    let producer_config = producer_config(client_config, publiser_timeout);
    Ok(producer_config.create()?)
}

const CONSUMER_CONFIG_KEYS: [&str; 13] = [
    "group.id",
    "session.timeout.ms",
    "auto.offset.reset",
    "enable.auto.commit",
    "fetch.max.bytes",
    "max.partition.fetch.bytes",
    "queued.min.messages",
    "queued.max.messages.kbytes",
    "fetch.min.bytes",
    "fetch.wait.max.ms",
    "fetch.queue.backoff.ms",
    "receive.message.max.bytes",
    "statistics.interval.ms",
];

fn producer_config(mut config: ClientConfig, publiser_timeout: Duration) -> ClientConfig {
    for key in CONSUMER_CONFIG_KEYS {
        config.remove(key);
    }
    config
        .set("acks", "all")
        .set("enable.idempotence", "true")
        .set(
            "message.timeout.ms",
            publiser_timeout.as_millis().to_string(),
        )
        .set("queue.buffering.max.kbytes", "1024")
        .set("queue.buffering.max.messages", "1000")
        .set("linger.ms", "0")
        .set("compression.type", "lz4");
    config
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn producer_config_fjerner_konsumentinnstillinger_og_setter_levering() {
        let mut client_config = ClientConfig::new();
        client_config
            .set("bootstrap.servers", "localhost:9092")
            .set("group.id", "gruppe")
            .set("enable.auto.commit", "false");

        let config = producer_config(client_config, Duration::from_secs(10));

        assert_eq!(config.get("group.id"), None);
        assert_eq!(config.get("enable.auto.commit"), None);
        assert_eq!(config.get("bootstrap.servers"), Some("localhost:9092"));
        assert_eq!(config.get("acks"), Some("all"));
        assert_eq!(config.get("enable.idempotence"), Some("true"));
        assert_eq!(config.get("message.timeout.ms"), Some("10000"));
        assert_eq!(config.get("compression.type"), Some("lz4"));
    }

    #[test]
    fn librdkafka_godtar_producer_config() {
        let mut client_config = ClientConfig::new();
        client_config.set("bootstrap.servers", "localhost:9092");

        let config = producer_config(client_config, Duration::from_secs(10));

        assert!(config.create::<FutureProducer>().is_ok());
    }
}
