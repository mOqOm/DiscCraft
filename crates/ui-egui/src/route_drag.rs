//! The button routes in the menu viewer, drawn as Encore draws them: a cross on every button with its number in
//! the middle and, on each arrow, the number of the button that arrow key moves to (0: nowhere). The selected
//! buttons' crosses are green. With "Automatically Route Buttons" off, an arrow of the cross is dragged onto the
//! button it should go to.

use crate::app::{DiscCraftApp, Selection};
use crate::menu_editor::to_canvas;
use disccraft_project::{Menu, MenuId};
use egui::{Pos2, Ui};
use serde_json::json;

/// The size of a route's arrows.
const ROUTE_TEXT: f32 = 10.0;
/// The size of a button's number.
const ROUTE_NUMBER_TEXT: f32 = 11.0;

/// A route being dragged from a button's edge handle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RouteDrag {
    pub(crate) menu: MenuId,
    /// The button the route leaves.
    pub(crate) button: usize,
    /// 0 up, 1 down, 2 left, 3 right.
    pub(crate) direction: usize,
    /// Where the pointer is now (canvas).
    pub(crate) now: Pos2,
}

/// The parameter name of a direction.
pub(crate) fn direction_name(direction: usize) -> &'static str {
    match direction {
        0 => "up",
        1 => "down",
        2 => "left",
        _ => "right",
    }
}

/// The button a route dragged to where the pointer is now goes to: the one under it other than its own.
fn route_target(
    menu: &Menu,
    frame: (u16, u16),
    canvas: egui::Rect,
    drag: &RouteDrag,
) -> Option<usize> {
    menu.buttons
        .iter()
        .enumerate()
        .find(|(index, button)| {
            *index != drag.button && to_canvas(button.rect, frame, canvas).contains(drag.now)
        })
        .map(|(index, _)| index)
}

/// M6.1305: lights the button at `rect` a route dragged over it would go to, as Encore CS6 does (measured on a screen
/// recording of it, docs/encore-behavior.md 9.73): the whole of the button's rectangle, its cross too, half covered with a
/// light grey (133), so that every colour goes halfway to it (black to 67, white to 194).
fn light_target(painter: &egui::Painter, rect: egui::Rect) {
    let _ = painter.rect_filled(rect, 0.0, TARGET_LIGHT);
}

/// The grey Encore lights a route's target with ([`light_target`]): 133 at half (M6.1311: also a button a pick whip
/// links to, [`crate::pickwhip::mark_button`]).
pub(crate) const TARGET_LIGHT: egui::Color32 = crate::theme::rgba_premultiplied(67, 67, 67, 128);

/// The side of one cell of a route cross (screen points; the cross keeps its size when the viewer zooms).
const CELL: f32 = 15.0;

/// The arrow of `direction` (0 up, 1 down, 2 left, 3 right) of the route cross on a button drawn at `rect`.
pub(crate) fn route_handle(rect: egui::Rect, direction: usize) -> egui::Rect {
    let offset = match direction {
        0 => egui::vec2(0.0, -CELL),
        1 => egui::vec2(0.0, CELL),
        2 => egui::vec2(-CELL, 0.0),
        _ => egui::vec2(CELL, 0.0),
    };
    egui::Rect::from_center_size(rect.center() + offset, egui::vec2(CELL, CELL))
}

/// The outline of an arrow cell: a square with its outer side drawn to a point.
fn arrow_shape(cell: egui::Rect, direction: usize) -> Vec<Pos2> {
    let tip = CELL * 0.35;
    match direction {
        0 => vec![
            cell.left_bottom(),
            cell.left_top() + egui::vec2(0.0, tip),
            cell.center_top(),
            cell.right_top() + egui::vec2(0.0, tip),
            cell.right_bottom(),
        ],
        1 => vec![
            cell.left_top(),
            cell.right_top(),
            cell.right_bottom() - egui::vec2(0.0, tip),
            cell.center_bottom(),
            cell.left_bottom() - egui::vec2(0.0, tip),
        ],
        2 => vec![
            cell.right_top(),
            cell.right_bottom(),
            cell.left_bottom() + egui::vec2(tip, 0.0),
            cell.left_center(),
            cell.left_top() + egui::vec2(tip, 0.0),
        ],
        _ => vec![
            cell.left_top(),
            cell.right_top() - egui::vec2(tip, 0.0),
            cell.right_center(),
            cell.right_bottom() - egui::vec2(tip, 0.0),
            cell.left_bottom(),
        ],
    }
}

impl DiscCraftApp {
    /// Whether the viewer shows route handles for `menu`: routes are shown and not routed automatically.
    pub(crate) fn route_handles_shown(&self, menu: &Menu) -> bool {
        self.show_routing && !menu.auto_route
    }

    /// Draws the route cross of every button (Encore's Show Button Routing).
    pub(crate) fn draw_route_crosses(
        &self,
        ui: &Ui,
        menu: &Menu,
        frame: (u16, u16),
        canvas: egui::Rect,
    ) {
        let routes = disccraft_menu::button_routes(menu, &self.session.project.settings.routing);
        let painter = ui.painter();
        let white = crate::theme::ON_CONTENT;
        let font = egui::FontId::proportional(ROUTE_TEXT);
        let bold = egui::FontId::proportional(ROUTE_NUMBER_TEXT);
        for (index, (button, route)) in menu.buttons.iter().zip(routes).enumerate() {
            let rect = to_canvas(button.rect, frame, canvas);
            let fill = if self.selection == Selection::Menu(menu.id) && self.button_selected(index)
            {
                crate::theme::rgb(0, 150, 60)
            } else {
                crate::theme::EDGE_ON_CONTENT
            };
            let stroke = egui::Stroke::new(crate::theme::HAIRLINE, white);
            let targets = [route.0, route.1, route.2, route.3];
            for (direction, target) in targets.iter().enumerate() {
                let cell = route_handle(rect, direction);
                painter.add(egui::Shape::convex_polygon(
                    arrow_shape(cell, direction),
                    fill,
                    stroke,
                ));
                let _ = painter.text(
                    cell.center(),
                    egui::Align2::CENTER_CENTER,
                    target.to_string(),
                    font.clone(),
                    white,
                );
            }
            let middle = egui::Rect::from_center_size(rect.center(), egui::vec2(CELL, CELL));
            painter.rect_filled(middle, 0.0, fill);
            painter.rect_stroke(middle, 0.0, stroke, egui::StrokeKind::Inside);
            let _ = painter.text(
                middle.center(),
                egui::Align2::CENTER_CENTER,
                index.saturating_add(1).to_string(),
                bold.clone(),
                white,
            );
        }
    }

    /// Draws the route being dragged (when routes are set by hand), and lights the button it would go to as Encore does
    /// while the route is over it (M6.538; M6.1305: Encore's look, [`light_target`], in place of the pick whip's gold
    /// mark).
    pub(crate) fn draw_route_handles(
        &self,
        ui: &Ui,
        menu: &Menu,
        frame: (u16, u16),
        canvas: egui::Rect,
    ) {
        if !self.route_handles_shown(menu) {
            return;
        }
        let painter = ui.painter();
        let color = crate::theme::GUIDE_ACCENT.get();
        if let Some(drag) = self.route_drag.filter(|drag| drag.menu == menu.id)
            && let Some(button) = menu.buttons.get(drag.button)
        {
            if let Some(target) =
                route_target(menu, frame, canvas, &drag).and_then(|index| menu.buttons.get(index))
            {
                light_target(painter, to_canvas(target.rect, frame, canvas));
            }
            let from = route_handle(to_canvas(button.rect, frame, canvas), drag.direction).center();
            painter.line_segment(
                [from, drag.now],
                egui::Stroke::new(crate::theme::THICK_LINE, color),
            );
        }
    }

    /// The route handle under `point`: (button, direction).
    pub(crate) fn hit_route_handle(
        &self,
        menu: &Menu,
        frame: (u16, u16),
        canvas: egui::Rect,
        point: Pos2,
    ) -> Option<(usize, usize)> {
        if !self.route_handles_shown(menu) {
            return None;
        }
        menu.buttons.iter().enumerate().find_map(|(index, button)| {
            let rect = to_canvas(button.rect, frame, canvas);
            (0..4)
                .find(|direction| route_handle(rect, *direction).expand(2.0).contains(point))
                .map(|direction| (index, direction))
        })
    }

    /// Starts dragging a route from a handle (a click alone does nothing).
    pub(crate) fn press_route_handle(
        &mut self,
        menu: &Menu,
        button: usize,
        direction: usize,
        point: Pos2,
        released: bool,
    ) {
        self.select_only_button(menu.id, button);
        if released {
            return;
        }
        self.route_drag = Some(RouteDrag {
            menu: menu.id,
            button,
            direction,
            now: point,
        });
    }

    /// Follows a route drag; on release, the route goes to the button under the pointer (or nowhere when
    /// released on empty canvas).
    pub(crate) fn continue_route_drag(
        &mut self,
        ui: &Ui,
        menu: &Menu,
        frame: (u16, u16),
        canvas: egui::Rect,
    ) {
        let Some(mut drag) = self.route_drag else {
            return;
        };
        if drag.menu != menu.id {
            self.route_drag = None;
            return;
        }
        if let Some(point) = ui.input(|i| i.pointer.interact_pos()) {
            drag.now = point;
        }
        if !ui.input(|i| i.pointer.any_released()) {
            self.route_drag = Some(drag);
            return;
        }
        self.route_drag = None;
        let target = route_target(menu, frame, canvas, &drag);
        let number = target.map_or(0, |index| index.saturating_add(1));
        let _ = self.run_command(
            "button.setRoutes",
            json!({ "menu": menu.id.0, "button": drag.button, direction_name(drag.direction): number }),
        );
        if self.selection != Selection::Menu(menu.id) {
            self.select_only_button(menu.id, drag.button);
        }
    }
}

#[cfg(test)]
mod drag_tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::{light_target, route_handle};
    use crate::app::Selection;
    use disccraft_project::MenuId;
    use serde_json::json;

    /// M6.620: with automatic routing off and the routes shown, the right arrow of a button's cross dragged onto
    /// another button routes the right key there; dragged onto nothing, nowhere (0).
    #[test]
    fn a_route_dragged_onto_a_button_goes_there_and_onto_nothing_nowhere() {
        let mut window = crate::ui_test::Window::new();
        let made = window.run("menu.create", json!({ "name": "Routes" }));
        let menu = MenuId(made["menu"].as_u64().unwrap());
        let mut add = |label: &str, x: i64| {
            let _ = window.run(
                "menu.addButton",
                json!({ "menu": menu.0, "label": label, "rect": { "x": x, "y": 200, "w": 160, "h": 40 } }),
            );
        };
        add("One", 80);
        add("Two", 420);
        let buttons = window
            .app
            .session
            .project
            .menu(menu)
            .unwrap()
            .buttons
            .clone();
        let one = buttons
            .iter()
            .position(|button| button.label == "One")
            .unwrap();
        let two = buttons
            .iter()
            .position(|button| button.label == "Two")
            .unwrap();
        let _ = window.run("menu.setAutoRoute", json!({ "menu": menu.0, "on": false }));
        window.app.show_routing = true;
        window.app.select(Selection::Menu(menu));
        window.app.show_panel(crate::workspace::Panel::MenuViewer);
        let _ = window.settle();
        let right = |window: &crate::ui_test::Window| {
            window.app.session.project.menu(menu).unwrap().buttons[one]
                .routes
                .map(|routes| routes[3])
        };

        let from = route_handle(window.on_menu_canvas(buttons[one].rect), 3).center();
        let onto = window.on_menu_canvas(buttons[two].rect).center();
        let _ = window.drag(from, onto);
        assert_eq!(right(&window), Some(u8::try_from(two + 1).unwrap()));

        let from = route_handle(window.on_menu_canvas(buttons[one].rect), 3).center();
        let nothing = window.on_menu_canvas(buttons[one].rect).center() + egui::vec2(0.0, 150.0);
        let _ = window.drag(from, nothing);
        assert_eq!(right(&window), Some(0));
    }

    /// M6.1305: the button a route is dragged over is lit as Encore CS6 lights it (its screen recording): its whole
    /// rectangle half covered with grey 133, so black shows as about 67 and white as about 194 (Encore: a colour `c`
    /// becomes 0.5 c + 66.5 in each channel). It had the pick whip's gold mark.
    #[test]
    fn a_routes_target_is_lit_as_encore_lights_it() {
        let ctx = egui::Context::default();
        let rect = egui::Rect::from_min_size(egui::pos2(40.0, 30.0), egui::vec2(120.0, 90.0));
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            light_target(ui.painter(), rect);
        });
        output.textures_delta.clear();
        let fills: Vec<egui::Color32> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(shape) if shape.rect == rect => Some(shape.fill),
                _ => None,
            })
            .collect();
        assert_eq!(fills.len(), 1, "{fills:?}");
        let fill = fills[0];
        // Over a channel `under`, premultiplied: the fill plus what it leaves of `under`.
        let over = |under: u8| {
            let left = f32::from(under) * (1.0 - f32::from(fill.a()) / 255.0);
            (f32::from(fill.r()) + left).round()
        };
        for (under, encore) in [(0_u8, 66.5_f32), (130, 131.5), (255, 194.0)] {
            assert!(
                (over(under) - encore).abs() <= 1.5,
                "{under}: {}",
                over(under)
            );
        }
        assert_eq!((fill.r(), fill.g()), (fill.g(), fill.b()), "grey");
    }
}
