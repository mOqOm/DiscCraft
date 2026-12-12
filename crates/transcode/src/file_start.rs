//! When an MP4 / QuickTime or Matroska file starts, as the media reader counts (M6.778): its time 0 is when the first of
//! its picture and its sound is shown or heard, so one that starts later than the other (a recording cut by a program
//! that copies it) keeps its distance. What reads the pictures of such a file by itself ([`crate::sample_fields`])
//! counts from there; M6.779: so do the graphics card's path ([`crate::coded_video`]), what asks whether the pictures
//! go on a Blu-ray as they are, and the file's subtitles and chapters.

use std::fs;
use std::path::Path;

use craft_media::ReadSeekSource;
use craft_media::isobmff::{self, Mp4File, Track};
use craft_media::matroska::{self, Demuxer, MkvFile, OpenOptions};

/// Nanoseconds in a second.
const SECOND: i128 = 1_000_000_000;
/// How many pictures of a Matroska file are read to find its first one shown (the pictures of an H.264 or HEVC stream
/// are at most 16 from their place, each of them in two samples when it is coded as fields).
const PICTURES: usize = 33;
/// The distance (nanoseconds) at which a conversion from before M6.779 is made again: the sound is noticed to be early
/// at 45 ms (Rec. ITU-R BT.1359-1).
const NOTICED: i64 = 20_000_000;

/// When the first picture or sound of `track` is shown or heard, in its own ticks on the file's time line.
fn track_start(track: &Track) -> Option<i64> {
    let first = track.samples.iter().map(|sample| sample.pts).min()?;
    let edits = track.edits.iter().map(|edit| edit.media_time);
    shown_from(first, edits, track.edit_offset)
}

/// When a track whose first sample's time is `first` starts: at its first edit (at `edits`, the media time of each, -1
/// for a pause) when that hides what is before it. `offset` is from its media's times to the file's.
fn shown_from(first: i64, mut edits: impl Iterator<Item = i64>, offset: i64) -> Option<i64> {
    let cut = edits.find(|time| *time >= 0).unwrap_or(first);
    first.max(cut).checked_add(offset)
}

/// The start of an MP4 / QuickTime file (nanoseconds on its time line), whose video track is `video`.
pub(crate) fn of_mp4(file: &Mp4File, video: usize) -> Option<i64> {
    file.tracks
        .iter()
        .enumerate()
        .filter(|(number, track)| *number == video || track.kind == isobmff::TrackKind::Audio)
        .filter_map(|(_, track)| mp4_ns(track_start(track)?, track.timescale))
        .min()
}

/// `ticks` of an MP4 track's `timescale`, in nanoseconds.
pub(crate) fn mp4_ns(ticks: i64, timescale: u32) -> Option<i64> {
    let ns = i128::from(ticks)
        .checked_mul(SECOND)?
        .checked_div_euclid(i128::from(timescale))?;
    i64::try_from(ns).ok()
}

/// The start of an MP4 / QuickTime file as media time of its track `track`: what its pictures' times are counted from.
pub(crate) fn origin_of_mp4(file: &Mp4File, track: usize) -> Option<i64> {
    let start = i128::from(of_mp4(file, track)?);
    let track = file.tracks.get(track)?;
    let ticks = start
        .checked_mul(i128::from(track.timescale))?
        .checked_add(SECOND / 2)?
        .div_euclid(SECOND);
    i64::try_from(ticks).ok()?.checked_sub(track.edit_offset)
}

/// The start of an indexed Matroska file (nanoseconds), whose video track is `video`. A sound track's samples are told
/// its codec delay early (what its decoder needs first, and nobody hears): it is heard from its first block's time.
pub(crate) fn of_matroska(file: &MkvFile, video: usize) -> Option<i64> {
    file.tracks
        .iter()
        .enumerate()
        .filter(|(number, track)| *number == video || track.kind == matroska::TrackKind::Audio)
        .filter_map(|(_, track)| {
            let first = track.samples.iter().map(|sample| sample.pts).min()?;
            let delay = i64::try_from(track.codec_delay_ns).ok()?;
            matroska_ns(first, track.timebase)?.checked_add(delay)
        })
        .min()
}

/// A time in units of `timebase` seconds, in nanoseconds (the nearest one).
pub(crate) fn matroska_ns(time: i64, (num, den): (u64, u64)) -> Option<i64> {
    let time = i128::from(time)
        .checked_mul(i128::from(num))?
        .checked_mul(SECOND)?;
    let den = i128::from(den);
    time.checked_add(den / 2)?
        .checked_div_euclid(den)
        .and_then(|time| i64::try_from(time).ok())
}

/// The start (seconds) of a Matroska file of which only the header was read, opened again from `path`; 0 without one.
pub(crate) fn of_matroska_head(path: &Path, file: &MkvFile) -> f64 {
    let first = || {
        let track = file
            .track_of_kind(matroska::TrackKind::Video)
            .or_else(|| file.track_of_kind(matroska::TrackKind::Audio))?;
        crate::mkv_probe::first_block_ns(&mut fs::File::open(path).ok()?, file, track)
    };
    first().unwrap_or(0) as f64 / 1e9
}

/// When pictures of a file are shown, nanoseconds from its start: the first one in it, and the first one shown.
struct FirstPictures {
    stored: i64,
    shown: i64,
}

fn first_pictures(path: &Path) -> Option<FirstPictures> {
    let mut head = [0u8; 8];
    std::io::Read::read_exact(&mut fs::File::open(path).ok()?, &mut head).ok()?;
    if head.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        return first_of_matroska(path);
    }
    if !matches!(
        head.get(4..),
        Some(b"ftyp" | b"moov" | b"mdat" | b"wide" | b"free" | b"skip")
    ) {
        return None;
    }
    let source = ReadSeekSource::new(fs::File::open(path).ok()?).ok()?;
    let file = isobmff::open(&source).ok()?;
    let number = file.track_of_kind(isobmff::TrackKind::Video)?;
    let start = of_mp4(&file, number)?;
    let track = file.tracks.get(number)?;
    let time =
        |pts: i64| mp4_ns(pts.checked_add(track.edit_offset)?, track.timescale)?.checked_sub(start);
    Some(FirstPictures {
        stored: time(track.samples.first()?.pts)?,
        shown: time(track.samples.iter().map(|sample| sample.pts).min()?)?,
    })
}

fn first_of_matroska(path: &Path) -> Option<FirstPictures> {
    let source = ReadSeekSource::new(fs::File::open(path).ok()?).ok()?;
    let options = OpenOptions {
        index: false,
        verify_crc: false,
        index_limit: None,
    };
    let mut demuxer = Demuxer::with_options(source, options).ok()?;
    let track = demuxer.file().track_of_kind(matroska::TrackKind::Video)?;
    let start =
        crate::mkv_probe::first_block_ns(&mut fs::File::open(path).ok()?, demuxer.file(), track)?;
    let start = i64::try_from(start).ok()?;
    let mut times = Vec::with_capacity(PICTURES);
    while times.len() < PICTURES
        && let Ok(Some(packet)) = demuxer.next_packet()
    {
        if packet.track == track {
            times.push(packet.pts_ns.checked_sub(start)?);
        }
    }
    Some(FirstPictures {
        stored: *times.first()?,
        shown: *times.iter().min()?,
    })
}

/// How many seconds after its start an MP4, QuickTime or Matroska file shows its first picture: more than 0 when its
/// sound starts first, less when its edit hides its first pictures (a file cut within a group of pictures). `None` for
/// another kind of file.
#[must_use]
pub fn first_picture_seconds(path: &Path) -> Option<f64> {
    first_pictures(path).map(|first| first.shown as f64 / 1e9)
}

/// Whether the pictures of `path`, an MP4, QuickTime or Matroska file, do not start with the file, or its first one is
/// not the first shown: the graphics card showed them that much too early before M6.779, and what was made of them is
/// made again. The answer is remembered.
#[must_use]
pub fn starts_apart(path: &Path) -> bool {
    const FACT: &str = "starts apart";
    if let Some(known) = crate::media_cache::fact(FACT, path) {
        return known == "1";
    }
    let answer = first_pictures(path)
        .is_some_and(|first| first.stored.abs() > NOTICED || first.shown.abs() > NOTICED);
    crate::media_cache::remember(FACT, path, if answer { "1" } else { "0" });
    answer
}

#[cfg(test)]
mod tests {
    use super::{matroska_ns, mp4_ns, shown_from};

    /// 1/12800 s a tick, the first picture two frames into the media (what its B pictures need).
    #[test]
    fn a_track_starts_at_its_first_picture_that_is_not_cut_off() {
        let start = |edits: &[i64], offset| shown_from(1024, edits.iter().copied(), offset);
        assert_eq!(start(&[], 0), Some(1024));
        assert_eq!(start(&[1024], -1024), Some(0));
        // A second later than the file (a pause first).
        assert_eq!(start(&[-1, 1024], 11_776), Some(12_800));
        // Cut half a second into the first GOP.
        assert_eq!(start(&[1024 + 6400], -1024 - 6400), Some(0));
        assert_eq!(start(&[i64::MAX], i64::MAX), None);
    }

    #[test]
    fn times_are_in_nanoseconds() {
        assert_eq!(mp4_ns(11_776, 12_800), Some(920_000_000));
        assert_eq!(mp4_ns(-1, 2), Some(-500_000_000));
        assert_eq!(mp4_ns(1, 0), None);
        assert_eq!(matroska_ns(-5, (1, 1000)), Some(-5_000_000));
        assert_eq!(matroska_ns(1, (1, 3)), Some(333_333_333));
        assert_eq!(matroska_ns(1, (1, 0)), None);
    }
}
