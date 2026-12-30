//! Black pictures in an HD format: what plays in a gap between video clips, and after a title's video while its sound goes
//! on.
//!
//! M6.1368: hours of them take no more time than a quarter of a minute: once the encoder codes one second as the one
//! before, the same groups of pictures are written again, at their own times, instead of being encoded. Every group starts
//! with a key picture nothing before is needed for, so the stream is, byte for byte, the one that encoding all of them
//! gives.
//!
//! M6.1588: so is the black after a slideshow's last slide while its sound goes on ([`super::H264Frames::push_rgb_to_end`]),
//! with its encoder's settings.

use super::{
    Coded, HdCodec, HdEncoder, HdOptions, PacketWriter, longest_gop, rgb_to_yuv, second_of,
    validate_options, write_h264_index,
};
use crate::{TranscodeError, check_stop, io_error};
use std::borrow::Cow;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

/// The most black pictures one stream holds (ten hours at 60 frames a second, as long as the longest video that is read;
/// M6.1363: three before, though a title's sound can go on for longer).
const MOST: u64 = 60 * 60 * 60 * 10;

/// The groups of pictures that are encoded of a longer black: its first ones, while the rate control settles, those that
/// are written again, and its last ones, which end with it.
const ENCODED: u64 = 14;

/// The first of the two groups that are written again (two: H.264 numbers the key pictures of one group and the next
/// differently).
const AGAIN: usize = 8;

/// `frames` black pictures of `options`' size and rate as an H.264 stream with its index, as [`super::transcode_h264`]
/// writes them.
///
/// # Errors
///
/// When there are no or too many frames, or the stream cannot be encoded or written.
pub fn encode_h264_black(
    frames: u64,
    es_out: &Path,
    index_out: &Path,
    options: &HdOptions,
) -> Result<u64, TranscodeError> {
    encode(frames, (es_out, index_out), options, true)?;
    Ok(frames)
}

/// M6.1650: the bytes of each of `frames` black pictures of `options`' size and rate as [`encode_h264_black`] codes them
/// (every picture encoded), in the stream's order, and whether each is a key picture; nothing is written. The disc's estimate
/// counts the black of its titles by them: their size is the same at every bit rate (the encoder spends next to nothing on
/// black), but for a few bytes of the stream's headers.
///
/// # Errors
///
/// When there are no or too many frames, or the stream cannot be encoded.
pub fn black_picture_sizes(
    frames: u64,
    options: &HdOptions,
) -> Result<Vec<(u32, bool)>, TranscodeError> {
    validate_options(options, false)?;
    if frames == 0 || frames > MOST {
        return Err(TranscodeError::Unsupported(
            "a gap must be between one frame and ten hours".to_string(),
        ));
    }
    let mut sizes = Vec::new();
    pictures(frames, options, &mut |picture| {
        let bytes = u32::try_from(picture.data.len()).unwrap_or(u32::MAX);
        sizes.push((bytes, picture.keyframe));
        Ok(())
    })?;
    Ok(sizes)
}

/// [`encode_h264_black`]; without `again`, every picture encoded. Whether groups were written again.
fn encode(
    frames: u64,
    (es_out, index_out): (&Path, &Path),
    options: &HdOptions,
    again: bool,
) -> Result<bool, TranscodeError> {
    validate_options(options, false)?;
    if frames == 0 || frames > MOST {
        return Err(TranscodeError::Unsupported(
            "a gap must be between one frame and ten hours".to_string(),
        ));
    }
    let file = File::create(es_out).map_err(|error| io_error(es_out, error))?;
    let mut writer = BufWriter::new(file);
    let mut packets = PacketWriter::new(&mut writer, es_out);
    let group = u64::from(longest_gop(options)).max(1);
    let copies = copies_of(frames, group);
    let again = again && copies > 0 && write_again((frames, copies), group, options, &mut packets)?;
    if !again {
        pictures(frames, options, &mut |picture| {
            packets.write_packet(&picture, options)
        })?;
    }
    packets.flush()?;
    write_h264_index(index_out, packets.units())?;
    Ok(again)
}

/// Encodes `frames` black pictures, each given to `take` as it is coded.
fn pictures(
    frames: u64,
    options: &HdOptions,
    take: &mut dyn FnMut(Coded) -> Result<(), TranscodeError>,
) -> Result<(), TranscodeError> {
    let pixels = usize::try_from(options.width)
        .ok()
        .and_then(|width| width.checked_mul(usize::try_from(options.height).ok()?))
        .and_then(|pixels| pixels.checked_mul(3))
        .ok_or_else(|| TranscodeError::Unsupported("picture too large".to_string()))?;
    let planes = rgb_to_yuv(&vec![0_u8; pixels], options)?;
    let mut encoder = HdEncoder::new(options)?;
    for index in 0..frames {
        check_stop()?;
        let index = i64::try_from(index)
            .map_err(|_| TranscodeError::Unsupported("frame index too large".to_string()))?;
        for picture in encoder.encode_packed(&planes, None, index, options)? {
            take(picture)?;
        }
    }
    encoder.flush()?.into_iter().try_for_each(take)
}

/// How many times two groups of `group` pictures of a run of `frames` pictures of one picture are written again instead of
/// encoded (none when it is too short).
pub(super) fn copies_of(frames: u64, group: u64) -> u64 {
    (frames / group.max(1)).saturating_sub(ENCODED) / 2
}

/// The pictures of a run of `frames` that are encoded when two groups of `group` are written again `copies` times.
pub(super) fn encoded_of(frames: u64, copies: u64, group: u64) -> u64 {
    frames.saturating_sub(copies.saturating_mul(2).saturating_mul(group))
}

/// Writes `frames` black pictures, two groups of `group` pictures written again `copies` times instead of encoded. `false`,
/// with nothing written, when the encoder does not code one second as the one before.
fn write_again<W: Write>(
    (frames, copies): (u64, u64),
    group: u64,
    options: &HdOptions,
    packets: &mut PacketWriter<'_, W>,
) -> Result<bool, TranscodeError> {
    let mut coded = Vec::new();
    pictures(encoded_of(frames, copies, group), options, &mut |picture| {
        coded.push(picture);
        Ok(())
    })?;
    written_again(&coded, (copies, group), options, &mut |picture| {
        packets.write_packet(picture, options)
    })
}

/// M6.1588: writes with `write` a run of pictures of one picture whose first ones the encoder coded as `coded` (the
/// [`encoded_of`] of the run, the stream ending with them), with two of its groups of `group` pictures written again
/// `copies` times among them, at their own times: the run as it is when every picture is encoded. `false`, with nothing
/// written, when the encoder does not code one second as the one before.
pub(super) fn written_again(
    coded: &[Coded],
    (copies, group): (u64, u64),
    options: &HdOptions,
    write: &mut dyn FnMut(&Coded) -> Result<(), TranscodeError>,
) -> Result<bool, TranscodeError> {
    let Some((from, to)) = same_groups(coded, group, options) else {
        return Ok(false);
    };
    let (Some(before), Some(two), Some(after)) =
        (coded.get(..from), coded.get(from..to), coded.get(to..))
    else {
        return Ok(false);
    };
    let two_groups = i64::try_from(group.saturating_mul(2)).unwrap_or(i64::MAX);
    let mut put = |pictures: &[Coded], copy: u64| -> Result<(), TranscodeError> {
        check_stop()?;
        let later = two_groups.saturating_mul(i64::try_from(copy).unwrap_or(i64::MAX));
        for picture in pictures {
            let data = timed(picture, picture.pts.saturating_add(later), options);
            write(&Coded {
                data: data.into_owned(),
                pts: picture.pts.saturating_add(later),
                dts: picture.dts.saturating_add(later),
                keyframe: picture.keyframe,
            })?;
        }
        Ok(())
    };
    put(before, 0)?;
    for copy in 0..=copies {
        put(two, copy)?;
    }
    put(after, copies)?;
    Ok(true)
}

/// Where the two groups that can be written again are in `coded` (the first of their pictures, and the one after them):
/// they are coded as the two before them are, and every group is of `group` pictures.
fn same_groups(coded: &[Coded], group: u64, options: &HdOptions) -> Option<(usize, usize)> {
    let starts: Vec<usize> = coded
        .iter()
        .enumerate()
        .filter(|(_, picture)| picture.keyframe)
        .map(|(at, _)| at)
        .collect();
    let long = usize::try_from(group).ok()?;
    let step = i64::try_from(group.checked_mul(2)?).ok()?;
    let from = *starts.get(AGAIN)?;
    let earlier = *starts.get(AGAIN.checked_sub(2)?)?;
    let to = *starts.get(AGAIN.checked_add(2)?)?;
    let regular = starts.iter().take(AGAIN + 3).enumerate();
    if !regular
        .clone()
        .all(|(number, at)| Some(*at) == number.checked_mul(long))
    {
        return None;
    }
    let mut pairs = coded.get(earlier..from)?.iter().zip(coded.get(from..to)?);
    pairs
        .all(|(one, other)| {
            one.pts.checked_add(step) == Some(other.pts)
                && one.dts.checked_add(step) == Some(other.dts)
                && one.keyframe == other.keyframe
                && timed(one, other.pts, options) == other.data
        })
        .then_some((from, to))
}

/// The bytes of `picture` as it is coded when it is shown as picture `at` of the stream: an MPEG-2 GOP header has the time
/// code of its first picture, H.264 has no such time.
fn timed<'a>(picture: &'a Coded, at: i64, options: &HdOptions) -> Cow<'a, [u8]> {
    let header = |options: &HdOptions| {
        if options.codec != HdCodec::Mpeg2 || !picture.keyframe {
            return None;
        }
        let place = picture
            .data
            .windows(4)
            .position(|code| code == [0, 0, 1, 0xB8])?;
        let place = place.checked_add(4)?;
        let old: [u8; 4] = picture.data.get(place..)?.first_chunk().copied()?;
        // drop_frame_flag, hours, minutes, marker, seconds, pictures; closed_gop and broken_link stay.
        let (at, second) = (
            u64::try_from(at).ok()?,
            u64::from(second_of(options)).max(1),
        );
        let seconds = at / second;
        let code = ((seconds / 3_600) & 0x1F) << 26
            | ((seconds / 60) % 60) << 20
            | 1 << 19
            | (seconds % 60) << 13
            | (at % second) << 7;
        let new = u32::try_from(code).ok()? | (u32::from_be_bytes(old) & 0x7F);
        Some((place, new.to_be_bytes()))
    };
    let Some((place, code)) = header(options) else {
        return Cow::Borrowed(&picture.data);
    };
    let mut data = picture.data.clone();
    if let Some(bytes) = data.get_mut(place..).and_then(<[u8]>::first_chunk_mut::<4>) {
        *bytes = code;
    }
    Cow::Owned(data)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::encode;
    use crate::hd::{HdCodec, HdOptions, read_h264_index};
    use disccraft_test_support::TempDir;

    fn options(codec: HdCodec, (width, height): (u32, u32), rate: (u32, u32)) -> HdOptions {
        HdOptions {
            width,
            height,
            fps_num: rate.0,
            fps_den: rate.1,
            target_kbps: 20_000,
            max_kbps: 30_000,
            codec,
            quality: crate::BEST_QUALITY,
            rendering: crate::Rendering::default(),
            mode: crate::RateMode::Vbr,
            interlaced: false,
            wide: false,
            preset: Default::default(),
        }
    }

    /// M6.1368: a long black whose groups are written again is, byte for byte and time for time, the one with every picture
    /// encoded: H.264 frames at a variable rate and fields at a constant one, a group cut short at the end, and MPEG-2 with
    /// its time codes.
    #[test]
    fn groups_written_again_are_those_encoded() {
        let dir = TempDir::new("transcode-black-again").unwrap();
        let paths = |name: &str| {
            (
                dir.join(format!("{name}.es")),
                dir.join(format!("{name}.idx")),
            )
        };
        let film = options(HdCodec::H264, (320, 192), (24_000, 1001));
        let fields = HdOptions {
            interlaced: true,
            mode: crate::RateMode::Cbr,
            ..options(HdCodec::H264, (320, 192), (25, 1))
        };
        let hd = options(HdCodec::Mpeg2, (1280, 720), (24_000, 1001));
        let formats = [(film, 24 * 17 + 7), (fields, 25 * 18), (hd, 22 * 16 + 5)];
        for (number, (options, frames)) in formats.into_iter().enumerate() {
            let (one, other) = (paths("again"), paths("whole"));
            assert!(encode(frames, (&one.0, &one.1), &options, true).unwrap());
            assert!(!encode(frames, (&other.0, &other.1), &options, false).unwrap());
            assert!(
                std::fs::read(&one.0).unwrap() == std::fs::read(&other.0).unwrap(),
                "format {number}"
            );
            let units = read_h264_index(&one.1).unwrap();
            assert_eq!(units, read_h264_index(&other.1).unwrap(), "format {number}");
            assert_eq!(units.len() as u64, frames);
        }
    }

    /// Hours of black take no time: ten hours of 1080p in seconds, the pictures one after another to the end.
    #[test]
    fn ten_hours_of_black_are_made() {
        let dir = TempDir::new("transcode-black-long").unwrap();
        let options = options(HdCodec::H264, (320, 192), (24, 1));
        let (es, index) = (dir.join("a.es"), dir.join("a.idx"));
        let frames = 10 * 60 * 60 * 24;
        let effort = disccraft_test_support::Effort::start();
        assert_eq!(
            super::encode_h264_black(frames, &es, &index, &options).unwrap(),
            frames
        );
        effort.assert_within(std::time::Duration::from_secs(60), "ten hours of black");
        let units = read_h264_index(&index).unwrap();
        assert_eq!(units.len() as u64, frames);
        let last = units.last().unwrap();
        assert_eq!(
            last.offset + u64::from(last.len),
            std::fs::metadata(&es).unwrap().len()
        );
        assert!(units.is_sorted_by(|one, next| one.dts < next.dts));
        let shown = units.iter().map(|unit| unit.pts).max().unwrap();
        assert_eq!(shown, i64::try_from(frames - 1).unwrap() * 3_750);
        assert!(super::encode_h264_black(super::MOST + 1, &es, &index, &options).is_err());
    }

    /// M6.1650: the sizes the estimate counts the black by are those of the pictures of the stream: H.264 frames and fields,
    /// and MPEG-2, a group cut short at the end.
    #[test]
    fn the_sizes_of_the_black_are_those_written() {
        let dir = TempDir::new("transcode-black-sizes").unwrap();
        let (es, index) = (dir.join("black.es"), dir.join("black.idx"));
        let film = options(HdCodec::H264, (320, 192), (24_000, 1001));
        let fields = HdOptions {
            interlaced: true,
            ..options(HdCodec::H264, (320, 192), (25, 1))
        };
        let hd = options(HdCodec::Mpeg2, (1280, 720), (24_000, 1001));
        for (number, (options, frames)) in [(film, 24 * 2 + 7), (fields, 25 * 3), (hd, 22 * 2 + 5)]
            .into_iter()
            .enumerate()
        {
            assert!(!encode(frames, (&es, &index), &options, false).unwrap());
            let written: Vec<(u32, bool)> = read_h264_index(&index)
                .unwrap()
                .iter()
                .map(|unit| (unit.len, unit.keyframe))
                .collect();
            let sizes = super::black_picture_sizes(frames, &options).unwrap();
            assert_eq!(sizes, written, "format {number}");
            assert_eq!(sizes.len() as u64, frames);
        }
        let film = options(HdCodec::H264, (320, 192), (24_000, 1001));
        assert!(super::black_picture_sizes(0, &film).is_err());
    }
}
