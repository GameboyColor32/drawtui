//! Diagnostics: what was approximated or left out, and why.

use std::fmt;

/// One thing the conversion could not draw as draw.io does.
///
/// Only undecodable input fails; everything else degrades and is reported
/// here.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Diagnostic {
    /// How much the output differs from the diagram.
    pub severity: Severity,
    /// A stable code, for filtering and tests.
    pub code: DiagnosticCode,
    /// The draw.io cell concerned, if any.
    pub cell_id: Option<String>,
    /// A sentence for people.
    pub message: String,
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}[{}]", self.severity, self.code)?;
        if let Some(id) = &self.cell_id {
            write!(f, " cell {id}")?;
        }
        write!(f, ": {}", self.message)
    }
}

/// How much the output differs from the diagram.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub enum Severity {
    /// Drawn, but not as draw.io draws it: a fallback shape, a truncated
    /// label, an ignored property.
    Warning,
    /// Missing from the output: a dropped cell, an unrouted edge. The
    /// conversion still succeeds.
    Error,
}

impl Severity {
    /// The lowercase name, as printed.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Warning => "warning",
            Self::Error => "error",
        }
    }
}

impl fmt::Display for Severity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A stable diagnostic code. The kebab-case names never change once
/// released.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub enum DiagnosticCode {
    /// A shape v1 does not draw became a rectangle (Q5).
    ShapeFallback,
    /// A label did not fit and was cut.
    LabelTruncated,
    /// A rotation other than 0 was ignored.
    RotationIgnored,
    /// No route was found for an edge within the work cap.
    EdgeUnrouted,
    /// A per-cell limit was hit and the cell skipped.
    LimitExceeded,
}

impl DiagnosticCode {
    /// The kebab-case code, such as `shape-fallback`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ShapeFallback => "shape-fallback",
            Self::LabelTruncated => "label-truncated",
            Self::RotationIgnored => "rotation-ignored",
            Self::EdgeUnrouted => "edge-unrouted",
            Self::LimitExceeded => "limit-exceeded",
        }
    }
}

impl fmt::Display for DiagnosticCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_with_and_without_cell() {
        let mut d = Diagnostic {
            severity: Severity::Warning,
            code: DiagnosticCode::ShapeFallback,
            cell_id: Some("7".into()),
            message: "rhombus drawn as a rectangle".into(),
        };
        assert_eq!(
            d.to_string(),
            "warning[shape-fallback] cell 7: rhombus drawn as a rectangle"
        );
        d.cell_id = None;
        assert_eq!(
            d.to_string(),
            "warning[shape-fallback]: rhombus drawn as a rectangle"
        );
    }
}
