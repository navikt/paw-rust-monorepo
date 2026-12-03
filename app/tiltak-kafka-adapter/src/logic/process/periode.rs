use crate::kafka::producer::{HendelseProducer, Melding};
use crate::logic::process::PayloadProcessor;
use crate::model::dao::arbeidssoeker::ArbeidssoekerRow;
use crate::model::dao::{arbeidssoeker, tiltak_deltakelse};
use crate::model::error::PayloadProcessorError;
use crate::model::result::ProcessorResult;
use eksterne_hendelser::periode::Periode;
use paw_avro_serde::serde::AvroDeserializer;
use paw_kafka::hwm::hwm_message_processor::ProcessorError;
use paw_key_gen_client::client::PawKeyGenClient;
use rdkafka::Message;
use rdkafka::message::OwnedMessage;
use schema_registry_converter::async_impl::schema_registry::SrSettings;
use sqlx::{Postgres, Transaction};
use std::sync::Arc;
use uuid::Uuid;

pub struct PeriodeProcessor<S: HendelseProducer> {
    pub deserializer: AvroDeserializer,
    key_gen_client: Arc<PawKeyGenClient>,
    producer: Arc<S>,
}

impl<S: HendelseProducer> PeriodeProcessor<S> {
    pub fn new(
        schema_registry_settings: SrSettings,
        key_gen_client: Arc<PawKeyGenClient>,
        producer: Arc<S>,
    ) -> Self {
        Self {
            deserializer: AvroDeserializer::new(schema_registry_settings),
            key_gen_client,
            producer,
        }
    }

    #[tracing::instrument(skip_all)]
    async fn periode_startet(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        row: ArbeidssoekerRow,
    ) -> anyhow::Result<u64> {
        let count = arbeidssoeker::count_by_periode_id(tx, &row.periode_id).await?;
        if count > 0 {
            arbeidssoeker::update(tx, &row).await
        } else {
            arbeidssoeker::insert(tx, &row).await
        }
    }

    #[tracing::instrument(skip_all)]
    pub async fn periode_avsluttet(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        periode_id: &Uuid,
        identitetsnummer: &str,
    ) -> anyhow::Result<u64> {
        let optional_row = arbeidssoeker::select_for_update(tx, periode_id).await?;
        match optional_row {
            Some(_row) => {
                let deltagelser = tiltak_deltakelse::select_by_periode_id(tx, periode_id).await?;
                let rows_affected = arbeidssoeker::delete_by_periode_id(tx, periode_id).await?;
                if !deltagelser.is_empty() {
                    tracing::debug!("Sender tombstone-melding");
                    let response = self
                        .key_gen_client
                        .hent(identitetsnummer.to_string())
                        .await?;
                    let _leveranse = self.producer.send(response.id, Melding::Tombstone).await?;
                }
                Ok(rows_affected)
            }
            None => {
                tracing::info!(
                    "Ingen arbeidssøker funnet for periode-id. Muligens allerede slettet"
                );
                Ok(0)
            }
        }
    }
}

impl<S: HendelseProducer + Send + Sync> PayloadProcessor for PeriodeProcessor<S> {
    #[tracing::instrument(skip_all, fields(topic = %message.topic(), partition = %message.partition(), offset = %message.offset()
    ))]
    async fn process_payload<'a>(
        &'a self,
        tx: &mut Transaction<'_, Postgres>,
        message: &'a OwnedMessage,
    ) -> anyhow::Result<ProcessorResult, ProcessorError> {
        match message.payload() {
            None => Err(PayloadProcessorError::no_payload_error(message).into()),
            Some(payload) => {
                let periode: Periode = self
                    .deserializer
                    .deserialize(payload)
                    .await
                    .map_err(|e| PayloadProcessorError::deserialization_error(message, &e))?;

                tracing::debug!("Mottok {}-hendelse", &periode);

                if periode.avsluttet.is_none() {
                    let row = ArbeidssoekerRow::from(periode);
                    let rows_affected = self.periode_startet(tx, row).await?;
                    tracing::debug!("Oppdaterte arbeidssøker ({} rows affected)", rows_affected);
                } else {
                    let rows_affected = self
                        .periode_avsluttet(tx, &periode.id, &periode.identitetsnummer)
                        .await?;
                    tracing::debug!("Slettet arbeidssøker ({} rows affected)", rows_affected);
                }

                Ok(ProcessorResult::Continue)
            }
        }
    }
}

impl From<Periode> for ArbeidssoekerRow {
    fn from(periode: Periode) -> Self {
        Self {
            periode_id: periode.id,
            identitetsnummer: periode.identitetsnummer,
            periode_startet: periode.startet.tidspunkt,
        }
    }
}

#[cfg(test)]
mod tests {}
