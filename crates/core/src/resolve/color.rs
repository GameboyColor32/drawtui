//! Colours: the CSS colour values draw.io writes, and the colour draw.io's
//! dark mode shows for each one (Q10).
//!
//! Each page stores its adaptive colours setting in the `adaptiveColors`
//! attribute of `<mxGraphModel>`: `auto` (also when absent), `simple` or
//! `none`. A colour value may hold its own dark-mode colour as
//! `light-dark(#light, #dark)`. Read from draw.io's `mxUtils.getLightDarkColor`
//! and `getInverseColor`:
//!
//! - `auto`: a colour without its own dark colour gets the inverse of the
//!   light one: each channel 93% of the way to its opposite, then the hue
//!   turned 180°.
//! - `simple`: a colour without its own dark colour keeps it in dark mode.
//! - `none`: the light colour everywhere, `light-dark()` included.
//!
//! In every mode `default` follows the theme, which in a terminal means the
//! terminal's own colours.

use std::fmt;

/// A colour without alpha.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Rgb {
    pub(crate) r: u8,
    pub(crate) g: u8,
    pub(crate) b: u8,
}

impl Rgb {
    pub(crate) const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    const fn from_hex(hex: u32) -> Self {
        let [_, r, g, b] = hex.to_be_bytes();
        Self { r, g, b }
    }

    /// The colour draw.io's `auto` dark mode gives this one: its
    /// `mxUtils.getInverseColor` with 93% and 180°, rounded as JavaScript
    /// rounds.
    pub(crate) fn inverse(self) -> Self {
        const PERCENT: f64 = 0.93;
        let invert = |c: u8| {
            let c = f64::from(c);
            js_round((255.0 - c) * PERCENT + c * (1.0 - PERCENT))
        };
        let (r, g, b) = (invert(self.r), invert(self.g), invert(self.b));
        let (lum_r, lum_g, lum_b) = (0.2126, 0.7152, 0.0722);
        let (hue_r, hue_g, hue_b) = (0.143, 0.140, 0.283);
        let angle = std::f64::consts::PI;
        let (sin, cos) = angle.sin_cos();
        let m = [
            lum_r + (1.0 - lum_r) * cos - lum_r * sin,
            lum_g - lum_g * cos - lum_g * sin,
            lum_b - lum_b * cos + (1.0 - lum_b) * sin,
            lum_r - lum_r * cos + hue_r * sin,
            lum_g + (1.0 - lum_g) * cos + hue_g * sin,
            lum_b - lum_b * cos - hue_b * sin,
            lum_r - lum_r * cos - (1.0 - lum_r) * sin,
            lum_g - lum_g * cos + lum_g * sin,
            lum_b + (1.0 - lum_b) * cos + lum_b * sin,
        ];
        let channel = |row: usize| clamp_channel(m[row] * r + m[row + 1] * g + m[row + 2] * b);
        Self::new(channel(0), channel(3), channel(6))
    }
}

impl fmt::Display for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }
}

/// JavaScript's `Math.round`: halves round up.
fn js_round(value: f64) -> f64 {
    (value + 0.5).floor()
}

/// Rounds and clamps to 0..=255, as draw.io does for each channel.
fn clamp_channel(value: f64) -> u8 {
    // In 0..=255 after the clamp, so the cast keeps the value.
    js_round(value.clamp(0.0, 255.0)) as u8
}

/// A page's adaptive colours setting: how draw.io's dark mode shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub(crate) enum AdaptiveColors {
    /// Every colour adapts; the default.
    #[default]
    Auto,
    /// Only `default` colours and `light-dark()` values adapt.
    Simple,
    /// Nothing adapts: dark mode shows the light colours.
    None,
}

impl AdaptiveColors {
    /// Reads the `adaptiveColors` attribute. draw.io compares the value
    /// with `simple` and `none` only, so anything else behaves as `auto`.
    pub(crate) fn from_attribute(value: Option<&str>) -> Self {
        match value {
            Some("simple") => Self::Simple,
            Some("none") => Self::None,
            _ => Self::Auto,
        }
    }

    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Simple => "simple",
            Self::None => "none",
        }
    }
}

/// A colour for both themes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Paint {
    /// draw.io's `default`: black or white as the theme needs, which in a
    /// terminal is its own foreground or background.
    Default,
    /// An explicit colour, and the colour draw.io's dark mode shows instead.
    Rgb { light: Rgb, dark: Rgb },
}

impl fmt::Display for Paint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Default => f.write_str("default"),
            Self::Rgb { light, dark } if light == dark => write!(f, "{light}"),
            Self::Rgb { light, dark } => write!(f, "light-dark({light}, {dark})"),
        }
    }
}

/// Reads a colour from a style, such as `fillColor`.
///
/// `Ok(None)` is no colour: `none`, `transparent` or empty. `Err` is a value
/// that is not a colour.
pub(crate) fn parse_paint(value: &str, mode: AdaptiveColors) -> Result<Option<Paint>, ()> {
    let value = value.trim();
    if value.is_empty()
        || value.eq_ignore_ascii_case("none")
        || value.eq_ignore_ascii_case("transparent")
    {
        return Ok(None);
    }
    if value.eq_ignore_ascii_case("default") {
        return Ok(Some(Paint::Default));
    }
    if let Some(args) = function_args(value, "light-dark") {
        let (light, dark) = split_pair(args).ok_or(())?;
        let light = css_color(light, Scheme::Light).ok_or(())?.0;
        let dark = css_color(dark, Scheme::Dark).ok_or(())?.0;
        let dark = if mode == AdaptiveColors::None {
            light
        } else {
            dark
        };
        return Ok(Some(Paint::Rgb { light, dark }));
    }
    let (light, adapts) = css_color(value, Scheme::Light).ok_or(())?;
    let dark = match (mode, adapts) {
        (AdaptiveColors::None, _) => light,
        // System colours resolve in each scheme by themselves, and var()
        // keeps its value in both, as in getLightDarkColor.
        (_, Some(scheme_aware)) => scheme_aware,
        (AdaptiveColors::Simple, None) => light,
        (AdaptiveColors::Auto, None) => light.inverse(),
    };
    Ok(Some(Paint::Rgb { light, dark }))
}

/// Reads a colour inside an HTML label, where draw.io applies the same rules
/// as for styles. `None` for anything that is not a colour, which a browser
/// would ignore.
pub(crate) fn parse_html_paint(value: &str, mode: AdaptiveColors) -> Option<Paint> {
    parse_paint(value, mode).ok().flatten()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scheme {
    Light,
    Dark,
}

/// Reads one CSS colour as it shows in `scheme`. The second value is set
/// for colours that adapt by themselves: a system colour (its value in the
/// dark scheme) or a `var()` (the same value).
fn css_color(value: &str, scheme: Scheme) -> Option<(Rgb, Option<Rgb>)> {
    let mut value = value.trim();
    let mut via_var = false;
    // var(--name, fallback): the fallback, unwrapped without recursion.
    while let Some(args) = function_args(value, "var") {
        let (_, fallback) = args.split_once(',')?;
        value = fallback.trim();
        via_var = true;
    }
    if let Some((light, dark)) = system_color(value) {
        let shown = if scheme == Scheme::Light { light } else { dark };
        return Some((shown, Some(dark)));
    }
    let rgb = if let Some(hex) = value.strip_prefix('#') {
        hex_color(hex)?
    } else if let Some(args) = function_args(value, "rgb").or_else(|| function_args(value, "rgba"))
    {
        rgb_function(args)?
    } else {
        named_color(value)?
    };
    Some((rgb, via_var.then_some(rgb)))
}

/// `Canvas` and `CanvasText`, as draw.io's light and dark pages show them.
fn system_color(value: &str) -> Option<(Rgb, Rgb)> {
    let white = Rgb::from_hex(0xff_ffff);
    let black = Rgb::from_hex(0x00_0000);
    let dark_page = Rgb::from_hex(0x12_1212);
    if value.eq_ignore_ascii_case("canvas") {
        Some((white, dark_page))
    } else if value.eq_ignore_ascii_case("canvastext") {
        Some((black, white))
    } else {
        None
    }
}

/// The text between `name(` and the final `)`, case-insensitive.
fn function_args<'a>(value: &'a str, name: &str) -> Option<&'a str> {
    // Checked: `value` may hold a multi-byte character where `name` ends.
    let (head, rest) = value.split_at_checked(name.len())?;
    if !head.eq_ignore_ascii_case(name) {
        return None;
    }
    rest.strip_prefix('(')?.strip_suffix(')')
}

/// Splits `a, b` at the one comma outside parentheses.
fn split_pair(args: &str) -> Option<(&str, &str)> {
    let mut depth = 0_u32;
    let mut split = None;
    for (i, c) in args.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.checked_sub(1)?,
            ',' if depth == 0 => {
                if split.is_some() {
                    return None;
                }
                split = Some(i);
            }
            _ => {}
        }
    }
    let i = split?;
    Some((&args[..i], &args[i + 1..]))
}

/// `rgb`, `rgba`, `rrggbb` or `rrggbbaa`; alpha is ignored.
fn hex_color(hex: &str) -> Option<Rgb> {
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let digit = |i: usize| u8::from_str_radix(&hex[i..=i], 16).ok();
    match hex.len() {
        3 | 4 => Some(Rgb::new(digit(0)? * 17, digit(1)? * 17, digit(2)? * 17)),
        6 | 8 => {
            let n = u32::from_str_radix(&hex[..6], 16).ok()?;
            Some(Rgb::from_hex(n))
        }
        _ => None,
    }
}

/// The arguments of `rgb()` or `rgba()`, with commas or spaces, as numbers
/// or percentages; alpha is ignored.
fn rgb_function(args: &str) -> Option<Rgb> {
    let channels: Vec<&str> = args
        .split(['/', ','])
        .flat_map(str::split_whitespace)
        .collect();
    if channels.len() < 3 {
        return None;
    }
    let channel = |text: &str| {
        let value = match text.strip_suffix('%') {
            Some(percent) => percent.parse::<f64>().ok()? * 2.55,
            None => text.parse::<f64>().ok()?,
        };
        value.is_finite().then(|| clamp_channel(value))
    };
    Some(Rgb::new(
        channel(channels[0])?,
        channel(channels[1])?,
        channel(channels[2])?,
    ))
}

fn named_color(name: &str) -> Option<Rgb> {
    let name = name.to_ascii_lowercase();
    NAMED_COLORS
        .binary_search_by(|(n, _)| (*n).cmp(name.as_str()))
        .ok()
        .map(|i| Rgb::from_hex(NAMED_COLORS[i].1))
}

/// The CSS named colours, sorted by name.
const NAMED_COLORS: &[(&str, u32)] = &[
    ("aliceblue", 0xf0f8ff),
    ("antiquewhite", 0xfaebd7),
    ("aqua", 0x00ffff),
    ("aquamarine", 0x7fffd4),
    ("azure", 0xf0ffff),
    ("beige", 0xf5f5dc),
    ("bisque", 0xffe4c4),
    ("black", 0x000000),
    ("blanchedalmond", 0xffebcd),
    ("blue", 0x0000ff),
    ("blueviolet", 0x8a2be2),
    ("brown", 0xa52a2a),
    ("burlywood", 0xdeb887),
    ("cadetblue", 0x5f9ea0),
    ("chartreuse", 0x7fff00),
    ("chocolate", 0xd2691e),
    ("coral", 0xff7f50),
    ("cornflowerblue", 0x6495ed),
    ("cornsilk", 0xfff8dc),
    ("crimson", 0xdc143c),
    ("cyan", 0x00ffff),
    ("darkblue", 0x00008b),
    ("darkcyan", 0x008b8b),
    ("darkgoldenrod", 0xb8860b),
    ("darkgray", 0xa9a9a9),
    ("darkgreen", 0x006400),
    ("darkgrey", 0xa9a9a9),
    ("darkkhaki", 0xbdb76b),
    ("darkmagenta", 0x8b008b),
    ("darkolivegreen", 0x556b2f),
    ("darkorange", 0xff8c00),
    ("darkorchid", 0x9932cc),
    ("darkred", 0x8b0000),
    ("darksalmon", 0xe9967a),
    ("darkseagreen", 0x8fbc8f),
    ("darkslateblue", 0x483d8b),
    ("darkslategray", 0x2f4f4f),
    ("darkslategrey", 0x2f4f4f),
    ("darkturquoise", 0x00ced1),
    ("darkviolet", 0x9400d3),
    ("deeppink", 0xff1493),
    ("deepskyblue", 0x00bfff),
    ("dimgray", 0x696969),
    ("dimgrey", 0x696969),
    ("dodgerblue", 0x1e90ff),
    ("firebrick", 0xb22222),
    ("floralwhite", 0xfffaf0),
    ("forestgreen", 0x228b22),
    ("fuchsia", 0xff00ff),
    ("gainsboro", 0xdcdcdc),
    ("ghostwhite", 0xf8f8ff),
    ("gold", 0xffd700),
    ("goldenrod", 0xdaa520),
    ("gray", 0x808080),
    ("green", 0x008000),
    ("greenyellow", 0xadff2f),
    ("grey", 0x808080),
    ("honeydew", 0xf0fff0),
    ("hotpink", 0xff69b4),
    ("indianred", 0xcd5c5c),
    ("indigo", 0x4b0082),
    ("ivory", 0xfffff0),
    ("khaki", 0xf0e68c),
    ("lavender", 0xe6e6fa),
    ("lavenderblush", 0xfff0f5),
    ("lawngreen", 0x7cfc00),
    ("lemonchiffon", 0xfffacd),
    ("lightblue", 0xadd8e6),
    ("lightcoral", 0xf08080),
    ("lightcyan", 0xe0ffff),
    ("lightgoldenrodyellow", 0xfafad2),
    ("lightgray", 0xd3d3d3),
    ("lightgreen", 0x90ee90),
    ("lightgrey", 0xd3d3d3),
    ("lightpink", 0xffb6c1),
    ("lightsalmon", 0xffa07a),
    ("lightseagreen", 0x20b2aa),
    ("lightskyblue", 0x87cefa),
    ("lightslategray", 0x778899),
    ("lightslategrey", 0x778899),
    ("lightsteelblue", 0xb0c4de),
    ("lightyellow", 0xffffe0),
    ("lime", 0x00ff00),
    ("limegreen", 0x32cd32),
    ("linen", 0xfaf0e6),
    ("magenta", 0xff00ff),
    ("maroon", 0x800000),
    ("mediumaquamarine", 0x66cdaa),
    ("mediumblue", 0x0000cd),
    ("mediumorchid", 0xba55d3),
    ("mediumpurple", 0x9370db),
    ("mediumseagreen", 0x3cb371),
    ("mediumslateblue", 0x7b68ee),
    ("mediumspringgreen", 0x00fa9a),
    ("mediumturquoise", 0x48d1cc),
    ("mediumvioletred", 0xc71585),
    ("midnightblue", 0x191970),
    ("mintcream", 0xf5fffa),
    ("mistyrose", 0xffe4e1),
    ("moccasin", 0xffe4b5),
    ("navajowhite", 0xffdead),
    ("navy", 0x000080),
    ("oldlace", 0xfdf5e6),
    ("olive", 0x808000),
    ("olivedrab", 0x6b8e23),
    ("orange", 0xffa500),
    ("orangered", 0xff4500),
    ("orchid", 0xda70d6),
    ("palegoldenrod", 0xeee8aa),
    ("palegreen", 0x98fb98),
    ("paleturquoise", 0xafeeee),
    ("palevioletred", 0xdb7093),
    ("papayawhip", 0xffefd5),
    ("peachpuff", 0xffdab9),
    ("peru", 0xcd853f),
    ("pink", 0xffc0cb),
    ("plum", 0xdda0dd),
    ("powderblue", 0xb0e0e6),
    ("purple", 0x800080),
    ("rebeccapurple", 0x663399),
    ("red", 0xff0000),
    ("rosybrown", 0xbc8f8f),
    ("royalblue", 0x4169e1),
    ("saddlebrown", 0x8b4513),
    ("salmon", 0xfa8072),
    ("sandybrown", 0xf4a460),
    ("seagreen", 0x2e8b57),
    ("seashell", 0xfff5ee),
    ("sienna", 0xa0522d),
    ("silver", 0xc0c0c0),
    ("skyblue", 0x87ceeb),
    ("slateblue", 0x6a5acd),
    ("slategray", 0x708090),
    ("slategrey", 0x708090),
    ("snow", 0xfffafa),
    ("springgreen", 0x00ff7f),
    ("steelblue", 0x4682b4),
    ("tan", 0xd2b48c),
    ("teal", 0x008080),
    ("thistle", 0xd8bfd8),
    ("tomato", 0xff6347),
    ("turquoise", 0x40e0d0),
    ("violet", 0xee82ee),
    ("wheat", 0xf5deb3),
    ("white", 0xffffff),
    ("whitesmoke", 0xf5f5f5),
    ("yellow", 0xffff00),
    ("yellowgreen", 0x9acd32),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(value: u32) -> Rgb {
        Rgb::from_hex(value)
    }

    fn rgb(light: u32, dark: u32) -> Paint {
        Paint::Rgb {
            light: hex(light),
            dark: hex(dark),
        }
    }

    #[test]
    fn inverse_matches_drawio() {
        // Expected values from draw.io's mxUtils.getInverseColor, run in
        // Node.js on the same inputs.
        let cases = [
            (0xffffff, 0x121212),
            (0x000000, 0xededed),
            (0xdae8fc, 0x1d293b),
            (0x6c8ebf, 0x5c79a3),
            (0xf8cecc, 0x512d2b),
            (0xb85450, 0xd7817e),
            (0xd5e8d4, 0x1f2f1e),
            (0x82b366, 0x446e2c),
            (0xfff2cc, 0x281d00),
            (0xd6b656, 0x6d5100),
            (0xff0000, 0xff9090),
            (0x00ff00, 0x008f00),
            (0x0000ff, 0xcdcdff),
            (0x808080, 0x7f7f7f),
            (0xe1d5e7, 0x392f3f),
            (0x9673a6, 0x9577a3),
            (0x123456, 0xabc9e6),
            (0xfedcba, 0x45280b),
        ];
        for (light, dark) in cases {
            assert_eq!(hex(light).inverse(), hex(dark), "{}", hex(light));
        }
    }

    #[test]
    fn modes_from_the_attribute() {
        let read = AdaptiveColors::from_attribute;
        assert_eq!(read(None), AdaptiveColors::Auto);
        assert_eq!(read(Some("auto")), AdaptiveColors::Auto);
        assert_eq!(read(Some("simple")), AdaptiveColors::Simple);
        assert_eq!(read(Some("none")), AdaptiveColors::None);
        assert_eq!(read(Some("bogus")), AdaptiveColors::Auto);
    }

    #[test]
    fn keywords() {
        for mode in [
            AdaptiveColors::Auto,
            AdaptiveColors::Simple,
            AdaptiveColors::None,
        ] {
            for none in ["none", "NONE", "transparent", "", "  "] {
                assert_eq!(parse_paint(none, mode), Ok(None), "{none:?}");
            }
            assert_eq!(parse_paint("default", mode), Ok(Some(Paint::Default)));
        }
    }

    #[test]
    fn plain_colours_follow_the_mode() {
        let blue = "#dae8fc";
        assert_eq!(
            parse_paint(blue, AdaptiveColors::Auto),
            Ok(Some(rgb(0xdae8fc, 0x1d293b)))
        );
        assert_eq!(
            parse_paint(blue, AdaptiveColors::Simple),
            Ok(Some(rgb(0xdae8fc, 0xdae8fc)))
        );
        assert_eq!(
            parse_paint(blue, AdaptiveColors::None),
            Ok(Some(rgb(0xdae8fc, 0xdae8fc)))
        );
    }

    #[test]
    fn light_dark_pairs() {
        let pair = "light-dark(#ff0000, rgb(0, 0, 255))";
        for mode in [AdaptiveColors::Auto, AdaptiveColors::Simple] {
            assert_eq!(parse_paint(pair, mode), Ok(Some(rgb(0xff0000, 0x0000ff))));
        }
        assert_eq!(
            parse_paint(pair, AdaptiveColors::None),
            Ok(Some(rgb(0xff0000, 0xff0000)))
        );
        assert_eq!(
            parse_paint(
                "LIGHT-DARK(#000,var(--ge-light-color, #fff))",
                AdaptiveColors::Auto
            ),
            Ok(Some(rgb(0x000000, 0xffffff)))
        );
        for bad in [
            "light-dark(#000)",
            "light-dark(#000, #fff, #f00)",
            "light-dark(x, #fff)",
        ] {
            assert_eq!(parse_paint(bad, AdaptiveColors::Auto), Err(()), "{bad}");
        }
    }

    #[test]
    fn system_colours_and_vars_adapt_by_themselves() {
        assert_eq!(
            parse_paint("CanvasText", AdaptiveColors::Auto),
            Ok(Some(rgb(0x000000, 0xffffff)))
        );
        assert_eq!(
            parse_paint("canvas", AdaptiveColors::Simple),
            Ok(Some(rgb(0xffffff, 0x121212)))
        );
        assert_eq!(
            parse_paint("canvas", AdaptiveColors::None),
            Ok(Some(rgb(0xffffff, 0xffffff)))
        );
        assert_eq!(
            parse_paint("var(--a, var(--b, #123456))", AdaptiveColors::Auto),
            Ok(Some(rgb(0x123456, 0x123456)))
        );
        assert_eq!(parse_paint("var(--a)", AdaptiveColors::Auto), Err(()));
    }

    #[test]
    fn css_syntaxes() {
        let none = AdaptiveColors::None;
        let cases = [
            ("#ABC", 0xaabbcc),
            ("#abcd", 0xaabbcc),
            ("#A1B2C3", 0xa1b2c3),
            ("#a1b2c3ff", 0xa1b2c3),
            ("rgb(1, 2, 3)", 0x010203),
            ("rgba(1,2,3,0.5)", 0x010203),
            ("rgb(1 2 3 / 50%)", 0x010203),
            ("rgb(100%, 0%, 300)", 0xff00ff),
            ("Red", 0xff0000),
            ("rebeccapurple", 0x663399),
            (" white ", 0xffffff),
        ];
        for (text, value) in cases {
            assert_eq!(
                parse_paint(text, none),
                Ok(Some(rgb(value, value))),
                "{text}"
            );
        }
        for bad in [
            "#12",
            "#12345",
            "#ggg",
            "rgb(1, 2)",
            "rgb(a, b, c)",
            "banana",
            "hsl(0, 0%, 0%)",
        ] {
            assert_eq!(parse_paint(bad, none), Err(()), "{bad}");
        }
    }

    #[test]
    fn named_colours_are_sorted_for_the_search() {
        assert!(NAMED_COLORS.windows(2).all(|w| w[0].0 < w[1].0));
        assert_eq!(NAMED_COLORS.len(), 148);
    }

    #[test]
    fn display() {
        assert_eq!(Paint::Default.to_string(), "default");
        assert_eq!(rgb(0xff0000, 0xff0000).to_string(), "#ff0000");
        assert_eq!(
            rgb(0xdae8fc, 0x1d293b).to_string(),
            "light-dark(#dae8fc, #1d293b)"
        );
    }

    #[test]
    fn multibyte_text_where_a_function_name_ends_is_not_a_colour() {
        // Found by fuzzing: `ʹ` is two bytes, and once straddled the byte
        // where `rgb` ends.
        for value in [
            "rgʹ(1,2,3)",
            "rgbʹ(1,2,3)",
            "light-darʹ(#000,#fff)",
            "vaʹ(--x)",
            "é",
            "ʹ",
        ] {
            assert_eq!(parse_paint(value, AdaptiveColors::Auto), Err(()), "{value}");
        }
    }
}
