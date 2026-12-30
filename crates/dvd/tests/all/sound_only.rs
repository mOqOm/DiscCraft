//! M6.1335: a timeline of sound only (Encore's timeline of a sound file) is a title that plays black for as long as its
//! sound, with its chapters where they were put.

use disccraft_project::{AudioTrack, Link, Project, VideoStandard};
use disccraft_test_support::TempDir;
use std::path::Path;

/// `seconds` of stereo silence at 48 kHz.
fn silent_wav(path: &Path, seconds: u32) {
    let data = seconds * 192_000;
    let mut out = b"RIFF".to_vec();
    out.extend((36 + data).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16_u32.to_le_bytes());
    out.extend([1, 0, 2, 0]);
    out.extend(48_000_u32.to_le_bytes());
    out.extend(192_000_u32.to_le_bytes());
    out.extend([4, 0, 16, 0]);
    out.extend(b"data");
    out.extend(data.to_le_bytes());
    out.resize(out.len() + data as usize, 0);
    std::fs::write(path, out).unwrap();
}

/// A DVD of a sound-only timeline: its title is the sound over black, as long as the sound, a chapter on the frame it
/// was put on; the project keeps no video on the timeline.
#[test]
fn a_sound_only_timeline_is_a_title_of_black() {
    for standard in [VideoStandard::Ntsc, VideoStandard::Pal] {
        let dir = TempDir::new("dvd-sound-only-title").unwrap();
        let sound = dir.join("song.wav");
        silent_wav(&sound, 3);
        let mut project = Project::default();
        project.settings.standard = standard;
        let timeline = project.add_empty_timeline(Some("song".to_owned())).unwrap();
        let sound = project.add_asset(&sound).unwrap();
        project
            .timeline_mut(timeline)
            .unwrap()
            .audio
            .push(AudioTrack::of(sound));
        let rate = project.settings.frame_rate();
        let _ = project
            .add_chapter(timeline, rate.tick_of(37), None)
            .unwrap();
        project.settings.first_play = Link::Timeline {
            id: timeline,
            chapter: 0,
        };
        assert!(
            project
                .check()
                .iter()
                .all(|problem| problem.code != "emptyTimeline")
        );
        let out = dir.join("disc");
        disccraft_dvd::build_video_ts_with(&project, &out, &dir.join("cache"), &mut |_, _| {})
            .unwrap();
        let disc = disccraft_vm::load_video_ts(&out.join("VIDEO_TS")).unwrap();
        assert_eq!(disc.titles.len(), 1, "{standard:?}");
        assert_eq!(disc.titles[0].chapters, 2, "{standard:?}");
        let built = disccraft_dvd::with_black_for_sound(&project, &dir.join("cache")).unwrap();
        let black = built.timeline(timeline).unwrap().video;
        let stream = std::fs::read(&built.assets[&black].path).unwrap();
        let pictures = stream
            .windows(4)
            .filter(|code| *code == [0, 0, 1, 0])
            .count();
        // (M6.1661: 89.91 frames of NTSC are 90, as Encore CS6 counts the frames of a sound. It was 89, the whole
        // ones.)
        let frames = match standard {
            VideoStandard::Ntsc => 90,
            VideoStandard::Pal => 75,
        };
        assert_eq!(
            pictures, frames,
            "{standard:?}: the frames of three seconds"
        );
        assert!(project.timeline(timeline).unwrap().is_empty());
    }
}

/// M6.1353: a sound-only timeline is counted in the estimate as the build makes it, its sound over black: on a DVD, on an
/// SD Blu-ray and on an HD one, whose budget took it for a video of no length (the project check said "video duration must
/// be positive", and the estimate left it out on every disc). M6.1650: and the black the HD one's build encodes for it (in
/// 1080i's MPEG-2, 0.77 MB for 10 seconds on the disc), which was counted for nothing.
#[test]
fn a_sound_only_timeline_is_counted_in_the_estimate() {
    use disccraft_project::{BdVideo, DiscKind};
    let dir = TempDir::new("dvd-sound-only-estimate").unwrap();
    let sound = dir.join("song.wav");
    silent_wav(&sound, 10);
    // 10 seconds of 48 kHz 16-bit stereo: 1,920,000 bytes of samples.
    let samples = 1_920_000_u64;
    for (kind, video) in [
        (DiscKind::Dvd, BdVideo::Sd),
        (DiscKind::BluRay, BdVideo::Sd),
        (DiscKind::BluRay, BdVideo::Hd1080i59),
    ] {
        let mut project = Project::default();
        project.settings.kind = kind;
        project.settings.bd_video = video;
        let timeline = project.add_empty_timeline(Some("song".to_owned())).unwrap();
        let asset = project.add_asset(&sound).unwrap();
        project
            .timeline_mut(timeline)
            .unwrap()
            .audio
            .push(AudioTrack::of(asset));
        project.settings.first_play = Link::Timeline {
            id: timeline,
            chapter: 0,
        };
        let budget = disccraft_dvd::hd_budget(&project);
        assert!(budget.is_ok(), "{kind:?} {video:?}: {budget:?}");
        let estimate = disccraft_dvd::estimate(&project).unwrap();
        let counted = estimate
            .timelines
            .iter()
            .find(|(id, _)| *id == timeline)
            .map(|(_, bytes)| *bytes);
        let bytes = counted.unwrap_or(0);
        let black = match video {
            BdVideo::Hd1080i59 => 700_000,
            _ => 0,
        };
        assert!(
            bytes >= samples + black && bytes < samples * 3 / 2 + black,
            "{kind:?} {video:?}: the title counted {counted:?} bytes"
        );
        assert!(estimate.estimated_bytes >= bytes, "{kind:?} {video:?}");
    }
}

/// M6.1613: the black a timeline of sound alone keeps (`endGap`: its sound put in the place of a longer one, M6.1605) is in
/// its title once: 3 seconds of sound and 120 frames kept make a title of 120 frames, on NTSC and PAL. Before, the black
/// video the build made for the sound was as long as that, and its copy of the project still kept the 120 frames after
/// it: the title was 240 frames long. The project as the build makes it is made so again as it is.
#[test]
fn the_black_a_timeline_of_sound_alone_keeps_is_in_its_title_once() {
    for (standard, frame_90k) in [
        (VideoStandard::Ntsc, 90_000.0 * 1_001.0 / 30_000.0),
        (VideoStandard::Pal, 3_600.0),
    ] {
        let dir = TempDir::new("dvd-sound-only-kept").unwrap();
        let sound = dir.join("song.wav");
        silent_wav(&sound, 3);
        let mut project = Project::default();
        project.settings.standard = standard;
        let timeline = project.add_empty_timeline(Some("song".to_owned())).unwrap();
        let sound = project.add_asset(&sound).unwrap();
        let found = project.timeline_mut(timeline).unwrap();
        found.audio.push(AudioTrack::of(sound));
        found.end_gap = 120;
        project.settings.first_play = Link::Timeline {
            id: timeline,
            chapter: 0,
        };
        let found = project.timeline(timeline).unwrap();
        assert_eq!(disccraft_dvd::title_end_frame(&project, found, 0), 120);
        let (out, cache) = (dir.join("disc"), dir.join("cache"));
        let report =
            disccraft_dvd::build_video_ts_with(&project, &out, &cache, &mut |_, _| {}).unwrap();
        let frames = f64::from(report.titles[0].duration_90k) / frame_90k;
        assert!(
            (frames - 120.0).abs() <= 1.0,
            "{standard:?}: {frames} frames"
        );
        // (A decoder reads its pictures and its sound to the end without an error.)
        if let Some(ffmpeg) = disccraft_test_support::ffmpeg() {
            let decoded = std::process::Command::new(&ffmpeg)
                .args(["-v", "error", "-err_detect", "explode", "-i"])
                .arg(out.join("VIDEO_TS/VTS_01_1.VOB"))
                .args(["-f", "null", "-"])
                .output()
                .unwrap();
            assert!(decoded.stderr.is_empty(), "{standard:?}: {decoded:?}");
        }
        let built = disccraft_dvd::as_built(&project, &cache, &|_, _| None).unwrap();
        let again = disccraft_dvd::as_built(&built, &cache, &|_, _| None).unwrap();
        assert!(
            matches!(again, std::borrow::Cow::Borrowed(_)),
            "{standard:?}: {:?}",
            again
                .timeline(timeline)
                .map(disccraft_project::Timeline::videos)
        );
    }
}

/// M6.1626: what a build keeps of a track of many clips in its cache grows with the clips, not with their square: four times the
/// clips (and the title four times as long) take about four times the room, for clips that play whole and
/// trimmed ones. Each clip's sound was written with silence in front of it up to where the clip starts, a file as long as
/// the title that far (80 clips of a minute: 37 GB).
#[test]
fn the_cache_of_a_track_grows_with_its_clips() {
    use disccraft_project::AudioClip;
    let bytes = |clips: u32, trimmed: bool| {
        let dir = TempDir::new("dvd-clips-cache").unwrap();
        let sound = dir.join("song.wav");
        silent_wav(&sound, 2);
        let mut project = Project::default();
        let timeline = project.add_empty_timeline(Some("song".to_owned())).unwrap();
        let sound = project.add_asset(&sound).unwrap();
        // Each a second (or two) long, one behind the other.
        let long = if trimmed { 30 } else { 60 };
        let clip = |index: u32| AudioClip {
            asset: sound,
            start: index * long,
            trim_start: 0,
            trim_end: trimmed.then_some(long),
            end_gap: 0,
        };
        let mut track = AudioTrack::of(sound);
        track.trim_end = clip(0).trim_end;
        track.more = (1..clips).map(clip).collect();
        project.timeline_mut(timeline).unwrap().audio.push(track);
        project.settings.first_play = Link::Timeline {
            id: timeline,
            chapter: 0,
        };
        let cache = dir.join("cache");
        disccraft_dvd::build_video_ts_with(&project, &dir.join("disc"), &cache, &mut |_, _| {})
            .unwrap();
        let files: Vec<(String, u64)> = std::fs::read_dir(&cache)
            .unwrap()
            .map(|entry| {
                let entry = entry.unwrap();
                let name = entry.file_name().to_string_lossy().into_owned();
                (name, entry.metadata().unwrap().len())
            })
            .filter(|(name, _)| name.ends_with(".wav"))
            .collect();
        (files.iter().map(|(_, bytes)| bytes).sum::<u64>(), files)
    };
    for trimmed in [false, true] {
        let (few, _) = bytes(6, trimmed);
        let (many, files) = bytes(24, trimmed);
        // (Four times the clips; 4.5 leaves room for the file decoded once.)
        assert!(
            many * 2 <= few * 9,
            "trimmed {trimmed}: {few} bytes of 6 clips, {many} of 24: {files:?}"
        );
    }
}

/// M6.1642: a track of trimmed clips, each a part of its file, is joined from where the parts are in the file: the
/// cache keeps the joined sound and no part of the file cut out on its own. Each trimmed clip's part was written as a
/// file first (`<key>.cut<ms>-<ms>.wav`), and the joined file was a second copy of it.
#[test]
fn trimmed_clips_are_joined_from_where_they_are_in_their_file() {
    use disccraft_project::AudioClip;
    let dir = TempDir::new("dvd-trimmed-clips").unwrap();
    let sound = dir.join("song.wav");
    silent_wav(&sound, 4);
    let mut project = Project::default();
    let timeline = project.add_empty_timeline(Some("song".to_owned())).unwrap();
    let sound = project.add_asset(&sound).unwrap();
    // A second each, each a part of the file of its own, one behind the other.
    let clip = |index: u32| AudioClip {
        asset: sound,
        start: index * 30,
        trim_start: index * 5,
        trim_end: Some(index * 5 + 30),
        end_gap: 0,
    };
    let mut track = AudioTrack::of(sound);
    track.trim_end = clip(0).trim_end;
    track.more = (1..12).map(clip).collect();
    project.timeline_mut(timeline).unwrap().audio.push(track);
    project.settings.first_play = Link::Timeline {
        id: timeline,
        chapter: 0,
    };
    let cache = dir.join("cache");
    disccraft_dvd::build_video_ts_with(&project, &dir.join("disc"), &cache, &mut |_, _| {})
        .unwrap();
    let mut sounds: Vec<(String, u64)> = std::fs::read_dir(&cache)
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            let name = entry.file_name().to_string_lossy().into_owned();
            (name, entry.metadata().unwrap().len())
        })
        .filter(|(name, _)| name.ends_with(".wav"))
        .collect();
    sounds.sort();
    assert!(
        sounds.iter().all(|(name, _)| !name.contains(".cut")),
        "{sounds:?}"
    );
    // The joined sound: 12 seconds of stereo.
    let joined = sounds
        .iter()
        .filter(|(name, _)| name.contains(".seq"))
        .map(|(_, bytes)| *bytes)
        .collect::<Vec<_>>();
    assert_eq!(joined.len(), 1, "{sounds:?}");
    assert!(
        (11 * 192_000..13 * 192_000).contains(&joined[0]),
        "{sounds:?}"
    );
}

/// M6.1639: a track of one clip trimmed and moved along it keeps its sound in the cache once: the part of its file with its
/// silence in front, read from where it is in the file. The part was cut out into a file of its own first
/// (`<key>.cut<ms>-<ms>.wav`), and then copied behind its silence.
#[test]
fn a_clip_trimmed_and_moved_is_written_once() {
    let dir = TempDir::new("dvd-trimmed-moved").unwrap();
    let sound = dir.join("song.wav");
    silent_wav(&sound, 4);
    let mut project = Project::default();
    let timeline = project.add_empty_timeline(Some("song".to_owned())).unwrap();
    let sound = project.add_asset(&sound).unwrap();
    // Two seconds of the file from half a second on, a second along the track.
    let mut track = AudioTrack::of(sound);
    track.start = 30;
    track.trim_start = 15;
    track.trim_end = Some(75);
    project.timeline_mut(timeline).unwrap().audio.push(track);
    project.settings.first_play = Link::Timeline {
        id: timeline,
        chapter: 0,
    };
    let cache = dir.join("cache");
    disccraft_dvd::build_video_ts_with(&project, &dir.join("disc"), &cache, &mut |_, _| {})
        .unwrap();
    let mut sounds: Vec<(String, u64)> = std::fs::read_dir(&cache)
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            let name = entry.file_name().to_string_lossy().into_owned();
            (name, entry.metadata().unwrap().len())
        })
        .filter(|(name, _)| name.ends_with(".wav"))
        .collect();
    sounds.sort();
    assert!(
        sounds.iter().all(|(name, _)| !name.contains(".cut")),
        "{sounds:?}"
    );
    // The part with its silence: three seconds of stereo.
    let delayed = sounds
        .iter()
        .filter(|(name, _)| name.contains(".delay"))
        .map(|(_, bytes)| *bytes)
        .collect::<Vec<_>>();
    assert_eq!(delayed.len(), 1, "{sounds:?}");
    assert!(
        (2 * 192_000..4 * 192_000).contains(&delayed[0]),
        "{sounds:?}"
    );
}
