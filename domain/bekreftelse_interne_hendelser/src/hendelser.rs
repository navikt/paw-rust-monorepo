use interne_hendelser::vo::Bruker;
use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::{duration, instant};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LeveringsfristUtloept {
    pub hendelse_id: Uuid,
    pub periode_id: Uuid,
    /// Unik id for personen, generert av kafka-key-generator.
    pub arbeidssoeker_id: i64,
    #[serde(with = "instant")]
    pub hendelse_tidspunkt: OffsetDateTime,
    pub bekreftelse_id: Uuid,
    #[serde(with = "instant")]
    pub leveringsfrist: OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EksternGracePeriodeUtloept {
    pub hendelse_id: Uuid,
    pub periode_id: Uuid,
    pub arbeidssoeker_id: i64,
    #[serde(with = "instant")]
    pub hendelse_tidspunkt: OffsetDateTime,
    pub paa_vegne_av_namespace: String,
    pub paa_vegne_av_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegisterGracePeriodeUtloept {
    pub hendelse_id: Uuid,
    pub periode_id: Uuid,
    pub arbeidssoeker_id: i64,
    #[serde(with = "instant")]
    pub hendelse_tidspunkt: OffsetDateTime,
    pub bekreftelse_id: Uuid,
    #[serde(default)]
    pub kilde: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BekreftelseTilgjengelig {
    pub hendelse_id: Uuid,
    pub periode_id: Uuid,
    pub arbeidssoeker_id: i64,
    #[serde(with = "instant")]
    pub hendelse_tidspunkt: OffsetDateTime,
    pub bekreftelse_id: Uuid,
    #[serde(with = "instant")]
    pub gjelder_fra: OffsetDateTime,
    #[serde(with = "instant")]
    pub gjelder_til: OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BekreftelseMeldingMottatt {
    pub hendelse_id: Uuid,
    pub periode_id: Uuid,
    pub arbeidssoeker_id: i64,
    #[serde(with = "instant")]
    pub hendelse_tidspunkt: OffsetDateTime,
    pub bekreftelse_id: Uuid,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeriodeAvsluttet {
    pub hendelse_id: Uuid,
    pub periode_id: Uuid,
    pub arbeidssoeker_id: i64,
    #[serde(with = "instant")]
    pub hendelse_tidspunkt: OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegisterGracePeriodeGjenstaaendeTid {
    pub hendelse_id: Uuid,
    pub periode_id: Uuid,
    pub arbeidssoeker_id: i64,
    #[serde(with = "instant")]
    pub hendelse_tidspunkt: OffsetDateTime,
    pub bekreftelse_id: Uuid,
    #[serde(with = "duration")]
    pub gjenstaande_tid: Duration,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BaOmAaAvsluttePeriode {
    pub hendelse_id: Uuid,
    pub periode_id: Uuid,
    pub arbeidssoeker_id: i64,
    #[serde(with = "instant")]
    pub hendelse_tidspunkt: OffsetDateTime,
    pub utfoert_av: Bruker,
    #[serde(default)]
    pub kilde: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BekreftelsePaaVegneAvStartet {
    pub hendelse_id: Uuid,
    pub periode_id: Uuid,
    pub arbeidssoeker_id: i64,
    #[serde(with = "instant")]
    pub hendelse_tidspunkt: OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegisterGracePeriodeUtloeptEtterEksternInnsamling {
    pub hendelse_id: Uuid,
    pub periode_id: Uuid,
    pub arbeidssoeker_id: i64,
    #[serde(with = "instant")]
    pub hendelse_tidspunkt: OffsetDateTime,
    #[serde(default)]
    pub kilde: String,
}
