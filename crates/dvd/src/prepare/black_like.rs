//! M6.1348: black in the shape of a DVD clip that goes on the disc as it is at a width other than 720 (352 or 704), or as
//! MPEG-1: the black after its video, up to the end of the sound (M6.1344), is joined to it, and the clips of a title
//! share one picture size and coding. DiscCraft's encoder makes 720 wide MPEG-2 only, so this black is written here, bit
//! by bit, from the clip's own sequence header (ITU-T H.262 | ISO/IEC 13818-2 for MPEG-2, ISO/IEC 11172-2 for MPEG-1):
//! each GOP a closed one of an I picture whose macroblocks hold only the DC of black, then P pictures that copy it (each
//! slice's first and last macroblock "motion compensated, not coded", the others skipped). The sequence header is the
//! clip's (size, aspect, bit rate, buffer, matrices, scan), at the disc's frame rate.

use crate::DvdError;
use disccraft_project::VideoStandard;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

/// The most bytes read for the first sequence header of a clip's stream.
const HEAD_BYTES: u64 = 1 << 20;

/// The longest sequence header, from its start code: size, rates and buffer, and both matrices (H.262 6.2.2.1).
const HEADER_BYTES: usize = 4 + 8 + 64 + 64;

/// The longest extension after it that is taken: the longest there is, the four matrices of a quant matrix extension
/// (H.262 6.2.3.2).
const EXTENSION_BYTES: usize = 4 + 257;

/// The sequence headers of a clip and what the black is written to fit.
struct Shape {
    /// The sequence header and its extensions, as the black's.
    headers: Vec<u8>,
    /// Whether the stream is MPEG-1 (no sequence extension).
    mpeg1: bool,
    /// Whether its MPEG-2 sequence is a progressive one.
    progressive: bool,
    /// Macroblocks across and down.
    across: u16,
    down: u16,
}

/// The black of `frames` pictures, with a GOP starting at each of `gop_starts` too, in the shape of the clip whose
/// elementary stream is `es`, on a disc of `standard`: kept in `cache_dir`, made once.
///
/// # Errors
///
/// When the stream has no sequence header of a DVD's size and 4:2:0 pictures, or the file cannot be read or written.
pub(super) fn black_file_like(
    cache_dir: &Path,
    (frames, gop_starts): (u32, &[u32]),
    standard: VideoStandard,
    es: &Path,
) -> Result<PathBuf, DvdError> {
    let shape = shape_of(es, standard)?;
    // (The writer's own version: a black made otherwise is another file.)
    let mut seed = super::fnv1a64(b"black like a clip 1", super::FNV_OFFSET);
    seed = super::fnv1a64(super::standard_tag(standard).as_bytes(), seed);
    seed = super::fnv1a64(&shape.headers, seed);
    seed = super::fnv1a64(&frames.to_le_bytes(), seed);
    for start in gop_starts {
        seed = super::fnv1a64(&start.to_le_bytes(), seed);
    }
    let path = crate::cache::file(cache_dir, &format!("{seed:016x}.black.m2v"));
    if path.is_file() {
        return Ok(path);
    }
    fs::create_dir_all(cache_dir).map_err(|err| crate::io_error(cache_dir, err))?;
    let part = crate::cache::file(
        cache_dir,
        &format!("{seed:016x}.black.{}.part", super::part_tag()),
    );
    super::write_black(&part, &path, |out| {
        black_like(&shape, (frames, gop_starts), standard, (&part, out))
    })?;
    Ok(path)
}

/// M6.1647: about the bytes of the black [`black_file_like`] makes of `frames` pictures with a GOP at each of `gop_starts`
/// for a clip of pictures `size` wide and high, of MPEG-1 or not (`mpeg1`): as it writes them, but with the shortest
/// headers a clip has (a sequence header without matrices, and of MPEG-2 its sequence extension alone, at each GOP) and
/// the fewest macroblock rows its size has, so no more than it takes. (Its headers are the clip's own, in its stream, which
/// is taken out for the build.)
pub(super) fn black_like_bytes(
    (width, height): (u16, u16),
    mpeg1: bool,
    (frames, gop_starts): (u32, &[u32]),
    standard: VideoStandard,
    counted: super::BlackAs,
) -> u64 {
    let shape = Shape {
        headers: vec![0; if mpeg1 { 12 } else { 12 + 10 }],
        mpeg1,
        progressive: true,
        across: width.div_ceil(16).max(1),
        down: height.div_ceil(16).max(1),
    };
    let gop_size = match standard {
        VideoStandard::Ntsc => 15,
        VideoStandard::Pal => 12,
    };
    let length = |bytes: Vec<u8>| u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    let first = length(shape.headers.clone())
        .saturating_add(length(gop_header(0, 30)))
        .saturating_add(length(picture_header(&shape, 0, false)))
        .saturating_add(length(intra_picture(&shape)));
    let copy = length(picture_header(&shape, 1, true)).saturating_add(length(copy_picture(&shape)));
    let mut sizes = vec![copy; gop_size];
    if let Some(start) = sizes.first_mut() {
        *start = first;
    }
    super::gop_bytes(&sizes, (frames, gop_starts), counted)
}

/// The first sequence header of the elementary stream `es` and its extensions, at `standard`'s frame rate.
fn shape_of(es: &Path, standard: VideoStandard) -> Result<Shape, DvdError> {
    let mut head = Vec::new();
    fs::File::open(es)
        .and_then(|file| file.take(HEAD_BYTES).read_to_end(&mut head))
        .map_err(|err| crate::io_error(es, err))?;
    shape_in(&head, standard).ok_or_else(|| {
        DvdError::Unsupported(format!(
            "{}: no sequence header of a DVD's video to make black after it",
            es.display()
        ))
    })
}

/// [`shape_of`] the first bytes `head` of a stream.
fn shape_in(head: &[u8], standard: VideoStandard) -> Option<Shape> {
    // Each start code's place, up to the first GOP or picture after the first sequence header.
    let codes: Vec<usize> = head
        .windows(3)
        .enumerate()
        .filter(|(_, bytes)| *bytes == [0, 0, 1])
        .map(|(at, _)| at)
        .collect();
    let first = codes
        .iter()
        .position(|at| head.get(at + 3) == Some(&0xB3))?;
    let mut headers = Vec::new();
    let mut mpeg1 = true;
    // M6.1363: no longer than their fields, and one of each extension: they are written again at every GOP of the black,
    // and a damaged clip's first megabyte may all pass for one.
    let mut extensions = [false; 16];
    for (index, at) in codes.iter().enumerate().skip(first) {
        let code = *head.get(at + 3)?;
        let end = codes.get(index + 1).copied().unwrap_or(head.len());
        let part = head.get(*at..end)?;
        match code {
            0xB3 if index == first => {
                headers.extend_from_slice(part.get(..HEADER_BYTES).unwrap_or(part));
            }
            // The sequence extension, and the others that follow it (display, matrices).
            0xB5 => {
                let id = part.get(4).map_or(0, |id| id >> 4);
                if id == 1 {
                    mpeg1 = false;
                }
                let taken = extensions
                    .get_mut(usize::from(id))
                    .is_some_and(|taken| !std::mem::replace(taken, true));
                if taken {
                    headers.extend_from_slice(part.get(..EXTENSION_BYTES).unwrap_or(part));
                }
            }
            // (User data is left out.)
            0xB2 => {}
            _ => break,
        }
    }
    // (Zero bytes before the next start code, if any, stay: they are stuffing there.)
    let width = (u16::from(*headers.get(4)?) << 4) | u16::from(*headers.get(5)? >> 4);
    let height = (u16::from(*headers.get(5)? & 0x0F) << 8) | u16::from(*headers.get(6)?);
    // Only a DVD's sizes (ISO 13818-2 / 11172-2 as DVD-Video takes them).
    let lines = match standard {
        VideoStandard::Ntsc => 480,
        VideoStandard::Pal => 576,
    };
    let fits = if mpeg1 {
        width == 352 && height == lines / 2
    } else {
        matches!(width, 352 | 704 | 720)
            && (height == lines || (width == 352 && height == lines / 2))
    };
    if !fits {
        return None;
    }
    // At the disc's frame rate (a film clip's black is shown as the disc's frames, as a gap's).
    let rate = match standard {
        VideoStandard::Ntsc => 4,
        VideoStandard::Pal => 3,
    };
    let aspect_rate = headers.get_mut(7)?;
    *aspect_rate = (*aspect_rate & 0xF0) | rate;
    let mut progressive = false;
    if !mpeg1 {
        let extension = sequence_extension(&headers)?;
        let shape = *headers.get(extension + 5)?;
        // 4:2:0 only.
        if (shape >> 1) & 3 != 1 {
            return None;
        }
        progressive = shape & 0x08 != 0;
        // Of no other frame rate.
        let rate_extension = headers.get_mut(extension + 9)?;
        *rate_extension &= 0x80;
    }
    // The macroblock rows of a frame picture: an interlaced MPEG-2 sequence's are counted in pairs (H.262 6.3.3).
    let down = if mpeg1 || progressive {
        height.div_ceil(16)
    } else {
        2 * height.div_ceil(32)
    };
    Some(Shape {
        headers,
        mpeg1,
        progressive,
        across: width.div_ceil(16),
        down,
    })
}

/// Where the sequence extension's start code is in `headers`.
fn sequence_extension(headers: &[u8]) -> Option<usize> {
    headers
        .windows(5)
        .position(|bytes| {
            bytes.get(..4) == Some(&[0, 0, 1, 0xB5]) && bytes.get(4).is_some_and(|id| id >> 4 == 1)
        })
        .and_then(|at| (headers.len() >= at + 10).then_some(at))
}

/// Writes the black of `frames` pictures of `shape` to `out` (the file `path`), a GOP at least every 15 (NTSC) or 12 (PAL)
/// and at each of `gop_starts`.
fn black_like(
    shape: &Shape,
    (frames, gop_starts): (u32, &[u32]),
    standard: VideoStandard,
    (path, out): (&Path, &mut impl std::io::Write),
) -> Result<(), DvdError> {
    let (gop_size, per_second) = match standard {
        VideoStandard::Ntsc => (15_u32, 30_u32),
        VideoStandard::Pal => (12, 25),
    };
    let intra = intra_picture(shape);
    let copy = copy_picture(shape);
    let mut in_gop = 0_u32;
    let gop_starts: std::collections::HashSet<u32> = gop_starts.iter().copied().collect();
    let mut pictures = Vec::new();
    for frame in 0..frames {
        pictures.clear();
        if in_gop >= gop_size || frame == 0 || gop_starts.contains(&frame) {
            super::check_stop()?;
            in_gop = 0;
            pictures.extend_from_slice(&shape.headers);
            pictures.extend_from_slice(&gop_header(frame, per_second));
        }
        pictures.extend_from_slice(&picture_header(shape, in_gop, in_gop > 0));
        pictures.extend_from_slice(if in_gop == 0 { &intra } else { &copy });
        out.write_all(&pictures)
            .map_err(|err| crate::io_error(path, err))?;
        in_gop = in_gop.saturating_add(1);
    }
    Ok(())
}

/// A closed GOP's header, its time code `frame` pictures in at `per_second` (not drop frame).
pub(super) fn gop_header(frame: u32, per_second: u32) -> Vec<u8> {
    let seconds = frame / per_second;
    let mut bits = Bits::default();
    bits.start_code(0xB8);
    // drop_frame_flag, hours, minutes, marker, seconds, pictures.
    bits.put(0, 1);
    bits.put((seconds / 3600) % 24, 5);
    bits.put((seconds / 60) % 60, 6);
    bits.put(1, 1);
    bits.put(seconds % 60, 6);
    bits.put(frame % per_second, 6);
    // closed_gop, broken_link.
    bits.put(1, 1);
    bits.put(0, 1);
    bits.finish()
}

/// A picture's header (and, in MPEG-2, its coding extension): the `number`th of its GOP, an I picture or (`copied`) a P one.
fn picture_header(shape: &Shape, number: u32, copied: bool) -> Vec<u8> {
    let mut bits = Bits::default();
    bits.start_code(0x00);
    bits.put(number & 0x3FF, 10);
    bits.put(if copied { 2 } else { 1 }, 3);
    // vbv_delay: not given.
    bits.put(0xFFFF, 16);
    if copied {
        // full_pel_forward_vector, forward_f_code (MPEG-2: 7, the extension has them).
        bits.put(0, 1);
        bits.put(if shape.mpeg1 { 1 } else { 7 }, 3);
    }
    // extra_bit_picture.
    bits.put(0, 1);
    if !shape.mpeg1 {
        bits.start_code(0xB5);
        bits.put(8, 4);
        // f_code[0][0], [0][1], [1][0], [1][1]: forward ones of 1 for a P picture.
        let forward = if copied { 1 } else { 15 };
        for code in [forward, forward, 15, 15] {
            bits.put(code, 4);
        }
        // intra_dc_precision 8 bits, a frame picture, top field first (none in a progressive sequence), frame prediction
        // and DCT.
        bits.put(0, 2);
        bits.put(3, 2);
        bits.put(u32::from(!shape.progressive), 1);
        bits.put(1, 1);
        // concealment_motion_vectors, q_scale_type, intra_vlc_format, alternate_scan, repeat_first_field.
        bits.put(0, 5);
        // chroma_420_type, progressive_frame (one still picture), composite_display_flag.
        bits.put(1, 1);
        bits.put(1, 1);
        bits.put(0, 1);
    }
    bits.finish()
}

/// The slices of an I picture of black: every macroblock intra, its blocks the DC of black alone.
fn intra_picture(shape: &Shape) -> Vec<u8> {
    let mut bits = Bits::default();
    for row in 0..shape.down {
        slice_start(&mut bits, row);
        for column in 0..shape.across {
            // macroblock_address_increment 1, macroblock_type intra.
            bits.put(1, 1);
            bits.put(1, 1);
            for block in 0..6 {
                if block < 4 {
                    if column == 0 && block == 0 {
                        // dct_dc_size_luminance 7 ("111110") and the difference from 128 to 16: -112 as 15.
                        bits.put(0b11_1110, 6);
                        bits.put(15, 7);
                    } else {
                        // Size 0 ("100"): the same as the block before.
                        bits.put(0b100, 3);
                    }
                } else {
                    // dct_dc_size_chrominance 0 ("00"): 128, as the predictor starts.
                    bits.put(0, 2);
                }
                // End of block.
                bits.put(0b10, 2);
            }
        }
    }
    bits.finish()
}

/// The slices of a P picture that copies the picture before it: each slice's first and last macroblocks motion
/// compensated with no motion and no coefficients, the ones between skipped.
fn copy_picture(shape: &Shape) -> Vec<u8> {
    let mut bits = Bits::default();
    for row in 0..shape.down {
        slice_start(&mut bits, row);
        copied_macroblock(&mut bits, 1);
        if shape.across > 1 {
            copied_macroblock(&mut bits, u32::from(shape.across) - 1);
        }
    }
    bits.finish()
}

/// A slice's start code for macroblock row `row` and its header (quantiser scale 8, no extra information).
fn slice_start(bits: &mut Bits, row: u16) {
    // (Rows of a DVD's sizes: up to 36, under the 175 that slice start codes name.)
    bits.start_code(
        u8::try_from(row.saturating_add(1))
            .unwrap_or(0xAF)
            .min(0xAF),
    );
    bits.put(8, 5);
    bits.put(0, 1);
}

/// A macroblock `increment` on from the one before: "motion compensated, not coded", with no motion.
fn copied_macroblock(bits: &mut Bits, increment: u32) {
    address_increment(bits, increment);
    // macroblock_type "001", then motion_code 0 ("1") across and down.
    bits.put(0b001, 3);
    bits.put(1, 1);
    bits.put(1, 1);
}

/// macroblock_address_increment of `increment` (Table B.1: escapes of 33, then the code of the rest).
fn address_increment(bits: &mut Bits, increment: u32) {
    const CODES: [(u32, u32); 33] = [
        (0b1, 1),
        (0b011, 3),
        (0b010, 3),
        (0b0011, 4),
        (0b0010, 4),
        (0b0_0011, 5),
        (0b0_0010, 5),
        (0b000_0111, 7),
        (0b000_0110, 7),
        (0b0000_1011, 8),
        (0b0000_1010, 8),
        (0b0000_1001, 8),
        (0b0000_1000, 8),
        (0b0000_0111, 8),
        (0b0000_0110, 8),
        (0b00_0001_0111, 10),
        (0b00_0001_0110, 10),
        (0b00_0001_0101, 10),
        (0b00_0001_0100, 10),
        (0b00_0001_0011, 10),
        (0b00_0001_0010, 10),
        (0b000_0010_0011, 11),
        (0b000_0010_0010, 11),
        (0b000_0010_0001, 11),
        (0b000_0010_0000, 11),
        (0b000_0001_1111, 11),
        (0b000_0001_1110, 11),
        (0b000_0001_1101, 11),
        (0b000_0001_1100, 11),
        (0b000_0001_1011, 11),
        (0b000_0001_1010, 11),
        (0b000_0001_1001, 11),
        (0b000_0001_1000, 11),
    ];
    let mut left = increment.max(1);
    while left > 33 {
        // macroblock_escape.
        bits.put(0b000_0000_1000, 11);
        left -= 33;
    }
    if let Some((code, length)) = CODES.get(usize::try_from(left - 1).unwrap_or(0)) {
        bits.put(*code, *length);
    }
}

/// Bits written most significant first.
#[derive(Default)]
struct Bits {
    out: Vec<u8>,
    /// The bits not yet a whole byte, and how many.
    pending: u32,
    count: u32,
}

impl Bits {
    /// The low `length` bits of `value` (up to 24).
    fn put(&mut self, value: u32, length: u32) {
        for bit in (0..length).rev() {
            self.pending = (self.pending << 1) | ((value >> bit) & 1);
            self.count += 1;
            if self.count == 8 {
                self.out.push((self.pending & 0xFF) as u8);
                self.pending = 0;
                self.count = 0;
            }
        }
    }

    /// Zero bits up to the next byte.
    fn align(&mut self) {
        while self.count != 0 {
            self.put(0, 1);
        }
    }

    /// The start code `code`, at a byte.
    fn start_code(&mut self, code: u8) {
        self.align();
        self.out.extend_from_slice(&[0, 0, 1, code]);
    }

    fn finish(mut self) -> Vec<u8> {
        self.align();
        self.out
    }
}

#[cfg(test)]
mod tests {
    use super::super::BlackAs::File;
    use super::{black_like, black_like_bytes, shape_in};
    use disccraft_project::VideoStandard;

    /// A sequence header of `width` x `height` (MPEG-1 without an extension), 4:3, 29.97 or 25, with its extension.
    fn headers(width: u16, height: u16, mpeg2: bool) -> Vec<u8> {
        let mut bytes = vec![0, 0, 1, 0xB3];
        bytes.push((width >> 4) as u8);
        bytes.push((((width & 0x0F) << 4) | (height >> 8)) as u8);
        bytes.push((height & 0xFF) as u8);
        // Aspect 2 (or MPEG-1's 0xC), frame rate 1 (23.976), bit rate, marker, VBV 112, no matrices.
        bytes.push(if mpeg2 { 0x21 } else { 0xC1 });
        bytes.extend_from_slice(&[0x04, 0x65, 0xE3, 0x80]);
        if mpeg2 {
            // Main profile at main level, progressive, 4:2:0, frame rate extension 1/1.
            bytes.extend_from_slice(&[0, 0, 1, 0xB5, 0x14, 0x8A, 0x00, 0x01, 0x00, 0x21]);
        }
        bytes.extend_from_slice(&[0, 0, 1, 0xB8]);
        bytes
    }

    /// The headers are the clip's, at the disc's frame rate and interlaced; a size a DVD has not is refused.
    #[test]
    fn the_shape_is_the_clips_at_the_discs_rate() {
        let shape = shape_in(&headers(352, 480, true), VideoStandard::Ntsc).unwrap();
        assert!(!shape.mpeg1);
        assert!(shape.progressive);
        assert_eq!((shape.across, shape.down), (22, 30));
        assert_eq!(shape.headers.get(7), Some(&0x24));
        assert_eq!(shape.headers.get(17), Some(&0x8A));
        assert_eq!(shape.headers.get(21), Some(&0x00));
        // An interlaced one of 240 lines: 16 rows of macroblocks, in pairs.
        let mut interlaced = headers(352, 240, true);
        if let Some(byte) = interlaced.get_mut(17) {
            *byte &= !0x08;
        }
        let shape = shape_in(&interlaced, VideoStandard::Ntsc).unwrap();
        assert_eq!((shape.across, shape.down), (22, 16));
        let shape = shape_in(&headers(352, 288, false), VideoStandard::Pal).unwrap();
        assert!(shape.mpeg1);
        assert_eq!((shape.across, shape.down), (22, 18));
        assert_eq!(shape.headers.len(), 12);
        assert_eq!(shape.headers.get(7), Some(&0xC3));
        assert!(shape_in(&headers(640, 480, true), VideoStandard::Ntsc).is_none());
        assert!(shape_in(&headers(704, 240, true), VideoStandard::Ntsc).is_none());
        assert!(shape_in(&headers(352, 480, false), VideoStandard::Ntsc).is_none());
        assert!(shape_in(&[0, 0, 1, 0xB8], VideoStandard::Ntsc).is_none());
        assert!(shape_in(&[0, 0, 1, 0xB3, 0x16], VideoStandard::Ntsc).is_none());
    }

    /// M6.1363: of a damaged clip whose first megabyte passes for one header, or for thousands of extensions, only the
    /// headers' own bytes are taken: they are in every GOP of the black, which took gigabytes.
    #[test]
    fn the_headers_are_no_longer_than_their_fields() {
        let clean = headers(352, 480, true);
        let (sequence, extension) = (clean.get(..12).unwrap(), clean.get(12..22).unwrap());
        let filling = vec![0x55; 300_000];
        let display = [&[0, 0, 1, 0xB5, 0x2B, 1, 1, 1][..], &filling].concat();
        let many: Vec<u8> = (0..10_000).flat_map(|_| display[..8].to_vec()).collect();
        for after in [display, many] {
            let bytes = [
                sequence,
                &filling,
                extension,
                &filling,
                &after,
                &[0, 0, 1, 0xB8],
            ];
            let shape = shape_in(&bytes.concat(), VideoStandard::Ntsc).unwrap();
            assert!(
                shape.headers.len() <= 140 + 2 * 261,
                "{}",
                shape.headers.len()
            );
            assert_eq!((shape.across, shape.down), (22, 30));
        }
    }

    /// M6.1647: the black the estimate counts in a clip's shape is what is written of a clip with the shortest headers,
    /// and less than that of an interlaced clip of 240 lines (its rows of macroblocks are in pairs: one more).
    #[test]
    fn the_black_counted_is_no_more_than_it_takes() {
        let made = |width: u16, height: u16, mpeg2: bool, standard, length: (u32, &[u32])| {
            let mut header = headers(width, height, mpeg2);
            if height == 240
                && let Some(byte) = header.get_mut(17)
            {
                *byte &= !0x08;
            }
            let shape = shape_in(&header, standard).unwrap();
            let mut stream = Vec::new();
            black_like(
                &shape,
                length,
                standard,
                (std::path::Path::new("black"), &mut stream),
            )
            .unwrap();
            u64::try_from(stream.len()).unwrap()
        };
        let (ntsc, pal) = (VideoStandard::Ntsc, VideoStandard::Pal);
        for length in [
            (1, &[][..]),
            (40, &[20][..]),
            (1799, &[15, 16, 900, 0, 5000][..]),
        ] {
            for (width, height, mpeg2, standard) in [
                (704, 480, true, ntsc),
                (720, 576, true, pal),
                (352, 576, true, pal),
                (352, 240, false, ntsc),
                (352, 288, false, pal),
            ] {
                let counted = black_like_bytes((width, height), !mpeg2, length, standard, File);
                let made = made(width, height, mpeg2, standard, length);
                assert_eq!(counted, made, "{width}x{height} {mpeg2} {length:?}");
            }
            let counted = black_like_bytes((352, 240), false, length, ntsc, File);
            let made = made(352, 240, true, ntsc, length);
            assert!(counted < made, "{counted} of {made}");
        }
    }

    /// A GOP at the start, every 15 pictures and at each one asked for; I pictures there, P pictures between.
    #[test]
    fn gops_start_where_asked() {
        let shape = shape_in(&headers(704, 480, true), VideoStandard::Ntsc).unwrap();
        let mut stream = Vec::new();
        let out = (std::path::Path::new("black"), &mut stream);
        black_like(&shape, (40, &[20]), VideoStandard::Ntsc, out).unwrap();
        let codes: Vec<u8> = stream
            .windows(4)
            .filter(|bytes| bytes.get(..3) == Some(&[0, 0, 1]))
            .filter_map(|bytes| bytes.get(3).copied())
            .filter(|code| matches!(code, 0x00 | 0xB8))
            .collect();
        assert_eq!(codes.iter().filter(|code| **code == 0).count(), 40);
        // GOPs at 0, 15 and 20 (and 35).
        assert_eq!(codes.iter().filter(|code| **code == 0xB8).count(), 4);
        assert_eq!(codes.get(..2), Some(&[0xB8, 0x00][..]));
        assert_eq!(codes.get(16..18), Some(&[0xB8, 0x00][..]));
        assert_eq!(codes.get(22..24), Some(&[0xB8, 0x00][..]));
    }
}
