//! M6.1573: how large a picture, or a packet of sound, a file may say it has. The length of a sample is read from the file
//! (an MP4's `stsz`, a Matroska block's, an AVI chunk's), up to 4 GB, and its bytes are read into memory before a decoder
//! sees them: one damaged length in a file as long took 3.4 GB, and 28 GB for H.264, whose samples are read ahead by several
//! threads. A file that has one it is refused for is damaged, and is said to be so when it is opened.
//!
//! What the lengths are held to is out of reach of a file that is right:
//!
//! * [`MOST_CODED`], 64 MiB, of video coded for delivery (H.264, HEVC, MPEG-1, 2 and 4, VP8, VP9, AV1) and compressed
//!   sound. Raw 4:2:0 of 8 bits at 8192 x 4320, the largest picture the levels of H.264 and HEVC have room for, is 53 MB, and
//!   a picture coded for delivery is some megabytes at the very most. A packet of sound is at most FLAC's: 65,535 samples of 8
//!   channels of 32 bits, 2 MB.
//! * [`MOST_PICTURE`], 512 MiB, of every other video (uncompressed, PNG, FFV1, HuffYUV, Ut Video, ProRes, Motion JPEG, DV).
//!   The heaviest is uncompressed RGBA of 16 bits a channel: 71 MB at 4096 x 2160, 283 MB at 8192 x 4320, the most
//!   pixels DiscCraft's own decoders take (`own_video`). FFV1 and PNG of noise come out a little larger than that.
//!
//! PCM and formats of sound without a name here are not held to it: a file may have all of its sound in one piece, which is
//! read in parts.

use std::path::Path;

use craft_media::isobmff::{self, CodecConfig};
use craft_media::matroska::{self, OpenOptions};
use craft_media::mpegts::{self, Kind};
use filmcraft_media::reader::SharedReader;

use crate::TranscodeError;
use crate::own_source::Shared;

/// The longest picture coded for delivery, and packet of compressed sound (see the module).
pub const MOST_CODED: u32 = 64 << 20;
/// The longest picture of any other video (see the module).
pub(crate) const MOST_PICTURE: u32 = 512 << 20;

/// A sample longer than it can be: which one of its track, its bytes, and the most it may have.
type Found = (usize, u64, u32);

/// Refuses the file `path`, read by `reader`, when it is an MP4, QuickTime,
/// Matroska or AVI file with a picture or a packet of sound longer than any can be. Of a file no longer than
/// [`MOST_CODED`], nothing is looked at: none of its samples is. A sample that runs past the end of the file is not read
/// ([`crate::cut_short`]), and is not looked at here.
pub(crate) fn check(path: &Path, reader: &SharedReader, head: &[u8]) -> Result<(), TranscodeError> {
    if reader.len() <= u64::from(MOST_CODED) {
        return Ok(());
    }
    let found = if head.starts_with(b"RIFF") {
        in_avi(reader)
    } else if head.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        in_matroska(reader)
    } else {
        in_mp4(reader, head)
    };
    found.map_or(Ok(()), |found| Err(refusal(path, found)))
}

/// [`check`] of the index `file` of the program or transport stream `path`: its access units.
pub(crate) fn check_stream(path: &Path, file: &mpegts::File) -> Result<(), TranscodeError> {
    let mut streams = file.streams.iter();
    let found = streams.find_map(|stream| {
        let coded = stream.kind() == Kind::Video || stream.kind() == Kind::Audio;
        let units = stream.units.iter().map(|unit| u64::from(unit.size));
        longer(units, MOST_CODED).filter(|_| coded)
    });
    found.map_or(Ok(()), |found| Err(refusal(path, found)))
}

/// Whether the first sample of `track` can be read whole: a file asked about before it is opened may have any length there.
pub(crate) fn is_short(track: &isobmff::Track) -> bool {
    let first = track.samples.first();
    first.is_some_and(|sample| sample.size <= MOST_CODED)
}

/// What is said of the file, as of every other damaged one (the window says it in its language by the first words).
fn refusal(path: &Path, (number, size, most): Found) -> TranscodeError {
    TranscodeError::Decode(format!(
        "{}: cannot be read as media, the file is damaged: it says its sample {} has {size} bytes (at most {most})",
        path.display(),
        number.saturating_add(1)
    ))
}

/// The first of `sizes` past `most`.
fn longer(sizes: impl Iterator<Item = u64>, most: u32) -> Option<Found> {
    sizes
        .enumerate()
        .find(|(_, size)| *size > u64::from(most))
        .map(|(number, size)| (number, size, most))
}

/// The `size` bytes at `offset` as they count for [`longer`]: none when the file ends before they do.
fn held(reader: &SharedReader, offset: u64, size: u32) -> u64 {
    let size = u64::from(size);
    let end = offset.checked_add(size);
    end.filter(|end| *end <= reader.len()).map_or(0, |_| size)
}

fn in_mp4(reader: &SharedReader, head: &[u8]) -> Option<Found> {
    if !matches!(
        head.get(4..8),
        Some(b"ftyp" | b"moov" | b"mdat" | b"wide" | b"free" | b"skip" | b"pnot")
    ) {
        return None;
    }
    let file = isobmff::open(Shared::new(reader)).ok()?;
    file.tracks.iter().find_map(|track| {
        let codec = &track.entries.first()?.codec;
        let most = match (track.kind, codec) {
            (isobmff::TrackKind::Video, CodecConfig::Avc(_) | CodecConfig::Hevc(_)) => MOST_CODED,
            (isobmff::TrackKind::Video, _) => MOST_PICTURE,
            (isobmff::TrackKind::Audio, CodecConfig::Pcm { .. } | CodecConfig::Unknown { .. }) => {
                return None;
            }
            (isobmff::TrackKind::Audio, _) => MOST_CODED,
            _ => return None,
        };
        let samples = track.samples.iter();
        longer(
            samples.map(|sample| held(reader, sample.offset, sample.size)),
            most,
        )
    })
}

/// (The index is asked for as the media reader does, without the file's version: craft-media remembers the two apart, and
/// the media reader takes this one when it opens the file next.)
fn in_matroska(reader: &SharedReader) -> Option<Found> {
    let options = OpenOptions {
        index: true,
        verify_crc: false,
        index_limit: None,
    };
    let file = matroska::open_with(Shared::new(reader), &options).ok()?;
    file.tracks.iter().find_map(|track| {
        let id = track.codec_id.as_str();
        let coded = ["V_MPEG", "V_VP", "V_AV1"];
        let most = match track.kind {
            matroska::TrackKind::Video if coded.iter().any(|start| id.starts_with(start)) => {
                MOST_CODED
            }
            matroska::TrackKind::Video => MOST_PICTURE,
            matroska::TrackKind::Audio if !id.starts_with("A_PCM") && id != "A_MS/ACM" => {
                MOST_CODED
            }
            _ => return None,
        };
        let samples = track.samples.iter();
        longer(
            samples.map(|sample| held(reader, sample.offset, sample.size)),
            most,
        )
    })
}

/// (An AVI's codecs go by four characters of many spellings: every picture is held to [`MOST_PICTURE`].)
fn in_avi(reader: &SharedReader) -> Option<Found> {
    let avi = crate::avi::read_avi(reader)?;
    let number = avi
        .streams
        .iter()
        .position(|stream| &stream.kind == b"vids")?;
    let sizes = avi.sizes(reader, number);
    let held = |size: u32| Some(u64::from(size)).filter(|size| *size < reader.len());
    let sizes = sizes.into_iter().map(|size| held(size).unwrap_or(0));
    longer(sizes, MOST_PICTURE)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use std::io;
    use std::sync::Arc;

    use filmcraft_media::reader::ByteReader;

    use super::*;

    /// A file that begins with some bytes, and is zeros from there to a length no test writes.
    struct Sparse(Vec<u8>, u64);

    impl ByteReader for Sparse {
        fn len(&self) -> u64 {
            self.1
        }

        fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
            assert!(buf.len() <= 1 << 20, "{} bytes read at once", buf.len());
            if offset.saturating_add(buf.len() as u64) > self.1 {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "past the end"));
            }
            buf.fill(0);
            let start = usize::try_from(offset).unwrap().min(self.0.len());
            let there = &self.0[start..self.0.len().min(start + buf.len())];
            buf[..there.len()].copy_from_slice(there);
            Ok(())
        }
    }

    fn chunk(name: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let size = u32::try_from(body.len()).unwrap().to_le_bytes();
        let mut chunk = [name.as_slice(), &size, body].concat();
        if body.len() % 2 == 1 {
            chunk.push(0);
        }
        chunk
    }

    fn little(values: &[u32]) -> Vec<u8> {
        let values = values.iter().flat_map(|value| value.to_le_bytes());
        values.collect()
    }

    /// An AVI's index of its chunks.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Index {
        /// `idx1`.
        Listed,
        /// OpenDML's, of frames.
        Frames,
        /// OpenDML's, of fields (`AVI_INDEX_2FIELD`: an entry has 3 values).
        Fields,
    }

    /// What is said of an AVI of 4 GB whose video chunks are of `sizes` by its `index`.
    fn said(sizes: &[u32], index: Index) -> Option<String> {
        let opendml = index != Index::Listed;
        let fields = u32::from(index == Index::Fields);
        // (dwScale, dwRate, dwStart and dwLength from the 20th byte on.)
        let mut header = b"vidsMJPG".to_vec();
        header.extend(little(&[
            0,
            0,
            0,
            1,
            25,
            0,
            sizes.len() as u32,
            0,
            0,
            0,
            0,
            0,
        ]));
        let format = chunk(
            b"strf",
            &little(&[40, 64, 64, 1 | 24 << 16, 0, 0, 0, 0, 0, 0]),
        );
        let mut list = [b"strl".to_vec(), chunk(b"strh", &header), format].concat();
        let mut entries = Vec::new();
        if opendml {
            // One index, whose place is put in below.
            let of_indexes = [4 | fields << 16, sizes.len() as u32, 0x6264_3030, 0, 0, 0];
            let place = [0, 0, 0, sizes.len() as u32];
            list.extend(chunk(b"indx", &little(&[&of_indexes[..], &place].concat())));
            // wLongsPerEntry 2 (3 of fields), bIndexSubType (1 of fields), bIndexType 1 (AVI_INDEX_OF_CHUNKS).
            entries.extend(little(&[
                (2 + fields) | fields << 16 | 1 << 24,
                sizes.len() as u32,
                0x6264_3030,
                0,
                0,
                0,
            ]));
            for (at, size) in sizes.iter().enumerate() {
                let not_key = u32::from(at > 0) << 31;
                if index == Index::Fields {
                    // Each frame 16 MiB after the one before from 512 MiB on, its second field halfway.
                    let offset = (512 << 20) + ((at as u32) << 24);
                    entries.extend(little(&[offset, size | not_key, size / 2]));
                } else {
                    entries.extend(little(&[0, size | not_key]));
                }
            }
        } else {
            for size in sizes {
                entries.extend(b"01wb");
                entries.extend(little(&[0x10, 4, 3_000_000_000]));
                entries.extend(b"00dc");
                entries.extend(little(&[0x10, 4, *size]));
            }
        }
        let hdrl = [b"hdrl".to_vec(), chunk(b"LIST", &list)].concat();
        let mut bytes = b"RIFF\xF0\xFF\xFF\xFFAVI ".to_vec();
        bytes.extend(chunk(b"LIST", &hdrl));
        bytes.extend(chunk(b"LIST", b"movi"));
        let at = bytes.len() as u32;
        bytes.extend(chunk(if opendml { b"ix00" } else { b"idx1" }, &entries));
        if opendml {
            let indx = bytes.windows(4).position(|name| name == b"indx").unwrap();
            bytes[indx + 32..indx + 36].copy_from_slice(&at.to_le_bytes());
        }
        let reader: SharedReader = Arc::new(Sparse(bytes.clone(), 0xFFFF_FFF8));
        check(Path::new("a.avi"), &reader, &bytes)
            .err()
            .map(|error| error.to_string())
    }

    /// The lengths an AVI's indexes say are looked at, without its chunks being read; a picture as heavy as any there
    /// is (RGBA of 16 bits a channel at 8192 x 4320) is one. M6.1583: an OpenDML index of fields is read by its entries
    /// of 3 values (it was read by entries of 2: the frames 512 MiB and more into the file were said to be as long as
    /// their offsets, and the file was refused as damaged: "it says its sample 2 has 553648128 bytes").
    #[test]
    fn an_avis_pictures_are_as_long_as_its_index_says() {
        for index in [Index::Listed, Index::Frames, Index::Fields] {
            assert_eq!(said(&[1_000, 2_000, 1_000], index), None, "{index:?}");
            assert_eq!(said(&[1_000, 8_192 * 4_320 * 8], index), None, "{index:?}");
            assert_eq!(
                said(&[1_000, 2_000, 536_870_913, 1_000], index).unwrap(),
                "decode error: a.avi: cannot be read as media, the file is damaged: it says its sample 3 has 536870913 \
                 bytes (at most 536870912)",
                "{index:?}"
            );
        }
    }
}
