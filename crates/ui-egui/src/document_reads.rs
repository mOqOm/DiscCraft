//! M6.694: the layered documents (PSDs) the window needs, read on threads of their own.
//!
//! A large PSD takes PhotoCraft's reader seconds on a busy machine (a small one did too until M9.164,
//! photocraft#19880). Since M6.693 a file is read once while it stays as it is ([`disccraft_photo::prefetch`] keeps
//! what is read); the first read of a file was still the window's to wait for. Now the window's pass does not wait
//! ([`disccraft_photo::NoWait`]): what it draws from a document not read yet (a menu, its layers, a library preview) is
//! drawn when the read is done, and a command that reads a file the user just chose waits for its read here
//! ([`DiscCraftApp::after_reading`]) before it runs, once, as one step to undo.
//!
//! M6.1367: so does what the user asks to be checked now (Check Project, Refresh Usage, the check before a build)
//! while what is worked out of the project's videos on threads of their own is not known yet: whether H.264 goes on a
//! Blu-ray as it is, an MPEG-2 video's GOPs ([`DiscCraftApp::after_looking`]).

use std::path::PathBuf;
use std::time::Duration;

use crate::app::DiscCraftApp;
use crate::i18n::tlf;

/// How soon the window looks again while a document is being read.
const LOOK_AGAIN: Duration = Duration::from_millis(100);

/// What waits for its documents to be read ([`DiscCraftApp::after_reading`]).
pub(crate) struct PendingRead {
    /// The documents.
    paths: Vec<PathBuf>,
    /// What runs once they are read.
    then: Box<dyn FnOnce(&mut DiscCraftApp)>,
    /// M6.1725: whether it waits for what is worked out of the project's videos ([`DiscCraftApp::after_looking`]), and runs
    /// waiting for it: what waits for documents alone ([`DiscCraftApp::after_reading`]) runs as it would have at once.
    looks: bool,
}

/// Asks the window to look again soon while a document is being read on a thread of its own (dropped at the end of
/// the pass: a read the pass started is looked for too).
pub(crate) struct AgainWhileReading(pub(crate) egui::Context);

impl Drop for AgainWhileReading {
    fn drop(&mut self) {
        // (M6.1367: and while what is worked out of a video is not known: what was drawn without it is drawn again.)
        if disccraft_photo::any_reading() || disccraft_build::any_still_looked_at() {
            self.0.request_repaint_after(LOOK_AGAIN);
        }
    }
}

/// Whether a command that takes `path` reads it with PhotoCraft: a layered document or a picture (the slow reads;
/// vector drawings are rendered, not read so).
fn read_by_photocraft(path: &std::path::Path) -> bool {
    disccraft_project::AssetKind::guess_from_path(path) == disccraft_project::AssetKind::Image
        && !disccraft_photo::is_svg(path)
}

impl DiscCraftApp {
    /// Runs `then` once the layered documents and pictures among `paths` are read: at once when they are (or the window waits
    /// for reads: the headless test window), else after their reads, started now on threads of their own, while the
    /// window goes on ("Reading …" in the status bar). A read that fails is not waited for again: `then` runs and its
    /// command says what is wrong with the file.
    pub(crate) fn after_reading(
        &mut self,
        paths: Vec<PathBuf>,
        then: impl FnOnce(&mut Self) + 'static,
    ) {
        let paths: Vec<PathBuf> = paths
            .into_iter()
            .filter(|path| read_by_photocraft(path) && !disccraft_photo::is_read(path))
            .collect();
        if self.wait_reads || paths.is_empty() {
            then(self);
            return;
        }
        for path in &paths {
            disccraft_photo::prefetch(path);
        }
        if let Some(first) = paths.first() {
            let name = first.file_name().map_or_else(
                || first.display().to_string(),
                |name| name.to_string_lossy().into_owned(),
            );
            self.status = tlf!("Reading {name}…", name = name);
        }
        self.pending_reads.push(PendingRead {
            paths,
            then: Box::new(then),
            looks: false,
        });
    }

    /// M6.1367: runs `then` once what is worked out of `project`'s videos on threads of their own is known
    /// ([`disccraft_build::still_looked_at`]: whether H.264 goes on a Blu-ray as it is, an MPEG-2 video's GOPs): at once when it
    /// is (or the window waits: the headless test window), else when it is, while the window goes on ("Reading …" in the status
    /// bar). What the user asks to be checked now waits so: the check, the estimate and the check before a build are the
    /// project's as it plays then, not what the window takes them for until it is known.
    pub(crate) fn after_looking(&mut self, then: impl FnOnce(&mut Self) + 'static) {
        let paths = if self.wait_reads {
            Vec::new()
        } else {
            disccraft_build::still_looked_at(&self.session.project)
        };
        if paths.is_empty() {
            let _wait = disccraft_build::NoWait::begin(false);
            then(self);
            return;
        }
        if let Some(first) = paths.first() {
            let name = first.file_name().map_or_else(
                || first.display().to_string(),
                |name| name.to_string_lossy().into_owned(),
            );
            self.status = tlf!("Reading {name}…", name = name);
        }
        self.pending_reads.push(PendingRead {
            paths,
            then: Box::new(then),
            looks: true,
        });
    }

    /// Runs what waited for its documents once they are read (or their reads ended without them). M6.1367: and for what is
    /// worked out of its videos ([`Self::after_looking`]).
    pub(crate) fn poll_reads(&mut self) {
        if self.pending_reads.is_empty() {
            return;
        }
        let pending = std::mem::take(&mut self.pending_reads);
        let (done, waiting): (Vec<PendingRead>, Vec<PendingRead>) =
            pending.into_iter().partition(|read| {
                read.paths.iter().all(|path| {
                    (disccraft_photo::is_read(path) || !disccraft_photo::is_reading(path))
                        && !disccraft_build::file_still_looked_at(path)
                })
            });
        self.pending_reads = waiting;
        // M6.775: what runs now waits for a document that is not kept any more (more of them than are kept, or others
        // read meanwhile): it runs once, and "still being read" would be its end. (M6.1367: and for what is worked out of
        // a video, which is known by now, or is of a file changed meanwhile.)
        let _wait = disccraft_photo::NoWait::begin(false);
        for read in done {
            // M6.1725: not what waited for documents alone, which runs as the pass does (as at once): an import of files
            // dropped with a PSD read all of a program stream for whether its sound plays on after its pictures, and all of
            // a transport stream for whether its sound moved, on the window's thread, which an import made at once leaves to
            // threads of their own (the marks are given once they are known: `settle_sound_marks`).
            let _wait_media = read.looks.then(|| disccraft_build::NoWait::begin(false));
            // M6.697: what waited for its documents is one Edit ▸ Undo, as it would have been at once.
            self.session.begin_undo_group();
            (read.then)(self);
            self.session.end_undo_group();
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

    use std::time::{Duration, Instant};

    use disccraft_photo::PsdLayer;

    /// A 1920 x 1080 menu PSD of 20 layers (two button groups with their highlight layers) at `path`.
    fn write_menu_psd(path: &std::path::Path, shade: u8) {
        let (width, height) = (1920_u32, 1080_u32);
        let plane = |value: u8| vec![value; (width * height * 4) as usize];
        let mut layers = vec![PsdLayer::Raster {
            name: "Background".to_owned(),
            rgba: plane(shade),
            visible: true,
        }];
        for button in 0..2_u32 {
            let mut children = Vec::new();
            for part in 0..8_u32 {
                let mut rgba = vec![0_u8; (width * height * 4) as usize];
                let (left, top) = (100 + button * 900 + part * 40, 700 + part * 20);
                for y in top..top + 30 {
                    for x in left..left + 200 {
                        let at = ((y * width + x) * 4) as usize;
                        rgba[at..at + 4].copy_from_slice(&[255, 255, 255, 255]);
                    }
                }
                let name = if part == 0 {
                    "(=1) Highlight".to_owned()
                } else {
                    format!("Part {part}")
                };
                children.push(PsdLayer::Raster {
                    name,
                    rgba,
                    visible: true,
                });
            }
            layers.push(PsdLayer::Group {
                name: format!("(+) Button {}", button + 1),
                id: None,
                children,
            });
        }
        disccraft_photo::write_layered_psd(path, width, height, &layers).unwrap();
    }

    /// The window's passes while `path` is read, until `done`: how many passes ran, and how many of them ended before
    /// the file was read (a pass that waited for the read ends after it: M9.139, counted, not timed, as a busy machine
    /// makes a pass slow without its waiting).
    fn passes_until(
        window: &mut crate::ui_test::Window,
        path: &std::path::Path,
        done: impl Fn(&crate::ui_test::Window) -> bool,
    ) -> (usize, usize) {
        let started = Instant::now();
        let (mut passes, mut before_read) = (0, 0);
        while !done(window) {
            assert!(
                started.elapsed() < disccraft_test_support::LONGEST_WAIT,
                "{}",
                window.app.status
            );
            let _ = window.pass(Vec::new());
            passes += 1;
            if !disccraft_photo::is_read(path) {
                before_read += 1;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        (passes, before_read)
    }

    /// Small PSDs in `dir`, `count` of them.
    fn many_psds(dir: &disccraft_test_support::TempDir, count: usize) -> Vec<std::path::PathBuf> {
        let layers = [PsdLayer::Raster {
            name: "Background".to_owned(),
            rgba: vec![90; 8 * 8 * 4],
            visible: true,
        }];
        (0..count)
            .map(|number| {
                let path = dir.join(format!("{number}.psd"));
                disccraft_photo::write_layered_psd(&path, 8, 8, &layers).unwrap();
                path
            })
            .collect()
    }

    /// Draws the menu's picture by passes that do not wait for its documents, as the window does; `between` runs after
    /// each pass that found one still being read, once no document of `dir` is being read.
    fn draw(
        window: &mut crate::ui_test::Window,
        menu: disccraft_project::MenuId,
        paths: &[std::path::PathBuf],
        between: impl Fn(),
    ) {
        let menu = window.app.session.project.menu(menu).unwrap().clone();
        let hash = window.app.picture_hash(&menu);
        let ctx = egui::Context::default();
        let started = Instant::now();
        loop {
            {
                let _pass = disccraft_photo::NoWait::begin(true);
                window.app.render_menu_texture(&ctx, &menu, hash);
            }
            if !window.app.menu_texture_reading {
                break;
            }
            while paths.iter().any(|path| disccraft_photo::is_reading(path)) {
                assert!(
                    started.elapsed() < disccraft_test_support::LONGEST_WAIT,
                    "never read"
                );
                std::thread::sleep(Duration::from_millis(5));
            }
            between();
            assert!(
                started.elapsed() < disccraft_test_support::LONGEST_WAIT,
                "never drawn"
            );
        }
        assert!(window.app.menu_texture.is_some());
    }

    /// A menu with `paths` on it.
    fn menu_of(
        window: &mut crate::ui_test::Window,
        paths: &[std::path::PathBuf],
    ) -> disccraft_project::MenuId {
        let menu = window.app.session.project.add_menu(None).unwrap();
        let graphics: Vec<serde_json::Value> = paths
            .iter()
            .zip(0..)
            .map(|(path, number)| {
                let asset = window.run("asset.import", serde_json::json!({ "path": path }));
                serde_json::json!({
                    "rect": { "x": number * 10, "y": 0, "w": 8, "h": 8 },
                    "kind": { "image": { "asset": asset["asset"] } },
                })
            })
            .collect();
        let placed = serde_json::json!({ "menu": menu.0, "graphics": graphics });
        let _ = window.run("menu.placeLayers", placed);
        menu
    }

    /// M6.775: a menu with many PSDs on it (more than the 16 that were kept) is drawn by passes that do not wait for
    /// them, and so is one whose documents do not stay (larger together than is kept).
    #[test]
    fn a_menu_of_more_documents_than_are_kept_is_drawn() {
        let dir = disccraft_test_support::TempDir::new("many-on-a-menu").unwrap();
        let paths = many_psds(&dir, 24);
        let mut window = crate::ui_test::Window::new();
        let menu = menu_of(&mut window, &paths);
        disccraft_photo::let_go_for_tests("many-on-a-menu");
        draw(&mut window, menu, &paths, || {});

        let dir = disccraft_test_support::TempDir::new("none-stays").unwrap();
        let paths = many_psds(&dir, 3);
        let menu = menu_of(&mut window, &paths);
        window.app.menu_texture = None;
        draw(&mut window, menu, &paths, || {
            disccraft_photo::let_go_for_tests("none-stays");
        });
    }

    /// M6.775: what waited for its documents reads the ones that are not kept any more when its turn comes.
    #[test]
    fn documents_let_go_meanwhile_are_read_again() {
        let dir = disccraft_test_support::TempDir::new("gone-meanwhile").unwrap();
        let paths = many_psds(&dir, 2);
        let mut window = crate::ui_test::Window::new();
        window.app.wait_reads = false;
        let heard = std::rc::Rc::new(std::cell::RefCell::new(None));
        let says = std::rc::Rc::clone(&heard);
        window.app.after_reading(paths.clone(), move |_| {
            disccraft_photo::let_go_for_tests("gone-meanwhile");
            let unread: Vec<String> = paths
                .iter()
                .filter_map(|path| disccraft_photo::load_image(path).err())
                .map(|error| error.to_string())
                .collect();
            *says.borrow_mut() = Some(unread);
        });
        let started = Instant::now();
        while heard.borrow().is_none() {
            assert!(
                started.elapsed() < disccraft_test_support::LONGEST_WAIT,
                "{}",
                window.app.status
            );
            let _ = window.pass(Vec::new());
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(heard.borrow().as_deref(), Some(&[][..]));
    }

    /// M6.694: File ▸ Import ▸ Menu… with a PSD that takes 6 s to read: the window goes on (no pass waits for the
    /// read), says it is reading the file, and makes the menu once the file is read, once, as the import did before
    /// (M6.697: one step to undo, the menu with the title button and First Play when they were not set).
    #[test]
    fn a_menu_is_imported_while_the_window_goes_on() {
        let dir = disccraft_test_support::TempDir::new("read-import").unwrap();
        let path = dir.join("Slow menu.psd");
        write_menu_psd(&path, 40);
        let mut window = crate::ui_test::Window::new();
        // The first passes of a window set it up (fonts, layout): not what is measured.
        for _ in 0..3 {
            let _ = window.pass(Vec::new());
        }
        window.app.wait_reads = false;
        const READ: Duration = Duration::from_secs(6);
        disccraft_photo::slow_reads_for_tests("Slow menu.psd", READ);
        let asked = Instant::now();
        window
            .app
            .import_menu_path_after_read(crate::menu_commands::MenuImport::Menu, &path);
        let asking = asked.elapsed();
        assert!(
            window.app.status.contains("Slow menu.psd"),
            "{}",
            window.app.status
        );
        assert!(window.app.session.project.menus.is_empty(), "not yet");
        let (passes, before_read) = passes_until(&mut window, &path, |window| {
            !window.app.session.project.menus.is_empty()
        });
        disccraft_photo::slow_reads_for_tests("Slow menu.psd", Duration::ZERO);
        assert!(asking < READ, "the answer did not wait: {asking:?}");
        assert!(
            passes > 3,
            "the window went on while the file was read: {passes} passes"
        );
        // No pass waited for the read: passes ended while the file (6 s to read) was still being read. A pass that
        // waited would have ended after the read, and so would every pass after it (M9.139: not timed, as a pass of a
        // busy test binary took 9.7 s without waiting).
        assert!(
            before_read >= 2,
            "no pass waited for the read: {before_read} of {passes} passes ended before it"
        );
        assert_eq!(window.app.session.project.menus.len(), 1);
        assert!(
            window.app.pending_reads.is_empty(),
            "nothing waits any more"
        );
        // Once: the passes after it make no second menu.
        for _ in 0..5 {
            let _ = window.pass(Vec::new());
        }
        assert_eq!(window.app.session.project.menus.len(), 1);
        let menu = *window.app.session.project.menus.keys().next().unwrap();
        assert_eq!(
            window.app.session.project.settings.first_play,
            disccraft_project::Link::Menu {
                id: menu,
                button: None
            },
            "as File ▸ Import ▸ Menu… did: the first menu plays first"
        );
    }

    /// M6.694: the menu viewer's picture of a menu whose PSD changed (Edit in PhotoCraft wrote it) is not waited for
    /// in the window's pass: the picture before stays, no error is said, and the new one is drawn once the file is
    /// read on its own thread.
    #[test]
    fn a_changed_menu_psd_is_drawn_once_read() {
        let dir = disccraft_test_support::TempDir::new("read-redraw").unwrap();
        let path = dir.join("Edited menu.psd");
        write_menu_psd(&path, 40);
        let mut window = crate::ui_test::Window::new();
        let made = window.run("menu.import", serde_json::json!({ "path": path }));
        let id = disccraft_project::MenuId(made["menu"].as_u64().unwrap());
        let menu = window.app.session.project.menu(id).unwrap().clone();
        let hash = window.app.picture_hash(&menu);
        let ctx = egui::Context::default();
        window.app.render_menu_texture(&ctx, &menu, hash);
        assert!(window.app.menu_texture.is_some(), "the menu is drawn");
        // Edit in PhotoCraft saves it (another picture, a later time).
        std::thread::sleep(Duration::from_millis(1100));
        write_menu_psd(&path, 120);
        disccraft_photo::slow_reads_for_tests("Edited menu.psd", Duration::from_secs(6));
        let status = window.app.status.clone();
        {
            let _pass = disccraft_photo::NoWait::begin(true);
            window.app.render_menu_texture(&ctx, &menu, hash);
        }
        // The pass did not wait: it ended before the file (6 s to read) was read (M9.139: seen, not timed).
        assert!(
            !disccraft_photo::is_read(&path),
            "the pass did not wait for the read"
        );
        assert!(window.app.menu_texture_reading, "drawn again later");
        assert!(
            window.app.menu_texture.is_some(),
            "the picture before stays"
        );
        assert_eq!(window.app.status, status, "no error is said");
        assert!(window.app.menu_texture_due(hash), "looked at again");
        // The read started with its 6 s; the reads after it (below) do not wait.
        disccraft_photo::slow_reads_for_tests("Edited menu.psd", Duration::ZERO);
        // M6.720: the other tests of this binary read big documents at the same time, and the cache of read
        // documents (512 MB; this one is some 180 MB) may let this one go between its read and the pass: the pass
        // then starts its read again, as the window does, and draws the picture once that read is done. M6.1330: it
        // may go before the test looks at it too, and the test then waited for a read nobody started again ("the read
        // ends", under the load of every test at once). It waits for the read to end, not for the file to stay read,
        // and here the file is let go each time once its first read ends, as the others' reads may.
        let started = Instant::now();
        while disccraft_photo::is_reading(&path) {
            assert!(
                started.elapsed() < disccraft_test_support::LONGEST_WAIT,
                "the read ends"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        disccraft_photo::let_go_for_tests("Edited menu.psd");
        loop {
            {
                let _pass = disccraft_photo::NoWait::begin(true);
                window.app.render_menu_texture(&ctx, &menu, hash);
            }
            if !window.app.menu_texture_reading {
                break;
            }
            while disccraft_photo::is_reading(&path) {
                assert!(
                    started.elapsed() < disccraft_test_support::LONGEST_WAIT,
                    "the read ends"
                );
                std::thread::sleep(Duration::from_millis(20));
            }
            assert!(
                started.elapsed() < disccraft_test_support::LONGEST_WAIT,
                "drawn from the read file"
            );
        }
        assert!(!window.app.menu_texture_due(hash));
    }

    /// The window's passes until `done`, while what is worked out of the video at `path` on a thread of its own takes its
    /// time: how many passes ran, and how many of them ended while it was not known yet (as [`passes_until`]). Once `enough`
    /// of them have, the test lets it be worked out (it waits until then: as long as a long file on a busy machine takes).
    fn passes_while_looked_into(
        window: &mut crate::ui_test::Window,
        path: &std::path::Path,
        enough: usize,
        done: impl Fn(&crate::ui_test::Window) -> bool,
    ) -> (usize, usize) {
        let started = Instant::now();
        let (mut passes, mut before_known) = (0, 0);
        while !done(window) {
            assert!(
                started.elapsed() < disccraft_test_support::LONGEST_WAIT,
                "{}",
                window.app.status
            );
            let _ = window.pass(Vec::new());
            passes += 1;
            if disccraft_build::file_still_looked_at(path) {
                before_known += 1;
                if before_known == enough {
                    disccraft_build::slow_h264_looks_for_tests("Slow look", Duration::ZERO);
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        (passes, before_known)
    }

    /// M6.1367: H.264 imported for a Blu-ray, whose check of whether it goes on the disc as it is (all of its pictures may
    /// be read for it) takes its time, as a long file's on a busy machine: no pass of the window waits for it, nor a chapter
    /// added meanwhile. Check Project waits for it while the window goes on ("Reading …"), then checks; the Project Preview
    /// plays its footage saying it is finding out whether the build transcodes it, then that it is the disc's picture.
    /// (Before, the commands that asked waited until it was known: the window stood still.)
    #[test]
    fn the_window_goes_on_while_h264_is_looked_into() {
        use crate::i18n::tl;
        use crate::preview_playback::DiscPicture;
        use serde_json::json;
        let Some(ffmpeg) = disccraft_test_support::ffmpeg() else {
            eprintln!("ffmpeg not found; skipping");
            return;
        };
        let dir = disccraft_test_support::TempDir::new("h264-look").unwrap();
        // 20 seconds of 1080p23.976 High profile H.264 in MP4 (it plays in the preview until it is known): a 1080p23.976
        // title takes it as it is.
        let video = dir.join("Slow look.mp4");
        let made = std::process::Command::new(&ffmpeg)
            .args(["-v", "error", "-nostdin", "-y", "-f", "lavfi", "-i"])
            .arg("testsrc2=size=1920x1080:rate=24000/1001:duration=20")
            .args([
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-profile:v",
                "high",
            ])
            .args(["-level", "4.1", "-pix_fmt", "yuv420p", "-b:v", "2M"])
            .args([
                "-x264-params",
                "bframes=2:keyint=24:vbv-maxrate=20000:vbv-bufsize=20000",
            ])
            .arg(&video)
            .status();
        if !made.is_ok_and(|status| status.success()) {
            eprintln!("ffmpeg cannot make H.264 (no libx264?); skipping");
            return;
        }
        let mut window = crate::ui_test::Window::new();
        // The first passes of a window set it up (fonts, layout): not what is measured.
        for _ in 0..3 {
            let _ = window.pass(Vec::new());
        }
        window.app.wait_reads = false;
        window.app.wait_refresh = false;
        // (Until the test lets it be worked out; this long at the most, against a hang.)
        const LOOK: Duration = disccraft_test_support::LONGEST_WAIT;
        disccraft_build::slow_h264_looks_for_tests("Slow look", LOOK);

        // Set up as from the window's menus, whose commands do not wait for it.
        let asked = Instant::now();
        let film = {
            let _no_wait = disccraft_build::NoWait::begin(true);
            let _ = window.run("disc.setKind", json!({ "kind": "bluRay" }));
            window.app.session.project.settings.bd_video = disccraft_project::BdVideo::Hd1080p23;
            let asset = window.run("asset.import", json!({ "path": video }))["asset"].clone();
            let film = window.run("timeline.create", json!({ "asset": asset }))["timeline"].clone();
            let _ = window.run(
                "nav.setFirstPlay",
                json!({ "target": { "timeline": film, "chapter": 0 } }),
            );
            let second = window.app.session.project.settings.frame_rate().tick_of(24);
            let _ = window.run(
                "timeline.addChapter",
                json!({ "timeline": film, "time": second.0 }),
            );
            disccraft_project::TimelineId(film.as_u64().unwrap())
        };
        let asking = asked.elapsed();
        assert!(
            disccraft_build::file_still_looked_at(&video),
            "it is still being looked into"
        );
        assert!(asking < LOOK, "nothing waited for it: {asking:?}");
        let chapters = window
            .app
            .session
            .project
            .timeline(film)
            .map(|timeline| timeline.chapters.len());
        assert_eq!(chapters, Some(2), "the chapter was added");
        window.app.select(crate::app::Selection::Timeline(film));

        // Check Project: once it is known, with the window going on meanwhile.
        let ctx = window.ctx.clone();
        window.app.check_project(&ctx);
        assert!(
            window.app.status.contains("Slow look.mp4"),
            "{}",
            window.app.status
        );
        let (passes, before_known) = passes_while_looked_into(&mut window, &video, 5, |window| {
            window.app.pending_reads.is_empty()
        });
        assert!(
            before_known >= 5,
            "no pass waited for it: {before_known} of {passes} passes ended before it was known"
        );
        // (M6.1376: the check is then worked out off the window's thread, as after an edit.)
        window.app.finish_refresh(true);
        assert_eq!(window.app.status, tl!("Check updated"));

        // The Project Preview, while it is not known again (as by a program started again without the media cache): it
        // says it is finding out until it is known.
        disccraft_build::slow_h264_looks_for_tests("Slow look", LOOK);
        disccraft_build::forget_h264_looks_for_tests("Slow look");
        {
            let _no_wait = disccraft_build::NoWait::begin(true);
            window.app.open_project_preview(json!({}));
        }
        let picture = |window: &crate::ui_test::Window| {
            window
                .app
                .preview_playback
                .as_ref()
                .map(|playback| playback.disc_picture)
        };
        let checking = tl!("Finding out whether the build transcodes it…");
        let (passes, before_known) = passes_while_looked_into(&mut window, &video, 5, |window| {
            // (Its first passes start it.)
            let started = window.app.preview_playback.is_some();
            assert!(
                !started
                    || !disccraft_build::file_still_looked_at(&video)
                    || matches!(picture(window), Some(DiscPicture::Checking(..)))
                        && window.app.status == checking,
                "{:?} {}",
                picture(window),
                window.app.status
            );
            matches!(picture(window), Some(DiscPicture::Disc))
                && !disccraft_build::file_still_looked_at(&video)
        });
        assert!(
            before_known >= 5,
            "no pass waited for it: {before_known} of {passes} passes ended before it was known"
        );
        assert_eq!(window.app.status, tl!("The disc's picture"));
    }
}
