//! M6.1588: the black after a slideshow's last slide while its sound goes on ([`super::SlideInput::black`]). On an HD
//! Blu-ray, its pictures written again as a long black between clips is ([`crate::hd::H264Frames::push_rgb_to_end`]),
//! the stream the one of each picture encoded; on a DVD, held after the slides as a still is in a title's video
//! ([`super::held_black`]).

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::{
    ShowCache, SlideFit, SlideInput, Transition, frames_taken, render_slideshow,
    render_slideshow_hd,
};
use crate::hd::{HdCodec, HdOptions, encode_every_picture, pictures_encoded};
use crate::{RateMode, Standard, TranscodeOptions};
use craft_video::mpeg2::{Decoder, access_units};
use std::error::Error;
use std::path::Path;

/// A slide of 160 x 90 pixels with detail, at `path`.
fn slide(path: &Path) -> Result<SlideInput, Box<dyn Error>> {
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut encoder = png::Encoder::new(file, 160, 90);
    encoder.set_color(png::ColorType::Rgb);
    let picture: Vec<u8> = (0..90_u32)
        .flat_map(|y| (0..160_u32).map(move |x| (x, y)))
        .flat_map(|(x, y)| {
            let at = x.wrapping_mul(7) ^ y.wrapping_mul(13);
            [at, at.wrapping_mul(3), at.wrapping_mul(5)].map(|level| (level & 0xff) as u8)
        })
        .collect();
    encoder.write_header()?.write_image_data(&picture)?;
    Ok(SlideInput {
        image: path.to_path_buf(),
        seconds: 1.5,
        fit: SlideFit::ScaleAndMatte,
        transition: None,
        motion: None,
        opaque: false,
        held: false,
    })
}

fn options((fps_num, fps_den): (u32, u32), interlaced: bool) -> HdOptions {
    HdOptions {
        width: 320,
        height: 192,
        fps_num,
        fps_den,
        target_kbps: 2_000,
        max_kbps: 4_000,
        codec: HdCodec::H264,
        quality: crate::BEST_QUALITY,
        rendering: crate::Rendering::default(),
        mode: crate::RateMode::Vbr,
        interlaced,
        wide: false,
        preset: Default::default(),
    }
}

/// A show of two slides and 30 seconds of black after them, at 23.976 frames a second, at 25 and at 29.97 as fields
/// (1080i), rendered whole and section by section into a cache: the stream and its index are, byte for byte, those of
/// each picture encoded, and at least 10 seconds of the black are written again instead of encoded (before M6.1588, every
/// picture was encoded).
#[test]
fn the_black_after_the_slides_is_written_again_as_encoded() -> Result<(), Box<dyn Error>> {
    let dir = disccraft_test_support::TempDir::new("transcode-slide-black-tail")?;
    let slides = vec![
        slide(&dir.path().join("one.png"))?,
        slide(&dir.path().join("two.png"))?,
        SlideInput::black(30.0),
    ];
    let formats = [
        ((24_000, 1001), false),
        ((25, 1), false),
        ((30_000, 1001), true),
    ];
    for (number, (rate, interlaced)) in formats.into_iter().enumerate() {
        let options = options(rate, interlaced);
        let cache = dir.path().join(format!("cache-{number}"));
        std::fs::create_dir_all(&cache)?;
        let file = |name: &str| cache.join(name);
        let kept = ShowCache { file: &file };
        let rendered = |name: &str, kept: Option<&ShowCache<'_>>, every: bool| {
            let (es, index) = (
                dir.path().join(format!("{number}-{name}.h264")),
                dir.path().join(format!("{number}-{name}.idx")),
            );
            encode_every_picture(every);
            let before = pictures_encoded();
            let made = render_slideshow_hd(
                &slides,
                Transition::NONE,
                (&es, &index),
                &options,
                kept,
                &mut |_| (),
            );
            encode_every_picture(false);
            let encoded = pictures_encoded().saturating_sub(before);
            Ok::<_, Box<dyn Error>>((made?, std::fs::read(es)?, std::fs::read(index)?, encoded))
        };
        let (frames, each, each_index, all) = rendered("each", None, true)?;
        let second = u64::from(rate.0.div_ceil(rate.1));
        let (slides_frames, black) = (3 * second, 30 * second);
        assert!(
            frames.abs_diff(slides_frames + black) <= 2,
            "format {number}: {frames} frames"
        );
        assert_eq!(all, frames, "format {number}: each picture encoded");
        let (_, whole, whole_index, encoded) = rendered("whole", None, false)?;
        assert!(
            whole == each && whole_index == each_index,
            "format {number}: the stream of each picture encoded"
        );
        // At least 10 of its 30 seconds written again.
        let black_encoded = encoded.saturating_sub(slides_frames);
        assert!(
            black_encoded + 10 * second <= black,
            "format {number}: {black_encoded} of the black's {black} pictures encoded"
        );
        let (_, joined, joined_index, _) = rendered("joined", Some(&kept), false)?;
        assert!(
            joined == each && joined_index == each_index,
            "format {number}: the sections joined"
        );
    }
    Ok(())
}

/// The pictures of `stream` (MPEG-2 video) in each of its groups of pictures.
fn groups(stream: &[u8]) -> Vec<usize> {
    let mut groups = Vec::new();
    for code in stream
        .windows(4)
        .filter(|code| code.starts_with(&[0, 0, 1]))
    {
        match code.get(3) {
            Some(0xB8) => groups.push(0),
            Some(0x00) => {
                if let Some(pictures) = groups.last_mut() {
                    *pictures += 1;
                }
            }
            _ => {}
        }
    }
    groups
}

/// A DVD's show of two slides and 6 seconds of black after them, NTSC and PAL: the slides encoded as the show without
/// its black is, byte for byte, and the black held after them (the encoder given no frame of it: before M6.1588, every
/// frame of the black was encoded). Every picture is decoded without an error, those of the black are black, and no
/// group of pictures is longer than the DVD's.
#[test]
fn a_dvds_black_after_the_slides_is_held() -> Result<(), Box<dyn Error>> {
    const SEQUENCE_END: [u8; 4] = [0, 0, 1, 0xB7];
    let dir = disccraft_test_support::TempDir::new("transcode-slide-black-held")?;
    let slides = vec![
        slide(&dir.path().join("one.png"))?,
        slide(&dir.path().join("two.png"))?,
    ];
    let with_black = [slides.clone(), vec![SlideInput::black(6.0)]].concat();
    for (standard, longest) in [(Standard::Ntsc, 18), (Standard::Pal, 15)] {
        let options = TranscodeOptions {
            standard,
            video_bitrate: 4_000_000,
            max_bitrate: 8_000_000,
            mode: RateMode::Vbr,
            ..TranscodeOptions::default()
        };
        let rendered = |name: &str, slides: &[SlideInput]| {
            let (video, audio) = (
                dir.path().join(format!("{standard:?}-{name}.m2v")),
                dir.path().join(format!("{standard:?}-{name}.wav")),
            );
            let before = frames_taken();
            let made = render_slideshow(
                slides,
                Transition::NONE,
                &[],
                false,
                (&video, &audio),
                (&options, false),
                None,
                &mut |_| (),
            )?;
            let taken = frames_taken().saturating_sub(before);
            Ok::<_, Box<dyn Error>>((made.frames, std::fs::read(video)?, taken))
        };
        let (slide_frames, alone, alone_taken) = rendered("alone", &slides)?;
        let (frames, held, taken) = rendered("held", &with_black)?;
        let case = format!("{standard:?}");
        let second = if standard == Standard::Ntsc { 30 } else { 25 };
        assert!(
            frames.abs_diff(slide_frames + 6 * second) <= 1,
            "{case}: {frames} frames"
        );
        assert!(
            alone_taken > 0 && taken == alone_taken,
            "{case}: {taken} frames encoded, the slides alone {alone_taken}"
        );
        let slides_stream = alone.strip_suffix(&SEQUENCE_END).unwrap();
        assert!(
            held.starts_with(slides_stream),
            "{case}: the slides' stream"
        );
        assert!(held.ends_with(&SEQUENCE_END), "{case}");
        let lengths = groups(&held);
        assert!(
            lengths.iter().all(|length| *length <= longest),
            "{case}: {lengths:?}"
        );
        let mut decoder = Decoder::new();
        let mut shown = Vec::new();
        for (at, unit) in access_units(&held).iter().enumerate() {
            shown.extend(decoder.decode(&held[unit.clone()], at as i64)?);
        }
        shown.extend(decoder.flush());
        assert_eq!(
            (decoder.errors(), shown.len() as u64),
            (0, frames),
            "{case}"
        );
        let first_black = usize::try_from(slide_frames)?;
        for (number, picture) in shown.iter().enumerate().skip(first_black) {
            let sum: u64 = picture.y.iter().map(|level| u64::from(*level)).sum();
            let mean = sum / picture.y.len().max(1) as u64;
            assert!(mean.abs_diff(16) <= 1, "{case}: frame {number} at {mean}");
        }
    }
    Ok(())
}
