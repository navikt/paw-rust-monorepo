use mulighetsrommet_client::config::MulighetsrommetClientConfig;
use paw_kafka::kafka_config::KafkaConfig;
use paw_key_gen_client::config::PawKeyGenClientConfig;
use paw_oauth2_resource_server::oauth2::config::AuthConfig;
use paw_observability::otel::config::OtelTracingConfig;
use paw_observability::otel::format::OtelFormat;
use paw_rust_base::config::duration;
use paw_rust_base::{config::read_toml_config, read_config_file};
use paw_sqlx::config::DatabaseConfig;
use serde::Deserialize;
use serde_env_field::{EnvField, env_field_wrap};
use std::time::Duration;
use texas_client::config::TokenClientConfig;
use time::OffsetDateTime;

pub const HTTP_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Deserialize)]
pub struct AppConfig {
    #[serde(deserialize_with = "duration::iso8601::deserialize")]
    pub metrics_task_interval: Duration,
    pub synk: SynkConfig,
    pub kafka: AppKafkaConfig,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SynkConfig {
    pub aktivert: EnvField<bool>,
    #[serde(deserialize_with = "duration::iso8601::deserialize")]
    pub task_interval: Duration,
    #[serde(deserialize_with = "duration::iso8601::deserialize")]
    pub task_grace_time: Duration,
    #[serde(deserialize_with = "duration::iso8601::deserialize")]
    pub synk_interval: Duration,
    pub batch_min_size: EnvField<i64>,
    pub batch_size_factor: f64,
    #[serde(deserialize_with = "duration::iso8601::deserialize")]
    pub batch_grace_time: Duration,
    #[serde(deserialize_with = "duration::iso8601::deserialize")]
    pub request_grace_time: Duration,
    pub maks_feil_per_rad: i32,
    pub maks_feil_per_kjoering: u32,
    #[serde(deserialize_with = "duration::iso8601::deserialize")]
    pub publiser_timeout: Duration,
    #[serde(deserialize_with = "duration::iso8601::deserialize")]
    pub aktiv_timeout: Duration,
}

impl SynkConfig {
    pub fn synk_interval_grensed(&self) -> anyhow::Result<OffsetDateTime> {
        Ok(OffsetDateTime::now_utc() - time::Duration::try_from(self.synk_interval)?)
    }

    pub fn aktiv_timeout_grensed(&self) -> anyhow::Result<OffsetDateTime> {
        Ok(OffsetDateTime::now_utc() - time::Duration::try_from(self.aktiv_timeout)?)
    }

    pub fn batch_size(&self, row_count: i64) -> i64 {
        let quota = self.task_interval.as_secs_f64() / self.synk_interval.as_secs_f64();
        let batch_size = (row_count as f64 * quota * self.batch_size_factor).ceil() as i64;
        batch_size.max(*self.batch_min_size)
    }
}

#[env_field_wrap]
#[derive(Debug, Deserialize)]
pub struct AppKafkaConfig {
    pub paw_periode_topic: String,
    pub paw_arbeidsmarkedstiltak_topic: String,
}

impl AppKafkaConfig {
    pub fn consumer_topics(&self) -> Vec<&str> {
        vec![self.paw_periode_topic.as_str()]
    }
}

#[env_field_wrap]
#[derive(Debug, Deserialize)]
pub struct SigningConfig {
    pub env: String,
    pub secret_dir: String,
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

pub fn read_app_config() -> anyhow::Result<AppConfig> {
    let content = read_config_file!("app_config.toml");
    Ok(read_toml_config::<AppConfig>(content)?)
}

pub fn read_auth_config() -> anyhow::Result<AuthConfig> {
    let content = read_config_file!("auth_config.toml");
    Ok(read_toml_config::<AuthConfig>(content)?)
}

pub fn read_database_config() -> anyhow::Result<DatabaseConfig> {
    let content = read_config_file!("database_config.toml");
    Ok(read_toml_config::<DatabaseConfig>(content)?)
}

pub fn read_kafka_config() -> anyhow::Result<KafkaConfig> {
    let content = read_config_file!("kafka_config.toml");
    Ok(read_toml_config::<KafkaConfig>(content)?)
}

pub fn read_otel_tracing_config() -> anyhow::Result<OtelTracingConfig> {
    let content = read_config_file!("otel_tracing_config.toml");
    Ok(read_toml_config::<AppOtelTracingConfig>(content)?.as_config())
}

pub fn read_token_client_config() -> anyhow::Result<TokenClientConfig> {
    let content = read_config_file!("token_client_config.toml");
    Ok(read_toml_config::<TokenClientConfig>(content)?)
}

pub fn read_paw_key_gen_client_config() -> anyhow::Result<PawKeyGenClientConfig> {
    let content = read_config_file!("paw_key_gen_client_config.toml");
    Ok(read_toml_config::<PawKeyGenClientConfig>(content)?)
}

pub fn read_signing_config() -> anyhow::Result<SigningConfig> {
    let content = read_config_file!("signing_config.toml");
    Ok(read_toml_config::<SigningConfig>(content)?)
}

pub fn read_mulighetsrommet_client_config() -> anyhow::Result<MulighetsrommetClientConfig> {
    let content = read_config_file!("mulighetsrommet_client_config.toml");
    Ok(read_toml_config::<MulighetsrommetClientConfig>(content)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(
        task_interval: Duration,
        synk_interval: Duration,
        batch_size_factor: f64,
        batch_min_size: i64,
    ) -> SynkConfig {
        SynkConfig {
            aktivert: EnvField::from(true),
            task_interval,
            task_grace_time: Duration::ZERO,
            synk_interval,
            batch_min_size: EnvField::from(batch_min_size),
            batch_size_factor,
            batch_grace_time: Duration::ZERO,
            request_grace_time: Duration::ZERO,
            maks_feil_per_rad: 10,
            maks_feil_per_kjoering: 10,
            publiser_timeout: Duration::from_secs(10),
            aktiv_timeout: Duration::from_mins(30),
        }
    }

    #[test]
    fn batch_size_fordeler_rader_over_synk_interval() {
        let config = config(Duration::from_mins(10), Duration::from_hours(12), 1.2, 100);
        assert_eq!(config.batch_size(200_000), 3334);
    }

    #[test]
    fn batch_size_rundes_opp() {
        let config = config(Duration::from_mins(10), Duration::from_hours(12), 1.0, 1);
        assert_eq!(config.batch_size(73), 2);
    }

    #[test]
    fn batch_size_er_minst_batch_min_size() {
        let config = config(Duration::from_mins(1), Duration::from_mins(10), 1.2, 10);
        assert_eq!(config.batch_size(0), 10);
        assert_eq!(config.batch_size(5), 10);
        assert_eq!(config.batch_size(50), 10);
        assert_eq!(config.batch_size(100), 12);
    }

    fn synk_toml(aktivert: &str) -> String {
        format!(
            r#"
            aktivert = {aktivert}
            task_interval = "PT10M"
            task_grace_time = "PT5M"
            synk_interval = "PT12H"
            batch_min_size = 100
            batch_size_factor = 1.2
            batch_grace_time = "PT0S"
            request_grace_time = "PT0S"
            maks_feil_per_rad = 10
            maks_feil_per_kjoering = 10
            publiser_timeout = "PT10S"
            aktiv_timeout = "PT30M"
            "#
        )
    }

    #[test]
    fn aktivert_leses_som_bool() {
        let toml = synk_toml("true");
        let config = read_toml_config::<SynkConfig>(&toml).unwrap();
        assert!(*config.aktivert);
    }

    #[test]
    fn aktivert_bruker_default_naar_miljoevariabel_mangler() {
        let toml = synk_toml(r#""${PAW_TEST_SYNK_AKTIVERT_MANGLER:-false}""#);
        let config = read_toml_config::<SynkConfig>(&toml).unwrap();
        assert!(!*config.aktivert);
    }

    #[test]
    fn aktivert_feiler_naar_miljoevariabel_mangler_uten_default() {
        let toml = synk_toml(r#""${PAW_TEST_SYNK_AKTIVERT_MANGLER}""#);
        assert!(read_toml_config::<SynkConfig>(&toml).is_err());
    }
}
