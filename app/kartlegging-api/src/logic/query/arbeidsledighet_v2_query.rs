use crate::model::dao::arbeidssoeker::ArbeidssoekerRow;
use crate::model::dao::bekreftelse::BekreftelseRow;
use crate::model::dao::kontortilknytning::KontortilknytningRow;
use crate::model::dao::ledighetsperiode_kompakt::LedighetsperiodeKompaktRow;
use crate::model::dao::tiltak::TiltakRow;
use crate::model::dao::{
    arbeidssoeker, bekreftelse, kontortilknytning, ledighetsperiode_kompakt, tiltak,
};
use crate::model::dto::arbeidssoeker_v2::ArbeidssoekerV2;
use crate::model::dto::kontortilknytning::{KontorType, Kontortilknytning};
use crate::model::dto::ledighetsperiode::LedighetsperiodeKompakt;
use crate::model::dto::request::{
    IdentitetsnummerQueryRequest, PagingRequest, TilknyttetKontorQueryRequest,
};
use crate::model::dto::response_v2::ArbeidsledighetV2Response;
use crate::model::dto::tiltak::{Tiltak, TiltakStatus};
use crate::model::sort::SortOrder;
use sqlx::{Postgres, Transaction};
use std::cmp::Ordering;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

#[tracing::instrument(skip_all)]
pub async fn finn_for_identitetsnummer_query_request(
    tx: &mut Transaction<'_, Postgres>,
    request: &IdentitetsnummerQueryRequest,
) -> anyhow::Result<ArbeidsledighetV2Response> {
    let identitetsnummer = &request.identitetsnummer;
    let paging = request.paging.clone().unwrap_or_else(|| PagingRequest {
        page: 1,
        page_size: 1000,
        sort_order: SortOrder::Ascending,
    });
    tracing::info!(
        "Finner arbeidssøkere for identitetsnummer, offset {}, limit {}, sort_order {}",
        paging.offset(),
        paging.limit(),
        paging.sort_order.to_string()
    );
    let arbeidssoeker_rows =
        arbeidssoeker::select_by_identitetsnummer(tx, &identitetsnummer).await?;
    let arbeidssoekere = map_rows(tx, &arbeidssoeker_rows).await?;
    let hit_size = arbeidssoekere.len() as i32;
    let total_count = arbeidssoeker_rows.len() as i64;
    Ok(ArbeidsledighetV2Response {
        arbeidssoekere,
        paging: paging.as_response(hit_size, total_count),
    })
}

#[tracing::instrument(skip_all)]
pub async fn finn_for_kontortilknytning_query_request(
    tx: &mut Transaction<'_, Postgres>,
    request: &TilknyttetKontorQueryRequest,
) -> anyhow::Result<ArbeidsledighetV2Response> {
    let kontor_id = &request.kontor_id;
    let kontor_typer = request
        .kontor_type
        .clone()
        .map(|kt| vec![kt])
        .unwrap_or(vec![
            KontorType::Arbeidsoppfolging,
            KontorType::Arena,
            KontorType::GeografiskTilknytning,
        ])
        .iter()
        .map(|kt| kt.as_ref().to_string())
        .collect::<Vec<String>>();
    let paging = request.paging.clone().unwrap_or_else(|| PagingRequest {
        page: 1,
        page_size: 1000,
        sort_order: SortOrder::Ascending,
    });

    let total_count = arbeidssoeker::count_by_kontortilknytning(
        tx,
        &kontor_id,
        &kontor_typer,
        &request.ledig_siden,
    )
    .await?;
    let kontor_join = kontor_typer
        .iter()
        .map(|k| k.to_string())
        .collect::<Vec<String>>()
        .join(", ");
    tracing::info!(
        "Finner arbeidssøkere for tilknyttet kontor av typer {}, offset {}, limit {}, sort_order {}",
        kontor_join,
        paging.offset(),
        paging.limit(),
        paging.sort_order.to_string()
    );
    let arbeidssoeker_rows = arbeidssoeker::select_by_kontortilknytning(
        tx,
        &kontor_id,
        &kontor_typer,
        &request.ledig_siden,
        paging.offset(),
        paging.limit(),
        &paging.sort_order,
    )
    .await?;
    let arbeidssoekere = map_rows(tx, &arbeidssoeker_rows).await?;
    let hit_size = arbeidssoekere.len() as i32;
    Ok(ArbeidsledighetV2Response::new(
        arbeidssoekere,
        paging.as_response(hit_size, total_count),
    ))
}

async fn map_rows(
    tx: &mut Transaction<'_, Postgres>,
    arbeidssoeker_rows: &Vec<ArbeidssoekerRow>,
) -> anyhow::Result<Vec<ArbeidssoekerV2>> {
    let arbeidssoeker_ider: Vec<i64> = arbeidssoeker_rows.iter().map(|row| row.id).collect();
    let aktor_ider: Vec<String> = arbeidssoeker_rows
        .iter()
        .map(|row| row.aktor_id.clone())
        .collect();

    let ledighetsperiode_rows =
        ledighetsperiode_kompakt::select_by_arbeidssoeker_ids(tx, &arbeidssoeker_ider).await?;
    let periode_ids = ledighetsperiode_rows
        .iter()
        .map(|row| row.periode_id.clone())
        .collect();
    let bekreftelse_rows = bekreftelse::select_by_periode_ids(tx, &periode_ids).await?;
    let kontortilknytning_rows = kontortilknytning::select_by_aktor_ids(tx, &aktor_ider).await?;
    let tiltak_rows = tiltak::select_by_arbeidssoeker_ids_and_statuses(
        tx,
        &arbeidssoeker_ider,
        &TiltakStatus::til_opphav_statuser(),
    )
    .await?;

    let mut arbeidssoekere = Vec::new();
    for row in arbeidssoeker_rows {
        arbeidssoekere.push(map_row(
            row,
            &ledighetsperiode_rows,
            &bekreftelse_rows,
            &kontortilknytning_rows,
            &tiltak_rows,
        ))
    }
    Ok(arbeidssoekere)
}

fn map_row(
    arbeidssoeker_row: &ArbeidssoekerRow,
    ledighetsperiode_rows: &Vec<LedighetsperiodeKompaktRow>,
    bekreftelse_rows: &Vec<BekreftelseRow>,
    kontortilknytning_rows: &Vec<KontortilknytningRow>,
    tiltak_rows: &Vec<TiltakRow>,
) -> ArbeidssoekerV2 {
    let ledighetsperiode = find_ledighetsperiode(arbeidssoeker_row, ledighetsperiode_rows);
    let ikke_jobbet_siden = ledighetsperiode
        .as_ref()
        .and_then(|l| l.ledig_siden.clone())
        .map(|i| i.date());
    let siste_relevante_tiltak = find_siste_relevante_tiltak(arbeidssoeker_row, tiltak_rows);
    let aktiv_periode_startet = ledighetsperiode.as_ref().map(|l| l.periode_startet.clone());
    let siste_bekreftelse_levert = ledighetsperiode
        .as_ref()
        .and_then(|l| finn_siste_bekreftelse_tidspunkt(&l.periode_id, bekreftelse_rows));
    let helt_ledig_siden = kalkuler_helt_ledig_siden(&ikke_jobbet_siden, &siste_relevante_tiltak);
    let egenvurdert_til = ledighetsperiode
        .as_ref()
        .and_then(|l| l.egenvurdert_til.clone());
    let bekreftelse_paa_vegne_av = ledighetsperiode
        .as_ref()
        .map_or_default(|l| l.bekreftelse_paa_vegne_av.iter().cloned().collect());
    let kontortilknytninger = find_kontortilknytninger(arbeidssoeker_row, kontortilknytning_rows);
    ArbeidssoekerV2 {
        id: arbeidssoeker_row.id.clone(),
        aktor_id: arbeidssoeker_row.aktor_id.clone(),
        identitetsnummer: arbeidssoeker_row.identitetsnummer.clone(),
        fornavn: arbeidssoeker_row.fornavn.clone(),
        mellomnavn: arbeidssoeker_row.mellomnavn.clone(),
        etternavn: arbeidssoeker_row.etternavn.clone(),
        periode_startet: None, // TODO Fyll inn med ekte data
        aktiv_periode_startet,
        siste_bekreftelse_levert,
        ikke_jobbet_siden,
        helt_ledig_siden,
        egenvurdert_til,
        bekreftelse_paa_vegne_av,
        siste_relevante_tiltak,
        kontortilknytninger,
    }
}

fn find_ledighetsperiode(
    arbeidssoeker_row: &ArbeidssoekerRow,
    ledighetsperiode_rows: &Vec<LedighetsperiodeKompaktRow>,
) -> Option<LedighetsperiodeKompakt> {
    let filtered: Vec<&LedighetsperiodeKompaktRow> = ledighetsperiode_rows
        .iter()
        .filter(|&row| row.arbeidssoeker_id == arbeidssoeker_row.id)
        .collect();
    if filtered.is_empty() {
        None
    } else {
        // TODO Håndtere flere ledighetsperioder
        Some(filtered[0].into())
    }
}

fn finn_siste_bekreftelse_tidspunkt(
    periode_id: &Uuid,
    bekreftelse_rows: &Vec<BekreftelseRow>,
) -> Option<OffsetDateTime> {
    bekreftelse_rows
        .iter()
        .filter(|&b| &b.periode_id == periode_id)
        .map(|b| b.tidspunkt.clone())
        .max()
}

fn find_kontortilknytninger(
    arbeidssoeker_row: &ArbeidssoekerRow,
    kontortilknytning_rows: &Vec<KontortilknytningRow>,
) -> Vec<Kontortilknytning> {
    kontortilknytning_rows
        .iter()
        .filter(|&row| row.aktor_id == arbeidssoeker_row.aktor_id)
        .map(|row| row.into())
        .collect()
}

fn find_siste_relevante_tiltak(
    arbeidssoeker_row: &ArbeidssoekerRow,
    tiltak_rows: &Vec<TiltakRow>,
) -> Option<Tiltak> {
    let mut tiltak: Vec<Tiltak> = tiltak_rows
        .iter()
        .filter(|&row| row.arbeidssoeker_id == arbeidssoeker_row.id)
        .map(|row| row.into())
        .collect();
    tiltak.sort_by(|r1, r2| match (r1.start_dato, r2.start_dato) {
        (Some(d1), Some(d2)) => d1.cmp(&d2),  // Nyeste dato sist
        (Some(_), None) => Ordering::Greater, // Dato kommer etter None
        (None, Some(_)) => Ordering::Less,    // None kommer før Dato
        (None, None) => Ordering::Equal,      // Lik når begge er None
    });
    tiltak.pop() // Tar siste element, om det finnes
}

fn kalkuler_helt_ledig_siden(
    ikke_jobbet_siden: &Option<Date>,
    tiltak: &Option<Tiltak>,
) -> Option<Date> {
    match (ikke_jobbet_siden, tiltak) {
        (None, None) => {
            // Ingen satt
            None
        }
        (Some(i), None) => {
            // Kun arbeidssøker
            Some(i.clone())
        }
        (None, Some(t)) => match t.start_dato {
            // Kun tiltak
            Some(_) => match t.slutt_dato {
                Some(slutt) => Some(slutt),
                None => Some(OffsetDateTime::now_utc().date()), // TODO Skal sette til None om ingen info om ledighet?
            },
            None => None,
        },
        (Some(i), Some(t)) => match t.start_dato {
            // Er arbeidssøker med tiltak
            Some(_) => match t.slutt_dato {
                Some(slutt) => Some(slutt),
                None => Some(OffsetDateTime::now_utc().date()),
            },
            None => Some(i.clone()), // Tiltak har ingen start-dato
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mulighetsrommet::vo::ArenaStatus;
    use time::macros::{date, datetime};
    use time::{Date, OffsetDateTime};
    use uuid::Uuid;

    fn arbeidssoeker_row(id: i64) -> ArbeidssoekerRow {
        ArbeidssoekerRow::new(
            id,
            format!("100101019000{id}"),
            format!("0101019000{id}"),
            Some("Test".to_string()),
            None,
            Some("Testesen".to_string()),
        )
    }

    fn tiltak_row(arbeidssoeker_id: i64, tittel: &str, start_dato: Option<Date>) -> TiltakRow {
        TiltakRow {
            id: Uuid::new_v4(),
            arbeidssoeker_id,
            identitetsnummer: format!("0101019000{arbeidssoeker_id}"),
            tittel: tittel.to_string(),
            tiltak_type: "TEST".to_string(),
            status: ArenaStatus::Gjennomfores.as_ref().to_string(),
            opphav: "ARENA".to_string(),
            start_dato,
            slutt_dato: None,
            opprettet_tidspunkt: OffsetDateTime::now_utc(),
            oppdatert_tidspunkt: OffsetDateTime::now_utc(),
        }
    }

    fn kontortilknytning_row(aktor_id: &str, kontor_id: &str) -> KontortilknytningRow {
        KontortilknytningRow::new(
            Uuid::new_v4(),
            aktor_id.to_string(),
            "01010190001".to_string(),
            kontor_id.to_string(),
            format!("Kontor {kontor_id}"),
            "ARBEIDSOPPFOLGING".to_string(),
            OffsetDateTime::now_utc(),
        )
    }

    fn ledighetsperiode_row(
        arbeidssoeker_id: i64,
        periode_id: Uuid,
        arbeidssoeker_fra: OffsetDateTime,
    ) -> LedighetsperiodeKompaktRow {
        LedighetsperiodeKompaktRow {
            arbeidssoeker_id,
            periode_id,
            arbeidssoeker_fra,
            arbeidsledig_fra: Some(arbeidssoeker_fra),
            arbeidssoeker_til: None,
            egenvurdert_til: None,
            bekreftelse_har_jobbet: None,
            bekreftelse_vil_fortsette: None,
            bekreftelse_paa_vegne_av: vec![],
        }
    }

    #[test]
    fn siste_relevante_tiltak_er_nyeste_start_dato_ved_stigende_input() {
        let arbeidssoeker = arbeidssoeker_row(1);
        let rows = vec![
            tiltak_row(1, "eldst", Some(date!(2024 - 01 - 01))),
            tiltak_row(1, "midten", Some(date!(2025 - 01 - 01))),
            tiltak_row(1, "nyest", Some(date!(2026 - 01 - 01))),
        ];

        let tiltak = find_siste_relevante_tiltak(&arbeidssoeker, &rows).unwrap();

        assert_eq!(tiltak.tittel, "nyest");
        assert_eq!(tiltak.start_dato, Some(date!(2026 - 01 - 01)));
    }

    #[test]
    fn siste_relevante_tiltak_er_nyeste_start_dato_ved_synkende_input() {
        let arbeidssoeker = arbeidssoeker_row(1);
        let rows = vec![
            tiltak_row(1, "nyest", Some(date!(2026 - 01 - 01))),
            tiltak_row(1, "midten", Some(date!(2025 - 01 - 01))),
            tiltak_row(1, "eldst", Some(date!(2024 - 01 - 01))),
        ];

        let tiltak = find_siste_relevante_tiltak(&arbeidssoeker, &rows).unwrap();

        assert_eq!(tiltak.tittel, "nyest");
    }

    #[test]
    fn siste_relevante_tiltak_foretrekker_tiltak_med_start_dato() {
        let arbeidssoeker = arbeidssoeker_row(1);
        let rows = vec![
            tiltak_row(1, "uten-dato-1", None),
            tiltak_row(1, "med-dato", Some(date!(2020 - 01 - 01))),
            tiltak_row(1, "uten-dato-2", None),
        ];

        let tiltak = find_siste_relevante_tiltak(&arbeidssoeker, &rows).unwrap();

        assert_eq!(tiltak.tittel, "med-dato");
    }

    #[test]
    fn siste_relevante_tiltak_returnerer_tiltak_naar_ingen_har_start_dato() {
        let arbeidssoeker = arbeidssoeker_row(1);
        let rows = vec![tiltak_row(1, "a", None), tiltak_row(1, "b", None)];

        let tiltak = find_siste_relevante_tiltak(&arbeidssoeker, &rows).unwrap();

        assert_eq!(tiltak.start_dato, None);
    }

    #[test]
    fn siste_relevante_tiltak_filtrerer_paa_arbeidssoeker_id() {
        let arbeidssoeker = arbeidssoeker_row(1);
        let rows = vec![
            tiltak_row(1, "eget", Some(date!(2024 - 01 - 01))),
            tiltak_row(2, "annens-nyere", Some(date!(2026 - 01 - 01))),
        ];

        let tiltak = find_siste_relevante_tiltak(&arbeidssoeker, &rows).unwrap();

        assert_eq!(tiltak.tittel, "eget");
    }

    #[test]
    fn siste_relevante_tiltak_er_none_uten_egne_tiltak() {
        let arbeidssoeker = arbeidssoeker_row(1);
        let rows = vec![tiltak_row(2, "annens", Some(date!(2026 - 01 - 01)))];

        assert!(find_siste_relevante_tiltak(&arbeidssoeker, &rows).is_none());
        assert!(find_siste_relevante_tiltak(&arbeidssoeker, &vec![]).is_none());
    }

    #[test]
    fn kontortilknytninger_filtreres_paa_aktor_id() {
        let arbeidssoeker = arbeidssoeker_row(1);
        let rows = vec![
            kontortilknytning_row("1001010190001", "0301"),
            kontortilknytning_row("1001010190002", "0402"),
            kontortilknytning_row("1001010190001", "0503"),
        ];

        let kontortilknytninger = find_kontortilknytninger(&arbeidssoeker, &rows);

        let kontor_ider: Vec<&str> = kontortilknytninger
            .iter()
            .map(|k| k.kontor_id.as_str())
            .collect();
        assert_eq!(kontor_ider, vec!["0301", "0503"]);
    }

    #[test]
    fn ledighetsperiode_filtreres_paa_arbeidssoeker_id() {
        let arbeidssoeker = arbeidssoeker_row(1);
        let egen_start = datetime!(2025-06-01 12:00 UTC);
        let rows = vec![
            ledighetsperiode_row(2, Uuid::new_v4(),  datetime!(2026-01-01 12:00 UTC)),
            ledighetsperiode_row(1, Uuid::new_v4(), egen_start),
        ];

        let ledighetsperiode = find_ledighetsperiode(&arbeidssoeker, &rows).unwrap();

        assert_eq!(ledighetsperiode.periode_startet, egen_start);
    }

    #[test]
    fn ledighetsperiode_er_none_uten_egen_periode() {
        let arbeidssoeker = arbeidssoeker_row(1);
        let row = ledighetsperiode_row(2, Uuid::new_v4(), datetime!(2026-01-01 12:00 UTC));
        assert!(find_ledighetsperiode(&arbeidssoeker, &vec![row]).is_none());
    }

    #[test]
    fn map_row_gir_hver_arbeidssoeker_kun_egne_data() {
        let as1 = arbeidssoeker_row(1);
        let as2 = arbeidssoeker_row(2);
        let pid1 = Uuid::new_v4();
        let pid2 = Uuid::new_v4();
        let start1 = datetime!(2025-01-01 08:00 UTC);
        let start2 = datetime!(2025-02-01 08:00 UTC);
        let ledighetsperioder = vec![
            ledighetsperiode_row(1, pid1, start1),
            ledighetsperiode_row(2, pid2, start2),
        ];
        let kontortilknytninger = vec![
            kontortilknytning_row("1001010190001", "0301"),
            kontortilknytning_row("1001010190002", "0402"),
        ];
        let tiltak = vec![
            tiltak_row(1, "as1-gammel", Some(date!(2024 - 01 - 01))),
            tiltak_row(2, "as2-nyest", Some(date!(2026 - 01 - 01))),
            tiltak_row(1, "as1-nyest", Some(date!(2025 - 01 - 01))),
            tiltak_row(2, "as2-gammel", Some(date!(2023 - 01 - 01))),
        ];

        let v1 = map_row(&as1, &ledighetsperioder, &vec![], &kontortilknytninger, &tiltak);
        let v2 = map_row(&as2, &ledighetsperioder, &vec![], &kontortilknytninger, &tiltak);

        assert_eq!(v1.id, 1);
        assert_eq!(v1.aktor_id, "1001010190001");
        assert_eq!(v1.aktiv_periode_startet, Some(start1));
        assert_eq!(v1.ikke_jobbet_siden, Some(start1.date()));
        assert_eq!(v1.kontortilknytninger.len(), 1);
        assert_eq!(v1.kontortilknytninger[0].kontor_id, "0301");
        assert_eq!(v1.siste_relevante_tiltak.unwrap().tittel, "as1-nyest");

        assert_eq!(v2.id, 2);
        assert_eq!(v2.aktor_id, "1001010190002");
        assert_eq!(v2.aktiv_periode_startet, Some(start2));
        assert_eq!(v2.kontortilknytninger.len(), 1);
        assert_eq!(v2.kontortilknytninger[0].kontor_id, "0402");
        assert_eq!(v2.siste_relevante_tiltak.unwrap().tittel, "as2-nyest");
    }
}
