//! M6.1404: what the codings of an FLV since 2023 ([`crate::flv`], "Enhanced RTMP" v2) say of themselves that its MP4
//! needs ([`crate::flv_mp4`]): the size of the pictures of HEVC, AV1 and VP9, how many samples a frame of Opus, AC-3,
//! E-AC-3 and FLAC plays, and the boxes that describe each in a sample entry.
//!
//! From the specifications (none of their text is copied; no other program's source was read):
//!
//! - HEVC: ISO/IEC 14496-15 8.3.3.1 (the HEVCDecoderConfigurationRecord's arrays of parameter sets); the size is read by
//!   [`crate::programmes::hevc_size`] (ITU-T H.265 7.3.2.2.1).
//! - AV1: "AV1 Bitstream & Decoding Process Specification" 1.0.0 with Errata 1 (AOMedia, 2019-01-08) 5.3 (the OBU
//!   header and its size, `leb128`), 5.5 (the sequence header, `timing_info`, `decoder_model_info`, the operating
//!   points); "AV1 Codec ISO Media File Format Binding" 1.2.0 (AOMedia, 2019-12-12) 2.3 (`av1C`).
//! - VP9: "VP9 Bitstream & Decoding Process Specification" 0.6 (WebM project, 2016-03-31) 6.2 (`uncompressed_header`,
//!   `color_config`, `frame_size`); "VP Codec ISO Media File Format Binding" 1.0 (WebM project, 2017-03) (`vpcC`).
//! - Opus: RFC 6716 3.1 (the TOC byte: the frames and their length), RFC 7845 5.1 (the identification header
//!   `OpusHead`), "Encapsulation of Opus in ISO Base Media File Format" 0.6.8 (2016-04-28) 4.3 (`dOps`).
//! - AC-3 and E-AC-3: ETSI TS 102 366 V1.4.1 (2017-09) 4.4.1 and 4.4.2 (syncinfo and the first of bsi), Table 4.13 (the
//!   sizes of frames), E.1.2 (E-AC-3's), F.4 (`dac3`) and F.6 (`dec3`).
//! - FLAC: RFC 9639 (2024-12) 8.1 and 8.2 (the metadata block header and STREAMINFO), 9.1 (the frame header's block
//!   size); "Encapsulation of FLAC in ISO Base Media File Format" 0.0.4 (Xiph.org) 3.3.2 (`dfLa`).
//!
//! Every length comes from the file and is held against what there is.

use crate::flv_mp4::{audible, boxed};

/// Bits read one after the other, the highest of each byte first.
struct Bits<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Bits<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }

    /// The next `count` bits (at most 32) as a number.
    fn read(&mut self, count: u32) -> Option<u32> {
        let mut value = 0_u64;
        for _ in 0..count.min(32) {
            let byte = self.bytes.get(self.at / 8)?;
            let bit = byte >> (7 - self.at % 8) & 1;
            value = value << 1 | u64::from(bit);
            self.at = self.at.checked_add(1)?;
        }
        u32::try_from(value).ok()
    }

    fn flag(&mut self) -> Option<bool> {
        self.read(1).map(|bit| bit == 1)
    }

    /// AV1's `uvlc()` (4.10.3).
    fn uvlc(&mut self) -> Option<u32> {
        let mut zeros = 0;
        while !self.flag()? {
            zeros += 1;
            if zeros >= 32 {
                return Some(u32::MAX);
            }
        }
        let value = self.read(zeros)?;
        value.checked_add((1 << zeros) - 1)
    }
}

/// The size of the pictures of HEVC with the decoder's configuration record `hvcc`: as its first sequence parameter set
/// says.
pub(crate) fn hevc_size(hvcc: &[u8]) -> Option<(u32, u32)> {
    /// What a sequence parameter set is (H.265 Table 7-1).
    const SPS: u8 = 33;
    let arrays = *hvcc.get(22)?;
    let mut at = 23_usize;
    for _ in 0..arrays {
        let kind = *hvcc.get(at)? & 0x3F;
        let count = u16::from_be_bytes(*hvcc.get(at + 1..)?.first_chunk()?);
        at = at.checked_add(3)?;
        for _ in 0..count {
            let length = usize::from(u16::from_be_bytes(*hvcc.get(at..)?.first_chunk()?));
            let unit = hvcc.get(at.checked_add(2)?..)?.get(..length)?;
            if kind == SPS {
                return crate::programmes::hevc_size(&[&[0, 0, 1][..], unit].concat());
            }
            at = at.checked_add(2)?.checked_add(length)?;
        }
    }
    None
}

/// The size of the pictures of AV1, as the first sequence header among the OBUs `obus` says (the `configOBUs` of an
/// `av1C`, or a temporal unit).
pub(crate) fn av1_size(obus: &[u8]) -> Option<(u32, u32)> {
    /// What a sequence header is (5.3.1).
    const SEQUENCE_HEADER: u8 = 1;
    let mut at = 0_usize;
    while let Some(&header) = obus.get(at) {
        let kind = header >> 3 & 0x0F;
        let has_extension = header & 0x04 != 0;
        let has_size = header & 0x02 != 0;
        at = at.checked_add(1 + usize::from(has_extension))?;
        let rest = obus.get(at..)?;
        let (size, read) = match has_size {
            true => leb128(rest)?,
            false => (rest.len(), 0),
        };
        let body = rest.get(read..)?.get(..size)?;
        if kind == SEQUENCE_HEADER {
            return sequence_size(body).filter(|(width, height)| *width > 0 && *height > 0);
        }
        at = at.checked_add(read)?.checked_add(size)?;
    }
    None
}

/// A number in `leb128()` (4.10.5) and how many bytes it took.
fn leb128(bytes: &[u8]) -> Option<(usize, usize)> {
    let mut value = 0_u64;
    for (number, byte) in bytes.iter().take(8).enumerate() {
        value |= u64::from(byte & 0x7F) << (number * 7);
        if byte & 0x80 == 0 {
            return Some((usize::try_from(value).ok()?, number + 1));
        }
    }
    None
}

/// The largest picture of the sequence header `body` (5.5.1).
fn sequence_size(body: &[u8]) -> Option<(u32, u32)> {
    let mut bits = Bits::new(body);
    // seq_profile and still_picture.
    let _ = bits.read(4)?;
    if bits.flag()? {
        // reduced_still_picture_header: seq_level_idx[0] alone.
        let _ = bits.read(5)?;
    } else {
        let mut has_model = false;
        let mut delay_length = 0;
        if bits.flag()? {
            // timing_info(): num_units_in_display_tick, time_scale, and the ticks of a picture when they are equal.
            let _ = (bits.read(32)?, bits.read(32)?);
            if bits.flag()? {
                let _ = bits.uvlc()?;
            }
            has_model = bits.flag()?;
            if has_model {
                // decoder_model_info(): buffer_delay_length_minus_1, num_units_in_decoding_tick, and two lengths.
                delay_length = bits.read(5)? + 1;
                let _ = (bits.read(32)?, bits.read(10)?);
            }
        }
        let has_display_delay = bits.flag()?;
        let points = bits.read(5)? + 1;
        for _ in 0..points {
            // operating_point_idc, seq_level_idx and seq_tier.
            let _ = bits.read(12)?;
            if bits.read(5)? > 7 {
                let _ = bits.read(1)?;
            }
            if has_model && bits.flag()? {
                // operating_parameters_info(): the two buffer delays and low_delay_mode_flag.
                let _ = (bits.read(delay_length)?, bits.read(delay_length)?);
                let _ = bits.read(1)?;
            }
            if has_display_delay && bits.flag()? {
                let _ = bits.read(4)?;
            }
        }
    }
    let (across, down) = (bits.read(4)? + 1, bits.read(4)? + 1);
    let width = bits.read(across)?.checked_add(1)?;
    let height = bits.read(down)?.checked_add(1)?;
    Some((width, height))
}

/// The size of the pictures of VP9, as the key frame `frame` starts by saying (6.2); `None` for another frame.
pub(crate) fn vp9_size(frame: &[u8]) -> Option<(u32, u32)> {
    /// What starts a key frame's size (6.2.1, `frame_sync_code`).
    const SYNC: u32 = 0x49_8342;
    /// The colour space of RGB (7.2.2).
    const RGB: u32 = 7;
    let mut bits = Bits::new(frame);
    if bits.read(2)? != 2 {
        return None;
    }
    let low = bits.read(1)?;
    let profile = bits.read(1)? << 1 | low;
    if profile == 3 {
        let _ = bits.read(1)?;
    }
    // show_existing_frame, then frame_type (0: a key frame), show_frame and error_resilient_mode.
    if bits.flag()? || bits.flag()? {
        return None;
    }
    let _ = bits.read(2)?;
    if bits.read(24)? != SYNC {
        return None;
    }
    if profile >= 2 {
        let _ = bits.read(1)?;
    }
    let has_subsampling = matches!(profile, 1 | 3);
    if bits.read(3)? != RGB {
        // color_range, and subsampling_x, subsampling_y and a reserved bit.
        let _ = bits.read(1)?;
        if has_subsampling {
            let _ = bits.read(3)?;
        }
    } else if has_subsampling {
        let _ = bits.read(1)?;
    }
    let width = bits.read(16)?.checked_add(1)?;
    let height = bits.read(16)?.checked_add(1)?;
    Some((width, height))
}

/// The `vpcC` of the VPCodecConfigurationRecord `record` (an FLV may have it with the version and flags of the box in
/// front, as FFmpeg writes it, or without).
pub(crate) fn vpcc(record: &[u8]) -> Option<Vec<u8>> {
    /// The record's own bytes: profile, level, bits and colour, three codes of colour, and the length of what follows.
    const OWN: usize = 8;
    let record = match record {
        [1, 0, 0, 0, rest @ ..] if rest.len() >= OWN => rest,
        _ => record,
    };
    let extra = usize::from(u16::from_be_bytes(*record.get(OWN - 2..)?.first_chunk()?));
    let record = record.get(..OWN.checked_add(extra)?)?;
    Some(boxed(b"vpcC", &[&[1, 0, 0, 0], record]))
}

/// The samples at 48 kHz of the Opus packet that starts with `toc` and `count` (RFC 6716 3.1 and 3.2.5).
pub(crate) fn opus_samples(toc: u8, count: Option<u8>) -> Option<u32> {
    let config = toc >> 3;
    let one: &[u32] = match config {
        0..=11 => &[480, 960, 1920, 2880],
        12..=15 => &[480, 960],
        _ => &[120, 240, 480, 960],
    };
    let one = *one.get(usize::from(config) % one.len())?;
    let frames = match toc & 0x03 {
        0 => 1,
        1 | 2 => 2,
        _ => u32::from(count? & 0x3F),
    };
    Some(one * frames).filter(|samples| (1..=5760).contains(samples))
}

/// The sound of Opus with the identification header `head`: its sample entry, and the samples at its start that are not
/// heard (pre-skip). An empty header (the FLV may leave it out) is stereo, or `channels`.
pub(crate) fn opus_entry(head: &[u8], channels: Option<u8>) -> Option<(Vec<u8>, u32)> {
    /// What starts the header.
    const MAGIC: &[u8; 8] = b"OpusHead";
    let (channels, skip, rate, gain, mapping): (u8, u16, u32, [u8; 2], &[u8]) = match head {
        [] => (channels.unwrap_or(2), 0, 48_000, [0, 0], &[0]),
        _ => {
            let rest = head.strip_prefix(MAGIC)?;
            let &[version, count, s0, s1, r0, r1, r2, r3, g0, g1, family, ..] = rest else {
                return None;
            };
            // (A version of 16 or more is another format.)
            if version >= 16 || count == 0 {
                return None;
            }
            // The family, and for one other than 0 the streams, those that are pairs and each channel's place.
            let length = if family == 0 {
                1
            } else {
                3 + usize::from(count)
            };
            let mapping = rest.get(10..)?.get(..length)?;
            let gain = [g1, g0];
            let rate = u32::from_le_bytes([r0, r1, r2, r3]);
            (count, u16::from_le_bytes([s0, s1]), rate, gain, mapping)
        }
    };
    let dops = boxed(
        b"dOps",
        &[
            &[0, channels],
            &skip.to_be_bytes(),
            &rate.to_be_bytes(),
            &gain,
            mapping,
        ],
    );
    Some((
        audible(b"Opus", (channels, 16, 48_000), &dops),
        u32::from(skip),
    ))
}

/// A frame of AC-3 or E-AC-3: how many bytes it has, how many samples it plays at what rate, whether it starts what the
/// decoder plays (E-AC-3's independent substream 0, and every AC-3 frame), and the box of its stream (`dac3` / `dec3`).
pub(crate) struct DolbyFrame {
    pub(crate) bytes: usize,
    pub(crate) samples: u32,
    pub(crate) rate: u32,
    pub(crate) starts: bool,
    pub(crate) channels: u8,
    /// The sample entry's name and box.
    pub(crate) entry: (&'static [u8; 4], Vec<u8>),
}

/// The frame of AC-3 or E-AC-3 that `head` (its first eight bytes or more) starts.
pub(crate) fn dolby_frame(head: &[u8]) -> Option<DolbyFrame> {
    /// The words of AC-3 frames by frmsizecod / 2 and fscod (Table 4.13; 44.1 kHz's one word more in odd codes).
    const WORDS: [[u16; 3]; 19] = [
        [64, 69, 96],
        [80, 87, 120],
        [96, 104, 144],
        [112, 121, 168],
        [128, 139, 192],
        [160, 174, 240],
        [192, 208, 288],
        [224, 243, 336],
        [256, 278, 384],
        [320, 348, 480],
        [384, 417, 576],
        [448, 487, 672],
        [512, 557, 768],
        [640, 696, 960],
        [768, 835, 1152],
        [896, 975, 1344],
        [1024, 1114, 1536],
        [1152, 1253, 1728],
        [1280, 1393, 1920],
    ];
    /// Speakers by acmod (Table 4.3).
    const SPEAKERS: [u8; 8] = [2, 1, 2, 3, 3, 4, 4, 5];
    let &[0x0B, 0x77, b2, b3, b4, b5, _, ..] = head else {
        return None;
    };
    let bsid = b5 >> 3;
    if bsid <= 8 {
        let (fscod, code) = (b4 >> 6, b4 & 0x3F);
        let rate = [48_000, 44_100, 32_000].get(usize::from(fscod)).copied()?;
        let words = WORDS.get(usize::from(code >> 1))?.get(usize::from(fscod))?;
        let words = usize::from(*words) + usize::from(fscod == 1 && code & 1 == 1);
        let mut bits = Bits::new(head.get(6..)?);
        let acmod = bits.read(3)?;
        // cmixlev, surmixlev and dsurmod, where there are.
        let skipped = 2
            * (u32::from(acmod & 1 == 1 && acmod != 1)
                + u32::from(acmod & 4 != 0)
                + u32::from(acmod == 2));
        let _ = bits.read(skipped)?;
        let lfe = bits.read(1)?;
        let packed = u32::from(fscod) << 22
            | u32::from(bsid) << 17
            | u32::from(b5 & 0x07) << 14
            | acmod << 11
            | lfe << 10
            | u32::from(code >> 1) << 5;
        let channels = SPEAKERS.get(usize::try_from(acmod).ok()?)? + u8::try_from(lfe).ok()?;
        return Some(DolbyFrame {
            bytes: words * 2,
            samples: 1536,
            rate,
            starts: true,
            channels,
            entry: (b"ac-3", boxed(b"dac3", &[&packed.to_be_bytes()[1..]])),
        });
    }
    if !(11..=16).contains(&bsid) {
        return None;
    }
    // E-AC-3 (E.1.2.1 and E.1.2.2): strmtyp, substreamid, frmsiz; fscod and numblkscod or fscod2; acmod, lfeon.
    let (kind, substream) = (b2 >> 6, b2 >> 3 & 0x07);
    let bytes = (usize::from(b2 & 0x07) << 8 | usize::from(b3)).checked_add(1)? * 2;
    let fscod = b4 >> 6;
    let second = usize::from(b4 >> 4 & 0x03);
    let (rate, blocks) = match fscod {
        3 => ([24_000, 22_050, 16_000].get(second).copied()?, 6),
        _ => (
            [48_000, 44_100, 32_000].get(usize::from(fscod)).copied()?,
            [1, 2, 3, 6].get(second).copied()?,
        ),
    };
    let (acmod, lfe) = (b4 >> 1 & 0x07, b4 & 0x01);
    let samples = blocks * 256;
    // data_rate (kbit/s), one independent substream, and its fscod, bsid, asvc, bsmod (not said: 0), acmod, lfeon and
    // no dependent substreams.
    let rate_kbps = u32::try_from(bytes)
        .ok()?
        .saturating_mul(8)
        .saturating_mul(rate)
        / samples
        / 1000;
    let mut dec3 = Vec::with_capacity(5);
    dec3.extend_from_slice(
        &u16::try_from(rate_kbps.min(0x1FFF) << 3)
            .ok()?
            .to_be_bytes(),
    );
    dec3.push(fscod << 6 | bsid << 1);
    dec3.push(acmod << 1 | lfe);
    dec3.push(0);
    let channels = SPEAKERS.get(usize::from(acmod))? + lfe;
    Some(DolbyFrame {
        bytes,
        samples,
        rate,
        starts: kind != 1 && substream == 0,
        channels,
        entry: (b"ec-3", boxed(b"dec3", &[&dec3])),
    })
}

/// FLAC's STREAMINFO (34 bytes) from what an FLV starts it with: the signature and metadata blocks, or the block alone.
pub(crate) fn flac_info(start: &[u8]) -> Option<&[u8]> {
    /// The bytes of STREAMINFO (8.2).
    const INFO: usize = 34;
    match start.strip_prefix(b"fLaC") {
        // The first block is STREAMINFO (type 0) of its length.
        Some(&[header, l0, l1, l2, ref rest @ ..]) => {
            let length = usize::from(l0) << 16 | usize::from(l1) << 8 | usize::from(l2);
            (header & 0x7F == 0 && length == INFO).then_some(())?;
            rest.get(..INFO)
        }
        Some(_) => None,
        None => start.get(..INFO).filter(|_| start.len() == INFO),
    }
}

/// The sample entry of FLAC with the STREAMINFO `info`, its rate and its largest block.
pub(crate) fn flac_entry(info: &[u8]) -> Option<(Vec<u8>, u32, u32)> {
    let mut bits = Bits::new(info);
    let _ = bits.read(16)?;
    let largest = bits.read(16)?;
    let _ = (bits.read(24)?, bits.read(24)?);
    let rate = bits.read(20)?;
    let channels = u8::try_from(bits.read(3)? + 1).ok()?;
    let depth = u8::try_from(bits.read(5)? + 1).ok()?;
    (rate > 0 && largest > 0).then_some(())?;
    // A FullBox, and the one block it holds, which is the last.
    let dfla = boxed(b"dfLa", &[&[0, 0, 0, 0], &[0x80, 0, 0, 34], info]);
    // (A rate above 65,535 does not fit the entry's 16 bits; the media's own clock says it.)
    let entry = audible(b"fLaC", (channels, depth, rate), &dfla);
    Some((entry, rate, largest))
}

/// The samples of the FLAC frame whose header `head` starts with (9.1.1 and 9.1.2: its block size, which may follow
/// the coded number).
pub(crate) fn flac_block(head: &[u8]) -> Option<u32> {
    let &[0xFF, sync, sizes, ..] = head else {
        return None;
    };
    if sync & 0xFE != 0xF8 {
        return None;
    }
    let code = sizes >> 4;
    match code {
        1 => Some(192),
        2..=5 => Some(144 << code),
        8..=15 => Some(1 << code),
        6 | 7 => {
            // The coded number: a first byte with as many high ones as it has bytes (one when it has none).
            let first = *head.get(4)?;
            let length = match first.leading_ones() {
                0 => 1,
                ones @ 2..=7 => usize::try_from(ones).ok()?,
                _ => return None,
            };
            let at = 4 + length;
            match code {
                6 => Some(u32::from(*head.get(at)?) + 1),
                _ => Some(u32::from(u16::from_be_bytes(*head.get(at..)?.first_chunk()?)) + 1),
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;

    /// M6.1404: the TOC of an Opus packet says how much it plays (RFC 6716 3.1: SILK, hybrid and CELT frames, one, two
    /// or many of them), and nothing else is taken for a packet.
    #[test]
    fn an_opus_packet_says_how_long_it_is() {
        // 20 ms of CELT (config 31), SILK's 60 ms (3) and hybrid's 10 ms (12).
        assert_eq!(opus_samples(31 << 3, None), Some(960));
        assert_eq!(opus_samples(3 << 3, None), Some(2880));
        assert_eq!(opus_samples(12 << 3 | 1, None), Some(960));
        // Code 3: so many frames as its second byte says, and no more than 120 ms.
        assert_eq!(opus_samples(31 << 3 | 3, Some(3)), Some(2880));
        assert_eq!(opus_samples(31 << 3 | 3, Some(7)), None);
        assert_eq!(opus_samples(31 << 3 | 3, None), None);
        assert_eq!(opus_samples(31 << 3 | 3, Some(0)), None);
    }

    /// M6.1404: an `OpusHead` becomes its `dOps` (the numbers turned big-endian, the mapping kept), and one that is
    /// short or of another version is none.
    #[test]
    fn an_opus_header_becomes_its_box() {
        let head = [
            &b"OpusHead"[..],
            &[1, 2],
            &312_u16.to_le_bytes(),
            &44_100_u32.to_le_bytes(),
            &(-256_i16).to_le_bytes(),
            &[0],
        ]
        .concat();
        let (entry, skip) = opus_entry(&head, None).unwrap();
        assert_eq!(skip, 312);
        let at = entry.windows(4).position(|name| name == b"dOps").unwrap();
        assert_eq!(&entry[at + 4..], &[0, 2, 1, 56, 0, 0, 172, 68, 0xFF, 0, 0]);
        for cut in 0..head.len() {
            assert!(opus_entry(&head[..cut], None).is_none() || cut == 0);
        }
        let mut other = head.clone();
        other[8] = 16;
        assert!(opus_entry(&other, None).is_none());
        assert_eq!(opus_entry(&[], Some(1)).unwrap().1, 0);
    }

    /// M6.1404: a FLAC frame's header says its block size, in the code or in the byte or two behind the coded number.
    #[test]
    fn a_flac_frame_says_its_block_size() {
        assert_eq!(flac_block(&[0xFF, 0xF8, 0xA9, 0x08, 0x00]), Some(1024));
        assert_eq!(flac_block(&[0xFF, 0xF8, 0x19, 0x08, 0x00]), Some(192));
        assert_eq!(flac_block(&[0xFF, 0xF8, 0x59, 0x08, 0x00]), Some(4608));
        // In the byte behind a coded number of one byte, and the two behind one of two.
        assert_eq!(flac_block(&[0xFF, 0xF9, 0x69, 0x08, 0x05, 99]), Some(100));
        assert_eq!(
            flac_block(&[0xFF, 0xF9, 0x79, 0x08, 0xC2, 0x80, 0x01, 0x00]),
            Some(257)
        );
        assert_eq!(flac_block(&[0xFF, 0xF8, 0x09, 0x08, 0x00]), None);
        assert_eq!(flac_block(&[0xFF, 0xF9, 0x69, 0x08, 0xFF, 0]), None);
        assert_eq!(flac_block(&[0xFF, 0xF8]), None);
    }

    /// M6.1404: whatever the bytes, the readers of the headers answer.
    #[test]
    fn any_bytes_are_answered() {
        let mut bytes = vec![0_u8; 64];
        for seed in 0..20_000_u32 {
            let mut state = seed.wrapping_mul(2_654_435_761).max(1);
            for byte in &mut bytes {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                *byte = state as u8;
            }
            let length = (seed as usize) % bytes.len();
            let part = &bytes[..length];
            let _ = (hevc_size(part), av1_size(part), vp9_size(part), vpcc(part));
            let _ = (opus_entry(part, None), dolby_frame(part), flac_info(part));
            let _ = (flac_block(part), flac_entry(part));
            let with_sync = [&[0x0B, 0x77][..], part].concat();
            let _ = dolby_frame(&with_sync);
        }
    }
}
