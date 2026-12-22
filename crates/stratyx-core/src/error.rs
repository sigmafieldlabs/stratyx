//! Structured error types and multi-issue validation reports.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Convenience result alias returning [`enum@Error`].
pub type Result<T> = core::result::Result<T, Error>;

/// Single field-level validation failure collected inside a [`ValidationReport`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ValidationIssue {
    /// Dot-separated field or parameter path (for example `"tick_scale.tick_size"`).
    pub path: String,
    /// Human-readable description of the constraint violation.
    pub message: String,
}

/// Accumulator collecting all validation issues encountered on external input.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ValidationReport {
    /// Ordered list of field-level validation issues.
    pub issues: Vec<ValidationIssue>,
}

impl ValidationReport {
    /// Creates an empty [`ValidationReport`].
    #[must_use]
    pub fn new() -> Self {
        Self { issues: Vec::new() }
    }

    /// Appends a validation issue for `path`.
    pub fn push(&mut self, path: impl Into<String>, message: impl Into<String>) {
        self.issues.push(ValidationIssue {
            path: path.into(),
            message: message.into(),
        });
    }

    /// Returns `true` when zero validation issues have been recorded.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.issues.is_empty()
    }

    /// Converts the report into `Ok(())` when empty or `Err(Error::Validation(self))` otherwise.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if one or more issues were recorded.
    pub fn into_result(self) -> Result<()> {
        if self.issues.is_empty() {
            Ok(())
        } else {
            Err(Error::Validation(self))
        }
    }
}

impl core::fmt::Display for ValidationReport {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        for (idx, issue) in self.issues.iter().enumerate() {
            if idx > 0 {
                f.write_str("; ")?;
            }
            write!(f, "{}: {}", issue.path, issue.message)?;
        }
        Ok(())
    }
}

/// Canonical error categories across the Stratyx workspace.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Error {
    /// Input failed domain validation.
    #[error("validation failed ({0})")]
    Validation(ValidationReport),

    /// Fixed-point tick, lot, or notional arithmetic overflowed 64-bit bounds.
    #[error("fixed-point arithmetic overflow in {context}")]
    ArithmeticOverflow {
        /// Operation context where overflow occurred.
        context: &'static str,
    },

    /// Requested state transition is illegal under the deterministic lifecycle table.
    #[error("invalid state transition in {machine}: {from} -> {to}")]
    InvalidStateTransition {
        /// Name of the state machine (`"OrderState"`, `"SnapshotSyncState"`, etc.).
        machine: &'static str,
        /// Current state label.
        from: &'static str,
        /// Attempted target state label.
        to: &'static str,
    },

    /// Wire-protocol or snapshot buffer is truncated or malformed.
    #[error("protocol decode error ({protocol}): {reason}")]
    ProtocolDecode {
        /// Wire or file protocol identifier (`"FIX"`, `"ITCH50"`, `"STRX_JOURNAL"`, etc.).
        protocol: &'static str,
        /// Concise failure description.
        reason: String,
    },

    /// Referenced symbol, order, or venue identifier was not found.
    #[error("{entity} not found: {id}")]
    NotFound {
        /// Entity category (`"symbol"`, `"order"`, `"venue"`).
        entity: &'static str,
        /// String representation of the missing key.
        id: String,
    },
}

impl Error {
    /// Constructs a single-issue [`Error::Validation`] value.
    #[must_use]
    pub fn invalid(path: impl Into<String>, message: impl Into<String>) -> Self {
        let mut report = ValidationReport::new();
        report.push(path, message);
        Self::Validation(report)
    }
}
