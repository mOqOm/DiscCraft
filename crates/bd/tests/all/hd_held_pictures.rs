//! M6.1393: a QuickTime movie whose sound plays on after its pictures holds its last picture to the end of its sound, as
//! Encore CS6's clip of it does (docs/encore-behavior.md 9.103). Its H.264 that fits a Blu-ray goes on the disc as it is:
//! only the frames after its last picture are encoded (that picture held), its own pictures unchanged, and a clip behind it
//! starts where its sound ends; a disc that keeps the source video says why it cannot. Needs ffmpeg with libx264; skipped
//! without.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_bd::build_bdmv;
use disccraft_dvd::BdVideoFormat;
use disccraft_project::{AssetId, BdVideo, DiscKind, Link, Project};
use disccraft_test_support::{TempDir, ffmpeg};
use disccraft_transcode::hd::read_h264_index;
use disccraft_vm::verify_streams;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The pictures of the movie (2 s at 23.976).
const PICTURES: usize = 48;
/// How long its sound plays, in seconds (157 AC-3 frames of 1536 samples at 48 kHz), and the frames of the title's 23.976
/// that is: the clip is 151 frames of the timeline's 29.97 (5.0384 s, the nearest to its sound), 120.8 of 23.976.
const SOUND: f64 = 5.024;
const SOUND_FRAMES: usize = 121;

/// Runs ffmpeg with `args`; whether it made what it was asked.
fn run(ffmpeg: &Path, args: &[&str]) -> bool {
    Command::new(ffmpeg)
        .args(["-v", "error", "-y"])
        .args(args)
        .status()
        .is_ok_and(|status| status.success())
}

/// 720p H.264 at 23.976 made for a Blu-ray (it says its buffer) in `dir`, alone in an MP4 and with [`SOUND`] seconds of
/// Dolby Digital in a QuickTime movie. `None` when ffmpeg cannot make them.
fn sources(ffmpeg: &Path, dir: &TempDir) -> Option<(PathBuf, PathBuf)> {
    let video = dir.join("pictures.mp4");
    let made = run(
        ffmpeg,
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=1280x720:rate=24000/1001,format=yuv420p",
            "-frames:v",
            &PICTURES.to_string(),
            "-c:v",
            "libx264",
            "-threads",
            "1",
            "-preset",
            "veryfast",
            "-level",
            "4.1",
            "-x264opts",
            "bluray-compat=1:aud=1:keyint=24:bframes=2:force-cfr=1:nal-hrd=vbr",
            "-b:v",
            "8M",
            "-maxrate",
            "16M",
            "-bufsize",
            "8M",
            "-aspect",
            "16:9",
            &video.to_string_lossy(),
        ],
    );
    let sound = dir.join("sound.ac3");
    let sounded = run(
        ffmpeg,
        &[
            "-f",
            "lavfi",
            "-i",
            &format!("sine=frequency=440:sample_rate=48000:duration={SOUND}"),
            "-c:a",
            "ac3",
            "-b:a",
            "192k",
            &sound.to_string_lossy(),
        ],
    );
    if !(made && sounded) {
        return None;
    }
    let movie = dir.join("longer.mov");
    let joined = run(
        ffmpeg,
        &[
            "-i",
            &video.to_string_lossy(),
            "-i",
            &sound.to_string_lossy(),
            "-map",
            "0:v:0",
            "-map",
            "1:a:0",
            "-c",
            "copy",
            &movie.to_string_lossy(),
        ],
    );
    joined.then_some((video, movie))
}

/// A Blu-ray of 720p at 23.976 with `movie` alone, imported in this version (its sound read for the mark, M6.1380).
fn disc(movie: &Path) -> (Project, AssetId) {
    let mut p = Project::default();
    p.settings.kind = DiscKind::BluRay;
    p.settings.bd_video = BdVideo::Hd720p23;
    let v = p.add_asset(movie).unwrap();
    p.assets.get_mut(&v).unwrap().sound_past_pictures = true;
    let t = p.add_timeline(v, Some("Main".to_string())).unwrap();
    p.settings.first_play = Link::Timeline { id: t, chapter: 0 };
    (p, v)
}

/// What ffmpeg decodes of `file`'s video with the arguments `args`; a decoding error fails the test.
fn decoded(ffmpeg: &Path, file: &Path, args: &[&str]) -> Vec<u8> {
    let output = Command::new(ffmpeg)
        .args(["-v", "error", "-err_detect", "explode", "-i"])
        .arg(file)
        .args(["-map", "0:v:0", "-fps_mode", "passthrough"])
        .args(args)
        .arg("-")
        .output()
        .unwrap();
    assert!(
        output.status.success() && output.stderr.is_empty(),
        "{file:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

/// The MD5 of each decoded picture of `file`'s video.
fn pictures(ffmpeg: &Path, file: &Path) -> Vec<String> {
    String::from_utf8_lossy(&decoded(ffmpeg, file, &["-f", "framemd5"]))
        .lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| line.rsplit(',').next().map(|hash| hash.trim().to_string()))
        .collect()
}

/// The luma of each decoded picture of `file`'s video, 160 x 90.
fn small(ffmpeg: &Path, file: &Path) -> Vec<Vec<u8>> {
    let filter = ["-vf", "scale=160:90,format=yuv420p", "-f", "rawvideo"];
    decoded(ffmpeg, file, &filter)
        .as_chunks::<{ 160 * 90 * 3 / 2 }>()
        .0
        .iter()
        .map(|picture| picture[..160 * 90].to_vec())
        .collect()
}

/// The mean difference of two pictures' samples.
fn difference(one: &[u8], other: &[u8]) -> f64 {
    let sum: u64 = one
        .iter()
        .zip(other)
        .map(|(a, b)| u64::from(a.abs_diff(*b)))
        .sum();
    sum as f64 / one.len() as f64
}

/// How many pictures each encode of the build in `out` made.
fn encodes(out: &Path) -> Vec<usize> {
    std::fs::read_dir(out.join("disccraft-cache"))
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            name.starts_with("hd-") && name.ends_with(".idx")
        })
        .map(|path| read_h264_index(&path).unwrap().len())
        .collect()
}

/// Builds the disc `p` in `out`, whose streams have no error: how many pictures the build encoded, and the MD5 and the small
/// luma of each picture of its title.
fn built(
    ffmpeg: &Path,
    p: &Project,
    out: &Path,
    name: &str,
) -> (Vec<usize>, Vec<String>, Vec<Vec<u8>>) {
    let _ = build_bdmv(p, out).unwrap();
    let report = verify_streams(out);
    let errors: Vec<String> = report
        .problems
        .iter()
        .filter(|problem| problem.severity.name() == "error")
        .map(|problem| format!("{}: {}", problem.object, problem.message))
        .collect();
    assert_eq!(errors, [""; 0], "{name}");
    let clip = out.join("BDMV/STREAM/00001.m2ts");
    (encodes(out), pictures(ffmpeg, &clip), small(ffmpeg, &clip))
}

/// That `shown` look like the movie's last picture, `last`, and not like the one before it.
fn hold(shown: &[Vec<u8>], (last, before): (&[u8], &[u8]), name: &str) {
    for (at, picture) in shown.iter().enumerate() {
        let own = difference(picture, last);
        let other = difference(picture, before);
        assert!(
            own * 4.0 < other,
            "{name}: frame {at}: {own:.2} from the last picture, {other:.2} from the one before"
        );
    }
}

#[test]
fn a_movie_whose_sound_plays_on_holds_its_last_picture_and_goes_on_as_it_is() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("bd-held-pictures").unwrap();
    let Some((video, movie)) = sources(&ffmpeg, &dir) else {
        eprintln!("ffmpeg cannot make H.264 (no libx264?); skipping");
        return;
    };
    let whole = (small(&ffmpeg, &video), pictures(&ffmpeg, &video));
    assert_eq!(whole.1.len(), PICTURES);
    let ends = (
        whole.0[PICTURES - 1].as_slice(),
        whole.0[PICTURES - 2].as_slice(),
    );
    let format = BdVideoFormat::of_video(BdVideo::Hd720p23).unwrap();
    assert!(disccraft_dvd::h264_fits_bd(&movie, format));
    let (p, asset) = disc(&movie);
    let held = disccraft_dvd::held_seconds(&p, asset).unwrap();
    assert!((held - SOUND).abs() < 0.05, "{held} s");

    // Its own pictures, every one, and after them the last one up to the end of its sound: only those are encoded.
    let out = dir.join("alone-disc");
    let (made, md5s, shown) = built(&ffmpeg, &p, &out, "alone");
    assert_eq!(
        made,
        [SOUND_FRAMES - PICTURES],
        "alone: the pictures encoded"
    );
    assert_eq!(md5s.len(), SOUND_FRAMES, "alone");
    assert_eq!(md5s[..PICTURES], whole.1[..], "alone");
    hold(&shown[PICTURES..], ends, "alone");

    // A clip behind it starts where its sound ends.
    let (mut p, _) = disc(&movie);
    let behind = p.add_asset(&video).unwrap();
    let timeline = *p.timelines.keys().next().unwrap();
    p.timeline_mut(timeline).unwrap().more_video.push(behind);
    let out = dir.join("behind-disc");
    let (made, md5s, shown) = built(&ffmpeg, &p, &out, "behind");
    assert_eq!(
        made,
        [SOUND_FRAMES - PICTURES],
        "behind: the pictures encoded"
    );
    assert_eq!(md5s.len(), SOUND_FRAMES + PICTURES, "behind");
    assert_eq!(md5s[..PICTURES], whole.1[..], "behind");
    assert_eq!(md5s[SOUND_FRAMES..], whole.1[..], "behind");
    hold(&shown[PICTURES..SOUND_FRAMES], ends, "behind");

    // A disc on which nothing is encoded refuses it, and says why.
    let (mut p, _) = disc(&movie);
    p.settings.bd_source_video_only = true;
    let error = build_bdmv(&p, &dir.join("only-disc"))
        .unwrap_err()
        .to_string();
    let said = "holds its last picture 3.0 seconds after it, to the end of its sound, and Keep Source Video is on";
    assert!(error.contains(said), "{error}");

    // A movie of a project from before (not marked) ends with its pictures, as it did.
    let (mut p, asset) = disc(&movie);
    p.assets.get_mut(&asset).unwrap().sound_past_pictures = false;
    assert_eq!(disccraft_dvd::held_seconds(&p, asset), None);
}
