use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct NorskIdent(String);

impl fmt::Debug for NorskIdent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("NorskIdent(***********)")
    }
}

impl NorskIdent {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<String> for NorskIdent {
    fn from(value: String) -> Self {
        Self(value)
    }
}
