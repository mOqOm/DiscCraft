use crate::commands::Preview;
use crate::commands::find_command;
use crate::{CommandResult, CommandSpec};
use disccraft_project::{
    Project, ProjectError, ProjectStamp, Severity, SinceStamp, has_errors, load_stamped,
    save_stamped,
};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Project check errors an edit may bring in, as Encore lets them be made in its editors: overlapping buttons (a
/// button moved, grown or turned onto another), and more buttons on a menu than a DVD has (M6.1391: a PSD with them, one
/// added or pasted). The project check reports them. (M6.579 – M6.1357: an empty timeline too, which M6.1358 builds.)
const EDITS_MAY_MAKE: &[&str] = &["buttonsOverlap", "tooManyButtons"];

/// M6.1610: the edits the window sends as a clip, a chapter, a sound or a subtitle is moved, trimmed or put on the timeline,
/// which look at whether each file has changed once for the whole edit ([`disccraft_transcode::OneLook`], as the project
/// check does). They read the files and make none, and each question about a file asked the system again: some 2,500 times
/// for a trim of a project of six timelines of 60 clips, each of a file of its own (65 ms; 20 ms now), 550 times for a sound
/// moved on a Blu-ray of two files (20 ms; 1 ms now). M6.1613: and another file put in the place of an asset's (Replace
/// Asset), which reads how long each timeline of the file is before and after (M6.1605): some 12,700 times for the six
/// timelines of 60 clips of 60 files (0.3 seconds; 40 ms now).
/// M6.1641: and a DVD or a Blu-ray quality preset given to an asset or taken from it, after which how long each
/// timeline that plays the asset and holds a poster frame is read (M6.1606): 167 times for a timeline of 24 clips of 24
/// files with a poster frame (24 now), and for six timelines of 60 clips of 60 files with poster frames 0.12 to 0.15
/// seconds (7 to 10 ms now).
const LOOKED_AT_ONCE: &[&str] = &[
    "timeline.trimVideo",
    "timeline.moveVideo",
    "timeline.moveClips",
    "timeline.trimClips",
    "timeline.appendVideo",
    "timeline.addChapter",
    "timeline.moveChapter",
    "timeline.trimAudio",
    "timeline.moveAudio",
    "subtitle.setCue",
    "asset.setPath",
    "asset.setTranscode",
    "asset.setBlurayTranscode",
];

/// Maximum number of undo snapshots retained.
pub const UNDO_LIMIT: usize = 100;

/// Interactive editing session.
#[derive(Default)]
pub struct Session {
    /// Current project document.
    pub project: Project,
    /// Path of the loaded or saved project file.
    pub path: Option<PathBuf>,
    /// Whether the project has unsaved changes.
    pub dirty: bool,
    /// Moves on with every change ([`Session::changed`]), so the autosave (M9.71) knows a state it has not written.
    pub revision: u64,
    /// Which document the session holds: a new number for each new, opened or reset project (M9.71), so the
    /// autosave copy of one is not taken for another's.
    document: u64,
    /// VM preview of a built disc (not part of the document, not undoable).
    pub(crate) preview: Preview,
    /// GOP starts of the video files chapters were placed on (not part of the document).
    pub(crate) gops: crate::gop::GopCache,
    undo: Vec<Project>,
    redo: Vec<Project>,
    /// How many undo steps the session has made (M6.1473; [`Session::steps_made`]).
    steps_made: u64,
    /// The label of the command behind each undo snapshot (same order as `undo`).
    undo_labels: Vec<&'static str>,
    /// The label of the command behind each redo snapshot (same order as `redo`).
    redo_labels: Vec<&'static str>,
    /// What each undo step did, when the caller named it ([`Session::note_last_step`], M6.530: the place a link
    /// goes to); same order as `undo`.
    undo_details: Vec<Option<String>>,
    /// The same for each redo step (same order as `redo`).
    redo_details: Vec<Option<String>>,
    /// The language of the words DiscCraft makes up for the project (M6.433), kept on every project the session
    /// holds (an undo brings back a snapshot taken before the language changed).
    words: disccraft_project::Words,
    /// The files made for the project before it had a file (M6.886, M6.968).
    own_files: crate::own_files::OwnFiles,
    /// What became of the streams of the Blu-ray playlists brought in as timelines (M6.1103; not part of the document).
    pub(crate) bluray_streams:
        BTreeMap<disccraft_project::TimelineId, crate::commands::BlurayStreams>,
    /// An undo group open ([`Session::begin_undo_group`], M6.697): what changes while it is open is one step.
    group: Option<UndoGroup>,
    /// M6.1356: where the builds of the project not saved yet kept their transcodes (beside the output), which its
    /// first `file.save` / `file.saveAs` takes along into the project's own cache, as the window's first save does.
    pub(crate) unsaved_cache: Option<PathBuf>,
    /// M6.1450: the names of the project's menus when it was opened, and those given to new menus since
    /// ([`Session::new_menu_name`]). Not part of the document, and not undone: Encore names a new menu after the copy
    /// of the library's PSD it makes for it, and the copy of a menu deleted or undone stays the project's until it is
    /// opened again (encore-behavior.md 9.113).
    menu_names: BTreeSet<String>,
    /// M6.1456: tells the media reader which files' sound that moved is heard as one: those the project says so of
    /// ([`Project::joined_sound_paths`], kept so by [`Session::sync_compositions`]).
    joined: disccraft_transcode::JoinedSounds,
    /// M6.1504: the project's file ([`Session::path`]) as this session read it or last wrote it, so that a save over
    /// another program's is told ([`Session::outside_change`]); `None` for a project it did not read from its file.
    pub(crate) stamp: Option<ProjectStamp>,
}

/// M6.1504: what saving over the project's file is refused for, when another program saved it after it was opened (or
/// saved) here: the last save replaced the other's without a word, and its changes were lost.
pub const SAVED_OUTSIDE: &str =
    "another program saved the project's file after DiscCraft opened it here";

/// M6.1504: another program saved the project's file after this session opened it or last saved it
/// ([`Session::outside_change`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutsideChange {
    /// The project's file.
    pub path: PathBuf,
    /// Its size as this session read or wrote it.
    pub was: u64,
    /// Its size now.
    pub now: u64,
}

impl std::fmt::Display for OutsideChange {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}: {SAVED_OUTSIDE} ({} bytes then, {} now), so nothing was written: open it again to take in those \
             changes, or save with \"replace\": true to put this project over them",
            self.path.display(),
            self.was,
            self.now
        )
    }
}

/// An open undo group: how deep it is nested, and whether a change in it has made its step yet.
#[derive(Debug, Clone, Copy, Default)]
struct UndoGroup {
    depth: u32,
    stepped: bool,
}

impl Session {
    /// Creates a new empty session.
    pub fn new() -> Self {
        Self {
            document: next_document(),
            ..Self::default()
        }
    }

    /// The document the session holds (see the field).
    pub fn document(&self) -> u64 {
        self.document
    }

    /// The project as the disc in the preview has it (M6.1168), by which the preview's state counts its menus and its
    /// titles: what a build leaves off the disc is not in it, and each button's transition is a hidden title. `None`
    /// while no preview is open.
    pub fn previewed(&self) -> Option<&Project> {
        self.preview.project()
    }

    /// The project has changed: it has unsaved changes, and a new revision.
    pub fn changed(&mut self) {
        self.dirty = true;
        self.revision = self.revision.wrapping_add(1);
    }

    /// Opens a project file.
    ///
    /// # Errors
    ///
    /// When it cannot be read or is no project this version reads: which file, and what is wrong with it (M6.995; the
    /// JSON reader's error alone named neither).
    pub fn open(path: &Path) -> Result<Self, String> {
        let (project, stamp) = load_stamped(path).map_err(|error| {
            let file = path.display();
            match error {
                ProjectError::Json(_) | ProjectError::WrongFormat(_) => {
                    format!("{file}: not a DiscCraft project, or a damaged one ({error})")
                }
                // M6.1212: with the version that saved it, when the file says so.
                ProjectError::UnsupportedVersion {
                    saved_by: Some(ref saved_by),
                    ..
                } => format!(
                    "{file}: saved by DiscCraft {saved_by}, newer than this DiscCraft {} ({error})",
                    disccraft_project::version::text()
                ),
                ProjectError::UnsupportedVersion { saved_by: None, .. } => {
                    format!("{file}: saved by a newer version of DiscCraft ({error})")
                }
                // It names the file itself.
                ProjectError::Io { .. } => error.to_string(),
                _ => format!("{file}: {error}"),
            }
        })?;
        let mut session = Self::of(project, Some(path.to_path_buf()));
        session.stamp = Some(stamp);
        Ok(session)
    }

    /// A session of `project`, read from a project file (that at `path`, or a copy of it).
    pub fn of(mut project: Project, path: Option<PathBuf>) -> Self {
        crate::old_lengths::keep(&mut project);
        // M6.1330: the pictures kept in converted buttons' frames as their pixels.
        crate::kept_pictures::make_pixels(&mut project);
        let mut session = Self {
            project,
            path,
            dirty: false,
            revision: 0,
            document: next_document(),
            preview: Preview::default(),
            gops: crate::gop::GopCache,
            undo: Vec::new(),
            redo: Vec::new(),
            steps_made: 0,
            undo_labels: Vec::new(),
            redo_labels: Vec::new(),
            undo_details: Vec::new(),
            redo_details: Vec::new(),
            own_files: crate::own_files::OwnFiles::default(),
            words: disccraft_project::Words::default(),
            bluray_streams: BTreeMap::new(),
            group: None,
            unsaved_cache: None,
            menu_names: BTreeSet::new(),
            joined: disccraft_transcode::JoinedSounds::new(),
            stamp: None,
        };
        session.sync_compositions();
        session.menu_names = menu_names_of(&session.project);
        crate::old_lengths::end_with_pictures(&mut session);
        crate::old_lengths::play_whole_videos(&mut session);
        session
    }

    /// The name a new menu called `base` gets (M6.1450, Encore's: encore-behavior.md 9.113): `base`, or `base 2`, …
    /// when a menu the project had when it was opened, or one made since, had that name. A menu deleted, or one whose
    /// making was undone, keeps its name taken until the project is opened again; a menu given another name does not
    /// free its first one, nor take the new one (Encore gives two menus the same name then).
    #[must_use]
    pub fn new_menu_name(&self, base: &str) -> String {
        disccraft_project::free_name(base, self.menu_names.iter().map(String::as_str))
    }

    /// Takes `name` for a new menu ([`Session::new_menu_name`]).
    pub(crate) fn note_menu_name(&mut self, name: &str) {
        let _ = self.menu_names.insert(name.to_owned());
    }

    /// Makes up the project's words (default names, a menu's PSD layers) in `words`: the display language.
    pub fn set_words(&mut self, words: disccraft_project::Words) {
        self.words = words;
        self.project.words = words;
    }

    /// Saves the project to the given path, or to the current path.
    pub fn save(&mut self, path: Option<&Path>) -> Result<PathBuf, String> {
        let target = match path {
            Some(path) => path.to_path_buf(),
            None => self
                .path
                .clone()
                .ok_or_else(|| "no path known".to_string())?,
        };
        let old = self.path.clone();
        let saved = self.save_alone(&target)?;
        // M6.636: saved elsewhere, the project takes its transcodes along.
        if let Some(old) = old.filter(|old| *old != target) {
            let _ = disccraft_build::move_project_cache(&old, &target);
        }
        Ok(saved)
    }

    /// [`Session::save`] to `target`, the transcodes left where they are (M6.1132).
    ///
    /// M6.1504: not over the project's own file when another program saved it after the session opened it or last saved
    /// it ([`Session::outside_change`]): the error says so ([`SAVED_OUTSIDE`]) and nothing is written, until the file as
    /// it is now is taken to be saved over ([`Session::take_file_as_it_is`]).
    pub(crate) fn save_alone(&mut self, target: &Path) -> Result<PathBuf, String> {
        if let Some(change) = self.outside_change(target) {
            return Err(change.to_string());
        }
        let target = target.to_path_buf();
        // M6.886: what was made for the project before it had a file (in the temporary folder) is kept beside it now.
        let brought = self.own_files.bring(&self.project, &target);
        // M6.1394: the marks of videos whose sound is still being read are not saved: their reads are waited for.
        {
            let _wait = disccraft_transcode::NoWait::begin(false);
            let _ = crate::commands::settle_sound_marks(&mut self.project);
        }
        let states = self.undo.iter_mut().chain(&mut self.redo);
        for project in states.chain(std::iter::once(&mut self.project)) {
            crate::own_files::point(project, &brought);
        }
        let stamp = save_stamped(&self.project, &target).map_err(|error| error.to_string())?;
        self.stamp = Some(stamp);
        self.path = Some(target.clone());
        self.dirty = false;
        // (Saved, its builds keep their transcodes beside the project file: M6.633.)
        self.unsaved_cache = None;
        Ok(target)
    }

    /// M6.1504: whether another program saved the project's file after this session opened it or last saved it, when
    /// `target` is that file: what a save there would replace. `None` for another file, a project the session did not
    /// read from its file, a file that is gone (it is saved anew), and one whose bytes are as they were (a time alone that
    /// moved, as a NAS or a sync tool leaves one).
    pub fn outside_change(&mut self, target: &Path) -> Option<OutsideChange> {
        let own = self.path.as_deref()?;
        if !same_file(own, target) {
            return None;
        }
        match self.stamp.as_mut()?.since(target) {
            SinceStamp::Changed { was, now } => Some(OutsideChange {
                path: target.to_path_buf(),
                was,
                now,
            }),
            SinceStamp::Same | SinceStamp::Gone => None,
        }
    }

    /// M6.1504: the project's file as it is now is the one the session saves over without a word: the user chose to
    /// replace another program's save ([`Session::outside_change`]), or the project came from an autosave copy of it.
    pub fn take_file_as_it_is(&mut self) {
        self.stamp = self.path.as_deref().and_then(ProjectStamp::read);
    }

    /// M6.1510: the project's file as this session last read or wrote it, which its autosave copy keeps
    /// ([`disccraft_project::to_recovery_json`]); `None` for a project it did not read from its file.
    pub fn file_stamp(&self) -> Option<&ProjectStamp> {
        self.stamp.as_ref()
    }

    /// M6.1510: the project came from an autosave copy that kept its file as the session that wrote the copy last read
    /// or wrote it (`kept`, [`disccraft_project::from_recovery_json`]): a save over the file asks when another program
    /// saved it since then, also before the recovery (it asked only of a save after it). A copy of a DiscCraft before
    /// keeps none: the file as it is now is taken ([`Session::take_file_as_it_is`]).
    pub fn recovered_from(&mut self, kept: Option<ProjectStamp>) {
        match kept {
            Some(stamp) if self.path.is_some() => self.stamp = Some(stamp),
            _ => self.take_file_as_it_is(),
        }
    }

    /// M6.1356: where the builds (and Transcode Now) of the project not saved yet kept their transcodes, beside their
    /// output; `None` once it is saved, and when they kept them in a cache named for builds to share.
    pub fn unsaved_cache(&self) -> Option<&Path> {
        self.unsaved_cache.as_deref()
    }

    /// The file to take in when the one at `path` was saved in another app: the project's own, when the app still has
    /// the one open that was made before the project had a file (M6.886), with what was saved in it.
    pub fn edited_outside(&self, path: &Path) -> PathBuf {
        self.own_files.edited_outside(path)
    }

    /// Where the subtitles and the sound taken out of video files and discs go: `<project>.subtitles` beside the
    /// project file; before it has one, a temporary folder of this session (M6.968).
    pub fn subtitle_folder(&self) -> PathBuf {
        self.own_files.subtitle_folder(self.path.as_deref())
    }

    /// Where the files made for the other apps go (a menu's PSD, an EffectCraft project, a picture of the Library):
    /// `<project>.menus` beside the project file; before it has one, a temporary folder of this session (M6.968).
    pub fn menu_folder(&self) -> PathBuf {
        self.own_files.menu_folder(self.path.as_deref())
    }

    /// `file` in [`Session::menu_folder`] or [`Session::subtitle_folder`] is as DiscCraft made it: it goes with the
    /// session's temporary folder. One another app saves there later stays.
    pub fn made_file(&self, file: &Path) {
        self.own_files.made(file);
    }

    /// `file` in [`Session::subtitle_folder`] is yet to be made: what there is of it goes with the session's temporary
    /// folder, unless it is finished ([`Session::made_file`]) and another app saves it later.
    pub(crate) fn making_file(&mut self, file: &Path) {
        self.own_files.making(file);
    }

    /// Whether a file DiscCraft makes has the name of `file`, or will have it (M6.1018: [`Session::making_file`]).
    pub(crate) fn has_file(&self, file: &Path) -> bool {
        self.own_files.has(file)
    }

    /// Where the file made at `file` is for the project now (M6.1016): a save may have brought it beside the project.
    pub(crate) fn place_of(&self, file: &Path) -> PathBuf {
        let file = std::path::absolute(file).unwrap_or_else(|_| file.to_path_buf());
        self.own_files.place_of(&file).to_path_buf()
    }

    /// The files the project saved last uses that could not be put beside it: they are in the temporary folder.
    pub fn left_behind(&self) -> &[PathBuf] {
        self.own_files.left_behind()
    }

    /// The project is the autosaved copy of a DiscCraft that did not end as it should: the temporary files made for
    /// it are this session's now (M6.968).
    pub fn adopt_files(&mut self) {
        self.own_files.adopt(&self.project);
    }

    /// M6.1427: closes the media files kept open for the project that `next`, the project taking its place, does not use
    /// (File ▸ New, another project opened). They stayed open until DiscCraft quit: on Windows the folder they were in could
    /// not be moved or renamed, nor their drive ejected.
    pub fn close_media_for(&self, next: &Project) {
        close_dropped_media(&self.project, next);
    }

    /// The temporary files made for the project go: DiscCraft quits, or another project takes its place.
    pub fn release_files(&mut self) {
        self.own_files = crate::own_files::OwnFiles::default();
    }

    /// Tells the media reader which composition each EffectCraft project asset shows, so that every use of the
    /// asset (length, pictures, the build) renders the chosen one. (And the pixel aspect ratios and, M6.1456, the sound
    /// that moved and is heard as one, that the project chose for its files.)
    pub(crate) fn sync_compositions(&self) {
        let chosen = self
            .project
            .assets
            .values()
            .filter_map(|asset| {
                let name = asset.composition.clone()?;
                Some((PathBuf::from(&asset.path), name))
            })
            .collect();
        disccraft_transcode::set_compositions(chosen);
        // And which files' pixels are as wide as the project says (Interpret Footage).
        disccraft_transcode::set_pixel_aspects(self.project.pixel_aspects());
        // M6.1456: and which files' sound that moved is heard as one.
        self.joined.set(self.project.joined_sound_paths());
    }

    /// Executes a command by id.
    pub fn execute(&mut self, id: &str, params: &Value) -> CommandResult {
        match find_command(id) {
            Some(spec) => self.execute_spec(spec, params),
            None => Err(format!("unknown command: {id}")),
        }
    }

    /// [`Session::execute`] of the command `spec`.
    fn execute_spec(&mut self, spec: &CommandSpec, params: &Value) -> CommandResult {
        self.sync_compositions();
        // M6.1394: a video whose sound was being read when it was imported gets its mark once it is read, before the
        // command (and its undo step) sees the project. (M6.1456: and the media reader hears its sound so.)
        if crate::commands::settle_sound_marks(&mut self.project) {
            self.changed();
            self.sync_compositions();
        }
        self.project.words = self.words;

        if let Err(reason) = (spec.enabled)(self) {
            return Err(format!("{}: {}", spec.id, reason));
        }

        let empty = Value::Object(Map::new());
        let params = if params.is_null() { &empty } else { params };

        // M6.1399: whether the command asks for GOPs still being read (an edit put off for them: `disccraft_transcode::PutOff`).
        let asked = disccraft_transcode::asked_unread();
        if spec.journal {
            let snapshot = self.project.clone();
            // (M6.1610: up to the undo step, with what is looked at after the edit.)
            let _look = LOOKED_AT_ONCE
                .contains(&spec.id)
                .then(disccraft_transcode::OneLook::new);
            let result = self.run_guarded(spec, params);

            match result {
                // (Also one that failed: it may have failed for what it was not told.)
                _ if disccraft_transcode::asked_unread() != asked => {
                    self.project = snapshot;
                    Err(crate::STILL_READING.to_owned())
                }
                Ok(value) => {
                    // M6.766: threaded texts flow through their frames again after every change.
                    for menu in self.project.menus.values_mut() {
                        if menu.texts.iter().any(|text| text.thread.is_some()) {
                            disccraft_menu::flow_threads(menu);
                        }
                    }
                    // M6.1267: a menu's colour set and Automatically Route Buttons set on any of its pages are the
                    // whole menu's, as in Encore.
                    self.project.follow_menu_settings(&snapshot);
                    // M6.1275: and the menus on Menu Default share one set, as in Encore: what changes it for one
                    // changes it for all of them.
                    self.project.follow_menu_default(&snapshot);
                    // M6.1377: and the menus on a named set share it too.
                    self.project.follow_named_color_sets(&snapshot);
                    // M6.1382: and the timelines and slideshows on a named subtitle set.
                    self.project.follow_named_subtitle_sets(&snapshot);
                    // M6.1613: a timeline this edit left with nothing to play (its video and its sound taken off) keeps
                    // no black after its end ([`disccraft_project::Timeline::end_gap`], M6.1605): it goes with the sound
                    // it was kept for, as the end of an audio clip that its file no longer fills goes with the clip in
                    // Encore CS6. It stayed: the Timeline Viewer and `timeline.clips` had the timeline last that long,
                    // while the disc made a moment of black of it.
                    for (id, timeline) in &mut self.project.timelines {
                        if timeline.end_gap > 0
                            && timeline.plays_nothing()
                            && snapshot
                                .timelines
                                .get(id)
                                .is_some_and(|old| !old.plays_nothing())
                        {
                            timeline.end_gap = 0;
                        }
                    }
                    // M6.1344: a timeline ends where it does now: the layer break an edit left past that goes, as one
                    // on the end of a clip trimmed off does. (M6.1348: the chapters stay, as in Encore CS6: the title
                    // goes on to them.) M6.1601: and the poster frames. M6.1606: looked at after any edit that may
                    // make a timeline that holds one of them shorter (of its clips, sound, subtitle tracks or chapters'
                    // times, or of a file it plays: another file in a clip's place, the cues of its subtitles), whatever
                    // the timeline was: M6.1344 and M6.1601 looked only at a timeline that had black after its video
                    // before the edit, and not at the chapters and the files, so a timeline of sound only trimmed or
                    // without its sound, a subtitle taken off its file and a chapter past the end taken off left them
                    // past the end (the build stopped at the layer break).
                    let as_long =
                        |a: &disccraft_project::Timeline, b: &disccraft_project::Timeline| {
                            a.videos() == b.videos()
                                && a.video_trims == b.video_trims
                                && a.video_gaps == b.video_gaps
                                && a.end_gap == b.end_gap
                                && a.audio == b.audio
                                && a.subtitles == b.subtitles
                                && a.chapters.len() == b.chapters.len()
                                && (a.chapters.iter().zip(&b.chapters))
                                    .all(|(a, b)| a.time == b.time)
                                && !plays_another(&snapshot, &self.project, a)
                        };
                    let layer_break = self
                        .project
                        .settings
                        .layer_break
                        .map(|point| point.timeline);
                    let past: Vec<disccraft_project::TimelineId> = self
                        .project
                        .timelines
                        .iter()
                        .filter(|(id, new)| {
                            let holds = layer_break == Some(**id)
                                || new.chapters.iter().any(|chapter| chapter.poster.is_some());
                            holds
                                && snapshot
                                    .timelines
                                    .get(id)
                                    .is_some_and(|old| !as_long(new, old))
                        })
                        .map(|(id, _)| *id)
                        .collect();
                    for id in past {
                        crate::commands::drop_past_the_end(self, id);
                    }
                    // Reject only errors this command introduced, so a project loaded with
                    // existing errors can still be edited (and repaired). Errors Encore lets an
                    // edit make (overlapping buttons) are left to the project check and the build.
                    let before = snapshot.check();
                    // (M6.1399: and what it changed after it, from what was not known yet.)
                    if disccraft_transcode::asked_unread() != asked {
                        self.project = snapshot;
                        return Err(crate::STILL_READING.to_owned());
                    }
                    let new_errors: Vec<_> = self
                        .project
                        .check()
                        .into_iter()
                        .filter(|p| {
                            p.severity == Severity::Error
                                && !before.contains(p)
                                && !EDITS_MAY_MAKE.contains(&p.code.as_str())
                        })
                        .collect();
                    if has_errors(&new_errors) {
                        self.project = snapshot;
                        let details: Vec<String> = new_errors
                            .iter()
                            .map(|problem| format!("{}: {}", problem.code, problem.message))
                            .collect();
                        return Err(format!(
                            "{}: validation failed: {}",
                            spec.id,
                            details.join("; ")
                        ));
                    }

                    // M6.1427: the files of assets deleted or given another file are closed.
                    close_dropped_media(&snapshot, &self.project);
                    // M6.697: in an undo group, the group's first change makes its step; the later ones go into it.
                    let in_step = self.group.is_some_and(|group| group.stepped);
                    if self.project != snapshot && in_step {
                        self.redo.clear();
                        self.redo_labels.clear();
                        self.redo_details.clear();
                        self.changed();
                    } else if self.project != snapshot {
                        if let Some(group) = self.group.as_mut() {
                            group.stepped = true;
                        }
                        self.undo.push(snapshot);
                        self.steps_made = self.steps_made.wrapping_add(1);
                        self.undo_labels.push(spec.label);
                        self.undo_details.push(None);
                        if self.undo.len() > UNDO_LIMIT {
                            self.undo.remove(0);
                            if !self.undo_labels.is_empty() {
                                let _ = self.undo_labels.remove(0);
                            }
                            if !self.undo_details.is_empty() {
                                let _ = self.undo_details.remove(0);
                            }
                        }
                        self.redo.clear();
                        self.redo_labels.clear();
                        self.redo_details.clear();
                        self.changed();
                    }

                    Ok(value)
                }
                Err(message) => {
                    self.project = snapshot;
                    Err(message)
                }
            }
        } else {
            let result = self.run_guarded(spec, params);
            if disccraft_transcode::asked_unread() == asked {
                result
            } else {
                Err(crate::STILL_READING.to_owned())
            }
        }
    }

    /// Runs `spec`. M6.998: a fault in it (a reader of other programs' files that a damaged file leads astray) is its
    /// error. Commands run in the window's own thread, so DiscCraft ended there, with the project as it was last saved.
    fn run_guarded(&mut self, spec: &CommandSpec, params: &Value) -> CommandResult {
        let run = std::panic::AssertUnwindSafe(|| (spec.run)(self, params));
        std::panic::catch_unwind(run).unwrap_or_else(|fault| Err(fault_words(spec.id, &*fault)))
    }

    /// `asset.frame` for the window, without JSON (M6.1376): the picture's pixels as bytes, not as a list of a million
    /// numbers made, copied and read back, which was two fifths of the window's work while the Flowchart filled in its
    /// chapters' pictures. Run as [`Session::execute`] runs a command that is no edit: a fault in it is its error.
    pub fn asset_frame(&mut self, params: &Value) -> Result<crate::FrameAnswer, String> {
        self.sync_compositions();
        self.project.words = self.words;
        let run = std::panic::AssertUnwindSafe(|| crate::commands::frame_answer(self, params));
        std::panic::catch_unwind(run)
            .unwrap_or_else(|fault| Err(fault_words("asset.frame", &*fault)))
    }

    /// M6.1397: [`Session::asset_frame`] without making the picture: what of the project it is made with, to make on a
    /// thread of its own ([`crate::FrameMaking::make`]), so that reading and decoding its file does not hold the window
    /// (the Flowchart's chapter pictures), or the answer at once (the file still opening).
    pub fn frame_asked(&mut self, params: &Value) -> Result<crate::FrameAsked, String> {
        self.sync_compositions();
        self.project.words = self.words;
        let run = std::panic::AssertUnwindSafe(|| crate::commands::frame_asked(self, params));
        std::panic::catch_unwind(run)
            .unwrap_or_else(|fault| Err(fault_words("asset.frame", &*fault)))
    }

    /// Opens an undo group (M6.697): the commands run until [`Session::end_undo_group`] that change the project make
    /// one step, named after the first of them: one Edit ▸ Undo takes back all that one thing the user did changed (an
    /// import of several files, a menu imported with the Title button and First Play set to it), one Redo does it all
    /// again. Groups nest: the outermost one is the step. An undo or redo in a group ends its step (what changes after
    /// it is a new step).
    pub fn begin_undo_group(&mut self) {
        match self.group.as_mut() {
            Some(group) => group.depth = group.depth.saturating_add(1),
            None => {
                self.group = Some(UndoGroup {
                    depth: 1,
                    stepped: false,
                })
            }
        }
    }

    /// Closes the undo group [`Session::begin_undo_group`] opened (the outermost one closes the step).
    pub fn end_undo_group(&mut self) {
        if let Some(group) = self.group.as_mut() {
            group.depth = group.depth.saturating_sub(1);
            if group.depth == 0 {
                self.group = None;
            }
        }
    }

    /// M6.1497: what changes in the open undo group goes into the last step instead of making one of its own (the arrow
    /// keys' moves one after another, which Encore takes back with one Undo). Nothing without an open group or a step.
    pub fn join_last_step(&mut self) {
        if self.undo.is_empty() {
            return;
        }
        if let Some(group) = self.group.as_mut() {
            group.stepped = true;
        }
    }

    /// The step an open undo group made is over: what changes next makes a new one.
    fn end_group_step(&mut self) {
        if let Some(group) = self.group.as_mut() {
            group.stepped = false;
        }
    }

    /// Returns true when an undo snapshot is available.
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// Returns true when a redo snapshot is available.
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// The label of the command the next undo takes back ("ボタンを追加"), like Encore's "〜の取り消し".
    pub fn undo_label(&self) -> Option<&'static str> {
        self.undo_labels.last().copied()
    }

    /// The label of the command the next redo applies again.
    pub fn redo_label(&self) -> Option<&'static str> {
        self.redo_labels.last().copied()
    }

    /// The labels of the steps that can be undone, oldest first (the last is the next undo).
    pub fn undo_labels(&self) -> &[&'static str] {
        &self.undo_labels
    }

    /// Names what the step just done did, after its label (M6.530: "Set Link" with the place the link goes to). A
    /// caller calls it right after a command that added a step; it names the newest step.
    pub fn note_last_step(&mut self, detail: String) {
        if let Some(slot) = self.undo_details.last_mut() {
            *slot = Some(detail);
        }
    }

    /// What the next undo takes back, when its step was named ([`Session::note_last_step`]).
    pub fn undo_detail(&self) -> Option<&str> {
        self.undo_details.last().and_then(Option::as_deref)
    }

    /// What the next redo applies again, when its step was named.
    pub fn redo_detail(&self) -> Option<&str> {
        self.redo_details.last().and_then(Option::as_deref)
    }

    /// What each step that can be undone did, when named (same order as [`Session::undo_labels`]).
    pub fn undo_details(&self) -> &[Option<String>] {
        &self.undo_details
    }

    /// What each step that can be redone did, when named (same order as [`Session::redo_labels`]).
    pub fn redo_details(&self) -> &[Option<String>] {
        &self.redo_details
    }

    /// The labels of the steps that can be redone, farthest first (the last is the next redo).
    pub fn redo_labels(&self) -> &[&'static str] {
        &self.redo_labels
    }

    /// How many steps can be undone.
    pub fn undo_depth(&self) -> usize {
        self.undo.len()
    }

    /// How many undo steps the session has made since it began (M6.1473): an undo or a redo makes none, and a step a
    /// full history ([`UNDO_LIMIT`]) dropped for a new one still counts. What one thing done added is the difference,
    /// where the depth of the history ([`Session::undo_depth`]) stays at the limit (the sweep's check of an undo took
    /// that for the steps added).
    pub fn steps_made(&self) -> u64 {
        self.steps_made
    }

    /// How many steps can be redone.
    pub fn redo_depth(&self) -> usize {
        self.redo.len()
    }

    /// Restores the previous project snapshot.
    pub fn undo(&mut self) -> Result<(), String> {
        let Some(previous) = self.undo.pop() else {
            return Err("nothing to undo".to_string());
        };

        self.redo.push(self.project.clone());
        if let Some(label) = self.undo_labels.pop() {
            self.redo_labels.push(label);
        }
        if let Some(detail) = self.undo_details.pop() {
            self.redo_details.push(detail);
        }
        close_dropped_media(&self.project, &previous);
        self.project = previous;
        self.project.words = self.words;
        self.changed();
        self.end_group_step();
        Ok(())
    }

    /// Re-applies the next project snapshot.
    pub fn redo(&mut self) -> Result<(), String> {
        let Some(next) = self.redo.pop() else {
            return Err("nothing to redo".to_string());
        };

        self.undo.push(self.project.clone());
        if let Some(label) = self.redo_labels.pop() {
            self.undo_labels.push(label);
        }
        if let Some(detail) = self.redo_details.pop() {
            self.undo_details.push(detail);
        }
        close_dropped_media(&self.project, &next);
        self.project = next;
        self.project.words = self.words;
        self.changed();
        self.end_group_step();
        Ok(())
    }

    /// Notes the DVD image just built from the project and its layer break ([`Project::note_built_image`]), in the
    /// project and in every state undo and redo go to (M6.906): the image is a file on the disk, not a step of the
    /// work, so taking a step back does not take it away. Until then undo after a build brought back the record of the
    /// image before it, or none.
    pub fn note_built_image(
        &mut self,
        image: &std::path::Path,
        bytes: u64,
        found: Option<&disccraft_project::LayerBreak>,
    ) {
        for state in self.undo.iter_mut().chain(&mut self.redo) {
            state.note_built_image(image, bytes, found.cloned());
        }
        if self.project.note_built_image(image, bytes, found.cloned()) {
            self.changed();
        }
    }

    /// Replaces the project and clears undo/redo history.
    pub(crate) fn reset(&mut self, project: Project) {
        self.close_media_for(&project);
        self.menu_names = menu_names_of(&project);
        self.project = project;
        self.project.words = self.words;
        self.undo.clear();
        self.redo.clear();
        self.undo_labels.clear();
        self.redo_labels.clear();
        self.undo_details.clear();
        self.redo_details.clear();
        self.end_group_step();
        self.document = next_document();
        self.release_files();
        self.unsaved_cache = None;
        self.stamp = None;
    }
}

/// M6.1606: whether a file `timeline` plays (its video clips, its sound clips and its subtitle tracks) is another in
/// `project` than in `before`: another file put in an asset's place, or the cues of a subtitle file edited.
fn plays_another(
    before: &disccraft_project::Project,
    project: &disccraft_project::Project,
    timeline: &disccraft_project::Timeline,
) -> bool {
    let sounds = (timeline.audio.iter())
        .flat_map(|track| track.clips().into_iter().map(|(_, clip)| clip.asset));
    let subtitles = timeline.subtitles.iter().map(|track| track.asset);
    (timeline.videos().into_iter())
        .chain(sounds)
        .chain(subtitles)
        .any(|asset| before.assets.get(&asset) != project.assets.get(&asset))
}

/// M6.1504: whether `a` and `b` name the same file, however they are written (both are there to be told so; else as
/// their absolute paths read).
fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => {
            let absolute =
                |path: &Path| std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
            absolute(a) == absolute(b)
        }
    }
}

/// The names of `project`'s menus (M6.1450: what a new menu's name counts when the project is opened).
fn menu_names_of(project: &Project) -> BTreeSet<String> {
    project
        .menus
        .values()
        .map(|menu| menu.name.clone())
        .collect()
}

/// M6.1427: closes the media files kept open for assets of `before` that `after` does not use any more (an asset deleted, its
/// file replaced, the project closed): they stayed open until DiscCraft quit, so on Windows the folder they were in could not
/// be moved or renamed, nor their drive ejected. Asked for again (an undo), a file is opened again.
fn close_dropped_media(before: &Project, after: &Project) {
    for file in dropped_media(before, after) {
        disccraft_transcode::close_media(&file);
    }
}

/// The media files of the assets of `before` that `after` does not use any more ([`close_dropped_media`]).
fn dropped_media(before: &Project, after: &Project) -> std::collections::BTreeSet<PathBuf> {
    // (The file read for an asset is its own, or one made of it: `Asset::media_file`.)
    let same = |old: &disccraft_project::Asset, new: &disccraft_project::Asset| {
        old.path == new.path && old.media_file() == new.media_file()
    };
    let gone: Vec<&disccraft_project::Asset> = before
        .assets
        .iter()
        .filter(|(id, old)| after.assets.get(id).is_none_or(|new| !same(old, new)))
        .map(|(_, old)| old)
        .collect();
    if gone.is_empty() {
        return std::collections::BTreeSet::new();
    }
    let files = |asset: &disccraft_project::Asset| {
        [PathBuf::from(&asset.path), asset.media_file().into_owned()]
    };
    let used: std::collections::BTreeSet<PathBuf> = after.assets.values().flat_map(files).collect();
    gone.into_iter()
        .flat_map(files)
        .filter(|file| !used.contains(file))
        .collect()
}

/// The error of command `id` that stopped by `fault` (a panic's payload).
fn fault_words(id: &str, fault: &(dyn std::any::Any + Send)) -> String {
    let what = fault
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| fault.downcast_ref::<&str>().copied())
        .unwrap_or("no message");
    format!("{id}: stopped by an internal error, the project is as it was before ({what})")
}

/// A new document number (see [`Session::document`]); never 0, which a default session holds.
fn next_document() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::Session;
    use disccraft_project::{FrameRate, Link};
    use serde_json::{Map, Value};

    /// M6.1610: the edits that look at each file once are edits (each one makes an undo step), by their names.
    #[test]
    fn the_edits_that_look_once_are_edits() {
        for id in super::LOOKED_AT_ONCE {
            let spec = crate::commands::find_command(id);
            assert!(spec.is_some_and(|spec| spec.journal), "{id}");
        }
    }

    /// M6.1504: a save over the project's file that another program saved after the session opened it (another `run`,
    /// another DiscCraft) is refused with what to do, and nothing is written; with `"replace": true` it is saved over.
    /// The session's own save, a time alone that moved, a file that went, another file (`file.saveAs`) and a project
    /// opened again are saved without a word. (Before, both saved, and the last one replaced the other's.)
    #[test]
    fn a_save_over_another_programs_save_is_refused() -> Result<(), Box<dyn std::error::Error>> {
        use serde_json::json;
        let dir = disccraft_test_support::TempDir::new("session-saved-outside")?;
        let path = dir.join("disc.dcproj");
        let _ = Session::new().save(Some(&path))?;
        let names = |path: &std::path::Path| -> Result<Vec<String>, Box<dyn std::error::Error>> {
            let project = disccraft_project::load(path)?;
            let mut names: Vec<String> =
                project.timelines.values().map(|t| t.name.clone()).collect();
            names.sort();
            Ok(names)
        };
        let edit = |session: &mut Session, name: &str| {
            session.execute("timeline.create", &json!({ "name": name }))
        };

        let mut first = Session::open(&path)?;
        let mut second = Session::open(&path)?;
        let _ = edit(&mut first, "First")?;
        let _ = edit(&mut second, "Second")?;
        let _ = first.execute("file.save", &json!({}))?;
        assert!(first.outside_change(&path).is_none());
        let change = second.outside_change(&path).ok_or("no change seen")?;
        assert!(change.now > change.was, "{change:?}");
        let refused = second
            .execute("file.save", &json!({}))
            .err()
            .ok_or("saved over")?;
        assert!(
            refused.contains(super::SAVED_OUTSIDE) && refused.contains("\"replace\": true"),
            "{refused}"
        );
        assert!(refused.contains(&path.display().to_string()), "{refused}");
        assert!(second.dirty);
        assert_eq!(names(&path)?, ["First"]);
        // And so are `file.saveAs` to its own file, and the session's own save.
        assert!(
            second
                .execute("file.saveAs", &json!({ "path": &path }))
                .is_err()
        );
        assert!(second.save(None).is_err());
        assert_eq!(names(&path)?, ["First"]);

        let _ = second.execute("file.save", &json!({ "replace": true }))?;
        assert!(!second.dirty);
        assert_eq!(names(&path)?, ["Second"]);
        // Now the first one is the one told.
        let _ = edit(&mut first, "First again")?;
        assert!(first.save(None).is_err());

        // A time alone that moved: the same bytes, saved without a word.
        let _ = edit(&mut second, "Third")?;
        let later = std::fs::metadata(&path)?.modified()? + std::time::Duration::from_secs(60);
        std::fs::File::options()
            .write(true)
            .open(&path)?
            .set_modified(later)?;
        let _ = second.execute("file.save", &json!({}))?;
        // A file that went: saved anew.
        let _ = edit(&mut second, "Fourth")?;
        std::fs::remove_file(&path)?;
        let _ = second.execute("file.save", &json!({}))?;
        assert_eq!(names(&path)?, ["Fourth", "Second", "Third"]);

        // Another file: no question (the first is still behind), and that one is its file now.
        let other = dir.join("other.dcproj");
        let _ = first.execute("file.saveAs", &json!({ "path": &other }))?;
        assert_eq!(names(&other)?, ["First", "First again"]);
        // Opened again: the file as it is now.
        let _ = first.execute(
            "file.open",
            &json!({ "path": &path, "discardChanges": true }),
        )?;
        let _ = edit(&mut first, "Fifth")?;
        let _ = first.execute("file.save", &json!({}))?;
        assert_eq!(names(&path)?, ["Fifth", "Fourth", "Second", "Third"]);
        Ok(())
    }

    /// M6.1427: closing the project (File ▸ New, or another project opened) closes the media files it kept open that the
    /// next one does not use, and so does deleting an asset or giving it another file (and the undo or redo that takes
    /// one away). They stayed open until DiscCraft quit: on Windows the folder they were in could not be moved or renamed,
    /// nor their drive ejected.
    #[test]
    fn the_media_files_of_a_closed_project_are_closed() -> Result<(), Box<dyn std::error::Error>> {
        use std::path::Path;
        let dir = disccraft_test_support::TempDir::new("session-closed-media")?;
        let (used, kept) = (dir.join("used.png"), dir.join("kept.png"));
        let picture = disccraft_test_support::pictures::stored_png(64, 48, [9, 99, 199]);
        // M6.1684: opened, and asked for again while it is waited for: the tests running alongside can push it out of the
        // files kept open (more than 64 of them, or their tables more than 256 MB), and nothing opens one let go of again
        // unless it is asked for. It was asked for once: in a run of all the tests, the second kept.png was waited for as
        // long as a test waits.
        let opened = |path: &Path| {
            let began = std::time::Instant::now();
            while !disccraft_transcode::media_open(path)
                && began.elapsed() < disccraft_test_support::LONGEST_WAIT
            {
                disccraft_transcode::warm(path);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            disccraft_transcode::media_open(path)
        };
        let mut session = Session::new();
        for path in [&used, &kept] {
            std::fs::write(path, &picture)?;
            let _ = session.execute("asset.import", &serde_json::json!({ "path": path }))?;
            assert!(opened(path), "{}", path.display());
        }
        // Another project, which uses one of them. (Whether the one it uses stays open is asked of the list, not of the
        // files kept open: other tests running alongside can push it out of them.)
        let mut other = disccraft_project::Project::default();
        let _ = other.add_asset(&kept)?;
        assert_eq!(
            super::dropped_media(&session.project, &other),
            std::collections::BTreeSet::from([used.clone()])
        );
        session.reset(other);
        assert!(!disccraft_transcode::media_open(&used));
        let _ = session.execute("file.new", &serde_json::json!({ "discardChanges": true }))?;
        assert!(!disccraft_transcode::media_open(&kept));

        // An asset deleted, and its deletion undone and done again; an asset given another file.
        let asset = |answer: serde_json::Value| answer["asset"].as_u64().unwrap_or_default();
        let one = asset(session.execute("asset.import", &serde_json::json!({ "path": &used }))?);
        let two = asset(session.execute("asset.import", &serde_json::json!({ "path": &kept }))?);
        for path in [&used, &kept] {
            assert!(opened(path), "{}", path.display());
        }
        let _ = session.execute(
            "project.remove",
            &serde_json::json!({ "kind": "asset", "id": one }),
        )?;
        assert!(!disccraft_transcode::media_open(&used));
        session.undo()?;
        assert!(opened(&used));
        session.redo()?;
        assert!(!disccraft_transcode::media_open(&used));
        let other = dir.join("other.png");
        std::fs::write(&other, &picture)?;
        let _ = session.execute(
            "asset.setPath",
            &serde_json::json!({ "asset": two, "path": &other, "others": false }),
        )?;
        assert!(!disccraft_transcode::media_open(&kept));
        Ok(())
    }

    /// M6.1212: a project of a newer schema is refused with the version that saved it, when the file says so.
    #[test]
    fn a_newer_project_names_the_disccraft_that_saved_it() -> Result<(), Box<dyn std::error::Error>>
    {
        let dir = disccraft_test_support::TempDir::new("session-newer")?;
        let path = dir.join("Newer.dcproj");
        let mut file =
            serde_json::json!({ "format": "disccraft-project", "version": 4, "project": {} });
        std::fs::write(&path, file.to_string())?;
        let error = Session::open(&path).err().unwrap_or_default();
        assert_eq!(
            error,
            format!(
                "{}: saved by a newer version of DiscCraft (unsupported project schema version: 4)",
                path.display()
            )
        );
        file["savedBy"] = Value::from("0.1.0-alpha.32");
        std::fs::write(&path, file.to_string())?;
        let error = Session::open(&path).err().unwrap_or_default();
        assert_eq!(
            error,
            format!(
                "{}: saved by DiscCraft 0.1.0-alpha.32, newer than this DiscCraft {} (unsupported project schema version: 4)",
                path.display(),
                disccraft_project::version::text()
            )
        );
        Ok(())
    }

    /// M6.998: a command that panics reports it, the project and its history stay, and the next command runs.
    #[test]
    fn a_command_that_panics_is_an_error_and_changes_nothing() -> Result<(), String> {
        fn change_and_panic(session: &mut Session, _: &Value) -> crate::CommandResult {
            session.project.menus.clear();
            panic!("a damaged file");
        }
        let mut session = Session::new();
        let _ = session.execute("menu.create", &serde_json::json!({ "name": "Main" }))?;
        let project = session.project.clone();
        for journal in [true, false] {
            let spec = crate::CommandSpec {
                id: "test.panic",
                label: "Panic",
                menu: &[],
                shortcut: None,
                params: "",
                enabled: |_| Ok(()),
                run: if journal {
                    change_and_panic
                } else {
                    |_, _| panic!("a damaged file")
                },
                journal,
            };
            let error = session.execute_spec(&spec, &Value::Null).err();
            assert!(
                error.is_some_and(|e| e.contains("test.panic") && e.contains("a damaged file")),
                "{journal}"
            );
            assert!(session.project == project, "{journal}");
            assert_eq!(session.undo_labels().len(), 1);
        }
        session.undo()?;
        assert!(session.project.menus.is_empty());
        Ok(())
    }

    /// M6.530: a step can be named after it is done; the name goes with the step through undo and redo, and a new
    /// step starts without one.
    #[test]
    fn a_named_step_keeps_its_name_through_undo_and_redo() -> Result<(), String> {
        let mut session = Session::new();
        let _ = session.execute("menu.create", &serde_json::json!({ "name": "Main" }))?;
        session.note_last_step("Main".to_string());
        assert_eq!(session.undo_detail(), Some("Main"));
        session.undo()?;
        assert_eq!(
            (session.undo_detail(), session.redo_detail()),
            (None, Some("Main"))
        );
        session.redo()?;
        assert_eq!(session.undo_detail(), Some("Main"));
        let _ = session.execute("menu.create", &serde_json::json!({ "name": "Extras" }))?;
        assert_eq!(session.undo_detail(), None);
        assert_eq!(session.undo_details().len(), session.undo_labels().len());
        Ok(())
    }
    use std::error::Error;
    use std::fs;
    use std::path::Path;

    /// M6.906: the record of the image built last is no step of the work: undo and redo keep it. (Undo after a build
    /// brought back the record of the image before, or none, so the Build panel forgot the disc's layer break and a
    /// dual-layer disc was written without it when the note beside the image was gone.)
    #[test]
    fn the_image_built_last_stays_through_undo_and_redo() -> Result<(), String> {
        let found = |sector: u32| disccraft_project::LayerBreak {
            sector,
            total_sectors: 2 * sector,
            manual: false,
            place: None,
            requested_90k: None,
        };
        let sector = |session: &Session| {
            let kept = session.project.settings.image_layer_break.as_ref();
            kept.map(|kept| kept.found.sector)
        };
        let mut session = Session::new();
        let first = Path::new("first.iso");
        session.note_built_image(first, 4096, Some(&found(16)));
        for name in ["Main", "Extras"] {
            session.execute("menu.create", &serde_json::json!({ "name": name }))?;
        }
        session.undo()?;
        session.dirty = false;
        let steps = (session.undo_depth(), session.redo_depth());
        session.note_built_image(first, 8192, Some(&found(32)));
        assert!(session.dirty);
        assert_eq!((session.undo_depth(), session.redo_depth()), steps);
        session.undo()?;
        assert_eq!(sector(&session), Some(32));
        assert!(session.project.menus.is_empty());
        session.redo()?;
        session.redo()?;
        assert_eq!(
            (sector(&session), session.project.menus.len()),
            (Some(32), 2)
        );
        // A single-layer image built in its place takes the record away everywhere, too.
        session.note_built_image(first, 2048, None);
        session.undo()?;
        assert_eq!(sector(&session), None);
        Ok(())
    }

    /// A folder of the test's own, removed with the value (M6.629).
    fn temp_dir(name: &str) -> Result<disccraft_test_support::TempDir, Box<dyn Error>> {
        Ok(disccraft_test_support::TempDir::new(&format!(
            "engine-{name}"
        ))?)
    }

    fn string_value(path: &Path) -> Value {
        Value::String(path.to_string_lossy().into_owned())
    }

    fn obj(entries: &[(&str, Value)]) -> Value {
        let mut map = Map::new();
        for (key, value) in entries {
            map.insert((*key).to_string(), (*value).clone());
        }
        Value::Object(map)
    }

    #[test]
    fn remove_clears_links_and_undo_restores() -> Result<(), Box<dyn Error>> {
        let dir = temp_dir("remove_flow")?;
        let movie = dir.join("movie.mp4");
        fs::write(&movie, b"fake")?;

        let mut session = Session::new();
        session.execute("asset.import", &obj(&[("path", string_value(&movie))]))?;
        session.execute("timeline.create", &obj(&[("asset", Value::from(1_u64))]))?;
        session.execute(
            "nav.setFirstPlay",
            &obj(&[("target", serde_json::json!({ "timeline": 2 }))]),
        )?;

        // The asset is in use by the timeline and cannot be removed.
        let in_use = session.execute(
            "project.remove",
            &obj(&[("kind", Value::from("asset")), ("id", Value::from(1_u64))]),
        );
        assert!(in_use.is_err());

        session.execute(
            "project.remove",
            &obj(&[
                ("kind", Value::from("timeline")),
                ("id", Value::from(2_u64)),
            ]),
        )?;
        assert!(session.project.timelines.is_empty());
        assert_eq!(session.project.settings.first_play, Link::NotSet);

        session.execute("edit.undo", &Value::Null)?;
        assert_eq!(session.project.timelines.len(), 1);
        assert_ne!(session.project.settings.first_play, Link::NotSet);
        Ok(())
    }

    #[test]
    fn full_flow() -> Result<(), Box<dyn Error>> {
        let dir = temp_dir("full_flow")?;
        let movie = dir.join("movie.mp4");
        fs::write(&movie, b"fake")?;

        let mut session = Session::new();

        let import = session.execute("asset.import", &obj(&[("path", string_value(&movie))]))?;
        assert_eq!(import.get("asset").and_then(Value::as_u64), Some(1));

        let create = session.execute("timeline.create", &obj(&[("asset", Value::from(1_u64))]))?;
        assert_eq!(create.get("timeline").and_then(Value::as_u64), Some(2));

        let add = session.execute(
            "timeline.addChapter",
            &obj(&[
                ("timeline", Value::from(2_u64)),
                // (M6.1415: drop-frame with `;` only, as Encore reads it; a `:` in it counts every frame number.)
                ("timecode", Value::String("00;10;00;00".to_string())),
                ("name", Value::String("第2章".to_string())),
            ]),
        )?;
        assert_eq!(add.get("chapter").and_then(Value::as_u64), Some(1));
        assert_eq!(
            add.get("time").and_then(Value::as_i64),
            Some(FrameRate::FPS_29_97.tick_of(17982).0)
        );

        let save_path = dir.join("movie.dcproj");
        let saved = session.execute("file.save", &obj(&[("path", string_value(&save_path))]))?;
        assert_eq!(
            saved.get("path").and_then(Value::as_str),
            Some(save_path.to_string_lossy().as_ref())
        );

        let mut reopened = Session::open(&save_path)?;
        let list_reopened = reopened.execute("timeline.list", &Value::Null)?;
        let list_session = session.execute("timeline.list", &Value::Null)?;
        assert_eq!(list_reopened, list_session);

        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn undo_and_redo_know_their_command() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        assert_eq!(session.undo_label(), None);
        session.execute("menu.create", &obj(&[]))?;
        session.execute("disc.setName", &serde_json::json!({"name": "Trip"}))?;
        assert_eq!(session.undo_label(), Some("Set Disc Name"));
        session.undo()?;
        assert_eq!(session.undo_label(), Some("Create Menu"));
        assert_eq!(session.redo_label(), Some("Set Disc Name"));
        session.redo()?;
        assert_eq!(session.undo_label(), Some("Set Disc Name"));
        assert_eq!(session.redo_label(), None);
        Ok(())
    }

    #[test]
    fn undo_redo_and_new_edit_clears_redo() -> Result<(), Box<dyn Error>> {
        let dir = temp_dir("undo_redo")?;
        let movie = dir.join("movie.mp4");
        fs::write(&movie, b"fake")?;

        let mut session = Session::new();
        session.execute("asset.import", &obj(&[("path", string_value(&movie))]))?;
        session.execute("timeline.create", &obj(&[("asset", Value::from(1_u64))]))?;

        assert_eq!(session.project.assets.len(), 1);
        assert_eq!(session.project.timelines.len(), 1);

        session.undo()?;
        session.undo()?;
        assert!(session.project.assets.is_empty());
        assert!(session.project.timelines.is_empty());

        session.redo()?;
        session.redo()?;
        assert_eq!(session.project.assets.len(), 1);
        assert_eq!(session.project.timelines.len(), 1);

        session.undo()?;
        assert!(session.can_redo());

        let movie2 = dir.join("movie2.mp4");
        fs::write(&movie2, b"fake")?;
        session.execute("asset.import", &obj(&[("path", string_value(&movie2))]))?;
        assert!(!session.can_redo());

        fs::remove_dir_all(dir)?;
        Ok(())
    }

    /// M6.1473: the steps made count on past a full history (its depth stays at the limit), and an undo, a redo and a
    /// command that changes nothing make none; in an undo group, the group's one step.
    #[test]
    fn the_steps_made_count_on_past_a_full_history() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let created = session.execute("menu.create", &obj(&[("name", Value::from("Start"))]))?;
        let menu = created.get("menu").cloned().unwrap_or(Value::Null);
        let first = |session: &mut Session, name: &str| {
            session.execute(
                "nav.setFirstPlay",
                &serde_json::json!({ "target": { "menu": menu } }),
            )?;
            session.execute(
                "project.rename",
                &serde_json::json!({ "kind": "menu", "id": menu, "name": name }),
            )
        };
        let _ = first(&mut session, "Start 0")?;
        let start = session.steps_made();
        assert_eq!(start, session.undo_depth() as u64);
        for n in 1..super::UNDO_LIMIT {
            let _ = session.execute(
                "project.rename",
                &serde_json::json!({ "kind": "menu", "id": menu, "name": format!("Start {n}") }),
            )?;
        }
        assert_eq!(session.undo_depth(), super::UNDO_LIMIT);
        let made = session.steps_made();
        assert_eq!(made, start + super::UNDO_LIMIT as u64 - 1);
        // The same again changes nothing: no step.
        let _ = first(&mut session, &format!("Start {}", super::UNDO_LIMIT - 1))?;
        assert_eq!(session.steps_made(), made);
        // Two more: the depth stays, the count does not.
        let _ = first(&mut session, "Again")?;
        let _ = first(&mut session, "And again")?;
        assert_eq!(session.undo_depth(), super::UNDO_LIMIT);
        assert_eq!(session.steps_made(), made + 2);
        session.undo()?;
        session.redo()?;
        assert_eq!(session.steps_made(), made + 2);
        session.begin_undo_group();
        let _ = first(&mut session, "Grouped")?;
        let _ = first(&mut session, "Grouped too")?;
        session.end_undo_group();
        assert_eq!(session.steps_made(), made + 3);
        Ok(())
    }

    /// M6.1497: an undo group that joins the last step puts what it changes into that step (one undo takes both back);
    /// with no step made yet it makes its own, and outside a group joining does nothing.
    #[test]
    fn a_group_joined_to_the_last_step_is_undone_with_it() -> Result<(), Box<dyn Error>> {
        let dir = temp_dir("undo_join")?;
        let movies: Vec<_> = (0..3).map(|n| dir.join(format!("movie{n}.mp4"))).collect();
        for movie in &movies {
            fs::write(movie, b"fake")?;
        }
        let import = |session: &mut Session, movie: &std::path::Path| {
            session.execute("asset.import", &obj(&[("path", string_value(movie))]))
        };
        let mut session = Session::new();
        let empty = session.project.clone();
        session.begin_undo_group();
        session.join_last_step();
        import(&mut session, &movies[0])?;
        session.end_undo_group();
        assert_eq!(session.undo_depth(), 1, "no step to join: one of its own");

        session.begin_undo_group();
        session.join_last_step();
        import(&mut session, &movies[1])?;
        session.end_undo_group();
        assert_eq!(session.undo_depth(), 1, "joined");
        assert_eq!(session.project.assets.len(), 2);

        session.join_last_step();
        import(&mut session, &movies[2])?;
        assert_eq!(
            session.undo_depth(),
            2,
            "outside a group: a step of its own"
        );
        session.undo()?;
        assert_eq!(session.project.assets.len(), 2);
        session.undo()?;
        assert_eq!(session.project, empty);
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    /// M6.697: what changes while an undo group is open is one step, named after its first command: one undo takes
    /// it all back to the project before it, one redo brings it all again; groups nest, a group that changes nothing
    /// makes no step, and an undo inside a group ends its step.
    #[test]
    fn an_undo_group_is_one_step() -> Result<(), Box<dyn Error>> {
        let dir = temp_dir("undo_group")?;
        let movies: Vec<_> = (0..3).map(|n| dir.join(format!("movie{n}.mp4"))).collect();
        for movie in &movies {
            fs::write(movie, b"fake")?;
        }
        let import = |session: &mut Session, movie: &std::path::Path| {
            session.execute("asset.import", &obj(&[("path", string_value(movie))]))
        };
        let mut session = Session::new();
        let empty = session.project.clone();

        session.begin_undo_group();
        import(&mut session, &movies[0])?;
        session.begin_undo_group();
        import(&mut session, &movies[1])?;
        session.end_undo_group();
        session.execute("timeline.create", &obj(&[("asset", Value::from(1_u64))]))?;
        session.end_undo_group();
        let after = session.project.clone();
        assert_eq!(after.assets.len(), 2);
        assert_eq!(after.timelines.len(), 1);
        assert_eq!(session.undo_depth(), 1);
        assert_eq!(session.undo_labels(), ["Import Asset"]);

        session.undo()?;
        assert_eq!(session.project, empty);
        assert!(!session.can_undo());
        session.redo()?;
        assert_eq!(session.project, after);
        assert_eq!(session.undo_depth(), 1);

        // A group with nothing changed in it makes no step; after the group, each command is its own step again.
        session.begin_undo_group();
        session.end_undo_group();
        assert_eq!(session.undo_depth(), 1);
        import(&mut session, &movies[2])?;
        assert_eq!(session.undo_depth(), 2);

        // An undo inside a group ends its step: what changes after it is a step of its own.
        session.begin_undo_group();
        session.undo()?;
        assert_eq!(session.project, after);
        import(&mut session, &movies[2])?;
        session.end_undo_group();
        assert_eq!(session.undo_depth(), 2);
        session.undo()?;
        assert_eq!(session.project, after);

        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn failed_command_leaves_state_unchanged() -> Result<(), Box<dyn Error>> {
        let dir = temp_dir("failed_command")?;
        let movie = dir.join("movie.mp4");
        fs::write(&movie, b"fake")?;

        let mut session = Session::new();
        session.execute("asset.import", &obj(&[("path", string_value(&movie))]))?;
        session.execute("timeline.create", &obj(&[("asset", Value::from(1_u64))]))?;

        let before = session.project.clone();
        let undo_len = session.undo.len();
        let redo_len = session.redo.len();
        let dirty = session.dirty;

        let result = session.execute(
            "timeline.addChapter",
            &obj(&[
                ("timeline", Value::from(99_u64)),
                ("time", Value::from(254_016_000_000_i64)),
            ]),
        );
        assert!(result.is_err());
        assert_eq!(session.project, before);
        assert_eq!(session.undo.len(), undo_len);
        assert_eq!(session.redo.len(), redo_len);
        assert_eq!(session.dirty, dirty);

        session.execute(
            "timeline.addChapter",
            &obj(&[
                ("timeline", Value::from(2_u64)),
                ("time", Value::from(254_016_000_000_i64)),
            ]),
        )?;

        let before_duplicate = session.project.clone();
        let result = session.execute(
            "timeline.addChapter",
            &obj(&[
                ("timeline", Value::from(2_u64)),
                ("time", Value::from(254_016_000_000_i64)),
            ]),
        );
        assert!(result.is_err());
        assert_eq!(session.project, before_duplicate);

        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn validation_rollback() -> Result<(), Box<dyn Error>> {
        let dir = temp_dir("validation_rollback")?;
        let movie = dir.join("movie.mp4");
        fs::write(&movie, b"fake")?;

        let mut session = Session::new();
        session.execute("asset.import", &obj(&[("path", string_value(&movie))]))?;
        session.execute("timeline.create", &obj(&[("asset", Value::from(1_u64))]))?;

        let before = session.project.clone();
        let target = obj(&[("timeline", Value::from(99_u64))]);
        let result = session.execute(
            "timeline.setEndAction",
            &obj(&[("timeline", Value::from(2_u64)), ("target", target)]),
        );

        assert!(result.is_err());
        assert_eq!(session.project, before);

        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn unknown_command_is_error() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        match session.execute("bogus", &Value::Null) {
            Err(message) => assert_eq!(message, "unknown command: bogus"),
            Ok(_) => return Err("expected unknown command error".to_string().into()),
        }
        Ok(())
    }

    #[test]
    fn undo_on_fresh_session_is_error() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        match session.execute("edit.undo", &Value::Null) {
            Err(message) => assert_eq!(message, "edit.undo: nothing to undo"),
            Ok(_) => return Err("expected undo error".to_string().into()),
        }
        Ok(())
    }

    #[test]
    fn null_params_work_for_project_check() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let result = session.execute("project.check", &Value::Null)?;
        // (There is nothing to put on a disc.)
        assert_eq!(result.get("errors").and_then(Value::as_u64), Some(1));
        Ok(())
    }

    /// M6.1450, Encore CS6 (encore-behavior.md 9.113): a new menu's number is not given again while the project is
    /// open, after the menu is deleted or its making undone; a menu given another name keeps its first one taken and
    /// does not take the new one; once the project is opened again, the names of the menus it has are what count.
    #[test]
    fn a_menus_number_is_not_given_again_until_the_project_is_opened_again()
    -> Result<(), Box<dyn std::error::Error>> {
        use disccraft_project::MenuId;
        use serde_json::json;
        let dir = disccraft_test_support::TempDir::new("session-menu-numbers")?;
        let mut session = Session::new();
        let create = |session: &mut Session, params: Value| -> Result<u64, String> {
            let made = session.execute("menu.create", &params)?;
            made.get("menu")
                .and_then(Value::as_u64)
                .ok_or_else(|| "no menu".to_owned())
        };
        let name = |session: &Session, id: u64| {
            session
                .project
                .menu(MenuId(id))
                .map(|menu| menu.name.clone())
                .unwrap_or_default()
        };
        let first = create(&mut session, json!({}))?;
        assert_eq!(name(&session, first), "Menu");
        session.undo()?;
        let second = create(&mut session, json!({}))?;
        assert_eq!(name(&session, second), "Menu 2");
        let _ = session.execute("project.remove", &json!({"kind": "menu", "id": second}))?;
        assert!(session.project.menus.is_empty());
        let third = create(&mut session, json!({}))?;
        assert_eq!(name(&session, third), "Menu 3");
        let rename = json!({"kind": "menu", "id": third, "name": "Menu 4"});
        let _ = session.execute("project.rename", &rename)?;
        let fourth = create(&mut session, json!({}))?;
        assert_eq!(name(&session, fourth), "Menu 4");
        // A name typed for a menu is its own, and takes no number.
        let typed = create(&mut session, json!({"name": "Menu 5"}))?;
        let fifth = create(&mut session, json!({}))?;
        assert_eq!(
            (name(&session, typed), name(&session, fifth)),
            ("Menu 5".to_owned(), "Menu 5".to_owned())
        );
        // A menu of the library is numbered the same way, by the name of its item.
        let library = |session: &mut Session| -> Result<String, String> {
            let params = json!({"preset": "menu.plain-dark", "base": "Classic"});
            let made = session.execute("library.newMenu", &params)?;
            let id = made.get("menu").and_then(Value::as_u64).unwrap_or_default();
            Ok(name(session, id))
        };
        assert_eq!(library(&mut session)?, "Classic");
        session.undo()?;
        assert_eq!(library(&mut session)?, "Classic 2");

        // Opened again, the names of the menus there count, not those deleted or undone before. (Encore goes by the
        // copy of the PSD each menu was made of, which a menu given another name keeps: there "Menu 3" stays taken.)
        let saved = dir.join("menus.dcproj");
        let _ = session.save(Some(&saved))?;
        let mut opened = Session::open(&saved)?;
        let names = (0..4)
            .map(|_| create(&mut opened, json!({})).map(|id| name(&opened, id)))
            .collect::<Result<Vec<String>, String>>()?;
        assert_eq!(names, ["Menu", "Menu 2", "Menu 3", "Menu 6"]);
        let _ = session.execute("file.open", &json!({"path": saved}))?;
        let made = create(&mut session, json!({}))?;
        assert_eq!(name(&session, made), "Menu");
        let _ = session.execute("file.new", &json!({}))?;
        let made = create(&mut session, json!({}))?;
        assert_eq!(name(&session, made), "Menu");
        Ok(())
    }
}
