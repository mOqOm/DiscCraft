//! Autosave and recovering unsaved work (M9.71), on craft-libs' craft-platform (the autosave timer and the recovery
//! folder) and craft-ui's Recover Unsaved Work dialog, as the other Craft apps have them.
//!
//! While the project has unsaved changes, a copy of it is written every few minutes (Preferences ▸ General; 10 by
//! default, or off) into `Recovery` beside the settings. Saving, closing or replacing the project removes its copy,
//! and so does quitting DiscCraft (whatever was answered about the unsaved changes then). A copy is left behind only
//! when DiscCraft ends without quitting (a crash, a power cut); the next start offers it, and Recover opens it as an
//! unsaved project that saves to the file it came from.

use crate::app::DiscCraftApp;
use crate::i18n::{tl, tlf};
use craft_platform::autosave::{
    Autosave, AutosaveDoc, DEFAULT_INTERVAL, INTERVAL_CHOICES_MINUTES, RecoveryEntry, RecoveryMeta,
    RecoveryStore, interval_for_minutes,
};
use craft_ui::dialog::{
    DialogHost, RecoveredDocument, RecoveryAnswer, RecoveryDialog, StartupStage,
};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

/// The extension of a recovery copy: a DiscCraft project.
const EXTENSION: &str = "dcproj";

/// M6.1510: the folder of the recovery folder that the copies DiscCraft could not open are put in (a copy cut short, one
/// of a newer DiscCraft), which no start asks about: they were asked about at every start, and Recover failed each time.
const UNOPENED: &str = "Unopened";

/// M6.1510: why a recovery copy did not open.
enum Unread {
    /// Its file could not be read (it may be read the next time).
    File(String),
    /// It is no project this DiscCraft reads.
    Project(String),
}

/// M6.1510: the project in the recovery copy at `path`, with the stamp of the project's file it kept
/// ([`disccraft_project::from_recovery_json`]); one larger than a project file can be is no project.
fn read_copy(
    path: &std::path::Path,
) -> Result<
    (
        disccraft_project::Project,
        Option<disccraft_project::ProjectStamp>,
    ),
    Unread,
> {
    let size = std::fs::metadata(path)
        .map_err(|error| Unread::File(error.to_string()))?
        .len();
    if size > disccraft_project::MAX_FILE_BYTES {
        return Err(Unread::Project(
            disccraft_project::ProjectError::TooLarge(size).to_string(),
        ));
    }
    let bytes = std::fs::read(path).map_err(|error| Unread::File(error.to_string()))?;
    let json = String::from_utf8(bytes).map_err(|error| Unread::Project(error.to_string()))?;
    disccraft_project::from_recovery_json(&json).map_err(|error| Unread::Project(error.to_string()))
}

/// The autosave interval for the stored choice: `None` is the default (10 minutes), 0 is off, else one of the
/// minutes craft-platform offers (another number is the default).
pub(crate) fn interval(minutes: Option<u32>) -> Option<Duration> {
    match minutes {
        Some(0) => None,
        Some(minutes) => Some(interval_for_minutes(minutes).unwrap_or(DEFAULT_INTERVAL)),
        None => Some(DEFAULT_INTERVAL),
    }
}

/// The choices of Preferences ▸ General ▸ Autosave: off, then craft-platform's minutes.
pub(crate) fn interval_choices() -> impl Iterator<Item = u32> {
    std::iter::once(0).chain(INTERVAL_CHOICES_MINUTES)
}

/// The folder of the recovery copies: `Recovery` beside DiscCraft's settings, so a run with a settings folder of its
/// own (the manual's captures, a test) keeps its copies there too.
fn recovery_dir() -> Option<PathBuf> {
    let dir = crate::workspace::settings_dir()?.join(craft_platform::autosave::RECOVERY_DIR);
    // M6.727: the windows of the tests of a process share its settings folder. A window that ends a test with unsaved
    // changes leaves its copy (as a crash does), and a sweep's window recovered the undo test's (autosaved every
    // millisecond) and went on in that project, in that test's folder: it made `Saved.menus` there after the test
    // had removed the folder. Each window of a test has a folder of its own.
    #[cfg(test)]
    let dir = {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        dir.join(
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                .to_string(),
        )
    };
    Some(dir)
}

/// The autosave, its copies and the questions about the copies an earlier run left.
pub(crate) struct Recovery {
    /// The recovery folder of this run; `None` when it cannot be opened (no autosave then).
    store: Option<RecoveryStore>,
    /// M6.1502: why there is no recovery folder, when there is none (the system's word for it, or that there is no
    /// folder for settings): the autosave says it. It said "no recovery folder", in English.
    unopened: String,
    timer: Autosave,
    /// The document the timer last saw ([`disccraft_engine::Session::document`]).
    document: Option<u64>,
    /// The Recover Unsaved Work dialog.
    dialogs: DialogHost,
    /// The copies an earlier run left that have not been asked about yet; the first is the one asked now.
    waiting: Vec<RecoveryEntry>,
    /// The documents this run has a copy of (written, or taken over from an earlier run): only those are removed
    /// from the folder, so a project with no copy costs no look at the folder (each pass looked before, and playback
    /// stuttered).
    copies: std::collections::BTreeSet<u64>,
}

impl Recovery {
    /// The autosave every `interval` (`None`: off), and the copies an earlier run left, asked about from the first
    /// frame on (`ask`: not while the manual's screenshots are taken).
    pub(crate) fn new(interval: Option<Duration>, ask: bool) -> Self {
        Self::in_dir(recovery_dir(), interval, ask)
    }

    /// [`Self::new`] with the copies in `dir`.
    fn in_dir(dir: Option<PathBuf>, interval: Option<Duration>, ask: bool) -> Self {
        let opened = dir
            .ok_or_else(|| tl!("the system has no folder for settings").to_owned())
            .and_then(|dir| RecoveryStore::open(dir).map_err(|error| error.to_string()));
        let (store, unopened) = match opened {
            Ok(store) => (Some(store), String::new()),
            Err(error) => (None, error),
        };
        let mut waiting = if ask {
            store
                .as_ref()
                .map(RecoveryStore::leftovers)
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        // The newest first.
        waiting.sort_by_key(|entry| std::cmp::Reverse(entry.saved));
        let mut recovery = Self {
            store,
            unopened,
            timer: Autosave::new(interval),
            document: None,
            dialogs: DialogHost::new(),
            waiting,
            copies: std::collections::BTreeSet::new(),
        };
        recovery.ask_next();
        recovery
    }

    /// Turns the autosave on or off, or changes its interval (Preferences ▸ General).
    pub(crate) fn set_interval(&mut self, interval: Option<Duration>) {
        self.timer.set_interval(interval);
    }

    /// Puts the question about the first waiting copy on the dialog host.
    fn ask_next(&mut self) {
        let Some(entry) = self.waiting.first() else {
            return;
        };
        let age = SystemTime::now()
            .duration_since(entry.saved)
            .unwrap_or_default();
        let document = RecoveredDocument::new(entry.key.clone(), entry.meta.name.clone(), age);
        let dialog = RecoveryDialog::new(document).remaining(self.waiting.len().saturating_sub(1));
        self.dialogs.enqueue(StartupStage::Recovery, dialog);
    }

    /// M6.1510: puts the copy `entry` (and what the folder says of it) into [`UNOPENED`], under a name no file there has;
    /// gives where the copy is now. Nothing of it is deleted.
    fn put_aside(&self, entry: &RecoveryEntry) -> Option<PathBuf> {
        let store = self.store.as_ref()?;
        if craft_platform::autosave::sanitize_key(&entry.key) != entry.key {
            return None;
        }
        let folder = store.dir().join(UNOPENED);
        std::fs::create_dir_all(&folder).ok()?;
        let extension = entry.path.extension().map_or_else(
            || EXTENSION.to_owned(),
            |extension| extension.to_string_lossy().into_owned(),
        );
        let sidecar = entry.path.with_file_name(format!("{}.json", entry.key));
        let (copy, kept) = (1..MOST_PUT_ASIDE).find_map(|number| {
            let stem = if number == 1 {
                entry.key.clone()
            } else {
                format!("{}-{number}", entry.key)
            };
            let copy = folder.join(format!("{stem}.{extension}"));
            let kept = folder.join(format!("{stem}.json"));
            (!copy.exists() && !kept.exists()).then_some((copy, kept))
        })?;
        std::fs::rename(&entry.path, &copy).ok()?;
        // (Without its copy, what the folder says of it is no copy to ask about: left when it cannot be moved.)
        let _ = std::fs::rename(&sidecar, &kept);
        Some(copy)
    }

    /// Writes the copy of document `id`, `bytes` with `meta`. M6.1597: the recovery folder deleted while DiscCraft runs
    /// takes the lock file that marks this run as alive with it, and the store makes the folder again for the copy but
    /// not the lock: a DiscCraft started then took the copy for one that a crash left, and asked about it (its Discard
    /// took the copy of the project that goes on away). When a store opened now, as a start opens it, takes the copy so,
    /// that store is this run's from now on (its lock marks this run), the copy is written with it, and the one without
    /// a lock goes. DiscCraft holds one project, so `id` is the one copy of this run.
    fn write(&mut self, id: u64, meta: &RecoveryMeta, bytes: &[u8]) -> Result<(), String> {
        let Some(store) = &self.store else {
            return Err(self.unopened.clone());
        };
        store
            .write(id, meta, bytes)
            .map_err(|error| error.to_string())?;
        let Ok(started) = RecoveryStore::open(store.dir().to_path_buf()) else {
            return Ok(());
        };
        let key = store.key(id);
        if !started.leftovers().iter().any(|entry| entry.key == key) {
            return Ok(());
        }
        if started.write(id, meta, bytes).is_ok() {
            let _ = store.discard(id);
            self.store = Some(started);
        }
        Ok(())
    }

    /// The copy of `document`, if any, is no longer needed (saved, closed, replaced, or DiscCraft quits).
    fn discard(&mut self, document: u64) {
        self.timer.forget(document);
        if self.copies.remove(&document)
            && let Some(store) = &self.store
        {
            let _ = store.discard(document);
        }
    }
}

impl DiscCraftApp {
    /// Every pass: follows the project the session holds, writes its copy when one is due, and asks about the copies
    /// an earlier run left.
    pub(crate) fn recovery_ui(&mut self, ui: &mut egui::Ui) {
        let document = self.session.document();
        if self.recovery.document != Some(document) {
            // Another project now: the copy of the one before goes (it was saved, or its changes were let go).
            if let Some(before) = self.recovery.document.replace(document) {
                self.recovery.discard(before);
            }
        }
        if !self.session.dirty {
            // Saved (or opened, or undone back to the saved state): no copy is needed.
            self.recovery.discard(document);
        }
        let due = self.recovery.timer.due(
            Instant::now(),
            [AutosaveDoc {
                id: document,
                revision: self.session.revision,
                dirty: self.session.dirty,
            }],
        );
        for gone in due.discard {
            self.recovery.discard(gone);
        }
        for id in due.save {
            let result = self.write_recovery_copy(id);
            if result.is_ok() {
                let _ = self.recovery.copies.insert(id);
            }
            let error = result.as_ref().err().cloned();
            if self
                .recovery
                .timer
                .finished(id, self.session.revision, result)
                .is_some()
                && let Some(error) = error
            {
                // M6.1502: with what to do: the changes are not kept for a crash until then.
                self.status = tlf!(
                    "Autosave failed: {error}. Save the project to keep the changes.",
                    error = error
                );
            }
        }
        if let Some(deadline) = self.recovery.timer.deadline() {
            ui.ctx()
                .request_repaint_after(deadline.saturating_duration_since(Instant::now()));
        }
        self.recovery.dialogs.run(ui);
        if let Some(result) = self.recovery.dialogs.take::<RecoveryDialog>() {
            self.recovery_answered(
                result
                    .ok()
                    .map(|choice| (choice.answer, choice.apply_to_all)),
            );
        }
    }

    /// Writes the copy of the project as document `id`.
    fn write_recovery_copy(&mut self, id: u64) -> Result<(), String> {
        if self.recovery.store.is_none() {
            return Err(self.recovery.unopened.clone());
        }
        // M6.1510: with the project's file as the session last read or wrote it.
        let json =
            disccraft_project::to_recovery_json(&self.session.project, self.session.file_stamp())
                .map_err(|e| e.to_string())?;
        let name = self
            .session
            .path
            .as_ref()
            .and_then(|path| path.file_name())
            .map_or_else(
                || tl!("Untitled project").to_owned(),
                |name| name.to_string_lossy().into_owned(),
            );
        let meta = RecoveryMeta {
            name,
            original: self.session.path.clone(),
            extension: EXTENSION.to_owned(),
            revision: self.session.revision,
            protected: false,
        };
        self.recovery.write(id, &meta, json.as_bytes())
    }

    /// M6.1355: writes the copy of the unsaved work now, without waiting for the autosave (which may be off): the window may be
    /// lost. Gives whether there was any to write.
    pub(crate) fn keep_a_copy(&mut self) -> Result<bool, String> {
        if !self.session.dirty {
            return Ok(false);
        }
        let document = self.session.document();
        self.write_recovery_copy(document)?;
        let _ = self.recovery.copies.insert(document);
        Ok(true)
    }

    /// How many copies this window has written that are still there.
    #[cfg(test)]
    pub(crate) fn recovery_copies(&self) -> usize {
        self.recovery.copies.len()
    }

    /// The answer about the first waiting copy (`None`: the dialog was closed, so the copies stay for the next start).
    fn recovery_answered(&mut self, choice: Option<(RecoveryAnswer, bool)>) {
        let Some((answer, apply_to_all)) = choice else {
            self.recovery.waiting.clear();
            return;
        };
        let asked = if apply_to_all {
            std::mem::take(&mut self.recovery.waiting)
        } else if self.recovery.waiting.is_empty() {
            Vec::new()
        } else {
            vec![self.recovery.waiting.remove(0)]
        };
        match answer {
            RecoveryAnswer::Discard => {
                if let Some(store) = &self.recovery.store {
                    for entry in &asked {
                        let _ = store.remove(entry);
                    }
                }
            }
            RecoveryAnswer::Recover => {
                // DiscCraft holds one project: the first copy that opens does, any other stays for the next start.
                // (M6.1510: one that does not open is put aside, and the next is asked about or, for all, opened.)
                let opened = asked.iter().any(|entry| self.recover(entry));
                if opened {
                    self.recovery.waiting.clear();
                }
            }
            _ => {}
        }
        if !self.recovery.waiting.is_empty() {
            self.recovery.ask_next();
        }
    }

    /// Opens the copy `entry` as an unsaved project that saves to the file it came from; its autosaves replace that
    /// copy, which stays until the project is saved (a second crash before then loses nothing). Whether it opened.
    /// M6.1510: a copy that is no project this DiscCraft reads is put aside ([`UNOPENED`]), and no start asks about it.
    fn recover(&mut self, entry: &RecoveryEntry) -> bool {
        match read_copy(&entry.path) {
            Ok((project, original)) => {
                let mut session =
                    disccraft_engine::Session::of(project, entry.meta.original.clone());
                // M6.1504: a save over the file it came from asks once another program saves it. M6.1510: since the
                // copy's session read or wrote it, which the copy keeps (a copy of a DiscCraft before: from now on).
                session.recovered_from(original);
                session.changed();
                // M6.968: what was made for it in the temporary folder is this window's now.
                session.adopt_files();
                self.session.close_media_for(&session.project);
                self.session = session;
                let document = self.session.document();
                // Taken as this project's, so neither the change of project nor its first autosave loses the copy.
                self.recovery.document = Some(document);
                if let Some(store) = &self.recovery.store {
                    store.adopt(document, entry);
                    let _ = self.recovery.copies.insert(document);
                }
                self.reset_state();
                self.preload_viewers();
                self.welcome = crate::welcome::Welcome::default();
                self.status = tlf!("Recovered: {name}", name = entry.meta.name);
                true
            }
            Err(Unread::Project(error)) => {
                self.status = match self.recovery.put_aside(entry) {
                    Some(kept) => tlf!(
                        "The autosaved copy could not be opened: {error}. It is kept as {path} and not offered again.",
                        error = error,
                        path = kept.display()
                    ),
                    None => tlf!(
                        "The autosaved copy could not be opened: {error}",
                        error = error
                    ),
                };
                false
            }
            Err(Unread::File(error)) => {
                self.status = tlf!(
                    "The autosaved copy could not be opened: {error}",
                    error = error
                );
                false
            }
        }
    }

    /// DiscCraft quits: the copy of the project goes, whatever was answered about its unsaved changes, and with it the
    /// temporary files made for the project (M6.968).
    pub(crate) fn recovery_exiting(&mut self) {
        // M6.1000: closed at the question between two copies of a disc: the image (as large as the disc) goes too.
        self.writing_exiting();
        let document = self.session.document();
        self.recovery.discard(document);
        self.session.release_files();
    }

    /// M6.968: removes, on a thread of its own, the temporary files that DiscCrafts which crashed left, except those of
    /// a project whose copy is still in the recovery folder ([`clean_up_left_in`]).
    pub fn clean_up_left_files(&self) {
        // Where the copies are is not known: nothing is taken away.
        let Some(dir) = recovery_dir() else {
            return;
        };
        let _ = std::thread::Builder::new()
            .name("left-files".to_owned())
            .spawn(move || clean_up_left_in(&dir));
    }
}

/// [`DiscCraftApp::clean_up_left_files`] on this thread, the copies being in `dir`. M6.1678: and the program's caches in
/// the temporary folder that went only when they were used again ([`disccraft_engine::tidy_temporary_caches`]).
fn clean_up_left_in(dir: &std::path::Path) {
    clean_up_left_of(dir, &|_| true);
    disccraft_engine::tidy_temporary_caches();
}

/// M6.1685: clears away the left-over folders `ours` names (a start: all of them) that no copy in `dir` needs
/// ([`names`]). A test names its own alone: one that cleared all away took those the copies in the user's own recovery
/// folder need, when it was run with the user's temporary folder (as a plain `cargo test` runs it).
fn clean_up_left_of(dir: &std::path::Path, ours: &dyn Fn(&str) -> bool) {
    disccraft_engine::clean_up_left_files(&|folder| {
        !ours(folder) || names(dir, folder, COPIES_DEEP)
    });
}

/// M6.1510: the most copies of one name [`Recovery::put_aside`] looks for a free name among.
const MOST_PUT_ASIDE: u32 = 1_000;

/// How many folders deep the copies in the recovery folder are looked for.
const COPIES_DEEP: u32 = 4;

/// Whether a file in `dir` or its folders holds `text`, or one cannot be read. M6.1678: but for the locks that mark the
/// runs that go on ([`is_a_runs_lock`]): a run holds its own locked from its start, and on Windows nobody can read it
/// then, so each folder that a DiscCraft which crashed left was taken for one a copy needs, at every start, and none was
/// cleared away. M6.1685: and when `dir` or a folder of it cannot be looked into, there too (it was not when it was not
/// found: a recovery folder on a drive or a share not there then, or not made yet, took every folder for one no copy
/// needs).
fn names(dir: &std::path::Path, text: &str, deep: u32) -> bool {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => return true,
    };
    entries.into_iter().any(|entry| {
        let Ok(entry) = entry else { return true };
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => deep == 0 || names(&entry.path(), text, deep - 1),
            Ok(_) if is_a_runs_lock(&entry.path()) => false,
            Ok(_) => std::fs::read(entry.path())
                .map_or(true, |bytes| String::from_utf8_lossy(&bytes).contains(text)),
            Err(_) => true,
        }
    })
}

/// M6.1678: whether `file` of the recovery folder is the lock that marks a run as alive (craft-platform's
/// `instance-….lock`), which holds no copy.
fn is_a_runs_lock(file: &std::path::Path) -> bool {
    file.extension()
        .is_some_and(|extension| extension == "lock")
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::{COPIES_DEEP, Recovery, interval, interval_choices, names};
    use crate::app::DiscCraftApp;
    use crate::i18n::{tl, tlf};
    use serde_json::json;
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    /// M6.968: a sound taken out of a disc for a project that was not saved is still there when the project is
    /// recovered after a crash, comes along when it is saved, and nothing is left in the temporary folder then.
    #[test]
    fn a_recovered_project_has_its_temporary_files() {
        let dir = disccraft_test_support::TempDir::new("recovery-files").unwrap();
        let ctx = egui::Context::default();
        let mut app = DiscCraftApp::new(&ctx);
        let folder = app.session.subtitle_folder();
        std::fs::create_dir_all(&folder).unwrap();
        let sound = folder.join("film.wav");
        std::fs::write(&sound, "sound").unwrap();
        let run = folder.parent().unwrap().to_path_buf();
        let name = run.file_name().unwrap().to_str().unwrap().to_owned();
        let _ = app
            .session
            .execute("asset.import", &json!({ "path": &sound }))
            .unwrap();
        let copy = disccraft_project::to_json(&app.session.project).unwrap();
        assert!(!names(&dir, &name, COPIES_DEEP));
        std::fs::create_dir_all(dir.join("run")).unwrap();
        std::fs::write(dir.join("run/copy.dcproj"), &copy).unwrap();
        assert!(names(&dir, &name, COPIES_DEEP), "the copy needs the folder");
        // A crash: nothing is cleared.
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let _app = app;
            std::panic::resume_unwind(Box::new("crash"));
        }));
        assert!(sound.is_file());

        let mut app = DiscCraftApp::new(&ctx);
        let project = disccraft_project::from_json(&copy).unwrap();
        app.session = disccraft_engine::Session::of(project, None);
        app.session.adopt_files();
        let _ = app.session.save(Some(&dir.join("disc.dcproj"))).unwrap();
        assert!(dir.join("disc.subtitles/film.wav").is_file());
        app.recovery_exiting();
        assert!(!run.exists());
    }

    /// M6.1678: a start clears away the folder that a DiscCraft which crashed left a day ago or more, with its own
    /// recovery folder open (the lock of its run in it, which on Windows nobody can read then), and leaves the one that
    /// an autosaved copy needs. Every start took the unread lock for a copy that might need each folder: none went, and
    /// they piled up in the temporary folder. M6.1685: the copy is one the autosave wrote, as a run that crashed left it,
    /// and the test clears away its own folders alone: run with the user's temporary folder (a plain `cargo test`), it
    /// cleared away every folder there that no copy of its own named, those that the copies in the user's own recovery
    /// folder need too.
    #[test]
    fn a_start_clears_away_what_a_crash_left_beside_the_lock_of_its_own_run() {
        let dir = disccraft_test_support::TempDir::new("recovery-left-files").unwrap();
        let recovery = dir.join("Recovery");
        let ctx = egui::Context::default();
        let (left, needed, other) = (crashed("a.wav"), crashed("film.wav"), crashed("b.wav"));
        // A run that autosaved a project using a file of the second folder, and crashed.
        let mut before = app_in(&recovery, &ctx);
        frame(&mut before, &ctx);
        let own = before.session.menu_folder().parent().unwrap().to_path_buf();
        let used = needed.join("subtitles").join("film.wav");
        let _ = before
            .session
            .execute("asset.import", &json!({ "path": &used }))
            .unwrap();
        assert!(before.keep_a_copy().unwrap());
        dropped_in_a_crash(before);
        // A start: the recovery folder open, with the lock of its run.
        let mut app = app_in(&recovery, &ctx);
        frame(&mut app, &ctx);
        let mine = [folder_name(&left), folder_name(&needed)];
        super::clean_up_left_of(&recovery, &|folder| mine.iter().any(|mine| mine == folder));
        let found = (
            left.exists(),
            used.is_file(),
            other.join("subtitles").join("b.wav").is_file(),
        );
        for folder in [&left, &needed, &other, &own] {
            let _ = std::fs::remove_dir_all(folder);
        }
        app.recovery_exiting();
        assert_eq!(
            found,
            (false, true, true),
            "the folder a crash left, the one the autosaved copy needs, one not the test's"
        );
    }

    /// M6.1685: a start clears nothing away while the copies cannot be looked at: the recovery folder not there (a drive
    /// or a share not there then, or a start before it was made), or one of its files not to be read. A recovery folder
    /// not found was taken for one without copies, and every folder went.
    #[test]
    fn nothing_is_cleared_away_while_the_copies_cannot_be_looked_at() {
        let dir = disccraft_test_support::TempDir::new("recovery-unread").unwrap();
        let left = crashed("film.wav");
        let file = left.join("subtitles").join("film.wav");
        let mine = folder_name(&left);
        let ours = |folder: &str| folder == mine;
        super::clean_up_left_of(&dir.join("not there"), &ours);
        let not_there = file.is_file();
        #[cfg(windows)]
        let unread = {
            use std::os::windows::fs::OpenOptionsExt;
            let copy = dir.join("Recovery").join("copy.dcproj");
            std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
            // Held open by another program that lets nobody read it.
            let held = std::fs::File::options()
                .write(true)
                .create_new(true)
                .share_mode(0)
                .open(&copy)
                .unwrap();
            super::clean_up_left_of(&dir.join("Recovery"), &ours);
            drop(held);
            file.is_file()
        };
        #[cfg(not(windows))]
        let unread = true;
        // Looked at, with no copy that needs it, it goes.
        super::clean_up_left_of(dir.path(), &ours);
        let gone = !left.exists();
        let _ = std::fs::remove_dir_all(&left);
        assert_eq!(
            (not_there, unread, gone),
            (true, true, true),
            "the recovery folder not there, a copy that cannot be read, none"
        );
    }

    #[test]
    fn the_interval_follows_the_stored_minutes() {
        assert_eq!(interval(None), Some(Duration::from_secs(600)));
        assert_eq!(interval(Some(0)), None);
        assert_eq!(interval(Some(5)), Some(Duration::from_secs(300)));
        assert_eq!(interval(Some(7)), Some(Duration::from_secs(600)));
        assert_eq!(
            interval_choices().collect::<Vec<_>>(),
            [0, 5, 10, 15, 30, 60]
        );
    }

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("disccraft-recovery-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// M6.1685: the folder of a session's files that a crash left two days ago, with `name` made in its subtitles.
    fn crashed(name: &str) -> PathBuf {
        let session = disccraft_engine::Session::new();
        let subtitles = session.subtitle_folder();
        let run = subtitles.parent().unwrap().to_path_buf();
        std::fs::create_dir_all(&subtitles).unwrap();
        let file = subtitles.join(name);
        std::fs::write(&file, "sound").unwrap();
        session.made_file(&file);
        dropped_in_a_crash(session);
        let list = std::fs::File::options()
            .append(true)
            .open(run.join("files.txt"))
            .unwrap();
        let two_days = std::time::SystemTime::now() - Duration::from_secs(2 * 24 * 60 * 60);
        list.set_modified(two_days).unwrap();
        run
    }

    /// `value` as a crash drops it: what a session or a window clears away as it goes stays.
    fn dropped_in_a_crash<T>(value: T) {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let _value = value;
            std::panic::resume_unwind(Box::new("crash"));
        }));
    }

    /// The name of `folder`.
    fn folder_name(folder: &Path) -> String {
        folder.file_name().unwrap().to_string_lossy().into_owned()
    }

    /// One pass of the app's UI.
    fn frame(app: &mut DiscCraftApp, ctx: &egui::Context) {
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| app.recovery_ui(ui));
        output.textures_delta.clear();
    }

    /// The copies (not the sidecars) in `dir`.
    fn copies(dir: &Path) -> Vec<PathBuf> {
        std::fs::read_dir(dir)
            .map(|entries| {
                entries
                    .flatten()
                    .map(|entry| entry.path())
                    .filter(|path| path.extension().is_some_and(|e| e == "dcproj"))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// An app whose autosave writes into `dir` at the next pass, and asks about what an earlier run left there.
    fn app_in(dir: &Path, ctx: &egui::Context) -> DiscCraftApp {
        let mut app = DiscCraftApp::new(ctx);
        app.recovery = Recovery::in_dir(
            Some(dir.to_path_buf()),
            Some(Duration::from_secs(600)),
            true,
        );
        app
    }

    /// M6.727: the windows of the tests of a process share its settings folder; one does not ask about the copy
    /// another left (the sweep took over the undo test's copy and went on in its project, in its folder).
    #[test]
    fn a_tests_window_is_not_asked_about_another_windows_copy() {
        let ctx = egui::Context::default();
        let mut first = DiscCraftApp::new(&ctx);
        frame(&mut first, &ctx);
        let _ = first
            .session
            .execute("disc.setBlurayCodec", &json!({"codec": "h264"}))
            .unwrap();
        first.recovery.timer.autosave_now();
        frame(&mut first, &ctx);
        assert_eq!(first.recovery.copies.len(), 1, "{}", first.status);
        // The test ends with unsaved changes: the window goes without quitting, and its copy stays.
        drop(first);
        let second = DiscCraftApp::new(&ctx);
        let waiting = second.recovery.waiting.len();
        if let Some(store) = &second.recovery.store {
            for entry in &second.recovery.waiting {
                let _ = store.remove(entry);
            }
        }
        assert_eq!(waiting, 0);
    }

    /// A project with unsaved changes gets a copy; saving it removes the copy, and so does quitting.
    #[test]
    fn unsaved_changes_are_copied_until_saved_or_quit() {
        let dir = scratch("copy");
        let ctx = egui::Context::default();
        let mut app = app_in(&dir.join("Recovery"), &ctx);
        frame(&mut app, &ctx);
        let _ = app
            .session
            .execute("disc.setBlurayCodec", &json!({"codec": "h264"}))
            .unwrap();
        app.recovery.timer.autosave_now();
        frame(&mut app, &ctx);
        assert_eq!(copies(&dir.join("Recovery")).len(), 1, "{}", app.status);
        // Saved: no copy.
        let _ = app.session.save(Some(&dir.join("saved.dcproj"))).unwrap();
        frame(&mut app, &ctx);
        assert!(copies(&dir.join("Recovery")).is_empty());
        // Changed again and copied, then DiscCraft quits: no copy.
        let _ = app
            .session
            .execute("disc.setBlurayCodec", &json!({"codec": "mpeg2"}))
            .unwrap();
        app.recovery.timer.autosave_now();
        frame(&mut app, &ctx);
        assert_eq!(copies(&dir.join("Recovery")).len(), 1);
        app.recovery_exiting();
        assert!(copies(&dir.join("Recovery")).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// M6.1663: the autosave copies the project as it is while an edit is put off until its files are read (it does not wait
    /// for them, as a save does not), and again once it is made.
    #[test]
    fn the_autosave_copies_the_project_while_an_edit_is_put_off() {
        let dir = scratch("put-off");
        let ctx = egui::Context::default();
        let mut app = app_in(&dir.join("Recovery"), &ctx);
        frame(&mut app, &ctx);
        let _ = app
            .session
            .execute("disc.setBlurayCodec", &json!({"codec": "h264"}))
            .unwrap();
        // (An edit put off: what the window makes once its files are read; not made in these passes.)
        app.put_off(vec![dir.join("never read.m2v")], |app| {
            app.session
                .execute("disc.setName", &json!({"name": "Made"}))
                .map(|_| ())
                .map_err(|_| Vec::new())
        });
        app.recovery.timer.autosave_now();
        frame(&mut app, &ctx);
        let copied = copies(&dir.join("Recovery"));
        let copy = copied
            .first()
            .and_then(|copy| std::fs::read_to_string(copy).ok())
            .unwrap_or_default();
        assert_eq!(copied.len(), 1, "{}", app.status);
        assert!(copy.contains("h264") && !copy.contains("Made"), "{copy}");
        assert_eq!(app.put_off.len(), 1);
        // Made: copied again.
        app.make_put_off(true);
        app.recovery.timer.autosave_now();
        frame(&mut app, &ctx);
        let copied = copies(&dir.join("Recovery"));
        let copy = copied
            .first()
            .and_then(|copy| std::fs::read_to_string(copy).ok())
            .unwrap_or_default();
        assert!(copy.contains("Made"), "{copy}");
        app.recovery_exiting();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A run that ended without quitting leaves its copy; the next start asks, and Recover opens it as an unsaved
    /// project that saves to the file it came from.
    #[test]
    fn a_copy_left_by_a_crash_is_recovered() {
        let dir = scratch("crash");
        let recovery = dir.join("Recovery");
        let original = dir.join("disc.dcproj");
        let expected;
        {
            let ctx = egui::Context::default();
            let mut app = app_in(&recovery, &ctx);
            let _ = app.session.save(Some(&original)).unwrap();
            let _ = app
                .session
                .execute("disc.setBlurayCodec", &json!({"codec": "h264"}))
                .unwrap();
            app.recovery.timer.autosave_now();
            frame(&mut app, &ctx);
            assert_eq!(copies(&recovery).len(), 1);
            expected = disccraft_project::to_json(&app.session.project).unwrap();
            // Dropped without quitting: a crash.
        }
        let ctx = egui::Context::default();
        let mut app = app_in(&recovery, &ctx);
        assert_eq!(app.recovery.waiting.len(), 1);
        assert_eq!(
            app.recovery
                .waiting
                .first()
                .and_then(|entry| entry.meta.original.as_deref()),
            Some(original.as_path())
        );
        app.recovery_answered(Some((craft_ui::dialog::RecoveryAnswer::Recover, false)));
        assert_eq!(app.session.path.as_deref(), Some(original.as_path()));
        assert!(app.session.dirty, "a recovered project has unsaved changes");
        assert_eq!(
            disccraft_project::to_json(&app.session.project).unwrap(),
            expected,
            "{}",
            app.status
        );
        // The copy stays until the project is saved.
        frame(&mut app, &ctx);
        assert_eq!(copies(&recovery).len(), 1);
        let _ = app.session.save(None).unwrap();
        frame(&mut app, &ctx);
        assert!(copies(&recovery).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// M6.1502: an autosave that cannot write its copy says why in the window's language and what to do (save the
    /// project: the changes are not kept for a crash until then). Without a recovery folder it said "no recovery folder",
    /// in English, and nothing to do.
    #[test]
    fn an_autosave_that_fails_says_why_and_what_to_do() {
        let dir = disccraft_test_support::TempDir::new("recovery-fails").unwrap();
        // A file where the folder would be.
        let blocked = dir.join("Recovery");
        std::fs::write(&blocked, b"in the way").unwrap();
        let ctx = egui::Context::default();
        let unwritable = craft_platform::autosave::RecoveryStore::open(blocked.clone())
            .err()
            .map(|error| error.to_string())
            .unwrap();
        for (folder, why) in [
            (Some(blocked), unwritable.as_str()),
            (None, tl!("the system has no folder for settings")),
        ] {
            let mut app = DiscCraftApp::new(&ctx);
            app.recovery = Recovery::in_dir(folder, Some(Duration::from_secs(600)), true);
            frame(&mut app, &ctx);
            let _ = app
                .session
                .execute("disc.setBlurayCodec", &json!({"codec": "h264"}))
                .unwrap();
            app.recovery.timer.autosave_now();
            frame(&mut app, &ctx);
            assert_eq!(
                app.status,
                tlf!(
                    "Autosave failed: {error}. Save the project to keep the changes.",
                    error = why
                )
            );
            assert!(app.recovery.copies.is_empty());
        }
    }

    /// The keys of the copies a DiscCraft started now asks about in `recovery`.
    fn asked_at_a_start(recovery: &Path) -> Vec<String> {
        let started = Recovery::in_dir(
            Some(recovery.to_path_buf()),
            Some(Duration::from_secs(600)),
            true,
        );
        started
            .waiting
            .iter()
            .map(|entry| entry.key.clone())
            .collect()
    }

    /// The project's change `codec`, autosaved at once.
    fn change_and_autosave(app: &mut DiscCraftApp, ctx: &egui::Context, codec: &str) {
        let _ = app
            .session
            .execute("disc.setBlurayCodec", &json!({ "codec": codec }))
            .unwrap();
        app.recovery.timer.autosave_now();
        frame(app, ctx);
    }

    /// M6.1597: the recovery folder deleted while DiscCraft runs takes the run's lock file with it (on Windows too: the
    /// lock is held open so that it may be deleted). The next autosave makes the folder again, and a DiscCraft started
    /// then does not ask about the copy of this run, which goes on: it asked, as of a copy a crash left, and its Discard
    /// took away the copy of the running project (its Recover opened the project in a second window and took the copy
    /// over). The copy stays this run's: quitting takes it away, and a crash leaves it to be asked about, a recovered
    /// project's too, one copy each time.
    #[test]
    fn a_copy_written_after_its_folder_went_is_not_asked_about_while_the_run_goes_on() {
        let dir = disccraft_test_support::TempDir::new("recovery-folder-gone").unwrap();
        let recovery = dir.join("Recovery");
        let ctx = egui::Context::default();

        // A new project, quit at the end.
        let mut app = app_in(&recovery, &ctx);
        frame(&mut app, &ctx);
        change_and_autosave(&mut app, &ctx, "h264");
        assert_eq!(copies(&recovery).len(), 1, "{}", app.status);
        std::fs::remove_dir_all(&recovery).unwrap();
        change_and_autosave(&mut app, &ctx, "mpeg2");
        assert_eq!(copies(&recovery).len(), 1, "{}", app.status);
        let asked = asked_at_a_start(&recovery);
        assert!(
            asked.is_empty(),
            "a start asks about the copy of a run that goes on: {asked:?}"
        );
        change_and_autosave(&mut app, &ctx, "h264");
        assert_eq!(copies(&recovery).len(), 1, "{}", app.status);
        assert!(asked_at_a_start(&recovery).is_empty());
        app.recovery_exiting();
        assert!(copies(&recovery).is_empty(), "{:?}", copies(&recovery));
        drop(app);

        // A recovered project, and a crash at the end.
        let left = crash(&recovery, None, "mpeg2");
        let mut app = app_in(&recovery, &ctx);
        assert_eq!(app.recovery.waiting.len(), 1);
        app.recovery_answered(Some((craft_ui::dialog::RecoveryAnswer::Recover, false)));
        assert!(app.status.starts_with(recovered_words()), "{}", app.status);
        change_and_autosave(&mut app, &ctx, "h264");
        assert_eq!(
            copies(&recovery),
            std::slice::from_ref(&left),
            "{}",
            app.status
        );
        std::fs::remove_dir_all(&recovery).unwrap();
        change_and_autosave(&mut app, &ctx, "mpeg2");
        assert_eq!(copies(&recovery).len(), 1, "{}", app.status);
        let asked = asked_at_a_start(&recovery);
        assert!(
            asked.is_empty(),
            "a start asks about the copy of a run that goes on: {asked:?}"
        );
        let expected = disccraft_project::to_json(&app.session.project).unwrap();
        // Dropped without quitting: a crash.
        drop(app);
        let mut app = app_in(&recovery, &ctx);
        assert_eq!(app.recovery.waiting.len(), 1, "{}", app.status);
        app.recovery_answered(Some((craft_ui::dialog::RecoveryAnswer::Recover, false)));
        assert!(app.status.starts_with(recovered_words()), "{}", app.status);
        assert_eq!(
            disccraft_project::to_json(&app.session.project).unwrap(),
            expected
        );
        app.recovery_exiting();
        assert!(copies(&recovery).is_empty(), "{:?}", copies(&recovery));
    }

    /// What the status bar says of a recovered copy before its name.
    fn recovered_words() -> &'static str {
        tl!("Recovered: {name}").trim_end_matches("{name}")
    }

    /// A crash of a run whose project has unsaved changes, with the copy it leaves in `recovery` (its path).
    fn crash(recovery: &Path, saved: Option<&Path>, codec: &str) -> PathBuf {
        let before = copies(recovery);
        let ctx = egui::Context::default();
        let mut app = app_in(recovery, &ctx);
        if let Some(saved) = saved {
            let _ = app.session.save(Some(saved)).unwrap();
        }
        let _ = app
            .session
            .execute("disc.setBlurayCodec", &json!({ "codec": codec }))
            .unwrap();
        app.recovery.timer.autosave_now();
        frame(&mut app, &ctx);
        // Dropped without quitting.
        let mut made: Vec<PathBuf> = copies(recovery)
            .into_iter()
            .filter(|copy| !before.contains(copy))
            .collect();
        assert_eq!(made.len(), 1, "{}", app.status);
        made.pop().unwrap()
    }

    /// M6.1510: a copy that is no project DiscCraft reads (cut short) is asked about once: Recover puts it aside, whole
    /// and with what the folder says of it, in the recovery folder's `Unopened`, says so and where, and the copy before
    /// it is asked about next; no start asks about it again. (It was asked about at every start, and Recover failed
    /// each time.)
    #[test]
    fn a_copy_that_does_not_open_is_put_aside_and_not_asked_about_again() {
        let dir = disccraft_test_support::TempDir::new("recovery-unopened").unwrap();
        let recovery = dir.join("Recovery");
        let older = crash(&recovery, None, "mpeg2");
        std::thread::sleep(Duration::from_millis(50));
        let newer = crash(&recovery, None, "h264");
        let bytes = std::fs::read(&newer).unwrap();
        let cut = bytes.get(..bytes.len() / 2).unwrap().to_vec();
        std::fs::write(&newer, &cut).unwrap();

        let ctx = egui::Context::default();
        let mut app = app_in(&recovery, &ctx);
        assert_eq!(app.recovery.waiting.len(), 2);
        assert_eq!(
            app.recovery.waiting.first().map(|entry| &entry.path),
            Some(&newer)
        );
        app.recovery_answered(Some((craft_ui::dialog::RecoveryAnswer::Recover, false)));
        let kept = recovery.join("Unopened").join(newer.file_name().unwrap());
        assert_eq!(std::fs::read(&kept).unwrap(), cut, "kept whole");
        assert!(kept.with_extension("json").is_file());
        assert!(!newer.exists() && !newer.with_extension("json").exists());
        let told = tl!(
            "The autosaved copy could not be opened: {error}. It is kept as {path} and not offered again."
        );
        assert!(
            app.status.ends_with(told.rsplit("{path}").next().unwrap())
                && app.status.contains(&kept.display().to_string()),
            "{}",
            app.status
        );
        // The copy before it is asked about, and opens.
        assert_eq!(app.recovery.waiting.len(), 1);
        assert_eq!(
            app.recovery.waiting.first().map(|entry| &entry.path),
            Some(&older)
        );
        app.recovery_answered(Some((craft_ui::dialog::RecoveryAnswer::Recover, false)));
        assert!(app.status.starts_with(recovered_words()), "{}", app.status);
        app.recovery_exiting();
        drop(app);

        let app = app_in(&recovery, &ctx);
        assert!(
            app.recovery.waiting.is_empty(),
            "{:?}",
            app.recovery.waiting
        );
    }

    /// M6.1510: a project recovered after a crash asks before a save over its file that another program saved after
    /// the crashed run last read or wrote it, also before the recovery: the copy keeps the file's stamp. (It took the
    /// file as it was at the recovery, and replaced that save without a word.) A copy of a DiscCraft before, which
    /// kept none, opens as before: a save asks of the other program's saves after the recovery.
    #[test]
    fn a_recovered_project_tells_another_programs_save_before_the_recovery() {
        let dir = disccraft_test_support::TempDir::new("recovery-stamp").unwrap();
        let recovery = dir.join("Recovery");
        let original = dir.join("disc.dcproj");
        let another = |name: &str| {
            let mut project = disccraft_project::Project::default();
            name.clone_into(&mut project.settings.name);
            disccraft_project::save(&project, &original).unwrap();
        };
        let recovered = || {
            let ctx = egui::Context::default();
            let mut app = app_in(&recovery, &ctx);
            app.recovery_answered(Some((craft_ui::dialog::RecoveryAnswer::Recover, false)));
            assert!(app.status.starts_with(recovered_words()), "{}", app.status);
            app
        };

        // A copy of a DiscCraft before.
        let copy = crash(&recovery, Some(&original), "h264");
        let mut envelope: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&copy).unwrap()).unwrap();
        assert!(envelope.get("originalFile").is_some());
        let _ = envelope.as_object_mut().unwrap().remove("originalFile");
        std::fs::write(&copy, envelope.to_string()).unwrap();
        another("Another's, before");
        let mut app = recovered();
        assert!(app.session.outside_change(&original).is_none());
        another("Another's, after");
        assert!(app.session.outside_change(&original).is_some());
        app.recovery_exiting();
        drop(app);

        // This DiscCraft's copy.
        let _ = crash(&recovery, Some(&original), "mpeg2");
        another("Another's, before");
        let mut app = recovered();
        let change = app.session.outside_change(&original);
        assert!(change.is_some(), "a save before the recovery is told");
        app.recovery_exiting();
    }

    /// Discard removes the copy; closing the dialog keeps it for the next start.
    #[test]
    fn discard_removes_the_copy_and_closing_keeps_it() {
        let dir = scratch("discard");
        let recovery = dir.join("Recovery");
        for keep in [true, false] {
            {
                let ctx = egui::Context::default();
                let mut app = app_in(&recovery, &ctx);
                let _ = app
                    .session
                    .execute("disc.setBlurayCodec", &json!({"codec": "h264"}))
                    .unwrap();
                app.recovery.timer.autosave_now();
                frame(&mut app, &ctx);
            }
            let ctx = egui::Context::default();
            let mut app = app_in(&recovery, &ctx);
            assert!(!app.recovery.waiting.is_empty());
            if keep {
                app.recovery_answered(None);
                assert!(!copies(&recovery).is_empty());
            } else {
                app.recovery_answered(Some((craft_ui::dialog::RecoveryAnswer::Discard, true)));
                assert!(copies(&recovery).is_empty());
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The texts the recovery question draws in `language`.
    fn question_texts(language: crate::i18n::Language) -> Vec<String> {
        fn texts(shape: &egui::Shape, out: &mut Vec<String>) {
            match shape {
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| texts(shape, out)),
                egui::Shape::Text(text) => out.push(text.galley.text().to_owned()),
                _ => {}
            }
        }
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let mut host = craft_ui::dialog::DialogHost::new();
        host.enqueue(
            craft_ui::dialog::StartupStage::Recovery,
            craft_ui::dialog::RecoveryDialog::new(craft_ui::dialog::RecoveredDocument::new(
                "doc-1",
                "disc.dcproj",
                Duration::from_secs(300),
            )),
        );
        let mut out = Vec::new();
        for _ in 0..3 {
            let _ = crate::framework::before_input(&ctx, language);
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1000.0, 700.0),
                    )),
                    ..Default::default()
                },
                |ui| host.run(ui),
            );
            output.textures_delta.clear();
            out.clear();
            for shape in &output.shapes {
                texts(&shape.shape, &mut out);
            }
        }
        out
    }

    /// The question about a copy reads in the interface's language (its words come from DiscCraft's catalogs).
    #[test]
    fn the_recovery_question_reads_in_japanese() {
        let english = question_texts(crate::i18n::Language::En);
        assert!(
            english.iter().any(|text| text == "Recover Unsaved Work"),
            "{english:?}"
        );
        let japanese = question_texts(crate::i18n::Language::Ja);
        for expected in ["保存していない作業の復元", "復元", "破棄"] {
            assert!(
                japanese.iter().any(|text| text == expected),
                "{expected}: {japanese:?}"
            );
        }
        assert!(
            japanese
                .iter()
                .any(|text| text.starts_with("「disc.dcproj」には") && text.contains("5 分前")),
            "{japanese:?}"
        );
    }
}
