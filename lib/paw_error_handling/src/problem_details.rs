use axum::Json;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use errors::access::AccessError;
use errors::auth::OAuthError;
use errors::database::DatabaseError;
use errors::validation::ValidationError;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ProblemDetails {
    pub id: Uuid,
    #[serde(rename = "type")]
    pub problem_type: String,
    pub title: String,
    pub status: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    pub instance: String,
    #[serde(with = "::types::time::utc")]
    pub timestamp: OffsetDateTime,
}

impl ProblemDetails {
    pub fn validation_error(instance: &str, detail: &str) -> Self {
        Self {
            id: Uuid::new_v4(),
            problem_type: "urn:paw:http:validation-error".to_string(),
            title: "Bad Request".to_string(),
            status: 400u16,
            detail: Some(detail.to_string()),
            instance: instance.to_string(),
            timestamp: OffsetDateTime::now_utc(),
        }
    }
    pub fn unauthorized(instance: &str, error: OAuthError) -> Self {
        Self {
            id: Uuid::new_v4(),
            problem_type: "urn:paw:http:unauthorized".to_string(),
            title: "Unauthorized".to_string(),
            status: 401u16,
            detail: Some(error.to_string()),
            instance: instance.to_string(),
            timestamp: OffsetDateTime::now_utc(),
        }
    }

    pub fn forbidden(instance: &str, error: AccessError) -> Self {
        Self {
            id: Uuid::new_v4(),
            problem_type: "urn:paw:http:forbidden".to_string(),
            title: "Forbidden".to_string(),
            status: 403u16,
            detail: Some(error.to_string()),
            instance: instance.to_string(),
            timestamp: OffsetDateTime::now_utc(),
        }
    }

    pub fn payload_too_large(instance: &str, detail: &str) -> Self {
        Self {
            id: Uuid::new_v4(),
            problem_type: "urn:paw:http:payload-too-large".to_string(),
            title: "Payload Too Large".to_string(),
            status: 413u16,
            detail: Some(detail.to_string()),
            instance: instance.to_string(),
            timestamp: OffsetDateTime::now_utc(),
        }
    }

    pub fn service_unavailable(instance: &str, detail: &str) -> Self {
        Self {
            id: Uuid::new_v4(),
            problem_type: "urn:paw:http:service-unavailable".to_string(),
            title: "Service Unavailable".to_string(),
            status: 503u16,
            detail: Some(detail.to_string()),
            instance: instance.to_string(),
            timestamp: OffsetDateTime::now_utc(),
        }
    }

    pub fn database_error(instance: &str, detail: &str) -> Self {
        Self {
            id: Uuid::new_v4(),
            problem_type: "urn:paw:http:database-error".to_string(),
            title: "Internal Server Error".to_string(),
            status: 500u16,
            detail: Some(detail.to_string()),
            instance: instance.to_string(),
            timestamp: OffsetDateTime::now_utc(),
        }
    }

    pub fn internal_server_error(instance: &str, detail: Option<String>) -> Self {
        Self {
            id: Uuid::new_v4(),
            problem_type: "urn:paw:default:unhandled-error".to_string(),
            title: "Internal Server Error".to_string(),
            status: 500u16,
            detail,
            instance: instance.to_string(),
            timestamp: OffsetDateTime::now_utc(),
        }
    }
}

impl IntoResponse for ProblemDetails {
    fn into_response(self) -> Response {
        let status = StatusCode::from_u16(self.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let mut response = (status, Json(self)).into_response();
        response.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/problem+json"),
        );
        response
    }
}

impl From<ValidationError> for ProblemDetails {
    fn from(e: ValidationError) -> Self {
        let instance = e.instance();
        Self::validation_error(instance.as_str(), e.to_string().as_str())
    }
}

impl From<OAuthError> for ProblemDetails {
    fn from(e: OAuthError) -> Self {
        tracing::warn!(error = %e, "Autentisering feilet");
        Self::unauthorized("/", e)
    }
}

impl From<AccessError> for ProblemDetails {
    fn from(e: AccessError) -> Self {
        tracing::warn!(error = %e, "Autorisering feilet");
        Self::forbidden("/", e)
    }
}

impl From<DatabaseError> for ProblemDetails {
    fn from(e: DatabaseError) -> Self {
        tracing::error!(error = %e, "Spørring mot database feilet");
        Self::internal_server_error("/", Some("Spørring mot database feilet".to_string()))
    }
}

impl From<anyhow::Error> for ProblemDetails {
    fn from(e: anyhow::Error) -> Self {
        tracing::error!(error = %e, "Det oppsto en uhåndtert feil");
        Self::internal_server_error("/", Some("Det oppsto en uhåndtert feil".to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::ProblemDetails;
    use time::OffsetDateTime;
    use uuid::Uuid;

    #[test]
    fn timestamp_serde_preserves_utc_rfc3339_json() {
        let timestamp = OffsetDateTime::from_unix_timestamp(1_704_164_645)
            .unwrap()
            .replace_nanosecond(123_456_789)
            .unwrap();
        let details = ProblemDetails {
            id: Uuid::nil(),
            problem_type: "urn:test".to_string(),
            title: "Test".to_string(),
            status: 400,
            detail: None,
            instance: "/test".to_string(),
            timestamp,
        };

        let json = serde_json::to_value(&details).unwrap();
        assert_eq!(json["timestamp"], "2024-01-02T03:04:05.123456789Z");
        let parsed: ProblemDetails = serde_json::from_value(json).unwrap();
        assert_eq!(parsed.timestamp, timestamp);
    }
}
