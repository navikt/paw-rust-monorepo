use opentelemetry::Context;
use opentelemetry::trace::TraceContextExt;
use rdkafka::message::{Header, Headers, ToBytes};
use rdkafka::producer::FutureRecord;
use std::time::{SystemTime, UNIX_EPOCH};
use tracing_opentelemetry::OpenTelemetrySpanExt;

pub const TRACEPARENT_HEADER: &str = "traceparent";

/// Transforms a record before it is sent. Interceptors are composed with tuples:
/// `(A, B)` runs `A` first, then `B`.
pub trait RecordInterceptor: Send + Sync {
    fn intercept<'a, K, P>(&self, record: FutureRecord<'a, K, P>) -> FutureRecord<'a, K, P>
    where
        K: ToBytes + ?Sized,
        P: ToBytes + ?Sized;
}

impl RecordInterceptor for () {
    fn intercept<'a, K, P>(&self, record: FutureRecord<'a, K, P>) -> FutureRecord<'a, K, P>
    where
        K: ToBytes + ?Sized,
        P: ToBytes + ?Sized,
    {
        record
    }
}

impl<A: RecordInterceptor, B: RecordInterceptor> RecordInterceptor for (A, B) {
    fn intercept<'a, K, P>(&self, record: FutureRecord<'a, K, P>) -> FutureRecord<'a, K, P>
    where
        K: ToBytes + ?Sized,
        P: ToBytes + ?Sized,
    {
        self.1.intercept(self.0.intercept(record))
    }
}

/// Sets the record timestamp (CreateTime) to now when it is missing.
#[derive(Debug, Default, Clone, Copy)]
pub struct TimestampInterceptor;

impl RecordInterceptor for TimestampInterceptor {
    fn intercept<'a, K, P>(&self, record: FutureRecord<'a, K, P>) -> FutureRecord<'a, K, P>
    where
        K: ToBytes + ?Sized,
        P: ToBytes + ?Sized,
    {
        if record.timestamp.is_some() {
            return record;
        }
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or_default();
        record.timestamp(now_ms)
    }
}

/// Adds a W3C `traceparent` header from the current tracing span.
/// Leaves the record unchanged when there is no valid span context or the header exists.
#[derive(Debug, Default, Clone, Copy)]
pub struct TraceparentInterceptor;

impl RecordInterceptor for TraceparentInterceptor {
    fn intercept<'a, K, P>(&self, record: FutureRecord<'a, K, P>) -> FutureRecord<'a, K, P>
    where
        K: ToBytes + ?Sized,
        P: ToBytes + ?Sized,
    {
        add_traceparent(record, &tracing::Span::current().context())
    }
}

fn add_traceparent<'a, K, P>(record: FutureRecord<'a, K, P>, cx: &Context) -> FutureRecord<'a, K, P>
where
    K: ToBytes + ?Sized,
    P: ToBytes + ?Sized,
{
    let span = cx.span();
    let span_context = span.span_context();
    if !span_context.is_valid() {
        return record;
    }
    let has_header = record
        .headers
        .as_ref()
        .is_some_and(|h| h.iter().any(|h| h.key == TRACEPARENT_HEADER));
    if has_header {
        return record;
    }
    let traceparent = format!(
        "00-{}-{}-{:02x}",
        span_context.trace_id(),
        span_context.span_id(),
        span_context.trace_flags().to_u8()
    );
    let headers = record.headers.clone().unwrap_or_default().insert(Header {
        key: TRACEPARENT_HEADER,
        value: Some(traceparent.as_str()),
    });
    record.headers(headers)
}

#[cfg(test)]
mod tests {
    use super::*;
    use opentelemetry::trace::{SpanContext, SpanId, TraceFlags, TraceId, TraceState};
    use rdkafka::message::OwnedHeaders;

    struct AppendHeader(&'static str);

    impl RecordInterceptor for AppendHeader {
        fn intercept<'a, K, P>(&self, record: FutureRecord<'a, K, P>) -> FutureRecord<'a, K, P>
        where
            K: ToBytes + ?Sized,
            P: ToBytes + ?Sized,
        {
            let headers = record.headers.clone().unwrap_or_default().insert(Header {
                key: self.0,
                value: Some(""),
            });
            record.headers(headers)
        }
    }

    fn record() -> FutureRecord<'static, str, str> {
        FutureRecord::to("topic").key("key").payload("value")
    }

    fn header_keys(record: &FutureRecord<'_, str, str>) -> Vec<String> {
        record
            .headers
            .iter()
            .flat_map(|h| h.iter().map(|h| h.key.to_string()))
            .collect()
    }

    fn header(record: &FutureRecord<'_, str, str>, key: &str) -> Option<String> {
        record.headers.as_ref().and_then(|h| {
            h.iter()
                .find(|h| h.key == key)
                .and_then(|h| h.value)
                .map(|v| String::from_utf8(v.to_vec()).unwrap())
        })
    }

    #[test]
    fn tuple_kjoerer_interceptorer_i_rekkefoelge() {
        let chain = ((AppendHeader("a"), AppendHeader("b")), AppendHeader("c"));
        assert_eq!(header_keys(&chain.intercept(record())), ["a", "b", "c"]);
    }

    #[test]
    fn timestamp_settes_naar_den_mangler() {
        let record = TimestampInterceptor.intercept(record());
        assert!(record.timestamp.is_some_and(|t| t > 0));
    }

    #[test]
    fn timestamp_overskrives_ikke() {
        let record = TimestampInterceptor.intercept(record().timestamp(42));
        assert_eq!(record.timestamp, Some(42));
    }

    #[test]
    fn traceparent_uten_span_legger_ikke_til_header() {
        let record = TraceparentInterceptor.intercept(record());
        assert!(record.headers.is_none());
    }

    fn context() -> Context {
        Context::new().with_remote_span_context(SpanContext::new(
            TraceId::from_hex("4bf92f3577b34da6a3ce929d0e0e4736").unwrap(),
            SpanId::from_hex("00f067aa0ba902b7").unwrap(),
            TraceFlags::SAMPLED,
            true,
            TraceState::default(),
        ))
    }

    #[test]
    fn traceparent_legges_til_fra_span_context() {
        let record = add_traceparent(record(), &context());
        assert_eq!(
            header(&record, TRACEPARENT_HEADER).as_deref(),
            Some("00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01")
        );
    }

    #[test]
    fn traceparent_overskrives_ikke() {
        let existing = record().headers(OwnedHeaders::new().insert(Header {
            key: TRACEPARENT_HEADER,
            value: Some("eksisterende"),
        }));
        let record = add_traceparent(existing, &context());
        assert_eq!(header_keys(&record), [TRACEPARENT_HEADER]);
        assert_eq!(
            header(&record, TRACEPARENT_HEADER).as_deref(),
            Some("eksisterende")
        );
    }
}
