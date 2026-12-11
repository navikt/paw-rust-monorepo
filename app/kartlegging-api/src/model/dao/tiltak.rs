use mulighetsrommet::vo::Deltakelse;
use sqlx::{FromRow, Postgres, Transaction};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

#[derive(Debug, FromRow)]
pub(crate) struct TiltakRow {
    pub id: Uuid,
    pub arbeidssoeker_id: i64,
    pub identitetsnummer: String,
    pub tittel: String,
    #[sqlx(rename = "type")]
    pub tiltak_type: String,
    pub status: String,
    pub opphav: String,
    pub start_dato: Option<Date>,
    pub slutt_dato: Option<Date>,
    pub opprettet_tidspunkt: OffsetDateTime,
    pub oppdatert_tidspunkt: OffsetDateTime,
}

impl From<&Deltakelse> for TiltakRow {
    fn from(value: &Deltakelse) -> Self {
        match value {
            Deltakelse::ArenaDeltakelse(d) => Self {
                id: d.id,
                arbeidssoeker_id: 0,
                identitetsnummer: d.norsk_ident.to_string(),
                tittel: d.tittel.to_string(),
                tiltak_type: d.tiltakstype.tiltakskode.to_string(),
                status: d.status.as_ref().to_string(),
                opphav: d.opphav.as_ref().to_string(),
                start_dato: d.start_dato,
                slutt_dato: d.slutt_dato,
                opprettet_tidspunkt: d.opprettet_tidspunkt,
                oppdatert_tidspunkt: d.oppdatert_tidspunkt,
            },
            Deltakelse::TeamKometDeltakelse(d) => Self {
                id: d.id,
                arbeidssoeker_id: 0,
                identitetsnummer: d.norsk_ident.to_string(),
                tittel: d.tittel.to_string(),
                tiltak_type: d.tiltakstype.tiltakskode.as_ref().to_string(),
                status: d.status.status.as_ref().to_string(),
                opphav: d.opphav.as_ref().to_string(),
                start_dato: d.start_dato,
                slutt_dato: d.slutt_dato,
                opprettet_tidspunkt: d.opprettet_tidspunkt,
                oppdatert_tidspunkt: d.oppdatert_tidspunkt,
            },
            Deltakelse::TeamTiltakAvtale(d) => Self {
                id: d.id,
                arbeidssoeker_id: 0,
                identitetsnummer: d.norsk_ident.to_string(),
                tittel: d.tittel.to_string(),
                tiltak_type: d.tiltakstype.tiltakskode.as_ref().to_string(),
                status: d.status.as_ref().to_string(),
                opphav: d.opphav.as_ref().to_string(),
                start_dato: d.start_dato,
                slutt_dato: d.slutt_dato,
                opprettet_tidspunkt: d.opprettet_tidspunkt,
                oppdatert_tidspunkt: d.oppdatert_tidspunkt,
            },
        }
    }
}

#[allow(unused)]
#[tracing::instrument(skip_all)]
pub async fn select_by_arbeidssoeker_id(
    tx: &mut Transaction<'_, Postgres>,
    arbeidssoeker_id: &i64,
) -> anyhow::Result<Vec<TiltakRow>> {
    tracing::debug!("Select tiltak by arbeidssoeker_id");
    let rows = sqlx::query_as::<_, TiltakRow>(
        r#"
        SELECT
            id,
            arbeidssoeker_id,
            identitetsnummer,
            tittel,
            type,
            status,
            opphav,
            start_dato,
            slutt_dato,
            opprettet_tidspunkt AT TIME ZONE 'UTC' AS opprettet_tidspunkt,
            oppdatert_tidspunkt AT TIME ZONE 'UTC' AS oppdatert_tidspunkt
        FROM tiltak
        WHERE arbeidssoeker_id = $1
        ORDER BY start_dato DESC NULLS LAST
        "#,
    )
    .bind(arbeidssoeker_id)
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows)
}

#[allow(unused)]
#[tracing::instrument(skip_all)]
pub async fn select_by_arbeidssoeker_ids_and_statuses(
    tx: &mut Transaction<'_, Postgres>,
    arbeidssoeker_ids: &[i64],
    statuses: &[String],
) -> anyhow::Result<Vec<TiltakRow>> {
    tracing::debug!("Select tiltak by arbeidssoeker_ids and statuses");
    let rows = sqlx::query_as::<_, TiltakRow>(
        r#"
        SELECT
            id,
            arbeidssoeker_id,
            identitetsnummer,
            tittel,
            type,
            status,
            opphav,
            start_dato,
            slutt_dato,
            opprettet_tidspunkt AT TIME ZONE 'UTC' AS opprettet_tidspunkt,
            oppdatert_tidspunkt AT TIME ZONE 'UTC' AS oppdatert_tidspunkt
        FROM tiltak
        WHERE arbeidssoeker_id = ANY($1) AND status = ANY($2)
        ORDER BY start_dato DESC NULLS LAST
        "#,
    )
    .bind(arbeidssoeker_ids)
    .bind(statuses)
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows)
}

#[tracing::instrument(skip_all)]
pub async fn insert<'a>(
    tx: &mut Transaction<'_, Postgres>,
    row: &'a TiltakRow,
) -> anyhow::Result<u64> {
    tracing::debug!("Insert tiltak");
    let result = sqlx::query(
        r#"
        INSERT INTO tiltak (
            id,
            arbeidssoeker_id,
            identitetsnummer,
            tittel,
            type,
            status,
            opphav,
            start_dato,
            slutt_dato,
            opprettet_tidspunkt,
            oppdatert_tidspunkt,
            inserted_timestamp
        ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
        "#,
    )
    .bind(&row.id)
    .bind(&row.arbeidssoeker_id)
    .bind(&row.identitetsnummer)
    .bind(&row.tittel)
    .bind(&row.tiltak_type)
    .bind(&row.status)
    .bind(&row.opphav)
    .bind(&row.start_dato)
    .bind(&row.slutt_dato)
    .bind(&row.opprettet_tidspunkt)
    .bind(&row.oppdatert_tidspunkt)
    .bind(OffsetDateTime::now_utc())
    .execute(&mut **tx)
    .await?;
    Ok(result.rows_affected())
}

#[tracing::instrument(skip_all)]
pub async fn delete_by_arbeidssoeker_id(
    tx: &mut Transaction<'_, Postgres>,
    arbeidssoeker_id: &i64,
) -> anyhow::Result<u64> {
    tracing::debug!("Count tiltak by arbeidssoeker_id");
    let result = sqlx::query(
        r#"
        DELETE FROM tiltak
        WHERE arbeidssoeker_id = $1
        "#,
    )
    .bind(arbeidssoeker_id)
    .execute(&mut **tx)
    .await?;
    Ok(result.rows_affected())
}
