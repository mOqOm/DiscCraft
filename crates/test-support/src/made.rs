//! M6.1617: the video and the sound of the tests that read a file but compare it with nothing, made without ffmpeg
//! (AGENTS.md rule 9): MPEG-2 as a DVD has it, coded by DiscCraft's own encoder, and a tone in a WAV written by hand.
//! They stand in for the fixtures the tests that use ffmpeg make (`ntsc.m2v`, `ntsc_bars.m2v`, `bd_preview.m2v`,
//! `ntsc.wav`), without which the tests of the engine and the window that read them had passed without a word. Each is
//! made once in the test program and written where a test asks, into a folder of its own: nothing is left between
//! runs, and nothing depends on which test ran first.

use std::io;
use std::path::Path;
use std::sync::OnceLock;

use disccraft_mpeg2venc::encoder::{Encoder, EncoderConfig, Format};
use disccraft_mpeg2venc::{Frame420, Standard};

/// The pictures of [`video`]: 6 s at 30000/1001.
pub const VIDEO_FRAMES: u32 = 180;
/// The pictures of [`bars`]: 4 s at 30000/1001.
pub const BARS_FRAMES: u32 = 120;
/// The seconds of [`tone`].
pub const TONE_SECONDS: u32 = 20;
/// The samples a second of [`tone`] has, in each of its two channels.
pub const TONE_RATE: u32 = 48_000;

/// The seven bars of 75 % (white, yellow, cyan, green, magenta, red, blue) in BT.601's Y, Cb and Cr.
const BARS: [[u8; 3]; 7] = [
    [180, 128, 128],
    [162, 44, 142],
    [131, 156, 44],
    [112, 72, 58],
    [84, 184, 198],
    [65, 100, 212],
    [35, 212, 114],
];

/// Writes 6 s of NTSC video to `path` (as the first seconds of the fixture `ntsc.m2v`): MPEG-2 (MP@ML), 720 × 480,
/// 4:3, interlaced with the top field first, closed GOPs of 15 pictures, coded for 4 Mb/s (the bars take about 0.8);
/// colour bars that move 4 pixels to the right a picture. A DVD and a Blu-ray Disc take it as it is.
pub fn video(path: &Path) -> io::Result<()> {
    write(path, video_made())
}

/// The bytes of [`video`].
fn video_made() -> &'static Result<Vec<u8>, String> {
    static MADE: OnceLock<Result<Vec<u8>, String>> = OnceLock::new();
    MADE.get_or_init(|| encode(VIDEO_FRAMES, Some(true), 4_000_000, 4))
}

/// Writes [`video`] with other pictures after its first GOP to `path` (M6.1672): its first 15 pictures are [`video`]'s,
/// byte for byte, and from the 16th on the bars move the other way, 4 pixels to the left a picture.
pub fn video_turned(path: &Path) -> io::Result<()> {
    static MADE: OnceLock<Result<Vec<u8>, String>> = OnceLock::new();
    write(
        path,
        MADE.get_or_init(|| {
            let first = video_made().clone()?;
            // (4 pixels to the left: round again from the right.)
            let other = encode(VIDEO_FRAMES, Some(true), 4_000_000, 716)?;
            let kept = second_gop(&first).and_then(|at| first.get(..at));
            let then = second_gop(&other).and_then(|at| other.get(at..));
            match (kept, then) {
                (Some(kept), Some(then)) => Ok([kept, then].concat()),
                _ => Err("the video has one GOP".to_string()),
            }
        }),
    )
}

/// Where the headers of the second GOP of the MPEG-2 video `video` start: at the first sequence or GOP header after its
/// first picture.
fn second_gop(video: &[u8]) -> Option<usize> {
    let mut pictures = false;
    for (at, code) in video.windows(4).enumerate() {
        match code {
            [0, 0, 1, 0] => pictures = true,
            [0, 0, 1, 0xB3 | 0xB8] if pictures => return Some(at),
            _ => {}
        }
    }
    None
}

/// Writes 4 s of still colour bars to `path` (M6.1575: the UI sweep's `bars.m2v`): MPEG-2, NTSC, 720 × 480, 4:3,
/// progressive, closed GOPs of 15 pictures, coded for 2 Mb/s.
pub fn bars(path: &Path) -> io::Result<()> {
    static MADE: OnceLock<Result<Vec<u8>, String>> = OnceLock::new();
    write(
        path,
        MADE.get_or_init(|| encode(BARS_FRAMES, None, 2_000_000, 0)),
    )
}

/// Writes 20 s of a 440 Hz tone to `path` as a WAV (as the fixture `ntsc.wav`): 48 kHz, two channels of 16-bit PCM
/// that are the same, at an eighth of full scale (as ffmpeg's `sine` source).
pub fn tone(path: &Path) -> io::Result<()> {
    static MADE: OnceLock<Vec<u8>> = OnceLock::new();
    std::fs::write(path, MADE.get_or_init(tone_file))
}

fn write(path: &Path, made: &Result<Vec<u8>, String>) -> io::Result<()> {
    match made {
        Ok(bytes) => std::fs::write(path, bytes),
        Err(error) => Err(io::Error::other(format!(
            "the tests' video was not made: {error}"
        ))),
    }
}

/// `frames` pictures of the bars, each `step` pixels to the right of the one before, interlaced (`Some`, with whether
/// the top field is first) or progressive.
fn encode(
    frames: u32,
    interlaced: Option<bool>,
    bitrate: u32,
    step: usize,
) -> Result<Vec<u8>, String> {
    let mut encoder = Encoder::new(EncoderConfig {
        standard: Standard::Ntsc,
        gop_size: 15,
        bitrate,
        max_bitrate: 8_000_000,
        wide: false,
        format: Format::Sd,
        pulldown: false,
    })
    .map_err(|error| error.to_string())?;
    if let Some(top_first) = interlaced {
        encoder.set_interlaced(top_first);
    }
    let mut video = Vec::new();
    let mut frame = bars_at(0);
    for at in 0..frames {
        if step > 0 && at > 0 {
            frame = bars_at(usize::try_from(at).unwrap_or(0).saturating_mul(step));
        }
        video.extend(
            encoder
                .encode_frame(&frame)
                .map_err(|error| error.to_string())?,
        );
    }
    video.extend(encoder.finish());
    Ok(video)
}

/// The bars, moved `shift` pixels to the right (and round again from the left). (A row of each plane, repeated: this
/// crate is built without optimisation, and a sample at a time took longer than the encoder.)
fn bars_at(shift: usize) -> Frame420 {
    const WIDTH: usize = 720;
    const HEIGHT: usize = 480;
    let plane = |columns: usize, rows: usize, step: usize, part: usize| -> Vec<u8> {
        let mut row: Vec<u8> = (0..columns)
            .map(|at| {
                BARS.get(at * step * 7 / WIDTH)
                    .and_then(|bar| bar.get(part))
                    .copied()
                    .unwrap_or(16)
            })
            .collect();
        row.rotate_right(shift / step % columns);
        row.repeat(rows)
    };
    Frame420 {
        width: 720,
        height: 480,
        y: plane(WIDTH, HEIGHT, 1, 0),
        cb: plane(WIDTH / 2, HEIGHT / 2, 2, 1),
        cr: plane(WIDTH / 2, HEIGHT / 2, 2, 2),
    }
}

fn tone_file() -> Vec<u8> {
    let samples = TONE_SECONDS * TONE_RATE;
    let data = samples * 4;
    let mut wav = Vec::with_capacity(44 + usize::try_from(data).unwrap_or(0));
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16_u32.to_le_bytes());
    // PCM, two channels, the rate, the bytes a second, the bytes a sample of both channels, the bits a sample.
    wav.extend_from_slice(&1_u16.to_le_bytes());
    wav.extend_from_slice(&2_u16.to_le_bytes());
    wav.extend_from_slice(&TONE_RATE.to_le_bytes());
    wav.extend_from_slice(&(TONE_RATE * 4).to_le_bytes());
    wav.extend_from_slice(&4_u16.to_le_bytes());
    wav.extend_from_slice(&16_u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data.to_le_bytes());
    for at in 0..samples {
        let turns = f64::from(at) * 440.0 / f64::from(TONE_RATE);
        let sample =
            ((turns * std::f64::consts::TAU).sin() * f64::from(i16::MAX) / 8.0).round() as i16;
        let bytes = sample.to_le_bytes();
        wav.extend_from_slice(&bytes);
        wav.extend_from_slice(&bytes);
    }
    wav
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    /// The bars' first picture is the sweep's (M6.1575), and a moved picture is the same bars, round again.
    #[test]
    fn the_bars_move_round() {
        let still = super::bars_at(0);
        assert_eq!(still.y.len(), 720 * 480);
        assert_eq!(still.cb.len(), 360 * 240);
        assert_eq!(still.y.first(), Some(&180));
        assert_eq!(still.y.get(719), Some(&35));
        assert_eq!(super::bars_at(720), still);
        let moved = super::bars_at(4);
        assert_eq!(moved.y.get(4), Some(&180));
        assert_eq!(moved.y.get(..4), Some(&[35, 35, 35, 35][..]));
        assert_eq!(moved.cb.get(2), Some(&128));
        assert_eq!(moved.cb.get(..2), Some(&[212, 212][..]));
    }

    /// The turned video is the video up to its second GOP, byte for byte, and another after it (M6.1672).
    #[test]
    fn the_turned_video_is_the_video_up_to_its_second_gop() {
        let dir = crate::TempDir::new("made-turned").unwrap();
        let (video, turned) = (dir.join("video.m2v"), dir.join("turned.m2v"));
        super::video(&video).unwrap();
        super::video_turned(&turned).unwrap();
        let (video, turned) = (
            std::fs::read(video).unwrap(),
            std::fs::read(turned).unwrap(),
        );
        let at = super::second_gop(&video).unwrap();
        assert_eq!(super::second_gop(&turned), Some(at));
        assert!(at > 1000 && at < video.len() / 4, "{at} of {}", video.len());
        assert_eq!(turned.get(..at), video.get(..at));
        assert_ne!(turned.get(at..at + 1000), video.get(at..at + 1000));
    }

    /// The tone is a WAV of 20 s that a reader of its header takes as 48 kHz stereo 16-bit, at an eighth of full scale.
    #[test]
    fn the_tone_is_a_wav() {
        let wav = super::tone_file();
        assert_eq!(wav.len(), 44 + 20 * 48_000 * 4);
        assert_eq!(wav.get(..4), Some(&b"RIFF"[..]));
        assert_eq!(wav.get(8..16), Some(&b"WAVEfmt "[..]));
        assert_eq!(wav.get(22..24), Some(&[2, 0][..]));
        assert_eq!(wav.get(24..28), Some(&48_000_u32.to_le_bytes()[..]));
        assert_eq!(wav.get(36..40), Some(&b"data"[..]));
        let samples: Vec<i16> = wav
            .get(44..)
            .unwrap()
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| i16::from_le_bytes(*pair))
            .collect();
        assert_eq!(samples.iter().max(), Some(&4096));
        assert_eq!(samples.iter().min(), Some(&-4096));
        // The left and right are the same.
        assert!(
            samples
                .as_chunks::<2>()
                .0
                .iter()
                .all(|[left, right]| left == right)
        );
    }
}
