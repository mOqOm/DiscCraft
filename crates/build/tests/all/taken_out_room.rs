//! M6.1478: the room a DVD's build asks for before it begins counts what it takes out into the cache of the program
//! streams that go on the disc as they are (their video and their sound, which it puts on the disc from there). It
//! counted only the videos it converts: a DVD-9 of six titles of program streams (8.2 GB) took 8.0 GB in the cache besides
//! the disc's 8.5, and was told it needed 8.5 (now 8.2 more). M6.1483: and the sound it converts (decoded into a WAV
//! there, then made Dolby Digital there) or joins by its frames (a Blu-ray of three hours joined 605 MB of Dolby Digital
//! there). Four seconds of a DVD's MPEG-2 with Dolby Digital, AAC and Dolby Digital files, which ffmpeg makes (skipped
//! without it). M6.1530: and what it makes there of sound that goes on the disc as it is, the videos a DVD converts (each
//! whole and once) and joins, and the moving menus; a video several timelines play is counted once.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_build::{BuildOptions, OutputKind, TranscodeStatus, build, room, transcode_status};
use disccraft_project::{
    AssetId, AudioClip, AudioTrack, BdVideo, ClipTrim, DiscKind, Link, MenuBackground, Project,
    TimelineId, VideoStandard,
};
use disccraft_test_support::{TempDir, ffmpeg};
use std::path::{Path, PathBuf};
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
            end_gap: 0,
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
            end_gap: 0,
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
        end_gap: 0,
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

/// M6.1530: the files the tests below build discs of, made by ffmpeg into `dir` (`None` when it cannot make them): four
/// seconds each.
struct Material {
    /// A DVD's program stream of MPEG-2 and Dolby Digital that goes on the disc as it is, its pictures noisy.
    mpg: PathBuf,
    /// A DVD's MPEG-2 elementary stream that goes on the disc as it is.
    m2v: PathBuf,
    /// 720p59.94 H.264 that an HD Blu-ray takes as it is.
    hd: PathBuf,
    /// Eight seconds of small H.264 with AAC, which both discs convert.
    small: PathBuf,
    /// Dolby Digital (448 kbit/s), PCM and DTS (768 kbit/s) files of stereo.
    ac3: PathBuf,
    wav: PathBuf,
    dts: PathBuf,
    /// The HD video with Dolby Digital in an MKV, and with DTS.
    hd_ac3: PathBuf,
    hd_dts: PathBuf,
}

impl Material {
    fn new(ffmpeg: &Path, dir: &TempDir) -> Option<Self> {
        let make = |name: &str, args: &str| {
            let out = dir.join(name);
            let done = Command::new(ffmpeg)
                .args(["-v", "error", "-nostdin", "-y"])
                .args(args.split(' '))
                .arg(&out)
                .status();
            done.is_ok_and(|status| status.success()).then_some(out)
        };
        let hd =
            "-f lavfi -i testsrc2=size=1280x720:rate=60000/1001:duration=4,noise=alls=30:allf=t";
        let h264 = "-c:v libx264 -preset ultrafast -profile:v high -level 4.1 -pix_fmt yuv420p -b:v 12M \
            -x264-params bframes=2:keyint=60:aud=0:vbv-maxrate=20000:vbv-bufsize=20000";
        let sine = "-f lavfi -i sine=frequency=330:sample_rate=48000:duration=4";
        Some(Self {
            mpg: program_stream(ffmpeg, dir)?,
            m2v: make(
                "sd.m2v",
                "-f lavfi -i testsrc=size=720x480:rate=30000/1001:duration=4 -c:v mpeg2video -b:v 6000k \
                 -maxrate 8000k -bufsize 1835k -g 15 -sc_threshold 1000000000 -flags +cgop -aspect 16:9 -f mpeg2video",
            )?,
            hd: make("hd.mp4", &format!("{hd} {h264}"))?,
            small: make(
                "small.mp4",
                "-f lavfi -i testsrc2=size=640x360:rate=30000/1001:duration=8,noise=alls=30:allf=t -f lavfi \
                 -i sine=frequency=330:sample_rate=48000:duration=8 -t 8 -c:v libx264 -preset ultrafast \
                 -pix_fmt yuv420p -c:a aac -b:a 128k",
            )?,
            ac3: make("s.ac3", &format!("{sine} -ac 2 -c:a ac3 -b:a 448k"))?,
            wav: make("s.wav", &format!("{sine} -ac 2 -c:a pcm_s16le"))?,
            dts: make(
                "s.dts",
                &format!("{sine} -ac 2 -c:a dca -strict -2 -b:a 768k"),
            )?,
            hd_ac3: make(
                "hd_ac3.mkv",
                &format!("{hd} {sine} -t 4 {h264} -c:a ac3 -b:a 448k -ac 2"),
            )?,
            hd_dts: make(
                "hd_dts.mkv",
                &format!("{hd} {sine} -t 4 {h264} -c:a dca -strict -2 -b:a 768k -ac 2"),
            )?,
        })
    }
}

/// A project of `kind` (NTSC 16:9; a Blu-ray of 720p59.94) with `count` timelines of `video`, each with an audio track of
/// `sound` (the video's own when `None`) at `start` frames, trimmed to `trim`.
fn disc_of(
    kind: DiscKind,
    video: &Path,
    count: usize,
    (sound, start, trim): (Option<&Path>, u32, ClipTrim),
) -> (Project, AssetId, Vec<TimelineId>) {
    let mut project = Project::default();
    project.settings.kind = kind;
    project.settings.standard = VideoStandard::Ntsc;
    project.settings.widescreen = true;
    project.settings.bd_video = BdVideo::Hd720p59;
    let asset = project.add_asset(video).unwrap();
    let sound = sound.map_or(asset, |file| project.add_asset(file).unwrap());
    let mut timelines = Vec::new();
    for index in 0..count {
        let timeline = project
            .add_timeline(asset, Some(format!("T{index}")))
            .unwrap();
        project.timeline_mut(timeline).unwrap().audio = vec![AudioTrack {
            asset: sound,
            language: String::new(),
            stream: 0,
            start,
            trim_start: trim.start,
            trim_end: trim.end,
            more: Vec::new(),
            end_gap: 0,
        }];
        timelines.push(timeline);
    }
    project.settings.first_play = Link::Timeline {
        id: timelines[0],
        chapter: 0,
    };
    (project, asset, timelines)
}

/// The options of a folder built into `dir`, with the cache there.
fn folder_in(dir: &Path) -> BuildOptions {
    BuildOptions {
        output: OutputKind::Folder,
        path: dir.join("disc"),
        cache: Some(dir.join("cache")),
        audio_language: None,
        project_cache: None,
    }
}

/// What the build of `project` into a folder in `dir` asks for in its cache, what it then writes there (it builds), and
/// what it asks for after that.
fn cache_room(project: &Project, dir: &Path) -> (u64, u64, u64) {
    let options = folder_in(dir);
    let in_cache =
        |writes: Vec<(PathBuf, u64)>| writes.get(1).map_or(u64::MAX, |(_, bytes)| *bytes);
    let asked = in_cache(room::build_writes(project, &options));
    build(project, &options).unwrap();
    let written = bytes_in(&dir.join("cache"));
    (
        asked,
        written,
        in_cache(room::build_writes(project, &options)),
    )
}

/// Whether `asked` is within `percent` of `written`.
fn near(asked: u64, written: u64, percent: u64) -> bool {
    asked.abs_diff(written) <= written / 100 * percent
}

/// M6.1530: the room asked for in the cache counts what the build makes there of sound that goes on the disc as it is: a
/// Dolby Digital file's frames trimmed (140 KB; and its build no longer stops, the cache made first: before, the sound was
/// cut on its own thread before anything else had made the cache, and the build stopped with "path not found"), a WAV file
/// decoded and trimmed (1.25 MB, two timelines making it once), Dolby Digital moved by two seconds (its silence in front,
/// 336 KB), DTS moved (576 KB), and the Dolby Digital and DTS of an MKV taken out (222 and 384 KB). Before, none of it
/// (0 for each of the DVD's titles of an elementary stream, and for the Blu-ray's). What it asks for after the build is
/// nothing.
#[test]
fn a_build_asks_for_the_room_of_what_it_makes_of_sound_as_it_is() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("build-sound-as-it-is-room").unwrap();
    let Some(material) = Material::new(&ffmpeg, &dir) else {
        eprintln!("ffmpeg cannot make the material (no libx264?); skipping");
        return;
    };
    let whole = ClipTrim::default();
    let trimmed = ClipTrim {
        start: 15,
        end: Some(90),
    };
    let (dvd, bd) = (DiscKind::Dvd, DiscKind::BluRay);
    let cases = [
        (
            "DVD, Dolby Digital trimmed",
            dvd,
            &material.m2v,
            1,
            Some(&material.ac3),
            0,
            trimmed,
            5,
        ),
        (
            "DVD, WAV trimmed in two",
            dvd,
            &material.m2v,
            2,
            Some(&material.wav),
            0,
            trimmed,
            5,
        ),
        (
            "Blu-ray, Dolby Digital moved",
            bd,
            &material.hd,
            1,
            Some(&material.ac3),
            60,
            whole,
            10,
        ),
        (
            "Blu-ray, DTS moved",
            bd,
            &material.hd,
            1,
            Some(&material.dts),
            60,
            whole,
            10,
        ),
        (
            "Blu-ray, an MKV's Dolby Digital",
            bd,
            &material.hd_ac3,
            1,
            None,
            0,
            whole,
            10,
        ),
        (
            "Blu-ray, an MKV's DTS in two",
            bd,
            &material.hd_dts,
            2,
            None,
            0,
            whole,
            10,
        ),
    ];
    for (index, (name, kind, video, count, sound, start, trim, percent)) in
        cases.into_iter().enumerate()
    {
        let (project, _, _) = disc_of(
            kind,
            video,
            count,
            (sound.map(PathBuf::as_path), start, trim),
        );
        let (asked, written, again) = cache_room(&project, &dir.join(format!("{index}")));
        assert!(written > 100_000, "{name}: {written} written");
        assert!(
            near(asked, written, percent),
            "{name}: {asked} asked for, {written} written"
        );
        assert_eq!(again, 0, "{name}: after the build");
    }
}

/// M6.1530: a video that several timelines play is converted once, and a DVD converts all of a file that a timeline plays a
/// part of (and joins the part into a file of its own): the room asked for counts the video once (9.7 MB of a DVD's MPEG-2
/// and its sound for eight seconds, 26.9 MB of a Blu-ray's H.264; before, three times: 30.3 and 85.1 MB), and all of it
/// with the part joined (12.1 MB written, 4.0 asked for before).
#[test]
fn a_video_is_counted_once_and_whole() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("build-video-once-room").unwrap();
    let Some(material) = Material::new(&ffmpeg, &dir) else {
        eprintln!("ffmpeg cannot make the material (no libx264?); skipping");
        return;
    };
    let own = (None, 0, ClipTrim::default());
    for (index, kind) in [DiscKind::Dvd, DiscKind::BluRay].into_iter().enumerate() {
        let (project, asset, _) = disc_of(kind, &material.small, 3, own);
        let status = transcode_status(&project, None);
        assert_eq!(status.get(&asset), Some(&TranscodeStatus::Untranscoded));
        let (asked, written, again) = cache_room(&project, &dir.join(format!("three-{index}")));
        assert!(
            near(asked, written, 10),
            "{kind:?}: {asked} asked for, {written} written"
        );
        assert_eq!(again, 0, "{kind:?}: after the build");
    }
    let (mut project, _, timelines) = disc_of(DiscKind::Dvd, &material.small, 1, own);
    project.timeline_mut(timelines[0]).unwrap().video_trims = vec![ClipTrim {
        start: 30,
        end: Some(90),
    }];
    let (asked, written, again) = cache_room(&project, &dir.join("part"));
    assert!(
        near(asked, written, 10),
        "a part: {asked} asked for, {written} written"
    );
    assert_eq!(again, 0, "a part: after the build");
}

/// M6.1530: a DVD's title of two clips is joined into one file in the cache (835 KB of MPEG-2), and so is one with black
/// after its video for its sound moved past it: the room asked for counts it until the build has made it, and again when the
/// title is made of something else (the second clip trimmed). Two timelines that play the same are joined once, and an
/// audio track that plays nothing (given a silence by the build) does not make the title another. Before, the joined
/// video counted nothing.
#[test]
fn a_dvds_joined_title_is_counted_until_it_is_made() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("build-joined-room").unwrap();
    let Some(material) = Material::new(&ffmpeg, &dir) else {
        eprintln!("ffmpeg cannot make the material (no libx264?); skipping");
        return;
    };
    let whole = ClipTrim::default();
    let (mut project, asset, timelines) = disc_of(
        DiscKind::Dvd,
        &material.m2v,
        1,
        (Some(material.ac3.as_path()), 0, whole),
    );
    project.timeline_mut(timelines[0]).unwrap().more_video = vec![asset];
    let (asked, written, again) = cache_room(&project, &dir.join("two"));
    assert!(written > 800_000, "{written} written");
    assert!(
        near(asked, written, 5),
        "two clips: {asked} asked for, {written} written"
    );
    assert_eq!(again, 0, "two clips: after the build");
    project.timeline_mut(timelines[0]).unwrap().video_trims = vec![
        whole,
        ClipTrim {
            start: 0,
            end: Some(60),
        },
    ];
    let options = folder_in(&dir.join("two"));
    let trimmed = room::build_writes(&project, &options);
    let asked = trimmed.get(1).map_or(0, |(_, bytes)| *bytes);
    assert!(
        near(asked, written * 3 / 4, 15),
        "trimmed: {asked} asked for"
    );

    // With an audio track that plays nothing besides, which the build gives a moment of silence of its own.
    let (mut project, asset, timelines) = disc_of(
        DiscKind::Dvd,
        &material.m2v,
        1,
        (Some(material.ac3.as_path()), 0, whole),
    );
    let timeline = project.timeline_mut(timelines[0]).unwrap();
    timeline.more_video = vec![asset];
    timeline.audio.push(AudioTrack::empty());
    let (asked, written, again) = cache_room(&project, &dir.join("silent"));
    assert!(
        near(asked, written, 5),
        "a silent track: {asked} asked for, {written} written"
    );
    assert_eq!(again, 0, "a silent track: after the build");

    // Its sound moved past its video, in two timelines.
    let (project, _, _) = disc_of(
        DiscKind::Dvd,
        &material.m2v,
        2,
        (Some(material.ac3.as_path()), 60, whole),
    );
    let (asked, written, again) = cache_room(&project, &dir.join("black"));
    assert!(
        near(asked, written, 15),
        "black after it: {asked} asked for, {written} written"
    );
    assert_eq!(again, 0, "black after it: after the build");
}

/// M6.1530: a moving menu is made in the cache, one play of it (3.0 MB of a DVD's MPEG-2 for four seconds, 7.9 MB of a
/// Blu-ray's H.264): the room asked for counts it until it is rendered. Before, nothing.
#[test]
fn a_moving_menu_is_counted_until_it_is_rendered() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("build-motion-room").unwrap();
    let Some(material) = Material::new(&ffmpeg, &dir) else {
        eprintln!("ffmpeg cannot make the material (no libx264?); skipping");
        return;
    };
    for (kind, video) in [
        (DiscKind::Dvd, &material.m2v),
        (DiscKind::BluRay, &material.hd),
    ] {
        let (mut project, _, timelines) = disc_of(
            kind,
            video,
            1,
            (Some(material.ac3.as_path()), 0, ClipTrim::default()),
        );
        // Of the noisy pictures, which come out at the rate the menu is made at.
        let background = match kind {
            DiscKind::Dvd => project.add_asset(&material.mpg).unwrap(),
            DiscKind::BluRay => project.add_asset(&material.hd).unwrap(),
        };
        let menu = project.add_menu(Some("Motion".to_string())).unwrap();
        let link = Link::Timeline {
            id: timelines[0],
            chapter: 0,
        };
        project
            .add_button(menu, "Play".to_string(), None, link)
            .unwrap();
        project.menu_mut(menu).unwrap().background = MenuBackground::Video {
            asset: background,
            seconds: 4,
            layers: None,
        };
        project.settings.first_play = Link::Menu {
            id: menu,
            button: None,
        };
        let here = dir.join(format!("{kind:?}"));
        let options = folder_in(&here);
        let without = {
            let mut still = project.clone();
            still.menu_mut(menu).unwrap().background = MenuBackground::default();
            room::build_writes(&still, &options)
                .get(1)
                .map_or(0, |(_, bytes)| *bytes)
        };
        let (asked, written, again) = cache_room(&project, &here);
        let menu_made = written.saturating_sub(without);
        let menu_asked = asked.saturating_sub(without);
        assert!(
            menu_made > 2_000_000,
            "{kind:?}: {menu_made} of the menu written"
        );
        assert!(
            near(menu_asked, menu_made, 10),
            "{kind:?}: {menu_asked} asked for, {menu_made} written"
        );
        assert_eq!(again, 0, "{kind:?}: after the build");
    }
}

/// M6.1530: what the room a build asks for says, by the drives it writes to, for a DVD that plays its material many times
/// (one program stream in three timelines, each with a Dolby Digital file moved along it, and a video it converts in two):
/// the disc and the cache on one drive together, apart when they are on two; a folder and an image. What it needs is about
/// what the build writes (its disc, and its cache), and the drive with a byte less than that is the one told of, with those
/// numbers. Before, the converted video was counted twice and the sound copies not at all.
#[test]
fn the_room_is_told_by_drive_and_output() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("build-room-drives").unwrap();
    let Some(material) = Material::new(&ffmpeg, &dir) else {
        eprintln!("ffmpeg cannot make the material (no libx264?); skipping");
        return;
    };
    let (mut project, _, timelines) = disc_of(
        DiscKind::Dvd,
        &material.mpg,
        3,
        (Some(material.ac3.as_path()), 60, ClipTrim::default()),
    );
    let small = project.add_asset(&material.small).unwrap();
    for name in ["C0", "C1"] {
        let timeline = project.add_timeline(small, Some(name.to_string())).unwrap();
        project.timeline_mut(timeline).unwrap().audio = vec![AudioTrack::of(small)];
    }
    assert_eq!(timelines.len(), 3);
    for (index, output) in [OutputKind::Folder, OutputKind::Iso]
        .into_iter()
        .enumerate()
    {
        let here = dir.join(format!("{index}"));
        let options = BuildOptions {
            output,
            path: here.join(if output == OutputKind::Iso {
                "disc.iso"
            } else {
                "disc"
            }),
            ..folder_in(&here)
        };
        let writes = room::build_writes(&project, &options);
        let [(disc, disc_bytes), (cache, cache_bytes)] = writes.as_slice() else {
            panic!("{writes:?}");
        };
        let (disc_bytes, cache_bytes) = (*disc_bytes, *cache_bytes);
        let both = disc_bytes + cache_bytes;
        let one_drive = |_: &Path, _: &Path| true;
        let two_drives = |_: &Path, _: &Path| false;
        // One drive: told of the first place it writes, with all of it.
        let short = room::short_of_room(&writes, one_drive, |_| Some(both - 1)).unwrap();
        assert_eq!(
            (&short.folder, short.needed, short.free),
            (disc, both, both - 1)
        );
        assert_eq!(
            room::short_of_room(&writes, one_drive, |_| Some(both)),
            None
        );
        // Two: each its own; the cache's drive is the one with too little room.
        let free = |folder: &Path| {
            Some(if folder == cache.as_path() {
                cache_bytes - 1
            } else {
                both
            })
        };
        let short = room::short_of_room(&writes, two_drives, free).unwrap();
        assert_eq!((&short.folder, short.needed), (cache, cache_bytes));
        assert_eq!(
            room::short_of_room(&writes, two_drives, |_| Some(cache_bytes.max(disc_bytes))),
            None
        );

        build(&project, &options).unwrap();
        let written_disc = if output == OutputKind::Iso {
            std::fs::metadata(&options.path).unwrap().len()
        } else {
            bytes_in(&options.path)
        };
        let written_cache = bytes_in(cache);
        assert!(
            near(disc_bytes, written_disc, 10),
            "{output:?}: {disc_bytes} for the disc, {written_disc} written"
        );
        assert!(
            near(cache_bytes, written_cache, 10),
            "{output:?}: {cache_bytes} for the cache, {written_cache} written"
        );
    }
}
