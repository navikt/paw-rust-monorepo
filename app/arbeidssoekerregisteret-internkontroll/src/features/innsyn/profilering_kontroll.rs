//! Steg 9: kontroller at hver profilering fra Kafka gjelder perioden vi
//! spurte etter, og gjør den om til JSON.
//!
//! Steg 8 sjekker at offseten stemmer. Dette steget sjekker innholdet:
//! `periodeId` i profileringen skal være lik periode-ID-en profileringen ble
//! funnet for i steg 6. Stemmer den ikke, stoppes uttrekket.

use eksterne_hendelser::profilering::Profilering;
use schema_registry_converter::async_impl::avro::AvroDecoder;
use serde_json::Value;
use types::arbeidssoekerperiode_id::ArbeidssoekerperiodeId;

use super::{
    melding::Melding,
    typer::{Offset, Partisjon},
};

#[derive(Debug, thiserror::Error)]
pub enum ProfileringKontrollFeil {
    #[error("profileringen på partisjon {partisjon}, offset {offset} er tom")]
    Tom {
        partisjon: Partisjon,
        offset: Offset,
    },
    #[error("profileringen på partisjon {partisjon}, offset {offset} kan ikke dekodes: {feil}")]
    Dekoding {
        partisjon: Partisjon,
        offset: Offset,
        feil: String,
    },
    #[error("profileringen på partisjon {partisjon}, offset {offset} gjelder en annen periode")]
    AnnenPeriode {
        partisjon: Partisjon,
        offset: Offset,
    },
}

/// Returnerer innholdet som JSON når profileringen gjelder `periode_id`.
/// `melding` er profileringen fra steg 6, og brukes bare i feilmeldinger.
pub async fn kontroller_profilering(
    avro: &AvroDecoder,
    melding: &Melding,
    periode_id: &ArbeidssoekerperiodeId,
    innhold: Option<&[u8]>,
) -> Result<Value, ProfileringKontrollFeil> {
    let (partisjon, offset) = (melding.partisjon, melding.offset);
    let dekodingsfeil = |feil: String| ProfileringKontrollFeil::Dekoding {
        partisjon,
        offset,
        feil,
    };

    let innhold = innhold.ok_or(ProfileringKontrollFeil::Tom { partisjon, offset })?;
    let dekodet = avro
        .decode(Some(innhold))
        .await
        .map_err(|feil| dekodingsfeil(feil.error))?;
    let profilering: Profilering =
        apache_avro::from_value(&dekodet.value).map_err(|feil| dekodingsfeil(feil.to_string()))?;
    if profilering.periode_id != periode_id.0 {
        return Err(ProfileringKontrollFeil::AnnenPeriode { partisjon, offset });
    }
    Value::try_from(dekodet.value).map_err(|feil| dekodingsfeil(feil.to_string()))
}
