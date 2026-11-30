use crate::config::AppConfig;
use crate::kafka::publisher::TiltakshistorikkPublisher;
use crate::logic::metrics::tiltak_synk as metrics;
use crate::model::dao::tiltak_synk;
use crate::model::dao::tiltak_synk::BatchTiltakSynkRow;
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

pub struct TiltakshistorikkBatchProcessor<P: TiltakshistorikkPublisher> {
    config: Arc<AppConfig>,
    pg_pool: PgPool,
    key_gen_client: Arc<PawKeyGenClient>,
    mulighetsrommet_client: MulighetsrommetClient,
    publisher: Arc<P>,
    synkronisert: u32,
    feilet: u32,
    feil_teller: u32,
}

impl<P: TiltakshistorikkPublisher + Send + Sync> BatchProcessor
    for TiltakshistorikkBatchProcessor<P>
{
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

impl<P: TiltakshistorikkPublisher + Send + Sync> TiltakshistorikkBatchProcessor<P> {
    pub fn new(
        config: Arc<AppConfig>,
        pg_pool: PgPool,
        key_gen_client: Arc<PawKeyGenClient>,
        mulighetsrommet_client: MulighetsrommetClient,
        publisher: Arc<P>,
    ) -> Self {
        Self {
            config,
            pg_pool,
            key_gen_client,
            mulighetsrommet_client,
            publisher,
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

    #[tracing::instrument(skip_all, fields(periode_id = %row.periode_id))]
    async fn process_row(&self, synk_id: &Uuid, row: &BatchTiltakSynkRow) -> RowResult {
        let synk = self.synk_arbeidssoeker(row).await;
        if let Err(error) = &synk {
            tracing::warn!(error = %error, "Synkronisering av arbeidssøker feilet");
        }
        let status = match synk {
            Ok(()) => SynkStatus::Ferdig,
            Err(_) => SynkStatus::Feilet,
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

    async fn synk_arbeidssoeker(&self, rad: &BatchTiltakSynkRow) -> Result<(), SynkFeil> {
        tokio::time::sleep(self.config.synk.request_grace_time).await;

        let response = self
            .key_gen_client
            .finn_identiteter(rad.identitetsnummer.clone())
            .await
            .map_err(SynkFeil::KeyGen)?;

        let identer: Vec<String> = response
            .identiteter
            .into_iter()
            .filter(|identitet| identitet.identitet_type == IdentitetType::Folkeregisterident)
            .map(|identitet| identitet.identitet)
            .collect();
        if identer.is_empty() {
            return Err(SynkFeil::IngenIdenter);
        }

        tokio::time::sleep(self.config.synk.request_grace_time).await;
        let historikk = self.mulighetsrommet_client.hent_historikk(&identer).await?;

        self.publisher
            .publiser(&rad.periode_id, &historikk)
            .await
            .map_err(SynkFeil::Publisher)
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
