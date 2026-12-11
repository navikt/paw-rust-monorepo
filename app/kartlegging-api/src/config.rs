use paw_kafka::kafka_config::KafkaConfig;
use paw_key_gen_client::config::PawKeyGenClientConfig;
use paw_oauth2_resource_server::oauth2::config::AuthConfig;
use paw_observability::otel::config::OtelTracingConfig;
use paw_observability::otel::format::OtelFormat;
use paw_rust_base::config::duration;
use paw_rust_base::{config::read_toml_config, read_config_file};
use paw_sqlx::config::DatabaseConfig;
use paw_tilgangskontroll_v2_client::config::PawTilgangskontrollV2ClientConfig;
use pdl_client::config::PDLClientConfig;
use serde::Deserialize;
use serde_env_field::env_field_wrap;
use std::time::Duration;
use texas_client::config::TokenClientConfig;

pub const HTTP_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Deserialize)]
pub struct AppConfig {
    #[serde(deserialize_with = "duration::iso8601::deserialize")]
    pub metrics_task_interval: Duration,
    pub periode_gap_grense_for_ledighet: i64,
    pub kafka: AppKafkaConfig,
    pub hwm_pause: HwmPauseConfig,
}

#[derive(Debug, Deserialize)]
pub struct HwmPauseConfig {
    /// Hvor lenge en partisjon kan stå pauset (avventer periode) før dette regnes som et
    /// driftsavvik og appens helsesjekk flippes til usunn. Se `hwm_pause_task.rs` for bakgrunn.
    #[serde(deserialize_with = "duration::iso8601::deserialize")]
    pub paused_partitions_threshold: Duration,
    /// Hvor ofte bakgrunnsjobben sjekker om noen pausede partisjoner har blitt stående for lenge.
    #[serde(deserialize_with = "duration::iso8601::deserialize")]
    pub check_paused_partitions_interval: Duration,
}

#[env_field_wrap]
#[derive(Debug, Deserialize)]
pub struct AppOtelTracingConfig {
    pub format: String,
    pub directives: Vec<String>,
}

impl AppOtelTracingConfig {
    pub fn as_config(&self) -> OtelTracingConfig {
        let format = match self.format.clone().into_inner().to_uppercase().as_str() {
            "JSON" => OtelFormat::Json,
            "OTEL_JSON" => OtelFormat::OtelJson,
            "FULL" => OtelFormat::Full,
            "PRETTY" => OtelFormat::Pretty,
            "COMPACT" => OtelFormat::Compact,
            _ => OtelFormat::default(),
        };
        let directives = self
            .directives
            .iter()
            .map(|c| c.clone().into_inner())
            .collect();
        OtelTracingConfig { format, directives }
    }
}

#[env_field_wrap]
#[derive(Debug, Deserialize)]
pub struct AppKafkaConfig {
    pub paw_periode_topic: String,
    pub paw_opplysninger_topic: String,
    pub paw_profilering_topic: String,
    pub paw_egenvurdering_topic: String,
    pub paw_bekreftelse_topic: String,
    pub paw_bekreftelse_paavegneav_topic: String,
    pub paw_tiltak_topic: String,
    pub poao_siste_oppfolgingsperiode_topic: String,
    pub pdl_leesah_topic: String,
}

impl AppKafkaConfig {
    pub fn all_topics(&self) -> Vec<&str> {
        vec![
            self.paw_periode_topic.as_str(),
            self.paw_opplysninger_topic.as_str(),
            self.paw_profilering_topic.as_str(),
            self.paw_egenvurdering_topic.as_str(),
            self.paw_bekreftelse_topic.as_str(),
            self.paw_bekreftelse_paavegneav_topic.as_str(),
            self.paw_tiltak_topic.as_str(),
            self.poao_siste_oppfolgingsperiode_topic.as_str(),
            self.pdl_leesah_topic.as_str(),
        ]
    }

    pub fn synced_topics(&self) -> Vec<&str> {
        vec![self.paw_periode_topic.as_str()]
    }

    pub fn synced_topics_as_vec(&self) -> Vec<String> {
        self.synced_topics().iter().map(|s| s.to_string()).collect()
    }
}

pub fn read_app_config() -> anyhow::Result<AppConfig> {
    let content = read_config_file!("app_config.toml");
    Ok(read_toml_config::<AppConfig>(content)?)
}

pub fn read_otel_tracing_config() -> anyhow::Result<OtelTracingConfig> {
    let content = read_config_file!("otel_tracing_config.toml");
    Ok(read_toml_config::<AppOtelTracingConfig>(content)?.as_config())
}

pub fn read_database_config() -> anyhow::Result<DatabaseConfig> {
    let content = read_config_file!("database_config.toml");
    Ok(read_toml_config::<DatabaseConfig>(content)?)
}

pub fn read_auth_config() -> anyhow::Result<AuthConfig> {
    let content = read_config_file!("auth_config.toml");
    Ok(read_toml_config::<AuthConfig>(content)?)
}

pub fn read_kafka_config() -> anyhow::Result<KafkaConfig> {
    let content = read_config_file!("kafka_config.toml");
    Ok(read_toml_config::<KafkaConfig>(content)?)
}

pub fn read_token_client_config() -> anyhow::Result<TokenClientConfig> {
    let content = read_config_file!("token_client_config.toml");
    Ok(read_toml_config::<TokenClientConfig>(content)?)
}

pub fn read_paw_key_gen_client_config() -> anyhow::Result<PawKeyGenClientConfig> {
    let content = read_config_file!("paw_key_gen_client_config.toml");
    Ok(read_toml_config::<PawKeyGenClientConfig>(content)?)
}

pub fn read_pdl_client_config() -> anyhow::Result<PDLClientConfig> {
    let content = read_config_file!("pdl_client_config.toml");
    Ok(read_toml_config::<PDLClientConfig>(content)?)
}

pub fn read_paw_tilgangskontroll_v2_client_config()
-> anyhow::Result<PawTilgangskontrollV2ClientConfig> {
    let content = read_config_file!("paw_tilgangskontroll_v2_client_config.toml");
    Ok(read_toml_config::<PawTilgangskontrollV2ClientConfig>(
        content,
    )?)
}
