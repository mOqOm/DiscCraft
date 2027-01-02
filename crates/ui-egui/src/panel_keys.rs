//! The keys of Encore's help that no menu shows and that belong to a panel (M6.1002): the slides of the Slideshow
//! Viewer, the rows of the Project panel, the workspaces. (The playhead's are in [`crate::monitor_controls`], the
//! preview window's in [`crate::project_preview`], the tools' in [`crate::menu_text`].) A panel's keys are its own
//! while it is the one last pressed, and nobody's while something is typed, a menu or list is open, or a dialog is.

use crate::app::{DiscCraftApp, Selection};
use crate::workspace::Panel;

use egui::{Context, Key, Modifiers, Rect};

/// The digit keys of the workspaces, in their order.
const DIGITS: [Key; 9] = [
    Key::Num1,
    Key::Num2,
    Key::Num3,
    Key::Num4,
    Key::Num5,
    Key::Num6,
    Key::Num7,
    Key::Num8,
    Key::Num9,
];

/// M6.1742: the most presses of one key a pass goes by ([`presses`]); more count as that many.
pub(crate) const MOST_PRESSES: usize = 32;

/// M6.1742: how many times `key` was pressed with `modifiers` (as egui matches them for
/// [`egui::InputState::consume_key`]) this pass, each press and each repeat of a key held down, all taken from the input
/// (at most [`MOST_PRESSES`]): presses made quickly one after another, which a busy window gets in one pass, go as far as
/// pressed one by one. (`consume_key` takes them all and says only that there was one: they went as far as one.)
pub(crate) fn presses(input: &mut egui::InputState, modifiers: Modifiers, key: Key) -> usize {
    input
        .count_and_consume_key(modifiers, key)
        .min(MOST_PRESSES)
}

/// A key that moves among slides or rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    First,
    Last,
    Before,
    After,
    Above,
    Below,
}

/// The steps of the Slideshow Viewer's keys.
const SLIDE_KEYS: [(Key, Step); 8] = [
    (Key::Home, Step::First),
    (Key::End, Step::Last),
    (Key::PageUp, Step::Before),
    (Key::PageDown, Step::After),
    (Key::ArrowLeft, Step::Before),
    (Key::ArrowRight, Step::After),
    (Key::ArrowUp, Step::Above),
    (Key::ArrowDown, Step::Below),
];

/// The steps of the Project panel's keys.
const ROW_KEYS: [(Key, Step); 4] = [
    (Key::Home, Step::First),
    (Key::End, Step::Last),
    (Key::ArrowUp, Step::Before),
    (Key::ArrowDown, Step::After),
];

impl DiscCraftApp {
    /// Whether the window's keys are the panels': nothing is typed, no list, menu or dialog is open. (A canvas that
    /// has the keyboard keeps them its panel's: [`panel_canvas`]. M6.1187: so does a row or a tile drawn by hand, but
    /// for its list's own keys: [`row_has_keys`].)
    pub(crate) fn keys_are_the_panels(&self, ctx: &Context) -> bool {
        !self.modal_open && !typing_has_keys(ctx) && !egui::Popup::is_any_open(ctx)
    }

    /// Ctrl+F6 and Shift+Ctrl+F6 (M6.1181): the keyboard goes to the next and the previous panel of the window, in the
    /// order they are drawn, from the one it is in (else the one being worked in). Tab moves only inside the panel it is
    /// in, and F6 is Encore's Window ▸ Layers: nothing else took the keyboard into the panels. The panel takes it as it
    /// is drawn ([`Self::keyboard_to`]).
    /// M6.1742: as many panels as presses (one however many times they were pressed in a pass).
    pub(crate) fn panel_step_keys(&mut self, ctx: &Context) {
        let back = Modifiers::COMMAND | Modifiers::SHIFT;
        let (steps, back) = ctx.input_mut(|input| match presses(input, back, Key::F6) {
            0 => (presses(input, Modifiers::COMMAND, Key::F6), false),
            times => (times, true),
        });
        if steps == 0 {
            return;
        }
        let drawn = self.panel_bodies.iter();
        let mut panels: Vec<(Panel, Rect)> = drawn
            .filter(|(panel, _)| !self.floating(*panel))
            .copied()
            .collect();
        if back {
            panels.reverse();
        }
        let focused = ctx.memory(|memory| memory.focused());
        let at = focused
            .and_then(|id| ctx.read_response(id))
            .map(|widget| widget.interact_rect);
        let here = at.and_then(|at| panels.iter().position(|(_, rect)| rect.contains_rect(at)));
        let here = here.or_else(|| {
            let active = self.active_panel?;
            panels.iter().position(|(panel, _)| *panel == active)
        });
        // From the last on to the first (and so on, for each press).
        let next = here.map_or(steps.saturating_sub(1), |here| here.saturating_add(steps));
        let next = next.checked_rem(panels.len()).and_then(|at| panels.get(at));
        self.keyboard_to = next.map(|(panel, _)| *panel);
    }

    /// Alt+Shift+1 to 9: the workspaces in the order of Window ▸ Workspace.
    pub(crate) fn workspace_keys(&mut self, ctx: &Context) {
        let wanted = ctx.input_mut(|input| {
            let mut found = None;
            input.events.retain(|event| {
                let egui::Event::Key {
                    key,
                    physical_key,
                    pressed: true,
                    repeat: false,
                    modifiers,
                } = event
                else {
                    return true;
                };
                if !(modifiers.alt && modifiers.shift) || modifiers.command || modifiers.ctrl {
                    return true;
                }
                // With Shift held a digit key types another character ("!" for 1): its place tells the digit.
                let key = physical_key.unwrap_or(*key);
                let digit = DIGITS.iter().position(|digit| *digit == key);
                found = found.or(digit);
                digit.is_none()
            });
            found
        });
        let chosen = wanted.and_then(|index| self.workspace_ids().into_iter().nth(index));
        if let Some(id) = chosen {
            if ctx.viewport_id() == egui::ViewportId::ROOT {
                self.set_workspace(id);
            } else {
                // M6.1764: pressed in a panel's own window, while the panels are being drawn: after them.
                self.workspace_to = Some(id);
            }
        }
    }

    /// The slide the keys go to in the Slideshow Viewer, whose `tiles` are where the slides are drawn and `focused`
    /// the one chosen, or the one with the keyboard (`on_tile`, M6.1186: the keys are the tile's then).
    pub(crate) fn slide_by_key(
        &self,
        ctx: &Context,
        tiles: &[Rect],
        focused: Option<usize>,
        on_tile: bool,
    ) -> Option<usize> {
        let panel = self.active_panel == Some(Panel::SlideshowViewer)
            && self.keys_are_the_panels(ctx)
            && !row_has_keys(ctx);
        if !on_tile && !panel {
            return None;
        }
        // (M6.1742: as many steps as presses.)
        let (step, times) = pressed_step(ctx, &SLIDE_KEYS)?;
        let mut at = focused;
        for _ in 0..times {
            at = Some(stepped(tiles, at, step)?);
        }
        at
    }

    /// The row the keys go to in the Project panel: `rows` are its rows as it lists them (M6.1197: a folder's row too;
    /// it was passed over), `chosen` the one it shows as chosen.
    pub(crate) fn project_row_by_key(
        &self,
        ctx: &Context,
        rows: &[Selection],
        chosen: Selection,
    ) -> Option<Selection> {
        // (A row with the keyboard goes by its list's keys: crate::list_keys.)
        if self.active_panel != Some(Panel::Project)
            || !self.keys_are_the_panels(ctx)
            || row_has_keys(ctx)
        {
            return None;
        }
        let (step, times) = pressed_step(ctx, &ROW_KEYS)?;
        let items: Vec<Selection> = rows
            .iter()
            .copied()
            .filter(|row| *row != Selection::None)
            .collect();
        let at = items.iter().position(|row| *row == chosen);
        let last = items.len().checked_sub(1)?;
        let to = match (step, at) {
            (Step::First, _) | (Step::After, None) => 0,
            (Step::Last, _) | (Step::Before, None) => last,
            // (M6.1742: as many rows as presses.)
            (Step::Before | Step::Above, Some(at)) => at.saturating_sub(times),
            (_, Some(at)) => at.saturating_add(times).min(last),
            (_, None) => 0,
        };
        items.get(to).copied()
    }

    /// M6.1194: Enter in the Project panel (the one pressed last, or the one the keyboard went into) opens the item it
    /// shows as chosen, `chosen` (Encore's "Open selected asset": Enter or Return). Not while a row has the keyboard:
    /// its own Enter opens it (crate::project_panel).
    pub(crate) fn project_opens_by_key(&self, ctx: &Context, chosen: Selection) -> bool {
        if self.active_panel != Some(Panel::Project)
            || chosen == Selection::None
            || !self.keys_are_the_panels(ctx)
            || row_has_keys(ctx)
        {
            return false;
        }
        ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Enter))
    }

    /// M6.1197: ← and → in the Project panel close and open the folder it shows as chosen, `chosen` (Encore's "Close
    /// selected folder: Left Arrow", "Open selected folder: Right Arrow"): `Some(false)` to close, `Some(true)` to open.
    /// Not while a row has the keyboard: the row's own arrows do it ([`crate::accessible::folds`]).
    pub(crate) fn project_folds_by_key(&self, ctx: &Context, chosen: Selection) -> Option<bool> {
        if self.active_panel != Some(Panel::Project)
            || !matches!(chosen, Selection::Folder(_))
            || !self.keys_are_the_panels(ctx)
            || row_has_keys(ctx)
        {
            return None;
        }
        ctx.input_mut(|input| {
            if input.consume_key(Modifiers::NONE, Key::ArrowLeft) {
                Some(false)
            } else if input.consume_key(Modifiers::NONE, Key::ArrowRight) {
                Some(true)
            } else {
                None
            }
        })
    }
}

/// The canvas `response` of a panel, the one place the keyboard stops in it (M6.1186: the Timeline Viewer's, where
/// Ctrl+F6 found nothing to give the keyboard to; M6.1187: the Menu Viewer's and the Flowchart's). Ctrl+F6 into the
/// panel gives it the keyboard ([`land_on_canvas`]), and its keys are as after a press on it ([`canvas_keys`]).
pub(crate) fn panel_canvas(response: &egui::Response) {
    let ctx = &response.ctx;
    let pass = ctx.cumulative_pass_nr();
    let key = landing_key(ctx);
    ctx.data_mut(|data| {
        let drawn = data.get_temp_mut_or_default::<Vec<(egui::Id, u64, egui::Rect)>>(key);
        drawn.retain(|(id, at, _)| *at == pass && *id != response.id);
        drawn.push((response.id, pass, response.interact_rect));
    });
    canvas_keys(response);
}

/// While the canvas `response` (or the empty part of a list, which takes the clicks for it) has the keyboard, the
/// panel's keys are as after a press on the panel: the arrows, Home, End, Page Up, Page Down, Space, Delete (egui
/// would have taken the arrows to the widgets around it, and kept the keys from the panel). Tab and Escape leave it.
pub(crate) fn canvas_keys(response: &egui::Response) {
    if !response.has_focus() {
        return;
    }
    hold_arrows(response);
    let pass = response.ctx.cumulative_pass_nr();
    let ctx = &response.ctx;
    let key = canvas_key(ctx);
    ctx.data_mut(|data| data.insert_temp(key, (response.id, pass)));
}

/// (M6.1764: of the window. The keyboard is somewhere in each window, and the one drawn last hid the other's.)
fn canvas_key(ctx: &Context) -> egui::Id {
    egui::Id::unique("disccraft panel canvas").with(ctx.viewport_id())
}

/// The panel canvases drawn in the window's pass, the pass and where.
fn landing_key(ctx: &Context) -> egui::Id {
    egui::Id::unique("disccraft panel canvas drawn").with(ctx.viewport_id())
}

/// Ctrl+F6 into a panel drawn in `area` in this pass (M6.1186): when it has a canvas ([`panel_canvas`]), the keyboard
/// goes to the canvas, not to the panel's first control (the Timeline Viewer's scroll bar). Returns whether it did.
pub(crate) fn land_on_canvas(ctx: &Context, area: egui::Rect) -> bool {
    let key = landing_key(ctx);
    let pass = ctx.cumulative_pass_nr();
    let drawn = ctx.data(|data| data.get_temp::<Vec<(egui::Id, u64, egui::Rect)>>(key));
    let found = drawn
        .unwrap_or_default()
        .into_iter()
        .find(|(_, at, rect)| *at == pass && area.intersect(*rect).is_positive());
    let Some((id, ..)) = found else {
        return false;
    };
    give_arrows(ctx, id);
    let key = canvas_key(ctx);
    ctx.data_mut(|data| data.insert_temp(key, (id, pass)));
    true
}

/// The arrows stay with `response`, which has the keyboard (egui would take them to the widgets around it): a tile
/// of the Slideshow Viewer, whose keys choose the slides (M6.1186).
pub(crate) fn hold_arrows(response: &egui::Response) {
    let held = egui::EventFilter {
        horizontal_arrows: true,
        vertical_arrows: true,
        ..Default::default()
    };
    response
        .ctx
        .memory_mut(|memory| memory.set_focus_lock_filter(response.id, held));
}

/// The keyboard goes to `id` (a tile the keys chose), and keeps the arrows there from the start.
pub(crate) fn give_arrows(ctx: &Context, id: egui::Id) {
    let held = egui::EventFilter {
        horizontal_arrows: true,
        vertical_arrows: true,
        ..Default::default()
    };
    ctx.memory_mut(|memory| {
        memory.request_focus_with_filter(id, held);
        memory.move_focus(egui::FocusDirection::None);
    });
}

/// What has the keyboard, for the window's and the panels' keys (M6.1187).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Keyboard {
    /// Nothing.
    Free,
    /// A panel's canvas ([`panel_canvas`]), or another canvas drawn by hand: the keys are as after a press on it.
    Canvas,
    /// A row or a tile drawn by hand: its list's keys are its own (the arrows, Home, End, Enter, Space, Ctrl+Space),
    /// the others are as after a click on it.
    Row,
    /// A field typed in, or a control: only the window's keys that hold Ctrl or Alt, or a function key.
    Taken,
}

/// What has the keyboard ([`Keyboard`]), as it was drawn in this pass or the one before: the window's keys are read
/// before the panels are drawn.
pub(crate) fn keyboard(ctx: &Context) -> Keyboard {
    let Some(focused) = ctx.memory(|memory| memory.focused()) else {
        return Keyboard::Free;
    };
    let key = canvas_key(ctx);
    let canvas = ctx.data(|data| data.get_temp::<(egui::Id, u64)>(key));
    if canvas.is_some_and(|(id, pass)| {
        id == focused && pass.saturating_add(1) >= ctx.cumulative_pass_nr()
    }) {
        return Keyboard::Canvas;
    }
    match crate::accessible::hand_drawn(ctx, focused) {
        Some(crate::accessible::Hand::Row) => Keyboard::Row,
        Some(crate::accessible::Hand::Canvas) => Keyboard::Canvas,
        Some(crate::accessible::Hand::Other) | None => Keyboard::Taken,
    }
}

/// Whether something has the keyboard for itself: a field typed in, a control, a row; not a panel's canvas
/// ([`panel_canvas`]). The arrows, Home and End are not the panel's then.
pub(crate) fn keys_taken(ctx: &Context) -> bool {
    matches!(keyboard(ctx), Keyboard::Row | Keyboard::Taken)
}

/// Whether a field typed in or a control has the keyboard (M6.1187): the window's keys without Ctrl or Alt are not
/// the window's then. A row, a tile or a canvas drawn by hand leaves them to the window.
pub(crate) fn typing_has_keys(ctx: &Context) -> bool {
    keyboard(ctx) == Keyboard::Taken
}

/// Whether a row or a tile drawn by hand has the keyboard (M6.1187): the arrows, Home, End, Enter and Space are its
/// list's then.
pub(crate) fn row_has_keys(ctx: &Context) -> bool {
    keyboard(ctx) == Keyboard::Row
}

/// The step of the first of `keys` pressed alone this pass (taken from the input: nothing behind uses it too), and how
/// many times it was pressed (M6.1742: [`presses`]).
fn pressed_step(ctx: &Context, keys: &[(Key, Step)]) -> Option<(Step, usize)> {
    ctx.input_mut(|input| {
        if !input.modifiers.is_none() {
            return None;
        }
        keys.iter().find_map(|(key, step)| {
            let times = presses(input, Modifiers::NONE, *key);
            (times > 0).then_some((*step, times))
        })
    })
}

/// Where `step` goes from the tile `from` among `tiles`, laid out in rows: above and below to the tile nearest across
/// in the next row, or nowhere at the first and last row. Without a tile to start from, to the first or the last.
fn stepped(tiles: &[Rect], from: Option<usize>, step: Step) -> Option<usize> {
    let last = tiles.len().checked_sub(1)?;
    let Some(at) = from.filter(|at| *at <= last) else {
        return Some(match step {
            Step::Last | Step::Before | Step::Above => last,
            _ => 0,
        });
    };
    let here = tiles.get(at)?.center();
    // The nearest in the row beyond: first the row, then the place across it.
    let nearest = |beyond: fn(f32) -> bool| {
        tiles
            .iter()
            .enumerate()
            .map(|(index, tile)| (index, tile.center() - here))
            .filter(|(_, way)| way.y.abs() > 1.0 && beyond(way.y))
            .min_by(|(_, a), (_, b)| {
                (a.y.abs().round(), a.x.abs())
                    .partial_cmp(&(b.y.abs().round(), b.x.abs()))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map_or(at, |(index, _)| index)
    };
    Some(match step {
        Step::First => 0,
        Step::Last => last,
        Step::Before => at.saturating_sub(1),
        Step::After => at.saturating_add(1).min(last),
        Step::Above => nearest(|way| way < 0.0),
        Step::Below => nearest(|way| way > 0.0),
    })
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::panic
    )]

    use super::{Step, stepped};
    use crate::app::Selection;
    use crate::ui_test::Window;
    use crate::workspace::Panel;
    use egui::{Key, Modifiers};
    use serde_json::json;

    const SECOND: i64 = 254_016_000_000;

    /// A slideshow of twelve slides and four pictures ("a.png" to "d.png") in the project.
    fn pictures(window: &mut Window) -> (u64, [disccraft_project::AssetId; 4]) {
        let show = window.run("slideshow.create", json!({ "name": "Show" }))["slideshow"]
            .as_u64()
            .unwrap();
        let project = &mut window.app.session.project;
        let names = ["a.png", "b.png", "c.png", "d.png"];
        let assets = names.map(|name| project.add_asset(std::path::Path::new(name)).unwrap());
        for _ in 0..12 {
            let length = disccraft_project::Tick(5 * SECOND);
            project.add_slide(show, assets[0], length).unwrap();
        }
        (show, assets)
    }

    /// M6.1002: the keys Encore's help gives for the slides choose a slide, while the viewer is the panel last pressed.
    #[test]
    fn the_keys_choose_slides() {
        let mut window = Window::new();
        let (show, _) = pictures(&mut window);
        window.app.select(Selection::Slideshow(show));
        window.app.active_panel = Some(Panel::SlideshowViewer);
        let _ = window.settle();
        let slide = |window: &mut Window, key: Key| {
            let _ = window.press(key, Modifiers::NONE);
            window.app.slide_focus.map(|(_, index)| index)
        };
        assert_eq!(slide(&mut window, Key::PageDown), Some(0));
        assert_eq!(slide(&mut window, Key::PageDown), Some(1));
        assert_eq!(slide(&mut window, Key::ArrowRight), Some(2));
        assert_eq!(slide(&mut window, Key::ArrowLeft), Some(1));
        assert_eq!(slide(&mut window, Key::PageUp), Some(0));
        assert_eq!(slide(&mut window, Key::ArrowUp), Some(0), "the first row");
        let below = slide(&mut window, Key::ArrowDown).unwrap();
        assert!((2..12).contains(&below), "a row of slides: {below}");
        assert_eq!(slide(&mut window, Key::ArrowUp), Some(0));
        assert_eq!(slide(&mut window, Key::End), Some(11));
        assert_eq!(slide(&mut window, Key::Home), Some(0));

        // Another panel was pressed: the keys are its own (↓ is the viewer's alone). M6.1757: Page Down, → and End are not
        // the Monitor's then either, as in Encore CS6 (docs/encore-behavior.md 9.163; M6.1749 had Page Down go to the next
        // slide there and choose it in the viewer).
        window.app.show_panel(Panel::Layers);
        window.app.active_panel = Some(Panel::Layers);
        let _ = window.settle();
        assert!(window.app.panel_front(Panel::Layers));
        assert!(window.app.panel_front(Panel::SlideshowViewer));
        let show = crate::monitor_show::OnMonitor::Show(show);
        let now = window.app.monitor_playhead(&window.ctx, show);
        for key in [Key::ArrowDown, Key::PageDown, Key::ArrowRight, Key::End] {
            assert_eq!(slide(&mut window, key), Some(0), "{key:?}");
        }
        let after = window.app.monitor_playhead(&window.ctx, show);
        assert!(
            (after - now).abs() < 1e-9,
            "the Monitor's playhead: {now} {after}"
        );
    }

    /// M6.1002: the arrows, Home and End go through the Project panel's list (its rows by name), and Shift+Ctrl+N makes
    /// a folder there.
    #[test]
    fn the_keys_choose_rows_and_make_a_folder() {
        let mut window = Window::new();
        let (show, assets) = pictures(&mut window);
        window.app.select(Selection::Asset(assets[1]));
        window.app.active_panel = Some(Panel::Project);
        let _ = window.settle();
        let row = |window: &mut Window, key: Key| {
            let _ = window.press(key, Modifiers::NONE);
            window.app.selection
        };
        assert_eq!(
            row(&mut window, Key::ArrowDown),
            Selection::Asset(assets[2])
        );
        assert_eq!(row(&mut window, Key::ArrowUp), Selection::Asset(assets[1]));
        assert_eq!(row(&mut window, Key::Home), Selection::Asset(assets[0]));
        assert_eq!(row(&mut window, Key::ArrowUp), Selection::Asset(assets[0]));
        assert_eq!(row(&mut window, Key::End), Selection::Slideshow(show));
        assert_eq!(
            row(&mut window, Key::ArrowUp),
            Selection::Asset(assets[3]),
            "the list keeps the keys when a viewer came forward"
        );

        // Shift+Ctrl+N: a folder there (Ctrl+N's New Project took it), its name asked for first (M6.1304: in the New
        // Folder Name dialog, as Encore's).
        let _ = window.press(Key::N, Modifiers::COMMAND.plus(Modifiers::SHIFT));
        assert!(window.app.folder_name_dialog.is_some());
        assert!(window.app.session.project.folders.is_empty());
        assert!(window.app.welcome.new_project.is_none());
        let _ = window.settle();
        let _ = window.click("OK");
        assert!(window.app.folder_name_dialog.is_none());
        assert_eq!(window.app.session.project.folders.len(), 1);
    }

    /// M6.1002: Page Up and Page Down go to the chapters and the clip's end (a timeline of 30 s with chapters at 0, 10
    /// and 20 s), and not behind a dialog.
    #[test]
    fn the_keys_go_from_chapter_to_chapter() {
        let mut window = Window::new();
        let timeline = disccraft_project::TimelineId(window.timeline_with_video());
        let project = &mut window.app.session.project;
        for seconds in [10, 20] {
            let time = disccraft_project::Tick(seconds * SECOND);
            project.add_chapter(timeline, time, None).unwrap();
        }
        let video = project.timeline(timeline).unwrap().video;
        let probe = crate::project_panel::ProbeInfo {
            seconds: Some(30.0),
            ..Default::default()
        };
        window.app.durations.insert(video.0, probe);
        window.app.select(Selection::Timeline(timeline));
        window.app.active_panel = Some(Panel::TimelineViewer);
        let _ = window.settle();
        let at = |window: &mut Window, key: Key| {
            let _ = window.press(key, Modifiers::NONE);
            crate::timeline_view::playhead_seconds(&window.ctx, timeline).round() as i64
        };
        let down = [Key::PageDown; 4].map(|key| at(&mut window, key));
        assert_eq!(down, [10, 20, 30, 30]);
        let up = [Key::PageUp; 4].map(|key| at(&mut window, key));
        assert_eq!(up, [20, 10, 0, 0]);
        window.app.build_failure = Some("stopped".to_owned());
        let _ = window.settle();
        assert_eq!(at(&mut window, Key::End), 0, "behind a dialog");
    }

    /// Above and below go to the tile nearest across, also in a last row with fewer tiles; without a slide chosen the
    /// keys begin at the ends.
    #[test]
    fn a_step_among_tiles_keeps_its_column() {
        let tiles: Vec<egui::Rect> = (0..8_u8)
            .map(|index| {
                let (row, column) = (f32::from(index / 3), f32::from(index % 3));
                egui::Rect::from_min_size(
                    egui::pos2(column * 140.0, row * 100.0),
                    egui::vec2(132.0, 92.0),
                )
            })
            .collect();
        let go = |from, step| stepped(&tiles, from, step);
        assert_eq!(go(Some(1), Step::Below), Some(4));
        assert_eq!(go(Some(5), Step::Below), Some(7), "the last row is shorter");
        assert_eq!(go(Some(7), Step::Below), Some(7));
        assert_eq!(go(Some(7), Step::Above), Some(4));
        assert_eq!(go(Some(2), Step::Above), Some(2));
        assert_eq!(go(Some(7), Step::After), Some(7));
        assert_eq!(go(None, Step::After), Some(0));
        assert_eq!(go(None, Step::Last), Some(7));
        assert_eq!(stepped(&[], None, Step::First), None);
    }

    /// M6.1002: Alt+Shift+1 to 9 take the workspaces in the menu's order, with the characters Shift makes of the
    /// digits ("!" for 1).
    #[test]
    fn alt_shift_and_a_digit_choose_a_workspace() {
        let mut window = Window::new();
        let ids = window.app.workspace_ids();
        let held = Modifiers::ALT.plus(Modifiers::SHIFT);
        let press = |window: &mut Window, key: Key, place: Key| {
            let event = egui::Event::Key {
                key,
                physical_key: Some(place),
                pressed: true,
                repeat: false,
                modifiers: held,
            };
            let _ = window.pass(vec![egui::Event::ModifiersChanged(held), event]);
            let _ = window.pass(vec![egui::Event::ModifiersChanged(Modifiers::NONE)]);
            window.app.workspace.clone()
        };
        assert_eq!(press(&mut window, Key::Num2, Key::Num2), ids[1]);
        assert_eq!(press(&mut window, Key::Exclamationmark, Key::Num1), ids[0]);
    }

    /// M6.1002: a tool's key pressed and let go chooses the tool (also without the toolbar); held while the mouse is
    /// used, the tool before it comes back when it is let go.
    #[test]
    fn a_tool_key_held_is_a_tool_for_a_while() {
        use crate::menu_text::Tool;
        let mut window = Window::new();
        window.app.toggle_panel(crate::workspace::Panel::Tools);
        assert!(
            !window
                .app
                .dock
                .layout()
                .contains(&crate::workspace::Panel::Tools)
        );
        let key = |key: Key, pressed: bool| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let _ = window.press(Key::T, Modifiers::NONE);
        assert_eq!(window.app.tool, Tool::Text);
        let _ = window.press(Key::V, Modifiers::NONE);
        assert_eq!(window.app.tool, Tool::Selection);

        let _ = window.pass(vec![key(Key::Z, true)]);
        let _ = window.pass(vec![key(Key::Z, true)]);
        assert_eq!(window.app.tool, Tool::Zoom);
        // The window's lower left corner: nothing to press there.
        let at = egui::pos2(2.0, 998.0);
        for pressed in [true, false] {
            let _ = window.pass(vec![
                egui::Event::PointerMoved(at),
                egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
        assert_eq!(window.app.tool, Tool::Zoom, "still held");
        let _ = window.pass(vec![key(Key::Z, false)]);
        assert_eq!(window.app.tool, Tool::Selection);
    }

    /// M6.1002: the keys of Encore's preview window: a digit presses the menu's button of that number, Ctrl+arrow goes
    /// to the chapter before or after, Insert to the menu, Home to the title menu, End runs the end action; Ctrl+- and
    /// Ctrl+= change the magnification.
    #[test]
    fn the_preview_takes_the_keys_of_a_remote() {
        use crate::monitor::MonitorZoom;
        let mut window = Window::new();
        let timeline = disccraft_project::TimelineId(window.timeline_with_video());
        let project = &mut window.app.session.project;
        let time = disccraft_project::Tick(10 * SECOND);
        project.add_chapter(timeline, time, None).unwrap();
        let menu = |window: &mut Window, name: &str| {
            let made = window.run("menu.create", json!({ "name": name }));
            let id = made["menu"].as_u64().unwrap();
            let menus = &mut window.app.session.project.menus;
            let menu = menus.get_mut(&disccraft_project::MenuId(id)).unwrap();
            menu.buttons.clear();
            id
        };
        let main = menu(&mut window, "Main");
        let extras = menu(&mut window, "Extras");
        for (on, target) in [
            (main, json!({ "timeline": timeline.0, "chapter": 0 })),
            (main, json!({ "menu": extras })),
            (extras, json!({ "menu": main })),
        ] {
            let _ = window.run(
                "menu.addButton",
                json!({ "menu": on, "label": "Go", "target": target }),
            );
        }
        let link = |id: u64| disccraft_project::Link::Menu {
            id: disccraft_project::MenuId(id),
            button: None,
        };
        let project = &mut window.app.session.project;
        project.settings.first_play = link(main);
        project.settings.title_remote = link(main);
        let found = project.timeline_mut(timeline).unwrap();
        found.menu_remote = link(extras);
        found.end_action = link(extras);
        window
            .app
            .select(Selection::Menu(disccraft_project::MenuId(main)));
        window.app.open_project_preview(json!({}));
        let _ = window.settle();
        // Where the preview is: the menu's number, or minus the chapter.
        let press = |window: &mut Window, key: Key, modifiers: Modifiers| {
            let _ = window.press(key, modifiers);
            let preview = &window.app.preview;
            match (&preview.menu, preview.title) {
                (Some(menu), _) => i32::from(menu.pgcn),
                (None, Some((_, chapter))) => -i32::from(chapter),
                (None, None) => 0,
            }
        };
        let (none, command) = (Modifiers::NONE, Modifiers::COMMAND);
        assert_eq!(press(&mut window, Key::Num3, none), 1, "no third button");
        assert_eq!(press(&mut window, Key::Num2, none), 2);
        assert_eq!(press(&mut window, Key::Home, none), 1);
        assert_eq!(press(&mut window, Key::Num1, none), -1, "the timeline");
        assert_eq!(press(&mut window, Key::ArrowRight, command), -2);
        assert_eq!(press(&mut window, Key::ArrowLeft, command), -1);
        assert_eq!(press(&mut window, Key::Insert, none), 2, "the menu key");
        assert_eq!(press(&mut window, Key::Num1, none), 1);
        assert_eq!(press(&mut window, Key::Num1, none), -1);
        assert_eq!(press(&mut window, Key::End, none), 2, "the end action");

        let zoom = |window: &Window| window.app.project_preview.as_ref().map(|open| open.zoom);
        let _ = press(&mut window, Key::Minus, command);
        assert_eq!(zoom(&window), Some(MonitorZoom::Percent(50)));
        let _ = press(&mut window, Key::Equals, command);
        assert_eq!(zoom(&window), Some(MonitorZoom::Percent(100)));
    }

    /// M6.1742: the keys of the slides and of the Project panel's rows pressed several times in one pass (quickly one after
    /// another, which a busy window gets in one pass) go as far as pressed one by one. (Each went once.)
    #[test]
    fn the_keys_pressed_again_in_a_pass_choose_as_far() {
        let mut window = Window::new();
        let (show, assets) = pictures(&mut window);
        window.app.select(Selection::Slideshow(show));
        window.app.active_panel = Some(Panel::SlideshowViewer);
        let _ = window.settle();
        let slide = |window: &mut Window, key: Key, times: usize| {
            let _ = window.press_times(key, Modifiers::NONE, times);
            window.app.slide_focus.map(|(_, index)| index)
        };
        // (The first press without a slide chosen goes to the first.)
        assert_eq!(slide(&mut window, Key::PageDown, 3), Some(2));
        assert_eq!(slide(&mut window, Key::ArrowRight, 4), Some(6));
        assert_eq!(slide(&mut window, Key::ArrowLeft, 2), Some(4));
        assert_eq!(slide(&mut window, Key::PageUp, 9), Some(0));

        window.app.select(Selection::Asset(assets[0]));
        window.app.active_panel = Some(Panel::Project);
        let _ = window.settle();
        let _ = window.press_times(Key::ArrowDown, Modifiers::NONE, 2);
        assert_eq!(window.app.selection, Selection::Asset(assets[2]));
        let _ = window.press_times(Key::ArrowUp, Modifiers::NONE, 2);
        assert_eq!(window.app.selection, Selection::Asset(assets[0]));
    }

    /// A timeline of video with chapters at 10, 20 and 30 s, and the menu that plays first with `buttons` buttons in a
    /// column (at 100, 200, ... px), the first to the timeline's start and each other to the chapter after the one above,
    /// shown in the Project Preview.
    fn previewed_buttons(window: &mut Window, buttons: u64) {
        let timeline = disccraft_project::TimelineId(window.timeline_with_video());
        let project = &mut window.app.session.project;
        for seconds in [10, 20, 30] {
            let time = disccraft_project::Tick(seconds * SECOND);
            project.add_chapter(timeline, time, None).unwrap();
        }
        let made = window.run("menu.create", json!({ "name": "Main" }));
        let main = made["menu"].as_u64().unwrap();
        let menus = &mut window.app.session.project.menus;
        menus
            .get_mut(&disccraft_project::MenuId(main))
            .unwrap()
            .buttons
            .clear();
        for chapter in 0..buttons {
            let y = 100 * (chapter + 1);
            let _ = window.run(
                "menu.addButton",
                json!({
                    "menu": main,
                    "label": "Go",
                    "rect": { "x": 100, "y": y, "w": 200, "h": 40 },
                    "target": { "timeline": timeline.0, "chapter": chapter },
                }),
            );
        }
        let project = &mut window.app.session.project;
        project.settings.first_play = disccraft_project::Link::Menu {
            id: disccraft_project::MenuId(main),
            button: None,
        };
        window
            .app
            .select(Selection::Menu(disccraft_project::MenuId(main)));
        window.app.open_project_preview(json!({}));
        let _ = window.settle();
    }

    /// The button chosen on the menu that the preview shows.
    fn chosen_button(window: &Window) -> Option<u8> {
        window.app.preview.menu.as_ref().map(|menu| menu.button)
    }

    /// M6.1742: the preview's keys pressed several times in one pass go as far as pressed one by one: ↓ twice two buttons
    /// down, Ctrl+→ twice two chapters on and Ctrl+← twice two back. (Each went once.)
    #[test]
    fn the_preview_keys_pressed_again_in_a_pass_go_as_far() {
        let mut window = Window::new();
        previewed_buttons(&mut window, 3);
        let button = chosen_button;
        let chapter = |window: &Window| window.app.preview.title.map(|(_, chapter)| chapter);
        let (none, command) = (Modifiers::NONE, Modifiers::COMMAND);
        assert_eq!(button(&window), Some(1));
        let _ = window.press(Key::ArrowDown, none);
        let one = button(&window);
        let _ = window.press(Key::ArrowUp, none);
        let _ = window.press_times(Key::ArrowDown, none, 2);
        assert_eq!((one, button(&window)), (Some(2), Some(3)), "↓");
        let _ = window.press(Key::Num1, none);
        assert_eq!(chapter(&window), Some(1), "the timeline");
        let _ = window.press_times(Key::ArrowRight, command, 2);
        let on = chapter(&window);
        let _ = window.press_times(Key::ArrowLeft, command, 2);
        assert_eq!(
            (on, chapter(&window)),
            (Some(3), Some(1)),
            "Ctrl+→ and Ctrl+←"
        );
    }

    /// M6.1742: the arrow keys of the Monitor's remote, pressed several times in one pass, go as many buttons as pressed
    /// one by one. (They went one.)
    #[test]
    fn the_monitors_remote_arrows_pressed_again_in_a_pass_go_as_far() {
        let mut window = Window::new();
        previewed_buttons(&mut window, 4);
        // The Project Preview's window not drawn, the preview it opened is the Monitor's, and the keys the Monitor's
        // remote's alone (the Monitor's arrows step no frames while it shows a preview).
        window.app.project_preview = None;
        window.app.show_panel(Panel::Monitor);
        let _ = window.settle();
        let none = Modifiers::NONE;
        assert_eq!(chosen_button(&window), Some(1));
        let _ = window.press_times(Key::ArrowDown, none, 3);
        let down = chosen_button(&window);
        let _ = window.press_times(Key::ArrowUp, none, 2);
        assert_eq!((down, chosen_button(&window)), (Some(4), Some(2)));
    }

    /// M6.1747: with the Project Preview's window open and the Monitor shown, the remote's keys are the preview window's
    /// alone: drawn inside the main window, ↓ goes one button down (it went two: the Monitor's greyed remote took it too);
    /// as a window of its own, ↓ in the main window, the preview's behind it, moves no button (it went one down), and ↓ in
    /// the preview's window goes one.
    #[test]
    fn the_remote_keys_are_the_preview_windows_alone() {
        use std::cell::RefCell;
        use std::rc::Rc;
        let down = |pressed| egui::Event::Key {
            key: Key::ArrowDown,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        // Drawn inside the main window.
        let mut window = Window::new();
        previewed_buttons(&mut window, 4);
        window.app.show_panel(Panel::Monitor);
        let _ = window.settle();
        assert!(window.app.project_preview.is_some());
        assert_eq!(chosen_button(&window), Some(1));
        let _ = window.press(Key::ArrowDown, Modifiers::NONE);
        assert_eq!(chosen_button(&window), Some(2), "inside the main window");
        // A window of its own, which gets what is sent to it.
        let mut window = Window::new();
        let sent: Rc<RefCell<Vec<egui::Event>>> = Rc::default();
        let to_it = Rc::clone(&sent);
        window.ctx.set_embed_viewports(false);
        egui::Context::set_immediate_viewport_renderer(move |ctx, viewport| {
            let id = viewport.ids.this;
            let events = if id == egui::ViewportId::from_hash_of(crate::project_preview::BAR_WINDOW)
            {
                std::mem::take(&mut *to_it.borrow_mut())
            } else {
                Vec::new()
            };
            let mut input = egui::RawInput {
                viewport_id: id,
                events,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 720.0),
                )),
                ..Default::default()
            };
            let _ = input.viewports.insert(id, egui::ViewportInfo::default());
            let mut draw = viewport.viewport_ui_cb;
            // (Nothing is painted: its textures go nowhere.)
            ctx.run_ui(input, |ui| draw(ui)).textures_delta.clear();
        });
        previewed_buttons(&mut window, 4);
        window.app.show_panel(Panel::Monitor);
        let _ = window.settle();
        assert!(window.app.project_preview.is_some());
        assert_eq!(chosen_button(&window), Some(1));
        let _ = window.press(Key::ArrowDown, Modifiers::NONE);
        assert_eq!(chosen_button(&window), Some(1), "↓ in the main window");
        sent.borrow_mut().extend([down(true), down(false)]);
        let _ = window.settle();
        assert_eq!(chosen_button(&window), Some(2), "↓ in the preview's window");
    }
}
