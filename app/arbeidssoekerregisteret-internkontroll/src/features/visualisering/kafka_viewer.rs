//! Lenker fra trace-ID-er til trace-søk i Kafka-viewer. Lenken inneholder bare
//! trace-ID, topic-navn og partisjon. Kafka-viewer logger inn brukeren og
//! validerer alle parametere selv.

use paw_rust_base::env::RuntimeEnv;
use reqwest::Url;
use uuid::Uuid;

use super::html::trace_id_tekst;

const DEV: &str = "https://kafka-viewer-arbeidssoekerregisteret.intern.dev.nav.no/trace";
const PROD: &str = "https://kafka-viewer-arbeidssoekerregisteret.intern.nav.no/trace";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KafkaViewerLenker {
    trace_url: Url,
    topics: Vec<String>,
}

impl KafkaViewerLenker {
    /// Kafka-viewer i samme miljø. Lokalt og i ukjente miljøer finnes ingen
    /// viewer å lenke til, så trace-ID-ene vises som tekst.
    pub fn for_miljo(runtime_env: &RuntimeEnv, topics: Vec<String>) -> Option<Self> {
        let trace_url = match runtime_env {
            RuntimeEnv::DevGcp => DEV,
            RuntimeEnv::ProdGcp => PROD,
            RuntimeEnv::Local | RuntimeEnv::UnknownEnv(_) => return None,
        };
        Self::new(trace_url, topics)
    }

    fn new(trace_url: &str, mut topics: Vec<String>) -> Option<Self> {
        topics.sort();
        topics.dedup();
        if topics.is_empty() {
            return None;
        }
        Some(Self {
            trace_url: Url::parse(trace_url).ok()?,
            topics,
        })
    }

    /// Søk etter tracen i alle topicene internkontroll leser, i partisjonen
    /// til meldingen lenken står ved.
    pub fn trace_url(&self, trace_id: Uuid, partisjon: i32) -> String {
        let mut url = self.trace_url.clone();
        {
            let mut query = url.query_pairs_mut();
            query.append_pair("trace_id", &trace_id_tekst(Some(trace_id)));
            for topic in &self.topics {
                query.append_pair("topic", topic);
            }
            query.append_pair("partisjon", &partisjon.to_string());
        }
        url.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRACE: &str = "0af7651916cd43dd8448eb211c80319c";

    fn topics() -> Vec<String> {
        vec!["paw.b-v1".into(), "paw.a-v1".into(), "paw.b-v1".into()]
    }

    #[test]
    fn lenker_til_viewer_i_samme_miljo() {
        let dev = KafkaViewerLenker::for_miljo(&RuntimeEnv::DevGcp, topics()).unwrap();
        let prod = KafkaViewerLenker::for_miljo(&RuntimeEnv::ProdGcp, topics()).unwrap();
        let trace = Uuid::parse_str(TRACE).unwrap();
        assert!(
            dev.trace_url(trace, 2).starts_with(
                "https://kafka-viewer-arbeidssoekerregisteret.intern.dev.nav.no/trace?"
            )
        );
        assert!(
            prod.trace_url(trace, 2)
                .starts_with("https://kafka-viewer-arbeidssoekerregisteret.intern.nav.no/trace?")
        );
        assert!(KafkaViewerLenker::for_miljo(&RuntimeEnv::Local, topics()).is_none());
        assert!(
            KafkaViewerLenker::for_miljo(&RuntimeEnv::UnknownEnv("test".into()), topics())
                .is_none()
        );
        assert!(KafkaViewerLenker::for_miljo(&RuntimeEnv::DevGcp, Vec::new()).is_none());
    }

    #[test]
    fn lenken_inneholder_trace_alle_topics_og_partisjon() {
        let lenker = KafkaViewerLenker::new("https://viewer.invalid/trace", topics()).unwrap();
        let url = lenker.trace_url(Uuid::parse_str(TRACE).unwrap(), 7);
        assert_eq!(
            url,
            format!(
                "https://viewer.invalid/trace?trace_id={TRACE}&topic=paw.a-v1&topic=paw.b-v1&partisjon=7"
            )
        );
    }

    #[test]
    fn topic_navn_kodes_i_lenken() {
        let lenker = KafkaViewerLenker::new(
            "https://viewer.invalid/trace",
            vec!["paw.a&partisjon=1 ø".into()],
        )
        .unwrap();
        let url = lenker.trace_url(Uuid::parse_str(TRACE).unwrap(), 0);
        assert!(url.contains("topic=paw.a%26partisjon%3D1+%C3%B8&partisjon=0"));
    }
}
