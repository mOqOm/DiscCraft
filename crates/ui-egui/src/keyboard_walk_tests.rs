//! M6.1445: the window with the keyboard alone, through every dialog that opens from a command and the main panels: where
//! the keyboard starts, the round of Tab and Shift+Tab inside a dialog, that what has the keyboard is marked, Enter for
//! the default button and Esc to cancel, where the keyboard goes when the dialog closes, and that typing runs none of
//! the window's shortcuts.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::BTreeSet;

use egui::accesskit::Role;
use egui::{Key, Modifiers};
use serde_json::json;

use crate::actions::Action;
use crate::app::Selection;
use crate::ui_test::Window;
use crate::workspace::Panel;

/// What the window holds: a timeline of a video (its file not there), a menu with a button.
#[derive(Clone, Copy)]
struct Setup {
    timeline: disccraft_project::TimelineId,
    menu: disccraft_project::MenuId,
    asset: disccraft_project::AssetId,
}

/// A window of [`Setup`] that tells assistive technology what it draws (the keyboard's place is read from it), its
/// keys read by the UI runtime before each pass as the app has it (the ring of the keyboard shows after a key).
fn window() -> (Window, Setup) {
    let mut window = Window::new();
    window.ctx.enable_accesskit();
    window.runtime_keys = true;
    let timeline = window.timeline_with_video();
    let made = window.run("menu.create", json!({ "name": "Main Menu" }));
    let menu = made["menu"].as_u64().unwrap();
    let _ = window.run("menu.addButton", json!({ "menu": menu, "label": "Play" }));
    let _ = window.settle();
    let asset = *window.app.session.project.assets.keys().next().unwrap();
    let setup = Setup {
        timeline: disccraft_project::TimelineId(timeline),
        menu: disccraft_project::MenuId(menu),
        asset,
    };
    (window, setup)
}

/// What has the keyboard, as assistive technology is told of it.
#[derive(Clone, Debug, PartialEq)]
struct Stop {
    id: egui::accesskit::NodeId,
    name: String,
    role: Role,
    rect: egui::Rect,
}

/// What has the keyboard now.
fn stop(window: &Window) -> Option<Stop> {
    let focused = window.ctx.memory(|memory| memory.focused())?;
    let id = window
        .told_focus
        .unwrap_or(egui::accesskit::NodeId::from(focused.value()));
    let node = window
        .told()
        .iter()
        .find(|(node, _)| *node == id)
        .map(|(_, node)| node);
    let name = node.map_or_else(String::new, |node| {
        [node.label(), node.value()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ")
    });
    let rect = node
        .and_then(|node| node.bounds())
        .map_or(egui::Rect::NOTHING, |bounds| {
            egui::Rect::from_min_max(
                egui::pos2(bounds.x0 as f32, bounds.y0 as f32),
                egui::pos2(bounds.x1 as f32, bounds.y1 as f32),
            )
        });
    let role = node.map_or(Role::Unknown, |node| node.role());
    Some(Stop {
        id,
        name,
        role,
        rect,
    })
}

/// Whether a modal dialog is open (a Craft one).
fn modal_open(window: &Window) -> bool {
    craft_ui::runtime::overlay::any_open(&window.ctx, craft_ui::runtime::overlay::OpenFilter::Modal)
}

/// The outlines drawn over `rect` or around it (a ring, a field's frame): where and in what colour.
fn outlines_at(window: &Window, rect: egui::Rect) -> BTreeSet<[i32; 8]> {
    window
        .outlines
        .iter()
        .filter(|(line, _)| line.intersects(rect) && rect.expand(30.0).contains_rect(*line))
        .map(|(line, colour)| {
            let [r, g, b, a] = colour.to_array();
            [
                line.min.x.round() as i32,
                line.min.y.round() as i32,
                line.max.x.round() as i32,
                line.max.y.round() as i32,
                i32::from(r),
                i32::from(g),
                i32::from(b),
                i32::from(a),
            ]
        })
        .collect()
}

/// What the Enter of a dialog does with what it opens with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Enter {
    /// Its default button: it closes.
    Closes,
    /// Nothing: its default button is grey (an Add Track dialog with nothing to add).
    StaysOpen,
}

/// A dialog: what it is called here, its area (`widgets::dialog`), how it is opened, what Enter does.
struct Dialog {
    name: &'static str,
    area: &'static str,
    open: fn(&mut Window, Setup),
    enter: Enter,
}

/// Runs `action` as its menu row does, and lets the window settle.
fn act(window: &mut Window, action: Action) {
    window.app.queued_actions.push(action);
    let _ = window.settle();
}

/// Every dialog a command of the window opens with the project of [`window`], and the start screen's.
fn dialogs() -> Vec<Dialog> {
    use Enter::{Closes, StaysOpen};
    let dialog = |name, area, open, enter| Dialog {
        name,
        area,
        open,
        enter,
    };
    vec![
        dialog(
            "About",
            "about_disccraft",
            |w, _| act(w, Action::About),
            Closes,
        ),
        dialog(
            "Preferences",
            "prefs_window",
            |w, _| act(w, Action::Preferences),
            Closes,
        ),
        dialog(
            "Audio Hardware Settings",
            "audio_hardware_dialog",
            |w, _| {
                act(w, Action::Preferences);
                w.app.audio_hardware = Some(crate::prefs::AudioHardware::default());
                let _ = w.settle();
            },
            Closes,
        ),
        dialog(
            "Reset Warning Dialogs",
            "reset_warnings_dialog",
            |w, _| {
                act(w, Action::Preferences);
                w.app.reset_warnings = Some(crate::prefs::ResetWarnings {
                    ticked: vec![(crate::prefs::HiddenWarning::DvdFeatures, true)],
                });
                let _ = w.settle();
            },
            Closes,
        ),
        dialog(
            "New Project",
            "new_project",
            |w, _| act(w, Action::NewProject),
            Closes,
        ),
        dialog(
            "Project Settings",
            "new_project",
            |w, _| act(w, Action::ProjectSettings),
            Closes,
        ),
        dialog(
            "Disc User Operations",
            "user_ops_dialog",
            |w, _| act(w, Action::DiscUserOps),
            Closes,
        ),
        dialog(
            "System Compatibility Report",
            "system_report",
            |w, _| act(w, Action::SystemReport),
            Closes,
        ),
        dialog(
            "Edit Quality Presets",
            "quality_presets_dialog",
            |w, _| act(w, Action::EditQualityPresets),
            Closes,
        ),
        dialog(
            "Playlist Name",
            "playlist_name_dialog",
            |w, _| act(w, Action::NewPlaylist),
            Closes,
        ),
        dialog(
            "New Folder Name",
            "folder_name_dialog",
            |w, _| {
                w.app.active_panel = Some(Panel::Project);
                act(w, Action::NewFolder);
            },
            Closes,
        ),
        dialog(
            "Create Disc Label",
            "disc_label",
            |w, _| act(w, Action::CreateDiscLabel),
            Closes,
        ),
        dialog(
            "New Workspace",
            "new_workspace",
            |w, _| {
                w.app.new_workspace = Some(String::from("Mine"));
                let _ = w.settle();
            },
            Closes,
        ),
        dialog(
            "Interpret Footage",
            "interpret_footage_dialog",
            |w, s| {
                w.app.select(Selection::Asset(s.asset));
                act(w, Action::InterpretFootage);
            },
            Closes,
        ),
        dialog(
            "Transcode Settings",
            "transcode_settings_dialog",
            |w, s| {
                w.app.select(Selection::Asset(s.asset));
                act(w, Action::TranscodeSettings);
            },
            Closes,
        ),
        dialog(
            "Add Chapter Points at Interval",
            "chapter_interval",
            |w, s| {
                w.app.select(Selection::Timeline(s.timeline));
                act(w, Action::AddChapterPointsAtInterval);
            },
            Closes,
        ),
        dialog(
            "Timeline User Operations",
            "user_ops_dialog",
            |w, s| {
                w.app.select(Selection::Timeline(s.timeline));
                act(w, Action::SetTimelineUserOps);
            },
            Closes,
        ),
        dialog(
            "Timeline Color Set",
            "timeline_color_set_dialog",
            |w, s| {
                w.app.timeline_color_set_dialog = Some(s.timeline);
                let _ = w.settle();
            },
            Closes,
        ),
        dialog(
            "Add Audio Track",
            "track_dialog",
            |w, s| {
                w.app.select(Selection::Timeline(s.timeline));
                act(w, Action::AddAudioTrack);
            },
            StaysOpen,
        ),
        dialog(
            "Add Subtitle Track",
            "track_dialog",
            |w, s| {
                w.app.select(Selection::Timeline(s.timeline));
                act(w, Action::AddSubtitleTrack);
            },
            StaysOpen,
        ),
        dialog(
            "Menu Color Set",
            "color_set_dialog",
            |w, s| {
                w.app.select(Selection::Menu(s.menu));
                act(w, Action::EditMenuColorSet);
            },
            Closes,
        ),
        dialog(
            "Menu User Operations",
            "user_ops_dialog",
            |w, s| {
                w.app.select(Selection::Menu(s.menu));
                act(w, Action::SetMenuUserOps);
            },
            Closes,
        ),
        dialog(
            "Set End Action",
            "link_dialog",
            |w, s| {
                w.app.select(Selection::Menu(s.menu));
                act(w, Action::SetMenuEnd);
            },
            Closes,
        ),
        dialog(
            "Specify Link",
            "link_dialog",
            |w, s| {
                w.app.select(Selection::Menu(s.menu));
                w.app.selected_buttons = vec![0];
                act(w, Action::SpecifyLink);
            },
            Closes,
        ),
        dialog(
            "Drop Shadow",
            "shadow_dialog",
            |w, s| {
                w.app.select(Selection::Menu(s.menu));
                w.app.selected_buttons = vec![0];
                act(w, Action::DropShadow);
            },
            Closes,
        ),
        dialog(
            "New Guide",
            "guide_dialog",
            |w, s| {
                w.app.select(Selection::Menu(s.menu));
                w.app.show_panel(Panel::MenuViewer);
                let _ = w.settle();
                act(w, Action::NewGuide);
            },
            Closes,
        ),
        dialog(
            "Delete Timeline",
            "confirm_timeline_removal",
            |w, s| {
                w.app.select(Selection::Timeline(s.timeline));
                w.app.active_panel = Some(Panel::Project);
                act(w, Action::Clear);
            },
            Closes,
        ),
        dialog(
            "Save Changes",
            "confirm_save",
            |w, _| act(w, Action::CloseProject),
            Closes,
        ),
        dialog(
            "Non-DVD Feature Warning",
            "dvd_features_prompt",
            |w, _| {
                w.app.dvd_features_prompt = Some(false);
                let _ = w.settle();
            },
            Closes,
        ),
        dialog(
            "Fix Gaps",
            "gaps_told",
            |w, _| {
                w.app.gaps_told = Some(false);
                let _ = w.settle();
            },
            Closes,
        ),
        dialog(
            "Start screen",
            "welcome",
            |w, _| {
                w.app.welcome.open = true;
                let _ = w.settle();
            },
            Closes,
        ),
    ]
}

/// The project as far as a dialog's answer changes it: its items and its undo steps.
fn project_print(window: &Window) -> (usize, usize, usize, usize, usize, Vec<&'static str>) {
    let project = &window.app.session.project;
    (
        project.timelines.len(),
        project.menus.len(),
        project.playlists.len(),
        project.folders.len(),
        project.assets.len(),
        window.app.session.undo_labels().to_vec(),
    )
}

/// What the keyboard finds in each dialog: it starts inside on its first field (or its default button, or the first
/// control); Tab goes round what it holds, every stop inside it and marked while it has the keyboard, no text a stop,
/// back to the first; Shift+Tab goes round the other way.
#[test]
fn the_keyboard_goes_round_every_dialog() {
    let mut problems = Vec::new();
    for dialog in dialogs() {
        let (mut window, setup) = window();
        (dialog.open)(&mut window, setup);
        let name = dialog.name;
        let Some(frame) = crate::widgets::dialog_shown(&window.ctx, dialog.area) else {
            problems.push(format!("{name}: did not open"));
            continue;
        };
        let inside = |stop: &Stop| {
            stop.rect == egui::Rect::NOTHING || frame.expand(2.0).contains_rect(stop.rect)
        };
        match stop(&window) {
            Some(first) if !inside(&first) => {
                problems.push(format!("{name}: starts outside, on {first:?}"));
            }
            None if dialog.enter == Enter::Closes => {
                problems.push(format!("{name}: nothing has the keyboard when it opens"));
            }
            _ => {}
        }
        let mut stops: Vec<Stop> = Vec::new();
        let mut marks: Vec<BTreeSet<[i32; 8]>> = Vec::new();
        let mut round = false;
        for _ in 0..40 {
            let _ = window.press(Key::Tab, Modifiers::NONE);
            let Some(now) = stop(&window) else {
                problems.push(format!(
                    "{name}: Tab left nothing with the keyboard after {:?}",
                    stops.last()
                ));
                break;
            };
            // What was drawn around the last stop while it had the keyboard and is not now: its mark.
            if let (Some(last), Some(marked)) = (stops.last(), marks.last()) {
                let after = outlines_at(&window, last.rect);
                if marked.difference(&after).next().is_none() {
                    problems.push(format!(
                        "{name}: no mark on {} ({:?})",
                        last.name, last.role
                    ));
                }
            }
            if stops.first().is_some_and(|first| first.id == now.id) {
                round = true;
                break;
            }
            if !inside(&now) {
                problems.push(format!("{name}: Tab went out, to {now:?}"));
                break;
            }
            if now.role == Role::Label {
                problems.push(format!("{name}: a text is a stop of Tab: {}", now.name));
            }
            if stops.iter().any(|seen| seen.id == now.id) {
                problems.push(format!(
                    "{name}: Tab came back to {} before the round was over",
                    now.name
                ));
                break;
            }
            marks.push(outlines_at(&window, now.rect));
            stops.push(now);
        }
        if !round {
            let names: Vec<_> = stops
                .iter()
                .map(|stop| (stop.name.clone(), stop.role))
                .collect();
            problems.push(format!("{name}: Tab did not go round: {names:?}"));
            continue;
        }
        // The other way: from the first stop, Shift+Tab goes to the last, then back through them.
        for expected in stops.iter().rev().take(3) {
            let _ = window.press(Key::Tab, Modifiers::SHIFT);
            let now = stop(&window);
            if now.as_ref().map(|now| now.id) != Some(expected.id) {
                problems.push(format!(
                    "{name}: Shift+Tab went to {now:?}, not {}",
                    expected.name
                ));
                break;
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// Enter answers each dialog with its default button (OK, Close, Yes) while the keyboard is where the dialog put it, a
/// field included, and Esc closes each one without changing the project.
#[test]
fn enter_and_escape_answer_every_dialog() {
    let mut problems = Vec::new();
    for dialog in dialogs() {
        let name = dialog.name;
        for key in [Key::Escape, Key::Enter] {
            let (mut window, setup) = window();
            (dialog.open)(&mut window, setup);
            if crate::widgets::dialog_shown(&window.ctx, dialog.area).is_none() {
                problems.push(format!("{name}: did not open"));
                break;
            }
            let before = project_print(&window);
            let _ = window.press(key, Modifiers::NONE);
            let _ = window.settle();
            let open = crate::widgets::dialog_shown(&window.ctx, dialog.area).is_some();
            match key {
                Key::Escape if open => problems.push(format!("{name}: Esc left it open")),
                Key::Escape if project_print(&window) != before => {
                    problems.push(format!("{name}: Esc changed the project"));
                }
                Key::Enter if open && dialog.enter == Enter::Closes => {
                    problems.push(format!("{name}: Enter left it open"));
                }
                Key::Enter if !open && dialog.enter == Enter::StaysOpen => {
                    problems.push(format!(
                        "{name}: Enter closed it, though its default button is grey"
                    ));
                }
                _ => {}
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// The names of the project's playlists, in order.
fn playlist_names(window: &Window) -> Vec<String> {
    let mut names: Vec<String> = window
        .app
        .session
        .project
        .playlists
        .values()
        .map(|list| list.name.clone())
        .collect();
    names.sort();
    names
}

/// Enter in a dialog's field is its OK, with what was typed: a playlist and a guide are made with the name and the place
/// typed; the Enter that confirms what an input method converted stays in the field.
#[test]
fn enter_in_a_field_is_the_dialogs_ok() {
    let (mut window, _) = window();
    act(&mut window, Action::NewPlaylist);
    let _ = window.press(Key::A, Modifiers::COMMAND);
    let _ = window.pass(vec![egui::Event::Text("Extras".to_owned())]);
    let _ = window.press(Key::Enter, Modifiers::NONE);
    assert_eq!(playlist_names(&window), ["Extras"]);
    assert!(crate::widgets::dialog_shown(&window.ctx, "playlist_name_dialog").is_none());

    // With an input method: the Enter of the conversion is the field's, the next one the dialog's.
    act(&mut window, Action::NewPlaylist);
    let _ = window.press(Key::A, Modifiers::COMMAND);
    let preedit = |text: &str, range| {
        egui::Event::Ime(egui::ImeEvent::Preedit {
            text: text.to_owned(),
            active_range_chars: range,
        })
    };
    let enter = |pressed| egui::Event::Key {
        key: Key::Enter,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    let _ = window.pass(vec![preedit("おまけ", Some(0..3))]);
    let _ = window.pass(vec![
        preedit("", None),
        egui::Event::Ime(egui::ImeEvent::Commit("おまけ".to_owned())),
        enter(true),
        enter(false),
    ]);
    let _ = window.settle();
    assert!(
        crate::widgets::dialog_shown(&window.ctx, "playlist_name_dialog").is_some(),
        "the Enter that converts closed the dialog"
    );
    let _ = window.press(Key::Enter, Modifiers::NONE);
    assert_eq!(playlist_names(&window), ["Extras", "おまけ"]);

    // A number field: the guide at the place typed.
    let menu = *window.app.session.project.menus.keys().next().unwrap();
    window.app.select(Selection::Menu(menu));
    window.app.show_panel(Panel::MenuViewer);
    let _ = window.settle();
    let guides = window
        .app
        .session
        .project
        .menu(menu)
        .unwrap()
        .guides
        .clone();
    act(&mut window, Action::NewGuide);
    let _ = window.press(Key::A, Modifiers::COMMAND);
    let _ = window.pass(vec![egui::Event::Text("120".to_owned())]);
    let _ = window.press(Key::Enter, Modifiers::NONE);
    assert!(crate::widgets::dialog_shown(&window.ctx, "guide_dialog").is_none());
    let now = &window.app.session.project.menu(menu).unwrap().guides;
    assert_eq!(now.len(), guides.len() + 1, "{now:?}");
    assert_eq!(now.last().map(|guide| guide.position), Some(120), "{now:?}");
}

/// The keyboard goes back where it was when a dialog opened from a key closes, by Esc or by Enter: to the Timeline
/// Viewer's timeline (Ctrl+F6 to it), to a row of the Project panel.
#[test]
fn the_keyboard_comes_back_where_it_was() {
    let (mut window, setup) = window();
    window.app.select(Selection::Timeline(setup.timeline));
    let _ = window.settle();
    let mut canvas = None;
    for _ in 0..12 {
        let _ = window.press(Key::F6, Modifiers::COMMAND);
        if let Some(now) =
            stop(&window).filter(|now| now.role == Role::Group && now.name.starts_with("main"))
        {
            canvas = Some(now);
            break;
        }
    }
    let canvas = canvas.expect("Ctrl+F6 reaches the timeline");
    let mut problems = Vec::new();
    for (action, key) in [
        (Action::Preferences, Key::Escape),
        (Action::About, Key::Escape),
        (Action::NewPlaylist, Key::Escape),
        (Action::NewPlaylist, Key::Enter),
        (Action::AddChapterPointsAtInterval, Key::Enter),
    ] {
        match action.trigger() {
            Some(crate::actions::Trigger::Key(shortcut)) => {
                let _ = window.press(shortcut.logical_key, shortcut.modifiers);
            }
            _ => act(&mut window, action),
        }
        if !modal_open(&window) {
            problems.push(format!("{action:?} did not open"));
            continue;
        }
        let _ = window.press(key, Modifiers::NONE);
        let now = stop(&window);
        if now.as_ref().map(|now| now.id) != Some(canvas.id) {
            problems.push(format!(
                "{action:?} closed by {key:?}: the keyboard is on {now:?}"
            ));
        }
    }

    // A row of the Project panel, the one chosen.
    window.app.select(Selection::Menu(setup.menu));
    let _ = window.settle();
    let row = window
        .told()
        .iter()
        .find(|(_, node)| {
            matches!(node.role(), Role::TreeItem | Role::ListItem)
                && node
                    .label()
                    .is_some_and(|label| label.starts_with("Main Menu"))
        })
        .map(|(id, _)| *id)
        .expect("the menu's row");
    window.ask_of(row, egui::accesskit::Action::Focus);
    let on_row = stop(&window).expect("the row has the keyboard");
    let _ = window.press(Key::K, Modifiers::COMMAND);
    assert!(modal_open(&window), "Ctrl+K opens Preferences");
    let _ = window.press(Key::Escape, Modifiers::NONE);
    let now = stop(&window);
    if now.as_ref().map(|now| now.id) != Some(on_row.id) {
        problems.push(format!(
            "Preferences from a row: the keyboard is on {now:?}"
        ));
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// Typing in a dialog's field runs none of the window's keys: the tools' letters, Space (Play), Delete, the arrows and
/// Home / End, Ctrl+Z / Y / D and J / K / L edit the text, or do nothing; then Enter makes the playlist with it.
#[test]
fn typing_in_a_dialog_runs_no_shortcut() {
    let (mut window, setup) = window();
    window.app.select(Selection::Timeline(setup.timeline));
    window.app.show_panel(Panel::TimelineViewer);
    window.app.active_panel = Some(Panel::TimelineViewer);
    let _ = window.settle();
    act(&mut window, Action::NewPlaylist);
    let before = project_print(&window);
    let tool = window.app.tool;
    let _ = window.press(Key::A, Modifiers::COMMAND);
    let _ = window.pass(vec![egui::Event::Text("v".to_owned())]);
    for (key, modifiers) in [
        (Key::Space, Modifiers::NONE),
        (Key::Delete, Modifiers::NONE),
        (Key::ArrowLeft, Modifiers::NONE),
        (Key::ArrowRight, Modifiers::NONE),
        (Key::Home, Modifiers::NONE),
        (Key::End, Modifiers::NONE),
        (Key::Z, Modifiers::COMMAND),
        (Key::Y, Modifiers::COMMAND),
        (Key::D, Modifiers::COMMAND),
    ] {
        let _ = window.press(key, modifiers);
    }
    for text in ["a", "t", " ", "j", "k", "l", "*", ",", "."] {
        let _ = window.pass(vec![egui::Event::Text(text.to_owned())]);
    }
    let _ = window.settle();
    assert!(crate::widgets::dialog_shown(&window.ctx, "playlist_name_dialog").is_some());
    assert_eq!(
        project_print(&window),
        before,
        "a key typed changed the project"
    );
    assert_eq!(window.app.tool, tool, "a letter typed chose a tool");
    assert!(!window.app.is_playing(), "a key typed played");
    let _ = window.press(Key::Enter, Modifiers::NONE);
    assert_eq!(playlist_names(&window), ["vat jkl*,."]);
}

/// Preferences' pages are a list as the panels' are: one stop of Tab, ↓ chooses the next page, the row with the keyboard
/// is outlined, and Esc closes the dialog from it.
#[test]
fn preferences_pages_are_a_list() {
    let (mut window, _) = window();
    act(&mut window, Action::Preferences);
    let mut on_list = None;
    for _ in 0..6 {
        let _ = window.press(Key::Tab, Modifiers::NONE);
        if let Some(now) = stop(&window).filter(|now| now.role == Role::ListItem) {
            on_list = Some(now);
            break;
        }
    }
    let row = on_list.expect("Tab reaches the list of pages");
    assert!(row.name.starts_with(crate::i18n::tl!("General")), "{row:?}");
    assert!(
        window
            .focus_marks
            .iter()
            .any(|mark| mark.intersects(row.rect)),
        "the row is outlined"
    );
    let _ = window.press(Key::ArrowDown, Modifiers::NONE);
    assert_eq!(
        window.app.prefs.category,
        crate::prefs::PrefsCategory::ALL[1]
    );
    let _ = window.press(Key::Tab, Modifiers::NONE);
    assert_ne!(
        stop(&window).map(|now| now.role),
        Some(Role::ListItem),
        "Tab leaves the list"
    );
    let _ = window.press(Key::Tab, Modifiers::SHIFT);
    assert_eq!(
        stop(&window).map(|now| now.role),
        Some(Role::ListItem),
        "Shift+Tab comes back to it"
    );
    let _ = window.press(Key::Escape, Modifiers::NONE);
    assert!(
        crate::widgets::dialog_shown(&window.ctx, "prefs_window").is_none(),
        "Esc closes Preferences"
    );
}

/// Whether `stop` is the window's keys: a stop with no size and no name that the UI runtime keeps in the order of Tab
/// (`host_canvas`, M9.54).
fn window_keys(stop: &Stop) -> bool {
    stop.role == Role::Unknown && stop.name.is_empty()
}

/// Tab goes round the whole window, through every panel: back to where it began, no text a stop of its own, and every
/// stop in sight marked while it has the keyboard: a column's heading, a button drawn as a picture (a panel's menu, a
/// group's triangle), a row, and (M6.1454) the menu bar, the dock's tabs and the grips of its groups, which the UI
/// runtime marks. Each control of Properties below the panel's edge is scrolled into sight: a text or number field
/// (M6.1445), and (M6.1454) a combo box, a check box, a button, a colour well.
#[test]
fn the_keyboard_goes_round_the_panels() {
    let (mut window, setup) = window();
    window.app.select(Selection::Timeline(setup.timeline));
    let _ = window.settle();
    let mut problems = Vec::new();
    let mut stops: Vec<Stop> = Vec::new();
    let mut marks: Vec<BTreeSet<[i32; 8]>> = Vec::new();
    let mut round = false;
    for _ in 0..300 {
        let _ = window.press(Key::Tab, Modifiers::NONE);
        let Some(now) = stop(&window) else {
            problems.push(format!(
                "Tab left nothing with the keyboard after {:?}",
                stops.last()
            ));
            break;
        };
        if let (Some(last), Some(marked)) = (stops.last(), marks.last()) {
            let shown = last.rect.area() > 1.0;
            let after = outlines_at(&window, last.rect);
            if shown && marked.difference(&after).next().is_none() {
                problems.push(format!("no mark on {} ({:?})", last.name, last.role));
            }
        }
        if stops.first().is_some_and(|first| first.id == now.id) {
            round = true;
            break;
        }
        if stops.iter().any(|seen| seen.id == now.id) {
            problems.push(format!(
                "Tab came back to {} before the round was over",
                now.name
            ));
            break;
        }
        if now.role == Role::Label {
            problems.push(format!("a text is a stop of Tab: {}", now.name));
        }
        if !window_keys(&now) && now.rect.area() < 1.0 {
            problems.push(format!(
                "{} has the keyboard out of sight: {:?}",
                now.name, now.rect
            ));
        }
        marks.push(outlines_at(&window, now.rect));
        stops.push(now);
    }
    assert!(round, "Tab did not go round: {} stops", stops.len());
    for role in [
        Role::ColumnHeader,
        Role::TreeItem,
        Role::Group,
        Role::ListItem,
    ] {
        assert!(
            stops.iter().any(|stop| stop.role == role),
            "Tab came to no {role:?}"
        );
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// A column's heading sorts by Enter, as by a click.
#[test]
fn a_columns_heading_sorts_by_key() {
    let (mut window, _) = window();
    let mut headings = 0;
    for _ in 0..80 {
        let _ = window.press(Key::Tab, Modifiers::NONE);
        if stop(&window).is_some_and(|now| now.role == Role::ColumnHeader) {
            headings += 1;
            if headings == 2 {
                break;
            }
        }
    }
    assert_eq!(
        headings, 2,
        "Tab reaches the Project panel's second heading"
    );
    let _ = window.press(Key::Enter, Modifiers::NONE);
    let sort = window.app.table_sorts.get("project_grid").copied();
    assert_eq!(sort.map(|sort| sort.column), Some(1), "{sort:?}");
}

/// M6.1554: a dialog that never takes the keyboard (Build Progress) and closes by itself does not leave it on the dock's
/// splitter between the Tools panel and the panels, ringed by craft-ui round the gaps between the panels, as it did after a
/// combo box of Properties had it (opened with the mouse, closed with Esc). One that takes the keyboard (About) still
/// gives it back to the combo box.
#[test]
fn a_dialog_without_the_keyboard_leaves_none_on_the_dock() {
    let (mut window, setup) = window();
    window.app.show_panel(Panel::Properties);
    window.app.select(Selection::Timeline(setup.timeline));
    let _ = window.settle();
    let label = window
        .shown
        .iter()
        .find(|(text, _)| text == crate::i18n::tl!("End Action:"))
        .map(|(_, rect)| *rect)
        .expect("the End Action row");
    let combo = window
        .shown
        .iter()
        .find(|(_, rect)| {
            (rect.center().y - label.center().y).abs() < 4.0 && rect.min.x > label.max.x
        })
        .map(|(_, rect)| rect.center())
        .expect("its combo box");
    let _ = window.click_at(combo, egui::PointerButton::Primary);
    let _ = window.press(Key::Escape, Modifiers::NONE);
    let on_combo = stop(&window).expect("the combo box has the keyboard");
    assert_eq!(on_combo.role, Role::ComboBox, "{on_combo:?}");
    let splitter = window
        .told()
        .iter()
        .filter(|(_, node)| node.role() == Role::Splitter)
        .filter_map(|(_, node)| node.bounds())
        .map(|bounds| {
            egui::Rect::from_min_max(
                egui::pos2(bounds.x0 as f32, bounds.y0 as f32),
                egui::pos2(bounds.x1 as f32, bounds.y1 as f32),
            )
        })
        .max_by(|a, b| a.width().total_cmp(&b.width()))
        .expect("the dock's splitters");
    let before = outlines_at(&window, splitter);

    act(&mut window, Action::About);
    assert!(modal_open(&window), "About opens");
    window.app.about_open = false;
    let _ = window.settle();
    assert_eq!(
        stop(&window).map(|now| now.id),
        Some(on_combo.id),
        "after About"
    );

    window.app.build_job.begin();
    let _ = window.settle();
    assert!(modal_open(&window), "the Build Progress dialog opens");
    window.app.build_job = crate::build_panel::BuildJob::default();
    let _ = window.settle();
    let now = stop(&window);
    assert!(
        now.as_ref().is_none_or(|now| now.role != Role::Splitter),
        "the keyboard is on {now:?}"
    );
    let after = outlines_at(&window, splitter);
    assert!(
        after.difference(&before).next().is_none(),
        "a ring round the splitter {splitter:?}: {:?}",
        after.difference(&before).collect::<Vec<_>>()
    );
}
