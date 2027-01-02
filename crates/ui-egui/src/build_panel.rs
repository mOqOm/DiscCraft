use crate::app::DiscCraftApp;
use crate::i18n::{tl, tlf};
use crate::widgets::CraftWidgets as _;

use disccraft_build::{BuildOptions, BuildReport, OutputKind, STEP_IMAGE, build_with_progress};
use disccraft_project::Project;
use disccraft_vm::{DiscFiles, Report, explore, load_video_ts_from};

use crate::file_dialogs::{Then, ask};
use craft_dialogs::FileDialog;
use egui::{self, Ui};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum BuildState {
    #[default]
    Idle,
    Running,
    Finished,
}

#[derive(Default)]
pub(crate) struct BuildJob {
    pub(crate) state: BuildState,
    pub(crate) result: Option<Result<BuildReport, String>>,
    rx: Option<Receiver<Result<BuildReport, String>>>,
    pub(crate) output_kind: Option<OutputKind>,
    /// What the running build last said it was doing: the step (a media name, or `STEP_IMAGE`) and how far (0 to 1).
    progress: Arc<Mutex<Option<(String, f32)>>>,
    /// M6.497: every step that is running (transcodes run side by side), in the order they began, each with how far
    /// it is and when it last said so; a step goes when it reaches 1.
    steps: Arc<Mutex<Vec<(String, f32, Instant)>>>,
    /// When the running build started.
    started: Option<Instant>,
    /// M6.497: Cancel was pressed; the build stops at its next picture or chunk.
    pub(crate) cancelling: bool,
}

/// A step that has said nothing for this long is not shown as running (one that never reported its end).
const STEP_SILENT_SECONDS: u64 = 60;

impl BuildJob {
    pub(crate) fn begin(&mut self) {
        self.state = BuildState::Running;
        self.result = None;
        self.rx = None;
        self.started = Some(Instant::now());
        self.progress = Arc::new(Mutex::new(None));
        self.steps = Arc::new(Mutex::new(Vec::new()));
        self.cancelling = false;
    }

    /// M6.497: the steps that are running, each with how far it is (0 to 1), in the order they began.
    pub(crate) fn running_steps(&self) -> Vec<(String, f32)> {
        self.steps
            .lock()
            .map(|steps| {
                steps
                    .iter()
                    .filter(|(_, _, heard)| heard.elapsed().as_secs() < STEP_SILENT_SECONDS)
                    .map(|(step, fraction, _)| (step.clone(), *fraction))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The running build's step and how far it is, if it has said.
    pub(crate) fn current_progress(&self) -> Option<(String, f32)> {
        self.progress.lock().ok().and_then(|guard| guard.clone())
    }

    /// How long the running build has taken, in whole seconds.
    pub(crate) fn elapsed_seconds(&self) -> u64 {
        self.started
            .map_or(0, |started| started.elapsed().as_secs())
    }

    pub(crate) fn finish(&mut self, result: Result<BuildReport, String>) {
        self.state = BuildState::Finished;
        self.result = Some(result);
        self.rx = None;
    }

    pub(crate) fn is_running(&self) -> bool {
        self.state == BuildState::Running
    }

    /// M6.688: whether the job runs on a thread of its own (the stop request is the whole process's).
    pub(crate) fn on_thread(&self) -> bool {
        self.is_running() && self.rx.is_some()
    }

    pub(crate) fn start<F>(
        &mut self,
        project: Project,
        options: BuildOptions,
        runner: F,
        background: bool,
    ) where
        F: FnOnce(
                &Project,
                &BuildOptions,
                &mut dyn FnMut(&str, f32),
            ) -> Result<BuildReport, String>
            + Send
            + 'static,
    {
        self.begin();
        self.output_kind = Some(options.output);
        let shared = Arc::clone(&self.progress);
        let steps = Arc::clone(&self.steps);
        let mut report = move |step: &str, fraction: f32| {
            let fraction = fraction.clamp(0.0, 1.0);
            if let Ok(mut guard) = shared.lock() {
                *guard = Some((step.to_owned(), fraction));
            }
            if let Ok(mut steps) = steps.lock() {
                note_step(&mut steps, step, fraction, Instant::now());
            }
        };

        // M6.1350: held by the work itself, for exactly as long as it goes on: cancelled, failed or stopped by a panic too.
        let work = move || {
            let _held = disccraft_platform::at_full_speed();
            runner(&project, &options, &mut report)
        };

        if background {
            let (tx, rx) = channel();
            self.rx = Some(rx);

            let _ = thread::spawn(move || {
                let _ = tx.send(work());
            });
        } else {
            self.finish(work());
        }
    }

    pub(crate) fn poll(&mut self) -> Option<Result<BuildReport, String>> {
        let outcome = if let Some(rx) = &self.rx {
            match rx.try_recv() {
                Ok(result) => Some(result),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => {
                    Some(Err(tl!("The build thread ended").to_string()))
                }
            }
        } else {
            None
        };

        if let Some(result) = &outcome {
            self.finish(result.clone());
        }

        outcome
    }
}

/// Notes in `steps` that `step` is `fraction` of the way at `now`: a new step is added at the end, a known one
/// updated, and one that reached 1 taken off. (M6.1671: a step encoded again to keep to its bit rate is the same step,
/// told as being encoded again.)
fn note_step(steps: &mut Vec<(String, f32, Instant)>, step: &str, fraction: f32, now: Instant) {
    let (name, _) = step_of(step);
    let found = steps
        .iter()
        .position(|(known, _, _)| step_of(known).0 == name);
    match (found, fraction >= 1.0) {
        (Some(index), true) => {
            let _ = steps.remove(index);
        }
        (Some(index), false) => {
            if let Some(entry) = steps.get_mut(index) {
                if entry.0 != step {
                    step.clone_into(&mut entry.0);
                }
                entry.1 = fraction;
                entry.2 = now;
            }
        }
        (None, true) => {}
        (None, false) => steps.push((step.to_owned(), fraction, now)),
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Usage {
    pub(crate) estimated_bytes: u64,
    pub(crate) capacity_bytes: u64,
    /// ROM コンテンツ（映像のそばに置くファイル）のバイト数。
    pub(crate) rom_bytes: u64,
    /// タイムラインごとのエンコード後のサイズの見積もり（バイト）。
    pub(crate) timelines: std::collections::BTreeMap<u64, u64>,
    /// M6.930: the menus and the subtitles (parts of `estimated_bytes`).
    pub(crate) menu_bytes: u64,
    pub(crate) subtitle_bytes: u64,
    /// M6.498: what multiplexing adds to the streams (part of `estimated_bytes`).
    pub(crate) mux_bytes: u64,
    /// M6.1694: what the file system and the navigation files take (part of `estimated_bytes`).
    pub(crate) file_system_bytes: u64,
    /// M6.498: a DVD9's layers at a manual layer break: (layer 0, the most layer 0 holds, layer 1), in bytes.
    pub(crate) layers: Option<(u64, u64, u64)>,
    /// M6.1357: about what each clip of each timeline takes, by the timeline's id (the Encoded of a clip's sheet).
    pub(crate) clips: std::collections::BTreeMap<u64, ClipSizes>,
    /// M6.1616: what the rates are lowered to take off the disc after a build that came out too large (0: the usual rates).
    pub(crate) fitted_bytes: u64,
}

/// M6.1357: about what the clips of a timeline take on the disc, in bytes (`None`: its file cannot be read).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ClipSizes {
    /// The video clips, in their order.
    pub(crate) videos: Vec<Option<u64>>,
    /// Each audio track's clips, by their numbers on it.
    pub(crate) audio: Vec<Vec<Option<u64>>>,
}

#[derive(Clone, Debug)]
pub(crate) struct ProblemView {
    pub(crate) severity: String,
    /// Stable problem code from `project.check` (e.g. "endActionNotSet").
    pub(crate) code: String,
    pub(crate) message: String,
}

/// The question a build asks when the project has problems ([`DiscCraftApp::request_build`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct BuildPrompt {
    /// What will stop the build, by item.
    pub(crate) stops: Vec<crate::check_window::CheckRow>,
    /// The names of the items left off the disc.
    pub(crate) left_off: Vec<String>,
}

/// The most items a dialog of the build names.
const MOST_NAMED: usize = 8;

/// The names of items, for a sentence: the first ones of many.
pub(crate) fn names_text(names: &[String]) -> String {
    let shown: Vec<&str> = names.iter().take(MOST_NAMED).map(String::as_str).collect();
    let shown = shown.join(", ");
    match names.len().saturating_sub(MOST_NAMED) {
        0 => shown,
        more => tlf!("{names} and {n} more", names = shown, n = more),
    }
}

/// Lists what stops a build: each item's name and what is wrong with it.
pub(crate) fn stop_rows(ui: &mut Ui, rows: &[crate::check_window::CheckRow]) {
    rows_as(ui, rows, crate::theme::Status::Error);
}

/// M6.1398: lists what a build found that a player may not play right, the disc made all the same: as [`stop_rows`].
pub(crate) fn warning_rows(ui: &mut Ui, rows: &[crate::check_window::CheckRow]) {
    rows_as(ui, rows, crate::theme::Status::Warning);
}

/// Each item's name of `rows` and what is wrong with it, shown as `status`.
fn rows_as(ui: &mut Ui, rows: &[crate::check_window::CheckRow], status: crate::theme::Status) {
    for row in rows.iter().take(MOST_NAMED) {
        let problems: Vec<&str> = row.problems.iter().map(|(_, text)| text.as_str()).collect();
        let text = format!("{}: {}", row.name, problems.join(" "));
        crate::theme::status_label(ui, status, text);
    }
    let more = rows.len().saturating_sub(MOST_NAMED);
    if more > 0 {
        ui.label(tlf!("and {n} more", n = more));
    }
}

#[derive(Clone, Debug)]
pub(crate) struct SimulateSummary {
    pub(crate) chapters: Vec<String>,
    pub(crate) dead_ends: Vec<String>,
    pub(crate) loops: Vec<String>,
}

impl SimulateSummary {
    pub(crate) fn from_report(report: &Report) -> Self {
        Self {
            chapters: report
                .chapters_reached
                .iter()
                .map(|(title, chapter)| {
                    tlf!(
                        "Title {title} chapter {chapter}",
                        title = title,
                        chapter = chapter
                    )
                })
                .collect(),
            dead_ends: report.dead_ends.clone(),
            loops: report.loops.clone(),
        }
    }
}

pub(crate) fn parse_usage(value: &Value) -> Option<Usage> {
    let object = value.as_object()?;

    let estimated_bytes = get_u64(
        object,
        &[
            "estimatedBytes",
            "estimated_bytes",
            "usageBytes",
            "usage_bytes",
        ],
    )?;

    let capacity_bytes = get_u64(object, &["capacityBytes", "capacity_bytes", "capacity"])?;

    let timelines = object
        .get("timelines")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| {
                    let id = entry.get("timeline").and_then(Value::as_u64)?;
                    let bytes = entry.get("bytes").and_then(Value::as_u64)?;
                    Some((id, bytes))
                })
                .collect()
        })
        .unwrap_or_default();

    let sizes = |value: &Value| -> Vec<Option<u64>> {
        value
            .as_array()
            .map(|sizes| sizes.iter().map(Value::as_u64).collect())
            .unwrap_or_default()
    };
    let clips = object
        .get("clips")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| {
                    let id = entry.get("timeline").and_then(Value::as_u64)?;
                    let videos = entry.get("videos").map(sizes).unwrap_or_default();
                    let audio = entry
                        .get("audio")
                        .and_then(Value::as_array)
                        .map(|tracks| tracks.iter().map(sizes).collect())
                        .unwrap_or_default();
                    Some((id, ClipSizes { videos, audio }))
                })
                .collect()
        })
        .unwrap_or_default();
    let layers = object.get("layers").and_then(|layers| {
        Some((
            layers.get("layer0Bytes")?.as_u64()?,
            layers.get("layer0MaxBytes")?.as_u64()?,
            layers.get("layer1Bytes")?.as_u64()?,
        ))
    });
    Some(Usage {
        estimated_bytes,
        capacity_bytes,
        rom_bytes: get_u64(object, &["romBytes"]).unwrap_or(0),
        timelines,
        menu_bytes: get_u64(object, &["menuBytes"]).unwrap_or(0),
        subtitle_bytes: get_u64(object, &["subtitleBytes"]).unwrap_or(0),
        mux_bytes: get_u64(object, &["muxBytes"]).unwrap_or(0),
        file_system_bytes: get_u64(object, &["fileSystemBytes"]).unwrap_or(0),
        layers,
        clips,
        fitted_bytes: get_u64(object, &["fittedBytes"]).unwrap_or(0),
    })
}

fn get_u64(object: &Map<String, Value>, keys: &[&str]) -> Option<u64> {
    keys.iter()
        .find_map(|key| object.get(*key).and_then(Value::as_u64))
}

pub(crate) fn parse_problems(value: &Value) -> Vec<ProblemView> {
    let array = value
        .as_array()
        .or_else(|| value.get("problems").and_then(Value::as_array));

    let Some(array) = array else {
        return Vec::new();
    };

    array
        .iter()
        .filter_map(|item| {
            let severity = item
                .get("severity")
                .and_then(Value::as_str)
                .unwrap_or("info")
                .to_string();

            let message = item
                .get("message")
                .and_then(Value::as_str)
                .or_else(|| item.as_str())
                .unwrap_or("")
                .to_string();

            let code = item
                .get("code")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();

            if message.is_empty() {
                None
            } else {
                Some(ProblemView {
                    severity,
                    code,
                    message,
                })
            }
        })
        .collect()
}

/// M6.497: a label and a bar for each of `steps`, one under another; Preparing… and a moving bar when there are none.
pub(crate) fn step_bars(ui: &mut Ui, steps: &[(String, f32)]) {
    if steps.is_empty() {
        ui.label(tl!("Preparing…"));
        let _ = ui.progress(None);
        return;
    }
    // craft-ui's bar shows no number: the share done goes after the step's name.
    for (step, fraction) in steps {
        ui.label(format!("{step}  {}", percent_text(*fraction)));
        let _ = ui.progress(Some(*fraction));
    }
}

/// `fraction` (0 to 1) as a whole percentage, "42%".
pub(crate) fn percent_text(fraction: f32) -> String {
    format!("{:.0}%", (fraction.clamp(0.0, 1.0) * 100.0).floor())
}

/// The words for a step a build reports: writing the image, or transcoding a medium (its name), or (M6.1671)
/// transcoding it again because it came out over its bit rate, or (M6.1739) reading it.
pub(crate) fn step_text(step: &str) -> String {
    if step == STEP_IMAGE {
        tl!("Writing the disc image").to_owned()
    } else if step == disccraft_build::STEP_FILES {
        tl!("Taking out the disc image's files").to_owned()
    } else {
        match step_of(step) {
            (name, StepIs::Again) => tlf!(
                "Transcoding {name} again to keep to its bit rate",
                name = name
            ),
            (name, StepIs::Read) => tlf!("Reading {name}…", name = name),
            (name, StepIs::Transcoded) => tlf!("Transcoding {name}", name = name),
        }
    }
}

/// What a step a build reports is of the medium it names ([`step_of`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StepIs {
    /// Transcoded.
    Transcoded,
    /// M6.1671: transcoded again to keep to its bit rate ([`disccraft_build::STEP_AGAIN`] after the name).
    Again,
    /// M6.1739: read (H.264 that goes on a Blu-ray as it is, for its HRD messages: [`disccraft_build::STEP_READ`] after the
    /// name). The progress stood still while it was, a minute or more for a long recording on a hard disk.
    Read,
}

/// `step`'s name, and what it says is done with it ([`StepIs`]): one step whatever it is.
fn step_of(step: &str) -> (&str, StepIs) {
    if let Some(name) = step.strip_suffix(disccraft_build::STEP_AGAIN) {
        (name, StepIs::Again)
    } else if let Some(name) = step.strip_suffix(disccraft_build::STEP_READ) {
        (name, StepIs::Read)
    } else {
        (step, StepIs::Transcoded)
    }
}

/// A size in binary units, named as they are (M6.494: 1 GiB = 1024 MiB = 1,073,741,824 bytes; it said "GB" for them).
pub(crate) fn format_bytes(bytes: u64) -> String {
    const KIB: u64 = 1024;
    const MIB: u64 = KIB * 1024;
    const GIB: u64 = MIB * 1024;

    if bytes >= GIB {
        format!("{:.2} GiB", bytes as f64 / GIB as f64)
    } else if bytes >= MIB {
        format!("{:.2} MiB", bytes as f64 / MIB as f64)
    } else if bytes >= KIB {
        format!("{:.2} KiB", bytes as f64 / KIB as f64)
    } else {
        format!("{bytes} B")
    }
}

pub(crate) fn usage_fraction(usage: &Usage) -> f32 {
    if usage.capacity_bytes == 0 {
        return 0.0;
    }

    let ratio = usage.estimated_bytes as f64 / usage.capacity_bytes as f64;
    ratio.clamp(0.0, 1.0) as f32
}

/// A problem of the project check: its mark and text in the colour of its severity (an error, a warning), or grey
/// for a note (M6.481: the mark's shape tells them apart without the colour).
pub(crate) fn problem_label(
    ui: &mut Ui,
    severity: &str,
    text: impl Into<egui::RichText>,
) -> egui::Response {
    match crate::theme::Status::of_severity(severity) {
        Some(status) => crate::theme::status_label(ui, status, text),
        None => ui.colored_label(crate::theme::TEXT_WEAK.get(), text),
    }
}

/// Runs the DVD VM through the built disc at `path`: its `VIDEO_TS` folder, or (M6.635) a disc image or a DDP image
/// read in place. A Blu-ray has no DVD VM to run (`None`): its structural check is all Simulate does (M6.716).
pub(crate) fn simulate_disc(path: &Path) -> Result<Option<SimulateSummary>, String> {
    let files = DiscFiles::open(path).map_err(|error| error.to_string())?;
    if files.has("index.bdmv") || files.has("BDMV/index.bdmv") {
        return Ok(None);
    }
    let video_ts = if files.has("VIDEO_TS.IFO") {
        files
    } else {
        files.sub("VIDEO_TS")
    };
    let model = load_video_ts_from(&video_ts).map_err(|error| error.to_string())?;
    let report = explore(&model);
    Ok(Some(SimulateSummary::from_report(&report)))
}

impl DiscCraftApp {
    pub(crate) fn simulate_summary(&self, ui: &mut Ui, summary: &SimulateSummary) {
        ui.label(tlf!(
            "Chapters reached: {count}",
            count = summary.chapters.len()
        ));

        egui::ScrollArea::vertical()
            .max_height(120.0)
            .show(ui, |ui| {
                for line in &summary.chapters {
                    ui.label(line);
                }

                if !summary.dead_ends.is_empty() {
                    crate::theme::status_label(ui, crate::theme::Status::Error, tl!("Dead ends"));

                    for line in &summary.dead_ends {
                        ui.label(line);
                    }
                }

                if !summary.loops.is_empty() {
                    crate::theme::status_label(ui, crate::theme::Status::Warning, tl!("Loops"));

                    for line in &summary.loops {
                        ui.label(line);
                    }
                }
            });
    }

    pub(crate) fn pick_build_path(&mut self) {
        let dialog = match self.build_output {
            OutputKind::Folder | OutputKind::Ddp => FileDialog::folder(),
            OutputKind::Iso => FileDialog::save().filter("ISO", &["iso"]),
        };
        ask(dialog, Then::BuildPath);
    }

    /// Chooses the ROM content folder (Encore's DVD-ROM content / BD-ROM content ▸ Browse…).
    pub(crate) fn pick_rom_content(&mut self) {
        ask(FileDialog::folder(), Then::RomContent);
    }

    /// The ROM content folder chosen.
    pub(crate) fn rom_content_chosen(&mut self, path: &Path) {
        let path = path.to_string_lossy().into_owned();
        if self
            .run_command("disc.setRomContent", serde_json::json!({ "path": path }))
            .is_some()
        {
            let _ = self.refresh_usage();
        }
    }

    /// Takes the ROM content off the disc.
    pub(crate) fn clear_rom_content(&mut self) {
        if self
            .run_command("disc.setRomContent", serde_json::json!({ "path": null }))
            .is_some()
        {
            let _ = self.refresh_usage();
        }
    }

    /// Where a build goes when the Location box is empty: next to the saved project (else in the home folder),
    /// named after the project — a `<name>_DVD` / `<name>_BD` folder, a `<name>_DVD.iso` / `<name>_BD.iso` image, or a
    /// `<name>_DDP` folder.
    /// The options a render into the build's cache would use now: the Location as the build panel has it (its
    /// default when empty). `None` when that is not a valid path.
    pub(crate) fn cache_options(&self) -> Option<BuildOptions> {
        let target = build_target(
            self.build_output,
            &self.build_location(),
            &self.session.project.settings.name,
        )?;
        Some(BuildOptions {
            output: self.build_output,
            path: target,
            cache: None,
            audio_language: Some(crate::i18n::current().code().to_owned()),
            project_cache: self.project_cache(),
        })
    }

    /// M6.633: the cache of the project when it is saved (beside its file), for the build's transcodes; `None` for a
    /// project not saved yet (its cache is beside the output).
    pub(crate) fn project_cache(&self) -> Option<PathBuf> {
        self.session.path.as_deref().map(|file| {
            disccraft_build::project_cache_dir(file, self.session.project.settings.kind)
        })
    }

    pub(crate) fn default_build_path(&self) -> PathBuf {
        self.default_build_path_for(self.build_output)
    }

    /// Puts the default into an empty Location: a build, or a transcode into its cache, goes there, and the box says
    /// where (Encore always has a location; a build never silently does nothing).
    fn fill_location(&mut self) {
        self.follow_location();
        if self.build_path.trim().is_empty() || self.location_is_filled() {
            self.build_path = self.default_build_path().to_string_lossy().into_owned();
            self.filled_location = Some(FilledLocation {
                path: self.build_path.clone(),
                cache: self.cache_at_location(),
            });
        }
    }

    /// M6.1403: keeps the Build panel's Location and output in the settings by the project's file, for the next time it
    /// is opened: they went back to the start. One that DiscCraft filled in is not kept (it is the default again), nor
    /// the output of a build onto a disc (always an image), nor anything of a project not saved yet.
    pub(crate) fn remember_build_place(&self) {
        let Some(project) = self.session.path.clone() else {
            return;
        };
        if self.disc.chosen {
            return;
        }
        let location = if self.location_is_filled() {
            String::new()
        } else {
            self.build_path.trim().to_owned()
        };
        let output = match self.build_output {
            OutputKind::Folder => "folder",
            OutputKind::Iso => "iso",
            OutputKind::Ddp => "ddp",
        };
        let place = crate::workspace::BuildPlace {
            project,
            location,
            output: output.to_owned(),
        };
        if let Err(error) = crate::workspace::remember_build_place(place) {
            crate::help::log(&format!("the build's location could not be kept: {error}"));
        }
    }

    /// M6.1403: the Location and output kept for the project just opened ([`Self::remember_build_place`]); none kept,
    /// the default beside it and a folder (the project opened before kept its output).
    pub(crate) fn restore_build_place(&mut self) {
        let place = self
            .session
            .path
            .as_deref()
            .and_then(crate::workspace::build_place);
        let (location, output) = place.map_or_else(
            || (String::new(), String::new()),
            |place| (place.location, place.output),
        );
        self.build_path = location;
        self.build_output = match output.as_str() {
            "iso" => OutputKind::Iso,
            "ddp" => OutputKind::Ddp,
            _ => OutputKind::Folder,
        };
    }

    /// Whether the Location is the default that DiscCraft filled in, and not one the user chose.
    pub(crate) fn location_is_filled(&self) -> bool {
        self.filled_location
            .as_ref()
            .is_some_and(|filled| filled.path == self.build_path)
    }

    /// M6.1175: a Location that DiscCraft filled in itself stays the default: beside the project when it is saved, and
    /// as its name, the output and the kind of disc say. The first Render, Transcode Now or build of a project not saved
    /// yet put it in the home folder, and it stayed there after the project was saved. One the user chose stays. The
    /// transcodes of a project still not saved go along, unless there are others at the new place (a save takes them
    /// itself: [`Self::adopt_cache`]).
    pub(crate) fn follow_location(&mut self) {
        let Some(mut filled) = self.filled_location.take() else {
            return;
        };
        if filled.path != self.build_path {
            return;
        }
        let path = self.default_build_path().to_string_lossy().into_owned();
        if path != filled.path {
            self.build_path.clone_from(&path);
            filled.path = path;
            let new = self.cache_at_location();
            if let (Some(old), Some(new)) = (&filled.cache, &new)
                && disccraft_build::adopt_output_cache(old, new, true)
            {
                filled.cache = Some(new.clone());
            }
        }
        self.filled_location = Some(filled);
    }

    /// The build's Location: the box's path, or the default when it is empty. M6.608: a path that is not a whole one
    /// ("discs", "-1") is in the folder builds go to by default (beside the project), not in the folder DiscCraft
    /// happened to be started from.
    pub(crate) fn build_location(&self) -> PathBuf {
        let typed = self.build_path.trim();
        let default = self.default_build_path();
        if typed.is_empty() {
            return default;
        }
        let typed = PathBuf::from(typed);
        match default.parent() {
            Some(folder) if !typed.is_absolute() => folder.join(typed),
            _ => typed,
        }
    }

    /// Where a build of `output` goes when Location is empty: beside the saved project (else in the home folder),
    /// named after it.
    pub(crate) fn default_build_path_for(&self, output: OutputKind) -> PathBuf {
        let saved = self.session.path.as_deref();
        let stem = saved
            .and_then(Path::file_stem)
            .and_then(|stem| stem.to_str())
            .map(str::to_owned)
            .or_else(|| Some(self.session.project.settings.name.trim().to_owned()))
            .filter(|stem| !stem.trim().is_empty())
            .map_or_else(
                || "DiscCraft".to_owned(),
                |stem| disccraft_project::file_characters(&stem),
            );
        let folder = saved
            .and_then(Path::parent)
            .filter(|parent| !parent.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .or_else(home_dir)
            .unwrap_or_else(|| PathBuf::from("."));
        let kind = match self.session.project.settings.kind {
            disccraft_project::DiscKind::Dvd => "DVD",
            disccraft_project::DiscKind::BluRay => "BD",
        };
        // M6.1800: an image is named for its kind of disc too, as a folder is: a project's DVD and Blu-ray images were
        // both `<name>.iso`, and the one built later took the place of the other without a word.
        let after = match output {
            OutputKind::Folder => format!("_{kind}"),
            OutputKind::Iso => format!("_{kind}.iso"),
            OutputKind::Ddp => "_DDP".to_owned(),
        };
        // M6.1510: a whole name Windows takes for no device (`CON_.iso` for a disc named `CON`, `CON_DVD` as it was), with
        // the name cut so that it fits in a folder.
        let name =
            disccraft_project::clear_of_devices(&disccraft_project::fitted_name(&stem, &after));
        os_separators(&folder.join(name))
    }

    /// What the running build is doing, for the Build panel and the status bar: the step and how far (0 to 1).
    pub(crate) fn build_step(&self) -> (String, f32) {
        match self.build_job.current_progress() {
            None => (tl!("Preparing…").to_owned(), 0.0),
            Some((step, fraction)) => (step_text(&step), fraction),
        }
    }

    /// M6.497: every step the running build is doing (the transcodes run side by side), each named and with how far
    /// it is; empty before the first says anything.
    pub(crate) fn build_steps(&self) -> Vec<(String, f32)> {
        self.build_job
            .running_steps()
            .into_iter()
            .map(|(step, fraction)| (step_text(&step), fraction))
            .collect()
    }

    /// M6.497: the bars of the steps the running build is doing, one under another, or Preparing… before any.
    pub(crate) fn build_step_bars(&self, ui: &mut Ui) {
        step_bars(ui, &self.build_steps());
    }

    /// M6.497: every step Transcode Now is doing, named, with how far it is.
    pub(crate) fn transcode_steps(&self) -> Vec<(String, f32)> {
        self.transcode_job
            .running_steps()
            .into_iter()
            .map(|(step, fraction)| (step_text(&step), fraction))
            .collect()
    }

    /// The status bar while a build runs: the step, how far and how long so far.
    pub(crate) fn build_status_text(&self) -> Option<String> {
        if let Some((what, fraction, seconds)) = self.writing_step() {
            return Some(tlf!(
                "{step} {percent}% ({time})",
                step = what,
                // `as` saturates; the fraction is within 0..=1.
                percent = (fraction * 100.0).round() as u32,
                time = elapsed_text(seconds)
            ));
        }
        if !self.build_job.is_running() {
            return None;
        }
        let (step, fraction) = self.build_step();
        Some(tlf!(
            "Building: {step} {percent}% ({time})",
            step = step,
            // `as` saturates; the fraction is within 0..=1.
            percent = (fraction * 100.0).round() as u32,
            time = elapsed_text(self.build_job.elapsed_seconds())
        ))
    }

    /// M6.686: whether Transcode Now or Render works in the build's cache now, so that a build waits for it (both
    /// would make the same transcodes at once). Writing a disc image made before builds nothing, so it does not wait.
    pub(crate) fn transcode_holds_build(&self) -> bool {
        self.transcode_job.is_running()
            && self.source_kind() == crate::build_source::SourceKind::Project
    }

    /// The Build button, as in Encore CS6: the project is checked first, and when the check finds something a
    /// dialog offers to show it, to go on anyway, or to cancel. A project without problems builds at once.
    pub(crate) fn request_build(&mut self) {
        // M6.504: an image made before is written as it is; the project is not built, so it is not checked. Nor is it
        // for another output made from a disc made before (M6.754).
        match self.source_kind() {
            crate::build_source::SourceKind::Project => {}
            crate::build_source::SourceKind::Image if self.disc.chosen => {
                self.start_writing_image();
                return;
            }
            _ => {
                self.start_source_build();
                return;
            }
        }
        // M6.1413: once the edits put off are made (a dialog says so, and can give up waiting).
        if self.waits_for_put_off(crate::put_off::AfterPutOff::Build) {
            return;
        }
        // M6.1367: once what is worked out of the project's videos on threads of their own is known (the window goes on).
        self.after_looking(Self::build_after_check);
    }

    /// [`Self::request_build`] of the project: checks it, and builds it or asks. M6.1413: once the edits put off are made.
    fn build_after_check(&mut self) {
        if self.waits_for_put_off(crate::put_off::AfterPutOff::Build) {
            return;
        }
        self.refresh_check();
        if self.problems.is_empty() {
            self.begin_build();
        } else {
            let project = &self.session.project;
            let left = self
                .problems
                .iter()
                .any(|problem| problem.code == "leftOff");
            self.build_prompt = Some(BuildPrompt {
                stops: crate::check_window::certain_stops(project),
                left_off: if left {
                    let left = disccraft_build::left_off(project).into_iter();
                    left.map(|left| left.name).collect()
                } else {
                    Vec::new()
                },
            });
        }
    }

    /// The dialog of [`Self::request_build`]: Show opens the Check Project window (and does not build), Ignore and
    /// Continue builds, Cancel does nothing. M6.1143: a build that will stop for certain is not offered (it was, and stopped
    /// at its start): what stops it is named instead.
    pub(crate) fn show_build_prompt(&mut self, ui: &mut Ui) {
        let Some(prompt) = self.build_prompt.clone() else {
            return;
        };
        let stops = !prompt.stops.is_empty();
        // As Encore's: Show, Ignore and Continue, Cancel (the footer puts them in the platform's order).
        let mut dialog = crate::widgets::dialog("build_check_prompt", tl!("Check Project"))
            .button(tl!("Show"), craft_ui::sections::DialogRole::Accept);
        if !stops {
            dialog = dialog.button(
                tl!("Ignore and Continue"),
                craft_ui::sections::DialogRole::Alternate,
            );
        }
        let answer = dialog
            .button(tl!("Cancel"), craft_ui::sections::DialogRole::Cancel)
            .show(ui, |ui| {
                ui.set_width(420.0);
                if stops {
                    ui.label(tl!("The disc cannot be built until this is put right:"));
                    ui.add_space(crate::theme::GAP);
                    stop_rows(ui, &prompt.stops);
                } else {
                    ui.label(tl!(
                        "The project has problems, so the disc may not play correctly. Do you want to look at them?"
                    ));
                }
                if !prompt.left_off.is_empty() {
                    ui.add_space(crate::theme::GAP);
                    ui.label(tlf!(
                        "Left off the disc, as nothing leads there and it would stop the build: {names}",
                        names = names_text(&prompt.left_off)
                    ));
                }
            });
        match answer {
            crate::widgets::DialogAnswer::Open => {}
            crate::widgets::DialogAnswer::Picked(0) => {
                self.build_prompt = None;
                self.check_window.open = true;
            }
            crate::widgets::DialogAnswer::Picked(1) if !stops => {
                self.build_prompt = None;
                self.begin_build();
            }
            crate::widgets::DialogAnswer::Picked(_) | crate::widgets::DialogAnswer::Closed => {
                self.build_prompt = None;
            }
        }
    }

    pub(crate) fn start_build(&mut self) {
        // M6.686: not over Transcode Now or Render, which work in the same cache (as they are refused over a build).
        if self.build_job.is_running() || self.transcode_job.is_running() {
            self.status = tl!("A build or a transcode is already running").to_string();
            return;
        }
        let Some(target) = self.build_target_now() else {
            return;
        };
        // Encore saves the project when a build starts.
        if self.session.path.is_some() && self.session.dirty {
            self.save_project(false);
            if self.session.dirty {
                // M6.1506: the save asks first, as another program saved the project's file: the build waits on the
                // answer and begins once the project is saved (over that file or elsewhere). It did not begin, and
                // Build had to be chosen again. A Cancel builds nothing.
                if let Some(prompt) = self.outside_prompt.as_mut()
                    && prompt.after.is_none()
                {
                    prompt.after = Some(crate::confirm::PendingAction::Build);
                }
                // M6.1000: it could not be saved, which a dialog says: no build begins (it went on, and when it failed
                // too, its dialog and that one lay over each other). No disc waits for an image then.
                self.disc.building = false;
                self.disc.image = None;
                return;
            }
        }

        let project = self.session.project.clone();
        let options = BuildOptions {
            output: self.build_output,
            path: target,
            cache: None,
            // Audio without a language of its own is in DiscCraft's display language (unless the disc says).
            audio_language: Some(crate::i18n::current().code().to_owned()),
            project_cache: self.project_cache(),
        };

        // M6.1149: what the check said of what is built, for who reads the log later.
        for problem in &self.problems {
            let ProblemView {
                severity,
                code,
                message,
            } = problem;
            crate::help::log(&format!("build, {severity} {code}: {message}"));
        }
        // M6.1532: a disc of the other kind made before in the same folder stays as it is: told as the build begins (and
        // at its end), not taken away.
        let other_disc = crate::build_done::other_disc_words(&disccraft_build::other_discs(
            project.settings.kind,
            &options,
        ));
        if let Some(words) = &other_disc {
            crate::help::log(&format!("build: {words}"));
        }
        self.build_job
            .start(project, options, build_with_progress, true);
        self.transcode_queue = self.untranscoded_assets(None);

        self.status = match other_disc {
            Some(words) => format!("{} / {words}", tl!("Build started")),
            None => tl!("Build started").to_string(),
        };
        self.simulate = None;
        self.disc_check = None;
    }

    /// Where the build starting now writes its output, or `None` (said in the status bar) when it cannot start. A disc
    /// (M9.35): the image is built beside the project, then written to the disc in the recorder.
    pub(crate) fn build_target_now(&mut self) -> Option<PathBuf> {
        if self.disc.chosen {
            if self.disc.recorder.is_none() {
                self.status = self.no_recorder_words();
                return None;
            }
            self.build_output = OutputKind::Iso;
            let image = self.disc_image_path();
            self.disc.image = Some(image.clone());
            self.disc.building = true;
            return Some(image);
        }
        self.fill_location();
        self.remember_build_place();
        let target = build_target(
            self.build_output,
            &self.build_location(),
            &self.session.project.settings.name,
        );
        if target.is_none() {
            // Encore: an image needs a file to write, not a folder.
            self.status = tl!("The destination path is not valid.").to_string();
        }
        target
    }

    /// Encore's Transcode Now: makes the transcodes a build would make, on a thread of its own, into the build's
    /// cache (the build's Location decides where, as for a build). `only` is one asset (the timelines that play
    /// it); `None` is the whole project.
    pub(crate) fn start_transcode_now(&mut self, only: Option<disccraft_project::AssetId>) {
        // M6.1413: once the edits put off are made (a trim decides what is transcoded).
        if self.waits_for_put_off(crate::put_off::AfterPutOff::TranscodeNow(only)) {
            return;
        }
        let was_running = self.transcode_job.is_running();
        self.start_cache_job(move |project, options, progress| {
            disccraft_build::transcode_now(project, options, only, progress)
        });
        if !was_running && self.transcode_job.is_running() {
            self.transcode_queue = self.untranscoded_assets(only);
        }
    }

    /// The assets a build would still transcode (`only`: just that one), for the Progress panel's list (M6.340).
    fn untranscoded_assets(&self, only: Option<disccraft_project::AssetId>) -> Vec<u64> {
        use crate::project_panel::TranscodeState;
        self.transcode
            .iter()
            .filter(|(id, state)| {
                **state == TranscodeState::Untranscoded && only.is_none_or(|only| only.0 == **id)
            })
            .map(|(id, _)| *id)
            .collect()
    }

    /// File ▸ Render ▸ Project / Motion Menu / Slideshow: makes `what` into the build's cache in the background.
    pub(crate) fn start_render(&mut self, what: disccraft_build::Render) {
        // M6.1413: once the edits put off are made.
        if self.waits_for_put_off(crate::put_off::AfterPutOff::Render(what)) {
            return;
        }
        let was_running = self.transcode_job.is_running();
        self.start_cache_job(move |project, options, progress| {
            disccraft_build::render(project, options, what, progress).map(|_| ())
        });
        if !was_running
            && self.transcode_job.is_running()
            && what == disccraft_build::Render::Project
        {
            self.transcode_queue = self.untranscoded_assets(None);
        }
    }

    /// Runs `work` (a transcode or a render into the build's cache) as the background transcode job.
    fn start_cache_job(
        &mut self,
        work: impl Fn(&Project, &BuildOptions, &mut dyn FnMut(&str, f32)) -> Result<(), String>
        + Send
        + 'static,
    ) {
        if self.build_job.is_running() || self.transcode_job.is_running() {
            self.status = tl!("A build or a transcode is already running").to_string();
            return;
        }
        self.fill_location();
        self.remember_build_place();
        // M6.969: where the build looks for them. A Location that is not a whole path was taken from the folder
        // DiscCraft was started from, here and in Revert to Original.
        let Some(options) = self.cache_options() else {
            self.status = tl!("The destination path is not valid.").to_string();
            return;
        };
        let project = self.session.project.clone();
        let runner = move |project: &Project,
                           options: &BuildOptions,
                           progress: &mut dyn FnMut(&str, f32)| {
            let started = Instant::now();
            work(project, options, progress)?;
            Ok(BuildReport {
                output: disccraft_build::cache_dir(options),
                titles: 0,
                chapters: 0,
                total_bytes: 0,
                seconds: started.elapsed().as_secs_f64(),
                layer_break: None,
                left_off: Vec::new(),
                warnings: Vec::new(),
                other_discs: Vec::new(),
                over_bytes: 0,
                fit: None,
                fitted_bytes: 0,
            })
        };
        self.transcode_job.start(project, options, runner, true);
        self.status = tl!("Transcode started").to_string();
    }

    /// Encore's Revert to Original: takes `asset`'s transcodes out of the build's cache (the one Transcode Now
    /// and the build fill), so that it is "Untranscoded" again.
    pub(crate) fn revert_to_original(&mut self, asset: disccraft_project::AssetId) {
        // Transcoded files located for this kind of disc are forgotten: the build goes back to the source.
        let kind = self.session.project.settings.kind;
        let located = self
            .session
            .project
            .assets
            .get(&asset)
            .is_some_and(|found| found.located(kind).is_some());
        if located {
            let disc = match kind {
                disccraft_project::DiscKind::Dvd => "dvd",
                disccraft_project::DiscKind::BluRay => "bluray",
            };
            let params = serde_json::json!({ "asset": asset.0, "disc": disc, "video": null });
            if self.run_command("asset.locateTranscoded", params).is_some() {
                self.status = tl!("Reverted to the original").to_string();
                self.transcode_dirty = true;
            }
            return;
        }
        let Some(options) = self.cache_options() else {
            self.status = tl!("The destination path is not valid.").to_string();
            return;
        };
        // M6.1718: once what is worked out of the project's videos on threads of their own is known (the window goes on):
        // the transcodes are found by the rates of the titles, which depend on it (a Matroska file's video, read through
        // for its bytes and frames). Without it, the window's thread would take the rates as they are without it and look
        // for the asset's transcodes under other names, leaving them in the cache.
        self.after_looking(move |app| {
            app.status =
                match disccraft_build::revert_to_original(&app.session.project, &options, asset) {
                    Ok(_) => tl!("Reverted to the original").to_string(),
                    Err(error) => error,
                };
            app.transcode_dirty = true;
        });
    }

    /// Whether `asset` is a video (what Locate Transcoded File applies to).
    pub(crate) fn is_video_asset(&self, asset: disccraft_project::AssetId) -> bool {
        self.session
            .project
            .assets
            .get(&asset)
            .is_some_and(|found| found.kind == disccraft_project::AssetKind::Video)
    }

    /// File ▸ Locate Transcoded File ▸ DVD… / Blu-ray… (and the asset's right-click): choose the video the asset was
    /// transcoded to for that kind of disc, then its sound (cancel: none), which a build of that kind then takes in
    /// place of the asset's own file.
    pub(crate) fn locate_transcoded(
        &mut self,
        asset: disccraft_project::AssetId,
        kind: disccraft_project::DiscKind,
    ) {
        let (title, disc, extensions): (&str, &str, &[&str]) = match kind {
            disccraft_project::DiscKind::Dvd => (
                tl!("Transcoded Video for DVD"),
                "dvd",
                &["m2v", "mpg", "mpeg", "vob"],
            ),
            disccraft_project::DiscKind::BluRay => (
                tl!("Transcoded Video for Blu-ray"),
                "bluray",
                &["m2ts", "mts", "m2t", "ts", "m2v", "mp4", "m4v", "mkv"],
            ),
        };
        let start = self
            .session
            .project
            .assets
            .get(&asset)
            .and_then(|found| Path::new(&found.path).parent().map(Path::to_path_buf));
        let mut dialog = FileDialog::open()
            .title(title)
            .filter(tl!("Video"), extensions);
        if let Some(start) = start.filter(|folder| folder.is_dir()) {
            dialog = dialog.directory(start);
        }
        ask(dialog, Then::LocateVideo { asset, disc });
    }

    /// Locate Transcoded File: the video is chosen; asks for its sound (Cancel: none).
    pub(crate) fn locate_transcoded_sound(
        &mut self,
        asset: disccraft_project::AssetId,
        disc: &'static str,
        video: PathBuf,
    ) {
        let mut sound = FileDialog::open()
            .title(tl!("Its Sound (Cancel: None)"))
            .filter(tl!("Sound"), &["ac3", "wav", "mpa", "mp2", "dts"]);
        if let Some(folder) = video.parent() {
            sound = sound.directory(folder);
        }
        ask(sound, Then::LocateSound { asset, disc, video });
    }

    /// Locate Transcoded File: links the chosen video (and sound) to `asset` for a `disc` build.
    pub(crate) fn locate_transcoded_files(
        &mut self,
        asset: disccraft_project::AssetId,
        disc: &'static str,
        video: &Path,
        sound: Option<&Path>,
    ) {
        let mut params = Map::new();
        params.insert("asset".to_owned(), Value::from(asset.0));
        params.insert("disc".to_owned(), Value::from(disc));
        params.insert(
            "video".to_owned(),
            Value::from(video.to_string_lossy().into_owned()),
        );
        if let Some(sound) = &sound {
            params.insert(
                "audio".to_owned(),
                Value::from(sound.to_string_lossy().into_owned()),
            );
        }
        if self
            .run_command("asset.locateTranscoded", Value::Object(params))
            .is_some()
        {
            let name = video
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            self.status = tlf!("Located the transcoded file: {file}", file = name);
            self.transcode_dirty = true;
        }
    }

    /// Called as the window is drawn: says in the status bar how far Transcode Now is, and what came of it.
    pub(crate) fn poll_transcode_now(&mut self, ctx: &egui::Context) {
        if let Some(result) = self.transcode_job.poll() {
            self.status = match result {
                Ok(report) => tlf!(
                    "Transcode finished ({time})",
                    time = elapsed_text(report.seconds as u64)
                ),
                Err(error) if disccraft_build::was_stopped(&error) => {
                    tl!("Transcode stopped").to_owned()
                }
                Err(error) => tlf!(
                    "Cannot transcode: {message}",
                    message = crate::undecoded::error_words(&error)
                ),
            };
            // The statuses in the Project panel are asked for again.
            self.transcode_dirty = true;
            self.look_again_for_rendered_menu();
        }
        if !self.transcode_job.is_running() {
            return;
        }
        let time = elapsed_text(self.transcode_job.elapsed_seconds());
        self.status = match self.transcode_job.current_progress() {
            Some((step, fraction)) => match step_of(&step) {
                // M6.1671: made again because it came out over its bit rate.
                (name, StepIs::Again) => tlf!(
                    "Transcoding {step} again to keep to its bit rate: {percent}% ({time})",
                    step = name,
                    percent = (fraction * 100.0).round() as u32,
                    time = time
                ),
                // M6.1739: read for its HRD messages.
                (name, StepIs::Read) => tlf!("Reading {name}…", name = name),
                (name, StepIs::Transcoded) => tlf!(
                    "Transcoding {step}: {percent}% ({time})",
                    step = name,
                    percent = (fraction * 100.0).round() as u32,
                    time = time
                ),
            },
            None => tlf!("Transcoding… ({time})", time = time),
        };
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
    }

    pub(crate) fn simulate_last_build(&mut self) {
        let Some(path) = self.last_build.as_ref().map(|report| report.output.clone()) else {
            self.status = tl!("There is no build result").to_string();
            return;
        };

        // M6.716: the disc's structure is checked too, on a thread of its own (its lines come under the summary).
        self.check_built_disc(&path, false);
        match simulate_disc(&path) {
            Ok(summary) => {
                self.simulate = summary;
                self.status = tl!("Simulation finished").to_string();
            }
            Err(error) => {
                self.simulate = None;
                self.status = error;
            }
        }
    }
}

/// M6.1175: a Location DiscCraft filled in itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FilledLocation {
    /// What the box says.
    path: String,
    /// Where the transcodes of a project not saved yet are: in the cache there, or where they were made when others are
    /// there.
    pub(crate) cache: Option<PathBuf>,
}

/// Where a build to `location` goes, as in Encore CS6: an image is the file itself (`None` when the location is
/// a folder: there is nothing to name the image); a folder build, and a DDP image (Encore's is a folder too), goes
/// into a folder named after the disc inside an existing location, unless the location already is such a folder
/// (a rebuild goes to the same place, and so does the build after Transcode Now or Render, whose transcodes are there
/// already: M6.1175) or the disc has no name.
pub(crate) fn build_target(
    output: OutputKind,
    location: &Path,
    disc_name: &str,
) -> Option<PathBuf> {
    match output {
        OutputKind::Iso => (!location.is_dir()).then(|| location.to_path_buf()),
        OutputKind::Folder | OutputKind::Ddp => {
            // M6.1510: as every name DiscCraft makes a file's after (a disc named `Movie.` went to `Movie.`, which Windows
            // names `Movie`).
            let name = disccraft_project::file_stem_for(disc_name, "");
            let built = match output {
                OutputKind::Ddp => location.join("DDPID").is_file(),
                _ => ["VIDEO_TS", "BDMV", "disccraft-cache"]
                    .iter()
                    .any(|inside| location.join(inside).is_dir()),
            };
            if location.is_dir() && !built && !name.trim().is_empty() {
                Some(location.join(name))
            } else {
                Some(location.to_path_buf())
            }
        }
    }
}

/// The user's home folder, where an unsaved project builds. (In tests a folder of the test's own in the temporary
/// folder: a test that builds never writes into the user's home, M6.608, nor into another test's, M6.1451.)
fn home_dir() -> Option<PathBuf> {
    #[cfg(test)]
    {
        crate::workspace::test_user_folder("home")
    }
    #[cfg(not(test))]
    {
        std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(PathBuf::from)
    }
}

/// M6.1403: `path` written with the system's own separator between its parts (on Windows `\`, where a project opened as
/// `S:/films/a.dcproj` made its default Location `S:/films\a_DVD`). Elsewhere it is as it was.
fn os_separators(path: &Path) -> PathBuf {
    path.components().collect()
}

/// `seconds` as "m:ss" (or "h:mm:ss").
pub(crate) fn elapsed_text(seconds: u64) -> String {
    let (hours, minutes, secs) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{secs:02}")
    } else {
        format!("{minutes}:{secs:02}")
    }
}

#[cfg(test)]
mod step_tests {
    use super::{note_step, step_text};
    use crate::i18n::tlf;
    use std::time::Instant;

    /// M6.1671: a step that goes on to be transcoded again to keep to its bit rate stays one bar, which says so, and goes
    /// when it reaches 1 as itself (before, a second bar named "Transcoding HD: movie\u{1f}again" came beside the first,
    /// which stayed at the first pass's end until it had said nothing for a minute).
    #[test]
    fn a_step_transcoded_again_is_one_step_that_says_so() {
        let now = Instant::now();
        let again = format!("HD: movie{}", disccraft_build::STEP_AGAIN);
        let mut steps = Vec::new();
        note_step(&mut steps, "HD: movie", 0.5, now);
        note_step(&mut steps, "HD: other", 0.2, now);
        note_step(&mut steps, &again, 0.92, now);
        let names = |steps: &Vec<(String, f32, Instant)>| -> Vec<(String, f32)> {
            steps
                .iter()
                .map(|(name, fraction, _)| (name.clone(), *fraction))
                .collect()
        };
        assert_eq!(
            names(&steps),
            [(again.clone(), 0.92), ("HD: other".to_owned(), 0.2)]
        );
        assert_eq!(
            step_text(&again),
            tlf!(
                "Transcoding {name} again to keep to its bit rate",
                name = "HD: movie"
            )
        );
        assert_eq!(
            step_text("HD: movie"),
            tlf!("Transcoding {name}", name = "HD: movie")
        );
        note_step(&mut steps, "HD: movie", 1.0, now);
        assert_eq!(names(&steps), [("HD: other".to_owned(), 0.2)]);
    }

    /// M6.1739: a medium read for its HRD messages after it was taken out of its file (H.264 that goes on a Blu-ray as it is)
    /// is a step that says so ("Reading …"), one bar with the step of its file, and goes when it reaches 1. The bar of its
    /// file went at the end of its taking out, and nothing moved while it was read (a minute or more of a long recording on a
    /// hard disk).
    #[test]
    fn a_step_read_is_one_step_that_says_so() {
        let now = Instant::now();
        let read = format!("HD: movie{}", disccraft_build::STEP_READ);
        let mut steps = Vec::new();
        note_step(&mut steps, "HD: movie", 0.5, now);
        note_step(&mut steps, &read, 0.25, now);
        let names = |steps: &Vec<(String, f32, Instant)>| -> Vec<(String, f32)> {
            steps
                .iter()
                .map(|(name, fraction, _)| (name.clone(), *fraction))
                .collect()
        };
        assert_eq!(names(&steps), [(read.clone(), 0.25)]);
        assert_eq!(
            step_text(&read),
            tlf!("Reading {name}…", name = "HD: movie")
        );
        note_step(&mut steps, &read, 1.0, now);
        assert_eq!(names(&steps), []);
    }

    /// M6.497: the steps that run side by side are kept in the order they began, updated as they go, and let go
    /// when they reach 1 (a step that reports its end after it is gone adds nothing).
    #[test]
    fn running_steps_come_and_go() {
        let now = Instant::now();
        let mut steps = Vec::new();
        note_step(&mut steps, "00003", 0.1, now);
        note_step(&mut steps, "00001", 0.2, now);
        note_step(&mut steps, "00003", 0.4, now);
        let names = |steps: &Vec<(String, f32, Instant)>| -> Vec<(String, f32)> {
            steps
                .iter()
                .map(|(name, fraction, _)| (name.clone(), *fraction))
                .collect()
        };
        assert_eq!(
            names(&steps),
            [("00003".to_owned(), 0.4), ("00001".to_owned(), 0.2)]
        );
        note_step(&mut steps, "00003", 1.0, now);
        note_step(&mut steps, "00007", 1.0, now);
        assert_eq!(names(&steps), [("00001".to_owned(), 0.2)]);
    }
}

#[cfg(test)]
mod progress_tests {
    use super::elapsed_text;

    #[test]
    fn elapsed_time_and_file_names() {
        assert_eq!(elapsed_text(0), "0:00");
        assert_eq!(elapsed_text(75), "1:15");
        assert_eq!(elapsed_text(3_725), "1:02:05");
        let file_safe = |name: &str| disccraft_project::file_stem_for(name, "");
        assert_eq!(file_safe(" a/b:c? "), "a_b_c_");
        assert_eq!(file_safe("映画"), "映画");
    }
}

#[cfg(test)]
mod build_target_tests {
    use super::build_target;
    use disccraft_build::OutputKind;

    /// As in Encore CS6: a folder build goes into `<location>/<disc name>`, an image needs a file name.
    #[test]
    fn a_build_goes_where_encore_puts_it() -> Result<(), Box<dyn std::error::Error>> {
        let dir =
            std::env::temp_dir().join(format!("disccraft-build-target-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        assert_eq!(
            build_target(OutputKind::Folder, &dir, "Untitled Project"),
            Some(dir.join("Untitled Project"))
        );
        assert_eq!(
            build_target(OutputKind::Folder, &dir, " "),
            Some(dir.clone())
        );
        // A folder that does not exist yet is the disc folder itself.
        let fresh = dir.join("movie_DVD");
        assert_eq!(
            build_target(OutputKind::Folder, &fresh, "Movie"),
            Some(fresh.clone())
        );
        // A rebuild into a disc folder stays there.
        std::fs::create_dir_all(fresh.join("VIDEO_TS"))?;
        assert_eq!(
            build_target(OutputKind::Folder, &fresh, "Movie"),
            Some(fresh)
        );
        // A DDP image goes into a folder named after the disc too, and a rebuild into it stays there.
        assert_eq!(
            build_target(OutputKind::Ddp, &dir, "Untitled Project"),
            Some(dir.join("Untitled Project"))
        );
        // M6.1510: not after a name Windows takes for a device, nor with the dots and spaces at its end it drops.
        assert_eq!(
            build_target(OutputKind::Folder, &dir, "CON"),
            Some(dir.join("CON_"))
        );
        assert_eq!(
            build_target(OutputKind::Folder, &dir, "Movie. "),
            Some(dir.join("Movie"))
        );
        let ddp = dir.join("Movie");
        std::fs::create_dir_all(&ddp)?;
        std::fs::write(ddp.join("DDPID"), b"")?;
        assert_eq!(build_target(OutputKind::Ddp, &ddp, "Movie"), Some(ddp));
        // An image: a folder is refused, a file is taken.
        assert_eq!(build_target(OutputKind::Iso, &dir, "Movie"), None);
        assert_eq!(
            build_target(OutputKind::Iso, &dir.join("movie.iso"), "Movie"),
            Some(dir.join("movie.iso"))
        );
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}

#[cfg(test)]
mod location_tests {
    use crate::ui_test::Window;
    use std::path::PathBuf;

    /// M6.608: a Location that is not a whole path is beside the project (where builds go by default), and an
    /// unsaved project's default is in the home folder (a temporary one in the tests), never in the folder
    /// DiscCraft was started from.
    #[test]
    fn a_location_that_is_not_a_whole_path_is_beside_the_project() {
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let mut app = crate::DiscCraftApp::new(&ctx);
        let unsaved = app.build_location();
        assert!(unsaved.is_absolute(), "{}", unsaved.display());
        assert!(
            unsaved.starts_with(std::env::temp_dir()),
            "{}",
            unsaved.display()
        );
        let project = std::env::temp_dir()
            .join("disccraft-build-location")
            .join("movie.dcproj");
        app.session.path = Some(project.clone());
        app.build_path = "-1".to_owned();
        assert_eq!(
            app.build_location(),
            project
                .parent()
                .map_or_else(PathBuf::new, |folder| folder.join("-1"))
        );
        let whole = std::env::temp_dir().join("elsewhere");
        app.build_path = whole.display().to_string();
        assert_eq!(app.build_location(), whole);
    }

    /// M6.1510: an unsaved project's default Location is named after the disc as every file DiscCraft makes is: not
    /// after a name Windows takes for a device (`nul.iso` was nothing on Windows 10).
    #[test]
    fn the_default_location_is_no_devices_name() {
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let mut app = crate::DiscCraftApp::new(&ctx);
        let name_of = |app: &crate::DiscCraftApp, output| {
            app.default_build_path_for(output)
                .file_name()
                .and_then(|name| name.to_str())
                .map(str::to_owned)
                .unwrap_or_default()
        };
        "nul".clone_into(&mut app.session.project.settings.name);
        // (M6.1800: an image has its kind of disc after the name, as a folder.)
        assert_eq!(
            name_of(&app, disccraft_build::OutputKind::Iso),
            "nul_DVD.iso"
        );
        // A name that is no device's as a whole is as it was.
        assert_eq!(name_of(&app, disccraft_build::OutputKind::Ddp), "nul_DDP");
        "Movie.".clone_into(&mut app.session.project.settings.name);
        assert_eq!(
            name_of(&app, disccraft_build::OutputKind::Ddp),
            "Movie._DDP"
        );
        // One too long for a folder is cut before what comes after it.
        "長"
            .repeat(300)
            .clone_into(&mut app.session.project.settings.name);
        let long = name_of(&app, disccraft_build::OutputKind::Iso);
        assert!(
            long.ends_with("長_DVD.iso")
                && disccraft_project::name_units(&long) <= disccraft_project::MOST_NAME_UNITS,
            "{long}"
        );
    }

    /// M6.1403: the default Location (the box's grey text, and what a build fills it with) is written with the system's
    /// own separator also for a project opened by a path written with `/`: on Windows it was `S:/films\movie_DVD`.
    #[test]
    fn the_default_location_has_the_systems_separators() {
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let mut app = crate::DiscCraftApp::new(&ctx);
        app.session.path = Some(PathBuf::from("S:/films/movie.dcproj"));
        let shown = app.default_build_path().display().to_string();
        let wanted = if cfg!(windows) {
            "S:\\films\\movie_DVD"
        } else {
            "S:/films/movie_DVD"
        };
        assert_eq!(shown, wanted);
        app.build_output = disccraft_build::OutputKind::Iso;
        assert!(
            app.default_build_path()
                .display()
                .to_string()
                .ends_with(&wanted.replace("movie_DVD", "movie_DVD.iso"))
        );
    }

    /// M6.1800: a project's images are named for the kind of disc by default, as its folders are (`<name>_DVD.iso`,
    /// `<name>_BD.iso`): both were `<name>.iso`, and the Blu-ray image built after the DVD's took its place without a
    /// word (or the other way). One DiscCraft filled in goes along when the kind of disc changes.
    #[test]
    fn a_projects_images_are_named_for_their_kind_of_disc() {
        use disccraft_build::OutputKind;
        let (mut window, home) = unsaved("Both kinds");
        window.app.build_output = OutputKind::Iso;
        assert_eq!(
            window.app.build_target_now(),
            Some(home.join("Both kinds_DVD.iso"))
        );
        let _ = window.run("disc.setKind", serde_json::json!({ "kind": "bluRay" }));
        let _ = window.settle();
        assert_eq!(
            window.app.build_target_now(),
            Some(home.join("Both kinds_BD.iso"))
        );
        // A saved project's: beside it, after its file's name.
        window.app.session.path = Some(PathBuf::from("S:/films/movie.dcproj"));
        let name_of = |app: &crate::DiscCraftApp| {
            app.default_build_path_for(OutputKind::Iso)
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
        };
        assert_eq!(name_of(&window.app).as_deref(), Some("movie_BD.iso"));
        window.app.session.project.settings.kind = disccraft_project::DiscKind::Dvd;
        assert_eq!(name_of(&window.app).as_deref(), Some("movie_DVD.iso"));
    }

    /// M6.1403: the Location the user chose and the output are the project's when it is opened again (they went back
    /// to the start), and another project has its own. One that DiscCraft filled in stays the default.
    #[test]
    fn a_projects_location_is_there_when_it_is_opened_again() {
        use disccraft_build::OutputKind;
        use serde_json::json;
        let Ok(dir) = disccraft_test_support::TempDir::new("build-place") else {
            panic!("no folder");
        };
        let first = dir.join("first.dcproj");
        let second = dir.join("second.dcproj");
        let chosen = dir.join("discs").to_string_lossy().into_owned();
        let mut window = Window::new();
        let _ = window.run("file.saveAs", json!({ "path": second }));
        let _ = window.run("file.saveAs", json!({ "path": first }));
        window.app.build_path.clone_from(&chosen);
        window.app.build_output = OutputKind::Iso;
        window.app.save_project(false);
        let opened = |window: &mut Window, path: &std::path::Path| {
            assert_eq!(window.app.open_path(path), Ok(()));
            (window.app.build_path.clone(), window.app.build_output)
        };
        assert_eq!(
            opened(&mut window, &second),
            (String::new(), OutputKind::Folder)
        );
        assert_eq!(
            opened(&mut window, &first),
            (chosen.clone(), OutputKind::Iso)
        );
        // Kept when the project goes too, saved or not, and when a build starts.
        window.app.build_output = OutputKind::Folder;
        let _ = opened(&mut window, &second);
        assert_eq!(opened(&mut window, &first), (chosen, OutputKind::Folder));
        window.app.build_path.clear();
        let _ = window.app.build_target_now();
        assert!(window.app.location_is_filled());
        let _ = opened(&mut window, &second);
        assert_eq!(
            opened(&mut window, &first),
            (String::new(), OutputKind::Folder)
        );
    }

    /// M6.969: Transcode Now and File ▸ Render fill the cache the build looks in also when Location is not a whole
    /// path and the project is not saved yet: they filled one in the folder DiscCraft was started from, and the build
    /// made everything again.
    #[test]
    fn transcodes_made_ahead_are_where_the_build_looks() {
        use std::sync::{Arc, Mutex};
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let mut app = crate::DiscCraftApp::new(&ctx);
        app.build_output = disccraft_build::OutputKind::Folder;
        for location in ["", "discs/film"] {
            app.build_path = location.to_owned();
            let asked = Arc::new(Mutex::new(None));
            let heard = Arc::clone(&asked);
            app.start_cache_job(move |_project, options, _progress| {
                if let Ok(mut heard) = heard.lock() {
                    *heard = Some(options.path.clone());
                }
                Ok(())
            });
            let deadline = std::time::Instant::now() + disccraft_test_support::LONGEST_WAIT;
            while app.transcode_job.is_running() && std::time::Instant::now() < deadline {
                let _ = app.transcode_job.poll();
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            let asked = asked.lock().ok().and_then(|mut asked| asked.take());
            assert!(asked.is_some());
            assert_eq!(asked, app.build_target_now(), "{location:?}");
        }
    }

    /// Transcode Now (or Render) of one file, `made`, into the cache the build would look in.
    fn transcode(app: &mut crate::DiscCraftApp, made: &str) {
        let made = made.to_owned();
        app.start_cache_job(move |_project, options, _progress| {
            let cache = disccraft_build::cache_dir(options);
            let written = std::fs::create_dir_all(&cache)
                .and_then(|()| std::fs::write(cache.join(&made), b"made"));
            written.map_err(|error| error.to_string())
        });
        let started = std::time::Instant::now();
        while app.transcode_job.is_running()
            && started.elapsed() < disccraft_test_support::LONGEST_WAIT
        {
            let _ = app.transcode_job.poll();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    /// Whether `made` is where the build and the preview look for it now.
    fn found(app: &crate::DiscCraftApp, made: &str) -> bool {
        let options = app.cache_options();
        options.is_some_and(|options| disccraft_build::cache_dir(&options).join(made).is_file())
    }

    /// A window with a new project called `name`, not saved, and the folder it builds in by default (the test's own).
    fn unsaved(name: &str) -> (Window, PathBuf) {
        let mut window = Window::new();
        window.app.session.project.settings.name = name.to_owned();
        let home = window.app.default_build_path();
        let home = home.parent().map_or_else(PathBuf::new, PathBuf::from);
        (window, home)
    }

    /// M6.1451: each test has a home and a Documents folder of its own, which go with it. The tests of a run shared one
    /// home, and each took it away at its end: another that was making its folders in there just then failed.
    #[test]
    fn a_tests_home_is_its_own() {
        let folders = || {
            let home = super::home_dir().unwrap();
            let documents = std::path::absolute(crate::new_project::documents_dir().unwrap());
            [home, documents.unwrap()]
        };
        let mine = folders();
        for folder in &mine {
            std::fs::create_dir_all(folder).unwrap();
        }
        let another = std::thread::spawn(move || {
            let theirs = folders();
            for folder in &theirs {
                std::fs::create_dir_all(folder.join("disc")).unwrap();
            }
            theirs
        });
        let theirs = another.join().unwrap();
        assert!(mine.iter().all(|folder| !theirs.contains(folder)));
        assert!(mine.iter().all(|folder| folder.is_dir()));
        assert!(theirs.iter().all(|folder| !folder.exists()), "{theirs:?}");
        assert_eq!(folders(), mine, "the same all through the test");
    }

    /// M6.1175: the Location that Render, Transcode Now or a build fills in follows the project when it is saved, as one
    /// left empty does: it stayed in the home folder. Its transcodes go to the project's cache, and no empty folder is
    /// left behind. (A check and the preview fill nothing in.)
    #[test]
    fn a_location_filled_in_follows_the_first_save() {
        let dir = disccraft_test_support::TempDir::new("location-follows").unwrap();
        let (mut window, home) = unsaved("Follows a save");
        let ctx = window.ctx.clone();
        window.app.check_project(&ctx);
        window.app.open_project_preview(serde_json::json!({}));
        let _ = window.settle();
        assert_eq!(window.app.build_path, "", "nothing filled in");

        let disc = home.join("Follows a save_DVD");
        for made in ["one.m2v", "two.m2v"] {
            transcode(&mut window.app, made);
            assert_eq!(window.app.build_path, disc.display().to_string());
            assert!(found(&window.app, made), "where the build looks");
            assert!(disc.join("disccraft-cache").join(made).is_file());
        }
        let saved = dir.join("Trip.dcproj");
        window.app.save_project_to(&ctx, &saved, false, None);
        let _ = window.settle();
        assert_eq!(
            window.app.build_path,
            dir.join("Trip_DVD").display().to_string()
        );
        assert!(found(&window.app, "one.m2v") && found(&window.app, "two.m2v"));
        assert!(dir.join("Trip.cache").join("DVD").join("one.m2v").is_file());
        assert!(!disc.exists(), "nothing left in the home folder");

        // A build fills it in too, and Save As takes it along again.
        assert_eq!(window.app.build_target_now(), Some(dir.join("Trip_DVD")));
        let other = dir.join("other").join("Trip 2.dcproj");
        std::fs::create_dir_all(dir.join("other")).unwrap();
        window.app.save_project_to(&ctx, &other, true, None);
        let target = window.app.build_target_now();
        assert_eq!(target, Some(dir.join("other").join("Trip 2_DVD")));
    }

    /// M6.1175: a Location the user chose stays where it is when the project is saved: typed, or the default changed to
    /// another.
    #[test]
    fn a_location_chosen_stays_at_a_save() {
        for fills in [false, true] {
            let dir = disccraft_test_support::TempDir::new("location-chosen").unwrap();
            let (mut window, _) = unsaved(&format!("Stays at a save {fills}"));
            let chosen = dir.join("mine");
            if fills {
                transcode(&mut window.app, "one.m2v");
                let _ = window.settle();
            }
            window.app.build_path = chosen.display().to_string();
            transcode(&mut window.app, "two.m2v");
            let ctx = window.ctx.clone();
            let saved = dir.join("Trip.dcproj");
            window.app.save_project_to(&ctx, &saved, false, None);
            let _ = window.settle();
            assert_eq!(window.app.build_path, chosen.display().to_string());
            assert!(found(&window.app, "two.m2v"));
        }
    }

    /// M6.1175: filled in, the Location is the default of what the project is now (its name, the output, the kind of disc),
    /// and what was transcoded for a project not saved yet goes along. A DVD folder's Location made an image of it fail
    /// ("The destination path is not valid.").
    #[test]
    fn a_location_filled_in_stays_the_default() {
        use disccraft_build::OutputKind;
        let (mut window, home) = unsaved("Stays the default");
        transcode(&mut window.app, "one.m2v");
        window.app.build_output = OutputKind::Iso;
        let _ = window.settle();
        let image = home.join("Stays the default_DVD.iso");
        assert_eq!(window.app.build_target_now(), Some(image));
        assert!(found(&window.app, "one.m2v"));

        // Past the name of a project whose transcodes are there already: they stay, and are not taken along.
        let theirs = home.join("Renamed_DVD").join("disccraft-cache");
        std::fs::create_dir_all(&theirs).unwrap();
        std::fs::write(theirs.join("theirs.m2v"), b"theirs").unwrap();
        window.app.build_output = OutputKind::Folder;
        for name in ["Renamed", "Renamed, the default"] {
            window.app.session.project.settings.name = name.to_owned();
            let _ = window.settle();
        }
        assert!(theirs.join("theirs.m2v").is_file());
        assert!(!theirs.join("one.m2v").exists());
        let _ = std::fs::remove_dir_all(home.join("Renamed_DVD"));
        let renamed = home.join("Renamed, the default_DVD");
        assert_eq!(window.app.build_target_now(), Some(renamed));
        assert!(found(&window.app, "one.m2v"));
        assert!(!home.join("Stays the default_DVD").exists());
        assert!(!home.join("Stays the default_DVD.files").exists());
    }
}

#[cfg(test)]
mod overlap_tests {
    use crate::i18n::tl;

    /// M6.686: a build does not start while Transcode Now (or Render) works in the build's cache (it did, and both
    /// made the same transcodes at once); writing a disc image made before builds nothing and is not held.
    #[test]
    fn a_build_waits_for_transcode_now() {
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let mut app = crate::DiscCraftApp::new(&ctx);
        let dir = disccraft_test_support::TempDir::new("overlap-build").unwrap();
        app.build_path = dir.path().display().to_string();
        app.transcode_job.begin();
        assert!(app.transcode_holds_build());
        app.start_build();
        assert!(!app.build_job.is_running());
        assert_eq!(app.status, tl!("A build or a transcode is already running"));
        app.disc.chosen = true;
        app.build_source.kind = crate::build_source::SourceKind::Image;
        assert!(!app.transcode_holds_build());
    }
}

#[cfg(test)]
mod simulate_tests {
    use super::simulate_disc;
    use crate::i18n::{tl, tlf};
    use disccraft_build::{BuildOptions, OutputKind, build};
    use disccraft_project::{Link, Project, Tick};

    /// M6.635: Simulate runs through a DVD built as a folder, an ISO image or a DDP image (read in place) alike.
    /// Uses the tests' video, made without ffmpeg (M6.1617: the one the Blu-ray tests make, when it was there).
    #[test]
    fn a_folder_an_image_and_a_ddp_image_simulate_alike() -> Result<(), Box<dyn std::error::Error>>
    {
        let dir = disccraft_test_support::TempDir::new("simulate-image")?;
        let video = dir.join("video.m2v");
        disccraft_test_support::made::video(&video)?;
        let mut project = Project::default();
        let asset = project.add_asset(&video)?;
        let timeline = project.add_timeline(asset, None)?;
        project.add_chapter(timeline, Tick(3 * 254_016_000_000), None)?;
        project.settings.first_play = Link::Timeline {
            id: timeline,
            chapter: 0,
        };
        let mut reached = Vec::new();
        for (output, path) in [
            (OutputKind::Folder, dir.join("folder")),
            (OutputKind::Iso, dir.join("disc.iso")),
            (OutputKind::Ddp, dir.join("ddp")),
        ] {
            let report = build(
                &project,
                &BuildOptions {
                    output,
                    path,
                    cache: None,
                    audio_language: None,
                    project_cache: None,
                },
            )?;
            let summary = simulate_disc(&report.output)?.ok_or("a DVD runs the VM")?;
            // M6.716: what Simulate also checks.
            let check = disccraft_vm::verify_disc(&report.output);
            assert!(check.passed(), "{output:?}: {:?}", check.problems);
            assert!(
                summary.dead_ends.is_empty(),
                "{output:?}: {:?}",
                summary.dead_ends
            );
            reached.push(summary.chapters);
        }
        let first = reached.first().ok_or("no build")?;
        assert!(!first.is_empty(), "{reached:?}");
        assert!(
            reached.iter().all(|chapters| chapters == first),
            "{reached:?}"
        );
        Ok(())
    }

    /// M6.716 (GitHub issue #47): a built disc whose title's video file is gone still opens in the preview, but
    /// Simulate's lines and the status bar after the preview opens it say that its structure is broken, and where.
    /// M6.1617: of the tests' video, made without ffmpeg.
    #[test]
    fn a_broken_disc_is_reported_by_simulate_and_the_preview()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = disccraft_test_support::TempDir::new("simulate-broken")?;
        let video = dir.join("video.m2v");
        disccraft_test_support::made::video(&video)?;
        let mut project = Project::default();
        let asset = project.add_asset(&video)?;
        let timeline = project.add_timeline(asset, None)?;
        project.settings.first_play = Link::Timeline {
            id: timeline,
            chapter: 0,
        };
        let report = build(
            &project,
            &BuildOptions {
                output: OutputKind::Folder,
                path: dir.join("folder"),
                cache: None,
                audio_language: None,
                project_cache: None,
            },
        )?;
        // A folder build's output is its VIDEO_TS folder.
        std::fs::remove_file(report.output.join("VTS_01_1.VOB"))?;

        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let mut app = crate::DiscCraftApp::new(&ctx);
        app.last_build = Some(report);
        let wait = |app: &mut crate::DiscCraftApp| -> Result<disccraft_vm::VerifyReport, String> {
            let started = std::time::Instant::now();
            loop {
                app.poll_disc_check(&ctx);
                if let Some(report) = app
                    .disc_check
                    .as_ref()
                    .and_then(|check| check.report.clone())
                {
                    return Ok(report);
                }
                if started.elapsed() > disccraft_test_support::LONGEST_WAIT {
                    return Err("the check did not end".to_owned());
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        };

        app.simulate_last_build();
        let check = wait(&mut app)?;
        assert!(check.errors() > 0, "{:?}", check.problems);
        assert!(
            check
                .problems
                .iter()
                .any(|problem| problem.kind == "missing-file"
                    && problem.file.ends_with("VTS_01_1.VOB")),
            "{:?}",
            check.problems
        );
        assert_eq!(app.status, tl!("Simulation finished"));

        app.disc_check = None;
        app.open_preview();
        assert!(app.preview.open, "{}", app.status);
        let check = wait(&mut app)?;
        assert_eq!(
            app.status,
            tlf!(
                "The built disc has {n} structural errors: the Build panel's Result lists them",
                n = check.errors()
            )
        );
        Ok(())
    }
}

#[cfg(test)]
mod cache_adopt_tests {
    use crate::ui_test::Window;
    use craft_dialogs::{Answer, Request};
    use disccraft_build::OutputKind;

    /// M6.636: a project saved for the first time takes the transcodes its builds kept beside the output into its
    /// own cache beside the project file, and the image's emptied `<name>.files` goes.
    #[test]
    fn the_first_save_takes_the_cache_beside_the_output() {
        let dir = disccraft_test_support::TempDir::new("adopt-cache").unwrap();
        let mut window = Window::new();
        window.app.build_output = OutputKind::Iso;
        window.app.build_path = dir.join("out").join("disc.iso").display().to_string();
        let output = dir.join("out").join("disc.files").join("disccraft-cache");
        std::fs::create_dir_all(&output).unwrap();
        std::fs::write(output.join("aaaa.m2v"), b"m2v").unwrap();

        let project = dir.join("Trip.dcproj");
        let answer = project.clone();
        window.answer_dialogs(move |_request: &Request| Answer::Saved {
            path: answer.clone(),
            filter: None,
        });
        window.app.save_project(false);
        let _ = window.settle();
        assert!(project.is_file(), "saved where the dialog said");
        assert!(
            dir.join("Trip.cache")
                .join("DVD")
                .join("aaaa.m2v")
                .is_file()
        );
        assert!(!dir.join("out").join("disc.files").exists());
    }
}

#[cfg(test)]
mod prompt_tests {
    #![allow(clippy::unwrap_used)]

    use crate::i18n::Language;
    use crate::ui_test::Window;
    use disccraft_project::Link;

    /// M6.1143: Build names what would stop the build and does not offer to go on there (it did, and the build stopped at
    /// its start); what nothing leads to is left off the disc, and the dialog names it.
    #[test]
    fn a_build_names_what_stops_it_and_what_it_leaves_off() {
        let mut window = Window::new();
        window.app.language = Language::En;
        let _ = window.settle();
        let film = window.timeline_with_video();
        let project = &mut window.app.session.project;
        // (Its file is nowhere: a Blu-ray's and a DVD's build stops at it.)
        let film = project
            .timelines
            .keys()
            .copied()
            .find(|id| id.0 == film)
            .unwrap();
        let main = project.add_menu(Some("Main".to_owned())).unwrap();
        let to_film = Link::Timeline {
            id: film,
            chapter: 0,
        };
        let _ = project.add_button(main, "Play".to_owned(), None, to_film);
        project.settings.first_play = Link::Menu {
            id: main,
            button: None,
        };
        let second = disccraft_project::Tick(254_016_000_000);
        let gone = project
            .add_asset(std::path::Path::new("nowhere/gone.png"))
            .unwrap();
        let unused = project.add_slideshow(Some("Not used".to_owned())).unwrap();
        project.add_slide(unused, gone, second).unwrap();
        project.timeline_mut(film).unwrap().name = "Film".to_owned();

        window.app.request_build();
        let _ = window.settle();
        let left =
            "Left off the disc, as nothing leads there and it would stop the build: Not used";
        assert!(
            window.shows("The disc cannot be built until this is put right:"),
            "{:?}",
            window.shown
        );
        let film_row = |window: &Window| {
            let mut texts = window.shown.iter();
            texts.any(|(text, _)| text == "main: The file is offline.")
        };
        assert!(
            film_row(&window) && window.shows(left),
            "{:?}",
            window.shown
        );
        assert!(!window.shows("Ignore and Continue"));
        let _ = window.click("Show");
        assert!(window.app.check_window.open && !window.app.build_job.is_running());
        window.app.check_window.open = false;

        // The button gone, the film is left off as well, and there would be nothing to play: a slideshow in its place.
        let dir = disccraft_test_support::TempDir::new("build-prompt").unwrap();
        let picture = dir.join("slide.png");
        let pixels = image_bytes();
        std::fs::write(&picture, pixels).unwrap();
        let project = &mut window.app.session.project;
        let slide = project.add_asset(&picture).unwrap();
        let show = project.add_slideshow(Some("Slides".to_owned())).unwrap();
        project.add_slide(show, slide, second).unwrap();
        project.menu_mut(main).unwrap().buttons.clear();
        let to_show = Link::Slideshow { id: show };
        let _ = project.add_button(main, "Slides".to_owned(), None, to_show);
        // (M6.1375: a button that leads to nothing does not stop a DVD's build: it did.)
        let lost = Link::Playlist { id: 99 };
        let _ = project.add_button(main, "Lost".to_owned(), None, lost);
        window.app.request_build();
        let _ = window.settle();
        assert!(window.shows("Ignore and Continue"), "{:?}", window.shown);
        let left =
            "Left off the disc, as nothing leads there and it would stop the build: Film, Not used";
        assert!(
            window.shows(left) && !film_row(&window),
            "{:?}",
            window.shown
        );
        let _ = window.click("Cancel");
        assert!(window.app.build_prompt.is_none() && !window.app.build_job.is_running());
    }

    /// M6.1532: a DVD built in the folder of a Blu-ray made before leaves that Blu-ray as it is (it may be the only copy),
    /// and says so as the build begins, in the status bar, and in the dialog at its end. A build where there is no other
    /// disc says nothing of it.
    #[test]
    fn a_blu_ray_left_in_the_folder_is_told() {
        let dir = disccraft_test_support::TempDir::new("build-other-disc").unwrap();
        let out = dir.join("disc");
        let index = b"INDX0200 not built here".to_vec();
        std::fs::create_dir_all(out.join("BDMV")).unwrap();
        std::fs::write(out.join("BDMV").join("index.bdmv"), &index).unwrap();
        std::fs::create_dir_all(out.join("CERTIFICATE")).unwrap();
        let mut window = Window::new();
        window.app.language = Language::En;
        let _ = window.settle();
        let picture = dir.join("slide.png");
        std::fs::write(&picture, image_bytes()).unwrap();
        let project = &mut window.app.session.project;
        project.settings.kind = disccraft_project::DiscKind::Dvd;
        let slide = project.add_asset(&picture).unwrap();
        let show = project.add_slideshow(Some("Slides".to_owned())).unwrap();
        let second = disccraft_project::Tick(254_016_000_000);
        project.add_slide(show, slide, second).unwrap();
        project.settings.first_play = Link::Slideshow { id: show };
        window.app.build_output = disccraft_build::OutputKind::Folder;
        let said = format!(
            "{} also holds a Blu-ray made before (BDMV, CERTIFICATE): it is left as it is, and a player may play that one.",
            out.display()
        );
        let built = |window: &mut Window, path: &std::path::Path| {
            window.app.build_path = path.display().to_string();
            window.app.start_build();
            let status = window.app.status.clone();
            let started = std::time::Instant::now();
            while window.app.job_running() {
                assert!(
                    started.elapsed() < disccraft_test_support::LONGEST_WAIT,
                    "{}",
                    window.app.status
                );
                let _ = window.pass(Vec::new());
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            for _ in 0..40 {
                let _ = window.pass(Vec::new());
            }
            assert!(
                window.shows("The build is done."),
                "{}: {:?}",
                window.app.status,
                window.shown
            );
            status
        };
        let status = built(&mut window, &out);
        assert!(status.starts_with("Build started / "), "{status}");
        assert!(status.contains(&said), "{status}");
        assert!(
            window.shown.iter().any(|(text, _)| text.contains(&said)),
            "{:?}",
            window.shown
        );
        assert!(out.join("VIDEO_TS").join("VIDEO_TS.IFO").is_file());
        assert_eq!(
            std::fs::read(out.join("BDMV").join("index.bdmv")).unwrap(),
            index
        );
        assert!(out.join("CERTIFICATE").is_dir());
        let _ = window.click("OK");

        // (Nothing of it in a folder of its own.)
        let status = built(&mut window, &dir.join("alone"));
        assert_eq!(status, "Build started");
        assert!(
            !(window.shown.iter()).any(|(text, _)| text.contains("made before")),
            "{:?}",
            window.shown
        );
    }

    /// A small picture, as a PNG file has it.
    fn image_bytes() -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, 16, 16);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&[90; 16 * 16 * 3]).unwrap();
        writer.finish().unwrap();
        bytes
    }
}
