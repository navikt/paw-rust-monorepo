#[derive(Debug, thiserror::Error)]
pub enum PawKeyGenClientError {
    #[error("Ikke autorisert")]
    NotAuthorized,
    #[error("Autentisering feilet")]
    AuthenticationFailed,
    #[error("Kall feilet med status {0}")]
    UnknownStatus(reqwest::StatusCode),
}
