//! Steg 9: kontroller at hver profilering fra Kafka gjelder perioden vi
//! spurte etter, og gjør den om til JSON.
//!
//! Steg 8 sjekker at offseten stemmer. Dette steget sjekker innholdet:
//! `periodeId` i profileringen skal være lik periode-ID-en profileringen ble
//! funnet for i steg 6. Stemmer den ikke, stoppes uttrekket.

use eksterne_hendelser::profilering::Profilering;
use schema_registry_converter::async_impl::avro::AvroDecoder;
use schema_registry_converter::schema_registry_common::{BytesResult, get_bytes_result};
use serde_json::Value;
use types::arbeidssoekerperiode_id::ArbeidssoekerperiodeId;

use crate::features::innlesing::metadata::record_metadata_id::RecordMetadataId;

use super::{
    json::er_avro_payloadfeil,
    melding::Melding,
    typer::{Offset, Partisjon},
};

#[derive(Debug, thiserror::Error)]
pub enum ProfileringKontrollFeil {
    #[error("profilering {0} kan ikke leses")]
    Ulesbar(RecordMetadataId),
    #[error("feil ved avlesing av Avro-skjema")]
    SchemaRegistry,
    #[error("profileringen på partisjon {partisjon}, offset {offset} gjelder en annen periode")]
    AnnenPeriode {
        partisjon: Partisjon,
        offset: Offset,
    },
}

/// Returnerer innholdet som JSON når profileringen gjelder `periode_id`.
/// Tombstones utelates. Uleselig innhold stopper uttrekket med meldingens ID.
pub async fn kontroller_profilering(
    avro: &AvroDecoder,
    melding: &Melding,
    periode_id: &ArbeidssoekerperiodeId,
    innhold: Option<&[u8]>,
) -> Result<Option<Value>, ProfileringKontrollFeil> {
    let (partisjon, offset) = (melding.partisjon, melding.offset);
    let Some(innhold) = innhold else {
        return Ok(None);
    };
    if !matches!(get_bytes_result(Some(innhold)), BytesResult::Valid(..)) {
        return Err(ProfileringKontrollFeil::Ulesbar(melding.id));
    }
    let dekodet = match avro.decode(Some(innhold)).await {
        Ok(dekodet) => dekodet,
        Err(feil) if er_avro_payloadfeil(&feil) => {
            return Err(ProfileringKontrollFeil::Ulesbar(melding.id));
        }
        Err(_) => return Err(ProfileringKontrollFeil::SchemaRegistry),
    };
    let profilering: Profilering = apache_avro::from_value(&dekodet.value)
        .map_err(|_| ProfileringKontrollFeil::Ulesbar(melding.id))?;
    if profilering.periode_id != periode_id.0 {
        return Err(ProfileringKontrollFeil::AnnenPeriode { partisjon, offset });
    }
    Value::try_from(dekodet.value)
        .map(Some)
        .map_err(|_| ProfileringKontrollFeil::Ulesbar(melding.id))
}
