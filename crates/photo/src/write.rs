//! Writing a layered PSD for editing a menu in PhotoCraft (or any PSD editor), like Encore's "Edit Menu in
//! Photoshop". The document is built with PhotoCraft's document model and saved by PhotoCraft's PSD writer.

use std::path::Path;

use photocraft_doc::text::{
    AntiAlias, Caps, CharStyle, FontBaseline, Orientation, ParagraphRun, ParagraphStyle, TextAlign,
    TextRun, TextShape,
};
use photocraft_doc::{
    BlendMode, Color, ColorMode, Document, Effect, FxCommon, Layer, LayerContent, LayerMask,
    PixelFormat, Rect, SampleType, Size, Surface, TextLayer,
};
use photocraft_geom::Affine;

use crate::{Image8, MAX_DIMENSION, PhotoError};

/// One layer of a PSD written by [`write_layered_psd`].
#[derive(Debug, Clone, PartialEq)]
pub enum PsdLayer {
    /// Pixels covering the whole canvas: straight-alpha RGBA, `width * height * 4` bytes.
    Raster {
        /// Layer name.
        name: String,
        /// The pixels.
        rgba: Vec<u8>,
        /// Whether the layer is shown.
        visible: bool,
    },
    /// An editable type layer (M6.398, as Encore writes a menu's texts): Photoshop shows `rgba` (straight-alpha RGBA
    /// of the whole canvas, `width * height * 4` bytes: the text as DiscCraft draws it) until the text is edited,
    /// then sets [`PsdText`] itself.
    Text {
        /// Layer name.
        name: String,
        /// The pixels the layer shows.
        rgba: Vec<u8>,
        /// Whether the layer is shown.
        visible: bool,
        /// The text and how it is set.
        text: Box<PsdText>,
    },
    /// M6.1324: the document's Background (only as its bottom layer): pixels covering the whole canvas, straight-alpha
    /// RGBA, `width * height * 4` bytes, written as Photoshop keeps a Background, without a transparency channel and
    /// with its transparency and position locked.
    Background {
        /// The pixels.
        rgba: Vec<u8>,
    },
    /// A group of layers, bottom to top.
    Group {
        /// Group name.
        name: String,
        /// Its PSD layer id (`lyid`), which Photoshop keeps while the group is edited or renamed and gives a copy
        /// anew (M10.49: a button set's, so the menu knows the set again); `None` lets the writer choose.
        id: Option<u32>,
        /// The layers in the group, bottom to top.
        children: Vec<PsdLayer>,
    },
}

/// The text of a type layer ([`PsdLayer::Text`]) and how it is set (Photoshop's Character and Paragraph panels).
#[derive(Debug, Clone, PartialEq)]
pub struct PsdText {
    /// The text; a line break starts a new paragraph.
    pub text: String,
    /// Its character formatting.
    pub style: PsdCharStyle,
    /// Parts of the text set otherwise: byte ranges of `text` (in order, not overlapping) and their formatting.
    pub runs: Vec<(std::ops::Range<usize>, PsdCharStyle)>,
    /// How its lines line up.
    pub align: PsdTextAlign,
    /// Vertical type: columns from the top, the first on the right.
    pub vertical: bool,
    /// A paragraph text's box in text space (left, top, width, height); `None`: point text.
    pub area: Option<[f32; 4]>,
    /// From text space to the canvas (`a, b, c, d, e, f`: x' = a x + c y + e, y' = b x + d y + f). Text space has
    /// its origin on the first baseline at the alignment's anchor (point text: the left end, the middle or the
    /// right end of the line; a vertical text's: the top, middle or bottom of its first column, on its centre).
    pub transform: [f64; 6],
    /// How its edges are smoothed.
    pub antialias: PsdAntialias,
    /// A drop shadow (Photoshop's layer style).
    pub shadow: Option<PsdShadow>,
}

/// Character formatting of a [`PsdText`].
#[derive(Debug, Clone, PartialEq)]
pub struct PsdCharStyle {
    /// Font family.
    pub family: String,
    /// The family's style ("Bold"); `None`: the regular one.
    pub style: Option<String>,
    /// The face's PostScript name ("Arial-BoldMT"), by which Photoshop finds it; `None`: from the family.
    pub postscript: Option<String>,
    /// Size in pixels (points: the PSD is 72 dpi).
    pub size: f32,
    /// Colour.
    pub color: [u8; 3],
    /// Faux bold.
    pub faux_bold: bool,
    /// Faux italic.
    pub faux_italic: bool,
    /// Underline.
    pub underline: bool,
    /// Strikethrough.
    pub strikethrough: bool,
    /// All caps / small caps.
    pub caps: PsdCaps,
    /// Superscript / subscript.
    pub script: PsdScript,
    /// Tracking in 1/1000 em.
    pub tracking: f32,
    /// Baseline shift in pixels, positive up.
    pub baseline_shift: f32,
}

/// Capitals of a [`PsdCharStyle`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PsdCaps {
    /// As typed.
    #[default]
    Normal,
    /// All capitals.
    All,
    /// Small capitals.
    Small,
}

/// Superscript / subscript of a [`PsdCharStyle`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PsdScript {
    /// On the baseline.
    #[default]
    Normal,
    /// Smaller and raised.
    Superscript,
    /// Smaller and lowered.
    Subscript,
}

/// Line alignment of a [`PsdText`] (a vertical text's: top, middle, bottom).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PsdTextAlign {
    /// Left (top).
    #[default]
    Left,
    /// Centred.
    Center,
    /// Right (bottom).
    Right,
    /// Justified, the last line left.
    Justify,
}

/// Anti-aliasing of a [`PsdText`] (Photoshop's).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PsdAntialias {
    /// None.
    None,
    /// Sharp.
    Sharp,
    /// Crisp.
    #[default]
    Crisp,
    /// Strong.
    Strong,
    /// Smooth.
    Smooth,
}

/// A drop shadow (Photoshop's layer style).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PsdShadow {
    /// Colour.
    pub color: [u8; 3],
    /// Opacity, 0 to 1.
    pub opacity: f32,
    /// Where the light comes from, degrees counter-clockwise from the right.
    pub angle: f32,
    /// Distance in pixels.
    pub distance: f32,
    /// Size (blur) in pixels.
    pub size: f32,
    /// Spread, 0 to 1.
    pub spread: f32,
}

/// Write `layers` (bottom to top) as an 8-bit RGB PSD of `width` x `height`.
///
/// # Errors
///
/// Returns an error for a size out of range, a raster layer whose bytes do not match the canvas, or a failure to
/// encode or write the file.
pub fn write_layered_psd(
    path: &Path,
    width: u32,
    height: u32,
    layers: &[PsdLayer],
) -> Result<(), PhotoError> {
    if width == 0 || height == 0 || width > MAX_DIMENSION || height > MAX_DIMENSION {
        return Err(PhotoError::Invalid(format!(
            "canvas size {width}x{height} out of range"
        )));
    }
    let name = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("menu");
    let mut doc = Document::new(name, Size { width, height }, ColorMode::Rgb, SampleType::U8);
    let format = doc.pixel_format();
    let canvas = doc.bounds();
    let expected = usize::try_from(width)
        .ok()
        .zip(usize::try_from(height).ok())
        .and_then(|(w, h)| w.checked_mul(h))
        .and_then(|area| area.checked_mul(4))
        .ok_or_else(|| PhotoError::Invalid("canvas too large".to_string()))?;
    doc.layers = layers
        .iter()
        .map(|layer| build_layer(layer, format, canvas, expected))
        .collect::<Result<_, _>>()?;
    save(&doc, path)
}

/// M6.1324: writes `rgba` (straight-alpha RGBA, `width * height * 4` bytes) to `path` as a flat PSD: its one layer the
/// document's Background (written without a transparency channel, as Photoshop keeps a flat picture), which Encore's
/// Library lists as a background (`LibraryFileKind::Background`).
///
/// # Errors
///
/// As [`write_layered_psd`].
pub fn write_flat_psd(path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result<(), PhotoError> {
    let background = PsdLayer::Background {
        rgba: rgba.to_vec(),
    };
    write_layered_psd(path, width, height, &[background])
}

/// A document of one layer, `image` (M6.797: a picture read by [`crate::own_still`], kept as the others are).
pub(crate) fn one_layer(name: &str, image: Image8) -> Result<Document, PhotoError> {
    let (width, height) = (image.width, image.height);
    if width == 0 || height == 0 || width > MAX_DIMENSION || height > MAX_DIMENSION {
        return Err(PhotoError::Invalid(format!(
            "canvas size {width}x{height} out of range"
        )));
    }
    let mut doc = Document::new(name, Size { width, height }, ColorMode::Rgb, SampleType::U8);
    let layer = PsdLayer::Raster {
        name: name.to_owned(),
        visible: true,
        rgba: image.rgba,
    };
    // At most 8192 x 8192 pixels.
    let expected = (width as usize) * (height as usize) * 4;
    let layer = build_layer(&layer, doc.pixel_format(), doc.bounds(), expected)?;
    doc.layers = std::iter::once(layer).collect();
    Ok(doc)
}

/// The masked group of a PSD written by [`write_masked_psd`].
#[derive(Debug, Clone, Copy)]
pub struct MaskedGroup<'a> {
    /// Group name.
    pub name: &'a str,
    /// One byte a canvas pixel (row by row): 0 hides what the group draws there, 255 shows it.
    pub mask: &'a [u8],
    /// The layers in the group, bottom to top.
    pub children: &'a [PsdLayer],
}

/// Write an 8-bit RGB PSD of `width` x `height` at `dpi` (its print size: `width / dpi` inches) holding `group`
/// under its layer mask and `over` (bottom to top) above it (M6.506: a disc label, its artwork in the group under
/// the ring of the disc's printable face, so that nothing is printed on the hole or past the edge, and its guides
/// over it). A type layer's size is in points (pixels times 72 / `dpi`), as PhotoCraft and Photoshop set type.
///
/// # Errors
///
/// As [`write_layered_psd`], and for a mask that is not one byte a pixel or a resolution that is not positive.
pub fn write_masked_psd(
    path: &Path,
    (width, height): (u32, u32),
    dpi: f32,
    group: MaskedGroup<'_>,
    over: &[PsdLayer],
) -> Result<(), PhotoError> {
    if width == 0 || height == 0 || width > MAX_DIMENSION || height > MAX_DIMENSION {
        return Err(PhotoError::Invalid(format!(
            "canvas size {width}x{height} out of range"
        )));
    }
    if !(dpi.is_finite() && dpi > 0.0) {
        return Err(PhotoError::Invalid(format!(
            "resolution {dpi} out of range"
        )));
    }
    let name = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("label");
    let mut doc = Document::new(name, Size { width, height }, ColorMode::Rgb, SampleType::U8);
    doc.resolution_dpi = dpi;
    let format = doc.pixel_format();
    let canvas = doc.bounds();
    let expected = canvas_bytes(width, height)?;
    if group.mask.len() != expected / 4 {
        return Err(PhotoError::Invalid(format!(
            "mask of {} bytes for a {}-pixel canvas",
            group.mask.len(),
            expected / 4
        )));
    }
    let children = group
        .children
        .iter()
        .map(|layer| build_layer(layer, format, canvas, expected))
        .collect::<Result<Vec<_>, _>>()?;
    let mut masked = Layer::group(group.name.to_owned(), children);
    let mut mask = LayerMask::hide_all();
    mask.surface
        .try_write_interleaved(canvas, group.mask)
        .map_err(|error| PhotoError::Invalid(format!("mask: {error:?}")))?;
    masked.mask = Some(mask);
    let mut layers = vec![masked];
    for layer in over {
        layers.push(build_layer(layer, format, canvas, expected)?);
    }
    doc.layers = layers.into_iter().collect();
    save(&doc, path)
}

/// What is laid over one page of a menu's own PSD when the menu is written out again (M6.399): the PSD keeps its
/// layers, and what was added to the page since goes over them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PsdAdditions {
    /// The page: 0 the document's top level (the first page), n the n-th `(#)` group (1 for the lowest). A page the
    /// document has no group for (M6.401: a page added to the menu since) becomes a new `(#)` group over the others.
    pub page: usize,
    /// The page's name, for the `(#)` group made when the document has none for it ("ページ 2" as Encore names the
    /// pages it adds, in the display language; empty: "Page n").
    pub name: String,
    /// Layers laid over the page, bottom to top.
    pub layers: Vec<PsdLayer>,
    /// The page's buttons, bottom to top.
    pub buttons: Vec<PsdButtonAddition>,
    /// The page's button sets to leave out of the document (M6.1254: their buttons were deleted, and Encore's Delete
    /// takes a button's set out of the menu's PSD).
    pub removed: Vec<PsdRemovedSet>,
    /// The page's button sets that are written as plain groups (M6.1259: their buttons were converted to objects, and
    /// Encore's Convert to Object leaves the set in the menu's PSD a group without its `(+)`, its `(=n)` layers shown;
    /// docs/encore-behavior.md 9.43), each where its button had it (M6.1263, 9.48).
    pub objects: Vec<PsdObjectSet>,
    /// The document's layers shown or hidden otherwise than it has them (M6.1261: their eyes were set in the Layers
    /// panel, and Encore writes the eyes into the menu's PSD), by their layer ids, anywhere in the document.
    pub eyes: Vec<crate::LayerEye>,
    /// M6.1702: the document's layers locked or unlocked otherwise than it has them (their locks were clicked in the
    /// Layers panel, and Encore writes the locks into the menu's PSD: all of Photoshop's locks, or none), by their layer
    /// ids, anywhere in the document. Every page of a menu has the same; the first page's that has any are taken.
    pub locks: Vec<crate::LayerLock>,
    /// The document's layers moved and stretched elsewhere than it has them (M6.1331: with the Direct Selection tool,
    /// whose moves Encore writes into the menu's PSD), by their layer ids, anywhere in the document. Every page of a
    /// menu has the same; the first page's that has any are taken.
    pub places: Vec<crate::LayerPlace>,
    /// The document's layers made button sets (M6.1523: Encore's Convert to Button on a layer writes the set into the
    /// menu's PSD), by their layer ids, anywhere in the document. Every page of a menu has the same; the first page's
    /// that has any are taken.
    pub sets: Vec<crate::LayerSet>,
    /// The document's layers made replacement layers (M6.1524: Encore's Convert to Replacement Layer on a layer puts
    /// `(!)` in front of its name in the menu's PSD), by their layer ids, anywhere in the document: each that is no
    /// group and whose name has none yet. Every page of a menu has the same; the first page's that has any are taken.
    pub replacements: Vec<u32>,
}

/// A button set of the document named when it is written again ([`PsdAdditions::removed`],
/// [`PsdAdditions::objects`]): by its PSD layer id when it has one, else by its name after the `(+)`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PsdRemovedSet {
    /// Its PSD layer id.
    pub id: Option<u32>,
    /// Its name after the `(+)`, for a set without an id.
    pub name: String,
}

/// A button set of the document written as a plain group ([`PsdAdditions::objects`], M6.1259), where its button had
/// it when it was converted.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PsdObjectSet {
    /// The set.
    pub set: PsdRemovedSet,
    /// Where its layers go when its button was moved, resized, mirrored or turned before it was converted (M6.1263:
    /// Encore's object stays where the button was, docs/encore-behavior.md 9.48), as [`PsdButtonAddition::place`];
    /// `None`: where the PSD has them.
    pub place: Option<SetPlace>,
    /// M6.1330: the picture its video frame keeps (Encore's object keeps the picture its frame showed), painted into
    /// its `(%)` layer before the layers are placed; `None`: the layer as it is.
    pub frame_picture: Option<PsdFramePicture>,
}

/// M6.1330: the picture painted into the video frame (`(%)` layer) of a set written as a plain group
/// ([`PsdObjectSet::frame_picture`]): the layer's pixels become these.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PsdFramePicture {
    /// Where it goes in the document (x, y, width, height): the frame layer's box.
    pub bounds: [u32; 4],
    /// Its RGBA pixels, of the box's size.
    pub rgba: Vec<u8>,
}

/// The name of the `(#)` group of a page named `name` ("ページ 1" for the second page, as Encore names the pages it
/// adds; the caller gives the name in the display language, M6.433).
pub fn page_group_name(name: &str) -> String {
    format!("(#) {}", name.trim())
}

/// A button of [`PsdAdditions`]: when the PSD has its button set (by its layer id, else its name), `into` goes into
/// that set; else the whole `set` is laid over the page.
#[derive(Debug, Clone, PartialEq)]
pub struct PsdButtonAddition {
    /// The PSD layer id of its set.
    pub id: Option<u32>,
    /// Its set's name after the `(+)` (empty: found by its id only).
    pub name: String,
    /// Layers laid at the top of its set when the PSD has the set (its text added since).
    pub into: Vec<PsdLayer>,
    /// The whole set, for a button the PSD has no set for.
    pub set: PsdLayer,
    /// Where the set's layers go when the button was moved or resized since (M6.589); `None`: where the PSD has them.
    pub place: Option<SetPlace>,
}

/// Where a button set's layers go (M6.589), on the document's canvas, in its pixels, as Encore moves a button set's
/// layers with its button (they stayed where the PSD had them, and the button went back there when the edited PSD
/// was read again): the map each of its canvas points takes, `[a, b, c, d, e, f]` taking (x, y) to
/// (a x + c y + e, b x + d y + f). M6.592: a map that turns or mirrors them too (the button turned in DiscCraft).
/// Its video frame (its first `(%)` layer) takes `frame` (it can be moved on its own); without it, the set's.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SetPlace {
    /// The map of the set's layers.
    pub set: [f64; 6],
    /// The map of its video frame.
    pub frame: Option<[f64; 6]>,
}

impl SetPlace {
    /// The set drawn over `from` (x, y, width, height) moved and scaled to cover `to`, its video frame from
    /// `frame.0` to `frame.1`; `None` when a box is empty or not finite.
    #[must_use]
    pub fn boxes(
        from: [f64; 4],
        to: [f64; 4],
        frame: Option<([f64; 4], [f64; 4])>,
    ) -> Option<Self> {
        Some(Self {
            set: box_map(from, to)?.m,
            frame: match frame {
                Some((from, to)) => Some(box_map(from, to)?.m),
                None => None,
            },
        })
    }
}

/// `m` as a map, when every number of it is finite and it does not flatten the plane.
fn finite_map(m: [f64; 6]) -> Option<Affine> {
    let map = Affine { m };
    (m.iter().all(|value| value.is_finite()) && map.determinant().abs() > 1e-9).then_some(map)
}

/// The map of canvas points over `from` onto `to` (scale, then move); `None` when the boxes are empty or not finite.
pub(crate) fn box_map(from: [f64; 4], to: [f64; 4]) -> Option<Affine> {
    let [fx, fy, fw, fh] = from;
    let [tx, ty, tw, th] = to;
    if fw <= 0.0 || fh <= 0.0 || tw <= 0.0 || th <= 0.0 {
        return None;
    }
    let (sx, sy) = (tw / fw, th / fh);
    let map = Affine {
        m: [sx, 0.0, 0.0, sy, tx - fx * sx, ty - fy * sy],
    };
    map.m.iter().all(|value| value.is_finite()).then_some(map)
}

/// Whether `map` leaves every point within a hundredth of a pixel of where it is.
fn is_identity(map: &Affine) -> bool {
    let [a, b, c, d, e, f] = map.m;
    (a - 1.0).abs() < 1e-6
        && b.abs() < 1e-6
        && c.abs() < 1e-6
        && (d - 1.0).abs() < 1e-6
        && e.abs() < 0.01
        && f.abs() < 0.01
}

/// The whole pixels `map` moves by, when it only moves (no scale) by whole pixels.
fn whole_move(map: &Affine) -> Option<(i32, i32)> {
    let [a, b, c, d, e, f] = map.m;
    let unscaled = (a - 1.0).abs() < 1e-9 && b == 0.0 && c == 0.0 && (d - 1.0).abs() < 1e-9;
    let whole = |value: f64| {
        let rounded = value.round();
        // Rounded and bounded by the document's size; `as` is exact there.
        ((value - rounded).abs() < 1e-6 && rounded.abs() < f64::from(i32::MAX))
            .then_some(rounded as i32)
    };
    if !unscaled {
        return None;
    }
    Some((whole(e)?, whole(f)?))
}

/// Moves the layers of a button set (`children`, the set's own) by `place` (M6.589).
fn place_set(children: &mut [Layer], place: &SetPlace) -> Result<(), PhotoError> {
    let Some(set) = finite_map(place.set) else {
        return Ok(());
    };
    let frame = place.frame.and_then(finite_map);
    let mut frame_left = true;
    place_layers(children, &set, frame.as_ref(), &mut frame_left)
}

/// [`place_set`] for `layers`: the first `(%)` layer (`frame_left` until it is met) by `frame`, the rest by `set`.
fn place_layers(
    layers: &mut [Layer],
    set: &Affine,
    frame: Option<&Affine>,
    frame_left: &mut bool,
) -> Result<(), PhotoError> {
    for layer in layers {
        if *frame_left && crate::is_thumbnail_name(&layer.name) {
            *frame_left = false;
            place_layer(layer, frame.unwrap_or(set))?;
            continue;
        }
        if let LayerContent::Group(group) = &mut layer.content {
            place_layers(&mut group.children, set, frame, frame_left)?;
            place_extras(layer, set)?;
        } else {
            place_layer(layer, set)?;
        }
    }
    Ok(())
}

/// Moves and scales one layer (a group with all it holds) by `map`, as PhotoCraft's Free Transform does: pixels
/// resampled, type and smart objects by their transform, shapes and vector masks by their paths, linked masks with
/// the layer.
pub(crate) fn place_layer(layer: &mut Layer, map: &Affine) -> Result<(), PhotoError> {
    if is_identity(map) {
        return Ok(());
    }
    match &mut layer.content {
        LayerContent::Group(group) => {
            for child in &mut group.children {
                place_layer(child, map)?;
            }
        }
        LayerContent::Raster(surface) => *surface = warp(surface, map)?,
        LayerContent::Text(text) => {
            text.transform = map.mul(&text.transform);
            if let Some(cache) = &mut text.cache {
                *cache = warp(cache, map)?;
            }
            // PhotoCraft's PSD writer keeps a type layer's own block as it is: its transform moves here.
            text.psd_raw = text
                .psd_raw
                .as_deref()
                .and_then(|raw| {
                    let mut block = photocraft_text::psd::parse_tysh(raw)?;
                    block.transform = map.mul(&block.transform);
                    photocraft_text::psd::write_tysh(&block)
                })
                .map(std::sync::Arc::new);
        }
        LayerContent::Shape(shape) => {
            shape.path = shape.path.transform(map);
            // The path is the shape now (a live rectangle's own numbers would put it back).
            shape.live = None;
            if let Some(cache) = &mut shape.cache {
                *cache = warp(cache, map)?;
            }
        }
        LayerContent::Smart(smart) => {
            match smart.perspective {
                None => smart.transform = map.mul(&smart.transform),
                Some(_) => {
                    // A distorted placement is a projective map: moved by `map` from the left.
                    let [a, b, c, d, e, f] = map.m;
                    let to = [a, c, e, b, d, f, 0.0, 0.0, 1.0];
                    smart.perspective = smart.perspective.map(|h| multiply3(&to, &h));
                }
            }
            if let Some(cache) = &mut smart.cache {
                *cache = warp(cache, map)?;
            }
            if let Some(mask) = &mut smart.filter_mask {
                mask.surface = warp_mask(&mask.surface, map)?;
            }
        }
        LayerContent::Fill(_) | LayerContent::Adjustment(_) => {}
    }
    place_extras(layer, map)
}

/// What moves with any layer: its linked masks, its frame, and a fill's cached picture (dropped: the fill draws
/// itself again from its model, as PhotoCraft's Free Transform does).
fn place_extras(layer: &mut Layer, map: &Affine) -> Result<(), PhotoError> {
    if is_identity(map) {
        return Ok(());
    }
    layer.fill_cache = None;
    if let Some(mask) = layer.mask.as_mut()
        && mask.linked
    {
        mask.surface = warp_mask(&mask.surface, map)?;
    }
    if let Some(mask) = layer.vector_mask.as_mut()
        && mask.linked
    {
        mask.path = mask.path.transform(map);
    }
    if let Some(frame) = &mut layer.frame {
        frame.transform = map.mul(&frame.transform);
        if !frame.valid() {
            layer.frame = None;
        }
    }
    Ok(())
}

/// `a · b` of two row-major 3 x 3 matrices.
fn multiply3(a: &[f64; 9], b: &[f64; 9]) -> [f64; 9] {
    let mut out = [0.0; 9];
    for row in 0..3 {
        for col in 0..3 {
            out[row * 3 + col] = (0..3).map(|k| a[row * 3 + k] * b[k * 3 + col]).sum();
        }
    }
    out
}

/// `map` as the row-major projective matrix of PhotoCraft's warp.
fn homography(map: &Affine) -> photocraft_algo::transform::Homography {
    let [a, b, c, d, e, f] = map.m;
    photocraft_algo::transform::Homography([a, c, e, b, d, f, 0.0, 0.0, 1.0])
}

/// `surface` moved by `map`: by whole pixels as it is, else resampled (PhotoCraft's bicubic, as its Free Transform).
fn warp(surface: &Surface, map: &Affine) -> Result<Surface, PhotoError> {
    if let Some((dx, dy)) = whole_move(map) {
        return Ok(photocraft_algo::resample::translate_surface(
            surface, dx, dy,
        ));
    }
    let content = surface.content_bounds();
    if content.is_empty() {
        return Ok(surface.clone());
    }
    photocraft_algo::transform::warp_surface(
        surface,
        content,
        &homography(map),
        photocraft_algo::transform::Interp::Bicubic,
    )
    .map_err(|error| PhotoError::Invalid(format!("moving a layer: {error}")))
}

/// A mask (one grey channel whose outside reads as its default value) moved by `map`: its content warped with
/// alpha, then flattened back onto the default (as PhotoCraft transforms masks).
fn warp_mask(mask: &Surface, map: &Affine) -> Result<Surface, PhotoError> {
    if let Some((dx, dy)) = whole_move(map) {
        return Ok(photocraft_algo::resample::translate_surface(mask, dx, dy));
    }
    let failed = |error: photocraft_raster::AllocationError| {
        PhotoError::Invalid(format!("moving a layer mask: {error}"))
    };
    let default = mask.default_pixel().first().copied().unwrap_or(0.0);
    let format = mask.format();
    let content = mask.content_bounds();
    let mut out = Surface::with_default(format, &[default]);
    if content.is_empty() {
        return Ok(out);
    }
    let values = mask.try_read_region(content).map_err(failed)?;
    let mut lifted = Surface::new(PixelFormat::new(format.mode, format.sample, true));
    let pairs: Vec<f32> = values.iter().flat_map(|value| [*value, 1.0]).collect();
    lifted.try_write_region(content, &pairs).map_err(failed)?;
    let moved = photocraft_algo::transform::warp_surface(
        &lifted,
        content,
        &homography(map),
        photocraft_algo::transform::Interp::Bicubic,
    )
    .map_err(failed)?;
    let bounds = moved.content_bounds();
    if !bounds.is_empty() {
        let pixels = moved.try_read_region(bounds).map_err(failed)?;
        let flat: Vec<f32> = pixels
            .as_chunks::<2>()
            .0
            .iter()
            .map(|[value, alpha]| value * alpha + default * (1.0 - alpha))
            .collect();
        out.try_write_region(bounds, &flat).map_err(failed)?;
    }
    out.prune();
    Ok(out)
}

/// Write the PSD (or PhotoCraft document) at `source` to `path` as a PSD with all its own layers, and each page's
/// `additions` (drawn on a `width` x `height` canvas, the menu's frame) laid over them (M6.399: a menu made from a
/// PSD, or edited in an image editor, is no longer flattened into one picture when it is written out; M6.401: every
/// page of the menu). A document of another size keeps its size (M6.401: it was flattened into the frame): the
/// additions are scaled to it.
///
/// # Errors
///
/// When the document cannot be read, an added layer's bytes do not match the frame, or the file cannot be written.
pub fn write_psd_over(
    source: &Path,
    path: &Path,
    (width, height): (u32, u32),
    additions: &[PsdAdditions],
) -> Result<(), PhotoError> {
    write_psd_over_at(
        source,
        path,
        (width, height),
        [0, 0, width, height],
        additions,
    )
}

/// [`write_psd_over`] for a document whose canvas lies over `place` (x, y, width, height) of the `width` x `height`
/// frame the additions are drawn on (M6.1285: a PSD fitted into a DVD menu's frame at its own shape, as Encore fits
/// it): the additions are taken from there onto the canvas, what lies outside it left out.
///
/// # Errors
///
/// As [`write_psd_over`]; also when `place` is empty.
pub fn write_psd_over_at(
    source: &Path,
    path: &Path,
    (width, height): (u32, u32),
    place: [u32; 4],
    additions: &[PsdAdditions],
) -> Result<(), PhotoError> {
    if place[2] == 0 || place[3] == 0 {
        return Err(PhotoError::Invalid(
            "the document lies nowhere in the frame".to_string(),
        ));
    }
    let (mut doc, canvas) = crate::load_document(source)?;
    let size = crate::rect_width_u32(canvas)
        .zip(crate::rect_height_u32(canvas))
        .ok_or_else(|| PhotoError::Invalid("invalid canvas size".to_string()))?;
    // M6.1523: the layers the menu made buttons, in their sets (with the ids the menu gave them), once: every page has
    // the same; the buttons are matched with them so.
    if let Some(page) = additions.iter().find(|page| !page.sets.is_empty()) {
        let format = doc.pixel_format();
        let _ = crate::sets::set_layer_sets(&mut doc.layers, canvas, format, &page.sets, true);
    }
    // M6.1524: the layers the menu made replacement layers with their `(!)`, once (after the sets, which are named as
    // their layers were).
    if let Some(page) = additions.iter().find(|page| !page.replacements.is_empty()) {
        crate::name_replacement_layers(&mut doc.layers, &page.replacements);
    }
    // The eyes set on the menu (M6.1261), before anything is added (an added layer has no id of the document's).
    for page in additions {
        crate::set_eyes(&mut doc.layers, &page.eyes);
    }
    // And the locks (M6.1702), once.
    if let Some(page) = additions.iter().find(|page| !page.locks.is_empty()) {
        crate::set_locks(&mut doc.layers, &page.locks);
    }
    // And the layers where they were moved (M6.1331), once: the button sets are compared with their buttons so.
    if let Some(page) = additions.iter().find(|page| !page.places.is_empty()) {
        crate::places::set_places(&mut doc.layers, canvas, &page.places)?;
    }
    let format = doc.pixel_format();
    let expected = canvas_bytes(width, height)?;
    let target_bytes = canvas_bytes(size.0, size.1)?;
    // M6.1507: in the document's own colours, where it has a profile of its own.
    let into = crate::still::IntoDocument::of(&doc);
    // The additions in the document's own size.
    let fit = |layer: &PsdLayer| -> Result<Layer, PhotoError> {
        let converted;
        let layer = if into.converts() {
            converted = in_document(layer, &into);
            &converted
        } else {
            layer
        };
        if size == (width, height) && place == [0, 0, width, height] {
            build_layer(layer, format, canvas, expected)
        } else {
            let scaled = scale_layer(layer, ((width, height), place), size, expected)?;
            build_layer(&scaled, format, canvas, target_bytes)
        }
    };
    let existing = doc
        .layers
        .iter()
        .filter(|layer| crate::is_page_group(layer))
        .count();
    let mut pages: Vec<&PsdAdditions> = additions.iter().collect();
    pages.sort_by_key(|page| page.page);
    for page in pages {
        let mut top: Vec<Layer> = page.layers.iter().map(fit).collect::<Result<_, _>>()?;
        let mut buttons = Vec::with_capacity(page.buttons.len());
        for button in &page.buttons {
            buttons.push((
                button.id,
                button.name.trim().to_owned(),
                button.into.iter().map(fit).collect::<Result<Vec<_>, _>>()?,
                fit(&button.set)?,
                button.place,
            ));
        }
        if page.page > existing {
            // A page the document has no group for (it has no sets to leave out): a new group over the others, with
            // the page's sets.
            let mut children = Vec::new();
            lay_over(&mut children, &mut top, buttons)?;
            let name = if page.name.trim().is_empty() {
                format!("Page {}", page.page)
            } else {
                page.name.clone()
            };
            doc.layers
                .push(Layer::group(page_group_name(&name), children));
            continue;
        }
        // The page group the additions go into, by its place among the top level's layers.
        let group = (page.page >= 1)
            .then(|| {
                doc.layers
                    .iter()
                    .enumerate()
                    .filter(|(_, layer)| crate::is_page_group(layer))
                    .nth(page.page - 1)
                    .map(|(index, _)| index)
            })
            .flatten();
        let target: &mut Vec<Layer> = &mut doc.layers;
        match group.and_then(|index| target.get_mut(index)) {
            Some(Layer {
                content: LayerContent::Group(group),
                ..
            }) => {
                remove_sets(&mut group.children, &page.removed);
                make_objects(&mut group.children, &page.objects, format)?;
                // The eyes over the `(=n)` layers an object shows.
                crate::set_eyes(&mut group.children, &page.eyes);
                lay_over(&mut group.children, &mut top, buttons)?;
            }
            _ => {
                remove_sets(target, &page.removed);
                make_objects(target, &page.objects, format)?;
                crate::set_eyes(target, &page.eyes);
                lay_over(target, &mut top, buttons)?;
            }
        }
    }
    save(&doc, path)
}

/// M6.1507: `layer`, which DiscCraft drew in sRGB, in the colours of the document it goes into (`into`): its pixels, and a
/// type layer's colours (its text's, its runs' and its drop shadow's), so that it looks as it does in DiscCraft (the colour
/// chosen for a text was written as the document's own numbers: an Adobe RGB document showed it more vivid, and so did the
/// menu read back). A button's highlight layers (`(=1)` to `(=3)`) stay as they are: Encore takes their colours by their
/// numbers (M6.336), and so does DiscCraft reading them back.
fn in_document(layer: &PsdLayer, into: &crate::still::IntoDocument) -> PsdLayer {
    fn convert(layer: &mut PsdLayer, into: &crate::still::IntoDocument) {
        match layer {
            PsdLayer::Raster { name, .. } | PsdLayer::Text { name, .. }
                if crate::is_highlight_name(name) => {}
            PsdLayer::Raster { rgba, .. } | PsdLayer::Background { rgba } => into.pixels(rgba),
            PsdLayer::Text { rgba, text, .. } => {
                into.pixels(rgba);
                text.style.color = into.colour(text.style.color);
                for (_, style) in &mut text.runs {
                    style.color = into.colour(style.color);
                }
                if let Some(shadow) = &mut text.shadow {
                    shadow.color = into.colour(shadow.color);
                }
            }
            PsdLayer::Group { name, children, .. } => {
                if !crate::is_highlight_name(name) {
                    for child in children {
                        convert(child, into);
                    }
                }
            }
        }
    }
    let mut layer = layer.clone();
    convert(&mut layer, into);
    layer
}

/// The bytes of a `width` x `height` RGBA canvas.
fn canvas_bytes(width: u32, height: u32) -> Result<usize, PhotoError> {
    usize::try_from(width)
        .ok()
        .zip(usize::try_from(height).ok())
        .and_then(|(w, h)| w.checked_mul(h))
        .and_then(|area| area.checked_mul(4))
        .ok_or_else(|| PhotoError::Invalid("canvas too large".to_string()))
}

/// `layer`, drawn on a `from` canvas (`bytes` long), its part `region` (x, y, width, height: where the `to` canvas
/// lies on it, M6.1285; all of it before) scaled to the `to` canvas: its pixels resampled, a type layer's text placed
/// by its transform moved and scaled too.
fn scale_layer(
    layer: &PsdLayer,
    (from, region): ((u32, u32), [u32; 4]),
    to: (u32, u32),
    bytes: usize,
) -> Result<PsdLayer, PhotoError> {
    let pixels = |name: &str, rgba: &[u8]| -> Result<Vec<u8>, PhotoError> {
        if rgba.len() != bytes {
            return Err(PhotoError::Invalid(format!(
                "layer {name}: {} bytes for a {bytes}-byte canvas",
                rgba.len()
            )));
        }
        Ok(resample_region(rgba, from, region, to))
    };
    Ok(match layer {
        PsdLayer::Raster {
            name,
            rgba,
            visible,
        } => PsdLayer::Raster {
            name: name.clone(),
            rgba: pixels(name, rgba)?,
            visible: *visible,
        },
        PsdLayer::Text {
            name,
            rgba,
            visible,
            text,
        } => {
            let (sx, sy) = (
                f64::from(to.0) / f64::from(region[2].max(1)),
                f64::from(to.1) / f64::from(region[3].max(1)),
            );
            let (dx, dy) = (f64::from(region[0]), f64::from(region[1]));
            let [a, b, c, d, e, f] = text.transform;
            PsdLayer::Text {
                name: name.clone(),
                rgba: pixels(name, rgba)?,
                visible: *visible,
                text: Box::new(PsdText {
                    transform: [a * sx, b * sy, c * sx, d * sy, (e - dx) * sx, (f - dy) * sy],
                    ..(**text).clone()
                }),
            }
        }
        PsdLayer::Background { rgba } => PsdLayer::Background {
            rgba: pixels("Background", rgba)?,
        },
        PsdLayer::Group { name, id, children } => PsdLayer::Group {
            name: name.clone(),
            id: *id,
            children: children
                .iter()
                .map(|child| scale_layer(child, (from, region), to, bytes))
                .collect::<Result<_, _>>()?,
        },
    })
}

/// Straight-alpha RGBA of the part `region` (x, y, width, height) of a `from` canvas (all of it, or where a PSD lies in
/// the frame the additions are drawn on, M6.1285) resampled to a `to` canvas: each target pixel averages the source
/// pixels its area covers (bilinear between them when it covers less than one), weighted by their alpha. A pixel that
/// covers something faint keeps at least alpha 1, so a button set's faint corner marks stay.
fn resample_region(
    rgba: &[u8],
    (fw, fh): (u32, u32),
    [rx, ry, rw, rh]: [u32; 4],
    (tw, th): (u32, u32),
) -> Vec<u8> {
    let source = Premultiplied {
        rgba,
        width: fw as usize,
        height: fh as usize,
    };
    let (tw, th) = (tw as usize, th as usize);
    let mut out = vec![0u8; tw.saturating_mul(th).saturating_mul(4)];
    if source.width == 0 || source.height == 0 || tw == 0 || th == 0 || rw == 0 || rh == 0 {
        return out;
    }
    let scale = (rw as f32 / tw as f32, rh as f32 / th as f32);
    let (left, top) = (rx as f32, ry as f32);
    let shrink = scale.0 > 1.0 || scale.1 > 1.0;
    for (index, target) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (tx, ty) = ((index % tw) as f32, (index / tw) as f32);
        // The source area the target pixel covers.
        let area = (
            left + tx * scale.0,
            top + ty * scale.1,
            left + (tx + 1.0) * scale.0,
            top + (ty + 1.0) * scale.1,
        );
        let (sum, faint) = if shrink {
            source.average(area)
        } else {
            source.bilinear(area)
        };
        let alpha = sum[3];
        if alpha > 0.0 {
            for (channel, value) in target.iter_mut().zip(&sum[..3]) {
                *channel = (value / alpha).round().clamp(0.0, 255.0) as u8;
            }
        }
        let a = (alpha * 255.0).round().clamp(0.0, 255.0) as u8;
        if let Some(slot) = target.get_mut(3) {
            *slot = if a == 0 && faint { 1 } else { a };
        }
    }
    out
}

/// Straight-alpha RGBA pixels read premultiplied, for [`resample_region`].
struct Premultiplied<'a> {
    rgba: &'a [u8],
    width: usize,
    height: usize,
}

impl Premultiplied<'_> {
    /// The pixel at (x, y) (clamped to the canvas), premultiplied, alpha 0 to 1.
    fn at(&self, x: usize, y: usize) -> [f32; 4] {
        let i = (y.min(self.height.saturating_sub(1)) * self.width
            + x.min(self.width.saturating_sub(1)))
            * 4;
        match self.rgba.get(i..i + 4) {
            Some(&[r, g, b, a]) => {
                let alpha = f32::from(a) / 255.0;
                [
                    f32::from(r) * alpha,
                    f32::from(g) * alpha,
                    f32::from(b) * alpha,
                    alpha,
                ]
            }
            _ => [0.0; 4],
        }
    }

    /// The average over the area (x0, y0, x1, y1), and whether anything in it is drawn at all.
    fn average(&self, (x0, y0, x1, y1): (f32, f32, f32, f32)) -> ([f32; 4], bool) {
        let mut sum = [0.0_f32; 4];
        let mut weight = 0.0_f32;
        let mut faint = false;
        let rows = (y0.floor() as usize)..(y1.ceil() as usize).max(1).min(self.height);
        for y in rows {
            let wy = (y1.min(y as f32 + 1.0) - y0.max(y as f32)).max(0.0);
            for x in (x0.floor() as usize)..(x1.ceil() as usize).max(1).min(self.width) {
                let w = (x1.min(x as f32 + 1.0) - x0.max(x as f32)).max(0.0) * wy;
                let p = self.at(x, y);
                faint |= p[3] > 0.0;
                for (s, v) in sum.iter_mut().zip(p) {
                    *s += v * w;
                }
                weight += w;
            }
        }
        if weight > 0.0 {
            for s in &mut sum {
                *s /= weight;
            }
        }
        (sum, faint)
    }

    /// Bilinear between the four source pixels around the area's centre, and whether the nearest is drawn.
    fn bilinear(&self, (x0, y0, x1, y1): (f32, f32, f32, f32)) -> ([f32; 4], bool) {
        let cx = ((x0 + x1) / 2.0 - 0.5).max(0.0);
        let cy = ((y0 + y1) / 2.0 - 0.5).max(0.0);
        let (xa, ya) = (cx.floor() as usize, cy.floor() as usize);
        let (fx, fy) = (cx - xa as f32, cy - ya as f32);
        let mut sum = [0.0_f32; 4];
        for (x, y, w) in [
            (xa, ya, (1.0 - fx) * (1.0 - fy)),
            (xa + 1, ya, fx * (1.0 - fy)),
            (xa, ya + 1, (1.0 - fx) * fy),
            (xa + 1, ya + 1, fx * fy),
        ] {
            for (s, v) in sum.iter_mut().zip(self.at(x, y)) {
                *s += v * w;
            }
        }
        let faint = self.at(cx.round() as usize, cy.round() as usize)[3] > 0.0;
        (sum, faint)
    }
}

/// Lays `buttons` (id, name, layers for its set, the whole set, where its set goes) into their sets in `layers` (a
/// page's), the sets the page does not have over the page after `top`.
#[allow(clippy::type_complexity)]
fn lay_over(
    layers: &mut Vec<Layer>,
    top: &mut Vec<Layer>,
    buttons: Vec<(Option<u32>, String, Vec<Layer>, Layer, Option<SetPlace>)>,
) -> Result<(), PhotoError> {
    let mut sets = Vec::new();
    for (id, name, into, set, place) in buttons {
        let path = id
            .and_then(|id| set_path(layers, &|layer| layer.psd_id == Some(id)))
            .or_else(|| {
                (!name.is_empty())
                    .then(|| {
                        set_path(layers, &|layer| {
                            crate::button_name(&layer.name).as_deref() == Some(name.as_str())
                        })
                    })
                    .flatten()
            });
        match path.and_then(|path| children_at(layers, &path)) {
            Some(children) => {
                // Its layers first go where the button is now (M6.589); its text added since is there already.
                if let Some(place) = &place {
                    place_set(children, place)?;
                }
                children.extend(into);
            }
            None => sets.push(set),
        }
    }
    layers.append(top);
    layers.extend(sets);
    Ok(())
}

/// Takes the button sets `removed` names out of `layers` (M6.1254), not looking into page groups (another page's
/// sets): by layer id, else (a set without one) by name.
fn remove_sets(layers: &mut Vec<Layer>, removed: &[PsdRemovedSet]) {
    for set in removed {
        let path = named_set_path(layers, set);
        let Some((last, parents)) = path.as_deref().and_then(<[usize]>::split_last) else {
            continue;
        };
        let siblings = if parents.is_empty() {
            Some(&mut *layers)
        } else {
            children_at(layers, parents)
        };
        if let Some(siblings) = siblings
            && *last < siblings.len()
        {
            let _ = siblings.remove(*last);
        }
    }
}

/// Makes the button sets `objects` names plain groups of `layers` (M6.1259, as Encore's Convert to Object leaves a
/// set: its name without the `(+)`, its `(=n)` layers shown), not looking into page groups (another page's sets): by
/// layer id, else (a set without one) by name, its layers where its button had them (M6.1263), its video frame with
/// the picture it keeps (M6.1330, in the document's pixel format `format`). Read again, such a group is no button.
fn make_objects(
    layers: &mut [Layer],
    objects: &[PsdObjectSet],
    format: PixelFormat,
) -> Result<(), PhotoError> {
    for PsdObjectSet {
        set,
        place,
        frame_picture,
    } in objects
    {
        let Some(path) = named_set_path(layers, set) else {
            continue;
        };
        let Some((last, parents)) = path.split_last() else {
            continue;
        };
        let siblings = if parents.is_empty() {
            Some(&mut *layers)
        } else {
            children_at(layers, parents).map(Vec::as_mut_slice)
        };
        if let Some(layer) = siblings.and_then(|siblings| siblings.get_mut(*last))
            && let Some(name) = crate::button_name(&layer.name)
        {
            layer.name = name;
            crate::show_highlight_layers(layer);
            if let (Some(picture), LayerContent::Group(group)) = (frame_picture, &mut layer.content)
            {
                let _ = paint_frame(&mut group.children, picture, format)?;
            }
            if let (Some(place), LayerContent::Group(group)) = (place, &mut layer.content) {
                place_set(&mut group.children, place)?;
            }
        }
    }
    Ok(())
}

/// M6.1525 (docs/encore-behavior.md 9.133): writes the layered document at `source` again at `path`, the pixels of its
/// layer of PSD layer id `layer` (no group) those of `picture` stretched over `place` (left, top, width and height on
/// the canvas) and no others, as Encore's drop of a still on a replacement layer makes the still the layer's picture:
/// the layer keeps its name, id, eye, opacity, blending, mask and style, and the other layers stay as they are. In the
/// document's own colours (M6.1507).
///
/// # Errors
///
/// When the document cannot be read or written, has no such layer (or it is a group), or `place` or `picture` is empty
/// or more than [`MAX_DIMENSION`] pixels a side.
pub fn write_psd_with_layer_picture(
    source: &Path,
    path: &Path,
    layer: u32,
    picture: &Image8,
    place: [i64; 4],
) -> Result<(), PhotoError> {
    let [x, y, width, height] = place;
    let side = 1..=MAX_DIMENSION;
    let (Ok(w), Ok(h)) = (u32::try_from(width), u32::try_from(height)) else {
        return Err(PhotoError::Invalid("the place is empty".to_owned()));
    };
    if !side.contains(&w) || !side.contains(&h) {
        return Err(PhotoError::Invalid(
            "the place is empty or too large".to_owned(),
        ));
    }
    if !side.contains(&picture.width)
        || !side.contains(&picture.height)
        || picture.rgba.len() != canvas_bytes(picture.width, picture.height)?
    {
        return Err(PhotoError::Invalid(
            "the picture is empty or too large".to_owned(),
        ));
    }
    let edges = |from: i64, length: i64| -> Result<(i32, i32), PhotoError> {
        let to = from
            .checked_add(length)
            .and_then(|to| i32::try_from(to).ok());
        match (i32::try_from(from), to) {
            (Ok(from), Some(to)) => Ok((from, to)),
            _ => Err(PhotoError::Invalid("the place is too far".to_owned())),
        }
    };
    let ((x0, x1), (y0, y1)) = (edges(x, width)?, edges(y, height)?);
    let (mut doc, _) = crate::load_document(source)?;
    let mut rgba = resample_region(
        &picture.rgba,
        (picture.width, picture.height),
        [0, 0, picture.width, picture.height],
        (w, h),
    );
    let into = crate::still::IntoDocument::of(&doc);
    if into.converts() {
        into.pixels(&mut rgba);
    }
    let format = doc.pixel_format();
    let found = layer_of_id(&mut doc.layers, layer)
        .ok_or_else(|| PhotoError::Invalid(format!("the document has no layer {layer}")))?;
    let mut fresh = Layer::raster(found.name.clone(), format);
    if let Some(surface) = fresh.surface_mut() {
        surface
            .try_write_interleaved(Rect { x0, y0, x1, y1 }, &rgba)
            .map_err(|error| PhotoError::Invalid(format!("layer picture: {error:?}")))?;
    }
    found.content = fresh.content;
    found.fill_cache = None;
    save(&doc, path)
}

/// The layer among `layers` and in their groups whose PSD layer id is `id`, when it is no group.
fn layer_of_id(layers: &mut [Layer], id: u32) -> Option<&mut Layer> {
    let path = id_path(layers, id)?;
    let (last, groups) = path.split_last()?;
    let mut at: &mut [Layer] = layers;
    for index in groups {
        let current = std::mem::take(&mut at);
        let LayerContent::Group(group) = &mut current.get_mut(*index)?.content else {
            return None;
        };
        at = &mut group.children;
    }
    at.get_mut(*last)
}

/// Where the layer of PSD layer id `id` (no group) is among `layers`: its index in each group down to it.
fn id_path(layers: &[Layer], id: u32) -> Option<Vec<usize>> {
    layers.iter().enumerate().find_map(|(index, layer)| {
        if let LayerContent::Group(group) = &layer.content {
            id_path(&group.children, id).map(|mut path| {
                path.insert(0, index);
                path
            })
        } else {
            (layer.psd_id == Some(id)).then(|| vec![index])
        }
    })
}

/// M6.1330: paints `picture` into the first video frame (`(%)` layer) among `layers` (down the groups), as a pixel layer
/// of the document's format `format` that keeps the layer's name, eye, mask and style; whether there was one.
fn paint_frame(
    layers: &mut [Layer],
    picture: &PsdFramePicture,
    format: PixelFormat,
) -> Result<bool, PhotoError> {
    for layer in layers {
        if crate::is_thumbnail_name(&layer.name) {
            let [x, y, w, h] = picture.bounds;
            let corner = |at: u32, side: u32| -> Result<(i32, i32), PhotoError> {
                let from =
                    i32::try_from(at).map_err(|_| PhotoError::Invalid("frame place".into()))?;
                let to = at
                    .checked_add(side)
                    .and_then(|end| i32::try_from(end).ok())
                    .ok_or_else(|| PhotoError::Invalid("frame size".into()))?;
                Ok((from, to))
            };
            let ((x0, x1), (y0, y1)) = (corner(x, w)?, corner(y, h)?);
            let mut fresh = Layer::raster(layer.name.clone(), format);
            if let Some(surface) = fresh.surface_mut() {
                surface
                    .try_write_interleaved(Rect { x0, y0, x1, y1 }, &picture.rgba)
                    .map_err(|error| PhotoError::Invalid(format!("frame picture: {error:?}")))?;
            }
            layer.content = fresh.content;
            layer.fill_cache = None;
            return Ok(true);
        }
        if let LayerContent::Group(group) = &mut layer.content
            && paint_frame(&mut group.children, picture, format)?
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Where the button set `set` names is among `layers` (indexes down the groups): by layer id, else (a set without
/// one) by name; not looking into page groups.
fn named_set_path(layers: &[Layer], set: &PsdRemovedSet) -> Option<Vec<usize>> {
    match set.id {
        Some(id) => set_path(layers, &|layer| layer.psd_id == Some(id)),
        None if !set.name.trim().is_empty() => set_path(layers, &|layer| {
            crate::button_name(&layer.name).as_deref() == Some(set.name.trim())
        }),
        None => None,
    }
}

/// Where the first button set `wanted` takes is among `layers` (indexes down the groups), not looking into page
/// groups (another page's sets).
fn set_path(layers: &[Layer], wanted: &dyn Fn(&Layer) -> bool) -> Option<Vec<usize>> {
    for (index, layer) in layers.iter().enumerate() {
        let LayerContent::Group(group) = &layer.content else {
            continue;
        };
        if crate::is_button_name(&layer.name) {
            if wanted(layer) {
                return Some(vec![index]);
            }
        } else if !crate::is_page_group(layer)
            && let Some(mut rest) = set_path(&group.children, wanted)
        {
            rest.insert(0, index);
            return Some(rest);
        }
    }
    None
}

/// The layers of the group at `path` (from [`set_path`]).
fn children_at<'a>(layers: &'a mut [Layer], path: &[usize]) -> Option<&'a mut Vec<Layer>> {
    let (first, rest) = path.split_first()?;
    let LayerContent::Group(group) = &mut layers.get_mut(*first)?.content else {
        return None;
    };
    if rest.is_empty() {
        Some(&mut group.children)
    } else {
        children_at(&mut group.children, rest)
    }
}

/// The most bytes of image resources (and of colour mode data) [`state_pixel_aspect`] reads (Photoshop's are some
/// kilobytes, its thumbnail and colour profile among them).
const MOST_RESOURCES: u64 = 64 << 20;

/// M6.1296: states in the Photoshop document at `path` that its pixels are `pixel` (width to height) wide, in its
/// image resource 1064 (Adobe Photoshop File Formats Specification, Image Resource IDs: a version of four bytes, 2,
/// then the width of a pixel over its height as a double), as Photoshop states it in every document; a 1064 the
/// document has is replaced, its other resources and the rest of the file stay as they are. DiscCraft states it in
/// the PSDs it writes for a menu, so that one of the frame's size keeps lying over the whole frame when it is taken in
/// again ([`crate::stated_pixel_aspect`]: a document that says nothing is of square pixels, as in Encore).
///
/// # Errors
///
/// When the file cannot be read or written, is no Photoshop document, or its sections do not add up.
pub fn state_pixel_aspect(path: &Path, (across, down): (u32, u32)) -> Result<(), PhotoError> {
    use std::io::{Read, Seek, SeekFrom, Write};
    if across == 0 || down == 0 {
        return Err(PhotoError::Invalid("a pixel of no size".to_string()));
    }
    let failed = |error: std::io::Error| PhotoError::Io {
        path: path.display().to_string(),
        message: error.to_string(),
    };
    let invalid = || PhotoError::Invalid(format!("{}: no Photoshop document", path.display()));
    let mut file = std::fs::File::open(path).map_err(failed)?;
    let mut read = |length: u64| -> Result<Vec<u8>, PhotoError> {
        let mut bytes = Vec::new();
        let read = (&mut file)
            .take(length)
            .read_to_end(&mut bytes)
            .map_err(failed)?;
        if u64::try_from(read).ok() == Some(length) {
            Ok(bytes)
        } else {
            Err(invalid())
        }
    };
    let number = |bytes: &[u8]| -> Option<u64> {
        let four: [u8; 4] = bytes.try_into().ok()?;
        Some(u64::from(u32::from_be_bytes(four)))
    };
    // The header (26 bytes), the colour mode data (its length, then it), the image resources' length.
    let mut head = read(30)?;
    if !head.starts_with(b"8BPS") {
        return Err(invalid());
    }
    let colours = head
        .get(26..30)
        .and_then(number)
        .filter(|colours| *colours <= MOST_RESOURCES)
        .ok_or_else(invalid)?;
    head.extend(read(colours)?);
    let length = read(4)?;
    let length = number(&length)
        .filter(|length| *length <= MOST_RESOURCES)
        .ok_or_else(invalid)?;
    let resources = read(length)?;
    // The resources but 1064, as they are: `8BIM`, the number, the name (a length byte and that many, an even number
    // in all), the size and the data (an even number of bytes).
    let mut kept = Vec::with_capacity(resources.len() + 24);
    let mut at = 0usize;
    while at < resources.len() {
        let block = resources.get(at..).ok_or_else(invalid)?;
        let (Some(b"8BIM"), Some(&[high, low, name])) = (block.get(..4), block.get(4..7)) else {
            return Err(invalid());
        };
        let size_at = 6 + ((usize::from(name) + 2) & !1);
        let size = block
            .get(size_at..size_at + 4)
            .and_then(number)
            .and_then(|size| usize::try_from(size).ok())
            .ok_or_else(invalid)?;
        let end = size_at
            .checked_add(4)
            .and_then(|end| end.checked_add(size))
            .and_then(|end| end.checked_add(size % 2))
            .filter(|end| *end <= block.len())
            .ok_or_else(invalid)?;
        if u16::from_be_bytes([high, low]) != 1064 {
            kept.extend_from_slice(block.get(..end).ok_or_else(invalid)?);
        }
        at += end;
    }
    kept.extend_from_slice(b"8BIM");
    kept.extend_from_slice(&1064u16.to_be_bytes());
    kept.extend_from_slice(&[0, 0]);
    kept.extend_from_slice(&12u32.to_be_bytes());
    kept.extend_from_slice(&2u32.to_be_bytes());
    kept.extend_from_slice(&(f64::from(across) / f64::from(down)).to_be_bytes());
    let kept_length = u32::try_from(kept.len()).map_err(|_| invalid())?;
    // Written beside the file, the rest of it copied, then put in its place.
    let mut name = path
        .file_name()
        .map(std::ffi::OsStr::to_os_string)
        .ok_or_else(invalid)?;
    name.push(".pixels");
    let beside = path.with_file_name(name);
    let written = (|| -> std::io::Result<()> {
        let mut out = std::io::BufWriter::new(std::fs::File::create(&beside)?);
        out.write_all(&head)?;
        out.write_all(&kept_length.to_be_bytes())?;
        out.write_all(&kept)?;
        file.seek(SeekFrom::Start(34 + colours + length))?;
        std::io::copy(&mut file, &mut out)?;
        out.into_inner()
            .map_err(std::io::IntoInnerError::into_error)?
            .sync_all()?;
        drop(file);
        std::fs::rename(&beside, path)
    })();
    if let Err(error) = written {
        let _ = std::fs::remove_file(&beside);
        return Err(failed(error));
    }
    Ok(())
}

/// Exports `doc` as a PSD to `path` (on a lane of its own, M6.1236).
fn save(doc: &Document, path: &Path) -> Result<(), PhotoError> {
    crate::save_document(doc, "psd", path)
}

fn build_layer(
    layer: &PsdLayer,
    format: PixelFormat,
    canvas: Rect,
    expected: usize,
) -> Result<Layer, PhotoError> {
    match layer {
        PsdLayer::Background { rgba } => {
            let raster = PsdLayer::Raster {
                name: "Background".to_owned(),
                rgba: rgba.clone(),
                visible: true,
            };
            let mut background = build_layer(&raster, format, canvas, expected)?;
            // Photoshop's Background: its transparency and position locked.
            background.locks.transparency = true;
            background.locks.position = true;
            Ok(background)
        }
        PsdLayer::Raster {
            name,
            rgba,
            visible,
        } => {
            if rgba.len() != expected {
                return Err(PhotoError::Invalid(format!(
                    "layer {name}: {} bytes for a {expected}-byte canvas",
                    rgba.len()
                )));
            }
            let mut out = Layer::raster(name.clone(), format);
            out.visible = *visible;
            if let Some(surface) = out.surface_mut() {
                surface
                    .try_write_interleaved(canvas, rgba)
                    .map_err(|error| PhotoError::Invalid(format!("layer {name}: {error:?}")))?;
            }
            Ok(out)
        }
        PsdLayer::Text {
            name,
            rgba,
            visible,
            text,
        } => {
            if rgba.len() != expected {
                return Err(PhotoError::Invalid(format!(
                    "layer {name}: {} bytes for a {expected}-byte canvas",
                    rgba.len()
                )));
            }
            let mut look = Layer::raster(name.clone(), format);
            if let Some(surface) = look.surface_mut() {
                surface
                    .try_write_interleaved(canvas, rgba)
                    .map_err(|error| PhotoError::Invalid(format!("layer {name}: {error:?}")))?;
            }
            let LayerContent::Raster(cache) = look.content else {
                return Err(PhotoError::Invalid(format!("layer {name}: no pixels")));
            };
            let mut out = Layer::new(name.clone(), LayerContent::Text(type_layer(text, cache)));
            out.visible = *visible;
            if let Some(shadow) = &text.shadow {
                out.effects.enabled = true;
                out.effects.items.push(drop_shadow(shadow));
            }
            Ok(out)
        }
        PsdLayer::Group { name, id, children } => {
            let children = children
                .iter()
                .map(|child| build_layer(child, format, canvas, expected))
                .collect::<Result<Vec<_>, _>>()?;
            let mut group = Layer::group(name.clone(), children);
            group.psd_id = *id;
            Ok(group)
        }
    }
}

/// PhotoCraft's type layer for `text`, showing `cache` until it is edited.
fn type_layer(text: &PsdText, cache: Surface) -> TextLayer {
    let len = text.text.len();
    // The runs cover the whole text: the parts set otherwise, the base style between them.
    let mut runs: Vec<TextRun> = Vec::new();
    let mut at = 0_usize;
    let push = |runs: &mut Vec<TextRun>, len: usize, style: &PsdCharStyle| {
        if len > 0 {
            runs.push(TextRun {
                len,
                style: char_style(style),
            });
        }
    };
    for (range, style) in &text.runs {
        let (start, end) = (range.start.min(len), range.end.min(len));
        if start < at || start >= end {
            continue;
        }
        push(&mut runs, start - at, &text.style);
        push(&mut runs, end - start, style);
        at = end;
    }
    push(&mut runs, len - at, &text.style);
    let align = match (text.align, text.area.is_some()) {
        (PsdTextAlign::Left, _) | (PsdTextAlign::Justify, false) => TextAlign::Left,
        (PsdTextAlign::Center, _) => TextAlign::Center,
        (PsdTextAlign::Right, _) => TextAlign::Right,
        (PsdTextAlign::Justify, true) => TextAlign::JustifyLeft,
    };
    TextLayer {
        text: text.text.clone(),
        font_family: text.style.family.clone(),
        size_pt: text.style.size,
        color: color_of(text.style.color),
        transform: Affine { m: text.transform },
        cache: Some(cache),
        // DiscCraft drew these pixels: they were not read from a file, and they are not
        // PhotoCraft's own drawing either, so the origin stays unsaid, as before the field.
        cache_from_file: None,
        psd_raw: None,
        runs,
        paragraphs: vec![ParagraphRun {
            len,
            style: ParagraphStyle {
                align,
                ..ParagraphStyle::default()
            },
        }],
        shape: match text.area {
            Some([x, y, width, height]) => TextShape::Box {
                x,
                y,
                width,
                height,
            },
            None => TextShape::Point,
        },
        orientation: if text.vertical {
            Orientation::Vertical
        } else {
            Orientation::Horizontal
        },
        antialias: match text.antialias {
            PsdAntialias::None => AntiAlias::None,
            PsdAntialias::Sharp => AntiAlias::Sharp,
            PsdAntialias::Crisp => AntiAlias::Crisp,
            PsdAntialias::Strong => AntiAlias::Strong,
            PsdAntialias::Smooth => AntiAlias::Smooth,
        },
        warp: None,
    }
}

fn char_style(style: &PsdCharStyle) -> CharStyle {
    let mut out = CharStyle {
        font_family: style.family.clone(),
        size_pt: style.size,
        color: color_of(style.color),
        tracking: style.tracking,
        baseline_shift_pt: style.baseline_shift,
        underline: style.underline,
        strikethrough: style.strikethrough,
        faux_bold: style.faux_bold,
        faux_italic: style.faux_italic,
        caps: match style.caps {
            PsdCaps::Normal => Caps::Normal,
            PsdCaps::All => Caps::AllCaps,
            PsdCaps::Small => Caps::SmallCaps,
        },
        baseline: match style.script {
            PsdScript::Normal => FontBaseline::Normal,
            PsdScript::Superscript => FontBaseline::Superscript,
            PsdScript::Subscript => FontBaseline::Subscript,
        },
        ..CharStyle::default()
    };
    if let Some(face) = &style.style {
        out.font_style.clone_from(face);
    }
    out.postscript_name.clone_from(&style.postscript);
    out
}

fn color_of([r, g, b]: [u8; 3]) -> Color {
    Color::rgb(
        f32::from(r) / 255.0,
        f32::from(g) / 255.0,
        f32::from(b) / 255.0,
    )
}

fn drop_shadow(shadow: &PsdShadow) -> Effect {
    let mut effect = Effect::default_drop_shadow();
    if let Effect::DropShadow(fx) = &mut effect {
        fx.common = FxCommon::new(BlendMode::Multiply, shadow.opacity.clamp(0.0, 1.0));
        fx.color = color_of(shadow.color);
        fx.angle = shadow.angle;
        // The shadow keeps its own angle, not the document's light.
        fx.use_global_light = false;
        fx.distance = shadow.distance.max(0.0);
        fx.size = shadow.size.max(0.0);
        fx.spread = shadow.spread.clamp(0.0, 1.0);
    }
    effect
}

#[cfg(test)]
mod tests {
    use super::{PsdLayer, write_layered_psd};
    use crate::{load_image, load_menu_background, load_psd_menu};
    use std::error::Error;

    fn solid(width: usize, height: usize, rgba: [u8; 4]) -> Vec<u8> {
        rgba.repeat(width * height)
    }

    /// M6.1296: a PSD written for a menu states its pixels (resource 1064), read back as stated, stated again in place
    /// of the one it has, the document read as before; a file that is no PSD is refused and left as it is. PhotoCraft,
    /// as a black box: a document that states its pixels, read and written again by it (the way DiscCraft writes an
    /// edited menu back, [`super::write_psd_over`]), still states them.
    #[test]
    fn a_written_psd_states_its_pixels() -> Result<(), Box<dyn Error>> {
        use super::state_pixel_aspect;
        use crate::stated_pixel_aspect;
        let dir = disccraft_test_support::TempDir::new("photo-state-pixels")?;
        let path = dir.path().join("menu.psd");
        let mut art = solid(72, 48, [0, 0, 0, 0]);
        for (index, pixel) in art.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            if (10..30).contains(&(index % 72)) && (10..20).contains(&(index / 72)) {
                *pixel = [255, 255, 255, 255];
            }
        }
        write_layered_psd(
            &path,
            72,
            48,
            &[
                PsdLayer::Raster {
                    name: "Background".to_owned(),
                    rgba: solid(72, 48, [0, 60, 120, 255]),
                    visible: true,
                },
                PsdLayer::Group {
                    name: "(+) Play".to_owned(),
                    id: None,
                    children: vec![PsdLayer::Raster {
                        name: "art".to_owned(),
                        rgba: art,
                        visible: true,
                    }],
                },
            ],
        )?;
        assert_eq!(stated_pixel_aspect(&path), None);
        let before = load_psd_menu(&path)?;
        state_pixel_aspect(&path, (10, 11))?;
        assert_eq!(stated_pixel_aspect(&path), Some((10, 11)));
        state_pixel_aspect(&path, (512, 351))?;
        assert_eq!(stated_pixel_aspect(&path), Some((512, 351)));
        state_pixel_aspect(&path, (1, 1))?;
        assert_eq!(stated_pixel_aspect(&path), Some((1, 1)));
        assert_eq!(load_psd_menu(&path)?, before);
        assert!(!dir.path().join("menu.psd.pixels").exists());

        let text = dir.path().join("note.txt");
        std::fs::write(&text, b"no picture")?;
        assert!(state_pixel_aspect(&text, (10, 11)).is_err());
        assert!(state_pixel_aspect(&path, (0, 1)).is_err());
        assert_eq!(std::fs::read(&text)?, b"no picture");

        // PhotoCraft's reading and writing again keeps it, whichever it is.
        let again = dir.path().join("again.psd");
        for pixel in [(10, 11), (40, 33), (1, 1)] {
            state_pixel_aspect(&path, pixel)?;
            super::write_psd_over(&path, &again, (72, 48), &[])?;
            assert_eq!(stated_pixel_aspect(&again), Some(pixel));
            assert_eq!(load_psd_menu(&again)?.buttons, before.buttons);
        }
        Ok(())
    }

    /// M6.343: a PSD layer's layer effects (Photoshop layer styles) are in the menu read from it: a red stroke
    /// round a white square in the PSD is red round it in the menu's background.
    #[test]
    fn a_psd_layers_effects_are_in_the_menu() -> Result<(), Box<dyn Error>> {
        use photocraft_doc::{
            BlendMode, Color, Effect, FxCommon, FxPaint, StrokeFx, StrokePosition,
        };
        let dir = std::env::temp_dir().join(format!("disccraft-psd-fx-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let plain = dir.join("plain.psd");
        let (w, h) = (40_usize, 40_usize);
        let mut square = vec![0u8; w * h * 4];
        for y in 10..30 {
            for x in 10..30 {
                let i = (y * w + x) * 4;
                if let Some(px) = square.get_mut(i..i + 4) {
                    px.copy_from_slice(&[255, 255, 255, 255]);
                }
            }
        }
        write_layered_psd(
            &plain,
            40,
            40,
            &[
                PsdLayer::Raster {
                    name: "背景".to_owned(),
                    rgba: solid(w, h, [0, 0, 0, 255]),
                    visible: true,
                },
                PsdLayer::Raster {
                    name: "square".to_owned(),
                    rgba: square,
                    visible: true,
                },
            ],
        )?;
        // The square gets a stroke in PhotoCraft (as a PSD made in Photoshop with a layer style has it).
        let mut doc = crate::import_document(&plain, &std::fs::read(&plain)?)?;
        let layer = doc.layers.get_mut(1).ok_or("square layer")?;
        layer.effects.enabled = true;
        layer.effects.items.push(Effect::Stroke(StrokeFx {
            common: FxCommon::new(BlendMode::Normal, 1.0),
            size: 4.0,
            position: StrokePosition::Outside,
            paint: FxPaint::Color(Color::rgb(1.0, 0.0, 0.0)),
            overprint: false,
        }));
        let styled = dir.join("styled.psd");
        crate::save_document(&doc, "psd", &styled)?;
        let menu = load_psd_menu(&styled)?;
        let _ = std::fs::remove_dir_all(&dir);
        let at = |x: usize, y: usize| -> Option<[u8; 4]> {
            let i = (y * menu.background.width as usize + x) * 4;
            let px = menu.background.rgba.get(i..i + 4)?;
            Some([px[0], px[1], px[2], px[3]])
        };
        // Inside the square white, just outside it red, further out the black background.
        assert_eq!(at(20, 20), Some([255, 255, 255, 255]));
        let edge = at(8, 20).ok_or("pixel")?;
        assert!(edge[0] > 200 && edge[1] < 60 && edge[2] < 60, "{edge:?}");
        assert_eq!(at(2, 20), Some([0, 0, 0, 255]));
        Ok(())
    }

    #[test]
    fn a_thumbnail_layer_marks_where_the_video_goes() -> Result<(), Box<dyn Error>> {
        let dir = std::env::temp_dir().join(format!("disccraft-psd-thumb-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let path = dir.join("menu.psd");
        let (w, h) = (16_usize, 8_usize);
        let area = |x0: usize, y0: usize, x1: usize, y1: usize| {
            let mut rgba = vec![0u8; w * h * 4];
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = (y * w + x) * 4;
                    if let Some(px) = rgba.get_mut(i..i + 4) {
                        px.copy_from_slice(&[128, 128, 128, 255]);
                    }
                }
            }
            rgba
        };
        let layers = vec![
            PsdLayer::Raster {
                name: "背景".to_owned(),
                rgba: solid(w, h, [0, 0, 0, 255]),
                visible: true,
            },
            PsdLayer::Group {
                name: "(+) Scene".to_owned(),
                id: None,
                children: vec![
                    PsdLayer::Raster {
                        name: "frame".to_owned(),
                        rgba: area(1, 1, 15, 7),
                        visible: true,
                    },
                    // Hidden still counts: it marks the place.
                    PsdLayer::Raster {
                        name: "(%) video".to_owned(),
                        rgba: area(2, 2, 14, 6),
                        visible: false,
                    },
                ],
            },
        ];
        write_layered_psd(&path, 16, 8, &layers)?;
        let menu = load_psd_menu(&path)?;
        let button = menu.buttons.first().ok_or("no button")?;
        assert_eq!(button.thumbnail, Some([2, 2, 12, 4]));
        assert_eq!(
            (button.x, button.y, button.width, button.height),
            (1, 1, 14, 6)
        );
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn a_written_menu_reads_back_with_its_buttons() -> Result<(), Box<dyn Error>> {
        let dir = std::env::temp_dir().join(format!("disccraft-psd-write-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let path = dir.join("menu.psd");
        let (w, h) = (16_usize, 8_usize);
        // A button covering x 4..8, y 2..6, with a hidden highlight.
        let mut label = vec![0u8; w * h * 4];
        for y in 2..6 {
            for x in 4..8 {
                let i = (y * w + x) * 4;
                if let Some(px) = label.get_mut(i..i + 4) {
                    px.copy_from_slice(&[255, 255, 255, 255]);
                }
            }
        }
        // The highlight covers x 2..10, y 1..7, a bit larger than the label.
        let mut highlight = vec![0u8; w * h * 4];
        for y in 1..7 {
            for x in 2..10 {
                let i = (y * w + x) * 4;
                if let Some(px) = highlight.get_mut(i..i + 4) {
                    px.copy_from_slice(&[255, 255, 0, 255]);
                }
            }
        }
        let layers = vec![
            PsdLayer::Raster {
                name: "背景".to_owned(),
                rgba: solid(w, h, [0, 0, 128, 255]),
                visible: true,
            },
            PsdLayer::Group {
                name: "(+) Play".to_owned(),
                id: None,
                children: vec![
                    PsdLayer::Raster {
                        name: "Play".to_owned(),
                        rgba: label,
                        visible: true,
                    },
                    PsdLayer::Raster {
                        name: "(=1) ハイライト".to_owned(),
                        rgba: highlight,
                        visible: false,
                    },
                ],
            },
        ];
        write_layered_psd(&path, 16, 8, &layers)?;

        let menu = load_psd_menu(&path)?;
        assert_eq!((menu.width, menu.height), (16, 8));
        assert_eq!(menu.buttons.len(), 1);
        assert_eq!(
            menu.buttons.first().and_then(|button| button.thumbnail),
            None
        );
        let button = menu.buttons.first().ok_or("no button")?;
        assert_eq!(
            (
                button.name.as_str(),
                button.x,
                button.y,
                button.width,
                button.height
            ),
            ("Play", 2, 1, 8, 6)
        );
        // The background has the label but not the highlight.
        let background = load_menu_background(&path)?;
        assert_eq!(background.rgba.get(0..4), Some(&[0, 0, 128, 255][..]));
        let label_pixel = (2 * w + 4) * 4;
        assert_eq!(
            background.rgba.get(label_pixel..label_pixel + 4),
            Some(&[255, 255, 255, 255][..])
        );
        assert_eq!(load_image(&path)?.width, 16);

        // Wrong sizes are refused.
        let bad = vec![PsdLayer::Raster {
            name: "x".to_owned(),
            rgba: vec![0; 3],
            visible: true,
        }];
        assert!(write_layered_psd(&path, 16, 8, &bad).is_err());
        assert!(write_layered_psd(&path, 0, 8, &[]).is_err());
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn each_subpicture_layer_is_its_colour_and_the_top_one_wins() -> Result<(), Box<dyn Error>> {
        let dir = std::env::temp_dir().join(format!("disccraft-psd-sub-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let path = dir.join("menu.psd");
        let (w, h) = (8_usize, 4_usize);
        // A layer of `colour` at `alpha` over x0..x1 of rows 1..3.
        let strip = |x0: usize, x1: usize, colour: [u8; 3], alpha: u8| {
            let mut rgba = vec![0u8; w * h * 4];
            for y in 1..3 {
                for x in x0..x1 {
                    let i = (y * w + x) * 4;
                    if let Some(px) = rgba.get_mut(i..i + 4) {
                        px.copy_from_slice(&[colour[0], colour[1], colour[2], alpha]);
                    }
                }
            }
            rgba
        };
        let layers = vec![
            PsdLayer::Raster {
                name: "背景".to_owned(),
                rgba: solid(w, h, [0, 0, 0, 255]),
                visible: true,
            },
            PsdLayer::Group {
                name: "(+) Play".to_owned(),
                id: None,
                children: vec![
                    // Bottom to top: colour 1 over x 1..7, colour 3 over x 4..6 (any colour of its own), colour 2
                    // over x 5..7, and a faint colour 2 over x 1..2 that does not count.
                    PsdLayer::Raster {
                        name: "(=1) 縁".to_owned(),
                        rgba: strip(1, 7, [255, 0, 0], 255),
                        visible: false,
                    },
                    PsdLayer::Raster {
                        name: "(=3)".to_owned(),
                        rgba: strip(4, 6, [0, 0, 0], 255),
                        visible: true,
                    },
                    PsdLayer::Raster {
                        name: "(=2) 中".to_owned(),
                        rgba: strip(5, 7, [9, 9, 9], 255),
                        visible: false,
                    },
                    PsdLayer::Raster {
                        name: "(=2) かすか".to_owned(),
                        rgba: strip(1, 2, [9, 9, 9], 60),
                        visible: false,
                    },
                ],
            },
        ];
        write_layered_psd(&path, 8, 4, &layers)?;
        let menu = load_psd_menu(&path)?;
        let button = menu.buttons.first().ok_or("no button")?;
        assert_eq!(
            (button.x, button.y, button.width, button.height),
            (1, 1, 6, 2)
        );
        let sub = button.subpicture.as_ref().ok_or("no subpicture")?;
        assert_eq!((sub.width, sub.height), (6, 2));
        assert_eq!(sub.values, [1, 1, 1, 3, 2, 2].repeat(2));
        // Each layer's own colour (the first one of a number).
        assert_eq!(
            sub.colors,
            [Some([255, 0, 0]), Some([9, 9, 9]), Some([0, 0, 0])]
        );
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// M6.402 (Encore, docs/encore-behavior.md 9.18): over a motion video, a menu PSD's shared picture leaves out its
    /// bottom layer, whatever its name or size (the video takes its place); the layers over it and the pages stay.
    #[test]
    fn over_a_video_the_bottom_layer_is_left_out() -> Result<(), Box<dyn Error>> {
        use crate::{load_menu_pages, load_menu_pages_over_video};
        let dir = std::env::temp_dir().join(format!("disccraft-psd-video-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let path = dir.join("menu.psd");
        let (w, h) = (8_usize, 4_usize);
        // A layer of `colour` over columns x0..x1.
        let columns = |name: &str, x0: usize, x1: usize, colour: [u8; 4]| {
            let mut rgba = vec![0u8; w * h * 4];
            for (index, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                if (x0..x1).contains(&(index % w)) {
                    *pixel = colour;
                }
            }
            PsdLayer::Raster {
                name: name.to_owned(),
                rgba,
                visible: true,
            }
        };
        write_layered_psd(
            &path,
            8,
            4,
            &[
                // A bottom layer that is not called Background and covers part of the canvas.
                columns("Dot", 0, 2, [255, 0, 0, 255]),
                columns("Sky", 2, 5, [0, 0, 255, 255]),
                PsdLayer::Group {
                    name: "(+) Play".to_owned(),
                    id: None,
                    children: vec![columns("art", 6, 8, [255, 255, 255, 255])],
                },
            ],
        )?;
        let alpha = |image: &crate::Image8, x: usize| image.rgba.get(x * 4 + 3).copied();
        let still = load_menu_pages(&path)?;
        assert_eq!(
            (alpha(&still.shared, 0), alpha(&still.shared, 3)),
            (Some(255), Some(255))
        );
        let moving = load_menu_pages_over_video(&path)?;
        assert_eq!(
            (alpha(&moving.shared, 0), alpha(&moving.shared, 3)),
            (Some(0), Some(255))
        );
        assert_eq!(moving.pages, still.pages);
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// M6.405: a layer set's layers come out one by one, each cropped to what it draws and where it is; a hidden one
    /// and one that draws nothing stay out.
    #[test]
    fn a_layer_sets_layers_come_out_one_by_one() -> Result<(), Box<dyn Error>> {
        use crate::psd_pieces;
        let dir = std::env::temp_dir().join(format!("disccraft-psd-pieces-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let (w, h) = (16_usize, 12_usize);
        let block = |x0: usize, y0: usize, x1: usize, y1: usize, visible: bool, name: &str| {
            let mut rgba = vec![0u8; w * h * 4];
            for (index, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let (x, y) = (index % w, index / w);
                if (x0..x1).contains(&x) && (y0..y1).contains(&y) {
                    *pixel = [10, 200, 30, 255];
                }
            }
            PsdLayer::Raster {
                name: name.to_owned(),
                rgba,
                visible,
            }
        };
        let path = dir.join("set.psd");
        write_layered_psd(
            &path,
            16,
            12,
            &[PsdLayer::Group {
                name: "Deco".to_owned(),
                id: None,
                children: vec![
                    block(0, 8, 16, 10, true, "bar"),
                    block(2, 2, 5, 5, true, "dot"),
                    block(8, 2, 10, 4, false, "hidden"),
                    block(0, 0, 0, 0, true, "empty"),
                ],
            }],
        )?;
        let (size, pieces) = psd_pieces(&path)?;
        assert_eq!(size, (16, 12));
        let found: Vec<(&str, u32, u32, u32, u32)> = pieces
            .iter()
            .map(|piece| {
                (
                    piece.name.as_str(),
                    piece.x,
                    piece.y,
                    piece.image.width,
                    piece.image.height,
                )
            })
            .collect();
        assert_eq!(found, [("bar", 0, 8, 16, 2), ("dot", 2, 2, 3, 3)]);
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// M6.403 (Encore's Library ▸ Add Item…, docs/encore-behavior.md 9.18): a file's Library kind by its contents.
    #[test]
    fn a_files_library_kind_is_told_by_its_contents() -> Result<(), Box<dyn Error>> {
        use super::write_flat_psd;
        use crate::{LibraryFileKind, library_file_kind};
        let dir = std::env::temp_dir().join(format!("disccraft-psd-kinds-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let raster = |name: &str| PsdLayer::Raster {
            name: name.to_owned(),
            rgba: solid(16, 12, [200, 100, 50, 255]),
            visible: true,
        };
        let group = |name: &str, children: Vec<PsdLayer>| PsdLayer::Group {
            name: name.to_owned(),
            id: None,
            children,
        };
        let button = |name: &str| group(&format!("(+) {name}"), vec![raster("art")]);
        let cases: Vec<(&str, Vec<PsdLayer>, LibraryFileKind)> = vec![
            (
                "pages",
                vec![
                    raster("Background"),
                    button("Play"),
                    group("(#) Page 1", vec![button("Back")]),
                ],
                LibraryFileKind::Menu,
            ),
            (
                "two",
                vec![raster("Background"), button("One"), button("Two")],
                LibraryFileKind::Menu,
            ),
            // A background and one button: a menu, whatever its size.
            (
                "one",
                vec![raster("Background"), button("Only")],
                LibraryFileKind::Menu,
            ),
            ("button", vec![button("Btn")], LibraryFileKind::Button),
            ("plain", vec![raster("Layer 1")], LibraryFileKind::Image),
            (
                "decorated",
                vec![raster("Background"), group("Deco", vec![raster("bar")])],
                LibraryFileKind::Image,
            ),
            (
                "set",
                vec![group("Deco", vec![raster("bar"), raster("dot")])],
                LibraryFileKind::LayerSet,
            ),
            (
                "replacement",
                vec![raster("(!) Photo")],
                LibraryFileKind::Replacement,
            ),
            (
                "two layers",
                vec![raster("a"), raster("b")],
                LibraryFileKind::Image,
            ),
        ];
        for (name, layers, kind) in cases {
            let path = dir.join(format!("{name}.psd"));
            write_layered_psd(&path, 16, 12, &layers)?;
            assert_eq!(library_file_kind(&path)?, kind, "{name}");
        }
        // M6.1324: a flat PSD (its one layer its Background) is a background, as in Encore's Library; one opaque layer
        // with a transparency channel stays a picture.
        let flat = dir.join("flat.psd");
        write_flat_psd(&flat, 16, 12, &[90; 16 * 12 * 4])?;
        assert_eq!(library_file_kind(&flat)?, LibraryFileKind::Background);
        assert!(crate::is_background_picture(&flat) && crate::bottom_is_background(&flat));
        let plain = dir.join("plain.psd");
        assert!(!crate::is_background_picture(&plain) && !crate::bottom_is_background(&plain));
        assert!(crate::is_background_picture(&dir.join("photo.png")));
        // Any other file is a picture (it is not read).
        assert_eq!(
            library_file_kind(&dir.join("photo.png"))?,
            LibraryFileKind::Image
        );
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// M10.49: a button set's PSD layer id is written and read back, so a menu knows the set again after the PSD is
    /// edited (Photoshop keeps the id while the set is moved or renamed).
    #[test]
    fn a_button_sets_layer_id_is_kept() -> Result<(), Box<dyn Error>> {
        let dir = std::env::temp_dir().join(format!("disccraft-psd-lyid-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let path = dir.join("menu.psd");
        let (w, h) = (8_usize, 4_usize);
        let mut block = vec![0u8; w * h * 4];
        for px in block.chunks_mut(4).take(8) {
            px.copy_from_slice(&[255, 255, 255, 255]);
        }
        let set = |name: &str, id: Option<u32>| PsdLayer::Group {
            name: name.to_owned(),
            id,
            children: vec![PsdLayer::Raster {
                name: "art".to_owned(),
                rgba: block.clone(),
                visible: true,
            }],
        };
        write_layered_psd(
            &path,
            8,
            4,
            &[set("(+) Play", Some(41)), set("(+) Scenes", Some(7))],
        )?;
        let menu = load_psd_menu(&path)?;
        let ids: Vec<(&str, Option<u32>)> = menu
            .buttons
            .iter()
            .map(|button| (button.name.as_str(), button.layer_id))
            .collect();
        assert_eq!(ids, [("Play", Some(41)), ("Scenes", Some(7))]);
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// M6.398: a type layer is written as Photoshop's editable type (its text, family, PostScript name, size,
    /// colour, alignment, box and transform, its drop shadow as a layer style) and shows the pixels it was given
    /// until it is edited.
    #[test]
    fn a_type_layer_is_editable_text_showing_the_given_pixels() -> Result<(), Box<dyn Error>> {
        use super::{PsdCharStyle, PsdShadow, PsdText, PsdTextAlign};
        use photocraft_doc::text::{TextAlign, TextShape};
        use photocraft_doc::{Effect, LayerContent};
        let dir = std::env::temp_dir().join(format!("disccraft-psd-type-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let path = dir.join("type.psd");
        let (w, h) = (64_usize, 48_usize);
        // The look: a white bar where the text is drawn.
        let mut look = vec![0u8; w * h * 4];
        for y in 10..20 {
            for x in 8..40 {
                let i = (y * w + x) * 4;
                look[i..i + 4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
        let style = PsdCharStyle {
            family: "Arial".to_owned(),
            style: Some("Bold".to_owned()),
            postscript: Some("Arial-BoldMT".to_owned()),
            size: 12.0,
            color: [255, 255, 255],
            faux_bold: false,
            faux_italic: false,
            underline: false,
            strikethrough: false,
            caps: Default::default(),
            script: Default::default(),
            tracking: 0.0,
            baseline_shift: 0.0,
        };
        let red = PsdCharStyle {
            color: [255, 0, 0],
            ..style.clone()
        };
        let text = PsdText {
            text: "Play all".to_owned(),
            style,
            runs: vec![(5..8, red)],
            align: PsdTextAlign::Center,
            vertical: false,
            area: Some([0.0, 0.0, 40.0, 20.0]),
            transform: [1.0, 0.0, 0.0, 1.0, 8.0, 10.0],
            antialias: Default::default(),
            shadow: Some(PsdShadow {
                color: [0, 0, 0],
                opacity: 0.5,
                angle: 120.0,
                distance: 3.0,
                size: 2.0,
                spread: 0.0,
            }),
        };
        write_layered_psd(
            &path,
            64,
            48,
            &[PsdLayer::Text {
                name: "Play all".to_owned(),
                rgba: look,
                visible: true,
                text: Box::new(text),
            }],
        )?;
        let doc = crate::import_document(&path, &std::fs::read(&path)?)?;
        let layer = doc.layers.first().ok_or("layer")?;
        let LayerContent::Text(typed) = &layer.content else {
            return Err("not a type layer".into());
        };
        assert_eq!(typed.text.trim_end(), "Play all");
        assert_eq!(typed.font_family, "Arial");
        assert!((typed.size_pt - 12.0).abs() < 0.01);
        let runs = typed.char_runs();
        assert_eq!(runs.iter().map(|run| run.len).collect::<Vec<_>>(), [5, 3]);
        let last = runs.last().ok_or("run")?;
        assert_eq!(last.style.postscript_name.as_deref(), Some("Arial-BoldMT"));
        assert_eq!(last.style.color.to_rgba8(), [255, 0, 0, 255]);
        assert_eq!(
            typed.paragraph_runs().first().map(|run| run.style.align),
            Some(TextAlign::Center)
        );
        assert!(
            matches!(typed.shape, TextShape::Box { width, height, .. } if (width - 40.0).abs() < 0.01 && (height - 20.0).abs() < 0.01),
            "{:?}",
            typed.shape
        );
        assert!(
            (typed.transform.m[4] - 8.0).abs() < 0.01 && (typed.transform.m[5] - 10.0).abs() < 0.01
        );
        assert!(layer.effects.enabled);
        assert!(matches!(
            layer.effects.items.first(),
            Some(Effect::DropShadow(shadow)) if (shadow.distance - 3.0).abs() < 0.01 && !shadow.use_global_light
        ));
        // The given pixels are what the layer shows (the shadow is drawn beside them).
        let image = load_image(&path)?;
        let at = |x: usize, y: usize| {
            let i = (y * w + x) * 4;
            image
                .rgba
                .get(i..i + 4)
                .map(|px| [px[0], px[1], px[2], px[3]])
        };
        assert_eq!(at(20, 15), Some([255, 255, 255, 255]));
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// M6.1254: the sets of deleted buttons are left out of the PSD written again, by layer id (a set of the same
    /// name with another id stays) or, without an id, by name; on a page, only in its `(#)` group.
    #[test]
    fn removed_sets_are_left_out() -> Result<(), Box<dyn Error>> {
        use super::{PsdAdditions, PsdRemovedSet, write_psd_over};
        use crate::psd_layer_tree;
        let dir = disccraft_test_support::TempDir::new("psd-removed")?;
        let (w, h) = (32_usize, 24_usize);
        let raster = |name: &str| PsdLayer::Raster {
            name: name.to_owned(),
            rgba: solid(w, h, [255, 255, 255, 255]),
            visible: true,
        };
        let set = |name: &str, id: Option<u32>| PsdLayer::Group {
            name: format!("(+) {name}"),
            id,
            children: vec![raster(name)],
        };
        let source = dir.join("sets.psd");
        write_layered_psd(
            &source,
            32,
            24,
            &[
                raster("背景"),
                set("One", Some(21)),
                set("Two", Some(22)),
                set("Two", Some(23)),
                set("Named", None),
                PsdLayer::Group {
                    name: "(#) Page".to_owned(),
                    id: None,
                    children: vec![set("Named", None), set("Kept", Some(24))],
                },
            ],
        )?;
        let out = dir.join("out.psd");
        let removed = |id: Option<u32>, name: &str| PsdRemovedSet {
            id,
            name: name.to_owned(),
        };
        write_psd_over(
            &source,
            &out,
            (32, 24),
            &[
                PsdAdditions {
                    page: 0,
                    removed: vec![removed(Some(22), "Two"), removed(None, "Named")],
                    ..PsdAdditions::default()
                },
                PsdAdditions {
                    page: 1,
                    removed: vec![removed(Some(99), "Kept")],
                    ..PsdAdditions::default()
                },
            ],
        )?;
        let tree = psd_layer_tree(&out)?;
        let names = |nodes: &[crate::PsdTreeNode]| -> Vec<String> {
            nodes.iter().map(|node| node.name.clone()).collect()
        };
        assert_eq!(
            names(&tree),
            ["(#) Page", "(+) Two", "(+) One", "背景"],
            "Two of id 22 and the top level's Named left out"
        );
        assert_eq!(
            tree.first().map(|page| names(&page.children)),
            Some(vec!["(+) Kept".to_owned(), "(+) Named".to_owned()]),
            "the page's Named stays; Kept is not id 99"
        );
        Ok(())
    }

    /// M6.1259: the sets of buttons converted to objects are written as plain groups, as Encore's Convert to Object
    /// leaves them in its copy of the PSD (docs/encore-behavior.md 9.43): by layer id or, without one, by name; named
    /// without the `(+)`, their `(=n)` layers shown (in a group inside too) and the rest as it was; on a page, only in
    /// its `(#)` group. Read again, they are no buttons, and their `(=n)` layers are part of the menu's picture, while
    /// a button set's stay hidden. Before, the sets were written as they were: buttons again once read.
    #[test]
    fn object_sets_are_written_as_plain_groups() -> Result<(), Box<dyn Error>> {
        use super::{PsdAdditions, PsdObjectSet, PsdRemovedSet, SetPlace, write_psd_over};
        use crate::{PsdTreeNode, load_menu_pages, load_set_as_object, psd_layer_tree};
        let dir = disccraft_test_support::TempDir::new("psd-objects")?;
        let (w, h) = (32_usize, 24_usize);
        // A layer of the canvas drawing `colour` over rows `rows` and columns `columns`.
        let fill =
            |rows: std::ops::Range<usize>, columns: std::ops::Range<usize>, colour: [u8; 4]| {
                let mut rgba = vec![0_u8; w * h * 4];
                for y in rows {
                    for x in columns.clone() {
                        if let Some(pixel) = rgba.get_mut((y * w + x) * 4..(y * w + x) * 4 + 4) {
                            pixel.copy_from_slice(&colour);
                        }
                    }
                }
                rgba
            };
        let raster = |name: &str, rgba: Vec<u8>, visible: bool| PsdLayer::Raster {
            name: name.to_owned(),
            rgba,
            visible,
        };
        let white = [255, 255, 255, 255];
        // A set at columns `x`..`x + 8`: its art over rows `top`..`top + 4`, a hidden (=1) layer two rows under it.
        let set = |name: &str, id: Option<u32>, (x, top): (usize, usize), colour: [u8; 4]| {
            PsdLayer::Group {
                name: format!("(+) {name}"),
                id,
                children: vec![
                    raster("art", fill(top..top + 4, x..x + 8, colour), true),
                    raster("(=1) hl", fill(top + 5..top + 7, x..x + 8, white), false),
                ],
            }
        };
        let mut one = set("One", Some(21), (2, 2), [255, 0, 0, 255]);
        if let PsdLayer::Group { children, .. } = &mut one {
            children.push(PsdLayer::Group {
                name: "inner".to_owned(),
                id: None,
                children: vec![raster("(=2) inner", fill(9..10, 2..10, white), false)],
            });
        }
        let source = dir.join("sets.psd");
        write_layered_psd(
            &source,
            32,
            24,
            &[
                raster("背景", fill(0..h, 0..w, [0, 0, 0, 255]), true),
                one,
                set("Two", Some(22), (20, 2), [0, 0, 255, 255]),
                set("Named", None, (2, 13), [255, 255, 0, 255]),
                PsdLayer::Group {
                    name: "(#) Page".to_owned(),
                    id: None,
                    children: vec![
                        set("Named", None, (20, 13), [0, 255, 0, 255]),
                        set("Kept", Some(24), (12, 13), [0, 255, 255, 255]),
                    ],
                },
            ],
        )?;

        // Before it is written: the set as an object shows its (=n) layers; its button's picture does not.
        let pages = load_menu_pages(&source)?;
        let sets = pages.buttons.first().ok_or("no sets")?;
        let names: Vec<&str> = sets.iter().map(|set| set.name.as_str()).collect();
        assert_eq!(names, ["One", "Two", "Named"]);
        let at = |image: &crate::Image8, (x, y): (usize, usize)| -> Option<[u8; 4]> {
            let i = (y * usize::try_from(image.width).ok()? + x) * 4;
            Some([
                *image.rgba.get(i)?,
                *image.rgba.get(i + 1)?,
                *image.rgba.get(i + 2)?,
                *image.rgba.get(i + 3)?,
            ])
        };
        // One by its id, Named by its name: the (=1) layer's row is the seventh of each set's place.
        for set in [&sets[0], &sets[2]] {
            let object =
                load_set_as_object(&source, 0, set, (&[], &[], &[]), false)?.ok_or("no object")?;
            assert_eq!(
                (object.width, object.height),
                (set.bounds[2], set.bounds[3])
            );
            let bar = (3, 6);
            assert_eq!(at(&object, bar), Some(white), "{}", set.name);
            assert_eq!(at(&set.picture, bar).map(|pixel| pixel[3]), Some(0));
        }
        let gone = crate::PsdButtonPicture {
            layer_id: Some(99),
            ..sets[1].clone()
        };
        assert_eq!(
            load_set_as_object(&source, 0, &gone, (&[], &[], &[]), false)?,
            None
        );

        let out = dir.join("out.psd");
        let named = |id: Option<u32>, name: &str| PsdObjectSet {
            set: PsdRemovedSet {
                id,
                name: name.to_owned(),
            },
            place: None,
            frame_picture: None,
        };
        write_psd_over(
            &source,
            &out,
            (32, 24),
            &[
                PsdAdditions {
                    page: 0,
                    objects: vec![named(Some(21), "One"), named(None, "Named")],
                    ..PsdAdditions::default()
                },
                PsdAdditions {
                    page: 1,
                    objects: vec![named(Some(99), "Kept")],
                    ..PsdAdditions::default()
                },
            ],
        )?;
        let tree = psd_layer_tree(&out)?;
        let names = |nodes: &[PsdTreeNode]| -> Vec<(String, bool)> {
            nodes
                .iter()
                .map(|node| (node.name.clone(), node.visible))
                .collect()
        };
        let top: Vec<String> = names(&tree).into_iter().map(|(name, _)| name).collect();
        assert_eq!(top, ["(#) Page", "Named", "(+) Two", "One", "背景"]);
        let node = |name: &str| tree.iter().find(|node| node.name == name);
        assert_eq!(
            node("One").map(|one| names(&one.children)),
            Some(vec![
                ("inner".to_owned(), true),
                ("(=1) hl".to_owned(), true),
                ("art".to_owned(), true)
            ])
        );
        assert_eq!(
            node("One")
                .and_then(|one| one.children.first())
                .map(|inner| names(&inner.children)),
            Some(vec![("(=2) inner".to_owned(), true)])
        );
        assert_eq!(
            node("(+) Two").map(|two| names(&two.children)),
            Some(vec![
                ("(=1) hl".to_owned(), false),
                ("art".to_owned(), true)
            ])
        );
        let page: Vec<String> = node("(#) Page")
            .map(|page| names(&page.children))
            .unwrap_or_default()
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(
            page,
            ["(+) Kept", "(+) Named"],
            "the page's Named stays; Kept is not id 99"
        );
        // The layers panel's view of a converted set before it was written: the same.
        let before = psd_layer_tree(&source)?;
        let converted = before
            .iter()
            .find(|node| node.name == "(+) One")
            .map(PsdTreeNode::as_object)
            .ok_or("no One")?;
        assert_eq!(
            Some(&converted.children),
            node("One").map(|one| &one.children)
        );
        assert_eq!((converted.name.as_str(), converted.button), ("One", None));

        // Read again: Two is the page's only button, and One's and Named's (=n) layers are part of the picture.
        let pages = load_menu_pages(&out)?;
        let names: Vec<&str> = pages
            .buttons
            .first()
            .into_iter()
            .flatten()
            .map(|set| set.name.as_str())
            .collect();
        assert_eq!(names, ["Two"]);
        assert_eq!(at(&pages.shared, (5, 8)), Some(white), "One's (=1) layer");
        assert_eq!(at(&pages.shared, (5, 9)), Some(white), "One's (=2) layer");
        assert_eq!(
            at(&pages.shared, (5, 19)),
            Some(white),
            "Named's (=1) layer"
        );
        let two = pages
            .buttons
            .first()
            .and_then(|sets| sets.first())
            .ok_or("no Two")?;
        assert_eq!(
            at(&pages.shared, (24, 8)),
            Some([0, 0, 0, 255]),
            "Two's (=1) layer"
        );
        assert_eq!(at(&two.picture, (4, 6)).map(|pixel| pixel[3]), Some(0));

        // M6.1263: an object goes where its button had it (here moved 12 to the right), its (=n) layers with it.
        let moved = dir.join("moved.psd");
        write_psd_over(
            &source,
            &moved,
            (32, 24),
            &[PsdAdditions {
                page: 0,
                objects: vec![PsdObjectSet {
                    place: Some(SetPlace {
                        set: [1.0, 0.0, 0.0, 1.0, 12.0, 0.0],
                        frame: None,
                    }),
                    ..named(Some(21), "One")
                }],
                ..PsdAdditions::default()
            }],
        )?;
        let pages = load_menu_pages(&moved)?;
        assert_eq!(
            at(&pages.shared, (5, 8)),
            Some([0, 0, 0, 255]),
            "not where the PSD has it"
        );
        assert_eq!(at(&pages.shared, (17, 8)), Some(white), "its (=1) layer");
        assert_eq!(at(&pages.shared, (17, 9)), Some(white), "its (=2) layer");
        assert_eq!(
            at(&pages.shared, (17, 3)),
            Some([255, 0, 0, 255]),
            "its art"
        );
        Ok(())
    }

    /// M6.399: written over a PSD with pages, the additions go into the page's `(#)` group (a button's new text
    /// into its set there, a button without one as a new set) and every layer of the PSD stays. M6.401: a page the
    /// PSD has no group for becomes a new `(#)` group over the others; a canvas of another size keeps its size and
    /// layers, the additions scaled to it (it was flattened into the frame).
    #[test]
    fn additions_go_over_their_page_of_the_psd() -> Result<(), Box<dyn Error>> {
        use super::{PsdAdditions, PsdButtonAddition, write_psd_over};
        use crate::psd_layer_tree;
        let dir = std::env::temp_dir().join(format!("disccraft-psd-pages-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let (w, h) = (32_usize, 24_usize);
        let raster = |name: &str| PsdLayer::Raster {
            name: name.to_owned(),
            rgba: solid(w, h, [255, 255, 255, 255]),
            visible: true,
        };
        let set = |name: &str| PsdLayer::Group {
            name: format!("(+) {name}"),
            id: None,
            children: vec![raster(name)],
        };
        let source = dir.join("pages.psd");
        write_layered_psd(
            &source,
            32,
            24,
            &[
                raster("背景"),
                set("Play"),
                PsdLayer::Group {
                    name: "(#) One".to_owned(),
                    id: None,
                    children: vec![set("Next")],
                },
                PsdLayer::Group {
                    name: "(#) Two".to_owned(),
                    id: None,
                    children: vec![set("Back"), raster("art")],
                },
            ],
        )?;
        let additions = PsdAdditions {
            page: 2,
            removed: Vec::new(),
            objects: Vec::new(),
            eyes: Vec::new(),
            locks: Vec::new(),
            places: Vec::new(),
            sets: Vec::new(),
            replacements: Vec::new(),
            name: "ページ 2".to_owned(),
            layers: vec![raster("added text")],
            buttons: vec![
                PsdButtonAddition {
                    id: None,
                    name: "Back".to_owned(),
                    into: vec![raster("Back again")],
                    set: set("unused"),
                    place: None,
                },
                PsdButtonAddition {
                    id: None,
                    name: "Extra".to_owned(),
                    into: vec![raster("unused")],
                    set: set("Extra"),
                    place: None,
                },
            ],
        };
        let out = dir.join("out.psd");
        write_psd_over(&source, &out, (32, 24), std::slice::from_ref(&additions))?;
        let tree = psd_layer_tree(&out)?;
        let names = |nodes: &[crate::PsdTreeNode]| -> Vec<String> {
            nodes.iter().map(|node| node.name.clone()).collect()
        };
        assert_eq!(names(&tree), ["(#) Two", "(#) One", "(+) Play", "背景"]);
        let two = tree.first().ok_or("page two")?;
        assert_eq!(
            names(&two.children),
            ["(+) Extra", "added text", "art", "(+) Back"]
        );
        let back = two.children.last().ok_or("Back set")?;
        assert_eq!(names(&back.children), ["Back again", "Back"]);

        // A page added later (the PSD has two page groups): a new group over them, with its sets.
        let added = PsdAdditions {
            page: 3,
            removed: Vec::new(),
            objects: Vec::new(),
            eyes: Vec::new(),
            locks: Vec::new(),
            places: Vec::new(),
            sets: Vec::new(),
            replacements: Vec::new(),
            name: "ページ 3".to_owned(),
            layers: Vec::new(),
            buttons: vec![PsdButtonAddition {
                id: None,
                name: "More".to_owned(),
                into: Vec::new(),
                set: set("More"),
                place: None,
            }],
        };
        write_psd_over(&source, &out, (32, 24), &[additions.clone(), added])?;
        let tree = psd_layer_tree(&out)?;
        assert_eq!(
            names(&tree),
            ["(#) ページ 3", "(#) Two", "(#) One", "(+) Play", "背景"]
        );
        assert_eq!(tree.first().map(|page| page.page), Some(Some(3)));
        assert_eq!(
            tree.first().map(|page| names(&page.children)),
            Some(vec!["(+) More".to_owned()])
        );

        // Drawn on a frame of another size (a 1920x1080 PSD in a 720x576 project): the PSD keeps its size and
        // layers, the additions scaled to it.
        let half = PsdAdditions {
            page: 0,
            removed: Vec::new(),
            objects: Vec::new(),
            eyes: Vec::new(),
            locks: Vec::new(),
            places: Vec::new(),
            sets: Vec::new(),
            replacements: Vec::new(),
            name: String::new(),
            layers: vec![PsdLayer::Raster {
                name: "added".to_owned(),
                rgba: {
                    // A 16x12 frame, its left half drawn.
                    let mut rgba = vec![0u8; 16 * 12 * 4];
                    for (index, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                        if index % 16 < 8 {
                            pixel.copy_from_slice(&[255, 0, 0, 255]);
                        }
                    }
                    rgba
                },
                visible: true,
            }],
            buttons: Vec::new(),
        };
        let other = dir.join("other.psd");
        write_psd_over(&source, &other, (16, 12), &[half])?;
        let tree = psd_layer_tree(&other)?;
        assert_eq!(
            names(&tree),
            ["added", "(#) Two", "(#) One", "(+) Play", "背景"]
        );
        // Red over the white layers on the left half of the 32x24 canvas.
        let image = load_image(&other)?;
        assert_eq!((image.width, image.height), (32, 24));
        let at = |x: usize, y: usize| {
            let i = (y * w + x) * 4;
            image.rgba.get(i..i + 3).map(<[u8]>::to_vec)
        };
        assert_eq!(
            (at(2, 5), at(12, 20)),
            (Some(vec![255, 0, 0]), Some(vec![255, 0, 0]))
        );
        assert_eq!(
            (at(17, 5), at(30, 20)),
            (Some(vec![255, 255, 255]), Some(vec![255, 255, 255]))
        );
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// M6.1285: additions drawn on a frame the PSD lies in part of (a 32 x 24 PSD over the middle of a 40 x 24 frame,
    /// 4 pixels of black at each side) go onto the canvas from there: what is drawn over the left half of the PSD is
    /// over the left half of its canvas, and a type layer's place moves with it.
    #[test]
    fn additions_go_onto_the_part_of_the_frame_the_psd_lies_in() -> Result<(), Box<dyn Error>> {
        use super::{PsdAdditions, PsdText, write_psd_over_at};
        let dir = disccraft_test_support::TempDir::new("photo-psd-over-at")?;
        let source = dir.path().join("fitted.psd");
        write_layered_psd(
            &source,
            32,
            24,
            &[PsdLayer::Raster {
                name: "背景".to_owned(),
                rgba: solid(32, 24, [255, 255, 255, 255]),
                visible: true,
            }],
        )?;
        // Red over x 4 to 20 of the frame: the canvas's left half.
        let mut rgba = vec![0u8; 40 * 24 * 4];
        for (index, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            if (4..20).contains(&(index % 40)) {
                pixel.copy_from_slice(&[255, 0, 0, 255]);
            }
        }
        let added = PsdAdditions {
            page: 0,
            removed: Vec::new(),
            objects: Vec::new(),
            eyes: Vec::new(),
            locks: Vec::new(),
            places: Vec::new(),
            sets: Vec::new(),
            replacements: Vec::new(),
            name: String::new(),
            layers: vec![PsdLayer::Raster {
                name: "added".to_owned(),
                rgba,
                visible: true,
            }],
            buttons: Vec::new(),
        };
        let written = dir.path().join("written.psd");
        write_psd_over_at(&source, &written, (40, 24), [4, 0, 32, 24], &[added])?;
        let image = load_image(&written)?;
        assert_eq!((image.width, image.height), (32, 24));
        let at = |x: usize, y: usize| {
            let i = (y * 32 + x) * 4;
            image.rgba.get(i..i + 3).map(<[u8]>::to_vec)
        };
        let (red, white) = (Some(vec![255, 0, 0]), Some(vec![255, 255, 255]));
        assert_eq!((at(0, 5), at(15, 20)), (red.clone(), red));
        assert_eq!((at(16, 5), at(31, 20)), (white.clone(), white));
        // A type layer's place from the frame's (x 12) to the canvas's (x 8).
        let text = PsdLayer::Text {
            name: "words".to_owned(),
            rgba: vec![0u8; 40 * 24 * 4],
            visible: true,
            text: Box::new(PsdText {
                text: "Play".to_owned(),
                style: super::PsdCharStyle {
                    family: "Arial".to_owned(),
                    style: None,
                    postscript: None,
                    size: 12.0,
                    color: [255, 255, 255],
                    faux_bold: false,
                    faux_italic: false,
                    underline: false,
                    strikethrough: false,
                    caps: Default::default(),
                    script: Default::default(),
                    tracking: 0.0,
                    baseline_shift: 0.0,
                },
                runs: Vec::new(),
                align: super::PsdTextAlign::Left,
                vertical: false,
                area: None,
                transform: [1.0, 0.0, 0.0, 1.0, 12.0, 6.0],
                antialias: Default::default(),
                shadow: None,
            }),
        };
        let scaled = super::scale_layer(&text, ((40, 24), [4, 0, 32, 24]), (32, 24), 40 * 24 * 4)?;
        let PsdLayer::Text { text, .. } = scaled else {
            return Err("not a type layer".into());
        };
        assert_eq!(text.transform, [1.0, 0.0, 0.0, 1.0, 8.0, 6.0]);
        // A canvas that lies nowhere is refused.
        let nowhere = dir.path().join("nowhere.psd");
        assert!(write_psd_over_at(&source, &nowhere, (40, 24), [4, 0, 0, 24], &[]).is_err());
        Ok(())
    }

    /// M6.401: scaled up, a layer keeps its faint corner marks (alpha 1); scaled down, an area of faint pixels
    /// keeps alpha 1 at least.
    #[test]
    fn scaled_layers_keep_their_faint_marks() {
        // A 4x4 canvas with one faint pixel at the top left.
        let mut rgba = vec![0u8; 4 * 4 * 4];
        if let Some(alpha) = rgba.get_mut(3) {
            *alpha = 1;
        }
        let grown = super::resample_region(&rgba, (4, 4), [0, 0, 4, 4], (8, 8));
        assert_eq!(grown.get(3), Some(&1));
        assert!(
            grown
                .as_chunks::<4>()
                .0
                .iter()
                .skip(2)
                .all(|pixel| pixel[3] <= 1)
        );
        let shrunk = super::resample_region(&rgba, (4, 4), [0, 0, 4, 4], (2, 2));
        assert_eq!(shrunk.get(3), Some(&1));
        assert_eq!(shrunk.get(7), Some(&0));
    }

    /// M6.589: a button set whose button was moved and resized in DiscCraft goes there in the written PSD: its
    /// pixels, its type layer (its transform and Photoshop's own block) and its video frame (moved on its own), so
    /// the PSD read again has the button where DiscCraft has it. A set given no place stays where it is.
    #[test]
    fn a_moved_buttons_set_goes_where_the_button_is() -> Result<(), Box<dyn Error>> {
        use super::{
            PsdAdditions, PsdButtonAddition, PsdCharStyle, PsdText, PsdTextAlign, SetPlace,
        };
        use photocraft_doc::LayerContent;
        let dir = std::env::temp_dir().join(format!("disccraft-psd-place-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let (w, h) = (720_usize, 480_usize);
        let filled = |x0: usize, y0: usize, x1: usize, y1: usize, color: [u8; 4]| {
            let mut rgba = vec![0u8; w * h * 4];
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = (y * w + x) * 4;
                    rgba[i..i + 4].copy_from_slice(&color);
                }
            }
            rgba
        };
        let style = PsdCharStyle {
            family: "Arial".to_owned(),
            style: None,
            postscript: Some("ArialMT".to_owned()),
            size: 20.0,
            color: [255, 255, 255],
            faux_bold: false,
            faux_italic: false,
            underline: false,
            strikethrough: false,
            caps: Default::default(),
            script: Default::default(),
            tracking: 0.0,
            baseline_shift: 0.0,
        };
        let text = PsdText {
            text: "Play".to_owned(),
            style,
            runs: Vec::new(),
            align: PsdTextAlign::Left,
            vertical: false,
            area: Some([0.0, 0.0, 80.0, 24.0]),
            transform: [1.0, 0.0, 0.0, 1.0, 110.0, 210.0],
            antialias: Default::default(),
            shadow: None,
        };
        let set = |id: u32, name: &str, x: usize, with_text: bool| {
            let mut children = vec![
                PsdLayer::Raster {
                    name: "(%) video".to_owned(),
                    rgba: filled(x, 80, x + 200, 200, [128, 128, 128, 255]),
                    visible: true,
                },
                PsdLayer::Raster {
                    name: format!("{name} bar"),
                    rgba: filled(x + 20, 240, x + 180, 250, [200, 50, 50, 255]),
                    visible: true,
                },
            ];
            if with_text {
                children.push(PsdLayer::Text {
                    name: name.to_owned(),
                    rgba: filled(x + 10, 210, x + 90, 234, [255, 255, 255, 255]),
                    visible: true,
                    text: Box::new(text.clone()),
                });
            }
            PsdLayer::Group {
                name: format!("(+) {name}"),
                id: Some(id),
                children,
            }
        };
        let source = dir.join("sets.psd");
        write_layered_psd(
            &source,
            w as u32,
            h as u32,
            &[
                PsdLayer::Raster {
                    name: "Background".to_owned(),
                    rgba: [20, 20, 60, 255].repeat(w * h),
                    visible: true,
                },
                set(10, "Play", 100, true),
                set(11, "Stay", 400, false),
            ],
        )?;
        let read = load_psd_menu(&source)?;
        let play = read.buttons.first().ok_or("button")?;
        let from = [play.x, play.y, play.width, play.height].map(f64::from);
        let frame_from = play.thumbnail.ok_or("frame")?.map(f64::from);
        let stay = read.buttons.get(1).ok_or("button")?.clone();

        // Moved 100 to the right and 20 down and made half as large again; its video frame 30 further right.
        let to = [
            from[0] + 100.0,
            from[1] + 20.0,
            from[2] * 1.5,
            from[3] * 1.5,
        ];
        let scaled = |x: f64, y: f64| (to[0] + (x - from[0]) * 1.5, to[1] + (y - from[1]) * 1.5);
        let (fx, fy) = scaled(frame_from[0], frame_from[1]);
        let frame_to = [fx + 30.0, fy, frame_from[2] * 1.5, frame_from[3] * 1.5];
        let addition = |id: u32, name: &str, place: Option<SetPlace>| PsdButtonAddition {
            id: Some(id),
            name: name.to_owned(),
            into: Vec::new(),
            set: PsdLayer::Group {
                name: format!("(+) {name}"),
                id: None,
                children: Vec::new(),
            },
            place,
        };
        let written = dir.join("written.psd");
        super::write_psd_over(
            &source,
            &written,
            (w as u32, h as u32),
            &[PsdAdditions {
                page: 0,
                removed: Vec::new(),
                objects: Vec::new(),
                eyes: Vec::new(),
                locks: Vec::new(),
                places: Vec::new(),
                sets: Vec::new(),
                replacements: Vec::new(),
                name: String::new(),
                layers: Vec::new(),
                buttons: vec![
                    addition(
                        10,
                        "Play",
                        SetPlace::boxes(from, to, Some((frame_from, frame_to))),
                    ),
                    addition(11, "Stay", None),
                ],
            }],
        )?;

        let again = load_psd_menu(&written)?;
        let moved = again.buttons.first().ok_or("button")?;
        let near = |a: u32, b: f64| (f64::from(a) - b).abs() <= 2.0;
        // The set covers its layers where they went: the frame (moved on its own), the text and the bar scaled.
        let place = |[x0, y0, x1, y1]: [f64; 4]| {
            let (a, b) = scaled(x0, y0);
            let (c, d) = scaled(x1, y1);
            [a, b, c, d]
        };
        let text_at = place([110.0, 210.0, 190.0, 234.0]);
        let bar_at = place([120.0, 240.0, 280.0, 250.0]);
        let frame_at = [
            frame_to[0],
            frame_to[1],
            frame_to[0] + frame_to[2],
            frame_to[1] + frame_to[3],
        ];
        let union = [text_at, bar_at, frame_at].iter().fold(
            [f64::MAX, f64::MAX, f64::MIN, f64::MIN],
            |[a, b, c, d], [x0, y0, x1, y1]| [a.min(*x0), b.min(*y0), c.max(*x1), d.max(*y1)],
        );
        assert!(
            near(moved.x, union[0])
                && near(moved.y, union[1])
                && near(moved.width, union[2] - union[0])
                && near(moved.height, union[3] - union[1]),
            "{moved:?} for {union:?}"
        );
        // The bar is drawn where it went, and nothing is left where it was.
        let image = load_image(&written)?;
        let pixel = |x: f64, y: f64| {
            // Inside the 720 x 480 canvas; `as` is exact there.
            let i = (y as usize * w + x as usize) * 4;
            [image.rgba[i], image.rgba[i + 1], image.rgba[i + 2]]
        };
        let red = pixel((bar_at[0] + bar_at[2]) / 2.0, (bar_at[1] + bar_at[3]) / 2.0);
        assert!(red[0] > 150 && red[1] < 100, "{red:?}");
        assert_eq!(pixel(200.0, 245.0), [20, 20, 60], "the bar's old place");
        let frame = moved.thumbnail.ok_or("frame")?;
        assert!(
            frame.iter().zip(frame_to).all(|(a, b)| near(*a, b)),
            "{frame:?} for {frame_to:?}"
        );
        let left = again.buttons.get(1).ok_or("button")?;
        assert_eq!(
            (left.x, left.y, left.width, left.height, left.thumbnail),
            (stay.x, stay.y, stay.width, stay.height, stay.thumbnail),
            "the set given no place stays"
        );

        // The type layer: its transform and Photoshop's block both moved and scaled.
        let doc = crate::import_document(&written, &std::fs::read(&written)?)?;
        let mut typed = None;
        fn find(layers: &[photocraft_doc::Layer], out: &mut Option<photocraft_doc::TextLayer>) {
            for layer in layers {
                match &layer.content {
                    LayerContent::Text(text) if out.is_none() => *out = Some(text.clone()),
                    LayerContent::Group(group) => find(&group.children, out),
                    _ => {}
                }
            }
        }
        find(&doc.layers, &mut typed);
        let typed = typed.ok_or("no type layer")?;
        let (tx, ty) = scaled(110.0, 210.0);
        let m = typed.transform.m;
        assert!(
            (m[0] - 1.5).abs() < 0.01 && (m[3] - 1.5).abs() < 0.01,
            "scaled: {m:?}"
        );
        assert!(
            (m[4] - tx).abs() < 0.5 && (m[5] - ty).abs() < 0.5,
            "moved: {m:?} for ({tx}, {ty})"
        );
        let block = typed
            .psd_raw
            .as_deref()
            .and_then(|raw| photocraft_text::psd::parse_tysh(raw))
            .ok_or("no TySh")?;
        assert!(
            (block.transform.m[4] - tx).abs() < 0.5 && (block.transform.m[0] - 1.5).abs() < 0.01,
            "{:?}",
            block.transform
        );
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// `path`'s document written again at `to` with the colour profile `profile`.
    fn with_profile(
        path: &std::path::Path,
        to: &std::path::Path,
        profile: &[u8],
    ) -> Result<(), Box<dyn Error>> {
        let (mut doc, _) = crate::load_document(path)?;
        doc.icc_profile = Some(profile.to_vec().into());
        super::save(&doc, to)?;
        Ok(())
    }

    /// M6.1507: what DiscCraft writes over a PSD with a colour profile of its own (Adobe RGB) is written in the
    /// document's colours, so that it looks as chosen there and read back: a picture's pixels, and a type layer's pixels
    /// and colours (its text's, a run's, its drop shadow's). A button's highlight layer keeps its numbers (Encore takes
    /// its colours by them), and a document in sRGB, or without a profile, takes the numbers as they are. The document
    /// keeps its profile. (Before: the numbers as they are in each, the Adobe RGB document's red read back as
    /// [233, 35, 35].)
    #[test]
    fn additions_over_a_psd_of_other_colours_look_as_chosen() -> Result<(), Box<dyn Error>> {
        use super::{
            PsdAdditions, PsdButtonAddition, PsdCharStyle, PsdShadow, PsdText, write_psd_over,
        };
        use photocraft_doc::{Effect, LayerContent};
        const RED: [u8; 3] = [200, 40, 40];
        const GREEN: [u8; 3] = [40, 180, 60];
        const BLUE: [u8; 3] = [40, 60, 200];
        const SET: [u8; 3] = [230, 160, 40];
        const SHADOW: [u8; 3] = [90, 90, 90];
        let dir = disccraft_test_support::TempDir::new("photo-psd-over-profile")?;
        let (w, h) = (32_usize, 24_usize);
        let fill =
            |rows: std::ops::Range<usize>, columns: std::ops::Range<usize>, [r, g, b]: [u8; 3]| {
                let mut rgba = vec![0_u8; w * h * 4];
                for y in rows {
                    for x in columns.clone() {
                        if let Some(pixel) = rgba.get_mut((y * w + x) * 4..(y * w + x) * 4 + 4) {
                            pixel.copy_from_slice(&[r, g, b, 255]);
                        }
                    }
                }
                rgba
            };
        let style = PsdCharStyle {
            family: "Arial".to_owned(),
            style: None,
            postscript: None,
            size: 12.0,
            color: GREEN,
            faux_bold: false,
            faux_italic: false,
            underline: false,
            strikethrough: false,
            caps: Default::default(),
            script: Default::default(),
            tracking: 0.0,
            baseline_shift: 0.0,
        };
        let blue = PsdCharStyle {
            color: BLUE,
            ..style.clone()
        };
        let text = PsdText {
            text: "Go".to_owned(),
            style,
            runs: vec![(1..2, blue)],
            align: Default::default(),
            vertical: false,
            area: None,
            transform: [1.0, 0.0, 0.0, 1.0, 18.0, 8.0],
            antialias: Default::default(),
            shadow: Some(PsdShadow {
                color: SHADOW,
                opacity: 0.5,
                angle: 120.0,
                distance: 1.0,
                size: 0.0,
                spread: 0.0,
            }),
        };
        let additions = PsdAdditions {
            page: 0,
            removed: Vec::new(),
            objects: Vec::new(),
            eyes: Vec::new(),
            locks: Vec::new(),
            places: Vec::new(),
            sets: Vec::new(),
            replacements: Vec::new(),
            name: String::new(),
            layers: vec![
                PsdLayer::Raster {
                    name: "art".to_owned(),
                    rgba: fill(2..10, 2..14, RED),
                    visible: true,
                },
                PsdLayer::Text {
                    name: "Go".to_owned(),
                    rgba: fill(2..10, 18..30, GREEN),
                    visible: true,
                    text: Box::new(text),
                },
            ],
            buttons: vec![PsdButtonAddition {
                id: None,
                name: "Play".to_owned(),
                into: Vec::new(),
                set: PsdLayer::Group {
                    name: "(+) Play".to_owned(),
                    id: None,
                    children: vec![
                        PsdLayer::Raster {
                            name: "Play".to_owned(),
                            rgba: fill(14..22, 18..30, SET),
                            visible: true,
                        },
                        PsdLayer::Raster {
                            name: "(=1) hl".to_owned(),
                            rgba: fill(14..22, 18..30, [255, 0, 0]),
                            visible: false,
                        },
                    ],
                },
                place: None,
            }],
        };
        let plain = dir.path().join("plain.psd");
        write_layered_psd(
            &plain,
            32,
            24,
            &[PsdLayer::Raster {
                name: "背景".to_owned(),
                rgba: solid(w, h, [255, 255, 255, 255]),
                visible: true,
            }],
        )?;
        let adobe = craft_cms::Builtin::AdobeRgbCompat
            .profile()
            .to_bytes()
            .to_vec();
        let srgb = craft_cms::Builtin::Srgb.profile().to_bytes().to_vec();
        for (name, profile) in [
            ("adobe", Some(&adobe)),
            ("srgb", Some(&srgb)),
            ("none", None),
        ] {
            let source = dir.path().join(format!("{name}.psd"));
            match profile {
                Some(profile) => with_profile(&plain, &source, profile)?,
                None => {
                    std::fs::copy(&plain, &source)?;
                }
            }
            let out = dir.path().join(format!("{name} written.psd"));
            write_psd_over(&source, &out, (32, 24), std::slice::from_ref(&additions))?;
            let (doc, _) = crate::load_document(&out)?;
            assert_eq!(
                doc.icc_profile.as_ref().map(|kept| kept.as_slice()),
                profile.map(Vec::as_slice),
                "{name}: the profile"
            );
            let into = crate::still::IntoDocument::of(&doc);
            let numbers = |[r, g, b]: [u8; 3]| -> Vec<u8> {
                let [r, g, b] = into.colour([r, g, b]);
                vec![r, g, b]
            };
            if name == "adobe" {
                // Adobe RGB's numbers of the colours chosen.
                assert!(
                    numbers(RED)
                        .iter()
                        .zip(RED)
                        .any(|(own, red)| own.abs_diff(red) >= 10),
                    "{name}: {:?}",
                    numbers(RED)
                );
            } else {
                assert_eq!(numbers(RED), RED, "{name}");
            }
            let at = |image: &crate::Image8, x: usize, y: usize| {
                image
                    .rgba
                    .get((y * w + x) * 4..(y * w + x) * 4 + 3)
                    .map(<[u8]>::to_vec)
            };
            // The document's numbers.
            let own = crate::image_from_rgba8(crate::flatten(&doc).to_rgba8())?;
            assert_eq!(at(&own, 6, 5), Some(numbers(RED)), "{name}: the picture");
            assert_eq!(at(&own, 24, 5), Some(numbers(GREEN)), "{name}: the text");
            assert_eq!(at(&own, 24, 18), Some(numbers(SET)), "{name}: the button");
            let layer = doc
                .layers
                .iter()
                .find(|layer| layer.name == "Go")
                .ok_or("the type layer")?;
            let LayerContent::Text(typed) = &layer.content else {
                return Err("not a type layer".into());
            };
            let colours: Vec<Vec<u8>> = typed
                .char_runs()
                .iter()
                .map(|run| run.style.color.to_rgba8()[..3].to_vec())
                .collect();
            assert_eq!(colours, [numbers(GREEN), numbers(BLUE)], "{name}: the runs");
            assert!(
                matches!(
                    layer.effects.items.first(),
                    Some(Effect::DropShadow(shadow)) if shadow.color.to_rgba8()[..3] == numbers(SHADOW)
                ),
                "{name}: the shadow"
            );
            // Read back, as chosen; the highlight by its numbers.
            let menu = load_psd_menu(&out)?;
            for (x, y, chosen) in [(6, 5, RED), (24, 5, GREEN), (24, 18, SET)] {
                let shown = at(&menu.background, x, y);
                assert!(
                    shown.as_ref().is_some_and(|shown| shown
                        .iter()
                        .zip(chosen)
                        .all(|(shown, chosen)| shown.abs_diff(chosen) <= 2)),
                    "{name}: {shown:?} for {chosen:?}"
                );
            }
            let button = menu.buttons.first().ok_or("the button")?;
            assert_eq!(
                button
                    .subpicture
                    .as_ref()
                    .and_then(|subpicture| subpicture.colors[0]),
                Some([255, 0, 0]),
                "{name}: the highlight"
            );
        }
        Ok(())
    }

    /// M6.1525 (docs/encore-behavior.md 9.133): a layer's pixels made a picture over a box, the rest of the document as it
    /// was: the layer keeps its name, id, eye and place among the layers, its old pixels are gone, the other layers and
    /// what the document states of its pixels stay. An empty or too large box or picture, a box too far and a layer the
    /// document does not have (or a group) are refused, nothing written.
    #[test]
    fn a_layers_pixels_are_made_a_picture() -> Result<(), Box<dyn Error>> {
        use super::write_psd_with_layer_picture;
        use crate::{Image8, psd_layer_tree};
        let dir = disccraft_test_support::TempDir::new("photo-layer-picture")?;
        let path = dir.path().join("menu.psd");
        let mut photo = solid(72, 48, [0, 0, 0, 0]);
        let mut art = solid(72, 48, [0, 0, 0, 0]);
        for (index, pixel) in photo.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            if (40..60).contains(&(index % 72)) && (4..16).contains(&(index / 72)) {
                *pixel = [220, 40, 40, 255];
            }
        }
        for (index, pixel) in art.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            if (4..20).contains(&(index % 72)) && (30..40).contains(&(index / 72)) {
                *pixel = [255, 255, 255, 255];
            }
        }
        write_layered_psd(
            &path,
            72,
            48,
            &[
                PsdLayer::Raster {
                    name: "Background".to_owned(),
                    rgba: solid(72, 48, [0, 60, 120, 255]),
                    visible: true,
                },
                PsdLayer::Raster {
                    name: "(!) photo".to_owned(),
                    rgba: photo,
                    visible: true,
                },
                PsdLayer::Group {
                    name: "(+) Play".to_owned(),
                    id: None,
                    children: vec![PsdLayer::Raster {
                        name: "art".to_owned(),
                        rgba: art,
                        visible: true,
                    }],
                },
            ],
        )?;
        super::state_pixel_aspect(&path, (10, 11))?;
        let tree = psd_layer_tree(&path)?;
        let id = |name: &str| {
            (tree.iter())
                .find(|node| node.name == name)
                .and_then(|node| node.id)
                .ok_or("layer")
        };
        let photo = id("(!) photo")?;
        let play = id("(+) Play").ok();
        let still = Image8 {
            width: 2,
            height: 2,
            rgba: [250, 250, 0, 255].repeat(4),
        };
        let written = dir.path().join("written.psd");
        write_psd_with_layer_picture(&path, &written, photo, &still, [44, 6, 10, 8])?;
        let names = |tree: &[crate::PsdTreeNode]| {
            (tree.iter())
                .map(|node| (node.name.clone(), node.id))
                .collect::<Vec<_>>()
        };
        assert_eq!(names(&psd_layer_tree(&written)?), names(&tree));
        let shown = load_image(&written)?;
        let at = |x: usize, y: usize| {
            let i = (y * 72 + x) * 4;
            shown.rgba.get(i..i + 3).map(<[u8]>::to_vec)
        };
        assert_eq!(at(48, 10), Some(vec![250, 250, 0]), "the picture");
        assert_eq!(at(42, 10), Some(vec![0, 60, 120]), "the old pixels gone");
        assert_eq!(
            at(10, 35),
            Some(vec![255, 255, 255]),
            "the other layers kept"
        );
        assert_eq!(crate::stated_pixel_aspect(&written), Some((10, 11)));
        assert_eq!(
            load_psd_menu(&written)?.buttons,
            load_psd_menu(&path)?.buttons
        );

        let refused = dir.path().join("refused.psd");
        let empty = Image8 {
            width: 0,
            height: 0,
            rgba: Vec::new(),
        };
        let mut cases = vec![
            (photo, &still, [44, 6, 0, 8]),
            (photo, &still, [44, 6, 9_000, 8]),
            (photo, &still, [i64::MAX, 6, 10, 8]),
            (photo, &empty, [44, 6, 10, 8]),
            (9_999, &still, [44, 6, 10, 8]),
        ];
        // A group (when the PSD gives it an id).
        cases.extend(play.map(|play| (play, &still, [44, 6, 10, 8])));
        for (layer, picture, place) in cases {
            assert!(
                write_psd_with_layer_picture(&path, &refused, layer, picture, place).is_err(),
                "{layer} {place:?}"
            );
            assert!(!refused.exists());
        }
        Ok(())
    }
}
