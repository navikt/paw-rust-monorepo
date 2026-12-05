use rdkafka::error::KafkaError;
use rdkafka::message::ToBytes;
use rdkafka::producer::{FutureProducer, FutureRecord, future_producer::Delivery};
use rdkafka::util::Timeout;
use thiserror::Error;

use super::{RecordInterceptor, TimestampInterceptor, TraceparentInterceptor};
use crate::signing::{RecordSigner, SignError};

pub type StandardInterceptors = (TraceparentInterceptor, TimestampInterceptor);

#[derive(Debug, Error)]
pub enum SignedSendError {
    #[error("signing failed: {0}")]
    Sign(#[from] SignError),
    #[error("kafka delivery failed: {0}")]
    Kafka(#[from] KafkaError),
}

/// Signs every record after the interceptors have run. Signing is always the last step,
/// so nothing can change key, value, `traceparent` or timestamp after the signature is made.
/// A record that cannot be signed is never sent. The underlying producer is not exposed.
pub struct SignedProducer<I = StandardInterceptors> {
    producer: FutureProducer,
    interceptor: I,
    signer: RecordSigner,
}

impl SignedProducer<StandardInterceptors> {
    pub fn new(producer: FutureProducer, signer: RecordSigner) -> Self {
        Self::with_interceptor(
            producer,
            (TraceparentInterceptor, TimestampInterceptor),
            signer,
        )
    }
}

impl<I: RecordInterceptor> SignedProducer<I> {
    /// `interceptor` must set the timestamp, otherwise every send fails with
    /// `PayloadError::TimestampMissing`.
    pub fn with_interceptor(
        producer: FutureProducer,
        interceptor: I,
        signer: RecordSigner,
    ) -> Self {
        Self {
            producer,
            interceptor,
            signer,
        }
    }

    pub fn key_id(&self) -> &str {
        self.signer.key_id()
    }

    /// Runs the interceptors and signs the result. `send` uses this; it is public for tests.
    pub fn prepare<'a, K, P>(
        &self,
        record: FutureRecord<'a, K, P>,
    ) -> Result<FutureRecord<'a, K, P>, SignError>
    where
        K: ToBytes + ?Sized,
        P: ToBytes + ?Sized,
    {
        self.signer.sign_record(self.interceptor.intercept(record))
    }

    /// A failed delivery drops the returned message, so its payload never ends up in errors or logs.
    pub async fn send<K, P>(
        &self,
        record: FutureRecord<'_, K, P>,
        queue_timeout: impl Into<Timeout>,
    ) -> Result<Delivery, SignedSendError>
    where
        K: ToBytes + ?Sized,
        P: ToBytes + ?Sized,
    {
        let record = self.prepare(record)?;
        self.producer
            .send(record, queue_timeout)
            .await
            .map_err(|(error, _message)| SignedSendError::Kafka(error))
    }
}
