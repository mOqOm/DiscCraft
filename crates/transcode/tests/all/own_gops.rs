//! M6.1322: an asset's own GOP for a DVD (Encore's preset's "M Frames" and "N Frames"): its N the frames of each GOP
//! (no longer than the DVD takes), its M the distance between reference pictures (M6.1340: up to 8).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use craft_video::mpeg2::{Decoder, access_units};
use disccraft_mpeg2venc::Frame420;
use disccraft_mpeg2venc::encoder::{Encoder, EncoderConfig, Format};
use disccraft_test_support::TempDir;
use disccraft_transcode::{GopShape, RateMode, Standard, TranscodeOptions, transcode_video};

const FRAMES: u64 = 60;

/// Two seconds of a fine pattern moving two pixels a frame to the left: one scene, its frames predicted from one
/// another (grain new in every frame would make each frame a new scene, which starts a GOP of its own).
fn video() -> Vec<u8> {
    let mut encoder = Encoder::new(EncoderConfig {
        standard: Standard::Ntsc,
        gop_size: 15,
        bitrate: 9_000_000,
        max_bitrate: 9_800_000,
        wide: false,
        format: Format::Sd,
        pulldown: false,
    })
    .unwrap();
    let pattern = |x: u32, y: u32| {
        let mixed = x.wrapping_mul(2_654_435_761) ^ y.wrapping_mul(40_503);
        60 + (mixed >> 24) as u8 % 120
    };
    let mut stream = Vec::new();
    for index in 0..FRAMES as u32 {
        let frame = Frame420 {
            width: 720,
            height: 480,
            y: (0..480)
                .flat_map(|y| (0..720).map(move |x| (x, y)))
                .map(|(x, y)| pattern(x / 4 + index / 2, y / 4))
                .collect(),
            cb: vec![128; 360 * 240],
            cr: vec![128; 360 * 240],
        };
        stream.extend(encoder.encode_frame(&frame).unwrap());
    }
    stream.extend(encoder.finish());
    stream
}

/// `data`'s pictures in decoding order: whether a GOP starts with it, its coding type (1 I, 2 P, 3 B) and its place in
/// its GOP in the order they are shown (its temporal reference).
fn pictures(data: &[u8]) -> Vec<(bool, u8, usize)> {
    let mut pictures = Vec::new();
    let mut gop = false;
    for at in 0..data.len().saturating_sub(6) {
        if data[at..at + 3] != [0, 0, 1] {
            continue;
        }
        match data[at + 3] {
            0xB8 => gop = true,
            0x00 => {
                let shown = usize::from(data[at + 4]) << 2 | usize::from(data[at + 5] >> 6);
                pictures.push((gop, (data[at + 5] >> 3) & 7, shown));
                gop = false;
            }
            _ => {}
        }
    }
    pictures
}

#[test]
fn an_assets_own_gop_is_coded() {
    let dir = TempDir::new("own-gops").unwrap();
    let source = dir.join("a.m2v");
    std::fs::write(&source, video()).unwrap();
    for (m, n, standard, longest) in [
        (Some(2), Some(6), Standard::Ntsc, 6),
        (Some(3), Some(1), Standard::Ntsc, 1),
        (None, Some(9), Standard::Pal, 9),
        // Longer than a PAL DVD takes: 15.
        (Some(3), Some(18), Standard::Pal, 15),
        // M6.1340: Encore's M of 4 to 8.
        (Some(4), Some(12), Standard::Ntsc, 12),
        (Some(5), Some(15), Standard::Pal, 15),
        (Some(7), Some(14), Standard::Ntsc, 14),
        (Some(8), Some(16), Standard::Ntsc, 16),
        (Some(8), Some(8), Standard::Pal, 8),
    ] {
        let options = TranscodeOptions {
            standard,
            video_bitrate: 5_000_000,
            max_bitrate: 8_000_000,
            gop_starts: vec![40],
            mode: RateMode::Vbr,
            gop: GopShape { m, n },
            min_bitrate: 0,
            ..TranscodeOptions::default()
        };
        let out = dir.join("out.m2v");
        transcode_video(&source, &out, &options, &mut |_| {}).unwrap();
        let data = std::fs::read(&out).unwrap();
        let mut decoder = Decoder::new();
        let mut shown = 0;
        for (at, unit) in access_units(&data).iter().enumerate() {
            shown += decoder
                .decode(&data[unit.clone()], at as i64)
                .unwrap()
                .len();
        }
        shown += decoder.flush().len();
        let case = format!("{m:?} {n:?} {standard:?}");
        assert_eq!(decoder.errors(), 0, "{case}");
        assert!(shown > 0, "{case}");

        // Where each GOP's I picture is shown: a GOP's pictures are shown one after the other (its leading B pictures
        // first), so it is the pictures of the GOPs before and its place in its own.
        let coded = pictures(&data);
        let mut starts = Vec::new();
        let mut before = 0;
        let mut size = 0;
        for &(gop, kind, shown) in &coded {
            if gop {
                before += size;
                size = 0;
            }
            size += 1;
            if kind == 1 {
                starts.push(before + shown);
            }
        }
        starts.push(before + size);
        let lengths: Vec<usize> = starts.windows(2).map(|two| two[1] - two[0]).collect();
        assert_eq!(before + size, coded.len(), "{case}");
        assert!(
            lengths.iter().all(|&length| length <= longest),
            "{case}: {lengths:?}"
        );
        // The regular GOPs are N long (the first, those up to the chapter and the end and their last may be shorter).
        assert!(lengths.contains(&longest), "{case}: {lengths:?}");
        let b_run = coded
            .split(|(_, kind, _)| *kind != 3)
            .map(<[(bool, u8, usize)]>::len)
            .max()
            .unwrap_or(0);
        match (m, n) {
            (_, Some(1)) => assert!(coded.iter().all(|(_, kind, _)| *kind == 1), "{case}"),
            (Some(2), _) => assert_eq!(b_run, 1, "{case}"),
            // M6.1340: more B pictures in a row than M 3's, no more than M less one.
            (Some(m), _) if m > 3 => {
                assert!((3..usize::from(m)).contains(&b_run), "{case}: {b_run}")
            }
            _ => assert!(b_run <= 2, "{case}"),
        }
    }
}
