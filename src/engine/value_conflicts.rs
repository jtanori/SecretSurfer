//! Offline, value-free comparison of one key's independently obtained observations.
//!
//! This is a building block, not a provider read, routing decision or write
//! authorization. Callers must obtain explicit consent, select and bind distinct
//! provider instances/scopes, and classify every incomplete or failed read as
//! unavailable. No CLI uses this module yet.

use crate::providers::unwritable_value_reason;

const MAX_OBSERVATIONS: usize = 4_096;
const MAX_VALUE_BYTES: usize = 1_048_576;

/// One provider's observation of the same key. The borrowed value is never
/// included in `Debug` output or in the comparison result.
pub enum ValueObservation<'a> {
    /// A complete, unmasked value actually returned by the selected provider.
    /// Withheld/write-only metadata must be classified as unavailable even if
    /// the associated text does not resemble a known mask.
    Readable(&'a str),
    /// Known absent from a complete, successfully read scope.
    Missing,
    /// Withheld, unsupported, incomplete, failed or otherwise unknown.
    Unavailable,
}

impl std::fmt::Debug for ValueObservation<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Readable(_) => f.write_str("Readable([REDACTED])"),
            Self::Missing => f.write_str("Missing"),
            Self::Unavailable => f.write_str("Unavailable"),
        }
    }
}

/// A conflict is definitive even if other observations are unavailable.
/// `NoConflictObserved` is not a proof that unreadable providers agree: it is
/// returned only when every observation is known and at least two are readable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictAssessment {
    Conflict,
    NoConflictObserved,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ConflictAssessmentError {
    #[error("too many observations")]
    TooManyObservations,
    #[error("observations exceed the value size limit")]
    ValuesTooLarge,
}

/// Compare observations without returning values, hashes, keys or provider
/// names. Empty and known mask placeholders are unknown, never comparable
/// values. Missing is known absence, not a value or a disagreement. Results
/// do not establish freshness, distinct targets, permission to read or write,
/// scope completeness, or equality of any unavailable values.
pub fn assess_value_conflict(
    observations: &[ValueObservation<'_>],
) -> Result<ConflictAssessment, ConflictAssessmentError> {
    if observations.len() > MAX_OBSERVATIONS {
        return Err(ConflictAssessmentError::TooManyObservations);
    }
    // Validate the complete input before returning any classification: an
    // early conflict must not bypass the same resource limits as other inputs.
    let total = observations.iter().try_fold(0usize, |sum, observation| {
        let len = match observation {
            ValueObservation::Readable(value) => value.len(),
            _ => 0,
        };
        sum.checked_add(len)
            .filter(|total| *total <= MAX_VALUE_BYTES)
    });
    if total.is_none() {
        return Err(ConflictAssessmentError::ValuesTooLarge);
    }
    let mut first = None;
    let mut readable = 0usize;
    let mut unknown = false;
    let mut conflict = false;
    for observation in observations {
        match observation {
            ValueObservation::Missing => {}
            ValueObservation::Unavailable => unknown = true,
            ValueObservation::Readable(value) if unwritable_value_reason(value).is_some() => {
                unknown = true;
            }
            ValueObservation::Readable(value) => {
                readable += 1;
                if let Some(previous) = first {
                    if previous != *value {
                        conflict = true;
                    }
                } else {
                    first = Some(*value);
                }
            }
        }
    }
    Ok(if conflict {
        ConflictAssessment::Conflict
    } else if unknown || readable < 2 {
        ConflictAssessment::Unknown
    } else {
        ConflictAssessment::NoConflictObserved
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ValueObservation::{Missing, Readable, Unavailable};

    #[test]
    fn agrees_or_detects_disagreement_without_values_in_result() {
        assert_eq!(
            assess_value_conflict(&[Readable("secret-a"), Readable("secret-a"), Missing]),
            Ok(ConflictAssessment::NoConflictObserved)
        );
        assert_eq!(
            assess_value_conflict(&[Readable("secret-a"), Readable("secret-b"), Unavailable]),
            Ok(ConflictAssessment::Conflict)
        );
        assert_eq!(
            assess_value_conflict(&[Readable("secret-b"), Readable("secret-a")]),
            Ok(ConflictAssessment::Conflict)
        );
        assert!(!format!("{:?}", Readable("secret-a")).contains("secret-a"));
        assert!(!format!(
            "{:?}",
            assess_value_conflict(&[Readable("secret-a"), Readable("secret-b")])
        )
        .contains("secret"));
    }

    #[test]
    fn missing_withheld_and_insufficient_observations_are_not_agreement() {
        for observations in [
            vec![],
            vec![Missing, Missing],
            vec![Readable("x"), Missing],
            vec![Readable("x"), Readable("x"), Unavailable],
            vec![Readable("x"), Readable("****")],
            vec![Readable("x"), Readable("")],
            vec![Readable("x"), Readable(" \t ")],
            vec![Readable("x"), Readable("  ****  ")],
        ] {
            assert_eq!(
                assess_value_conflict(&observations),
                Ok(ConflictAssessment::Unknown)
            );
        }
        assert_eq!(
            assess_value_conflict(&[Readable("x"), Readable("y"), Readable("***")]),
            Ok(ConflictAssessment::Conflict)
        );
    }

    #[test]
    fn ordering_and_unknowns_never_hide_a_known_conflict() {
        let observations = [Readable("first"), Unavailable, Missing, Readable("second")];
        for a in 0..4 {
            for b in 0..4 {
                for c in 0..4 {
                    for d in 0..4 {
                        if a == b || a == c || a == d || b == c || b == d || c == d {
                            continue;
                        }
                        let ordered: Vec<_> = [a, b, c, d]
                            .into_iter()
                            .map(|i| match &observations[i] {
                                Readable(value) => Readable(value),
                                Missing => Missing,
                                Unavailable => Unavailable,
                            })
                            .collect();
                        assert_eq!(
                            assess_value_conflict(&ordered),
                            Ok(ConflictAssessment::Conflict)
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn limits_apply_even_when_a_conflict_appears_first() {
        let too_many: Vec<_> = (0..=MAX_OBSERVATIONS).map(|_| Missing).collect();
        assert_eq!(
            assess_value_conflict(&too_many),
            Err(ConflictAssessmentError::TooManyObservations)
        );
        let oversized = "z".repeat(MAX_VALUE_BYTES);
        assert_eq!(
            assess_value_conflict(&[Readable("x"), Readable("y"), Readable(&oversized)]),
            Err(ConflictAssessmentError::ValuesTooLarge)
        );
        assert_eq!(
            assess_value_conflict(&[Readable(&oversized)]),
            Ok(ConflictAssessment::Unknown)
        );
    }
}
