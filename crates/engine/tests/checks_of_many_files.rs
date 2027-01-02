//! M6.1431: what the estimate, the project check and the transcode status find out from a project's files is kept while
//! the files stay as they are. Asked again (as the window asks each time the files it reads are read, on a session of
//! its own holding a snapshot of the project), they open none of the files again, and answer as they did. They opened
//! the files again that were no longer among the few kept open: a project of 1,000 files took a minute to settle.
//!
//! A program of its own: it counts the files the process opens.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use disccraft_engine::Session;
use disccraft_mpeg2venc::encoder::{Encoder, EncoderConfig, Format};
use disccraft_mpeg2venc::{Frame420, Standard};
use disccraft_project::{DiscKind, Link, PlaylistItem, Project, Tick};
use disccraft_test_support::{LONGEST_WAIT, TempDir};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// More files than are kept open (`disccraft_transcode`'s `MAX_OPEN`, 8).
const FILES: usize = 12;

/// A few flat NTSC pictures of MPEG-2 video, with no sound.
fn stream() -> Vec<u8> {
    // (As if their pictures had been read: files only asked what they are stay open, up to 64. M6.1486)
    disccraft_transcode::few_files_stay_open_for_tests();
    let frame = Frame420 {
        width: 720,
        height: 480,
        y: vec![100; 720 * 480],
        cb: vec![128; 360 * 240],
        cr: vec![128; 360 * 240],
    };
    let mut encoder = Encoder::new(EncoderConfig {
        standard: Standard::Ntsc,
        gop_size: 6,
        bitrate: 4_000_000,
        max_bitrate: 8_000_000,
        wide: false,
        format: Format::Sd,
        pulldown: false,
    })
    .unwrap();
    let mut stream: Vec<u8> = (0..6)
        .flat_map(|_| encoder.encode_frame(&frame).unwrap())
        .collect();
    stream.extend(encoder.finish());
    stream
}

/// A project of [`FILES`] videos, each in a timeline of its own, as the window has them: put in the project before
/// any is read.
fn many_timelines(dir: &TempDir) -> Project {
    let bytes = stream();
    let mut project = Project::default();
    for n in 0..FILES {
        let path = dir.join(format!("many {n:02}.m2v"));
        std::fs::write(&path, &bytes).unwrap();
        let video = project.add_asset(&path).unwrap();
        let _ = project.add_timeline(video, None).unwrap();
    }
    project
}

/// Waits until the files of `project` are read, as the window has them read (`asset.pending`, each on a thread of its
/// own).
fn until_read(project: &Project) {
    let mut session = Session::new();
    session.project = project.clone();
    let began = Instant::now();
    loop {
        let answer = session.execute("asset.pending", &json!({})).unwrap();
        let empty = |list: &str| answer[list].as_array().is_none_or(Vec::is_empty);
        if empty("pending") && empty("opening") {
            return;
        }
        assert!(began.elapsed() < LONGEST_WAIT, "still read: {answer}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The estimate, the check and the transcode status of `project`, as the window has them made: on a session of its own.
fn refreshed(project: &Project, build: &Path) -> [Value; 3] {
    // (One look at the files for the three, as the window's.)
    let _look = disccraft_transcode::OneLook::new();
    let mut session = Session::new();
    session.project = project.clone();
    let usage = session.execute("disc.usage", &json!({})).unwrap();
    let check = session.execute("project.check", &json!({})).unwrap();
    let params = json!({ "output": "folder", "path": build });
    let transcode = session.execute("asset.transcodeStatus", &params).unwrap();
    [usage, check, transcode]
}

/// The files of a project are opened once each as they are read: what is asked of each file once it is open is asked of
/// it as it was opened. Others opened meanwhile let it go of the few kept open, and it was opened again to be asked its
/// length, and again for its sound.
#[test]
fn a_projects_files_are_opened_once_as_they_are_read() {
    let _alone = ALONE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let dir = TempDir::new("checks-of-many").unwrap();
    let project = many_timelines(&dir);
    let opened = disccraft_transcode::files_opened();
    until_read(&project);
    assert_eq!(
        disccraft_transcode::files_opened() - opened,
        u64::try_from(FILES).unwrap()
    );
}

/// What the sound of a video without sound is converted to (2 channels, as when it cannot be read) is kept while the file
/// stays as it is: it was opened again each time it was asked (the window's check and transcode status of 200 such videos,
/// 1,600 times), once others had let it go of the few kept open.
#[test]
fn a_videos_lack_of_sound_is_kept() {
    let _alone = ALONE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let dir = TempDir::new("checks-of-many").unwrap();
    let project = many_timelines(&dir);
    until_read(&project);
    let files: Vec<PathBuf> = project
        .assets
        .values()
        .map(|asset| asset.media_file().into_owned())
        .collect();
    for file in &files {
        assert_eq!(disccraft_transcode::converted_channels(file, 0), 2);
    }
    let opened = disccraft_transcode::files_opened();
    for file in &files {
        assert_eq!(disccraft_transcode::converted_channels(file, 0), 2);
    }
    assert_eq!(disccraft_transcode::files_opened() - opened, 0);
}

/// The tests that count the files opened, one at a time (they count those of the whole process).
static ALONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// M6.1441: the estimate, the check and the transcode status of files just read open none of them again: what the check
/// asks of each (whether its sound decodes, how many channels it is converted to) is found as it is read. It opened each
/// twice, 2,000 times for 1,000 files just imported.
#[test]
fn files_just_read_are_not_opened_again_by_the_checks() {
    let _alone = ALONE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let dir = TempDir::new("checks-of-many").unwrap();
    let project = many_timelines(&dir);
    until_read(&project);
    let opened = disccraft_transcode::files_opened();
    let _ = refreshed(&project, &dir.join("build"));
    assert_eq!(disccraft_transcode::files_opened() - opened, 0);
}

/// The estimate, the check and the transcode status made again once the files are read open none of them, and answer as
/// they did.
#[test]
fn a_projects_files_are_not_opened_again_by_its_checks() {
    let _alone = ALONE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let dir = TempDir::new("checks-of-many").unwrap();
    let project = many_timelines(&dir);
    let build = dir.join("build");
    // As the window: made while the files are read, and again once they are.
    let _ = refreshed(&project, &build);
    until_read(&project);
    let first = refreshed(&project, &build);
    let opened = disccraft_transcode::files_opened();
    let again = refreshed(&project, &build);
    assert_eq!(
        disccraft_transcode::files_opened() - opened,
        0,
        "files opened again"
    );
    assert_eq!(first, again);
}

/// M6.1722: so they do with the cache of the build they speak of there, of videos converted all the same (a rate of their
/// own on a DVD) and of those an HD Blu-ray's build encodes itself: the keys of what the build makes of them open none of
/// the files again. They asked each file whether its sound had channels misplaced, which opened one without sound again
/// each time, and (an HD title's) what its pixels are, which opened each again.
#[test]
fn the_keys_of_what_a_build_makes_open_no_file_again() {
    let _alone = ALONE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let dir = TempDir::new("checks-of-many").unwrap();
    let mut project = many_timelines(&dir);
    let assets: Vec<_> = project.assets.keys().copied().collect();
    for asset in assets {
        project.set_asset_transcode(asset, Some(4_000)).unwrap();
    }
    let mut hd = project.clone();
    hd.settings.kind = DiscKind::BluRay;
    hd.settings.bd_video = disccraft_project::BdVideo::Hd720p23;
    // (Encoded by the Blu-ray's build itself: a Blu-ray preset of their own.)
    for found in hd.assets.values_mut() {
        found.bluray_transcode = Some(disccraft_project::BlurayTranscode {
            kbps: 8_000,
            max_kbps: 12_000,
            preset: String::new(),
            quality: disccraft_project::BEST_QUALITY,
            mode: disccraft_project::TranscodeMode::Vbr,
        });
    }
    until_read(&project);
    let opened_again = |project: &Project, name: &str| {
        let build = dir.join(name);
        std::fs::create_dir_all(build.join("disccraft-cache")).unwrap();
        let first = refreshed(project, &build);
        let opened = disccraft_transcode::files_opened();
        let again = refreshed(project, &build);
        let untranscoded = (again[2]["assets"].as_array().into_iter().flatten())
            .filter(|asset| asset["status"] == "untranscoded")
            .count();
        (
            disccraft_transcode::files_opened() - opened,
            untranscoded,
            first == again,
        )
    };
    assert_eq!(
        (opened_again(&project, "dvd"), opened_again(&hd, "hd")),
        ((0, FILES, true), (0, FILES, true)),
        "files opened again, untranscoded, the same answers"
    );
}

/// M6.1431, a measurement: `DISCCRAFT_CHECK_FILES` files (200) put in a project as the window has them, read as it reads
/// them while the first check is made, then checked again once they are read, and once more. How many times the files
/// were opened in each, and how long each took.
#[test]
#[ignore = "a measurement"]
fn opening_many_files() {
    let _alone = ALONE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let count: usize = std::env::var("DISCCRAFT_CHECK_FILES").map_or(200, |n| n.parse().unwrap());
    let dir = TempDir::new("checks-of-many").unwrap();
    let bytes = stream();
    let mut project = Project::default();
    for n in 0..count {
        let path = dir.join(format!("many {n:04}.m2v"));
        std::fs::write(&path, &bytes).unwrap();
        let video = project.add_asset(&path).unwrap();
        let _ = project.add_timeline(video, None).unwrap();
    }
    let build = dir.join("build");
    let began = Instant::now();
    let mut reading = Session::new();
    reading.project = project.clone();
    let _ = reading.execute("asset.pending", &json!({})).unwrap();
    let opened = disccraft_transcode::files_opened();
    let _ = refreshed(&project, &build);
    let while_read = disccraft_transcode::files_opened() - opened;
    let checked = began.elapsed();
    until_read(&project);
    let read = began.elapsed();
    let opened = disccraft_transcode::files_opened();
    let first = refreshed(&project, &build);
    let once_read = disccraft_transcode::files_opened() - opened;
    let rechecked = began.elapsed();
    let opened = disccraft_transcode::files_opened();
    let again = refreshed(&project, &build);
    let after = disccraft_transcode::files_opened() - opened;
    println!(
        "M6.1431: {count} files: checked while read {checked:?} ({while_read} opened), all read {read:?}, \
         checked again {rechecked:?} ({once_read} opened), once more {:?} ({after} opened), same answers {}",
        began.elapsed(),
        first == again
    );
}

/// A small grey picture at `path`.
fn picture(path: &Path) {
    let mut encoder = png::Encoder::new(std::fs::File::create(path).unwrap(), 16, 16);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[90; 16 * 16 * 3]).unwrap();
}

/// A disc of `kind` with menus, slideshows, playlists and timelines, some of which nothing leads to, some of files that
/// are gone or do not decode; its first play (`first`) a menu, a timeline, or a timeline with another the main one.
fn with_menus(dir: &Path, kind: DiscKind, first: &str) -> Project {
    let bytes = stream();
    let clip = |name: &str| -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, &bytes).unwrap();
        path
    };
    let second = Tick(254_016_000_000);
    let mut project = Project::default();
    project.settings.kind = kind;
    let still = dir.join("still.png");
    picture(&still);
    let still = project.add_asset(&still).unwrap();
    let mut timelines = Vec::new();
    for n in 0..8 {
        let video = project
            .add_asset(&clip(&format!("menu clip {n}.m2v")))
            .unwrap();
        timelines.push(
            project
                .add_timeline(video, Some(format!("Clip {n}")))
                .unwrap(),
        );
    }
    let gone = project.add_asset(&dir.join("gone.m2v")).unwrap();
    let lost = project.add_timeline(gone, Some("Lost".to_owned())).unwrap();
    let lost_too = project
        .add_timeline(gone, Some("Lost too".to_owned()))
        .unwrap();
    let broken = dir.join("broken.m2v");
    std::fs::write(&broken, vec![0x5a_u8; 4096]).unwrap();
    let broken = project.add_asset(&broken).unwrap();
    let _ = project
        .add_timeline(broken, Some("Damaged".to_owned()))
        .unwrap();
    let main = project.add_menu(Some("Main".to_owned())).unwrap();
    for timeline in &timelines[..3] {
        let play = Link::Timeline {
            id: *timeline,
            chapter: 0,
        };
        let _ = project
            .add_button(main, "Play".to_owned(), None, play)
            .unwrap();
    }
    let extras = project.add_menu(Some("Extras".to_owned())).unwrap();
    let _ = project.add_menu_page(extras).unwrap();
    let to_lost = Link::Timeline {
        id: lost,
        chapter: 0,
    };
    let _ = project
        .add_button(extras, "Lost".to_owned(), None, to_lost)
        .unwrap();
    let back = Link::Menu {
        id: main,
        button: None,
    };
    let _ = project
        .add_button(extras, "Back".to_owned(), None, back.clone())
        .unwrap();
    let show = project.add_slideshow(Some("Show".to_owned())).unwrap();
    project.add_slide(show, still, second).unwrap();
    let to_show = Link::Slideshow { id: show };
    let _ = project
        .add_button(main, "Show".to_owned(), None, to_show)
        .unwrap();
    let alone = project.add_slideshow(Some("Alone".to_owned())).unwrap();
    let white = project.add_asset(&dir.join("white.png")).unwrap();
    project.add_slide(alone, white, second).unwrap();
    let list = project.add_playlist(None).unwrap();
    for timeline in [timelines[5], lost_too] {
        project
            .add_playlist_entry(list, PlaylistItem::Timeline(timeline), None)
            .unwrap();
    }
    let _ = project.add_chapter_playlist(timelines[6], None).unwrap();
    let title = |at: usize| Link::Timeline {
        id: timelines[at],
        chapter: 0,
    };
    match first {
        "menu" => project.settings.first_play = back,
        "timeline" => project.settings.first_play = title(0),
        _ => {
            project.settings.first_play = title(1);
            project.set_main_timeline(&title(7)).unwrap();
        }
    }
    project
}

/// M6.1431, a comparison: what the estimate, the check and the transcode status say of projects of many kinds once their
/// files are read, as the window has them made and each on its own, written to the file `DISCCRAFT_CHECK_ANSWERS` (its
/// folder's path as `<dir>`): the same before and after.
#[test]
#[ignore = "a comparison"]
fn answers_of_many_kinds_of_projects() {
    let _alone = ALONE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let out = std::env::var_os("DISCCRAFT_CHECK_ANSWERS").expect("DISCCRAFT_CHECK_ANSWERS");
    let dir = TempDir::new("checks-of-kinds").unwrap();
    let mut projects = Vec::new();
    let bytes = stream();
    for (count, kind) in [
        (12, DiscKind::Dvd),
        (150, DiscKind::Dvd),
        (12, DiscKind::BluRay),
    ] {
        let mut project = Project::default();
        project.settings.kind = kind;
        for n in 0..count {
            let path = dir.join(format!("clip {count} {n:03}.m2v"));
            std::fs::write(&path, &bytes).unwrap();
            let video = project.add_asset(&path).unwrap();
            let _ = project.add_timeline(video, None).unwrap();
        }
        projects.push((format!("{count} timelines, {kind:?}"), project));
    }
    for kind in [DiscKind::Dvd, DiscKind::BluRay] {
        for first in ["menu", "timeline", "main"] {
            let own = dir.join(format!("{kind:?} {first}"));
            std::fs::create_dir_all(&own).unwrap();
            let project = with_menus(&own, kind, first);
            projects.push((format!("menus, first play {first}, {kind:?}"), project));
        }
    }
    let build = dir.join("build");
    let escaped = serde_json::to_string(&dir.path().display().to_string()).unwrap();
    let escaped = escaped.trim_matches('"').to_owned();
    let mut text = String::new();
    for (name, project) in &projects {
        until_read(project);
        let together = refreshed(project, &build);
        let again = refreshed(project, &build);
        let mut session = Session::new();
        session.project = project.clone();
        let usage = session.execute("disc.usage", &json!({})).unwrap();
        let check = session.execute("project.check", &json!({})).unwrap();
        let params = json!({ "output": "folder", "path": build });
        let transcode = session.execute("asset.transcodeStatus", &params).unwrap();
        text.push_str(&format!("== {name}\n"));
        for (form, answers) in [
            ("together", together),
            ("again", again),
            ("alone", [usage, check, transcode]),
        ] {
            for answer in answers {
                let line = serde_json::to_string(&answer)
                    .unwrap()
                    .replace(&escaped, "<dir>");
                text.push_str(&format!("{form}: {line}\n"));
            }
        }
    }
    std::fs::write(out, text).unwrap();
}
