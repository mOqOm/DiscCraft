//! M6.603: the UI sweep: what a person can press in DiscCraft's window, pressed by a test.
//!
//! A project with something of every kind is made through the engine's commands: a timeline with sound, subtitles
//! and chapters, an empty timeline (with nothing selected only; nothing leads to it, so that it is left off the disc and
//! the preview opens without it), menus whose buttons link to each other (and to the slideshow) and one with
//! no buttons (an item with several problems for Check Project), a picture, a shape and a text on the main menu, a
//! slideshow, a playlist and a chapter playlist, first play. For each kind of
//! selection (nothing, an asset, a timeline, a menu with its first button, a slideshow, a playlist, a chapter
//! playlist), every action of the menus and shortcuts ([`Action::ALL`]) runs; then the controls the window shows
//! (AccessKit's nodes that take a click) are clicked one after another, what each opens included, until none is left
//! or the budget is spent. The window's own controls are clicked once for each kind of selection, the ones an action
//! opened once for that action.
//!
//! M6.606: besides clicks ([`Gesture`]), the shortcuts and other keys as a keyboard sends them, keys and the wheel
//! over each part of the window, the items painted on canvases (a timeline's clips, a flowchart's boxes: a text over
//! a widget much larger than it, found with egui's hit test) clicked, double-clicked and dragged, and whatever takes a
//! drag dragged a step each way and onto the other parts of the window.
//!
//! What counts as a problem: a panic in a pass (it stops that run; the sweep goes on with a new window) or one the app
//! caught, a widget id used twice in a pass (egui paints "Second use of … ID"), a button of a picture or a symbol alone
//! without a name for assistive technology ([`unnamed_widgets`]), a job that stopped unexpectedly, and a pass slower
//! than 10 s; a pass that does not end (a freeze) stops the tests with how it was reached. The sandbox
//! ([`crate::sandbox`]) keeps it all in the process: no program is started, no disc written, no sound played; file
//! dialogs are cancelled.
//!
//! `DISCCRAFT_SWEEP=deep` sweeps further (`cargo test -p disccraft-ui-egui --lib ui_sweep -- --nocapture
//! --test-threads 21`): no budget, every key over every part, file dialogs answered with the sweep's files, text typed
//! into the fields, right and double clicks. `cargo xtask coverage` measures how much of the window's code it reaches.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use std::hash::{Hash, Hasher};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use craft_dialogs::{Answer, Kind, MessageResult, Request};
use disccraft_project::{AssetId, MenuId, TimelineId};
use egui::accesskit::{Action as Act, Node, NodeId, Role};
use serde_json::{Value, json};

use crate::actions::Action;
use crate::app::{DiscCraftApp, Selection};
use crate::sandbox::Sandbox;

/// The window's size in the sweep (points).
const SCREEN: egui::Vec2 = egui::vec2(1600.0, 1000.0);

/// M6.1463: the passes with nothing a double click is given before the pass that looks. Both its clicks come in one
/// pass, and craft-ui reads a press's phases one a pass: the first click's release gives way to the second press in that
/// pass, which then reads its press and its release in the passes after it, and a control of a sheet in Properties or of
/// the chapter playlist's lists is done a pass later still (its click, in the pass after the one it came in). With fewer,
/// the second click was done at the next gesture, which then had two undo steps ("Add Chapter + Delete Entry", "Set
/// Slideshow Manual Advance + Create Slide Subtitle"), and the gesture that made it one.
pub(crate) const PASSES_AFTER_DOUBLE_CLICK: usize = 2;

/// M6.1473: the window's history ([`Sweep::history`]) has this line where the sweep pressed Escape twice to close what the
/// window's last gestures opened, back to its own ([`Depth::opened`], not deep), and [`ESCAPED`] where it pressed it once
/// after an action's run had done what it opened, as [`ui_sweep_replay`] does them again (they were not in it).
const ESCAPED_TWICE: &str = "(Escape twice)";

/// M6.1473: see [`ESCAPED_TWICE`].
const ESCAPED: &str = "(Escape)";

/// M6.1473: between a gesture's name and its control's key ([`Control::key`]: its role, name and window) in the window's
/// history, for [`ui_sweep_replay`] to find the control the sweep did it on. It found the first of that name, and names
/// repeat (two **オーディオ**, in the Project panel and in Properties): a deep replay went another way 30 to 45 gestures in.
const KEY_MARK: char = '\u{1f}';

/// What is selected when an action runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pick {
    Nothing,
    Asset,
    Timeline,
    Menu,
    /// The menu made from a layered PSD with a page (its Layers panel lists the PSD's layer tree).
    PsdMenu,
    /// The main menu's text object (its sheet in Properties, the Character panel, the actions on a text).
    MenuText,
    /// The main menu's picture layer (its sheet, its handles, the actions on a graphic).
    MenuGraphic,
    Slideshow,
    Playlist,
    ChapterPlaylist,
}

/// How far the sweep goes.
#[derive(Clone, Copy, Debug)]
struct Depth {
    /// Clicks after each action (the window's own controls are clicked in the first run of each selection).
    clicks: usize,
    /// Gestures after an action that brings a panel forward (Window ▸ Flowchart and the like).
    panel_clicks: usize,
    /// Save and folder dialogs answered in the sweep's folder (else cancelled; a folder starts a build). Open
    /// dialogs are always answered with the sweep's files.
    answer_files: bool,
    /// Text typed into the fields that take it.
    typing: bool,
    /// Right clicks on the controls.
    right_clicks: bool,
    /// Double clicks on the controls (the items painted on a canvas are always double-clicked).
    double_clicks: bool,
    /// The items painted on each canvas (a timeline's clips, a flowchart's boxes) clicked and dragged.
    canvas_items: usize,
    /// The places of the window a drag is let go over (besides a step each way).
    drop_places: usize,
    /// The small shapes on each canvas (ports, handles) dragged onto its items.
    canvas_marks: usize,
    /// In the run with nothing run: the gestures for what one of the window's own gestures opened (then Escape).
    opened: usize,
    /// Every key and wheel over each part of the window (else a few, over at most 10 parts of each window).
    all_part_inputs: bool,
    /// The steps each way a drag is tried with (right, down, left, up).
    drag_steps: usize,
    /// The windows the window's own gestures are done in, at most (a gesture such as New Project takes the rest off
    /// the screen: they are done in a new window).
    window_runs: usize,
}

impl Depth {
    fn from_env() -> Self {
        let mode = std::env::var("DISCCRAFT_SWEEP");
        if mode
            .as_deref()
            .is_ok_and(|mode| mode == "deep" || mode == "wide")
        {
            let deep = Self {
                clicks: usize::MAX,
                panel_clicks: usize::MAX,
                answer_files: true,
                typing: true,
                right_clicks: true,
                double_clicks: true,
                canvas_items: 40,
                drop_places: 16,
                canvas_marks: 30,
                opened: usize::MAX,
                all_part_inputs: true,
                drag_steps: 4,
                window_runs: 20,
            };
            // M6.1715: `wide`: the window's own gestures of deep mode (with its double and right clicks, typing and
            // items of canvases), what each opens followed as far as the ordinary sweep does. Deep mode follows all of
            // it, and does some tens of the window's thousands in 800 s of work: with `DISCCRAFT_SWEEP_FROM`, this
            // goes over many more of them.
            if mode.as_deref() == Ok("wide") {
                Self { opened: 2, ..deep }
            } else {
                deep
            }
        } else {
            Self {
                clicks: 12,
                panel_clicks: 40,
                answer_files: false,
                typing: false,
                right_clicks: false,
                double_clicks: false,
                canvas_items: 4,
                drop_places: 2,
                canvas_marks: 3,
                opened: 2,
                all_part_inputs: false,
                drag_steps: 1,
                window_runs: 4,
            }
        }
    }
}

thread_local! {
    /// The panics of this thread while a pass runs (the app's own catches included): message and place.
    static CAUGHT: RefCell<Option<Vec<String>>> = const { RefCell::new(None) };
}

/// Notes the sweep thread's panics in [`CAUGHT`]; every other panic goes to the hook there was.
fn install_panic_note() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let message = info
                .payload()
                .downcast_ref::<&str>()
                .map(|text| (*text).to_owned())
                .or_else(|| info.payload().downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "(no message)".to_owned());
            let place = info
                .location()
                .map(|at| format!("{}:{}", at.file(), at.line()))
                .unwrap_or_default();
            let noted = CAUGHT
                .try_with(|caught| {
                    caught
                        .borrow_mut()
                        .as_mut()
                        .map(|list| list.push(format!("{message} (at {place})")))
                        .is_some()
                })
                .unwrap_or(false);
            if !noted {
                previous(info);
            }
        }));
    });
}

/// The project's items the selections pick.
#[derive(Clone, Copy, Debug)]
struct Ids {
    asset: AssetId,
    timeline: TimelineId,
    menu: MenuId,
    psd_menu: MenuId,
    slideshow: u64,
    playlist: u64,
    chapter_playlist: u64,
    /// The main menu's buttons that play the video that can be read and the slideshow, counted from 1 as the preview
    /// counts them.
    bars_button: u64,
    photos_button: u64,
}

/// What the sweep does to a control.
#[derive(Clone, Debug)]
enum Gesture {
    /// A click (deep: then text typed into a field, or a right click).
    Click,
    /// Two clicks at once.
    DoubleClick,
    /// A click with the right button (a context menu).
    RightClick,
    /// Events (keys, typed text, the wheel) with the pointer over the control and `modifiers` held.
    Input {
        events: Vec<egui::Event>,
        modifiers: egui::Modifiers,
    },
    /// The pointer pressed on the control, moved to `to` and let go there.
    Drag { to: egui::Pos2 },
    /// A key pressed with the pointer over the control (a menu editor's tool), then a drag to `to` (a click when
    /// `to` is where it starts): what the tool draws or does.
    KeyDrag { key: egui::Key, to: egui::Pos2 },
}

impl Gesture {
    /// The kind, for the report: clicks, double clicks, keys and the wheel, drags, right clicks.
    fn rank(&self) -> u8 {
        match self {
            Self::Click => 0,
            Self::DoubleClick => 1,
            Self::Input { .. } => 2,
            Self::Drag { .. } | Self::KeyDrag { .. } => 3,
            Self::RightClick => 4,
        }
    }
}

impl Control {
    /// The order the sweep tries what a window offers in: clicks, double clicks, drags, keys over a part, the
    /// shortcuts (New Project and the like change the whole window), what closes something.
    fn tier(&self) -> u8 {
        if closes(&self.label) {
            return 9;
        }
        match self.gesture {
            Gesture::Click => 0,
            Gesture::DoubleClick | Gesture::RightClick => 1,
            Gesture::Drag { .. } | Gesture::KeyDrag { .. } => 2,
            Gesture::Input { .. } if self.key.starts_with("|keys|") => 4,
            Gesture::Input { .. } => 3,
        }
    }
}

/// A control the window shows (or a place in it) and what the sweep does there.
#[derive(Clone, Debug)]
struct Control {
    /// What it is and where (role, label, the window it is in), and the gesture.
    key: String,
    /// Its name for the report.
    label: String,
    at: egui::Pos2,
    /// A field that takes text.
    text: bool,
    /// AccessKit offers a click on it.
    clickable: bool,
    gesture: Gesture,
}

/// What a pass showed.
#[derive(Default)]
struct Seen {
    controls: Vec<Control>,
    /// Widget ids used twice.
    clashes: Vec<String>,
    /// The window's nodes and what was painted where, for [`World::more`].
    nodes: Vec<(NodeId, Node)>,
    texts: Vec<(String, egui::Rect)>,
    /// The small shapes painted (a port, a handle, an icon): where they are seen.
    marks: Vec<egui::Rect>,
    /// The buttons that show only a picture or a symbol and have no name.
    unnamed: Vec<Unnamed>,
    /// The rows that the keys of their list do not go to (M6.1186).
    unkeyed: Vec<Unnamed>,
    /// The drags and the items on canvases are in `controls` too.
    full: bool,
}

/// One window with the sweep's project, driven pass by pass.
struct World {
    ctx: egui::Context,
    app: DiscCraftApp,
    ids: Ids,
    time: f64,
    depth: Depth,
    /// The modifier keys held.
    held: egui::Modifiers,
    /// The last answer of [`Self::more`]: what the window showed, the drags and items on canvases in it.
    last_more: RefCell<Option<(u64, Vec<Control>)>>,
}

/// The files the project is made of (and file dialogs are answered with), in `dir`.
/// (`psd`: the layered PSD too, which the sweeps have and the other tests leave out. M9.164: in every sweep's project,
/// not in [`Pick::PsdMenu`]'s alone, as reading one of this size no longer takes seconds on the gate's busy machine.)
pub(crate) fn write_files(dir: &Path, psd: bool) -> Vec<PathBuf> {
    std::fs::create_dir_all(dir).unwrap();
    // A second of quiet 48 kHz stereo sound.
    let samples = 48_000_u32 * 2;
    let mut wav = Vec::new();
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + samples * 2).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16_u32.to_le_bytes());
    wav.extend_from_slice(&1_u16.to_le_bytes());
    wav.extend_from_slice(&2_u16.to_le_bytes());
    wav.extend_from_slice(&48_000_u32.to_le_bytes());
    wav.extend_from_slice(&(48_000_u32 * 4).to_le_bytes());
    wav.extend_from_slice(&4_u16.to_le_bytes());
    wav.extend_from_slice(&16_u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(samples * 2).to_le_bytes());
    wav.resize(wav.len() + (samples * 2) as usize, 0);
    let sound = dir.join("sound.wav");
    std::fs::write(&sound, wav).unwrap();
    // A 64 × 48 picture.
    let picture = dir.join("picture.png");
    {
        let file = std::fs::File::create(&picture).unwrap();
        let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), 64, 48);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        let pixels: Vec<u8> = (0..64 * 48 * 3).map(|n| (n % 251) as u8).collect();
        writer.write_image_data(&pixels).unwrap();
    }
    let subtitles = dir.join("subtitles.srt");
    std::fs::write(
        &subtitles,
        "1\n00:00:00,500 --> 00:00:02,000\nHello\n\n2\n00:00:02,500 --> 00:00:04,000\nSecond line\n",
    )
    .unwrap();
    // A video file that is not one (what a damaged file looks like to DiscCraft).
    let video = dir.join("video.mp4");
    std::fs::write(&video, b"not a video").unwrap();
    // An image script (Encore's): a subtitle that is the picture.
    let script = dir.join("script.txt");
    std::fs::write(&script, "1 00:00:00:10 00:00:01:00 picture.png\n").unwrap();
    let mut files = vec![video, sound, picture, subtitles, script];
    if psd {
        files.push(write_menu_psd(dir));
    }
    files.push(write_bars(dir));
    files
}

/// M6.1575: the sweep's video that can be read, `bars.m2v`: 4 s (120 pictures) of colour bars as a DVD has them
/// (MPEG-2, NTSC, 720 × 480, 4:3), made with DiscCraft's own encoder, so that the window's tests have the same project
/// without ffmpeg (AGENTS.md rule 9). It was a copy of the fixture the tests that use ffmpeg make, there only after
/// they had run: without it the project had no video that can be read, and Edit ▸ Ripple Delete did nothing of the
/// clips of the other. Made once in the process, then copied (M6.1617: by the test support, which makes the video of
/// the other tests that read one too).
pub(crate) fn write_bars(dir: &Path) -> PathBuf {
    let path = dir.join("bars.m2v");
    disccraft_test_support::made::bars(&path).unwrap();
    path
}

/// A layered PSD made as menus are in Photoshop (M6.614): a background, a hidden layer, two button sets (one with a
/// subpicture layer), a plain group and a page's `(#)` group with its own buttons: imported as a menu with two pages.
/// Written once (its pages are then drawn from the menus' cache, kept by the file's time, in every run). M9.164: made
/// once in the process, then copied: PhotoCraft's writer takes seconds on the gate's busy machine. It states NTSC's
/// pixels (resource 1064), so it fills the frame.
pub(crate) fn write_menu_psd(dir: &Path) -> PathBuf {
    static MADE: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    let path = dir.join("menu.psd");
    if path.is_file() {
        return path;
    }
    let made = MADE.get_or_init(|| {
        make_menu_psd(&path);
        std::fs::read(&path).unwrap()
    });
    std::fs::write(&path, made).unwrap();
    path
}

/// [`write_menu_psd`]'s PSD, made at `path`.
fn make_menu_psd(path: &Path) {
    use disccraft_photo::PsdLayer;
    let (w, h) = (720_u32, 480_u32);
    let fill = |(x0, y0, x1, y1): (u32, u32, u32, u32), colour: [u8; 4]| {
        let mut rgba = vec![0_u8; (w * h * 4) as usize];
        for y in y0..y1 {
            for x in x0..x1 {
                let at = ((y * w + x) * 4) as usize;
                rgba[at..at + 4].copy_from_slice(&colour);
            }
        }
        rgba
    };
    let raster = |name: &str, rgba: Vec<u8>, visible: bool| PsdLayer::Raster {
        name: name.to_owned(),
        rgba,
        visible,
    };
    let button = |name: &str, x: u32, y: u32, highlight: bool| {
        let mut children = vec![raster(
            name,
            fill((x, y, x + 160, y + 40), [255, 255, 255, 255]),
            true,
        )];
        if highlight {
            children.push(raster(
                "(=1) highlight",
                fill((x, y + 36, x + 160, y + 40), [255, 0, 0, 255]),
                true,
            ));
        }
        PsdLayer::Group {
            name: format!("(+) {name}"),
            id: None,
            children,
        }
    };
    disccraft_photo::write_layered_psd(
        path,
        w,
        h,
        &[
            raster("Background", fill((0, 0, w, h), [20, 30, 90, 255]), true),
            raster("Hidden", fill((600, 20, 700, 80), [0, 200, 0, 255]), false),
            button("Play", 80, 320, true),
            button("Next", 400, 320, false),
            PsdLayer::Group {
                name: "Decor".to_owned(),
                id: None,
                children: vec![raster(
                    "Star",
                    fill((40, 40, 90, 90), [255, 220, 0, 255]),
                    true,
                )],
            },
            PsdLayer::Group {
                name: "(#) Episodes".to_owned(),
                id: None,
                children: vec![
                    raster(
                        "Episode art",
                        fill((500, 40, 620, 120), [200, 0, 0, 255]),
                        true,
                    ),
                    button("Episode 1", 80, 200, false),
                    button("Back", 400, 380, false),
                ],
            },
        ],
    )
    .unwrap();
    // As Photoshop's NTSC DV preset and DiscCraft's own PSDs state it (M6.1296): without it the frame-sized PSD is
    // one of square pixels, letterboxed as Encore does.
    disccraft_photo::state_pixel_aspect(path, (10, 11)).unwrap();
}

/// The first number in a command's answer under `key` (else any number in it).
fn id_of(value: &Value, key: &str) -> u64 {
    value
        .get(key)
        .and_then(Value::as_u64)
        .or_else(|| {
            value
                .as_object()
                .and_then(|object| object.values().find_map(Value::as_u64))
        })
        .unwrap_or_else(|| panic!("no {key} in {value}"))
}

impl World {
    /// (With `pick` [`Pick::Nothing`], the project has an empty timeline, which Check Project says is left off the disc.
    /// The preview opens without it.)
    fn new(dir: &Path, depth: Depth, pick: Pick) -> Self {
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        ctx.enable_accesskit();
        let mut app = DiscCraftApp::new(&ctx);
        app.welcome.open = false;
        let files = write_files(dir, true);
        let answer_files = depth.answer_files;
        let dir_owned = dir.to_path_buf();
        let all = files.clone();
        app.dialogs.set_override(Some(Box::new(move |request| {
            answer(request, answer_files, &dir_owned, &all)
        })));
        let mut run = |id: &str, params: Value| -> Value {
            app.run_command_for(id, params.clone())
                .unwrap_or_else(|error| panic!("{id} {params}: {error}"))
        };
        let _ = run("file.saveAs", json!({ "path": dir.join("sweep.dcproj") }));
        let mut assets = Vec::new();
        // (The image script is for the file dialogs only; the PSD becomes a menu.)
        for file in files.iter().filter(|file| {
            file.extension()
                .is_none_or(|ext| ext != "txt" && ext != "psd")
        }) {
            assets.push(id_of(
                &run("asset.import", json!({ "path": file })),
                "asset",
            ));
        }
        let (video, sound, picture, subtitles) = (assets[0], assets[1], assets[2], assets[3]);
        let timeline = id_of(
            &run("timeline.create", json!({ "asset": video, "name": "Main" })),
            "timeline",
        );
        let _ = run(
            "timeline.addAudioTrack",
            json!({ "timeline": timeline, "asset": sound, "language": "ja" }),
        );
        let _ = run(
            "timeline.addSubtitleTrack",
            json!({ "timeline": timeline, "asset": subtitles, "language": "ja" }),
        );
        let _ = app.run_command_for(
            "timeline.addChapter",
            json!({ "timeline": timeline, "time": 0, "name": "Start" }),
        );
        let bars = id_of(
            &app.run_command_for(
                "timeline.create",
                json!({ "asset": assets[4], "name": "Bars" }),
            )
            .unwrap_or_else(|error| panic!("timeline.create Bars: {error}")),
            "timeline",
        );
        let mut run = |id: &str, params: Value| -> Value {
            app.run_command_for(id, params.clone())
                .unwrap_or_else(|error| panic!("{id} {params}: {error}"))
        };
        if pick == Pick::Nothing {
            let _ = run("timeline.create", json!({ "name": "Empty" }));
        }
        let menu = id_of(&run("menu.create", json!({ "name": "Main Menu" })), "menu");
        let chapters = id_of(&run("menu.create", json!({ "name": "Chapters" })), "menu");
        let _ = run("menu.create", json!({ "name": "No Buttons" }));
        // The first button (selected in the preview) plays the video that can be read.
        let _ = run(
            "menu.addButton",
            json!({ "menu": menu, "label": "Play Bars", "target": { "timeline": bars, "chapter": 0 } }),
        );
        let _ = run(
            "menu.addButton",
            json!({ "menu": menu, "label": "Play", "target": { "timeline": timeline, "chapter": 0 } }),
        );
        let _ = run(
            "menu.addButton",
            json!({ "menu": menu, "label": "Chapters", "target": { "menu": chapters } }),
        );
        let _ = run(
            "menu.addButton",
            json!({ "menu": menu, "label": "Nowhere" }),
        );
        let _ = run(
            "menu.addButton",
            json!({ "menu": chapters, "label": "Back", "target": { "menu": menu } }),
        );
        let slideshow = id_of(
            &run("slideshow.create", json!({ "name": "Photos" })),
            "slideshow",
        );
        let _ = run(
            "slideshow.addSlide",
            json!({ "slideshow": slideshow, "asset": picture }),
        );
        let _ = run(
            "slideshow.addAudioClip",
            json!({ "slideshow": slideshow, "asset": sound }),
        );
        // The main menu's graphic layers: a picture, a shape and a text (selected, moved, resized, their sheets).
        let _ = run(
            "menu.addImage",
            json!({ "menu": menu, "asset": picture, "x": 420, "y": 60, "w": 120, "h": 90 }),
        );
        let _ = run(
            "menu.addShape",
            json!({ "menu": menu, "shape": "ellipse", "color": "#3080ff", "x": 80, "y": 330, "w": 100, "h": 60 }),
        );
        let _ = run(
            "menu.addText",
            json!({ "menu": menu, "text": "Welcome", "x": 260, "y": 40, "size": 36 }),
        );
        let photos_button = id_of(
            &run(
                "menu.addButton",
                json!({ "menu": menu, "label": "Photos", "target": { "slideshow": slideshow } }),
            ),
            "button",
        ) + 1;
        let playlist = id_of(
            &run(
                "playlist.create",
                json!({ "name": "All", "items": [timeline] }),
            ),
            "playlist",
        );
        let chapter_playlist = id_of(
            &run(
                "chapterplaylist.create",
                json!({ "timeline": timeline, "name": "Highlights" }),
            ),
            "chapterPlaylist",
        );
        // (A chapter playlist with no entries stops the preview and the build: the project is otherwise whole.)
        let _ = run(
            "chapterplaylist.addChapter",
            json!({ "chapterPlaylist": chapter_playlist, "chapter": 0 }),
        );
        // A page of the main menu (its Layers panel's `(#)` rows), and the menu made from the PSD with a page.
        let _ = run("menu.addPage", json!({ "menu": menu }));
        let psd_menu = MenuId(id_of(
            &run("menu.import", json!({ "path": dir.join("menu.psd") })),
            "menu",
        ));
        let _ = run("nav.setFirstPlay", json!({ "target": { "menu": menu } }));
        // M6.618: a dual-layer DVD with its break set by hand at the main timeline's start (the Build tab's Layer
        // Break takes input only on a DVD9, and shows its timeline, time and Playhead only for a manual break).
        let _ = run("disc.setCapacity", json!({ "capacity": "dvd9" }));
        let _ = run(
            "disc.setLayerBreak",
            json!({ "timeline": timeline, "time": 0 }),
        );
        // The library's own items (M6.616), one of each kind as Library ▸ New Item makes them from the main menu, and
        // a set of one's own with one in it (else the library has only its built-in items: placing, replacing and
        // removing one's own were never reached). Set here, not loaded: the sweeps' runs save the library.
        {
            use crate::user_library::{UserItem, UserItemKind, UserLibrary};
            let project = &app.session.project;
            let main = project.menu(MenuId(menu)).cloned().unwrap();
            let item = |name: &str, kind: UserItemKind, set: &str| UserItem {
                name: name.to_owned(),
                kind,
                set: set.to_owned(),
                default_for: Vec::new(),
            };
            let items = vec![
                item(
                    "Saved Menu",
                    UserItemKind::Menu(project.menu_spec(MenuId(menu)).unwrap()),
                    "",
                ),
                item(
                    "Saved Button",
                    UserItemKind::Button(project.button_spec(MenuId(menu), 0).unwrap()),
                    "",
                ),
                item("Saved Text", UserItemKind::Text(main.texts[0].clone()), ""),
                item(
                    "Saved Colour",
                    UserItemKind::Background([20, 90, 40]),
                    "Mine",
                ),
                item(
                    "Saved Layers",
                    UserItemKind::Layers(app.layer_item(main.graphics.clone())),
                    "Mine",
                ),
            ];
            app.user_library = UserLibrary {
                items,
                sets: vec!["Mine".to_owned()],
                ..UserLibrary::default()
            };
        }
        // M6.621: the PSD's pages and layer tree read here, outside the timed passes, into the caches the window draws
        // from, as they are the same in every run (the passes are timed for freezes).
        if let Some(found) = app.session.project.menu(psd_menu).cloned() {
            let _ = app.render_menu_picture(&found);
            let _ = crate::layers_panel::kept_psd_tree(&dir.join("menu.psd").to_string_lossy());
        }
        Self {
            ctx,
            app,
            ids: Ids {
                asset: AssetId(picture),
                timeline: TimelineId(timeline),
                menu: MenuId(menu),
                psd_menu,
                slideshow,
                playlist,
                chapter_playlist,
                bars_button: 1,
                photos_button,
            },
            time: 0.0,
            depth,
            held: egui::Modifiers::NONE,
            last_more: RefCell::new(None),
        }
    }

    fn select(&mut self, pick: Pick) {
        let ids = self.ids;
        let selection = match pick {
            Pick::Nothing => Selection::None,
            Pick::Asset => Selection::Asset(ids.asset),
            Pick::Timeline => Selection::Timeline(ids.timeline),
            Pick::Menu => Selection::Menu(ids.menu),
            Pick::PsdMenu => Selection::Menu(ids.psd_menu),
            Pick::MenuText | Pick::MenuGraphic => Selection::Menu(ids.menu),
            Pick::Slideshow => Selection::Slideshow(ids.slideshow),
            Pick::Playlist => Selection::Playlist(ids.playlist),
            Pick::ChapterPlaylist => Selection::ChapterPlaylist(ids.chapter_playlist),
        };
        self.app.select(selection);
        match pick {
            Pick::Menu | Pick::PsdMenu => self.app.selected_buttons = vec![0],
            Pick::MenuText => {
                self.app.selected_buttons.clear();
                self.app.select_menu_text(ids.menu, 0);
            }
            Pick::MenuGraphic => {
                self.app.selected_buttons.clear();
                self.app.select_menu_graphic(ids.menu, 0);
            }
            _ => {}
        }
    }

    /// One pass with `events` and `modifiers` held (and `action` run first): what it showed, or the panic that
    /// stopped it.
    /// (`look`: what the window shows is gathered.)
    fn pass(
        &mut self,
        events: Vec<egui::Event>,
        modifiers: egui::Modifiers,
        action: Option<Action>,
        look: bool,
    ) -> Result<Seen, String> {
        self.time += 0.25;
        let mut events = events;
        // The keys held change with an event of their own (they stay held until the next one).
        if modifiers != self.held {
            events.insert(0, egui::Event::ModifiersChanged(modifiers));
            self.held = modifiers;
        }
        let input = egui::RawInput {
            events,
            time: Some(self.time),
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SCREEN)),
            ..Default::default()
        };
        // The AccessKit tree only when what the window shows is gathered (building it every pass takes a while).
        if look {
            self.ctx.enable_accesskit();
        } else {
            self.ctx.disable_accesskit();
        }
        CAUGHT.with(|caught| *caught.borrow_mut() = Some(Vec::new()));
        let app = &mut self.app;
        let ctx = &self.ctx;
        // M6.697: once a pass: egui runs the pass's closure again when the pass asks for it (a sizing pass), and the
        // action ran twice then (two buttons for Add Button, every file imported twice), as a click in the window
        // never does (its action is taken from the menu bar once).
        let mut action = action;
        let ran = catch_unwind(AssertUnwindSafe(|| {
            let output = ctx.run_ui(input, |ui| {
                if let Some(action) = action.take() {
                    app.run_action(ui, action);
                    // M6.1453: the Blu-ray import's dialog, which opens only for a disc's folder (the sweep has none).
                    if action == Action::ImportBluray && app.bluray_dialog.is_none() {
                        let missing = std::env::temp_dir().join("disccraft-sweep-no-bluray");
                        app.bluray_dialog =
                            Some(crate::bluray_import::BlurayDraft::sample(&missing));
                    }
                }
                app.ui(ui);
            });
            app.dialogs.show_pending(None::<&eframe::Frame>);
            output
        }));
        let caught = CAUGHT.with(|caught| caught.borrow_mut().take().unwrap_or_default());
        let mut output = match ran {
            Ok(output) => output,
            Err(_) => return Err(caught.join(" / ")),
        };
        output.textures_delta.clear();
        if !caught.is_empty() {
            return Err(format!("caught by the app: {}", caught.join(" / ")));
        }
        let mut seen = Seen::default();
        let mut texts = Vec::new();
        let mut marks = Vec::new();
        for clipped in &output.shapes {
            shape_texts(&clipped.shape, clipped.clip_rect, &mut texts);
            if look {
                shape_marks(&clipped.shape, clipped.clip_rect, &mut marks);
            }
        }
        seen.clashes = texts
            .iter()
            .map(|(text, _)| text)
            .filter(|text| {
                (text.starts_with("Second use of") || text.starts_with("Double use of"))
                    && text.contains(" ID ")
            })
            .cloned()
            .collect();
        if look && let Some(update) = output.platform_output.accesskit_update.take() {
            seen.controls = self.gestures(&update.nodes, (&texts, &[]), None);
            seen.unnamed = unnamed_widgets(&self.ctx, &update.nodes, &texts);
            seen.unkeyed = rows_without_keys(&self.ctx, &update.nodes);
            seen.nodes = update.nodes;
            seen.texts = texts;
            seen.marks = marks;
        }
        Ok(seen)
    }

    /// Adds the drags and the items on canvases to what the last pass (`seen`) showed. Finding them takes a while
    /// (the widget at each place): they are looked for when the rest has been done.
    ///
    /// The controls and canvases in `skip` are left out (an action's run leaves the window's own to the window's
    /// test). When the window shows what it showed the last time they were looked for, that answer is used again.
    fn more(&self, seen: &mut Seen, skip: &HashSet<String>) {
        if seen.full {
            return;
        }
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        for (id, node) in &seen.nodes {
            id.hash(&mut hasher);
            node.label().hash(&mut hasher);
            node.value().hash(&mut hasher);
            if let Some(bounds) = node.bounds() {
                [bounds.x0, bounds.y0, bounds.x1, bounds.y1]
                    .map(|v| v as i32)
                    .hash(&mut hasher);
            }
        }
        for (text, rect) in &seen.texts {
            text.hash(&mut hasher);
            [rect.min.x, rect.min.y].map(|v| v as i32).hash(&mut hasher);
        }
        for rect in &seen.marks {
            [rect.min.x, rect.min.y].map(|v| v as i32).hash(&mut hasher);
        }
        skip.len().hash(&mut hasher);
        let signature = hasher.finish();
        let cached = self
            .last_more
            .borrow()
            .as_ref()
            .filter(|(last, _)| *last == signature)
            .map(|(_, controls)| controls.clone());
        seen.controls = cached.unwrap_or_else(|| {
            let controls = self.gestures(&seen.nodes, (&seen.texts, &seen.marks), Some(skip));
            *self.last_more.borrow_mut() = Some((signature, controls.clone()));
            controls
        });
        seen.full = true;
    }

    /// The small shapes on a canvas that take a drag (a flowchart's ports, a selected object's handles, a clip's
    /// edges): dragged a step and onto the items on the same canvas (`items`: their canvas, text and place).
    fn mark_drags(
        &self,
        marks: &[egui::Rect],
        canvases: &[egui::Rect],
        items: &[(egui::Rect, String, egui::Pos2)],
    ) -> Vec<Control> {
        let depth = self.depth;
        let mut out = Vec::new();
        let mut cells = HashSet::new();
        let mut on_canvas: std::collections::HashMap<usize, usize> =
            std::collections::HashMap::new();
        for mark in marks {
            let at = mark.center();
            let Some((index, canvas)) = canvases
                .iter()
                .enumerate()
                .find(|(_, canvas)| canvas.contains(at))
            else {
                continue;
            };
            if !cells.insert(((at.x / 8.0) as i32, (at.y / 8.0) as i32)) || !self.drags_itself(at) {
                continue;
            }
            let count = on_canvas.entry(index).or_default();
            if *count >= depth.canvas_marks {
                continue;
            }
            *count += 1;
            let key = format!(
                "canvas @{},{}|mark @{},{}",
                (canvas.min.x / 64.0) as i32,
                (canvas.min.y / 64.0) as i32,
                (at.x / 8.0) as i32,
                (at.y / 8.0) as i32
            );
            let targets = items
                .iter()
                .filter(|(item_canvas, _, _)| item_canvas == canvas)
                .take(depth.canvas_items)
                .map(|(_, item, to)| (item.clone(), *to))
                .chain(std::iter::once((
                    "a step right".to_owned(),
                    at + egui::vec2(48.0, 0.0),
                )));
            for (place, to) in targets {
                if (to - at).length() < 8.0 {
                    continue;
                }
                out.push(Control {
                    key: format!("{key} (dragged to {place})"),
                    label: format!("a mark at {:.0},{:.0} (dragged to {place})", at.x, at.y),
                    at,
                    text: false,
                    clickable: false,
                    gesture: Gesture::Drag { to },
                });
            }
        }
        out
    }

    /// Whether the widget at `at` takes a drag itself (not a scroll area under it).
    fn drags_itself(&self, at: egui::Pos2) -> bool {
        let (_, click, drag) = self
            .ctx
            .widgets_at(egui::ViewportId::ROOT, at)
            .unwrap_or_default();
        drag.is_some() && (click.is_none() || click == drag)
    }

    /// What the sweep can do in the window `nodes` describe: click (and, deep, double-click) the controls; press
    /// the shortcuts and other keys; press keys, type and turn the wheel over each part of the window; click,
    /// double-click and drag the items painted on canvases (from `texts`, what was painted where); drag what takes a
    /// drag a step each way and onto other parts of the window.
    /// (`full`: with the drags and the items on canvases, but for the controls and canvases it holds.)
    fn gestures(
        &self,
        nodes: &[(NodeId, Node)],
        (texts, marks): (&[(String, egui::Rect)], &[egui::Rect]),
        full: Option<&HashSet<String>>,
    ) -> Vec<Control> {
        let skip = full.cloned().unwrap_or_default();
        let full = full.is_some();
        let depth = self.depth;
        let hits = |at: egui::Pos2| {
            self.ctx
                .widgets_at(egui::ViewportId::ROOT, at)
                .unwrap_or_default()
        };
        // Whether the widget at `at` takes a drag itself (not a scroll area under it).
        let drags_itself = |at: egui::Pos2| {
            let (_, click, drag) = hits(at);
            drag.is_some() && (click.is_none() || click == drag)
        };
        let mut out = Vec::new();
        let mut starts = Vec::new();
        // The large controls that take a click or a drag: the canvases items are painted on.
        let mut canvases = Vec::new();
        for (control, rect) in controls(nodes) {
            let own = !skip.contains(&control.key);
            if full && own && rect.width() >= 120.0 && rect.height() >= 40.0 {
                canvases.push(rect);
            }
            if full && own && drags_itself(control.at) {
                starts.push(control.clone());
            }
            if !control.clickable {
                continue;
            }
            if depth.double_clicks && !control.text {
                out.push(Control {
                    key: format!("{} (double click)", control.key),
                    label: format!("{} (double click)", control.label),
                    gesture: Gesture::DoubleClick,
                    ..control.clone()
                });
            }
            out.push(control);
        }
        // The parts of the window: keys and the wheel over each, the places drags are let go over.
        let parts = parts(nodes);
        let mut per_window: std::collections::HashMap<&str, usize> =
            std::collections::HashMap::new();
        for part in &parts {
            let window = part.key.split('|').next().unwrap_or("");
            let count = per_window.entry(window).or_default();
            *count += 1;
            if !depth.all_part_inputs && *count > 10 {
                continue;
            }
            out.push(Control {
                key: format!("{} (right click)", part.key),
                label: format!("{} (right click)", part.label),
                at: part.at,
                text: false,
                clickable: false,
                gesture: Gesture::RightClick,
            });
            for (name, events, modifiers) in part_inputs(part.at, depth.all_part_inputs) {
                out.push(Control {
                    key: format!("{} ({name})", part.key),
                    label: format!("{} ({name})", part.label),
                    at: part.at,
                    text: false,
                    clickable: false,
                    gesture: Gesture::Input { events, modifiers },
                });
            }
        }
        // The shortcuts of the menus' actions, and the keys any part of the window may take, with the pointer in the
        // middle of the window.
        let middle = egui::Rect::from_min_size(egui::Pos2::ZERO, SCREEN).center();
        for (name, events, modifiers) in window_inputs() {
            out.push(Control {
                key: format!("|keys|{name}"),
                label: name.clone(),
                at: middle,
                text: false,
                clickable: false,
                gesture: Gesture::Input { events, modifiers },
            });
        }
        if !full {
            return out;
        }
        // The items painted on a canvas: a text over a widget much larger than it. (Only the texts on the large
        // widgets that take a click or a drag are looked at: finding the widget at a place takes a while.)
        let mut on_canvas: std::collections::HashMap<egui::Id, usize> =
            std::collections::HashMap::new();
        // The items found: their canvas, their text, where they are.
        let mut items: Vec<(egui::Rect, String, egui::Pos2)> = Vec::new();
        for (text, rect) in texts {
            let at = rect.center();
            let text = text.trim();
            if text.is_empty()
                || text.chars().count() > 40
                || !rect.is_finite()
                || !canvases.iter().any(|canvas| canvas.contains(at))
            {
                continue;
            }
            let (_, click, drag) = hits(at);
            let Some(canvas) = click.or(drag) else {
                continue;
            };
            let Some(widget) = self.ctx.widget_rect_last_pass(canvas) else {
                continue;
            };
            let big = widget.rect.width() > rect.width() * 2.0 + 40.0
                || widget.rect.height() > rect.height() * 2.0 + 20.0;
            if !big {
                continue;
            }
            let count = on_canvas.entry(canvas).or_default();
            if *count >= depth.canvas_items {
                continue;
            }
            *count += 1;
            let key = format!(
                "canvas @{},{}|{text}",
                (widget.rect.min.x / 64.0) as i32,
                (widget.rect.min.y / 64.0) as i32
            );
            items.push((widget.rect, text.to_owned(), at));
            let item = Control {
                key: key.clone(),
                label: format!("{text} (on a canvas)"),
                at,
                text: false,
                clickable: true,
                gesture: Gesture::Click,
            };
            out.push(Control {
                key: format!("{key} (double click)"),
                label: format!("{text} (double click on a canvas)"),
                gesture: Gesture::DoubleClick,
                ..item.clone()
            });
            out.push(Control {
                key: format!("{key} (right click)"),
                label: format!("{text} (right click on a canvas)"),
                gesture: Gesture::RightClick,
                ..item.clone()
            });
            if drags_itself(at) {
                starts.push(item.clone());
            }
            out.push(item);
        }
        out.extend(self.mark_drags(marks, &canvases, &items));
        out.extend(tool_drags(&canvases));
        // Drags: a step each way, and onto the parts of the window (spread over it).
        let mut places: Vec<(String, egui::Pos2)> = Vec::new();
        let mut cells = HashSet::new();
        for part in &parts {
            let cell = ((part.at.x / 200.0) as i32, (part.at.y / 200.0) as i32);
            if places.len() < depth.drop_places && cells.insert(cell) {
                places.push((part.key.clone(), part.at));
            }
        }
        for start in starts {
            let steps = [
                ("a step right", egui::vec2(48.0, 0.0)),
                ("a step down", egui::vec2(0.0, 48.0)),
                ("a step left", egui::vec2(-48.0, 0.0)),
                ("a step up", egui::vec2(0.0, -48.0)),
            ];
            let to_places = places.iter().map(|(key, at)| (key.as_str(), *at)).chain(
                steps
                    .iter()
                    .take(depth.drag_steps)
                    .map(|(name, by)| (*name, start.at + *by)),
            );
            for (place, to) in to_places {
                if (to - start.at).length() < 8.0 {
                    continue;
                }
                out.push(Control {
                    key: format!("{} (dragged to {place})", start.key),
                    label: format!("{} (dragged to {place})", start.label),
                    at: start.at,
                    text: false,
                    clickable: false,
                    gesture: Gesture::Drag { to },
                });
            }
        }
        out
    }
}

/// Each tool of the menu editor ([`crate::menu_text::Tool::ALL`], chosen with its key) on each canvas: a click and a
/// drag across it (a text, a frame, a selection, a move, a turn).
fn tool_drags(canvases: &[egui::Rect]) -> Vec<Control> {
    let mut out = Vec::new();
    for canvas in canvases {
        let from = canvas.lerp_inside(egui::vec2(0.35, 0.35));
        let across = canvas.lerp_inside(egui::vec2(0.6, 0.65));
        for (tool, key) in crate::menu_text::Tool::ALL {
            for (how, to) in [("a click", from), ("a drag", across)] {
                out.push(Control {
                    key: format!(
                        "canvas @{},{}|tool {tool:?} ({how})",
                        (canvas.min.x / 64.0) as i32,
                        (canvas.min.y / 64.0) as i32
                    ),
                    label: format!("the {tool:?} tool ({how} on a canvas)"),
                    at: from,
                    text: false,
                    clickable: false,
                    gesture: Gesture::KeyDrag { key, to },
                });
            }
        }
    }
    out
}

/// A part of the window (a panel, a canvas, a list): keys are pressed over it, drags let go over it.
struct Part {
    key: String,
    label: String,
    at: egui::Pos2,
}

/// The parts of the window: the containers (any node at least 100 × 50 points), one for each place (to 24 points)
/// their middles are at.
fn parts(nodes: &[(NodeId, Node)]) -> Vec<Part> {
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, SCREEN);
    let windows = windows_of(nodes);
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (id, node) in nodes {
        let Some(bounds) = node.bounds() else {
            continue;
        };
        let rect = egui::Rect::from_min_max(
            egui::pos2(bounds.x0 as f32, bounds.y0 as f32),
            egui::pos2(bounds.x1 as f32, bounds.y1 as f32),
        );
        let at = rect.center();
        if rect.width() < 100.0 || rect.height() < 50.0 || !screen.contains(at) {
            continue;
        }
        if !seen.insert(((at.x / 24.0) as i32, (at.y / 24.0) as i32)) {
            continue;
        }
        let window = windows.get(id).map_or("", String::as_str);
        let label = node.label().unwrap_or("");
        out.push(Part {
            key: format!(
                "{window}|part|{:?}|{label} @{},{}",
                node.role(),
                (at.x / 32.0) as i32,
                (at.y / 32.0) as i32
            ),
            label: format!("{:?} {label} at {:.0},{:.0}", node.role(), at.x, at.y),
            at,
        });
    }
    out
}

fn key_event(key: egui::Key, modifiers: egui::Modifiers, pressed: bool) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers,
    }
}

/// A key pressed and let go with `modifiers`.
fn press(key: egui::Key, modifiers: egui::Modifiers) -> Vec<egui::Event> {
    vec![
        key_event(key, modifiers, true),
        key_event(key, modifiers, false),
    ]
}

fn wheel(delta: egui::Vec2, modifiers: egui::Modifiers) -> Vec<egui::Event> {
    vec![egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers,
    }]
}

/// What the sweep presses over each part of the window: the keys of lists, canvases and fields, typing, the wheel.
/// (`all`: else a few of them: Delete, an arrow, Enter, Escape, typing, the wheel, the wheel with Ctrl.)
fn part_inputs(at: egui::Pos2, all: bool) -> Vec<(String, Vec<egui::Event>, egui::Modifiers)> {
    use egui::{Key, Modifiers};
    let none = Modifiers::NONE;
    let shift = Modifiers::SHIFT;
    let command = Modifiers::COMMAND;
    let alt = Modifiers::ALT;
    let mut out: Vec<(String, Vec<egui::Event>, Modifiers)> = Vec::new();
    let name = |modifiers: Modifiers, key: Key| {
        let mut name = String::new();
        for (held, text) in [
            (modifiers.command, "Ctrl+"),
            (modifiers.shift, "Shift+"),
            (modifiers.alt, "Alt+"),
        ] {
            if held {
                name.push_str(text);
            }
        }
        name.push_str(key.name());
        name
    };
    for (key, modifiers) in [
        (Key::Delete, none),
        (Key::Backspace, none),
        (Key::ArrowLeft, none),
        (Key::ArrowRight, none),
        (Key::ArrowUp, none),
        (Key::ArrowDown, none),
        (Key::ArrowLeft, shift),
        (Key::ArrowRight, shift),
        (Key::ArrowUp, shift),
        (Key::ArrowDown, shift),
        (Key::Home, none),
        (Key::End, none),
        (Key::PageUp, none),
        (Key::PageDown, none),
        (Key::Enter, none),
        (Key::Space, none),
        (Key::Tab, none),
        (Key::Tab, shift),
        (Key::A, command),
        (Key::C, command),
        (Key::X, command),
        (Key::V, command),
        (Key::Escape, none),
    ] {
        out.push((name(modifiers, key), press(key, modifiers), modifiers));
    }
    out.push((
        "typing".to_owned(),
        vec![egui::Event::Text("a1".to_owned())],
        none,
    ));
    for (name, delta, modifiers) in [
        ("wheel up", egui::vec2(0.0, 120.0), none),
        ("wheel down", egui::vec2(0.0, -120.0), none),
        ("wheel sideways", egui::vec2(0.0, -120.0), shift),
        ("wheel with Ctrl", egui::vec2(0.0, 120.0), command),
        ("wheel with Ctrl back", egui::vec2(0.0, -120.0), command),
        ("wheel with Alt", egui::vec2(0.0, 120.0), alt),
    ] {
        let mut events = vec![egui::Event::PointerMoved(at)];
        events.extend(wheel(delta, modifiers));
        out.push((name.to_owned(), events, modifiers));
    }
    if !all {
        const FEW: [&str; 7] = [
            "Delete",
            "Right",
            "Enter",
            "Escape",
            "typing",
            "wheel down",
            "wheel with Ctrl",
        ];
        out.retain(|(name, _, _)| FEW.contains(&name.as_str()));
    }
    out
}

/// The keys pressed with the pointer in the middle of the window: each action's shortcut (as the keyboard sends
/// it), the letters and digits alone (tools, the remote's keys), the function keys.
fn window_inputs() -> Vec<(String, Vec<egui::Event>, egui::Modifiers)> {
    use crate::actions::Trigger;
    use egui::{Key, Modifiers};
    let mut out = Vec::new();
    for action in Action::ALL {
        match action.trigger() {
            Some(Trigger::Key(shortcut)) => out.push((
                format!("{action:?} shortcut"),
                press(shortcut.logical_key, shortcut.modifiers),
                shortcut.modifiers,
            )),
            Some(Trigger::Text(text)) => out.push((
                format!("{action:?} shortcut"),
                vec![egui::Event::Text(text.to_owned())],
                Modifiers::NONE,
            )),
            Some(Trigger::KeypadShifted(text)) => out.push((
                format!("{action:?} shortcut"),
                vec![egui::Event::Text(text.to_owned())],
                Modifiers::SHIFT,
            )),
            None => {}
        }
    }
    let alone = [
        Key::A,
        Key::B,
        Key::C,
        Key::D,
        Key::E,
        Key::F,
        Key::G,
        Key::H,
        Key::I,
        Key::J,
        Key::K,
        Key::L,
        Key::M,
        Key::N,
        Key::O,
        Key::P,
        Key::Q,
        Key::R,
        Key::S,
        Key::T,
        Key::U,
        Key::V,
        Key::W,
        Key::X,
        Key::Y,
        Key::Z,
        Key::Num0,
        Key::Num1,
        Key::Num2,
        Key::Num5,
        Key::Num9,
        Key::F1,
        Key::F2,
        Key::F3,
        Key::F4,
        Key::F5,
        Key::F6,
        Key::F7,
        Key::F8,
        Key::F9,
        Key::F10,
        Key::F11,
        Key::F12,
        Key::Comma,
        Key::Period,
        Key::OpenBracket,
        Key::CloseBracket,
        Key::Plus,
        Key::Minus,
        Key::Equals,
    ];
    for key in alone {
        out.push((
            format!("{key:?}"),
            press(key, Modifiers::NONE),
            Modifiers::NONE,
        ));
    }
    out
}

/// How the sweep answers a dialog: No to a question, its own files (of the dialog's kinds) to an open dialog, and a
/// file or folder in its folder to the others when `files` (else Cancel).
fn answer(request: &Request, files: bool, dir: &Path, all: &[PathBuf]) -> Answer {
    match request {
        Request::Message(_) => Answer::Message(MessageResult::No),
        Request::File(dialog) if !files && !matches!(dialog.kind, Kind::Open { .. }) => {
            Answer::Cancelled
        }
        Request::File(dialog) => match dialog.kind {
            Kind::Folder => Answer::Paths(vec![dir.to_path_buf()]),
            Kind::Save => Answer::Saved {
                path: dir.join(format!(
                    "saved.{}",
                    dialog
                        .filters
                        .first()
                        .and_then(|filter| filter.extensions.first())
                        .map_or("bin", String::as_str)
                )),
                filter: None,
            },
            Kind::Open { .. } => {
                let wanted: Vec<String> = dialog
                    .filters
                    .iter()
                    .flat_map(|filter| filter.extensions.iter().map(|ext| ext.to_lowercase()))
                    .collect();
                let fits: Vec<PathBuf> = all
                    .iter()
                    .filter(|path| {
                        wanted.is_empty()
                            || path
                                .extension()
                                .and_then(|ext| ext.to_str())
                                .is_some_and(|ext| wanted.contains(&ext.to_lowercase()))
                    })
                    .cloned()
                    .collect();
                if fits.is_empty() {
                    Answer::Cancelled
                } else {
                    Answer::Paths(fits)
                }
            }
        },
    }
}

/// The texts painted (what they say, where they are seen: inside the clip rectangle).
fn shape_texts(shape: &egui::Shape, clip: egui::Rect, out: &mut Vec<(String, egui::Rect)>) {
    match shape {
        egui::Shape::Text(text) => {
            let rect = text.visual_bounding_rect().intersect(clip);
            if rect.is_positive() {
                out.push((text.galley.text().to_owned(), rect));
            }
        }
        egui::Shape::Vec(shapes) => shapes
            .iter()
            .for_each(|shape| shape_texts(shape, clip, out)),
        // M6.619: the egui fork's paint chunks (a quarter of a pass's texts were in them, never seen by the sweep):
        // their shapes moved by the chunk's transform and clipped by its rectangle.
        egui::Shape::PaintChunk(shapes) => {
            for clipped in shapes.iter() {
                let mut inner = Vec::new();
                shape_texts(&clipped.shape, egui::Rect::EVERYTHING, &mut inner);
                for (text, rect) in inner {
                    let rect = (clipped.transform_after_tessellation * rect)
                        .intersect(clipped.clip_rect)
                        .intersect(clip);
                    if rect.is_positive() {
                        out.push((text, rect));
                    }
                }
            }
        }
        _ => {}
    }
}

/// The small shapes painted (3 to 24 points across: ports, handles, icons), where they are seen.
fn shape_marks(shape: &egui::Shape, clip: egui::Rect, out: &mut Vec<egui::Rect>) {
    match shape {
        egui::Shape::Vec(shapes) => shapes
            .iter()
            .for_each(|shape| shape_marks(shape, clip, out)),
        // M6.619: inside the fork's paint chunks too (see `shape_texts`).
        egui::Shape::PaintChunk(shapes) => {
            for clipped in shapes.iter() {
                let mut inner = Vec::new();
                shape_marks(&clipped.shape, egui::Rect::EVERYTHING, &mut inner);
                let seen = clipped.clip_rect.intersect(clip);
                out.extend(
                    inner
                        .into_iter()
                        .map(|rect| clipped.transform_after_tessellation * rect)
                        .filter(|rect| seen.contains(rect.center())),
                );
            }
        }
        egui::Shape::Text(_) | egui::Shape::Noop => {}
        shape => {
            let rect = shape.visual_bounding_rect();
            let size = rect.size();
            if rect.is_finite()
                && (3.0..=24.0).contains(&size.x)
                && (3.0..=24.0).contains(&size.y)
                && clip.contains(rect.center())
            {
                out.push(rect);
            }
        }
    }
}

/// The window (its label) each node is in, "" for the main window; with the panel (a tab's page) it is on, after a
/// "/" (M6.612: two panels of one dock show their menus' buttons in the same place).
fn windows_of(nodes: &[(NodeId, Node)]) -> BTreeMap<NodeId, String> {
    let by_id: BTreeMap<NodeId, &Node> = nodes.iter().map(|(id, node)| (*id, node)).collect();
    let mut parent: BTreeMap<NodeId, NodeId> = BTreeMap::new();
    for (id, node) in nodes {
        for child in node.children() {
            let _ = parent.insert(*child, *id);
        }
    }
    let window_of = |mut id: NodeId| -> String {
        let mut steps = 0;
        let mut panel = None;
        while let Some(up) = parent.get(&id) {
            if let Some(node) = by_id.get(up) {
                match node.role() {
                    Role::Window | Role::Dialog => {
                        let window = node.label().unwrap_or("window").to_owned();
                        return panel.map_or(window.clone(), |panel| format!("{window}/{panel}"));
                    }
                    Role::TabPanel if panel.is_none() => {
                        panel = Some(node.label().unwrap_or("panel").trim().to_owned());
                    }
                    _ => {}
                }
            }
            id = *up;
            steps += 1;
            if steps > 200 {
                break;
            }
        }
        panel.map_or_else(String::new, |panel| format!("/{panel}"))
    };
    nodes.iter().map(|(id, _)| (*id, window_of(*id))).collect()
}

/// M6.1176: a button that shows only a picture or a symbol and tells assistive technology no name. M6.1181: or a row, a
/// tile or a canvas that does not tell it what it is.
#[derive(Clone, Debug)]
pub(crate) struct Unnamed {
    /// Its window and panel, its size, the name and the tip it has.
    pub(crate) what: String,
    pub(crate) at: egui::Pos2,
}

/// Whether a name says something: a word or a number, not only a symbol or a letter ("▲", "T²", "B").
fn says_something(name: &str) -> bool {
    let letters = || name.chars().filter(|letter| letter.is_alphabetic());
    letters().count() >= 2
        || letters().any(|letter| !letter.is_ascii())
        || name.chars().any(|digit| digit.is_ascii_digit())
}

/// The buttons among `nodes` (what takes a click and the keyboard, what says it is a button, and the pictures with a
/// tip: a button that cannot be pressed now is one), at most 100 points wide and high, with no word painted on them
/// (`texts`) and none in their name. What is also dragged and has no tip (a column's edge, a scroll bar, a canvas) is no
/// button, and what something else covers is left for when it can be seen.
///
/// M6.1181: also what takes a click and the keyboard, of any size, and does not say what it is (a row, a tile or a canvas
/// drawn by hand: the words painted on it are only a picture for assistive technology), or says it and has no name (but
/// a scroll bar and an edge, which are all that their role says). Such a thing has
/// [`crate::accessible::Accessible::item`].
pub(crate) fn unnamed_widgets(
    ctx: &egui::Context,
    nodes: &[(NodeId, Node)],
    texts: &[(String, egui::Rect)],
) -> Vec<Unnamed> {
    let screen = ctx.content_rect();
    // The title bar egui draws over a window that the tests show inside the main one (its own window in the app): a
    // strip that is dragged, as wide as the window, at its top.
    let frames: Vec<egui::accesskit::Rect> = nodes
        .iter()
        .filter(|(_, node)| node.role() == Role::Window)
        .filter_map(|(_, node)| node.bounds())
        .collect();
    let title_bar = |bounds: egui::accesskit::Rect| {
        let near = |a: f64, b: f64| (a - b).abs() < 0.5;
        frames.iter().any(|frame| {
            near(frame.x0, bounds.x0) && near(frame.x1, bounds.x1) && near(frame.y0, bounds.y0)
        })
    };
    let mut found = Vec::new();
    for (id, node) in nodes {
        // (Plain text takes a click too, to select a part of it; the keyboard does not stop there.)
        let picture = node.role() == Role::Unknown;
        let pressed = node.supports_action(Act::Click) && node.supports_action(Act::Focus);
        let button =
            pressed || node.role() == Role::Button || (picture && node.description().is_some());
        let name = node.label().or_else(|| node.value()).unwrap_or("");
        let bar = matches!(node.role(), Role::ScrollBar | Role::Splitter);
        let silent = pressed && (picture || (name.is_empty() && !bar));
        let nameless = button && !bar && !says_something(name);
        let Some(bounds) = node.bounds().filter(|_| silent || nameless) else {
            continue;
        };
        if picture && title_bar(bounds) {
            continue;
        }
        let rect = egui::Rect::from_min_max(
            egui::pos2(bounds.x0 as f32, bounds.y0 as f32),
            egui::pos2(bounds.x1 as f32, bounds.y1 as f32),
        );
        let small = |size: f32| (4.0..=100.0).contains(&size);
        let room = |size: f32| if silent { size >= 4.0 } else { small(size) };
        if !room(rect.width()) || !room(rect.height()) {
            continue;
        }
        // In its middle, or (a row that reaches under the panel beside its own) near its left end.
        let places = [rect.center(), rect.left_center() + egui::vec2(6.0, 0.0)];
        let seen = places.into_iter().find_map(|at| {
            let (there, _, _) = ctx.widgets_at(egui::ViewportId::ROOT, at)?;
            let found = there.iter().find(|it| it.accesskit_id() == *id).copied();
            found.filter(|_| screen.contains(at))
        });
        let Some(this) = seen else {
            continue;
        };
        let drags = |widget: egui::WidgetRect| widget.sense.senses_drag();
        let dragged = picture
            && node.description().is_none()
            && ctx.widget_rect_last_pass(this).is_some_and(drags);
        let words = |(text, place): &(String, egui::Rect)| {
            rect.contains(place.center()) && says_something(text)
        };
        if !silent && (dragged || texts.iter().any(words)) {
            continue;
        }
        let tip = node.description().unwrap_or("");
        found.push((id, node.role(), name, tip, rect));
    }
    if found.is_empty() {
        return Vec::new();
    }
    let windows = windows_of(nodes);
    let button = |(id, role, name, tip, rect): (&NodeId, Role, &str, &str, egui::Rect)| Unnamed {
        what: format!(
            "{:?}, {role:?}, {:.0} x {:.0}, name {name:?}, tip {tip:?}",
            windows.get(id).map_or("", String::as_str),
            rect.width(),
            rect.height()
        ),
        at: rect.center(),
    };
    found.into_iter().map(button).collect()
}

/// M6.1186: the rows and tiles drawn by hand among `nodes` that take the keyboard and whose list does not take the
/// keys (↑ / ↓, Home, End): there the arrows only moved the keyboard, as egui moves it among widgets, and chose nothing.
/// Such a list has [`crate::list_keys::Rows`].
pub(crate) fn rows_without_keys(ctx: &egui::Context, nodes: &[(NodeId, Node)]) -> Vec<Unnamed> {
    let rows = crate::accessible::rows_without_keys(ctx);
    if rows.is_empty() {
        return Vec::new();
    }
    let windows = windows_of(nodes);
    let row = |(id, node): &(NodeId, Node)| {
        if !rows.iter().any(|row| row.accesskit_id() == *id) {
            return None;
        }
        let bounds = node.bounds()?;
        let rect = egui::Rect::from_min_max(
            egui::pos2(bounds.x0 as f32, bounds.y0 as f32),
            egui::pos2(bounds.x1 as f32, bounds.y1 as f32),
        );
        Some(Unnamed {
            what: format!(
                "{:?}, {:?}, name {:?}",
                windows.get(id).map_or("", String::as_str),
                node.role(),
                node.label().unwrap_or("")
            ),
            at: rect.center(),
        })
    };
    nodes.iter().filter_map(row).collect()
}

/// The nodes that take a click or the keyboard's focus (enabled, on the screen), in the tree's order, keyed by
/// role, label and window.
fn controls(nodes: &[(NodeId, Node)]) -> Vec<(Control, egui::Rect)> {
    let windows = windows_of(nodes);
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, SCREEN);
    let mut out = Vec::new();
    for (id, node) in nodes {
        let clickable = node.supports_action(Act::Click);
        if node.is_disabled() || !(clickable || node.supports_action(Act::Focus)) {
            continue;
        }
        let Some(bounds) = node.bounds() else {
            continue;
        };
        let rect = egui::Rect::from_min_max(
            egui::pos2(bounds.x0 as f32, bounds.y0 as f32),
            egui::pos2(bounds.x1 as f32, bounds.y1 as f32),
        );
        let at = rect.center();
        if !screen.contains(at) || rect.width() < 1.0 || rect.height() < 1.0 {
            continue;
        }
        let label = node
            .label()
            .or_else(|| node.value())
            .unwrap_or("")
            .to_owned();
        let role = node.role();
        // Unnamed controls are told apart by where they are (to 16 points).
        let place = if label.is_empty() {
            format!(" @{},{}", (at.x / 16.0) as i32, (at.y / 16.0) as i32)
        } else {
            String::new()
        };
        out.push((
            Control {
                key: format!(
                    "{}|{role:?}|{label}{place}",
                    windows.get(id).map_or("", String::as_str)
                ),
                label: if label.is_empty() {
                    format!("{role:?}{place}")
                } else {
                    label
                },
                at,
                text: matches!(
                    role,
                    Role::TextInput | Role::MultilineTextInput | Role::SpinButton
                ),
                clickable,
                gesture: Gesture::Click,
            },
            rect,
        ));
    }
    // M6.612: controls of the same name in one window (each panel's menu button, each link's ▶) are told apart by
    // where they are too: else only the first one was ever pressed.
    let mut counts: HashMap<String, usize> = HashMap::new();
    for (control, _) in &out {
        *counts.entry(control.key.clone()).or_default() += 1;
    }
    for (control, _) in &mut out {
        if counts.get(&control.key).is_some_and(|count| *count > 1) {
            let _ = write!(
                control.key,
                " @{},{}",
                (control.at.x / 16.0) as i32,
                (control.at.y / 16.0) as i32
            );
        }
    }
    out
}

fn button(at: egui::Pos2, button: egui::PointerButton, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos: at,
        button,
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}

fn click(at: egui::Pos2, which: egui::PointerButton) -> Vec<egui::Event> {
    vec![
        egui::Event::PointerMoved(at),
        button(at, which, true),
        button(at, which, false),
    ]
}

fn double_click(at: egui::Pos2) -> Vec<egui::Event> {
    let mut events = click(at, egui::PointerButton::Primary);
    events.push(button(at, egui::PointerButton::Primary, true));
    events.push(button(at, egui::PointerButton::Primary, false));
    events
}

/// Labels of controls that close what they are in: clicked last.
fn closes(label: &str) -> bool {
    const CLOSING: &[&str] = &[
        "OK",
        "Cancel",
        "Close",
        "Done",
        "Apply",
        "Yes",
        "No",
        "Save",
        "Don't Save",
        "Discard",
        "Quit",
        "Exit",
        "×",
        "✕",
        "キャンセル",
        "閉じる",
        "はい",
        "いいえ",
        "保存",
        "保存しない",
        "破棄",
        "適用",
        "完了",
        "終了",
    ];
    // (Escape pressed over a part closes what is open too, and so does a tab's close button, "Close  Main".)
    let label = label.trim();
    CLOSING.contains(&label)
        || label.ends_with("(Escape)")
        || label.starts_with("Close ")
        || label.starts_with("閉じる")
}

/// What the sweep found, and how far it went.
#[derive(Default)]
struct Report {
    problems: BTreeMap<String, String>,
    runs: usize,
    passes: usize,
    clicks: usize,
    /// The gestures done of each kind: clicks, double clicks, keys and the wheel, drags, right clicks.
    done: [usize; 5],
}

impl Report {
    fn problem(&mut self, what: &str, path: &[String]) {
        let _ = self
            .problems
            .entry(what.to_owned())
            .or_insert_with(|| path.join(" ▸ "));
    }
}

/// The sweep's state across runs: the controls clicked so far.
struct Sweep {
    /// The kind of selection (the watchdog's name for this sweep).
    name: String,
    /// The window's gestures since it was made: the selection, the action, each gesture's name (a problem's file).
    history: Vec<String>,
    /// The settings the window started with: the runs of a process share them (the language one of them chose).
    settings: Option<Vec<u8>>,
    depth: Depth,
    dir: PathBuf,
    clicked: HashSet<String>,
    report: Report,
    clock: Clock,
    /// M6.1453: the checks of `DISCCRAFT_SWEEP_ROUNDTRIP` ([`Sweep::check_round_trip`]).
    round_trip: RoundTrip,
    /// M6.1708: the window's own gestures done after the others ([`sweep_from`]), none without `DISCCRAFT_SWEEP_FROM`.
    later: HashSet<String>,
}

/// How long a sweep has worked, and how long it may.
///
/// M6.1342: what counts is the processor time of the sweep's own thread, not the clock on the wall. The sweeps run side
/// by side, more of them than there are processors free beside the gate's other tests, and a sweep that waits for a
/// processor has done nothing: on a machine three to eleven times slower than a quiet one eight of the ten windows'
/// sweeps ended at half of their gestures ("ran out of time") with nothing wrong. A sweep that goes on for ever, or
/// a window that has become many times slower, uses its thread's time as before, however busy the machine is; a pass
/// that waits (for a lock, for a program) is found by the watchdog ([`FROZEN_PASS`]).
#[derive(Clone, Copy)]
struct Clock {
    started: Instant,
    /// The thread's processor time when the sweep started; `None` where the system does not say it (the clock on the
    /// wall counts then).
    computed: Option<Duration>,
    limit: Duration,
}

impl Clock {
    fn start(limit: Duration) -> Self {
        Self {
            started: Instant::now(),
            computed: disccraft_platform::cpu_time::of_this_thread(),
            limit,
        }
    }

    /// How long the sweep has worked. (Of the thread that started it.)
    fn worked(&self) -> Duration {
        match (
            self.computed,
            disccraft_platform::cpu_time::of_this_thread(),
        ) {
            (Some(before), Some(now)) => now.saturating_sub(before),
            _ => self.started.elapsed(),
        }
    }

    fn is_up(&self) -> bool {
        self.worked() >= self.limit
    }
}

/// M6.696: with `DISCCRAFT_SWEEP_TIMES=<file>`, each pass of at least `DISCCRAFT_SWEEP_TIMES_MS` (else 100) ms is
/// written to the end of that file as a line: the milliseconds, the sweep's name and the gestures that led there
/// (tab-separated): to find the passes that are slow without being a problem. M6.1453: how long the pass worked, as
/// [`is_slow`] counts it (where the system says it), not the clock: on a machine running many sweeps at once, passes
/// of a tenth of a second took seconds on the clock.
fn record_pass_time(name: &str, took: Duration, path: &[String]) {
    static WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let Some(file) = std::env::var_os("DISCCRAFT_SWEEP_TIMES") else {
        return;
    };
    let least = std::env::var("DISCCRAFT_SWEEP_TIMES_MS")
        .ok()
        .and_then(|ms| ms.parse::<u64>().ok())
        .unwrap_or(100);
    let ms = took.as_millis();
    if ms < u128::from(least) {
        return;
    }
    let line = format!("{ms}\t{name}\t{}\n", path.join(" ▸ "));
    let _guard = WRITE.lock();
    if let Ok(mut out) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)
    {
        use std::io::Write as _;
        let _ = out.write_all(line.as_bytes());
    }
}

/// M6.697: with `DISCCRAFT_SWEEP_UNDO=<file>`, each action or gesture that left more than one undo step is written to
/// the end of that file as a line: the steps, the sweep's name, the steps' labels and the gestures that led there
/// (tab-separated): one thing the user did should be one Edit ▸ Undo. M6.1453: but for a double click (two clicks), the
/// window's whole history is written beside the file too (`<file>.histories/`), for `DISCCRAFT_SWEEP_REPLAY`, and its
/// name is the line's last column. M6.1463: for a double click too, but for one whose steps all have one label (its two
/// clicks). M6.1473: the steps counted as made ([`disccraft_engine::Session::steps_made`], `made`: the count before),
/// not by the depth of the history, which stays at [`disccraft_engine::UNDO_LIMIT`] (most of a long sweep's gestures
/// were never seen to add more than one step). And the settings the window started with (`settings`; the runs of a
/// process share them) beside its history (`.toml`), as a problem's, for the replay.
fn record_undo_steps(
    name: &str,
    world: &World,
    made: u64,
    path: &[String],
    (history, settings): (&[String], Option<&[u8]>),
) {
    static WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let Some(file) = std::env::var_os("DISCCRAFT_SWEEP_UNDO") else {
        return;
    };
    let added = steps_added(&world.app.session, made);
    if added.len() < 2 {
        return;
    }
    let _guard = WRITE.lock();
    let mut replay = String::new();
    let two_clicks = path
        .last()
        .is_some_and(|last| last.contains("(double click"))
        && added.iter().all(|label| added.first() == Some(label));
    if !two_clicks {
        static WRITTEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let mut folder = std::ffi::OsString::from(&file);
        folder.push(".histories");
        let folder = PathBuf::from(folder);
        let numbered = WRITTEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        let history_file = folder.join(format!(
            "{}-{}-{numbered}.txt",
            name.replace([',', ' ', '/'], "_"),
            std::process::id()
        ));
        if std::fs::create_dir_all(&folder)
            .and_then(|()| std::fs::write(&history_file, history.join("\n")))
            .is_ok()
        {
            replay = format!("\t{}", history_file.display());
            if let Some(settings) = settings {
                let _ = std::fs::write(history_file.with_extension("toml"), settings);
            }
        }
    }
    let line = format!(
        "{}\t{name}\t{}\t{}{replay}\n",
        added.len(),
        added.join(" + "),
        path.join(" ▸ ")
    );
    if let Ok(mut out) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)
    {
        use std::io::Write as _;
        let _ = out.write_all(line.as_bytes());
    }
}

/// M6.1473: the labels of the undo steps `session` made since it had made `made` ([`disccraft_engine::Session::steps_made`]),
/// oldest first: those of the newest steps (an undo or a redo makes none; a full history drops its oldest step for each
/// new one, so its depth tells nothing there).
pub(crate) fn steps_added(session: &disccraft_engine::Session, made: u64) -> &[&'static str] {
    let labels = session.undo_labels();
    let added = usize::try_from(session.steps_made().saturating_sub(made)).unwrap_or(usize::MAX);
    labels
        .get(labels.len().saturating_sub(added)..)
        .unwrap_or_default()
}

/// M6.1453: with `DISCCRAFT_SWEEP_ROUNDTRIP=<file>`, each action or gesture that changed the project is checked: Edit ▸
/// Undo of the steps it added brings back the project as it was, Edit ▸ Redo brings back what it made, and the project
/// saved and opened again (as File ▸ Open does) is the same. What fails is written to the end of that file as a line:
/// the check (`undo`, `redo`, `reopen`, and `no step` for a change that made no undo step), the sweep's name, where the
/// project differs and how, and the gestures that led there (tab-separated). M6.1473: the steps a gesture added are those
/// the session counts as made ([`steps_added`]): past [`disccraft_engine::UNDO_LIMIT`] the oldest step goes as a new one
/// comes, and the depth of the history told too few (one short of full, a gesture of two steps was undone once).
/// M6.1611: a press of the arrow keys that went into the last step (presses one after another, which Encore's one Ctrl+Z
/// takes back: M6.1497, M6.1505) is no change without a step: one Undo brings back the project as it was before that
/// step, one Redo what the press made, and `joined` is for one that went into a step no arrow press made.
#[derive(Default)]
struct RoundTrip {
    /// The project as the last gesture left it: what the next one starts from.
    last: Option<Before>,
    /// M6.1611: the newest undo step, when one gesture made it alone: what the presses that go into it are undone to.
    step: Option<Step>,
    /// The changes checked.
    checked: usize,
    /// The changes whose undo was not checked: more steps than [`MOST_STEPS_UNDONE`].
    passed_over: usize,
    /// The lines written.
    found: usize,
}

/// The most undo steps one gesture's check takes back (Edit ▸ Undo that many times, then Redo).
const MOST_STEPS_UNDONE: usize = 20;

/// The project before a gesture, with its session's document, revision and undo steps.
struct Before {
    document: u64,
    revision: u64,
    steps: usize,
    /// The steps the session had made ([`disccraft_engine::Session::steps_made`]).
    made: u64,
    /// M6.1611: the arrow keys' presses that had gone into the last step ([`crate::menu_choice::Nudges`]).
    joined: u64,
    project: disccraft_project::Project,
}

impl Before {
    fn of(app: &DiscCraftApp) -> Self {
        let session = &app.session;
        Self {
            document: session.document(),
            revision: session.revision,
            steps: session.undo_depth(),
            made: session.steps_made(),
            joined: app.nudges.joined,
            project: session.project.clone(),
        }
    }

    /// Whether `session` is still where this was taken (nothing changed since; the words of the display language
    /// follow it without a revision).
    fn is_now(&self, session: &disccraft_engine::Session) -> bool {
        self.document == session.document()
            && self.revision == session.revision
            && self.steps == session.undo_depth()
            && self.made == session.steps_made()
            && self.project.words == session.project.words
    }
}

/// M6.1611: an undo step one gesture made alone, and the project before it.
struct Step {
    /// Its session's document, the steps made and the depth of the history after it.
    document: u64,
    made: u64,
    depth: usize,
    project: disccraft_project::Project,
}

impl Step {
    /// Whether it is still the newest step of `session` (none made and none undone since).
    fn is_last(&self, session: &disccraft_engine::Session) -> bool {
        self.document == session.document()
            && self.made == session.steps_made()
            && self.depth == session.undo_depth()
    }
}

/// Whether `now` is the project `was`, the words of the display language apart: they are the session's, which an undo
/// and a redo give the project they bring back.
/// (M6.1463: it was the same whenever the words were, which they almost always are: the checks of the round trip saw
/// only a change of the display language.)
fn same(was: &disccraft_project::Project, now: &disccraft_project::Project) -> bool {
    if was.words == now.words {
        return was == now;
    }
    let mut now = now.clone();
    now.words = was.words;
    *was == now
}

/// Where `now` differs from `was` (the first place, as a JSON pointer, with both values), when what is saved differs.
fn difference(was: &disccraft_project::Project, now: &disccraft_project::Project) -> String {
    let as_json = |project| serde_json::to_value(project).map_err(|error| error.to_string());
    let (json_was, json_now) = match (as_json(was), as_json(now)) {
        (Ok(json_was), Ok(json_now)) => (json_was, json_now),
        (Err(error), _) | (_, Err(error)) => return format!("(not written as JSON: {error})"),
    };
    if let Some(found) = first_difference(&json_was, &json_now, "") {
        return found;
    }
    // What is not saved.
    if was.words != now.words {
        return format!("(not saved) /words: {:?} → {:?}", was.words, now.words);
    }
    let sound_unknown = was.assets.iter().find_map(|(id, asset)| {
        let now = now.assets.get(id)?;
        (asset.sound_unknown != now.sound_unknown).then(|| {
            format!(
                "(not saved) /assets/{}/sound_unknown: {} → {}",
                id.0, asset.sound_unknown, now.sound_unknown
            )
        })
    });
    sound_unknown.unwrap_or_else(|| "(in what is not saved)".to_owned())
}

/// The first place where `now` differs from `was`, under `at`.
fn first_difference(was: &Value, now: &Value, at: &str) -> Option<String> {
    let short = |value: Option<&Value>| {
        value.map_or_else(
            || "(none)".to_owned(),
            |value| {
                let text = value.to_string();
                if text.chars().count() > 120 {
                    format!("{}…", text.chars().take(120).collect::<String>())
                } else {
                    text
                }
            },
        )
    };
    match (was, now) {
        (Value::Object(a), Value::Object(b)) => a.keys().chain(b.keys()).find_map(|key| {
            let at = format!("{at}/{key}");
            match (a.get(key), b.get(key)) {
                (Some(x), Some(y)) => first_difference(x, y, &at),
                (x, y) => Some(format!("{at}: {} → {}", short(x), short(y))),
            }
        }),
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => a
            .iter()
            .zip(b)
            .enumerate()
            .find_map(|(n, (x, y))| first_difference(x, y, &format!("{at}/{n}"))),
        _ if was == now => None,
        _ => Some(format!("{at}: {} → {}", short(Some(was)), short(Some(now)))),
    }
}

/// `project` saved in `dir` and opened again as File ▸ Open opens it: where what the file keeps differs, if it does.
fn reopened(dir: &Path, project: &disccraft_project::Project) -> Option<String> {
    let file = dir.join("round-trip.dcproj");
    if let Err(error) = disccraft_project::save(project, &file) {
        return Some(format!("not saved: {error}"));
    }
    let opened = disccraft_engine::Session::open(&file);
    let _ = std::fs::remove_file(&file);
    match opened {
        Ok(opened) => {
            let as_json = |project| disccraft_project::to_json(project).unwrap_or_default();
            if as_json(project) == as_json(&opened.project) {
                None
            } else {
                Some(difference(project, &opened.project))
            }
        }
        Err(error) => Some(format!("not opened: {error}")),
    }
}

/// M6.1453: `DISCCRAFT_SWEEP_SEED=<n>` (else 0): what deep mode types into the fields, and the command sweep's mixes.
fn sweep_seed() -> u64 {
    std::env::var("DISCCRAFT_SWEEP_SEED")
        .ok()
        .and_then(|seed| seed.parse().ok())
        .unwrap_or(0)
}

/// M6.1708: the place in the window's own gestures (`count` of them, in the order a run does them) that the run starts
/// at: `DISCCRAFT_SWEEP_FROM=<n>` the nth (from 0), `<n>%` that share of them; without it, in a `deep` sweep with a
/// seed other than 0, one its seed chooses ([`seeded_place`]); else the start. Those before it are done after the
/// others, so that a sweep its time cuts short (deep: some tens of the window's thousands in 800 s of work) sees another
/// part of the window, and none is left out.
fn sweep_from(count: usize, deep: bool) -> usize {
    match std::env::var("DISCCRAFT_SWEEP_FROM") {
        Ok(from) => place_from(&from, count),
        Err(_) if deep => seeded_place(sweep_seed(), count),
        Err(_) => 0,
    }
}

/// The place in `count` gestures that a deep sweep of `seed` starts at: the start for seed 0, else one the seed spreads
/// over them.
fn seeded_place(seed: u64, count: usize) -> usize {
    let count = u64::try_from(count).unwrap_or(u64::MAX);
    if seed == 0 || count == 0 {
        return 0;
    }
    usize::try_from((seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 32) % count).unwrap_or(0)
}

/// The keys of the window's own gestures (`controls`) before the place `place` chooses in them, in the order a run does
/// them: by their tiers, then as the window shows them, each key once (controls of one key are one gesture: the
/// timeline's window showed 4,495 keys in more controls than that, and the place was counted among the controls).
fn before_the_place(controls: &[Control], place: impl FnOnce(usize) -> usize) -> HashSet<String> {
    let mut order: Vec<&Control> = controls.iter().collect();
    order.sort_by_key(|control| control.tier());
    let mut had = HashSet::new();
    let keys: Vec<&String> = order
        .into_iter()
        .map(|control| &control.key)
        .filter(|key| had.insert(*key))
        .collect();
    let from = place(keys.len());
    keys.into_iter().take(from).cloned().collect()
}

/// The place `from` (a `DISCCRAFT_SWEEP_FROM`) names in `count` gestures.
fn place_from(from: &str, count: usize) -> usize {
    let at = match from.trim().strip_suffix('%') {
        Some(share) => share
            .trim()
            .parse::<usize>()
            .map(|share| count * share.min(100) / 100),
        None => from.trim().parse(),
    };
    at.unwrap_or_else(|_| {
        panic!("DISCCRAFT_SWEEP_FROM is not a number of gestures or a share: {from}")
    })
    .min(count)
}

/// M6.1708: `DISCCRAFT_SWEEP_FROM` names a gesture by its number or by a share of them, at most the last; without it, a
/// deep sweep's seed chooses one.
#[test]
fn the_place_a_sweep_starts_at_is_a_number_or_a_share() {
    assert_eq!(place_from("0", 3000), 0);
    assert_eq!(place_from("1200", 3000), 1200);
    assert_eq!(place_from(" 50% ", 2996), 1498);
    assert_eq!(place_from("100%", 2996), 2996);
    assert_eq!(place_from("5000", 2996), 2996);
    assert_eq!(place_from("250%", 10), 10);
    assert!(catch_unwind(|| place_from("half", 10)).is_err());
    // Without it, a deep sweep's seed chooses: the start for 0, other places for others.
    assert_eq!(seeded_place(0, 2996), 0);
    assert_eq!(seeded_place(5, 0), 0);
    let places: HashSet<usize> = (1..=8).map(|seed| seeded_place(seed, 2996)).collect();
    assert_eq!(places.len(), 8, "{places:?}");
    assert!(places.iter().all(|place| *place < 2996), "{places:?}");
    // The place is among the keys, each once, in the order of the tiers: of 3 keys in 5 controls, the first 2.
    let control = |key: &str, gesture: Gesture| Control {
        key: key.to_owned(),
        label: key.to_owned(),
        at: egui::Pos2::ZERO,
        text: false,
        clickable: true,
        gesture,
    };
    let controls = [
        control(
            "drag",
            Gesture::Drag {
                to: egui::Pos2::ZERO,
            },
        ),
        control("a", Gesture::Click),
        control("a", Gesture::Click),
        control("b", Gesture::Click),
        control("b", Gesture::Click),
    ];
    let mut counted = 0;
    let later = before_the_place(&controls, |count| {
        counted = count;
        2
    });
    assert_eq!(counted, 3);
    assert_eq!(later, HashSet::from(["a".to_owned(), "b".to_owned()]));
}

/// What deep mode types into a field (then Enter): `-1` (M6.607), with a seed other than 0 one of [`TYPED`] chosen by
/// the seed and the field, so that runs with other seeds put other values in.
fn typed_into(field: &str) -> &'static str {
    const TYPED: [&str; 10] = [
        "-1",
        "0",
        "4294967296",
        "0.5",
        "1e400",
        "abc",
        "",
        "名前 2",
        "99:99:99:99",
        "-0.0001",
    ];
    let seed = sweep_seed();
    if seed == 0 {
        return TYPED[0];
    }
    let mut hasher = std::hash::DefaultHasher::new();
    (seed, field).hash(&mut hasher);
    let n = usize::try_from(hasher.finish() % TYPED.len() as u64).unwrap_or(0);
    TYPED[n]
}

/// A pass slower than this is a problem (the window would stop answering for that long):
/// `DISCCRAFT_SWEEP_SLOW_SECS`, else 10 s (`cargo xtask coverage` allows more, its build is slower). What counts is how
/// long the pass worked ([`is_slow`]).
fn slow_pass() -> Duration {
    Duration::from_secs(
        std::env::var("DISCCRAFT_SWEEP_SLOW_SECS")
            .ok()
            .and_then(|secs| secs.parse().ok())
            .unwrap_or(10),
    )
}

/// Whether a pass that took `took` on the clock and worked for `worked` (its thread's processor time, where the system
/// says it) is a problem ([`slow_pass`]).
///
/// M6.1369: only the time it worked counts. On a machine with more threads than processors a single pass waited 30 to
/// 72 s for a processor while it worked for a tenth of a second, far more than the passes of the minute around it (which
/// M6.1342 measured it against); a pass that waits for a lock or a program is the watchdog's ([`FROZEN_PASS`]). The clock
/// on the wall counts where the system does not say how long a thread worked.
fn is_slow(took: Duration, worked: Option<Duration>, limit: Duration) -> bool {
    worked.map_or(took > limit, |worked| worked > limit)
}

/// Runs `pass`, and says how long it took on the clock and how long its thread worked (where the system says it).
fn timed<T>(pass: impl FnOnce() -> T) -> (T, Duration, Option<Duration>) {
    let started = Instant::now();
    let worked_before = disccraft_platform::cpu_time::of_this_thread();
    let result = pass();
    let took = started.elapsed();
    let worked = worked_before
        .zip(disccraft_platform::cpu_time::of_this_thread())
        .map(|(before, now)| now.saturating_sub(before));
    (result, took, worked)
}

/// A pass that has not ended in this long is a freeze: the watchdog stops the tests with how it was reached. (On the
/// clock: a pass that waits for a lock or a program works for none of it. The slowest pass on a busy machine took 72 s.)
const FROZEN_PASS: Duration = Duration::from_secs(180);

/// The pass each sweep is in: when it started and how it was reached.
static IN_PASS: std::sync::Mutex<BTreeMap<String, (Instant, String)>> =
    std::sync::Mutex::new(BTreeMap::new());

/// Starts the watchdog (once): a pass that does not end is reported and the process stopped, as a test cannot be
/// stopped from outside its thread.
fn start_watchdog() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let _ = std::thread::Builder::new()
            .name("ui-sweep-watchdog".to_owned())
            .spawn(|| {
                loop {
                    std::thread::sleep(Duration::from_secs(1));
                    let frozen = IN_PASS
                        .lock()
                        .ok()
                        .and_then(|passes| frozen_pass(&passes, Instant::now(), FROZEN_PASS));
                    if let Some(frozen) = frozen {
                        eprintln!(
                            "UI sweep: a pass has not ended in {} s (the window froze): {frozen}",
                            FROZEN_PASS.as_secs()
                        );
                        std::process::exit(101);
                    }
                }
            });
    });
}

/// The first of `passes` (a sweep's name, when its pass started, how it was reached) that has not ended in `limit` at
/// `now`: the sweep's name and the path.
fn frozen_pass(
    passes: &BTreeMap<String, (Instant, String)>,
    now: Instant,
    limit: Duration,
) -> Option<String> {
    passes
        .iter()
        .find(|(_, (since, _))| now.saturating_duration_since(*since) > limit)
        .map(|(name, (_, path))| format!("{name}: {path}"))
}

/// The file the settings of this process's windows are kept in.
fn settings_file() -> Option<PathBuf> {
    crate::workspace::settings_dir().map(|dir| dir.join("config.toml"))
}

impl Sweep {
    /// One run: a new window with `pick` selected and `action` run, then clicks on what it shows; `base` is what
    /// the window shows with nothing run (its controls are clicked once per selection). `None` when a panic stopped it.
    fn run(&mut self, pick: Pick, action: Option<Action>, base: &HashSet<String>) -> Option<()> {
        self.settings = settings_file().and_then(|file| std::fs::read(file).ok());
        let mut world = World::new(&self.dir, self.depth, pick);
        self.report.runs += 1;
        world.select(pick);
        let mut path = vec![
            format!("{pick:?}"),
            action.map_or("(nothing run)".to_owned(), |a| format!("{a:?}")),
        ];
        self.history.clone_from(&path);
        self.press_all(&mut world, (pick, action), base, &mut path)?;
        self.finish_background(&mut world, &path)
    }

    /// M6.1342: the work the window has on threads of its own (a disc label, a menu's PSD) goes on after the last gesture:
    /// the window looks on until it is done, so that it is seen to end and what it says is read, and nothing of it is
    /// written once the sweep's folder is removed.
    fn finish_background(&mut self, world: &mut World, path: &[String]) -> Option<()> {
        let started = Instant::now();
        while world.app.has_background_work() {
            if started.elapsed() > FROZEN_PASS {
                self.note(
                    &format!(
                        "work on a thread of its own has not ended in {} s",
                        FROZEN_PASS.as_secs()
                    ),
                    path,
                );
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
            let none = egui::Modifiers::NONE;
            let _ = self.pass(world, Vec::new(), none, None, path, false)?;
        }
        Some(())
    }

    /// The gestures of a run in `world` (`path`: how it was reached): what `action` shows, else the window's own.
    fn press_all(
        &mut self,
        world: &mut World,
        (pick, action): (Pick, Option<Action>),
        base: &HashSet<String>,
        path: &mut Vec<String>,
    ) -> Option<()> {
        let made_before = world.app.session.steps_made();
        let project_before = self.round_trip_before(world);
        let mut seen = self.pass(world, Vec::new(), egui::Modifiers::NONE, action, path, true)?;
        for _ in 0..2 {
            seen = self.pass(world, Vec::new(), egui::Modifiers::NONE, None, path, true)?;
        }
        record_undo_steps(
            &self.name,
            world,
            made_before,
            path,
            (&self.history, self.settings.as_deref()),
        );
        self.check_round_trip(world, project_before, path);
        // The window's own controls once per selection (all of them in the run with nothing run), the ones an action
        // opened once for that action.
        let root = path[1].clone();
        let scope = |control: &Control| {
            if action.is_none() || base.contains(&control.key) {
                format!("{pick:?}/{}", control.key)
            } else {
                format!("{pick:?}/{root}/{}", control.key)
            }
        };
        // An action's run leaves the window's own drags and canvases to the window's test.
        let nothing = HashSet::new();
        let skip = if action.is_some() { base } else { &nothing };
        // The actions that bring a panel forward (Window ▸ …) get more: its canvas's items, drags and keys.
        let budget = match action {
            None => usize::MAX,
            Some(action) if format!("{action:?}").starts_with("Window") => self.depth.panel_clicks,
            Some(_) => self.depth.clicks,
        };
        let mut clicks = 0;
        // In the run with nothing run: the gestures since the last of the window's own.
        let mut since_base = 0;
        // What the window showed before the last gesture: what it shows now and did not then is what the gesture
        // opened (a menu's items, a dialog), done first.
        let mut before: HashSet<String> = HashSet::new();
        while clicks < budget && !self.clock.is_up() {
            // Enough of what the window's last gesture opened: closed, back to the window's own gestures.
            let limited = action.is_none() && since_base >= self.depth.opened;
            if limited && since_base == self.depth.opened {
                since_base += 1;
                self.history.push(ESCAPED_TWICE.to_owned());
                for _ in 0..2 {
                    let none = egui::Modifiers::NONE;
                    let _ = self.pass(
                        world,
                        press(egui::Key::Escape, none),
                        none,
                        None,
                        path,
                        false,
                    )?;
                }
                seen = self.pass(world, Vec::new(), egui::Modifiers::NONE, None, path, true)?;
            }
            // What the action (or the last click) opened comes first, the closing buttons last; the drags and the
            // items on canvases when the rest has been done.
            let clicked = &self.clicked;
            // (M6.1708: the window's own gestures before the place `DISCCRAFT_SWEEP_FROM` names, after the others.)
            let later = if action.is_none() {
                &self.later
            } else {
                &nothing
            };
            let next = |seen: &Seen| {
                let mut fresh: Vec<&Control> = seen
                    .controls
                    .iter()
                    .filter(|control| !clicked.contains(&scope(control)))
                    .filter(|control| !limited || base.contains(&control.key))
                    .collect();
                fresh.sort_by_key(|control| {
                    (
                        base.contains(&control.key),
                        later.contains(&control.key),
                        before.contains(&control.key),
                        control.tier(),
                    )
                });
                fresh.first().map(|control| (*control).clone())
            };
            let mut chosen = next(&seen);
            // The drags and the items on canvases go before the keys and what closes: looked for when no click is
            // left.
            if !seen.full
                && chosen
                    .as_ref()
                    .is_none_or(|control| control.tier() >= 2 || later.contains(&control.key))
            {
                world.more(&mut seen, skip);
                chosen = next(&seen);
            }
            let Some(control) = chosen else {
                break;
            };
            let _ = self.clicked.insert(scope(&control));
            clicks += 1;
            self.report.clicks += 1;
            self.report.done[usize::from(control.gesture.rank())] += 1;
            if action.is_none() && base.contains(&control.key) {
                // Each of the window's own gestures starts from the window: the path too.
                since_base = 0;
                path.truncate(2);
            } else {
                since_base += 1;
            }
            path.push(control.label.clone());
            self.history
                .push(format!("{}{KEY_MARK}{}", control.label, control.key));
            if std::env::var_os("DISCCRAFT_SWEEP_TRACE").is_some() {
                eprintln!("{}: {}", self.name, path.join(" ▸ "));
            }
            before = seen
                .controls
                .iter()
                .map(|shown| shown.key.clone())
                .collect();
            let made_before = world.app.session.steps_made();
            let project_before = self.round_trip_before(world);
            seen = self.perform(world, &control, path)?;
            record_undo_steps(
                &self.name,
                world,
                made_before,
                path,
                (&self.history, self.settings.as_deref()),
            );
            self.check_round_trip(world, project_before, path);
            // Back to the window when what is open has nothing left to do (Escape closes it).
            let done = |seen: &Seen, clicked: &HashSet<String>| {
                let mut open = seen
                    .controls
                    .iter()
                    .filter(|control| !base.contains(&control.key))
                    .peekable();
                open.peek().is_some() && open.all(|control| clicked.contains(&scope(control)))
            };
            if action.is_some() && done(&seen, &self.clicked) && !seen.full {
                world.more(&mut seen, skip);
            }
            if action.is_some() && done(&seen, &self.clicked) {
                self.history.push(ESCAPED.to_owned());
                seen = self.pass(
                    world,
                    press(egui::Key::Escape, egui::Modifiers::NONE),
                    egui::Modifiers::NONE,
                    None,
                    path,
                    true,
                )?;
            }
        }
        Some(())
    }

    /// Does `control`'s gesture in `world` (`path`: how it was reached): what the window shows after it.
    fn perform(
        &mut self,
        world: &mut World,
        control: &Control,
        path: &mut Vec<String>,
    ) -> Option<Seen> {
        let none = egui::Modifiers::NONE;
        let at = control.at;
        let (primary, secondary) = (egui::PointerButton::Primary, egui::PointerButton::Secondary);
        let steps: Vec<(Vec<egui::Event>, egui::Modifiers)> = match &control.gesture {
            Gesture::Click => {
                let mut events = click(at, primary);
                if control.text && self.depth.typing {
                    events.extend(press(egui::Key::A, egui::Modifiers::COMMAND));
                    // (Nothing typed: the field emptied.)
                    match typed_into(&control.key) {
                        "" => events.extend(press(egui::Key::Backspace, none)),
                        text => events.push(egui::Event::Text(text.to_owned())),
                    }
                    events.extend(press(egui::Key::Enter, none));
                }
                vec![(events, none)]
            }
            Gesture::RightClick => vec![(click(at, secondary), none)],
            // M6.1463: and passes with nothing for its second click ([`PASSES_AFTER_DOUBLE_CLICK`]).
            Gesture::DoubleClick => {
                let mut steps = vec![(double_click(at), none)];
                steps.extend(
                    std::iter::repeat_with(|| (Vec::new(), none)).take(PASSES_AFTER_DOUBLE_CLICK),
                );
                steps
            }
            Gesture::Input { events, modifiers } => {
                let mut all = vec![egui::Event::PointerMoved(at)];
                all.extend(events.iter().cloned());
                vec![(all, *modifiers)]
            }
            Gesture::KeyDrag { key, to } => {
                let mut steps = vec![(
                    {
                        let mut events = vec![egui::Event::PointerMoved(at)];
                        events.extend(press(*key, none));
                        events
                    },
                    none,
                )];
                steps.push((
                    vec![egui::Event::PointerMoved(at), button(at, primary, true)],
                    none,
                ));
                if *to != at {
                    steps.push((vec![egui::Event::PointerMoved(at.lerp(*to, 0.5))], none));
                    steps.push((vec![egui::Event::PointerMoved(*to)], none));
                }
                steps.push((vec![button(*to, primary, false)], none));
                steps
            }
            // Pressed, moved past egui's distance for a click, then the rest of the way, and let go.
            Gesture::Drag { to } => vec![
                (
                    vec![egui::Event::PointerMoved(at), button(at, primary, true)],
                    none,
                ),
                (vec![egui::Event::PointerMoved(at.lerp(*to, 0.5))], none),
                (vec![egui::Event::PointerMoved(*to)], none),
                (vec![button(*to, primary, false)], none),
            ],
        };
        for (events, modifiers) in steps {
            let _ = self.pass(world, events, modifiers, None, path, false)?;
        }
        let mut seen = self.pass(world, Vec::new(), none, None, path, true)?;
        if matches!(control.gesture, Gesture::Click) && self.depth.right_clicks && !control.text {
            path.push(format!("{} (right click)", control.label));
            let _ = self.pass(world, click(at, secondary), none, None, path, false)?;
            seen = self.pass(world, Vec::new(), none, None, path, true)?;
            let _ = path.pop();
        }
        Some(seen)
    }

    /// A pass of `world`; a panic, a clash or a job that stopped is noted with how it was reached.
    fn pass(
        &mut self,
        world: &mut World,
        events: Vec<egui::Event>,
        modifiers: egui::Modifiers,
        action: Option<Action>,
        path: &[String],
        look: bool,
    ) -> Option<Seen> {
        self.report.passes += 1;
        if let Ok(mut passes) = IN_PASS.lock() {
            let _ = passes.insert(self.name.clone(), (Instant::now(), path.join(" ▸ ")));
        }
        let (result, took, worked) = timed(|| world.pass(events, modifiers, action, look));
        if let Ok(mut passes) = IN_PASS.lock() {
            let _ = passes.remove(&self.name);
        }
        record_pass_time(&self.name, worked.unwrap_or(took), path);
        if is_slow(took, worked, slow_pass()) {
            let mut what = format!(
                "a pass took {:.0} s ({})",
                took.as_secs_f64(),
                path.last().map_or("", String::as_str)
            );
            if let Some(worked) = worked {
                let _ = write!(what, ", at work for {:.1} s", worked.as_secs_f64());
            }
            self.note(&what, path);
        }
        match result {
            Ok(seen) => {
                for clash in &seen.clashes {
                    // The id differs from run to run: the place is in the path.
                    let what = clash.split(" ID ").next().unwrap_or(clash);
                    self.note(
                        &format!("{what} ID ({})", path.last().map_or("", String::as_str)),
                        path,
                    );
                }
                for button in &seen.unnamed {
                    // Where it is changes with what is open beside it: the place is in the path.
                    let mut path = path.to_vec();
                    path.push(format!("at {:.0},{:.0}", button.at.x, button.at.y));
                    self.note(&format!("a button without a name: {}", button.what), &path);
                }
                for row in &seen.unkeyed {
                    let mut path = path.to_vec();
                    path.push(format!("at {:.0},{:.0}", row.at.x, row.at.y));
                    self.note(&format!("a row the keys pass over: {}", row.what), &path);
                }
                let status = world.app.status.to_lowercase();
                // ("internal error": work on a thread of its own panicked.)
                let stopped = ["unexpectedly", "panicked", "internal error"];
                if stopped.iter().any(|word| status.contains(word)) {
                    self.note(&format!("status: {}", world.app.status), path);
                }
                Some(seen)
            }
            Err(panic) => {
                self.note(&format!("panic: {panic}"), path);
                None
            }
        }
    }
}

impl Sweep {
    /// Notes a problem (once for each kind) with how it was reached, and writes the window's whole history to a file
    /// in the temporary folder that `DISCCRAFT_SWEEP_REPLAY` replays ([`ui_sweep_replay`]), and the settings it started
    /// with (`.toml`) and the problem (`.problem`) beside it.
    fn note(&mut self, what: &str, path: &[String]) {
        if self.report.problems.contains_key(what) {
            return;
        }
        // (The process's number in the name: two runs at once, such as a deep sweep and the gate's, keep their own.)
        let folder = std::env::temp_dir().join("disccraft-sweep-problems");
        let file = folder.join(format!(
            "{}-{}-{}.txt",
            self.name.replace([',', ' ', '/'], "_"),
            std::process::id(),
            self.report.problems.len() + 1
        ));
        let written = std::fs::create_dir_all(&folder)
            .and_then(|()| std::fs::write(&file, self.history.join("\n")))
            .is_ok();
        if let Some(settings) = &self.settings {
            let _ = std::fs::write(file.with_extension("toml"), settings);
        }
        // What it is, to read before the other windows of a long run are done.
        let _ = std::fs::write(
            file.with_extension("problem"),
            format!("{what}\n{}\n", path.join(" ▸ ")),
        );
        let mut text = path.join(" ▸ ");
        if written {
            let _ = write!(
                text,
                "\n    (to see it again: DISCCRAFT_SWEEP_REPLAY={})",
                file.display()
            );
        }
        let _ = self.report.problems.insert(what.to_owned(), text);
    }

    /// The project before a gesture, for [`Sweep::check_round_trip`] (that the last check left, while nothing changed
    /// since): `None` without `DISCCRAFT_SWEEP_ROUNDTRIP`.
    fn round_trip_before(&mut self, world: &World) -> Option<Before> {
        std::env::var_os("DISCCRAFT_SWEEP_ROUNDTRIP")?;
        Some(self.round_trip_start(world))
    }

    /// The project before a gesture (that the last check left, while nothing changed since).
    fn round_trip_start(&mut self, world: &World) -> Before {
        match self.round_trip.last.take() {
            Some(last) if last.is_now(&world.app.session) => last,
            _ => Before::of(&world.app),
        }
    }

    /// M6.1453: the checks of `DISCCRAFT_SWEEP_ROUNDTRIP` ([`RoundTrip`]) of what a gesture did to the project.
    fn check_round_trip(&mut self, world: &mut World, before: Option<Before>, path: &[String]) {
        static WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let (Some(file), Some(before)) = (std::env::var_os("DISCCRAFT_SWEEP_ROUNDTRIP"), before)
        else {
            return;
        };
        let found = self.round_trip_found(world, before);
        if found.is_empty() {
            return;
        }
        self.round_trip.found += found.len();
        let _guard = WRITE.lock();
        if let Ok(mut out) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(file)
        {
            use std::io::Write as _;
            for (check, how) in found {
                let line = format!("{check}\t{}\t{how}\t{}\n", self.name, path.join(" ▸ "));
                let _ = out.write_all(line.as_bytes());
            }
        }
    }

    /// What [`Sweep::check_round_trip`] finds of the gesture done since `before`: the check and how it failed.
    fn round_trip_found(
        &mut self,
        world: &mut World,
        before: Before,
    ) -> Vec<(&'static str, String)> {
        let session = &world.app.session;
        // A new or another project (New Project, Open), or nothing changed.
        if session.document() != before.document || session.revision == before.revision {
            self.round_trip.last = Some(Before::of(&world.app));
            return Vec::new();
        }
        let after = session.project.clone();
        let steps = session.undo_depth();
        let added = steps_added(session, before.made).len();
        let joined = world.app.nudges.joined != before.joined;
        let mut found = Vec::new();
        if !same(&before.project, &after) {
            self.round_trip.checked += 1;
            if added > MOST_STEPS_UNDONE {
                self.round_trip.passed_over += 1;
            } else if added > 0 {
                for _ in 0..added {
                    world.app.undo();
                }
                if !same(&before.project, &world.app.session.project) {
                    found.push((
                        "undo",
                        difference(&before.project, &world.app.session.project),
                    ));
                }
                for _ in 0..added {
                    world.app.redo();
                }
                if !same(&after, &world.app.session.project) {
                    found.push(("redo", difference(&after, &world.app.session.project)));
                }
            } else if steps == before.steps && joined {
                self.check_joined(world, &before.project, &after, &mut found);
            } else if steps == before.steps {
                found.push(("no step", difference(&before.project, &after)));
            }
            // (No step made and another depth: the gesture was an undo or a redo, which takes nothing back.)
            if let Some(how) = reopened(&self.dir, &after) {
                found.push(("reopen", how));
            }
        }
        // M6.1611: the step a gesture made alone, for the presses that go into it next (its undo and redo just checked
        // left it the newest).
        let session = &world.app.session;
        self.round_trip.step = match self.round_trip.step.take() {
            _ if added == 1 => Some(Step {
                document: session.document(),
                made: session.steps_made(),
                depth: session.undo_depth(),
                project: before.project,
            }),
            Some(step) if step.is_last(session) => Some(step),
            _ => None,
        };
        self.round_trip.last = Some(Before::of(&world.app));
        found
    }

    /// M6.1611: a change the arrow keys made into the last step (M6.1497, M6.1505): that step is the last one an arrow
    /// press made, one Edit ▸ Undo brings back the project as it was before that step, and one Edit ▸ Redo `after`.
    /// (Not known before that step, when it was not one gesture's alone: the undo is passed over.)
    fn check_joined(
        &mut self,
        world: &mut World,
        before: &disccraft_project::Project,
        after: &disccraft_project::Project,
        found: &mut Vec<(&'static str, String)>,
    ) {
        let session = &world.app.session;
        if world.app.nudges.stepped != Some((session.document(), session.steps_made())) {
            let into = session.undo_label().unwrap_or_default();
            found.push((
                "joined",
                format!("into {into:?}: {}", difference(before, after)),
            ));
            return;
        }
        let Some(was) = self
            .round_trip
            .step
            .as_ref()
            .filter(|step| step.is_last(session))
            .map(|step| step.project.clone())
        else {
            self.round_trip.passed_over += 1;
            return;
        };
        world.app.undo();
        if !same(&was, &world.app.session.project) {
            found.push(("undo", difference(&was, &world.app.session.project)));
        }
        world.app.redo();
        if !same(after, &world.app.session.project) {
            found.push(("redo", difference(after, &world.app.session.project)));
        }
    }

    /// The controls the window shows with `pick` selected and nothing run.
    fn base(&mut self, pick: Pick) -> HashSet<String> {
        let mut world = World::new(&self.dir, self.depth, pick);
        world.select(pick);
        let path = vec![format!("{pick:?}"), "(the window)".to_owned()];
        let mut seen = None;
        for _ in 0..3 {
            seen = self.pass(
                &mut world,
                Vec::new(),
                egui::Modifiers::NONE,
                None,
                &path,
                true,
            );
        }
        seen.map(|mut seen| {
            world.more(&mut seen, &HashSet::new());
            // M6.1708: those before the place `DISCCRAFT_SWEEP_FROM` (or a deep sweep's seed) names go after the others.
            let deep = self.depth.clicks == usize::MAX;
            self.later = before_the_place(&seen.controls, |count| sweep_from(count, deep));
            seen.controls
                .into_iter()
                .map(|control| control.key)
                .collect()
        })
        .unwrap_or_default()
    }
}

/// Which part of a selection's sweep a test does (the parts run side by side).
#[derive(Clone, Copy, Debug)]
enum Share {
    /// The window's own gestures (and a little of what each opens).
    Window,
    /// Every second action of [`Action::ALL`] from the `n`th (0 or 1) and what each shows (the window's own
    /// gestures taken as done). (Alternate ones: the actions that bring a panel forward, which take longer, are
    /// together at the end of the list.)
    Actions(usize),
}

/// The actions at even places, those at odd ones.
const FIRST_HALF: Share = Share::Actions(0);
const SECOND_HALF: Share = Share::Actions(1);

/// A share of the sweep with `pick` selected: the window's own gestures, or actions (those whose name has
/// `DISCCRAFT_SWEEP_ONLY` in it, when it is set) and what each shows.
fn sweep(pick: Pick, share: Share) {
    install_panic_note();
    let _sandbox = Sandbox::open();
    let depth = Depth::from_env();
    let only = std::env::var("DISCCRAFT_SWEEP_ONLY").ok();
    let name = match share {
        Share::Window => format!("{pick:?}, the window"),
        Share::Actions(n) => format!("{pick:?}, actions {} of 2", n + 1),
    };
    let dir = std::env::temp_dir().join(format!(
        "disccraft-sweep-{}-{pick:?}-{}",
        std::process::id(),
        match share {
            Share::Window => 0,
            Share::Actions(n) => n + 1,
        }
    ));
    // How long the sweep's thread may work ([`Clock`]): `DISCCRAFT_SWEEP_LIMIT_SECS` (`cargo xtask coverage`: its build
    // is slower), else 10 minutes, 3 hours deep.
    let limit = std::env::var("DISCCRAFT_SWEEP_LIMIT_SECS")
        .ok()
        .and_then(|secs| secs.parse().ok())
        .map_or(
            if depth.clicks == usize::MAX {
                Duration::from_secs(3 * 3600)
            } else {
                Duration::from_secs(600)
            },
            Duration::from_secs,
        );
    start_watchdog();
    let mut sweep = Sweep {
        name: name.clone(),
        history: Vec::new(),
        settings: None,
        depth,
        dir: dir.clone(),
        clicked: HashSet::new(),
        report: Report::default(),
        clock: Clock::start(limit),
        round_trip: RoundTrip::default(),
        later: HashSet::new(),
    };
    let base = sweep.base(pick);
    // (M6.1708: the window's own gestures are the window share's.)
    if !matches!(share, Share::Window) {
        sweep.later.clear();
    }
    // (M6.1708: how many of the window's own gestures were done, for the report.)
    let mut own_done = None;
    match share {
        Share::Window if only.is_none() => {
            // The window's own gestures, in a new window while some are left that the last one did (a gesture such
            // as New Project takes the rest off the screen; a panic stops a run).
            let left = |sweep: &Sweep| {
                base.iter()
                    .filter(|key| !sweep.clicked.contains(&format!("{pick:?}/{key}")))
                    .count()
            };
            let mut before = usize::MAX;
            for _ in 0..depth.window_runs {
                let _ = sweep.run(pick, None, &base);
                let now = left(&sweep);
                if now == 0 || now >= before {
                    break;
                }
                before = now;
            }
            own_done = Some(base.len() - left(&sweep));
            if sweep.clock.is_up() {
                sweep.report.problem(
                    "the sweep ran out of time",
                    &[format!("{pick:?}"), "(the window)".to_owned()],
                );
            }
        }
        Share::Window => {}
        Share::Actions(n) => {
            // The window's own gestures are the window share's.
            sweep
                .clicked
                .extend(base.iter().map(|key| format!("{pick:?}/{key}")));
            for action in Action::ALL.into_iter().skip(n).step_by(2) {
                if sweep.clock.is_up() {
                    sweep.report.problem(
                        "the sweep ran out of time",
                        &[format!("{pick:?}"), format!("{action:?}")],
                    );
                    break;
                }
                if only
                    .as_deref()
                    .is_some_and(|only| !format!("{action:?}").contains(only))
                {
                    continue;
                }
                // M6.621: an action that does the same whatever part of the menu is selected runs with the button
                // selected only (quick; deep: with each). Edit Menu in PhotoCraft writes the viewer's menu as a PSD, in
                // the pass in a test's window: three of those at once took 10 to 13 s on the gate's machine, and
                // PhotoCraft's writing (unlike its reading, M9.164) still takes seconds on a busy one.
                if depth.clicks != usize::MAX
                    && matches!(pick, Pick::MenuText | Pick::MenuGraphic)
                    && action == Action::EditMenuInPhotoCraft
                {
                    continue;
                }
                let _ = sweep.run(pick, Some(action), &base);
            }
        }
    }
    remove_folder(&dir);
    let report = &sweep.report;
    let mut text = format!(
        "UI sweep ({name}): {} gestures in the window, {} runs, {} passes, {} gestures ({} clicks, {} double \
         clicks, {} keys and turns of the wheel, {} drags, {} right clicks) in {:.0} s, {:.0} s of them at work; kept \
         from happening: {:?}\n",
        base.len(),
        report.runs,
        report.passes,
        report.clicks,
        report.done[0],
        report.done[1],
        report.done[2],
        report.done[3],
        report.done[4],
        sweep.clock.started.elapsed().as_secs_f64(),
        sweep.clock.worked().as_secs_f64(),
        Sandbox::noted()
            .into_iter()
            .collect::<std::collections::BTreeSet<_>>(),
    );
    // (M6.1708: where a run its time cut short got to, and where `DISCCRAFT_SWEEP_FROM` or the seed started it.)
    if let Some(done) = own_done
        && (sweep.clock.is_up() || !sweep.later.is_empty())
    {
        let _ = writeln!(
            text,
            "the window's own gestures done: {done} of {}, from gesture {} (DISCCRAFT_SWEEP_FROM, or a deep sweep's seed)",
            base.len(),
            sweep.later.len()
        );
    }
    if std::env::var_os("DISCCRAFT_SWEEP_ROUNDTRIP").is_some() {
        let checks = &sweep.round_trip;
        let _ = writeln!(
            text,
            "round trip: {} changes checked, {} of them without their undo checked, {} lines written",
            checks.checked, checks.passed_over, checks.found
        );
    }
    for (what, path) in &report.problems {
        let _ = writeln!(text, "- {what}\n    {path}");
    }
    println!("{text}");
    assert!(report.problems.is_empty(), "{text}");
}

/// Removes a sweep's folder: tried again for a while (at most [`disccraft_test_support::LONGEST_WAIT`]), as a thread of
/// a window that is gone may still write a file there.
fn remove_folder(dir: &Path) {
    let started = Instant::now();
    while started.elapsed() < disccraft_test_support::LONGEST_WAIT {
        let _ = std::fs::remove_dir_all(dir);
        if !dir.exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The sweep's tests: for each kind of selection, the window's own gestures and the two halves of the actions.
macro_rules! sweeps {
    ($($name:ident: $pick:expr, $share:expr;)*) => {
        $(
            #[test]
            fn $name() {
                sweep($pick, $share);
            }
        )*
    };
}

// M6.603 / M6.606: no panic, no widget id used twice, no job stopped unexpectedly, no pass slow or frozen.
sweeps! {
    ui_sweep_nothing_selected_window: Pick::Nothing, Share::Window;
    ui_sweep_nothing_selected_actions_1: Pick::Nothing, FIRST_HALF;
    ui_sweep_nothing_selected_actions_2: Pick::Nothing, SECOND_HALF;
    ui_sweep_asset_selected_window: Pick::Asset, Share::Window;
    ui_sweep_asset_selected_actions_1: Pick::Asset, FIRST_HALF;
    ui_sweep_asset_selected_actions_2: Pick::Asset, SECOND_HALF;
    ui_sweep_timeline_selected_window: Pick::Timeline, Share::Window;
    ui_sweep_timeline_selected_actions_1: Pick::Timeline, FIRST_HALF;
    ui_sweep_timeline_selected_actions_2: Pick::Timeline, SECOND_HALF;
    ui_sweep_menu_selected_window: Pick::Menu, Share::Window;
    ui_sweep_menu_selected_actions_1: Pick::Menu, FIRST_HALF;
    ui_sweep_menu_selected_actions_2: Pick::Menu, SECOND_HALF;
    ui_sweep_psd_menu_selected_window: Pick::PsdMenu, Share::Window;
    ui_sweep_psd_menu_selected_actions_1: Pick::PsdMenu, FIRST_HALF;
    ui_sweep_psd_menu_selected_actions_2: Pick::PsdMenu, SECOND_HALF;
    ui_sweep_menu_text_selected_window: Pick::MenuText, Share::Window;
    ui_sweep_menu_text_selected_actions_1: Pick::MenuText, FIRST_HALF;
    ui_sweep_menu_text_selected_actions_2: Pick::MenuText, SECOND_HALF;
    ui_sweep_menu_graphic_selected_window: Pick::MenuGraphic, Share::Window;
    ui_sweep_menu_graphic_selected_actions_1: Pick::MenuGraphic, FIRST_HALF;
    ui_sweep_menu_graphic_selected_actions_2: Pick::MenuGraphic, SECOND_HALF;
    ui_sweep_slideshow_selected_window: Pick::Slideshow, Share::Window;
    ui_sweep_slideshow_selected_actions_1: Pick::Slideshow, FIRST_HALF;
    ui_sweep_slideshow_selected_actions_2: Pick::Slideshow, SECOND_HALF;
    ui_sweep_playlist_selected_window: Pick::Playlist, Share::Window;
    ui_sweep_playlist_selected_actions_1: Pick::Playlist, FIRST_HALF;
    ui_sweep_playlist_selected_actions_2: Pick::Playlist, SECOND_HALF;
    ui_sweep_chapter_playlist_selected_window: Pick::ChapterPlaylist, Share::Window;
    ui_sweep_chapter_playlist_selected_actions_1: Pick::ChapterPlaylist, FIRST_HALF;
    ui_sweep_chapter_playlist_selected_actions_2: Pick::ChapterPlaylist, SECOND_HALF;
}

/// The sweep's project, its main menu chosen, in an app of its own (files in `dir`) for other tests of the window.
pub(crate) fn filled(dir: &Path) -> (egui::Context, DiscCraftApp) {
    let mut world = World::new(dir, Depth::from_env(), Pick::Menu);
    world.select(Pick::Menu);
    (world.ctx, world.app)
}

/// The sweep's kinds of selection, in its order.
const PICKS: [Pick; 10] = [
    Pick::Nothing,
    Pick::Asset,
    Pick::Timeline,
    Pick::Menu,
    Pick::PsdMenu,
    Pick::MenuText,
    Pick::MenuGraphic,
    Pick::Slideshow,
    Pick::Playlist,
    Pick::ChapterPlaylist,
];

/// M6.1482: the sweep's project chosen as the sweep's kind of selection number `kind` is (from nothing to a chapter
/// playlist); `None` past the last.
pub(crate) fn filled_as(dir: &Path, kind: usize) -> Option<(egui::Context, DiscCraftApp)> {
    let pick = PICKS.get(kind).copied()?;
    let mut world = World::new(dir, Depth::from_env(), pick);
    world.select(pick);
    Some((world.ctx, world.app))
}

/// M6.1342: a sweep's time is what its thread works, not what it waits.
#[test]
fn a_sweep_that_waits_uses_none_of_its_time() {
    if disccraft_platform::cpu_time::of_this_thread().is_none() {
        return;
    }
    let clock = Clock::start(Duration::from_millis(100));
    std::thread::sleep(Duration::from_millis(300));
    assert!(!clock.is_up(), "{:?}", clock.worked());
    let mut sum = 0_u64;
    while !clock.is_up() {
        for n in 0..10_000_u64 {
            sum = std::hint::black_box(sum.wrapping_add(n));
        }
        let waited = clock.started.elapsed();
        assert!(
            waited < disccraft_test_support::LONGEST_WAIT,
            "it did not count"
        );
    }
}

/// M6.1369: a pass that works for longer than the limit is a problem however busy the machine is, and one that only takes
/// long on the clock (it waited for a processor) is not.
#[test]
fn a_slow_pass_is_told_from_a_busy_machine() {
    let limit = Duration::from_secs(10);
    let ms = Duration::from_millis;
    assert!(is_slow(ms(10_500), Some(ms(10_100)), limit));
    assert!(is_slow(ms(72_000), Some(ms(12_000)), limit));
    assert!(!is_slow(ms(72_000), Some(ms(100)), limit));
    assert!(!is_slow(ms(9_000), Some(ms(8_000)), limit));
    // Where the system does not say how long a thread worked, the clock on the wall counts, as before.
    assert!(is_slow(ms(12_100), None, limit));
    assert!(!is_slow(ms(9_000), None, limit));
}

/// M6.1369: a pass made slow on purpose: one that works for longer than the limit is noted as slow, one that waits is not
/// slow but, waiting on, is found by the watchdog with how it was reached.
#[test]
fn a_pass_that_works_long_is_slow_and_one_that_waits_is_frozen() {
    let limit = Duration::from_millis(200);
    // Works: the thread's time goes past the limit.
    let ((), took, worked) = timed(|| {
        let clock = Clock::start(Duration::from_millis(400));
        let mut sum = 0_u64;
        while !clock.is_up() {
            for n in 0..10_000_u64 {
                sum = std::hint::black_box(sum.wrapping_add(n));
            }
        }
    });
    assert!(is_slow(took, worked, limit), "{took:?} {worked:?}");
    // Waits: twice the limit on the clock, little of it at work.
    let ((), took, worked) = timed(|| std::thread::sleep(limit * 2));
    if worked.is_some() {
        assert!(!is_slow(took, worked, limit), "{took:?} {worked:?}");
    }
    // Waits on: the watchdog sees it, and how it was reached, once it has gone on for longer than its limit.
    let (go_on, wait) = std::sync::mpsc::channel::<()>();
    let started = Instant::now();
    let frozen =
        std::thread::spawn(move || wait.recv_timeout(disccraft_test_support::LONGEST_WAIT));
    let passes = BTreeMap::from([(
        "ui_sweep_example".to_owned(),
        (started, "Menu ▸ Open".to_owned()),
    )]);
    assert_eq!(frozen_pass(&passes, started, limit), None);
    while started.elapsed() <= limit {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!frozen.is_finished());
    assert_eq!(
        frozen_pass(&passes, Instant::now(), limit).as_deref(),
        Some("ui_sweep_example: Menu ▸ Open")
    );
    let _ = go_on.send(());
    assert!(frozen.join().is_ok_and(|ended| ended.is_ok()));
    assert_eq!(frozen_pass(&BTreeMap::new(), Instant::now(), limit), None);
}

/// M6.606: the sweep's project opens the project preview: the preview's code is in the sweep. (A chapter playlist with no
/// entries and a timeline with no video had kept it shut. The timeline is left off the disc, and so M6.1168 opens it.)
#[test]
fn the_sweeps_project_opens_the_preview() {
    install_panic_note();
    let _sandbox = Sandbox::open();
    let dir = std::env::temp_dir().join(format!("disccraft-sweep-{}-preview", std::process::id()));
    for pick in [Pick::Timeline, Pick::Nothing] {
        let mut world = World::new(&dir, Depth::from_env(), pick);
        world.select(pick);
        let none = egui::Modifiers::NONE;
        let shown = world.pass(Vec::new(), none, Some(Action::Preview), true);
        assert!(shown.is_ok(), "{:?}", shown.err());
        for _ in 0..2 {
            let shown = world.pass(Vec::new(), none, None, true);
            assert!(shown.is_ok(), "{:?}", shown.err());
        }
        assert!(
            world.app.project_preview.is_some(),
            "{pick:?}: {}",
            world.app.status
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// M6.614: with the PSD's menu selected, the Layers panel lists the PSD's layer tree (its groups, the hidden layer, the
/// button sets, the page's `(#)` group) and a click on the page's group shows that page; with the main menu, its page's
/// `(#)` row: the sweep reaches both. M6.1254: a button deleted, its set is no longer listed and the next set still
/// selects its own button. M6.1259: a button converted to an object, its set is a plain group.
#[test]
fn the_sweeps_menus_list_their_layers_and_pages() {
    install_panic_note();
    let _sandbox = Sandbox::open();
    let dir = std::env::temp_dir().join(format!("disccraft-sweep-{}-layers", std::process::id()));
    let none = egui::Modifiers::NONE;
    let texts = |world: &mut World, events: Vec<egui::Event>| -> Vec<(String, egui::Rect)> {
        let shown = world.pass(events, none, None, true);
        assert!(shown.is_ok(), "{:?}", shown.err());
        let shown = world.pass(Vec::new(), none, None, true);
        shown.map(|seen| seen.texts).unwrap_or_default()
    };
    let mut world = World::new(&dir, Depth::from_env(), Pick::PsdMenu);
    world.select(Pick::PsdMenu);
    world.app.show_panel(crate::workspace::Panel::Layers);
    let seen = texts(&mut world, Vec::new());
    for name in [
        "(#) Episodes",
        "(+) Play",
        "(+) Next",
        "Decor",
        "Hidden",
        "Background",
    ] {
        assert!(
            seen.iter().any(|(text, _)| text == name),
            "{name} not in the Layers panel: {:?}",
            seen.iter().map(|(text, _)| text).collect::<Vec<_>>()
        );
    }
    let page = seen
        .iter()
        .find(|(text, _)| text == "(#) Episodes")
        .map(|(_, rect)| rect.center())
        .unwrap();
    let _ = texts(&mut world, click(page, egui::PointerButton::Primary));
    let pages = world.app.session.project.menu_pages(world.ids.psd_menu);
    assert_eq!(pages.len(), 2);
    assert_eq!(world.app.selection, Selection::Menu(pages[1]));
    // M6.1254: a deleted button's set leaves the panel, as in Encore's, and the set after it is still its own
    // button's (the n-th set was taken for the n-th button).
    let top = world.ids.psd_menu;
    let names = |world: &World| -> Vec<String> {
        let menu = world.app.session.project.menu(top).unwrap();
        let named = |index: &usize| menu.buttons.get(*index).map(|button| button.name.clone());
        world
            .app
            .selected_buttons
            .iter()
            .filter_map(named)
            .collect()
    };
    let play = world
        .app
        .session
        .project
        .menu(top)
        .and_then(|menu| menu.buttons.iter().position(|button| button.name == "Play"))
        .unwrap();
    world
        .app
        .run_command_for(
            "menu.removeButtons",
            json!({ "menu": top, "buttons": [play] }),
        )
        .unwrap();
    world.app.select(Selection::Menu(top));
    let seen = texts(&mut world, Vec::new());
    let listed: Vec<&String> = seen.iter().map(|(text, _)| text).collect();
    assert!(!listed.iter().any(|text| *text == "(+) Play"), "{listed:?}");
    let next = seen
        .iter()
        .find(|(text, _)| text == "(+) Next")
        .map(|(_, rect)| rect.center())
        .unwrap();
    let _ = texts(&mut world, click(next, egui::PointerButton::Primary));
    assert_eq!(world.app.selection, Selection::Menu(top));
    assert_eq!(names(&world), ["Next"]);
    // M6.1259: a button converted to an object leaves its set a plain group, as in Encore's panel: no `(+)`, and a
    // click on it selects no button; the set after it is still its own button's.
    world.app.session.undo().unwrap();
    world
        .app
        .run_command_for(
            "menu.convertToObject",
            json!({ "menu": top, "button": play }),
        )
        .unwrap();
    world.app.select(Selection::Menu(top));
    let seen = texts(&mut world, Vec::new());
    let listed: Vec<&String> = seen.iter().map(|(text, _)| text).collect();
    assert!(!listed.iter().any(|text| *text == "(+) Play"), "{listed:?}");
    // The panel's row named Play: where the row of Next's set starts its name (other panels may say "Play" too).
    let next = seen
        .iter()
        .find(|(text, _)| text == "(+) Next")
        .map(|(_, rect)| *rect)
        .unwrap();
    let row_start = next.left();
    let object = seen
        .iter()
        .find(|(text, rect)| text == "Play" && (rect.left() - row_start).abs() < 1.0)
        .map(|(_, rect)| rect.center())
        .unwrap_or_else(|| panic!("no row named Play: {listed:?}"));
    let _ = texts(&mut world, click(object, egui::PointerButton::Primary));
    assert_eq!(world.app.selection, Selection::Menu(top));
    assert!(names(&world).is_empty(), "{:?}", names(&world));
    let _ = texts(
        &mut world,
        click(next.center(), egui::PointerButton::Primary),
    );
    assert_eq!(names(&world), ["Next"]);
    let mut world = World::new(&dir, Depth::from_env(), Pick::Menu);
    world.select(Pick::Menu);
    world.app.show_panel(crate::workspace::Panel::Layers);
    let seen = texts(&mut world, Vec::new());
    assert!(
        seen.iter().any(|(text, _)| text.starts_with("(#) ")),
        "no page row: {:?}",
        seen.iter().map(|(text, _)| text).collect::<Vec<_>>()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// M6.1261 (docs/encore-behavior.md 9.45): the eye of a PSD layer that is no button set flips it on that menu, as
/// Encore's does: the menu is drawn without it (or with a hidden one), the row's eye follows, and Undo brings it back.
/// The eye of a page's `(#)` group stays the PSD's. Before, a click on such an eye only chose the menu.
#[test]
fn the_eye_of_a_psd_layer_shows_or_hides_it_on_the_menu() {
    install_panic_note();
    let _sandbox = Sandbox::open();
    let dir = disccraft_test_support::TempDir::new("sweep-psd-eyes").unwrap();
    let none = egui::Modifiers::NONE;
    let texts = |world: &mut World, events: Vec<egui::Event>| -> Vec<(String, egui::Rect)> {
        let shown = world.pass(events, none, None, true);
        assert!(shown.is_ok(), "{:?}", shown.err());
        let shown = world.pass(Vec::new(), none, None, true);
        shown.map(|seen| seen.texts).unwrap_or_default()
    };
    let mut world = World::new(&dir, Depth::from_env(), Pick::PsdMenu);
    world.select(Pick::PsdMenu);
    world.app.show_panel(crate::workspace::Panel::Layers);
    let menu = world.ids.psd_menu;
    let path = {
        let project = &world.app.session.project;
        let asset = project
            .menu(menu)
            .and_then(|menu| menu.background.document())
            .unwrap();
        PathBuf::from(&project.assets[&asset].path)
    };
    let tree = disccraft_menu::psd_layer_tree(&path).unwrap();
    let id_of = |name: &str| tree.iter().find(|node| node.name == name).unwrap().id;
    let (decor, hidden) = (id_of("Decor").unwrap(), id_of("Hidden").unwrap());
    // The menu's pixel at (x, y): red, green, blue.
    let pixel = |world: &World, x: usize, y: usize| {
        let project = &world.app.session.project;
        let drawn = disccraft_menu::render_menu(project, project.menu(menu).unwrap()).unwrap();
        let at = (y * usize::from(drawn.width) + x) * 3;
        [drawn.rgb[at], drawn.rgb[at + 1], drawn.rgb[at + 2]]
    };
    let star = |world: &World| pixel(world, 65, 65)[0] > 200;
    let green = |world: &World| pixel(world, 650, 50)[1] > 150;
    assert!(star(&world) && !green(&world), "as the PSD has them");
    let eye = |seen: &[(String, egui::Rect)], name: &str| {
        let rect = seen
            .iter()
            .find(|(text, _)| text == name)
            .map(|(_, rect)| *rect)
            .unwrap_or_else(|| panic!("{name} not listed: {seen:?}"));
        crate::layers_panel::psd_eye_at(egui::pos2(rect.min.x, rect.center().y), 0)
    };
    let eyes = |world: &World| {
        world
            .app
            .session
            .project
            .menu(menu)
            .unwrap()
            .psd_layer_eyes
            .clone()
    };

    // Decor's eye hides it (the star leaves the menu); Hidden's shows it.
    let seen = texts(&mut world, Vec::new());
    let _ = texts(
        &mut world,
        click(eye(&seen, "Decor"), egui::PointerButton::Primary),
    );
    let menu_now = world.app.session.project.menu(menu).unwrap();
    assert_eq!(
        menu_now.psd_layer_hidden(decor),
        Some(true),
        "{:?}",
        eyes(&world)
    );
    assert!(!star(&world), "Decor hidden");
    let seen = texts(&mut world, Vec::new());
    let _ = texts(
        &mut world,
        click(eye(&seen, "Hidden"), egui::PointerButton::Primary),
    );
    assert_eq!(
        world
            .app
            .session
            .project
            .menu(menu)
            .unwrap()
            .psd_layer_hidden(hidden),
        Some(false)
    );
    assert!(green(&world), "Hidden shown");
    // Its eye again hides it as the PSD has it: nothing set for it.
    let seen = texts(&mut world, Vec::new());
    let _ = texts(
        &mut world,
        click(eye(&seen, "Hidden"), egui::PointerButton::Primary),
    );
    assert_eq!(
        world
            .app
            .session
            .project
            .menu(menu)
            .unwrap()
            .psd_layer_hidden(hidden),
        None
    );
    assert!(!green(&world));

    // The page's group's eye is the PSD's: nothing changes.
    let before = eyes(&world);
    let seen = texts(&mut world, Vec::new());
    let _ = texts(
        &mut world,
        click(eye(&seen, "(#) Episodes"), egui::PointerButton::Primary),
    );
    assert_eq!(eyes(&world), before);

    // Undo shows Hidden again, then Decor.
    world.app.session.undo().unwrap();
    assert!(green(&world));
    world.app.session.undo().unwrap();
    world.app.session.undo().unwrap();
    assert!(eyes(&world).is_empty(), "{:?}", eyes(&world));
    assert!(star(&world) && !green(&world));
}

/// M6.1277 (docs/encore-behavior.md 9.45): the eye of a PSD button set changes nothing, as Encore's (drawn darker):
/// the button is not hidden, nor chosen. A button its set's eye hid before (M10.47) stays hidden in the project, and the
/// eye shows it again, undoably.
#[test]
fn a_button_sets_eye_changes_nothing_but_shows_a_button_hidden_before() {
    install_panic_note();
    let _sandbox = Sandbox::open();
    let dir = disccraft_test_support::TempDir::new("sweep-psd-set-eye").unwrap();
    let none = egui::Modifiers::NONE;
    let texts = |world: &mut World, events: Vec<egui::Event>| -> Vec<(String, egui::Rect)> {
        let shown = world.pass(events, none, None, true);
        assert!(shown.is_ok(), "{:?}", shown.err());
        let shown = world.pass(Vec::new(), none, None, true);
        shown.map(|seen| seen.texts).unwrap_or_default()
    };
    let mut world = World::new(&dir, Depth::from_env(), Pick::PsdMenu);
    world.select(Pick::PsdMenu);
    world.app.show_panel(crate::workspace::Panel::Layers);
    let menu = world.ids.psd_menu;
    let play = world
        .app
        .session
        .project
        .menu(menu)
        .and_then(|found| {
            found
                .buttons
                .iter()
                .position(|button| button.name == "Play")
        })
        .unwrap();
    let hidden = |world: &World| world.app.session.project.menu(menu).unwrap().buttons[play].hidden;
    // Play's picture on the menu (white).
    let drawn = |world: &World| {
        let project = &world.app.session.project;
        let menu = disccraft_menu::render_menu(project, project.menu(menu).unwrap()).unwrap();
        let at = (330 * usize::from(menu.width) + 100) * 3;
        menu.rgb[at..at + 3].iter().all(|value| *value > 200)
    };
    let eye = |seen: &[(String, egui::Rect)]| {
        let rect = seen
            .iter()
            .find(|(text, _)| text == "(+) Play")
            .map(|(_, rect)| *rect)
            .unwrap_or_else(|| panic!("(+) Play not listed: {seen:?}"));
        crate::layers_panel::psd_eye_at(egui::pos2(rect.min.x, rect.center().y), 0)
    };
    assert!(drawn(&world) && !hidden(&world));
    let chosen = world.app.selected_buttons.clone();
    let seen = texts(&mut world, Vec::new());
    let _ = texts(&mut world, click(eye(&seen), egui::PointerButton::Primary));
    assert!(!hidden(&world), "the set's eye hid its button");
    assert!(drawn(&world));
    assert_eq!(world.app.selected_buttons, chosen, "the set's eye chose");

    // A project saved before M6.1277 with Play hidden by its set's eye: the eye shows it again.
    world.app.session.project.menu_mut(menu).unwrap().buttons[play].hidden = true;
    assert!(!drawn(&world));
    let seen = texts(&mut world, Vec::new());
    let _ = texts(&mut world, click(eye(&seen), egui::PointerButton::Primary));
    assert!(!hidden(&world) && drawn(&world), "not shown again");
    world.app.session.undo().unwrap();
    assert!(hidden(&world));
}

/// M6.623: the project preview's picture full screen on the first display (Encore's preview on another monitor):
/// drawn in a window of its own (inside the test's, headless), the remote's keys still the preview's; Escape brings
/// the picture back into the preview's window. Skipped on a machine with no display.
#[test]
fn the_preview_goes_full_screen_and_escape_brings_it_back() {
    install_panic_note();
    let _sandbox = Sandbox::open();
    if disccraft_platform::displays().is_empty() {
        return;
    }
    // M6.634: a folder that goes when the test ends, failed or not.
    let dir = disccraft_test_support::TempDir::new("sweep-fullscreen").unwrap();
    let mut world = World::new(&dir, Depth::from_env(), Pick::Timeline);
    world.select(Pick::Timeline);
    let none = egui::Modifiers::NONE;
    let shown = world.pass(Vec::new(), none, Some(Action::Preview), true);
    assert!(shown.is_ok(), "{:?}", shown.err());
    world
        .app
        .project_preview
        .as_mut()
        .unwrap()
        .set_fullscreen(Some(1));
    for _ in 0..3 {
        let shown = world.pass(Vec::new(), none, None, true);
        assert!(shown.is_ok(), "{:?}", shown.err());
    }
    assert!(
        world
            .app
            .project_preview
            .as_ref()
            .unwrap()
            .fullscreen()
            .is_some()
    );
    let shown = world.pass(press(egui::Key::Escape, none), none, None, true);
    assert!(shown.is_ok(), "{:?}", shown.err());
    // M6.634: a few passes, as for going full screen (one was not always enough when the machine was busy).
    let back = |world: &World| {
        world
            .app
            .project_preview
            .as_ref()
            .is_none_or(|open| open.fullscreen().is_none())
    };
    for _ in 0..5 {
        if back(&world) {
            break;
        }
        let _ = world.pass(Vec::new(), none, None, true);
    }
    assert!(
        back(&world),
        "Escape brings the picture back (or ends the preview)"
    );
}

/// M6.617: the selections of the main menu's text and picture hold through the window's passes (the sweeps of those
/// selections start from them).
#[test]
fn the_sweeps_text_and_picture_selections_hold() {
    install_panic_note();
    let _sandbox = Sandbox::open();
    let dir = std::env::temp_dir().join(format!("disccraft-sweep-{}-parts", std::process::id()));
    let none = egui::Modifiers::NONE;
    for pick in [Pick::MenuText, Pick::MenuGraphic] {
        let mut world = World::new(&dir, Depth::from_env(), pick);
        world.select(pick);
        for _ in 0..3 {
            let shown = world.pass(Vec::new(), none, None, true);
            assert!(shown.is_ok(), "{:?}", shown.err());
        }
        let menu = world.ids.menu;
        let held = match pick {
            Pick::MenuText => world.app.selected_menu_text(menu),
            _ => world.app.selected_menu_graphic(menu),
        };
        assert_eq!(held, Some(0), "{pick:?}");
        assert!(world.app.selected_buttons.is_empty(), "{pick:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// M6.1453: whether a gesture's name in a replayed history is the control's: the same, or the same but for its numbers
/// where both have a date and a time (the modified time a panel shows, "2026/12/24 09:47", is the time of the run).
/// M6.1463: or both name a folder of the sweep's own ("書き出しました: …\disccraft-sweep-36256-Menu-2\saved.cs": the
/// process's number differs from run to run, and its count of digits too).
fn same_label(shown: &str, written: &str) -> bool {
    let loose = |text: &str| {
        text.contains(':') && (text.contains('/') || text.contains("disccraft-sweep-"))
    };
    // Each run of digits as one "0".
    let numbers = |text: &str| {
        let mut out = String::new();
        let mut digits = false;
        for c in text.chars() {
            if !(digits && c.is_ascii_digit()) {
                out.push(if c.is_ascii_digit() { '0' } else { c });
            }
            digits = c.is_ascii_digit();
        }
        out
    };
    shown == written || (loose(shown) && loose(written) && numbers(shown) == numbers(written))
}

#[test]
fn a_replay_passes_over_the_numbers_of_the_run() {
    assert!(same_label("2026/12/24 11:45", "2026/12/24 09:47"));
    let saved = |folder: &str, file: &str| format!("書き出しました: C:\\t\\{folder}\\{file}");
    assert!(same_label(
        &saved("disccraft-sweep-1234-Menu-2", "saved.cs"),
        &saved("disccraft-sweep-36256-Menu-2", "saved.cs")
    ));
    assert!(!same_label(
        &saved("disccraft-sweep-1234-Menu-2", "saved.cs"),
        &saved("disccraft-sweep-1234-Menu-2", "other.cs")
    ));
    assert!(!same_label("Button 1", "Button 2"));
}

/// M6.1611: a sweep of its own, for the checks of the round trip ([`Sweep::round_trip_found`]) in a test.
fn round_trip_sweep(dir: &Path) -> Sweep {
    Sweep {
        name: "round trip".to_owned(),
        history: Vec::new(),
        settings: None,
        depth: Depth::from_env(),
        dir: dir.to_path_buf(),
        clicked: HashSet::new(),
        report: Report::default(),
        clock: Clock::start(Duration::from_secs(3600)),
        round_trip: RoundTrip::default(),
        later: HashSet::new(),
    }
}

/// M6.1611: presses of the arrow keys one after another (Shift too) with a button chosen in the Menu Viewer go into the
/// step the first made (M6.1505, as Encore's one Ctrl+Z takes them back): the check of the round trip takes them for
/// that, and checks that one Undo brings back the project before the first press and one Redo what the press made (it
/// said "no step" from the second press on: the deep sweep's MenuGraphic, actions 2 of 2). And it does check: a project
/// before that step other than the one the undo brings back is found.
#[test]
fn presses_of_the_arrow_keys_that_go_into_the_last_step_are_checked_by_its_undo() {
    use egui::{Key, Modifiers};
    install_panic_note();
    let _sandbox = Sandbox::open();
    // (A folder that goes when the test ends, failed or not.)
    let dir = disccraft_test_support::TempDir::new("sweep-joined").unwrap();
    let mut world = World::new(&dir, Depth::from_env(), Pick::Menu);
    world.select(Pick::Menu);
    let mut sweep = round_trip_sweep(&dir);
    for _ in 0..2 {
        world
            .pass(Vec::new(), Modifiers::NONE, None, false)
            .unwrap();
    }
    let menu = world.ids.menu;
    let place = |world: &World| {
        let rect = world.app.session.project.menu(menu).unwrap().buttons[0].rect;
        (rect.x, rect.y)
    };
    let start = place(&world);
    let steps = world.app.session.undo_depth();
    let presses = [
        (Key::ArrowRight, Modifiers::NONE),
        (Key::ArrowRight, Modifiers::NONE),
        (Key::ArrowDown, Modifiers::SHIFT),
        (Key::ArrowLeft, Modifiers::SHIFT),
    ];
    for (key, modifiers) in presses {
        let before = sweep.round_trip_start(&world);
        world
            .pass(press(key, modifiers), modifiers, None, false)
            .unwrap();
        let found = sweep.round_trip_found(&mut world, before);
        assert!(found.is_empty(), "{key:?} {modifiers:?}: {found:?}");
    }
    assert_eq!(place(&world), (start.0 - 8, start.1 + 10));
    assert_eq!(world.app.session.undo_depth(), steps + 1, "one step");
    assert_eq!(world.app.nudges.joined, 3);
    let checks = &sweep.round_trip;
    assert_eq!((checks.checked, checks.passed_over), (4, 0));
    // (The check took the step back and did it again.)
    assert_eq!(world.app.session.redo_depth(), 0);

    // Another project before the step than the one its undo brings back.
    let step = sweep.round_trip.step.as_mut().unwrap();
    step.project.menus.get_mut(&menu).unwrap().name.push('!');
    let before = sweep.round_trip_start(&world);
    world
        .pass(
            press(Key::ArrowUp, Modifiers::NONE),
            Modifiers::NONE,
            None,
            false,
        )
        .unwrap();
    let found = sweep.round_trip_found(&mut world, before);
    assert_eq!(
        found.iter().map(|(check, _)| *check).collect::<Vec<_>>(),
        ["undo"],
        "{found:?}"
    );
    world.app.undo();
    assert_eq!(place(&world), start, "one undo takes all the presses back");
}

/// M6.1611: what makes no undo step of its own is still found by the check of the round trip: a change after a press of
/// the arrow keys that made none (`no step`), and a press that went into a step no arrow press made (`joined`: until
/// M6.1612 a press that moved nothing made the next one go into the step another edit had made).
#[test]
fn a_change_without_a_step_of_its_own_is_still_found() {
    use egui::{Key, Modifiers};
    install_panic_note();
    let _sandbox = Sandbox::open();
    // (A folder that goes when the test ends, failed or not.)
    let dir = disccraft_test_support::TempDir::new("sweep-stepless").unwrap();
    let mut world = World::new(&dir, Depth::from_env(), Pick::Menu);
    world.select(Pick::Menu);
    let mut sweep = round_trip_sweep(&dir);
    for _ in 0..2 {
        world
            .pass(Vec::new(), Modifiers::NONE, None, false)
            .unwrap();
    }
    let menu = world.ids.menu;
    let checks = |found: &[(&'static str, String)]| -> Vec<&'static str> {
        found.iter().map(|(check, _)| *check).collect()
    };
    let before = sweep.round_trip_start(&world);
    world
        .pass(
            press(Key::ArrowRight, Modifiers::NONE),
            Modifiers::NONE,
            None,
            false,
        )
        .unwrap();
    let found = sweep.round_trip_found(&mut world, before);
    assert_eq!(
        world.app.nudges.stepped.map(|(_, made)| made),
        Some(world.app.session.steps_made())
    );
    assert!(found.is_empty(), "{found:?}");

    // The project changed as an edit changes it, with no step.
    let before = sweep.round_trip_start(&world);
    let session = &mut world.app.session;
    session.project.menus.get_mut(&menu).unwrap().name.push('!');
    session.revision += 1;
    let found = sweep.round_trip_found(&mut world, before);
    assert_eq!(checks(&found), ["no step"], "{found:?}");

    // A step another edit made, and a press that went into it.
    let before = sweep.round_trip_start(&world);
    let _ = world
        .app
        .run_command_for("timeline.create", json!({ "name": "Made" }))
        .unwrap();
    let found = sweep.round_trip_found(&mut world, before);
    assert!(found.is_empty(), "{found:?}");
    let before = sweep.round_trip_start(&world);
    let steps = world.app.session.undo_depth();
    world.app.session.begin_undo_group();
    world.app.session.join_last_step();
    world.app.nudges.joined += 1;
    let _ = world
        .app
        .run_command_for("timeline.create", json!({ "name": "Joined" }))
        .unwrap();
    world.app.session.end_undo_group();
    assert_eq!(world.app.session.undo_depth(), steps, "into the last step");
    let found = sweep.round_trip_found(&mut world, before);
    assert_eq!(checks(&found), ["joined"], "{found:?}");
}

/// M6.609: replays a window's history the sweep wrote with a problem (`DISCCRAFT_SWEEP_REPLAY=<file>`: the selection,
/// the action or "(nothing run)", then a gesture's name a line (M6.1473: and its control's key, [`KEY_MARK`]), or
/// M6.1473 the Escapes it pressed between them ([`ESCAPED_TWICE`]); `DISCCRAFT_SWEEP=deep` when the sweep was deep, and its `DISCCRAFT_SWEEP_SEED`), and
/// prints how long each gesture's passes took: to see the problem again in a window of its own. Does nothing without
/// the variable.
#[test]
fn ui_sweep_replay() {
    let Some(file) = std::env::var_os("DISCCRAFT_SWEEP_REPLAY") else {
        return;
    };
    install_panic_note();
    let _sandbox = Sandbox::open();
    let text = std::fs::read_to_string(&file).unwrap();
    let mut lines = text.lines();
    let pick_name = lines.next().unwrap_or_default();
    let pick = PICKS
        .into_iter()
        .find(|pick| format!("{pick:?}") == pick_name)
        .unwrap_or_else(|| panic!("no selection {pick_name:?}"));
    let action_name = lines.next().unwrap_or_default();
    let action = Action::ALL
        .into_iter()
        .find(|action| format!("{action:?}") == action_name);
    let depth = Depth::from_env();
    // (M6.1473: named as the sweep's, as what the window says of its files is compared: it said "replay".)
    let dir = std::env::temp_dir().join(format!(
        "disccraft-sweep-{}-{pick_name}-0",
        std::process::id()
    ));
    let mut sweep = Sweep {
        name: "replay".to_owned(),
        history: Vec::new(),
        settings: None,
        depth,
        dir: dir.clone(),
        clicked: HashSet::new(),
        report: Report::default(),
        clock: Clock::start(Duration::from_secs(3600)),
        round_trip: RoundTrip::default(),
        later: HashSet::new(),
    };
    if let Some(to) = settings_file()
        && let Ok(settings) = std::fs::read(Path::new(&file).with_extension("toml"))
    {
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::write(&to, settings).unwrap();
    }
    let mut world = World::new(&dir, depth, pick);
    world.select(pick);
    let mut path = vec![pick_name.to_owned(), action_name.to_owned()];
    let none = egui::Modifiers::NONE;
    // (M6.1473: with `DISCCRAFT_SWEEP_ROUNDTRIP`, its undos and redos too, as the sweep did them.)
    let project_before = sweep.round_trip_before(&world);
    let mut seen = sweep.pass(&mut world, Vec::new(), none, action, &path, true);
    for _ in 0..2 {
        seen = sweep.pass(&mut world, Vec::new(), none, None, &path, true);
    }
    sweep.check_round_trip(&mut world, project_before, &path);
    for (step, line) in lines.enumerate() {
        let Some(mut shown) = seen.take() else {
            println!("the window stopped (a panic) before step {step}");
            break;
        };
        // M6.1473: the control's key after its name (none in a history written before).
        let (label, key) = line
            .split_once(KEY_MARK)
            .map_or((line, None), |(label, key)| (label, Some(key)));
        // M6.1473: the Escapes the sweep pressed between gestures.
        if label == ESCAPED_TWICE {
            for _ in 0..2 {
                let _ = sweep.pass(
                    &mut world,
                    press(egui::Key::Escape, none),
                    none,
                    None,
                    &path,
                    false,
                );
            }
            seen = sweep.pass(&mut world, Vec::new(), none, None, &path, true);
            continue;
        }
        if label == ESCAPED {
            seen = sweep.pass(
                &mut world,
                press(egui::Key::Escape, none),
                none,
                None,
                &path,
                true,
            );
            continue;
        }
        let find = |shown: &Seen| {
            shown
                .controls
                .iter()
                .find(|control| match key {
                    Some(key) => same_label(&control.key, key),
                    None => same_label(&control.label, label),
                })
                .cloned()
        };
        let mut control = find(&shown);
        if control.is_none() {
            world.more(&mut shown, &HashSet::new());
            control = find(&shown);
        }
        let Some(control) = control else {
            println!("step {step}: {label:?} is not in the window, which shows:");
            for control in &shown.controls {
                println!("    {}", control.label);
            }
            break;
        };
        path.push(label.to_owned());
        let started = Instant::now();
        let made_before = world.app.session.steps_made();
        let project_before = sweep.round_trip_before(&world);
        seen = sweep.perform(&mut world, &control, &mut path);
        let took = started.elapsed().as_secs_f64();
        if took > 0.5 {
            println!("step {step}: {took:.2} s  {label}");
        }
        // M6.1453: the undo steps a gesture added, when more than one (as `DISCCRAFT_SWEEP_UNDO` notes them).
        let added = steps_added(&world.app.session, made_before);
        if added.len() > 1 {
            println!(
                "step {step}: {} undo steps  {label}: {}",
                added.len(),
                added.join(" + ")
            );
        }
        sweep.check_round_trip(&mut world, project_before, &path);
    }
    let _ = std::fs::remove_dir_all(&dir);
    for (what, path) in &sweep.report.problems {
        println!("- {what}\n    {path}");
    }
}

/// M6.610: the preview plays what the main menu's buttons link to: the video that can be read (a title) and the
/// slideshow. (The sweep reached the preview's playback only by chance: Enter goes to the preview only when nothing
/// has the keyboard's focus.)
#[test]
fn the_preview_plays_a_title_and_a_slideshow() {
    install_panic_note();
    let _sandbox = Sandbox::open();
    let dir = std::env::temp_dir().join(format!("disccraft-sweep-{}-plays", std::process::id()));
    let mut world = World::new(&dir, Depth::from_env(), Pick::Timeline);
    let none = egui::Modifiers::NONE;
    for button in [world.ids.bars_button, world.ids.photos_button] {
        world
            .app
            .open_project_preview(json!({ "menu": 1, "button": button }));
        assert!(world.app.project_preview.is_some(), "{}", world.app.status);
        for _ in 0..2 {
            let shown = world.pass(Vec::new(), none, None, true);
            assert!(shown.is_ok(), "{:?}", shown.err());
        }
        world.app.send_remote(crate::monitor::RemoteKey::Enter);
        for _ in 0..8 {
            let shown = world.pass(Vec::new(), none, None, true);
            assert!(shown.is_ok(), "{:?}", shown.err());
        }
        assert!(
            world.app.preview.title.is_some(),
            "button {button}: {:?}",
            world.app.preview.label
        );
        assert!(world.app.preview_playback.is_some(), "button {button}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// M6.1176: what [`unnamed_widgets`] finds: a picture or a symbol that is pressed, or has a tip, and has no name; not a
/// button with words, with a name, plain text, or what lies under a window. M6.1181: and a row that does not say what it
/// is, also one with words on it, and anything of any size that takes a press and the keyboard and says nothing of what
/// it is (the window over the last one); not a row that does, nor a scroll bar.
#[test]
fn a_picture_button_without_a_name_is_found() {
    use crate::accessible::{Accessible as _, Item};
    use crate::widgets::{CraftTips as _, CraftWidgets as _};
    let ctx = egui::Context::default();
    crate::framework::install_headless(&ctx);
    ctx.enable_accesskit();
    let mut found = Vec::new();
    for _ in 0..2 {
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let mut picture = |sense| ui.allocate_exact_size(egui::vec2(20.0, 20.0), sense).1;
            let _ = picture(egui::Sense::click());
            let _ = picture(egui::Sense::hover()).tip("It cannot be pressed now");
            let _ = picture(egui::Sense::click_and_drag());
            let _ = picture(egui::Sense::hover());
            let _ = ui.push_button("▲");
            let _ = ui.push_button("OK");
            let _ = ui.push_button("右");
            let _ = ui.add(egui::Label::new("▸").sense(egui::Sense::click()));
            let _ = ui.add(egui::Label::new("Name").sense(egui::Sense::click()));
            let _ = ui.add(egui::Label::new("--").selectable(true));
            let mut row = |text: &str| {
                let size = egui::vec2(300.0, 20.0);
                let (rect, row) = ui.allocate_exact_size(size, egui::Sense::click());
                let font = egui::FontId::proportional(12.0);
                let center = egui::Align2::CENTER_CENTER;
                let white = egui::Color32::WHITE;
                let _ = ui.painter().text(rect.center(), center, text, font, white);
                row
            };
            let _ = row("A row that says nothing");
            let _ = row("A row that has no name").item(|| Item::entry("", "", false));
            let _ = row("Film").item(|| Item::entry("Film", "Timeline", true));
            let _ = row("").item(Item::scroll_bar);
            let under = ui.allocate_exact_size(egui::vec2(30.0, 30.0), egui::Sense::click());
            let _ = egui::Area::new(egui::Id::unique("over it"))
                .fixed_pos(under.0.min - egui::vec2(20.0, 20.0))
                .show(ui.ctx(), |ui| {
                    let size = egui::vec2(120.0, 120.0);
                    ui.allocate_exact_size(size, egui::Sense::click_and_drag())
                });
        });
        output.textures_delta.clear();
        let mut texts = Vec::new();
        for clipped in &output.shapes {
            shape_texts(&clipped.shape, clipped.clip_rect, &mut texts);
        }
        if let Some(update) = output.platform_output.accesskit_update.take() {
            found = unnamed_widgets(&ctx, &update.nodes, &texts);
        }
    }
    let of = |part: &str| {
        let has = |button: &&Unnamed| button.what.contains(part);
        found.iter().filter(has).count()
    };
    // (What is dragged too.)
    assert_eq!(of("20 x 20, name \"\", tip \"\""), 2, "{found:?}");
    assert_eq!(of("It cannot be pressed now"), 1, "{found:?}");
    assert_eq!(of("name \"▲\""), 1, "{found:?}");
    assert_eq!(of("name \"▸\""), 1, "{found:?}");
    assert_eq!(of("Unknown, 300 x 20"), 1, "{found:?}");
    assert_eq!(of("ListItem, 300 x 20"), 1, "{found:?}");
    assert_eq!(of("Unknown, 120 x 120"), 1, "{found:?}");
    assert_eq!(found.len(), 8, "{found:?}");
}

/// M6.1186: what [`rows_without_keys`] finds: a row that says what it is and takes the keyboard, whose list's keys
/// do not go to it; not one whose list's do.
#[test]
fn a_row_the_keys_pass_over_is_found() {
    use crate::accessible::{Accessible as _, Item};
    let ctx = egui::Context::default();
    crate::framework::install_headless(&ctx);
    ctx.enable_accesskit();
    let mut found = Vec::new();
    for _ in 0..2 {
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let mut keys = crate::list_keys::Rows::new("a list with keys");
            for name in ["Film", "Song"] {
                let size = egui::vec2(300.0, 20.0);
                let (_, row) = ui.allocate_exact_size(size, egui::Sense::click());
                let row = row.item(|| Item::entry(name, "Timeline", false));
                if name == "Film" {
                    keys.row(ui, &row, false);
                }
            }
            let _ = keys.pressed(ui.ctx(), false);
        });
        output.textures_delta.clear();
        if let Some(update) = output.platform_output.accesskit_update.take() {
            found = rows_without_keys(&ctx, &update.nodes);
        }
    }
    let names: Vec<&str> = found.iter().map(|row| row.what.as_str()).collect();
    assert_eq!(names.len(), 1, "{names:?}");
    assert!(
        names[0].contains("ListItem, name \"Song, Timeline\""),
        "{names:?}"
    );
}
