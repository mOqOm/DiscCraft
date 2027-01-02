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

/// M6.1770: how soon the window looks again while a Recover waits on a question.
const LOOK_AGAIN: Duration = Duration::from_millis(100);

/// The extension of a recovery copy: a DiscCraft project.
const EXTENSION: &str = "dcproj";

/// M6.1510: the folder of the recovery folder that the copies DiscCraft could not open are put in (a copy cut short, one
/// of a newer DiscCraft), which no start asks about: they were asked about at every start, and Recover failed each time.
const UNOPENED: &str = "Unopened";

/// M6.1756: the folder of the recovery folder with the claims on the copies an earlier run left ([`Claim`]), each
/// `<the copy's file name>.lock` (which the look for the folders the copies need passes over: [`is_a_runs_lock`]).
const CLAIMS: &str = "Claims";

/// M6.1756: a copy an earlier run left, taken for this window alone ([`Recovery::claim`]) while it is recovered or
/// discarded, and while the project recovered from it is this window's: the lock of its claim, which one DiscCraft holds
/// at a time (and none once it ends, a crash too). Let go, the claim's file goes.
struct Claim {
    /// The document recovered from the copy, once it is.
    document: Option<u64>,
    path: PathBuf,
    _file: std::fs::File,
}

impl Drop for Claim {
    fn drop(&mut self) {
        // (Removed while it is still locked: one who opens it now finds the copy this window's, or gone.)
        let _ = std::fs::remove_file(&self.path);
    }
}

/// M6.1756: what [`Recovery::claim`] found of a copy an earlier run left.
enum Claimed {
    /// This window has it.
    Here(Claim),
    /// Another DiscCraft has recovered it: it holds the claim, or the copy is that DiscCraft's now.
    Elsewhere,
    /// M6.1759: it is not there any more: another DiscCraft recovered it and saved, closed or discarded its project since, or
    /// discarded it (or its file was deleted). It is open nowhere.
    Gone,
    /// No claim could be made (the recovery folder cannot be written): the copy is recovered or discarded as before.
    Unclaimed,
}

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
    /// M6.1756: the claim on the copy the project was recovered from, while it is this window's.
    claim: Option<Claim>,
    /// M6.1770: Recover was chosen, and waits on the questions about the project that is open
    /// ([`crate::confirm::PendingAction::Recover`], which holds what this points to for as long as it is to happen).
    chosen: Option<std::sync::Weak<()>>,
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
            claim: None,
            chosen: None,
        };
        recovery.ask_next();
        recovery
    }

    /// M6.1756: takes the copy `entry` an earlier run left for this window alone, before it is recovered or discarded:
    /// the lock of its claim in [`CLAIMS`] (which one DiscCraft gets at a time), then a look that it is still a copy no
    /// running DiscCraft has. Two DiscCrafts started together, or one started after another recovered a copy and before
    /// that one's autosave wrote it, both asked about it: both recovered it (the second one without its temporary files,
    /// which the first took over: once the first was saved and closed, the second's project used files that were gone),
    /// and the second one's Discard took the copy of the first one's unsaved changes away.
    fn claim(&self, entry: &RecoveryEntry) -> Claimed {
        let Some(store) = &self.store else {
            return Claimed::Unclaimed;
        };
        let opened = entry.path.file_name().and_then(|name| {
            let folder = store.dir().join(CLAIMS);
            std::fs::create_dir_all(&folder).ok()?;
            let path = folder.join(format!("{}.lock", name.to_string_lossy()));
            let file = std::fs::File::options()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(&path)
                // (One made before, in a folder that cannot be written now: a lock needs no writing.)
                .or_else(|_| std::fs::File::open(&path))
                .ok()?;
            Some((path, file))
        });
        let claim = match opened {
            Some((path, file)) => match file.try_lock() {
                Ok(()) => Some(Claim {
                    document: None,
                    path,
                    _file: file,
                }),
                Err(std::fs::TryLockError::WouldBlock) => return Claimed::Elsewhere,
                Err(std::fs::TryLockError::Error(_)) => None,
            },
            None => None,
        };
        // (Recovered in another DiscCraft, which wrote it as its own since, or saved its project. Not when the folder cannot
        // be looked into, which lists no copy.)
        let listed = std::fs::read_dir(store.dir()).is_ok();
        if listed && !store.leftovers().iter().any(|left| left.key == entry.key) {
            let gone = std::fs::metadata(&entry.path)
                .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound);
            return if gone {
                Claimed::Gone
            } else {
                Claimed::Elsewhere
            };
        }
        claim.map_or(Claimed::Unclaimed, Claimed::Here)
    }

    /// Turns the autosave on or off, or changes its interval (Preferences ▸ General).
    pub(crate) fn set_interval(&mut self, interval: Option<Duration>) {
        self.timer.set_interval(interval);
    }

    /// M6.1768: whether the question about a copy an earlier run left is up: the start screen waits for its answer.
    pub(crate) fn asks(&self) -> bool {
        !self.waiting.is_empty()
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
        // M6.1756: and the claim on the copy it was recovered from (after the copy: nobody takes it in between).
        if self
            .claim
            .as_ref()
            .is_some_and(|claim| claim.document == Some(document))
        {
            self.claim = None;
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
        if let Some(chosen) = &self.recovery.chosen {
            if chosen.strong_count() == 0 {
                // M6.1770: it is not to happen (cancelled): the question again.
                self.recovery.chosen = None;
                self.recovery.ask_next();
            } else {
                ui.ctx().request_repaint_after(LOOK_AGAIN);
            }
        }
        self.recovery.dialogs.run(ui);
        if let Some(result) = self.recovery.dialogs.take::<RecoveryDialog>() {
            match result.ok() {
                // M6.1770: as another project opened: after the questions about the one that is open (its changes made
                // while this question was up, over the control channel, went without a word).
                Some(choice) if choice.answer == RecoveryAnswer::Recover => {
                    let held = std::sync::Arc::new(());
                    self.recovery.chosen = Some(std::sync::Arc::downgrade(&held));
                    let all = choice.apply_to_all;
                    let action = crate::confirm::PendingAction::Recover { all, held };
                    self.confirm_or_run(ui.ctx(), action);
                    ui.ctx().request_repaint_after(LOOK_AGAIN);
                }
                choice => self
                    .recovery_answered(choice.map(|choice| (choice.answer, choice.apply_to_all))),
            }
        }
    }

    /// M6.1770: Recover, once the project that is open may go.
    pub(crate) fn recover_now(&mut self, all: bool) {
        self.recovery.chosen = None;
        self.recovery_answered(Some((RecoveryAnswer::Recover, all)));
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
                for entry in &asked {
                    // M6.1756: not a copy another DiscCraft has recovered: its unsaved changes are there.
                    let claim = match self.recovery.claim(entry) {
                        Claimed::Elsewhere => {
                            self.status = recovered_elsewhere(&entry.meta.name);
                            continue;
                        }
                        Claimed::Gone => continue,
                        Claimed::Here(claim) => Some(claim),
                        Claimed::Unclaimed => None,
                    };
                    if let Some(store) = &self.recovery.store {
                        let _ = store.remove(entry);
                    }
                    drop(claim);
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
        // M6.1756: not one another DiscCraft has recovered ([`Recovery::claim`]).
        let mut claim = match self.recovery.claim(entry) {
            Claimed::Elsewhere => {
                self.status = recovered_elsewhere(&entry.meta.name);
                return false;
            }
            Claimed::Gone => {
                self.status = copy_gone(&entry.meta.name);
                return false;
            }
            Claimed::Here(claim) => Some(claim),
            Claimed::Unclaimed => None,
        };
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
                // (M6.1770: the copy of the project before goes, as when another is opened: it was saved, or its changes
                // were let go.)
                if let Some(before) = self.recovery.document.replace(document) {
                    self.recovery.discard(before);
                }
                if let Some(store) = &self.recovery.store {
                    store.adopt(document, entry);
                    let _ = self.recovery.copies.insert(document);
                }
                // M6.1756: written again now, as this run's copy, so that a DiscCraft started from now on does not ask
                // about it (until this one's autosave wrote it, each did). Where it cannot be written, the copy stays
                // as it was (and the claim, while the project is this window's).
                let _ = self.write_recovery_copy(document);
                if let Some(claim) = claim.as_mut() {
                    claim.document = Some(document);
                }
                self.recovery.claim = claim;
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

/// M6.1756: what the window says of the copy of `name` that another DiscCraft has recovered, when it is to be recovered or
/// discarded here: where the unsaved changes are.
fn recovered_elsewhere(name: &str) -> String {
    tlf!(
        "{name} was recovered in another DiscCraft: it is open there, with its unsaved changes.",
        name = name
    )
}

/// M6.1759: what the window says when the copy of `name` that is to be recovered is not there any more.
fn copy_gone(name: &str) -> String {
    tlf!(
        "The autosaved copy of {name} is no longer there: its project was saved, closed or discarded in another DiscCraft, or the copy was deleted.",
        name = name
    )
}

/// M6.1678: whether `file` of the recovery folder is the lock that marks a run as alive (craft-platform's
/// `instance-….lock`), which holds no copy. M6.1756: or a claim on a copy ([`CLAIMS`]).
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
    use craft_ui::dialog::RecoveryAnswer;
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

    /// M6.1756: the role of a DiscCraft that [`a_copy_recovered_in_another_disccraft_is_left_to_it`] starts
    /// ([`another_disccraft`]), and the folder of that test.
    const OTHER_ROLE: &str = "DISCCRAFT_RECOVERY_TEST_ROLE";
    const OTHER_DIR: &str = "DISCCRAFT_RECOVERY_TEST_DIR";

    /// M6.1756: a run that made `film.wav` in its temporary folder and used it, as a crash leaves it, with its copy in
    /// `recovery`: the file, and the run's folder.
    fn crashed_with_a_file(recovery: &Path, ctx: &egui::Context) -> (PathBuf, PathBuf) {
        let mut before = app_in(recovery, ctx);
        frame(&mut before, ctx);
        let subtitles = before.session.subtitle_folder();
        std::fs::create_dir_all(&subtitles).unwrap();
        let used = subtitles.join("film.wav");
        std::fs::write(&used, "sound").unwrap();
        before.session.made_file(&used);
        let _ = before
            .session
            .execute("asset.import", &json!({ "path": &used }))
            .unwrap();
        assert!(before.keep_a_copy().unwrap());
        dropped_in_a_crash(before);
        let run = subtitles.parent().unwrap().to_path_buf();
        (used, run)
    }

    /// Whether the project of `app` uses `file`.
    fn uses(app: &DiscCraftApp, file: &Path) -> bool {
        let assets = app.session.project.assets.values();
        assets
            .map(|asset| Path::new(&asset.path))
            .any(|path| path == file)
    }

    /// Waits for the file `name` in `dir`, a minute at most.
    fn wait_for(dir: &Path, name: &str) {
        for _ in 0..600 {
            if dir.join(name).exists() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        panic!("{name} was not made");
    }

    /// M6.1756: another DiscCraft, of `role`, whose copies are in `dir`'s `Recovery`: it says how many copies its start
    /// asks about; `recover` and `discard` (started before the test's own recovers the copy: `<role>.asked`) answer so once
    /// `go` is there, and say what came of it.
    fn another_disccraft(role: &str, dir: &Path) {
        let recovery = dir.join("Recovery");
        let ctx = egui::Context::default();
        let mut app = app_in(&recovery, &ctx);
        frame(&mut app, &ctx);
        let asked = app.recovery.waiting.len();
        let name = app
            .recovery
            .waiting
            .first()
            .map(|entry| entry.meta.name.clone());
        let mut told = format!("{role}: asked {asked}");
        if role != "late" {
            std::fs::write(dir.join(format!("{role}.asked")), "").unwrap();
            wait_for(dir, "go");
            let answer = if role == "discard" {
                RecoveryAnswer::Discard
            } else {
                RecoveryAnswer::Recover
            };
            app.recovery_answered(Some((answer, false)));
            let used = PathBuf::from(std::fs::read_to_string(dir.join("used.txt")).unwrap());
            let where_it_is =
                name.is_some_and(|name| app.status == super::recovered_elsewhere(&name));
            told += &format!(
                ", told where it is {where_it_is}, uses its file {}, copies {}",
                uses(&app, &used),
                copies(&recovery).len()
            );
        }
        app.recovery_exiting();
        println!("M1756 {told}");
    }

    /// M6.1756: a copy a crash left, which another DiscCraft has recovered, is left to that one: a DiscCraft started
    /// before it was recovered (and asked about it) does not recover it too, nor does its Discard take it away, and says
    /// where it is; one started after it was recovered does not ask about it. Each recovered it (the second one without the
    /// temporary files, which the first took over: once the first was saved and closed, the second one's project used
    /// files that were gone), and Discard took away the copy of the unsaved changes the first one goes on with; a start
    /// asked about it until the first one's autosave wrote it. In DiscCrafts of their own (programs of this test).
    #[test]
    fn a_copy_recovered_in_another_disccraft_is_left_to_it() {
        if let (Ok(role), Some(dir)) = (std::env::var(OTHER_ROLE), std::env::var_os(OTHER_DIR)) {
            another_disccraft(&role, Path::new(&dir));
            return;
        }
        let dir = disccraft_test_support::TempDir::new("recovery-another").unwrap();
        let recovery = dir.join("Recovery");
        let ctx = egui::Context::default();
        let (used, run) = crashed_with_a_file(&recovery, &ctx);
        std::fs::write(dir.join("used.txt"), used.to_string_lossy().as_bytes()).unwrap();
        let start = |role: &str| {
            std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "recovery::tests::a_copy_recovered_in_another_disccraft_is_left_to_it",
                    "--exact",
                    "--nocapture",
                    "--test-threads=1",
                ])
                .env(OTHER_ROLE, role)
                .env(OTHER_DIR, dir.path())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .unwrap()
        };
        let said = |child: std::process::Child| {
            let ran = child.wait_with_output().unwrap();
            let out = String::from_utf8_lossy(&ran.stdout).into_owned();
            assert!(
                ran.status.success(),
                "{out}{}",
                String::from_utf8_lossy(&ran.stderr)
            );
            let line = out
                .lines()
                .find_map(|line| Some(line.split_once("M1756 ")?.1));
            line.unwrap_or_default().to_owned()
        };
        // Two started before this one recovers the copy.
        let before: Vec<std::process::Child> = ["recover", "discard"].map(start).into();
        for role in ["recover", "discard"] {
            wait_for(dir.path(), &format!("{role}.asked"));
        }
        let mut app = app_in(&recovery, &ctx);
        frame(&mut app, &ctx);
        assert_eq!(app.recovery.waiting.len(), 1);
        app.recovery_answered(Some((RecoveryAnswer::Recover, false)));
        assert!(app.status.starts_with(recovered_words()), "{}", app.status);
        // One started now, and the two answer.
        let mut found = vec![said(start("late"))];
        std::fs::write(dir.join("go"), "").unwrap();
        found.extend(before.into_iter().map(said));
        let kept = (copies(&recovery).len(), uses(&app, &used), used.is_file());
        // The copy is this one's: its save takes it away.
        let _ = app.session.save(Some(&dir.join("disc.dcproj"))).unwrap();
        frame(&mut app, &ctx);
        let saved = copies(&recovery).len();
        app.recovery_exiting();
        let _ = std::fs::remove_dir_all(&run);
        assert_eq!(
            found,
            [
                "late: asked 0",
                "recover: asked 1, told where it is true, uses its file false, copies 1",
                "discard: asked 1, told where it is true, uses its file false, copies 1",
            ]
        );
        assert_eq!((kept, saved), ((1, true, true), 0));
    }

    /// M6.1756: a copy is taken for one window alone before it is recovered or discarded ([`super::Recovery::claim`]):
    /// while another has it (both answered in the same moment), Recover and Discard leave it to that one and say where it
    /// is; let go, it is recovered. The claim goes when the recovered project is saved.
    #[test]
    fn a_copy_another_window_takes_is_left_to_it() {
        let dir = disccraft_test_support::TempDir::new("recovery-claimed").unwrap();
        let recovery = dir.join("Recovery");
        let ctx = egui::Context::default();
        let (used, run) = crashed_with_a_file(&recovery, &ctx);
        let (mut first, mut second, mut third) = (
            app_in(&recovery, &ctx),
            app_in(&recovery, &ctx),
            app_in(&recovery, &ctx),
        );
        let name = first.recovery.waiting.first().unwrap().meta.name.clone();
        let told = |app: &DiscCraftApp| app.status == super::recovered_elsewhere(&name);
        let super::Claimed::Here(claim) = first
            .recovery
            .claim(first.recovery.waiting.first().unwrap())
        else {
            panic!("the first window did not take the copy");
        };
        second.recovery_answered(Some((RecoveryAnswer::Discard, false)));
        let discarded = (told(&second), copies(&recovery).len());
        third.recovery_answered(Some((RecoveryAnswer::Recover, false)));
        let recovered = (told(&third), uses(&third, &used));
        drop(claim);
        first.recovery_answered(Some((RecoveryAnswer::Recover, false)));
        let opened = (
            first.status.starts_with(recovered_words()),
            uses(&first, &used),
        );
        let claims = || std::fs::read_dir(recovery.join(super::CLAIMS)).map_or(0, Iterator::count);
        let held = claims();
        let _ = first.session.save(Some(&dir.join("disc.dcproj"))).unwrap();
        frame(&mut first, &ctx);
        let after = claims();
        for app in [&mut first, &mut second, &mut third] {
            app.recovery_exiting();
        }
        let _ = std::fs::remove_dir_all(&run);
        assert_eq!(
            (discarded, recovered, opened, held, after),
            ((true, 1), (true, false), (true, true), 1, 0)
        );
    }

    /// M6.1756: a DiscCraft that crashes after it recovered a copy (written again as its own) leaves that copy to the next
    /// start, which asks about it and recovers it with its temporary files; the file of the claim the crash left (a lock no
    /// longer held) does not stand in the way.
    #[test]
    fn a_copy_recovered_before_a_crash_is_asked_about_at_the_next_start() {
        let dir = disccraft_test_support::TempDir::new("recovery-again").unwrap();
        let recovery = dir.join("Recovery");
        let ctx = egui::Context::default();
        let (used, run) = crashed_with_a_file(&recovery, &ctx);
        let mut app = app_in(&recovery, &ctx);
        frame(&mut app, &ctx);
        app.recovery_answered(Some((RecoveryAnswer::Recover, false)));
        let recovered = (app.status.starts_with(recovered_words()), uses(&app, &used));
        let mut later = app_in(&recovery, &ctx);
        let asked_later = later.recovery.waiting.len();
        later.recovery_exiting();
        dropped_in_a_crash(app);
        let mut next = app_in(&recovery, &ctx);
        let asked = next.recovery.waiting.len();
        if let Some(name) = next
            .recovery
            .waiting
            .first()
            .and_then(|entry| entry.path.file_name())
        {
            let claims = recovery.join(super::CLAIMS);
            std::fs::create_dir_all(&claims).unwrap();
            std::fs::write(claims.join(format!("{}.lock", name.to_string_lossy())), "").unwrap();
        }
        next.recovery_answered(Some((RecoveryAnswer::Recover, false)));
        let again = (
            next.status.starts_with(recovered_words()),
            uses(&next, &used),
            used.is_file(),
        );
        next.recovery_exiting();
        let _ = std::fs::remove_dir_all(&run);
        assert_eq!(
            (recovered, asked_later, asked, again),
            ((true, true), 0, 1, (true, true, true))
        );
    }

    /// M6.1756: a copy that cannot be written again as it is recovered (its folder cannot be written then: a full disk, a
    /// folder made read-only) stays as it was: the project is recovered all the same, and a crash leaves the copy to be
    /// asked about at the next start, whole. (Its folder closed to writing for this user.)
    #[cfg(windows)]
    #[test]
    fn a_copy_that_cannot_be_written_again_stays_for_the_next_start() {
        let dir = disccraft_test_support::TempDir::new("recovery-unwritten").unwrap();
        let recovery = dir.join("Recovery");
        let ctx = egui::Context::default();
        let (used, run) = crashed_with_a_file(&recovery, &ctx);
        let copy = copies(&recovery).pop().unwrap();
        let bytes = std::fs::read(&copy).unwrap();
        let mut app = app_in(&recovery, &ctx);
        frame(&mut app, &ctx);
        let whoami = std::process::Command::new("whoami").output().unwrap();
        let user = String::from_utf8_lossy(&whoami.stdout).trim().to_owned();
        let icacls = |how: &[String]| {
            let ran = std::process::Command::new("icacls")
                .arg(&recovery)
                .args(how)
                .output()
                .unwrap();
            ran.status.success()
        };
        /// Lets the folder be written again, whatever happens.
        struct Open<'a>(&'a dyn Fn(&[String]) -> bool, String);
        impl Drop for Open<'_> {
            fn drop(&mut self) {
                let _ = (self.0)(&["/remove:d".to_owned(), self.1.clone()]);
            }
        }
        let open = Open(&icacls, user.clone());
        assert!(icacls(&[
            "/deny".to_owned(),
            format!("{user}:(OI)(CI)(WD,AD,WEA,WA)")
        ]));
        let closed = std::fs::write(recovery.join("probe.txt"), "x").is_err();
        app.recovery_answered(Some((RecoveryAnswer::Recover, false)));
        let recovered = (app.status.starts_with(recovered_words()), uses(&app, &used));
        let unchanged = std::fs::read(&copy).ok() == Some(bytes.clone());
        dropped_in_a_crash(app);
        drop(open);
        let mut next = app_in(&recovery, &ctx);
        let asked = next.recovery.waiting.len();
        next.recovery_answered(Some((RecoveryAnswer::Recover, false)));
        let again = (
            next.status.starts_with(recovered_words()),
            uses(&next, &used),
        );
        next.recovery_exiting();
        let _ = std::fs::remove_dir_all(&run);
        assert_eq!(
            (closed, recovered, unchanged, asked, again),
            (true, (true, true), true, 1, (true, true))
        );
    }

    /// M6.1759: Recover of a copy that another DiscCraft recovered and saved since, or quit without saving, or discarded, or
    /// whose files are gone, says that it is no longer there. It said that it was open in the other DiscCraft, with its unsaved
    /// changes, which were nowhere (with one DiscCraft running, too). Discard of it says nothing: it is gone.
    #[test]
    fn a_copy_no_longer_there_is_not_said_to_be_open_elsewhere() {
        let ctx = egui::Context::default();
        let found = ["saved", "quit", "discarded", "deleted", "crashed"].map(|how| {
            let dir = disccraft_test_support::TempDir::new("recovery-gone").unwrap();
            let recovery = dir.join("Recovery");
            let (used, run) = crashed_with_a_file(&recovery, &ctx);
            let mut other = app_in(&recovery, &ctx);
            let (mut app, mut discards) = (app_in(&recovery, &ctx), app_in(&recovery, &ctx));
            for app in [&mut other, &mut app, &mut discards] {
                frame(app, &ctx);
            }
            let name = app.recovery.waiting.first().unwrap().meta.name.clone();
            let answer = match how {
                "discarded" => RecoveryAnswer::Discard,
                _ => RecoveryAnswer::Recover,
            };
            if how != "deleted" {
                other.recovery_answered(Some((answer, false)));
            }
            match how {
                "saved" => {
                    let _ = other.session.save(Some(&dir.join("disc.dcproj"))).unwrap();
                    frame(&mut other, &ctx);
                }
                "deleted" => std::fs::remove_dir_all(&recovery).unwrap(),
                "crashed" => {
                    dropped_in_a_crash(std::mem::replace(&mut other, DiscCraftApp::new(&ctx)))
                }
                _ => other.recovery_exiting(),
            }
            app.recovery_answered(Some((RecoveryAnswer::Recover, false)));
            let said = if app.status == super::copy_gone(&name) {
                "gone"
            } else if app.status == super::recovered_elsewhere(&name) {
                "open elsewhere"
            } else if app.status.starts_with(recovered_words()) && uses(&app, &used) {
                "recovered"
            } else {
                "something else"
            };
            let before = discards.status.clone();
            if how != "crashed" {
                discards.recovery_answered(Some((RecoveryAnswer::Discard, false)));
            }
            let silent = discards.status == before;
            for app in [&mut other, &mut app, &mut discards] {
                app.recovery_exiting();
            }
            let _ = std::fs::remove_dir_all(&run);
            (how, said, silent)
        });
        assert_eq!(
            found,
            [
                ("saved", "gone", true),
                ("quit", "gone", true),
                ("discarded", "gone", true),
                ("deleted", "gone", true),
                // (Nobody has it: it is this one's to recover.)
                ("crashed", "recovered", true),
            ]
        );
    }

    /// M6.1768: a window that starts with what an earlier run left in `recovery`, as the app does: the start screen up.
    fn started(recovery: &Path) -> crate::ui_test::Window {
        let mut window = crate::ui_test::Window::new();
        window.app.recovery = Recovery::in_dir(
            Some(recovery.to_path_buf()),
            Some(Duration::from_secs(600)),
            true,
        );
        window.app.welcome.open = true;
        let _ = window.settle();
        window
    }

    /// What `window` has up: the question about unsaved work, the start screen.
    fn up(window: &crate::ui_test::Window) -> (bool, bool) {
        (
            window.shows("Recover Unsaved Work"),
            window.shows(tl!("Recent Projects")),
        )
    }

    /// M6.1768: with a copy a crash left, a start asks about it first, and the start screen comes once that is answered:
    /// after Discard, or the question closed; not after Recover, which opens the project. The start screen was over the
    /// question, which nothing told of until a project was made or opened there or it was closed (and Recover then took the
    /// place of that project). Its shortcuts wait with it.
    #[test]
    fn a_start_asks_about_unsaved_work_before_its_start_screen() {
        const QUESTION: (bool, bool) = (true, false);
        const START: (bool, bool) = (false, true);
        let ctx = egui::Context::default();
        let dir = disccraft_test_support::TempDir::new("recovery-first").unwrap();
        let found = ["Recover", "Discard", "closed", "nothing left"].map(|answer| {
            let recovery = dir.join(answer);
            let left = (answer != "nothing left").then(|| crashed_with_a_file(&recovery, &ctx));
            let mut window = started(&recovery);
            let first = up(&window);
            if left.is_some() {
                let _ = window.press(egui::Key::N, egui::Modifiers::COMMAND);
            }
            let made = window.app.welcome.new_project.take().is_some();
            match answer {
                "nothing left" => {}
                "closed" => {
                    let _ = window.press(egui::Key::Escape, egui::Modifiers::NONE);
                }
                button => {
                    let _ = window.click(button);
                }
            }
            let _ = window.settle();
            let opened = left
                .as_ref()
                .is_some_and(|(used, _)| uses(&window.app, used));
            let after = up(&window);
            let kept = copies(&recovery).len();
            window.app.recovery_exiting();
            if let Some((_, run)) = left {
                let _ = std::fs::remove_dir_all(run);
            }
            (answer, first, made, after, opened, kept)
        });
        assert_eq!(
            found,
            [
                ("Recover", QUESTION, false, (false, false), true, 1),
                ("Discard", QUESTION, false, START, false, 0),
                ("closed", QUESTION, false, START, false, 1),
                ("nothing left", START, false, START, false, 0),
            ]
        );
    }

    /// M6.1768: with two copies, each is asked about before the start screen; one that another DiscCraft recovered in the
    /// meantime opens nothing here, and the start screen comes, with the status bar saying where it is.
    #[test]
    fn the_start_screen_waits_for_every_question() {
        let ctx = egui::Context::default();
        let dir = disccraft_test_support::TempDir::new("recovery-every").unwrap();
        let recovery = dir.join("Recovery");
        // (Both runs go on until both copies are there: a start asks about each.)
        let mut runs: Vec<DiscCraftApp> = (0..2).map(|_| app_in(&recovery, &ctx)).collect();
        for app in &mut runs {
            frame(app, &ctx);
            let _ = app
                .session
                .execute("disc.setBlurayCodec", &json!({"codec": "h264"}))
                .unwrap();
            assert!(app.keep_a_copy().unwrap());
        }
        runs.into_iter().for_each(dropped_in_a_crash);
        let mut window = started(&recovery);
        let mut found = vec![up(&window)];
        let _ = window.click("Discard");
        found.push(up(&window));
        let mut other = app_in(&recovery, &ctx);
        let name = other.recovery.waiting.first().unwrap().meta.name.clone();
        other.recovery_answered(Some((RecoveryAnswer::Recover, false)));
        let _ = window.click("Recover");
        found.push(up(&window));
        let told = window.app.status == super::recovered_elsewhere(&name);
        window.app.recovery_exiting();
        other.recovery_exiting();
        assert_eq!(found, [(true, false), (true, false), (false, true)]);
        assert!(told, "{}", window.app.status);
    }

    /// M6.1768: started with a project's file, or given one by a later launch while the question is up: the question stays,
    /// Discard leaves that project open, and no start screen comes.
    #[test]
    fn a_project_named_at_the_start_stays_after_the_question() {
        let ctx = egui::Context::default();
        let dir = disccraft_test_support::TempDir::new("recovery-named").unwrap();
        let named = dir.join("named.dcproj");
        let _ = DiscCraftApp::new(&ctx).session.save(Some(&named)).unwrap();
        for later in [false, true] {
            let recovery = dir.join(format!("Recovery-{later}"));
            let (_, run) = crashed_with_a_file(&recovery, &ctx);
            let mut window = started(&recovery);
            if later {
                let action = crate::confirm::PendingAction::OpenRecent(named.clone());
                let ctx = window.ctx.clone();
                window.app.confirm_or_run(&ctx, action);
            } else {
                window.app.open_path(&named).unwrap();
            }
            let _ = window.settle();
            let first = up(&window);
            let _ = window.click("Discard");
            let after = (up(&window), window.app.session.path.clone());
            window.app.recovery_exiting();
            let _ = std::fs::remove_dir_all(&run);
            assert_eq!(first, (true, false), "{later}");
            assert_eq!(after, ((false, false), Some(named.clone())), "{later}");
        }
    }

    /// M6.1770: a window with the question about the copy in `recovery` up, and a project with an unsaved timeline "Mine"
    /// made since (over the control channel, say), autosaved.
    fn changed_under_the_question(recovery: &Path) -> crate::ui_test::Window {
        let mut window = started(recovery);
        window.app.welcome.open = false;
        let _ = window.run("timeline.create", json!({ "name": "Mine" }));
        assert!(window.app.keep_a_copy().unwrap());
        let _ = window.settle();
        assert!(window.shows("Recover Unsaved Work"));
        window
    }

    /// What `window` has: the question about unsaved work, the one about the changes, the timeline "Mine"; and how many
    /// copies and claims `recovery` has.
    fn state(window: &crate::ui_test::Window, recovery: &Path) -> (bool, bool, bool, usize, usize) {
        let mut timelines = window.app.session.project.timelines.values();
        (
            window.shows("Recover Unsaved Work"),
            window.shows(&tlf!("Save changes to {name}?", name = tl!("Untitled"))),
            timelines.any(|timeline| timeline.name == "Mine"),
            copies(recovery).len(),
            std::fs::read_dir(recovery.join(super::CLAIMS)).map_or(0, Iterator::count),
        )
    }

    /// M6.1770: Recover over a project with unsaved changes made while the question was up asks about them first: Cancel
    /// (and a save given up) goes back to the question, with every copy there and none claimed; No recovers, and the copy
    /// of the changes let go goes; Yes saves them, then recovers. They were lost without a word.
    #[test]
    fn recover_asks_about_the_changes_made_under_the_question() {
        const QUESTION: (bool, bool, bool, usize, usize) = (true, false, true, 2, 0);
        const CHANGES: (bool, bool, bool, usize, usize) = (false, true, true, 2, 0);
        let ctx = egui::Context::default();
        let dir = disccraft_test_support::TempDir::new("recovery-changes").unwrap();
        for save in [false, true] {
            let recovery = dir.join(format!("Recovery-{save}"));
            let (used, run) = crashed_with_a_file(&recovery, &ctx);
            let mut window = changed_under_the_question(&recovery);
            let mut found = vec![state(&window, &recovery)];
            let mut steps = vec!["Recover", tl!("Cancel"), "Recover"];
            if save {
                // (The Save dialog is cancelled.)
                steps.extend([tl!("Yes"), "Recover"]);
            }
            for button in steps {
                let _ = window.click(button);
                let _ = window.settle();
                found.push(state(&window, &recovery));
            }
            let expected = [QUESTION, CHANGES, QUESTION, CHANGES, QUESTION, CHANGES];
            let saved = dir.join("Mine.dcproj");
            if save {
                let path = saved.clone();
                window.answer_dialogs(move |_: &craft_dialogs::Request| {
                    craft_dialogs::Answer::Saved {
                        path: path.clone(),
                        filter: None,
                    }
                });
            }
            assert!(expected.starts_with(&found), "{save}: {found:?}");
            let _ = window.click(if save { tl!("Yes") } else { tl!("No") });
            let _ = window.settle();
            let after = (state(&window, &recovery), uses(&window.app, &used));
            window.app.recovery_exiting();
            let left = copies(&recovery).len();
            let _ = std::fs::remove_dir_all(&run);
            assert_eq!(after, ((false, false, false, 1, 1), true), "{save}");
            assert_eq!(left, 0, "{save}");
            if save {
                let project = disccraft_project::load(&saved).unwrap();
                assert!(project.timelines.values().any(|t| t.name == "Mine"));
            }
        }
    }

    /// M6.1770: a copy that another DiscCraft recovers while the changes are asked about opens nothing here: they stay,
    /// also after No.
    #[test]
    fn the_changes_stay_when_the_copy_was_recovered_elsewhere() {
        let ctx = egui::Context::default();
        let dir = disccraft_test_support::TempDir::new("recovery-changes-stay").unwrap();
        let recovery = dir.join("Recovery");
        let (_, run) = crashed_with_a_file(&recovery, &ctx);
        let mut other = app_in(&recovery, &ctx);
        let name = other.recovery.waiting.first().unwrap().meta.name.clone();
        let mut window = changed_under_the_question(&recovery);
        let _ = window.click("Recover");
        other.recovery_answered(Some((RecoveryAnswer::Recover, false)));
        let _ = window.click(tl!("No"));
        let _ = window.settle();
        let after = state(&window, &recovery);
        let told = window.app.status == super::recovered_elsewhere(&name);
        let dirty = window.app.session.dirty;
        window.app.recovery_exiting();
        other.recovery_exiting();
        let _ = std::fs::remove_dir_all(&run);
        // (The other's copy and claim, and this one's copy.)
        assert_eq!(after, (false, false, true, 2, 1));
        assert!(told && dirty, "{}", window.app.status);
    }
}
