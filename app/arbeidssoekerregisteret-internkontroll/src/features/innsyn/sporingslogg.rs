//! Sporingslogg (audit-logg) for innsynsuttrekk. Hvert uttrekk logges med
//! NAV-identen til den som tar det ut og identitetsnummeret det gjelder, før
//! noe hentes. Feiler loggingen, stoppes uttrekket.
//!
//! [`fra_miljo`] lager sporingsloggen. Hvilken som kompileres inn, avgjøres av
//! featuren `local`: vanlige bygg sender til `audit.nais` ([`nais`]), lokale
//! bygg logger bare en advarsel ([`lokal`]). Den lokale varianten finnes ikke
//! i prod-binæren.

use std::sync::Arc;

use types::{identitetsnummer::Identitetsnummer, nav_ident::NavIdent};

#[cfg(feature = "local")]
pub use lokal::fra_miljo;
#[cfg(not(feature = "local"))]
pub use nais::fra_miljo;

pub trait Sporingslogg: Send + Sync + 'static {
    /// Blokkerer. Kalles via [`logg`]. `melding` skal ikke inneholde
    /// personopplysninger; se [`super::aarsak`].
    fn logg_blokkerende(
        &self,
        melding: &str,
        aktor: &NavIdent,
        sluttbruker: &Identitetsnummer,
    ) -> Result<(), String>;
}

#[derive(Debug, thiserror::Error)]
#[error("sporingslogging feilet: {0}")]
pub struct SporingsloggFeil(String);

/// Skriver til sporingsloggen uten å blokkere async-tråden.
pub async fn logg(
    sporingslogg: Arc<dyn Sporingslogg>,
    melding: String,
    aktor: NavIdent,
    sluttbruker: Identitetsnummer,
) -> Result<(), SporingsloggFeil> {
    tokio::task::spawn_blocking(move || {
        sporingslogg.logg_blokkerende(&melding, &aktor, &sluttbruker)
    })
    .await
    .map_err(|feil| SporingsloggFeil(feil.to_string()))?
    .map_err(SporingsloggFeil)
}

/// Sporingslogg mot `audit.nais`, for alle bygg uten `local`.
#[cfg(not(feature = "local"))]
mod nais {
    use std::sync::Arc;

    use paw_audit_logging::{AuditEvent, AuditLogger};
    use types::{identitetsnummer::Identitetsnummer, nav_ident::NavIdent};

    use super::Sporingslogg;

    const APPNAVN: &str = "arbeidssoekerregisteret-internkontroll";

    impl Sporingslogg for AuditLogger {
        fn logg_blokkerende(
            &self,
            melding: &str,
            aktor: &NavIdent,
            sluttbruker: &Identitetsnummer,
        ) -> Result<(), String> {
            self.audit_log_med_event(melding, aktor, sluttbruker, AuditEvent::Access)
                .map_err(|feil| feil.to_string())
        }
    }

    /// Brukes når loggeren ikke kunne lages ved oppstart. Alle uttrekk stoppes.
    struct IkkeTilgjengelig(String);

    impl Sporingslogg for IkkeTilgjengelig {
        fn logg_blokkerende(
            &self,
            _: &str,
            _: &NavIdent,
            _: &Identitetsnummer,
        ) -> Result<(), String> {
            Err(format!("sporingsloggen er ikke satt opp: {}", self.0))
        }
    }

    /// Feiler oppsettet, starter appen likevel, men alle innsynsuttrekk
    /// stoppes til feilen er rettet.
    pub fn fra_miljo() -> Arc<dyn Sporingslogg> {
        let appnavn = std::env::var("NAIS_APP_NAME").unwrap_or_else(|_| APPNAVN.to_owned());
        match AuditLogger::new(appnavn) {
            Ok(logger) => Arc::new(logger),
            Err(feil) => {
                tracing::error!(
                    %feil,
                    "Kunne ikke sette opp sporingslogg, innsynsuttrekk er stengt"
                );
                Arc::new(IkkeTilgjengelig(feil.to_string()))
            }
        }
    }
}

/// Sporingslogg for lokale bygg, der det ikke finnes noe mottak.
#[cfg(feature = "local")]
mod lokal {
    use std::sync::Arc;

    use types::{identitetsnummer::Identitetsnummer, nav_ident::NavIdent};

    use super::Sporingslogg;

    struct Lokal;

    impl Sporingslogg for Lokal {
        fn logg_blokkerende(
            &self,
            melding: &str,
            _: &NavIdent,
            _: &Identitetsnummer,
        ) -> Result<(), String> {
            tracing::warn!(melding, "Lokal sporingslogg: hendelsen sendes ikke");
            Ok(())
        }
    }

    pub fn fra_miljo() -> Arc<dyn Sporingslogg> {
        Arc::new(Lokal)
    }
}
