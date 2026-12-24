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
    /// Where it is opaque enough to be pressed (its alpha half or more), over [`PsdLayerBox::on_canvas`] row by row;
    /// empty when that is larger than [`MAX_PRESS_PIXELS`] (then the whole box), or nothing.
    pub opaque: Vec<bool>,
    /// The part of [`PsdLayerBox::shown_box`] on the canvas (M6.1363: of a layer put there far larger than the canvas,
    /// only this is drawn to find its opaque pixels; all of the largest one took a gigabyte).
    pub on_canvas: [i64; 4],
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
    let loaded = crate::load_shared(path)?;
    let (doc, canvas) = (&loaded.doc, loaded.canvas);
    let mut layers = doc.layers.clone();
    crate::set_eyes(&mut layers, eyes);
    let paged = layers.iter().any(crate::is_page_group);
    let mut out = Vec::new();
    let mut pages = 0usize;
    let bottom = layers.first().and_then(|layer| layer.psd_id);
    for layer in &layers {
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
        };
        boxes_of(layer, &walk, &mut out);
    }
    for found in &mut out {
        found.bottom = Some(found.id) == bottom;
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
        let inner = Walk {
            canvas: walk.canvas,
            places: walk.places,
            page: walk.page,
            set,
            shown,
        };
        for child in &group.children {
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
        opaque,
        on_canvas,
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
    let canvas = loaded.canvas;
    let Some(layer) = drawing_layer(&loaded.doc.layers, id) else {
        return Ok(None);
    };
    let mut alone = layer.clone();
    crate::force_visible(&mut alone);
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
    use super::{LayerPlace, psd_layer_alpha, psd_layer_boxes};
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
        let menu = crate::load_psd_menu_placed(&source, &places)?;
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
}
