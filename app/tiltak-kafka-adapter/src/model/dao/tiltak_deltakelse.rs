use mulighetsrommet::vo::{Deltakelse, TiltakshistorikkOpphav};
use sqlx::{Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq, Hash, sqlx::Type)]
#[sqlx(type_name = "VARCHAR", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TiltakOpphav {
    Arena,
    TeamKomet,
    TeamTiltak,
    Ukjent,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, sqlx::FromRow)]
pub struct TiltakDeltakelseRow {
    pub deltakelse_id: Uuid,
    pub oppdatert_tidspunkt: OffsetDateTime,
    pub opphav: TiltakOpphav,
}

impl TiltakDeltakelseRow {
    pub fn new(
        deltakelse_id: Uuid,
        oppdatert_tidspunkt: OffsetDateTime,
        opphav: TiltakOpphav,
    ) -> Self {
        Self {
            deltakelse_id,
            oppdatert_tidspunkt,
            opphav,
        }
    }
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

#[tracing::instrument(skip_all)]
pub async fn select_by_periode_id(
    tx: &mut Transaction<'_, Postgres>,
    periode_id: &Uuid,
) -> Result<Vec<TiltakDeltakelseRow>, sqlx::Error> {
    let rows = sqlx::query_as::<_, TiltakDeltakelseRow>(
        r#"
        SELECT
            deltakelse_id,
            oppdatert_tidspunkt AT TIME ZONE 'UTC' AS oppdatert_tidspunkt,
            opphav
        FROM tiltak_deltakelse
        WHERE periode_id = $1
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
    rows: &[TiltakDeltakelseRow],
) -> Result<u64, sqlx::Error> {
    sqlx::query(
        r#"
        DELETE FROM tiltak_deltakelse
        WHERE periode_id = $1
        "#,
    )
    .bind(periode_id)
    .execute(&mut **tx)
    .await?;

    let deltakelse_id: Vec<Uuid> = rows.iter().map(|row| row.deltakelse_id).collect();
    let oppdatert_tidspunkt: Vec<OffsetDateTime> =
        rows.iter().map(|row| row.oppdatert_tidspunkt).collect();
    let opphav: Vec<TiltakOpphav> = rows.iter().map(|row| row.opphav.clone()).collect();
    let result = sqlx::query(
        r#"
        INSERT INTO tiltak_deltakelse (periode_id, deltakelse_id, oppdatert_tidspunkt, opphav)
        SELECT $1, deltakelse_id, oppdatert_tidspunkt, opphav
        FROM UNNEST($2::uuid[], $3::timestamp[], $4::varchar[]) AS deltakelser(deltakelse_id, oppdatert_tidspunkt, opphav)
        "#,
    )
    .bind(periode_id)
    .bind(deltakelse_id)
    .bind(oppdatert_tidspunkt)
    .bind(opphav)
    .execute(&mut **tx)
    .await?;
    Ok(result.rows_affected())
}

#[tracing::instrument(skip_all)]
pub async fn delete_by_periode_id(
    tx: &mut Transaction<'_, Postgres>,
    periode_id: &Uuid,
) -> Result<u64, sqlx::Error> {
    let result = sqlx::query(
        r#"
        DELETE FROM tiltak_deltakelse
        WHERE periode_id = $1
        "#,
    )
    .bind(periode_id)
    .execute(&mut **tx)
    .await?;

    Ok(result.rows_affected())
}

impl From<&Deltakelse> for TiltakDeltakelseRow {
    fn from(value: &Deltakelse) -> Self {
        Self {
            deltakelse_id: value.id(),
            oppdatert_tidspunkt: value.oppdatert_tidspunkt(),
            opphav: value.opphav().into(),
        }
    }
}

impl From<TiltakshistorikkOpphav> for TiltakOpphav {
    fn from(opphav: TiltakshistorikkOpphav) -> Self {
        match opphav {
            TiltakshistorikkOpphav::Arena => TiltakOpphav::Arena,
            TiltakshistorikkOpphav::TeamKomet => TiltakOpphav::TeamKomet,
            TiltakshistorikkOpphav::TeamTiltak => TiltakOpphav::TeamTiltak,
            TiltakshistorikkOpphav::Ukjent(_) => TiltakOpphav::Ukjent,
        }
    }
}
