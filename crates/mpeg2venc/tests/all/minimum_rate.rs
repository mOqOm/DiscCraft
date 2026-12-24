//! M6.1328: VBR's minimum bit rate (Encore's Minimum Bitrate of a preset). A still (the same detailed picture for a
//! second and a half) and then a hard scene (fresh noise every picture): without a minimum, one pass and a second pass
//! give the still next to nothing and the hard scene the rest; with one, every half second of the still takes about the
//! minimum (zero bytes before the next start code fill it up), the hard scene what is left, and the sequence still ends
//! on its target and decodes without an error.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use craft_video::mpeg2::{Decoder, Picture};
use disccraft_mpeg2venc::encoder::{
    CodedPicture, Encoder, EncoderConfig, GopStart, PictureStats, Scan,
};
use disccraft_mpeg2venc::{Frame420, Standard};

const WIDTH: usize = 720;
const HEIGHT: usize = 480;
/// The still's frames; the hard scene's are as many.
const STILL: usize = 45;
const TOTAL: usize = 90;
/// Frames of a GOP, and of a window the rate is measured over.
const GOP: usize = 15;
const BITRATE: u32 = 4_000_000;
const STILL_NOISE: i32 = 2;

/// A gradient under noise of ±`amplitude`, drawn anew for each `seed`.
fn picture(seed: u32, amplitude: i32) -> Frame420 {
    let mut y = vec![0u8; WIDTH * HEIGHT];
    let mut state = 0x3579_bdf1u32 ^ seed.wrapping_mul(0x9E37_79B9);
    for row in 0..HEIGHT {
        for col in 0..WIDTH {
            let base = 60 + (col * 100 / WIDTH) as i32 + (row * 40 / HEIGHT) as i32;
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = (state >> 24) as i32 % (2 * amplitude + 1) - amplitude;
            y[row * WIDTH + col] = (base + noise).clamp(16, 235) as u8;
        }
    }
    let chroma = (WIDTH / 2) * (HEIGHT / 2);
    Frame420 {
        width: WIDTH as u16,
        height: HEIGHT as u16,
        y,
        cb: vec![120; chroma],
        cr: vec![136; chroma],
    }
}

/// The still (one picture again and again), then fresh noise every picture.
fn frames() -> Vec<Frame420> {
    (0..TOTAL)
        .map(|t| {
            if t < STILL {
                picture(0, STILL_NOISE)
            } else {
                picture(t as u32, 14)
            }
        })
        .collect()
}

fn gop_start(at: usize) -> GopStart {
    match at {
        0 => GopStart::Closed,
        _ if at.is_multiple_of(GOP) => GopStart::Open,
        _ => GopStart::Continue,
    }
}

/// An encoder of the sequence as a transcode sets one up: two B pictures, the look-ahead, the frame count.
fn encoder(minimum: u32) -> Encoder {
    let mut encoder = Encoder::new(EncoderConfig {
        standard: Standard::Ntsc,
        gop_size: GOP as u16,
        bitrate: BITRATE,
        max_bitrate: 9_800_000,
        wide: false,
        format: Default::default(),
        pulldown: false,
    })
    .unwrap();
    encoder.set_b_frames(2);
    encoder.set_open_gops(true);
    encoder.set_look_ahead(true);
    encoder.set_frame_count(TOTAL as u64);
    encoder.set_min_bitrate(minimum);
    encoder
}

/// Codes `frames` with `encoder`: the pictures in coding order.
fn code(encoder: &mut Encoder, frames: &[Frame420]) -> Vec<CodedPicture> {
    let mut pictures = Vec::new();
    for (at, frame) in frames.iter().enumerate() {
        pictures.extend(encoder.push(frame, gop_start(at)).unwrap());
    }
    pictures.extend(encoder.flush().unwrap());
    pictures
}

/// One-pass VBR after a scan of the frames (as a transcode codes a DVD's).
fn one_pass(minimum: u32) -> Vec<CodedPicture> {
    let frames = frames();
    let mut scan = Scan::new();
    scan.set_open_gops(true);
    for (at, frame) in frames.iter().enumerate() {
        scan.push(frame, gop_start(at));
    }
    let mut encoder = encoder(minimum);
    encoder.set_scan(scan);
    code(&mut encoder, &frames)
}

/// Two-pass VBR: a first pass measures, the second codes by its plan.
fn two_pass(minimum: u32) -> Vec<CodedPicture> {
    let frames = frames();
    let mut first = encoder(minimum);
    first.set_first_pass();
    let measured: Vec<PictureStats> = code(&mut first, &frames)
        .into_iter()
        .map(|picture| picture.stats)
        .collect();
    let mut second = encoder(minimum);
    second.plan_second_pass(&measured);
    code(&mut second, &frames)
}

/// Each GOP's rate (in display order) as a share of the target.
fn rates(pictures: &[CodedPicture]) -> Vec<f64> {
    let gop_bits = f64::from(BITRATE) * 1001.0 / 30000.0 * GOP as f64;
    (0..TOTAL / GOP)
        .map(|gop| {
            pictures
                .iter()
                .filter(|picture| picture.display as usize / GOP == gop)
                .map(|picture| picture.stats.bits as f64)
                .sum::<f64>()
                / gop_bits
        })
        .collect()
}

/// The pictures decoded, in display order, with no error.
fn decode(pictures: &[CodedPicture]) -> Vec<Picture> {
    let mut es: Vec<u8> = pictures
        .iter()
        .flat_map(|picture| picture.data.clone())
        .collect();
    es.extend_from_slice(&[0, 0, 1, 0xB7]);
    let mut decoder = Decoder::new();
    let mut decoded = Vec::new();
    for (index, range) in craft_video::mpeg2::access_units(&es)
        .into_iter()
        .enumerate()
    {
        decoded.extend(decoder.decode(&es[range], index as i64).unwrap());
    }
    decoded.extend(decoder.flush());
    assert_eq!(decoder.errors(), 0, "{:?}", decoder.last_error());
    assert_eq!(decoded.len(), TOTAL);
    decoded
}

/// The mean luma PSNR of the decoded pictures `range` (display order) against the sources.
fn psnr(decoded: &[Picture], sources: &[Frame420], range: std::ops::Range<usize>) -> f64 {
    let count = range.len() as f64;
    range
        .map(|at| {
            let error: f64 = decoded[at]
                .y
                .iter()
                .zip(&sources[at].y)
                .map(|(&a, &b)| (f64::from(a) - f64::from(b)).powi(2))
                .sum();
            10.0 * (255.0 * 255.0 * (WIDTH * HEIGHT) as f64 / error.max(1.0)).log10()
        })
        .sum::<f64>()
        / count
}

#[test]
fn the_still_keeps_the_minimum() {
    let sources = frames();
    let minimum = BITRATE / 2;
    let least = f64::from(minimum) / f64::from(BITRATE);
    for (name, encode) in [
        ("one pass", one_pass as fn(u32) -> Vec<CodedPicture>),
        ("two passes", two_pass),
    ] {
        let mut measured = Vec::new();
        for floor in [0, minimum] {
            let pictures = encode(floor);
            let decoded = decode(&pictures);
            let rates = rates(&pictures);
            let all = rates.iter().sum::<f64>() / rates.len() as f64;
            let (still, hard) = (
                psnr(&decoded, &sources, 0..STILL),
                psnr(&decoded, &sources, STILL..TOTAL),
            );
            eprintln!(
                "{name}, minimum {floor}: each half second {rates:.3?} of the target, all {all:.3}; PSNR still {still:.2} \
                 dB, hard {hard:.2} dB"
            );
            measured.push((rates, all, hard));
        }
        let [(without, _, hard_without), (with, all, hard_with)] =
            <[_; 2]>::try_from(measured).unwrap();
        let still = STILL / GOP;
        assert!(
            without[..still].iter().any(|rate| *rate < least * 0.8),
            "{name}: {without:?}"
        );
        // Every half second of the still at the minimum, but for what a picture before it took beyond its share (up to a
        // second of the minimum) making up for the ones after it, in coding order.
        assert!(
            with[..still].iter().all(|rate| *rate >= least * 0.9),
            "{name}: {with:?}"
        );
        assert!((0.97..=1.03).contains(&all), "{name}: {all}");
        // The hard scene pays for the zero bytes, and no more (0.15 and 0.34 dB were measured).
        assert!(
            hard_with > hard_without - 0.5,
            "{name}: {hard_without} -> {hard_with}"
        );
    }
}
