// Derive-makroene (strum) genererer kode som bruker den utfasede varianten `Retting`.
#![allow(deprecated)]

use serde::{Deserialize, Serialize};
use strum::{Display, EnumString};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Display, EnumString)]
#[strum(serialize_all = "SCREAMING_SNAKE_CASE")]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AvviksType {
    Forsinkelse,
    #[deprecated(note = "Erstattet av 'SLETTET'")]
    Retting,
    Slettet,
    TidspunktKorrigert,
}
