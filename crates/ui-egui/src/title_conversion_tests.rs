//! M6.1716: the Project Preview shows each title's own conversion of a video. A DVD's build (and an SD Blu-ray's of its
//! titles in MPEG-2) converts a video once at each 16:9 or 4:3 of the titles that play it, and a clip of a timeline of
//! several at the rate of the timeline's first video's own transcode setting; the preview took the conversion of the
//! first title's 16:9 or 4:3 at the disc's rate for every title: a 16:9 title of a video that a 4:3 title plays too showed
//! the 4:3 conversion (at 16:9), and a clip converted at its timeline's rate showed the footage, said to be one that the
//! build still converts, or the conversion of another title. ffmpeg makes the sources (skipped without it).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use super::{DiscPicture, TitlePlay};
use crate::ui_test::Window;
use disccraft_project::{AssetId, BdCodec, BdVideo, TimelineId};
use disccraft_test_support::{TempDir, ffmpeg, fixtures, make_fixture};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Two seconds of 640 x 480 video at 29.97 (noise over a test picture) with a tone, H.264 in an MP4 made by `ffmpeg`, as
/// the fixture `name`: a video a DVD converts.
fn source(ffmpeg: &Path, name: &str) -> PathBuf {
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

/// The aspect ratio of the first sequence header of MPEG-2 video `path` (2: 4:3, 3: 16:9); `None` of another file.
fn aspect(path: &Path) -> Option<u8> {
    let bytes = std::fs::read(path).ok()?;
    let at = bytes.windows(4).position(|four| four == [0, 0, 1, 0xB3])?;
    bytes.get(at + 7).map(|byte| byte >> 4)
}

/// A window with a disc of `kind` that is built in `dir`.
fn window_in(dir: &Path, kind: &str) -> Window {
    let mut window = Window::new();
    let _ = window.run("disc.setKind", json!({ "kind": kind }));
    window.app.build_path = dir.join("disc").display().to_string();
    window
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

/// Transcode Now (the Build panel's, into its cache).
fn transcode_now(window: &Window) {
    let options = window.app.cache_options().unwrap();
    disccraft_build::transcode_now(&window.app.session.project, &options, None, &mut |_, _| {})
        .unwrap();
}

/// What the preview plays of title `title` (from 1) from `seconds` (else its start), as it works it out before it starts
/// it: the file its picture is read from, whether it is shown 16:9, and what it says the picture is.
fn shown(window: &mut Window, title: u8, seconds: Option<f64>) -> (PathBuf, bool, DiscPicture) {
    match window
        .app
        .title_play((title, 1), seconds, (None, None, None), None)
    {
        TitlePlay::Timeline(play) => (
            play.stretch.path.unwrap_or_default(),
            play.wide,
            play.disc_picture,
        ),
        _ => panic!("title {title} plays no timeline"),
    }
}

/// A DVD, and an SD Blu-ray in MPEG-2 and in H.264, of a video that two titles play at 4:3 and 16:9, once Transcode Now
/// has made both: each title shows its own (of a 16:9 MPEG-2 stream in the 16:9 title).
#[test]
fn a_16_9_title_of_a_video_a_4_3_title_plays_too_shows_its_own_conversion() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let video = source(&ffmpeg, "title_conversion_480.mp4");
    let mut found = Vec::new();
    let mut wanted = Vec::new();
    for (kind, codec) in [
        ("dvd", BdCodec::Auto),
        ("bluRay", BdCodec::Mpeg2),
        ("bluRay", BdCodec::H264),
    ] {
        let dir = TempDir::new("title-conversion").unwrap();
        let mut window = window_in(&dir, kind);
        window.app.session.project.settings.bd_video = BdVideo::Sd;
        window.app.session.project.settings.bd_codec = codec;
        let asset = import(&mut window, &video);
        let first = title_of(&mut window, asset);
        let second = title_of(&mut window, asset);
        let _ = window.run(
            "timeline.setAspect",
            json!({ "timeline": second.0, "aspect": "16:9" }),
        );
        let _ = window.run(
            "nav.setFirstPlay",
            json!({ "target": { "timeline": first.0, "chapter": 0 } }),
        );
        transcode_now(&window);
        let (one, two) = (shown(&mut window, 1, None), shown(&mut window, 2, None));
        let mpeg2 = codec != BdCodec::H264;
        found.push((
            kind,
            codec,
            one.0 == two.0,
            [&one, &two].map(|(file, wide, picture)| {
                (
                    file.starts_with(&dir),
                    mpeg2.then(|| aspect(file)).flatten(),
                    *wide,
                    *picture,
                )
            }),
        ));
        wanted.push((
            kind,
            codec,
            false,
            [
                (true, mpeg2.then_some(2), false, DiscPicture::Disc),
                (true, mpeg2.then_some(3), true, DiscPicture::Disc),
            ],
        ));
    }
    assert_eq!(found, wanted);
}

/// A DVD of a timeline of two clips whose first has a rate of its own: once Transcode Now has made the second clip at that
/// rate, the preview shows that conversion of it; and with a title of the second clip alone too (which the build converts
/// at the disc's rate), each title shows its own.
#[test]
fn a_clip_converted_at_its_timelines_rate_shows_that_conversion() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let first_video = source(&ffmpeg, "title_conversion_480.mp4");
    let second_video = source(&ffmpeg, "title_conversion_480_second.mp4");
    let dir = TempDir::new("title-conversion-joined").unwrap();
    let mut window = window_in(&dir, "dvd");
    let first = import(&mut window, &first_video);
    let second = import(&mut window, &second_video);
    let joined = title_of(&mut window, first);
    let project = &mut window.app.session.project;
    project.assets.get_mut(&first).unwrap().transcode_kbps = Some(3_000);
    project
        .timelines
        .get_mut(&joined)
        .unwrap()
        .more_video
        .push(second);
    project.settings.first_play = disccraft_project::Link::Timeline {
        id: joined,
        chapter: 0,
    };
    transcode_now(&window);
    // (The second clip from its second.)
    let clip = shown(&mut window, 1, Some(3.0));
    let alone = title_of(&mut window, second);
    transcode_now(&window);
    let (with_alone, its_own) = (
        shown(&mut window, 1, Some(3.0)),
        shown(&mut window, 2, None),
    );
    let is_made = |(file, _, picture): &(PathBuf, bool, DiscPicture)| {
        (file.starts_with(&dir), aspect(file), *picture)
    };
    assert_eq!(
        (
            is_made(&clip),
            with_alone.0 == clip.0,
            its_own.0 != clip.0,
            is_made(&its_own)
        ),
        (
            (true, Some(2), DiscPicture::Disc),
            true,
            true,
            (true, Some(2), DiscPicture::Disc)
        ),
        "{alone:?}: {}, {} and {}",
        clip.0.display(),
        with_alone.0.display(),
        its_own.0.display()
    );
}

/// M6.1726: at a join of a title's clips, the preview starts the clip after with the disc's video of it found when that was
/// made ready (it asked for it again, on the window's thread: 0.6 to 1.0 s for a title of 1,000 clips of one file, release
/// builds), and with what was made ready; after an edit, it asks again. A DVD title of three clips of a converted video.
#[test]
fn a_clip_made_ready_starts_at_the_join_with_its_disc_video_found_then() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let video = source(&ffmpeg, "title_conversion_480.mp4");
    let dir = TempDir::new("title-conversion-join").unwrap();
    let mut window = window_in(&dir, "dvd");
    let asset = import(&mut window, &video);
    let timeline = title_of(&mut window, asset);
    window
        .app
        .session
        .project
        .timelines
        .get_mut(&timeline)
        .unwrap()
        .more_video = vec![asset; 2];
    let _ = window.run(
        "nav.setFirstPlay",
        json!({ "target": { "timeline": timeline.0, "chapter": 0 } }),
    );
    transcode_now(&window);
    let asked = || super::DISC_VIDEOS_ASKED.with(std::cell::Cell::get);
    // The first clip from its second, what comes after it made ready, and that started at the join, before an edit and after.
    let mut joins = Vec::new();
    for edited in [false, true] {
        let before = asked();
        let playback = window.app.start_preview_title((1, 1), Some(1.0), None);
        let picture = playback.disc_picture;
        let super::Follows::Clip(end) = playback.follows else {
            panic!("{:?} after the first clip", playback.follows);
        };
        window.app.preview_playback = Some(playback);
        window.app.make_preview_next_now(&window.ctx, None, 1.0);
        let made_ready = asked() - before;
        if edited {
            let _ = window.run("disc.setName", json!({ "name": "M6.1726" }));
        }
        let ended = window.app.preview_playback.take().unwrap().ended(false);
        let next = window
            .app
            .start_preview_title((1, 1), Some(end), Some(ended));
        joins.push((
            picture,
            made_ready,
            asked() - before,
            next.was_ready,
            next.disc_picture,
        ));
    }
    use DiscPicture::Disc;
    assert_eq!(joins, [(Disc, 2, 2, true, Disc), (Disc, 2, 3, true, Disc)]);
}
