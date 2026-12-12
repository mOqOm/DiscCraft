//! The frames of H.264 video coded as fields (M6.772, GitHub #68).
//!
//! An interlaced H.264 frame can be coded as two pictures, one for each field (ITU-T H.264 7.4.3, `field_pic_flag`):
//! camcorders' AVCHD, some broadcasts and Encore's 1080i Blu-rays are. Each field is then an access unit of its own.
//! A transport stream has both fields of a frame in one PES packet, whose time is the first one's (AVCHD and
//! Blu-ray), or each in a packet of its own, half a frame apart; an index of access units, and the media reader that
//! counts with it, has twice as many pictures as there are frames. A recording of 1080i at 29.97 frames a second was
//! read as twice as many pictures at 25: its clip was more than twice too long and played at less than half its speed
//! beside its sound, and it was not recognised as Blu-ray video.
//!
//! [`coded_frames`] puts the two units of a frame together again: an interlaced stream's unit is the second field of
//! the frame before it when it has no time of its own, or one half a frame later. That this is so is checked on some
//! of the pairs by their slice headers; where it is not, every picture's slice header is read. [`read_as_frames`]
//! makes a media source of those frames out of the media reader's.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex};

use craft_media::mpegts::{Codec, File, Kind};
use craft_media::{ByteSource, ReadSeekSource};
use filmcraft_frame::{AudioBuffer, VideoFrame};
use filmcraft_media::{FrameRequest, MediaError, MediaInfo, MediaSource};
use filmcraft_time::FrameRate;

use crate::h264_sps::{self, PictureCoding, Sps};
use crate::media_cache::FileKey;

/// Into how many units from the start a sequence parameter set is looked for: a recording cut anywhere has one at
/// the next key picture.
const UNITS_TO_SPS: usize = 256;
/// How many pairs, and how many single pictures, are checked by their slice headers at the start of the stream, and as
/// many again over the rest of it.
const CHECKED: usize = 12;

/// One coded frame of a video stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CodedFrame {
    /// The number of its (first) access unit in the stream.
    pub unit: usize,
    /// How many access units it is: 2 when its fields are coded apart, else 1.
    pub units: usize,
    /// Its bytes: all its units'.
    pub size: u32,
    /// When it is shown (90 kHz): its first field's time.
    pub pts: Option<i64>,
    /// When it is decoded (90 kHz), when the stream says it.
    pub dts: Option<i64>,
    /// Whether it starts with a key picture.
    pub key: bool,
}

/// The frames of video stream `stream` of a program or transport stream, in decoding order: its access units, the two
/// fields of an H.264 frame coded apart put together (module doc).
#[must_use]
pub fn coded_frames<S: ByteSource>(source: &S, file: &File, stream: usize) -> Vec<CodedFrame> {
    let Some(info) = file.streams.get(stream) else {
        return Vec::new();
    };
    let seconds = if info.codec == Codec::H264 {
        let times: Vec<Option<i64>> = info.units.iter().map(|unit| unit.pts).collect();
        second_fields(&times, &|unit| file.read_unit(source, stream, unit).ok())
    } else {
        Vec::new()
    };
    let mut frames: Vec<CodedFrame> = Vec::with_capacity(info.units.len());
    for (number, unit) in info.units.iter().enumerate() {
        let second = seconds.get(number).copied().unwrap_or(false);
        if let Some(frame) = frames.last_mut().filter(|_| second) {
            frame.units += 1;
            frame.size = frame.size.saturating_add(unit.size);
            continue;
        }
        frames.push(CodedFrame {
            unit: number,
            units: 1,
            size: unit.size,
            pts: unit.pts,
            dts: unit.dts,
            key: unit.key,
        });
    }
    frames
}

/// For each unit of an H.264 stream (`times` theirs, in decoding order) whether it is the second field of the frame the
/// one before it starts; empty when none is. `read` gives a unit's bytes.
pub(crate) fn second_fields(
    times: &[Option<i64>],
    read: &dyn Fn(usize) -> Option<Vec<u8>>,
) -> Vec<bool> {
    let Some(sps) = (0..times.len().min(UNITS_TO_SPS))
        .find_map(|unit| h264_sps::first_in_annex_b(&read(unit)?))
        .filter(|sps| !sps.frame_mbs_only)
    else {
        return Vec::new();
    };
    let coding = |unit: usize| h264_sps::picture_coding(&read(unit)?, &sps);
    if let Some(seconds) = frame_90k(&sps).map(|frame| seconds_by_times(times, frame))
        && holds(&seconds, &coding)
    {
        return if seconds.contains(&true) {
            seconds
        } else {
            Vec::new()
        };
    }
    // M6.778: all of them pairs (ffmpeg gives the second field of a P or B frame a wrong time when it copies one that
    // has none into an MP4).
    let pairs: Vec<bool> = (0..times.len()).map(|unit| unit % 2 == 1).collect();
    if times.len().is_multiple_of(2) && holds(&pairs, &coding) {
        return pairs;
    }
    // Times that do not say it (a packet's time every few pictures only): every picture's slice header does.
    let mut previous: Option<PictureCoding> = None;
    (0..times.len())
        .map(|unit| {
            let now = coding(unit);
            let second = matches!((previous, now), (Some(first), Some(now)) if now.is_second_field_after(first));
            previous = now.filter(|_| !second);
            second
        })
        .collect()
}

/// How long a frame is shown (90 kHz), as the sequence parameter set says.
fn frame_90k(sps: &Sps) -> Option<f64> {
    sps.frame_rate()
        .map(|rate| 90_000.0 / rate)
        .filter(|length| length.is_finite() && *length >= 1.0)
}

/// [`second_fields`] told by the units' times, with frames `frame` long (90 kHz): the unit after a frame's first one is
/// its second field when it has no time, or one up to three quarters of a frame later.
fn seconds_by_times(times: &[Option<i64>], frame: f64) -> Vec<bool> {
    // The time of the unit before, when that one can be followed by a second field.
    let mut first: Option<i64> = None;
    times
        .iter()
        .map(|&time| {
            let second = match (first, time) {
                (Some(_), None) => true,
                (Some(first), Some(time)) => {
                    let later = time.saturating_sub(first);
                    later > 0 && later as f64 <= frame * 0.75
                }
                (None, _) => false,
            };
            first = time.filter(|_| !second);
            second
        })
        .collect()
}

/// Whether the pairs `seconds` says agree with the slice headers of some of them (and of some of the single
/// pictures): the first ones and others over the whole stream.
fn holds(seconds: &[bool], coding: &dyn Fn(usize) -> Option<PictureCoding>) -> bool {
    let is_second = |unit: usize| seconds.get(unit).copied().unwrap_or(false);
    let (pairs, singles): (Vec<usize>, Vec<usize>) = (0..seconds.len())
        .filter(|unit| !is_second(*unit))
        .partition(|unit| is_second(unit + 1));
    some_of(&pairs).all(|first| {
        matches!((coding(first), coding(first + 1)), (Some(one), Some(other)) if other.is_second_field_after(one))
    }) && some_of(&singles).all(|unit| coding(unit).is_none_or(|coding| coding.field.is_none()))
}

/// The first [`CHECKED`] of `units`, and as many over the rest.
fn some_of(units: &[usize]) -> impl Iterator<Item = usize> + '_ {
    let rest = units.get(CHECKED..).unwrap_or_default();
    let step = rest.len().div_ceil(CHECKED).max(1);
    units
        .iter()
        .take(CHECKED)
        .chain(rest.iter().step_by(step))
        .copied()
}

/// The frame rates video has.
const RATES: [(u32, u32); 8] = [
    (24_000, 1001),
    (24, 1),
    (25, 1),
    (30_000, 1001),
    (30, 1),
    (50, 1),
    (60_000, 1001),
    (60, 1),
];

/// The rate of frames shown at `times` (90 kHz, in order): the one whose frames are as long as most are apart;
/// `None` with fewer than two, or when no rate is near.
pub(crate) fn rate_of(times: &[i64]) -> Option<FrameRate> {
    let mut apart: Vec<i64> = times
        .array_windows()
        .map(|[earlier, later]| later.saturating_sub(*earlier))
        .filter(|apart| *apart > 0)
        .collect();
    apart.sort_unstable();
    // Times are whole: a frame of 3753.75 is 3753 or 3754 long, 24 frames a second 3750.
    near_rate(*apart.get(apart.len() / 2)? as f64, 1.5, |_| true)
}

/// The rate of those `taken` whose frames are nearest to `length` long (90 kHz), and no more than `most` off.
pub(crate) fn near_rate(
    length: f64,
    most: f64,
    taken: impl Fn((u32, u32)) -> bool,
) -> Option<FrameRate> {
    let (num, den) = RATES
        .into_iter()
        .filter(|rate| taken(*rate))
        .map(|(num, den)| {
            let own = 90_000.0 * f64::from(den) / f64::from(num);
            ((own - length).abs(), (num, den))
        })
        .filter(|(off, _)| *off <= most)
        .min_by(|(one, _), (other, _)| one.total_cmp(other))?
        .1;
    Some(FrameRate {
        num: i64::from(num),
        den: i64::from(den),
    })
}

/// What [`read_as_frames`] makes of a media source: the source of frames, and when each frame is shown (90 kHz, in
/// the order they are shown).
pub(crate) type Frames = (Arc<dyn MediaSource>, Vec<Option<i64>>);

/// `media`, a program or transport stream (`file` its index, `path` the file) whose pictures the media reader shows at
/// `presented`, as a source of frames, when its H.264 is coded as fields that the media reader counts apart; `None`
/// when it is not.
pub(crate) fn read_as_frames(
    media: &Arc<dyn MediaSource>,
    file: &File,
    presented: &[Option<i64>],
    path: &Path,
) -> Option<Frames> {
    let stream = file.find(Kind::Video, |codec| *codec == Codec::H264)?;
    let source = ReadSeekSource::new(std::fs::File::open(path).ok()?).ok()?;
    let frames = coded_frames(&source, file, stream);
    if frames.iter().all(|frame| frame.units == 1) {
        return None;
    }
    // The media reader gives a frame's picture for each of its units, one after the other: where each frame's first
    // is, the units of a frame told by its first one's time.
    let units: HashMap<i64, usize> = frames
        .iter()
        .filter_map(|frame| Some((frame.pts?, frame.units)))
        .collect();
    let mut entries = Vec::with_capacity(frames.len());
    let mut times = Vec::with_capacity(frames.len());
    let mut entry = 0usize;
    while let Some(time) = presented.get(entry) {
        let time = (*time)?;
        entries.push(i64::try_from(entry).ok()?);
        times.push(time);
        entry = entry.checked_add(*units.get(&time)?)?;
    }
    let rate = rate_of(&times)?;
    let mut info = media.info().clone();
    let video = info.video.as_mut()?;
    let counted = video.frame_rate;
    video.frame_rate = rate;
    info.duration = rate.tick_of(i64::try_from(entries.len()).ok()?);
    let frames = FieldPairs {
        media: media.clone(),
        info,
        rate,
        counted,
        entries,
    };
    Some((
        Arc::new(frames),
        times.into_iter().map(Some).collect::<Vec<_>>(),
    ))
}

/// A media source whose pictures are frames, over one that gives a picture for each of their fields
/// ([`read_as_frames`]). The sound is the source's own.
struct FieldPairs {
    media: Arc<dyn MediaSource>,
    info: MediaInfo,
    /// The frames' rate.
    rate: FrameRate,
    /// The rate the media reader spaces its pictures at.
    counted: FrameRate,
    /// The media reader's picture for each frame.
    entries: Vec<i64>,
}

impl FieldPairs {
    /// `request` in the media reader's count.
    fn counted(&self, mut request: FrameRequest) -> Result<FrameRequest, MediaError> {
        let frame = usize::try_from(self.rate.frame_at(request.time)).unwrap_or(0);
        let entry = self
            .entries
            .get(frame)
            .or_else(|| self.entries.last())
            .ok_or(MediaError::NoStream("video"))?;
        request.time = self.counted.tick_of(*entry);
        Ok(request)
    }
}

impl MediaSource for FieldPairs {
    fn info(&self) -> &MediaInfo {
        &self.info
    }

    fn video_frame(&self, req: FrameRequest) -> Result<Arc<VideoFrame>, MediaError> {
        self.media.video_frame(self.counted(req)?)
    }

    fn video_frame_unturned(&self, req: FrameRequest) -> Result<(Arc<VideoFrame>, u8), MediaError> {
        self.media.video_frame_unturned(self.counted(req)?)
    }

    fn audio(
        &self,
        start: i64,
        frames: usize,
        sample_rate: u32,
    ) -> Result<AudioBuffer, MediaError> {
        self.media.audio(start, frames, sample_rate)
    }

    fn audio_stream(
        &self,
        stream: usize,
        start: i64,
        frames: usize,
        sample_rate: u32,
    ) -> Result<AudioBuffer, MediaError> {
        self.media.audio_stream(stream, start, frames, sample_rate)
    }
}

/// Whether the transport stream at `path` has H.264 video whose fields are coded apart ([`coded_frames`]), by its head
/// alone, or the MP4, QuickTime or Matroska file a field in each sample (M6.778, [`crate::sample_fields`]). What DiscCraft made of such a file before M6.772 played at the wrong speed, so the names of its cached
/// transcodes say it (those of every other file stay as they were), and what it remembered of its length is asked
/// again. The answer is remembered while the file stays as it is.
#[must_use]
pub fn codes_fields_apart(path: &Path) -> bool {
    /// The most answers kept.
    const KEPT: usize = 10_000;
    static KNOWN: LazyLock<Mutex<HashMap<FileKey, bool>>> = LazyLock::new(Mutex::default);

    let Some(key) = FileKey::of(path) else {
        return false;
    };
    let known = |known: &Mutex<HashMap<FileKey, bool>>| known.lock().ok()?.get(&key).copied();
    if let Some(answer) = known(&KNOWN) {
        return answer;
    }
    let answer = crate::leading::head_of(path)
        .is_some_and(|head| head_codes_fields(&head).unwrap_or(false))
        || crate::sample_fields::are_in(path);
    if let Ok(mut known) = KNOWN.lock() {
        if known.len() >= KEPT {
            known.clear();
        }
        let _ = known.insert(key, answer);
    }
    answer
}

/// [`codes_fields_apart`] of a file's head: a picture of its H.264 stream there is a field. `None` when it is not a
/// transport stream of interlaced H.264.
fn head_codes_fields(head: &[u8]) -> Option<bool> {
    /// The programme's stream type of H.264 (ISO/IEC 13818-1 table 2-34).
    const H264: u8 = 0x1B;
    let (layout, streams) = crate::ts_streams::programme(head)?;
    let (_, pid) = streams.into_iter().find(|(kind, _)| *kind == H264)?;
    // The stream's bytes, its PES packets' headers left among them (no NAL unit starts in one).
    let mut video = Vec::new();
    for packet in crate::ts_streams::packets(head, layout) {
        if let Some((of, payload)) = crate::ts_streams::payload(packet)
            && of == pid
        {
            video.extend_from_slice(payload);
        }
    }
    let sps = h264_sps::first_in_annex_b(&video).filter(|sps| !sps.frame_mbs_only)?;
    let mut rest = video.as_slice();
    while let Some(at) = rest
        .array_windows()
        .position(|window| matches!(*window, [0, 0, 1, nal] if matches!(nal & 0x1F, 1 | 2 | 5)))
    {
        let slice = rest.get(at..)?;
        if h264_sps::picture_coding(slice, &sps).is_some_and(|coding| coding.field.is_some()) {
            return Some(true);
        }
        rest = slice.get(4..)?;
    }
    Some(false)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::{head_codes_fields, rate_of, second_fields, seconds_by_times};
    use crate::h264_sps::tests::{SPS_1080I, bits};
    use std::cell::Cell;

    /// A field or a frame of the test streams: which field it is, and its `frame_num`.
    type Coded = (Option<bool>, u32);

    /// The access unit of a picture (Annex B): a slice of the 1080i stream, after its parameter set when `first`.
    fn unit(first: bool, (field, frame_num): Coded) -> Vec<u8> {
        let mut data = Vec::new();
        if first {
            data.extend_from_slice(&[0, 0, 0, 1, 0x67]);
            data.extend_from_slice(&SPS_1080I);
        }
        let field = match field {
            None => "0",
            Some(false) => "1 0",
            Some(true) => "1 1",
        };
        data.extend_from_slice(&[0, 0, 0, 1, 0x41]);
        data.extend(bits(&format!("1 1 1 {:04b} {field} 1", frame_num % 16)));
        data.extend_from_slice(&[0xFF; 8]);
        data
    }

    /// [`second_fields`] of a stream of `pictures`, each with its time, and how many units were read for it.
    fn told(pictures: &[(Coded, Option<i64>)]) -> (Vec<bool>, usize) {
        let times: Vec<Option<i64>> = pictures.iter().map(|(_, time)| *time).collect();
        let read = Cell::new(0);
        let seconds = second_fields(&times, &|at| {
            read.set(read.get() + 1);
            Some(unit(at == 0, pictures.get(at)?.0))
        });
        (seconds, read.get())
    }

    const TOP: Option<bool> = Some(false);
    const BOTTOM: Option<bool> = Some(true);

    /// AVCHD and Encore: both fields in one PES packet, the second without a time (B frames shown before the frame
    /// decoded before them).
    #[test]
    fn a_second_field_without_a_time_goes_with_the_first() {
        let mut pictures = Vec::new();
        for (frame, shown) in [2, 0, 1, 5, 3, 4].into_iter().enumerate() {
            let number = u32::try_from(frame).unwrap();
            pictures.push(((TOP, number), Some(90_000 + shown * 3003)));
            pictures.push(((BOTTOM, number), None));
        }
        let (seconds, _) = told(&pictures);
        assert_eq!(seconds, [false, true].repeat(6));
    }

    /// Each field in a packet of its own, half a frame after the first; frames coded whole are among them; and only
    /// some units of a long stream are read.
    #[test]
    fn a_second_field_half_a_frame_later_goes_with_the_first() {
        let mut pictures = Vec::new();
        let mut expected = Vec::new();
        for frame in 0..2000_i64 {
            let number = u32::try_from(frame).unwrap();
            if frame % 7 == 3 {
                pictures.push(((None, number), Some(frame * 3003)));
                expected.push(false);
            } else {
                // The bottom field first.
                pictures.push(((BOTTOM, number), Some(frame * 3003)));
                pictures.push(((TOP, number), Some(frame * 3003 + 1501)));
                expected.extend([false, true]);
            }
        }
        let (seconds, read) = told(&pictures);
        assert_eq!(seconds, expected);
        assert!(read <= 80, "{read}");
    }

    /// M6.778: an MP4 that ffmpeg copied a transport stream to, whose second fields have no time: theirs is when they
    /// are decoded. All are pairs, and that is seen without reading every unit.
    #[test]
    fn second_fields_with_wrong_times_go_with_the_first() {
        let mut pictures = Vec::new();
        for group in 0..300_i64 {
            for (at, shown) in [3, 1, 2].into_iter().enumerate() {
                let decoded = group * 3 + i64::try_from(at).unwrap();
                let number = u32::try_from(decoded).unwrap();
                pictures.push(((TOP, number), Some((group * 3 + shown) * 3003)));
                pictures.push(((BOTTOM, number), Some(decoded * 3003 + 1501)));
            }
        }
        let (seconds, read) = told(&pictures);
        assert_eq!(seconds, [false, true].repeat(900));
        assert!(read <= 200, "{read}");
    }

    /// Frames coded whole (MBAFF, or progressive ones in an interlaced stream) stay single, also when only every
    /// other one has a time: the slice headers decide then.
    #[test]
    fn frames_stay_single() {
        let whole: Vec<(Coded, Option<i64>)> = (0..40_i64)
            .map(|frame| ((None, u32::try_from(frame).unwrap()), Some(frame * 3003)))
            .collect();
        assert!(!told(&whole).0.contains(&true));
        let sparse: Vec<(Coded, Option<i64>)> = whole
            .iter()
            .enumerate()
            .map(|(at, (coded, time))| (*coded, time.filter(|_| at % 2 == 0)))
            .collect();
        assert!(!told(&sparse).0.contains(&true));
        // Fields with a time every few frames only: told by their slices.
        let fields: Vec<(Coded, Option<i64>)> = (0..40_i64)
            .map(|at| {
                let field = if at % 2 == 0 { TOP } else { BOTTOM };
                let number = u32::try_from(at / 2).unwrap();
                ((field, number), (at % 8 == 0).then_some(at / 2 * 3003))
            })
            .collect();
        assert_eq!(told(&fields).0, [false, true].repeat(20));
    }

    #[test]
    fn a_lone_field_does_not_shift_the_ones_after_it() {
        // A frame's second field lost: the next one starts anew.
        let times = [
            Some(0),
            None,
            Some(3003),
            Some(6006),
            None,
            Some(9009),
            None,
        ];
        assert_eq!(
            seconds_by_times(&times, 3003.0),
            [false, true, false, false, true, false, true]
        );
        // A clock that jumps back, and a stream that starts without a time.
        let times = [None, None, Some(9000), None, Some(0), Some(1501)];
        assert_eq!(
            seconds_by_times(&times, 3003.0),
            [false, false, false, true, false, true]
        );
        assert!(seconds_by_times(&[], 3003.0).is_empty());
    }

    #[test]
    fn the_rate_is_the_most_common_distance() {
        let film: Vec<i64> = (0..100).map(|frame| frame * 375_375 / 100).collect();
        let rate = rate_of(&film).unwrap();
        assert_eq!((rate.num, rate.den), (24_000, 1001));
        // A gap (a recording paused) does not matter.
        let mut paused: Vec<i64> = (0..50).map(|frame| frame * 3600).collect();
        paused.extend((0..50).map(|frame| 900_000 + frame * 3600));
        let rate = rate_of(&paused).unwrap();
        assert_eq!((rate.num, rate.den), (25, 1));
        assert!(rate_of(&[0]).is_none());
        assert!(rate_of(&[0, 1, 2, 3]).is_none());
    }

    #[test]
    fn a_head_that_is_no_stream_is_not_coded_as_fields() {
        assert_eq!(head_codes_fields(&[]), None);
        assert_eq!(head_codes_fields(&[0x47; 188 * 8]), None);
    }
}
