//! Steg 0: topicnavn → topic-ID i databasen.
//!
//! Uttrekket leser bare fra disse fire topicene. Navnene varierer mellom
//! miljøer og kommer fra `paw_kafka`. ID-ene slås opp i tabellen `topic`, så
//! resten av stegene kan filtrere på `record_metadata.topic_id` uten join.

use paw_kafka::topics::{Topic as KafkaTopic, get_topic};
use paw_rust_base::env::RuntimeEnv;
use sqlx::PgConnection;

use super::typer::{Topic, TopicId};

/// Topicnavnene for miljøet.
#[derive(Debug, Clone)]
pub struct Topicnavn {
    pub hendelselogg: &'static str,
    pub bekreftelse: &'static str,
    pub profilering: &'static str,
    pub egenvurdering: &'static str,
}

impl Topicnavn {
    pub fn for_miljo(miljo: &RuntimeEnv) -> Self {
        Self {
            hendelselogg: get_topic(miljo, &KafkaTopic::Hendelselogg),
            bekreftelse: get_topic(miljo, &KafkaTopic::Bekreftelse),
            profilering: get_topic(miljo, &KafkaTopic::Profilering),
            egenvurdering: get_topic(miljo, &KafkaTopic::Egenvurdering),
        }
    }
}

/// De fire topicene med ID.
#[derive(Debug, Clone, Copy)]
pub struct Topics {
    pub hendelselogg: Topic,
    pub bekreftelse: Topic,
    pub profilering: Topic,
    pub egenvurdering: Topic,
}

#[derive(Debug, thiserror::Error)]
pub enum TopicFeil {
    #[error("topicet {0} finnes ikke i databasen")]
    Ukjent(&'static str),
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

pub async fn finn_topics(conn: &mut PgConnection, navn: &Topicnavn) -> Result<Topics, TopicFeil> {
    Ok(Topics {
        hendelselogg: finn_topic(&mut *conn, navn.hendelselogg).await?,
        bekreftelse: finn_topic(&mut *conn, navn.bekreftelse).await?,
        profilering: finn_topic(&mut *conn, navn.profilering).await?,
        egenvurdering: finn_topic(&mut *conn, navn.egenvurdering).await?,
    })
}

async fn finn_topic(conn: &mut PgConnection, navn: &'static str) -> Result<Topic, TopicFeil> {
    let id: Option<TopicId> = sqlx::query_scalar(
        r#"
        SELECT id
        FROM topic
        WHERE name = $1
        "#,
    )
    .bind(navn)
    .fetch_optional(conn)
    .await?;
    let id = id.ok_or(TopicFeil::Ukjent(navn))?;
    Ok(Topic { navn, id })
}
