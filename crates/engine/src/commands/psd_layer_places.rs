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
    let boxes =
        disccraft_photo::psd_layer_boxes(&path, &[], &[]).map_err(|error| error.to_string())?;
    let mut placed = menu.clone();
    for place in &wanted {
        let own = boxes
            .iter()
            .find(|found| found.id == place.layer)
            .ok_or_else(|| {
                format!(
                    "the PSD of menu {} has no layer {} that draws something and is no group",
                    menu_id.0, place.layer
                )
            })?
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
        disccraft_photo::load_psd_menu_placed(&path, places).map_err(|error| error.to_string())
    };
    let (before, after) = (read(&old_places)?, read(&new_places)?);
    let frame = frame_size(&session.project.settings);
    let mut fitted = Vec::new();
    for page_id in session.project.menu_pages(menu_id) {
        let Some(menu) = session.project.menu_mut(page_id) else {
            continue;
        };
        menu.psd_layer_places.clone_from(&placed.psd_layer_places);
        let page = match menu.psd_page {
            None => 0,
            Some(NO_PSD_PAGE) => continue,
            Some(page) => usize::from(page),
        };
        let (Some(old_sets), Some(new_sets)) =
            (page_buttons(&before, page), page_buttons(&after, page))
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
            let (Some(old), Some(new), Some(rect)) = (
                old_sets.iter().find(named),
                new_sets.iter().find(named),
                converted.rect,
            ) else {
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
    let buttons: Vec<u64> = fitted
        .iter()
        .filter(|(page_id, _)| *page_id == menu_id)
        .filter_map(|(_, index)| u64::try_from(*index).ok())
        .collect();
    Ok(object(&[
        ("layers", layers),
        ("buttons", Value::from(buttons)),
    ]))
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
    if button.thumbnail.is_some() == old.thumbnail.is_some()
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
