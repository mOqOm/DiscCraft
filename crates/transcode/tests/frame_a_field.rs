//! M6.785: progressive footage of about twice a disc's frames (59.94p, 50p) gives each field of an interlaced disc a
//! frame of its own: made whole frames, every second one of them was left out. A white bar moves 24 pixels a frame
//! through 1280 x 720 at 59.94 frames a second (coded by DiscCraft's own MPEG-2 encoder, so the test needs no other
//! tool). On an NTSC DVD and on a 1080i Blu-ray, in MPEG-2 and in H.264, the top field of frame `n` shows the bar of
//! source frame `2 n` and the bottom one that of frame `2 n + 1`, each bar alone; on a PAL DVD the fields, 50 a second,
//! show the frames shown at their times. Footage of 23.976 frames a second goes on as whole frames, both fields of one,
//! and so does the fast footage made film. The Project Preview's pictures (`FrameReader::disc_field`) are the same
//! frames. The H.264 is decoded with ffmpeg (that part skipped without it).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::path::{Path, PathBuf};

use disccraft_test_support::{TempDir, ffmpeg};
use disccraft_transcode::hd::{H264Frames, HdCodec, HdOptions, transcode_h264};
use disccraft_transcode::{
    FrameReader, RateMode, Rendering, Standard, TranscodeOptions, has_a_frame_a_field, kept_fields,
    transcode,
};

const WIDTH: usize = 1280;
const HEIGHT: usize = 720;
const FRAMES: usize = 48;
const NTSC: (u32, u32) = (30_000, 1001);
const PAL: (u32, u32) = (25, 1);

/// Where the bar of source frame `index` starts.
fn bar(index: usize) -> usize {
    40 + index * 24
}

/// The footage at `rate` frames a second, in `dir`.
fn footage(dir: &Path, rate: (u32, u32)) -> PathBuf {
    let options = hd(HdCodec::Mpeg2, (1280, 720), rate, false);
    let mut stream = H264Frames::new(&options).unwrap();
    for index in 0..FRAMES {
        let mut rgb = vec![16_u8; WIDTH * HEIGHT * 3];
        for row in rgb.as_chunks_mut::<{ WIDTH * 3 }>().0 {
            row[bar(index) * 3..(bar(index) + 16) * 3].fill(235);
        }
        stream.push_rgb(&rgb).unwrap();
    }
    let path = dir.join(format!("footage-{}.m2v", rate.0));
    std::fs::write(&path, stream.finish().unwrap().0).unwrap();
    path
}

fn hd(
    codec: HdCodec,
    (width, height): (u32, u32),
    (fps_num, fps_den): (u32, u32),
    interlaced: bool,
) -> HdOptions {
    HdOptions {
        width,
        height,
        fps_num,
        fps_den,
        target_kbps: 20_000,
        max_kbps: 25_000,
        codec,
        quality: 3,
        rendering: Rendering::default(),
        mode: RateMode::Vbr,
        interlaced,
        wide: false,
    }
}

fn dvd(standard: Standard, film: bool, rendering: Rendering) -> TranscodeOptions {
    TranscodeOptions {
        standard,
        video_bitrate: 7_000_000,
        max_bitrate: 8_000_000,
        wide: true,
        gop_starts: Vec::new(),
        mode: RateMode::Vbr,
        film,
        quality: 3,
        rendering,
        scan_file: None,
    }
}

/// The left edge of the bright columns in the middle of a 1280 x 720 RGB24 picture and how many there are.
fn bright(rgb: &[u8]) -> (usize, usize) {
    let columns: Vec<usize> = (0..WIDTH)
        .filter(|x| (340..380).all(|y| rgb[(y * WIDTH + x) * 3] > 125))
        .collect();
    (
        columns.first().copied().unwrap_or(usize::MAX),
        columns.len(),
    )
}

/// The bars of the fields of `video`'s frames 2, 7, 12 and 17, `rate` a second: the top one's and the bottom one's.
fn fields(video: &Path, rate: (u32, u32)) -> Vec<(usize, [(usize, usize); 2])> {
    let reader = FrameReader::open(video).unwrap();
    [2, 7, 12, 17]
        .map(|frame| {
            let seconds = (frame as f64 + 0.5) * f64::from(rate.1) / f64::from(rate.0);
            let bars = [true, false].map(|top| {
                let (_, _, rgb) = reader.field_sized(seconds, 1280, 720, top).unwrap();
                bright(&rgb)
            });
            (frame, bars)
        })
        .to_vec()
}

/// Every field of `found` shows one bar, that of the source frame `shown` gives for (frame, bottom field).
fn each_shows(
    name: &str,
    found: &[(usize, [(usize, usize); 2])],
    shown: impl Fn(usize, bool) -> usize,
) {
    for (frame, bars) in found {
        for (bottom, (left, width)) in [false, true].into_iter().zip(bars) {
            let source = shown(*frame, bottom);
            assert!(
                left.abs_diff(bar(source)) <= 3 && (12..=20).contains(width),
                "{name}, frame {frame}, bottom field {bottom}: a bar at {left}, {width} wide; source frame \
                 {source}'s is at {}",
                bar(source)
            );
        }
    }
}

#[test]
fn each_field_of_a_dvd_shows_a_frame_of_its_own() {
    let dir = TempDir::new("frame-a-field-dvd").unwrap();
    let fast = footage(dir.path(), (60_000, 1001));
    assert!(has_a_frame_a_field(&fast, NTSC) && has_a_frame_a_field(&fast, PAL));
    assert_eq!(kept_fields(&fast, NTSC), Some(true));
    let make = |name: &str, input: &Path, options: &TranscodeOptions| {
        let video = dir.path().join(format!("{name}.m2v"));
        let sound = dir.path().join(format!("{name}.wav"));
        transcode(input, &video, &sound, options, &mut |_| {}).unwrap();
        video
    };
    // Plain, and with both of Encore's rendering checkboxes (two frames mixed only where a field falls between two).
    let every = Rendering {
        max_quality: true,
        frame_blend: true,
    };
    for (name, rendering) in [("plain", Rendering::default()), ("every", every)] {
        let video = make(name, &fast, &dvd(Standard::Ntsc, false, rendering));
        each_shows(name, &fields(&video, NTSC), |frame, bottom| {
            2 * frame + usize::from(bottom)
        });
    }
    // PAL: field k is at k/50 s, and the source's frame there is k * 59.94 / 50, rounded down.
    let pal = make(
        "pal",
        &fast,
        &dvd(Standard::Pal, false, Rendering::default()),
    );
    each_shows("pal", &fields(&pal, PAL), |frame, bottom| {
        (2 * frame + usize::from(bottom)) * 60_000 / 50 / 1001
    });

    // Film: whole frames, 23.976 a second, every fifth of the footage's two fifths.
    let film = make(
        "film",
        &fast,
        &dvd(Standard::Ntsc, true, Rendering::default()),
    );
    let reader = FrameReader::open(&film).unwrap();
    for picture in [2_usize, 7, 12] {
        let seconds = (picture as f64 + 0.5) * 1001.0 / 24_000.0;
        let bars = [true, false].map(|top| {
            let (_, _, rgb) = reader.field_sized(seconds, 1280, 720, top).unwrap();
            bright(&rgb)
        });
        each_shows("film", &[(picture, bars)], |picture, _| picture * 5 / 2);
    }

    // Slower footage: whole frames.
    let slow = footage(dir.path(), (24_000, 1001));
    assert!(!has_a_frame_a_field(&slow, NTSC) && !has_a_frame_a_field(&slow, PAL));
    assert_eq!(kept_fields(&slow, NTSC), None);
    let video = make(
        "slow",
        &slow,
        &dvd(Standard::Ntsc, false, Rendering::default()),
    );
    each_shows("slow", &fields(&video, NTSC), |frame, _| frame * 4 / 5);
}

#[test]
fn each_field_of_a_blu_ray_shows_a_frame_of_its_own() {
    let dir = TempDir::new("frame-a-field-bd").unwrap();
    let fast = footage(dir.path(), (60_000, 1001));
    let make = |name: &str, codec: HdCodec| {
        let video = dir.path().join(name);
        let index = dir.path().join(format!("{name}.idx"));
        let options = hd(codec, (1920, 1080), NTSC, codec == HdCodec::H264);
        transcode_h264(&fast, &video, &index, &options, &mut |_| {}).unwrap();
        video
    };
    let own = |frame: usize, bottom: bool| 2 * frame + usize::from(bottom);
    let mpeg2 = make("bd.m2v", HdCodec::Mpeg2);
    each_shows("bd.m2v", &fields(&mpeg2, NTSC), own);

    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping the H.264");
        return;
    };
    let h264 = make("bd.h264", HdCodec::H264);
    let decoded = std::process::Command::new(ffmpeg)
        .args(["-v", "error", "-f", "h264", "-i"])
        .arg(&h264)
        .args(["-vf", r"select=eq(n\,7)+eq(n\,17)", "-frames:v", "2"])
        .args(["-fps_mode", "passthrough", "-f", "rawvideo"])
        .args(["-pix_fmt", "gray", "-"])
        .output()
        .unwrap();
    assert_eq!(
        decoded.stdout.len(),
        2 * 1920 * 1080,
        "{}",
        String::from_utf8_lossy(&decoded.stderr)
    );
    for (frame, luma) in [7, 17].into_iter().zip(decoded.stdout.chunks(1920 * 1080)) {
        // Rows 540 (the top field's) and 541, at 1280 wide.
        let bars = [540, 541].map(|row| {
            let line = &luma[row * 1920..(row + 1) * 1920];
            let columns: Vec<usize> = (0..1920).filter(|x| line[*x] > 125).collect();
            let first = columns.first().copied().unwrap_or(usize::MAX / 4);
            (first * 2 / 3, columns.len() * 2 / 3)
        });
        each_shows("bd.h264", &[(frame, bars)], own);
    }
}

#[test]
fn the_preview_shows_every_frame() {
    let dir = TempDir::new("frame-a-field-preview").unwrap();
    let fast = footage(dir.path(), (60_000, 1001));
    let reader = FrameReader::open(&fast).unwrap();
    let fps = f64::from(NTSC.0) / f64::from(NTSC.1);
    for index in [0_usize, 1, 2, 9, 20, 33] {
        let at = i64::try_from(index).unwrap();
        let (_, _, rgb) = reader.disc_field(at, (fps, true), (1280, 720)).unwrap();
        let (left, width) = bright(&rgb);
        assert!(
            left.abs_diff(bar(index)) <= 2 && (14..=18).contains(&width),
            "picture {index}: a bar at {left}, {width} wide, not at {}",
            bar(index)
        );
    }
}
