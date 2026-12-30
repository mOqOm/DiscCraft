//! M6.1074: Flash Video (`.flv`), as recorders wrote it for years and old downloads have it: H.264 with AAC or MP3. The
//! container is read here and shown to the media reader as an MP4 file ([`crate::flv_mp4`]), whose samples stay where they
//! are in the FLV.
//!
//! From "Adobe Flash Video File Format Specification", version 10.1 (August 2010), Annex E (its text may be copied for
//! noncommercial purposes; nothing of it is copied here, and it asks nothing of programs that read the format). M6.1404:
//! and the FLV of the recorders since 2023, from "Enhanced RTMP" v2 (Veovera Software Organization, document version
//! v2-2026-11-22-r2, Apache License 2.0; its text is not copied either), "Enhanced Audio" and "Enhanced Video": the
//! extended headers of a tag (the four letters of the coding, the packet types, the ModEx signals ahead of them, the
//! tracks of a multitrack tag) and what each packet of HEVC, AV1, VP9, AAC, MP3, Opus, AC-3, E-AC-3 and FLAC holds
//! ([`crate::flv_codings`]). Of a file of several tracks, the first track of each kind that starts is read.
//!
//! Not read: the older videos (Sorenson H.263, Screen video, On2 VP6), VP8 and VVC; a file of them is refused by name. Of
//! the sounds, Nellymoser, Speex, ADPCM, G.711 and plain samples: the video plays without them, and they are named. A
//! tag of FLAC is taken to be one frame, as FFmpeg writes it.
//!
//! The file may stop anywhere (a recording that was cut off): what is whole is played. Every size comes from the file and
//! is held against its length.

use std::path::Path;
use std::sync::Arc;

use craft_media::isobmff::parse_asc;
use filmcraft_media::reader::SharedReader;

use crate::Answers;
use crate::avi::read;
use crate::flv_codings as codings;
use crate::flv_mp4::{Sample, Track, audible, boxed, in_place, mp4a, visual};
use crate::h264_sps;

/// What starts a file.
pub(crate) const SIGNATURE: &[u8; 3] = b"FLV";
/// The bytes of a tag's header, and of what stands behind each tag.
const TAG_HEAD: usize = 11;
const TAG_FOOT: u64 = 4;
/// What of a tag's contents is read with its header: what says what they are (M6.1404: with an extended header's
/// signals, coding and track, and the first bytes of a frame of sound).
const ABOUT: usize = 40;
/// The bytes read at a time to go from tag to tag.
const READ: usize = 4096;
/// How far into a file is looked for a first picture.
const LOOKED: u64 = 8 << 20;
/// The most samples of a stream: more than a day at 60 a second.
const MOST_SAMPLES: usize = 6_000_000;
/// The largest parameter sets taken.
const MOST_CONFIG: u64 = 1 << 16;
/// The bytes of a frame of AC-3 or E-AC-3 that say what it is.
const DOLBY_HEAD: u64 = 8;
/// The bytes of a picture that are looked at for its size: AV1's sequence header, VP9's first header.
const PICTURE_HEAD: usize = 1024;
/// What an extended header's packet type is (Enhanced RTMP v2), of video and of sound.
const START: u8 = 0;
const FRAMES: u8 = 1;
const FRAMES_AT_ONCE: u8 = 3;
const SOUND_SETUP: u8 = 4;
const SOUND_TRACKS: u8 = 5;
const VIDEO_TRACKS: u8 = 6;
const MODEX: u8 = 7;
/// Of several tracks in a tag, those with a coding each (the others share the first's).
const MANY_CODINGS: u8 = 2;
/// A video tag that is a command, not a picture; and one of metadata.
const COMMAND: u8 = 5;
const METADATA: u8 = 4;

/// The coding of a file's sound that is read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Sound {
    /// Its AudioSpecificConfig.
    Aac(Vec<u8>),
    Mp3,
    /// M6.1404: its identification header (`OpusHead`; it may be empty).
    Opus(Vec<u8>),
    /// M6.1404: AC-3 or E-AC-3, with its rate, its channels, and its sample entry's name and box.
    Dolby(u32, u8, &'static [u8; 4], Vec<u8>),
    /// M6.1404: FLAC's STREAMINFO.
    Flac(Vec<u8>),
}

/// The coding of a file's video that is read (M6.1404: HEVC, AV1 and VP9 beside H.264).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Video {
    Avc,
    Hevc,
    Av1,
    Vp9,
}

impl Video {
    /// The coding of the four letters `name`, or the name of one that is not read.
    fn of(name: &[u8]) -> Result<Self, &'static str> {
        match name {
            b"avc1" => Ok(Self::Avc),
            b"hvc1" => Ok(Self::Hevc),
            b"av01" => Ok(Self::Av1),
            b"vp09" => Ok(Self::Vp9),
            b"vp08" => Err("VP8"),
            b"vvc1" => Err("VVC (H.266)"),
            _ => Err("FLV"),
        }
    }

    /// Whether its frames say how much later than decoded they are shown.
    fn says_when_shown(self) -> bool {
        matches!(self, Self::Avc | Self::Hevc)
    }
}

/// What a file has.
#[derive(Debug, Default)]
struct Flv {
    /// The coding of the video and its decoder's configuration record.
    video: Option<(Video, Vec<u8>)>,
    pictures: Vec<Sample>,
    sound: Option<Sound>,
    sounds: Vec<Sample>,
    /// How many samples each of `sounds` plays (MP3's are counted in its frames, [`mp3_frames`]).
    lengths: Vec<u32>,
    /// M6.1404: the channels an Opus stream without its header is said to have (`MultichannelConfig`).
    channels: Option<u8>,
    /// M6.1404: of a file of several tracks, the one of each kind that is read.
    video_track: Option<u8>,
    sound_track: Option<u8>,
    /// The video and the sound that are there and not read.
    other_video: Option<&'static str>,
    other_sound: Option<&'static str>,
}

/// Goes through a file reading a little at a time.
struct Walk<'a> {
    reader: &'a SharedReader,
    held: Vec<u8>,
    at: u64,
}

impl Walk<'_> {
    /// The `length` bytes (at most [`READ`]) at `at`; fewer at the end of the file.
    fn bytes(&mut self, at: u64, length: usize) -> &[u8] {
        let is_held = at
            .checked_sub(self.at)
            .and_then(|from| usize::try_from(from).ok())
            .and_then(|from| from.checked_add(length))
            .is_some_and(|end| end <= self.held.len());
        if !is_held {
            let left = self.reader.len().saturating_sub(at).min(READ as u64);
            let left = usize::try_from(left).unwrap_or(0);
            self.held = read(self.reader, at, left).unwrap_or_default();
            self.at = at;
        }
        let from = usize::try_from(at.saturating_sub(self.at)).unwrap_or(usize::MAX);
        let held = self.held.get(from..).unwrap_or_default();
        held.get(..length).unwrap_or(held)
    }
}

/// The contents of a tag: where they are, how many bytes, the first few of them, and when they are heard or decoded
/// (milliseconds).
struct Tag<'a> {
    reader: &'a SharedReader,
    body: u64,
    size: u64,
    about: &'a [u8],
    time: i64,
}

/// A track's part of an extended tag ([`Tag::parts`]): its coding's four letters, its number, its packet type, and
/// where its contents start and end.
struct Part {
    name: Vec<u8>,
    number: u8,
    packet: u8,
    at: u64,
    end: u64,
}

impl Tag<'_> {
    /// The byte at `at` of its contents.
    fn byte(&self, at: u64) -> Option<u8> {
        self.bytes(at, 1)?.first().copied()
    }

    /// The `length` bytes at `at` of its contents (no more than [`MOST_CONFIG`]).
    fn bytes(&self, at: u64, length: u64) -> Option<Vec<u8>> {
        let end = at.checked_add(length).filter(|end| *end <= self.size)?;
        let held = usize::try_from(at).ok().zip(usize::try_from(end).ok());
        if let Some(held) = held.and_then(|(from, to)| self.about.get(from..to)) {
            return Some(held.to_vec());
        }
        let length = usize::try_from(length)
            .ok()
            .filter(|_| length <= MOST_CONFIG)?;
        read(self.reader, self.body.checked_add(at)?, length)
    }

    /// The bytes from `at` to `end` of its contents, when they are a decoder's configuration.
    fn config(&self, at: u64, end: u64) -> Option<Vec<u8>> {
        self.bytes(at, end.checked_sub(at)?)
    }

    /// The bytes from `at` to `end` of its contents as a sample, shown `later` than it is decoded.
    fn sample(&self, (at, end): (u64, u64), later: i64, is_key: bool) -> Option<Sample> {
        let size = end
            .checked_sub(at)
            .filter(|size| *size > 0 && end <= self.size)?;
        Some(Sample {
            place: self.body.checked_add(at)?,
            size: u32::try_from(size).ok()?,
            decoded: self.time,
            shown: self.time.checked_add(later)?,
            is_key,
        })
    }

    /// The packet type an extended header that starts with `first` comes to behind its ModEx signals, and where what
    /// follows it is. (Each signal is its length less one, in a byte or in two more behind 255, the data, and a byte of
    /// the signal's kind and the next type; the one of a time in nanoseconds is not needed for a time in milliseconds.)
    fn behind_signals(&self, first: u8) -> Option<(u8, u64)> {
        let (mut packet, mut at) = (first & 0x0F, 1_u64);
        while packet == MODEX {
            let mut length = u64::from(self.byte(at)?) + 1;
            at = at.checked_add(1)?;
            if length == 256 {
                let two = self.bytes(at, 2)?;
                length = u64::from(u16::from_be_bytes(*two.first_chunk()?)) + 1;
                at = at.checked_add(2)?;
            }
            at = at.checked_add(length)?;
            packet = self.byte(at)? & 0x0F;
            at = at.checked_add(1)?;
        }
        Some((packet, at))
    }

    /// The parts of an extended tag whose packet type is `packet`, with what follows its header at `at`; when the type
    /// says that it has several tracks (`tracks`), each track's.
    fn parts(&self, packet: u8, at: u64, tracks: bool) -> Option<Vec<Part>> {
        let mut at = at;
        let (packet, kind) = if tracks {
            // How the tracks are kept, and the packet type of all of them.
            let byte = self.byte(at)?;
            at = at.checked_add(1)?;
            (byte & 0x0F, Some(byte >> 4))
        } else {
            (packet, None)
        };
        let mut shared = None;
        if kind != Some(MANY_CODINGS) {
            shared = Some(self.bytes(at, 4)?);
            at = at.checked_add(4)?;
        }
        let mut parts = Vec::new();
        // (A track that goes on past the tag ends them.)
        while let Some(part) = self.part(at, shared.as_deref(), kind, packet) {
            let end = part.end;
            parts.push(part);
            if kind.is_none_or(|kind| kind == 0) || end >= self.size {
                break;
            }
            at = end;
        }
        Some(parts)
    }

    /// The part at `at` of a tag whose tracks are kept as `kind` says (`None`: it has one), of the packet type `packet`:
    /// its coding's four letters (`shared` by all, or its own), its number, and for several tracks how many bytes it
    /// has. `None` when it goes on past the tag.
    fn part(&self, at: u64, shared: Option<&[u8]>, kind: Option<u8>, packet: u8) -> Option<Part> {
        let mut at = at;
        let name = match shared {
            Some(name) => name.to_vec(),
            None => {
                let own = self.bytes(at, 4)?;
                at = at.checked_add(4)?;
                own
            }
        };
        let (number, end) = match kind {
            None => (0, self.size),
            Some(kind) => {
                let number = self.byte(at)?;
                at = at.checked_add(1)?;
                if kind == 0 {
                    (number, self.size)
                } else {
                    let size = self.bytes(at, 3)?;
                    let &[s0, s1, s2] = size.as_slice() else {
                        return None;
                    };
                    at = at.checked_add(3)?;
                    let end = at.checked_add(u64::from(u32::from_be_bytes([0, s0, s1, s2])))?;
                    (number, end)
                }
            }
        };
        (end <= self.size).then_some(Part {
            name,
            number,
            packet,
            at,
            end,
        })
    }
}

/// Gives `take` each tag of the file `reader` with its kind (8: sound, 9: video) until it says `false` or no whole one
/// follows; `None` when the file is not FLV.
fn each_tag(reader: &SharedReader, take: &mut dyn FnMut(u8, &Tag<'_>) -> bool) -> Option<()> {
    let mut walk = Walk {
        reader,
        held: Vec::new(),
        at: 0,
    };
    // The signature, the version, what there is, and how long this header is.
    let &[f, l, v, _, _, a, b, c, d] = walk.bytes(0, 9).first_chunk::<9>()?;
    if [f, l, v] != *SIGNATURE {
        return None;
    }
    let first = u64::from(u32::from_be_bytes([a, b, c, d]).max(9));
    let mut at = first.checked_add(TAG_FOOT)?;
    loop {
        let bytes = walk.bytes(at, TAG_HEAD + ABOUT);
        let Some((head, about)) = bytes.split_first_chunk::<TAG_HEAD>() else {
            break;
        };
        // (Behind the time there is a stream number, always 0.)
        let &[kind, s0, s1, s2, t0, t1, t2, high, ..] = head;
        let size = u64::from(u32::from_be_bytes([0, s0, s1, s2]));
        let body = at.checked_add(TAG_HEAD as u64)?;
        let end = body.checked_add(size)?;
        // (The two bits in front are 0: anything else is no tag, as behind a recording that was cut off.)
        if end > reader.len() || kind & 0xC0 != 0 || !matches!(kind & 0x1F, 8 | 9 | 18) {
            break;
        }
        let about = about.get(..about.len().min(usize::try_from(size).ok()?));
        let tag = Tag {
            reader,
            body,
            size,
            // (An encrypted one says nothing.)
            about: about.filter(|_| kind & 0x20 == 0).unwrap_or_default(),
            time: i64::from(i32::from_be_bytes([high, t0, t1, t2])),
        };
        if !take(kind & 0x1F, &tag) {
            break;
        }
        at = end.checked_add(TAG_FOOT)?;
    }
    Some(())
}

/// What the file `reader` has; `None` when it is not FLV.
fn contents(reader: &SharedReader) -> Option<Flv> {
    let mut flv = Flv::default();
    each_tag(reader, &mut |kind, tag| {
        let goes_on = match kind {
            8 => flv.take_sound(tag),
            9 => flv.take_video(tag),
            _ => true,
        };
        goes_on && flv.pictures.len().max(flv.sounds.len()) < MOST_SAMPLES
    })?;
    Some(flv)
}

/// Whether the FLV file at `path` has sound, and whether it has video, whatever they are: by its first tags, as what its
/// header says of it is often wrong. `None` for any other file.
pub(crate) fn has(path: &Path) -> Option<(bool, bool)> {
    let reader: SharedReader = Arc::new(crate::read_trouble::file_reader(path).ok()?);
    let (mut sound, mut video) = (false, false);
    each_tag(&reader, &mut |kind, tag| {
        sound |= kind == 8;
        video |= kind == 9;
        tag.body < LOOKED && !(sound && video)
    })?;
    Some((sound, video))
}

impl Flv {
    /// Takes the sound `tag`. `false`: another recording starts here, which is not played on.
    fn take_sound(&mut self, tag: &Tag<'_>) -> bool {
        let Some(format) = tag.about.first().map(|first| first >> 4) else {
            return true;
        };
        // M6.1404: an extended header.
        if format == 9 {
            return self.take_extended_sound(tag);
        }
        let skipped = match (format, &self.sound) {
            // AAC: its configuration, or a frame of it.
            (10, sound) => match (tag.about.get(1), sound) {
                (Some(0), None) => {
                    let config = tag.config(2, tag.size);
                    let config = config.filter(|config| parse_asc(config).is_some());
                    self.sound = config.map(Sound::Aac);
                    return true;
                }
                (Some(0), Some(Sound::Aac(known))) => {
                    return tag.config(2, tag.size).as_ref() == Some(known);
                }
                (Some(1), Some(Sound::Aac(_))) => 2,
                _ => return true,
            },
            (2 | 14, None | Some(Sound::Mp3)) => {
                self.sound = Some(Sound::Mp3);
                1
            }
            _ => {
                let name = match format {
                    0 | 3 => "PCM",
                    1 => "ADPCM",
                    4..=6 => "Nellymoser",
                    7 | 8 => "G.711",
                    11 => "Speex",
                    _ => "FLV",
                };
                let _ = self.other_sound.get_or_insert(name);
                return true;
            }
        };
        self.add_sound(tag.sample((skipped, tag.size), 0, true), 1024);
        true
    }

    /// One more frame of sound (of MP3, frames) that plays `length` samples.
    fn add_sound(&mut self, sample: Option<Sample>, length: u32) {
        if let Some(sample) = sample {
            self.sounds.push(sample);
            self.lengths.push(length);
        }
    }

    /// M6.1404: takes the sound `tag` with an extended header.
    fn take_extended_sound(&mut self, tag: &Tag<'_>) -> bool {
        let Some((packet, at)) = tag
            .about
            .first()
            .and_then(|first| tag.behind_signals(*first))
        else {
            return true;
        };
        let Some(parts) = tag.parts(packet, at, packet == SOUND_TRACKS) else {
            return true;
        };
        for part in parts {
            if part.packet == SOUND_SETUP {
                // MultichannelConfig: the order of the channels, then how many there are.
                self.channels = tag
                    .byte(part.at.saturating_add(1))
                    .filter(|count| *count > 0);
                continue;
            }
            if !matches!(part.packet, START | FRAMES) {
                continue;
            }
            let name = part.name.as_slice();
            if !matches!(
                name,
                b"mp4a" | b".mp3" | b"Opus" | b"ac-3" | b"ec-3" | b"fLaC"
            ) {
                let _ = self.other_sound.get_or_insert(sound_name(name));
                continue;
            }
            if *self.sound_track.get_or_insert(part.number) != part.number {
                continue;
            }
            if !self.take_sound_part(tag, &part) {
                return false;
            }
        }
        true
    }

    /// Takes a track's part of an extended sound tag: a configuration (`false` when it is not the one before), or
    /// frames.
    fn take_sound_part(&mut self, tag: &Tag<'_>, part: &Part) -> bool {
        let range = (part.at, part.end);
        let config = || tag.config(part.at, part.end).unwrap_or_default();
        if part.packet == START {
            let new = match part.name.as_slice() {
                b"mp4a" => Some(config())
                    .filter(|config| parse_asc(config).is_some())
                    .map(Sound::Aac),
                b"Opus" => Some(Sound::Opus(config())),
                b"fLaC" => codings::flac_info(&config()).map(|info| Sound::Flac(info.to_vec())),
                _ => None,
            };
            return match (new, &self.sound) {
                (Some(new), None) => {
                    self.sound = Some(new);
                    true
                }
                (Some(new), Some(known)) => new == *known,
                (None, _) => true,
            };
        }
        let length = match (part.name.as_slice(), &self.sound) {
            (b"mp4a", Some(Sound::Aac(_))) => Some(1024),
            (b".mp3", None | Some(Sound::Mp3)) => {
                self.sound = Some(Sound::Mp3);
                Some(0)
            }
            (b"Opus", None | Some(Sound::Opus(_))) => {
                let _ = self.sound.get_or_insert(Sound::Opus(Vec::new()));
                let toc = tag.bytes(part.at, 2).or_else(|| tag.bytes(part.at, 1));
                let toc = toc.unwrap_or_default();
                toc.first()
                    .and_then(|first| codings::opus_samples(*first, toc.get(1).copied()))
            }
            (b"ac-3" | b"ec-3", _) => return self.take_dolby(tag, range),
            (b"fLaC", Some(Sound::Flac(_))) => {
                let head = tag.bytes(part.at, 16.min(part.end.saturating_sub(part.at)));
                codings::flac_block(&head.unwrap_or_default())
            }
            _ => None,
        };
        if let Some(length) = length {
            self.add_sound(tag.sample(range, 0, true), length);
        }
        true
    }

    /// Takes the frames of AC-3 or E-AC-3 from `at` to `end` of `tag`: each AC-3 frame is a sample, and each frame of
    /// E-AC-3's independent substream 0 with the frames behind it until the next. `false` when the frames change their
    /// form (another recording).
    fn take_dolby(&mut self, tag: &Tag<'_>, (at, end): (u64, u64)) -> bool {
        let mut from = at;
        let mut started: Option<(u64, u32)> = None;
        while from < end {
            let head = tag
                .bytes(from, DOLBY_HEAD.min(end - from))
                .unwrap_or_default();
            let Some(frame) = codings::dolby_frame(&head) else {
                break;
            };
            let next = from.saturating_add(frame.bytes as u64);
            if next > end {
                break;
            }
            if frame.starts {
                let (name, config) = frame.entry;
                match &self.sound {
                    None => {
                        self.sound = Some(Sound::Dolby(frame.rate, frame.channels, name, config))
                    }
                    Some(Sound::Dolby(rate, _, known, _))
                        if (*rate, *known) == (frame.rate, name) => {}
                    Some(_) => return false,
                }
                if let Some((begun, samples)) = started.replace((from, frame.samples)) {
                    self.add_sound(tag.sample((begun, from), 0, true), samples);
                }
            }
            from = next;
        }
        if let Some((begun, samples)) = started {
            self.add_sound(tag.sample((begun, from), 0, true), samples);
        }
        true
    }

    /// Takes the video `tag`. `false` as for [`take_sound`](Self::take_sound).
    fn take_video(&mut self, tag: &Tag<'_>) -> bool {
        let Some(first) = tag.about.first().copied() else {
            return true;
        };
        // (The first bit: the codings since 2023, each named by four letters. M6.1404: read.)
        if first & 0x80 != 0 {
            return self.take_extended_video(tag, first);
        }
        let other = match first & 0x0F {
            7 => None,
            2 => Some("Sorenson H.263"),
            3 | 6 => Some("Screen video"),
            4 | 5 => Some("On2 VP6"),
            _ => Some("FLV"),
        };
        if let Some(other) = other {
            let _ = self.other_video.get_or_insert(other);
            return true;
        }
        // What kind of picture it is (5: none), what the tag is, and how much later than decoded it is shown.
        let (kind, &[_, packet, c0, c1, c2]) = (first >> 4, {
            let Some(about) = tag.about.first_chunk::<5>() else {
                return true;
            };
            about
        });
        match packet {
            0 => return self.take_config(Video::Avc, tag.config(5, tag.size)),
            1 if (1..=4).contains(&kind) && matches!(self.video, Some((Video::Avc, _))) => {
                // (A signed number of 24 bits.)
                let later = i64::from(i32::from_be_bytes([c0, c1, c2, 0]) >> 8);
                self.pictures
                    .extend(tag.sample((5, tag.size), later, kind == 1));
            }
            _ => {}
        }
        true
    }

    /// Takes the decoder's configuration `config` of `coding`; `false` when it is not the one before.
    fn take_config(&mut self, coding: Video, config: Option<Vec<u8>>) -> bool {
        let Some(config) = config.filter(|config| !config.is_empty()) else {
            return true;
        };
        match &self.video {
            None => {
                self.video = Some((coding, config));
                true
            }
            Some(known) => *known == (coding, config),
        }
    }

    /// M6.1404: takes the video `tag` with an extended header that starts with `first`.
    fn take_extended_video(&mut self, tag: &Tag<'_>, first: u8) -> bool {
        let kind = first >> 4 & 0x07;
        let Some((packet, at)) = tag.behind_signals(first) else {
            return true;
        };
        if kind == COMMAND && packet != METADATA {
            return true;
        }
        let Some(parts) = tag.parts(packet, at, packet == VIDEO_TRACKS) else {
            return true;
        };
        for part in parts {
            if !matches!(part.packet, START | FRAMES | FRAMES_AT_ONCE) {
                continue;
            }
            let coding = match Video::of(&part.name) {
                Ok(coding) => coding,
                Err(other) => {
                    let _ = self.other_video.get_or_insert(other);
                    continue;
                }
            };
            if *self.video_track.get_or_insert(part.number) != part.number {
                continue;
            }
            if part.packet == START {
                if !self.take_config(coding, tag.config(part.at, part.end)) {
                    return false;
                }
                continue;
            }
            if !matches!(&self.video, Some((known, _)) if *known == coding) {
                continue;
            }
            let (mut at, mut later) = (part.at, 0);
            if part.packet == FRAMES && coding.says_when_shown() {
                let Some(&[c0, c1, c2]) = tag.bytes(at, 3).as_deref() else {
                    continue;
                };
                later = i64::from(i32::from_be_bytes([c0, c1, c2, 0]) >> 8);
                at = at.saturating_add(3);
            }
            self.pictures
                .extend(tag.sample((at, part.end), later, kind == 1));
        }
        true
    }

    /// Its pictures from the first one that stands alone on, as a track.
    fn video(&self, reader: &SharedReader) -> Option<Track> {
        let (coding, config) = self.video.as_ref()?;
        let first = self.pictures.iter().position(|sample| sample.is_key)?;
        let samples = in_place(self.pictures.get(first..)?.to_vec());
        let picture = || {
            let sample = samples.first()?;
            let length = usize::try_from(sample.size).ok()?.min(PICTURE_HEAD);
            read(reader, sample.place, length)
        };
        let size = match coding {
            Video::Avc => avc_size(config),
            Video::Hevc => codings::hevc_size(config),
            // (The `av1C` may have no sequence header: then the first picture has it.)
            Video::Av1 => config
                .get(4..)
                .and_then(codings::av1_size)
                .or_else(|| codings::av1_size(&picture()?)),
            Video::Vp9 => codings::vp9_size(&picture()?),
        }?;
        let entry = match coding {
            Video::Avc => visual(b"avc1", &boxed(b"avcC", &[config]), size),
            Video::Hevc => visual(b"hvc1", &boxed(b"hvcC", &[config]), size),
            Video::Av1 => visual(b"av01", &boxed(b"av1C", &[config]), size),
            Video::Vp9 => visual(b"vp09", &codings::vpcc(config)?, size),
        }?;
        Track::of_video(samples, entry, size)
    }

    /// Its sound.
    fn sound(&self, reader: &SharedReader) -> Option<Track> {
        let lengths = &self.lengths;
        let sounds = in_place(self.sounds.clone());
        match self.sound.as_ref()? {
            Sound::Aac(config) => {
                let (_, rate, channels) = parse_asc(config)?;
                let entry = mp4a(Some(config), rate, channels)?;
                Track::of_sound(sounds, lengths, (rate, 0), entry)
            }
            Sound::Mp3 => {
                let ((length, rate, channels), frames) = mp3_frames(&sounds, reader)?;
                let entry = mp4a(None, rate, channels)?;
                let lengths = vec![length; frames.len()];
                Track::of_sound(frames, &lengths, (rate, 0), entry)
            }
            Sound::Opus(head) => {
                let (entry, skip) = codings::opus_entry(head, self.channels)?;
                Track::of_sound(sounds, lengths, (48_000, skip), entry)
            }
            Sound::Dolby(rate, channels, name, config) => {
                let entry = audible(name, (*channels, 16, *rate), config);
                Track::of_sound(sounds, lengths, (*rate, 0), entry)
            }
            Sound::Flac(info) => {
                let (entry, rate, _) = codings::flac_entry(info)?;
                Track::of_sound(sounds, lengths, (rate, 0), entry)
            }
        }
    }
}

/// The name of a coding of sound of the four letters `name` that is not read (M6.1404).
fn sound_name(name: &[u8]) -> &'static str {
    match name {
        b"ac-4" => "AC-4",
        b"mha1" | b"mhm1" => "MPEG-H 3D Audio",
        _ => "FLV",
    }
}

/// The size of the pictures of H.264 with the decoder's configuration record `avcc`: as its first sequence parameter set
/// says (14496-15 5.2.4.1.1).
fn avc_size(avcc: &[u8]) -> Option<(u32, u32)> {
    let count = *avcc.get(5)? & 0x1F;
    let length = u16::from_be_bytes(*avcc.get(6..)?.first_chunk()?);
    let sps = avcc.get(8..)?.get(..usize::from(length))?;
    let sps = (count > 0).then(|| h264_sps::parse(sps.get(1..)?))??;
    Some((sps.width, sps.height))
}

/// The frames of MP3 in `sounds`, each of which may have several, and what they have in common: the samples of one, the
/// rate and the channels. (One that goes on in the next tag, or is something else, is left out.)
fn mp3_frames(sounds: &[Sample], reader: &SharedReader) -> Option<((u32, u32, u8), Vec<Sample>)> {
    let mut form = None;
    let mut frames = Vec::with_capacity(sounds.len());
    for sound in sounds {
        let (mut from, mut time) = (0_u32, sound.decoded);
        while let Some(left) = sound.size.checked_sub(from).filter(|left| *left >= 4) {
            let place = sound.place.saturating_add(u64::from(from));
            let head = read(reader, place, 4)?;
            let Some(header) = craft_audio::mpa::parse_header(&head).ok() else {
                break;
            };
            let size = u32::try_from(header.frame_bytes).unwrap_or(0);
            let samples = u32::try_from(header.samples()).ok()?;
            let is_mono = crate::raw_mpa::header(&head).is_some_and(|header| header.mono);
            let own = (samples, header.sample_rate, if is_mono { 1 } else { 2 });
            if !(4..=left).contains(&size) || *form.get_or_insert(own) != own {
                break;
            }
            frames.push(Sample {
                place,
                size,
                decoded: time,
                shown: time,
                is_key: true,
            });
            from = from.saturating_add(size);
            time = time.saturating_add(i64::from(samples) * 1000 / i64::from(own.1.max(1)));
        }
    }
    Some((form?, frames))
}

/// What the file at `path` has that is not read: the name of its video's coding and that of its sound's. `None` for a file
/// that is not FLV.
fn unread(path: &Path) -> Option<(Option<&'static str>, Option<&'static str>)> {
    type Unread = Option<(Option<&'static str>, Option<&'static str>)>;
    static KNOWN: Answers<(), Unread> = Answers::new();
    let look = || {
        let reader: SharedReader = Arc::new(crate::read_trouble::file_reader(path).ok()?);
        if read(&reader, 0, SIGNATURE.len()).is_none_or(|head| head != SIGNATURE) {
            return Some(None);
        }
        let flv = contents(&reader)?;
        let sound = flv.other_sound.filter(|_| flv.sounds.is_empty());
        Some(Some((flv.other_video, sound)))
    };
    KNOWN.of(path, (), look).flatten()
}

/// The sound of the FLV file at `path` that its video plays without. `None` for any other file.
pub(crate) fn unread_sound(path: &Path) -> Option<&'static str> {
    unread(path)?.1
}

/// The FLV file `reader` as an MP4 file.
///
/// # Errors
///
/// What it has when that is not read.
pub(crate) fn as_mp4(reader: &SharedReader) -> Result<SharedReader, String> {
    let flv = contents(reader).ok_or("the FLV file is damaged")?;
    let video = flv.video(reader);
    if let (None, Some(other)) = (&video, flv.other_video) {
        return Err(format!(
            "its video is {other}; of FLV files, DiscCraft reads those of H.264, HEVC, AV1 and VP9"
        ));
    }
    let mut sound = flv.sound(reader);
    if let (Some(video), Some(sound)) = (&video, &mut sound) {
        sound.beside(video.starts());
    }
    let tracks: Vec<Track> = video.into_iter().chain(sound).collect();
    if tracks.is_empty() {
        return Err("the FLV file has no video and no sound that DiscCraft reads".to_owned());
    }
    Ok(crate::flv_mp4::file(&tracks, reader))
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )]

    use super::*;
    use crate::source::Source;
    use disccraft_test_support::TempDir;
    use filmcraft_frame::{PixelData, VideoFrame};
    use filmcraft_media::reader::MemReader;
    use std::path::PathBuf;
    use std::process::Command;

    /// Two seconds of pictures (each with its number) and of sound (a tone in the second half), coded as `coding` says,
    /// in the file `name`; `None` without ffmpeg.
    fn made(dir: &TempDir, name: &str, rate: &str, coding: &str) -> Option<PathBuf> {
        let Some(ffmpeg) = disccraft_test_support::ffmpeg() else {
            eprintln!("skipped: no ffmpeg");
            return None;
        };
        let path = dir.join(name);
        let pictures = format!("testsrc2=s=320x240:r={rate}:d=2");
        let sound = "aevalsrc='0.5*sin(2*PI*1000*t)*gte(t,1)':s=44100:d=2";
        let made = Command::new(ffmpeg)
            .args([
                "-v", "error", "-nostdin", "-y", "-f", "lavfi", "-i", &pictures,
            ])
            .args(["-f", "lavfi", "-i", sound])
            .args(coding.split(' '))
            .arg(&path)
            .status()
            .unwrap();
        assert!(made.success(), "{name}");
        Some(path)
    }

    /// `path` as another kind of file, its streams as they are.
    fn copied(dir: &TempDir, path: &Path, name: &str) -> PathBuf {
        let copy = dir.join(name);
        let made = Command::new(disccraft_test_support::ffmpeg().unwrap())
            .args(["-v", "error", "-nostdin", "-y", "-i"])
            .arg(path)
            .args(["-c", "copy"])
            .arg(&copy)
            .status()
            .unwrap();
        assert!(made.success(), "{name}");
        copy
    }

    /// The samples of a picture.
    fn planes(picture: &VideoFrame) -> Vec<Vec<u8>> {
        let PixelData::Yuv8 { planes, .. } = &picture.data else {
            panic!("{:?}", picture.pts);
        };
        planes.iter().map(|plane| plane.to_vec()).collect()
    }

    /// When the tone starts (seconds from the first picture).
    fn tone(source: &Source) -> f64 {
        let sound = source.audio(0, 96_000, 48_000).unwrap();
        let loud = sound.channels[0].iter().position(|value| value.abs() > 0.1);
        loud.unwrap() as f64 / 48_000.0
    }

    /// M6.1074: an FLV of H.264 (with pictures out of order) and AAC or MP3 is what the MP4 of the same streams is: the
    /// same frame rate though its times are whole milliseconds, the same pictures, and the sound where it belongs.
    #[test]
    fn flash_video_is_read_as_its_mp4() {
        let dir = TempDir::new("flv").unwrap();
        for (rate, sound) in [
            ("30", "aac"),
            ("24000/1001", "libmp3lame"),
            ("60000/1001", "aac"),
        ] {
            let coding = format!(
                "-c:v libx264 -preset veryfast -bf 2 -g 15 -pix_fmt yuv420p -c:a {sound} -b:a 128k"
            );
            let Some(mp4) = made(&dir, "x.mp4", rate, &coding) else {
                return;
            };
            let flv = copied(&dir, &mp4, &format!("{sound}{}.flv", rate.len()));
            let (one, other) = (Source::open(&mp4).unwrap(), Source::open(&flv).unwrap());
            let video = one.info().video.clone().unwrap();
            let own = other.info().video.clone().unwrap();
            assert_eq!((own.width, own.height), (320, 240));
            assert_eq!(own.frame_rate, video.frame_rate, "{rate}");
            let length = one.info().duration.0 - other.info().duration.0;
            assert!(
                length.abs() < crate::TICKS_PER_SECOND / 20,
                "{rate}: {length}"
            );
            // Its pictures are counted in frames, not in the milliseconds of the FLV (the `mdhd` of the first track).
            let reader: SharedReader =
                Arc::new(filmcraft_media::reader::FileReader::open(&flv).unwrap());
            let head = read(&as_mp4(&reader).unwrap(), 0, 1000).unwrap();
            let at = head.windows(4).position(|name| name == b"mdhd").unwrap();
            let clock = u32::from_be_bytes(*head[at + 24..].first_chunk().unwrap());
            assert_eq!(Some(clock.to_string().as_str()), rate.split('/').next());
            // (What the coder put in front of the sound is not heard: the pictures start with the file.)
            for number in [0, 1, 2, 17, 31, 47] {
                let time = video.frame_rate.tick_of(number);
                let (x, y) = (one.video_frame(time), other.video_frame(time));
                let (x, y) = (planes(&x.unwrap()), planes(&y.unwrap()));
                assert!(x == y, "{rate}: {number}");
            }
            let (one, other) = (tone(&one), tone(&other));
            assert!((one - 1.0).abs() < 0.03, "{rate}: {one}");
            assert!((other - one).abs() < 0.003, "{rate}: {other}, not {one}");
            assert_eq!(crate::unlisted_sound(&flv), None);
        }
    }

    /// M6.1074: what is in an FLV and is not read is named: the video when it is refused, the sound when the video plays
    /// without it.
    #[test]
    fn what_is_not_read_of_flash_video_is_named() {
        let dir = TempDir::new("flv-other").unwrap();
        let h264 = "-c:v libx264 -preset veryfast -pix_fmt yuv420p";
        let Some(old) = made(&dir, "old.flv", "25", "-c:v flv -c:a libmp3lame") else {
            return;
        };
        let refused = Source::open(&old).err().unwrap().to_string();
        assert!(refused.contains("its video is Sorenson H.263"), "{refused}");

        let coding = format!("{h264} -ar 22050 -ac 1 -c:a nellymoser");
        let path = made(&dir, "silent.flv", "25", &coding).unwrap();
        let source = Source::open(&path).unwrap();
        assert!(source.info().has_video());
        assert!(!source.has_audio());
        assert_eq!(crate::unlisted_sound(&path), Some("Nellymoser"));
    }

    /// M6.1074: an FLV of sound alone (radio, "audio only" downloads) is a sound file.
    #[test]
    fn flash_video_without_a_picture_is_a_sound_file() {
        let dir = TempDir::new("flv-sound").unwrap();
        let Some(path) = made(&dir, "alone.flv", "25", "-vn -c:a aac") else {
            return;
        };
        assert_eq!(has(&path), Some((true, false)));
        assert!(crate::holds_sound_alone(&path));
        let sound = Source::open_audio(&path).unwrap();
        assert!((tone(&sound) - 1.0).abs() < 0.06);
        let coding = "-c:v libx264 -preset veryfast -pix_fmt yuv420p -c:a aac";
        let film = made(&dir, "film.flv", "25", coding).unwrap();
        assert!(!crate::holds_sound_alone(&film));
        assert_eq!(has(&dir.join("none.flv")), None);
    }

    /// M6.1074: a recording that was cut off plays up to there, and whatever the bytes of a file say, it is read or refused.
    #[test]
    fn damaged_flash_video_does_no_harm() {
        let dir = TempDir::new("flv-cut").unwrap();
        let coding = "-c:v libx264 -preset veryfast -g 10 -pix_fmt yuv420p -c:a aac";
        let Some(path) = made(&dir, "whole.flv", "25", coding) else {
            return;
        };
        let whole = std::fs::read(&path).unwrap();
        let half = dir.join("half.flv");
        std::fs::write(&half, &whole[..whole.len() / 2]).unwrap();
        let source = Source::open(&half).unwrap();
        let seconds = source.info().duration.0 as f64 / crate::TICKS_PER_SECOND as f64;
        assert!((0.6..1.8).contains(&seconds), "{seconds}");

        let read_of = |bytes: Vec<u8>| {
            let reader: SharedReader = Arc::new(MemReader(bytes.into()));
            as_mp4(&reader)
        };
        for length in (0..whole.len()).step_by(97) {
            let _ = read_of(whole[..length].to_vec());
        }
        // Each byte of the heads of the first tags as high as it goes, and as low.
        for at in 0..1500.min(whole.len()) {
            for value in [0xFF, 0x80, 0x00] {
                let mut bytes = whole.clone();
                bytes[at] = value;
                let _ = read_of(bytes);
            }
        }
        // A tag that says it is longer than the file, one of no length, and nothing but a header.
        let head = [b'F', b'L', b'V', 1, 5, 0, 0, 0, 9, 0, 0, 0, 0];
        for tag in [
            &[9, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0, 0, 0, 0][..],
            &[8; 11],
            &[9, 0, 0, 0],
            &[],
        ] {
            assert!(read_of([&head[..], tag].concat()).is_err());
        }
    }

    /// The FLV `bytes` with the time of its `number`th frame of H.264 or AAC in a tag of the kind `kind` (from 0; from
    /// the end when it is less) as `time` (milliseconds, its 32 bits as the tag has them).
    fn retimed(bytes: &[u8], kind: u8, number: isize, time: u32) -> Vec<u8> {
        let first = u32::from_be_bytes(bytes[5..9].try_into().unwrap()) as usize;
        let (mut heads, mut at) = (Vec::new(), first + 4);
        while at + 11 <= bytes.len() {
            let size =
                u32::from_be_bytes([0, bytes[at + 1], bytes[at + 2], bytes[at + 3]]) as usize;
            if bytes[at] == kind && bytes.get(at + 12) == Some(&1) {
                heads.push(at);
            }
            at += 11 + size + 4;
        }
        let number = if number < 0 {
            heads.len().checked_add_signed(number).unwrap()
        } else {
            number.unsigned_abs()
        };
        let [high, t0, t1, t2] = time.to_be_bytes();
        let mut file = bytes.to_vec();
        file[heads[number] + 4..heads[number] + 8].copy_from_slice(&[t0, t1, t2, high]);
        file
    }

    /// M6.1434: a tag whose time is damaged (a picture's or a sound's; the first, one in the middle or the last; days
    /// earlier or hours later than those beside it) neither stops an FLV from being read (FilmCraft counted the frame
    /// that lasted from then on: an overflow) nor makes its 2 seconds last hours: it plays as it did, with the same
    /// pictures and its sound where it was.
    #[test]
    fn a_damaged_time_does_no_harm() {
        let dir = TempDir::new("flv-time").unwrap();
        let coding = "-c:v libx264 -preset veryfast -g 10 -pix_fmt yuv420p -c:a aac";
        let Some(film) = made(&dir, "film.flv", "25", coding) else {
            return;
        };
        let sound = made(&dir, "sound.flv", "25", "-vn -c:a aac").unwrap();
        let (film_bytes, sound_bytes) = (
            std::fs::read(&film).unwrap(),
            std::fs::read(&sound).unwrap(),
        );
        let (film, sound) = (
            Source::open(&film).unwrap(),
            Source::open_audio(&sound).unwrap(),
        );
        let rate = film.info().video.clone().unwrap().frame_rate;
        let (early, late) = (0x8000_0000, 0x0080_0000);
        for (kind, number, time) in [
            (9, 0, early),
            (9, 20, early),
            (9, 20, late),
            (9, -1, late),
            (8, 0, early),
            (8, 20, late),
            (8, -1, late),
        ] {
            let name = format!("{kind}-{number}-{time:x}.flv");
            let path = dir.join(&name);
            std::fs::write(&path, retimed(&film_bytes, kind, number, time)).unwrap();
            let damaged = Source::open(&path).unwrap();
            let off = damaged.info().duration.0 - film.info().duration.0;
            assert!(off.abs() < crate::TICKS_PER_SECOND / 10, "{name}: {off}");
            for number in [0, 19, 20, 21, 49] {
                let time = rate.tick_of(number);
                let (x, y) = (film.video_frame(time), damaged.video_frame(time));
                assert!(
                    planes(&x.unwrap()) == planes(&y.unwrap()),
                    "{name}: {number}"
                );
            }
            assert!((tone(&damaged) - tone(&film)).abs() < 0.001, "{name}");

            std::fs::write(&path, retimed(&sound_bytes, 8, number, time)).unwrap();
            let damaged = Source::open_audio(&path).unwrap();
            let off = damaged.info().duration.0 - sound.info().duration.0;
            assert!(
                off.abs() < crate::TICKS_PER_SECOND / 10,
                "sound {name}: {off}"
            );
            assert!(
                (tone(&damaged) - tone(&sound)).abs() < 0.001,
                "sound {name}"
            );
        }
    }

    /// A number of 24 bits.
    fn three(number: usize) -> [u8; 3] {
        let [_, rest @ ..] = u32::try_from(number).unwrap().to_be_bytes();
        rest
    }

    /// A tag of the kind `kind` at `time` (milliseconds) with the contents `body`, and the size behind it.
    fn tag(kind: u8, time: u32, body: &[u8]) -> Vec<u8> {
        let length = u32::try_from(body.len()).unwrap();
        let [high, t0, t1, t2] = time.to_be_bytes();
        let head = [
            &[kind][..],
            &three(body.len()),
            &[t0, t1, t2, high, 0, 0, 0],
        ]
        .concat();
        [&head[..], body, &(length + 11).to_be_bytes()].concat()
    }

    /// The FLV `bytes` with the contents of each tag of sound (8) and video (9) as `change` makes them: none, one or
    /// more tags at its time for each.
    fn retagged(bytes: &[u8], change: &mut dyn FnMut(u8, &[u8]) -> Vec<Vec<u8>>) -> Vec<u8> {
        let first = u32::from_be_bytes(bytes[5..9].try_into().unwrap()) as usize;
        let mut file = bytes[..first + 4].to_vec();
        let mut at = first + 4;
        while at + 11 <= bytes.len() {
            let size =
                u32::from_be_bytes([0, bytes[at + 1], bytes[at + 2], bytes[at + 3]]) as usize;
            let (head, body) = (&bytes[at..at + 11], &bytes[at + 11..at + 11 + size]);
            let time = u32::from_be_bytes([head[7], head[4], head[5], head[6]]);
            let bodies = match head[0] {
                8 | 9 => change(head[0], body),
                _ => vec![body.to_vec()],
            };
            for body in bodies {
                file.extend(tag(head[0], time, &body));
            }
            at += 11 + size + 4;
        }
        file
    }

    /// The extended contents `body` of a tag of the kind `kind` in another form that says the same (Enhanced RTMP v2):
    /// `form` 0, behind two ModEx signals (of a length in 16 bits, and the time in nanoseconds); 1, as the one track of
    /// a multitrack tag; 2, before a second track of the same coding that is not read; 3, behind a track of a coding
    /// that is not read. `None` for other contents.
    fn reformed(kind: u8, body: &[u8], form: u8) -> Option<Vec<u8>> {
        let (&first, rest) = body.split_first()?;
        let (packet, top) = (first & 0x0F, first & 0xF0);
        let (tracks, other): (u8, &[u8; 4]) = match kind {
            8 => (5, b"ac-4"),
            _ => (6, b"vp08"),
        };
        let is_extended = match kind {
            8 => first >> 4 == 9,
            _ => first & 0x80 != 0 && (first >> 4 & 7 != 5 || packet == 4),
        };
        if !is_extended || rest.len() < 4 || packet == 7 || packet == tracks {
            return None;
        }
        let (name, data) = rest.split_at(4);
        let size = three(data.len());
        Some(match form {
            0 => {
                let signals = [
                    top | 7,
                    255,
                    0,
                    3,
                    9,
                    9,
                    9,
                    9,
                    0xF7,
                    2,
                    1,
                    0x86,
                    0xA0,
                    packet,
                ];
                [&signals[..], name, data].concat()
            }
            1 => [&[top | tracks, packet][..], name, &[0], data].concat(),
            2 => {
                let head = [&[top | tracks, 1 << 4 | packet][..], name].concat();
                [&head[..], &[0], &size, data, &[1], &size, data].concat()
            }
            _ => {
                let unread = [&[3][..], &three(5), &[1, 2, 3, 4, 5]].concat();
                let head = [&[top | tracks, 2 << 4 | packet][..], other, &unread].concat();
                [&head[..], name, &[0], &size, data].concat()
            }
        })
    }

    /// Whether the FLV `bytes` (written to `name`) plays as the file `plain`: as long, at the same frame rate, the same
    /// pictures wherever they are looked up, and the sound where it was.
    fn plays_as(dir: &TempDir, name: &str, bytes: Vec<u8>, plain: &Path) {
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        let (one, other) = (Source::open(plain).unwrap(), Source::open(&path).unwrap());
        assert_eq!(one.info().duration, other.info().duration, "{name}");
        let rate = one.info().video.clone().unwrap().frame_rate;
        let own = other.info().video.clone().unwrap();
        assert_eq!(
            (own.frame_rate, own.width, own.height),
            (rate, 320, 240),
            "{name}"
        );
        for number in [40, 3, 17, 0, 46, 31] {
            let time = rate.tick_of(number);
            let (x, y) = (
                one.video_frame(time).unwrap(),
                other.video_frame(time).unwrap(),
            );
            assert!(planes(&x) == planes(&y), "{name}: {number}");
        }
        let (one, other) = (tone(&one), tone(&other));
        assert!((other - one).abs() < 0.001, "{name}: {other}, not {one}");
    }

    /// M6.1404: an FLV of HEVC, AV1 or VP9 (the codings since 2023, as recorders write them), and of Opus, AC-3, E-AC-3
    /// or FLAC beside them, is what the MP4 of the same streams is: the same frame rate, the same pictures (HEVC's out
    /// of order) wherever they are looked up, and the sound where it belongs.
    #[test]
    fn enhanced_flash_video_is_read_as_its_mp4() {
        let dir = TempDir::new("flv-enhanced").unwrap();
        let x265 = "libx265 -preset ultrafast -x265-params bframes=3:keyint=15:log-level=error";
        for (rate, video, sound) in [
            ("30", x265, "libopus"),
            ("24000/1001", "libsvtav1 -preset 12 -g 15", "ac3"),
            (
                "25",
                "libvpx-vp9 -deadline realtime -cpu-used 8 -g 15",
                "eac3",
            ),
            ("60000/1001", x265, "flac"),
            ("30", "libx264 -preset veryfast -bf 2 -g 15", "eac3"),
        ] {
            let what = format!("{video} {sound}");
            let coding = format!("-c:v {video} -pix_fmt yuv420p -c:a {sound}");
            let Some(mp4) = made(&dir, "x.mp4", rate, &coding) else {
                return;
            };
            let flv = copied(&dir, &mp4, "x.flv");
            let (one, other) = (Source::open(&mp4).unwrap(), Source::open(&flv).unwrap());
            let video = one.info().video.clone().unwrap();
            let own = other.info().video.clone().unwrap();
            assert_eq!((own.width, own.height), (320, 240), "{what}");
            assert_eq!(own.frame_rate, video.frame_rate, "{what}");
            let length = one.info().duration.0 - other.info().duration.0;
            assert!(
                length.abs() < crate::TICKS_PER_SECOND / 20,
                "{what}: {length}"
            );
            for number in [40, 3, 17, 0, 46, 31] {
                let time = video.frame_rate.tick_of(number);
                let (x, y) = (one.video_frame(time), other.video_frame(time));
                let (x, y) = (planes(&x.unwrap()), planes(&y.unwrap()));
                assert!(x == y, "{what}: {number}");
            }
            let (one, other) = (tone(&one), tone(&other));
            assert!((one - 1.0).abs() < 0.03, "{what}: {one}");
            assert!((other - one).abs() < 0.003, "{what}: {other}, not {one}");
            assert_eq!(crate::unlisted_sound(&flv), None, "{what}");
        }
    }

    /// M6.1404: what Enhanced RTMP lets a tag say in other ways is read as the same: behind ModEx signals, as the one
    /// track of a multitrack tag, before a second track of the same coding, behind a track of a coding that is not read;
    /// pictures without their composition time when it is 0, commands, the end of the sequence; and H.264, AAC and MP3
    /// named by their four letters.
    #[test]
    fn every_form_of_an_enhanced_tag_is_read() {
        let dir = TempDir::new("flv-forms").unwrap();
        let x265 =
            "-c:v libx265 -preset ultrafast -x265-params bframes=3:keyint=15:log-level=error";
        let coding = format!("{x265} -pix_fmt yuv420p -c:a libopus");
        let Some(plain) = made(&dir, "plain.flv", "30", &coding) else {
            return;
        };
        let bytes = std::fs::read(&plain).unwrap();
        for form in 0..4 {
            let changed = retagged(&bytes, &mut |kind, body| {
                vec![reformed(kind, body, form).unwrap_or_else(|| body.to_vec())]
            });
            plays_as(&dir, &format!("form{form}.flv"), changed, &plain);
        }
        let mut changed = retagged(&bytes, &mut |kind, body| {
            let (first, name) = (body[0], &body[1..5]);
            if kind != 9 || first & 0x80 == 0 || first & 0x0F != 1 {
                return vec![body.to_vec()];
            }
            // (A command: where seeking starts.)
            let mut tags = Vec::new();
            if first >> 4 & 7 == 1 {
                tags.push(vec![0xD1, 0]);
            }
            match &body[5..8] {
                [0, 0, 0] => tags.push([&[first & 0xF0 | 3][..], name, &body[8..]].concat()),
                _ => tags.push(body.to_vec()),
            }
            tags
        });
        changed.extend(tag(9, 2000, b"\x92hvc1"));
        plays_as(&dir, "framesx.flv", changed, &plain);
        // Opus without its header, which may be left out: of as many channels as its MultichannelConfig says.
        let changed = retagged(&bytes, &mut |kind, body| match (kind, body) {
            (8, [0x90, b'O', b'p', b'u', b's', ..]) => vec![b"\x90Opus".to_vec()],
            _ => vec![body.to_vec()],
        });
        plays_as(&dir, "headless.flv", changed, &plain);

        for sound in ["aac", "libmp3lame"] {
            let coding =
                format!("-c:v libx264 -preset veryfast -bf 2 -pix_fmt yuv420p -c:a {sound}");
            let plain = made(&dir, &format!("{sound}.flv"), "30", &coding).unwrap();
            let bytes = std::fs::read(&plain).unwrap();
            let changed = retagged(&bytes, &mut |kind, body| {
                vec![match (kind, body) {
                    (8, [first, 0, config @ ..]) if first >> 4 == 10 => {
                        [&[0x90][..], b"mp4a", config].concat()
                    }
                    (8, [first, 1, frames @ ..]) if first >> 4 == 10 => {
                        [&[0x91][..], b"mp4a", frames].concat()
                    }
                    (8, [first, frames @ ..]) if first >> 4 == 2 => {
                        [&[0x91][..], b".mp3", frames].concat()
                    }
                    (9, [first, packet, c0, c1, c2, data @ ..]) if first & 0x0F == 7 => {
                        let top = 0x80 | (first & 0x70);
                        match packet {
                            0 => [&[top][..], b"avc1", data].concat(),
                            1 => [&[top | 1][..], b"avc1", &[*c0, *c1, *c2], data].concat(),
                            _ => [&[top | 2][..], b"avc1"].concat(),
                        }
                    }
                    _ => body.to_vec(),
                }]
            });
            plays_as(&dir, &format!("{sound}-named.flv"), changed, &plain);
        }
    }

    /// M6.1404: of the codings since 2023, those that are not read are named, by their four letters: VP8 and VVC are
    /// refused, and AC-4 is the sound the video plays without.
    #[test]
    fn what_is_not_read_of_enhanced_flash_video_is_named() {
        let dir = TempDir::new("flv-enhanced-other").unwrap();
        let coding = "-c:v libx265 -x265-params log-level=error -pix_fmt yuv420p -c:a libopus";
        let Some(path) = made(&dir, "hevc.flv", "25", coding) else {
            return;
        };
        let bytes = std::fs::read(&path).unwrap();
        let renamed = |kind: u8, name: &[u8; 4]| {
            let changed = retagged(&bytes, &mut |of, body| {
                let mut body = body.to_vec();
                let is_extended = body.len() >= 5 && body[0] & 0x80 != 0;
                if of == kind && is_extended {
                    body[1..5].copy_from_slice(name);
                }
                vec![body]
            });
            let path = dir.join(format!("{}.flv", String::from_utf8_lossy(name)));
            std::fs::write(&path, changed).unwrap();
            path
        };
        for (name, said) in [(b"vp08", "VP8"), (b"vvc1", "VVC (H.266)")] {
            let refused = Source::open(&renamed(9, name)).err().unwrap().to_string();
            let expected = format!(
                "its video is {said}; of FLV files, DiscCraft reads those of H.264, HEVC, AV1 and VP9"
            );
            assert!(refused.contains(&expected), "{refused}");
        }
        let path = renamed(8, b"ac-4");
        let source = Source::open(&path).unwrap();
        assert!(source.info().has_video());
        assert!(!source.has_audio());
        assert_eq!(crate::unlisted_sound(&path), Some("AC-4"));
    }

    /// M6.1404: an FLV of the codings since 2023 that was cut off plays up to there; whatever its bytes say, in any form
    /// of its tags, it is read or refused; and tags that say they have more than they have are passed over.
    #[test]
    fn damaged_enhanced_flash_video_does_no_harm() {
        let dir = TempDir::new("flv-enhanced-cut").unwrap();
        let x265 = "libx265 -preset ultrafast -x265-params keyint=10:log-level=error";
        let mut files = Vec::new();
        for (video, sound) in [
            (x265, "libopus"),
            ("libsvtav1 -preset 12 -g 10", "eac3"),
            ("libvpx-vp9 -deadline realtime -cpu-used 8 -g 10", "flac"),
        ] {
            let coding = format!("-c:v {video} -pix_fmt yuv420p -c:a {sound}");
            let Some(path) = made(&dir, "x.flv", "25", &coding) else {
                return;
            };
            files.push(std::fs::read(&path).unwrap());
        }
        for form in [0, 3] {
            let changed = retagged(&files[0], &mut |kind, body| {
                vec![reformed(kind, body, form).unwrap_or_else(|| body.to_vec())]
            });
            files.push(changed);
        }
        let read_of = |bytes: Vec<u8>| {
            let reader: SharedReader = Arc::new(MemReader(bytes.into()));
            as_mp4(&reader)
        };
        for (number, whole) in files.iter().enumerate() {
            assert!(read_of(whole.clone()).is_ok(), "{number}");
            let half = read_of(whole[..whole.len() / 2].to_vec());
            assert!(half.is_ok(), "{number}");
            for length in (0..whole.len()).step_by(97) {
                let _ = read_of(whole[..length].to_vec());
            }
            for at in 0..1500.min(whole.len()) {
                for value in [0xFF, 0x80, 0x00] {
                    let mut bytes = whole.clone();
                    bytes[at] = value;
                    let _ = read_of(bytes);
                }
            }
        }
        // Signals, tracks, configurations and frames that go on past their tag, and tags with nothing behind the header.
        let head = [b'F', b'L', b'V', 1, 5, 0, 0, 0, 9, 0, 0, 0, 0];
        for (kind, body) in [
            (9, &[0x87, 255, 0xFF, 0xFF][..]),
            (9, &[0x87, 0, 1, 0x07]),
            (9, b"\x96\x10hvc1\x00\xFF\xFF\xFF\x01\x02"),
            (9, &[0x96, 0x20]),
            (9, b"\x96\x20hvc1\x00\x00\x00\x00"),
            (9, b"\x90hvc1\x01\x02\x03"),
            (9, b"\x91av01\x0a\x0b"),
            (9, &[0x80]),
            (8, &[0x90]),
            (8, &[0x97, 0]),
            (8, &[0x95, 0x21]),
            (8, b"\x90Opus\x01\x02\x03"),
            (8, b"\x91ec-3\x0b\x77\x07\xff\x00\x00\x00\x00"),
            (8, b"\x90fLaC\x00\x01"),
        ] {
            let file = [&head[..], &tag(kind, 0, body), &tag(kind, 40, body)].concat();
            assert!(read_of(file).is_err(), "{body:?}");
        }
    }
}
