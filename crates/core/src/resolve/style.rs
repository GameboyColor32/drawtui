//! Cell styles: draw.io's bundled stylesheet, and each cell's style string
//! merged over it as draw.io's `mxStylesheet.getCellStyle` does.
//!
//! `default-styles.xml` is a verbatim copy of draw.io's
//! `src/main/webapp/styles/default.xml` (jgraph/drawio, commit `da24488`,
//! 2024-11-19), the stylesheet draw.io loads for every diagram. It is
//! Copyright JGraph Ltd and licensed under the Apache License 2.0, whose text
//! is in `LICENSE-APACHE` at the root of the repository.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use roxmltree::Node;

use crate::parse::{Style, StyleEntry};

const DEFAULT_STYLES: &str = include_str!("default-styles.xml");

/// Keys and values. A `BTreeMap`, so anything that walks it is ordered.
type Entries = BTreeMap<String, String>;

/// The default vertex and edge styles, and the named styles a style string
/// can refer to, such as `text`, `ellipse` and `swimlane`.
#[derive(Debug, Default)]
pub(crate) struct Stylesheet {
    vertex: Entries,
    edge: Entries,
    named: BTreeMap<String, Entries>,
}

impl Stylesheet {
    /// draw.io's default stylesheet, read once.
    pub(crate) fn bundled() -> &'static Self {
        static BUNDLED: OnceLock<Stylesheet> = OnceLock::new();
        BUNDLED.get_or_init(|| Self::parse(DEFAULT_STYLES))
    }

    /// Reads an `<mxStylesheet>`. Never fails: what cannot be read is left
    /// out, and a test keeps the bundled copy whole.
    ///
    /// A style with `extend` starts as a copy of the style it names, which
    /// must come earlier in the file.
    fn parse(xml: &str) -> Self {
        let mut named: BTreeMap<String, Entries> = BTreeMap::new();
        if let Ok(doc) = roxmltree::Document::parse(xml) {
            for style in doc
                .root_element()
                .children()
                .filter(|n| n.has_tag_name("add"))
            {
                let Some(name) = style.attribute("as") else {
                    continue;
                };
                let mut entries = style
                    .attribute("extend")
                    .and_then(|base| named.get(base))
                    .cloned()
                    .unwrap_or_default();
                for entry in style.children().filter(Node::is_element) {
                    let Some(key) = entry.attribute("as") else {
                        continue;
                    };
                    match (entry.tag_name().name(), entry.attribute("value")) {
                        ("add", Some(value)) => {
                            entries.insert(key.to_owned(), value.to_owned());
                        }
                        ("remove", _) => {
                            entries.remove(key);
                        }
                        _ => {}
                    }
                }
                named.insert(name.to_owned(), entries);
            }
        }
        Self {
            vertex: named.get("defaultVertex").cloned().unwrap_or_default(),
            edge: named.get("defaultEdge").cloned().unwrap_or_default(),
            named,
        }
    }
}

/// One cell's style, merged: the default vertex or edge style unless the
/// string starts with `;`, then each token of the string in order. A named
/// style copies its entries in; `key=none` removes the key; any other
/// `key=value` sets it. Unknown named styles are ignored, as in draw.io.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct CellStyle {
    entries: Entries,
}

impl CellStyle {
    pub(crate) const EMPTY: Self = Self {
        entries: BTreeMap::new(),
    };

    pub(crate) fn merge(sheet: &Stylesheet, style: &Style, edge: bool) -> Self {
        let mut entries = if !style.defaults {
            Entries::new()
        } else if edge {
            sheet.edge.clone()
        } else {
            sheet.vertex.clone()
        };
        for entry in &style.entries {
            match entry {
                StyleEntry::Named(name) => {
                    if let Some(named) = sheet.named.get(name) {
                        for (key, value) in named {
                            entries.insert(key.clone(), value.clone());
                        }
                    }
                }
                StyleEntry::Pair(key, value) if value == "none" => {
                    entries.remove(key);
                }
                StyleEntry::Pair(key, value) => {
                    entries.insert(key.clone(), value.clone());
                }
            }
        }
        Self { entries }
    }

    /// The value of `key`, if set.
    pub(crate) fn get(&self, key: &str) -> Option<&str> {
        self.entries.get(key).map(String::as_str)
    }

    /// Replaces every `inherit` value with the parent's value for the same
    /// key, or removes it when the parent has none, as draw.io does for
    /// table rows and cells.
    pub(crate) fn inherit_from(&mut self, parent: Option<&Self>) {
        let keys: Vec<String> = self
            .entries
            .iter()
            .filter(|(_, value)| value.as_str() == "inherit")
            .map(|(key, _)| key.clone())
            .collect();
        for key in keys {
            match parent.and_then(|p| p.entries.get(&key)) {
                Some(value) => self.entries.insert(key, value.clone()),
                None => self.entries.remove(&key),
            };
        }
    }

    /// Whether `key` is on: a number other than 0, or `true`. draw.io's
    /// flags are `0` and `1`.
    pub(crate) fn flag(&self, key: &str) -> bool {
        self.get(key).is_some_and(|value| {
            value.trim() == "true" || parse_number(value).is_some_and(|n| n != 0.0)
        })
    }

    /// `key` as a number: `None` when unset, `Err` with the raw value when it
    /// does not start with a number.
    pub(crate) fn number(&self, key: &str) -> Option<Result<f64, &str>> {
        self.get(key).map(|value| parse_number(value).ok_or(value))
    }
}

/// Reads a number as JavaScript's `parseFloat`, which draw.io uses: leading
/// whitespace, then the longest prefix that is a decimal number, so `12px`
/// is 12. `None` when there is no such prefix or it is not finite.
pub(crate) fn parse_number(text: &str) -> Option<f64> {
    let text = text.trim_start();
    let bytes = text.as_bytes();
    let mut end = 0;
    if matches!(bytes.first(), Some(b'+' | b'-')) {
        end += 1;
    }
    let digits = |from: usize| {
        bytes[from..]
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .count()
    };
    let int = digits(end);
    end += int;
    let mut frac = 0;
    if bytes.get(end) == Some(&b'.') {
        frac = digits(end + 1);
        if int > 0 || frac > 0 {
            end += 1 + frac;
        }
    }
    if int == 0 && frac == 0 {
        return None;
    }
    if matches!(bytes.get(end), Some(b'e' | b'E')) {
        let mut exp = end + 1;
        if matches!(bytes.get(exp), Some(b'+' | b'-')) {
            exp += 1;
        }
        let exp_digits = digits(exp);
        if exp_digits > 0 {
            end = exp + exp_digits;
        }
    }
    text[..end].parse::<f64>().ok().filter(|n| n.is_finite())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn merged(style: &str, edge: bool) -> CellStyle {
        CellStyle::merge(Stylesheet::bundled(), &Style::parse(style), edge)
    }

    #[test]
    fn bundled_stylesheet_is_whole() {
        let sheet = Stylesheet::bundled();
        assert_eq!(sheet.vertex.get("shape").map(String::as_str), Some("label"));
        assert_eq!(
            sheet.vertex.get("fillColor").map(String::as_str),
            Some("default")
        );
        assert_eq!(
            sheet.edge.get("endArrow").map(String::as_str),
            Some("classic")
        );
        let names: Vec<&str> = sheet.named.keys().map(String::as_str).collect();
        for name in [
            "text",
            "edgeLabel",
            "swimlane",
            "group",
            "ellipse",
            "image",
            "plain-purple",
        ] {
            assert!(names.contains(&name), "{name} missing from {names:?}");
        }
        assert_eq!(sheet.named.len(), 35);
    }

    #[test]
    fn extend_copies_the_base_style() {
        let sheet = Stylesheet::bundled();
        let label = &sheet.named["edgeLabel"];
        assert_eq!(label.get("fillColor").map(String::as_str), Some("none"));
        assert_eq!(label.get("align").map(String::as_str), Some("left"));
        assert_eq!(label.get("fontSize").map(String::as_str), Some("11"));
    }

    #[test]
    fn remove_drops_an_inherited_key() {
        let sheet = Stylesheet::parse(
            r#"<mxStylesheet><add as="a"><add as="k" value="1"/><add as="j" value="2"/></add>
               <add as="b" extend="a"><remove as="k"/></add></mxStylesheet>"#,
        );
        assert_eq!(sheet.named["b"].get("k"), None);
        assert_eq!(sheet.named["b"].get("j").map(String::as_str), Some("2"));
        assert!(Stylesheet::parse("not xml").named.is_empty());
    }

    #[test]
    fn vertex_and_edge_start_from_their_defaults() {
        let vertex = merged("", false);
        assert_eq!(vertex.get("shape"), Some("label"));
        assert_eq!(vertex.get("verticalAlign"), Some("middle"));
        let edge = merged("", true);
        assert_eq!(edge.get("shape"), Some("connector"));
        assert_eq!(edge.get("endArrow"), Some("classic"));
    }

    #[test]
    fn tokens_apply_in_order() {
        let style = merged("align=right;text;fontColor=#ff0000", false);
        // `text` comes after `align=right` and sets align=left.
        assert_eq!(style.get("align"), Some("left"));
        assert_eq!(style.get("strokeColor"), Some("none"));
        assert_eq!(style.get("fontColor"), Some("#ff0000"));
        let style = merged("text;align=right", false);
        assert_eq!(style.get("align"), Some("right"));
    }

    #[test]
    fn none_removes_the_key() {
        let style = merged("fillColor=none;endArrow=none", true);
        assert_eq!(style.get("fillColor"), None);
        assert_eq!(style.get("endArrow"), None);
    }

    #[test]
    fn leading_semicolon_starts_empty() {
        let style = merged(";rounded=1", false);
        assert_eq!(style.get("shape"), None);
        assert_eq!(style.get("rounded"), Some("1"));
    }

    #[test]
    fn unknown_named_styles_are_ignored() {
        assert_eq!(merged("nosuchstyle", false), merged("", false));
    }

    #[test]
    fn inherit_takes_the_parent_value() {
        let parent = merged("strokeColor=#ff0000", false);
        let mut child = merged(
            "strokeColor=inherit;fillColor=inherit;fontColor=inherit",
            false,
        );
        let mut orphan = child.clone();
        child.inherit_from(Some(&parent));
        assert_eq!(child.get("strokeColor"), Some("#ff0000"));
        // The parent has the default vertex style's fillColor.
        assert_eq!(child.get("fillColor"), Some("default"));
        orphan.inherit_from(None);
        assert_eq!(orphan.get("strokeColor"), None);
        let mut bare = merged(";fontColor=inherit", false);
        bare.inherit_from(Some(&merged(";", false)));
        assert_eq!(bare.get("fontColor"), None);
    }

    #[test]
    fn flags() {
        let style = merged("a=1;b=0;c=true;d=false;e=2;f=x;g=1.0", false);
        let on: Vec<bool> = ["a", "b", "c", "d", "e", "f", "g", "unset"]
            .iter()
            .map(|k| style.flag(k))
            .collect();
        assert_eq!(on, [true, false, true, false, true, false, true, false]);
    }

    #[test]
    fn numbers_read_like_parse_float() {
        let cases = [
            ("12", Some(12.0)),
            (" -1.5", Some(-1.5)),
            ("12px", Some(12.0)),
            (".5", Some(0.5)),
            ("5.", Some(5.0)),
            ("1e3", Some(1000.0)),
            ("1e", Some(1.0)),
            ("+2E-1x", Some(0.2)),
            ("", None),
            ("px", None),
            (".", None),
            ("-", None),
            ("1e999", None),
        ];
        for (text, expected) in cases {
            assert_eq!(parse_number(text), expected, "{text:?}");
        }
        let style = merged("strokeWidth=abc;spacing=4", false);
        assert_eq!(style.number("strokeWidth"), Some(Err("abc")));
        assert_eq!(style.number("spacing"), Some(Ok(4.0)));
        assert_eq!(style.number("unset"), None);
    }
}
