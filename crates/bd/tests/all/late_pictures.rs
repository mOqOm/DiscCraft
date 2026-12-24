//! M6.1381 (GitHub #68): H.264 whose pictures start more than a second after its sound goes on a Blu-ray as it is. Only
//! the frames before its first picture are encoded (that picture held, as a conversion shows it); its own pictures follow
//! them unchanged. Up to a second the first picture is held without encoding anything (M6.781); a file whose pictures start
//! more than a minute after its sound is converted as before. Needs ffmpeg with libx264; skipped without.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_bd::build_bdmv;
use disccraft_dvd::{BdMismatch, BdVideoFormat};
use disccraft_project::{BdVideo, DiscKind, Link, Project};
use disccraft_test_support::{TempDir, ffmpeg};
use disccraft_transcode::hd::{AccessUnit, read_h264_index};
use disccraft_vm::verify_streams;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The pictures of the recording.
const PICTURES: usize = 48;
/// How long after its sound the recording's pictures start, in seconds, and the frames of the title's 23.976 that is.
const LATE: f64 = 2.5;
const LATE_FRAMES: usize = 60;

/// Runs ffmpeg with `args`; whether it made what it was asked.
fn run(ffmpeg: &Path, args: &[&str]) -> bool {
    Command::new(ffmpeg)
        .args(["-v", "error", "-y"])
        .args(args)
        .status()
        .is_ok_and(|status| status.success())
}

/// 720p H.264 at 23.976 made for a Blu-ray (it says its buffer), and five seconds of Dolby Digital beside it in `dir`.
/// `None` when ffmpeg cannot make them.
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
            "sine=frequency=440:sample_rate=48000:duration=5",
            "-c:a",
            "ac3",
            "-b:a",
            "192k",
            &sound.to_string_lossy(),
        ],
    );
    (made && sounded).then_some((video, sound))
}

/// `video` `late` seconds after `sound`, in the file `name` of `dir`.
fn later(
    ffmpeg: &Path,
    dir: &TempDir,
    (video, sound): (&Path, &Path),
    late: f64,
    name: &str,
) -> PathBuf {
    let out = dir.join(name);
    let made = run(
        ffmpeg,
        &[
            "-itsoffset",
            &late.to_string(),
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
            &out.to_string_lossy(),
        ],
    );
    assert!(made, "{name}");
    out
}

/// A Blu-ray of 720p at 23.976 with `video` alone.
fn disc(video: &Path) -> Project {
    let mut p = Project::default();
    p.settings.kind = DiscKind::BluRay;
    p.settings.bd_video = BdVideo::Hd720p23;
    let v = p.add_asset(video).unwrap();
    let t = p.add_timeline(v, Some("Main".to_string())).unwrap();
    p.settings.first_play = Link::Timeline { id: t, chapter: 0 };
    p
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

/// The pictures that the build in `out` encoded: of each encode, its access units.
fn encodes(out: &Path) -> Vec<Vec<AccessUnit>> {
    std::fs::read_dir(out.join("disccraft-cache"))
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            name.starts_with("hd-") && name.ends_with(".idx")
        })
        .map(|path| read_h264_index(&path).unwrap())
        .collect()
}

/// The decode times of the video of the clip `clip`, in order.
fn decode_times(clip: &Path) -> Vec<i64> {
    let (_, index) = disccraft_transcode::ts_index::open(clip).unwrap();
    let video = index
        .streams
        .iter()
        .max_by_key(|stream| {
            stream
                .units
                .iter()
                .map(|unit| u64::from(unit.size))
                .sum::<u64>()
        })
        .unwrap();
    video
        .units
        .iter()
        .filter_map(|unit| unit.dts.or(unit.pts))
        .collect()
}

/// Builds the disc `p` in `out` and checks what a player takes of its title: every picture decodes, each one after the one
/// before it, and the disc's streams have no error. Gives how many pictures the build encoded, and the MD5 and the small
/// luma of each picture of the title.
fn built(
    ffmpeg: &Path,
    p: &Project,
    out: &Path,
    name: &str,
) -> (Vec<usize>, Vec<String>, Vec<Vec<u8>>) {
    let _ = build_bdmv(p, out).unwrap();
    let made: Vec<usize> = encodes(out).iter().map(Vec::len).collect();
    let clip = out.join("BDMV/STREAM/00001.m2ts");
    let times = decode_times(&clip);
    assert!(
        times.array_windows().all(|[before, after]| before < after),
        "{name}: {times:?}"
    );
    let report = verify_streams(out);
    let errors: Vec<String> = report
        .problems
        .iter()
        .filter(|problem| problem.severity.name() == "error")
        .map(|problem| format!("{}: {}", problem.object, problem.message))
        .collect();
    assert_eq!(errors, [""; 0], "{name}");
    (made, pictures(ffmpeg, &clip), small(ffmpeg, &clip))
}

/// That `shown` (the small luma of the frames before a recording's first picture) look like that picture, `first`, and not
/// like the one after it.
fn hold(shown: &[Vec<u8>], (first, second): (&[u8], &[u8]), name: &str) {
    for (at, picture) in shown.iter().enumerate() {
        let own = difference(picture, first);
        let next = difference(picture, second);
        assert!(
            own * 4.0 < next,
            "{name}: frame {at}: {own:.2} from the first picture, {next:.2} from the second"
        );
    }
}

#[test]
fn pictures_long_after_the_sound_have_only_the_frames_before_them_encoded() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("bd-late-pictures").unwrap();
    let Some((video, sound)) = sources(&ffmpeg, &dir) else {
        eprintln!("ffmpeg cannot make H.264 (no libx264?); skipping");
        return;
    };
    let whole = (small(&ffmpeg, &video), pictures(&ffmpeg, &video));
    assert_eq!(whole.1.len(), PICTURES);
    let first = (whole.0[0].as_slice(), whole.0[1].as_slice());
    let format = BdVideoFormat::of_video(BdVideo::Hd720p23).unwrap();
    for name in ["late.mp4", "late.mov", "late.mkv"] {
        let late = later(&ffmpeg, &dir, (&video, &sound), LATE, name);
        assert!(disccraft_dvd::h264_fits_bd(&late, format), "{name}");
        assert_eq!(disccraft_dvd::bd_mismatch(&late, format), None, "{name}");
        let out = dir.join(format!("{name}-disc"));
        // Its own pictures, every one, after the frames before them, which show the first of them.
        let (made, md5s, shown) = built(&ffmpeg, &disc(&late), &out, name);
        assert_eq!(made, [LATE_FRAMES], "{name}: the pictures encoded");
        assert_eq!(md5s.len(), LATE_FRAMES + PICTURES, "{name}");
        assert_eq!(md5s[LATE_FRAMES..], whole.1[..], "{name}");
        hold(&shown[..LATE_FRAMES], first, name);

        // The index of its pictures that the first build kept makes the same disc.
        let clip = out.join("BDMV/STREAM/00001.m2ts");
        let first_build = std::fs::read(&clip).unwrap();
        let _ = std::fs::remove_dir_all(out.join("BDMV"));
        let _ = build_bdmv(&disc(&late), &out).unwrap();
        assert!(std::fs::read(&clip).unwrap() == first_build, "{name}");
        let _ = std::fs::remove_dir_all(&out);
    }

    // Behind another clip, the frames before its pictures are encoded between the two.
    let late = dir.join("late.mp4");
    let mut p = disc(&video);
    let behind = p.add_asset(&late).unwrap();
    let timeline = *p.timelines.keys().next().unwrap();
    p.timeline_mut(timeline).unwrap().more_video.push(behind);
    let out = dir.join("behind-disc");
    let (made, md5s, shown) = built(&ffmpeg, &p, &out, "behind");
    assert_eq!(made, [LATE_FRAMES], "behind: the pictures encoded");
    assert_eq!(md5s.len(), PICTURES + LATE_FRAMES + PICTURES);
    assert_eq!(md5s[..PICTURES], whole.1[..]);
    assert_eq!(md5s[PICTURES + LATE_FRAMES..], whole.1[..]);
    hold(&shown[PICTURES..PICTURES + LATE_FRAMES], first, "behind");

    // A disc on which nothing is encoded refuses it, and says why.
    let mut p = disc(&late);
    p.settings.bd_source_video_only = true;
    let error = build_bdmv(&p, &dir.join("only-disc"))
        .unwrap_err()
        .to_string();
    let said = "shows its first picture 2.5 seconds after its sound, and Keep Source Video is on";
    assert!(error.contains(said), "{error}");

    // Pictures a minute after the sound are converted, as before.
    let long = dir.path().join("long-sound.ac3");
    let made = run(
        &ffmpeg,
        &[
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000:duration=64",
            "-c:a",
            "ac3",
            "-b:a",
            "96k",
            &long.to_string_lossy(),
        ],
    );
    assert!(made);
    let minute = later(&ffmpeg, &dir, (&video, &long), 61.0, "minute.mp4");
    assert_eq!(
        disccraft_dvd::bd_mismatch(&minute, format),
        Some(BdMismatch::Start)
    );
}
