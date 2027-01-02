//! M6.1718: the window's thread reads no Matroska file through. The estimate counts the bytes and the frames of the video of
//! a Matroska file that goes on a Blu-ray as it is, and all of the file is read for them; the window's pass asked for them
//! when it began the Project Preview of a title of the disc and when it worked out the disc's usage itself (ROM content
//! chosen), and read the file through when it was not remembered (one new to the media cache, or one whose video's bytes
//! alone 0.1.0-alpha.31 remembered): 1.15 s for 877 MB that the system had in memory, half a minute for 5 GB from a hard
//! disk. Now it is read on a thread of its own; the usage worked out meanwhile is worked out again (off the window's
//! thread, which waits for that reading) without an edit; and Revert to Original, whose transcodes are found by the rates
//! of the titles, which depend on it, is done once it is read. ffmpeg makes the sources (skipped without it).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::i18n::{tl, tlf};
use crate::ui_test::Window;
use disccraft_project::{AssetId, BdCodec, BdVideo, TimelineId};
use disccraft_test_support::{LONGEST_WAIT, TempDir, ffmpeg, fixtures, make_fixture};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

/// Two seconds of 1080p23.976 H.264 that goes on a Blu-ray as it is, in the Matroska file `path`, made by `ffmpeg` (with
/// `sound`, six channels of 24-bit PCM besides, more bytes than the video's); whether it could be made.
fn film(ffmpeg: &Path, path: &Path, sound: bool) -> bool {
    let mut command = Command::new(ffmpeg);
    let _ = command
        .args(["-v", "error", "-y", "-threads", "4", "-f", "lavfi", "-i"])
        .arg("testsrc2=s=1920x1080:r=24000/1001:d=2,noise=alls=16:allf=t,format=yuv420p");
    if sound {
        let _ = command
            .args(["-f", "lavfi", "-i", "anoisesrc=d=2:c=pink:r=48000:a=0.5"])
            .args(["-ac", "6", "-c:a", "pcm_s24le"]);
    }
    command
        .args(["-c:v", "libx264", "-preset", "ultrafast"])
        .args(["-profile:v", "high", "-level", "4.1", "-b:v", "6M"])
        .args(["-g", "24", "-bf", "2", "-x264-params"])
        .arg("bluray-compat=1:slices=4:aud=1:vbv-maxrate=8000:vbv-bufsize=8000:open-gop=0:scenecut=0")
        .arg(path)
        .status()
        .is_ok_and(|status| status.success())
}

/// Two seconds of 640 x 480 video at 29.97 with a tone (H.264 and AAC in an MP4, the fixture `name`), which a Blu-ray of
/// 1080p23.976 converts.
fn converted(ffmpeg: &Path, name: &str) -> PathBuf {
    let video = fixtures().join(name);
    make_fixture(&video, |part| {
        Command::new(ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg("testsrc2=size=640x480:rate=30000/1001,noise=alls=20:allf=t")
            .args(["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000"])
            .args(["-t", "2", "-c:v", "libx264", "-preset", "ultrafast"])
            .args(["-crf", "20", "-pix_fmt", "yuv420p", "-c:a", "aac"])
            .args(["-shortest", "-f", "mp4"])
            .arg(part)
            .status()
            .is_ok_and(|status| status.success())
    })
    .unwrap();
    video
}

/// The files marked `mark` are read through later, until this goes (also when the test fails before it lets them).
struct Held(&'static str);

impl Held {
    fn on(mark: &'static str) -> Self {
        let _ = disccraft_build::matroska_reads_for_tests(mark);
        disccraft_build::slow_matroska_reads_for_tests(mark, LONGEST_WAIT);
        Self(mark)
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        disccraft_build::slow_matroska_reads_for_tests(self.0, Duration::ZERO);
    }
}

/// A window that does not wait for what is read on threads of their own (as on screen), with an HD Blu-ray (1080p23.976,
/// H.264) built in `dir` of a title of two clips of `film` (the pictures put after a clip are counted of a title of more
/// than one: its frames are asked for), set up as from its menus.
fn window_of(dir: &Path, film: &Path) -> (Window, TimelineId) {
    let mut window = Window::new();
    // (The first passes set it up.)
    for _ in 0..3 {
        let _ = window.pass(Vec::new());
    }
    window.app.wait_reads = false;
    window.app.wait_refresh = false;
    window.app.build_path = dir.join("disc").display().to_string();
    let _no_wait = disccraft_build::NoWait::begin(true);
    let _ = window.run("disc.setKind", json!({ "kind": "bluRay" }));
    window.app.session.project.settings.bd_video = BdVideo::Hd1080p23;
    window.app.session.project.settings.bd_codec = BdCodec::H264;
    let asset = import(&mut window, film);
    let timeline = title_of(&mut window, asset);
    let project = &mut window.app.session.project;
    project
        .timelines
        .get_mut(&timeline)
        .unwrap()
        .more_video
        .push(asset);
    let _ = window.run(
        "nav.setFirstPlay",
        json!({ "target": { "timeline": timeline.0, "chapter": 0 } }),
    );
    (window, timeline)
}

fn import(window: &mut Window, path: &Path) -> AssetId {
    AssetId(
        window.run("asset.import", json!({ "path": path }))["asset"]
            .as_u64()
            .unwrap(),
    )
}

fn title_of(window: &mut Window, asset: AssetId) -> TimelineId {
    let made = window.run("timeline.create", json!({ "asset": asset.0 }));
    TimelineId(made["timeline"].as_u64().unwrap())
}

/// Passes until `done` (`LONGEST_WAIT` at the most); whether it came.
fn passes_until(window: &mut Window, mut done: impl FnMut(&Window) -> bool) -> bool {
    let started = Instant::now();
    while !done(window) {
        if started.elapsed() > LONGEST_WAIT {
            return false;
        }
        let _ = window.pass(Vec::new());
        std::thread::sleep(Duration::from_millis(20));
    }
    true
}

/// The disc's estimate as a thread that waits works it out (this one, once the file is read: the command line's).
fn usage_waited(window: &mut Window) -> Option<u64> {
    let value = window.app.session.execute("disc.usage", &json!({})).ok()?;
    crate::build_panel::parse_usage(&value).map(|usage| usage.estimated_bytes)
}

/// While the Matroska file of a title is read (held so), the window goes on: passes, the Project Preview of the title begun,
/// the usage worked out on its thread; it reads nothing through itself, and the usage it shows is the disc's once the file
/// is read, with no edit between.
#[test]
fn the_window_reads_no_matroska_file_through() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("m1718-window").unwrap();
    let path = dir.join("m1718-window.mkv");
    if !film(&ffmpeg, &path, false) {
        eprintln!("ffmpeg cannot make H.264 (no libx264?); skipping");
        return;
    }
    let held = Held::on("m1718-window");
    let mine = disccraft_build::matroska_read_throughs();
    let (mut window, _) = window_of(&dir, &path);
    for _ in 0..3 {
        let _ = window.pass(Vec::new());
    }
    let dirty = {
        let _no_wait = disccraft_build::NoWait::begin(true);
        drop(window.app.start_preview_title((1, 1), None, None));
        let _ = window.app.refresh_usage();
        window.app.usage_dirty
    };
    let meanwhile = (
        disccraft_build::matroska_read_throughs() - mine,
        disccraft_build::file_still_looked_at(&path),
        dirty,
    );
    drop(held);
    let read = passes_until(&mut window, |_| {
        !disccraft_build::file_still_looked_at(&path)
    });
    let wanted = usage_waited(&mut window);
    let shown = passes_until(&mut window, |window| {
        window.app.refresh_job.is_none()
            && !window.app.usage_dirty
            && window.app.usage.as_ref().map(|usage| usage.estimated_bytes) == wanted
    });
    assert_eq!(
        (
            meanwhile,
            read,
            shown,
            disccraft_build::matroska_read_throughs() - mine,
            disccraft_build::matroska_reads_for_tests("m1718-window")
        ),
        ((0, true, true), true, true, 0, 1),
        "the disc's estimate {wanted:?}, the window's {:?}",
        window.app.usage.as_ref().map(|usage| usage.estimated_bytes)
    );
}

/// Revert to Original of a video converted for a disc whose title of a Matroska file is being read (held so): it is done
/// once the file is read, and takes out that video's transcodes alone; the window reads nothing through meanwhile. Done at
/// once on the window's thread, which does not wait for the reading, it took out the video's sound and left its video in
/// the cache (looked for under the name of another rate).
#[test]
fn revert_to_original_asked_while_a_matroska_file_is_read_takes_out_that_videos_alone() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("m1718-revert").unwrap();
    let path = dir.join("m1718-revert.mkv");
    if !film(&ffmpeg, &path, true) {
        eprintln!("ffmpeg cannot make H.264 (no libx264?); skipping");
        return;
    }
    let (first, second) = (
        converted(&ffmpeg, "title_conversion_480.mp4"),
        converted(&ffmpeg, "title_conversion_480_second.mp4"),
    );
    let (mut window, _) = window_of(&dir, &path);
    // A disc that the titles fill (14 MB): their rates, and so the names of their transcodes, depend on the bytes of the
    // Matroska file's video, which the file's size (its sound has more bytes) would stand in for (on a disc with room to
    // spare they are at their highest whatever is counted).
    let _ = window.run(
        "disc.setCapacity",
        json!({ "capacity": { "custom": { "bytes": 14_000_000 } } }),
    );
    let (reverted, kept) = {
        let _no_wait = disccraft_build::NoWait::begin(true);
        let assets = (import(&mut window, &first), import(&mut window, &second));
        let _ = (
            title_of(&mut window, assets.0),
            title_of(&mut window, assets.1),
        );
        assets
    };
    // Transcode Now (a job: it waits for what it needs), then the Matroska file as a new one (its time changed): what is
    // known of it is not any more.
    let options = window.app.cache_options().unwrap();
    disccraft_build::transcode_now(&window.app.session.project, &options, None, &mut |_, _| {})
        .unwrap();
    let cache = disccraft_build::cache_dir(&options);
    let status = |window: &Window| {
        let statuses = disccraft_build::transcode_status(&window.app.session.project, Some(&cache));
        [reverted, kept].map(|asset| statuses.get(&asset).copied())
    };
    let made = status(&window);
    let later = std::time::SystemTime::now() + Duration::from_secs(60);
    std::fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(later)
        .unwrap();
    let files = |cache: &Path| {
        let mut names: Vec<_> = std::fs::read_dir(cache)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        names.sort();
        names
    };
    let before = files(&cache);

    let held = Held::on("m1718-revert");
    let mine = disccraft_build::matroska_read_throughs();
    {
        let _no_wait = disccraft_build::NoWait::begin(true);
        window.app.revert_to_original(reverted);
    }
    let meanwhile = (
        window.app.status.clone(),
        files(&cache) == before,
        disccraft_build::file_still_looked_at(&path),
    );
    drop(held);
    let done = passes_until(&mut window, |window| {
        window.app.status == tl!("Reverted to the original")
    });
    let reading = tlf!("Reading {name}…", name = "m1718-revert.mkv");
    use disccraft_build::TranscodeStatus::{Transcoded, Untranscoded};
    assert_eq!(
        (
            made,
            meanwhile,
            done,
            status(&window),
            disccraft_build::matroska_read_throughs() - mine
        ),
        (
            [Some(Transcoded), Some(Transcoded)],
            (reading, true, true),
            true,
            [Some(Untranscoded), Some(Transcoded)],
            0
        )
    );
}

/// The window of [`window_of`] with the Matroska file `name` (with sound) in `dir`, on a disc that the titles fill (their rates,
/// and so the names of their conversions, depend on the Matroska file's video), and a title of two clips of a converted video
/// after Transcode Now; that title's number, the build's cache, and the Matroska file, as a new one (its time changed: what is
/// known of it is not any more). `None` without ffmpeg's H.264.
fn converted_title(dir: &Path, name: &str) -> Option<(Window, u8, PathBuf, PathBuf)> {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return None;
    };
    let path = dir.join(format!("{name}.mkv"));
    if !film(&ffmpeg, &path, true) {
        eprintln!("ffmpeg cannot make H.264 (no libx264?); skipping");
        return None;
    }
    let video = converted(&ffmpeg, "title_conversion_480.mp4");
    let (mut window, _) = window_of(dir, &path);
    let _ = window.run(
        "disc.setCapacity",
        json!({ "capacity": { "custom": { "bytes": 14_000_000 } } }),
    );
    let timeline = {
        let _no_wait = disccraft_build::NoWait::begin(true);
        let asset = import(&mut window, &video);
        let timeline = title_of(&mut window, asset);
        let project = &mut window.app.session.project;
        project
            .timelines
            .get_mut(&timeline)
            .unwrap()
            .more_video
            .push(asset);
        timeline
    };
    let title = (1..=9)
        .find(|title| {
            super::title_kind(window.app.previewed(), *title)
                == Some(super::TitleKind::Timeline(timeline))
        })
        .unwrap();
    let options = window.app.cache_options().unwrap();
    disccraft_build::transcode_now(&window.app.session.project, &options, None, &mut |_, _| {})
        .unwrap();
    let cache = disccraft_build::cache_dir(&options);
    changed(&path, 60);
    Some((window, title, cache, path))
}

/// The file at `path` changed: its time `seconds` later.
fn changed(path: &Path, seconds: u64) {
    let later = std::time::SystemTime::now() + Duration::from_secs(seconds);
    std::fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(later)
        .unwrap();
}

/// Of what the preview made ready to come next: whether its clip plays from the build's cache (its conversion) and whether it
/// was made with an answer not waited for.
fn next_shown(window: &Window, cache: &Path) -> Option<(bool, bool)> {
    let next = window.app.preview_playback.as_ref()?.next.as_ref();
    let clip = next.and_then(|next| next.clip.as_ref());
    clip.and_then(|clip| clip.stretch.path.as_ref())
        .map(|file| {
            (
                file.starts_with(cache),
                next.is_some_and(|next| next.provisional),
            )
        })
}

/// A pass of the window's preview as it makes ready what comes next (here at once, when the pass did not): what was made ready
/// while something was read is made ready again once that is read.
fn preview_pass(window: &mut Window) {
    let _no_wait = disccraft_build::NoWait::begin(true);
    window.app.make_preview_next_ready(&window.ctx);
    if window.app.preview_playback.as_ref().unwrap().next.is_none() {
        window.app.make_preview_next_now(&window.ctx, None, 2.0);
    }
}

/// Waits (`LONGEST_WAIT` at the most) until no file of the window's project is looked at on a thread of its own; whether that
/// came.
fn until_read(window: &Window) -> bool {
    let files: Vec<PathBuf> = window
        .app
        .session
        .project
        .assets
        .values()
        .map(|asset| asset.media_file().into_owned())
        .collect();
    let started = Instant::now();
    while files
        .iter()
        .any(|file| disccraft_build::file_still_looked_at(file))
    {
        if started.elapsed() > LONGEST_WAIT {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    true
}

/// The GOPs of the files marked `mark` are read later, until this goes.
struct GroupsHeld(&'static str);

impl Drop for GroupsHeld {
    fn drop(&mut self) {
        disccraft_transcode::slow_group_reads_for_tests(self.0, Duration::ZERO);
    }
}

/// M6.1726: the Project Preview of a converted title begun while the Matroska file of another title is read (held so) shows
/// the footage (its conversion is looked for at the rate that the file's size would give, which is not the disc's), and so
/// does what it makes ready to come next meanwhile; once the file is read, that is made ready again, and shows the title's
/// conversion. It showed the footage, as not converted yet, until the title was begun again. M6.1733: whatever else the
/// program reads meanwhile: a file of no project's, read for its GOPs (held so, as a test's alongside, or a file of a project
/// closed). It was made ready again only once nothing was read.
#[test]
fn what_the_preview_made_ready_while_a_matroska_file_was_read_is_made_ready_again() {
    let dir = TempDir::new("m1726-next").unwrap();
    let Some((mut window, title, cache, _)) = converted_title(&dir, "m1726-next") else {
        return;
    };
    let held = Held::on("m1726-next");
    let meanwhile = {
        let _no_wait = disccraft_build::NoWait::begin(true);
        let playback = window.app.start_preview_title((title, 1), None, None);
        let picture = playback.disc_picture;
        window.app.preview_playback = Some(playback);
        window.app.make_preview_next_now(&window.ctx, None, 2.0);
        (picture, next_shown(&window, &cache))
    };
    // (The other file.)
    let other = dir.join("m1733-other.m2v");
    crate::evening_tests::video(&other, 2);
    disccraft_transcode::slow_group_reads_for_tests("m1733-other", LONGEST_WAIT);
    let _other = GroupsHeld("m1733-other");
    disccraft_transcode::read_groups_ahead(&other);
    drop(held);
    let read = until_read(&window);
    preview_pass(&mut window);
    let again = next_shown(&window, &cache);
    // (Begun again, the title shows its conversion.)
    let begun_again = {
        let _no_wait = disccraft_build::NoWait::begin(true);
        window
            .app
            .start_preview_title((title, 1), None, None)
            .disc_picture
    };
    use super::DiscPicture::{Disc, Source};
    assert_eq!(
        (
            meanwhile,
            read,
            disccraft_build::file_still_looked_at(&other),
            again,
            begun_again
        ),
        (
            (Source, Some((false, true))),
            true,
            true,
            Some((true, false)),
            Disc
        )
    );
}

/// M6.1733: what the preview made ready while a Matroska file was read is made ready again once it is read, and again once it is
/// read again: it changed before that (its time), and the preview's question reads it again (held so). Made ready again once a
/// stretch, what came next stayed as that made it (the footage, as not converted yet) until the title was begun again.
#[test]
fn what_is_made_ready_again_while_a_matroska_file_is_read_again_is_made_ready_once_more() {
    let dir = TempDir::new("m1733-next").unwrap();
    let Some((mut window, title, cache, path)) = converted_title(&dir, "m1733-next") else {
        return;
    };
    let held = Held::on("m1733-next");
    {
        let _no_wait = disccraft_build::NoWait::begin(true);
        let playback = window.app.start_preview_title((title, 1), None, None);
        window.app.preview_playback = Some(playback);
        window.app.make_preview_next_now(&window.ctx, None, 2.0);
    }
    let meanwhile = next_shown(&window, &cache);
    drop(held);
    let read = until_read(&window);
    // The file changed, and is read again as the preview asks (held so).
    changed(&path, 120);
    let held = Held::on("m1733-next");
    preview_pass(&mut window);
    let again = (
        next_shown(&window, &cache),
        disccraft_build::file_still_looked_at(&path),
    );
    drop(held);
    let read_again = until_read(&window);
    preview_pass(&mut window);
    let once_more = next_shown(&window, &cache);
    assert_eq!(
        (meanwhile, read, again, read_again, once_more),
        (
            Some((false, true)),
            true,
            (Some((false, true)), true),
            true,
            Some((true, false))
        )
    );
}
