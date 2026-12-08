use crate::domain::oppgave_status::OppgaveStatus;
use crate::domain::oppgave_type::OppgaveType;
use anyhow::Result;
use prometheus::{GaugeVec, register_gauge_vec};
use sqlx::{FromRow, Postgres, Transaction};
use std::sync::LazyLock;
use strum::IntoEnumIterator;

static OPPGAVER_PER_STATUS: LazyLock<GaugeVec> = LazyLock::new(|| {
    register_gauge_vec!(
        "veileder_oppgave_oppgaver_total",
        "Antall oppgaver per status og type",
        &["status", "type"]
    )
    .expect("Failed to register veileder_oppgave_oppgaver_total gauge")
});

pub async fn oppdater(transaction: &mut Transaction<'_, Postgres>) -> Result<()> {
    let rader = hent_antall(transaction).await?;
    for oppgave_status in OppgaveStatus::iter() {
        for oppgave_type in OppgaveType::iter() {
            let antall = rader
                .iter()
                .find(|rad| {
                    rad.status == oppgave_status.to_string()
                        && rad.type_ == oppgave_type.to_string()
                })
                .map(|rad| rad.antall)
                .unwrap_or(0);
            OPPGAVER_PER_STATUS
                .with_label_values(&[&oppgave_status.to_string(), &oppgave_type.to_string()])
                .set(antall as f64);
        }
    }
    Ok(())
}

#[derive(Debug, FromRow)]
struct OppgaveStatusAntall {
    status: String,
    #[sqlx(rename = "type")]
    type_: String,
    antall: i64,
}

async fn hent_antall(
    transaction: &mut Transaction<'_, Postgres>,
) -> Result<Vec<OppgaveStatusAntall>> {
    let rader = sqlx::query_as::<_, OppgaveStatusAntall>(
        r#"
        SELECT status, type, COUNT(*) as antall
        FROM oppgaver
        GROUP BY status, type
        "#,
    )
    .fetch_all(&mut **transaction)
    .await?;

    Ok(rader)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::oppgave_functions::lagre_oppgave;
    use crate::domain::oppgave::Oppgave;
    use crate::domain::oppgave_status::OppgaveStatus::{Ferdigbehandlet, Ubehandlet};
    use crate::domain::oppgave_type::OppgaveType::{AvvistUnder18, VurderOppholdsstatus};
    use anyhow::Result;
    use postgres_testcontainer::postgres::setup_postgres_container;
    use time::OffsetDateTime;
    use types::arbeidssoeker_id::ArbeidssoekerId;
    use types::identitetsnummer::Identitetsnummer;
    use uuid::Uuid;

    #[tokio::test]
    async fn test_hent_antall_oppgaver_per_status_og_type() -> Result<()> {
        let postgres_guard = setup_postgres_container()
            .await
            .expect("Failed to start Postgres container");
        let pg_pool = postgres_guard.pg_pool;
        sqlx::migrate!("./migrations").run(&pg_pool).await?;
        let mut tx = pg_pool.begin().await?;

        let avvist_ubehandlet_1 = Oppgave::new(
            Uuid::new_v4(),
            AvvistUnder18,
            Ubehandlet,
            vec![],
            ArbeidssoekerId(1),
            Identitetsnummer::new("12345678901".to_string()).unwrap(),
            OffsetDateTime::now_utc(),
        );
        let avvist_ubehandlet_2 = Oppgave::new(
            Uuid::new_v4(),
            AvvistUnder18,
            Ubehandlet,
            vec![],
            ArbeidssoekerId(2),
            Identitetsnummer::new("12345678902".to_string()).unwrap(),
            OffsetDateTime::now_utc(),
        );
        let avvist_ferdigbehandlet = Oppgave::new(
            Uuid::new_v4(),
            AvvistUnder18,
            Ferdigbehandlet,
            vec![],
            ArbeidssoekerId(3),
            Identitetsnummer::new("12345678903".to_string()).unwrap(),
            OffsetDateTime::now_utc(),
        );
        let vurder_ubehandlet = Oppgave::new(
            Uuid::new_v4(),
            VurderOppholdsstatus,
            Ubehandlet,
            vec![],
            ArbeidssoekerId(4),
            Identitetsnummer::new("12345678904".to_string()).unwrap(),
            OffsetDateTime::now_utc(),
        );

        lagre_oppgave(&avvist_ubehandlet_1, &mut tx).await?;
        lagre_oppgave(&avvist_ubehandlet_2, &mut tx).await?;
        lagre_oppgave(&avvist_ferdigbehandlet, &mut tx).await?;
        lagre_oppgave(&vurder_ubehandlet, &mut tx).await?;
        tx.commit().await?;

        let mut tx = pg_pool.begin().await?;
        let rader = hent_antall(&mut tx).await?;

        let avvist_ubehandlet = rader
            .iter()
            .find(|r| r.status == Ubehandlet.to_string() && r.type_ == AvvistUnder18.to_string())
            .map(|r| r.antall);
        let avvist_ferdigbehandlet = rader
            .iter()
            .find(|r| {
                r.status == Ferdigbehandlet.to_string() && r.type_ == AvvistUnder18.to_string()
            })
            .map(|r| r.antall);
        let vurder_ubehandlet = rader
            .iter()
            .find(|r| {
                r.status == Ubehandlet.to_string() && r.type_ == VurderOppholdsstatus.to_string()
            })
            .map(|r| r.antall);

        assert_eq!(avvist_ubehandlet, Some(2));
        assert_eq!(avvist_ferdigbehandlet, Some(1));
        assert_eq!(vurder_ubehandlet, Some(1));
        assert_eq!(rader.len(), 3);

        Ok(())
    }
}
