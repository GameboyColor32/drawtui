//! Diagnostics: what was approximated or left out, and why.

use std::fmt;

/// One thing the conversion could not draw as draw.io does.
///
/// Only undecodable input fails; everything else degrades and is reported
/// here.
///
/// # Examples
///
/// ```
/// use drawtui_core::{DiagnosticCode, Options, Severity, convert};
///
/// let input = br#"<mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/>
///   <mxCell id="d" value="Ok?" style="shape=rhombus;" vertex="1" parent="1">
///     <mxGeometry width="80" height="80" as="geometry"/>
///   </mxCell>
/// </root></mxGraphModel>"#;
/// let pages = convert(input, &Options::default())?;
/// let diagnostic = &pages[0].scene.diagnostics[0];
/// assert_eq!(diagnostic.severity, Severity::Warning);
/// assert_eq!(diagnostic.code, DiagnosticCode::ShapeFallback);
/// assert_eq!(diagnostic.cell_id.as_deref(), Some("d"));
/// assert!(diagnostic.to_string().starts_with("warning[shape-fallback] cell d: "));
/// # Ok::<(), drawtui_core::DecodeError>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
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

impl Diagnostic {
    pub(crate) fn new(
        severity: Severity,
        code: DiagnosticCode,
        cell_id: Option<&str>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            severity,
            code,
            cell_id: cell_id.map(str::to_owned),
            message: message.into(),
        }
    }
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
///
/// # Examples
///
/// Errors sort after warnings, so `max` gives the worst:
///
/// ```
/// use drawtui_core::Severity;
///
/// let worst = [Severity::Warning, Severity::Error, Severity::Warning].into_iter().max();
/// assert_eq!(worst, Some(Severity::Error));
/// assert_eq!(Severity::Warning.to_string(), "warning");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "kebab-case")
)]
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
///
/// # Examples
///
/// ```
/// use drawtui_core::DiagnosticCode;
///
/// assert_eq!(DiagnosticCode::ShapeFallback.as_str(), "shape-fallback");
/// assert_eq!(DiagnosticCode::EdgeUnrouted.to_string(), "edge-unrouted");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "kebab-case")
)]
#[non_exhaustive]
pub enum DiagnosticCode {
    /// A shape v1 does not draw became a rectangle (Q5).
    ShapeFallback,
    /// A label did not fit and was cut.
    LabelTruncated,
    /// A rotation other than 0 was ignored.
    RotationIgnored,
    /// No route around the shapes was found for an edge within the
    /// router's work cap, so it was drawn straight through them; or the
    /// edge it joins has no route, so it was skipped.
    EdgeUnrouted,
    /// A per-cell limit was hit and the cell skipped.
    LimitExceeded,
    /// A page's content could not be decoded; the page is kept, empty.
    PageUndecodable,
    /// A cell has no id and was skipped.
    MissingId,
    /// A cell reuses an earlier cell's id and was skipped.
    DuplicateId,
    /// A cell's parent does not exist, or was skipped, so the cell was too.
    MissingParent,
    /// A cell's chain of parents loops back on itself; the cell was skipped.
    ParentCycle,
    /// A number could not be read; its default was used instead.
    InvalidNumber,
    /// A colour could not be read; the default colour was used instead.
    InvalidColor,
    /// A style property v1 does not draw, such as a gradient or a shadow,
    /// was ignored. Reported once per page and property.
    PropertyIgnored,
    /// An edge's source or target is not on the page: drawn loose when it
    /// has a point to end at, else skipped.
    MissingTerminal,
    /// A cell sits where v1 cannot place it, such as inside an edge label;
    /// skipped.
    UnsupportedParent,
    /// The page needs more columns than
    /// [`LayoutOptions::max_width`](crate::LayoutOptions::max_width) allows,
    /// even with its labels cut; it is drawn wider.
    WidthExceeded,
    /// An edge label found no free cells near its place on the route and
    /// was left out.
    LabelDropped,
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
            Self::PageUndecodable => "page-undecodable",
            Self::MissingId => "missing-id",
            Self::DuplicateId => "duplicate-id",
            Self::MissingParent => "missing-parent",
            Self::ParentCycle => "parent-cycle",
            Self::InvalidNumber => "invalid-number",
            Self::InvalidColor => "invalid-color",
            Self::PropertyIgnored => "property-ignored",
            Self::MissingTerminal => "missing-terminal",
            Self::UnsupportedParent => "unsupported-parent",
            Self::WidthExceeded => "width-exceeded",
            Self::LabelDropped => "label-dropped",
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
