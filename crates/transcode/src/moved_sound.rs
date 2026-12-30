//! M6.1449: recordings whose sound moves to another PID on the way while their pictures go on: a broadcast sends its
//! programme map table (ISO/IEC 13818-1 2.4.4.8) anew, of another version, with another PID for the sound, often where a
//! programme of 5.1 follows one of stereo. The media reader counts the sound after the move as another stream: a timeline made
//! of such a file had two audio tracks, each silent half the time (Encore CS6 plays the first and is silent after the move,
//! docs/encore-behavior.md 9.112).
//!
//! Such sound is told only where it is sure ([`chains`]): a table lists the one sound and not the other, a table of another
//! version of the same programme the other and not the one, and none both; the other starts within a second after the
//! one's last frame and was not in the table at the file's head; the pictures go on through the move, on a PID both tables
//! list; and the one goes on as that other alone, and the other goes on of that one alone (of two sounds that move together,
//! as two languages, none is told). Two sounds heard at the same time, and those listed at the head, are never one.
//!
//! The first of such streams is heard as all of them ([`Joined`]): each from where it takes over, all in the channels of the
//! one with the most (`crate::speakers::Mix::between`), so stereo after 5.1 comes out of the front left and right. The
//! others stay what they were, so that the streams keep their numbers (as `crate::mono_tracks`'s). Only for the files a
//! project says so of ([`JoinedSounds`]): a project made before has a track of each, and it stays as it was.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use craft_media::mpegts::{Codec, File, StreamId};
use craft_media::source::ByteSource;
use filmcraft_frame::{AudioBuffer, VideoFrame};
use filmcraft_media::{FrameRequest, MediaError, MediaInfo, MediaSource};

use crate::TICKS_PER_SECOND;
use crate::speakers::{Mix, Speakers};

/// The remembered fact of [`chains`].
const FACT: &str = "moved sound";
/// How long after the last frame of a sound the first of the one that goes on after it may start (90 kHz): a second.
const MOST_APART: i64 = 90_000;
/// How near the move pictures have to be on both sides of it (90 kHz): a second.
const PICTURES_NEAR: i64 = 90_000;
/// How much of the file before the last frame of the one sound and after the first of the other is read for the tables.
const AROUND: u64 = 4 << 20;
/// The most bytes read for the tables of one move.
const MOST_READ: u64 = 64 << 20;
/// The most packets after one that starts a table that the rest of it is looked for in.
const TABLE_PACKETS: usize = 256;

/// The files whose sound that moved is heard as one, of each [`JoinedSounds`] that lives.
static JOINED: Mutex<Vec<(u64, Vec<PathBuf>)>> = Mutex::new(Vec::new());
/// The number of the next [`JoinedSounds`].
static NEXT: AtomicU64 = AtomicU64::new(0);

/// Says of which files the sound that moved to another PID on the way is heard as one sound, for as long as it lives:
/// those of a project's assets that say so (the engine keeps one for its project). Where several live, a file that any of
/// them names is.
#[derive(Debug)]
pub struct JoinedSounds {
    number: u64,
}

impl JoinedSounds {
    /// One that names no file.
    #[must_use]
    pub fn new() -> Self {
        Self {
            number: NEXT.fetch_add(1, Ordering::Relaxed),
        }
    }

    /// Names the files `paths` (in place of those it named).
    pub fn set(&self, paths: Vec<PathBuf>) {
        let paths: Vec<PathBuf> = paths
            .into_iter()
            .map(|path| std::path::absolute(&path).unwrap_or(path))
            .collect();
        let mut joined = JOINED.lock().unwrap_or_else(PoisonError::into_inner);
        joined.retain(|(number, _)| *number != self.number);
        if !paths.is_empty() {
            joined.push((self.number, paths));
        }
    }
}

impl Default for JoinedSounds {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for JoinedSounds {
    fn drop(&mut self) {
        self.set(Vec::new());
    }
}

/// Whether the sound that moved of the file `absolute` (its full path) is heard as one ([`JoinedSounds`]).
pub(crate) fn is_joined_file(absolute: &Path) -> bool {
    let joined = JOINED.lock().unwrap_or_else(PoisonError::into_inner);
    joined
        .iter()
        .any(|(_, paths)| paths.iter().any(|path| path == absolute))
}

/// [`is_joined_file`] of `path`, however it is written.
pub(crate) fn is_joined(path: &Path) -> bool {
    let absolute = std::path::absolute(path).ok();
    is_joined_file(absolute.as_deref().unwrap_or(path))
}

/// Sound streams that are one sound.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Chain {
    /// The streams (numbered as the media reader numbers them), in the order they are heard.
    streams: Vec<usize>,
    /// When each one after the first takes over (90 kHz, the file's clock): where its first frame starts.
    from: Vec<i64>,
}

impl Chain {
    /// As a remembered fact: `0,1@270000`.
    fn told(&self) -> String {
        let streams: Vec<String> = self.streams.iter().map(ToString::to_string).collect();
        let from: Vec<String> = self.from.iter().map(ToString::to_string).collect();
        format!("{}@{}", streams.join(","), from.join(","))
    }

    /// [`Chain::told`] read back.
    fn heard(told: &str) -> Option<Self> {
        let (streams, from) = told.split_once('@')?;
        let streams = streams.split(',').map(|stream| stream.parse().ok());
        let streams: Vec<usize> = streams.collect::<Option<_>>()?;
        let from = from.split(',').map(|time| time.parse().ok());
        let from: Vec<i64> = from.collect::<Option<_>>()?;
        (streams.len() >= 2 && from.len() + 1 == streams.len()).then_some(Self { streams, from })
    }
}

/// What a file's sound that moved is, and how it is heard.
#[derive(Debug, Default)]
pub(crate) struct Moved {
    chains: Vec<Chain>,
    /// Where the file's is heard as one: the first stream of each chain and the speakers it is heard from (those of the
    /// one of it with the most channels).
    heard: Vec<(usize, Speakers)>,
}

impl Moved {
    /// The speakers that the sound stream `stream` is heard from, when it is heard as all of a chain.
    pub(crate) fn speakers(&self, stream: usize) -> Option<&Speakers> {
        let mut heard = self.heard.iter();
        heard
            .find(|(first, _)| *first == stream)
            .map(|(_, speakers)| speakers)
    }

    /// Whether the sound stream `stream` is heard as a later part of another one.
    #[cfg(test)]
    pub(crate) fn is_heard_in_another(&self, stream: usize) -> bool {
        !self.heard.is_empty()
            && self
                .chains
                .iter()
                .any(|chain| chain.streams.iter().skip(1).any(|one| *one == stream))
    }

    /// The streams of each chain that is heard as one, in their order.
    pub(crate) fn heard_chains(&self) -> Vec<Vec<usize>> {
        let first = |chain: &&Chain| chain.streams.first().copied();
        let heard = self
            .chains
            .iter()
            .filter(|chain| first(chain).is_some_and(|first| self.speakers(first).is_some()));
        heard.map(|chain| chain.streams.clone()).collect()
    }

    /// The streams of each chain, in their order, whether or not they are heard as one.
    pub(crate) fn chain_streams(&self) -> Vec<Vec<usize>> {
        self.chains
            .iter()
            .map(|chain| chain.streams.clone())
            .collect()
    }
}

/// The sound streams of the transport stream `path` that are one sound: those whose sound goes on in another after it
/// moved (each numbered as the media reader numbers them, `listed` the numbers of each in the index `file`). The answer is
/// remembered.
pub(crate) fn chains(path: &Path, file: &File, listed: &[usize]) -> Vec<Chain> {
    if let Some(told) = told_chains(path) {
        return told;
    }
    let Some(found) = look(path, file, listed) else {
        return Vec::new();
    };
    let told: Vec<String> = found.iter().map(Chain::told).collect();
    crate::media_cache::remember(FACT, path, &told.join(&BETWEEN.to_string()));
    found
}

/// What comes between two chains in the remembered fact.
const BETWEEN: char = ';';

/// The chains of [`chains`] remembered for `path`, when they are.
fn told_chains(path: &Path) -> Option<Vec<Chain>> {
    let told = crate::media_cache::fact(FACT, path)?;
    let told = told.split(BETWEEN).filter(|chain| !chain.is_empty());
    Some(told.filter_map(Chain::heard).collect())
}

/// [`chains`] from the file; `None` when it cannot be read.
fn look(path: &Path, file: &File, listed: &[usize]) -> Option<Vec<Chain>> {
    let pid_of = |stream: usize| match file.streams.get(*listed.get(stream)?)?.id {
        StreamId::Pid(pid) => Some(pid),
        StreamId::Ps { .. } => None,
    };
    let later = |at_first: &[u16]| -> Vec<usize> {
        let streams = 0..listed.len();
        let pids =
            streams.filter(|stream| pid_of(*stream).is_some_and(|pid| !at_first.contains(&pid)));
        pids.collect()
    };
    // (Most files: every sound is listed at the head, as is known already.)
    if listed.len() < 2 || later(&crate::ts_streams::ts_sound_pids(path)?).is_empty() {
        return Some(Vec::new());
    }
    let head = crate::programmes::head_of(path, crate::ts_streams::HEAD_BYTES)?;
    let Some((layout, (number, map_pid), at_first)) = crate::ts_streams::first_map(&head) else {
        return Some(Vec::new());
    };
    let later = later(&at_first);
    if later.is_empty() {
        return Some(Vec::new());
    }
    let source = crate::read_trouble::open_file(path).ok()?;
    let looked = Looked {
        source: &source,
        file,
        layout,
        programme: (number, map_pid),
    };
    let mut moves = Vec::new();
    for &next in &later {
        for before in (0..listed.len()).filter(|before| *before != next) {
            let (Some(one), Some(other)) = (listed.get(before), listed.get(next)) else {
                continue;
            };
            if let Some(from) = looked.goes_on(*one, *other) {
                moves.push((before, next, from));
            }
        }
    }
    // Only where the one goes on in that other alone, and the other of that one alone.
    let once = |of: fn(&(usize, usize, i64)) -> usize, stream: usize| {
        moves.iter().filter(|one| of(one) == stream).count() == 1
    };
    let moves: Vec<(usize, usize, i64)> = moves
        .iter()
        .filter(|(before, next, _)| once(|one| one.0, *before) && once(|one| one.1, *next))
        .copied()
        .collect();
    let mut chains = Vec::new();
    for &(first, _, _) in &moves {
        if moves.iter().any(|(_, next, _)| *next == first) {
            continue;
        }
        let mut chain = Chain {
            streams: vec![first],
            from: Vec::new(),
        };
        let mut now = first;
        while let Some((_, next, from)) = moves.iter().find(|(before, _, _)| *before == now) {
            if chain.streams.contains(next) || chain.streams.len() > listed.len() {
                break;
            }
            chain.streams.push(*next);
            chain.from.push(*from);
            now = *next;
        }
        chains.push(chain);
    }
    Some(chains)
}

/// What is looked at in a file for its moves.
struct Looked<'a> {
    source: &'a crate::read_trouble::ReadFile,
    file: &'a File,
    /// Where the file's transport packets start, and how long each is.
    layout: (usize, usize),
    /// The number of the programme the file is read as, and the PID of its programme map table.
    programme: (u16, u16),
}

/// A programme map table found in a file.
struct Map {
    number: u16,
    version: u8,
    pids: Vec<u16>,
}

impl Looked<'_> {
    /// When the sound of stream `other` of the index (by its number there) takes over from that of `one`, when it goes on
    /// after `one` moved to it.
    fn goes_on(&self, one: usize, other: usize) -> Option<i64> {
        let (before, after) = (self.file.streams.get(one)?, self.file.streams.get(other)?);
        let can_be = |codec: &Codec| {
            matches!(
                codec,
                Codec::Ac3 | Codec::Eac3 | Codec::AacAdts | Codec::MpegAudio | Codec::LpcmBluray
            )
        };
        if !can_be(&before.codec) || !can_be(&after.codec) {
            return None;
        }
        let (StreamId::Pid(one_pid), StreamId::Pid(other_pid)) = (before.id, after.id) else {
            return None;
        };
        let last = before.units.iter().rposition(|unit| unit.pts.is_some())?;
        let last_time = before.units.get(last)?.pts?;
        let first = after.units.iter().position(|unit| unit.pts.is_some())?;
        let first_time = after.units.get(first)?.pts?;
        let apart = first_time.checked_sub(last_time)?;
        if apart <= 0 || apart > MOST_APART {
            return None;
        }
        // The pictures go on through the move: on the same PID, which both tables list.
        let video = self
            .file
            .streams
            .get(crate::late_sound::video(self.file)?)?;
        let StreamId::Pid(video_pid) = video.id else {
            return None;
        };
        let pictures = &video.units;
        let near = |from: i64, to: i64| {
            let mut times = pictures.iter().filter_map(|unit| unit.pts);
            times.any(|time| (from..=to).contains(&time))
        };
        if !near(last_time.saturating_sub(PICTURES_NEAR), last_time)
            || !near(first_time, first_time.saturating_add(PICTURES_NEAR))
        {
            return None;
        }
        // The tables around the move.
        let place = |stream: usize, unit: usize| {
            crate::ts_clock::place(self.source, self.file, (stream, unit))
        };
        let (from, to) = (place(one, last)?, place(other, first)?);
        let maps = self.maps(from.min(to), from.max(to))?;
        let lists = |map: &Map, pid: u16| map.pids.contains(&pid);
        if maps
            .iter()
            .any(|map| lists(map, one_pid) && lists(map, other_pid))
        {
            return None;
        }
        let last_of_one = maps.iter().rposition(|map| lists(map, one_pid))?;
        let first_of_other = maps.iter().position(|map| lists(map, other_pid))?;
        let (was, is) = (maps.get(last_of_one)?, maps.get(first_of_other)?);
        let number = self.programme.0;
        let is_another = was.number == number && is.number == number && was.version != is.version;
        let goes_on = lists(was, video_pid) && lists(is, video_pid);
        (last_of_one < first_of_other && is_another && goes_on).then_some(first_time)
    }

    /// The programme map tables of the file's programme from a little before `from` to a little after `to` (bytes of the
    /// file), in its order; `None` where that is too much to read.
    fn maps(&self, from: u64, to: u64) -> Option<Vec<Map>> {
        let (first, size) = self.layout;
        let size = u64::try_from(size).ok().filter(|size| *size > 0)?;
        let start = from.saturating_sub(AROUND) / size * size;
        let end = to.saturating_add(AROUND).min(self.source.len());
        let length = end
            .checked_sub(start)
            .filter(|length| *length <= MOST_READ)?;
        let mut bytes = vec![0u8; usize::try_from(length).ok()?];
        self.source.read_at(start, &mut bytes).ok()?;
        let packets: Vec<&[u8]> =
            crate::ts_streams::packets(&bytes, (first, size as usize)).collect();
        let pid = self.programme.1;
        let mut maps = Vec::new();
        for (at, packet) in packets.iter().enumerate() {
            if !crate::ts_streams::starts_a_section(packet, pid) {
                continue;
            }
            let rest = packets.get(at..).unwrap_or_default();
            let rest = rest.iter().copied().take(TABLE_PACKETS);
            let Some(table) = crate::ts_streams::section(rest, pid) else {
                continue;
            };
            // Of a programme map table that is in force: its programme's number, version and streams.
            let (Some(&0x02), Some(&[high, low]), Some(&flags)) = (
                table.first(),
                table.get(3..5).and_then(|two| two.first_chunk::<2>()),
                table.get(5),
            ) else {
                continue;
            };
            if flags & 1 == 0 {
                continue;
            }
            let Some(streams) = crate::ts_streams::mapped(&table) else {
                continue;
            };
            maps.push(Map {
                number: u16::from_be_bytes([high, low]),
                version: (flags >> 1) & 0x1F,
                pids: streams.into_iter().map(|(_, pid, _)| pid).collect(),
            });
        }
        Some(maps)
    }
}

/// `media`, the media reader's reading of the file `path` (its sound streams those of `chains`, counted from the time
/// `origin`, 90 kHz), with the first stream of each chain heard as all of it when the file's sound that moved is heard as
/// one ([`JoinedSounds`]); and what is known of it.
pub(crate) fn joined(
    path: &Path,
    media: Arc<dyn MediaSource>,
    chains: Vec<Chain>,
    origin: i64,
) -> (Arc<dyn MediaSource>, Moved) {
    if chains.is_empty() || !is_joined(path) {
        let moved = Moved {
            chains,
            heard: Vec::new(),
        };
        return (media, moved);
    }
    let mut info = media.info().clone();
    let own = |stream: usize| {
        let channels = media.info().audio_streams.get(stream)?.channels;
        let channels = usize::try_from(channels).ok()?;
        Some(crate::speakers::of(path, stream, channels))
    };
    let mut parts = Vec::new();
    let mut heard = Vec::new();
    for chain in &chains {
        let Some(speakers) = chain
            .streams
            .iter()
            .map(|stream| own(*stream))
            .collect::<Option<Vec<_>>>()
        else {
            continue;
        };
        let mut widest: &Speakers = &Vec::new();
        for one in &speakers {
            if one.len() > widest.len() {
                widest = one;
            }
        }
        let widest = widest.clone();
        let Some(first) = chain.streams.first().copied() else {
            continue;
        };
        if let Some(stream) = info.audio_streams.get_mut(first) {
            stream.channels = u32::try_from(widest.len()).unwrap_or(stream.channels);
        }
        let ticks = |time: i64| {
            let ticks = i128::from(time.saturating_sub(origin)) * i128::from(TICKS_PER_SECOND);
            i64::try_from(ticks / 90_000).unwrap_or(i64::MAX)
        };
        parts.push(Part {
            streams: chain.streams.clone(),
            from: chain.from.iter().map(|time| ticks(*time)).collect(),
            mixes: speakers
                .iter()
                .map(|own| (*own != widest).then(|| Mix::between(own, &widest)))
                .collect(),
            channels: widest.len(),
        });
        heard.push((first, widest));
    }
    if parts.is_empty() {
        let moved = Moved {
            chains,
            heard: Vec::new(),
        };
        return (media, moved);
    }
    let joined = Joined { media, info, parts };
    (Arc::new(joined), Moved { chains, heard })
}

/// One chain's streams as one.
struct Part {
    streams: Vec<usize>,
    /// When each after the first takes over (the media's ticks).
    from: Vec<i64>,
    /// Of each, how its channels go into those of the one with the most (`None`: they are those).
    mixes: Vec<Option<Mix>>,
    channels: usize,
}

/// A media source whose sound streams that moved are heard as one ([`joined`]).
struct Joined {
    media: Arc<dyn MediaSource>,
    info: MediaInfo,
    parts: Vec<Part>,
}

impl Joined {
    /// `frames` frames from `start` of stream `stream` as the media reader reads it.
    fn own(
        &self,
        stream: usize,
        (start, frames, sample_rate): (i64, usize, u32),
    ) -> Result<AudioBuffer, MediaError> {
        if stream == 0 {
            self.media.audio(start, frames, sample_rate)
        } else {
            self.media.audio_stream(stream, start, frames, sample_rate)
        }
    }
}

/// The sample frame at `ticks`, `rate` of them a second.
fn sample(ticks: i64, rate: u32) -> i64 {
    let per_second = i128::from(TICKS_PER_SECOND);
    let samples = i128::from(ticks) * i128::from(rate);
    i64::try_from((samples + per_second / 2).div_euclid(per_second)).unwrap_or(i64::MAX)
}

impl MediaSource for Joined {
    fn info(&self) -> &MediaInfo {
        &self.info
    }

    fn video_frame(&self, request: FrameRequest) -> Result<Arc<VideoFrame>, MediaError> {
        self.media.video_frame(request)
    }

    fn video_frame_unturned(
        &self,
        request: FrameRequest,
    ) -> Result<(Arc<VideoFrame>, u8), MediaError> {
        self.media.video_frame_unturned(request)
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
        let Some(part) = self
            .parts
            .iter()
            .find(|part| part.streams.first() == Some(&stream))
        else {
            return self.own(stream, (start, frames, sample_rate));
        };
        let end = start.saturating_add(i64::try_from(frames).unwrap_or(i64::MAX));
        // Where each takes over, in sample frames.
        let from: Vec<i64> = part
            .from
            .iter()
            .map(|ticks| sample(*ticks, sample_rate))
            .collect();
        let mut sound = AudioBuffer::silence(sample_rate, part.channels, 0);
        let mut at = start;
        for (number, stream) in part.streams.iter().enumerate() {
            // Each is heard up to where the next takes over, the first from the start.
            let ends = from.get(number).copied().unwrap_or(i64::MAX).min(end);
            let Some(count) = usize::try_from(ends.saturating_sub(at))
                .ok()
                .filter(|count| *count > 0)
            else {
                continue;
            };
            let read = self.own(*stream, (at, count, sample_rate))?;
            let got = read.frames().min(count);
            let channels = match part.mixes.get(number).and_then(Option::as_ref) {
                Some(mix) => mix.planar(&read.channels, got),
                None => read.channels,
            };
            // (One that ends early is silent up to the next; the last ends where the media does.)
            let is_last = number + 1 == part.streams.len();
            let kept = if is_last { got } else { count };
            for (channel, into) in sound.channels.iter_mut().enumerate() {
                let samples = channels
                    .get(channel)
                    .map_or(&[][..], |samples| samples.get(..got).unwrap_or(samples));
                into.extend_from_slice(samples);
                into.resize(into.len() + kept - samples.len().min(kept), 0.0);
            }
            at = ends;
        }
        Ok(sound)
    }
}

/// M6.1455: the sound streams of `path` that are heard as one ([`JoinedSounds`]), each chain of them in the order they are
/// heard (numbered as `audio_stream_count` counts them): the first is heard as all of them. None for a file whose sound did
/// not move or is not heard so.
#[must_use]
pub fn joined_streams(path: &Path) -> Vec<Vec<usize>> {
    if !is_joined(path) {
        return Vec::new();
    }
    // (M6.1477: remembered, it needs not open the file: all of its chains are heard as one.)
    if let Some(told) = told_chains(path) {
        return told.into_iter().map(|chain| chain.streams).collect();
    }
    let source = crate::source::Source::open_audio_or_extracted(path);
    source.map_or_else(|_| Vec::new(), |source| source.moved().heard_chains())
}

/// Whether the transport stream `path` has sound that goes on in another stream after it moved to another PID on the way
/// (whether or not it is heard as one).
#[must_use]
pub fn has_moved_sound(path: &Path) -> bool {
    !moved_streams(path).is_empty()
}

/// M6.1456: the sound streams of the transport stream `path` whose sound moved to another PID on the way, each chain of them
/// in the order they are heard (numbered as `audio_stream_count` counts them), whether or not they are heard as one
/// ([`JoinedSounds`]). None for a file whose sound did not move, and for other files.
#[must_use]
pub fn moved_streams(path: &Path) -> Vec<Vec<usize>> {
    if !crate::ts_probe::looks_like_ts(path) {
        return Vec::new();
    }
    // (Remembered, it needs not open the file.)
    if let Some(told) = told_chains(path) {
        return told.into_iter().map(|chain| chain.streams).collect();
    }
    let source = crate::source::Source::open_audio_or_extracted(path);
    source.map_or_else(|_| Vec::new(), |source| source.moved().chain_streams())
}

/// M6.1456: [`has_moved_sound`] of `path` when it is known without waiting: on a thread that does not wait
/// (`crate::NoWait`, the window's), `None` for a transport stream that is not open yet, which is opened on a thread of its
/// own (`crate::warm`) and found out there. A file that is no transport stream has none.
#[must_use]
pub fn moved_sound_now(path: &Path) -> Option<bool> {
    if !crate::ts_probe::looks_like_ts(path) {
        return Some(false);
    }
    if let Some(told) = told_chains(path) {
        return Some(!told.is_empty());
    }
    if !crate::waits_for_answers() && !crate::media_open(path) {
        crate::warm(path);
        crate::note_not_waited();
        return None;
    }
    Some(has_moved_sound(path))
}

/// Whether the sound stream `stream` of `path` (numbered as `audio_stream_count` counts them) is heard as the later part
/// of another one: the file's sound that moved is heard as one ([`JoinedSounds`]), and `stream` is the one it moved to.
#[must_use]
pub fn is_heard_in_another(path: &Path, stream: usize) -> bool {
    let chains = joined_streams(path);
    chains
        .iter()
        .any(|chain| chain.iter().skip(1).any(|one| *one == stream))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use std::path::Path;
    use std::sync::Arc;

    use filmcraft_frame::{AudioBuffer, VideoFrame};
    use filmcraft_media::{
        AudioStreamInfo, FrameRequest, MediaError, MediaInfo, MediaKind, MediaSource,
    };
    use filmcraft_time::Tick;

    use super::{Chain, JoinedSounds, joined};

    /// Sound of two streams: each sample of the first's two channels is 1, of the second's six channels 2 up to its third
    /// second, where it ends.
    struct Two(MediaInfo);

    impl Two {
        fn made() -> Arc<dyn MediaSource> {
            let stream = |channels: u32| AudioStreamInfo {
                sample_rate: 48_000,
                channels,
                codec: "AC-3".to_owned(),
                bits_per_sample: None,
            };
            Arc::new(Self(MediaInfo {
                name: "moved.ts".to_owned(),
                kind: MediaKind::AudioOnly,
                duration: Tick(3 * crate::TICKS_PER_SECOND),
                video: None,
                audio_streams: vec![stream(2), stream(6)],
                container: "MPEG-TS".to_owned(),
                start_timecode: None,
                drop_frame_timecode: false,
                file_size: None,
            }))
        }
    }

    impl MediaSource for Two {
        fn info(&self) -> &MediaInfo {
            &self.0
        }

        fn video_frame(&self, _: FrameRequest) -> Result<Arc<VideoFrame>, MediaError> {
            Err(MediaError::NoStream("video"))
        }

        fn audio(&self, start: i64, frames: usize, rate: u32) -> Result<AudioBuffer, MediaError> {
            self.audio_stream(0, start, frames, rate)
        }

        fn audio_stream(
            &self,
            stream: usize,
            start: i64,
            frames: usize,
            rate: u32,
        ) -> Result<AudioBuffer, MediaError> {
            let (channels, value) = if stream == 0 { (2, 1.0) } else { (6, 2.0) };
            let left = usize::try_from((3 * 48_000 - start).max(0)).unwrap();
            let frames = frames.min(left);
            Ok(AudioBuffer {
                sample_rate: rate,
                channels: vec![vec![value; frames]; channels],
            })
        }
    }

    /// M6.1449: the first stream of a chain is heard as itself up to where the next takes over, then as that one, in the
    /// channels of the one with the most (stereo in the front left and right of 5.1); a read is the same in one piece or in
    /// several. Where nothing says the file's sound is one, it is as it was.
    #[test]
    fn each_stream_is_heard_from_where_it_takes_over() {
        let path = Path::new("moved sound of the unit test.ts");
        // (A second after the media's start, at 90 kHz.)
        let chain = || Chain {
            streams: vec![0, 1],
            from: vec![10_000 + 90_000],
        };
        let (media, moved) = joined(path, Two::made(), vec![chain()], 10_000);
        assert!(!moved.chain_streams().is_empty() && !moved.is_heard_in_another(1));
        assert_eq!(
            media.audio_stream(0, 0, 10, 48_000).unwrap().channels.len(),
            2
        );
        let names = JoinedSounds::new();
        names.set(vec![path.to_path_buf()]);
        let (media, moved) = joined(path, Two::made(), vec![chain()], 10_000);
        assert!(moved.is_heard_in_another(1) && !moved.is_heard_in_another(0));
        assert_eq!(moved.speakers(0).map(Vec::len), Some(6));
        assert_eq!(media.info().audio_streams[0].channels, 6);
        assert_eq!(media.info().audio_streams[1].channels, 6);
        let whole = media.audio_stream(0, 0, 4 * 48_000, 48_000).unwrap();
        assert_eq!(whole.channels.len(), 6);
        // (It ends where the second does.)
        assert_eq!(whole.frames(), 3 * 48_000);
        for (number, channel) in whole.channels.iter().enumerate() {
            let before = if number < 2 { 1.0 } else { 0.0 };
            assert!(
                channel[..48_000].iter().all(|sample| *sample == before),
                "{number}"
            );
            assert!(
                channel[48_000..].iter().all(|sample| *sample == 2.0),
                "{number}"
            );
        }
        let mut pieces: Vec<Vec<f32>> = vec![Vec::new(); 6];
        for start in (0..3 * 48_000).step_by(7_000) {
            let piece = media.audio(start, 7_000, 48_000).unwrap();
            for (into, channel) in pieces.iter_mut().zip(piece.channels) {
                into.extend(channel);
            }
        }
        assert_eq!(pieces, whole.channels);
        // The second stream is as it was.
        assert!(media.audio_stream(1, 0, 10, 48_000).unwrap().channels[0][0] == 2.0);
        drop(names);
        let (media, _) = joined(path, Two::made(), vec![chain()], 10_000);
        assert_eq!(media.info().audio_streams[0].channels, 2);
    }

    #[test]
    fn a_chain_is_remembered_as_it_was() {
        let chain = Chain {
            streams: vec![0, 2, 1],
            from: vec![270_000, 900_000],
        };
        assert_eq!(Chain::heard(&chain.told()), Some(chain));
        assert_eq!(Chain::heard("0@"), None);
        assert_eq!(Chain::heard("0,1@5,6"), None);
    }
}
