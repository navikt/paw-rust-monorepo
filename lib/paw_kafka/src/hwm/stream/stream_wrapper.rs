use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures::stream::FuturesUnordered;
use futures::{FutureExt, StreamExt};
use prometheus::{
    CounterVec, HistogramVec, exponential_buckets, register_counter_vec, register_histogram_vec,
};
use rdkafka::Message;
use rdkafka::{
    consumer::{StreamConsumer, stream_consumer::StreamPartitionQueue},
    message::OwnedMessage,
};
use sqlx::PgPool;
use tokio::sync::mpsc::{
    UnboundedReceiver, error::TryRecvError::Disconnected, error::TryRecvError::Empty,
};
use tokio::time::{Instant, timeout_at};
use tracing::{Span, instrument};

use crate::hwm::hwm_functions::get_hwm;
use crate::hwm::rebalance::{
    hwm_rebalance_handler::HwmRebalanceHandler,
    topic_partition_update::{TopicPartition, TopicPartitionUpdate},
};
use crate::hwm::stream::assigned_partitions::AssignedPartitions;
use crate::hwm::stream::message_wrapper::MessageWrapper;
use crate::hwm::stream::paw_kafka_stream::{PawKafkaStream, StreamError};
use crate::hwm::stream::queue_handler::{PartitionMessageSource, QueueHandler};
use crate::hwm::stream::queue_handler_list::{
    MessageOrKey, ensure_queue_and_push, push_if_assigned,
};
use crate::hwm::stream::stream_config::PawKafkaStreamConfig;

pub trait ConsumerMessageSource: Send + Sync {
    type PartitionSource: PartitionMessageSource;

    fn recv(&self) -> impl Future<Output = Result<OwnedMessage, StreamError>> + Send;

    fn split_partition_queue(
        self: &Arc<Self>,
        topic: &str,
        partition: i32,
    ) -> Option<Self::PartitionSource>;
}

impl ConsumerMessageSource for StreamConsumer<HwmRebalanceHandler> {
    type PartitionSource = StreamPartitionQueue<HwmRebalanceHandler>;

    async fn recv(&self) -> Result<OwnedMessage, StreamError> {
        StreamConsumer::recv(self)
            .await
            .map(|message| message.detach())
            .map_err(|error| StreamError::FailedToReadRecord(error.to_string()))
    }

    fn split_partition_queue(
        self: &Arc<Self>,
        topic: &str,
        partition: i32,
    ) -> Option<Self::PartitionSource> {
        StreamConsumer::split_partition_queue(self, topic, partition)
    }
}

pub type KafkaConsumerStream = PawKafkaConsumerStream<StreamConsumer<HwmRebalanceHandler>>;

pub struct PawKafkaConsumerStream<C: ConsumerMessageSource> {
    /// Receiver for rebalance events from the rebalancer.
    receiver: UnboundedReceiver<TopicPartitionUpdate>,
    consumer: Arc<C>,
    /// Currently active queues for each assigned topic partition.
    queues: Vec<QueueHandler<C::PartitionSource>>,
    stream_times: HashMap<i32, StreamState>,
    pg_pool: PgPool,
    config: PawKafkaStreamConfig,
    assigned_partitions: AssignedPartitions,
}

impl<C: ConsumerMessageSource> PawKafkaStream for PawKafkaConsumerStream<C> {
    #[tracing::instrument(
        skip(self),
        name = "paw_kafka_stream.receive",
        fields(topic, partition, offset, timestamp, back_in_time_ms)
    )]
    /// Receives the next message from the stream, handling rebalance events
    /// and loading messages from the internal queues.
    /// Consumes self and returns it self if safe to continue receiving messages,
    /// or an error if the stream is disconnected or failed.
    async fn receive(mut self) -> Result<(Self, Option<OwnedMessage>), StreamError> {
        let started = Instant::now();
        self.drain_and_rebalance().await?;
        load(&mut self.queues, self.config.max_idle).await?;
        let stalled_partitions = self
            .queues
            .iter()
            .filter(|q| q.has_stalled())
            .map(|q| q.key().partition)
            .collect::<Vec<_>>();
        let empty_partitions = self
            .queues
            .iter()
            .filter(|q| q.is_empty())
            .map(|q| q.key().partition)
            .collect::<Vec<_>>();
        Span::current().record("stalled_partitions", stalled_partitions.len() as u64);
        let now = SystemTime::now();
        // Shortest time until a message held back by grace becomes old enough.
        let mut next_ready: Option<Duration> = None;
        let Some(wrapper) = self
            .queues
            .iter_mut()
            .filter(|q| !q.is_empty())
            .filter(|q| !stalled_partitions.contains(&q.key().partition))
            .filter(|q| {
                let Some(age) = q
                    .timestamp()
                    .and_then(|t| t.to_millis())
                    .map(|ts| age_of(ts, now))
                else {
                    return true;
                };
                if age >= self.config.grace || !empty_partitions.contains(&q.key().partition) {
                    return true;
                }
                let wait = self.config.grace - age;
                next_ready = Some(next_ready.map_or(wait, |w| w.min(wait)));
                false
            })
            .min_by_key(|q| (q.timestamp(), q.priority()))
            .and_then(|q| q.take_head())
        else {
            let span_text: &str;
            let metrics_text: &str;
            if !stalled_partitions.is_empty() {
                span_text = "waiting";
                metrics_text = "waiting";
            } else {
                span_text = "none";
                metrics_text = "empty";
            }
            record_empty_receive_span(span_text);
            RECEIVE_RESULT.with_label_values(&[metrics_text]).inc();
            let remaining = self.config.max_idle.saturating_sub(started.elapsed());
            let sleep = next_ready.map_or(remaining, |ready| ready.min(remaining));
            if !sleep.is_zero() {
                tokio::time::sleep(sleep).await;
            }
            return Ok((self, None));
        };

        record_message_receive_span(&wrapper);
        let back_in_time_ms = self.track_stream_time(&wrapper);
        record_message_metrics(back_in_time_ms, &wrapper);
        RECEIVE_RESULT.with_label_values(&["message"]).inc();

        Ok((self, Some(wrapper.message)))
    }

    fn assigned(&self) -> Vec<TopicPartition> {
        self.queues.iter().map(|q| q.key.clone()).collect()
    }
}

pub struct StreamState {
    pub topic: String,
    pub offset: i64,
    pub timestamp: i64,
}

/// Age of a Kafka timestamp (milliseconds since the Unix epoch) relative to
/// `now`. Timestamps in the future, from a producer clock running ahead,
/// count as age zero.
fn age_of(ts_ms: i64, now: SystemTime) -> Duration {
    let ts = UNIX_EPOCH + Duration::from_millis(ts_ms.max(0) as u64);
    now.duration_since(ts).unwrap_or(Duration::ZERO)
}

/// Records the current span's `topic`/`partition`/`offset`/`timestamp` fields
/// for a `receive()` call that returned no message, using `reason` (e.g.
/// "waiting" or "none") in place of the not-yet-known topic/timestamp.
fn record_empty_receive_span(reason: &str) {
    let span = Span::current();
    span.record("topic", reason);
    span.record("partition", -1);
    span.record("offset", -1);
    span.record("timestamp", reason);
}

/// Records the current span's `topic`/`partition`/`offset`/`timestamp` fields
/// for a `receive()` call that returned `wrapper`.
fn record_message_receive_span(wrapper: &MessageWrapper) {
    let span = Span::current();
    span.record("topic", wrapper.message.topic());
    span.record("partition", wrapper.message.partition());
    span.record("offset", wrapper.message.offset());
    span.record(
        "timestamp",
        wrapper
            .message
            .timestamp()
            .to_millis()
            .and_then(|timestamp_ms| {
                ::types::time::from_unix_millis(timestamp_ms)
                    .ok()
                    .map(::types::time::format_rfc3339_offset)
            })
            .unwrap_or_else(|| "unknown".to_string()),
    );
}

/// Increments the message delivery counters for `wrapper`, observes the
/// backward timestamp jump size (labelled by whether the message's own offset
/// was in sequence) when `back_in_time_ms` is positive, and observes the age
/// of the message at delivery.
fn record_message_metrics(back_in_time_ms: i64, wrapper: &MessageWrapper) {
    let source_in_sequence = if wrapper.is_in_sequence() {
        "true"
    } else {
        "false"
    };
    STREAM_WRAPPER_MESSAGES
        .with_label_values(&[
            if back_in_time_ms > 0 { "true" } else { "false" },
            source_in_sequence,
        ])
        .inc();
    if back_in_time_ms > 0 {
        BACK_IN_TIME_MS
            .with_label_values(&[wrapper.message.topic(), source_in_sequence])
            .observe(back_in_time_ms as f64);
    }
    if let Some(ts) = wrapper.message.timestamp().to_millis() {
        MESSAGE_AGE_SECONDS
            .with_label_values(&[wrapper.message.topic()])
            .observe(age_of(ts, SystemTime::now()).as_secs_f64());
    }
}

#[instrument(
    skip(queues),
    name = "paw_kafka_stream.load",
    fields(topic_partitions = queues.len() as u64)
)]
async fn load<S: PartitionMessageSource>(
    queues: &mut Vec<QueueHandler<S>>,
    max_idle: Duration,
) -> Result<(), StreamError> {
    let deadline = Instant::now() + max_idle;
    let mut updates = FuturesUnordered::new();
    for queue in queues {
        updates.push(queue.update());
    }
    while let Ok(Some(res)) = timeout_at(deadline, updates.next()).await {
        match res {
            Ok(_) => {}
            Err(e) => {
                return Err(e);
            }
        }
    }
    Ok(())
}

impl<C: ConsumerMessageSource> PawKafkaConsumerStream<C> {
    pub fn new(
        receiver: UnboundedReceiver<TopicPartitionUpdate>,
        consumer: C,
        pg_pool: PgPool,
        config: PawKafkaStreamConfig,
        assigned_partitions: AssignedPartitions,
    ) -> Self {
        Self {
            receiver,
            consumer: consumer.into(),
            queues: Vec::new(),
            stream_times: HashMap::new(),
            pg_pool,
            config,
            assigned_partitions,
        }
    }

    /// Updates the newest-seen timestamp for `wrapper`'s partition, warning and
    /// recording the `back_in_time_ms` span field whenever `wrapper` arrives with
    /// a timestamp older than the last one observed for that partition.
    /// Returns the magnitude of the backward jump in milliseconds, or 0 if none.
    fn track_stream_time(&mut self, wrapper: &MessageWrapper) -> i64 {
        if wrapper.is_out_of_sequence() {
            return 0;
        }
        let Some(new_ts) = wrapper.message.timestamp().to_millis() else {
            return 0;
        };
        let mut back_in_time_ms = 0;
        self.stream_times
            .entry(wrapper.message.partition())
            .and_modify(|ts| {
                if new_ts >= ts.timestamp {
                    *ts = StreamState {
                        topic: wrapper.message.topic().to_string(),
                        offset: wrapper.message.offset(),
                        timestamp: new_ts,
                    };
                } else {
                    back_in_time_ms = ts.timestamp - new_ts;
                    Span::current().record("back_in_time_ms", back_in_time_ms);
                    tracing::warn!(
                        kafka.partition = wrapper.message.partition(),
                        back_in_time_ms,
                        kafka.stream.time.ms = ts.timestamp,
                        kafka.stream.time.topic = ts.topic.as_str(),
                        kafka.stream.time.offset = ts.offset,
                        kafka.message.timestamp = new_ts,
                        kafka.message.topic = wrapper.message.topic(),
                        kafka.message.offset = wrapper.message.offset(),
                        kafka.message.timestamp_info = format!("{:?}", wrapper.timestamp_info),
                        "kafka.back_in_time"
                    );
                }
            })
            .or_insert(StreamState {
                topic: wrapper.message.topic().to_string(),
                offset: wrapper.message.offset(),
                timestamp: new_ts,
            });
        back_in_time_ms
    }

    #[tracing::instrument(
        skip(self),
        name = "paw_kafka_stream.handle_rebalance_events",
        fields(topic_update_events = topic_update_events.len() as u64)
    )]
    fn handle_topic_update_events(
        &mut self,
        topic_update_events: Vec<TopicPartitionUpdate>,
    ) -> Result<(), StreamError> {
        for rebalance_event in topic_update_events {
            match rebalance_event {
                TopicPartitionUpdate::NoOp => {}
                TopicPartitionUpdate::Assigned {
                    topic_partition_hwms,
                } => {
                    tracing::info!(
                        "Assigned topic partition queues: {:?}",
                        topic_partition_hwms
                    );
                    self.assigned_partitions
                        .add(topic_partition_hwms.iter().map(|(tp, _)| tp.clone()));
                    for (TopicPartition { topic, partition }, hwm) in topic_partition_hwms {
                        ensure_queue_and_push(
                            &mut self.queues,
                            MessageOrKey::Key(TopicPartition {
                                topic: topic.clone(),
                                partition,
                            }),
                            |key| {
                                self.consumer
                                    .split_partition_queue(&key.topic, key.partition)
                                    .map(|pt_queue| {
                                        let priority =
                                            self.config.topic_priorities.get_priority(&key.topic);
                                        QueueHandler::new(
                                            key,
                                            pt_queue,
                                            self.config.internal_buffer_size,
                                            hwm,
                                            priority,
                                        )
                                    })
                            },
                        )?;
                    }
                }
                TopicPartitionUpdate::Revoked { topic_partitions } => {
                    self.queues.retain(|q| !topic_partitions.contains(&q.key));
                    self.assigned_partitions.remove(&topic_partitions);
                    tracing::info!("Deactivated topic partition queues: {:?}", topic_partitions);
                }
                TopicPartitionUpdate::InternalReceiverDisconnected => {
                    tracing::info!("Rebalancer sent disconnected signal, closing stream");
                    return Err(StreamError::DisconnectedFromRebalancer);
                }
                TopicPartitionUpdate::HiOffsetUpdate {
                    topic_partition_offsets,
                } => {
                    topic_partition_offsets
                        .into_iter()
                        .for_each(|(tp, offsets)| {
                            if let Some(queue) =
                                self.queues.iter_mut().find(|queue| queue.key == tp)
                            {
                                queue.set_offsets(offsets);
                            }
                        });
                }
            }
        }
        Ok(())
    }

    async fn drain_and_rebalance(&mut self) -> Result<(), StreamError> {
        let mut messages = Vec::new();
        let mut none_counter = 0;
        while none_counter < self.config.main_consumer_none_treshold {
            match self.consumer.recv().now_or_never() {
                Some(Ok(msg)) => {
                    tracing::debug!(
                        "Received early message from topic {} partition {} offset {}",
                        msg.topic(),
                        msg.partition(),
                        msg.offset()
                    );
                    let mut tx = self
                        .pg_pool
                        .begin()
                        .await
                        .map_err(|_| StreamError::HwmFilterDbError)?;
                    let hwm = get_hwm(
                        &mut tx,
                        self.config.hwm_version,
                        msg.topic(),
                        msg.partition() as u16,
                    )
                    .await
                    .map_err(|_| StreamError::HwmFilterDbError)?;
                    match hwm {
                        Some(hwm) if msg.offset() > hwm => {
                            messages.push(msg);
                        }
                        None => messages.push(msg),
                        _ => {
                            MAIN_QUEUE_MESSAGES
                                .with_label_values(&[msg.topic(), "below_hwm"])
                                .inc();
                            tracing::trace!(
                                "[StreamWrapper] Message below HWM, topic {}, partition {}, offset {}, dropped",
                                msg.topic(),
                                msg.partition(),
                                msg.offset()
                            );
                        }
                    }
                }
                Some(Err(e)) => {
                    return Err(StreamError::FailedToReadRecord(e.to_string()));
                }
                None => {
                    let rebalance_events = get_rebalance_events(&mut self.receiver);
                    if rebalance_events.is_empty() {
                        none_counter += 1;
                    } else {
                        self.handle_topic_update_events(rebalance_events)?;
                        none_counter = self.config.main_consumer_none_treshold.saturating_sub(3);
                    }
                }
            }
        }
        for msg in messages {
            let topic = msg.topic().to_string();
            let outcome = if push_if_assigned(&mut self.queues, msg)? {
                "queued"
            } else {
                "not_assigned"
            };
            MAIN_QUEUE_MESSAGES
                .with_label_values(&[&topic, outcome])
                .inc();
        }
        Ok(())
    }
}

#[tracing::instrument(skip(receiver), name = "paw_kafka_stream.get_rebalance_events")]
fn get_rebalance_events(
    receiver: &mut UnboundedReceiver<TopicPartitionUpdate>,
) -> Vec<TopicPartitionUpdate> {
    let mut messages: Vec<TopicPartitionUpdate> = Vec::with_capacity(2);
    loop {
        match receiver.try_recv() {
            Ok(msg) => {
                messages.push(msg);
            }
            Err(Empty) => {
                break;
            }
            Err(Disconnected) => {
                messages.push(TopicPartitionUpdate::InternalReceiverDisconnected);
                break;
            }
        }
    }
    messages
}

static STREAM_WRAPPER_MESSAGES: LazyLock<CounterVec> = LazyLock::new(|| {
    let counter = register_counter_vec!(
        "paw_kafka_stream_messages_total",
        "Messages delivered by the stream wrapper, by whether the timestamp went backwards",
        &["back_in_time", "source_in_sequence"]
    )
    .expect("Failed to create counter");
    // Registers the series so they read 0 before the first increment.
    counter.with_label_values(&["true", "true"]);
    counter.with_label_values(&["true", "false"]);
    counter.with_label_values(&["false", "true"]);
    counter.with_label_values(&["false", "false"]);
    counter
});

static RECEIVE_RESULT: LazyLock<CounterVec> = LazyLock::new(|| {
    let counter = register_counter_vec!(
        "paw_kafka_stream_receive_total",
        "Calls to the stream wrapper receive(), by result",
        &["result"]
    )
    .expect("Failed to create counter");
    // Registers the series so they read 0 before the first increment.
    for result in ["message", "waiting", "empty", "error"] {
        counter.with_label_values(&[result]);
    }
    counter
});

static BACK_IN_TIME_MS: LazyLock<HistogramVec> = LazyLock::new(|| {
    register_histogram_vec!(
        "paw_kafka_stream_back_in_time_ms",
        "Size of backward timestamp jumps in milliseconds, by topic",
        &["topic", "source_in_sequence"],
        exponential_buckets(1.0, 10.0, 9).expect("Failed to create buckets")
    )
    .expect("Failed to create histogram")
});

/// Age of a message when `receive()` hands it over: now minus the Kafka
/// timestamp. With `CreateTime` this includes time spent at the producer, so
/// it is an upper estimate of broker-to-consumer latency. Timestamps in the
/// future (clock skew) are recorded as zero.
static MESSAGE_AGE_SECONDS: LazyLock<HistogramVec> = LazyLock::new(|| {
    register_histogram_vec!(
        "paw_kafka_stream_message_age_seconds",
        "Age of delivered messages (now - message timestamp) when receive() returns them, by topic",
        &["topic"],
        // 5 ms .. ~45 min
        exponential_buckets(0.005, 2.0, 20).expect("Failed to create buckets")
    )
    .expect("Failed to create histogram")
});

static MAIN_QUEUE_MESSAGES: LazyLock<CounterVec> = LazyLock::new(|| {
    register_counter_vec!(
        "paw_kafka_stream_main_queue_messages_total",
        "Messages collected from the main consumer queue, by topic and outcome",
        &["topic", "outcome"]
    )
    .expect("Failed to create counter")
});

pub fn init_stream_wrapper_metrics() {
    LazyLock::force(&STREAM_WRAPPER_MESSAGES);
    LazyLock::force(&RECEIVE_RESULT);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn age_of_gir_differansen_mellom_naa_og_timestamp() {
        let now = UNIX_EPOCH + Duration::from_millis(10_000);
        assert_eq!(age_of(8_500, now), Duration::from_millis(1_500));
    }

    #[test]
    fn age_of_gir_null_for_timestamp_fram_i_tid() {
        let now = UNIX_EPOCH + Duration::from_millis(10_000);
        assert_eq!(age_of(12_000, now), Duration::ZERO);
    }
}
