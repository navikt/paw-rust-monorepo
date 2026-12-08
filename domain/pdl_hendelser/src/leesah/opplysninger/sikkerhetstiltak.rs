use avro_types::date::EpochDate;
use serde::{Deserialize, Serialize};
use serde_with::serde_as;
use time::Date;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Kontaktperson {
    pub personident: Option<String>,
    pub norg_enhet: Option<String>,
}

#[serde_as]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sikkerhetstiltak {
    pub kontaktperson: Option<Kontaktperson>,
    #[serde(rename = "type")]
    pub tiltakstype: String,
    pub beskrivelse: String,
    #[serde_as(as = "EpochDate")]
    pub gyldig_fom: Date,
    #[serde_as(as = "EpochDate")]
    pub gyldig_tom: Date,
}
