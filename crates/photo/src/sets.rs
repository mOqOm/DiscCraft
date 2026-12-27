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
    /// M6.1548: whether the layer is a replacement layer the menu made (M6.1524), whose name in the document may still
    /// have the `(=n)` or `(%)` mark the `(!)` took the place of (M6.1535, [`crate::replacement_layer_name`]): it is
    /// wrapped as the replacement layer it is, named so, shown and with a `(=1)` of its shape (docs/encore-behavior.md
    /// 9.134: "(!) fh" made of "(=1) fh" goes into "(+) fh" with a `(=1)`), not as the set's highlight or video frame.
    pub replacement: bool,
}

/// The most layer sets a document is given ([`LayerSet`]); those after are left out.
pub const MOST_LAYER_SETS: usize = 256;

/// Whether the layer `index` of `layers` (one group's layers, or the document's top level, bottom to top) can be made a
/// button set of its own: no group, in no button set nor `(#)` group (the caller does not go into them), no `(+)` or
/// `(#)` layer. M6.1535 (docs/encore-behavior.md 9.134): as Encore's, a `(=n)` or `(%)` layer, a hidden one, one clipped
/// and the base of clipped ones are ([`wrap`] says how they are wrapped).
pub(crate) fn is_free(layers: &[Layer], index: usize) -> bool {
    let Some(layer) = layers.get(index) else {
        return false;
    };
    !matches!(layer.content, LayerContent::Group(_))
        && layer.psd_id.is_some()
        && !crate::is_button_name(&layer.name)
        && !crate::is_page_name(&layer.name)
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
///
/// M6.1584: those of clipped layers go first, so that a base made a set with a layer clipped to it does not take that
/// layer, which is a set of its own, no longer clipped, as Encore makes the two (docs/encore-behavior.md 9.139). Before,
/// the base took it and its own set was left out.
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
    let mut ordered: Vec<&LayerSet> = sets.iter().take(MOST_LAYER_SETS).collect();
    ordered.sort_by_key(|set| !is_clipped(layers, set.layer));
    for set in ordered {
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

/// Whether the layer of `layers` (or of their groups) whose PSD layer id is `id` is clipped to the one under it.
fn is_clipped(layers: &[Layer], id: u32) -> bool {
    layers.iter().any(|layer| match &layer.content {
        LayerContent::Group(group) => is_clipped(&group.children, id),
        _ => layer.psd_id == Some(id) && layer.clipped,
    })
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
/// was found so. As Encore wraps it (docs/encore-behavior.md 9.133, M6.1535 9.134): the set is named as the layer,
/// without a `(=n)` or `(%)` mark; a clipped layer goes alone, no longer clipped (it is drawn whole), a base with the
/// layers clipped to it (still clipped), the `(=1)` layer of the base's shape; a `(=n)` layer is the set's highlight
/// itself, hidden, with no `(=1)` layer made (its id is left unused). M6.1548: but a replacement layer the menu made
/// ([`LayerSet::replacement`]) is named so first.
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
        let clipped = layers.get(index).is_some_and(|layer| layer.clipped);
        // A base takes the layers clipped to it, those over it.
        let over = if clipped {
            0
        } else {
            layers
                .iter()
                .skip(index.saturating_add(1))
                .take_while(|layer| layer.clipped)
                .count()
        };
        let last = index
            .saturating_add(over)
            .min(layers.len().saturating_sub(1));
        let mut wrapped: Vec<Layer> = layers.drain(index..=last).collect();
        let Some(layer) = wrapped.first_mut() else {
            return false;
        };
        layer.clipped = false;
        let name = format!("(+) {}", crate::unmarked_name(&layer.name));
        // M6.1548: a `(=n)` or `(%)` layer made a replacement layer was taken for the set's highlight (hidden: its
        // picture went) or video frame.
        if set.replacement
            && (crate::is_highlight_name(&layer.name) || crate::is_thumbnail_name(&layer.name))
        {
            layer.name = crate::replacement_layer_name(&layer.name);
        }
        if crate::is_highlight_name(&layer.name) {
            layer.visible = false;
        } else if let Some(layer) = wrapped.first() {
            let highlight = highlight_layer(layer, (canvas, format), set, pixels);
            wrapped.push(highlight);
        }
        let mut group = Layer::group(name, wrapped);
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

#[cfg(test)]
mod tests {
    use super::{LayerSet, set_layer_sets};
    use crate::{PsdLayer, write_layered_psd};
    use photocraft_compose::render_layer;
    use photocraft_doc::{Layer, LayerContent};
    use std::error::Error;

    const W: usize = 64;
    const H: usize = 48;

    /// A layer of the canvas drawing over columns `x0..x1` and rows `y0..y1`.
    fn fill(x0: usize, y0: usize, x1: usize, y1: usize) -> Vec<u8> {
        let mut rgba = vec![0_u8; W * H * 4];
        for y in y0..y1 {
            for x in x0..x1 {
                if let Some(pixel) = rgba.get_mut((y * W + x) * 4..(y * W + x) * 4 + 4) {
                    pixel.copy_from_slice(&[200, 100, 50, 255]);
                }
            }
        }
        rgba
    }

    /// Each layer's name, eye and clipping, the top level first as a tree is (bottom to top in a group).
    fn shape(layers: &[Layer]) -> Vec<String> {
        layers
            .iter()
            .map(|layer| match &layer.content {
                LayerContent::Group(group) => {
                    format!("{} {:?}", layer.name, shape(&group.children))
                }
                _ => format!(
                    "{}{}{}",
                    layer.name,
                    if layer.visible { "" } else { " hidden" },
                    if layer.clipped { " clipped" } else { "" }
                ),
            })
            .collect()
    }

    /// M6.1535, Encore CS6 2026-12-25 (docs/encore-behavior.md 9.134): Convert to Button wraps as Encore does the
    /// layers it greyed before: a clipped one alone and no longer clipped, a base with the layer clipped to it (still
    /// clipped) and a `(=1)` of the base's shape alone, a `(=1)` layer as the set's highlight itself (hidden, no `(=1)`
    /// made), a `(%)` one in a set named without its mark (a `(!)` one too), a hidden one as it is. Before, none was
    /// wrapped (the `(!)` one was, in "(+) (!) rp").
    #[test]
    fn layers_encore_wraps_are_wrapped_as_it_wraps_them() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("photo-layer-sets-kinds")?;
        let path = dir.join("kinds.psd");
        let raster = |name: &str, rgba: Vec<u8>, visible: bool| PsdLayer::Raster {
            name: name.to_owned(),
            rgba,
            visible,
        };
        write_layered_psd(
            &path,
            64,
            48,
            &[
                raster("Background", fill(0, 0, W, H), true),
                raster("cb", fill(4, 4, 20, 12), true),
                raster("cc", fill(6, 2, 18, 14), true),
                raster("(=1) fh", fill(24, 4, 40, 12), true),
                raster("(%) vf", fill(44, 4, 60, 12), true),
                raster("hid", fill(4, 20, 20, 28), false),
                raster("(!) rp", fill(24, 20, 40, 28), true),
            ],
        )?;
        let loaded = crate::load_shared(&path)?;
        let (canvas, format) = (loaded.canvas, loaded.doc.pixel_format());
        let mut start: Vec<Layer> = loaded.doc.layers.to_vec();
        for layer in &mut start {
            layer.clipped = layer.name == "cc";
        }
        let id = |name: &str| {
            start
                .iter()
                .find(|layer| layer.name == name)
                .and_then(|layer| layer.psd_id)
                .ok_or(name.to_owned())
        };
        let wrapped = |name: &str| -> Result<Vec<Layer>, Box<dyn Error>> {
            let mut layers = start.clone();
            let set = LayerSet {
                layer: id(name)?,
                set: 900,
                highlight: 901,
                color: [10, 20, 30],
                replacement: false,
            };
            assert_eq!(
                set_layer_sets(&mut layers, canvas, format, &[set], true),
                [900],
                "{name}"
            );
            Ok(layers)
        };
        let rest = ["(=1) fh", "(%) vf", "hid hidden", "(!) rp"];
        let after = |made: &str, kept: &[&str]| {
            let mut all = vec!["Background".to_owned()];
            all.extend(kept.iter().map(|name| (*name).to_owned()));
            all.push(made.to_owned());
            all.extend(rest.iter().map(|name| (*name).to_owned()));
            all
        };
        assert_eq!(
            shape(&wrapped("cc")?),
            after(r#"(+) cc ["cc", "(=1) hidden"]"#, &["cb"])
        );
        let base = wrapped("cb")?;
        assert_eq!(
            shape(&base),
            after(r#"(+) cb ["cb", "cc clipped", "(=1) hidden"]"#, &[])
        );
        // The base's `(=1)` is of its shape alone.
        let (Some(LayerContent::Group(set)), Some(cb)) =
            (base.get(1).map(|layer| &layer.content), start.get(1))
        else {
            return Err("the base's set".into());
        };
        let drawn = |layer: &Layer| {
            let mut shown = layer.clone();
            shown.visible = true;
            shown.clipped = false;
            crate::alpha_bbox(&render_layer(&shown, canvas), canvas)
        };
        let highlight = set.children.last().ok_or("(=1)")?;
        assert_eq!(drawn(highlight), drawn(cb));
        assert_ne!(drawn(highlight), None);
        // M6.1584 (9.139): the base and the layer clipped to it, given in either order, are two sets, the clipped one no
        // longer clipped. Before, the base took it ("(+) cb [cb, cc clipped, (=1)]") and its set was left out.
        for names in [["cb", "cc"], ["cc", "cb"]] {
            let mut layers = start.clone();
            let mut given = Vec::new();
            for (number, name) in (0_u32..).zip(names) {
                given.push(LayerSet {
                    layer: id(name)?,
                    set: 900 + 2 * number,
                    highlight: 901 + 2 * number,
                    color: [10, 20, 30],
                    replacement: false,
                });
            }
            let mut made = set_layer_sets(&mut layers, canvas, format, &given, true);
            made.sort_unstable();
            assert_eq!(made, [900, 902], "{names:?}");
            let mut all = vec!["Background".to_owned()];
            all.push(r#"(+) cb ["cb", "(=1) hidden"]"#.to_owned());
            all.push(r#"(+) cc ["cc", "(=1) hidden"]"#.to_owned());
            all.extend(rest.iter().map(|name| (*name).to_owned()));
            assert_eq!(shape(&layers), all, "{names:?}");
        }

        let mut kinds = start.clone();
        for layer in &mut kinds {
            layer.clipped = false;
        }
        let kept: Vec<String> = ["cb", "cc"].map(str::to_owned).to_vec();
        for (name, made) in [
            ("(=1) fh", r#"(+) fh ["(=1) fh hidden"]"#),
            ("(%) vf", r#"(+) vf ["(%) vf", "(=1) hidden"]"#),
            ("hid", r#"(+) hid ["hid hidden", "(=1) hidden"]"#),
            ("(!) rp", r#"(+) rp ["(!) rp", "(=1) hidden"]"#),
        ] {
            let mut layers = kinds.clone();
            let set = LayerSet {
                layer: id(name)?,
                set: 900,
                highlight: 901,
                color: [10, 20, 30],
                replacement: false,
            };
            assert_eq!(
                set_layer_sets(&mut layers, canvas, format, &[set], true),
                [900]
            );
            let names = shape(&layers);
            assert!(names.contains(&made.to_owned()), "{name}: {names:?}");
            assert_eq!(names.len(), 7, "{name}: {names:?}");
            assert!(
                kept.iter().all(|kept| names.contains(kept)),
                "{name}: {names:?}"
            );
        }
        Ok(())
    }
}
