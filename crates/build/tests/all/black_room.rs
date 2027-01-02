//! M6.1647 check: the disc's estimate (which the rates, the project's check, the room a build asks for and the plan to
//! make a disc fit are worked out from) counts the black that the build of a DVD or of an SD Blu-ray makes, as its
//! titles take it on the disc: of a timeline of sound alone, behind a video whose sound (or the black a clip of it keeps)
//! or whose own kept black goes on past it, and in a gap between clips; and of a DVD's title with a parental alternative,
//! the alternative's sound. The room asked for counts the black videos the build writes into its cache. And the rates
//! the estimate and the transcode status work out are the build's, which counts the black it has made. M6.1650: and of a
//! Blu-ray in HD (or SD H.264), whose build encodes its black in the title's coding: a gap's too, as it takes; the room
//! asked for counts it, and an SD Blu-ray's joined video.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::cache_sound_room::{bytes_in, noisy, tone};
use disccraft_build::room::build_writes;
use disccraft_build::{BuildOptions, OutputKind, TranscodeStatus, build, transcode_status};
use disccraft_project::{
    AudioTrack, BdCodec, BdVideo, Capacity, DiscKind, Link, ParentalChapter, Project, Tick,
    VideoStandard,
};
use disccraft_test_support::{TempDir, ffmpeg};
use std::path::Path;

/// One second, in ticks.
const SECOND: i64 = 254_016_000_000;

/// How much less than the titles on the disc the estimate may count: a part in two hundred (a DVD's estimate counts its
/// packs about; the sound's leave a few kilobytes empty).
const SHORT_BY: u64 = 200;

/// M6.1650: how much less than an HD Blu-ray's titles its estimate may count: a part in a hundred (the processor's H.264 of a
/// clip that another clip follows came out 1.8 % larger than with nothing after it, 31.75 MB and 31.19 of 10 seconds at
/// 25 Mbit/s, where the estimate counts half a part in a hundred more than a title's).
const HD_SHORT_BY: u64 = 100;

/// M6.1650: what a build writes into its cache besides that the room asked for need not count, bytes: the notes of what it
/// made (a title's video, the black of an HD title), a few dozen bytes each.
const NOTES: u64 = 4096;

/// How much more than the titles the estimate may count: 3 % (an SD Blu-ray's transport stream counts the tables and the
/// packets of sound for as long as the title plays, and a title whose sound ends before its black has none there).
const MORE_BY: f64 = 1.03;

/// A disc of `kind` in `standard` that holds `bytes`.
fn disc(kind: DiscKind, standard: VideoStandard, bytes: u64) -> Project {
    let mut project = Project::default();
    project.settings.kind = kind;
    project.settings.bd_video = BdVideo::Sd;
    project.settings.standard = standard;
    project.settings.capacity = Capacity::Custom { bytes };
    project
}

/// `project` with one timeline: of `video` (none: of sound alone), with an audio track of `sound` that keeps `kept` frames of
/// black after it (M6.1619), and that keeps `end_gap` frames after its last clip (M6.1605).
fn one_timeline(
    mut project: Project,
    video: Option<&Path>,
    (sound, kept): (Option<&Path>, u32),
    end_gap: u32,
) -> Project {
    let t = match video {
        Some(video) => {
            let asset = project.add_asset(video).unwrap();
            project.add_timeline(asset, None).unwrap()
        }
        None => project.add_empty_timeline(Some("tone".to_owned())).unwrap(),
    };
    if let Some(sound) = sound {
        let sound = project.add_asset(sound).unwrap();
        let mut track = AudioTrack::of(sound);
        track.end_gap = kept;
        project.timeline_mut(t).unwrap().audio.push(track);
    }
    project.timeline_mut(t).unwrap().end_gap = end_gap;
    project.settings.first_play = Link::Timeline { id: t, chapter: 0 };
    project
}

/// `project` with one timeline of `one` and then `two`, `gap` frames of black between them.
fn apart(mut project: Project, (one, two): (&Path, &Path), gap: u32) -> Project {
    let one = project.add_asset(one).unwrap();
    let two = project.add_asset(two).unwrap();
    let t = project.add_timeline(one, None).unwrap();
    let timeline = project.timeline_mut(t).unwrap();
    timeline.more_video = vec![two];
    timeline.video_gaps = vec![0, gap];
    project.settings.first_play = Link::Timeline { id: t, chapter: 0 };
    project
}

/// `project` with one timeline of `main`, with `other` in place of its second chapter (at five seconds) for a parental
/// level.
fn parental(mut project: Project, (main, other): (&Path, &Path)) -> Project {
    let asset = project.add_asset(main).unwrap();
    let alternative = project.add_asset(other).unwrap();
    let t = project.add_timeline(asset, None).unwrap();
    project.add_chapter(t, Tick(5 * SECOND), None).unwrap();
    project.timeline_mut(t).unwrap().parental_chapters = vec![ParentalChapter {
        chapter: 1,
        level: 4,
        alternative,
    }];
    project.settings.first_play = Link::Timeline { id: t, chapter: 0 };
    project
}

/// The bytes of the titles under `folder`: a DVD's VOBs, a Blu-ray's clips.
fn titles_in(folder: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return 0;
    };
    let title = |path: &Path| {
        let extension = path.extension().and_then(|extension| extension.to_str());
        extension.is_some_and(|extension| matches!(extension, "VOB" | "m2ts"))
    };
    entries
        .filter_map(Result::ok)
        .map(|entry| match entry.file_type() {
            Ok(kind) if kind.is_dir() => titles_in(&entry.path()),
            _ if title(&entry.path()) => entry.metadata().map_or(0, |metadata| metadata.len()),
            _ => 0,
        })
        .sum()
}

/// M6.1647: of the build of the disc `name` of `project` (in `dir`, its cache `cache`, which other discs share), whether
/// the estimate is no less than the titles it made by more than a part in `short_by` of them ([`SHORT_BY`]), and no more
/// than [`MORE_BY`]; with `cached`, whether the room the command line asks for of the cache holds what the build wrote there
/// by as little (but for its [`NOTES`]), and is no more than 15 % more than it, and (M6.1650) once it is built, nothing.
/// What is not, said.
fn check(
    (dir, cache): (&TempDir, &Path),
    name: &str,
    project: &Project,
    (cached, short_by): (bool, u64),
) -> Vec<String> {
    let options = BuildOptions {
        output: OutputKind::Folder,
        path: dir.join(name),
        cache: Some(cache.to_path_buf()),
        audio_language: None,
        project_cache: None,
    };
    let counted = disccraft_dvd::counted_on_the_disc(project).unwrap().0;
    // (M6.1694: without the image's file system and navigation files, which the titles are not.)
    let estimate = disccraft_dvd::estimate(&counted).unwrap();
    let estimate = estimate.estimated_bytes - estimate.file_system_bytes;
    let asked = build_writes(project, &options)[1].1;
    let kept = bytes_in(cache);
    build(project, &options).unwrap();
    let titles = titles_in(&options.path);
    let written = bytes_in(cache) - kept;
    let again = build_writes(project, &options)[1].1;
    eprintln!(
        "{name}: estimate {estimate} of titles {titles}; asked {asked} of the cache's {written}, then {again}"
    );
    let mut wrong = Vec::new();
    // `as`: the sizes are far inside the range.
    if estimate < titles - titles / short_by || estimate as f64 > titles as f64 * MORE_BY {
        wrong.push(format!("{name}: estimate {estimate} of titles {titles}"));
    }
    let short = asked.saturating_add(NOTES) < written - written / SHORT_BY;
    if cached && (short || asked as f64 > written as f64 * 1.15) {
        wrong.push(format!("{name}: asked {asked} of the cache's {written}"));
    }
    if cached && again > 0 {
        wrong.push(format!("{name}: asked {again} once it is built"));
    }
    wrong
}

/// M6.1647: the black a DVD's build made was counted for nothing ("its pictures take next to nothing"), in the estimate
/// and in the room asked for of the cache, where the build writes it too: of a minute of sound alone, the estimate was
/// 1.71 MB of titles of 3.18 (PAL 3.51), and 12.96 of the cache's 14.33 were asked for (PAL, its sound there already,
/// none of its black's 1.58); of ten seconds of sound with 30 seconds of black kept after it, 0.41 of 1.39 (2.16 of
/// 3.08); of 10 seconds of video with 50 of sound after it, 11.84 of 13.04 (19.95 of 22.24: the black in the cache
/// twice, on its own and in the video joined); with ten seconds of sound and 30 of black kept after it, 10.54 of 11.25;
/// with 50 seconds of black kept after the clip, 10.62 of 11.82; with 50 between two clips, 18.08 of 19.25. An SD
/// Blu-ray's the same: 2.57 of 3.98 for a minute of sound alone, 11.73 of 12.68 with 50 seconds kept after a clip. And of a
/// DVD's 10-second title with a 6-second alternative in place of its second chapter, the alternative's sound was left
/// out: 11.74 MB of 11.87 on a disc of 12 MB. M6.1650: the room asked for of an SD Blu-ray's cache left out the video it
/// joins there, its black in it (of the clip with 50 seconds kept after it, 14.05 MB of 16.34).
#[test]
fn the_black_a_build_makes_is_counted() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let sd = ("720x480", "30000/1001");
    let main = noisy(&ffmpeg, "room_noise_sd_10.mp4", sd, 10);
    let other = noisy(&ffmpeg, "room_noise_sd_6.mp4", sd, 6);
    let (minute, ten) = (
        tone(&ffmpeg, "room_tone_60.m4a", 60),
        tone(&ffmpeg, "room_tone_10.m4a", 10),
    );
    let dir = TempDir::new("black-room").unwrap();
    let cache = dir.join("cache");
    std::fs::create_dir_all(&cache).unwrap();
    let (ntsc, pal) = (VideoStandard::Ntsc, VideoStandard::Pal);
    let mut wrong = Vec::new();
    let dvd = |standard| disc(DiscKind::Dvd, standard, 200_000_000);
    let bd = || disc(DiscKind::BluRay, ntsc, 200_000_000);
    let sound = |project, sound: &Path, kept| one_timeline(project, None, (Some(sound), kept), 0);
    for (name, project, cached) in [
        ("sound", sound(dvd(ntsc), &minute, 0), true),
        ("sound-pal", sound(dvd(pal), &minute, 0), true),
        ("sound-kept", sound(dvd(ntsc), &ten, 900), true),
        (
            "sound-after",
            one_timeline(dvd(ntsc), Some(&main), (Some(&minute), 0), 0),
            true,
        ),
        (
            "kept-after",
            one_timeline(dvd(ntsc), Some(&main), (Some(&ten), 900), 0),
            true,
        ),
        (
            "end-gap",
            one_timeline(dvd(ntsc), Some(&main), (None, 0), 1500),
            true,
        ),
        ("gap", apart(dvd(ntsc), (&main, &other), 1500), true),
        // (Not its cache: the sound of its two clips is there already, decoded by the cases before, and the room asked
        // for leaves out the sound joined of them when nothing is decoded again: docs/backlog.md.)
        (
            "parental",
            parental(disc(DiscKind::Dvd, ntsc, 12_000_000), (&main, &other)),
            false,
        ),
        ("bd-sound", sound(bd(), &minute, 0), true),
        (
            "bd-end-gap",
            one_timeline(bd(), Some(&main), (None, 0), 1500),
            true,
        ),
    ] {
        wrong.extend(check((&dir, &cache), name, &project, (cached, SHORT_BY)));
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// M6.1647: a build works its rates out of the project as it makes it, in which the black of a timeline of sound alone is
/// a clip, counted by its file; the estimate and the transcode status worked them out without it. Of a DVD of 9 MB with a
/// 10-second title and a minute of sound alone, the estimate said 5.58 Mbit/s for the title, the build converted it at
/// another rate, and once the disc was built the **DVD Transcode Status** still said that it was not transcoded. Now the
/// black is counted as much before it is made and once it is (as a DVD's packs take it: by its file, the rates were still
/// not the same), and the rates are the build's (4.42 Mbit/s).
#[test]
fn the_rates_of_a_disc_with_black_are_the_builds() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let main = noisy(
        &ffmpeg,
        "room_noise_sd_10.mp4",
        ("720x480", "30000/1001"),
        10,
    );
    let minute = tone(&ffmpeg, "room_tone_60.m4a", 60);
    let dir = TempDir::new("black-rates").unwrap();
    let mut project = one_timeline(
        disc(DiscKind::Dvd, VideoStandard::Ntsc, 9_000_000),
        None,
        (Some(&minute), 0),
        0,
    );
    let video = project.add_asset(&main).unwrap();
    let _ = project.add_timeline(video, None).unwrap();
    let cache = dir.join("cache");
    let options = BuildOptions {
        output: OutputKind::Folder,
        path: dir.join("disc"),
        cache: Some(cache.clone()),
        audio_language: None,
        project_cache: None,
    };
    let counted = disccraft_dvd::counted_on_the_disc(&project).unwrap().0;
    let rate = disccraft_dvd::estimate(&counted).unwrap().video_bitrate;
    assert!(rate > 0 && rate < 8_000_000, "{rate}");
    build(&project, &options).unwrap();
    let status = transcode_status(&project, Some(&cache));
    assert_eq!(
        status.get(&video),
        Some(&TranscodeStatus::Transcoded),
        "at {rate}"
    );
}

/// A Blu-ray in `video`, coded as `codec` says, that holds `bytes`.
fn hd_disc(video: BdVideo, codec: BdCodec, bytes: u64) -> Project {
    let mut project = disc(DiscKind::BluRay, VideoStandard::Ntsc, bytes);
    project.settings.bd_video = video;
    project.settings.bd_codec = codec;
    project
}

/// The black videos a DVD's build makes ([`disccraft_dvd::is_built_black`]) in `cache`, by their names.
fn dvd_black_in(cache: &Path) -> Vec<String> {
    let names = std::fs::read_dir(cache).unwrap().filter_map(Result::ok);
    let names = names.map(|entry| entry.file_name().to_string_lossy().into_owned());
    names.filter(|name| name.ends_with(".black.m2v")).collect()
}

/// M6.1650: the black of a Blu-ray in HD, which its build encodes in the title's coding (a picture of black takes a transport
/// packet or so: 0.69 MB a minute on the disc in 720p's H.264, 4.6 MB in 1080i's MPEG-2), was counted for nothing of a timeline of sound alone
/// and after a video, and in a gap as video at the title's rate; the video's own sound was counted over the black after
/// it, which it does not go on over; and the room asked for left the black out (or counted, of a timeline of sound alone,
/// a DVD's black video that the build made there and never read). Measured: of a minute of sound alone, the estimate was
/// 2.79 MB of a title of 3.07 in 720p's H.264 (5.65 in MPEG-2, 6.97 in 1080i's); of 50 seconds between two clips of 10 and
/// 6, 184.8 MB of 47.6 (and the room asked for 202 MB of the cache's 60); of 50 seconds of black kept after a clip of 10,
/// 35.5 of 34.1.
#[test]
fn the_black_of_a_blu_ray_in_hd_is_counted() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let hd = ("1280x720", "60000/1001");
    let main = noisy(&ffmpeg, "hidden_noise_hd_10.mp4", hd, 10);
    let other = noisy(&ffmpeg, "hidden_noise_hd_6.mp4", hd, 6);
    let (minute, ten) = (
        tone(&ffmpeg, "room_tone_60.m4a", 60),
        tone(&ffmpeg, "room_tone_10.m4a", 10),
    );
    let dir = TempDir::new("hd-black-room").unwrap();
    let mut wrong = Vec::new();
    let sound = |project, sound: &Path| one_timeline(project, None, (Some(sound), 0), 0);
    for (format, video, codec) in [
        ("720p", BdVideo::Hd720p59, BdCodec::Auto),
        ("720p-mpeg2", BdVideo::Hd720p59, BdCodec::Mpeg2),
        ("1080i", BdVideo::Hd1080i59, BdCodec::Auto),
    ] {
        let cache = dir.join(format!("cache-{format}"));
        std::fs::create_dir_all(&cache).unwrap();
        let disc = || hd_disc(video, codec, 200_000_000);
        let mut cases = vec![("sound", sound(disc(), &minute))];
        if format != "1080i" {
            cases.extend([
                ("gap", apart(disc(), (&main, &other), 1500)),
                (
                    "kept-after",
                    one_timeline(disc(), Some(&main), (Some(&ten), 900), 0),
                ),
            ]);
        }
        if format == "720p" {
            cases.extend([
                (
                    "sound-after",
                    one_timeline(disc(), Some(&main), (Some(&minute), 0), 0),
                ),
                (
                    "end-gap",
                    one_timeline(disc(), Some(&main), (None, 0), 1500),
                ),
            ]);
        }
        for (name, project) in cases {
            let name = format!("{format}-{name}");
            wrong.extend(check((&dir, &cache), &name, &project, (true, HD_SHORT_BY)));
        }
        // (A timeline of sound alone was given a DVD's black video there, which its build never read.)
        let made = dvd_black_in(&cache);
        if !made.is_empty() {
            wrong.push(format!("{format}: {made:?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// M6.1650: the build of a Blu-ray in HD worked its rates out of the project as it makes it, in which the black of a
/// timeline of sound alone is a clip: it was counted as that much video encoded at the title's rate, which the estimate
/// and the transcode status did not count. Of a 720p disc of 12 MB with a 10-second title and a minute of sound alone, which
/// the estimate fits, the build stopped: the titles too long for the disc (70 seconds at 1,074 kbit/s).
#[test]
fn the_rates_of_a_blu_ray_in_hd_with_black_are_the_builds() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let main = noisy(
        &ffmpeg,
        "hidden_noise_hd_10.mp4",
        ("1280x720", "60000/1001"),
        10,
    );
    let minute = tone(&ffmpeg, "room_tone_60.m4a", 60);
    let dir = TempDir::new("hd-black-rates").unwrap();
    let disc = hd_disc(BdVideo::Hd720p59, BdCodec::Auto, 12_000_000);
    let mut project = one_timeline(disc, None, (Some(&minute), 0), 0);
    let video = project.add_asset(&main).unwrap();
    let _ = project.add_timeline(video, None).unwrap();
    let cache = dir.join("cache");
    let options = BuildOptions {
        output: OutputKind::Folder,
        path: dir.join("disc"),
        cache: Some(cache.clone()),
        audio_language: None,
        project_cache: None,
    };
    let counted = disccraft_dvd::counted_on_the_disc(&project).unwrap().0;
    let budget = disccraft_dvd::hd_budget(&counted).unwrap().unwrap();
    assert!(budget.target_kbps < 12_000, "{budget:?}");
    build(&project, &options).unwrap();
    let status = transcode_status(&project, Some(&cache));
    assert_eq!(
        status.get(&video),
        Some(&TranscodeStatus::Transcoded),
        "at {}",
        budget.target_kbps
    );
}

/// M6.1655: the estimate of an SD Blu-ray counted the tables of an SD title's transport stream (142 kbit/s) for its HD
/// titles too, which are counted with their own: of a disc of 24 MB with a title of HD clips of 10 and 6 seconds and 13 seconds
/// of black, 0.52 MB more than it took, and the estimate said that the disc did not fit at the rate worked out to fit it. Of
/// the 10-second clip with 100 seconds of black kept after it, 41.57 MB of a title of 39.48.
#[test]
fn the_hd_title_of_an_sd_blu_ray_is_counted_once() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let main = noisy(
        &ffmpeg,
        "hidden_noise_hd_10.mp4",
        ("1280x720", "60000/1001"),
        10,
    );
    let dir = TempDir::new("hd-on-sd-room").unwrap();
    let cache = dir.join("cache");
    std::fs::create_dir_all(&cache).unwrap();
    let mut project = one_timeline(
        disc(DiscKind::BluRay, VideoStandard::Ntsc, 200_000_000),
        Some(&main),
        (None, 0),
        3000,
    );
    for asset in project.assets.values_mut() {
        asset.bluray_video = Some(BdVideo::Hd720p59);
    }
    let t = *project.timelines.keys().next().unwrap();
    assert!(disccraft_dvd::hd_on_sd(&project, &project.timelines[&t]));
    let wrong = check((&dir, &cache), "hd-on-sd", &project, (true, HD_SHORT_BY));
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// M6.1655: Transcode Now made what the build makes, but did not note what each title was made of, as the build does
/// (M6.1530, M6.1650): the room the next build asked for of its cache counted again the video joined of a DVD's (or an SD
/// Blu-ray's) title, its black in it, and the black of an HD Blu-ray's title, which the build then made nothing of (of a
/// DVD's 10-second title with 50 seconds of sound after it, 11.12 MB; of a minute of sound alone in 720p, 0.48 MB). And a
/// DVD's video in place of a parental chapter was left to the build, which converted it, and the transcode status said that
/// it was not transcoded until then.
#[test]
fn transcode_now_leaves_the_build_nothing_to_make() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let sd = ("720x480", "30000/1001");
    let main = noisy(&ffmpeg, "room_noise_sd_10.mp4", sd, 10);
    let other = noisy(&ffmpeg, "room_noise_sd_6.mp4", sd, 6);
    let hd = noisy(
        &ffmpeg,
        "hidden_noise_hd_10.mp4",
        ("1280x720", "60000/1001"),
        10,
    );
    let minute = tone(&ffmpeg, "room_tone_60.m4a", 60);
    let dir = TempDir::new("transcode-now-room").unwrap();
    let ntsc = VideoStandard::Ntsc;
    let dvd = || disc(DiscKind::Dvd, ntsc, 200_000_000);
    let hd720 = || hd_disc(BdVideo::Hd720p59, BdCodec::Auto, 200_000_000);
    let mut wrong = Vec::new();
    for (name, project) in [
        (
            "sound-after",
            one_timeline(dvd(), Some(&main), (Some(&minute), 0), 0),
        ),
        ("end-gap", one_timeline(dvd(), Some(&main), (None, 0), 1500)),
        (
            "parental",
            parental(disc(DiscKind::Dvd, ntsc, 12_000_000), (&main, &other)),
        ),
        (
            "bd-end-gap",
            one_timeline(
                disc(DiscKind::BluRay, ntsc, 200_000_000),
                Some(&main),
                (None, 0),
                1500,
            ),
        ),
        (
            "hd-sound",
            one_timeline(hd720(), None, (Some(&minute), 0), 0),
        ),
        (
            "hd-end-gap",
            one_timeline(hd720(), Some(&hd), (None, 0), 1500),
        ),
    ] {
        let cache = dir.join(format!("cache-{name}"));
        let options = BuildOptions {
            output: OutputKind::Folder,
            path: dir.join(name),
            cache: Some(cache.clone()),
            audio_language: None,
            project_cache: None,
        };
        disccraft_build::transcode_now(&project, &options, None, &mut |_, _| {}).unwrap();
        let status = transcode_status(&project, Some(&cache));
        let left = status
            .iter()
            .filter(|(_, status)| **status == TranscodeStatus::Untranscoded);
        let left: Vec<_> = left.map(|(asset, _)| *asset).collect();
        let asked = build_writes(&project, &options)[1].1;
        let kept = bytes_in(&cache);
        build(&project, &options).unwrap();
        let written = bytes_in(&cache) - kept;
        eprintln!("{name}: left {left:?}, asked {asked}, the build wrote {written}");
        if !left.is_empty() || asked > NOTES || written > NOTES {
            wrong.push(format!(
                "{name}: left {left:?}, asked {asked}, the build wrote {written}"
            ));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
