//! Gjør uttrekket om til CSV for dem som vil åpne det i Excel. JSON er
//! fortsatt standard. CSV-en lages fra de samme JSON-verdiene, etter at
//! tidspunktene er gjort om, så begge formatene har det samme innholdet.
//!
//! Regler:
//! - Én rad per melding. Første rad har kolonnenavnene.
//! - Nestede felt får punktsti som kolonnenavn, for eksempel
//!   `sendtInnAv.utfoertAv.type`.
//! - Lister får indeksen i stien, for eksempel `identiteter.0.identitet`.
//! - Ingen celle inneholder JSON. `null`, tom liste og tomt objekt blir tom
//!   celle.
//! - Kolonnene står i rekkefølgen de dukker opp første gang. En melding uten
//!   et felt får tom celle i den kolonnen.
//! - Semikolon som skilletegn og UTF-8 med BOM, som norsk Excel forventer.
//! - Tekst som starter med `=`, `+`, `-`, `@`, tab eller CR får en apostrof
//!   foran, så Excel ikke tolker den som en formel (CSV-injeksjon).
//!
//! To felt som gir samme kolonnenavn i én melding stopper uttrekket. Ellers
//! ville det ene feltet blitt borte.

use std::collections::{HashMap, HashSet, hash_map::Entry};

use csv::{Terminator, WriterBuilder};
use serde_json::Value;

const BOM: &[u8] = b"\xEF\xBB\xBF";
const FORMELTEGN: [char; 6] = ['=', '+', '-', '@', '\t', '\r'];
/// Kolonnenavnet når meldingen selv er en enkeltverdi og ikke et objekt.
const ROTKOLONNE: &str = "verdi";

#[derive(Debug, thiserror::Error)]
pub enum CsvFeil {
    #[error("kolonnen «{0}» finnes to ganger i samme melding")]
    LikKolonne(String),
    #[error("dokumentet har ikke nøyaktig listene {0:?}")]
    UventetDokument(&'static [&'static str]),
    #[error("kunne ikke skrive CSV: {0}")]
    Skriving(#[from] csv::Error),
}

/// Henter listene i et uttrekksdokument, for eksempel `{"bekreftelser": [...]}`.
/// Dokumentet må ha nøyaktig disse listene og ingenting annet, så ingenting
/// faller ut av CSV-en uten at vi merker det.
pub fn lister<'a, const N: usize>(
    dokument: &'a Value,
    navn: &'static [&'static str; N],
) -> Result<[&'a [Value]; N], CsvFeil> {
    let feil = || CsvFeil::UventetDokument(navn);
    let felt = dokument.as_object().ok_or_else(feil)?;
    if felt.len() != N {
        return Err(feil());
    }
    let mut lister = [&[][..]; N];
    for (liste, navn) in lister.iter_mut().zip(navn) {
        *liste = felt.get(*navn).and_then(Value::as_array).ok_or_else(feil)?;
    }
    Ok(lister)
}

/// Meldingene som én CSV-fil, med kolonnenavn på første rad. Ingen meldinger
/// gir en fil med bare BOM.
pub fn til_csv(meldinger: &[Value]) -> Result<Vec<u8>, CsvFeil> {
    let rader = meldinger.iter().map(flat).collect::<Result<Vec<_>, _>>()?;

    let mut kolonner: Vec<&str> = Vec::new();
    let mut plass: HashMap<&str, usize> = HashMap::new();
    for (kolonne, _) in rader.iter().flatten() {
        if let Entry::Vacant(ledig) = plass.entry(kolonne) {
            ledig.insert(kolonner.len());
            kolonner.push(kolonne);
        }
    }

    let mut skriver = skriver();
    if !kolonner.is_empty() {
        skriver.write_record(kolonner.iter().map(|kolonne| vern_mot_formel(kolonne)))?;
    }
    for rad in &rader {
        let mut celler = vec![""; kolonner.len()];
        for (kolonne, celle) in rad {
            celler[plass[kolonne.as_str()]] = celle;
        }
        skriver.write_record(&celler)?;
    }
    ferdig(skriver)
}

/// En tabell med faste kolonner, med de samme reglene som [`til_csv`]:
/// semikolon, BOM og vern mot formler.
pub fn tabell<const N: usize>(
    kolonner: [&str; N],
    rader: &[[String; N]],
) -> Result<Vec<u8>, CsvFeil> {
    let mut skriver = skriver();
    skriver.write_record(kolonner.map(vern_mot_formel))?;
    for rad in rader {
        skriver.write_record(rad.iter().map(|celle| vern_mot_formel(celle)))?;
    }
    ferdig(skriver)
}

fn skriver() -> csv::Writer<Vec<u8>> {
    WriterBuilder::new()
        .delimiter(b';')
        .terminator(Terminator::CRLF)
        .from_writer(BOM.to_vec())
}

fn ferdig(skriver: csv::Writer<Vec<u8>>) -> Result<Vec<u8>, CsvFeil> {
    skriver
        .into_inner()
        .map_err(|feil| CsvFeil::Skriving(feil.into_error().into()))
}

/// Én melding som (kolonnenavn, celle), i rekkefølgen feltene står i.
pub fn flat(melding: &Value) -> Result<Vec<(String, String)>, CsvFeil> {
    let mut celler = Vec::new();
    flat_inn(melding, String::new(), &mut celler);

    let mut sett = HashSet::with_capacity(celler.len());
    if let Some((kolonne, _)) = celler.iter().find(|(kolonne, _)| !sett.insert(kolonne)) {
        return Err(CsvFeil::LikKolonne(kolonne.clone()));
    }
    Ok(celler)
}

fn flat_inn(verdi: &Value, sti: String, celler: &mut Vec<(String, String)>) {
    match verdi {
        Value::Object(felt) if !felt.is_empty() => {
            for (navn, verdi) in felt {
                flat_inn(verdi, under(&sti, navn), celler);
            }
        }
        Value::Array(liste) if !liste.is_empty() => {
            for (indeks, verdi) in liste.iter().enumerate() {
                flat_inn(verdi, under(&sti, &indeks.to_string()), celler);
            }
        }
        Value::Object(_) | Value::Array(_) | Value::Null => {
            celler.push((kolonne(sti), String::new()));
        }
        Value::Bool(verdi) => celler.push((kolonne(sti), verdi.to_string())),
        Value::Number(verdi) => celler.push((kolonne(sti), verdi.to_string())),
        Value::String(tekst) => celler.push((kolonne(sti), vern_mot_formel(tekst))),
    }
}

fn under(sti: &str, navn: &str) -> String {
    if sti.is_empty() {
        navn.to_string()
    } else {
        format!("{sti}.{navn}")
    }
}

fn kolonne(sti: String) -> String {
    if sti.is_empty() {
        ROTKOLONNE.to_string()
    } else {
        sti
    }
}

fn vern_mot_formel(tekst: &str) -> String {
    if tekst.starts_with(FORMELTEGN) {
        format!("'{tekst}")
    } else {
        tekst.to_string()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn tekst(bytes: &[u8]) -> &str {
        std::str::from_utf8(bytes.strip_prefix(BOM).expect("BOM")).unwrap()
    }

    #[test]
    fn flat_gir_punktsti_og_indeks_uten_json_i_cellene() {
        let melding = json!({
            "id": "a",
            "sendtInnAv": {"tidspunkt": "2024-01-01T12:00:00Z", "utfoertAv": {"type": "SLUTTBRUKER"}},
            "identiteter": [{"identitet": "1"}, {"identitet": "2"}],
            "opplysninger": ["X", "Y"],
            "detaljer": {"stilling": "Kokk"},
            "alder": 42,
            "jobbet": true,
            "tom": [],
            "ingenting": null,
            "tomtObjekt": {}
        });

        assert_eq!(
            flat(&melding).unwrap(),
            [
                ("alder", "42"),
                ("detaljer.stilling", "Kokk"),
                ("id", "a"),
                ("identiteter.0.identitet", "1"),
                ("identiteter.1.identitet", "2"),
                ("ingenting", ""),
                ("jobbet", "true"),
                ("opplysninger.0", "X"),
                ("opplysninger.1", "Y"),
                ("sendtInnAv.tidspunkt", "2024-01-01T12:00:00Z"),
                ("sendtInnAv.utfoertAv.type", "SLUTTBRUKER"),
                ("tom", ""),
                ("tomtObjekt", ""),
            ]
            .map(|(k, v)| (k.to_string(), v.to_string()))
        );
    }

    #[test]
    fn like_kolonnenavn_stopper_i_stedet_for_aa_miste_et_felt() {
        let melding = json!({"a.b": 1, "a": {"b": 2}});
        assert!(matches!(flat(&melding), Err(CsvFeil::LikKolonne(k)) if k == "a.b"));
    }

    #[test]
    fn enkeltverdi_som_melding_faar_egen_kolonne() {
        assert_eq!(
            flat(&json!("x")).unwrap(),
            [(ROTKOLONNE.to_string(), "x".to_string())]
        );
    }

    #[test]
    fn til_csv_samler_kolonner_i_forste_rekkefolge_og_lar_manglende_felt_vaere_tomme() {
        let bytes = til_csv(&[
            json!({"hendelseType": "startet", "metadata": {"tidspunkt": "t1"}}),
            json!({"hendelseType": "avsluttet", "aarsak": "x", "metadata": {"tidspunkt": "t2"}}),
        ])
        .unwrap();

        assert_eq!(
            tekst(&bytes),
            "hendelseType;metadata.tidspunkt;aarsak\r\n\
             startet;t1;\r\n\
             avsluttet;t2;x\r\n"
        );
    }

    #[test]
    fn til_csv_kvoterer_skilletegn_anforselstegn_og_linjeskift() {
        let bytes =
            til_csv(&[json!({"a": "x;y", "b": "si \"hei\"", "c": "linje 1\nlinje 2"})]).unwrap();

        assert_eq!(
            tekst(&bytes),
            "a;b;c\r\n\"x;y\";\"si \"\"hei\"\"\";\"linje 1\nlinje 2\"\r\n"
        );
    }

    #[test]
    fn til_csv_verner_mot_formler_men_ikke_tall() {
        let bytes = til_csv(&[json!({
            "a": "=HYPERLINK(\"x\")",
            "b": "+1",
            "c": "-1",
            "d": "@SUM(A1)",
            "e": "\tx",
            "f": "vanlig",
            "g": -5
        })])
        .unwrap();

        assert_eq!(
            tekst(&bytes),
            "a;b;c;d;e;f;g\r\n\"'=HYPERLINK(\"\"x\"\")\";'+1;'-1;'@SUM(A1);'\tx;vanlig;-5\r\n"
        );
    }

    #[test]
    fn tabell_har_faste_kolonner_og_vern_mot_formler() {
        let bytes = tabell(
            ["Når", "Hva"],
            &[
                ["t1".to_string(), "=1+1".to_string()],
                ["t2".to_string(), "x;y".to_string()],
            ],
        )
        .unwrap();

        assert_eq!(tekst(&bytes), "Når;Hva\r\nt1;'=1+1\r\nt2;\"x;y\"\r\n");
    }

    #[test]
    fn ingen_meldinger_gir_bare_bom() {
        assert_eq!(til_csv(&[]).unwrap(), BOM);
    }

    #[test]
    fn lister_krever_noyaktig_de_oppgitte_listene() {
        const NAVN: &[&str; 2] = &["profileringer", "egenvurderinger"];
        let dokument = json!({"profileringer": [1], "egenvurderinger": [2, 3]});
        let [p, e] = lister(&dokument, NAVN).unwrap();
        assert_eq!((p.len(), e.len()), (1, 2));

        for feil in [
            json!({"profileringer": []}),
            json!({"profileringer": [], "egenvurderinger": [], "ekstra": []}),
            json!({"profileringer": [], "egenvurderinger": {}}),
            json!([]),
        ] {
            assert!(matches!(
                lister(&feil, NAVN),
                Err(CsvFeil::UventetDokument(_))
            ));
        }
    }
}
