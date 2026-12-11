use crate::logic::process::PayloadProcessor;
use crate::model::dao::tiltak;
use crate::model::dao::tiltak::TiltakRow;
use crate::model::error::PayloadProcessorError;
use crate::model::result::ProcessorResult;
use paw_kafka::hwm::hwm_message_processor::ProcessorError;
use rdkafka::Message;
use rdkafka::message::OwnedMessage;
use sqlx::{Postgres, Transaction};
use tiltak_hendelser::arbeidsmarkedstiltak::Arbeidsmarkedstiltak;

pub struct TiltakProcessor;

impl TiltakProcessor {
    pub fn new() -> Self {
        Self {}
    }
}

impl PayloadProcessor for TiltakProcessor {
    #[tracing::instrument(skip_all, fields(topic = %message.topic(), partition = %message.partition(), offset = %message.offset()
    ))]
    async fn process_payload<'a>(
        &'a self,
        tx: &mut Transaction<'_, Postgres>,
        message: &'a OwnedMessage,
    ) -> anyhow::Result<ProcessorResult, ProcessorError> {
        match message.key() {
            None => Err(PayloadProcessorError::no_payload_error(message).into()),
            Some(key) => {
                let arbeidssoeker_id = i64::from_be_bytes(key.try_into()?);

                match message.payload() {
                    None => {
                        tracing::debug!("Mottok tombstone-hendelse");
                        tiltak::delete_by_arbeidssoeker_id(tx, &arbeidssoeker_id).await?;
                        Ok(ProcessorResult::Continue)
                    }
                    Some(payload) => {
                        let hendelse: Arbeidsmarkedstiltak = serde_json::from_slice(payload)
                            .map_err(|e| {
                                PayloadProcessorError::deserialization_error(message, &e)
                            })?;

                        tracing::debug!("Mottok {:?}-hendelse", &hendelse);

                        let rows: Vec<TiltakRow> =
                            hendelse.historikk.iter().map(|d| d.into()).collect();

                        tiltak::delete_by_arbeidssoeker_id(tx, &arbeidssoeker_id).await?;

                        for mut row in rows {
                            row.arbeidssoeker_id = arbeidssoeker_id;
                            tiltak::insert(tx, &row).await?;
                        }

                        Ok(ProcessorResult::Continue)
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::logic::process::PayloadProcessor;
    use crate::logic::process::tiltak_process::TiltakProcessor;
    use crate::model::dao::arbeidssoeker::ArbeidssoekerRow;
    use crate::model::dao::tiltak::TiltakRow;
    use crate::model::dao::{arbeidssoeker, tiltak};
    use mulighetsrommet::vo::{ArenaStatus, TeamTiltakStatus, TiltakshistorikkOpphav};
    use postgres_testcontainer::postgres::setup_postgres_container;
    use sqlx::{PgPool, Postgres, Transaction};
    use test_data_generator::json::JsonGenerator;
    use test_data_generator::tiltak::{
        create_dummy_tiltak_hendelse_1, create_dummy_tiltak_hendelse_2,
    };
    use tiltak_hendelser::arbeidsmarkedstiltak::Arbeidsmarkedstiltak;

    const TILTAK_TOPIC: &str = "paw.arbeidsmarkedstiltak-v1";

    #[tokio::test]
    async fn test_process_messages() {
        let context = &init().await;

        let arbeidssoeker_id = 12345i64;
        let aktor_id = "101017012345";
        let identitetsnummer = "01017012345";

        context
            .insert_arbeidssoeker_row(&arbeidssoeker_id, aktor_id, identitetsnummer)
            .await;

        let payload = create_dummy_tiltak_hendelse_1(identitetsnummer);
        let message_1 = context.json_generator.create_json_message(
            TILTAK_TOPIC,
            Some(arbeidssoeker_id.to_be_bytes().to_vec()),
            Some(payload),
        );

        let mut tx = context.start_tx().await;
        let result = context.processor.process_payload(&mut tx, &message_1).await;
        assert!(result.is_ok(), "Processor error: {:?}", result);
        tx.commit().await.expect("Kunne ikke commit transaksjon");

        let rows_1 = context.select_tiltak(&arbeidssoeker_id).await;

        assert_eq!(rows_1.len(), 2);
        let row1_1 = rows_1.get(0).expect("Kunne ikke hente tiltak");
        let row1_2 = rows_1.get(1).expect("Kunne ikke hente tiltak");
        assert_eq!(row1_1.identitetsnummer, identitetsnummer);
        assert_eq!(
            row1_1.status.as_str(),
            TeamTiltakStatus::Gjennomfores.as_ref()
        );
        assert_eq!(
            row1_1.opphav.as_str(),
            TiltakshistorikkOpphav::TeamTiltak.as_ref()
        );
        assert_eq!(row1_2.identitetsnummer, identitetsnummer);
        assert_eq!(row1_2.status, ArenaStatus::Fullfort.as_ref().to_string());
        assert_eq!(
            row1_2.opphav.as_str(),
            TiltakshistorikkOpphav::Arena.as_ref()
        );

        let payload = create_dummy_tiltak_hendelse_2(identitetsnummer);
        let message_2 = context.json_generator.create_json_message(
            TILTAK_TOPIC,
            Some(arbeidssoeker_id.to_be_bytes().to_vec()),
            Some(payload),
        );

        let mut tx = context.start_tx().await;
        let result = context.processor.process_payload(&mut tx, &message_2).await;
        assert!(result.is_ok(), "Processor error: {:?}", result);
        tx.commit().await.expect("Kunne ikke commit transaksjon");

        let rows_2 = context.select_tiltak(&arbeidssoeker_id).await;

        assert_eq!(rows_2.len(), 1);
        let row2_1 = rows_2.get(0).expect("Kunne ikke hente tiltak");
        assert_eq!(row2_1.identitetsnummer, identitetsnummer);
        assert_eq!(row2_1.status.as_str(), TeamTiltakStatus::Avbrutt.as_ref());
        assert_eq!(
            row2_1.opphav.as_str(),
            TiltakshistorikkOpphav::TeamTiltak.as_ref()
        );

        let message_3 = context.json_generator.create_json_message(
            TILTAK_TOPIC,
            Some(arbeidssoeker_id.to_be_bytes().to_vec()),
            Option::<Arbeidsmarkedstiltak>::None,
        );

        let mut tx = context.start_tx().await;
        let result = context.processor.process_payload(&mut tx, &message_3).await;
        assert!(result.is_ok(), "Processor error: {:?}", result);
        tx.commit().await.expect("Kunne ikke commit transaksjon");

        let rows = context.select_tiltak(&arbeidssoeker_id).await;

        assert!(rows.is_empty());
    }

    async fn init() -> TestContext {
        let postgres_guard = setup_postgres_container()
            .await
            .expect("Failed to start Postgres container");
        sqlx::migrate!("./migrations")
            .run(&postgres_guard.pg_pool)
            .await
            .expect("Failed to run migrations");

        TestContext {
            pg_pool: postgres_guard.pg_pool,
            json_generator: JsonGenerator,
            processor: TiltakProcessor::new(),
        }
    }

    struct TestContext {
        pg_pool: PgPool,
        json_generator: JsonGenerator,
        processor: TiltakProcessor,
    }

    impl TestContext {
        async fn start_tx(&self) -> Transaction<'_, Postgres> {
            self.pg_pool
                .begin()
                .await
                .expect("Kunne ikke starte transaksjon")
        }

        async fn select_tiltak(&self, arbeidssoeker_id: &i64) -> Vec<TiltakRow> {
            let mut tx = self.start_tx().await;
            let rows = tiltak::select_by_arbeidssoeker_id(&mut tx, arbeidssoeker_id)
                .await
                .expect("Kunne ikke hente tiltak");
            tx.commit().await.expect("Kunne ikke commit transaksjon");
            rows
        }

        async fn insert_arbeidssoeker_row(
            &self,
            id: &i64,
            aktor_id: &str,
            identitetsnummer: &str,
        ) -> u64 {
            let mut tx = self.start_tx().await;
            let row = ArbeidssoekerRow::new(
                id.clone(),
                aktor_id.to_string(),
                identitetsnummer.to_string(),
                Some("Ole".to_string()),
                None,
                Some("Nordmann".to_string()),
            );
            let affected_rows = arbeidssoeker::insert(&mut tx, &row)
                .await
                .expect("Kunne ikke gjøre insert");
            tx.commit().await.expect("Kunne ikke commit transaksjon");
            affected_rows
        }
    }
}
