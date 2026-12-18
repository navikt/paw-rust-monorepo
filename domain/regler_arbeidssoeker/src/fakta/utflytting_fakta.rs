use crate::fakta::UtledeFakta;
use crate::modell::feil::FaktaFeil;
use interne_hendelser::vo::Opplysning;
use interne_hendelser::vo::Opplysning::{
    IkkeMuligAaIdentifisereSisteFlytting, IngenFlytteInformasjon, SisteFlyttingVarInnTilNorge,
    SisteFlyttingVarUtAvNorge,
};
use pdl_graphql::pdl::{InnflyttingTilNorge, Person, UtflyttingFraNorge};
use time::{Date, PrimitiveDateTime};

const DATE_FORMAT: &[time::format_description::FormatItem<'static>] =
    time::macros::format_description!("[year]-[month]-[day]");
const PRIMITIVE_FORMAT: &[time::format_description::FormatItem<'static>] = time::macros::format_description!(
    "[year]-[month]-[day]T[hour]:[minute]:[second][optional [.[subsecond]]]"
);

#[derive(Debug, Default)]
pub struct UtledeUtflyttingFakta;

impl UtledeFakta<Person, Opplysning> for UtledeUtflyttingFakta {
    #[allow(clippy::if_same_then_else)]
    fn utlede_fakta(&self, input: &Person) -> Result<Vec<Opplysning>, FaktaFeil> {
        let innflyttinger = input
            .innflytting_til_norge
            .iter()
            .map(|i| Flytting::fra_innflytting(i.clone()))
            .collect::<Vec<Flytting>>();
        let utflyttinger = input
            .utflytting_fra_norge
            .iter()
            .map(|u| Flytting::fra_utflytting(u.clone()))
            .collect::<Vec<Flytting>>();
        if innflyttinger.is_empty() && utflyttinger.is_empty() {
            Ok(vec![IngenFlytteInformasjon])
        } else if !innflyttinger.is_empty() && utflyttinger.is_empty() {
            Ok(vec![SisteFlyttingVarInnTilNorge])
        } else if innflyttinger.is_empty() && !utflyttinger.is_empty() {
            Ok(vec![SisteFlyttingVarUtAvNorge])
        } else {
            let flyttinger = [innflyttinger, utflyttinger].concat();
            let mut unike_datoer = flyttinger
                .iter()
                .filter_map(|f| f.dato)
                .collect::<Vec<Date>>();
            unike_datoer.dedup(); // Fjern duplikate datoer
            if unike_datoer.len() < 2 {
                Ok(vec![IkkeMuligAaIdentifisereSisteFlytting])
            } else if flyttinger.iter().any(|f| f.dato.is_none()) {
                Ok(vec![IkkeMuligAaIdentifisereSisteFlytting])
            } else {
                let siste_flytting = flyttinger
                    .iter()
                    .filter(|f| f.dato.is_some())
                    .max_by(|f1, f2| f1.dato.cmp(&f2.dato))
                    .unwrap();
                if siste_flytting.innflytting {
                    Ok(vec![SisteFlyttingVarInnTilNorge])
                } else {
                    Ok(vec![SisteFlyttingVarUtAvNorge])
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
struct Flytting {
    pub innflytting: bool,
    pub dato: Option<Date>,
}

impl Flytting {
    fn fra_innflytting(innflytting: InnflyttingTilNorge) -> Flytting {
        let dato = innflytting
            .folkeregistermetadata
            .and_then(|metadata| metadata.ajourholdstidspunkt)
            .and_then(|t| parse_pdl_datetime(&t));
        Self {
            innflytting: true,
            dato,
        }
    }

    fn fra_utflytting(utflytting: UtflyttingFraNorge) -> Flytting {
        let dato = utflytting
            .utflyttingsdato
            .and_then(|t| Date::parse(&t, DATE_FORMAT).ok());
        Self {
            innflytting: false,
            dato,
        }
    }
}

fn parse_pdl_datetime(s: &str) -> Option<Date> {
    types::time::parse_rfc3339(s)
        .map(|datetime| datetime.date())
        .ok()
        .or_else(|| {
            PrimitiveDateTime::parse(s, PRIMITIVE_FORMAT)
                .ok()
                .map(|datetime| datetime.assume_utc().date())
        })
}

#[cfg(test)]
mod tests {
    use crate::fakta::UtledeFakta;
    use crate::fakta::utflytting_fakta::UtledeUtflyttingFakta;
    use interne_hendelser::vo::Opplysning::{
        IkkeMuligAaIdentifisereSisteFlytting, IngenFlytteInformasjon, SisteFlyttingVarInnTilNorge,
        SisteFlyttingVarUtAvNorge,
    };
    use pdl_graphql::pdl::{
        InnflyttingTilNorge, InnflyttingTilNorgeFolkeregistermetadata, Person, UtflyttingFraNorge,
    };
    use time::{Date, Month, OffsetDateTime};

    fn create_person(innflyttet: &Vec<Option<Date>>, utflyttet: &Vec<Option<Date>>) -> Person {
        let innflytting_til_norge = innflyttet
            .iter()
            .map(|t| InnflyttingTilNorge {
                folkeregistermetadata: Some(InnflyttingTilNorgeFolkeregistermetadata {
                    gyldighetstidspunkt: None,
                    ajourholdstidspunkt: t.map(|date| format!("{date}T00:00:00")),
                }),
            })
            .collect::<Vec<InnflyttingTilNorge>>();
        let utflytting_fra_norge = utflyttet
            .iter()
            .map(|&dato| UtflyttingFraNorge {
                utflyttingsdato: dato.map(|date| date.to_string()),
                folkeregistermetadata: None,
            })
            .collect::<Vec<UtflyttingFraNorge>>();
        Person {
            innflytting_til_norge,
            utflytting_fra_norge,
            ..Default::default()
        }
    }

    #[test]
    fn pdl_tidspunkt_med_tidssone_finner_dato_i_utc() {
        assert_eq!(
            super::parse_pdl_datetime("2024-01-01T23:30:00-02:00"),
            Date::from_calendar_date(2024, Month::January, 2).ok()
        );
    }

    #[test]
    fn pdl_naive_tidspunkt_med_og_uten_brøkdel_beholdes() {
        let expected = Date::from_calendar_date(2024, Month::January, 1).ok();
        assert_eq!(super::parse_pdl_datetime("2024-01-01T23:30:00"), expected);
        assert_eq!(
            super::parse_pdl_datetime("2024-01-01T23:30:00.123456"),
            expected
        );
    }

    #[test]
    fn ingen_inn_eller_utflyttinger_gir_ingen_flytte_info_fakta() {
        let innflyttet: Vec<Option<Date>> = vec![];
        let utflyttet: Vec<Option<Date>> = vec![];
        let person = create_person(&innflyttet, &utflyttet);
        let result = UtledeUtflyttingFakta::default().utlede_fakta(&person);
        let fakta = result.unwrap();
        assert_eq!(fakta, vec![IngenFlytteInformasjon]);
    }

    #[test]
    fn kun_innflyttinger_gir_innflytting_fakta() {
        let innflyttet: Vec<Option<Date>> = vec![Some(OffsetDateTime::now_utc().date())];
        let utflyttet: Vec<Option<Date>> = vec![];
        let person = create_person(&innflyttet, &utflyttet);
        let result = UtledeUtflyttingFakta::default().utlede_fakta(&person);
        let fakta = result.unwrap();
        assert_eq!(fakta, vec![SisteFlyttingVarInnTilNorge]);
    }

    #[test]
    fn kun_utflyttinger_gir_utflytting_fakta() {
        let innflyttet: Vec<Option<Date>> = vec![];
        let utflyttet: Vec<Option<Date>> = vec![Some(OffsetDateTime::now_utc().date())];
        let person = create_person(&innflyttet, &utflyttet);
        let result = UtledeUtflyttingFakta::default().utlede_fakta(&person);
        let fakta = result.unwrap();
        assert_eq!(fakta, vec![SisteFlyttingVarUtAvNorge]);
    }

    #[test]
    fn inn_og_utflyttinger_paa_samme_dato_gir_ikke_mulig_aa_vite_fakte() {
        let innflyttet: Vec<Option<Date>> = vec![
            Date::from_calendar_date(2026, Month::January, 13).ok(),
            Date::from_calendar_date(2026, Month::January, 13).ok(),
        ];
        let utflyttet: Vec<Option<Date>> = vec![
            Date::from_calendar_date(2026, Month::January, 13).ok(),
            Date::from_calendar_date(2026, Month::January, 13).ok(),
        ];
        let person = create_person(&innflyttet, &utflyttet);
        let result = UtledeUtflyttingFakta::default().utlede_fakta(&person);
        let fakta = result.unwrap();
        assert_eq!(fakta, vec![IkkeMuligAaIdentifisereSisteFlytting]);
    }

    #[test]
    fn inn_eller_utflyttinger_med_ukjent_dato_gir_ikke_mulig_aa_vite_fakte() {
        let innflyttet: Vec<Option<Date>> =
            vec![Date::from_calendar_date(2026, Month::March, 13).ok(), None];
        let utflyttet: Vec<Option<Date>> =
            vec![Date::from_calendar_date(2026, Month::January, 13).ok()];
        let person = create_person(&innflyttet, &utflyttet);
        let result = UtledeUtflyttingFakta::default().utlede_fakta(&person);
        let fakta = result.unwrap();
        assert_eq!(fakta, vec![IkkeMuligAaIdentifisereSisteFlytting]);
    }

    #[test]
    fn innflytting_etter_utflytting_gir_innflyttet_fakte() {
        let innflyttet: Vec<Option<Date>> =
            vec![Date::from_calendar_date(2026, Month::March, 13).ok()];
        let utflyttet: Vec<Option<Date>> =
            vec![Date::from_calendar_date(2026, Month::January, 13).ok()];
        let person = create_person(&innflyttet, &utflyttet);
        let result = UtledeUtflyttingFakta::default().utlede_fakta(&person);
        let fakta = result.unwrap();
        assert_eq!(fakta, vec![SisteFlyttingVarInnTilNorge]);
    }

    #[test]
    fn utflytting_etter_innflytting_gir_utflyttet_fakte() {
        let innflyttet: Vec<Option<Date>> =
            vec![Date::from_calendar_date(2026, Month::January, 13).ok()];
        let utflyttet: Vec<Option<Date>> =
            vec![Date::from_calendar_date(2026, Month::March, 13).ok()];
        let person = create_person(&innflyttet, &utflyttet);
        let result = UtledeUtflyttingFakta::default().utlede_fakta(&person);
        let fakta = result.unwrap();
        assert_eq!(fakta, vec![SisteFlyttingVarUtAvNorge]);
    }
}
