use serde_env_field::EnvField;
use std::sync::Arc;
use std::time::Duration;
use tiltak_kafka_adapter::config::{AppConfig, SynkConfig, read_app_config};

pub fn synk_config() -> SynkConfig {
    SynkConfig {
        aktivert: EnvField::from(true),
        task_interval: Duration::from_mins(10),
        task_grace_time: Duration::ZERO,
        synk_interval: Duration::from_hours(2),
        batch_min_size: EnvField::from(100),
        batch_grace_time: Duration::ZERO,
        request_grace_time: Duration::ZERO,
        maks_feil_per_rad: 10,
        maks_feil_per_kjoering: 10,
        publiser_timeout: Duration::from_secs(10),
        batch_size_factor: 1.2,
        aktiv_timeout: Duration::from_mins(30),
    }
}

pub fn app_config(synk: SynkConfig) -> Arc<AppConfig> {
    let mut config = read_app_config().unwrap();
    config.synk = synk;
    Arc::new(config)
}
