use crate::model::dao::arbeidssoeker::ArbeidssoekerRow;
use crate::model::dao::kontortilknytning::KontortilknytningRow;
use crate::model::dao::ledighetsperiode_kompakt::LedighetsperiodeKompaktRow;
use crate::model::dao::{arbeidssoeker, kontortilknytning, ledighetsperiode_kompakt};
use crate::model::dto::arbeidssoeker_v2::ArbeidssoekerV2;
use crate::model::dto::kontortilknytning::{KontorType, Kontortilknytning};
use crate::model::dto::ledighetsperiode::LedighetsperiodeKompakt;
use crate::model::dto::request::{
    IdentitetsnummerQueryRequest, PagingRequest, TilknyttetKontorQueryRequest,
};
use crate::model::dto::response_v2::ArbeidsledighetV2Response;
use crate::model::dto::tiltak::{Tiltak, TiltakOpphav, TiltakStatus};
use crate::model::sort::SortOrder;
use sqlx::{Postgres, Transaction};
use time::{Duration, OffsetDateTime};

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
    let kontortilknytning_rows = kontortilknytning::select_by_aktor_ids(tx, &aktor_ider).await?;

    let mut arbeidssoekere = Vec::new();
    for row in arbeidssoeker_rows {
        arbeidssoekere.push(map_row(
            row,
            &ledighetsperiode_rows,
            &kontortilknytning_rows,
        ))
    }
    Ok(arbeidssoekere)
}

fn map_row(
    arbeidssoeker_row: &ArbeidssoekerRow,
    ledighetsperiode_rows: &Vec<LedighetsperiodeKompaktRow>,
    kontortilknytning_rows: &Vec<KontortilknytningRow>,
) -> ArbeidssoekerV2 {
    let ledighetsperiode = find_ledighetsperiode(arbeidssoeker_row, ledighetsperiode_rows);
    /*let arbeidssoeker_siden = ledighetsperiode
    .as_ref()
    .and_then(|l| l.ledig_siden.clone());*/
    let arbeidssoeker_siden = Some(OffsetDateTime::now_utc() - Duration::days(30));
    let siste_relevante_tiltak = Some(Tiltak {
        tittel: "Arbeidsforberedende trening hos Tromsø Fengsel".to_string(),
        tiltak_type: "ARBEIDSFORBEREDENDE_TRENING".to_string(),
        status: TiltakStatus::Paagaaende,
        opphav: TiltakOpphav::TeamTiltak,
        start_dato: Some(OffsetDateTime::now_utc().date() - Duration::days(7)),
        slutt_dato: None,
    }); // TODO Fyll inn ekte tiltak
    let siste_periode_startet = ledighetsperiode.as_ref().map(|l| l.periode_startet.clone());
    let egenvurdert_til = ledighetsperiode
        .as_ref()
        .and_then(|l| l.egenvurdert_til.clone());
    let bekreftelsesloesninger = ledighetsperiode
        .as_ref()
        .map_or_default(|l| l.bekreftelse_paa_vegne_av.iter().cloned().collect());
    let kontortilknytninger = find_kontortilknytninger(arbeidssoeker_row, kontortilknytning_rows);
    ArbeidssoekerV2::new(
        arbeidssoeker_row.id.clone(),
        arbeidssoeker_row.aktor_id.clone(),
        arbeidssoeker_row.identitetsnummer.clone(),
        arbeidssoeker_row.fornavn.clone(),
        arbeidssoeker_row.mellomnavn.clone(),
        arbeidssoeker_row.etternavn.clone(),
        arbeidssoeker_siden,
        siste_periode_startet,
        egenvurdert_til,
        bekreftelsesloesninger,
        siste_relevante_tiltak,
        kontortilknytninger,
    )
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
        Some(filtered[0].into())
    }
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
