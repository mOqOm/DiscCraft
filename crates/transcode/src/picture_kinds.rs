//! M6.993: of what kind the pictures of an MPEG-2 stream are, as its sequence headers say: one that goes on a disc as it is
//! has pictures of one kind from its start to its end, also when it is made of several recordings.
//!
//! M6.994: and where a file's pictures change on the way ([`other_kinds`]), though its clock runs on: a broadcast that goes from
//! 4:3 to 16:9, or from a program in HD to one in SD, or recordings a tool has put together. What goes on a disc was told by
//! the first pictures alone.
//!
//! M6.1503: every key picture of an MP4 or Matroska file is looked at (1,024 of them were, and a part of a few seconds in a
//! recording of hours was not seen between two), and the window does not wait for it ([`crate::NoWait`]): it is looked at on a
//! thread of its own ([`look_at_kinds`]). Of a three-hour MP4 file of 21,600 key pictures, on this PC's NVMe disk: 0.16
//! seconds when the file is in the memory, 3.0 seconds when it is not (0.04 and 0.37 for the 1,024); a Matroska file is read
//! through for its index all the same (1.0 and 6.2 seconds).

use std::collections::HashMap;
use std::io::Read;
use std::path::Path;
use std::sync::{Arc, Mutex};

use craft_media::isobmff::{self, AvcConfig, CodecConfig};
use craft_media::matroska::{self, OpenOptions};
use craft_media::mpegts::{Codec, File as Index, Kind as Stream, StreamId};
use disccraft_psmux::es::mpeg2v::FrameCounter;
use filmcraft_media::reader::SharedReader;

use crate::h264_sps::{self, Sps};
use crate::kinds_seen::{Of, Seen};
use crate::long_groups::{self, LongGroups, Picture};
use crate::media_cache::FileKey;
use crate::own_source::Shared;

/// What the pictures after a sequence header are (ISO/IEC 13818-2 6.2.2.1 and 6.2.2.3): their size, shape, rate, scan and
/// color sampling, and the profile. The bit rate, the buffer, the level and the matrices may change from one sequence to
/// the next on a disc, as its clips' do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mpeg2Kind {
    size: (u16, u16),
    /// The codes of the aspect ratio and of the frame rate.
    shape_and_rate: u8,
    /// The profile and the size's highest bits of the sequence extension, with its progressive_sequence and chroma_format;
    /// `None` for MPEG-1 video, which has none.
    extension: Option<[u8; 3]>,
}

impl Mpeg2Kind {
    /// The kind that the first sequence header in `bytes` says; `None` without one.
    #[must_use]
    pub fn first_in(bytes: &[u8]) -> Option<Self> {
        let start = |from: usize| {
            let rest = bytes.get(from..)?;
            let at = rest.windows(3).position(|code| code == [0, 0, 1])?;
            from.checked_add(at)?.checked_add(3)
        };
        let mut at = start(0)?;
        while bytes.get(at) != Some(&0xB3) {
            at = start(at)?;
        }
        let header = *bytes.get(at.checked_add(1)?..)?.first_chunk::<4>()?;
        // (Its matrices hold no zero byte.)
        let next = start(at)?;
        let extension = match *bytes.get(next..)? {
            [0xB5, first, second, third, ..] if first >> 4 == 1 => Some([first, second, third]),
            [] | [0xB5] | [0xB5, _] | [0xB5, _, _] => return None,
            _ => None,
        };
        let [wide, both, high, codes] = header;
        Some(Self {
            size: (
                u16::from(wide) << 4 | u16::from(both >> 4),
                u16::from(both & 0x0F) << 8 | u16::from(high),
            ),
            shape_and_rate: codes,
            // extension_start_code_identifier, the escape bit and the profile, the level, progressive_sequence,
            // chroma_format, the size's higher bits.
            extension: extension
                .map(|[first, second, third]| [first & 0x0F, second & 0x0F, third & 0xE0]),
        })
    }
}

/// What the pictures from a key picture on are.
pub(crate) enum Kind {
    Mpeg2(Mpeg2Kind),
    H264(Box<Sps>),
}

impl Kind {
    /// Whether a disc's video can go on with pictures of the kind `next`.
    pub(crate) fn goes_on_with(&self, next: &Self) -> bool {
        match (self, next) {
            (Self::Mpeg2(own), Self::Mpeg2(next)) => own == next,
            (Self::H264(own), Self::H264(next)) => own.goes_on_with(next),
            _ => false,
        }
    }
}

/// How many key pictures of a program or transport stream whose index does not say where its pictures change
/// ([`crate::kinds_seen`]) are looked at for another kind (and the ones around each change): one every ten seconds of three
/// hours. Each one is read whole there. (M6.1503: an MP4 or Matroska file's are all looked at, the start of each.)
const LOOKS: usize = 1024;
/// How many of the first key pictures are tried for the first kind.
const FIRST_LOOKS: usize = 8;

/// The parts of a video whose pictures are of another kind than its first ones: from when to when (seconds). `times` are its
/// key pictures', in order; `kind` says what starts at one of them, `None` when it does not say (as before, then). `looks` of
/// them are looked at, evenly spread, and the ones between two that differ (all of them: `usize::MAX`).
fn parts(times: &[f64], kind: &dyn Fn(usize) -> Option<Kind>, looks: usize) -> Vec<(f64, f64)> {
    let Some(last) = times.len().checked_sub(1) else {
        return Vec::new();
    };
    let Some((start, first)) = (0..=last)
        .take(FIRST_LOOKS)
        .find_map(|key| Some((key, kind(key)?)))
    else {
        return Vec::new();
    };
    let is_other = |key: usize| kind(key).map(|found| !first.goes_on_with(&found));
    let mut parts = Vec::new();
    let mut from = None;
    let mut before = (start, false);
    let looks = looks.min(last);
    for look in 1..=looks {
        let key = last.saturating_mul(look) / looks;
        if key <= before.0 {
            continue;
        }
        let Some(now) = is_other(key) else {
            continue;
        };
        if now != before.1 {
            let (mut low, mut high) = (before.0, key);
            while high.saturating_sub(low) > 1 {
                let middle = low.midpoint(high);
                if is_other(middle) == Some(now) {
                    high = middle;
                } else {
                    low = middle;
                }
            }
            let at = times.get(high).copied().unwrap_or_default();
            match from.take() {
                Some(from) => parts.push((from, at)),
                None => from = Some(at),
            }
        }
        before = (key, now);
    }
    parts.extend(from.map(|from| (from, f64::INFINITY)));
    parts
}

/// What a file's index, and a look at some of its pictures, tell of its video: the parts of another kind ([`parts`]), and the
/// GOPs longer than a second ([`crate::long_groups`]).
type Found = (Vec<(f64, f64)>, LongGroups);

/// The video stream of the index `file` that is looked at.
fn video_of(file: &Index) -> Option<usize> {
    file.find(Stream::Video, |codec| {
        // (MPEG-2 in an MPEG-1 system stream, as `ffmpeg -c copy` to a .mpg makes it, is listed as MPEG-1.)
        matches!(codec, Codec::Mpeg1Video | Codec::Mpeg2Video | Codec::H264)
    })
}

/// M6.1410: [`parts`] of the video of the index `file`, from where the reading that made it saw the kind of its pictures
/// change ([`crate::kinds_seen`]): each change at the first picture after the one before it with the time stamp of its
/// packet, which `as_clocked` (the same index with the times the file states) has. `None` when they cannot be placed among
/// its pictures, or none were seen: its key pictures are looked at then. Of recordings joined one after the other
/// (`is_joined`), whose clocks may say the same times again, only times said once are placed.
pub(crate) fn parts_seen(
    file: &Index,
    as_clocked: &Index,
    seen: &Seen,
    is_joined: bool,
) -> Option<Vec<(f64, f64)>> {
    /// The time stamps' bits (ISO/IEC 13818-1 2.4.3.7).
    const STAMPS: i64 = 1 << 33;
    let index = video_of(file)?;
    let stream = file.streams.get(index)?;
    let stated = as_clocked.streams.get(index)?;
    let of = match stream.id {
        StreamId::Pid(pid) => Of::Pid(pid),
        StreamId::Ps { stream_id, .. } => Of::Ps(stream_id),
        #[allow(unreachable_patterns)]
        _ => return None,
    };
    let changes = seen.get(&of)?.as_ref()?;
    if is_joined {
        let mut said = std::collections::HashMap::<i64, u32>::new();
        for pts in stated.units.iter().filter_map(|unit| unit.pts) {
            let times = said.entry(pts.rem_euclid(STAMPS)).or_default();
            *times = times.saturating_add(1);
        }
        let is_once = |pts: &i64| said.get(&pts.rem_euclid(STAMPS)) == Some(&1);
        if !changes.iter().all(|(pts, _, _)| is_once(pts)) {
            return None;
        }
    }
    let start = stream.units.iter().filter_map(|unit| unit.pts).min()?;
    // (The key pictures [`of_stream`] looks at.)
    let is_key = |unit: &craft_media::mpegts::Unit| {
        unit.key && unit.picture.is_none_or(|picture| picture.sequence_header)
    };
    let mut from = 0_usize;
    let mut placed = Vec::with_capacity(changes.len());
    for (pts, after, kind) in changes {
        let is_its = |unit: &craft_media::mpegts::Unit| {
            unit.pts
                .is_some_and(|own| own.rem_euclid(STAMPS) == pts.rem_euclid(STAMPS))
        };
        let found = from.saturating_add(stated.units.get(from..)?.iter().position(is_its)?);
        let units = stated.units.get(from..)?;
        let at = found.saturating_sub(from);
        from = if *after {
            from.saturating_add(at.saturating_add(units.get(at..)?.iter().position(is_key)?))
        } else {
            from.saturating_add(units.get(..=at)?.iter().rposition(is_key)?)
        };
        let time = stream.units.get(from)?.pts?.checked_sub(start)? as f64 / 90_000.0;
        placed.push((time, kind));
    }
    let ((_, first), rest) = placed.split_first()?;
    let mut parts = Vec::new();
    let mut since = None;
    for (time, kind) in rest {
        if first.goes_on_with(kind) == since.is_some() {
            match since.take() {
                Some(since) => parts.push((since, *time)),
                None => since = Some(*time),
            }
        }
    }
    parts.extend(since.map(|since| (since, f64::INFINITY)));
    Some(parts)
}

/// Those of a program or transport stream.
fn of_stream(path: &Path) -> Option<Found> {
    let (source, file) = crate::ts_index::opened(path)?;
    let index = video_of(&file)?;
    let stream = file.streams.get(index)?;
    let start = stream.units.iter().filter_map(|unit| unit.pts).min()?;
    let (keys, times): (Vec<usize>, Vec<f64>) = stream
        .units
        .iter()
        .enumerate()
        .filter(|(_, unit)| unit.key && unit.picture.is_none_or(|picture| picture.sequence_header))
        .filter_map(|(number, unit)| {
            Some((number, unit.pts?.checked_sub(start)? as f64 / 90_000.0))
        })
        .unzip();
    let is_h264 = stream.codec == Codec::H264;
    let read = |unit: usize| file.read_unit(&source, index, unit).ok();
    // M6.1410: as the reading that made the index saw them, all of them; else as some of the key pictures say.
    let others = crate::ts_index::kinds_seen(path).map_or_else(
        || {
            let kind = |key: usize| {
                let unit = read(*keys.get(key)?)?;
                if is_h264 {
                    Some(Kind::H264(Box::new(h264_sps::first_in_annex_b(&unit)?)))
                } else {
                    Mpeg2Kind::first_in(&unit).map(Kind::Mpeg2)
                }
            };
            parts(&times, &kind, LOOKS)
        },
        |seen| seen.to_vec(),
    );
    let pictures: Option<Vec<Picture>> = stream
        .units
        .iter()
        .map(|unit| {
            Some(Picture {
                time: unit.pts?.checked_sub(start)? as f64 / 90_000.0,
                size: unit.size,
                key: unit.key,
            })
        })
        .collect();
    let first = keys.first().and_then(|key| read(*key)).unwrap_or_default();
    let stated = if is_h264 {
        h264_sps::payload_in_annex_b(&first).and_then(h264_sps::max_rate)
    } else {
        long_groups::mpeg2_rate(&first)
    };
    let opens = |unit: usize| read(unit).is_some_and(|unit| h264_sps::opens_a_gop(&unit));
    // (Where a picture does not say when it is shown, nothing is known of their length.)
    let long = long_groups::of_pictures(
        &pictures.unwrap_or_default(),
        stated,
        is_h264.then_some(&opens),
    );
    Some((others, long))
}

/// [`parts`] of an MPEG-2 (or MPEG-1) stream whose bytes are seen one after the other ([`crate::mpeg2_groups`]): all of its
/// sequence headers are looked at.
#[derive(Default)]
pub(crate) struct Changes {
    /// The sequence header being read (from its start code on), and the frames shown before it.
    header: Option<(Vec<u8>, u64)>,
    /// What the first pictures are, and how long a frame is (seconds).
    first: Option<(Mpeg2Kind, f64)>,
    parts: Vec<(f64, f64)>,
    /// Where the part of another kind began that is being read.
    from: Option<f64>,
}

/// More of a sequence header's bytes than one with its matrices and its extension has.
const HEADER: usize = 192;

impl Changes {
    /// M6.1448: whether [`Self::see`] does nothing with the bytes that end no start code (none of a sequence header is
    /// wanted), so that those [`FrameCounter::quiet`] tells of can be passed over at once.
    pub(crate) fn quiet(&self) -> bool {
        self.header
            .as_ref()
            .is_none_or(|(bytes, _)| bytes.len() >= HEADER)
    }

    /// Takes the stream's next byte, which `counter` has taken and has ended the start code `code` with.
    pub(crate) fn see(&mut self, byte: u8, code: Option<u8>, counter: &FrameCounter) {
        if code == Some(0xB3) && self.header.is_none() {
            self.header = Some((vec![0, 0, 1], counter.frames()));
        }
        let Some((bytes, _)) = &mut self.header else {
            return;
        };
        if bytes.len() < HEADER {
            bytes.push(byte);
        }
        // The pictures begin: a GOP header or a picture follows.
        if matches!(code, Some(0x00 | 0xB8))
            && let Some((bytes, frames)) = self.header.take()
            && let Some(kind) = Mpeg2Kind::first_in(&bytes)
        {
            self.kind(kind, frames, counter);
        }
    }

    /// The pictures after `frames` frames are of `kind`.
    fn kind(&mut self, kind: Mpeg2Kind, frames: u64, counter: &FrameCounter) {
        let Some((first, seconds)) = self.first else {
            // (27 MHz units; a frame rate that does not exist has no times.)
            let frame = counter.frame_duration().unwrap_or(0);
            self.first = Some((kind, frame as f64 / 27e6));
            return;
        };
        if seconds > 0.0 && (kind != first) != self.from.is_some() {
            let at = frames as f64 * seconds;
            match self.from.take() {
                Some(from) => self.parts.push((from, at)),
                None => self.from = Some(at),
            }
        }
    }

    /// The parts of another kind than the first pictures, the stream having ended.
    pub(crate) fn parts(mut self) -> Vec<(f64, f64)> {
        self.parts
            .extend(self.from.map(|from| (from, f64::INFINITY)));
        self.parts
    }

    /// Those of the whole of `stream`.
    fn of(mut stream: impl Read) -> Option<Vec<(f64, f64)>> {
        let (mut counter, mut changes) = (FrameCounter::default(), Self::default());
        let mut buffer = vec![0_u8; 1 << 20];
        loop {
            let read = match stream.read(&mut buffer) {
                Ok(0) => return Some(changes.parts()),
                Ok(read) => read,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => return None,
            };
            let mut rest = buffer.get(..read)?;
            while let Some((&byte, after)) = rest.split_first() {
                // M6.1448: the bytes between the start codes at once.
                let quiet = if changes.quiet() {
                    counter.quiet(rest)
                } else {
                    0
                };
                if let Some((passed, left)) = rest.split_at_checked(quiet).filter(|_| quiet > 0) {
                    counter.pass(passed);
                    rest = left;
                    continue;
                }
                rest = after;
                let code = counter.feed(byte);
                changes.see(byte, code, &counter);
            }
        }
    }
}

/// The first sequence parameter set in a picture of an MP4 or Matroska file whose first bytes are `bytes` (NAL units, each
/// after its length in `length_size` bytes): mostly there is none, the track's configuration has it.
fn sps_in(mut bytes: &[u8], length_size: usize) -> Option<Sps> {
    while let Some((length, rest)) = bytes.split_at_checked(length_size.max(1)) {
        let length = length
            .iter()
            .fold(0_usize, |length, byte| length << 8 | usize::from(*byte));
        let unit = rest.get(..length.min(rest.len()))?;
        if unit.first()? & 0x1F == 7 {
            return h264_sps::parse(unit.get(1..)?);
        }
        bytes = rest.get(length..)?;
    }
    None
}

/// A picture of an MP4 or Matroska file: when it is shown (nanoseconds on the file's clock), where it is, its bytes, and
/// whether it is a key picture.
type Sample = (i64, u64, u32, bool);
/// The H.264 video of such a file: its configuration, and its pictures.
type Samples = (AvcConfig, Vec<Sample>);

/// The video of the MP4 or QuickTime file in `reader`, and when the file starts.
fn in_mp4(reader: &SharedReader) -> Option<(Samples, i64)> {
    use crate::file_start::{mp4_ns, of_mp4};
    let file = isobmff::open(Shared::new(reader)).ok()?;
    let number = file.track_of_kind(isobmff::TrackKind::Video)?;
    let track = file.tracks.get(number)?;
    let Some(CodecConfig::Avc(config)) = track.codec() else {
        return None;
    };
    let samples = track.samples.iter().filter_map(|sample| {
        let time = mp4_ns(sample.pts.checked_add(track.edit_offset)?, track.timescale)?;
        Some((time, sample.offset, sample.size, sample.is_sync))
    });
    let samples = (config.clone(), samples.collect());
    Some((samples, of_mp4(&file, number)?))
}

/// [`in_mp4`] of a Matroska file.
fn in_matroska(reader: &SharedReader, whole: &Path) -> Option<(Samples, i64)> {
    use crate::file_start::{matroska_ns, of_matroska};
    let opened = |index: bool| {
        let options = OpenOptions {
            index,
            verify_crc: false,
            index_limit: None,
        };
        matroska::open_with(Shared::of(reader, Some(whole)), &options).ok()
    };
    let config = |file: &matroska::MkvFile| {
        let track = file
            .tracks
            .get(file.track_of_kind(matroska::TrackKind::Video)?)?;
        match &track.codec {
            matroska::Codec::Avc { avcc } if track.stripped_header().is_none() => {
                AvcConfig::parse(avcc).ok()
            }
            _ => None,
        }
    };
    // (Any other is not read through for its index.)
    let config = config(&opened(false)?)?;
    let file = opened(true)?;
    let number = file.track_of_kind(matroska::TrackKind::Video)?;
    let track = file.tracks.get(number)?;
    let samples = track.samples.iter().filter_map(|sample| {
        let time = matroska_ns(sample.pts, track.timebase)?;
        Some((time, sample.offset, sample.size, sample.keyframe))
    });
    let samples = (config, samples.collect());
    Some((samples, of_matroska(&file, number)?))
}

/// What is found of the H.264 of an MP4 or Matroska file.
fn of_samples(path: &Path, is_matroska: bool) -> Option<Found> {
    /// The bytes of a picture its parameter sets are in.
    const HEAD: usize = 1024;
    /// Those its first slice's header is in, behind what a broadcast puts before it.
    const TO_SLICE: usize = 8 << 10;
    let reader: SharedReader = Arc::new(crate::read_trouble::file_reader(path).ok()?);
    let ((config, samples), start) = if is_matroska {
        in_matroska(&reader, path)?
    } else {
        in_mp4(&reader)?
    };
    let sets = config.sps.first()?.get(1..)?;
    let first = h264_sps::parse(sets)?;
    let pictures: Vec<Picture> = samples
        .iter()
        .map(|(time, _, size, key)| Picture {
            time: time.saturating_sub(start) as f64 / 1e9,
            size: *size,
            key: *key,
        })
        .collect();
    let keys = pictures.iter().enumerate().filter(|(_, own)| own.key);
    let (keys, times): (Vec<usize>, Vec<f64>) =
        keys.map(|(number, own)| (number, own.time)).unzip();
    let length_size = usize::from(config.length_size);
    let head = |number: usize, length: usize| {
        let (_, at, size, _) = *samples.get(number)?;
        crate::avi::read(&reader, at, length.min(size as usize))
    };
    let kind = |key: usize| {
        let own = sps_in(&head(*keys.get(key)?, HEAD)?, length_size);
        own.or_else(|| (key == 0).then_some(first))
            .map(|sps| Kind::H264(Box::new(sps)))
    };
    // M6.1503: all of them.
    let others = parts(&times, &kind, usize::MAX);
    let opens = |number: usize| {
        head(number, TO_SLICE).is_some_and(|head| {
            let mut units = Vec::new();
            crate::coded_video::annex_b_head(&head, length_size, &mut units);
            h264_sps::opens_a_gop(&units)
        })
    };
    let long = long_groups::of_pictures(&pictures, h264_sps::max_rate(sets), Some(&opens));
    Some((others, long))
}

/// [`other_kinds`] and [`crate::long_groups`], looked up in the file.
fn look(path: &Path) -> Option<Found> {
    if crate::ts_probe::looks_like_ts(path) || crate::ts_probe::looks_like_ps(path) {
        return of_stream(path);
    }
    let mut head = [0_u8; 8];
    crate::read_trouble::open_file(path)
        .ok()?
        .read_exact(&mut head)
        .ok()?;
    match head {
        // (One without GOPs, whose reading for those told nothing.)
        [0, 0, 1, 0xB3, ..] => Some((
            Changes::of(crate::read_trouble::open_file(path).ok()?)?,
            LongGroups::default(),
        )),
        [0x1A, 0x45, 0xDF, 0xA3, ..] => of_samples(path, true),
        [_, _, _, _, b'f', b't', b'y', b'p'] => of_samples(path, false),
        _ => None,
    }
}

/// [`look`], with what it finds remembered. M6.1779: unless the file changed meanwhile ([`crate::media_cache::Before`]: a
/// recording still being written).
pub(crate) fn look_and_remember(path: &Path) -> (Vec<(f64, f64)>, Arc<LongGroups>) {
    let before = crate::media_cache::Before::of(path);
    let (parts, long) = look(path).unwrap_or_default();
    if !before.still(path) {
        return (parts, Arc::new(long));
    }
    crate::media_cache::remember(fact_of(path), path, &text(&parts));
    (parts, long_groups::remember(path, long))
}

/// The remembered fact where a file's pictures are of another kind. (M6.1503: "2", every key picture of an MP4 or Matroska
/// file looked at: one looked at before is looked at again.)
const FACT: &str = "other pictures 2";

/// M6.1772: that of a program or transport stream: what the versions before remembered of one was what some of its key
/// pictures said (in each run with the media cache, the reading of its index saw nothing: [`crate::kinds_seen`]). It is
/// looked at again, once ([`crate::ts_index::kinds_seen`] reads the file through for it).
const STREAM_FACT: &str = "other pictures 3";

/// The fact of `path`'s: [`STREAM_FACT`] or [`FACT`].
fn fact_of(path: &Path) -> &'static str {
    if crate::ts_probe::looks_like_ts(path) || crate::ts_probe::looks_like_ps(path) {
        STREAM_FACT
    } else {
        FACT
    }
}

/// M6.1503: whether what [`look`] finds of `path`, which is not known, is not waited for by this thread ([`crate::NoWait`]:
/// the window's): it is looked for on a thread of its own then ([`look_at_kinds`]), and [`crate::not_waited`] counts it. Its
/// askers take it as going on as it is (nothing of another kind, no long GOPs), as of H.264 that a Blu-ray may take as it is
/// (M6.1367), and ask again. (An edit is not put off for it, [`crate::PutOff`]: what an edit makes does not follow from it,
/// only what the project's check, estimate and transcode status say, which wait for it.)
pub(crate) fn not_waited_for(path: &Path) -> bool {
    if crate::waits_for_answers() || !look_at_kinds(path) {
        return false;
    }
    crate::note_not_waited();
    true
}

/// M6.1503: begins looking at the video of `path` ([`other_kinds`], [`crate::long_groups`]) on a thread of its own, when what
/// it finds is not known (`crate::warming` is true of the file meanwhile); whether it is being looked at. An MPEG-2 elementary
/// stream's is found as its GOPs are read ([`crate::read_groups_ahead`]).
#[must_use]
pub fn look_at_kinds(path: &Path) -> bool {
    if crate::media_cache::fact(fact_of(path), path).is_some()
        || crate::mpeg2_groups::is_elementary(path)
    {
        return false;
    }
    crate::media_cache::find_fact(path, fact_of(path), |path| {
        let _ = look_and_remember(path);
    })
}

/// M6.1503: whether the video of `path` is being looked at ([`look_at_kinds`]).
#[must_use]
pub fn looking_at_kinds(path: &Path) -> bool {
    crate::media_cache::finding(path, fact_of(path))
}

/// M6.1503: whether that of any file is ([`looking_at_kinds`]): the window looks again shortly.
#[must_use]
pub fn looking_at_any_kinds() -> bool {
    crate::media_cache::finding_any(FACT) || crate::media_cache::finding_any(STREAM_FACT)
}

/// `parts` as a fact's text, and back.
pub(crate) fn text(parts: &[(f64, f64)]) -> String {
    let parts = parts.iter().map(|(from, to)| format!("{from} {to}"));
    parts.collect::<Vec<_>>().join(",")
}

pub(crate) fn parts_in(text: &str) -> Option<Vec<(f64, f64)>> {
    let part = |part: &str| {
        let (from, to) = part.split_once(' ')?;
        Some((from.parse().ok()?, to.parse().ok()?))
    };
    text.split(',')
        .filter(|part| !part.is_empty())
        .map(part)
        .collect()
}

type Known = HashMap<FileKey, Arc<[(f64, f64)]>>;
static KNOWN: Mutex<Option<Known>> = Mutex::new(None);

/// The parts of the MPEG-2 or H.264 video of `path` whose pictures are of another size, shape, rate or scan than its first
/// ones, from when to when (seconds from the first picture shown; infinite: to the end). Empty for nearly every file, and for
/// one that cannot be looked into. The answer is remembered. M6.1503: empty on a thread that does not wait
/// ([`crate::NoWait`]) until it is known ([`not_waited_for`]).
#[must_use]
pub fn other_kinds(path: &Path) -> Arc<[(f64, f64)]> {
    let Some(key) = FileKey::of(path) else {
        return Arc::from([]);
    };
    let known = KNOWN
        .lock()
        .ok()
        .and_then(|known| known.as_ref()?.get(&key).cloned());
    if let Some(known) = known {
        return known;
    }
    // M6.1399: not read here while its GOPs are, for an edit that is put off (that read finds this too).
    if crate::mpeg2_groups::put_off_for(path) {
        return Arc::from([]);
    }
    // (An elementary stream is read through for its GOPs, which tells this too, M6.1033.)
    let groups = crate::mpeg2_groups::is_elementary(path)
        .then(|| crate::mpeg2_groups::groups(path))
        .flatten();
    let parts = match groups {
        Some(groups) => Arc::clone(&groups.others),
        None => {
            match crate::media_cache::fact(fact_of(path), path).and_then(|text| parts_in(&text)) {
                Some(remembered) => Arc::from(remembered),
                None if not_waited_for(path) => return Arc::from([]),
                None => Arc::from(look_and_remember(path).0),
            }
        }
    };
    if let Ok(mut known) = KNOWN.lock() {
        let _ = known
            .get_or_insert_default()
            .insert(key, Arc::clone(&parts));
    }
    parts
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing)]

    use super::{Changes, Kind, LOOKS, Mpeg2Kind, parts, parts_in, sps_in, text};

    /// A sequence header of `size`, `codes` (aspect ratio and frame rate) and `bits` (its bit rate), with the extension
    /// bytes `extension`.
    fn header(size: (u16, u16), codes: u8, bits: u8, extension: Option<[u8; 3]>) -> Vec<u8> {
        let [high, low] = (size.0 << 4 | size.1 >> 8).to_be_bytes();
        let mut bytes = vec![0xAA, 0, 0, 1, 0xB3, high, low, size.1 as u8, codes];
        bytes.extend([bits, 0, 0x20, 0]);
        if let Some(extension) = extension {
            bytes.extend([0, 0, 1, 0xB5]);
            bytes.extend(extension);
            bytes.extend([0, 0]);
        }
        bytes.extend([0, 0, 1, 0xB8, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0]);
        bytes
    }

    #[test]
    fn only_what_may_not_change_makes_another_kind() {
        let main = Some([0x14, 0x82, 0x00]);
        let of = |bytes: Vec<u8>| Mpeg2Kind::first_in(&bytes);
        let first = of(header((720, 576), 0x23, 10, main));
        assert!(first.is_some());
        // Another bit rate and level.
        assert_eq!(first, of(header((720, 576), 0x23, 99, main)));
        assert_eq!(
            first,
            of(header((720, 576), 0x23, 10, Some([0x14, 0x42, 0x00])))
        );
        // Another size, shape, rate, scan, sampling and profile, and MPEG-1 video.
        for other in [
            header((704, 576), 0x23, 10, main),
            header((720, 288), 0x23, 10, main),
            header((720, 576), 0x33, 10, main),
            header((720, 576), 0x24, 10, main),
            header((720, 576), 0x23, 10, Some([0x14, 0x8A, 0x00])),
            header((720, 576), 0x23, 10, Some([0x14, 0x84, 0x00])),
            header((720, 576), 0x23, 10, Some([0x15, 0x82, 0x00])),
            header((720, 576), 0x23, 10, None),
        ] {
            assert_ne!(first, of(other));
        }
        // Wherever it is; none, or one that is cut off.
        let whole = header((720, 576), 0x23, 10, main);
        let behind = [&[0, 0, 1, 0x05, 7, 7, 7], &whole[..]].concat();
        assert_eq!(first, of(behind));
        for length in 0..whole.len() {
            let _ = of(whole[..length].to_vec());
        }
        assert_eq!(of(whole[..14].to_vec()), None);
        assert_eq!(of(vec![0; 64]), None);
    }

    /// Where the pictures change is found to the group, also in a long file; a group that does not say its kind is as the one
    /// before it.
    #[test]
    fn the_parts_of_another_kind_are_found() {
        let of = |codes: u8| {
            let bytes = header((720, 576), codes, 10, None);
            Mpeg2Kind::first_in(&bytes).map(Kind::Mpeg2)
        };
        let found = |count: usize, others: &[(usize, usize)], silent: usize| {
            let times: Vec<f64> = (0..count).map(|key| key as f64 / 2.0).collect();
            let kind = |key: usize| {
                let other = others.iter().any(|(from, to)| (*from..*to).contains(&key));
                (silent == 0 || key % silent != 1).then(|| of(if other { 0x33 } else { 0x23 }))?
            };
            parts(&times, &kind, LOOKS)
        };
        assert_eq!(found(0, &[], 0), []);
        assert_eq!(found(1, &[], 0), []);
        assert_eq!(found(7_000, &[], 0), []);
        assert_eq!(found(40, &[(10, 12)], 0), [(5.0, 6.0)]);
        assert_eq!(
            found(7_000, &[(1_234, 2_000), (6_998, 7_000)], 0),
            [(617.0, 1_000.0), (3_499.0, f64::INFINITY)]
        );
        // The first group is of a program that ends there.
        assert_eq!(found(7_000, &[(1, 7_000)], 0), [(0.5, f64::INFINITY)]);
        assert_eq!(found(40, &[(11, 12)], 5), []);
        assert_eq!(found(40, &[(11, 20)], 5), [(6.0, 10.0)]);
        // M6.1503: two key pictures between two of the 1,024 looked at, and all of them looked at.
        let times: Vec<f64> = (0..7_000).map(|key| key as f64 / 2.0).collect();
        let kind = |key: usize| {
            of(if (3_419..3_421).contains(&key) {
                0x33
            } else {
                0x23
            })
        };
        assert_eq!(parts(&times, &kind, LOOKS), []);
        assert_eq!(parts(&times, &kind, usize::MAX), [(1_709.5, 1_710.5)]);
        for parts in [vec![], vec![(0.5, 2.0), (1_000.25, f64::INFINITY)]] {
            assert_eq!(parts_in(&text(&parts)), Some(parts));
        }
        assert_eq!(parts_in("1"), None);
        // NAL units behind lengths, also cut off and wrong.
        assert!(sps_in(&[0, 0, 0, 2, 9, 0x10, 0, 0, 0, 1, 0x65], 4).is_none());
        assert!(sps_in(&[0xFF; 64], 4).is_none() && sps_in(&[0; 64], 4).is_none());
        assert!(sps_in(&[0, 0, 0, 9, 0x67], 4).is_none() && sps_in(&[], 0).is_none());
    }

    #[test]
    fn an_elementary_stream_is_read_whole() {
        // Parts of a sequence header with an aspect ratio (at 25 fps), a GOP header and a number of pictures.
        let read = |parts: &[(u8, usize)], extension: Option<[u8; 3]>| {
            let parts = parts.iter().flat_map(|(shape, frames)| {
                let mut bytes = header((720, 576), shape << 4 | 3, 10, extension);
                bytes.extend([0, 0, 1, 0, 0, 0x0F, 0xFF, 0xF8].repeat(frames - 1));
                bytes
            });
            Changes::of(&parts.skip(1).collect::<Vec<_>>()[..]).unwrap_or_default()
        };
        // (A progressive sequence.)
        let found = |parts: &[(u8, usize)]| read(parts, Some([0x14, 0x88, 0]));
        assert_eq!(found(&[(2, 12), (2, 50)]), []);
        assert_eq!(found(&[(2, 12), (2, 13), (3, 50)]), [(1.0, f64::INFINITY)]);
        assert_eq!(
            found(&[(2, 25), (3, 1), (3, 24), (2, 5), (3, 5)]),
            [(1.0, 2.0), (2.2, f64::INFINITY)]
        );
        // MPEG-1 has no extension.
        assert_eq!(read(&[(8, 25), (3, 25)], None), [(1.0, f64::INFINITY)]);
        assert_eq!(Changes::of(&[0_u8; 0][..]), Some(vec![]));
        // (A frame rate that does not exist.)
        let none = Changes::of(&[0, 0, 1, 0xB3, 0, 0, 1, 0][..]);
        assert_eq!(none, Some(vec![]));
    }

    /// M6.1448: the slices after the pictures, passed over at once, change nothing of the parts found, in whatever pieces
    /// the stream is read.
    #[test]
    fn slices_change_nothing_of_the_parts() {
        let read = |slice: &[u8]| {
            let parts = [(2_u8, 12_usize), (3, 13), (2, 5)]
                .iter()
                .flat_map(|(shape, frames)| {
                    let mut bytes = header((720, 576), shape << 4 | 3, 10, Some([0x14, 0x88, 0]));
                    for _ in 1..*frames {
                        bytes.extend([0, 0, 1, 0, 0, 0x0F, 0xFF, 0xF8]);
                        bytes.extend(slice);
                    }
                    bytes
                });
            parts.skip(1).collect::<Vec<_>>()
        };
        let slice: Vec<u8> = [0, 0, 1, 1]
            .into_iter()
            .chain([0, 1, 1, 0, 7, 1].repeat(3_000))
            .collect();
        let bare = Changes::of(&read(&[])[..]);
        assert!(
            bare.as_ref().is_some_and(|parts| parts.len() == 1),
            "{bare:?}"
        );
        let sliced = read(&slice);
        assert_eq!(Changes::of(&sliced[..]), bare);
        // (Read a byte, and seven bytes, at a time.)
        struct Pieces<'a>(&'a [u8], usize);
        impl std::io::Read for Pieces<'_> {
            fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
                let size = self.1.min(buffer.len()).min(self.0.len());
                let (some, rest) = self.0.split_at(size);
                buffer[..size].copy_from_slice(some);
                self.0 = rest;
                Ok(size)
            }
        }
        for piece in [1, 7] {
            assert_eq!(
                Changes::of(Pieces(&sliced, piece)),
                bare,
                "in pieces of {piece}"
            );
        }
    }

    /// A file is asked for its GOPs first, which tell of the changes too; one that has none is read for them alone.
    #[test]
    fn a_stream_with_or_without_gops_tells_its_changes() -> Result<(), Box<dyn std::error::Error>> {
        let dir = disccraft_test_support::TempDir::new("changing-streams")?;
        for group in [&[0, 0, 1, 0xB8, 0, 8, 0, 0x40][..], &[]] {
            let parts = [0x23, 0x33].map(|codes| {
                let headers = header((720, 576), codes, 10, Some([0x14, 0x88, 0]));
                // (Without the byte before them and the group and picture headers after them.)
                let headers = &headers[1..headers.len() - 14];
                let pictures = [0, 0, 1, 0, 0, 0x0F, 0xFF, 0xF8].repeat(25);
                [headers, group, &pictures].concat()
            });
            let path = dir.path().join(format!("{}.m2v", group.len()));
            std::fs::write(&path, parts.concat())?;
            assert_eq!(super::other_kinds(&path)[..], [(1.0, f64::INFINITY)]);
        }
        Ok(())
    }
}
