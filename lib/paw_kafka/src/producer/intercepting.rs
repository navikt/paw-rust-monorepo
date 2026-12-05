use rdkafka::error::KafkaError;
use rdkafka::message::ToBytes;
use rdkafka::producer::{FutureProducer, FutureRecord, future_producer::Delivery};
use rdkafka::util::Timeout;

use super::RecordInterceptor;

/// Runs the interceptor on every record before it is sent.
/// A failed delivery drops the returned message, so its payload never ends up in errors or logs.
pub struct InterceptingProducer<I> {
    producer: FutureProducer,
    interceptor: I,
}

impl<I: RecordInterceptor> InterceptingProducer<I> {
    pub fn new(producer: FutureProducer, interceptor: I) -> Self {
        Self {
            producer,
            interceptor,
        }
    }

    pub async fn send<K, P>(
        &self,
        record: FutureRecord<'_, K, P>,
        queue_timeout: impl Into<Timeout>,
    ) -> Result<Delivery, KafkaError>
    where
        K: ToBytes + ?Sized,
        P: ToBytes + ?Sized,
    {
        let record = self.interceptor.intercept(record);
        self.producer
            .send(record, queue_timeout)
            .await
            .map_err(|(error, _message)| error)
    }
}
