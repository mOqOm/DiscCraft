//! Encore's colour set file (`.cs`, the Export and Import icons of its Menu Color Set dialog, M6.1318): a small XML
//! property list, written and read as observed in the files Encore exports (docs/formats/encore-color-set.md; no
//! other implementation was looked at).
//!
//! The 16 colours of a set are a DVD menu's: colour 0 (white, contrast 0, not used), the normal colours 1 to 3, then
//! highlight group 1's selected and activated colours 1 to 3 and group 2's. Each holds red, green, blue (0 to 255)
//! and a contrast (0 to 15, the opacity in fifteenths).
//!
//! M6.1329: Encore's Timeline Color Set dialog writes and reads the same file for a timeline's subtitle colours
//! ([`encore_subtitle_color_set_file`], [`read_encore_subtitle_color_set`]): colour 0 black, the three groups' fill,
//! stroke and anti-alias colours at 1 to 3, 10 to 12 and 13 to 15, and 4 to 9 colours subtitles do not use.

use crate::menu::{
    ColorSet, DEFAULT_NORMAL_MORE, GroupColor, HighlightGroup, NormalColor, opacity_to_contrast,
};
use crate::{SubtitleColor, SubtitleColorSet, SubtitleGroup};

/// What an Encore colour set file says it is (its `ID`).
pub const ENCORE_COLOR_SET_ID: &str = "adobe_dvd_color_set";

/// The `Version` Encore writes.
const VERSION: u32 = 2;

/// The deepest nesting of elements read (Encore's files nest 8 deep).
const MAX_DEPTH: usize = 32;

/// The most elements read in one element (Encore's set has 21 pairs).
const MAX_CHILDREN: usize = 4096;

/// Why a colour set file was not read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ColorSetFileError {
    /// Not well-formed XML (or nested deeper, or with more elements, than a colour set file has).
    NotXml,
    /// Well-formed, but not an Encore colour set (another `ID`, or no set in it).
    NotAColorSet,
    /// A colour that is missing, or out of range (a channel above 255 or a contrast above 15).
    BadColor(String),
}

impl std::fmt::Display for ColorSetFileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotXml => f.write_str("not a colour set file (not XML)"),
            Self::NotAColorSet => f.write_str("not an Encore colour set file"),
            Self::BadColor(key) => write!(f, "colour set file: {key} is missing or out of range"),
        }
    }
}

impl std::error::Error for ColorSetFileError {}

/// Whether `text` looks like an XML file (an Encore colour set) rather than DiscCraft's own JSON colour set file.
pub fn is_xml_color_set(text: &str) -> bool {
    text.trim_start_matches('\u{feff}')
        .trim_start()
        .starts_with('<')
}

/// An opacity in per cent from a contrast (0 to 15): n / 15 to the nearest whole per cent, as Encore's dialog shows
/// them (11 is 73 %, 7 is 47 %), and back to the same contrast by [`opacity_to_contrast`].
pub(crate) fn contrast_to_opacity(contrast: u8) -> u8 {
    u8::try_from((u16::from(contrast.min(15)) * 100 + 7) / 15).unwrap_or(100)
}

/// What Encore writes as colours 4 to 9 of a timeline's colour set (M6.1329, docs/formats/encore-color-set.md): a
/// menu's highlight colours, which subtitles do not use.
const SUBTITLE_SPARE_COLORS: [[u8; 3]; 6] = [
    [204, 170, 204],
    [204, 118, 203],
    [204, 33, 203],
    [204, 204, 170],
    [203, 204, 118],
    [203, 204, 33],
];

/// The contrast Encore writes them at.
const SUBTITLE_SPARE_CONTRAST: u8 = 7;

/// The colours of a colour set file as contrasts, and its flags: what a menu's and a timeline's set (M6.1329) are
/// written as and read from, each in its own places.
struct FileColors {
    /// Colours 1 to 15: red, green, blue and a contrast (0 to 15). Colour 0 is written but not read.
    colors: [([u8; 3], u8); 15],
    /// `SyncColorGroup1` and `2` (a menu's "use the selected colours when activated").
    sync: [bool; 2],
    /// `AutoAntiAlias1` to `3`.
    auto_anti_alias: [bool; 3],
}

impl FileColors {
    /// No colours, no flags.
    fn new() -> Self {
        Self {
            colors: [([0; 3], 0); 15],
            sync: [false; 2],
            auto_anti_alias: [false; 3],
        }
    }

    /// Colour `n` (1 to 15).
    fn color(&self, n: usize) -> ([u8; 3], u8) {
        self.colors
            .get(n.wrapping_sub(1))
            .copied()
            .unwrap_or_default()
    }

    /// Colours 1 to 15 from `colors`, in order (as many as it has).
    fn with_colors(mut self, colors: impl IntoIterator<Item = ([u8; 3], u8)>) -> Self {
        for (slot, color) in self.colors.iter_mut().zip(colors) {
            *slot = color;
        }
        self
    }
}

/// `set` as Encore writes a colour set file, with `name` as its `Name` (Encore writes the name of the set chosen in
/// its dialog, empty for Automatic, and does not read it back: the file's name names the imported set). The bytes are
/// Encore's: LF line ends, one element a line, the keys in Encore's order (sorted as text), the file in ASCII (a
/// character of the name outside it as a character reference).
pub fn encore_color_set_file(set: &ColorSet, name: &str) -> String {
    let normal = set.normal_colors();
    let [first, second, _] = set.groups;
    // Colours 1 to 15 in Encore's order: normal 1-3, group 1 selected 1-3 and activated 1-3, group 2 the same.
    let mut colors: Vec<([u8; 3], u8)> = normal
        .iter()
        .map(|color| (color.color, color.opacity))
        .collect();
    for group in [first, second] {
        colors.extend((1..=3).map(|n| group.selected_color(n)));
        colors.extend((1..=3).map(|n| group.activated_color(n)));
    }
    let mut file = FileColors::new().with_colors(
        colors
            .into_iter()
            .map(|(color, opacity)| (color, opacity_to_contrast(opacity))),
    );
    file.sync = [first.same_activated, second.same_activated];
    // Colour 0: white at contrast 0.
    file_text(([255, 255, 255], 0), &file, name)
}

/// A timeline's or a slideshow's subtitle colour set `set` as Encore writes it from its Timeline Color Set dialog
/// (M6.1329, docs/formats/encore-color-set.md), with `name` as its `Name`: the same file as a menu's, with colour 0
/// black, groups 1 to 3 (fill, stroke and anti-alias) at colours 1 to 3, 10 to 12 and 13 to 15, and colours 4 to 9 at
/// Encore's values. A group whose anti-alias colour is made from its fill and stroke has its `AutoAntiAlias` flag set
/// (Encore's "Create Anti-alias color from Fill and Stroke", which makes the same colour) and the colour made written.
pub fn encore_subtitle_color_set_file(set: &SubtitleColorSet, name: &str) -> String {
    let contrast = |color: SubtitleColor| (color.rgb, opacity_to_contrast(color.opacity));
    let three =
        |group: &SubtitleGroup| [group.fill, group.stroke, group.antialias_color()].map(contrast);
    let [first, second, third] = &set.groups;
    let spare = SUBTITLE_SPARE_COLORS.map(|color| (color, SUBTITLE_SPARE_CONTRAST));
    let colors = three(first)
        .into_iter()
        .chain(spare)
        .chain(three(second))
        .chain(three(third));
    let file = FileColors {
        auto_anti_alias: set.groups.map(|group| group.antialias.is_none()),
        ..FileColors::new().with_colors(colors)
    };
    file_text(([0, 0, 0], 0), &file, name)
}

/// The file Encore writes of colour 0 `zero` and `file`'s colours and flags, named `name`.
fn file_text(zero: ([u8; 3], u8), file: &FileColors, name: &str) -> String {
    let flag = |on: bool| if on { "<true/>" } else { "<false/>" }.to_owned();
    let mut keys: Vec<(String, String)> = Vec::new();
    for (n, auto) in (1..).zip(file.auto_anti_alias) {
        keys.push((format!("AutoAntiAlias{n}"), flag(auto)));
    }
    keys.push(("Color0".to_owned(), color_value(zero.0, zero.1)));
    for (n, (color, contrast)) in (1..).zip(&file.colors) {
        keys.push((format!("Color{n}"), color_value(*color, *contrast)));
    }
    keys.push((
        "Description".to_owned(),
        "<ustring>Description</ustring>".to_owned(),
    ));
    keys.push((
        "Name".to_owned(),
        format!("<string>{}</string>", escaped(name)),
    ));
    for (n, sync) in (1..).zip(file.sync) {
        keys.push((format!("SyncColorGroup{n}"), flag(sync)));
    }
    keys.sort_by(|a, b| a.0.cmp(&b.0));
    let mut inner = String::new();
    for (key, value) in &keys {
        push_pair(&mut inner, key, value);
    }
    let mut list = String::new();
    push_pair(
        &mut list,
        "ColorSet1",
        &format!("<prop.list>\n{inner}</prop.list>"),
    );
    push_pair(&mut list, "ColorSetCount", &int_value(1));
    push_pair(
        &mut list,
        "ID",
        &format!("<ustring>{ENCORE_COLOR_SET_ID}</ustring>"),
    );
    push_pair(&mut list, "Version", &int_value(VERSION));
    format!(
        "<?xml version='1.0'?>\n<prop.map version='4'>\n<prop.list>\n{list}</prop.list>\n</prop.map>\n"
    )
}

fn push_pair(out: &mut String, key: &str, value: &str) {
    out.push_str("<prop.pair>\n<key>");
    out.push_str(key);
    out.push_str("</key>\n");
    out.push_str(value);
    out.push_str("\n</prop.pair>\n");
}

fn int_value(value: u32) -> String {
    format!("<int type='unsigned' size='32'>{value}</int>")
}

fn color_value(color: [u8; 3], contrast: u8) -> String {
    let [red, green, blue] = color.map(u32::from);
    let mut pairs = String::new();
    push_pair(&mut pairs, "Blue", &int_value(blue));
    push_pair(&mut pairs, "Contrast", &int_value(u32::from(contrast)));
    push_pair(&mut pairs, "Green", &int_value(green));
    push_pair(&mut pairs, "Red", &int_value(red));
    format!("<prop.list>\n{pairs}</prop.list>")
}

/// `text` with XML's five characters escaped as Encore writes them, and any character outside ASCII (or a control
/// character) as a character reference.
fn escaped(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\'' => out.push_str("&apos;"),
            '"' => out.push_str("&quot;"),
            ' '..='~' => out.push(c),
            _ => out.push_str(&format!("&#{};", u32::from(c))),
        }
    }
    out
}

/// One element of the file: its name, its text (entities decoded) and its child elements.
#[derive(Debug, Default)]
struct Element {
    name: String,
    text: String,
    children: Vec<Element>,
}

/// The colours and flags of the set an Encore colour set file holds (of several, the last, as Encore takes it).
fn read_file_colors(text: &str) -> Result<FileColors, ColorSetFileError> {
    let root = parse_document(text)?;
    if root.name != "prop.map" {
        return Err(ColorSetFileError::NotAColorSet);
    }
    let list = root
        .children
        .iter()
        .find(|child| child.name == "prop.list")
        .ok_or(ColorSetFileError::NotAColorSet)?;
    let top = pairs(list);
    let id = value(&top, "ID").map(|element| element.text.trim());
    if id != Some(ENCORE_COLOR_SET_ID) {
        return Err(ColorSetFileError::NotAColorSet);
    }
    let set = top
        .iter()
        .filter_map(|(key, element)| {
            let n: u32 = key.strip_prefix("ColorSet")?.parse().ok()?;
            (element.name == "prop.list").then_some((n, *element))
        })
        .max_by_key(|(n, _)| *n)
        .map(|(_, element)| element)
        .ok_or(ColorSetFileError::NotAColorSet)?;
    let set = pairs(set);
    let mut file = FileColors::new();
    for (n, slot) in (1..).zip(file.colors.iter_mut()) {
        let key = format!("Color{n}");
        *slot = value(&set, &key)
            .and_then(color_of)
            .ok_or(ColorSetFileError::BadColor(key))?;
    }
    let flag = |key: String| value(&set, &key).is_some_and(|element| element.name == "true");
    file.sync = [1, 2].map(|n| flag(format!("SyncColorGroup{n}")));
    file.auto_anti_alias = [1, 2, 3].map(|n| flag(format!("AutoAntiAlias{n}")));
    Ok(file)
}

/// The colour set an Encore colour set file holds (of several, the last, as Encore takes it). Highlight group 3 is a
/// copy of group 1 (Encore's sets have two); colours 2 and 3 that are the tints DiscCraft makes up, and normal colours
/// 2 and 3 that are its defaults, are kept as not given.
pub fn read_encore_color_set(text: &str) -> Result<ColorSet, ColorSetFileError> {
    let file = read_file_colors(text)?;
    let color = |n: usize| {
        let (color, contrast) = file.color(n);
        (color, contrast_to_opacity(contrast))
    };
    let normal = |n: usize| {
        let (color, opacity) = color(n);
        NormalColor { color, opacity }
    };
    let [sync_first, sync_second] = file.sync;
    let group = |base: usize, same_activated: bool| {
        let (selected, selected_opacity) = color(base);
        let (activated, activated_opacity) = color(base + 3);
        let mut group = HighlightGroup {
            selected,
            activated,
            selected_opacity,
            activated_opacity,
            same_activated,
            more: None,
        };
        let more = [1, 2].map(|k| {
            let (selected, selected_opacity) = color(base + k);
            let (activated, activated_opacity) = color(base + 3 + k);
            GroupColor {
                selected,
                selected_opacity,
                activated,
                activated_opacity,
            }
        });
        if group.more_colors() != more {
            group.more = Some(more);
        }
        group
    };
    let first = group(4, sync_first);
    let second = group(10, sync_second);
    let normal_more = [normal(2), normal(3)];
    Ok(ColorSet {
        groups: [first, second, first],
        normal: normal(1),
        normal_more: (normal_more != DEFAULT_NORMAL_MORE).then_some(normal_more),
    })
}

/// The subtitle colour set of a timeline's colour set file, as Encore's Timeline Color Set dialog writes it (M6.1329;
/// a menu's file reads as one too, as Encore takes it): groups 1 to 3 from colours 1 to 3, 10 to 12 and 13 to 15. A
/// group's anti-alias colour is made from its fill and stroke (DiscCraft's "Create anti-alias color from fill and
/// stroke") when the file says so or the colour is the one made, and is the group's own otherwise.
pub fn read_encore_subtitle_color_set(text: &str) -> Result<SubtitleColorSet, ColorSetFileError> {
    let file = read_file_colors(text)?;
    let color = |n: usize| {
        let (rgb, contrast) = file.color(n);
        SubtitleColor {
            rgb,
            opacity: contrast_to_opacity(contrast),
        }
    };
    let group = |base: usize, auto: bool| {
        let mut group = SubtitleGroup {
            fill: color(base),
            stroke: color(base + 1),
            antialias: None,
        };
        let made = group.antialias_color();
        let (rgb, contrast) = file.color(base + 2);
        if !auto && (made.rgb != rgb || opacity_to_contrast(made.opacity) != contrast) {
            group.antialias = Some(color(base + 2));
        }
        group
    };
    let [first, second, third] = file.auto_anti_alias;
    Ok(SubtitleColorSet {
        groups: [group(1, first), group(10, second), group(13, third)],
    })
}

/// A colour's red, green, blue and contrast (0 to 15); `None` when one is missing or out of range.
fn color_of(element: &Element) -> Option<([u8; 3], u8)> {
    if element.name != "prop.list" {
        return None;
    }
    let fields = pairs(element);
    let channel = |key: &str| -> Option<u8> {
        let element = value(&fields, key)?;
        (element.name == "int")
            .then(|| element.text.trim().parse::<u8>().ok())
            .flatten()
    };
    let contrast = channel("Contrast").filter(|contrast| *contrast <= 15)?;
    Some((
        [channel("Red")?, channel("Green")?, channel("Blue")?],
        contrast,
    ))
}

/// The key and value of each `prop.pair` of a `prop.list` (others are passed over).
fn pairs(list: &Element) -> Vec<(&str, &Element)> {
    list.children
        .iter()
        .filter(|child| child.name == "prop.pair")
        .filter_map(|pair| {
            let key = pair.children.iter().find(|child| child.name == "key")?;
            let value = pair.children.iter().find(|child| child.name != "key")?;
            Some((key.text.trim(), value))
        })
        .collect()
}

fn value<'a>(pairs: &[(&str, &'a Element)], key: &str) -> Option<&'a Element> {
    pairs
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, element)| *element)
}

/// The root element of `text`.
fn parse_document(text: &str) -> Result<Element, ColorSetFileError> {
    let rest = skip_misc(text.trim_start_matches('\u{feff}'))?;
    let (root, rest) = parse_element(rest, 0)?;
    if !skip_misc(rest)?.is_empty() {
        return Err(ColorSetFileError::NotXml);
    }
    Ok(root)
}

/// `rest` after white space, the XML declaration, processing instructions, comments and a document type.
fn skip_misc(mut rest: &str) -> Result<&str, ColorSetFileError> {
    loop {
        rest = rest.trim_start();
        rest = if let Some(after) = rest.strip_prefix("<?") {
            after.split_once("?>").ok_or(ColorSetFileError::NotXml)?.1
        } else if let Some(after) = rest.strip_prefix("<!--") {
            after.split_once("-->").ok_or(ColorSetFileError::NotXml)?.1
        } else if let Some(after) = rest.strip_prefix("<!") {
            after.split_once('>').ok_or(ColorSetFileError::NotXml)?.1
        } else {
            return Ok(rest);
        };
    }
}

/// Where the `>` that ends a tag is in `tag` (after its `<`), past any quoted attribute value.
fn tag_end(tag: &str) -> Option<usize> {
    let mut quote = None;
    for (index, c) in tag.char_indices() {
        match (quote, c) {
            (None, '"' | '\'') => quote = Some(c),
            (Some(open), _) if c == open => quote = None,
            (None, '>') => return Some(index),
            _ => {}
        }
    }
    None
}

/// The element at the start of `rest` (which starts with `<`) and what follows it.
fn parse_element(rest: &str, depth: usize) -> Result<(Element, &str), ColorSetFileError> {
    if depth > MAX_DEPTH {
        return Err(ColorSetFileError::NotXml);
    }
    let rest = rest.strip_prefix('<').ok_or(ColorSetFileError::NotXml)?;
    let end = tag_end(rest).ok_or(ColorSetFileError::NotXml)?;
    let tag = rest.get(..end).ok_or(ColorSetFileError::NotXml)?;
    let mut rest = rest
        .get(end.saturating_add(1)..)
        .ok_or(ColorSetFileError::NotXml)?;
    let (tag, empty) = match tag.strip_suffix('/') {
        Some(tag) => (tag, true),
        None => (tag, false),
    };
    let name = tag.split(char::is_whitespace).next().unwrap_or_default();
    if name.is_empty() || name.starts_with(['/', '!', '?']) {
        return Err(ColorSetFileError::NotXml);
    }
    let mut element = Element {
        name: name.to_owned(),
        ..Element::default()
    };
    if empty {
        return Ok((element, rest));
    }
    loop {
        let open = rest.find('<').ok_or(ColorSetFileError::NotXml)?;
        let (chunk, after) = rest
            .split_at_checked(open)
            .ok_or(ColorSetFileError::NotXml)?;
        element.text.push_str(&decoded(chunk)?);
        rest = after;
        if let Some(after) = rest.strip_prefix("</") {
            let (close, after) = after.split_once('>').ok_or(ColorSetFileError::NotXml)?;
            if close.trim_end() != element.name {
                return Err(ColorSetFileError::NotXml);
            }
            return Ok((element, after));
        }
        if let Some(after) = rest.strip_prefix("<![CDATA[") {
            let (data, after) = after.split_once("]]>").ok_or(ColorSetFileError::NotXml)?;
            element.text.push_str(data);
            rest = after;
            continue;
        }
        if let Some(after) = rest.strip_prefix("<!--") {
            rest = after.split_once("-->").ok_or(ColorSetFileError::NotXml)?.1;
            continue;
        }
        if let Some(after) = rest.strip_prefix("<?") {
            rest = after.split_once("?>").ok_or(ColorSetFileError::NotXml)?.1;
            continue;
        }
        if element.children.len() >= MAX_CHILDREN {
            return Err(ColorSetFileError::NotXml);
        }
        let (child, after) = parse_element(rest, depth.saturating_add(1))?;
        element.children.push(child);
        rest = after;
    }
}

/// `text` with its entity and character references replaced.
fn decoded(text: &str) -> Result<String, ColorSetFileError> {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        let (before, after) = rest.split_at_checked(at).ok_or(ColorSetFileError::NotXml)?;
        out.push_str(before);
        let (entity, after) = after
            .get(1..)
            .and_then(|after| after.split_once(';'))
            .ok_or(ColorSetFileError::NotXml)?;
        let c = match entity {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "apos" => '\'',
            "quot" => '"',
            _ => {
                let code = if let Some(hex) = entity
                    .strip_prefix("#x")
                    .or_else(|| entity.strip_prefix("#X"))
                {
                    u32::from_str_radix(hex, 16).ok()
                } else {
                    entity
                        .strip_prefix('#')
                        .and_then(|digits| digits.parse().ok())
                };
                code.and_then(char::from_u32)
                    .ok_or(ColorSetFileError::NotXml)?
            }
        };
        out.push(c);
        rest = after;
    }
    out.push_str(rest);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> ColorSet {
        let mut first = HighlightGroup::new([106, 4, 4], [10, 200, 30]);
        first.selected_opacity = 47;
        first.more = Some([
            GroupColor {
                selected: [254, 255, 127],
                selected_opacity: 73,
                activated: [255, 127, 127],
                activated_opacity: 0,
            },
            GroupColor {
                selected: [1, 2, 3],
                selected_opacity: 100,
                activated: [4, 5, 6],
                activated_opacity: 7,
            },
        ]);
        let mut second = HighlightGroup::new([255, 0, 254], [0, 0, 255]);
        second.same_activated = true;
        second.activated = second.selected;
        ColorSet {
            groups: [first, second, first],
            normal: NormalColor {
                color: [17, 51, 86],
                opacity: 73,
            },
            normal_more: Some([
                NormalColor {
                    color: [63, 63, 63],
                    opacity: 0,
                },
                NormalColor {
                    color: [127, 127, 127],
                    opacity: 13,
                },
            ]),
        }
    }

    /// M6.1318: the file has Encore's layout: its header and end, the keys sorted as text (Color10 before Color2),
    /// colour 0 white at contrast 0, each colour's four fields, the name escaped as Encore escapes it, and the
    /// opacities as contrasts.
    #[test]
    fn a_set_is_written_as_encore_writes_it() {
        let file = encore_color_set_file(&sample(), "Mine & <set> 'q\"");
        assert!(file.starts_with(
            "<?xml version='1.0'?>\n<prop.map version='4'>\n<prop.list>\n<prop.pair>\n<key>ColorSet1</key>\n\
             <prop.list>\n<prop.pair>\n<key>AutoAntiAlias1</key>\n<false/>\n</prop.pair>\n"
        ));
        assert!(file.ends_with(
            "<prop.pair>\n<key>ColorSetCount</key>\n<int type='unsigned' size='32'>1</int>\n</prop.pair>\n\
             <prop.pair>\n<key>ID</key>\n<ustring>adobe_dvd_color_set</ustring>\n</prop.pair>\n\
             <prop.pair>\n<key>Version</key>\n<int type='unsigned' size='32'>2</int>\n</prop.pair>\n\
             </prop.list>\n</prop.map>\n"
        ));
        assert!(file.contains(
            "<key>Color0</key>\n<prop.list>\n<prop.pair>\n<key>Blue</key>\n<int type='unsigned' size='32'>255</int>\n\
             </prop.pair>\n<prop.pair>\n<key>Contrast</key>\n<int type='unsigned' size='32'>0</int>\n</prop.pair>\n\
             <prop.pair>\n<key>Green</key>\n<int type='unsigned' size='32'>255</int>\n</prop.pair>\n<prop.pair>\n\
             <key>Red</key>\n<int type='unsigned' size='32'>255</int>\n</prop.pair>\n</prop.list>\n</prop.pair>\n\
             <prop.pair>\n<key>Color1</key>\n<prop.list>\n<prop.pair>\n<key>Blue</key>\n\
             <int type='unsigned' size='32'>86</int>\n</prop.pair>\n<prop.pair>\n<key>Contrast</key>\n\
             <int type='unsigned' size='32'>11</int>\n"
        ));
        assert!(file.contains(
            "<key>Name</key>\n<string>Mine &amp; &lt;set&gt; &apos;q&quot;</string>\n</prop.pair>\n<prop.pair>\n\
             <key>SyncColorGroup1</key>\n<false/>\n</prop.pair>\n<prop.pair>\n<key>SyncColorGroup2</key>\n<true/>\n"
        ));
        let keys: Vec<&str> = file
            .lines()
            .filter_map(|line| line.strip_prefix("<key>Color")?.strip_suffix("</key>"))
            .filter(|n| n.chars().all(|c| c.is_ascii_digit()))
            .collect();
        assert_eq!(
            keys,
            [
                "0", "1", "10", "11", "12", "13", "14", "15", "2", "3", "4", "5", "6", "7", "8",
                "9"
            ]
        );
        assert!(file.is_ascii() && !file.contains('\r'));
        assert!(encore_color_set_file(&sample(), "").contains("<string></string>"));
        assert!(encore_color_set_file(&sample(), "Été").contains("<string>&#201;t&#233;</string>"));
    }

    /// M6.1318: a set written and read back is the same (opacities at Encore's precision, fifteenths; group 3 a copy
    /// of group 1), and a set without its own colours 2 and 3 stays without them.
    #[test]
    fn a_set_reads_back_the_same() {
        let set = sample();
        let back = read_encore_color_set(&encore_color_set_file(&set, "x")).unwrap();
        assert_eq!(back, set);
        let plain = ColorSet {
            groups: [HighlightGroup::new([200, 10, 10], [10, 200, 10]); 3],
            normal: NormalColor::default(),
            normal_more: None,
        };
        assert_eq!(
            read_encore_color_set(&encore_color_set_file(&plain, "")),
            Ok(plain)
        );
        // An opacity between fifteenths comes back as the nearest.
        let mut half = plain;
        half.groups[0].selected_opacity = 50;
        let back = read_encore_color_set(&encore_color_set_file(&half, "")).unwrap();
        assert_eq!(back.groups[0].selected_opacity, 53);
        for contrast in 0..=15 {
            assert_eq!(opacity_to_contrast(contrast_to_opacity(contrast)), contrast);
        }
    }

    /// M6.1318: of two sets in one file the last is read (as Encore imports it); white space, comments, other
    /// entities and attributes in another order are read; a file of another kind, a missing colour, a channel above
    /// 255, a contrast above 15, broken XML and deep nesting are refused, without a panic.
    #[test]
    fn files_are_read_tolerantly_and_bad_ones_refused() {
        let red = encore_color_set_file(
            &ColorSet {
                groups: [HighlightGroup::new([255, 0, 0], [255, 0, 0]); 3],
                normal: NormalColor::default(),
                normal_more: None,
            },
            "",
        );
        let set_of = |file: &str| {
            let start = file.find("<key>ColorSet1</key>\n").unwrap();
            let end = file.find("<prop.pair>\n<key>ColorSetCount").unwrap();
            file[start..end].to_owned()
        };
        let green = encore_color_set_file(
            &ColorSet {
                groups: [HighlightGroup::new([0, 255, 0], [0, 255, 0]); 3],
                normal: NormalColor::default(),
                normal_more: None,
            },
            "",
        );
        let two = red.replacen(
            "<prop.pair>\n<key>ColorSetCount</key>\n<int type='unsigned' size='32'>1</int>",
            &format!(
                "<prop.pair>\n{}<prop.pair>\n<key>ColorSetCount</key>\n<int type='unsigned' size='32'>2</int>",
                set_of(&green).replacen("ColorSet1", "ColorSet2", 1)
            ),
            1,
        );
        assert_eq!(
            read_encore_color_set(&two).map(|set| set.groups[0].selected),
            Ok([0, 255, 0])
        );
        let loose = format!(
            "\u{feff}  <!-- made by hand -->\r\n{}",
            red.replace('\n', "\r\n  ")
                .replace("<key>Red</key>", "<key>&#82;ed</key>")
                .replace(
                    "<int type='unsigned' size='32'>",
                    "<int size=\"32\" type='unsigned'> "
                )
        );
        assert_eq!(
            read_encore_color_set(&loose).map(|set| set.groups[0].selected),
            Ok([255, 0, 0])
        );
        assert_eq!(
            read_encore_color_set(&red.replace(ENCORE_COLOR_SET_ID, "other")),
            Err(ColorSetFileError::NotAColorSet)
        );
        assert_eq!(
            read_encore_color_set(&red.replacen("<key>Color7</key>", "<key>Color77</key>", 1)),
            Err(ColorSetFileError::BadColor("Color7".to_owned()))
        );
        assert!(matches!(
            read_encore_color_set(&red.replace(">255</int>", ">256</int>")),
            Err(ColorSetFileError::BadColor(_))
        ));
        let contrast = "<key>Contrast</key>\n<int type='unsigned' size='32'>15</int>";
        assert!(matches!(
            read_encore_color_set(&red.replacen(
                contrast,
                "<key>Contrast</key>\n<int type='unsigned' size='32'>16</int>",
                1
            )),
            Err(ColorSetFileError::BadColor(_))
        ));
        for broken in [
            "",
            "{}",
            "<prop.map>",
            "<prop.map></prop.list>",
            "<a>&bogus;</a>",
            "<a>&#xD800;</a>",
            "<a b='>'",
            &red[..red.len() / 2],
        ] {
            assert_eq!(
                read_encore_color_set(broken),
                Err(ColorSetFileError::NotXml),
                "{broken}"
            );
        }
        let deep = format!("{}{}", "<a>".repeat(100_000), "</a>".repeat(100_000));
        assert_eq!(read_encore_color_set(&deep), Err(ColorSetFileError::NotXml));
        assert_eq!(
            read_encore_color_set("<prop.map version='4'><prop.list/></prop.map>"),
            Err(ColorSetFileError::NotAColorSet)
        );
        assert!(is_xml_color_set(&red) && is_xml_color_set("\u{feff} <x/>"));
        assert!(!is_xml_color_set(
            "{\"format\": \"disccraft-menu-color-set\"}"
        ));
    }

    /// Colour `n`'s red, green, blue and contrast in a file, as written.
    fn written(file: &str, n: usize) -> ([u8; 3], u8) {
        read_file_colors(file).unwrap().color(n)
    }

    /// M6.1329: a timeline's colour set is written as Encore's Timeline Color Set dialog writes it (Encore's export of
    /// its Timeline Default with group 1's fill at 53 %): colour 0 black at contrast 0, group 1 at colours 1 to 3, the
    /// six colours subtitles do not use at 4 to 9, groups 2 and 3 at 10 to 12 and 13 to 15, each a fill, a stroke and
    /// an anti-alias colour; no flag set.
    #[test]
    fn a_timeline_set_is_written_as_encore_writes_it() {
        let own = |rgb: [u8; 3]| Some(SubtitleColor { rgb, opacity: 100 });
        let mut set = SubtitleColorSet::default();
        set.groups[0].fill.opacity = 53;
        for (group, antialias) in
            set.groups
                .iter_mut()
                .zip([[125, 125, 96], [124, 108, 124], [106, 106, 125]])
        {
            group.antialias = own(antialias);
        }
        let file = encore_subtitle_color_set_file(&set, "TS1");
        assert!(file.contains(
            "<key>Color0</key>\n<prop.list>\n<prop.pair>\n<key>Blue</key>\n<int type='unsigned' size='32'>0</int>\n\
             </prop.pair>\n<prop.pair>\n<key>Contrast</key>\n<int type='unsigned' size='32'>0</int>\n</prop.pair>\n\
             <prop.pair>\n<key>Green</key>\n<int type='unsigned' size='32'>0</int>\n</prop.pair>\n<prop.pair>\n\
             <key>Red</key>\n<int type='unsigned' size='32'>0</int>\n</prop.pair>\n</prop.list>\n</prop.pair>\n"
        ));
        let colors: Vec<([u8; 3], u8)> = (1..=15).map(|n| written(&file, n)).collect();
        assert_eq!(
            colors,
            [
                ([234, 234, 176], 8),
                ([16, 16, 16], 15),
                ([125, 125, 96], 15),
                ([204, 170, 204], 7),
                ([204, 118, 203], 7),
                ([204, 33, 203], 7),
                ([204, 204, 170], 7),
                ([203, 204, 118], 7),
                ([203, 204, 33], 7),
                ([234, 199, 234], 15),
                ([16, 16, 16], 15),
                ([124, 108, 124], 15),
                ([196, 196, 233], 15),
                ([16, 16, 16], 15),
                ([106, 106, 125], 15),
            ]
        );
        assert!(file.contains("<key>Name</key>\n<string>TS1</string>\n"));
        assert!(!file.contains("<true/>"));
        assert!(file.is_ascii() && !file.contains('\r'));
        assert_eq!(file.len(), 7210, "the length of Encore's file");
        assert_eq!(read_encore_subtitle_color_set(&file), Ok(set));
        // Colours made from the fill and the stroke: the flags set, the colours made written, as Encore's dialog makes
        // them with its boxes ticked.
        let made = encore_subtitle_color_set_file(&SubtitleColorSet::default(), "Timeline Default");
        for n in 1..=3 {
            assert!(made.contains(&format!("<key>AutoAntiAlias{n}</key>\n<true/>\n")));
        }
        assert_eq!(
            [3, 12, 15].map(|n| written(&made, n)),
            [
                ([125, 125, 96], 15),
                ([125, 107, 125], 15),
                ([106, 106, 124], 15)
            ]
        );
        assert_eq!(
            read_encore_subtitle_color_set(&made),
            Ok(SubtitleColorSet::default())
        );
    }

    /// M6.1329: a timeline's set reads back the same: an anti-alias colour made from the fill and the stroke stays made
    /// (also when the file's flag says so), one of its own stays its own; opacities at Encore's precision. A menu's
    /// file reads as a timeline's too (as Encore takes it), and a bad one is refused.
    #[test]
    fn a_timeline_set_reads_back_the_same() {
        let made = SubtitleColorSet {
            groups: [
                SubtitleGroup {
                    fill: SubtitleColor {
                        rgb: [200, 0, 0],
                        opacity: 40,
                    },
                    stroke: SubtitleColor {
                        rgb: [0, 0, 100],
                        opacity: 100,
                    },
                    antialias: None,
                },
                SubtitleColorSet::default().groups[1],
                SubtitleGroup {
                    antialias: Some(SubtitleColor {
                        rgb: [1, 2, 3],
                        opacity: 0,
                    }),
                    ..SubtitleColorSet::default().groups[2]
                },
            ],
        };
        let file = encore_subtitle_color_set_file(&made, "");
        assert_eq!(written(&file, 3), ([100, 0, 50], 11));
        assert_eq!(read_encore_subtitle_color_set(&file), Ok(made));
        // The flag: made, whatever colour the file has.
        let flagged = file.replacen(
            "<key>AutoAntiAlias3</key>\n<false/>",
            "<key>AutoAntiAlias3</key>\n<true/>",
            1,
        );
        let back = read_encore_subtitle_color_set(&flagged).unwrap();
        assert_eq!(back.groups[2].antialias, None);
        let menu = encore_color_set_file(&sample(), "");
        let back = read_encore_subtitle_color_set(&menu).unwrap();
        assert_eq!(back.groups[0].fill.rgb, [17, 51, 86]);
        assert_eq!(
            read_encore_subtitle_color_set(&file.replace(ENCORE_COLOR_SET_ID, "other")),
            Err(ColorSetFileError::NotAColorSet)
        );
        assert_eq!(
            read_encore_subtitle_color_set("<a>"),
            Err(ColorSetFileError::NotXml)
        );
    }

    /// M6.1363: a color set file comes from outside: damaged in any way it is read as one, whose file reads as the same
    /// colours, or refused, soon.
    #[test]
    fn hostile_color_set_files_are_read_or_refused() {
        use disccraft_test_support::hostile::for_each_text_damage;
        let read = |bytes: &[u8]| {
            let text = String::from_utf8_lossy(bytes);
            let _ = is_xml_color_set(&text);
            if let Ok(set) = read_encore_color_set(&text) {
                // (The activated colours of a group with the selected ones are written as those.)
                let file = encore_color_set_file(&set, "a");
                let again =
                    read_encore_color_set(&file).map(|set| encore_color_set_file(&set, "a"));
                assert_eq!(again, Ok(file));
            }
            if let Ok(set) = read_encore_subtitle_color_set(&text) {
                let _ = encore_subtitle_color_set_file(&set, "a");
            }
        };
        for_each_text_damage(
            &encore_color_set_file(&sample(), "Trip"),
            20_000,
            |_, bytes| {
                read(bytes);
            },
        );
    }
}
