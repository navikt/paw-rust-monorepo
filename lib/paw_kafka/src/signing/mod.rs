//! Kotlin-compatible P-256/SHA-256 Kafka record signing and observational validation.
//! Validation never filters Kafka records. Warnings go only to private Team Logs.

use thiserror::Error;
use time::OffsetDateTime;

mod key_catalog;
mod key_catalog_tools;
mod signer;
mod verifier;
mod warning;
mod wire;

pub use key_catalog_tools::PublicKey;
pub use signer::{RecordSigner, SigningEnvironment, strip_signing_headers};
pub use verifier::{RecordVerifier, ValidSignature};

pub const SIGNATURE_HEADER: &str = "x-paw-signature";
pub const SIGNING_KEY_ID_HEADER: &str = "x-paw-signing-key-id";
const TRACEPARENT_HEADER: &str = "traceparent";
const LOGGER_NAME: &str = "team-logs-logger";

#[derive(Debug, Error)]
pub enum KeyError {
    #[error("Malformed key")]
    MalformedKey,
    #[error("unknown key id: {key_id}")]
    UnknownKeyId { key_id: String },
    #[error(
        "signing key no longer valid after {}, revocation recorded at {}, reference time {}",
        display_utc(.not_valid_after),
        display_utc(.recorded_revocation),
        display_utc(.reference_time)
    )]
    KeyRevoked {
        key_id: &'static str,
        not_valid_after: OffsetDateTime,
        recorded_revocation: OffsetDateTime,
        reference_time: OffsetDateTime,
    },
    #[error("invalid revocation date time: {provided_time_as_string}")]
    InvalidRevocationDateTime { provided_time_as_string: String },
    #[error("failed to read key from storage")]
    IO(#[from] std::io::Error),
    #[error("duplicate key id: {key_id}")]
    DuplicateKeyId { key_id: &'static str },
}

/// Startup errors for the signer. Messages contain key ids and file names, never key material.
#[derive(Debug, Error)]
pub enum SignerSetupError {
    #[error("failed to read signing secret file {file}")]
    ReadSecret {
        file: &'static str,
        #[source]
        source: std::io::Error,
    },
    #[error("invalid signing key: {0}")]
    Key(#[from] KeyError),
    #[error("unknown signing environment: {value}")]
    UnknownEnvironment { value: String },
    #[error("signing key id {key_id} is not allowed in environment {environment:?}")]
    WrongEnvironment {
        key_id: String,
        environment: SigningEnvironment,
    },
    #[error("signing key id {key_id} is not in the key catalog")]
    NotInCatalog { key_id: String },
    #[error("signing key id {key_id} is revoked in the key catalog")]
    NotActive { key_id: String },
    #[error("private signing key does not match the public key registered for {key_id}")]
    KeyMismatch { key_id: String },
}

/// Formats like the previous Chrono `Display`, e.g. `2026-10-01 12:30:00 UTC`.
fn display_utc(value: &OffsetDateTime) -> String {
    let rfc3339 = types::time::format_rfc3339(*value);
    let without_zone = rfc3339.strip_suffix('Z').unwrap_or(&rfc3339);
    format!("{} UTC", without_zone.replacen('T', " ", 1))
}

#[derive(Debug, Error)]
pub enum PayloadError {
    #[error("to many bytes")]
    ToManyBytes,
    #[error("payload timestamp is missing")]
    TimestampMissing,
}

#[derive(Debug, Error)]
pub enum SignError {
    #[error("payload error: {0}")]
    Payload(#[from] PayloadError),
}

#[derive(Debug, Error)]
pub enum VerificationError {
    #[error("signature is malformed (key {key_id})")]
    MalformedSignature { key_id: &'static str },
    #[error("signature verification failed: cryptographic mismatch (key {key_id})")]
    SignatureMismatch { key_id: &'static str },
    #[error("signature header is missing")]
    NoSignaturePresent,
    #[error("signing key id header is missing")]
    NoKeyIdPresent,
    #[error("key error: {0}")]
    Key(#[from] KeyError),
    #[error("key id is malformed")]
    MalformedKeyId,
    #[error("payload error for key {key_id}: {error}")]
    Payload {
        key_id: &'static str,
        #[source]
        error: PayloadError,
    },
}
