use crate::config::AppConfig;
use crate::kafka::producer::HendelseProducer;
use crate::logic::batch::tiltak_synk::TiltakSynkJobb;
use std::sync::Arc;
use tokio::task::JoinHandle;
use tokio::time::MissedTickBehavior;
use uuid::Uuid;

pub fn tiltak_synk_task<S>(
    config: Arc<AppConfig>,
    jobb: Arc<TiltakSynkJobb<S>>,
) -> JoinHandle<anyhow::Result<()>>
where
    S: HendelseProducer + Send + Sync + 'static,
{
    tokio::spawn(async move {
        if !*config.synk.aktivert {
            tracing::info!("Synkronisering av tiltakshistorikk er deaktivert");
            std::future::pending().await
        } else {
            tracing::info!("Synkronisering av tiltakshistorikk er aktiv");
            let mut interval = tokio::time::interval(config.synk.task_interval);
            interval.set_missed_tick_behavior(MissedTickBehavior::Delay);

            interval.tick().await; // Vent ett interval før oppstart

            loop {
                interval.tick().await;
                jobb.run(Uuid::new_v4()).await;
            }
        }
    })
}
