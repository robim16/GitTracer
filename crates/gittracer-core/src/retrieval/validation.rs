use crate::error::CoreError;
use crate::model::{DEFAULT_RETRIEVAL_LIMIT, MAX_QUERY_LEN_BYTES, MAX_RETRIEVAL_LIMIT};
use crate::time_utc::parse_date_bound_utc;

/// Validated UTC timestamp boundary parsed from ISO-8601 input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedDateBound {
    pub unix_seconds: i64,
    pub iso_utc: String,
}

/// Trims and validates a natural-language retrieval query.
pub fn validate_query(raw: &str) -> Result<String, CoreError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidQuery {
            reason: "La consulta no puede estar vacía.".to_owned(),
        });
    }
    if trimmed.len() > MAX_QUERY_LEN_BYTES {
        return Err(CoreError::InvalidQuery {
            reason: format!(
                "La consulta excede la longitud máxima permitida ({MAX_QUERY_LEN_BYTES} bytes)."
            ),
        });
    }
    Ok(trimmed.to_owned())
}

/// Validates the requested result limit against `1..=MAX_RETRIEVAL_LIMIT`.
pub fn validate_limit(limit: Option<usize>) -> Result<usize, CoreError> {
    match limit {
        None => Ok(DEFAULT_RETRIEVAL_LIMIT),
        Some(value) if (1..=MAX_RETRIEVAL_LIMIT).contains(&value) => Ok(value),
        Some(value) => Err(CoreError::InvalidQuery {
            reason: format!("El límite ({value}) debe estar entre 1 y {MAX_RETRIEVAL_LIMIT}."),
        }),
    }
}

/// Parses optional `from` / `to` ISO-8601 UTC bounds and verifies `from <= to`.
pub fn validate_date_range(
    from: Option<&str>,
    to: Option<&str>,
) -> Result<(Option<ValidatedDateBound>, Option<ValidatedDateBound>), CoreError> {
    let parsed_from = match from {
        Some(raw) => {
            let (unix_seconds, iso_utc) =
                parse_date_bound_utc(raw, false).map_err(|err| match err {
                    CoreError::InvalidDateRange { reason, .. } => CoreError::InvalidDateRange {
                        from: Some(raw.to_owned()),
                        to: to.map(str::to_owned),
                        reason,
                    },
                    other => other,
                })?;
            Some(ValidatedDateBound {
                unix_seconds,
                iso_utc,
            })
        }
        None => None,
    };

    let parsed_to = match to {
        Some(raw) => {
            let (unix_seconds, iso_utc) =
                parse_date_bound_utc(raw, true).map_err(|err| match err {
                    CoreError::InvalidDateRange { reason, .. } => CoreError::InvalidDateRange {
                        from: from.map(str::to_owned),
                        to: Some(raw.to_owned()),
                        reason,
                    },
                    other => other,
                })?;
            Some(ValidatedDateBound {
                unix_seconds,
                iso_utc,
            })
        }
        None => None,
    };

    if let (Some(ref start), Some(ref end)) = (&parsed_from, &parsed_to) {
        if start.unix_seconds > end.unix_seconds {
            return Err(CoreError::InvalidDateRange {
                from: from.map(str::to_owned),
                to: to.map(str::to_owned),
                reason: "La fecha inicial ('from') no puede ser posterior a la fecha final ('to')."
                    .to_owned(),
            });
        }
    }

    Ok((parsed_from, parsed_to))
}

/// Normalizes an optional author filter for case-insensitive matching.
#[must_use]
pub fn normalize_author_filter(author: Option<&str>) -> Option<String> {
    author
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_query_trims_and_rejects_empty_or_oversized() {
        assert_eq!(
            validate_query("  auth rename  ").expect("ok"),
            "auth rename"
        );
        assert!(matches!(
            validate_query("   "),
            Err(CoreError::InvalidQuery { .. })
        ));
        let oversized = "a".repeat(MAX_QUERY_LEN_BYTES + 1);
        assert!(matches!(
            validate_query(&oversized),
            Err(CoreError::InvalidQuery { .. })
        ));
    }

    #[test]
    fn validate_limit_enforces_bounds_and_default() {
        assert_eq!(
            validate_limit(None).expect("default"),
            DEFAULT_RETRIEVAL_LIMIT
        );
        assert_eq!(validate_limit(Some(1)).expect("min"), 1);
        assert_eq!(validate_limit(Some(50)).expect("max"), 50);
        assert!(matches!(
            validate_limit(Some(0)),
            Err(CoreError::InvalidQuery { .. })
        ));
        assert!(matches!(
            validate_limit(Some(51)),
            Err(CoreError::InvalidQuery { .. })
        ));
    }

    #[test]
    fn validate_date_range_accepts_valid_and_rejects_inverted_or_bad() {
        let (f, t) =
            validate_date_range(Some("2026-01-01"), Some("2026-01-31")).expect("valid range");
        assert_eq!(f.expect("from").iso_utc, "2026-01-01T00:00:00Z");
        assert_eq!(t.expect("to").iso_utc, "2026-01-31T23:59:59Z");

        let (only_from, only_to) =
            validate_date_range(Some("2026-01-01T10:00:00Z"), None).expect("half open");
        assert!(only_from.is_some());
        assert!(only_to.is_none());

        assert!(matches!(
            validate_date_range(Some("2026-12-31"), Some("2026-01-01")),
            Err(CoreError::InvalidDateRange { .. })
        ));
        assert!(matches!(
            validate_date_range(Some("bad-date"), None),
            Err(CoreError::InvalidDateRange { .. })
        ));
    }
}
