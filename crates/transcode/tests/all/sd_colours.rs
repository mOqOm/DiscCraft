//! M6.1215: an HD film (BT.709) made a standard-definition Blu-ray's H.264 (720 x 480 or 720 x 576, interlaced) is in
//! BT.601, as Encore's and Adobe's encoders make SD, and its VUI says so: 480 lines SMPTE 170M (primaries, transfer and
//! matrix 6), 576 lines BT.470 System B, G (primaries and matrix 5, transfer 6); M6.1226: with the video format, NTSC and
//! PAL. An HD stream stays BT.709. The film is
//! 75 % colour bars in ProRes, tagged BT.709; ffmpeg makes and decodes it, ffprobe reads the tags (the oracles; skipped
//! without them).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use disccraft_test_support::{TempDir, ffmpeg, ffprobe};
use disccraft_transcode::hd::{HdCodec, HdOptions, transcode_h264};
use disccraft_transcode::{RateMode, Rendering};
use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

/// 75 % colour bars: white, yellow, cyan, green, magenta, red, blue, black.
const BARS: [&str; 8] = [
    "0xBFBFBF", "0xBFBF00", "0x00BFBF", "0x00BF00", "0xBF00BF", "0xBF0000", "0x0000BF", "0x000000",
];

/// The bars' RGB (0 to 255).
const RGB: [[u8; 3]; 8] = [
    [191, 191, 191],
    [191, 191, 0],
    [0, 191, 191],
    [0, 191, 0],
    [191, 0, 191],
    [191, 0, 0],
    [0, 0, 191],
    [0, 0, 0],
];

/// The Y'CbCr at 16-235 of an RGB pixel by the matrix whose luma takes `kr` of red and `kb` of blue.
fn standard([r, g, b]: [u8; 3], (kr, kb): (f64, f64)) -> [f64; 3] {
    let [r, g, b] = [r, g, b].map(|value| f64::from(value) / 255.0);
    let luma = kr * r + (1.0 - kr - kb) * g + kb * b;
    [
        16.0 + 219.0 * luma,
        128.0 + 224.0 * (b - luma) / (2.0 * (1.0 - kb)),
        128.0 + 224.0 * (r - luma) / (2.0 * (1.0 - kr)),
    ]
}

const BT601: (f64, f64) = (0.299, 0.114);
const BT709: (f64, f64) = (0.2126, 0.0722);

/// Half a second of 1920 x 1080 bars at `rate`, BT.709 at 16-235 and tagged so, in ProRes 422 HQ.
fn film(ffmpeg: &Path, video: &Path, rate: &str) {
    let sources: String = BARS
        .iter()
        .enumerate()
        .map(|(index, colour)| {
            format!("color=c={colour}:s=240x1080:r={rate},format=rgb24[c{index}];")
        })
        .collect();
    let inputs: String = (0..BARS.len()).map(|index| format!("[c{index}]")).collect();
    let graph = format!(
        "{sources}{inputs}hstack=inputs=8,scale=out_color_matrix=bt709:out_range=tv,format=yuv422p10le"
    );
    let made = Command::new(ffmpeg)
        .args([
            "-v", "error", "-y", "-f", "lavfi", "-i", &graph, "-t", "0.5",
        ])
        .args(["-c:v", "prores_ks", "-profile:v", "3"])
        .args(["-colorspace", "bt709", "-color_primaries", "bt709"])
        .args(["-color_trc", "bt709", "-color_range", "tv"])
        .arg(video)
        .status()
        .unwrap();
    assert!(made.success());
}

/// The options of an interlaced H.264 stream of `size` at `rate` frames a second (16:9).
fn options((width, height): (u32, u32), rate: (u32, u32)) -> HdOptions {
    HdOptions {
        width,
        height,
        fps_num: rate.0,
        fps_den: rate.1,
        target_kbps: 15_000,
        max_kbps: 20_000,
        codec: HdCodec::H264,
        quality: 5,
        rendering: Rendering::default(),
        mode: RateMode::Vbr,
        interlaced: true,
        wide: true,
        preset: Default::default(),
    }
}

/// The mean Y', Cb and Cr of the middle of each bar of picture 6 of the stream `es` (`width` x `height`), its middle
/// lines.
fn bars(ffmpeg: &Path, es: &Path, (width, height): (usize, usize)) -> Vec<[f64; 3]> {
    let decoded = Command::new(ffmpeg)
        .args(["-v", "error", "-f", "h264", "-i"])
        .arg(es)
        .args(["-vf", r"select=eq(n\,6)", "-frames:v", "1"])
        .args(["-f", "rawvideo", "-pix_fmt", "yuv420p", "-"])
        .output()
        .unwrap();
    let picture = decoded.stdout;
    assert_eq!(
        picture.len(),
        width * height * 3 / 2,
        "{}",
        String::from_utf8_lossy(&decoded.stderr)
    );
    let mean = |start: usize, (across, down): (usize, usize), columns: std::ops::Range<usize>| {
        let samples: Vec<f64> = (down / 4..down * 3 / 4)
            .flat_map(|row| {
                picture[start + row * across + columns.start..start + row * across + columns.end]
                    .to_vec()
            })
            .map(f64::from)
            .collect();
        samples.iter().sum::<f64>() / samples.len() as f64
    };
    let bar = width / 8;
    let chroma = (width / 2, height / 2);
    (0..8)
        .map(|index| {
            let (left, right) = (bar * index + bar / 4, bar * index + bar * 3 / 4);
            [
                mean(0, (width, height), left..right),
                mean(width * height, chroma, left / 2..right / 2),
                mean(width * height * 5 / 4, chroma, left / 2..right / 2),
            ]
        })
        .collect()
}

/// What ffprobe says of the colours of the stream `es`.
fn tags(ffprobe: &Path, es: &Path) -> BTreeMap<String, String> {
    let probed = Command::new(ffprobe)
        .args(["-v", "error", "-f", "h264", "-select_streams", "v:0"])
        .args([
            "-show_entries",
            "stream=color_range,color_space,color_transfer,color_primaries",
        ])
        .args(["-of", "default=noprint_wrappers=1"])
        .arg(es)
        .output()
        .unwrap();
    String::from_utf8_lossy(&probed.stdout)
        .lines()
        .filter_map(|line| line.split_once('='))
        .map(|(key, value)| (key.to_string(), value.trim().to_string()))
        .collect()
}

#[test]
fn an_sd_blu_rays_h264_is_bt601_and_says_so() {
    let (Some(ffmpeg), Some(ffprobe)) = (ffmpeg(), ffprobe()) else {
        eprintln!("ffmpeg / ffprobe not found; skipping");
        return;
    };
    let dir = TempDir::new("sd-colours").unwrap();
    let ntsc = dir.join("ntsc.mov");
    film(&ffmpeg, &ntsc, "30000/1001");
    let pal = dir.join("pal.mov");
    film(&ffmpeg, &pal, "25");
    for (name, source, size, rate, weights, wanted) in [
        (
            "480i",
            &ntsc,
            (720, 480),
            (30_000, 1001),
            BT601,
            ["smpte170m", "smpte170m", "smpte170m"],
        ),
        (
            "576i",
            &pal,
            (720, 576),
            (25, 1),
            BT601,
            ["bt470bg", "smpte170m", "bt470bg"],
        ),
        (
            "1080i",
            &ntsc,
            (1920, 1080),
            (30_000, 1001),
            BT709,
            ["bt709", "bt709", "bt709"],
        ),
    ] {
        let es = dir.join(format!("{name}.h264"));
        transcode_h264(
            source,
            &es,
            &es.with_extension("idx"),
            &options(size, rate),
            &mut |_| {},
        )
        .unwrap();
        let measured = bars(&ffmpeg, &es, (size.0 as usize, size.1 as usize));
        for (index, sample) in measured.iter().enumerate() {
            let expected = standard(RGB[index], weights);
            for (plane, (ours, wanted)) in sample.iter().zip(expected).enumerate() {
                assert!(
                    (ours - wanted).abs() <= 2.0,
                    "{name}: bar {index}, plane {plane}: {ours:.2} for {wanted:.2} ({measured:.1?})"
                );
            }
        }
        let found = tags(&ffprobe, &es);
        let [primaries, transfer, space] = wanted;
        let said = |key: &str| found.get(key).map_or("", String::as_str);
        assert_eq!(
            [
                said("color_primaries"),
                said("color_transfer"),
                said("color_space"),
                said("color_range"),
            ],
            [primaries, transfer, space, "tv"],
            "{name}: {found:?}"
        );
        let sps = disccraft_transcode::h264_sps::first_in_annex_b(&std::fs::read(&es).unwrap())
            .expect("an SPS");
        // M6.1226: and the video format, NTSC or PAL, as NVENC says it; HD's is unspecified (5), as before.
        let format = match size.1 {
            480 => 2,
            576 => 1,
            _ => 5,
        };
        assert_eq!(sps.video_format, Some(format), "{name}");
    }
}
