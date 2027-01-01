//! M6.1571: a build again of a project whose clips are of one file, with nothing changed, asks the system about that
//! file once for each question, not once for each clip: for the sound of a track of its clips, for what the build asks
//! of the whole project before it begins (whether it can be built, the bitrates, the clips over the room their sound
//! leaves, the HDV width), and for what is found of the file's H.264 that goes on the disc as it is. A build again of
//! 2,079 such clips asked about the file some 290,000 times before it wrote (8 to 12 seconds on the PC it was
//! measured on).

use std::error::Error;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use disccraft_project::{
    AudioClip, AudioTrack, BdVideo, ClipTrim, DiscKind, Link, Project, TimelineId,
};
use disccraft_test_support::TempDir;

use super::PreparedAudio;
use crate::BdVideoFormat;

/// The disc's: 1080p at 23.976 frames a second.
const FORMAT: BdVideoFormat = BdVideoFormat {
    width: 1920,
    height: 1080,
    rate: (24_000, 1001),
    interlaced: false,
};

/// Four seconds of 1920 x 1080 H.264 at 23.976 frames a second, an IDR picture every 12 (half a second), with AC-3
/// sound, in a Matroska file in `dir`, and copied into an MP4 file and a transport stream. `None` without ffmpeg or its
/// libx264.
fn films(dir: &Path) -> Option<[PathBuf; 3]> {
    let ffmpeg = disccraft_test_support::ffmpeg()?;
    let run = |args: &[&str]| {
        let mut command = std::process::Command::new(&ffmpeg);
        let command = command
            .current_dir(dir)
            .args(["-v", "error", "-nostdin", "-y"]);
        command.args(args).status().is_ok_and(|done| done.success())
    };
    let picture = "testsrc2=size=1920x1080:rate=24000/1001:duration=4";
    let coded = [
        "-c:v",
        "libx264",
        "-preset",
        "veryfast",
        "-pix_fmt",
        "yuv420p",
        "-profile:v",
        "high",
        "-level",
        "4.1",
        "-x264-params",
        "keyint=12:min-keyint=12:scenecut=0:open-gop=0",
        "-c:a",
        "ac3",
        "-b:a",
        "192k",
        "film.mkv",
    ];
    let sound = ["-f", "lavfi", "-i", "sine=r=48000:d=4"];
    if !run(&[&["-f", "lavfi", "-i", picture][..], &sound, &coded].concat()) {
        return None;
    }
    for other in ["mp4", "ts"] {
        if !run(&["-i", "film.mkv", "-c", "copy", &format!("film.{other}")]) {
            return None;
        }
    }
    Some(["mkv", "mp4", "ts"].map(|kind| dir.join(format!("film.{kind}"))))
}

/// A 1080p 23.976 Blu-ray whose title is `clips` clips of the file at `path`, each a half second of it (a group of its
/// pictures: 15 frames of the disc's 29.97) in turn, its sound cut the same way on a track.
fn project(path: &Path, clips: u32) -> Result<(Project, TimelineId), Box<dyn Error>> {
    let mut project = Project::default();
    project.settings.kind = DiscKind::BluRay;
    project.settings.bd_video = BdVideo::Hd1080p23;
    let asset = project.add_asset(path)?;
    let id = project.add_timeline(asset, None)?;
    project.settings.first_play = Link::Timeline { id, chapter: 0 };
    // (Of the file's 4 seconds.)
    let from = |clip: u32| 15 * (clip % 7);
    let sound = |clip: u32| AudioClip {
        asset,
        start: 15 * clip,
        trim_start: from(clip),
        trim_end: Some(from(clip) + 15),
        end_gap: 0,
    };
    let timeline = project.timeline_mut(id).ok_or("no timeline")?;
    timeline.more_video = vec![asset; usize::try_from(clips)?.saturating_sub(1)];
    timeline.video_trims = (0..clips)
        .map(|clip| ClipTrim {
            start: from(clip),
            end: Some(from(clip) + 15),
        })
        .collect();
    let first = sound(0);
    timeline.audio = vec![AudioTrack {
        start: first.start,
        trim_start: first.trim_start,
        trim_end: first.trim_end,
        more: (1..clips).map(sound).collect(),
        ..AudioTrack::of(asset)
    }];
    Ok((project, id))
}

/// How many times `ask` asks the system about the files (whether one has changed) of a title of 2 clips of the file at
/// `path`, and of one of 24, each asked once before (what is found the first time is kept).
fn asked(
    path: &Path,
    ask: &dyn Fn(&Project, TimelineId) -> Result<(), Box<dyn Error>>,
) -> Result<(u64, u64), Box<dyn Error>> {
    let mut counted = [0; 2];
    for (clips, count) in [2, 24].into_iter().zip(&mut counted) {
        let (project, id) = project(path, clips)?;
        ask(&project, id)?;
        let before = disccraft_transcode::file_stats();
        ask(&project, id)?;
        *count = disccraft_transcode::file_stats() - before;
    }
    let [few, many] = counted;
    Ok((few, many))
}

/// Whether 22 more clips of the file asked about it fewer than 22 more times.
fn not_for_each_clip((few, many): (u64, u64)) -> bool {
    many < few + 22
}

/// M6.1571: the sound of a track of clips of one file asks about the file once, not for each clip (its form, its key in
/// the cache, its stream, whether its pictures close up on the disc): before, a title of 24 clips of the Matroska file
/// asked about it 510 times, one of 2 clips 48 times. Its Dolby Digital is taken out as it is, as before.
#[test]
fn a_tracks_clips_of_one_file_ask_about_it_once() -> Result<(), Box<dyn Error>> {
    let dir = TempDir::new("looked-once-sound")?;
    let Some(films) = films(&dir) else {
        eprintln!("skipped: no ffmpeg with libx264");
        return Ok(());
    };
    let cache = dir.join("cache");
    std::fs::create_dir_all(&cache)?;
    for path in &films {
        let counted = asked(path, &|project, id| {
            let timeline = project.timeline(id).ok_or("no timeline")?;
            let title = super::prepare_title_sound(project, timeline, &cache)?;
            let taken_out = matches!(
                title.audio_tracks.as_slice(),
                [PreparedAudio::DelayedAc3 { .. }]
            );
            taken_out.then_some(()).ok_or("not taken out".into())
        })?;
        let (few, many) = counted;
        assert!(
            not_for_each_clip(counted),
            "{}: {few} times for 2 clips, {many} for 24",
            path.display()
        );
    }
    Ok(())
}

/// M6.1571: what a build asks of the whole project before it begins asks about each file once, as the check does:
/// whether it can be built, the bitrates of the SD and of the HD video, the clips over the room their sound leaves, the
/// HDV width. Before, they asked about the file for each clip: of a title of 24 clips 343, 409, 648, 249 and 96 times,
/// of one of 2 clips 41, 35, 76, 26 and 8 times.
#[test]
fn what_is_asked_of_the_whole_project_asks_about_a_file_once() -> Result<(), Box<dyn Error>> {
    let dir = TempDir::new("looked-once-project")?;
    let Some(films) = films(&dir) else {
        eprintln!("skipped: no ffmpeg with libx264");
        return Ok(());
    };
    type Question = fn(&Project, TimelineId) -> Result<(), Box<dyn Error>>;
    let questions: [(&str, Question); 5] = [
        ("refusal", |project, _| {
            let refused = crate::stops::refusal(project);
            refused.map_or(Ok(()), |refused| Err(refused.into()))
        }),
        ("budget", |project, _| Ok(super::budget(project).map(drop)?)),
        ("hd_budget", |project, _| {
            Ok(super::hd_budget(project).map(drop)?)
        }),
        ("clips_over_room", |project, _| {
            let over = super::over_room::clips_over_room(project);
            over.is_empty().then_some(()).ok_or("over the room".into())
        }),
        ("narrow_h264_width", |project, id| {
            let timeline = project.timeline(id).ok_or("no timeline")?;
            let narrow = crate::narrow_h264_width(project, timeline, FORMAT);
            narrow.is_none().then_some(()).ok_or("narrow".into())
        }),
    ];
    for path in &films {
        for (name, question) in questions {
            let counted = asked(path, &question)?;
            let (few, many) = counted;
            assert!(
                not_for_each_clip(counted),
                "{} {name}: {few} times for 2 clips, {many} for 24",
                path.display()
            );
        }
    }
    Ok(())
}

/// M6.1571: what is found of a file's H.264 that goes on a Blu-ray as it is, is found once for all the clips of a build
/// that keeps it ([`crate::FoundForABuild`]: on its thread and the threads it hands its number to) as long as the file
/// stays as it is, and the same; found again once the file changes, and by the next build (its cache may be emptied
/// between: a Matroska or MP4 file's index of its pictures is made there again). Without one, for each clip as before.
/// Before, a build put a transport stream's pictures in order and read a Matroska or MP4 file's back from the cache for
/// each clip.
#[test]
fn a_files_h264_is_found_once_for_its_clips() -> Result<(), Box<dyn Error>> {
    let dir = TempDir::new("looked-once-h264")?;
    let Some(films) = films(&dir) else {
        eprintln!("skipped: no ffmpeg with libx264");
        return Ok(());
    };
    let cache = dir.join("cache");
    std::fs::create_dir_all(&cache)?;
    let read = || crate::demux::READ_FOR_A_BUILD.get();
    for path in &films {
        let name = path.display();
        let found = || -> Result<_, Box<dyn Error>> {
            let found = crate::demux_h264_for_bd(path, &cache, FORMAT, &mut |_| {})?;
            let found = found.ok_or("not as it is")?;
            Ok((
                found.file().to_path_buf(),
                found.units()?,
                format!("{found:?}"),
            ))
        };
        // (Not in a build.)
        let before = read();
        let first = found()?;
        assert!(found()? == first, "{name}: another found");
        assert_eq!(read() - before, 2, "{name}: kept outside a build");
        let build = crate::FoundForABuild::new();
        let before = read();
        for _ in 0..5 {
            assert!(found()? == first, "{name}: another found");
        }
        let times = read() - before;
        assert_eq!(times, 1, "{name}: read {times} times for 5 clips");
        // (On a thread the build hands its number to, and on another.)
        let number = crate::FoundForABuild::current();
        let on_a_thread = |joined: bool| {
            std::thread::scope(|scope| {
                let thread = scope.spawn(|| {
                    let _found = crate::FoundForABuild::joined(joined.then_some(number).flatten());
                    let before = read();
                    let same = found().is_ok_and(|found| found == first);
                    (same, read() - before)
                });
                thread.join().unwrap_or((false, usize::MAX))
            })
        };
        assert_eq!(
            on_a_thread(true),
            (true, 0),
            "{name}: on a thread of the build"
        );
        assert_eq!(on_a_thread(false), (true, 1), "{name}: on another thread");
        // (Its time changed.)
        let file = std::fs::File::options().write(true).open(path)?;
        file.set_modified(SystemTime::now() + Duration::from_secs(60))?;
        drop(file);
        assert!(found()? == first, "{name}: another found");
        assert_eq!(read() - before, 2, "{name}: not read again");
        drop(build);
        // (The next build, its cache emptied.)
        std::fs::remove_dir_all(&cache)?;
        std::fs::create_dir_all(&cache)?;
        let _build = crate::FoundForABuild::new();
        let before = read();
        assert!(found()? == first, "{name}: another found");
        assert_eq!(read() - before, 1, "{name}: not read by the next build");
    }
    Ok(())
}

/// M6.1726: the project as a build plays it, with an audio track of its clips' own sounds for a title of clips without one
/// ([`super::with_clip_sounds`]), asks about each file once, not for each clip (whether it can be read, how long it is,
/// whether it has sound): the Project Preview asks for it at each join of a title's clips, on the window's thread. Before, of
/// a title of 24 clips of the Matroska file it asked about the file 72 times, of one of 2 clips 6 times.
#[test]
fn the_clips_sounds_of_a_title_ask_about_a_file_once() -> Result<(), Box<dyn Error>> {
    let dir = TempDir::new("looked-once-clip-sounds")?;
    let Some(films) = films(&dir) else {
        eprintln!("skipped: no ffmpeg with libx264");
        return Ok(());
    };
    for path in &films {
        let counted = asked(path, &|project, id| {
            // (The title without its track: the build gives it one of its clips' sounds.)
            let mut project = project.clone();
            let timeline = project.timeline_mut(id).ok_or("no timeline")?;
            timeline.audio.clear();
            let clips = timeline.videos().len();
            let built = super::with_clip_sounds(&project);
            let timeline = built.timeline(id).ok_or("no timeline")?;
            let sounds = timeline.audio.first().map(|track| track.more.len() + 1);
            (timeline.audio.len() == 1 && sounds == Some(clips))
                .then_some(())
                .ok_or_else(|| format!("{sounds:?} sounds for {clips} clips").into())
        })?;
        let (few, many) = counted;
        assert!(
            not_for_each_clip(counted),
            "{}: {few} times for 2 clips, {many} for 24",
            path.display()
        );
    }
    Ok(())
}
