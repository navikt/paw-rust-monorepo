use crate::model::dao::tiltak_deltakelse::TiltakDeltakelseRow;
use mulighetsrommet::vo::deltakelse::Deltakelse;
use std::collections::HashSet;

pub fn skal_endres(rows: &[TiltakDeltakelseRow], historikk: &[Deltakelse]) -> bool {
    let local_rows: HashSet<TiltakDeltakelseRow> = rows.iter().cloned().collect();
    let remote_rows: HashSet<TiltakDeltakelseRow> = historikk.iter().map(|r| r.into()).collect();
    local_rows.len() != remote_rows.len() || local_rows != remote_rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::dao::tiltak_deltakelse::TiltakOpphav;
    use chrono::{DateTime, Utc};
    use mulighetsrommet::tiltakshistorikk::TiltakshistorikkV1Response;
    use uuid::Uuid;

    fn deltakelse(id: &Uuid, oppdatert: &DateTime<Utc>) -> Deltakelse {
        serde_json::from_value::<TiltakshistorikkV1Response>(serde_json::json!({
            "historikk": [{
                "type": "TeamTiltakAvtale",
                "norskIdent": "01017012345",
                "startDato": null,
                "sluttDato": null,
                "opprettetTidspunkt": "2026-01-01T00:00:00Z",
                "oppdatertTidspunkt": oppdatert.to_rfc3339(),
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

    fn row(deltakelse_id: &Uuid, oppdatert_tidspunkt: &DateTime<Utc>) -> TiltakDeltakelseRow {
        TiltakDeltakelseRow::new(
            deltakelse_id.clone(),
            oppdatert_tidspunkt.clone(),
            TiltakOpphav::TeamTiltak,
        )
    }

    fn utc(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s)
            .expect("Malformed timestamp")
            .to_utc()
    }

    const T1: &str = "2026-01-01T00:00:00Z";
    const T2: &str = "2026-01-02T00:00:00Z";

    #[test]
    fn tom_og_tom_er_uendret() {
        assert!(!skal_endres(&[], &[]));
    }

    #[test]
    fn lik_mengde_er_uendret_uavhengig_av_rekkefoelge() {
        let id_1 = Uuid::new_v4();
        let id_2 = Uuid::new_v4();
        let time_1 = utc(T1);
        let time_2 = utc(T2);
        let lagret = [row(&id_1, &time_1), row(&id_2, &time_2)];
        let historikk = [deltakelse(&id_2, &time_2), deltakelse(&id_1, &time_1)];
        assert!(!skal_endres(&lagret, &historikk));
    }

    #[test]
    fn ny_deltakelse_er_endret() {
        let id_1 = Uuid::new_v4();
        let id_2 = Uuid::new_v4();
        let time_1 = utc(T1);
        let lagret = [row(&id_1, &time_1)];
        let historikk = [deltakelse(&id_1, &time_1), deltakelse(&id_2, &time_1)];
        assert!(skal_endres(&lagret, &historikk));
    }

    #[test]
    fn nytt_tidspunkt_er_endret() {
        let id_1 = Uuid::new_v4();
        let time_1 = utc(T1);
        let time_2 = utc(T2);
        let lagret = [row(&id_1, &time_1)];
        let historikk = [deltakelse(&id_1, &time_2)];
        assert!(skal_endres(&lagret, &historikk));
    }

    #[test]
    fn forsvunnet_deltakelse_er_endret() {
        let id_1 = Uuid::new_v4();
        let id_2 = Uuid::new_v4();
        let time_1 = utc(T1);
        let lagret = [row(&id_1, &time_1), row(&id_2, &time_1)];
        let historikk = [deltakelse(&id_1, &time_1)];
        assert!(skal_endres(&lagret, &historikk));
    }

    #[test]
    fn alt_forsvunnet_er_endret() {
        let id_1 = Uuid::new_v4();
        let time_1 = utc(T1);
        let lagret = [row(&id_1, &time_1)];
        assert!(skal_endres(&lagret, &[]));
    }

    #[test]
    fn foerste_synk_med_historikk_er_endret() {
        let id_1 = Uuid::new_v4();
        let time_1 = utc(T1);
        let historikk = [deltakelse(&id_1, &time_1)];
        assert!(skal_endres(&[], &historikk));
    }

    #[test]
    fn samme_id_to_ganger_i_responsen_gir_ikke_falsk_endring() {
        let id_1 = Uuid::new_v4();
        let time_1 = utc(T1);
        let lagret = [row(&id_1, &time_1)];
        let historikk = [deltakelse(&id_1, &time_1), deltakelse(&id_1, &time_1)];
        assert!(!skal_endres(&lagret, &historikk));
    }
}
