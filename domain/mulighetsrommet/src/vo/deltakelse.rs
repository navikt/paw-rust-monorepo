use super::{
    ArenaStatus, ArenaTiltakstype, Arrangor, Gjennomforing, NorskIdent, TeamKometStatus,
    TeamKometTiltakstype, TeamTiltakStatus, TeamTiltakTiltakstype, TiltakshistorikkOpphav,
    Virksomhet,
};
use serde::{Deserialize, Serialize};
use time::{Date, OffsetDateTime};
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
    #[serde(default, with = "::types::time::optional_date")]
    pub start_dato: Option<Date>,
    #[serde(default, with = "::types::time::optional_date")]
    pub slutt_dato: Option<Date>,
    #[serde(with = "::types::time::utc")]
    pub opprettet_tidspunkt: OffsetDateTime,
    #[serde(with = "::types::time::utc")]
    pub oppdatert_tidspunkt: OffsetDateTime,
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
    #[serde(default, with = "::types::time::optional_date")]
    pub start_dato: Option<Date>,
    #[serde(default, with = "::types::time::optional_date")]
    pub slutt_dato: Option<Date>,
    #[serde(with = "::types::time::utc")]
    pub opprettet_tidspunkt: OffsetDateTime,
    #[serde(with = "::types::time::utc")]
    pub oppdatert_tidspunkt: OffsetDateTime,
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
    #[serde(default, with = "::types::time::optional_date")]
    pub start_dato: Option<Date>,
    #[serde(default, with = "::types::time::optional_date")]
    pub slutt_dato: Option<Date>,
    #[serde(with = "::types::time::utc")]
    pub opprettet_tidspunkt: OffsetDateTime,
    #[serde(with = "::types::time::utc")]
    pub oppdatert_tidspunkt: OffsetDateTime,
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

    pub fn oppdatert_tidspunkt(&self) -> OffsetDateTime {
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
