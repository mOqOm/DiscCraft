//! M6.697: one thing the user does in the window is one Edit ▸ Undo, however many commands it runs. Each test does
//! one gesture, then one undo brings the project back as it was before it (the saved form compared), and one redo
//! as it was after it.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use craft_dialogs::{Answer, Request};
use std::path::PathBuf;

use crate::ui_test::Window;

/// The project as it would be saved.
fn saved(window: &Window) -> String {
    disccraft_project::to_json(&window.app.session.project).unwrap()
}

/// Does `gesture` in `window` and checks it is one undo step: one undo is the project before it, one redo the
/// project after it. Gives the label of the step.
fn one_step(window: &mut Window, gesture: impl FnOnce(&mut Window)) -> &'static str {
    let before = saved(window);
    let steps = window.app.session.undo_depth();
    gesture(window);
    let after = saved(window);
    assert_ne!(after, before, "the gesture changed the project");
    assert_eq!(
        window.app.session.undo_depth(),
        steps + 1,
        "one step: {:?}",
        window.app.session.undo_labels()
    );
    let label = window.app.session.undo_label().unwrap();
    window.app.undo();
    let _ = window.settle();
    assert_eq!(saved(window), before, "one undo takes it all back");
    window.app.redo();
    let _ = window.settle();
    assert_eq!(saved(window), after, "one redo does it all again");
    label
}

/// A window whose file dialogs answer with `paths`.
fn window_answering(paths: Vec<PathBuf>) -> Window {
    let mut window = Window::new();
    window.answer_dialogs(move |request: &Request| match request {
        Request::File(_) => Answer::Paths(paths.clone()),
        Request::Message(_) => Answer::Cancelled,
    });
    window
}

/// File ▸ Import ▸ Asset… with several files chosen: they come in as one step (each file was a step).
#[test]
fn files_imported_together_are_one_step() {
    let dir = disccraft_test_support::TempDir::new("undo-import").unwrap();
    let files = crate::sweep_tests::write_files(&dir, false);
    assert!(files.len() >= 3, "{files:?}");
    let mut window = window_answering(files.clone());
    let label = one_step(&mut window, |window| {
        window.app.import_assets();
        let _ = window.settle();
    });
    assert_eq!(label, "Import Asset");
    assert_eq!(window.app.session.project.assets.len(), files.len());
}

/// Files dropped on the window together come in as one step.
#[test]
fn files_dropped_together_are_one_step() {
    let dir = disccraft_test_support::TempDir::new("undo-drop").unwrap();
    let files = crate::sweep_tests::write_files(&dir, false);
    let mut window = Window::new();
    let _ = window.settle();
    let _ = one_step(&mut window, |window| {
        let _ = window.drop_files(&files);
    });
    assert!(window.app.session.project.assets.len() >= 2);
}

/// File ▸ Import ▸ Menu… makes the menu, and the Title button and First Play play it when they were not set: one
/// step (they were three). Saving and the autosave in between change nothing about it.
#[test]
fn a_menu_imported_with_what_it_sets_is_one_step() {
    let dir = disccraft_test_support::TempDir::new("undo-menu").unwrap();
    let psd = dir.join("Menu.psd");
    let side = |left: u32| {
        let mut rgba = vec![0_u8; 320 * 240 * 4];
        for y in 150..180 {
            for x in left..left + 60 {
                let at = ((y * 320 + x) * 4) as usize;
                rgba[at..at + 4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
        rgba
    };
    disccraft_photo::write_layered_psd(
        &psd,
        320,
        240,
        &[
            disccraft_photo::PsdLayer::Raster {
                name: "Background".to_owned(),
                rgba: vec![40; 320 * 240 * 4],
                visible: true,
            },
            disccraft_photo::PsdLayer::Group {
                name: "(+) Play".to_owned(),
                id: None,
                children: vec![disccraft_photo::PsdLayer::Raster {
                    name: "Text".to_owned(),
                    rgba: side(30),
                    visible: true,
                }],
            },
        ],
    )
    .unwrap();
    let mut window = window_answering(vec![psd]);
    window
        .app
        .recovery
        .set_interval(Some(std::time::Duration::from_millis(1)));
    let _ = window.settle();
    let before = saved(&window);
    let label = one_step(&mut window, |window| {
        window
            .app
            .import_menu_file(crate::menu_commands::MenuImport::Menu);
        let _ = window.settle();
    });
    assert_eq!(window.app.session.project.menus.len(), 1);
    let menu = *window.app.session.project.menus.keys().next().unwrap();
    let plays = disccraft_project::Link::Menu {
        id: menu,
        button: None,
    };
    assert_eq!(window.app.session.project.settings.first_play, plays);
    assert_eq!(window.app.session.project.settings.title_remote, plays);
    assert!(label.contains("Menu"), "{label}");

    // Saved, and autosaved over some passes: the step is still one undo away from the project before it.
    let project = dir.join("Saved.dcproj");
    window.app.session.save(Some(&project)).unwrap();
    for _ in 0..3 {
        let _ = window.settle();
    }
    window.app.undo();
    let _ = window.settle();
    assert_eq!(saved(&window), before);
    assert!(window.app.session.dirty, "the undo is a change to save");
}

/// M6.1453: a colour picked for a timeline's subtitle colour set in Properties is a step when its picker closes, and a
/// click on the anti-alias colour's check box at once. The edit waited while anything had the keyboard, and the colour
/// well keeps it after its picker closes (the window's arena holds egui's focus for a Craft control): the colour
/// changed only when a later gesture took the keyboard away, as a second step of that gesture, and a save before it
/// left the colour out.
#[test]
fn a_colour_sets_controls_are_a_step_at_once() {
    let mut window = Window::new();
    window.ctx.enable_accesskit();
    // Tall enough for the colour rows of Properties.
    window.resize(egui::vec2(1600.0, 1600.0));
    let timeline = disccraft_project::TimelineId(window.timeline_with_video());
    window.app.select(crate::app::Selection::Timeline(timeline));
    let _ = window.settle();
    // The middle of the first control in sight named `name` (or starting so): the top one, then the left one. (M9.182:
    // with FilmCraft f34bf135 the window tells the same controls at the same places in another order, and the first it
    // told was a colour row cut off at the panel's foot, 2.5 pixels of it in sight.)
    let centre = |window: &Window, name: &str| {
        let bounds = window
            .told()
            .iter()
            .filter(|(_, node)| node.label().is_some_and(|label| label.starts_with(name)))
            .filter_map(|(_, node)| node.bounds())
            .filter(|bounds| bounds.x1 - bounds.x0 > 2.0 && bounds.y1 - bounds.y0 > 2.0)
            .min_by(|one, other| {
                (one.y0, one.x0)
                    .partial_cmp(&(other.y0, other.x0))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .unwrap_or_else(|| panic!("no {name:?} in sight"));
        egui::pos2(
            ((bounds.x0 + bounds.x1) / 2.0) as f32,
            ((bounds.y0 + bounds.y1) / 2.0) as f32,
        )
    };
    let colors = |window: &Window| {
        window
            .app
            .session
            .project
            .timeline_subtitle_colors(timeline)
    };
    let was = colors(&window);
    let label = one_step(&mut window, |window| {
        let at = centre(window, "色:");
        let _ = window.click_at(at, egui::PointerButton::Primary);
        let at = centre(window, "Saturation");
        let _ = window.click_at(at - egui::vec2(30.0, 0.0), egui::PointerButton::Primary);
        let _ = window.press(egui::Key::Escape, egui::Modifiers::NONE);
    });
    assert!(label.contains("Color"), "{label}");
    assert_ne!(colors(&window), was, "the colour picked");
    let label = one_step(&mut window, |window| {
        let at = centre(window, "塗りと線からアンチエイリアスの色を作成");
        let _ = window.click_at(at, egui::PointerButton::Primary);
    });
    assert!(label.contains("Color"), "{label}");
    assert!(
        colors(&window).groups[0].antialias.is_some(),
        "{:?}",
        colors(&window)
    );
}

/// M6.1463: the two clicks of a double click that come in one pass of the window, as they do when the window is busy,
/// are done before anything else is pressed, by the pass the sweep looks at
/// ([`crate::sweep_tests::PASSES_AFTER_DOUBLE_CLICK`]): on **追加 →** (Add →) of a chapter playlist both add the chapter
/// and the next press adds nothing, on the chapter (on the left) the double click adds it once, on an entry (on the
/// right) it takes the entry out once. (The deep sweep saw "Add Chapter + Delete Entry" twice, for a double click after
/// one on Add →: Add →'s second click was done in the next gesture.)
#[test]
fn two_clicks_in_one_pass_are_done_before_the_next_press() {
    let mut window = Window::new();
    window.ctx.enable_accesskit();
    window.resize(egui::vec2(1600.0, 1000.0));
    // (Its first chapter is where it begins.)
    let timeline = window.timeline_with_video();
    let _ = window.run(
        "chapterplaylist.create",
        serde_json::json!({ "timeline": timeline, "name": "Highlights" }),
    );
    let id = *window
        .app
        .session
        .project
        .chapter_playlists
        .keys()
        .next()
        .unwrap();
    window
        .app
        .select(crate::app::Selection::ChapterPlaylist(id));
    window.app.chapter_playlist_picks = vec![0];
    window.app.chapter_playlist_pick = Some((id, 0));
    let _ = window.settle();
    let entries = |window: &Window| {
        window
            .app
            .session
            .project
            .chapter_playlist(id)
            .map_or(0, |list| list.chapters.len())
    };
    let bounds = window
        .told()
        .iter()
        .find(|(_, node)| node.label() == Some("追加 →"))
        .and_then(|(_, node)| node.bounds())
        .expect("追加 → in sight");
    let at = egui::pos2(
        ((bounds.x0 + bounds.x1) / 2.0) as f32,
        ((bounds.y0 + bounds.y1) / 2.0) as f32,
    );
    let button = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let _ = window.pass(vec![
        egui::Event::PointerMoved(at),
        button(true),
        button(false),
        button(true),
        button(false),
    ]);
    let mut after = vec![entries(&window)];
    for _ in 0..4 {
        let _ = window.pass(Vec::new());
        after.push(entries(&window));
    }
    // By the pass the sweep looks at.
    assert_eq!(
        after
            .get(crate::sweep_tests::PASSES_AFTER_DOUBLE_CLICK + 1)
            .copied(),
        Some(2),
        "both clicks, pass by pass: {after:?} {:?}",
        window.app.session.undo_labels()
    );
    // A press where nothing is.
    let _ = window.click_at(egui::pos2(800.0, 990.0), egui::PointerButton::Primary);
    assert_eq!(
        entries(&window),
        2,
        "{:?}",
        window.app.session.undo_labels()
    );
    // A double click on the chapter (on the left) adds it, one on an entry (on the right) takes it out: one step each.
    for (left, label) in [(true, "Add Chapter"), (false, "Delete Entry")] {
        let mut rows: Vec<_> = window
            .told()
            .iter()
            .filter(|(_, node)| node.label() == Some("チャプター 1"))
            .filter_map(|(_, node)| node.bounds())
            .collect();
        rows.sort_by(|a, b| a.x0.total_cmp(&b.x0));
        let row = if left { rows.first() } else { rows.last() };
        let row = *row.expect("the rows of the chapter");
        let at = egui::pos2(
            ((row.x0 + row.x1) / 2.0) as f32,
            ((row.y0 + row.y1) / 2.0) as f32,
        );
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let steps = window.app.session.undo_depth();
        let _ = window.pass(vec![
            egui::Event::PointerMoved(at),
            button(true),
            button(false),
            button(true),
            button(false),
        ]);
        for _ in 0..4 {
            let _ = window.pass(Vec::new());
        }
        let labels = window.app.session.undo_labels();
        assert_eq!(
            labels.get(steps..),
            Some(&[label][..]),
            "{left} {labels:?} {rows:?}"
        );
    }
}

/// M6.1463: a drag that starts on a check box of the property sheet (**スライドショーをオーディオの長さに合わせる**) and
/// ends on a tab of the window is at most one step (the deep sweep saw two "Slideshow Audio Settings").
#[test]
fn a_drag_from_a_check_box_is_one_step_at_most() {
    let mut window = Window::new();
    window.ctx.enable_accesskit();
    window.resize(egui::vec2(1600.0, 1000.0));
    let _ = window.run("slideshow.create", serde_json::json!({}));
    let id = *window.app.session.project.slideshows.keys().next().unwrap();
    window.app.select(crate::app::Selection::Slideshow(id));
    window.app.show_panel(crate::workspace::Panel::Properties);
    let _ = window.settle();
    let middle = |bounds: egui::accesskit::Rect| {
        egui::pos2(
            ((bounds.x0 + bounds.x1) / 2.0) as f32,
            ((bounds.y0 + bounds.y1) / 2.0) as f32,
        )
    };
    let from = window
        .told()
        .iter()
        .find(|(_, node)| node.label() == Some("スライドショーをオーディオの長さに合わせる"))
        .and_then(|(_, node)| node.bounds())
        .map(middle)
        .expect("the check box in sight");
    let to = window
        .told()
        .iter()
        .filter(|(_, node)| node.role() == egui::accesskit::Role::Tab)
        .filter_map(|(_, node)| node.bounds())
        .map(middle)
        .find(|at| at.distance(from) > 100.0)
        .expect("a tab");
    let button = |at, pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let steps = window.app.session.undo_depth();
    // As the sweep drags: pressed, half way, the rest of the way, let go.
    let _ = window.pass(vec![egui::Event::PointerMoved(from), button(from, true)]);
    let _ = window.pass(vec![egui::Event::PointerMoved(from.lerp(to, 0.5))]);
    let _ = window.pass(vec![egui::Event::PointerMoved(to)]);
    let _ = window.pass(vec![button(to, false)]);
    let _ = window.settle();
    let labels = window.app.session.undo_labels();
    assert!(labels.len() <= steps + 1, "{:?}", labels.get(steps..));
}

/// M6.1463: the check boxes of a slide's sheet in Properties are done in the gesture that presses them, as the sweep
/// presses them (a click, then the pass that looks; a double click in one pass, then
/// [`crate::sweep_tests::PASSES_AFTER_DOUBLE_CLICK`] passes, then the pass that looks). A click there is done in the pass
/// after the one it came in, and a double click's second click two passes later still: with one pass between, the deep
/// sweep (seed 3) saw a double click on **手動で進める** give its second step to the next double click ("Set Slideshow
/// Manual Advance + Create Slide Subtitle"), and that one its own to the next.
#[test]
fn a_slides_check_boxes_are_done_in_their_gesture() {
    let dir = disccraft_test_support::TempDir::new("undo-slide-sheet").unwrap();
    let files = crate::sweep_tests::write_files(&dir, false);
    let picture = files
        .iter()
        .find(|file| file.extension().is_some_and(|extension| extension == "png"))
        .unwrap();
    let mut window = Window::new();
    window.ctx.enable_accesskit();
    // Tall enough for the whole of the slide's sheet in Properties (on the right).
    window.resize(egui::vec2(1600.0, 2400.0));
    let imported = window.run("asset.import", serde_json::json!({ "path": picture }));
    let asset = imported
        .get("asset")
        .and_then(serde_json::Value::as_u64)
        .or_else(|| {
            imported
                .as_object()
                .and_then(|object| object.values().find_map(serde_json::Value::as_u64))
        })
        .unwrap();
    let _ = window.run("slideshow.create", serde_json::json!({ "name": "Photos" }));
    let id = *window.app.session.project.slideshows.keys().next().unwrap();
    let _ = window.run(
        "slideshow.addSlide",
        serde_json::json!({ "slideshow": id, "asset": asset }),
    );
    window.app.select(crate::app::Selection::Slideshow(id));
    window.app.choose_slides(id, 0, &[0]);
    window.app.show_panel(crate::workspace::Panel::Properties);
    let _ = window.settle();
    let place = |window: &Window, name: &str| {
        let bounds = window
            .told()
            .iter()
            .filter(|(_, node)| {
                node.label() == Some(name) && node.role() == egui::accesskit::Role::CheckBox
            })
            .filter_map(|(_, node)| node.bounds())
            // In sight (one scrolled out of it is told with no height), in Properties.
            .find(|bounds| bounds.y1 - bounds.y0 >= 1.0 && bounds.x0 > 1300.0)
            .unwrap_or_else(|| panic!("{name} in sight in Properties"));
        egui::pos2(
            ((bounds.x0 + bounds.x1) / 2.0) as f32,
            ((bounds.y0 + bounds.y1) / 2.0) as f32,
        )
    };
    let button = |at, pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let mut seen = Vec::new();
    for (name, double) in [
        ("手動で進める", false),
        ("手動で進める", true),
        ("字幕を作成", false),
        ("名前", true),
        ("説明", true),
    ] {
        let at = place(&window, name);
        let steps = window.app.session.undo_depth();
        let mut events = vec![
            egui::Event::PointerMoved(at),
            button(at, true),
            button(at, false),
        ];
        if double {
            events.extend([button(at, true), button(at, false)]);
        }
        let mut by_pass = Vec::new();
        let _ = window.pass(events);
        by_pass.push(window.app.session.undo_depth() - steps);
        for _ in 0..4 {
            let _ = window.pass(Vec::new());
            by_pass.push(window.app.session.undo_depth() - steps);
        }
        seen.push((name, double, by_pass));
    }
    // The pass the sweep looks at: the second of a click, the one after the passes with nothing of a double click.
    for (name, double, by_pass) in &seen {
        let (looked, wanted) = if *double {
            (crate::sweep_tests::PASSES_AFTER_DOUBLE_CLICK + 1, 2)
        } else {
            (1, 1)
        };
        assert_eq!(
            by_pass[looked], wanted,
            "{name} (double {double}): steps by pass {by_pass:?}; {seen:?}"
        );
    }
}

/// M6.1473: the deep sweep's round trip saw Edit ▸ Undo after a double click on **ファーストプレイに設定** (a row's
/// context menu in the Project panel) leave the first play changed. The window was right: the sweep's double click (both
/// clicks in one pass) is two steps, the menu still drawn for a pass after the first click and its row then
/// **ファーストプレイをクリア** (a person's second click comes after the passes that close it), and two undos bring the
/// first play back. But one short of a full history the two steps leave it full, its oldest step dropped, and the sweep
/// took the difference of the depths (one) for the steps added: those the session counts as made tell two.
#[test]
fn a_double_click_on_set_as_first_play_is_two_steps_at_a_full_history() {
    use crate::app::Selection;
    use disccraft_project::{Link, MenuId};
    let mut window = Window::new();
    window.ctx.enable_accesskit();
    window.resize(egui::vec2(1600.0, 1000.0));
    let timeline = window.timeline_with_video();
    let menu = window.run("menu.create", serde_json::json!({ "name": "Start" }))["menu"]
        .as_u64()
        .unwrap();
    let playlist = window.run(
        "playlist.create",
        serde_json::json!({ "name": "All", "items": [timeline] }),
    )["playlist"]
        .as_u64()
        .unwrap();
    let _ = window.run(
        "nav.setFirstPlay",
        serde_json::json!({ "target": { "menu": menu } }),
    );
    // One short of a full history.
    let mut n = 0;
    while window.app.session.undo_depth() + 1 < disccraft_engine::UNDO_LIMIT {
        n += 1;
        let _ = window.run(
            "project.rename",
            serde_json::json!({ "kind": "menu", "id": menu, "name": format!("Start {n}") }),
        );
    }
    window.app.select(Selection::Playlist(playlist));
    let _ = window.settle();
    let before = saved(&window);
    let made = window.app.session.steps_made();
    let row = window
        .told()
        .iter()
        .filter(|(_, node)| {
            node.label() == Some("All, プレイリスト")
                && node.role() == egui::accesskit::Role::TreeItem
        })
        .find_map(|(_, node)| node.bounds())
        .expect("the playlist's row");
    let _ = window.click_at(
        egui::pos2((row.x0 + 30.0) as f32, ((row.y0 + row.y1) / 2.0) as f32),
        egui::PointerButton::Secondary,
    );
    let item = window
        .told()
        .iter()
        .filter(|(_, node)| node.label() == Some("ファーストプレイに設定"))
        .filter_map(|(_, node)| node.bounds())
        .find(|bounds| bounds.y1 - bounds.y0 >= 1.0)
        .expect("ファーストプレイに設定 in the row's menu");
    let at = egui::pos2(
        ((item.x0 + item.x1) / 2.0) as f32,
        ((item.y0 + item.y1) / 2.0) as f32,
    );
    let button = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    // As the sweep double-clicks: both clicks in one pass, then passes with nothing.
    let _ = window.pass(vec![
        egui::Event::PointerMoved(at),
        button(true),
        button(false),
        button(true),
        button(false),
    ]);
    for _ in 0..4 {
        let _ = window.pass(Vec::new());
    }
    let first_play = |window: &Window| window.app.session.project.settings.first_play.clone();
    assert_eq!(
        first_play(&window),
        Link::NotSet,
        "the second click cleared it"
    );
    assert_eq!(
        window.app.session.undo_depth(),
        disccraft_engine::UNDO_LIMIT
    );
    assert_eq!(
        crate::sweep_tests::steps_added(&window.app.session, made),
        ["Set First Play", "Set First Play"]
    );
    window.app.undo();
    assert_eq!(first_play(&window), Link::Playlist { id: playlist });
    window.app.undo();
    assert_eq!(
        first_play(&window),
        Link::Menu {
            id: MenuId(menu),
            button: None
        }
    );
    let _ = window.settle();
    assert_eq!(saved(&window), before, "two undos take it all back");
    window.app.redo();
    window.app.redo();
    assert_eq!(first_play(&window), Link::NotSet);
}
