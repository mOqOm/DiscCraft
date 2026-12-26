//! メニュービューアのガイド（Encore の 表示 ▸ ガイドを表示 / ガイドにスナップ / ガイドをロック / ガイドを消去 /
//! 新規ガイド…）。ガイドはメニューに保存され（`Menu::guides`）、ボタンのドラッグがガイドに吸い付く。
//! 選択ツールでガイドをつかんで動かせ（メニューの外のビューアの地でも）、ビューアの外へ出すと消える（M6.1469）。
//! ダイレクト選択ツールと移動ツールでもつかめる（M6.1476）。

use crate::app::{DiscCraftApp, Selection};
use crate::i18n::{tl, tlf};
use crate::menu_editor::canvas_scale;

use craft_ui::sections::DialogRole;
use disccraft_project::{Guide, GuideOrientation, MAX_GUIDE_PLACE, Menu, MenuId, Rect};
use egui::Ui;
use serde_json::json;

/// The room inside the orientation's frame.
const ORIENTATION_PADDING: egui::Margin = egui::Margin::symmetric(8, 4);

/// ガイドをつかめる距離（画面のピクセル）。M6.1469 (docs/encore-behavior.md 9.117): as in Encore, the line's pixel
/// and one either side, on the menu and on the viewer's ground (it was 4). M6.1476 (9.121): from the line's true
/// place (between the screen's pixels when zoomed), where Encore's grabs at 1.0 and not at 1.4 (it was 1.5).
const GRAB_PX: f32 = 1.2;
/// ボタンがガイドに吸い付く距離（キャンバス上のピクセル）。
const SNAP_PX: f32 = 6.0;

/// 「新規ガイド」ダイアログの状態。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GuideDialog {
    /// 追加先のメニュー。
    menu: MenuId,
    /// 水平ガイドか（そうでなければ垂直）。
    horizontal: bool,
    /// 位置（ピクセル）の入力。
    position: String,
}

/// ドラッグ中のガイド。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct GuideDrag {
    /// そのメニュー。
    pub(crate) menu: MenuId,
    /// `Menu::guides` の添字。
    pub(crate) index: usize,
    /// 今の位置（ディスク座標。負はメニューの上か左。離したときに確定する）。
    pub(crate) place: i32,
}

impl DiscCraftApp {
    /// ビューアに出ているメニュー（ガイドの操作の対象）。
    fn guide_menu(&self) -> Option<MenuId> {
        match self.selection {
            Selection::Menu(id) => Some(id),
            _ => None,
        }
    }

    /// 選択中のメニューにガイドがあるか（「ガイドを消去」が使えるか）。
    pub(crate) fn has_guides(&self) -> bool {
        self.guide_menu()
            .and_then(|id| self.session.project.menu(id))
            .is_some_and(|menu| !menu.guides.is_empty())
    }

    /// 「ガイドを消去」。
    pub(crate) fn clear_guides(&mut self) {
        if let Some(menu) = self.guide_menu()
            && self.has_guides()
        {
            let _ = self.run_command("menu.clearGuides", json!({"menu": menu.0}));
        }
    }

    /// 「新規ガイド…」のダイアログを開く。
    pub(crate) fn open_guide_dialog(&mut self) {
        if let Some(menu) = self.guide_menu() {
            self.guide_dialog = Some(GuideDialog {
                menu,
                horizontal: true,
                position: "0".to_owned(),
            });
        }
    }

    /// 「新規ガイド」ダイアログ（Encore と同じ: 方向のラジオボタン、位置のピクセル、OK / キャンセル）。
    pub(crate) fn guide_dialog_window(&mut self, ui: &mut Ui) {
        let Some(mut state) = self.guide_dialog.clone() else {
            return;
        };
        // M6.1469 (docs/encore-behavior.md 9.117): as Encore's, a position past the picture is taken, and one below 0
        // is 0.
        let limit = MAX_GUIDE_PLACE;
        let position = state
            .position
            .trim()
            .parse::<i64>()
            .ok()
            .map(|position| position.max(0))
            .and_then(|position| i32::try_from(position).ok())
            .filter(|position| *position <= limit);

        let mut submitted = false;
        let answer = crate::widgets::dialog("guide_dialog", tl!("New Guide"))
            .button_if(tl!("OK"), DialogRole::Accept, position.is_some())
            .button(tl!("Cancel"), DialogRole::Cancel)
            .show(ui, |ui| {
                ui.set_width(300.0);
                let _ = egui::Frame::group(ui.style())
                    .inner_margin(ORIENTATION_PADDING)
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.label(tl!("Orientation"));
                        if let Some(horizontal) = crate::widgets::radio_group(
                            ui,
                            tl!("Orientation"),
                            state.horizontal,
                            |ui| {
                                let _ = crate::widgets::radio(ui, true, tl!("Horizontal Guide"));
                                let _ = crate::widgets::radio(ui, false, tl!("Vertical Guide"));
                            },
                        ) {
                            state.horizontal = horizontal;
                        }
                    });
                ui.add_space(crate::theme::GAP);
                ui.horizontal(|ui| {
                    ui.label(tl!("Position:"));
                    let edit = crate::widgets::Text::singleline(&mut state.position)
                        .label(tl!("Position:"))
                        .desired_width(60.0)
                        .show(ui);
                    ui.label(tl!("pixels"));
                    submitted |= edit.submitted();
                });
                if position.is_none() {
                    ui.small(tlf!("0 to {max}", max = limit));
                }
            });
        // Enter in the field is the OK, while the position is one.
        let done = answer
            .accepted()
            .or((submitted && position.is_some()).then_some(true));

        match done {
            Some(true) => {
                self.guide_dialog = None;
                if let Some(position) = position {
                    let orientation = if state.horizontal {
                        "horizontal"
                    } else {
                        "vertical"
                    };
                    let _ = self.run_command(
                        "menu.addGuide",
                        json!({"menu": state.menu.0, "orientation": orientation, "position": position}),
                    );
                    self.show_guides = true;
                }
            }
            Some(false) => self.guide_dialog = None,
            None => self.guide_dialog = Some(state),
        }
    }

    /// ガイドの線を描く（ドラッグ中のものは今の位置）。M6.1305: Encore と同じく、ビューアの端まで、Encore と同じ色で
    /// （ロックしても変わらない）。
    pub(crate) fn draw_guides(&self, ui: &Ui, menu: &Menu, frame: (u16, u16), canvas: egui::Rect) {
        if !self.show_guides {
            return;
        }
        let scale = canvas_scale(frame, canvas);
        let stroke = egui::Stroke::new(crate::theme::HAIRLINE, crate::theme::GUIDE_LINE);
        // The viewer's part that shows (the menu's canvas scrolls inside it).
        let viewer = ui.clip_rect();
        for (index, guide) in menu.guides.iter().enumerate() {
            let place = match self.guide_drag {
                Some(drag) if drag.menu == menu.id && drag.index == index => drag.place,
                _ => guide.place(),
            };
            match guide.orientation {
                GuideOrientation::Horizontal => {
                    let y = canvas.min.y + place as f32 * scale.y;
                    ui.painter().hline(viewer.x_range(), y, stroke);
                }
                GuideOrientation::Vertical => {
                    let x = canvas.min.x + place as f32 * scale.x;
                    ui.painter().vline(x, viewer.y_range(), stroke);
                }
            }
        }
    }

    /// その位置でつかめるガイド（表示中でロックされていないとき）。M6.1469: as in Encore, anywhere in the viewer
    /// (`viewer`, the part of it that shows), on the menu or on the ground around it.
    pub(crate) fn hit_guide(
        &self,
        menu: &Menu,
        frame: (u16, u16),
        canvas: egui::Rect,
        viewer: egui::Rect,
        point: egui::Pos2,
    ) -> Option<(usize, Guide)> {
        if !self.show_guides || self.lock_guides || !viewer.contains(point) {
            return None;
        }
        let scale = canvas_scale(frame, canvas);
        menu.guides
            .iter()
            .enumerate()
            .filter_map(|(index, guide)| {
                let place = guide.place() as f32;
                let distance = match guide.orientation {
                    GuideOrientation::Horizontal => {
                        (canvas.min.y + place * scale.y - point.y).abs()
                    }
                    GuideOrientation::Vertical => (canvas.min.x + place * scale.x - point.x).abs(),
                };
                (distance <= GRAB_PX).then_some((index, *guide, distance))
            })
            .min_by(|a, b| a.2.total_cmp(&b.2))
            .map(|(index, guide, _)| (index, guide))
    }

    /// Start dragging the guide at `point`, if one can be grabbed there ([`Self::hit_guide`]; the press let go in the
    /// same pass, `released`, drags nothing): whether there was one. The menu's frame, its canvas on the screen and the part
    /// of the viewer that shows come together.
    pub(crate) fn grab_guide(
        &mut self,
        menu: &Menu,
        (frame, canvas, viewer): ((u16, u16), egui::Rect, egui::Rect),
        point: egui::Pos2,
        released: bool,
    ) -> bool {
        let Some((index, guide)) = self.hit_guide(menu, frame, canvas, viewer, point) else {
            return false;
        };
        if !released {
            self.guide_drag = Some(GuideDrag {
                menu: menu.id,
                index,
                place: guide.place(),
            });
        }
        true
    }

    /// ガイドのドラッグ中: 位置を追いかけ、離したら確定する。M6.1469 (docs/encore-behavior.md 9.117): as in Encore,
    /// dropped inside the viewer (`viewer`, the part of it that shows) the guide stays there, off the menu too; dropped
    /// outside it, the guide goes (it went once dropped off the menu).
    pub(crate) fn continue_guide_drag(
        &mut self,
        ui: &Ui,
        menu: &Menu,
        drag: GuideDrag,
        frame: (u16, u16),
        canvas: egui::Rect,
        viewer: egui::Rect,
    ) {
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let released = ui.input(|i| i.pointer.any_released());
        if drag.menu != menu.id {
            self.guide_drag = None;
            return;
        }
        let Some(guide) = menu.guides.get(drag.index).copied() else {
            self.guide_drag = None;
            return;
        };
        let mut drag = drag;
        if let Some(point) = pointer {
            drag.place = frame_place(point, guide.orientation, frame, canvas);
            if released {
                self.guide_drag = None;
                if !viewer.contains(point) {
                    let _ = self.run_command(
                        "menu.removeGuide",
                        json!({"menu": menu.id.0, "index": drag.index}),
                    );
                } else if drag.place != guide.place() {
                    let _ = self.run_command(
                        "menu.moveGuide",
                        json!({"menu": menu.id.0, "index": drag.index, "position": drag.place}),
                    );
                }
                return;
            }
        } else if released {
            self.guide_drag = None;
            return;
        }
        self.guide_drag = Some(drag);
    }

    /// ボタンをまとめて動かすときの移動量をガイドに吸い付ける（押したボタンの左右 / 上下の辺と中心で）。
    pub(crate) fn snap_move(
        &self,
        menu: &Menu,
        start: Rect,
        delta: (i32, i32),
        frame: (u16, u16),
        canvas: egui::Rect,
    ) -> (i32, i32) {
        if !self.snaps_to_guides(menu) {
            return delta;
        }
        let threshold = snap_threshold(frame, canvas);
        let x = i32::from(start.x).saturating_add(delta.0);
        let y = i32::from(start.y).saturating_add(delta.1);
        let w = i32::from(start.w);
        let h = i32::from(start.h);
        let dx = snap_delta(
            &[x, x.saturating_add(w), x.saturating_add(w / 2)],
            &guide_positions(menu, GuideOrientation::Vertical),
            threshold.0,
        );
        let dy = snap_delta(
            &[y, y.saturating_add(h), y.saturating_add(h / 2)],
            &guide_positions(menu, GuideOrientation::Horizontal),
            threshold.1,
        );
        (
            delta.0.saturating_add(dx.unwrap_or(0)),
            delta.1.saturating_add(dy.unwrap_or(0)),
        )
    }

    /// ボタンの大きさを変えるときの右辺と下辺をガイドに吸い付ける。
    pub(crate) fn snap_resize(
        &self,
        menu: &Menu,
        rect: Rect,
        frame: (u16, u16),
        canvas: egui::Rect,
    ) -> Rect {
        if !self.snaps_to_guides(menu) {
            return rect;
        }
        let threshold = snap_threshold(frame, canvas);
        let right = i32::from(rect.x).saturating_add(i32::from(rect.w));
        let bottom = i32::from(rect.y).saturating_add(i32::from(rect.h));
        let dw = snap_delta(
            &[right],
            &guide_positions(menu, GuideOrientation::Vertical),
            threshold.0,
        )
        .unwrap_or(0);
        let dh = snap_delta(
            &[bottom],
            &guide_positions(menu, GuideOrientation::Horizontal),
            threshold.1,
        )
        .unwrap_or(0);
        let min = i32::from(crate::menu_editor::MIN_SIDE);
        Rect {
            x: rect.x,
            y: rect.y,
            w: u16::try_from(i32::from(rect.w).saturating_add(dw).max(min)).unwrap_or(rect.w),
            h: u16::try_from(i32::from(rect.h).saturating_add(dh).max(min)).unwrap_or(rect.h),
        }
    }

    /// 吸い付きが効くか: 表示中のガイドがあり、「ガイドにスナップ」が入っているとき。
    fn snaps_to_guides(&self, menu: &Menu) -> bool {
        self.snap_to_guides && self.show_guides && !menu.guides.is_empty()
    }
}

/// M6.1469 (docs/encore-behavior.md 9.117): the part of the Menu Viewer that shows, the ground around the menu (`canvas`)
/// with it, less the strips its scroll bars take while they show (the menu is larger than the viewer that way). As in
/// Encore, a guide is grabbed there and the Selection Tool's marquee starts there too, off the menu; a guide dropped
/// outside it goes.
pub(crate) fn viewer_ground(ui: &Ui, canvas: egui::Rect) -> egui::Rect {
    let shown = ui.clip_rect();
    let scroll = &ui.spacing().scroll;
    let bar = scroll.bar_outer_margin + scroll.bar_width + scroll.bar_inner_margin;
    let mut ground = shown;
    if canvas.width() > shown.width() {
        ground.max.y -= bar;
    }
    if canvas.height() > shown.height() {
        ground.max.x -= bar;
    }
    ground.max = ground.max.max(ground.min);
    ground
}

/// Where a guide of `orientation` lies with its line at `point`: frame pixels from the picture's top or left edge
/// (negative above or left of it), the nearest, within [`MAX_GUIDE_PLACE`] either way.
fn frame_place(
    point: egui::Pos2,
    orientation: GuideOrientation,
    frame: (u16, u16),
    canvas: egui::Rect,
) -> i32 {
    let scale = canvas_scale(frame, canvas);
    let raw = match orientation {
        GuideOrientation::Horizontal => (point.y - canvas.min.y) / scale.y,
        GuideOrientation::Vertical => (point.x - canvas.min.x) / scale.x,
    };
    if raw.is_finite() {
        // `as` saturates; the clamp keeps it within the guides' reach.
        (raw.round() as i32).clamp(-MAX_GUIDE_PLACE, MAX_GUIDE_PLACE)
    } else {
        0
    }
}

/// 吸い付く距離をディスク座標で（横、縦）。
fn snap_threshold(frame: (u16, u16), canvas: egui::Rect) -> (i32, i32) {
    let scale = canvas_scale(frame, canvas);
    let to_frame = |scale: f32| -> i32 {
        if scale > 0.0 && scale.is_finite() {
            // Rounded up so one canvas pixel still snaps on a small canvas; `as` saturates.
            (SNAP_PX / scale).ceil().clamp(1.0, 64.0) as i32
        } else {
            1
        }
    };
    (to_frame(scale.x), to_frame(scale.y))
}

/// そのメニューのガイドの位置（向きで選ぶ）。
fn guide_positions(menu: &Menu, orientation: GuideOrientation) -> Vec<i32> {
    menu.guides
        .iter()
        .filter(|guide| guide.orientation == orientation)
        .map(Guide::place)
        .collect()
}

/// `edges` のどれかを `threshold` 以内のガイドへ動かす最小の移動量。届くガイドがなければ `None`。
fn snap_delta(edges: &[i32], guides: &[i32], threshold: i32) -> Option<i32> {
    edges
        .iter()
        .flat_map(|edge| guides.iter().map(move |guide| guide.saturating_sub(*edge)))
        .filter(|delta| delta.abs() <= threshold)
        .min_by_key(|delta| delta.abs())
}

#[cfg(test)]
mod tests {
    use super::{snap_delta, snap_threshold};

    /// M6.623: with the guides shown and Snap to Guides on, a button dragged with the move tool to a few pixels from
    /// a guide lands on it; with snapping off, where it was dragged.
    #[test]
    fn a_dragged_button_snaps_to_a_guide_when_snapping_is_on() {
        #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
        use crate::app::Selection;
        use crate::menu_text::Tool;
        use disccraft_project::MenuId;
        use serde_json::json;
        let mut window = crate::ui_test::Window::new();
        let made = window.run("menu.create", json!({ "name": "Guided" }));
        let menu = MenuId(made["menu"].as_u64().unwrap());
        let _ = window.run(
            "menu.addButton",
            json!({ "menu": menu.0, "label": "Snapped", "rect": { "x": 200, "y": 200, "w": 160, "h": 40 } }),
        );
        let index = window.app.session.project.menu(menu).unwrap().buttons.len() - 1;
        let _ = window.run(
            "menu.addGuide",
            json!({ "menu": menu.0, "orientation": "vertical", "position": 300 }),
        );
        window.app.select(Selection::Menu(menu));
        window.app.selected_buttons = vec![index];
        window.app.show_panel(crate::workspace::Panel::MenuViewer);
        window.app.tool = Tool::Move;
        window.app.show_guides = true;
        let x = |window: &crate::ui_test::Window| {
            window.app.session.project.menu(menu).unwrap().buttons[index]
                .rect
                .x
        };
        // Dragged to 297 (3 frame pixels short of the guide).
        let drag_by = |window: &mut crate::ui_test::Window, frame_dx: f32| {
            let _ = window.settle();
            let button = window.app.session.project.menu(menu).unwrap().buttons[index].rect;
            let on_screen = window.on_menu_canvas(button);
            let scale = on_screen.width() / f32::from(button.w);
            let from = on_screen.center();
            let _ = window.drag(from, from + egui::vec2(frame_dx * scale, 0.0));
        };

        window.app.snap_to_guides = false;
        drag_by(&mut window, 97.0);
        let unsnapped = x(&window);
        assert!((296..=298).contains(&unsnapped), "{unsnapped}");
        let _ = window.app.run_command_for("edit.undo", json!({}));
        assert_eq!(x(&window), 200);

        window.app.snap_to_guides = true;
        drag_by(&mut window, 97.0);
        assert_eq!(x(&window), 300, "on the guide");
    }

    /// M6.1305, as Encore draws them (docs/encore-behavior.md 9.73, measured in the VM): the guides are opaque
    /// (51, 255, 255), locked or not, and run to the edges of the viewer, past the menu.
    #[test]
    fn the_guides_are_encores_cyan_to_the_viewers_edges() {
        #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
        use disccraft_project::MenuId;
        use serde_json::json;
        let mut window = crate::ui_test::Window::new();
        let made = window.run("menu.create", json!({ "name": "Guided" }));
        let menu = MenuId(made["menu"].as_u64().unwrap());
        for (orientation, position) in [("vertical", 300), ("horizontal", 100)] {
            let _ = window.run(
                "menu.addGuide",
                json!({ "menu": menu.0, "orientation": orientation, "position": position }),
            );
        }
        let menu = window.app.session.project.menu(menu).unwrap().clone();
        window.app.show_guides = true;
        let viewer = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 700.0));
        let canvas = egui::Rect::from_min_size(egui::pos2(140.0, 110.0), egui::vec2(720.0, 480.0));
        for locked in [false, true] {
            window.app.lock_guides = locked;
            let ctx = egui::Context::default();
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.set_clip_rect(viewer);
                window.app.draw_guides(ui, &menu, (720, 480), canvas);
            });
            output.textures_delta.clear();
            let lines: Vec<[egui::Pos2; 2]> = output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::LineSegment { points, stroke } => {
                        assert_eq!(stroke.color.to_array(), [51, 255, 255, 255], "{locked}");
                        Some(*points)
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(lines.len(), menu.guides.len(), "{locked}");
            let across = |y: f32| {
                lines.iter().any(|[a, b]| {
                    a.y == y && b.y == y && a.x.min(b.x) <= 0.0 && a.x.max(b.x) >= 1000.0
                })
            };
            let down = |x: f32| {
                lines.iter().any(|[a, b]| {
                    a.x == x && b.x == x && a.y.min(b.y) <= 0.0 && a.y.max(b.y) >= 700.0
                })
            };
            assert!(across(210.0) && down(440.0), "{locked}: {lines:?}");
        }
    }

    /// A menu with no guides but `guides` (orientation, position), chosen in the Menu Viewer at 25 % with the Selection
    /// Tool and the guides shown, and where its whole picture is on the screen.
    fn guided_menu(
        window: &mut crate::ui_test::Window,
        guides: &[(&str, i64)],
    ) -> (disccraft_project::MenuId, egui::Rect) {
        #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
        use crate::app::Selection;
        use disccraft_project::MenuId;
        use serde_json::json;
        let made = window.run("menu.create", json!({ "name": "Guided" }));
        let menu = MenuId(made["menu"].as_u64().unwrap());
        let _ = window.run("menu.clearGuides", json!({ "menu": menu.0 }));
        for (orientation, position) in guides {
            let _ = window.run(
                "menu.addGuide",
                json!({ "menu": menu.0, "orientation": orientation, "position": position }),
            );
        }
        window.app.select(Selection::Menu(menu));
        window.app.show_panel(crate::workspace::Panel::MenuViewer);
        window.app.tool = crate::menu_text::Tool::Selection;
        window.app.show_guides = true;
        window.app.lock_guides = false;
        window.app.menu_zoom = crate::monitor::MonitorZoom::Percent(25);
        let _ = window.settle();
        let cached = window.app.menu_texture.as_ref().unwrap();
        let whole = disccraft_project::Rect {
            x: 0,
            y: 0,
            w: cached.width,
            h: cached.height,
        };
        let canvas = window.on_menu_canvas(whole);
        (menu, canvas)
    }

    /// M6.1469, as Encore does (docs/encore-behavior.md 9.117, measured in the VM): with the Selection Tool a guide is
    /// grabbed on its line, its pixel and one either side and not further, on the viewer's ground beside the menu too.
    /// Dropped on the ground below the menu it stays there, past the picture (it went before); dropped outside the
    /// viewer it goes. M6.1476 (9.121): 1.4 px from the line's true place is too far, as in Encore (it was 2.5 here:
    /// DiscCraft grabbed at 1.5).
    #[test]
    fn a_guide_is_grabbed_and_dropped_on_the_viewers_ground() {
        #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
        let mut window = crate::ui_test::Window::new();
        let (menu, canvas) = guided_menu(&mut window, &[("horizontal", 240)]);
        let guides = |window: &crate::ui_test::Window| {
            let menu = window.app.session.project.menu(menu).unwrap();
            menu.guides
                .iter()
                .map(|guide| guide.place())
                .collect::<Vec<_>>()
        };
        let frame_height = f32::from(window.app.menu_texture.as_ref().unwrap().height);
        let scale = canvas.height() / frame_height;
        let line = canvas.min.y + 240.0 * scale;
        let beside = canvas.max.x + 30.0;

        // Too far from the line, on the menu (it took 4 px there) and on the ground: a marquee, and the guide stays.
        let on_menu = canvas.center().x;
        let _ = window.drag(
            egui::pos2(on_menu, line + 1.4),
            egui::pos2(on_menu, line + 40.0),
        );
        assert_eq!(
            guides(&window),
            vec![240],
            "not grabbed 1.4 px off the line on the menu"
        );
        let _ = window.drag(
            egui::pos2(beside, line - 1.4),
            egui::pos2(beside, line + 40.0),
        );
        assert_eq!(
            guides(&window),
            vec![240],
            "not grabbed 1.4 px off the line"
        );

        // A pixel off the line on the ground: grabbed, and dropped below the menu.
        let below = canvas.max.y + 20.0;
        let _ = window.drag(egui::pos2(beside, line + 1.0), egui::pos2(beside, below));
        let dropped = guides(&window);
        let expected = ((below - canvas.min.y) / scale).round() as i32;
        assert_eq!(dropped.len(), 1, "it stays: {dropped:?}");
        assert!(dropped[0] > 480, "below the picture: {dropped:?}");
        assert!(
            (dropped[0] - expected).abs() <= 1,
            "{dropped:?} for {expected}"
        );

        // Grabbed there again (off the menu) and dropped outside the viewer, on the menu bar: it goes.
        let line = canvas.min.y + dropped[0] as f32 * scale;
        let _ = window.drag(egui::pos2(beside, line), egui::pos2(1.0, 1.0));
        assert!(guides(&window).is_empty(), "{:?}", guides(&window));
    }

    /// M6.1469, as Encore does (docs/encore-behavior.md 9.117): with the Selection Tool a drag from the viewer's ground
    /// beside the menu is a marquee that goes over a guide without moving it, and the buttons it touches are chosen
    /// while it is dragged, before it is let go.
    /// M6.1476, as Encore does (docs/encore-behavior.md 9.121): the Direct Selection and Move tools grab a guide too, on
    /// the menu and on the viewer's ground; the Text and Zoom tools do nothing on the ground, and the Move Tool nothing
    /// elsewhere on it (M6.1485, 9.124: the Direct Selection Tool draws a marquee there).
    #[test]
    fn the_direct_selection_and_move_tools_grab_a_guide() {
        #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
        use crate::menu_text::Tool;
        let mut window = crate::ui_test::Window::new();
        let (menu, canvas) = guided_menu(&mut window, &[("horizontal", 240)]);
        let place = |window: &crate::ui_test::Window| {
            window.app.session.project.menu(menu).unwrap().guides[0].place()
        };
        let frame_height = f32::from(window.app.menu_texture.as_ref().unwrap().height);
        let scale = canvas.height() / frame_height;
        let at = |place: i32| canvas.min.y + place as f32 * scale;
        let beside = canvas.max.x + 30.0;
        let on_menu = canvas.center().x;
        for tool in [Tool::DirectSelection, Tool::Move] {
            window.app.tool = tool;
            // The guide goes to where it is let go.
            let from = place(&window);
            let to = at(from) + 1.0 + 20.0 * scale;
            let _ = window.drag(egui::pos2(on_menu, at(from) + 1.0), egui::pos2(on_menu, to));
            let moved = place(&window);
            let expected = ((to - canvas.min.y) / scale).round() as i32;
            assert!(moved > from + 10, "{tool:?} on the menu: {from} to {moved}");
            assert!(
                (moved - expected).abs() <= 1,
                "{tool:?} on the menu: {from} to {moved} for {expected}"
            );
            let to = at(moved) - 1.0 - 10.0 * scale;
            let _ = window.drag(egui::pos2(beside, at(moved) - 1.0), egui::pos2(beside, to));
            let back = place(&window);
            let expected = ((to - canvas.min.y) / scale).round() as i32;
            assert!(
                back < moved - 5,
                "{tool:?} on the ground: {moved} to {back}"
            );
            assert!(
                (back - expected).abs() <= 1,
                "{tool:?} on the ground: {moved} to {back} for {expected}"
            );
            // Elsewhere on the ground the guide stays. M6.1485 (9.124): there the Direct Selection Tool draws a marquee
            // while held, as Encore's, and the Move Tool nothing.
            let (from, to) = (
                egui::pos2(beside, at(back) + 30.0),
                egui::pos2(beside, at(back) + 60.0),
            );
            let press = |at, pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            let _ = window.pass(vec![egui::Event::PointerMoved(from), press(from, true)]);
            let _ = window.pass(vec![egui::Event::PointerMoved(to)]);
            let _ = window.pass(vec![]);
            assert_eq!(
                window.app.marquee.is_some(),
                tool == Tool::DirectSelection,
                "{tool:?}"
            );
            let _ = window.pass(vec![press(to, false)]);
            let _ = window.settle();
            assert_eq!(place(&window), back, "{tool:?}");
            assert!(window.app.marquee.is_none(), "{tool:?}");
        }
        let texts = |window: &crate::ui_test::Window| {
            window.app.session.project.menu(menu).unwrap().texts.len()
        };
        let (now, written) = (place(&window), texts(&window));
        for tool in [Tool::Text, Tool::Zoom] {
            window.app.tool = tool;
            let _ = window.drag(
                egui::pos2(beside, at(now)),
                egui::pos2(beside, at(now) + 20.0),
            );
            assert_eq!(place(&window), now, "{tool:?}");
        }
        assert_eq!(texts(&window), written);
        assert_eq!(
            window.app.menu_zoom,
            crate::monitor::MonitorZoom::Percent(25)
        );
    }

    #[test]
    fn a_marquee_starts_on_the_viewers_ground_and_chooses_as_it_goes() {
        #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
        use serde_json::json;
        let mut window = crate::ui_test::Window::new();
        let (menu, _) = guided_menu(&mut window, &[("horizontal", 100)]);
        let _ = window.run(
            "menu.addButton",
            json!({ "menu": menu.0, "label": "Boxed", "rect": { "x": 560, "y": 200, "w": 100, "h": 40 } }),
        );
        let index = window.app.session.project.menu(menu).unwrap().buttons.len() - 1;
        let _ = window.settle();
        let whole = |window: &crate::ui_test::Window| {
            let cached = window.app.menu_texture.as_ref().unwrap();
            disccraft_project::Rect {
                x: 0,
                y: 0,
                w: cached.width,
                h: cached.height,
            }
        };
        let canvas = window.on_menu_canvas(whole(&window));
        let button = window.on_menu_canvas(disccraft_project::Rect {
            x: 560,
            y: 200,
            w: 100,
            h: 40,
        });
        let from = egui::pos2(canvas.max.x + 30.0, canvas.min.y + 2.0);
        let press = |at, pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let _ = window.pass(vec![egui::Event::PointerMoved(from), press(from, true)]);
        // Over the guide's line, short of the button.
        let short = egui::pos2(button.max.x + 10.0, button.min.y - 10.0);
        let _ = window.pass(vec![egui::Event::PointerMoved(short)]);
        let _ = window.pass(vec![]);
        assert!(window.app.marquee.is_some(), "a marquee from the ground");
        assert!(
            window.app.selected_buttons.is_empty(),
            "{:?}",
            window.app.selected_buttons
        );
        // Into the button, still held.
        let into = button.center();
        let _ = window.pass(vec![egui::Event::PointerMoved(into)]);
        let _ = window.pass(vec![]);
        assert!(window.app.marquee.is_some());
        assert_eq!(
            window.app.selected_buttons,
            vec![index],
            "chosen while dragged"
        );
        let _ = window.pass(vec![press(into, false)]);
        let _ = window.settle();
        assert!(window.app.marquee.is_none());
        assert_eq!(window.app.selected_buttons, vec![index]);
        let guides = &window.app.session.project.menu(menu).unwrap().guides;
        assert_eq!(
            guides.iter().map(|guide| guide.place()).collect::<Vec<_>>(),
            vec![100]
        );
    }

    /// M6.1489, as Encore does (docs/encore-behavior.md 9.125, measured in the VM): the menu lies in the middle of the
    /// Menu Viewer (at Fit along the way it does not fill), and the viewer is ground up to its edges. On every side of
    /// the menu there, a click chooses nothing, the Selection and Direct Selection tools' marquees start and choose the
    /// button they reach, and a guide's line is grabbed. Before, the menu lay at the viewer's top left, inside a margin
    /// that took no press: no ground left of it or above it, and at Fit hardly any at all.
    #[test]
    fn the_menu_lies_in_the_middle_of_the_viewer_with_ground_all_round() {
        #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
        use crate::menu_text::Tool;
        use crate::monitor::MonitorZoom;
        use serde_json::json;
        let boxed = disccraft_project::Rect {
            x: 300,
            y: 200,
            w: 120,
            h: 80,
        };
        let press = |at, pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        for (zoom, aspect) in [
            (MonitorZoom::Fit, "4:3"),
            (MonitorZoom::Fit, "16:9"),
            (MonitorZoom::Percent(25), "4:3"),
            (MonitorZoom::Percent(50), "16:9"),
            (MonitorZoom::Percent(100), "4:3"),
        ] {
            let mut window = crate::ui_test::Window::new();
            let (menu, _) = guided_menu(&mut window, &[("horizontal", 120), ("vertical", 180)]);
            let _ = window.run(
                "menu.addButton",
                json!({ "menu": menu.0, "label": "Boxed", "rect": { "x": boxed.x, "y": boxed.y, "w": boxed.w, "h": boxed.h } }),
            );
            let _ = window.run(
                "menu.setAspect",
                json!({ "menu": menu.0, "aspect": aspect }),
            );
            let index = window.app.session.project.menu(menu).unwrap().buttons.len() - 1;
            window.app.menu_zoom = zoom;
            let _ = window.settle();
            let cached = window.app.menu_texture.as_ref().unwrap();
            let frame = (f32::from(cached.width), f32::from(cached.height));
            let canvas = window.on_menu_canvas(disccraft_project::Rect {
                x: 0,
                y: 0,
                w: cached.width,
                h: cached.height,
            });
            let button = window.on_menu_canvas(boxed).center();
            let shown = window.menu_viewer_shown();
            let [left, right, top, bottom] = [
                canvas.min.x - shown.min.x,
                shown.max.x - canvas.max.x,
                canvas.min.y - shown.min.y,
                shown.max.y - canvas.max.y,
            ];
            let at = format!("{zoom:?} {aspect}: {canvas:?} in {shown:?}");
            assert!((left - right).abs() <= 1.0, "across, {at}");
            assert!((top - bottom).abs() <= 1.0, "down, {at}");
            if zoom == MonitorZoom::Fit {
                assert!(left.min(top) <= 2.0, "filled one way, {at}");
            } else {
                assert!(left.min(top) >= 10.0, "ground all round, {at}");
            }
            // In the middle of each side's ground, off the guides' lines and the button.
            let (low, right_of) = (
                canvas.min.y + canvas.height() * 0.85,
                canvas.min.x + canvas.width() * 0.85,
            );
            let sides = [
                ("left", left, egui::pos2(canvas.min.x - left / 2.0, low)),
                ("right", right, egui::pos2(canvas.max.x + right / 2.0, low)),
                ("above", top, egui::pos2(right_of, canvas.min.y - top / 2.0)),
                (
                    "below",
                    bottom,
                    egui::pos2(right_of, canvas.max.y + bottom / 2.0),
                ),
            ];
            let mut tried = 0;
            for (side, gap, ground) in sides {
                if gap < 6.0 {
                    continue;
                }
                tried += 1;
                let at = format!("{side} of the menu at {ground:?}, {at}");
                window.app.tool = Tool::Selection;
                window.app.select_only_button(menu, index);
                let _ = window.click_at(ground, egui::PointerButton::Primary);
                assert!(window.app.selected_buttons.is_empty(), "a click, {at}");
                for tool in [Tool::Selection, Tool::DirectSelection] {
                    window.app.tool = tool;
                    let _ =
                        window.pass(vec![egui::Event::PointerMoved(ground), press(ground, true)]);
                    let _ = window.pass(vec![egui::Event::PointerMoved(button)]);
                    let _ = window.pass(vec![]);
                    assert!(window.app.marquee.is_some(), "{tool:?}'s marquee, {at}");
                    assert_eq!(window.app.selected_buttons, vec![index], "{tool:?}, {at}");
                    let _ = window.pass(vec![press(button, false)]);
                    let _ = window.settle();
                    window.app.selected_buttons.clear();
                }
                // The guide whose line crosses this side's ground, grabbed on it and moved by 10 of the frame's pixels.
                window.app.tool = Tool::Selection;
                let (which, scale) = if side == "left" || side == "right" {
                    (0, canvas.height() / frame.1)
                } else {
                    (1, canvas.width() / frame.0)
                };
                let place = window.app.session.project.menu(menu).unwrap().guides[which].place();
                let line = place as f32 * scale;
                let (from, to) = if which == 0 {
                    let y = canvas.min.y + line;
                    (
                        egui::pos2(ground.x, y),
                        egui::pos2(ground.x, y + 10.0 * scale),
                    )
                } else {
                    let x = canvas.min.x + line;
                    (
                        egui::pos2(x, ground.y),
                        egui::pos2(x + 10.0 * scale, ground.y),
                    )
                };
                let _ = window.drag(from, to);
                let moved = window.app.session.project.menu(menu).unwrap().guides[which].place();
                assert!(
                    (moved - place - 10).abs() <= 1,
                    "the guide {place} to {moved}, {at}"
                );
            }
            // (At Fit a 4:3 menu may leave too little ground beside it to press in the middle of; a 16:9 one leaves
            // plenty above and below it.)
            let all = match (zoom, aspect) {
                (MonitorZoom::Fit, "16:9") => 2,
                (MonitorZoom::Fit, _) => 0,
                _ => 4,
            };
            assert!(tried >= all, "{tried} sides, {at}");
        }
    }

    /// M6.1469, as Encore's (docs/encore-behavior.md 9.117, measured in the VM): the Menu Viewer's marquee is a grey of
    /// 134 at half strength with a 2 px edge of a grey of 214 at half strength, its corners rounded by 4 px.
    #[test]
    fn the_marquee_is_encores() {
        let ctx = egui::Context::default();
        let area = egui::Rect::from_min_size(egui::pos2(10.0, 10.0), egui::vec2(100.0, 50.0));
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            crate::menu_editor::draw_marquee(ui.painter(), area);
        });
        output.textures_delta.clear();
        let rects: Vec<&egui::epaint::RectShape> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect) => Some(rect),
                _ => None,
            })
            .collect();
        assert_eq!(rects.len(), 1, "{rects:?}");
        let Some(rect) = rects.first() else {
            return;
        };
        assert_eq!(rect.rect, area);
        // Premultiplied: half of 134 and of 214.
        assert_eq!(rect.fill.to_array(), [67, 67, 67, 128]);
        assert_eq!(rect.stroke.color.to_array(), [107, 107, 107, 128]);
        assert_eq!(rect.stroke.width, 2.0);
        assert_eq!(rect.corner_radius, egui::CornerRadius::same(4));
    }

    /// M6.1469, as Encore's New Guide (docs/encore-behavior.md 9.117, measured in the VM): a position past the picture
    /// is taken (600 and 5000 on a 720 x 480 menu), and one below 0 is 0 (it took 0 to the frame's side before).
    #[test]
    fn a_new_guide_may_lie_past_the_picture() {
        #![allow(clippy::unwrap_used)]
        use egui::{Key, Modifiers};
        let mut window = crate::ui_test::Window::new();
        let (menu, _) = guided_menu(&mut window, &[]);
        for (typed, place) in [("600", 600), ("5000", 5000), ("-10", 0)] {
            window.app.open_guide_dialog();
            let _ = window.settle();
            let _ = window.press(Key::A, Modifiers::COMMAND);
            let _ = window.pass(vec![egui::Event::Text(typed.to_owned())]);
            let _ = window.press(Key::Enter, Modifiers::NONE);
            assert!(
                crate::widgets::dialog_shown(&window.ctx, "guide_dialog").is_none(),
                "{typed}"
            );
            let guides = &window.app.session.project.menu(menu).unwrap().guides;
            assert_eq!(
                guides.last().map(|guide| guide.place()),
                Some(place),
                "{typed}"
            );
        }
    }

    #[test]
    fn the_nearest_guide_within_reach_wins() {
        assert_eq!(snap_delta(&[100, 200], &[104, 196], 6), Some(4));
        assert_eq!(snap_delta(&[100, 200], &[104, 197], 6), Some(-3));
        assert_eq!(snap_delta(&[100], &[110], 6), None);
        assert_eq!(snap_delta(&[100], &[], 6), None);
        assert_eq!(snap_delta(&[], &[100], 6), None);
    }

    #[test]
    fn the_snap_distance_follows_the_zoom() {
        let frame = (720, 480);
        // Shown at half size, 6 canvas pixels are 12 frame pixels.
        let half = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(360.0, 240.0));
        assert_eq!(snap_threshold(frame, half), (12, 12));
        // Shown at double size, 3 frame pixels.
        let double = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1440.0, 960.0));
        assert_eq!(snap_threshold(frame, double), (3, 3));
        let empty = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::ZERO);
        assert_eq!(snap_threshold(frame, empty), (1, 1));
    }
}
