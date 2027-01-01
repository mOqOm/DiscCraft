//! M6.1528: the Project Preview goes on over its joins without a break, as the Monitor does over a timeline's clips: what comes
//! next by itself (the next entry of a chapter playlist, where an end action leads, a motion menu again) is made ready before
//! what plays ends, and is not seen or heard when something else comes. ffmpeg makes the videos; those are skipped without it.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![allow(clippy::indexing_slicing)]

use crate::app::Selection;
use crate::audio_out::written::{self, Written};
use crate::monitor::RemoteKey;
use crate::ui_test::Window;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::SeqCst;
use std::time::{Duration, Instant};

/// `frames` frames (at 48 kHz) of a square wave as loud as `loud`, mono: it is never 0.
fn sound(path: &Path, frames: u32, loud: f64) -> PathBuf {
    let bytes = frames * 2;
    let mut wav = b"RIFF".to_vec();
    wav.extend((36 + bytes).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16_u32.to_le_bytes());
    wav.extend([1, 0, 1, 0]);
    wav.extend(48_000_u32.to_le_bytes());
    wav.extend(96_000_u32.to_le_bytes());
    wav.extend([2, 0, 16, 0]);
    wav.extend(b"data");
    wav.extend(bytes.to_le_bytes());
    // `as`: within a sample.
    let level = (loud * 32_767.0) as i16;
    let wave =
        (0..frames).flat_map(|at| if at / 48 % 2 == 0 { level } else { -level }.to_le_bytes());
    wav.extend(wave);
    std::fs::write(path, wav).unwrap();
    path.to_path_buf()
}

/// M6.1576: how long the preview may take to come where a test waits for it before it says where it is and where every thread is
/// ([`Disc::until`]): far more than it ever took (a few seconds on a busy computer).
const STUCK: Duration = Duration::from_secs(60);

/// M6.1576: how long the preview may stand stopped (no title, no menu, nothing playing, nothing ending) while a test waits for it to
/// come somewhere ([`Disc::until`]): it comes there no more, and the test fails at once with where it is. (Once on a busy
/// computer, it had played to its end and stopped while this thread was away, and the test waited 600 s for what had gone by.)
const GONE_BY: Duration = Duration::from_secs(10);

/// M6.1576: how long the preview stands stopped before [`Disc::until_or_over`] takes it to be over (a moment: a title goes on to
/// the next in one pass).
const OVER: Duration = Duration::from_millis(500);

/// Frames of sound of so many pictures.
fn pictures(count: u32) -> u32 {
    count * 8_008 / 5
}

/// The sounds: of the first film, of the second, and of the menu and the slideshow.
const QUIET: f64 = 0.1;
const LOUD: f64 = 0.5;
const LOUDEST: f64 = 0.9;

/// Two films of 60 pictures with a sound of their own, the first with chapters 20 pictures apart, and a menu with a button to
/// each.
struct Disc {
    window: Window,
    dir: disccraft_test_support::TempDir,
    films: [Value; 2],
    menu: Value,
    device: Written,
    /// The longest from one look at the preview to the next, seconds ([`Self::until`]).
    held: f64,
}

impl Drop for Disc {
    fn drop(&mut self) {
        written::open_on(None);
    }
}

impl Disc {
    /// `None` without ffmpeg.
    fn new(name: &str, kind: &str) -> Option<Self> {
        let Some(ffmpeg) = disccraft_test_support::ffmpeg() else {
            eprintln!("ffmpeg not found; skipping");
            return None;
        };
        let dir = disccraft_test_support::TempDir::new(name).unwrap();
        // (M6.1652: a GOP every 10 pictures, on the chapters' pictures 20 and 40: as in Encore CS6, a chapter goes to a
        // GOP of an MPEG-2 file that is converted too, and with 15 they went to 15 and 30.)
        let film = dir.join("film.m2v");
        let video = super::trimmed_play_tests::video_of_gops(&ffmpeg, &film, 2, false, 10);
        let mut window = Window::new();
        window.app.language = crate::i18n::Language::En;
        window.app.build_path = dir.join("disc").to_string_lossy().into_owned();
        let _ = window.run("disc.setKind", json!({ "kind": kind }));
        let video = window.run("asset.import", json!({ "path": video }))["asset"].clone();
        let films = [("quiet.wav", QUIET), ("loud.wav", LOUD)].map(|(name, loud)| {
            let sound = sound(&dir.join(name), pictures(60), loud);
            let sound = window.run("asset.import", json!({ "path": sound }))["asset"].clone();
            let film = window.run("timeline.create", json!({ "asset": video }))["timeline"].clone();
            let track = json!({ "timeline": film, "asset": sound });
            let _ = window.run("timeline.addAudioTrack", track);
            film
        });
        let tick = window.app.session.project.settings.frame_rate();
        for picture in [20, 40] {
            let time = tick.tick_of(picture).0;
            let _ = window.run(
                "timeline.addChapter",
                json!({ "timeline": films[0], "time": time }),
            );
        }
        let menu = window.run("menu.create", json!({ "name": "Main" }))["menu"].clone();
        for film in &films {
            let play = json!({ "menu": menu, "label": "Play", "target": { "timeline": film, "chapter": 0 } });
            let _ = window.run("menu.addButton", play);
        }
        for start in ["nav.setFirstPlay", "nav.setTitleRemote"] {
            let first = json!({ "target": { "menu": menu, "button": null } });
            let _ = window.run(start, first);
        }
        let _ = window.settle_media();
        Some(Self {
            window,
            dir,
            films,
            menu,
            device: Written::default(),
            held: 0.0,
        })
    }

    fn end_action(&mut self, target: Value) {
        let film = self.films[0].clone();
        let _ = self.window.run(
            "timeline.setEndAction",
            json!({ "timeline": film, "target": target }),
        );
    }

    /// The menu moves for a second, with a sound of its own; with `video`, over the film's pictures and from a loop point 10
    /// pictures in.
    fn make_it_move(&mut self, video: bool) {
        let menu = self.menu.clone();
        let tune = sound(&self.dir.join("tune.wav"), pictures(30), LOUDEST);
        let run = |window: &mut Window, command: &str, params: Value| window.run(command, params);
        let window = &mut self.window;
        let tune = run(window, "asset.import", json!({ "path": tune }))["asset"].clone();
        let _ = run(
            window,
            "menu.setAudio",
            json!({ "menu": menu, "asset": tune }),
        );
        if video {
            let film = self.dir.join("film.m2v");
            let film = run(window, "asset.import", json!({ "path": film }))["asset"].clone();
            let film = json!({ "menu": menu, "video": film, "seconds": 1 });
            let _ = run(window, "menu.setBackground", film);
            let from = json!({ "menu": menu, "timecode": "00;00;00;10" });
            let _ = run(window, "menu.setLoopPoint", from);
        }
    }

    /// Renders the menu (of the project as it is: any change is another menu's file).
    fn render_menu(&mut self) {
        let app = &self.window.app;
        let options = app.cache_options().unwrap();
        let what = disccraft_build::Render::MotionMenus(None);
        let project = &app.session.project;
        let made = disccraft_build::render(project, &options, what, &mut |_, _| {});
        assert_eq!(made, Ok(1));
    }

    fn menu_does(&mut self, command: &str, name: &str, value: Value) {
        let menu = self.menu.clone();
        let _ = self
            .window
            .run(command, json!({ "menu": menu, name: value }));
    }

    /// Previews from `from`, on an output of its own.
    fn preview(&mut self, from: Value) {
        self.settle_refresh();
        // (M6.1643: with the buffer chosen for it.)
        self.device = Written {
            buffer: self.device.buffer,
            ..Written::default()
        };
        written::open_on(Some(&self.device));
        self.window.app.open_project_preview(from);
        assert!(
            self.window.app.project_preview.is_some(),
            "{}",
            self.window.app.status
        );
    }

    /// M6.1710: passes until what the edits before left to work out (the estimate, the check, the transcode status: after the
    /// files they added are read) is worked out, at most `LONGEST_WAIT`. The test window waits for it in the pass it starts in
    /// (`wait_refresh`), which the window on screen does not: in the preview after it, a Blu-ray disc's estimate with a menu
    /// that moves with a sound of its own (whose plays it makes to know their size) held up a pass for 4 to 17 s, from just
    /// after the title began; and once in a whole run of the tests, on a busy computer, as the menu played, whose sound
    /// stopped for 9 s, as nothing came after it.
    fn settle_refresh(&mut self) {
        let started = Instant::now();
        let due = |app: &crate::DiscCraftApp| {
            app.usage_dirty || app.check_dirty || app.transcode_dirty || app.refresh_job.is_some()
        };
        while due(&self.window.app) && started.elapsed() < disccraft_test_support::LONGEST_WAIT {
            let _ = self.window.pass(Vec::new());
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(
            !due(&self.window.app),
            "still to work out: {}",
            self.window.app.status
        );
    }

    /// The preview goes on until `there`.
    fn until(&mut self, there: impl Fn(&Window) -> bool) {
        let _ = self.waits(disccraft_test_support::LONGEST_WAIT, false, there);
    }

    /// M6.1576: the preview goes on until `there`, within `limit`, or until it has stopped ([`OVER`]): whether it came there. For
    /// a test that looks at what was heard afterwards ([`heard_as`]), which tells whether it was right: this thread may be away
    /// while the preview goes past where it waits for it, to its end (once on a busy computer, 1.53 s, while the second title
    /// went past its first second to its end; the test waited for good).
    fn until_or_over(&mut self, limit: Duration, there: impl Fn(&Window) -> bool) -> bool {
        self.waits(limit, true, there)
    }

    /// Up to `there` (`true`), within `limit` (M6.1576: for one that stood still for good, a test fails in time); with `over`,
    /// or until the preview has stopped (`false`).
    fn waits(&mut self, limit: Duration, over: bool, there: impl Fn(&Window) -> bool) -> bool {
        let started = Instant::now();
        let mut looked = Instant::now();
        let mut told = false;
        let mut stopped: Option<Instant> = None;
        loop {
            let done = there(&self.window);
            // (M6.1568: from one look to the next, as this thread may be held up between the passes too: once for 0.9 s on a
            // busy computer, where a menu's time could not go by.)
            self.held = self.held.max(looked.elapsed().as_secs_f64());
            looked = Instant::now();
            if done {
                return true;
            }
            stopped = stopped.filter(|_| self.has_stopped());
            if stopped.is_none() && self.has_stopped() {
                stopped = Some(Instant::now());
            }
            if over && stopped.is_some_and(|stopped| stopped.elapsed() >= OVER) {
                return false;
            }
            assert!(
                stopped.is_none_or(|stopped| stopped.elapsed() < GONE_BY),
                "gone by: the preview stopped {} s ago: {}\n{}",
                GONE_BY.as_secs(),
                self.where_it_is(),
                crate::ui_test::threads_now("gone by")
            );
            // (M6.1576: one that is not there long after it should be says where the preview and every thread are, and goes on
            // waiting: whether it comes there late, and where it was held up.)
            if !told && started.elapsed() > STUCK {
                told = true;
                let why = format!("not there after {} s", STUCK.as_secs());
                eprintln!(
                    "{}: {}\n{}",
                    why,
                    self.where_it_is(),
                    crate::ui_test::threads_now(&why)
                );
            }
            // (M6.1568: with where the preview is, for one that never came there: a chapter's end action, once on a busy
            // computer.)
            assert!(
                started.elapsed() < limit,
                "never there: {}\n{}",
                self.where_it_is(),
                crate::ui_test::threads_now("never there")
            );
            let _ = self.window.pass(Vec::new());
            assert!(self.device.played.lock().unwrap().open <= 1);
            std::thread::sleep(Duration::from_millis(3));
        }
    }

    /// Where the preview is (M6.1568), and (M6.1576) its playback ([`crate::DiscCraftApp::preview_told`]) and the longest this
    /// thread was away.
    fn where_it_is(&self) -> String {
        let behind = self.device.played.try_lock().map(|played| played.behind);
        format!(
            "the preview {:?} at {:?}, title {:?}, menu {:?}, next ready {:?}, fell behind {:?}, the longest between two looks \
             {:.2} s; {}",
            self.window.app.preview.label,
            self.window.app.preview_position(),
            title(&self.window),
            self.window.app.preview.menu,
            ready(&self.window),
            behind.ok(),
            self.held,
            self.window.app.preview_told()
        )
    }

    /// M6.1576: whether the preview has stopped: no title, no menu, and nothing plays or ends.
    fn has_stopped(&self) -> bool {
        let app = &self.window.app;
        title(&self.window).is_none()
            && app.preview.menu.is_none()
            && app.preview_playback.is_none()
            && app.preview_motion.is_none()
            && app.preview_before.is_none()
    }

    /// The preview goes on for `seconds`.
    fn on_for(&mut self, seconds: f64) {
        let started = Instant::now();
        self.until(|_| started.elapsed().as_secs_f64() >= seconds);
    }

    fn close(&mut self) {
        let ctx = self.window.ctx.clone();
        self.window.app.close_project_preview_window(&ctx);
        let _ = self.window.pass(Vec::new());
        assert_eq!(self.device.played.lock().unwrap().open, 0, "it is closed");
    }

    /// How long each loudness was heard, one after the other, in frames, and the outputs opened.
    fn heard(&self) -> (Vec<(f32, usize)>, usize) {
        let played = self.device.played.lock().unwrap();
        let mut all: Vec<(f32, usize)> = Vec::new();
        for sample in &played.samples {
            let loud = (sample.abs() * 10.0).round() / 10.0;
            match all.last_mut() {
                Some((last, count)) if (*last - loud).abs() < 0.01 => *count += 1,
                _ => all.push((loud, 1)),
            }
        }
        (all, played.opened)
    }

    /// How many frames as loud as `loud` were heard (M6.1568).
    fn heard_of(&self, loud: f64) -> usize {
        let played = self.device.played.lock().unwrap();
        let as_loud =
            |sample: &&f32| (f64::from((sample.abs() * 10.0).round() / 10.0) - loud).abs() < 0.01;
        played.samples.iter().filter(as_loud).count()
    }
}

/// Whether what comes after the title that plays is ready: `None` before it was looked at.
fn ready(window: &Window) -> Option<bool> {
    window.app.preview_playback.as_ref()?.has_ready()
}

fn title(window: &Window) -> Option<(u8, u16)> {
    window.app.preview.title
}

/// Plays with `play` until what is heard is `wanted` but for its last piece, which is cut off where it is longer. `play` says
/// whether what came next was ready, and all of it was seen.
fn heard_as(disc: &mut Disc, wanted: &[(f64, u32)], play: impl Fn(&mut Disc) -> bool) {
    crate::ui_test::unless_behind(|| {
        disc.held = 0.0;
        let ready = play(disc);
        disc.close();
        let (heard, opened) = disc.heard();
        let right = ready && opened == 1 && is_heard_as(&heard, wanted);
        if right {
            return Ok(());
        }
        let behind = disc.device.played.lock().unwrap().behind;
        // (M6.1568: with the longest between two looks, for a sound cut short that did not fall behind.)
        let found = format!(
            "{wanted:?}: {opened} {heard:?}, ready {ready}, the longest between two looks {:.2} s",
            disc.held
        );
        // (M6.1710: played again too when this thread, which gives the window its passes, was away for longer than the
        // window makes what comes next ready ahead of it at the least, as on a busy computer. On a quiet one it looks every
        // few hundredths of a second, and 0.2 s at the most.)
        Err((found, behind || disc.held > crate::playback::PREPARE_LEAST))
    });
}

/// Whether `heard` ([`Disc::heard`]) is `wanted`, but for its last piece, which may be longer ([`heard_as`]).
fn is_heard_as(heard: &[(f32, usize)], wanted: &[(f64, u32)]) -> bool {
    heard.len() >= wanted.len()
        && wanted.iter().enumerate().all(|(at, (loud, frames))| {
            let (found, count) = heard[at];
            let last = at + 1 == wanted.len();
            let as_long = if last {
                count >= *frames as usize
            } else {
                count.abs_diff(*frames as usize) <= 2
            };
            (f64::from(found) - loud).abs() < 0.01 && as_long
        })
}

/// Whether what the preview plays now was ready when it came.
fn was_ready(disc: &Disc) -> bool {
    let playback = disc.window.app.preview_playback.as_ref();
    playback.is_some_and(|playback| playback.was_ready)
}

/// A title's end action plays the other title, on the frame its sound ends, on the same output, and that one's leads to the
/// menu.
#[test]
fn an_end_action_goes_on_without_a_break() {
    for kind in ["dvd", "bluRay"] {
        let Some(mut disc) = Disc::new("preview-end-action", kind) else {
            return;
        };
        let film = disc.films[1].clone();
        disc.end_action(json!({ "timeline": film, "chapter": 0 }));
        let film = disc.films[0].clone();
        let wanted = [(QUIET, pictures(60)), (LOUD, pictures(50))];
        heard_as(&mut disc, &wanted, |disc| {
            disc.preview(json!({ "from": { "timeline": film } }));
            let limit = disccraft_test_support::LONGEST_WAIT;
            let _ = disc.until_or_over(limit, |window| title(window).is_some_and(|at| at.0 == 2));
            let ready = was_ready(disc);
            disc.until(|window| title(window).is_none());
            ready
        });
    }
}

/// So does the end action of a chapter in the middle of a clip: the chapter after it is neither seen nor heard.
#[test]
fn a_chapters_end_action_goes_on_without_a_break() {
    let Some(mut disc) = Disc::new("preview-chapter-end", "dvd") else {
        return;
    };
    let [first, second] = disc.films.clone();
    let target = json!({ "timeline": second, "chapter": 0 });
    let _ = disc.window.run(
        "timeline.setChapterEndAction",
        json!({ "timeline": first, "chapter": 1, "target": target }),
    );
    let wanted = [(QUIET, pictures(40)), (LOUD, pictures(20))];
    // (M6.1576: or until it is over, as this thread may be away while the second title goes past its first second, to its end.)
    let limit = disccraft_test_support::LONGEST_WAIT;
    heard_as(&mut disc, &wanted, |disc| {
        disc.preview(json!({ "from": { "timeline": first } }));
        let _ = disc.until_or_over(limit, |window| title(window).is_some_and(|at| at.0 == 2));
        let ready = was_ready(disc);
        let _ = disc.until_or_over(limit, |window| {
            window.app.preview_position().is_some_and(|at| at > 1.0)
        });
        ready
    });
}

/// M6.1576: a picture that cannot be made (of a damaged file, say) leaves the one before it up, and the title goes on to its
/// end with its sound, and then to where it leads, made ready: as without it, but for what the status bar says. The preview
/// stood still on it for good, and the title made ready to come after it waited (one of the two ways that may have held a
/// chapter's end action for 600 s once on a busy computer, M6.1568). Pictures 10 to 29 of the film (so many: a busy computer
/// may leave pictures out, which are not asked for then) and 39 (the last before the chapter's end), in each of its titles.
#[test]
fn a_picture_that_cannot_be_made_does_not_stop_the_preview() {
    let Some(mut disc) = Disc::new("preview-unmade", "dvd") else {
        return;
    };
    let [first, second] = disc.films.clone();
    let target = json!({ "timeline": second, "chapter": 0 });
    let _ = disc.window.run(
        "timeline.setChapterEndAction",
        json!({ "timeline": first, "chapter": 1, "target": target }),
    );
    let mark = disc.dir.to_string_lossy().into_owned();
    let unmade: Vec<i64> = (10..30).chain([39]).collect();
    disccraft_engine::unmade_pictures_for_tests(&mark, &unmade);
    // (Far more than it ever takes: it stood still for good.)
    let limit = 2 * STUCK;
    // What the status bar said in the first title, one after the other.
    let said = std::cell::RefCell::new(Vec::new());
    let wanted = [(QUIET, pictures(40)), (LOUD, pictures(20))];
    heard_as(&mut disc, &wanted, |disc| {
        said.borrow_mut().clear();
        disc.window.app.status.clear();
        disc.preview(json!({ "from": { "timeline": first } }));
        let _ = disc.until_or_over(limit, |window| {
            let mut said = said.borrow_mut();
            let status = &window.app.status;
            if !status.is_empty() && said.last() != Some(status) {
                said.push(status.clone());
            }
            title(window).is_some_and(|at| at.0 == 2)
        });
        let ready = was_ready(disc);
        let _ = disc.until_or_over(limit, |window| {
            window.app.preview_position().is_some_and(|at| at > 1.05)
        });
        ready
    });
    disccraft_engine::unmade_pictures_for_tests(&mark, &[]);
    // Said once: of the first that could not be made.
    let said = said.into_inner();
    let cannot: Vec<_> = said
        .iter()
        .filter(|status| status.starts_with("Cannot play: "))
        .collect();
    assert_eq!(cannot.len(), 1, "{said:?}");
    let of_one = |said: &str| {
        unmade
            .iter()
            .any(|at| said.contains(&format!("picture {at} ")))
    };
    assert!(of_one(cannot[0]), "{said:?}");
}

/// M6.1585: a disc for [`a_clip_whose_length_is_not_known_plays_once`]: the second film, and a timeline of its video whose
/// sound goes on a second past its pictures; its video, what the window knows of it, and that without its length.
struct Lengthless {
    disc: Disc,
    timelines: [Value; 2],
    video: disccraft_project::AssetId,
    known: crate::project_panel::ProbeInfo,
    unknown: crate::project_panel::ProbeInfo,
    mark: String,
}

impl Lengthless {
    fn new(name: &str) -> Option<Self> {
        let mut disc = Disc::new(name, "dvd")?;
        let film = disc.films[1].clone();
        let id = disccraft_project::TimelineId(film.as_u64().unwrap());
        let video = disc.window.app.session.project.timeline(id).unwrap().video;
        let longer = sound(&disc.dir.join("longer.wav"), pictures(90), LOUDEST);
        let longer = disc.window.run("asset.import", json!({ "path": longer }))["asset"].clone();
        let other = disc
            .window
            .run("timeline.create", json!({ "asset": video.0 }))["timeline"]
            .clone();
        let track = json!({ "timeline": other, "asset": longer });
        let _ = disc.window.run("timeline.addAudioTrack", track);
        let _ = disc.window.settle_media();
        let known = disc.window.app.asset_probe(video);
        assert!(known.seconds.is_some_and(|seconds| seconds > 1.9));
        let unknown = crate::project_panel::ProbeInfo {
            seconds: None,
            ..known
        };
        let mark = disc.dir.to_string_lossy().into_owned();
        Some(Self {
            disc,
            timelines: [film, other],
            video,
            known,
            unknown,
            mark,
        })
    }

    /// Each `(timeline, pictures that cannot be made, its length known before it ends, the sound, the frames of it heard at
    /// least and at most)`: the last 10 pictures of the film; then the timeline whose sound goes on past the pictures, which
    /// plays on in black when the window knows the length by then, and else ends with them (a moment later on a busy computer).
    /// The film's sound is heard to the end of the title in the preview, and to the end of the video on the Monitor, as when its
    /// length is known at once.
    fn cases(&self, monitor: bool) -> [(Value, Vec<i64>, bool, f64, (u32, u32)); 4] {
        let [film, other] = self.timelines.clone();
        let last: Vec<i64> = (50..60).collect();
        // `as`: a few seconds of frames.
        let video = (self.known.seconds.unwrap_or(0.0) * 48_000.0).round() as u32;
        // (M6.1635: all of it. The Monitor let its output go as the playback ended, when its last period, 480 frames, might not
        // have been taken yet, and this let that many off.)
        let sound = if monitor { video } else { pictures(60) };
        let past = (video.min(sound), pictures(90));
        let (once, whole) = ((sound, sound), (pictures(90), pictures(90)));
        [
            (film.clone(), last.clone(), false, LOUD, once),
            (film, last, true, LOUD, once),
            (other.clone(), Vec::new(), false, LOUDEST, past),
            (other, Vec::new(), true, LOUDEST, whole),
        ]
    }

    /// The window knows the video's length, or not.
    fn knows(&mut self, known: bool) {
        let probe = if known { self.known } else { self.unknown };
        let _ = self.disc.window.app.durations.insert(self.video.0, probe);
    }

    /// Whether as many frames as loud as `loud` were heard as `frames` says (at least and at most), and what was heard.
    fn heard(&self, loud: f64, (least, most): (u32, u32)) -> Result<(), String> {
        let heard = self.disc.heard_of(loud);
        if heard + 2 >= least as usize && heard <= most as usize + 2 {
            return Ok(());
        }
        Err(format!(
            "{heard} frames heard, not {least} to {most}: {:?}",
            self.disc.heard()
        ))
    }
}

/// M6.1585: a clip whose file's length the window does not know when it starts (as while its file is still being opened: the
/// clip has no length of its own) plays once, to its file's end, and then goes on as the title does: with its sound to its
/// end when the window knows its length by then, and no more. (When the last pictures of its file could not be made, the
/// preview played it again from the last that was made, from its start while its length was not known, for good; and so did a
/// clip whose sound goes on past its pictures.)
#[test]
fn a_clip_whose_length_is_not_known_plays_once() {
    let Some(mut setup) = Lengthless::new("preview-no-length") else {
        return;
    };
    for (timeline, unmade, learnt, loud, frames) in setup.cases(false) {
        let case = format!("{timeline} {unmade:?} {learnt}");
        disccraft_engine::unmade_pictures_for_tests(&setup.mark, &unmade);
        crate::ui_test::unless_behind(|| {
            setup.disc.held = 0.0;
            setup.knows(false);
            setup
                .disc
                .preview(json!({ "from": { "timeline": timeline } }));
            let (last, again) = (std::cell::Cell::new(0.0), std::cell::Cell::new(0_u32));
            let goes_back = |window: &Window| {
                if let Some(seconds) = window.app.preview_position() {
                    if seconds + 0.2 < last.get() {
                        again.set(again.get() + 1);
                    }
                    last.set(seconds);
                }
            };
            let limit = 2 * STUCK;
            if learnt {
                // (Its file is open now: the window knows its length before it ends.)
                let _ = setup.disc.until_or_over(limit, |window| {
                    goes_back(window);
                    window.app.preview_position().is_some_and(|at| at > 1.0)
                });
                setup.knows(true);
            }
            let _ = setup.disc.until_or_over(limit, |window| {
                goes_back(window);
                title(window).is_none() || again.get() >= 2
            });
            assert_eq!(again.get(), 0, "{case}: played again");
            // (M6.1628: what was heard is counted once the preview has let go of its output, as with the window left open: closing
            // the window cuts the sound off. It was closed as the title was seen gone, 5.3 ms after the preview saw the end, on a
            // busy computer before the output took the film's last 96 frames, 6.4 ms after it.)
            let _ = setup
                .disc
                .until_or_over(limit, |window| window.app.preview_before.is_none());
            setup.disc.close();
            let (_, opened) = setup.disc.heard();
            let heard = setup.heard(loud, frames);
            if opened == 1 && heard.is_ok() {
                return Ok(());
            }
            let behind = setup.disc.device.played.lock().unwrap().behind;
            let found = format!(
                "{case}: {opened} opened, {heard:?}, the longest between two looks {:.2} s",
                setup.disc.held
            );
            Err((found, behind))
        });
    }
    disccraft_engine::unmade_pictures_for_tests(&setup.mark, &[]);
}

/// M6.1628: the sound of a title that nothing comes after is heard to its end, also when the output takes its last buffers late:
/// the preview keeps the output until then. (It let go of the output a pass after the title was gone, and what the output had
/// not taken by then was not heard: on a busy computer, the film's last 96 frames.)
#[test]
fn a_titles_sound_is_heard_to_its_end() {
    let Some(mut disc) = Disc::new("preview-heard-out", "dvd") else {
        return;
    };
    let film = disc.films[1].clone();
    let whole = pictures(60) as usize;
    crate::ui_test::unless_behind(|| {
        disc.held = 0.0;
        disc.preview(json!({ "from": { "timeline": film } }));
        // (The output takes nothing more from 12 ms or less before the sound's end on, until the title is gone and three passes
        // went by: more than the one after which the output was let go of. M6.1645: or for HELD_AT_MOST.)
        hold(&disc.device, whole - 576, true);
        disc.until(|window| title(window).is_none());
        // (M6.1645: the output was let go of in the pass after the one the title was gone in; whether it held back then.)
        let _ = disc.window.pass(Vec::new());
        let decided = holding(&disc.device);
        for _ in 0..2 {
            let _ = disc.window.pass(Vec::new());
        }
        // (M6.1645: kept while the output holds back the end, or has not come to it yet. Once it went on by itself, it may
        // have played the end, and the preview let go of it.)
        let (kept, went_on) = (
            disc.window.app.preview_before.is_some(),
            held_back(&disc.device).went_on(),
        );
        let back = let_go(&disc.device);
        let _ = disc.until_or_over(2 * STUCK, |window| window.app.preview_before.is_none());
        disc.close();
        let heard = disc.heard_of(LOUD);
        let right = (kept || went_on) && !back.closed && heard + 2 >= whole && heard <= whole + 2;
        if right && decided {
            return Ok(());
        }
        let behind = disc.device.played.lock().unwrap().behind;
        let found = format!(
            "kept {kept}, went on {went_on}, {heard} frames heard, not {whole}, held {back:?} for {:?}, while the \
             preview chose {decided}, behind {behind}: {:?}",
            back.time(),
            disc.heard()
        );
        // (M6.1645: closed while it held back the end, the preview let go of it too soon: that is not the computer's. Unless
        // the end came before, as what was late was skipped: once on a busy computer, the sound ended 2,301 frames before.)
        let too_soon = back.closed && held_before_the_end(&disc.device, &back, LOUD);
        Err((found, !decided || (behind && !too_soon)))
    });
}

/// The longest that the test's output may be held up before the end of a sound and still have to play all of it (M6.1632):
/// less than the 80 ms that the sound may lag its clock before the late frames are skipped, as on a device that comes late.
/// M6.1645: on the output's own clock ([`hold`]).
const HELD_AT_MOST: Duration = Duration::from_millis(50);

/// M6.1645: the test's output takes nothing more once it played `from` frames (a device whose next buffers come late): when
/// `bounded`, for [`HELD_AT_MOST`] on its own clock (where all of a sound is to be heard: a device is late by its own time; on
/// a busy computer, the test's thread that let it go came 75 to 275 ms late, and the late frames were skipped then, every
/// time), else until it is let go (where nothing more is to be heard).
fn hold(device: &Written, from: usize, bounded: bool) {
    let most = if bounded { HELD_AT_MOST.as_millis() } else { 0 };
    let most = u64::try_from(most).unwrap();
    device.state.held_most.store(most, SeqCst);
    device.state.held_from.store(from, SeqCst);
}

/// M6.1645: what the test's output held back, as its own thread saw it.
fn held_back(device: &Written) -> written::Held {
    device.played.lock().unwrap().held
}

/// M6.1645: whether the test's output holds back now, or was closed while it did: for whether the window kept the output just
/// before. When it went on before (on a busy computer, the window came there late), the end of the sound was played by then,
/// and that was not tried.
fn holding(device: &Written) -> bool {
    let held = held_back(device);
    held.holds() || held.closed
}

/// M6.1645: lets the test's output go on, and what it held back, once its thread saw that (it read what it held back first:
/// still held back for a second, once on a busy computer, while the test went on).
fn let_go(device: &Written) -> written::Held {
    device.state.held_from.store(0, SeqCst);
    let started = Instant::now();
    loop {
        let held = held_back(device);
        if !held.holds() || started.elapsed() > Duration::from_secs(1) {
            return held;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// M6.1645: whether the output held back for longer than the sound may lag its clock: its late frames were skipped then (held
/// back for 71 ms at most, it played them all; for 75, 81, 90 and 98 ms, the 576 frames it held back were skipped). Held for
/// [`HELD_AT_MOST`], it goes on within a millisecond or two, unless its own thread was held up.
fn held_late(held: &written::Held) -> bool {
    held.time()
        .is_some_and(|time| time > HELD_AT_MOST + Duration::from_millis(20))
}

/// M6.1645: whether the test's output, once it went on, played on the sound it held back, as loud as `loud`: the sound after
/// the join came after its end (and did not take its place).
fn played_on(device: &Written, held: &written::Held, loud: f64) -> bool {
    loud_at(device, held.at, loud)
}

/// M6.1645: whether the test's output held back before the end of the sound, as loud as `loud`, and not the silence after it.
fn held_before_the_end(device: &Written, held: &written::Held, loud: f64) -> bool {
    held.at
        .checked_sub(1)
        .is_some_and(|last| loud_at(device, last, loud))
}

/// M6.1645: whether the test's output played a frame as loud as `loud` at `at`.
fn loud_at(device: &Written, at: usize, loud: f64) -> bool {
    let played = device.played.lock().unwrap();
    let sample = played.samples.get(at).copied();
    sample
        .is_some_and(|sample| (f64::from((sample.abs() * 10.0).round() / 10.0) - loud).abs() < 0.01)
}

/// M6.1632: the end of a clip's sound is heard before the sound of the playback after it, also when that was not made ready and
/// the output takes the clip's last buffers late: the timeline whose sound goes on past the pictures of a clip whose length the
/// window did not know when it started (nothing is made ready for it), with its 144,144 frames. (The playback after it started
/// its sound where the output was, and what the output had not taken of the clip's was not heard: on a busy computer, the
/// clip's last 96 frames.)
#[test]
fn the_end_of_a_sound_is_heard_before_what_was_not_made_ready() {
    let Some(mut setup) = Lengthless::new("preview-heard-before") else {
        return;
    };
    let other = setup.timelines[1].clone();
    let (clip, whole) = (pictures(60) as usize, pictures(90) as usize);
    crate::ui_test::unless_behind(|| {
        setup.disc.held = 0.0;
        setup.knows(false);
        setup.disc.preview(json!({ "from": { "timeline": other } }));
        // (The output takes nothing more from 12 ms before the end of the clip's sound on, until the playback after it started.
        // M6.1645: or for HELD_AT_MOST.)
        hold(&setup.disc.device, clip - 576, true);
        let limit = 2 * STUCK;
        let _ = setup.disc.until_or_over(limit, |window| {
            window.app.preview_position().is_some_and(|at| at > 1.0)
        });
        setup.knows(true);
        let after = setup.disc.until_or_over(limit, |window| {
            let playback = window.app.preview_playback.as_ref();
            playback.is_some_and(|playback| playback.end_and_place().0.is_some())
        });
        let back = let_go(&setup.disc.device);
        let _ = setup
            .disc
            .until_or_over(limit, |window| title(window).is_none());
        let _ = setup
            .disc
            .until_or_over(limit, |window| window.app.preview_before.is_none());
        setup.disc.close();
        let on = played_on(&setup.disc.device, &back, LOUDEST);
        let opened = setup.disc.heard().1;
        let heard = setup.heard(LOUDEST, (whole as u32, whole as u32));
        if after && on && opened == 1 && heard.is_ok() {
            return Ok(());
        }
        let behind = setup.disc.device.played.lock().unwrap().behind;
        let found = format!(
            "after {after}, {opened} opened, {heard:?}, held {back:?} for {:?}, played on {on}, the longest between two looks \
             {:.2} s",
            back.time(),
            setup.disc.held
        );
        // (M6.1645: the computer's when the output held back for longer, or when it fell behind (and what was late was skipped,
        // M6.1484): once on a busy computer, the 576 frames it held back for 50 ms were skipped, as it was late before. The
        // sound after the join that takes the place of what was held back, as before M6.1632, does not say so.)
        Err((found, held_late(&back) || behind))
    });
}

/// M6.1635: a slideshow of one slide of a second, with a sound of a second as loud as `loud`.
fn a_show(disc: &mut Disc, loud: f64) -> Value {
    let photo = disc.dir.join("slide.png");
    let file = std::fs::File::create(&photo).unwrap();
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), 2, 2);
    encoder.set_color(png::ColorType::Rgb);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[90; 12]).unwrap();
    writer.finish().unwrap();
    let show = disc
        .window
        .run("slideshow.import", json!({ "paths": [photo] }))["slideshow"]
        .clone();
    let long = json!({ "slideshow": show, "slide": 0, "seconds": 1 });
    let _ = disc.window.run("slideshow.setSlideDuration", long);
    let clip = sound(&disc.dir.join("slides.wav"), 48_000, loud);
    let clip = disc.window.run("asset.import", json!({ "path": clip }))["asset"].clone();
    let _ = disc.window.run(
        "slideshow.addAudioClip",
        json!({ "slideshow": show, "asset": clip }),
    );
    let _ = disc.window.settle_media();
    show
}

/// M6.1635: nothing is made ready in the preview on this thread while it is `true` ([`crate::preview_playback::NOTHING_READY`]).
fn nothing_ready(nothing: bool) {
    crate::preview_playback::NOTHING_READY.with(|ready| ready.set(nothing));
}

/// M6.1635: another title comes after the end of a title's sound when it was not made ready (as on a computer that did not get
/// to it in time), also when the output takes the title's last buffers late (M6.1632).
#[test]
fn a_title_not_made_ready_comes_after_the_end_of_a_titles_sound() {
    after_the_end_of_a_titles_sound("title");
}

/// M6.1635: so does a slideshow with a sound. (Its sound started where the output was, and what the output had not taken of the
/// title's was not heard.)
#[test]
fn a_slideshow_not_made_ready_comes_after_the_end_of_a_titles_sound() {
    after_the_end_of_a_titles_sound("slideshow");
}

/// M6.1635: and a motion menu.
#[test]
fn a_motion_menu_not_made_ready_comes_after_the_end_of_a_titles_sound() {
    after_the_end_of_a_titles_sound("menu");
}

/// M6.1635: the end of a title's sound is heard before what its end action leads to (`after`: another title, a slideshow with a
/// sound, a motion menu), also when that was not made ready and the output takes the title's last buffers late.
fn after_the_end_of_a_titles_sound(after: &str) {
    let Some(mut disc) = Disc::new(&format!("preview-after-{after}"), "dvd") else {
        return;
    };
    let (target, loud) = match after {
        "title" => {
            let film = disc.films[1].clone();
            (json!({ "timeline": film, "chapter": 0 }), LOUD)
        }
        "slideshow" => (json!({ "slideshow": a_show(&mut disc, LOUDEST) }), LOUDEST),
        _ => {
            disc.make_it_move(true);
            (
                json!({ "menu": disc.menu.clone(), "button": null }),
                LOUDEST,
            )
        }
    };
    disc.end_action(target);
    if after == "menu" {
        disc.render_menu();
    }
    let comes = |window: &Window| match after {
        "title" => {
            title(window).is_some_and(|at| at.0 == 2) && window.app.preview_playback.is_some()
        }
        "slideshow" => window
            .app
            .preview_playback
            .as_ref()
            .is_some_and(crate::preview_playback::PreviewPlayback::plays_show_sound),
        _ => menu_plays(window),
    };
    let film = disc.films[0].clone();
    let whole = pictures(60) as usize;
    nothing_ready(true);
    crate::ui_test::unless_behind(|| {
        disc.held = 0.0;
        disc.preview(json!({ "from": { "timeline": film } }));
        // (The output takes nothing more from 12 ms before the end of the title's sound on, until what comes after it plays.
        // M6.1645: or for HELD_AT_MOST.)
        hold(&disc.device, whole - 576, true);
        let came = disc.until_or_over(2 * STUCK, comes);
        let ready = was_ready(&disc);
        let back = let_go(&disc.device);
        disc.on_for(0.3);
        disc.close();
        let (heard, next) = (disc.heard_of(QUIET), disc.heard_of(loud));
        let on = played_on(&disc.device, &back, QUIET);
        if came && on && !ready && heard + 2 >= whole && heard <= whole + 2 && next > 4_800 {
            return Ok(());
        }
        let found = format!(
            "{after}: came {came}, ready {ready}, {heard} frames of the title heard, not {whole}, {next} of what came \
             after, held {back:?} for {:?}, played on {on}: {:?}",
            back.time(),
            disc.heard()
        );
        let behind = disc.device.played.lock().unwrap().behind;
        // (M6.1645: as in the_end_of_a_sound_is_heard_before_what_was_not_made_ready.)
        Err((found, held_late(&back) || behind))
    });
    nothing_ready(false);
}

/// M6.1635: what is left of a title's sound once it has ended is not heard when the viewer goes elsewhere before the output has
/// played it (here to the title menu, while the title after it, which was not made ready, waits for it): it is cut off at once,
/// with what comes after it.
#[test]
fn the_end_of_a_sound_is_not_heard_once_the_viewer_goes_elsewhere() {
    let Some(mut disc) = Disc::new("preview-gone-elsewhere", "dvd") else {
        return;
    };
    let film = disc.films[1].clone();
    disc.end_action(json!({ "timeline": film, "chapter": 0 }));
    let film = disc.films[0].clone();
    let held = pictures(60) as usize - 576;
    nothing_ready(true);
    crate::ui_test::unless_behind(|| {
        disc.held = 0.0;
        disc.preview(json!({ "from": { "timeline": film } }));
        hold(&disc.device, held, false);
        let came = disc.until_or_over(2 * STUCK, |window| {
            title(window).is_some_and(|at| at.0 == 2) && window.app.preview_playback.is_some()
        });
        disc.window.app.send_remote(RemoteKey::Title);
        // (The window goes there at its next pass.)
        let menu = disc.until_or_over(2 * STUCK, |window| {
            window.app.preview.menu.is_some() && window.app.preview_playback.is_none()
        });
        disc.device.state.held_from.store(0, SeqCst);
        disc.on_for(0.3);
        disc.close();
        let (heard, after) = (disc.heard_of(QUIET), disc.heard_of(LOUD));
        if came && menu && heard <= held + 2 && after == 0 {
            return Ok(());
        }
        let found = format!(
            "came {came}, menu {menu}, {heard} frames of the title heard, not {held}, {after} of the title after it: {:?}",
            disc.heard()
        );
        Err((found, false))
    });
    nothing_ready(false);
}

/// M6.1635: polls the Monitor every 3 ms until `there`, within `limit`: whether it came there.
fn monitor_until(
    disc: &mut Disc,
    limit: Duration,
    there: impl Fn(&crate::DiscCraftApp) -> bool,
) -> bool {
    let ctx = disc.window.ctx.clone();
    let started = Instant::now();
    loop {
        let looked = Instant::now();
        disc.window.app.poll_playback(&ctx);
        if there(&disc.window.app) {
            return true;
        }
        if started.elapsed() > limit {
            return false;
        }
        std::thread::sleep(Duration::from_millis(3));
        disc.held = disc.held.max(looked.elapsed().as_secs_f64());
    }
}

/// M6.1635: on the Monitor, the end of a timeline's sound, and of a slideshow's, is heard to its end, also when the output takes
/// its last buffers late: the output is kept until then (it was let go of as the playback ended, and its last buffer was not
/// heard, or more on a busy computer). Stopped (K) meanwhile, or another playback started, what is left is not heard.
#[test]
fn the_end_of_a_timelines_sound_is_heard_on_the_monitor() {
    let Some(mut disc) = Disc::new("monitor-heard-out", "dvd") else {
        return;
    };
    let film = disc.films[0].clone();
    let id = disccraft_project::TimelineId(film.as_u64().unwrap());
    let show = a_show(&mut disc, LOUDEST).as_u64().unwrap();
    let ctx = disc.window.ctx.clone();
    for (slides, stopped) in [(false, false), (false, true), (true, false), (true, true)] {
        crate::ui_test::unless_behind(|| {
            disc.held = 0.0;
            disc.device = Written::default();
            written::open_on(Some(&disc.device));
            let (whole, loud) = if slides {
                disc.window.app.select(Selection::Slideshow(show));
                disc.window.app.start_show_at(&ctx, show, 0.0);
                (48_000, LOUDEST)
            } else {
                disc.window.app.select(Selection::Timeline(id));
                disc.window.app.start_playback_at(&ctx, id, 0.0);
                (pictures(60) as usize, QUIET)
            };
            // (M6.1645: or for HELD_AT_MOST; stopped, nothing more is to be heard: until it is let go.)
            let held = whole - 576;
            hold(&disc.device, held, !stopped);
            let ended = monitor_until(&mut disc, 2 * STUCK, |app| app.playback.is_none());
            // (Three looks later: the output was let go of at the first. M6.1645: whether it held back then.)
            let mut decided = false;
            for look in 0..3 {
                std::thread::sleep(Duration::from_millis(3));
                disc.window.app.poll_playback(&ctx);
                decided |= look == 0 && holding(&disc.device);
            }
            // (M6.1645: kept while the output holds back the end, or has not come to it yet.)
            let (kept, went_on) = (
                disc.window.app.monitor_heard.is_some(),
                held_back(&disc.device).went_on(),
            );
            if stopped {
                disc.window.app.stop_playback();
            }
            let back = let_go(&disc.device);
            let _ = monitor_until(&mut disc, 2 * STUCK, |app| app.monitor_heard.is_none());
            let (open, behind) = {
                let played = disc.device.played.lock().unwrap();
                (played.open, played.behind)
            };
            disc.window.app.stop_playback();
            written::open_on(None);
            let heard = disc.heard_of(loud);
            // (Stopped: what the output had when it began to hold back, from the buffer at `held` on, as its own thread saw it.
            // M6.1645: this thread looked for it until the playback ended, and the output, behind the pictures, came there
            // after that on a busy computer. Stopped before it came there, no more than up to there.)
            let (least, most) = match (stopped, back.since) {
                (false, _) => (whole, whole),
                (true, Some(_)) => (back.at, back.at),
                (true, None) => (0, held),
            };
            let right = ended
                && (kept || went_on)
                && (stopped || !back.closed)
                && (!stopped || open == 0)
                && heard + 2 >= least
                && heard <= most + 2;
            if right && (stopped || decided) {
                return Ok(());
            }
            let found = format!(
                "slides {slides}, stopped {stopped}: ended {ended}, kept {kept}, went on {went_on}, open {open}, {heard} \
                 frames heard, not {least} to {most}, held {back:?} for {:?}, while the Monitor chose {decided}, behind \
                 {behind}: {:?}",
                back.time(),
                disc.heard()
            );
            // (Stopped, the end is not heard anyway: only what fell behind before is the computer's. M6.1645: else, closed
            // while it held back the end, the Monitor let go of it too soon, which is not; as in
            // a_titles_sound_is_heard_to_its_end.)
            let computers = if stopped {
                behind
            } else {
                let too_soon = back.closed && held_before_the_end(&disc.device, &back, loud);
                !decided || (behind && !too_soon)
            };
            Err((found, computers))
        });
    }
}

/// M6.1635: on the Monitor, the end of a clip's sound is heard before that of the clip after it, also when that was not made
/// ready (a clip whose length the window did not know when it started, whose timeline's sound goes on past its pictures) and
/// the output takes the clip's last buffers late, as in the preview (M6.1632). Stopped while the next clip waits for it, what is
/// left of the clip's sound is not heard.
#[test]
fn the_end_of_a_sound_is_heard_before_what_was_not_made_ready_on_the_monitor() {
    let Some(mut setup) = Lengthless::new("monitor-heard-before") else {
        return;
    };
    let other = setup.timelines[1].clone();
    let id = disccraft_project::TimelineId(other.as_u64().unwrap());
    let ctx = setup.disc.window.ctx.clone();
    let (clip, whole) = (pictures(60) as usize, pictures(90) as usize);
    for stopped in [false, true] {
        crate::ui_test::unless_behind(|| {
            setup.disc.held = 0.0;
            setup.knows(false);
            setup.disc.device = Written::default();
            written::open_on(Some(&setup.disc.device));
            setup.disc.window.app.select(Selection::Timeline(id));
            setup.disc.window.app.start_playback_at(&ctx, id, 0.0);
            // (M6.1645: or for HELD_AT_MOST; stopped, nothing more is to be heard: until it is let go.)
            let held = clip - 576;
            hold(&setup.disc.device, held, !stopped);
            let _ = monitor_until(&mut setup.disc, 2 * STUCK, |_| {
                crate::timeline_view::playhead_seconds(&ctx, id) > 1.0
            });
            // (Its file is open now: the window knows its length before it ends.)
            setup.knows(true);
            let after = monitor_until(&mut setup.disc, 2 * STUCK, |app| {
                app.playback
                    .as_ref()
                    .is_some_and(|playback| !playback.lengthless)
            });
            if stopped {
                setup.disc.window.app.stop_playback();
            }
            let back = let_go(&setup.disc.device);
            let _ = monitor_until(&mut setup.disc, 2 * STUCK, |app| {
                app.playback.is_none() && app.monitor_heard.is_none()
            });
            setup.disc.window.app.stop_playback();
            written::open_on(None);
            let (heard, opened) = (setup.disc.heard_of(LOUDEST), setup.disc.heard().1);
            let on = played_on(&setup.disc.device, &back, LOUDEST);
            // (Stopped: what the output had when it began to hold back, as its own thread saw it; stopped before it came there,
            // as the output was behind the pictures on a busy computer, no more than up to there.)
            let (least, most) = match (stopped, back.since) {
                (false, _) => (whole, whole),
                (true, Some(_)) => (back.at, back.at),
                (true, None) => (0, held),
            };
            let right = after && opened == 1 && heard + 2 >= least && heard <= most + 2;
            if right && (stopped || on) {
                return Ok(());
            }
            let found = format!(
                "stopped {stopped}: after {after}, {opened} opened, {heard} frames heard, not {least} to {most}, held \
                 {back:?} for {:?}, played on {on}: {:?}",
                back.time(),
                setup.disc.heard()
            );
            let behind = setup.disc.device.played.lock().unwrap().behind;
            // (Stopped, the end is not heard anyway: only what fell behind before is the computer's. M6.1645: else as in
            // the_end_of_a_sound_is_heard_before_what_was_not_made_ready.)
            Err((found, behind || (!stopped && held_late(&back))))
        });
    }
}

/// M6.1585: so does the Monitor: it plays the clip once, to its file's end, and goes on in black with the sound when the window
/// knows the clip's length by then. (It played the clip again from its start for as long as its length was not known, with its
/// playhead at the clip's start.)
#[test]
fn a_clip_whose_length_is_not_known_plays_once_on_the_monitor() {
    let Some(mut setup) = Lengthless::new("monitor-no-length") else {
        return;
    };
    let ctx = setup.disc.window.ctx.clone();
    for (timeline, unmade, learnt, loud, frames) in setup.cases(true) {
        let case = format!("{timeline} {unmade:?} {learnt}");
        let id = disccraft_project::TimelineId(timeline.as_u64().unwrap());
        disccraft_engine::unmade_pictures_for_tests(&setup.mark, &unmade);
        crate::ui_test::unless_behind(|| {
            setup.knows(false);
            setup.disc.device = Written::default();
            written::open_on(Some(&setup.disc.device));
            let window = &mut setup.disc.window;
            window.app.select(Selection::Timeline(id));
            window.app.start_playback_at(&ctx, id, 0.0);
            let started = Instant::now();
            let (mut known, mut last, mut again) = (!learnt, 0.0_f64, 0);
            // (The film plays 2 seconds, and the sound 3.)
            // (M6.1635: and until the output kept for the end of its sound is let go of.)
            while (setup.disc.window.app.playback.is_some()
                || setup.disc.window.app.monitor_heard.is_some())
                && started.elapsed() < Duration::from_secs(20)
                && again < 2
            {
                setup.disc.window.app.poll_playback(&ctx);
                let playhead = crate::timeline_view::playhead_seconds(&ctx, id);
                if playhead + 0.2 < last {
                    again += 1;
                }
                last = playhead;
                if !known && playhead > 1.0 {
                    // (Its file is open now: the window knows its length before it ends.)
                    setup.knows(true);
                    known = true;
                }
                std::thread::sleep(Duration::from_millis(3));
            }
            let playing = setup.disc.window.app.playback.is_some();
            setup.disc.window.app.stop_playback();
            written::open_on(None);
            let heard = setup.heard(loud, frames);
            if !playing && again == 0 && heard.is_ok() {
                return Ok(());
            }
            let behind = setup.disc.device.played.lock().unwrap().behind;
            let found = format!("{case}: still playing {playing}, played again {again}, {heard:?}");
            // (Only a sound cut short is the computer's.)
            Err((found, behind && !playing && again == 0))
        });
    }
    disccraft_engine::unmade_pictures_for_tests(&setup.mark, &[]);
}

/// M6.1585: a timeline of the second film, a photo of `size` (a JPEG) for a second and the film again, with a song as long as
/// them (LOUD) over them; and the photo's file.
fn photo_between_films(disc: &mut Disc, size: &str) -> (Value, PathBuf) {
    let ffmpeg = disccraft_test_support::ffmpeg().unwrap();
    let path = disc.dir.join("photo.jpg");
    let made = std::process::Command::new(&ffmpeg)
        .args(["-v", "error", "-nostdin", "-y", "-f", "lavfi", "-i"])
        .arg(format!("testsrc2=size={size}:rate=1"))
        .args(["-frames:v", "1", "-q:v", "3"])
        .arg(&path)
        .status();
    assert!(made.unwrap().success());
    let photo = disc.window.run("asset.import", json!({ "path": path }))["asset"].clone();
    let film = disccraft_project::TimelineId(disc.films[1].as_u64().unwrap());
    let video = disc
        .window
        .app
        .session
        .project
        .timeline(film)
        .unwrap()
        .video;
    let song = sound(&disc.dir.join("song.wav"), pictures(150), LOUD);
    let song = disc.window.run("asset.import", json!({ "path": song }))["asset"].clone();
    let made = disc
        .window
        .run("timeline.create", json!({ "asset": video.0 }))["timeline"]
        .clone();
    for (asset, still) in [(photo, Some(1)), (json!(video.0), None)] {
        let mut clip = json!({ "timeline": made, "asset": asset });
        if let Some(seconds) = still {
            clip["stillSeconds"] = json!(seconds);
        }
        let _ = disc.window.run("timeline.appendVideo", clip);
    }
    let track = json!({ "timeline": made, "asset": song });
    let _ = disc.window.run("timeline.addAudioTrack", track);
    let _ = disc.window.settle_media();
    (made, path)
}

/// M6.1585: a still clip is made ready before its join, as a video's is (its picture made on its player's thread), and the
/// sound of the track goes on over the join without a break, on the Monitor and in the preview. (Its picture was made on the
/// window's thread at the join, and the sound waited for it: 0.02 seconds on the Monitor and 0.05 to 0.06 in the preview, for
/// a photo of 12 megapixels.)
#[test]
fn a_still_clip_is_made_ready_before_its_join() {
    let Some(mut disc) = Disc::new("still-ready", "dvd") else {
        return;
    };
    let (made, _) = photo_between_films(&mut disc, "4000x3000");
    let id = disccraft_project::TimelineId(made.as_u64().unwrap());
    let ctx = disc.window.ctx.clone();
    // The Monitor: each stretch played, and whether it was ready.
    crate::ui_test::unless_behind(|| {
        disc.device = Written::default();
        written::open_on(Some(&disc.device));
        disc.window.app.select(Selection::Timeline(id));
        disc.window.app.start_playback_at(&ctx, id, 0.0);
        let started = Instant::now();
        let mut stretches: Vec<(u64, bool)> = Vec::new();
        while let Some(playback) = disc.window.app.playback.as_ref() {
            let now = (playback.asset, playback.was_ready);
            if stretches.last() != Some(&now) {
                stretches.push(now);
            }
            assert!(started.elapsed() < disccraft_test_support::LONGEST_WAIT);
            disc.window.app.poll_playback(&ctx);
            std::thread::sleep(Duration::from_millis(3));
        }
        written::open_on(None);
        let played = disc.device.played.lock().unwrap();
        let silences = played.silences();
        let ready = stretches.len() >= 3 && stretches[1..].iter().all(|(_, ready)| *ready);
        if ready && silences.is_empty() {
            return Ok(());
        }
        Err((
            format!("the Monitor: {stretches:?}, silences {silences:?}"),
            played.behind,
        ))
    });
    // The preview: where each stretch played ends, and whether it was ready.
    crate::ui_test::unless_behind(|| {
        disc.preview(json!({ "from": { "timeline": made } }));
        let stretches = std::cell::RefCell::new(Vec::<(Option<f64>, bool)>::new());
        disc.until(|window| {
            if let Some(playback) = window.app.preview_playback.as_ref() {
                let now = (playback.end_and_place().0, playback.was_ready);
                let mut stretches = stretches.borrow_mut();
                if stretches.last() != Some(&now) {
                    stretches.push(now);
                }
            }
            title(window).is_none()
        });
        disc.close();
        let stretches = stretches.into_inner();
        let played = disc.device.played.lock().unwrap();
        let silences = played.silences();
        let ready = stretches.len() >= 3 && stretches[1..].iter().all(|(_, ready)| *ready);
        if ready && silences.is_empty() {
            return Ok(());
        }
        Err((
            format!("the preview: {stretches:?}, silences {silences:?}"),
            played.behind,
        ))
    });
}

/// M6.1585: a still clip whose picture cannot be read (its file damaged or replaced after it was imported) is black for its
/// time, and the playback goes on past it with the sound of the track: on the Monitor, which says why once, and in the
/// preview. (Its picture was made before its player started, and one that could not be made was played as a video file,
/// which could not be: the Monitor stopped there with "Cannot play: …", and the preview stood still on it until it was closed.)
#[test]
fn a_still_clip_that_cannot_be_read_is_black_for_its_time() {
    let Some(mut disc) = Disc::new("still-unread", "dvd") else {
        return;
    };
    let (made, photo) = photo_between_films(&mut disc, "640x480");
    std::fs::write(&photo, b"not a picture").unwrap();
    let id = disccraft_project::TimelineId(made.as_u64().unwrap());
    let ctx = disc.window.ctx.clone();
    let whole = pictures(150);
    crate::ui_test::unless_behind(|| {
        disc.device = Written::default();
        written::open_on(Some(&disc.device));
        disc.window.app.status.clear();
        disc.window.app.select(Selection::Timeline(id));
        disc.window.app.start_playback_at(&ctx, id, 0.0);
        let started = Instant::now();
        let (mut assets, mut said) = (Vec::new(), Vec::<String>::new());
        while let Some(playback) = disc.window.app.playback.as_ref() {
            if assets.last() != Some(&playback.asset) {
                assets.push(playback.asset);
            }
            assert!(started.elapsed() < disccraft_test_support::LONGEST_WAIT);
            disc.window.app.poll_playback(&ctx);
            let status = &disc.window.app.status;
            if !status.is_empty() && said.last() != Some(status) {
                said.push(status.clone());
            }
            std::thread::sleep(Duration::from_millis(3));
        }
        // (M6.1635: until the output kept for the end of its sound is let go of.)
        while disc.window.app.monitor_heard.is_some() {
            assert!(started.elapsed() < disccraft_test_support::LONGEST_WAIT);
            disc.window.app.poll_playback(&ctx);
            std::thread::sleep(Duration::from_millis(3));
        }
        written::open_on(None);
        // On past the photo to the end, saying once why it is black.
        assert!(
            assets.len() == 3 && assets[0] == assets[2] && assets[1] != assets[0],
            "{assets:?}: {said:?}"
        );
        let black = "Playing the sound only (the picture cannot be decoded): ";
        let why: Vec<_> = said.iter().filter(|said| said.starts_with(black)).collect();
        assert!(why.len() == 1 && why[0].contains("photo.jpg"), "{said:?}");
        assert!(
            !said.iter().any(|said| said.starts_with("Cannot play")),
            "{said:?}"
        );
        // (M6.1635: all of it. The Monitor let its output go as the playback ended, when its last period, 480 frames, might not
        // have been taken yet, and this let that many off.)
        let heard = disc.heard_of(LOUD);
        if heard + 2 >= whole as usize && heard <= whole as usize + 2 {
            return Ok(());
        }
        let played = disc.device.played.lock().unwrap();
        let found = format!(
            "the Monitor: {heard} frames heard, not {whole}: {:?}",
            played.silences()
        );
        Err((found, played.behind))
    });
    heard_as(&mut disc, &[(LOUD, whole)], |disc| {
        disc.preview(json!({ "from": { "timeline": made } }));
        disc.until_or_over(STUCK, |window| title(window).is_none())
    });
}

/// A chapter playlist goes from entry to entry: its sound is that of its chapters and no more, one after the other. (A chapter
/// was played a picture past its end, and the next was opened then.)
#[test]
fn a_playlists_entries_follow_without_a_break() {
    let Some(mut disc) = Disc::new("preview-entries", "dvd") else {
        return;
    };
    let film = disc.films[0].clone();
    // (The third chapter goes on where the second ends.)
    let list = disc.window.run(
        "chapterplaylist.create",
        json!({ "timeline": film, "name": "List" }),
    )["chapterPlaylist"]
        .clone();
    for chapter in [2, 0, 1, 2, 0] {
        let entry = json!({ "chapterPlaylist": list, "chapter": chapter });
        let _ = disc.window.run("chapterplaylist.addChapter", entry);
    }
    // (2, 0 to 2, 0.)
    let wanted = [(QUIET, pictures(5 * 20))];
    heard_as(&mut disc, &wanted, |disc| {
        disc.preview(json!({ "from": { "chapterPlaylist": list } }));
        let mut all = Vec::new();
        let started = Instant::now();
        // (M6.1684: with the longest between two looks, and the entries seen, for one that did not see them all: once in a
        // whole run of the tests, with all of their sound heard.)
        let mut looked = Instant::now();
        while let Some((_, entry)) = title(&disc.window) {
            disc.held = disc.held.max(looked.elapsed().as_secs_f64());
            looked = Instant::now();
            if all.last() != Some(&entry) {
                all.push(entry);
            }
            assert!(started.elapsed() < disccraft_test_support::LONGEST_WAIT);
            let _ = disc.window.pass(Vec::new());
            std::thread::sleep(Duration::from_millis(3));
        }
        if all != [1, 2, 3, 4, 5] {
            eprintln!("entries seen: {all:?}");
        }
        all == [1, 2, 3, 4, 5]
    });
    let (heard, _) = disc.heard();
    let sound: usize = heard
        .iter()
        .filter(|(loud, _)| *loud > 0.05)
        .map(|(_, count)| count)
        .sum();
    assert!(sound <= pictures(5 * 20) as usize, "{heard:?}");
}

/// The viewer goes elsewhere than to what was made ready: `what` of
/// [`what_was_made_ready_is_not_heard_when_something_else_comes`].
fn go_elsewhere(disc: &mut Disc, what: &str, other: &Value) {
    match what {
        "title" => disc.window.app.send_remote(RemoteKey::Title),
        "back" => {
            let state = disc
                .window
                .app
                .run_query("preview.chapter", json!({ "chapter": 1 }));
            disc.window.app.preview = crate::monitor::parse_preview_state(&state.unwrap());
        }
        "audio" | "subtitle" => {
            let state = disc.window.app.run_query(
                "preview.streams",
                json!({ what: 2 - i32::from(what == "subtitle") }),
            );
            disc.window.app.preview = crate::monitor::parse_preview_state(&state.unwrap());
        }
        "pause" => disc.window.app.preview_paused = true,
        "close" => disc.close(),
        // The other film's sound is gone.
        _ => {
            let gone = json!({ "timeline": other, "track": 0 });
            let _ = disc.window.run("timeline.removeAudioTrack", gone);
        }
    }
}

/// M6.1645: how long this thread is away, at least, while the preview goes past what a test waits for, to its end, in seconds
/// ([`what_was_made_ready_is_not_heard_when_something_else_comes`]): the first film plays for 1.33 s from its second chapter,
/// and the other for 2 s.
const AWAY: f64 = 1.0;

/// What was made ready is neither seen nor heard when the viewer goes elsewhere: the remote's Title and End Action keys, a
/// chapter back, another audio or subtitle track, a pause, the preview closed; nor when an edit makes it something else.
#[test]
fn what_was_made_ready_is_not_heard_when_something_else_comes() {
    let Some(mut disc) = Disc::new("preview-elsewhere", "dvd") else {
        return;
    };
    let [film, other] = disc.films.clone();
    disc.end_action(json!({ "timeline": other, "chapter": 0 }));
    let louder = sound(&disc.dir.join("loudest.wav"), pictures(60), LOUDEST);
    let louder = disc.window.run("asset.import", json!({ "path": louder }))["asset"].clone();
    let _ = disc.window.run(
        "timeline.addAudioTrack",
        json!({ "timeline": film, "asset": louder }),
    );
    let _ = disc.window.settle_media();
    let words = disc.dir.join("words.srt");
    std::fs::write(&words, "1\n00:00:00,100 --> 00:00:01,900\nWords\n").unwrap();
    let words = disc.window.run("asset.import", json!({ "path": words }))["asset"].clone();
    let _ = disc.window.run(
        "timeline.addSubtitleTrack",
        json!({ "timeline": film, "asset": words }),
    );
    for what in [
        "title", "back", "audio", "subtitle", "pause", "close", "edit",
    ] {
        // M6.1568: played again when the other film was heard before what comes instead took its place (at its key, in the
        // pass after a pause, or before the edit, which is made once): this thread had been held up past the end of the
        // first film, on a busy computer, and what was made ready came then, as it is to (once: a pass of 4.78 s, the first
        // film heard for 4,171 frames and the other for 52,800, with the Title key).
        let started = Instant::now();
        let limit = disccraft_test_support::LONGEST_WAIT;
        let second = |window: &Window| title(window).is_some_and(|at| at.0 == 2);
        loop {
            disc.held = 0.0;
            disc.preview(json!({ "from": { "timeline": film }, "chapter": 2 }));
            // (M6.1645: or until it stopped, as below.)
            let readied = disc.until_or_over(limit, |window| ready(window) == Some(true));
            let early = !readied || disc.heard_of(LOUD) > 0;
            let mut first = early && readied;
            if !early {
                go_elsewhere(&mut disc, what, &other);
                // M6.1585: what comes instead takes its place in the pass after the key, as after a pause: the other film may have
                // come first, while this thread was held up before that pass (once on a busy computer, after the Audio key: the
                // first film was heard to its end, the other for 736 frames, and then the first again from where it was last
                // seen, with its other sound).
                if what != "close" && what != "edit" {
                    let _ = disc.window.pass(Vec::new());
                }
                first = what != "edit" && disc.heard_of(LOUD) > 0;
            }
            // Past where the film would have ended, or to where it does now. (M6.1645: or until it stopped: this thread may be
            // away while the films go by, to the end of the second, on a busy computer. Once the preview stood stopped, with
            // nothing in it, and the test waited 600 s for what had gone by. Played again then.)
            let came = readied
                && !first
                && match what {
                    "title" | "pause" | "close" => {
                        disc.on_for(1.7);
                        true
                    }
                    "edit" => disc.until_or_over(limit, second),
                    _ => {
                        disc.until_or_over(limit, |window| {
                            ready(window) == Some(true) || second(window)
                        }) && disc.until_or_over(limit, second)
                    }
                };
            if came {
                break;
            }
            let why = if first {
                "the other film came first"
            } else {
                // (Only when this thread was away long enough for it, or the computer fell behind.)
                let behind = disc.device.played.lock().unwrap().behind;
                assert!(
                    behind || disc.held >= AWAY,
                    "gone by: {what}: {}",
                    disc.where_it_is()
                );
                "it went by"
            };
            assert!(started.elapsed() < limit, "never in time: {what}");
            eprintln!(
                "played again ({why}): {what}, the longest between two looks {:.2} s",
                disc.held
            );
            if early || what != "close" {
                disc.close();
            }
            // (M6.1645: the edit is made again: the other film's sound back first.)
            if what == "edit" && !early {
                let loud = disc.dir.join("loud.wav");
                let loud =
                    disc.window.run("asset.import", json!({ "path": loud }))["asset"].clone();
                let track = json!({ "timeline": other, "asset": loud });
                let _ = disc.window.run("timeline.addAudioTrack", track);
                let _ = disc.window.settle_media();
            }
        }
        if what == "edit" {
            disc.on_for(0.3);
        }
        let shown = title(&disc.window).map(|at| at.0);
        let wanted = match what {
            "title" | "close" => None,
            "pause" => Some(1),
            _ => Some(2),
        };
        assert_eq!(shown, wanted, "{what}");
        if what != "close" {
            disc.close();
        }
        let (heard, _) = disc.heard();
        // (M6.1568: for when the other film is heard: it was, for 2,400 frames after a pause, once on a busy computer, and
        // could not be made so again.)
        let late = format!(
            "fell behind {}, the longest between two looks {:.2} s",
            disc.device.played.lock().unwrap().behind,
            disc.held
        );
        let long = |wanted: f64| {
            let of = |(loud, _): &&(f32, usize)| (f64::from(*loud) - wanted).abs() < 0.05;
            heard
                .iter()
                .filter(of)
                .map(|(_, count)| *count)
                .sum::<usize>()
        };
        // (The moment between the end of the first film and the close is the second's.)
        let other_film = long(LOUD);
        match what {
            "back" | "audio" | "subtitle" => {
                // Heard after all of the first film, not in the middle of it (how long, up to the close, is the computer's).
                let is = |loud: f32, wanted: f64| (f64::from(loud) - wanted).abs() < 0.05;
                let from = heard.iter().position(|(loud, _)| is(*loud, LOUD));
                let after = from.map_or(&[][..], |from| &heard[from..]);
                let again = |(loud, _): &(f32, usize)| is(*loud, QUIET) || is(*loud, LOUDEST);
                assert!(!after.iter().any(again), "{what}: {heard:?} ({late})");
            }
            _ => assert_eq!(other_film, 0, "{what}: {heard:?} ({late})"),
        }
        assert_eq!(long(LOUDEST) > 0, what == "audio", "{what}: {heard:?}");
        if what == "edit" {
            break;
        }
    }
}

/// A slideshow's sound plays: its two clips one after the other without a break, over again when it loops, up to its end, where
/// its end action goes on to a film; after a pause from where it was. (There was no test of it.)
#[test]
fn a_slideshows_sound_plays_to_its_end() {
    let Some(mut disc) = Disc::new("preview-show-sound", "dvd") else {
        return;
    };
    let photo = disc.dir.join("one.png");
    let file = std::fs::File::create(&photo).unwrap();
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), 2, 2);
    encoder.set_color(png::ColorType::Rgb);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[90; 12]).unwrap();
    writer.finish().unwrap();
    let show = disc
        .window
        .run("slideshow.import", json!({ "paths": [photo, photo] }))["slideshow"]
        .clone();
    for slide in [0, 1] {
        let long = json!({ "slideshow": show, "slide": slide, "seconds": 1 });
        let _ = disc.window.run("slideshow.setSlideDuration", long);
    }
    let _ = disc.window.run(
        "slideshow.setTransition",
        json!({ "slideshow": show, "kind": "none" }),
    );
    for (name, loud) in [("first.wav", QUIET), ("second.wav", LOUDEST)] {
        let clip = sound(&disc.dir.join(name), 28_800, loud);
        let clip = disc.window.run("asset.import", json!({ "path": clip }))["asset"].clone();
        let _ = disc.window.run(
            "slideshow.addAudioClip",
            json!({ "slideshow": show, "asset": clip }),
        );
    }
    let _ = disc.window.run(
        "slideshow.setAudioOptions",
        json!({ "slideshow": show, "loop": true }),
    );
    let film = disc.films[1].clone();
    let _ = disc.window.run(
        "slideshow.setEndAction",
        json!({ "slideshow": show, "target": { "timeline": film, "chapter": 0 } }),
    );
    let _ = disc.window.settle_media();
    let from = json!({ "from": { "slideshow": show } });
    // (Two slides of a second.)
    let rest = 96_000 - 3 * 28_800;
    let wanted = [
        (QUIET, 28_800),
        (LOUDEST, 28_800),
        (QUIET, 28_800),
        (LOUDEST, rest),
        (LOUD, 9_600),
    ];
    heard_as(&mut disc, &wanted, |disc| {
        disc.preview(from.clone());
        disc.until(|window| title(window).is_some_and(|at| at.0 == 2));
        let ready = was_ready(disc);
        disc.on_for(0.4);
        ready
    });
    // Paused in the second clip: silent, and on from there.
    crate::ui_test::unless_behind(|| {
        disc.preview(from.clone());
        disc.until(|window| window.app.preview_position().is_some_and(|at| at > 0.8));
        disc.window.app.preview_paused = true;
        disc.on_for(0.3);
        assert_eq!(disc.device.played.lock().unwrap().open, 0);
        // M6.1585: where the show's clock stopped, which its sound goes on from: the picture shown may be from before that, when
        // this thread was held up between the pass that showed it and the one that paused (once on a busy computer: the sound
        // went on in the third clip, and the picture was of the second, at 0.91 s).
        let paused = disc.window.app.preview_show_paused_at().unwrap();
        let before = disc.device.played.lock().unwrap().samples.len();
        disc.window.app.preview_paused = false;
        let device = disc.device.clone();
        let after = move || {
            let played = device.played.lock().unwrap();
            let mut after = played.samples.iter().skip(before);
            after.find(|sample| sample.abs() > 0.01).copied()
        };
        disc.until(|_| after().is_some());
        disc.close();
        let after = after().unwrap();
        if after.abs() > 0.8 {
            return Ok(());
        }
        // (The second clip ends at 1.2 seconds: this thread, or the decoder, may be held up past that.)
        let behind = disc.device.played.lock().unwrap().behind;
        Err((format!("{after} from {paused}"), paused > 1.1 || behind))
    });
}

/// M6.1595: how long after an output that came back opened its sound starts, at most, in seconds: as long as a sound waits at
/// a join for its playback's first picture (the engine's `SOUND_WAIT`). The playback starts again from the playhead (M6.1528)
/// and is heard from its first picture on, which the decoder makes after it has opened the file again: on a busy computer
/// once 0.16 s after the output opened (of the 0.2 s after this thread saw it open, 0.04 s were heard). Later than this, the
/// decoder was held up.
const SOUND_COMES_BACK: f64 = 0.3;

/// An output that is lost in the middle of a clip: the sound goes on from there on the one there is then (it was gone to the
/// clip's end), in the preview as in the Monitor; when there is none, as soon as there is one again (M6.1595: within
/// [`SOUND_COMES_BACK`] after it opened, and for 0.2 s from there).
#[test]
fn a_lost_output_comes_back_in_the_middle_of_a_clip() {
    let Some(mut disc) = Disc::new("preview-lost-output", "dvd") else {
        return;
    };
    let film = disc.films[0].clone();
    let id = disccraft_project::TimelineId(film.as_u64().unwrap());
    let ctx = disc.window.ctx.clone();
    for (monitor, gone) in [(false, false), (false, true), (true, false), (true, true)] {
        crate::ui_test::unless_behind(|| {
            disc.window.app.sound_returns = (None, None);
            disc.held = 0.0;
            if monitor {
                disc.device = Written::default();
                written::open_on(Some(&disc.device));
                disc.window.app.select(Selection::Timeline(id));
                disc.window.app.start_playback_at(&ctx, id, 0.0);
            } else {
                disc.preview(json!({ "from": { "timeline": film } }));
            }
            let at = move |window: &Window| {
                if monitor {
                    crate::timeline_view::playhead_seconds(&window.ctx, id)
                } else {
                    window.app.preview_position().unwrap_or(0.0)
                }
            };
            disc.until(|window| at(window) > 0.3);
            let lost_at = at(&disc.window);
            disc.device.state.gone.store(gone, SeqCst);
            disc.device.state.lost.fetch_add(1, SeqCst);
            if gone {
                // (Looked for once a second.)
                disc.until(|window| at(window) > 0.6);
                // (M6.1595: once on a busy computer it was not 1, and the lock held while the assertion failed stopped the
                // output's thread too: how many, where each began, and when, are told.)
                let (opened, starts) = {
                    let played = disc.device.played.lock().unwrap();
                    (played.opened, played.starts.clone())
                };
                assert_eq!(
                    opened,
                    1,
                    "{monitor}: lost at {lost_at:.2} s, at {:.2} s; begun at the frames {starts:?}, the longest between two \
                     looks {:.2} s",
                    at(&disc.window),
                    disc.held
                );
                disc.device.state.gone.store(false, SeqCst);
            }
            let again = Instant::now();
            let device = disc.device.clone();
            let opened = || device.played.lock().unwrap().opened == 2;
            disc.until(|window| {
                opened() || again.elapsed().as_secs_f64() > 1.4 || at(window) > 1.95
            });
            let (back_at, waited) = (at(&disc.window), again.elapsed().as_secs_f64());
            let back = opened() && back_at < 1.95;
            // M6.1595: the 0.2 s are from when its sound is there (once on a busy computer, it came 0.16 s after the output
            // opened: SOUND_COMES_BACK). How many frames into the output that came back that is.
            let silent = |played: &written::Played| {
                let start = *played.starts.get(1)?;
                let after = played.samples.get(start..)?;
                after.iter().position(|sample| sample.abs() > 0.05)
            };
            let (device, seen) = (disc.device.clone(), Instant::now());
            disc.until(|_| {
                let there = silent(&device.played.lock().unwrap()).is_some();
                !back || there || seen.elapsed().as_secs_f64() > 2.0
            });
            disc.on_for(0.2);
            // Lost again: not at once.
            disc.device.state.lost.fetch_add(1, SeqCst);
            disc.on_for(0.1);
            let opened = disc.device.played.lock().unwrap().opened;
            if monitor {
                disc.window.app.stop_playback();
            } else {
                disc.close();
            }
            let played = disc.device.played.lock().unwrap();
            let is_loud = |sample: &&f32| sample.abs() > 0.05;
            let loud = played.samples.iter().filter(is_loud).count();
            let silent = silent(&played);
            let late = silent.map(|frames| frames as f64 / f64::from(played.rate.max(1)));
            let heard = late.map_or_else(|| "never".to_owned(), |late| format!("{late:.3} s"));
            let start = played
                .starts
                .get(1)
                .copied()
                .unwrap_or(played.samples.len());
            let before = played.samples.iter().take(start).filter(is_loud).count();
            // (A pass takes a few hundredths of a second.)
            let found = format!(
                "{monitor} {gone}: {back} {opened} {loud}, held {:.2}; lost at {lost_at:.2} s, back at {back_at:.2} s \
                 {waited:.2} s later, heard {heard} after it opened; {before} heard before, {} after",
                disc.held,
                loud - before
            );
            let late = late.is_none_or(|late| late > SOUND_COMES_BACK);
            if back && opened == 2 && !late && loud > 14_400 + 4_800 {
                return Ok(());
            }
            // (A sound that does not come back at all is not let off.)
            let held_up = silent.is_some() && late;
            Err((found, disc.held > 0.2 || played.behind || held_up))
        });
    }
}

/// Whether the preview's menu plays, rendered.
fn menu_plays(window: &Window) -> bool {
    window
        .app
        .preview_motion
        .as_ref()
        .is_some_and(|play| play.plays())
}

/// A title's end action leads to a motion menu, which plays over and over from its loop point: all on one output, each on the
/// frame where the one before ends; the menu was made ready while the title played.
#[test]
fn a_motion_menu_follows_its_title_and_itself_without_a_break() {
    for kind in ["dvd", "bluRay"] {
        let Some(mut disc) = Disc::new("preview-menu-again", kind) else {
            return;
        };
        let menu = disc.menu.clone();
        disc.make_it_move(kind == "dvd");
        disc.end_action(json!({ "menu": menu, "button": null }));
        disc.render_menu();
        let film = disc.films[0].clone();
        let wanted = [(QUIET, pictures(60)), (LOUDEST, pictures(75))];
        heard_as(&mut disc, &wanted, |disc| {
            disc.preview(json!({ "from": { "timeline": film } }));
            disc.until(menu_plays);
            disc.on_for(3.0);
            true
        });
    }
}

/// M6.1538: a motion menu plays as often as its loop count says, the later plays from its loop point, and its end action goes on,
/// on the frame where the last play ends and on the same output: the title was made ready while the menu played. (It played over
/// and over.)
#[test]
fn a_motion_menu_plays_as_often_as_on_the_disc_and_goes_on() {
    for kind in ["dvd", "bluRay"] {
        let Some(mut disc) = Disc::new("preview-menu-count", kind) else {
            return;
        };
        disc.make_it_move(kind == "dvd");
        let menu = disc.menu.clone();
        disc.end_action(json!({ "menu": menu, "button": null }));
        // (Three plays: M6.1668, the count is the plays after the first.)
        disc.menu_does("menu.setLoops", "loops", json!(2));
        let film = disc.films[1].clone();
        let film = json!({ "timeline": film, "chapter": 0 });
        disc.menu_does("menu.setEndAction", "target", film);
        disc.render_menu();
        let film = disc.films[0].clone();
        let again = if kind == "dvd" { 20 } else { 30 };
        let all = 30 + 2 * again;
        let wanted = [
            (QUIET, pictures(60)),
            (LOUDEST, pictures(all)),
            (LOUD, pictures(40)),
        ];
        heard_as(&mut disc, &wanted, |disc| {
            disc.preview(json!({ "from": { "timeline": film } }));
            let device = disc.device.clone();
            let long = pictures(60 + all + 40) as usize;
            let heard = || device.played.lock().unwrap().samples.len();
            disc.until(|window| title(window).is_some_and(|at| at.0 == 2) || heard() > 2 * long);
            let ready = was_ready(disc);
            disc.until(|_| heard() > long + 4_800);
            ready
        });
    }
}

/// M6.1684: a window held up at the end of a title for longer than the first play of the motion menu after it (a second) has
/// the play after that one ready in time: the menu's sound goes on from play to play without a break. The window allows for
/// the longest it went without looking at the preview lately: held up as long when the title started (as on a busy computer,
/// where that comes again and again). (The play after the next was made ready only once the next one showed, after the window
/// came back, as the output was to take its sound: on a busy computer, that came late, 12,336 frames of silence after the
/// first play with 1.2 s between two looks.)
#[test]
fn a_motion_menu_after_a_window_held_up_plays_on_without_a_break() {
    for kind in ["dvd", "bluRay"] {
        let Some(mut disc) = Disc::new("preview-menu-held-up", kind) else {
            return;
        };
        disc.make_it_move(kind == "dvd");
        let menu = disc.menu.clone();
        disc.end_action(json!({ "menu": menu, "button": null }));
        disc.menu_does("menu.setLoops", "loops", json!(2));
        let film = disc.films[1].clone();
        let film = json!({ "timeline": film, "chapter": 0 });
        disc.menu_does("menu.setEndAction", "target", film);
        disc.render_menu();
        let film = disc.films[0].clone();
        let again = if kind == "dvd" { 20 } else { 30 };
        let all = 30 + 2 * again;
        let wanted = [
            (QUIET, pictures(60)),
            (LOUDEST, pictures(all)),
            (LOUD, pictures(40)),
        ];
        let at = |window: &Window| {
            let first = title(window).is_some_and(|at| at.0 == 1);
            window.app.preview_position().filter(|_| first)
        };
        let limit = disccraft_test_support::LONGEST_WAIT;
        crate::ui_test::unless_behind(|| {
            disc.preview(json!({ "from": { "timeline": film } }));
            // (1.5 s: longer than the hold to come.)
            disc.until(|window| at(window).is_some());
            std::thread::sleep(Duration::from_millis(1_500));
            disc.held = 0.0;
            let near = |window: &Window| at(window).is_none_or(|at| at >= 1.8);
            let _ = disc.until_or_over(limit, near);
            let (made, away) = (disc.window.app.menu_plays_made_ready(), disc.held);
            // (This thread itself away for long before the title's end, or after it: played again.)
            if away > 0.25 || at(&disc.window).is_none_or(|at| at >= 1.95) {
                disc.close();
                let late = format!("away {away:.2} s, at {:?}", at(&disc.window));
                return Err((late, true));
            }
            let device = disc.device.clone();
            if made < 2 {
                disc.close();
                return Err((format!("made ready after the title: {made}"), false));
            }
            std::thread::sleep(Duration::from_millis(1_200));
            let long = pictures(60 + all + 40) as usize;
            let heard = || device.played.lock().unwrap().samples.len();
            disc.until(|window| title(window).is_some_and(|at| at.0 == 2) || heard() > 2 * long);
            disc.until(|_| heard() > long + 4_800);
            disc.close();
            let (heard, opened) = disc.heard();
            if opened == 1 && is_heard_as(&heard, &wanted) {
                return Ok(());
            }
            let behind = disc.device.played.lock().unwrap().behind;
            let found =
                format!("{wanted:?}: {opened} {heard:?}, made ready after the title {made}");
            Err((found, behind))
        });
    }
}

/// M6.1538: one that is played once and has no end action stays on its last picture, silent. (It played again.)
#[test]
fn a_motion_menu_played_once_stays() {
    let Some(mut disc) = Disc::new("preview-menu-once", "dvd") else {
        return;
    };
    disc.make_it_move(true);
    disc.menu_does("menu.setLoops", "loops", json!("once"));
    disc.render_menu();
    let wanted = [(LOUDEST, pictures(30)), (0.0, pictures(20))];
    heard_as(&mut disc, &wanted, |disc| {
        disc.preview(json!({}));
        disc.until(menu_plays);
        // Two seconds of what is heard from its first sound on, or up to where its output is closed again (M6.1568: not two
        // seconds of the clock from where it plays: its sound starts with its first picture, which, on a busy computer, came
        // later, and the silence after it was cut short).
        let device = disc.device.clone();
        let (plays, first) = (Instant::now(), std::cell::Cell::new(None));
        disc.until(|_| {
            let played = device.played.lock().unwrap();
            if first.get().is_none() && !played.samples.is_empty() {
                first.set(Some(plays.elapsed().as_secs_f64()));
            }
            played.samples.len() >= 96_000 || (played.opened > 0 && played.open == 0)
        });
        if let Some(first) = first.get() {
            eprintln!("its first sound {first:.2} s after it played");
        }
        menu_plays(&disc.window)
    });
    let (heard, _) = disc.heard();
    assert_eq!(heard.len(), 2, "{heard:?}");
}

/// M6.1538: the time of a still menu, and of a motion menu that is not rendered, goes by, and its end action runs. Another button
/// highlighted does not start the time again; one that leads nowhere does on a DVD, whose menu starts over, and not on a Blu-ray.
/// (The menu stayed until a button was pressed.)
#[test]
fn a_menus_time_goes_by() {
    for (kind, moves, seconds) in [
        ("dvd", false, 1.4),
        ("bluRay", false, 1.0),
        ("dvd", true, 1.0),
    ] {
        let Some(mut disc) = Disc::new("preview-menu-time", kind) else {
            return;
        };
        let menu = disc.menu.clone();
        let nowhere = json!({ "menu": menu, "label": "Nowhere" });
        let _ = disc.window.run("menu.addButton", nowhere);
        if moves {
            disc.make_it_move(true);
        } else {
            disc.menu_does("menu.setDuration", "seconds", json!(1));
        }
        // It stays without an end action.
        if !moves {
            disc.preview(json!({}));
            disc.on_for(seconds + 0.4);
            assert!(disc.window.app.preview.menu.is_some());
            disc.close();
        }
        let film = disc.films[1].clone();
        let film = json!({ "timeline": film, "chapter": 0 });
        disc.menu_does("menu.setEndAction", "target", film);
        for (keys, starts) in [
            (vec![], 1),
            (vec![RemoteKey::Down], 1),
            (
                vec![RemoteKey::Down, RemoteKey::Down, RemoteKey::Enter],
                if kind == "dvd" { 2 } else { 1 },
            ),
        ] {
            let name = format!("{kind} {moves} {}", keys.len());
            crate::ui_test::unless_behind(|| {
                let opened = Instant::now();
                disc.preview(json!({}));
                let _ = disc.window.pass(Vec::new());
                disc.on_for(0.5);
                let pressed = Instant::now();
                for key in &keys {
                    disc.window.app.send_remote(*key);
                }
                let number =
                    |disc: &Disc| disc.window.app.preview.menu_play.map(|play| play.number);
                let plays = number(&disc);
                let since = if starts == 2 { pressed } else { opened };
                disc.until(|window| {
                    title(window).is_some() || opened.elapsed().as_secs_f64() > 3.0 + seconds
                });
                let took = since.elapsed().as_secs_f64();
                let late = opened.elapsed().as_secs_f64() > 3.0;
                let gone = title(&disc.window) == Some((2, 1));
                disc.close();
                // (On a busy computer the title may have come before the keys.)
                if gone && plays == Some(starts) && took >= seconds - 0.01 && !late {
                    return Ok(());
                }
                let found = format!("{name}: {gone} {plays:?} after {took:.2}");
                Err((found, disc.held > 0.3 && (late || plays.is_none())))
            });
        }
    }
}

/// How long the preview stands still and is silent over its joins (M6.1528): the title of `DISCCRAFT_JOIN_FILES`' film ends in a
/// motion menu, that plays `DISCCRAFT_JOIN_PLAYS` times, and its button leads to the film again (the viewer's key: not known
/// ahead); `DISCCRAFT_JOIN_ROUNDS` times. The files are the film, the menu's background and its sound.
#[test]
#[ignore = "a measurement"]
fn preview_joins_measured() {
    let number = |name: &str, or: usize| std::env::var(name).map_or(or, |n| n.parse().unwrap());
    let files = std::env::var("DISCCRAFT_JOIN_FILES").unwrap();
    let files: Vec<&str> = files.split(';').collect();
    let dir = disccraft_test_support::TempDir::new("preview-measured").unwrap();
    let mut window = Window::new();
    window.app.language = crate::i18n::Language::En;
    window.app.build_path = dir.join("disc").to_string_lossy().into_owned();
    let made = window.run("timeline.import", json!({ "paths": [files[0]] }));
    let film = made["timelines"][0].clone();
    let back = window.run("asset.import", json!({ "path": files[1] }))["asset"].clone();
    let menu = window.run("menu.create", json!({ "name": "Main" }))["menu"].clone();
    let _ = window.run(
        "menu.setBackground",
        json!({ "menu": menu, "video": back, "seconds": 3 }),
    );
    let sound = window.run("asset.import", json!({ "path": files[2] }))["asset"].clone();
    let _ = window.run("menu.setAudio", json!({ "menu": menu, "asset": sound }));
    let play =
        json!({ "menu": menu, "label": "Play", "target": { "timeline": film, "chapter": 0 } });
    let _ = window.run("menu.addButton", play);
    let target = json!({ "menu": menu, "button": null });
    let _ = window.run("nav.setFirstPlay", json!({ "target": target }));
    let _ = window.run(
        "timeline.setEndAction",
        json!({ "timeline": film, "target": target }),
    );
    let _ = window.settle_media();
    window.app.open_project_preview(json!({}));
    let _ = window.settle();
    let _ = window.click("Render");
    let shown = |window: &Window| {
        window
            .app
            .preview_position()
            .map(|at| (true, at))
            .or_else(|| {
                let at = window.app.preview_motion.as_ref()?.shown()?;
                Some((false, at))
            })
    };
    let started = Instant::now();
    while shown(&window).is_none() {
        assert!(
            started.elapsed() < disccraft_test_support::LONGEST_WAIT,
            "{}",
            window.app.status
        );
        let _ = window.pass(Vec::new());
        std::thread::sleep(Duration::from_millis(5));
    }
    let ctx = window.ctx.clone();
    window.app.close_project_preview_window(&ctx);
    window.app.preview_motion = None;
    for round in 0..number("DISCCRAFT_JOIN_ROUNDS", 3) {
        let device = Written::default();
        written::open_on(Some(&device));
        window
            .app
            .open_project_preview(json!({ "from": { "timeline": film } }));
        let mut last: Option<((bool, f64), Instant)> = None;
        let (mut gaps, mut plays, mut pressed) = (Vec::new(), 0, None);
        let mut longest = 0.0_f64;
        loop {
            let pass = Instant::now();
            let _ = window.pass(Vec::new());
            longest = longest.max(pass.elapsed().as_secs_f64() * 1000.0);
            let now = Instant::now();
            let Some(at) = shown(&window) else {
                continue;
            };
            if last.is_some_and(|(before, _)| before == at) {
                std::thread::sleep(Duration::from_millis(2));
                continue;
            }
            if let Some((before, when)) = last
                && (before.0 != at.0 || at.1 < before.1)
            {
                let ms = |from: Instant| ((now - from).as_secs_f64() * 1000.0).round();
                if at.0 {
                    gaps.push(("key to film", ms(pressed.unwrap())));
                } else {
                    let what = if before.0 {
                        "film to menu"
                    } else {
                        "menu again"
                    };
                    gaps.push((what, ms(when) - 33.0));
                    plays += 1;
                }
            }
            last = Some((at, now));
            if at.0 && pressed.is_some_and(|key: Instant| key.elapsed().as_secs_f64() > 1.0) {
                break;
            }
            if !at.0
                && plays >= number("DISCCRAFT_JOIN_PLAYS", 3)
                && at.1 > 0.5
                && pressed.is_none()
            {
                pressed = Some(now);
                window.app.send_remote(RemoteKey::Enter);
            }
        }
        window.app.close_project_preview_window(&ctx);
        window.app.preview_motion = None;
        let _ = window.pass(Vec::new());
        let _ = window.pass(Vec::new());
        written::open_on(None);
        let played = device.played.lock().unwrap();
        let silences = played.silences();
        let silences: Vec<f64> = silences
            .iter()
            .map(|frames| (*frames as f64 / 48.0).round())
            .collect();
        println!(
            "round {round}: still (ms) {gaps:?}; silent (ms) {silences:?}; {} outputs; longest pass (ms) {longest:.0}",
            played.opened
        );
    }
}

/// M6.1643: with a big buffer chosen for the output (4,096 frames, 8,192), the start of the sound is heard: on the Monitor, played
/// from the start, again from where it was stopped (K, and Play), and on from where the playhead was moved to while it played;
/// and in the preview. The output's first buffer after the first picture came nearly a buffer after it (85 ms, 171 ms), later
/// than the sound may start (80 ms), and so much was skipped: 3,911 to 3,995 frames and 8,016 to 8,102 where it was measured.
/// With the device's own buffer and one of 480 chosen, as before.
#[test]
fn the_start_of_the_sound_is_heard_with_a_big_buffer() {
    let Some(mut disc) = Disc::new("start-big-buffer", "dvd") else {
        return;
    };
    let film = disc.films[0].clone();
    let id = disccraft_project::TimelineId(film.as_u64().unwrap());
    let ctx = disc.window.ctx.clone();
    for buffer in [0, 480, 4_096, 8_192] {
        for scene in ["start", "again", "moved", "preview"] {
            crate::ui_test::unless_behind(|| {
                disc.held = 0.0;
                disc.device = Written {
                    buffer,
                    ..Written::default()
                };
                let mut from = 0.0;
                if scene == "preview" {
                    disc.preview(json!({ "from": { "timeline": film } }));
                    disc.until(|window| title(window).is_none());
                    let _ =
                        disc.until_or_over(2 * STUCK, |window| window.app.preview_before.is_none());
                    disc.close();
                } else {
                    written::open_on(Some(&disc.device));
                    disc.window.app.select(Selection::Timeline(id));
                    disc.window.app.start_playback_at(&ctx, id, 0.0);
                    if scene != "start" {
                        let _ = monitor_until(&mut disc, STUCK, |_| {
                            crate::timeline_view::playhead_seconds(&ctx, id) > 0.5
                        });
                        if scene == "again" {
                            disc.window.app.toggle_playback(&ctx);
                            std::thread::sleep(Duration::from_millis(100));
                            from = crate::timeline_view::playhead_seconds(&ctx, id);
                            disc.window.app.toggle_playback(&ctx);
                        } else {
                            // (To picture 30.)
                            from = 1.001;
                            crate::timeline_view::set_playhead_seconds(&ctx, id, from);
                        }
                    }
                    let _ = monitor_until(&mut disc, 2 * STUCK, |app| {
                        app.playback.is_none()
                            && app.play_on.is_none()
                            && app.monitor_heard.is_none()
                    });
                    disc.window.app.stop_playback();
                    let _ = disc.window.pass(Vec::new());
                    written::open_on(None);
                }
                let played = disc.device.played.lock().unwrap();
                // (What the output opened last played.)
                let last = played.starts.last().copied().unwrap_or(0);
                let quiet = |sample: &&f32| {
                    (f64::from((sample.abs() * 10.0).round() / 10.0) - QUIET).abs() < 0.01
                };
                let heard = played
                    .samples
                    .get(last..)
                    .unwrap_or_default()
                    .iter()
                    .filter(quiet)
                    .count();
                // `as`: frames of a second.
                let wanted = pictures(60) as usize - (from * 48_000.0).round() as usize;
                let opened = if from > 0.0 { 2 } else { 1 };
                if heard + 2 >= wanted && heard <= wanted + 2 && played.opened == opened {
                    return Ok(());
                }
                let found = format!(
                    "{buffer} {scene}: {heard} frames heard from {from}, not {wanted}, {} outputs opened",
                    played.opened
                );
                Err((found, played.behind))
            });
        }
    }
}
