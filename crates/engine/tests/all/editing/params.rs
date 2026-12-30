//! Parameters for a command, drawn from its own description (`CommandSpec::params`) and from what the project holds: an
//! id is one of an item there is, a time lies in the timeline, a name of a choice is one of the choices.

use std::path::PathBuf;

use disccraft_engine::{CommandSpec, Session};
use disccraft_project::{
    AssetKind, Link, MenuId, Project, TimelineId, TransitionAntiAliasing, TransitionDirection,
    TransitionKind,
};
use serde_json::{Map, Value, json};

/// A small random number source (xorshift), seeded so a run can be repeated.
pub struct Dice(pub u64);

impl Dice {
    pub fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }

    fn pick<'a, T>(&mut self, of: &'a [T]) -> Option<&'a T> {
        of.get(self.below(of.len()))
    }

    fn from(&mut self, least: i64, most: i64) -> i64 {
        least + self.below((most - least + 1).max(1) as usize) as i64
    }
}

/// A parameter as the description has it: its names (one is chosen), whether it can be left out, and what it takes.
struct Key {
    names: Vec<String>,
    optional: bool,
    takes: String,
}

/// The parameters of `{"a": ..., "b"?: ...}`, the first object of the description only.
fn keys(description: &str) -> Vec<Key> {
    let mut out: Vec<Key> = Vec::new();
    let mut depth = 0_i32;
    let mut quoted = false;
    let mut part = String::new();
    let mut parts = Vec::new();
    for c in description.chars() {
        if c == '"' {
            quoted = !quoted;
        }
        if !quoted {
            match c {
                '{' | '[' | '(' => {
                    depth += 1;
                    if depth == 1 {
                        continue;
                    }
                }
                '}' | ']' | ')' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                ',' if depth == 1 => {
                    parts.push(std::mem::take(&mut part));
                    continue;
                }
                _ => {}
            }
        }
        part.push(c);
    }
    parts.push(part);
    for part in parts {
        // `"text" | "button" | "graphic": index`: one of several names.
        let mut rest = part.trim();
        let mut names = Vec::new();
        let mut optional = false;
        while let Some(after) = rest.strip_prefix('"') {
            let Some((name, after)) = after.split_once('"') else {
                break;
            };
            names.push(name.to_owned());
            let mut after = after.trim_start();
            if let Some(next) = after.strip_prefix('?') {
                optional = true;
                after = next.trim_start();
            }
            if let Some(takes) = after.strip_prefix(':') {
                out.push(Key {
                    names: std::mem::take(&mut names),
                    optional,
                    takes: takes.trim().to_owned(),
                });
                break;
            }
            rest = after.trim_start_matches(['|', '/', ' ']);
        }
    }
    out
}

const COLORS: [&str; 5] = ["#ff8000", "#000000", "#ffffff", "#2060c0", "#10ff10"];
const WORDS: [&str; 8] = [
    "Holiday",
    "夏の旅行",
    "Chapter 3",
    "A & B <i>",
    "x",
    "Extras: \"one\" / two",
    "Menu 2",
    "émigré naïve",
];

/// What the command's other parameters, chosen before this one, say it is about.
struct About<'a> {
    project: &'a Project,
    chosen: &'a Map<String, Value>,
    command: &'a str,
    files: &'a [PathBuf],
    /// The length of the timeline chosen, in ticks.
    length: i64,
}

impl About<'_> {
    fn id(&self, key: &str) -> Option<u64> {
        self.chosen.get(key).and_then(Value::as_u64)
    }

    fn menu(&self) -> Option<&disccraft_project::Menu> {
        self.project.menus.get(&MenuId(self.id("menu")?))
    }

    /// The file of this name.
    fn file(&self, name: &str) -> &PathBuf {
        let named = |file: &&PathBuf| file.file_name().is_some_and(|found| found == name);
        self.files.iter().find(named).unwrap()
    }

    fn timeline(&self) -> Option<&disccraft_project::Timeline> {
        self.project
            .timelines
            .get(&TimelineId(self.id("timeline")?))
    }

    /// How many slides an index of this name counts (M6.1273: "before", the gap slides go to, the end too).
    fn slide_count(&self, key: &str) -> Option<usize> {
        let slides = self.slideshow()?.slides.len();
        Some(if key == "before" {
            slides.saturating_add(1)
        } else {
            slides
        })
    }

    /// How many things there are that an index of this name counts.
    fn count(&self, key: &str) -> Option<usize> {
        let menu = || self.menu();
        let timeline = || self.timeline();
        Some(match key {
            "button" | "buttons" | "order" | "default" => menu()?.buttons.len(),
            "graphic" | "graphics" => menu()?.graphics.len(),
            "text" | "texts" => menu()?.texts.len(),
            "chapter" | "chapters" => match self.id("chapterPlaylist") {
                Some(id) => {
                    let list = self.project.chapter_playlists.get(&id)?;
                    self.project.timelines.get(&list.timeline)?.chapters.len()
                }
                None => timeline()?.chapters.len(),
            },
            "entry" => {
                let id = self.id("chapterPlaylist")?;
                self.project.chapter_playlists.get(&id)?.chapters.len()
            }
            "item" => self
                .project
                .playlists
                .get(&self.id("playlist")?)?
                .items
                .len(),
            "slide" | "slides" | "before" => self.slide_count(key)?,
            "track" => {
                let found = timeline()?;
                // M6.1475: `subtitle.importToTrack` takes a subtitle track too.
                let subtitles = self.command.contains("Subtitle")
                    || self.command.starts_with("subtitle.")
                    || self.chosen.get("kind") == Some(&json!("subtitle"));
                if subtitles {
                    found.subtitles.len()
                } else {
                    found.audio.len()
                }
            }
            "clip" => match self.id("track") {
                Some(track) => timeline()?.audio.get(track as usize)?.clips().len(),
                None => timeline()?.videos().len(),
            },
            "cue" => {
                let asset = disccraft_project::AssetId(self.id("asset")?);
                self.project
                    .assets
                    .get(&asset)?
                    .cues
                    .as_ref()
                    .map_or(3, Vec::len)
            }
            "from" | "to" | "at" => self.count_places()?,
            "index" => self.count_indexed()?,
            _ => return None,
        })
    }

    /// [`About::count`] of the places of a move (`from`, `to`, `at`): of the list or menu the command moves in.
    fn count_places(&self) -> Option<usize> {
        Some(if let Some(id) = self.id("playlist") {
            self.project.playlists.get(&id)?.items.len()
        } else if let Some(id) = self.id("chapterPlaylist") {
            self.project.chapter_playlists.get(&id)?.chapters.len()
        } else if self.command == "menu.moveGraphic" {
            self.menu()?.graphics.len()
        } else if self.command == "menu.threadText" {
            self.menu()?.texts.len()
        } else {
            6
        })
    }

    /// [`About::count`] of a plain `index`: of what the command works on.
    fn count_indexed(&self) -> Option<usize> {
        let menu = || self.menu();
        Some(match self.command {
            "menu.setText" | "menu.removeText" | "menu.threadText" | "menu.unthreadText" => {
                menu()?.texts.len()
            }
            "menu.setGraphic" | "menu.removeGraphic" => menu()?.graphics.len(),
            "menu.moveGuide" | "menu.removeGuide" => menu()?.guides.len(),
            "menu.setLayer" => match self.chosen.get("kind").and_then(Value::as_str)? {
                "button" => menu()?.buttons.len(),
                "text" => menu()?.texts.len(),
                _ => menu()?.graphics.len(),
            },
            "slideshow.removeAudioClip" => self.slideshow()?.audio_list().len(),
            _ => 3,
        })
    }

    fn slideshow(&self) -> Option<&disccraft_project::Slideshow> {
        self.project.slideshows.get(&self.id("slideshow")?)
    }

    /// The kind of file the command takes.
    fn asset_kinds(&self) -> &'static [AssetKind] {
        match self.command {
            "timeline.create" | "timeline.appendVideo" | "button.setTransition" => {
                &[AssetKind::Video]
            }
            "timeline.setParentalChapter" => &[AssetKind::Video],
            "timeline.addAudioTrack" | "timeline.addAudioClip" => {
                &[AssetKind::Audio, AssetKind::Audio, AssetKind::Video]
            }
            "slideshow.setAudio" | "slideshow.addAudioClip" | "menu.setAudio" => {
                &[AssetKind::Audio]
            }
            "slideshow.addSlide"
            | "menu.addImage"
            | "menu.setGraphic"
            | "menu.setBackground"
            | "menu.replacePsdLayer" => &[AssetKind::Image],
            "timeline.addSubtitleTrack" => &[AssetKind::Subtitle],
            command if command.starts_with("subtitle.") => &[AssetKind::Subtitle],
            "asset.setTranscode" | "asset.setBlurayTranscode" | "disc.matchSourceFrameRate" => {
                &[AssetKind::Video]
            }
            "asset.setPath" => &[AssetKind::Video, AssetKind::Audio, AssetKind::Image],
            _ => &[
                AssetKind::Video,
                AssetKind::Audio,
                AssetKind::Image,
                AssetKind::Subtitle,
            ],
        }
    }
}

/// A link to something there is.
fn link(project: &Project, dice: &mut Dice) -> Value {
    let link = match dice.below(12) {
        0 => Link::NotSet,
        1 => Link::Stop,
        2 => Link::LastMenu,
        3 => Link::Resume,
        4..=6 => {
            let ids: Vec<_> = project.timelines.keys().copied().collect();
            dice.pick(&ids).map_or(Link::Stop, |id| Link::Timeline {
                id: *id,
                chapter: dice.below(project.timelines[id].chapters.len()) as u32,
            })
        }
        7 | 8 => {
            let ids: Vec<_> = project.menus.keys().copied().collect();
            dice.pick(&ids).map_or(Link::Stop, |id| Link::Menu {
                id: *id,
                button: (dice.below(2) == 0 && !project.menus[id].buttons.is_empty())
                    .then(|| dice.below(project.menus[id].buttons.len()) as u32),
            })
        }
        9 => number(&project.playlists, dice).map_or(Link::Stop, |id| Link::Playlist { id }),
        10 => number(&project.chapter_playlists, dice).map_or(Link::Stop, Link::chapter_playlist),
        _ => number(&project.slideshows, dice).map_or(Link::Stop, |id| Link::Slideshow { id }),
    };
    serde_json::to_value(link).unwrap()
}

fn number<T>(of: &std::collections::BTreeMap<u64, T>, dice: &mut Dice) -> Option<u64> {
    let ids: Vec<u64> = of.keys().copied().collect();
    dice.pick(&ids).copied()
}

fn rect(dice: &mut Dice) -> Value {
    let (w, h) = (dice.from(20, 300), dice.from(12, 120));
    // Now and then at the frame's edge or over it.
    let over = if dice.below(12) == 0 { 30 } else { 0 };
    json!({ "x": dice.from(0, 720 - w + over), "y": dice.from(0, 480 - h + over), "w": w, "h": h })
}

/// An index into `count` things: one of them, or now and then the one after the last. `None`: there are none.
fn index(count: usize, dice: &mut Dice) -> Option<usize> {
    if dice.below(60) == 0 {
        Some(count)
    } else {
        (count > 0).then(|| dice.below(count))
    }
}

/// Some of `count` indexes, each once.
fn indexes(count: usize, dice: &mut Dice) -> Vec<usize> {
    let mut out: Vec<usize> = (0..count).filter(|_| dice.below(2) == 0).collect();
    if out.is_empty() && count > 0 {
        out.push(dice.below(count));
    }
    out
}

/// M6.1352: some of the clips of the timeline chosen, of each kind, as they are chosen together on its tracks (now and
/// then one that is not there).
fn timeline_clips(about: &About<'_>, dice: &mut Dice) -> Option<Value> {
    let timeline = about.timeline()?;
    let mut clips = Vec::new();
    for clip in indexes(timeline.videos().len(), dice) {
        clips.push(json!({ "kind": "video", "clip": clip }));
    }
    for (track, audio) in timeline.audio.iter().enumerate() {
        if dice.below(2) == 0 {
            continue;
        }
        for clip in indexes(audio.clips().len(), dice) {
            clips.push(json!({ "kind": "audio", "track": track, "clip": clip }));
        }
    }
    for (track, subtitles) in timeline.subtitles.iter().enumerate() {
        if dice.below(2) == 0 {
            continue;
        }
        let count = about
            .project
            .assets
            .get(&subtitles.asset)
            .and_then(|asset| asset.cues.as_ref())
            .map_or(3, Vec::len);
        for cue in indexes(count, dice) {
            clips.push(json!({ "kind": "subtitle", "track": track, "cue": cue }));
        }
    }
    if dice.below(16) == 0 {
        clips.push(json!({ "kind": "video", "clip": timeline.videos().len() }));
    }
    Some(json!(clips))
}

/// M6.1677: `subtitle.placeCues`'s subtitles: some of the track's, one after another from a time (as the Subtitle Clip
/// sheet's In-Point puts them), now and then one that is not there.
fn placed_cues(about: &About<'_>, dice: &mut Dice) -> Option<Value> {
    const FRAME: i64 = 254_016_000_000 * 1001 / 30_000;
    let count = about.count("cue")?;
    let mut cues = indexes(count, dice);
    if cues.is_empty() || dice.below(16) == 0 {
        cues.push(count);
    }
    let mut at = time(about, dice);
    let mut placed = Vec::new();
    for cue in cues {
        let end = at + dice.from(1, 90) * FRAME;
        placed.push(json!({ "cue": cue, "start": at, "end": end }));
        at = end;
    }
    Some(json!(placed))
}

/// A time on the timeline: on a frame mostly, now and then between two, at an edge or past the end.
fn time(about: &About<'_>, dice: &mut Dice) -> i64 {
    const FRAME: i64 = 254_016_000_000 * 1001 / 30_000;
    let frames = (about.length / FRAME).max(30);
    match dice.below(16) {
        0 => 0,
        1 => about.length,
        2 => about.length + 40 * FRAME,
        3 => dice.from(0, frames) * FRAME + FRAME / 3,
        4 => about
            .timeline()
            .and_then(|timeline| dice.pick(&timeline.chapters).map(|chapter| chapter.time.0))
            .unwrap_or(0),
        _ => dice.from(0, frames) * FRAME,
    }
}

/// The choices of `"a" | "b"` and the numbers, `true`, `false` and `null` among them.
fn choices(takes: &str) -> Vec<Value> {
    let mut out = Vec::new();
    let mut depth = 0;
    let mut word = String::new();
    let mut words = Vec::new();
    for c in takes.chars() {
        match c {
            '(' | '{' | '[' => depth += 1,
            ')' | '}' | ']' => depth -= 1,
            '|' if depth == 0 => words.push(std::mem::take(&mut word)),
            _ if depth == 0 => word.push(c),
            _ => {}
        }
    }
    words.push(word);
    for word in words {
        let word = word.trim();
        if let Some(text) = word
            .strip_prefix('"')
            .and_then(|text| text.strip_suffix('"'))
        {
            out.push(json!(text));
        } else if word == "null" {
            out.push(Value::Null);
        } else if word == "true" || word == "false" {
            out.push(json!(word == "true"));
        } else if let Ok(number) = word.parse::<i64>() {
            out.push(json!(number));
        }
    }
    out
}

/// A number of a range `a..b`, `a..=b` or `a-b`, its ends now and then.
fn range(takes: &str, dice: &mut Dice) -> Option<i64> {
    let start = takes.split(['(', '|', ' ']).next()?;
    let (least, most) = start
        .split_once("..=")
        .or_else(|| start.split_once(".."))
        .or_else(|| start.split_once('-'))?;
    let (least, most) = (least.parse().ok()?, most.parse().ok()?);
    Some(match dice.below(8) {
        0 => least,
        1 => most,
        _ => dice.from(least, most),
    })
}

fn rgb(dice: &mut Dice) -> Value {
    json!([dice.below(256), dice.below(256), dice.below(256)])
}

fn subtitle_groups(dice: &mut Dice) -> Value {
    let group = |dice: &mut Dice| json!({ "fill": rgb(dice), "fillOpacity": dice.below(101), "stroke": rgb(dice) });
    json!([group(dice), group(dice), group(dice)])
}

fn color_set(dice: &mut Dice) -> Value {
    let group = |dice: &mut Dice| json!({ "selected": rgb(dice), "activated": rgb(dice), "selectedOpacity": dice.below(101) });
    // M6.1298: Encore's two highlight groups (a third is for menus made before with a button in it).
    json!({ "groups": [group(dice), group(dice)] })
}

/// A value for the parameter `name`; `None`: left out.
fn value(name: &str, key: &Key, about: &About<'_>, dice: &mut Dice) -> Option<Value> {
    let takes = key.takes.as_str();
    let project = about.project;
    let nullable = takes.contains("null");
    // A time is asked for as a timecode or as ticks; here always as ticks.
    let needed = matches!(name, "time" | "x" | "y") && about.command != "timeline.addAudioClip"
        || matches!(
            (about.command, name),
            (
                "subtitle.addCue" | "subtitle.setCue" | "subtitle.placeCues",
                "timeline" | "track"
            ) | ("menu.setText", "from" | "to")
                | (
                    "library.newMenu" | "library.place" | "menu.replace",
                    "preset"
                )
        );
    if key.optional && !needed && dice.below(5) < 2 || nullable && dice.below(6) == 0 {
        return if nullable { Some(Value::Null) } else { None };
    }
    // What a command takes under a name that says something else elsewhere.
    match (about.command, name) {
        ("menu.addText", "text") => return Some(json!(dice.pick(&WORDS)?)),
        ("menu.setText", "text") => return Some(json!(dice.pick(&WORDS)?)),
        ("menu.placeText", "text") => {
            let texts: Vec<_> = project
                .menus
                .values()
                .flat_map(|menu| &menu.texts)
                .collect();
            let mut text = serde_json::to_value(dice.pick(&texts)?).unwrap();
            // M6.1345: its own frame scale, none (a text from before M6.1345), or one out of reason (read within it).
            match dice.below(4) {
                0 => {
                    text.as_object_mut()
                        .map(|fields| fields.remove("frameScale"));
                }
                1 => text["frameScale"] = json!(*dice.pick(&[0_u16, 1, 9_141, 65_535])?),
                _ => {}
            }
            return Some(text);
        }
        ("menu.placeLayers", "graphics") => {
            let menu = number_of_menu(project, dice)?;
            return Some(serde_json::to_value(&project.menus[&menu].graphics).unwrap());
        }
        ("menu.movePsdLayers" | "menu.scalePsdLayers", "layers") => {
            return Some(psd_layer_places(about, dice));
        }
        // M6.1505: some of the menu's PSD's layers (now and then one it does not have: refused, as are all a set draws and,
        // M6.1512, a locked bottom one).
        ("menu.deletePsdLayers", "layers") => {
            let mut ids: Vec<u32> = about
                .menu()
                .and_then(|menu| menu.background.document())
                .and_then(|asset| about.project.assets.get(&asset))
                .and_then(|asset| {
                    disccraft_photo::psd_layer_boxes(std::path::Path::new(&asset.path), &[], &[])
                        .ok()
                })
                .unwrap_or_default()
                .iter()
                .map(|found| found.id)
                .filter(|_| dice.below(3) == 0)
                .collect();
            if ids.is_empty() || dice.below(12) == 0 {
                ids.push(u32::try_from(dice.from(1, 9_999)).unwrap_or(1));
            }
            return Some(json!(ids));
        }
        // M6.1523: some of the menu's PSD's layers made buttons (now and then one it does not have; those in a set, a
        // hidden one and a locked bottom one are refused).
        ("menu.convertPsdLayersToButtons", "layers") => {
            let mut ids: Vec<u32> = about
                .menu()
                .and_then(|menu| {
                    let asset = about.project.assets.get(&menu.background.document()?)?;
                    disccraft_photo::psd_layer_boxes_with_sets(
                        std::path::Path::new(&asset.path),
                        (&disccraft_menu::layer_eyes(menu), &[]),
                        &disccraft_menu::layer_sets(menu),
                    )
                    .ok()
                })
                .unwrap_or_default()
                .iter()
                .filter(|found| dice.below(if found.free { 2 } else { 8 }) == 0)
                .map(|found| found.id)
                .collect();
            if ids.is_empty() || dice.below(12) == 0 {
                ids.push(u32::try_from(dice.from(1, 9_999)).unwrap_or(1));
            }
            return Some(json!(ids));
        }
        // M6.1524: some of the menu's PSD's layers made replacement layers (now and then one it does not have; a
        // highlight, one made already and a locked bottom one are refused).
        ("menu.convertPsdLayersToReplacementLayers", "layers") => {
            let mut ids: Vec<u32> = about
                .menu()
                .and_then(|menu| {
                    let asset = about.project.assets.get(&menu.background.document()?)?;
                    disccraft_photo::psd_layer_boxes_with_sets(
                        std::path::Path::new(&asset.path),
                        (&disccraft_menu::layer_eyes(menu), &[]),
                        &disccraft_menu::layer_sets(menu),
                    )
                    .ok()
                })
                .unwrap_or_default()
                .iter()
                .filter(|found| dice.below(if found.shown { 2 } else { 6 }) == 0)
                .map(|found| found.id)
                .collect();
            if ids.is_empty() || dice.below(12) == 0 {
                ids.push(u32::try_from(dice.from(1, 9_999)).unwrap_or(1));
            }
            return Some(json!(ids));
        }
        // M6.1525: a replacement layer of the menu's PSD (`(!)` in its name or made one; now and then another layer or
        // one it does not have: refused).
        ("menu.replacePsdLayer", "layer") => {
            let menu = about.menu()?;
            let mut layers: Vec<u32> = menu.psd_replacement_layers.clone();
            if let Some(tree) = menu
                .background
                .document()
                .and_then(|asset| about.project.assets.get(&asset))
                .and_then(|asset| {
                    disccraft_photo::psd_layer_tree_with_sets(
                        std::path::Path::new(&asset.path),
                        &disccraft_menu::layer_sets(menu),
                    )
                    .ok()
                })
            {
                replacement_layers(&tree, &mut layers);
            }
            let layer = match dice.pick(&layers) {
                Some(layer) if dice.below(6) != 0 => *layer,
                _ => match dice.pick(&psd_layers(project, menu.id)) {
                    Some(layer) if dice.below(2) == 0 => *layer,
                    _ => u32::try_from(dice.from(1, 9_999)).unwrap_or(1),
                },
            };
            return Some(json!(layer));
        }
        // M6.1386: a layer of a menu's PSD (now and then one it does not have, or of a menu without a PSD: refused).
        ("button.pasteSubpicture", "psdLayer") => {
            let menu = number_of_menu(project, dice)?;
            let layers = psd_layers(project, menu);
            let layer = match dice.pick(&layers) {
                Some(layer) if dice.below(8) != 0 => u64::from(*layer),
                _ => dice.from(1, 9_999).unsigned_abs(),
            };
            return Some(json!({ "menu": menu.0, "layer": layer }));
        }
        ("button.pasteSubpicture", "graphic") => {
            let all: Vec<_> = project
                .menus
                .values()
                .flat_map(|menu| &menu.graphics)
                .collect();
            return Some(serde_json::to_value(dice.pick(&all)?).unwrap());
        }
        // M6.1498: what Edit ▸ Copy keeps of a menu: some of its texts and graphics as the project holds them, and some
        // layers of a menu's PSD (now and then one it does not have, or of a menu without a PSD: refused).
        ("menu.pasteObjects", "texts") => {
            let menu = &project.menus[&number_of_menu(project, dice)?];
            let texts: Vec<_> = indexes(menu.texts.len(), dice)
                .into_iter()
                .map(|at| &menu.texts[at])
                .collect();
            return Some(serde_json::to_value(texts).unwrap());
        }
        ("menu.pasteObjects", "graphics") => {
            let menu = &project.menus[&number_of_menu(project, dice)?];
            let graphics: Vec<_> = indexes(menu.graphics.len(), dice)
                .into_iter()
                .map(|at| &menu.graphics[at])
                .collect();
            return Some(serde_json::to_value(graphics).unwrap());
        }
        // M6.1505: the menu they were copied from (now and then one there is not: refused).
        ("menu.pasteObjects", "from") => {
            return Some(match number_of_menu(project, dice) {
                Some(menu) if dice.below(8) != 0 => json!(menu.0),
                _ => json!(9_999),
            });
        }
        ("menu.pasteObjects", "psdLayers") => {
            let menu = number_of_menu(project, dice)?;
            let layers = psd_layers(project, menu);
            let mut copied: Vec<Value> = indexes(layers.len(), dice)
                .into_iter()
                .map(|at| json!({ "menu": menu.0, "layer": layers[at] }))
                .collect();
            if copied.is_empty() || dice.below(8) == 0 {
                copied.push(json!({ "menu": menu.0, "layer": dice.from(1, 9_999) }));
            }
            return Some(json!(copied));
        }
        ("menu.pasteButtons", "buttons") => {
            let menu = &project.menus[&number_of_menu(project, dice)?];
            let copied: Vec<Value> = indexes(menu.buttons.len(), dice)
                .into_iter()
                .map(|at| {
                    let button = &menu.buttons[at];
                    json!({ "label": button.label, "rect": button.rect, "target": button.link, "button": button })
                })
                .collect();
            return Some(json!(copied));
        }
        // M6.1230: a picture subtitle's picture, as subtitle.cues lists it (a pasted subtitle clip's).
        ("subtitle.addCue", "image") => {
            return (dice.below(2) == 0).then(|| {
                json!({
                    "path": about.file("wide.png"),
                    "area": [72, 48, 648, 432],
                    "colors": { "background": [0, 0, 255], "fill": [255, 255, 255], "outline": [0, 0, 0] },
                })
            });
        }
        (
            "subtitle.addCue" | "subtitle.setCue" | "subtitle.placeCues" | "subtitle.cues"
            | "subtitle.removeCue",
            "timeline",
        ) => {
            let asset = about.id("asset")?;
            let ids: Vec<u64> = project
                .timelines
                .values()
                .filter(|timeline| {
                    timeline
                        .subtitles
                        .iter()
                        .any(|track| track.asset.0 == asset)
                })
                .map(|timeline| timeline.id.0)
                .collect();
            return Some(json!(dice.pick(&ids)?));
        }
        (
            "subtitle.addCue" | "subtitle.setCue" | "subtitle.placeCues" | "subtitle.removeCue",
            "track",
        ) => {
            let asset = about.id("asset")?;
            let track = about
                .timeline()?
                .subtitles
                .iter()
                .position(|track| track.asset.0 == asset)?;
            return Some(json!(track));
        }
        ("subtitle.placeCues", "cues") => return placed_cues(about, dice),
        ("menu.setText", "from") => {
            let text = about.menu()?.texts.get(about.id("index")? as usize)?;
            let characters = text.text.chars().count();
            return (dice.below(2) == 0).then(|| json!(dice.below(characters)));
        }
        ("menu.setText", "to") => {
            let text = about.menu()?.texts.get(about.id("index")? as usize)?;
            let characters = text.text.chars().count() as i64;
            let from = about.id("from")? as i64;
            return Some(json!(dice.from(from + 1, characters.max(from + 1))));
        }
        ("slideshow.setSlideSubtitle", "name" | "description") => {
            return Some(json!(dice.below(2) == 0));
        }
        // M6.1276: the seed of Random Pan & Zoom's picks (without it, new ones each time).
        ("slideshow.setRandomPanZoom", "seed") => return Some(json!(dice.below(1_000))),
        // M6.1352: some of a timeline's clips, chosen together, and how far they go.
        (
            "timeline.clearClips"
            | "timeline.rippleDeleteClips"
            | "timeline.moveClips"
            | "timeline.trimClips",
            "clips",
        ) => return timeline_clips(about, dice),
        ("timeline.moveClips" | "timeline.trimClips", "by") => {
            const FRAME: i64 = 254_016_000_000 * 1001 / 30_000;
            let off = if dice.below(8) == 0 { FRAME / 3 } else { 0 };
            return Some(json!(dice.from(-90, 90) * FRAME + off));
        }
        // M6.1280: pictures dropped on a slideshow, and a copied slide's transition.
        ("slideshow.addSlides", "assets") => return Some(pictures(project, dice)),
        ("slideshow.pasteAttributes", "transition") => return Some(slide_transition(dice)),
        // M6.1286: a transition's options: its centre (a point, now and then outside the frame), its border's colour,
        // and all of them as Copy Attributes takes them.
        ("slideshow.setSlideTransition" | "slideshow.setTransition", "position") => {
            return Some(json!([dice.below(1_001), dice.below(601)]));
        }
        (_, "borderColor") => return Some(rgb(dice)),
        ("slideshow.pasteAttributes", "transitionOptions") => {
            return Some(transition_options(dice));
        }
        ("menu.setGraphic", "x" | "w") => return Some(json!(dice.from(1, 360))),
        ("menu.setGraphic", "y" | "h") => return Some(json!(dice.from(1, 240))),
        ("menu.setPopupBackground", "timecode") => return Some(json!("00;00;01;00")),
        ("menu.setLoopPoint", "timecode") => return Some(json!("00;00;00;15")),
        ("menu.setDuration", "seconds") => return Some(json!(dice.from(1, 254))),
        ("timeline.addChapter" | "timeline.setPosterFrame", "timecode")
        | ("disc.setLayerBreak", "timecode") => return None,
        ("project.moveToFolder", "id") => return any_item(project, dice, true),
        ("flowchart.moveNode" | "flowchart.arrange", "node") => {
            return if dice.below(4) == 0 {
                Some(json!(0))
            } else {
                any_item(project, dice, false)
            };
        }
        (
            "project.remove" | "project.duplicate" | "project.rename" | "project.setDescription",
            "id",
        ) => {
            return item(about.chosen.get("kind")?.as_str()?, project, dice);
        }
        ("project.duplicate" | "project.rename" | "project.remove", "kind") => {
            return Some(json!(dice.pick(&[
                "timeline",
                "menu",
                "slideshow",
                "playlist",
                "chapterPlaylist",
                "asset"
            ])?));
        }
        ("playlist.create", "items") => {
            let ids: Vec<u64> = project
                .timelines
                .keys()
                .map(|id| id.0)
                .filter(|_| dice.below(2) == 0)
                .collect();
            return Some(json!(ids));
        }
        ("button.setRoutes", _) if name != "menu" && name != "button" => {
            return Some(json!(dice.below(about.count("button")? + 1)));
        }
        ("menu.reorderButtons", "order") => {
            let mut order: Vec<usize> = (0..about.count("order")?).collect();
            for at in (1..order.len()).rev() {
                order.swap(at, dice.below(at + 1));
            }
            return Some(json!(order));
        }
        ("button.setRects", "rects") => {
            let moved: Vec<Value> = indexes(about.count("button")?, dice)
                .into_iter()
                .map(|at| json!({ "button": at, "rect": rect(dice) }))
                .collect();
            return Some(json!(moved));
        }
        ("library.newMenu" | "menu.replace", "spec") | ("library.place", "button") => return None,
        (
            "library.newMenu" | "menu.replace" | "library.place" | "library.setBackground",
            "preset",
        ) => {
            let kind = match about.command {
                "library.place" => disccraft_project::LibraryKind::Button,
                "library.setBackground" => disccraft_project::LibraryKind::Background,
                _ => disccraft_project::LibraryKind::Menu,
            };
            let presets: Vec<&str> = disccraft_project::LIBRARY
                .iter()
                .filter(|item| item.kind == kind)
                .map(|item| item.id)
                .collect();
            return Some(json!(dice.pick(&presets)?));
        }
        ("library.newMenu" | "library.chapterIndex", "labels") => {
            return Some(json!([dice.pick(&WORDS)?, dice.pick(&WORDS)?]));
        }
        ("library.chapterIndex", "perPage") => return Some(json!(dice.from(1, 8))),
        ("menu.replaceColorSet" | "menucolorset.save", "colorSet") => return Some(color_set(dice)),
        // M6.1377: a named set of the project (one it may not have now and then), not beside Menu Default.
        ("menu.replaceColorSet", "colorSetName") => {
            if about.chosen.get("menuDefault") == Some(&json!(true)) {
                return None;
            }
            let mut names: Vec<&str> = project.menu_color_sets.keys().map(String::as_str).collect();
            names.push("Cold");
            return Some(json!(dice.pick(&names)?));
        }
        ("colorset.save" | "colorset.apply" | "colorset.delete", "name")
        | ("menucolorset.save" | "menucolorset.delete", "name") => {
            return Some(json!(dice.pick(&["Warm", "Cold"])?));
        }
        ("colorset.save" | "colorset.apply", "slideshow")
            if about.chosen.contains_key("timeline") =>
        {
            return None;
        }
        ("disc.setRegions", "regions") => {
            return Some(json!(
                (1..=8).filter(|_| dice.below(2) == 0).collect::<Vec<_>>()
            ));
        }
        ("disc.setCapacity", "capacity") => {
            return Some(json!(dice.pick(&["dvd5", "dvd9", "bd25", "bd50"])?));
        }
        ("disc.setRomContent" | "disc.setLabel" | "button.setSubpicture", "path") => {
            return if about.command == "disc.setRomContent" {
                Some(json!(about.files[0].parent()?))
            } else {
                Some(json!(about.file("wide.png")))
            };
        }
        ("asset.setTranscode", "kbps") => return Some(json!(dice.from(2_000, 9_000))),
        ("asset.setBlurayTranscode", "kbps" | "maxKbps") => {
            return Some(json!(dice.from(10_000, 35_000)));
        }
        ("asset.setPixelAspect", "aspect") => return Some(json!([dice.from(1, 16), 9])),
        ("asset.locateTranscoded", "video") => return Some(json!(about.file("short.m2v"))),
        ("asset.setPath", "path") => return another_file(about, dice).map(|path| json!(path)),
        ("asset.locateTranscoded", "audio") => return Some(json!(about.file("music.wav"))),
        // One of two, or one or the other.
        ("menu.orient", "rotate") if about.chosen.contains_key("flip") => return None,
        ("menu.orient", "rotate") => return Some(json!(dice.pick(&[90, 180, 270])?)),
        ("menu.threadText", "x" | "y") if about.chosen.contains_key("to") => return None,
        ("menu.setBackground", "asset" | "video")
            if about.chosen.contains_key("color") || about.chosen.contains_key("asset") =>
        {
            return None;
        }
        ("menu.setBackground", "color" | "asset") if dice.below(3) > 0 => return None,
        ("menu.setBackground", "seconds") if !about.chosen.contains_key("video") => return None,
        ("menu.setBackground", "withoutBottomLayer") => return without_bottom_layer(about, dice),
        ("button.setThumbnailOffset", "x" | "y") => return Some(json!(dice.from(-30, 30))),
        ("menu.convertToButton", "graphic") if about.chosen.contains_key("text") => return None,
        ("menu.setButtonOffset", "offset") => return Some(json!(dice.below(36))),
        _ => {}
    }
    match name {
        "menu" | "pageOf" => return Some(json!(number_of_menu(project, dice)?.0)),
        "timeline" => {
            let ids: Vec<u64> = project.timelines.keys().map(|id| id.0).collect();
            return Some(json!(dice.pick(&ids)?));
        }
        "slideshow" => return Some(json!(number(&project.slideshows, dice)?)),
        "playlist" => return Some(json!(number(&project.playlists, dice)?)),
        "chapterPlaylist" => return Some(json!(number(&project.chapter_playlists, dice)?)),
        "folder" | "parent" => return Some(json!(number(&project.folders, dice)?)),
        "asset" | "video" if takes.contains("id") => {
            let kinds = if name == "video" {
                &[AssetKind::Video]
            } else {
                about.asset_kinds()
            };
            let ids: Vec<u64> = project
                .assets
                .values()
                .filter(|asset| kinds.contains(&asset.kind))
                .map(|asset| asset.id.0)
                .collect();
            return Some(json!(dice.pick(&ids)?));
        }
        "target" => return Some(link(project, dice)),
        "rect" => return Some(rect(dice)),
        "area" => {
            let button = about.menu()?.buttons.get(about.id("button")? as usize)?;
            let (w, h) = (button.rect.w / 2, button.rect.h / 2);
            return Some(json!({
                "x": button.rect.x + dice.below(usize::from(w) + 1) as u16,
                "y": button.rect.y + dice.below(usize::from(h) + 1) as u16,
                "w": w.max(8), "h": h.max(8)
            }));
        }
        "timecode" => return None,
        "time" | "start" => return Some(json!(time(about, dice))),
        "end" => {
            let start = about.chosen.get("start").and_then(Value::as_i64)?;
            return Some(json!(start + dice.from(1, 300) * 8_475_667_200));
        }
        "path" => {
            return Some(json!(match about.command {
                "menu.import" | "menu.applyPsd" | "menu.replace" | "menu.placePsdButton" => {
                    about.file("menu.psd")
                }
                "menu.applyMotion" => about.file("long.m2v"),
                "colorset.import" => about.file("colors.json"),
                _ => dice.pick(about.files)?,
            }));
        }
        "paths" => {
            return Some(if about.command == "slideshow.import" {
                json!([about.file("wide.png"), about.file("tall.png")])
            } else {
                json!([about.file(dice.pick(&["long.m2v", "talk.vob"])?)])
            });
        }
        "prohibited" => {
            let ops: Vec<&str> = [
                "fastForward",
                "buttonSelect",
                "menuCall",
                "stop",
                "chapterSearch",
            ]
            .into_iter()
            .filter(|_| dice.below(3) == 0)
            .collect();
            return Some(json!(ops));
        }
        "groups" => return Some(subtitle_groups(dice)),
        "shadow" => {
            return Some(
                json!({ "color": "#202020", "opacity": dice.below(101), "angle": dice.below(360), "distance": dice.below(40) }),
            );
        }
        "effects" => {
            return Some(
                json!({ "stroke": { "size": dice.from(1, 8), "color": rgb(dice), "opacity": dice.below(101) } }),
            );
        }
        "style" => {
            return Some(
                json!({ "color": dice.pick(&COLORS)?, "size": dice.from(8, 80), "bold": dice.below(2) == 0 }),
            );
        }
        "language" => return Some(json!(dice.pick(&["ja", "en", "fr", ""])?)),
        "stream" => return Some(json!(0)),
        "degrees" => return Some(json!(dice.from(-900, 900) as f64 / 10.0)),
        "seconds" => {
            return Some(match dice.below(6) {
                0 => json!(0.5),
                1 => json!(dice.from(1, 12)),
                _ => json!(dice.from(5, 80) as f64 / 10.0),
            });
        }
        "name" | "label" | "description" | "next" | "previous" => {
            return Some(json!(dice.pick(&WORDS)?));
        }
        "font" | "fontStyle" => return Some(Value::Null),
        "x" => return Some(json!(dice.from(-20, 720))),
        "y" => return Some(json!(dice.from(-20, 480))),
        "w" | "h" => return Some(json!(dice.from(4, 400))),
        "position" => return Some(json!(dice.from(0, 480))),
        _ => {}
    }
    if takes.starts_with("[index") {
        return Some(json!(indexes(about.count(name)?, dice)));
    }
    if takes.starts_with("index") || (takes.starts_with('n') && about.count(name).is_some()) {
        return Some(json!(index(about.count(name)?, dice)?));
    }
    if takes.starts_with("bool") {
        return Some(json!(dice.below(2) == 0));
    }
    if takes.starts_with("\"#") {
        return Some(json!(dice.pick(&COLORS)?));
    }
    if let Some(number) = range(takes, dice) {
        return Some(json!(number));
    }
    let choices = choices(takes);
    if let Some(choice) = dice.pick(&choices) {
        return Some(choice.clone());
    }
    if about.count(name).is_some() {
        return Some(json!(index(about.count(name)?, dice)?));
    }
    if takes.starts_with("string") {
        return Some(json!(dice.pick(&WORDS)?));
    }
    Some(json!(dice.below(10)))
}

/// `menu.setBackground`'s `"withoutBottomLayer"` (M6.1278): now and then with a PSD chosen as the asset, never with
/// another picture (refused).
fn without_bottom_layer(about: &About<'_>, dice: &mut Dice) -> Option<Value> {
    let asset = about.id("asset")?;
    let found = about
        .project
        .assets
        .get(&disccraft_project::AssetId(asset))?;
    let psd = found.path.to_ascii_lowercase().ends_with(".psd");
    (psd && dice.below(2) == 0).then_some(json!(true))
}

/// M6.1331: `menu.movePsdLayers` / `menu.scalePsdLayers`'s layers: some of the menu's PSD's layers, each moved and
/// now and then stretched from where it is (and now and then a layer the PSD does not have, refused). A menu not
/// made from a PSD gets a layer all the same (refused).
fn psd_layer_places(about: &About<'_>, dice: &mut Dice) -> Value {
    let boxes = about
        .menu()
        .and_then(|menu| menu.background.document())
        .and_then(|asset| about.project.assets.get(&asset))
        .and_then(|asset| {
            disccraft_photo::psd_layer_boxes(std::path::Path::new(&asset.path), &[], &[]).ok()
        })
        .unwrap_or_default();
    let mut places: Vec<Value> = Vec::new();
    for found in &boxes {
        if dice.below(2) == 0 {
            continue;
        }
        let place = about
            .menu()
            .and_then(|menu| menu.psd_layer_place(found.id))
            .map_or(found.own, |place| {
                [
                    i64::from(place.x),
                    i64::from(place.y),
                    i64::from(place.width),
                    i64::from(place.height),
                ]
            });
        let [x, y, w, h] = place;
        let (w, h) = if dice.below(3) == 0 {
            (dice.from(1, w * 2), dice.from(1, h * 2))
        } else {
            (w, h)
        };
        places.push(json!({ "layer": found.id, "x": x + dice.from(-40, 40), "y": y + dice.from(-40, 40), "width": w, "height": h }));
    }
    if places.is_empty() || dice.below(12) == 0 {
        places.push(
            json!({ "layer": dice.from(1, 9_999), "x": 0, "y": 0, "width": 10, "height": 10 }),
        );
    }
    json!(places)
}

/// M6.1280: some pictures of the project, now and then with another kind of asset among them (refused).
fn pictures(project: &Project, dice: &mut Dice) -> Value {
    let mut ids: Vec<u64> = project
        .assets
        .values()
        .filter(|asset| asset.kind == AssetKind::Image && dice.below(2) == 0)
        .map(|asset| asset.id.0)
        .collect();
    if dice.below(8) == 0
        && let Some(other) = project
            .assets
            .values()
            .find(|asset| asset.kind != AssetKind::Image)
    {
        ids.push(other.id.0);
    }
    json!(ids)
}

/// M6.1280: a slide's transition as Copy Attributes takes it: a kind and its length, or the slideshow's (null). M6.1283:
/// any of Encore's seventeen.
fn slide_transition(dice: &mut Dice) -> Value {
    match dice.below(4) {
        0 => Value::Null,
        _ => json!({
            "kind": dice.pick(&TransitionKind::ALL.map(TransitionKind::as_str)),
            "seconds": dice.from(1, 30) as f64 / 10.0,
        }),
    }
}

/// M6.1286: a transition's options as Copy Attributes takes them (all of them, or now and then none: the first ones).
fn transition_options(dice: &mut Dice) -> Value {
    if dice.below(4) == 0 {
        return Value::Null;
    }
    json!({
        "direction": dice.pick(&TransitionDirection::ALL.map(TransitionDirection::as_str)),
        "reverse": dice.below(2) == 0,
        "borderWidth": dice.below(30),
        "borderColor": rgb(dice),
        "antiAliasing": dice.pick(&TransitionAntiAliasing::ALL.map(TransitionAntiAliasing::as_str)),
        "position": [dice.below(721), dice.below(481)],
    })
}

/// The ids of the layers of the PSD of `menu` (none for a menu without one).
fn psd_layers(project: &Project, menu: MenuId) -> Vec<u32> {
    project.menus[&menu]
        .background
        .document()
        .and_then(|asset| project.assets.get(&asset))
        .and_then(|asset| {
            disccraft_photo::psd_layer_boxes(std::path::Path::new(&asset.path), &[], &[]).ok()
        })
        .unwrap_or_default()
        .iter()
        .map(|found| found.id)
        .collect()
}

/// The ids of the layers of `tree` (and of its groups) whose names make them replacement layers (M6.1525).
fn replacement_layers(tree: &[disccraft_photo::PsdTreeNode], into: &mut Vec<u32>) {
    for node in tree {
        if let Some(id) = node
            .id
            .filter(|_| disccraft_photo::is_replacement_name(&node.name))
        {
            into.push(id);
        }
        replacement_layers(&node.children, into);
    }
}

fn number_of_menu(project: &Project, dice: &mut Dice) -> Option<MenuId> {
    let ids: Vec<MenuId> = project.menus.keys().copied().collect();
    dice.pick(&ids).copied()
}

fn item(kind: &str, project: &Project, dice: &mut Dice) -> Option<Value> {
    let ids: Vec<u64> = match kind {
        "asset" => project.assets.keys().map(|id| id.0).collect(),
        "timeline" => project.timelines.keys().map(|id| id.0).collect(),
        "menu" => project.menus.keys().map(|id| id.0).collect(),
        "slideshow" => project.slideshows.keys().copied().collect(),
        "playlist" => project.playlists.keys().copied().collect(),
        _ => project.chapter_playlists.keys().copied().collect(),
    };
    Some(json!(dice.pick(&ids)?))
}

/// M6.1603: a file to put in the place of the asset chosen: one of its kind among the files, as long as its own, shorter,
/// longer, or (a picture) of another size. M6.1605: the last clip of a timeline and a sound on one too (the title keeps its
/// length: the black after its last clip).
fn another_file(about: &About, dice: &mut Dice) -> Option<PathBuf> {
    let project = about.project;
    let asset = disccraft_project::AssetId(about.id("asset")?);
    let path = std::path::Path::new(&project.assets.get(&asset)?.path);
    let name = path.file_name()?.to_str()?;
    let names: &[&str] = match name {
        "long.m2v" | "short.m2v" => &["short.m2v", "long.m2v"],
        "music.wav" | "voice.wav" => &["voice.wav", "music.wav"],
        "talk.vob" => &["talk.vob"],
        "wide.png" | "tall.png" => &["wide.png", "tall.png"],
        _ => return None,
    };
    Some(about.file(dice.pick(names)?).clone())
}

/// Any item of the Project panel (`files`: assets and folders too).
fn any_item(project: &Project, dice: &mut Dice, files: bool) -> Option<Value> {
    let kinds = [
        "timeline",
        "menu",
        "slideshow",
        "playlist",
        "chapterPlaylist",
        "asset",
        "folder",
    ];
    match kinds[dice.below(if files { 7 } else { 5 })] {
        "folder" => number(&project.folders, dice).map(|id| json!(id)),
        kind => item(kind, project, dice),
    }
}

/// Parameters for `spec` on the session's project; `None`: there is nothing in it for the command to work on.
pub fn parameters(
    spec: &CommandSpec,
    session: &mut Session,
    files: &[PathBuf],
    dice: &mut Dice,
) -> Option<Value> {
    let mut chosen = Map::new();
    let mut length = 0;
    for key in keys(spec.params) {
        let name = key.names[dice.below(key.names.len())].clone();
        let about = About {
            project: &session.project,
            chosen: &chosen,
            command: spec.id,
            files,
            length,
        };
        if let Some(value) = value(&name, &key, &about, dice) {
            if name == "timeline" {
                length = session
                    .execute("timeline.clips", &json!({ "timeline": value }))
                    .ok()
                    .and_then(|clips| clips["duration"].as_i64())
                    .unwrap_or(0);
            }
            let _ = chosen.insert(name, value);
        } else if !key.optional {
            return None;
        }
    }
    Some(Value::Object(chosen))
}
