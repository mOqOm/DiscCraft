//! M6.1487: what lies over a panel (a menu of the menu bar, a context menu, a dialog, a floating panel) takes the wheel
//! and the drops there: the panel under it does not see them.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use egui::accesskit::Role;
use egui::{Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton, Pos2, Rect};

use crate::actions::Action;
use crate::app::Selection;
use crate::i18n::Language;
use crate::ui_test::Window;
use crate::workspace::Panel;

/// The sweep's kinds of selection ([`crate::sweep_tests::filled_as`]).
const TIMELINE: usize = 2;
const SLIDESHOW: usize = 7;

/// A window of the sweep's project chosen as its kind of selection `kind`, in English, every dialog cancelled.
fn window_of(dir: &std::path::Path, kind: usize) -> Window {
    let (ctx, mut app) = crate::sweep_tests::filled_as(dir, kind).unwrap();
    app.language = Language::En;
    let mut window = Window::around(ctx, app, (egui::vec2(1600.0, 1000.0), 1.0));
    window.runtime_keys = true;
    window.answer_dialogs(|_| craft_dialogs::Answer::Cancelled);
    let _ = window.settle();
    window
}

/// Where `panel`'s inside was drawn.
fn body(window: &Window, panel: Panel) -> Rect {
    window
        .app
        .panel_bodies
        .iter()
        .find(|(drawn, _)| *drawn == panel)
        .map(|(_, rect)| *rect)
        .unwrap_or_else(|| panic!("{panel:?} is not drawn"))
}

/// The rows of the menus open now (not the menu bar's names): where each is.
fn open_rows(window: &Window) -> Vec<(String, Rect)> {
    let roles = [Role::MenuItem, Role::MenuItemCheckBox, Role::MenuItemRadio];
    window
        .told()
        .iter()
        .filter_map(|(_, node)| {
            let bounds = node.bounds()?;
            (roles.contains(&node.role()) && bounds.y0 > 40.0).then(|| {
                let rect = Rect::from_min_max(
                    egui::pos2(bounds.x0 as f32, bounds.y0 as f32),
                    egui::pos2(bounds.x1 as f32, bounds.y1 as f32),
                );
                (node.label().unwrap_or("").to_owned(), rect)
            })
        })
        .collect()
}

/// The middle of the menu bar's name `title`.
fn title_at(window: &Window, title: &str) -> Pos2 {
    let (_, node) = window
        .told()
        .iter()
        .find(|(_, node)| {
            node.label() == Some(title)
                && node.role() == Role::MenuItem
                && node.bounds().is_some_and(|bounds| bounds.y1 <= 40.0)
        })
        .unwrap_or_else(|| panic!("no {title:?} in the menu bar"));
    let bounds = node.bounds().unwrap();
    egui::pos2(
        ((bounds.x0 + bounds.x1) / 2.0) as f32,
        ((bounds.y0 + bounds.y1) / 2.0) as f32,
    )
}

/// A row of the menus open now that lies over `under` (the middle of the part over it).
fn row_over(window: &Window, under: Rect) -> Option<Pos2> {
    open_rows(window)
        .into_iter()
        .map(|(_, rect)| rect.intersect(under))
        .find(|over| over.width() > 4.0 && over.height() > 4.0)
        .map(|over| over.center())
}

/// The middle of the Project panel's row of the file `name`.
fn row_of(window: &Window, name: &str) -> Pos2 {
    let project = body(window, Panel::Project);
    let (_, node) = window
        .told()
        .iter()
        .find(|(_, node)| {
            matches!(node.role(), Role::TreeItem | Role::ListItem | Role::Row)
                && node.label().is_some_and(|label| label.starts_with(name))
                && node.bounds().is_some_and(|bounds| {
                    project.contains(egui::pos2(bounds.x0 as f32 + 40.0, bounds.y0 as f32 + 2.0))
                })
        })
        .unwrap_or_else(|| panic!("no row {name:?}"));
    let bounds = node.bounds().unwrap();
    egui::pos2(
        bounds.x0 as f32 + 40.0,
        ((bounds.y0 + bounds.y1) / 2.0) as f32,
    )
}

/// A turn of the wheel at `at` with `modifiers` held, `lines` rolled up (rolled down, the timeline goes forward; with
/// Alt, rolled up zooms in).
fn turn_by(window: &mut Window, at: Pos2, modifiers: Modifiers, lines: f32) {
    let _ = window.pass(vec![
        egui::Event::PointerMoved(at),
        egui::Event::ModifiersChanged(modifiers),
    ]);
    let _ = window.pass(vec![
        egui::Event::PointerMoved(at),
        egui::Event::MouseWheel {
            unit: MouseWheelUnit::Line,
            delta: egui::vec2(0.0, lines),
            phase: egui::TouchPhase::Move,
            source: MouseWheelSource::Wheel,
            modifiers,
        },
    ]);
    let _ = window.pass(vec![egui::Event::ModifiersChanged(Modifiers::NONE)]);
    let _ = window.settle();
}

/// Two notches of the wheel rolled down at `at` with `modifiers` held.
fn turn(window: &mut Window, at: Pos2, modifiers: Modifiers) {
    turn_by(window, at, modifiers, -2.0);
}

/// The timeline in the Timeline Viewer: its id.
fn shown_timeline(window: &Window) -> disccraft_project::TimelineId {
    match window.app.viewer_selection(Panel::TimelineViewer) {
        Some(Selection::Timeline(id)) => id,
        other => panic!("{other:?} in the Timeline Viewer"),
    }
}

/// What the wheel moves in the Timeline Viewer: where its view starts and how near it is, and the playhead.
fn timeline_view(window: &Window) -> (f64, f64, f64) {
    let id = shown_timeline(window);
    let (scroll, pps) = crate::timeline_view::view_scroll(&window.ctx, id).unwrap();
    let playhead = crate::timeline_view::playhead_seconds(&window.ctx, id);
    (scroll, pps, playhead)
}

/// The Timeline Viewer's tracks (the canvas assistive technology is told of).
fn tracks(window: &Window) -> Rect {
    let viewer = body(window, Panel::TimelineViewer);
    let (_, node) = window
        .told()
        .iter()
        .find(|(_, node)| {
            node.role() == Role::Group
                && node
                    .label()
                    .is_some_and(|label| label.ends_with(", Timeline"))
                && node.bounds().is_some_and(|bounds| {
                    viewer.contains(egui::pos2(bounds.x0 as f32 + 1.0, bounds.y0 as f32 + 1.0))
                })
        })
        .expect("the Timeline Viewer's tracks");
    let bounds = node.bounds().unwrap();
    Rect::from_min_max(
        egui::pos2(bounds.x0 as f32, bounds.y0 as f32),
        egui::pos2(bounds.x1 as f32, bounds.y1 as f32),
    )
}

/// The wheel, Alt+wheel and Ctrl+wheel at `at` move the timeline (`moves`) or leave it where it is.
fn wheel_moves(window: &mut Window, at: Pos2, moves: bool, what: &str) {
    for modifiers in [Modifiers::NONE, Modifiers::ALT, Modifiers::COMMAND] {
        let before = timeline_view(window);
        turn(window, at, modifiers);
        let after = timeline_view(window);
        assert_eq!(
            after != before,
            moves,
            "{what}: {modifiers:?}: {before:?} -> {after:?}"
        );
    }
}

/// M6.1487: the wheel over a menu of the menu bar, a context menu, a dialog or a floating panel that lies over the
/// Timeline Viewer leaves the timeline where it is: the plain wheel does not scroll it in time, Alt+wheel does not zoom
/// it and Ctrl+wheel does not move the playhead (the same wheel beside them still does). Before, the viewer took
/// every wheel over its tracks, whatever lay over them, and the menu's or the panel's own list did not scroll.
#[test]
fn what_lies_over_the_timeline_takes_the_wheel() {
    let dir = disccraft_test_support::TempDir::new("cover-wheel").unwrap();
    let mut window = window_of(dir.path(), TIMELINE);
    window.app.show_panel(Panel::TimelineViewer);
    // (Its frame fills the window, so that the menus lie over its tracks.)
    window.app.maximized_panel = Some(Panel::TimelineViewer);
    let _ = window.settle();
    let id = shown_timeline(&window);
    // (The sweep's video is not one: 30 seconds long, as if it were.)
    let video = window.app.session.project.timeline(id).unwrap().video;
    let probe = crate::project_panel::ProbeInfo {
        seconds: Some(30.0),
        ..Default::default()
    };
    window.app.durations.insert(video.0, probe);
    assert!(window.settle_timeline(id.0));
    let canvas = tracks(&window);
    let free = canvas.min + egui::vec2(200.0, 60.0);
    // (The playhead first, which the view follows; then nearer, so that the timeline can scroll both ways.)
    for _ in 0..3 {
        turn(&mut window, free, Modifiers::COMMAND);
    }
    for _ in 0..4 {
        turn_by(&mut window, free, Modifiers::ALT, 3.0);
    }
    turn(&mut window, free, Modifiers::NONE);
    let start = timeline_view(&window);
    assert!(start.0 > 0.0 && start.2 > 0.0, "{start:?}");

    // The Timeline menu of the menu bar, which lies over the tracks.
    let _ = window.click_at(title_at(&window, "Timeline"), PointerButton::Primary);
    let at = row_over(&window, canvas).expect("the Timeline menu lies over the tracks");
    wheel_moves(&mut window, at, false, "the Timeline menu");
    assert!(
        craft_menu::bar::is_open(&window.ctx),
        "the Timeline menu stays open"
    );
    let _ = window.press(egui::Key::Escape, Modifiers::NONE);
    let _ = window.press(egui::Key::Escape, Modifiers::NONE);
    wheel_moves(&mut window, free, true, "beside the Timeline menu");

    // The viewer's own context menu, over its tracks.
    let inside = canvas.min + egui::vec2(canvas.width() / 2.0, 60.0);
    let _ = window.click_at(inside, PointerButton::Secondary);
    let at = row_over(&window, canvas).expect("the Timeline Viewer's context menu");
    wheel_moves(&mut window, at, false, "the context menu");
    let _ = window.press(egui::Key::Escape, Modifiers::NONE);
    let _ = window.settle();
    wheel_moves(&mut window, free, true, "beside the context menu");

    // A dialog in the middle of the window.
    window.app.queued_actions.push(Action::Preferences);
    let _ = window.settle();
    assert!(window.app.modal_open, "the Preferences dialog");
    let at = egui::pos2(window.ctx.content_rect().center().x, canvas.top() + 20.0);
    wheel_moves(&mut window, at, false, "the dialog");
    let _ = window.press(egui::Key::Escape, Modifiers::NONE);
    let _ = window.settle();
    assert!(!window.app.modal_open);
    wheel_moves(&mut window, free, true, "with the dialog closed");

    // A floating panel over the tracks (the frame back to its size: a maximized frame hides the floating panels).
    window.app.maximized_panel = None;
    let _ = window.settle();
    let canvas = tracks(&window);
    let place = Rect::from_min_size(
        canvas.min + egui::vec2(400.0, 0.0),
        egui::vec2(320.0, 200.0),
    );
    window
        .app
        .apply_dock(vec![craft_behavior::dock::Action::float(
            Panel::Metadata,
            place,
        )]);
    let _ = window.settle();
    assert!(window.app.floating(Panel::Metadata));
    let over = body(&window, Panel::Metadata).intersect(canvas);
    assert!(over.width() > 20.0 && over.height() > 20.0, "{over:?}");
    wheel_moves(&mut window, over.center(), false, "the floating panel");
    wheel_moves(
        &mut window,
        canvas.min + egui::vec2(200.0, 20.0),
        true,
        "beside the floating panel",
    );
}

/// M6.1487: a Project panel row dropped on a floating panel that lies over the Timeline Viewer, or over the Slideshow
/// Viewer, is dropped on that panel: the timeline gets no track and the slideshow no slide (dropped beside the panel,
/// they do). Before, the viewer under the panel outlined itself and took the row. (In the app a floating panel is a
/// window of its own, which the system gives the pointer to; here, as in DiscCraft's captures, it is drawn inside the
/// window, over the viewer.)
#[test]
fn a_row_dropped_on_a_floating_panel_is_not_the_viewers_under_it() {
    let dir = disccraft_test_support::TempDir::new("cover-drop").unwrap();
    for (kind, viewer, file) in [
        (TIMELINE, Panel::TimelineViewer, "sound.wav"),
        (SLIDESHOW, Panel::SlideshowViewer, "picture.png"),
    ] {
        let mut window = window_of(dir.path(), kind);
        if kind == TIMELINE {
            let id = shown_timeline(&window);
            let video = window.app.session.project.timeline(id).unwrap().video;
            let probe = crate::project_panel::ProbeInfo {
                seconds: Some(30.0),
                ..Default::default()
            };
            window.app.durations.insert(video.0, probe);
        }
        window.app.show_panel(Panel::Project);
        window.app.show_panel(viewer);
        let _ = window.settle();
        let viewer_body = body(&window, viewer);
        let place = Rect::from_center_size(viewer_body.center(), egui::vec2(320.0, 160.0));
        window
            .app
            .apply_dock(vec![craft_behavior::dock::Action::float(
                Panel::Metadata,
                place,
            )]);
        let _ = window.settle();
        let over = body(&window, Panel::Metadata).intersect(viewer_body);
        assert!(over.width() > 100.0, "{over:?}");
        // A sound (a track) or a picture (a slide).
        let row = row_of(&window, file);
        let project = |window: &Window| serde_json::to_string(&window.app.session.project).unwrap();
        let before = project(&window);
        let _ = window.drag(row, over.center());
        assert_eq!(
            project(&window),
            before,
            "{viewer:?}: dropped on the floating panel"
        );
        let beside = egui::pos2(viewer_body.left() + 220.0, viewer_body.bottom() - 30.0);
        assert!(!over.contains(beside));
        let _ = window.drag(row, beside);
        assert_ne!(project(&window), before, "{viewer:?}: dropped beside it");
    }
}
