//! M6.761 check: a picture coded at a fine quantiser scale carries its intra DC with more bits (intra_dc_precision 2,
//! 10 bits, in its picture coding extension) and a coarse one with 8, and craft-video's MPEG-2 decoder makes of both
//! what the encoder reconstructed.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use craft_video::mpeg2::Decoder;
use disccraft_mpeg2venc::encoder::{Encoder, EncoderConfig, Format};
use disccraft_mpeg2venc::{Frame420, Standard};

/// A 720 x 480 frame: a smooth gradient, or (`noisy`) one under heavy deterministic noise.
fn frame(t: usize, noisy: bool) -> Frame420 {
    let (w, h) = (720usize, 480usize);
    let mut seed = 0x2468_ace1u32 ^ (t as u32).wrapping_mul(0x9E37_79B9);
    let y = (0..w * h)
        .map(|at| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = if noisy { (seed >> 26) as i32 - 32 } else { 0 };
            (60 + (at % w * 80 / w) as i32 + (at / w * 40 / h) as i32 + noise).clamp(16, 235) as u8
        })
        .collect();
    Frame420 {
        width: w as u16,
        height: h as u16,
        y,
        cb: vec![120; w * h / 4],
        cr: vec![136; w * h / 4],
    }
}

/// The intra_dc_precision of every picture of `es`, from its picture coding extensions.
fn precisions(es: &[u8]) -> Vec<u8> {
    es.windows(7)
        .filter(|bytes| bytes[..4] == [0, 0, 1, 0xB5] && bytes[4] >> 4 == 8)
        .map(|bytes| (bytes[6] >> 2) & 3)
        .collect()
}

/// Ten pictures of `frame(_, noisy)` at `bitrate`: their stream and the last picture's distance from the encoder's
/// reconstruction once decoded.
fn encoded(noisy: bool, bitrate: u32) -> (Vec<u8>, f64) {
    let mut encoder = Encoder::new(EncoderConfig {
        standard: Standard::Ntsc,
        gop_size: 12,
        bitrate,
        max_bitrate: 9_800_000,
        wide: false,
        format: Format::Sd,
        pulldown: false,
    })
    .unwrap();
    let mut es = Vec::new();
    for t in 0..10 {
        es.extend(encoder.encode_frame(&frame(t, noisy)).unwrap());
    }
    let reconstruction = encoder.reconstruction().unwrap().y.clone();
    es.extend(encoder.finish());
    let mut decoder = Decoder::new();
    let mut pictures = Vec::new();
    for (index, range) in craft_video::mpeg2::access_units(&es)
        .into_iter()
        .enumerate()
    {
        pictures.extend(decoder.decode(&es[range], index as i64).unwrap());
    }
    pictures.extend(decoder.flush());
    assert_eq!(decoder.errors(), 0, "{:?}", decoder.last_error());
    assert_eq!(pictures.len(), 10);
    let last = &pictures.last().unwrap().y;
    let distance = last
        .iter()
        .zip(&reconstruction)
        .map(|(&a, &b)| f64::from((i32::from(a) - i32::from(b)).abs()))
        .sum::<f64>()
        / reconstruction.len() as f64;
    (es, distance)
}

#[test]
fn a_finely_coded_picture_carries_its_dc_with_more_bits() {
    let (smooth, distance) = encoded(false, 9_000_000);
    let fine = precisions(&smooth);
    assert_eq!(fine.len(), 10);
    assert_eq!(
        fine[0], 2,
        "the first I picture, of a smooth gradient: {fine:?}"
    );
    assert!(distance < 0.25, "decoded as reconstructed: {distance}");

    let (noisy, distance) = encoded(true, 2_000_000);
    let coarse = precisions(&noisy);
    assert_eq!(coarse.len(), 10);
    assert!(coarse.iter().all(|&bits| bits == 0), "{coarse:?}");
    assert!(distance < 0.25, "decoded as reconstructed: {distance}");
}
