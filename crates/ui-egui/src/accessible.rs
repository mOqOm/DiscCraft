//! What assistive technology (a screen reader, through AccessKit's tree) is told of what DiscCraft draws by hand
//! (M6.1181): the rows of its lists and tables, the slideshow's tiles, and what is painted on the canvases of the
//! Flowchart, the Menu Viewer and the Timeline. egui tells it of its own widgets only: a row that is a rectangle taking
//! clicks, with words painted on it, said nothing, not even whether it is chosen. (The buttons that show a picture alone
//! have [`crate::widgets::CraftTips::named`].)
//!
//! - [`Accessible::item`] says what a widget is, where the thing itself takes the clicks (a row, a tile, a canvas).
//! - [`painted`] puts a thing painted on a canvas under the canvas in the tree: the canvas takes the clicks for all of
//!   them, so it has no widget of its own. A press from assistive technology is the answer.
//! - [`folds`] lets a row that opens and closes do so with ← / → and from assistive technology.
//! - [`mark_focus`] draws the mark of the keyboard on what [`Accessible::item`] tells of, while it has the keyboard
//!   and the keyboard was used last (M6.1186): egui marks only its own widgets.

use egui::accesskit::{Action, Node, Role, Toggled};

/// What a row, a tile, a box or a canvas is for assistive technology: what a user sees there, not what a click does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Item {
    role: Role,
    name: String,
    value: Option<String>,
    selected: Option<bool>,
    on: Option<bool>,
    open: Option<bool>,
    level: Option<usize>,
}

impl Item {
    fn new(role: Role, name: String) -> Self {
        Self {
            role,
            name,
            value: None,
            selected: None,
            on: None,
            open: None,
            level: None,
        }
    }

    /// An entry of a list or a table: its `name` and `kind` ("Film, Timeline"), and whether it is chosen.
    pub(crate) fn entry(name: &str, kind: &str, chosen: bool) -> Self {
        Self {
            selected: Some(chosen),
            ..Self::new(Role::ListItem, joined(name, kind))
        }
    }

    /// An entry of a tree (folders, layers), `level` folders in (0 the outermost); `open`: whether what is in it shows
    /// (`None`: it holds nothing).
    pub(crate) fn branch(
        name: &str,
        kind: &str,
        chosen: bool,
        (level, open): (usize, Option<bool>),
    ) -> Self {
        Self {
            role: Role::TreeItem,
            open,
            level: Some(level),
            ..Self::entry(name, kind, chosen)
        }
    }

    /// A canvas, or the empty part of a list, that takes the clicks for what is on it.
    pub(crate) fn area(name: &str, kind: &str) -> Self {
        Self::new(Role::Group, joined(name, kind))
    }

    /// A mark that is on or off with a click (a layer's eye, its lock).
    pub(crate) fn mark(name: &str, on: bool) -> Self {
        Self {
            on: Some(on),
            ..Self::new(Role::CheckBox, name.to_owned())
        }
    }

    /// A slider drawn by hand (a scrub bar, a zoom bar), at `value` as it is shown.
    pub(crate) fn slider(name: &str, value: String) -> Self {
        Self {
            value: Some(value),
            ..Self::new(Role::Slider, name.to_owned())
        }
    }

    /// A value that is dragged, or pressed to be typed (Encore's hot text).
    pub(crate) fn number(name: &str, value: &str) -> Self {
        Self {
            value: Some(value.to_owned()),
            ..Self::new(Role::SpinButton, name.to_owned())
        }
    }

    /// A scroll bar.
    pub(crate) fn scroll_bar() -> Self {
        Self::new(Role::ScrollBar, String::new())
    }

    /// What is dragged to move an edge; `name` is whose edge it is (a column's).
    pub(crate) fn edge(name: &str) -> Self {
        Self::new(Role::Splitter, name.to_owned())
    }

    fn tell(self, node: &mut Node) {
        node.set_role(self.role);
        if !self.name.is_empty() {
            node.set_label(self.name);
        }
        if let Some(value) = self.value {
            node.set_value(value);
        }
        if let Some(selected) = self.selected {
            node.set_selected(selected);
        }
        if let Some(on) = self.on {
            node.set_toggled(if on { Toggled::True } else { Toggled::False });
        }
        if let Some(level) = self.level {
            node.set_level(level);
        }
        if let Some(open) = self.open {
            node.set_expanded(open);
            node.add_action(if open {
                Action::Collapse
            } else {
                Action::Expand
            });
        }
    }
}

/// A name and what comes after it, as a row shows them beside each other; what is empty is left out, and so is a kind
/// that is the name (a disc not named yet is "Disc").
pub(crate) fn joined(name: &str, more: &str) -> String {
    match (name.trim(), more.trim()) {
        ("", more) => more.to_owned(),
        (name, "") => name.to_owned(),
        (name, more) if name == more => name.to_owned(),
        (name, more) => format!("{name}, {more}"),
    }
}

/// Whether anything listens (the names are only put together then).
pub(crate) fn listens(ctx: &egui::Context) -> bool {
    ctx.with_accesskit_parents(|_| ()).is_some()
}

/// What a widget drawn by hand is (see the module's notes).
pub(crate) trait Accessible {
    /// `what` is asked only while something listens.
    fn item(self, what: impl FnOnce() -> Item) -> Self;
}

impl Accessible for egui::Response {
    fn item(self, what: impl FnOnce() -> Item) -> Self {
        // What has the keyboard is asked of too (M6.1187: a row's or a canvas's keys are the window's).
        let listening = listens(&self.ctx);
        if !listening && !self.has_focus() {
            return self;
        }
        let what = what();
        note_focus(&self, &what);
        if listening {
            if matches!(what.role, Role::TreeItem | Role::ListItem) && self.sense.is_focusable() {
                note_row(&self.ctx, self.id, false);
            }
            let place = bounds(self.rect);
            let _ = self.ctx.accesskit_node_builder(self.id, |node| {
                what.tell(node);
                if node.bounds().is_none() {
                    node.set_bounds(place);
                }
            });
        }
        self
    }
}

/// The rows told of in a pass (what is a row or a tile and takes the keyboard), and those of them whose list takes the
/// keys ([`crate::list_keys`]), while something listens: the UI sweeps find a row the keys pass over (M6.1186).
#[derive(Clone, Debug, Default)]
pub(crate) struct RowsSeen {
    pass: u64,
    pub(crate) told: Vec<egui::Id>,
    pub(crate) keyed: Vec<egui::Id>,
}

fn rows_key() -> egui::Id {
    egui::Id::unique("disccraft rows seen")
}

/// Notes the row `id` as told of, or (`keyed`) as one whose list takes the keys.
pub(crate) fn note_row(ctx: &egui::Context, id: egui::Id, keyed: bool) {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|data| {
        let seen = data.get_temp_mut_or_default::<RowsSeen>(rows_key());
        if seen.pass != pass {
            *seen = RowsSeen {
                pass,
                ..RowsSeen::default()
            };
        }
        if keyed {
            seen.keyed.push(id);
        } else {
            seen.told.push(id);
        }
    });
}

/// A row that is not one of a list's ([`rows_without_keys`] passes over it): the boxes of the Flowchart's tray, whose
/// keys wait for what Encore does with the keyboard on its flowchart, as the boxes on the flowchart do (M6.1186).
pub(crate) fn keys_elsewhere(response: &egui::Response) {
    if listens(&response.ctx) {
        note_row(&response.ctx, response.id, true);
    }
}

/// The rows of the last pass that were told of and whose list does not take the keys.
#[cfg(test)]
pub(crate) fn rows_without_keys(ctx: &egui::Context) -> Vec<egui::Id> {
    let seen = ctx.data(|data| data.get_temp::<RowsSeen>(rows_key()));
    let seen = seen.unwrap_or_default();
    let told = seen.told.iter().copied();
    told.filter(|id| !seen.keyed.contains(id)).collect()
}

/// A field with no label beside it (the subtitle typed on the Monitor's picture): `name` is what assistive technology
/// reads for it, as for a field with a label.
pub(crate) fn name_field(field: &egui::Response, name: &str) {
    if listens(&field.ctx) {
        let _ = field
            .ctx
            .accesskit_node_builder(field.id, |node| node.set_label(name));
    }
}

/// The thing `key` painted at `rect` on `canvas`; returns whether assistive technology pressed it. What is out of sight
/// is left out, as egui leaves out a row scrolled away.
pub(crate) fn painted(
    ui: &egui::Ui,
    canvas: &egui::Response,
    key: impl std::hash::Hash + std::fmt::Debug,
    rect: egui::Rect,
    what: impl FnOnce() -> Item,
) -> bool {
    let ctx = ui.ctx();
    let seen = rect.intersect(canvas.rect).intersect(ui.clip_rect());
    if !seen.is_positive() || !listens(ctx) {
        return false;
    }
    let id = canvas.id.with(("painted", key));
    let what = what();
    ctx.register_accesskit_parent(id, canvas.id);
    let _ = ctx.accesskit_node_builder(id, |node| {
        what.tell(node);
        node.set_bounds(bounds(seen));
        if canvas.enabled() {
            node.add_action(Action::Click);
        } else {
            node.set_disabled();
        }
    });
    canvas.enabled() && ui.input(|input| input.has_accesskit_action_request(id, Action::Click))
}

/// Whether the row `response`, `open` now, is to be the other way: → opens and ← closes the row that has the keyboard,
/// as in every tree; assistive technology has an action for each. (↑ and ↓ go on to the rows above and below.)
pub(crate) fn folds(response: &egui::Response, open: bool) -> bool {
    let ctx = &response.ctx;
    let (action, key) = if open {
        (Action::Collapse, egui::Key::ArrowLeft)
    } else {
        (Action::Expand, egui::Key::ArrowRight)
    };
    let mut asked = ctx.input(|input| input.has_accesskit_action_request(response.id, action));
    if response.has_focus() {
        ctx.memory_mut(|memory| {
            // ↑ and ↓ may be the list's too (crate::list_keys).
            let mut across = memory.focus_lock_filter().unwrap_or_default();
            across.horizontal_arrows = true;
            memory.set_focus_lock_filter(response.id, across);
        });
        asked |= ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, key));
    }
    asked
}

/// What a widget drawn by hand is, for the keys ([`hand_drawn`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Hand {
    /// A row of a list or a tree, or a tile: its list's keys are its own, the window's others work on what is chosen.
    Row,
    /// A canvas, or the empty part of a list: the panel's keys and the window's work there.
    Canvas,
    /// Something else drawn by hand (a mark, a slider, a scroll bar).
    Other,
}

/// The widget drawn by hand that has the keyboard, as [`Accessible::item`] saw it in a pass of a window.
#[derive(Clone, Copy, Debug)]
struct Focused {
    id: egui::Id,
    hand: Hand,
    window: egui::ViewportId,
    pass: u64,
    layer: egui::LayerId,
    rect: egui::Rect,
    /// What is in sight of it.
    seen: egui::Rect,
    marked: bool,
}

/// (M6.1764: of the window, as `crate::panel_keys`' canvas.)
fn focused_key(ctx: &egui::Context) -> egui::Id {
    egui::Id::unique("disccraft focused by hand").with(ctx.viewport_id())
}

fn note_focus(response: &egui::Response, what: &Item) {
    if !response.has_focus() {
        return;
    }
    let hand = match what.role {
        Role::TreeItem | Role::ListItem => Hand::Row,
        Role::Group => Hand::Canvas,
        _ => Hand::Other,
    };
    note_focus_of(response, hand);
}

/// M6.1445: a button drawn by hand (`CraftTips::named`: a picture's button, a group's triangle) with the keyboard is
/// outlined as a row is ([`mark_focus`]). It showed nothing: Tab came to it unseen.
pub(crate) fn note_button_focus(response: &egui::Response) {
    if response.has_focus() {
        note_focus_of(response, Hand::Other);
    }
}

fn note_focus_of(response: &egui::Response, hand: Hand) {
    let ctx = &response.ctx;
    let found = Focused {
        id: response.id,
        hand,
        window: ctx.viewport_id(),
        pass: ctx.cumulative_pass_nr(),
        layer: response.layer_id,
        rect: response.rect,
        seen: response.interact_rect,
        marked: false,
    };
    let key = focused_key(ctx);
    ctx.data_mut(|data| data.insert_temp(key, found));
}

/// M6.1187: what the widget `id` with the keyboard is, when it is drawn by hand and was seen in this pass of the window
/// or the one before (the window's keys are read before its panels are drawn).
pub(crate) fn hand_drawn(ctx: &egui::Context, id: egui::Id) -> Option<Hand> {
    let key = focused_key(ctx);
    let found = ctx.data(|data| data.get_temp::<Focused>(key))?;
    let recent = found.pass.saturating_add(1) >= ctx.cumulative_pass_nr();
    (found.id == id && found.window == ctx.viewport_id() && recent).then_some(found.hand)
}

/// Whether the keyboard was used last in the window, not the pointer: a key pressed, or a move asked by assistive
/// technology, shows the mark; a press of a mouse button hides it (as Windows hides the marks of the keyboard after a
/// click). Read from what the window got this pass, before anything took a key.
fn keyboard_used(ctx: &egui::Context) -> bool {
    let key = keyboard_used_key(ctx.viewport_id());
    let (pressed, keyed) = ctx.input(|input| {
        let keyed = input.raw.events.iter().any(|event| {
            matches!(
                event,
                egui::Event::Key { pressed: true, .. } | egui::Event::AccessKitActionRequest(_)
            )
        });
        (input.pointer.any_pressed(), keyed)
    });
    let used = ctx.data(|data| data.get_temp::<bool>(key)).unwrap_or(false);
    let used = if pressed { false } else { keyed || used };
    ctx.data_mut(|data| data.insert_temp(key, used));
    used
}

/// M6.1445: what had the keyboard at the start of this pass and of the one before, in the window.
#[derive(Clone, Copy, Debug, Default)]
struct FocusStarts {
    pass: u64,
    now: Option<egui::Id>,
    before: Option<egui::Id>,
}

fn focus_starts_key(window: egui::ViewportId) -> egui::Id {
    egui::Id::unique("disccraft focus at the start of a pass").with(window)
}

/// What has the keyboard: the Craft control (a part of a group or a list of the UI runtime has it while egui's focus is
/// on the group), else egui's widget.
fn keyboard_target(ctx: &egui::Context) -> Option<egui::Id> {
    craft_ui::runtime::focus::focused_rec(ctx)
        .map(|rec| rec.stop.id)
        .or_else(|| ctx.memory(|memory| memory.focused()))
}

/// M6.1445: first in a window's pass, notes what has the keyboard ([`revealing`]).
pub(crate) fn note_focus_start(ctx: &egui::Context) {
    let pass = ctx.cumulative_pass_nr();
    let now = keyboard_target(ctx);
    let key = focus_starts_key(ctx.viewport_id());
    ctx.data_mut(|data| {
        let starts = data.get_temp_mut_or_default::<FocusStarts>(key);
        if starts.pass != pass {
            *starts = FocusStarts {
                pass,
                now,
                before: starts.now,
            };
        }
    });
}

/// M6.1445: shows `body`, the contents of a scrolled area (a panel's), and scrolls the control the keyboard moved to
/// since the last pass into sight when it is in them and out of sight, as Windows and the Craft apps' scrolled views
/// do: Tab went to the fields of Properties below its bottom edge, unseen. Only after a key, not a click.
///
/// M6.1454: a Craft control (a combo box, a check box, a button, a colour well) has no egui widget of its own (it is a
/// member of the window's arena, whose widget holds egui's focus), and craft-ui scrolls only its own scrolled bodies
/// to it: an egui scroll area is none of them. In the pass the keyboard arrives, `body` is shown as a region craft-ui
/// records (`inspect::record`), and the control's box is read from the record. `key` names the region.
pub(crate) fn revealing(ui: &mut egui::Ui, key: egui::Id, body: impl FnOnce(&mut egui::Ui)) {
    if !keyboard_arrived(ui.ctx()) {
        body(ui);
        return;
    }
    let (_, recorded) = craft_ui::runtime::inspect::record(ui, key, body);
    let ctx = ui.ctx();
    let content = ui.min_rect();
    let stop = craft_ui::runtime::focus::focused_rec(ctx).map(|rec| rec.stop);
    // The Craft control's box where the region recorded it: its part's, else its own.
    let recorded_box = stop.as_ref().zip(recorded).and_then(|(stop, recorded)| {
        let at = |part| {
            recorded
                .elements
                .iter()
                .position(|element| element.id == stop.id && element.part == part)
        };
        let index = at(stop.part).or_else(|| at(None))?;
        recorded.rect_in(ctx, index, ui.layer_id())
    });
    // Else the control's widget, or the widget that holds egui's focus for it (a field of DiscCraft's own).
    let candidates = [
        stop.as_ref().map(|stop| stop.id),
        stop.as_ref().map(|stop| stop.root),
        ctx.memory(|memory| memory.focused()),
    ];
    let widget = || {
        candidates
            .into_iter()
            .flatten()
            .filter_map(|id| ctx.read_response(id))
            .find(|response| {
                response.layer_id == ui.layer_id() && content.contains_rect(response.rect)
            })
            .map(|response| response.rect)
    };
    let shown = recorded_box
        .filter(|rect| rect.is_positive() && content.contains_rect(*rect))
        .or_else(widget);
    if let Some(rect) = shown
        && !ui.clip_rect().contains_rect(rect)
    {
        ui.scroll_to_rect(rect, None);
    }
}

/// Whether the keyboard moved to another control since the last pass in the window, by a key ([`revealing`]).
fn keyboard_arrived(ctx: &egui::Context) -> bool {
    let window = ctx.viewport_id();
    let Some(starts) = ctx.data(|data| data.get_temp::<FocusStarts>(focus_starts_key(window)))
    else {
        return false;
    };
    let arrived = starts.pass == ctx.cumulative_pass_nr()
        && starts.now.is_some()
        && starts.now != starts.before;
    arrived
        && ctx
            .data(|data| data.get_temp::<bool>(keyboard_used_key(window)))
            .unwrap_or(false)
}

/// Where [`keyboard_used`] keeps whether the keyboard was used last in the window `window`.
fn keyboard_used_key(window: egui::ViewportId) -> egui::Id {
    egui::Id::unique("disccraft keyboard used").with(window)
}

/// M6.1445: a key pressed in the window's input of this frame, read before the UI runtime takes its keys (Tab, the
/// arrows among a dialog's buttons): the keyboard was used last, and the mark shows on the row it moved to. A Tab into
/// a list of a dialog left the row with the keyboard unmarked, as the runtime took that Tab out of egui's input.
pub(crate) fn note_keys(input: &egui::RawInput, ctx: &egui::Context) {
    let keyed = input
        .events
        .iter()
        .any(|event| matches!(event, egui::Event::Key { pressed: true, .. }));
    if keyed {
        ctx.data_mut(|data| data.insert_temp(keyboard_used_key(input.viewport_id), true));
    }
}

/// Last in a window's pass: the mark of the keyboard (Craft's focus line, as round the panel being worked in) round the
/// row, tile or canvas drawn by hand that has it (M6.1186), in what is in sight of it, over what was drawn there. Only
/// while the keyboard was used last ([`keyboard_used`]): egui's own widgets show their focus so too.
pub(crate) fn mark_focus(ctx: &egui::Context) {
    let used = keyboard_used(ctx);
    let key = focused_key(ctx);
    let Some(mut found) = ctx.data(|data| data.get_temp::<Focused>(key)) else {
        return;
    };
    let here = found.window == ctx.viewport_id() && found.pass == ctx.cumulative_pass_nr();
    if !used || !here || found.marked || ctx.memory(|memory| memory.focused()) != Some(found.id) {
        return;
    }
    found.marked = true;
    ctx.data_mut(|data| data.insert_temp(key, found));
    let line = egui::Stroke::new(crate::theme::HAIRLINE, crate::theme::FOCUS_OUTLINE);
    ctx.layer_painter(found.layer)
        .with_clip_rect(found.seen)
        .rect_stroke(found.rect, 0.0, line, egui::StrokeKind::Inside);
}

fn bounds(rect: egui::Rect) -> egui::accesskit::Rect {
    egui::accesskit::Rect {
        x0: rect.min.x.into(),
        y0: rect.min.y.into(),
        x1: rect.max.x.into(),
        y1: rect.max.y.into(),
    }
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::panic
    )]

    use crate::app::Selection;
    use crate::i18n::tl;
    use crate::ui_test::Window;
    use crate::workspace::Panel;
    use egui::accesskit::{Action, Node, NodeId, Role, Toggled};
    use egui::{Key, Modifiers};
    use serde_json::json;

    #[test]
    fn a_name_and_its_kind_are_said_once() {
        assert_eq!(super::joined("Film", "Timeline"), "Film, Timeline");
        assert_eq!(super::joined("Disc", "Disc"), "Disc");
        assert_eq!(super::joined(" ", "Chapter 1"), "Chapter 1");
        assert_eq!(super::joined("Play", ""), "Play");
    }

    /// The sweep's project (something of everything), its main menu chosen, with assistive technology listening.
    fn window(dir: &disccraft_test_support::TempDir) -> Window {
        let (ctx, mut app) = crate::sweep_tests::filled(dir.path());
        app.language = crate::i18n::Language::En;
        ctx.enable_accesskit();
        let mut window = Window::around(ctx, app, (egui::vec2(1600.0, 1000.0), 1.0));
        // The keys pass the UI runtime first, as in the app.
        window.runtime_keys = true;
        let _ = window.settle();
        window
    }

    /// What is told under the canvas `canvas` (its name) of the last pass: each thing's id, name and whether it is chosen.
    fn on_canvas(window: &Window, canvas: &str) -> Vec<(NodeId, String, bool)> {
        let told = window.told();
        let is_canvas = |node: &Node| node.role() == Role::Group && node.label() == Some(canvas);
        let (_, group) = told
            .iter()
            .find(|(_, node)| is_canvas(node))
            .unwrap_or_else(|| panic!("no canvas named {canvas:?}"));
        let thing = |id: &NodeId| {
            let (_, node) = told.iter().find(|(told, _)| told == id)?;
            let name = node.label().unwrap_or("").to_owned();
            Some((*id, name, node.is_selected() == Some(true)))
        };
        group.children().iter().filter_map(thing).collect()
    }

    /// Presses the thing named `name` on the canvas `canvas`, and says whether it is the only one chosen then.
    fn choose(window: &mut Window, canvas: &str, name: &str) {
        let things = on_canvas(window, canvas);
        let (id, ..) = things
            .iter()
            .find(|(_, told, _)| told == name)
            .unwrap_or_else(|| panic!("no {name:?} on {canvas:?}: {things:?}"));
        window.ask_of(*id, Action::Click);
        let things = on_canvas(window, canvas);
        let chosen: Vec<&str> = things
            .iter()
            .filter(|(_, _, chosen)| *chosen)
            .map(|(_, name, _)| name.as_str())
            .collect();
        assert_eq!(chosen, [name], "{things:?}");
    }

    /// The names of what is on the canvas `canvas`.
    fn names(window: &Window, canvas: &str) -> Vec<String> {
        let things = on_canvas(window, canvas);
        things.into_iter().map(|(_, name, _)| name).collect()
    }

    /// M6.1181: the rows of the Project panel and of the Library say what they are, which one is chosen and whether a
    /// folder is open; a press from assistive technology is a click.
    #[test]
    fn the_rows_of_the_lists_say_what_they_are() {
        let dir = disccraft_test_support::TempDir::new("rows-say").unwrap();
        let mut window = window(&dir);
        // (The Menu Viewer's canvas has the name of its menu's row: the rows are found by their role.)
        let node = |window: &Window, name: &str| {
            let id = row(window, name);
            let told = window.told().iter().find(|(told, _)| *told == id);
            told.map(|(_, node)| (node.role(), node.is_selected()))
        };
        assert_eq!(
            node(&window, "Main, Timeline"),
            Some((Role::TreeItem, Some(false)))
        );
        assert_eq!(
            node(&window, "Main Menu, Menu"),
            Some((Role::TreeItem, Some(true)))
        );
        window.ask_of(row(&window, "Main, Timeline"), Action::Click);
        assert!(matches!(window.app.selection, Selection::Timeline(_)));
        // The timeline's canvas, shown now, has the same name: the row's.
        let selected = |window: &Window, name: &str| {
            let told = window.told().iter().map(|(_, node)| node);
            let mut rows =
                told.filter(|node| matches!(node.role(), Role::TreeItem | Role::ListItem));
            let row = rows.find(|node| node.label() == Some(name));
            row.unwrap_or_else(|| panic!("no row {name:?}"))
                .is_selected()
        };
        assert_eq!(selected(&window, "Main, Timeline"), Some(true));
        assert_eq!(selected(&window, "Main Menu, Menu"), Some(false));

        let _ = window.run("project.createFolder", json!({ "name": "Extras" }));
        let _ = window.settle();
        let open = |window: &Window| window.told_as("Extras, Folder").unwrap().is_expanded();
        assert_eq!(open(&window), Some(true));
        window.ask("Extras, Folder", Action::Collapse);
        assert_eq!(open(&window), Some(false));
        window.ask("Extras, Folder", Action::Focus);
        let _ = window.press(Key::ArrowRight, Modifiers::NONE);
        assert_eq!(open(&window), Some(true));
        let _ = window.press(Key::ArrowLeft, Modifiers::NONE);
        assert_eq!(open(&window), Some(false));

        window.app.show_panel(Panel::Library);
        let _ = window.settle();
        let bodies = window.app.panel_bodies.iter();
        let mut library = bodies.filter(|(panel, _)| *panel == Panel::Library);
        let (_, body) = *library.next().expect("the Library");
        let in_library = |node: &Node| {
            let at = node
                .bounds()
                .map(|b| egui::pos2(b.x0 as f32 + 1.0, b.y0 as f32 + 1.0));
            at.is_some_and(|at| body.contains(at))
        };
        let (row, _) = *window
            .told()
            .iter()
            .find(|(_, node)| node.role() == Role::ListItem && in_library(node))
            .expect("a row in the Library");
        window.ask_of(row, Action::Click);
        let told = window.told().iter().find(|(id, _)| *id == row);
        assert_eq!(told.and_then(|(_, node)| node.is_selected()), Some(true));
        assert!(window.app.library.selected.is_some());
    }

    /// M6.1181: a row of the Layers panel takes a press without a pointer (Enter, Space, assistive technology): nothing
    /// came of it. ← and → close and open a button's set, and the eye and the lock are marks on the row.
    #[test]
    fn the_layers_take_the_keyboard() {
        let dir = disccraft_test_support::TempDir::new("layers-keys").unwrap();
        let mut window = window(&dir);
        window.app.show_panel(Panel::Layers);
        let _ = window.settle();
        window.app.selected_buttons.clear();
        let _ = window.settle();
        let state = |window: &Window| {
            let node = window.told_as("(+) Play").unwrap();
            (node.role(), node.is_selected(), node.is_expanded())
        };
        assert_eq!(state(&window), (Role::TreeItem, Some(false), Some(true)));
        window.ask("(+) Play", Action::Focus);
        let _ = window.press(Key::Enter, Modifiers::NONE);
        assert_eq!(state(&window), (Role::TreeItem, Some(true), Some(true)));
        let _ = window.press(Key::ArrowLeft, Modifiers::NONE);
        assert_eq!(state(&window).2, Some(false));
        let _ = window.press(Key::ArrowRight, Modifiers::NONE);
        assert_eq!(state(&window).2, Some(true));
        window.ask("(+) Play", Action::Collapse);
        assert_eq!(state(&window).2, Some(false));
        // Its eye.
        let row = window.told_as("(+) Play").unwrap();
        let eye = row.children()[0];
        window.ask_of(eye, Action::Click);
        let hidden = window
            .told_as("(+) Play, hidden")
            .expect("the row says it is hidden");
        assert_eq!(hidden.is_expanded(), Some(false));
    }

    /// M6.1181: the flowchart's boxes and the rows of the buttons in them are under the flowchart, and a press on one is a
    /// click on it.
    #[test]
    fn the_flowchart_says_its_boxes() {
        let dir = disccraft_test_support::TempDir::new("boxes-say").unwrap();
        let mut window = window(&dir);
        window.app.show_panel(Panel::Flowchart);
        // Every box in sight (a box out of it is not told of: the tests' real video, when it is there, is a timeline
        // more, and the slideshow went past the panel's edge).
        window.app.flow_zoom = 0.5;
        let _ = window.settle();
        let told = names(&window, "Flowchart");
        for name in [
            "sweep, Disc",
            "Main Menu, Menu",
            "Main, Timeline",
            "Photos, Slideshow",
        ] {
            assert!(told.iter().any(|told| told == name), "{name}: {told:?}");
        }
        choose(&mut window, "Flowchart", "Photos, Slideshow");
        assert!(matches!(window.app.selection, Selection::Slideshow(_)));
        let button = told
            .iter()
            .find(|name| name.starts_with("Chapters") && name.ends_with(", Button"))
            .expect("the button's row");
        let (id, ..) = *on_canvas(&window, "Flowchart")
            .iter()
            .find(|(_, name, _)| name == button)
            .unwrap();
        window.ask_of(id, Action::Click);
        let project = &window.app.session.project;
        let Selection::Menu(menu) = window.app.selection else {
            panic!("{:?}", window.app.selection);
        };
        let chosen = project.menu(menu).unwrap().buttons[window.app.selected_buttons[0]].clone();
        assert_eq!(chosen.label, "Chapters");
    }

    /// M6.1374: a flowchart box's right-click Specify Link… opens the Specify Link dialog, as in Encore (encore-behavior.md
    /// 9.25): the disc's for the first play, a menu's and a timeline's for its end action, each from the link it has. (It
    /// was a submenu of the targets.)
    #[test]
    fn a_boxs_specify_link_opens_the_dialog() {
        use crate::flowchart::{NodeId as Box, Port};
        use crate::link_dialog::LinkTarget;
        let dir = disccraft_test_support::TempDir::new("box-link").unwrap();
        let mut window = window(&dir);
        window.app.show_panel(Panel::Flowchart);
        window.app.flow_zoom = 0.5;
        let _ = window.settle();
        for name in ["sweep, Disc", "Main Menu, Menu", "Main, Timeline"] {
            let told = on_canvas(&window, "Flowchart");
            let found = told.into_iter().find(|(_, told, _)| told == name);
            let (node, ..) = found.unwrap_or_else(|| panic!("no box {name:?}"));
            let _ = window.click_at(inside(&window, node), egui::PointerButton::Secondary);
            let _ = window.click("Specify Link…");
            let project = &window.app.session.project;
            // (The disc's box leaves the selection as it was: the disc is "nothing chosen".)
            let disc = name.ends_with(", Disc");
            let (port, current) = match window.app.selection {
                _ if disc => (Port::FirstPlay, project.settings.first_play.clone()),
                Selection::Menu(id) => (
                    Port::EndAction(Box::Menu(id)),
                    project.menu(id).unwrap().end_action.clone(),
                ),
                Selection::Timeline(id) => (
                    Port::EndAction(Box::Timeline(id)),
                    project.timeline(id).unwrap().end_action.clone(),
                ),
                other => panic!("{name}: {other:?}"),
            };
            let dialog = window.app.link_dialog.take();
            let dialog = dialog.unwrap_or_else(|| panic!("{name}: no dialog"));
            assert_eq!(dialog.target, LinkTarget::Port(port), "{name}");
            assert_eq!(dialog.chosen, current, "{name}");
            let _ = window.settle();
        }
    }

    /// M6.1181: what is on the menu in the viewer is under the menu; a press selects it, not one that is locked, and one
    /// that is hidden is not there.
    #[test]
    fn the_menu_viewer_says_what_is_on_the_menu() {
        let dir = disccraft_test_support::TempDir::new("menu-says").unwrap();
        let mut window = window(&dir);
        window.app.show_panel(Panel::MenuViewer);
        let _ = window.settle();
        let menu = "Main Menu, Menu";
        let told = names(&window, menu);
        assert!(told.iter().any(|name| name == "Photos, Button"), "{told:?}");
        choose(&mut window, menu, "Photos, Button");
        assert_eq!(window.app.selected_buttons.len(), 1);
        choose(&mut window, menu, "Welcome, Text");
        assert_eq!(window.app.selected_texts.len(), 1);
        let Selection::Menu(id) = window.app.selection else {
            panic!("{:?}", window.app.selection);
        };
        for (index, state) in [(1, "locked"), (2, "hidden")] {
            let layer = json!({ "menu": id.0, "kind": "button", "index": index, state: true });
            let _ = window.run("menu.setLayer", layer);
        }
        let labels: Vec<String> = {
            let buttons = &window.app.session.project.menu(id).unwrap().buttons;
            buttons.iter().map(|button| button.label.clone()).collect()
        };
        let _ = window.settle();
        let told = names(&window, menu);
        let locked = format!("{}, Button, locked", labels[1]);
        assert!(told.contains(&locked), "{told:?}");
        assert!(
            !told.iter().any(|name| name.starts_with(&labels[2])),
            "{told:?}"
        );
        let things = on_canvas(&window, menu);
        let (node, ..) = *things.iter().find(|(_, name, _)| *name == locked).unwrap();
        window.ask_of(node, Action::Click);
        assert!(window.app.selected_buttons.is_empty());
    }

    /// M6.1181: the clips, the subtitles and the chapter points are under the timeline, and a press chooses one.
    #[test]
    fn the_timeline_says_its_clips() {
        let dir = disccraft_test_support::TempDir::new("clips-say").unwrap();
        let mut window = window(&dir);
        window.ask_of(row(&window, "Main, Timeline"), Action::Click);
        let _ = window.settle_media();
        let canvas = "Main, Timeline";
        let told = names(&window, canvas);
        let ending = |end: &str| {
            let found = told.iter().find(|name| name.ends_with(end));
            found
                .unwrap_or_else(|| panic!("no {end:?}: {told:?}"))
                .clone()
        };
        choose(&mut window, canvas, &ending(", Video"));
        assert!(window.app.clip_selection.is_some());
        choose(&mut window, canvas, &ending(", Audio 1"));
        assert!(window.app.clip_selection.is_some());
        let subtitle = ending(", Subtitle 1");
        choose(&mut window, canvas, &subtitle);
        assert!(window.app.cue_focus.is_some() && window.app.clip_selection.is_none());
        let chapter = ending("Chapter 1");
        choose(&mut window, canvas, &chapter);
        assert!(window.app.chapter_focus.is_some() && window.app.cue_focus.is_none());
    }

    /// The row named `name` (a canvas can have the name of its row).
    fn row(window: &Window, name: &str) -> NodeId {
        let rows = window.told().iter();
        let mut rows =
            rows.filter(|(_, node)| matches!(node.role(), Role::TreeItem | Role::ListItem));
        let found = rows.find(|(_, node)| node.label() == Some(name));
        found
            .map(|(id, _)| *id)
            .unwrap_or_else(|| panic!("no row {name:?}"))
    }

    /// The canvas named `name` (a row and a box can have its name).
    fn canvas(window: &Window, name: &str) -> NodeId {
        let told = window.told().iter();
        let mut canvases = told.filter(|(_, node)| node.role() == Role::Group);
        let found = canvases.find(|(_, node)| node.label() == Some(name));
        found
            .map(|(id, _)| *id)
            .unwrap_or_else(|| panic!("no canvas {name:?}"))
    }

    /// What has the keyboard: its role and name.
    fn focused(window: &Window) -> Option<(Role, String)> {
        let id = window.ctx.memory(|memory| memory.focused())?;
        let told = window
            .told()
            .iter()
            .find(|(node, _)| *node == id.accesskit_id());
        told.map(|(_, node)| (node.role(), node.label().unwrap_or("").to_owned()))
    }

    /// Whether a menu row starting with `start` is shown.
    fn shows(window: &Window, start: &str) -> bool {
        window.shown.iter().any(|(text, _)| text.starts_with(start))
    }

    /// M6.1181: the panel a row that has the keyboard is in is the one being worked in, as after a press. The context-
    /// menu key and Shift+F10 open the menu of what has the keyboard; ↓ goes into it and Escape gives the keyboard back
    /// to the row. Shift+F10 is no Window ▸ Progress then, F10 still is.
    #[test]
    fn the_keyboard_opens_the_menus() {
        let dir = disccraft_test_support::TempDir::new("menu-keys").unwrap();
        let mut window = window(&dir);
        window.app.active_panel = Some(Panel::MenuViewer);
        let menu = row(&window, "Main Menu, Menu");
        window.ask_of(menu, Action::Focus);
        assert_eq!(window.app.active_panel, Some(Panel::Project));
        let on_row = Some((Role::TreeItem, "Main Menu, Menu".to_owned()));
        for (key, held) in [(Key::Menu, Modifiers::NONE), (Key::F10, Modifiers::SHIFT)] {
            assert!(!shows(&window, "Rename"));
            let _ = window.press(key, held);
            assert!(shows(&window, "Rename"), "{key:?}: {:?}", focused(&window));
            assert!(!window.app.panel_front(Panel::Progress), "{key:?}");
            let _ = window.press(Key::ArrowDown, Modifiers::NONE);
            assert_eq!(focused(&window).map(|(role, _)| role), Some(Role::MenuItem));
            let _ = window.press(Key::Escape, Modifiers::NONE);
            assert!(!shows(&window, "Rename"), "{key:?}");
            assert_eq!(focused(&window), on_row, "{key:?}");
        }
        // F10 alone is Encore's.
        let _ = window.press(Key::F10, Modifiers::NONE);
        assert!(window.app.panel_front(Panel::Progress));

        // The flowchart's: the chosen box's (M6.1305: Encore's items, no Rename).
        window.app.show_panel(Panel::Flowchart);
        let _ = window.settle();
        window.ask_of(canvas(&window, "Flowchart"), Action::Focus);
        let _ = window.press(Key::Menu, Modifiers::NONE);
        assert!(shows(&window, "Auto Layout") && shows(&window, "Preview from Here"));
        assert!(!shows(&window, "Rename"));
        let _ = window.press(Key::Escape, Modifiers::NONE);
        // The timeline's: at the playhead. (The flowchart has a box of that name, and the Project panel a row.)
        window.ask_of(row(&window, "Main, Timeline"), Action::Click);
        window.ask_of(canvas(&window, "Main, Timeline"), Action::Focus);
        assert_eq!(
            focused(&window),
            Some((Role::Group, "Main, Timeline".to_owned()))
        );
        let _ = window.press(Key::Menu, Modifiers::NONE);
        assert!(shows(&window, "Add Chapter Point Here"));
    }

    /// M6.1181: Ctrl+F6 takes the keyboard to the next panel of the window and Shift+Ctrl+F6 to the one before: each
    /// is then the one being worked in, and Tab goes on to its controls. Nothing took the keyboard into the panels
    /// (Tab from the bars stops at the docking's own group); F6 stays Encore's Window ▸ Layers.
    #[test]
    fn ctrl_f6_goes_from_panel_to_panel() {
        let dir = disccraft_test_support::TempDir::new("panel-keys").unwrap();
        let mut window = window(&dir);
        let drawn: Vec<Panel> = window
            .app
            .panel_bodies
            .iter()
            .map(|(panel, _)| *panel)
            .collect();
        assert!(drawn.len() > 3, "{drawn:?}");
        let mut went = Vec::new();
        for _ in 0..=drawn.len() {
            let _ = window.press(Key::F6, Modifiers::COMMAND);
            went.extend(window.app.active_panel);
        }
        let mut expected = drawn.clone();
        expected.extend(drawn.first());
        assert_eq!(went, expected);
        let _ = window.press(Key::F6, Modifiers::COMMAND | Modifiers::SHIFT);
        assert_eq!(window.app.active_panel, drawn.last().copied());
        // In the Menu Viewer, Shift+Tab goes to its bar's buttons (M6.1187: from its canvas, which Ctrl+F6 gives the
        // keyboard to).
        while window.app.active_panel != Some(Panel::MenuViewer) {
            let _ = window.press(Key::F6, Modifiers::COMMAND);
        }
        let _ = window.press(Key::Tab, Modifiers::SHIFT);
        let body = window
            .app
            .panel_bodies
            .iter()
            .find(|(panel, _)| *panel == Panel::MenuViewer);
        let body = body.map(|(_, rect)| *rect).unwrap();
        let id = window.ctx.memory(|memory| memory.focused()).unwrap();
        let at = window.ctx.read_response(id).unwrap().interact_rect;
        assert!(
            body.contains_rect(at),
            "{:?} at {at:?}, not in {body:?}",
            focused(&window)
        );
        assert_eq!(focused(&window).map(|(role, _)| role), Some(Role::Button));
        // F6 alone.
        assert!(!window.app.panel_front(Panel::Layers));
        let _ = window.press(Key::F6, Modifiers::NONE);
        assert!(window.app.panel_front(Panel::Layers));
    }

    /// M6.1742: Ctrl+F6 and Shift+Ctrl+F6 pressed several times in one pass (quickly one after another, which a busy
    /// window gets in one pass) go as many panels as pressed one by one, on round from the last to the first. (They went
    /// one.)
    #[test]
    fn ctrl_f6_pressed_again_in_a_pass_goes_as_many_panels() {
        let dir = disccraft_test_support::TempDir::new("panel-keys-again").unwrap();
        let mut window = window(&dir);
        let drawn: Vec<Panel> = window
            .app
            .panel_bodies
            .iter()
            .map(|(panel, _)| *panel)
            .collect();
        assert!(drawn.len() > 3, "{drawn:?}");
        let (on, back) = (Modifiers::COMMAND, Modifiers::COMMAND | Modifiers::SHIFT);
        let _ = window.press_times(Key::F6, on, 3);
        let three = window.app.active_panel;
        let _ = window.press_times(Key::F6, back, 2);
        let back_two = window.app.active_panel;
        let _ = window.press_times(Key::F6, on, drawn.len());
        assert_eq!(
            (three, back_two, window.app.active_panel),
            (Some(drawn[2]), Some(drawn[0]), Some(drawn[0])),
            "{drawn:?}"
        );
    }

    /// The rows (and tiles) told of in the body of `panel`, from the top: each one's id, name and whether it is chosen.
    fn rows_in(window: &Window, panel: Panel) -> Vec<(NodeId, String, bool)> {
        let bodies = window.app.panel_bodies.iter();
        let mut bodies = bodies.filter(|(drawn, _)| *drawn == panel);
        let (_, body) = *bodies.next().unwrap_or_else(|| panic!("no {panel:?}"));
        let top = |node: &Node| node.bounds().map(|b| egui::pos2(b.x0 as f32, b.y0 as f32));
        let mut rows: Vec<(egui::Pos2, NodeId, String, bool)> = window
            .told()
            .iter()
            .filter(|(_, node)| matches!(node.role(), Role::TreeItem | Role::ListItem))
            .filter(|(_, node)| node.supports_action(Action::Focus))
            .filter_map(|(id, node)| {
                let at = top(node)?;
                body.contains(at + egui::vec2(1.0, 1.0)).then(|| {
                    let name = node.label().unwrap_or("").to_owned();
                    (at, *id, name, node.is_selected() == Some(true))
                })
            })
            .collect();
        rows.sort_by(|a, b| (a.0.y, a.0.x).partial_cmp(&(b.0.y, b.0.x)).unwrap());
        rows.into_iter()
            .map(|(_, id, name, chosen)| (id, name, chosen))
            .collect()
    }

    /// The names of the rows of `panel` that are chosen.
    fn chosen_in(window: &Window, panel: Panel) -> Vec<String> {
        let rows = rows_in(window, panel).into_iter();
        rows.filter(|(.., chosen)| *chosen)
            .map(|(_, name, _)| name)
            .collect()
    }

    /// The name of what has the keyboard.
    fn keyboard(window: &Window) -> String {
        focused(window).map(|(_, name)| name).unwrap_or_default()
    }

    /// How many times the widget with the keyboard is outlined in the line of the keyboard's mark (Craft's controls
    /// draw boxes in the same colour elsewhere).
    fn marked(window: &Window) -> usize {
        let id = window.ctx.memory(|memory| memory.focused());
        let Some(rect) = id
            .and_then(|id| window.ctx.read_response(id))
            .map(|widget| widget.rect)
        else {
            return 0;
        };
        window
            .focus_marks
            .iter()
            .filter(|mark| **mark == rect)
            .count()
    }

    /// M6.1186: ↑ and ↓ on the row of the Project panel that has the keyboard choose the row above and below (they
    /// only moved the keyboard), Home and End the first and the last; the keyboard goes along. Ctrl with them moves
    /// only the keyboard, and Ctrl+Space adds the row it is on to the chosen ones or takes it out (M6.1269). M6.1590: the
    /// viewers stay as they are, as Encore's (docs/encore-behavior.md 9.140; the viewer of each item chosen came forward).
    #[test]
    fn the_arrows_choose_rows() {
        let dir = disccraft_test_support::TempDir::new("arrows-choose").unwrap();
        let mut window = window(&dir);
        let rows = rows_in(&window, Panel::Project);
        let names: Vec<String> = rows.iter().map(|(_, name, _)| name.clone()).collect();
        assert!(names.len() > 3, "{names:?}");
        assert!(
            names.iter().any(|name| name.ends_with(", Timeline")),
            "{names:?}"
        );
        let start = names
            .iter()
            .position(|name| name == "Main Menu, Menu")
            .unwrap();
        // (The Flowchart shares the Menu Viewer's group, the Slideshow Viewer the Timeline Viewer's.)
        window.app.show_panel(Panel::Flowchart);
        window.app.show_panel(Panel::SlideshowViewer);
        let _ = window.settle();
        let stay = |window: &Window, after: &str| {
            assert!(
                window.app.panel_front(Panel::Flowchart),
                "{after}: the Flowchart stays"
            );
            assert!(
                window.app.panel_front(Panel::SlideshowViewer),
                "{after}: the Slideshow Viewer stays"
            );
        };
        window.ask_of(rows[start].0, Action::Focus);
        let down = (start + 1).min(names.len() - 1);
        let _ = window.press(Key::ArrowDown, Modifiers::NONE);
        assert_eq!(keyboard(&window), names[down]);
        assert_eq!(chosen_in(&window, Panel::Project), [names[down].clone()]);
        stay(&window, "↓");
        let _ = window.press(Key::ArrowUp, Modifiers::NONE);
        assert_eq!(chosen_in(&window, Panel::Project), [names[start].clone()]);
        stay(&window, "↑ to the menu");
        let _ = window.press(Key::End, Modifiers::NONE);
        let last = names.last().unwrap().clone();
        assert_eq!(
            (keyboard(&window), chosen_in(&window, Panel::Project)),
            (last.clone(), vec![last])
        );
        stay(&window, "End");
        let _ = window.press(Key::Home, Modifiers::NONE);
        assert_eq!(chosen_in(&window, Panel::Project), [names[0].clone()]);
        stay(&window, "Home");
        // Every row in turn, from the keys.
        for name in names.iter().skip(1) {
            let _ = window.press(Key::ArrowDown, Modifiers::NONE);
            stay(&window, name);
        }
        let _ = window.press(Key::Home, Modifiers::NONE);
        // Ctrl: the keyboard alone; Ctrl+Space chooses there.
        let _ = window.press(Key::ArrowDown, Modifiers::COMMAND);
        assert_eq!(keyboard(&window), names[1]);
        assert_eq!(chosen_in(&window, Panel::Project), [names[0].clone()]);
        let _ = window.press(Key::Space, Modifiers::COMMAND);
        assert_eq!(
            chosen_in(&window, Panel::Project),
            [names[0].clone(), names[1].clone()]
        );
        let _ = window.press(Key::Space, Modifiers::COMMAND);
        assert_eq!(chosen_in(&window, Panel::Project), [names[0].clone()]);
        assert_eq!(window.app.active_panel, Some(Panel::Project));

        // The Library: the same, one item at a time.
        window.app.show_panel(Panel::Library);
        let _ = window.settle();
        let rows = rows_in(&window, Panel::Library);
        assert!(rows.len() > 2, "{rows:?}");
        window.ask_of(rows[0].0, Action::Focus);
        let _ = window.press(Key::ArrowDown, Modifiers::NONE);
        assert_eq!(keyboard(&window), rows[1].1);
        assert_eq!(chosen_in(&window, Panel::Library), [rows[1].1.clone()]);
        let _ = window.press(Key::ArrowDown, Modifiers::SHIFT);
        assert_eq!(
            chosen_in(&window, Panel::Library),
            [rows[2].1.clone()],
            "one only"
        );
    }

    /// M6.1186: Shift with the keys chooses the rows from the one chosen last where a list chooses several (a menu's
    /// buttons in the Menus panel, the Layers panel's button sets, a chapter playlist's chapters); Ctrl+Space adds a
    /// row or takes it away.
    #[test]
    fn shift_and_the_arrows_choose_several() {
        let dir = disccraft_test_support::TempDir::new("arrows-several").unwrap();
        let mut window = window(&dir);
        let buttons = |window: &Window| {
            let mut chosen = window.app.selected_buttons.clone();
            chosen.sort_unstable();
            chosen
        };
        let count = window.app.viewer_menu().and_then(|menu| {
            let menu = window.app.session.project.menu(menu)?;
            Some(menu.buttons.len())
        });
        let count = count.unwrap();
        assert!(count >= 3, "{count}");

        // The Menus panel's lower table: the buttons.
        window.app.show_panel(Panel::Menus);
        let _ = window.settle();
        let rows = rows_in(&window, Panel::Menus);
        let first = rows
            .iter()
            .find(|(_, name, _)| !name.ends_with(", Menu"))
            .unwrap();
        window.ask_of(first.0, Action::Focus);
        let _ = window.press(Key::Home, Modifiers::NONE);
        assert_eq!(buttons(&window), [0]);
        let _ = window.press(Key::ArrowDown, Modifiers::SHIFT);
        let _ = window.press(Key::ArrowDown, Modifiers::SHIFT);
        assert_eq!(buttons(&window), [0, 1, 2]);
        let _ = window.press(Key::ArrowUp, Modifiers::SHIFT);
        assert_eq!(buttons(&window), [0, 1], "back towards the first");
        let _ = window.press(Key::ArrowDown, Modifiers::COMMAND);
        let _ = window.press(Key::Space, Modifiers::COMMAND);
        assert_eq!(buttons(&window), [0, 1, 2]);
        let _ = window.press(Key::Space, Modifiers::COMMAND);
        assert_eq!(buttons(&window), [0, 1]);
        let _ = window.press(Key::ArrowDown, Modifiers::NONE);
        assert_eq!(buttons(&window).len(), 1);

        // The Layers panel: every button set from the first.
        window.app.show_panel(Panel::Layers);
        let _ = window.settle();
        let rows = rows_in(&window, Panel::Layers);
        let set = rows
            .iter()
            .find(|(_, name, _)| name.starts_with("(+)"))
            .unwrap();
        window.ask_of(set.0, Action::Focus);
        let _ = window.press(Key::Enter, Modifiers::NONE);
        assert_eq!(buttons(&window).len(), 1);
        let _ = window.press(Key::End, Modifiers::SHIFT);
        assert_eq!(buttons(&window).len(), count, "{:?}", keyboard(&window));
        let _ = window.press(Key::ArrowUp, Modifiers::NONE);
        assert!(buttons(&window).len() <= 1);
    }

    /// M6.1186: a slide's tile with the keyboard takes the Slideshow Viewer's keys, and the keyboard goes along to the
    /// slide they choose (the arrows took the keyboard to the widget beside the tile and chose nothing, and the
    /// viewer's keys did nothing while a tile had the keyboard).
    #[test]
    fn a_tile_takes_the_slide_keys() {
        let dir = disccraft_test_support::TempDir::new("tile-keys").unwrap();
        let mut window = window(&dir);
        let project = &window.app.session.project;
        let (show, slides) = project.slideshows.iter().next().unwrap();
        let (show, picture) = (*show, slides.slides[0].asset);
        for _ in 0..2 {
            let add = json!({ "slideshow": show, "asset": picture });
            window
                .app
                .run_command_for("slideshow.addSlide", add)
                .unwrap();
        }
        window.app.select(Selection::Slideshow(show));
        window.app.show_panel(Panel::SlideshowViewer);
        let _ = window.settle();
        let tiles = rows_in(&window, Panel::SlideshowViewer);
        assert_eq!(tiles.len(), 3, "{tiles:?}");
        let slide = |window: &Window| window.app.slide_focus.map(|(_, index)| index);
        window.ask_of(tiles[0].0, Action::Focus);
        let _ = window.press(Key::ArrowRight, Modifiers::NONE);
        assert_eq!(slide(&window), Some(1));
        assert_eq!(keyboard(&window), tiles[1].1);
        let _ = window.press(Key::End, Modifiers::NONE);
        assert_eq!(slide(&window), Some(2));
        assert_eq!(keyboard(&window), tiles[2].1);
        let _ = window.press(Key::Home, Modifiers::NONE);
        assert_eq!(
            (slide(&window), keyboard(&window)),
            (Some(0), tiles[0].1.clone())
        );
    }

    /// The node told of under `name`, of a row's role.
    fn row_named(window: &Window, name: &str) -> Option<NodeId> {
        let told = window.told().iter();
        let mut rows =
            told.filter(|(_, node)| matches!(node.role(), Role::TreeItem | Role::ListItem));
        rows.find(|(_, node)| node.label() == Some(name))
            .map(|(id, _)| *id)
    }

    /// M6.1187: while a row of a list has the keyboard, the window's keys work on what is chosen, as after a click on
    /// the row: Delete clears it, Ctrl+Z undoes, Ctrl+D duplicates. (They did nothing: the keys were the row's, as if it
    /// were a field typed in.) Space stays the row's: it presses the row, and does not play.
    #[test]
    fn a_row_with_the_keyboard_leaves_the_window_keys() {
        let dir = disccraft_test_support::TempDir::new("row-window-keys").unwrap();
        let mut window = window(&dir);
        let menus = |window: &Window| window.app.session.project.menus.len();
        let before = menus(&window);
        let row = row_named(&window, "No Buttons, Menu").unwrap();
        window.ask_of(row, Action::Focus);
        // Nothing chosen first: Ctrl+Space adds the row to what is chosen (M6.1269).
        window.app.select(Selection::None);
        let _ = window.press(Key::Space, Modifiers::COMMAND);
        assert_eq!(keyboard(&window), "No Buttons, Menu");
        assert!(matches!(window.app.selection, Selection::Menu(_)));
        let _ = window.press(Key::Delete, Modifiers::NONE);
        assert_eq!(menus(&window), before - 1, "Delete");
        let _ = window.press(Key::Z, Modifiers::COMMAND);
        assert_eq!(menus(&window), before, "Ctrl+Z");
        // The keyboard back on a row, chosen with the keys.
        let rows = rows_in(&window, Panel::Project);
        let at = rows
            .iter()
            .position(|(_, name, _)| name == "No Buttons, Menu")
            .unwrap();
        window.ask_of(rows[at].0, Action::Focus);
        window.app.select(Selection::None);
        let _ = window.press(Key::Space, Modifiers::COMMAND);
        let _ = window.press(Key::D, Modifiers::COMMAND);
        assert_eq!(menus(&window), before + 1, "Ctrl+D");
        // Space presses the row, as Enter does; the timeline does not play.
        let row = row_named(&window, "Main, Timeline").unwrap();
        window.ask_of(row, Action::Focus);
        let _ = window.press(Key::Space, Modifiers::NONE);
        assert!(matches!(window.app.selection, Selection::Timeline(_)));
        assert!(window.app.playback.is_none(), "Space played");
    }

    /// M6.1187: the Menu Viewer's canvas and the Flowchart's take the keyboard with Ctrl+F6, and their panel's keys
    /// there, as after a press on them: the arrows move the chosen buttons, Delete clears them. (Ctrl+F6 gave the
    /// keyboard to the first control of the panel, and a canvas with it took none of the panel's keys.)
    #[test]
    fn the_canvases_take_their_panels_keys() {
        let dir = disccraft_test_support::TempDir::new("canvas-keys").unwrap();
        let mut window = window(&dir);
        let menu = window.app.viewer_menu().unwrap();
        let buttons = |window: &Window| {
            window
                .app
                .session
                .project
                .menu(menu)
                .unwrap()
                .buttons
                .clone()
        };
        let count = buttons(&window).len();
        window.app.set_button_selection(menu, vec![0]);
        let mut tries = 0;
        while window.app.active_panel != Some(Panel::MenuViewer) && tries < 20 {
            let _ = window.press(Key::F6, Modifiers::COMMAND);
            tries += 1;
        }
        assert_eq!(window.app.active_panel, Some(Panel::MenuViewer));
        assert_eq!(
            focused(&window).map(|(role, _)| role),
            Some(Role::Group),
            "{:?}",
            focused(&window)
        );
        let before = buttons(&window)[0].rect;
        let _ = window.press(Key::ArrowRight, Modifiers::NONE);
        let after = buttons(&window)[0].rect;
        assert_eq!(
            (after.x, after.y),
            (before.x + 1, before.y),
            "→ moves the button"
        );
        assert_eq!(
            focused(&window).map(|(role, _)| role),
            Some(Role::Group),
            "the arrows stay"
        );
        let _ = window.press(Key::Delete, Modifiers::NONE);
        assert_eq!(buttons(&window).len(), count - 1, "Delete");

        // The Flowchart is behind the Monitor in the sweep's layout.
        window.app.show_panel(Panel::Flowchart);
        let _ = window.settle();
        loop {
            let _ = window.press(Key::F6, Modifiers::COMMAND);
            tries += 1;
            if window.app.active_panel == Some(Panel::Flowchart) || tries > 40 {
                break;
            }
        }
        assert_eq!(window.app.active_panel, Some(Panel::Flowchart));
        assert_eq!(
            focused(&window),
            Some((Role::Group, "Flowchart".to_owned()))
        );
    }

    /// Presses Tab (or Shift+Tab) and says the name of what has the keyboard then.
    fn tab(window: &mut Window, back: bool) -> String {
        let modifiers = if back {
            Modifiers::SHIFT
        } else {
            Modifiers::NONE
        };
        let _ = window.press(Key::Tab, modifiers);
        keyboard(window)
    }

    /// M6.1187: a list is one stop of Tab, as a list of Windows is: Tab leaves it from any of its rows, and Shift+Tab
    /// back into it lands on its chosen row. (Tab went through every row.) So for every list drawn by hand: the Project
    /// panel, the Library, the tables of the Menus and Timelines panels, Layers and the slides' tiles.
    #[test]
    fn a_list_is_one_stop_of_tab() {
        let dir = disccraft_test_support::TempDir::new("one-tab-stop").unwrap();
        let mut window = window(&dir);
        // The Project panel: "Main, Timeline" chosen, the keyboard on the first row.
        window.ask_of(row(&window, "Main, Timeline"), Action::Click);
        let rows = rows_in(&window, Panel::Project);
        let names: Vec<String> = rows.iter().map(|(_, name, _)| name.clone()).collect();
        window.ask_of(rows[0].0, Action::Focus);
        let out = tab(&mut window, false);
        assert!(!names.contains(&out), "Tab left the list: {out:?}");
        let back = tab(&mut window, true);
        assert_eq!(back, "Main, Timeline", "Shift+Tab: the chosen row");
        let out = tab(&mut window, true);
        assert!(!names.contains(&out), "Shift+Tab left the list: {out:?}");

        // The other lists: Tab from their first row leaves them.
        let show = more_slides(&mut window);
        let lists: [(Panel, fn(&str) -> bool); 6] = [
            (Panel::Library, |_| true),
            (Panel::Menus, |name| name.ends_with(", Menu")),
            (Panel::Menus, |name| !name.ends_with(", Menu")),
            (Panel::Timelines, |name| name.ends_with(", Timeline")),
            (Panel::Layers, |_| true),
            (Panel::SlideshowViewer, |_| true),
        ];
        for (panel, of_list) in lists {
            if panel == Panel::SlideshowViewer {
                window.app.select(Selection::Slideshow(show));
            }
            window.app.show_panel(panel);
            let _ = window.settle();
            let rows: Vec<(NodeId, String, bool)> = rows_in(&window, panel)
                .into_iter()
                .filter(|(_, name, _)| of_list(name))
                .collect();
            assert!(!rows.is_empty(), "{panel:?}");
            let names: Vec<String> = rows.iter().map(|(_, name, _)| name.clone()).collect();
            window.ask_of(rows[0].0, Action::Focus);
            assert_eq!(keyboard(&window), names[0], "{panel:?}");
            let out = tab(&mut window, false);
            assert!(
                !names.contains(&out) || names.len() == 1,
                "{panel:?}: Tab to {out:?} in {names:?}"
            );
        }
    }

    /// Two more slides in the sweep's slideshow (it has one): its id.
    fn more_slides(window: &mut Window) -> u64 {
        let project = &window.app.session.project;
        let (show, slides) = project.slideshows.iter().next().unwrap();
        let (show, picture) = (*show, slides.slides[0].asset);
        for _ in 0..2 {
            let add = json!({ "slideshow": show, "asset": picture });
            window
                .app
                .run_command_for("slideshow.addSlide", add)
                .unwrap();
        }
        show
    }

    /// M6.1187: Delete clears the slide chosen in the Slideshow Viewer (Edit ▸ Clear), after a click on its tile and
    /// while its tile has the keyboard. (The window's Clear took the key and cleared nothing there.)
    #[test]
    fn delete_clears_the_chosen_slide() {
        let dir = disccraft_test_support::TempDir::new("slide-delete").unwrap();
        let mut window = window(&dir);
        let show = more_slides(&mut window);
        let count = |window: &Window| window.app.session.project.slideshows[&show].slides.len();
        window.app.select(Selection::Slideshow(show));
        window.app.show_panel(Panel::SlideshowViewer);
        let _ = window.settle();
        let tiles = rows_in(&window, Panel::SlideshowViewer);
        let place = |window: &Window, node: NodeId| {
            let mut told = window.told().iter();
            let (_, node) = told.find(|(id, _)| *id == node).unwrap();
            let bounds = node.bounds().unwrap();
            egui::pos2(bounds.x0 as f32 + 8.0, bounds.y0 as f32 + 8.0)
        };
        let _ = window.click_at(place(&window, tiles[1].0), egui::PointerButton::Primary);
        assert_eq!(window.app.slide_focus.map(|(_, index)| index), Some(1));
        let _ = window.press(Key::Delete, Modifiers::NONE);
        assert_eq!(count(&window), 2, "after a click");
        let tiles = rows_in(&window, Panel::SlideshowViewer);
        window.ask_of(tiles[0].0, Action::Focus);
        let _ = window.press(Key::ArrowRight, Modifiers::NONE);
        let _ = window.press(Key::Delete, Modifiers::NONE);
        assert_eq!(count(&window), 1, "with the keyboard");
    }

    /// M6.1221: a subtitle clip clicked in the Timeline Viewer is chosen, and Delete (Edit ▸ Clear) takes it off its
    /// track, as Encore's Clear does with a chosen subtitle clip; Ctrl+Z brings it back, and the track stays when its
    /// last clip goes. On a track whose head the video's trim cut off, the clip that goes is the one clicked (by its
    /// number among the file's subtitles, not among those the track shows); the right-click's Clear takes the one under
    /// the pointer. (Only a whole subtitle track could be deleted.)
    #[test]
    fn delete_clears_the_chosen_subtitle_clip() {
        let dir = disccraft_test_support::TempDir::new("subtitle-clear").unwrap();
        let srt = dir.join("words.srt");
        let words = "1\n00:00:01,000 --> 00:00:02,500\nHello\n\n2\n00:00:03,000 --> 00:00:05,000\nAgain\n\n\
                     3\n00:00:06,000 --> 00:00:08,000\nThird\n";
        std::fs::write(&srt, words).unwrap();
        let mut window = Window::new();
        window.app.language = crate::i18n::Language::En;
        window.ctx.enable_accesskit();
        // The keys pass the UI runtime first, as in the app.
        window.runtime_keys = true;
        let made = window.run("timeline.create", json!({ "name": "Main" }));
        let timeline = disccraft_project::TimelineId(made["timeline"].as_u64().unwrap());
        let asset = window.run("asset.import", json!({ "path": srt }))["asset"]
            .as_u64()
            .unwrap();
        let track = json!({ "timeline": timeline.0, "asset": asset });
        let _ = window.run("timeline.addSubtitleTrack", track);
        window.app.select(Selection::Timeline(timeline));
        window.app.show_panel(Panel::TimelineViewer);
        let _ = window.settle();
        let texts = |window: &mut Window| -> Vec<String> {
            let cues = window.app.subtitle_cues(disccraft_project::AssetId(asset));
            cues.iter().map(|cue| cue.text.clone()).collect()
        };
        let tracks = |window: &Window| {
            let found = window.app.session.project.timeline(timeline);
            found.map_or(0, |found| found.subtitles.len())
        };
        // A clip told of under the canvas: where to click it, and whether it is chosen.
        let clip = |window: &Window, text: &str| {
            let name = format!("{text}, Subtitle 1");
            let told = on_canvas(window, "Main, Timeline");
            let found = told.into_iter().find(|(_, told, _)| *told == name);
            let (node, _, chosen) = found.unwrap_or_else(|| panic!("no clip {name:?}"));
            (inside(window, node), chosen)
        };
        let clear = |window: &mut Window, text: &str| {
            let (at, _) = clip(window, text);
            let _ = window.click_at(at, egui::PointerButton::Primary);
            assert!(clip(window, text).1, "{text} chosen");
            let _ = window.press(Key::Delete, Modifiers::NONE);
        };
        let undo = |window: &mut Window| {
            let _ = window.press(Key::Z, Modifiers::COMMAND);
        };
        clear(&mut window, "Again");
        assert_eq!(texts(&mut window), ["Hello", "Third"]);
        assert_eq!(window.app.cue_focus, None);
        undo(&mut window);
        assert_eq!(texts(&mut window), ["Hello", "Again", "Third"]);
        // Every clip cleared: the track stays, with nothing on it.
        for text in ["Hello", "Again", "Third"] {
            clear(&mut window, text);
        }
        assert!(texts(&mut window).is_empty());
        assert_eq!(tracks(&window), 1);
        for _ in 0..3 {
            undo(&mut window);
        }
        assert_eq!(texts(&mut window), ["Hello", "Again", "Third"]);
        // The video's head trimmed off up to 2.8 s: the track shows "Again" and "Third", 2 s earlier, and not "Hello".
        let second = 254_016_000_000_i64;
        let span = disccraft_project::SubtitleSpan {
            start: disccraft_project::Tick(second * 28 / 10),
            end: None,
            offset: disccraft_project::Tick(-2 * second),
        };
        let found = window.app.session.project.timelines.get_mut(&timeline);
        found.unwrap().subtitles[0].spans = vec![span];
        window.app.subtitle_cache.clear();
        let _ = window.settle();
        clear(&mut window, "Third");
        assert_eq!(texts(&mut window), ["Hello", "Again"]);
        undo(&mut window);
        assert_eq!(texts(&mut window), ["Hello", "Again", "Third"]);
        // The right-click's Clear (M6.1303: Encore's name; it was Clear Subtitle Clip): the clip under the pointer,
        // chosen or not.
        let (at, _) = clip(&window, "Again");
        let _ = window.click_at(at, egui::PointerButton::Secondary);
        let _ = window.click("Clear");
        assert_eq!(texts(&mut window), ["Hello", "Third"]);
    }

    /// M6.1230: Edit ▸ Cut, Copy, Paste and Ripple Delete of the subtitle clip chosen in the Timeline Viewer, and
    /// Duplicate there, by their keys. Paste puts a copy, with its look, at the playhead's frame and chooses it, and
    /// puts none where it would start inside a clip or run into the next; Duplicate (M6.1268, Encore's Duplicate
    /// Track) copies the subtitle track the Monitor shows after the last one, whichever clip is chosen, and shows the
    /// copy; Ripple Delete moves the clips after it up by its length, also on a track whose video's head was trimmed
    /// off; each is one Ctrl+Z. The right-click has Cut, Copy and Ripple Delete of the clip under the pointer (their
    /// names are Encore's since M6.1303). (They did nothing to a subtitle clip.)
    #[test]
    fn subtitle_clips_are_cut_copied_pasted_and_ripple_deleted() {
        let dir = disccraft_test_support::TempDir::new("subtitle-clips").unwrap();
        let srt = dir.join("words.srt");
        let words = "1\n00:00:01,000 --> 00:00:02,500\nHello\n\n2\n00:00:03,000 --> 00:00:05,000\nAgain\n\n\
                     3\n00:00:06,000 --> 00:00:08,000\nThird\n";
        std::fs::write(&srt, words).unwrap();
        let mut window = Window::new();
        window.app.language = crate::i18n::Language::En;
        window.ctx.enable_accesskit();
        window.runtime_keys = true;
        let made = window.run("timeline.create", json!({ "name": "Main" }));
        let timeline = disccraft_project::TimelineId(made["timeline"].as_u64().unwrap());
        let asset = window.run("asset.import", json!({ "path": srt }))["asset"]
            .as_u64()
            .unwrap();
        let track = json!({ "timeline": timeline.0, "asset": asset });
        let _ = window.run("timeline.addSubtitleTrack", track);
        // "Again" has a look of its own, which its copies keep.
        let look = json!({ "asset": asset, "cue": 1, "group": 2, "justify": "right" });
        let _ = window.run("subtitle.setCue", look);
        window.app.select(Selection::Timeline(timeline));
        window.app.show_panel(Panel::TimelineViewer);
        let _ = window.settle();
        // What the track shows: each clip's text and times (to the millisecond).
        let shown = |window: &mut Window| -> Vec<(String, i64, i64)> {
            let cues = window.app.track_cues(timeline, 0);
            let ms = |seconds: f64| (seconds * 1000.0).round() as i64;
            let shown = cues
                .iter()
                .map(|cue| (cue.text.clone(), ms(cue.start), ms(cue.end)));
            shown.collect()
        };
        let three = || {
            vec![
                ("Hello".to_owned(), 1000, 2500),
                ("Again".to_owned(), 3000, 5000),
                ("Third".to_owned(), 6000, 8000),
            ]
        };
        let choose = |window: &mut Window, text: &str| {
            let name = format!("{text}, Subtitle 1");
            let told = on_canvas(window, "Main, Timeline");
            let found = told.into_iter().find(|(_, told, _)| *told == name);
            let (node, _, _) = found.unwrap_or_else(|| panic!("no clip {name:?}"));
            let _ = window.click_at(inside(window, node), egui::PointerButton::Primary);
            assert!(window.app.cue_focus.is_some(), "{text} chosen");
        };
        let event = |window: &mut Window, event: egui::Event| {
            let _ = window.pass(vec![event]);
            let _ = window.settle();
        };
        let playhead = |window: &mut Window, seconds: f64| {
            crate::timeline_view::set_playhead_seconds(&window.ctx, timeline, seconds);
            let _ = window.settle();
        };
        let undo = |window: &mut Window| {
            let _ = window.press(Key::Z, Modifiers::COMMAND);
        };
        assert_eq!(shown(&mut window), three());

        // Copy "Again", Paste at 9 s: a copy on the frame there (9.009 s in NTSC), with its look, chosen.
        choose(&mut window, "Again");
        event(&mut window, egui::Event::Copy);
        playhead(&mut window, 9.0);
        event(&mut window, egui::Event::Paste(String::new()));
        let mut expected = three();
        expected.push(("Again".to_owned(), 9009, 11009));
        assert_eq!(shown(&mut window), expected);
        assert_eq!(window.app.cue_focus, Some((timeline, 0, 3)));
        let pasted = window.app.track_cues(timeline, 0)[3].look;
        assert_eq!(pasted.group, Some(1));
        assert_eq!(
            pasted.justify,
            Some(disccraft_project::SubtitleJustify::Right)
        );
        undo(&mut window);
        assert_eq!(shown(&mut window), three());
        // Not inside "Third", nor where it would run into it.
        for seconds in [7.0, 5.0] {
            playhead(&mut window, seconds);
            event(&mut window, egui::Event::Paste(String::new()));
            assert_eq!(shown(&mut window), three(), "at {seconds} s");
            let refused = "The copied subtitle clip does not fit at the playhead";
            assert_eq!(window.app.status, refused);
        }

        // Duplicate: a second track with the same clips, which the Monitor shows; the first is as it was.
        choose(&mut window, "Hello");
        let _ = window.press(Key::D, Modifiers::COMMAND);
        assert_eq!(shown(&mut window), three());
        let tracks = |window: &Window| {
            let found = window.app.session.project.timeline(timeline);
            found.map_or(0, |found| found.subtitles.len())
        };
        assert_eq!(tracks(&window), 2);
        assert_eq!(window.app.track_cues(timeline, 1).len(), 3);
        assert_eq!(window.app.shown_subtitle(timeline), Some(1));
        undo(&mut window);
        assert_eq!(tracks(&window), 1);

        // Cut "Again", Paste it at 12 s.
        choose(&mut window, "Again");
        event(&mut window, egui::Event::Cut);
        assert_eq!(
            shown(&mut window),
            [
                ("Hello".to_owned(), 1000, 2500),
                ("Third".to_owned(), 6000, 8000)
            ]
        );
        playhead(&mut window, 12.0);
        event(&mut window, egui::Event::Paste(String::new()));
        assert_eq!(
            shown(&mut window).last(),
            Some(&("Again".to_owned(), 12012, 14012))
        );
        undo(&mut window);
        undo(&mut window);
        assert_eq!(shown(&mut window), three());

        // Ripple Delete (Shift+Backspace) of "Again": "Third" moves up its 2 s.
        choose(&mut window, "Again");
        let _ = window.press(Key::Backspace, Modifiers::SHIFT);
        let rippled = [
            ("Hello".to_owned(), 1000, 2500),
            ("Third".to_owned(), 4000, 6000),
        ];
        assert_eq!(shown(&mut window), rippled);
        undo(&mut window);
        assert_eq!(shown(&mut window), three());

        // The video's head trimmed off up to 2.8 s: the track shows "Again" and "Third" 2 s earlier.
        let second = 254_016_000_000_i64;
        let span = disccraft_project::SubtitleSpan {
            start: disccraft_project::Tick(second * 28 / 10),
            end: None,
            offset: disccraft_project::Tick(-2 * second),
        };
        let found = window.app.session.project.timelines.get_mut(&timeline);
        found.unwrap().subtitles[0].spans = vec![span];
        window.app.subtitle_cache.clear();
        let _ = window.settle();
        choose(&mut window, "Again");
        let _ = window.press(Key::Backspace, Modifiers::SHIFT);
        assert_eq!(shown(&mut window), [("Third".to_owned(), 2000, 4000)]);
        let file = window.app.subtitle_cues(disccraft_project::AssetId(asset));
        let file: Vec<String> = file.iter().map(|cue| cue.text.clone()).collect();
        assert_eq!(file, ["Hello", "Third"]);
        undo(&mut window);

        // The right-click: Copy, Cut and Ripple Delete of the clip under the pointer.
        let under = |window: &mut Window, text: &str, item: &str| {
            let name = format!("{text}, Subtitle 1");
            let told = on_canvas(window, "Main, Timeline");
            let found = told.into_iter().find(|(_, told, _)| *told == name);
            let (node, _, _) = found.unwrap_or_else(|| panic!("no clip {name:?}"));
            let _ = window.click_at(inside(window, node), egui::PointerButton::Secondary);
            let _ = window.click(item);
        };
        under(&mut window, "Third", "Copy");
        let copied = window
            .app
            .cue_clipboard
            .as_ref()
            .map(|clip| clip.text.clone());
        assert_eq!(copied.as_deref(), Some("Third"));
        under(&mut window, "Again", "Ripple Delete");
        assert_eq!(shown(&mut window), [("Third".to_owned(), 2000, 4000)]);
        under(&mut window, "Third", "Cut");
        assert!(shown(&mut window).is_empty());
    }

    /// M6.1303: a subtitle clip's right-click is Encore's menu of a subtitle clip: its items in Encore's order and none
    /// of the timeline's, Update Markers from Source and (on a DVD) Fix Gaps greyed out; Paste puts the copy on the
    /// clicked clip's track at the playhead. (It had Cut / Copy / Clear / Ripple Delete Subtitle Clip above the
    /// timeline's items.)
    #[test]
    fn a_subtitle_clips_right_click_is_encores() {
        let dir = disccraft_test_support::TempDir::new("subtitle-clip-menu").unwrap();
        let srt = dir.join("words.srt");
        let words = "1\n00:00:01,000 --> 00:00:02,500\nHello\n\n2\n00:00:03,000 --> 00:00:05,000\nAgain\n\n\
                     3\n00:00:06,000 --> 00:00:08,000\nThird\n";
        std::fs::write(&srt, words).unwrap();
        let mut window = Window::new();
        window.app.language = crate::i18n::Language::En;
        window.ctx.enable_accesskit();
        window.runtime_keys = true;
        let made = window.run("timeline.create", json!({ "name": "Main" }));
        let timeline = disccraft_project::TimelineId(made["timeline"].as_u64().unwrap());
        let asset = window.run("asset.import", json!({ "path": srt }))["asset"]
            .as_u64()
            .unwrap();
        let track = json!({ "timeline": timeline.0, "asset": asset });
        let _ = window.run("timeline.addSubtitleTrack", track);
        window.app.select(Selection::Timeline(timeline));
        window.app.show_panel(Panel::TimelineViewer);
        let _ = window.settle();
        let shown = |window: &mut Window| -> Vec<(String, i64, i64)> {
            let cues = window.app.track_cues(timeline, 0);
            let ms = |seconds: f64| (seconds * 1000.0).round() as i64;
            let shown = cues
                .iter()
                .map(|cue| (cue.text.clone(), ms(cue.start), ms(cue.end)));
            shown.collect()
        };
        let open = |window: &mut Window, text: &str| -> Vec<(String, egui::Rect)> {
            let name = format!("{text}, Subtitle 1");
            let told = on_canvas(window, "Main, Timeline");
            let found = told.into_iter().find(|(_, told, _)| *told == name);
            let (node, _, _) = found.unwrap_or_else(|| panic!("no clip {name:?}"));
            let at = inside(window, node);
            window.click_at(at, egui::PointerButton::Secondary).to_vec()
        };
        let painted = open(&mut window, "Third");
        let items = [
            "Cut",
            "Copy",
            "Paste",
            "Clear",
            "Ripple Delete",
            "Update Markers from Source (Replace All Markers)",
            "Add Subtitle Track…",
            "Delete Subtitle Track",
            "Import Subtitles",
            "Export Subtitles",
            "Fix Gaps",
        ];
        let tops: Vec<f32> = items
            .iter()
            .map(|item| {
                let found = painted.iter().rev().find(|(text, _)| text == item);
                found.map_or_else(|| panic!("no {item:?} in the menu"), |(_, rect)| rect.top())
            })
            .collect();
        assert!(tops.windows(2).all(|two| two[0] < two[1]), "{tops:?}");
        for gone in [
            "Add Chapter Point Here",
            "Set Poster Frame",
            "Preview from Here",
        ] {
            assert!(!painted.iter().any(|(text, _)| text == gone), "{gone}");
        }
        for greyed in [
            "Update Markers from Source (Replace All Markers)",
            "Fix Gaps",
        ] {
            let node = window.told_as(greyed);
            assert!(node.is_some_and(|node| node.is_disabled()), "{greyed}");
        }
        let _ = window.press(Key::Escape, Modifiers::NONE);

        // Copy "Third", then Paste from "Again"'s menu with the playhead at 12 s: a copy on that frame (12.012 s).
        let _ = open(&mut window, "Third");
        let _ = window.click("Copy");
        crate::timeline_view::set_playhead_seconds(&window.ctx, timeline, 12.0);
        let _ = window.settle();
        let _ = open(&mut window, "Again");
        let _ = window.click("Paste");
        assert_eq!(
            shown(&mut window),
            [
                ("Hello".to_owned(), 1000, 2500),
                ("Again".to_owned(), 3000, 5000),
                ("Third".to_owned(), 6000, 8000),
                ("Third".to_owned(), 12012, 14012),
            ]
        );
    }

    /// M6.1354: on an HD Blu-ray title, the subtitle track's header warns of the gaps under five frames and the clips'
    /// edges are marked; Fix Gaps in a subtitle clip's right-click widens every gap of the track on both sides (one undo
    /// step, "Undo Fix Gaps") and says that one could not be fixed (its clip is too short); a right-click where the
    /// track has no clip has Encore's menu of the track with it, and so has that of one of several clips chosen. On a
    /// DVD it is grey and nothing warns.
    #[test]
    fn fix_gaps_widens_the_gaps_of_an_hd_blu_ray_title() {
        let dir = disccraft_test_support::TempDir::new("subtitle-fix-gaps").unwrap();
        let srt = dir.join("words.srt");
        let words = "1\n00:00:01,000 --> 00:00:02,500\nHello\n\n2\n00:00:02,542 --> 00:00:05,000\nAgain\n\n\
                     3\n00:00:05,000 --> 00:00:08,000\nThird\n\n4\n00:00:10,000 --> 00:00:12,000\nLast\n\n\
                     5\n00:00:12,100 --> 00:00:12,300\nTiny\n";
        std::fs::write(&srt, words).unwrap();
        let mut window = Window::new();
        window.app.language = crate::i18n::Language::En;
        window.ctx.enable_accesskit();
        window.runtime_keys = true;
        let made = window.run("timeline.create", json!({ "name": "Main" }));
        let timeline = disccraft_project::TimelineId(made["timeline"].as_u64().unwrap());
        let asset = window.run("asset.import", json!({ "path": srt }))["asset"]
            .as_u64()
            .unwrap();
        let track = json!({ "timeline": timeline.0, "asset": asset });
        let _ = window.run("timeline.addSubtitleTrack", track);
        window.app.select(Selection::Timeline(timeline));
        window.app.show_panel(Panel::TimelineViewer);
        let _ = window.settle();
        let clip = |window: &Window, text: &str| -> egui::Rect {
            let name = format!("{text}, Subtitle 1");
            let told = on_canvas(window, "Main, Timeline");
            let found = told.into_iter().find(|(_, told, _)| *told == name);
            let (node, _, _) = found.unwrap_or_else(|| panic!("no clip {name:?}"));
            let mut told = window.told().iter();
            let (_, node) = told.find(|(id, _)| *id == node).unwrap();
            let bounds = node.bounds().unwrap();
            egui::Rect::from_min_max(
                egui::pos2(bounds.x0 as f32, bounds.y0 as f32),
                egui::pos2(bounds.x1 as f32, bounds.y1 as f32),
            )
        };
        let open = |window: &mut Window, text: &str| {
            let at = clip(window, text).min + egui::vec2(8.0, 8.0);
            let _ = window.click_at(at, egui::PointerButton::Secondary);
        };
        let gaps = |window: &Window| -> Vec<u32> {
            let found = disccraft_build::close_subtitles(&window.app.session.project);
            found.iter().map(|gap| gap.frames).collect()
        };
        let warned = "Clips don't have safe gaps for BD export.";
        // A DVD's title needs no gaps.
        open(&mut window, "Hello");
        let node = window.told_as("Fix Gaps");
        assert!(node.is_some_and(|node| node.is_disabled()));
        let _ = window.press(Key::Escape, Modifiers::NONE);
        assert!(window.told_as(warned).is_none());
        let settings = &mut window.app.session.project.settings;
        settings.kind = disccraft_project::DiscKind::BluRay;
        settings.bd_video = disccraft_project::BdVideo::Hd1080p23;
        let _ = window.settle();
        assert_eq!(gaps(&window), [1, 0, 2]);
        assert!(window.told_as(warned).is_some());
        // Every gap of the track, from the menu of a clip beside none of them: four frames lacking take two from each
        // side, five two and three; "Tiny" (five frames) stays, and its gap stays less.
        let before = window.app.track_cues(timeline, 0);
        open(&mut window, "Hello");
        let _ = window.click("Fix Gaps");
        assert_eq!(gaps(&window), [3]);
        assert_eq!(window.app.session.undo_label(), Some("Fix Gaps"));
        let frame = 1001.0 / 24000.0;
        let after = window.app.track_cues(timeline, 0);
        let moved: Vec<(f64, f64)> = before
            .iter()
            .zip(after.iter())
            .map(|(was, now)| (now.start - was.start, now.end - was.end))
            .map(|(start, end)| ((start / frame).round(), (end / frame).round()))
            .collect();
        assert_eq!(
            moved,
            [
                (0.0, -2.0),
                (2.0, -2.0),
                (3.0, 0.0),
                (0.0, -1.0),
                (0.0, 0.0)
            ]
        );
        let _ = window.settle();
        assert!(window.shows(
            "Some gaps could not be fixed automatically. Those clips are of the minimum allowed duration. Fix them \
             manually."
        ));
        let _ = window.click("OK");
        assert!(window.app.gaps_told.is_none());
        let _ = window.press(Key::Z, Modifiers::COMMAND);
        assert_eq!(gaps(&window), [1, 0, 2]);
        // Where the track has no clip: Encore's menu of the track.
        let (third, last) = (clip(&window, "Third"), clip(&window, "Last"));
        let empty = egui::pos2((third.max.x + last.min.x) / 2.0, last.center().y);
        let _ = window.click_at(empty, egui::PointerButton::Secondary);
        for item in [
            "Paste",
            "Add Subtitle Track…",
            "Delete Subtitle Track",
            "Import Subtitles",
            "Export Subtitles",
        ] {
            assert!(window.told_as(item).is_some(), "{item}");
        }
        let _ = window.click("Fix Gaps");
        assert_eq!(gaps(&window), [3]);
        let _ = window.click("OK");
        // Several clips chosen: the menu of one of them has the track's items too, and Fix Gaps fixes the whole
        // track whichever are chosen, as Encore's.
        let _ = window.press(Key::Z, Modifiers::COMMAND);
        assert_eq!(gaps(&window), [1, 0, 2]);
        let _ = window.click_at(
            clip(&window, "Hello").center(),
            egui::PointerButton::Primary,
        );
        let _ = window.click_with_keys(clip(&window, "Last").center(), Modifiers::SHIFT);
        assert_eq!(window.app.chosen_clips(timeline).len(), 2);
        open(&mut window, "Last");
        assert_eq!(window.app.chosen_clips(timeline).len(), 2);
        let _ = window.click("Fix Gaps");
        assert_eq!(gaps(&window), [3]);
        let _ = window.click("OK");
        // The header's has it too, with the gap left; it is grey once no gap is less.
        let _ = window.right_click("Subtitle 1:");
        let node = window.told_as("Fix Gaps");
        assert!(node.is_some_and(|node| !node.is_disabled()));
        let _ = window.press(Key::Escape, Modifiers::NONE);
        let _ = window.press(Key::Escape, Modifiers::NONE);
        let own = window
            .app
            .session
            .project
            .timeline(timeline)
            .unwrap()
            .subtitles[0]
            .asset;
        let _ = window.run("subtitle.removeCue", json!({ "asset": own.0, "cue": 4 }));
        let _ = window.settle();
        assert!(gaps(&window).is_empty());
        assert!(window.told_as(warned).is_none());
        open(&mut window, "Hello");
        let node = window.told_as("Fix Gaps");
        assert!(node.is_some_and(|node| node.is_disabled()));
    }

    /// M6.1242: Encore's subtitle tracks are each their own. A duplicated timeline's track shows the same subtitle file,
    /// and Delete, Ripple Delete and Paste on a clip chosen on one timeline change only that one: its track gets a copy
    /// of the file's subtitles of its own ("words 2" in the Project panel), the next edit goes to that copy, and one
    /// Ctrl+Z takes back an edit with the copy it made. A track whose file no other track shows is edited as before.
    /// (Delete took the clip off both timelines, and so did Ripple Delete.)
    #[test]
    fn subtitle_clip_edits_stay_on_their_track() {
        let dir = disccraft_test_support::TempDir::new("subtitle-own").unwrap();
        let srt = dir.join("words.srt");
        let words = "1\n00:00:01,000 --> 00:00:02,500\nHello\n\n2\n00:00:03,000 --> 00:00:05,000\nAgain\n\n\
                     3\n00:00:06,000 --> 00:00:08,000\nThird\n";
        std::fs::write(&srt, words).unwrap();
        let mut window = Window::new();
        window.app.language = crate::i18n::Language::En;
        window.ctx.enable_accesskit();
        window.runtime_keys = true;
        let made = window.run("timeline.create", json!({ "name": "Main" }));
        let main = disccraft_project::TimelineId(made["timeline"].as_u64().unwrap());
        let asset = window.run("asset.import", json!({ "path": srt }))["asset"]
            .as_u64()
            .unwrap();
        let track = json!({ "timeline": main.0, "asset": asset });
        let _ = window.run("timeline.addSubtitleTrack", track);
        // M6.1444: the copy is "Main copy", as Encore names a duplicate (it was "Main 2").
        let copied = window.run(
            "project.duplicate",
            json!({ "kind": "timeline", "id": main.0 }),
        );
        let twin = disccraft_project::TimelineId(copied["id"].as_u64().unwrap());
        // What a timeline's track shows: each clip's text and times (to the millisecond); and its asset.
        let shown =
            |window: &mut Window, on: disccraft_project::TimelineId| -> Vec<(String, i64, i64)> {
                let cues = window.app.track_cues(on, 0);
                let ms = |seconds: f64| (seconds * 1000.0).round() as i64;
                let shown = cues
                    .iter()
                    .map(|cue| (cue.text.clone(), ms(cue.start), ms(cue.end)));
                shown.collect()
            };
        let asset_of = |window: &Window, on: disccraft_project::TimelineId| {
            window.app.session.project.timeline(on).unwrap().subtitles[0]
                .asset
                .0
        };
        let assets = |window: &Window| window.app.session.project.assets.len();
        let three = || {
            vec![
                ("Hello".to_owned(), 1000, 2500),
                ("Again".to_owned(), 3000, 5000),
                ("Third".to_owned(), 6000, 8000),
            ]
        };
        let open = |window: &mut Window, on: disccraft_project::TimelineId| {
            window.app.select(Selection::Timeline(on));
            window.app.show_panel(Panel::TimelineViewer);
            let _ = window.settle();
        };
        let choose = |window: &mut Window, canvas: &str, text: &str| {
            let name = format!("{text}, Subtitle 1");
            let told = on_canvas(window, canvas);
            let found = told.into_iter().find(|(_, told, _)| *told == name);
            let (node, _, _) = found.unwrap_or_else(|| panic!("no clip {name:?} on {canvas}"));
            let _ = window.click_at(inside(window, node), egui::PointerButton::Primary);
            assert!(window.app.cue_focus.is_some(), "{text} chosen");
        };
        let undo = |window: &mut Window| {
            let _ = window.press(Key::Z, Modifiers::COMMAND);
        };
        open(&mut window, main);
        assert_eq!(asset_of(&window, twin), asset);

        // Delete "Again" on Main: the copy timeline still shows it.
        choose(&mut window, "Main, Timeline", "Again");
        let _ = window.press(Key::Delete, Modifiers::NONE);
        let without = [
            ("Hello".to_owned(), 1000, 2500),
            ("Third".to_owned(), 6000, 8000),
        ];
        assert_eq!(shown(&mut window, main), without);
        assert_eq!(shown(&mut window, twin), three());
        let copy = asset_of(&window, main);
        assert_ne!(copy, asset);
        assert_eq!(asset_of(&window, twin), asset);
        let named = &window.app.session.project.assets[&disccraft_project::AssetId(copy)].name;
        assert_eq!(named, "words 2");
        // The next edit goes to the same copy.
        choose(&mut window, "Main, Timeline", "Hello");
        let _ = window.press(Key::Delete, Modifiers::NONE);
        assert_eq!(shown(&mut window, main), [("Third".to_owned(), 6000, 8000)]);
        assert_eq!((asset_of(&window, main), assets(&window)), (copy, 2));
        // Now Main copy's file is its own: an edit there makes no copy, and Main keeps what it has.
        open(&mut window, twin);
        choose(&mut window, "Main copy, Timeline", "Third");
        let _ = window.press(Key::Delete, Modifiers::NONE);
        assert_eq!(shown(&mut window, twin)[..], three()[..2]);
        assert_eq!((asset_of(&window, twin), assets(&window)), (asset, 2));
        assert_eq!(shown(&mut window, main), [("Third".to_owned(), 6000, 8000)]);
        for _ in 0..3 {
            undo(&mut window);
        }
        assert_eq!(shown(&mut window, main), three());
        assert_eq!((asset_of(&window, main), assets(&window)), (asset, 1));

        // Ripple Delete (Shift+Backspace) of "Again" on Main copy: "Third" moves up there only.
        choose(&mut window, "Main copy, Timeline", "Again");
        let _ = window.press(Key::Backspace, Modifiers::SHIFT);
        let rippled = [
            ("Hello".to_owned(), 1000, 2500),
            ("Third".to_owned(), 4000, 6000),
        ];
        assert_eq!(shown(&mut window, twin), rippled);
        assert_eq!(shown(&mut window, main), three());
        undo(&mut window);
        assert_eq!(assets(&window), 1);

        // Copy "Again" and Paste it at 9 s on Main copy.
        choose(&mut window, "Main copy, Timeline", "Again");
        let _ = window.pass(vec![egui::Event::Copy]);
        crate::timeline_view::set_playhead_seconds(&window.ctx, twin, 9.0);
        let _ = window.settle();
        let _ = window.pass(vec![egui::Event::Paste(String::new())]);
        let _ = window.settle();
        assert_eq!(shown(&mut window, twin).len(), 4);
        assert_eq!(shown(&mut window, main), three());
        undo(&mut window);
        assert_eq!(shown(&mut window, twin), three());
        assert_eq!(assets(&window), 1);
    }

    /// Where to click the thing told of as `node`: inside its top left corner.
    fn inside(window: &Window, node: NodeId) -> egui::Pos2 {
        let mut told = window.told().iter();
        let (_, node) = told.find(|(id, _)| *id == node).unwrap();
        let bounds = node.bounds().unwrap();
        egui::pos2(bounds.x0 as f32 + 8.0, bounds.y0 as f32 + 8.0)
    }

    /// M6.1194: Enter in the Project panel opens the chosen item in its viewer, as a double-click does (Encore's help:
    /// "Open selected asset", Enter or Return; "Open asset", double-click): the viewer comes forward also when the item
    /// was chosen already, from the panel pressed last and from the row with the keyboard. Space only chooses. (Enter
    /// chose what was chosen already, and nothing came forward; so did a double-click.) M6.1584: a timeline and a
    /// slideshow opened bring the Monitor forward too, as Encore's double-click (docs/encore-behavior.md 9.139; the Menu
    /// Viewer stayed in front of it). M6.1590: a click chooses the item and leaves the viewers as they are, as Encore's
    /// (9.140; its viewer came forward).
    #[test]
    fn enter_opens_the_chosen_item() {
        let dir = disccraft_test_support::TempDir::new("enter-opens").unwrap();
        let mut window = window(&dir);
        let timeline = |window: &Window| window.app.panel_front(Panel::TimelineViewer);
        let monitor = |window: &Window| window.app.panel_front(Panel::Monitor);
        let behind = |window: &mut Window| {
            // The Slideshow Viewer shares the Timeline Viewer's group, the Menu Viewer the Monitor's.
            window.app.show_panel(Panel::SlideshowViewer);
            window.app.show_panel(Panel::MenuViewer);
            window.app.active_panel = Some(Panel::Project);
            let _ = window.settle();
            assert!(
                !timeline(window),
                "the Slideshow Viewer before the Timeline Viewer"
            );
            assert!(!monitor(window), "the Menu Viewer before the Monitor");
        };
        let row = row_named(&window, "Main, Timeline").unwrap();
        let at = inside(&window, row);
        behind(&mut window);
        let _ = window.click_at(at, egui::PointerButton::Primary);
        assert!(matches!(window.app.selection, Selection::Timeline(_)));
        assert!(
            !timeline(&window),
            "a click on a timeline leaves the viewers"
        );
        assert!(
            !monitor(&window),
            "a click on a timeline: the Menu Viewer stays"
        );
        behind(&mut window);
        let _ = window.press(Key::Enter, Modifiers::NONE);
        assert!(timeline(&window), "Enter in the panel pressed last");
        assert!(
            monitor(&window),
            "Enter in the panel pressed last: the Monitor"
        );
        behind(&mut window);
        window.ask_of(row, Action::Focus);
        let _ = window.press(Key::Space, Modifiers::NONE);
        assert!(!timeline(&window), "Space only chooses");
        assert!(
            !monitor(&window),
            "Space only chooses: the Menu Viewer stays"
        );
        let _ = window.press(Key::Enter, Modifiers::NONE);
        assert!(timeline(&window), "Enter on the row with the keyboard");
        assert!(monitor(&window), "Enter on the row: the Monitor");
        behind(&mut window);
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let twice = vec![
            egui::Event::PointerMoved(at),
            button(true),
            button(false),
            button(true),
            button(false),
        ];
        let _ = window.pass(twice);
        let _ = window.settle();
        assert!(timeline(&window), "a double-click on the chosen row");
        assert!(
            monitor(&window),
            "a double-click on the chosen row: the Monitor"
        );
        assert!(matches!(window.app.selection, Selection::Timeline(_)));
        // A slideshow's double-click: its viewer and the Monitor.
        window.app.show_panel(Panel::MenuViewer);
        let _ = window.settle();
        let row = row_named(&window, "Photos, Slideshow").unwrap();
        let _ = window.pass(self::twice(inside(&window, row)));
        let _ = window.settle();
        assert!(matches!(window.app.selection, Selection::Slideshow(_)));
        assert!(window.app.panel_front(Panel::SlideshowViewer));
        assert!(monitor(&window), "a slideshow's double-click: the Monitor");
    }

    /// M6.1194: a double-click on a menu in the Menus panel opens it in the Menu Viewer (Encore's help: "double-click
    /// the menu to open it in the Menu Viewer"), also when it was chosen already. A timeline's in the Timelines panel
    /// likewise. M6.1590, as Encore's (docs/encore-behavior.md 9.140): a click and the arrows choose it and leave the
    /// viewers as they are (its viewer came forward), and the timeline's double-click brings the Monitor forward too.
    #[test]
    fn a_double_click_in_the_menus_panel_opens_the_menu() {
        let dir = disccraft_test_support::TempDir::new("menus-double-click").unwrap();
        let mut window = window(&dir);
        // A second menu for the arrows to step to.
        let _ = window.run("menu.create", json!({ "name": "Second" }));
        let twice = |at: egui::Pos2| {
            let button = |pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            vec![
                egui::Event::PointerMoved(at),
                button(true),
                button(false),
                button(true),
                button(false),
            ]
        };
        for (panel, kind, viewer, other) in [
            // (The Monitor shares the Menu Viewer's group, the Slideshow Viewer the Timeline Viewer's.)
            (Panel::Menus, ", Menu", Panel::MenuViewer, Panel::Monitor),
            (
                Panel::Timelines,
                ", Timeline",
                Panel::TimelineViewer,
                Panel::SlideshowViewer,
            ),
        ] {
            window.app.show_panel(panel);
            let _ = window.settle();
            let rows = rows_in(&window, panel);
            let (row, name, _) = rows
                .iter()
                .find(|(_, name, _)| name.ends_with(kind))
                .unwrap()
                .clone();
            let at = inside(&window, row);
            let timeline = viewer == Panel::TimelineViewer;
            window.app.show_panel(other);
            if timeline {
                window.app.show_panel(Panel::MenuViewer);
            }
            window.app.show_panel(panel);
            let _ = window.settle();
            assert!(!window.app.panel_front(viewer), "{name}: behind");
            let _ = window.click_at(at, egui::PointerButton::Primary);
            let clicked = window.app.selection;
            assert_ne!(clicked, Selection::None, "{name}: chosen");
            assert!(!window.app.panel_front(viewer), "{name}: a click leaves it");
            // The arrows choose the next row and back, and leave it too (the keyboard on the row clicked).
            window.ask_of(row, Action::Focus);
            let mut chosen = Vec::new();
            for key in [Key::ArrowDown, Key::ArrowUp] {
                let _ = window.press(key, Modifiers::NONE);
                chosen.push(window.app.selection);
                assert!(!window.app.panel_front(viewer), "{name}: {key:?} leaves it");
            }
            assert!(
                chosen.iter().any(|one| *one != clicked),
                "{name}: the arrows chose {chosen:?}"
            );
            let _ = window.pass(twice(at));
            let _ = window.settle();
            assert!(
                window.app.panel_front(viewer),
                "{name}: a double-click opens it"
            );
            if timeline {
                assert!(
                    window.app.panel_front(Panel::Monitor),
                    "{name}: the Monitor"
                );
            }
        }
    }

    /// M6.1590, as Encore's (docs/encore-behavior.md 9.140): a double-click on a timeline's or a slideshow's box in the
    /// Flowchart opens it in its viewer with the Monitor in front (the Flowchart, in the Monitor's group, goes behind);
    /// a click chooses it only. Before, only its viewer came forward. M6.1652: its viewer is the panel in use after, as
    /// Encore's (9.150; the Flowchart stayed in use. The tray's items: context_menu_tests).
    #[test]
    fn a_double_click_in_the_flowchart_opens_with_the_monitor() {
        let dir = disccraft_test_support::TempDir::new("flow-double-click").unwrap();
        let mut window = window(&dir);
        for (name, viewer, other) in [
            (
                "Main, Timeline",
                Panel::TimelineViewer,
                Panel::SlideshowViewer,
            ),
            (
                "Photos, Slideshow",
                Panel::SlideshowViewer,
                Panel::TimelineViewer,
            ),
        ] {
            window.app.show_panel(other);
            window.app.show_panel(Panel::Flowchart);
            // Every box in sight.
            window.app.flow_zoom = 0.5;
            let _ = window.settle();
            let (id, ..) = on_canvas(&window, "Flowchart")
                .into_iter()
                .find(|(_, told, _)| told == name)
                .unwrap_or_else(|| panic!("no {name}"));
            let at = inside(&window, id);
            let _ = window.click_at(at, egui::PointerButton::Primary);
            assert_ne!(window.app.selection, Selection::None, "{name}: chosen");
            assert!(
                window.app.panel_front(Panel::Flowchart),
                "{name}: a click leaves the Flowchart"
            );
            assert!(
                !window.app.panel_front(viewer),
                "{name}: a click leaves its viewer"
            );
            let _ = window.pass(twice(at));
            let _ = window.settle();
            assert!(
                window.app.panel_front(viewer),
                "{name}: a double-click opens it"
            );
            assert!(
                window.app.panel_front(Panel::Monitor),
                "{name}: the Monitor"
            );
            assert_eq!(
                window.app.active_panel,
                Some(viewer),
                "{name}: its viewer in use"
            );
        }
    }

    /// A double-click at `at`: two presses and releases in one pass.
    fn twice(at: egui::Pos2) -> Vec<egui::Event> {
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        vec![
            egui::Event::PointerMoved(at),
            button(true),
            button(false),
            button(true),
            button(false),
        ]
    }

    /// The middle of the thing told of as `node`.
    fn middle(window: &Window, node: NodeId) -> egui::Pos2 {
        let mut told = window.told().iter();
        let (_, node) = told.find(|(id, _)| *id == node).unwrap();
        let bounds = node.bounds().unwrap();
        egui::pos2(
            ((bounds.x0 + bounds.x1) / 2.0) as f32,
            ((bounds.y0 + bounds.y1) / 2.0) as f32,
        )
    }

    /// The middle of the name `name` shown on the row told of as `node` (a row is as wide as all its columns, which
    /// can go on under the panel beside it, so its middle can be outside the panel).
    fn on_name(window: &Window, node: NodeId, name: &str) -> egui::Pos2 {
        let mut told = window.told().iter();
        let (_, node) = told.find(|(id, _)| *id == node).unwrap();
        let bounds = node.bounds().unwrap();
        let (top, bottom) = (bounds.y0 as f32, bounds.y1 as f32);
        let shown = window.shown.iter();
        let on_row =
            shown.filter(|(text, rect)| text == name && (top..bottom).contains(&rect.center().y));
        // (The first from the left: the panel's, before any beside it.)
        let (_, rect) = on_row
            .min_by(|a, b| a.1.left().total_cmp(&b.1.left()))
            .unwrap();
        rect.center()
    }

    /// The sweep's project with a folder "Extras" holding the timeline "Main": the folder's id and the timeline's.
    fn with_folder(window: &mut Window) -> (u64, disccraft_project::TimelineId) {
        let made = window.run("project.createFolder", json!({ "name": "Extras" }));
        let folder = made["folder"].as_u64().unwrap();
        let project = &window.app.session.project;
        let main = project.timelines.values().find(|item| item.name == "Main");
        let main = main.unwrap().id;
        let _ = window.run(
            "project.moveToFolder",
            json!({ "id": main.0, "folder": folder }),
        );
        let _ = window.settle();
        (folder, main)
    }

    /// M6.1197: a click on a folder of the Project panel chooses it, a double-click and Enter open and close it, ← and →
    /// close and open the chosen one, and its triangle shows or hides what is in it, as Encore's help has it ("Select a
    /// folder in the Project panel"; "Open/close folders: Double-click"; "Close selected folder: Left Arrow"; "Click the
    /// triangle to the left of the folder icon"). The keys of the list go through the folders too. (A click opened or
    /// closed it, a double-click renamed it, and a folder could not be chosen.)
    #[test]
    fn a_click_chooses_a_folder_and_a_double_click_opens_it() {
        let dir = disccraft_test_support::TempDir::new("folder-chosen").unwrap();
        let mut window = window(&dir);
        let (folder, main) = with_folder(&mut window);
        let state = |window: &Window| {
            let node = window.told_as("Extras, Folder").unwrap();
            (node.is_selected(), node.is_expanded())
        };
        let row = row(&window, "Extras, Folder");
        let at = on_name(&window, row, "Extras");
        let _ = window.click_at(at, egui::PointerButton::Primary);
        assert_eq!(window.app.selection, Selection::Folder(folder));
        assert_eq!(
            state(&window),
            (Some(true), Some(true)),
            "a click chooses it"
        );
        assert_eq!(window.app.active_panel, Some(Panel::Project));
        let _ = window.pass(twice(at));
        let _ = window.settle();
        assert_eq!(state(&window), (Some(true), Some(false)), "a double-click");
        assert!(window.app.renaming_folder.is_none(), "and no name typed");
        let _ = window.press(Key::Enter, Modifiers::NONE);
        assert_eq!(state(&window).1, Some(true), "Enter in the panel");
        let _ = window.press(Key::ArrowLeft, Modifiers::NONE);
        assert_eq!(state(&window).1, Some(false), "← closes the chosen folder");
        let _ = window.press(Key::ArrowRight, Modifiers::NONE);
        assert_eq!(state(&window).1, Some(true), "→ opens it");

        // Its triangle (told of by the folder's name) shows or hides what is in it, and chooses nothing.
        let _ = window.click_at(
            on_name(
                &window,
                row_named(&window, "Main, Timeline").unwrap(),
                "Main",
            ),
            egui::PointerButton::Primary,
        );
        assert_eq!(window.app.selection, Selection::Timeline(main));
        let triangle = window
            .told()
            .iter()
            .find(|(_, node)| node.label() == Some("Extras") && node.role() == Role::Button);
        let triangle = triangle.map(|(id, _)| *id).unwrap();
        let _ = window.click_at(middle(&window, triangle), egui::PointerButton::Primary);
        assert_eq!(state(&window), (Some(false), Some(false)), "the triangle");
        assert_eq!(window.app.selection, Selection::Timeline(main));

        // The list's keys: Home goes to the first row, the playlist "All" (M6.1304: as Encore's, the folder is sorted
        // by its name among the items, not first); with the keyboard on the folder's row Space chooses it and Enter
        // opens it.
        let all = window.app.session.project.playlists.values();
        let all = all
            .filter(|list| list.name == "All")
            .map(|list| list.id)
            .next();
        let _ = window.press(Key::Home, Modifiers::NONE);
        assert_eq!(
            Some(window.app.selection),
            all.map(Selection::Playlist),
            "Home"
        );
        window.app.select(Selection::Timeline(main));
        let _ = window.settle();
        window.ask_of(row_named(&window, "Extras, Folder").unwrap(), Action::Focus);
        let _ = window.press(Key::Space, Modifiers::NONE);
        assert_eq!(window.app.selection, Selection::Folder(folder), "Space");
        assert_eq!(state(&window), (Some(true), Some(false)));
        let _ = window.press(Key::Enter, Modifiers::NONE);
        assert_eq!(state(&window), (Some(true), Some(true)), "Enter on the row");
    }

    /// M6.1197: the chosen folder is renamed with Edit ▸ Rename (Encore's help: "Select a folder in the Project panel,
    /// and then choose Edit > Rename") and in its sheet in the Properties panel; Delete takes it away with what is in it
    /// (M6.1269, as Encore clears a folder; it went up to the root), and Undo brings it back as it was. Copy and
    /// Duplicate are grey for it. While something outside the folder uses an asset in it, nothing goes, and the status
    /// bar says why (Encore refuses it too).
    #[test]
    fn a_chosen_folder_is_renamed_and_cleared() {
        let dir = disccraft_test_support::TempDir::new("folder-cleared").unwrap();
        let mut window = window(&dir);
        let (folder, main) = with_folder(&mut window);
        let at = on_name(&window, row(&window, "Extras, Folder"), "Extras");
        let _ = window.click_at(at, egui::PointerButton::Primary);
        assert_eq!(window.app.selection, Selection::Folder(folder));
        assert!(window.app.copyable_item(window.app.selection).is_none());

        window.app.show_panel(Panel::Properties);
        let _ = window.settle();
        let bodies = window.app.panel_bodies.iter();
        let mut properties = bodies.filter(|(panel, _)| *panel == Panel::Properties);
        let (_, body) = *properties.next().expect("the Properties panel");
        let titled = window
            .shown
            .iter()
            .any(|(text, rect)| text == "Folder" && body.contains(rect.center()));
        assert!(titled, "the folder's sheet");
        window.app.rename_selection("Bonus");
        let name = |window: &Window| window.app.session.project.folders[&folder].name.clone();
        assert_eq!(name(&window), "Bonus");

        // Edit ▸ Rename: the name is typed in the folder's row.
        window.app.start_rename();
        let _ = window.settle();
        assert_eq!(
            window.app.renaming_folder,
            Some((folder, "Bonus".to_owned()))
        );
        let _ = window.press(Key::Escape, Modifiers::NONE);
        assert!(window.app.renaming_folder.is_none());

        // Delete in the Project panel: with the timeline in it (M6.1307: once asked about it, as Encore asks).
        window.app.active_panel = Some(Panel::Project);
        let _ = window.press(Key::Delete, Modifiers::NONE);
        assert!(window.app.pending_removal.is_some(), "asked first");
        let _ = window.click(tl!("Yes"));
        let project = &window.app.session.project;
        assert!(project.folders.is_empty(), "the folder went");
        assert!(project.timeline(main).is_none(), "with what was in it");
        assert_eq!(window.app.selection, Selection::None);
        let _ = window.press(Key::Z, Modifiers::COMMAND);
        let project = &window.app.session.project;
        assert_eq!(project.folder_of(main.0), Some(folder), "undone");
        assert!(project.timeline(main).is_some());

        // The timeline's video in the folder, the timeline outside: nothing goes.
        let video = project.timeline(main).map(|line| line.videos()[0]).unwrap();
        let _ = window.run(
            "project.moveToFolder",
            json!({ "id": video.0, "folder": folder }),
        );
        let _ = window.run(
            "project.moveToFolder",
            json!({ "id": main.0, "folder": null }),
        );
        // (M6.1568: once the files are read, as a user who sees them is: when they were read after the press, on a busy
        // computer, the check made then said that the damaged video cannot be read, over what the press said.)
        let _ = window.settle_media();
        window.app.select(Selection::Folder(folder));
        window.app.active_panel = Some(Panel::Project);
        let _ = window.press(Key::Delete, Modifiers::NONE);
        let project = &window.app.session.project;
        assert!(project.folders.contains_key(&folder), "in use");
        assert!(project.assets.contains_key(&video));
        assert!(window.app.status.contains("Main"), "{}", window.app.status);
    }

    /// M6.1197: a new folder goes where the chosen row is (Encore's help: "To create a folder at a specific level of the
    /// hierarchy, select an item currently at that level, and then choose File > New > Folder"): beside a chosen item,
    /// inside a chosen folder, at the root with nothing chosen. (It always went to the root.)
    #[test]
    fn a_new_folder_goes_where_the_chosen_row_is() {
        let dir = disccraft_test_support::TempDir::new("folder-where").unwrap();
        let mut window = window(&dir);
        let (folder, main) = with_folder(&mut window);
        let new_folder = |window: &mut Window, chosen: Selection| {
            window.app.select(chosen);
            // (From the Project panel: M6.1269, File ▸ New ▸ Folder is grey elsewhere.)
            window.app.active_panel = Some(Panel::Project);
            let before: Vec<u64> = window.app.session.project.folders.keys().copied().collect();
            let _ = window.press(Key::N, Modifiers::COMMAND.plus(Modifiers::SHIFT));
            // M6.1304: named in the New Folder Name dialog first, as in Encore.
            let _ = window.settle();
            let _ = window.click("OK");
            let folders = &window.app.session.project.folders;
            let made = folders.values().find(|item| !before.contains(&item.id));
            made.expect("a new folder").parent
        };
        assert_eq!(
            new_folder(&mut window, Selection::Timeline(main)),
            Some(folder),
            "beside the chosen item"
        );
        assert_eq!(
            new_folder(&mut window, Selection::Folder(folder)),
            Some(folder),
            "inside the chosen folder"
        );
        assert_eq!(
            new_folder(&mut window, Selection::None),
            None,
            "at the root"
        );
    }

    /// A click at `at` with `held` held (as the platform sends it: the held keys first).
    fn click_holding(window: &mut Window, at: egui::Pos2, held: Modifiers) {
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: held,
        };
        let _ = window.pass(vec![
            egui::Event::ModifiersChanged(held),
            egui::Event::PointerMoved(at),
            button(true),
        ]);
        let _ = window.pass(vec![button(false)]);
        let _ = window.pass(vec![egui::Event::ModifiersChanged(Modifiers::NONE)]);
        let _ = window.settle();
    }

    /// M6.1269: rows of the Project panel are chosen together, as in Encore and a list of Windows: Ctrl+click adds a row
    /// or takes it away, Shift+click chooses the rows from the one clicked last without Shift, folders too, and the
    /// rows are told as chosen; Properties tells rows of different kinds, and a click on a chosen row keeps them
    /// (what is then done to them: [`chosen_rows_go_together`]). (One row only could be chosen.)
    #[test]
    fn rows_are_chosen_together() {
        let dir = disccraft_test_support::TempDir::new("rows-together").unwrap();
        let (mut window, folder, main, one, two) = two_picked_menus(&dir);
        let click = click_named_row;
        let told = chosen_rows_told;
        click(&mut window, "Picked A", "Menu", Modifiers::NONE);
        assert_eq!(window.app.project_chosen(), vec![one]);
        click(&mut window, "Picked B", "Menu", Modifiers::COMMAND);
        assert_eq!(window.app.project_chosen(), vec![one, two], "Ctrl adds");
        assert_eq!(window.app.selection, two);
        assert_eq!(told(&window), ["Picked A, Menu", "Picked B, Menu"]);
        click(&mut window, "Extras", "Folder", Modifiers::COMMAND);
        let extras = Selection::Folder(folder);
        assert_eq!(window.app.project_chosen(), vec![one, two, extras]);
        click(&mut window, "Picked A", "Menu", Modifiers::COMMAND);
        assert_eq!(
            window.app.project_chosen(),
            vec![two, extras],
            "Ctrl takes it away"
        );
        assert_eq!(window.app.selection, extras);

        // Rows of different kinds: Properties says so (Encore's "Mixed Selection").
        window.app.show_panel(Panel::Properties);
        let _ = window.settle();
        let shown = |window: &Window, text: &str| window.shown.iter().any(|(item, _)| item == text);
        assert!(shown(&window, "Mixed Selection"));
        assert!(shown(&window, "Objects of different types are selected"));
        window.app.show_panel(Panel::Project);
        let _ = window.settle();

        // Shift: from the row clicked last without it (Ctrl's counts) to the row clicked, as listed.
        click(&mut window, "Picked A", "Menu", Modifiers::NONE);
        assert_eq!(window.app.project_chosen(), vec![one], "a click alone");
        click(&mut window, "Extras", "Folder", Modifiers::SHIFT);
        let listed: Vec<String> = rows_in(&window, Panel::Project)
            .into_iter()
            .map(|(_, name, _)| name)
            .collect();
        let at = |name: &str| listed.iter().position(|row| row == name).unwrap();
        let (from, to) = (at("Extras, Folder"), at("Picked A, Menu"));
        assert_eq!(told(&window), listed[from.min(to)..=from.max(to)].to_vec());
        assert!(
            window
                .app
                .project_chosen()
                .contains(&Selection::Timeline(main))
        );
        assert_eq!(window.app.selection, extras);
        // A click on one of them leaves them chosen, as in Encore; it is the one Properties shows.
        let span = window.app.project_chosen();
        click(&mut window, "Picked A", "Menu", Modifiers::NONE);
        assert_eq!(window.app.project_chosen(), span);
        assert_eq!(window.app.selection, one);
    }

    /// The window of [`rows_are_chosen_together`] and [`chosen_rows_go_together`]: the folder "Extras" holding the
    /// timeline "Main" (as [`with_folder`] makes them), and two menus, "Picked A" and "Picked B", at the top.
    fn two_picked_menus(
        dir: &disccraft_test_support::TempDir,
    ) -> (
        Window,
        u64,
        disccraft_project::TimelineId,
        Selection,
        Selection,
    ) {
        let mut window = window(dir);
        let (folder, main) = with_folder(&mut window);
        let made = |window: &mut Window, name: &str| {
            let made = window.run("menu.create", json!({ "name": name }));
            Selection::Menu(disccraft_project::MenuId(made["menu"].as_u64().unwrap()))
        };
        let (one, two) = (made(&mut window, "Picked A"), made(&mut window, "Picked B"));
        let _ = window.settle();
        (window, folder, main, one, two)
    }

    /// A click, with the keys `held`, on the name of the Project panel's row "‹name›, ‹kind›".
    fn click_named_row(window: &mut Window, name: &str, kind: &str, held: Modifiers) {
        let at = on_name(window, row(window, &format!("{name}, {kind}")), name);
        click_holding(window, at, held);
    }

    /// The Project panel's rows told as chosen.
    fn chosen_rows_told(window: &Window) -> Vec<String> {
        let rows = rows_in(window, Panel::Project).into_iter();
        rows.filter(|(_, _, chosen)| *chosen)
            .map(|(_, name, _)| name)
            .collect()
    }

    /// M6.1269, as in Encore: what is done to the Project panel's rows is done to every row chosen. Delete takes them
    /// all (one Undo brings them back), Move to Folder moves them all (what is in a folder that moves going along in
    /// it), and Select All and Deselect All choose every row listed and none.
    #[test]
    fn chosen_rows_go_together() {
        let dir = disccraft_test_support::TempDir::new("rows-go-together").unwrap();
        let (mut window, folder, main, one, two) = two_picked_menus(&dir);
        let click = click_named_row;

        // Delete in the Project panel: both, and one Undo.
        click(&mut window, "Picked A", "Menu", Modifiers::NONE);
        click(&mut window, "Picked B", "Menu", Modifiers::COMMAND);
        window.app.active_panel = Some(Panel::Project);
        let menus = window.app.session.project.menus.len();
        let _ = window.press(Key::Delete, Modifiers::NONE);
        assert_eq!(window.app.session.project.menus.len(), menus - 2);
        assert!(window.app.project_chosen().is_empty());
        let _ = window.press(Key::Z, Modifiers::COMMAND);
        assert_eq!(window.app.session.project.menus.len(), menus, "one undo");

        // Move to Folder: both; a folder with what is in it.
        let _ = window.settle();
        click(&mut window, "Picked A", "Menu", Modifiers::NONE);
        click(&mut window, "Picked B", "Menu", Modifiers::COMMAND);
        let id = |pick: Selection| crate::project_panel::selection_item_id(pick).unwrap();
        window.app.move_chosen_to(id(one), Some(folder));
        let project = &window.app.session.project;
        assert_eq!(project.folder_of(id(one)), Some(folder));
        assert_eq!(project.folder_of(id(two)), Some(folder));
        let bin = window.run("project.createFolder", json!({ "name": "Bin" }))["folder"]
            .as_u64()
            .unwrap();
        let _ = window.settle();
        click(&mut window, "Extras", "Folder", Modifiers::NONE);
        click(&mut window, "Main", "Timeline", Modifiers::COMMAND);
        window.app.move_chosen_to(folder, Some(bin));
        let project = &window.app.session.project;
        assert_eq!(project.folders[&folder].parent, Some(bin));
        assert_eq!(project.folder_of(main.0), Some(folder), "it went along");
        window.app.select(Selection::None);
        let _ = window.settle();

        // Edit ▸ Select All and Deselect All, Ctrl+A and Shift+Ctrl+A in the panel (Encore's "Select all" and
        // "Deselect all" of its keys): every row listed, and none.
        window.app.active_panel = Some(Panel::Project);
        let _ = window.press(Key::A, Modifiers::COMMAND);
        let listed = rows_in(&window, Panel::Project);
        assert!(listed.len() > 2);
        assert!(listed.iter().all(|(_, _, chosen)| *chosen), "{listed:?}");
        let _ = window.press(Key::A, Modifiers::COMMAND.plus(Modifiers::SHIFT));
        assert!(window.app.project_chosen().is_empty());
    }

    /// M6.1270, as in Encore: rows of one kind chosen together have one sheet in Properties (not "Mixed Selection").
    /// A field their items differ in reads << 2 Values >> (the names, the end actions), a check box the mixed mark;
    /// what is set in the sheet goes to every one of them in one step, and a click on the mixed mark turns it off for
    /// all.
    #[test]
    fn rows_of_one_kind_share_a_sheet() {
        let dir = disccraft_test_support::TempDir::new("rows-one-sheet").unwrap();
        let (mut window, _, _, one, two) = two_picked_menus(&dir);
        let id = |pick: Selection| crate::project_panel::selection_item_id(pick).unwrap();
        let (one, two) = (id(one), id(two));
        let _ = window.run("menu.setRichHighlights", json!({ "menu": one, "on": true }));
        let click = click_named_row;
        click(&mut window, "Picked A", "Menu", Modifiers::NONE);
        click(&mut window, "Picked B", "Menu", Modifiers::COMMAND);
        window.app.show_panel(Panel::Properties);
        let _ = window.settle();
        let shown = |window: &Window, text: &str| {
            window.shown.iter().filter(|(item, _)| item == text).count()
        };
        assert_eq!(shown(&window, "Mixed Selection"), 0);
        assert_eq!(shown(&window, "<< 2 Values >>"), 1, "the names differ");
        let menu = |window: &Window, id: u64| {
            window
                .app
                .session
                .project
                .menu(disccraft_project::MenuId(id))
                .unwrap()
                .clone()
        };

        // The name typed in the sheet: both, in one step.
        let steps = window.app.session.undo_depth();
        let _ = window.type_into("<< 2 Values >>", "Both");
        assert_eq!(menu(&window, one).name, "Both");
        assert_eq!(menu(&window, two).name, "Both");
        assert_eq!(window.app.session.undo_depth(), steps + 1, "one step");
        assert_eq!(shown(&window, "<< 2 Values >>"), 0, "the same name now");
        window.app.undo();
        let _ = window.settle();
        assert_eq!(menu(&window, one).name, "Picked A");
        assert_eq!(menu(&window, two).name, "Picked B");

        // A check box they differ in: the mixed mark; a click turns it off for both, in one step.
        let rich = tl!("Export Highlights in Rich Color");
        let check = |window: &Window| {
            let (id, node) = window
                .told()
                .iter()
                .find(|(_, node)| node.role() == Role::CheckBox && node.label() == Some(rich))
                .unwrap();
            (*id, node.toggled())
        };
        let toggled = |window: &Window| check(window).1;
        assert_eq!(toggled(&window), Some(Toggled::Mixed));
        let steps = window.app.session.undo_depth();
        window.ask_of(check(&window).0, Action::Click);
        assert!(!menu(&window, one).rich_highlights);
        assert!(!menu(&window, two).rich_highlights);
        assert_eq!(window.app.session.undo_depth(), steps + 1, "one step");
        assert_eq!(toggled(&window), Some(Toggled::False));

        // End actions that differ read << 2 Values >> too.
        let _ = window.run(
            "menu.setEndAction",
            json!({ "menu": one, "target": "stop" }),
        );
        let _ = window.settle();
        assert_eq!(
            shown(&window, "<< 2 Values >>"),
            2,
            "the names and the end actions"
        );
        // One row alone (Ctrl takes the other away): its own sheet again.
        click(&mut window, "Picked B", "Menu", Modifiers::COMMAND);
        window.app.show_panel(Panel::Properties);
        let _ = window.settle();
        assert_eq!(shown(&window, "<< 2 Values >>"), 0);
        assert_eq!(window.app.combined_rows(), None);
    }

    /// M6.1270, as in Encore: playlists chosen together whose lists differ show an empty list; the same list is shown
    /// as it is.
    #[test]
    fn a_combined_sheet_shows_what_is_the_same() {
        let dir = disccraft_test_support::TempDir::new("one-sheet-lists").unwrap();
        let mut window = window(&dir);
        let main = window
            .app
            .session
            .project
            .timelines
            .values()
            .find(|item| item.name == "Main");
        let main = main.unwrap().id.0;
        let made = |window: &mut Window, name: &str, items: serde_json::Value| {
            let made = window.run("playlist.create", json!({ "name": name, "items": items }));
            made["playlist"].as_u64().unwrap()
        };
        let _ = made(&mut window, "Lists A", json!([main]));
        let second = made(&mut window, "Lists B", json!([]));
        let _ = window.settle();
        click_named_row(&mut window, "Lists A", "Playlist", Modifiers::NONE);
        click_named_row(&mut window, "Lists B", "Playlist", Modifiers::COMMAND);
        window.app.show_panel(Panel::Properties);
        let _ = window.settle();
        let shown = |window: &Window, text: &str| window.shown.iter().any(|(item, _)| item == text);
        assert!(shown(&window, "<< 2 Values >>"));
        assert!(!shown(&window, "1 Main"), "the lists differ");
        let _ = window.run(
            "playlist.addItem",
            json!({ "playlist": second, "timeline": main }),
        );
        let _ = window.settle();
        assert!(shown(&window, "1 Main"), "the same list");
    }

    /// The last pass's nodes of `role` in the Properties panel.
    fn in_properties(window: &Window, role: Role) -> Vec<(NodeId, &Node)> {
        let bodies = window.app.panel_bodies.iter();
        let mut bodies = bodies.filter(|(drawn, _)| *drawn == Panel::Properties);
        let (_, body) = *bodies.next().unwrap_or_else(|| panic!("no Properties"));
        let inside = |node: &Node| {
            node.bounds().is_some_and(|b| {
                body.contains(egui::pos2(b.x0 as f32, b.y0 as f32) + egui::vec2(1.0, 1.0))
            })
        };
        window
            .told()
            .iter()
            .filter(|(_, node)| node.role() == role && inside(node))
            .map(|(id, node)| (*id, node))
            .collect()
    }

    /// The check box `label` in the Properties panel: its node and its state.
    fn check_box(window: &Window, label: &str) -> (NodeId, Option<Toggled>) {
        let boxes = in_properties(window, Role::CheckBox);
        let (id, node) = boxes
            .iter()
            .find(|(_, node)| node.label() == Some(label))
            .unwrap_or_else(|| panic!("no check box {label:?}"));
        (*id, node.toggled())
    }

    /// The drop-down `label` in the Properties panel.
    fn drop_down<'a>(window: &'a Window, label: &str) -> (NodeId, &'a Node) {
        let lists = in_properties(window, Role::ComboBox);
        let found = lists.iter().find(|(_, node)| node.label() == Some(label));
        *found.unwrap_or_else(|| {
            let labels: Vec<_> = lists.iter().map(|(_, node)| node.label()).collect();
            panic!("no drop-down {label:?}: {labels:?}")
        })
    }

    /// M6.1377, as in Encore (docs/encore-behavior.md 9.58): a set made with New in one menu's Menu Color Set dialog is
    /// in the Color Set list of another menu's Properties; the menus on it share it (changed in one's dialog, it
    /// changes in the other's), and deleting it puts them both on Menu Default, which the dialog then shows.
    #[test]
    fn a_named_color_set_is_shared_by_its_menus() {
        use disccraft_project::{MenuColorSetKind, MenuId};
        let dir = disccraft_test_support::TempDir::new("named-color-set").unwrap();
        let mut window = window(&dir);
        let [a, b] = ["Shared A", "Shared B"].map(|name| {
            let made = window.run("menu.create", json!({ "name": name }));
            MenuId(made["menu"].as_u64().unwrap())
        });
        let menu =
            |window: &Window, id: MenuId| window.app.session.project.menu(id).unwrap().clone();
        let opacity = |window: &Window, id: MenuId| {
            menu(window, id)
                .color_set
                .map(|set| set.groups[0].selected_opacity)
        };
        // A's dialog: New "Warm", then 80 % and OK.
        window.app.select(Selection::Menu(a));
        window.app.open_color_set_dialog();
        let _ = window.settle();
        crate::color_set_dialog::dialog_tests::name_new_set(&mut window, "Warm");
        window.app.color_set_dialog.as_mut().unwrap().draft.groups[0].selected_opacity = 80;
        let _ = window.click(tl!("OK"));
        assert!(window.app.color_set_dialog.is_none());
        assert_eq!(menu(&window, a).named_color_set(), Some("Warm"));
        assert_eq!(opacity(&window, a), Some(80));
        // B's Properties: Warm in its Color Set list.
        window.app.select(Selection::Menu(b));
        let _ = window.settle();
        let (sets, _) = drop_down(&window, "Color Set");
        window.ask_of(sets, Action::Click);
        let _ = window.click("Warm");
        assert_eq!(menu(&window, b).named_color_set(), Some("Warm"));
        assert_eq!(opacity(&window, b), Some(80));
        let (_, field) = drop_down(&window, "Color Set");
        assert_eq!(field.value(), Some("Warm"));
        // B's dialog: 60 % and OK changes A's too.
        window.app.open_color_set_dialog();
        let _ = window.settle();
        window.app.color_set_dialog.as_mut().unwrap().draft.groups[0].selected_opacity = 60;
        let _ = window.click(tl!("OK"));
        assert_eq!(opacity(&window, a), Some(60));
        assert_eq!(opacity(&window, b), Some(60));
        // A's dialog: Delete, Yes. Both menus go to Menu Default, and the dialog shows it.
        window.app.select(Selection::Menu(a));
        window.app.open_color_set_dialog();
        let _ = window.settle();
        let _ = window.click(tl!("Delete"));
        let _ = window.click(tl!("Yes"));
        let state = window.app.color_set_dialog.as_ref().unwrap();
        assert_eq!(
            (state.kind, state.named.clone()),
            (MenuColorSetKind::MenuDefault, None)
        );
        assert!(
            !window
                .app
                .session
                .project
                .menu_color_sets
                .contains_key("Warm")
        );
        for id in [a, b] {
            assert_eq!(
                menu(&window, id).color_set_kind(),
                MenuColorSetKind::MenuDefault,
                "{id:?}"
            );
        }
    }

    /// M6.1382, as in Encore (docs/encore-behavior.md 9.80, 9.102): a timeline's named subtitle colour set is in the
    /// Color Set list of another timeline's and a slideshow's Properties; those on it share it (colours given to one
    /// change for all of them), and deleting it puts them on the Timeline Default, which their Color Set then shows.
    #[test]
    fn a_named_subtitle_set_is_shared_by_its_timelines_and_slideshows() {
        use disccraft_project::{SubtitleSetHolder, TimelineId};
        let dir = disccraft_test_support::TempDir::new("named-subtitle-set").unwrap();
        let mut window = window(&dir);
        let [a, b] = ["Shared A", "Shared B"].map(|name| {
            let made = window.run("timeline.create", json!({ "name": name }));
            made["timeline"].as_u64().unwrap()
        });
        let made = window.run("slideshow.create", json!({ "name": "Shared Show" }));
        let show = made["slideshow"].as_u64().unwrap();
        let group = |fill: [u8; 3]| json!({ "fill": fill, "stroke": [0, 0, 0] });
        let groups = |fill: [u8; 3]| json!([group(fill), group([0, 200, 250]), group([9, 9, 9])]);
        let _ = window.run(
            "timeline.setSubtitleColors",
            json!({ "timeline": a, "groups": groups([250, 200, 0]) }),
        );
        let _ = window.run("colorset.save", json!({ "timeline": a, "name": "TS1" }));
        let fills =
            |window: &Window| {
                let project = &window.app.session.project;
                let shown = |set: disccraft_project::SubtitleColorSet| set.groups[0].fill.rgb;
                [
                    shown(project.timeline_subtitle_colors(TimelineId(a))),
                    shown(project.timeline_subtitle_colors(TimelineId(b))),
                    shown(project.subtitle_colors_or_default(
                        project.slideshow(show).unwrap().subtitle_colors,
                    )),
                ]
            };
        let holders = [
            SubtitleSetHolder::Timeline(TimelineId(a)),
            SubtitleSetHolder::Timeline(TimelineId(b)),
            SubtitleSetHolder::Slideshow(show),
        ];
        let on = |window: &Window| {
            holders.map(|holder| {
                let project = &window.app.session.project;
                project.named_subtitle_set_of(holder).map(str::to_owned)
            })
        };
        // B's and the slideshow's Properties: TS1 in their Color Set lists.
        for selection in [
            Selection::Timeline(TimelineId(b)),
            Selection::Slideshow(show),
        ] {
            window.app.select(selection);
            let _ = window.settle();
            let (sets, _) = drop_down(&window, "Color Set");
            window.ask_of(sets, Action::Click);
            let _ = window.click("TS1");
            let (_, field) = drop_down(&window, "Color Set");
            assert_eq!(field.value(), Some("TS1"), "{selection:?}");
        }
        let ts1 = Some("TS1".to_owned());
        assert_eq!(on(&window), [ts1.clone(), ts1.clone(), ts1]);
        assert_eq!(fills(&window), [[250, 200, 0]; 3]);
        // Colours given to the slideshow are the set's: both timelines change.
        let _ = window.run(
            "slideshow.setSubtitleColors",
            json!({ "slideshow": show, "groups": groups([1, 2, 3]) }),
        );
        assert_eq!(fills(&window), [[1, 2, 3]; 3]);
        // A's Properties: Delete, Yes. All of them go to the Timeline Default, which their Color Set shows.
        window.app.select(Selection::Timeline(TimelineId(a)));
        let _ = window.settle();
        let delete = in_properties(&window, Role::Button)
            .into_iter()
            .find(|(_, node)| node.label() == Some(tl!("Delete")))
            .map(|(id, _)| id)
            .unwrap();
        window.ask_of(delete, Action::Click);
        let _ = window.click(tl!("Yes"));
        assert_eq!(on(&window), [None, None, None]);
        let default = window.app.session.project.timeline_default_colors();
        assert_eq!(fills(&window), [default.groups[0].fill.rgb; 3]);
        for selection in [
            Selection::Timeline(TimelineId(a)),
            Selection::Timeline(TimelineId(b)),
            Selection::Slideshow(show),
        ] {
            window.app.select(selection);
            let _ = window.settle();
            let (_, field) = drop_down(&window, "Color Set");
            assert_eq!(
                field.value(),
                Some(tl!("Timeline Default")),
                "{selection:?}"
            );
        }
    }

    /// M6.1272, as in Encore: menus chosen together that differ show it on every tab of their sheet, not the values
    /// of the one clicked last. A description reads << Multiple Values >>, an offset a grey << 2 Values >>; on Motion
    /// and Pop-up the drop-downs are empty and the check boxes show the mixed mark, and a click on one turns it off
    /// for both in one step (M6.1359: but Still, Encore's Hold Forever, on). An end action set in the sheet goes to
    /// both, and one Undo takes it back from both.
    #[test]
    fn a_combined_menu_sheet_shows_where_its_menus_differ() {
        let dir = disccraft_test_support::TempDir::new("one-sheet-menus").unwrap();
        let (mut window, _, _, one, two) = two_picked_menus(&dir);
        let id = |pick: Selection| crate::project_panel::selection_item_id(pick).unwrap();
        let (one, two) = (id(one), id(two));
        let menu = |window: &Window, id: u64| {
            let project = &window.app.session.project;
            project.menu(disccraft_project::MenuId(id)).unwrap().clone()
        };
        let described = json!({ "kind": "menu", "id": one, "description": "First" });
        let _ = window.run("project.setDescription", described);
        let _ = window.run("menu.setButtonOffset", json!({ "menu": one, "offset": 3 }));
        let _ = window.run("menu.setAnimateButtons", json!({ "menu": one, "on": true }));
        let _ = window.run("menu.setLoops", json!({ "menu": one, "loops": 3 }));
        let _ = window.run("menu.setPopup", json!({ "menu": one, "on": true }));
        let _ = window.run("menu.setDuration", json!({ "menu": two, "seconds": 9 }));
        click_named_row(&mut window, "Picked A", "Menu", Modifiers::NONE);
        click_named_row(&mut window, "Picked B", "Menu", Modifiers::COMMAND);
        window.app.show_panel(Panel::Properties);
        let _ = window.settle();
        let shown = |window: &Window, text: &str| {
            window.shown.iter().filter(|(item, _)| item == text).count()
        };
        assert_eq!(
            shown(&window, "<< Multiple Values >>"),
            1,
            "the descriptions"
        );
        assert_eq!(
            shown(&window, "<< 2 Values >>"),
            2,
            "the names and the offsets"
        );
        assert_eq!(
            shown(&window, "First"),
            0,
            "not the first menu's description"
        );

        // The end action set in the sheet: both, and one Undo takes it back from both.
        let steps = window.app.session.undo_depth();
        let (end, _) = drop_down(&window, "End Action");
        window.ask_of(end, Action::Click);
        let _ = window.click(tl!("Stop"));
        assert_eq!(menu(&window, one).end_action, disccraft_project::Link::Stop);
        assert_eq!(menu(&window, two).end_action, disccraft_project::Link::Stop);
        assert_eq!(window.app.session.undo_depth(), steps + 1, "one step");
        window.app.undo();
        let _ = window.settle();
        assert_eq!(
            menu(&window, one).end_action,
            disccraft_project::Link::NotSet
        );
        assert_eq!(
            menu(&window, two).end_action,
            disccraft_project::Link::NotSet
        );

        // Menu Default, the project's one set (Encore's, M6.1275): one menu on it, the other with a set of its own (an
        // empty field); chosen for both, both take the project's.
        let mut set = menu(&window, one).color_set_or_default();
        set.groups[0].selected = [10, 20, 30];
        let shared = json!({ "menu": one, "colorSet": serde_json::to_value(set).unwrap(), "menuDefault": true });
        let _ = window.run("menu.replaceColorSet", shared);
        let mut own = set;
        own.groups[0].selected = [40, 50, 60];
        let own = json!({ "menu": two, "colorSet": serde_json::to_value(own).unwrap() });
        let _ = window.run("menu.replaceColorSet", own);
        let _ = window.settle();
        let (sets, field) = drop_down(&window, "Color Set");
        assert_eq!(
            field.value(),
            Some(""),
            "Menu Default and Custom: {field:?}"
        );
        window.ask_of(sets, Action::Click);
        let _ = window.click(tl!("Menu Default"));
        assert_eq!(menu(&window, one).color_set, Some(set));
        assert_eq!(menu(&window, two).color_set, Some(set));
        assert_eq!(
            menu(&window, two).color_set_kind(),
            disccraft_project::MenuColorSetKind::MenuDefault
        );

        // Motion: the loops an empty drop-down, Motion Buttons the mixed mark.
        window.ask(tl!("Motion"), Action::Click);
        let (_, loops) = drop_down(&window, "Loop #");
        assert_eq!(loops.value(), Some(""), "{loops:?}");
        assert_eq!(
            check_box(&window, tl!("Motion Buttons")).1,
            Some(Toggled::Mixed)
        );
        let (_, video) = drop_down(&window, "Video");
        assert_eq!(video.value(), Some(tl!("None")), "the same video: none");
        // Still, held and not: the mixed mark; a click holds both (Encore's Hold Forever, docs/encore-behavior.md 9.96),
        // in one step.
        let still = tl!("Still");
        assert_eq!(check_box(&window, still).1, Some(Toggled::Mixed));
        let steps = window.app.session.undo_depth();
        window.ask_of(check_box(&window, still).0, Action::Click);
        assert_eq!(menu(&window, one).duration_seconds, None);
        assert_eq!(menu(&window, two).duration_seconds, None);
        assert_eq!(window.app.session.undo_depth(), steps + 1, "one step");
        assert_eq!(check_box(&window, still).1, Some(Toggled::True));

        // Pop-up: the mixed mark; a click turns it off for both, in one step.
        window.ask(tl!("Pop-up"), Action::Click);
        let popup = tl!("Set as Blu-ray Pop-up Menu");
        assert_eq!(check_box(&window, popup).1, Some(Toggled::Mixed));
        let steps = window.app.session.undo_depth();
        window.ask_of(check_box(&window, popup).0, Action::Click);
        assert!(!menu(&window, one).popup && !menu(&window, two).popup);
        assert_eq!(window.app.session.undo_depth(), steps + 1, "one step");
        assert_eq!(check_box(&window, popup).1, Some(Toggled::False));
        window.ask(tl!("Basic"), Action::Click);
    }

    /// M6.1272, as in Encore's Audio tab: slideshows chosen together show an empty audio list that nothing can be
    /// added to, and the mixed mark where their check boxes differ.
    #[test]
    fn a_combined_slideshow_sheet_has_its_audio() {
        let dir = disccraft_test_support::TempDir::new("one-sheet-slideshows").unwrap();
        let mut window = window(&dir);
        let made = |window: &mut Window, name: &str| {
            let made = window.run("slideshow.create", json!({ "name": name }));
            made["slideshow"].as_u64().unwrap()
        };
        let (one, two) = (made(&mut window, "Shows A"), made(&mut window, "Shows B"));
        let fit = json!({ "slideshow": one, "fit": true });
        let _ = window.run("slideshow.setAudioOptions", fit);
        let _ = window.settle();
        click_named_row(&mut window, "Shows A", "Slideshow", Modifiers::NONE);
        click_named_row(&mut window, "Shows B", "Slideshow", Modifiers::COMMAND);
        window.app.show_panel(Panel::Properties);
        let _ = window.settle();
        let label = tl!("Fit Slideshow to Audio Duration");
        assert_eq!(check_box(&window, label).1, Some(Toggled::Mixed));
        assert_eq!(
            check_box(&window, tl!("Loop Audio")).1,
            Some(Toggled::False),
            "the same"
        );
        let (_, add) = drop_down(&window, tl!("Add audio…"));
        assert!(add.is_disabled(), "nothing is added to several");
        // A click on the mixed mark: off for both, in one step.
        let steps = window.app.session.undo_depth();
        window.ask_of(check_box(&window, label).0, Action::Click);
        let fits = |window: &Window, id: u64| {
            window
                .app
                .session
                .project
                .slideshow(id)
                .unwrap()
                .fit_to_audio
        };
        assert!(!fits(&window, one) && !fits(&window, two));
        assert_eq!(window.app.session.undo_depth(), steps + 1, "one step");
        // One slideshow alone: its list can take audio.
        click_named_row(&mut window, "Shows B", "Slideshow", Modifiers::COMMAND);
        window.app.show_panel(Panel::Properties);
        let _ = window.settle();
        assert!(!drop_down(&window, tl!("Add audio…")).1.is_disabled());
    }

    /// A slideshow of six slides (a.png to f.png, five seconds each) shown in the slideshow viewer: its id and the
    /// slides' assets.
    fn show_of_six(window: &mut Window) -> (u64, [disccraft_project::AssetId; 6]) {
        let made = window.run("slideshow.create", json!({ "name": "Six Slides" }));
        let show = made["slideshow"].as_u64().unwrap();
        let project = &mut window.app.session.project;
        let names = ["a.png", "b.png", "c.png", "d.png", "e.png", "f.png"];
        let assets = names.map(|name| project.add_asset(std::path::Path::new(name)).unwrap());
        for asset in assets {
            let length = disccraft_project::Tick(5 * 254_016_000_000);
            project.add_slide(show, asset, length).unwrap();
        }
        window.app.select(Selection::Slideshow(show));
        window.app.show_panel(Panel::SlideshowViewer);
        let _ = window.settle();
        (show, assets)
    }

    /// The slideshow viewer's tiles as told ("‹name›, Slide ‹n›, ‹in point›"): what each says, where its middle is and
    /// whether it is chosen, in order.
    fn slide_tiles(window: &Window) -> Vec<(String, egui::Pos2, bool)> {
        use crate::i18n::tlf;
        let bodies = window.app.panel_bodies.iter();
        let mut bodies = bodies.filter(|(drawn, _)| *drawn == Panel::SlideshowViewer);
        let (_, body) = *bodies
            .next()
            .unwrap_or_else(|| panic!("no slideshow viewer"));
        let is_tile = |told: &str| {
            let kind = told.split(", ").nth(1).unwrap_or("");
            (1..=6).any(|n| kind == tlf!("Slide {n}", n = n))
        };
        let mut tiles: Vec<(String, egui::Pos2, bool)> = window
            .told()
            .iter()
            .filter(|(_, node)| node.role() == Role::ListItem)
            .filter_map(|(_, node)| {
                let b = node.bounds()?;
                let middle = egui::pos2((b.x0 + b.x1) as f32 / 2.0, (b.y0 + b.y1) as f32 / 2.0);
                let told = node.label().unwrap_or("");
                (body.contains(middle) && is_tile(told))
                    .then(|| (told.to_owned(), middle, node.is_selected() == Some(true)))
            })
            .collect();
        tiles.sort_by(|a, b| (a.1.y, a.1.x).partial_cmp(&(b.1.y, b.1.x)).unwrap());
        tiles
    }

    /// Clicks the tile at `index` of the slideshow viewer with `held` held.
    fn click_slide(window: &mut Window, index: usize, held: Modifiers) {
        let at = slide_tiles(window)[index].1;
        click_holding(window, at, held);
    }

    /// The slides of `show` by their assets' letters (a to f), in order.
    fn slide_order(window: &Window, show: u64, assets: &[disccraft_project::AssetId; 6]) -> String {
        let slides = &window.app.session.project.slideshow(show).unwrap().slides;
        slides
            .iter()
            .map(|slide| {
                let at = assets
                    .iter()
                    .position(|asset| *asset == slide.asset)
                    .unwrap();
                char::from(b'a' + u8::try_from(at).unwrap())
            })
            .collect()
    }

    /// M6.1276, as in Encore: slides are chosen together in the slideshow viewer. Ctrl+click adds one or takes it
    /// away, Shift+click chooses every slide from the lowest chosen to the highest, a click on a chosen one keeps
    /// them, and they are told as chosen; the chosen ones are dragged together, in order, and stay chosen; Delete takes
    /// them away in one step and none is chosen after it; Edit ▸ Select All chooses them all and a click off the tiles
    /// none.
    #[test]
    fn slides_are_chosen_together() {
        let dir = disccraft_test_support::TempDir::new("slides-together").unwrap();
        let mut window = window(&dir);
        let (show, assets) = show_of_six(&mut window);
        let chosen = |window: &Window| window.app.chosen_slides(show);
        click_slide(&mut window, 1, Modifiers::NONE);
        assert_eq!(chosen(&window), [1]);
        click_slide(&mut window, 4, Modifiers::COMMAND);
        assert_eq!(chosen(&window), [1, 4]);
        click_slide(&mut window, 3, Modifiers::SHIFT);
        assert_eq!(
            chosen(&window),
            [1, 2, 3, 4],
            "from the lowest to the highest"
        );
        click_slide(&mut window, 2, Modifiers::COMMAND);
        assert_eq!(chosen(&window), [1, 3, 4], "Ctrl+click takes one away");
        let told: Vec<bool> = slide_tiles(&window).iter().map(|tile| tile.2).collect();
        assert_eq!(told, [false, true, false, true, true, false]);
        click_slide(&mut window, 3, Modifiers::NONE);
        assert_eq!(
            chosen(&window),
            [1, 3, 4],
            "a click on a chosen one keeps them"
        );

        // Dragged onto the right half of the last tile: all three to the end, in order, still chosen.
        let tiles = slide_tiles(&window);
        let (from, to) = (tiles[3].1, tiles[5].1 + egui::vec2(30.0, 0.0));
        let _ = window.drag(from, to);
        assert_eq!(slide_order(&window, show, &assets), "acfbde");
        assert_eq!(chosen(&window), [3, 4, 5]);

        // Delete: the three in one step, none chosen; Undo brings them back.
        window.app.active_panel = Some(Panel::SlideshowViewer);
        let steps = window.app.session.undo_depth();
        let _ = window.press(Key::Delete, Modifiers::NONE);
        assert_eq!(slide_order(&window, show, &assets), "acf");
        assert_eq!(window.app.session.undo_depth(), steps + 1, "one step");
        assert!(chosen(&window).is_empty());
        let _ = window.run("edit.undo", json!({}));
        let _ = window.settle();
        assert_eq!(slide_order(&window, show, &assets), "acfbde");

        // Edit ▸ Select All in the viewer, then a click below the tiles.
        window.app.active_panel = Some(Panel::SlideshowViewer);
        let mut rows = EditRows::default();
        window.app.edit_menu(&mut rows);
        let select_all = crate::actions::Action::SelectAll;
        assert!(rows.0.contains(&(select_all, true)), "{:?}", rows.0);
        let _ = window.press(Key::A, Modifiers::COMMAND);
        assert_eq!(chosen(&window), [0, 1, 2, 3, 4, 5]);
        let below = slide_tiles(&window)[0].1 + egui::vec2(0.0, 150.0);
        click_holding(&mut window, below, Modifiers::NONE);
        assert!(chosen(&window).is_empty());
    }

    /// M6.1276, as in Encore: slides chosen together share the slide sheet. A check box they differ in shows the mixed
    /// mark, and the pan and zoom are grey while Pan & Zoom is mixed; a change goes to every chosen slide in one step.
    /// Random Pan & Zoom writes an effect into every slide (one step), and their tiles show Encore's "fx".
    #[test]
    fn chosen_slides_share_a_sheet() {
        let dir = disccraft_test_support::TempDir::new("slides-sheet").unwrap();
        let mut window = window(&dir);
        let (show, _) = show_of_six(&mut window);
        let effect = json!({ "slideshow": show, "slide": 3, "on": true, "pan": "up" });
        let _ = window.run("slideshow.setSlideEffect", effect);
        let _ = window.settle();
        assert!(window.shows("fx"), "the slide that moves has the mark");
        click_slide(&mut window, 1, Modifiers::NONE);
        click_slide(&mut window, 3, Modifiers::COMMAND);
        window.app.show_panel(Panel::Properties);
        let _ = window.settle();
        let pan_zoom = tl!("Pan & Zoom");
        assert_eq!(check_box(&window, pan_zoom).1, Some(Toggled::Mixed));
        // (A drop-down is told by its label without the colon.)
        let pan = tl!("Pan:").trim_end_matches([':', '：']);
        assert!(drop_down(&window, pan).1.is_disabled());
        let subtitle = tl!("Create Subtitle");
        assert_eq!(
            check_box(&window, subtitle).1,
            Some(Toggled::False),
            "the same"
        );

        // Create Subtitle: on for both, in one step.
        let steps = window.app.session.undo_depth();
        window.ask_of(check_box(&window, subtitle).0, Action::Click);
        let slides = |window: &Window| {
            let project = &window.app.session.project;
            project.slideshow(show).unwrap().slides.clone()
        };
        let now = slides(&window);
        assert!(now[1].subtitle && now[3].subtitle && !now[2].subtitle);
        assert_eq!(window.app.session.undo_depth(), steps + 1, "one step");
        // A click on the mixed Pan & Zoom: off for both.
        window.ask_of(check_box(&window, pan_zoom).0, Action::Click);
        assert!(slides(&window).iter().all(|slide| slide.effect.is_none()));

        // Random Pan & Zoom: an effect in every slide, in one step, and the mark on every tile.
        let steps = window.app.session.undo_depth();
        let random = json!({ "slideshow": show, "on": true, "seed": 3 });
        let _ = window.run("slideshow.setRandomPanZoom", random);
        assert_eq!(window.app.session.undo_depth(), steps + 1, "one step");
        assert!(slides(&window).iter().all(|slide| slide.effect.is_some()));
        window.app.show_panel(Panel::SlideshowViewer);
        let _ = window.settle();
        let marks = window.shown.iter().filter(|(text, _)| text == "fx").count();
        assert_eq!(marks, 6);
        // (After it, whether the show is rendered: M6.1290.)
        let told = slide_tiles(&window);
        assert!(
            told.iter().all(|tile| tile.0.contains(pan_zoom)),
            "{told:?}"
        );
    }

    /// M6.1354: Edit ▸ Edit Original (Ctrl+E) opens the picture of a still clip chosen in the Timeline Viewer, as in
    /// Encore CS6 (docs/encore-behavior.md 9.86); a clip of video has none to open there.
    #[test]
    fn edit_original_takes_a_chosen_still_clip() {
        let dir = disccraft_test_support::TempDir::new("still-edit-original").unwrap();
        let mut window = window(&dir);
        let edit_original = |window: &Window| {
            let mut rows = EditRows::default();
            window.app.edit_menu(&mut rows);
            let action = crate::actions::Action::EditOriginal;
            rows.0.contains(&(action, true))
        };
        let video_clip = |window: &Window, canvas: &str| {
            let names = names(window, canvas);
            let found = names.iter().find(|name| name.ends_with(", Video"));
            found.unwrap_or_else(|| panic!("{names:?}")).clone()
        };
        window.ask_of(row(&window, "Main, Timeline"), Action::Click);
        let _ = window.settle_media();
        let clip = video_clip(&window, "Main, Timeline");
        choose(&mut window, "Main, Timeline", &clip);
        assert!(window.app.clip_selection.is_some());
        assert_eq!(window.app.edit_original_target(), None);
        assert!(!edit_original(&window));

        let picture = dir.join("photo.png");
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, 64, 48);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let pixels = vec![200_u8; 64 * 48 * 3];
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&pixels)
            .unwrap();
        std::fs::write(&picture, bytes).unwrap();
        let made = window.run(
            "timeline.import",
            json!({"paths": [picture.to_string_lossy()], "stillSeconds": 3}),
        );
        let asset = disccraft_project::AssetId(made["assets"][0].as_u64().unwrap());
        let _ = window.settle();
        window.ask_of(row(&window, "photo, Timeline"), Action::Click);
        let _ = window.settle_media();
        // Chosen in the Timelines panel, the timeline is what is chosen: no clip yet.
        assert_eq!(window.app.edit_original_target(), None);
        let clip = video_clip(&window, "photo, Timeline");
        choose(&mut window, "photo, Timeline", &clip);
        assert_eq!(window.app.edit_original_target(), Some(asset));
        assert!(edit_original(&window));
        // With the Project panel the one in use, its row is what Edit acts on.
        window.app.active_panel = Some(Panel::Project);
        assert_eq!(window.app.edit_original_target(), None);
    }

    /// The Edit menu's rows of actions, and whether each can be chosen.
    #[derive(Default)]
    struct EditRows(Vec<(crate::actions::Action, bool)>);

    impl crate::menu_model::MenuSink for EditRows {
        fn action(&mut self, action: crate::actions::Action, enabled: bool) {
            self.0.push((action, enabled));
        }
        fn action_as(&mut self, _: &str, action: crate::actions::Action, enabled: bool) {
            self.0.push((action, enabled));
        }
        fn check(&mut self, _: crate::actions::Action, _: bool) {}
        fn check_if(&mut self, _: crate::actions::Action, _: bool, _: bool) {}
        fn command(
            &mut self,
            _: String,
            _: crate::menu_model::MenuCommand,
            _: bool,
            _: Option<bool>,
        ) {
        }
        fn note(&mut self, _: &str) {}
        fn separator(&mut self) {}
        fn submenu(
            &mut self,
            _: &str,
            _: bool,
            build: &mut dyn FnMut(&mut dyn crate::menu_model::MenuSink),
        ) {
            build(self);
        }
    }

    /// M6.1272, as in Encore: while the Properties panel is the one in use, the Edit menu has only Undo, Redo, History
    /// and Preferences. The rows for what is chosen are grey and their keys do nothing: Delete leaves the menu chosen
    /// in the Project panel, Ctrl+A chooses no rows.
    #[test]
    fn the_edit_menu_is_grey_in_properties() {
        use crate::actions::Action as Row;
        let dir = disccraft_test_support::TempDir::new("edit-in-properties").unwrap();
        let (mut window, _, _, _, _) = two_picked_menus(&dir);
        click_named_row(&mut window, "Picked A", "Menu", Modifiers::NONE);
        let rows = |window: &Window| {
            let mut rows = EditRows::default();
            window.app.edit_menu(&mut rows);
            rows.0
        };
        window.app.active_panel = Some(Panel::Project);
        let open = rows(&window);
        for row in [
            Row::Copy,
            Row::Duplicate,
            Row::Rename,
            Row::Clear,
            Row::SelectAll,
        ] {
            assert!(open.contains(&(row, true)), "{row:?} in {open:?}");
        }
        window.app.active_panel = Some(Panel::Properties);
        let grey = rows(&window);
        for (row, enabled) in &grey {
            let kept = matches!(row, Row::Undo | Row::Redo | Row::Preferences);
            assert!(kept || !enabled, "{row:?} in {grey:?}");
        }
        assert!(grey.contains(&(Row::Preferences, true)), "{grey:?}");
        let menus = window.app.session.project.menus.len();
        let _ = window.press(Key::Delete, Modifiers::NONE);
        assert_eq!(window.app.session.project.menus.len(), menus);
        window.app.active_panel = Some(Panel::Properties);
        let _ = window.press(Key::A, Modifiers::COMMAND);
        assert_eq!(window.app.project_chosen().len(), 1);
        // In the Project panel the keys are its own again.
        window.app.active_panel = Some(Panel::Project);
        let _ = window.press(Key::Delete, Modifiers::NONE);
        assert_eq!(window.app.session.project.menus.len(), menus - 1);
    }

    /// M6.1692 (Encore CS6, docs/encore-behavior.md 9.158): the Flowchart and the Monitor in use grey the Edit menu as
    /// the Properties panel does (all but Undo, Redo, History and Preferences), with a menu chosen and copied, and the
    /// keys of its grey rows do nothing there: Delete leaves the menu, Ctrl+V and Ctrl+D make no copy of it. A
    /// right-click on the Monitor opens no menu, as Encore's.
    #[test]
    fn the_edit_menu_is_grey_in_the_flowchart_and_the_monitor() {
        use crate::actions::Action as Row;
        let dir = disccraft_test_support::TempDir::new("edit-in-flowchart").unwrap();
        let (mut window, _, _, _, _) = two_picked_menus(&dir);
        click_named_row(&mut window, "Picked A", "Menu", Modifiers::NONE);
        window.app.active_panel = Some(Panel::Project);
        window.app.queued_actions.push(Row::Copy);
        let _ = window.settle();
        let rows = |window: &Window| {
            let mut rows = EditRows::default();
            window.app.edit_menu(&mut rows);
            rows.0
        };
        assert!(
            rows(&window).contains(&(Row::Paste, true)),
            "{:?}",
            rows(&window)
        );
        let mut wrong = Vec::new();
        for panel in [Panel::Flowchart, Panel::Monitor] {
            window.app.show_panel(panel);
            let _ = window.settle();
            window.app.active_panel = Some(panel);
            for (row, enabled) in rows(&window) {
                let kept = matches!(row, Row::Undo | Row::Redo | Row::Preferences);
                if enabled && !kept {
                    wrong.push(format!("{panel:?}: {row:?} not grey"));
                }
            }
            for (key, what) in [
                (Key::Delete, "Delete"),
                (Key::V, "Ctrl+V"),
                (Key::D, "Ctrl+D"),
            ] {
                let menus = window.app.session.project.menus.len();
                window.app.active_panel = Some(panel);
                let held = if key == Key::Delete {
                    Modifiers::NONE
                } else {
                    Modifiers::COMMAND
                };
                let _ = window.press(key, held);
                let now = window.app.session.project.menus.len();
                if now != menus {
                    wrong.push(format!("{panel:?}: {what} made {menus} menus {now}"));
                }
            }
        }
        // The Monitor's picture right-clicked: no menu opens.
        window.app.show_panel(Panel::Monitor);
        let _ = window.settle();
        let monitor = window
            .app
            .panel_bodies
            .iter()
            .find(|(panel, _)| *panel == Panel::Monitor)
            .map(|(_, body)| body.center())
            .unwrap();
        let _ = window.click_at(monitor, egui::PointerButton::Secondary);
        let opened: Vec<String> = window
            .told()
            .iter()
            .filter(|(_, node)| {
                matches!(
                    node.role(),
                    Role::MenuItem | Role::MenuItemCheckBox | Role::MenuItemRadio
                ) && node.bounds().is_some_and(|bounds| bounds.y0 > 40.0)
            })
            .map(|(_, node)| node.label().unwrap_or("").to_owned())
            .collect();
        assert_eq!(window.app.active_panel, Some(Panel::Monitor));
        assert!(opened.is_empty(), "the Monitor's right-click: {opened:?}");
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// M6.1692 (Encore CS6, docs/encore-behavior.md 9.158): a button chosen in the Menus panel in use is copied, not
    /// cut nor duplicated: Edit ▸ Cut and Duplicate are grey there and do nothing, their keys neither (Copy works); in
    /// the Menu Viewer in use they work as before.
    #[test]
    fn a_button_chosen_in_the_menus_panel_is_not_cut_nor_duplicated() {
        use crate::actions::Action as Row;
        let dir = disccraft_test_support::TempDir::new("menus-panel-buttons").unwrap();
        let mut window = window(&dir);
        let menu = window.app.viewer_menu().unwrap();
        let count = |window: &Window| {
            let menu = window.app.session.project.menu(menu);
            menu.map(|menu| menu.buttons.len()).unwrap()
        };
        let rows = |window: &Window| {
            let mut rows = EditRows::default();
            window.app.edit_menu(&mut rows);
            rows.0
                .into_iter()
                .filter(|(row, _)| matches!(row, Row::Cut | Row::Copy | Row::Duplicate))
                .collect::<Vec<_>>()
        };
        window.app.show_panel(Panel::Menus);
        let _ = window.settle();
        let listed = rows_in(&window, Panel::Menus);
        let first = listed
            .iter()
            .find(|(_, name, _)| !name.ends_with(", Menu"))
            .unwrap();
        window.ask_of(first.0, Action::Focus);
        let _ = window.press(Key::Home, Modifiers::NONE);
        assert_eq!(window.app.selected_buttons, [0]);
        let before = count(&window);
        let mut seen = Vec::new();
        for panel in [Panel::Menus, Panel::MenuViewer] {
            window.app.active_panel = Some(panel);
            let shown = rows(&window);
            let mut made = Vec::new();
            // (As their keys and rows ask: the test window's Ctrl+X is no Cut event.)
            for action in [Row::Duplicate, Row::Cut] {
                window.app.active_panel = Some(panel);
                window.app.queued_actions.push(action);
                let _ = window.settle();
                made.push(count(&window));
                if count(&window) != before {
                    let _ = window.press(Key::Z, Modifiers::COMMAND);
                }
                window.app.set_button_selection(menu, vec![0]);
            }
            seen.push((panel, shown, made));
        }
        assert_eq!(
            seen,
            [
                (
                    Panel::Menus,
                    vec![
                        (Row::Cut, false),
                        (Row::Copy, true),
                        (Row::Duplicate, false)
                    ],
                    vec![before, before]
                ),
                (
                    Panel::MenuViewer,
                    vec![(Row::Cut, true), (Row::Copy, true), (Row::Duplicate, true)],
                    vec![before + 1, before - 1]
                ),
            ]
        );
    }

    /// The Object menu's rows of actions and check rows, and whether each can be chosen (M6.1706).
    #[derive(Default)]
    struct ObjectRows(Vec<(crate::actions::Action, bool)>);

    impl crate::menu_model::MenuSink for ObjectRows {
        fn action(&mut self, action: crate::actions::Action, enabled: bool) {
            self.0.push((action, enabled));
        }
        fn action_as(&mut self, _: &str, action: crate::actions::Action, enabled: bool) {
            self.0.push((action, enabled));
        }
        fn check(&mut self, action: crate::actions::Action, _: bool) {
            self.0.push((action, true));
        }
        fn check_if(&mut self, action: crate::actions::Action, _: bool, enabled: bool) {
            self.0.push((action, enabled));
        }
        fn command(
            &mut self,
            _: String,
            _: crate::menu_model::MenuCommand,
            _: bool,
            _: Option<bool>,
        ) {
        }
        fn note(&mut self, _: &str) {}
        fn separator(&mut self) {}
        fn submenu(
            &mut self,
            _: &str,
            _: bool,
            build: &mut dyn FnMut(&mut dyn crate::menu_model::MenuSink),
        ) {
            build(self);
        }
    }

    /// M6.1706 (Encore CS6, docs/encore-behavior.md 9.160): with two buttons chosen, every row of the Object menu is grey
    /// while the Menus, Properties or Project panel is the one in use, and Align ▸ Top (its row, its key) and the arrow
    /// keys move nothing; in the Menu Viewer and the Layers panel they work as before. Before, they worked from any
    /// panel (also on a locked set of the menu's PSD chosen in the Menus panel, which Encore never moves).
    #[test]
    fn the_object_rows_work_in_the_menu_viewer_and_the_layers_panel_only() {
        use crate::actions::Action as Row;
        let dir = disccraft_test_support::TempDir::new("object-rows-panels").unwrap();
        let mut window = window(&dir);
        let menu = window.app.viewer_menu().unwrap();
        let rects = |window: &Window| -> Vec<disccraft_project::Rect> {
            let menu = window.app.session.project.menu(menu).unwrap();
            menu.buttons.iter().map(|button| button.rect).collect()
        };
        assert!(rects(&window).len() >= 2, "{:?}", rects(&window));
        let mut seen = Vec::new();
        for panel in [
            Panel::Menus,
            Panel::Properties,
            Panel::Project,
            Panel::MenuViewer,
            Panel::Layers,
        ] {
            window.app.set_button_selection(menu, vec![0, 1]);
            window.app.active_panel = Some(panel);
            let mut rows = ObjectRows::default();
            window.app.object_items(&mut rows, Row::SpecifyLink.label());
            let usable = rows.0.iter().filter(|(_, enabled)| *enabled).count();
            let wanted = [
                Row::AlignTop,
                Row::AlignToSafeArea,
                Row::SpecifyLink,
                Row::BringToFront,
            ]
            .map(|row| {
                rows.0
                    .iter()
                    .any(|(found, enabled)| *found == row && *enabled)
            });
            let before = rects(&window);
            window.app.queued_actions.push(Row::AlignTop);
            let _ = window.settle();
            let aligned = rects(&window) != before;
            if aligned {
                let _ = window.press(Key::Z, Modifiers::COMMAND);
            }
            assert_eq!(rects(&window), before, "{panel:?}: undone");
            window.app.set_button_selection(menu, vec![0, 1]);
            window.app.active_panel = Some(panel);
            let _ = window.press(Key::ArrowRight, Modifiers::NONE);
            let nudged = rects(&window) != before;
            if nudged {
                let _ = window.press(Key::Z, Modifiers::COMMAND);
            }
            seen.push((panel, usable > 0, wanted, aligned, nudged));
        }
        assert_eq!(
            seen,
            [
                (Panel::Menus, false, [false; 4], false, false),
                (Panel::Properties, false, [false; 4], false, true),
                (Panel::Project, false, [false; 4], false, true),
                (Panel::MenuViewer, true, [true; 4], true, true),
                (Panel::Layers, true, [true; 4], true, true),
            ]
        );
    }

    /// M6.1269, as in Encore: a row dragged onto an item's row goes into the folder that item is in, and onto the
    /// empty part of the panel to the top level; what is made or imported while a folder is chosen goes into it, and
    /// beside the item chosen; File ▸ New ▸ Folder (Shift+Ctrl+N) is grey outside the Project panel.
    #[test]
    fn rows_go_where_they_are_dropped_and_made() {
        let dir = disccraft_test_support::TempDir::new("rows-dropped").unwrap();
        let mut window = window(&dir);
        let (folder, main) = with_folder(&mut window);
        let made = window.run("menu.create", json!({ "name": "Loose" }));
        let loose = made["menu"].as_u64().unwrap();
        let _ = window.settle();
        let at = |window: &Window, name: &str, kind: &str| {
            on_name(window, row(window, &format!("{name}, {kind}")), name)
        };
        // Onto the timeline in the folder: into the folder.
        let (from, to) = (
            at(&window, "Loose", "Menu"),
            at(&window, "Main", "Timeline"),
        );
        let _ = window.drag(from, to);
        assert_eq!(window.app.session.project.folder_of(loose), Some(folder));
        // Onto the empty part of the panel: the top level.
        let area = window
            .told()
            .iter()
            .find(|(_, node)| node.role() == Role::Group && node.label() == Some("Project"));
        let bounds = area.and_then(|(_, node)| node.bounds()).unwrap();
        let empty = egui::pos2(bounds.x0 as f32 + 40.0, bounds.y0 as f32 + 10.0);
        let _ = window.drag(at(&window, "Loose", "Menu"), empty);
        assert_eq!(window.app.session.project.folder_of(loose), None);

        // Made with the folder chosen: in it; with an item in it chosen: beside it.
        let newest = |window: &Window| *window.app.session.project.menus.keys().max().unwrap();
        window.app.active_panel = Some(Panel::Project);
        window.app.select(Selection::Folder(folder));
        let _ = window.press(Key::M, Modifiers::COMMAND);
        let project = &window.app.session.project;
        assert_eq!(project.folder_of(newest(&window).0), Some(folder));
        window.app.select(Selection::Timeline(main));
        window.app.active_panel = Some(Panel::Project);
        let _ = window.press(Key::M, Modifiers::COMMAND);
        assert_eq!(
            window.app.session.project.folder_of(newest(&window).0),
            Some(folder)
        );

        // File ▸ New ▸ Folder: grey, and its keys do nothing, outside the Project panel.
        let folders = window.app.session.project.folders.len();
        window.app.active_panel = Some(Panel::Properties);
        let _ = window.press(Key::N, Modifiers::COMMAND.plus(Modifiers::SHIFT));
        assert_eq!(window.app.session.project.folders.len(), folders);
        window.app.active_panel = Some(Panel::Project);
        let _ = window.press(Key::N, Modifiers::COMMAND.plus(Modifiers::SHIFT));
        // (M6.1304: its name asked for first, as Encore's.)
        assert!(window.app.folder_name_dialog.is_some());
        let _ = window.settle();
        let _ = window.click("OK");
        assert_eq!(window.app.session.project.folders.len(), folders + 1);
    }

    /// M6.1186: the keyboard's mark is round the row, tile or canvas drawn by hand that has it, while the keyboard was
    /// used last: not after a click, until a key again. (egui marked only its own widgets: nothing showed where the
    /// keyboard was in a list.)
    #[test]
    fn the_keyboard_is_marked() {
        let dir = disccraft_test_support::TempDir::new("keyboard-mark").unwrap();
        let mut window = window(&dir);
        let rows = rows_in(&window, Panel::Project);
        window.ask_of(rows[0].0, Action::Focus);
        let _ = window.press(Key::ArrowDown, Modifiers::NONE);
        let id = window.ctx.memory(|memory| memory.focused()).unwrap();
        let row = window.ctx.read_response(id).unwrap().rect;
        assert_eq!(marked(&window), 1, "{row:?} in {:?}", window.focus_marks);
        // A click on it: no mark, the keyboard still there.
        let _ = window.click_at(
            row.left_center() + egui::vec2(8.0, 0.0),
            egui::PointerButton::Primary,
        );
        assert_eq!(window.ctx.memory(|memory| memory.focused()), Some(id));
        assert_eq!(marked(&window), 0);
        let _ = window.press(Key::ArrowDown, Modifiers::COMMAND);
        assert_ne!(window.ctx.memory(|memory| memory.focused()), Some(id));
        assert_eq!(marked(&window), 1);
    }

    /// M6.1186: Ctrl+F6 into the Timeline Viewer gives the keyboard to its timeline (it gave it to its scroll bar, or to
    /// nothing), and the viewer's keys stay its own there: Home goes to the start, ← a frame back.
    #[test]
    fn ctrl_f6_lands_on_the_timeline() {
        let dir = disccraft_test_support::TempDir::new("timeline-keys").unwrap();
        let mut window = window(&dir);
        window.ask_of(row(&window, "Main, Timeline"), Action::Click);
        let timeline = match window.app.selection {
            Selection::Timeline(id) => id,
            other => panic!("{other:?}"),
        };
        let mut tries = 0;
        while window.app.active_panel != Some(Panel::TimelineViewer) && tries < 20 {
            let _ = window.press(Key::F6, Modifiers::COMMAND);
            tries += 1;
        }
        assert_eq!(window.app.active_panel, Some(Panel::TimelineViewer));
        assert_eq!(
            focused(&window),
            Some((Role::Group, "Main, Timeline".to_owned()))
        );
        // (The sweep's Main has no video of a known length to step on into: the keys go back from half a second.)
        let at = |window: &Window| crate::timeline_view::playhead_seconds(&window.ctx, timeline);
        crate::timeline_view::set_playhead_seconds(&window.ctx, timeline, 0.5);
        let _ = window.press(Key::Home, Modifiers::NONE);
        assert_eq!(at(&window), 0.0);
        crate::timeline_view::set_playhead_seconds(&window.ctx, timeline, 0.5);
        let _ = window.press(Key::ArrowLeft, Modifiers::NONE);
        assert!(at(&window) < 0.5, "{}", at(&window));
        assert_eq!(
            focused(&window),
            Some((Role::Group, "Main, Timeline".to_owned())),
            "the arrows stay"
        );
        assert_eq!(marked(&window), 1, "its mark");
    }

    /// M6.1181: nothing that takes a press in the panels drawn by hand (rows, tiles, canvases) is without a name for
    /// assistive technology, by the rule the UI sweeps apply to every state ([`crate::sweep_tests::unnamed_widgets`]).
    /// M6.1186: and no row is one the keys of its list pass over ([`crate::sweep_tests::rows_without_keys`]).
    #[test]
    fn nothing_drawn_by_hand_is_unnamed() {
        let dir = disccraft_test_support::TempDir::new("unnamed-rows").unwrap();
        let mut window = window(&dir);
        let project = &window.app.session.project;
        let timeline = project.timelines.keys().next().copied().unwrap();
        let slideshow = project.slideshows.keys().next().copied().unwrap();
        let playlist = project.chapter_playlists.keys().next().copied();
        let mut found = Vec::new();
        let mut look = |window: &mut Window, what: &str| {
            let _ = window.settle();
            let unnamed = window.unnamed().into_iter();
            found.extend(
                unnamed.map(|unnamed| format!("{what}: {} at {:?}", unnamed.what, unnamed.at)),
            );
            // M6.1186: nor a row whose list's keys do not go to it.
            let unkeyed = window.unkeyed().into_iter();
            found.extend(unkeyed.map(|row| format!("{what}: keys: {} at {:?}", row.what, row.at)));
        };
        look(&mut window, "start");
        for panel in [
            Panel::Library,
            Panel::Layers,
            Panel::Flowchart,
            Panel::Menus,
            Panel::Timelines,
        ] {
            window.app.show_panel(panel);
            look(&mut window, &format!("{panel:?}"));
        }
        window.app.select(Selection::Timeline(timeline));
        look(&mut window, "timeline");
        window.app.select(Selection::Slideshow(slideshow));
        window.app.show_panel(Panel::SlideshowViewer);
        look(&mut window, "slideshow");
        if let Some(playlist) = playlist {
            window.app.select(Selection::ChapterPlaylist(playlist));
            window.app.show_panel(Panel::ChapterPlaylist);
            look(&mut window, "chapter playlist");
        }
        window.app.welcome.open = true;
        look(&mut window, "welcome");
        assert!(found.is_empty(), "{found:#?}");
    }

    /// M6.1593: an empty frame of a threaded text (a text that fits its box threaded into a new frame, which the text
    /// does not reach) has a name for assistive technology in the Layers panel (**Text**, as no line names it) and in
    /// the text field of Properties (its label's). Both told nothing: the row's name was the frame's first line, and the
    /// field had only what it holds. A text whose first line is blank is named by its first line with something in it.
    #[test]
    fn an_empty_text_frame_has_its_names() {
        let dir = disccraft_test_support::TempDir::new("empty-frame").unwrap();
        let mut window = window(&dir);
        let menu = window.run("menu.create", json!({ "name": "Frames" }))["menu"]
            .as_u64()
            .unwrap();
        for text in ["Words", "\n  \nSecond line"] {
            let _ = window.run(
                "menu.addText",
                json!({ "menu": menu, "text": text, "x": 40, "y": 40, "boxWidth": 300 }),
            );
        }
        let _ = window.run(
            "menu.setText",
            json!({ "menu": menu, "index": 0, "boxHeight": 100 }),
        );
        let next = window.run("menu.threadText", json!({ "menu": menu, "index": 0 }))["index"]
            .as_u64()
            .unwrap();
        let menu = disccraft_project::MenuId(menu);
        let frame = usize::try_from(next).unwrap();
        let empty = window.app.session.project.menu(menu).unwrap().texts[frame]
            .text
            .clone();
        assert_eq!(empty, "", "the text does not reach the new frame");
        window.app.select(Selection::Menu(menu));
        window.app.show_panel(Panel::MenuViewer);
        window.app.select_menu_text(menu, frame);
        window.app.show_panel(Panel::Layers);
        window.app.show_panel(Panel::Properties);
        let _ = window.settle();
        let named = |window: &Window, role: Role, name: &str| {
            let told = window.told().iter();
            told.filter(|(_, node)| node.role() == role)
                .any(|(_, node)| node.label() == Some(name))
        };
        assert!(
            named(&window, Role::MultilineTextInput, tl!("Text")),
            "the text field of Properties"
        );
        assert!(
            named(&window, Role::TreeItem, tl!("Text")),
            "the empty frame's row"
        );
        assert!(
            named(&window, Role::TreeItem, "Words"),
            "the first frame's row"
        );
        assert!(
            named(&window, Role::TreeItem, "Second line"),
            "the row of a text with a blank first line"
        );
        let unnamed = window.unnamed();
        assert!(unnamed.is_empty(), "{unnamed:?}");
    }

    /// M6.1205: Ctrl+wheel over the Timeline Viewer moves the playhead a frame a notch, back when the wheel rolls up
    /// and forward when it rolls down, as Encore's help has it ("Move current-time indicator one frame left: Ctrl +
    /// scroll wheel roll up"; "… one frame right: Ctrl + scroll wheel roll down"). A trackpad's points add up to whole
    /// frames while Ctrl stays down (what is short of a frame goes when Ctrl is let go), and its momentum after the
    /// fingers leave counts for nothing. The plain wheel does not move the playhead. (Ctrl+wheel scrolled the timeline
    /// sideways, and the playhead stayed.)
    #[test]
    fn ctrl_wheel_steps_the_playhead_a_frame() {
        use egui::{MouseWheelSource as Source, MouseWheelUnit as Unit};
        let dir = disccraft_test_support::TempDir::new("ctrl-wheel").unwrap();
        let mut window = window(&dir);
        let project = &window.app.session.project;
        let main = project.timelines.values().find(|item| item.name == "Main");
        let (main, video) = main.map(|item| (item.id, item.video)).unwrap();
        let (num, den) = crate::timeline_view::frame_rate(project.settings.standard);
        let fps = f64::from(num) / f64::from(den);
        let probe = crate::project_panel::ProbeInfo {
            seconds: Some(30.0),
            ..Default::default()
        };
        window.app.durations.insert(video.0, probe);
        window.ask_of(row(&window, "Main, Timeline"), Action::Click);
        window.app.show_panel(Panel::TimelineViewer);
        let _ = window.settle();
        let at = inside(&window, canvas(&window, "Main, Timeline"));
        let frame = |window: &Window| {
            let seconds = crate::timeline_view::playhead_seconds(&window.ctx, main);
            (seconds * fps).round() as i64
        };
        let wheel = |unit, y: f32, source, modifiers| egui::Event::MouseWheel {
            unit,
            delta: egui::vec2(0.0, y),
            phase: egui::TouchPhase::Move,
            source,
            modifiers,
        };
        let turn = |window: &mut Window, event: egui::Event| {
            let _ = window.pass(vec![egui::Event::PointerMoved(at), event]);
            let _ = window.settle();
            frame(window)
        };
        let held = |window: &mut Window, modifiers: Modifiers| {
            let moved = egui::Event::PointerMoved(at);
            let _ = window.pass(vec![moved, egui::Event::ModifiersChanged(modifiers)]);
        };
        let ctrl = Modifiers::COMMAND;
        held(&mut window, ctrl);
        assert_eq!(frame(&window), 0);
        assert_eq!(
            turn(&mut window, wheel(Unit::Line, -1.0, Source::Wheel, ctrl)),
            1
        );
        assert_eq!(
            turn(&mut window, wheel(Unit::Line, -3.0, Source::Wheel, ctrl)),
            4
        );
        assert_eq!(
            turn(&mut window, wheel(Unit::Line, 2.0, Source::Wheel, ctrl)),
            2
        );
        // A trackpad: 15 points are short of a notch (a line, 40 points), three of them add up to one frame.
        for expected in [2, 2, 3] {
            let event = wheel(Unit::Point, -15.0, Source::Trackpad, ctrl);
            assert_eq!(turn(&mut window, event), expected);
        }
        let event = wheel(Unit::Point, -400.0, Source::Momentum, ctrl);
        assert_eq!(turn(&mut window, event), 3, "momentum");
        // Ctrl let go: the 5 points left over are gone, and 35 more are short of a frame again.
        held(&mut window, Modifiers::NONE);
        let event = wheel(Unit::Line, -1.0, Source::Wheel, Modifiers::NONE);
        assert_eq!(turn(&mut window, event), 3, "the plain wheel");
        held(&mut window, ctrl);
        let event = wheel(Unit::Point, -35.0, Source::Trackpad, ctrl);
        assert_eq!(turn(&mut window, event), 3);
    }

    /// M6.1218: the plain wheel over the Timeline Viewer's tracks scrolls the timeline in time, forward when the wheel
    /// rolls down and back when it rolls up, as Encore's help has it ("Scroll timeline forward: Scroll wheel roll
    /// down"; "Scroll timeline backward: Scroll wheel roll up"), a notch 40 points; so do two fingers up and down a
    /// trackpad, and sideways as before. The tracks go up and down with Shift+wheel (Encore's help gives no wheel for
    /// that) and with the plain wheel over their headers; Alt+wheel still zooms, and leaves the tracks where they are.
    /// (The plain wheel scrolled the tracks up and down, and Shift+wheel the timeline in time.)
    #[test]
    fn plain_wheel_scrolls_the_timeline_in_time() {
        use egui::{MouseWheelSource as Source, MouseWheelUnit as Unit};
        let dir = disccraft_test_support::TempDir::new("plain-wheel").unwrap();
        let mut window = window(&dir);
        let timelines = &mut window.app.session.project.timelines;
        let main = timelines
            .values_mut()
            .find(|item| item.name == "Main")
            .unwrap();
        // Tracks enough to reach past the bottom of the viewer, so that they scroll up and down.
        let subtitle = main.subtitles.first().cloned().unwrap();
        main.subtitles.extend(std::iter::repeat_n(subtitle, 20));
        let (main, video) = (main.id, main.video);
        let probe = crate::project_panel::ProbeInfo {
            seconds: Some(30.0),
            ..Default::default()
        };
        window.app.durations.insert(video.0, probe);
        window.ask_of(row(&window, "Main, Timeline"), Action::Click);
        window.app.show_panel(Panel::TimelineViewer);
        // M6.1325: the wheel turns once the viewer knows the timeline's length: a zoom made before is fitted away
        // (on a busy machine the first of the Alt+wheel turns below came before it, and they zoomed 4 times, not 8).
        assert!(window.settle_timeline(main.0), "the timeline's length");
        let node = canvas(&window, "Main, Timeline");
        let top = |window: &Window| {
            let mut told = window.told().iter();
            let (_, node) = told.find(|(id, _)| *id == node).unwrap();
            node.bounds().unwrap().y0
        };
        let at = inside(&window, node) + egui::vec2(200.0, 60.0);
        let header = at - egui::vec2(260.0, 0.0);
        let view = |window: &Window| crate::timeline_view::view_scroll(&window.ctx, main).unwrap();
        let wheel = |unit, delta, source, modifiers| egui::Event::MouseWheel {
            unit,
            delta,
            phase: egui::TouchPhase::Move,
            source,
            modifiers,
        };
        let turn = |window: &mut Window, at: egui::Pos2, event: egui::Event| {
            let _ = window.pass(vec![egui::Event::PointerMoved(at), event]);
            let _ = window.settle();
        };
        let held = |window: &mut Window, modifiers: Modifiers| {
            let moved = egui::Event::PointerMoved(at);
            let _ = window.pass(vec![moved, egui::Event::ModifiersChanged(modifiers)]);
        };
        let (alt, shift, none) = (Modifiers::ALT, Modifiers::SHIFT, Modifiers::NONE);
        let tracks = top(&window);
        let (_, fitted) = view(&window);
        // Alt+wheel zooms in about the pointer, as before; the tracks stay.
        held(&mut window, alt);
        for _ in 0..3 {
            turn(
                &mut window,
                at,
                wheel(Unit::Line, egui::vec2(0.0, 3.0), Source::Wheel, alt),
            );
        }
        let (scroll, pps) = view(&window);
        // (Three lines a turn zoom 2 times, the most a turn does.)
        assert!(
            (pps / fitted - 8.0).abs() < 1e-9,
            "Alt+wheel zooms 2 times a turn: {fitted} -> {pps}"
        );
        assert_eq!(top(&window), tracks, "Alt+wheel");
        held(&mut window, none);
        let moved = |window: &Window, from: f64| (view(window).0 - from) * pps;
        // The wheel rolled down a notch: 40 points forward in time; the tracks stay.
        let down = wheel(Unit::Line, egui::vec2(0.0, -1.0), Source::Wheel, none);
        turn(&mut window, at, down.clone());
        let forward = moved(&window, scroll);
        assert!((forward - 40.0).abs() < 0.5, "rolled down: {forward}");
        assert_eq!(top(&window), tracks, "the plain wheel");
        // Rolled up: back.
        let up = wheel(Unit::Line, egui::vec2(0.0, 1.0), Source::Wheel, none);
        turn(&mut window, at, up);
        assert!(moved(&window, scroll).abs() < 0.5, "rolled up");
        // Two fingers on a trackpad: up (the content goes up) forward, and sideways as before.
        let fingers = |x, y| wheel(Unit::Point, egui::vec2(x, y), Source::Trackpad, none);
        turn(&mut window, at, fingers(0.0, -20.0));
        assert!(
            (moved(&window, scroll) - 20.0).abs() < 0.5,
            "two fingers up"
        );
        turn(&mut window, at, fingers(30.0, 0.0));
        assert!(
            (moved(&window, scroll) + 10.0).abs() < 0.5,
            "two fingers sideways"
        );
        assert_eq!(top(&window), tracks, "two fingers");
        let (scroll, _) = view(&window);
        // Shift+wheel rolled down: the tracks go up a notch, the time stays; rolled up, back.
        held(&mut window, shift);
        let shifted = |y| wheel(Unit::Line, egui::vec2(0.0, y), Source::Wheel, shift);
        turn(&mut window, at, shifted(-1.0));
        let up = tracks - top(&window);
        assert!(
            (up - 40.0).abs() < 1.5,
            "Shift+wheel: the tracks went up {up}"
        );
        assert!(
            moved(&window, scroll).abs() < 0.5,
            "Shift+wheel: the time stays"
        );
        turn(&mut window, at, shifted(1.0));
        let back = top(&window) - tracks;
        // (What egui eases out of a notch can stop a fraction of a point short.)
        assert!(
            back.abs() < 1.5,
            "Shift+wheel rolled up: {back} from where they were"
        );
        // The plain wheel over the track headers: the tracks go up and down.
        held(&mut window, none);
        turn(&mut window, header, down);
        let up = tracks - top(&window);
        assert!(
            (up - 40.0).abs() < 1.5,
            "over the headers: the tracks went up {up}"
        );
        assert!(
            moved(&window, scroll).abs() < 0.5,
            "over the headers: the time stays"
        );
        // Alt+wheel over the tracks, which are off their top now: a zoom, and they stay where they are.
        let tracks = top(&window);
        held(&mut window, alt);
        turn(
            &mut window,
            at,
            wheel(Unit::Line, egui::vec2(0.0, 1.0), Source::Wheel, alt),
        );
        assert!(view(&window).1 > pps, "Alt+wheel zooms in");
        assert_eq!(top(&window), tracks, "Alt+wheel: the tracks stay");
    }

    /// M6.1255: a track heading's language list changes the track's language only by a pick in its open list. Once
    /// used it keeps the keyboard until a press elsewhere, and the timeline's keys (the arrows, Home, End) leave the
    /// language as it is then; the wheel over it scrolls the tracks up and down, as over the rest of the heading. Closed,
    /// the list stepped the language with those keys and the wheel: a user's Japanese subtitle track was found Polish
    /// (`pl`), as End (to the last language, `th`) and Left Arrow (one back) make it.
    #[test]
    fn a_track_language_changes_only_by_a_pick() {
        use egui::{MouseWheelSource as Source, MouseWheelUnit as Unit};
        let dir = disccraft_test_support::TempDir::new("track-language").unwrap();
        let mut window = window(&dir);
        let timelines = &mut window.app.session.project.timelines;
        let main = timelines
            .values_mut()
            .find(|item| item.name == "Main")
            .unwrap();
        // Tracks enough to reach past the bottom of the viewer, so that they scroll up and down.
        let subtitle = main.subtitles.first().cloned().unwrap();
        main.subtitles.extend(std::iter::repeat_n(subtitle, 20));
        let main = main.id;
        window.ask_of(row(&window, "Main, Timeline"), Action::Click);
        window.app.show_panel(Panel::TimelineViewer);
        let _ = window.settle();
        let language = |window: &Window| {
            let timeline = window.app.session.project.timeline(main).unwrap();
            assert_eq!(timeline.audio.len(), 1);
            timeline.subtitles[0].language.clone()
        };
        // The first subtitle track's list: the second of the headings' (under the audio track's).
        let list = |window: &Window| {
            let told = window.told().iter();
            let mut lists: Vec<egui::Rect> = told
                .filter(|(_, node)| {
                    node.role() == Role::ComboBox && node.label() == Some("Language")
                })
                .map(|(_, node)| {
                    let at = node.bounds().unwrap();
                    egui::Rect::from_min_max(
                        egui::pos2(at.x0 as f32, at.y0 as f32),
                        egui::pos2(at.x1 as f32, at.y1 as f32),
                    )
                })
                .collect();
            lists.sort_by(|one, other| one.min.y.total_cmp(&other.min.y));
            lists[1].center()
        };
        let node = canvas(&window, "Main, Timeline");
        let top = |window: &Window| {
            let mut told = window.told().iter();
            let (_, node) = told.find(|(id, _)| *id == node).unwrap();
            node.bounds().unwrap().y0
        };
        assert_eq!(language(&window), "ja");
        // A pick in the open list.
        let at = list(&window);
        let _ = window.click_at(at, egui::PointerButton::Primary);
        assert!(window.shows("th"), "the list is open");
        let _ = window.click("en");
        assert!(!window.shows("th"), "the list is closed");
        assert_eq!(language(&window), "en", "picked");
        // The keys of the timeline, with the list keeping the keyboard.
        for key in [
            Key::End,
            Key::ArrowLeft,
            Key::ArrowRight,
            Key::Home,
            Key::ArrowDown,
        ] {
            let _ = window.press(key, Modifiers::NONE);
            assert_eq!(language(&window), "en", "after {key:?}");
        }
        // The wheel over the list, rolled down three notches: the tracks go up, the language stays.
        let tracks = top(&window);
        let down = egui::Event::MouseWheel {
            unit: Unit::Line,
            delta: egui::vec2(0.0, -1.0),
            phase: egui::TouchPhase::Move,
            source: Source::Wheel,
            modifiers: Modifiers::NONE,
        };
        for _ in 0..3 {
            let _ = window.pass(vec![egui::Event::PointerMoved(at), down.clone()]);
        }
        let _ = window.settle();
        assert_eq!(language(&window), "en", "after the wheel");
        let up = tracks - top(&window);
        assert!(
            up > 100.0,
            "the wheel over the list: the tracks went up {up}"
        );
        // The keys still choose in the open list.
        let at = list(&window);
        let _ = window.click_at(at, egui::PointerButton::Primary);
        assert!(window.shows("th"), "the list is open again");
        let _ = window.press(Key::ArrowDown, Modifiers::NONE);
        let _ = window.press(Key::Enter, Modifiers::NONE);
        assert_eq!(
            language(&window),
            "zh",
            "Down Arrow and Enter in the open list"
        );
    }

    /// M6.1258: the disc's audio language (Properties ▸ Disc with nothing selected, and the Disc panel) changes only by
    /// a pick in its open list, as a track heading's (M6.1255). Once used the list keeps the keyboard until a press
    /// elsewhere, and the arrows, Home, End and the wheel over it leave the language as it is; the wheel scrolls the
    /// panel. Closed, the list stepped the language along the list with those keys and the wheel, unseen.
    #[test]
    fn the_disc_audio_language_changes_only_by_a_pick() {
        use egui::{MouseWheelSource as Source, MouseWheelUnit as Unit};
        let dir = disccraft_test_support::TempDir::new("disc-language").unwrap();
        let mut window = window(&dir);
        window.app.select(Selection::None);
        window.app.show_panel(Panel::Disc);
        let _ = window.settle();
        let language = |window: &Window| window.app.session.project.settings.audio_language.clone();
        let list = |window: &Window| {
            let mut told = window.told().iter();
            let (_, node) = told
                .find(|(_, node)| {
                    node.role() == Role::ComboBox && node.label() == Some("Audio language")
                })
                .unwrap();
            let at = node.bounds().unwrap();
            egui::Rect::from_min_max(
                egui::pos2(at.x0 as f32, at.y0 as f32),
                egui::pos2(at.x1 as f32, at.y1 as f32),
            )
        };
        assert_eq!(language(&window), None);
        // A pick in the open list.
        let at = list(&window).center();
        let _ = window.click_at(at, egui::PointerButton::Primary);
        assert!(window.shows("th"), "the list is open");
        let _ = window.click("en");
        assert!(!window.shows("th"), "the list is closed");
        assert_eq!(language(&window).as_deref(), Some("en"), "picked");
        // The keys, with the list keeping the keyboard.
        for key in [
            Key::End,
            Key::ArrowLeft,
            Key::ArrowRight,
            Key::Home,
            Key::ArrowDown,
            Key::ArrowUp,
        ] {
            let _ = window.press(key, Modifiers::NONE);
            assert_eq!(language(&window).as_deref(), Some("en"), "after {key:?}");
        }
        // The wheel over the list, rolled down three notches: the panel scrolls, the language stays.
        let top = list(&window).top();
        let down = egui::Event::MouseWheel {
            unit: Unit::Line,
            delta: egui::vec2(0.0, -1.0),
            phase: egui::TouchPhase::Move,
            source: Source::Wheel,
            modifiers: Modifiers::NONE,
        };
        for _ in 0..3 {
            let _ = window.pass(vec![egui::Event::PointerMoved(at), down.clone()]);
        }
        let _ = window.settle();
        assert_eq!(language(&window).as_deref(), Some("en"), "after the wheel");
        let up = top - list(&window).top();
        assert!(up > 20.0, "the wheel over the list: the panel went up {up}");
        // The keys still choose in the open list.
        let at = list(&window).center();
        let _ = window.click_at(at, egui::PointerButton::Primary);
        assert!(window.shows("th"), "the list is open again");
        let _ = window.press(Key::ArrowDown, Modifiers::NONE);
        let _ = window.press(Key::Enter, Modifiers::NONE);
        assert_eq!(
            language(&window).as_deref(),
            Some("zh"),
            "Down Arrow and Enter in the open list"
        );
    }

    /// M6.1352, as in Encore CS6 (docs/encore-behavior.md 9.94): Shift+click adds a clip of the Timeline Viewer to those
    /// chosen and takes it away again, across tracks; a click on an empty place of the tracks lets go of them (the
    /// playhead stays); a box dragged from there chooses the clips it touches, and with Shift adds them; a drag of one of
    /// them moves them all, a drag of an edge of one trims that edge of each; Delete, Shift+Delete and the right-click's
    /// Clear take them all away; Select All in Track and Ctrl+A choose a track's and all the clips, Ctrl+Shift+A none.
    /// Each edit is one Ctrl+Z, named as Encore names it.
    #[test]
    fn several_clips_are_chosen_and_edited_together() {
        let (_dir, mut window, made) = several_clips();
        several_clips_are_chosen(&mut window, made);
        several_clips_move_and_trim(&mut window, made);
        several_clips_are_cleared(&mut window, made);
        several_clips_are_chosen_by_track(&mut window);
        several_clips_are_ripple_deleted(&mut window, made);
    }

    /// M6.1357, as in Encore CS6 (docs/encore-behavior.md 9.94): the clips chosen have their sheet in the
    /// Properties panel, one clip or several of a kind (a row they share shows its value, the names `<< n Values >>`),
    /// and Edit ▸ Select All and Shift+click on a flag choose chapter points with them, which Delete takes away too (the
    /// first left), in one step.
    #[test]
    fn chosen_clips_have_their_sheet_and_chapters_are_chosen_with_them() {
        let (_dir, mut window, made) = several_clips();
        chosen_clips_have_their_sheet(&mut window);
        chapters_are_chosen_with_the_clips(&mut window, made);
        chapters_alone_have_their_sheet_and_move_together(&mut window, made);
    }

    /// M6.1677, as in Encore CS6 (docs/encore-behavior.md 9.155): the Subtitle Clip sheet's Duration and In point are
    /// typed for every subtitle clip chosen, and its Out point for one: a Duration keeps where each starts, an In point
    /// puts them one after another from it (past another clip, to the free place nearest it), and they stay chosen;
    /// one Undo takes it back. (The three rows were read-only.)
    #[test]
    fn times_typed_in_the_subtitle_clip_sheet_move_the_clips_chosen() {
        let (_dir, mut window, made) = several_clips();
        // Where each is, in milliseconds (a frame of 29.97 is 1001/30 of them).
        let now = |window: &mut Window| -> Vec<(String, i64, i64)> {
            cues_now(window, made)
                .into_iter()
                .map(|(text, start, end)| {
                    let ms = |seconds: f64| (seconds * 1000.0).round() as i64;
                    (text, ms(start), ms(end))
                })
                .collect()
        };
        let cues = |list: &[(&str, i64, i64)]| -> Vec<(String, i64, i64)> {
            list.iter()
                .map(|(text, start, end)| ((*text).to_owned(), *start, *end))
                .collect()
        };
        // Clicks into the field of the row `label` of the sheet, types `typed` over what it holds and presses Enter.
        let type_beside = |window: &mut Window, label: &str, typed: &str| {
            window.app.show_panel(Panel::Properties);
            let _ = window.settle();
            let rect = window
                .shown
                .iter()
                .rev()
                .find(|(painted, _)| painted == label)
                .map(|(_, rect)| *rect)
                .unwrap_or_else(|| panic!("no {label:?}"));
            let field = egui::pos2(rect.max.x + 40.0, rect.center().y);
            let _ = window.click_at(field, egui::PointerButton::Primary);
            let _ = window.press(Key::A, Modifiers::COMMAND);
            let _ = window.pass(vec![egui::Event::Text(typed.to_owned())]);
            let _ = window.press(Key::Enter, Modifiers::NONE);
            window.app.show_panel(Panel::TimelineViewer);
            let _ = window.settle();
        };
        click_clip(&mut window, HELLO, Modifiers::NONE);
        click_clip(&mut window, AGAIN, Modifiers::SHIFT);
        assert_eq!(clips_chosen(&window), [HELLO, AGAIN]);
        // A Duration for both (they differ: the row is empty).
        type_beside(&mut window, tl!("Duration:"), "00;00;01;00");
        let lasting = cues(&[
            ("Hello", 1000, 2001),
            ("Again", 3000, 4001),
            ("Third", 6000, 8000),
        ]);
        assert_eq!(now(&mut window), lasting);
        // An In point past Third: both go there one after another, and stay chosen.
        type_beside(&mut window, tl!("In point:"), "00;00;10;00");
        assert_eq!(
            now(&mut window),
            cues(&[
                ("Third", 6000, 8000),
                ("Hello", 10010, 11011),
                ("Again", 11011, 12012),
            ])
        );
        assert_eq!(
            window.app.session.undo_label(),
            Some("Change Subtitle Times")
        );
        // (Third is the first of the track's clips now.)
        use crate::timeline_view::ClipPick;
        assert_eq!(
            window.app.chosen_clips(made.timeline),
            [ClipPick::Cue(0, 1), ClipPick::Cue(0, 2)]
        );
        let _ = window.press(Key::Z, Modifiers::COMMAND);
        assert_eq!(now(&mut window), lasting);
        // An In point where they would overlap Third: they go to the free place nearest it that holds them (before
        // Third, 3.998 to 6, nearer than after it).
        click_clip(&mut window, HELLO, Modifiers::NONE);
        click_clip(&mut window, AGAIN, Modifiers::SHIFT);
        type_beside(&mut window, tl!("In point:"), "00;00;05;00");
        assert_eq!(
            now(&mut window),
            cues(&[
                ("Hello", 3998, 4999),
                ("Again", 4999, 6000),
                ("Third", 6000, 8000),
            ])
        );
        // The Out point of one, up to the next clip's start.
        click_clip(&mut window, HELLO, Modifiers::NONE);
        type_beside(&mut window, tl!("Out point:"), "00;00;06;00");
        assert_eq!(
            now(&mut window),
            cues(&[
                ("Hello", 3998, 4999),
                ("Again", 4999, 6000),
                ("Third", 6000, 8000),
            ]),
            "Again is right after it"
        );
        click_clip(&mut window, THIRD, Modifiers::NONE);
        type_beside(&mut window, tl!("Out point:"), "00;00;20;00");
        assert_eq!(now(&mut window)[2], ("Third".to_owned(), 6000, 20020));
    }

    /// M6.1677, as in Encore CS6's Monitor (docs/encore-behavior.md 9.155): a subtitle or audio clip dragged along its
    /// track while the timeline plays takes the playhead to where it starts now, and the playback goes on from there; a
    /// video clip dragged stops it, and the playhead stays. (It went on from where it was.)
    ///
    /// M6.1738: where the playhead is after a drag is weighed against the time since: the playback goes on as time passes, and
    /// the passes after a drag took 0.67 s on a busy computer, as long as the test's half a second (in the gate: "8.675333333333333
    /// for 8.002", which is 8.002 and the time since the drag let go). And each drag is made from the timeline's start, as far
    /// from where the clip goes as from the timeline's end (from where the one before took it, on a busy computer the playback
    /// could come to the end before the next was let go).
    #[test]
    fn clips_moved_while_the_timeline_plays_take_the_playback_along() {
        use std::time::Instant;
        let (dir, mut window, made) = several_clips();
        let id = made.timeline;
        for (name, shade) in [("first.png", 60_u8), ("second.png", 200)] {
            let path = dir.join(name);
            std::fs::write(
                &path,
                disccraft_test_support::pictures::stored_png(64, 48, [shade; 3]),
            )
            .unwrap();
            let asset = window.run("asset.import", json!({ "path": path }))["asset"].clone();
            let _ = window.run(
                "timeline.appendVideo",
                json!({ "timeline": id.0, "asset": asset, "stillSeconds": 3 }),
            );
        }
        let _ = window.settle_media();
        let ctx = window.ctx.clone();
        let at = |window: &Window| crate::timeline_view::playhead_seconds(&window.ctx, id);
        let (_, pps) = crate::timeline_view::view_scroll(&ctx, id).unwrap();
        let by = egui::vec2(2.0 * pps as f32, 0.0);
        let start_of = |window: &mut Window, text: &str| {
            cues_now(window, made)
                .into_iter()
                .find(|(told, _, _)| told == text)
                .map(|(_, start, _)| start)
                .unwrap()
        };
        // A drag as `Window::drag` makes it; when it let go (before the pass that does).
        let drag = |window: &mut Window, from: egui::Pos2, to: egui::Pos2| {
            let button = |at, pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            let _ = window.pass(vec![egui::Event::PointerMoved(from), button(from, true)]);
            for step in 1..=4_u8 {
                let at = from + (to - from) * (f32::from(step) / 4.0);
                let _ = window.pass(vec![egui::Event::PointerMoved(at)]);
            }
            let let_go = Instant::now();
            let _ = window.pass(vec![button(to, false)]);
            let _ = window.settle();
            let_go
        };
        // The playhead as it plays on from `start` since `let_go` at the most (a frame shown is the one its time is in).
        let played_on = |window: &Window, start: f64, let_go: Instant| {
            let (here, since) = (at(window), let_go.elapsed().as_secs_f64());
            assert!(
                here > start - 0.5 && here < start + since + 0.1,
                "{here} for {start}, {since:.3} s after it was let go"
            );
        };
        // From the timeline's start, as it plays.
        let from_the_start = |window: &mut Window| {
            crate::timeline_view::set_playhead_seconds(&ctx, id, 0.0);
            let _ = window.pass(Vec::new());
            assert!(window.app.is_playing());
            assert!(at(window) < 1.0, "back at {}", at(window));
        };
        window.app.toggle_playback(&ctx);
        let _ = window.pass(Vec::new());
        assert!(window.app.playback.is_some());
        // Third (6 to 8 s), two seconds later.
        from_the_start(&mut window);
        let from = clip_rect(&window, THIRD).center();
        let let_go = drag(&mut window, from, from + by);
        let third = start_of(&mut window, "Third");
        assert!(third > 7.0, "moved to {third}");
        assert!(window.app.is_playing());
        played_on(&window, third, let_go);
        // The sound at 10 s, two seconds earlier.
        from_the_start(&mut window);
        let from = nth_clip_rect(&window, FIRST_SOUND, 1).center();
        let let_go = drag(&mut window, from, from - by);
        let sound = window.app.session.project.timeline(id).unwrap().audio[0]
            .more
            .first()
            .map_or(f64::NAN, |clip| f64::from(clip.start) * 1001.0 / 30_000.0);
        assert!(sound < 9.0, "moved to {sound}");
        assert!(window.app.is_playing());
        played_on(&window, sound, let_go);
        // The second picture, two seconds later: it stops where it is.
        from_the_start(&mut window);
        let picture = on_canvas(&window, "Main, Timeline")
            .into_iter()
            .find(|(_, told, _)| told.starts_with("second"))
            .map(|(node, _, _)| node)
            .unwrap();
        let told = window.told();
        let (_, found) = told.iter().find(|(node, _)| *node == picture).unwrap();
        let bounds = found.bounds().unwrap();
        let from = egui::pos2(
            ((bounds.x0 + bounds.x1) / 2.0) as f32,
            ((bounds.y0 + bounds.y1) / 2.0) as f32,
        );
        let looked = Instant::now();
        let _ = window.pass(Vec::new());
        let before = at(&window);
        let _ = drag(&mut window, from, from + by);
        let (here, since) = (at(&window), looked.elapsed().as_secs_f64());
        assert_eq!(
            window.app.session.undo_label(),
            Some("Move Video Clip"),
            "the picture moved"
        );
        assert!(!window.app.is_playing());
        assert!(
            here > before - 1.0 && here < before + since + 0.1,
            "{before} -> {here}, {since:.3} s after"
        );
    }

    /// M6.1740, as in Encore CS6's Monitor (docs/encore-behavior.md 9.105 and 9.155): the playhead put somewhere while the
    /// timeline plays plays on from there however near that is to where it played: a frame stepped with ← and → (M6.1741: →
    /// did not step where the timeline has no video), and with the
    /// Monitor's Step Forward and Step Backward, Home 0.15 s back, the next chapter 0.2 s on and the previous one
    /// 0.1 s back, the chapter opened from the Timelines panel, the next subtitle 0.15 s on and the previous one 0.1 s
    /// back, a click on the Monitor's bar and on the ruler 0.15 s on, and Third (6 to 8 s) dragged 0.3 s later while it
    /// plays from 6.5 s, to start at 6.3 s. (Within a quarter of a second of where it played, the playback went on from
    /// where it played, and the playhead went back there.)
    #[test]
    fn a_playhead_put_near_where_it_plays_plays_on_from_there() {
        let (_dir, mut window, made) = several_clips();
        let id = made.timeline;
        let ctx = window.ctx.clone();
        let at = |window: &Window| crate::timeline_view::playhead_seconds(&window.ctx, id);
        let (_, pps) = crate::timeline_view::view_scroll(&ctx, id).unwrap();
        let frame = 1001.0 / 30_000.0;
        // It plays from `from`.
        let play_from = |window: &mut Window, from: f64| {
            window.app.stop_playback();
            crate::timeline_view::set_playhead_seconds(&ctx, id, from);
            window.app.toggle_playback(&ctx);
            let _ = window.pass(Vec::new());
            let began = window.app.playback_from();
            assert!(
                began.is_some_and(|began| (began - from).abs() < 1e-9),
                "from {began:?}"
            );
        };
        // It plays on from `put`, where `what` put the playhead.
        let plays_on = |window: &mut Window, what: &str, put: f64| {
            let _ = window.settle();
            assert!(window.app.is_playing(), "{what}: it plays");
            let began = window.app.playback_from();
            assert!(
                began.is_some_and(|began| (began - put).abs() < 1e-6),
                "{what}: it plays from {began:?}, put at {put}"
            );
        };
        // The Monitor's button `name` pressed (a pass): where the playhead is then.
        let press = |window: &mut Window, name: &str| {
            let node = window
                .told()
                .iter()
                .rev()
                .find(|(_, node)| node.label() == Some(name))
                .map(|(node, _)| *node)
                .unwrap_or_else(|| panic!("no {name:?}"));
            let request = egui::accesskit::ActionRequest {
                action: Action::Click,
                target_tree: egui::accesskit::TreeId::ROOT,
                target_node: node,
                data: None,
            };
            let _ = window.pass(vec![egui::Event::AccessKitActionRequest(request)]);
            at(window)
        };
        // The key `key` pressed (a pass): where the playhead is then.
        let key = |window: &mut Window, key: Key| {
            let event = |pressed| egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            };
            let _ = window.pass(vec![event(true), event(false)]);
            at(window)
        };
        // A frame back with ←, and on with → (M6.1741: this timeline has no video).
        play_from(&mut window, 2.0);
        let put = key(&mut window, Key::ArrowLeft);
        assert!(put < 2.1, "back to {put}");
        plays_on(&mut window, "a frame with ←", put);
        play_from(&mut window, 2.0);
        let before = at(&window);
        let put = key(&mut window, Key::ArrowRight);
        assert!(put > before, "{before} -> {put}");
        plays_on(&mut window, "a frame with →", put);
        // A frame on and back with the Monitor's buttons.
        play_from(&mut window, 2.0);
        let before = at(&window);
        let put = press(&mut window, tl!("Step Forward - Hold Alt for next GOP"));
        assert!(put > before, "{before} -> {put}");
        plays_on(&mut window, "Step Forward", put);
        play_from(&mut window, 2.0);
        let put = press(
            &mut window,
            tl!("Step Backward - Hold Alt for previous GOP"),
        );
        assert!(put < 2.1, "back to {put}");
        plays_on(&mut window, "Step Backward", put);
        // Home, from 0.15 s.
        play_from(&mut window, 0.15);
        let put = key(&mut window, Key::Home);
        assert!(put.abs() < 1e-9, "to {put}");
        plays_on(&mut window, "Home", put);
        // The button `name` pressed as it plays from `from`, to `to`: again from `from` when it played past `to` before the
        // button was pressed (on a busy computer).
        let press_to = |window: &mut Window, from: f64, name: &str, to: f64| {
            let started = std::time::Instant::now();
            loop {
                play_from(window, from);
                let put = press(window, name);
                if (put - to).abs() < 1e-6 {
                    break;
                }
                assert!(
                    started.elapsed() < disccraft_test_support::LONGEST_WAIT,
                    "{name}: to {put}, not {to}"
                );
            }
        };
        // The next chapter, at frame 72 (from frame 66).
        let chapter = 72.0 * frame;
        let ticks = crate::timeline_view::seconds_to_ticks(chapter);
        let _ = window.run(
            "timeline.addChapter",
            json!({ "timeline": id.0, "time": ticks }),
        );
        press_to(&mut window, 66.0 * frame, tl!("Next Chapter"), chapter);
        plays_on(&mut window, "Next Chapter", chapter);
        // The previous chapter (its start) from frame 75, and that chapter opened.
        play_from(&mut window, 75.0 * frame);
        let put = press(&mut window, tl!("Previous Chapter"));
        assert!((put - chapter).abs() < 1e-6, "to {put}");
        plays_on(&mut window, "Previous Chapter", put);
        play_from(&mut window, 75.0 * frame);
        window.app.open_chapter(&ctx, id, 1);
        assert!(
            (at(&window) - chapter).abs() < 1e-6,
            "opened at {}",
            at(&window)
        );
        plays_on(&mut window, "the chapter opened", chapter);
        // The next subtitle (Again, at 3 s: its first frame) from 2.85 s, and the previous one (its start) from 3.1 s.
        let again = 90.0 * frame;
        press_to(&mut window, 2.85, tl!("Next Subtitle"), again);
        plays_on(&mut window, "Next Subtitle", again);
        play_from(&mut window, 3.1);
        let back = press(&mut window, tl!("Previous Subtitle"));
        assert!((back - again).abs() < 1e-6, "to {back}");
        plays_on(&mut window, "Previous Subtitle", back);
        // A click on the Monitor's bar, 0.15 s on from 4 s.
        play_from(&mut window, 4.0);
        let end = window
            .app
            .monitor_seconds(crate::monitor_show::OnMonitor::Timeline(id));
        let (_, bar) = window
            .told()
            .iter()
            .find(|(_, node)| node.role() == Role::Slider && node.label() == Some("Playhead"))
            .expect("the Monitor's bar");
        let bar = bar.bounds().unwrap();
        let click = egui::pos2(
            (bar.x0 + (bar.x1 - bar.x0) * 4.15 / end) as f32,
            ((bar.y0 + bar.y1) / 2.0) as f32,
        );
        let button = |pressed| egui::Event::PointerButton {
            pos: click,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let _ = window.pass(vec![egui::Event::PointerMoved(click), button(true)]);
        let _ = window.pass(vec![button(false)]);
        let put = at(&window);
        assert!((4.05..4.25).contains(&put), "clicked at {put}");
        plays_on(&mut window, "a click on the Monitor's bar", put);
        // A click on the ruler, 0.15 s on from 4 s.
        play_from(&mut window, 4.0);
        let ruler = flag_of(&window, "Chapter 1") - egui::vec2(0.0, 12.0);
        let click = ruler + egui::vec2((4.15 * pps) as f32, 0.0);
        let button = |pressed| egui::Event::PointerButton {
            pos: click,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let _ = window.pass(vec![egui::Event::PointerMoved(click), button(true)]);
        let put = at(&window);
        assert!((4.05..4.25).contains(&put), "clicked at {put}");
        let _ = window.pass(vec![button(false)]);
        plays_on(&mut window, "a click on the ruler", put);
        // Third, from 6 s to 6.3 s while it plays from 6.5 s.
        play_from(&mut window, 6.5);
        let from = clip_rect(&window, THIRD).center();
        let _ = window.drag(from, from + egui::vec2((0.3 * pps) as f32, 0.0));
        let third = cues_now(&mut window, made)
            .into_iter()
            .find(|(told, _, _)| told == "Third")
            .map(|(_, start, _)| start)
            .unwrap();
        assert!((6.25..6.35).contains(&third), "moved to {third}");
        plays_on(&mut window, "Third moved", third);
    }

    /// M6.1741: a window with the timeline Main of `clips` clips of [`disccraft_test_support::made::video`] (6.006 s, 180
    /// frames, each), chosen in the Timeline Viewer, its length measured.
    fn timeline_of_videos(
        clips: usize,
    ) -> (
        disccraft_test_support::TempDir,
        Window,
        disccraft_project::TimelineId,
    ) {
        let dir = disccraft_test_support::TempDir::new("timeline-of-videos").unwrap();
        let video = dir.join("bars.m2v");
        disccraft_test_support::made::video(&video).unwrap();
        let mut window = Window::new();
        window.app.language = crate::i18n::Language::En;
        window.ctx.enable_accesskit();
        window.runtime_keys = true;
        let asset = window.run("asset.import", json!({ "path": video }))["asset"].clone();
        let made = window.run("timeline.create", json!({ "asset": asset, "name": "Main" }));
        let id = disccraft_project::TimelineId(made["timeline"].as_u64().unwrap());
        for _ in 1..clips {
            let _ = window.run(
                "timeline.appendVideo",
                json!({ "timeline": id.0, "asset": asset }),
            );
        }
        window.app.select(Selection::Timeline(id));
        window.app.show_panel(Panel::TimelineViewer);
        let _ = window.settle_media();
        assert!(window.settle_timeline(id.0), "its length is measured");
        (dir, window, id)
    }

    /// M6.1757, as in Encore CS6 (docs/encore-behavior.md 9.163): with Alt held, ← →, Home, End, Page Up and Page Down
    /// leave the playhead, in the Timeline Viewer and in the Monitor; with another panel in use (the Project, the
    /// Properties, the Library), so do they without it. In the Timeline Viewer and the Monitor, → steps a frame. (They
    /// did with Alt as without it, and from any panel.)
    #[test]
    fn alt_and_other_panels_leave_the_playhead_keys() {
        let frame = 1001.0 / 30_000.0;
        let (_dir, mut window, id) = timeline_of_videos(2);
        let at = |window: &Window| {
            let at = crate::timeline_view::playhead_seconds(&window.ctx, id) / frame;
            (at * 1000.0).round() / 1000.0
        };
        let keys = [
            Key::ArrowRight,
            Key::ArrowLeft,
            Key::Home,
            Key::End,
            Key::PageDown,
            Key::PageUp,
        ];
        let mut moved = Vec::new();
        for (panel, held) in [
            (Panel::TimelineViewer, Modifiers::ALT),
            (Panel::Monitor, Modifiers::ALT),
            (Panel::Project, Modifiers::NONE),
            (Panel::Properties, Modifiers::NONE),
            (Panel::Library, Modifiers::NONE),
        ] {
            for key in keys {
                window.app.select(Selection::Timeline(id));
                crate::timeline_view::set_playhead_seconds(&window.ctx, id, 200.0 * frame);
                window.app.active_panel = Some(panel);
                let _ = window.settle();
                let _ = window.press(key, held);
                if at(&window) != 200.0 {
                    moved.push(format!("{panel:?} {held:?} {key:?}: {}", at(&window)));
                }
            }
        }
        assert!(moved.is_empty(), "{moved:#?}");
        window.app.select(Selection::Timeline(id));
        window.app.show_panel(Panel::TimelineViewer);
        let mut stepped = Vec::new();
        for panel in [Panel::TimelineViewer, Panel::Monitor] {
            crate::timeline_view::set_playhead_seconds(&window.ctx, id, 200.0 * frame);
            window.app.active_panel = Some(panel);
            let _ = window.settle();
            let _ = window.press(Key::ArrowRight, Modifiers::NONE);
            stepped.push(at(&window));
        }
        assert_eq!(stepped, [201.0, 201.0]);
    }

    /// M6.1763: with the panel in use closed, or behind another tab, or the Tools panel (floated) pressed last, → steps
    /// the Monitor's playhead, as with no panel in use, also with the Monitor in a window of its own: nothing shown takes the
    /// key, and it did nothing until the Monitor, the timeline or the slideshow was pressed.
    #[test]
    fn a_panel_closed_or_the_tools_do_not_keep_the_playhead_keys() {
        let frame = 1001.0 / 30_000.0;
        let (_dir, mut window, id) = timeline_of_videos(1);
        let step = |window: &mut Window, panel: Panel| {
            crate::timeline_view::set_playhead_seconds(&window.ctx, id, 100.0 * frame);
            window.app.active_panel = Some(panel);
            let _ = window.settle();
            let _ = window.press(Key::ArrowRight, Modifiers::NONE);
            let at = crate::timeline_view::playhead_seconds(&window.ctx, id) / frame;
            at.round() as i64
        };
        window.app.show_panel(Panel::Properties);
        let shown = step(&mut window, Panel::Properties);
        window.app.toggle_panel(Panel::Properties);
        assert!(!window.app.panel_front(Panel::Properties));
        let closed = step(&mut window, Panel::Properties);
        // The Tools panel pressed while the timeline is worked in (its tools have no text to press by): its strip along
        // the top leaves the timeline the panel in use, the panel in a window of its own is the one in use.
        window.app.active_panel = Some(Panel::TimelineViewer);
        let _ = window.click("Workspace:");
        let strip = window.app.active_panel;
        let place = egui::Rect::from_min_size(egui::pos2(700.0, 300.0), egui::vec2(400.0, 300.0));
        let float = craft_behavior::dock::Action::float(Panel::Tools, place);
        window.app.apply_dock(vec![float]);
        let _ = window.settle();
        assert!(window.app.floating(Panel::Tools));
        let _ = window.click("Workspace:");
        let floated = window.app.active_panel;
        assert_eq!(
            (strip, floated),
            (Some(Panel::TimelineViewer), Some(Panel::Tools))
        );
        let tools = step(&mut window, Panel::Tools);
        let place = egui::Rect::from_min_size(egui::pos2(300.0, 200.0), egui::vec2(400.0, 300.0));
        let float = craft_behavior::dock::Action::float(Panel::Monitor, place);
        window.app.apply_dock(vec![float]);
        let _ = window.settle();
        assert!(window.app.floating(Panel::Monitor));
        // A panel in a window of its own keeps the keys, as a docked one.
        window.app.show_panel(Panel::Properties);
        let place = egui::Rect::from_min_size(egui::pos2(100.0, 100.0), egui::vec2(300.0, 300.0));
        let float = craft_behavior::dock::Action::float(Panel::Properties, place);
        window.app.apply_dock(vec![float]);
        let _ = window.settle();
        assert!(window.app.floating(Panel::Properties));
        let floated = step(&mut window, Panel::Properties);
        assert_eq!(floated, 100);
        let floating = [Panel::Monitor, Panel::TimelineViewer, Panel::Project]
            .map(|panel| step(&mut window, panel));
        assert_eq!(
            (shown, closed, tools, floating),
            (100, 101, 101, [101, 101, 100])
        );
    }

    /// The presses of `key` with `held`, `times` times in a pass.
    fn presses_of(key: Key, held: Modifiers, times: usize) -> Vec<egui::Event> {
        let event = |pressed| egui::Event::Key {
            key,
            physical_key: Some(key),
            pressed,
            repeat: false,
            modifiers: held,
        };
        (0..times)
            .flat_map(|_| [event(true), event(false)])
            .collect()
    }

    /// M6.1764: keys pressed in a panel's window of its own do what they do with the panel in the main window: → (as many
    /// frames as presses) and Home the Monitor's playhead, from the Monitor and the Timeline Viewer (not from the Project
    /// or the Properties, nor with Alt, nor in a field), T the Text Tool, Alt+Shift+2 the second workspace. They did
    /// nothing: only the main window's input was read. The shortcuts were heard there before (Space, Ctrl+M), once.
    #[test]
    fn keys_in_a_panels_own_window_do_what_they_do_in_the_main_one() {
        use crate::menu_text::Tool;
        let frame = 1001.0 / 30_000.0;
        let none = Modifiers::NONE;
        let mut done = Vec::new();
        for panel in [
            Panel::Monitor,
            Panel::TimelineViewer,
            Panel::Project,
            Panel::Properties,
        ] {
            let (_dir, mut window, id) = timeline_of_videos(1);
            let sent = window.own_windows();
            let there = window.float_out(panel);
            let mut told = Vec::new();
            for (key, held, times) in [
                (Key::ArrowRight, none, 3),
                (Key::Home, none, 1),
                (Key::ArrowRight, Modifiers::ALT, 1),
            ] {
                window.app.active_panel = Some(panel);
                crate::timeline_view::set_playhead_seconds(&window.ctx, id, 100.0 * frame);
                let _ = window.settle();
                let _ = sent
                    .borrow_mut()
                    .insert(there, presses_of(key, held, times));
                let _ = window.settle();
                let at = crate::timeline_view::playhead_seconds(&window.ctx, id) / frame;
                told.push(at.round() as i64);
            }
            let _ = sent.borrow_mut().insert(there, presses_of(Key::T, none, 1));
            let _ = window.settle();
            let text = window.app.tool == Tool::Text;
            let _ = sent
                .borrow_mut()
                .insert(there, presses_of(Key::Space, none, 1));
            let _ = window.settle();
            let playing = window.app.is_playing();
            window.app.stop_playback();
            let _ = sent
                .borrow_mut()
                .insert(there, presses_of(Key::M, Modifiers::COMMAND, 1));
            let _ = window.settle();
            let menus = window.app.session.project.menus.len();
            let held = Modifiers::ALT | Modifiers::SHIFT;
            let _ = sent
                .borrow_mut()
                .insert(there, presses_of(Key::Num2, held, 1));
            let _ = window.settle();
            let second = window.app.workspace_ids().get(1).cloned();
            let arranged = Some(window.app.workspace.clone()) == second;
            done.push((panel, told, text, playing, menus, arranged));
        }
        let all = |panel, told: [i64; 3]| (panel, told.to_vec(), true, true, 1, true);
        assert_eq!(
            done,
            [
                all(Panel::Monitor, [103, 0, 100]),
                all(Panel::TimelineViewer, [103, 0, 100]),
                all(Panel::Project, [100, 100, 100]),
                all(Panel::Properties, [100, 100, 100]),
            ]
        );
    }

    /// M6.1764: a tool's key held in a panel's own window is a tool for a while there too, and what is typed in a field
    /// there is the field's: no tool, no playhead.
    #[test]
    fn a_tool_held_and_a_field_in_a_panels_own_window() {
        use crate::menu_text::Tool;
        let frame = 1001.0 / 30_000.0;
        let (_dir, mut window, id) = timeline_of_videos(1);
        let sent = window.own_windows();
        let there = window.float_out(Panel::Monitor);
        window.app.active_panel = Some(Panel::Monitor);
        let key = |pressed| {
            let mut events = presses_of(Key::Z, Modifiers::NONE, 1);
            events.retain(
                |event| matches!(event, egui::Event::Key { pressed: way, .. } if *way == pressed),
            );
            events
        };
        let _ = sent.borrow_mut().insert(there, key(true));
        let mut held = Vec::new();
        for _ in 0..4 {
            let _ = window.pass(Vec::new());
            held.push(window.app.tool);
        }
        let _ = sent.borrow_mut().insert(there, key(false));
        let _ = window.settle();
        assert_eq!(
            (held, window.app.tool),
            (vec![Tool::Zoom; 4], Tool::Selection)
        );

        // The Properties' name field, in a window of its own.
        let there = window.float_out(Panel::Properties);
        crate::timeline_view::set_playhead_seconds(&window.ctx, id, 100.0 * frame);
        window.app.focus_rename = true;
        let _ = window.settle();
        window.app.active_panel = Some(Panel::Monitor);
        for key in [Key::ArrowRight, Key::T] {
            let mut events = presses_of(key, Modifiers::NONE, 1);
            if key == Key::T {
                events.insert(1, egui::Event::Text("t".to_owned()));
            }
            let _ = sent.borrow_mut().insert(there, events);
            let _ = window.settle();
        }
        let typed = &window.app.rename_value;
        assert!(typed.ends_with('t'), "typed in the field: {typed:?}");
        let at = crate::timeline_view::playhead_seconds(&window.ctx, id) / frame;
        assert_eq!((at.round() as i64, window.app.tool), (100, Tool::Selection));
    }

    /// M6.1764: with the keyboard on a canvas in the main window and on one in a panel's own window, each window's keys
    /// are heard: the one drawn last was all that was remembered, and Space pressed in the other did nothing.
    #[test]
    fn a_canvas_with_the_keyboard_in_each_window_hears_its_keys() {
        let (_dir, mut window, _) = timeline_of_videos(1);
        let sent = window.own_windows();
        window.app.show_panel(Panel::Flowchart);
        let there = window.float_out(Panel::TimelineViewer);
        for panel in [Panel::Flowchart, Panel::TimelineViewer] {
            window.app.keyboard_to = Some(panel);
            let _ = window.settle();
        }
        let _ = window.press(Key::Space, Modifiers::NONE);
        let main = window.app.is_playing();
        window.app.stop_playback();
        let _ = window.settle();
        let _ = sent
            .borrow_mut()
            .insert(there, presses_of(Key::Space, Modifiers::NONE, 1));
        let _ = window.settle();
        let own = window.app.is_playing();
        window.app.stop_playback();
        assert_eq!((main, own), (true, true));
    }

    /// M6.1757, as in Encore CS6 (docs/encore-behavior.md 9.163): Add Chapter Point (the Timeline menu's row, with the
    /// Timeline Viewer in use and with the Monitor in use) puts a chapter point that would be less than 0.4 seconds (12
    /// frames) after another one 12 frames after it, else less than that before one, 12 frames before it; where that is
    /// less than 0.4 seconds from one too, it adds none, and the status bar says nothing of it. (On a timeline of no
    /// video, where no GOP takes it.) It was put at the playhead. And none is added in the last 0.4 seconds of this
    /// timeline of no video, as on one of video: it took one up to its end.
    #[test]
    fn chapters_added_keep_from_the_others() {
        let frame = 1001.0 / 30_000.0;
        let (_dir, mut window, made) = several_clips();
        let id = made.timeline;
        let rate = window.app.session.project.settings.frame_rate();
        for at in [90, 120] {
            let time = rate.tick_of(at).0;
            let _ = window.run(
                "timeline.addChapter",
                json!({ "timeline": id.0, "time": time }),
            );
        }
        let frames = |window: &Window| -> Vec<i64> {
            let found = window.app.session.project.timeline(id).unwrap();
            let times = found.chapters.iter().map(|chapter| chapter.time);
            times.map(|time| rate.frame_at(time)).collect()
        };
        window.app.show_panel(Panel::Monitor);
        let mut said = Vec::new();
        for (panel, at) in [
            (Panel::TimelineViewer, 95.0),
            (Panel::TimelineViewer, 85.0),
            (Panel::Monitor, 125.0),
            (Panel::TimelineViewer, 101.0),
            (Panel::Monitor, 110.0),
            (Panel::TimelineViewer, 200.0),
        ] {
            crate::timeline_view::set_playhead_seconds(&window.ctx, id, at * frame);
            window.app.active_panel = Some(panel);
            window.app.status = "before".to_owned();
            let _ = window.settle();
            window.app.active_panel = Some(panel);
            (window.app.queued_actions).push(crate::actions::Action::AddChapterPoint);
            let _ = window.settle();
            said.push(window.app.status == "before");
        }
        assert_eq!(frames(&window), [0, 78, 90, 102, 120, 132, 200]);
        assert_eq!(
            said,
            [false, false, false, true, true, false],
            "the status bar said nothing of those not added"
        );
        // And on this timeline of no video (330 frames), none in its last 0.4 seconds, as on one of video (it took one up
        // to its end).
        assert_eq!(
            [318.0, 319.0, 329.0].map(|at| window.app.chapter_fits(id, at * frame)),
            [true, false, false]
        );
    }

    /// M6.1757, as in Encore CS6 (docs/encore-behavior.md 9.163): a chapter point given a time in the In of its sheet, or
    /// whose flag is dragged there, less than 0.4 seconds (12 frames) after the start, 0.4 seconds or less before the end
    /// (of the timeline of 11 seconds, 330 frames), past it, or less than 0.4 seconds from another chapter point, stays
    /// where it was, and the status bar says nothing; elsewhere it goes there (where it was is not counted). It went
    /// anywhere from the second frame to the last (a time past the end told so in the status bar); on this timeline of no
    /// video, up to its end.
    #[test]
    fn a_chapter_moved_near_the_ends_or_another_one_stays() {
        let frame = 1001.0 / 30_000.0;
        let (_dir, mut window, made) = several_clips();
        let id = made.timeline;
        let rate = window.app.session.project.settings.frame_rate();
        for at in [90, 150] {
            let time = rate.tick_of(at).0;
            let _ = window.run(
                "timeline.addChapter",
                json!({ "timeline": id.0, "time": time }),
            );
        }
        let frames = |window: &Window| -> Vec<i64> {
            let found = window.app.session.project.timeline(id).unwrap();
            let times = found.chapters.iter().map(|chapter| chapter.time);
            times.map(|time| rate.frame_at(time)).collect()
        };
        // The In of the second chapter point's sheet.
        window.app.show_panel(Panel::Properties);
        let mut typed_to = Vec::new();
        let mut said = Vec::new();
        for (typed, chapter) in [
            ("00;00;00;05", 1),
            ("00;00;00;11", 1),
            ("00;00;10;19", 1),
            ("00;00;11;00", 1),
            ("00;00;20;00", 1),
            ("00;00;04;21", 1),
            ("00;00;03;10", 1),
            ("00;00;00;12", 1),
            ("00;00;10;18", 1),
        ] {
            window.app.chapter_focus = Some((id, chapter));
            window.app.status = "before".to_owned();
            let _ = window.settle();
            let field = window.told().iter().find(|(_, node)| {
                node.role() == Role::TextInput && node.label() == Some(tl!("In:"))
            });
            let field = field.map(|(field, _)| *field).unwrap();
            window.ask_of(field, Action::Focus);
            let _ = window.press(Key::A, Modifiers::COMMAND);
            let _ = window.pass(vec![egui::Event::Text(typed.to_owned())]);
            let _ = window.press(Key::Enter, Modifiers::NONE);
            let _ = window.settle();
            typed_to.push(frames(&window));
            said.push(window.app.status == "before");
        }
        let (stays, later) = (vec![0, 90, 150], vec![0, 100, 150]);
        assert_eq!(
            typed_to,
            [
                stays.clone(),
                stays.clone(),
                stays.clone(),
                stays.clone(),
                stays.clone(),
                stays,
                later,
                vec![0, 12, 150],
                vec![0, 150, 318]
            ]
        );
        // (The status bar says nothing of those that stay.)
        let quiet = [true, true, true, true, true, true, false, false, false];
        assert_eq!(said, quiet, "{:?}", window.app.status);
        said.clear();

        // The flag of the one at 150 dragged to 5, to 325 (5 before the end), to 315 (3 before 318), and to 200.
        window.app.show_panel(Panel::TimelineViewer);
        let _ = window.settle();
        let (_, pps) = crate::timeline_view::view_scroll(&window.ctx, id).unwrap();
        let start = flag_of(&window, "Chapter 1");
        let x = |frames: f64| start + egui::vec2((frames * frame * pps) as f32, 0.0);
        let mut dragged_to = Vec::new();
        for to in [5.0, 325.0, 315.0, 200.0] {
            window.app.status = "before".to_owned();
            let _ = window.drag(x(150.0), x(to));
            let _ = window.settle();
            dragged_to.push(frames(&window));
            said.push(window.app.status == "before");
        }
        let moved = dragged_to.pop().unwrap();
        assert_eq!(dragged_to, [[0, 150, 318]; 3]);
        assert!(
            moved.len() == 3 && moved[0] == 0 && (198..=202).contains(&moved[1]) && moved[2] == 318,
            "{moved:?}"
        );
        assert_eq!(said[..3], [true; 3], "{:?}", window.app.status);
    }

    /// M6.1777, as in Encore CS6 (docs/encore-behavior.md 9.164): a chapter point moved by its flag or its In goes no
    /// nearer the start than more than 0.4 seconds, on the frames of the timeline's timecode: not to the 10th frame of PAL
    /// (it went there), to the 11th; to the 10th of a Blu-ray's 23.976 (0.417 s), not to the 9th; to the 12th of NTSC.
    #[test]
    fn a_chapter_moves_no_nearer_the_start_than_more_than_0_4_seconds() {
        let moves = |setup: &[(&str, serde_json::Value)], fps: f64, frames: &[f64]| -> Vec<bool> {
            let mut window = Window::new();
            for (command, params) in setup {
                let _ = window.run(command, params.clone());
            }
            let made = window.run("timeline.create", json!({ "name": "Main" }));
            let id = disccraft_project::TimelineId(made["timeline"].as_u64().unwrap());
            let time = 2 * 254_016_000_000_i64;
            let _ = window.run(
                "timeline.addChapter",
                json!({ "timeline": id.0, "time": time }),
            );
            let _ = window.settle();
            (frames.iter())
                .map(|frame| window.app.chapter_moves_to(id, 1, frame / fps))
                .collect()
        };
        let pal = [
            ("file.new", json!({ "kind": "dvd" })),
            ("disc.setStandard", json!({ "standard": "pal" })),
        ];
        assert_eq!(moves(&pal, 25.0, &[9.0, 10.0, 11.0]), [false, false, true]);
        let film = [
            ("file.new", json!({ "kind": "bluRay" })),
            ("disc.setBlurayVideo", json!({ "video": "1080p23.976" })),
        ];
        let rate = 24_000.0 / 1_001.0;
        assert_eq!(moves(&film, rate, &[9.0, 10.0]), [false, true]);
        let ntsc = [("file.new", json!({ "kind": "dvd" }))];
        let rate = 30_000.0 / 1_001.0;
        assert_eq!(moves(&ntsc, rate, &[11.0, 12.0]), [false, true]);
    }

    /// M6.1741: → and ← step a frame anywhere in the timeline, as far as the Monitor's bar goes (to the end of its clips, its
    /// sound and its subtitles), and End goes there: in the second of two video clips (6.006 s each), and in a timeline
    /// with no video (its subtitles to 8 s, its sound from 10 to 11 s). Page Down and Page Up go to the edit points between
    /// and after the clips. (→ and ← went no further than the end of the timeline's first video clip: from the second clip
    /// either took the playhead back to 6.006 s, and where the timeline has no video → did not move it.) M6.1743: → goes on
    /// past the end, and End goes to the last frame, as in Encore CS6 (docs/encore-behavior.md 9.161).
    #[test]
    fn the_arrow_keys_step_within_the_whole_timeline() {
        let frame = 1001.0 / 30_000.0;
        // With the playhead of timeline `id` at frame `from`, the frame `key` takes it to.
        let step =
            |window: &mut Window, id: disccraft_project::TimelineId, (from, key): (f64, Key)| {
                crate::timeline_view::set_playhead_seconds(&window.ctx, id, from * frame);
                let _ = window.settle();
                let _ = window.press(key, Modifiers::NONE);
                let at = crate::timeline_view::playhead_seconds(&window.ctx, id) / frame;
                (at * 1000.0).round() / 1000.0
            };
        let (_dir, mut window, id) = timeline_of_videos(2);
        let on = crate::monitor_show::OnMonitor::Timeline(id);
        let end = window.app.monitor_seconds(on) / frame;
        assert!((end - 360.0).abs() < 1e-6, "{end} frames");
        let stepped = [
            (240.0, Key::ArrowRight),
            (240.0, Key::ArrowLeft),
            (181.0, Key::ArrowLeft),
            (359.0, Key::ArrowRight),
            (360.0, Key::ArrowRight),
            (240.0, Key::End),
            (240.0, Key::PageDown),
            (120.0, Key::PageDown),
            (240.0, Key::PageUp),
        ]
        .map(|pressed| step(&mut window, id, pressed));
        assert_eq!(
            stepped,
            [
                241.0, 239.0, 180.0, 360.0, 361.0, 359.0, 360.0, 180.0, 180.0
            ],
            "two video clips"
        );
        // With no video.
        let (_dir, mut window, made) = several_clips();
        let id = made.timeline;
        let on = crate::monitor_show::OnMonitor::Timeline(id);
        let end = window.app.monitor_seconds(on) / frame;
        assert!(end > 329.0, "{end} frames");
        let stepped = [
            (60.0, Key::ArrowRight),
            (60.0, Key::ArrowLeft),
            (300.0, Key::ArrowRight),
            (60.0, Key::End),
        ]
        .map(|pressed| step(&mut window, id, pressed));
        // (M6.1743: its last frame.)
        let last = (end - 1e-6).ceil() - 1.0;
        assert_eq!(stepped, [61.0, 59.0, 301.0, last], "no video");
    }

    /// M6.1743, as in Encore CS6 (docs/encore-behavior.md 9.161): End goes to the timeline's last frame, and → and the
    /// Monitor's Step Forward go on past the end, as far as they are pressed (up to a day: no further, and nothing gives
    /// way; M6.1749: up to 24;00;00;00, as Encore CS6's, 9.162), and ← and Step Backward come back a frame at a time. There, as at the end, the Monitor shows black and Set
    /// Poster Frame is grey (Encore greys it and Save Frame as File…), no chapter point is added, and Play plays from the
    /// start. On a timeline with nothing on it, → steps a frame a press and End goes to its start. (End went to the end, a
    /// frame after the last; → and Step Forward stopped there, and on the empty timeline after its first frame; the Monitor
    /// showed the last picture at the end and past it.)
    #[test]
    fn the_arrows_go_on_past_the_end_and_end_goes_to_the_last_frame() {
        let frame = 1001.0 / 30_000.0;
        let (_dir, mut window, id) = timeline_of_videos(2);
        let ctx = window.ctx.clone();
        let on = crate::monitor_show::OnMonitor::Timeline(id);
        let end = window.app.monitor_seconds(on) / frame;
        assert!((end - 360.0).abs() < 1e-6, "{end} frames");
        let at = |window: &Window| {
            let at = crate::timeline_view::playhead_seconds(&window.ctx, id) / frame;
            (at * 1000.0).round() / 1000.0
        };
        let put = |window: &mut Window, frames: f64| {
            crate::timeline_view::set_playhead_seconds(&window.ctx, id, frames * frame);
            let _ = window.settle();
        };
        // The Monitor's button `name` pressed (a click on it, with `keys` held): where the playhead is then.
        let press = |window: &mut Window, name: &str, keys: Modifiers| {
            let (_, node) = window
                .told()
                .iter()
                .rev()
                .find(|(_, node)| node.label() == Some(name))
                .unwrap_or_else(|| panic!("no {name:?}"));
            let b = node.bounds().unwrap();
            let middle = egui::pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32);
            let _ = window.click_with_keys(middle, keys);
            at(window)
        };
        let forward = tl!("Step Forward - Hold Alt for next GOP");
        let back = tl!("Step Backward - Hold Alt for previous GOP");
        // End: the last frame.
        put(&mut window, 240.0);
        let _ = window.press(Key::End, Modifiers::NONE);
        assert_eq!(at(&window), 359.0, "End");
        // → past the end, a frame a press, and the Monitor's Step Forward; ← and Step Backward back.
        let _ = window.press(Key::ArrowRight, Modifiers::NONE);
        assert_eq!(at(&window), 360.0, "→ to the end");
        let _ = window.press(Key::ArrowRight, Modifiers::NONE);
        assert_eq!(at(&window), 361.0, "→ past the end");
        let _ = window.press_times(Key::ArrowRight, Modifiers::NONE, 3);
        assert_eq!(at(&window), 364.0, "→ three times");
        assert_eq!(
            press(&mut window, forward, Modifiers::NONE),
            365.0,
            "Step Forward"
        );
        let _ = window.press(Key::ArrowLeft, Modifiers::NONE);
        assert_eq!(at(&window), 364.0, "←");
        assert_eq!(
            press(&mut window, back, Modifiers::NONE),
            363.0,
            "Step Backward"
        );
        // Ctrl+wheel there steps a frame too (it went back to the end).
        let wheel = |window: &mut Window, y: f32| {
            let over = inside(window, canvas(window, "Main, Timeline"));
            let ctrl = Modifiers::COMMAND;
            let moved = egui::Event::PointerMoved(over);
            let _ = window.pass(vec![moved.clone(), egui::Event::ModifiersChanged(ctrl)]);
            let turned = egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: egui::vec2(0.0, y),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers: ctrl,
            };
            let _ = window.pass(vec![moved.clone(), turned]);
            let _ = window.pass(vec![moved, egui::Event::ModifiersChanged(Modifiers::NONE)]);
            let _ = window.settle();
            at(window)
        };
        assert_eq!(wheel(&mut window, 1.0), 362.0, "Ctrl+wheel up past the end");
        assert_eq!(
            wheel(&mut window, -1.0),
            363.0,
            "Ctrl+wheel down past the end"
        );
        // Past the end and at it: black, no poster frame, no chapter point.
        for frames in [363.0, 360.0] {
            put(&mut window, frames);
            let (shown, _) = window.app.timeline_frame(&ctx).expect("a picture");
            assert_eq!(shown.size(), [4, 3], "black at frame {frames}");
            assert_eq!(window.app.playhead_in_gap, Some(id), "frame {frames}");
            assert_eq!(
                window.app.no_chapter_at_playhead,
                Some(id),
                "no chapter at frame {frames}"
            );
            let chapters = window
                .app
                .session
                .project
                .timeline(id)
                .unwrap()
                .chapters
                .len();
            let _ = press(&mut window, tl!("Add Chapter"), Modifiers::NONE);
            assert_eq!(
                window
                    .app
                    .session
                    .project
                    .timeline(id)
                    .unwrap()
                    .chapters
                    .len(),
                chapters,
                "frame {frames}"
            );
        }
        // On the last frame, its picture.
        put(&mut window, 359.0);
        assert_eq!(window.app.playhead_in_gap, None, "the last frame");
        // Play from past the end: from the start.
        put(&mut window, 363.0);
        window.app.toggle_playback(&ctx);
        let _ = window.pass(Vec::new());
        let began = window.app.playback_from();
        assert!(
            began.is_some_and(|began| began.abs() < 1e-9),
            "Play past the end: from {began:?}"
        );
        window.app.stop_playback();
        // No further than 24;00;00;00 (M6.1749; a day before), and nothing gives way there.
        let day = 2_589_408.0 * frame;
        crate::timeline_view::set_playhead_seconds(&ctx, id, day - 3.0 * frame);
        let _ = window.settle();
        let _ = window.press_times(Key::ArrowRight, Modifiers::NONE, 5);
        let far = crate::timeline_view::playhead_seconds(&ctx, id);
        assert!((far - day).abs() < 1e-6, "{far}");
        let _ = window.press(Key::ArrowRight, Modifiers::NONE);
        assert_eq!(crate::timeline_view::playhead_seconds(&ctx, id), far);
        let _ = press(&mut window, forward, Modifiers::NONE);
        assert_eq!(crate::timeline_view::playhead_seconds(&ctx, id), far);
        let _ = window.press(Key::PageDown, Modifiers::NONE);
        let _ = window.press(Key::PageUp, Modifiers::NONE);
        assert_eq!(at(&window), 360.0, "Page Up from a day: the end");
        the_arrows_on_an_empty_timeline(&mut window, |window| {
            let _ = press(window, forward, Modifiers::NONE);
        });
    }

    /// A timeline with nothing on it made in `window`: → steps a frame a press, and so does the Monitor's Step Forward
    /// (`step_forward` presses it), and End goes to its start.
    fn the_arrows_on_an_empty_timeline(window: &mut Window, step_forward: impl Fn(&mut Window)) {
        let frame = 1001.0 / 30_000.0;
        let made = window.run("timeline.create", json!({ "name": "Empty" }));
        let empty = disccraft_project::TimelineId(made["timeline"].as_u64().unwrap());
        window.app.select(Selection::Timeline(empty));
        window.app.show_panel(Panel::TimelineViewer);
        let _ = window.settle();
        let at = |window: &Window| {
            let at = crate::timeline_view::playhead_seconds(&window.ctx, empty) / frame;
            (at * 1000.0).round() / 1000.0
        };
        let _ = window.press(Key::ArrowRight, Modifiers::NONE);
        assert_eq!(at(window), 1.0, "→ on the empty timeline");
        let _ = window.press(Key::ArrowRight, Modifiers::NONE);
        let _ = window.press_times(Key::ArrowRight, Modifiers::NONE, 2);
        assert_eq!(at(window), 4.0, "→ again on the empty timeline");
        step_forward(window);
        assert_eq!(at(window), 5.0, "Step Forward on the empty timeline");
        let _ = window.press(Key::End, Modifiers::NONE);
        assert_eq!(at(window), 0.0, "End on the empty timeline");
    }

    /// M6.1752: on an HD title of 59.94 or 50 frames a second (720p), the last frame, where End goes, shows its picture
    /// in the Monitor and Set Poster Frame is not grey there; the end, a frame further, is black and greys it, as at
    /// the other rates (M6.1743, docs/encore-behavior.md 9.161). (The end was counted from half a frame of the disc's
    /// 29.97 or 25 before it, a whole frame of the title: its last frame was black, with Set Poster Frame and Save
    /// Frame as File… grey.)
    #[test]
    fn the_last_frame_of_a_fast_title_shows_its_picture() {
        use disccraft_mpeg2venc::encoder::FrameRate as Rate;
        for (standard, video, rate, (count, pictures)) in [
            ("ntsc", "720p59.94", Rate::Fps59_94, (60, 60.0)),
            ("pal", "720p50", Rate::Fps50, (50, 50.0)),
        ] {
            let dir = disccraft_test_support::TempDir::new("fast-title-end").unwrap();
            let path = dir.join("fast.m2v");
            let made = crate::title_formats::tests::progressive_720(rate, count);
            std::fs::write(&path, made).unwrap();
            let mut window = Window::new();
            window.app.language = crate::i18n::Language::En;
            window.ctx.enable_accesskit();
            window.runtime_keys = true;
            let _ = window.run("file.new", json!({ "kind": "bluRay" }));
            let _ = window.run("disc.setStandard", json!({ "standard": standard }));
            let _ = window.run("disc.setBlurayVideo", json!({ "video": video }));
            let asset = window.run("asset.import", json!({ "path": path }))["asset"].clone();
            let made = window.run("timeline.create", json!({ "asset": asset, "name": "Main" }));
            let id = disccraft_project::TimelineId(made["timeline"].as_u64().unwrap());
            window.app.select(Selection::Timeline(id));
            window.app.show_panel(Panel::TimelineViewer);
            let _ = window.settle_media();
            assert!(window.settle_timeline(id.0), "{video}");
            let ctx = window.ctx.clone();
            let on = crate::monitor_show::OnMonitor::Timeline(id);
            let (num, den) = window.app.monitor_rate(on);
            let fps = f64::from(num) / f64::from(den);
            let end = window.app.monitor_seconds(on) * fps;
            assert!((end - pictures).abs() < 1e-6, "{video}: {end} frames");
            // Where the playhead is, in frames of the title; the Monitor's picture there; whether it is grey there.
            let shown = |window: &mut Window| {
                let _ = window.settle();
                let at = crate::timeline_view::playhead_seconds(&ctx, id) * fps;
                let (picture, _) = window.app.timeline_frame(&ctx).expect("a picture");
                let grey = window.app.playhead_in_gap == Some(id);
                ((at * 1000.0).round() / 1000.0, picture.size(), grey)
            };
            let _ = window.press(Key::End, Modifiers::NONE);
            assert_eq!(
                shown(&mut window),
                (pictures - 1.0, [1280, 720], false),
                "{video}: End"
            );
            let _ = window.press(Key::ArrowRight, Modifiers::NONE);
            assert_eq!(
                shown(&mut window),
                (pictures, [16, 9], true),
                "{video}: the end"
            );
        }
    }

    /// M6.1743, as in Encore CS6 (docs/encore-behavior.md 9.161): Page Down and Page Up stop where the subtitle clips and
    /// the audio clips start and end too, on a timeline with no video (its subtitles from 1 to 2.5 s, 3 to 5 s and 6 to
    /// 8 s, its sound clips from 0 to 1 s and 10 to 11 s), once at a time two of them share (the first subtitle starts
    /// on the frame the first sound clip ends on: 1 s, frame 30), and not past the end. (They stopped at the chapter points
    /// and the video clips alone: here neither moved.)
    #[test]
    fn page_keys_stop_where_the_subtitle_and_audio_clips_start_and_end() {
        let frame = 1001.0 / 30_000.0;
        let (_dir, mut window, made) = several_clips();
        let id = made.timeline;
        let at = |window: &Window| {
            let at = crate::timeline_view::playhead_seconds(&window.ctx, id) / frame;
            (at * 1000.0).round() / 1000.0
        };
        crate::timeline_view::set_playhead_seconds(&window.ctx, id, 0.0);
        let _ = window.settle();
        let mut down = Vec::new();
        for _ in 0..9 {
            let _ = window.press(Key::PageDown, Modifiers::NONE);
            down.push(at(&window));
        }
        assert_eq!(
            down,
            [30.0, 75.0, 90.0, 150.0, 180.0, 240.0, 300.0, 330.0, 330.0],
            "Page Down"
        );
        let mut up = Vec::new();
        for _ in 0..9 {
            let _ = window.press(Key::PageUp, Modifiers::NONE);
            up.push(at(&window));
        }
        assert_eq!(
            up,
            [300.0, 240.0, 180.0, 150.0, 90.0, 75.0, 30.0, 0.0, 0.0],
            "Page Up"
        );
    }

    /// M6.1743: past the end, where → takes the playhead now, the Monitor's Add Subtitle puts a subtitle clip there as
    /// anywhere else, the timeline goes on to its end, and End goes to its new last frame.
    #[test]
    fn a_subtitle_is_added_past_the_end() {
        let frame = 1001.0 / 30_000.0;
        let (_dir, mut window, made) = several_clips();
        let id = made.timeline;
        let on = crate::monitor_show::OnMonitor::Timeline(id);
        let at = |window: &Window| {
            let at = crate::timeline_view::playhead_seconds(&window.ctx, id) / frame;
            (at * 1000.0).round() / 1000.0
        };
        window.ctx.enable_accesskit();
        window.app.show_panel(Panel::Monitor);
        window.app.show_subtitle(id, Some(0));
        let _ = window.settle();
        let end = window.app.monitor_seconds(on) / frame;
        assert!((end - 330.0).abs() < 1e-6, "{end} frames");
        let _ = window.press(Key::End, Modifiers::NONE);
        assert_eq!(at(&window), 329.0, "End");
        let _ = window.press_times(Key::ArrowRight, Modifiers::NONE, 11);
        assert_eq!(at(&window), 340.0, "→ past the end");
        assert!(
            window
                .buttons()
                .iter()
                .any(|(name, on)| name == tl!("Add Subtitle") && *on),
            "Add Subtitle can be pressed"
        );
        window.ask(tl!("Add Subtitle"), Action::Click);
        let cues = cues_now(&mut window, made);
        let added = cues.last().cloned().expect("a subtitle clip");
        assert!(
            same_time(added.1, 340.0 * frame) && added.2 > added.1,
            "{cues:?}"
        );
        let _ = window.press(Key::Escape, Modifiers::NONE);
        let _ = window.settle();
        let end = window.app.monitor_seconds(on);
        assert!(end >= added.2 - 1e-6, "the timeline goes on to {end} s");
        let _ = window.press(Key::End, Modifiers::NONE);
        let last = (end / frame - 1e-6).ceil() - 1.0;
        assert_eq!(at(&window), last, "End: its new last frame");
    }

    /// M6.1743, as in Encore CS6 (docs/encore-behavior.md 9.161): with Alt, the Monitor's Step Forward and Step Backward stop
    /// the playback at the GOP they step to (a frame's step without Alt plays on from there, M6.1740). (It played on from
    /// the GOP.)
    #[test]
    fn a_step_to_a_gop_while_it_plays_stops_there() {
        let frame = 1001.0 / 30_000.0;
        let (_dir, mut window, id) = timeline_of_videos(2);
        let ctx = window.ctx.clone();
        let at = |window: &Window| crate::timeline_view::playhead_seconds(&window.ctx, id);
        // Whether `seconds` is where a GOP starts: the next GOP from the frame before it.
        let gop_at = |window: &mut Window, seconds: f64| {
            let asked = json!({
                "timeline": id.0,
                "time": crate::timeline_view::seconds_to_ticks(seconds - frame),
                "forward": true,
            });
            let found = window.run("timeline.stepGop", asked)["time"].as_i64();
            found.is_some_and(|ticks| {
                (crate::timeline_view::ticks_to_seconds(ticks) - seconds).abs() < 1e-6
            })
        };
        for (from, name) in [
            (40.0, tl!("Step Forward - Hold Alt for next GOP")),
            (50.0, tl!("Step Backward - Hold Alt for previous GOP")),
        ] {
            window.app.stop_playback();
            crate::timeline_view::set_playhead_seconds(&ctx, id, from * frame);
            window.app.toggle_playback(&ctx);
            let _ = window.pass(Vec::new());
            assert!(window.app.is_playing(), "{name}: it plays");
            let (_, node) = window
                .told()
                .iter()
                .rev()
                .find(|(_, node)| node.label() == Some(name))
                .unwrap_or_else(|| panic!("no {name:?}"));
            let b = node.bounds().unwrap();
            let middle = egui::pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32);
            let _ = window.click_with_keys(middle, Modifiers::ALT);
            let put = at(&window);
            assert!(!window.app.is_playing(), "{name}: it stopped at {put}");
            assert!(gop_at(&mut window, put), "{name}: at a GOP, {put}");
            std::thread::sleep(std::time::Duration::from_millis(300));
            let _ = window.settle();
            assert_eq!(at(&window), put, "{name}: it stays");
        }
    }

    /// M6.1749, as Encore CS6 (docs/encore-behavior.md 9.162): the Monitor's Step Forward with Alt goes from the last GOP of
    /// a clip to the second GOP of the next one, not to where that starts; where there is no GOP to go to (from the
    /// timeline's last GOP forward, and past its video either way) the playhead stays. (They went to where the clips meet
    /// and where the video ends, and stepped a frame past it.) And Add Chapter Point is grey on the first 12 frames and the
    /// last 11 (it was from the first frame up to the last).
    #[test]
    fn alt_steps_go_on_where_clips_meet_and_stay_where_no_gop_is() {
        let frame = 1001.0 / 30_000.0;
        let (_dir, mut window, id) = timeline_of_videos(2);
        let at = |window: &Window| {
            let at = crate::timeline_view::playhead_seconds(&window.ctx, id) / frame;
            (at * 1000.0).round() / 1000.0
        };
        // From `frames`, the Monitor's button `name` clicked with Alt held: where the playhead is then.
        let alt_click = |window: &mut Window, frames: f64, name: &str| {
            crate::timeline_view::set_playhead_seconds(&window.ctx, id, frames * frame);
            let _ = window.settle();
            let (_, node) = window
                .told()
                .iter()
                .rev()
                .find(|(_, node)| node.label() == Some(name))
                .unwrap_or_else(|| panic!("no {name:?}"));
            let b = node.bounds().unwrap();
            let middle = egui::pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32);
            let _ = window.click_with_keys(middle, Modifiers::ALT);
            at(window)
        };
        let forward = tl!("Step Forward - Hold Alt for next GOP");
        let back = tl!("Step Backward - Hold Alt for previous GOP");
        // (GOPs of 15 frames: the first clip's last at 165, the second's at 195 to 345; the clips meet at 180, the video
        // ends at 360.)
        let went = [
            (170.0, forward),
            (180.0, back),
            (350.0, forward),
            (360.0, back),
            (365.0, forward),
            (365.0, back),
        ]
        .map(|(from, name)| alt_click(&mut window, from, name));
        assert_eq!(went, [195.0, 165.0, 350.0, 360.0, 365.0, 365.0]);
        let adds =
            [11.0, 12.0, 348.0, 349.0].map(|frames| window.app.chapter_adds_at(id, frames * frame));
        assert_eq!(adds, [false, true, true, false]);
    }

    /// M6.1749, as Encore CS6 (docs/encore-behavior.md 9.162): a time typed for the playhead, in the Monitor and in the
    /// Timeline panel, and a press on the ruler go past the end: as far as → goes, to 24;00;00;00 of the timecode, a time
    /// typed past that to 24;00;00;01. (They were kept to the end.)
    #[test]
    fn a_time_typed_and_the_ruler_go_past_the_end() {
        let frame = 1001.0 / 30_000.0;
        let (_dir, mut window, id) = timeline_of_videos(2);
        let ctx = window.ctx.clone();
        let at = |window: &Window| {
            let at = crate::timeline_view::playhead_seconds(&window.ctx, id) / frame;
            (at * 1000.0).round() / 1000.0
        };
        // Presses on the ruler at 11.9 s and 12.3 s (the timeline ends at 12.012 s, 360 frames; the canvas shows a little
        // past it).
        let _ = window.settle();
        let ruler = flag_of(&window, "Chapter 1") - egui::vec2(0.0, 12.0);
        let (_, pps) = crate::timeline_view::view_scroll(&ctx, id).unwrap();
        let put_at = |window: &mut Window, seconds: f64| {
            let _ = window.click_at(
                ruler + egui::vec2((seconds * pps) as f32, 0.0),
                egui::PointerButton::Primary,
            );
            at(window)
        };
        let before = put_at(&mut window, 11.9);
        let past = put_at(&mut window, 12.3);
        assert!(
            past > 360.0 && (past - before - 0.4 / frame).abs() < 1.0,
            "the ruler: {before}, {past}"
        );
        crate::timeline_view::set_playhead_seconds(&ctx, id, 240.0 * frame);
        let _ = window.settle();
        // Types `typed` into the playhead's time shown highest (the Monitor's) or lowest (the Timeline panel's).
        let type_time = |window: &mut Window, lowest: bool, typed: &str| {
            let _ = window.settle();
            let mut places: Vec<egui::Pos2> = (window.told().iter())
                .filter(|(_, node)| {
                    node.role() == Role::SpinButton && node.label() == Some(tl!("Playhead"))
                })
                .filter_map(|(_, node)| node.bounds())
                .map(|bounds| egui::pos2(bounds.x0 as f32 + 4.0, bounds.y0 as f32 + 4.0))
                .collect();
            places.sort_by(|a, b| a.y.total_cmp(&b.y));
            assert_eq!(places.len(), 2, "the Monitor's and the Timeline panel's");
            let place = if lowest {
                places.last()
            } else {
                places.first()
            };
            let place = place.copied().unwrap_or_default();
            let _ = window.click_at(place, egui::PointerButton::Primary);
            let _ = window.press(Key::A, Modifiers::COMMAND);
            let _ = window.pass(vec![egui::Event::Text(typed.to_owned())]);
            let _ = window.press(Key::Enter, Modifiers::NONE);
            at(window)
        };
        assert_eq!(
            type_time(&mut window, false, "00;00;30;00"),
            900.0,
            "the Monitor's"
        );
        assert_eq!(
            type_time(&mut window, true, "00;00;25;00"),
            750.0,
            "the Timeline panel's"
        );
        let day = 2_589_408.0;
        assert_eq!(
            type_time(&mut window, false, "30;00;00;00"),
            day + 1.0,
            "past a day"
        );
        let _ = window.press(Key::ArrowRight, Modifiers::NONE);
        assert_eq!(at(&window), day, "→ there");
    }

    /// M6.1741: Timeline ▸ Add Chapter Points at Interval… counts the whole timeline, as the ruler's menu does: a timeline of
    /// six video clips (36.036 s, a chapter point at the start of each) gets one more every half a minute, at 30 s (on its
    /// GOP). (The menu bar's counted the timeline's first video clip, 6.006 s, and said and added none.)
    #[test]
    fn chapter_points_at_an_interval_are_added_over_the_whole_timeline() {
        let (_dir, mut window, id) = timeline_of_videos(6);
        let on = crate::monitor_show::OnMonitor::Timeline(id);
        let end = window.app.monitor_seconds(on);
        assert!((end - 36.036).abs() < 1e-6, "{end} s");
        // The dialog open, every half a minute: how long it counts the timeline, and what it says it adds.
        let every_half_a_minute = |window: &mut Window| {
            let opened = window.app.chapter_interval.expect("the dialog is open");
            window.app.chapter_interval = Some(crate::context_menus::ChapterInterval {
                minutes: 0.5,
                ..opened
            });
            let shown = window.settle();
            let said = shown
                .iter()
                .find(|(text, _)| text.ends_with(" chapter points will be added."))
                .map(|(text, _)| text.clone());
            (opened.duration, said)
        };
        // From the ruler's menu.
        let ruler = flag_of(&window, "Chapter 1") - egui::vec2(0.0, 12.0);
        let (_, pps) = crate::timeline_view::view_scroll(&window.ctx, id).unwrap();
        let _ = window.click_at(
            ruler + egui::vec2((3.0 * pps) as f32, 0.0),
            egui::PointerButton::Secondary,
        );
        let _ = window.click(tl!("Add Chapter Points at Interval…"));
        let (counted, said) = every_half_a_minute(&mut window);
        assert!((counted - end).abs() < 1e-6, "the ruler's: {counted} s");
        assert_eq!(said.as_deref(), Some("1 chapter points will be added."));
        let _ = window.click(tl!("Cancel"));
        assert!(window.app.chapter_interval.is_none());
        // From the menu bar.
        window
            .app
            .queued_actions
            .push(crate::actions::Action::AddChapterPointsAtInterval);
        let _ = window.settle();
        let (counted, said) = every_half_a_minute(&mut window);
        // (Each clip has its chapter point.)
        let chapters = |window: &Window| -> Vec<i64> {
            let timeline = window.app.session.project.timeline(id).unwrap();
            timeline
                .chapters
                .iter()
                .map(|chapter| chapter.time.0)
                .collect()
        };
        let before = chapters(&window);
        assert_eq!(before.len(), 6, "{before:?}");
        let _ = window.click(tl!("OK"));
        let added: Vec<f64> = chapters(&window)
            .into_iter()
            .filter(|time| !before.contains(time))
            .map(crate::timeline_view::ticks_to_seconds)
            .collect();
        assert_eq!(
            (counted, said.as_deref(), added.len()),
            (end, Some("1 chapter points will be added."), 1),
            "the menu bar's: {added:?}"
        );
        // (At the first frame of the GOP 30 s is in, frame 885 (its GOPs are 15 frames long), as one put there by hand.)
        let frame = 1001.0 / 30_000.0;
        assert!((added[0] - 885.0 * frame).abs() < 1e-6, "{added:?}");
    }

    /// M6.1742: keys pressed several times in one pass (quickly one after another, which a busy window gets in one pass) go
    /// as far as pressed one by one: in the Timeline Viewer, → and ← three frames, Page Down and Page Up two edit points,
    /// Ctrl+Z and Ctrl+Shift+Z two steps, + and - (View ▸ Zoom In and Zoom Out) two zooms each way, and L twice from
    /// stopped plays a step faster than real time. (Each went once: egui's `consume_key` takes every press of a key and
    /// says only that it was pressed.)
    #[test]
    fn keys_pressed_again_in_a_pass_go_as_far_as_pressed_one_by_one() {
        let frame = 1001.0 / 30_000.0;
        let (_dir, mut window, id) = timeline_of_videos(3);
        // With the playhead at frame `from`, the frame `key` pressed `times` in a pass takes it to.
        let pressed = |window: &mut Window, (from, key, times): (f64, Key, usize)| {
            crate::timeline_view::set_playhead_seconds(&window.ctx, id, from * frame);
            let _ = window.settle();
            let _ = window.press_times(key, Modifiers::NONE, times);
            let at = crate::timeline_view::playhead_seconds(&window.ctx, id) / frame;
            (at * 1000.0).round() / 1000.0
        };
        // (The edit points are the clips' starts and ends, every 180 frames.)
        let stepped = [
            (240.0, Key::ArrowRight, 3),
            (240.0, Key::ArrowLeft, 3),
            (100.0, Key::PageDown, 2),
            (500.0, Key::PageUp, 2),
        ]
        .map(|keys| pressed(&mut window, keys));
        assert_eq!(stepped, [243.0, 237.0, 360.0, 180.0], "the playhead");
        // Two chapter points added, each a step of its own.
        let chapters = |window: &Window| {
            let timeline = window.app.session.project.timeline(id).unwrap();
            timeline.chapters.len()
        };
        let before = chapters(&window);
        for at in [60.0, 90.0] {
            let time = crate::timeline_view::seconds_to_ticks(at * frame);
            let _ = window.run(
                "timeline.addChapter",
                json!({ "timeline": id.0, "time": time }),
            );
        }
        assert_eq!(chapters(&window), before + 2);
        let _ = window.press_times(Key::Z, Modifiers::COMMAND, 2);
        let undone = chapters(&window);
        let _ = window.press_times(Key::Z, Modifiers::COMMAND | Modifiers::SHIFT, 2);
        assert_eq!(
            (undone, chapters(&window)),
            (before, before + 2),
            "Undo and Redo"
        );
        // The timeline's zoom (from where it fits the window, the least).
        let pps = |window: &Window| {
            crate::timeline_view::view_scroll(&window.ctx, id)
                .unwrap()
                .1
        };
        let fits = pps(&window);
        let _ = window.press_times(Key::Plus, Modifiers::NONE, 2);
        let larger = pps(&window) / fits;
        let _ = window.press_times(Key::Minus, Modifiers::NONE, 2);
        let back = pps(&window) / fits;
        assert!(
            (larger - 1.25 * 1.25).abs() < 1e-9 && (back - 1.0).abs() < 1e-9,
            "zoomed {larger}, then {back}"
        );
        // L twice from stopped.
        assert!(!window.app.is_playing());
        let _ = window.press_times(Key::L, Modifiers::NONE, 2);
        let speed = window.app.playback_speed;
        let playing = window.app.is_playing();
        window.app.stop_playback();
        assert_eq!(
            (playing, speed),
            (true, crate::playback::speed_step(1.0, true)),
            "L twice"
        );
    }

    /// M6.1742: ↑ and ↓ pressed several times in one pass on the Project panel's row that has the keyboard go as many rows,
    /// as pressed one by one, with Shift too. (They went a row, and the other presses were lost.)
    #[test]
    fn the_arrows_pressed_again_in_a_pass_go_as_many_rows() {
        let dir = disccraft_test_support::TempDir::new("arrows-again").unwrap();
        let mut window = window(&dir);
        let rows = rows_in(&window, Panel::Project);
        let names: Vec<String> = rows.iter().map(|(_, name, _)| name.clone()).collect();
        assert!(names.len() > 3, "{names:?}");
        window.ask_of(rows[0].0, Action::Focus);
        let _ = window.press_times(Key::ArrowDown, Modifiers::NONE, 3);
        assert_eq!(
            (keyboard(&window), chosen_in(&window, Panel::Project)),
            (names[3].clone(), vec![names[3].clone()]),
            "↓ three times"
        );
        let _ = window.press_times(Key::ArrowUp, Modifiers::SHIFT, 2);
        assert_eq!(
            (keyboard(&window), chosen_in(&window, Panel::Project)),
            (names[1].clone(), names[1..=3].to_vec()),
            "Shift+↑ twice"
        );
    }

    /// M6.1677, as in Encore CS6's Monitor (docs/encore-behavior.md 9.155): the playhead dragged on the timeline's ruler or
    /// the Monitor's bar while the timeline plays, and held still with the button down, plays on from there and goes on
    /// playing as it is held. (It waited for the button to be let go; and the playhead was put back under the pointer each
    /// pass, so that held still it began again there.)
    #[test]
    fn a_playhead_dragged_and_held_still_plays_on_from_there() {
        let (_dir, mut window, made) = several_clips();
        let id = made.timeline;
        let ctx = window.ctx.clone();
        let at = |window: &Window| crate::timeline_view::playhead_seconds(&window.ctx, id);
        let (_, pps) = crate::timeline_view::view_scroll(&ctx, id).unwrap();
        let ruler = flag_of(&window, "Chapter 1") - egui::vec2(0.0, 12.0);
        let told = window.told();
        let (_, bar) = told
            .iter()
            .find(|(_, node)| node.role() == Role::Slider && node.label() == Some("Playhead"))
            .expect("the Monitor's bar");
        let bar = bar.bounds().unwrap();
        let bar_at = |part: f64| {
            egui::pos2(
                (bar.x0 + (bar.x1 - bar.x0) * part) as f32,
                ((bar.y0 + bar.y1) / 2.0) as f32,
            )
        };
        let button = |at, pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        for (place, from, to) in [
            (
                "the ruler",
                ruler + egui::vec2(pps as f32, 0.0),
                ruler + egui::vec2(4.0 * pps as f32, 0.0),
            ),
            ("the Monitor's bar", bar_at(0.1), bar_at(0.4)),
        ] {
            window.app.toggle_playback(&ctx);
            let _ = window.pass(Vec::new());
            assert!(window.app.playback.is_some(), "{place}: it plays");
            let _ = window.pass(vec![egui::Event::PointerMoved(from), button(from, true)]);
            for step in 1..=4_u8 {
                let to = from + (to - from) * (f32::from(step) / 4.0);
                let _ = window.pass(vec![egui::Event::PointerMoved(to)]);
            }
            let dragged = at(&window);
            assert!(dragged > 2.0, "{place}: dragged to {dragged}");
            // Held still (a pass is a quarter of a second of the window's time, and time passes as it plays).
            for _ in 0..6 {
                let _ = window.pass(Vec::new());
            }
            assert!(
                window.app.playback.is_some(),
                "{place}: held still, it plays"
            );
            // M6.1738: and it goes on as time passes, still held, to a second past where it was dragged (it was to be there
            // after the 2.4 s of the passes: on a busy computer its pictures can come later than that).
            let started = std::time::Instant::now();
            while at(&window) <= dragged + 1.0 {
                assert!(
                    window.app.playback.is_some(),
                    "{place}: held still, it plays"
                );
                assert!(
                    started.elapsed() < disccraft_test_support::LONGEST_WAIT,
                    "{place}: from {dragged} it played to {}",
                    at(&window)
                );
                std::thread::sleep(std::time::Duration::from_millis(20));
                let _ = window.pass(Vec::new());
            }
            let _ = window.pass(vec![button(to, false)]);
            assert!(window.app.is_playing(), "{place}: let go, it plays on");
            window.app.stop_playback();
            let _ = window.pass(vec![egui::Event::PointerGone]);
        }
    }

    /// M6.1685: a press on the Monitor's bar held longer than a click (a slow click) takes the playhead there, as a click
    /// does. Since M6.1677 only a drag that moved moved it: the slow click moved it nowhere.
    #[test]
    fn a_slow_click_on_the_monitors_bar_takes_the_playhead_there() {
        let (_dir, mut window, made) = several_clips();
        let id = made.timeline;
        let at = |window: &Window| crate::timeline_view::playhead_seconds(&window.ctx, id);
        let told = window.told();
        let (_, bar) = told
            .iter()
            .find(|(_, node)| node.role() == Role::Slider && node.label() == Some("Playhead"))
            .expect("the Monitor's bar");
        let bar = bar.bounds().unwrap();
        let bar_at = |part: f64| {
            egui::pos2(
                (bar.x0 + (bar.x1 - bar.x0) * part) as f32,
                ((bar.y0 + bar.y1) / 2.0) as f32,
            )
        };
        let button = |at, pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        // Pressed, held for `held` passes (a quarter of a second each), and let go.
        let click = |window: &mut Window, place: egui::Pos2, held: u8| {
            let _ = window.pass(vec![egui::Event::PointerMoved(place), button(place, true)]);
            for _ in 0..held {
                let _ = window.pass(Vec::new());
            }
            let _ = window.pass(vec![button(place, false)]);
            let _ = window.pass(vec![egui::Event::PointerGone]);
        };
        click(&mut window, bar_at(0.6), 0);
        let clicked = at(&window);
        assert!(clicked > 1.0, "a click took it to {clicked}");
        click(&mut window, bar_at(0.0), 0);
        assert!(at(&window) < 0.1, "a click took it to {}", at(&window));
        click(&mut window, bar_at(0.6), 4);
        assert_eq!(at(&window), clicked, "a press held for a second");
    }

    /// M6.1615, as in Encore CS6 (docs/encore-behavior.md 9.145): a pick whip (the timeline's End Action's) dropped on a
    /// chapter's flag links to the chapter; dropped on the subtitle clip under the flag, on the ruler above it, or just
    /// beside it, it links nothing. Before, a drop anywhere a few points either side of the chapter's time linked.
    #[test]
    fn a_pick_whip_links_to_a_chapter_on_its_flag_alone() {
        use crate::flowchart::{NodeId as FlowNode, Port};
        use crate::pickwhip::PickWhip;
        let (_dir, mut window, made) = several_clips();
        let second = 254_016_000_000_i64;
        let _ = window.run(
            "timeline.addChapter",
            json!({ "timeline": made.timeline.0, "time": 4 * second }),
        );
        let _ = window.settle();
        let end_action = |window: &Window| {
            let found = window.app.session.project.timeline(made.timeline).unwrap();
            found.end_action.clone()
        };
        let drop_at = |window: &mut Window, at: egui::Pos2| {
            egui::DragAndDrop::set_payload(
                &window.ctx,
                PickWhip(Port::EndAction(FlowNode::Timeline(made.timeline))),
            );
            let _ = window.pass(vec![egui::Event::PointerMoved(at)]);
            let _ = window.pass(vec![egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }]);
            egui::DragAndDrop::clear_payload(&window.ctx);
            let _ = window.pass(vec![egui::Event::PointerGone]);
            let _ = window.settle();
        };
        let before = end_action(&window);
        let flag = flag_of(&window, "Chapter 2");
        // "Again" (3 to 5 s) is under the flag at 4 s.
        let under = egui::pos2(flag.x, clip_rect(&window, AGAIN).center().y);
        for (place, at) in [
            ("the clip under the flag", under),
            ("the ruler above the flag", flag - egui::vec2(0.0, 12.0)),
            ("beside the flag", flag + egui::vec2(6.0, 0.0)),
        ] {
            drop_at(&mut window, at);
            assert_eq!(
                end_action(&window),
                before,
                "a drop on {place} links nothing"
            );
        }
        drop_at(&mut window, flag);
        assert_eq!(
            end_action(&window),
            disccraft_project::Link::Timeline {
                id: made.timeline,
                chapter: 1
            }
        );
    }

    /// Where the `nth` clip named `name` is (0 the first).
    fn nth_clip_rect(window: &Window, name: &str, nth: usize) -> egui::Rect {
        clips_told(window)
            .into_iter()
            .filter(|(told, _, _)| told == name)
            .nth(nth)
            .map(|(_, rect, _)| rect)
            .unwrap_or_else(|| panic!("no {name:?} {nth}"))
    }

    /// The Properties panel's texts after a pass, the Timeline Viewer in front again after.
    fn properties_show(window: &mut Window, texts: &[&str]) {
        window.app.show_panel(Panel::Properties);
        let _ = window.settle();
        for text in texts {
            assert!(window.shows(text), "Properties shows {text:?}");
        }
        window.app.show_panel(Panel::TimelineViewer);
        let _ = window.settle();
    }

    /// One audio clip, two audio clips of one file, two subtitle clips: each has its kind's sheet.
    fn chosen_clips_have_their_sheet(window: &mut Window) {
        click_clip(window, FIRST_SOUND, Modifiers::NONE);
        properties_show(window, &[tl!("Audio Clip"), "sound.wav", tl!("Source In:")]);
        let second = nth_clip_rect(window, FIRST_SOUND, 1).center();
        let _ = window.click_with_keys(second, Modifiers::SHIFT);
        assert_eq!(clips_chosen(window).len(), 2);
        // The same file and length: its name and length are shared.
        properties_show(window, &[tl!("Audio Clip"), "sound.wav", "00;00;01;00"]);
        click_clip(window, HELLO, Modifiers::NONE);
        properties_show(window, &[tl!("Subtitle Clip"), "Hello"]);
        click_clip(window, AGAIN, Modifiers::SHIFT);
        properties_show(window, &[tl!("Subtitle Clip"), "<< 2 Values >>"]);
    }

    /// The chapter points of the timeline told of under the canvas: their names and whether each is chosen.
    fn chapters_told(window: &Window) -> Vec<(String, bool)> {
        on_canvas(window, "Main, Timeline")
            .into_iter()
            .filter(|(_, name, _)| name.starts_with("Chapter "))
            .map(|(_, name, chosen)| (name, chosen))
            .collect()
    }

    /// Ctrl+A chooses the chapter points too (Mixed Selection with the clips); Delete takes them away but the first, with
    /// the clips, in one step; Shift+click on a flag adds one, and takes it away again.
    fn chapters_are_chosen_with_the_clips(window: &mut Window, made: SeveralClips) {
        let second = 254_016_000_000_i64;
        for at in [4, 7] {
            let _ = window.run(
                "timeline.addChapter",
                json!({ "timeline": made.timeline.0, "time": at * second }),
            );
        }
        let _ = window.settle();
        let chapters = |window: &Window| {
            let found = window.app.session.project.timeline(made.timeline).unwrap();
            found.chapters.len()
        };
        assert_eq!(chapters(window), 3);
        click_clip(window, HELLO, Modifiers::NONE);
        let _ = window.press(Key::A, Modifiers::COMMAND);
        assert_eq!(clips_chosen(window).len(), 5);
        let told = chapters_told(window);
        assert!(told.iter().all(|(_, chosen)| *chosen), "{told:?}");
        properties_show(window, &[tl!("Mixed Selection")]);
        let _ = window.press(Key::Delete, Modifiers::NONE);
        assert_eq!(
            window.app.session.undo_label(),
            Some("Clear Timeline Objects")
        );
        assert_eq!(clips_left(window, made), (Vec::new(), 0));
        assert_eq!(chapters(window), 1);
        let _ = window.press(Key::Z, Modifiers::COMMAND);
        assert_eq!(chapters(window), 3);
        assert_eq!(clips_left(window, made).1, 2);
        // Shift+click on the second chapter point's flag adds it to Hello.
        click_clip(window, HELLO, Modifiers::NONE);
        let flag = |window: &Window| {
            let told = window.told();
            let canvas = on_canvas(window, "Main, Timeline");
            let (node, ..) = canvas
                .iter()
                .find(|(_, name, _)| name == "Chapter 2")
                .unwrap();
            let (_, found) = told.iter().find(|(id, _)| id == node).unwrap();
            let b = found.bounds().unwrap();
            egui::pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32)
        };
        let at = flag(window);
        let _ = window.click_with_keys(at, Modifiers::SHIFT);
        assert_eq!(clips_chosen(window), [HELLO]);
        assert_eq!(
            chapters_told(window),
            [
                ("Chapter 1".to_owned(), false),
                ("Chapter 2".to_owned(), true),
                ("Chapter 3".to_owned(), false)
            ]
        );
        properties_show(window, &[tl!("Mixed Selection")]);
        let at = flag(window);
        let _ = window.click_with_keys(at, Modifiers::SHIFT);
        assert!(chapters_told(window).iter().all(|(_, chosen)| !chosen));
        assert_eq!(clips_chosen(window), [HELLO]);
    }

    /// Where the flag of the chapter point told of as `name` is.
    fn flag_of(window: &Window, name: &str) -> egui::Pos2 {
        let told = window.told();
        let canvas = on_canvas(window, "Main, Timeline");
        let (node, ..) = canvas
            .iter()
            .find(|(_, found, _)| found == name)
            .unwrap_or_else(|| panic!("no {name:?}"));
        let (_, found) = told.iter().find(|(id, _)| id == node).unwrap();
        let b = found.bounds().unwrap();
        egui::pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32)
    }

    /// M6.1358, as in Encore CS6 (docs/encore-behavior.md 9.97): two chapter points chosen alone (a click on a flag, and
    /// Shift+click on another) have the Chapter sheet, the names they do not share `<< 2 Values >>`; a drag of one's flag
    /// moves both as far, and a name typed in the sheet names both, each in one step.
    fn chapters_alone_have_their_sheet_and_move_together(window: &mut Window, made: SeveralClips) {
        let chapters = |window: &Window| -> Vec<(String, i64)> {
            let found = window.app.session.project.timeline(made.timeline).unwrap();
            let chapters = found.chapters.iter();
            chapters
                .map(|chapter| (chapter.name.clone(), chapter.time.0))
                .collect()
        };
        let at = flag_of(window, "Chapter 2");
        let _ = window.click_with_keys(at, Modifiers::NONE);
        let at = flag_of(window, "Chapter 3");
        let _ = window.click_with_keys(at, Modifiers::SHIFT);
        assert!(clips_chosen(window).is_empty());
        let chosen: Vec<bool> = chapters_told(window).iter().map(|(_, on)| *on).collect();
        assert_eq!(chosen, [false, true, true]);
        properties_show(
            window,
            &[tl!("Chapter"), "<< 2 Values >>", tl!("End Action:")],
        );
        // The drag of one flag moves both by a second (30 frames: the timeline has no video to snap them to).
        let before = chapters(window);
        let (_, pps) = crate::timeline_view::view_scroll(&window.ctx, made.timeline).unwrap();
        let from = flag_of(window, "Chapter 2");
        let _ = window.drag(from, from + egui::vec2(pps as f32, 0.0));
        assert_eq!(window.app.session.undo_label(), Some("Move Clips"));
        let after = chapters(window);
        assert_eq!(after[0], before[0]);
        let moved = after[1].1 - before[1].1;
        assert!(moved > 0, "{before:?} {after:?}");
        assert_eq!(after[2].1 - before[2].1, moved);
        let chosen: Vec<bool> = chapters_told(window).iter().map(|(_, on)| *on).collect();
        assert_eq!(chosen, [false, true, true], "they stay chosen");
        let _ = window.press(Key::Z, Modifiers::COMMAND);
        assert_eq!(chapters(window), before);
        // A name typed in the sheet names both.
        window.app.show_panel(Panel::Properties);
        let _ = window.settle();
        let _ = window.type_into("<< 2 Values >>", "Same");
        let names: Vec<String> = chapters(window).into_iter().map(|(name, _)| name).collect();
        assert_eq!(names[1..], ["Same", "Same"]);
        assert_ne!(names[0], "Same");
        window.app.show_panel(Panel::TimelineViewer);
        let _ = window.settle();
        let _ = window.press(Key::Z, Modifiers::COMMAND);
        assert_eq!(chapters(window), before);
    }

    /// The names of the clips of [`several_clips`].
    const HELLO: &str = "Hello, Subtitle 1";
    const AGAIN: &str = "Again, Subtitle 1";
    const THIRD: &str = "Third, Subtitle 1";
    /// M6.1487: the keyboard's menu of the Timeline Viewer is of the clip chosen alone: a sound clip's has its rows,
    /// and its Clear Audio Clip takes that clip; Clear Video Clip takes the video clip chosen, not the one under the
    /// playhead. (Before, the keys' menu had no sound clip's rows, and took the video clip under the playhead.)
    #[test]
    fn the_keyboard_menu_of_the_timeline_is_of_the_clip_chosen() {
        use crate::timeline_view::ClipPick;
        let (dir, mut window, made) = several_clips();
        let id = made.timeline;
        let mut stills = Vec::new();
        for (name, shade) in [("first.png", 60_u8), ("second.png", 200)] {
            let path = dir.join(name);
            let mut bytes = Vec::new();
            let mut encoder = png::Encoder::new(&mut bytes, 64, 48);
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            let pixels = vec![shade; 64 * 48 * 3];
            encoder
                .write_header()
                .unwrap()
                .write_image_data(&pixels)
                .unwrap();
            std::fs::write(&path, bytes).unwrap();
            let asset = window.run("asset.import", json!({ "path": path }))["asset"]
                .as_u64()
                .unwrap();
            let _ = window.run(
                "timeline.appendVideo",
                json!({ "timeline": id.0, "asset": asset, "stillSeconds": 3 }),
            );
            stills.push(disccraft_project::AssetId(asset));
        }
        let _ = window.settle();
        let menu_on_the_canvas = |window: &mut Window| {
            window.ask_of(canvas(window, "Main, Timeline"), Action::Focus);
            let _ = window.press(Key::Menu, Modifiers::NONE);
        };
        let greyed = |window: &Window, row: &str| window.told_as(row).map(Node::is_disabled);
        let video_rows = [tl!("Clear Video Clip"), tl!("Ripple Delete")];
        // The sound clip at 10 s chosen, the playhead at 1 s.
        let second = nth_clip_rect(&window, FIRST_SOUND, 1).center();
        let _ = window.click_with_keys(second, Modifiers::NONE);
        crate::timeline_view::set_playhead_seconds(&window.ctx, id, 1.0);
        let _ = window.settle();
        menu_on_the_canvas(&mut window);
        assert!(
            shows(&window, tl!("Clear Audio Clip")),
            "{:?}",
            window.shown
        );
        // M6.1520: the video clip under the playhead is not the one chosen: its rows are grey (before, they took it).
        for row in video_rows {
            assert_eq!(greyed(&window, row), Some(true), "{row} from the keys");
        }
        let _ = window.press(Key::Escape, Modifiers::NONE);
        menu_on_the_canvas(&mut window);
        window.ask(tl!("Clear Audio Clip"), Action::Click);
        let _ = window.settle();
        let clips = |window: &Window| {
            let timeline = window.app.session.project.timeline(id).unwrap();
            let track = &timeline.audio[0];
            1 + track.more.len()
        };
        assert_eq!(clips(&window), 1);
        // The second still chosen, the playhead in the first.
        window.app.choose_clips(id, vec![ClipPick::Video(1)]);
        crate::timeline_view::set_playhead_seconds(&window.ctx, id, 1.0);
        let _ = window.settle();
        menu_on_the_canvas(&mut window);
        window.ask(tl!("Clear Video Clip"), Action::Click);
        let _ = window.settle();
        let timeline = window.app.session.project.timeline(id).unwrap();
        let shown: Vec<_> = std::iter::once(timeline.video)
            .chain(timeline.more_video.iter().copied())
            .collect();
        assert!(shown.contains(&stills[0]), "{shown:?}");
        assert!(!shown.contains(&stills[1]), "{shown:?}");
        // Nothing chosen: the rows are of the clip under the playhead, as before.
        window.app.choose_clips(id, Vec::new());
        let _ = window.settle();
        menu_on_the_canvas(&mut window);
        for row in video_rows {
            assert_eq!(
                greyed(&window, row),
                Some(false),
                "{row} with nothing chosen"
            );
        }
    }

    /// M6.1487: Add Chapter Point Here is grey on a chapter point, as in Encore CS6 (docs/encore-behavior.md 6.3): on a
    /// marker right-clicked, and from the keys on one at the playhead (the first is at the start) or on the one chosen.
    /// (Before, it added another point a little way off the marker, and at the start told "invalid project: chapter time
    /// must be positive".)
    #[test]
    fn add_chapter_point_here_is_grey_on_a_chapter_point() {
        let (_dir, mut window, made) = several_clips();
        let id = made.timeline;
        let four = 4 * 254_016_000_000_i64;
        let _ = window.run(
            "timeline.addChapter",
            json!({ "timeline": id.0, "time": four }),
        );
        let _ = window.settle();
        let greyed = |window: &Window| {
            window
                .told_as(tl!("Add Chapter Point Here"))
                .map(Node::is_disabled)
        };
        let mut seen = Vec::new();
        for seconds in [0.0, 4.0, 2.0] {
            crate::timeline_view::set_playhead_seconds(&window.ctx, id, seconds);
            let _ = window.settle();
            window.ask_of(canvas(&window, "Main, Timeline"), Action::Focus);
            let _ = window.press(Key::Menu, Modifiers::NONE);
            seen.push((seconds, greyed(&window)));
            let _ = window.press(Key::Escape, Modifiers::NONE);
        }
        assert_eq!(
            seen,
            [(0.0, Some(true)), (4.0, Some(true)), (2.0, Some(false))]
        );
        // The second marker, right-clicked with the playhead away from it; then chosen, from the keys.
        let marker = window.told().iter().find_map(|(id, node)| {
            (node.role() == Role::ListItem
                && node.label().is_some_and(|l| l.starts_with("Chapter 2")))
            .then_some(*id)
        });
        let marker = marker.unwrap();
        let bounds = window
            .told()
            .iter()
            .find(|(id, _)| *id == marker)
            .unwrap()
            .1
            .bounds()
            .unwrap();
        let at = egui::pos2(
            ((bounds.x0 + bounds.x1) / 2.0) as f32,
            ((bounds.y0 + bounds.y1) / 2.0) as f32,
        );
        let _ = window.click_at(at, egui::PointerButton::Secondary);
        assert_eq!(greyed(&window), Some(true));
        let _ = window.press(Key::Escape, Modifiers::NONE);
        let _ = window.click_at(at, egui::PointerButton::Primary);
        window.ask_of(canvas(&window, "Main, Timeline"), Action::Focus);
        let _ = window.press(Key::Menu, Modifiers::NONE);
        assert_eq!(greyed(&window), Some(true));
        let chapters = window
            .app
            .session
            .project
            .timeline(id)
            .unwrap()
            .chapters
            .len();
        assert_eq!(chapters, 2);
    }

    /// M6.1590, as in Encore CS6 (docs/encore-behavior.md 9.140): on a timeline of 99 chapter points, Add Chapter Point is
    /// grey in the Timeline menu and in the timeline's right-click menu, and its * adds none and says nothing, on a DVD and
    /// on a Blu-ray Disc alike; with one taken away they work again. (Before, the rows were not grey, and the 100th was
    /// refused on a DVD with "Not done, as it would make an error: There are more than 99 chapters." in the status bar,
    /// and added on a Blu-ray Disc.)
    #[test]
    fn add_chapter_point_is_grey_on_99_chapter_points() {
        use crate::menu_model::MenuCommand;
        for kind in ["dvd", "bluRay"] {
            let (_dir, mut window, made) = several_clips();
            let id = made.timeline;
            let _ = window.run("disc.setKind", json!({ "kind": kind }));
            // 98 more, a tenth of a second apart (the timeline has no video to snap them to).
            let tenth = 254_016_000_000_i64 / 10;
            for n in 1..99_i64 {
                let _ = window.run(
                    "timeline.addChapter",
                    json!({ "timeline": id.0, "time": n * tenth }),
                );
            }
            let count = |window: &Window| {
                let found = window.app.session.project.timeline(id);
                found.map_or(0, |found| found.chapters.len())
            };
            assert_eq!(count(&window), 99, "{kind}");
            let menu_row = |window: &Window| {
                let add = MenuCommand::Action(crate::actions::Action::AddChapterPoint);
                crate::menu_bar_tests::rows(&window.app)
                    .into_iter()
                    .find(|row| row.command == Some(add.clone()))
                    .map(|row| row.enabled)
            };
            let here = |window: &mut Window| {
                window.ask_of(canvas(window, "Main, Timeline"), Action::Focus);
                let _ = window.press(Key::Menu, Modifiers::NONE);
                let greyed = window
                    .told_as(tl!("Add Chapter Point Here"))
                    .map(Node::is_disabled);
                let _ = window.press(Key::Escape, Modifiers::NONE);
                greyed
            };
            let star = |window: &mut Window| {
                window.ask_of(canvas(window, "Main, Timeline"), Action::Focus);
                let _ = window.pass(vec![egui::Event::Text("*".to_owned())]);
                let _ = window.settle();
            };
            // The playhead away from the points, before the end of the sound.
            crate::timeline_view::set_playhead_seconds(&window.ctx, id, 10.5);
            let _ = window.settle();
            assert_eq!(menu_row(&window), Some(false), "{kind}: the Timeline menu");
            assert_eq!(
                here(&mut window),
                Some(true),
                "{kind}: the right-click menu"
            );
            window.app.status.clear();
            star(&mut window);
            assert_eq!(count(&window), 99, "{kind}: *");
            assert_eq!(window.app.status, "", "{kind}: * says nothing");
            // One taken away: they work again.
            let _ = window.run(
                "timeline.removeChapter",
                json!({ "timeline": id.0, "chapter": 98 }),
            );
            let _ = window.settle();
            assert_eq!(count(&window), 98, "{kind}");
            assert_eq!(
                menu_row(&window),
                Some(true),
                "{kind}: 98, the Timeline menu"
            );
            assert_eq!(
                here(&mut window),
                Some(false),
                "{kind}: 98, the right-click menu"
            );
            star(&mut window);
            assert_eq!(count(&window), 99, "{kind}: * adds the 99th");
        }
    }

    /// The Timeline menu's Add Chapter Point: whether it can be chosen (`None`: no such row).
    fn add_chapter_row(window: &Window) -> Option<bool> {
        let add = crate::menu_model::MenuCommand::Action(crate::actions::Action::AddChapterPoint);
        crate::menu_bar_tests::rows(&window.app)
            .into_iter()
            .find(|row| row.command == Some(add.clone()))
            .map(|row| row.enabled)
    }

    /// The chapter points of timeline `id`.
    fn chapters_of(window: &Window, id: disccraft_project::TimelineId) -> usize {
        let found = window.app.session.project.timeline(id);
        found.map_or(0, |found| found.chapters.len())
    }

    /// With the playhead of `id` at `at`: whether Add Chapter Point can be chosen in the Timeline menu, how many * added,
    /// and how many the menu's row added after (the playhead a quarter of a second on).
    fn star_and_row(
        window: &mut Window,
        id: disccraft_project::TimelineId,
        at: f64,
    ) -> (Option<bool>, usize, usize) {
        let before = chapters_of(window, id);
        crate::timeline_view::set_playhead_seconds(&window.ctx, id, at);
        let _ = window.settle();
        let row = add_chapter_row(window);
        let _ = window.pass(vec![egui::Event::Text("*".to_owned())]);
        let _ = window.settle();
        let star = chapters_of(window, id) - before;
        crate::timeline_view::set_playhead_seconds(&window.ctx, id, at + 0.25);
        let _ = window.settle();
        window
            .app
            .queued_actions
            .push(crate::actions::Action::AddChapterPoint);
        let _ = window.settle();
        (row, star, chapters_of(window, id) - before - star)
    }

    /// M6.1598, as Encore CS6 (docs/encore-behavior.md 9.141): Timeline ▸ Add Chapter Point and its * add a chapter point
    /// at the playhead of the timeline of the panel in use: the Timeline Viewer's, or the Monitor's while it shows that
    /// timeline. With the Project panel in use, whatever is chosen there (a slideshow, a menu, an asset, the timeline the
    /// viewer shows), the row is grey and * adds none, also with the Timeline Viewer in front; likewise with the Timelines
    /// panel in use, and with the Monitor in use while it shows a slideshow. (M6.1596 added to the Timeline Viewer's
    /// timeline while it was in front or a timeline was chosen.)
    #[test]
    fn add_chapter_point_follows_the_panel_in_use() {
        let (_dir, mut window, made) = several_clips();
        let id = made.timeline;
        let _ = window.run("menu.create", json!({ "name": "Picked" }));
        let _ = window.run("slideshow.create", json!({ "name": "Show" }));
        window.app.select(Selection::Timeline(id));
        window.app.show_panel(Panel::TimelineViewer);
        window.app.show_panel(Panel::Monitor);
        let _ = window.settle();
        let names: Vec<String> = rows_in(&window, Panel::Project)
            .into_iter()
            .map(|(_, name, _)| name)
            .collect();
        let named = |end: &str| {
            names
                .iter()
                .find(|name| name.ends_with(end) || name.starts_with(end))
                .unwrap_or_else(|| panic!("no {end:?} in {names:?}"))
                .clone()
        };
        // (M6.1757: a second apart, each * 0.4 seconds or more from the chapter points before it; the row, a quarter of a
        // second on, puts one 0.4 seconds after it.)
        let mut at = 0.5;
        for name in [
            named(", Slideshow"),
            named(", Menu"),
            named("sound.wav"),
            named("Main, Timeline"),
        ] {
            let row = inside(&window, row_named(&window, &name).unwrap());
            let _ = window.click_at(row, egui::PointerButton::Primary);
            assert_eq!(window.app.active_panel, Some(Panel::Project), "{name}");
            assert!(
                window.app.panel_front(Panel::TimelineViewer),
                "{name}: the Timeline Viewer stays"
            );
            assert_eq!(
                star_and_row(&mut window, id, at),
                (Some(false), 0, 0),
                "{name}: the row, *, the row"
            );
            at += 1.0;
        }
        // The Timeline Viewer in use: at its playhead.
        window.ask_of(canvas(&window, "Main, Timeline"), Action::Focus);
        let _ = window.settle();
        assert_eq!(window.app.active_panel, Some(Panel::TimelineViewer));
        assert_eq!(
            star_and_row(&mut window, id, at),
            (Some(true), 1, 1),
            "the Timeline Viewer"
        );
        at += 1.0;
        // The Monitor in use, showing the timeline: at the same playhead.
        let monitor = window
            .app
            .panel_bodies
            .iter()
            .find(|(panel, _)| *panel == Panel::Monitor)
            .map(|(_, body)| body.center())
            .unwrap();
        let _ = window.click_at(monitor, egui::PointerButton::Primary);
        assert_eq!(window.app.active_panel, Some(Panel::Monitor));
        assert_eq!(
            star_and_row(&mut window, id, at),
            (Some(true), 1, 1),
            "the Monitor"
        );
        at += 1.0;
        // The Monitor in use, showing the slideshow of the viewer in front.
        window.app.show_panel(Panel::SlideshowViewer);
        let _ = window.settle();
        assert_eq!(window.app.active_panel, Some(Panel::Monitor));
        assert_eq!(
            star_and_row(&mut window, id, at),
            (Some(false), 0, 0),
            "the Monitor showing a slideshow"
        );
        // The Timelines panel in use, with the timeline chosen there.
        window.app.show_panel(Panel::TimelineViewer);
        window.app.show_panel(Panel::Timelines);
        let _ = window.settle();
        let (row, ..) = rows_in(&window, Panel::Timelines)
            .into_iter()
            .find(|(_, name, _)| name.starts_with("Main"))
            .unwrap();
        let _ = window.click_at(inside(&window, row), egui::PointerButton::Primary);
        assert_eq!(window.app.active_panel, Some(Panel::Timelines));
        assert_eq!(window.app.selection, Selection::Timeline(id));
        assert_eq!(
            star_and_row(&mut window, id, at),
            (Some(false), 0, 0),
            "the Timelines panel"
        );
    }

    /// M6.1602: with the Monitor in use, Timeline ▸ Add Chapter Point and * add a chapter point at its playhead also
    /// with its frame maximized and with the Monitor in one frame with the Timeline Viewer, and the Monitor stays in
    /// front and in use. Before, they went through the Timeline Viewer: maximized, the viewer was not drawn and nothing
    /// was added, until the frame was back to its size (then one, at the playhead of that time); in one frame, the
    /// first * put the viewer in front of the Monitor, and the row after it, and the next * and row, did nothing (the
    /// row grey).
    #[test]
    fn add_chapter_point_from_the_monitor_maximized_or_in_one_frame_with_the_viewer() {
        use craft_behavior::dock::{Action as DockAction, DockPlacement};
        for case in ["maximized", "in one frame"] {
            let (_dir, mut window, made) = several_clips();
            let id = made.timeline;
            window.app.show_panel(Panel::Monitor);
            if case == "maximized" {
                window.app.maximized_panel = Some(Panel::Monitor);
            } else {
                window.app.apply_dock(vec![DockAction::move_beside(
                    Panel::TimelineViewer,
                    Panel::Monitor,
                    DockPlacement::tab(None),
                )]);
                window.app.show_panel(Panel::Monitor);
            }
            let _ = window.settle();
            let monitor = (window.app.panel_bodies.iter())
                .find_map(|(panel, body)| (*panel == Panel::Monitor).then_some(body.center()))
                .unwrap();
            let _ = window.click_at(monitor, egui::PointerButton::Primary);
            assert_eq!(window.app.active_panel, Some(Panel::Monitor), "{case}");
            for at in [2.0, 3.0] {
                assert_eq!(
                    star_and_row(&mut window, id, at),
                    (Some(true), 1, 1),
                    "{case}: at {at} s, the row, *, the row"
                );
                assert!(
                    window.app.panel_front(Panel::Monitor),
                    "{case}: at {at} s, the Monitor stays in front"
                );
                assert_eq!(window.app.active_panel, Some(Panel::Monitor), "{case}");
            }
            // Back to its size and the Timeline Viewer in front, the playhead elsewhere: none is added then.
            window.app.maximized_panel = None;
            crate::timeline_view::set_playhead_seconds(&window.ctx, id, 7.0);
            window.app.show_panel(Panel::TimelineViewer);
            let _ = window.settle();
            assert_eq!(chapters_of(&window, id), 5, "{case}: after");
        }
    }

    /// M6.1598, as Encore CS6 (docs/encore-behavior.md 9.141): a timeline or a slideshow opened from the Project panel
    /// (a double-click, Enter) has its viewer in use after, with the keyboard: Add Chapter Point and * add to the timeline
    /// opened. A menu opened there leaves the Project panel in use, and a timeline opened by a double-click in the
    /// Timelines panel leaves that panel in use (the row grey). A timeline opened with a chapter point chosen in the
    /// Timeline Viewer has that chapter's sheet in Properties, else its own. (Before, the Project panel stayed in use and
    /// Properties showed the timeline's sheet.)
    #[test]
    fn opening_from_the_project_panel_puts_its_viewer_in_use() {
        let (_dir, mut window, made) = several_clips();
        let id = made.timeline;
        let _ = window.run("menu.create", json!({ "name": "Picked" }));
        let _ = window.run("slideshow.create", json!({ "name": "Show" }));
        let four = 4 * 254_016_000_000_i64;
        let _ = window.run(
            "timeline.addChapter",
            json!({ "timeline": id.0, "time": four }),
        );
        let _ = window.settle();
        let at = |window: &Window, name: &str| {
            let names: Vec<String> = rows_in(window, Panel::Project)
                .into_iter()
                .map(|(_, name, _)| name)
                .collect();
            let found = names.iter().find(|row| row.ends_with(name)).unwrap();
            inside(window, row_named(window, found).unwrap())
        };
        let main = at(&window, "Main, Timeline");
        let menu = at(&window, "Picked, Menu");
        let show = at(&window, "Show, Slideshow");
        // A double-click.
        let _ = window.click_at(menu, egui::PointerButton::Primary);
        assert_eq!(window.app.active_panel, Some(Panel::Project));
        let _ = window.pass(twice(main));
        let _ = window.settle();
        assert_eq!(window.app.selection, Selection::Timeline(id));
        assert_eq!(
            window.app.active_panel,
            Some(Panel::TimelineViewer),
            "a double-click"
        );
        assert_eq!(window.app.chapter_focus, None, "no chapter point chosen");
        assert_eq!(
            star_and_row(&mut window, id, 2.0),
            (Some(true), 1, 1),
            "a double-click"
        );
        // Enter.
        let _ = window.click_at(main, egui::PointerButton::Primary);
        assert_eq!(window.app.active_panel, Some(Panel::Project));
        let _ = window.press(Key::Enter, Modifiers::NONE);
        let _ = window.settle();
        assert_eq!(
            window.app.active_panel,
            Some(Panel::TimelineViewer),
            "Enter"
        );
        // A slideshow's viewer; a menu leaves the Project panel in use.
        let _ = window.pass(twice(show));
        let _ = window.settle();
        assert_eq!(window.app.active_panel, Some(Panel::SlideshowViewer));
        let _ = window.pass(twice(menu));
        let _ = window.settle();
        assert_eq!(window.app.active_panel, Some(Panel::Project));
        // The chapter point at 4 s chosen in the Timeline Viewer: its sheet when the timeline opens.
        crate::timeline_view::set_selected_chapter(&window.ctx, id, Some(1));
        let _ = window.pass(twice(main));
        let _ = window.settle();
        assert_eq!(window.app.chapter_focus, Some((id, 1)), "Chapter 2");
        let _ = window.click_at(menu, egui::PointerButton::Primary);
        assert_eq!(window.app.chapter_focus, None, "a menu chosen");
        crate::timeline_view::set_selected_chapter(&window.ctx, id, None);
        let _ = window.pass(twice(main));
        let _ = window.settle();
        assert_eq!(window.app.chapter_focus, None, "none chosen");
        // A double-click in the Timelines panel: that panel stays in use.
        window.app.show_panel(Panel::Timelines);
        let _ = window.settle();
        let (row, ..) = rows_in(&window, Panel::Timelines)
            .into_iter()
            .find(|(_, name, _)| name.starts_with("Main"))
            .unwrap();
        let _ = window.pass(twice(inside(&window, row)));
        let _ = window.settle();
        assert!(window.app.panel_front(Panel::TimelineViewer));
        assert_eq!(window.app.active_panel, Some(Panel::Timelines));
        assert_eq!(
            star_and_row(&mut window, id, 5.0),
            (Some(false), 0, 0),
            "the Timelines panel"
        );
    }

    /// M6.1598, as Encore CS6 (docs/encore-behavior.md 9.141): a click on a chapter's row of the Timelines panel chooses
    /// the chapter (its sheet in Properties) and leaves the viewers, the Timeline Viewer's chapter point chosen and its
    /// playhead as they are, the Timelines panel in use. A double-click on the row, and Open in its right-click menu, open
    /// the chapter with the Monitor in front: the Timeline Viewer in front with the playhead and the chapter point chosen
    /// on it, in use after. (Before, a click brought the Timeline Viewer forward with that chapter point chosen, and an
    /// open left the Monitor behind and the Timelines panel in use.)
    #[test]
    fn a_chapters_row_chooses_and_opens_as_encores() {
        let (_dir, mut window, made) = several_clips();
        let id = made.timeline;
        let four = 4 * 254_016_000_000_i64;
        let _ = window.run(
            "timeline.addChapter",
            json!({ "timeline": id.0, "time": four }),
        );
        window.app.show_panel(Panel::Timelines);
        let _ = window.settle();
        let (row, ..) = rows_in(&window, Panel::Timelines)
            .into_iter()
            .find(|(_, name, _)| name.starts_with("Main"))
            .unwrap();
        let _ = window.click_at(inside(&window, row), egui::PointerButton::Primary);
        assert_eq!(window.app.selection, Selection::Timeline(id));
        let behind = |window: &mut Window| {
            // The Slideshow Viewer shares the Timeline Viewer's group, the Menu Viewer the Monitor's.
            window.app.show_panel(Panel::SlideshowViewer);
            window.app.show_panel(Panel::MenuViewer);
            window.app.active_panel = Some(Panel::Timelines);
            crate::timeline_view::set_playhead_seconds(&window.ctx, id, 6.0);
            crate::timeline_view::set_selected_chapter(&window.ctx, id, None);
            let _ = window.settle();
        };
        let chapter_row = |window: &Window, name: &str| {
            let rows = rows_in(window, Panel::Timelines);
            let found = rows.iter().find(|(_, row, _)| row == name);
            inside(
                window,
                found.unwrap_or_else(|| panic!("{name}: {rows:?}")).0,
            )
        };
        let playhead = |window: &Window| crate::timeline_view::playhead_seconds(&window.ctx, id);
        behind(&mut window);
        let second = chapter_row(&window, "Chapter 2");
        let _ = window.click_at(second, egui::PointerButton::Primary);
        let _ = window.settle();
        assert_eq!(window.app.chapter_focus, Some((id, 1)), "a click");
        assert!(
            !window.app.panel_front(Panel::TimelineViewer),
            "a click leaves the viewers"
        );
        assert!(!window.app.panel_front(Panel::Monitor), "a click");
        assert_eq!(
            crate::timeline_view::selected_chapter(&window.ctx, id),
            None,
            "a click: the viewer's chapter point"
        );
        assert!(
            (playhead(&window) - 6.0).abs() < 1e-6,
            "a click: the playhead"
        );
        assert_eq!(window.app.active_panel, Some(Panel::Timelines));
        let opened = |window: &Window, index: usize, how: &str| {
            // The chapter's own time (the engine puts a chapter point on a frame).
            let seconds = window
                .app
                .session
                .project
                .timeline(id)
                .and_then(|timeline| timeline.chapters.get(index))
                .map(|point| point.time.seconds())
                .unwrap();
            assert!(window.app.panel_front(Panel::Monitor), "{how}: the Monitor");
            assert!(
                window.app.panel_front(Panel::TimelineViewer),
                "{how}: the Timeline Viewer"
            );
            assert_eq!(
                crate::timeline_view::selected_chapter(&window.ctx, id),
                Some(index),
                "{how}: the chapter point"
            );
            assert_eq!(window.app.chapter_focus, Some((id, index)), "{how}");
            assert!(
                (playhead(window) - seconds).abs() < 1e-6,
                "{how}: the playhead at {} for {seconds}",
                playhead(window)
            );
            assert_eq!(
                window.app.active_panel,
                Some(Panel::TimelineViewer),
                "{how}: in use"
            );
        };
        let _ = window.pass(twice(second));
        let _ = window.settle();
        opened(&window, 1, "a double-click");
        behind(&mut window);
        let first = chapter_row(&window, "Chapter 1");
        let _ = window.click_at(first, egui::PointerButton::Secondary);
        let _ = window.click(tl!("Open"));
        let _ = window.settle();
        opened(&window, 0, "Open");
    }

    /// M6.1598, as Encore CS6 (docs/encore-behavior.md 9.141): Add Chapter Point is grey with the playhead on a chapter
    /// point (the first is at the start): Timeline ▸ Add Chapter Point, the Monitor's Add Chapter and the Timeline
    /// Viewer's, and * adds none and says nothing. The Timeline Viewer's Add Chapter is grey on a timeline of 99 too, as
    /// the others since M6.1590. (Before, the row and the viewer's button were not grey there, the Monitor's only at the
    /// start, and * told "invalid project: chapter time already exists".)
    #[test]
    fn add_chapter_is_grey_on_a_chapter_point() {
        let (_dir, mut window, made) = several_clips();
        let id = made.timeline;
        let four = 4 * 254_016_000_000_i64;
        let _ = window.run(
            "timeline.addChapter",
            json!({ "timeline": id.0, "time": four }),
        );
        window.app.show_panel(Panel::Monitor);
        let _ = window.settle();
        window.ask_of(canvas(&window, "Main, Timeline"), Action::Focus);
        let _ = window.settle();
        assert_eq!(window.app.active_panel, Some(Panel::TimelineViewer));
        // Whether each Add Chapter can be pressed: the Monitor's and the Timeline Viewer's.
        let buttons = |window: &Window| -> Vec<bool> {
            let told = window.told().iter();
            told.filter(|(_, node)| node.label() == Some(tl!("Add Chapter")))
                .map(|(_, node)| !node.is_disabled())
                .collect()
        };
        let mut seen = Vec::new();
        for seconds in [4.0, 0.0, 2.0] {
            crate::timeline_view::set_playhead_seconds(&window.ctx, id, seconds);
            let _ = window.settle();
            let row = add_chapter_row(&window);
            let pressable = buttons(&window);
            window.app.status.clear();
            let _ = window.pass(vec![egui::Event::Text("*".to_owned())]);
            let _ = window.settle();
            let said = !window.app.status.is_empty();
            seen.push((seconds, pressable, row, chapters_of(&window, id), said));
            if seconds == 2.0 {
                let _ = window.run(
                    "timeline.removeChapter",
                    json!({ "timeline": id.0, "chapter": 1 }),
                );
                let _ = window.settle();
            }
        }
        // (the playhead, the two buttons, the row, the chapter points after *, whether the status bar said something)
        assert_eq!(
            seen,
            [
                (4.0, vec![false, false], Some(false), 2, false),
                (0.0, vec![false, false], Some(false), 2, false),
                (2.0, vec![true, true], Some(true), 3, true),
            ]
        );
        // 99: the Timeline Viewer's too.
        let tenth = 254_016_000_000_i64 / 10;
        // (4 s has one already.)
        for n in (1..99_i64).filter(|n| *n != 40) {
            let _ = window.run(
                "timeline.addChapter",
                json!({ "timeline": id.0, "time": n * tenth }),
            );
        }
        assert_eq!(chapters_of(&window, id), 99);
        crate::timeline_view::set_playhead_seconds(&window.ctx, id, 10.55);
        let _ = window.settle();
        assert_eq!(buttons(&window), [false, false], "99");
    }

    const FIRST_SOUND: &str = "sound.wav, Audio 1";

    /// The timeline and the subtitles of [`several_clips`].
    #[derive(Clone, Copy)]
    struct SeveralClips {
        timeline: disccraft_project::TimelineId,
        words: disccraft_project::AssetId,
    }

    /// A window showing the timeline "Main" in the Timeline Viewer: subtitles Hello (1 to 2.5 s), Again (3 to 5 s) and
    /// Third (6 to 8 s), and a second of sound at 0 and at 10 s.
    fn several_clips() -> (disccraft_test_support::TempDir, Window, SeveralClips) {
        let dir = disccraft_test_support::TempDir::new("several-clips").unwrap();
        let srt = dir.join("words.srt");
        let words = "1\n00:00:01,000 --> 00:00:02,500\nHello\n\n2\n00:00:03,000 --> 00:00:05,000\nAgain\n\n\
                     3\n00:00:06,000 --> 00:00:08,000\nThird\n";
        std::fs::write(&srt, words).unwrap();
        // A second of quiet 48 kHz mono sound.
        let samples = 48_000_u32;
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + samples * 2).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        for field in [16_u32, 0x0001_0001, 48_000, 96_000, 0x0010_0002] {
            wav.extend_from_slice(&field.to_le_bytes());
        }
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(samples * 2).to_le_bytes());
        wav.resize(wav.len() + (samples * 2) as usize, 0);
        let sound = dir.join("sound.wav");
        std::fs::write(&sound, wav).unwrap();
        let mut window = Window::new();
        window.app.language = crate::i18n::Language::En;
        window.ctx.enable_accesskit();
        window.runtime_keys = true;
        let made = window.run("timeline.create", json!({ "name": "Main" }));
        let timeline = disccraft_project::TimelineId(made["timeline"].as_u64().unwrap());
        let words = window.run("asset.import", json!({ "path": srt }))["asset"]
            .as_u64()
            .unwrap();
        let sound = window.run("asset.import", json!({ "path": sound }))["asset"]
            .as_u64()
            .unwrap();
        let _ = window.run(
            "timeline.addSubtitleTrack",
            json!({ "timeline": timeline.0, "asset": words }),
        );
        let _ = window.run(
            "timeline.addAudioTrack",
            json!({ "timeline": timeline.0, "asset": sound }),
        );
        let ten = 10 * 254_016_000_000_i64;
        let _ = window.run(
            "timeline.addAudioClip",
            json!({ "timeline": timeline.0, "track": 0, "asset": sound, "time": ten }),
        );
        window.app.select(Selection::Timeline(timeline));
        window.app.show_panel(Panel::TimelineViewer);
        let _ = window.settle();
        let made = SeveralClips {
            timeline,
            words: disccraft_project::AssetId(words),
        };
        (dir, window, made)
    }

    /// Each clip of [`several_clips`] told of under the canvas: its name, where it is and whether it is chosen.
    fn clips_told(window: &Window) -> Vec<(String, egui::Rect, bool)> {
        let told = window.told();
        let bounds = |node: NodeId| {
            let (_, found) = told.iter().find(|(id, _)| *id == node).unwrap();
            let b = found.bounds().unwrap();
            egui::Rect::from_min_max(
                egui::pos2(b.x0 as f32, b.y0 as f32),
                egui::pos2(b.x1 as f32, b.y1 as f32),
            )
        };
        on_canvas(window, "Main, Timeline")
            .into_iter()
            .filter(|(_, name, _)| name.ends_with(", Subtitle 1") || name.ends_with(", Audio 1"))
            .map(|(node, name, chosen)| (name, bounds(node), chosen))
            .collect()
    }

    /// Where the first clip named `name` is.
    fn clip_rect(window: &Window, name: &str) -> egui::Rect {
        clips_told(window)
            .into_iter()
            .find(|(told, _, _)| told == name)
            .map(|(_, rect, _)| rect)
            .unwrap_or_else(|| panic!("no {name:?}"))
    }

    /// The names of the clips chosen.
    fn clips_chosen(window: &Window) -> Vec<String> {
        clips_told(window)
            .into_iter()
            .filter(|(_, _, chosen)| *chosen)
            .map(|(name, _, _)| name)
            .collect()
    }

    /// Clicks the first clip named `name`, with `modifiers` held.
    fn click_clip(window: &mut Window, name: &str, modifiers: Modifiers) {
        let at = clip_rect(window, name).center();
        let _ = window.click_with_keys(at, modifiers);
    }

    /// The texts of the subtitles of [`several_clips`] and where they start and end.
    fn cues_now(window: &mut Window, made: SeveralClips) -> Vec<(String, f64, f64)> {
        let cues = window.app.subtitle_cues(made.words);
        cues.iter()
            .map(|cue| (cue.text.clone(), cue.start, cue.end))
            .collect()
    }

    /// Whether `one` and `other` seconds are the same time.
    fn same_time(one: f64, other: f64) -> bool {
        (one - other).abs() < 1e-6
    }

    /// Shift+click adds and takes away, across tracks; a click keeps them, one on an empty place lets go; a box chooses.
    fn several_clips_are_chosen(window: &mut Window, made: SeveralClips) {
        let shift = Modifiers::SHIFT;
        click_clip(window, HELLO, Modifiers::NONE);
        click_clip(window, THIRD, shift);
        assert_eq!(clips_chosen(window), [HELLO, THIRD]);
        click_clip(window, FIRST_SOUND, shift);
        assert_eq!(clips_chosen(window).len(), 3);
        window.app.show_panel(Panel::Properties);
        let _ = window.settle();
        assert!(window.shows("Mixed Selection"), "clips of two kinds");
        window.app.show_panel(Panel::TimelineViewer);
        let _ = window.settle();
        click_clip(window, THIRD, shift);
        assert_eq!(clips_chosen(window), [FIRST_SOUND, HELLO]);
        // A plain click on one of them keeps them; one on an empty place of the tracks lets go of them, and the
        // playhead stays.
        click_clip(window, HELLO, Modifiers::NONE);
        assert_eq!(clips_chosen(window).len(), 2);
        let playhead = crate::timeline_view::playhead_seconds(&window.ctx, made.timeline);
        let (h, a) = (clip_rect(window, HELLO), clip_rect(window, AGAIN));
        let gap = egui::pos2((h.max.x + a.min.x) / 2.0, h.center().y);
        let _ = window.click_at(gap, egui::PointerButton::Primary);
        assert!(clips_chosen(window).is_empty());
        let after = crate::timeline_view::playhead_seconds(&window.ctx, made.timeline);
        assert!(same_time(after, playhead), "{playhead} -> {after}");
        // A box from there over the first sound and Hello chooses them; with Shift, another over Again adds it.
        let sound_row = clip_rect(window, FIRST_SOUND).center().y;
        let _ = window.drag(gap, egui::pos2(h.min.x - 2.0, sound_row));
        assert_eq!(clips_chosen(window), [FIRST_SOUND, HELLO]);
        let _ = window.drag_with_keys(gap, a.center(), shift);
        assert_eq!(clips_chosen(window), [FIRST_SOUND, HELLO, AGAIN]);
    }

    /// A drag of one of the three chosen moves them all by as much; a drag of an edge trims that edge of each.
    fn several_clips_move_and_trim(window: &mut Window, made: SeveralClips) {
        let sound_start = |window: &Window| {
            let found = window.app.session.project.timeline(made.timeline).unwrap();
            found.audio[0].start
        };
        let before = cues_now(window, made);
        let (_, pps) = crate::timeline_view::view_scroll(&window.ctx, made.timeline).unwrap();
        let from = clip_rect(window, HELLO).center();
        let _ = window.drag(from, from + egui::vec2((0.5 * pps) as f32, 0.0));
        assert_eq!(window.app.session.undo_label(), Some("Move Clips"));
        // Half a second is 15 frames.
        assert_eq!(sound_start(window), 15);
        let half = 15.0 * 1001.0 / 30_000.0;
        let starts: Vec<f64> = cues_now(window, made).iter().map(|cue| cue.1).collect();
        let expected = [1.0 + half, 3.0 + half, 6.0];
        assert!(
            starts
                .iter()
                .zip(expected)
                .all(|(one, other)| same_time(*one, other)),
            "{starts:?}"
        );
        assert_eq!(clips_chosen(window).len(), 3, "they stay chosen");
        let _ = window.press(Key::Z, Modifiers::COMMAND);
        assert_eq!(cues_now(window, made), before);
        assert_eq!(sound_start(window), 0);
        // A drag of Again's out edge trims each one's out edge as far.
        let a = clip_rect(window, AGAIN);
        let edge = egui::pos2(a.max.x - 1.0, a.center().y);
        let _ = window.drag(edge, edge - egui::vec2((0.5 * pps) as f32, 0.0));
        assert_eq!(window.app.session.undo_label(), Some("Trim Clips"));
        let ends: Vec<f64> = cues_now(window, made).iter().map(|cue| cue.2).collect();
        let expected = [2.5 - half, 5.0 - half, 8.0];
        assert!(
            ends.iter()
                .zip(expected)
                .all(|(one, other)| same_time(*one, other)),
            "{ends:?}"
        );
        let trimmed = window
            .app
            .session
            .project
            .timeline(made.timeline)
            .unwrap()
            .audio[0]
            .trim_end;
        assert!(matches!(trimmed, Some(14..=15)), "{trimmed:?}");
        let _ = window.press(Key::Z, Modifiers::COMMAND);
        assert_eq!(cues_now(window, made), before);
    }

    /// The texts of the subtitles and the number of sound clips of [`several_clips`].
    fn clips_left(window: &mut Window, made: SeveralClips) -> (Vec<String>, usize) {
        let texts = cues_now(window, made)
            .into_iter()
            .map(|cue| cue.0)
            .collect();
        let found = window.app.session.project.timeline(made.timeline).unwrap();
        (texts, found.audio[0].clips().len())
    }

    /// Delete takes the three chosen away as one step, and Cut and the right-click's Clear on one of several chosen too.
    fn several_clips_are_cleared(window: &mut Window, made: SeveralClips) {
        let _ = window.press(Key::Delete, Modifiers::NONE);
        assert_eq!(
            window.app.session.undo_label(),
            Some("Clear Timeline Objects")
        );
        assert_eq!(clips_left(window, made), (vec!["Third".to_owned()], 1));
        let _ = window.press(Key::Z, Modifiers::COMMAND);
        let all = ["Hello", "Again", "Third"].map(str::to_owned).to_vec();
        assert_eq!(clips_left(window, made), (all.clone(), 2));
        // Cut takes them as Clear does; not subtitle clips alone (Encore greys it out then).
        click_clip(window, FIRST_SOUND, Modifiers::NONE);
        click_clip(window, HELLO, Modifiers::SHIFT);
        // Ctrl+X, as the platform sends it.
        let _ = window.pass(vec![egui::Event::Cut]);
        let _ = window.settle();
        assert_eq!(
            window.app.session.undo_label(),
            Some("Clear Timeline Objects")
        );
        let rest = ["Again", "Third"].map(str::to_owned).to_vec();
        assert_eq!(clips_left(window, made), (rest, 1));
        let _ = window.press(Key::Z, Modifiers::COMMAND);
        assert_eq!(clips_left(window, made), (all.clone(), 2));
        click_clip(window, HELLO, Modifiers::NONE);
        click_clip(window, AGAIN, Modifiers::SHIFT);
        // Ctrl+X, as the platform sends it.
        let _ = window.pass(vec![egui::Event::Cut]);
        let _ = window.settle();
        assert_eq!(
            clips_left(window, made),
            (all.clone(), 2),
            "subtitle clips alone"
        );
        // The right-click on one of several chosen: Encore's menu of a clip, for all of them.
        let at = clip_rect(window, AGAIN).center();
        let _ = window.click_at(at, egui::PointerButton::Secondary);
        assert!(window.shows(tl!("Ripple Delete")));
        let _ = window.click(tl!("Clear"));
        assert_eq!(clips_left(window, made), (vec!["Third".to_owned()], 2));
        let _ = window.press(Key::Z, Modifiers::COMMAND);
        assert_eq!(clips_left(window, made), (all, 2));
    }

    /// Select All in Track of the subtitle track's header chooses its clips; Ctrl+A every clip; Ctrl+Shift+A none.
    fn several_clips_are_chosen_by_track(window: &mut Window) {
        use crate::i18n::tlf;
        let _ = window.right_click(&tlf!("Subtitle {n}:", n = 1));
        let _ = window.click(tl!("Select All in Track"));
        assert_eq!(clips_chosen(window), [HELLO, AGAIN, THIRD]);
        click_clip(window, HELLO, Modifiers::NONE);
        let _ = window.press(Key::A, Modifiers::COMMAND);
        assert_eq!(clips_chosen(window).len(), 5);
        let _ = window.press(Key::A, Modifiers::COMMAND.plus(Modifiers::SHIFT));
        assert!(clips_chosen(window).is_empty());
    }

    /// Shift+Delete (Ripple Delete): the first sound and Hello go; the sound after it on its track moves up by a
    /// second, the subtitles after Hello by its length.
    fn several_clips_are_ripple_deleted(window: &mut Window, made: SeveralClips) {
        click_clip(window, FIRST_SOUND, Modifiers::NONE);
        click_clip(window, HELLO, Modifiers::SHIFT);
        let _ = window.press(Key::Backspace, Modifiers::SHIFT);
        assert_eq!(window.app.session.undo_label(), Some("Ripple Delete"));
        let cues = cues_now(window, made);
        let texts: Vec<&str> = cues.iter().map(|cue| cue.0.as_str()).collect();
        assert_eq!(texts, ["Again", "Third"]);
        assert!(same_time(cues[0].1, 1.5), "{cues:?}");
        let found = window.app.session.project.timeline(made.timeline).unwrap();
        assert_eq!(found.audio[0].clips().len(), 1);
        assert!(found.audio[0].start < 300, "{}", found.audio[0].start);
        let _ = window.press(Key::Z, Modifiers::COMMAND);
        let all = ["Hello", "Again", "Third"].map(str::to_owned).to_vec();
        assert_eq!(clips_left(window, made), (all, 2));
    }

    /// M6.1605: the black a timeline keeps after its last clip (a shorter file put in its place, docs/encore-behavior.md
    /// 9.142) is the end of that clip in the Timeline Viewer, as in Encore CS6: the timeline is as long as before, the clip
    /// reaches to the end of the black, and its out edge dragged in takes the black off as far, in one step. (Before, the
    /// timeline ended with the shorter file.)
    #[test]
    fn the_black_kept_after_the_last_clip_is_the_end_of_it() {
        use disccraft_mpeg2venc::encoder::FrameRate as Rate;
        let dir = disccraft_test_support::TempDir::new("kept-black-end").unwrap();
        let (long, short) = (dir.join("long.m2v"), dir.join("short.m2v"));
        std::fs::write(
            &long,
            crate::title_formats::tests::progressive_720(Rate::Fps29_97, 60),
        )
        .unwrap();
        std::fs::write(
            &short,
            crate::title_formats::tests::progressive_720(Rate::Fps29_97, 30),
        )
        .unwrap();
        let mut window = Window::new();
        window.app.language = crate::i18n::Language::En;
        window.ctx.enable_accesskit();
        window.runtime_keys = true;
        let _ = window.run("file.new", json!({ "kind": "dvd" }));
        let asset = window.run("asset.import", json!({ "path": long }))["asset"]
            .as_u64()
            .unwrap();
        let made = window.run("timeline.create", json!({ "asset": asset, "name": "Main" }));
        let id = made["timeline"].as_u64().unwrap();
        let timeline = disccraft_project::TimelineId(id);
        window.app.select(Selection::Timeline(timeline));
        window.app.show_panel(Panel::TimelineViewer);
        let _ = window.settle_media();
        assert!(window.settle_timeline(id));
        let frame = 1001.0 / 30_000.0;
        let clip = |window: &Window| -> egui::Rect {
            let told = window.told();
            let things = on_canvas(window, "Main, Timeline");
            let (node, ..) = things
                .iter()
                .find(|(_, name, _)| name.ends_with(", Video"))
                .unwrap_or_else(|| panic!("no video clip: {things:?}"));
            let (_, found) = told.iter().find(|(told, _)| told == node).unwrap();
            let b = found.bounds().unwrap();
            egui::Rect::from_min_max(
                egui::pos2(b.x0 as f32, b.y0 as f32),
                egui::pos2(b.x1 as f32, b.y1 as f32),
            )
        };
        let whole = clip(&window).width();
        let _ = window.run("asset.setPath", json!({ "asset": asset, "path": short }));
        let _ = window.settle_media();
        assert!(window.settle_timeline(id));
        let kept = |window: &Window| {
            window
                .app
                .session
                .project
                .timeline(timeline)
                .unwrap()
                .end_gap
        };
        assert_eq!(kept(&window), 30);
        let seconds = window.app.timeline_seconds(timeline);
        assert!((seconds - 60.0 * frame).abs() < 1e-6, "{seconds}");
        let at = clip(&window);
        assert!((at.width() - whole).abs() < 1.5, "{} {whole}", at.width());
        // Its out edge dragged in by 15 frames: 15 of the black are left.
        let (_, pps) = crate::timeline_view::view_scroll(&window.ctx, timeline).unwrap();
        let edge = egui::pos2(at.max.x - 1.0, at.center().y);
        let _ = window.drag(edge, edge - egui::vec2((15.0 * frame * pps) as f32, 0.0));
        assert_eq!(window.app.session.undo_label(), Some("Trim Video Clip"));
        assert!(matches!(kept(&window), 14..=16), "{}", kept(&window));
        let _ = window.press(Key::Z, Modifiers::COMMAND);
        assert_eq!(kept(&window), 30);
    }

    /// M6.1619: the black an audio clip keeps after its sound (a shorter sound put in the place of the one the title was
    /// as long as, docs/encore-behavior.md 9.146) is the end of that clip in the Timeline Viewer, as in Encore CS6: the
    /// clip reaches to where it ended (the title's whole frames), the timeline is as long as before, and the clip's out edge
    /// dragged into the black changes nothing; the clip taken off, the timeline is as long as its video. (Before, M6.1605,
    /// the black was the timeline's, after its video: the clip ended with its sound, and the timeline kept its length
    /// without it.)
    #[test]
    fn the_black_an_audio_clip_keeps_is_the_end_of_it() {
        use disccraft_mpeg2venc::encoder::FrameRate as Rate;
        let dir = disccraft_test_support::TempDir::new("sound-black-end").unwrap();
        let film = dir.join("film.m2v");
        std::fs::write(
            &film,
            crate::title_formats::tests::progressive_720(Rate::Fps29_97, 30),
        )
        .unwrap();
        // 3 seconds and 1 second of quiet 48 kHz mono sound.
        let wav = |name: &str, samples: u32| {
            let mut wav = Vec::new();
            wav.extend_from_slice(b"RIFF");
            wav.extend_from_slice(&(36 + samples * 2).to_le_bytes());
            wav.extend_from_slice(b"WAVEfmt ");
            for field in [16_u32, 0x0001_0001, 48_000, 96_000, 0x0010_0002] {
                wav.extend_from_slice(&field.to_le_bytes());
            }
            wav.extend_from_slice(b"data");
            wav.extend_from_slice(&(samples * 2).to_le_bytes());
            wav.resize(wav.len() + samples as usize * 2, 0);
            let path = dir.join(name);
            std::fs::write(&path, wav).unwrap();
            path
        };
        let (song, short) = (wav("song.wav", 144_000), wav("short.wav", 48_000));
        let mut window = Window::new();
        window.app.language = crate::i18n::Language::En;
        window.ctx.enable_accesskit();
        window.runtime_keys = true;
        let _ = window.run("file.new", json!({ "kind": "dvd" }));
        let video = window.run("asset.import", json!({ "path": film }))["asset"]
            .as_u64()
            .unwrap();
        let tune = window.run("asset.import", json!({ "path": song }))["asset"]
            .as_u64()
            .unwrap();
        let made = window.run("timeline.create", json!({ "asset": video, "name": "Main" }));
        let id = made["timeline"].as_u64().unwrap();
        let _ = window.run(
            "timeline.addAudioTrack",
            json!({ "timeline": id, "asset": tune }),
        );
        let timeline = disccraft_project::TimelineId(id);
        window.app.select(Selection::Timeline(timeline));
        window.app.show_panel(Panel::TimelineViewer);
        let _ = window.settle_media();
        assert!(window.settle_timeline(id));
        let frame = 1001.0 / 30_000.0;
        let clip = |window: &Window| -> egui::Rect {
            let told = window.told();
            let things = on_canvas(window, "Main, Timeline");
            let (node, ..) = things
                .iter()
                .find(|(_, name, _)| name.ends_with(", Audio 1"))
                .unwrap_or_else(|| panic!("no audio clip: {things:?}"));
            let (_, found) = told.iter().find(|(told, _)| told == node).unwrap();
            let b = found.bounds().unwrap();
            egui::Rect::from_min_max(
                egui::pos2(b.x0 as f32, b.y0 as f32),
                egui::pos2(b.x1 as f32, b.y1 as f32),
            )
        };
        let whole = clip(&window);
        let _ = window.run("asset.setPath", json!({ "asset": tune, "path": short }));
        let _ = window.settle_media();
        assert!(window.settle_timeline(id));
        let kept = |window: &Window| {
            let found = window.app.session.project.timeline(timeline).unwrap();
            (found.end_gap, found.audio[0].end_gap)
        };
        assert_eq!(kept(&window), (0, 60));
        let seconds = window.app.timeline_seconds(timeline);
        assert!((seconds - 90.0 * frame).abs() < 1e-6, "{seconds}");
        // (To the 90 frames of the title, from the 89.91 of the sound it had: 90 as Encore counts them, M6.1661; 89,
        // its whole frames, before.)
        let (_, pps) = crate::timeline_view::view_scroll(&window.ctx, timeline).unwrap();
        let at = clip(&window);
        let lost = -0.09 * frame * pps;
        assert!(
            (at.min.x - whole.min.x).abs() < 1.5
                && (at.max.x - whole.max.x + lost as f32).abs() < 1.5,
            "{at:?} {whole:?}"
        );
        // Its out edge dragged into the black: nothing changes.
        let label = window.app.session.undo_label().map(str::to_owned);
        let edge = egui::pos2(at.max.x - 1.0, at.center().y);
        let _ = window.drag(edge, edge - egui::vec2((15.0 * frame * pps) as f32, 0.0));
        assert_eq!(kept(&window), (0, 60));
        assert_eq!(window.app.session.undo_label().map(str::to_owned), label);
        // The clip taken off: as long as the video.
        let _ = window.run(
            "timeline.removeAudioClip",
            json!({ "timeline": id, "track": 0, "clip": 0 }),
        );
        let _ = window.settle();
        let seconds = window.app.timeline_seconds(timeline);
        assert!((seconds - 30.0 * frame).abs() < 1e-6, "{seconds}");
    }
}
