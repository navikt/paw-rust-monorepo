use time::Date;

static OSLO: jiff::tz::TimeZone = jiff::tz::get!("Europe/Oslo");

pub fn finn_alder(foedselsdato: Date) -> i32 {
    finn_alder_paa_tidspunkt(foedselsdato, jiff::Timestamp::now())
}

fn finn_alder_paa_tidspunkt(foedselsdato: Date, tidspunkt: jiff::Timestamp) -> i32 {
    let dagens_dato = tidspunkt.to_zoned_datetime(OSLO.clone()).date();
    let mut alder = i32::from(dagens_dato.year()) - foedselsdato.year();
    if (i32::from(dagens_dato.month()), i32::from(dagens_dato.day()))
        < (
            i32::from(u8::from(foedselsdato.month())),
            i32::from(foedselsdato.day()),
        )
    {
        alder -= 1;
    }
    alder
}

#[cfg(test)]
mod tests {
    use super::finn_alder_paa_tidspunkt;
    use time::{Date, Month};

    fn dato(year: i32, month: Month, day: u8) -> Date {
        Date::from_calendar_date(year, month, day).expect("valid date")
    }

    fn tidspunkt(value: &str) -> jiff::Timestamp {
        value.parse().expect("valid UTC timestamp")
    }

    #[test]
    fn alder_er_under_18_foer_og_18_paa_18_aarsdagen_ved_vintermidnatt_i_oslo() {
        let foedselsdato = dato(2006, Month::January, 2);

        assert_eq!(
            finn_alder_paa_tidspunkt(foedselsdato, tidspunkt("2024-01-01T22:59:59Z")),
            17
        );
        assert_eq!(
            finn_alder_paa_tidspunkt(foedselsdato, tidspunkt("2024-01-01T23:00:00Z")),
            18
        );
    }

    #[test]
    fn oslo_dato_foelger_sommer_midnatt() {
        let foedselsdato = dato(2006, Month::June, 2);

        assert_eq!(
            finn_alder_paa_tidspunkt(foedselsdato, tidspunkt("2024-06-01T21:59:59Z")),
            17
        );
        assert_eq!(
            finn_alder_paa_tidspunkt(foedselsdato, tidspunkt("2024-06-01T22:00:00Z")),
            18
        );
    }

    #[test]
    fn skuddarsfoedselsdag_faar_alder_paa_foerste_mars_i_ikke_skuddaar() {
        let foedselsdato = dato(2008, Month::February, 29);

        assert_eq!(
            finn_alder_paa_tidspunkt(foedselsdato, tidspunkt("2026-02-28T12:00:00Z")),
            17
        );
        assert_eq!(
            finn_alder_paa_tidspunkt(foedselsdato, tidspunkt("2026-03-01T12:00:00Z")),
            18
        );
    }
}
