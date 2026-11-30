use crate::config::AppConfig;
use crate::kafka::publisher::TiltakshistorikkPublisher;
use crate::logic::batch::process::{BatchResult, TiltakshistorikkBatchProcessor};
use crate::logic::metrics::tiltak_synk as metrics;
use crate::logic::service::tiltak_synk::TiltakSynkService;
use mulighetsrommet_client::client::MulighetsrommetClient;
use paw_key_gen_client::client::PawKeyGenClient;
use sqlx::PgPool;
use std::sync::Arc;
use uuid::Uuid;

pub struct TiltakSynkJobb<P: TiltakshistorikkPublisher> {
    config: Arc<AppConfig>,
    pg_pool: PgPool,
    tiltak_synk_service: Arc<TiltakSynkService>,
    key_gen_client: Arc<PawKeyGenClient>,
    mulighetsrommet_client: MulighetsrommetClient,
    publisher: Arc<P>,
}

impl<P: TiltakshistorikkPublisher + Send + Sync> TiltakSynkJobb<P> {
    pub fn new(
        config: Arc<AppConfig>,
        pg_pool: PgPool,
        tiltak_synk_service: Arc<TiltakSynkService>,
        key_gen_client: Arc<PawKeyGenClient>,
        mulighetsrommet_client: MulighetsrommetClient,
        publisher: Arc<P>,
    ) -> Arc<Self> {
        Arc::new(Self {
            config,
            pg_pool,
            tiltak_synk_service,
            key_gen_client,
            mulighetsrommet_client,
            publisher,
        })
    }

    #[tracing::instrument(skip_all, fields(synk_id = %synk_id))]
    pub async fn run(&self, synk_id: Uuid) -> BatchResult {
        tracing::info!("Starter synkronisering av tiltakshistorikk");

        // Steg 1
        match self.tiltak_synk_service.init_manglende(&synk_id).await {
            Ok(antall) => tracing::info!(antall, "Steg 1: Opprettet manglende synk-rader"),
            Err(error) => tracing::error!(error = %error, "Steg 1 feilet"),
        }

        // Steg 2
        match self.tiltak_synk_service.prosesser_feilede().await {
            Ok(resultat) => {
                metrics::registrer_avbrutt(resultat.avbrutt);
                tracing::info!(
                    avbrutt = resultat.avbrutt,
                    til_venter = resultat.til_venter,
                    hengende_aktive = resultat.hengende_aktive,
                    "Steg 2: Behandlet feilede og hengende rader"
                )
            }
            Err(error) => tracing::error!(error = %error, "Steg 2 feilet"),
        }

        // Steg 3
        match self.tiltak_synk_service.prosesser_avbrutte().await {
            Ok(antall) => tracing::info!(antall, "Steg 3: Satt AVBRUTT til VENTER"),
            Err(error) => tracing::error!(error = %error, "Steg 3 feilet"),
        }

        // Steg 4
        match self.tiltak_synk_service.prosesser_ferdige().await {
            Ok(antall) => tracing::info!(antall, "Steg 4: Satt FERDIG til VENTER"),
            Err(error) => tracing::error!(error = %error, "Steg 4 feilet"),
        }

        let mut processor = TiltakshistorikkBatchProcessor::new(
            self.config.clone(),
            self.pg_pool.clone(),
            self.key_gen_client.clone(),
            self.mulighetsrommet_client.clone(),
            self.publisher.clone(),
        );

        // Steg 5
        let slutt = match self
            .tiltak_synk_service
            .prosesser_ventende(&synk_id, &mut processor)
            .await
        {
            Ok(slutt) => Some(slutt),
            Err(error) => {
                tracing::error!(error = %error, "Steg 5 feilet");
                None
            }
        };

        let frigitt = self
            .tiltak_synk_service
            .frigi_aktive(&synk_id)
            .await
            .unwrap_or_else(|error| {
                tracing::error!(error = %error, "Kunne ikke frigi aktive rader");
                0
            });

        let result = processor.resultat(slutt, frigitt);
        tracing::info!(
            synkronisert = result.synkronisert,
            feilet = result.feilet,
            frigitt = result.frigitt,
            slutt = ?result.outcome,
            "Steg 5: Prosessert VENTER"
        );
        result
    }
}
