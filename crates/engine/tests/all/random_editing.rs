//! Long random editing sessions: projects of several kinds are edited with every command that changes a project, with
//! parameters a careful user sends (ids that exist, times inside the clips, names and colours; now and then a value at
//! the edge or past it), and what must hold of any project is checked as they go:
//!
//! - nothing in the project points at something that is not there (`audit`);
//! - a command that fails leaves the project and the undo steps as they were, one that changes nothing makes no step;
//! - undo gives back each state there was, redo each state there was after it;
//! - a project saved and opened is the same project, and saved again the same file;
//! - a copy of an item is the item, but for its name, its number and its links to itself.
//!
//! `DISCCRAFT_EDIT_SEEDS` sets how many sessions are run, `DISCCRAFT_EDIT_FIRST` the first one's number,
//! `DISCCRAFT_EDIT_STEPS` how many commands each has; `DISCCRAFT_EDIT_TRACE=1` prints every command.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use disccraft_engine::{CommandSpec, Session, commands};
use disccraft_project::{
    AssetId, AssetKind, Button, ButtonKind, GraphicKind, Link, MenuGraphic, Project,
};
use disccraft_test_support::TempDir;
use serde_json::{Value, json};

use crate::editing;
use editing::audit::audit;
use editing::params::{Dice, parameters};

/// Commands not run here: those that change no project or leave the one being edited are not edits; a disc to import
/// from, a FilmCraft project, an image script and an EffectCraft project are not among the files.
const LEFT_OUT: [&str; 9] = [
    // The window fixes it once the project is made, as Encore does.
    "disc.setStandard",
    "timeline.importBluray",
    "timeline.addBluraySubtitle",
    "menu.importBluray",
    "timeline.importFilmCraftMarkers",
    "subtitle.importImageScript",
    "asset.setComposition",
    "flowchart.link",
    "asset.setPath",
];

fn number(variable: &str, usual: u64) -> u64 {
    std::env::var(variable)
        .ok()
        .and_then(|text| text.parse().ok())
        .unwrap_or(usual)
}

/// What an editing session has done.
struct Editing<'a> {
    session: Session,
    dice: Dice,
    files: &'a [PathBuf],
    /// The states the undo steps go back to, oldest first.
    past: Vec<Project>,
    /// The states the redo steps bring, farthest first.
    future: Vec<Project>,
    log: Vec<String>,
    /// How often each command worked, and how often it was refused, with the last reason.
    counts: &'a mut BTreeMap<&'static str, (u32, u32, String)>,
}

impl Editing<'_> {
    /// Runs a command and checks what holds after any command.
    fn run(&mut self, spec: &CommandSpec, params: &Value) -> Result<Option<Value>, String> {
        let before = self.session.project.clone();
        let steps = (self.session.undo_depth(), self.session.redo_depth());
        if std::env::var_os("DISCCRAFT_EDIT_TRACE").is_some() {
            eprintln!("{} {params}", spec.id);
        }
        let result = self.session.execute(spec.id, params);
        self.log.push(format!(
            "{} {params}{}",
            spec.id,
            result
                .as_ref()
                .err()
                .map_or(String::new(), |error| format!("   ! {error}"))
        ));
        let count = self.counts.entry(spec.id).or_default();
        let now = (self.session.undo_depth(), self.session.redo_depth());
        let changed = self.session.project != before;
        match &result {
            Ok(_) => count.0 += 1,
            Err(error) => {
                count.1 += 1;
                count.2.clone_from(error);
                if changed || now != steps {
                    return Err(format!(
                        "{} failed and left something changed: {error}",
                        spec.id
                    ));
                }
            }
        }
        if changed {
            self.past.push(before);
            self.future.clear();
            if self.past.len() > disccraft_engine::UNDO_LIMIT {
                let _ = self.past.remove(0);
            }
        }
        let expected = (self.past.len(), self.future.len());
        if now != expected {
            return Err(format!(
                "{}: {now:?} undo and redo steps, not {expected:?}",
                spec.id
            ));
        }
        if changed {
            let wrong = audit(&mut self.session);
            if !wrong.is_empty() {
                return Err(wrong.join("\n"));
            }
        }
        Ok(result.ok())
    }

    /// Puts something of everything into the items there are.
    fn fill(&mut self) -> Result<(), String> {
        for id in [
            "timeline.addAudioTrack",
            "timeline.addAudioClip",
            "timeline.addSubtitleTrack",
            "timeline.addChapter",
            "timeline.addChapter",
            "timeline.appendVideo",
            "timeline.addChapter",
            "chapterplaylist.create",
            "chapterplaylist.addChapter",
            "playlist.addItem",
            "menu.addButton",
            "menu.addButton",
            "menu.addButton",
            "menu.addText",
            "menu.addImage",
            "menu.addShape",
            "slideshow.addSlide",
            "slideshow.addSlide",
            "slideshow.addAudioClip",
            "project.createFolder",
            "menu.import",
            "library.newMenu",
        ] {
            let spec = commands().iter().find(|spec| spec.id == id).unwrap();
            if let Some(params) = parameters(spec, &mut self.session, self.files, &mut self.dice) {
                let _ = self.run(spec, &params)?;
            }
        }
        Ok(())
    }

    fn undo(&mut self) -> Result<(), String> {
        let Some(state) = self.past.pop() else {
            return Ok(());
        };
        self.log.push("undo".to_owned());
        self.future.push(self.session.project.clone());
        self.session.undo()?;
        same(&self.session.project, &state).map_err(|error| format!("undo: {error}"))
    }

    fn redo(&mut self) -> Result<(), String> {
        let Some(state) = self.future.pop() else {
            return Ok(());
        };
        self.log.push("redo".to_owned());
        self.past.push(self.session.project.clone());
        self.session.redo()?;
        same(&self.session.project, &state).map_err(|error| format!("redo: {error}"))
    }

    /// A random command, or a step back or forward.
    fn step(&mut self, all: &[&'static CommandSpec]) -> Result<(), String> {
        match self.dice.below(24) {
            0 => {
                for _ in 0..=self.dice.below(4) {
                    self.undo()?;
                }
                return Ok(());
            }
            1 => {
                for _ in 0..=self.dice.below(4) {
                    self.redo()?;
                }
                return Ok(());
            }
            _ => {}
        }
        let found = (0..8).find_map(|_| {
            let spec = all[self.dice.below(all.len())];
            parameters(spec, &mut self.session, self.files, &mut self.dice)
                .map(|params| (spec, params))
        });
        let Some((spec, params)) = found else {
            return Ok(());
        };
        // What removes or replaces whole items comes less often, so that the project grows.
        if matches!(
            spec.id,
            "project.remove"
                | "menu.replace"
                | "menu.removeButtons"
                | "timeline.removeVideo"
                | "timeline.clearClips"
                | "timeline.rippleDeleteClips"
        ) && self.dice.below(3) > 0
        {
            return Ok(());
        }
        let before = self.session.project.clone();
        let answer = self.run(spec, &params)?;
        if let Some(answer) = answer
            && spec.id == "project.duplicate"
        {
            copied(&before, &self.session.project, &params, &answer)?;
        }
        Ok(())
    }
}

/// Whether two projects are the same, as values and as they are saved.
fn same(found: &Project, expected: &Project) -> Result<(), String> {
    let text = |project: &Project| disccraft_project::to_json(project).unwrap();
    let (found_text, expected_text) = (text(found), text(expected));
    if let Some((line, (found, expected))) = found_text
        .lines()
        .zip(expected_text.lines())
        .enumerate()
        .find(|(_, (found, expected))| found != expected)
    {
        return Err(format!(
            "line {}: {} instead of {}",
            line + 1,
            found.trim(),
            expected.trim()
        ));
    }
    if found_text.len() != expected_text.len() || found != expected {
        return Err("another project".to_owned());
    }
    Ok(())
}

/// Checks a copy of an item: the same but for its name, its number and the links it had to itself.
fn copied(before: &Project, after: &Project, params: &Value, answer: &Value) -> Result<(), String> {
    let (from, to) = (
        params["id"].as_u64().unwrap(),
        answer["id"].as_u64().unwrap(),
    );
    let kind = params["kind"].as_str().unwrap();
    let place = |project: &Project, id: u64| -> Value {
        let value = serde_json::to_value(project).unwrap();
        let list = match kind {
            "chapterPlaylist" => "chapterPlaylists",
            "timeline" => "timelines",
            "slideshow" => "slideshows",
            "playlist" => "playlists",
            _ => "menus",
        };
        value["project"]
            .get(list)
            .or_else(|| value.get(list))
            .and_then(|list| list.get(id.to_string()))
            .cloned()
            .unwrap_or(Value::Null)
    };
    let pages = |project: &Project, id: u64| -> Vec<u64> {
        if kind == "menu" {
            project
                .menu_pages(disccraft_project::MenuId(id))
                .iter()
                .map(|page| page.0)
                .collect()
        } else {
            vec![id]
        }
    };
    let (originals, copies) = (pages(before, from), pages(after, to));
    if originals.len() != copies.len() {
        return Err(format!(
            "a copy of {} pages has {}",
            originals.len(),
            copies.len()
        ));
    }
    let twins: BTreeMap<u64, u64> = originals
        .iter()
        .copied()
        .zip(copies.iter().copied())
        .collect();
    for (original, copy) in &twins {
        let mut expected = place(before, *original);
        let found = place(after, *copy);
        expected["id"] = json!(copy);
        expected["name"] = found["name"].clone();
        renumber(&mut expected, kind, &twins);
        if let Some(page) = expected.get("pageOf").and_then(Value::as_u64)
            && let Some(twin) = twins.get(&page)
        {
            expected["pageOf"] = json!(twin);
        }
        if expected != found {
            return Err(format!(
                "the copy of {kind} {original} is another: {found}\nnot {expected}"
            ));
        }
        if place(before, *original) != place(after, *original) {
            return Err(format!("{kind} {original} changed with its copy"));
        }
    }
    Ok(())
}

/// Every `{ "<key>": id }` link in `value` whose id has a twin goes to the twin.
fn renumber(value: &mut Value, key: &str, twins: &BTreeMap<u64, u64>) {
    match value {
        Value::Object(fields) => {
            for (name, inner) in fields.iter_mut() {
                if name == key
                    && let Some(twin) = inner.as_u64().and_then(|id| twins.get(&id))
                {
                    *inner = json!(twin);
                } else {
                    renumber(inner, key, twins);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|item| renumber(item, key, twins)),
        _ => {}
    }
}

/// The project saved and opened, and opened again once its folder, with its files, is somewhere else.
fn saved_and_opened(session: &mut Session, dir: &Path) -> Result<(), String> {
    let path = dir.join("project.dcproj");
    let again = dir.join("again.dcproj");
    session.save(Some(&path))?;
    let mut opened = Session::open(&path)?;
    opened.project.words = session.project.words;
    same(&opened.project, &session.project).map_err(|error| format!("opened: {error}"))?;
    disccraft_project::save(&opened.project, &again).map_err(|error| error.to_string())?;
    if std::fs::read(&path).unwrap() != std::fs::read(&again).unwrap() {
        return Err("the opened project is saved as another file".to_owned());
    }
    // (A folder with open files cannot be renamed on Windows: the project is given a folder that is gone instead.)
    let there = |dir: &Path| {
        let text = serde_json::to_string(dir).unwrap();
        text.trim_matches('"').to_owned()
    };
    let text = std::fs::read_to_string(&path).unwrap();
    let away = dir.with_file_name("away");
    // The files the project keeps beside it (M6.886: a pasted layer's picture, M6.1498) go with its folder.
    for kind in ["menus", "subtitles"] {
        let Ok(entries) = std::fs::read_dir(dir.join(format!("project.{kind}"))) else {
            continue;
        };
        let there = away.join(format!("project.{kind}"));
        std::fs::create_dir_all(&there).unwrap();
        for entry in entries.flatten().filter(|entry| entry.path().is_file()) {
            let _ = std::fs::copy(entry.path(), there.join(entry.file_name())).unwrap();
        }
    }
    let path = away.join("project.dcproj");
    let gone = there(&dir.with_file_name("gone"));
    std::fs::write(&path, text.replace(&there(dir), &gone)).unwrap();
    let found = Session::open(&path)?;
    let found = disccraft_project::to_json(&found.project).unwrap();
    let expected = disccraft_project::to_json(&opened.project).unwrap();
    let expected = expected.replace(&there(dir), &there(&away));
    for (found, expected) in found.lines().zip(expected.lines()) {
        if found != expected {
            return Err(format!(
                "moved: {} instead of {}",
                found.trim(),
                expected.trim()
            ));
        }
    }
    Ok(())
}

/// The commands the sessions pick from.
fn editable() -> Vec<&'static CommandSpec> {
    commands()
        .iter()
        .filter(|spec| spec.journal && !LEFT_OUT.contains(&spec.id))
        .collect()
}

/// A session: a new project with the files of folder `dir`, edited `steps` times.
fn edit(
    seed: u64,
    (dir, files): (&Path, &[PathBuf]),
    steps: u64,
    counts: &mut BTreeMap<&'static str, (u32, u32, String)>,
) -> Result<(), String> {
    let all = editable();
    let dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut editing = Editing {
        session: Session::new(),
        dice,
        files,
        past: Vec::new(),
        future: Vec::new(),
        log: Vec::new(),
        counts,
    };
    let kind = if seed.is_multiple_of(2) {
        "bluRay"
    } else {
        "dvd"
    };
    let _ = editing
        .session
        .execute("file.new", &json!({ "kind": kind, "standard": "ntsc" }))
        .unwrap();
    let find = |id: &str| commands().iter().find(|spec| spec.id == id).unwrap();
    let mut made = || -> Result<(), String> {
        for file in files {
            if file
                .extension()
                .is_some_and(|end| end != "psd" && end != "json")
            {
                let _ = editing.run(find("asset.import"), &json!({ "path": file }))?;
            }
        }
        // Something to edit from the start: a third of the sessions have it all, the others what comes.
        for round in 0..2 {
            let video = editing
                .session
                .project
                .assets
                .values()
                .find(|asset| asset.kind == disccraft_project::AssetKind::Video)
                .map(|asset| asset.id.0);
            let _ = editing.run(find("timeline.create"), &json!({ "asset": video }))?;
            let _ = editing.run(find("menu.create"), &json!({}))?;
            let _ = editing.run(find("slideshow.create"), &json!({}))?;
            let _ = editing.run(find("playlist.create"), &json!({}))?;
            if seed % 3 == round {
                editing.fill()?;
            }
        }
        for _ in 0..steps {
            editing.step(&all)?;
        }
        // All the way back, and all the way to the end again.
        while !editing.future.is_empty() {
            editing.redo()?;
        }
        let end = editing.session.project.clone();
        while !editing.past.is_empty() {
            editing.undo()?;
        }
        if editing.session.can_undo() {
            return Err("there is more to undo".to_owned());
        }
        while !editing.future.is_empty() {
            editing.redo()?;
        }
        same(&editing.session.project, &end)?;
        saved_and_opened(&mut editing.session, dir)
    };
    made().map_err(|error| {
        let log = &editing.log;
        format!(
            "{error}\nafter:\n  {}",
            log[log.len().saturating_sub(14)..].join("\n  ")
        )
    })
}

#[test]
fn projects_stay_whole_through_long_random_editing() {
    let dir = TempDir::new("random-editing").unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir(&home).unwrap();
    let files = editing::files::write(&home);
    let away = dir.path().join("away");
    std::fs::create_dir(&away).unwrap();
    for file in &files {
        let _ = std::fs::copy(file, away.join(file.file_name().unwrap())).unwrap();
    }
    let (first, count, steps) = (
        number("DISCCRAFT_EDIT_FIRST", 1),
        number("DISCCRAFT_EDIT_SEEDS", 12),
        number("DISCCRAFT_EDIT_STEPS", 120),
    );
    let mut counts = BTreeMap::new();
    let mut failed: BTreeMap<String, Vec<u64>> = BTreeMap::new();
    for seed in first..first + count {
        if let Err(error) = edit(seed, (&home, &files), steps, &mut counts) {
            let key = error.lines().next().unwrap_or_default().to_owned();
            let seeds = failed.entry(key).or_default();
            if seeds.is_empty() {
                eprintln!("session {seed}: {error}\n");
            }
            seeds.push(seed);
        }
    }
    if std::env::var_os("DISCCRAFT_EDIT_COUNTS").is_some() {
        for (id, (worked, refused, reason)) in &counts {
            eprintln!("{id}: {worked} worked, {refused} refused ({reason})");
        }
    }
    for (error, seeds) in &failed {
        eprintln!(
            "{}x {error}  {:?}",
            seeds.len(),
            &seeds[..seeds.len().min(6)]
        );
    }
    assert!(failed.is_empty(), "{} kinds of failure", failed.len());
}

/// The project file as it would be saved now, byte for byte.
fn saved(session: &Session, dir: &Path) -> Vec<u8> {
    let path = dir.join("undo.dcproj");
    disccraft_project::save(&session.project, &path).unwrap();
    std::fs::read(path).unwrap()
}

/// The parameters of the commands the sessions leave out.
fn own_parameters(id: &str, project: &Project, home: &Path) -> Option<Value> {
    Some(match id {
        "disc.setStandard" => json!({ "standard": "pal" }),
        "asset.setPath" => json!({ "asset": 1, "path": home.join("short.m2v") }),
        "asset.setComposition" => json!({ "asset": 1, "composition": "Main" }),
        "subtitle.importImageScript" => {
            let script = home.join("script.txt");
            let lines = "Display_Area (0 0 720 480)\n1 00;00;01;00 00;00;02;00 wide.png\n";
            std::fs::write(&script, lines).unwrap();
            json!({ "path": script })
        }
        "menu.setLabelFont" => {
            json!({ "menu": project.menus.keys().next()?.0, "font": "Another Font" })
        }
        // M6.1331: a layer of a button set of a PSD menu's document, moved (or stretched) from its own box; the dice seldom
        // pick a menu made from a PSD for these.
        "menu.movePsdLayers" | "menu.scalePsdLayers" => {
            let (menu, layer) = project.menus.values().find_map(|menu| {
                let asset = project.assets.get(&menu.background.document()?)?;
                let boxes =
                    disccraft_photo::psd_layer_boxes(Path::new(&asset.path), &[], &[]).ok()?;
                let layer = boxes.into_iter().find(|found| found.set.is_some())?;
                Some((menu.id.0, layer))
            })?;
            let [x, y, w, h] = layer.own;
            let (w, h) = if id == "menu.scalePsdLayers" {
                (w * 3 / 2, h * 2)
            } else {
                (w, h)
            };
            json!({ "menu": menu, "layers": [{ "layer": layer.id, "x": x + 12, "y": y + 8, "width": w, "height": h }] })
        }
        // M6.1498: Edit ▸ Paste of what the Direct Selection tool chose together on a menu made from a PSD with
        // buttons: a text and a graphic of each kind ([`prepare`] adds texts and shapes; the random steps images) and a
        // layer of the PSD in a button set and one in none, each pasted as a PNG among the menu files.
        "menu.pasteObjects" => {
            let (menu, boxes) = project.menus.values().find_map(|menu| {
                let asset = project.assets.get(&menu.background.document()?)?;
                let boxes =
                    disccraft_photo::psd_layer_boxes(Path::new(&asset.path), &[], &[]).ok()?;
                (!menu.buttons.is_empty()).then_some((menu.id.0, boxes))
            })?;
            let in_set = boxes.iter().find(|found| found.set.is_some())?;
            let alone = boxes.iter().find(|found| found.set.is_none())?;
            let all = || project.menus.values();
            let texts: Vec<_> = all().flat_map(|menu| &menu.texts).take(1).collect();
            let kinds: [fn(&&MenuGraphic) -> bool; 2] = [
                |graphic| matches!(graphic.kind, GraphicKind::Image { .. }),
                |graphic| !matches!(graphic.kind, GraphicKind::Image { .. }),
            ];
            let graphics: Vec<&MenuGraphic> = kinds
                .iter()
                .filter_map(|kind| all().flat_map(|menu| &menu.graphics).find(kind))
                .collect();
            let layers = [in_set.id, alone.id].map(|layer| json!({ "menu": menu, "layer": layer }));
            json!({ "menu": menu, "texts": texts, "graphics": graphics, "psdLayers": layers, "dx": 20, "dy": 20 })
        }
        // M6.1505: a layer of a button set of a PSD menu's document that has another layer (a set is not emptied).
        "menu.deletePsdLayers" => {
            let (menu, layer) = project.menus.values().find_map(|menu| {
                let asset = project.assets.get(&menu.background.document()?)?;
                let boxes =
                    disccraft_photo::psd_layer_boxes(Path::new(&asset.path), &[], &[]).ok()?;
                let layer = boxes.iter().find(|found| {
                    found.set.is_some()
                        && boxes
                            .iter()
                            .any(|other| other.set == found.set && other.id != found.id)
                })?;
                Some((menu.id.0, layer.id))
            })?;
            json!({ "menu": menu, "layers": [layer] })
        }
        // M6.1523: a free layer of a PSD menu's document (in no set) that it shows, made a button.
        "menu.convertPsdLayersToButtons" => {
            let (menu, layer) = project.menus.values().find_map(|menu| {
                let asset = project.assets.get(&menu.background.document()?)?;
                let boxes = disccraft_photo::psd_layer_boxes_with_sets(
                    Path::new(&asset.path),
                    (&disccraft_menu::layer_eyes(menu), &[]),
                    &disccraft_menu::layer_sets(menu),
                )
                .ok()?;
                let layer = boxes
                    .iter()
                    .find(|found| found.free && found.shown && !found.bottom)?;
                (menu.psd_page.unwrap_or(0) == 0).then_some((menu.id.0, layer.id))
            })?;
            json!({ "menu": menu, "layers": [layer] })
        }
        // M6.1524: a layer of a PSD menu's document (in a set or not) that is not the bottom one, made a replacement
        // layer.
        "menu.convertPsdLayersToReplacementLayers" => {
            let (menu, layer) = project.menus.values().find_map(|menu| {
                let asset = project.assets.get(&menu.background.document()?)?;
                let boxes = disccraft_photo::psd_layer_boxes_with_sets(
                    Path::new(&asset.path),
                    (&disccraft_menu::layer_eyes(menu), &[]),
                    &disccraft_menu::layer_sets(menu),
                )
                .ok()?;
                let layer = boxes.iter().find(|found| {
                    found.shown && !found.bottom && !menu.psd_replacement_layers.contains(&found.id)
                })?;
                Some((menu.id.0, layer.id))
            })?;
            json!({ "menu": menu, "layers": [layer] })
        }
        // M6.1525: a still (no PSD) dropped on a replacement layer of a PSD menu's document (one made so, or its
        // "(!) photo").
        "menu.replacePsdLayer" => {
            let still = project.assets.values().find(|asset| {
                asset.kind == AssetKind::Image
                    && !asset.menu_file
                    && !disccraft_photo::is_document(Path::new(&asset.path))
            })?;
            let (menu, layer) = project.menus.values().find_map(|menu| {
                let asset = project.assets.get(&menu.background.document()?)?;
                let tree = disccraft_photo::psd_layer_tree_with_sets(
                    Path::new(&asset.path),
                    &disccraft_menu::layer_sets(menu),
                )
                .ok()?;
                let layer = menu
                    .psd_replacement_layers
                    .first()
                    .copied()
                    .or_else(|| replacement_layer(&tree))?;
                Some((menu.id.0, layer))
            })?;
            json!({ "menu": menu, "layer": layer, "asset": still.id.0 })
        }
        // A still clip ([`prepare`] puts one on its timeline): the random timelines seldom have one (M6.1336).
        "timeline.setStillScale" => {
            let still = |asset: &AssetId| {
                project
                    .assets
                    .get(asset)
                    .is_some_and(|found| found.kind == AssetKind::Image)
            };
            let (timeline, clip) = project.timelines.values().find_map(|timeline| {
                let clip = timeline.videos().iter().position(still)?;
                Some((timeline.id.0, clip))
            })?;
            json!({ "timeline": timeline, "clip": clip, "scale": "scaleAndCrop" })
        }
        // A subtitle track with two subtitles too close for an HD Blu-ray ([`prepare`] makes one; M6.1354).
        "subtitle.fixGaps" => {
            let gap = disccraft_dvd::streams::close_subtitles(project)
                .into_iter()
                .next()?;
            json!({ "timeline": gap.timeline, "track": gap.track.checked_sub(1)? })
        }
        // A menu with a chapter button linked to a timeline and one not yet linked ([`prepare`] makes one); the random
        // menus seldom have them, and which one the dice pick moves with every command added (M6.1268).
        "menu.fillChapterIndex" | "menu.fillChapterIndexPages" => {
            let chapter = |button: &&Button| button.kind == ButtonKind::Chapter;
            let linked = |button: &Button| matches!(button.link, Link::Timeline { id, .. } if project.timelines.contains_key(&id));
            let menu = project.menus.values().find(|menu| {
                let mut buttons = menu.buttons.iter().filter(chapter);
                buttons.clone().any(linked) && !buttons.all(linked)
            })?;
            json!({ "menu": menu.id.0 })
        }
        // A playlist of two items or more ([`prepare`] makes one): which playlist the dice pick, and whether they pick
        // two places, moves with every command added (M6.1273 with M6.1274).
        "playlist.moveItem" => {
            let list = project
                .playlists
                .values()
                .find(|list| list.items.len() >= 2)?;
            json!({ "playlist": list.id, "from": 0, "to": 1 })
        }
        "flowchart.link" => {
            let menu = project
                .menus
                .values()
                .find(|menu| !menu.buttons.is_empty())?;
            json!({
                "command": "button.setLink",
                "params": { "menu": menu.id.0, "button": 0, "target": "stop" },
                "node": menu.id.0,
            })
        }
        _ => return None,
    })
}

/// The id of the first layer of `tree` (and of its groups) whose name makes it a replacement layer (M6.1525).
fn replacement_layer(tree: &[disccraft_photo::PsdTreeNode]) -> Option<u32> {
    tree.iter().find_map(|node| {
        node.id
            .filter(|_| disccraft_photo::is_replacement_name(&node.name))
            .or_else(|| replacement_layer(&node.children))
    })
}

/// Runs `spec` on `start` with parameters found for it, and undoes and redoes it twice: whether it did anything there.
fn undone_and_redone(
    spec: &CommandSpec,
    start: &Project,
    (files, dice): (&[PathBuf], &mut Dice),
    (home, dir): (&Path, &Path),
) -> bool {
    for _ in 0..12 {
        let mut session = Session::of(start.clone(), None);
        let params = own_parameters(spec.id, start, home)
            .or_else(|| parameters(spec, &mut session, files, dice));
        let Some(params) = params else {
            continue;
        };
        let before = saved(&session, dir);
        if session.execute(spec.id, &params).is_err() {
            continue;
        }
        let after = saved(&session, dir);
        let name = format!("{} {params}", spec.id);
        if session.undo_depth() == 0 {
            assert!(before == after, "{name} changes the file and no step");
            continue;
        }
        assert!(before != after, "{name}: a step, and the file is the same");
        for round in 0..2 {
            session.undo().unwrap();
            assert!(saved(&session, dir) == before, "{name}: undo {round}");
            session.redo().unwrap();
            assert!(saved(&session, dir) == after, "{name}: redo {round}");
        }
        return true;
    }
    false
}

/// Makes what the random parameters seldom come upon: an HD disc, a paragraph that goes on in another frame and one that
/// could, a motion menu with a chapter button and two shapes, its node of the flowchart moved, a playlist of two items,
/// a saved set of colors for subtitles and for menus, a still clip, two subtitles too close for the HD disc and a sound
/// track.
fn prepare(editing: &mut Editing) {
    let find = |id: &str| commands().iter().find(|spec| spec.id == id).unwrap();
    let picture = editing
        .session
        .project
        .assets
        .iter()
        .find(|(_, asset)| asset.kind == AssetKind::Image)
        .map(|(id, _)| id.0);
    let mut run = |id: &str, params: Value| {
        let done = editing.run(find(id), &params).unwrap();
        done.unwrap_or_else(|| panic!("{id} {params}: {:?}", editing.log.last()))
    };
    let _ = run("disc.setBlurayVideo", json!({ "video": "1080p23.976" }));
    let playlist = run("playlist.create", json!({}))["playlist"].clone();
    for threaded in [true, false] {
        let menu = run("menu.create", json!({}))["menu"].clone();
        let text =
            "A paragraph of more words than its box has the room for, so that some are left out";
        let _ = run(
            "menu.addText",
            json!({ "menu": menu, "text": text, "x": 40, "y": 40, "boxWidth": 160 }),
        );
        let _ = run(
            "menu.setText",
            json!({ "menu": menu, "index": 0, "boxHeight": 60 }),
        );
        if threaded {
            let _ = run("menu.threadText", json!({ "menu": menu, "index": 0 }));
        } else {
            let timeline = run("timeline.create", json!({ "asset": 1 }))["timeline"].clone();
            for seconds in 1..4 {
                let timecode = format!("00;00;0{seconds};00");
                let _ = run(
                    "timeline.addChapter",
                    json!({ "timeline": timeline, "timecode": timecode }),
                );
            }
            let _ = run(
                "menu.setBackground",
                json!({ "menu": menu, "video": 1, "seconds": 4 }),
            );
            // A still clip after the video (M6.1336), whose Scale `timeline.setStillScale` changes.
            if let Some(picture) = picture {
                let _ = run(
                    "timeline.appendVideo",
                    json!({ "timeline": timeline, "asset": picture, "stillSeconds": 2 }),
                );
            }
            for button in 0..2 {
                let rect = json!({ "x": 100, "y": 200 + 80 * button, "w": 200, "h": 40 });
                let _ = run(
                    "menu.addButton",
                    json!({ "menu": menu, "label": "Scene", "rect": rect }),
                );
                let _ = run(
                    "button.setKind",
                    json!({ "menu": menu, "button": button, "kind": "chapter" }),
                );
            }
            let show = run("slideshow.create", json!({}))["slideshow"].clone();
            for item in [
                json!({ "timeline": timeline }),
                json!({ "slideshow": show }),
            ] {
                let mut params = item;
                params["playlist"] = playlist.clone();
                let _ = run("playlist.addItem", params);
            }
            let group = json!({ "fill": [250, 120, 30], "stroke": [0, 0, 0] });
            let _ = run(
                "timeline.setSubtitleColors",
                json!({ "timeline": timeline, "groups": [group, group, group] }),
            );
            let _ = run(
                "colorset.save",
                json!({ "name": "Warm", "timeline": timeline }),
            );
            for x in [40, 60] {
                let _ = run(
                    "menu.addShape",
                    json!({ "menu": menu, "shape": "ellipse", "x": x, "y": 300, "w": 80, "h": 40 }),
                );
            }
            let _ = run(
                "flowchart.moveNode",
                json!({ "node": menu, "x": 300, "y": 200 }),
            );
            let target = json!({ "timeline": timeline });
            let _ = run(
                "button.setLink",
                json!({ "menu": menu, "button": 0, "target": target }),
            );
        }
    }
    // M6.1354: a subtitle track on the last timeline whose second subtitle follows the first by two frames of the HD
    // disc's 23.976, which `subtitle.fixGaps` widens.
    let timeline = *editing.session.project.timelines.keys().last().unwrap();
    let words = editing
        .session
        .project
        .assets
        .values()
        .find(|asset| asset.kind == AssetKind::Subtitle)
        .map(|asset| asset.id.0)
        .unwrap();
    let params = json!({ "timeline": timeline.0, "asset": words });
    let added = editing
        .run(find("timeline.addSubtitleTrack"), &params)
        .unwrap()
        .unwrap();
    let track = usize::try_from(added["track"].as_u64().unwrap()).unwrap();
    let asset = editing
        .session
        .project
        .timeline(timeline)
        .unwrap()
        .subtitles[track]
        .asset;
    // 1.2 s, where the first ends, and two frames.
    let start = 1_200 * 254_016_000 + 2 * 10_594_584_000_i64;
    let params = json!({ "asset": asset.0, "cue": 1, "start": start, "timeline": timeline.0, "track": track });
    let _ = editing
        .run(find("subtitle.setCue"), &params)
        .unwrap()
        .unwrap();
    // M6.1475: a sound track on the last timeline, for the commands that edit one: the random steps seldom add one, and
    // whether they do moves with every command added.
    let sound = editing
        .session
        .project
        .assets
        .values()
        .find(|asset| asset.kind == AssetKind::Audio)
        .map(|asset| asset.id.0)
        .unwrap();
    let params = json!({ "timeline": timeline.0, "asset": sound });
    let _ = editing
        .run(find("timeline.addAudioTrack"), &params)
        .unwrap()
        .unwrap();
    let spec = find("menucolorset.save");
    let files = editing.files;
    let params = parameters(spec, &mut editing.session, files, &mut editing.dice).unwrap();
    let _ = editing.run(spec, &params).unwrap().unwrap();
}

/// M6.1003: every command that changes a project, one by one: the project saved after Undo is the file it was before
/// the command, and after Redo the file it was after it. Each runs on a project with something of everything in it, and
/// those with nothing to do there on one that random editing took further; which commands never had anything to do is
/// checked too, so that a new command is not left out unseen.
#[test]
fn undo_and_redo_give_back_the_saved_file_after_every_command() {
    let dir = TempDir::new("undo-every-command").unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir(&home).unwrap();
    let files = editing::files::write(&home);
    let mut counts = BTreeMap::new();
    let mut editing = Editing {
        session: Session::new(),
        dice: Dice(0x9E37_79B9_7F4A_7C15),
        files: &files,
        past: Vec::new(),
        future: Vec::new(),
        log: Vec::new(),
        counts: &mut counts,
    };
    let find = |id: &str| commands().iter().find(|spec| spec.id == id).unwrap();
    let new = json!({ "kind": "bluRay", "standard": "ntsc" });
    let _ = editing.session.execute("file.new", &new).unwrap();
    let media = files.iter().filter(|file| {
        file.extension()
            .is_some_and(|end| end != "psd" && end != "json")
    });
    for file in media {
        let params = json!({ "path": file });
        let _ = editing.run(find("asset.import"), &params).unwrap();
    }
    for _ in 0..3 {
        for (id, params) in [
            ("timeline.create", json!({ "asset": 1 })),
            ("menu.create", json!({})),
            ("slideshow.create", json!({})),
            ("playlist.create", json!({})),
        ] {
            let _ = editing.run(find(id), &params).unwrap();
        }
        editing.fill().unwrap();
    }
    let mut left: Vec<&CommandSpec> = commands().iter().filter(|spec| spec.journal).collect();
    let steps = editable();
    for round in 0..12 {
        let start = editing.session.project.clone();
        left.retain(|spec| {
            let with = (files.as_slice(), &mut editing.dice);
            !undone_and_redone(spec, &start, with, (&home, dir.path()))
        });
        if left.len() <= NOTHING_TO_DO.len() {
            break;
        }
        if round == 0 {
            prepare(&mut editing);
            continue;
        }
        for _ in 0..40 {
            editing.step(&steps).unwrap();
        }
    }
    let left: Vec<&str> = left.iter().map(|spec| spec.id).collect();
    assert_eq!(left, NOTHING_TO_DO);
}

/// The commands that find nothing to do in [`undo_and_redo_give_back_the_saved_file_after_every_command`]: a disc to
/// import from, a FilmCraft project and a video with chapters, subtitles and several sounds in it are not among its
/// files.
const NOTHING_TO_DO: [&str; 7] = [
    "timeline.importSourceChapters",
    "timeline.importSourceSubtitles",
    "timeline.importFilmCraftMarkers",
    "timeline.setAudioStream",
    "timeline.importBluray",
    "timeline.addBluraySubtitle",
    "menu.importBluray",
];
