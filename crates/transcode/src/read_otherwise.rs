//! M9.182: the files that the media readers read otherwise since FilmCraft f34bf135 than they did before, for the names of
//! what is made of them and of what is remembered of them: those are made and found out again, and every other file keeps
//! its own (an ordinary H.264 MP4, MPEG-2, DV: their pictures and sound are read as before). What the readers read
//! otherwise was found with files that ffmpeg (a black box) made, converted by DiscCraft before and after:
//!
//! - The range of a video whose stream says it is of the full range (H.264's and HEVC's `video_full_range_flag`, AV1's
//!   `color_range`) in an MP4 or QuickTime file whose `colr` box (`nclx`, ISO/IEC 14496-12 §12.1.5) says the studio
//!   range: the box was taken, and the stream is now ([`full_range_read`]). A Matroska `Range` is taken as before.
//! - The primaries of ProRes whose frame header (SMPTE RDD 36) names BT.2020 (9) or Display P3 (12) where its file names
//!   none ([`crate::container_fields::prores_primaries`]): they were taken for BT.709's. DCI-P3 (11) is read as
//!   before. M6.1548: an MP4 or QuickTime file names them with a `colr` box of code points; a Matroska file with a
//!   `MatrixCoefficients` or `TransferCharacteristics` of one of [`MATROSKA_MATRICES`] and [`MATROSKA_TRANSFERS`] (its
//!   `Primaries` do not: one of 1 or 9 alone over a BT.2020 header was read otherwise too, and a matrix of BT.709 without
//!   them was read as before); an MXF file never (its descriptor, of BT.709's matrix or of nothing, was not taken).
//! - M6.1548: the colours of ProRes in a Matroska file whose `Colour` says HLG (18) and names no matrix of
//!   [`MATROSKA_MATRICES`] or no primaries, whatever its frame header names: they are read otherwise (one that names all
//!   three, as ffmpeg writes them, as before).
//! - The channels of AAC in an MP4 or QuickTime file whose configuration lists them (`channel_configuration` 0 and a
//!   `program_config_element`, ISO/IEC 14496-3 §1.6.2.1 and §4.4.1.1) where its sample entry says another number: the
//!   entry's was taken. Only where the sound is converted to other channels for it (5.1 said to be 2 was stereo). The
//!   channels of a Matroska track and of an ADTS file are read as before.
//!
//! - 8-bit RGB of the formats DiscCraft decodes itself (FFV1, HuffYUV, UT Video, PNG, QuickTime Animation, Hap) in a Matroska
//!   or QuickTime file that says PQ, HLG, or BT.2020's or Display P3's primaries (M6.1581, `own_video`): its numbers were
//!   taken for sRGB's. And their RGB of more bits in a QuickTime or MP4 file whose `colr` box names another matrix than
//!   BT.709's, or none in a picture of up to 576 lines, or the full range: its colours were read by the box's matrix and
//!   range, and it was not made in them.
//!
//! These but the first change what is found out about a file (whether its colours are wide, how many channels its sound
//! has), so what is remembered of such a file is remembered apart from what was before ([`remembered_as`]).

use std::io::Read;
use std::path::Path;
use std::sync::Arc;

use craft_media::isobmff::{self, CodecConfig};
use craft_media::matroska::{self, Codec, Demuxer, OpenOptions};
use craft_media::mxf;
use filmcraft_color::Range;
use filmcraft_media::MediaSource;
use filmcraft_media::reader::SharedReader;

use crate::answers::Answers;
use crate::audio::{Fold, wav_channels};
use crate::media_cache::FileKey;

/// What is remembered of a file: the sum of what is found of it ([`COLOURS`], [`CHANNELS`], [`STUDIO_BOX`]). M6.1548: named
/// apart from what M9.182 found (it did not look into MXF files, and took a Matroska file's `Colour` otherwise).
/// M6.1581: and from what was found before the colours of RGB were read.
const FACT: &str = "read otherwise 3";
/// The primaries of its ProRes are read otherwise, or the colours of its RGB (M6.1581).
const COLOURS: u8 = 1;
/// The channels of its AAC are.
const CHANNELS: u8 = 2;
/// The `colr` box of its video says the studio range: its range may be read otherwise ([`full_range_read`]).
const STUDIO_BOX: u8 = 4;
/// What is remembered of an MP4 or QuickTime file whose `colr` box says the studio range: whether its video is read as of
/// the full range.
const RANGE_FACT: &str = "full range over its box";

/// The primaries of a ProRes frame header that are read now, and were taken for BT.709's: BT.2020 and Display P3.
const READ_PRIMARIES: [u8; 2] = [9, 12];
/// M6.1548: the `MatrixCoefficients` (ITU-T H.273) of a Matroska file's `Colour` that name its ProRes's colours over its
/// frame header, before and now: BT.709, BT.470 BG, SMPTE 170M and BT.2020's two (found with the codes 0 to 7, 9 to 11
/// and 14 alone over a BT.2020 header: 0, 2, 3, 4, 7, 11 and 14 did not, and the header's were read). Others are taken to
/// name none (where they do, what was made of the file is made again, as it was before).
const MATROSKA_MATRICES: [u64; 5] = [1, 5, 6, 9, 10];
/// M6.1548: the `TransferCharacteristics` that do so (of the codes 0 to 8 and 13 to 18 but 17: 0, 2, 3, 4, 5 and 7 did
/// not): BT.709, SMPTE 170M, linear, IEC 61966-2-1, BT.2020's two, PQ and HLG.
const MATROSKA_TRANSFERS: [u64; 8] = [1, 6, 8, 13, 14, 15, 16, 18];
/// M6.1548: HLG's `TransferCharacteristics`.
const HLG: u64 = 18;
/// The most bytes of a ProRes frame read for its header (its size and `icpf`, and a header of 148 bytes at the most).
const PRORES_HEADER: u64 = 256;
/// The most packets read from a Matroska file for the first one of its video.
const MOST_PACKETS: usize = 4096;

/// M9.182: whether the media readers read the colours of the video of `path` otherwise than before (its stream's full range
/// over its box's studio range, or its ProRes header's BT.2020 or Display P3 primaries where its file names none): what was
/// made of it is made again. Reads the file's head the first time, and opens it with the media reader for a box of the
/// studio range (both are remembered with the file's other facts).
#[must_use]
pub fn colours_read_otherwise(path: &Path) -> bool {
    let Some(file) = FileKey::of(path) else {
        return false;
    };
    let found = of_file(&file, path);
    found & COLOURS != 0 || (found & STUDIO_BOX != 0 && full_range_read(&file, path))
}

/// M9.182: whether the media readers read the channels of the AAC of `path` otherwise than before, so that it is converted
/// to other channels: what was made of it is made again. Reads the file's head the first time.
#[must_use]
pub fn channels_read_otherwise(path: &Path) -> bool {
    FileKey::of(path).is_some_and(|file| of_file(&file, path) & CHANNELS != 0)
}

/// What the names of what is remembered of the file `path`, which is `file` now, begin with: something of its own where
/// what is read otherwise changes what is found out about it (its colours' kind, its channels), nothing for every other
/// file.
pub(crate) fn remembered_as(file: &FileKey, path: &Path) -> &'static str {
    match of_file(file, path) & (COLOURS | CHANNELS) {
        0 => "",
        _ => "read otherwise: ",
    }
}

/// What is found of the file `path` (which is `file` now): [`COLOURS`], [`CHANNELS`] and [`STUDIO_BOX`] where they are
/// true; 0 for every other file. Read from its head the first time (an MP4's index of its samples, a Matroska file's
/// header), then remembered with the file (not as [`crate::media_cache::fact`], whose names begin with what this says).
fn of_file(file: &FileKey, path: &Path) -> u8 {
    static KNOWN: Answers<(), u8> = Answers::new();
    KNOWN
        .of_file(Some(file.clone()), (), || {
            if let Some(told) = crate::media_cache::fact_of(FACT, file)
                && let Ok(known) = told.parse()
            {
                return Some(known);
            }
            let found = look(path);
            crate::media_cache::remember_of(FACT, file, &found.to_string());
            Some(found)
        })
        .unwrap_or(0)
}

/// [`of_file`] read from the file: an MP4 or QuickTime file by its sample entries (and the start of its first ProRes
/// frame), a Matroska file and an MXF file by their ProRes; nothing of any other.
fn look(path: &Path) -> u8 {
    let mut head = [0u8; 8];
    let Ok(mut source) = crate::read_trouble::open_file(path) else {
        return 0;
    };
    if source.read_exact(&mut head).is_err() {
        return 0;
    }
    if head.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        return of_matroska(source, path);
    }
    // M6.1548: an MXF file (its header partition pack's key: SMPTE ST 377-1 §6.1, a label of SMPTE ST 336).
    if head.starts_with(&[0x06, 0x0E, 0x2B, 0x34]) {
        return of_mxf(&source);
    }
    let is_mp4 = matches!(
        head.get(4..),
        Some(b"ftyp" | b"moov" | b"mdat" | b"wide" | b"free" | b"skip" | b"pnot")
    );
    if is_mp4 { of_mp4(&source) } else { 0 }
}

/// [`look`] of an MP4 or QuickTime file.
fn of_mp4(source: &crate::read_trouble::ReadFile) -> u8 {
    let Ok(file) = isobmff::open(source) else {
        return 0;
    };
    let mut found = 0;
    let video = file
        .track_of_kind(isobmff::TrackKind::Video)
        .and_then(|number| file.tracks.get(number));
    if let Some(track) = video
        && let Some(entry) = track.entries.first()
    {
        let colr = entry.video.as_ref().and_then(|video| video.color.as_ref());
        if matches!(
            colr,
            Some(isobmff::ColorInfo::Nclx {
                full_range: false,
                ..
            })
        ) {
            found |= STUDIO_BOX;
        }
        // M6.1581: RGB of the formats DiscCraft decodes itself.
        if let Some((format, setup, size, colour)) = crate::own_video::own_entry(entry)
            && crate::own_video::may_be_read_otherwise(&colour)
            && let Some(first) = track.samples.first()
            && first.size <= crate::sample_sizes::MOST_PICTURE
            && let Some(frame) = bytes_of(source, first.offset, u64::from(first.size))
            && crate::own_video::rgb_read_otherwise((format, &setup, size, colour), &frame)
        {
            found |= COLOURS;
        }
        // Where the file names no primaries: no `colr` box of code points (one that says they are unspecified is taken).
        let named = matches!(
            colr,
            Some(isobmff::ColorInfo::Nclx { .. } | isobmff::ColorInfo::Nclc { .. })
        );
        let primaries = match (&entry.codec, track.samples.first()) {
            (CodecConfig::ProRes { .. }, Some(first)) if !named => {
                start_of(source, first.offset, u64::from(first.size))
                    .and_then(|frame| crate::container_fields::prores_primaries(&frame))
            }
            _ => None,
        };
        if primaries.is_some_and(|code| READ_PRIMARIES.contains(&code)) {
            found |= COLOURS;
        }
    }
    if listed_channels_differ(&file) {
        found |= CHANNELS;
    }
    found
}

/// Up to [`PRORES_HEADER`] of the `size` bytes at `offset` of `source`; `None` when they cannot be read.
fn start_of(source: &crate::read_trouble::ReadFile, offset: u64, size: u64) -> Option<Vec<u8>> {
    bytes_of(source, offset, size.min(PRORES_HEADER))
}

/// The `size` bytes at `offset` of `source`; `None` when it does not have them, or they cannot be read.
fn bytes_of(source: &crate::read_trouble::ReadFile, offset: u64, size: u64) -> Option<Vec<u8>> {
    if offset.checked_add(size)? > source.metadata().ok()?.len() {
        return None;
    }
    let mut bytes = vec![0u8; usize::try_from(size).ok()?];
    craft_media::ByteSource::read_at(source, offset, &mut bytes).ok()?;
    Some(bytes)
}

/// Whether a track of AAC in the MP4 or QuickTime file `file` lists its channels for a number that is converted to other
/// channels than the number its sample entry says (5.1 or 7.1 that says 2, 2.0 that says 6).
fn listed_channels_differ(file: &isobmff::Mp4File) -> bool {
    let converted = |channels: usize| wav_channels(channels, Fold::FiveOne);
    file.tracks
        .iter()
        .flat_map(|track| &track.entries)
        .any(|entry| {
            let (CodecConfig::Aac(config), Some(audio)) = (&entry.codec, &entry.audio) else {
                return false;
            };
            let listed = (config.channel_config == 0)
                .then(|| crate::aac::in_config(&config.asc))
                .flatten();
            listed.is_some_and(|listed| {
                converted(listed.len()) != converted(usize::try_from(audio.channels).unwrap_or(0))
            })
        })
}

/// [`look`] of a Matroska file: [`COLOURS`] where its ProRes is read otherwise (M6.1548: where its `Colour` names none of its
/// colours ([`MATROSKA_MATRICES`], [`MATROSKA_TRANSFERS`]) and the header of its first frame names BT.2020 or Display P3
/// primaries, or where it says HLG and names no matrix or no primaries); 0 for other video.
///
/// M6.1581: and where the first frame of a format DiscCraft decodes itself is 8-bit RGB in HDR's or wide colours.
fn of_matroska(source: crate::read_trouble::ReadFile, path: &Path) -> u8 {
    let options = OpenOptions {
        index: false,
        verify_crc: false,
        index_limit: None,
    };
    let Ok(mut demuxer) = Demuxer::with_options(source, options) else {
        return 0;
    };
    let Some(number) = demuxer.file().track_of_kind(matroska::TrackKind::Video) else {
        return 0;
    };
    let Some(track) = demuxer.file().tracks.get(number) else {
        return 0;
    };
    if let Some((format, setup, colour)) = crate::own_source::own_track(track) {
        let size = track.video.as_ref();
        let size = size.map_or((0, 0), |video| (video.pixel_width, video.pixel_height));
        // (A damaged file's first frame may say any length.)
        if !crate::own_video::may_be_read_otherwise(&colour) || !is_sound(path) {
            return 0;
        }
        let first = first_packet(&mut demuxer, number);
        let own = (format, &setup[..], size, colour);
        return match first {
            Some(frame) if crate::own_video::rgb_read_otherwise(own, &frame) => COLOURS,
            _ => 0,
        };
    }
    if !matches!(track.codec, Codec::ProRes { .. }) {
        return 0;
    }
    let colour = track.video.as_ref().and_then(|video| video.color.as_ref());
    let (matrix, transfer, primaries) = colour.map_or((None, None, None), |colour| {
        (
            colour.matrix_coefficients,
            colour.transfer_characteristics,
            colour.primaries,
        )
    });
    let matrix_named = matrix.is_some_and(|code| MATROSKA_MATRICES.contains(&code));
    let named = matrix_named || transfer.is_some_and(|code| MATROSKA_TRANSFERS.contains(&code));
    if transfer == Some(HLG) && !(matrix_named && primaries.is_some_and(|code| code != 2)) {
        return COLOURS;
    }
    if named {
        return 0;
    }
    let header = first_packet(&mut demuxer, number)
        .and_then(|frame| crate::container_fields::prores_primaries(&frame));
    if header.is_some_and(|code| READ_PRIMARIES.contains(&code)) {
        COLOURS
    } else {
        0
    }
}

/// The first packet of the track `number`; `None` when it is not among the first [`MOST_PACKETS`].
fn first_packet(
    demuxer: &mut Demuxer<crate::read_trouble::ReadFile>,
    number: usize,
) -> Option<Vec<u8>> {
    for _ in 0..MOST_PACKETS {
        let packet = demuxer.next_packet().ok()??;
        if packet.track == number {
            return Some(packet.data);
        }
    }
    None
}

/// Whether no picture of the Matroska file `path` says it is longer than any can be ([`crate::sample_sizes`]).
fn is_sound(path: &Path) -> bool {
    crate::read_trouble::file_reader(path).is_ok_and(|reader| {
        let reader: SharedReader = Arc::new(reader);
        crate::sample_sizes::check(path, &reader, &[0x1A, 0x45, 0xDF, 0xA3]).is_ok()
    })
}

/// [`look`] of an MXF file (M6.1548): [`COLOURS`] where the header of the first frame of its ProRes names BT.2020 or
/// Display P3 primaries, whatever its picture descriptor says; 0 for other video.
fn of_mxf(source: &crate::read_trouble::ReadFile) -> u8 {
    let Ok(file) = mxf::open(source) else {
        return 0;
    };
    let first = file
        .track_of_kind(mxf::TrackKind::Picture)
        .and_then(|number| file.tracks.get(number))
        .filter(|track| matches!(track.codec, mxf::Codec::ProRes { .. }))
        .and_then(|track| track.samples.first());
    let header = first
        .and_then(|sample| start_of(source, sample.offset, u64::from(sample.size)))
        .and_then(|frame| crate::container_fields::prores_primaries(&frame));
    if header.is_some_and(|code| READ_PRIMARIES.contains(&code)) {
        COLOURS
    } else {
        0
    }
}

/// Whether the media readers read the video of the MP4 or QuickTime file `path` (which is `file` now, and whose `colr` box
/// says the studio range) as of the full range: its stream says the full range. The first time, the file is opened with
/// the media reader of MP4 files (its index, and a picture's header) and the answer remembered with the file.
fn full_range_read(file: &FileKey, path: &Path) -> bool {
    static KNOWN: Answers<(), bool> = Answers::new();
    KNOWN
        .of_file(Some(file.clone()), (), || {
            if let Some(known) = crate::media_cache::fact_of(RANGE_FACT, file) {
                return Some(known == "1");
            }
            let read =
                std::panic::catch_unwind(|| read_range(path)).ok().flatten() == Some(Range::Full);
            crate::media_cache::remember_of(RANGE_FACT, file, if read { "1" } else { "0" });
            Some(read)
        })
        .unwrap_or(false)
}

/// The range that the media reader of MP4 files reads the video of `path` in; `None` when it cannot open it.
fn read_range(path: &Path) -> Option<Range> {
    let reader: SharedReader = Arc::new(crate::read_trouble::file_reader(path).ok()?);
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("input.mp4");
    let media = filmcraft_codecs::mp4::Mp4Source::open_reader(name, reader).ok()?;
    Some(media.info().video.as_ref()?.color.range)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

    use std::path::Path;

    use super::{channels_read_otherwise, colours_read_otherwise};
    use crate::media_cache::FileKey;

    /// Makes `name` in `dir` with ffmpeg from `input` (lavfi) and `args`; `false` where ffmpeg cannot.
    fn made(ffmpeg: &Path, dir: &Path, name: &str, input: &[&str], args: &[&str]) -> bool {
        std::process::Command::new(ffmpeg)
            .args(["-v", "error", "-y"])
            .args(input)
            .args(args)
            .arg(dir.join(name))
            .status()
            .is_ok_and(|status| status.success())
    }

    /// The bytes of `path` with `change` made to the first place where `find` is.
    fn changed(path: &Path, find: &[u8], change: impl FnOnce(&mut [u8])) {
        let mut bytes = std::fs::read(path).unwrap();
        let at = bytes
            .windows(find.len())
            .position(|window| window == find)
            .unwrap_or_else(|| panic!("{}: no {find:?}", path.display()));
        change(&mut bytes[at..]);
        std::fs::write(path, bytes).unwrap();
    }

    /// M9.182: the colours of a full-range H.264 stream in an MP4 whose `colr` box says the studio range, of ProRes whose
    /// header names BT.2020 or Display P3 primaries in a MOV that names none, and the channels of AAC that lists 5.1 or
    /// 7.1 in an MP4 whose sample entry says 2, are read otherwise; those of every other file (H.264 with or without a box
    /// that says what its stream does, MPEG-2, ProRes of BT.709 or DCI-P3 or in a MOV that names its primaries, AAC whose
    /// entry says its channels or whose 2.1 is stereo either way, AAC in Matroska) as before. (Made with ffmpeg; the
    /// boxes that say otherwise than their streams are changed here, as ffmpeg does not write them.) M6.1548 (found with
    /// the CLIs before and after): ProRes whose header names BT.2020 in an MXF file, and in a Matroska file whose `Colour`
    /// has its primaries alone or says HLG without a matrix, is read otherwise too; in a Matroska file whose `Colour` names
    /// BT.709's matrix, and of HLG with all three named, as before (M9.182 took the MXF file, the primaries alone and
    /// BT.709's matrix the other way).
    #[test]
    fn what_the_readers_read_otherwise_is_known() {
        let Some(ffmpeg) = disccraft_test_support::ffmpeg() else {
            eprintln!("skipped: no ffmpeg");
            return;
        };
        let dir = disccraft_test_support::TempDir::new("read-otherwise").unwrap();
        let picture = ["-f", "lavfi", "-i", "testsrc2=s=320x240:r=30:d=0.2"];
        let sound = [
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=160x120:r=30:d=0.5",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=0.5",
        ];
        let x264 = ["-c:v", "libx264", "-preset", "ultrafast"];
        let colr = ["-movflags", "+write_colr"];
        let full = "setparams=range=full:color_primaries=bt709:color_trc=bt709:colorspace=bt709";
        let limited = "setparams=range=tv:color_primaries=bt709:color_trc=bt709:colorspace=bt709";
        // (Only the frame header: ffmpeg writes a box of what the frames are said to be in.)
        let prores = |primaries: &str| {
            format!("prores_metadata=color_primaries={primaries}:color_trc=bt709:colorspace=bt709")
        };
        let mut files: Vec<(&str, bool, bool)> = Vec::new();
        let mut make = |name: &'static str, input: &[&str], args: &[&str], read: (bool, bool)| {
            if made(&ffmpeg, &dir, name, input, args) {
                files.push((name, read.0, read.1));
            } else {
                eprintln!("skipped {name}: ffmpeg could not make it");
            }
        };
        let both = |a: &[&'static str], b: &[&'static str]| [a, b].concat();
        make(
            "ordinary.mp4",
            &picture,
            &both(&x264, &["-vf", limited, "-movflags", "+write_colr"]),
            (false, false),
        );
        make(
            "no-box.mp4",
            &picture,
            &both(&x264, &["-vf", full]),
            (false, false),
        );
        make(
            "full-box.mp4",
            &picture,
            &both(&x264, &["-vf", full, "-movflags", "+write_colr"]),
            (false, false),
        );
        make(
            "over-box.mp4",
            &picture,
            &both(&x264, &["-vf", full, "-movflags", "+write_colr"]),
            (true, false),
        );
        make(
            "mpeg-2.mpg",
            &picture,
            &["-c:v", "mpeg2video", "-f", "vob"],
            (false, false),
        );
        let prores_args = |primaries: &str| {
            ["-c:v", "prores_ks", "-pix_fmt", "yuv422p10le", "-bsf:v"]
                .map(str::to_owned)
                .into_iter()
                .chain([prores(primaries)])
                .collect::<Vec<_>>()
        };
        for (name, primaries, read, named) in [
            ("bt2020.mov", "bt2020", true, false),
            ("p3.mov", "smpte432", true, false),
            ("bt709.mov", "bt709", false, false),
            ("dci-p3.mov", "smpte431", false, false),
            ("bt2020-named.mov", "bt2020", false, true),
            ("bt2020.mkv", "bt2020", true, false),
            ("bt2020.mxf", "bt2020", true, false),
            ("bt709.mxf", "bt709", false, false),
        ] {
            let mut args = prores_args(primaries);
            if named {
                args.extend(colr.map(str::to_owned));
            }
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            make(name, &picture, &args, (read, false));
        }
        // M6.1548: Matroska files whose `Colour` names BT.709's matrix (as ffmpeg writes it), then changed below into one of
        // BT.709's primaries alone and one of HLG alone; and one of BT.2020's colours and HLG, all named.
        for (name, read) in [
            ("bt2020-matrix.mkv", false),
            ("bt2020-primaries.mkv", true),
            ("hlg-alone.mkv", true),
        ] {
            let mut args = prores_args("bt2020");
            args.extend(["-colorspace", "bt709"].map(str::to_owned));
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            make(name, &picture, &args, (read, false));
        }
        make(
            "hlg.mkv",
            &picture,
            &[
                "-c:v",
                "prores_ks",
                "-pix_fmt",
                "yuv422p10le",
                "-colorspace",
                "bt2020nc",
                "-color_primaries",
                "bt2020",
                "-color_trc",
                "arib-std-b67",
            ],
            (false, false),
        );
        let aac = |layout: &'static str| {
            [
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-c:a",
                "aac",
                "-aac_pce",
                "1",
                "-af",
                layout,
            ]
        };
        make(
            "listed-5.1.mp4",
            &sound,
            &aac("aformat=channel_layouts=5.1"),
            (false, true),
        );
        make(
            "listed-7.1.mp4",
            &sound,
            &aac("aformat=channel_layouts=7.1"),
            (false, true),
        );
        make(
            "listed-2.1.mp4",
            &sound,
            &aac("aformat=channel_layouts=2.1"),
            (false, false),
        );
        make(
            "said-5.1.mp4",
            &sound,
            &aac("aformat=channel_layouts=5.1"),
            (false, false),
        );
        make(
            "listed-5.1.mkv",
            &sound,
            &aac("aformat=channel_layouts=5.1"),
            (false, false),
        );
        // The `MatrixCoefficients` of BT.709 (EBML 55B1, one byte) made `Primaries` 1 (55BB) and `TransferCharacteristics`
        // 18 (55BA).
        for (name, element) in [
            ("bt2020-primaries.mkv", [0x55, 0xBB, 0x81, 1]),
            ("hlg-alone.mkv", [0x55, 0xBA, 0x81, 18]),
        ] {
            if files.iter().any(|(made, ..)| *made == name) {
                changed(&dir.join(name), &[0x55, 0xB1, 0x81, 1], |bytes| {
                    bytes[..4].copy_from_slice(&element)
                });
            }
        }
        // The box of a full-range stream that says the studio range; the sample entries of listed channels that say 2.
        if files.iter().any(|(name, ..)| *name == "over-box.mp4") {
            changed(&dir.join("over-box.mp4"), b"nclx", |bytes| {
                bytes[10] &= 0x7F
            });
        }
        for name in ["listed-5.1.mp4", "listed-7.1.mp4", "listed-2.1.mp4"] {
            if files.iter().any(|(made, ..)| *made == name) {
                // mp4a, 6 reserved bytes, the reference index, 8 bytes of version, revision and vendor, the channels.
                changed(&dir.join(name), b"mp4a", |bytes| {
                    bytes[20..22].copy_from_slice(&[0, 2])
                });
            }
        }
        assert!(files.len() >= 10, "too few files were made: {files:?}");
        for (name, colours, channels) in &files {
            let path = dir.join(name);
            assert_eq!(
                colours_read_otherwise(&path),
                *colours,
                "{name}: its colours"
            );
            assert_eq!(
                channels_read_otherwise(&path),
                *channels,
                "{name}: its channels"
            );
        }
        // What an earlier version remembered of a file (its facts were named so) is not taken for one whose ProRes or AAC
        // is read otherwise: it is found out again. That of the others, and of one whose range only is, is taken.
        for (name, colours, channels) in files {
            let path = dir.join(name);
            let file = FileKey::of(&path).unwrap();
            crate::media_cache::remember_of("channels0", &file, "2");
            crate::media_cache::remember_of("colours", &file, "ordinary");
            // (The range of over-box.mp4 changes nothing that is found out about it.)
            let apart = (colours && name != "over-box.mp4") || channels;
            let known = |kind| crate::media_cache::fact(kind, &path);
            assert_eq!(known("channels0").is_none(), apart, "{name}: its channels");
            assert_eq!(known("colours").is_none(), apart, "{name}: its colours");
        }
    }
}
