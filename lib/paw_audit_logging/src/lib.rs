use std::{
    io::Write,
    net::{TcpStream, ToSocketAddrs},
    time::Duration,
};

use thiserror::Error;
use time::{OffsetDateTime, macros::format_description};
use types::{identitetsnummer::Identitetsnummer, nav_ident::NavIdent};

const HOST: &str = "audit.nais";
const PORT: u16 = 6514;
const TIMEOUT: Duration = Duration::from_secs(3);
const MAX_SYSLOG_BYTES: usize = 8_192;

#[derive(Clone, Copy, Debug, Default)]
pub enum AuditEvent {
    #[default]
    Access,
    Create,
    Update,
    Delete,
}

#[derive(Debug, Error)]
pub enum AuditError {
    #[error("Ugyldig applikasjonsnavn for syslog")]
    UgyldigAppnavn,
    #[error("Kunne ikke finne et gyldig hostnavn for syslog")]
    UgyldigHostnavn,
    #[error("Ugyldig maskinklokke for syslog")]
    UgyldigKlokke,
    #[error("Sporingshendelsen inneholder ugyldige tegn")]
    UgyldigMelding,
    #[error("Sporingshendelsen er for stor")]
    MeldingForStor,
    #[error("Kunne ikke koble til mottaket for sporingslogg")]
    Tilkobling,
    #[error("Kunne ikke skrive sporingshendelsen til forbindelsen")]
    Sending,
}

pub struct AuditLogger {
    appnavn: String,
    hostnavn: String,
}

impl AuditLogger {
    pub fn new(appnavn: impl Into<String>) -> Result<Self, AuditError> {
        let appnavn = appnavn.into();
        if appnavn.len() > 48 || !gyldig_syslog_navn(&appnavn) {
            return Err(AuditError::UgyldigAppnavn);
        }
        let hostnavn = std::env::var("HOSTNAME")
            .ok()
            .filter(|navn| gyldig_syslog_navn(navn))
            .or_else(|| {
                let navn = std::fs::read_to_string("/proc/sys/kernel/hostname").ok()?;
                let navn = navn.trim_end_matches('\n');
                gyldig_syslog_navn(navn).then(|| navn.to_owned())
            })
            .ok_or(AuditError::UgyldigHostnavn)?;
        Ok(Self { appnavn, hostnavn })
    }

    /// Send en tilgangshendelse. Se [`Self::audit_log_med_event`] for krav til meldingen.
    pub fn audit_log(
        &self,
        melding: &str,
        aktor_ident: &NavIdent,
        sluttbruker_ident: &Identitetsnummer,
    ) -> Result<(), AuditError> {
        self.audit_log_med_event(melding, aktor_ident, sluttbruker_ident, AuditEvent::Access)
    }

    /// Send via TCP. Kallet blokkerer og gir ingen kvittering fra ArcSight.
    /// `melding` skal ikke inneholde personopplysninger.
    pub fn audit_log_med_event(
        &self,
        melding: &str,
        aktor_ident: &NavIdent,
        sluttbruker_ident: &Identitetsnummer,
        event: AuditEvent,
    ) -> Result<(), AuditError> {
        if melding.len()
            + AsRef::<str>::as_ref(aktor_ident).len()
            + AsRef::<str>::as_ref(sluttbruker_ident).len()
            > MAX_SYSLOG_BYTES
        {
            return Err(AuditError::MeldingForStor);
        }
        let tidspunkt = OffsetDateTime::now_utc();
        let end = u128::try_from(tidspunkt.unix_timestamp_nanos())
            .map_err(|_| AuditError::UgyldigKlokke)?
            / 1_000_000;
        let cef = format_cef(
            &self.appnavn,
            melding,
            aktor_ident,
            sluttbruker_ident,
            event,
            end,
        );
        self.send_cef(&cef, tidspunkt)
    }

    fn send_cef(&self, cef: &str, tidspunkt: OffsetDateTime) -> Result<(), AuditError> {
        let frame = syslog_frame(&self.hostnavn, &self.appnavn, tidspunkt, cef)?;
        let mut socket = (HOST, PORT)
            .to_socket_addrs()
            .map_err(|_| AuditError::Tilkobling)?
            .find_map(|addr| TcpStream::connect_timeout(&addr, TIMEOUT).ok())
            .ok_or(AuditError::Tilkobling)?;
        socket
            .set_write_timeout(Some(TIMEOUT))
            .map_err(|_| AuditError::Tilkobling)?;
        socket
            .write_all(frame.as_bytes())
            .map_err(|_| AuditError::Sending)?;
        socket.flush().map_err(|_| AuditError::Sending)
    }
}

fn gyldig_syslog_navn(navn: &str) -> bool {
    !navn.is_empty()
        && navn
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_'))
}

fn format_cef(
    appnavn: &str,
    melding: &str,
    aktor: &NavIdent,
    sluttbruker: &Identitetsnummer,
    event: AuditEvent,
    end: u128,
) -> String {
    let appnavn = appnavn.replace('\\', "\\\\").replace('|', "\\|");
    let event = match event {
        AuditEvent::Access => "access",
        AuditEvent::Create => "create",
        AuditEvent::Update => "update",
        AuditEvent::Delete => "delete",
    };
    let escape = |s: &str| {
        s.replace('\\', "\\\\")
            .replace('=', "\\=")
            .replace('\r', "\\r")
            .replace('\n', "\\n")
    };
    format!(
        "CEF:0|{appnavn}|AuditLogger|1.0|audit:{event}|Sporingslogg|INFO|suid={} duid={} end={end} msg={}",
        escape(aktor.as_ref()),
        escape(sluttbruker.as_ref()),
        escape(melding)
    )
}

fn syslog_frame(
    hostnavn: &str,
    appnavn: &str,
    tidspunkt: OffsetDateTime,
    cef: &str,
) -> Result<String, AuditError> {
    if cef.contains(['\r', '\n', '\0']) {
        return Err(AuditError::UgyldigMelding);
    }
    let timestamp = tidspunkt
        .format(format_description!(
            "[month repr:short] [day padding:space] [hour]:[minute]:[second]"
        ))
        .map_err(|_| AuditError::UgyldigKlokke)?;
    let message = format!("<14>{timestamp} {hostnavn} {appnavn}: {cef}\n");
    if message.len() > MAX_SYSLOG_BYTES {
        return Err(AuditError::MeldingForStor);
    }
    Ok(message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formaterer_kotlin_hendelse() {
        let aktor = NavIdent::new("Z000000".to_owned());
        let sluttbruker = Identitetsnummer::new("00000000000".to_owned()).unwrap();
        let cef = format_cef(
            "paw|poc",
            "Lest \\sti=x\n",
            &aktor,
            &sluttbruker,
            AuditEvent::Access,
            42,
        );
        assert_eq!(
            cef,
            r"CEF:0|paw\|poc|AuditLogger|1.0|audit:access|Sporingslogg|INFO|suid=Z000000 duid=00000000000 end=42 msg=Lest \\sti\=x\n"
        );
    }

    #[test]
    fn rammer_inn_syslog_som_java() {
        assert_eq!(
            syslog_frame(
                "pod",
                "paw",
                time::macros::datetime!(2026-01-02 03:04:05 UTC),
                "CEF:0|paw|AuditLogger|1.0|audit:access|Sporingslogg|INFO|msg=Lest ø"
            )
            .unwrap(),
            "<14>Jan  2 03:04:05 pod paw: CEF:0|paw|AuditLogger|1.0|audit:access|Sporingslogg|INFO|msg=Lest ø\n"
        );
    }

    #[test]
    fn avviser_for_stor_syslog_melding() {
        assert!(matches!(
            syslog_frame(
                "pod",
                "paw",
                OffsetDateTime::UNIX_EPOCH,
                &"x".repeat(MAX_SYSLOG_BYTES)
            ),
            Err(AuditError::MeldingForStor)
        ));
    }

    #[test]
    fn avviser_ra_kontrolltegn_i_syslog() {
        for cef in ["msg=x\r", "msg=x\n", "msg=x\0"] {
            assert!(matches!(
                syslog_frame("pod", "paw", OffsetDateTime::UNIX_EPOCH, cef),
                Err(AuditError::UgyldigMelding)
            ));
        }
    }
}
