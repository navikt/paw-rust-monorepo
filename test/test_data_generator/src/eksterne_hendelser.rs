use eksterne_hendelser::bekreftelse::bekreftelse::Bekreftelse;
use eksterne_hendelser::bekreftelse::paa_vegne_av::{Handling, PaaVegneAv};
use eksterne_hendelser::bekreftelse::vo::bekreftelsesloesning::Bekreftelsesloesning;
use eksterne_hendelser::bekreftelse::vo::start::Start;
use eksterne_hendelser::bekreftelse::vo::stopp::Stopp;
use eksterne_hendelser::bekreftelse::vo::svar::Svar;
use eksterne_hendelser::egenvurdering::Egenvurdering;
use eksterne_hendelser::opplysninger::Opplysninger;
use eksterne_hendelser::periode::Periode;
use eksterne_hendelser::profilering::Profilering;
use eksterne_hendelser::vo::annet::Annet;
use eksterne_hendelser::vo::bruker::Bruker;
use eksterne_hendelser::vo::brukertype::BrukerType;
use eksterne_hendelser::vo::helse::Helse;
use eksterne_hendelser::vo::ja_nei_vet_ikke::JaNeiVetIkke;
use eksterne_hendelser::vo::jobbsituasjon::{Beskrivelse, BeskrivelseMedDetaljer, Jobbsituasjon};
use eksterne_hendelser::vo::metadata::{BekreftelseMetadata, MainMetadata};
use eksterne_hendelser::vo::profilert_til::ProfilertTil;
use eksterne_hendelser::vo::utdanning::Utdanning;
use std::collections::HashMap;
use uuid::Uuid;

pub fn create_dummy_start_periode(
    identitetsnummer: &str,
    periode_id: Uuid,
    startet_tidspunkt: Option<time::OffsetDateTime>,
) -> Periode {
    Periode {
        id: periode_id,
        identitetsnummer: identitetsnummer.to_string(),
        startet: create_dummy_main_metadata(identitetsnummer, startet_tidspunkt),
        avsluttet: None,
    }
}

pub fn create_dummy_avslutt_periode(
    identitetsnummer: &str,
    periode_id: Uuid,
    startet_tidspunkt: Option<time::OffsetDateTime>,
    avsluttet_tidspunkt: Option<time::OffsetDateTime>,
) -> Periode {
    Periode {
        id: periode_id,
        identitetsnummer: identitetsnummer.to_string(),
        startet: create_dummy_main_metadata(identitetsnummer, startet_tidspunkt),
        avsluttet: Some(create_dummy_main_metadata(
            identitetsnummer,
            avsluttet_tidspunkt,
        )),
    }
}

pub fn create_dummy_opplysninger(
    identitetsnummer: &str,
    periode_id: Uuid,
    opplysninger_id: Uuid,
) -> Opplysninger {
    Opplysninger {
        id: opplysninger_id,
        periode_id,
        sendt_inn_av: create_dummy_main_metadata(identitetsnummer, None),
        utdanning: Some(Utdanning {
            nus: "1234".to_string(),
            bestaatt: Some(JaNeiVetIkke::Ja),
            godkjent: Some(JaNeiVetIkke::Ja),
        }),
        helse: Some(Helse {
            helsetilstand_hindrer_arbeid: JaNeiVetIkke::Nei,
        }),
        jobbsituasjon: Jobbsituasjon {
            beskrivelser: vec![BeskrivelseMedDetaljer {
                beskrivelse: Beskrivelse::HarBlittSagtOpp,
                detaljer: HashMap::from([
                    ("oppsigelsesdato".to_string(), "2025-12-01".to_string()),
                    ("arbeidsgiver".to_string(), "Test AS".to_string()),
                ]),
            }],
        },
        annet: Some(Annet {
            andre_forhold_hindrer_arbeid: Some(JaNeiVetIkke::Nei),
        }),
    }
}

pub fn create_dummy_profilering(
    identitetsnummer: &str,
    periode_id: Uuid,
    opplysninger_id: Uuid,
    profilering_id: Uuid,
) -> Profilering {
    Profilering {
        id: profilering_id,
        periode_id,
        opplysninger_om_arbeidssoker_id: opplysninger_id,
        sendt_inn_av: create_dummy_main_metadata(identitetsnummer, None),
        profilert_til: ProfilertTil::AntattGodeMuligheter,
        jobbet_sammenhengende_seks_av_tolv_siste_mnd: false,
        alder: Some(42),
    }
}

pub fn create_dummy_egenvurdering(
    identitetsnummer: &str,
    periode_id: Uuid,
    profilering_id: Uuid,
    egenvurdering_id: Uuid,
) -> Egenvurdering {
    Egenvurdering {
        id: egenvurdering_id,
        periode_id,
        profilering_id,
        sendt_inn_av: create_dummy_main_metadata(identitetsnummer, None),
        profilert_til: ProfilertTil::AntattGodeMuligheter,
        egenvurdering: ProfilertTil::OppgittHindringer,
    }
}

pub fn create_dummy_bekreftelse(
    identitetsnummer: &str,
    periode_id: Uuid,
    bekreftelse_id: Uuid,
    gjelder_fra: Option<time::OffsetDateTime>,
    gjelder_til: Option<time::OffsetDateTime>,
    har_jobbet: bool,
    vil_fortsette: bool,
) -> Bekreftelse {
    Bekreftelse {
        id: bekreftelse_id,
        periode_id,
        bekreftelsesloesning: Bekreftelsesloesning::Arbeidssoekerregisteret,
        svar: create_dummy_svar(
            identitetsnummer,
            gjelder_fra,
            gjelder_til,
            har_jobbet,
            vil_fortsette,
        ),
    }
}

pub fn create_dummy_svar(
    identitetsnummer: &str,
    gjelder_fra: Option<time::OffsetDateTime>,
    gjelder_til: Option<time::OffsetDateTime>,
    har_jobbet: bool,
    vil_fortsette: bool,
) -> Svar {
    Svar {
        sendt_inn_av: create_dummy_bekreftelse_metadata(identitetsnummer, None),
        gjelder_fra: gjelder_fra.unwrap_or(datetime_rfc3339("2026-01-02T12:00:00Z")),
        gjelder_til: gjelder_til.unwrap_or(datetime_rfc3339("2026-01-16T12:00:00Z")),
        har_jobbet_i_denne_perioden: har_jobbet,
        vil_fortsette_som_arbeidssoeker: vil_fortsette,
    }
}

pub fn create_dummy_start_paavegneav(
    periode_id: Uuid,
    bekreftelsesloesning: Bekreftelsesloesning,
) -> PaaVegneAv {
    PaaVegneAv {
        periode_id,
        bekreftelsesloesning,
        handling: Handling::Start(Start {
            interval_ms: i64::try_from(time::Duration::days(14).whole_milliseconds())
                .expect("14 dager får plass i millisekunder som i64"),
            grace_ms: i64::try_from(time::Duration::days(8).whole_milliseconds())
                .expect("8 dager får plass i millisekunder som i64"),
        }),
    }
}

pub fn create_dummy_stopp_paavegneav(
    periode_id: Uuid,
    bekreftelsesloesning: Bekreftelsesloesning,
) -> PaaVegneAv {
    PaaVegneAv {
        periode_id,
        bekreftelsesloesning,
        handling: Handling::Stopp(Stopp { frist_brutt: true }),
    }
}

pub fn create_dummy_main_metadata(
    identitetsnummer: &str,
    tidspunkt: Option<time::OffsetDateTime>,
) -> MainMetadata {
    MainMetadata {
        tidspunkt: tidspunkt.unwrap_or(datetime_rfc3339("2026-01-01T12:00:00Z")),
        utfoert_av: create_dummy_bruker(identitetsnummer),
        kilde: "test-system".to_string(),
        aarsak: "Test".to_string(),
        tidspunkt_fra_kilde: None,
    }
}

pub fn create_dummy_bekreftelse_metadata(
    identitetsnummer: &str,
    tidspunkt: Option<time::OffsetDateTime>,
) -> BekreftelseMetadata {
    BekreftelseMetadata {
        tidspunkt: tidspunkt.unwrap_or(datetime_rfc3339("2026-01-01T12:00:00Z")),
        utfoert_av: create_dummy_bruker(identitetsnummer),
        kilde: "test-system".to_string(),
        aarsak: "Test".to_string(),
    }
}

pub fn create_dummy_bruker(identitetsnummer: &str) -> Bruker {
    Bruker {
        bruker_type: BrukerType::Sluttbruker,
        id: identitetsnummer.to_string(),
        sikkerhetsnivaa: Some("tokenx:Level4".to_string()),
    }
}

pub fn datetime_rfc3339(input: &str) -> time::OffsetDateTime {
    ::types::time::parse_rfc3339(input).expect("timestamp should be valid RFC 3339")
}
