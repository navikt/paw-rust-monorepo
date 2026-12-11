//! HTML for Innsyn-fanen og feilsidene til uttrekkene.

use maud::{Markup, html};

use super::aarsak::MAKS_TEGN;

pub const STI_UTTREKK: &str = "/stats/innsyn/uttrekk";
const STI_FANE: &str = "/stats/?fane=innsyn";

/// Innholdet i fanen. Skjemaet bruker POST, så identitetsnummeret ikke havner
/// i URL-en, nettleserhistorikken eller tilgangslogger.
pub fn fane(nav_ident: Option<&str>) -> Markup {
    html! {
        h2 { "Innsyn" }
        p {
            "Her kan du hente det registeret har om en person, for eksempel når personen ber om innsyn."
        }
        p {
            "Bruk personens gjeldende identitetsnummer. Uttrekket omfatter også "
            "hendelser knyttet til tidligere identitetsnumre som er koblet til "
            "personen i hendelsesloggen."
        }
        form.innsyn method="post" action=(STI_UTTREKK) {
            label for="identitetsnummer" { "Identitetsnummer (11 siffer)" }
            input #identitetsnummer name="identitetsnummer" type="text"
                inputmode="numeric" autocomplete="off" spellcheck="false" required;
            label for="aarsak" { "Årsak" }
            p #aarsak-hjelp {
                "Står i sporingsloggen som «Uttrekk av data: <årsak>». Oppgi for eksempel "
                "Jira-sak eller saksnummer. Ikke skriv identitetsnummer eller andre "
                "personopplysninger her."
            }
            input #aarsak name="aarsak" type="text" autocomplete="off"
                maxlength=(MAKS_TEGN) aria-describedby="aarsak-hjelp" required;
            fieldset.format {
                legend { "Format" }
                label {
                    input name="format" type="radio" value="json" checked;
                    " JSON"
                }
                label {
                    input name="format" type="radio" value="csv";
                    " CSV for Excel"
                }
            }
            p {
                @if let Some(nav_ident) = nav_ident {
                    strong { "Forespørselen logges i auditloggen på " (nav_ident) "." }
                    " Før vi henter data, registrerer vi hvem du ber om opplysninger om og årsaken du oppgir. "
                    "Hvis vi ikke kan logge forespørselen, stopper uttrekket."
                } @else {
                    strong { "Forespørselen logges i auditloggen i innloggede miljøer." }
                }
            }
            button type="submit" { "Last ned uttrekk" }
        }
        details {
            summary { "Hva er med i uttrekket" }
            p { "En zip-fil med tre JSON-filer og en tidslinje:" }
            dl {
                dt { "hendelser.json" }
                dd {
                    "Alle hendelser i hendelsesloggen for personens arbeidssøker-ID-er, med "
                    "fullt innhold."
                }
                dt { "bekreftelser.json" }
                dd {
                    "Alle innsendte bekreftelser for periodene til personen, med fullt innhold "
                    "gjort om fra Avro til JSON."
                }
                dt { "profileringer.json" }
                dd {
                    "Alle profileringer for periodene, hentet fra Kafka, og alle egenvurderinger."
                }
                dt { "tidslinje.csv" }
                dd {
                    "Én rad per melding, eldste først, med kolonnene Når, Hva, Hvem og Ref. "
                    "Hvem er Veileder:<NAV-ident>, Bruker:<identitetsnummer> eller System. "
                    "Ref viser hvor detaljene står: filnavn og linjen der meldingen starter "
                    "i JSON-filen, eller raden i CSV-filen."
                }
            }
            p {
                "Velger du CSV, får du de samme meldingene i fire filer: hendelser.csv, "
                "bekreftelser.csv, profileringer.csv og egenvurderinger.csv. Hver rad er "
                "én melding. Nestede felt får egne kolonner, for eksempel "
                "sendtInnAv.tidspunkt. Elementer i lister nummereres fra 0, for eksempel "
                "identiteter.0.identitet."
            }
            p {
                "CSV-filene er laget for norsk Excel. Tekst som starter med =, +, - eller @ "
                "får en apostrof foran, så Excel ikke leser den som en formel. Excel fjerner "
                "innledende nuller i tall. Et identitetsnummer som starter med 0, mister "
                "derfor nullen når du åpner filen direkte. Uttrekksinformasjonen og "
                "forklaringen av hendelsestypene som står øverst i JSON-filene, er ikke med "
                "i CSV-filene."
            }
        }
    }
}

/// Feilside med lenke tilbake til fanen.
pub fn feil(tekst: &str) -> Markup {
    html! {
        h1 { "Uttrekket ble ikke laget" }
        p { (tekst) }
        p { a href=(STI_FANE) { "Tilbake til Innsyn" } }
    }
}

#[cfg(test)]
mod tests {
    use super::fane;

    #[test]
    fn fane_har_formatvalg_med_json_som_standard() {
        let html = fane(None).into_string();

        assert!(html.contains(r#"<input name="format" type="radio" value="json" checked>"#));
        assert!(html.contains(r#"<input name="format" type="radio" value="csv">"#));
    }

    #[test]
    fn fane_viser_innsynsmelding_med_nav_ident() {
        let html = fane(Some("Z999999")).into_string();

        assert!(html.contains("Forespørselen logges i auditloggen på Z999999."));
    }

    #[test]
    fn fane_viser_innsynsmelding_uten_nav_ident() {
        let html = fane(None).into_string();

        assert!(html.contains("Forespørselen logges i auditloggen i innloggede miljøer."));
        assert!(!html.contains("auditloggen på"));
    }

    #[test]
    fn fane_html_escaper_nav_ident() {
        let html = fane(Some("<script>alert(1)</script>&")).into_string();

        assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;&amp;."));
        assert!(!html.contains("<script>alert(1)</script>&"));
    }
}
