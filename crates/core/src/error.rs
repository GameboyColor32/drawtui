//! The one way conversion fails: input it cannot decode.

use std::fmt;

/// Why a file could not be decoded at all.
///
/// Anything short of this degrades with a [`Diagnostic`](crate::Diagnostic)
/// instead.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum DecodeError {
    /// The input is not a draw.io file this version reads.
    UnknownFormat,
    /// The input is larger than [`Limits::max_input_bytes`](crate::Limits::max_input_bytes).
    InputTooLarge {
        /// Size of the input, in bytes.
        len: u64,
        /// The limit, in bytes.
        max: u64,
    },
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownFormat => f.write_str("not a draw.io file"),
            Self::InputTooLarge { len, max } => {
                write!(f, "input is {len} bytes, over the limit of {max}")
            }
        }
    }
}

impl std::error::Error for DecodeError {}
