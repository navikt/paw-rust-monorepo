use super::{
    ArenaStatus, ArenaTiltakstype, Arrangor, Gjennomforing, NorskIdent, TeamKometStatus,
    TeamKometTiltakstype, TeamTiltakStatus, TeamTiltakTiltakstype, TiltakshistorikkOpphav,
    Virksomhet,
};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Deltakelse {
    ArenaDeltakelse(ArenaDeltakelse),
    TeamKometDeltakelse(TeamKometDeltakelse),
    TeamTiltakAvtale(TeamTiltakAvtale),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArenaDeltakelse {
    pub norsk_ident: NorskIdent,
    pub start_dato: Option<NaiveDate>,
    pub slutt_dato: Option<NaiveDate>,
    pub opprettet_tidspunkt: DateTime<Utc>,
    pub oppdatert_tidspunkt: DateTime<Utc>,
    pub id: Uuid,
    pub tittel: String,
    pub arena_id: i64,
    pub status: ArenaStatus,
    pub tiltakstype: ArenaTiltakstype,
    pub gjennomforing: Gjennomforing,
    pub arrangor: Arrangor,
    pub deltidsprosent: Option<f64>,
    pub dager_per_uke: Option<f64>,
    pub opphav: TiltakshistorikkOpphav,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamKometDeltakelse {
    pub norsk_ident: NorskIdent,
    pub start_dato: Option<NaiveDate>,
    pub slutt_dato: Option<NaiveDate>,
    pub opprettet_tidspunkt: DateTime<Utc>,
    pub oppdatert_tidspunkt: DateTime<Utc>,
    pub id: Uuid,
    pub tittel: String,
    pub status: TeamKometStatus,
    pub tiltakstype: TeamKometTiltakstype,
    pub gjennomforing: Gjennomforing,
    pub arrangor: Arrangor,
    pub deltidsprosent: Option<f64>,
    pub dager_per_uke: Option<f64>,
    pub opphav: TiltakshistorikkOpphav,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamTiltakAvtale {
    pub norsk_ident: NorskIdent,
    pub start_dato: Option<NaiveDate>,
    pub slutt_dato: Option<NaiveDate>,
    pub opprettet_tidspunkt: DateTime<Utc>,
    pub oppdatert_tidspunkt: DateTime<Utc>,
    pub id: Uuid,
    pub tittel: String,
    pub tiltakstype: TeamTiltakTiltakstype,
    pub status: TeamTiltakStatus,
    pub stillingsprosent: Option<f64>,
    pub dager_per_uke: Option<f64>,
    pub arbeidsgiver: Virksomhet,
    pub opphav: TiltakshistorikkOpphav,
}

impl Deltakelse {
    pub fn id(&self) -> Uuid {
        match self {
            Deltakelse::ArenaDeltakelse(d) => d.id,
            Deltakelse::TeamKometDeltakelse(d) => d.id,
            Deltakelse::TeamTiltakAvtale(d) => d.id,
        }
    }

    pub fn oppdatert_tidspunkt(&self) -> DateTime<Utc> {
        match self {
            Deltakelse::ArenaDeltakelse(d) => d.oppdatert_tidspunkt,
            Deltakelse::TeamKometDeltakelse(d) => d.oppdatert_tidspunkt,
            Deltakelse::TeamTiltakAvtale(d) => d.oppdatert_tidspunkt,
        }
    }

    pub fn opphav(&self) -> TiltakshistorikkOpphav {
        match self {
            Deltakelse::ArenaDeltakelse(d) => d.opphav.clone(),
            Deltakelse::TeamKometDeltakelse(d) => d.opphav.clone(),
            Deltakelse::TeamTiltakAvtale(d) => d.opphav.clone(),
        }
    }
}
