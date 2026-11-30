use mulighetsrommet::vo::Deltakelse;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq, Hash, sqlx::FromRow)]
pub struct TiltakDeltakelseRow {
    pub deltakelse_id: String,
    pub oppdatert_tidspunkt: String,
}

#[tracing::instrument(skip_all)]
pub async fn select_by_periode_id(
    tx: &mut Transaction<'_, Postgres>,
    periode_id: &Uuid,
) -> anyhow::Result<Vec<TiltakDeltakelseRow>> {
    let rows = sqlx::query_as::<_, TiltakDeltakelseRow>(
        r#"
        SELECT deltakelse_id, oppdatert_tidspunkt
        FROM tiltak_deltakelse
        WHERE periode_id = $1
        ORDER BY deltakelse_id
        "#,
    )
    .bind(periode_id)
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows)
}

#[tracing::instrument(skip_all)]
pub async fn erstatt(
    tx: &mut Transaction<'_, Postgres>,
    periode_id: &Uuid,
    rader: &[TiltakDeltakelseRow],
) -> anyhow::Result<u64> {
    sqlx::query(
        r#"
        DELETE FROM tiltak_deltakelse
        WHERE periode_id = $1
        "#,
    )
    .bind(periode_id)
    .execute(&mut **tx)
    .await?;

    let deltakelse_id: Vec<&str> = rader.iter().map(|rad| rad.deltakelse_id.as_str()).collect();
    let oppdatert_tidspunkt: Vec<&str> = rader
        .iter()
        .map(|rad| rad.oppdatert_tidspunkt.as_str())
        .collect();
    let result = sqlx::query(
        r#"
        INSERT INTO tiltak_deltakelse (periode_id, deltakelse_id, oppdatert_tidspunkt)
        SELECT $1, deltakelse_id, oppdatert_tidspunkt
        FROM UNNEST($2::varchar[], $3::varchar[]) AS deltakelser(deltakelse_id, oppdatert_tidspunkt)
        "#,
    )
    .bind(periode_id)
    .bind(deltakelse_id)
    .bind(oppdatert_tidspunkt)
    .execute(&mut **tx)
    .await?;
    Ok(result.rows_affected())
}

#[tracing::instrument(skip_all)]
pub async fn count(tx: &mut Transaction<'_, Postgres>) -> anyhow::Result<i64> {
    let count = sqlx::query_scalar(
        r#"
        SELECT COUNT(*)
        FROM tiltak_deltakelse
        "#,
    )
    .fetch_one(&mut **tx)
    .await?;
    Ok(count)
}

impl From<&Deltakelse> for TiltakDeltakelseRow {
    fn from(value: &Deltakelse) -> Self {
        Self {
            deltakelse_id: value.id().to_string(),
            oppdatert_tidspunkt: value.oppdatert_tidspunkt().to_string(),
        }
    }
}
