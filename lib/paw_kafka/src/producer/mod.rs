//! Producer-side record interceptors. rdkafka does not expose librdkafka
//! interceptors, so interceptors run in a wrapper around `FutureProducer`.

mod intercepting;
mod interceptor;
#[cfg(feature = "signing")]
mod signed;

pub use intercepting::InterceptingProducer;
pub use interceptor::{
    RecordInterceptor, TRACEPARENT_HEADER, TimestampInterceptor, TraceparentInterceptor,
};
#[cfg(feature = "signing")]
pub use signed::{SignedProducer, SignedSendError, StandardInterceptors};
