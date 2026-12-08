//! decode: bytes to the pages of a file, each as `<mxGraphModel>` XML text.
//!
//! Three containers are read (Q3): an `<mxfile>` of `<diagram>` pages, a bare
//! `<mxGraphModel>`, and a `.drawio.svg` whose `content` attribute holds the
//! mxfile. A `<diagram>` either contains its `<mxGraphModel>` or text that is
//! base64 of raw deflate of the URL-encoded XML.
//!
//! Only the container can fail the decode. A page whose compressed text is
//! corrupt is kept as [`PageContent::Undecodable`] and reported by parse.

use std::borrow::Cow;

use base64::Engine as _;
use base64::alphabet;
use base64::engine::general_purpose::{GeneralPurpose, PAD_INDIFFERENT};
use miniz_oxide::inflate::{TINFLStatus, decompress_to_vec_with_limit};
use roxmltree::{Document, Node, ParsingOptions};

use crate::{DecodeError, LimitKind, Limits};

/// draw.io pads its base64, but files edited by other tools may not.
const BASE64: GeneralPurpose = GeneralPurpose::new(&alphabet::STANDARD, PAD_INDIFFERENT);

/// The name draw.io gives a page that has none.
fn default_page_name(index: usize) -> String {
    format!("Page-{}", index + 1)
}

/// The pages of a file, in order, before parsing.
#[derive(Debug)]
pub(crate) struct MxFile<'a> {
    pub(crate) pages: Vec<RawPage<'a>>,
}

/// One page, decoded but not parsed.
#[derive(Debug)]
pub(crate) struct RawPage<'a> {
    pub(crate) id: Option<String>,
    pub(crate) name: String,
    pub(crate) content: PageContent<'a>,
}

#[derive(Debug, PartialEq)]
pub(crate) enum PageContent<'a> {
    /// A `<diagram>` with no content.
    Empty,
    /// The page's `<mxGraphModel>` element, as XML text.
    Xml(Cow<'a, str>),
    /// Compressed content that did not decode, and why.
    Undecodable(String),
}

impl RawPage<'_> {
    fn into_owned(self) -> RawPage<'static> {
        let content = match self.content {
            PageContent::Empty => PageContent::Empty,
            PageContent::Xml(xml) => PageContent::Xml(Cow::Owned(xml.into_owned())),
            PageContent::Undecodable(reason) => PageContent::Undecodable(reason),
        };
        RawPage {
            id: self.id,
            name: self.name,
            content,
        }
    }
}

/// Splits a file into pages, decompressing each, within the size limits.
pub(crate) fn decode<'a>(input: &'a [u8], limits: &Limits) -> Result<MxFile<'a>, DecodeError> {
    let len = u64::try_from(input.len()).unwrap_or(u64::MAX);
    if len > limits.max_input_bytes {
        return Err(DecodeError::LimitExceeded {
            limit: LimitKind::InputBytes,
            max: limits.max_input_bytes,
        });
    }
    let text = std::str::from_utf8(input).map_err(|_| DecodeError::NotUtf8)?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut budget = limits.max_decompressed_bytes;
    let pages = decode_container(text, limits, &mut budget, true)?;
    Ok(MxFile { pages })
}

/// Parses XML with the node count capped, and a DTD accepted only when the
/// text declares no entity, so entities are never expanded.
///
/// draw.io's SVG exports carry `<!DOCTYPE svg PUBLIC ...>`, naming the
/// external SVG DTD, which roxmltree never loads. Entities can only be
/// declared with `<!ENTITY`, so text without it has nothing to expand. The
/// check is on the whole text, comments included, so no quoting or comment
/// trick can hide a declaration from it.
pub(crate) fn parse_xml<'a>(
    text: &'a str,
    limits: &Limits,
) -> Result<Document<'a>, roxmltree::Error> {
    let opts = ParsingOptions {
        allow_dtd: !text.contains("<!ENTITY"),
        nodes_limit: limits.max_xml_nodes,
        ..ParsingOptions::default()
    };
    Document::parse_with_options(text, opts)
}

fn decode_container<'a>(
    text: &'a str,
    limits: &Limits,
    budget: &mut u64,
    allow_svg: bool,
) -> Result<Vec<RawPage<'a>>, DecodeError> {
    if !text.trim_start().starts_with('<') {
        return Err(DecodeError::UnknownFormat);
    }
    let xml = parse_xml(text, limits).map_err(|err| match err {
        roxmltree::Error::NodesLimitReached => DecodeError::LimitExceeded {
            limit: LimitKind::XmlNodes,
            max: u64::from(limits.max_xml_nodes),
        },
        err => DecodeError::InvalidXml {
            message: err.to_string(),
        },
    })?;
    let root = xml.root_element();
    match root.tag_name().name() {
        "mxfile" => mxfile_pages(text, root, limits, budget),
        "mxGraphModel" => Ok(vec![RawPage {
            id: None,
            name: default_page_name(0),
            content: PageContent::Xml(Cow::Borrowed(&text[root.range()])),
        }]),
        // The SVG's own drawing is ignored: the mxfile in `content` is the
        // diagram. It may not be an SVG again, so this recurses once at most.
        "svg" if allow_svg => {
            let content = root
                .attribute("content")
                .ok_or(DecodeError::UnknownFormat)?
                .to_owned();
            let pages = decode_container(&content, limits, budget, false)?;
            Ok(pages.into_iter().map(RawPage::into_owned).collect())
        }
        _ => Err(DecodeError::UnknownFormat),
    }
}

fn mxfile_pages<'a>(
    text: &'a str,
    root: Node<'_, 'a>,
    limits: &Limits,
    budget: &mut u64,
) -> Result<Vec<RawPage<'a>>, DecodeError> {
    let mut pages = Vec::new();
    for (index, diagram) in root
        .children()
        .filter(|n| n.has_tag_name("diagram"))
        .enumerate()
    {
        if u32::try_from(index).unwrap_or(u32::MAX) >= limits.max_pages {
            return Err(DecodeError::LimitExceeded {
                limit: LimitKind::Pages,
                max: u64::from(limits.max_pages),
            });
        }
        let content = match diagram.children().find(|n| n.has_tag_name("mxGraphModel")) {
            Some(model) => PageContent::Xml(Cow::Borrowed(&text[model.range()])),
            None => {
                let data: String = diagram
                    .children()
                    .filter(Node::is_text)
                    .filter_map(|n| n.text())
                    .collect();
                let data = data.trim();
                if data.is_empty() {
                    PageContent::Empty
                } else {
                    inflate_page(data, limits, budget)?
                }
            }
        };
        pages.push(RawPage {
            id: diagram.attribute("id").map(str::to_owned),
            name: diagram
                .attribute("name")
                .map_or_else(|| default_page_name(index), str::to_owned),
            content,
        });
    }
    Ok(pages)
}

/// Reverses draw.io's compression: base64, then raw inflate, then
/// URL-decoding. The inflated size counts against `budget`, shared by every
/// page of the file.
fn inflate_page(
    data: &str,
    limits: &Limits,
    budget: &mut u64,
) -> Result<PageContent<'static>, DecodeError> {
    let undecodable = |reason: &str| Ok(PageContent::Undecodable(reason.to_owned()));
    let compact: Vec<u8> = data.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let Ok(deflated) = BASE64.decode(&compact) else {
        return undecodable("compressed page is not valid base64");
    };
    let max = usize::try_from(*budget).unwrap_or(usize::MAX);
    let inflated = match decompress_to_vec_with_limit(&deflated, max) {
        Ok(bytes) => bytes,
        Err(err) if err.status == TINFLStatus::HasMoreOutput => {
            return Err(DecodeError::LimitExceeded {
                limit: LimitKind::DecompressedBytes,
                max: limits.max_decompressed_bytes,
            });
        }
        Err(_) => return undecodable("compressed page is not valid deflate data"),
    };
    *budget = budget.saturating_sub(u64::try_from(inflated.len()).unwrap_or(u64::MAX));
    let Ok(text) = String::from_utf8(inflated) else {
        return undecodable("compressed page is not UTF-8 once inflated");
    };
    // draw.io URL-encodes before compressing. Text that already starts with
    // `<` was not encoded, and decoding it would corrupt a literal `%20`.
    if text.trim_start().starts_with('<') {
        return Ok(PageContent::Xml(Cow::Owned(text)));
    }
    match percent_encoding::percent_decode_str(&text).decode_utf8() {
        Ok(xml) => Ok(PageContent::Xml(Cow::Owned(xml.into_owned()))),
        Err(_) => undecodable("compressed page is not UTF-8 once URL-decoded"),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Compresses page XML the way draw.io does: `encodeURIComponent`, raw
    /// deflate, base64.
    pub(crate) fn compress(xml: &str) -> String {
        use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
        const URI_COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
            .remove(b'-')
            .remove(b'_')
            .remove(b'.')
            .remove(b'!')
            .remove(b'~')
            .remove(b'*')
            .remove(b'\'')
            .remove(b'(')
            .remove(b')');
        let encoded = utf8_percent_encode(xml, URI_COMPONENT).to_string();
        let deflated = miniz_oxide::deflate::compress_to_vec(encoded.as_bytes(), 9);
        BASE64.encode(deflated)
    }

    const MODEL: &str = r#"<mxGraphModel><root><mxCell id="0"/></root></mxGraphModel>"#;

    fn pages(input: &str) -> Vec<RawPage<'_>> {
        decode(input.as_bytes(), &Limits::default())
            .expect("decodes")
            .pages
    }

    fn xml<'a>(page: &'a RawPage<'_>) -> &'a str {
        match &page.content {
            PageContent::Xml(xml) => xml,
            other => panic!("expected XML, got {other:?}"),
        }
    }

    #[test]
    fn inline_page_keeps_its_name_and_id() {
        let input = format!(r#"<mxfile><diagram id="d1" name="Main">{MODEL}</diagram></mxfile>"#);
        let pages = pages(&input);
        assert_eq!(pages.len(), 1);
        assert_eq!(pages[0].name, "Main");
        assert_eq!(pages[0].id.as_deref(), Some("d1"));
        assert_eq!(xml(&pages[0]), MODEL);
    }

    #[test]
    fn unnamed_pages_are_numbered() {
        let pages = pages("<mxfile><diagram/><diagram/></mxfile>");
        let names: Vec<_> = pages.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Page-1", "Page-2"]);
        assert!(pages.iter().all(|p| p.content == PageContent::Empty));
    }

    #[test]
    fn bare_model_is_one_page() {
        let pages = pages(MODEL);
        assert_eq!(pages.len(), 1);
        assert_eq!(pages[0].name, "Page-1");
        assert_eq!(xml(&pages[0]), MODEL);
    }

    #[test]
    fn compressed_page_round_trips_with_non_ascii() {
        let model =
            r#"<mxGraphModel><root><mxCell id="0" value="café 50%"/></root></mxGraphModel>"#;
        let input = format!(
            "<mxfile><diagram name=\"P\">\n  {}\n</diagram></mxfile>",
            compress(model)
        );
        assert_eq!(xml(&pages(&input)[0]), model);
    }

    #[test]
    fn compressed_page_without_url_encoding_is_kept_as_is() {
        let model = r#"<mxGraphModel><root><mxCell id="0" value="50%20"/></root></mxGraphModel>"#;
        let data = BASE64.encode(miniz_oxide::deflate::compress_to_vec(model.as_bytes(), 9));
        let input = format!("<mxfile><diagram>{data}</diagram></mxfile>");
        assert_eq!(xml(&pages(&input)[0]), model);
    }

    #[test]
    fn svg_content_holds_the_mxfile() {
        let mxfile = format!(r#"<mxfile><diagram name="S">{MODEL}</diagram></mxfile>"#);
        let escaped = mxfile
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;");
        let input = format!(
            r#"<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg" content="{escaped}"><rect/></svg>"#
        );
        let pages = pages(&input);
        assert_eq!(pages[0].name, "S");
        assert_eq!(xml(&pages[0]), MODEL);
    }

    #[test]
    fn svg_inside_svg_is_refused() {
        let inner = r#"<svg content="x"/>"#.replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
        let input = format!(r#"<svg content="{inner}"/>"#);
        let err = decode(input.as_bytes(), &Limits::default()).unwrap_err();
        assert_eq!(err, DecodeError::UnknownFormat);
    }

    #[test]
    fn corrupt_pages_are_kept_undecodable() {
        let not_deflate = BASE64.encode(b"definitely not deflate");
        let input =
            format!("<mxfile><diagram>%%%</diagram><diagram>{not_deflate}</diagram></mxfile>");
        let reasons: Vec<_> = pages(&input)
            .into_iter()
            .map(|p| match p.content {
                PageContent::Undecodable(reason) => reason,
                other => panic!("expected undecodable, got {other:?}"),
            })
            .collect();
        assert_eq!(
            reasons,
            [
                "compressed page is not valid base64",
                "compressed page is not valid deflate data"
            ]
        );
    }

    #[test]
    fn container_errors() {
        let decode = |input: &[u8]| decode(input, &Limits::default()).map(|_| ());
        assert_eq!(decode(b""), Err(DecodeError::UnknownFormat));
        assert_eq!(decode(b"hello"), Err(DecodeError::UnknownFormat));
        assert_eq!(decode(b"<html/>"), Err(DecodeError::UnknownFormat));
        assert_eq!(decode(b"<svg/>"), Err(DecodeError::UnknownFormat));
        assert_eq!(decode(b"\x89PNG\r\n"), Err(DecodeError::NotUtf8));
        assert!(matches!(
            decode(b"<mxfile><diagram></mxfile>"),
            Err(DecodeError::InvalidXml { .. })
        ));
        assert!(matches!(
            decode(br#"<!DOCTYPE x [<!ENTITY a "b">]><mxfile/>"#),
            Err(DecodeError::InvalidXml { .. })
        ));
        assert_eq!(decode("\u{feff}<mxfile/>".as_bytes()), Ok(()));
    }

    #[test]
    fn doctype_is_accepted_only_without_entity_declarations() {
        let decode = |input: &str| decode(input.as_bytes(), &Limits::default()).map(|_| ());
        // As in draw.io's SVG exports.
        assert_eq!(
            decode(r#"<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "x.dtd"><mxfile/>"#),
            Ok(())
        );
        let refused = |input: &str| matches!(decode(input), Err(DecodeError::InvalidXml { .. }));
        assert!(refused(
            r#"<!DOCTYPE m [<!ENTITY a "b">]><mxfile>&a;</mxfile>"#
        ));
        // Quotes and comments cannot hide a declaration from the check.
        assert!(refused(
            r#"<!-- <!DOCTYPE x " --><!DOCTYPE m [<!ENTITY a "b">]><!-- " --><mxfile/>"#
        ));
    }

    #[test]
    fn size_limits_fail_the_decode() {
        let input = format!(
            "<mxfile><diagram>{}</diagram><diagram>{}</diagram></mxfile>",
            compress(MODEL),
            compress(MODEL)
        );
        let check = |limits: Limits| decode(input.as_bytes(), &limits).map(|_| ());
        let one_page_of_budget = u64::try_from(MODEL.len() * 2).unwrap();
        assert!(
            check(Limits::default().with_max_decompressed_bytes(one_page_of_budget * 2)).is_ok()
        );
        assert_eq!(
            check(Limits::default().with_max_decompressed_bytes(one_page_of_budget)),
            Err(DecodeError::LimitExceeded {
                limit: LimitKind::DecompressedBytes,
                max: one_page_of_budget
            })
        );
        assert_eq!(
            check(Limits::default().with_max_pages(1)),
            Err(DecodeError::LimitExceeded {
                limit: LimitKind::Pages,
                max: 1
            })
        );
        assert_eq!(
            check(Limits::default().with_max_xml_nodes(3)),
            Err(DecodeError::LimitExceeded {
                limit: LimitKind::XmlNodes,
                max: 3
            })
        );
    }
}
