//! HTML for Innsyn-fanen og feilsidene til uttrekkene.

use maud::{Markup, html};

use super::aarsak::MAKS_TEGN;

pub const STI_UTTREKK: &str = "/stats/innsyn/uttrekk";
const STI_FANE: &str = "/stats/?fane=innsyn";

/// Innholdet i fanen. Skjemaet bruker POST, så identitetsnummeret ikke havner
/// i URL-en, nettleserhistorikken eller tilgangslogger.
pub fn fane() -> Markup {
    html! {
        h2 { "Innsyn" }
        p {
            "Uttrekk av alt registeret har om en person, for eksempel når personen ber "
            "om innsyn. Hvert uttrekk skrives til sporingsloggen med din NAV-ident, "
            "personens identitetsnummer og årsaken du oppgir, før noe hentes. "
            "Feiler sporingsloggen, stoppes uttrekket."
        }
        p {
            "Bruk personens gjeldende identitetsnummer. Uttrekket tar med alle "
            "identitetsnumre og arbeidssøker-ID-er som henger sammen med det i "
            "hendelsesloggen, og lister dem øverst i filen."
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
            button type="submit" { "Last ned uttrekk" }
        }
        details {
            summary { "Hva er med i uttrekket" }
            p { "En zip-fil med tre JSON-filer:" }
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
