use mulighetsrommet::vo::{
    ArenaDeltakelse, ArenaStatus, ArenaTiltakstype, Arrangor, Deltakelse, Gjennomforing,
    TeamKometDeltakelse, TeamKometStatus, TeamKometTiltakskode, TeamKometTiltakstype,
    TeamTiltakAvtale, TeamTiltakStatus, TeamTiltakTiltakskode, TeamTiltakTiltakstype,
    TiltakshistorikkOpphav, Virksomhet,
};
use tiltak_hendelser::arbeidsmarkedstiltak::Arbeidsmarkedstiltak;
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

pub fn create_dummy_tiltak_hendelse_1(identitetsnummer: &str) -> Arbeidsmarkedstiltak {
    Arbeidsmarkedstiltak {
        historikk: vec![
            create_dummy_arena_deltakelse(
                Uuid::new_v4(),
                identitetsnummer,
                ArenaStatus::Fullfort,
                Some(OffsetDateTime::now_utc().date() - Duration::days(180)),
                Some(OffsetDateTime::now_utc().date() - Duration::days(90)),
            ),
            create_dummy_team_tiltak_avtale(
                Uuid::new_v4(),
                identitetsnummer,
                TeamTiltakStatus::Gjennomfores,
                Some(OffsetDateTime::now_utc().date() - Duration::days(30)),
                None,
            ),
        ],
    }
}

pub fn create_dummy_tiltak_hendelse_2(identitetsnummer: &str) -> Arbeidsmarkedstiltak {
    Arbeidsmarkedstiltak {
        historikk: vec![create_dummy_team_tiltak_avtale(
            Uuid::new_v4(),
            identitetsnummer,
            TeamTiltakStatus::Avbrutt,
            Some(OffsetDateTime::now_utc().date() - Duration::days(30)),
            Some(OffsetDateTime::now_utc().date()),
        )],
    }
}

pub fn create_dummy_arena_deltakelse(
    tiltak_id: Uuid,
    identitetsnummer: &str,
    status: ArenaStatus,
    start_dato: Option<Date>,
    slutt_dato: Option<Date>,
) -> Deltakelse {
    Deltakelse::ArenaDeltakelse(ArenaDeltakelse {
        norsk_ident: identitetsnummer.to_string().into(),
        start_dato,
        slutt_dato,
        opprettet_tidspunkt: OffsetDateTime::now_utc() - Duration::days(30),
        oppdatert_tidspunkt: OffsetDateTime::now_utc() - Duration::days(30),
        id: tiltak_id,
        tittel: "Arena Tiltak".to_string(),
        arena_id: 1234,
        status,
        tiltakstype: ArenaTiltakstype {
            tiltakskode: "ARBTREN".to_string(),
            navn: "Arbeidstrening".to_string(),
        },
        gjennomforing: Gjennomforing {
            id: "c78d77e4-7e30-4046-bca0-e0dcc79bf071".to_string(),
            navn: Some("Tiltak hos Tromsø fengsel".to_string()),
            deltidsprosent: Some(100.0),
        },
        arrangor: Arrangor {
            hovedenhet: Some(Virksomhet {
                organisasjonsnummer: "911830868".to_string(),
                navn: Some("KRIMINALOMSORGSDIREKTORATET".to_string()),
            }),
            underenhet: Virksomhet {
                organisasjonsnummer: "974748398".to_string(),
                navn: Some("TROMSØ FENGSEL".to_string()),
            },
        },
        deltidsprosent: Some(100.0),
        dager_per_uke: Some(1.0),
        opphav: TiltakshistorikkOpphav::Arena,
    })
}

pub fn create_dummy_team_komet_deltakelse(
    tiltak_id: Uuid,
    identitetsnummer: &str,
    status: TeamKometStatus,
    start_dato: Option<Date>,
    slutt_dato: Option<Date>,
) -> Deltakelse {
    Deltakelse::TeamKometDeltakelse(TeamKometDeltakelse {
        norsk_ident: identitetsnummer.to_string().into(),
        start_dato,
        slutt_dato,
        opprettet_tidspunkt: OffsetDateTime::now_utc() - Duration::days(30),
        oppdatert_tidspunkt: OffsetDateTime::now_utc() - Duration::days(30),
        id: tiltak_id,
        tittel: "Team Komet Tiltak".to_string(),
        status,
        tiltakstype: TeamKometTiltakstype {
            tiltakskode: TeamKometTiltakskode::ArbeidsforberedendeTrening,
            navn: "Arbeidsforberedende trening".to_string(),
        },
        gjennomforing: Gjennomforing {
            id: "c78d77e4-7e30-4046-bca0-e0dcc79bf071".to_string(),
            navn: Some("Tiltak hos Tromsø fengsel".to_string()),
            deltidsprosent: Some(100.0),
        },
        arrangor: Arrangor {
            hovedenhet: Some(Virksomhet {
                organisasjonsnummer: "911830868".to_string(),
                navn: Some("KRIMINALOMSORGSDIREKTORATET".to_string()),
            }),
            underenhet: Virksomhet {
                organisasjonsnummer: "974748398".to_string(),
                navn: Some("TROMSØ FENGSEL".to_string()),
            },
        },
        deltidsprosent: Some(100.0),
        dager_per_uke: Some(1.0),
        opphav: TiltakshistorikkOpphav::TeamKomet,
    })
}

pub fn create_dummy_team_tiltak_avtale(
    tiltak_id: Uuid,
    identitetsnummer: &str,
    status: TeamTiltakStatus,
    start_dato: Option<Date>,
    slutt_dato: Option<Date>,
) -> Deltakelse {
    Deltakelse::TeamTiltakAvtale(TeamTiltakAvtale {
        norsk_ident: identitetsnummer.to_string().into(),
        start_dato,
        slutt_dato,
        opprettet_tidspunkt: OffsetDateTime::now_utc() - Duration::days(30),
        oppdatert_tidspunkt: OffsetDateTime::now_utc() - Duration::days(30),
        id: tiltak_id,
        tittel: "Team Tiltak Avtale".to_string(),
        status,
        tiltakstype: TeamTiltakTiltakstype {
            tiltakskode: TeamTiltakTiltakskode::Arbeidstrening,
            navn: "Arbeidstrening".to_string(),
        },
        dager_per_uke: Some(1.0),
        arbeidsgiver: Virksomhet {
            organisasjonsnummer: "974748398".to_string(),
            navn: Some("TROMSØ FENGSEL".to_string()),
        },
        stillingsprosent: Some(100.0),
        opphav: TiltakshistorikkOpphav::TeamTiltak,
    })
}
