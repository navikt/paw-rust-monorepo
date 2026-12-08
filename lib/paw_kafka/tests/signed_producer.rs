use paw_kafka::producer::{RecordInterceptor, SignedProducer, TRACEPARENT_HEADER};
use paw_kafka::signing::{
    PublicKey, RecordSigner, RecordVerifier, ValidSignature, VerificationError,
};
use rdkafka::message::{Header, Headers, OwnedHeaders, OwnedMessage, Timestamp, ToBytes};
use rdkafka::producer::{FutureProducer, FutureRecord};
use rdkafka::{ClientConfig, Message};
use time::OffsetDateTime;

// Deliberately non-production keypair, the same as in tests/compatibility.rs.
const PRIVATE_KEY: &str = "MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgTcHjbk5UsMgesz27gQae18+ywlN7oD/8r8M0VT4eXD6hRANCAARXUHblPuIyGzgOyofTZyaysNxqJRbqX+T/AaN3YZ4yunMFK5FEv9TIUqLaErcLHlKEd3nYmBlTEqWWqWkImxNj";
const PUBLIC_KEY: &str = "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEV1B25T7iMhs4DsqH02cmsrDcaiUW6l/k/wGjd2GeMrpzBSuRRL/UyFKi2hK3Cx5ShHd52JgZUxKllqlpCJsTYw==";
const KEY_ID: &str = "test-ecdsa-v1";
const TRACEPARENT: &str = "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01";

fn future_producer() -> FutureProducer {
    ClientConfig::new()
        .set("bootstrap.servers", "localhost:9092")
        .create()
        .unwrap()
}

fn signer() -> RecordSigner {
    RecordSigner::from_pkcs8_base64(KEY_ID, PRIVATE_KEY).unwrap()
}

fn verifier() -> RecordVerifier {
    let mut verifier = RecordVerifier::new();
    let key = Box::leak(Box::new(PublicKey::active(KEY_ID, PUBLIC_KEY).unwrap()));
    verifier.add_key(key).unwrap();
    verifier
}

fn as_message<K: ToBytes + ?Sized, P: ToBytes + ?Sized>(
    record: FutureRecord<'_, K, P>,
) -> OwnedMessage {
    OwnedMessage::new(
        record.payload.map(|p| p.to_bytes().to_vec()),
        record.key.map(|k| k.to_bytes().to_vec()),
        record.topic.to_string(),
        Timestamp::CreateTime(record.timestamp.unwrap()),
        0,
        0,
        record.headers,
    )
}

fn validate(message: &OwnedMessage) -> Result<ValidSignature, VerificationError> {
    verifier().validate(OffsetDateTime::now_utc(), message)
}

fn with_traceparent(value: &str) -> OwnedHeaders {
    OwnedHeaders::new().insert(Header {
        key: TRACEPARENT_HEADER,
        value: Some(value),
    })
}

#[test]
fn signert_melding_med_traceparent_verifiseres() {
    let producer = SignedProducer::new(future_producer(), signer());
    let record = FutureRecord::to("topic")
        .key("key")
        .payload("value")
        .headers(with_traceparent(TRACEPARENT));
    let message = as_message(producer.prepare(record).unwrap());
    assert!(matches!(
        validate(&message),
        Ok(ValidSignature { key_id: KEY_ID })
    ));
}

#[test]
fn signert_melding_uten_span_faar_timestamp_og_verifiseres() {
    let producer = SignedProducer::new(future_producer(), signer());
    let before = i64::try_from(OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000)
        .expect("current time fits i64 milliseconds");
    let record = producer
        .prepare(FutureRecord::to("topic").key("key").payload("value"))
        .unwrap();
    assert!(record.timestamp.is_some_and(|t| t >= before));
    let message = as_message(record);
    assert!(
        message
            .headers()
            .unwrap()
            .iter()
            .all(|h| h.key != TRACEPARENT_HEADER)
    );
    assert!(matches!(
        validate(&message),
        Ok(ValidSignature { key_id: KEY_ID })
    ));
}

#[test]
fn tombstone_signeres_og_verifiseres() {
    let producer = SignedProducer::new(future_producer(), signer());
    let record = producer
        .prepare(FutureRecord::<str, [u8]>::to("topic").key("key"))
        .unwrap();
    let message = as_message(record);
    assert_eq!(message.payload(), None);
    assert!(matches!(
        validate(&message),
        Ok(ValidSignature { key_id: KEY_ID })
    ));
}

#[test]
fn endring_etter_signering_gir_mismatch() {
    let producer = SignedProducer::new(future_producer(), signer());
    let record = FutureRecord::to("topic")
        .key("key")
        .payload("value")
        .headers(with_traceparent(TRACEPARENT));
    let message = as_message(producer.prepare(record).unwrap());
    let timestamp = message.timestamp().to_millis().unwrap();

    let mut headers = OwnedHeaders::new();
    for header in message.headers().unwrap().iter() {
        let value = if header.key == TRACEPARENT_HEADER {
            Some("00-00000000000000000000000000000001-0000000000000001-01".as_bytes())
        } else {
            header.value
        };
        headers = headers.insert(Header {
            key: header.key,
            value,
        });
    }
    for tampered in [
        message.clone().set_payload(Some(b"tampered".to_vec())),
        message
            .clone()
            .set_timestamp(Timestamp::CreateTime(timestamp + 1)),
        message.clone().replace_headers(Some(headers)),
    ] {
        assert!(matches!(
            validate(&tampered),
            Err(VerificationError::SignatureMismatch { key_id: KEY_ID })
        ));
    }
}

struct AppendHeader;

impl RecordInterceptor for AppendHeader {
    fn intercept<'a, K, P>(&self, record: FutureRecord<'a, K, P>) -> FutureRecord<'a, K, P>
    where
        K: ToBytes + ?Sized,
        P: ToBytes + ?Sized,
    {
        let headers = record.headers.clone().unwrap_or_default().insert(Header {
            key: "x-custom",
            value: Some("verdi"),
        });
        record.headers(headers).timestamp(1)
    }
}

#[test]
fn egne_interceptorer_kjoerer_foer_signering() {
    let producer = SignedProducer::with_interceptor(future_producer(), AppendHeader, signer());
    let record = producer
        .prepare(FutureRecord::to("topic").key("key").payload("value"))
        .unwrap();
    assert_eq!(record.timestamp, Some(1));
    let message = as_message(record);
    assert!(
        message
            .headers()
            .unwrap()
            .iter()
            .any(|h| h.key == "x-custom")
    );
    assert!(matches!(
        validate(&message),
        Ok(ValidSignature { key_id: KEY_ID })
    ));
}

#[test]
fn uten_timestamp_sendes_ingenting() {
    let producer = SignedProducer::with_interceptor(future_producer(), (), signer());
    assert!(
        producer
            .prepare(FutureRecord::to("topic").key("key").payload("value"))
            .is_err()
    );
}
