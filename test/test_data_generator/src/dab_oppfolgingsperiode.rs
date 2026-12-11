use dab_oppfolgingperioder::kontor::Kontor;
use dab_oppfolgingperioder::oppfolgingsperiode::{
    Oppfolgingsperiode, OppfolgingsperiodeAvsluttet, OppfolgingsperiodeEndret,
};
use uuid::Uuid;

pub fn create_dummy_start_oppfolgingsperiode(
    oppfolgingsperiode_id: Uuid,
    aktor_id: &str,
    identitetsnummer: &str,
    kontor_id: &str,
) -> Oppfolgingsperiode {
    Oppfolgingsperiode::Startet(oppfolgingsperiode_endret(
        oppfolgingsperiode_id,
        aktor_id,
        identitetsnummer,
        kontor_id,
    ))
}

pub fn create_dummy_oppfolgingsperiode_endret(
    oppfolgingsperiode_id: Uuid,
    aktor_id: &str,
    identitetsnummer: &str,
    kontor_id: &str,
) -> Oppfolgingsperiode {
    Oppfolgingsperiode::Endret(oppfolgingsperiode_endret(
        oppfolgingsperiode_id,
        aktor_id,
        identitetsnummer,
        kontor_id,
    ))
}

pub fn create_dummy_oppfolgingsperiode_avsluttet(
    oppfolgingsperiode_id: Uuid,
    aktor_id: &str,
    identitetsnummer: &str,
) -> Oppfolgingsperiode {
    Oppfolgingsperiode::Avsluttet(OppfolgingsperiodeAvsluttet {
        id: oppfolgingsperiode_id,
        aktor_id: aktor_id.to_string(),
        ident: identitetsnummer.to_string(),
        start_tidspunkt: time::OffsetDateTime::now_utc(),
        slutt_tidspunkt: time::OffsetDateTime::now_utc(),
    })
}

fn oppfolgingsperiode_endret(
    oppfolgingsperiode_id: Uuid,
    aktor_id: &str,
    identitetsnummer: &str,
    kontor_id: &str,
) -> OppfolgingsperiodeEndret {
    OppfolgingsperiodeEndret {
        id: oppfolgingsperiode_id,
        aktor_id: aktor_id.to_string(),
        ident: identitetsnummer.to_string(),
        kontor: Kontor {
            kontor_id: kontor_id.to_string(),
            kontor_navn: format!("Kontor {}", kontor_id),
        },
        start_tidspunkt: time::OffsetDateTime::now_utc(),
    }
}
