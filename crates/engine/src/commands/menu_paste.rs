//! M6.1498: Edit ▸ Paste of what the Direct Selection tool chose on a menu together, as Encore pastes it
//! (docs/encore-behavior.md 9.126): copies of texts, images and shapes, and of layers of a menu's PSD as images, a little
//! right of and below where they were, in no button set.

use super::{always_enabled, object};
use crate::params::{opt_bool, opt_u64, req_u64};
use crate::{CommandResult, CommandSpec, Session};
use disccraft_project::{GraphicKind, MenuGraphic, MenuId, MenuText, Rect, frame_size};
use serde::Deserialize;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// The most things one paste makes.
const MOST_PASTED: usize = 256;

/// The most files of one name the folder of the menu files is searched for a free name.
const MOST_SAME_NAMES: u32 = 1_000;

pub(crate) const COMMANDS: &[CommandSpec] = &[CommandSpec {
    id: "menu.pasteObjects",
    label: "Paste",
    menu: &["Edit"],
    shortcut: None,
    params: r#"{"menu": id, "texts"?: [a text object (as the project file holds it)], "graphics"?: [a menu graphic (as the project file holds it)], "psdLayers"?: [{"menu": id, "layer": PSD layer id} (a layer of that menu's PSD, as the menu draws it on its canvas: a PNG of it is written into the folder of the project's menu files and placed as an image)], "dx"?: n, "dy"?: n (how far right and down of where they were, in frame pixels; all kept in the frame together), "from"?: id (the menu the texts, graphics and layers were copied from: on a DVD's menu of the other shape they are as wide on the screen, their places across from the left edge of the top one and their widths 3/4 onto 16:9, 4/3 onto 4:3), "fromWidescreen"?: bool (whether the menu they were copied on was 16:9 when they were copied, for the same: else `from`'s shape now; M6.1512: also for a menu gone since), "left"?: n (that left edge, in frame pixels: of a button pasted with them, which is over them; else the last text's, else the last graphic's, else that of the top layer in its PSD)} → {"texts": [index], "graphics": [index] (the graphics', then the layers' images), "left": n | null (the left edge they were widened about, on a menu of the other shape)}"#,
    enabled: always_enabled,
    run: run_paste_objects,
    journal: true,
}];

/// A layer of a menu's PSD to paste.
#[derive(Clone, Copy, Debug, Deserialize)]
struct LayerOf {
    menu: u64,
    layer: u32,
}

/// The list `name` of `params` (empty when left out).
fn list<T: serde::de::DeserializeOwned>(
    params: &Value,
    name: &str,
    kind: &str,
) -> Result<Vec<T>, String> {
    match params.get(name) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(value) => serde_json::from_value(value.clone())
            .map_err(|error| format!("parameter \"{name}\" must be a list of {kind}: {error}")),
    }
}

fn run_paste_objects(session: &mut Session, params: &Value) -> CommandResult {
    let menu = MenuId(req_u64(params, "menu")?);
    if session.project.menu(menu).is_none() {
        return Err(format!("menu {} does not exist", menu.0));
    }
    let texts: Vec<MenuText> = list(params, "texts", "text objects")?;
    let graphics: Vec<MenuGraphic> = list(params, "graphics", "menu graphics")?;
    let layers: Vec<LayerOf> = list(params, "psdLayers", "PSD layers")?;
    let count = texts.len() + graphics.len() + layers.len();
    if count == 0 {
        return Err("there is nothing to paste".to_string());
    }
    if count > MOST_PASTED {
        return Err(format!("at most {MOST_PASTED} things are pasted at once"));
    }
    let frame = frame_size(&session.project.settings);
    let along = (
        opt_u64(params, "dx")?.unwrap_or(0),
        opt_u64(params, "dy")?.unwrap_or(0),
    );
    let from = opt_u64(params, "from")?.map(MenuId);
    let from_shape = match from {
        Some(from) => Some(
            session
                .project
                .menu(from)
                .ok_or_else(|| format!("menu {} does not exist", from.0))?
                .widescreen,
        ),
        None => None,
    };
    // M6.1512: the shape it was copied on, which a menu gone since (or of another shape since) does not tell.
    let from_shape = opt_bool(params, "fromWidescreen")?.or(from_shape);
    let left = opt_u64(params, "left")?
        .map(|left| {
            u16::try_from(left)
                .ok()
                .filter(|left| *left < frame.0)
                .ok_or_else(|| {
                    format!(
                        "parameter \"left\" must be a column of the frame (below {})",
                        frame.0
                    )
                })
        })
        .transpose()?;
    let before = session.project.clone();
    let mut written = Vec::new();
    let pasted = paste(
        session,
        (menu, from_shape, left),
        (texts, graphics, &layers),
        (along, frame),
        &mut written,
    );
    if pasted.is_err() {
        // All or nothing: the pictures of the layers written before it failed go too (none of the project's).
        session.project = before;
        for file in written {
            let _ = std::fs::remove_file(file);
        }
    }
    pasted
}

/// Pastes `texts`, `graphics` and images of `layers` on `menu` (copied on a menu that was 16:9 or not, `from_shape`: on a
/// menu of the other shape made as wide on the screen about `left`, [`widened`]), moved by `along` and kept in a frame of
/// `frame` pixels together; the PNGs of the layers' images go into `written` as they are written.
fn paste(
    session: &mut Session,
    (menu, from_shape, left): (MenuId, Option<bool>, Option<u16>),
    (mut texts, mut graphics, layers): (Vec<MenuText>, Vec<MenuGraphic>, &[LayerOf]),
    (along, frame): ((u64, u64), (u16, u16)),
    written: &mut Vec<PathBuf>,
) -> CommandResult {
    let own = graphics.len();
    for layer in layers {
        let graphic = layer_image(session, *layer, frame, written)?;
        graphics.push(graphic);
    }
    let shown = session
        .project
        .menu(menu)
        .ok_or_else(|| format!("menu {} does not exist", menu.0))?
        .clone();
    let mut widened_about = None;
    if let Some(widescreen) = from_shape {
        // The texts as the menu they were copied on drew them: by its shape alone (`disccraft_menu::text_bounds`).
        let source = disccraft_project::Menu {
            widescreen,
            ..shown.clone()
        };
        let left = left.or_else(|| top_left(session, &source, (&texts, &graphics, own), layers));
        widened_about = widened((&source, &shown), (&mut texts, &mut graphics), left, frame);
    }
    let rects: Vec<Rect> = texts
        .iter()
        .map(|text| disccraft_menu::text_bounds(&shown, text))
        // A graphic's rectangle and what it covers turned (the project keeps the rectangle in the frame).
        .chain(graphics.iter().flat_map(|graphic| {
            [
                graphic.rect,
                disccraft_project::rotated_bounds(graphic.rect, graphic.orientation.angle),
            ]
        }))
        .collect();
    let (dx, dy) = kept_in_frame(&rects, along, frame);
    let mut placed_texts = Vec::new();
    for text in &mut texts {
        let (x, y) = (moved(text.x, dx, frame.0), moved(text.y, dy, frame.1));
        let value = serde_json::to_value(&*text).map_err(|error| error.to_string())?;
        let made = super::menu_text::run_place_text(
            session,
            &serde_json::json!({ "menu": menu.0, "text": value, "x": x, "y": y }),
        )?;
        placed_texts.push(made.get("index").cloned().unwrap_or(Value::Null));
    }
    let mut placed_graphics = Vec::new();
    for mut graphic in graphics {
        graphic.rect.x = moved(graphic.rect.x, dx, frame.0);
        graphic.rect.y = moved(graphic.rect.y, dy, frame.1);
        graphic.hidden = false;
        graphic.locked = false;
        let index = session
            .project
            .add_menu_graphic(menu, graphic)
            .map_err(|error| error.to_string())?;
        placed_graphics.push(Value::from(u64::try_from(index).unwrap_or(u64::MAX)));
    }
    Ok(object(&[
        ("texts", Value::Array(placed_texts)),
        ("graphics", Value::Array(placed_graphics)),
        ("left", widened_about.map_or(Value::Null, Value::from)),
    ]))
}

/// M6.1505 (docs/encore-behavior.md 9.128), M6.1512 (9.131): `texts` and `graphics` copied on `source` made as wide on
/// the screen on `target`, as Encore pastes on a DVD's menu of the other shape what was copied on one ([`pasted_width_scale`]:
/// its pixels are 4/3 as wide on a 16:9 menu): their places across from the left edge of the top one (`left`, else
/// [`top_left`]'s), which stays where it was, and the graphics' widths and the texts' characters 3/4 onto 16:9, 4/3 onto
/// 4:3 (Encore CS6, NTSC). A menu of the same shape and an HD frame take them as they are. The left edge widened about.
///
/// [`pasted_width_scale`]: disccraft_project::pasted_width_scale
fn widened(
    (source, target): (&disccraft_project::Menu, &disccraft_project::Menu),
    (texts, graphics): (&mut [MenuText], &mut [MenuGraphic]),
    left: Option<u16>,
    frame: (u16, u16),
) -> Option<u16> {
    let scale = disccraft_project::pasted_width_scale(frame, source.widescreen, target.widescreen)?;
    let left = left?;
    let across = |x: u16| disccraft_project::widened_x(x, left, scale, frame.0);
    for text in texts.iter_mut() {
        let was = disccraft_menu::text_bounds(source, text).x;
        text.frame_scale = Some(disccraft_project::widened_frame_scale(
            text.frame_scale,
            source.widescreen,
            scale,
        ));
        let now = disccraft_menu::text_bounds(target, text).x;
        let wanted = i32::from(across(was)) - i32::from(now) + i32::from(text.x);
        text.x =
            u16::try_from(wanted.clamp(0, i32::from(frame.0.saturating_sub(1)))).unwrap_or(text.x);
    }
    for graphic in graphics.iter_mut() {
        let width = disccraft_project::widened_side(graphic.rect.w, scale, frame.0);
        graphic.rect.x = across(graphic.rect.x).min(frame.0.saturating_sub(width));
        graphic.rect.w = width;
    }
    Some(left)
}

/// M6.1512 (docs/encore-behavior.md 9.131): the left edge of the top one of what is pasted, as `source` draws it, which
/// Encore keeps where it was on a menu of the other shape: the last text's (texts are drawn over the graphics, each over
/// the ones before), else the last of the first `own` graphics', else that of the image of the top one of `layers` in its
/// PSD (the graphics after the first `own`, in the order of `layers`).
fn top_left(
    session: &Session,
    source: &disccraft_project::Menu,
    (texts, graphics, own): (&[MenuText], &[MenuGraphic], usize),
    layers: &[LayerOf],
) -> Option<u16> {
    if let Some(text) = texts.last() {
        return Some(disccraft_menu::text_bounds(source, text).x);
    }
    if let Some(graphic) = own.checked_sub(1).and_then(|last| graphics.get(last)) {
        return Some(graphic.rect.x);
    }
    let top = (0..layers.len()).min_by_key(|index| {
        layers
            .get(*index)
            .and_then(|layer| from_the_top(session, *layer))
            .unwrap_or(usize::MAX)
    })?;
    graphics
        .get(own.saturating_add(top))
        .map(|graphic| graphic.rect.x)
}

/// How many layers are over `layer` in its menu's PSD (a group's before its own), as its Layers panel lists them; `None`
/// when the PSD cannot be read or has no such layer.
fn from_the_top(session: &Session, layer: LayerOf) -> Option<usize> {
    fn find(nodes: &[disccraft_photo::PsdTreeNode], id: u32, seen: &mut usize) -> bool {
        for node in nodes {
            if node.id == Some(id) {
                return true;
            }
            *seen = seen.saturating_add(1);
            if find(&node.children, id, seen) {
                return true;
            }
        }
        false
    }
    let path = session
        .project
        .menu(MenuId(layer.menu))?
        .background
        .document()
        .and_then(|asset| session.project.assets.get(&asset))
        .map(|asset| PathBuf::from(&asset.path))?;
    let tree = disccraft_photo::psd_layer_tree(&path).ok()?;
    let mut seen = 0;
    find(&tree, layer.layer, &mut seen).then_some(seen)
}

/// How far right and down (`along`) things covering `rects` go so that all of them stay in a frame of `frame` pixels
/// (as a group of buttons moves; not past its left or top edge when they are wider than it).
fn kept_in_frame(rects: &[Rect], (dx, dy): (u64, u64), frame: (u16, u16)) -> (u16, u16) {
    let Some(group) = disccraft_project::bounds(rects) else {
        return (0, 0);
    };
    let room =
        |at: u16, side: u16, edge: u16| u64::from(edge.saturating_sub(at.saturating_add(side)));
    let keep = |wanted: u64, room: u64| u16::try_from(wanted.min(room)).unwrap_or(0);
    (
        keep(dx, room(group.x, group.w, frame.0)),
        keep(dy, room(group.y, group.h, frame.1)),
    )
}

/// `at` moved `by` pixels, kept on a frame of `size` pixels.
fn moved(at: u16, by: u16, size: u16) -> u16 {
    at.saturating_add(by).min(size.saturating_sub(1))
}

/// The layer `layer.layer` of the PSD of menu `layer.menu`, as that menu draws it on its canvas, as an image graphic:
/// a PNG written into the folder of the project's menu files (an asset of the menu's own, not listed among the
/// assets; put in `written`), over the frame rectangle the layer covers, at the layer's opacity.
fn layer_image(
    session: &mut Session,
    layer: LayerOf,
    frame: (u16, u16),
    written: &mut Vec<PathBuf>,
) -> Result<MenuGraphic, String> {
    let source = MenuId(layer.menu);
    let menu = session
        .project
        .menu(source)
        .ok_or_else(|| format!("menu {} does not exist", source.0))?;
    let path = menu
        .background
        .document()
        .and_then(|asset| session.project.assets.get(&asset))
        .map(|asset| PathBuf::from(&asset.path))
        .filter(|path| disccraft_photo::is_document(path))
        .ok_or_else(|| format!("menu {} is not made from a layered document", source.0))?;
    let found =
        disccraft_photo::psd_layer_picture(&path, &disccraft_menu::layer_places(menu), layer.layer)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| {
                format!(
                    "the document of menu {} has no layer {} that draws on its canvas",
                    source.0, layer.layer
                )
            })?;
    let canvas = disccraft_photo::picture_size(&path).map_err(|error| error.to_string())?;
    let place = disccraft_project::CanvasPlace::of(menu, canvas, frame);
    let rect = frame_rect(found.area, &place, frame)?;
    let file = write_picture(session, &found.name, &found.picture)?;
    written.push(file.clone());
    let asset = session
        .project
        .add_asset(&file)
        .map_err(|error| error.to_string())?;
    if let Some(added) = session.project.assets.get_mut(&asset) {
        // Part of the menu, as Encore's copy is a layer of it (M6.399's menu files: not listed among the assets).
        added.menu_file = true;
    }
    Ok(MenuGraphic {
        rect,
        kind: GraphicKind::Image { asset },
        opacity: found.opacity,
        shadow: None,
        orientation: Default::default(),
        hidden: false,
        locked: false,
        replacement: false,
        effects: Default::default(),
    })
}

/// The frame rectangle over the box `area` (left, top, width, height) of a canvas `place` puts in a frame of `frame`
/// pixels: its edges to the nearest pixel, at least a pixel a side, inside the frame.
fn frame_rect(
    area: [i64; 4],
    place: &disccraft_project::CanvasPlace,
    frame: (u16, u16),
) -> Result<Rect, String> {
    let [kx, _, _, ky, ex, ey] = place.frame_to_canvas();
    if !(kx.is_finite() && ky.is_finite() && kx > 0.0 && ky > 0.0) {
        return Err("the layer is too large".to_string());
    }
    let [left, top, width, height] = area;
    // Canvas pixels well within f64's exact integers; `as` saturates, then each edge is kept on the frame.
    let edge = |canvas: i64, scale: f64, offset: f64, size: u16| {
        let at = ((canvas as f64 - offset) / scale).round();
        u16::try_from((at as i64).clamp(0, i64::from(size))).unwrap_or(0)
    };
    let x0 = edge(left, kx, ex, frame.0).min(frame.0.saturating_sub(1));
    let y0 = edge(top, ky, ey, frame.1).min(frame.1.saturating_sub(1));
    let x1 = edge(left.saturating_add(width), kx, ex, frame.0).max(x0.saturating_add(1));
    let y1 = edge(top.saturating_add(height), ky, ey, frame.1).max(y0.saturating_add(1));
    Ok(Rect {
        x: x0,
        y: y0,
        w: x1 - x0,
        h: y1 - y0,
    })
}

/// Writes `picture` as a PNG named after the layer `name` in the folder of the project's menu files, under a name no
/// file there has.
fn write_picture(
    session: &Session,
    name: &str,
    picture: &disccraft_photo::Image8,
) -> Result<PathBuf, String> {
    let folder = session.menu_folder();
    std::fs::create_dir_all(&folder).map_err(|error| format!("{}: {error}", folder.display()))?;
    let stem = super::bluray::file_stem(if name.trim().is_empty() {
        "layer"
    } else {
        name
    });
    let file = free_file(session, &folder, &stem, "png")
        .ok_or_else(|| format!("{}: no free name for {stem}.png", folder.display()))?;
    let failed = |error: String| format!("{}: {error}", file.display());
    let target = std::fs::File::create(&file).map_err(|error| failed(error.to_string()))?;
    let mut encoder = png::Encoder::new(
        std::io::BufWriter::new(target),
        picture.width,
        picture.height,
    );
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder
        .write_header()
        .map_err(|error| failed(error.to_string()))?;
    writer
        .write_image_data(&picture.rgba)
        .map_err(|error| failed(error.to_string()))?;
    writer.finish().map_err(|error| failed(error.to_string()))?;
    session.made_file(&file);
    Ok(file)
}

/// A file of `extension` (a PNG, M6.1525: a PSD) in `folder` named `stem` (then `stem-2` and on) that no file has and
/// DiscCraft makes no other file as.
pub(super) fn free_file(
    session: &Session,
    folder: &Path,
    stem: &str,
    extension: &str,
) -> Option<PathBuf> {
    (1..=MOST_SAME_NAMES)
        .map(|n| {
            folder.join(if n == 1 {
                format!("{stem}.{extension}")
            } else {
                format!("{stem}-{n}.{extension}")
            })
        })
        .find(|file| !file.exists() && !session.has_file(file))
}

#[cfg(test)]
mod tests {
    use crate::Session;
    use disccraft_project::{GraphicKind, MenuId, MenuText, Rect};
    use serde_json::{Value, json};
    use std::error::Error;
    use std::path::PathBuf;

    /// A 720 x 480 DVD menu PSD: a dark background and, in the button set B, an art layer at 300..400 x 200..240
    /// (green, its first column half transparent).
    fn menu_psd(path: &std::path::Path) -> Result<(), Box<dyn Error>> {
        use disccraft_photo::PsdLayer;
        let fill = |x0: usize, y0: usize, x1: usize, y1: usize, colour: [u8; 4]| {
            let mut rgba = vec![0_u8; 720 * 480 * 4];
            for y in y0..y1 {
                for x in x0..x1 {
                    let at = (y * 720 + x) * 4;
                    if let Some(pixel) = rgba.get_mut(at..at + 4) {
                        pixel.copy_from_slice(&colour);
                    }
                }
            }
            rgba
        };
        let raster = |name: &str, rgba: Vec<u8>| PsdLayer::Raster {
            name: name.to_owned(),
            rgba,
            visible: true,
        };
        disccraft_photo::write_layered_psd(
            path,
            720,
            480,
            &[
                raster("Background", fill(0, 0, 720, 480, [20, 30, 90, 255])),
                PsdLayer::Group {
                    name: "(+) B".to_owned(),
                    id: None,
                    children: vec![raster("art", fill(300, 200, 400, 240, [0, 200, 40, 255]))],
                },
            ],
        )?;
        disccraft_photo::state_pixel_aspect(path, (10, 11))?;
        Ok(())
    }

    fn index_list(value: &Value, key: &str) -> Vec<u64> {
        value
            .get(key)
            .and_then(Value::as_array)
            .map(|list| list.iter().filter_map(Value::as_u64).collect())
            .unwrap_or_default()
    }

    /// M6.1498 (docs/encore-behavior.md 9.126): a text, a shape and a layer of the menu's PSD are pasted as copies 20
    /// pixels right and down, the layer as an image of what it draws (a PNG among the menu's own files, at the layer's
    /// frame rectangle), all in one step; asked past the frame's edge they stop at it together. A layer the PSD does not
    /// have pastes nothing (all or nothing), and nothing to paste is refused.
    #[test]
    fn texts_images_and_psd_layers_are_pasted_as_copies() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("paste-objects")?;
        let path = dir.join("Paste.psd");
        menu_psd(&path)?;
        let mut session = Session::new();
        let imported =
            session.execute("menu.import", &json!({ "path": path.to_string_lossy() }))?;
        let menu = MenuId(imported.get("menu").and_then(Value::as_u64).ok_or("menu")?);
        session.execute(
            "menu.addText",
            &json!({ "menu": menu.0, "text": "TX", "x": 100, "y": 100 }),
        )?;
        session.execute(
            "menu.addShape",
            &json!({ "menu": menu.0, "shape": "rectangle", "x": 500, "y": 300, "w": 80, "h": 60, "opacity": 40 }),
        )?;
        let tree = disccraft_photo::psd_layer_tree(&path)?;
        let art = tree
            .iter()
            .find(|node| node.name == "(+) B")
            .and_then(|set| set.children.iter().find(|node| node.name == "art"))
            .and_then(|node| node.id)
            .ok_or("art")?;
        let shown = session.project.menu(menu).ok_or("menu")?.clone();
        let copy = |dx: u64, layer: u32| {
            json!({
                "menu": menu.0,
                "texts": [shown.texts[0]],
                "graphics": [shown.graphics[0]],
                "psdLayers": [{ "menu": menu.0, "layer": layer }],
                "dx": dx, "dy": 20,
            })
        };
        let steps = session.undo_depth();
        let pasted = session.execute("menu.pasteObjects", &copy(20, art))?;
        assert_eq!(index_list(&pasted, "texts"), [1]);
        assert_eq!(index_list(&pasted, "graphics"), [1, 2]);
        assert_eq!(session.undo_depth(), steps + 1, "one step");
        let now = session.project.menu(menu).ok_or("menu")?.clone();
        assert_eq!(
            (now.texts[1].text.as_str(), now.texts[1].x, now.texts[1].y),
            ("TX", 120, 120)
        );
        assert_eq!(
            now.graphics[1].rect,
            Rect {
                x: 520,
                y: 320,
                w: 80,
                h: 60
            }
        );
        assert_eq!(now.graphics[1].opacity, 40);
        // The art (300..400 x 200..240 on a canvas that fills the frame), 20 right and down.
        let image = &now.graphics[2];
        assert_eq!(
            image.rect,
            Rect {
                x: 320,
                y: 220,
                w: 100,
                h: 40
            }
        );
        let GraphicKind::Image { asset } = image.kind else {
            return Err("not an image".into());
        };
        let asset = session.project.assets.get(&asset).ok_or("asset")?;
        assert!(asset.menu_file, "part of the menu, not listed");
        let file = std::path::PathBuf::from(&asset.path);
        assert_eq!(file.parent(), Some(session.menu_folder().as_path()));
        let picture = disccraft_photo::load_image(&file)?;
        assert_eq!((picture.width, picture.height), (100, 40));
        assert_eq!(picture.rgba.get(..4), Some(&[0, 200, 40, 255][..]));

        // Asked 700 right: the copies stop at the frame's right edge together (the shape's at 720).
        session.execute("menu.pasteObjects", &copy(700, art))?;
        let far = session.project.menu(menu).ok_or("menu")?.clone();
        assert_eq!(far.graphics[3].rect.x, 720 - 80);
        assert_eq!(far.graphics[4].rect.x, 300 + 140);
        assert_eq!(far.texts[2].x, 100 + 140);

        let before = session.project.clone();
        assert!(
            session
                .execute("menu.pasteObjects", &copy(20, 9_999))
                .is_err()
        );
        assert_eq!(session.project, before, "nothing pasted");
        assert!(
            session
                .execute("menu.pasteObjects", &json!({ "menu": menu.0 }))
                .is_err()
        );
        session.undo()?;
        session.undo()?;
        assert_eq!(session.project.menu(menu).ok_or("menu")?.texts.len(), 1);
        Ok(())
    }

    /// The file of the one image graphic of `menu` pasted from a layer, and what it holds.
    fn pasted_picture(
        session: &Session,
        menu: MenuId,
    ) -> Result<(PathBuf, Vec<u8>), Box<dyn Error>> {
        let shown = session.project.menu(menu).ok_or("menu")?;
        let asset = shown
            .graphics
            .iter()
            .find_map(|graphic| match graphic.kind {
                GraphicKind::Image { asset } => Some(asset),
                _ => None,
            })
            .ok_or("no image")?;
        let file = PathBuf::from(&session.project.assets.get(&asset).ok_or("asset")?.path);
        let bytes = std::fs::read(&file).map_err(|error| format!("{}: {error}", file.display()))?;
        Ok((file, bytes))
    }

    /// M6.1498: the PNG a pasted layer is written as stays while Undo can bring the paste back: after Undo and Redo the
    /// image is the same file with the same pixels, before the project is saved and after (when it lies beside the
    /// project file), also when the project was saved between them; a paste after Undo writes another file. A paste
    /// refused for a layer the PSD does not have leaves no PNG of the layers before it.
    #[test]
    fn a_pasted_layers_picture_stays_for_redo() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("paste-objects-redo")?;
        let path = dir.join("Paste.psd");
        menu_psd(&path)?;
        let mut session = Session::new();
        let imported =
            session.execute("menu.import", &json!({ "path": path.to_string_lossy() }))?;
        let menu = MenuId(imported.get("menu").and_then(Value::as_u64).ok_or("menu")?);
        let tree = disccraft_photo::psd_layer_tree(&path)?;
        let art = tree
            .iter()
            .find(|node| node.name == "(+) B")
            .and_then(|set| set.children.iter().find(|node| node.name == "art"))
            .and_then(|node| node.id)
            .ok_or("art")?;
        let pngs = |session: &Session| -> Vec<PathBuf> {
            let mut found: Vec<PathBuf> = std::fs::read_dir(session.menu_folder())
                .map(|entries| {
                    entries
                        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
                        .collect()
                })
                .unwrap_or_default();
            found.retain(|file| file.extension().is_some_and(|end| end == "png"));
            found.sort();
            found
        };
        let paste = |layers: &[u64]| {
            let layers: Vec<Value> = layers
                .iter()
                .map(|layer| json!({ "menu": menu.0, "layer": layer }))
                .collect();
            json!({ "menu": menu.0, "psdLayers": layers, "dx": 20, "dy": 20 })
        };

        let before = session.project.clone();
        assert!(
            session
                .execute("menu.pasteObjects", &paste(&[u64::from(art), 9_999]))
                .is_err()
        );
        assert_eq!(session.project, before, "nothing pasted");
        assert_eq!(
            pngs(&session),
            Vec::<PathBuf>::new(),
            "no picture left of the art"
        );

        session.execute("menu.pasteObjects", &paste(&[u64::from(art)]))?;
        let (file, bytes) = pasted_picture(&session, menu)?;
        let after = session.project.clone();
        session.undo()?;
        assert_eq!(session.project, before);
        assert!(file.is_file(), "kept for Redo");
        session.redo()?;
        assert_eq!(session.project, after);
        assert_eq!(
            pasted_picture(&session, menu)?,
            (file.clone(), bytes.clone())
        );

        // Saved, the picture lies beside the project file, and Undo and Redo keep to it.
        let project = dir.join("Saved.dcproj");
        session.save(Some(&project))?;
        let (beside, kept) = pasted_picture(&session, menu)?;
        assert_eq!(kept, bytes);
        assert_eq!(beside.parent(), Some(session.menu_folder().as_path()));
        assert_ne!(beside, file);
        session.undo()?;
        session.save(None)?;
        assert!(beside.is_file(), "kept for Redo");
        session.redo()?;
        assert_eq!(
            pasted_picture(&session, menu)?,
            (beside.clone(), bytes.clone())
        );
        session.save(None)?;
        let saved = std::fs::read_to_string(&project)?;
        let named = serde_json::to_string(&beside.to_string_lossy())?;
        assert!(
            saved.contains(named.trim_matches('"')),
            "the saved project uses it"
        );

        // Pasted anew after Undo: another file, the first one as it was.
        session.undo()?;
        session.execute("menu.pasteObjects", &paste(&[u64::from(art)]))?;
        let (again, same) = pasted_picture(&session, menu)?;
        assert_ne!(again, beside);
        assert_eq!(same, bytes);
        assert_eq!(std::fs::read(&beside)?, bytes);
        Ok(())
    }

    /// M6.1505, Encore CS6 2026-12-25 (docs/encore-behavior.md 9.128): copies from a 4:3 menu pasted on a 16:9 one are as
    /// wide on the screen: their places across from their left edge and their widths 3/4 (Encore: a text at x 47 stays,
    /// an image at 300, 200 wide, goes to 237, 151 wide), the text's characters 3/4 as wide, the places down as they
    /// were. On a menu of the same shape they are as they were.
    #[test]
    fn copies_pasted_on_a_wide_menu_are_as_wide_on_the_screen() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let mut made = Vec::new();
        for name in ["Four", "Wide", "Other"] {
            let created = session.execute("menu.create", &json!({ "name": name }))?;
            made.push(MenuId(
                created.get("menu").and_then(Value::as_u64).ok_or("menu")?,
            ));
        }
        let [four, wide, other] = made[..] else {
            return Err("three menus".into());
        };
        session.execute(
            "menu.setAspect",
            &json!({ "menu": wide.0, "aspect": "16:9" }),
        )?;
        session.execute(
            "menu.addText",
            &json!({ "menu": four.0, "text": "TX", "x": 47, "y": 49 }),
        )?;
        session.execute(
            "menu.addShape",
            &json!({ "menu": four.0, "shape": "rectangle", "x": 300, "y": 59, "w": 200, "h": 60 }),
        )?;
        let shown = session.project.menu(four).ok_or("menu")?.clone();
        let text = &shown.texts[0];
        let was = disccraft_menu::text_bounds(&shown, text);
        assert_eq!(was.x, 47);
        let copy = |onto: MenuId| {
            json!({
                "menu": onto.0,
                "texts": [text],
                "graphics": [shown.graphics[0]],
                "from": four.0,
            })
        };
        session.execute("menu.pasteObjects", &copy(wide))?;
        let pasted = session.project.menu(wide).ok_or("menu")?.clone();
        assert_eq!(
            pasted.graphics[0].rect,
            Rect {
                x: 47 + 190,
                y: 59,
                w: 150,
                h: 60
            }
        );
        let now = disccraft_menu::text_bounds(&pasted, &pasted.texts[0]);
        assert_eq!((now.x, now.y), (47, was.y));
        let drawn =
            |scale: Option<u16>, wide: bool| disccraft_project::drawn_frame_scale(scale, wide);
        let (before, after) = (
            drawn(text.frame_scale, false),
            drawn(pasted.texts[0].frame_scale, true),
        );
        assert!((after / before - 0.75).abs() < 1e-3, "{before} -> {after}");
        assert!(
            now.w * 4 >= was.w * 3 - 4 && now.w * 4 <= was.w * 3 + 4,
            "{was:?} -> {now:?}"
        );

        // Another 4:3 menu: where they were.
        session.execute("menu.pasteObjects", &copy(other))?;
        let same = session.project.menu(other).ok_or("menu")?.clone();
        assert_eq!(same.graphics[0].rect, shown.graphics[0].rect);
        let place = |text: &MenuText| (text.x, text.y, text.frame_scale);
        assert_eq!(place(&same.texts[0]), place(&shown.texts[0]));
        let mut no_menu = copy(other);
        no_menu["from"] = json!(9_999);
        assert!(session.execute("menu.pasteObjects", &no_menu).is_err());
        Ok(())
    }

    /// M6.1512: the shape of the menu they were copied on (`fromWidescreen`) is what they are widened from, with no
    /// `from` (a menu gone since: M6.1514 left it out, and they were pasted as they were, not as wide on the screen) and
    /// over `from`'s shape now (made 16:9 since).
    #[test]
    fn the_shape_they_were_copied_on_widens_them() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let mut made = Vec::new();
        for name in ["Four", "Wide"] {
            let created = session.execute("menu.create", &json!({ "name": name }))?;
            made.push(MenuId(
                created.get("menu").and_then(Value::as_u64).ok_or("menu")?,
            ));
        }
        let [four, wide] = made[..] else {
            return Err("two menus".into());
        };
        session.execute(
            "menu.setAspect",
            &json!({ "menu": wide.0, "aspect": "16:9" }),
        )?;
        session.execute(
            "menu.addShape",
            &json!({ "menu": four.0, "shape": "rectangle", "x": 300, "y": 59, "w": 200, "h": 60 }),
        )?;
        let graphic = session.project.menu(four).ok_or("menu")?.graphics[0].clone();
        let rects = |session: &mut Session, params: Value| -> Result<Vec<Rect>, Box<dyn Error>> {
            let before = session.project.menu(wide).ok_or("menu")?.graphics.len();
            session.execute("menu.pasteObjects", &params)?;
            let menu = session.project.menu(wide).ok_or("menu")?;
            Ok(menu
                .graphics
                .iter()
                .skip(before)
                .map(|graphic| graphic.rect)
                .collect())
        };
        let squeezed = Rect {
            x: 300,
            y: 59,
            w: 150,
            h: 60,
        };
        // Copied on a 4:3 menu gone since: 3/4 as wide all the same.
        let gone = json!({ "menu": wide.0, "graphics": [graphic], "fromWidescreen": false });
        assert_eq!(rects(&mut session, gone)?, [squeezed]);
        // Copied on Four when it was 4:3, made 16:9 since: from 4:3.
        session.execute(
            "menu.setAspect",
            &json!({ "menu": four.0, "aspect": "16:9" }),
        )?;
        let then = json!({ "menu": wide.0, "graphics": [graphic], "from": four.0, "fromWidescreen": false });
        assert_eq!(rects(&mut session, then)?, [squeezed]);
        // Its shape now when it is not told.
        let now = json!({ "menu": wide.0, "graphics": [graphic], "from": four.0 });
        assert_eq!(rects(&mut session, now)?, [graphic.rect]);
        // Copied on a 16:9 menu: as it was.
        let same = json!({ "menu": wide.0, "graphics": [graphic], "fromWidescreen": true });
        assert_eq!(rects(&mut session, same)?, [graphic.rect]);
        let wrong = json!({ "menu": wide.0, "graphics": [graphic], "fromWidescreen": "4:3" });
        assert!(session.execute("menu.pasteObjects", &wrong).is_err());
        Ok(())
    }

    /// M6.1512, Encore CS6 2026-12-25 (docs/encore-behavior.md 9.131): copies from a 16:9 menu pasted on a 4:3 one are as
    /// wide on the screen too (their widths 4/3), and copies go across from the left edge of the top one, which stays
    /// where it was, whichever is the leftmost (Encore: TX on top at 250 stays, art at 100, 220 wide, goes to 47, 295
    /// wide, deco at 40 to -33): the last text, else the last graphic, else the top layer in its PSD, whatever the order
    /// they are listed in; or the left edge asked for (a button's, over them).
    #[test]
    fn copies_widen_about_the_top_one() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("paste-widened")?;
        let mut session = Session::new();
        let mut made = Vec::new();
        for name in ["Wide", "Four"] {
            let created = session.execute("menu.create", &json!({ "name": name }))?;
            made.push(MenuId(
                created.get("menu").and_then(Value::as_u64).ok_or("menu")?,
            ));
        }
        let [wide, four] = made[..] else {
            return Err("two menus".into());
        };
        session.execute(
            "menu.setAspect",
            &json!({ "menu": wide.0, "aspect": "16:9" }),
        )?;
        for (x, y, w) in [(40, 330, 160), (100, 40, 220)] {
            session.execute(
                "menu.addShape",
                &json!({ "menu": wide.0, "shape": "rectangle", "x": x, "y": y, "w": w, "h": 60 }),
            )?;
        }
        session.execute(
            "menu.addText",
            &json!({ "menu": wide.0, "text": "TX", "x": 250, "y": 49 }),
        )?;
        let shown = session.project.menu(wide).ok_or("menu")?.clone();
        let text = &shown.texts[0];
        let was = disccraft_menu::text_bounds(&shown, text);
        assert_eq!(was.x, 250);
        let paste = |texts: &[&MenuText], left: Option<u16>| {
            json!({
                "menu": four.0,
                "texts": texts,
                "graphics": shown.graphics,
                "from": wide.0,
                "left": left,
            })
        };
        let rects = |session: &Session, from: usize| -> Result<Vec<(u16, u16)>, Box<dyn Error>> {
            let menu = session.project.menu(four).ok_or("menu")?;
            Ok(menu.graphics[from..]
                .iter()
                .map(|graphic| (graphic.rect.x, graphic.rect.w))
                .collect())
        };

        // The text on top: it stays, the graphics go across from it 4/3 as far and 4/3 as wide.
        let pasted = session.execute("menu.pasteObjects", &paste(&[text], None))?;
        assert_eq!(rects(&session, 0)?, [(0, 213), (50, 293)]);
        assert_eq!(pasted["left"], json!(250));
        let menu = session.project.menu(four).ok_or("menu")?.clone();
        let now = disccraft_menu::text_bounds(&menu, &menu.texts[0]);
        assert_eq!((now.x, now.y), (250, was.y));
        assert!(
            now.w * 3 >= was.w * 4 - 4 && now.w * 3 <= was.w * 4 + 4,
            "{was:?} -> {now:?}"
        );
        let drawn =
            |scale: Option<u16>, wide: bool| disccraft_project::drawn_frame_scale(scale, wide);
        let (before, after) = (
            drawn(text.frame_scale, true),
            drawn(menu.texts[0].frame_scale, false),
        );
        assert!(
            (after / before - 4.0 / 3.0).abs() < 1e-3,
            "{before} -> {after}"
        );

        // No text: the last graphic stays.
        let pasted = session.execute("menu.pasteObjects", &paste(&[], None))?;
        assert_eq!(rects(&session, 2)?, [(20, 213), (100, 293)]);
        assert_eq!(pasted["left"], json!(100));
        // The left edge asked for.
        let pasted = session.execute("menu.pasteObjects", &paste(&[], Some(300)))?;
        assert_eq!(rects(&session, 4)?, [(0, 213), (100 - 67, 293)]);
        assert_eq!(pasted["left"], json!(300));
        assert!(
            session
                .execute("menu.pasteObjects", &paste(&[], Some(720)))
                .is_err()
        );

        // Layers of a 4:3 PSD menu on the 16:9 one: its top layer (the art at 300) stays, listed last or first.
        let path = dir.join("menu.psd");
        menu_psd(&path)?;
        let imported =
            session.execute("menu.import", &json!({ "path": path.to_string_lossy() }))?;
        let psd = MenuId(imported.get("menu").and_then(Value::as_u64).ok_or("menu")?);
        let tree = disccraft_photo::psd_layer_tree(&path)?;
        let id = |name: &str| {
            fn find(nodes: &[disccraft_photo::PsdTreeNode], name: &str) -> Option<u32> {
                nodes.iter().find_map(|node| {
                    if node.name == name {
                        node.id
                    } else {
                        find(&node.children, name)
                    }
                })
            }
            find(&tree, name).ok_or(name.to_owned())
        };
        let (background, art) = (id("Background")?, id("art")?);
        for layers in [[background, art], [art, background]] {
            let count = session.project.menu(wide).ok_or("menu")?.graphics.len();
            let listed: Vec<Value> = layers
                .iter()
                .map(|layer| json!({ "menu": psd.0, "layer": layer }))
                .collect();
            let pasted = session.execute(
                "menu.pasteObjects",
                &json!({ "menu": wide.0, "psdLayers": listed, "from": psd.0 }),
            )?;
            let menu = session.project.menu(wide).ok_or("menu")?;
            let at = |layer: u32| {
                let index = count + layers.iter().position(|one| *one == layer).unwrap_or(0);
                menu.graphics
                    .get(index)
                    .map(|graphic| (graphic.rect.x, graphic.rect.w))
            };
            assert_eq!(at(art), Some((300, 75)), "{layers:?}");
            assert_eq!(at(background), Some((75, 540)), "{layers:?}");
            assert_eq!(pasted["left"], json!(300), "{layers:?}");
        }
        Ok(())
    }
}
