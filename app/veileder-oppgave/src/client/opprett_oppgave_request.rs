use crate::domain::oppgave_type::OppgaveType;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use types::identitetsnummer::Identitetsnummer;

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpprettOppgaveRequest {
    pub aktiv_dato: String,
    pub prioritet: PrioritetV1,
    pub tema: String,
    pub oppgavetype: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub personident: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orgnr: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub samhandlernr: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tildelt_enhetsnr: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opprettet_av_enhetsnr: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub journalpost_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub behandles_av_applikasjon: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saksreferanse: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub beskrivelse: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub behandlingstema: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub behandlingstype: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frist_ferdigstillelse: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uuid: Option<String>,
}

pub fn create_oppgave_request(
    identitetsnummer: Identitetsnummer,
    oppgave_type: &OppgaveType,
) -> OpprettOppgaveRequest {
    match oppgave_type {
        OppgaveType::AvvistUnder18 => avvist_under_18(identitetsnummer),
        OppgaveType::VurderOppholdsstatus => vurder_oppholdsstatus(identitetsnummer),
    }
}

const GENERELL: &str = "GEN";

const BESKRIVELSE_AVVIST_UNDER_18: &str = r#"Personen har forsøkt å registrere seg som arbeidssøker, men er sperret fra å gjøre dette da personen er under 18 år.
For mindreårige arbeidssøkere trengs det samtykke fra begge foresatte for å kunne registrere seg.
Se "Samtykke fra foresatte til unge under 18 år - registrering som arbeidssøker, øvrige tiltak og tjenester".

Når samtykke er innhentet kan du registrere arbeidssøker via flate for manuell registrering i modia."#;

const KONTAKT_BRUKER: &str = "KONT_BRUK";

fn avvist_under_18(identitetsnummer: Identitetsnummer) -> OpprettOppgaveRequest {
    OpprettOppgaveRequest {
        personident: Some(String::from(identitetsnummer)),
        aktiv_dato: OffsetDateTime::now_utc().date().to_string(),
        prioritet: PrioritetV1::Norm,
        oppgavetype: KONTAKT_BRUKER.to_string(),
        tema: GENERELL.to_string(),
        beskrivelse: Some(BESKRIVELSE_AVVIST_UNDER_18.to_string()),
        ..Default::default()
    }
}

const BESKRIVELSE_VURDER_OPPHOLDSSTATUS: &str = r#"Vurder oppholdsstatus for EU/EØS-borger som har status utflyttet i folkeregisteret

Personen har registrert seg som arbeidssøker og har status utflyttet i folkeregisteret. Nav trenger bekreftelse på at personen har lovlig opphold i Norge. Vurder personens oppholdsstatus i henhold til gjeldende rutine. Dersom vedkommende ikke har lovlig opphold skal personens arbeidssøkerperiode avsluttes.

Se servicerutine: "EU/EØS-borgere med status utflyttet""#;
const VURDER_HENVENDELSE: &str = "VURD_HENV";

fn vurder_oppholdsstatus(identitetsnummer: Identitetsnummer) -> OpprettOppgaveRequest {
    OpprettOppgaveRequest {
        personident: Some(String::from(identitetsnummer)),
        aktiv_dato: OffsetDateTime::now_utc().date().to_string(),
        prioritet: PrioritetV1::Norm,
        oppgavetype: VURDER_HENVENDELSE.to_string(),
        tema: GENERELL.to_string(),
        beskrivelse: Some(BESKRIVELSE_VURDER_OPPHOLDSSTATUS.to_string()),
        ..Default::default()
    }
}

impl Default for OpprettOppgaveRequest {
    fn default() -> Self {
        Self {
            tema: String::new(),
            oppgavetype: String::new(),
            aktiv_dato: OffsetDateTime::now_utc().date().to_string(),
            prioritet: PrioritetV1::Norm,
            personident: None,
            orgnr: None,
            samhandlernr: None,
            tildelt_enhetsnr: None,
            opprettet_av_enhetsnr: None,
            journalpost_id: None,
            behandles_av_applikasjon: None,
            saksreferanse: None,
            beskrivelse: None,
            behandlingstema: None,
            behandlingstype: None,
            frist_ferdigstillelse: None,
            uuid: None,
        }
    }
}

#[derive(Debug, Deserialize, Serialize, PartialEq)]
pub enum PrioritetV1 {
    #[serde(rename = "HOY")]
    Hoy,
    #[serde(rename = "NORM")]
    Norm,
    #[serde(rename = "LAV")]
    Lav,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::oppgave_type::OppgaveType;

    #[test]
    fn test_avvist_under_18_request() {
        let identitetsnummer = Identitetsnummer::new("12345678901".to_string()).unwrap();
        let request = create_oppgave_request(identitetsnummer, &OppgaveType::AvvistUnder18);

        assert_eq!(request.personident, Some("12345678901".to_string()));
        assert_eq!(request.oppgavetype, KONTAKT_BRUKER);
        assert_eq!(request.tema, GENERELL);
        assert_eq!(request.prioritet, PrioritetV1::Norm);
        assert_eq!(
            request.beskrivelse,
            Some(BESKRIVELSE_AVVIST_UNDER_18.to_string())
        );
    }

    #[test]
    fn test_vurder_oppholdsstatus_request() {
        let identitetsnummer = Identitetsnummer::new("12345678902".to_string()).unwrap();
        let request = create_oppgave_request(identitetsnummer, &OppgaveType::VurderOppholdsstatus);

        assert_eq!(request.personident, Some("12345678902".to_string()));
        assert_eq!(request.oppgavetype, VURDER_HENVENDELSE);
        assert_eq!(request.tema, GENERELL);
        assert_eq!(request.prioritet, PrioritetV1::Norm);
        assert_eq!(
            request.beskrivelse,
            Some(BESKRIVELSE_VURDER_OPPHOLDSSTATUS.to_string())
        );
    }
}
