use crate::model::dao::tiltak_deltakelse::TiltakDeltakelseRow;
use mulighetsrommet::vo::deltakelse::Deltakelse;

pub fn kontrollrader(historikk: &[Deltakelse]) -> Vec<TiltakDeltakelseRow> {
    historikk
        .iter()
        .map(|d| TiltakDeltakelseRow {
            deltakelse_id: d.id().to_string(),
            oppdatert_tidspunkt: d.oppdatert_tidspunkt().to_string(),
        })
        .collect()
}

/// Avgjør om historikken skal publiseres på nytt.
///
/// Endret er definert som at mengden `(deltakelse_id, oppdatert_tidspunkt)` i
/// `lagret` er ulik mengden i `historikk`. Rekkefølge betyr ikke noe.
pub fn er_endret(lagret: &[TiltakDeltakelseRow], historikk: &[Deltakelse]) -> bool {
    // TODO 🔴 rød sone: sammenlign mengdene. Se testene under for kravene.
    let _ = (lagret, historikk);
    todo!("er_endret er ikke implementert")
}

#[cfg(test)]
mod tests {
    use super::*;
    use mulighetsrommet::tiltakshistorikk::TiltakshistorikkV1Response;

    fn deltakelse(id: &str, oppdatert: &str) -> Deltakelse {
        serde_json::from_value::<TiltakshistorikkV1Response>(serde_json::json!({
            "historikk": [{
                "type": "TeamTiltakAvtale",
                "norskIdent": "01017012345",
                "startDato": null,
                "sluttDato": null,
                "opprettetTidspunkt": "2026-01-01T00:00:00Z",
                "oppdatertTidspunkt": oppdatert,
                "id": id,
                "tittel": "Arbeidstrening",
                "tiltakstype": {"tiltakskode": "ARBEIDSTRENING", "navn": "Arbeidstrening"},
                "status": "GJENNOMFORES",
                "stillingsprosent": null,
                "dagerPerUke": null,
                "arbeidsgiver": {"organisasjonsnummer": "123456789", "navn": null},
                "opphav": "TEAM_TILTAK"
            }]
        }))
        .unwrap()
        .historikk
        .remove(0)
    }

    fn rad(id: &str, oppdatert: &str) -> TiltakDeltakelseRow {
        TiltakDeltakelseRow {
            deltakelse_id: id.to_string(),
            oppdatert_tidspunkt: oppdatert.to_string(),
        }
    }

    const T1: &str = "2026-01-01T00:00:00Z";
    const T2: &str = "2026-01-02T00:00:00Z";

    #[test]
    fn kontrollrader_henter_id_og_tidspunkt() {
        let rader = kontrollrader(&[deltakelse("a", T1), deltakelse("b", T2)]);
        assert_eq!(rader, vec![rad("a", T1), rad("b", T2)]);
    }

    #[test]
    #[ignore = "rød sone: implementer er_endret"]
    fn tom_og_tom_er_uendret() {
        assert!(!er_endret(&[], &[]));
    }

    #[test]
    #[ignore = "rød sone: implementer er_endret"]
    fn lik_mengde_er_uendret_uavhengig_av_rekkefoelge() {
        let lagret = [rad("a", T1), rad("b", T2)];
        let historikk = [deltakelse("b", T2), deltakelse("a", T1)];
        assert!(!er_endret(&lagret, &historikk));
    }

    #[test]
    #[ignore = "rød sone: implementer er_endret"]
    fn ny_deltakelse_er_endret() {
        let lagret = [rad("a", T1)];
        let historikk = [deltakelse("a", T1), deltakelse("b", T1)];
        assert!(er_endret(&lagret, &historikk));
    }

    #[test]
    #[ignore = "rød sone: implementer er_endret"]
    fn nytt_tidspunkt_er_endret() {
        let lagret = [rad("a", T1)];
        let historikk = [deltakelse("a", T2)];
        assert!(er_endret(&lagret, &historikk));
    }

    #[test]
    #[ignore = "rød sone: implementer er_endret"]
    fn forsvunnet_deltakelse_er_endret() {
        let lagret = [rad("a", T1), rad("b", T1)];
        let historikk = [deltakelse("a", T1)];
        assert!(er_endret(&lagret, &historikk));
    }

    #[test]
    #[ignore = "rød sone: implementer er_endret"]
    fn alt_forsvunnet_er_endret() {
        let lagret = [rad("a", T1)];
        assert!(er_endret(&lagret, &[]));
    }

    #[test]
    #[ignore = "rød sone: implementer er_endret"]
    fn foerste_synk_med_historikk_er_endret() {
        let historikk = [deltakelse("a", T1)];
        assert!(er_endret(&[], &historikk));
    }

    #[test]
    #[ignore = "rød sone: implementer er_endret"]
    fn samme_id_to_ganger_i_responsen_gir_ikke_falsk_endring() {
        let lagret = [rad("a", T1)];
        let historikk = [deltakelse("a", T1), deltakelse("a", T1)];
        assert!(!er_endret(&lagret, &historikk));
    }
}
