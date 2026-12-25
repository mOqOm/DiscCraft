//! Layers of a menu's document made button sets (M6.1523): Encore's Convert to Button on a layer chosen with the Direct
//! Selection tool wraps the layer where it is into a `(+)` group of its name, with a hidden `(=1)` layer over it of its
//! shape in one colour, the colour set's first highlight group's (docs/encore-behavior.md 9.133).

use std::collections::HashSet;

use photocraft_compose::render_layer;
use photocraft_doc::{BlendMode, Layer, LayerContent, PixelFormat};
use photocraft_geom::Rect;

/// A layer of a document made a button set (M6.1523): the layer by its PSD layer id (`lyid`), the PSD layer ids of the
/// `(+)` group made around it and of the `(=1)` layer made in the group over it, and that layer's colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LayerSet {
    /// The layer's PSD layer id.
    pub layer: u32,
    /// The PSD layer id of the `(+)` group made around it.
    pub set: u32,
    /// The PSD layer id of the `(=1)` layer made in the group.
    pub highlight: u32,
    /// The `(=1)` layer's colour.
    pub color: [u8; 3],
}

/// The most layer sets a document is given ([`LayerSet`]); those after are left out.
pub const MOST_LAYER_SETS: usize = 256;

/// Whether the layer `index` of `layers` (one group's layers, or the document's top level, bottom to top) can be made a
/// button set of its own: no group, in no button set nor `(#)` group (the caller does not go into them), no `(=n)`,
/// `(%)`, `(+)` or `(#)` layer, neither clipped nor the base a layer above is clipped to (in a group of its own it would
/// be drawn otherwise).
pub(crate) fn is_free(layers: &[Layer], index: usize) -> bool {
    let Some(layer) = layers.get(index) else {
        return false;
    };
    let name = &layer.name;
    !matches!(layer.content, LayerContent::Group(_))
        && layer.psd_id.is_some()
        && !crate::is_highlight_name(name)
        && !crate::is_thumbnail_name(name)
        && !crate::is_button_name(name)
        && !crate::is_page_name(name)
        && !layer.clipped
        && !layers
            .get(index.saturating_add(1))
            .is_some_and(|above| above.clipped)
}

/// Whether a group's layers can hold free layers ([`is_free`]): no button set, no `(#)` group.
pub(crate) fn holds_free(layer: &Layer) -> bool {
    matches!(layer.content, LayerContent::Group(_))
        && !crate::is_button_name(&layer.name)
        && !crate::is_page_name(&layer.name)
}

/// Wraps each layer `sets` names into its button set, where it is (M6.1523), in their order. One is left out (the layer
/// stays as it is) when its three ids are not three, when the layer is not free ([`is_free`]: one deleted since, put in
/// a set in an editor, or the PSD replaced), and when the document has its group's or its `(=1)` layer's id (a PSD saved
/// with the set already, or another layer given the id since): the document's own layer of the id is then what the
/// menu's button of the id is. `pixels`: the `(=1)` layer gets the layer's shape (else it is left empty, for a tree of
/// names). At most [`MOST_LAYER_SETS`]. The ids of the sets made.
pub(crate) fn set_layer_sets(
    layers: &mut Vec<Layer>,
    canvas: Rect,
    format: PixelFormat,
    sets: &[LayerSet],
    pixels: bool,
) -> Vec<u32> {
    let mut made = Vec::new();
    if sets.is_empty() {
        return made;
    }
    let mut ids = HashSet::new();
    gather_ids(layers, &mut ids);
    for set in sets.iter().take(MOST_LAYER_SETS) {
        let three = set.layer != set.set && set.layer != set.highlight && set.set != set.highlight;
        if !three || ids.contains(&set.set) || ids.contains(&set.highlight) {
            continue;
        }
        if wrap(layers, (canvas, format), set, pixels) {
            ids.insert(set.set);
            ids.insert(set.highlight);
            made.push(set.set);
        }
    }
    made
}

/// The PSD layer ids of `layers` and the layers in them.
fn gather_ids(layers: &[Layer], ids: &mut HashSet<u32>) {
    for layer in layers {
        if let Some(id) = layer.psd_id {
            ids.insert(id);
        }
        if let LayerContent::Group(group) = &layer.content {
            gather_ids(&group.children, ids);
        }
    }
}

/// Wraps the free layer `set` names among `layers` (or in their groups that hold free layers) into its set; whether it
/// was found so.
fn wrap(
    layers: &mut Vec<Layer>,
    (canvas, format): (Rect, PixelFormat),
    set: &LayerSet,
    pixels: bool,
) -> bool {
    let found = layers
        .iter()
        .position(|layer| layer.psd_id == Some(set.layer) && !layer.is_group());
    if let Some(index) = found {
        if !is_free(layers, index) {
            return false;
        }
        let layer = layers.remove(index);
        let highlight = highlight_layer(&layer, (canvas, format), set, pixels);
        let mut group = Layer::group(format!("(+) {}", layer.name), vec![layer, highlight]);
        group.psd_id = Some(set.set);
        layers.insert(index, group);
        return true;
    }
    layers.iter_mut().any(|layer| {
        holds_free(layer)
            && match &mut layer.content {
                LayerContent::Group(group) => {
                    wrap(&mut group.children, (canvas, format), set, pixels)
                }
                _ => false,
            }
    })
}

/// The `(=1)` layer of `layer`'s set: hidden, its shape (each pixel's alpha as the layer draws it, shown and at full
/// opacity) in `set`'s colour, over the box the layer draws in.
fn highlight_layer(
    layer: &Layer,
    (canvas, format): (Rect, PixelFormat),
    set: &LayerSet,
    pixels: bool,
) -> Layer {
    let mut highlight = Layer::raster("(=1)", format);
    highlight.visible = false;
    highlight.blend = BlendMode::Normal;
    highlight.psd_id = Some(set.highlight);
    if !pixels {
        return highlight;
    }
    let mut drawn = layer.clone();
    drawn.visible = true;
    drawn.opacity = 1.0;
    let buffer = render_layer(&drawn, canvas);
    let Some(area) = crate::alpha_bbox(&buffer, canvas) else {
        return highlight;
    };
    let (Some(mut image), Some(at)) = (
        crate::crop_buffer_to_image(&buffer, area, canvas),
        crate::relative_to_absolute(area, canvas),
    ) else {
        return highlight;
    };
    let [red, green, blue] = set.color;
    for pixel in image.rgba.as_chunks_mut::<4>().0 {
        pixel[0] = red;
        pixel[1] = green;
        pixel[2] = blue;
    }
    if let Some(surface) = highlight.surface_mut() {
        // (A box the layer drew in is no larger than the canvas.)
        let _ = surface.try_write_interleaved(at, &image.rgba);
    }
    highlight
}
