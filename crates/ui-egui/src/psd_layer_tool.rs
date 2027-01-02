//! Encore's Direct Selection tool on the layers of a menu's PSD (M6.1331, docs/encore-behavior.md 9.85): a press picks
//! the layer under the pointer, one at a time (Shift adds one or takes it away), with its row in the Layers panel and
//! the button over the set it is in; a drag moves the chosen layers, their eight handles scale them (Shift keeps their
//! shape, Alt scales them about their centres), the arrow keys move them a pixel of the PSD (Shift ten). The menu draws
//! them where they were put. A drag from the viewer's ground is a marquee that picks every layer it touches (M6.1485,
//! 9.124; Shift turns each on or off).

use std::sync::Arc;

use crate::app::DiscCraftApp;
use crate::menu_editor::canvas_scale;
use crate::menu_tools::MenuObject;
use disccraft_project::{CanvasPlace, Menu, MenuId, Project};
use serde_json::json;

/// The side of a handle on the screen (Encore's: a white square in a blue line).
const HANDLE_SIDE: f32 = 6.0;
/// How far from a handle's centre a press still takes it.
const HANDLE_REACH: f32 = 5.0;
/// The arrow keys' step with Shift, in the PSD's pixels.
const BIG_STEP: i64 = 10;

/// The layers of a menu's PSD the tool picks, as the menu shows them, and the PSD's canvas.
pub(crate) struct LayerBoxes {
    /// The canvas's width and height.
    pub(crate) canvas: (u32, u32),
    /// The layers, the top one first.
    pub(crate) layers: Vec<disccraft_photo::PsdLayerBox>,
}

impl LayerBoxes {
    pub(crate) fn find(&self, id: u32) -> Option<&disccraft_photo::PsdLayerBox> {
        self.layers.iter().find(|layer| layer.id == id)
    }
}

/// The layer tree of `menu`'s PSD with the layers it made buttons in their sets (M6.1523), as the Layers panel keeps it
/// ([`crate::layers_panel::kept_psd_tree_with`]); `None` for a menu not made from a PSD.
pub(crate) fn psd_tree(
    project: &Project,
    menu: &Menu,
) -> Option<Arc<Vec<disccraft_photo::PsdTreeNode>>> {
    let asset = project.assets.get(&menu.background.document()?)?;
    crate::layers_panel::kept_psd_tree_with(&asset.path, &disccraft_menu::layer_sets(menu))
}

/// The name of the layer of `tree` (and of its groups) whose PSD layer id is `id`, as the PSD has it.
pub(crate) fn tree_name(tree: &[disccraft_photo::PsdTreeNode], id: u32) -> Option<&str> {
    tree.iter().find_map(|node| {
        if node.id == Some(id) {
            Some(node.name.as_str())
        } else {
            tree_name(&node.children, id)
        }
    })
}

/// What [`layer_boxes`] keeps: the file (its size and time), the eyes, the places and the sets (M6.1523).
type BoxesKey = (
    std::path::PathBuf,
    u64,
    Option<std::time::SystemTime>,
    Vec<disccraft_photo::LayerEye>,
    Vec<disccraft_photo::LayerPlace>,
    Vec<disccraft_photo::LayerSet>,
);

/// The layers of `menu`'s PSD the tool picks (its eyes and places as the menu sets them), kept for the last few;
/// `None` for a menu not made from a layered document, or one that cannot be read.
pub(crate) fn layer_boxes(project: &Project, menu: &Menu) -> Option<Arc<LayerBoxes>> {
    static KEPT: std::sync::Mutex<Vec<(BoxesKey, Arc<LayerBoxes>)>> =
        std::sync::Mutex::new(Vec::new());
    let asset = project.assets.get(&menu.background.document()?)?;
    let path = std::path::Path::new(&asset.path);
    if !disccraft_photo::is_document(path) {
        return None;
    }
    // M6.1505: the layers it deleted left out.
    let eyes = disccraft_menu::layer_eyes(menu);
    let metadata = std::fs::metadata(path).ok();
    let key = (
        path.to_path_buf(),
        metadata.as_ref().map_or(0, std::fs::Metadata::len),
        metadata.and_then(|metadata| metadata.modified().ok()),
        eyes,
        disccraft_menu::layer_places(menu),
        // M6.1523: a layer made a button in its set.
        disccraft_menu::layer_sets(menu),
    );
    if let Ok(kept) = KEPT.lock()
        && let Some((_, boxes)) = kept.iter().find(|(known, _)| *known == key)
    {
        return Some(Arc::clone(boxes));
    }
    let canvas = disccraft_photo::picture_size(path).ok()?;
    let layers = disccraft_photo::psd_layer_boxes_with_sets(path, (&key.3, &key.4), &key.5).ok()?;
    let boxes = Arc::new(LayerBoxes { canvas, layers });
    if let Ok(mut kept) = KEPT.lock() {
        kept.retain(|(known, _)| {
            known.0 != key.0 || known.3 != key.3 || known.4 != key.4 || known.5 != key.5
        });
        kept.push((key, Arc::clone(&boxes)));
        if kept.len() > 4 {
            let _ = kept.remove(0);
        }
    }
    Some(boxes)
}

/// Where the PSD's canvas lies on the screen: the map of its pixels onto the menu viewer's `canvas` (the frame of
/// `frame` pixels on the screen), and back.
#[derive(Clone, Copy, Debug)]
struct Placing {
    /// The PSD's pixels to the screen's: x and y scale, and the canvas's corner on the screen.
    scale: egui::Vec2,
    origin: egui::Pos2,
}

impl Placing {
    fn new(menu: &Menu, canvas_size: (u32, u32), frame: (u16, u16), canvas: egui::Rect) -> Self {
        let place = CanvasPlace::of(menu, canvas_size, frame);
        let rect = place.rect();
        let screen = canvas_scale(frame, canvas);
        // (Sizes of a canvas and a frame: exact enough as f32.)
        let kx = f32::from(rect.w) / canvas_size.0.max(1) as f32;
        let ky = f32::from(rect.h) / canvas_size.1.max(1) as f32;
        Self {
            scale: egui::vec2(kx * screen.x, ky * screen.y),
            origin: canvas.min
                + egui::vec2(f32::from(rect.x) * screen.x, f32::from(rect.y) * screen.y),
        }
    }

    /// A box of the PSD (left, top, width, height) on the screen.
    fn to_screen(self, [x, y, w, h]: [i64; 4]) -> egui::Rect {
        // PSD pixels well within f32's exact integers.
        egui::Rect::from_min_size(
            self.origin + egui::vec2(x as f32 * self.scale.x, y as f32 * self.scale.y),
            egui::vec2(w as f32 * self.scale.x, h as f32 * self.scale.y),
        )
    }

    /// A screen point on the PSD (whole pixels, down).
    fn to_psd(self, point: egui::Pos2) -> (i64, i64) {
        let x = (point.x - self.origin.x) / self.scale.x.max(f32::MIN_POSITIVE);
        let y = (point.y - self.origin.y) / self.scale.y.max(f32::MIN_POSITIVE);
        // Finite on a screen; `as` saturates.
        (x.floor() as i64, y.floor() as i64)
    }

    /// A move on the screen in the PSD's pixels (whole ones, as Encore moves a layer).
    fn psd_delta(self, delta: egui::Vec2) -> (i64, i64) {
        let x = delta.x / self.scale.x.max(f32::MIN_POSITIVE);
        let y = delta.y / self.scale.y.max(f32::MIN_POSITIVE);
        // Finite on a screen; `as` saturates.
        (x.round() as i64, y.round() as i64)
    }
}

/// A handle of the chosen layers' boxes: which side across (-1 left, 0 none, 1 right) and down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Handle {
    pub(crate) x: i8,
    pub(crate) y: i8,
}

/// The eight handles of a box, clockwise from the top left.
const HANDLES: [Handle; 8] = [
    Handle { x: -1, y: -1 },
    Handle { x: 0, y: -1 },
    Handle { x: 1, y: -1 },
    Handle { x: 1, y: 0 },
    Handle { x: 1, y: 1 },
    Handle { x: 0, y: 1 },
    Handle { x: -1, y: 1 },
    Handle { x: -1, y: 0 },
];

/// Where `handle` of `area` (a screen box) is.
fn handle_point(area: egui::Rect, handle: Handle) -> egui::Pos2 {
    let along = |from: f32, to: f32, side: i8| match side {
        -1 => from,
        1 => to,
        _ => (from + to) * 0.5,
    };
    egui::pos2(
        along(area.left(), area.right(), handle.x),
        along(area.top(), area.bottom(), handle.y),
    )
}

/// Layers of a menu's PSD being moved or scaled with the direct selection tool.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LayerDrag {
    pub(crate) menu: MenuId,
    /// The layers and their boxes when the drag started.
    pub(crate) start: Vec<(u32, [i64; 4])>,
    /// Where the pointer was when the drag started (screen).
    pub(crate) origin: egui::Pos2,
    /// The handle being dragged; `None`: the layers are moved.
    pub(crate) handle: Option<Handle>,
    /// The boxes now.
    pub(crate) now: Vec<(u32, [i64; 4])>,
}

/// `start` (left, top, width, height) scaled by dragging `handle` by (`dx`, `dy`) PSD pixels, as Encore scales a layer
/// with a handle: the opposite side stays (`centred`, Alt: the centre stays and both sides move), a side dragged past
/// the other leaves the layer a pixel wide at the side that stays (it does not turn over); `keep`, Shift on a corner:
/// both sides scaled by the smaller of the two scales.
pub(crate) fn scaled_box(
    start: [i64; 4],
    handle: Handle,
    (dx, dy): (i64, i64),
    (keep, centred): (bool, bool),
) -> [i64; 4] {
    let [x, y, w, h] = start;
    // A side's new length, dragged `by` at the side `pull` says.
    let side = |length: i64, pull: i8, by: i64| -> i64 {
        let grow = match pull {
            1 => by,
            -1 => -by,
            _ => 0,
        };
        let grown = if centred {
            length + 2 * grow
        } else {
            length + grow
        };
        grown.max(1)
    };
    let mut new_w = side(w, handle.x, dx);
    let mut new_h = side(h, handle.y, dy);
    if keep && handle.x != 0 && handle.y != 0 {
        // (Sides of a PSD layer: exact in f64.)
        let sx = new_w as f64 / w.max(1) as f64;
        let sy = new_h as f64 / h.max(1) as f64;
        let scale = sx.min(sy);
        new_w = ((w as f64 * scale).round() as i64).max(1);
        new_h = ((h as f64 * scale).round() as i64).max(1);
    }
    let place = |from: i64, length: i64, pull: i8, new: i64| -> i64 {
        if centred && pull != 0 {
            // The centre stays (the odd pixel to the right and down).
            from + (length - new).div_euclid(2)
        } else if pull == -1 {
            from + length - new
        } else {
            from
        }
    };
    [
        place(x, w, handle.x, new_w),
        place(y, h, handle.y, new_h),
        new_w,
        new_h,
    ]
}

/// The buttons of `menu` the marquee over `area` (screen points) touches, but hidden and locked ones (the Layers panel's),
/// which are not picked.
fn touched_buttons(
    menu: &Menu,
    (frame, canvas): ((u16, u16), egui::Rect),
    area: egui::Rect,
) -> Vec<usize> {
    menu.buttons
        .iter()
        .enumerate()
        .filter(|(_, button)| {
            !button.hidden
                && !button.locked
                && area.intersects(crate::menu_editor::to_canvas(button.rect, frame, canvas))
        })
        .map(|(index, _)| index)
        .collect()
}

/// M6.1496: what of DiscCraft's own is chosen on a menu: its texts, its images and its buttons of no set of its PSD.
struct OwnObjects {
    texts: Vec<usize>,
    graphics: Vec<usize>,
    buttons: Vec<usize>,
}

/// `chosen` with each of `touched` (each once) turned on or off: Encore's Direct Selection marquee with Shift.
fn toggled<T: Copy + PartialEq>(chosen: &[T], touched: impl IntoIterator<Item = T>) -> Vec<T> {
    let mut now = chosen.to_vec();
    for item in touched {
        if let Some(at) = now.iter().position(|known| *known == item) {
            let _ = now.remove(at);
        } else {
            now.push(item);
        }
    }
    now
}

impl DiscCraftApp {
    /// The page of the menu's PSD `menu` is (0: the top level's buttons).
    fn psd_page_of(menu: &Menu) -> usize {
        menu.psd_page
            .filter(|page| *page != disccraft_project::NO_PSD_PAGE)
            .map_or(0, usize::from)
    }

    /// Whether the tool picks `layer` on `menu`'s page: it shows there, and is no layer of a set that went with its
    /// deleted button nor a locked bottom layer (M6.1512: the PSD's Background, or the one a motion video takes the
    /// place of: [`disccraft_menu::psd_layer_locked`]), nor locked in Photoshop or the Layers panel, or in a group
    /// locked so (M6.1702, docs/encore-behavior.md 9.159).
    fn layer_pickable(menu: &Menu, layer: &disccraft_photo::PsdLayerBox) -> bool {
        layer.shown
            && layer
                .page
                .is_none_or(|page| page == Self::psd_page_of(menu))
            && !layer
                .set
                .is_some_and(|set| menu.psd_set_deleted(Some(set), ""))
            && !disccraft_menu::psd_layer_locked(menu, layer)
    }

    /// The direct selection tool's press on a menu made from a PSD (Encore's Direct Selection on its layers): on a
    /// handle of the chosen layers, scales them; on a layer (the top one the pointer is on, past DiscCraft's own
    /// texts, images and buttons), picks it (Shift: adds it, or takes a chosen one away) and moves the chosen layers.
    /// Whether it took the press (else the tool works as on any menu).
    pub(crate) fn press_psd_layers(
        &mut self,
        menu: &Menu,
        frame: (u16, u16),
        canvas: egui::Rect,
        point: egui::Pos2,
        (released, shift): (bool, bool),
    ) -> bool {
        let Some(boxes) = layer_boxes(&self.session.project, menu) else {
            return false;
        };
        let placing = Placing::new(menu, boxes.canvas, frame, canvas);
        let chosen = self.chosen_psd_layers(menu.id);
        // A handle of a chosen layer first (drawn over everything; Shift there keeps the layers' shape).
        if !released {
            let handle = chosen.iter().find_map(|id| {
                let area = placing.to_screen(boxes.find(*id)?.shown_box);
                HANDLES
                    .into_iter()
                    .find(|handle| handle_point(area, *handle).distance(point) <= HANDLE_REACH)
            });
            if let Some(handle) = handle {
                self.start_layer_drag(menu.id, &boxes, point, Some(handle));
                return true;
            }
        }
        // DiscCraft's own texts, images and buttons are over the PSD.
        match self.object_under(menu, frame, canvas, point) {
            Some(MenuObject::Text(_) | MenuObject::Graphic(_)) => return false,
            Some(MenuObject::Button(index))
                if !disccraft_menu::draws_psd_set(&self.session.project, menu, index) =>
            {
                return false;
            }
            _ => {}
        }
        let (x, y) = placing.to_psd(point);
        let Some(layer) = boxes
            .layers
            .iter()
            .find(|layer| Self::layer_pickable(menu, layer) && layer.pressed_at(x, y))
        else {
            return false;
        };
        let id = layer.id;
        let mut picked = chosen.clone();
        if shift {
            if let Some(at) = picked.iter().position(|known| *known == id) {
                let _ = picked.remove(at);
            } else {
                picked.push(id);
            }
        } else if !picked.contains(&id) {
            picked = vec![id];
        }
        // M6.1496: with Shift, the texts, images and buttons of DiscCraft's chosen stay chosen.
        let kept = shift.then(|| self.chosen_own_objects(menu));
        self.choose_psd_layers(menu, &boxes, picked);
        if let Some(kept) = kept {
            self.choose_own_objects(menu, kept);
        }
        if !released && self.chosen_psd_layers(menu.id).contains(&id) {
            self.start_layer_drag(menu.id, &boxes, point, None);
        }
        true
    }

    /// The layers of `menu`'s PSD chosen with the direct selection tool.
    pub(crate) fn chosen_psd_layers(&self, menu: MenuId) -> Vec<u32> {
        if self.selection == crate::app::Selection::Menu(menu) {
            self.selected_psd_layers.clone()
        } else {
            Vec::new()
        }
    }

    /// M6.1523: the layers of `menu`'s PSD chosen that Object ▸ Convert to Button makes buttons (as Encore's, docs/encore-
    /// behavior.md 9.133): free ([`disccraft_photo::PsdLayerBox::free`]: in no button set), not the locked bottom
    /// layer, on a menu that shows the PSD's first page. None when one chosen is not so (Encore greys it for layers of
    /// sets alone). M6.1535 (9.134): hidden ones too, and the layers of sets chosen with others are left out (Encore's
    /// Mixed Selection makes the others buttons).
    pub(crate) fn psd_layers_to_convert(&self, menu: MenuId) -> Vec<u32> {
        let chosen = self.chosen_psd_layers(menu);
        if chosen.is_empty() {
            return chosen;
        }
        let Some(found) = self.session.project.menu(menu) else {
            return Vec::new();
        };
        if found.psd_page.is_some_and(|page| page != 0) {
            return Vec::new();
        }
        let Some(boxes) = layer_boxes(&self.session.project, found) else {
            return Vec::new();
        };
        let chosen: Vec<u32> = chosen
            .into_iter()
            .filter(|id| boxes.find(*id).is_none_or(|layer| layer.set.is_none()))
            .collect();
        let all = chosen.iter().all(|id| {
            boxes
                .find(*id)
                .is_some_and(|layer| layer.free && !disccraft_menu::psd_layer_locked(found, layer))
        });
        if all { chosen } else { Vec::new() }
    }

    /// M6.1524: the layers of `menu`'s PSD chosen that Object ▸ Convert to Replacement Layer makes replacement layers
    /// (as Encore's, docs/encore-behavior.md 9.132, 9.133: in a button set or not), but those that are already (by
    /// their names or the menu's). None when one chosen is the locked bottom layer or a layer whose name says it is
    /// something else (`(+)`, `(#)`, and in a set `(=n)` and `(%)`: Encore greys the groups; the others were not
    /// tried). M6.1535 (9.134): out of a set a `(=n)` or `(%)` layer is taken, as in Encore.
    pub(crate) fn psd_layers_to_replace(&self, menu: MenuId) -> Vec<u32> {
        let chosen = self.chosen_psd_layers(menu);
        if chosen.is_empty() {
            return chosen;
        }
        let Some(found) = self.session.project.menu(menu) else {
            return Vec::new();
        };
        let (Some(boxes), Some(tree)) = (
            layer_boxes(&self.session.project, found),
            psd_tree(&self.session.project, found),
        ) else {
            return Vec::new();
        };
        let mut layers = Vec::with_capacity(chosen.len());
        for id in chosen {
            let name = tree_name(&tree, id).unwrap_or_default();
            if disccraft_photo::is_replacement_name(name)
                || found.psd_replacement_layers.contains(&id)
            {
                continue;
            }
            let plain = boxes.find(id).is_some_and(|layer| {
                disccraft_photo::takes_replacement_name(name, layer.set.is_some())
                    && !disccraft_menu::psd_layer_locked(found, layer)
            });
            if !plain {
                return Vec::new();
            }
            layers.push(id);
        }
        layers
    }

    /// Chooses `layers` of `menu`'s PSD (the last the main one) and the buttons over the sets they are in, as Encore
    /// selects a layer's button set with it (its Properties show the button; the menu's for a layer in no set).
    pub(crate) fn choose_psd_layers(&mut self, menu: &Menu, boxes: &LayerBoxes, layers: Vec<u32>) {
        let mut buttons: Vec<usize> = Vec::new();
        for id in &layers {
            let Some(set) = boxes.find(*id).and_then(|layer| layer.set) else {
                continue;
            };
            if let Some(index) = menu
                .buttons
                .iter()
                .position(|button| button.psd_layer == Some(set))
                .filter(|index| !buttons.contains(index))
            {
                buttons.push(index);
            }
        }
        self.set_button_selection(menu.id, buttons);
        self.selected_psd_layers = layers;
    }

    /// The direct selection or move tool's press on the viewer's ground off a guide, as Encore's: the move tool's does
    /// nothing (M6.1476); M6.1485 (docs/encore-behavior.md 9.124): the direct selection tool's takes away what was
    /// chosen (Shift keeps it) and, held, starts a marquee ([`DiscCraftApp::continue_direct_marquee`]).
    pub(crate) fn press_ground(
        &mut self,
        menu: &Menu,
        point: egui::Pos2,
        (released, shift): (bool, bool),
    ) {
        if self.tool != crate::menu_text::Tool::DirectSelection {
            return;
        }
        let (buttons, base) = if shift && self.selection == crate::app::Selection::Menu(menu.id) {
            (
                self.selected_buttons.clone(),
                crate::menu_editor::DirectBase {
                    layers: self.chosen_psd_layers(menu.id),
                    texts: self.chosen_menu_texts(menu.id),
                    graphics: self.chosen_menu_graphics(menu.id),
                },
            )
        } else {
            // (The menu may be chosen already: then `select` keeps what is chosen on it.)
            self.select(crate::app::Selection::Menu(menu.id));
            self.selected_buttons.clear();
            self.selected_psd_layers.clear();
            self.selected_part = None;
            self.selected_texts.clear();
            self.selected_graphics.clear();
            (Vec::new(), crate::menu_editor::DirectBase::default())
        };
        if !released {
            self.marquee = Some(crate::menu_editor::Marquee {
                menu: menu.id,
                origin: point,
                base: buttons,
                direct: Some(base),
            });
        }
    }

    /// The direct selection tool's marquee over `area` (screen points), while it is dragged, as Encore's: on a menu made
    /// from a PSD, each layer the tool picks (shown, on the menu's page) whose box it touches is turned on or off from
    /// `base` (those chosen with Shift; none without), with the buttons of their sets, and M6.1489 (docs/encore-behavior.md
    /// 9.125), as Encore's marquee chooses a button added to the PSD's menu in Encore, each button added in DiscCraft (of no
    /// set of the PSD) it touches from `buttons`; on another menu, each button it touches from `buttons`, likewise.
    /// M6.1496 (9.125, 9.126): on any menu, each text and image added in DiscCraft (shown, not locked) it touches too, from
    /// those of `base`, as Encore's chooses the text and image layers added in it.
    pub(crate) fn continue_direct_marquee(
        &mut self,
        menu: &Menu,
        (frame, canvas): ((u16, u16), egui::Rect),
        area: egui::Rect,
        buttons: &[usize],
        base: &crate::menu_editor::DirectBase,
    ) {
        let touched = touched_buttons(menu, (frame, canvas), area);
        let texts = toggled(&base.texts, self.touched_texts(menu, (frame, canvas), area));
        let graphics = toggled(
            &base.graphics,
            self.touched_graphics(menu, (frame, canvas), area),
        );
        let own_changed = texts != self.chosen_menu_texts(menu.id)
            || graphics != self.chosen_menu_graphics(menu.id);
        if let Some(boxes) = layer_boxes(&self.session.project, menu) {
            let placing = Placing::new(menu, boxes.canvas, frame, canvas);
            let touched_layers = boxes.layers.iter().filter(|layer| {
                let [_, _, width, height] = layer.shown_box;
                Self::layer_pickable(menu, layer)
                    && width > 0
                    && height > 0
                    && placing.to_screen(layer.shown_box).intersects(area)
            });
            let chosen = toggled(&base.layers, touched_layers.map(|layer| layer.id));
            let added = |index: &usize| {
                menu.buttons
                    .get(*index)
                    .is_some_and(|button| button.psd_layer.is_none())
            };
            let before: Vec<usize> = buttons.iter().copied().filter(added).collect();
            let own = toggled(&before, touched.into_iter().filter(added));
            let own_now: Vec<usize> = self
                .selected_buttons
                .iter()
                .copied()
                .filter(added)
                .collect();
            if chosen != self.chosen_psd_layers(menu.id) || own != own_now || own_changed {
                self.choose_psd_layers(menu, &boxes, chosen.clone());
                if !own.is_empty() {
                    let mut all = self.selected_buttons.clone();
                    for index in own {
                        if !all.contains(&index) {
                            all.push(index);
                        }
                    }
                    self.set_button_selection(menu.id, all);
                    self.selected_psd_layers = chosen;
                }
                self.selected_texts = texts;
                self.selected_graphics = graphics;
            }
            return;
        }
        let chosen = toggled(buttons, touched);
        if chosen != self.selected_buttons || own_changed {
            if chosen.is_empty() {
                self.selected_buttons.clear();
            } else {
                self.set_button_selection(menu.id, chosen);
            }
            self.selected_texts = texts;
            self.selected_graphics = graphics;
        }
    }

    /// M6.1496: the texts of `menu` whose frames `area` (screen points) touches: those the selection tool picks (shown,
    /// not locked).
    fn touched_texts(
        &self,
        menu: &Menu,
        (frame, canvas): ((u16, u16), egui::Rect),
        area: egui::Rect,
    ) -> Vec<usize> {
        self.text_rects(menu)
            .iter()
            .enumerate()
            .filter(|(index, rect)| {
                menu.texts
                    .get(*index)
                    .is_some_and(|text| !text.hidden && !text.locked)
                    && area.intersects(crate::menu_editor::to_canvas(**rect, frame, canvas))
            })
            .map(|(index, _)| index)
            .collect()
    }

    /// M6.1496: the images and shapes of `menu` whose boxes `area` (screen points) touches: those the selection tool
    /// picks (shown, not locked).
    fn touched_graphics(
        &self,
        menu: &Menu,
        (frame, canvas): ((u16, u16), egui::Rect),
        area: egui::Rect,
    ) -> Vec<usize> {
        self.graphic_rects(menu)
            .iter()
            .enumerate()
            .filter(|(index, rect)| {
                menu.graphics
                    .get(*index)
                    .is_some_and(|graphic| !graphic.hidden && !graphic.locked)
                    && area.intersects(crate::menu_editor::to_canvas(**rect, frame, canvas))
            })
            .map(|(index, _)| index)
            .collect()
    }

    /// M6.1496 (docs/encore-behavior.md 9.126): the direct selection tool's Shift-click on a text, an image or a button
    /// of DiscCraft's (one not drawn from a set of the menu's PSD) turns it on or off, keeping what else is chosen on the
    /// menu, as Encore's Shift-click adds a layer to those chosen. False when none is under `point` (or a handle of a
    /// chosen layer of the PSD is: Shift there keeps its shape).
    pub(crate) fn toggle_direct_object(
        &mut self,
        menu: &Menu,
        frame: (u16, u16),
        canvas: egui::Rect,
        point: egui::Pos2,
    ) -> bool {
        if self.on_chosen_layer_handle(menu, frame, canvas, point) {
            return false;
        }
        let same = self.selection == crate::app::Selection::Menu(menu.id);
        let layers = self.chosen_psd_layers(menu.id);
        let mut buttons = if same {
            self.selected_buttons.clone()
        } else {
            Vec::new()
        };
        let mut texts = self.chosen_menu_texts(menu.id);
        let mut graphics = self.chosen_menu_graphics(menu.id);
        match self.object_under(menu, frame, canvas, point) {
            Some(MenuObject::Text(index)) => texts = toggled(&texts, [index]),
            Some(MenuObject::Graphic(index)) => graphics = toggled(&graphics, [index]),
            Some(MenuObject::Button(index))
                if !disccraft_menu::draws_psd_set(&self.session.project, menu, index) =>
            {
                buttons = toggled(&buttons, [index]);
            }
            _ => return false,
        }
        if buttons.is_empty() {
            self.select(crate::app::Selection::Menu(menu.id));
        } else {
            self.set_button_selection(menu.id, buttons);
        }
        self.selected_psd_layers = layers;
        self.selected_texts = texts;
        self.selected_graphics = graphics;
        true
    }

    /// M6.1496 (docs/encore-behavior.md 9.124, 9.126): whether what is chosen on menu `id` is of different types, as
    /// Encore's Properties says ("Mixed Selection"): buttons (and the layers of their sets) with things in no button (a
    /// text, an image, a layer of the PSD in no set).
    pub(crate) fn menu_choice_mixed(&self, id: MenuId) -> bool {
        if self.selection != crate::app::Selection::Menu(id) || self.selected_buttons.is_empty() {
            return false;
        }
        if !self.chosen_menu_texts(id).is_empty() || !self.chosen_menu_graphics(id).is_empty() {
            return true;
        }
        let layers = self.chosen_psd_layers(id);
        if layers.is_empty() {
            return false;
        }
        let Some(boxes) = self
            .session
            .project
            .menu(id)
            .and_then(|menu| layer_boxes(&self.session.project, menu))
        else {
            return false;
        };
        layers
            .iter()
            .any(|layer| boxes.find(*layer).is_some_and(|found| found.set.is_none()))
    }

    /// M6.1497: whether `point` is on a handle of one of the layers chosen on `menu` (where a press scales them).
    pub(crate) fn on_chosen_layer_handle(
        &self,
        menu: &Menu,
        frame: (u16, u16),
        canvas: egui::Rect,
        point: egui::Pos2,
    ) -> bool {
        let Some(boxes) = layer_boxes(&self.session.project, menu) else {
            return false;
        };
        let placing = Placing::new(menu, boxes.canvas, frame, canvas);
        self.chosen_psd_layers(menu.id).iter().any(|id| {
            boxes.find(*id).is_some_and(|layer| {
                let area = placing.to_screen(layer.shown_box);
                HANDLES
                    .into_iter()
                    .any(|handle| handle_point(area, handle).distance(point) <= HANDLE_REACH)
            })
        })
    }

    /// M6.1497: the layer of `menu`'s PSD the tool picks at `point` (the top one shown there).
    pub(crate) fn psd_layer_at(
        &self,
        menu: &Menu,
        frame: (u16, u16),
        canvas: egui::Rect,
        point: egui::Pos2,
    ) -> Option<u32> {
        let boxes = layer_boxes(&self.session.project, menu)?;
        let (x, y) = Placing::new(menu, boxes.canvas, frame, canvas).to_psd(point);
        boxes
            .layers
            .iter()
            .find(|layer| Self::layer_pickable(menu, layer) && layer.pressed_at(x, y))
            .map(|layer| layer.id)
    }

    /// M6.1525: the replacement layer of `menu`'s PSD a still dropped at (`x`, `y`) of the frame goes into (Encore's
    /// drop: docs/encore-behavior.md 9.133): one with `(!)` in its name as the PSD has it, or made one (M6.1524).
    /// M6.1535 (9.134): as Encore finds it, the top replacement layer the tool could pick (shown, on the page, not
    /// locked) whose box is there, in a transparent part of it too and under layers that are none.
    pub(crate) fn psd_replacement_layer_at(
        &self,
        menu: &Menu,
        frame: (u16, u16),
        (x, y): (u16, u16),
    ) -> Option<u32> {
        let boxes = layer_boxes(&self.session.project, menu)?;
        let [across, _, _, down, left, top] =
            CanvasPlace::of(menu, boxes.canvas, frame).frame_to_canvas();
        // The middle of the frame's pixel, in the canvas's (finite; `as` saturates).
        let on_canvas =
            |at: u16, by: f64, from: f64| ((f64::from(at) + 0.5) * by + from).floor() as i64;
        let (x, y) = (on_canvas(x, across, left), on_canvas(y, down, top));
        let tree = psd_tree(&self.session.project, menu)?;
        // As the command takes it: one the menu made a replacement layer where its name may be one (M6.1537).
        let replacement = |layer: &disccraft_photo::PsdLayerBox| {
            let name = tree_name(&tree, layer.id).unwrap_or_default();
            disccraft_photo::is_replacement_name(name)
                || (menu.psd_replacement_layers.contains(&layer.id)
                    && disccraft_photo::takes_replacement_name(name, layer.set.is_some()))
        };
        let within = |[left, top, width, height]: [i64; 4]| {
            let (dx, dy) = (x.saturating_sub(left), y.saturating_sub(top));
            dx >= 0 && dy >= 0 && dx < width && dy < height
        };
        boxes
            .layers
            .iter()
            .find(|layer| {
                Self::layer_pickable(menu, layer) && within(layer.shown_box) && replacement(layer)
            })
            .map(|layer| layer.id)
    }

    /// M6.1497: a move on the screen in the PSD's pixels of `menu`.
    pub(crate) fn screen_to_psd_delta(
        &self,
        menu: &Menu,
        frame: (u16, u16),
        canvas: egui::Rect,
        delta: egui::Vec2,
    ) -> (i64, i64) {
        layer_boxes(&self.session.project, menu).map_or((0, 0), |boxes| {
            Placing::new(menu, boxes.canvas, frame, canvas).psd_delta(delta)
        })
    }

    /// M6.1497: a move of (`dx`, `dy`) frame pixels in the PSD's pixels of `menu` (whole ones).
    pub(crate) fn frame_to_psd_delta(
        &self,
        menu: &Menu,
        frame: (u16, u16),
        (dx, dy): (i32, i32),
    ) -> (i64, i64) {
        let Some(boxes) = layer_boxes(&self.session.project, menu) else {
            return (0, 0);
        };
        let place = CanvasPlace::of(menu, boxes.canvas, frame).rect();
        let to_psd = |by: i32, side: u32, shown: u16| {
            // (Frame and canvas sizes: exact as f64.)
            (f64::from(by) * f64::from(side) / f64::from(shown.max(1))).round() as i64
        };
        (
            to_psd(dx, boxes.canvas.0, place.w),
            to_psd(dy, boxes.canvas.1, place.h),
        )
    }

    /// M6.1497: the frame rectangle layer `id` of `menu`'s PSD covers, as shown (within the frame).
    pub(crate) fn psd_layer_frame_rect(
        &self,
        menu: &Menu,
        frame: (u16, u16),
        id: u32,
    ) -> Option<disccraft_project::Rect> {
        let boxes = layer_boxes(&self.session.project, menu)?;
        let [x, y, w, h] = boxes.find(id)?.shown_box;
        let place = CanvasPlace::of(menu, boxes.canvas, frame).rect();
        let on_frame = |at: i64, side: u32, shown: u16, start: u16| {
            i64::from(start) + at * i64::from(shown) / i64::from(side.max(1))
        };
        let left = on_frame(x, boxes.canvas.0, place.w, place.x);
        let top = on_frame(y, boxes.canvas.1, place.h, place.y);
        let right = on_frame(x + w, boxes.canvas.0, place.w, place.x);
        let bottom = on_frame(y + h, boxes.canvas.1, place.h, place.y);
        let side = |at: i64, size: u16| u16::try_from(at.clamp(0, i64::from(size))).unwrap_or(0);
        let (left, top) = (side(left, frame.0), side(top, frame.1));
        Some(disccraft_project::Rect {
            x: left,
            y: top,
            w: side(right, frame.0).saturating_sub(left),
            h: side(bottom, frame.1).saturating_sub(top),
        })
    }

    /// M6.1497: moves layers of `menu`'s PSD each by its PSD pixels (one Move step; their buttons follow them).
    pub(crate) fn move_psd_layers_by(&mut self, menu: &Menu, layers: &[(u32, (i64, i64))]) {
        if layers.is_empty() {
            return;
        }
        let Some(boxes) = layer_boxes(&self.session.project, menu) else {
            return;
        };
        let moved: Vec<(u32, [i64; 4])> = layers
            .iter()
            .filter_map(|(id, (dx, dy))| {
                let [x, y, w, h] = boxes.find(*id)?.shown_box;
                Some((*id, [x + dx, y + dy, w, h]))
            })
            .collect();
        if !moved.is_empty() {
            self.place_psd_layers(menu.id, &moved, false);
        }
    }

    /// M6.1496: the texts, images and buttons of DiscCraft's (of no set of the PSD) chosen on `menu`.
    fn chosen_own_objects(&self, menu: &Menu) -> OwnObjects {
        let buttons = if self.selection == crate::app::Selection::Menu(menu.id) {
            self.selected_buttons
                .iter()
                .copied()
                .filter(|index| {
                    menu.buttons
                        .get(*index)
                        .is_some_and(|button| button.psd_layer.is_none())
                })
                .collect()
        } else {
            Vec::new()
        };
        OwnObjects {
            texts: self.chosen_menu_texts(menu.id),
            graphics: self.chosen_menu_graphics(menu.id),
            buttons,
        }
    }

    /// M6.1496: chooses `own` too, with the layers of `menu`'s PSD chosen now and their buttons.
    fn choose_own_objects(&mut self, menu: &Menu, own: OwnObjects) {
        let mut buttons = self.selected_buttons.clone();
        for index in own.buttons {
            if !buttons.contains(&index) {
                buttons.push(index);
            }
        }
        if buttons != self.selected_buttons {
            let layers = std::mem::take(&mut self.selected_psd_layers);
            self.set_button_selection(menu.id, buttons);
            self.selected_psd_layers = layers;
        }
        self.selected_texts = own.texts;
        self.selected_graphics = own.graphics;
    }

    fn start_layer_drag(
        &mut self,
        menu: MenuId,
        boxes: &LayerBoxes,
        point: egui::Pos2,
        handle: Option<Handle>,
    ) {
        let start: Vec<(u32, [i64; 4])> = self
            .chosen_psd_layers(menu)
            .iter()
            .filter_map(|id| Some((*id, boxes.find(*id)?.shown_box)))
            .collect();
        if start.is_empty() {
            return;
        }
        self.layer_drag = Some(LayerDrag {
            menu,
            now: start.clone(),
            start,
            origin: point,
            handle,
        });
    }

    /// Follows a drag of the chosen layers: their boxes moved (or scaled by the handle) by the pointer's move in the
    /// PSD's whole pixels; on release, puts them there (one undo step: Encore's Move, or Scale).
    pub(crate) fn continue_layer_drag(
        &mut self,
        ui: &egui::Ui,
        menu: &Menu,
        frame: (u16, u16),
        canvas: egui::Rect,
    ) {
        let Some(mut drag) = self.layer_drag.clone() else {
            return;
        };
        if drag.menu != menu.id {
            self.layer_drag = None;
            return;
        }
        let Some(boxes) = layer_boxes(&self.session.project, menu) else {
            self.layer_drag = None;
            return;
        };
        let placing = Placing::new(menu, boxes.canvas, frame, canvas);
        if let Some(point) = ui.input(|i| i.pointer.interact_pos()) {
            let (dx, dy) = placing.psd_delta(point - drag.origin);
            let modifiers = ui.input(|i| i.modifiers);
            drag.now = drag
                .start
                .iter()
                .map(|(id, start)| {
                    let [x, y, w, h] = *start;
                    let placed = match drag.handle {
                        None => [x + dx, y + dy, w, h],
                        Some(handle) => {
                            scaled_box(*start, handle, (dx, dy), (modifiers.shift, modifiers.alt))
                        }
                    };
                    (*id, placed)
                })
                .collect();
        }
        if !ui.input(|i| i.pointer.any_released()) {
            self.layer_drag = Some(drag);
            return;
        }
        self.layer_drag = None;
        if drag.now == drag.start {
            return;
        }
        self.place_psd_layers(menu.id, &drag.now, drag.handle.is_some());
    }

    /// Puts layers of `menu`'s PSD at their boxes (`scale`: Encore's Scale step, else Move).
    fn place_psd_layers(&mut self, menu: MenuId, layers: &[(u32, [i64; 4])], scale: bool) {
        let list: Vec<serde_json::Value> = layers
            .iter()
            .map(|(id, [x, y, w, h])| json!({"layer": id, "x": x, "y": y, "width": w, "height": h}))
            .collect();
        let command = if scale {
            "menu.scalePsdLayers"
        } else {
            "menu.movePsdLayers"
        };
        let chosen = self.selected_psd_layers.clone();
        let buttons = self.selected_buttons.clone();
        let _ = self.run_command(command, json!({"menu": menu.0, "layers": list}));
        // The layers stay chosen (a command can change what is selected).
        if self.selection == crate::app::Selection::Menu(menu) {
            self.selected_buttons = buttons;
            self.selected_psd_layers = chosen;
        }
    }

    /// The arrow keys with layers of the menu's PSD chosen with the direct selection tool: move them a pixel of the PSD
    /// (Shift: ten), as Encore does (presses one after another one step: M6.1505); whether they took the keys.
    pub(crate) fn nudge_psd_layers(&mut self, ctx: &egui::Context, menu: &Menu) -> bool {
        let chosen = self.chosen_psd_layers(menu.id);
        if chosen.is_empty()
            || self.tool != crate::menu_text::Tool::DirectSelection
            || crate::panel_keys::keys_taken(ctx)
            || egui::Popup::is_any_open(ctx)
        {
            return false;
        }
        let (mut dx, mut dy) = (0_i64, 0_i64);
        ctx.input_mut(|input| {
            for (key, x, y) in [
                (egui::Key::ArrowLeft, -1, 0),
                (egui::Key::ArrowRight, 1, 0),
                (egui::Key::ArrowUp, 0, -1),
                (egui::Key::ArrowDown, 0, 1),
            ] {
                // The key with Shift first (as the key itself says it), then without.
                for (held, step) in [
                    (egui::Modifiers::SHIFT, BIG_STEP),
                    (egui::Modifiers::NONE, 1),
                ] {
                    // (M6.1742: as many as presses.)
                    let times = crate::panel_keys::presses(input, held, key);
                    let times = i64::try_from(times).unwrap_or(0);
                    dx += x * step * times;
                    dy += y * step * times;
                }
            }
        });
        if dx == 0 && dy == 0 {
            return true;
        }
        let Some(boxes) = layer_boxes(&self.session.project, menu) else {
            return true;
        };
        let moved: Vec<(u32, [i64; 4])> = chosen
            .iter()
            .filter_map(|id| {
                let [x, y, w, h] = boxes.find(*id)?.shown_box;
                Some((*id, [x + dx, y + dy, w, h]))
            })
            .collect();
        if !moved.is_empty() {
            // M6.1505: presses one after another are one step, as Encore's one Ctrl+Z takes them back.
            let run = self.begin_nudge(
                menu.id,
                chosen
                    .iter()
                    .copied()
                    .map(crate::menu_choice::Chosen::Layer)
                    .collect(),
            );
            self.place_psd_layers(menu.id, &moved, false);
            self.end_nudge(run);
        }
        true
    }

    /// Draws the chosen layers' boxes as Encore's Direct Selection shows a layer: a blue line round it, its eight
    /// handles (white in blue) and its centre; where they are being dragged to while they are dragged.
    pub(crate) fn draw_chosen_psd_layers(
        &self,
        ui: &egui::Ui,
        menu: &Menu,
        frame: (u16, u16),
        canvas: egui::Rect,
    ) {
        if self.tool != crate::menu_text::Tool::DirectSelection {
            return;
        }
        let chosen = self.chosen_psd_layers(menu.id);
        if chosen.is_empty() {
            return;
        }
        let Some(boxes) = layer_boxes(&self.session.project, menu) else {
            return;
        };
        let placing = Placing::new(menu, boxes.canvas, frame, canvas);
        let dragged = self.layer_drag.as_ref().filter(|drag| drag.menu == menu.id);
        // M6.1497: with all that is chosen, as far as it has gone.
        let (cx, cy) = self.choice_dragged_layers(menu.id).unwrap_or((0, 0));
        let painter = ui.painter();
        let line = crate::theme::DROP_ACCENT.get();
        let fill = crate::theme::HANDLE_FILL.get();
        for id in chosen {
            let shown = dragged
                .and_then(|drag| drag.now.iter().find(|(known, _)| *known == id))
                .map(|(_, placed)| *placed)
                .or_else(|| boxes.find(id).map(|layer| layer.shown_box));
            let Some([x, y, w, h]) = shown else {
                continue;
            };
            let area = placing.to_screen([x + cx, y + cy, w, h]);
            let _ = painter.rect_stroke(
                area,
                0.0,
                egui::Stroke::new(crate::theme::HAIRLINE, line),
                egui::StrokeKind::Outside,
            );
            let mark = |at: egui::Pos2| {
                let square = egui::Rect::from_center_size(at, egui::vec2(HANDLE_SIDE, HANDLE_SIDE));
                painter.rect_filled(square, 0.0, fill);
                let _ = painter.rect_stroke(
                    square,
                    0.0,
                    egui::Stroke::new(crate::theme::HAIRLINE, line),
                    egui::StrokeKind::Inside,
                );
            };
            for handle in HANDLES {
                mark(handle_point(area, handle));
            }
            mark(area.center());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Handle, scaled_box};

    /// M6.1331, Encore CS6 2026-12-22 (docs/encore-behavior.md 9.85): a handle scales a layer as Encore's does: a corner
    /// keeps the opposite corner, a side one side; Shift keeps the shape by the smaller scale (a drag across only
    /// changes nothing); Alt about the centre; dragged past the other side, a pixel wide at the side that stays.
    #[test]
    fn a_handle_scales_a_layer_as_encores() {
        let start = [100, 50, 180, 53];
        let corner = Handle { x: 1, y: 1 };
        assert_eq!(
            scaled_box(start, corner, (20, 20), (false, false)),
            [100, 50, 200, 73]
        );
        assert_eq!(
            scaled_box(start, Handle { x: 1, y: 0 }, (20, 20), (false, false)),
            [100, 50, 200, 53]
        );
        assert_eq!(
            scaled_box(start, Handle { x: -1, y: -1 }, (-20, -10), (false, false)),
            [80, 40, 200, 63]
        );
        // Shift: the smaller of the two scales (200/180 rather than 113/53); across only, nothing.
        assert_eq!(
            scaled_box(start, corner, (20, 60), (true, false)),
            [100, 50, 200, 59]
        );
        assert_eq!(scaled_box(start, corner, (20, 0), (true, false)), start);
        // Alt: about the centre.
        assert_eq!(
            scaled_box(start, corner, (10, 0), (false, true)),
            [90, 50, 200, 53]
        );
        // Past the other side: a pixel wide where it stays.
        assert_eq!(
            scaled_box(start, Handle { x: 1, y: 0 }, (-500, 0), (false, false)),
            [100, 50, 1, 53]
        );
        assert_eq!(
            scaled_box(start, Handle { x: -1, y: 0 }, (500, 0), (false, false)),
            [279, 50, 1, 53]
        );
    }

    /// M6.1331 (docs/encore-behavior.md 9.85): on a menu made from a PSD, the direct selection tool picks the layer
    /// under the pointer (in a button's set: the button too) and moves it in the same drag (Move), its handle scales it
    /// (Scale), Shift with an arrow key moves it ten pixels of the PSD; the button follows its set; Undo puts each back.
    #[test]
    fn the_direct_selection_tool_picks_and_moves_a_psd_layer() {
        #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
        use crate::app::Selection;
        use crate::menu_text::Tool;
        use disccraft_project::{MenuId, PsdLayerPlace, Rect};
        use serde_json::json;

        let dir = disccraft_test_support::TempDir::new("psd-direct-selection").unwrap();
        let psd = crate::sweep_tests::write_menu_psd(&dir);
        let mut window = crate::ui_test::Window::new();
        let imported = window.run("menu.import", json!({ "path": psd.to_string_lossy() }));
        let menu = MenuId(imported["menu"].as_u64().unwrap());
        window.app.select(Selection::Menu(menu));
        window.app.show_panel(crate::workspace::Panel::MenuViewer);
        let _ = window.settle();
        window.app.tool = Tool::DirectSelection;
        let menu_now = |window: &crate::ui_test::Window| {
            window.app.session.project.menu(menu).unwrap().clone()
        };
        let boxes = super::layer_boxes(&window.app.session.project, &menu_now(&window)).unwrap();
        // The layers by their boxes: the star (in no set) and the Play button's white bar.
        let layer_at = |own: [i64; 4]| {
            boxes
                .layers
                .iter()
                .find(|layer| layer.own == own)
                .unwrap()
                .id
        };
        let star = layer_at([40, 40, 50, 50]);
        let play = layer_at([80, 320, 160, 40]);
        let place =
            |window: &crate::ui_test::Window, layer: u32| menu_now(window).psd_layer_place(layer);
        // (The PSD fills the NTSC frame: its pixels are the frame's.)
        let screen = |window: &crate::ui_test::Window, [x, y, w, h]: [i64; 4]| {
            let side = |value: i64| u16::try_from(value).unwrap();
            window.on_menu_canvas(Rect {
                x: side(x),
                y: side(y),
                w: side(w),
                h: side(h),
            })
        };

        // A press on the star picks it alone (no button) and the drag moves it, in whole pixels of the PSD.
        let at = screen(&window, [60, 60, 10, 10]).center();
        let _ = window.drag(at, at + egui::vec2(30.0, 20.0));
        assert_eq!(window.app.selected_psd_layers, [star]);
        assert!(window.app.selected_buttons.is_empty());
        let moved = place(&window, star).unwrap();
        assert!(moved.x > 40 && moved.y > 40, "{moved:?}");
        assert_eq!((moved.width, moved.height), (50, 50));
        assert_eq!(window.app.session.undo_label(), Some("Move"));

        // Shift with the right arrow: ten pixels of the PSD.
        let _ = window.press(egui::Key::ArrowRight, egui::Modifiers::SHIFT);
        assert_eq!(
            place(&window, star),
            Some(PsdLayerPlace {
                x: moved.x + 10,
                ..moved
            })
        );
        window.app.undo();
        assert_eq!(place(&window, star), Some(moved));

        // Its bottom right handle scales it (the top left corner stays).
        let corner = screen(&window, [i64::from(moved.x), i64::from(moved.y), 50, 50]).max;
        let _ = window.drag(corner, corner + egui::vec2(25.0, 25.0));
        let scaled = place(&window, star).unwrap();
        assert_eq!((scaled.x, scaled.y), (moved.x, moved.y));
        assert!(scaled.width > 50 && scaled.height > 50, "{scaled:?}");
        assert_eq!(window.app.session.undo_label(), Some("Scale"));
        assert_eq!(window.app.selected_psd_layers, [star]);

        // The Play button's bar: picked with its button, which follows it down.
        let index = menu_now(&window)
            .buttons
            .iter()
            .position(|button| button.name == "Play")
            .unwrap();
        let before = menu_now(&window).buttons[index].rect;
        let at = screen(&window, [100, 330, 10, 10]).center();
        let _ = window.drag(at, at + egui::vec2(0.0, 40.0));
        assert_eq!(window.app.selected_psd_layers, [play]);
        assert_eq!(window.app.selected_buttons, [index]);
        let bar = place(&window, play).unwrap();
        assert!(bar.y > 320 && bar.x == 80, "{bar:?}");
        let after = menu_now(&window).buttons[index].rect;
        assert!(after.y > before.y && after.x == before.x, "{after:?}");

        // Undo puts the bar, the button and the star back, step by step.
        window.app.undo();
        assert_eq!(place(&window, play), None);
        assert_eq!(menu_now(&window).buttons[index].rect, before);
        window.app.undo();
        window.app.undo();
        assert_eq!(place(&window, star), None);
    }

    /// M6.1702, Encore CS6 2026-12-30 (docs/encore-behavior.md 9.159): a click on the lock of a row of the Layers panel
    /// locks the layer or group of the menu's PSD (one step, "Change Layer Lock"), and a click on it again unlocks it;
    /// the row of a locked layer (or of one in a locked group) chooses nothing; the Selection tool's click and marquee
    /// and Select All leave the button of a locked button set out (one whose art alone is locked is picked); the Direct
    /// Selection tool picks no layer of a locked group, nor one locked. Before, the lock column did nothing on a PSD's
    /// layers, and every one was picked.
    #[test]
    fn a_locked_psd_layer_or_set_is_not_picked() {
        #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
        use crate::app::Selection;
        use crate::menu_text::Tool;
        use disccraft_project::{MenuId, Rect};
        use serde_json::json;

        let dir = disccraft_test_support::TempDir::new("psd-layer-locks").unwrap();
        let psd = crate::sweep_tests::write_menu_psd(&dir);
        let mut window = crate::ui_test::Window::new();
        let imported = window.run("menu.import", json!({ "path": psd.to_string_lossy() }));
        let menu = MenuId(imported["menu"].as_u64().unwrap());
        window.app.select(Selection::Menu(menu));
        window.app.show_panel(crate::workspace::Panel::MenuViewer);
        window.app.show_panel(crate::workspace::Panel::Layers);
        let _ = window.settle();
        let tree = disccraft_menu::psd_layer_tree(&psd).unwrap();
        let id_of = |name: &str| {
            tree.iter()
                .find(|node| node.name == name)
                .unwrap()
                .id
                .unwrap()
        };
        let (decor, next_set) = (id_of("Decor"), id_of("(+) Next"));
        let menu_now = |window: &crate::ui_test::Window| {
            window.app.session.project.menu(menu).unwrap().clone()
        };
        let index = |window: &crate::ui_test::Window, name: &str| {
            menu_now(window)
                .buttons
                .iter()
                .position(|button| button.name == name)
                .unwrap()
        };
        let (play, next) = (index(&window, "Play"), index(&window, "Next"));
        let screen = |window: &crate::ui_test::Window, [x, y, w, h]: [u16; 4]| {
            window.on_menu_canvas(Rect { x, y, w, h })
        };
        // Where the row of the Layers panel named `name` has its lock, and its name.
        let row = |window: &crate::ui_test::Window, name: &str| {
            let rect = window
                .shown
                .iter()
                .find(|(text, _)| text == name)
                .map(|(_, rect)| *rect)
                .unwrap_or_else(|| panic!("{name} not listed"));
            let lock = crate::layers_panel::psd_lock_at(egui::pos2(rect.min.x, rect.center().y), 0);
            (lock, rect.center())
        };
        let primary = egui::PointerButton::Primary;

        // The locks of Decor (a group) and of Next's set: one step each.
        let steps = window.app.session.undo_depth();
        let (lock, _) = row(&window, "Decor");
        let _ = window.click_at(lock, primary);
        assert_eq!(menu_now(&window).psd_layer_lock(decor), Some(true));
        assert_eq!(window.app.session.undo_label(), Some("Change Layer Lock"));
        let (lock, _) = row(&window, "(+) Next");
        let _ = window.click_at(lock, primary);
        assert_eq!(menu_now(&window).psd_layer_lock(next_set), Some(true));
        assert_eq!(window.app.session.undo_depth(), steps + 2);

        // The row of Next's set chooses nothing; Play's chooses Play.
        let (_, name) = row(&window, "(+) Next");
        let _ = window.click_at(name, primary);
        assert!(
            window.app.selected_buttons.is_empty(),
            "{:?}",
            window.app.selected_buttons
        );
        let (_, name) = row(&window, "(+) Play");
        let _ = window.click_at(name, primary);
        assert_eq!(window.app.selected_buttons, [play]);

        // The Selection tool: a click on Next picks nothing, its marquee and Select All Play alone.
        window.app.tool = Tool::Selection;
        window.app.selected_buttons.clear();
        let at = screen(&window, [420, 330, 10, 10]).center();
        let _ = window.click_at(at, primary);
        assert!(!window.app.selected_buttons.contains(&next));
        let (from, to) = (
            screen(&window, [20, 300, 1, 1]).center(),
            screen(&window, [700, 375, 1, 1]).center(),
        );
        let _ = window.drag(from, to);
        assert_eq!(window.app.selected_buttons, [play]);
        window.app.selected_buttons.clear();
        window.app.select_all_buttons();
        assert_eq!(window.app.selected_buttons, [play]);

        // The Direct Selection tool: neither the star (in Decor) nor Next's bar, but the layer under them (the PSD's
        // bottom one, which has a transparency channel), as Encore picks it.
        window.app.tool = Tool::DirectSelection;
        window.app.selected_buttons.clear();
        let background = id_of("Background");
        for at in [[60, 60, 10, 10], [420, 330, 10, 10]] {
            let at = screen(&window, at).center();
            let _ = window.click_at(at, primary);
            assert_eq!(window.app.selected_psd_layers, [background], "{at:?}");
            assert!(window.app.selected_buttons.is_empty());
        }

        // Decor's lock again: unlocked as the PSD has it, nothing kept; the star is picked. Undo locks it again.
        let (lock, _) = row(&window, "Decor");
        let _ = window.click_at(lock, primary);
        assert_eq!(menu_now(&window).psd_layer_lock(decor), None);
        let at = screen(&window, [60, 60, 10, 10]).center();
        let _ = window.click_at(at, primary);
        let star = tree
            .iter()
            .find(|node| node.name == "Decor")
            .and_then(|decor| decor.children.first())
            .and_then(|star| star.id)
            .unwrap();
        assert_eq!(window.app.selected_psd_layers, [star]);
        window.app.undo();
        assert_eq!(menu_now(&window).psd_layer_lock(decor), Some(true));
    }

    /// M6.1706, Encore CS6 2026-12-30 (docs/encore-behavior.md 9.160): a locked `(#)` page of the menu's PSD does not lock
    /// its button sets: the Selection tool's click and marquee, Select All, the rows of the Layers panel and the Direct
    /// Selection tool pick them and their layers as in an unlocked page (a locked set in it is still left out). Before,
    /// they picked nothing in a locked page (M6.1702 counted every locked group around a set).
    #[test]
    fn a_locked_page_does_not_lock_its_button_sets() {
        #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
        use crate::app::Selection;
        use crate::menu_text::Tool;
        use disccraft_project::{MenuId, Rect};
        use serde_json::json;

        let dir = disccraft_test_support::TempDir::new("psd-page-lock").unwrap();
        let psd = crate::sweep_tests::write_menu_psd(&dir);
        let mut window = crate::ui_test::Window::new();
        let imported = window.run("menu.import", json!({ "path": psd.to_string_lossy() }));
        let top = MenuId(imported["menu"].as_u64().unwrap());
        let pages = window.app.session.project.menu_pages(top);
        assert_eq!(pages.len(), 2, "{pages:?}");
        let page = pages[1];
        let locked = window.run(
            "menu.setPsdLayerLocked",
            json!({ "menu": page.0, "name": "(#) Episodes", "locked": true }),
        );
        assert!(locked.get("error").is_none(), "{locked}");
        window.app.select(Selection::Menu(page));
        window.app.show_panel(crate::workspace::Panel::MenuViewer);
        window.app.show_panel(crate::workspace::Panel::Layers);
        let _ = window.settle();
        let menu_now = |window: &crate::ui_test::Window| {
            window.app.session.project.menu(page).unwrap().clone()
        };
        let index = |name: &str| {
            menu_now(&window)
                .buttons
                .iter()
                .position(|button| button.name == name)
                .unwrap_or_else(|| panic!("no {name}: {:?}", menu_now(&window).buttons))
        };
        let (episode, back) = (index("Episode 1"), index("Back"));
        let screen = |window: &crate::ui_test::Window, [x, y, w, h]: [u16; 4]| {
            window.on_menu_canvas(Rect { x, y, w, h })
        };
        let primary = egui::PointerButton::Primary;
        let mut seen = Vec::new();

        // The Selection tool's click, marquee and Select All.
        window.app.tool = Tool::Selection;
        window.app.selected_buttons.clear();
        let _ = window.click_at(screen(&window, [150, 215, 10, 10]).center(), primary);
        seen.push(window.app.selected_buttons.clone());
        window.app.selected_buttons.clear();
        let (from, to) = (
            screen(&window, [20, 150, 1, 1]).center(),
            screen(&window, [700, 470, 1, 1]).center(),
        );
        let _ = window.drag(from, to);
        let mut marquee = window.app.selected_buttons.clone();
        marquee.sort_unstable();
        seen.push(marquee);
        window.app.selected_buttons.clear();
        window.app.select_all_buttons();
        let mut all = window.app.selected_buttons.clone();
        all.sort_unstable();
        seen.push(all);

        // The row of Episode 1's set in the Layers panel.
        window.app.selected_buttons.clear();
        let _ = window.settle();
        let row = window
            .shown
            .iter()
            .find(|(text, _)| text == "(+) Episode 1")
            .map(|(_, rect)| rect.center())
            .unwrap();
        let _ = window.click_at(row, primary);
        seen.push(window.app.selected_buttons.clone());
        let mut wanted = vec![episode, back];
        wanted.sort_unstable();
        assert_eq!(
            seen,
            [vec![episode], wanted.clone(), wanted, vec![episode]],
            "click, marquee, Select All, the row"
        );

        // The Direct Selection tool picks Episode 1's bar, not the layer under it.
        let tree = disccraft_menu::psd_layer_tree(&psd).unwrap();
        let bar = tree
            .iter()
            .find(|node| node.name == "(#) Episodes")
            .and_then(|group| {
                group
                    .children
                    .iter()
                    .find(|node| node.name == "(+) Episode 1")
            })
            .and_then(|set| set.children.first())
            .and_then(|bar| bar.id)
            .unwrap();
        window.app.tool = Tool::DirectSelection;
        window.app.selected_buttons.clear();
        let _ = window.click_at(screen(&window, [150, 215, 10, 10]).center(), primary);
        assert_eq!(window.app.selected_psd_layers, [bar]);
    }

    /// M6.1386 (docs/encore-behavior.md 9.79): Edit ▸ Copy with a layer of the menu's PSD chosen with the direct
    /// selection tool keeps it, as Encore's; Paste as Subpicture on a button makes its pixels the button's colour 1,
    /// centred on it.
    #[test]
    fn a_psd_layer_is_copied_and_pasted_as_a_subpicture() {
        #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
        use crate::app::Selection;
        use crate::menu_text::Tool;
        use disccraft_project::{MenuId, Rect};
        use serde_json::json;

        let dir = disccraft_test_support::TempDir::new("psd-layer-paste").unwrap();
        let psd = crate::sweep_tests::write_menu_psd(&dir);
        let mut window = crate::ui_test::Window::new();
        let imported = window.run("menu.import", json!({ "path": psd.to_string_lossy() }));
        let menu = MenuId(imported["menu"].as_u64().unwrap());
        window.app.select(Selection::Menu(menu));
        window.app.show_panel(crate::workspace::Panel::MenuViewer);
        let _ = window.settle();
        window.app.tool = Tool::DirectSelection;
        let star = super::layer_boxes(
            &window.app.session.project,
            window.app.session.project.menu(menu).unwrap(),
        )
        .unwrap()
        .layers
        .iter()
        .find(|layer| layer.own == [40, 40, 50, 50])
        .unwrap()
        .id;

        // The star (40, 40, 50 x 50, in no set) picked and copied.
        let at = window
            .on_menu_canvas(Rect {
                x: 60,
                y: 60,
                w: 10,
                h: 10,
            })
            .center();
        let _ = window.click_at(at, egui::PointerButton::Primary);
        assert_eq!(window.app.selected_psd_layers, [star]);
        let _ = window.pass(vec![egui::Event::Copy]);
        let _ = window.settle();
        assert_eq!(
            window.app.layer_clipboard,
            Some(crate::menu_graphic::CopiedLayer::Psd(menu, star))
        );

        // Pasted on Next (400, 320, 160 x 40): centred, x 455..505 and y 315..365.
        let next = window
            .app
            .session
            .project
            .menu(menu)
            .unwrap()
            .buttons
            .iter()
            .position(|button| button.name == "Next")
            .unwrap();
        window.app.set_button_selection(menu, vec![next]);
        window.app.paste_as_subpicture();
        let _ = window.settle();
        let button = window.app.session.project.menu(menu).unwrap().buttons[next].clone();
        let area = button.subpicture_rect().unwrap();
        assert_eq!(
            area,
            Rect {
                x: 400,
                y: 315,
                w: 160,
                h: 50
            }
        );
        let values = button.subpicture.as_ref().unwrap().values().unwrap();
        assert_eq!(values.iter().filter(|value| **value == 1).count(), 50 * 50);
        assert_eq!(values[(330 - 315) * 160 + (455 - 400)], 1);
        assert_eq!(values[(330 - 315) * 160 + (454 - 400)], 0);
        assert_eq!(window.app.session.undo_label(), Some("Paste as Subpicture"));
    }

    /// A press of the primary button at `at` (held keys are their own event).
    fn primary(at: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }
    }

    /// M6.1485, as Encore's (docs/encore-behavior.md 9.124, measured in the VM): with the direct selection tool a drag
    /// from the viewer's ground is a marquee that chooses, while it is dragged, every layer of the menu's PSD it touches
    /// that the tool picks (the bottom one too; no hidden one, nor one of another page), with the buttons of their sets;
    /// with Shift it turns each layer it touches on or off; a press on the ground alone chooses nothing.
    #[test]
    fn the_direct_selection_tools_marquee_chooses_the_layers_it_touches() {
        #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
        use crate::app::Selection;
        use crate::menu_text::Tool;
        use disccraft_project::{MenuId, Rect};
        use serde_json::json;

        let dir = disccraft_test_support::TempDir::new("psd-direct-marquee").unwrap();
        let psd = crate::sweep_tests::write_menu_psd(&dir);
        let mut window = crate::ui_test::Window::new();
        let imported = window.run("menu.import", json!({ "path": psd.to_string_lossy() }));
        let menu = MenuId(imported["menu"].as_u64().unwrap());
        window.app.select(Selection::Menu(menu));
        window.app.show_panel(crate::workspace::Panel::MenuViewer);
        window.app.menu_zoom = crate::monitor::MonitorZoom::Percent(25);
        let _ = window.settle();
        window.app.tool = Tool::DirectSelection;
        let shown = window.app.session.project.menu(menu).unwrap().clone();
        let boxes = super::layer_boxes(&window.app.session.project, &shown).unwrap();
        let layer_at = |own: [i64; 4]| {
            boxes
                .layers
                .iter()
                .find(|layer| layer.own == own)
                .unwrap()
                .id
        };
        let sorted = |mut layers: Vec<u32>| {
            layers.sort_unstable();
            layers
        };
        let background = layer_at([0, 0, 720, 480]);
        let star = layer_at([40, 40, 50, 50]);
        let next_bar = layer_at([400, 320, 160, 40]);
        let next = shown
            .buttons
            .iter()
            .position(|button| button.name == "Next")
            .unwrap();
        // (The PSD fills the NTSC frame: its pixels are the frame's.)
        let at = |window: &crate::ui_test::Window, x: u16, y: u16| {
            window.on_menu_canvas(Rect { x, y, w: 1, h: 1 }).min
        };
        let canvas = window.on_menu_canvas(Rect {
            x: 0,
            y: 0,
            w: 720,
            h: 480,
        });
        // (The viewer's ground beside the menu, on its right.)
        let right = canvas.max.x + 30.0;

        // From the ground over the star, held (past the art of the episodes' page and the hidden layer): the star and
        // the background, as it goes.
        let from = egui::pos2(right, at(&window, 0, 60).y);
        let to = at(&window, 60, 70);
        let _ = window.pass(vec![egui::Event::PointerMoved(from), primary(from, true)]);
        let _ = window.pass(vec![egui::Event::PointerMoved(to)]);
        let _ = window.pass(vec![]);
        assert!(window.app.marquee.is_some(), "a marquee from the ground");
        assert_eq!(
            sorted(window.app.selected_psd_layers.clone()),
            sorted(vec![star, background]),
            "chosen while dragged"
        );
        assert!(window.app.selected_buttons.is_empty());
        let _ = window.pass(vec![primary(to, false)]);
        let _ = window.settle();
        assert!(window.app.marquee.is_none());
        assert_eq!(
            sorted(window.app.selected_psd_layers.clone()),
            sorted(vec![star, background])
        );

        // With Shift from the right over the Next button's bar: the bar (and its button) on, the background off.
        let over_next = |window: &mut crate::ui_test::Window| {
            let from = egui::pos2(right, at(window, 0, 330).y);
            let to = at(window, 550, 350);
            let _ = window.drag_with_keys(from, to, egui::Modifiers::SHIFT);
        };
        over_next(&mut window);
        assert_eq!(
            sorted(window.app.selected_psd_layers.clone()),
            sorted(vec![star, next_bar])
        );
        assert_eq!(window.app.selected_buttons, [next]);
        // Again: the bar and its button off, the background on.
        over_next(&mut window);
        assert_eq!(
            sorted(window.app.selected_psd_layers.clone()),
            sorted(vec![star, background])
        );
        assert!(window.app.selected_buttons.is_empty());

        // Without Shift, over the hidden layer (600, 20, 100 x 60) and the art of the episodes' page (500, 40,
        // 120 x 80): only the background.
        let from = egui::pos2(right, at(&window, 0, 30).y);
        let _ = window.drag(from, at(&window, 610, 60));
        assert_eq!(window.app.selected_psd_layers, [background]);

        // A press on the ground alone: nothing.
        let _ = window.click_at(
            egui::pos2(right, canvas.center().y),
            egui::PointerButton::Primary,
        );
        assert!(window.app.selected_psd_layers.is_empty());
        assert!(window.app.selected_buttons.is_empty());
        assert!(window.app.marquee.is_none());
        assert_eq!(window.app.selection, Selection::Menu(menu));
    }

    /// M6.1489, as Encore's (docs/encore-behavior.md 9.125, measured in the VM: its marquee chose a button added to the
    /// PSD's menu from the Library, by the layer of it the marquee touched): the direct selection tool's marquee chooses a
    /// button added to a PSD's menu in DiscCraft that it touches, with the layers it touches, and Shift turns it on or
    /// off. Before, it chose the layers only.
    #[test]
    fn the_direct_selection_tools_marquee_chooses_a_button_added_to_a_psds_menu() {
        #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
        use crate::app::Selection;
        use crate::menu_text::Tool;
        use disccraft_project::{MenuId, Rect};
        use serde_json::json;

        let dir = disccraft_test_support::TempDir::new("psd-direct-marquee-added").unwrap();
        let psd = crate::sweep_tests::write_menu_psd(&dir);
        let mut window = crate::ui_test::Window::new();
        let imported = window.run("menu.import", json!({ "path": psd.to_string_lossy() }));
        let menu = MenuId(imported["menu"].as_u64().unwrap());
        let _ = window.run(
            "menu.addButton",
            json!({ "menu": menu.0, "label": "Added", "rect": { "x": 100, "y": 400, "w": 120, "h": 40 } }),
        );
        let added = window.app.session.project.menu(menu).unwrap().buttons.len() - 1;
        assert_eq!(
            window.app.session.project.menu(menu).unwrap().buttons[added].psd_layer,
            None
        );
        window.app.select(Selection::Menu(menu));
        window.app.show_panel(crate::workspace::Panel::MenuViewer);
        window.app.menu_zoom = crate::monitor::MonitorZoom::Percent(25);
        let _ = window.settle();
        window.app.tool = Tool::DirectSelection;
        let shown = window.app.session.project.menu(menu).unwrap().clone();
        let boxes = super::layer_boxes(&window.app.session.project, &shown).unwrap();
        let background = boxes
            .layers
            .iter()
            .find(|layer| layer.own == [0, 0, 720, 480])
            .unwrap()
            .id;
        let at = |window: &crate::ui_test::Window, x: u16, y: u16| {
            window.on_menu_canvas(Rect { x, y, w: 1, h: 1 }).min
        };
        let right = window
            .on_menu_canvas(Rect {
                x: 0,
                y: 0,
                w: 720,
                h: 480,
            })
            .max
            .x
            + 30.0;

        // From the ground on the right into the added button, held: the button, and the background under it.
        let from = egui::pos2(right, at(&window, 0, 410).y);
        let to = at(&window, 200, 420);
        let _ = window.pass(vec![egui::Event::PointerMoved(from), primary(from, true)]);
        let _ = window.pass(vec![egui::Event::PointerMoved(to)]);
        let _ = window.pass(vec![]);
        assert!(window.app.marquee.is_some(), "a marquee from the ground");
        assert_eq!(window.app.selected_buttons, [added], "chosen while dragged");
        assert!(
            window.app.selected_psd_layers.contains(&background),
            "{:?}",
            window.app.selected_psd_layers
        );
        let _ = window.pass(vec![primary(to, false)]);
        let _ = window.settle();
        assert_eq!(window.app.selected_buttons, [added]);
        let layers = window.app.selected_psd_layers.clone();

        // With Shift over it again: the button off, and the layers it touched with it.
        let _ = window.drag_with_keys(from, to, egui::Modifiers::SHIFT);
        assert!(
            window.app.selected_buttons.is_empty(),
            "{:?}",
            window.app.selected_buttons
        );
        assert!(
            window.app.selected_psd_layers.is_empty(),
            "{:?} after {layers:?}",
            window.app.selected_psd_layers
        );
        // And on.
        let _ = window.drag_with_keys(from, to, egui::Modifiers::SHIFT);
        assert_eq!(window.app.selected_buttons, [added]);
        assert_eq!(window.app.selected_psd_layers, layers);
    }

    /// M6.1485 (docs/encore-behavior.md 9.124): on a menu not made from a PSD, the direct selection tool's marquee from
    /// the viewer's ground chooses the buttons it touches (Encore's chooses their sets' layers and them), and with Shift
    /// turns each it touches on or off.
    #[test]
    fn the_direct_selection_tools_marquee_chooses_buttons_on_another_menu() {
        #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
        use crate::app::Selection;
        use crate::menu_text::Tool;
        use disccraft_project::{MenuId, Rect};
        use serde_json::json;

        let mut window = crate::ui_test::Window::new();
        let made = window.run("menu.create", json!({ "name": "Plain" }));
        let menu = MenuId(made["menu"].as_u64().unwrap());
        let _ = window.run("menu.clearGuides", json!({ "menu": menu.0 }));
        for (label, y) in [("One", 100), ("Two", 300)] {
            let _ = window.run(
                "menu.addButton",
                json!({ "menu": menu.0, "label": label, "rect": { "x": 100, "y": y, "w": 100, "h": 40 } }),
            );
        }
        window.app.select(Selection::Menu(menu));
        window.app.show_panel(crate::workspace::Panel::MenuViewer);
        window.app.menu_zoom = crate::monitor::MonitorZoom::Percent(25);
        let _ = window.settle();
        window.app.tool = Tool::DirectSelection;
        let buttons = window
            .app
            .session
            .project
            .menu(menu)
            .unwrap()
            .buttons
            .clone();
        let index = |label: &str| {
            buttons
                .iter()
                .position(|button| button.label == label)
                .unwrap()
        };
        let (one, two) = (index("One"), index("Two"));
        let at = |window: &crate::ui_test::Window, x: u16, y: u16| {
            window.on_menu_canvas(Rect { x, y, w: 1, h: 1 }).min
        };
        // (The viewer's ground beside the menu, on its right.)
        let right = at(&window, 719, 0).x + 30.0;

        // Over One: One, as it goes.
        let from = egui::pos2(right, at(&window, 0, 110).y);
        let to = at(&window, 150, 120);
        let _ = window.pass(vec![egui::Event::PointerMoved(from), primary(from, true)]);
        let _ = window.pass(vec![egui::Event::PointerMoved(to)]);
        let _ = window.pass(vec![]);
        assert!(window.app.marquee.is_some());
        assert_eq!(window.app.selected_buttons, [one]);
        let _ = window.pass(vec![primary(to, false)]);
        let _ = window.settle();
        assert_eq!(window.app.selected_buttons, [one]);

        // With Shift over both: One off, Two on.
        let _ = window.drag_with_keys(from, at(&window, 150, 320), egui::Modifiers::SHIFT);
        assert_eq!(window.app.selected_buttons, [two]);
        // Without Shift over One: One alone.
        let _ = window.drag(from, to);
        assert_eq!(window.app.selected_buttons, [one]);
        assert!(window.app.selected_psd_layers.is_empty());
    }

    /// The middle of `menu`'s text `index`, in the frame.
    fn text_middle(
        window: &crate::ui_test::Window,
        menu: disccraft_project::MenuId,
        index: usize,
    ) -> (u16, u16) {
        #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
        let menu = window.app.session.project.menu(menu).unwrap();
        let rect = disccraft_menu::text_bounds(menu, &menu.texts[index]);
        (rect.x + rect.w / 2, rect.y + rect.h / 2)
    }

    /// What is chosen on the menu: its PSD's layers (in order of their ids), its buttons, texts and images.
    type Chosen = (Vec<u32>, Vec<usize>, Vec<usize>, Vec<usize>);

    /// [`Chosen`] now.
    fn chosen(window: &crate::ui_test::Window) -> Chosen {
        let mut layers = window.app.selected_psd_layers.clone();
        layers.sort_unstable();
        (
            layers,
            window.app.selected_buttons.clone(),
            window.app.selected_texts.clone(),
            window.app.selected_graphics.clone(),
        )
    }

    /// [`Chosen`] of the layers `layers` (any order), and the buttons, texts and images given.
    fn choice(
        mut layers: Vec<u32>,
        buttons: &[usize],
        texts: &[usize],
        images: &[usize],
    ) -> Chosen {
        layers.sort_unstable();
        (layers, buttons.to_vec(), texts.to_vec(), images.to_vec())
    }

    /// Whether Properties shows Encore's Mixed Selection (the Menu Viewer in front again after).
    fn mixed_in_properties(window: &mut crate::ui_test::Window) -> bool {
        window.app.show_panel(crate::workspace::Panel::Properties);
        let _ = window.settle();
        use crate::i18n::tl;
        let mixed = window.shows(tl!("Mixed Selection"))
            && window.shows(tl!("Objects of different types are selected"));
        window.app.show_panel(crate::workspace::Panel::MenuViewer);
        let _ = window.settle();
        mixed
    }

    /// A window with the menu imported from [`crate::sweep_tests::write_menu_psd`]'s PSD in its Menu Viewer at 25 %,
    /// the direct selection tool chosen, after `before` (run on the menu first), and the PSD's layer boxes.
    fn psd_menu_window(
        dir: &disccraft_test_support::TempDir,
        before: impl FnOnce(&mut crate::ui_test::Window, disccraft_project::MenuId),
    ) -> (
        crate::ui_test::Window,
        disccraft_project::MenuId,
        std::sync::Arc<super::LayerBoxes>,
    ) {
        #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
        let psd = crate::sweep_tests::write_menu_psd(dir);
        let mut window = crate::ui_test::Window::new();
        let imported = window.run(
            "menu.import",
            serde_json::json!({ "path": psd.to_string_lossy() }),
        );
        let menu = disccraft_project::MenuId(imported["menu"].as_u64().unwrap());
        before(&mut window, menu);
        window.app.select(crate::app::Selection::Menu(menu));
        window.app.show_panel(crate::workspace::Panel::MenuViewer);
        window.app.menu_zoom = crate::monitor::MonitorZoom::Percent(25);
        let _ = window.settle();
        window.app.tool = crate::menu_text::Tool::DirectSelection;
        let shown = window.app.session.project.menu(menu).unwrap().clone();
        let boxes = super::layer_boxes(&window.app.session.project, &shown).unwrap();
        (window, menu, boxes)
    }

    /// The id of the layer of `boxes` whose own box is `own`.
    fn layer_with(boxes: &super::LayerBoxes, own: [i64; 4]) -> u32 {
        #![allow(clippy::unwrap_used)]
        boxes
            .layers
            .iter()
            .find(|layer| layer.own == own)
            .unwrap()
            .id
    }

    /// The screen point of the menu's frame pixel (`x`, `y`).
    fn on_frame(window: &crate::ui_test::Window, x: u16, y: u16) -> egui::Pos2 {
        window
            .on_menu_canvas(disccraft_project::Rect { x, y, w: 1, h: 1 })
            .min
    }

    /// M6.1496 (docs/encore-behavior.md 9.126): on a PSD's menu, the direct selection tool's marquee chooses the texts
    /// and images added in DiscCraft it touches too (Encore's chooses every layer it touches, its texts too), Shift
    /// turns each on or off, and a Shift-click turns a text on or off keeping the layers and buttons, and adds a layer
    /// keeping the texts and images. A button with them is a Mixed Selection in Properties, as Encore's.
    #[test]
    fn the_direct_selection_tools_marquee_chooses_texts_and_images_added_to_a_psds_menu() {
        #![allow(clippy::unwrap_used)]
        use serde_json::json;

        let dir = disccraft_test_support::TempDir::new("psd-direct-marquee-texts").unwrap();
        let (mut window, menu, boxes) = psd_menu_window(&dir, |window, menu| {
            let _ = window.run(
                "menu.addText",
                json!({ "menu": menu.0, "text": "TX", "x": 100, "y": 100 }),
            );
            let _ = window.run(
                "menu.addShape",
                json!({ "menu": menu.0, "shape": "rectangle", "color": "#3080ff", "x": 300, "y": 150, "w": 80, "h": 60 }),
            );
        });
        let background = layer_with(&boxes, [0, 0, 720, 480]);
        let play_art = layer_with(&boxes, [80, 320, 160, 40]);
        let play = window
            .app
            .session
            .project
            .menu(menu)
            .unwrap()
            .buttons
            .iter()
            .position(|button| button.name == "Play")
            .unwrap();
        let right = on_frame(&window, 719, 0).x + 30.0;
        let (text_x, text_y) = text_middle(&window, menu, 0);
        assert!(
            text_y > 90 && text_y < 150,
            "the text clears the star: {text_y}"
        );

        // From the ground on the right to the text's middle: the text, and the background under it, as it goes; no
        // button. (A text and a layer in no set: Encore's sheet is the menu's.)
        let over_text = (
            egui::pos2(right, on_frame(&window, 0, text_y).y),
            on_frame(&window, text_x, text_y + 2),
        );
        let _ = window.pass(vec![
            egui::Event::PointerMoved(over_text.0),
            primary(over_text.0, true),
        ]);
        let _ = window.pass(vec![egui::Event::PointerMoved(over_text.1)]);
        let _ = window.pass(vec![]);
        assert!(window.app.marquee.is_some(), "a marquee from the ground");
        assert_eq!(
            chosen(&window),
            choice(vec![background], &[], &[0], &[]),
            "while dragged"
        );
        let _ = window.pass(vec![primary(over_text.1, false)]);
        let _ = window.settle();
        assert_eq!(chosen(&window), choice(vec![background], &[], &[0], &[]));
        assert!(!mixed_in_properties(&mut window));

        // With Shift over the shape: the shape on, the background off, the text kept.
        let over_shape = (
            egui::pos2(right, on_frame(&window, 0, 180).y),
            on_frame(&window, 340, 182),
        );
        let _ = window.drag_with_keys(over_shape.0, over_shape.1, egui::Modifiers::SHIFT);
        assert_eq!(chosen(&window), choice(vec![], &[], &[0], &[0]));

        // A Shift-click on Play's art: the layer and its button, with the text and the shape: a Mixed Selection.
        let _ = window.click_with_keys(on_frame(&window, 150, 335), egui::Modifiers::SHIFT);
        assert_eq!(chosen(&window), choice(vec![play_art], &[play], &[0], &[0]));
        assert!(mixed_in_properties(&mut window));

        // A Shift-click on the text: the text off, the rest kept.
        let _ = window.click_with_keys(on_frame(&window, text_x, text_y), egui::Modifiers::SHIFT);
        assert_eq!(chosen(&window), choice(vec![play_art], &[play], &[], &[0]));

        // With Shift over the text again: the text and the background on, Play and the shape kept.
        let _ = window.drag_with_keys(over_text.0, over_text.1, egui::Modifiers::SHIFT);
        assert_eq!(
            chosen(&window),
            choice(vec![play_art, background], &[play], &[0], &[0])
        );

        // A press on the ground alone: nothing.
        let _ = window.click_at(
            egui::pos2(right, on_frame(&window, 0, 450).y),
            egui::PointerButton::Primary,
        );
        assert_eq!(chosen(&window), choice(vec![], &[], &[], &[]));
    }

    /// M6.1496 (9.126): a button chosen with a layer in no set of a PSD's menu (as Encore's text) is a Mixed Selection
    /// in Properties, not the button's sheet.
    #[test]
    fn a_button_chosen_with_a_layer_in_no_set_is_a_mixed_selection() {
        #![allow(clippy::unwrap_used)]
        let dir = disccraft_test_support::TempDir::new("psd-direct-mixed").unwrap();
        let (mut window, _, boxes) = psd_menu_window(&dir, |_, _| {});
        let background = layer_with(&boxes, [0, 0, 720, 480]);
        let play_art = layer_with(&boxes, [80, 320, 160, 40]);
        let right = on_frame(&window, 719, 0).x + 30.0;

        // The background alone (from the ground below the buttons), then Play's art with Shift.
        let _ = window.drag(
            egui::pos2(right, on_frame(&window, 0, 450).y),
            on_frame(&window, 600, 455),
        );
        assert_eq!(window.app.selected_psd_layers, [background]);
        assert!(window.app.selected_buttons.is_empty());
        assert!(!mixed_in_properties(&mut window));
        let _ = window.click_with_keys(on_frame(&window, 150, 335), egui::Modifiers::SHIFT);
        assert_eq!(window.app.selected_psd_layers, [background, play_art]);
        assert_eq!(window.app.selected_buttons.len(), 1);
        assert!(mixed_in_properties(&mut window));
        // Play's art alone (after a click on the ground: a click on a chosen layer keeps the layers): its button's sheet.
        let _ = window.click_at(
            egui::pos2(right, on_frame(&window, 0, 450).y),
            egui::PointerButton::Primary,
        );
        let _ = window.click_at(on_frame(&window, 150, 335), egui::PointerButton::Primary);
        assert_eq!(window.app.selected_psd_layers, [play_art]);
        assert!(!mixed_in_properties(&mut window));
    }

    /// M6.1496 (9.126): on a menu not made from a PSD, the direct selection tool's marquee chooses the texts and images
    /// it touches with the buttons, Shift turns each on or off, and a Shift-click turns a text, an image or a button on
    /// or off keeping the rest. A text chosen alone is the text that the text's commands take.
    #[test]
    fn the_direct_selection_tools_marquee_chooses_texts_and_images_on_another_menu() {
        #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
        use crate::app::Selection;
        use disccraft_project::MenuId;
        use serde_json::json;

        let mut window = crate::ui_test::Window::new();
        let made = window.run("menu.create", json!({ "name": "Plain" }));
        let menu = MenuId(made["menu"].as_u64().unwrap());
        let _ = window.run("menu.clearGuides", json!({ "menu": menu.0 }));
        for (label, y) in [("One", 100), ("Two", 300)] {
            let _ = window.run(
                "menu.addButton",
                json!({ "menu": menu.0, "label": label, "rect": { "x": 100, "y": y, "w": 100, "h": 40 } }),
            );
        }
        let _ = window.run(
            "menu.addText",
            json!({ "menu": menu.0, "text": "TX", "x": 400, "y": 100 }),
        );
        let _ = window.run(
            "menu.addShape",
            json!({ "menu": menu.0, "shape": "rectangle", "color": "#3080ff", "x": 400, "y": 300, "w": 80, "h": 60 }),
        );
        window.app.select(Selection::Menu(menu));
        window.app.show_panel(crate::workspace::Panel::MenuViewer);
        window.app.menu_zoom = crate::monitor::MonitorZoom::Percent(25);
        let _ = window.settle();
        window.app.tool = crate::menu_text::Tool::DirectSelection;
        let index = |window: &crate::ui_test::Window, label: &str| {
            window
                .app
                .session
                .project
                .menu(menu)
                .unwrap()
                .buttons
                .iter()
                .position(|button| button.label == label)
                .unwrap()
        };
        let (one, two) = (index(&window, "One"), index(&window, "Two"));
        let right = on_frame(&window, 719, 0).x + 30.0;
        let (text_x, text_y) = text_middle(&window, menu, 0);
        assert!(text_y > 100 && text_y < 140, "{text_y}");

        // Over One and the text: both, a Mixed Selection.
        let from = egui::pos2(right, on_frame(&window, 0, 110).y);
        let _ = window.drag(from, on_frame(&window, 150, 120));
        assert_eq!(chosen(&window), choice(vec![], &[one], &[0], &[]));
        assert!(mixed_in_properties(&mut window));
        // With Shift over Two and the shape: both on.
        let _ = window.drag_with_keys(
            egui::pos2(right, on_frame(&window, 0, 330).y),
            on_frame(&window, 150, 332),
            egui::Modifiers::SHIFT,
        );
        assert_eq!(chosen(&window), choice(vec![], &[one, two], &[0], &[0]));
        // Shift-clicks: the text off, One off, the shape off, Two off, the rest kept each time.
        let shift_click = |window: &mut crate::ui_test::Window, x: u16, y: u16| {
            let at = on_frame(window, x, y);
            let _ = window.click_with_keys(at, egui::Modifiers::SHIFT);
        };
        shift_click(&mut window, text_x, text_y);
        assert_eq!(chosen(&window), choice(vec![], &[one, two], &[], &[0]));
        shift_click(&mut window, 150, 120);
        assert_eq!(chosen(&window), choice(vec![], &[two], &[], &[0]));
        shift_click(&mut window, 440, 330);
        assert_eq!(chosen(&window), choice(vec![], &[two], &[], &[]));
        shift_click(&mut window, 150, 320);
        assert_eq!(chosen(&window), choice(vec![], &[], &[], &[]));
        // The text alone, by the marquee: the one its commands take, with its own sheet.
        let _ = window.drag(from, on_frame(&window, text_x, text_y));
        assert_eq!(chosen(&window), choice(vec![], &[], &[0], &[]));
        assert_eq!(window.app.selected_menu_text(menu), Some(0));
        assert!(!mixed_in_properties(&mut window));
    }
}
