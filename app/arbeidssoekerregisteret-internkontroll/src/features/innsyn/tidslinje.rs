//! `tidslinje.csv`: én rad per melding i uttrekket, eldste først. Kolonnene er
//! Når, Hva, Hvem og Ref. Ref er filnavn og linjen i JSON-filen der meldingen
//! starter, eller raden i CSV-filen, så det er lett å finne detaljene.
//!
//! Tidslinjen lages fra de samme JSON-verdiene som resten av uttrekket, etter
//! at tidspunktene er gjort om. Meldinger uten lesbart tidspunkt står sist.

use serde_json::Value;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use super::csv::{CsvFeil, tabell};

pub const FILNAVN: &str = "tidslinje.csv";
const KOLONNER: [&str; 4] = ["Når", "Hva", "Hvem", "Ref"];

#[derive(Debug, thiserror::Error)]
pub enum TidslinjeFeil {
    #[error("fant ikke starten på hver melding i «{liste}» i {fil}")]
    JsonLinjer {
        fil: &'static str,
        liste: &'static str,
    },
    #[error(transparent)]
    Csv(#[from] CsvFeil),
}

#[derive(Debug, Clone, Copy)]
pub enum Meldingstype {
    Hendelse,
    Bekreftelse,
    Profilering,
    Egenvurdering,
}

/// Meldingene i én liste i uttrekket, og hvor hver av dem står.
pub struct Kilde<'a> {
    meldingstype: Meldingstype,
    meldinger: &'a [Value],
    fil: &'static str,
    plasseringer: Vec<usize>,
}

impl<'a> Kilde<'a> {
    /// Meldinger i listen `liste` i en JSON-fil laget med
    /// `serde_json::to_vec_pretty`. Plasseringen er linjen der meldingen starter.
    pub fn json(
        meldingstype: Meldingstype,
        meldinger: &'a [Value],
        fil: &'static str,
        innhold: &[u8],
        liste: &'static str,
    ) -> Result<Self, TidslinjeFeil> {
        let plasseringer = json_linjer(innhold, liste);
        if plasseringer.len() != meldinger.len() {
            return Err(TidslinjeFeil::JsonLinjer { fil, liste });
        }
        Ok(Self {
            meldingstype,
            meldinger,
            fil,
            plasseringer,
        })
    }

    /// Meldinger i en CSV-fil fra [`super::csv::til_csv`]. Plasseringen er
    /// raden i Excel: rad 1 har kolonnenavnene, så første melding er rad 2.
    pub fn csv(meldingstype: Meldingstype, meldinger: &'a [Value], fil: &'static str) -> Self {
        Self {
            meldingstype,
            meldinger,
            fil,
            plasseringer: (2..meldinger.len() + 2).collect(),
        }
    }
}

pub fn lag(kilder: &[Kilde]) -> Result<Vec<u8>, TidslinjeFeil> {
    let mut rader = Vec::new();
    for kilde in kilder {
        for (melding, plassering) in kilde.meldinger.iter().zip(&kilde.plasseringer) {
            let metadata = metadata(kilde.meldingstype, melding);
            let naar = metadata.and_then(|metadata| metadata.get("tidspunkt"));
            let tidspunkt = naar
                .and_then(Value::as_str)
                .and_then(|tekst| OffsetDateTime::parse(tekst, &Rfc3339).ok());
            let rad = [
                naar.map(tekst).unwrap_or_default(),
                hva(kilde.meldingstype, melding),
                hvem(metadata.and_then(|metadata| metadata.get("utfoertAv"))),
                format!("{}:{plassering}", kilde.fil),
            ];
            rader.push(((tidspunkt.is_none(), tidspunkt), rad));
        }
    }
    rader.sort_by_key(|(nokkel, _)| *nokkel);
    let rader: Vec<_> = rader.into_iter().map(|(_, rad)| rad).collect();
    Ok(tabell(KOLONNER, &rader)?)
}

/// Linjen (fra 1) der hver melding i listen starter. Listen står på øverste
/// nivå, så nøkkelen har to mellomrom foran og meldingene fire.
fn json_linjer(innhold: &[u8], liste: &str) -> Vec<usize> {
    let start = format!("  \"{liste}\": [");
    let mut linjer = Vec::new();
    let mut i_listen = false;
    for (indeks, linje) in String::from_utf8_lossy(innhold).lines().enumerate() {
        if !i_listen {
            i_listen = linje == start;
        } else if matches!(linje, "    {" | "    {}" | "    {},") {
            linjer.push(indeks + 1);
        } else if matches!(linje, "  ]" | "  ],") {
            break;
        }
    }
    linjer
}

/// Objektet med `tidspunkt` og `utfoertAv` for meldingen.
fn metadata(meldingstype: Meldingstype, melding: &Value) -> Option<&Value> {
    match meldingstype {
        Meldingstype::Hendelse => melding
            .get("metadata")
            .or_else(|| melding.pointer("/opplysningerOmArbeidssoeker/metadata")),
        Meldingstype::Bekreftelse => melding.pointer("/svar/sendtInnAv"),
        Meldingstype::Profilering | Meldingstype::Egenvurdering => melding.get("sendtInnAv"),
    }
}

fn hva(meldingstype: Meldingstype, melding: &Value) -> String {
    let tekst = match meldingstype {
        Meldingstype::Bekreftelse => "Sendte inn bekreftelse",
        Meldingstype::Profilering => "Profilert",
        Meldingstype::Egenvurdering => "Sendte inn egenvurdering",
        Meldingstype::Hendelse => {
            let Some(hendelsetype) = melding.get("hendelseType").and_then(Value::as_str) else {
                return "Ukjent hendelse".to_string();
            };
            match hendelsetype {
                "intern.v1.startet" => "Startet arbeidssøkerperiode",
                "intern.v1.avsluttet" => "Avsluttet arbeidssøkerperiode",
                "intern.v1.avvist" => "Avviste start av arbeidssøkerperiode",
                "intent.v1.avvist_stopp_av_periode" => "Avviste stopp av arbeidssøkerperiode",
                "intern.v1.opplysninger_om_arbeidssoeker" => {
                    "Mottok opplysninger om arbeidssøkeren"
                }
                "intern.v1.arbeidssoeker_id_flettet_inn" => "Flettet inn arbeidssøker-ID",
                "intern.v1.automatisk_id_merge_ikke_mulig" => {
                    "Kunne ikke slå sammen arbeidssøker-ID automatisk"
                }
                "intern.v1.identitetsnummer_sammenslaatt" => "Flettet inn identitetsnumre",
                ukjent => return ukjent.to_string(),
            }
        }
    };
    tekst.to_string()
}

/// `Veileder:<NAV-ident>`, `Bruker:<identitetsnummer>`, `System` eller `Ukjent`.
fn hvem(utfoert_av: Option<&Value>) -> String {
    let type_ = utfoert_av
        .and_then(|v| v.get("type"))
        .and_then(Value::as_str);
    let id = utfoert_av.and_then(|v| v.get("id")).map(tekst);
    let med_id = |rolle: &str| match id {
        Some(id) if !id.is_empty() => format!("{rolle}:{id}"),
        _ => rolle.to_string(),
    };
    match type_ {
        Some("VEILEDER") => med_id("Veileder"),
        Some("SLUTTBRUKER") => med_id("Bruker"),
        Some("SYSTEM") => "System".to_string(),
        _ => "Ukjent".to_string(),
    }
}

fn tekst(verdi: &Value) -> String {
    match verdi {
        Value::String(tekst) => tekst.clone(),
        Value::Null => String::new(),
        annet => annet.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn csv_tekst(bytes: &[u8]) -> String {
        String::from_utf8(bytes[3..].to_vec()).unwrap()
    }

    fn utfoert(type_: &str, id: &str) -> Value {
        json!({"type": type_, "id": id})
    }

    #[test]
    fn hvem_viser_rolle_og_ident_men_bare_system_for_systemer() {
        assert_eq!(
            hvem(Some(&utfoert("VEILEDER", "Z123456"))),
            "Veileder:Z123456"
        );
        assert_eq!(
            hvem(Some(&utfoert("SLUTTBRUKER", "01017012345"))),
            "Bruker:01017012345"
        );
        assert_eq!(hvem(Some(&utfoert("SYSTEM", "paw-api-inngang"))), "System");
        assert_eq!(hvem(Some(&utfoert("UDEFINERT", "x"))), "Ukjent");
        assert_eq!(hvem(None), "Ukjent");
    }

    #[test]
    fn hva_kjenner_hendelsestypene_og_viser_ukjente_som_de_er() {
        let hendelse = |t: &str| json!({"hendelseType": t});
        assert_eq!(
            hva(Meldingstype::Hendelse, &hendelse("intern.v1.startet")),
            "Startet arbeidssøkerperiode"
        );
        assert_eq!(
            hva(
                Meldingstype::Hendelse,
                &hendelse("intern.v1.identitetsnummer_sammenslaatt")
            ),
            "Flettet inn identitetsnumre"
        );
        assert_eq!(
            hva(Meldingstype::Hendelse, &hendelse("intern.v2.ny")),
            "intern.v2.ny"
        );
        assert_eq!(hva(Meldingstype::Hendelse, &json!({})), "Ukjent hendelse");
    }

    #[test]
    fn tidslinjen_fletter_alle_typer_og_sorterer_eldste_forst() {
        let hendelser = [
            json!({"hendelseType": "intern.v1.startet",
                   "metadata": {"tidspunkt": "2024-01-01T10:00:00Z", "utfoertAv": utfoert("SLUTTBRUKER", "01017012345")}}),
            json!({"hendelseType": "intern.v1.opplysninger_om_arbeidssoeker",
                   "opplysningerOmArbeidssoeker": {"metadata": {"tidspunkt": "2024-01-03T10:00:00Z", "utfoertAv": utfoert("VEILEDER", "Z123456")}}}),
        ];
        let bekreftelser = [
            json!({"svar": {"sendtInnAv": {"tidspunkt": "2024-01-02T10:00:00.5Z", "utfoertAv": utfoert("SLUTTBRUKER", "01017012345")}}}),
        ];
        let profileringer = [
            json!({"sendtInnAv": {"tidspunkt": "2024-01-01T10:00:01Z", "utfoertAv": utfoert("SYSTEM", "x")}}),
        ];
        let egenvurderinger = [json!({"sendtInnAv": {"tidspunkt": 17}})];

        let bytes = lag(&[
            Kilde::csv(Meldingstype::Hendelse, &hendelser, "hendelser.csv"),
            Kilde::csv(Meldingstype::Bekreftelse, &bekreftelser, "bekreftelser.csv"),
            Kilde::csv(
                Meldingstype::Profilering,
                &profileringer,
                "profileringer.csv",
            ),
            Kilde::csv(
                Meldingstype::Egenvurdering,
                &egenvurderinger,
                "egenvurderinger.csv",
            ),
        ])
        .unwrap();

        assert_eq!(
            csv_tekst(&bytes),
            "Når;Hva;Hvem;Ref\r\n\
             2024-01-01T10:00:00Z;Startet arbeidssøkerperiode;Bruker:01017012345;hendelser.csv:2\r\n\
             2024-01-01T10:00:01Z;Profilert;System;profileringer.csv:2\r\n\
             2024-01-02T10:00:00.5Z;Sendte inn bekreftelse;Bruker:01017012345;bekreftelser.csv:2\r\n\
             2024-01-03T10:00:00Z;Mottok opplysninger om arbeidssøkeren;Veileder:Z123456;hendelser.csv:3\r\n\
             17;Sendte inn egenvurdering;Ukjent;egenvurderinger.csv:2\r\n"
        );
    }

    #[test]
    fn json_linjer_finner_starten_paa_hver_melding_i_riktig_liste() {
        let dokument = json!({
            "egenvurderinger": [{"a": {"b": [{"c": 1}]}}, {}],
            "profileringer": [{"x": 1}],
        });
        let innhold = serde_json::to_vec_pretty(&dokument).unwrap();
        let linjer: Vec<_> = String::from_utf8(innhold.clone())
            .unwrap()
            .lines()
            .map(str::to_string)
            .collect();

        let egen = json_linjer(&innhold, "egenvurderinger");
        let prof = json_linjer(&innhold, "profileringer");
        assert_eq!(egen.len(), 2);
        assert_eq!(prof.len(), 1);
        assert_eq!(linjer[egen[0] - 1], "    {");
        assert_eq!(linjer[egen[0]], "      \"a\": {");
        assert_eq!(linjer[egen[1] - 1], "    {}");
        assert_eq!(linjer[prof[0]], "      \"x\": 1");
        assert!(json_linjer(&innhold, "bekreftelser").is_empty());
    }

    #[test]
    fn feil_antall_linjer_stopper_tidslinjen() {
        let meldinger = [json!({"x": 1})];
        let innhold = serde_json::to_vec_pretty(&json!({"liste": []})).unwrap();
        assert!(matches!(
            Kilde::json(
                Meldingstype::Hendelse,
                &meldinger,
                "fil.json",
                &innhold,
                "liste"
            ),
            Err(TidslinjeFeil::JsonLinjer { .. })
        ));
    }
}
