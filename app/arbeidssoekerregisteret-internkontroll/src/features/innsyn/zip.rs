//! Pakker filene i uttrekket i én zip-fil. Filen lages i minnet: et uttrekk er
//! noen hundre kB.

use std::io::{Cursor, Write};

use serde::Serialize;
use zip::{CompressionMethod, ZipWriter, result::ZipError, write::SimpleFileOptions};

use super::{csv::CsvFeil, tidslinje::TidslinjeFeil};

#[derive(Debug, thiserror::Error)]
pub enum ZipFeil {
    #[error("kunne ikke lage JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("kunne ikke lage CSV: {0}")]
    Csv(#[from] CsvFeil),
    #[error("kunne ikke lage tidslinjen: {0}")]
    Tidslinje(#[from] TidslinjeFeil),
    #[error("kunne ikke lage zip-fil: {0}")]
    Zip(#[from] ZipError),
    #[error("kunne ikke skrive til zip-fil: {0}")]
    Skriving(#[from] std::io::Error),
}

/// Hvert dokument blir én pretty-printed JSON-fil med navnet som er oppgitt.
pub fn pakk<T: Serialize>(dokumenter: &[(&str, T)]) -> Result<Vec<u8>, ZipFeil> {
    let filer = dokumenter
        .iter()
        .map(|(filnavn, dokument)| Ok((*filnavn, serde_json::to_vec_pretty(dokument)?)))
        .collect::<Result<Vec<_>, ZipFeil>>()?;
    pakk_filer(&filer)
}

/// Filer som allerede er ferdige, for eksempel CSV.
pub fn pakk_filer(filer: &[(&str, Vec<u8>)]) -> Result<Vec<u8>, ZipFeil> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let valg = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (filnavn, innhold) in filer {
        zip.start_file(*filnavn, valg)?;
        zip.write_all(innhold)?;
    }
    Ok(zip.finish()?.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use zip::ZipArchive;

    #[test]
    fn dokumentene_kan_leses_tilbake() {
        let a = json!({"uttrekk": "a"});
        let b = json!({"uttrekk": "b"});
        let bytes = pakk(&[("a.json", &a), ("b.json", &b)]).unwrap();
        let mut arkiv = ZipArchive::new(Cursor::new(bytes)).unwrap();
        assert_eq!(arkiv.len(), 2);
        let lest: Value = serde_json::from_reader(arkiv.by_name("b.json").unwrap()).unwrap();
        assert_eq!(lest, b);
    }
}
