//! File ▸ Import ▸ Blu-ray… (M6.429): a timeline from a playlist of a Blu-ray (a disc in a drive, a disc's
//! folder, or an image mounted as a drive), to make a DVD of it or a disc with new menus.
//!
//! The drive or folder is chosen first; the dialog then lists the disc's playlists (length, chapters, clips, sound)
//! with its main one, the longest, chosen, and the engine's `timeline.importBluray` makes the timeline. Its
//! subtitles (M6.491) are taken out of the disc afterwards on a thread of their own, each laid as a subtitle track
//! when it is out.

use crate::widgets::CraftTips as _;
use crate::widgets::CraftWidgets as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError};

use crate::file_dialogs::{Then, ask};
use craft_dialogs::FileDialog;
use disccraft_project::TimelineId;
use serde_json::{Value, json};

use crate::app::{DiscCraftApp, Selection};
use crate::i18n::{tl, tlf};

/// Playlists shorter than this are hidden unless asked for (menus' backgrounds, logos, warnings).
const SHORT_SECONDS: f64 = 60.0;

/// One playlist of the disc as the dialog lists it.
#[derive(Clone, Debug, PartialEq)]
struct Row {
    playlist: u32,
    seconds: f64,
    chapters: u64,
    clips: usize,
    /// The sound streams: "jpn LPCM", with the ones DiscCraft does not read marked (M6.736: and the part of one that
    /// is read, when not all of it is: a Dolby TrueHD stream's Dolby Digital).
    audio: String,
    /// Why it cannot be imported (unreadable, clip files missing).
    problem: Option<String>,
}

/// The dialog's state while it is open.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BlurayDraft {
    /// The drive or folder chosen.
    path: String,
    /// The disc's title, when its metadata names one.
    title: Option<String>,
    rows: Vec<Row>,
    /// The playlist chosen.
    chosen: Option<u32>,
    /// Short playlists are listed too.
    show_short: bool,
    /// The disc's menu is made a DVD menu too (M6.430).
    with_menu: bool,
    /// M6.1447: and what the disc plays before its menu (warnings, logos) comes in to play first.
    before_menu: bool,
}

#[cfg(test)]
impl BlurayDraft {
    /// M6.1453: the dialog as it opens for a disc at `path` that is not there, with three playlists (one short, one
    /// unreadable) and the first chosen: the UI sweep opens it after File ▸ Import ▸ Blu-ray…, whose folder it does
    /// not choose (it has no disc), so that it presses what the dialog shows (its check boxes among them).
    pub(crate) fn sample(path: &std::path::Path) -> Self {
        let row = |playlist: u32, seconds: f64, problem: Option<&str>| Row {
            playlist,
            seconds,
            chapters: 3,
            clips: 1,
            audio: "jpn LPCM".to_owned(),
            problem: problem.map(str::to_owned),
        };
        Self {
            path: path.to_string_lossy().into_owned(),
            title: Some("Disc Title".to_owned()),
            rows: vec![
                row(1, 7_200.0, None),
                row(2, 30.0, None),
                row(3, 600.0, Some("truncated at byte 12")),
            ],
            chosen: Some(1),
            show_short: false,
            with_menu: true,
            before_menu: false,
        }
    }
}

/// The Blu-ray's subtitles being taken out on a thread of their own (M6.491): taking a stream out reads the clips'
/// indexes, which from a disc drive takes minutes the first time, so the window goes on meanwhile and each stream is
/// laid as a subtitle track as it is done. Dropping it (another project opened) stops the thread.
pub(crate) struct SubtitleTaking {
    jobs: Sender<Value>,
    results: Receiver<(Value, Result<(), String>)>,
    stop: Arc<AtomicBool>,
    /// What the status bar said when the last jobs came (the import's summary), kept in front of the progress.
    before: String,
    total: usize,
    done: usize,
    added: usize,
    /// The streams not taken out or not laid.
    failed: Vec<String>,
}

impl Drop for SubtitleTaking {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl SubtitleTaking {
    /// Starts the thread, which takes the jobs out one by one as they come.
    fn start() -> Option<Self> {
        let (jobs, queue) = std::sync::mpsc::channel::<Value>();
        let (send, results) = std::sync::mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let _ = std::thread::Builder::new()
            .name("bluray-subtitles".to_owned())
            .spawn(move || {
                for job in queue.iter() {
                    if stopped.load(Ordering::Relaxed) {
                        break;
                    }
                    let go_on = || !stopped.load(Ordering::Relaxed);
                    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        // (M6.1350.)
                        let _held = disccraft_platform::at_full_speed();
                        disccraft_engine::take_bluray_subtitle(&job, &go_on)
                    }))
                    .unwrap_or_else(|_| Err("internal error".to_owned()));
                    if send.send((job, outcome)).is_err() {
                        break;
                    }
                }
            })
            .ok()?;
        Some(Self {
            jobs,
            results,
            stop,
            before: String::new(),
            total: 0,
            done: 0,
            added: 0,
            failed: Vec::new(),
        })
    }
}

/// The name of a subtitle job's stream (`jpn PG`).
fn job_name(job: &Value) -> String {
    job.get("name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

/// How the status bar names a stream that was not taken out (`name`, as its job names it): M6.736: with the reason
/// when it is a Dolby TrueHD stream without Dolby Digital in it.
fn not_taken(name: String, outcome: &Result<(), String>) -> String {
    match outcome {
        Err(reason) if reason == disccraft_engine::NO_DOLBY_DIGITAL => {
            tlf!("{stream} (no Dolby Digital in it)", stream = name)
        }
        _ => name,
    }
}

/// The streams of the disc's menu sound that `menu.importBluray` left out because a menu cannot have them (M6.1374:
/// `jpn DTS`), from its `leftOut`.
fn menu_sound_left_out(made: &Value) -> Vec<String> {
    let after = format!(" ({})", disccraft_engine::NOT_MENU_SOUND);
    made.get("leftOut")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter_map(|text| text.strip_suffix(after.as_str()))
        .map(str::to_owned)
        .collect()
}

/// M6.1527: the playlists (`00001`) whose pop-up menus the menu import does not make, as it names them in `made`.
fn popups_left_out(made: &Value) -> Vec<String> {
    let after = format!(" ({})", disccraft_engine::POPUP_NOT_MADE);
    made.get("leftOut")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter_map(|text| text.strip_suffix(after.as_str()))
        .filter_map(|text| text.strip_prefix("playlist "))
        .map(str::to_owned)
        .collect()
}

/// How the status bar names a stream the import left out (`text`, as the import does): M6.901: with the clip that has
/// not got it, in the display language.
fn left_out_text(text: &str) -> String {
    match text
        .strip_suffix(')')
        .and_then(|text| text.split_once(disccraft_engine::NOT_IN_CLIP))
    {
        Some((stream, clip)) => {
            tlf!(
                "{stream} (not in clip {clip})",
                stream = stream,
                clip = clip
            )
        }
        None => text.to_owned(),
    }
}

/// `seconds` as `H:MM:SS`.
fn length_text(seconds: f64) -> String {
    // `as` saturates; a playlist is hours long at most.
    let total = seconds.max(0.0).round() as u64;
    format!("{}:{:02}:{:02}", total / 3600, total / 60 % 60, total % 60)
}

/// The rows of a `bluray.playlists` result.
fn rows(found: &Value) -> Vec<Row> {
    found
        .get("playlists")
        .and_then(Value::as_array)
        .map(|playlists| {
            playlists
                .iter()
                .filter_map(|playlist| {
                    let number = u32::try_from(playlist.get("playlist")?.as_u64()?).ok()?;
                    let error = playlist.get("error").and_then(Value::as_str);
                    let missing = playlist
                        .get("missing")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    // M6.721 (GitHub PR #46): an Ultra HD Blu-ray's playlist is not imported.
                    let hevc = playlist
                        .get("hevc")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    let audio = playlist
                        .get("audio")
                        .and_then(Value::as_array)
                        .map(|streams| {
                            streams
                                .iter()
                                .map(|stream| {
                                    let text = |key: &str| {
                                        stream.get(key).and_then(Value::as_str).unwrap_or("")
                                    };
                                    let readable = stream
                                        .get("readable")
                                        .and_then(Value::as_bool)
                                        .unwrap_or(false);
                                    let name = format!("{} {}", text("language"), text("format"));
                                    let part = text("part");
                                    if !readable {
                                        tlf!("{stream} (not read)", stream = name)
                                    } else if part.is_empty() {
                                        name
                                    } else {
                                        tlf!("{stream} (its {part})", stream = name, part = part)
                                    }
                                })
                                .collect::<Vec<_>>()
                                .join(", ")
                        })
                        .unwrap_or_default();
                    Some(Row {
                        playlist: number,
                        seconds: playlist
                            .get("seconds")
                            .and_then(Value::as_f64)
                            .unwrap_or(0.0),
                        chapters: playlist
                            .get("chapters")
                            .and_then(Value::as_u64)
                            .unwrap_or(0),
                        clips: playlist
                            .get("clips")
                            .and_then(Value::as_array)
                            .map_or(0, Vec::len),
                        audio,
                        problem: match (error, hevc, missing) {
                            (Some(error), _, _) => Some(error.to_owned()),
                            (None, true, _) => Some(
                                tl!("HEVC video (Ultra HD Blu-ray) is not imported").to_owned(),
                            ),
                            (None, false, true) => Some(tl!("Clip files are missing").to_owned()),
                            (None, false, false) => None,
                        },
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

impl DiscCraftApp {
    /// File ▸ Import ▸ Blu-ray…: asks for the disc's drive or folder, then opens the dialog of its playlists.
    pub(crate) fn import_bluray(&mut self) {
        ask(
            FileDialog::folder().title(tl!(
                "Import from Blu-ray: choose the disc's drive or folder"
            )),
            Then::ImportBluray,
        );
    }

    /// The disc's drive or folder chosen for File ▸ Import ▸ Blu-ray….
    pub(crate) fn import_bluray_from(&mut self, folder: &std::path::Path) {
        let path = folder.to_string_lossy().into_owned();
        let Some(found) = self.run_query("bluray.playlists", json!({ "path": path })) else {
            return;
        };
        let rows = rows(&found);
        if rows.is_empty() {
            self.status = tl!("The Blu-ray has no playlists").to_owned();
            return;
        }
        self.bluray_dialog = Some(BlurayDraft {
            path,
            title: found
                .get("title")
                .and_then(Value::as_str)
                .map(str::to_owned),
            chosen: found
                .get("main")
                .and_then(Value::as_u64)
                .and_then(|main| u32::try_from(main).ok()),
            rows,
            show_short: false,
            with_menu: true,
            before_menu: false,
        });
    }

    /// Draws the dialog while it is open.
    pub(crate) fn bluray_import_window(&mut self, ui: &mut egui::Ui) {
        let Some(mut draft) = self.bluray_dialog.clone() else {
            return;
        };
        let chosen = draft.chosen.is_some();
        let answer = crate::widgets::dialog("bluray_import_dialog", tl!("Import from Blu-ray"))
            .button_if(tl!("Import"), craft_ui::sections::DialogRole::Accept, chosen)
            .button(tl!("Cancel"), craft_ui::sections::DialogRole::Cancel)
            .show(ui, |ui| {
            ui.set_width(620.0);
            if let Some(title) = &draft.title {
                ui.label(title);
            }
            ui.small(&draft.path);
            ui.add_space(crate::theme::GAP);
            let current = draft.chosen;
            let picked = crate::widgets::radio_group(ui, tl!("Blu-ray playlist"), current, |ui| {
            egui::ScrollArea::vertical()
                .max_height(320.0)
                .show(ui, |ui| {
                    egui::Grid::new("bluray_playlists")
                        .striped(true)
                        .num_columns(5)
                        .spacing([14.0, 4.0])
                        .show(ui, |ui| {
                            ui.strong(tl!("Blu-ray playlist"));
                            ui.strong(tl!("Length"));
                            ui.strong(tl!("Chapters"));
                            ui.strong(tl!("Clips"));
                            ui.strong(tl!("Sound"));
                            ui.end_row();
                            for row in &draft.rows {
                                let short = row.seconds < SHORT_SECONDS;
                                if short && !draft.show_short && draft.chosen != Some(row.playlist) {
                                    continue;
                                }
                                let usable = row.problem.is_none();
                                let _ = ui.add_enabled_ui(usable, |ui| {
                                    crate::widgets::radio(
                                        ui,
                                        Some(row.playlist),
                                        format!("{:05}", row.playlist),
                                    )
                                });
                                ui.label(length_text(row.seconds));
                                ui.label(row.chapters.to_string());
                                ui.label(row.clips.to_string());
                                match &row.problem {
                                    Some(problem) => crate::theme::status_label(
                                        ui,
                                        crate::theme::Status::Warning,
                                        problem,
                                    ),
                                    None => ui.label(&row.audio),
                                };
                                ui.end_row();
                            }
                        });
                });
            });
            if let Some(chosen) = picked {
                draft.chosen = chosen;
            }
            let _ = ui.check(
                &mut draft.show_short,
                tl!("Show playlists shorter than a minute"),
            );
            let _ = ui
                .check(&mut draft.with_menu, tl!("Make the disc's menu a menu too"))
                .tip(tl!(
                    "The first menu the disc shows becomes a menu with a button for each of its buttons that plays something, at the same place, linked to the timelines of what it plays. A draft to arrange further."
                ));
            let _ = ui.add_enabled_ui(draft.with_menu, |ui| {
                ui.check(
                    &mut draft.before_menu,
                    tl!("Also what it plays before the menu (warnings, logos)"),
                )
                .tip(tl!(
                    "What the disc plays before its menu comes in too, as timelines that it plays first, one after another, and then the menu. What the disc prohibits while they play (skipping a warning) is prohibited on them too: Timeline ▸ Set Timeline User Operations… changes that."
                ))
            });
            ui.add_space(crate::theme::TIGHT_GAP);
            ui.small(tl!(
                "The playlist's clips are laid out in order with its chapters, the sound DiscCraft reads (LPCM, AC-3) and its subtitles (PG). Encrypted discs cannot be read; a disc image is read once it is mounted as a drive."
            ));
        });
        match (answer.accepted(), draft.chosen) {
            (Some(true), Some(playlist)) => {
                self.bluray_dialog = None;
                self.finish_bluray_import(&draft.path, playlist);
                if draft.with_menu {
                    self.import_bluray_menu(&draft.path, draft.before_menu);
                }
            }
            (Some(_), _) => self.bluray_dialog = None,
            (None, _) => self.bluray_dialog = Some(draft),
        }
    }

    /// Makes the first menu the disc at `path` shows a menu of the project (M6.430), and opens it; M6.1447: with what
    /// the disc plays before it, when `before_menu`.
    fn import_bluray_menu(&mut self, path: &str, before_menu: bool) {
        let before = self.status.clone();
        let Some(made) = self.run_command(
            "menu.importBluray",
            json!({ "path": path, "subtitlesLater": true, "beforeMenu": before_menu }),
        ) else {
            self.status = format!(
                "{before} {}",
                tlf!(
                    "The disc's menu was not made: {reason}",
                    reason = self.status
                )
            );
            self.said_before_subtitles();
            return;
        };
        let ids = |key: &str| -> Vec<u64> {
            made.get(key)
                .and_then(Value::as_array)
                .map(|ids| ids.iter().filter_map(Value::as_u64).collect())
                .unwrap_or_default()
        };
        for id in ids("assets").into_iter().chain(ids("timelines")) {
            self.place_new_item(id);
        }
        let Some(menu) = made.get("menu").and_then(Value::as_u64) else {
            return;
        };
        self.place_new_item(menu);
        self.select(Selection::Menu(disccraft_project::MenuId(menu)));
        let buttons = made.get("buttons").and_then(Value::as_u64).unwrap_or(0);
        // M6.1374: the disc's menu sound that a menu cannot have (DTS, Dolby TrueHD), which the import leaves out.
        let sound = menu_sound_left_out(&made);
        let said = if sound.is_empty() {
            tlf!("Its menu: {buttons} buttons.", buttons = buttons)
        } else {
            tlf!(
                "Its menu: {buttons} buttons, without its sound ({streams}): a menu's sound is LPCM or Dolby Digital.",
                buttons = buttons,
                streams = sound.join(", ")
            )
        };
        // M6.1527: and the pop-up menus of its titles, which are not made.
        let popups = popups_left_out(&made);
        let said = if popups.is_empty() {
            said
        } else {
            let not_made = tlf!(
                "The pop-up menus of its titles were not made (playlist {playlists}).",
                playlists = popups.join(", ")
            );
            format!("{said} {not_made}")
        };
        self.status = format!("{before} {said}");
        self.take_subtitles_later(&made);
    }

    /// Makes the timeline of `playlist` of the disc at `path`, and selects it.
    fn finish_bluray_import(&mut self, path: &str, playlist: u32) {
        let Some(imported) = self.run_command(
            "timeline.importBluray",
            json!({ "path": path, "playlist": playlist, "subtitlesLater": true }),
        ) else {
            return;
        };
        let assets: Vec<u64> = imported
            .get("assets")
            .and_then(Value::as_array)
            .map(|ids| ids.iter().filter_map(Value::as_u64).collect())
            .unwrap_or_default();
        for id in &assets {
            self.place_new_item(*id);
        }
        let Some(timeline) = imported.get("timeline").and_then(Value::as_u64) else {
            return;
        };
        self.place_new_item(timeline);
        self.select(Selection::Timeline(TimelineId(timeline)));
        let count = |key: &str| imported.get(key).and_then(Value::as_u64).unwrap_or(0);
        // The sound and the subtitle streams left out (M6.491: a DVD's PG subtitles, for now).
        let left_out: Vec<String> = ["audioLeftOut", "subtitlesLeftOut"]
            .iter()
            .filter_map(|key| imported.get(*key).and_then(Value::as_array))
            .flatten()
            .filter_map(Value::as_str)
            .map(left_out_text)
            .collect();
        self.status = if left_out.is_empty() {
            tlf!(
                "Imported playlist {playlist} of the Blu-ray: {clips} clips, {chapters} chapters, {tracks} audio tracks",
                playlist = format!("{playlist:05}"),
                clips = count("clips"),
                chapters = count("chapters"),
                tracks = count("audioTracks")
            )
        } else {
            tlf!(
                "Imported playlist {playlist} of the Blu-ray: {clips} clips, {chapters} chapters, {tracks} audio tracks (left out: {streams})",
                playlist = format!("{playlist:05}"),
                clips = count("clips"),
                chapters = count("chapters"),
                tracks = count("audioTracks"),
                streams = left_out.join(", ")
            )
        };
        self.take_subtitles_later(&imported);
    }

    /// Takes the subtitle streams of an import (its `subtitleJobs`) out on a thread of their own (M6.491). M6.1473: what
    /// the status bar says now stays before how far they are, and before what came in when they are done, also when this
    /// import has none (the disc's menu imported after its timeline, whose subtitles are being taken out: its words were
    /// lost when they were done).
    fn take_subtitles_later(&mut self, imported: &Value) {
        let jobs: Vec<Value> = imported
            .get("subtitleJobs")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if jobs.is_empty() {
            self.said_before_subtitles();
            return;
        }
        if self.bluray_subtitles.is_none() {
            self.bluray_subtitles = SubtitleTaking::start();
        }
        let before = self.status.clone();
        let Some(taking) = self.bluray_subtitles.as_mut() else {
            let names: Vec<String> = jobs.iter().map(job_name).collect();
            self.status = tlf!(
                "{before} Not taken out of the Blu-ray: {streams}",
                before = before,
                streams = names.join(", ")
            );
            return;
        };
        taking.before = before;
        for job in jobs {
            let name = job_name(&job);
            if taking.jobs.send(job).is_ok() {
                taking.total += 1;
            } else {
                taking.failed.push(name);
            }
        }
    }

    /// M6.1473: what the status bar says now goes before how far the subtitles being taken out are, and what came in.
    fn said_before_subtitles(&mut self) {
        if let Some(taking) = self.bluray_subtitles.as_mut() {
            taking.before = self.status.clone();
        }
    }

    /// Lays each subtitle stream taken out as a subtitle track of its timeline; meanwhile shows how far it is.
    pub(crate) fn poll_bluray_subtitles(&mut self, ctx: &egui::Context) {
        let Some(taking) = self.bluray_subtitles.as_ref() else {
            return;
        };
        let mut finished = Vec::new();
        let gone = loop {
            match taking.results.try_recv() {
                Ok(result) => finished.push(result),
                Err(TryRecvError::Empty) => break false,
                Err(TryRecvError::Disconnected) => break true,
            }
        };
        let mut added = 0usize;
        let mut failed = Vec::new();
        for (job, outcome) in finished {
            let name = job_name(&job);
            let laid = match &outcome {
                Ok(()) => self.run_command("timeline.addBluraySubtitle", json!({ "job": job })),
                Err(_) => None,
            };
            match laid.and_then(|laid| laid.get("asset").and_then(Value::as_u64)) {
                Some(asset) => {
                    self.place_new_item(asset);
                    added += 1;
                }
                None => failed.push(not_taken(name, &outcome)),
            }
        }
        let Some(taking) = self.bluray_subtitles.as_mut() else {
            return;
        };
        taking.done += added + failed.len();
        taking.added += added;
        taking.failed.extend(failed);
        if taking.done < taking.total && !gone {
            self.status = tlf!(
                "{before} Taking the subtitles and sound out of the Blu-ray: {done} of {total}",
                before = taking.before,
                done = taking.done,
                total = taking.total
            );
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
            return;
        }
        if taking.done < taking.total {
            // The thread is gone without the rest.
            taking.failed.push(tl!("the rest").to_owned());
        }
        let before = std::mem::take(&mut taking.before);
        let added = taking.added;
        let failed = std::mem::take(&mut taking.failed);
        self.bluray_subtitles = None;
        self.status = if failed.is_empty() {
            tlf!(
                "{before} Tracks added from the Blu-ray: {count}",
                before = before,
                count = added
            )
        } else {
            tlf!(
                "{before} Tracks added from the Blu-ray: {count} (not taken out: {streams})",
                before = before,
                count = added,
                streams = failed.join(", ")
            )
        };
    }
}

#[cfg(test)]
#[allow(clippy::indexing_slicing)]
mod tests {
    use super::{left_out_text, length_text, not_taken, rows};
    use crate::i18n::{tl, tlf};
    use serde_json::json;

    #[test]
    fn the_playlists_are_listed_from_the_engines_answer() {
        assert_eq!(length_text(11_276.499), "3:07:56");
        assert_eq!(length_text(59.6), "0:01:00");
        let listed = rows(&json!({
            "playlists": [
                {"playlist": 1, "seconds": 11276.5, "chapters": 48, "clips": ["00001", "00002"],
                 "audio": [{"language": "jpn", "format": "LPCM", "readable": true},
                           {"language": "jpn", "format": "DTS-HD MA", "readable": false}],
                 "subtitles": ["jpn"], "missing": false},
                {"playlist": 2, "seconds": 10.0, "chapters": 1, "clips": ["00009"], "audio": [], "missing": true},
                {"playlist": 3, "error": "truncated at byte 12"},
                {"playlist": 4, "seconds": 60.0, "chapters": 1, "clips": ["00004"], "audio": [], "missing": false,
                 "hevc": true},
                {"playlist": 5, "seconds": 600.0, "chapters": 1, "clips": ["00005"],
                 "audio": [{"language": "eng", "format": "Dolby TrueHD", "readable": true, "part": "Dolby Digital"}],
                 "missing": false},
            ]
        }));
        assert_eq!(listed.len(), 5);
        assert_eq!(listed[0].clips, 2);
        assert!(listed[0].audio.starts_with("jpn LPCM, jpn DTS-HD MA"));
        assert!(listed[0].problem.is_none());
        assert!(listed[1].problem.is_some());
        assert_eq!(listed[2].problem.as_deref(), Some("truncated at byte 12"));
        // M6.721: an Ultra HD Blu-ray's playlist says why it is not imported.
        assert_eq!(
            listed[3].problem.as_deref(),
            Some(tl!("HEVC video (Ultra HD Blu-ray) is not imported"))
        );
        // M6.736: a Dolby TrueHD stream is read for its Dolby Digital.
        assert_eq!(
            listed[4].audio,
            tlf!(
                "{stream} (its {part})",
                stream = "eng Dolby TrueHD",
                part = "Dolby Digital"
            )
        );
        assert!(listed[4].problem.is_none());
    }

    /// M6.736: a Dolby TrueHD stream without Dolby Digital in it is named with that reason when it is not taken out;
    /// another stream by its name alone.
    #[test]
    fn a_truehd_stream_without_dolby_digital_says_why() {
        let name = || "jpn Dolby TrueHD".to_owned();
        let none = Err(disccraft_engine::NO_DOLBY_DIGITAL.to_owned());
        assert_eq!(
            not_taken(name(), &none),
            tlf!(
                "{stream} (no Dolby Digital in it)",
                stream = "jpn Dolby TrueHD"
            )
        );
        assert_ne!(not_taken(name(), &none), name());
        assert_eq!(not_taken(name(), &Err("unreadable".to_owned())), name());
        assert_eq!(not_taken(name(), &Ok(())), name());
    }

    /// M6.901: a stream a clip has not got is named with that clip.
    #[test]
    fn a_stream_not_in_a_clip_says_which() {
        let text = format!("jpn DTS{}00002)", disccraft_engine::NOT_IN_CLIP);
        assert_eq!(
            left_out_text(&text),
            tlf!(
                "{stream} (not in clip {clip})",
                stream = "jpn DTS",
                clip = "00002"
            )
        );
        assert_eq!(left_out_text("jpn PG"), "jpn PG");
    }

    /// M6.1374: the disc's menu sound a menu cannot have is told from the rest of what the import left out.
    #[test]
    fn the_menu_sound_left_out_is_told() {
        let sound = |name: &str| format!("{name} ({})", disccraft_engine::NOT_MENU_SOUND);
        let made = json!({
            "leftOut": ["button 3", sound("jpn DTS"), "playlist 00002: unreadable", sound("eng Dolby TrueHD")]
        });
        assert_eq!(
            super::menu_sound_left_out(&made),
            ["jpn DTS", "eng Dolby TrueHD"]
        );
        assert!(super::menu_sound_left_out(&json!({ "leftOut": ["button 3"] })).is_empty());
        assert!(super::menu_sound_left_out(&json!({})).is_empty());
    }

    /// M6.1527: the playlists whose pop-up menus the import does not make are told from the rest of what it left out.
    #[test]
    fn the_pop_up_menus_left_out_are_told() {
        let popup =
            |playlist: &str| format!("playlist {playlist} ({})", disccraft_engine::POPUP_NOT_MADE);
        let made = json!({
            "leftOut": [popup("00001"), "button 3", "playlist 00002: unreadable", popup("00004")]
        });
        assert_eq!(super::popups_left_out(&made), ["00001", "00004"]);
        assert!(super::popups_left_out(&json!({ "leftOut": ["button 3"] })).is_empty());
        assert!(super::popups_left_out(&json!({})).is_empty());
    }

    /// The texts painted in a frame and where.
    fn texts(shape: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
        match shape {
            egui::Shape::Text(text) => out.push((
                text.galley.text().to_owned(),
                text.galley.rect.translate(text.pos.to_vec2()),
            )),
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| texts(shape, out)),
            _ => {}
        }
    }

    /// M6.615: the dialog lists the playlists (a short one only when asked, one that cannot be read marked), a
    /// click chooses one, and Import with a disc that is not there says why in the status bar and closes the dialog
    /// (the disc's menu too). The coverage had never reached the dialog: the sweep has no Blu-ray. M6.1447: a click
    /// asks for what the disc plays before its menu too.
    #[test]
    fn the_dialog_lists_chooses_and_imports_a_playlist() {
        use super::{BlurayDraft, Row};
        use crate::i18n::{tl, tlf};
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let mut app = crate::DiscCraftApp::new(&ctx);
        let missing =
            std::env::temp_dir().join(format!("disccraft-no-bluray-{}", std::process::id()));
        let row = |playlist: u32, seconds: f64, problem: Option<&str>| Row {
            playlist,
            seconds,
            chapters: 3,
            clips: 1,
            audio: "jpn LPCM".to_owned(),
            problem: problem.map(str::to_owned),
        };
        app.bluray_dialog = Some(BlurayDraft {
            path: missing.to_string_lossy().into_owned(),
            title: Some("Disc Title".to_owned()),
            rows: vec![
                row(1, 7_200.0, None),
                row(2, 30.0, None),
                row(3, 600.0, Some("truncated at byte 12")),
            ],
            chosen: Some(1),
            show_short: false,
            with_menu: true,
            before_menu: false,
        });
        let time = std::cell::Cell::new(0.0);
        let frame = |app: &mut crate::DiscCraftApp, events: Vec<egui::Event>| {
            time.set(time.get() + 0.1);
            let input = egui::RawInput {
                events,
                time: Some(time.get()),
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200.0, 900.0),
                )),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| app.bluray_import_window(ui));
            output.textures_delta.clear();
            let mut painted = Vec::new();
            output
                .shapes
                .iter()
                .for_each(|clipped| texts(&clipped.shape, &mut painted));
            painted
        };
        let press = |at: egui::Pos2, pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let click = |app: &mut crate::DiscCraftApp, shown: &[(String, egui::Rect)], text: &str| {
            let at = shown
                .iter()
                .find(|(painted, _)| painted == text)
                .map(|(_, rect)| rect.center());
            assert!(at.is_some(), "no {text} in {shown:?}");
            let at = at.unwrap_or_default();
            let _ = frame(app, vec![egui::Event::PointerMoved(at), press(at, true)]);
            let _ = frame(app, vec![press(at, false)]);
            frame(app, Vec::new())
        };
        let _ = frame(&mut app, Vec::new());
        let shown = frame(&mut app, Vec::new());
        let has = |shown: &[(String, egui::Rect)], text: &str| {
            shown.iter().any(|(painted, _)| painted == text)
        };
        assert!(has(&shown, "Disc Title"), "{shown:?}");
        assert!(has(&shown, "00001") && has(&shown, "00003"), "{shown:?}");
        assert!(has(&shown, "truncated at byte 12"), "{shown:?}");
        assert!(
            !has(&shown, "00002"),
            "the short playlist is hidden: {shown:?}"
        );
        let shown = click(
            &mut app,
            &shown,
            tl!("Show playlists shorter than a minute"),
        );
        assert!(has(&shown, "00002"), "{shown:?}");
        let shown = click(&mut app, &shown, "00002");
        assert_eq!(
            app.bluray_dialog.as_ref().and_then(|draft| draft.chosen),
            Some(2)
        );
        // M6.1447: what the disc plays before its menu, with the menu.
        let shown = click(
            &mut app,
            &shown,
            tl!("Also what it plays before the menu (warnings, logos)"),
        );
        assert_eq!(
            app.bluray_dialog.as_ref().map(|draft| draft.before_menu),
            Some(true)
        );
        let _ = click(&mut app, &shown, tl!("Import"));
        assert!(app.bluray_dialog.is_none());
        // The status says why (the words around the reason, in whichever language).
        let said = tlf!("The disc's menu was not made: {reason}", reason = "\u{1}");
        for part in said
            .split('\u{1}')
            .map(str::trim)
            .filter(|part| !part.is_empty())
        {
            assert!(app.status.contains(part), "{part:?} in {}", app.status);
        }
    }

    /// M6.615: the subtitle streams are taken out on a thread of their own; one that cannot be taken out is named in
    /// the status bar when they are all done, and the thread's state is let go.
    #[test]
    fn a_subtitle_stream_not_taken_out_is_named() {
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let mut app = crate::DiscCraftApp::new(&ctx);
        app.status = "Imported.".to_owned();
        app.take_subtitles_later(&json!({ "subtitleJobs": [{ "name": "jpn PG" }] }));
        assert!(app.bluray_subtitles.is_some());
        let started = std::time::Instant::now();
        while app.bluray_subtitles.is_some()
            && started.elapsed() < disccraft_test_support::LONGEST_WAIT
        {
            app.poll_bluray_subtitles(&ctx);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(app.bluray_subtitles.is_none(), "{}", app.status);
        assert!(app.status.starts_with("Imported."), "{}", app.status);
        assert!(app.status.contains("jpn PG"), "{}", app.status);
        // No jobs: nothing starts.
        app.take_subtitles_later(&json!({ "subtitleJobs": [] }));
        assert!(app.bluray_subtitles.is_none());
    }

    /// A Blu-ray Disc folder built in `dir` (SD, MPEG-2 that goes on as it is), as File ▸ Import ▸ Blu-ray… finds one: a
    /// second of video with Japanese sound and subtitles, a chapter at its middle, and a menu with a button that plays
    /// it, the disc's first play.
    fn built_disc(dir: &std::path::Path) -> std::path::PathBuf {
        use disccraft_mpeg2venc::encoder::{Encoder, EncoderConfig, Format};
        use disccraft_project::{AudioTrack, DiscKind, Link, MenuId, Project, SubtitleTrack, Tick};
        let mut encoder = Encoder::new(EncoderConfig {
            standard: disccraft_mpeg2venc::Standard::Ntsc,
            gop_size: 15,
            bitrate: 4_000_000,
            max_bitrate: 8_000_000,
            wide: true,
            format: Format::Sd,
            pulldown: false,
        })
        .unwrap();
        let samples = 720 * 480;
        let mut video = Vec::new();
        for n in 0..30_u8 {
            let frame = disccraft_mpeg2venc::Frame420 {
                width: 720,
                height: 480,
                y: vec![60 + n * 4; samples],
                cb: vec![110; samples / 4],
                cr: vec![150; samples / 4],
            };
            video.extend(encoder.encode_frame(&frame).unwrap());
        }
        video.extend(encoder.finish());
        let video_file = dir.join("video.m2v");
        std::fs::write(&video_file, video).unwrap();
        // A second of a quiet stereo sound at 48 kHz.
        let bytes = 48_000_u32 * 4;
        let mut wav = b"RIFF".to_vec();
        wav.extend((36 + bytes).to_le_bytes());
        wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
        wav.extend(48_000_u32.to_le_bytes());
        wav.extend((48_000_u32 * 4).to_le_bytes());
        wav.extend(b"\x04\0\x10\0data");
        wav.extend(bytes.to_le_bytes());
        wav.resize(44 + bytes as usize, 0);
        let sound = dir.join("sound.wav");
        std::fs::write(&sound, wav).unwrap();
        let srt = dir.join("ja.srt");
        std::fs::write(&srt, "1\n00:00:00,200 --> 00:00:00,800\nOne\n\n").unwrap();
        let mut project = Project::default();
        project.settings.kind = DiscKind::BluRay;
        project.settings.widescreen = true;
        let asset = project.add_asset(&video_file).unwrap();
        let timeline = project
            .add_timeline(asset, Some("Main".to_owned()))
            .unwrap();
        let audio = project.add_asset(&sound).unwrap();
        let subtitles = project.add_asset(&srt).unwrap();
        let found = project.timeline_mut(timeline).unwrap();
        found.audio.push(AudioTrack {
            language: "ja".to_owned(),
            ..AudioTrack::of(audio)
        });
        found.subtitles.push(SubtitleTrack {
            stream: 0,
            asset: subtitles,
            language: "ja".to_owned(),
            group: 0,
            spans: Vec::new(),
        });
        // (Half a second: 15 NTSC frames.)
        project
            .add_chapter(timeline, Tick(15 * 8_475_667_200), None)
            .unwrap();
        let mut session = disccraft_engine::Session::new();
        session.project = project;
        let menu = session
            .execute("menu.create", &json!({ "name": "Start" }))
            .unwrap()["menu"]
            .as_u64()
            .unwrap();
        let _ = session
            .execute(
                "menu.addButton",
                &json!({ "menu": menu, "label": "Play", "target": { "timeline": timeline.0, "chapter": 0 } }),
            )
            .unwrap();
        session.project.settings.first_play = Link::Menu {
            id: MenuId(menu),
            button: None,
        };
        let out = dir.join("disc");
        let built = disccraft_build::build(
            &session.project,
            &disccraft_build::BuildOptions {
                output: disccraft_build::OutputKind::Folder,
                path: out.clone(),
                cache: Some(dir.join("cache")),
                audio_language: Some("ja".to_owned()),
                project_cache: None,
            },
        );
        assert!(built.is_ok(), "{built:?}");
        out
    }

    /// The rows of the dialog for [`built_disc`]: its playlist, chosen; the playlist's number.
    fn the_disc_listed(draft: &super::BlurayDraft) -> u32 {
        // The timeline's playlist, and the menu's of a frame (short: not listed unless asked).
        assert_eq!(draft.rows.len(), 2, "{draft:?}");
        let row = &draft.rows[0];
        assert_eq!(draft.chosen, Some(row.playlist));
        assert!(draft.rows[1].seconds < super::SHORT_SECONDS && !draft.show_short);
        assert!(row.problem.is_none(), "{row:?}");
        assert_eq!(row.chapters, 2, "{row:?}");
        assert!((row.seconds - 1.0).abs() < 0.05, "{row:?}");
        assert!(row.audio.contains("LPCM"), "{row:?}");
        assert!(draft.with_menu && !draft.before_menu);
        row.playlist
    }

    /// Undoes the steps `app`'s session made since it had made `made`: a project with nothing in it.
    fn undone_to_nothing(app: &mut crate::DiscCraftApp, made: u64) {
        let steps = usize::try_from(app.session.steps_made() - made).unwrap();
        assert!(steps >= 1, "{:?}", app.session.undo_labels());
        for _ in 0..steps {
            app.undo();
        }
        let project = &app.session.project;
        assert!(
            project.timelines.is_empty() && project.menus.is_empty() && project.assets.is_empty(),
            "{:?} {:?}",
            project.timelines.keys().collect::<Vec<_>>(),
            project.assets.keys().collect::<Vec<_>>()
        );
    }

    /// Draws File ▸ Import ▸ Blu-ray…'s dialog of `app` and clicks its **Import**.
    fn click_import(ctx: &egui::Context, app: &mut crate::DiscCraftApp) {
        let time = std::cell::Cell::new(0.0);
        let frame = |app: &mut crate::DiscCraftApp, events: Vec<egui::Event>| {
            time.set(time.get() + 0.1);
            let input = egui::RawInput {
                events,
                time: Some(time.get()),
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200.0, 900.0),
                )),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| app.bluray_import_window(ui));
            output.textures_delta.clear();
            let mut painted = Vec::new();
            output
                .shapes
                .iter()
                .for_each(|clipped| texts(&clipped.shape, &mut painted));
            painted
        };
        let _ = frame(app, Vec::new());
        let shown = frame(app, Vec::new());
        let at = shown
            .iter()
            .find(|(painted, _)| painted == tl!("Import"))
            .map(|(_, rect)| rect.center())
            .expect("Import in the dialog");
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let _ = frame(app, vec![egui::Event::PointerMoved(at), press(true)]);
        let _ = frame(app, vec![press(false)]);
    }

    /// Waits for the subtitles of an import to be taken out and laid as tracks.
    fn subtitles_laid(ctx: &egui::Context, app: &mut crate::DiscCraftApp) {
        assert!(app.bluray_subtitles.is_some(), "{}", app.status);
        let started = std::time::Instant::now();
        while app.bluray_subtitles.is_some()
            && started.elapsed() < disccraft_test_support::LONGEST_WAIT
        {
            app.poll_bluray_subtitles(ctx);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(app.bluray_subtitles.is_none(), "{}", app.status);
    }

    /// M6.1473: File ▸ Import ▸ Blu-ray… from end to end, without a window: the disc's folder chosen, the dialog lists its
    /// playlist and chooses it, **Import** makes the timeline (its clip, its chapters, its sound in its language) and, as
    /// **Make the disc's menu a menu too** is on, the menu with its button linked to that timeline; the subtitles come
    /// out on their thread afterwards and are laid as a track, and the status bar says what came in. The project is then
    /// as the check finds no error in, and one Undo of each step takes it back.
    #[test]
    fn a_blu_ray_folder_is_imported_with_its_menu_and_subtitles() {
        use crate::app::Selection;
        use disccraft_project::Link;
        let dir = disccraft_test_support::TempDir::new("bluray-import-ui").unwrap();
        let disc = built_disc(dir.path());
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let mut app = crate::DiscCraftApp::new(&ctx);
        let _ = app.run_command("file.new", json!({ "kind": "bluRay" }));
        // The subtitles taken out go beside the project.
        app.session.path = Some(dir.path().join("imported.dcproj"));
        app.import_bluray_from(&disc);
        let draft = app.bluray_dialog.clone().expect("the dialog");
        let playlist = the_disc_listed(&draft);
        let made = app.session.steps_made();
        click_import(&ctx, &mut app);
        assert!(app.bluray_dialog.is_none(), "{}", app.status);
        // The timeline, and then the menu, chosen.
        let project = &app.session.project;
        assert_eq!(project.timelines.len(), 1, "{}", app.status);
        let timeline = project.timelines.values().next().unwrap();
        let id = timeline.id;
        assert_eq!(timeline.chapters.len(), 2, "{:?}", timeline.chapters);
        assert_eq!(timeline.audio.len(), 1);
        assert_eq!(timeline.audio[0].language, "ja");
        assert_eq!(project.menus.len(), 1, "{}", app.status);
        let menu = project.menus.values().next().unwrap();
        assert_eq!(menu.buttons.len(), 1, "{:?}", menu.buttons);
        assert_eq!(
            menu.buttons[0].link,
            Link::Timeline { id, chapter: 0 },
            "the button plays the timeline"
        );
        assert_eq!(app.selection, Selection::Menu(menu.id));
        let said = tlf!(
            "Imported playlist {playlist} of the Blu-ray: {clips} clips, {chapters} chapters, {tracks} audio tracks",
            playlist = format!("{playlist:05}"),
            clips = 1,
            chapters = 2,
            tracks = 1
        );
        assert!(app.status.starts_with(&said), "{}", app.status);
        assert!(
            app.status
                .contains(&tlf!("Its menu: {buttons} buttons.", buttons = 1)),
            "{}",
            app.status
        );
        // The subtitles, on their thread.
        subtitles_laid(&ctx, &mut app);
        let tracks = tlf!(
            "{before} Tracks added from the Blu-ray: {count}",
            before = "",
            count = 1
        );
        assert!(app.status.ends_with(tracks.trim()), "{}", app.status);
        assert!(app.status.starts_with(&said), "{}", app.status);
        // (It lost the menu's words.)
        assert!(
            app.status
                .contains(&tlf!("Its menu: {buttons} buttons.", buttons = 1)),
            "{}",
            app.status
        );
        let timeline = app.session.project.timeline(id).unwrap();
        assert_eq!(timeline.subtitles.len(), 1, "{}", app.status);
        assert_eq!(timeline.subtitles[0].language, "ja");
        // A project the check finds whole.
        let errors: Vec<_> = app
            .session
            .project
            .check()
            .into_iter()
            .filter(|problem| problem.severity == disccraft_project::Severity::Error)
            .collect();
        assert!(errors.is_empty(), "{errors:?}");
        // The steps it made, undone: an empty project again.
        undone_to_nothing(&mut app, made);
    }
}
