//! H.264 coded as fields with a field in each sample of an MP4, QuickTime or Matroska file (M6.778, GitHub #68), as
//! ffmpeg copies an AVCHD camcorder's 1080i (`-c copy`) and other programs that do not put the two fields of a frame
//! together. The media reader counts each sample as a picture, so 25 frames a second were 50.
//!
//! The samples are put together as frames ([`crate::field_pairs`]), and decoded by craft-video's decoder
//! ([`crate::es_source`]) from the IDR pictures and the I pictures with their parameter set between them, of which such
//! a recording often has but one and all the others. The sound stays the media reader's.
//!
//! M6.1239: so is H.264 whose GOPs after the first open with a key picture that has leading pictures (an open GOP,
//! [`crate::open_gops::Leading`]), each leading picture from the key picture before it. The media reader starts at such
//! a key picture as at an IDR picture, decodes its leading pictures from there without the pictures they refer to, and
//! keeps them: once a picture after it had been asked for first, they were shown so.

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use craft_media::isobmff::{self, CodecConfig, Mp4File};
use craft_media::matroska::{self, Demuxer, MkvFile, OpenOptions};
use craft_media::{ByteSource, CodecId};
use filmcraft_frame::{AudioBuffer, VideoFrame};
use filmcraft_media::{FrameRequest, MediaError, MediaInfo, MediaSource};
use filmcraft_time::{TICKS_PER_SECOND, Tick};

use crate::coded_video::{annex_b, annex_b_head, avc_sets};
use crate::es_source::{Coded, EsSource, Units, frame_90k};
use crate::field_pairs::{near_rate, second_fields};
use crate::file_start::{self, matroska_ns, mp4_ns};
use crate::h264_sps::{self, Sps};
use crate::open_gops::Leading;

/// How many samples from the start on are looked at for the two fields of a frame.
const LOOKED_AT: usize = 60;
/// How many blocks of a Matroska file's video from the start on are looked through for an open GOP (M6.1239): ten
/// seconds and more at every rate, after the first key picture.
const LOOKED_THROUGH: usize = 900;
/// How many key pictures after the first are looked at for leading pictures in a Matroska file.
const KEYS_LOOKED_AT: usize = 3;
/// How much of a sample is read to see how its picture is coded: the NAL units before its first slice (parameter sets,
/// a broadcast's captions) and that one's header.
const HEAD: usize = 8 << 10;

/// Reads a Matroska file's header, and its blocks' places when `index` says so.
fn options(index: bool) -> OpenOptions {
    OpenOptions {
        index,
        verify_crc: false,
        index_limit: None,
    }
}

/// What a file's H.264 samples are looked at for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Look {
    /// The two fields of a frame in two samples (M6.778).
    Fields,
    /// A key picture after the first with leading pictures (M6.1239).
    OpenGops,
}

/// The configuration of an H.264 track whose frames may be coded as fields: its sequence parameter set, and how its
/// samples are made Annex B.
struct Config {
    sps: Sps,
    length_size: usize,
    sets: Vec<u8>,
}

impl Config {
    /// That of a track whose samples are looked at for `look`: one of frames only has no fields to look for.
    fn of(avc: &isobmff::AvcConfig, look: Look) -> Option<Self> {
        let sps = avc.sps.first()?;
        let sps = h264_sps::parse(sps.get(1..)?)
            .filter(|sps| look == Look::OpenGops || !sps.frame_mbs_only)?;
        let (length_size, sets) = avc_sets(avc)?;
        Some(Self {
            sps,
            length_size,
            sets,
        })
    }
}

/// An opened file.
enum File {
    Mp4(Box<Mp4File>),
    Matroska(Box<MkvFile>),
}

/// The samples of a file's H.264 track.
struct Samples {
    source: crate::read_trouble::ReadFile,
    file: File,
    track: usize,
    config: Config,
    /// When each is shown (90 kHz from the start of the file: negative when its edit hides it), in decoding order.
    times: Vec<i64>,
}

impl Samples {
    /// Those of the MP4 / QuickTime file `path`, when its track plays from its first picture on (M6.1239: and, looked at
    /// for open GOPs, when it has one after the first).
    fn of_mp4(path: &Path, look: Look) -> Option<Self> {
        let source = crate::read_trouble::open_file(path).ok()?;
        let file = isobmff::open(&source).ok()?;
        let track = file.track_of_kind(isobmff::TrackKind::Video)?;
        let info = file.tracks.get(track)?;
        let [entry] = info.entries.as_slice() else {
            return None;
        };
        let CodecConfig::Avc(avc) = &entry.codec else {
            return None;
        };
        let config = Config::of(avc, look)?;
        let cuts = info.edits.iter().filter(|edit| edit.media_time >= 0);
        if cuts.count() > 1 {
            return None;
        }
        let start = file_start::of_mp4(&file, track)?;
        let times = info
            .samples
            .iter()
            .map(|sample| {
                let time = sample.pts.checked_add(info.edit_offset)?;
                in_90k(mp4_ns(time, info.timescale)?.checked_sub(start)?)
            })
            .collect::<Option<Vec<i64>>>()?;
        let samples = Self {
            source,
            file: File::Mp4(Box::new(file)),
            track,
            config,
            times,
        };
        if look == Look::OpenGops {
            let mut leading = Leading::default();
            let open = (0..samples.times.len()).any(|sample| {
                leading.is_one(samples.times.get(sample).copied(), samples.is_key(sample))
            });
            if !open {
                return None;
            }
        }
        Some(samples)
    }

    /// Those of the Matroska file `path`, when it has two samples of one frame near its start (M6.1239: looked at for
    /// open GOPs, a leading picture of a key picture after the first).
    fn of_matroska(path: &Path, look: Look) -> Option<Self> {
        let open = || crate::read_trouble::open_file(path).ok();
        let mut demuxer = Demuxer::with_options(open()?, options(false)).ok()?;
        let track = demuxer.file().track_of_kind(matroska::TrackKind::Video)?;
        let info = demuxer.tracks().get(track)?;
        let matroska::Codec::Avc { avcc } = &info.codec else {
            return None;
        };
        // Compressed or encrypted frames are not read.
        if !info.encodings.is_empty() {
            return None;
        }
        let config = Config::of(&isobmff::AvcConfig::parse(avcc).ok()?, look)?;
        // The file's places are looked for (it is read through) only when it is such a file.
        let mut before: Option<h264_sps::PictureCoding> = None;
        let mut leading = Leading::default();
        let mut seen = 0;
        loop {
            let packet = demuxer.next_packet().ok()??;
            if packet.track != track {
                continue;
            }
            match look {
                Look::Fields => {
                    let data = annex_b(&packet.data, config.length_size, None)?;
                    let now = h264_sps::picture_coding(&data, &config.sps);
                    if matches!((before, now), (Some(first), Some(now)) if now.is_second_field_after(first))
                    {
                        break;
                    }
                    before = now;
                }
                Look::OpenGops => {
                    if leading.is_one(Some(packet.pts_ns), packet.keyframe) {
                        break;
                    }
                    if leading.keys() > KEYS_LOOKED_AT {
                        return None;
                    }
                }
            }
            seen += 1;
            let most = match look {
                Look::Fields => LOOKED_AT,
                Look::OpenGops => LOOKED_THROUGH,
            };
            if seen >= most {
                return None;
            }
        }
        let source = open()?;
        let file = matroska::open_with(&source, &options(true)).ok()?;
        let start = file_start::of_matroska(&file, track)?;
        let info = file.tracks.get(track)?;
        let times = info
            .samples
            .iter()
            .map(|sample| in_90k(matroska_ns(sample.pts, info.timebase)?.checked_sub(start)?))
            .collect::<Option<Vec<i64>>>()?;
        Some(Self {
            source,
            file: File::Matroska(Box::new(file)),
            track,
            config,
            times,
        })
    }

    fn of(path: &Path, look: Look) -> Option<Self> {
        let mut head = [0u8; 8];
        std::io::Read::read_exact(&mut crate::read_trouble::open_file(path).ok()?, &mut head)
            .ok()?;
        if head.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
            return Self::of_matroska(path, look);
        }
        // The boxes such a file starts with.
        matches!(
            head.get(4..),
            Some(b"ftyp" | b"moov" | b"mdat" | b"wide" | b"free" | b"skip")
        )
        .then(|| Self::of_mp4(path, look))?
    }

    /// Sample `sample`, its NAL units behind start codes.
    fn read(&self, sample: usize) -> std::io::Result<Vec<u8>> {
        let (data, is_key) = match &self.file {
            File::Mp4(file) => (
                file.read_sample(&self.source, self.track, sample)
                    .map_err(|error| std::io::Error::other(error.to_string()))?,
                self.is_key(sample),
            ),
            File::Matroska(file) => (
                file.read_sample(&self.source, self.track, sample)
                    .map_err(|error| std::io::Error::other(error.to_string()))?,
                self.is_key(sample),
            ),
        };
        let sets = (is_key || sample == 0).then(|| self.config.sets.clone());
        annex_b(&data, self.config.length_size, sets)
            .ok_or_else(|| std::io::ErrorKind::InvalidData.into())
    }

    /// The start of sample `sample` as [`Self::read`] gives it, enough of it to see how its picture is coded.
    fn head(&self, sample: usize) -> Option<Vec<u8>> {
        let (at, size) = match &self.file {
            File::Mp4(file) => {
                let sample = file.tracks.get(self.track)?.samples.get(sample)?;
                (sample.offset, usize::try_from(sample.size).ok()?)
            }
            // A block's frame can be laced or have its header taken off: the reader puts it together.
            File::Matroska(_) => return self.read(sample).ok(),
        };
        let mut data = vec![0; size.min(HEAD)];
        self.source.read_at(at, &mut data).ok()?;
        let sets = self.is_key(sample) || sample == 0;
        let mut out = if sets {
            self.config.sets.clone()
        } else {
            Vec::new()
        };
        annex_b_head(&data, self.config.length_size, &mut out);
        Some(out)
    }

    /// Whether the file says the sample is a key picture.
    fn is_key(&self, sample: usize) -> bool {
        match &self.file {
            File::Mp4(file) => file
                .tracks
                .get(self.track)
                .and_then(|track| track.samples.get(sample))
                .is_some_and(|sample| sample.is_sync),
            File::Matroska(file) => file
                .tracks
                .get(self.track)
                .and_then(|track| track.samples.get(sample))
                .is_some_and(|sample| sample.keyframe),
        }
    }
}

/// Nanoseconds in 90 kHz (the nearest).
fn in_90k(ns: i64) -> Option<i64> {
    let time = i128::from(ns)
        .checked_mul(9)?
        .checked_add(50_000)?
        .div_euclid(100_000);
    i64::try_from(time).ok()
}

/// The samples as frames: for each its first sample and how many it is.
struct Frames {
    samples: Samples,
    frames: Vec<(usize, usize)>,
    /// For each frame whether a player can start at it: 0 not looked at yet, 1 no, 2 yes.
    starts: Vec<AtomicU8>,
}

impl Frames {
    /// The frames of `path`'s samples when some are two samples (M6.1239: or, looked at for open GOPs, when it has one
    /// after the first); `None` for any other file, and for one whose times do not say the order of its frames (several
    /// with the same one: ffmpeg, copying such a Matroska file once more).
    fn of(path: &Path, look: Look) -> Option<Self> {
        let samples = Samples::of(path, look)?;
        let times: Vec<Option<i64>> = samples.times.iter().copied().map(Some).collect();
        let seconds = second_fields(&times, &|sample| samples.head(sample));
        if look == Look::Fields && !seconds.contains(&true) {
            return None;
        }
        let mut frames: Vec<(usize, usize)> = Vec::with_capacity(times.len());
        for sample in 0..times.len() {
            let second = seconds.get(sample).copied().unwrap_or(false);
            match frames.last_mut().filter(|_| second) {
                Some(frame) => frame.1 += 1,
                None => frames.push((sample, 1)),
            }
        }
        let starts = frames
            .iter()
            .map(|(sample, _)| {
                AtomicU8::new(match (samples.is_key(*sample), look) {
                    (true, _) => 2,
                    // A file with open GOPs says which its key pictures are.
                    (false, Look::OpenGops) => 1,
                    (false, Look::Fields) => 0,
                })
            })
            .collect();
        let frames = Self {
            samples,
            frames,
            starts,
        };
        let shown = frames.shown();
        let in_order = shown.array_windows().all(|[one, next]| one.0 < next.0);
        in_order.then_some(frames)
    }

    /// The frames in the order they are shown: each one's time and number.
    fn shown(&self) -> Vec<(i64, usize)> {
        let mut shown: Vec<(i64, usize)> = self
            .frames
            .iter()
            .enumerate()
            .filter_map(|(number, (sample, _))| Some((*self.samples.times.get(*sample)?, number)))
            .collect();
        shown.sort_unstable();
        shown
    }
}

impl Units for Frames {
    fn read(&self, frame: usize) -> std::io::Result<Vec<u8>> {
        let &(sample, count) = self
            .frames
            .get(frame)
            .ok_or(std::io::ErrorKind::UnexpectedEof)?;
        let mut data = Vec::new();
        for sample in sample..sample.saturating_add(count) {
            data.extend(self.samples.read(sample)?);
        }
        Ok(data)
    }

    fn starts_at(&self, frame: usize) -> bool {
        let Some(known) = self.starts.get(frame) else {
            return false;
        };
        match known.load(Ordering::Relaxed) {
            0 => {
                let starts = self
                    .read(frame)
                    .is_ok_and(|data| h264_sps::opens_a_gop(&data));
                known.store(if starts { 2 } else { 1 }, Ordering::Relaxed);
                starts
            }
            known => known == 2,
        }
    }
}

/// `media`, which the media reader opened from the MP4, QuickTime or Matroska file `path`, read in frames when its
/// H.264 has a field in each sample (M6.1239: and each leading picture from the key picture before it when its GOPs
/// after the first are open); as it is otherwise.
pub(crate) fn read_as_frames(
    name: &str,
    path: &Path,
    media: Arc<dyn MediaSource>,
) -> Arc<dyn MediaSource> {
    let is_h264 = media
        .info()
        .video
        .as_ref()
        .is_some_and(|video| video.codec.contains("264") || video.codec.contains("AVC"));
    if !is_h264 {
        return media;
    }
    let look = if are_in(path) {
        Look::Fields
    } else if has_open_gops(path) {
        Look::OpenGops
    } else {
        return media;
    };
    in_frames(name, path, &media, look).unwrap_or(media)
}

fn in_frames(
    name: &str,
    path: &Path,
    media: &Arc<dyn MediaSource>,
    look: Look,
) -> Option<Arc<dyn MediaSource>> {
    let frames = Frames::of(path, look)?;
    let shown = frames.shown();
    let (first, last) = (shown.first()?.0, shown.last()?.0);
    let apart = last.checked_sub(first)? as f64 / shown.len().checked_sub(1)?.max(1) as f64;
    let rate = near_rate(apart, 20.0, |_| true)?;
    let times: Vec<i64> = shown.iter().map(|(time, _)| *time).collect();
    let mut at_frame = vec![0; shown.len()];
    let mut placed = Vec::with_capacity(shown.len());
    let mut end = 0;
    for (place, (_, frame)) in crate::open_gops::placed(&times, rate)
        .into_iter()
        .zip(&shown)
    {
        let time = frame_90k(place, (rate.num, rate.den));
        *at_frame.get_mut(*frame)? = time;
        placed.push((time, *frame));
        end = end.max(frame_90k(place.saturating_add(1), (rate.num, rate.den)));
    }
    let pictures = EsSource::new(
        name,
        Coded {
            codec: CodecId::H264,
            container: "",
            length: fs::metadata(path).ok()?.len(),
            units: Box::new(frames),
            times: at_frame,
            shown: placed,
            first: 0,
            skips_damage: false,
        },
    )
    .ok()?;
    let mut info = media.info().clone();
    info.video.as_mut()?.frame_rate = rate;
    let ticks = |time: i64| Tick(time.saturating_mul(TICKS_PER_SECOND / 90_000));
    // ffmpeg writes a wrong time for the last field of a file it copies, too.
    info.duration = info.duration.max(ticks(first.saturating_add(end)));
    Some(Arc::new(InFrames {
        info,
        pictures,
        starts: ticks(first),
        media: media.clone(),
    }))
}

/// A file whose pictures are decoded here in frames, and whose sound is the media reader's.
struct InFrames {
    info: MediaInfo,
    pictures: EsSource,
    /// When the first picture is shown: before the file's start when its edit hides it.
    starts: Tick,
    media: Arc<dyn MediaSource>,
}

impl MediaSource for InFrames {
    fn info(&self) -> &MediaInfo {
        &self.info
    }

    fn video_frame(&self, mut req: FrameRequest) -> Result<Arc<VideoFrame>, MediaError> {
        req.time = Tick(req.time.0.saturating_sub(self.starts.0).max(0));
        self.pictures.video_frame(req)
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

/// Whether `path` is an MP4, QuickTime or Matroska file whose H.264 has a field in each sample. What was made of such a
/// file before M6.778 is made again. The answer is remembered.
#[must_use]
pub fn are_in(path: &Path) -> bool {
    const FACT: &str = "field samples";
    if let Some(known) = crate::media_cache::fact(FACT, path) {
        return known == "1";
    }
    let answer = Frames::of(path, Look::Fields).is_some();
    crate::media_cache::remember(FACT, path, if answer { "1" } else { "0" });
    answer
}

/// Whether `path` is an MP4, QuickTime or Matroska file whose H.264 has a GOP after the first that opens with a key
/// picture with leading pictures (M6.1239). The answer is remembered.
fn has_open_gops(path: &Path) -> bool {
    const FACT: &str = "open gops";
    if let Some(known) = crate::media_cache::fact(FACT, path) {
        return known == "1";
    }
    let answer = Samples::of(path, Look::OpenGops).is_some();
    crate::media_cache::remember(FACT, path, if answer { "1" } else { "0" });
    answer
}

#[cfg(test)]
mod tests {
    use super::in_90k;

    #[test]
    fn nanoseconds_are_the_nearest_tick() {
        assert_eq!(in_90k(1_000_000_000), Some(90_000));
        // 1/29.97 s is 3003 ticks, written in whole nanoseconds or milliseconds.
        assert_eq!(in_90k(33_366_666), Some(3003));
        assert_eq!(in_90k(33_000_000), Some(2970));
        assert_eq!(in_90k(-20_000_000), Some(-1800));
    }
}
