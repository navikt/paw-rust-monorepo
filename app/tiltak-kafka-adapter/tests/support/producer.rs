use rdkafka::error::KafkaError;
use rdkafka::types::RDKafkaErrorCode;
use sqlx::PgPool;
use std::sync::{Arc, Mutex};
use tiltak_kafka_adapter::kafka::producer::{HendelseProducer, Leveranse, Melding, SendFeil};

#[derive(Debug, Clone, PartialEq)]
pub struct SendtMelding {
    pub arbeidssoeker_id: i64,
    pub antall_deltakelser: Option<usize>,
}

pub struct TestProducer {
    pub sendt: Mutex<Vec<SendtMelding>>,
    slett_ulaaste_perioder: Option<PgPool>,
    feiler: bool,
}

impl TestProducer {
    pub fn new(slett_ulaaste_perioder: Option<PgPool>) -> Arc<Self> {
        Arc::new(Self {
            sendt: Mutex::new(Vec::new()),
            slett_ulaaste_perioder,
            feiler: false,
        })
    }

    pub fn feilende() -> Arc<Self> {
        Arc::new(Self {
            sendt: Mutex::new(Vec::new()),
            slett_ulaaste_perioder: None,
            feiler: true,
        })
    }

    pub fn sendt(&self) -> Vec<SendtMelding> {
        self.sendt.lock().unwrap().clone()
    }

    pub fn antall_sendt(&self) -> usize {
        self.sendt.lock().unwrap().len()
    }
}

impl HendelseProducer for TestProducer {
    async fn send(
        &self,
        arbeidssoeker_id: i64,
        melding: Melding<'_>,
    ) -> Result<Leveranse, SendFeil> {
        let antall_deltakelser = match melding {
            Melding::Verdi(hendelse) => Some(hendelse.historikk.len()),
            Melding::Tombstone => None,
        };
        if self.feiler {
            return Err(SendFeil::Kafka(KafkaError::MessageProduction(
                RDKafkaErrorCode::MessageTimedOut,
            )));
        }
        let offset = {
            let mut sendt = self.sendt.lock().unwrap();
            sendt.push(SendtMelding {
                arbeidssoeker_id,
                antall_deltakelser,
            });
            sendt.len() as i64 - 1
        };
        if let Some(pool) = &self.slett_ulaaste_perioder {
            // Raden som synkes nå er låst av jobbens transaksjon. Å vente på den gir vranglås.
            sqlx::query(
                "DELETE FROM arbeidssoekere WHERE periode_id IN \
                 (SELECT periode_id FROM arbeidssoekere FOR UPDATE SKIP LOCKED)",
            )
            .execute(pool)
            .await
            .unwrap();
        }
        Ok(Leveranse {
            partition: 0,
            offset,
        })
    }
}
