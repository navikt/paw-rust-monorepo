//! Detaljsiden for ett funn: hvilke meldinger regelen brukte, og hva som skilte
//! dem. Fødselsnummer vises aldri, se `pseudonym.rs`.

use maud::{Markup, html};
use serde::Deserialize;

use crate::features::innlesing::metadata::record_metadata_id::RecordMetadataId;
use crate::features::innlesing::metadata::utfoert::UtfoertAvType;
use crate::features::regler::{regel_katalog::RegelId, regelversjon::Regelversjon};

use super::html::{alvorlighet_merke, kode_tekst, tidspunkt_tekst, trace_id_visning};
use super::kafka_viewer::KafkaViewerLenker;
use super::pseudonym::Pseudonymer;
use super::sporringer::{DetaljMelding, FunnDetaljer, Kontekst, KontekstNivaa};

const STREK: &str = "–";

/// Nøkkelen til et funn, fra query-strengen.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct FunnNokkel {
    pub regel: i16,
    pub versjon: i32,
    pub melding: RecordMetadataId,
}

impl FunnNokkel {
    pub fn url(regel: RegelId, versjon: Regelversjon, melding: RecordMetadataId) -> String {
        format!(
            "/stats/funn?regel={}&versjon={versjon}&melding={melding}",
            regel as i16
        )
    }
}

/// Én rad i meldingstabellen etter pseudonymisering.
struct VistMelding {
    id: RecordMetadataId,
    kilde: Option<DetaljMelding>,
    person: Option<String>,
    utfoert_av_type: Option<UtfoertAvType>,
    utfoert_av: Option<String>,
}

/// Meldingene i rekkefølgen `rekkefolge`, med fødselsnummer byttet ut.
/// Personene får bokstav før utført av, så personen i første melding blir A.
/// Samme `pseudonymer` brukes for alle lister på siden.
fn vis_meldinger(
    pseudonymer: &mut Pseudonymer,
    rekkefolge: &[RecordMetadataId],
    mut hentet: Vec<DetaljMelding>,
) -> Vec<VistMelding> {
    let mut rader: Vec<VistMelding> = rekkefolge
        .iter()
        .map(|id| {
            let kilde = hentet
                .iter()
                .position(|m| m.id == *id)
                .map(|i| hentet.swap_remove(i));
            let person = kilde
                .as_ref()
                .and_then(|m| m.identitetsnummer.as_deref())
                .map(|fnr| pseudonymer.bokstav(fnr));
            VistMelding {
                id: *id,
                kilde,
                person,
                utfoert_av_type: None,
                utfoert_av: None,
            }
        })
        .collect();
    for rad in &mut rader {
        let Some(m) = &rad.kilde else { continue };
        rad.utfoert_av_type = m.utfoert_av_type;
        rad.utfoert_av = m
            .utfoert_av_type
            .zip(m.utfoert_av_id.as_deref())
            .map(|(av_type, av_id)| pseudonymer.utfoert_av(av_type, av_id));
    }
    rader
}

fn ulike<T: PartialEq>(verdier: impl Iterator<Item = T>) -> bool {
    let verdier: Vec<T> = verdier.collect();
    verdier.windows(2).any(|w| w[0] != w[1])
}

fn kolonne(navn: &str, avviker: bool) -> Markup {
    html! {
        @if avviker {
            th.avvik { (navn) " " span.avvik-merke { "avviker" } }
        } @else {
            th { (navn) }
        }
    }
}

fn utfoert_av_type_tekst(t: UtfoertAvType) -> &'static str {
    match t {
        UtfoertAvType::Udefinert => "Udefinert",
        UtfoertAvType::UkjentVerdi => "Ukjent verdi",
        UtfoertAvType::System => "System",
        UtfoertAvType::Sluttbruker => "Sluttbruker",
        UtfoertAvType::Veileder => "Veileder",
    }
}

/// Utsnittet rundt meldingen funnet gjelder, klart til visning.
pub struct KontekstVisning {
    pub nivaa: KontekstNivaa,
    pub sentrum: DetaljMelding,
    pub kontekst: Kontekst,
}

impl KontekstVisning {
    pub fn antall_vist(&self) -> usize {
        self.kontekst.foer.len() + 1 + self.kontekst.etter.len()
    }
}

fn celler(rad: &VistMelding, kafka_viewer: Option<&KafkaViewerLenker>) -> Markup {
    html! {
        @if let Some(m) = &rad.kilde {
            td { (m.topic) }
            td.tall { (m.record_partition) }
            td.tall { (m.record_offset) }
            td { (tidspunkt_tekst(m.record_timestamp_ms)) }
            td { (m.meldingstype.as_deref().unwrap_or(STREK)) }
            td { (m.kilde.as_deref().unwrap_or(STREK)) }
            td { (rad.person.as_deref().unwrap_or(STREK)) }
            td { (rad.utfoert_av_type.map_or(STREK, utfoert_av_type_tekst)) }
            td { (rad.utfoert_av.as_deref().unwrap_or(STREK)) }
            td { (tidspunkt_tekst(m.utfoert_tidspunkt_ms)) }
            td.mono { (trace_id_visning(m.trace_id, m.record_partition, kafka_viewer)) }
        } @else {
            td colspan="11" { "Melding " (rad.id) " finnes ikke lenger." }
        }
    }
}

fn utelatt(antall: i64, tekst: &str) -> Markup {
    html! {
        @if antall > 0 {
            tr.utelatt { td colspan="12" { (antall) " " (tekst) } }
        }
    }
}

fn kontekst_tabell(
    pseudonymer: &mut Pseudonymer,
    brukt: &[RecordMetadataId],
    visning: KontekstVisning,
    kafka_viewer: Option<&KafkaViewerLenker>,
) -> Markup {
    let KontekstVisning {
        nivaa,
        sentrum,
        kontekst,
    } = visning;
    let sentrum_id = sentrum.id;
    let hentet: Vec<DetaljMelding> = kontekst
        .foer
        .into_iter()
        .chain(std::iter::once(sentrum))
        .chain(kontekst.etter)
        .collect();
    let rekkefolge: Vec<RecordMetadataId> = hentet.iter().map(|m| m.id).collect();
    let rader = vis_meldinger(pseudonymer, &rekkefolge, hentet);
    let overskrift = match nivaa {
        KontekstNivaa::Periode => "Meldinger for perioden",
        KontekstNivaa::Trace => "Meldinger i tracen",
    };
    html! {
        h2 { (overskrift) }
        p.dempet {
            "Meldinger med samme subjekt, sortert på tidspunkt i Kafka. Bare meldingstypene "
            "som kan forklare funnet, vises. Bokstavene er de samme som i listen over."
        }
        div.tabell { table.kontekst {
            thead { tr {
                th { "Merknad" }
                th { "Topic" } th.tall { "Partisjon" } th.tall { "Offset" }
                th { "Tidspunkt (Kafka)" } th { "Meldingstype" } th { "Kilde" }
                th { "Person" } th { "Utført av-type" } th { "Utført av" }
                th { "Utført tidspunkt" } th { "Trace-ID" }
            } }
            tbody {
                (utelatt(kontekst.utelatt_foer, "tidligere meldinger vises ikke."))
                @for rad in &rader {
                    @if rad.id == sentrum_id {
                        tr.her { td { strong { "Funnet gjelder denne" } } (celler(rad, kafka_viewer)) }
                    } @else if brukt.contains(&rad.id) {
                        tr { td { span.brukt-merke { "Brukt av regelen" } } (celler(rad, kafka_viewer)) }
                    } @else {
                        tr { td {} (celler(rad, kafka_viewer)) }
                    }
                }
                (utelatt(kontekst.utelatt_etter, "senere meldinger vises ikke."))
            }
        } }
    }
}

pub fn funn_detaljer(
    regel: RegelId,
    versjon: Regelversjon,
    funn: &FunnDetaljer,
    hentet: Vec<DetaljMelding>,
    kontekst: Option<KontekstVisning>,
    kafka_viewer: Option<&KafkaViewerLenker>,
) -> Markup {
    let mut pseudonymer = Pseudonymer::default();
    let rader = vis_meldinger(&mut pseudonymer, &funn.meldinger, hentet);
    let kontekst =
        kontekst.map(|k| kontekst_tabell(&mut pseudonymer, &funn.meldinger, k, kafka_viewer));
    let finnes = || rader.iter().filter(|r| r.kilde.is_some());
    let ulik_person = ulike(finnes().map(|r| r.person.clone()));
    let ulik_type = ulike(finnes().map(|r| r.utfoert_av_type));
    let ulik_av = ulike(finnes().map(|r| r.utfoert_av.clone()));
    let ulikt_tidspunkt =
        ulike(finnes().map(|r| r.kilde.as_ref().and_then(|m| m.utfoert_tidspunkt_ms)));
    html! {
        p { a href="/stats/?fane=funn" { "Tilbake til funn" } }
        h1 { "Funndetaljer" }
        dl.funn-detaljer {
            dt { "Regel" } dd { (regel.navn()) " (versjon " (versjon) ")" }
            dt { "Hva regelen sjekker" } dd { (regel.beskrivelse()) }
            dt { "Utfall" } dd { (kode_tekst(regel, funn.kode)) }
            dt { "Alvorlighet" } dd { (alvorlighet_merke(funn.alvorlighet)) }
            @for (navn, verdi) in funn.detaljer.iter() {
                dt { (navn) } dd { (verdi) }
            }
        }
        h2 { "Meldinger" }
        p.dempet {
            "Meldingene regelen brukte. Første melding er den som sist bestemte funnet. "
            "Personer vises som bokstaver som bare gjelder på denne siden, og som ikke lagres."
        }
        div.tabell { table {
            thead { tr {
                th { "Topic" } th.tall { "Partisjon" } th.tall { "Offset" }
                th { "Tidspunkt (Kafka)" } th { "Meldingstype" } th { "Kilde" }
                (kolonne("Person", ulik_person))
                (kolonne("Utført av-type", ulik_type))
                (kolonne("Utført av", ulik_av))
                (kolonne("Utført tidspunkt", ulikt_tidspunkt))
                th { "Trace-ID" }
            } }
            tbody { @for rad in &rader {
                tr { (celler(rad, kafka_viewer)) }
            } }
        } }
        @if let Some(kontekst) = kontekst {
            (kontekst)
        }
    }
}

#[cfg(test)]
mod tests {
    use paw_rust_base::env::RuntimeEnv;

    use super::*;

    fn melding(id: i64, partisjon: i32, trace_id: Option<uuid::Uuid>) -> DetaljMelding {
        DetaljMelding {
            id: RecordMetadataId::new(id),
            topic: "paw.a-v1".into(),
            record_partition: partisjon,
            record_offset: id,
            record_timestamp_ms: None,
            meldingstype: None,
            kilde: None,
            trace_id,
            identitetsnummer: None,
            utfoert_tidspunkt_ms: None,
            utfoert_av_type: None,
            utfoert_av_id: None,
        }
    }

    #[test]
    fn meldinger_og_kontekst_lenker_trace_id_med_meldingens_partisjon() {
        let trace_id = uuid::Uuid::parse_str("0af7651916cd43dd8448eb211c80319c").unwrap();
        let viewer =
            KafkaViewerLenker::for_miljo(&RuntimeEnv::DevGcp, vec!["paw.a-v1".into()]).unwrap();
        let rader = vis_meldinger(
            &mut Pseudonymer::default(),
            &[RecordMetadataId::new(1)],
            vec![melding(1, 2, Some(trace_id))],
        );
        let html = celler(&rader[0], Some(&viewer)).into_string();
        assert!(html.contains("topic=paw.a-v1&amp;partisjon=2"));

        let html = kontekst_tabell(
            &mut Pseudonymer::default(),
            &[],
            KontekstVisning {
                nivaa: KontekstNivaa::Trace,
                sentrum: melding(2, 6, Some(trace_id)),
                kontekst: Kontekst {
                    foer: vec![melding(3, 7, None)],
                    etter: Vec::new(),
                    utelatt_foer: 0,
                    utelatt_etter: 0,
                },
            },
            Some(&viewer),
        )
        .into_string();
        assert!(html.contains("topic=paw.a-v1&amp;partisjon=6"));
        assert!(!html.contains("partisjon=7"));
    }
}
