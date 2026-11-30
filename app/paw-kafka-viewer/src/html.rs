use maud::{DOCTYPE, Markup, html};

use crate::kafka_les::{Header, Hendelse, RåRecord};
use crate::web::Søkeparam;

pub const CSS: &str = r#"
:root { color-scheme: light dark; }
:root[data-tema="lys"] { color-scheme: light; }
:root[data-tema="mork"] { color-scheme: dark; }
:root {
    --bakgrunn: light-dark(#fff, #181a1d);
    --tekst: light-dark(#23262a, #f1f3f5);
    --dempet: light-dark(#5d6570, #aab1ba);
    --kantlinje: light-dark(#cfd3d8, #737b85);
    --flate: light-dark(#f1f3f5, #30353b);
    --aktiv: light-dark(#0063c1, #9ecbff);
}
body { margin: 1rem 1.5rem; font: 1rem/1.5 system-ui, sans-serif; background: var(--bakgrunn); color: var(--tekst); }
a { color: var(--aktiv); }
form, .treff { border: 1px solid var(--kantlinje); border-radius: .3rem; padding: 1rem; margin: 1rem 0; }
form.tema { border: none; padding: 0; margin: 0 0 1rem; }
form.tema fieldset { border: none; padding: 0; margin: 0; display: flex; gap: .5rem; align-items: center; }
label { display: inline-block; margin: .4rem 1rem .4rem 0; }
input, select, button { font: inherit; padding: .3rem; }
pre { overflow: auto; padding: 1rem; background: var(--flate); }
.fremdrift { color: var(--dempet); display: flex; gap: 1rem; align-items: center; margin: .2rem 0; }
.fremdrift .topic { min-width: 24rem; }
.fremdrift progress { flex: 1; accent-color: var(--aktiv); }
.oppsummering { font-weight: bold; }
details.treff { padding: .4rem 1rem; margin: .3rem 0; }
summary { cursor: pointer; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.skjemaer { display: grid; grid-template-columns: repeat(auto-fit, minmax(36rem, 1fr)); gap: 0 1rem; }
summary code { color: var(--dempet); }
.topic { font-weight: bold; }
table { border-collapse: collapse; }
th, td { padding: .25rem .75rem; border: 1px solid var(--kantlinje); text-align: left; }
"#;

/// Fargetema. `Auto` følger nettleseren.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tema {
    Lys,
    Mork,
    #[default]
    Auto,
}

impl Tema {
    pub const ALLE: [Tema; 3] = [Self::Lys, Self::Mork, Self::Auto];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lys => "lys",
            Self::Mork => "mork",
            Self::Auto => "auto",
        }
    }

    fn navn(self) -> &'static str {
        match self {
            Self::Lys => "Lys",
            Self::Mork => "Mørk",
            Self::Auto => "Auto",
        }
    }

    pub fn fra_cookie_header(header: Option<&str>) -> Self {
        header
            .into_iter()
            .flat_map(|h| h.split(';'))
            .filter_map(|par| par.trim().split_once('='))
            .find(|(navn, _)| *navn == "tema")
            .and_then(|(_, verdi)| Self::ALLE.into_iter().find(|t| t.as_str() == verdi))
            .unwrap_or_default()
    }
}

fn temavelger(valgt: Tema) -> Markup {
    html! {
        form.tema method="post" action="/tema" {
            fieldset {
                legend { "Tema" }
                @for tema in Tema::ALLE {
                    label {
                        input type="radio" name="tema" value=(tema.as_str()) checked[tema == valgt];
                        " " (tema.navn())
                    }
                }
                button type="submit" { "Bytt tema" }
            }
        }
    }
}

pub fn startside(
    topics: &[String],
    p: &Søkeparam,
    valgte: &[String],
    avbryt: Option<&str>,
    tema: Tema,
) -> String {
    let (topic, partisjon, fra_offset, maks_treff, trace_id, regex) = (
        &p.topic,
        &p.partisjon,
        &p.fra_offset,
        &p.maks_treff,
        &p.trace_id,
        &p.regex,
    );
    html! {
        (DOCTYPE)
        html lang="nb" data-tema=(tema.as_str()) {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                title { "Kafka-viewer" }
                link rel="stylesheet" href="/static/app.css";
            }
            body {
                h1 { "Kafka-viewer" }
                (temavelger(tema))
                div class="skjemaer" {
                    form method="post" action="/les" {
                        h2 { "Søk i én partisjon" }
                        label for="topic" { "Topic" }
                        select id="topic" name="topic" {
                            @for option in topics {
                                option value=(option) selected[option == topic] { (option) }
                            }
                        }
                        label for="partisjon" { "Partisjon" }
                        input id="partisjon" name="partisjon" type="number" value=(partisjon) required;
                        label for="fra_offset" { "Fra offset" }
                        input id="fra_offset" name="fra_offset" type="number" value=(fra_offset) required;
                        label for="maks_treff" { "Maks treff" }
                        input id="maks_treff" name="maks_treff" type="number" value=(maks_treff) required;
                        label for="modus" { "Modus" }
                        select id="modus" name="modus" {
                            option value="antall" selected[p.modus == "antall"] { "Alle meldinger" }
                            option value="trace" selected[p.modus == "trace"] { "Trace-id" }
                            option value="regex" selected[p.modus == "regex"] { "Regex på body" }
                        }
                        label for="trace_id" { "Trace-id" }
                        input id="trace_id" name="trace_id" pattern="[0-9a-f]{32}" value=(trace_id);
                        label for="regex" { "Regex" }
                        input id="regex" name="regex" value=(regex);
                        button type="submit" { "Les" }
                    }
                    form method="get" action="/trace" {
                        h2 { "Søk i flere topics etter trace-id" }
                        label for="trace_id_topics" { "Trace-id" }
                        input id="trace_id_topics" name="trace_id" pattern="[0-9a-f]{32}" value=(trace_id) required;
                        label for="trace_partisjon" { "Partisjon" }
                        input id="trace_partisjon" name="partisjon" type="number" value=(partisjon) required;
                        label for="trace_offset" { "Fra offset" }
                        input id="trace_offset" name="fra_offset" type="number" value=(fra_offset) required;
                        label for="trace_max" { "Maks treff per topic" }
                        input id="trace_max" name="maks_treff" type="number" value=(maks_treff) required;
                        fieldset {
                            legend { "Topics" }
                            @for option in topics {
                                label {
                                    input type="checkbox" name="topic" value=(option) checked[valgte.contains(option)];
                                    (option)
                                }
                            }
                        }
                        button type="submit" { "Søk i topics" }
                    }
                }
                @if let Some(avbryt) = avbryt {
                    p { a href=(avbryt) { "Avbryt" } }
                }
                main id="resultater" {}
            }
        }
    }
    .into_string()
}

pub fn treff(record: &RåRecord) -> String {
    record_html(record).into_string()
}

fn record_html(record: &RåRecord) -> Markup {
    html! {
        details class="treff" {
            summary {
                span class="topic" { (record.topic) }
                " · " (record.tidspunkt.as_deref().unwrap_or("ukjent"))
                " · offset " (record.offset)
                " · " code { (utdrag(&record.verdi)) }
            }
            table {
                tbody {
                    tr { th { "Partisjon" } td { (record.partisjon) } }
                    tr { th { "Tidspunkt" } td { (record.tidspunkt.as_deref().unwrap_or("ukjent")) } }
                }
            }
            h4 { "Headere" }
            (headere_html(&record.headere))
            h4 { "Key" }
            pre { (record.nokkel) }
            h4 { "Value" }
            pre { (record.verdi) }
        }
    }
}

fn headere_html(headere: &[Header]) -> Markup {
    html! {
        table {
            tbody {
                @for header in headere {
                    tr { th { (header.navn) } td { (header.verdi) } }
                }
            }
        }
    }
}

fn utdrag(verdi: &str) -> String {
    let flat: String = verdi.split_whitespace().collect::<Vec<_>>().join(" ");
    match flat.char_indices().nth(2000) {
        Some((i, _)) => format!("{}…", &flat[..i]),
        None => flat,
    }
}

pub fn sortert_treff(mut records: Vec<RåRecord>) -> String {
    records.sort_by_key(|r| (r.tidspunkt_ms, r.offset));
    html! {
        h2 { "Treff sortert på tidspunkt" }
        @for record in &records { (record_html(record)) }
    }
    .into_string()
}

pub fn oppsummering(tid: std::time::Duration, skannet: u64, treff: u64) -> String {
    let sekunder = format!("{:.1}", tid.as_secs_f64()).replace('.', ",");
    html! {
        p class="oppsummering" {
            "Ferdig på " (sekunder) " s. Skannet " (skannet) " meldinger, " (treff) " treff."
        }
    }
    .into_string()
}

pub fn sideslutt() -> &'static str {
    "</main></body></html>"
}

/// Hver fremdrift er et nytt element i strømmen. CSS skjuler alle unntatt det
/// siste per søk (`.f{indeks}`), så det ser ut som én oppdatert progressbar.
pub fn status(indeks: usize, topic: &str, fra: i64, hendelse: Hendelse) -> String {
    let (verdi, maks, tekst) = match hendelse {
        Hendelse::Fremdrift { offset, high } => (
            (offset - fra).max(0),
            (high - fra).max(1),
            format!("offset {offset} av {high}"),
        ),
        Hendelse::Ferdig { skannet, treff } => (
            1,
            1,
            format!("ferdig, skannet {skannet} meldinger, {treff} treff"),
        ),
        Hendelse::Feil => (0, 1, "Kafka-lesingen feilet".to_string()),
        Hendelse::Treff(_) => return String::new(),
    };
    html! {
        div class=(format!("fremdrift f{indeks}")) {
            span class="topic" { (topic) }
            progress value=(verdi) max=(maks) {}
            span { (tekst) }
        }
    }
    .into_string()
}

pub fn css() -> &'static str {
    static CSS_MED_FREMDRIFT: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        let mut css = CSS.to_string();
        for i in 0..64 {
            css.push_str(&format!(".f{i}:has(~ .f{i}) {{ display: none; }}\n"));
        }
        css
    });
    &CSS_MED_FREMDRIFT
}
