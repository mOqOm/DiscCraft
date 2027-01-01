//! Encore's Direct Selection tool on the layers of a menu's PSD (M6.1331, docs/encore-behavior.md 9.85): one layer at a
//! time moved (Move) or scaled (Scale) on the menu, the buttons over the sets it is in following their sets.

use crate::params::{req_u64, req_value};
use crate::{CommandResult, Session};
use disccraft_project::{
    AssetId, AssetKind, Button, CanvasPlace, MenuId, NO_PSD_PAGE, PsdLayerPlace, Rect,
    ThumbnailArea, frame_size,
};
use serde_json::Value;

use super::object;

/// Moves or scales layers of the menu's PSD to the boxes given (the command `menu.movePsdLayers` / `menu.scalePsdLayers`):
/// each page of the menu draws them there, and each button over a set they are in is fitted to the set again.
pub(super) fn run_place_psd_layers(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let wanted = wanted_places(req_value(params, "layers")?)?;
    let (menu, path) = menu_and_psd(session, menu_id)?;
    // M6.1505: a deleted layer is not there. M6.1523: a layer made a button is in its set.
    let (eyes, sets) = (
        disccraft_menu::layer_eyes(menu),
        disccraft_menu::layer_sets(menu),
    );
    let boxes = disccraft_photo::psd_layer_boxes_with_sets(&path, (&eyes, &[]), &sets)
        .map_err(|error| error.to_string())?;
    let mut placed = menu.clone();
    for place in &wanted {
        let found = boxes
            .iter()
            .find(|found| found.id == place.layer)
            .ok_or_else(|| no_such_layer(menu_id, place.layer))?;
        // M6.1702: a locked layer stays where it is, as Encore's Direct Selection does not pick it (the locked bottom
        // layer keeps the rule it had: its lock is not the Layers panel's).
        if !disccraft_menu::psd_bottom_locked(menu, found)
            && disccraft_menu::psd_locks_lock(menu, &found.locks)
        {
            return Err(locked_layer(menu_id, place.layer, "moved or scaled"));
        }
        placed.set_psd_layer_place(*place, Some(found.own));
    }
    let (old_places, new_places) = (
        disccraft_menu::layer_places(menu),
        disccraft_menu::layer_places(&placed),
    );
    let layers = Value::from(wanted.iter().map(|place| place.layer).collect::<Vec<_>>());
    if old_places == new_places {
        return Ok(object(&[
            ("layers", layers),
            ("buttons", Value::from(Vec::<u64>::new())),
        ]));
    }
    let read = |places: &[disccraft_photo::LayerPlace]| {
        disccraft_photo::load_psd_menu_with_sets(&path, &eyes, places, &sets)
            .map_err(|error| error.to_string())
    };
    let (before, after) = (read(&old_places)?, read(&new_places)?);
    let buttons = follow_sets(session, menu_id, (&before, &after), &|menu| {
        menu.psd_layer_places.clone_from(&placed.psd_layer_places);
    })?;
    Ok(object(&[
        ("layers", layers),
        ("buttons", Value::from(buttons)),
    ]))
}

/// M6.1505: deletes layers of the menu's PSD from the menu (the command `menu.deletePsdLayers`, Encore's Clear on layers
/// chosen with the Direct Selection tool, docs/encore-behavior.md 9.128): each page of the menu draws, builds and writes
/// its PSD without them, and each button over a set they were in is fitted to the layers left in it (its number and
/// links kept). Refused for the PSD's bottom layer when it is locked (M6.1512, docs/encore-behavior.md 9.131: its
/// Background, or a motion menu's video takes its place: [`disccraft_menu::psd_layer_locked`]; Encore deletes one with
/// a transparency channel, and draws black where nothing is left), and for layers that are all a button set draws: Encore leaves the set's button then, drawing nothing and picked nowhere, which is not copied
/// (encore-behavior.md 10: the button is deleted instead, as Clear deletes a button).
pub(super) fn run_delete_psd_layers(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let wanted = wanted_layers(req_value(params, "layers")?)?;
    let (menu, path) = menu_and_psd(session, menu_id)?;
    let (eyes, places, sets) = (
        disccraft_menu::layer_eyes(menu),
        disccraft_menu::layer_places(menu),
        disccraft_menu::layer_sets(menu),
    );
    let boxes = disccraft_photo::psd_layer_boxes_with_sets(&path, (&eyes, &places), &sets)
        .map_err(|error| error.to_string())?;
    let mut deleted = menu.clone();
    for layer in &wanted {
        let found = boxes
            .iter()
            .find(|found| found.id == *layer)
            .ok_or_else(|| no_such_layer(menu_id, *layer))?;
        if disccraft_menu::psd_bottom_locked(menu, found) {
            return Err(format!(
                "layer {layer} is the locked bottom layer of the PSD of menu {} (its Background, or the place of the \
                 menu's video or picture): it is not deleted",
                menu_id.0
            ));
        }
        // M6.1702: after the locked bottom layer's refusal, which its lock is not the Layers panel's to change.
        if disccraft_menu::psd_locks_lock(menu, &found.locks) {
            return Err(locked_layer(menu_id, *layer, "deleted"));
        }
        deleted.delete_psd_layer(*layer);
    }
    let read = |eyes: &[disccraft_photo::LayerEye]| {
        disccraft_photo::load_psd_menu_with_sets(&path, eyes, &places, &sets)
            .map_err(|error| error.to_string())
    };
    let (before, after) = (read(&eyes)?, read(&disccraft_menu::layer_eyes(&deleted))?);
    for (page, sets) in pages_of(&before).enumerate() {
        let left = page_buttons(&after, page).unwrap_or_default();
        if let Some(emptied) = sets
            .iter()
            .find(|set| !left.iter().any(|kept| same_set(kept, set)))
        {
            return Err(format!(
                "the button set {} of menu {} would draw nothing without these layers: delete its button instead",
                emptied.name, menu_id.0
            ));
        }
    }
    let buttons = follow_sets(session, menu_id, (&before, &after), &|menu| {
        menu.deleted_psd_layers
            .clone_from(&deleted.deleted_psd_layers);
    })?;
    Ok(object(&[
        ("layers", Value::from(wanted)),
        ("buttons", Value::from(buttons)),
    ]))
}

/// M6.1523: makes layers of the menu's PSD buttons (the command `menu.convertPsdLayersToButtons`, Encore's Object ▸ Convert
/// to Button on layers chosen with the Direct Selection tool, docs/encore-behavior.md 9.133): each layer is wrapped where
/// it is into a `(+)` set of its name, with a hidden `(=1)` layer of its shape over it in the colour set's first highlight
/// group's selected colour, both given new ids after the largest the PSD and the menu have; a button over each set comes
/// after the menu's buttons, the lowest layer first (in whatever order they are given), named as the layer and linked
/// nowhere. Every page of the menu has the sets ([`disccraft_project::Menu::psd_layer_sets`]); the buttons are the first
/// page's (the top level's), as Encore numbers them. Refused for a layer that is not free
/// ([`disccraft_photo::PsdLayerBox::free`]: in a button set or a `(#)` group), the locked bottom layer (M6.1512), and on
/// a later page. M6.1535 (9.134): a hidden layer, a `(=n)` or `(%)` one, one clipped and a base of clipped ones are made
/// buttons as Encore makes them ([`disccraft_photo::LayerSet`]). M6.1584 (9.139): a base and a layer clipped to it chosen
/// together are two buttons, the clipped one in a set of its own, no longer clipped (they were refused).
pub(super) fn run_convert_psd_layers(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let wanted = wanted_layers(req_value(params, "layers")?)?;
    let (menu, path) = menu_and_psd(session, menu_id)?;
    if menu.psd_page.is_some_and(|page| page != 0) {
        return Err(format!(
            "menu {} shows a later page of its PSD: its layers are made buttons of the first page",
            menu_id.0
        ));
    }
    let (eyes, places, mut sets) = (
        disccraft_menu::layer_eyes(menu),
        disccraft_menu::layer_places(menu),
        disccraft_menu::layer_sets(menu),
    );
    let boxes = disccraft_photo::psd_layer_boxes_with_sets(&path, (&eyes, &places), &sets)
        .map_err(|error| error.to_string())?;
    let mut chosen = Vec::new();
    for layer in &wanted {
        let (at, found) = boxes
            .iter()
            .enumerate()
            .find(|(_, found)| found.id == *layer)
            .ok_or_else(|| no_such_layer(menu_id, *layer))?;
        if !found.free || found.set.is_some() {
            return Err(format!(
                "layer {layer} of the PSD of menu {} is in a button set or a page's group, or is one: it is not made \
                 a button",
                menu_id.0
            ));
        }
        if disccraft_menu::psd_bottom_locked(menu, found) {
            return Err(format!(
                "layer {layer} is the locked bottom layer of the PSD of menu {}: it is not made a button",
                menu_id.0
            ));
        }
        // M6.1702: after the locked bottom layer's refusal, which its lock is not the Layers panel's to change.
        if disccraft_menu::psd_locks_lock(menu, &found.locks) {
            return Err(locked_layer(menu_id, *layer, "made a button"));
        }
        chosen.push((at, *layer));
    }
    // The boxes are the top one first: the lowest first.
    chosen.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    let most = disccraft_project::MOST_MENU_BUTTONS;
    if menu.buttons.len().saturating_add(chosen.len()) > most {
        return Err(format!("a menu holds at most {most} buttons"));
    }
    let most = disccraft_project::MAX_PSD_LAYER_SETS;
    if sets.len().saturating_add(chosen.len()) > most {
        return Err(format!(
            "a menu makes at most {most} layers of its PSD buttons"
        ));
    }
    let tree = disccraft_photo::psd_layer_tree(&path).map_err(|error| error.to_string())?;
    let pages = session.project.menu_pages(menu_id);
    let given = pages
        .iter()
        .filter_map(|page| session.project.menu(*page))
        .flat_map(|page| &page.psd_layer_sets)
        .flat_map(|set| [set.layer, set.set, set.highlight]);
    let largest = largest_id(&tree).max(given.max().unwrap_or(0));
    let color = menu.highlight_group(1).selected;
    let mut next = largest;
    let mut made = Vec::with_capacity(chosen.len());
    for (_, layer) in &chosen {
        let ids = next
            .checked_add(1)
            .zip(next.checked_add(2))
            .ok_or("the PSD's layer ids run out")?;
        next = ids.1;
        let set = disccraft_photo::LayerSet {
            layer: *layer,
            set: ids.0,
            highlight: ids.1,
            color,
            // M6.1548: a replacement layer is wrapped as one (docs/encore-behavior.md 9.134).
            replacement: menu.psd_replacement_layers.contains(layer),
        };
        sets.push(set);
        made.push(set);
    }
    let read = disccraft_photo::load_psd_menu_with_sets(&path, &eyes, &places, &sets)
        .map_err(|error| error.to_string())?;
    let frame = frame_size(&session.project.settings);
    let canvas = CanvasPlace::of(menu, (read.width, read.height), frame);
    let label_frame_scale = Some(disccraft_project::new_frame_scale(
        &session.project.settings,
        menu.widescreen,
    ));
    let mut buttons = Vec::with_capacity(made.len());
    for set in &made {
        let found = read
            .buttons
            .iter()
            .find(|button| button.layer_id == Some(set.set))
            .ok_or_else(|| unmade(set, menu_id))?;
        let found = super::menu::psd_menu_button(&canvas, found);
        buttons.push(super::menu::psd_button(&found, 1, label_frame_scale));
    }
    let kept: Vec<disccraft_project::PsdLayerSet> = sets
        .iter()
        .map(|set| disccraft_project::PsdLayerSet {
            layer: set.layer,
            set: set.set,
            highlight: set.highlight,
            color: set.color,
        })
        .collect();
    for page in &pages {
        if let Some(page) = session.project.menu_mut(*page) {
            page.psd_layer_sets.clone_from(&kept);
        }
    }
    let menu = session
        .project
        .menu_mut(menu_id)
        .ok_or_else(|| format!("menu {} does not exist", menu_id.0))?;
    let first = menu.buttons.len();
    menu.buttons.extend(buttons);
    let indexes: Vec<u64> = (first..menu.buttons.len())
        .filter_map(|index| u64::try_from(index).ok())
        .collect();
    Ok(object(&[("buttons", Value::from(indexes))]))
}

/// Encore's Convert to Replacement Layer on layers of a menu's PSD chosen with the Direct Selection tool (M6.1524,
/// docs/encore-behavior.md 9.132, 9.133): each gets `(!)` in front of its name ([`Menu::psd_replacement_layers`]), in a
/// button set or not, on every page of the menu; the menu is drawn as before. A layer the PSD does not have (or a group),
/// the locked bottom layer, and one whose name says it is something else (`(+)`, `(#)`, and in a button set `(=n)` and
/// `(%)`) or a replacement layer already are refused. M6.1535 (9.134): out of a set, a `(=n)` or `(%)` layer is taken as
/// Encore takes it, the `(!)` in the place of its mark ([`disccraft_photo::replacement_layer_name`]).
///
/// [`Menu::psd_replacement_layers`]: disccraft_project::Menu::psd_replacement_layers
pub(super) fn run_convert_psd_layers_to_replacements(
    session: &mut Session,
    params: &Value,
) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let wanted = wanted_layers(req_value(params, "layers")?)?;
    let (menu, path) = menu_and_psd(session, menu_id)?;
    let (eyes, places, sets) = (
        disccraft_menu::layer_eyes(menu),
        disccraft_menu::layer_places(menu),
        disccraft_menu::layer_sets(menu),
    );
    let boxes = disccraft_photo::psd_layer_boxes_with_sets(&path, (&eyes, &places), &sets)
        .map_err(|error| error.to_string())?;
    let tree = disccraft_photo::psd_layer_tree_with_sets(&path, &sets)
        .map_err(|error| error.to_string())?;
    for layer in &wanted {
        let found = boxes
            .iter()
            .find(|found| found.id == *layer)
            .ok_or_else(|| no_such_layer(menu_id, *layer))?;
        let name = tree_node(&tree, *layer).map_or("", |node| node.name.as_str());
        if disccraft_photo::is_replacement_name(name) || menu.psd_replacement_layers.contains(layer)
        {
            return Err(format!(
                "layer {layer} of the PSD of menu {} is a replacement layer already",
                menu_id.0
            ));
        }
        if !disccraft_photo::takes_replacement_name(name, found.set.is_some()) {
            return Err(format!(
                "layer {layer} of the PSD of menu {} is a button set's highlight or video frame, a button set or a \
                 page layer: it is not made a replacement layer",
                menu_id.0
            ));
        }
        if disccraft_menu::psd_bottom_locked(menu, found) {
            return Err(format!(
                "layer {layer} is the locked bottom layer of the PSD of menu {}: it is not made a replacement layer",
                menu_id.0
            ));
        }
        // M6.1702: after the locked bottom layer's refusal, which its lock is not the Layers panel's to change.
        if disccraft_menu::psd_locks_lock(menu, &found.locks) {
            return Err(locked_layer(menu_id, *layer, "made a replacement layer"));
        }
    }
    let most = disccraft_project::MAX_PSD_REPLACEMENT_LAYERS;
    if menu
        .psd_replacement_layers
        .len()
        .saturating_add(wanted.len())
        > most
    {
        return Err(format!(
            "a menu makes at most {most} layers of its PSD replacement layers"
        ));
    }
    let mut kept = menu.psd_replacement_layers.clone();
    kept.extend(&wanted);
    for page in session.project.menu_pages(menu_id) {
        if let Some(page) = session.project.menu_mut(page) {
            page.psd_replacement_layers.clone_from(&kept);
        }
    }
    Ok(object(&[("layers", Value::from(wanted))]))
}

/// Encore's drop of a still on a replacement layer of a menu's PSD (M6.1525, docs/encore-behavior.md 9.133): the still
/// becomes the layer's picture, at its own shape (as its file has it, not as Interpret Footage says: M6.1535), as wide
/// or as high as the layer's box (M6.1535) and in its middle ([`replacement_place`]); the layer keeps its name and id.
/// The PSD is written again so into the project's menu folder and every page of the menu shows that one, with the
/// eyes, places, sets and replacement layers it gave the old one (the layer's own place goes: its picture is where it
/// is now). A layer that is no replacement layer (`(!)` in its name, or made one: M6.1524), and an asset that is no
/// still picture, are refused. Undone, the menu shows the old PSD again (the file written stays, as a pasted layer's
/// picture does).
pub(super) fn run_replace_psd_layer(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let layer = u32::try_from(req_u64(params, "layer")?)
        .map_err(|_| "parameter \"layer\" must be a layer id".to_string())?;
    let asset_id = AssetId(req_u64(params, "asset")?);
    let (menu, path) = menu_and_psd(session, menu_id)?;
    let (eyes, places, sets) = (
        disccraft_menu::layer_eyes(menu),
        disccraft_menu::layer_places(menu),
        disccraft_menu::layer_sets(menu),
    );
    let boxes = disccraft_photo::psd_layer_boxes_with_sets(&path, (&eyes, &places), &sets)
        .map_err(|error| error.to_string())?;
    let tree = disccraft_photo::psd_layer_tree_with_sets(&path, &sets)
        .map_err(|error| error.to_string())?;
    let found = boxes
        .iter()
        .find(|found| found.id == layer)
        .ok_or_else(|| no_such_layer(menu_id, layer))?;
    let name = tree_node(&tree, layer).map_or("", |node| node.name.as_str());
    // M6.1537: one the menu made a replacement layer only where its name may be one (a project file may list a set's
    // highlight or video frame, which the command refuses to make one; out of a set, a `(=n)` or `(%)` layer is made one
    // as Encore makes it: M6.1535).
    let made = menu.psd_replacement_layers.contains(&layer)
        && disccraft_photo::takes_replacement_name(name, found.set.is_some());
    if !disccraft_photo::is_replacement_name(name) && !made {
        return Err(format!(
            "layer {layer} of the PSD of menu {} is no replacement layer",
            menu_id.0
        ));
    }
    let asset = session
        .project
        .assets
        .get(&asset_id)
        .ok_or_else(|| format!("asset {} does not exist", asset_id.0))?;
    if asset.kind != AssetKind::Image {
        return Err(format!("asset {} is no still picture", asset_id.0));
    }
    let file = asset.media_file().into_owned();
    // Its pixels' shape as its file says, else square. Not as Interpret Footage says: Encore's drop does not take that
    // (M6.1535, docs/encore-behavior.md 9.134: a 200 x 200 still made HD Anamorphic's 1.333 was put as a square one).
    let pixel = disccraft_transcode::still_pixel_aspect(&file)
        .ok()
        .unwrap_or((1, 1));
    let frame = frame_size(&session.project.settings);
    let svg = disccraft_photo::is_svg(&file);
    let size = if svg {
        // A drawing has no pixels of its own: as large as the frame, as on a menu.
        let drawn = disccraft_photo::render_svg_fit(&file, u32::from(frame.0), u32::from(frame.1))
            .map_err(|error| error.to_string())?;
        (drawn.width, drawn.height)
    } else {
        disccraft_photo::picture_size(&file).map_err(|error| error.to_string())?
    };
    let canvas = disccraft_photo::picture_size(&path).map_err(|error| error.to_string())?;
    let [across, _, _, down, _, _] = CanvasPlace::of(menu, canvas, frame).button_to_canvas();
    let (shape_w, shape_h) = disccraft_project::encore_frame_pixel(frame, menu.widescreen);
    // A pixel of the PSD: the frame's (as Encore takes it) as many frame pixels across and down as it spans.
    let canvas_pixel = f64::from(shape_w) / f64::from(shape_h.max(1)) * down / across;
    let place = replacement_place(found.shown_box, size, pixel, canvas_pixel).ok_or_else(|| {
        format!(
            "layer {layer} of the PSD of menu {} has no room for the picture",
            menu_id.0
        )
    })?;
    let picture = if svg {
        let fitted = |side: i64| u32::try_from(side).unwrap_or(1);
        disccraft_photo::render_svg_fit(&file, fitted(place[2]), fitted(place[3]))
    } else {
        disccraft_photo::load_image(&file)
    }
    .map_err(|error| error.to_string())?;
    let written = written_layer_document(session, &path, layer, &picture, place)?;
    // M6.1537: the sets as they are with the still, the layer's move gone into the file.
    let moved_in: Vec<disccraft_photo::LayerPlace> = places
        .iter()
        .filter(|placed| placed.id != layer)
        .copied()
        .collect();
    let read = |file: &std::path::Path, places: &[disccraft_photo::LayerPlace]| {
        disccraft_photo::load_psd_menu_with_sets(file, &eyes, places, &sets)
            .map_err(|error| error.to_string())
    };
    let (before, after) = (read(&path, &places)?, read(&written, &moved_in)?);
    let document = session
        .project
        .add_asset(&written)
        .map_err(|error| error.to_string())?;
    if let Some(added) = session.project.assets.get_mut(&document) {
        // Part of its menu, not listed among the assets (Encore, M6.399).
        added.menu_file = true;
    }
    // M6.1537: and a button over a set the layer is in fitted to the set as it is now, as when a layer of the set is
    // moved or deleted: the set's picture, smaller with the still in its middle, was stretched over the box it had.
    follow_sets(session, menu_id, (&before, &after), &|page| {
        page.background = page.background.with_document(document);
        page.psd_layer_places.retain(|placed| placed.layer != layer);
    })?;
    Ok(object(&[
        ("asset", Value::from(document.0)),
        ("place", Value::from(place.to_vec())),
    ]))
}

/// M6.1525 (docs/encore-behavior.md 9.133): where Encore puts a still of `size` pixels, each `pixel` (width to height),
/// dropped on a replacement layer whose box is `layer` (left, top, width, height) in a PSD whose pixels are
/// `canvas_pixel` (width to height, as Encore takes them): Encore keeps a still's width and gives it the height its
/// shape has in the PSD's pixels (a 640 x 480 picture of square pixels 436 high in a PSD of 0.9091's: 9.122), then
/// makes it as wide as the box or as high, whichever changes it less from its own size (its pixels as many of the
/// PSD's down, as wide as their shape: M6.1535, 9.134), in the box's middle, its edges rounded down (a 100 x 100 one
/// 65 wide from 347 in a box 160 x 60 from 300). So a still may stand out of its box (a 100 x 100 one in a box 160 x
/// 30 is 160 wide and 145 high; Encore's is 147: the side out of the box is within 2 pixels of Encore's, which rounds
/// it otherwise). `None` for an empty box or picture.
fn replacement_place(
    layer: [i64; 4],
    (width, height): (u32, u32),
    (pixel_w, pixel_h): (u32, u32),
    canvas_pixel: f64,
) -> Option<[i64; 4]> {
    // Whole pixels well within f64's exact integers.
    let [x, y, box_w, box_h] = layer.map(|value| value as f64);
    let wide = f64::from(width);
    let high = f64::from(height) * canvas_pixel * f64::from(pixel_h) / f64::from(pixel_w);
    if !(wide > 0.0 && high.is_finite() && high > 0.0 && box_w > 0.0 && box_h > 0.0) {
        return None;
    }
    let (across, down) = (box_w / wide, box_h / high);
    // The still's own size is `own` times its size above (`height` > 0, as `high` is).
    let own = high / f64::from(height);
    let scale = if (across * own - 1.0).abs() < (down * own - 1.0).abs() {
        across
    } else {
        down
    };
    let (shown_w, shown_h) = (wide * scale, high * scale);
    let (left, top) = (x + (box_w - shown_w) / 2.0, y + (box_h - shown_h) / 2.0);
    // Rounded down, but for what f64 leaves just under a whole pixel. `as` saturates.
    let down = |value: f64| (value + 1e-6).floor() as i64;
    let (x0, y0) = (down(left), down(top));
    let x1 = down(left + shown_w).max(x0.saturating_add(1));
    let y1 = down(top + shown_h).max(y0.saturating_add(1));
    Some([x0, y0, x1 - x0, y1 - y0])
}

/// The menu's PSD at `path` written again into the project's menu folder with the pixels of its layer `layer` those of
/// `picture` over `place` ([`disccraft_photo::write_psd_with_layer_picture`]), named after it.
fn written_layer_document(
    session: &Session,
    path: &std::path::Path,
    layer: u32,
    picture: &disccraft_photo::Image8,
    place: [i64; 4],
) -> Result<std::path::PathBuf, String> {
    let folder = session.menu_folder();
    std::fs::create_dir_all(&folder).map_err(|error| format!("{}: {error}", folder.display()))?;
    let mut name = path
        .file_stem()
        .map_or_else(String::new, |stem| stem.to_string_lossy().into_owned());
    // M6.1537: a PSD written so before is named again as the one it was written from ("Menu-2", not "Menu-2-2" and on).
    if path.parent() == Some(folder.as_path()) {
        name = unnumbered(&name).to_owned();
    }
    let stem = super::bluray::file_stem(if name.trim().is_empty() {
        "menu"
    } else {
        &name
    });
    let file = super::menu_paste::free_file(session, &folder, &stem, "psd")
        .ok_or_else(|| format!("{}: no free name for {stem}.psd", folder.display()))?;
    disccraft_photo::write_psd_with_layer_picture(path, &file, layer, picture, place)
        .map_err(|error| format!("{}: {error}", file.display()))?;
    session.made_file(&file);
    Ok(file)
}

/// `stem` without the number [`super::menu_paste::free_file`] puts after a name (`-2` and on).
fn unnumbered(stem: &str) -> &str {
    match stem.rsplit_once('-') {
        Some((before, number))
            if !before.is_empty()
                && !number.is_empty()
                && number.bytes().all(|byte| byte.is_ascii_digit()) =>
        {
            before
        }
        _ => stem,
    }
}

/// The layer of `tree` (and of its groups) whose PSD layer id is `id`.
fn tree_node(
    tree: &[disccraft_photo::PsdTreeNode],
    id: u32,
) -> Option<&disccraft_photo::PsdTreeNode> {
    tree.iter().find_map(|node| {
        if node.id == Some(id) {
            Some(node)
        } else {
            tree_node(&node.children, id)
        }
    })
}

/// Why the set made of `set`'s layer is not among the read buttons: it draws nothing. M6.1584: a layer clipped to a base
/// chosen with it is a set of its own, as Encore makes it (docs/encore-behavior.md 9.139), and no longer refused (M6.1553
/// said it went into the base's button).
fn unmade(set: &disccraft_photo::LayerSet, menu: MenuId) -> String {
    format!(
        "layer {} of the PSD of menu {} draws nothing: it is not made a button",
        set.layer, menu.0
    )
}

/// The largest PSD layer id of `tree` (0 for none).
fn largest_id(tree: &[disccraft_photo::PsdTreeNode]) -> u32 {
    tree.iter()
        .map(|node| node.id.unwrap_or(0).max(largest_id(&node.children)))
        .max()
        .unwrap_or(0)
}

/// The menu `menu_id` and the path of the PSD it is made from.
fn menu_and_psd(
    session: &Session,
    menu_id: MenuId,
) -> Result<(&disccraft_project::Menu, std::path::PathBuf), String> {
    let menu = session
        .project
        .menu(menu_id)
        .ok_or_else(|| format!("menu {} does not exist", menu_id.0))?;
    let path = menu
        .background
        .document()
        .and_then(|asset| session.project.assets.get(&asset))
        .map(|asset| std::path::PathBuf::from(&asset.path))
        .filter(|path| disccraft_photo::is_document(path))
        .ok_or_else(|| format!("menu {} is not made from a PSD", menu_id.0))?;
    Ok((menu, path))
}

/// M6.1702: the refusal of the layer `layer` of the PSD of the menu `menu_id` that is locked, or in a locked group (the
/// PSD's lock or the menu's, [`disccraft_menu::psd_locks_lock`]): Encore's Direct Selection does not pick it.
fn locked_layer(menu_id: MenuId, layer: u32, done: &str) -> String {
    format!(
        "layer {layer} of the PSD of menu {} is locked, or in a locked group: it is not {done} (unlock it in the Layers \
         panel, menu.setPsdLayerLocked)",
        menu_id.0
    )
}

/// The refusal of a layer the menu's PSD does not have as the Direct Selection tool takes it.
fn no_such_layer(menu: MenuId, layer: u32) -> String {
    format!(
        "the PSD of menu {} has no layer {layer} that draws something and is no group",
        menu.0
    )
}

/// Gives every page of `menu_id` what `give` sets on it, and fits each of its buttons over a set that changed from
/// `before` to `after` (and the place of each set converted to an object) to the set as it is now. The buttons fitted on
/// `menu_id` itself, by index.
fn follow_sets(
    session: &mut Session,
    menu_id: MenuId,
    (before, after): (&disccraft_photo::PsdMenu, &disccraft_photo::PsdMenu),
    give: &dyn Fn(&mut disccraft_project::Menu),
) -> Result<Vec<u64>, String> {
    let frame = frame_size(&session.project.settings);
    let mut fitted = Vec::new();
    for page_id in session.project.menu_pages(menu_id) {
        let Some(menu) = session.project.menu_mut(page_id) else {
            continue;
        };
        give(menu);
        let page = match menu.psd_page {
            None => 0,
            Some(NO_PSD_PAGE) => continue,
            Some(page) => usize::from(page),
        };
        let (Some(old_sets), Some(new_sets)) =
            (page_buttons(before, page), page_buttons(after, page))
        else {
            continue;
        };
        let canvas = CanvasPlace::of(menu, (before.width, before.height), frame);
        for (index, button) in menu.buttons.iter_mut().enumerate() {
            let (Some(old), Some(new)) = (set_of(old_sets, button), set_of(new_sets, button))
            else {
                continue;
            };
            if old == new {
                continue;
            }
            follow_set(button, (old, new), &canvas);
            fitted.push((page_id, index));
        }
        for converted in &mut menu.converted_psd_sets {
            let named = |set: &&disccraft_photo::PsdButton| match converted.set.layer {
                Some(id) => set.layer_id == Some(id),
                None => set.name == converted.set.name,
            };
            let (Some(old), Some(new)) = (old_sets.iter().find(named), new_sets.iter().find(named))
            else {
                continue;
            };
            if old.thumbnail.is_some() && new.thumbnail.is_none() {
                // M6.1512: its `(%)` layer deleted: the picture the object kept goes with it, as Encore's
                // (docs/encore-behavior.md 9.131).
                converted.thumbnail = None;
            }
            let Some(rect) = converted.rect else {
                continue;
            };
            let (from, to) = (
                canvas.button_rect(bounds(old)),
                canvas.button_rect(bounds(new)),
            );
            converted.rect = Some(map_onto(to, from, rect, frame));
        }
    }
    for (page_id, index) in &fitted {
        if let Some(menu) = session.project.menu_mut(*page_id) {
            super::menu::refit_button(menu, *index, frame)?;
        }
    }
    Ok(fitted
        .iter()
        .filter(|(page_id, _)| *page_id == menu_id)
        .filter_map(|(_, index)| u64::try_from(*index).ok())
        .collect())
}

/// The layer ids the parameter `layers` gives: `[id]`, each once.
fn wanted_layers(layers: &Value) -> Result<Vec<u32>, String> {
    let list = layers
        .as_array()
        .filter(|list| !list.is_empty())
        .ok_or("parameter \"layers\" must be a list of layer ids")?;
    if list.len() > 4096 {
        return Err("too many layers".to_string());
    }
    let mut ids = Vec::new();
    for entry in list {
        let id = entry
            .as_u64()
            .and_then(|id| u32::try_from(id).ok())
            .ok_or("a layer id is a u32")?;
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    Ok(ids)
}

/// Each page's button sets of a read PSD menu, the top level's first.
fn pages_of(
    menu: &disccraft_photo::PsdMenu,
) -> impl Iterator<Item = &[disccraft_photo::PsdButton]> + '_ {
    std::iter::once(menu.buttons.as_slice())
        .chain(menu.pages.iter().map(|(_, buttons)| buttons.as_slice()))
}

/// Whether `one` and `other` are one set of a PSD read twice: by the layer id, else (a PSD without ids) by the name.
fn same_set(one: &disccraft_photo::PsdButton, other: &disccraft_photo::PsdButton) -> bool {
    match (one.layer_id, other.layer_id) {
        (Some(a), Some(b)) => a == b,
        _ => one.name == other.name,
    }
}

/// The places the parameter `layers` gives: `[{"layer": id, "x": n, "y": n, "width": n, "height": n}]`, in the PSD's
/// pixels.
fn wanted_places(layers: &Value) -> Result<Vec<PsdLayerPlace>, String> {
    let list = layers
        .as_array()
        .filter(|list| !list.is_empty())
        .ok_or("parameter \"layers\" must be a list of layers and their places")?;
    if list.len() > 4096 {
        return Err("too many layers".to_string());
    }
    list.iter()
        .map(|entry| {
            let number = |name: &str| {
                entry
                    .get(name)
                    .and_then(Value::as_i64)
                    .ok_or_else(|| format!("each layer needs an integer \"{name}\""))
            };
            let place = PsdLayerPlace {
                layer: u32::try_from(number("layer")?).map_err(|_| "a layer id is a u32")?,
                x: i32::try_from(number("x")?).map_err(|_| "\"x\" is too far")?,
                y: i32::try_from(number("y")?).map_err(|_| "\"y\" is too far")?,
                width: u32::try_from(number("width")?).map_err(|_| "\"width\" must be 1 or more")?,
                height: u32::try_from(number("height")?)
                    .map_err(|_| "\"height\" must be 1 or more")?,
            };
            if place.in_reason() {
                Ok(place)
            } else {
                Err(format!(
                    "the place of layer {} is outside reason (1 to {} pixels a side, at most {} off the canvas)",
                    place.layer,
                    disccraft_project::MAX_LAYER_PLACE_SIDE,
                    disccraft_project::MAX_LAYER_PLACE_OFF
                ))
            }
        })
        .collect()
}

/// The buttons of page `page` of a read PSD menu (0 the top level's).
fn page_buttons(
    menu: &disccraft_photo::PsdMenu,
    page: usize,
) -> Option<&[disccraft_photo::PsdButton]> {
    match page.checked_sub(1) {
        None => Some(&menu.buttons),
        Some(group) => menu.pages.get(group).map(|(_, buttons)| buttons.as_slice()),
    }
}

/// The set `button` is made from among `sets`: by its PSD layer id, else (a button from before the ids were kept) by
/// its name.
fn set_of<'s>(
    sets: &'s [disccraft_photo::PsdButton],
    button: &Button,
) -> Option<&'s disccraft_photo::PsdButton> {
    match button.psd_layer {
        Some(id) => sets.iter().find(|set| set.layer_id == Some(id)),
        None => {
            let mut named = sets.iter().filter(|set| set.name == button.name);
            match (named.next(), named.next()) {
                (Some(set), None) => Some(set),
                _ => None,
            }
        }
    }
}

/// A read set's place on the canvas.
fn bounds(set: &disccraft_photo::PsdButton) -> [u32; 4] {
    [set.x, set.y, set.width, set.height]
}

/// Where the box `target`, placed as `from` is, goes when `from` is drawn over `onto` (moved and scaled with it), inside a
/// frame of `frame`: a button's content box drawn over a set's place moved in the menu (`from` the set's place, `onto`
/// the box), and what the set holds with it.
fn map_onto(target: Rect, from: Rect, onto: Rect, frame: (u16, u16)) -> Rect {
    if from == onto {
        return target;
    }
    let sx = f64::from(onto.w) / f64::from(from.w.max(1));
    let sy = f64::from(onto.h) / f64::from(from.h.max(1));
    let x = f64::from(onto.x) + (f64::from(target.x) - f64::from(from.x)) * sx;
    let y = f64::from(onto.y) + (f64::from(target.y) - f64::from(from.y)) * sy;
    let w = f64::from(target.w) * sx;
    let h = f64::from(target.h) * sy;
    // Rounded and clamped into the frame's u16 sides; `as` is exact there.
    let side = |value: f64, most: u16| value.round().clamp(1.0, f64::from(most.max(1))) as u16;
    let at = |value: f64, length: u16, most: u16| {
        value
            .round()
            .clamp(0.0, f64::from(most.saturating_sub(length))) as u16
    };
    let (w, h) = (side(w, frame.0), side(h, frame.1));
    Rect {
        x: at(x, w, frame.0),
        y: at(y, h, frame.1),
        w,
        h,
    }
}

/// Fits `button` to its set read again: its content box onto the set's new place (`old` to `new`) as the box lay over
/// the old one (its button moved or scaled in the menu), its video frame onto the set's `(%)` layer's new place, its
/// subpicture made again from the set's `(=n)` layers when it was made from them.
fn follow_set(
    button: &mut Button,
    (old, new): (&disccraft_photo::PsdButton, &disccraft_photo::PsdButton),
    canvas: &CanvasPlace,
) {
    let frame = canvas.frame();
    let (from, to) = (
        canvas.button_rect(bounds(old)),
        canvas.button_rect(bounds(new)),
    );
    let content = button.content_box();
    let fitted = map_onto(to, from, content, frame);
    let video = new
        .thumbnail
        .map(|area| map_onto(canvas.to_frame(area), from, content, frame));
    let made_from_layers = button.subpicture.is_some() && old.subpicture.is_some();
    button.rect = fitted;
    button.body = None;
    if old.thumbnail.is_some() && new.thumbnail.is_none() {
        // M6.1512: its `(%)` layer deleted: the button shows no video any more, as Encore's (docs/encore-behavior.md
        // 9.131), and the layers under it show there.
        button.thumbnail = None;
        button.thumbnail_offset = [0, 0];
    } else if button.thumbnail.is_some() == old.thumbnail.is_some()
        && let Some(video) = video
    {
        button.thumbnail = ThumbnailArea::within(fitted, video).or(button.thumbnail);
    }
    if made_from_layers
        && (old.subpicture != new.subpicture || (old.width, old.height) != (new.width, new.height))
    {
        button.subpicture = new
            .subpicture
            .as_ref()
            .and_then(super::menu::psd_subpicture);
    }
}

#[cfg(test)]
mod tests {
    use super::replacement_place;

    /// M6.1525 (docs/encore-behavior.md 9.133, 9.122): a still is fitted in a replacement layer's box as Encore fits it,
    /// keeping its width and taking the height of its shape in the PSD's pixels: Encore's 100 x 100 square of square
    /// pixels in the box 300, 40 to 460, 100 of NTSC's 0.9091 pixels at 347, 40 to 412, 100; wide and tall ones in the
    /// middle; a still of its own pixels' shape; none in an empty box. M6.1535 (9.134): as wide or as high as the box,
    /// whichever changes the still less, standing out of the box on the other side (Encore's boxes, the side in the
    /// box the same and the other within 2 pixels).
    #[test]
    fn a_still_is_fitted_in_the_box_as_encore_fits_it() {
        let ntsc = 0.9091;
        assert_eq!(
            replacement_place([300, 40, 160, 60], (100, 100), (1, 1), ntsc),
            Some([347, 40, 65, 60])
        );
        // As high as the box, standing out of it across (9.134: Encore's g, -11 to 252).
        assert_eq!(
            replacement_place([40, 300, 160, 60], (200, 50), (1, 1), ntsc),
            Some([-12, 300, 263, 60])
        );
        // As high as the box (Encore's ring, e and b400x70: 65 to 174, 205 to 336, 171 to 248), and as wide (d: 142 to
        // 289).
        assert_eq!(
            replacement_place([40, 40, 160, 100], (100, 100), (1, 1), ntsc),
            Some([65, 40, 109, 100])
        );
        assert_eq!(
            replacement_place([240, 160, 60, 120], (100, 100), (1, 1), ntsc),
            Some([204, 160, 131, 120])
        );
        assert_eq!(
            replacement_place([40, 200, 160, 30], (100, 100), (1, 1), ntsc),
            Some([40, 142, 160, 145])
        );
        assert_eq!(
            replacement_place([10, 400, 400, 70], (200, 200), (1, 1), ntsc),
            Some([171, 400, 77, 70])
        );
        // 640 x 480 of square pixels is 640 x 436 in the PSD's (9.122).
        assert_eq!(
            replacement_place([0, 0, 640, 201], (640, 480), (1, 1), ntsc),
            Some([0, -118, 640, 436])
        );
        // A still of the PSD's own pixels keeps its shape; on square pixels too.
        assert_eq!(
            replacement_place([0, 0, 200, 200], (100, 50), (10, 11), 10.0 / 11.0),
            Some([0, 50, 200, 100])
        );
        assert_eq!(
            replacement_place([10, 10, 100, 300], (50, 50), (1, 1), 1.0),
            Some([10, 110, 100, 100])
        );
        assert_eq!(
            replacement_place([0, 0, 0, 60], (100, 100), (1, 1), ntsc),
            None
        );
        assert_eq!(
            replacement_place([0, 0, 60, 60], (0, 100), (1, 1), ntsc),
            None
        );
        assert_eq!(
            replacement_place([0, 0, 60, 60], (100, 100), (1, 1), f64::NAN),
            None
        );
    }
}
