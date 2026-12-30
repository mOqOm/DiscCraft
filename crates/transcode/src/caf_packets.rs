//! AAC and MP3 in a CAF file (M6.964), as Macs and iPhones write them. craft-audio decodes the stereo and mono of it, but
//! gives out the encoder's priming in front (1024 or 2112 samples of AAC, 1105 of MP3, that no source had: the sound came
//! 21 to 48 ms late and lost as much at its end), and no AAC of 5.1. Here the file's packets are read as the AAC (ADTS) or
//! MP3 file they would be, which [`crate::sound_file`] decodes, and the packet table says where the sound starts and how
//! long it is.
//!
//! From Apple's "Core Audio Format Specification" (the chunks, and the packet table's priming and remainder frames),
//! ISO/IEC 14496-1 7.2.6 (the descriptors in the magic cookie) and ISO/IEC 14496-3 1.6.2 and 1.A.2 (the configuration, and
//! the ADTS header), and subpart 4 of it (the raw_data_block(), which has a byte at least: M6.1223).

use std::io;
use std::path::Path;
use std::sync::Arc;

use craft_audio::aac::{AudioSpecificConfig, SAMPLE_RATES};
use filmcraft_media::reader::{ByteReader, SharedReader};

use crate::avi::{code_at, read};
use crate::own_sound::{Chunks, caf_chunk};

/// The bytes of an ADTS header without a checksum, and the most a frame has with it (its length is 13 bits).
const HEADER: usize = 7;
const MOST_FRAME: u64 = (1 << 13) - 1;
/// The samples a channel has in a packet of AAC LC.
const AAC_SAMPLES: u32 = 1_024;
/// The largest packet table read: 24 hours of packets with two bytes of size each have a third of it.
const MOST_TABLE: u64 = 1 << 25;
/// The most packets a file has: 24 hours at 96 kHz have half of them.
const MOST_PACKETS: u64 = 1 << 24;
/// The largest magic cookie read.
const MOST_COOKIE: u64 = 1 << 12;
/// The object type of AAC LC.
const LOW_COMPLEXITY: u8 = 2;

/// The packets of a CAF file.
pub(crate) struct CafPackets {
    /// The file they would be, and the extension of such files.
    pub(crate) file: SharedReader,
    pub(crate) extension: &'static str,
    /// The samples in front that are the encoder's, and how many there are behind them.
    pub(crate) priming: u64,
    pub(crate) samples: u64,
}

/// How many packets apart [`AdtsFrames`] knows where they are (M6.1223). Between two of them, it reads their sizes again
/// from the packet table, which it keeps as it is written: an index of every packet was larger than the file it came
/// from when the packets were small.
const EVERY: u64 = 64;

/// Where a packet is: its number, its size's place in the packet table, its place in the file and its frame's in the
/// ADTS file.
#[derive(Clone, Copy)]
struct Mark {
    packet: u64,
    size_at: usize,
    place: u64,
    start: u64,
}

/// The sizes of the packets: the same for every one (`bytes`), or (0) each as the packet table has it.
struct Sizes {
    bytes: u64,
    table: Vec<u8>,
}

impl Sizes {
    /// The size of the packet `packet`, and where the next one is.
    fn walk(&self, packet: Mark) -> Option<(u64, Mark)> {
        let (size, size_at) = match self.bytes {
            0 => {
                let mut bytes = self.table.get(packet.size_at..)?.iter();
                let size = next_size(&mut bytes)?;
                (size, self.table.len().checked_sub(bytes.as_slice().len())?)
            }
            bytes => (bytes, packet.size_at),
        };
        let next = Mark {
            packet: packet.packet.checked_add(1)?,
            size_at,
            place: packet.place.checked_add(size)?,
            start: packet.start.checked_add(size)?.checked_add(HEADER as u64)?,
        };
        Some((size, next))
    }
}

/// Packets of AAC in a file, read as the ADTS file they would be.
struct AdtsFrames {
    reader: SharedReader,
    /// The header of a frame but for its length.
    header: [u8; HEADER],
    sizes: Sizes,
    /// Every [`EVERY`]th packet, from the first.
    marks: Vec<Mark>,
    packets: u64,
    length: u64,
}

impl AdtsFrames {
    /// The frames of the first `packets` packets of `sizes` in the file `reader` from `sound` on, as many as end
    /// before `end`, with the header `header`.
    fn new(
        reader: SharedReader,
        header: [u8; HEADER],
        mut sizes: Sizes,
        packets: u64,
        (sound, end): (u64, u64),
    ) -> Option<Self> {
        let mut packet = Mark {
            packet: 0,
            size_at: 0,
            place: sound,
            start: 0,
        };
        let mut marks = Vec::new();
        while packet.packet < packets {
            let Some((size, next)) = sizes.walk(packet) else {
                break;
            };
            // Cut short: what is there plays. A packet of no bytes is none of AAC (ISO/IEC 14496-3 subpart 4: a
            // raw_data_block() has an element's id, ID_END, at least): the table is damaged from there on (M6.1223).
            if size == 0 || next.place > end {
                break;
            }
            if size.checked_add(HEADER as u64)? > MOST_FRAME {
                return None;
            }
            if packet.packet.is_multiple_of(EVERY) {
                marks.push(packet);
            }
            packet = next;
        }
        sizes.table.truncate(packet.size_at);
        sizes.table.shrink_to_fit();
        marks.shrink_to_fit();
        Some(Self {
            reader,
            header,
            sizes,
            marks,
            packets: packet.packet,
            length: packet.start,
        })
    }

    /// The header of the frame `length` bytes long.
    fn header_of(&self, length: u64) -> [u8; HEADER] {
        let mut header = self.header;
        let length = length.min(MOST_FRAME);
        let parts = [length >> 11, (length >> 3) & 0xFF, (length & 7) << 5];
        for (byte, part) in header.iter_mut().skip(3).zip(parts) {
            *byte |= u8::try_from(part).unwrap_or(0);
        }
        header
    }

    /// The size of the packet `packet` and where the next one is, when it is one of the file's.
    fn walk(&self, packet: Mark) -> Option<(u64, Mark)> {
        (packet.packet < self.packets)
            .then(|| self.sizes.walk(packet))
            .flatten()
    }

    /// The packet whose frame has the byte `offset` of the ADTS file.
    fn packet_at(&self, offset: u64) -> Option<Mark> {
        let index = self
            .marks
            .partition_point(|mark| mark.start <= offset)
            .checked_sub(1)?;
        let mut packet = *self.marks.get(index)?;
        for _ in 0..EVERY {
            let (_, next) = self.walk(packet)?;
            if offset < next.start {
                return Some(packet);
            }
            packet = next;
        }
        None
    }

    /// The bytes the index holds.
    #[cfg(test)]
    fn held(&self) -> usize {
        self.sizes.table.capacity() + self.marks.capacity() * size_of::<Mark>()
    }
}

impl ByteReader for AdtsFrames {
    fn len(&self) -> u64 {
        self.length
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        let past_end = || io::Error::new(io::ErrorKind::UnexpectedEof, "past the last packet");
        let mut packet = self.packet_at(offset).ok_or_else(past_end)?;
        let (mut at, mut left) = (offset, buf);
        while !left.is_empty() {
            let (size, next) = self.walk(packet).ok_or_else(past_end)?;
            let within = at.checked_sub(packet.start).ok_or_else(past_end)?;
            let header = self.header_of(size.saturating_add(HEADER as u64));
            let from_header = usize::try_from(within)
                .ok()
                .and_then(|within| header.get(within..))
                .unwrap_or_default();
            let count = if from_header.is_empty() {
                usize::try_from(next.start.saturating_sub(at)).unwrap_or(usize::MAX)
            } else {
                from_header.len()
            }
            .min(left.len());
            if count == 0 {
                return Err(past_end());
            }
            let (now, later) = left.split_at_mut(count);
            if from_header.is_empty() {
                let inside = within.saturating_sub(HEADER as u64);
                self.reader
                    .read_at(packet.place.saturating_add(inside), now)?;
            } else {
                for (byte, header) in now.iter_mut().zip(from_header) {
                    *byte = *header;
                }
            }
            left = later;
            at = at.saturating_add(count as u64);
            if at >= next.start {
                packet = next;
            }
        }
        Ok(())
    }
}

/// What the packet table of a CAF file says.
struct Table {
    packets: u64,
    /// The samples of the sound, and those of the encoder in front of them.
    valid: u64,
    priming: u64,
    /// The packets' sizes, as they are written.
    sizes: Vec<u8>,
}

impl Table {
    fn read(reader: &SharedReader) -> Option<Self> {
        let (table, size) = caf_chunk(reader, b"pakt")?;
        let size = usize::try_from(size.min(MOST_TABLE)).ok()?;
        let table = read(reader, table, size)?;
        let long = |at: usize| {
            let value = i64::from_be_bytes(*table.get(at..)?.first_chunk()?);
            u64::try_from(value).ok()
        };
        let priming = i32::from_be_bytes(*table.get(16..)?.first_chunk()?);
        Some(Self {
            packets: long(0)?.min(MOST_PACKETS),
            valid: long(8)?,
            priming: u64::try_from(priming).ok()?,
            sizes: table.get(24..)?.to_vec(),
        })
    }

    /// The samples of the sound when there are `packets` of `samples` each.
    fn samples(&self, packets: u64, samples: u32) -> Option<u64> {
        let decoded = packets.checked_mul(u64::from(samples))?;
        let after = decoded.checked_sub(self.priming)?;
        Some(after.min(self.valid)).filter(|samples| *samples > 0)
    }
}

/// The AAC LC or the MP3 of the CAF file `reader`; `None` when it has another kind of sound, or is damaged.
pub(crate) fn open(reader: &SharedReader) -> Option<CafPackets> {
    let desc = read(reader, caf_chunk(reader, b"desc")?.0, 32)?;
    let [packet_bytes, samples, channels] =
        [16, 20, 24].map(|at| u32::from_be_bytes(code_at(&desc, at)));
    let (sound, held) = caf_chunk(reader, b"data")?;
    // (An edit count is in front of the packets.)
    let (sound, held) = (sound.checked_add(4)?, held.checked_sub(4)?);
    match &code_at(&desc, 8) {
        b"aac " if samples == AAC_SAMPLES => {}
        b".mp3" => {
            let table = Table::read(reader)?;
            return Some(CafPackets {
                file: Arc::new(Chunks::within(reader.clone(), sound, held)),
                extension: "mp3",
                priming: table.priming,
                samples: table.samples(table.packets, samples)?,
            });
        }
        _ => return None,
    }
    let rate = f64::from_be_bytes(*desc.first_chunk::<8>()?).round() as u32;
    let (index, channels) = match configuration(reader) {
        Some(told) => told?,
        None => {
            let index = SAMPLE_RATES.iter().position(|known| *known == rate)?;
            (u8::try_from(index).ok()?, u8::try_from(channels).ok()?)
        }
    };
    // (Seven is 7.1, of which more than one layout is in use: left to craft-audio.)
    if !(1..=6).contains(&channels) {
        return None;
    }

    // ISO/IEC 14496-3 1.A.2.2: the syncword, MPEG-4, no checksum; the profile (AAC LC), the rate's index, the channel
    // configuration; a frame's length; a buffer fullness of all ones (a variable rate); one block of sound.
    let header = [
        0xFF,
        0xF1,
        (1 << 6) | (index << 2) | (channels >> 2),
        (channels & 3) << 6,
        0,
        0x1F,
        0xFC,
    ];
    let mut table = Table::read(reader)?;
    let sizes = Sizes {
        bytes: u64::from(packet_bytes),
        table: std::mem::take(&mut table.sizes),
    };
    let end = sound.checked_add(held)?;
    let frames = AdtsFrames::new(reader.clone(), header, sizes, table.packets, (sound, end))?;
    Some(CafPackets {
        samples: table.samples(frames.packets, samples)?,
        file: Arc::new(frames),
        extension: "aac",
        priming: table.priming,
    })
}

/// The next packet's size in the packet table: seven bits a byte, the first ones first, the last byte without its top
/// bit.
fn next_size<'a>(bytes: &mut impl Iterator<Item = &'a u8>) -> Option<u64> {
    let mut size = 0u64;
    for _ in 0..5 {
        let byte = *bytes.next()?;
        size = (size << 7) | u64::from(byte & 0x7F);
        if byte & 0x80 == 0 {
            return Some(size);
        }
    }
    None
}

/// The index of the sample rate and the channel configuration in the file's magic cookie (an ES descriptor with the
/// decoder's AudioSpecificConfig in it). `None` without such a cookie, `Some(None)` when it is not plain AAC LC.
fn configuration(reader: &SharedReader) -> Option<Option<(u8, u8)>> {
    let (cookie, size) = caf_chunk(reader, b"kuki")?;
    let cookie = read(reader, cookie, usize::try_from(size.min(MOST_COOKIE)).ok()?)?;
    let config = decoder_config(&cookie)?;
    let told = AudioSpecificConfig::parse(config).ok();
    Some(
        told.filter(|told| told.object_type == LOW_COMPLEXITY)
            .map(|told| (told.sf_index, told.channel_config)),
    )
}

/// The DecoderSpecificInfo in the descriptors `cookie`: an ES_Descriptor (3), with a DecoderConfigDescriptor (4) in it,
/// with that (5) in it.
fn decoder_config(cookie: &[u8]) -> Option<&[u8]> {
    let mut rest = cookie;
    // A descriptor is a tag, a length (seven bits a byte) and a body; of the outer two, what is in front of the next.
    for (tag, front) in [(3, 3), (4, 13), (5, 0)] {
        let (found, after) = rest.split_first()?;
        if *found != tag {
            return None;
        }
        let mut bytes = after.iter();
        let size = usize::try_from(next_size(&mut bytes)?).ok()?;
        let body = bytes.as_slice();
        rest = body.get(..size.min(body.len()))?.get(front..)?;
    }
    Some(rest)
}

/// Whether the sound of `path` was decoded with the encoder's priming in front before M6.964: AAC or MP3 in a CAF file.
/// It is made again.
#[must_use]
pub fn priming_was_heard(path: &Path) -> bool {
    let is_caf = path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("caf"));
    let sound = || {
        let reader: SharedReader = Arc::new(crate::read_trouble::file_reader(path).ok()?);
        open(&reader)
    };
    is_caf && sound().is_some_and(|sound| sound.priming > 0)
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

    /// The header [`open`] gives the frames of stereo AAC LC at 48 kHz, but for their length.
    const STEREO: [u8; HEADER] = [0xFF, 0xF1, (1 << 6) | (3 << 2), 2 << 6, 0, 0x1F, 0xFC];

    /// Bytes in memory as a reader.
    struct Bytes(Vec<u8>);

    impl ByteReader for Bytes {
        fn len(&self) -> u64 {
            self.0.len() as u64
        }

        fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
            let start = usize::try_from(offset).unwrap();
            let source = start
                .checked_add(buf.len())
                .and_then(|end| self.0.get(start..end))
                .ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "past the end"))?;
            buf.copy_from_slice(source);
            Ok(())
        }
    }

    /// The bytes of a CAF file of stereo AAC LC at 48 kHz (without a magic cookie) whose packet table says it has
    /// `packets` packets, of the sizes `sizes`, and whose sound is `sound`.
    fn caf(packets: usize, sizes: &[u8], sound: &[u8]) -> Vec<u8> {
        let chunk = |name: &[u8; 4], body: &[u8]| {
            [&name[..], &(body.len() as i64).to_be_bytes(), body].concat()
        };
        let words: Vec<u8> = [2u32, 0, 1024, 2, 0]
            .iter()
            .flat_map(|word| word.to_be_bytes())
            .collect();
        let description = [&48_000f64.to_be_bytes()[..], b"aac ", &words].concat();
        let packets = packets as i64;
        let counts = [
            packets.to_be_bytes(),
            (packets * 1024).to_be_bytes(),
            [0; 8],
        ];
        let table = [&counts.concat()[..], sizes].concat();
        [
            b"caff\0\x01\0\0".to_vec(),
            chunk(b"desc", &description),
            chunk(b"pakt", &table),
            chunk(b"data", &[&[0; 4][..], sound].concat()),
        ]
        .concat()
    }

    /// The packet table's sizes of `packets`: seven bits a byte, the first ones first.
    fn sizes_of(packets: &[Vec<u8>]) -> Vec<u8> {
        let size_of = |size: usize| match size {
            0..128 => vec![size as u8],
            _ => vec![0x80 | (size >> 7) as u8, (size & 0x7F) as u8],
        };
        packets
            .iter()
            .flat_map(|packet| size_of(packet.len()))
            .collect()
    }

    /// The ADTS file of `packets` of stereo AAC LC at 48 kHz.
    fn adts(packets: &[Vec<u8>]) -> Vec<u8> {
        let frame = |packet: &Vec<u8>| {
            let length = packet.len() + HEADER;
            let mut header = STEREO;
            header[3] |= (length >> 11) as u8;
            header[4] = (length >> 3) as u8;
            header[5] |= ((length & 7) << 5) as u8;
            [&header[..], packet].concat()
        };
        packets.iter().flat_map(frame).collect()
    }

    /// M6.1223: packets of no bytes in the packet table end the sound, and are not read as more packets (each an ADTS
    /// header with nothing behind it, in an index sixteen times the size of the table).
    #[test]
    fn packets_of_no_bytes_end_the_sound() {
        let packets: Vec<Vec<u8>> = (1u8..=3).map(|n| vec![n; usize::from(n) + 4]).collect();
        let empty = 1 << 20;
        let mut sizes = sizes_of(&packets);
        sizes.resize(sizes.len() + empty, 0);
        let file = caf(3 + empty, &sizes, &packets.concat());
        let reader: SharedReader = Arc::new(Bytes(file));
        let sound = open(&reader).unwrap();
        let expected = adts(&packets);
        let length = expected.len() as u64;
        assert_eq!((sound.file.len(), sound.samples), (length, 3 * 1024));
        let mut read = vec![0; expected.len()];
        sound.file.read_at(0, &mut read).unwrap();
        assert_eq!(read, expected);
    }

    /// M6.1223: the index of the packets is smaller than their file, also when each has one byte, and finds the frames
    /// wherever they are read from.
    #[test]
    fn the_index_of_packets_is_smaller_than_their_file_and_finds_them() {
        let one_byte: Vec<Vec<u8>> = (0..1 << 16).map(|n| vec![n as u8]).collect();
        let mixed: Vec<Vec<u8>> = (0..300).map(|n| vec![n as u8; n * 37 % 300 + 1]).collect();
        let even: Vec<Vec<u8>> = (0..100).map(|n| vec![n as u8; 5]).collect();
        for (name, packets, bytes) in [
            ("one byte", one_byte, 0),
            ("mixed", mixed, 0),
            ("even", even, 5),
        ] {
            let (sizes, sound) = (sizes_of(&packets), packets.concat());
            let file = caf(packets.len(), &sizes, &sound);
            let sizes = Sizes {
                bytes,
                table: if bytes == 0 { sizes } else { Vec::new() },
            };
            let place = (0, sound.len() as u64);
            let reader: SharedReader = Arc::new(Bytes(sound));
            let frames =
                AdtsFrames::new(reader, STEREO, sizes, packets.len() as u64, place).unwrap();
            let held = frames.held();
            assert!(
                held < file.len(),
                "{name}: {held} bytes for a file of {}",
                file.len()
            );

            let expected = adts(&packets);
            assert_eq!(frames.len(), expected.len() as u64, "{name}");
            for start in (0..expected.len()).step_by(expected.len() / 2_000 + 1) {
                for count in [1, 6, 7, 8, 333, 2_000] {
                    let mut read = vec![0; count];
                    let got = frames.read_at(start as u64, &mut read);
                    match expected.get(start..start + count) {
                        Some(due) => {
                            assert!(got.is_ok() && read == due, "{name}: {count} from {start}")
                        }
                        None => assert!(got.is_err(), "{name}: {count} from {start}, past the end"),
                    }
                }
            }
        }
    }
}
