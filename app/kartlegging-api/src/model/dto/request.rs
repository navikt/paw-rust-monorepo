use crate::model::dto::kontortilknytning::KontorType;
use crate::model::dto::response::PagingResponse;
use crate::model::parse::{EnumTypeParseError, enum_type_not_found};
use crate::model::sort::SortOrder;
use paw_error_handling::problem_details::ProblemDetails;
use serde::{Deserialize, Serialize};
use strum::{AsRefStr, EnumString};
use time::Date;
use types::identitetsnummer::Identitetsnummer;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default, EnumString, AsRefStr)]
#[strum(
    serialize_all = "SCREAMING_SNAKE_CASE",
    parse_err_fn = enum_type_not_found,
    parse_err_ty = EnumTypeParseError
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum QueryType {
    Identitetsnummer,
    TilknyttetKontor,
    #[serde(other)]
    #[default]
    UkjentVerdi,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum QueryRequest {
    #[serde(rename = "IDENTITETSNUMMER")]
    Identitetsnummer(IdentitetsnummerQueryRequest),
    #[serde(rename = "TILKNYTTET_KONTOR")]
    TilknyttetKontor(TilknyttetKontorQueryRequest),
}

#[serde_with::skip_serializing_none]
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IdentitetsnummerQueryRequest {
    pub identitetsnummer: String,
    pub paging: Option<PagingRequest>,
}

impl IdentitetsnummerQueryRequest {
    #[allow(clippy::result_large_err)]
    pub fn validate(&self, path: &str) -> Result<(), ProblemDetails> {
        if let Some(paging) = &self.paging {
            paging.validate(path)?;
        }

        match Identitetsnummer::new(self.identitetsnummer.clone()) {
            Some(_) => Ok(()),
            None => Err(ProblemDetails::validation_error(
                path,
                "Felt 'identitetsnummer' har ugyldig format",
            )),
        }
    }
}

#[serde_with::skip_serializing_none]
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TilknyttetKontorQueryRequest {
    pub kontor_id: String,
    pub kontor_type: Option<KontorType>,
    #[serde(default, with = "::types::time::optional_date")]
    pub ledig_siden: Option<Date>,
    pub paging: Option<PagingRequest>,
}

impl TilknyttetKontorQueryRequest {
    #[allow(clippy::result_large_err)]
    pub fn validate(&self, path: &str) -> Result<(), ProblemDetails> {
        if let Some(paging) = &self.paging {
            paging.validate(path)?
        }

        if self.kontor_id.is_empty() {
            Err(ProblemDetails::validation_error(
                path,
                "Felt 'kontorId' har ugyldig format",
            ))
        } else {
            Ok(())
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PagingRequest {
    pub page: i32,
    pub page_size: i32,
    pub sort_order: SortOrder,
}

impl Default for PagingRequest {
    fn default() -> Self {
        Self {
            page: 1,
            page_size: 1000,
            sort_order: SortOrder::Ascending,
        }
    }
}

impl PagingRequest {
    pub fn as_response(&self, hit_size: i32, total_count: i64) -> PagingResponse {
        PagingResponse {
            page: self.page,
            page_size: self.page_size,
            hit_size,
            total_count,
            sort_order: self.sort_order.clone(),
        }
    }

    pub fn offset(&self) -> i32 {
        (self.page - 1) * self.page_size
    }

    pub fn limit(&self) -> i32 {
        self.page_size
    }

    #[allow(clippy::result_large_err)]
    pub fn validate(&self, path: &str) -> Result<(), ProblemDetails> {
        if self.page < 1 {
            let error = ProblemDetails::validation_error(
                path,
                format!("Felt 'page' har feil størrelse: {}", self.page).as_str(),
            );
            Err(error)
        } else if self.page_size < 1 {
            let error = ProblemDetails::validation_error(
                path,
                format!("Felt 'page_size' har feil størrelse: {}", self.page_size).as_str(),
            );
            Err(error)
        } else {
            Ok(())
        }
    }
}

#[serde_with::skip_serializing_none]
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatisticsQueryRequest {
    pub kontor_id: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_deserialize_identitetsnummer_query_request() {
        let query = IdentitetsnummerQueryRequest {
            identitetsnummer: "01017012345".to_string(),
            paging: Some(PagingRequest {
                page: 1,
                page_size: 10,
                sort_order: SortOrder::Descending,
            }),
        };

        let query_json: String =
            serde_json::to_string(&query).expect("Failed to deserialize request");
        print!("JSON: {}", query_json);

        let json = r#"
        {
            "type": "IDENTITETSNUMMER",
            "identitetsnummer": "01017012345",
            "paging": {
                "page": 1,
                "pageSize": 10,
                "sortOrder": "DESC"
            }
        }
        "#;

        let request: QueryRequest =
            serde_json::from_str(json).expect("Failed to deserialize request");

        match request {
            QueryRequest::Identitetsnummer(query) => {
                assert_eq!(query.identitetsnummer, "01017012345");
                assert!(query.paging.is_some());
                let paging = query.paging.unwrap();
                assert_eq!(paging.page, 1);
                assert_eq!(paging.page_size, 10);
                assert_eq!(paging.sort_order, SortOrder::Descending);
            }
            _ => panic!("Wrong query"),
        }
    }

    #[test]
    fn test_deserialize_identitetsnummer_query_tilknyttet_kontor() {
        let json = r#"
        {
            "type": "TILKNYTTET_KONTOR",
            "kontorId": "12345",
            "kontorType": "ARBEIDSOPPFOLGING",
            "ledigSiden": "2026-01-01",
            "paging": {
                "page": 3,
                "pageSize": 77,
                "sortOrder": "ASC"
            }
        }
        "#;

        let request: QueryRequest =
            serde_json::from_str(json).expect("Failed to deserialize request");

        match request {
            QueryRequest::TilknyttetKontor(query) => {
                assert_eq!(query.kontor_id, "12345");
                assert!(query.kontor_type.is_some());
                let kontor_type = query.kontor_type.unwrap();
                assert_eq!(kontor_type, KontorType::Arbeidsoppfolging);
                assert!(query.ledig_siden.is_some());
                let ledig_siden = query.ledig_siden.unwrap();
                assert_eq!(ledig_siden.to_string(), "2026-01-01");
                assert!(query.paging.is_some());
                let paging = query.paging.unwrap();
                assert_eq!(paging.page, 3);
                assert_eq!(paging.page_size, 77);
                assert_eq!(paging.sort_order, SortOrder::Ascending);
            }
            _ => panic!("Wrong query"),
        }
    }

    #[test]
    fn test_deserialize_tilknyttet_kontor_uten_ledig_siden() {
        let json = r#"{"kontorId":"12345"}"#;

        let query: TilknyttetKontorQueryRequest =
            serde_json::from_str(json).expect("Mangler ledigSiden skal godtas");

        assert_eq!(query.kontor_id, "12345");
        assert!(query.ledig_siden.is_none());
    }
}
