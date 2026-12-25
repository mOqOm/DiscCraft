//! Encore's Direct Selection tool on the layers of a menu's PSD (M6.1331, docs/encore-behavior.md 9.85): one layer at a
//! time moved (Move) or scaled (Scale) on the menu, the buttons over the sets it is in following their sets.

use crate::params::{req_u64, req_value};
use crate::{CommandResult, Session};
use disccraft_project::{
    Button, CanvasPlace, MenuId, NO_PSD_PAGE, PsdLayerPlace, Rect, ThumbnailArea, frame_size,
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
        let own = boxes
            .iter()
            .find(|found| found.id == place.layer)
            .ok_or_else(|| no_such_layer(menu_id, place.layer))?
            .own;
        placed.set_psd_layer_place(*place, Some(own));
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
        if disccraft_menu::psd_layer_locked(menu, found) {
            return Err(format!(
                "layer {layer} is the locked bottom layer of the PSD of menu {} (its Background, or the place of the \
                 menu's video or picture): it is not deleted",
                menu_id.0
            ));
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
/// ([`disccraft_photo::PsdLayerBox::free`]: in a button set or a `(#)` group, a `(=n)` or `(%)` layer, clipped or clipped
/// to), a hidden one, the locked bottom layer (M6.1512), and on a later page.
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
                "layer {layer} of the PSD of menu {} is in a button set or a page's group, or a highlight, video \
                 frame, clipped or clipping layer: it is not made a button",
                menu_id.0
            ));
        }
        if !found.shown {
            return Err(format!(
                "layer {layer} of the PSD of menu {} is hidden: it is not made a button",
                menu_id.0
            ));
        }
        if disccraft_menu::psd_layer_locked(menu, found) {
            return Err(format!(
                "layer {layer} is the locked bottom layer of the PSD of menu {}: it is not made a button",
                menu_id.0
            ));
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
            .ok_or_else(|| {
                format!(
                    "layer {} of the PSD of menu {} draws nothing: it is not made a button",
                    set.layer, menu_id.0
                )
            })?;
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
