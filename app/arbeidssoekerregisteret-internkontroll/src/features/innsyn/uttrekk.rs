//! Uttrekket, steg for steg. Hvert steg er en egen funksjon i en egen fil med
//! én enkel SQL-spørring mot én tabell. Identitetsnummeret og koblede
//! identitetsnumre står i «utrekk-info» øverst i hver fil.
//!
//! 0.  topicnavn → topic-ID (`topics.rs`)
//! 1.  identitetsnummer → arbeidssøker-ID-er (`arbeidssoeker_ider.rs`)
//! 2.  arbeidssøker-ID → identitetsnumre (`identitetsnumre.rs`, `sammenslaainger.rs`)
//!     `person.rs` gjentar steg 1 og 2 til det ikke kommer nye.
//! 3.  identitetsnummer → periode-ID-er (`perioder.rs`)
//!
//! `hendelser.json`:
//! 4.  arbeidssøker-ID → hendelser (`hendelser.rs`), innhold fra `innhold.rs`
//!
//! `bekreftelser.json`:
//! 5.  periode-ID → bekreftelser (`bekreftelser.rs`), innhold fra `innhold.rs`
//!
//! `profileringer.json`:
//! 6.  periode-ID → profileringer (`profileringer.rs`)
//! 7.  periode-ID → egenvurderinger (`egenvurderinger.rs`), innhold fra `innhold.rs`
//! 8.  partisjon og offset → profileringen fra Kafka (`kafka_henting.rs`)
//! 9.  kontroller at profileringen gjelder perioden (`profilering_kontroll.rs`)
//!
//! Alle feil stopper hele uttrekket. Det lages aldri en fil som mangler noe.

use std::collections::BTreeSet;

use paw_kafka::kafka_config::KafkaConfig;
use schema_registry_converter::async_impl::avro::AvroDecoder;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool, Postgres, Transaction};
use time::OffsetDateTime;
use types::{arbeidssoekerperiode_id::ArbeidssoekerperiodeId, identitetsnummer::Identitetsnummer};

use super::{
    csv::{CsvFeil, lister, til_csv},
    hent_record_metadata::{finn_metadata_for_arbeidssoeker_id, finn_metadata_for_periode_id},
    innhold::{InnholdFeil, hent_innhold},
    json::{
        JsonFeil, avro_melding, json_melding, konverter_bekreftelse_tidspunkter,
        konverter_egenvurdering_tidspunkter, profilering_melding,
    },
    kafka_henting::{KafkaHentingFeil, Plassering, hent_fra_kafka},
    melding::{Melding, sorter},
    perioder::finn_periode_ider,
    person::{Person, PersonFeil, finn_person},
    profilering_kontroll::{ProfileringKontrollFeil, kontroller_profilering},
    sammenslaainger::SammenslaaingFeil,
    topics::{TopicFeil, Topicnavn, Topics, finn_topics},
    typer::Topic,
};
use crate::features::innlesing::metadata::record_metadata_id::RecordMetadataId;
use types::arbeidssoeker_id::ArbeidssoekerId;

#[derive(Debug, thiserror::Error)]
pub enum UttrekkFeil {
    #[error(transparent)]
    Topic(#[from] TopicFeil),
    #[error(transparent)]
    Person(#[from] PersonFeil),
    #[error("melding {0} kan ikke leses")]
    UlesbarMelding(RecordMetadataId),
    #[error(transparent)]
    Innhold(#[from] InnholdFeil),
    #[error(transparent)]
    Json(#[from] JsonFeil),
    #[error(transparent)]
    KafkaHenting(#[from] KafkaHentingFeil),
    #[error(transparent)]
    ProfileringKontroll(#[from] ProfileringKontrollFeil),
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

/// Ferdig uttrekk: ett JSON-dokument per fil. `antall_meldinger` brukes bare i loggen.
pub struct Uttrekk {
    pub hendelser: Value,
    pub bekreftelser: Value,
    pub profileringer: Value,
    pub antall_meldinger: usize,
    generert: String,
    identitetsnummer: String,
    identitetsnumre: Vec<String>,
}

#[derive(Serialize)]
struct UttrekkInfo<'a> {
    uttrekk: &'static str,
    generert: &'a str,
    identitetsnummer: &'a str,
    identitetsnumre: &'a [String],
}

#[derive(Serialize)]
struct HendelseDokumentasjon {
    #[serde(rename = "intern.v1.startet")]
    startet: &'static str,
    #[serde(rename = "intern.v1.avsluttet")]
    avsluttet: &'static str,
    #[serde(rename = "intern.v1.avvist")]
    avvist: &'static str,
    #[serde(rename = "intern.v1.opplysninger_om_arbeidssoeker")]
    opplysninger_om_arbeidssoeker: &'static str,
}

#[derive(Serialize)]
pub struct UttrekkDokument<'a> {
    #[serde(rename = "utrekk-info")]
    uttrekk_info: UttrekkInfo<'a>,
    #[serde(skip_serializing_if = "Option::is_none")]
    doc: Option<&'static HendelseDokumentasjon>,
    #[serde(flatten)]
    innhold: &'a Value,
}

static HENDELSE_DOKUMENTASJON: HendelseDokumentasjon = HendelseDokumentasjon {
    startet: "En arbeidssøkerperiode starter hvis ingen periode allerede er aktiv.",
    avsluttet: "En arbeidssøkerperiode avsluttes.",
    avvist: "Et forsøk på å starte en arbeidssøkerperiode avvises.",
    opplysninger_om_arbeidssoeker: "Opplysninger om arbeidssøkeren sendes inn.",
};

/// Formatet på filene i zip-filen. JSON er standard.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    #[default]
    Json,
    Csv,
}

impl Uttrekk {
    /// Den samme dataen som [`Uttrekk::filer`], som CSV. Profileringer og
    /// egenvurderinger får hver sin fil. CSV-filene har ikke «utrekk-info» og
    /// «doc», bare meldingene.
    pub fn csv_filer(&self) -> Result<[(&'static str, Vec<u8>); 4], CsvFeil> {
        let [hendelser] = lister(&self.hendelser, &["hendelseslogg"])?;
        let [bekreftelser] = lister(&self.bekreftelser, &["bekreftelser"])?;
        let [profileringer, egenvurderinger] =
            lister(&self.profileringer, &["profileringer", "egenvurderinger"])?;
        Ok([
            ("hendelser.csv", til_csv(hendelser)?),
            ("bekreftelser.csv", til_csv(bekreftelser)?),
            ("profileringer.csv", til_csv(profileringer)?),
            ("egenvurderinger.csv", til_csv(egenvurderinger)?),
        ])
    }

    pub fn filer(&self) -> [(&'static str, UttrekkDokument<'_>); 3] {
        let dokument = |navn, innhold, doc| UttrekkDokument {
            uttrekk_info: UttrekkInfo {
                uttrekk: navn,
                generert: &self.generert,
                identitetsnummer: &self.identitetsnummer,
                identitetsnumre: &self.identitetsnumre,
            },
            doc,
            innhold,
        };
        [
            (
                "hendelser.json",
                dokument("hendelser", &self.hendelser, Some(&HENDELSE_DOKUMENTASJON)),
            ),
            (
                "bekreftelser.json",
                dokument("bekreftelser", &self.bekreftelser, None),
            ),
            (
                "profileringer.json",
                dokument("profileringer", &self.profileringer, None),
            ),
        ]
    }
}

/// Leser alt i én transaksjon, så stegene ser de samme dataene selv om
/// innlesingen skriver samtidig.
pub async fn lesetransaksjon(pool: &PgPool) -> Result<Transaction<'static, Postgres>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SET LOCAL statement_timeout = '60s'")
        .execute(&mut *tx)
        .await?;
    Ok(tx)
}

/// `None` når identitetsnummeret ikke gir noen arbeidssøker-ID.
pub async fn lag_uttrekk(
    conn: &mut PgConnection,
    topicnavn: &Topicnavn,
    avro: &AvroDecoder,
    kafka_config: &KafkaConfig,
    identitetsnummer: &Identitetsnummer,
) -> Result<Option<Uttrekk>, UttrekkFeil> {
    // Steg 0
    let topics = finn_topics(&mut *conn, topicnavn).await?;
    // Steg 1–2
    let person = finn_person(&mut *conn, topics.hendelselogg, identitetsnummer)
        .await
        .map_err(|feil| match feil {
            PersonFeil::Sammenslaaing(SammenslaaingFeil::Ulesbar(id)) => {
                UttrekkFeil::UlesbarMelding(id)
            }
            feil => UttrekkFeil::Person(feil),
        })?;
    if person.arbeidssoeker_ider.is_empty() {
        return Ok(None);
    }
    // Steg 3
    let periode_ider = finn_alle_periode_ider(&mut *conn, topics.hendelselogg, &person).await?;

    let generert = ::types::time::format_rfc3339(OffsetDateTime::now_utc());
    let identitetsnumre = person
        .identitetsnumre
        .iter()
        .map(|nummer| nummer.as_ref().to_string())
        .collect();
    let (hendelser, antall_hendelser) =
        hendelser(&mut *conn, topics.hendelselogg, &person.arbeidssoeker_ider).await?;
    let (bekreftelser, antall_bekreftelser) =
        bekreftelser(&mut *conn, topics.bekreftelse, avro, &periode_ider).await?;
    let (profileringer, antall_profileringer) =
        profileringer(&mut *conn, &topics, avro, kafka_config, &periode_ider).await?;

    Ok(Some(Uttrekk {
        hendelser,
        bekreftelser,
        profileringer,
        antall_meldinger: antall_hendelser + antall_bekreftelser + antall_profileringer,
        generert,
        identitetsnummer: identitetsnummer.as_ref().to_string(),
        identitetsnumre,
    }))
}

/// Steg 3 for hvert identitetsnummer.
pub async fn finn_alle_periode_ider(
    conn: &mut PgConnection,
    hendelselogg: Topic,
    person: &Person,
) -> Result<BTreeSet<ArbeidssoekerperiodeId>, sqlx::Error> {
    let mut periode_ider = BTreeSet::new();
    for identitetsnummer in &person.identitetsnumre {
        periode_ider.extend(finn_periode_ider(&mut *conn, hendelselogg, identitetsnummer).await?);
    }
    Ok(periode_ider)
}

/// Steg 4. Returnerer innholdet i `hendelser.json` og antall meldinger.
pub async fn hendelser(
    conn: &mut PgConnection,
    hendelselogg: Topic,
    arbeidssoeker_ider: &BTreeSet<ArbeidssoekerId>,
) -> Result<(Value, usize), UttrekkFeil> {
    let mut hendelser = Vec::new();
    for &arbeidssoeker_id in arbeidssoeker_ider {
        hendelser.extend(
            finn_metadata_for_arbeidssoeker_id(&mut *conn, hendelselogg, arbeidssoeker_id).await?,
        );
    }
    sorter(&mut hendelser);

    let mut meldinger = Vec::with_capacity(hendelser.len());
    for hendelse in &hendelser {
        let innhold = hent_innhold(&mut *conn, hendelse.id).await?;
        if let Some(melding) = json_melding(hendelse.id, innhold.as_deref())? {
            meldinger.push(melding);
        }
    }
    let antall = meldinger.len();
    Ok((json!({ "hendelseslogg": meldinger }), antall))
}

/// Steg 5. Returnerer innholdet i `bekreftelser.json` og antall meldinger.
pub async fn bekreftelser(
    conn: &mut PgConnection,
    bekreftelse: Topic,
    avro: &AvroDecoder,
    periode_ider: &BTreeSet<ArbeidssoekerperiodeId>,
) -> Result<(Value, usize), UttrekkFeil> {
    let mut bekreftelser = Vec::new();
    for periode_id in periode_ider {
        bekreftelser
            .extend(finn_metadata_for_periode_id(&mut *conn, bekreftelse, periode_id).await?);
    }
    sorter(&mut bekreftelser);

    let mut meldinger = avro_meldinger(&mut *conn, avro, &bekreftelser).await?;
    for melding in &mut meldinger {
        konverter_bekreftelse_tidspunkter(melding);
    }
    let antall = meldinger.len();
    Ok((json!({ "bekreftelser": meldinger }), antall))
}

/// Steg 6–9. Returnerer innholdet i `profileringer.json` og antall meldinger.
pub async fn profileringer(
    conn: &mut PgConnection,
    topics: &Topics,
    avro: &AvroDecoder,
    kafka_config: &KafkaConfig,
    periode_ider: &BTreeSet<ArbeidssoekerperiodeId>,
) -> Result<(Value, usize), UttrekkFeil> {
    // Steg 6 og 7. Hver profilering huskes sammen med perioden den ble
    // funnet for, så steg 9 kan kontrollere mot nettopp den.
    let mut profileringer: Vec<(Melding, ArbeidssoekerperiodeId)> = Vec::new();
    let mut egenvurderinger = Vec::new();
    for periode_id in periode_ider {
        for melding in
            finn_metadata_for_periode_id(&mut *conn, topics.profilering, periode_id).await?
        {
            profileringer.push((melding, periode_id.clone()));
        }
        egenvurderinger.extend(
            finn_metadata_for_periode_id(&mut *conn, topics.egenvurdering, periode_id).await?,
        );
    }
    profileringer.sort_by_key(|(m, _)| (m.kafka_tidspunkt, m.partisjon, m.offset));
    sorter(&mut egenvurderinger);

    // Steg 8. Svaret har ett innhold per plassering, i samme rekkefølge.
    let plasseringer = profileringer
        .iter()
        .map(|(melding, _)| Plassering {
            topic: topics.profilering.navn,
            partisjon: melding.partisjon,
            offset: melding.offset,
        })
        .collect();
    let innhold_fra_kafka = hent_fra_kafka(kafka_config.clone(), plasseringer).await?;

    // Steg 9
    let mut profileringer_json = Vec::with_capacity(profileringer.len());
    for ((melding, periode_id), innhold) in profileringer.iter().zip(&innhold_fra_kafka) {
        if let Some(json) =
            kontroller_profilering(avro, melding, periode_id, innhold.as_deref()).await?
        {
            profileringer_json.push(profilering_melding(json));
        }
    }
    let antall_profileringer = profileringer_json.len();

    let mut egenvurderinger_json = avro_meldinger(&mut *conn, avro, &egenvurderinger).await?;
    for melding in &mut egenvurderinger_json {
        konverter_egenvurdering_tidspunkter(melding);
    }
    let antall_egenvurderinger = egenvurderinger_json.len();
    let innhold = json!({
        "profileringer": profileringer_json,
        "egenvurderinger": egenvurderinger_json,
    });
    Ok((innhold, antall_profileringer + antall_egenvurderinger))
}

/// Henter innholdet for hver melding fra databasen og gjør Avro om til JSON.
async fn avro_meldinger(
    conn: &mut PgConnection,
    avro: &AvroDecoder,
    meldinger: &[Melding],
) -> Result<Vec<Value>, UttrekkFeil> {
    let mut json = Vec::with_capacity(meldinger.len());
    for melding in meldinger {
        let innhold = hent_innhold(&mut *conn, melding.id).await?;
        if let Some(verdi) = avro_melding(avro, melding.id, innhold.as_deref()).await? {
            json.push(verdi);
        }
    }
    Ok(json)
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Read};

    use super::*;

    #[test]
    fn filer_pakkes_med_info_forst_og_doc_bare_i_hendelser() {
        let uttrekk = Uttrekk {
            hendelser: json!({"hendelseslogg": []}),
            bekreftelser: json!({"bekreftelser": []}),
            profileringer: json!({"profileringer": [], "egenvurderinger": []}),
            antall_meldinger: 0,
            generert: "tidspunkt".into(),
            identitetsnummer: "00000000000".into(),
            identitetsnumre: vec!["00000000000".into()],
        };
        let filer = uttrekk.filer();
        let bytes = super::super::zip::pakk(&filer).unwrap();
        let mut arkiv = ::zip::ZipArchive::new(Cursor::new(bytes)).unwrap();

        for (navn, har_doc, innholdsblokk) in [
            ("hendelser.json", true, "hendelseslogg"),
            ("bekreftelser.json", false, "bekreftelser"),
            ("profileringer.json", false, "profileringer"),
        ] {
            let mut tekst = String::new();
            arkiv
                .by_name(navn)
                .unwrap()
                .read_to_string(&mut tekst)
                .unwrap();
            assert!(tekst.starts_with("{\n  \"utrekk-info\": {"));
            assert!(tekst.contains("00000000000"));
            assert_eq!(tekst.contains("\n  \"doc\": {"), har_doc);
            if har_doc {
                assert!(tekst.contains("\n  },\n  \"doc\": {"));
                assert!(
                    tekst.find("\n  \"doc\": {").unwrap()
                        < tekst.find(&format!("\n  \"{innholdsblokk}\": [")).unwrap()
                );
            }
        }
    }

    #[test]
    fn csv_filer_har_samme_meldinger_uten_info_og_doc() {
        let uttrekk = Uttrekk {
            hendelser: json!({"hendelseslogg": [
                {"hendelseType": "intern.v1.startet", "metadata": {"tidspunkt": "2024-01-01T12:00:00Z"}},
            ]}),
            bekreftelser: json!({"bekreftelser": []}),
            profileringer: json!({
                "profileringer": [{"profilertTil": "ANTATT_GODE_MULIGHETER"}],
                "egenvurderinger": [{"sendtInnAv": {"tidspunkt": "2024-01-02T08:00:00Z"}}],
            }),
            antall_meldinger: 3,
            generert: "tidspunkt".into(),
            identitetsnummer: "00000000000".into(),
            identitetsnumre: vec!["00000000000".into()],
        };
        let filer = uttrekk.csv_filer().unwrap();
        let tekst = |navn: &str| {
            let (_, bytes) = filer.iter().find(|(n, _)| *n == navn).unwrap();
            String::from_utf8(bytes[3..].to_vec()).unwrap()
        };

        assert_eq!(
            filer.iter().map(|(navn, _)| *navn).collect::<Vec<_>>(),
            [
                "hendelser.csv",
                "bekreftelser.csv",
                "profileringer.csv",
                "egenvurderinger.csv"
            ]
        );
        assert_eq!(
            tekst("hendelser.csv"),
            "hendelseType;metadata.tidspunkt\r\nintern.v1.startet;2024-01-01T12:00:00Z\r\n"
        );
        assert_eq!(tekst("bekreftelser.csv"), "");
        assert_eq!(
            tekst("profileringer.csv"),
            "profilertTil\r\nANTATT_GODE_MULIGHETER\r\n"
        );
        assert_eq!(
            tekst("egenvurderinger.csv"),
            "sendtInnAv.tidspunkt\r\n2024-01-02T08:00:00Z\r\n"
        );
        for (_, bytes) in &filer {
            let tekst = String::from_utf8_lossy(bytes);
            assert!(!tekst.contains("00000000000"));
            assert!(!tekst.contains("utrekk-info"));
        }
    }
}
