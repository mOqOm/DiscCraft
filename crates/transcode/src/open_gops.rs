//! H.264 in a transport stream read from the GOPs that open with an I picture (M6.774, GitHub #68).
//!
//! The media reader starts to decode at IDR pictures only. Many recordings have none but the first: a camcorder's
//! AVCHD opens its other GOPs with an I picture after which the B pictures before it are shown, and so do broadcasts,
//! whose recordings often have none at all. Such a file could not be opened when it starts later than its IDR picture
//! ("no random-access picture"), and a jump into a long one was decoded from its start: seconds, then minutes.
//!
//! Here the pictures of such a stream are decoded by craft-video's decoder ([`crate::es_source`]) from the last I
//! picture a player can start at ([`h264_sps::opens_a_gop`]: its sequence parameter set is with it) at or before the
//! one asked for; the ones after it in display order are the same as decoded from the stream's start. Which pictures
//! those are is looked up as they are needed, going back from the picture asked for, so opening a long recording does
//! not read it all again. The sound stays the media reader's when it opened the file, and is taken out of the stream
//! otherwise ([`crate::ts_audio`]).
//!
//! M6.776: recordings joined end to end ([`crate::ts_clock`]) are read here too, whatever their video: each starts at
//! its first picture a player can start at, the one before it shown until then. M6.777: and so are streams with
//! pictures missing in the middle, or damaged ([`crate::lost_pictures`]).
//!
//! M6.1239: and H.264 whose GOPs after the first open with a key picture that has leading pictures (an open GOP: B
//! pictures shown before it that refer to the GOP before it, [`Leading`]). The media reader starts at such a key
//! picture as at an IDR picture, decodes its leading pictures from there without the pictures they refer to, and keeps
//! them: once a picture after it had been asked for first (a thumbnail, a jump in the monitor), the leading pictures
//! were shown so, also to a conversion that read the file in order afterwards with the same reader. Here a leading
//! picture is always decoded from the key picture before it ([`EsSource`]).

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use craft_media::CodecId;
use craft_media::mpegts::{Codec, File, Kind};
use filmcraft_codecs::MpegSource;
use filmcraft_frame::{AudioBuffer, VideoFrame};
use filmcraft_media::{FrameRequest, MediaError, MediaInfo, MediaKind, MediaSource};
use filmcraft_time::FrameRate;

use crate::es_source::{Coded, EsSource, Units, frame_90k};
use crate::field_pairs::{CodedFrame, coded_frames, rate_of};
use crate::{TranscodeError, h264_sps};

/// How far apart (90 kHz) IDR pictures may be before the GOPs between them are looked for.
const KEYS_APART: i64 = 2 * 90_000 + 9_000;
/// How many frames after an IDR picture (or the start) the next I picture a player can start at is looked for: ten
/// seconds and more at every rate.
const LOOKED_THROUGH: usize = 900;
/// How many stretches without an IDR picture are looked through before the media reader is left to read the file.
const STRETCHES: usize = 3;
/// How many pictures after a key picture are looked at for its leading pictures (H.264 has no more B pictures in a row).
const LEADING: usize = 16;

/// An MPEG-2 sequence header's start code (ISO/IEC 13818-2 6.2.2.1).
const SEQUENCE_HEADER: [u8; 4] = [0, 0, 1, 0xb3];

/// The index of the file's units: the media reader's, or one made here.
enum Index {
    Media(Arc<MpegSource>),
    Own(Arc<File>),
}

impl Index {
    fn file(&self) -> Option<&File> {
        match self {
            Self::Media(media) => media.file(),
            Self::Own(file) => Some(file),
        }
    }
}

/// The frames of a transport stream's video, read where its index says.
struct TsFrames {
    source: crate::read_trouble::ReadFile,
    index: Index,
    stream: usize,
    codec: CodecId,
    frames: Vec<CodedFrame>,
    /// For each frame whether a player can start at it: 0 not looked at yet, 1 no, 2 yes.
    starts: Vec<AtomicU8>,
}

impl TsFrames {
    fn new(source: crate::read_trouble::ReadFile, index: Index) -> Option<Self> {
        let file = index.file()?;
        let stream = file.find(Kind::Video, |codec| {
            matches!(
                codec,
                Codec::H264 | Codec::Hevc | Codec::Mpeg2Video | Codec::Mpeg1Video
            )
        })?;
        let codec = match file.streams.get(stream)?.codec {
            Codec::Hevc => CodecId::Hevc,
            Codec::Mpeg2Video | Codec::Mpeg1Video => CodecId::Mpeg2Video,
            _ => CodecId::H264,
        };
        let frames = coded_frames(&source, file, stream);
        let starts = frames
            .iter()
            .map(|frame| {
                AtomicU8::new(match codec {
                    CodecId::H264 if frame.key => 2,
                    CodecId::H264 => 0,
                    // An I picture without its sequence header is found out when it is looked at.
                    CodecId::Mpeg2Video if frame.key => 0,
                    _ if frame.key => 2,
                    _ => 1,
                })
            })
            .collect();
        Some(Self {
            source,
            index,
            stream,
            codec,
            frames,
            starts,
        })
    }

    /// The first frame of `range` a player can start at.
    fn first_start(&self, mut range: std::ops::Range<usize>) -> Option<usize> {
        range.find(|frame| self.starts_at(*frame))
    }

    /// The frames that are shown (in order: each one's time, 90 kHz, and its number in decoding order), of recordings
    /// that start at the units `starts`: of each, those from its first picture to start at on, decoded and shown.
    fn shown(&self, starts: &[usize]) -> Option<Vec<(i64, usize)>> {
        let recordings: Vec<(usize, Option<(usize, i64)>)> = starts
            .iter()
            .enumerate()
            .map(|(number, unit)| {
                let frame = |unit: usize| self.frames.partition_point(|frame| frame.unit < unit);
                let start = frame(*unit);
                let end = starts
                    .get(number.saturating_add(1))
                    .map_or(self.frames.len(), |next| frame(*next));
                let first = self.first_start(start..end);
                let time = first.and_then(|first| self.frames.get(first)?.pts);
                (start, first.zip(time))
            })
            .collect();
        let mut shown = shown_order(&self.frames)?;
        shown.retain(|(time, frame)| {
            let at = recordings
                .partition_point(|(start, _)| start <= frame)
                .saturating_sub(1);
            matches!(recordings.get(at), Some((_, Some((first, start)))) if frame >= first && time >= start)
        });
        Some(shown)
    }

    /// Whether the media reader would start far from some pictures: somewhere IDR pictures are more than
    /// [`KEYS_APART`] apart, with an I picture to start at between them.
    fn is_wanted(&self) -> bool {
        let mut keys: Vec<usize> = (0..self.frames.len())
            .filter(|frame| self.frames.get(*frame).is_some_and(|frame| frame.key))
            .collect();
        // From the start to the first one, and from the last one to the end.
        if keys.first() != Some(&0) {
            keys.insert(0, 0);
        }
        keys.push(self.frames.len());
        let time = |frame: usize| self.frames.get(frame).and_then(|frame| frame.pts);
        keys.array_windows::<2>()
            .filter(|&&[from, to]| {
                matches!((time(from), time(to.saturating_sub(1))), (Some(start), Some(end))
                    if end.saturating_sub(start) > KEYS_APART)
            })
            .take(STRETCHES)
            .any(|&[from, to]| {
                // The very first frame counts when it is no IDR picture.
                let first = if self.frames.get(from).is_some_and(|frame| frame.key) {
                    from.saturating_add(1)
                } else {
                    from
                };
                self.first_start(first..to.min(first.saturating_add(LOOKED_THROUGH)))
                    .is_some()
            })
    }
}

impl TsFrames {
    /// Whether a GOP after the first opens with a key picture that has leading pictures (M6.1239).
    fn has_leading_pictures(&self) -> bool {
        let mut leading = Leading::default();
        self.frames
            .iter()
            .any(|frame| leading.is_one(frame.pts, frame.key))
    }

    /// Whether pictures are missing or damaged (M6.777).
    fn is_broken(&self) -> bool {
        self.index.file().is_some_and(|file| {
            file.streams.get(self.stream).is_some_and(|stream| {
                crate::lost_pictures::are_in(file, &stream.codec, &self.frames)
            })
        })
    }
}

impl Units for TsFrames {
    fn read(&self, frame: usize) -> std::io::Result<Vec<u8>> {
        let (Some(frame), Some(file)) = (self.frames.get(frame), self.index.file()) else {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        };
        let mut data = Vec::new();
        for unit in frame.unit..frame.unit.saturating_add(frame.units) {
            let bytes = file
                .read_unit(&self.source, self.stream, unit)
                .map_err(|error| std::io::Error::other(error.to_string()))?;
            data.extend_from_slice(&bytes);
        }
        Ok(data)
    }

    fn starts_at(&self, frame: usize) -> bool {
        let Some(known) = self.starts.get(frame) else {
            return false;
        };
        match known.load(Ordering::Relaxed) {
            0 => {
                let starts = self.read(frame).is_ok_and(|data| match self.codec {
                    CodecId::H264 => h264_sps::opens_a_gop(&data),
                    _ => data.windows(4).any(|code| code == SEQUENCE_HEADER),
                });
                known.store(if starts { 2 } else { 1 }, Ordering::Relaxed);
                starts
            }
            known => known == 2,
        }
    }
}

/// Looks for the leading pictures of the key pictures after the first one, picture after picture in decoding order
/// (M6.1239): pictures after a key picture that are shown before it, and so refer to the GOP before it (an open GOP).
/// Those of the first key picture are not looked for: nothing comes before them (a recording that starts in the middle
/// of a GOP).
#[derive(Default)]
pub(crate) struct Leading {
    /// How many key pictures came.
    keys: usize,
    /// When the last key picture after the first is shown, and how many pictures came after it.
    key: Option<(i64, usize)>,
}

impl Leading {
    /// Whether the picture shown at `time` (`key`: a key picture), the next in decoding order, is a leading picture of
    /// a key picture after the first.
    pub(crate) fn is_one(&mut self, time: Option<i64>, key: bool) -> bool {
        if key {
            self.keys = self.keys.saturating_add(1);
            self.key = time.filter(|_| self.keys > 1).map(|time| (time, 0));
            return false;
        }
        match (&mut self.key, time) {
            (Some((shown, after)), Some(time)) if *after < LEADING => {
                *after += 1;
                time < *shown
            }
            _ => false,
        }
    }

    /// How many key pictures came.
    pub(crate) fn keys(&self) -> usize {
        self.keys
    }
}

/// The frames (decoding order) in the order they are shown, by their times: each one's time (90 kHz) and its number. A
/// frame without a time is left out: the rest of one whose start was lost; `None` when that is more than one in ten (a
/// stream that says the times of some of its pictures only).
fn shown_order(frames: &[CodedFrame]) -> Option<Vec<(i64, usize)>> {
    let mut order: Vec<(i64, usize)> = frames
        .iter()
        .enumerate()
        .filter_map(|(at, frame)| Some((frame.pts?, at)))
        .collect();
    if (frames.len() - order.len()).saturating_mul(10) > frames.len() {
        return None;
    }
    order.sort_unstable();
    Some(order)
}

/// Which frame each of the times (90 kHz, in order) is, at `rate` from the first one: one frame after the other, but
/// later where pictures are lost.
pub(crate) fn placed(times: &[i64], rate: FrameRate) -> Vec<i64> {
    let start = times.first().copied().unwrap_or(0);
    let ticks = i128::from(rate.den.max(1)) * 90_000;
    let mut next = 0_i64;
    times
        .iter()
        .map(|time| {
            let frames = i128::from(time.saturating_sub(start)) * i128::from(rate.num);
            let frame = i64::try_from((frames + ticks / 2).div_euclid(ticks)).unwrap_or(i64::MAX);
            let frame = frame.max(next);
            next = frame.saturating_add(1);
            frame
        })
        .collect()
}

/// What a file is read as: the media source, and when each of its frames is shown (90 kHz, in the order they are shown).
pub(crate) type Read = (Arc<dyn MediaSource>, Vec<Option<i64>>);

/// The pictures of `frames`, of recordings that start at the units `starts`, as a media source without sound, and the
/// time of each (90 kHz), in order.
fn pictures(
    name: &str,
    length: u64,
    frames: TsFrames,
    starts: &[usize],
) -> Result<(EsSource, Vec<i64>), TranscodeError> {
    let unread = |what: &str| TranscodeError::Decode(format!("{name}: {what}"));
    let shown = frames
        .shown(starts)
        .ok_or_else(|| unread("pictures without a time"))?;
    let first = shown
        .iter()
        .map(|(_, at)| *at)
        .min()
        .ok_or_else(|| unread("no picture to start at in the video stream"))?;
    let times: Vec<i64> = shown.iter().map(|(time, _)| *time).collect();
    let rate = rate_of(&times).ok_or_else(|| unread("pictures at no known rate"))?;
    // MPEG-2's are shown one frame apart here, as the media reader shows them: their real times (film on a disc, lost
    // pictures) are its timeline's ([`crate::source`]). The ones that are not shown go before the first, where nothing
    // asks for them.
    let codec = frames.codec;
    let places: Vec<i64> = match codec {
        CodecId::Mpeg2Video => (0_i64..).take(shown.len()).collect(),
        _ => placed(&times, rate),
    };
    let mut at_frame = vec![-1; frames.frames.len()];
    for (place, (_, at)) in places.into_iter().zip(&shown) {
        if let Some(slot) = at_frame.get_mut(*at) {
            *slot = frame_90k(place, (rate.num, rate.den));
        }
    }
    let shown = shown
        .iter()
        .filter_map(|(_, at)| Some((*at_frame.get(*at)?, *at)))
        .collect();
    let source = EsSource::new(
        name,
        Coded {
            codec,
            container: "MPEG-TS",
            length,
            units: Box::new(frames),
            times: at_frame,
            shown,
            first,
            // A broadcast's lost packets: the pictures around a damaged one are still shown.
            skips_damage: true,
        },
    )?;
    Ok((source, times))
}

/// `media`, a transport stream the media reader opened (`path` the file), with its H.264 pictures read from every
/// GOP's I picture, when IDR pictures are far apart in it, or its GOPs after the first open with a key picture that
/// has leading pictures (M6.1239), or pictures are missing in it or damaged (M6.777, HEVC's too); `None` when that is
/// not so, or the pictures have no times.
pub(crate) fn with_open_gops(name: &str, media: &Arc<MpegSource>, path: &Path) -> Option<Read> {
    let source = crate::read_trouble::open_file(path).ok()?;
    let frames = TsFrames::new(source, Index::Media(media.clone()))?;
    let is_wanted = match frames.codec {
        CodecId::H264 => frames.is_wanted() || frames.has_leading_pictures() || frames.is_broken(),
        CodecId::Hevc => frames.is_broken(),
        _ => false,
    };
    if !is_wanted {
        return None;
    }
    let length = fs::metadata(path).ok()?.len();
    let (pictures, times) = pictures(name, length, frames, &[0]).ok()?;
    let ours = pictures.info();
    let mut info = media.info().clone();
    info.duration = ours.duration;
    if let (Some(video), Some(own)) = (info.video.as_mut(), ours.video.as_ref()) {
        video.frame_rate = own.frame_rate;
    }
    // The media reader's sound counts from the first picture it shows: the same one, unless the stream starts in the
    // middle of a GOP and has its first IDR picture later.
    let same_start = media.video_pts().first().copied().flatten() == times.first().copied();
    let sound = if same_start {
        let media: Arc<dyn MediaSource> = media.clone();
        (0..info.audio_streams.len())
            .map(|stream| Sound {
                media: media.clone(),
                stream,
            })
            .collect()
    } else {
        taken_out(path, &times, &mut info)
    };
    Some(read(pictures, info, sound, times))
}

/// The transport stream `path`, which the media reader cannot open (or would mix up: recordings joined end to end),
/// with its pictures read from every GOP's I picture, and its index; `None` when it is not such a stream, or has no
/// picture to start at.
pub(crate) fn open(name: &str, path: &Path) -> Option<(Read, Arc<File>)> {
    let (source, file) = crate::ts_index::opened(path)?;
    let frames = TsFrames::new(source, Index::Own(file.clone()))?;
    let mpeg1 = file
        .streams
        .get(frames.stream)
        .is_some_and(|stream| matches!(stream.codec, Codec::Mpeg1Video));
    let length = fs::metadata(path).ok()?.len();
    let joints = crate::ts_index::joints(path);
    let starts: Vec<usize> = std::iter::once(0).chain(joints.iter().copied()).collect();
    let (pictures, times) = pictures(name, length, frames, &starts).ok()?;
    let mut info = pictures.info().clone();
    // M6.1500: MPEG-1 named as the media reader names it, for its chroma ([`crate::chroma_between`]).
    if mpeg1 && let Some(video) = info.video.as_mut() {
        "MPEG-1 Video".clone_into(&mut video.codec);
    }
    let sound = taken_out(path, &times, &mut info);
    Some((read(pictures, info, sound, times), file))
}

/// The sound streams of `path` taken out of it, counted from the first of the pictures shown at `times`; `info`'s are
/// made theirs.
fn taken_out(path: &Path, times: &[i64], info: &mut MediaInfo) -> Vec<Sound> {
    info.audio_streams.clear();
    let first = times.first().copied().unwrap_or(0);
    crate::ts_audio::all_placed(path, first)
        .into_iter()
        .filter_map(|sound| {
            info.audio_streams
                .push(sound.info().audio_streams.first()?.clone());
            Some(Sound {
                media: Arc::new(sound),
                stream: 0,
            })
        })
        .collect()
}

fn read(pictures: EsSource, mut info: MediaInfo, sound: Vec<Sound>, times: Vec<i64>) -> Read {
    info.kind = MediaKind::Movie;
    (
        Arc::new(OpenGops {
            pictures,
            info,
            sound,
        }),
        times.into_iter().map(Some).collect(),
    )
}

/// A sound stream beside the pictures.
struct Sound {
    media: Arc<dyn MediaSource>,
    /// Its number in `media`.
    stream: usize,
}

/// A transport stream whose pictures are decoded here, and whose sound comes from elsewhere.
struct OpenGops {
    pictures: EsSource,
    info: MediaInfo,
    sound: Vec<Sound>,
}

impl MediaSource for OpenGops {
    fn info(&self) -> &MediaInfo {
        &self.info
    }

    fn video_frame(&self, req: FrameRequest) -> Result<Arc<VideoFrame>, MediaError> {
        self.pictures.video_frame(req)
    }

    fn audio(
        &self,
        start: i64,
        frames: usize,
        sample_rate: u32,
    ) -> Result<AudioBuffer, MediaError> {
        self.audio_stream(0, start, frames, sample_rate)
    }

    fn audio_stream(
        &self,
        stream: usize,
        start: i64,
        frames: usize,
        sample_rate: u32,
    ) -> Result<AudioBuffer, MediaError> {
        let sound = self
            .sound
            .get(stream)
            .ok_or(MediaError::NoStream("audio"))?;
        sound
            .media
            .audio_stream(sound.stream, start, frames, sample_rate)
    }
}

#[cfg(test)]
mod tests {
    use super::{Leading, placed, shown_order};
    use crate::field_pairs::CodedFrame;
    use filmcraft_time::FrameRate;

    fn order(times: &[Option<i64>]) -> Option<Vec<usize>> {
        let frames: Vec<CodedFrame> = times
            .iter()
            .enumerate()
            .map(|(unit, pts)| CodedFrame {
                unit,
                units: 1,
                size: 0,
                pts: *pts,
                dts: None,
                key: unit == 0,
            })
            .collect();
        let shown = shown_order(&frames)?;
        assert!(shown.is_sorted());
        Some(shown.into_iter().map(|(_, at)| at).collect())
    }

    #[test]
    fn frames_are_shown_by_their_times() {
        // I0 B-2 B-1 P3 B1 B2, 3600 a frame.
        let times = [10_800, 3600, 7200, 21_600, 14_400, 18_000].map(Some);
        assert_eq!(order(&times), Some(vec![1, 2, 0, 4, 5, 3]));
        assert_eq!(order(&[]), Some(Vec::new()));
    }

    #[test]
    fn a_few_frames_without_a_time_are_left_out() {
        let without = |lost: std::ops::Range<usize>| {
            let times: Vec<Option<i64>> = (0..20)
                .map(|frame| Some(frame * 3600))
                .zip(0..)
                .map(|(time, frame)| time.filter(|_| !lost.contains(&frame)))
                .collect();
            order(&times)
        };
        let left = (0..20).filter(|frame| !(3..5).contains(frame)).collect();
        assert_eq!(without(3..5), Some(left));
        assert_eq!(without(3..6), None);
    }

    /// M6.776: frames are where their times put them: one after the other, and later where some are lost.
    #[test]
    fn lost_frames_leave_their_time() {
        let film = FrameRate {
            num: 24_000,
            den: 1001,
        };
        let times: Vec<i64> = (0..5000)
            .map(|frame| 777 + (frame * 15_015 + 2) / 4)
            .collect();
        assert_eq!(placed(&times, film), (0..5000).collect::<Vec<_>>());
        let pal = FrameRate { num: 25, den: 1 };
        assert_eq!(
            placed(&[0, 3600, 7200, 18_000, 21_600], pal),
            [0, 1, 2, 5, 6]
        );
        // Two pictures at one time stay two frames.
        assert_eq!(placed(&[0, 3600, 3600, 7200, 14_400], pal), [0, 1, 2, 3, 4]);
        assert_eq!(placed(&[], pal), Vec::<i64>::new());
    }

    /// M6.1239: the leading pictures of a key picture after the first are those after it in decoding order that are shown
    /// before it; not the B pictures of a GOP shown before the P picture after them, nor those of the first key picture.
    #[test]
    fn leading_pictures_are_shown_before_a_later_key_picture() {
        let leading = |pictures: &[(i64, bool)]| {
            let mut leading = Leading::default();
            pictures
                .iter()
                .any(|(time, key)| leading.is_one(Some(*time), *key))
        };
        // Decoding order, a frame a step: I0 P3 B1 B2 P6 B4 B5, then I9 B7 B8 (open) or I9 P12 B10 B11 (closed).
        let gop = [
            (0, true),
            (3, false),
            (1, false),
            (2, false),
            (6, false),
            (4, false),
            (5, false),
        ];
        let open = [gop.as_slice(), &[(9, true), (7, false), (8, false)]].concat();
        let closed = [
            gop.as_slice(),
            &[(9, true), (12, false), (10, false), (11, false)],
        ]
        .concat();
        assert!(leading(&open));
        assert!(!leading(&closed));
        assert!(!leading(&gop));
        // A recording that starts with the leading pictures of its first key picture.
        assert!(!leading(&[
            (9, true),
            (7, false),
            (8, false),
            (12, false),
            (10, false)
        ]));
        let mut keys = Leading::default();
        for (time, key) in open {
            let _ = keys.is_one(Some(time), key);
        }
        assert_eq!(keys.keys(), 2);
    }
}
