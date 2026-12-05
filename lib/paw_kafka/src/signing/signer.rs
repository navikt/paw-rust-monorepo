use std::fmt;
use std::fs;
use std::path::Path;
use std::str::FromStr;

use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use p256::SecretKey;
use p256::ecdsa::{Signature, SigningKey, signature::Signer};
use p256::pkcs8::DecodePrivateKey;
use rdkafka::{
    message::{Header, Headers, OwnedHeaders, ToBytes},
    producer::FutureRecord,
};

use zeroize::Zeroizing;

use crate::signing::key_catalog::get_embedded_keys;
use crate::signing::key_catalog_tools::PublicKey;
use crate::signing::wire::signature_payload_from_furture_record;
use crate::signing::{KeyError, SignError, SignerSetupError};

use super::{SIGNATURE_HEADER, SIGNING_KEY_ID_HEADER};

const KEY_ID_FILE: &str = "PAW_SIGNING_KEY_ID";
const PRIVATE_KEY_FILE: &str = "PAW_SIGNING_PRIVATE_KEY_PKCS8_BASE64";

/// Where the signer runs. Decides which key ids are allowed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SigningEnvironment {
    Local,
    Dev,
    Prod,
}

impl FromStr for SigningEnvironment {
    type Err = SignerSetupError;

    /// Accepts `local` or a Nais cluster name such as `dev-gcp` or `prod-gcp`.
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "local" => Ok(Self::Local),
            cluster if cluster.starts_with("dev-") => Ok(Self::Dev),
            cluster if cluster.starts_with("prod-") => Ok(Self::Prod),
            other => Err(SignerSetupError::UnknownEnvironment {
                value: other.to_string(),
            }),
        }
    }
}

/// Keys are read once at startup; the private key is never logged or embedded in the crate.
pub struct RecordSigner {
    key_id: String,
    key: SigningKey,
}

impl fmt::Debug for RecordSigner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RecordSigner")
            .field("key_id", &self.key_id)
            .finish_non_exhaustive()
    }
}

impl RecordSigner {
    /// Parses a Base64 PKCS#8 DER private key from a mounted secret.
    pub fn from_pkcs8_base64(key_id: impl Into<String>, encoded: &str) -> Result<Self, KeyError> {
        let key_id = key_id.into();
        let der = decode_private_key(encoded)?;
        let secret = SecretKey::from_pkcs8_der(&der).map_err(|_| KeyError::MalformedKey)?;
        Ok(Self {
            key_id,
            key: SigningKey::from(secret),
        })
    }

    /// Reads `PAW_SIGNING_PRIVATE_KEY_PKCS8_BASE64` and `PAW_SIGNING_KEY_ID`
    /// from files in the Nais-mounted secret directory.
    pub fn from_secret_dir(dir: &Path) -> Result<Self, KeyError> {
        let key_id = fs::read_to_string(dir.join(KEY_ID_FILE)).map_err(KeyError::IO)?;
        let private_key =
            Zeroizing::new(fs::read_to_string(dir.join(PRIVATE_KEY_FILE)).map_err(KeyError::IO)?);
        Self::from_pkcs8_base64(key_id.trim(), private_key.trim())
    }

    /// Like [`Self::from_secret_dir`], but fails unless the key id is allowed in
    /// `environment` and, outside `Local`, the private key matches the active public
    /// key registered for the key id in the embedded catalog.
    pub fn from_secret_dir_checked(
        dir: &Path,
        environment: SigningEnvironment,
    ) -> Result<Self, SignerSetupError> {
        let read = |file: &'static str| {
            fs::read_to_string(dir.join(file))
                .map(Zeroizing::new)
                .map_err(|source| SignerSetupError::ReadSecret { file, source })
        };
        let key_id = read(KEY_ID_FILE)?;
        let private_key = read(PRIVATE_KEY_FILE)?;
        let signer = Self::from_pkcs8_base64(key_id.trim(), private_key.trim())?;
        signer.check_against(get_embedded_keys(), environment)?;
        Ok(signer)
    }

    pub fn key_id(&self) -> &str {
        &self.key_id
    }

    fn check_against(
        &self,
        catalog: &[PublicKey],
        environment: SigningEnvironment,
    ) -> Result<(), SignerSetupError> {
        let key_id = self.key_id.as_str();
        let registered = catalog.iter().find(|key| key.id() == key_id);
        let allowed = match environment {
            SigningEnvironment::Local => {
                registered.is_none() && !key_id.starts_with("dev-") && !key_id.starts_with("prod-")
            }
            SigningEnvironment::Dev => key_id.starts_with("dev-"),
            SigningEnvironment::Prod => key_id.starts_with("prod-"),
        };
        if !allowed {
            return Err(SignerSetupError::WrongEnvironment {
                key_id: key_id.to_string(),
                environment,
            });
        }
        if environment == SigningEnvironment::Local {
            return Ok(());
        }
        let Some(registered) = registered else {
            return Err(SignerSetupError::NotInCatalog {
                key_id: key_id.to_string(),
            });
        };
        let PublicKey::Active { encoded, .. } = registered else {
            return Err(SignerSetupError::NotActive {
                key_id: key_id.to_string(),
            });
        };
        if encoded != self.key.verifying_key() {
            return Err(SignerSetupError::KeyMismatch {
                key_id: key_id.to_string(),
            });
        }
        Ok(())
    }

    pub fn sign_record<'a, K: ToBytes + ?Sized, P: ToBytes + ?Sized>(
        &self,
        record: FutureRecord<'a, K, P>,
    ) -> Result<FutureRecord<'a, K, P>, SignError> {
        let data_to_sign = signature_payload_from_furture_record(&record)?;
        let signature: Signature = self.key.sign(&data_to_sign);
        let headers = strip_signing_headers(record.headers.as_ref())
            .insert(Header {
                key: SIGNATURE_HEADER,
                value: Some(URL_SAFE_NO_PAD.encode(signature.to_der()).as_bytes()),
            })
            .insert(Header {
                key: SIGNING_KEY_ID_HEADER,
                value: Some(self.key_id.as_bytes()),
            });
        Ok(record.headers(headers))
    }
}

fn decode_private_key(input: &str) -> Result<Zeroizing<Vec<u8>>, KeyError> {
    // Kotlin accepts PEM wrappers, whitespace, and either Base64 alphabet.
    let cleaned: Zeroizing<String> = input
        .lines()
        .filter(|line| !line.trim_start().starts_with("-----"))
        .flat_map(str::chars)
        .filter(|c| c.is_ascii_alphanumeric() || *c == '+' || *c == '/' || *c == '-' || *c == '_')
        .map(|c| match c {
            '-' => '+',
            '_' => '/',
            other => other,
        })
        .collect::<String>()
        .into();
    let mut padded = Zeroizing::new(String::with_capacity(cleaned.len() + 3));
    padded.push_str(&cleaned);
    padded.extend(std::iter::repeat_n('=', (4 - cleaned.len() % 4) % 4));
    STANDARD
        .decode(padded.as_bytes())
        .map(Zeroizing::new)
        .map_err(|_| KeyError::MalformedKey)
}

/// Copies headers in order, excluding prior signatures when forwarding a record.
pub fn strip_signing_headers(headers: Option<&OwnedHeaders>) -> OwnedHeaders {
    let mut result = OwnedHeaders::new();
    if let Some(headers) = headers {
        for header in headers.iter() {
            if header.key != SIGNATURE_HEADER && header.key != SIGNING_KEY_ID_HEADER {
                result = result.insert(Header {
                    key: header.key,
                    value: header.value,
                });
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    // Deliberately non-production keypair, the same as in tests/compatibility.rs.
    const PRIVATE_KEY: &str = "MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgTcHjbk5UsMgesz27gQae18+ywlN7oD/8r8M0VT4eXD6hRANCAARXUHblPuIyGzgOyofTZyaysNxqJRbqX+T/AaN3YZ4yunMFK5FEv9TIUqLaErcLHlKEd3nYmBlTEqWWqWkImxNj";
    const PUBLIC_KEY: &str = "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEV1B25T7iMhs4DsqH02cmsrDcaiUW6l/k/wGjd2GeMrpzBSuRRL/UyFKi2hK3Cx5ShHd52JgZUxKllqlpCJsTYw==";
    const OTHER_PUBLIC_KEY: &str =
        include_str!("../../public-keys/dev-paw-tiltak-kafka-adapter-ecdsa-v1.pub.b64");

    fn signer(key_id: &str) -> RecordSigner {
        RecordSigner::from_pkcs8_base64(key_id, PRIVATE_KEY).unwrap()
    }

    fn catalog(key: PublicKey) -> Vec<PublicKey> {
        vec![key]
    }

    #[test]
    fn debug_viser_bare_key_id() {
        assert_eq!(
            format!("{:?}", signer("dev-test-ecdsa-v1")),
            r#"RecordSigner { key_id: "dev-test-ecdsa-v1", .. }"#
        );
    }

    #[test]
    fn miljoe_fra_cluster_navn() {
        assert_eq!(
            "local".parse::<SigningEnvironment>().unwrap(),
            SigningEnvironment::Local
        );
        assert_eq!(
            "dev-gcp".parse::<SigningEnvironment>().unwrap(),
            SigningEnvironment::Dev
        );
        assert_eq!(
            "prod-gcp".parse::<SigningEnvironment>().unwrap(),
            SigningEnvironment::Prod
        );
        assert!(matches!(
            "".parse::<SigningEnvironment>(),
            Err(SignerSetupError::UnknownEnvironment { .. })
        ));
    }

    #[test]
    fn noekkel_som_matcher_katalogen_godtas() {
        let catalog = catalog(PublicKey::active("dev-test-ecdsa-v1", PUBLIC_KEY).unwrap());
        assert!(
            signer("dev-test-ecdsa-v1")
                .check_against(&catalog, SigningEnvironment::Dev)
                .is_ok()
        );
    }

    #[test]
    fn privat_noekkel_som_ikke_matcher_avvises() {
        let catalog = catalog(PublicKey::active("dev-test-ecdsa-v1", OTHER_PUBLIC_KEY).unwrap());
        assert!(matches!(
            signer("dev-test-ecdsa-v1").check_against(&catalog, SigningEnvironment::Dev),
            Err(SignerSetupError::KeyMismatch { .. })
        ));
    }

    #[test]
    fn ukjent_key_id_avvises() {
        let catalog = catalog(PublicKey::active("dev-annen-ecdsa-v1", PUBLIC_KEY).unwrap());
        assert!(matches!(
            signer("dev-test-ecdsa-v1").check_against(&catalog, SigningEnvironment::Dev),
            Err(SignerSetupError::NotInCatalog { .. })
        ));
    }

    #[test]
    fn tilbakekalt_noekkel_avvises() {
        let catalog = catalog(
            PublicKey::revoked(
                "dev-test-ecdsa-v1",
                PUBLIC_KEY,
                "2026-10-01T12:30:00Z",
                "2026-10-01T12:30:00Z",
            )
            .unwrap(),
        );
        assert!(matches!(
            signer("dev-test-ecdsa-v1").check_against(&catalog, SigningEnvironment::Dev),
            Err(SignerSetupError::NotActive { .. })
        ));
    }

    #[test]
    fn key_id_maa_passe_med_miljoe() {
        let catalog = catalog(PublicKey::active("dev-test-ecdsa-v1", PUBLIC_KEY).unwrap());
        for (key_id, environment) in [
            ("dev-test-ecdsa-v1", SigningEnvironment::Prod),
            ("prod-test-ecdsa-v1", SigningEnvironment::Dev),
            ("dev-test-ecdsa-v1", SigningEnvironment::Local),
            ("prod-test-ecdsa-v1", SigningEnvironment::Local),
        ] {
            assert!(matches!(
                signer(key_id).check_against(&catalog, environment),
                Err(SignerSetupError::WrongEnvironment { .. })
            ));
        }
    }

    #[test]
    fn lokalt_godtas_bare_noekler_utenfor_katalogen() {
        let catalog = catalog(PublicKey::active("test-ecdsa-v1", PUBLIC_KEY).unwrap());
        assert!(
            signer("local-test-ecdsa-v1")
                .check_against(&catalog, SigningEnvironment::Local)
                .is_ok()
        );
        assert!(matches!(
            signer("test-ecdsa-v1").check_against(&catalog, SigningEnvironment::Local),
            Err(SignerSetupError::WrongEnvironment { .. })
        ));
    }

    #[test]
    fn manglende_secret_gir_feil_med_filnavn() {
        let dir = std::env::temp_dir().join(format!("paw-signing-tom-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let result = RecordSigner::from_secret_dir_checked(&dir, SigningEnvironment::Dev);
        fs::remove_dir_all(&dir).unwrap();
        assert!(matches!(
            result,
            Err(SignerSetupError::ReadSecret {
                file: KEY_ID_FILE,
                ..
            })
        ));
    }

    #[test]
    fn secret_dir_med_gyldig_lokal_noekkel_leses() {
        let dir = std::env::temp_dir().join(format!("paw-signing-lokal-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(KEY_ID_FILE), "local-test-ecdsa-v1\n").unwrap();
        fs::write(dir.join(PRIVATE_KEY_FILE), format!("{PRIVATE_KEY}\n")).unwrap();
        let result = RecordSigner::from_secret_dir_checked(&dir, SigningEnvironment::Local);
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(result.unwrap().key_id(), "local-test-ecdsa-v1");
    }
}
