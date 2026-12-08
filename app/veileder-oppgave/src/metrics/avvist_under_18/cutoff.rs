use time::OffsetDateTime;

/// Data før denne datoen er upålitelig pga. en bug i AvvistUnder18-håndteringen.
pub fn cutoff_date() -> OffsetDateTime {
    ::types::time::parse_rfc3339("2026-03-10T00:00:00Z").unwrap()
}
