pub mod iso8601 {
    use serde::{Deserialize, Deserializer};
    use serde_env_field::EnvField;
    use std::time::Duration;

    /// Støtter `${ENV_VAR}` og `${ENV_VAR:-default}` i tillegg til ISO 8601-verdier direkte.
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Duration, D::Error> {
        let s = EnvField::<String>::deserialize(d)?.into_inner();
        parse(&s).map_err(serde::de::Error::custom)
    }

    fn parse(s: &str) -> Result<Duration, String> {
        let rest = s
            .strip_prefix('P')
            .ok_or_else(|| format!("ISO 8601 duration must start with 'P': '{s}'"))?;

        let (date_part, time_part) = match rest.split_once('T') {
            Some((d, t)) => (d, t),
            None => (rest, ""),
        };

        let mut secs: u64 = 0;

        if !date_part.is_empty() {
            secs += parse_components(date_part, &[('W', 604_800), ('D', 86_400)])
                .map_err(|e| format!("in date part of '{s}': {e}"))?;
        }
        if !time_part.is_empty() {
            secs += parse_components(time_part, &[('H', 3_600), ('M', 60), ('S', 1)])
                .map_err(|e| format!("in time part of '{s}': {e}"))?;
        }

        Ok(Duration::from_secs(secs))
    }

    fn parse_components(s: &str, designators: &[(char, u64)]) -> Result<u64, String> {
        let mut total = 0u64;
        let mut num_start = 0;
        for (i, c) in s.char_indices() {
            if c.is_ascii_digit() {
                continue;
            }
            match designators.iter().find(|&&(d, _)| d == c) {
                Some(&(_, factor)) => {
                    let n: u64 = s[num_start..i]
                        .parse()
                        .map_err(|_| format!("invalid number before '{c}'"))?;
                    total += n * factor;
                    num_start = i + c.len_utf8();
                }
                None => return Err(format!("unexpected designator '{c}'")),
            }
        }
        if num_start != s.len() {
            return Err(format!("trailing characters: '{}'", &s[num_start..]));
        }
        Ok(total)
    }
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;
    use std::time::Duration;

    #[derive(Debug, Deserialize)]
    struct Config {
        #[serde(deserialize_with = "super::iso8601::deserialize")]
        interval: Duration,
    }

    fn parse(toml: &str) -> Result<Config, toml::de::Error> {
        toml::from_str(toml)
    }

    #[test]
    fn leser_iso8601_direkte() {
        let config = parse(r#"interval = "PT1H30M""#).unwrap();
        assert_eq!(config.interval, Duration::from_secs(5400));
    }

    #[test]
    fn leser_iso8601_fra_miljoevariabel() {
        temp_env::with_var("PAW_TEST_DURATION_INTERVAL", Some("PT12H"), || {
            let config = parse(r#"interval = "${PAW_TEST_DURATION_INTERVAL}""#).unwrap();
            assert_eq!(config.interval, Duration::from_secs(43_200));
        });
    }

    #[test]
    fn bruker_default_naar_miljoevariabel_mangler() {
        temp_env::with_var_unset("PAW_TEST_DURATION_MANGLER", || {
            let config = parse(r#"interval = "${PAW_TEST_DURATION_MANGLER:-PT10M}""#).unwrap();
            assert_eq!(config.interval, Duration::from_secs(600));
        });
    }

    #[test]
    fn feiler_naar_miljoevariabel_mangler() {
        temp_env::with_var_unset("PAW_TEST_DURATION_MANGLER", || {
            assert!(parse(r#"interval = "${PAW_TEST_DURATION_MANGLER}""#).is_err());
        });
    }

    #[test]
    fn feiler_paa_ugyldig_verdi_fra_miljoevariabel() {
        temp_env::with_var("PAW_TEST_DURATION_UGYLDIG", Some("10M"), || {
            assert!(parse(r#"interval = "${PAW_TEST_DURATION_UGYLDIG}""#).is_err());
        });
    }
}
