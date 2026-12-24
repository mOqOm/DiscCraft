//! Encore's Direct Selection tool on the layers of a menu's PSD (M6.1331, docs/encore-behavior.md 9.85): a press picks
//! the layer under the pointer, one at a time (Shift adds one or takes it away), with its row in the Layers panel and
//! the button over the set it is in; a drag moves the chosen layers, their eight handles scale them (Shift keeps their
//! shape, Alt scales them about their centres), the arrow keys move them a pixel of the PSD (Shift ten). The menu draws
//! them where they were put.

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
    fn find(&self, id: u32) -> Option<&disccraft_photo::PsdLayerBox> {
        self.layers.iter().find(|layer| layer.id == id)
    }
}

/// What [`layer_boxes`] keeps: the file (its size and time), the eyes and the places.
type BoxesKey = (
    std::path::PathBuf,
    u64,
    Option<std::time::SystemTime>,
    Vec<disccraft_photo::LayerEye>,
    Vec<disccraft_photo::LayerPlace>,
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
    let mut eyes: Vec<disccraft_photo::LayerEye> = menu
        .psd_layer_eyes
        .iter()
        .map(|eye| disccraft_photo::LayerEye {
            id: eye.layer,
            hidden: eye.hidden,
        })
        .collect();
    eyes.sort_by_key(|eye| eye.id);
    eyes.dedup_by_key(|eye| eye.id);
    let metadata = std::fs::metadata(path).ok();
    let key = (
        path.to_path_buf(),
        metadata.as_ref().map_or(0, std::fs::Metadata::len),
        metadata.and_then(|metadata| metadata.modified().ok()),
        eyes,
        disccraft_menu::layer_places(menu),
    );
    if let Ok(kept) = KEPT.lock()
        && let Some((_, boxes)) = kept.iter().find(|(known, _)| *known == key)
    {
        return Some(Arc::clone(boxes));
    }
    let canvas = disccraft_photo::picture_size(path).ok()?;
    let layers = disccraft_photo::psd_layer_boxes(path, &key.3, &key.4).ok()?;
    let boxes = Arc::new(LayerBoxes { canvas, layers });
    if let Ok(mut kept) = KEPT.lock() {
        kept.retain(|(known, _)| known.0 != key.0 || known.3 != key.3 || known.4 != key.4);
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

impl DiscCraftApp {
    /// The page of the menu's PSD `menu` is (0: the top level's buttons).
    fn psd_page_of(menu: &Menu) -> usize {
        menu.psd_page
            .filter(|page| *page != disccraft_project::NO_PSD_PAGE)
            .map_or(0, usize::from)
    }

    /// Whether the tool picks `layer` on `menu`'s page: it shows there, and is no layer of a set that went with its
    /// deleted button nor the bottom layer a motion video takes the place of.
    fn layer_pickable(menu: &Menu, layer: &disccraft_photo::PsdLayerBox) -> bool {
        layer.shown
            && layer
                .page
                .is_none_or(|page| page == Self::psd_page_of(menu))
            && !layer
                .set
                .is_some_and(|set| menu.psd_set_deleted(Some(set), ""))
            && !(layer.bottom && menu.background.without_bottom_layer())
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
        self.choose_psd_layers(menu, &boxes, picked);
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
    /// (Shift: ten), as Encore does; whether they took the keys.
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
                    if input.consume_key(held, key) {
                        dx += x * step;
                        dy += y * step;
                    }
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
            self.place_psd_layers(menu.id, &moved, false);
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
        let painter = ui.painter();
        let line = crate::theme::DROP_ACCENT.get();
        let fill = crate::theme::HANDLE_FILL.get();
        for id in chosen {
            let shown = dragged
                .and_then(|drag| drag.now.iter().find(|(known, _)| *known == id))
                .map(|(_, placed)| *placed)
                .or_else(|| boxes.find(id).map(|layer| layer.shown_box));
            let Some(shown) = shown else {
                continue;
            };
            let area = placing.to_screen(shown);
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
}
