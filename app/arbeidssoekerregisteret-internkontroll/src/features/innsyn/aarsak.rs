//! Årsaken til et uttrekk, oppgitt av den som tar det ut. Står i
//! sporingsloggen som «Uttrekk av data: <årsak>», så uttrekket kan knyttes til
//! en Jira-sak, et saksnummer eller en innsynsbegjæring.
//!
//! Sporingsloggen skal ikke inneholde personopplysninger i meldingsfeltet.
//! Identitetsnummeret står i et eget felt. Årsaker som ser ut til å inneholde
//! et identitetsnummer (11 sifre på rad) avvises derfor.

/// Lengste tillatte årsak, i tegn.
pub const MAKS_TEGN: usize = 200;

const PREFIKS: &str = "Uttrekk av data: ";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Aarsak(String);

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AarsakFeil {
    #[error("Du må oppgi en årsak.")]
    Tom,
    #[error("Årsaken kan ha høyst {MAKS_TEGN} tegn.")]
    ForLang,
    #[error("Årsaken kan ikke inneholde linjeskift eller andre kontrolltegn.")]
    Kontrolltegn,
    #[error(
        "Årsaken ser ut til å inneholde et identitetsnummer. Oppgi saksnummer eller Jira-sak i stedet."
    )]
    Identitetsnummer,
}

impl Aarsak {
    /// Fjerner mellomrom i starten og slutten.
    pub fn new(verdi: &str) -> Result<Self, AarsakFeil> {
        let verdi = verdi.trim();
        if verdi.is_empty() {
            return Err(AarsakFeil::Tom);
        }
        if verdi.chars().count() > MAKS_TEGN {
            return Err(AarsakFeil::ForLang);
        }
        if verdi.chars().any(char::is_control) {
            return Err(AarsakFeil::Kontrolltegn);
        }
        if har_elleve_sifre_paa_rad(verdi) {
            return Err(AarsakFeil::Identitetsnummer);
        }
        Ok(Self(verdi.to_string()))
    }

    /// Meldingen som skrives til sporingsloggen.
    pub fn sporingsmelding(&self) -> String {
        format!("{PREFIKS}{}", self.0)
    }
}

fn har_elleve_sifre_paa_rad(verdi: &str) -> bool {
    let mut paa_rad = 0;
    for tegn in verdi.chars() {
        if tegn.is_ascii_digit() {
            paa_rad += 1;
            if paa_rad >= 11 {
                return true;
            }
        } else {
            paa_rad = 0;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gyldig_aarsak_faar_prefiks() {
        let aarsak = Aarsak::new("  PAW-1234 innsynsbegjæring  ").unwrap();
        assert_eq!(
            aarsak.sporingsmelding(),
            "Uttrekk av data: PAW-1234 innsynsbegjæring"
        );
    }

    #[test]
    fn tom_aarsak_avvises() {
        assert_eq!(Aarsak::new(""), Err(AarsakFeil::Tom));
        assert_eq!(Aarsak::new("   "), Err(AarsakFeil::Tom));
    }

    #[test]
    fn for_lang_aarsak_avvises() {
        assert!(Aarsak::new(&"æ".repeat(MAKS_TEGN)).is_ok());
        assert_eq!(
            Aarsak::new(&"æ".repeat(MAKS_TEGN + 1)),
            Err(AarsakFeil::ForLang)
        );
    }

    #[test]
    fn kontrolltegn_avvises() {
        assert_eq!(
            Aarsak::new("PAW-1\nfalsk linje"),
            Err(AarsakFeil::Kontrolltegn)
        );
        assert_eq!(Aarsak::new("PAW-1\ttab"), Err(AarsakFeil::Kontrolltegn));
    }

    #[test]
    fn elleve_sifre_paa_rad_avvises() {
        assert_eq!(
            Aarsak::new("Innsyn for 12345678901"),
            Err(AarsakFeil::Identitetsnummer)
        );
        assert!(Aarsak::new("Sak 2024/1234567890").is_ok());
        assert!(Aarsak::new("123456 78901").is_ok());
    }
}
