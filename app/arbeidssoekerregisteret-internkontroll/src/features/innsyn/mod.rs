//! Uttrekk for innsynsbegjæringer (personvernforordningen artikkel 15).
//!
//! Hentes fra Innsyn-fanen i visualiseringen. Uttrekket lastes ned som én
//! zip-fil med `hendelser.json`, `bekreftelser.json` og `profileringer.json`.
//! Velger saksbehandleren CSV, inneholder zip-filen i stedet `hendelser.csv`,
//! `bekreftelser.csv`, `profileringer.csv` og `egenvurderinger.csv`.
//! `tidslinje.csv` er med i begge formatene: én rad per melding, eldste først.
//! Stegene ligger i hver sin fil, så hvert steg kan leses og kontrolleres for seg:
//!
//! | Steg | Fil                       | Fra               | Til                         |
//! |------|---------------------------|-------------------|-----------------------------|
//! | 0    | `topics.rs`               | topicnavn         | topic-ID                    |
//! | 1    | `arbeidssoeker_ider.rs`   | identitetsnummer  | arbeidssøker-ID-er          |
//! | 2    | `identitetsnumre.rs`      | arbeidssøker-ID   | identitetsnumre             |
//! | 2b   | `sammenslaainger.rs`      | arbeidssøker-ID   | identitetsnumre fra sammenslåinger |
//! | 1–2  | `person.rs`               | identitetsnummer  | alle identitetsnumre og ID-er |
//! | 3    | `perioder.rs`             | identitetsnummer  | periode-ID-er               |
//! | 4    | `hendelser.rs`            | arbeidssøker-ID   | hendelser                   |
//! | 5    | `bekreftelser.rs`         | periode-ID        | bekreftelser                |
//! | 6    | `profileringer.rs`        | periode-ID        | profileringer               |
//! | 7    | `egenvurderinger.rs`      | periode-ID        | egenvurderinger             |
//! | –    | `innhold.rs`              | record_metadata-ID | lagret innhold             |
//! | 8    | `kafka_henting.rs`        | partisjon, offset | profileringen fra Kafka     |
//! | 9    | `profilering_kontroll.rs` | profilering       | kontrollert mot periode-ID  |
//!
//! Uttrekket leser bare fra fire topics: hendelsesloggen, bekreftelser,
//! profileringer og egenvurderinger. Hvert steg har én enkel SQL-spørring mot
//! én tabell, uten join. `typer.rs` har typene for topic, partisjon og offset,
//! `melding.rs` hvor en melding ligger, `uttrekk.rs` setter stegene sammen,
//! `json.rs` lager JSON, `csv.rs` gjør JSON om til CSV, `tidslinje.rs` lager
//! tidslinjen, `zip.rs` pakker filene, `sporingslogg.rs` skriver til sporingsloggen og `http.rs` har ruten.
//!
//! Stegene er bevisst ikke slått sammen til én spørring. Uttrekket kjøres
//! sjelden, og det er viktigere at hvert steg er lett å kontrollere enn at det
//! går raskt.

pub mod aarsak;
pub mod arbeidssoeker_ider;
pub mod csv;
pub mod hent_record_metadata;
pub mod http;
pub mod identitetsnumre;
pub mod innhold;
pub mod json;
pub mod kafka_henting;
pub mod melding;
pub mod perioder;
pub mod person;
pub mod profilering_kontroll;
pub mod sammenslaainger;
pub mod side;
pub mod sporingslogg;
pub mod tidslinje;
pub mod topics;
pub mod typer;
pub mod uttrekk;
pub mod zip;
