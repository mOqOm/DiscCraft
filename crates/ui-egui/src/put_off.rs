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
//! the control channel sends makes those put off first, waiting for their files, and then itself.
//!
//! M6.1413: the user takes the edit as made, so nothing goes on without it. A save made meanwhile waits in line behind it
//! (the status bar says so) and saves the project with it. Closing the project or DiscCraft, opening or making another, the
//! Build button, Transcode Now and Render wait for every edit put off to be made ([`AfterPutOff`]): a dialog says why, and
//! its Cancel gives up waiting (the edits are still made once their files are read).

use crate::app::DiscCraftApp;
use crate::i18n::{tl, tlf};
use craft_ui::sections::DialogRole;
use std::path::PathBuf;
use std::time::Duration;

/// How soon the window looks again while an edit is put off.
const LOOK_AGAIN: Duration = Duration::from_millis(100);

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

/// An edit put off ([`DiscCraftApp::put_off`]).
pub(crate) struct PutOffEdit {
    /// The files it waits for; none for one that waits in line behind another.
    paths: Vec<PathBuf>,
    /// Makes it: `Err` with the files it needs that are still being read, to wait for them.
    then: Box<dyn FnMut(&mut DiscCraftApp) -> Result<(), Vec<PathBuf>>>,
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
fn reading_name(paths: &[PathBuf]) -> String {
    paths.first().map_or_else(String::new, |path| {
        path.file_name().map_or_else(
            || path.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        )
    })
}

impl DiscCraftApp {
    /// M6.1399: `then` is made once `paths` are read (and those put off before it are made), each time it says what it still
    /// waits for.
    pub(crate) fn put_off(
        &mut self,
        paths: Vec<PathBuf>,
        then: impl FnMut(&mut Self) -> Result<(), Vec<PathBuf>> + 'static,
    ) {
        self.put_off.push_back(PutOffEdit {
            paths,
            then: Box::new(then),
        });
        self.status = reading_words(self.waited_paths());
    }

    /// M6.1399: the command `id` with `params` made once `paths` are read ([`Self::put_off`]).
    pub(crate) fn put_off_command(
        &mut self,
        id: &str,
        params: serde_json::Value,
        paths: Vec<PathBuf>,
    ) {
        let id = id.to_owned();
        self.put_off(paths, move |app| {
            match app.run_command_now(&id, params.clone()) {
                Err(error) if error == disccraft_engine::STILL_READING => {
                    Err(disccraft_build::unread())
                }
                _ => Ok(()),
            }
        });
    }

    /// The files the first edit put off that waits for any waits for (none when none does).
    fn waited_paths(&self) -> &[PathBuf] {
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

    /// M6.1413: `save` made in line behind the edits put off (call it while there are any): what is saved is the project
    /// with them, as the user takes it; the status bar says so meanwhile.
    pub(crate) fn save_after_put_off(&mut self, save: impl FnOnce(&mut Self) + 'static) {
        let mut save = Some(save);
        self.put_off(Vec::new(), move |app| {
            if let Some(save) = save.take() {
                save(app);
            }
            Ok(())
        });
        let name = reading_name(self.waited_paths());
        self.status = tlf!(
            "Reading {name}… The project is saved once it is read.",
            name = name
        );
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
    pub(crate) fn show_put_off_wait(&mut self, ui: &mut egui::Ui) {
        if self.after_put_off.is_none() {
            return;
        }
        let reading = reading_words(self.waited_paths());
        let answer = crate::widgets::dialog("put_off_wait", "DiscCraft")
            .button(tl!("Cancel"), DialogRole::Cancel)
            .show(ui, |ui| {
                ui.set_width(WIDTH);
                ui.label(reading.as_str());
                ui.label(tl!(
                    "The edits made while it is read are made first, then DiscCraft goes on."
                ));
            });
        match answer {
            crate::widgets::DialogAnswer::Open => {}
            crate::widgets::DialogAnswer::Picked(_) | crate::widgets::DialogAnswer::Closed => {
                self.after_put_off = None;
            }
        }
    }

    /// M6.1399: makes the edits put off whose files are read now, in order, each as one Edit ▸ Undo; the window looks again
    /// soon while one is still put off.
    pub(crate) fn poll_put_off(&mut self, ctx: &egui::Context) {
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
    pub(crate) fn make_put_off(&mut self, wait: bool) {
        while let Some(mut edit) = self.put_off.pop_front() {
            // (M6.1416: or still being opened, as a timeline made of the file waits for.)
            if !wait
                && edit.paths.iter().any(|path| {
                    disccraft_build::reading_groups(path) || disccraft_build::warming(path)
                })
            {
                self.put_off.push_front(edit);
                break;
            }
            self.session.begin_undo_group();
            let again = (edit.then)(self);
            self.session.end_undo_group();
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
        // M6.1413: the save waited for them: the file has both, and the project is not changed since.
        let read = disccraft_project::load(&saved).unwrap();
        let timeline = read.timeline(id).unwrap();
        assert_eq!(
            (timeline.name.as_str(), timeline.chapters.len()),
            ("Main", 2)
        );
        assert!(!window.app.session.dirty);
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
    /// Save As…) and the Monitor's step to the next GOP from frame 37: none is made meanwhile, nor saved, and the window goes
    /// on.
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
        // M6.1413: a save meanwhile waits in line behind them (the status bar says so): nothing is written yet.
        let ctx = window.ctx.clone();
        window.app.save_project_to(&ctx, saved, true, None);
        assert!(!saved.exists());
        let saving = tlf!(
            "Reading {name}… The project is saved once it is read.",
            name = "Put off window.mpg"
        );
        assert_eq!(window.app.status, saving);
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
        assert_eq!(window.app.put_off.len(), 4);
        assert_eq!(window.app.status, reading);
        assert!(!saved.exists());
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
}
