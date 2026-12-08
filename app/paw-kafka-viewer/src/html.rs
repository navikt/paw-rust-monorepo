use maud::{DOCTYPE, Markup, html};

use crate::kafka_les::{Header, Hendelse, RåRecord, TopicOffsets};
use crate::web::{Offsetkolonne, Søkeparam};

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
.tema { float: right; margin: 0; padding: 0; border: 0; font-size: .875rem; }
.tema fieldset { border: 0; padding: 0; margin: 0; }
.tema legend { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
.tema label { margin: 0 0 0 .5rem; cursor: pointer; }
.tema button { margin-left: .5rem; font: inherit; padding: 0 .3rem; }
.js .tema button { display: none; }
.sok fieldset { border: 1px solid var(--kantlinje); margin: .5rem 0; }
.topic-felt { min-inline-size: 0; }
.topic-valg { display: grid; grid-template-columns: minmax(0, 1fr); gap: .5rem 1.5rem; }
.topic-valg label { display: flex; align-items: flex-start; gap: .5rem; min-width: 0; margin: 0; }
.topic-valg input { flex-shrink: 0; margin: .3em 0 0; }
.topic-valg span { min-width: 0; overflow-wrap: anywhere; }
.felt-trace, .felt-regex, .regex-hjelp, .regex-info { display: none; }
.sok:has(input[name="modus"][value="trace"]:checked) .felt-trace { display: inline-block; }
.sok:has(input[name="modus"][value="regex"]:checked) .felt-regex { display: inline-block; }
.sok:has(input[name="modus"][value="regex"]:checked) .regex-hjelp { display: block; }
.sok:has(input[name="modus"][value="regex"]:checked) .regex-info { display: block; }
.regex-info { max-width: 52rem; }
.regex-hjelp > summary { white-space: normal; overflow: visible; }
.regex-hjelp code { overflow-wrap: anywhere; }
.regex-eksempler { list-style: none; padding: 0; max-width: 52rem; }
.regex-eksempler > li { border: 1px solid var(--kantlinje); border-radius: .3rem; padding: 1rem; margin: 1rem 0; }
.regex-eksempler p { margin: .5rem 0; }
.regex-eksempler pre { margin: .5rem 0 1rem; padding: .75rem; white-space: pre-wrap; overflow-wrap: anywhere; }
.regex-eksempler .regex-uttrykk { border-left: .25rem solid var(--aktiv); font-size: 1.1rem; }
.sok:has(select[name="partisjon_modus"] option[value="alle"]:checked) .felt-partisjon { display: none; }
.slutten-info { display: none; max-width: 52rem; margin: .25rem 0; color: var(--dempet); }
.sok:has(input[name="startpunkt"][value="slutten"]:checked) .felt-offset { display: none; }
.sok:has(input[name="startpunkt"][value="slutten"]:checked) .slutten-info { display: block; }
label { display: inline-block; margin: .4rem 1rem .4rem 0; }
input, select, button { font: inherit; padding: .3rem; }
pre { overflow: auto; padding: 1rem; background: var(--flate); }
.fremdrift { color: var(--dempet); display: flex; gap: 1rem; align-items: center; margin: .2rem 0; }
.fremdrift .topic { min-width: 24rem; }
.fremdrift progress { flex: 1; accent-color: var(--aktiv); }
.oppsummering { font-weight: bold; }
.varsel { max-width: 52rem; border-left: .25rem solid var(--aktiv); padding: .5rem 1rem; background: var(--flate); }
details.treff { padding: .4rem 1rem; margin: .3rem 0; }
.record-metadata { display: flex; flex-wrap: wrap; gap: .5rem 1.5rem; margin: .75rem 0; }
.record-metadata > div { min-width: 0; max-width: 100%; }
.record-metadata dt { font-size: .875rem; color: var(--dempet); }
.record-metadata dd { margin: 0; white-space: pre-wrap; overflow-wrap: anywhere; }
.treff h3 { margin: .75rem 0 .25rem; font-size: 1rem; }
.treff > pre { margin: .25rem 0 .75rem; padding: .75rem; }
.treff table { max-width: 100%; }
.treff th { white-space: nowrap; }
.treff td { overflow-wrap: anywhere; }
summary { cursor: pointer; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
summary code { color: var(--dempet); }
.topic { font-weight: bold; }
table { border-collapse: collapse; }
th, td { padding: .25rem .75rem; border: 1px solid var(--kantlinje); text-align: left; }
.oppsett { display: grid; grid-template-columns: minmax(0, 3fr) minmax(16rem, 1fr); grid-template-rows: auto 1fr; column-gap: 1.5rem; }
.oppsett > form.sok { grid-column: 1; grid-row: 1; }
.oppsett > main { grid-column: 1; grid-row: 2; min-width: 0; }
.oppsett > .offsets { grid-column: 2; grid-row: 1 / span 2; align-self: start; }
.offsets { border: 1px solid var(--kantlinje); border-radius: .3rem; padding: 0 1rem; margin: 1rem 0; }
.offsets-topp { display: flex; justify-content: space-between; align-items: center; gap: 1rem; }
.offsets h2 { font-size: 1.1rem; }
.oppsett.uten-offsets { grid-template-columns: minmax(0, 1fr); }
.offsets table { width: 100%; margin: .5rem 0 1rem; font-variant-numeric: tabular-nums; }
.offsets caption { text-align: left; font-weight: bold; overflow-wrap: anywhere; }
.offsets td { text-align: right; }
.offsets .forklaring { color: var(--dempet); font-size: .875rem; }
@media (max-width: 60rem) {
    .oppsett { grid-template-columns: minmax(0, 1fr); grid-template-rows: none; }
    .oppsett > form.sok, .oppsett > main, .oppsett > .offsets { grid-column: 1; grid-row: auto; }
}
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

fn temavelger(valgt: Tema, offsetkolonne: Offsetkolonne) -> Markup {
    html! {
        form.tema method="post" action=(format!("/tema{}", offsetkolonne.query())) {
            fieldset {
                legend { "Tema" }
                @for tema in Tema::ALLE {
                    label {
                        input type="radio" name="tema" value=(tema.as_str()) checked[tema == valgt];
                        " " (tema.navn())
                    }
                }
                button type="submit" { "Bytt" }
            }
        }
    }
}

const MODUSER: [(&str, &str); 3] = [
    ("antall", "Alle meldinger"),
    ("trace", "Trace-id"),
    ("regex", "Regex på body"),
];

const REGEX_EKSEMPLER: [(&str, &str, &str); 6] = [
    (
        "(STARTET|STOPPET)",
        "Finner ett av alternativene: STARTET eller STOPPET.",
        r#"{"status":"STARTET"}"#,
    ),
    (
        "start.*slutt",
        "Finner start etterfulgt av slutt på samme linje. Mellom dem kan det være null eller flere tegn.",
        "start av behandling, deretter slutt",
    ),
    (
        "(?s)start.*slutt",
        "Som eksempelet over, men (?s) lar punktum også matche linjeskift.",
        "start av behandling\nslutt",
    ),
    (
        "(?i)feil",
        "Finner feil uavhengig av store og små bokstaver.",
        "Behandlingen FEILET",
    ),
    (
        r"versjon \d+",
        "Finner versjon, et mellomrom og ett eller flere sifre.",
        "Bruker versjon 12",
    ),
    (
        r"arbeid\.start",
        "Finner arbeid.start med et bokstavelig punktum. Uten omvendt skråstrek betyr punktum et vilkårlig tegn.",
        r#"{"hendelse":"arbeid.start"}"#,
    ),
];

fn regex_hjelp() -> Markup {
    html! {
        details.regex-hjelp {
            summary { "Hjelp med regex" }
            p {
                "Søket finner treff hvor som helst i body. Du trenger ikke "
                code { ".*" }
                " før og etter hele uttrykket."
            }
            ol.regex-eksempler {
                @for (uttrykk, forklaring, treff) in REGEX_EKSEMPLER {
                    li {
                        p { strong { "Regex" } }
                        pre.regex-uttrykk { code { (uttrykk) } }
                        p { strong { "Forklaring" } }
                        p { (forklaring) }
                        p { strong { "Gir treff i" } }
                        pre { code { (treff) } }
                    }
                }
            }
            p {
                code { "." } " betyr ett vilkårlig tegn, unntatt linjeskift. "
                code { "*" } " betyr null eller flere av tegnet eller gruppen foran. "
                "Bruk " code { ".*" } " for wildcard. " code { "*" } " alene er ugyldig."
            }
        }
    }
}

pub const TEMA_JS: &str = r#"document.documentElement.classList.add("js");
const temaskjema = document.querySelector("form.tema");
temaskjema?.addEventListener("change", () => temaskjema.requestSubmit());

const topicvalg = document.querySelector(".topic-valg");
if (topicvalg) {
    const labels = [...topicvalg.querySelectorAll("label")];
    const context = document.createElement("canvas").getContext("2d");
    const oppdaterKolonner = () => {
        if (!context || labels.length === 0) return;
        let kolonnebredde = 0;
        for (const label of labels) {
            const tekst = label.querySelector("span");
            const checkbox = label.querySelector("input");
            context.font = getComputedStyle(tekst).font;
            const bredde = context.measureText(tekst.textContent).width
                + checkbox.getBoundingClientRect().width
                + parseFloat(getComputedStyle(label).columnGap);
            kolonnebredde = Math.max(kolonnebredde, Math.ceil(bredde) + 2);
        }
        const gap = parseFloat(getComputedStyle(topicvalg).columnGap);
        const antall = Math.max(1, Math.min(labels.length,
            Math.floor((topicvalg.clientWidth + gap) / (kolonnebredde + gap))));
        const kolonner = `repeat(${antall}, minmax(0, 1fr))`;
        if (topicvalg.style.gridTemplateColumns !== kolonner) {
            topicvalg.style.gridTemplateColumns = kolonner;
        }
    };
    new ResizeObserver(oppdaterKolonner).observe(topicvalg);
    document.fonts.ready.then(oppdaterKolonner);
    oppdaterKolonner();
}
"#;

/// Gjør POST-svar om til en GET-oppføring i historikken, så reload ikke ber om
/// å sende skjemaet på nytt. Lastes `async` for å virke mens søket strømmer.
pub const HISTORIKK_JS: &str = r#"if (location.pathname !== "/trace") {
    const vis = location.pathname === "/offset"
        || new URLSearchParams(location.search).get("offsets") === "vis";
    history.replaceState(history.state, "", vis ? "/?offsets=vis" : "/");
}
"#;

pub fn side(topics: &[String], p: &Søkeparam, tema: Tema) -> String {
    side_med_varsel(topics, p, tema, None, None)
}

pub fn side_med_varsel(
    topics: &[String],
    p: &Søkeparam,
    tema: Tema,
    varsel: Option<&str>,
    offsets: Option<&[TopicOffsets]>,
) -> String {
    html! {
        (DOCTYPE)
        html lang="nb" data-tema=(tema.as_str()) {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                title { "Kafka-viewer" }
                link rel="stylesheet" href="/static/app.css";
                script src="/static/historikk.js" async {}
                script src="/static/tema.js" defer {}
            }
            body {
                (temavelger(tema, p.offsetkolonne))
                h1 { "Kafka-viewer" }
                @if let Some(varsel) = varsel {
                    p.varsel role="status" { (varsel) }
                }
                div.oppsett.uten-offsets[p.offsetkolonne == Offsetkolonne::Skjult] {
                    form.sok id="sok-skjema" method="post" action=(format!("/sok{}", p.offsetkolonne.query())) {
                        fieldset.topic-felt {
                            legend { "Topics" }
                            div.topic-valg {
                                @for option in topics {
                                    label {
                                        input type="checkbox" name="topic" value=(option) checked[p.topics.contains(option)];
                                        span { (option) }
                                    }
                                }
                            }
                        }
                        label {
                            "Partisjoner "
                            select name="partisjon_modus" {
                                option value="en" selected[p.partisjon_modus == "en"] { "Én partisjon" }
                                option value="alle" selected[p.partisjon_modus == "alle"] { "Alle partisjoner" }
                            }
                        }
                        label.felt-partisjon {
                            "Partisjonsnummer "
                            input name="partisjon" type="number" min="0" value=(p.partisjon);
                            " Brukes bare ved søk i én partisjon."
                        }
                        fieldset.startpunkt {
                            legend { "Startpunkt" }
                            label {
                                input type="radio" name="startpunkt" value="offset" checked[p.startpunkt == "offset"];
                                " Fra offset"
                            }
                            label {
                                input type="radio" name="startpunkt" value="slutten" checked[p.startpunkt == "slutten"];
                                " Fra slutten"
                            }
                            label.felt-offset { "Offset " input name="fra_offset" type="number" min="0" value=(p.fra_offset) required; }
                            p.slutten-info {
                                "Leser de siste offsetene i hver partisjon, like mange som «Maks treff per topic». "
                                "Compacted topics har hull i offsetene og kan gi færre meldinger."
                            }
                        }
                        label { "Maks treff per topic " input name="maks_treff" type="number" min="1" value=(p.maks_treff) required; }
                        fieldset.modus {
                            legend { "Modus" }
                            @for (verdi, navn) in MODUSER {
                                label {
                                    input type="radio" name="modus" value=(verdi) checked[p.modus == verdi];
                                    " " (navn)
                                }
                            }
                        }
                        label.felt-trace { "Trace-id " input name="trace_id" pattern="[0-9a-f]{32}" size="34" value=(p.trace_id); }
                        label.felt-regex { "Regex " input name="regex" maxlength="1000" size="40" value=(p.regex); }
                        p.regex-info {
                            "Søket kjøres før formatering for visning. Avro-objekter søkes som kompakt JSON, "
                            "mens tekstmeldinger søkes slik de er mottatt. Bare treff formateres. "
                            "Ikke baser uttrykket på innrykk eller linjeskift i resultatvisningen."
                        }
                        (regex_hjelp())
                        button type="submit" { "Søk" }
                        " "
                        button type="submit" formaction="/offset" formnovalidate { "Vis offset" }
                        " "
                        button type="submit" formaction=(format!("/{}", p.offsetkolonne.query())) formnovalidate { "Avbryt" }
                    }
                    @if p.offsetkolonne == Offsetkolonne::Vis {
                        (offsets_html(offsets))
                    }
                    main id="resultater" {}
                }
            }
        }
    }
    .into_string()
}

pub fn side_start(
    topics: &[String],
    p: &Søkeparam,
    tema: Tema,
    offsets: Option<&[TopicOffsets]>,
) -> String {
    let mut hel = side_med_varsel(topics, p, tema, None, offsets);
    if hel.ends_with(sideslutt()) {
        hel.truncate(hel.len() - sideslutt().len());
    }
    hel
}

fn offsets_html(offsets: Option<&[TopicOffsets]>) -> Markup {
    html! {
        aside.offsets aria-labelledby="offsets-tittel" {
            div.offsets-topp {
                h2 id="offsets-tittel" { "Siste offset" }
                button type="submit" form="sok-skjema" formaction="/" formnovalidate { "Skjul" }
            }
            @match offsets {
                None => p { "Velg topics og trykk «Vis offset»." },
                Some(offsets) => {
                    @for topic in offsets {
                        @match &topic.resultat {
                            Ok(partisjoner) => table {
                                caption { (topic.topic) }
                                thead {
                                    tr {
                                        th scope="col" { "Partisjon" }
                                        th scope="col" { "Low" }
                                        th scope="col" { "High" }
                                    }
                                }
                                tbody {
                                    @for p in partisjoner {
                                        tr {
                                            td { (p.partisjon) }
                                            td { (p.low) }
                                            td { (p.high) }
                                        }
                                    }
                                }
                            },
                            Err(årsak) => p {
                                strong { (topic.topic) }
                                ": " (årsak.melding())
                            },
                        }
                    }
                    p.forklaring {
                        "Low er første tilgjengelige offset. "
                        "High er neste offset som skrives (siste offset + 1)."
                    }
                }
            }
        }
    }
}

fn record_html(record: &RåRecord) -> Markup {
    html! {
        details class="treff" {
            summary {
                span class="topic" { (record.topic) }
                " · partisjon " (record.partisjon)
                " · " (record.tidspunkt.as_deref().unwrap_or("ukjent"))
                " · offset " (record.offset)
                " · " code { (utdrag(&record.verdi)) }
            }
            dl.record-metadata {
                div {
                    dt { "Tidspunkt" }
                    dd { (record.tidspunkt.as_deref().unwrap_or("ukjent")) }
                }
                div {
                    dt { "Partisjon" }
                    dd { (record.partisjon) }
                }
                div {
                    dt { "Key" }
                    dd { code { (record.nokkel) } }
                }
            }
            h3 { "Headere" }
            (headere_html(&record.headere))
            h3 { "Value" }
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
    let mut utdrag = String::new();
    let mut lengde = 0;

    for ord in verdi.split_whitespace() {
        if !utdrag.is_empty() {
            if lengde == 2000 {
                utdrag.push('…');
                return utdrag;
            }
            utdrag.push(' ');
            lengde += 1;
            if lengde == 2000 {
                utdrag.push('…');
                return utdrag;
            }
        }

        let mut tegn = ord.chars();
        for tegn_i_ord in tegn.by_ref().take(2000 - lengde) {
            utdrag.push(tegn_i_ord);
            lengde += 1;
        }
        if tegn.next().is_some() {
            utdrag.push('…');
            return utdrag;
        }
    }

    utdrag
}

pub fn sortert_treff(mut records: Vec<RåRecord>) -> String {
    records.sort_by_key(|r| (r.tidspunkt_ms, r.offset));
    html! {
        h2 { "Treff sortert på tidspunkt" }
        @for record in &records { (record_html(record)) }
    }
    .into_string()
}

pub fn oppsummering(
    tid: std::time::Duration,
    skannet: u64,
    treff: u64,
    ufullstendig: bool,
) -> String {
    let sekunder = format!("{:.1}", tid.as_secs_f64()).replace('.', ",");
    html! {
        p class="oppsummering" {
            @if ufullstendig {
                "Søket er ufullstendig. "
            } @else {
                "Søket er ferdig. "
            }
            "Brukte " (sekunder) " s. Skannet " (skannet) " meldinger, " (treff) " treff."
        }
    }
    .into_string()
}

pub fn sideslutt() -> &'static str {
    "</main></div></body></html>"
}

/// Hver fremdrift er et nytt element i strømmen. CSS skjuler alle unntatt det
/// siste per søk (`.f{indeks}`), så det ser ut som én oppdatert progressbar.
pub fn status(indeks: usize, topic: &str, partisjon: Option<i32>, hendelse: Hendelse) -> String {
    let (verdi, maks, tekst) = match hendelse {
        Hendelse::Fremdrift {
            start,
            offset,
            high,
            ..
        } => (
            (offset - start).max(0),
            (high - start).max(1),
            format!("offset {offset} av {high}"),
        ),
        Hendelse::Ferdig { skannet, treff, .. } => (
            1,
            1,
            format!("ferdig, skannet {skannet} meldinger, {treff} treff"),
        ),
        Hendelse::Feil { årsak, .. } => (0, 1, årsak.melding().to_string()),
        Hendelse::Treff(_) => return String::new(),
    };
    let navn = partisjon.map_or_else(|| topic.to_string(), |p| format!("{topic}::{p}"));
    html! {
        link rel="stylesheet" href=(format!("/static/app.css?status_indeks={indeks}"));
        div class=(format!("fremdrift f{indeks}")) {
            span class="topic" { (navn) }
            progress aria-label=(format!("Fremdrift for {navn}")) value=(verdi) max=(maks) {}
            span { (tekst) }
        }
    }
    .into_string()
}

pub fn css() -> &'static str {
    CSS
}

pub fn status_css(indeks: usize) -> String {
    format!(".f{indeks}:has(~ .f{indeks}) {{ display: none; }}")
}

#[cfg(test)]
mod tests {
    use super::{
        Tema, offsets_html, oppsummering, side, side_med_varsel, side_start, sideslutt, status,
        utdrag,
    };
    use crate::kafka_les::{Feilårsak, Hendelse, PartisjonOffset, TopicOffsets};
    use crate::web::{Offsetkolonne, Søkeparam};

    #[test]
    fn side_start_sammen_med_sideslutt_gir_hel_side() {
        let topics = vec!["topic".to_string()];
        let param = Søkeparam::default();
        let start = side_start(&topics, &param, Tema::Auto, None);

        assert_eq!(
            format!("{start}{}", sideslutt()),
            side(&topics, &param, Tema::Auto)
        );
    }

    fn offsets() -> Vec<TopicOffsets> {
        vec![
            TopicOffsets {
                topic: "<topic-a>".into(),
                resultat: Ok(vec![
                    PartisjonOffset {
                        partisjon: 0,
                        low: 3,
                        high: 17,
                    },
                    PartisjonOffset {
                        partisjon: 1,
                        low: 0,
                        high: 42,
                    },
                ]),
            },
            TopicOffsets {
                topic: "topic-b".into(),
                resultat: Err(Feilårsak::Watermarks),
            },
        ]
    }

    #[test]
    fn offsetvisning_viser_low_og_high_for_alle_partisjoner_og_feil() {
        let rendered = offsets_html(Some(&offsets())).into_string();

        assert!(rendered.contains("<caption>&lt;topic-a&gt;</caption>"));
        assert!(!rendered.contains("<topic-a>"));
        assert!(rendered.contains("<td>0</td><td>3</td><td>17</td>"));
        assert!(rendered.contains("<td>1</td><td>0</td><td>42</td>"));
        assert!(rendered.contains("<strong>topic-b</strong>: Kafka-offset kunne ikke hentes"));
        assert!(!rendered.contains("Antall"));
    }

    #[test]
    fn offsetvisning_uten_data_viser_hint() {
        let rendered = offsets_html(None).into_string();

        assert!(rendered.contains("Velg topics og trykk «Vis offset»."));
        assert!(!rendered.contains("<table"));
    }

    #[test]
    fn offsetvisning_ligger_for_resultatene_i_strommet_start() {
        let topics = vec!["topic".to_string()];
        let param = Søkeparam {
            offsetkolonne: Offsetkolonne::Vis,
            ..Søkeparam::default()
        };
        let offsets = offsets();
        let start = side_start(&topics, &param, Tema::Auto, Some(&offsets));

        let aside = start.find("<aside").expect("aside finnes");
        let main = start.find("<main").expect("main finnes");
        assert!(aside < main);
        assert!(start.contains("</aside>"));
        assert_eq!(
            format!("{start}{}", sideslutt()),
            side_med_varsel(&topics, &param, Tema::Auto, None, Some(&offsets))
        );
    }

    #[test]
    fn bevarer_partisjonsvalg_og_escaper_status_for_mange_nokler() {
        let topics = vec!["<topic>".to_string()];
        let param = Søkeparam {
            partisjon: "7".into(),
            partisjon_modus: "alle".into(),
            ..Søkeparam::default()
        };
        let rendered = side(&topics, &param, Tema::Auto);
        assert!(rendered.contains("value=\"alle\" selected"));
        assert!(rendered.contains("value=\"7\""));
        assert!(rendered.contains("Brukes bare ved søk i én partisjon."));
        assert!(
            !rendered.contains("name=\"partisjon\" type=\"number\" min=\"0\" value=\"7\" required")
        );
        assert!(rendered.contains("&lt;topic&gt;"));

        let event = Hendelse::Feil {
            indeks: 0,
            partisjon: Some(3),
            status_indeks: 70,
            skannet: 0,
            årsak: Feilårsak::Oppstartsfrist,
        };
        let progress = status(70, "<topic>", Some(3), event);
        assert!(progress.contains("&lt;topic&gt;::3"));
        assert!(progress.contains("href=\"/static/app.css?status_indeks=70\""));
        assert!(!progress.contains("<style"));
        assert!(progress.contains("aria-label=\"Fremdrift for &lt;topic&gt;::3\""));
        assert!(progress.contains("Tidsfristen for Kafka-oppstart utløp"));
    }

    #[test]
    fn fremdrift_regnes_fra_partisjonens_startoffset() {
        let event = Hendelse::Fremdrift {
            indeks: 0,
            partisjon: Some(1),
            status_indeks: 4,
            start: 100,
            offset: 150,
            high: 200,
        };
        let progress = status(4, "topic", Some(1), event);
        assert!(progress.contains("value=\"50\" max=\"100\""));
        assert!(progress.contains("offset 150 av 200"));
    }

    #[test]
    fn laster_historikkskript_asynkront() {
        let rendered = side(&[], &Søkeparam::default(), Tema::Auto);
        assert!(rendered.contains("<script src=\"/static/historikk.js\" async></script>"));
    }

    #[test]
    fn bevarer_valgt_startpunkt() {
        let param = Søkeparam {
            startpunkt: "slutten".into(),
            ..Søkeparam::default()
        };
        let rendered = side(&[], &param, Tema::Auto);
        assert!(rendered.contains("value=\"slutten\" checked"));
        assert!(!rendered.contains("value=\"offset\" checked"));

        let standard = side(&[], &Søkeparam::default(), Tema::Auto);
        assert!(standard.contains("value=\"offset\" checked"));
    }

    #[test]
    fn offsetkolonne_er_skjult_som_standard_og_apen_holdes_i_query() {
        let skjult = side(&[], &Søkeparam::default(), Tema::Auto);
        assert!(!skjult.contains("<aside"));
        assert!(skjult.contains("class=\"oppsett uten-offsets\""));
        assert!(skjult.contains("action=\"/sok\""));
        assert!(skjult.contains("action=\"/tema\""));
        assert!(skjult.contains("formaction=\"/\" formnovalidate>Avbryt"));
        assert!(skjult.contains("formaction=\"/offset\" formnovalidate>Vis offset"));

        let synlig = Søkeparam {
            offsetkolonne: Offsetkolonne::Vis,
            ..Søkeparam::default()
        };
        let rendered = side(&[], &synlig, Tema::Auto);
        assert!(rendered.contains("<aside"));
        assert!(rendered.contains("class=\"oppsett\""));
        assert!(rendered.contains("action=\"/sok?offsets=vis\""));
        assert!(rendered.contains("action=\"/tema?offsets=vis\""));
        assert!(rendered.contains("formaction=\"/?offsets=vis\" formnovalidate>Avbryt"));
        assert!(rendered.contains("form=\"sok-skjema\" formaction=\"/\" formnovalidate>Skjul"));
    }

    #[test]
    fn status_css_skjuler_bare_eldre_rader_med_samme_statusindeks() {
        assert_eq!(super::status_css(70), ".f70:has(~ .f70) { display: none; }");
        assert_eq!(
            super::status_css(usize::MAX),
            format!(
                ".f{}:has(~ .f{}) {{ display: none; }}",
                usize::MAX,
                usize::MAX
            )
        );
    }

    #[test]
    fn partisjonsfelt_skjules_med_css_når_alle_er_valgt() {
        let param = Søkeparam {
            partisjon_modus: "alle".into(),
            ..Søkeparam::default()
        };
        let rendered = side(&[], &param, Tema::Auto);
        assert!(rendered.contains("value=\"alle\" selected"));
        assert!(rendered.contains("<label class=\"felt-partisjon\">"));
        assert!(super::css().contains(
            ".sok:has(select[name=\"partisjon_modus\"] option[value=\"alle\"]:checked) .felt-partisjon { display: none; }"
        ));

        let standard = side(&[], &Søkeparam::default(), Tema::Auto);
        assert!(standard.contains("value=\"en\" selected"));
        assert!(!standard.contains("value=\"alle\" selected"));
    }

    #[test]
    fn topicrutenett_bevarer_navn_rekkefølge_og_valgte_topics() {
        let topics = vec!["kort".to_string(), format!("langt-{}", "topic".repeat(30))];
        let param = Søkeparam {
            topics: vec![topics[1].clone()],
            ..Søkeparam::default()
        };
        let rendered = side(&topics, &param, Tema::Auto);
        assert!(rendered.contains(
            "<fieldset class=\"topic-felt\"><legend>Topics</legend><div class=\"topic-valg\">"
        ));
        assert!(rendered.contains("value=\"kort\"><span>kort</span>"));
        assert!(rendered.contains(&format!(
            "value=\"{}\" checked><span>{}</span>",
            topics[1], topics[1]
        )));
        assert!(
            rendered.find("<span>kort</span>").unwrap()
                < rendered
                    .find(&format!("<span>{}</span>", topics[1]))
                    .unwrap()
        );
        assert!(super::css().contains(".topic-felt { min-inline-size: 0; }"));
        assert!(
            super::css().contains(".topic-valg span { min-width: 0; overflow-wrap: anywhere; }")
        );
        assert!(
            side(&[], &Søkeparam::default(), Tema::Auto)
                .contains("<div class=\"topic-valg\"></div>")
        );
    }

    #[test]
    fn regex_hjelp_er_sammenleggbar_og_vises_bare_i_regexmodus() {
        let param = Søkeparam {
            modus: "regex".into(),
            ..Søkeparam::default()
        };
        let rendered = side(&[], &param, Tema::Auto);
        assert!(rendered.contains("value=\"regex\" checked"));
        assert!(
            rendered.contains("<details class=\"regex-hjelp\"><summary>Hjelp med regex</summary>")
        );
        assert!(
            super::css()
                .contains(".felt-trace, .felt-regex, .regex-hjelp, .regex-info { display: none; }")
        );
        assert!(super::css().contains(
            ".sok:has(input[name=\"modus\"][value=\"regex\"]:checked) .regex-info { display: block; }"
        ));
        let info_posisjon = rendered.find("<p class=\"regex-info\">").unwrap();
        let hjelp_posisjon = rendered.find("<details class=\"regex-hjelp\">").unwrap();
        assert!(info_posisjon < hjelp_posisjon);
        assert!(rendered.contains("Avro-objekter søkes som kompakt JSON"));
        assert!(rendered.contains("tekstmeldinger søkes slik de er mottatt"));
        assert!(super::css().contains(
            ".sok:has(input[name=\"modus\"][value=\"regex\"]:checked) .regex-hjelp { display: block; }"
        ));
        assert_eq!(rendered.matches("<pre class=\"regex-uttrykk\">").count(), 6);
        assert_eq!(rendered.matches("<strong>Forklaring</strong>").count(), 6);
        assert_eq!(rendered.matches("<strong>Gir treff i</strong>").count(), 6);
        assert!(!rendered.contains("denne teksten også"));
    }

    #[test]
    fn regexeksemplene_matcher_slik_hjelpeteksten_beskriver() {
        let negative = [
            r#"{"status":"VENTER"}"#,
            "start\nslutt",
            "slutt før start",
            "Behandlingen gikk bra",
            "versjon tolv",
            "arbeidXstart",
        ];
        for ((uttrykk, _, treff), ikke_treff) in super::REGEX_EKSEMPLER.iter().zip(negative) {
            let regex = crate::web::bygg_regex(uttrykk).unwrap();
            assert!(regex.is_match(treff), "{uttrykk} skal matche {treff:?}");
            assert!(
                !regex.is_match(ikke_treff),
                "{uttrykk} skal ikke matche {ikke_treff:?}"
            );
        }
        assert!(
            crate::web::bygg_regex(super::REGEX_EKSEMPLER[0].0)
                .unwrap()
                .is_match(r#"{"status":"STOPPET"}"#)
        );
        assert!(
            crate::web::bygg_regex(super::REGEX_EKSEMPLER[1].0)
                .unwrap()
                .is_match("startslutt")
        );
        assert!(
            crate::web::bygg_regex(super::REGEX_EKSEMPLER[0].0)
                .unwrap()
                .is_match("Behandlingen er STARTET i dag")
        );
        assert!(
            !crate::web::bygg_regex(super::REGEX_EKSEMPLER[1].0)
                .unwrap()
                .is_match("start\nslutt")
        );
        assert!(
            crate::web::bygg_regex(super::REGEX_EKSEMPLER[2].0)
                .unwrap()
                .is_match("start\nslutt")
        );
    }

    #[test]
    fn treff_samler_metadata_og_beholder_headere_og_value_separat() {
        let mut record = crate::kafka_les::RåRecord {
            topic: "test-topic".into(),
            tidspunkt_ms: Some(0),
            offset: 42,
            partisjon: 2,
            tidspunkt: Some("2026-12-03T12:34:56+00:00".into()),
            headere: vec![crate::kafka_les::Header {
                navn: "test-header".into(),
                verdi: "headerverdi".into(),
            }],
            nokkel: i64::MIN.to_string(),
            verdi: "{\"status\":\"STARTET\"}".into(),
        };
        let rendered = super::record_html(&record).into_string();
        assert!(rendered.contains(
            "<dl class=\"record-metadata\"><div><dt>Tidspunkt</dt><dd>2026-12-03T12:34:56+00:00</dd></div><div><dt>Partisjon</dt><dd>2</dd></div><div><dt>Key</dt><dd><code>-9223372036854775808</code></dd></div></dl>"
        ));
        assert!(rendered.contains("</dl><h3>Headere</h3><table>"));
        assert!(rendered.contains("<th>test-header</th><td>headerverdi</td>"));
        assert!(rendered.contains("<h3>Value</h3><pre>"));
        assert!(!rendered.contains("<h4>Key</h4>"));

        record.tidspunkt = None;
        record.nokkel = format!("<{}>", "lang-key".repeat(100));
        let rendered = super::record_html(&record).into_string();
        assert!(rendered.contains("<dt>Tidspunkt</dt><dd>ukjent</dd>"));
        assert!(rendered.contains(&format!("<code>&lt;{}&gt;</code>", "lang-key".repeat(100))));
        assert!(super::css().contains(".record-metadata { display: flex; flex-wrap: wrap;"));
    }

    #[test]
    fn sluttstatus_viser_delvis_feil() {
        assert!(oppsummering(std::time::Duration::ZERO, 4, 2, true).contains("ufullstendig"));
        assert!(oppsummering(std::time::Duration::ZERO, 4, 2, false).contains("ferdig"));
    }

    #[test]
    fn utdrag_normaliserer_whitespace_og_begrenser_antall_tegn() {
        assert_eq!(utdrag("  en\n to\t tre  "), "en to tre");

        let nøyaktig_2000 = "a".repeat(2000);
        assert_eq!(utdrag(&nøyaktig_2000), nøyaktig_2000);

        let over_2000 = "ø".repeat(2001);
        assert_eq!(utdrag(&over_2000), format!("{}…", "ø".repeat(2000)));
    }
}
