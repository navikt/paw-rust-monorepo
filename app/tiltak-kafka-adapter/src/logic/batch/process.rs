use crate::config::AppConfig;
use crate::kafka::producer::{HendelseProducer, Melding};
use crate::logic::batch::endring::{er_endret, kontrollrader};
use crate::logic::metrics::tiltak_synk as metrics;
use crate::model::dao::tiltak_synk::BatchTiltakSynkRow;
use crate::model::dao::{tiltak_deltakelse, tiltak_synk};
use crate::model::error::SynkFeil;
use crate::model::status::SynkStatus;
use mulighetsrommet_client::client::MulighetsrommetClient;
use paw_key_gen_client::client::PawKeyGenClient;
use paw_key_gen_client::model::IdentitetType;
use sqlx::PgPool;
use std::ops::ControlFlow;
use std::sync::Arc;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq)]
pub enum BatchOutcome {
    IngenVentende,
    Stoppet,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct BatchResult {
    pub synkronisert: u32,
    pub feilet: u32,
    pub frigitt: u64,
    pub outcome: Option<BatchOutcome>,
}

pub trait BatchProcessor {
    fn process(
        &mut self,
        synk_id: &Uuid,
        rows: Vec<BatchTiltakSynkRow>,
    ) -> impl Future<Output = ControlFlow<()>> + Send;
}

enum RowResult {
    Synkronisert,
    Feilet,
    StatusFeil,
    IkkeOppdatert,
}

pub struct TiltakshistorikkBatchProcessor<S: HendelseProducer> {
    config: Arc<AppConfig>,
    pg_pool: PgPool,
    key_gen_client: Arc<PawKeyGenClient>,
    mulighetsrommet_client: MulighetsrommetClient,
    producer: Arc<S>,
    synkronisert: u32,
    feilet: u32,
    feil_teller: u32,
}

impl<S: HendelseProducer + Send + Sync> BatchProcessor for TiltakshistorikkBatchProcessor<S> {
    async fn process(&mut self, synk_id: &Uuid, rows: Vec<BatchTiltakSynkRow>) -> ControlFlow<()> {
        for row in rows {
            match self.process_row(synk_id, &row).await {
                RowResult::Synkronisert => self.synkronisert += 1,
                RowResult::Feilet => {
                    self.feilet += 1;
                    self.feil_teller += 1;
                }
                RowResult::StatusFeil => self.feil_teller += 1,
                RowResult::IkkeOppdatert => {}
            }
            if self.feil_teller >= self.config.synk.maks_feil_per_kjoering {
                tracing::warn!(
                    feil_teller = self.feil_teller,
                    "Avbryter kjøringen etter for mange feil"
                );
                return ControlFlow::Break(());
            }
        }

        tokio::time::sleep(self.config.synk.batch_grace_time).await;

        ControlFlow::Continue(())
    }
}

impl<S: HendelseProducer + Send + Sync> TiltakshistorikkBatchProcessor<S> {
    pub fn new(
        config: Arc<AppConfig>,
        pg_pool: PgPool,
        key_gen_client: Arc<PawKeyGenClient>,
        mulighetsrommet_client: MulighetsrommetClient,
        producer: Arc<S>,
    ) -> Self {
        Self {
            config,
            pg_pool,
            key_gen_client,
            mulighetsrommet_client,
            producer,
            synkronisert: 0,
            feilet: 0,
            feil_teller: 0,
        }
    }

    pub fn resultat(&self, slutt: Option<BatchOutcome>, frigitt: u64) -> BatchResult {
        BatchResult {
            synkronisert: self.synkronisert,
            feilet: self.feilet,
            frigitt,
            outcome: slutt,
        }
    }

    #[tracing::instrument(skip_all)]
    async fn process_row(&self, synk_id: &Uuid, row: &BatchTiltakSynkRow) -> RowResult {
        let status = match self.synk_arbeidssoeker(row).await {
            Ok(_) => SynkStatus::Ferdig,
            Err(error) => {
                tracing::warn!(error = %error, "Synkronisering av arbeidssøker feilet");
                SynkStatus::Feilet
            }
        };

        match self.sett_resultat(&row.periode_id, synk_id, &status).await {
            Ok(0) => {
                tracing::debug!("Raden er slettet eller tatt over, status ble ikke oppdatert");
                RowResult::IkkeOppdatert
            }
            Ok(_) if status == SynkStatus::Ferdig => {
                metrics::registrer_synkronisert();
                RowResult::Synkronisert
            }
            Ok(_) => {
                metrics::registrer_feilet();
                RowResult::Feilet
            }
            Err(error) => {
                tracing::error!(error = %error, "Kunne ikke oppdatere status");
                RowResult::StatusFeil
            }
        }
    }

    async fn synk_arbeidssoeker(&self, row: &BatchTiltakSynkRow) -> Result<(), SynkFeil> {
        // TODO 🔴: én tx, lås arbeidssoekere FOR UPDATE først, update_resultat(FERDIG) før send, tombstone ved tom historikk
        let identiteter_response = self
            .key_gen_client
            .finn_identiteter(row.identitetsnummer.clone())
            .await
            .map_err(SynkFeil::KeyGen)?;

        let arbeidssoeker_id = identiteter_response
            .arbeidssoeker_id
            .ok_or(SynkFeil::ManglerArbeidssoekerId)?;
        let identer: Vec<String> = identiteter_response
            .identiteter
            .into_iter()
            .filter(|identitet| identitet.identitet_type == IdentitetType::Folkeregisterident)
            .map(|identitet| identitet.identitet)
            .collect();
        if identer.is_empty() {
            return Err(SynkFeil::IngenIdenter);
        }

        let tiltak_response = self
            .mulighetsrommet_client
            .hent_historikk(&identer)
            .await
            .map_err(SynkFeil::Mulighetsrommet)?;

        let mut tx = self.pg_pool.begin().await?;
        let rows = tiltak_deltakelse::select_by_periode_id(&mut tx, &row.periode_id)
            .await
            .map_err(SynkFeil::Database)?;

        if er_endret(rows.as_slice(), tiltak_response.historikk.as_slice()) {
            let mut tx = self.pg_pool.begin().await?;

            let erstatt_rows = kontrollrader(&tiltak_response.historikk);
            tiltak_deltakelse::erstatt(&mut tx, &row.periode_id, erstatt_rows.as_slice())
                .await
                .map_err(SynkFeil::Database)?;

            let _leveranse = self
                .producer
                .send(arbeidssoeker_id, Melding::Verdi(&tiltak_response.into()))
                .await?;

            tx.commit().await?;
            metrics::registrer_publisert();
        } else {
            metrics::registrer_uendret();
        }

        tokio::time::sleep(self.config.synk.request_grace_time).await;

        Ok(())
    }

    async fn sett_resultat(
        &self,
        periode_id: &Uuid,
        synk_id: &Uuid,
        status: &SynkStatus,
    ) -> anyhow::Result<u64> {
        let mut tx = self.pg_pool.begin().await?;
        let antall = tiltak_synk::update_resultat(&mut tx, periode_id, synk_id, status).await?;
        tx.commit().await?;
        Ok(antall)
    }
}
