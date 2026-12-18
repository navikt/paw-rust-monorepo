use eksterne_hendelser::{bekreftelse::bekreftelse::Bekreftelse, vo::metadata::Metadata};
use sqlx::{FromRow, Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Debug, FromRow)]
pub(crate) struct BekreftelseRow {
    pub id: Uuid,
    pub periode_id: Uuid,
    pub gjelder_fra: OffsetDateTime,
    pub gjelder_til: OffsetDateTime,
    pub har_jobbet: bool,
    pub vil_fortsette: bool,
    pub bekreftelsesloesning: String,
    pub tidspunkt: OffsetDateTime,
}

impl From<&Bekreftelse> for BekreftelseRow {
    fn from(hendelse: &Bekreftelse) -> Self {
        Self {
            id: hendelse.id,
            periode_id: hendelse.periode_id,
            gjelder_fra: hendelse.svar.gjelder_fra,
            gjelder_til: hendelse.svar.gjelder_til,
            har_jobbet: hendelse.svar.har_jobbet_i_denne_perioden,
            vil_fortsette: hendelse.svar.vil_fortsette_som_arbeidssoeker,
            bekreftelsesloesning: hendelse.bekreftelsesloesning.as_ref().to_string(),
            tidspunkt: hendelse.svar.sendt_inn_av.tidspunkt().to_owned(),
        }
    }
}

#[tracing::instrument(skip_all)]
pub async fn count_by_id(tx: &mut Transaction<'_, Postgres>, id: &Uuid) -> anyhow::Result<i64> {
    tracing::debug!("Count bekreftelser by id");
    let count = sqlx::query_scalar(
        r#"
        SELECT COUNT(*)
        FROM bekreftelser
        WHERE id = $1
        "#,
    )
    .bind(id)
    .fetch_one(&mut **tx)
    .await?;
    Ok(count)
}

#[allow(unused)]
#[tracing::instrument(skip_all)]
pub async fn select_by_id(
    tx: &mut Transaction<'_, Postgres>,
    id: &Uuid,
) -> anyhow::Result<Option<BekreftelseRow>> {
    tracing::debug!("Select bekreftelse by id");
    let row = sqlx::query_as::<_, BekreftelseRow>(
        r#"
        SELECT
            id,
            periode_id,
            gjelder_fra AT TIME ZONE 'UTC' AS gjelder_fra,
            gjelder_til AT TIME ZONE 'UTC' AS gjelder_til,
            har_jobbet,
            vil_fortsette,
            bekreftelsesloesning,
            tidspunkt   AT TIME ZONE 'UTC' AS tidspunkt
        FROM bekreftelser
        WHERE id = $1
        "#,
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(row)
}

#[tracing::instrument(skip_all)]
pub async fn select_by_periode_id(
    tx: &mut Transaction<'_, Postgres>,
    periode_id: &Uuid,
) -> anyhow::Result<Vec<BekreftelseRow>> {
    tracing::debug!("Select bekreftelser by periode_id");
    let rows = sqlx::query_as::<_, BekreftelseRow>(
        r#"
        SELECT
            id,
            periode_id,
            gjelder_fra AT TIME ZONE 'UTC' AS gjelder_fra,
            gjelder_til AT TIME ZONE 'UTC' AS gjelder_til,
            har_jobbet,
            vil_fortsette,
            bekreftelsesloesning,
            tidspunkt   AT TIME ZONE 'UTC' AS tidspunkt
        FROM bekreftelser
        WHERE periode_id = $1
        ORDER BY gjelder_fra
        "#,
    )
    .bind(periode_id)
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows)
}

#[tracing::instrument(skip_all)]
pub async fn select_by_periode_ids(
    tx: &mut Transaction<'_, Postgres>,
    periode_ids: &Vec<Uuid>,
) -> anyhow::Result<Vec<BekreftelseRow>> {
    tracing::debug!("Select bekreftelser by periode_id");
    let rows = sqlx::query_as::<_, BekreftelseRow>(
        r#"
        SELECT
            id,
            periode_id,
            gjelder_fra AT TIME ZONE 'UTC' AS gjelder_fra,
            gjelder_til AT TIME ZONE 'UTC' AS gjelder_til,
            har_jobbet,
            vil_fortsette,
            bekreftelsesloesning,
            tidspunkt   AT TIME ZONE 'UTC' AS tidspunkt
        FROM bekreftelser
        WHERE periode_id = ANY($1)
        ORDER BY gjelder_fra
        "#,
    )
    .bind(periode_ids)
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows)
}

#[tracing::instrument(skip_all)]
pub async fn insert(
    tx: &mut Transaction<'_, Postgres>,
    row: &BekreftelseRow,
) -> anyhow::Result<u64> {
    tracing::debug!("Insert bekreftelse");
    let result = sqlx::query(
        r#"
        INSERT INTO bekreftelser (
            id,
            periode_id,
            gjelder_fra,
            gjelder_til,
            har_jobbet,
            vil_fortsette,
            bekreftelsesloesning,
            tidspunkt,
            inserted_timestamp
        ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
        "#,
    )
    .bind(row.id)
    .bind(row.periode_id)
    .bind(row.gjelder_fra)
    .bind(row.gjelder_til)
    .bind(row.har_jobbet)
    .bind(row.vil_fortsette)
    .bind(&row.bekreftelsesloesning)
    .bind(row.tidspunkt)
    .bind(OffsetDateTime::now_utc())
    .execute(&mut **tx)
    .await?;
    Ok(result.rows_affected())
}

#[tracing::instrument(skip_all)]
pub async fn update(
    tx: &mut Transaction<'_, Postgres>,
    row: &BekreftelseRow,
) -> anyhow::Result<u64> {
    tracing::debug!("Update bekreftelse");
    let result = sqlx::query(
        r#"
        UPDATE bekreftelser SET (
            periode_id,
            gjelder_fra,
            gjelder_til,
            har_jobbet,
            vil_fortsette,
            bekreftelsesloesning,
            tidspunkt,
            updated_timestamp
        ) = ($2, $3, $4, $5, $6, $7, $8, $9) WHERE id = $1
        "#,
    )
    .bind(row.id)
    .bind(row.periode_id)
    .bind(row.gjelder_fra)
    .bind(row.gjelder_til)
    .bind(row.har_jobbet)
    .bind(row.vil_fortsette)
    .bind(&row.bekreftelsesloesning)
    .bind(row.tidspunkt)
    .bind(OffsetDateTime::now_utc())
    .execute(&mut **tx)
    .await?;
    Ok(result.rows_affected())
}
