//! M6.1399: an edit the window cannot make yet is made a moment later, while the window goes on.
//!
//! An MPEG-2 video's GOPs are read on a thread of their own when the file is imported or the project opened (M6.668):
//! seconds for a long file. A chapter, a trim or a move of its clip goes to a GOP start, and the GOP step of the Monitor
//! goes to the next one, so none of them can be made without them. The window waited for them: Add Chapter Point, a trim
//! or a move of the clip and Alt + Step held it for 2 to 4 seconds just after a 30-minute program stream was imported.
//! Now such an edit is put off ([`disccraft_build::PutOff`]: the engine changes nothing and says
//! [`disccraft_engine::STILL_READING`]); the status bar says the file is being read, and the edit is made once it is, as
//! one Edit ▸ Undo, as it would have been at once. Those asked for meanwhile are made after it, in order. What only asks
//! something waits for the GOPs, as before, and so do the headless test window, the command line and the tools; a command
//! the control channel sends waits for those put off to be made, off the window's thread (M6.1663: its reply waits), and is
//! made after them.
//!
//! M6.1413: the user takes the edit as made, so nothing goes on without it. Closing the project or DiscCraft, opening or
//! making another, the Build button, Transcode Now and Render wait for every edit put off to be made ([`AfterPutOff`]): a
//! dialog says why, and its Cancel gives up waiting (the edits are still made once their files are read).
//!
//! M6.1663: a save meanwhile saves the project as it is now, without the edits put off (the status bar says so): they are
//! made once their files are read, and the project has unsaved changes again then. It waited in line behind them (M6.1413),
//! and on a drive that does not answer the project could not be saved at all. Stop Reading ([`DiscCraftApp::stop_reading`],
//! on the status bar and in the dialog) leaves out the imports and timelines waiting for their files (M6.1675: not those that
//! only wait in line behind them, M6.1684: nor those whose files were read meanwhile; an Undo or a Redo of what it left out is
//! told as the edits before it are made: [`LeftOut`]).

use crate::app::DiscCraftApp;
use crate::i18n::{tl, tlf};
use crate::put_off_numbers::Renumbers;
use craft_ui::sections::DialogRole;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// How soon the window looks again while an edit is put off.
const LOOK_AGAIN: Duration = Duration::from_millis(100);

/// M6.1660: how long the window waits for what is asked ahead of the files of an edit ([`DiscCraftApp::still_asked`]): on a
/// local disk it is asked by then, and the edit is made at once, as before (not for a file still to be opened).
const SOON: Duration = Duration::from_millis(50);

/// How often the window looks meanwhile whether it is asked (M6.1704: at the latest; also as soon as one file is).
const SOON_STEP: Duration = Duration::from_millis(5);

/// M6.1663: how long the edits put off whose files are read wait at most for a pass without the user's input
/// ([`DiscCraftApp::poll_put_off`]): a key held down gives every pass a key.
const HELD_AT_MOST: Duration = Duration::from_millis(250);

/// The width of the dialog of [`DiscCraftApp::show_put_off_wait`].
const WIDTH: f32 = 360.0;

/// M6.1413: what waits for the edits put off to be made ([`DiscCraftApp::waits_for_put_off`]).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum AfterPutOff {
    /// Closing the project or DiscCraft, opening or making another (each asks about unsaved changes then, as always).
    Action(crate::confirm::PendingAction),
    /// The Build button.
    Build,
    /// Transcode Now, of one asset or of the whole project.
    TranscodeNow(Option<disccraft_project::AssetId>),
    /// File ▸ Render.
    Render(disccraft_build::Render),
}

/// A button of the dialog of [`DiscCraftApp::show_put_off_wait`] other than its Cancel.
#[derive(Clone, Copy)]
enum Waited {
    Exit,
    StopReading,
}

/// M6.1689: what is given the answer of a command once it is made ([`DiscCraftApp::run_command_then`]).
pub(crate) type Answered = Box<dyn FnOnce(&mut DiscCraftApp, &serde_json::Value)>;

/// An edit put off ([`DiscCraftApp::put_off`]).
pub(crate) struct PutOffEdit {
    /// What it is, for Stop Reading.
    kind: PutOffKind,
    /// The files it waits for; none for one that waits in line behind another.
    paths: Vec<PathBuf>,
    /// M6.1663: how many readings of files had failed when it was put off ([`disccraft_build::reading_failures`]).
    since: u64,
    /// M6.1675: how many imports and timelines Stop Reading left out just before it ([`LeftOut::left`]).
    left_before: usize,
    /// M6.1675: asked for before Stop Reading left out imports or timelines: an Undo or a Redo that would take one back, or
    /// make one again, is not made ([`LeftOut`]).
    stopped: bool,
    /// Makes it: `Err` with the files it needs that are still being read, to wait for them.
    then: Box<dyn FnMut(&mut DiscCraftApp) -> Result<(), Vec<PathBuf>>>,
    /// M6.1695: what it may number again, for the edits asked for after it ([`DiscCraftApp::numbers_wait`]).
    renumbers: Renumbers,
    /// M6.1695: a time typed in the Subtitle Clip sheet, which the next one follows (M6.1693).
    follows_cues: bool,
}

impl PutOffEdit {
    /// M6.1695: what it may number again.
    pub(crate) fn renumbers(&self) -> &Renumbers {
        &self.renumbers
    }

    /// M6.1695: whether it is a time typed in the Subtitle Clip sheet.
    pub(crate) fn follows_cues(&self) -> bool {
        self.follows_cues
    }

    /// Whether its files are still being read (M6.1416: or opened, as a timeline made of the file waits for).
    ///
    /// M6.1663: nor for a file a reading of which failed since it was put off, once it is opened (or found not to open):
    /// what is still asked of it fails too, and is asked again later (M6.1660); the edit is made with what the opening found.
    /// A timeline made of a file whose every reading failed after 0.3 seconds waited 13 seconds, for the opening and then for
    /// all else it asks of the file (7.3 to 7.6 seconds now, the opening's; made at once before M6.1660, 3).
    fn waits(&self) -> bool {
        // (M6.1710: what a test says the next looks find.)
        #[cfg(test)]
        if let Some(says) = tests::LOOKS.with(|looks| looks.borrow_mut().pop_front()) {
            return says;
        }
        self.paths.iter().any(|path| {
            (disccraft_build::reading_groups(path) || disccraft_build::warming(path))
                && !(disccraft_build::media_open(path)
                    && disccraft_build::reading_failed_since(path, self.since))
        })
    }
}

/// M6.1705: whether a pointer button is held down in the window on the pass `ctx` draws, or let go on it: a drag goes on, or
/// ends ([`DiscCraftApp::poll_put_off`]). Not while the window is not the one in front, which may not be told a button let go
/// elsewhere (egui keeps it down until the next click).
fn pointer_held(ctx: &egui::Context) -> bool {
    ctx.input(|input| input.focused && (input.pointer.any_down() || input.pointer.any_released()))
}

/// M6.1663: whether the input of the pass `ctx` draws acts on what the window shows: a key pressed, a click, a pointer button
/// let go, text typed, the clipboard's keys, files dropped, a request of a screen reader
/// ([`DiscCraftApp::poll_put_off`]). Not the pointer's moves, nor the wheel.
fn acts(ctx: &egui::Context) -> bool {
    ctx.input(|input| {
        !input.raw.dropped_files.is_empty()
            || input.events.iter().any(|event| {
                matches!(
                    event,
                    egui::Event::Key { pressed: true, .. }
                        | egui::Event::PointerButton { .. }
                        | egui::Event::Text(_)
                        | egui::Event::Copy
                        | egui::Event::Cut
                        | egui::Event::Paste(_)
                        | egui::Event::PasteImage(_)
                        | egui::Event::MiddleClickPaste { .. }
                        | egui::Event::Ime(egui::ImeEvent::Commit(_))
                        | egui::Event::AccessKitActionRequest(_)
                )
            })
    })
}

/// M6.1663: what an edit put off is, for Stop Reading ([`DiscCraftApp::stop_reading`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PutOffKind {
    /// An import, or a timeline made of a file (and what is made with it, a menu's button that plays it), that waits for its
    /// files to be read: what Stop Reading leaves out. (M6.1675: one that only waits in line behind another, its files read or
    /// open, is an [`PutOffKind::Edit`]: Stop Reading left out a file of another drive dropped meanwhile, a timeline of an
    /// asset of the project, and a video dropped on a menu, none of which needed what it left out.)
    Read,
    /// Another edit (one Edit ▸ Undo).
    Edit,
    /// Edit ▸ Undo.
    Undo,
    /// Edit ▸ Redo.
    Redo,
    /// What is no Edit ▸ Undo (the Monitor's step to a GOP).
    Other,
}

/// M6.1675: the steps on Edit ▸ Undo and Edit ▸ Redo since Stop Reading left out imports or timelines, of the edits asked for
/// before it, as they are made ([`DiscCraftApp::make_put_off`]): whether each is one made, or one of what was left out. An
/// Undo asked for before it that would take back one left out is not made, and a Redo that would make one again (or that
/// would find nothing to redo after one): made, they would take back the edit before it instead, or make one undone before
/// it. M6.1663 told which at Stop Reading, taking each edit after it to make a step: an edit that made none (that changed
/// nothing, or failed) left an Undo after it that went back past it, which took back an edit made before them all.
#[derive(Debug)]
pub(crate) struct LeftOut {
    /// Of each step the edits put on the Undo steps (under them are the steps made before, which are made), whether it is.
    done: Vec<bool>,
    /// Of each they took off onto the Redo steps.
    undone: Vec<bool>,
    /// Whether a Redo finds what was undone before the edits put off: no step came since.
    redo_before: bool,
}

impl Default for LeftOut {
    fn default() -> Self {
        Self {
            done: Vec::new(),
            undone: Vec::new(),
            redo_before: true,
        }
    }
}

impl LeftOut {
    /// An import or a timeline left out, which would have made a step.
    fn left(&mut self) {
        self.done.push(false);
        self.undone.clear();
        self.redo_before = false;
    }

    /// An edit made: `stepped`, whether it made a step.
    fn made(&mut self, stepped: bool) {
        if stepped {
            self.done.push(true);
            self.undone.clear();
            self.redo_before = false;
        }
    }

    /// Whether an Undo is made, there being a step to undo (`can`) or not.
    fn undo(&mut self, can: bool) -> bool {
        match self.done.pop() {
            Some(made) => {
                self.undone.push(made);
                made
            }
            None => {
                if can {
                    self.undone.push(true);
                }
                true
            }
        }
    }

    /// Whether a Redo is made, there being a step to redo (`can`) or not.
    fn redo(&mut self, can: bool) -> bool {
        match self.undone.pop() {
            Some(made) => {
                self.done.push(made);
                made
            }
            None => {
                if self.redo_before && can {
                    self.done.push(true);
                }
                self.redo_before
            }
        }
    }
}

/// M6.1663: which of the edits put off, of `kinds` in their order, are made once those of [`PutOffKind::Read`] are left out,
/// each edit making a step ([`LeftOut`]).
#[cfg(test)]
fn kept_without_reading(kinds: &[PutOffKind]) -> Vec<bool> {
    let mut steps = LeftOut::default();
    kinds
        .iter()
        .map(|kind| match kind {
            PutOffKind::Read => {
                steps.left();
                false
            }
            PutOffKind::Edit => {
                steps.made(true);
                true
            }
            PutOffKind::Undo => steps.undo(true),
            PutOffKind::Redo => steps.redo(true),
            PutOffKind::Other => true,
        })
        .collect()
}

/// Whether the command `id` waits in line behind an edit put off: one that changes the project (and Undo, Redo), not one that
/// only asks something.
pub(crate) fn waits_in_line(id: &str) -> bool {
    matches!(id, "edit.undo" | "edit.redo") || is_put_off(id)
}

/// Whether the command `id` is put off when the GOPs it needs are being read: an edit the engine takes back when it finds
/// them unread (one that changes the project), not one that only asks something, which waits for them as before.
pub(crate) fn is_put_off(id: &str) -> bool {
    disccraft_engine::find_command(id).is_some_and(|spec| spec.journal)
}

/// What the status bar says while an edit waits for `paths` to be read.
pub(crate) fn reading_words(paths: &[PathBuf]) -> String {
    tlf!("Reading {name}…", name = reading_name(paths))
}

/// The name of the first of `paths`, as the status bar says it.
pub(crate) fn reading_name(paths: &[PathBuf]) -> String {
    paths.first().map_or_else(String::new, |path| {
        path.file_name().map_or_else(
            || path.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        )
    })
}

impl DiscCraftApp {
    /// M6.1660: the video and sound files among `files` (each with the kind of its asset) of which what `what` asks is still
    /// being asked ahead, on threads of their own ([`disccraft_build::ask_ahead`], begun here; [`disccraft_build::warming`] is
    /// true of them meanwhile), once the window waited for it a moment ([`SOON`]). None in the headless test window, which
    /// waits for its files ([`Self::wait_reads`]). The edit that asks it of them is put off until they are asked
    /// ([`Self::put_off`]): it read the files' headers on the window's thread, which held it a tenth of a second or more
    /// for each reading on a network drive, a USB disk that went to sleep or a disc.
    pub(crate) fn still_asked(
        &self,
        files: impl IntoIterator<Item = (disccraft_project::AssetKind, PathBuf)>,
        what: disccraft_build::Ahead,
    ) -> Vec<PathBuf> {
        self.still_asked_opening(files, what, false)
    }

    /// [`Self::still_asked`]; with `opens`, the window waits the moment ([`SOON`]) also for a file still to be opened, which
    /// the asking opens: M6.1725, the new file of a Replace, which nothing opened before (a small one on a local disk is
    /// opened and asked by then, and the edit is made at once, as before).
    pub(crate) fn still_asked_opening(
        &self,
        files: impl IntoIterator<Item = (disccraft_project::AssetKind, PathBuf)>,
        what: disccraft_build::Ahead,
        opens: bool,
    ) -> Vec<PathBuf> {
        if self.wait_reads {
            return Vec::new();
        }
        // M6.1704: the system is asked about each file once meanwhile (it was asked again each time the window looked).
        let _look = disccraft_engine::OneLook::new();
        let media = |kind: &disccraft_project::AssetKind| {
            matches!(
                kind,
                disccraft_project::AssetKind::Video | disccraft_project::AssetKind::Audio
            )
        };
        let files: Vec<PathBuf> = files
            .into_iter()
            .filter(|(kind, _)| media(kind))
            .map(|(_, path)| path)
            .collect();
        for path in &files {
            disccraft_build::ask_ahead(path, what);
        }
        // (A timeline waits for the file to be opened too, by whatever opens it: M6.1416. An import does not.)
        let asking = |path: &PathBuf| match what {
            disccraft_build::Ahead::Import => disccraft_build::asking_ahead(path, what),
            _ => disccraft_build::warming(path),
        };
        // (Nor for one still to be opened, which takes a while: it is put off at once, as before. Whether it is open is told
        // without reading it: `probe_ready` read a file's head here.)
        let soon = match what {
            disccraft_build::Ahead::Import => SOON,
            _ if opens || files.iter().all(|path| disccraft_build::media_open(path)) => SOON,
            _ => Duration::ZERO,
        };
        let asked_from = Instant::now();
        loop {
            let seen = disccraft_build::asked_count();
            let asking: Vec<PathBuf> = files.iter().filter(|path| asking(path)).cloned().collect();
            let waited = asked_from.elapsed();
            if asking.is_empty() || waited >= soon {
                return asking;
            }
            // M6.1704: until one more is asked, at most `SOON_STEP`: it slept that long each time, while a local file is
            // asked in a millisecond or two (an import of one file took 5 ms longer than alpha.31's).
            disccraft_build::wait_for_asked(seen, SOON_STEP.min(soon.saturating_sub(waited)));
        }
    }

    /// M6.1399: `then` is made once `paths` are read (and those put off before it are made), each time it says what it still
    /// waits for. (M6.1695: it may number any list again, for the edits asked for after it.)
    pub(crate) fn put_off(
        &mut self,
        paths: Vec<PathBuf>,
        then: impl FnMut(&mut Self) -> Result<(), Vec<PathBuf>> + 'static,
    ) {
        self.put_off_as(PutOffKind::Edit, paths, Renumbers::All, then);
    }

    /// [`Self::put_off`], of the `kind` of edit it is (M6.1663), which `renumbers` (M6.1695).
    pub(crate) fn put_off_as(
        &mut self,
        kind: PutOffKind,
        paths: Vec<PathBuf>,
        renumbers: Renumbers,
        then: impl FnMut(&mut Self) -> Result<(), Vec<PathBuf>> + 'static,
    ) {
        self.put_off.push_back(PutOffEdit {
            kind,
            paths,
            since: disccraft_build::reading_failures(),
            left_before: 0,
            stopped: false,
            then: Box::new(then),
            renumbers,
            follows_cues: false,
        });
        self.status = reading_words(self.waited_paths());
    }

    /// M6.1695: a time typed in the Subtitle Clip sheet, `then`, put off behind the edits before it (M6.1693): it may number
    /// the subtitles again, but not for the next time typed, which follows the clips it moves.
    pub(crate) fn put_off_typed_cues(
        &mut self,
        then: impl FnMut(&mut Self) -> Result<(), Vec<PathBuf>> + 'static,
    ) {
        self.put_off_as(PutOffKind::Edit, Vec::new(), Renumbers::cues(), then);
        if let Some(edit) = self.put_off.back_mut() {
            edit.follows_cues = true;
        }
    }

    /// M6.1663: an import or a timeline made of a file, `then`, put off until `paths` are read ([`Self::put_off`]; Stop
    /// Reading leaves it out). It is made before the edits asked for after it, and so is what it puts off itself, which is
    /// left out with it. M6.1675: without `paths` (it waits in line behind another edit put off, its files read or open) it
    /// is an edit as any other, which Stop Reading does not leave out. M6.1695: `renumbers` is what it may number again.
    pub(crate) fn put_off_reading(
        &mut self,
        paths: Vec<PathBuf>,
        renumbers: Renumbers,
        mut then: impl FnMut(&mut Self) + 'static,
    ) {
        let kind = if paths.is_empty() {
            PutOffKind::Edit
        } else {
            PutOffKind::Read
        };
        self.put_off_as(kind, paths, renumbers, move |app| {
            let after = std::mem::take(&mut app.put_off);
            then(app);
            if kind == PutOffKind::Read {
                for edit in &mut app.put_off {
                    edit.kind = PutOffKind::Read;
                }
            }
            app.put_off.extend(after);
            Ok(())
        });
    }

    /// M6.1663: whether an import or a timeline made of a file waits for its files to be read (Stop Reading leaves it out).
    pub(crate) fn reading_put_off(&self) -> bool {
        self.put_off
            .iter()
            .any(|edit| edit.kind == PutOffKind::Read)
    }

    /// M6.1663: Stop Reading: the imports and timelines put off until their files are read are left out (nothing of them is
    /// made), and so is an Undo or a Redo after them that would take one back or make it again ([`LeftOut`], M6.1675: told as
    /// the edits before it are made). The other edits put off are made in their order, as before: none of them needs what
    /// was left out, assets and timelines that were not in the project yet, which nothing could choose or name meanwhile. The
    /// files are still read to the end on their own threads (nothing stops a reading), and nothing waits for them then. On a
    /// drive that does not answer an import waited for as long as DiscCraft ran, and so did every edit after it, closing the
    /// project and opening another.
    ///
    /// M6.1684: not one whose files were read meanwhile ([`PutOffEdit::waits`]), which waits only in line behind another: it
    /// is made in its order, as the user's guide says. A timeline of a file of the project, asked for while the window opened
    /// that file again, was left out although it was open by then.
    pub(crate) fn stop_reading(&mut self) {
        let mut left = 0_usize;
        for mut edit in std::mem::take(&mut self.put_off) {
            if edit.kind == PutOffKind::Read && edit.waits() {
                left = left.saturating_add(1);
                continue;
            }
            edit.left_before = edit.left_before.saturating_add(left);
            left = 0;
            edit.stopped = true;
            self.put_off.push_back(edit);
        }
        if !self.put_off.is_empty() && self.put_off_left.is_none() {
            self.put_off_left = Some(LeftOut::default());
        }
        self.status =
            tl!("Stopped reading: the imports and timelines that waited for it are not made.")
                .to_owned();
    }

    /// M6.1663: what the status bar says after a save while edits are put off: the project was saved without them.
    pub(crate) fn saved_without_put_off(&mut self, saved: &std::path::Path) {
        if self.put_off.is_empty() {
            return;
        }
        let name = reading_name(self.waited_paths());
        self.status = tlf!(
            "Saved: {path} (without the edits waiting for {name}: they are made once it is read)",
            path = saved.display(),
            name = name
        );
    }

    /// M6.1399: the command `id` with `params` made once `paths` are read ([`Self::put_off`]). M6.1663: for the items chosen
    /// when it was asked for, as the edits put off are made on what the window showed then ([`Self::poll_put_off`]):
    /// `copies` makes it for the others chosen with the one `params` names in the combined sheet. It was made for those
    /// chosen together when it came, none outside the sheet's drawing, where it comes: an edit made in the combined sheet
    /// of three rows while an import waited went to the first of them alone.
    ///
    /// M6.1689: `then` is given its answer once it is made ([`Self::run_command_then`]).
    pub(crate) fn put_off_command(
        &mut self,
        id: &str,
        params: serde_json::Value,
        copies: Vec<serde_json::Value>,
        paths: Vec<PathBuf>,
        then: Option<Answered>,
    ) {
        let kind = match id {
            "edit.undo" => PutOffKind::Undo,
            "edit.redo" => PutOffKind::Redo,
            _ => PutOffKind::Edit,
        };
        let renumbers = crate::put_off_numbers::renumbered_by(id, &params, &copies);
        let id = id.to_owned();
        let mut then = then;
        self.put_off_as(kind, paths, renumbers, move |app| {
            let status = app.status.clone();
            match app.run_command_spread(&id, params.clone(), copies.clone()) {
                Err(error) if error == disccraft_engine::STILL_READING => {
                    Err(disccraft_build::unread())
                }
                Ok(value) => {
                    if let Some(then) = then.take() {
                        then(app, &value);
                    }
                    Ok(())
                }
                // M6.1763: a chapter point not added or moved, as one is there or too near, says nothing put off either, as
                // when it is asked for (`add_chapter_at`, `move_chapter`): the status bar said the engine's English.
                Err(error)
                    if error.ends_with(disccraft_engine::CHAPTER_TOO_NEAR)
                        || error.ends_with(disccraft_engine::CHAPTER_GOP_TAKEN) =>
                {
                    app.status = status;
                    Ok(())
                }
                Err(_) => Ok(()),
            }
        });
    }

    /// The files the first edit put off that waits for any waits for (none when none does).
    pub(crate) fn waited_paths(&self) -> &[PathBuf] {
        self.put_off
            .iter()
            .find(|edit| !edit.paths.is_empty())
            .map_or(&[][..], |edit| &edit.paths)
    }

    /// M6.1413: whether `after` waits for the edits put off (true when there are any): it is made once they all are
    /// ([`Self::resume_after_put_off`]), unless the dialog meanwhile is cancelled.
    pub(crate) fn waits_for_put_off(&mut self, after: AfterPutOff) -> bool {
        if self.put_off.is_empty() {
            return false;
        }
        self.after_put_off = Some(after);
        true
    }

    /// M6.1413: makes what waited for the edits put off ([`Self::waits_for_put_off`]) once they are all made. Every pass.
    pub(crate) fn resume_after_put_off(&mut self, ctx: &egui::Context) {
        if !self.put_off.is_empty() {
            return;
        }
        let Some(after) = self.after_put_off.take() else {
            return;
        };
        match after {
            AfterPutOff::Action(action) => self.confirm_or_run(ctx, action),
            AfterPutOff::Build => self.request_build(),
            AfterPutOff::TranscodeNow(only) => self.start_transcode_now(only),
            AfterPutOff::Render(what) => self.start_render(what),
        }
    }

    /// M6.1413: the dialog while something waits for the edits put off ([`AfterPutOff`]): which file is read, and that
    /// the edits go first. Cancel gives up waiting; the edits are still made once it is read.
    ///
    /// M6.1660: closing DiscCraft, it has Exit too, which leaves out the edits not made yet: on a drive that does not answer
    /// they may never be made, and DiscCraft could not be closed (the window's × only waited, and Cancel kept it open).
    ///
    /// M6.1663: while an import or a timeline made of a file waits, it has Stop Reading too ([`Self::stop_reading`]), and
    /// what waited goes on once the other edits are made (at once when none waits for a file): the project could not be
    /// closed, nor another opened or made, while a drive did not answer.
    pub(crate) fn show_put_off_wait(&mut self, ui: &mut egui::Ui) {
        let Some(after) = self.after_put_off.as_ref() else {
            return;
        };
        let exits = matches!(
            after,
            AfterPutOff::Action(crate::confirm::PendingAction::Exit)
        );
        let stops = self.reading_put_off();
        let reading = reading_words(self.waited_paths());
        let mut dialog = crate::widgets::dialog("put_off_wait", "DiscCraft");
        let mut buttons = Vec::new();
        if exits {
            dialog = dialog.button(tl!("Exit"), DialogRole::Alternate);
            buttons.push(Waited::Exit);
        }
        if stops {
            dialog = dialog.button(tl!("Stop Reading"), DialogRole::Alternate);
            buttons.push(Waited::StopReading);
        }
        let answer = dialog
            .button(tl!("Cancel"), DialogRole::Cancel)
            .show(ui, |ui| {
                ui.set_width(WIDTH);
                ui.label(reading.as_str());
                ui.label(tl!(
                    "The edits made while it is read are made first, then DiscCraft goes on."
                ));
                if stops {
                    ui.label(tl!(
                        "Stop Reading leaves out the imports and timelines not made yet."
                    ));
                }
                if exits {
                    ui.label(tl!("Exit leaves out the edits not made yet."));
                }
            });
        let picked = match answer {
            crate::widgets::DialogAnswer::Open => return,
            crate::widgets::DialogAnswer::Picked(index) => buttons.get(index).copied(),
            crate::widgets::DialogAnswer::Closed => None,
        };
        match picked {
            Some(Waited::Exit) => {
                // (What was made stays, and is asked about as at any Exit. M6.1675: what the control channel sent meanwhile
                // is left out too: it was made after this, on the project DiscCraft closed without asking about it.)
                self.put_off.clear();
                self.put_off_left = None;
                self.leave_out_held_requests();
                self.after_put_off = None;
                self.status.clear();
                self.confirm_or_run(ui.ctx(), crate::confirm::PendingAction::Exit);
            }
            // (What waited goes on once the others are made: `resume_after_put_off`.)
            Some(Waited::StopReading) => self.stop_reading(),
            None => self.after_put_off = None,
        }
    }

    /// M6.1399: makes the edits put off whose files are read now, in order, each as one Edit ▸ Undo; the window looks again
    /// soon while one is still put off.
    ///
    /// M6.1663: an edit acts on what the window showed chosen when it was asked for: what the edits put off are made on is
    /// taken then (the items, the rows chosen with them, `put_off_command`), and they are not made on a pass whose input
    /// acts ([`acts`]), whose keys and clicks were made on what the window showed before them: on the next pass, drawn
    /// with what they made (for [`HELD_AT_MOST`] at most while every pass has such input, a key held down). They were made
    /// at the start of the pass: a Delete pressed while an import's file was read removed what the import chose, which the
    /// window had not shown, and not the asset shown chosen.
    ///
    /// M6.1705: nor while a pointer button is held down in the window, nor on the pass it is let go ([`pointer_held`]),
    /// however long: a drag, which names what it moves by number (a button, a clip), is let go on what the window showed,
    /// and is not made then while an edit put off may number those again (M6.1695). The edits were made in the middle of
    /// the drag, which moved the button after the one dragged when the button before it was deleted then.
    ///
    /// M6.1710: none on a pass that found the first one still waiting for its files. They were made on such a pass
    /// whatever its input was, by [`Self::make_put_off`], which looks at the files again: read in between (the window held
    /// up there, as on a busy computer), the edits were made in the middle of a drag (which then ended without moving the
    /// button: M6.1705), or on a pass with a key.
    pub(crate) fn poll_put_off(&mut self, ctx: &egui::Context) {
        let ready = self.put_off.front().is_some_and(|edit| !edit.waits());
        if !ready {
            self.put_off_held = None;
            self.forget_left_out();
            if !self.put_off.is_empty() {
                ctx.request_repaint_after(LOOK_AGAIN);
            }
            return;
        }
        if pointer_held(ctx) {
            self.put_off_held = None;
            ctx.request_repaint_after(LOOK_AGAIN);
            return;
        }
        if !acts(ctx) {
            self.put_off_held = None;
        } else if self.put_off_held.get_or_insert_with(Instant::now).elapsed() < HELD_AT_MOST {
            ctx.request_repaint();
            return;
        }
        let waiting = self.put_off.iter().find(|edit| !edit.paths.is_empty());
        let said = waiting.map(|edit| reading_words(&edit.paths));
        self.make_put_off(false);
        if !self.put_off.is_empty() {
            ctx.request_repaint_after(LOOK_AGAIN);
        } else if said.is_some_and(|said| said == self.status) {
            // (The file is read, and what was made said nothing.)
            self.status.clear();
        }
    }

    /// M6.1399: makes the edits put off, in order, each as one Edit ▸ Undo: those whose files are read now, or (`wait`: a
    /// command that waits comes after them) all of them, waiting for their files.
    ///
    /// M6.1663: what is chosen follows each of them, as it follows an edit made on a pass of its own (what one took away is
    /// chosen no more): an import, its Undo and its Redo made together left the asset chosen, which they leave unchosen
    /// when made at once (the Undo takes away what the import chose, and the Redo does not choose it).
    ///
    /// M6.1675: after Stop Reading, what it left out comes before them as it would have ([`LeftOut`]).
    pub(crate) fn make_put_off(&mut self, wait: bool) {
        while let Some(mut edit) = self.put_off.pop_front() {
            if !wait && edit.waits() {
                self.put_off.push_front(edit);
                break;
            }
            if let Some(steps) = self.put_off_left.as_mut() {
                for _ in 0..std::mem::take(&mut edit.left_before) {
                    steps.left();
                }
            }
            if !self.made_after_left_out(&mut edit) {
                continue;
            }
            let steps = self.session.steps_made();
            let held = self.hold_numbers();
            self.session.begin_undo_group();
            let again = (edit.then)(self);
            self.session.end_undo_group();
            // M6.1705: what is chosen of a menu follows its items.
            if let Some(held) = held {
                self.follow_numbers(held);
            }
            self.validate_selection();
            let stepped = self.session.steps_made() != steps;
            if let Some(steps) = self.put_off_left.as_mut()
                && !matches!(edit.kind, PutOffKind::Undo | PutOffKind::Redo)
            {
                steps.made(stepped);
            }
            // (One that says nothing it waits for is done with, and so is one that waited.)
            if let Err(paths) = again
                && !paths.is_empty()
                && !wait
            {
                edit.paths = paths;
                self.put_off.push_front(edit);
                break;
            }
        }
        self.forget_left_out();
    }

    /// M6.1675: forgets what Stop Reading left out ([`LeftOut`]) once no edit asked for before it is put off.
    fn forget_left_out(&mut self) {
        if !self.put_off.iter().any(|edit| edit.stopped) {
            self.put_off_left = None;
        }
    }

    /// M6.1675: whether `edit` is made: not an Undo or a Redo asked for before Stop Reading that would take back what it left
    /// out, or make it again ([`LeftOut`]; told once).
    fn made_after_left_out(&mut self, edit: &mut PutOffEdit) -> bool {
        let Some(steps) = self.put_off_left.as_mut() else {
            return true;
        };
        if !std::mem::take(&mut edit.stopped) {
            return true;
        }
        match edit.kind {
            PutOffKind::Undo => steps.undo(self.session.can_undo()),
            PutOffKind::Redo => steps.redo(self.session.can_redo()),
            PutOffKind::Read | PutOffKind::Edit | PutOffKind::Other => true,
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )]

    use crate::i18n::{tl, tlf};
    use crate::timeline_view::{playhead_seconds, ticks_to_seconds};
    use disccraft_engine::STILL_READING;
    use disccraft_project::TimelineId;
    use disccraft_test_support::{LONGEST_WAIT, TempDir};
    use serde_json::{Value, json};
    use std::time::{Duration, Instant};

    /// The ticks of a frame of 29.97 a second.
    const FRAME: i64 = 254_016_000_000 * 1001 / 30_000;

    thread_local! {
        /// M6.1710: what the next looks of this thread at whether an edit put off waits find ([`super::PutOffEdit::waits`]),
        /// whatever its files are.
        pub(super) static LOOKS: std::cell::RefCell<std::collections::VecDeque<bool>> =
            const { std::cell::RefCell::new(std::collections::VecDeque::new()) };
    }

    /// Makes a DVD's program stream of 4 seconds (NTSC MPEG-2 in GOPs of 15, AC-3) at `path`; whether it could (not without
    /// ffmpeg).
    fn program_stream(path: &std::path::Path) -> bool {
        stream_of(path, "dvd")
    }

    /// [`program_stream`]'s video and sound in a stream of the ffmpeg format `format` (M6.1428: `mpegts`, a transport
    /// stream).
    fn stream_of(path: &std::path::Path, format: &str) -> bool {
        let Some(ffmpeg) = disccraft_test_support::ffmpeg() else {
            eprintln!("ffmpeg not found; skipping");
            return false;
        };
        let made = std::process::Command::new(&ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .args(["testsrc2=size=720x480:rate=30000/1001", "-f", "lavfi", "-i"])
            .args(["sine=frequency=440:sample_rate=48000", "-t", "4"])
            .args(["-target", "ntsc-dvd", "-aspect", "4:3", "-bf", "0"])
            .args(["-g", "15", "-sc_threshold", "1000000000"])
            .args(["-f", format])
            .arg(path)
            .status();
        assert!(made.is_ok_and(|status| status.success()));
        true
    }

    /// A window that does not wait for what is read on threads of its own (as the user's), with a timeline of the program
    /// stream at `path`, whose GOPs are being read (held back until the test lets them be: the name has `mark` in it).
    fn window_reading(
        path: &std::path::Path,
        mark: &str,
    ) -> (crate::ui_test::Window, Value, TimelineId) {
        let mut window = crate::ui_test::Window::new();
        for _ in 0..3 {
            let _ = window.pass(Vec::new());
        }
        window.app.wait_reads = false;
        window.app.wait_refresh = false;
        // (Until the test lets them be read; this long at the most, against a hang.)
        disccraft_build::slow_group_reads_for_tests(mark, LONGEST_WAIT);
        let asset = window.run("asset.import", json!({ "path": path }))["asset"].clone();
        // (A pass asks what is being opened, which starts reading its GOPs; M6.668.)
        let _ = window.pass(Vec::new());
        let timeline = window.run("timeline.create", json!({ "asset": asset }))["timeline"].clone();
        let id = TimelineId(timeline.as_u64().unwrap());
        assert!(
            disccraft_build::reading_groups(path),
            "its GOPs are being read"
        );
        (window, asset, id)
    }

    /// M6.1422: an edit of an NTSC DVD's timeline that says a time on it (a poster frame here) while whether its first clip
    /// is film is still to be found is put off: it is looked at on a thread of its own (here as slowly as a long file), the
    /// status bar says the file is being read, and the edit is made once it is known, as one Edit ▸ Undo. The timeline counts
    /// its timecodes in the clip's rate (M6.1415), and the window's thread looked for itself: up to 1.7 seconds for a
    /// 30-minute MPEG-2 transport stream not open yet (just after the project was opened).
    #[test]
    fn an_edit_waits_off_the_windows_thread_for_whether_its_clip_is_film() {
        use disccraft_mpeg2venc::encoder::FrameRate as Rate;
        /// Longer than the window's passes below take on a busy machine; ended by the test.
        const LOOKED_AT_SLOWLY: Duration = Duration::from_secs(30);
        let dir = TempDir::new("ui-put-off-film").unwrap();
        let mark = "Looked at slowly";
        let file = dir.join(format!("{mark}.m2v"));
        let film = crate::title_formats::tests::progressive_720(Rate::Fps23_976, 6);
        std::fs::write(&file, film).unwrap();
        let mut window = crate::ui_test::Window::new();
        window.app.wait_reads = false;
        window.app.wait_refresh = false;
        let project = &mut window.app.session.project;
        let asset = project.add_asset(&file).unwrap();
        let id = project.add_timeline(asset, None).unwrap();
        // Opened (its length known) and its GOPs read, but not looked at for film yet.
        disccraft_transcode::warm(&file);
        let began = Instant::now();
        while disccraft_transcode::warming(&file) {
            assert!(began.elapsed() < LONGEST_WAIT);
            std::thread::sleep(Duration::from_millis(5));
        }
        let _ = disccraft_transcode::groups(&file);
        assert!(!disccraft_build::reading_groups(&file));
        disccraft_transcode::slow_opens_for_tests(mark, LOOKED_AT_SLOWLY);
        let params = json!({ "timeline": id.0, "chapter": 0, "time": FRAME * 2 });
        let answer = {
            let _pass = disccraft_build::NoWait::begin(true);
            window
                .app
                .run_command_for("timeline.setPosterFrame", params)
        };
        assert_eq!(answer, Err(STILL_READING.to_owned()));
        assert!(
            disccraft_transcode::warming(&file),
            "looked at off the window's thread"
        );
        let poster = |window: &crate::ui_test::Window| {
            let timeline = window.app.session.project.timeline(id);
            timeline.and_then(|timeline| timeline.chapters.first()?.poster)
        };
        assert_eq!(poster(&window), None);
        assert!(window.app.session.undo_labels().is_empty());
        assert_eq!(
            window.app.status,
            crate::put_off::reading_words(std::slice::from_ref(&file))
        );
        let _ = window.settle();
        assert_eq!(poster(&window), None, "not while it is looked at");

        disccraft_transcode::slow_opens_for_tests(mark, Duration::ZERO);
        let began = Instant::now();
        while !window.app.put_off.is_empty() {
            assert!(began.elapsed() < LONGEST_WAIT);
            let _ = window.pass(Vec::new());
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(poster(&window).is_some());
        assert_eq!(window.app.session.undo_labels().len(), 1);
        assert_eq!(
            disccraft_build::timecode_rate_of(&window.app.session.project, id),
            disccraft_project::FrameRate::FPS_23_976,
            "film"
        );
    }

    /// M6.1428: a chapter put on a DVD's timeline of an MPEG-2 transport stream, before the stream's index is made, is put
    /// off: the index (for where its GOPs are) is made on a thread of its own (here as slowly as a long file's), the status
    /// bar says the file is being read, and the chapter is put where a window that waits puts it once the index is made, as
    /// one Edit ▸ Undo. The window's thread made it for itself: 1.1 to 1.5 seconds for a 30-minute stream in a release
    /// build, at the first chapter.
    #[test]
    fn a_chapter_waits_off_the_windows_thread_for_a_transport_streams_index() {
        /// Longer than the window's passes below take on a busy machine; ended by the test.
        const INDEXED_SLOWLY: Duration = Duration::from_secs(30);
        let dir = TempDir::new("ui-put-off-ts-index").unwrap();
        let mark = "Indexed slowly";
        let video = dir.join(format!("{mark}.ts"));
        if !stream_of(&video, "mpegts") {
            return;
        }
        let mut window = crate::ui_test::Window::new();
        window.app.wait_reads = false;
        window.app.wait_refresh = false;
        let project = &mut window.app.session.project;
        let asset = project.add_asset(&video).unwrap();
        let id = project.add_timeline(asset, None).unwrap();
        // Opened (its length known), and whether it is film known (an NTSC DVD's timeline counts in its first clip's rate).
        disccraft_transcode::warm(&video);
        let began = Instant::now();
        while disccraft_transcode::warming(&video) {
            assert!(began.elapsed() < LONGEST_WAIT);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!disccraft_transcode::is_film(&video));
        disccraft_transcode::slow_opens_for_tests(mark, INDEXED_SLOWLY);
        let params = json!({ "timeline": id.0, "time": FRAME * 50 });
        let answer = {
            let _pass = disccraft_build::NoWait::begin(true);
            window.app.run_command_for("timeline.addChapter", params)
        };
        assert_eq!(answer, Err(STILL_READING.to_owned()));
        assert!(
            disccraft_transcode::warming(&video),
            "indexed off the window's thread"
        );
        let chapters = |window: &crate::ui_test::Window| {
            let timeline = window.app.session.project.timeline(id);
            timeline.map(|timeline| {
                timeline
                    .chapters
                    .iter()
                    .map(|chapter| chapter.time)
                    .collect::<Vec<_>>()
            })
        };
        let before = chapters(&window);
        assert_eq!(before.as_ref().map(Vec::len), Some(1));
        assert!(window.app.session.undo_labels().is_empty());
        assert_eq!(
            window.app.status,
            crate::put_off::reading_words(std::slice::from_ref(&video))
        );
        let _ = window.settle();
        assert_eq!(chapters(&window), before, "not while it is indexed");

        disccraft_transcode::slow_opens_for_tests(mark, Duration::ZERO);
        let began = Instant::now();
        while !window.app.put_off.is_empty() {
            assert!(began.elapsed() < LONGEST_WAIT);
            let _ = window.pass(Vec::new());
            std::thread::sleep(Duration::from_millis(10));
        }
        let after = chapters(&window).unwrap();
        assert_eq!(after.len(), 2);
        assert_eq!(window.app.session.undo_labels().len(), 1);
        // Where a window that waits puts it, on another timeline of the stream.
        window.app.wait_reads = true;
        let other = window.run("timeline.create", json!({ "asset": asset.0 }))["timeline"].clone();
        let waited = window.run(
            "timeline.addChapter",
            json!({ "timeline": other, "time": FRAME * 50 }),
        );
        assert_eq!(after.last().map(|time| time.0), waited["time"].as_i64());
    }

    /// M6.1788: Timeline ▸ Add Audio Track… of a transport stream not open yet (a recording just imported) is put off while the
    /// stream is opened on a thread of its own (here as slowly as a long recording's), and made once it is open, on the timeline
    /// it was asked for (not the one chosen meanwhile), as one Edit ▸ Undo. The window's thread opened the stream itself, which
    /// reads all of it (and, of a recording whose Dolby Digital is taken out, all of its sound again: 248 MB of a 42 MB file in
    /// `crate::earlier_cache_tests`). One whose opening fails is made then too, and says why, as a window that waits says.
    #[test]
    fn an_audio_track_of_a_stream_still_to_be_opened_waits_for_it() {
        /// Longer than the window's passes below take on a busy machine; ended by the test.
        const OPENED_SLOWLY: Duration = Duration::from_secs(30);
        let dir = TempDir::new("ui-put-off-opened").unwrap();
        let pictures = dir.join("pictures.mpg");
        let mark = "Opened slowly";
        let sound = dir.join(format!("{mark}.ts"));
        let broken = dir.join(format!("{mark} and broken.ts"));
        if !program_stream(&pictures)
            || !stream_of(&sound, "mpegts")
            || !stream_of(&broken, "mpegts")
        {
            return;
        }
        let mut window = crate::ui_test::Window::new();
        window.app.wait_reads = false;
        window.app.wait_refresh = false;
        let project = &mut window.app.session.project;
        let video = project.add_asset(&pictures).unwrap();
        let heard = project.add_asset(&sound).unwrap();
        let asked = project.add_timeline(video, None).unwrap();
        let chosen = project.add_timeline(video, None).unwrap();
        // (The timelines' own file open.)
        let began = Instant::now();
        while !disccraft_build::media_open(&pictures) {
            disccraft_transcode::warm(&pictures);
            assert!(began.elapsed() < LONGEST_WAIT);
            std::thread::sleep(Duration::from_millis(5));
        }
        let tracks = |window: &crate::ui_test::Window, id: TimelineId| {
            let timeline = window.app.session.project.timeline(id);
            timeline.map_or_else(Vec::new, |timeline| {
                timeline
                    .audio
                    .iter()
                    .map(|track| track.asset)
                    .collect::<Vec<_>>()
            })
        };
        let add = |window: &mut crate::ui_test::Window, asset: disccraft_project::AssetId| {
            let _pass = disccraft_build::NoWait::begin(true);
            let params = json!({ "timeline": asked.0, "asset": asset.0 });
            window.app.run_command_for("timeline.addAudioTrack", params)
        };
        let made = |window: &mut crate::ui_test::Window| {
            let began = Instant::now();
            while !window.app.put_off.is_empty() {
                assert!(began.elapsed() < LONGEST_WAIT);
                let _ = window.pass(Vec::new());
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        disccraft_transcode::slow_opens_for_tests(mark, OPENED_SLOWLY);
        window.app.select(crate::app::Selection::Timeline(asked));
        assert_eq!(add(&mut window, heard), Err(STILL_READING.to_owned()));
        assert!(
            disccraft_transcode::warming(&sound) && !disccraft_build::media_open(&sound),
            "opened off the window's thread"
        );
        assert_eq!(
            window.app.status,
            crate::put_off::reading_words(std::slice::from_ref(&sound))
        );
        assert!(window.app.session.undo_labels().is_empty());
        // Another timeline chosen meanwhile.
        window.app.select(crate::app::Selection::Timeline(chosen));
        let _ = window.settle();
        assert_eq!(tracks(&window, asked), Vec::new(), "not while it is opened");
        disccraft_transcode::slow_opens_for_tests(mark, Duration::ZERO);
        made(&mut window);
        assert_eq!(
            (tracks(&window, asked), tracks(&window, chosen)),
            (vec![heard], Vec::new())
        );
        assert_eq!(window.app.session.undo_labels().len(), 1);

        // One whose opening fails: broken meanwhile (the packets of a transport stream with nothing in them). (Imported now:
        // the window's passes open what is imported.)
        disccraft_transcode::slow_opens_for_tests(mark, OPENED_SLOWLY);
        let failing = (window.app.session.project.add_asset(&broken)).unwrap();
        assert_eq!(add(&mut window, failing), Err(STILL_READING.to_owned()));
        let size = usize::try_from(std::fs::metadata(&broken).unwrap().len()).unwrap();
        let mut nothing = vec![0_u8; size];
        for packet in nothing.chunks_mut(188) {
            packet[0] = 0x47;
        }
        std::fs::write(&broken, nothing).unwrap();
        disccraft_transcode::slow_opens_for_tests(mark, Duration::ZERO);
        made(&mut window);
        let said = window.app.status.clone();
        assert_eq!(tracks(&window, asked), vec![heard]);
        assert_eq!(window.app.session.undo_labels().len(), 1);
        window.app.wait_reads = true;
        let params = json!({ "timeline": asked.0, "asset": failing.0 });
        let waited = window.app.run_command_for("timeline.addAudioTrack", params);
        let error = waited.unwrap_err();
        // (Or, by the pass after it, that the file cannot be read: which comes last is as it happens.)
        let name = &window.app.session.project.assets[&failing].name;
        let unreadable = tlf!(
            "Files that cannot be read: {count} ({name} first). They are damaged, or of a kind DiscCraft does not know.",
            count = 1,
            name = name
        );
        assert!(
            [crate::undecoded::error_words(&error), unreadable].contains(&said),
            "{said}: {error}"
        );
    }

    /// M6.1763: Add Chapter Point asked for while the GOPs are read, and not made once they are, as it would be less than 0.4
    /// seconds from another chapter point, says nothing in the status bar, as when they are read (docs/encore-behavior.md
    /// 9.163): it said the engine's English, "timeline.addChapter: there is already a chapter less than …".
    #[test]
    fn a_chapter_put_off_and_too_near_another_says_nothing() {
        let dir = TempDir::new("put-off-near").unwrap();
        let video = dir.join("Put off near.mpg");
        if !program_stream(&video) {
            return;
        }
        let (mut window, _, id) = window_reading(&video, "Put off near");
        let steps = window.app.session.undo_labels().len();
        {
            let _no_wait = disccraft_build::NoWait::begin(true);
            // (GOPs of 15 frames: to 30, to 45, and to neither.)
            for frame in [37, 38, 39] {
                assert_eq!(window.app.add_chapter_at(id, frame * FRAME), None);
            }
        }
        assert_eq!(window.app.put_off.len(), 3);
        disccraft_build::slow_group_reads_for_tests("Put off near", Duration::ZERO);
        let started = Instant::now();
        while !window.app.put_off.is_empty() {
            assert!(started.elapsed() < LONGEST_WAIT, "never made");
            let _ = window.pass(Vec::new());
            std::thread::sleep(Duration::from_millis(5));
        }
        let made = window.app.session.project.timeline(id).unwrap();
        let frames: Vec<i64> = (made.chapters.iter())
            .map(|chapter| (chapter.time.0 + FRAME / 2) / FRAME)
            .collect();
        assert_eq!(frames, [0, 30, 45]);
        assert_eq!(window.app.session.undo_labels().len(), steps + 2);
        assert!(
            !window.app.status.contains("chapter less than"),
            "{}",
            window.app.status
        );
    }

    /// An edit of a clip of a program stream whose GOPs are being read (held back until the test lets them be read) is put
    /// off while the window goes on: the project and its undo steps stay as they were, and an edit asked for after it waits
    /// in line, as does a save (M6.1413). Once they are read, the two are made in that order, each one Edit ▸ Undo, the
    /// chapter where a window that waits puts it, and then the project with them is saved; the Monitor's GOP step, put off
    /// too, goes to the GOP once they are read.
    #[test]
    fn an_edit_made_while_the_gops_are_read_is_made_once_they_are() {
        let dir = TempDir::new("put-off-window").unwrap();
        let video = dir.join("Put off window.mpg");
        if !program_stream(&video) {
            return;
        }
        let (mut window, asset, id) = window_reading(&video, "Put off window");
        let steps = window.app.session.undo_labels().len();
        let saved = dir.join("meanwhile.dcproj");
        put_off_while_read(&mut window, &saved, id);

        // Once they are read: made in order, each one Edit ▸ Undo.
        disccraft_build::slow_group_reads_for_tests("Put off window", Duration::ZERO);
        let started = Instant::now();
        while !window.app.put_off.is_empty() {
            assert!(started.elapsed() < LONGEST_WAIT, "never made");
            let _ = window.pass(Vec::new());
            std::thread::sleep(Duration::from_millis(5));
        }
        let reading = tlf!("Reading {name}…", name = "Put off window.mpg");
        assert_ne!(window.app.status, reading, "the status bar says it no more");
        let made = window.app.session.project.timeline(id).cloned().unwrap();
        assert_eq!(made.name, "Main");
        assert_eq!(made.chapters.len(), 2);
        let label = |id: &str| disccraft_engine::find_command(id).unwrap().label;
        assert_eq!(
            window.app.session.undo_labels()[steps..],
            [label("timeline.addChapter"), label("project.rename")]
        );
        // M6.1663: the save meanwhile was made at once, without them: the file has neither, and the project has unsaved
        // changes since they were made.
        let read = disccraft_project::load(&saved).unwrap();
        let timeline = read.timeline(id).unwrap();
        assert_ne!(timeline.name, "Main");
        assert_eq!(timeline.chapters.len(), 1);
        assert!(window.app.session.dirty);
        made_where_a_window_that_waits_makes_them(&mut window, &asset, id);
        // One Edit ▸ Undo each (after the two of the second timeline).
        let undo = |window: &mut crate::ui_test::Window| {
            let _ = window.run("edit.undo", json!({}));
            let undone = window.app.session.project.timeline(id).cloned().unwrap();
            (undone.name == "Main", undone.chapters.len())
        };
        let _ = undo(&mut window);
        assert_eq!(undo(&mut window), (true, 2), "the second timeline's");
        assert_eq!(undo(&mut window), (false, 2), "the rename alone");
        assert_eq!(undo(&mut window), (false, 1), "then the chapter");
    }

    /// Asks the window of timeline `id` (its GOPs being read) for a chapter at frame 37, a rename, a save as `saved` (File ▸
    /// Save As…) and the Monitor's step to the next GOP from frame 37: none is made meanwhile, and the window goes on. M6.1663:
    /// the save is made at once, without them.
    fn put_off_while_read(
        window: &mut crate::ui_test::Window,
        saved: &std::path::Path,
        id: TimelineId,
    ) {
        let before = window.app.session.project.clone();
        let steps = window.app.session.undo_labels().len();
        let chapter = json!({ "timeline": id.0, "time": 37 * FRAME });
        let rename = json!({ "kind": "timeline", "id": id.0, "name": "Main" });
        // Asked for from the window's menus: put off, the file named in the status bar.
        let reading = tlf!("Reading {name}…", name = "Put off window.mpg");
        let said = {
            let _no_wait = disccraft_build::NoWait::begin(true);
            window.app.run_command_for("timeline.addChapter", chapter)
        };
        assert_eq!(said, Err(STILL_READING.to_owned()));
        assert_eq!(window.app.status, reading);
        // An edit after it waits in line, though it needs nothing of the file.
        let said = {
            let _no_wait = disccraft_build::NoWait::begin(true);
            window.app.run_command_for("project.rename", rename)
        };
        assert_eq!(said, Err(STILL_READING.to_owned()));
        // M6.1663: a save meanwhile is made at once, without them (the status bar says so). It waited in line behind them
        // (M6.1413).
        let ctx = window.ctx.clone();
        window.app.save_project_to(&ctx, saved, true, None);
        assert!(saved.exists());
        let saving = tlf!(
            "Saved: {path} (without the edits waiting for {name}: they are made once it is read)",
            path = saved.display(),
            name = "Put off window.mpg"
        );
        assert_eq!(window.app.status, saving);
        assert!(!window.app.session.dirty);
        // Alt + Step Forward: the playhead stays until they are read, and the status bar says why.
        let from = ticks_to_seconds(37 * FRAME);
        let stayed = {
            let _no_wait = disccraft_build::NoWait::begin(true);
            window.app.gop_step(&ctx, id, from, true)
        };
        assert_eq!(stayed, Some(from));
        assert_eq!(window.app.status, reading);
        crate::timeline_view::set_playhead_seconds(&ctx, id, from);
        // The window goes on while they are read.
        for _ in 0..5 {
            let _ = window.pass(Vec::new());
        }
        assert!(window.app.session.project.timeline(id) == before.timeline(id));
        assert_eq!(window.app.session.undo_labels().len(), steps);
        assert_eq!(window.app.put_off.len(), 3);
        assert_eq!(window.app.status, reading);
    }

    /// The chapter of timeline `id` made once its GOPs were read is where a window that waits puts one at frame 37 (on a
    /// second timeline of `asset`), on a GOP start, and the playhead where a waiting step from there goes.
    fn made_where_a_window_that_waits_makes_them(
        window: &mut crate::ui_test::Window,
        asset: &Value,
        id: TimelineId,
    ) {
        let made = window.app.session.project.timeline(id).cloned().unwrap();
        window.app.wait_reads = true;
        let other = window.run("timeline.create", json!({ "asset": asset }))["timeline"].clone();
        let at = |value: &Value| value["time"].as_i64();
        let waited = window.run(
            "timeline.addChapter",
            json!({ "timeline": other, "time": 37 * FRAME }),
        );
        assert_eq!(Some(made.chapters[1].time.0), at(&waited));
        assert_ne!(made.chapters[1].time.0, 37 * FRAME, "on a GOP start");
        let step = json!({ "timeline": other, "time": 37 * FRAME, "forward": true });
        let stepped = at(&window.run("timeline.stepGop", step)).unwrap();
        assert!(stepped > 37 * FRAME, "{stepped}");
        let ctx = window.ctx.clone();
        assert!((playhead_seconds(&ctx, id) - ticks_to_seconds(stepped)).abs() < 1e-6);
    }

    /// An edit the control channel sends (it waits for what is read, as the tools do) while one is put off: the one put off
    /// is made first, once the GOPs are read, then it; it comes back only then, each one Edit ▸ Undo.
    #[test]
    fn a_tools_edit_after_one_put_off_waits_and_comes_after_it() {
        let dir = TempDir::new("put-off-tool").unwrap();
        let video = dir.join("Put off tool.mpg");
        if !program_stream(&video) {
            return;
        }
        let (mut window, _, id) = window_reading(&video, "Put off tool");
        let steps = window.app.session.undo_labels().len();
        let chapter = json!({ "timeline": id.0, "time": 37 * FRAME });
        let said = {
            let _no_wait = disccraft_build::NoWait::begin(true);
            window.app.run_command_for("timeline.addChapter", chapter)
        };
        assert_eq!(said, Err(STILL_READING.to_owned()));
        // (Let go on a thread of its own: before the command asks or after, it waits for them.)
        let let_go = std::thread::spawn(|| {
            disccraft_build::slow_group_reads_for_tests("Put off tool", Duration::ZERO);
        });
        let renamed = {
            let _wait = disccraft_build::NoWait::begin(false);
            window.app.run_command_for(
                "project.rename",
                json!({ "kind": "timeline", "id": id.0, "name": "Main" }),
            )
        };
        let_go.join().unwrap();
        assert!(renamed.is_ok(), "{renamed:?}");
        assert!(window.app.put_off.is_empty());
        let made = window.app.session.project.timeline(id).cloned().unwrap();
        assert_eq!((made.name.as_str(), made.chapters.len()), ("Main", 2));
        let label = |id: &str| disccraft_engine::find_command(id).unwrap().label;
        assert_eq!(
            window.app.session.undo_labels()[steps..],
            [label("timeline.addChapter"), label("project.rename")]
        );
    }

    /// M6.1689: an In point typed in the Subtitle Clip sheet for clips of two tracks while an edit before it waits (a chapter
    /// of a timeline whose GOPs are read) moves the clips of both once it is made, past the others, in one Edit ▸ Undo, and
    /// they are chosen where they are then. Each track's was an undo step of its own, and the places the clips had had
    /// stayed chosen, which other subtitles had then.
    #[test]
    fn a_time_typed_for_subtitle_clips_of_two_tracks_while_an_edit_waits_is_one_step() {
        use crate::clip_sheets::CueRow;
        use crate::timeline_view::ClipPick;
        let dir = TempDir::new("put-off-cues").unwrap();
        let video = dir.join("Put off cues.mpg");
        if !program_stream(&video) {
            return;
        }
        let (mut window, _, id) = window_reading(&video, "Put off cues");
        let words = "1\n00:00:01,000 --> 00:00:02,500\nHello\n\n2\n00:00:03,000 --> 00:00:05,000\nAgain\n\n\
                     3\n00:00:06,000 --> 00:00:08,000\nThird\n";
        for name in ["en.srt", "fr.srt"] {
            let srt = dir.join(name);
            std::fs::write(&srt, words).unwrap();
            let asset = window.run("asset.import", json!({ "path": srt }))["asset"].clone();
            let _ = window.run(
                "timeline.addSubtitleTrack",
                json!({ "timeline": id.0, "asset": asset }),
            );
        }
        let shown = |window: &mut crate::ui_test::Window| -> Vec<Vec<(String, i64)>> {
            (0..2)
                .map(|track| {
                    (window.app.track_cues(id, track).iter())
                        .map(|cue| (cue.text.clone(), (cue.start * 1000.0).round() as i64))
                        .collect()
                })
                .collect()
        };
        let three = shown(&mut window);
        let hello = vec![ClipPick::Cue(0, 0), ClipPick::Cue(1, 0)];
        window.app.choose_clips(id, hello.clone());
        let steps = window.app.session.undo_labels().len();
        chapter_put_off(&mut window, id);
        let clips = window.app.chosen_cues(id, &[(0, 0), (1, 0)]);
        {
            let _no_wait = disccraft_build::NoWait::begin(true);
            window
                .app
                .type_cue_time(id, &clips, CueRow::In, "00;00;09;00");
        }
        // Not made meanwhile: what was shown stays chosen.
        for _ in 0..3 {
            let _ = window.pass(Vec::new());
        }
        assert_eq!(shown(&mut window), three);
        assert_eq!(window.app.chosen_clips(id), hello);
        // Once they are read.
        disccraft_build::slow_group_reads_for_tests("Put off cues", Duration::ZERO);
        until_made(&mut window);
        let moved = vec![
            ("Again".to_owned(), 3000),
            ("Third".to_owned(), 6000),
            ("Hello".to_owned(), 9009),
        ];
        let label = |id: &str| disccraft_engine::find_command(id).unwrap().label;
        let made = (
            shown(&mut window),
            window.app.session.undo_labels()[steps..].to_vec(),
            window.app.chosen_clips(id),
        );
        assert_eq!(
            made,
            (
                vec![moved.clone(), moved],
                vec![label("timeline.addChapter"), label("subtitle.placeCues")],
                vec![ClipPick::Cue(0, 2), ClipPick::Cue(1, 2)],
            )
        );
        // One Undo takes both back.
        let _ = window.run("edit.undo", json!({}));
        assert_eq!(shown(&mut window), three);
    }

    /// M6.1693: two times typed one after the other in the Subtitle Clip sheet of a clip, while an edit before them waits (a
    /// chapter of a timeline whose GOPs are read): the second moves the clip the first moved, from where it is then, and no
    /// other, and it stays chosen. The second was worked out where the clip had been when it was typed (the window showed it
    /// there), for the subtitle's number then, which another subtitle had once the first went past it: that one went to
    /// where the clip had been, and the first stayed.
    #[test]
    fn two_times_typed_for_a_subtitle_clip_while_an_edit_waits_move_that_clip() {
        use crate::clip_sheets::CueRow;
        use crate::timeline_view::ClipPick;
        // In past the others, then its Duration; In past the others, then In back to the start.
        let cases = [
            (
                CueRow::Duration,
                "00;00;01;00",
                [
                    ("Again", 3000, 5000),
                    ("Third", 6000, 8000),
                    ("Hello", 9009, 10010),
                ],
                ClipPick::Cue(0, 2),
            ),
            (
                CueRow::In,
                "00;00;00;00",
                [
                    ("Hello", 0, 1500),
                    ("Again", 3000, 5000),
                    ("Third", 6000, 8000),
                ],
                ClipPick::Cue(0, 0),
            ),
        ];
        let dir = TempDir::new("put-off-twice").unwrap();
        for (case, (row, time, wanted, chosen)) in cases.into_iter().enumerate() {
            let mark = format!("Put off twice {case}");
            let video = dir.join(format!("{mark}.mpg"));
            if !program_stream(&video) {
                return;
            }
            let (mut window, _, id) = window_reading(&video, &mark);
            let srt = dir.join(format!("{case}.srt"));
            std::fs::write(
                &srt,
                "1\n00:00:01,000 --> 00:00:02,500\nHello\n\n2\n00:00:03,000 --> 00:00:05,000\nAgain\n\n\
                 3\n00:00:06,000 --> 00:00:08,000\nThird\n",
            )
            .unwrap();
            let asset = window.run("asset.import", json!({ "path": srt }))["asset"].clone();
            let _ = window.run(
                "timeline.addSubtitleTrack",
                json!({ "timeline": id.0, "asset": asset }),
            );
            let shown = |window: &mut crate::ui_test::Window| -> Vec<(String, i64, i64)> {
                (window.app.track_cues(id, 0).iter())
                    .map(|cue| {
                        let ms = |seconds: f64| (seconds * 1000.0).round() as i64;
                        (cue.text.clone(), ms(cue.start), ms(cue.end))
                    })
                    .collect()
            };
            let three = shown(&mut window);
            window.app.choose_clips(id, vec![ClipPick::Cue(0, 0)]);
            let steps = window.app.session.undo_labels().len();
            chapter_put_off(&mut window, id);
            for (row, time) in [(CueRow::In, "00;00;09;00"), (row, time)] {
                // (The sheet of what the window shows meanwhile: the clip where it was.)
                let clips = window.app.chosen_cues(id, &[(0, 0)]);
                let _no_wait = disccraft_build::NoWait::begin(true);
                window.app.type_cue_time(id, &clips, row, time);
            }
            for _ in 0..3 {
                let _ = window.pass(Vec::new());
            }
            assert_eq!(shown(&mut window), three);
            disccraft_build::slow_group_reads_for_tests(&mark, Duration::ZERO);
            until_made(&mut window);
            let label = |id: &str| disccraft_engine::find_command(id).unwrap().label;
            let wanted: Vec<(String, i64, i64)> = (wanted.iter())
                .map(|(text, start, end)| ((*text).to_owned(), *start, *end))
                .collect();
            assert_eq!(
                (
                    shown(&mut window),
                    window.app.session.undo_labels()[steps..].to_vec(),
                    window.app.chosen_clips(id),
                ),
                (
                    wanted,
                    vec![
                        label("timeline.addChapter"),
                        label("subtitle.placeCues"),
                        label("subtitle.placeCues"),
                    ],
                    vec![chosen],
                ),
                "case {case}"
            );
        }
    }

    /// M6.1695: a time typed in the Subtitle Clip sheet while a subtitle of its track is deleted behind an edit that waits
    /// (a chapter of a timeline whose GOPs are read) is not made, nor put in line (the status bar says what waits): the
    /// deletion numbers the subtitles again. Once they are read the subtitle is deleted, and the others stay.
    #[test]
    fn a_time_typed_after_a_subtitle_deleted_while_an_edit_waits_is_not_made() {
        use crate::clip_sheets::CueRow;
        use crate::timeline_view::ClipPick;
        let dir = TempDir::new("put-off-typed-deleted").unwrap();
        let mark = "Put off typed deleted";
        let video = dir.join(format!("{mark}.mpg"));
        if !program_stream(&video) {
            return;
        }
        let (mut window, _, id) = window_reading(&video, mark);
        let srt = dir.join("words.srt");
        std::fs::write(
            &srt,
            "1\n00:00:01,000 --> 00:00:02,500\nHello\n\n2\n00:00:03,000 --> 00:00:05,000\nAgain\n",
        )
        .unwrap();
        let asset = window.run("asset.import", json!({ "path": srt }))["asset"].clone();
        let _ = window.run(
            "timeline.addSubtitleTrack",
            json!({ "timeline": id.0, "asset": asset }),
        );
        window.app.choose_clips(id, vec![ClipPick::Cue(0, 1)]);
        chapter_put_off(&mut window, id);
        let removed = json!({ "asset": asset, "cue": 0, "timeline": id.0, "track": 0 });
        let said = asked(&mut window, "subtitle.removeCue", removed);
        assert_eq!(said, Err(STILL_READING.to_owned()));
        let clips = window.app.chosen_cues(id, &[(0, 1)]);
        {
            let _no_wait = disccraft_build::NoWait::begin(true);
            window
                .app
                .type_cue_time(id, &clips, CueRow::Duration, "00;00;01;00");
        }
        let words = tlf!(
            "Waiting for {name}: do it again once the edits before it are made.",
            name = format!("{mark}.mpg")
        );
        assert_eq!(
            (window.app.status.clone(), window.app.put_off.len()),
            (words, 2)
        );
        disccraft_build::slow_group_reads_for_tests(mark, Duration::ZERO);
        until_made(&mut window);
        let shown: Vec<(String, i64, i64)> = (window.app.track_cues(id, 0).iter())
            .map(|cue| {
                let ms = |seconds: f64| (seconds * 1000.0).round() as i64;
                (cue.text.clone(), ms(cue.start), ms(cue.end))
            })
            .collect();
        assert_eq!(shown, vec![("Again".to_owned(), 3000, 5000)]);
    }

    /// Puts off a chapter at frame 37 of timeline `id` (its GOPs being read), as the window's menus ask it.
    fn chapter_put_off(window: &mut crate::ui_test::Window, id: TimelineId) {
        let said = {
            let _no_wait = disccraft_build::NoWait::begin(true);
            window.app.run_command_for(
                "timeline.addChapter",
                json!({ "timeline": id.0, "time": 37 * FRAME }),
            )
        };
        assert_eq!(said, Err(STILL_READING.to_owned()));
    }

    /// Passes of the window until what waits for the edits put off has been made (this long at the most).
    fn until_made(window: &mut crate::ui_test::Window) {
        let started = Instant::now();
        while !window.app.put_off.is_empty() || window.app.after_put_off.is_some() {
            assert!(started.elapsed() < LONGEST_WAIT, "never made");
            let _ = window.pass(Vec::new());
            std::thread::sleep(Duration::from_millis(5));
        }
        let _ = window.settle();
    }

    /// M6.1413: closing the project, DiscCraft (the window's ×) or making a new one while an edit is put off waits for it:
    /// the dialog says which file is read and that the edits go first, and its Cancel gives up waiting (the project stays,
    /// and the edit is still made). Once it is read, the edit is made and the question about unsaved changes comes, as it
    /// would have at once: nothing is lost unasked.
    #[test]
    fn what_ends_the_project_waits_for_an_edit_put_off() {
        use crate::confirm::PendingAction;
        use crate::put_off::AfterPutOff;
        use craft_ui::shell::embed::CloseDecision;
        let dir = TempDir::new("put-off-close").unwrap();
        let video = dir.join("Put off close.mpg");
        if !program_stream(&video) {
            return;
        }
        let (mut window, _, id) = window_reading(&video, "Put off close");
        chapter_put_off(&mut window, id);
        let ctx = window.ctx.clone();
        let first = tl!("The edits made while it is read are made first, then DiscCraft goes on.");
        let reading = tlf!("Reading {name}…", name = "Put off close.mpg");

        // Close Project: it waits, and Cancel keeps the project.
        window.app.confirm_or_run(&ctx, PendingAction::CloseProject);
        assert_eq!(
            window.app.after_put_off,
            Some(AfterPutOff::Action(PendingAction::CloseProject))
        );
        let _ = window.settle();
        assert!(
            window.shows(first) && window.shows(&reading),
            "{:?}",
            window.shown
        );
        let _ = window.click(tl!("Cancel"));
        assert!(window.app.after_put_off.is_none());
        assert!(window.app.session.project.timeline(id).is_some());
        assert_eq!(window.app.put_off.len(), 1, "still made once it is read");

        // The window's ×: held while it waits.
        assert_eq!(window.app.close_decision(), CloseDecision::Hold);
        assert_eq!(
            window.app.after_put_off,
            Some(AfterPutOff::Action(PendingAction::Exit))
        );
        let _ = window.settle();
        let _ = window.click(tl!("Cancel"));

        // A new project: made once the edit is, after the question about it.
        let form = crate::new_project::NewProjectForm::default();
        window
            .app
            .confirm_or_run(&ctx, PendingAction::NewProject(Box::new(form)));
        assert!(window.app.after_put_off.is_some());
        disccraft_build::slow_group_reads_for_tests("Put off close", Duration::ZERO);
        until_made(&mut window);
        let made = window.app.session.project.timeline(id).cloned().unwrap();
        assert_eq!(made.chapters.len(), 2, "the edit was made first");
        let question = tlf!("Save changes to {name}?", name = tl!("Untitled"));
        assert!(window.shows(&question), "{:?}", window.shown);
        let _ = window.click(tl!("No"));
        assert!(
            window.app.session.project.timelines.is_empty(),
            "then the new project"
        );
    }

    /// M6.1660: DiscCraft can be closed while an import waits for a drive that does not answer (its readings never end): the
    /// window's × only waited, and the dialog's Cancel kept DiscCraft open. Exit leaves out the edits not made yet, and asks
    /// about what was made as any Exit does.
    #[test]
    fn disccraft_closes_while_an_import_waits_for_a_drive_that_does_not_answer() {
        use craft_ui::shell::embed::CloseDecision;
        let mark = "drive-does-not-answer";
        let dir = TempDir::new(mark).unwrap();
        let path = dir.join(format!("{mark}.m2v"));
        crate::evening_tests::video(&path, 5);
        let mut window = crate::ui_test::Window::new();
        window.app.language = crate::i18n::Language::En;
        window.app.new_project();
        window.app.wait_reads = false;
        // (In English from here on.)
        let _ = window.settle();
        let never = Duration::from_secs(60 * 60);
        disccraft_transcode::troubled_reads_for_tests(mark, never, Some(u64::MAX));
        {
            let _pass = disccraft_build::NoWait::begin(true);
            window
                .app
                .import_dropped(std::slice::from_ref(&path), Vec::new());
        }
        let reading = tlf!("Reading {name}…", name = format!("{mark}.m2v"));
        let waits = (window.app.put_off.len(), window.app.status.clone());
        // Close Project waits as before: Cancel keeps the project (the edit waits on).
        let (ctx, exit) = (
            window.ctx.clone(),
            tl!("Exit leaves out the edits not made yet."),
        );
        window
            .app
            .confirm_or_run(&ctx, crate::confirm::PendingAction::CloseProject);
        let _ = window.settle();
        let first = tl!("The edits made while it is read are made first, then DiscCraft goes on.");
        let project_waits = window.shows(first) && !window.shows(exit);
        let _ = window.click(tl!("Cancel"));
        let decided = window.app.close_decision();
        let _ = window.settle();
        let says = window.shows(exit);
        let _ = window.click(tl!("Exit"));
        let closes = window.app.close_decision();
        let imported = window.app.session.project.assets.len();
        disccraft_transcode::troubled_reads_for_tests(mark, Duration::ZERO, None);
        // (Its reading goes on to its end before its folder goes.)
        let began = Instant::now();
        while disccraft_transcode::warming(&path) {
            assert!(began.elapsed() < LONGEST_WAIT);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(waits, (1, reading), "put off, and said so");
        assert!(project_waits, "Close Project: {:?}", window.shown);
        assert_eq!(decided, CloseDecision::Hold);
        assert!(says, "{:?}", window.shown);
        assert_eq!((closes, imported), (CloseDecision::Close, 0));
    }

    /// M6.1660: files imported one after the other while the first is still asked ahead are imported in that order, each as
    /// one Edit ▸ Undo, and closing the project meanwhile waits for them and then asks about them, as at once.
    #[test]
    fn imports_put_off_are_made_in_order_each_one_undo() {
        let mark = "imports-in-a-row";
        let dir = TempDir::new(mark).unwrap();
        let paths = ["a", "b"].map(|name| dir.join(format!("{mark}-{name}.m2v")));
        for path in &paths {
            crate::evening_tests::video(path, 5);
        }
        let mut window = crate::ui_test::Window::new();
        window.app.language = crate::i18n::Language::En;
        window.app.new_project();
        window.app.wait_reads = false;
        let _ = window.settle();
        // (Each reading a while: longer than the window waits for them.)
        disccraft_transcode::troubled_reads_for_tests(
            mark,
            Duration::from_millis(50),
            Some(u64::MAX),
        );
        for path in &paths {
            let _pass = disccraft_build::NoWait::begin(true);
            window
                .app
                .import_dropped(std::slice::from_ref(path), Vec::new());
        }
        let put_off = window.app.put_off.len();
        let ctx = window.ctx.clone();
        window
            .app
            .confirm_or_run(&ctx, crate::confirm::PendingAction::CloseProject);
        until_made(&mut window);
        disccraft_transcode::troubled_reads_for_tests(mark, Duration::ZERO, None);
        let question = tlf!("Save changes to {name}?", name = tl!("Untitled"));
        let asked = window.shows(&question);
        let _ = window.click(tl!("Cancel"));
        let names = |window: &crate::ui_test::Window| -> Vec<String> {
            let assets = window.app.session.project.assets.values();
            assets.map(|asset| asset.name.clone()).collect()
        };
        let imported = names(&window);
        let _ = window.run("edit.undo", json!({}));
        let undone = names(&window);
        let _ = window.run("edit.undo", json!({}));
        assert_eq!(put_off, 2);
        assert!(asked, "{:?}", window.shown);
        assert_eq!(imported, [format!("{mark}-a"), format!("{mark}-b")]);
        assert_eq!(undone, [format!("{mark}-a")]);
        assert!(names(&window).is_empty());
    }

    /// M6.1413: the Build button while an edit is put off waits for it (the dialog says so); once it is read the edit is made
    /// and the project with it is checked (here a file is offline, so no build begins). A save the control channel asks for
    /// meanwhile waits for it, as the tools wait for what is read, and saves the project with it.
    #[test]
    fn a_build_and_a_tools_save_wait_for_an_edit_put_off() {
        use crate::put_off::AfterPutOff;
        let dir = TempDir::new("put-off-build").unwrap();
        let video = dir.join("Put off build.mpg");
        if !program_stream(&video) {
            return;
        }
        let (mut window, _, id) = window_reading(&video, "Put off build");
        // (A file offline: the check stops the build, so none is made.)
        let project = &mut window.app.session.project;
        let gone = project
            .add_asset(std::path::Path::new("nowhere/gone.m2v"))
            .unwrap();
        let _ = project.add_timeline(gone, None).unwrap();
        chapter_put_off(&mut window, id);
        window.app.request_build();
        let _ = window.settle();
        assert_eq!(window.app.after_put_off, Some(AfterPutOff::Build));
        let first = tl!("The edits made while it is read are made first, then DiscCraft goes on.");
        assert!(window.shows(first), "{:?}", window.shown);
        assert!(window.app.build_prompt.is_none(), "not checked yet");

        // The tool's save: the edit first (once read), then the save.
        let saved = dir.join("Saved by a tool.dcproj");
        let let_go = std::thread::spawn(|| {
            disccraft_build::slow_group_reads_for_tests("Put off build", Duration::ZERO);
        });
        let answer = {
            let _wait = disccraft_build::NoWait::begin(false);
            window.app.control_command(&json!({
                "command": "file.saveAs",
                "params": { "path": &saved, "moveCache": false },
            }))
        };
        let_go.join().unwrap();
        assert!(answer.is_ok(), "{answer:?}");
        let read = disccraft_project::load(&saved).unwrap();
        assert_eq!(read.timeline(id).unwrap().chapters.len(), 2);

        // The build goes on: the check of the project with the chapter.
        until_made(&mut window);
        assert!(window.app.build_prompt.is_some(), "checked");
        assert!(!window.app.build_job.is_running());
        let made = window.app.session.project.timeline(id).cloned().unwrap();
        assert_eq!(made.chapters.len(), 2);
    }

    /// M6.1653: the edits of a timeline of a file that does not open as media (its reading failed on the way as it was
    /// opened: a network drive that was going) do not read it again on the window's thread: they read its head there (8
    /// times for a chapter and a trim), to be told again that it does not open (whether it is Matroska), each
    /// reading seconds on such a drive. (What the first edit asks of it for the first time is read once.)
    #[test]
    fn an_edit_does_not_read_again_on_the_windows_thread_a_file_that_does_not_open() {
        let dir = TempDir::new("ui-put-off-unopened").unwrap();
        let mark = "Not opened";
        let video = dir.join(format!("{mark}.mpg"));
        if !program_stream(&video) {
            return;
        }
        // Its readings fail from a third of it on while it is imported and opened (its head is read).
        let third = std::fs::metadata(&video).unwrap().len() / 3;
        disccraft_transcode::troubled_reads_for_tests(mark, Duration::ZERO, Some(third));
        let mut window = crate::ui_test::Window::new();
        window.app.wait_reads = false;
        window.app.wait_refresh = false;
        let run = |window: &mut crate::ui_test::Window, id: &str, params: Value| {
            let _pass = disccraft_build::NoWait::begin(true);
            window.app.run_command_for(id, params)
        };
        let asset =
            run(&mut window, "asset.import", json!({ "path": video })).unwrap()["asset"].clone();
        // (A pass asks what is being opened, which opens it; M6.668.)
        let _ = window.pass(Vec::new());
        let began = Instant::now();
        while disccraft_transcode::warming(&video) {
            assert!(began.elapsed() < LONGEST_WAIT);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(
            disccraft_transcode::media_open(&video)
                && disccraft_transcode::probe_video(&video).is_err()
        );
        let timeline =
            run(&mut window, "timeline.create", json!({ "asset": asset })).unwrap()["timeline"]
                .clone();
        let edits = |window: &mut crate::ui_test::Window, k: i64| {
            let _ = run(
                window,
                "timeline.addChapter",
                json!({ "timeline": timeline, "time": FRAME * 15 * k }),
            );
            let params = json!({ "timeline": timeline, "clip": 0, "edge": "end", "time": FRAME * (100 - k) });
            let _ = run(window, "timeline.trimVideo", params);
            until_made(window);
        };
        edits(&mut window, 1);
        let read = disccraft_transcode::troubled_reads_here_for_tests();
        for k in 2..5 {
            edits(&mut window, k);
        }
        let read = disccraft_transcode::troubled_reads_here_for_tests() - read;
        disccraft_transcode::troubled_reads_for_tests(mark, Duration::ZERO, None);
        assert_eq!(read, 0, "readings on the window's thread");
    }

    /// M6.1663: a window (in English, a new project) that does not wait for what is read, and `count` videos of five seconds
    /// named after `mark` whose readings do not end until the test lets them ([`drive_answers`]): a drive that does not answer.
    fn window_of_a_drive_that_does_not_answer(
        mark: &str,
        count: usize,
    ) -> (crate::ui_test::Window, Vec<std::path::PathBuf>, TempDir) {
        let dir = TempDir::new(mark).unwrap();
        let paths: Vec<std::path::PathBuf> = (0..count)
            .map(|n| dir.join(format!("{mark}-{n}.m2v")))
            .collect();
        for path in &paths {
            crate::evening_tests::video(path, 5);
        }
        let mut window = crate::ui_test::Window::new();
        window.app.language = crate::i18n::Language::En;
        window.app.new_project();
        window.app.wait_reads = false;
        let _ = window.settle();
        let never = Duration::from_secs(60 * 60);
        disccraft_transcode::troubled_reads_for_tests(mark, never, Some(u64::MAX));
        (window, paths, dir)
    }

    /// Imports `path` as a drop on the window does.
    fn dropped(window: &mut crate::ui_test::Window, path: &std::path::Path) {
        let _pass = disccraft_build::NoWait::begin(true);
        window.app.import_dropped(&[path.to_path_buf()], Vec::new());
    }

    /// The command `id` with `params` as the window's menus run it.
    fn asked(
        window: &mut crate::ui_test::Window,
        id: &str,
        params: Value,
    ) -> Result<Value, String> {
        let _pass = disccraft_build::NoWait::begin(true);
        window.app.run_command_for(id, params)
    }

    /// M6.1684: passes of `window` until the files of `local` are read: opened and asked again by the window when the files
    /// of a test beside it let them go (what is opened is shared by the tests of this program, and only a few stay open).
    fn until_read(window: &mut crate::ui_test::Window, local: &[std::path::PathBuf]) {
        let started = Instant::now();
        let read = |path: &std::path::PathBuf| {
            !disccraft_build::warming(path) && !disccraft_build::reading_groups(path)
        };
        while !local.iter().all(read) {
            assert!(started.elapsed() < LONGEST_WAIT, "never read");
            let _ = window.pass(Vec::new());
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Lets the drive of `mark` answer, and waits for `paths` to be read to their end.
    fn drive_answers(mark: &str, paths: &[std::path::PathBuf]) {
        disccraft_transcode::troubled_reads_for_tests(mark, Duration::ZERO, None);
        let began = Instant::now();
        while paths.iter().any(|path| disccraft_transcode::warming(path)) {
            assert!(began.elapsed() < LONGEST_WAIT);
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// M6.1663: File ▸ Save while an import waits for a drive that does not answer saves the project as it is now, without
    /// the import (the status bar says so); the import is made once its file is read, and the project has unsaved changes
    /// again then. The save waited in line behind it (M6.1413), and the project could not be saved while the drive did not
    /// answer.
    #[test]
    fn a_save_while_an_import_waits_for_its_drive_saves_the_project_as_it_is() {
        let mark = "saved-while-it-waits";
        let (mut window, paths, dir) = window_of_a_drive_that_does_not_answer(mark, 1);
        let project = dir.join(format!("{mark}.dcproj"));
        let _ = window.app.session.save(Some(&project)).unwrap();
        let _ = window.run("disc.setName", json!({ "name": "Before" }));
        dropped(&mut window, &paths[0]);
        let waits = window.app.put_off.len();
        window.app.save_project(false);
        let saved = disccraft_project::load(&project)
            .ok()
            .map(|read| (read.settings.name.clone(), read.assets.len()));
        let (said, dirty) = (window.app.status.clone(), window.app.session.dirty);
        drive_answers(mark, &paths);
        until_made(&mut window);
        let imported = window.app.session.project.assets.len();
        let read = disccraft_project::load(&project).unwrap();
        assert_eq!(waits, 1, "put off");
        assert_eq!(
            saved,
            Some(("Before".to_owned(), 0)),
            "saved at once, without the import"
        );
        let saying = tlf!(
            "Saved: {path} (without the edits waiting for {name}: they are made once it is read)",
            path = project.display(),
            name = format!("{mark}-0.m2v")
        );
        assert_eq!(said, saying);
        assert!(!dirty);
        assert_eq!((imported, read.assets.len()), (1, 0), "imported, not saved");
        assert!(window.app.session.dirty, "changed again once imported");
    }

    /// M6.1663: Stop Reading on the status bar leaves out the imports waiting for a drive that does not answer, and an Undo
    /// that would take one back; an edit asked for meanwhile is made. Nothing of them comes once the files are read. They
    /// waited for as long as DiscCraft ran, and so did every edit after them.
    #[test]
    fn stop_reading_leaves_out_the_imports_waiting_for_their_drive() {
        let mark = "stop-reading-bar";
        let (mut window, paths, _dir) = window_of_a_drive_that_does_not_answer(mark, 2);
        // An import alone: left out, and the status bar says so.
        dropped(&mut window, &paths[0]);
        let _ = window.settle();
        let _ = window.click(tl!("Stop Reading"));
        let alone = (window.app.put_off.len(), window.app.status.clone());
        // Then with an edit and an Undo among them.
        dropped(&mut window, &paths[0]);
        let named = asked(&mut window, "disc.setName", json!({ "name": "One" }));
        dropped(&mut window, &paths[1]);
        let undone = asked(&mut window, "edit.undo", json!({}));
        let kinds: Vec<super::PutOffKind> =
            window.app.put_off.iter().map(|edit| edit.kind).collect();
        let _ = window.settle();
        let shown = window.shows(tl!("Stop Reading"));
        let _ = window.click(tl!("Stop Reading"));
        let left = window.app.put_off.len();
        let made = (
            window.app.session.project.settings.name.clone(),
            window.app.session.project.assets.len(),
        );
        let shown_after = window.shows(tl!("Stop Reading"));
        drive_answers(mark, &paths);
        for _ in 0..10 {
            let _ = window.pass(Vec::new());
        }
        let later = window.app.session.project.assets.len();
        let label = |id: &str| disccraft_engine::find_command(id).unwrap().label;
        let last = window.app.session.undo_labels().last().cloned();
        use super::PutOffKind::{Edit, Read, Undo};
        assert_eq!(kinds, [Read, Edit, Read, Undo]);
        assert_eq!(
            (named, undone),
            (Err(STILL_READING.to_owned()), Err(STILL_READING.to_owned()))
        );
        let stopped =
            tl!("Stopped reading: the imports and timelines that waited for it are not made.");
        assert_eq!(alone, (0, stopped.to_owned()));
        assert!(shown, "{:?}", window.shown);
        assert_eq!((left, made), (0, ("One".to_owned(), 0)));
        assert!(!shown_after);
        assert_eq!(later, 0, "nothing imported once read");
        assert_eq!(last, Some(label("disc.setName")));
    }

    /// M6.1663: closing the project while an import waits for a drive that does not answer: the dialog has Stop Reading too,
    /// which leaves the import out, and the closing goes on, asking about the changes made, as at once. It could only be
    /// cancelled, and the project could not be closed, nor another opened or made.
    #[test]
    fn closing_the_project_goes_on_once_its_reading_is_stopped() {
        let mark = "stop-reading-closing";
        let (mut window, paths, _dir) = window_of_a_drive_that_does_not_answer(mark, 1);
        let _ = window.run("disc.setName", json!({ "name": "Kept" }));
        dropped(&mut window, &paths[0]);
        let ctx = window.ctx.clone();
        window
            .app
            .confirm_or_run(&ctx, crate::confirm::PendingAction::CloseProject);
        let _ = window.settle();
        let says = window.shows(tl!(
            "Stop Reading leaves out the imports and timelines not made yet."
        ));
        let _ = window.click(tl!("Stop Reading"));
        let _ = window.settle();
        let question = tlf!("Save changes to {name}?", name = tl!("Untitled"));
        let asked = window.shows(&question);
        let _ = window.click(tl!("No"));
        let closed = (
            window.app.session.project.settings.name.clone(),
            window.app.session.project.assets.len(),
        );
        drive_answers(mark, &paths);
        assert!(says, "{:?}", window.shown);
        assert!(asked, "{:?}", window.shown);
        assert_ne!(closed.0, "Kept", "closed");
        assert_eq!(closed.1, 0);
    }

    /// M6.1663: which edits put off Stop Reading keeps: all but the imports and timelines, and an Undo or Redo of one of them.
    #[test]
    fn an_undo_of_what_stop_reading_leaves_out_is_left_out_too() {
        use super::PutOffKind::{Edit, Other, Read, Redo, Undo};
        use super::kept_without_reading as kept;
        assert_eq!(kept(&[Read, Edit, Read, Undo]), [false, true, false, false]);
        // An Undo of an edit after it, or of one made before them all, is made.
        assert_eq!(
            kept(&[Read, Edit, Undo, Undo, Undo]),
            [false, true, true, false, true]
        );
        // A Redo goes as its Undo went, and so does an Undo of what it made again.
        assert_eq!(
            kept(&[Edit, Read, Undo, Redo, Undo, Redo, Undo, Undo]),
            [true, false, false, false, false, false, false, true]
        );
        // A Redo of what was undone before them all is made until an edit comes; after one left out it finds nothing.
        assert_eq!(kept(&[Redo, Undo, Redo]), [true, true, true]);
        assert_eq!(kept(&[Read, Redo]), [false, false]);
        assert_eq!(kept(&[Other, Redo, Read]), [true, true, false]);
    }

    /// M6.1663: Delete acts on what the window showed chosen when it was pressed. Pressed while an import waits for its
    /// file, it removes the asset chosen, once the import is made (the import's own is not in the project yet, and the
    /// window does not show it). Pressed on the pass the import's file is read, it does the same: the import is made on
    /// the next pass. It was made at the start of that pass, and the import's asset, which the window had not shown, was
    /// removed.
    #[test]
    fn delete_acts_on_what_the_window_showed_chosen_while_an_import_waits() {
        use crate::app::Selection;
        use disccraft_project::AssetId;
        for (mark, read_first) in [
            ("chosen-while-it-waits", false),
            ("chosen-as-it-comes", true),
        ] {
            let (mut window, paths, _dir) = window_of_a_drive_that_does_not_answer(mark, 1);
            // (Not in the folder of the drive that does not answer, whose path has the mark.)
            let other = TempDir::new("m1663-shown").unwrap();
            let before = other.join("chosen-before.m2v");
            crate::evening_tests::video(&before, 5);
            let imported = window.run("asset.import", crate::gui_params::import_asset(&before));
            let chosen = AssetId(imported["asset"].as_u64().unwrap());
            window.app.select(Selection::Asset(chosen));
            window.app.active_panel = Some(crate::workspace::Panel::Project);
            dropped(&mut window, &paths[0]);
            let _ = window.settle();
            let shown = window.app.selection;
            if read_first {
                // (Read, and nothing drawn since.)
                drive_answers(mark, &paths);
            }
            let _ = window.press(egui::Key::Delete, egui::Modifiers::NONE);
            drive_answers(mark, &paths);
            until_made(&mut window);
            let assets = &window.app.session.project.assets;
            let names: Vec<String> = assets.values().map(|asset| asset.name.clone()).collect();
            let new = assets.keys().copied().find(|id| *id != chosen);
            assert_eq!(shown, Selection::Asset(chosen), "{mark}");
            assert_eq!(names, [format!("{mark}-0")], "{mark}: what is left");
            assert_eq!(
                window.app.selection,
                Selection::Asset(new.unwrap()),
                "{mark}"
            );
        }
    }

    /// M6.1663: an edit made in the combined sheet of rows chosen together while an import waits goes to every row chosen
    /// then, once the import is made: what it is made on is taken when it is asked for. It went to the row the sheet is
    /// drawn for alone (the rows chosen together are told while the sheet is drawn, and the edit came after).
    #[test]
    fn an_edit_of_rows_chosen_together_goes_to_each_once_the_import_before_it_is_made() {
        let mark = "together-while-it-waits";
        let (mut window, paths, _dir) = window_of_a_drive_that_does_not_answer(mark, 1);
        let menu = |window: &mut crate::ui_test::Window, name: &str| {
            window.run("menu.create", json!({ "name": name }))["menu"]
                .as_u64()
                .unwrap()
        };
        let (one, two) = (menu(&mut window, "One"), menu(&mut window, "Two"));
        dropped(&mut window, &paths[0]);
        let together = crate::combined::Combined {
            kind: "menu",
            primary: one,
            aliases: Vec::new(),
            others: vec![two],
        };
        let described = json!({ "kind": "menu", "id": one, "description": "Both" });
        let asked = window.app.with_combined(Some(together), |app| {
            let _pass = disccraft_build::NoWait::begin(true);
            app.run_command_for("project.setDescription", described)
        });
        drive_answers(mark, &paths);
        until_made(&mut window);
        let project = &window.app.session.project;
        let description = |id: u64| {
            project
                .menu(disccraft_project::MenuId(id))
                .unwrap()
                .description
                .clone()
        };
        assert_eq!(asked, Err(STILL_READING.to_owned()), "put off");
        assert_eq!(project.assets.len(), 1);
        assert_eq!(
            (description(one), description(two)),
            ("Both".to_owned(), "Both".to_owned())
        );
    }

    /// M6.1663: what is chosen after an import, its Undo and its Redo made once the import's file is read is what is chosen
    /// after them made at once: nothing (the Undo takes away what the import chose, and the Redo does not choose it). The
    /// asset was chosen: what was chosen followed the three only once they were all made.
    #[test]
    fn what_is_chosen_after_an_import_undone_and_redone_meanwhile_is_as_at_once() {
        use crate::app::Selection;
        let mark = "chosen-after-undo";
        let (mut window, paths, _dir) = window_of_a_drive_that_does_not_answer(mark, 1);
        // At once: an import of a file read at once, then Undo and Redo.
        let other = TempDir::new("m1663-at-once").unwrap();
        let at_once = other.join("read-at-once.m2v");
        crate::evening_tests::video(&at_once, 5);
        dropped(&mut window, &at_once);
        until_made(&mut window);
        let imported = window.app.selection;
        let _ = asked(&mut window, "edit.undo", json!({}));
        let _ = window.settle();
        let _ = asked(&mut window, "edit.redo", json!({}));
        let _ = window.settle();
        let made_at_once = (
            window.app.selection,
            window.app.session.project.assets.len(),
        );
        // Put off: the three made once the file is read.
        dropped(&mut window, &paths[0]);
        let undone = asked(&mut window, "edit.undo", json!({}));
        let redone = asked(&mut window, "edit.redo", json!({}));
        let waited = window.app.put_off.len();
        drive_answers(mark, &paths);
        until_made(&mut window);
        let made = (
            window.app.selection,
            window.app.session.project.assets.len(),
        );
        assert!(matches!(imported, Selection::Asset(_)), "{imported:?}");
        assert_eq!(made_at_once, (Selection::None, 1));
        assert_eq!(waited, 3);
        assert_eq!(
            (undone, redone),
            (Err(STILL_READING.to_owned()), Err(STILL_READING.to_owned()))
        );
        assert_eq!(made, (Selection::None, 2));
    }

    /// M6.1663: a timeline made of a file whose every reading fails (each after 0.3 seconds) is made once the file is found
    /// not to open and a reading of it failed, while what else it asks of the file is still asked (and fails): it waited for
    /// all of that too, and came 13 seconds after it was asked for (3 before M6.1660, which made it at once).
    #[test]
    fn a_timeline_of_a_file_whose_readings_fail_waits_only_for_its_opening() {
        let mark = "readings-fail-timeline";
        let dir = TempDir::new(mark).unwrap();
        let path = dir.join(format!("{mark}.m2v"));
        crate::evening_tests::video(&path, 5);
        let mut window = crate::ui_test::Window::new();
        window.app.language = crate::i18n::Language::En;
        window.app.new_project();
        window.app.wait_reads = false;
        window.app.wait_refresh = false;
        let _ = window.settle();
        disccraft_transcode::troubled_reads_for_tests(mark, Duration::from_millis(300), Some(0));
        dropped(&mut window, &path);
        until_made(&mut window);
        let asset = *window.app.session.project.assets.keys().next().unwrap();
        {
            let _pass = disccraft_build::NoWait::begin(true);
            window.app.create_timeline_of(asset, None);
        }
        let put_off = window.app.put_off.len();
        let began = Instant::now();
        while window.app.session.project.timelines.is_empty() {
            assert!(began.elapsed() < LONGEST_WAIT, "no timeline");
            let _ = window.pass(Vec::new());
            std::thread::sleep(Duration::from_millis(20));
        }
        let open = disccraft_build::media_open(&path);
        let asking = disccraft_build::asking_ahead(&path, disccraft_build::Ahead::Timeline);
        // (What is still asked fails, and nothing waits for it.)
        while disccraft_build::warming(&path) {
            assert!(began.elapsed() < LONGEST_WAIT, "still read");
            std::thread::sleep(Duration::from_millis(20));
        }
        disccraft_transcode::troubled_reads_for_tests(mark, Duration::ZERO, None);
        assert_eq!(put_off, 1, "put off");
        assert!(open, "made once the file is found not to open");
        assert!(asking, "made while what else it asks is still asked");
    }

    /// M6.1675: Stop Reading leaves out only what waits for its files: an import of another drive's file and a timeline of an
    /// asset of the project, asked for while an import waited for a drive that does not answer and made after it, are made
    /// (M6.1663 left both out). And an Undo asked for after an edit that changed nothing, behind an import that is left out,
    /// is left out with it: it took back the step made before them all (here the timeline).
    #[test]
    fn stop_reading_makes_what_waits_in_line_and_undoes_nothing_past_an_edit_that_changed_nothing()
    {
        use super::PutOffKind::{Edit, Read};
        let mark = "m1675-in-line";
        let dir = TempDir::new(mark).unwrap();
        let other = TempDir::new("m1675-near").unwrap();
        let local = ["first", "second"].map(|name| other.join(format!("{name}.m2v")));
        let slow = ["a", "b"].map(|name| dir.join(format!("{mark}-{name}.m2v")));
        for path in local.iter().chain(&slow) {
            crate::evening_tests::video(path, 5);
        }
        let mut window = window_asked(&local, false);
        let first = *window.app.session.project.assets.keys().next().unwrap();
        let _ = window.run("disc.setName", json!({ "name": "Before" }));
        disccraft_transcode::troubled_reads_for_tests(
            mark,
            Duration::from_secs(60 * 60),
            Some(u64::MAX),
        );
        dropped(&mut window, &slow[0]);
        dropped(&mut window, &local[1]);
        {
            let _pass = disccraft_build::NoWait::begin(true);
            window.app.create_timeline_of(first, None);
        }
        let kinds: Vec<super::PutOffKind> =
            window.app.put_off.iter().map(|edit| edit.kind).collect();
        window.app.stop_reading();
        until_made(&mut window);
        let names = |window: &crate::ui_test::Window| -> Vec<String> {
            let assets = window.app.session.project.assets.values();
            assets.map(|asset| asset.name.clone()).collect()
        };
        let made = (names(&window), window.app.session.project.timelines.len());
        // An import of the drive, the disc's own name, Undo.
        dropped(&mut window, &slow[1]);
        let named = asked(&mut window, "disc.setName", json!({ "name": "Before" }));
        let undone = asked(&mut window, "edit.undo", json!({}));
        window.app.stop_reading();
        until_made(&mut window);
        let last = window.app.session.undo_labels().last().copied();
        let after = (names(&window), window.app.session.project.timelines.len());
        drive_answers(mark, &slow);
        let label = |id: &str| disccraft_engine::find_command(id).unwrap().label;
        assert_eq!(kinds, [Read, Edit, Edit]);
        assert_eq!(made, (vec!["first".to_owned(), "second".to_owned()], 1));
        assert_eq!(
            (named, undone),
            (Err(STILL_READING.to_owned()), Err(STILL_READING.to_owned()))
        );
        assert_eq!(after, made, "nothing undone");
        assert_eq!(last, Some(label("timeline.create")));
    }

    /// M6.1684: Stop Reading makes a timeline whose file was read while it waited in line: one of a file of the project, asked
    /// for while the window opened that file again (let go meanwhile, as other files opened let it go), behind an import of
    /// a drive that does not answer, is made once the file is open. Stop Reading left it out with the import (the random
    /// edits of [`edits_asked_while_imports_wait_are_made_as_at_once`] made one timeline fewer, once, beside other tests).
    #[test]
    fn stop_reading_makes_a_timeline_whose_file_was_opened_while_it_waited() {
        use super::PutOffKind::Read;
        let mark = "m1684-opened";
        let dir = TempDir::new(mark).unwrap();
        let other = TempDir::new("m1684-near").unwrap();
        let local = [other.join("first.m2v")];
        let slow = [dir.join(format!("{mark}-a.m2v"))];
        for path in local.iter().chain(&slow) {
            crate::evening_tests::video(path, 5);
        }
        let mut window = window_asked(&local, false);
        let first = *window.app.session.project.assets.keys().next().unwrap();
        disccraft_transcode::troubled_reads_for_tests(
            mark,
            Duration::from_secs(60 * 60),
            Some(u64::MAX),
        );
        dropped(&mut window, &slow[0]);
        // The file of the project let go, and opened again (slowly) as the timeline is asked for.
        disccraft_transcode::close_media(&local[0]);
        disccraft_transcode::slow_opens_for_tests("m1684-near", Duration::from_secs(1));
        disccraft_transcode::warm(&local[0]);
        {
            let _pass = disccraft_build::NoWait::begin(true);
            window.app.create_timeline_of(first, None);
        }
        let kinds: Vec<super::PutOffKind> =
            window.app.put_off.iter().map(|edit| edit.kind).collect();
        until_read(&mut window, &local);
        disccraft_transcode::slow_opens_for_tests("m1684-near", Duration::ZERO);
        let waiting = window.app.put_off.len();
        window.app.stop_reading();
        until_made(&mut window);
        let project = &window.app.session.project;
        let made = (project.assets.len(), project.timelines.len());
        drive_answers(mark, &slow);
        for _ in 0..10 {
            let _ = window.pass(Vec::new());
        }
        let later = window.app.session.project.assets.len();
        assert_eq!((kinds, waiting), (vec![Read, Read], 2));
        assert_eq!(made, (1, 1), "the timeline made, the import left out");
        assert_eq!(later, 1, "nothing imported once the drive answers");
    }

    /// M6.1675: an edit asked for in [`edits_asked_while_imports_wait_are_made_as_at_once`].
    #[derive(Clone, Copy, Debug)]
    enum Asked {
        /// A file of the drive that does not answer dropped on the window.
        Slow,
        /// A file of another drive dropped (what its import asks was asked before).
        Local,
        /// The disc's name set to one of [`NAMES`] (to the one it has: no change).
        Name(usize),
        Undo,
        Redo,
        /// A timeline made of the asset imported first.
        Timeline,
    }

    /// The names [`Asked::Name`] gives the disc.
    const NAMES: [&str; 3] = ["Alpha", "Beta", "Gamma"];

    /// The `count` edits of `seed`.
    fn asked_of(seed: u64, count: usize) -> Vec<Asked> {
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        (0..count)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                let name = usize::try_from((state >> 8) % 3).unwrap();
                match state % 9 {
                    0 | 1 => Asked::Slow,
                    2 => Asked::Local,
                    3 | 4 => Asked::Name(name),
                    5 | 6 => Asked::Undo,
                    7 => Asked::Redo,
                    _ => Asked::Timeline,
                }
            })
            .collect()
    }

    /// What a window made of edits: the project, its Undo and Redo steps, what is chosen.
    type Made = (String, Vec<&'static str>, Vec<&'static str>, String);

    /// What `window` made of the edits.
    fn made_by(window: &crate::ui_test::Window) -> Made {
        let session = &window.app.session;
        (
            disccraft_project::to_json(&session.project).unwrap(),
            session.undo_labels().to_vec(),
            session.redo_labels().to_vec(),
            format!("{:?}", window.app.selection),
        )
    }

    /// A window (in English, a new project) with the first of `local` imported, its file asked ahead for an import and a
    /// timeline (so are the others): a window that waits for what is read (the headless test window's) until `waits` is
    /// false.
    fn window_asked(local: &[std::path::PathBuf], waits: bool) -> crate::ui_test::Window {
        let mut window = crate::ui_test::Window::new();
        window.app.language = crate::i18n::Language::En;
        window.app.new_project();
        let _ = window.settle();
        window.app.import_dropped(&local[..1], Vec::new());
        let _ = window.settle();
        for path in local {
            for what in [
                disccraft_build::Ahead::Import,
                disccraft_build::Ahead::Timeline,
            ] {
                disccraft_build::ask_ahead(path, what);
                let began = Instant::now();
                while disccraft_build::asking_ahead(path, what) || disccraft_build::warming(path) {
                    assert!(began.elapsed() < LONGEST_WAIT);
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
        }
        window.app.wait_reads = waits;
        window
    }

    /// Asks `window` for `asked` as the window's menus and drops ask for them, the drive's files from `slow` one after the
    /// other, with a pass after each. `left_out`: as the window makes them once Stop Reading has left out the imports of
    /// `slow` (made at once, the window waiting for what is read): an import of one makes nothing, nor an Undo or a Redo that
    /// would take it back or make it again; every other edit is made as at once.
    fn ask_all(
        window: &mut crate::ui_test::Window,
        edits: &[Asked],
        (slow, local): (&[std::path::PathBuf], &[std::path::PathBuf]),
        left_out: bool,
    ) {
        let first = *window.app.session.project.assets.keys().next().unwrap();
        let mut slow = slow.iter();
        // (Of `left_out`: whether each step the edits put on the Undo steps is made, those they took off onto the Redo
        // steps, and whether a Redo finds what was undone before them.)
        let (mut done, mut undone, mut redo_before) = (Vec::new(), Vec::new(), true);
        for edit in edits {
            let steps = window.app.session.steps_made();
            let mut made = true;
            match edit {
                Asked::Slow => {
                    let path = slow.next().unwrap();
                    if left_out {
                        (made, redo_before) = (false, false);
                        done.push(false);
                        undone.clear();
                    } else {
                        dropped(window, path);
                    }
                }
                Asked::Local => dropped(window, &local[1]),
                Asked::Name(name) => {
                    let _ = asked(window, "disc.setName", json!({ "name": NAMES[*name] }));
                }
                Asked::Timeline => {
                    let _pass = disccraft_build::NoWait::begin(true);
                    window.app.create_timeline_of(first, None);
                }
                Asked::Undo | Asked::Redo if left_out => {
                    let undo = matches!(edit, Asked::Undo);
                    let step = if undo { done.pop() } else { undone.pop() };
                    let some = if undo {
                        window.app.session.can_undo()
                    } else {
                        window.app.session.can_redo() && (step.is_some() || redo_before)
                    };
                    if step != Some(false) && some {
                        let id = if undo { "edit.undo" } else { "edit.redo" };
                        let _ = asked(window, id, json!({}));
                    }
                    if let Some(step) = step.or(some.then_some(true)) {
                        if undo {
                            undone.push(step);
                        } else {
                            done.push(step);
                        }
                    }
                    made = false;
                }
                Asked::Undo => {
                    let _ = asked(window, "edit.undo", json!({}));
                }
                Asked::Redo => {
                    let _ = asked(window, "edit.redo", json!({}));
                }
            }
            if left_out && made && window.app.session.steps_made() != steps {
                done.push(true);
                undone.clear();
                redo_before = false;
            }
            let _ = window.pass(Vec::new());
        }
    }

    /// M6.1675: edits asked for in a random order while imports wait for a drive that does not answer (imports from it and
    /// from another drive, timelines, names, Undo, Redo) make, once the drive answers, the project, the Undo and Redo steps
    /// and the choice they make at once. Stopped (Stop Reading), they make what they make at once without the imports from
    /// the drive, an Undo or a Redo that would take one back or make it again doing nothing. (`DISCCRAFT_PUT_OFF_SEEDS`:
    /// how many lists, 12 by default.) M6.1684: stopped once the files of the other drive are read: beside other tests, the
    /// window may open one of them again as an edit asks for it (other files opened let it go), and Stop Reading leaves out
    /// one asked for then that still waits for it (seed 6 made a timeline fewer, once, in a whole run of the tests).
    #[test]
    fn edits_asked_while_imports_wait_are_made_as_at_once() {
        let mark = "m1675-asked";
        let dir = TempDir::new(mark).unwrap();
        let other = TempDir::new("m1675-other").unwrap();
        let local: Vec<std::path::PathBuf> = ["first", "second"]
            .iter()
            .map(|name| other.join(format!("{name}.m2v")))
            .collect();
        for path in &local {
            crate::evening_tests::video(path, 5);
        }
        let seeds: u64 = std::env::var("DISCCRAFT_PUT_OFF_SEEDS")
            .ok()
            .and_then(|seeds| seeds.parse().ok())
            .unwrap_or(12);
        let mut wrong = Vec::new();
        for seed in 0..seeds {
            let asked = asked_of(seed, 9);
            let slows = asked
                .iter()
                .filter(|edit| matches!(edit, Asked::Slow))
                .count();
            for stopped in [false, true] {
                let slow: Vec<std::path::PathBuf> = (0..slows)
                    .map(|n| dir.join(format!("{mark}-{seed}-{stopped}-{n}.m2v")))
                    .collect();
                for path in &slow {
                    crate::evening_tests::video(path, 5);
                }
                let mut waiting = window_asked(&local, false);
                disccraft_transcode::troubled_reads_for_tests(
                    mark,
                    Duration::from_secs(60 * 60),
                    Some(u64::MAX),
                );
                ask_all(&mut waiting, &asked, (&slow, &local), false);
                if stopped {
                    // (M6.1684: for the drive that does not answer, once the other drive's files are read.)
                    until_read(&mut waiting, &local);
                    waiting.app.stop_reading();
                }
                drive_answers(mark, &slow);
                until_made(&mut waiting);
                let mut at_once = window_asked(&local, true);
                ask_all(&mut at_once, &asked, (&slow, &local), stopped);
                let _ = at_once.settle();
                let (made, as_at_once) = (made_by(&waiting), made_by(&at_once));
                if made != as_at_once {
                    let steps = |made: &Made| {
                        format!("{:?} {:?} {} {}", made.1, made.2, made.3, made.0.len())
                    };
                    wrong.push(format!(
                        "seed {seed}, stopped {stopped}, {asked:?}: {}, at once {}{}",
                        steps(&made),
                        steps(&as_at_once),
                        if made.0 == as_at_once.0 {
                            ""
                        } else {
                            " (projects differ)"
                        }
                    ));
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// M6.1695: a menu named `name` of `count` buttons labelled `B0`, `B1`… one beside the other (each told by its place
    /// across the menu: [`button_at`]); its id.
    fn buttons_menu(window: &mut crate::ui_test::Window, name: &str, count: u16) -> u64 {
        let menu = window.run("menu.create", json!({ "name": name }))["menu"]
            .as_u64()
            .unwrap();
        let buttons: Vec<Value> = (0..count)
            .map(|n| {
                let rect = json!({ "x": button_x(n), "y": 200, "w": 100, "h": 40 });
                json!({ "label": format!("B{n}"), "rect": rect })
            })
            .collect();
        let _ = window.run(
            "menu.pasteButtons",
            json!({ "menu": menu, "buttons": buttons }),
        );
        menu
    }

    /// Where across its menu the button made `n`th by [`buttons_menu`] is (no edit of the tests moves it).
    fn button_x(n: u16) -> u16 {
        20 + 130 * n
    }

    /// The number of the button of `menu` made `n`th by [`buttons_menu`], as `window` shows the menu now.
    fn button_at(window: &crate::ui_test::Window, menu: u64, n: u16) -> Option<usize> {
        let project = &window.app.session.project;
        let menu = project.menu(disccraft_project::MenuId(menu))?;
        menu.buttons
            .iter()
            .position(|button| button.rect.x == button_x(n))
    }

    /// The labels of the buttons of `menu`, in their order.
    fn labels_of(window: &crate::ui_test::Window, menu: u64) -> Vec<String> {
        let project = &window.app.session.project;
        project
            .menu(disccraft_project::MenuId(menu))
            .map(|menu| {
                menu.buttons
                    .iter()
                    .map(|button| button.label.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// M6.1695: while an import waits for a drive that does not answer, a button is deleted (put off) and then the label of
    /// another one after it is changed, as the window shows the menu (without the deletion made): the label is not changed,
    /// nor put in line (the status bar says what waits), and once the import is made the button is deleted and the others
    /// are as they were. It went to the button after the one named, which had its number by then. A button of another menu
    /// and what names nothing by its number are made in their turn, and an edit the control channel sends after them is made
    /// on the buttons as they are then.
    #[test]
    fn a_button_named_after_one_deleted_while_an_import_waits_is_not_changed() {
        let mark = "m1695-named";
        let (mut window, paths, _dir) = window_of_a_drive_that_does_not_answer(mark, 1);
        let menu = buttons_menu(&mut window, "Main", 4);
        let other = buttons_menu(&mut window, "Other", 2);
        dropped(&mut window, &paths[0]);
        assert_eq!(window.app.put_off.len(), 1);
        let deleted = asked(
            &mut window,
            "menu.removeButtons",
            json!({ "menu": menu, "buttons": [1] }),
        );
        assert_eq!(deleted, Err(STILL_READING.to_owned()));
        let named = json!({ "menu": menu, "button": 2, "label": "Changed" });
        let refused = asked(&mut window, "button.setLabel", named);
        let words = tlf!(
            "Waiting for {name}: do it again once the edits before it are made.",
            name = paths[0].file_name().unwrap().to_string_lossy()
        );
        assert_eq!(
            (refused, window.app.status.clone(), window.app.put_off.len()),
            (Err(words.clone()), words, 2)
        );
        // Of another menu, a link to it, and what names nothing by its number.
        let linked = json!({ "menu": other, "button": 0, "target": { "menu": menu } });
        for (id, params) in [
            (
                "button.setLabel",
                json!({ "menu": other, "button": 1, "label": "Other's" }),
            ),
            ("button.setLink", linked),
            ("disc.setName", json!({ "name": "Named" })),
        ] {
            assert_eq!(
                asked(&mut window, id, params),
                Err(STILL_READING.to_owned()),
                "{id}"
            );
        }
        assert_eq!(window.app.put_off.len(), 5);
        // The control channel's waits for them all, and names the buttons as they are then.
        let let_go = std::thread::spawn({
            let paths = paths.clone();
            move || drive_answers(mark, &paths)
        });
        let tool = window.app.run_command_for(
            "button.setLabel",
            json!({ "menu": menu, "button": 2, "label": "Tool" }),
        );
        let_go.join().unwrap();
        assert!(tool.is_ok(), "{tool:?}");
        until_made(&mut window);
        let project = &window.app.session.project;
        assert_eq!(
            (
                labels_of(&window, menu),
                labels_of(&window, other),
                project.settings.name.clone(),
                project.assets.len(),
            ),
            (
                vec!["B0".to_owned(), "B2".to_owned(), "Tool".to_owned()],
                vec!["B0".to_owned(), "Other's".to_owned()],
                "Named".to_owned(),
                1,
            )
        );
    }

    /// M6.1695: an edit asked for in [`buttons_named_while_an_import_waits_are_those_shown`], of the button of one of two
    /// menus made `n`th ([`button_at`]).
    #[derive(Clone, Copy, Debug)]
    enum OfButton {
        /// Delete it.
        Delete(usize, u16),
        /// Its label changed.
        Label(usize, u16),
        /// Brought to the front (the last of the menu's buttons).
        Front(usize, u16),
        /// Edit ▸ Undo.
        Undo,
        /// The disc's name (no number).
        Name,
    }

    /// The `count` edits of `seed`.
    fn of_buttons(seed: u64, count: usize) -> Vec<OfButton> {
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        (0..count)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                let menu = usize::try_from((state >> 8) % 2).unwrap();
                let n = u16::try_from((state >> 16) % 4).unwrap();
                match state % 9 {
                    0 | 1 => OfButton::Delete(menu, n),
                    2..=4 => OfButton::Label(menu, n),
                    5 => OfButton::Front(menu, n),
                    6 => OfButton::Undo,
                    _ => OfButton::Name,
                }
            })
            .collect()
    }

    /// The command and parameters of `edit`, the `step`th, on the buttons of `menus` as `window` shows them (`None` for a
    /// button not there).
    fn button_edit(
        window: &crate::ui_test::Window,
        menus: [u64; 2],
        edit: OfButton,
        step: usize,
    ) -> Option<(&'static str, Value)> {
        let of = |menu: usize, n: u16| {
            let menu = menus[menu];
            button_at(window, menu, n).map(|button| (menu, button))
        };
        Some(match edit {
            OfButton::Delete(menu, n) => {
                let (menu, button) = of(menu, n)?;
                (
                    "menu.removeButtons",
                    json!({ "menu": menu, "buttons": [button] }),
                )
            }
            OfButton::Label(menu, n) => {
                let (menu, button) = of(menu, n)?;
                let label = format!("L{step}");
                (
                    "button.setLabel",
                    json!({ "menu": menu, "button": button, "label": label }),
                )
            }
            OfButton::Front(menu, n) => {
                let (menu, button) = of(menu, n)?;
                let front = json!({ "menu": menu, "buttons": [button], "arrange": "front" });
                ("menu.arrangeButtons", front)
            }
            OfButton::Undo => ("edit.undo", json!({})),
            OfButton::Name => ("disc.setName", json!({ "name": format!("N{step}") })),
        })
    }

    /// M6.1695: edits of the buttons of two menus asked for in a random order while an import waits for a drive that does
    /// not answer (each naming a button as the window shows it: deleted, labelled, brought to the front; Undo; the disc's
    /// name) make, once the drive answers, what those of them not refused make at once, each on the button the window
    /// showed: one naming a button of a menu while an edit put off may number its buttons again (a deletion, a button brought
    /// to the front, an Undo) is not made. They went to the button that had the number by then.
    /// (`DISCCRAFT_PUT_OFF_SEEDS`: how many lists, 12 by default.)
    #[test]
    fn buttons_named_while_an_import_waits_are_those_shown() {
        let mark = "m1695-buttons";
        let seeds: u64 = std::env::var("DISCCRAFT_PUT_OFF_SEEDS")
            .ok()
            .and_then(|seeds| seeds.parse().ok())
            .unwrap_or(12);
        let mut wrong = Vec::new();
        for seed in 0..seeds {
            let edits = of_buttons(seed, 8);
            let (mut waiting, paths, _dir) =
                window_of_a_drive_that_does_not_answer(&format!("{mark}-{seed}"), 1);
            let menus = [
                buttons_menu(&mut waiting, "First", 4),
                buttons_menu(&mut waiting, "Second", 4),
            ];
            dropped(&mut waiting, &paths[0]);
            let mut made = Vec::new();
            for (step, edit) in edits.iter().enumerate() {
                let Some((id, params)) = button_edit(&waiting, menus, *edit, step) else {
                    continue;
                };
                match asked(&mut waiting, id, params) {
                    Err(error) if error == STILL_READING => made.push((step, *edit)),
                    _ => {}
                }
                let _ = waiting.pass(Vec::new());
            }
            drive_answers(&format!("{mark}-{seed}"), &paths);
            until_made(&mut waiting);
            let mut at_once = crate::ui_test::Window::new();
            at_once.app.language = crate::i18n::Language::En;
            at_once.app.new_project();
            let _ = at_once.settle();
            let shown = [
                buttons_menu(&mut at_once, "First", 4),
                buttons_menu(&mut at_once, "Second", 4),
            ];
            dropped(&mut at_once, &paths[0]);
            let _ = at_once.settle();
            for (step, edit) in &made {
                if let Some((id, params)) = button_edit(&at_once, shown, *edit, *step) {
                    let _ = asked(&mut at_once, id, params);
                }
            }
            let _ = at_once.settle();
            let of = |window: &crate::ui_test::Window| {
                let session = &window.app.session;
                (
                    disccraft_project::to_json(&session.project).unwrap(),
                    session.undo_labels().to_vec(),
                    session.redo_labels().to_vec(),
                    [labels_of(window, menus[0]), labels_of(window, menus[1])],
                )
            };
            let (put_off, as_at_once) = (of(&waiting), of(&at_once));
            if put_off != as_at_once {
                wrong.push(format!(
                    "seed {seed}, {edits:?}, made {made:?}: {:?} {:?}, at once {:?} {:?}{}",
                    put_off.3,
                    put_off.1,
                    as_at_once.3,
                    as_at_once.1,
                    if put_off.0 == as_at_once.0 {
                        ""
                    } else {
                        " (projects differ)"
                    }
                ));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// M6.1704: while the window waits a moment for what is asked ahead of the files of a drop
    /// ([`DiscCraftApp::still_asked`]), it asks the system about each file once: it asked again each time it looked whether
    /// they were asked (every 5 ms), and once more as it asked them ahead.
    #[test]
    fn the_window_asks_the_system_about_each_dropped_file_once_while_it_waits() {
        const MARK: &str = "asked-once";
        let dir = TempDir::new(MARK).unwrap();
        let paths: Vec<std::path::PathBuf> = (0..4)
            .map(|n| dir.join(format!("{MARK}-{n}.m2v")))
            .collect();
        for path in &paths {
            crate::evening_tests::video(path, 1);
        }
        let mut window = crate::ui_test::Window::new();
        window.app.new_project();
        window.app.wait_reads = false;
        let _ = window.settle();
        // (Each is asked 30 ms later: the window looks again meanwhile.)
        disccraft_transcode::slow_opens_for_tests(MARK, Duration::from_millis(30));
        let stats = disccraft_transcode::file_stats();
        let kinds = paths
            .iter()
            .map(|path| (disccraft_project::AssetKind::Video, path.clone()));
        let _ = window
            .app
            .still_asked(kinds, disccraft_build::Ahead::Import);
        let asked = disccraft_transcode::file_stats() - stats;
        disccraft_transcode::slow_opens_for_tests(MARK, Duration::ZERO);
        let began = Instant::now();
        while paths.iter().any(|path| {
            disccraft_build::asking_ahead(path, disccraft_build::Ahead::Import)
                || disccraft_build::warming(path)
        }) {
            assert!(began.elapsed() < LONGEST_WAIT);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(asked, 4, "the system asked about 4 files");
    }

    /// M6.1705: a window showing the menu `menu` chosen, in the Menu Viewer (with the Move tool) and the Properties panel
    /// (telling assistive technology what it draws).
    fn showing_menu(window: &mut crate::ui_test::Window, menu: u64) {
        window.ctx.enable_accesskit();
        window
            .app
            .select(crate::app::Selection::Menu(disccraft_project::MenuId(menu)));
        window.app.show_panel(crate::workspace::Panel::MenuViewer);
        window.app.show_panel(crate::workspace::Panel::Properties);
        window.app.tool = crate::menu_text::Tool::Move;
        let _ = window.settle();
    }

    /// The labels and places of the buttons of `menu`, in their order.
    fn places_of(
        window: &crate::ui_test::Window,
        menu: u64,
    ) -> Vec<(String, disccraft_project::Rect)> {
        let project = &window.app.session.project;
        project
            .menu(disccraft_project::MenuId(menu))
            .map(|menu| {
                menu.buttons
                    .iter()
                    .map(|button| (button.label.clone(), button.rect))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The primary pointer button pressed (or let go) at `at`.
    fn primary(at: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }
    }

    /// M6.1705: a window of a timeline whose video's GOPs are being read (until the test lets them, by `mark`), showing a
    /// menu of four buttons ([`buttons_menu`]) chosen, with a chapter of the timeline asked for (put off until the GOPs are
    /// read; it chooses nothing) and the deletion of the menu's button 1 behind it: the window, the menu, the timeline, the
    /// video and its folder.
    fn deletion_behind_a_chapter(
        mark: &str,
    ) -> (
        crate::ui_test::Window,
        u64,
        TimelineId,
        std::path::PathBuf,
        TempDir,
    ) {
        let dir = TempDir::new(mark).unwrap();
        let video = dir.join(format!("{mark}.m2v"));
        crate::evening_tests::video(&video, 5);
        let (mut window, _asset, timeline) = window_reading(&video, mark);
        window.app.language = crate::i18n::Language::En;
        let menu = buttons_menu(&mut window, "Main", 4);
        showing_menu(&mut window, menu);
        let chapter = json!({ "timeline": timeline.0, "time": 37 * FRAME });
        let deleted = json!({ "menu": menu, "buttons": [1] });
        assert_eq!(
            (
                asked(&mut window, "timeline.addChapter", chapter),
                asked(&mut window, "menu.removeButtons", deleted),
            ),
            (Err(STILL_READING.to_owned()), Err(STILL_READING.to_owned()))
        );
        (window, menu, timeline, video, dir)
    }

    /// M6.1705: a button dragged on the Menu Viewer while the deletion of the button before it waits behind a chapter of a
    /// timeline whose GOPs are read in the middle of the drag: the edits put off wait for the pointer to be let go (longer
    /// than for a key held down), the drag is not made then, as an edit asked for while they wait (the status bar says so),
    /// and no button moves; the two are made after it. The deletion was made in the middle of the drag, and the drag moved
    /// the button after the one dragged, which had its number by then.
    #[test]
    fn a_drag_while_the_edits_put_off_are_made_moves_no_other_button() {
        let mark = "m1705-dragged";
        let (mut window, menu, _timeline, video, _dir) = deletion_behind_a_chapter(mark);
        let before = places_of(&window, menu);
        let from = window.on_menu_canvas(before[2].1).center();
        let to = from + egui::vec2(0.0, 60.0);
        let _ = window.pass(vec![egui::Event::PointerMoved(from), primary(from, true)]);
        let _ = window.pass(vec![egui::Event::PointerMoved(
            from + egui::vec2(0.0, 20.0),
        )]);
        disccraft_build::slow_group_reads_for_tests(mark, Duration::ZERO);
        let read = Instant::now();
        while disccraft_build::reading_groups(&video) {
            assert!(read.elapsed() < LONGEST_WAIT, "never read");
            let _ = window.pass(vec![egui::Event::PointerMoved(to)]);
            std::thread::sleep(Duration::from_millis(10));
        }
        let held = Instant::now();
        while held.elapsed() < super::HELD_AT_MOST * 3 {
            let _ = window.pass(vec![egui::Event::PointerMoved(to)]);
            std::thread::sleep(Duration::from_millis(20));
        }
        let waited = window.app.put_off.len();
        let _ = window.pass(vec![primary(to, false)]);
        let said = window.app.status.clone();
        until_made(&mut window);
        let mut want = before;
        want.remove(1);
        let words = tlf!(
            "Waiting for {name}: do it again once the edits before it are made.",
            name = format!("{mark}.m2v")
        );
        assert_eq!((waited, said, places_of(&window, menu)), (2, words, want));
    }

    /// M6.1710: a button dragged while the deletion of the button before it waits behind a chapter of a timeline whose GOPs
    /// are read, and they are read on a pass between its first look at the edits and the next (the window held up in
    /// between, as on a busy computer): the edits wait for the pointer to be let go all the same, the drag is not made then
    /// (the status bar says so), and no button moves. That pass made them in the middle of the drag, which ended without
    /// moving the button; once in a whole run of the tests (r183).
    #[test]
    fn edits_whose_files_are_read_in_the_middle_of_a_pass_wait_for_the_drag() {
        let mark = "m1710-read-between";
        let (mut window, menu, _timeline, _video, _dir) = deletion_behind_a_chapter(mark);
        let before = places_of(&window, menu);
        let from = window.on_menu_canvas(before[2].1).center();
        let to = from + egui::vec2(0.0, 60.0);
        let _ = window.pass(vec![egui::Event::PointerMoved(from), primary(from, true)]);
        let _ = window.pass(vec![egui::Event::PointerMoved(
            from + egui::vec2(0.0, 20.0),
        )]);
        disccraft_build::slow_group_reads_for_tests(mark, Duration::ZERO);
        let read = Instant::now();
        while window
            .app
            .put_off
            .front()
            .is_some_and(super::PutOffEdit::waits)
        {
            assert!(read.elapsed() < LONGEST_WAIT, "never read");
            std::thread::sleep(Duration::from_millis(10));
        }
        // (The pass's first look finds the chapter still waiting.)
        LOOKS.with(|looks| looks.borrow_mut().push_back(true));
        let _ = window.pass(vec![egui::Event::PointerMoved(to)]);
        let waited = window.app.put_off.len();
        let _ = window.pass(vec![egui::Event::PointerMoved(to)]);
        let _ = window.pass(vec![primary(to, false)]);
        let said = window.app.status.clone();
        until_made(&mut window);
        let mut want = before;
        want.remove(1);
        let words = tlf!(
            "Waiting for {name}: do it again once the edits before it are made.",
            name = format!("{mark}.m2v")
        );
        assert_eq!((waited, said, places_of(&window, menu)), (2, words, want));
    }

    /// M6.1705: the node of the Properties panel's **Button text:** field, and what it shows.
    fn button_text_field(
        window: &crate::ui_test::Window,
    ) -> Option<(egui::accesskit::NodeId, String)> {
        window
            .told()
            .iter()
            .find(|(_, node)| {
                node.role() == egui::accesskit::Role::TextInput
                    && node.label() == Some("Button text:")
            })
            .map(|(id, node)| (*id, node.value().unwrap_or_default().to_owned()))
    }

    /// M6.1705: chooses the button numbered `button` of the menu `window` shows, and types `typed` after its text in the
    /// Properties panel's **Button text:** field (not committed).
    fn typed_for_button(window: &mut crate::ui_test::Window, button: usize, typed: &str) {
        window.app.selected_buttons = vec![button];
        let _ = window.settle();
        let (field, shown) = button_text_field(window).unwrap();
        window.ask_of(field, egui::accesskit::Action::Focus);
        let _ = window.pass(vec![egui::Event::Text(typed.to_owned())]);
        let _ = window.settle();
        assert_eq!(
            button_text_field(window).map(|(_, now)| now),
            Some(format!("{shown}{typed}"))
        );
    }

    /// M6.1705: a button chosen, its text being typed in the Properties panel, while the deletion of the button before it
    /// waits behind an edit of a timeline whose video's GOPs are read (a chapter): once they are read and the edits made,
    /// the button is still chosen (at its number now), the field keeps the keyboard and what is typed goes into it, and the
    /// arrow keys move it. The number stayed chosen, which was the button after it then: what was typed went into that
    /// one, and the arrow keys moved it.
    #[test]
    fn a_button_chosen_while_an_edit_waits_stays_chosen_once_it_is_made() {
        let mark = "m1705-chosen";
        let (mut window, menu, timeline, _video, _dir) = deletion_behind_a_chapter(mark);
        typed_for_button(&mut window, 2, "XY");
        disccraft_build::slow_group_reads_for_tests(mark, Duration::ZERO);
        until_made(&mut window);
        let chosen = window.app.selected_buttons.clone();
        let _ = window.pass(vec![egui::Event::Text("Z".to_owned())]);
        let _ = window.settle();
        let typed = button_text_field(&window).map(|(_, typed)| typed);
        let _ = window.press(egui::Key::Enter, egui::Modifiers::NONE);
        let _ = window.press(egui::Key::ArrowRight, egui::Modifiers::NONE);
        let places: Vec<(String, u16)> = places_of(&window, menu)
            .into_iter()
            .map(|(label, rect)| (label, rect.x))
            .collect();
        let chapters = window
            .app
            .session
            .project
            .timeline(timeline)
            .map(|made| made.chapters.len());
        assert_eq!(
            (chosen, typed, places, chapters),
            (
                vec![1],
                Some("B2XYZ".to_owned()),
                vec![
                    ("B0".to_owned(), button_x(0)),
                    ("B2XYZ".to_owned(), button_x(2) + 1),
                    ("B3".to_owned(), button_x(3)),
                ],
                Some(2),
            )
        );
    }

    /// M6.1705: the text of a button being typed in the Properties panel while the deletion of the button before it waits
    /// behind an import goes into that button once the import is made (which chooses its asset, so that what is typed goes
    /// in). It went into the button after it, which had its number by then.
    #[test]
    fn a_buttons_text_typed_while_an_import_waits_goes_into_it() {
        let mark = "m1705-typed";
        let (mut window, paths, _dir) = window_of_a_drive_that_does_not_answer(mark, 1);
        let menu = buttons_menu(&mut window, "Main", 4);
        showing_menu(&mut window, menu);
        dropped(&mut window, &paths[0]);
        let deleted = asked(
            &mut window,
            "menu.removeButtons",
            json!({ "menu": menu, "buttons": [1] }),
        );
        assert_eq!(deleted, Err(STILL_READING.to_owned()));
        typed_for_button(&mut window, 2, "XY");
        drive_answers(mark, &paths);
        until_made(&mut window);
        assert_eq!(
            (
                labels_of(&window, menu),
                window.app.session.project.assets.len()
            ),
            (vec!["B0".to_owned(), "B2XY".to_owned(), "B3".to_owned()], 1)
        );
    }
}
