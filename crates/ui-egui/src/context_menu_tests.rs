//! M6.1487: the context menus (a right-click; the context-menu key or Shift+F10), the panels' menus (the ≡ at a
//! panel's top right, a tab's right-click), every row chosen with the mouse and with the keys, in the first state of
//! the menu bar's tests ([`crate::menu_bar_tests::STATES`]) where it can be chosen: it does something, it acts on what
//! was right-clicked, and it leaves the panel right-clicked the one in use.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::cell::Cell;
use std::collections::BTreeSet;
use std::path::Path;
use std::rc::Rc;

use egui::accesskit::Role;
use egui::{Key, Modifiers, PointerButton, Pos2, Rect};

use crate::menu_bar_tests::{self as bar, STATES, State};
use crate::ui_test::Window;
use crate::workspace::Panel;

/// Where a menu is opened in its panel.
#[derive(Clone, Copy)]
enum Opener {
    /// A thing told to assistive technology: its role and its name.
    Node(Role, &'static str),
    /// The first thing told to assistive technology with the role whose name passes the test.
    Named(Role, fn(&str) -> bool),
    /// A place found otherwise (a thing of the Menu Viewer's menu).
    Find(fn(&Window) -> Option<Pos2>),
    /// Painted text: the lowest of that text in the panel (a row, not the panel's preview above it).
    Text(&'static str),
    /// A point of the panel's inside, from its top left (a negative coordinate from its bottom right).
    At(f32, f32),
    /// The panel's tab (its right-click).
    Tab,
    /// The ≡ of the panel's frame (a click).
    PanelMenu,
}

/// A menu to choose every row of: where it opens.
#[derive(Clone, Copy)]
struct Case {
    name: &'static str,
    panel: Panel,
    opener: Opener,
}

impl Case {
    /// Whether the menu opens with a click (the ≡), not a right-click.
    fn clicked(&self) -> bool {
        matches!(self.opener, Opener::PanelMenu)
    }
}

/// A row to choose: the case's menu, the submenu it is in (if any), its label.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Row {
    case: usize,
    path: Vec<String>,
}

/// Where `panel`'s inside was drawn.
fn body(window: &Window, panel: Panel) -> Option<Rect> {
    window
        .app
        .panel_bodies
        .iter()
        .find(|(drawn, _)| *drawn == panel)
        .map(|(_, rect)| *rect)
}

fn rect_of(bounds: egui::accesskit::Rect) -> Rect {
    Rect::from_min_max(
        egui::pos2(bounds.x0 as f32, bounds.y0 as f32),
        egui::pos2(bounds.x1 as f32, bounds.y1 as f32),
    )
}

/// Where the widget told as `node` can be pointed at: the part of it its clip shows (accesskit tells the whole of a row
/// a list shows only in part, or not at all: under the list's own edge, the row of buttons below it), else (a thing
/// painted, no widget) the whole of it.
fn seen_rect(window: &Window, node: egui::accesskit::NodeId, bounds: Rect) -> Rect {
    let clipped = window.ctx.viewport(|viewport| {
        [&viewport.this_pass.widgets, &viewport.prev_pass.widgets]
            .into_iter()
            .find_map(|widgets| {
                widgets.layers().find_map(|(_, rects)| {
                    (rects.iter())
                        .find(|widget| widget.id.accesskit_id() == node)
                        .map(|widget| widget.interact_rect)
                })
            })
    });
    clipped.unwrap_or(bounds)
}

/// Where `case` opens its menu in this pass, and the thing told there (to see whether a right-click chose it).
fn opener_at(window: &Window, case: &Case) -> Option<(Pos2, Option<egui::accesskit::NodeId>)> {
    let body = body(window, case.panel)?;
    let told = window.told();
    match case.opener {
        // (Not a grey one: it has no menu.)
        Opener::Node(role, name) => told.iter().find_map(|(id, node)| {
            let rect = seen_rect(window, *id, rect_of(node.bounds()?)).intersect(body);
            let named = node.role() == role && node.label() == Some(name);
            (named && !node.is_disabled() && rect.is_positive()).then(|| (rect.center(), Some(*id)))
        }),
        Opener::Named(role, test) => told.iter().find_map(|(id, node)| {
            let rect = seen_rect(window, *id, rect_of(node.bounds()?)).intersect(body);
            let named = node.role() == role && node.label().is_some_and(test);
            (named && !node.is_disabled() && rect.is_positive()).then(|| (rect.center(), Some(*id)))
        }),
        Opener::Find(find) => find(window).map(|at| (at, None)),
        Opener::Text(text) => window
            .shown
            .iter()
            .filter(|(shown, rect)| shown == text && body.contains(rect.center()))
            .max_by(|a, b| a.1.center().y.total_cmp(&b.1.center().y))
            .map(|(_, rect)| (rect.center(), None)),
        Opener::At(x, y) => {
            let x = if x < 0.0 {
                body.right() + x
            } else {
                body.left() + x
            };
            let y = if y < 0.0 {
                body.bottom() + y
            } else {
                body.top() + y
            };
            Some((egui::pos2(x, y), None))
        }
        // Where the window drew the tab (a viewer's tab is named for what it shows), left of a viewer's box (a click in
        // it opens its list).
        Opener::Tab => crate::framework::tab_rect(&window.ctx, case.panel)
            .map(|rect| (egui::pos2(rect.left() + 6.0, rect.center().y), None)),
        Opener::PanelMenu => told.iter().find_map(|(id, node)| {
            let rect = rect_of(node.bounds()?);
            (node.role() == Role::Button
                && node.label() == Some(crate::i18n::tl!("Panel Menu"))
                && rect.bottom() <= body.top() + 1.0
                && rect.bottom() >= body.top() - 40.0
                && rect.right() <= body.right() + 1.0
                && rect.left() >= body.left())
            .then(|| (rect.center(), Some(*id)))
        }),
    }
}

/// Where `case`'s menu opens, as [`opener_at`]; a row or a field scrolled out of its panel's view (told with no
/// height at its edge, or beyond it) is brought into it first: the keyboard put on it, as Tab does (Craft scrolls to
/// it), else the wheel over the panel. (A panel just brought forward tells what it paints from the pass after: one more
/// pass.)
fn find_opener(
    window: &mut Window,
    case: &Case,
) -> Option<(Pos2, Option<egui::accesskit::NodeId>)> {
    if let Some(found) = opener_at(window, case) {
        return Some(found);
    }
    let body = body(window, case.panel)?;
    // (Of the panel: in its column, and not in another panel's inside.)
    let others: Vec<Rect> = (window.app.panel_bodies.iter())
        .filter(|(panel, _)| *panel != case.panel)
        .map(|(_, rect)| *rect)
        .collect();
    let of_panel = |rect: Rect| {
        rect.left() >= body.left() - 1.0
            && rect.right() <= body.right() + 1.0
            && !others.iter().any(|other| other.contains_rect(rect))
    };
    let hidden = |window: &Window| {
        window.told().iter().find_map(|(id, node)| {
            let named = match case.opener {
                Opener::Node(role, name) => node.role() == role && node.label() == Some(name),
                Opener::Named(role, test) => node.role() == role && node.label().is_some_and(test),
                _ => false,
            };
            let rect = rect_of(node.bounds()?);
            (named && of_panel(rect)).then_some((*id, rect))
        })
    };
    if let Some((id, _)) = hidden(window) {
        window.ask_of(id, egui::accesskit::Action::Focus);
    }
    let _ = window.settle();
    let mut wheeled = false;
    for _ in 0..40 {
        if opener_at(window, case).is_some() {
            break;
        }
        let Some((_, rect)) = hidden(window) else {
            break;
        };
        let lines = if rect.center().y >= body.center().y {
            -2.0
        } else {
            2.0
        };
        wheel(window, body.center(), lines);
        wheeled = true;
    }
    if wheeled {
        let _ = window.pass(vec![egui::Event::PointerGone]);
        let _ = window.settle();
    }
    opener_at(window, case)
}

/// The wheel turned `lines` at `at` (up for more than 0), and the window settled.
fn wheel(window: &mut Window, at: Pos2, lines: f32) {
    let _ = window.pass(vec![
        egui::Event::PointerMoved(at),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: egui::vec2(0.0, lines),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: Modifiers::NONE,
        },
    ]);
    let _ = window.settle();
}

/// The rows of the menus open now (not the menu bar's names; and a drop-down list's options): label, whether it can be
/// chosen, where.
fn open_rows(window: &Window) -> Vec<(String, bool, Rect)> {
    let roles = [
        Role::MenuItem,
        Role::MenuItemCheckBox,
        Role::MenuItemRadio,
        Role::ListBoxOption,
    ];
    window
        .told()
        .iter()
        .filter_map(|(_, node)| {
            let bounds = node.bounds()?;
            (roles.contains(&node.role()) && bounds.y0 > 40.0).then(|| {
                (
                    node.label().unwrap_or("").to_owned(),
                    !node.is_disabled(),
                    rect_of(bounds),
                )
            })
        })
        .collect()
}

/// The rows of the open menu `depth` deep (0: the menu the opener opened; 1: a submenu, to its right), top down.
fn rows_at(window: &Window, depth: usize) -> Vec<(String, bool, Rect)> {
    let rows = open_rows(window);
    let mut lefts: Vec<i32> = rows.iter().map(|row| row.2.left().round() as i32).collect();
    lefts.sort_unstable();
    lefts.dedup();
    let Some(left) = lefts.get(depth) else {
        return Vec::new();
    };
    let mut found: Vec<_> = rows
        .into_iter()
        .filter(|row| row.2.left().round() as i32 == *left)
        .collect();
    found.sort_by(|a, b| a.2.top().total_cmp(&b.2.top()));
    found
}

/// Closes what is open: menus, dialogs.
fn close_all(window: &mut Window) {
    for _ in 0..3 {
        if !open_rows(window).is_empty()
            || window.app.modal_open
            || craft_menu::bar::is_open(&window.ctx)
        {
            let _ = window.press(Key::Escape, Modifiers::NONE);
        }
    }
}

/// Opens `case`'s menu with the mouse: a right-click on its opener (a click on the ≡). The thing told there, to see
/// whether it was chosen.
fn open_by_mouse(
    window: &mut Window,
    case: &Case,
) -> Result<Option<egui::accesskit::NodeId>, String> {
    let (at, node) = find_opener(window, case).ok_or("no opener")?;
    let button = if case.clicked() {
        PointerButton::Primary
    } else {
        PointerButton::Secondary
    };
    let _ = window.click_at(at, button);
    let _ = window.settle();
    if rows_at(window, 0).is_empty() {
        return Err("no menu opened".to_owned());
    }
    Ok(node)
}

/// The front thing under the pointer at `at` that takes the keyboard (a row, a canvas, a tab): of what lies on top
/// there, as a click finds it (not a row of another panel reaching under it).
fn focusable_under(window: &mut Window, at: Pos2) -> Option<egui::accesskit::NodeId> {
    let _ = window.pass(vec![egui::Event::PointerMoved(at)]);
    let _ = window.settle();
    let under: Vec<egui::Id> = window.ctx.viewport(|viewport| {
        (viewport.hits.contains_pointer.iter())
            .map(|widget| widget.id)
            .collect()
    });
    under.iter().rev().find_map(|id| {
        let node = id.accesskit_id();
        window.told().iter().find_map(|(told, found)| {
            (*told == node && found.supports_action(egui::accesskit::Action::Focus))
                .then_some(*told)
        })
    })
}

/// Opens `case`'s menu with the keys: the keyboard on its opener as Tab puts it there (a row, a field, a tab, the ≡;
/// a box, a clip or a place of a canvas is clicked first, which chooses what is there, as the keys cannot point, and
/// the keyboard put on the canvas), then the
/// context-menu key (`menu_key`) or Shift+F10 (Enter on the ≡). (A click gives no widget the keyboard in egui; nor
/// does Encore CS6 open a menu with those keys after a click on a row: docs/encore-behavior.md 9.130. A click on a row
/// would also do a row's work before it: the Project panel's click brings the item's viewer forward, as Open does.)
fn open_by_keys(window: &mut Window, case: &Case, menu_key: bool) -> Result<(), String> {
    let (at, node) = find_opener(window, case).ok_or("no opener")?;
    if case.clicked() {
        window.ask_of(node.ok_or("no button")?, egui::accesskit::Action::Focus);
        let _ = window.settle();
        let _ = window.press(Key::Enter, Modifiers::NONE);
    } else {
        // (A box or a clip told on a canvas does not take the keyboard: its canvas does, with its menu of what is
        // chosen. Painted text is on what takes the keyboard there: a row, a heading.)
        let told = |window: &Window, id: egui::accesskit::NodeId| {
            let found = window.told().iter().find(|(told, _)| *told == id);
            found.map(|(_, told)| {
                (
                    told.supports_action(egui::accesskit::Action::Focus),
                    told.role(),
                )
            })
        };
        let takes = node
            .filter(|id| told(window, *id).is_some_and(|(takes, _)| takes))
            .or_else(|| {
                let under = node
                    .is_none()
                    .then(|| focusable_under(window, at))
                    .flatten()?;
                told(window, under)
                    .is_some_and(|(_, role)| role != Role::Group)
                    .then_some(under)
            });
        if takes.is_none() {
            let _ = window.click_at(at, PointerButton::Primary);
            let _ = window.settle();
        }
        let target = takes.or_else(|| focusable_under(window, at));
        window.ask_of(
            target.ok_or("nothing there takes the keyboard")?,
            egui::accesskit::Action::Focus,
        );
        let _ = window.settle();
        if menu_key {
            let _ = window.press(Key::Menu, Modifiers::NONE);
        } else {
            let _ = window.press(Key::F10, Modifiers::SHIFT);
        }
    }
    let _ = window.settle();
    if rows_at(window, 0).is_empty() {
        let how = if case.clicked() {
            "Enter"
        } else if menu_key {
            "the menu key"
        } else {
            "Shift+F10"
        };
        return Err(format!(
            "no menu opened ({how}; the keyboard on {:?})",
            bar::focus(window)
        ));
    }
    Ok(())
}

/// Chooses `path` in the open menu with the mouse: each submenu's row (it opens), then the row.
fn pick_by_mouse(window: &mut Window, path: &[String]) -> Result<(), String> {
    for (depth, name) in path.iter().enumerate() {
        let rows = rows_at(window, depth);
        let (_, enabled, rect) = rows
            .iter()
            .find(|(label, _, _)| label == name)
            .ok_or_else(|| format!("no row {name:?}"))?;
        if !enabled {
            return Err(format!("{name:?} is grey"));
        }
        let _ = window.click_at(rect.center(), PointerButton::Primary);
    }
    Ok(())
}

/// Chooses `path` in the open menu with the keys: ↓ to each row (→ into a submenu), Enter.
fn pick_by_keys(window: &mut Window, path: &[String]) -> Result<(), String> {
    for (depth, name) in path.iter().enumerate() {
        let most = rows_at(window, depth).len() + 2;
        let mut passed = Vec::new();
        while bar::focus(window).as_deref() != Some(name.as_str()) {
            passed.push(bar::focus(window).unwrap_or_default());
            if passed.len() > most {
                passed.dedup();
                return Err(format!("↓ to {name:?}: the keyboard went over {passed:?}"));
            }
            bar::key(window, Key::ArrowDown);
        }
        if depth + 1 < path.len() {
            bar::key(window, Key::ArrowRight);
        }
    }
    bar::key(window, Key::Enter);
    Ok(())
}

/// How choosing a row went.
#[derive(Clone, Debug, PartialEq)]
enum Went {
    /// It did something; and what is not as it should be.
    Ran(Vec<String>),
    /// Nothing changed.
    Nothing,
    /// The menu did not open, or the row could not be reached.
    NotPressed(String),
    /// A submenu: its rows.
    Submenu(Vec<(String, bool)>),
}

/// Opens `case`'s menu with the mouse (`keys` `None`) or the keys.
fn open(
    window: &mut Window,
    case: &Case,
    keys: Option<bool>,
) -> Result<Option<egui::accesskit::NodeId>, String> {
    match keys {
        None => open_by_mouse(window, case),
        Some(menu_key) => open_by_keys(window, case, menu_key).map(|()| None),
    }
}

/// Chooses `row` of `case` in `window` (in `state`) with the mouse (`keys` `None`) or the keys (the context-menu key
/// or Shift+F10), and says how it went; `window` is back in its state after (made again when that cannot be). Also what
/// the project was before and became, to compare the mouse's with the keys'. (The menu is opened and closed once first, unless
/// `primed` says the last row was of the same case: what the right-click chooses is not the row's doing. `primed` is
/// left `None` when the window is made again.) And what changed ([`changed`]).
fn choose(
    dir: &Path,
    state: &State,
    (window, dialogs, primed): (&mut Window, &mut Rc<Cell<usize>>, &mut Option<usize>),
    (case, row): (&Case, &Row),
    keys: Option<bool>,
) -> (Went, (String, String), Vec<String>) {
    // (A row before may have left the window without what this one opens on, in a state the window's state compared
    // does not hold: the window is made again.)
    if find_opener(window, case).is_none() {
        (*window, *dialogs) = bar::window_in(dir, state);
        *primed = None;
        window.app.show_panel(case.panel);
        let _ = window.settle();
    }
    if *primed != Some(row.case) {
        // (The panels as they were after: a right-click on a row of the Project panel brings the item's viewer forward,
        // as a click does, which is Open's work too.)
        let (dock, workspace) = (window.app.dock.clone(), window.app.workspace.clone());
        let active = window.app.active_panel;
        let _ = open(window, case, keys);
        close_all(window);
        if window.app.dock != dock || window.app.workspace != workspace {
            window.app.dock = dock;
            window.app.workspace = workspace;
        }
        window.app.active_panel = active;
        let _ = window.pass(vec![egui::Event::PointerGone]);
        let _ = window.settle();
        *primed = Some(row.case);
    }
    let was = bar::chosen(window);
    window.app.status.clear();
    let before = bar::seen(window, dialogs);
    let opened = open(window, case, keys);
    let mut wrong = Vec::new();
    // The right-click chooses what it was on (a row of a list, a box of the flowchart, a clip; a thing of the Menu
    // Viewer's menu, which is not told).
    if opened.is_ok() && keys.is_none() && chose_in_menu_viewer(window, case) == Some(false) {
        wrong.push("the right-click did not choose it".to_owned());
    }
    if let Ok(Some(node)) = &opened {
        let chosen = window
            .told()
            .iter()
            .find(|(id, _)| id == node)
            .and_then(|(_, node)| node.is_selected());
        let allowed = NOT_CHOSEN.iter().any(|(name, _)| *name == case.name);
        if chosen == Some(false) && !allowed {
            wrong.push("the right-click did not choose it".to_owned());
        }
    }
    let picked = opened.and_then(|_| {
        if keys.is_some() {
            pick_by_keys(window, &row.path)
        } else {
            pick_by_mouse(window, &row.path)
        }
    });
    let _ = window.settle();
    // A submenu opened by its row: its rows, to choose each.
    let deeper = rows_at(window, row.path.len());
    // (The pointer off the window, as in `before`: what it lit where it let go of the row is not the row's.)
    if deeper.is_empty() {
        let _ = window.pass(vec![egui::Event::PointerGone]);
        let _ = window.settle();
    }
    let went = match picked {
        Err(why) => Went::NotPressed(why),
        Ok(()) if !deeper.is_empty() && keys.is_none() => Went::Submenu(
            deeper
                .into_iter()
                .map(|(label, enabled, _)| (label, enabled))
                .collect(),
        ),
        Ok(()) => {
            let after = bar::seen(window, dialogs);
            if after == before {
                Went::Nothing
            } else {
                let path = row.path.join(" ▸ ");
                let elsewhere = |active| {
                    ELSEWHERE
                        .iter()
                        .any(|(row, panel, _)| *row == path && *panel == active)
                };
                if let Some(active) = after.active
                    && active != case.panel
                    && after.active != before.active
                    && !elsewhere(active)
                {
                    wrong.push(format!("{active:?} became the panel in use"));
                }
                Went::Ran(wrong)
            }
        }
    };
    let after = bar::seen(window, dialogs);
    let what = changed(&before, &after);
    close_all(window);
    // (A text field keeps what its row chose of its text, which the state compared does not hold: Select All left
    // it all chosen, and greyed itself for the keys after.)
    let field = matches!(
        case.opener,
        Opener::Node(Role::TextInput, _) | Opener::Named(Role::TextInput, _)
    );
    if field || !bar::back(window, &before, &was) || !bar::seen(window, dialogs).same_state(&before)
    {
        (*window, *dialogs) = bar::window_in(dir, state);
        *primed = None;
    }
    (went, (before.project, after.project), what)
}

/// M6.1550: where the project the mouse left (`mouse`, as [`bar::seen`] holds it) and the one the keys left differ: the
/// path of each value that differs and the two values (cut short), at most [`DIFFERENCES`]. The table said only that they
/// differed.
fn project_difference(mouse: &str, keys: &str) -> String {
    let (Ok(mouse), Ok(keys)) = (
        serde_json::from_str::<serde_json::Value>(mouse),
        serde_json::from_str::<serde_json::Value>(keys),
    ) else {
        return "(not JSON)".to_owned();
    };
    let mut found = Vec::new();
    differences("", &mouse, &keys, &mut found);
    found.join("; ")
}

/// M6.1550: the note for a row whose keys left another project than its mouse did: where the two differ, and where the
/// projects they began from differ, when they did (`mouse` and `keys`: the project before and after).
fn otherwise(mouse: &(String, String), keys: &(String, String)) -> String {
    let began = match mouse.0 == keys.0 {
        true => String::new(),
        false => format!(
            " (they began from other projects: {})",
            project_difference(&mouse.0, &keys.0)
        ),
    };
    format!(
        "the keys changed the project otherwise: {}{began}",
        project_difference(&mouse.1, &keys.1)
    )
}

/// The most differences [`project_difference`] tells.
const DIFFERENCES: usize = 12;

/// [`project_difference`] under `path`.
fn differences(
    path: &str,
    one: &serde_json::Value,
    other: &serde_json::Value,
    found: &mut Vec<String>,
) {
    use serde_json::Value;
    if found.len() >= DIFFERENCES || one == other {
        return;
    }
    match (one, other) {
        (Value::Object(one), Value::Object(other)) => {
            let keys: BTreeSet<&String> = one.keys().chain(other.keys()).collect();
            for key in keys {
                let (one, other) = (one.get(key), other.get(key));
                differences(
                    &format!("{path}.{key}"),
                    one.unwrap_or(&Value::Null),
                    other.unwrap_or(&Value::Null),
                    found,
                );
            }
        }
        (Value::Array(one), Value::Array(other)) if one.len() == other.len() => {
            for (n, (one, other)) in one.iter().zip(other).enumerate() {
                differences(&format!("{path}[{n}]"), one, other, found);
            }
        }
        _ => {
            let cut = |value: &Value| {
                let text = value.to_string();
                match text.char_indices().nth(200) {
                    Some((at, _)) => format!("{}…", text.get(..at).unwrap_or_default()),
                    None => text,
                }
            };
            found.push(format!("{path}: mouse {} keys {}", cut(one), cut(other)));
        }
    }
}

/// What of the window changed from `before` to `after`, for the table.
fn changed(before: &bar::Seen, after: &bar::Seen) -> Vec<String> {
    let parts = [
        ("project", before.project != after.project),
        ("document", before.document != after.document),
        (
            "undo",
            before.undo != after.undo || before.redo != after.redo,
        ),
        ("selection", before.selection != after.selection),
        ("panel in use", before.active != after.active),
        ("status", before.status != after.status),
        ("texts", before.texts != after.texts),
        ("outlines", before.outlines != after.outlines),
        ("pictures", before.images != after.images),
        (
            "dialogs",
            before.dialogs != after.dialogs || before.modal != after.modal,
        ),
        ("programs", before.noted != after.noted),
        ("playing", before.playing != after.playing),
        (
            "keyboard",
            before.focus != after.focus || before.text_focus != after.text_focus,
        ),
        ("held", before.held != after.held),
    ];
    parts
        .into_iter()
        .filter(|(_, changed)| *changed)
        .map(|(name, _)| match name {
            "status" => format!("status {:?}", after.status),
            _ => name.to_owned(),
        })
        .collect()
}

/// The rows whose work is in another panel, which then is the one in use: the row's path, the panel, and why.
const ELSEWHERE: &[(&str, Panel, &str)] = &[
    (
        "Rename…",
        Panel::Properties,
        "the name is typed in the Properties panel's Name field, as after Edit ▸ Rename…",
    ),
    (
        "New ▸ Timeline",
        Panel::TimelineViewer,
        "the new timeline opens in the Timeline Viewer, as after File ▸ New ▸ Timeline",
    ),
    (
        "New ▸ Slideshow",
        Panel::SlideshowViewer,
        "M6.1562: the new slideshow opens in the Slideshow Viewer, as after File ▸ New ▸ Slideshow and as Encore's",
    ),
    (
        "Build…",
        Panel::Build,
        "M6.1516: the disc's Build… brings the Build panel forward, where the disc is built, as Window ▸ Build does",
    ),
];

/// The cases whose right-click does not choose what it is on, and why.
const NOT_CHOSEN: &[(&str, &str)] = &[(
    "a chapter marker in the Timeline Viewer",
    "the menu is the point's, and whether Encore's right-click chooses it is not known (docs/encore-behavior.md 9.130)",
)];

/// The cases whose menu the keys do not open, and why.
const NOT_BY_KEYS: &[(&str, &str)] = &[(
    "the Flowchart where nothing is",
    "a click on the Flowchart's background chooses nothing (nor does Encore's), and the keys open the menu of what \
     glows there; the background's rows are in the panel's menu (Show All Thumbnails, Auto Layout All, Preview) and \
     in File (New, Import)",
)];

/// The rows of the Timeline Viewer whose keys act at the playhead, where the mouse's act where it right-clicked (the
/// manual's 19.6): the project changes otherwise.
const AT_THE_PLAYHEAD: &[&str] = &["Add Chapter Point Here", "Set Poster Frame"];

/// The rows of the Timeline Viewer grey for the keys in the states, which the mouse chooses, and why.
const GREY_AT_THE_PLAYHEAD: &[(&str, &str)] = &[
    (
        "Add Chapter Point Here",
        "from the keys it is at the playhead, at the start in the states, on the first chapter point, where it is grey \
         as in Encore (docs/encore-behavior.md 6.3); the mouse's is where the clip was right-clicked",
    ),
    (
        "Clear Video Clip",
        "M6.1520: from the keys with a sound clip chosen alone it is grey, as the video clip at the playhead is not the \
         one chosen; the mouse's takes the video clip where the sound clip was right-clicked",
    ),
    (
        "Ripple Delete",
        "M6.1520: as Clear Video Clip, from the keys with a sound clip chosen alone",
    ),
];

/// The rows of each case's menu in `window`'s state but those of `done`, whether each can be chosen (a submenu's rows
/// come later).
fn rows_in(window: &mut Window, cases: &[Case], done: &BTreeSet<usize>) -> Vec<(Row, bool)> {
    let mut found = Vec::new();
    // (The cases whose opener the state shows, before any menu: a right-click can show what another case opens on,
    // such as a menu's buttons in the Menus panel.)
    let mut shown = Vec::new();
    for (n, case) in cases.iter().enumerate() {
        if done.contains(&n) {
            continue;
        }
        window.app.show_panel(case.panel);
        let _ = window.settle();
        if find_opener(window, case).is_some() {
            shown.push(n);
        }
    }
    for n in shown {
        let case = &cases[n];
        window.app.show_panel(case.panel);
        let _ = window.settle();
        // (What the right-click chooses is chosen again after: the next case's rows are those of the state.)
        let app = &window.app;
        let (selection, buttons) = (app.selection, app.selected_buttons.clone());
        let (texts, graphics) = (app.selected_texts.clone(), app.selected_graphics.clone());
        if open_by_mouse(window, case).is_ok() {
            for (label, enabled, _) in rows_at(window, 0) {
                found.push((
                    Row {
                        case: n,
                        path: vec![label],
                    },
                    enabled,
                ));
            }
        }
        close_all(window);
        window.app.select(selection);
        window.app.selected_buttons = buttons;
        window.app.selected_texts = texts;
        window.app.selected_graphics = graphics;
        let _ = window.settle();
    }
    found
}

/// M6.1487: every row of `cases`' menus, chosen with the mouse and with the keys (the context-menu key and Shift+F10 in
/// turn) in the first state where it can be chosen: it does something, the keys do what the mouse does, the
/// right-click chooses what it was on, and no other panel becomes the one in use; and every menu opens. `allowed`:
/// rows (a case's name and the row's path) that may do nothing, each with its reason. (The rows grey in every state
/// are told, not wrong: Encore greys the rows that are not for what was right-clicked.)
fn every_row_is_chosen(cases: &[Case], allowed: &[(&str, &str, &str)]) {
    let dir = disccraft_test_support::TempDir::new("context-menus").unwrap();
    let dir = dir.path();
    let mut placed: BTreeSet<Row> = BTreeSet::new();
    let mut grey: BTreeSet<Row> = BTreeSet::new();
    let mut opened: BTreeSet<usize> = BTreeSet::new();
    let mut table = String::new();
    let mut wrong = Vec::new();
    // (Why a row may do nothing in the first state it can be chosen in, or be grey in every state.)
    let why = |case: &Case, row: &Row| {
        allowed
            .iter()
            .find(|(name, path, _)| *name == case.name && row.path.join(" ▸ ") == *path)
            .map(|(_, _, why)| *why)
    };
    for state in STATES.iter() {
        // (The rows are read in the window they are chosen in, as the menu bar's: M6.1491.)
        let (mut window, mut dialogs) = bar::window_in(dir, state);
        // (A case's menu is read again in the next states while a row of it has been grey in all so far.)
        let done: BTreeSet<usize> = (opened.iter().copied())
            .filter(|n| {
                grey.iter()
                    .all(|row| row.case != *n || placed.contains(row))
            })
            .collect();
        let mut todo: Vec<Row> = Vec::new();
        for (row, enabled) in rows_in(&mut window, cases, &done) {
            let _ = opened.insert(row.case);
            if !enabled {
                let _ = grey.insert(row);
            } else if placed.insert(row.clone()) {
                todo.push(row);
            }
        }
        let mut menu_key = false;
        let mut primed = None;
        while !todo.is_empty() {
            let row = todo.remove(0);
            let case = &cases[row.case];
            window.app.show_panel(case.panel);
            let _ = window.settle();
            let how = (&mut window, &mut dialogs, &mut primed);
            let (mouse, by_mouse, mouse_did) = choose(dir, state, how, (case, &row), None);
            if let Went::Submenu(rows) = &mouse {
                for (label, enabled) in rows.iter().rev() {
                    let mut path = row.path.clone();
                    path.push(label.clone());
                    let deeper = Row {
                        case: row.case,
                        path,
                    };
                    if !enabled {
                        let _ = grey.insert(deeper);
                    } else if placed.insert(deeper.clone()) {
                        todo.insert(0, deeper);
                    }
                }
                continue;
            }
            let name = format!("{} ▸ {}", case.name, row.path.join(" ▸ "));
            let why = why(case, &row);
            let said = why.map(|why| format!(" ({why})")).unwrap_or_default();
            let fine = |went: &Went| {
                matches!(went, Went::Ran(wrong) if wrong.is_empty())
                    || why.is_some() && *went == Went::Nothing
            };
            if let Some((_, no_keys)) = NOT_BY_KEYS.iter().find(|(name, _)| *name == case.name) {
                table.push_str(&format!(
                    "{name} [{}]: mouse {mouse:?} {mouse_did:?}, not by the keys ({no_keys}){said}\n",
                    state.name
                ));
                if !fine(&mouse) {
                    wrong.push(name);
                }
                continue;
            }
            menu_key = !menu_key;
            window.app.show_panel(case.panel);
            let _ = window.settle();
            let how = (&mut window, &mut dialogs, &mut primed);
            let (keys, by_keys, keys_did) = choose(dir, state, how, (case, &row), Some(menu_key));
            let mut notes = Vec::new();
            let at_the_playhead = case.panel == Panel::TimelineViewer
                && AT_THE_PLAYHEAD.contains(&row.path.join(" ▸ ").as_str());
            if matches!((&mouse, &keys), (Went::Ran(_), Went::Ran(_)))
                && by_mouse.1 != by_keys.1
                && !at_the_playhead
            {
                notes.push(otherwise(&by_mouse, &by_keys));
            }
            let grey_for_keys = (GREY_AT_THE_PLAYHEAD.iter())
                .find(|(grey, _)| case.panel == Panel::TimelineViewer && row.path == [*grey])
                .map(|(_, why)| *why)
                // (↓ goes over a grey row.)
                .filter(|_| matches!(&keys, Went::NotPressed(why) if why.contains("the keyboard went over")));
            let said = match grey_for_keys {
                Some(why) => format!("{said} (the keys: {why})"),
                None => said,
            };
            table.push_str(&format!(
                "{name} [{}]: mouse {mouse:?} {mouse_did:?}, keys {keys:?} {keys_did:?} {notes:?}{said}\n",
                state.name
            ));
            if !fine(&mouse) || !(fine(&keys) || grey_for_keys.is_some()) || !notes.is_empty() {
                wrong.push(name);
            }
        }
    }
    for row in grey.difference(&placed) {
        let case = &cases[row.case];
        let name = format!("{} ▸ {}", case.name, row.path.join(" ▸ "));
        let why = why(case, row);
        let said = why.map(|why| format!(" ({why})")).unwrap_or_default();
        table.push_str(&format!("{name}: grey in every state{said}\n"));
    }
    for (n, case) in cases.iter().enumerate() {
        if !opened.contains(&n) {
            table.push_str(&format!("{}: no menu opened in any state\n", case.name));
            wrong.push(case.name.to_owned());
        }
    }
    eprintln!("{table}");
    assert!(wrong.is_empty(), "{wrong:#?}\n{table}");
}

const PROJECT_CASES: &[Case] = &[
    Case {
        name: "a timeline's row",
        panel: Panel::Project,
        opener: Opener::Text("Main"),
    },
    Case {
        name: "a menu's row",
        panel: Panel::Project,
        opener: Opener::Text("Main Menu"),
    },
    Case {
        name: "a video file's row",
        panel: Panel::Project,
        opener: Opener::Text("video.mp4"),
    },
    Case {
        name: "a sound file's row",
        panel: Panel::Project,
        opener: Opener::Text("sound.wav"),
    },
    Case {
        name: "a picture's row",
        panel: Panel::Project,
        opener: Opener::Text("picture.png"),
    },
    Case {
        name: "a subtitle file's row",
        panel: Panel::Project,
        opener: Opener::Text("subtitles.srt"),
    },
    Case {
        name: "a slideshow's row",
        panel: Panel::Project,
        opener: Opener::Text("Photos"),
    },
    Case {
        name: "a playlist's row",
        panel: Panel::Project,
        opener: Opener::Text("All"),
    },
    Case {
        name: "a chapter playlist's row",
        panel: Panel::Project,
        opener: Opener::Text("Highlights"),
    },
    Case {
        name: "the Project panel under its rows",
        panel: Panel::Project,
        opener: Opener::At(280.0, -70.0),
    },
    Case {
        name: "the Project panel's Name column",
        panel: Panel::Project,
        opener: Opener::Node(Role::ColumnHeader, "Name"),
    },
    Case {
        name: "the Project panel's Type column",
        panel: Panel::Project,
        opener: Opener::Node(Role::ColumnHeader, "Type"),
    },
    Case {
        name: "a menu in the Menus panel",
        panel: Panel::Menus,
        opener: Opener::Node(Role::ListItem, "Main Menu, Menu"),
    },
    Case {
        name: "a button in the Menus panel",
        panel: Panel::Menus,
        opener: Opener::Node(Role::ListItem, "Chapters, Normal"),
    },
    Case {
        name: "a timeline in the Timelines panel",
        panel: Panel::Timelines,
        opener: Opener::Node(Role::ListItem, "Main, Timeline"),
    },
    Case {
        name: "a chapter in the Timelines panel",
        panel: Panel::Timelines,
        opener: Opener::Node(Role::ListItem, "Chapter 1"),
    },
    Case {
        name: "a field of the Build panel",
        panel: Panel::Build,
        opener: Opener::Named(Role::TextInput, |_| true),
    },
];

// (M6.1487: the cases in groups, each its own test, that the tests run at once: a group takes a minute or two.)

#[test]
fn the_project_panels_context_menus_of_timelines_menus_and_videos() {
    every_row_is_chosen(&PROJECT_CASES[..3], &[]);
}

#[test]
fn the_project_panels_context_menus_of_sounds_pictures_and_subtitles() {
    every_row_is_chosen(&PROJECT_CASES[3..6], &[]);
}

#[test]
fn the_project_panels_context_menus_of_slideshows_and_playlists() {
    every_row_is_chosen(&PROJECT_CASES[6..9], &[]);
}

#[test]
fn the_context_menus_of_the_project_panels_ground_and_the_menus_timelines_and_build_panels() {
    every_row_is_chosen(
        &PROJECT_CASES[9..],
        &field_rows("a field of the Build panel"),
    );
}

/// The menu in the Menu Viewer.
fn viewer_menu(window: &Window) -> Option<&disccraft_project::Menu> {
    let Some(crate::app::Selection::Menu(id)) = window.app.viewer_selection(Panel::MenuViewer)
    else {
        return None;
    };
    window.app.session.project.menu(id)
}

/// The middle of `rect` of the menu in the Menu Viewer, on the screen.
fn on_menu(window: &Window, rect: disccraft_project::Rect) -> Option<Pos2> {
    let cached = window.app.menu_texture.as_ref()?;
    let canvas = window
        .images
        .iter()
        .filter(|(texture, _)| *texture == cached.handle.id())
        .map(|(_, rect)| *rect)
        .max_by(|one, other| one.area().total_cmp(&other.area()))?;
    let frame = (cached.width, cached.height);
    Some(crate::menu_editor::to_canvas(rect, frame, canvas).center())
}

/// M6.1487 (docs/encore-behavior.md 9.130): whether the mouse's right-click on a place of the Menu Viewer's menu (no
/// thing is told there to see chosen) chose what it was on, as Encore's: the button, the text or the picture (with what
/// was chosen with it: a mixed selection stays), or nothing on an empty place; `None` for another case. Before, a
/// right-click on a text or a picture chose the menu, and its rows were grey.
fn chose_in_menu_viewer(window: &Window, case: &Case) -> Option<bool> {
    let app = &window.app;
    let (buttons, texts, graphics) = (
        &app.selected_buttons,
        &app.selected_texts,
        &app.selected_graphics,
    );
    match case.name {
        "a button in the Menu Viewer" => Some(buttons.contains(&0)),
        "a text in the Menu Viewer" => Some(texts.contains(&0)),
        "a picture in the Menu Viewer" => Some(graphics.contains(&0)),
        "things chosen together in the Menu Viewer" => {
            Some(!buttons.is_empty() && !texts.is_empty() && !graphics.is_empty())
        }
        "the Menu Viewer's menu where nothing is" => {
            Some(buttons.is_empty() && texts.is_empty() && graphics.is_empty())
        }
        _ => None,
    }
}

/// The point on the first text of the menu in the Menu Viewer (its first line, past its first letter's left).
fn on_menu_text(window: &Window) -> Option<Pos2> {
    let text = viewer_menu(window)?.texts.first()?;
    let at = disccraft_project::Rect {
        x: text.x.saturating_add(3),
        y: text.y.saturating_add(text.size / 2),
        w: 1,
        h: 1,
    };
    on_menu(window, at)
}

const VIEWER_CASES: &[Case] = &[
    Case {
        name: "a button in the Menu Viewer",
        panel: Panel::MenuViewer,
        opener: Opener::Find(|window| on_menu(window, viewer_menu(window)?.buttons.first()?.rect)),
    },
    Case {
        name: "a text in the Menu Viewer",
        panel: Panel::MenuViewer,
        opener: Opener::Find(on_menu_text),
    },
    Case {
        name: "a picture in the Menu Viewer",
        panel: Panel::MenuViewer,
        opener: Opener::Find(|window| on_menu(window, viewer_menu(window)?.graphics.first()?.rect)),
    },
    // M6.1487: the text of a button, a text and a picture chosen together with the direct selection tool (M6.1496 to
    // 1498): its menu is of all three.
    Case {
        name: "things chosen together in the Menu Viewer",
        panel: Panel::MenuViewer,
        opener: Opener::Find(|window| {
            let app = &window.app;
            let together = !app.selected_buttons.is_empty()
                && !app.selected_texts.is_empty()
                && !app.selected_graphics.is_empty();
            together.then(|| on_menu_text(window)).flatten()
        }),
    },
    Case {
        name: "the Menu Viewer's menu where nothing is",
        panel: Panel::MenuViewer,
        opener: Opener::Find(|window| {
            viewer_menu(window)?;
            on_menu(
                window,
                disccraft_project::Rect {
                    x: 6,
                    y: 6,
                    w: 1,
                    h: 1,
                },
            )
        }),
    },
    Case {
        name: "a menu's box in the Flowchart",
        panel: Panel::Flowchart,
        opener: Opener::Node(Role::ListItem, "Main Menu, Menu"),
    },
    Case {
        name: "a button's row in the Flowchart",
        panel: Panel::Flowchart,
        opener: Opener::Node(Role::ListItem, "Play, Button"),
    },
    Case {
        name: "a timeline's box in the Flowchart",
        panel: Panel::Flowchart,
        opener: Opener::Node(Role::ListItem, "Main, Timeline"),
    },
    Case {
        // M6.1516: the playlist and the chapter playlist are in the tray (the disc does not reach them).
        name: "a playlist in the Flowchart's tray",
        panel: Panel::Flowchart,
        opener: Opener::Node(Role::ListItem, "All, Playlist"),
    },
    Case {
        name: "a chapter playlist in the Flowchart's tray",
        panel: Panel::Flowchart,
        opener: Opener::Node(Role::ListItem, "Highlights, Chapter Playlist"),
    },
    Case {
        name: "the disc's box in the Flowchart",
        panel: Panel::Flowchart,
        opener: Opener::Node(Role::ListItem, "sweep, Disc"),
    },
    Case {
        name: "the Flowchart where nothing is",
        panel: Panel::Flowchart,
        opener: Opener::At(-40.0, 24.0),
    },
    Case {
        name: "a video clip in the Timeline Viewer",
        panel: Panel::TimelineViewer,
        opener: Opener::Named(Role::ListItem, |label| label.contains(", Video")),
    },
    Case {
        name: "a sound clip in the Timeline Viewer",
        panel: Panel::TimelineViewer,
        opener: Opener::Named(Role::ListItem, |label| label.contains(", Audio")),
    },
    Case {
        name: "a subtitle clip in the Timeline Viewer",
        panel: Panel::TimelineViewer,
        opener: Opener::Named(Role::ListItem, |label| label.contains(", Subtitle")),
    },
    Case {
        name: "a chapter marker in the Timeline Viewer",
        panel: Panel::TimelineViewer,
        opener: Opener::Named(Role::ListItem, |label| label.starts_with("Chapter ")),
    },
    Case {
        name: "a sound track's head in the Timeline Viewer",
        panel: Panel::TimelineViewer,
        opener: Opener::Named(Role::Button, |label| label.starts_with("Audio ")),
    },
    Case {
        name: "a subtitle track's head in the Timeline Viewer",
        panel: Panel::TimelineViewer,
        opener: Opener::Named(Role::Button, |label| label.starts_with("Subtitle ")),
    },
    Case {
        name: "a slide in the Slideshow Viewer",
        panel: Panel::SlideshowViewer,
        opener: Opener::Named(Role::ListItem, |label| label.contains("picture")),
    },
];

const SIDE_CASES: &[Case] = &[
    Case {
        name: "a menu of the Library",
        panel: Panel::Library,
        opener: Opener::Node(Role::ListItem, "Marquee, Menu"),
    },
    Case {
        name: "a button of the Library",
        panel: Panel::Library,
        opener: Opener::Named(Role::ListItem, |label| label.starts_with("Wide Button, ")),
    },
    Case {
        name: "a field of the Properties panel",
        panel: Panel::Properties,
        opener: Opener::Node(Role::TextInput, "Name:"),
    },
];

#[test]
fn the_menu_viewers_context_menu_of_a_button() {
    every_row_is_chosen(
        &VIEWER_CASES[..1],
        &[
            (
                "a button in the Menu Viewer",
                "Arrange ▸ Send Backward",
                "the button chosen is the menu's first, at the back already (as in the menu bar's test)",
            ),
            (
                "a button in the Menu Viewer",
                "Arrange ▸ Send to Back",
                "the same",
            ),
        ],
    );
}

#[test]
fn the_menu_viewers_context_menus_of_texts_pictures_and_its_ground() {
    every_row_is_chosen(
        &VIEWER_CASES[1..5],
        &[
            (
                "things chosen together in the Menu Viewer",
                "Arrange ▸ Send Backward",
                "the button chosen is the menu's first, at the back already (as a button's)",
            ),
            (
                "things chosen together in the Menu Viewer",
                "Arrange ▸ Send to Back",
                "the same",
            ),
        ],
    );
}

#[test]
fn the_flowcharts_context_menus() {
    every_row_is_chosen(&VIEWER_CASES[5..12], &[]);
}

#[test]
fn the_timeline_viewers_context_menus_of_clips() {
    every_row_is_chosen(&VIEWER_CASES[12..15], &[]);
}

#[test]
fn the_context_menus_of_the_timeline_viewers_marks_and_tracks_and_of_slides() {
    every_row_is_chosen(&VIEWER_CASES[15..], &[]);
}

#[test]
fn the_side_panels_context_menus_are_chosen_with_the_mouse_and_the_keys() {
    every_row_is_chosen(SIDE_CASES, &field_rows("a field of the Properties panel"));
}

/// The rows of the menu of a text field (craft-ui's) that may do nothing in the states, and why. (They do their work
/// on what is typed: the test of M6.1511 types first.)
fn field_rows(field: &'static str) -> [(&'static str, &'static str, &'static str); 4] {
    [
        (
            field,
            "Undo",
            "nothing has been typed in the field (craft-ui's menu of a field does not grey Undo and Redo then)",
        ),
        (field, "Redo", "the same"),
        (
            field,
            "Paste",
            "the test's window has no clipboard: craft-ui asks the window for its text, which comes as a paste event",
        ),
        (
            field,
            "Select All",
            "it chooses the field's text, which the window's state compared does not hold",
        ),
    ]
}

/// The panels with a tab and a frame (the Tools panel has neither).
const PANELS: [Panel; 18] = [
    Panel::Project,
    Panel::Menus,
    Panel::Timelines,
    Panel::Build,
    Panel::Monitor,
    Panel::MenuViewer,
    Panel::Flowchart,
    Panel::ChapterPlaylist,
    Panel::Properties,
    Panel::Disc,
    Panel::Library,
    Panel::Layers,
    Panel::TimelineViewer,
    Panel::SlideshowViewer,
    Panel::Progress,
    Panel::Character,
    Panel::Metadata,
    Panel::Styles,
];

/// The panels' menus: each tab's right-click (`tab`) or each frame's ≡ with the panel in front.
fn panel_cases(tab: bool) -> Vec<Case> {
    PANELS
        .iter()
        .map(|panel| Case {
            name: Box::leak(format!("{panel:?}").into_boxed_str()),
            panel: *panel,
            opener: if tab { Opener::Tab } else { Opener::PanelMenu },
        })
        .collect()
}

#[test]
fn the_tabs_menus_of_the_project_and_editing_panels() {
    every_row_is_chosen(&panel_cases(true)[..6], &[]);
}

#[test]
fn the_tabs_menus_of_the_flowchart_and_side_panels() {
    every_row_is_chosen(&panel_cases(true)[6..12], &[]);
}

#[test]
fn the_tabs_menus_of_the_viewers_and_the_other_panels() {
    every_row_is_chosen(&panel_cases(true)[12..], &[]);
}

#[test]
fn the_panel_menus_of_the_project_and_editing_panels() {
    every_row_is_chosen(&panel_cases(false)[..6], &[]);
}

#[test]
fn the_panel_menus_of_the_flowchart_and_side_panels() {
    every_row_is_chosen(&panel_cases(false)[6..12], &[]);
}

#[test]
fn the_panel_menus_of_the_viewers_and_the_other_panels() {
    every_row_is_chosen(&panel_cases(false)[12..], &[]);
}

/// A drop-down list (craft-ui's `Select`) told in `panel`'s inside now and not grey: its name, node and place.
fn lists_in(window: &Window, panel: Panel) -> Vec<(String, egui::accesskit::NodeId, Rect)> {
    let Some(body) = body(window, panel) else {
        return Vec::new();
    };
    let told = window.told();
    let lists = told.iter().filter_map(|(id, node)| {
        let rect = rect_of(node.bounds()?);
        (node.role() == Role::ComboBox && !node.is_disabled() && body.contains(rect.center()))
            .then(|| (node.label().unwrap_or("").to_owned(), *id, rect))
    });
    lists.collect()
}

/// The options of the open list in its window, top down: name, whether it is the one chosen, whether it can be
/// chosen, where.
fn options(window: &Window) -> Vec<(String, bool, bool, Rect)> {
    let told = window.told();
    let shown = told.iter().find_map(|(_, node)| {
        (node.role() == Role::ListBox).then(|| node.bounds().map(rect_of))?
    });
    let mut found: Vec<_> = told
        .iter()
        .filter_map(|(_, node)| {
            let rect = rect_of(node.bounds()?);
            (node.role() == Role::ListBoxOption
                && shown.is_none_or(|shown| shown.contains(rect.center())))
            .then(|| {
                let name = node.label().unwrap_or("").to_owned();
                (
                    name,
                    node.is_selected() == Some(true),
                    !node.is_disabled(),
                    rect,
                )
            })
        })
        .collect();
    found.sort_by(|a, b| a.3.top().total_cmp(&b.3.top()));
    found
}

/// Brings the list `name` of `panel` into its panel's view when it is scrolled out of it (told with no height at the
/// edge): the wheel turned over the panel toward it, a few lines at a time, as a person does.
fn list_in_sight(window: &mut Window, panel: Panel, name: &str) {
    for _ in 0..40 {
        let found = lists_in(window, panel)
            .into_iter()
            .find(|(list, ..)| list == name);
        let (Some((_, _, rect)), Some(body)) = (found, body(window, panel)) else {
            return;
        };
        if rect.height() >= 1.0 {
            break;
        }
        let lines = if rect.center().y >= body.center().y {
            -2.0
        } else {
            2.0
        };
        wheel(window, body.center(), lines);
    }
    let _ = window.pass(vec![egui::Event::PointerGone]);
    let _ = window.settle();
}

/// Opens the list `name` of `panel`: with the mouse a click on it; with the keys the keyboard on it and Space.
fn open_list(window: &mut Window, panel: Panel, name: &str, keys: bool) -> Result<(), String> {
    list_in_sight(window, panel, name);
    let lists = lists_in(window, panel);
    let (_, id, rect) = lists
        .into_iter()
        .find(|(list, ..)| list == name)
        .ok_or("no list")?;
    if keys {
        window.ask_of(id, egui::accesskit::Action::Focus);
        let _ = window.settle();
        let _ = window.press(Key::Space, Modifiers::NONE);
    } else {
        let _ = window.click_at(rect.center(), PointerButton::Primary);
    }
    let _ = window.settle();
    if options(window).is_empty() {
        let told = window.told();
        let boxes = told
            .iter()
            .filter(|(_, node)| node.role() == Role::ListBox)
            .count();
        let all = told
            .iter()
            .filter(|(_, node)| node.role() == Role::ListBoxOption)
            .count();
        let top = window.ctx.layer_id_at(rect.center());
        return Err(format!(
            "no list opened ({boxes} lists, {all} options told; at the field {top:?}, the field {rect:?})"
        ));
    }
    Ok(())
}

/// Chooses `option` in the open list: with the mouse a click on it; with the keys ↓ or ↑ from the one chosen to it,
/// and Enter.
fn pick_option(window: &mut Window, option: &str, keys: bool) -> Result<(), String> {
    let shown = options(window);
    let at = shown.iter().position(|(name, ..)| name == option);
    let at = at.ok_or_else(|| format!("no option {option:?}"))?;
    if !keys {
        let _ = window.click_at(shown[at].3.center(), PointerButton::Primary);
        return Ok(());
    }
    let from = shown
        .iter()
        .position(|(_, chosen, ..)| *chosen)
        .ok_or("none chosen")?;
    let way = if at > from {
        Key::ArrowDown
    } else {
        Key::ArrowUp
    };
    for _ in 0..at.abs_diff(from) {
        bar::key(window, way);
    }
    bar::key(window, Key::Enter);
    Ok(())
}

/// Chooses `option` of the list `name` in `panel` with the mouse or the keys, as [`choose`] a row: how it went, and
/// what the project became.
fn choose_option(
    dir: &Path,
    state: &State,
    (window, dialogs): (&mut Window, &mut Rc<Cell<usize>>),
    (panel, name, option): (Panel, &str, &str),
    keys: bool,
) -> (Went, String) {
    window.app.show_panel(panel);
    let _ = window.settle();
    list_in_sight(window, panel, name);
    let was = bar::chosen(window);
    window.app.status.clear();
    let before = bar::seen(window, dialogs);
    let picked =
        open_list(window, panel, name, keys).and_then(|()| pick_option(window, option, keys));
    let _ = window.pass(vec![egui::Event::PointerGone]);
    let _ = window.settle();
    let after = bar::seen(window, dialogs);
    let went = match picked {
        Err(why) => Went::NotPressed(why),
        Ok(()) if after == before => Went::Nothing,
        Ok(()) => {
            let mut wrong = Vec::new();
            if let Some(active) = after.active
                && active != panel
                && after.active != before.active
            {
                wrong.push(format!("{active:?} became the panel in use"));
            }
            if !options(window).is_empty() {
                wrong.push("the list stayed open".to_owned());
            }
            Went::Ran(wrong)
        }
    };
    let project = after.project.clone();
    close_all(window);
    if !bar::back(window, &before, &was) || !bar::seen(window, dialogs).same_state(&before) {
        (*window, *dialogs) = bar::window_in(dir, state);
    }
    (went, project)
}

/// M6.1487: the Properties panel's lists with the most options, in two groups (each its own test); its other lists go
/// with those of the side panels (the panels with drop-down lists in the states: Properties, Character, Build, Disc,
/// Library, Styles, Metadata, Monitor, Layers).
const PROPERTIES_LISTS: [&[&str]; 2] = [
    &[
        "Subtitle",
        "Set Subtitle",
        "Font",
        "Transition",
        "Audio language",
    ],
    &[
        "Kerning",
        "Title Button",
        "Remote Menu",
        "Override",
        "Link",
        "First Play",
        "End Action",
    ],
];

/// M6.1487: every option of the drop-down lists of `panels`, in the first state where its list can be chosen: chosen
/// with the mouse, it does something, the list closes, and no other panel becomes the one in use; and in each list the
/// option after the one chosen (before it, for the last) is chosen with the keys too (Space, ↓ or ↑, Enter: the keys
/// go the same way for every option), and it does what the mouse does. The one chosen already is not chosen again
/// (it does nothing), nor are the options of a list that scroll out of its view. `allowed`: options (a list's name and
/// the option) that may do nothing, each with why.
fn every_option_is_chosen(
    panels: &[Panel],
    lists: fn(Panel, &str) -> bool,
    allowed: &[(&str, &str, &str)],
) {
    let dir = disccraft_test_support::TempDir::new("drop-downs").unwrap();
    let dir = dir.path();
    let mut placed: BTreeSet<(usize, String)> = BTreeSet::new();
    let mut table = String::new();
    let mut wrong = Vec::new();
    for state in STATES.iter() {
        let (mut window, mut dialogs) = bar::window_in(dir, state);
        for panel in panels {
            window.app.show_panel(*panel);
            let _ = window.settle();
            for (name, ..) in lists_in(&window, *panel) {
                if !lists(*panel, &name) || !placed.insert((*panel as usize, name.clone())) {
                    continue;
                }
                // (A row before may have made the window again, with another panel in front.)
                window.app.show_panel(*panel);
                let _ = window.settle();
                let read = open_list(&mut window, *panel, &name, false).map(|()| options(&window));
                close_all(&mut window);
                let shown = match read {
                    Ok(shown) => shown,
                    Err(why) => {
                        table.push_str(&format!("{panel:?} ▸ {name} [{}]: {why}\n", state.name));
                        wrong.push(format!("{panel:?} ▸ {name}"));
                        continue;
                    }
                };
                let from = shown.iter().position(|(_, chosen, ..)| *chosen);
                let by_keys = from.and_then(|from| {
                    let next = if from + 1 < shown.len() {
                        from + 1
                    } else {
                        from.checked_sub(1)?
                    };
                    shown
                        .get(next)
                        .filter(|option| option.2)
                        .map(|option| option.0.clone())
                });
                for (option, chosen, enabled, _) in &shown {
                    if *chosen || !enabled {
                        continue;
                    }
                    let how = (&mut window, &mut dialogs);
                    let (mouse, by_mouse) =
                        choose_option(dir, state, how, (*panel, &name, option), false);
                    let keys = (by_keys.as_ref() == Some(option)).then(|| {
                        let how = (&mut window, &mut dialogs);
                        choose_option(dir, state, how, (*panel, &name, option), true)
                    });
                    let mut notes = Vec::new();
                    if let Some((Went::Ran(_), by_keys)) = &keys
                        && matches!(mouse, Went::Ran(_))
                        && *by_keys != by_mouse
                    {
                        notes.push(format!(
                            "the keys changed the project otherwise: {}",
                            project_difference(&by_mouse, by_keys)
                        ));
                    }
                    let why = allowed
                        .iter()
                        .find(|(list, one, _)| *list == name && one == option);
                    let why = why.map(|(_, _, why)| *why);
                    let said = why.map(|why| format!(" ({why})")).unwrap_or_default();
                    let keys = keys.map(|(went, _)| went);
                    table.push_str(&format!(
                        "{panel:?} ▸ {name} ▸ {option} [{}]: mouse {mouse:?}, keys {keys:?} {notes:?}{said}\n",
                        state.name
                    ));
                    let fine = |went: &Went| {
                        matches!(went, Went::Ran(wrong) if wrong.is_empty())
                            || why.is_some() && *went == Went::Nothing
                    };
                    if !fine(&mouse)
                        || keys.as_ref().is_some_and(|keys| !fine(keys))
                        || !notes.is_empty()
                    {
                        wrong.push(format!("{panel:?} ▸ {name} ▸ {option}"));
                    }
                }
            }
        }
    }
    eprintln!("{table}");
    assert!(wrong.is_empty(), "{wrong:#?}\n{table}");
}

// (M6.1487: the lists in groups, each its own test, that the tests run at once.)

#[test]
fn the_options_of_the_properties_panels_lists_of_subtitles_fonts_and_sounds() {
    every_option_is_chosen(
        &[Panel::Properties],
        |_, name| PROPERTIES_LISTS[0].contains(&name),
        &[],
    );
}

#[test]
fn the_options_of_the_properties_panels_lists_of_links() {
    every_option_is_chosen(
        &[Panel::Properties],
        |_, name| PROPERTIES_LISTS[1].contains(&name),
        &[],
    );
}

#[test]
fn the_options_of_the_other_lists_of_the_properties_and_side_panels() {
    let side = [
        Panel::Properties,
        Panel::Library,
        Panel::Styles,
        Panel::Metadata,
        Panel::Monitor,
        Panel::Layers,
    ];
    every_option_is_chosen(
        &side,
        |panel, name| {
            panel != Panel::Properties
                || !PROPERTIES_LISTS.iter().any(|lists| lists.contains(&name))
        },
        &[],
    );
}

#[test]
fn the_options_of_the_character_build_and_disc_panels_lists() {
    every_option_is_chosen(
        &[Panel::Character, Panel::Build, Panel::Disc],
        |_, _| true,
        &[],
    );
}

/// M6.1487: a right-click chooses what it is on, as in Encore CS6 (docs/encore-behavior.md 9.130): an item of the
/// Library, a box of the flowchart's tray, the disc's box, and a button's row (the button: its menu has no Show Buttons,
/// and its Specify Link… is the button's link). Before, the Library and the tray kept what was chosen before, the disc's
/// box left the item chosen before in the Properties panel, and a button's row opened the menu's menu, whose Specify
/// Link… set the menu's end action. (The Library's button is of another kind than the menu chosen at the start.)
#[test]
fn a_right_click_chooses_what_it_is_on() {
    let dir = disccraft_test_support::TempDir::new("right-click").unwrap();
    let (mut window, _) = bar::window_in(dir.path(), &STATES[0]);
    let chosen = |window: &Window, node| {
        let told = window.told().iter().find(|(id, _)| *id == node);
        told.and_then(|(_, node)| node.is_selected())
    };
    let case = |panel, name| Case {
        name,
        panel,
        opener: Opener::Node(Role::ListItem, name),
    };
    let mut wrong = Vec::new();
    for case in [
        case(Panel::Library, "Marquee, Menu"),
        case(Panel::Library, "Wide Button, Button (default)"),
        case(Panel::Flowchart, "All, Playlist"),
        case(Panel::Flowchart, "sweep, Disc"),
        case(Panel::Flowchart, "Play, Button"),
    ] {
        window.app.show_panel(case.panel);
        let _ = window.settle();
        let node = open_by_mouse(&mut window, &case).unwrap().unwrap();
        if chosen(&window, node) != Some(true) {
            wrong.push(format!("{}: not chosen", case.name));
        }
        if case.name == "Play, Button" {
            let rows: Vec<String> = rows_at(&window, 0).into_iter().map(|row| row.0).collect();
            if rows.iter().any(|row| row == "Show Buttons") {
                wrong.push(format!("{}: {rows:?}", case.name));
            }
            if let crate::app::Selection::Menu(menu) = window.app.selection
                && let Some(index) = window.app.selected_buttons.first().copied()
            {
                pick_by_mouse(&mut window, &["Specify Link…".to_owned()]).unwrap();
                let _ = window.settle();
                let target = (window.app.link_dialog.as_ref()).map(|dialog| dialog.target.clone());
                let button = crate::flowchart::Port::Button { menu, index };
                if target != Some(crate::link_dialog::LinkTarget::Port(button)) {
                    wrong.push(format!("{}: Specify Link… for {target:?}", case.name));
                }
            } else {
                wrong.push(format!("{}: no button chosen", case.name));
            }
        }
        close_all(&mut window);
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// M6.1487: the context-menu key and Shift+F10 with the keyboard on a panel's tab, or on its group's strip of tabs with
/// the panel in front, open the menu its right-click opens, Encore's rows, of that panel (before, craft-ui's group
/// menu opened: Float, Move Panel To, Close Tab Group, …; and on a strip, the menu of the tab under the strip's middle).
#[test]
fn a_tabs_menu_by_the_keys_is_its_right_clicks() {
    let dir = disccraft_test_support::TempDir::new("tab-keys").unwrap();
    let (mut window, _) = bar::window_in(dir.path(), &STATES[0]);
    let rows = |window: &Window| -> Vec<String> {
        rows_at(window, 0)
            .into_iter()
            .map(|(label, ..)| label)
            .collect()
    };
    let mut wrong = Vec::new();
    for panel in [
        Panel::Project,
        Panel::Monitor,
        Panel::Flowchart,
        Panel::Library,
        Panel::ChapterPlaylist,
    ] {
        window.app.show_panel(panel);
        let _ = window.settle();
        let case = Case {
            name: "a tab",
            panel,
            opener: Opener::Tab,
        };
        open_by_mouse(&mut window, &case).unwrap();
        let mouse = rows(&window);
        close_all(&mut window);
        assert!(mouse.iter().any(|row| row == "Undock Panel"), "{mouse:?}");
        for menu_key in [true, false] {
            let opened = open_by_keys(&mut window, &case, menu_key);
            let keys = rows(&window);
            let of = window.app.tab_menu.map(|(_, panel, ..)| panel);
            close_all(&mut window);
            if opened.is_err() || keys != mouse || of != Some(panel) {
                wrong.push(format!(
                    "{panel:?}, the menu key {menu_key}: {opened:?}, the menu of {of:?}, {keys:?} (the mouse's: {mouse:?})"
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// M6.1487: the context-menu key in the Flowchart opens the menu of what glows there, as a right-click on it: with
/// nothing chosen the disc's (it glows, and the Properties panel shows it), with a button chosen its row's, whose
/// Specify Link… is the button's link (before, the background's, and the menu's box's with Show Buttons).
#[test]
fn the_flowcharts_keyboard_menu_is_of_what_glows() {
    use crate::app::Selection;
    use crate::flowchart::Port;
    use crate::link_dialog::LinkTarget;
    let dir = disccraft_test_support::TempDir::new("flow-keys").unwrap();
    let (mut window, _) = bar::window_in(dir.path(), &STATES[0]);
    let menu = (window.app.session.project.menus.iter())
        .find(|(_, menu)| menu.name == "Main Menu")
        .map(|(id, _)| *id)
        .unwrap();
    let mut wrong = Vec::new();
    for (buttons, port) in [
        (None, Port::FirstPlay),
        (Some(0), Port::Button { menu, index: 0 }),
    ] {
        match buttons {
            None => window.app.select_showing(Selection::None, false),
            Some(index) => {
                window.app.select_showing(Selection::Menu(menu), false);
                window.app.selected_buttons = vec![index];
            }
        }
        window.app.show_panel(Panel::Flowchart);
        let _ = window.settle();
        let canvas = window.told().iter().find_map(|(id, node)| {
            (node.role() == Role::Group && node.label() == Some(crate::i18n::tl!("Flowchart")))
                .then_some(*id)
        });
        window.ask_of(canvas.unwrap(), egui::accesskit::Action::Focus);
        let _ = window.settle();
        let _ = window.press(Key::Menu, Modifiers::NONE);
        let _ = window.settle();
        let rows: Vec<String> = rows_at(&window, 0).into_iter().map(|row| row.0).collect();
        if rows
            .iter()
            .any(|row| row == "Show Buttons" || row == "Show All Thumbnails")
        {
            wrong.push(format!("{port:?}: {rows:?}"));
        }
        if pick_by_mouse(&mut window, &["Specify Link…".to_owned()]).is_err() {
            wrong.push(format!("{port:?}: no Specify Link… in {rows:?}"));
        }
        let _ = window.settle();
        let target = (window.app.link_dialog.as_ref()).map(|dialog| dialog.target.clone());
        if target != Some(LinkTarget::Port(port)) {
            wrong.push(format!("{port:?}: Specify Link… for {target:?}"));
        }
        close_all(&mut window);
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// M6.1516: the menus of the Flowchart's disc box and of an item in its tray are Encore CS6's (docs/encore-behavior.md
/// 6.6), from the mouse and from the keys: the disc's Project Settings… / Check Project… / Build… / Specify Link… /
/// Preview, whose Build… brings the Build panel forward, and the tray item's Open / New / Import. Before, the disc's was
/// Auto Layout / Specify Link…, and the tray item's the menu of a box (Open / Auto Layout / Specify Link… / Preview
/// from Here).
#[test]
fn the_flowcharts_disc_and_tray_menus_are_encores() {
    use crate::app::Selection;
    let dir = disccraft_test_support::TempDir::new("flow-disc").unwrap();
    let (mut window, _) = bar::window_in(dir.path(), &STATES[0]);
    let playlist = (window.app.session.project.playlists.iter())
        .find(|(_, playlist)| playlist.name == "All")
        .map(|(id, _)| *id)
        .unwrap();
    let disc = [
        "Project Settings…",
        "Check Project…",
        "Build…",
        "Specify Link…",
        "Preview",
    ];
    let tray = ["Open", "New", "Import"];
    let mut wrong = Vec::new();
    let rows = |window: &Window| -> Vec<String> {
        rows_at(window, 0)
            .into_iter()
            .map(|(label, ..)| label)
            .collect()
    };
    for (name, selection, want) in [
        ("sweep, Disc", Selection::None, &disc[..]),
        ("All, Playlist", Selection::Playlist(playlist), &tray[..]),
    ] {
        let case = Case {
            name,
            panel: Panel::Flowchart,
            opener: Opener::Node(Role::ListItem, name),
        };
        window.app.show_panel(Panel::Flowchart);
        let _ = window.settle();
        if let Err(why) = open_by_mouse(&mut window, &case) {
            wrong.push(format!("{name}: {why}"));
        }
        let mouse = rows(&window);
        close_all(&mut window);
        if mouse != want {
            wrong.push(format!("{name}, the mouse: {mouse:?}"));
        }
        // The context-menu key on the canvas: the menu of what glows there (the right-click chose it).
        window.app.select_showing(selection, false);
        let _ = window.settle();
        let canvas = window.told().iter().find_map(|(id, node)| {
            (node.role() == Role::Group && node.label() == Some(crate::i18n::tl!("Flowchart")))
                .then_some(*id)
        });
        window.ask_of(canvas.unwrap(), egui::accesskit::Action::Focus);
        let _ = window.settle();
        let _ = window.press(Key::Menu, Modifiers::NONE);
        let _ = window.settle();
        let keys = rows(&window);
        close_all(&mut window);
        if keys != want {
            wrong.push(format!("{name}, the context-menu key: {keys:?}"));
        }
    }
    // The disc's Build… brings the Build panel forward.
    let case = Case {
        name: "sweep, Disc",
        panel: Panel::Flowchart,
        opener: Opener::Node(Role::ListItem, "sweep, Disc"),
    };
    window.app.show_panel(Panel::Flowchart);
    let _ = window.settle();
    let _ = open_by_mouse(&mut window, &case);
    if let Err(why) = pick_by_mouse(&mut window, &["Build…".to_owned()]) {
        wrong.push(format!("Build…: {why}"));
    }
    let _ = window.settle();
    if !window.app.panel_front(Panel::Build) {
        wrong.push("Build…: the Build panel is not in front".to_owned());
    }
    close_all(&mut window);
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// M6.1487: Open in a right-click menu brings the item's viewer forward also when the item is chosen already (the
/// right-click chooses it), in the Project panel, the Timelines panel and the Flowchart; a button's row opens its menu
/// with that button chosen (before, Open chose the item only, and did nothing after the right-click had). M6.1590: a
/// timeline's brings the Monitor forward too, as Encore's (docs/encore-behavior.md 9.140; the Menu Viewer, or the
/// Flowchart, stayed in front of it).
#[test]
fn open_brings_the_viewer_forward_also_when_chosen() {
    let dir = disccraft_test_support::TempDir::new("open-row").unwrap();
    let (mut window, _) = bar::window_in(dir.path(), &STATES[0]);
    let case = |panel, opener| Case {
        name: "Open",
        panel,
        opener,
    };
    let mut wrong = Vec::new();
    for (case, viewer, behind) in [
        (
            case(Panel::Project, Opener::Text("Main")),
            Panel::TimelineViewer,
            Panel::SlideshowViewer,
        ),
        (
            case(
                Panel::Timelines,
                Opener::Node(Role::ListItem, "Main, Timeline"),
            ),
            Panel::TimelineViewer,
            Panel::SlideshowViewer,
        ),
        (
            case(
                Panel::Flowchart,
                Opener::Node(Role::ListItem, "Main, Timeline"),
            ),
            Panel::TimelineViewer,
            Panel::SlideshowViewer,
        ),
        (
            case(
                Panel::Flowchart,
                Opener::Node(Role::ListItem, "Play, Button"),
            ),
            Panel::MenuViewer,
            Panel::Flowchart,
        ),
    ] {
        let timeline = viewer == Panel::TimelineViewer;
        window.app.show_panel(behind);
        // (The Menu Viewer shares the Monitor's group, as the Flowchart does.)
        window.app.show_panel(Panel::MenuViewer);
        window.app.show_panel(case.panel);
        let _ = window.settle();
        assert!(!window.app.panel_front(viewer), "{viewer:?} in front");
        assert!(
            !window.app.panel_front(Panel::Monitor),
            "the Monitor in front"
        );
        open_by_mouse(&mut window, &case).unwrap();
        pick_by_mouse(&mut window, &["Open".to_owned()]).unwrap();
        let _ = window.settle();
        if !window.app.panel_front(viewer) {
            wrong.push(format!(
                "{:?} {:?}: {viewer:?} not in front",
                case.panel, window.app.selection
            ));
        }
        if timeline && !window.app.panel_front(Panel::Monitor) {
            wrong.push(format!("{:?}: the Monitor not in front", case.panel));
        }
        if matches!(case.opener, Opener::Node(_, "Play, Button")) {
            let label = |index: &usize| bar_menu_button(&window, *index).unwrap_or_default();
            let chosen: Vec<String> = window.app.selected_buttons.iter().map(label).collect();
            if chosen != ["Play"] {
                wrong.push(format!("the button's row: {chosen:?} chosen"));
            }
        }
        close_all(&mut window);
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// M6.1652: Open in the right-click menu of a timeline's or a slideshow's box in the Flowchart, and of one in its tray,
/// and their double-click open it with its viewer the panel in use, as Encore's (docs/encore-behavior.md 9.150; the
/// Flowchart stayed in use, and the keys went on to it).
#[test]
fn open_in_the_flowchart_puts_its_viewer_in_use() {
    let dir = disccraft_test_support::TempDir::new("flow-open-use").unwrap();
    let (mut window, _) = bar::window_in(dir.path(), &STATES[0]);
    // A timeline and a slideshow no link leads to: in the tray.
    let _ = window.run("slideshow.create", serde_json::json!({ "name": "Tray" }));
    let _ = window.run("timeline.create", serde_json::json!({ "name": "Loose" }));
    let mut wrong = Vec::new();
    let twice = |at: Pos2| {
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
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
    for (name, viewer) in [
        ("Main, Timeline", Panel::TimelineViewer),
        ("Photos, Slideshow", Panel::SlideshowViewer),
        ("Tray, Slideshow", Panel::SlideshowViewer),
        ("Loose, Timeline", Panel::TimelineViewer),
    ] {
        let case = Case {
            name,
            panel: Panel::Flowchart,
            opener: Opener::Node(Role::ListItem, name),
        };
        for how in ["Open", "a double-click"] {
            window.app.show_panel(Panel::Flowchart);
            window.app.active_panel = Some(Panel::Flowchart);
            // Every box in sight.
            window.app.flow_zoom = 0.5;
            let _ = window.settle();
            if how == "Open" {
                if let Err(why) = open_by_mouse(&mut window, &case) {
                    wrong.push(format!("{name}: {why}"));
                    continue;
                }
                if let Err(why) = pick_by_mouse(&mut window, &["Open".to_owned()]) {
                    wrong.push(format!("{name}, Open: {why}"));
                }
            } else {
                // (Near its top left corner: in the middle of a box may be the line of a link to it.)
                let corner = opener_at(&window, &case).and_then(|(_, node)| {
                    let told = window.told().iter();
                    let bounds = told.filter(|(id, _)| Some(*id) == node);
                    bounds.filter_map(|(_, node)| node.bounds()).next()
                });
                let Some(bounds) = corner else {
                    wrong.push(format!("{name}: not in sight"));
                    continue;
                };
                let at = Pos2::new(bounds.x0 as f32 + 8.0, bounds.y0 as f32 + 8.0);
                let _ = window.pass(twice(at));
            }
            let _ = window.settle();
            if !window.app.panel_front(viewer) {
                wrong.push(format!("{name}, {how}: {viewer:?} not in front"));
            }
            if window.app.active_panel != Some(viewer) {
                wrong.push(format!(
                    "{name}, {how}: {:?} in use",
                    window.app.active_panel
                ));
            }
            close_all(&mut window);
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The label of button `index` of the menu chosen.
fn bar_menu_button(window: &Window, index: usize) -> Option<String> {
    let crate::app::Selection::Menu(menu) = window.app.selection else {
        return None;
    };
    let menu = window.app.session.project.menu(menu)?;
    menu.buttons.get(index).map(|button| button.label.clone())
}

/// The value of the Properties panel's field named `label` (empty when it is not shown).
fn field_value(window: &Window, label: &str) -> String {
    window
        .told()
        .iter()
        .find(|(_, node)| node.role() == Role::TextInput && node.label() == Some(label))
        .and_then(|(_, node)| node.value().map(str::to_owned))
        .unwrap_or_default()
}

/// What the Properties panel's field names in state `state` (0: the timeline's **Name**, else the chosen button's
/// text).
fn named(window: &Window, state: usize) -> Option<String> {
    match state {
        0 => window.app.name_of(window.app.selection),
        _ => {
            let index = window.app.selected_buttons.last().copied()?;
            bar_menu_button(window, index)
        }
    }
}

/// M6.1511: what is typed in the Properties panel's **Name** field and a button's **Button text** field stays while the
/// field's own menu (craft-ui's: Undo, Redo, Cut, Copy, Paste, Delete, Select All) is open, opened by a right-click or
/// the keys, and its rows work on it; Enter then renames with what the rows made of it. The menu took the keyboard, and
/// the field, seeing it gone, let go of what was typed without renaming: the rows worked on the name as it was.
#[test]
fn typing_stays_while_the_fields_menu_is_open() {
    let dir = disccraft_test_support::TempDir::new("field-menu").unwrap();
    for (state, label) in [(0, "Name:"), (1, "Button text:")] {
        let case = Case {
            name: "a field",
            panel: Panel::Properties,
            opener: Opener::Node(Role::TextInput, label),
        };
        let (mut window, _dialogs) = bar::window_in(dir.path(), &STATES[state]);
        window.app.show_panel(Panel::Properties);
        let _ = window.settle();
        let was = field_value(&window, label);
        assert!(!was.is_empty(), "{label}: no field");
        let depth = window.app.session.undo_depth();
        let (at, _) = find_opener(&mut window, &case).unwrap();
        let _ = window.click_at(at, PointerButton::Primary);
        let _ = window.pass(vec![egui::Event::Text("XY".to_owned())]);
        let _ = window.settle();
        let typed = format!("{was}XY");
        assert_eq!(field_value(&window, label), typed, "{label}");
        let _ = window.click_at(at, PointerButton::Secondary);
        let _ = window.settle();
        assert!(!rows_at(&window, 0).is_empty(), "{label}: no menu");
        assert_eq!(
            field_value(&window, label),
            typed,
            "{label}: as the menu opens"
        );
        pick_by_mouse(&mut window, &["Undo".to_owned()]).unwrap();
        let _ = window.settle();
        assert_eq!(field_value(&window, label), was, "{label}: Undo");
        let _ = window.click_at(at, PointerButton::Secondary);
        let _ = window.settle();
        pick_by_mouse(&mut window, &["Redo".to_owned()]).unwrap();
        let _ = window.settle();
        assert_eq!(field_value(&window, label), typed, "{label}: Redo");
        // By the keys: Shift+F10 on the field, Select All, and typing over it.
        open_by_keys(&mut window, &case, false).unwrap();
        assert_eq!(
            field_value(&window, label),
            typed,
            "{label}: as the menu opens by the keys"
        );
        pick_by_keys(&mut window, &["Select All".to_owned()]).unwrap();
        let _ = window.settle();
        let _ = window.pass(vec![egui::Event::Text("Q".to_owned())]);
        let _ = window.settle();
        assert_eq!(field_value(&window, label), "Q", "{label}: Select All");
        // Paste asks the window for the clipboard's text, which comes as a paste event.
        let _ = window.click_at(at, PointerButton::Secondary);
        let _ = window.settle();
        pick_by_mouse(&mut window, &["Paste".to_owned()]).unwrap();
        let _ = window.pass(vec![egui::Event::Paste("Z".to_owned())]);
        let _ = window.settle();
        assert_eq!(field_value(&window, label), "QZ", "{label}: Paste");
        // Escape closes the menu and leaves what is typed.
        let _ = window.click_at(at, PointerButton::Secondary);
        let _ = window.settle();
        let _ = window.press(Key::Escape, Modifiers::NONE);
        let _ = window.settle();
        assert!(rows_at(&window, 0).is_empty(), "{label}: the menu closes");
        assert_eq!(
            field_value(&window, label),
            "QZ",
            "{label}: Escape on the menu"
        );
        assert_eq!(
            window.app.session.undo_depth(),
            depth,
            "{label}: nothing renamed yet"
        );
        let _ = window.press(Key::Enter, Modifiers::NONE);
        let _ = window.settle();
        assert_eq!(
            window.app.session.undo_depth(),
            depth + 1,
            "{label}: Enter renames"
        );
        assert_eq!(named(&window, state).as_deref(), Some("QZ"), "{label}");
    }
}

/// M6.1511, as Encore's fields: Escape in the Properties panel's **Name** and **Button text** fields puts back the
/// name as it was (the field went on showing what was typed, and a click elsewhere then dropped it), and what is
/// typed there is a change to keep while the field has the keyboard too: Ctrl+S saves it (the file had the name as it
/// was, and the project was left as saved), and Ctrl+Q asks first (it closed without asking, and what was typed was
/// lost). (The other ways out of the field, a click in another panel or on the menu bar, Tab and Enter, rename, as
/// before; the field keeps the keyboard and what is typed when the window or the panel's tab is left.)
#[test]
fn escape_puts_a_field_back_and_a_save_keeps_what_is_typed() {
    let dir = disccraft_test_support::TempDir::new("field-ways-out").unwrap();
    for (state, label) in [(0, "Name:"), (1, "Button text:")] {
        let case = Case {
            name: "a field",
            panel: Panel::Properties,
            opener: Opener::Node(Role::TextInput, label),
        };
        let (mut window, _dialogs) = bar::window_in(dir.path(), &STATES[state]);
        window.app.show_panel(Panel::Properties);
        let _ = window.settle();
        let was = field_value(&window, label);
        let depth = window.app.session.undo_depth();
        let (at, _) = find_opener(&mut window, &case).unwrap();
        let type_in = |window: &mut Window, text: &str| {
            let _ = window.click_at(at, PointerButton::Primary);
            let _ = window.pass(vec![egui::Event::Text(text.to_owned())]);
            let _ = window.settle();
        };
        type_in(&mut window, "XY");
        let typed = format!("{was}XY");
        assert_eq!(field_value(&window, label), typed, "{label}");
        let _ = window.press(Key::Escape, Modifiers::NONE);
        let _ = window.settle();
        assert_eq!(field_value(&window, label), was, "{label}: Escape");
        let body = body(&window, Panel::Project).unwrap();
        let _ = window.click_at(
            egui::pos2(body.center().x, body.bottom() - 8.0),
            PointerButton::Primary,
        );
        let _ = window.settle();
        assert_eq!(
            named(&window, state),
            Some(was.clone()),
            "{label}: left after Escape"
        );
        assert_eq!(window.app.session.undo_depth(), depth, "{label}");

        // Typed again, and saved with Ctrl+S while the field has the keyboard.
        let (mut window, _dialogs) = bar::window_in(dir.path(), &STATES[state]);
        window.app.show_panel(Panel::Properties);
        let _ = window.settle();
        let (at, _) = find_opener(&mut window, &case).unwrap();
        let _ = window.click_at(at, PointerButton::Primary);
        let _ = window.pass(vec![egui::Event::Text("XY".to_owned())]);
        let _ = window.settle();
        let _ = window.press(Key::S, Modifiers::COMMAND);
        let _ = window.settle();
        assert_eq!(
            named(&window, state),
            Some(typed.clone()),
            "{label}: Ctrl+S"
        );
        let file = window.app.session.path.clone().unwrap();
        let saved = std::fs::read_to_string(&file).unwrap();
        assert!(
            saved.contains(&typed),
            "{label}: the file has what was typed"
        );
        assert!(!window.app.session.dirty, "{label}: saved");
        assert_eq!(field_value(&window, label), typed, "{label}: the field");
        // Typed after the save, and Ctrl+Q: asked first.
        let _ = window.pass(vec![egui::Event::Text("Q".to_owned())]);
        let _ = window.settle();
        let _ = window.press(Key::Q, Modifiers::COMMAND);
        let _ = window.settle();
        assert!(!window.app.allow_close, "{label}: Ctrl+Q closed");
        assert!(window.app.pending_action.is_some(), "{label}: Ctrl+Q asks");
        assert_eq!(
            named(&window, state),
            Some(format!("{typed}Q")),
            "{label}: Ctrl+Q"
        );
    }
}

/// M6.1518 (docs/encore-behavior.md 9.132): what is typed in the Properties panel's **Name** field and a button's
/// **Button text** field is committed when another tab of the panel's group is clicked (Character), as Encore's Name
/// field is: one step of the history, and the Properties panel shows it when it comes back. It was kept with the name
/// as it was until a click elsewhere, a save or a close. While the panel floats, what is typed waits there as in the
/// group.
#[test]
fn another_tab_clicked_commits_what_is_typed() {
    let dir = disccraft_test_support::TempDir::new("field-tab").unwrap();
    for (state, label) in [(0, "Name:"), (1, "Button text:")] {
        let case = Case {
            name: "a field",
            panel: Panel::Properties,
            opener: Opener::Node(Role::TextInput, label),
        };
        let (mut window, _dialogs) = bar::window_in(dir.path(), &STATES[state]);
        window.app.show_panel(Panel::Properties);
        let _ = window.settle();
        let was = field_value(&window, label);
        let depth = window.app.session.undo_depth();
        let (at, _) = find_opener(&mut window, &case).unwrap();
        let _ = window.click_at(at, PointerButton::Primary);
        let _ = window.pass(vec![egui::Event::Text("XY".to_owned())]);
        let _ = window.settle();
        let typed = format!("{was}XY");
        assert_eq!(field_value(&window, label), typed, "{label}");
        assert_eq!(named(&window, state), Some(was.clone()), "{label}: typing");
        let tab = crate::framework::tab_rect(&window.ctx, Panel::Character).unwrap();
        let _ = window.click_at(tab.center(), PointerButton::Primary);
        let _ = window.settle();
        assert!(window.app.panel_front(Panel::Character), "{label}");
        assert_eq!(
            named(&window, state),
            Some(typed.clone()),
            "{label}: Character's tab"
        );
        assert_eq!(window.app.session.undo_depth(), depth + 1, "{label}");
        assert_eq!(window.app.pending_text, None, "{label}");
        let tab = crate::framework::tab_rect(&window.ctx, Panel::Properties).unwrap();
        let _ = window.click_at(tab.center(), PointerButton::Primary);
        let _ = window.settle();
        assert_eq!(field_value(&window, label), typed, "{label}: back");
        assert_eq!(window.app.session.undo_depth(), depth + 1, "{label}: back");

        // Floating: typed there, it waits (the field is drawn in the panel's own window).
        let (mut window, _dialogs) = bar::window_in(dir.path(), &STATES[state]);
        window
            .app
            .apply_dock(vec![craft_behavior::dock::Action::float(
                Panel::Properties,
                Rect::from_min_size(egui::pos2(500.0, 200.0), egui::vec2(420.0, 600.0)),
            )]);
        let _ = window.settle();
        assert!(window.app.floating(Panel::Properties), "{label}");
        let depth = window.app.session.undo_depth();
        let (at, _) = find_opener(&mut window, &case).unwrap();
        let _ = window.click_at(at, PointerButton::Primary);
        let _ = window.pass(vec![egui::Event::Text("XY".to_owned())]);
        let _ = window.settle();
        assert_eq!(field_value(&window, label), typed, "{label}: floating");
        assert_eq!(
            named(&window, state),
            Some(was.clone()),
            "{label}: floating"
        );
        assert_eq!(window.app.session.undo_depth(), depth, "{label}: floating");
        let _ = window.press(Key::Enter, Modifiers::NONE);
        let _ = window.settle();
        assert_eq!(named(&window, state), Some(typed.clone()), "{label}: Enter");
    }
}

/// M6.1578 (docs/encore-behavior.md 9.138): what is typed in the Properties panel's **Name** and **Button text** fields
/// waits while the menu bar has the keyboard, as in Encore's field: a click on a menu's name opens the menu with nothing
/// renamed (no step of the history), and when the menu closes with no row chosen (Escape, a click on its name again)
/// the field has the keyboard back with what is typed, to go on typing until Enter. Edit ▸ Undo chosen then takes back
/// the step before and leaves what is typed in the field with the keyboard; File ▸ Save takes it, and so does a click
/// elsewhere that closes the menu. The click on the bar renamed, and the keyboard went nowhere after.
#[test]
fn the_menu_bar_keeps_what_is_typed() {
    let dir = disccraft_test_support::TempDir::new("field-bar").unwrap();
    for state in [0, 1] {
        let held = Held {
            dir: dir.path(),
            state,
            label: ["Name:", "Button text:"][state],
        };
        held.through_escape();
        held.through_the_name_again();
        held.through_undo();
        held.in_a_save();
        held.in_a_click_elsewhere();
    }
}

/// [`the_menu_bar_keeps_what_is_typed`]'s field: the Name of the state's selection, or its button's text.
struct Held<'a> {
    dir: &'a Path,
    state: usize,
    label: &'static str,
}

impl Held<'_> {
    fn case(&self) -> Case {
        Case {
            name: "a field",
            panel: Panel::Properties,
            opener: Opener::Node(Role::TextInput, self.label),
        }
    }

    /// A window with `text` typed in the field (with the keyboard), and what the field held before.
    fn typed_in(&self, text: &str) -> (Window, String) {
        let (mut window, _) = bar::window_in(self.dir, &STATES[self.state]);
        window.app.show_panel(Panel::Properties);
        let _ = window.settle();
        let was = field_value(&window, self.label);
        self.type_in(&mut window, text);
        assert_eq!(
            named(&window, self.state),
            Some(was.clone()),
            "{}: typing",
            self.label
        );
        (window, was)
    }

    fn type_in(&self, window: &mut Window, text: &str) {
        let (at, _) = find_opener(window, &self.case()).unwrap();
        let _ = window.click_at(at, PointerButton::Primary);
        let _ = window.pass(vec![egui::Event::Text(text.to_owned())]);
        let _ = window.settle();
    }

    /// The field shows `shown` and the project has `named`, after `what`.
    fn shows(&self, window: &Window, (shown, named_as): (&str, &str), what: &str) {
        let label = self.label;
        assert_eq!(field_value(window, label), shown, "{label}: {what}");
        assert_eq!(
            named(window, self.state),
            Some(named_as.to_owned()),
            "{label}: {what}"
        );
    }

    /// Typing goes on in the field ("Z"), and Enter renames with it, one step more than `depth`.
    fn goes_on(&self, window: &mut Window, (typed, was): (&str, &str), depth: usize, what: &str) {
        let _ = window.pass(vec![egui::Event::Text("Z".to_owned())]);
        let _ = window.settle();
        let typed = format!("{typed}Z");
        self.shows(window, (&typed, was), what);
        let _ = window.press(Key::Enter, Modifiers::NONE);
        let _ = window.settle();
        self.shows(window, (&typed, &typed), &format!("Enter {what}"));
        assert_eq!(
            window.app.session.undo_depth(),
            depth + 1,
            "{}: Enter {what}",
            self.label
        );
    }

    fn through_escape(&self) {
        let (mut window, was) = self.typed_in("XY");
        let typed = format!("{was}XY");
        let depth = window.app.session.undo_depth();
        click_bar(&mut window, "Window", 0);
        assert!(
            craft_menu::bar::is_open(&window.ctx),
            "{}: the menu opens",
            self.label
        );
        self.shows(&window, (&typed, &was), "the menu open");
        assert_eq!(
            window.app.session.undo_depth(),
            depth,
            "{}: the menu open",
            self.label
        );
        for _ in 0..3 {
            if bar_has_keys(&window) {
                bar::key(&mut window, Key::Escape);
            }
        }
        let _ = window.settle();
        assert!(!bar_has_keys(&window), "{}: Escape", self.label);
        assert_eq!(
            window.app.session.undo_depth(),
            depth,
            "{}: after Escape",
            self.label
        );
        self.goes_on(&mut window, (&typed, &was), depth, "after Escape");
    }

    fn through_the_name_again(&self) {
        let (mut window, was) = self.typed_in("XY");
        let depth = window.app.session.undo_depth();
        click_bar(&mut window, "Window", 0);
        click_bar(&mut window, "Window", 0);
        assert!(
            !bar_has_keys(&window),
            "{}: the name clicked again",
            self.label
        );
        let typed = format!("{was}XY");
        self.goes_on(&mut window, (&typed, &was), depth, "the name clicked again");
    }

    /// Edit ▸ Undo: the step before (the Title button's) goes, and what is typed stays.
    fn through_undo(&self) {
        let (mut window, was) = self.typed_in("");
        let title = window.app.session.project.settings.title_remote.clone();
        let other = if title == disccraft_project::Link::Stop {
            disccraft_project::Link::NotSet
        } else {
            disccraft_project::Link::Stop
        };
        window.app.set_title_remote(&other);
        self.type_in(&mut window, "XY");
        let typed = format!("{was}XY");
        let depth = window.app.session.undo_depth();
        click_bar(&mut window, "Edit", 0);
        let undo = window
            .told()
            .iter()
            .find_map(|(_, node)| {
                let name = node.label()?;
                (node.role() == Role::MenuItem && name.starts_with("Undo "))
                    .then(|| name.to_owned())
            })
            .unwrap();
        click_bar(&mut window, &undo, 1);
        let _ = window.settle();
        let what = format!("Edit ▸ {undo}");
        assert_eq!(
            window.app.session.project.settings.title_remote, title,
            "{}: {what}",
            self.label
        );
        assert_eq!(
            window.app.session.undo_depth(),
            depth - 1,
            "{}: {what}",
            self.label
        );
        self.shows(&window, (&typed, &was), &what);
        self.goes_on(&mut window, (&typed, &was), depth - 1, "after Undo");
    }

    /// File ▸ Save takes what is typed.
    fn in_a_save(&self) {
        let (mut window, was) = self.typed_in("XY");
        let typed = format!("{was}XY");
        click_bar(&mut window, "File", 0);
        click_bar(&mut window, "Save", 1);
        self.shows(&window, (&typed, &typed), "File ▸ Save");
        let file = window.app.session.path.clone().unwrap();
        let saved = std::fs::read_to_string(&file).unwrap();
        assert!(
            saved.contains(&typed),
            "{}: the file has what was typed",
            self.label
        );
    }

    /// A click elsewhere (the Project panel's ground) that closes the menu takes it too.
    fn in_a_click_elsewhere(&self) {
        let (mut window, was) = self.typed_in("XY");
        let typed = format!("{was}XY");
        let depth = window.app.session.undo_depth();
        click_bar(&mut window, "Window", 0);
        let body = body(&window, Panel::Project).unwrap();
        let _ = window.click_at(
            egui::pos2(body.center().x, body.bottom() - 8.0),
            PointerButton::Primary,
        );
        let _ = window.settle();
        assert!(!bar_has_keys(&window), "{}: a click elsewhere", self.label);
        assert_eq!(
            named(&window, self.state),
            Some(typed),
            "{}: a click elsewhere",
            self.label
        );
        assert_eq!(
            window.app.session.undo_depth(),
            depth + 1,
            "{}: a click elsewhere",
            self.label
        );
    }
}

/// Chooses Edit ▸ Undo ‹step› on the menu bar.
fn undo_on_the_bar(window: &mut Window) {
    click_bar(window, "Edit", 0);
    let undo = window.told().iter().find_map(|(_, node)| {
        let name = node.label()?;
        (node.role() == Role::MenuItem && name.starts_with("Undo ")).then(|| name.to_owned())
    });
    click_bar(window, &undo.unwrap(), 1);
    let _ = window.settle();
}

/// M6.1586: Edit ▸ Undo of the step that made the item whose name is being typed: the item goes, and what was typed with it.
/// The name field of the item chosen next does not take the keyboard (it did, so that Delete and the letters went into its
/// name).
#[test]
fn an_undo_that_takes_the_item_typed_in_leaves_the_keyboard() {
    let dir = disccraft_test_support::TempDir::new("field-gone").unwrap();
    let (mut window, _) = bar::window_in(dir.path(), &STATES[0]);
    window.app.show_panel(Panel::Properties);
    let first = window.app.selection;
    let name = window.app.name_of(first).unwrap();
    let made = window
        .run("menu.create", serde_json::json!({ "name": "Made" }))
        .get("menu")
        .and_then(serde_json::Value::as_u64)
        .unwrap();
    let made = crate::app::Selection::Menu(disccraft_project::MenuId(made));
    window.app.select(made);
    let _ = window.settle();
    let held = Held {
        dir: dir.path(),
        state: 0,
        label: "Name:",
    };
    held.type_in(&mut window, "XY");
    assert_eq!(field_value(&window, "Name:"), "MadeXY");
    undo_on_the_bar(&mut window);
    assert_eq!(window.app.name_of(made), None);
    window.app.select(first);
    let _ = window.settle();
    let _ = window.pass(vec![egui::Event::Text("Z".to_owned())]);
    let _ = window.settle();
    assert_eq!(field_value(&window, "Name:"), name);
    assert!(window.app.pending_text.is_none());
}

/// M6.1586: Edit ▸ Undo of the deletion of a button before the one whose text is being typed: what is typed goes into that
/// button, which has another number now. (It went into the button brought back, at the number it was typed at.)
#[test]
fn an_undo_that_moves_the_button_typed_in_keeps_its_text_with_it() {
    let dir = disccraft_test_support::TempDir::new("field-moved").unwrap();
    let (mut window, _) = bar::window_in(dir.path(), &STATES[1]);
    window.app.show_panel(Panel::Properties);
    let crate::app::Selection::Menu(menu) = window.app.selection else {
        panic!("no menu");
    };
    for label in ["One", "Two"] {
        let _ = window.run(
            "menu.addButton",
            serde_json::json!({ "menu": menu.0, "label": label }),
        );
    }
    let labels = |window: &Window| -> Vec<String> {
        let menu = window.app.session.project.menu(menu).unwrap();
        menu.buttons
            .iter()
            .map(|button| button.label.clone())
            .collect()
    };
    let before = labels(&window);
    let one = before.len() - 2;
    let _ = window.run(
        "menu.removeButton",
        serde_json::json!({ "menu": menu.0, "button": one }),
    );
    window.app.selected_buttons = vec![one];
    let _ = window.settle();
    let held = Held {
        dir: dir.path(),
        state: 1,
        label: "Button text:",
    };
    held.type_in(&mut window, "XY");
    assert_eq!(field_value(&window, "Button text:"), "TwoXY");
    undo_on_the_bar(&mut window);
    assert_eq!(field_value(&window, "Button text:"), "TwoXY");
    let _ = window.pass(vec![egui::Event::Text("Z".to_owned())]);
    let _ = window.settle();
    assert_eq!(field_value(&window, "Button text:"), "TwoXYZ");
    window.app.commit_typing();
    let _ = window.settle();
    let mut want = before;
    want[one + 1].push_str("XYZ");
    assert_eq!(labels(&window), want);
}

/// A click on the row `name` of the menu bar (`depth` 0) or of a menu open (1).
fn click_bar(window: &mut Window, name: &str, depth: usize) {
    let at = bar::place_of(window, name, depth).unwrap();
    let _ = window.click_at(at, PointerButton::Primary);
    let _ = window.settle();
}

fn bar_has_keys(window: &Window) -> bool {
    craft_menu::bar::is_open(&window.ctx) || craft_menu::bar::is_focused(&window.ctx)
}

/// M6.1520: what is typed in the Properties panel's **Name** and **Button text** fields goes into the project before a
/// key of the window that works while the field has the keyboard, as before a click on the menu bar, and before a
/// command of the control channel (`file.save` here), as before the window's Ctrl+S (M6.1511). Ctrl+Alt+Space's Preview
/// showed the project as it was and did not rename, also once the window was still; the file saved over the channel
/// had the name as it was, and the project was left as saved. (Ctrl+Shift+L's Check Project renamed already, as its
/// window takes the keyboard, and so does F10, whose Progress panel takes the Properties panel's place in its group:
/// M6.1518.)
#[test]
fn what_is_typed_goes_in_before_a_key_or_a_command_of_the_channel() {
    let dir = disccraft_test_support::TempDir::new("field-typed-read").unwrap();
    for (state, label) in [(0, "Name:"), (1, "Button text:")] {
        let case = Case {
            name: "a field",
            panel: Panel::Properties,
            opener: Opener::Node(Role::TextInput, label),
        };
        let typed_in = |text: &str| {
            let (mut window, dialogs) = bar::window_in(dir.path(), &STATES[state]);
            window.app.show_panel(Panel::Properties);
            let _ = window.settle();
            let was = field_value(&window, label);
            let (at, _) = find_opener(&mut window, &case).unwrap();
            let _ = window.click_at(at, PointerButton::Primary);
            let _ = window.pass(vec![egui::Event::Text(text.to_owned())]);
            let _ = window.settle();
            assert_eq!(
                field_value(&window, label),
                format!("{was}{text}"),
                "{label}"
            );
            assert_eq!(named(&window, state), Some(was.clone()), "{label}: typing");
            (window, dialogs, format!("{was}{text}"))
        };
        // Keys that work while the field has the keyboard, in the pass they are pressed and after.
        let mut wrong = Vec::new();
        for (key, keys, what) in [
            (
                Key::L,
                Modifiers::COMMAND.plus(Modifiers::SHIFT),
                "Check Project",
            ),
            (
                Key::Space,
                Modifiers::COMMAND.plus(Modifiers::ALT),
                "Preview",
            ),
            (Key::F10, Modifiers::NONE, "Progress"),
        ] {
            let (mut window, _dialogs, typed) = typed_in("XY");
            let depth = window.app.session.undo_depth();
            let event = |pressed| egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: keys,
            };
            let _ = window.pass(vec![
                egui::Event::ModifiersChanged(keys),
                event(true),
                event(false),
                egui::Event::ModifiersChanged(Modifiers::NONE),
            ]);
            let once = named(&window, state);
            let _ = window.settle();
            let settled = named(&window, state);
            if once.as_deref() != Some(typed.as_str()) || settled.as_deref() != Some(typed.as_str())
            {
                wrong.push(format!("{what}: {once:?}, then {settled:?}"));
            }
            // One step of the history, the rename's (none of the three is a step).
            let steps = window.app.session.undo_depth() - depth;
            if steps != 1 {
                wrong.push(format!("{what}: {steps} steps"));
            }
        }
        assert!(wrong.is_empty(), "{label}: {wrong:?}");
        // A save over the control channel.
        let (mut window, _dialogs, typed) = typed_in("Z");
        let depth = window.app.session.undo_depth();
        let _ = window
            .app
            .control_command(&serde_json::json!({ "command": "file.save" }))
            .unwrap();
        let _ = window.settle();
        assert_eq!(
            window.app.session.undo_depth(),
            depth + 1,
            "{label}: file.save, one step"
        );
        assert_eq!(
            named(&window, state),
            Some(typed.clone()),
            "{label}: file.save"
        );
        let file = window.app.session.path.clone().unwrap();
        let saved = std::fs::read_to_string(&file).unwrap();
        assert!(
            saved.contains(&typed),
            "{label}: the file has what was typed"
        );
        assert!(!window.app.session.dirty, "{label}: saved");
    }
}

/// M6.1520: what is typed in the Properties panel's **Name** field goes into the project before the Build panel's
/// **Build** button checks it and builds it, as before File ▸ Build: here the name of a slideshow the check leaves off
/// the disc, which the check's dialog names. (It did already: the field lets go of the keyboard and renames before the
/// button's check, in the pass of the click. A build asked for without the click, `request_build` alone, names the
/// slideshow as it was.)
#[test]
fn the_build_button_takes_what_is_typed() {
    let dir = disccraft_test_support::TempDir::new("field-build").unwrap();
    let (mut window, _dialogs) = bar::window_in(dir.path(), &STATES[0]);
    let project = &mut window.app.session.project;
    let gone = project.add_asset(Path::new("nowhere/gone.png")).unwrap();
    let unused = project.add_slideshow(Some("Not used".to_owned())).unwrap();
    project
        .add_slide(unused, gone, disccraft_project::Tick(254_016_000_000))
        .unwrap();
    window.app.selection = crate::app::Selection::Slideshow(unused);
    window.app.show_panel(Panel::Build);
    window.app.show_panel(Panel::Properties);
    let _ = window.settle();
    let field = Case {
        name: "a field",
        panel: Panel::Properties,
        opener: Opener::Node(Role::TextInput, "Name:"),
    };
    let (at, _) = find_opener(&mut window, &field).unwrap();
    let _ = window.click_at(at, PointerButton::Primary);
    let _ = window.pass(vec![egui::Event::Text("XY".to_owned())]);
    let _ = window.settle();
    assert_eq!(field_value(&window, "Name:"), "Not usedXY");
    let build = Case {
        name: "the Build button",
        panel: Panel::Build,
        opener: Opener::Node(Role::Button, "Build"),
    };
    let (at, _) = find_opener(&mut window, &build).unwrap();
    let button = |pressed| egui::Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let _ = window.pass(vec![egui::Event::PointerMoved(at), button(true)]);
    let _ = window.pass(vec![button(false)]);
    // (Checked in the pass of the click, as nothing is being read: the check's dialog is there already.)
    let left_off = (window.app.build_prompt.clone())
        .map(|prompt| prompt.left_off)
        .unwrap_or_default();
    assert!(
        left_off.contains(&"Not usedXY".to_owned()) && !left_off.contains(&"Not used".to_owned()),
        "the check's dialog: {left_off:?}"
    );
    assert_eq!(
        window.app.name_of(window.app.selection).as_deref(),
        Some("Not usedXY")
    );
}

/// The rows of the Project panel's **Move to Folder ▸** opened on the row showing `name`: their labels and whether
/// they can be chosen, and where they are.
fn move_to_rows(window: &mut Window, name: &'static str) -> Vec<(String, bool, Rect)> {
    let case = Case {
        name,
        panel: Panel::Project,
        opener: Opener::Text(name),
    };
    close_all(window);
    open_by_mouse(window, &case).unwrap();
    pick_by_mouse(window, &["Move to Folder".to_owned()]).unwrap();
    let _ = window.settle();
    rows_at(window, 1)
}

/// Labels and whether they can be chosen, of `rows`.
fn shown(rows: &[(String, bool, Rect)]) -> Vec<(&str, bool)> {
    rows.iter()
        .map(|(label, enabled, _)| (label.as_str(), *enabled))
        .collect()
}

/// M6.1509: the rows of the Project panel's **Move to Folder ▸** that would move nothing are grey: the folder (or the
/// project's root) where the rows chosen are already. They ran the command with nothing to move: “Command succeeded”.
/// M6.1518 (docs/encore-behavior.md 9.132): a chapter playlist goes into a folder too, as in Encore (its rows were
/// grey, and before that “item … does not exist”).
#[test]
fn move_to_folder_greys_what_moves_nothing() {
    let dir = disccraft_test_support::TempDir::new("move-to-folder").unwrap();
    let (mut window, _dialogs) = bar::window_in(dir.path(), &STATES[0]);
    let folder = window
        .run(
            "project.createFolder",
            serde_json::json!({"name": "Extras"}),
        )
        .get("folder")
        .and_then(serde_json::Value::as_u64)
        .unwrap();
    window.app.show_panel(Panel::Project);
    let _ = window.settle();
    let main = (window.app.session.project.timelines.iter())
        .find(|(_, timeline)| timeline.name == "Main")
        .map(|(id, _)| id.0)
        .unwrap();
    let rows = move_to_rows(&mut window, "Main");
    assert_eq!(
        shown(&rows),
        [("Project root", false), ("Extras", true)],
        "a timeline at the root"
    );
    // A grey row does nothing; the folder's row moves the timeline into it.
    let depth = window.app.session.undo_depth();
    let _ = window.click_at(rows[0].2.center(), PointerButton::Primary);
    let _ = window.settle();
    assert_eq!(window.app.session.undo_depth(), depth, "the grey row");
    let rows = move_to_rows(&mut window, "Main");
    let _ = window.click_at(rows[1].2.center(), PointerButton::Primary);
    let _ = window.settle();
    assert_eq!(window.app.session.project.folder_of(main), Some(folder));
    assert_eq!(window.app.session.undo_depth(), depth + 1);
    assert_eq!(window.app.moved_to(main, None), [main], "back to the root");
    assert!(
        window.app.moved_to(main, Some(folder)).is_empty(),
        "where it is"
    );
    // A chapter playlist goes into a folder too, and back.
    let highlights = (window.app.session.project.chapter_playlists.values())
        .find(|list| list.name == "Highlights")
        .map(|list| list.id)
        .unwrap();
    let rows = move_to_rows(&mut window, "Highlights");
    assert_eq!(
        shown(&rows),
        [("Project root", false), ("Extras", true)],
        "a chapter playlist"
    );
    let _ = window.click_at(rows[1].2.center(), PointerButton::Primary);
    let _ = window.settle();
    assert_eq!(
        window.app.session.project.folder_of(highlights),
        Some(folder)
    );
    assert_eq!(window.app.session.undo_depth(), depth + 2);
    let rows = move_to_rows(&mut window, "Highlights");
    assert_eq!(
        shown(&rows),
        [("Project root", true), ("Extras", false)],
        "a chapter playlist in the folder"
    );
    let _ = window.click_at(rows[0].2.center(), PointerButton::Primary);
    let _ = window.settle();
    assert_eq!(window.app.session.project.folder_of(highlights), None);
}

/// M6.1550: the note of a row whose keys left another project than the mouse did says where the two differ, and where the
/// projects they began from did (the table said only "the keys changed the project otherwise").
#[test]
fn where_the_projects_differ_is_told() {
    let mouse = r#"{"assets":{"4":{"name":"a","offline":true}},"next":[1,2],"slideshows":{"9":{"name":"S"}}}"#;
    let keys = r#"{"assets":{"4":{"name":"a","offline":false}},"next":[1,3]}"#;
    assert_eq!(
        project_difference(mouse, keys),
        r#".assets.4.offline: mouse true keys false; .next[1]: mouse 2 keys 3; .slideshows: mouse {"9":{"name":"S"}} keys null"#
    );
    let long = format!(r#"{{"name":"{}"}}"#, "x".repeat(300));
    let told = project_difference(&long, r#"{"name":"y"}"#);
    assert_eq!(
        told.chars().count(),
        ".name: mouse ".len() + 201 + r#" keys "y""#.len()
    );
    assert!(told.contains("x…"), "{told}");
    let made = |began: &str, project: &str| (began.to_owned(), project.to_owned());
    let difference = project_difference(mouse, keys);
    assert_eq!(
        otherwise(&made("{}", mouse), &made("{}", keys)),
        format!("the keys changed the project otherwise: {difference}")
    );
    assert_eq!(
        otherwise(&made(r#"{"a":1}"#, mouse), &made(r#"{"a":2}"#, keys)),
        format!(
            "the keys changed the project otherwise: {difference} (they began from other projects: .a: mouse 1 keys 2)"
        )
    );
}
