//! M6.1478: the room a DVD's build asks for before it begins counts what it takes out into the cache of the program
//! streams that go on the disc as they are (their video and their sound, which it puts on the disc from there). It
//! counted only the videos it converts: a DVD-9 of six titles of program streams (8.2 GB) took 8.0 GB in the cache besides
//! the disc's 8.5, and was told it needed 8.5 (now 8.2 more). M6.1483: and the sound it converts (decoded into a WAV
//! there, then made Dolby Digital there) or joins by its frames (a Blu-ray of three hours joined 605 MB of Dolby Digital
//! there). Four seconds of a DVD's MPEG-2 with Dolby Digital, AAC and Dolby Digital files, which ffmpeg makes (skipped
//! without it).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_build::{BuildOptions, OutputKind, TranscodeStatus, build, room, transcode_status};
use disccraft_project::{AudioClip, AudioTrack, DiscKind, Link, Project, VideoStandard};
use disccraft_test_support::{TempDir, ffmpeg};
use std::path::Path;
use std::process::Command;

/// The bytes of the files in `folder`, and in the folders in it.
fn bytes_in(folder: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .map(|entry| match entry.file_type() {
            Ok(kind) if kind.is_dir() => bytes_in(&entry.path()),
            _ => entry.metadata().map_or(0, |metadata| metadata.len()),
        })
        .sum()
}

/// Four seconds of a DVD's MPEG-2 with Dolby Digital in `dir`, made by `ffmpeg`: `None` when it cannot.
fn program_stream(ffmpeg: &Path, dir: &TempDir) -> Option<std::path::PathBuf> {
    let source = dir.join("dvd.mpg");
    let made = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc=size=720x480:rate=30000/1001:duration=4,noise=alls=16:allf=t")
        .args([
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000:duration=4",
        ])
        .args([
            "-target", "ntsc-dvd", "-aspect", "16:9", "-b:v", "8000k", "-g", "15",
        ])
        .args(["-c:a", "ac3", "-b:a", "448k", "-ac", "2"])
        .arg(&source)
        .status();
    made.is_ok_and(|status| status.success()).then_some(source)
}

/// A DVD of the title `source` with `audio` (each track's clips), and the options of a folder built with the cache in
/// `dir`.
fn dvd(source: &Path, audio: &[&[(&Path, u32)]], dir: &TempDir) -> (Project, BuildOptions) {
    let mut project = Project::default();
    project.settings.kind = DiscKind::Dvd;
    project.settings.standard = VideoStandard::Ntsc;
    project.settings.widescreen = true;
    let video = project.add_asset(source).unwrap();
    let title = project
        .add_timeline(video, Some("Main".to_string()))
        .unwrap();
    let mut tracks = Vec::new();
    for clips in audio {
        let mut clips = clips.iter().map(|(file, start)| AudioClip {
            asset: if *file == source {
                video
            } else {
                project.add_asset(file).unwrap()
            },
            start: *start,
            trim_start: 0,
            trim_end: None,
        });
        let first = clips.next().unwrap();
        tracks.push(AudioTrack {
            asset: first.asset,
            language: String::new(),
            stream: 0,
            start: first.start,
            trim_start: 0,
            trim_end: None,
            more: clips.collect(),
        });
    }
    project.timeline_mut(title).unwrap().audio = tracks;
    project.settings.first_play = Link::Timeline {
        id: title,
        chapter: 0,
    };
    let options = BuildOptions {
        output: OutputKind::Folder,
        path: dir.join("disc"),
        cache: Some(dir.join("cache")),
        audio_language: None,
        project_cache: None,
    };
    (project, options)
}

/// M6.1483: the room asked for counts the sound the build converts and joins in the cache: four seconds of AAC (decoded
/// to 768,000 bytes of WAV, made 96,000 of Dolby Digital) and two clips of Dolby Digital of two seconds each, joined by
/// their frames (224,000 bytes). Before, only the video and sound taken out of the program stream.
#[test]
fn a_build_asks_for_the_room_of_the_sound_it_converts_and_joins() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("build-sound-room").unwrap();
    let Some(source) = program_stream(&ffmpeg, &dir) else {
        eprintln!("ffmpeg cannot make the program stream; skipping");
        return;
    };
    let sound = |name: &str, seconds: &str, codec: &[&str]| {
        let file = dir.join(name);
        let made = Command::new(&ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg(format!(
                "sine=frequency=330:sample_rate=48000:duration={seconds}"
            ))
            .args(["-ac", "2"])
            .args(codec)
            .arg(&file)
            .status();
        assert!(made.is_ok_and(|status| status.success()), "{name}");
        file
    };
    let aac = sound("sound.m4a", "4", &["-c:a", "aac", "-b:a", "128k"]);
    let one = sound("one.ac3", "2", &["-c:a", "ac3", "-b:a", "448k"]);
    let two = sound("two.ac3", "2", &["-c:a", "ac3", "-b:a", "448k"]);
    let (project, options) = dvd(&source, &[&[(&aac, 0)], &[(&one, 0), (&two, 60)]], &dir);
    let file = std::fs::metadata(&source).unwrap().len();
    let writes = room::build_writes(&project, &options);
    let taken = writes.get(1).map_or(0, |(_, bytes)| *bytes);
    let sound = taken.saturating_sub(file);
    assert!(
        (1_040_000..1_140_000).contains(&sound),
        "{sound} for the sound: {writes:?}"
    );
    build(&project, &options).unwrap();
    let in_cache = bytes_in(&dir.join("cache"));
    assert!(
        in_cache >= taken / 10 * 9,
        "{in_cache} in the cache of {taken}"
    );
    // It is there for the next build.
    let again = room::build_writes(&project, &options);
    assert_eq!(again.get(1).map(|(_, bytes)| *bytes), Some(0), "{again:?}");
}

#[test]
fn a_dvds_build_asks_for_the_room_of_the_streams_it_takes_out() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("build-taken-out-room").unwrap();
    let source = dir.join("dvd.mpg");
    let made = Command::new(&ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc=size=720x480:rate=30000/1001:duration=4,noise=alls=16:allf=t")
        .args([
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000:duration=4",
        ])
        .args([
            "-target", "ntsc-dvd", "-aspect", "16:9", "-b:v", "8000k", "-g", "15",
        ])
        .args(["-c:a", "ac3", "-b:a", "448k", "-ac", "2"])
        .arg(&source)
        .status();
    if !made.is_ok_and(|status| status.success()) {
        eprintln!("ffmpeg cannot make the program stream; skipping");
        return;
    }
    let mut project = Project::default();
    project.settings.kind = DiscKind::Dvd;
    project.settings.standard = VideoStandard::Ntsc;
    project.settings.widescreen = true;
    let video = project.add_asset(&source).unwrap();
    let title = project
        .add_timeline(video, Some("Main".to_string()))
        .unwrap();
    project.timeline_mut(title).unwrap().audio = vec![AudioTrack {
        asset: video,
        language: String::new(),
        stream: 0,
        start: 0,
        trim_start: 0,
        trim_end: None,
        more: Vec::new(),
    }];
    project.settings.first_play = Link::Timeline {
        id: title,
        chapter: 0,
    };
    let cache = dir.join("cache");
    let options = BuildOptions {
        output: OutputKind::Folder,
        path: dir.join("disc"),
        cache: Some(cache.clone()),
        audio_language: None,
        project_cache: None,
    };
    // Its video goes on the disc as it is: nothing is converted.
    assert_eq!(
        transcode_status(&project, Some(&cache)).get(&video),
        Some(&TranscodeStatus::Unneeded)
    );
    let file = std::fs::metadata(&source).unwrap().len();
    let writes = room::build_writes(&project, &options);
    let [_, (to, taken)] = writes.as_slice() else {
        panic!("{writes:?}");
    };
    assert_eq!((to, *taken), (&cache, file), "{writes:?}");

    build(&project, &options).unwrap();
    // As much was taken out (a little less: the program stream's packs are left).
    let in_cache = bytes_in(&cache);
    assert!(
        in_cache <= file && in_cache >= file / 10 * 9,
        "{in_cache} in the cache of {file}"
    );
    // It is there for the next build.
    let again = room::build_writes(&project, &options);
    assert_eq!(again.get(1).map(|(_, bytes)| *bytes), Some(0), "{again:?}");
}
