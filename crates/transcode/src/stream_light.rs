//! M6.1513: the light an HDR film's stream says of itself, where its file says nothing of it beside the stream. A film
//! of PQ that says how bright it goes is read for that light ([`crate::bright_film`], M6.1123), but only where its file
//! said it (an MP4's or a MOV's `clli` and `mdcv`, a Matroska track's colours): an MP4 copied out of a stream, a
//! transport stream (a UHD Blu-ray's `.m2ts`, a recording) and a Matroska file made without them were taken to go to
//! 1,000 cd/m², and their highlights brighter than that were all white, though the stream said otherwise.
//!
//! The stream says it in SEI messages before the slices of its pictures (and an MP4's sample entry may hold them too):
//! the mastering display colour volume (payload 137) and the content light level (payload 144), ITU-T H.265 (08/2021)
//! 7.3.2.4, 7.3.5, D.2.28 and D.2.35; H.264 (08/2021) has the same two in its Annex D, by the same payload numbers.

use std::path::Path;

use craft_media::ByteSource;
use craft_media::isobmff::{self, AvcConfig, CodecConfig, HevcConfig, MasteringDisplay};
use filmcraft_color::HdrMetadata;

/// The most bytes of a picture that are looked through: its SEI messages come before its slices.
const FIRST_BYTES: usize = 256 * 1024;
/// The most NAL units of one picture looked at.
const MOST_UNITS: usize = 256;
/// The most SEI messages of one NAL unit looked at.
const MOST_MESSAGES: usize = 64;
/// The most packets of a Matroska file read for the first one of its video.
const MOST_PACKETS: usize = 4096;
/// The SEI payload of the mastering display colour volume.
const MASTERING_DISPLAY: u32 = 137;
/// The SEI payload of the content light level.
const CONTENT_LIGHT: u32 = 144;

/// The coding of a stream's NAL units.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Coding {
    Hevc,
    Avc,
}

impl Coding {
    /// The length of the header of `unit` (a NAL unit with its header), where it is an SEI unit that may say the light:
    /// H.265's prefix SEI (39), H.264's SEI (6).
    fn sei(self, unit: &[u8]) -> Option<usize> {
        let first = *unit.first()?;
        match self {
            Self::Hevc => (((first >> 1) & 0x3F) == 39).then_some(2),
            Self::Avc => ((first & 0x1F) == 6).then_some(1),
        }
    }

    /// Whether `unit` is a slice of a picture: what comes after the SEI messages that are looked for.
    fn is_slice(self, unit: &[u8]) -> bool {
        let Some(&first) = unit.first() else {
            return false;
        };
        match self {
            Self::Hevc => ((first >> 1) & 0x3F) < 32,
            Self::Avc => (1..=5).contains(&(first & 0x1F)),
        }
    }
}

/// What the SEI messages say of the light.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub(crate) struct Said {
    /// MaxCLL (cd/m²), where it says one other than 0.
    pub(crate) max_cll: Option<f32>,
    /// The mastering display's brightest light (cd/m²), where it says one other than 0.
    pub(crate) mastering_max_nits: Option<f32>,
}

impl Said {
    /// Whether it says both.
    fn says_all(self) -> bool {
        self.max_cll.is_some() && self.mastering_max_nits.is_some()
    }

    /// What either says, `self` first.
    fn or(self, other: Self) -> Self {
        Self {
            max_cll: self.max_cll.or(other.max_cll),
            mastering_max_nits: self.mastering_max_nits.or(other.mastering_max_nits),
        }
    }

    /// What the SEI units of `units` (NAL units with their headers, in order) say before the first slice.
    pub(crate) fn of_units<'a>(coding: Coding, units: impl IntoIterator<Item = &'a [u8]>) -> Self {
        let mut said = Self::default();
        for unit in units.into_iter().take(MOST_UNITS) {
            if coding.is_slice(unit) {
                break;
            }
            let Some(header) = coding.sei(unit) else {
                continue;
            };
            said.read_messages(&unescaped(unit.get(header..).unwrap_or_default()));
        }
        said
    }

    /// The SEI messages of `rbsp` (7.3.5: each one's type and size as runs of 0xFF and a last byte). An earlier one is
    /// not taken the place of by a later one.
    fn read_messages(&mut self, rbsp: &[u8]) {
        let mut at = 0usize;
        for _ in 0..MOST_MESSAGES {
            // (What is left at the end is the RBSP's trailing bits.)
            if rbsp.len().saturating_sub(at) < 2 {
                return;
            }
            let Some((kind, after)) = coded_number(rbsp, at) else {
                return;
            };
            let Some((size, body)) = coded_number(rbsp, after) else {
                return;
            };
            let Some(end) = usize::try_from(size)
                .ok()
                .and_then(|size| body.checked_add(size))
            else {
                return;
            };
            let Some(payload) = rbsp.get(body..end) else {
                return;
            };
            match kind {
                // D.2.28: three primaries and the white point, then the brightest and the darkest light in 0.0001 cd/m².
                MASTERING_DISPLAY if self.mastering_max_nits.is_none() => {
                    self.mastering_max_nits = MasteringDisplay::parse(payload)
                        .map(|display| display.max_nits())
                        .and_then(nits);
                }
                // D.2.35: max_content_light_level and max_pic_average_light_level, in cd/m².
                CONTENT_LIGHT if self.max_cll.is_none() => {
                    self.max_cll = payload
                        .first_chunk::<2>()
                        .map(|&bytes| f64::from(u16::from_be_bytes(bytes)))
                        .and_then(nits);
                }
                _ => {}
            }
            at = end;
        }
    }
}

/// A light of more than 0 cd/m², as the media reader keeps it.
#[allow(clippy::cast_possible_truncation)]
fn nits(value: f64) -> Option<f32> {
    // (No light is near f32's largest.)
    (value.is_finite() && value > 0.0).then_some(value as f32)
}

/// A number coded as bytes of 0xFF, each 255 more, and a last byte (7.3.5), from `at`; and where what follows begins.
fn coded_number(bytes: &[u8], mut at: usize) -> Option<(u32, usize)> {
    let mut value = 0u32;
    loop {
        let byte = *bytes.get(at)?;
        at += 1;
        value = value.checked_add(u32::from(byte))?;
        if byte != 0xFF {
            return Some((value, at));
        }
    }
}

/// `escaped` without its emulation prevention bytes (7.4.2: the 3 of each 0x000003).
fn unescaped(escaped: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(escaped.len());
    let mut zeros = 0usize;
    for &byte in escaped {
        if zeros >= 2 && byte == 3 {
            zeros = 0;
            continue;
        }
        zeros = if byte == 0 { zeros + 1 } else { 0 };
        out.push(byte);
    }
    out
}

/// The NAL units of `bytes`, each after its length in `size` bytes (ISO/IEC 14496-15: an MP4's and a Matroska file's
/// samples). Those that are whole: a length that goes past the end ends them.
fn length_prefixed(bytes: &[u8], size: usize) -> Vec<&[u8]> {
    let mut units = Vec::new();
    if !(1..=4).contains(&size) {
        return units;
    }
    let mut at = 0usize;
    while units.len() < MOST_UNITS {
        let Some(head) = bytes.get(at..at.saturating_add(size)) else {
            break;
        };
        let length = head
            .iter()
            .fold(0usize, |length, &byte| (length << 8) | usize::from(byte));
        let start = at + size;
        let Some(unit) = start
            .checked_add(length)
            .and_then(|end| bytes.get(start..end))
        else {
            break;
        };
        units.push(unit);
        at = start + length;
    }
    units
}

/// The NAL units of `bytes` after their start codes (H.265 and H.264 Annex B: a transport stream's).
fn annex_b(bytes: &[u8]) -> Vec<&[u8]> {
    let starts: Vec<usize> = bytes
        .windows(3)
        .enumerate()
        .filter(|(_, window)| *window == [0, 0, 1])
        .map(|(at, _)| at + 3)
        .take(MOST_UNITS + 1)
        .collect();
    let mut units = Vec::new();
    for (index, &start) in starts.iter().enumerate() {
        let end = starts
            .get(index + 1)
            .map_or(bytes.len(), |next| next.saturating_sub(3));
        let mut unit = bytes.get(start..end).unwrap_or_default();
        // (The zeros before the next start code are neither unit's.)
        while let Some(rest) = unit.strip_suffix(&[0]) {
            unit = rest;
        }
        if !unit.is_empty() {
            units.push(unit);
        }
    }
    units
}

/// M6.1513: what the stream of the video of the file `path` says of its light: in an MP4's or a MOV's sample entry and
/// first sample, a Matroska file's track and first block of video, or the pictures at the head of a transport stream,
/// of HEVC or H.264. `None` where it says nothing, and for any other file.
pub(crate) fn said_in(path: &Path) -> Option<HdrMetadata> {
    let mut file = crate::read_trouble::open_file(path).ok()?;
    let mut magic = [0u8; 8];
    std::io::Read::read_exact(&mut file, &mut magic).ok()?;
    let boxes = [*b"ftyp", *b"moov", *b"mdat", *b"wide", *b"free", *b"skip"];
    let said = match magic {
        [0x1A, 0x45, 0xDF, 0xA3, ..] => in_matroska(path),
        [_, _, _, _, kind @ ..] if boxes.contains(&kind) => in_mp4(&file),
        _ => in_transport_stream(path),
    }?;
    (said.max_cll.is_some() || said.mastering_max_nits.is_some()).then(|| HdrMetadata {
        max_cll: said.max_cll,
        mastering_max_nits: said.mastering_max_nits,
        ..HdrMetadata::default()
    })
}

/// What the NAL units of an `hvcC` record's arrays say (they may hold SEI units: ISO/IEC 14496-15 8.3.3), and the
/// length of its samples' lengths.
fn of_hevc(config: &HevcConfig) -> (Said, usize) {
    let units = config
        .arrays
        .iter()
        .flat_map(|array| array.nalus.iter().map(Vec::as_slice));
    (
        Said::of_units(Coding::Hevc, units),
        usize::from(config.length_size),
    )
}

/// [`said_in`] an MP4 or a MOV.
fn in_mp4(source: &crate::read_trouble::ReadFile) -> Option<Said> {
    let file = isobmff::open(source).ok()?;
    let track = file
        .track_of_kind(isobmff::TrackKind::Video)
        .and_then(|track| file.tracks.get(track))?;
    let ((said, size), coding) = match &track.entries.first()?.codec {
        CodecConfig::Hevc(config) => (of_hevc(config), Coding::Hevc),
        CodecConfig::Avc(config) => (
            (Said::default(), usize::from(config.length_size)),
            Coding::Avc,
        ),
        _ => return None,
    };
    let Some(sample) = track.samples.first() else {
        return Some(said);
    };
    let length = usize::try_from(sample.size).ok()?.min(FIRST_BYTES);
    let end = sample.offset.checked_add(u64::try_from(length).ok()?)?;
    if end > source.len() {
        return Some(said);
    }
    let mut bytes = vec![0u8; length];
    if source.read_at(sample.offset, &mut bytes).is_err() {
        return Some(said);
    }
    Some(said.or(Said::of_units(coding, length_prefixed(&bytes, size))))
}

/// [`said_in`] a Matroska file.
fn in_matroska(path: &Path) -> Option<Said> {
    use craft_media::matroska::{Codec, Demuxer, OpenOptions, TrackKind};
    let options = OpenOptions {
        index: false,
        verify_crc: false,
        index_limit: None,
    };
    let mut demuxer =
        Demuxer::with_options(crate::read_trouble::open_file(path).ok()?, options).ok()?;
    let number = demuxer.file().track_of_kind(TrackKind::Video)?;
    let track = demuxer.file().tracks.get(number)?;
    // Compressed or encrypted frames are not read.
    if !track.encodings.is_empty() {
        return None;
    }
    let ((said, size), coding) = match &track.codec {
        Codec::Hevc { hvcc } => (of_hevc(&HevcConfig::parse(hvcc).ok()?), Coding::Hevc),
        Codec::Avc { avcc } => {
            let config = AvcConfig::parse(avcc).ok()?;
            (
                (Said::default(), usize::from(config.length_size)),
                Coding::Avc,
            )
        }
        _ => return None,
    };
    for _ in 0..MOST_PACKETS {
        match demuxer.next_packet() {
            Ok(Some(packet)) if packet.track == number => {
                let bytes = packet.data.get(..FIRST_BYTES).unwrap_or(&packet.data);
                return Some(said.or(Said::of_units(coding, length_prefixed(bytes, size))));
            }
            Ok(Some(_)) => {}
            _ => break,
        }
    }
    Some(said)
}

/// [`said_in`] a transport stream: the PES packets of its first programme's video in the file's head (ISO/IEC 13818-1
/// 2.4.3.2 and 2.4.3.6; HEVC is stream type 0x24, H.264 0x1B), each one picture, until one says both (a recording may
/// start at a picture that says neither).
fn in_transport_stream(path: &Path) -> Option<Said> {
    use crate::ts_streams::{head_of, packets, payload, pes_payload, programme_map};
    let head = head_of(path)?;
    let (layout, streams) = programme_map(&head)?;
    let (coding, pid) = streams.iter().find_map(|(kind, pid, _)| match kind {
        0x24 => Some((Coding::Hevc, *pid)),
        0x1B => Some((Coding::Avc, *pid)),
        _ => None,
    })?;
    let of_pes = |pes: &[u8]| {
        pes_payload(pes).map_or_else(Said::default, |data| Said::of_units(coding, annex_b(data)))
    };
    let mut said = Said::default();
    let mut pes: Option<Vec<u8>> = None;
    for packet in packets(&head, layout) {
        let Some((on, bytes)) = payload(packet) else {
            continue;
        };
        if on != pid {
            continue;
        }
        // Its payload unit start indicator: a PES packet starts here.
        if packet.get(1).is_some_and(|byte| byte & 0x40 != 0) {
            if let Some(done) = pes.replace(bytes.to_vec()) {
                said = said.or(of_pes(&done));
                if said.says_all() {
                    return Some(said);
                }
            }
        } else if let Some(collected) = pes
            .as_mut()
            .filter(|collected| collected.len() < FIRST_BYTES)
        {
            collected.extend_from_slice(bytes);
        }
    }
    Some(pes.map_or(said, |last| said.or(of_pes(&last))))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::{Coding, Said, annex_b, length_prefixed, unescaped};

    /// An H.265 prefix SEI unit with `messages` (type, payload).
    fn sei(messages: &[(u32, Vec<u8>)]) -> Vec<u8> {
        let mut unit = vec![39 << 1, 1];
        let push = |unit: &mut Vec<u8>, mut value: usize| {
            while value >= 255 {
                unit.push(0xFF);
                value -= 255;
            }
            unit.push(u8::try_from(value).unwrap());
        };
        for (kind, payload) in messages {
            push(&mut unit, usize::try_from(*kind).unwrap());
            push(&mut unit, payload.len());
            unit.extend_from_slice(payload);
        }
        unit.push(0x80);
        unit
    }

    /// The mastering display of BT.2020's primaries at `max` cd/m² and 0.005 at the least.
    fn mastering(max: u32) -> Vec<u8> {
        let mut payload = Vec::new();
        for value in [
            13_250u16, 34_500, 7_500, 3_000, 34_000, 16_000, 15_635, 16_450,
        ] {
            payload.extend_from_slice(&value.to_be_bytes());
        }
        payload.extend_from_slice(&(max * 10_000).to_be_bytes());
        payload.extend_from_slice(&50u32.to_be_bytes());
        payload
    }

    /// M6.1513: the two messages are read before the first slice, after other messages (a long one too), in either
    /// order; a light of 0 says nothing; those after a slice and those of another coding are not read, nor those cut
    /// short.
    #[test]
    fn the_light_is_read_of_the_sei_messages() {
        let light = vec![0x0F, 0xA0, 0x01, 0x90];
        let unit = sei(&[
            (5, vec![1; 300]),
            (144, light.clone()),
            (137, mastering(4000)),
        ]);
        let said = Said::of_units(Coding::Hevc, [&unit[..]]);
        assert_eq!(said.max_cll, Some(4000.0));
        assert_eq!(said.mastering_max_nits, Some(4000.0));
        let unit = sei(&[(137, mastering(1000)), (144, vec![0x02, 0x58, 0, 0])]);
        let said = Said::of_units(Coding::Hevc, [&unit[..]]);
        assert_eq!(
            (said.max_cll, said.mastering_max_nits),
            (Some(600.0), Some(1000.0))
        );
        let zero = sei(&[(144, vec![0, 0, 0, 0])]);
        assert_eq!(Said::of_units(Coding::Hevc, [&zero[..]]), Said::default());
        let slice = [1 << 1, 1, 0xAA];
        let later = sei(&[(144, light)]);
        assert_eq!(
            Said::of_units(Coding::Hevc, [&slice[..], &later[..]]),
            Said::default()
        );
        let mut avc = vec![6];
        avc.extend_from_slice(&later[2..]);
        assert_eq!(
            Said::of_units(Coding::Avc, [&avc[..]]).max_cll,
            Some(4000.0)
        );
        assert_eq!(Said::of_units(Coding::Avc, [&later[..]]), Said::default());
        assert_eq!(
            Said::of_units(Coding::Hevc, [&unit[..unit.len() / 2]]),
            Said::default()
        );
        assert_eq!(
            Said::of_units(Coding::Hevc, [&[39 << 1, 1, 144, 0xFF, 0xFF][..]]),
            Said::default()
        );
    }

    /// Emulation prevention bytes are taken out: a MaxCLL of 768 and a MaxFALL of 0 are 0x03 0x00 0x00 0x00, coded
    /// 0x03 0x00 0x00 0x03 0x00.
    #[test]
    fn emulation_prevention_bytes_are_taken_out() {
        assert_eq!(unescaped(&[0, 0, 3, 1, 0, 0, 3, 3]), [0, 0, 1, 0, 0, 3]);
        let unit = [39 << 1, 1, 144, 4, 0x03, 0x00, 0x00, 0x03, 0x00, 0x80];
        assert_eq!(
            Said::of_units(Coding::Hevc, [&unit[..]]).max_cll,
            Some(768.0)
        );
    }

    /// The units of a sample by their lengths, and of a stream by its start codes (of three bytes and four).
    #[test]
    fn units_are_found() {
        let bytes = [0, 0, 0, 2, 0xA, 0xB, 0, 0, 0, 1, 0xC, 0, 0, 0, 9];
        assert_eq!(length_prefixed(&bytes, 4), [&[0xA, 0xB][..], &[0xC][..]]);
        assert!(length_prefixed(&bytes, 0).is_empty());
        let stream = [0, 0, 0, 1, 0x40, 1, 0, 0, 1, 0x42, 1, 7, 0];
        assert_eq!(annex_b(&stream), [&[0x40, 1][..], &[0x42, 1, 7][..]]);
    }
}
