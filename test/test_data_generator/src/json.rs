use rdkafka::Timestamp;
use rdkafka::message::OwnedMessage;
use serde::Serialize;

pub struct JsonGenerator;

impl JsonGenerator {
    pub fn create_json_payload(&self, payload: impl Serialize) -> Vec<u8> {
        serde_json::to_vec(&payload).expect("Kunne ikke serialisere payload")
    }

    pub fn create_json_message(
        &self,
        topic: &'static str,
        key: Option<Vec<u8>>,
        payload: Option<impl Serialize>,
    ) -> OwnedMessage {
        let byte_payload = payload.map(|p| self.create_json_payload(p));
        OwnedMessage::new(
            byte_payload,
            key,
            topic.to_string(),
            Timestamp::now(),
            0,
            0,
            None,
        )
    }
}
