use crate::config::AppConfig;
use crate::logic::batch::process::{BatchOutcome, BatchProcessor};
use crate::model::dao::tiltak_synk::{self, Betingelse};
use crate::model::status::SynkStatus;
use sqlx::PgPool;
use std::sync::Arc;
use uuid::Uuid;

#[derive(Debug, Default, PartialEq)]
pub struct Gjenoppretting {
    pub avbrutt: u64,
    pub til_venter: u64,
    pub hengende_aktive: u64,
}

pub struct TiltakSynkService {
    pg_pool: PgPool,
    config: Arc<AppConfig>,
}

impl TiltakSynkService {
    pub fn new(pg_pool: PgPool, config: Arc<AppConfig>) -> Arc<Self> {
        Arc::new(Self { pg_pool, config })
    }

    #[tracing::instrument(skip_all)]
    pub async fn init_manglende(&self, synk_id: &Uuid) -> anyhow::Result<u64> {
        let mut tx = self.pg_pool.begin().await?;
        let antall = tiltak_synk::insert_manglende(&mut tx, synk_id).await?;
        tx.commit().await?;
        Ok(antall)
    }

    #[tracing::instrument(skip_all)]
    pub async fn prosesser_feilede(&self) -> anyhow::Result<Gjenoppretting> {
        let grense = self.config.synk.aktiv_timeout_grensed()?;
        let mut tx = self.pg_pool.begin().await?;
        let avbrutt = tiltak_synk::update_status_by_betingelse(
            &mut tx,
            &SynkStatus::Feilet,
            &SynkStatus::Avbrutt,
            &Betingelse::AntallFeilMinst(self.config.synk.maks_feil_per_rad),
            false,
        )
        .await?;
        let til_venter = tiltak_synk::update_status_by_betingelse(
            &mut tx,
            &SynkStatus::Feilet,
            &SynkStatus::Venter,
            &Betingelse::AntallFeilUnder(self.config.synk.maks_feil_per_rad),
            false,
        )
        .await?;
        let hengende_aktive = tiltak_synk::update_status_by_betingelse(
            &mut tx,
            &SynkStatus::Aktiv,
            &SynkStatus::Venter,
            &Betingelse::StatusEndretFoer(grense),
            false,
        )
        .await?;
        tx.commit().await?;
        Ok(Gjenoppretting {
            avbrutt,
            til_venter,
            hengende_aktive,
        })
    }

    #[tracing::instrument(skip_all)]
    pub async fn prosesser_avbrutte(&self) -> anyhow::Result<u64> {
        self.prosesser_for_status(SynkStatus::Avbrutt).await
    }

    #[tracing::instrument(skip_all)]
    pub async fn prosesser_ferdige(&self) -> anyhow::Result<u64> {
        self.prosesser_for_status(SynkStatus::Ferdig).await
    }

    async fn prosesser_for_status(&self, status: SynkStatus) -> anyhow::Result<u64> {
        let grense = self.config.synk.synk_interval_grensed()?;
        let mut tx = self.pg_pool.begin().await?;
        let antall = tiltak_synk::update_status_by_betingelse(
            &mut tx,
            &status,
            &SynkStatus::Venter,
            &Betingelse::SistKjoertFoer(grense),
            true,
        )
        .await?;
        tx.commit().await?;
        Ok(antall)
    }

    #[tracing::instrument(skip_all)]
    pub async fn beregn_batch_size(&self) -> anyhow::Result<i64> {
        let mut tx = self.pg_pool.begin().await?;
        let antall = tiltak_synk::count(&mut tx).await?;
        tx.commit().await?;
        Ok(self.config.synk.batch_size(antall))
    }

    #[tracing::instrument(skip_all)]
    pub async fn prosesser_ventende(
        &self,
        synk_id: &Uuid,
        batch_size: i64,
        processor: &mut (impl BatchProcessor + Send),
    ) -> anyhow::Result<BatchOutcome> {
        let mut remaining_size = batch_size;
        loop {
            if remaining_size <= 0 {
                return Ok(BatchOutcome::KvoteBrukt);
            }
            let limit = remaining_size.min(*self.config.synk.batch_min_size);
            let mut tx = self.pg_pool.begin().await?;
            let rows = tiltak_synk::select_batch(&mut tx, synk_id, limit).await?;
            tx.commit().await?;

            if rows.is_empty() {
                return Ok(BatchOutcome::IngenVentende);
            }
            remaining_size -= rows.len() as i64;
            if processor.process(synk_id, rows).await.is_break() {
                return Ok(BatchOutcome::Stoppet);
            }
        }
    }

    #[tracing::instrument(skip_all)]
    pub async fn frigi_aktive(&self, synk_id: &Uuid) -> anyhow::Result<u64> {
        let mut tx = self.pg_pool.begin().await?;
        let antall = tiltak_synk::update_status_by_betingelse(
            &mut tx,
            &SynkStatus::Aktiv,
            &SynkStatus::Venter,
            &Betingelse::SynkId(*synk_id),
            false,
        )
        .await?;
        tx.commit().await?;
        Ok(antall)
    }
}
