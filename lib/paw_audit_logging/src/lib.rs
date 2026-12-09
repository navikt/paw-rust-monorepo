use std::{
    io::Write,
    net::{TcpStream, ToSocketAddrs},
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned, pki_types::ServerName};
use thiserror::Error;

const HOST: &str = "audit.nais";
const PORT: u16 = 6514;
const TIMEOUT: Duration = Duration::from_secs(3);
const MAX_SYSLOG_BYTES: usize = 8_192;

/// Identiteten til den som leser, ikke PDLs `aktorId`.
#[derive(Clone, Copy)]
pub struct AktorIdent<'a>(pub &'a str);

#[derive(Clone, Copy)]
pub struct SluttbrukerIdent<'a>(&'a str);

impl<'a> SluttbrukerIdent<'a> {
    pub fn new(ident: &'a str) -> Result<Self, AuditError> {
        if ident.len() != 11 || !ident.bytes().all(|b| b.is_ascii_digit()) {
            return Err(AuditError::UgyldigSluttbrukerIdent);
        }
        Ok(Self(ident))
    }
}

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
    #[error("Sluttbrukerident må ha 11 sifre")]
    UgyldigSluttbrukerIdent,
    #[error("Maskinklokken er før Unix-epoken")]
    UgyldigKlokke,
    #[error("Sporingshendelsen er for stor")]
    MeldingForStor,
    #[error("Kunne ikke koble til mottaket for sporingslogg")]
    Tilkobling,
    #[error("Kunne ikke opprette en verifisert TLS-forbindelse til mottaket for sporingslogg")]
    Tls,
    #[error("Kunne ikke skrive sporingshendelsen til forbindelsen")]
    Sending,
}

pub struct AuditLogger {
    appnavn: String,
    tls: Arc<ClientConfig>,
}

impl AuditLogger {
    pub fn new(
        appnavn: impl Into<String>,
        rotsertifikater: RootCertStore,
    ) -> Result<Self, AuditError> {
        let appnavn = appnavn.into();
        if appnavn.is_empty()
            || appnavn.len() > 48
            || !appnavn.bytes().all(|b| b.is_ascii_graphic())
        {
            return Err(AuditError::UgyldigAppnavn);
        }
        let tls = ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::aws_lc_rs::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .map_err(|_| AuditError::Tls)?
        .with_root_certificates(rotsertifikater)
        .with_no_client_auth();
        Ok(Self {
            appnavn,
            tls: Arc::new(tls),
        })
    }

    /// Send en tilgangshendelse. Se [`Self::audit_log_med_event`] for vilkår.
    pub fn audit_log(
        &self,
        melding: &str,
        aktor_ident: AktorIdent<'_>,
        sluttbruker_ident: SluttbrukerIdent<'_>,
    ) -> Result<(), AuditError> {
        self.audit_log_med_event(melding, aktor_ident, sluttbruker_ident, AuditEvent::Access)
    }

    /// Skriv en hendelse til TLS-forbindelsen. Kallet blokkerer og gir ingen kvittering fra ArcSight.
    /// `melding` skal ikke inneholde personopplysninger.
    pub fn audit_log_med_event(
        &self,
        melding: &str,
        aktor_ident: AktorIdent<'_>,
        sluttbruker_ident: SluttbrukerIdent<'_>,
        event: AuditEvent,
    ) -> Result<(), AuditError> {
        if melding.len() + aktor_ident.0.len() + sluttbruker_ident.0.len() > MAX_SYSLOG_BYTES {
            return Err(AuditError::MeldingForStor);
        }
        let end = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| AuditError::UgyldigKlokke)?
            .as_millis();
        let cef = format_cef(
            &self.appnavn,
            melding,
            aktor_ident,
            sluttbruker_ident,
            event,
            end,
        );
        self.send_cef(&cef)
    }

    fn send_cef(&self, cef: &str) -> Result<(), AuditError> {
        let frame = syslog_frame(&self.appnavn, cef)?;
        let mut socket = (HOST, PORT)
            .to_socket_addrs()
            .map_err(|_| AuditError::Tilkobling)?
            .find_map(|addr| TcpStream::connect_timeout(&addr, TIMEOUT).ok())
            .ok_or(AuditError::Tilkobling)?;
        socket
            .set_read_timeout(Some(TIMEOUT))
            .map_err(|_| AuditError::Tilkobling)?;
        socket
            .set_write_timeout(Some(TIMEOUT))
            .map_err(|_| AuditError::Tilkobling)?;
        let host = ServerName::try_from(HOST).map_err(|_| AuditError::Tls)?;
        let mut tls = ClientConnection::new(self.tls.clone(), host).map_err(|_| AuditError::Tls)?;
        tls.complete_io(&mut socket).map_err(|_| AuditError::Tls)?;
        let mut stream = StreamOwned::new(tls, socket);
        stream
            .write_all(frame.as_bytes())
            .map_err(|_| AuditError::Sending)?;
        stream.conn.send_close_notify();
        stream.flush().map_err(|_| AuditError::Sending)
    }
}

fn format_cef(
    appnavn: &str,
    melding: &str,
    aktor: AktorIdent<'_>,
    sluttbruker: SluttbrukerIdent<'_>,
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
        escape(aktor.0),
        escape(sluttbruker.0),
        escape(melding)
    )
}

fn syslog_frame(appnavn: &str, cef: &str) -> Result<String, AuditError> {
    let message = format!("<14>1 - - {appnavn} - - - {cef}");
    if message.len() > MAX_SYSLOG_BYTES {
        return Err(AuditError::MeldingForStor);
    }
    Ok(format!("{} {message}", message.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formaterer_kotlin_hendelse() {
        let cef = format_cef(
            "paw|poc",
            "Lest \\sti=x\n",
            AktorIdent("Z000000"),
            SluttbrukerIdent::new("00000000000").unwrap(),
            AuditEvent::Access,
            42,
        );
        assert_eq!(
            cef,
            r"CEF:0|paw\|poc|AuditLogger|1.0|audit:access|Sporingslogg|INFO|suid=Z000000 duid=00000000000 end=42 msg=Lest \\sti\=x\n"
        );
    }

    #[test]
    fn rammer_inn_syslog_med_bytelengde() {
        assert_eq!(
            syslog_frame("pog", "ø").unwrap(),
            "22 <14>1 - - pog - - - ø"
        );
    }

    #[test]
    fn avviser_for_stor_syslog_melding() {
        assert!(matches!(
            syslog_frame("pog", &"x".repeat(MAX_SYSLOG_BYTES)),
            Err(AuditError::MeldingForStor)
        ));
    }

    #[test]
    fn avviser_aktor_id_som_sluttbrukerident() {
        assert!(matches!(
            SluttbrukerIdent::new("0000000000000"),
            Err(AuditError::UgyldigSluttbrukerIdent)
        ));
    }
}
