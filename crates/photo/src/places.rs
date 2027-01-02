//! Layers of a menu's document drawn elsewhere than the document has them (M6.1331): Encore's Direct Selection tool
//! moves and scales one layer of a menu's PSD at a time, on that menu (docs/encore-behavior.md 9.85).

use std::path::Path;

use photocraft_compose::render_layer;
use photocraft_doc::{Layer, LayerContent};
use photocraft_geom::Rect;

use crate::{LayerEye, PhotoError};

/// A layer of a document drawn elsewhere than the document has it (M6.1331): the layer by its PSD layer id (`lyid`),
/// and the box on the canvas (left, top, width, height in the document's pixels) its own box ([`PsdLayerBox::own`]) is
/// moved and stretched onto, as PhotoCraft's Free Transform moves and stretches a layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LayerPlace {
    /// The layer's PSD layer id.
    pub id: u32,
    /// The left edge.
    pub x: i32,
    /// The top edge.
    pub y: i32,
    /// The width, 1 or more.
    pub width: u32,
    /// The height, 1 or more.
    pub height: u32,
}

impl LayerPlace {
    /// The place as a box (left, top, width, height).
    #[must_use]
    pub fn boxed(&self) -> [i64; 4] {
        [
            i64::from(self.x),
            i64::from(self.y),
            i64::from(self.width),
            i64::from(self.height),
        ]
    }
}

/// A layer of a menu's document that Encore's Direct Selection tool picks and moves (M6.1331): a layer that is no group,
/// with a PSD layer id and something to draw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PsdLayerBox {
    /// The layer's PSD layer id.
    pub id: u32,
    /// The box it draws in as the document has it, shown or not (left, top, width, height, on the canvas).
    pub own: [i64; 4],
    /// The box it draws in now: its place ([`LayerPlace`]) when it has one, else [`PsdLayerBox::own`].
    pub shown_box: [i64; 4],
    /// Whether it shows: its eye and those of the groups it is in (as the menu sets them), and no highlight (`(=n)`
    /// layer) of a button set, which the menu shows as its subpicture.
    pub shown: bool,
    /// The page it is drawn on: `None` on every page (no page's and no button set's), else 0 for the top level's
    /// button sets and n for the n-th shown `(#)` group's layers, as [`crate::load_menu_pages`] numbers the pages.
    pub page: Option<usize>,
    /// The PSD layer id of the button set it is in, if any (the innermost).
    pub set: Option<u32>,
    /// Whether it is the document's bottom layer (a motion menu's video takes its place).
    pub bottom: bool,
    /// M6.1512: whether it is the document's Background: its bottom layer without a transparency channel, as Photoshop
    /// keeps one, which Encore locks (its Direct Selection tool does not pick it, nor does Delete take it away; a bottom
    /// layer with one, whatever its name, is picked and deleted: docs/encore-behavior.md 9.131).
    pub background: bool,
    /// Where it is opaque enough to be pressed (its alpha half or more), over [`PsdLayerBox::on_canvas`] row by row;
    /// empty when that is larger than [`MAX_PRESS_PIXELS`] (then the whole box), or nothing.
    pub opaque: Vec<bool>,
    /// The part of [`PsdLayerBox::shown_box`] on the canvas (M6.1363: of a layer put there far larger than the canvas,
    /// only this is drawn to find its opaque pixels; all of the largest one took a gigabyte).
    pub on_canvas: [i64; 4],
    /// M6.1523: whether it can be made a button set of its own ([`crate::LayerSet`], Encore's Convert to Button on it):
    /// in no button set and no `(#)` group, no `(+)` or `(#)` layer (M6.1535: a `(=n)` or `(%)` one, clipped or clipped
    /// to can, as in Encore: docs/encore-behavior.md 9.134).
    pub free: bool,
    /// M6.1702: its lock as the document has it, then those of the groups it is in, the innermost first (Encore's
    /// Direct Selection picks no locked layer, nor one in a locked group: docs/encore-behavior.md 9.159). M6.1706 (9.160):
    /// for a layer in a button set, up to the set only (a locked `(#)` page locks its other layers, not its sets).
    pub locks: Vec<crate::PsdLock>,
}

/// The largest box whose opaque pixels [`PsdLayerBox::opaque`] keeps.
pub const MAX_PRESS_PIXELS: u64 = 8192 * 8192;

impl PsdLayerBox {
    /// Whether the canvas point (`x`, `y`) presses the layer: in its box, on a pixel it draws half opaque or more (off the
    /// canvas, where nothing is drawn, anywhere in its box).
    #[must_use]
    pub fn pressed_at(&self, x: i64, y: i64) -> bool {
        let within = |[left, top, width, height]: [i64; 4]| {
            let (dx, dy) = (x.saturating_sub(left), y.saturating_sub(top));
            (dx >= 0 && dy >= 0 && dx < width && dy < height).then_some((dx, dy, width))
        };
        if within(self.shown_box).is_none() {
            return false;
        }
        let Some((dx, dy, width)) = within(self.on_canvas).filter(|_| !self.opaque.is_empty())
        else {
            return true;
        };
        usize::try_from(dy.saturating_mul(width).saturating_add(dx))
            .ok()
            .and_then(|at| self.opaque.get(at))
            .copied()
            .unwrap_or(false)
    }
}

/// How many pixels the layers of a document may get in all by being stretched (M6.1363): eight of the largest places. Each
/// one takes 150 MB and seconds, and a project's file can put every layer of a PSD there.
const MOST_ADDED_PIXELS: u64 = 8 * 8192 * 8192;

/// The box `layer` draws in on `canvas` (canvas-relative), shown or not; `None` when it draws nothing there.
fn own_box(layer: &Layer, canvas: Rect) -> Option<Rect> {
    let mut alone = layer.clone();
    crate::force_visible(&mut alone);
    crate::alpha_bbox(&render_layer(&alone, canvas), canvas)
}

/// `rect` (canvas-relative) as left, top, width, height in the document.
fn boxed(rect: Rect, canvas: Rect) -> [i64; 4] {
    let left = i64::from(rect.x0) + i64::from(canvas.x0);
    let top = i64::from(rect.y0) + i64::from(canvas.y0);
    [
        left,
        top,
        i64::from(rect.x1) - i64::from(rect.x0),
        i64::from(rect.y1) - i64::from(rect.y0),
    ]
}

/// Moves and stretches the layers among `layers` and in their groups that `places` names (no group, M6.1331): each
/// from the box it draws in onto its place, as PhotoCraft's Free Transform does (pixels resampled, type and shapes by
/// their transforms and paths, linked masks with them).
///
/// # Errors
///
/// When a layer cannot be moved (its pixels too many to resample), or the layers would get too many pixels in all.
pub(crate) fn set_places(
    layers: &mut [Layer],
    canvas: Rect,
    places: &[LayerPlace],
) -> Result<(), PhotoError> {
    if places.is_empty() {
        return Ok(());
    }
    let mut drawn = Vec::new();
    drawing_layers(layers, &mut drawn);
    // All of them counted before the first is stretched.
    let (mut placed, mut added) = (Vec::new(), 0_u64);
    for layer in drawn {
        let Some(place) = layer
            .psd_id
            .and_then(|id| places.iter().find(|place| place.id == id))
        else {
            continue;
        };
        let Some(own) = own_box(layer, canvas) else {
            continue;
        };
        let own = boxed(own, canvas);
        let new = u64::from(place.width).saturating_mul(u64::from(place.height));
        let old = own[2].unsigned_abs().saturating_mul(own[3].unsigned_abs());
        added = added.saturating_add(new.saturating_sub(old));
        placed.push((layer, own, place));
    }
    if added > MOST_ADDED_PIXELS {
        return Err(PhotoError::Invalid(
            "its layers are stretched to too many pixels in all".to_owned(),
        ));
    }
    for (layer, own, place) in placed {
        // (Whole pixels well within f64's exact integers.)
        let from = own.map(|value| value as f64);
        let to = place.boxed().map(|value| value as f64);
        if let Some(map) = crate::write::box_map(from, to) {
            crate::write::place_layer(layer, &map)?;
        }
    }
    Ok(())
}

/// The layers among `layers` and in their groups that are no group.
fn drawing_layers<'a>(layers: &'a mut [Layer], out: &mut Vec<&'a mut Layer>) {
    for layer in layers {
        if !matches!(layer.content, LayerContent::Group(_)) {
            out.push(layer);
        } else if let LayerContent::Group(group) = &mut layer.content {
            drawing_layers(&mut group.children, out);
        }
    }
}

/// The layers of the menu document at `path` that Encore's Direct Selection tool picks (M6.1331), the top one first:
/// each layer that is no group, has a PSD layer id and draws something, its eye as `eyes` sets it, where `places` puts
/// it.
///
/// # Errors
///
/// As [`crate::load_psd_menu`].
pub fn psd_layer_boxes(
    path: &Path,
    eyes: &[LayerEye],
    places: &[LayerPlace],
) -> Result<Vec<PsdLayerBox>, PhotoError> {
    psd_layer_boxes_with_sets(path, (eyes, places), &[])
}

/// [`psd_layer_boxes`] with the layers `sets` names made button sets (M6.1523, [`crate::LayerSet`]): each such layer in
/// its set (its `(=1)` layer, hidden, among the boxes too).
///
/// # Errors
///
/// As [`crate::load_psd_menu`].
pub fn psd_layer_boxes_with_sets(
    path: &Path,
    (eyes, places): (&[LayerEye], &[LayerPlace]),
    sets: &[crate::LayerSet],
) -> Result<Vec<PsdLayerBox>, PhotoError> {
    let loaded = crate::load_shared(path)?;
    let (doc, canvas) = (&loaded.doc, loaded.canvas);
    let mut layers = doc.layers.clone();
    let _ = crate::sets::set_layer_sets(&mut layers, canvas, doc.pixel_format(), sets, true);
    crate::set_eyes(&mut layers, eyes);
    let paged = layers.iter().any(crate::is_page_group);
    let mut out = Vec::new();
    let mut pages = 0usize;
    let bottom = layers.first().and_then(|layer| layer.psd_id);
    let background = doc.background().is_some();
    for (index, layer) in layers.iter().enumerate() {
        let page = if paged && crate::is_page_group(layer) {
            pages = pages.saturating_add(1);
            Some(pages)
        } else {
            None
        };
        let walk = Walk {
            canvas,
            places,
            page,
            set: None,
            shown: true,
            free: crate::sets::is_free(&layers, index),
            locks: Vec::new(),
        };
        boxes_of(layer, &walk, &mut out);
    }
    for found in &mut out {
        found.bottom = Some(found.id) == bottom;
        found.background = found.bottom && background;
    }
    out.reverse();
    Ok(out)
}

/// Where [`boxes_of`] is in the document.
struct Walk<'a> {
    canvas: Rect,
    places: &'a [LayerPlace],
    /// The page group it is in.
    page: Option<usize>,
    /// The button set it is in.
    set: Option<u32>,
    /// Whether the groups it is in show.
    shown: bool,
    /// Whether it is free ([`PsdLayerBox::free`]), for a layer that is no group.
    free: bool,
    /// The locks of the groups it is in, the outermost first (M6.1702).
    locks: Vec<crate::PsdLock>,
}

/// The layers of [`psd_layer_boxes`] in `layer` (itself, or those in it), bottom to top, onto `out`.
fn boxes_of(layer: &Layer, walk: &Walk, out: &mut Vec<PsdLayerBox>) {
    let shown = walk.shown && layer.visible;
    if let LayerContent::Group(group) = &layer.content {
        let set = if crate::is_button_name(&layer.name) {
            layer.psd_id.or(walk.set)
        } else {
            walk.set
        };
        let holds = crate::sets::holds_free(layer) && walk.page.is_none() && walk.set.is_none();
        // M6.1706 (Encore CS6, docs/encore-behavior.md 9.160): a button set's layers are locked by the set's own lock,
        // not by those of the groups around it (a locked `(#)` page's sets and their layers are picked all the same).
        let mut locks = if crate::is_button_name(&layer.name) {
            Vec::new()
        } else {
            walk.locks.clone()
        };
        locks.push(crate::PsdLock {
            id: layer.psd_id,
            locked: crate::is_locked(&layer.locks),
        });
        for (index, child) in group.children.iter().enumerate() {
            let inner = Walk {
                canvas: walk.canvas,
                places: walk.places,
                page: walk.page,
                set,
                shown,
                free: holds && crate::sets::is_free(&group.children, index),
                locks: locks.clone(),
            };
            boxes_of(child, &inner, out);
        }
        return;
    }
    let Some(id) = layer.psd_id else {
        return;
    };
    let canvas = walk.canvas;
    let Some(own) = own_box(layer, canvas) else {
        return;
    };
    let own = boxed(own, canvas);
    let place = walk.places.iter().find(|place| place.id == id);
    let shown_box = place.map_or(own, LayerPlace::boxed);
    let highlight = walk.set.is_some() && crate::is_highlight_name(&layer.name);
    // A page group draws its button sets only (as `menu_pages` draws it).
    let left_out = walk.page.is_some() && walk.set.is_none();
    let shown = shown && !highlight && !left_out;
    let on_canvas = overlap(
        shown_box,
        boxed(
            canvas,
            Rect {
                x0: 0,
                y0: 0,
                ..canvas
            },
        ),
    );
    let opaque = if shown {
        opaque_pixels(layer, canvas, place, on_canvas)
    } else {
        Vec::new()
    };
    out.push(PsdLayerBox {
        id,
        own,
        shown_box,
        shown,
        // A button set outside the page groups is the first page's (the top level's).
        page: walk.page.or_else(|| walk.set.map(|_| 0)),
        set: walk.set,
        bottom: false,
        background: false,
        opaque,
        on_canvas,
        free: walk.free,
        locks: std::iter::once(crate::PsdLock {
            id: Some(id),
            locked: crate::is_locked(&layer.locks),
        })
        .chain(walk.locks.iter().rev().copied())
        .collect(),
    });
}

/// The pixels of a layer of a menu's document, as Edit ▸ Copy keeps it for Paste as Subpicture (M6.1386).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayerAlpha {
    /// The box of the pixels it draws (alpha above 0: left, top, width, height on the canvas, where its place puts it).
    pub area: [i64; 4],
    /// Each pixel's alpha (of 255) over the box, row by row.
    pub alpha: Vec<u8>,
}

/// The pixels the layer `id` of the menu document at `path` draws (no group; where `places` puts it), as Encore's
/// Paste as Subpicture takes a copied layer (M6.1386, docs/encore-behavior.md 9.79 and 9.87): shown or not, at full
/// opacity (Encore marks a layer at 40 % as it marks one at 100 %). `None` when the document has no such layer, or it
/// draws nothing.
///
/// # Errors
///
/// As [`crate::load_psd_menu`]; and when the layer's box is larger than [`MAX_PRESS_PIXELS`], or it cannot be put
/// where `places` puts it.
pub fn psd_layer_alpha(
    path: &Path,
    places: &[LayerPlace],
    id: u32,
) -> Result<Option<LayerAlpha>, PhotoError> {
    let loaded = crate::load_shared(path)?;
    let Some((alone, area, _)) = layer_alone(&loaded.doc.layers, loaded.canvas, places, id)? else {
        return Ok(None);
    };
    let [left, top, width, _] = area;
    let (drawn, pixels) = drawn_area(area)?;
    let buffer = render_layer(&alone, drawn);
    let (Ok(columns), Ok(wanted)) = (usize::try_from(width), usize::try_from(pixels)) else {
        return Ok(None);
    };
    if columns == 0 || buffer.px.len() != wanted {
        return Ok(None);
    }
    let alpha: Vec<u8> = buffer
        .px
        .iter()
        .map(|pixel| {
            let value = if pixel[3].is_finite() { pixel[3] } else { 0.0 };
            // Between 0 and 255 once clamped; `as` saturates.
            (value.clamp(0.0, 1.0) * 255.0).round() as u8
        })
        .collect();
    Ok(inked(&alpha, columns).map(|(x0, y0, x1, y1)| {
        let mut kept = Vec::with_capacity((x1 - x0) * (y1 - y0));
        for row in alpha.chunks_exact(columns).skip(y0).take(y1 - y0) {
            kept.extend(row.iter().skip(x0).take(x1 - x0));
        }
        let at = |value: usize| i64::try_from(value).unwrap_or(i64::MAX);
        LayerAlpha {
            area: [
                left.saturating_add(at(x0)),
                top.saturating_add(at(y0)),
                at(x1 - x0),
                at(y1 - y0),
            ],
            alpha: kept,
        }
    }))
}

/// The layer `id` among `layers` (no group) alone: shown, at full opacity and where `places` puts it; with the box it
/// draws in there (left, top, width, height in the document) and the opacity it had. `None` when there is no such layer,
/// or it draws nothing.
///
/// # Errors
///
/// When it cannot be put where `places` puts it.
fn layer_alone(
    layers: &[Layer],
    canvas: Rect,
    places: &[LayerPlace],
    id: u32,
) -> Result<Option<(Layer, [i64; 4], f32)>, PhotoError> {
    let Some(layer) = drawing_layer(layers, id) else {
        return Ok(None);
    };
    let mut alone = layer.clone();
    crate::force_visible(&mut alone);
    let opacity = alone.opacity;
    alone.opacity = 1.0;
    let area = match places.iter().find(|place| place.id == id) {
        Some(place) => {
            set_places(std::slice::from_mut(&mut alone), canvas, &[*place])?;
            place.boxed()
        }
        None => match own_box(&alone, canvas) {
            Some(own) => boxed(own, canvas),
            None => return Ok(None),
        },
    };
    Ok(Some((alone, area, opacity)))
}

/// `area` (left, top, width, height) as the rectangle a layer is drawn in, and its pixels.
///
/// # Errors
///
/// When it has more than [`MAX_PRESS_PIXELS`] pixels, or lies too far.
fn drawn_area(area: [i64; 4]) -> Result<(Rect, u64), PhotoError> {
    let [left, top, width, height] = area;
    let pixels = u64::try_from(width.max(0))
        .unwrap_or(0)
        .saturating_mul(u64::try_from(height.max(0)).unwrap_or(0));
    if pixels > MAX_PRESS_PIXELS {
        return Err(PhotoError::Invalid("the layer is too large".to_owned()));
    }
    let corner = |value: i64| {
        i32::try_from(value).map_err(|_| PhotoError::Invalid("the layer is too far".to_owned()))
    };
    let drawn = Rect {
        x0: corner(left)?,
        y0: corner(top)?,
        x1: corner(left.saturating_add(width))?,
        y1: corner(top.saturating_add(height))?,
    };
    Ok((drawn, pixels))
}

/// A layer of a menu's document drawn alone with its colours (M6.1498): Encore pastes a copy of a layer its Direct
/// Selection tool chose as a layer of no button set (docs/encore-behavior.md 9.126), DiscCraft as an image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayerPicture {
    /// The layer's name.
    pub name: String,
    /// The box of the pixels it draws on the canvas (alpha above 0: left, top, width, height in the document, where its
    /// place puts it); none off the canvas, which the menu does not draw.
    pub area: [i64; 4],
    /// Those pixels (straight RGBA), at full opacity.
    pub picture: crate::Image8,
    /// The layer's opacity in per cent (1 to 100), which [`LayerPicture::picture`] leaves out.
    pub opacity: u8,
}

/// The pixels the layer `id` of the menu document at `path` draws on its canvas (no group; where `places` puts it),
/// shown or not, with their colours, as a menu draws the layer alone (M6.1498: pasted as an image). `None` when the
/// document has no such layer, or it draws nothing on the canvas.
///
/// # Errors
///
/// As [`psd_layer_alpha`].
pub fn psd_layer_picture(
    path: &Path,
    places: &[LayerPlace],
    id: u32,
) -> Result<Option<LayerPicture>, PhotoError> {
    let loaded = crate::load_shared(path)?;
    let canvas = loaded.canvas;
    let Some((alone, area, opacity)) = layer_alone(&loaded.doc.layers, canvas, places, id)? else {
        return Ok(None);
    };
    let whole = [
        i64::from(canvas.x0),
        i64::from(canvas.y0),
        i64::from(canvas.x1) - i64::from(canvas.x0),
        i64::from(canvas.y1) - i64::from(canvas.y0),
    ];
    let on_canvas = overlap(area, whole);
    let [left, top, width, height] = on_canvas;
    if width <= 0 || height <= 0 {
        return Ok(None);
    }
    let (drawn, pixels) = drawn_area(on_canvas)?;
    let image = crate::image_from_rgba8(render_layer(&alone, drawn).to_rgba8())?;
    // M6.1507: in sRGB, as the menu shows the layer (its document's own numbers were copied: an Adobe RGB document's
    // layer came out duller than the menu has it), a highlight layer by its numbers, as Encore and DiscCraft take its
    // colours (M6.336).
    let image = if crate::is_highlight_name(&alone.name) {
        image
    } else {
        crate::still::DocumentColours::of(&loaded.doc).shown(image)
    };
    let (Ok(columns), Ok(wanted)) = (usize::try_from(width), usize::try_from(pixels)) else {
        return Ok(None);
    };
    if columns == 0
        || usize::try_from(image.width).ok() != Some(columns)
        || image.rgba.len() != wanted.saturating_mul(4)
    {
        return Ok(None);
    }
    let alpha: Vec<u8> = image
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|[_, _, _, alpha]| *alpha)
        .collect();
    let Some((x0, y0, x1, y1)) = inked(&alpha, columns) else {
        return Ok(None);
    };
    let mut rgba = Vec::with_capacity((x1 - x0) * (y1 - y0) * 4);
    for row in image.rgba.chunks_exact(columns * 4).skip(y0).take(y1 - y0) {
        rgba.extend(row.iter().skip(x0 * 4).take((x1 - x0) * 4));
    }
    let at = |value: usize| i64::try_from(value).unwrap_or(i64::MAX);
    let side = |value: usize| {
        u32::try_from(value).map_err(|_| PhotoError::Invalid("the layer is too large".to_owned()))
    };
    // Between 1 and 100 once clamped; `as` saturates.
    let percent = (f64::from(opacity).clamp(0.0, 1.0) * 100.0).round() as u8;
    Ok(Some(LayerPicture {
        name: alone.name.clone(),
        area: [
            left.saturating_add(at(x0)),
            top.saturating_add(at(y0)),
            at(x1 - x0),
            at(y1 - y0),
        ],
        picture: crate::Image8 {
            width: side(x1 - x0)?,
            height: side(y1 - y0)?,
            rgba,
        },
        opacity: percent.max(1),
    }))
}

/// The layer that is no group among `layers` and in their groups whose PSD layer id is `id`.
fn drawing_layer(layers: &[Layer], id: u32) -> Option<&Layer> {
    layers.iter().find_map(|layer| match &layer.content {
        LayerContent::Group(group) => drawing_layer(&group.children, id),
        _ => (layer.psd_id == Some(id)).then_some(layer),
    })
}

/// The columns and rows (`x0`, `y0`, `x1`, `y1`, the ends past them) of the pixels of `alpha` (`columns` a row) above
/// 0; `None` when there is none.
fn inked(alpha: &[u8], columns: usize) -> Option<(usize, usize, usize, usize)> {
    let mut found: Option<(usize, usize, usize, usize)> = None;
    for (y, row) in alpha.chunks_exact(columns).enumerate() {
        let (Some(first), Some(last)) = (
            row.iter().position(|value| *value > 0),
            row.iter().rposition(|value| *value > 0),
        ) else {
            continue;
        };
        found = Some(match found {
            None => (first, y, last + 1, y + 1),
            Some((x0, y0, x1, _)) => (x0.min(first), y0, x1.max(last + 1), y + 1),
        });
    }
    found
}

/// The part of `area` (left, top, width, height) in `other`; of no width or height when there is none.
fn overlap(area: [i64; 4], other: [i64; 4]) -> [i64; 4] {
    let [left, top] = [area[0].max(other[0]), area[1].max(other[1])];
    let end = |at: usize| {
        let far = |of: [i64; 4]| of[at].saturating_add(of[at + 2]);
        far(area).min(far(other))
    };
    [left, top, (end(0) - left).max(0), (end(1) - top).max(0)]
}

/// Where `layer` (moved to `place`, when it has one) draws half opaque or more over `area` (left, top, width, height),
/// row by row; empty when the area is too large or the layer cannot be drawn there.
fn opaque_pixels(
    layer: &Layer,
    canvas: Rect,
    place: Option<&LayerPlace>,
    area: [i64; 4],
) -> Vec<bool> {
    let [left, top, width, height] = area;
    let pixels = u64::try_from(width.max(0))
        .unwrap_or(0)
        .saturating_mul(u64::try_from(height.max(0)).unwrap_or(0));
    if pixels == 0 || pixels > MAX_PRESS_PIXELS {
        return Vec::new();
    }
    let mut alone = layer.clone();
    crate::force_visible(&mut alone);
    if let Some(place) = place
        && set_places(std::slice::from_mut(&mut alone), canvas, &[*place]).is_err()
    {
        return Vec::new();
    }
    let (Ok(x0), Ok(y0), Ok(x1), Ok(y1)) = (
        i32::try_from(left),
        i32::try_from(top),
        i32::try_from(left.saturating_add(width)),
        i32::try_from(top.saturating_add(height)),
    ) else {
        return Vec::new();
    };
    let buffer = render_layer(&alone, Rect { x0, y0, x1, y1 });
    let wanted = usize::try_from(pixels).unwrap_or(0);
    if buffer.px.len() != wanted {
        return Vec::new();
    }
    buffer
        .px
        .iter()
        .map(|pixel| pixel[3].is_finite() && pixel[3] >= 0.5)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{LayerPlace, psd_layer_alpha, psd_layer_boxes, psd_layer_picture};
    use crate::{PsdAdditions, PsdLayer, PsdTreeNode, write_layered_psd, write_psd_over};
    use std::error::Error;

    const W: usize = 64;
    const H: usize = 48;

    /// A layer of the canvas drawing `colour` over rows `rows` and columns `columns`.
    fn fill(
        rows: std::ops::Range<usize>,
        columns: std::ops::Range<usize>,
        colour: [u8; 4],
    ) -> Vec<u8> {
        let mut rgba = vec![0_u8; W * H * 4];
        for y in rows {
            for x in columns.clone() {
                if let Some(pixel) = rgba.get_mut((y * W + x) * 4..(y * W + x) * 4 + 4) {
                    pixel.copy_from_slice(&colour);
                }
            }
        }
        rgba
    }

    fn raster(name: &str, rgba: Vec<u8>, visible: bool) -> PsdLayer {
        PsdLayer::Raster {
            name: name.to_owned(),
            rgba,
            visible,
        }
    }

    /// The id of the first layer named `name` (the top first).
    fn id_of(nodes: &[PsdTreeNode], name: &str) -> Option<u32> {
        nodes.iter().find_map(|node| {
            if node.name == name {
                node.id
            } else {
                id_of(&node.children, name)
            }
        })
    }

    fn pixel(image: &crate::Image8, (x, y): (usize, usize)) -> Option<[u8; 4]> {
        let at = (y * usize::try_from(image.width).ok()? + x) * 4;
        let found = image.rgba.get(at..at + 4)?;
        Some([found[0], found[1], found[2], found[3]])
    }

    /// M6.1331: a layer of a menu's PSD moved and stretched with the Direct Selection tool is drawn, read as a button
    /// and written where it was put; the tool's boxes say where each layer is, whether it shows and where it is pressed.
    #[test]
    fn a_placed_layer_is_drawn_read_and_written_where_it_was_put() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("psd-layer-places")?;
        let (grey, red, green, white) = (
            [90, 90, 90, 255],
            [255, 0, 0, 255],
            [0, 255, 0, 255],
            [255, 255, 255, 255],
        );
        let source = dir.join("places.psd");
        write_layered_psd(
            &source,
            64,
            48,
            &[
                raster("Back", fill(0..H, 0..W, grey), true),
                raster("Box", fill(8..20, 8..24, red), true),
                PsdLayer::Group {
                    name: "(+) B".to_owned(),
                    id: Some(40),
                    children: vec![
                        raster("art", fill(8..24, 40..56, green), true),
                        raster("(=1) hl", fill(26..28, 40..56, white), false),
                    ],
                },
            ],
        )?;
        let tree = crate::psd_layer_tree(&source)?;
        let (back, square, art, hl) = (
            id_of(&tree, "Back").ok_or("Back")?,
            id_of(&tree, "Box").ok_or("Box")?,
            id_of(&tree, "art").ok_or("art")?,
            id_of(&tree, "(=1) hl").ok_or("hl")?,
        );

        // The boxes, the top first: each layer's own, shown or not, its page and set.
        let boxes = psd_layer_boxes(&source, &[], &[])?;
        let ids: Vec<u32> = boxes.iter().map(|found| found.id).collect();
        assert_eq!(ids, [hl, art, square, back]);
        let find = |id: u32| boxes.iter().find(|found| found.id == id).ok_or("no box");
        let found = find(square)?;
        assert_eq!(
            (found.own, found.shown_box),
            ([8, 8, 16, 12], [8, 8, 16, 12])
        );
        assert!(found.shown && found.page.is_none() && found.set.is_none() && !found.bottom);
        assert!(found.pressed_at(10, 10) && !found.pressed_at(30, 30));
        let found = find(art)?;
        assert_eq!((found.page, found.set), (Some(0), Some(40)));
        assert!(found.shown);
        let found = find(hl)?;
        assert_eq!(found.own, [40, 26, 16, 2]);
        assert!(!found.shown, "a set's highlight is its subpicture");
        assert!(find(back)?.bottom);
        // M6.1512: with a transparency channel, it is no Background.
        assert!(!find(back)?.background);

        // Box moved to (30, 30) and stretched to 32 x 12; the art moved 4 to the right (whole pixels: its edges exact).
        let places = [
            LayerPlace {
                id: square,
                x: 30,
                y: 30,
                width: 32,
                height: 12,
            },
            LayerPlace {
                id: art,
                x: 44,
                y: 8,
                width: 16,
                height: 16,
            },
        ];
        let pages = crate::load_menu_pages_placed(&source, false, &[], &places)?;
        assert_eq!(pixel(&pages.shared, (10, 10)), Some(grey), "Box left");
        assert_eq!(pixel(&pages.shared, (45, 35)), Some(red), "Box came");
        assert_eq!(pixel(&pages.shared, (58, 38)), Some(red), "stretched");
        let set = pages
            .buttons
            .first()
            .and_then(|sets| sets.first())
            .ok_or("no set")?;
        assert_eq!(set.bounds, [40, 8, 20, 20], "the art and the highlight");
        let menu = crate::load_psd_menu_placed(&source, &[], &places)?;
        let button = menu.buttons.first().ok_or("no button")?;
        assert_eq!(
            [button.x, button.y, button.width, button.height],
            [40, 8, 20, 20]
        );
        let moved = psd_layer_boxes(&source, &[], &places)?;
        let found = moved
            .iter()
            .find(|found| found.id == square)
            .ok_or("no Box")?;
        assert_eq!(
            (found.own, found.shown_box),
            ([8, 8, 16, 12], [30, 30, 32, 12])
        );
        assert!(found.pressed_at(45, 35) && !found.pressed_at(10, 10));

        // Written into the menu's PSD where they were put.
        let written = dir.join("written.psd");
        write_psd_over(
            &source,
            &written,
            (64, 48),
            &[PsdAdditions {
                page: 0,
                places: places.to_vec(),
                ..PsdAdditions::default()
            }],
        )?;
        let pages = crate::load_menu_pages(&written)?;
        assert_eq!(pixel(&pages.shared, (10, 10)), Some(grey));
        assert_eq!(pixel(&pages.shared, (45, 35)), Some(red));
        let read = crate::load_psd_menu(&written)?;
        let button = read.buttons.first().ok_or("no button")?;
        assert_eq!(
            [button.x, button.y, button.width, button.height],
            [40, 8, 20, 20]
        );
        Ok(())
    }

    /// M6.1505: a layer the menu deleted (Encore's Clear on a layer chosen with the Direct Selection tool) is left out
    /// wherever the eyes are taken: drawn nowhere, no part of its set's place or artwork, no box for the tool, not
    /// written; a group named so stays, and the set's place is that of the layers left in it.
    /// M6.1512 (docs/encore-behavior.md 9.131): the bottom layer of a PSD without a transparency channel, as Photoshop
    /// keeps a Background, is its Background (Encore locks it); the layers over it are not.
    #[test]
    fn the_bottom_layer_without_transparency_is_the_background() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("psd-layer-background")?;
        let source = dir.join("flat.psd");
        write_layered_psd(
            &source,
            W as u32,
            H as u32,
            &[
                PsdLayer::Background {
                    rgba: [90, 90, 90, 255].repeat(W * H),
                },
                raster("Box", fill(8..20, 8..24, [200, 0, 0, 255]), true),
            ],
        )?;
        let boxes = psd_layer_boxes(&source, &[], &[])?;
        let flags: Vec<(bool, bool)> = boxes
            .iter()
            .map(|found| (found.bottom, found.background))
            .collect();
        assert_eq!(flags, [(false, false), (true, true)]);
        Ok(())
    }

    /// M6.1523, Encore CS6 2026-12-25 (docs/encore-behavior.md 9.133): a layer made a button set is wrapped where it is
    /// (in a plain group too) into a `(+)` group of its name and the set's id, a hidden `(=1)` of the set's colour and
    /// the layer's shape (a ring's hole too) over it; numbered among the sets in the stack's order; drawn in place, the
    /// pictures the pages share are those of the PSD as it is. A set whose ids the PSD has is not made (a PSD written
    /// with it), nor one of a layer that is not free; written out, each set is there once with its ids.
    #[test]
    fn a_layer_made_a_set_is_wrapped_where_it_is() -> Result<(), Box<dyn Error>> {
        use crate::LayerSet;
        let dir = disccraft_test_support::TempDir::new("psd-layer-sets")?;
        let (grey, red, blue, green) = (
            [90, 90, 90, 255],
            [255, 0, 0, 255],
            [0, 0, 255, 255],
            [0, 255, 0, 255],
        );
        let mut ring = fill(8..24, 8..24, red);
        for y in 12..20 {
            for x in 12..20 {
                if let Some(pixel) = ring.get_mut((y * W + x) * 4..(y * W + x) * 4 + 4) {
                    pixel.copy_from_slice(&[0, 0, 0, 0]);
                }
            }
        }
        let source = dir.join("sets.psd");
        write_layered_psd(
            &source,
            W as u32,
            H as u32,
            &[
                raster("Back", fill(0..H, 0..W, grey), true),
                raster("Ring", ring, true),
                PsdLayer::Group {
                    name: "G".to_owned(),
                    id: None,
                    children: vec![raster("Dot", fill(30..34, 30..34, blue), true)],
                },
                PsdLayer::Group {
                    name: "(+) S".to_owned(),
                    id: Some(40),
                    children: vec![raster("art", fill(4..12, 40..60, green), true)],
                },
            ],
        )?;
        let tree = crate::psd_layer_tree(&source)?;
        let (ring, dot, art) = (
            id_of(&tree, "Ring").ok_or("Ring")?,
            id_of(&tree, "Dot").ok_or("Dot")?,
            id_of(&tree, "art").ok_or("art")?,
        );
        let colour = [10, 20, 30];
        let set = |layer: u32, set: u32| LayerSet {
            layer,
            set,
            highlight: set + 1,
            color: colour,
            replacement: false,
        };
        let sets = [
            set(dot, 100),
            set(ring, 102),
            // Not made: ids the PSD has, a layer in a set, a group.
            set(ring, 40),
            set(art, 104),
            set(id_of(&tree, "G").ok_or("G")?, 106),
        ];
        let made = crate::psd_layer_tree_with_sets(&source, &sets)?;
        let shape = |nodes: &[PsdTreeNode]| -> Vec<String> {
            fn walk(nodes: &[PsdTreeNode], depth: usize, out: &mut Vec<String>) {
                for node in nodes {
                    out.push(format!(
                        "{}{} {:?} {} {:?}",
                        " ".repeat(depth),
                        node.name,
                        node.id,
                        node.visible,
                        node.button
                    ));
                    walk(&node.children, depth + 1, out);
                }
            }
            let mut out = Vec::new();
            walk(nodes, 0, &mut out);
            out
        };
        assert_eq!(
            shape(&made),
            [
                "(+) S Some(40) true Some((0, 2))".to_owned(),
                format!(" art Some({art}) true None"),
                format!("G {:?} true None", id_of(&tree, "G")),
                " (+) Dot Some(100) true Some((0, 1))".to_owned(),
                "  (=1) Some(101) false None".to_owned(),
                format!("  Dot Some({dot}) true None"),
                "(+) Ring Some(102) true Some((0, 0))".to_owned(),
                " (=1) Some(103) false None".to_owned(),
                format!(" Ring Some({ring}) true None"),
                format!("Back {:?} true None", id_of(&tree, "Back")),
            ]
        );
        let read = crate::load_psd_menu_with_sets(&source, &[], &[], &sets)?;
        let names: Vec<&str> = read
            .buttons
            .iter()
            .map(|button| button.name.as_str())
            .collect();
        assert_eq!(names, ["Ring", "Dot", "S"]);
        let button = read.buttons.first().ok_or("Ring")?;
        assert_eq!(
            [button.x, button.y, button.width, button.height],
            [8, 8, 16, 16]
        );
        assert_eq!(button.layer_id, Some(102));
        let sub = button.subpicture.as_ref().ok_or("subpicture")?;
        assert_eq!(sub.colors[0], Some(colour));
        let value = |x: usize, y: usize| sub.values.get(y * 16 + x).copied();
        assert_eq!(
            (value(0, 0), value(8, 8), value(15, 15)),
            (Some(1), Some(0), Some(1))
        );
        assert_eq!(
            sub.values.iter().filter(|value| **value == 1).count(),
            16 * 16 - 8 * 8
        );
        // Drawn in place: shared as the PSD's; on their own: Ring out of it.
        let plain = crate::load_menu_pages(&source)?;
        let placed =
            crate::load_menu_pages_with_sets(&source, false, (&[], &[]), (&sets, &[100, 102]))?;
        assert_eq!(placed.shared.rgba, plain.shared.rgba);
        let flags: Vec<(Option<u32>, bool)> = placed.buttons[0]
            .iter()
            .map(|set| (set.layer_id, set.in_place))
            .collect();
        assert_eq!(
            flags,
            [(Some(102), true), (Some(100), true), (Some(40), false)]
        );
        let apart = crate::load_menu_pages_with_sets(&source, false, (&[], &[]), (&sets, &[100]))?;
        assert_eq!(pixel(&apart.shared, (9, 9)), Some(grey));
        assert_eq!(pixel(&apart.shared, (31, 31)), Some(blue));
        // Over a video, the bottom layer is left out (here, a layer made a set at the bottom too).
        let bottom = [set(id_of(&tree, "Back").ok_or("Back")?, 108)];
        let video = crate::load_menu_pages_with_sets(&source, true, (&[], &[]), (&bottom, &[108]))?;
        assert_eq!(pixel(&video.shared, (2, 2)).map(|found| found[3]), Some(0));
        // Boxes: the made sets' layers are in their sets, not free.
        let boxes = super::psd_layer_boxes_with_sets(&source, (&[], &[]), &sets)?;
        let found = |id: u32| boxes.iter().find(|found| found.id == id);
        assert_eq!(
            found(ring).map(|found| (found.set, found.free)),
            Some((Some(102), false))
        );
        let plain_boxes = psd_layer_boxes(&source, &[], &[])?;
        let free: Vec<bool> = [ring, dot, art]
            .iter()
            .map(|id| {
                plain_boxes
                    .iter()
                    .any(|found| found.id == *id && found.free)
            })
            .collect();
        assert_eq!(free, [true, true, false]);
        // Written out with the sets: each once, with its ids; read with the sets again, not made twice.
        let written = dir.join("written.psd");
        write_psd_over(
            &source,
            &written,
            (W as u32, H as u32),
            &[PsdAdditions {
                page: 0,
                sets: sets.to_vec(),
                ..PsdAdditions::default()
            }],
        )?;
        let tree = crate::psd_layer_tree(&written)?;
        assert_eq!(shape(&tree), shape(&made));
        assert_eq!(
            shape(&crate::psd_layer_tree_with_sets(&written, &sets)?),
            shape(&made)
        );
        Ok(())
    }

    /// M6.1702, Encore CS6 2026-12-30 (docs/encore-behavior.md 9.159): Photoshop's locks of a menu's PSD (any of them:
    /// position, image pixels, all) are read as one lock, on a layer and on a group; a layer's box carries its lock and
    /// those of the groups it is in. Written out with a menu's locks, a layer it locks has all of Photoshop's locks (as
    /// Encore writes one locked in its Layers panel), one it unlocks none, and the others keep theirs.
    #[test]
    fn photoshops_locks_are_read_carried_and_written() -> Result<(), Box<dyn Error>> {
        use crate::{LayerLock, PsdLock};
        use photocraft_doc::{Layer, LayerContent, Locks};
        fn lock(layers: &mut [Layer], name: &str, locks: Locks) -> bool {
            layers.iter_mut().any(|layer| {
                if layer.name == name {
                    layer.locks = locks;
                    return true;
                }
                match &mut layer.content {
                    LayerContent::Group(group) => lock(&mut group.children, name, locks),
                    _ => false,
                }
            })
        }
        fn locks_of(layers: &[Layer], name: &str) -> Option<Locks> {
            layers.iter().find_map(|layer| {
                if layer.name == name {
                    return Some(layer.locks);
                }
                match &layer.content {
                    LayerContent::Group(group) => locks_of(&group.children, name),
                    _ => None,
                }
            })
        }
        fn locked_of(nodes: &[PsdTreeNode], name: &str) -> Option<bool> {
            nodes.iter().find_map(|node| {
                if node.name == name {
                    Some(node.locked)
                } else {
                    locked_of(&node.children, name)
                }
            })
        }
        let dir = disccraft_test_support::TempDir::new("psd-layer-locks")?;
        let set = |name: &str, columns: std::ops::Range<usize>| PsdLayer::Group {
            name: format!("(+) {name}"),
            id: None,
            children: vec![
                raster(
                    &format!("art {name}"),
                    fill(30..40, columns.clone(), [0, 200, 0, 255]),
                    true,
                ),
                raster(
                    &format!("(=1) {name}"),
                    fill(38..40, columns, [255, 255, 255, 255]),
                    false,
                ),
            ],
        };
        let plain = dir.join("plain.psd");
        write_layered_psd(
            &plain,
            W as u32,
            H as u32,
            &[
                raster("Back", fill(0..H, 0..W, [90, 90, 90, 255]), true),
                raster("Pos", fill(2..8, 2..8, [255, 0, 0, 255]), true),
                raster("Pixels", fill(2..8, 10..16, [0, 0, 255, 255]), true),
                raster("Plain", fill(2..8, 20..26, [255, 255, 0, 255]), true),
                set("B1", 2..20),
                set("B2", 30..50),
            ],
        )?;
        // Photoshop's locks, as Photoshop and PhotoCraft write them.
        let source = dir.join("locked.psd");
        let mut doc = crate::import_document(&plain, &std::fs::read(&plain)?)?;
        let all = Locks {
            all: true,
            ..Locks::default()
        };
        for (name, locks) in [
            (
                "Pos",
                Locks {
                    position: true,
                    ..Locks::default()
                },
            ),
            (
                "Pixels",
                Locks {
                    pixels: true,
                    ..Locks::default()
                },
            ),
            ("art B1", all),
            ("(+) B2", all),
        ] {
            assert!(lock(&mut doc.layers, name, locks), "{name}");
        }
        crate::save_document(&doc, "psd", &source)?;

        let tree = crate::psd_layer_tree(&source)?;
        let locked = |tree: &[PsdTreeNode]| {
            [
                "Back", "Pos", "Pixels", "Plain", "(+) B1", "art B1", "(+) B2", "art B2", "(=1) B2",
            ]
            .map(|name| locked_of(tree, name))
        };
        let (yes, no) = (Some(true), Some(false));
        assert_eq!(locked(&tree), [no, yes, yes, no, no, yes, yes, no, no]);
        let id = |name: &str| id_of(&tree, name).ok_or(name.to_owned());
        let boxes = psd_layer_boxes(&source, &[], &[])?;
        let chain = |name: &str| -> Result<Vec<PsdLock>, Box<dyn Error>> {
            let id = id(name)?;
            Ok(boxes
                .iter()
                .find(|found| found.id == id)
                .ok_or("no box")?
                .locks
                .clone())
        };
        let link = |name: &str, locked: bool| -> Result<PsdLock, Box<dyn Error>> {
            Ok(PsdLock {
                id: Some(id(name)?),
                locked,
            })
        };
        assert_eq!(chain("Plain")?, [link("Plain", false)?]);
        assert_eq!(chain("Pos")?, [link("Pos", true)?]);
        assert_eq!(
            chain("art B1")?,
            [link("art B1", true)?, link("(+) B1", false)?]
        );
        assert_eq!(
            chain("art B2")?,
            [link("art B2", false)?, link("(+) B2", true)?]
        );

        // Written out with a menu's locks: Plain and B1 locked, Pos and B2 unlocked; Pixels and art B1 as they were.
        let written = dir.join("written.psd");
        let menu = |name: &str, locked: bool| -> Result<LayerLock, Box<dyn Error>> {
            Ok(LayerLock {
                id: id(name)?,
                locked,
            })
        };
        write_psd_over(
            &source,
            &written,
            (W as u32, H as u32),
            &[PsdAdditions {
                locks: vec![
                    menu("Plain", true)?,
                    menu("(+) B1", true)?,
                    menu("Pos", false)?,
                    menu("(+) B2", false)?,
                ],
                ..PsdAdditions::default()
            }],
        )?;
        let again = crate::psd_layer_tree(&written)?;
        assert_eq!(locked(&again), [no, no, yes, yes, yes, yes, no, no, no]);
        let read = crate::import_document(&written, &std::fs::read(&written)?)?;
        let locks = |name: &str| locks_of(&read.layers, name);
        assert_eq!(locks("Plain"), Some(all));
        assert_eq!(locks("(+) B1"), Some(all));
        assert_eq!(locks("Pos"), Some(Locks::default()));
        assert_eq!(locks("(+) B2"), Some(Locks::default()));
        assert_eq!(
            locks("Pixels"),
            Some(Locks {
                pixels: true,
                ..Locks::default()
            })
        );
        assert_eq!(locks("art B1"), Some(all));
        // The same ids, the same pictures.
        assert_eq!(id_of(&again, "Plain"), id_of(&tree, "Plain"));
        Ok(())
    }

    #[test]
    fn a_deleted_layer_is_left_out_everywhere() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("psd-layer-gone")?;
        let (grey, red, green, blue, white) = (
            [90, 90, 90, 255],
            [255, 0, 0, 255],
            [0, 255, 0, 255],
            [0, 0, 255, 255],
            [255, 255, 255, 255],
        );
        let source = dir.join("gone.psd");
        write_layered_psd(
            &source,
            64,
            48,
            &[
                raster("Back", fill(0..H, 0..W, grey), true),
                raster("Box", fill(8..20, 8..24, red), true),
                PsdLayer::Group {
                    name: "(+) B".to_owned(),
                    id: Some(40),
                    children: vec![
                        raster("art", fill(4..24, 36..60, green), true),
                        raster("icon", fill(10..14, 44..48, blue), true),
                        raster("(=1) hl", fill(26..28, 40..56, white), false),
                    ],
                },
            ],
        )?;
        let tree = crate::psd_layer_tree(&source)?;
        let (square, art, icon, hl) = (
            id_of(&tree, "Box").ok_or("Box")?,
            id_of(&tree, "art").ok_or("art")?,
            id_of(&tree, "icon").ok_or("icon")?,
            id_of(&tree, "(=1) hl").ok_or("hl")?,
        );
        let whole = crate::load_psd_menu(&source)?;
        let button = whole.buttons.first().ok_or("no button")?;
        assert_eq!(
            [button.x, button.y, button.width, button.height],
            [36, 4, 24, 24]
        );

        let eyes = [
            crate::LayerEye::deleted(art),
            crate::LayerEye::deleted(square),
            crate::LayerEye::deleted(40),
        ];
        let pages = crate::load_menu_pages_placed(&source, false, &eyes, &[])?;
        assert_eq!(pixel(&pages.shared, (10, 10)), Some(grey), "Box gone");
        let set = pages
            .buttons
            .first()
            .and_then(|sets| sets.first())
            .ok_or("the set went with its layer")?;
        assert_eq!(set.bounds, [40, 10, 16, 18], "the icon and the highlight");
        assert_eq!(pixel(&set.picture, (0, 0)), Some([0, 0, 0, 0]), "no art");
        assert_eq!(pixel(&set.picture, (5, 1)), Some(blue));
        let object = crate::load_set_as_object(&source, 0, set, (&eyes, &[], &[]), false)?
            .ok_or("no object")?;
        assert_eq!(pixel(&object, (0, 0)), Some([0, 0, 0, 0]));
        assert_eq!(pixel(&object, (5, 1)), Some(blue));

        let menu = crate::load_psd_menu_placed(&source, &eyes, &[])?;
        let button = menu.buttons.first().ok_or("no button")?;
        assert_eq!(
            [button.x, button.y, button.width, button.height],
            [40, 10, 16, 18]
        );
        assert!(button.subpicture.is_some(), "the highlight stays");
        let artwork = crate::psd_button_artwork(&source, &eyes, &[])?;
        let drawn = artwork
            .buttons
            .first()
            .and_then(|button| button.artwork.as_ref())
            .ok_or("no artwork")?;
        assert_eq!(
            artwork.buttons.first().map(|button| button.place),
            Some([40, 10, 16, 18])
        );
        assert_eq!(
            drawn.values.iter().filter(|value| **value == 1).count(),
            16,
            "the icon alone"
        );

        let ids: Vec<u32> = psd_layer_boxes(&source, &eyes, &[])?
            .iter()
            .map(|found| found.id)
            .collect();
        assert!(!ids.contains(&art) && !ids.contains(&square), "{ids:?}");
        assert!(ids.contains(&icon) && ids.contains(&hl));

        let written = dir.join("written.psd");
        write_psd_over(
            &source,
            &written,
            (64, 48),
            &[PsdAdditions {
                page: 0,
                eyes: eyes.to_vec(),
                ..PsdAdditions::default()
            }],
        )?;
        let tree = crate::psd_layer_tree(&written)?;
        assert!(id_of(&tree, "art").is_none() && id_of(&tree, "Box").is_none());
        assert!(id_of(&tree, "icon").is_some() && id_of(&tree, "(+) B").is_some());
        let read = crate::load_psd_menu(&written)?;
        let button = read.buttons.first().ok_or("no button")?;
        assert_eq!(
            [button.x, button.y, button.width, button.height],
            [40, 10, 16, 18]
        );
        Ok(())
    }

    /// M6.1363: of a layer put there as large as a place may be, only the canvas is drawn to find where it is pressed (all
    /// of it took a gigabyte); off the canvas the whole of its box is. Nine of them together are refused before the first
    /// is stretched.
    #[test]
    fn layers_as_large_as_places_may_be_take_no_gigabytes() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("psd-layers-far")?;
        let source = dir.join("many.psd");
        let red = fill(8..20, 8..24, [255, 0, 0, 255]);
        let small: Vec<PsdLayer> = (0..9)
            .map(|n| raster(&format!("L{n}"), red.clone(), true))
            .collect();
        write_layered_psd(&source, 64, 48, &small)?;
        let far: Vec<LayerPlace> = crate::psd_layer_tree(&source)?
            .iter()
            .filter_map(|node| node.id)
            .map(|id| LayerPlace {
                id,
                x: -4000,
                y: 10,
                width: 8192,
                height: 8192,
            })
            .collect();
        let one = far.get(..1).ok_or("no layers")?;
        let boxes = psd_layer_boxes(&source, &[], one)?;
        let found = boxes
            .iter()
            .find(|found| Some(found.id) == one.first().map(|place| place.id))
            .ok_or("no layer")?;
        assert_eq!(found.shown_box, [-4000, 10, 8192, 8192]);
        assert_eq!(found.on_canvas, [0, 10, 64, 38]);
        assert_eq!(found.opaque.len(), 64 * 38);
        assert!(found.pressed_at(45, 35) && found.pressed_at(-3000, 4000));
        assert!(!found.pressed_at(45, 5) && !found.pressed_at(-4001, 35));

        assert_eq!(far.len(), 9);
        // (What this thread works, not the clock, which a busy machine stretches: M6.1369.)
        let effort = disccraft_test_support::Effort::start();
        let refused = crate::load_menu_pages_placed(&source, false, &[], &far)
            .err()
            .ok_or("nine of the largest were stretched")?;
        assert!(refused.to_string().contains("too many pixels"), "{refused}");
        effort.assert_within(std::time::Duration::from_secs(5), "the refusal");
        Ok(())
    }

    /// M6.1386: a layer's pixels as Paste as Subpicture takes them: the box of what it draws (where its place puts it)
    /// and its alpha, hidden or not; none of a group or of a layer the document does not have.
    #[test]
    fn a_layers_pixels_are_taken_where_it_draws() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("psd-layer-alpha")?;
        // A hidden ramp on rows 10..14, columns 16..48: alpha 0, 8, ..., 248.
        let mut ramp = vec![0_u8; W * H * 4];
        for y in 10..14 {
            for x in 16..48 {
                let alpha = u8::try_from((x - 16) * 8)?;
                if let Some(pixel) = ramp.get_mut((y * W + x) * 4..(y * W + x) * 4 + 4) {
                    pixel.copy_from_slice(&[255, 255, 255, alpha]);
                }
            }
        }
        let source = dir.join("alpha.psd");
        write_layered_psd(
            &source,
            64,
            48,
            &[
                raster("Back", fill(0..H, 0..W, [90, 90, 90, 255]), true),
                raster("Ramp", ramp, false),
                PsdLayer::Group {
                    name: "(+) B".to_owned(),
                    id: Some(40),
                    children: vec![raster("art", fill(8..24, 40..56, [0, 255, 0, 255]), true)],
                },
            ],
        )?;
        let tree = crate::psd_layer_tree(&source)?;
        let id = id_of(&tree, "Ramp").ok_or("Ramp")?;
        let found = psd_layer_alpha(&source, &[], id)?.ok_or("no pixels")?;
        // Column 16 draws nothing (alpha 0): the box starts at 17.
        assert_eq!(found.area, [17, 10, 31, 4]);
        assert_eq!(found.alpha.len(), 31 * 4);
        assert_eq!(
            (
                found.alpha.first(),
                found.alpha.get(30),
                found.alpha.get(31)
            ),
            (Some(&8), Some(&248), Some(&8))
        );
        // Moved 10 down: taken where it was put.
        let place = LayerPlace {
            id,
            x: 17,
            y: 20,
            width: 31,
            height: 4,
        };
        let placed = psd_layer_alpha(&source, &[place], id)?.ok_or("no pixels")?;
        assert_eq!(placed.area, [17, 20, 31, 4]);
        assert_eq!(placed.alpha, found.alpha);
        assert_eq!(psd_layer_alpha(&source, &[], 40)?, None, "a group");
        assert_eq!(psd_layer_alpha(&source, &[], 9_999)?, None);
        Ok(())
    }

    /// M6.1498: a layer's picture as it is pasted as an image: its name, the box of what it draws on the canvas (where
    /// its place puts it; none off the canvas) and its colours; none of a group, of a layer the document does not have,
    /// or of one put off the canvas.
    #[test]
    fn a_layers_picture_is_taken_with_its_colours_on_the_canvas() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("psd-layer-picture")?;
        let source = dir.join("picture.psd");
        let mut art = fill(8..24, 40..56, [0, 200, 40, 255]);
        // Its first column half transparent.
        for y in 8..24 {
            if let Some(pixel) = art.get_mut((y * W + 40) * 4..(y * W + 40) * 4 + 4) {
                pixel.copy_from_slice(&[0, 200, 40, 128]);
            }
        }
        write_layered_psd(
            &source,
            64,
            48,
            &[
                raster("Back", fill(0..H, 0..W, [90, 90, 90, 255]), true),
                PsdLayer::Group {
                    name: "(+) B".to_owned(),
                    id: Some(40),
                    children: vec![raster("art", art, false)],
                },
            ],
        )?;
        let tree = crate::psd_layer_tree(&source)?;
        let id = id_of(&tree, "art").ok_or("art")?;
        let found = psd_layer_picture(&source, &[], id)?.ok_or("no picture")?;
        assert_eq!(found.name, "art");
        assert_eq!(found.area, [40, 8, 16, 16]);
        assert_eq!((found.picture.width, found.picture.height), (16, 16));
        assert_eq!(found.opacity, 100);
        // The half transparent column's alpha (its colour may round on the way).
        assert!(
            found
                .picture
                .rgba
                .get(3)
                .is_some_and(|alpha| (127..=129).contains(alpha))
        );
        assert_eq!(found.picture.rgba.get(4..8), Some(&[0, 200, 40, 255][..]));
        // Put half off the canvas's right edge: only what is on it.
        let place = LayerPlace {
            id,
            x: 56,
            y: 30,
            width: 16,
            height: 16,
        };
        let half = psd_layer_picture(&source, &[place], id)?.ok_or("no picture")?;
        assert_eq!(half.area, [56, 30, 8, 16]);
        assert_eq!(half.picture.rgba.len(), 8 * 16 * 4);
        let away = LayerPlace { x: 80, ..place };
        assert_eq!(
            psd_layer_picture(&source, &[away], id)?,
            None,
            "off the canvas"
        );
        assert_eq!(psd_layer_picture(&source, &[], 40)?, None, "a group");
        assert_eq!(psd_layer_picture(&source, &[], 9_999)?, None);
        Ok(())
    }

    /// M6.1507: a layer of a document with a colour profile of its own (Adobe RGB) is taken as the menu shows it, in
    /// sRGB (its red [200, 40, 40] is [233, 35, 35]); a highlight layer by its numbers, as its colours are taken. (Before:
    /// the document's numbers.)
    #[test]
    fn a_layers_picture_is_in_srgb() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("psd-layer-picture-profile")?;
        let plain = dir.join("plain.psd");
        write_layered_psd(
            &plain,
            64,
            48,
            &[
                raster("Back", fill(0..H, 0..W, [90, 90, 90, 255]), true),
                PsdLayer::Group {
                    name: "(+) B".to_owned(),
                    id: Some(40),
                    children: vec![
                        raster("art", fill(8..24, 40..56, [200, 40, 40, 255]), true),
                        raster("(=1) hl", fill(8..24, 40..56, [255, 0, 0, 255]), false),
                    ],
                },
            ],
        )?;
        let (mut doc, _) = crate::load_document(&plain)?;
        doc.icc_profile = Some(
            craft_cms::Builtin::AdobeRgbCompat
                .profile()
                .to_bytes()
                .to_vec()
                .into(),
        );
        let source = dir.join("adobe.psd");
        crate::save_document(&doc, "psd", &source)?;
        let tree = crate::psd_layer_tree(&source)?;
        let first = |name: &str| -> Result<Vec<u8>, Box<dyn Error>> {
            let id = id_of(&tree, name).ok_or_else(|| name.to_owned())?;
            let found = psd_layer_picture(&source, &[], id)?.ok_or("no picture")?;
            Ok(found
                .picture
                .rgba
                .get(..4)
                .map(<[u8]>::to_vec)
                .unwrap_or_default())
        };
        let art = first("art")?;
        let menu = crate::load_menu_background(&source)?;
        let shown = menu.rgba.get((12 * W + 44) * 4..(12 * W + 44) * 4 + 4);
        assert_eq!(Some(&art[..]), shown);
        assert!(
            art.iter()
                .zip([233, 35, 35, 255])
                .all(|(got, expected)| got.abs_diff(expected) <= 2),
            "{art:?}"
        );
        assert_eq!(first("(=1) hl")?, [255, 0, 0, 255]);
        Ok(())
    }
}
