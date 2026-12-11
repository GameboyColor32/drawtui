//! The serde shapes that derives would make awkward outside Rust: colours as
//! `"#rrggbb"` strings, modifiers as names, custom properties as objects.
//!
//! The rest of the shape comes from the derives on each type. The whole
//! shape is described in `docs/architecture.md`, and pinned by the tests
//! below.

use std::fmt;

use serde::de::{self, Deserializer, MapAccess, SeqAccess, Unexpected, Visitor};
use serde::ser::{SerializeMap, Serializer};
use serde::{Deserialize, Serialize};

use crate::{Color, Modifiers};

impl Serialize for Color {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match *self {
            Self::Default => serializer.serialize_str("default"),
            Self::Rgb(r, g, b) => serializer.serialize_str(&hex((r, g, b))),
            Self::Adaptive { light, dark } => {
                let mut map = serializer.serialize_map(Some(2))?;
                map.serialize_entry("light", &hex(light))?;
                map.serialize_entry("dark", &hex(dark))?;
                map.end()
            }
        }
    }
}

impl<'de> Deserialize<'de> for Color {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(ColorVisitor)
    }
}

struct ColorVisitor;

impl<'de> Visitor<'de> for ColorVisitor {
    type Value = Color;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(r##""default", "#rrggbb", or {"light": "#rrggbb", "dark": "#rrggbb"}"##)
    }

    fn visit_str<E: de::Error>(self, v: &str) -> Result<Color, E> {
        if v == "default" {
            return Ok(Color::Default);
        }
        let (r, g, b) = parse_hex(v).ok_or_else(|| E::invalid_value(Unexpected::Str(v), &self))?;
        Ok(Color::Rgb(r, g, b))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Color, A::Error> {
        let (mut light, mut dark) = (None, None);
        while let Some(key) = map.next_key::<String>()? {
            let (name, slot) = match key.as_str() {
                "light" => ("light", &mut light),
                "dark" => ("dark", &mut dark),
                other => return Err(de::Error::unknown_field(other, &["light", "dark"])),
            };
            if slot.is_some() {
                return Err(de::Error::duplicate_field(name));
            }
            let value: String = map.next_value()?;
            let rgb = parse_hex(&value)
                .ok_or_else(|| de::Error::invalid_value(Unexpected::Str(&value), &"\"#rrggbb\""))?;
            *slot = Some(rgb);
        }
        Ok(Color::Adaptive {
            light: light.ok_or_else(|| de::Error::missing_field("light"))?,
            dark: dark.ok_or_else(|| de::Error::missing_field("dark"))?,
        })
    }
}

/// `#rrggbb`, lowercase.
fn hex((r, g, b): (u8, u8, u8)) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// Reads `#rrggbb` in either case.
fn parse_hex(s: &str) -> Option<(u8, u8, u8)> {
    let digits = s.strip_prefix('#')?;
    // from_str_radix alone would also take a sign, as in "+f".
    if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&digits[i..i + 2], 16).ok();
    Some((byte(0)?, byte(2)?, byte(4)?))
}

/// The modifiers by name, in the order they are written.
const MODIFIERS: [(Modifiers, &str); 4] = [
    (Modifiers::BOLD, "bold"),
    (Modifiers::ITALIC, "italic"),
    (Modifiers::UNDERLINE, "underline"),
    (Modifiers::STRIKETHROUGH, "strikethrough"),
];

const MODIFIER_NAMES: &[&str] = &["bold", "italic", "underline", "strikethrough"];

impl Serialize for Modifiers {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(
            MODIFIERS
                .iter()
                .filter(|&&(modifier, _)| self.contains(modifier))
                .map(|&(_, name)| name),
        )
    }
}

impl<'de> Deserialize<'de> for Modifiers {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_seq(ModifiersVisitor)
    }
}

struct ModifiersVisitor;

impl<'de> Visitor<'de> for ModifiersVisitor {
    type Value = Modifiers;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a list of modifier names")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Modifiers, A::Error> {
        let mut modifiers = Modifiers::NONE;
        while let Some(name) = seq.next_element::<String>()? {
            let (modifier, _) = MODIFIERS
                .iter()
                .find(|&&(_, n)| n == name)
                .ok_or_else(|| de::Error::unknown_variant(&name, MODIFIER_NAMES))?;
            modifiers |= *modifier;
        }
        Ok(modifiers)
    }
}

/// A node's custom properties as `[{"key": ..., "value": ...}]`, in order,
/// rather than the `[[key, value]]` a tuple gives.
pub(crate) mod properties {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    #[derive(Serialize)]
    struct Borrowed<'a> {
        key: &'a str,
        value: &'a str,
    }

    #[derive(Deserialize)]
    struct Owned {
        key: String,
        value: String,
    }

    pub(crate) fn serialize<S: Serializer>(
        properties: &[(String, String)],
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(
            properties
                .iter()
                .map(|(key, value)| Borrowed { key, value }),
        )
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Vec<(String, String)>, D::Error> {
        let properties = Vec::<Owned>::deserialize(deserializer)?;
        Ok(properties
            .into_iter()
            .map(|Owned { key, value }| (key, value))
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::{
        Align, Diagnostic, DiagnosticCode, Edge, Grid, GridCell, Item, Label, Marker, Node,
        NodeKind, PageScene, Point, Rect, Scene, Severity, Size, Span, SpanKind, Stroke, TextStyle,
        Weight,
    };

    /// A page with one of every variant the shape spells out.
    fn page() -> PageScene {
        let swimlane = Node {
            id: "lane".into(),
            kind: NodeKind::Swimlane {
                header: Rect::new(0, 0, 12, 3),
            },
            rect: Rect::new(0, 0, 12, 8),
            border: Some(Stroke {
                color: Color::Adaptive {
                    light: (0, 0, 0),
                    dark: (0xff, 0xff, 0xff),
                },
                weight: Weight::Heavy,
                dashed: true,
            }),
            fill: Some(Color::Rgb(0xda, 0xe8, 0xfc)),
            label: Some(Label {
                rect: Rect::new(1, 1, 10, 2),
                lines: vec![
                    vec![
                        Span {
                            text: "API".into(),
                            style: TextStyle {
                                modifiers: Modifiers::BOLD | Modifiers::STRIKETHROUGH,
                                fg: Color::Default,
                                link: Some("https://example.com".into()),
                            },
                            kind: SpanKind::Text,
                        },
                        Span {
                            text: "|".into(),
                            style: TextStyle::default(),
                            kind: SpanKind::Separator,
                        },
                    ],
                    vec![Span {
                        kind: SpanKind::Rule,
                        ..Span::default()
                    }],
                ],
                align: Align::Left,
            }),
            source_shape: "swimlane".into(),
            link: None,
            properties: vec![("owner".into(), "ops".into()), ("tier".into(), "1".into())],
        };
        let image = Node {
            id: "note".into(),
            kind: NodeKind::ImagePlaceholder,
            rect: Rect::new(20, 0, 4, 3),
            border: None,
            fill: None,
            label: None,
            source_shape: "image".into(),
            link: Some("data:x".into()),
            properties: Vec::new(),
        };
        let edge = Edge {
            id: "e".into(),
            source: Some("lane".into()),
            target: None,
            path: vec![Point::new(12, 4), Point::new(30, 4)],
            stroke: None,
            start: Marker::None,
            end: Marker::Arrow,
            labels: Vec::new(),
        };
        PageScene {
            name: "Page-1".into(),
            scene: Scene {
                schema: Scene::SCHEMA,
                size: Size::new(31, 8),
                background: Color::Default,
                items: vec![Item::Node(swimlane), Item::Node(image), Item::Edge(edge)],
                diagnostics: vec![Diagnostic {
                    severity: Severity::Error,
                    code: DiagnosticCode::EdgeUnrouted,
                    cell_id: Some("e".into()),
                    message: "drawn straight".into(),
                }],
            },
        }
    }

    /// The shape, written out: a change here is a schema change, so bump
    /// `Scene::SCHEMA` with it.
    #[test]
    fn the_json_shape() {
        let expected = json!({
            "name": "Page-1",
            "scene": {
                "schema": 1,
                "size": { "width": 31, "height": 8 },
                "background": "default",
                "items": [
                    {
                        "type": "node",
                        "id": "lane",
                        "kind": {
                            "type": "swimlane",
                            "header": { "x": 0, "y": 0, "width": 12, "height": 3 }
                        },
                        "rect": { "x": 0, "y": 0, "width": 12, "height": 8 },
                        "border": {
                            "color": { "light": "#000000", "dark": "#ffffff" },
                            "weight": "heavy",
                            "dashed": true
                        },
                        "fill": "#dae8fc",
                        "label": {
                            "rect": { "x": 1, "y": 1, "width": 10, "height": 2 },
                            "lines": [
                                [
                                    {
                                        "text": "API",
                                        "style": {
                                            "modifiers": ["bold", "strikethrough"],
                                            "fg": "default",
                                            "link": "https://example.com"
                                        },
                                        "kind": "text"
                                    },
                                    {
                                        "text": "|",
                                        "style": { "modifiers": [], "fg": "default", "link": null },
                                        "kind": "separator"
                                    }
                                ],
                                [
                                    {
                                        "text": "",
                                        "style": { "modifiers": [], "fg": "default", "link": null },
                                        "kind": "rule"
                                    }
                                ]
                            ],
                            "align": "left"
                        },
                        "source_shape": "swimlane",
                        "link": null,
                        "properties": [
                            { "key": "owner", "value": "ops" },
                            { "key": "tier", "value": "1" }
                        ]
                    },
                    {
                        "type": "node",
                        "id": "note",
                        "kind": { "type": "image-placeholder" },
                        "rect": { "x": 20, "y": 0, "width": 4, "height": 3 },
                        "border": null,
                        "fill": null,
                        "label": null,
                        "source_shape": "image",
                        "link": "data:x",
                        "properties": []
                    },
                    {
                        "type": "edge",
                        "id": "e",
                        "source": "lane",
                        "target": null,
                        "path": [{ "x": 12, "y": 4 }, { "x": 30, "y": 4 }],
                        "stroke": null,
                        "start": "none",
                        "end": "arrow",
                        "labels": []
                    }
                ],
                "diagnostics": [
                    {
                        "severity": "error",
                        "code": "edge-unrouted",
                        "cell_id": "e",
                        "message": "drawn straight"
                    }
                ]
            }
        });
        let page = page();
        assert_eq!(serde_json::to_value(&page).unwrap(), expected);
        let back: PageScene = serde_json::from_value(expected).unwrap();
        assert_eq!(back, page);
    }

    #[test]
    fn every_kind_and_enum_value_by_name() {
        let kinds = [
            (NodeKind::Rect, "rect"),
            (NodeKind::Rounded, "rounded"),
            (NodeKind::Text, "text"),
            (NodeKind::ImagePlaceholder, "image-placeholder"),
            (NodeKind::Container, "container"),
        ];
        for (kind, name) in kinds {
            assert_eq!(serde_json::to_value(kind).unwrap(), json!({ "type": name }));
        }
        let names = [
            (serde_json::to_value(Align::Center), "center"),
            (serde_json::to_value(Align::Right), "right"),
            (serde_json::to_value(Weight::Light), "light"),
            (serde_json::to_value(Severity::Warning), "warning"),
        ];
        for (value, name) in names {
            assert_eq!(value.unwrap(), json!(name));
        }
    }

    /// Diagnostic codes in JSON are the stable kebab-case codes the CLI
    /// prints.
    #[test]
    fn diagnostic_codes_match_their_printed_names() {
        use DiagnosticCode::*;
        let all = [
            ShapeFallback,
            LabelTruncated,
            RotationIgnored,
            EdgeUnrouted,
            LimitExceeded,
            PageUndecodable,
            MissingId,
            DuplicateId,
            MissingParent,
            ParentCycle,
            InvalidNumber,
            InvalidColor,
            PropertyIgnored,
            MissingTerminal,
            UnsupportedParent,
            WidthExceeded,
            LabelDropped,
        ];
        // Stops compiling when a code is added, until it is listed above.
        for code in all {
            match code {
                ShapeFallback | LabelTruncated | RotationIgnored | EdgeUnrouted | LimitExceeded
                | PageUndecodable | MissingId | DuplicateId | MissingParent | ParentCycle
                | InvalidNumber | InvalidColor | PropertyIgnored | MissingTerminal
                | UnsupportedParent | WidthExceeded | LabelDropped => {}
            }
            let value = serde_json::to_value(code).unwrap();
            assert_eq!(value, json!(code.as_str()));
            assert_eq!(
                serde_json::from_value::<DiagnosticCode>(value).unwrap(),
                code
            );
        }
    }

    #[test]
    fn colours_read_either_case_and_refuse_anything_else() {
        let read = |v: Value| serde_json::from_value::<Color>(v);
        assert_eq!(
            read(json!("#DAE8fc")).unwrap(),
            Color::Rgb(0xda, 0xe8, 0xfc)
        );
        assert_eq!(read(json!("default")).unwrap(), Color::Default);
        for bad in [
            json!("#dae8f"),
            json!("#dae8fc0"),
            json!("dae8fc"),
            json!("#+ae8fc"),
            json!("#gge8fc"),
            json!("Default"),
            json!(null),
            json!([1, 2, 3]),
            json!({ "light": "#000000" }),
            json!({ "light": "#000000", "dark": "#ffffff", "dim": "#777777" }),
            json!({ "light": "#000000", "dark": "white" }),
        ] {
            assert!(read(bad.clone()).is_err(), "{bad} was accepted");
        }
    }

    #[test]
    fn modifiers_refuse_unknown_names() {
        let read = |v: Value| serde_json::from_value::<Modifiers>(v);
        assert_eq!(
            read(json!(["underline", "italic"])).unwrap(),
            Modifiers::ITALIC | Modifiers::UNDERLINE
        );
        assert_eq!(read(json!([])).unwrap(), Modifiers::NONE);
        assert!(read(json!(["blink"])).is_err());
        assert!(read(json!(5)).is_err());
    }

    #[test]
    fn grid_round_trips() {
        let mut grid = Grid::new(2, 1);
        *grid.get_mut(1, 0).unwrap() = GridCell {
            symbol: "┼".into(),
            fg: Color::Rgb(1, 2, 3),
            bg: Color::Default,
            modifiers: Modifiers::BOLD,
            owner: Some(4),
        };
        let value = serde_json::to_value(&grid).unwrap();
        assert_eq!(
            value["cells"][1],
            json!({
                "symbol": "┼",
                "fg": "#010203",
                "bg": "default",
                "modifiers": ["bold"],
                "owner": 4
            })
        );
        assert_eq!(serde_json::from_value::<Grid>(value).unwrap(), grid);
    }
}
