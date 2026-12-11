use mulighetsrommet::tiltakshistorikk::TiltakshistorikkV1Response;
use mulighetsrommet::vo::Deltakelse;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::fmt::Display;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Arbeidsmarkedstiltak {
    pub historikk: Vec<Deltakelse>,
}

impl Arbeidsmarkedstiltak {
    pub fn new(historikk: Vec<Deltakelse>) -> Self {
        Self { historikk }
    }

    pub fn payload(&self) -> serde_json::Result<Vec<u8>> {
        serde_json::to_vec(self)
    }
}

impl fmt::Debug for Arbeidsmarkedstiltak {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Arbeidsmarkedstiltak")
            .field("antall_deltakelser", &self.historikk.len())
            .finish()
    }
}

impl Display for Arbeidsmarkedstiltak {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Arbeidsmarkedstiltak")
    }
}

impl From<TiltakshistorikkV1Response> for Arbeidsmarkedstiltak {
    fn from(value: TiltakshistorikkV1Response) -> Self {
        Self {
            historikk: value.historikk,
        }
    }
}

pub fn kafka_key(arbeidssoeker_id: i64) -> [u8; 8] {
    arbeidssoeker_id.to_be_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mulighetsrommet::tiltakshistorikk::TiltakshistorikkV1Response;

    fn historikk() -> Vec<Deltakelse> {
        serde_json::from_value::<TiltakshistorikkV1Response>(serde_json::json!({
            "historikk": [{
                "type": "TeamTiltakAvtale",
                "norskIdent": "01017012345",
                "startDato": null,
                "sluttDato": null,
                "opprettetTidspunkt": "2026-01-01T00:00:00Z",
                "oppdatertTidspunkt": "2026-01-02T00:00:00Z",
                "id": "65933068-c91a-4b2c-a143-042715bdb1bb",
                "tittel": "Arbeidstrening",
                "tiltakstype": {"tiltakskode": "ARBEIDSTRENING", "navn": "Arbeidstrening"},
                "status": "GJENNOMFORES",
                "stillingsprosent": 100.0,
                "dagerPerUke": 5.0,
                "arbeidsgiver": {"organisasjonsnummer": "123456789", "navn": "Arbeidsgiver"},
                "opphav": "TEAM_TILTAK"
            }]
        }))
        .unwrap()
        .historikk
    }

    #[test]
    fn key_er_8_byte_big_endian() {
        assert_eq!(kafka_key(1), [0, 0, 0, 0, 0, 0, 0, 1]);
        assert_eq!(kafka_key(0x0102030405060708), [1, 2, 3, 4, 5, 6, 7, 8]);
    }

    #[test]
    fn payload_har_periode_id_og_historikk() {
        let hendelse = Arbeidsmarkedstiltak {
            historikk: historikk(),
        };

        let json: serde_json::Value = serde_json::from_slice(&hendelse.payload().unwrap()).unwrap();

        assert_eq!(json["historikk"][0]["type"], "TeamTiltakAvtale");
        assert_eq!(
            json["historikk"][0]["id"],
            "65933068-c91a-4b2c-a143-042715bdb1bb"
        );
    }

    #[test]
    fn debug_viser_ikke_innhold() {
        let hendelse = Arbeidsmarkedstiltak {
            historikk: historikk(),
        };

        let debug = format!("{hendelse:?}");

        assert!(!debug.contains("01017012345"));
        assert!(!debug.contains("Arbeidstrening"));
        assert!(debug.contains("antall_deltakelser: 1"));
    }
}
