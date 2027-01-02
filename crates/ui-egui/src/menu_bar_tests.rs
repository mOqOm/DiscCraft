//! M6.1482: the menu bar's rows, chosen as a person chooses them: with the mouse (the menu's name, the submenus, the
//! row) and with the keyboard (a tap on Alt, the arrows to the menu and down to the row, Enter), through the UI
//! runtime as in the app ([`Window::runtime_keys`]: without it the bar's choices never come back, which is why File ▸
//! Set as First Play could not be pressed in a test window).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::rc::Rc;

use craft_dialogs::Answer;
use egui::accesskit::Role;
use egui::{Key, Modifiers};
use serde_json::json;

use crate::DiscCraftApp;
use crate::actions::Action;
use crate::app::Selection;
use crate::i18n::Language;
use crate::menu_model::MenuCommand;
use crate::ui_test::Window;
use crate::workspace::Panel;

/// A row of the menu bar as the last pass laid it out: the menu and the submenus it is under, its label, whether it
/// can be chosen, and what it runs.
#[derive(Clone, Debug)]
pub(crate) struct Row {
    pub(crate) path: Vec<String>,
    pub(crate) label: String,
    pub(crate) enabled: bool,
    pub(crate) command: Option<MenuCommand>,
}

impl Row {
    /// The row, as the table names it.
    fn name(&self) -> String {
        format!("{} ▸ {}", self.path.join(" ▸ "), self.label)
    }

    /// The row whatever it says now (Edit ▸ Undo's label names the step): its menus and its command.
    fn key(&self) -> String {
        format!("{} ▸ {:?}", self.path.join(" ▸ "), self.command)
    }

    /// A row that only says something ("(none)" in an empty submenu), and the steps of Edit ▸ History past the
    /// second (each is the first's, a step further).
    fn is_left_out(&self) -> bool {
        let note = self.command == Some(MenuCommand::Action(Action::Help))
            && self.label != Action::Help.label();
        let far = matches!(self.command, Some(MenuCommand::History { steps, .. }) if steps > 2);
        note || far
    }
}

pub(crate) fn rows(app: &DiscCraftApp) -> Vec<Row> {
    fn walk(
        nodes: &[craft_menu::Node],
        path: &mut Vec<String>,
        app: &DiscCraftApp,
        out: &mut Vec<Row>,
    ) {
        for node in nodes {
            match node {
                craft_menu::Node::Item(item) => out.push(Row {
                    path: path.clone(),
                    label: item.label.clone(),
                    enabled: item.enabled,
                    command: app.menu_commands.get(&item.command).cloned(),
                }),
                craft_menu::Node::Submenu {
                    label, children, ..
                } => {
                    path.push(label.clone());
                    walk(children, path, app, out);
                    let _ = path.pop();
                }
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    for menu in &app.menu_bar_model.menus {
        let mut path = vec![menu.title.clone()];
        walk(&menu.children, &mut path, app, &mut out);
    }
    out
}

/// One pass with `key` pressed and let go, and one more (the menus answer a pass later).
pub(crate) fn key(window: &mut Window, key: Key) {
    let event = |pressed| egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    let _ = window.pass(vec![event(true), event(false)]);
    let _ = window.pass(Vec::new());
}

/// The name of what has the keyboard, as assistive technology is told.
pub(crate) fn focus(window: &Window) -> Option<String> {
    let id = window.told_focus?;
    let (_, node) = window.told().iter().find(|(node, _)| *node == id)?;
    node.label().map(str::to_owned)
}

/// Where to click the menu bar's title or row `name` at depth `depth` (0: the bar's title; 1: a row of the menu; more:
/// of a submenu, which opens to the right of the menu, whose rows can have the same names: Edit ▸ Undo ‹step› and
/// Edit ▸ History ▸ Undo ‹step›).
pub(crate) fn place_of(window: &Window, name: &str, depth: usize) -> Option<egui::Pos2> {
    let roles = [Role::MenuItem, Role::MenuItemCheckBox, Role::MenuItemRadio];
    let found: Vec<_> = window
        .told()
        .iter()
        .filter_map(|(_, node)| {
            let bounds = node.bounds()?;
            let named = node.label() == Some(name) && roles.contains(&node.role());
            let sized = bounds.x1 - bounds.x0 >= 1.0 && bounds.y1 - bounds.y0 >= 1.0;
            let in_bar = bounds.y1 <= 40.0;
            (named && sized && in_bar == (depth == 0)).then_some(bounds)
        })
        .collect();
    let by_x = |a: &&egui::accesskit::Rect, b: &&egui::accesskit::Rect| a.x0.total_cmp(&b.x0);
    let bounds = if depth >= 2 {
        found.iter().max_by(by_x)
    } else {
        found.iter().min_by(by_x)
    }?;
    Some(egui::pos2(
        ((bounds.x0 + bounds.x1) / 2.0) as f32,
        ((bounds.y0 + bounds.y1) / 2.0) as f32,
    ))
}

/// Chooses `row` with the mouse: its menu's name, each submenu, the row.
fn by_mouse(window: &mut Window, row: &Row) -> Result<(), String> {
    for (depth, name) in row.path.iter().chain([&row.label]).enumerate() {
        let at = place_of(window, name, depth).ok_or_else(|| format!("no {name:?} to click"))?;
        let _ = window.click_at(at, egui::PointerButton::Primary);
    }
    Ok(())
}

/// Chooses `row` with the keyboard: a tap on Alt (the bar has the keys, on one of its menus), ← or → to its menu, ↓
/// into it and down to each submenu (→ into it) and the row, Enter.
fn by_keyboard(window: &mut Window, row: &Row) -> Result<(), String> {
    let titles: Vec<String> = window
        .app
        .menu_bar_model
        .menus
        .iter()
        .map(|menu| menu.title.clone())
        .collect();
    let wanted = titles
        .iter()
        .position(|title| *title == row.path[0])
        .ok_or("no such menu")?;
    let _ = window.pass(vec![egui::Event::ModifiersChanged(Modifiers::ALT)]);
    let _ = window.pass(vec![egui::Event::ModifiersChanged(Modifiers::NONE)]);
    let _ = window.pass(Vec::new());
    let on = focus(window);
    let at = titles
        .iter()
        .position(|title| Some(title) == on.as_ref())
        .ok_or_else(|| format!("Alt: the keyboard on {on:?}"))?;
    let (towards, steps) = if wanted >= at {
        (Key::ArrowRight, wanted - at)
    } else {
        (Key::ArrowLeft, at - wanted)
    };
    for _ in 0..steps {
        key(window, towards);
    }
    if focus(window).as_deref() != Some(row.path[0].as_str()) {
        return Err(format!("←/→: the keyboard on {:?}", focus(window)));
    }
    key(window, Key::ArrowDown);
    let names: Vec<&String> = row.path[1..].iter().chain([&row.label]).collect();
    let most = rows(&window.app).len();
    for (n, name) in names.iter().enumerate() {
        let mut passed = Vec::new();
        while focus(window).as_deref() != Some(name.as_str()) {
            passed.push(focus(window).unwrap_or_default());
            if passed.len() > most {
                passed.dedup();
                return Err(format!("↓ to {name:?}: the keyboard went over {passed:?}"));
            }
            key(window, Key::ArrowDown);
        }
        if n + 1 < names.len() {
            key(window, Key::ArrowRight);
        }
    }
    key(window, Key::Enter);
    Ok(())
}

/// What the window shows and holds, to tell whether a row did something.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Seen {
    pub(crate) project: String,
    pub(crate) document: u64,
    pub(crate) undo: usize,
    pub(crate) redo: bool,
    pub(crate) selection: String,
    pub(crate) active: Option<Panel>,
    pub(crate) status: String,
    pub(crate) texts: Vec<(String, [i32; 4])>,
    pub(crate) outlines: Vec<[i32; 4]>,
    pub(crate) images: Vec<[i32; 4]>,
    pub(crate) dialogs: usize,
    pub(crate) noted: usize,
    pub(crate) playing: bool,
    pub(crate) modal: bool,
    pub(crate) focus: Option<String>,
    pub(crate) text_focus: bool,
    /// M6.1491: what the window holds that it does not show: what Copy kept, the clips, subtitle clips, chapter points
    /// and tracks chosen in the viewers, a menu's PSD being written or followed for another program's saves, the jobs,
    /// the check rows ([`Checks`]); M6.1487: the characters of the next text typed (the Character panel with nothing
    /// chosen), what Copy kept of things chosen together on a menu (M6.1498), the Menu Viewer's tool and the names the
    /// session gives new menus (M6.1450).
    pub(crate) held: String,
}

impl Seen {
    /// Whether the window is as `before` was, but for what only grows (the dialogs and the programs started) and the
    /// status bar's message.
    pub(crate) fn same_state(&self, before: &Self) -> bool {
        let without = |seen: &Self| Self {
            status: String::new(),
            dialogs: 0,
            noted: 0,
            texts: seen
                .texts
                .iter()
                .filter(|(text, _)| *text != seen.status)
                .cloned()
                .collect(),
            ..seen.clone()
        };
        without(self) == without(before)
    }
}

fn rounded(rect: egui::Rect) -> [i32; 4] {
    [
        rect.min.x.round() as i32,
        rect.min.y.round() as i32,
        rect.max.x.round() as i32,
        rect.max.y.round() as i32,
    ]
}

pub(crate) fn seen(window: &Window, dialogs: &Cell<usize>) -> Seen {
    let app = &window.app;
    let mut texts: Vec<_> = window
        .shown
        .iter()
        .map(|(text, rect)| (text.clone(), rounded(*rect)))
        .collect();
    texts.sort();
    let mut outlines: Vec<_> = window
        .outlines
        .iter()
        .map(|(rect, _)| rounded(*rect))
        .collect();
    outlines.sort_unstable();
    let mut images: Vec<_> = window
        .images
        .iter()
        .map(|(_, rect)| rounded(*rect))
        .collect();
    images.sort_unstable();
    Seen {
        project: serde_json::to_string(&app.session.project).unwrap_or_default(),
        document: app.session.document(),
        undo: app.session.undo_depth(),
        redo: app.session.can_redo(),
        selection: format!(
            "{:?} {:?} {:?} {:?}",
            app.selection, app.selected_buttons, app.selected_texts, app.selected_graphics
        ),
        active: app.active_panel,
        status: app.status.clone(),
        texts,
        outlines,
        images,
        dialogs: dialogs.get(),
        noted: crate::sandbox::Sandbox::noted_here(),
        playing: app.is_playing(),
        modal: app.modal_open,
        focus: focus(window),
        text_focus: window.ctx.text_edit_focused(),
        held: held(window),
    }
}

/// [`Seen::held`].
fn held(window: &Window) -> String {
    let app = &window.app;
    let mut tracks: Vec<String> = (app.chosen_tracks.iter())
        .map(|(timeline, track)| format!("{timeline:?} {track:?}"))
        .collect();
    tracks.sort();
    let chapter = app
        .viewer_timeline()
        .map(|id| crate::timeline_view::selected_chapter(&window.ctx, id));
    let checks = checks(app);
    // M6.1487: the names the session has given new menus (M6.1450: not undone, as in Encore): a menu made and undone
    // keeps its name taken, and the next one is "… 2", which the project compared does not show.
    let menu_names: Vec<String> = (disccraft_project::LIBRARY.iter())
        .filter(|item| item.kind == disccraft_project::LibraryKind::Menu)
        .map(|item| crate::library_panel::item_name(item.id))
        .chain([crate::i18n::tl!("Menu")])
        .map(|base| app.session.new_menu_name(base))
        .collect();
    format!(
        "{:?} {:?} {:?} {:?} {:?} {:?} | {:?} {:?} {:?} {chapter:?} {tracks:?} {:?} {:?} {:?} {:?} | {} {} {} {} | \
         {checks:?} | {:?} | {menu_names:?}",
        app.project_clipboard,
        app.button_clipboard,
        app.layer_clipboard,
        app.cue_clipboard,
        app.link_clipboard,
        app.choice_clipboard,
        app.clip_selection,
        app.clip_picks,
        app.cue_focus,
        app.slide_focus,
        app.selected_part,
        app.selected_psd_layers,
        app.tool,
        app.psd_writes.len(),
        app.external_edits.len(),
        app.build_job.is_running(),
        app.transcode_job.is_running(),
        app.next_text,
    )
}

/// M6.1491: the Object and View menus' check rows and the subpicture the Menu Viewer shows (View ▸ Show … Subpicture):
/// fields of the window the rows turn on and off, shown in the menus and in what the viewers paint, and set back after
/// a row as they were (before, the window was made again after each).
pub(crate) type Checks = ([bool; 8], Option<crate::menu_editor::HighlightPreview>);

fn checks(app: &DiscCraftApp) -> Checks {
    let flags = [
        app.align_to_safe_area,
        app.distribute_to_safe_area,
        app.show_safe_areas,
        app.show_guides,
        app.snap_to_guides,
        app.lock_guides,
        app.show_routing,
        app.show_chapter_names,
    ];
    (flags, app.highlight_preview)
}

fn set_checks(app: &mut DiscCraftApp, (flags, highlight): Checks) {
    [
        app.align_to_safe_area,
        app.distribute_to_safe_area,
        app.show_safe_areas,
        app.show_guides,
        app.snap_to_guides,
        app.lock_guides,
        app.show_routing,
        app.show_chapter_names,
    ] = flags;
    app.highlight_preview = highlight;
}

/// A state of the window rows are chosen in: its name, the sweep's kind of selection it starts from, and what is done
/// then.
pub(crate) struct State {
    pub(crate) name: &'static str,
    pub(crate) kind: usize,
    pub(crate) set_up: fn(&mut Window),
}

/// The sweep's kinds of selection ([`crate::sweep_tests::filled_as`]).
const NOTHING: usize = 0;
const PICTURE: usize = 1;
const TIMELINE: usize = 2;
const MENU: usize = 3;
const MENU_TEXT: usize = 5;
const MENU_GRAPHIC: usize = 6;
const SLIDESHOW: usize = 7;

/// `panel` in front and the one in use.
fn in_use(window: &mut Window, panel: Panel) {
    window.app.show_panel(panel);
    window.app.active_panel = Some(panel);
    let _ = window.settle();
}

/// Runs `action` as its key does, in the next pass.
fn act(window: &mut Window, action: Action) {
    window.app.queued_actions.push(action);
    let _ = window.settle();
}

/// The project's first video (the sweep's first file).
fn video(window: &Window) -> disccraft_project::AssetId {
    let assets = &window.app.session.project.assets;
    let found = assets
        .iter()
        .find(|(_, asset)| asset.kind == disccraft_project::AssetKind::Video);
    *found.map(|(id, _)| id).unwrap()
}

/// The main menu's text made a paragraph text longer than its frame, chosen.
fn paragraph(window: &mut Window) {
    let Selection::Menu(menu) = window.app.selection else {
        return;
    };
    let story =
        "The quick brown fox jumps over the lazy dog and runs into the forest where the birds sing";
    let _ = window.run(
        "menu.addText",
        json!({ "menu": menu.0, "text": story, "x": 40, "y": 300, "boxWidth": 200 }),
    );
    let index = window
        .app
        .session
        .project
        .menu(menu)
        .map_or(0, |found| found.texts.len().saturating_sub(1));
    let _ = window.run(
        "menu.setText",
        json!({ "menu": menu.0, "index": index, "boxHeight": 60 }),
    );
    window.app.select_menu_text(menu, index);
}

/// The states, in the order a row is tried in: the first where it can be chosen. Each makes usable a row the ones
/// before leave grey.
pub(crate) const STATES: &[State] = &[
    State {
        name: "a timeline in its viewer",
        kind: TIMELINE,
        set_up: |window| in_use(window, Panel::TimelineViewer),
    },
    State {
        name: "a menu and its button in its viewer",
        kind: MENU,
        set_up: |window| in_use(window, Panel::MenuViewer),
    },
    State {
        name: "all the menu's buttons chosen",
        kind: MENU,
        set_up: |window| {
            if let Selection::Menu(menu) = window.app.selection {
                let count = window
                    .app
                    .session
                    .project
                    .menu(menu)
                    .map_or(0, |menu| menu.buttons.len());
                window.app.selected_buttons = (0..count).collect();
            }
            in_use(window, Panel::MenuViewer);
        },
    },
    State {
        name: "a menu's text in its viewer",
        kind: MENU_TEXT,
        set_up: |window| in_use(window, Panel::MenuViewer),
    },
    State {
        name: "a paragraph text that does not fit its frame",
        kind: MENU_TEXT,
        set_up: |window| {
            paragraph(window);
            in_use(window, Panel::MenuViewer);
        },
    },
    State {
        name: "a text threaded into another frame",
        kind: MENU_TEXT,
        set_up: |window| {
            paragraph(window);
            in_use(window, Panel::MenuViewer);
            act(window, Action::ThreadText);
        },
    },
    State {
        name: "a menu's picture in its viewer",
        kind: MENU_GRAPHIC,
        set_up: |window| in_use(window, Panel::MenuViewer),
    },
    State {
        name: "a menu's picture copied, a button chosen",
        kind: MENU_GRAPHIC,
        set_up: |window| {
            in_use(window, Panel::MenuViewer);
            act(window, Action::Copy);
            window.app.selected_graphics.clear();
            window.app.selected_buttons = vec![0];
            let _ = window.settle();
        },
    },
    State {
        name: "a motion menu",
        kind: MENU,
        set_up: |window| {
            let Selection::Menu(menu) = window.app.selection else {
                return;
            };
            let sound = window
                .app
                .session
                .project
                .assets
                .iter()
                .find(|(_, asset)| asset.kind == disccraft_project::AssetKind::Audio)
                .map(|(id, _)| id.0)
                .unwrap();
            let _ = window.run("menu.setAudio", json!({ "menu": menu.0, "asset": sound }));
            in_use(window, Panel::MenuViewer);
        },
    },
    State {
        name: "a slideshow in its viewer",
        kind: SLIDESHOW,
        set_up: |window| in_use(window, Panel::SlideshowViewer),
    },
    State {
        name: "a timeline of two clips in its viewer",
        kind: TIMELINE,
        set_up: |window| {
            let _ = two_clips(window);
        },
    },
    // M6.1516: Edit ▸ Ripple Delete is of the clip chosen, as in Encore (before, with nothing chosen it was the clip
    // under the playhead, which the state before had).
    State {
        name: "a clip chosen in a timeline of two clips",
        kind: TIMELINE,
        set_up: |window| {
            if let Some(timeline) = two_clips(window) {
                let first = crate::timeline_view::ClipPick::Video(0);
                window.app.choose_clips(timeline, vec![first]);
                let _ = window.settle();
            }
        },
    },
    State {
        name: "a slideshow playing",
        kind: SLIDESHOW,
        set_up: |window| {
            // (A slideshow: the sweep's video cannot be read, and its timeline does not play.) M6.1664: of an hour,
            // longer than a test waits for anything: its 6 s were over when the test's thread was held up that long,
            // and the rows were then of a show that had ended ([`a_slideshow_playing_plays_on`]).
            let shows = &window.app.session.project.slideshows;
            if let Some(&show) = shows.keys().next() {
                let hour = json!({ "slideshow": show, "slide": 0, "seconds": 3_600 });
                let _ = window.run("slideshow.setSlideDuration", hour);
            }
            in_use(window, Panel::SlideshowViewer);
            act(window, Action::Play);
        },
    },
    State {
        name: "a picture in the Project panel",
        kind: PICTURE,
        set_up: |window| in_use(window, Panel::Project),
    },
    State {
        name: "the video in the Project panel",
        kind: PICTURE,
        set_up: |window| {
            let video = video(window);
            window.app.select(Selection::Asset(video));
            in_use(window, Panel::Project);
        },
    },
    State {
        name: "the video converted",
        kind: PICTURE,
        set_up: |window| {
            let video = video(window);
            window.app.select(Selection::Asset(video));
            let _ = window
                .app
                .transcode
                .insert(video.0, crate::project_panel::TranscodeState::Transcoded);
            in_use(window, Panel::Project);
        },
    },
    State {
        name: "a picture whose file is missing",
        kind: PICTURE,
        set_up: |window| {
            // (The window looks for the files of the project's assets: the file goes.)
            if let Selection::Asset(asset) = window.app.selection
                && let Some(found) = window.app.session.project.assets.get_mut(&asset)
            {
                let _ = std::fs::remove_file(&found.path);
                found.offline = true;
            }
            in_use(window, Panel::Project);
        },
    },
    State {
        name: "a timeline copied",
        kind: TIMELINE,
        set_up: |window| {
            in_use(window, Panel::Project);
            act(window, Action::Copy);
        },
    },
    State {
        name: "a step undone",
        kind: NOTHING,
        set_up: |window| {
            let _ = window.run("edit.undo", json!({}));
            let _ = window.settle();
        },
    },
    State {
        name: "a disc label",
        kind: NOTHING,
        set_up: |window| {
            window.app.session.project.settings.disc_label = Some("label.dclabel".to_owned());
            let _ = window.settle();
        },
    },
    State {
        name: "a menu's button, text and picture chosen together",
        kind: MENU,
        set_up: chosen_together,
    },
    State {
        name: "a menu's button, text and picture copied together",
        kind: MENU,
        set_up: |window| {
            chosen_together(window);
            act(window, Action::Copy);
        },
    },
    // M6.1598: Timeline ▸ Add Chapter Point is grey with the playhead on a chapter point, as in Encore
    // (docs/encore-behavior.md 9.141); in the first state it is at the start, on the first.
    State {
        name: "a timeline in its viewer, its playhead off the chapter points",
        kind: TIMELINE,
        set_up: off_the_chapter_points,
    },
];

/// The timeline chosen, of the sweep's video that can be read, in its viewer in use, its playhead in its clip where Add
/// Chapter Point adds one.
fn off_the_chapter_points(window: &mut Window) {
    let Selection::Timeline(timeline) = window.app.selection else {
        return;
    };
    // (Of the video that cannot be read, the clip's length is not known.)
    let project = &mut window.app.session.project;
    let real = (project.assets.iter())
        .find(|(_, asset)| asset.path.ends_with("bars.m2v"))
        .map(|(id, _)| *id);
    if let (Some(found), Some(real)) = (project.timeline_mut(timeline), real) {
        found.video = real;
    }
    in_use(window, Panel::TimelineViewer);
    let _ = window.settle_media();
    let _ = window.settle_timeline(timeline.0);
    let clips = window.app.timeline_clips(timeline);
    let Some(first) = clips.first() else {
        return;
    };
    let (start, length) = (first.start, first.duration);
    let off = (1..8)
        .map(|eighth| start + length * f64::from(eighth) / 8.0)
        .find(|seconds| window.app.chapter_adds_at(timeline, *seconds));
    if let Some(seconds) = off {
        crate::timeline_view::set_playhead_seconds(&window.ctx, timeline, seconds);
        let _ = window.settle();
    }
}

/// The timeline chosen made of two clips (its video twice), in its viewer in use; the timeline.
fn two_clips(window: &mut Window) -> Option<disccraft_project::TimelineId> {
    let Selection::Timeline(timeline) = window.app.selection else {
        return None;
    };
    // (A command that adds a clip reads the timeline's: the clip is put into the project as a file opened would have
    // it. M6.1491: of the sweep's video that can be read (M6.1575: always there, made without ffmpeg): Ripple Delete
    // reads the clips' files too, and of the one that cannot be read it did nothing.)
    let project = &mut window.app.session.project;
    let real = (project.assets.iter())
        .find(|(_, asset)| asset.path.ends_with("bars.m2v"))
        .map(|(id, _)| *id);
    if let Some(found) = project.timeline_mut(timeline) {
        if let Some(real) = real {
            found.video = real;
        }
        found.more_video.push(found.video);
    }
    in_use(window, Panel::TimelineViewer);
    Some(timeline)
}

/// M6.1487: the main menu's first button, its text and its picture chosen together with the direct selection tool (Encore's
/// mixed selection: M6.1496 to 1498), the Menu Viewer in use.
fn chosen_together(window: &mut Window) {
    window.app.tool = crate::menu_text::Tool::DirectSelection;
    window.app.selected_buttons = vec![0];
    window.app.selected_texts = vec![0];
    window.app.selected_graphics = vec![0];
    in_use(window, Panel::MenuViewer);
}

/// A window of the sweep's project in `state`, every dialog cancelled and counted.
pub(crate) fn window_in(dir: &Path, state: &State) -> (Window, Rc<Cell<usize>>) {
    let (ctx, mut app) = crate::sweep_tests::filled_as(dir, state.kind).unwrap();
    app.language = Language::En;
    let mut window = Window::around(ctx, app, (egui::vec2(1600.0, 1000.0), 1.0));
    window.runtime_keys = true;
    let dialogs = Rc::new(Cell::new(0));
    let counted = Rc::clone(&dialogs);
    window.answer_dialogs(move |_| {
        counted.set(counted.get() + 1);
        Answer::Cancelled
    });
    settled(&mut window, &dialogs);
    (state.set_up)(&mut window);
    settled(&mut window, &dialogs);
    (window, dialogs)
}

/// The most passes [`settled`] waits for the window to show the same in two of them running.
const STILL: usize = 20;

/// M6.1491: passes until the window is as it stays: its files read and what it works out of them known
/// ([`Window::settle_media`]: the assets' transcode statuses, which File ▸ Transcode goes by), the timeline in the
/// Timeline Viewer measured and its view fitted to it ([`Window::settle_timeline`]), and what it shows the same in two
/// passes running (at most [`STILL`] passes, as while a slideshow plays). Before, a state was its first passes: on a busy
/// computer the transcode statuses came after the rows were read (File ▸ Transcode ▸ Transcode Now grey in its state),
/// or after the state had set its own (Revert to Original grey), and the view of a timeline went on fitting itself under
/// the rows, so that the window seemed changed after every row and was made again for the next.
fn settled(window: &mut Window, dialogs: &Cell<usize>) {
    let _ = window.settle_media();
    let drawn = (window.app.panel_bodies.iter()).any(|(panel, _)| *panel == Panel::TimelineViewer);
    if drawn
        && let Some(Selection::Timeline(id)) = window.app.viewer_selection(Panel::TimelineViewer)
    {
        let _ = window.settle_timeline(id.0);
    }
    let mut last = seen(window, dialogs);
    for _ in 0..STILL {
        let _ = window.pass(Vec::new());
        let now = seen(window, dialogs);
        if now == last {
            break;
        }
        last = now;
    }
    // (Without what the window said as it opened, as each row begins: a status bar that said it in `before` and not
    // after the row made the window seem changed.)
    window.app.status.clear();
    let _ = window.settle();
}

/// What is chosen in the window, its check rows and its panels, to choose and set them again.
pub(crate) struct Chosen {
    selection: Selection,
    buttons: Vec<usize>,
    texts: Vec<usize>,
    graphics: Vec<usize>,
    checks: Checks,
    /// M6.1487: the panels' layout and the workspace (a row that opens, closes or moves a panel; before, the window was
    /// made again after each).
    dock: crate::workspace::Dock,
    workspace: crate::workspace::WorkspaceId,
    /// M6.1487: the characters of the next text typed, and whether the Character panel shows the Asian options (the
    /// Character panel's rows and its menu with nothing chosen).
    next_text: serde_json::Map<String, serde_json::Value>,
    asian_text_options: Option<bool>,
    /// M6.1487: the Menu Viewer's tool (the direct selection tool's choice of things together), and the widget with the
    /// keyboard (a menu or a row opened with the keys left it on its opener, and the window was made again).
    tool: crate::menu_text::Tool,
    focus: Option<egui::Id>,
}

pub(crate) fn chosen(window: &Window) -> Chosen {
    let app = &window.app;
    Chosen {
        selection: app.selection,
        buttons: app.selected_buttons.clone(),
        texts: app.selected_texts.clone(),
        graphics: app.selected_graphics.clone(),
        checks: checks(app),
        dock: app.dock.clone(),
        workspace: app.workspace.clone(),
        next_text: app.next_text.clone(),
        asian_text_options: app.asian_text_options,
        tool: app.tool,
        focus: window.ctx.memory(egui::Memory::focused),
    }
}

/// Back to the state before a row: dialogs and menus closed, playing or not as before, its steps undone, the selection,
/// the check rows, the panels and the panel in use as they were. False when that cannot be (another project, a step undone or redone).
pub(crate) fn back(window: &mut Window, before: &Seen, was: &Chosen) -> bool {
    for _ in 0..3 {
        if window.app.modal_open || craft_menu::bar::is_open(&window.ctx) {
            let _ = window.press(Key::Escape, Modifiers::NONE);
        }
    }
    if window.app.is_playing() != before.playing {
        let ctx = window.ctx.clone();
        window.app.toggle_playback(&ctx);
    }
    let session = &window.app.session;
    if session.document() != before.document
        || session.undo_depth() < before.undo
        || (session.can_redo() != before.redo && session.undo_depth() == before.undo)
    {
        return false;
    }
    while window.app.session.undo_depth() > before.undo {
        let _ = window.run("edit.undo", json!({}));
    }
    if !before.redo && window.app.session.can_redo() {
        forget_undone(&mut window.app);
    }
    let app = &mut window.app;
    app.select(was.selection);
    app.selected_buttons.clone_from(&was.buttons);
    app.selected_texts.clone_from(&was.texts);
    app.selected_graphics.clone_from(&was.graphics);
    set_checks(app, was.checks);
    if app.dock != was.dock || app.workspace != was.workspace {
        app.dock = was.dock.clone();
        app.workspace = was.workspace.clone();
    }
    app.next_text.clone_from(&was.next_text);
    app.asian_text_options = was.asian_text_options;
    app.tool = was.tool;
    app.active_panel = before.active;
    app.status.clear();
    window.ctx.memory_mut(|memory| match was.focus {
        Some(id) => memory.request_focus(id),
        None => {
            if let Some(id) = memory.focused() {
                memory.surrender_focus(id);
            }
        }
    });
    // (The pointer off the window: nothing stays lit under it.)
    let _ = window.pass(vec![egui::Event::PointerGone]);
    let _ = window.settle();
    true
}

/// M6.1487: forgets the steps [`back`] undid (Redo), the project as it is, as a new change forgets them: the disc's
/// description set to another and set back, joined to the last step ([`disccraft_engine::Session::join_last_step`]).
/// Before, the window was made again after every row that made a step, as it could then redo it. Nothing without a step
/// to join (the window is made again then).
fn forget_undone(app: &mut DiscCraftApp) {
    let session = &mut app.session;
    if !session.can_undo() {
        return;
    }
    let description = session.project.settings.description.clone();
    let other = if description.is_empty() { "-" } else { "" };
    session.begin_undo_group();
    session.join_last_step();
    let _ = session.execute("disc.setDescription", &json!({ "description": other }));
    let _ = session.execute(
        "disc.setDescription",
        &json!({ "description": description }),
    );
    session.end_undo_group();
}

/// How choosing a row went.
#[derive(Clone, Debug, PartialEq)]
enum Went {
    Ran,
    /// It was given back to the app and nothing changed.
    Nothing,
    /// The UI runtime gave back nothing, or another row.
    NotGiven(Vec<MenuCommand>),
    /// It could not be reached.
    NotPressed(String),
    /// It was grey in its state when its turn came, also in the state made again.
    Grey,
}

/// Chooses `row` with the mouse (`keys` false) or the keyboard in `window` and says how it went; `window` is back in
/// its state after (made again in `state` when that cannot be).
fn choose(
    dir: &Path,
    state: &State,
    window: &mut Window,
    dialogs: &mut Rc<Cell<usize>>,
    row: &Row,
    keys: bool,
) -> Went {
    for again in [false, true] {
        // (As the row is now: Window ▸ Workspace ▸ Reset names the workspace in use.)
        let now = rows(&window.app)
            .into_iter()
            .find(|other| other.key() == row.key() && other.enabled);
        let Some(row) = now else {
            if again {
                return Went::Grey;
            }
            (*window, *dialogs) = window_in(dir, state);
            continue;
        };
        let row = &row;
        let was = chosen(window);
        // (A row that says something in the status bar says it again.)
        window.app.status.clear();
        let before = seen(window, dialogs);
        window.chosen_rows.clear();
        let pressed = if keys {
            by_keyboard(window, row)
        } else {
            by_mouse(window, row)
        };
        // M6.1491: the pointer off the window, as in `before` (what it lit where it let go of the row is not the row's).
        let _ = window.pass(vec![egui::Event::PointerGone]);
        let _ = window.settle();
        let after = seen(window, dialogs);
        let given = std::mem::take(&mut window.chosen_rows);
        let went = match pressed {
            Err(why) => Went::NotPressed(why),
            Ok(()) if given.len() != 1 || Some(&given[0]) != row.command.as_ref() => {
                Went::NotGiven(given)
            }
            Ok(()) if after == before => Went::Nothing,
            Ok(()) => Went::Ran,
        };
        // (Made again when what the row did cannot be taken back: a workspace, a zoom, a panel opened, the keyboard in
        // a field.)
        if !back(window, &before, &was) || !seen(window, dialogs).same_state(&before) {
            (*window, *dialogs) = window_in(dir, state);
        }
        return went;
    }
    Went::Grey
}

/// M6.1482: every row of the menus in `menus`, in the first state of [`STATES`] where it can be chosen, chosen with the
/// mouse and with the keyboard: the UI runtime gives it back to the app, and it does something (the project, the
/// selection, the panel in use, the status bar, a dialog or a file dialog, what the window paints, playback, a program
/// it would start), and none is grey in every state. `allowed`: rows that do nothing in the first state they can be
/// chosen in, each with why. (M6.1491: the rows are read in the window they are chosen in, which was made twice; and a
/// row that did nothing seemed to do something whenever the window had said something as it opened, as the status
/// bar said it before the row and not after: [`settled`].)
fn every_row_is_chosen(menus: &[&str], allowed: &[(&str, &str)]) {
    let dir = disccraft_test_support::TempDir::new("menu-bar").unwrap();
    let mut placed: BTreeSet<String> = BTreeSet::new();
    let mut grey: BTreeMap<String, Row> = BTreeMap::new();
    // (Rows whose command names what it is for, as File ▸ Render ▸ a motion menu, by their names.)
    let mut named: Vec<String> = Vec::new();
    let mut table = String::new();
    let mut wrong = Vec::new();
    for state in STATES.iter() {
        let (mut window, mut dialogs) = window_in(dir.path(), state);
        let mut todo = Vec::new();
        for row in rows(&window.app) {
            if row.is_left_out() || !menus.contains(&row.path[0].as_str()) {
                continue;
            }
            if !row.enabled {
                let _ = grey.entry(row.key()).or_insert(row);
            } else if placed.insert(row.key()) {
                named.push(row.name());
                todo.push(row);
            }
        }
        for row in todo {
            let mouse = choose(dir.path(), state, &mut window, &mut dialogs, &row, false);
            let keys = choose(dir.path(), state, &mut window, &mut dialogs, &row, true);
            let why = allowed.iter().find(|(name, _)| *name == row.name());
            let why = why.map(|(_, why)| format!(" ({why})")).unwrap_or_default();
            table.push_str(&format!(
                "{} [{}]: mouse {mouse:?}, keys {keys:?}{why}\n",
                row.name(),
                state.name
            ));
            // (A row that has nothing to do in the first state it can be chosen in, said why.)
            let fine = |went: &Went| {
                *went == Went::Ran
                    || *went == Went::Nothing && allowed.iter().any(|(name, _)| *name == row.name())
            };
            if !fine(&mouse) || !fine(&keys) {
                wrong.push(row.name());
            }
        }
    }
    let never = grey
        .into_values()
        .filter(|row| !placed.contains(&row.key()) && !named.contains(&row.name()));
    for row in never {
        table.push_str(&format!("{}: grey in every state\n", row.name()));
        wrong.push(row.name());
    }
    eprintln!("{table}");
    assert!(wrong.is_empty(), "{wrong:#?}\n{table}");
}

#[test]
fn the_rows_of_file_and_edit_are_chosen_with_the_mouse_and_the_keys() {
    every_row_is_chosen(&["File", "Edit"], &[]);
}

#[test]
fn the_rows_of_object_menu_and_timeline_are_chosen_with_the_mouse_and_the_keys() {
    every_row_is_chosen(
        &["Object", "Menu", "Timeline"],
        &[
            (
                "Object ▸ Arrange ▸ Send Backward",
                "the button chosen is the menu's first, at the back already",
            ),
            ("Object ▸ Arrange ▸ Send to Back", "the same"),
            (
                "Timeline ▸ Bring Tracks Into View",
                "every track is in view already",
            ),
        ],
    );
}

#[test]
fn the_rows_of_view_window_and_help_are_chosen_with_the_mouse_and_the_keys() {
    every_row_is_chosen(
        &["View", "Window", "Help"],
        &[
            (
                "View ▸ Fit in Window",
                "the timeline fits the viewer already",
            ),
            (
                "View ▸ Show Menu Image",
                "the menu's picture is what the viewer shows already (one of four)",
            ),
        ],
    );
}

/// M6.1664: the state of a slideshow playing is so still after its test's thread was held up for longer than its show
/// lasted (6 s): Timeline ▸ Stop had gone grey under the keys going down to it, once on a busy computer (M6.1658: "↓ to
/// \"Stop\": the keyboard went over […]", which a test held up for 6.2 s before the keys said each time).
#[test]
fn a_slideshow_playing_plays_on() {
    let dir = disccraft_test_support::TempDir::new("menu-bar-playing").unwrap();
    let state = STATES
        .iter()
        .find(|state| state.name == "a slideshow playing")
        .unwrap();
    let (mut window, _) = window_in(dir.path(), state);
    assert!(window.app.is_playing());
    std::thread::sleep(std::time::Duration::from_secs(7));
    for _ in 0..2 {
        let _ = window.pass(Vec::new());
    }
    assert!(window.app.is_playing());
    let stop = rows(&window.app)
        .into_iter()
        .find(|row| row.name() == "Timeline ▸ Stop");
    assert!(stop.is_some_and(|row| row.enabled));
}

/// M6.1482: File ▸ Set as First Play from the menu bar, with the mouse and with the keys, makes what is chosen the
/// First Play (a test window that does not give the UI runtime its input never gets the bar's choice back).
#[test]
fn set_as_first_play_is_chosen_from_the_menu_bar() {
    for keys in [false, true] {
        let mut window = Window::new();
        window.app.language = Language::En;
        window.ctx.enable_accesskit();
        window.runtime_keys = true;
        let timeline = disccraft_project::TimelineId(window.timeline_with_video());
        window.app.select(Selection::Timeline(timeline));
        let _ = window.settle();
        let row = rows(&window.app)
            .into_iter()
            .find(|row| row.command == Some(MenuCommand::Action(Action::SetFirstPlay)))
            .unwrap();
        assert!(row.enabled);
        if keys {
            by_keyboard(&mut window, &row).unwrap();
        } else {
            by_mouse(&mut window, &row).unwrap();
        }
        let _ = window.settle();
        assert_eq!(
            window.app.session.project.settings.first_play,
            disccraft_project::Link::Timeline {
                id: timeline,
                chapter: 0
            },
            "keys {keys}"
        );
    }
}

/// Chooses `row` with the keyboard (`keys`) or the mouse, and lets the window settle.
fn choose_by(window: &mut Window, row: &Row, keys: bool) {
    if keys {
        by_keyboard(window, row).unwrap();
    } else {
        by_mouse(window, row).unwrap();
    }
    let _ = window.settle();
}

/// The row that runs `action`.
fn row_of(window: &Window, action: Action) -> Row {
    rows(&window.app)
        .into_iter()
        .find(|row| row.command == Some(MenuCommand::Action(action)))
        .unwrap()
}

/// M6.1482: the menus of the menu bar lie over the panels. A row chosen there with the mouse or the arrow keys leaves
/// the panel in use as it was, so the rows for it work: View ▸ Show Normal Subpicture with the Menu Viewer in use (the
/// View menu lies over the Project panel), Edit ▸ Clear with a button chosen in the Menu Viewer, and File ▸ Close with
/// the Timeline Viewer in use. Before, the panel under the row became the one in use at the press (and as ↓ went down
/// the rows), and those rows went grey under the pointer, or were passed over, and did nothing, and Edit ▸ Clear took
/// away the menu, as in the Project panel.
#[test]
fn a_row_over_another_panel_is_for_the_panel_in_use() {
    let dir = disccraft_test_support::TempDir::new("menu-bar").unwrap();
    for keys in [false, true] {
        let (mut window, _) = window_in(dir.path(), &STATES[1]);
        let row = row_of(&window, Action::ShowNormal);
        assert!(row.enabled);
        choose_by(&mut window, &row, keys);
        assert_eq!(
            window.app.highlight_preview,
            Some(crate::menu_editor::HighlightPreview::Normal),
            "keys {keys}"
        );
        assert_eq!(
            window.app.active_panel,
            Some(Panel::MenuViewer),
            "keys {keys}"
        );

        // (Edit ▸ Clear takes away what is chosen in the panel in use: the menu's button, not the menu as in the
        // Project panel under the Edit menu.)
        let (mut window, _) = window_in(dir.path(), &STATES[1]);
        let Selection::Menu(menu) = window.app.selection else {
            panic!("{:?}", window.app.selection);
        };
        let buttons = |window: &Window| {
            window
                .app
                .session
                .project
                .menu(menu)
                .map(|menu| menu.buttons.len())
        };
        let before = buttons(&window).unwrap();
        assert_eq!(window.app.selected_buttons.len(), 1);
        let row = row_of(&window, Action::Clear);
        choose_by(&mut window, &row, keys);
        assert_eq!(buttons(&window), Some(before - 1), "keys {keys}");

        let (mut window, _) = window_in(dir.path(), &STATES[0]);
        let shown = window.app.viewer_selection(Panel::TimelineViewer);
        assert!(shown.is_some());
        let row = row_of(&window, Action::CloseViewer);
        assert!(row.enabled);
        choose_by(&mut window, &row, keys);
        assert_ne!(
            window.app.viewer_selection(Panel::TimelineViewer),
            shown,
            "keys {keys}"
        );
    }
}

/// M6.1487, as in Encore (docs/encore-behavior.md 9.130): with the Timeline Viewer in use and nothing chosen there,
/// Edit ▸ Clear is grey; a clip, a subtitle clip or a chapter point after the first chosen there makes it usable.
/// Before, it could be chosen and did nothing.
#[test]
fn clear_is_grey_in_the_timeline_viewer_with_nothing_chosen() {
    let dir = disccraft_test_support::TempDir::new("clear-grey").unwrap();
    let (mut window, _) = window_in(dir.path(), &STATES[0]);
    let Some(Selection::Timeline(id)) = window.app.viewer_selection(Panel::TimelineViewer) else {
        panic!("no timeline in its viewer");
    };
    assert_eq!(window.app.active_panel, Some(Panel::TimelineViewer));
    assert!(!row_of(&window, Action::Clear).enabled, "nothing chosen");
    // A chapter point after the first, clicked in the viewer.
    let time = crate::timeline_view::seconds_to_ticks(1.0);
    let _ = window.run(
        "timeline.addChapter",
        json!({ "timeline": id.0, "time": time, "name": "Second" }),
    );
    let _ = window.settle();
    assert!(!row_of(&window, Action::Clear).enabled, "nothing chosen");
    let body = (window.app.panel_bodies.iter())
        .find_map(|(panel, rect)| (*panel == Panel::TimelineViewer).then_some(*rect))
        .unwrap();
    let marker = window.told().iter().find_map(|(_, node)| {
        let label = node.label()?;
        let bounds = node.bounds()?;
        let at = egui::pos2(
            ((bounds.x0 + bounds.x1) / 2.0) as f32,
            ((bounds.y0 + bounds.y1) / 2.0) as f32,
        );
        (node.role() == Role::ListItem && label.starts_with("Second") && body.contains(at))
            .then_some(at)
    });
    let _ = window.click_at(marker.unwrap(), egui::PointerButton::Primary);
    let _ = window.settle();
    assert_eq!(window.app.active_panel, Some(Panel::TimelineViewer));
    assert!(
        row_of(&window, Action::Clear).enabled,
        "a chapter point chosen"
    );
    // A clip.
    let (mut window, _) = window_in(dir.path(), &STATES[0]);
    window.app.clip_selection = Some((id, crate::timeline_view::ClipPick::Video(0)));
    let _ = window.settle();
    assert!(row_of(&window, Action::Clear).enabled, "a clip chosen");
}

/// M6.1487: in the Menu Viewer, Edit ▸ Clear can be chosen with a menu's text or picture chosen alone, and takes it away
/// (as Delete does); grey with nothing chosen. Before, it was grey unless a button was chosen.
#[test]
fn clear_takes_a_menus_text_or_picture_chosen_alone() {
    let dir = disccraft_test_support::TempDir::new("clear-text").unwrap();
    for (n, kind) in [MENU_TEXT, MENU_GRAPHIC].into_iter().enumerate() {
        let state = State {
            name: "",
            kind,
            set_up: |window| in_use(window, Panel::MenuViewer),
        };
        let (mut window, _) = window_in(dir.path(), &state);
        let Selection::Menu(menu) = window.app.selection else {
            panic!("no menu chosen");
        };
        let count = |window: &Window| {
            let menu = window.app.session.project.menu(menu).unwrap();
            [menu.texts.len(), menu.graphics.len()][n]
        };
        let before = count(&window);
        assert!(window.app.selected_buttons.is_empty());
        assert!(row_of(&window, Action::Clear).enabled, "{kind}");
        act(&mut window, Action::Clear);
        assert_eq!(count(&window), before - 1, "{kind}");
        assert!(
            !row_of(&window, Action::Clear).enabled,
            "{kind}: nothing chosen"
        );
    }
}

/// M6.1687, as Encore CS6 pastes a row of the Project panel (docs/encore-behavior.md 9.157): Copy keeps an asset too (it
/// was grey); Paste with the Menu Viewer in use puts the row copied last on the menu there: a sound is the menu's audio,
/// a picture is placed on it, a video makes a new timeline and a button that plays it, a timeline or a menu (the menu
/// itself too) a button that plays it (Paste made a copy of the timeline or menu, and did nothing of an asset). Paste is
/// grey for an asset in the Project panel in use, and for a timeline in the Timeline Viewer in use (it made a copy).
#[test]
fn a_row_copied_is_pasted_on_the_menu_in_the_menu_viewer() {
    use disccraft_project::{GraphicKind, Link};
    let dir = disccraft_test_support::TempDir::new("paste-on-menu").unwrap();
    let state = State {
        name: "",
        kind: MENU,
        set_up: |window| in_use(window, Panel::MenuViewer),
    };
    let (mut window, _) = window_in(dir.path(), &state);
    let Selection::Menu(menu) = window.app.selection else {
        panic!("no menu chosen");
    };
    let asset = |window: &Window, file: &str| {
        let assets = window.app.session.project.assets.iter();
        let mut found = assets.filter(|(_, asset)| asset.path.ends_with(file));
        *found.next().map(|(id, _)| id).unwrap()
    };
    let (sound, picture, video) = (
        asset(&window, "sound.wav"),
        asset(&window, "picture.png"),
        asset(&window, "bars.m2v"),
    );
    let timeline = *window.app.session.project.timelines.keys().next().unwrap();
    let shown = |window: &Window| window.app.session.project.menu(menu).unwrap().clone();
    let timelines = |window: &Window| window.app.session.project.timelines.len();
    let mut wrong = Vec::new();
    let copy = |window: &mut Window, wrong: &mut Vec<String>, row: Selection| {
        window.app.select(row);
        in_use(window, Panel::Project);
        if !row_of(window, Action::Copy).enabled {
            wrong.push(format!("Copy of {row:?}: grey"));
        }
        act(window, Action::Copy);
        if window.app.project_clipboard != row {
            wrong.push(format!(
                "Copy of {row:?}: {:?} kept",
                window.app.project_clipboard
            ));
        }
    };
    let paste = |window: &mut Window, wrong: &mut Vec<String>, row: Selection| {
        window.app.select(Selection::Menu(menu));
        in_use(window, Panel::MenuViewer);
        if !row_of(window, Action::Paste).enabled {
            wrong.push(format!("Paste of {row:?} in the Menu Viewer: grey"));
        }
        act(window, Action::Paste);
        let _ = window.settle_media();
        let _ = window.settle();
    };
    // A sound: the menu's audio.
    copy(&mut window, &mut wrong, Selection::Asset(sound));
    if row_of(&window, Action::Paste).enabled {
        wrong.push("Paste of an asset in the Project panel: not grey".to_owned());
    }
    let before = (shown(&window), timelines(&window));
    paste(&mut window, &mut wrong, Selection::Asset(sound));
    if shown(&window).audio != Some(sound) {
        wrong.push(format!(
            "the sound pasted: the audio is {:?}",
            shown(&window).audio
        ));
    }
    // A picture: placed on the menu.
    copy(&mut window, &mut wrong, Selection::Asset(picture));
    paste(&mut window, &mut wrong, Selection::Asset(picture));
    let graphics = shown(&window).graphics;
    let placed = graphics.last().map(|graphic| &graphic.kind);
    if graphics.len() != before.0.graphics.len() + 1
        || !matches!(placed, Some(GraphicKind::Image { asset }) if *asset == picture)
    {
        wrong.push(format!("the picture pasted: {} graphics", graphics.len()));
    }
    // A video: a new timeline of it, and a button that plays it.
    copy(&mut window, &mut wrong, Selection::Asset(video));
    let known: Vec<_> = window
        .app
        .session
        .project
        .timelines
        .keys()
        .copied()
        .collect();
    paste(&mut window, &mut wrong, Selection::Asset(video));
    let made: Vec<_> = (window.app.session.project.timelines.iter())
        .filter(|(id, _)| !known.contains(id))
        .map(|(id, made)| (*id, made.video))
        .collect();
    let last = |window: &Window| {
        shown(window)
            .buttons
            .last()
            .map(|button| button.link.clone())
    };
    match made.as_slice() {
        [(id, of)] if *of == video => {
            let plays = Some(Link::Timeline {
                id: *id,
                chapter: 0,
            });
            if last(&window) != plays {
                wrong.push(format!(
                    "the video pasted: the last button plays {:?}",
                    last(&window)
                ));
            }
        }
        made => wrong.push(format!("the video pasted: timelines made {made:?}")),
    }
    // A timeline: a button that plays it (not a copy of it).
    copy(&mut window, &mut wrong, Selection::Timeline(timeline));
    let (buttons, count) = (shown(&window).buttons.len(), timelines(&window));
    paste(&mut window, &mut wrong, Selection::Timeline(timeline));
    let plays = Link::Timeline {
        id: timeline,
        chapter: 0,
    };
    if shown(&window).buttons.len() != buttons + 1 || last(&window) != Some(plays) {
        wrong.push(format!(
            "the timeline pasted: the last button plays {:?}",
            last(&window)
        ));
    }
    if timelines(&window) != count {
        wrong.push("the timeline pasted: copied".to_owned());
    }
    // The menu itself: a button that shows it.
    copy(&mut window, &mut wrong, Selection::Menu(menu));
    let menus = window.app.session.project.menus.len();
    paste(&mut window, &mut wrong, Selection::Menu(menu));
    let shows = Link::Menu {
        id: menu,
        button: None,
    };
    if last(&window) != Some(shows) || window.app.session.project.menus.len() != menus {
        wrong.push(format!(
            "the menu pasted: the last button plays {:?}",
            last(&window)
        ));
    }
    // A timeline in the Timeline Viewer in use: grey, and its key makes nothing.
    copy(&mut window, &mut wrong, Selection::Timeline(timeline));
    window.app.select(Selection::Timeline(timeline));
    in_use(&mut window, Panel::TimelineViewer);
    let count = timelines(&window);
    if row_of(&window, Action::Paste).enabled {
        wrong.push("Paste of a timeline in the Timeline Viewer: not grey".to_owned());
    }
    act(&mut window, Action::Paste);
    if timelines(&window) != count {
        wrong.push("Paste of a timeline in the Timeline Viewer: copied".to_owned());
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// M6.1692 (Encore CS6, docs/encore-behavior.md 9.158): the buttons pasted on a menu in the Menu Viewer (the Library's
/// default button) go, as Encore's, from the title-safe area's corner down a column a button high, past a button in the
/// way and touching it (before: centred across, 16 px below the lowest button).
#[test]
fn buttons_pasted_on_a_menu_go_down_from_the_title_safe_corner() {
    let dir = disccraft_test_support::TempDir::new("paste-spots").unwrap();
    let state = State {
        name: "",
        kind: MENU,
        set_up: |window| in_use(window, Panel::MenuViewer),
    };
    let (mut window, _) = window_in(dir.path(), &state);
    let made = window.run("menu.create", json!({ "name": "Spots" }));
    let menu = disccraft_project::MenuId(made["menu"].as_u64().unwrap());
    let timeline = *window.app.session.project.timelines.keys().next().unwrap();
    let paste = |window: &mut Window| {
        window.app.select(Selection::Timeline(timeline));
        in_use(window, Panel::Project);
        act(window, Action::Copy);
        window.app.select(Selection::Menu(menu));
        in_use(window, Panel::MenuViewer);
        act(window, Action::Paste);
    };
    let rects = |window: &Window| -> Vec<(u16, u16, u16, u16)> {
        let menu = window.app.session.project.menu(menu).unwrap();
        (menu.buttons.iter())
            .map(|button| (button.rect.x, button.rect.y, button.rect.w, button.rect.h))
            .collect()
    };
    paste(&mut window);
    let (_, _, w, h) = *rects(&window).first().unwrap();
    // A button in the way of the third place.
    let _ = window.run(
        "menu.addButton",
        json!({ "menu": menu.0, "label": "In the way", "rect": {
            "x": 100, "y": 48 + 2 * h + 4, "w": 20, "h": 10 } }),
    );
    paste(&mut window);
    paste(&mut window);
    let mut placed = rects(&window);
    let _ = placed.remove(1);
    assert_eq!(
        placed,
        [(72, 48, w, h), (72, 48 + h, w, h), (72, 48 + 3 * h, w, h)]
    );
}

/// M6.1696: buttons copied in another DiscCraft after a Project panel row was copied here are what Ctrl+V pastes (they
/// took the place of the row's name on the system's clipboard, which Copy put there), as after things chosen together
/// (M6.1498): with the Menu Viewer in use they go on its menu, and with the Project panel in use the row is not copied.
/// Before, the row copied here was pasted in their place: a sound was made the menu's audio (M6.1687), a timeline a button
/// that plays it, or a copy of the timeline in the Project panel. And the text of a Ctrl+V is that paste's alone: one that
/// no paste took (in the Timeline Viewer in use) was pasted by a later Edit ▸ Paste from the menu bar, in the place of the
/// button copied here then.
#[test]
fn buttons_copied_in_another_disccraft_after_a_row_are_what_paste_makes() {
    use crate::button_edit::{Clip, ClipButton, clipboard_text};
    let dir = disccraft_test_support::TempDir::new("paste-other-buttons").unwrap();
    let state = State {
        name: "",
        kind: MENU,
        set_up: |window| in_use(window, Panel::MenuViewer),
    };
    let (mut window, _) = window_in(dir.path(), &state);
    let Selection::Menu(menu) = window.app.selection else {
        panic!("no menu chosen");
    };
    let project = &window.app.session.project;
    let sound = (project.assets.iter())
        .find(|(_, asset)| asset.kind == disccraft_project::AssetKind::Audio)
        .map(|(id, _)| *id)
        .unwrap();
    let timeline = *project.timelines.keys().next().unwrap();
    // What another DiscCraft put on the system's clipboard as it copied a button.
    let mut other = Clip::default();
    other.buttons = vec![ClipButton {
        label: "Copied over there".to_owned(),
        rect: disccraft_project::Rect {
            x: 40,
            y: 40,
            w: 120,
            h: 40,
        },
        target: disccraft_project::Link::Stop,
        auto_activate: false,
        button: None,
    }];
    let text = clipboard_text(&other).unwrap();
    let shown = |window: &Window| window.app.session.project.menu(menu).unwrap().clone();
    let timelines = |window: &Window| window.app.session.project.timelines.len();
    let added = |window: &Window, before: usize| -> Vec<String> {
        let buttons = shown(window).buttons.into_iter().skip(before);
        buttons.map(|button| button.label).collect()
    };
    let key = |window: &mut Window, text: &str| {
        let _ = window.pass(vec![egui::Event::Paste(text.to_owned())]);
        let _ = window.settle_media();
        let _ = window.settle();
    };
    let copy = |window: &mut Window, row: Selection| {
        window.app.select(row);
        in_use(window, Panel::Project);
        act(window, Action::Copy);
        assert_eq!(window.app.project_clipboard, row);
    };
    let mut wrong = Vec::new();
    for row in [Selection::Asset(sound), Selection::Timeline(timeline)] {
        copy(&mut window, row);
        window.app.select(Selection::Menu(menu));
        in_use(&mut window, Panel::MenuViewer);
        let (before, count) = (shown(&window), timelines(&window));
        key(&mut window, &text);
        let now = shown(&window);
        let pasted = added(&window, before.buttons.len());
        if pasted != ["Copied over there"]
            || now.audio != before.audio
            || timelines(&window) != count
        {
            wrong.push(format!(
                "{row:?} copied here, a button over there: pasted {pasted:?}, the audio {:?}",
                now.audio
            ));
        }
    }
    // The Project panel in use: the timeline copied here is not copied.
    copy(&mut window, Selection::Timeline(timeline));
    let count = timelines(&window);
    key(&mut window, &text);
    if timelines(&window) != count {
        wrong.push("in the Project panel: the timeline copied here was copied".to_owned());
    }
    // A Ctrl+V that no paste takes, then a button copied here and pasted from the menu bar.
    window.app.select(Selection::Timeline(timeline));
    in_use(&mut window, Panel::TimelineViewer);
    key(&mut window, &text);
    window.app.select(Selection::Menu(menu));
    in_use(&mut window, Panel::MenuViewer);
    window.app.select_only_button(menu, 0);
    let own = shown(&window).buttons[0].label.clone();
    act(&mut window, Action::Copy);
    let before = shown(&window).buttons.len();
    act(&mut window, Action::Paste);
    let pasted = added(&window, before);
    if pasted != [own.clone()] {
        wrong.push(format!(
            "the bar's Paste after {own:?} was copied here: pasted {pasted:?}"
        ));
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// M6.1516: in the Timeline Viewer in use, the Edit menu is of what is chosen in the timeline, as in Encore CS6
/// (docs/encore-behavior.md 9.130): with nothing chosen, Cut, Copy, Rename… and Ripple Delete are grey and their keys do
/// nothing (Duplicate, Copy and Rename… acted on the timeline itself, and Ripple Delete took the video clip under the
/// playhead); with a video clip chosen alone, Cut takes it away, Copy keeps nothing (it copied the timeline) and Ripple
/// Delete takes it; with a sound clip chosen alone, Ripple Delete takes that clip (it took the video clip under the
/// playhead).
#[test]
fn the_edit_menu_in_the_timeline_viewer_is_of_the_clips_chosen() {
    use crate::timeline_view::ClipPick;
    let dir = disccraft_test_support::TempDir::new("timeline-edit").unwrap();
    let state = (STATES.iter())
        .find(|state| state.name == "a timeline of two clips in its viewer")
        .unwrap();
    let (mut window, dialogs) = window_in(dir.path(), state);
    let Selection::Timeline(id) = window.app.selection else {
        panic!("{:?}", window.app.selection);
    };
    let timeline = |window: &Window| window.app.session.project.timeline(id).cloned().unwrap();
    let count = |window: &Window| window.app.session.project.timelines.len();
    let (before, timelines) = (timeline(&window), count(&window));
    assert_eq!(before.more_video.len(), 1);
    assert!(!before.audio.is_empty());
    let mut wrong = Vec::new();
    for action in [
        Action::Cut,
        Action::Copy,
        Action::Rename,
        Action::RippleDelete,
    ] {
        if row_of(&window, action).enabled {
            wrong.push(format!("{action:?} can be chosen with nothing chosen"));
        }
    }
    // (Their keys: nothing changes. Duplicate copies a subtitle track there as before, not the timeline.)
    for action in [Action::Copy, Action::Rename, Action::RippleDelete] {
        let was = seen(&window, &dialogs);
        act(&mut window, action);
        if seen(&window, &dialogs) != was {
            wrong.push(format!("{action:?} with nothing chosen did something"));
        }
    }
    // (A step a row made, taken back.)
    let steps = |window: &Window| seen(window, &dialogs).undo;
    let back = |window: &mut Window, was: usize| {
        if steps(window) > was {
            let _ = window.run("edit.undo", serde_json::json!({}));
        }
    };
    let was = steps(&window);
    act(&mut window, Action::Duplicate);
    if count(&window) != timelines {
        wrong.push("Duplicate with nothing chosen made a timeline".to_owned());
    }
    back(&mut window, was);
    // A video clip chosen alone.
    let choose = |window: &mut Window, pick| {
        window.app.choose_clips(id, vec![pick]);
        let _ = window.settle();
    };
    choose(&mut window, ClipPick::Video(0));
    for (action, enabled) in [
        (Action::Cut, true),
        (Action::Copy, true),
        (Action::Rename, false),
        (Action::RippleDelete, true),
    ] {
        if row_of(&window, action).enabled != enabled {
            wrong.push(format!("{action:?} with a clip chosen: not {enabled}"));
        }
    }
    act(&mut window, Action::Copy);
    if window.app.project_clipboard != Selection::None || timeline(&window) != before {
        wrong.push(format!(
            "Copy of a clip: {:?}",
            window.app.project_clipboard
        ));
    }
    let was = steps(&window);
    act(&mut window, Action::RippleDelete);
    if !timeline(&window).more_video.is_empty() {
        wrong.push("Ripple Delete of a clip: it stays".to_owned());
    }
    back(&mut window, was);
    choose(&mut window, ClipPick::Video(1));
    let was = steps(&window);
    act(&mut window, Action::Cut);
    if timeline(&window).more_video.len() == before.more_video.len() {
        wrong.push("Cut of a clip: it stays".to_owned());
    }
    back(&mut window, was);
    if timeline(&window) != before {
        wrong.push("not back after the undo".to_owned());
    }
    // A sound clip chosen alone.
    choose(&mut window, ClipPick::Audio(0, 0));
    if !row_of(&window, Action::RippleDelete).enabled {
        wrong.push("Ripple Delete with a sound clip chosen: grey".to_owned());
    }
    act(&mut window, Action::RippleDelete);
    let after = timeline(&window);
    if after.more_video != before.more_video || after.audio == before.audio {
        wrong.push(format!(
            "Ripple Delete of a sound clip: {} video clips, the sound {}",
            after.more_video.len() + 1,
            if after.audio == before.audio {
                "the same"
            } else {
                "changed"
            }
        ));
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
