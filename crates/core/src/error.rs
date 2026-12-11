//! The one way conversion fails: input it cannot decode.

use std::fmt;

/// Why a file could not be decoded at all.
///
/// Anything short of this degrades with a [`Diagnostic`](crate::Diagnostic)
/// instead: a page whose compressed content is corrupt, for example, is kept
/// empty and reported.
///
/// # Examples
///
/// ```
/// use drawtui_core::{DecodeError, Options, convert};
///
/// let opts = Options::default();
/// let err = convert(b"<html></html>", &opts).unwrap_err();
/// assert_eq!(err, DecodeError::UnknownFormat);
/// assert!(err.to_string().starts_with("not a draw.io file"));
/// assert!(matches!(convert(b"<mxfile>", &opts), Err(DecodeError::InvalidXml { .. })));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum DecodeError {
    /// The input is not a draw.io file this version reads: its root element
    /// is not `<mxfile>`, `<mxGraphModel>`, or an `<svg>` with a `content`
    /// attribute.
    UnknownFormat,
    /// The input is not UTF-8 text.
    NotUtf8,
    /// The input is not well-formed XML.
    InvalidXml {
        /// What is wrong and where, from the XML parser.
        message: String,
    },
    /// A size limit in [`Limits`](crate::Limits) was exceeded.
    LimitExceeded {
        /// Which limit.
        limit: LimitKind,
        /// Its value.
        max: u64,
    },
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownFormat => f.write_str(
                "not a draw.io file: expected <mxfile>, <mxGraphModel> or a draw.io <svg>",
            ),
            Self::NotUtf8 => f.write_str("not a draw.io file: the input is not UTF-8 text"),
            Self::InvalidXml { message } => write!(f, "invalid XML: {message}"),
            Self::LimitExceeded { limit, max } => {
                write!(
                    f,
                    "{} is over the limit of {max}{}",
                    limit.as_str(),
                    limit.unit()
                )
            }
        }
    }
}

impl std::error::Error for DecodeError {}

/// A size limit that fails the decode when exceeded.
///
/// # Examples
///
/// ```
/// use drawtui_core::{DecodeError, LimitKind, Limits, Options, convert};
///
/// let opts = Options::default().with_limits(Limits::default().with_max_pages(1));
/// let input = br#"<mxfile><diagram name="A"/><diagram name="B"/></mxfile>"#;
/// let err = convert(input, &opts).unwrap_err();
/// assert_eq!(err, DecodeError::LimitExceeded { limit: LimitKind::Pages, max: 1 });
/// assert_eq!(err.to_string(), "page count is over the limit of 1");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum LimitKind {
    /// [`Limits::max_input_bytes`](crate::Limits::max_input_bytes).
    InputBytes,
    /// [`Limits::max_decompressed_bytes`](crate::Limits::max_decompressed_bytes).
    DecompressedBytes,
    /// [`Limits::max_pages`](crate::Limits::max_pages).
    Pages,
    /// [`Limits::max_xml_nodes`](crate::Limits::max_xml_nodes).
    XmlNodes,
}

impl LimitKind {
    /// What the limit measures, in words.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InputBytes => "input size",
            Self::DecompressedBytes => "decompressed size",
            Self::Pages => "page count",
            Self::XmlNodes => "XML node count",
        }
    }

    const fn unit(self) -> &'static str {
        match self {
            Self::InputBytes | Self::DecompressedBytes => " bytes",
            Self::Pages | Self::XmlNodes => "",
        }
    }
}

impl fmt::Display for LimitKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display() {
        let err = DecodeError::LimitExceeded {
            limit: LimitKind::InputBytes,
            max: 4,
        };
        assert_eq!(err.to_string(), "input size is over the limit of 4 bytes");
        let err = DecodeError::LimitExceeded {
            limit: LimitKind::Pages,
            max: 2,
        };
        assert_eq!(err.to_string(), "page count is over the limit of 2");
    }
}
