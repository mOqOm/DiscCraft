//! Pictures (photos, drawings) whose colours are not sRGB's, and the kinds of picture neither PhotoCraft's
//! reader (as DiscCraft builds it) nor the media reader opens: HEIC and AVIF (M6.797).
//!
//! Both readers give a picture's numbers as they are in the file, and everything after them takes them as sRGB. A photo
//! often says they are something else: iPhones store Display P3, cameras and Photoshop often Adobe RGB (1998), files
//! for print a press's CMYK. Such a picture came out duller than any picture viewer shows it, and a CMYK photo
//! without a profile in other colours as a title's slide than as a menu's background. Here what a PNG, JPEG, TIFF or
//! WebP file says of its colours is looked for in its headers (nothing else is read), and only when they are not sRGB's
//! is the picture decoded by craft-image-codecs and converted to sRGB by craft-cms (relative colorimetric with black
//! point compensation, Photoshop's default). A PNG may also say its colours in numbers, its primaries and its gamma or a
//! video's code points ([`png_colours`], M6.1081), as the browsers take them. A JPEG without a profile whose Exif data names the DCF optional colour
//! space (interoperability index `R03`: a camera set to Adobe RGB that appends no profile, as Canon's) is taken as Adobe
//! RGB, and a CMYK picture without a profile as coated paper's, as PhotoCraft does. Every other picture is read as
//! before. A layered RGB document (a PSD) with such a profile is composited in its own colours, as Photoshop does, and the
//! pictures made of it are converted ([`DocumentColours`]).
//!
//! From: PNG (W3C, third edition, 4.3 and 11.3.2: cHRM, gAMA, iCCP, sRGB, cICP), JPEG (ITU-T T.81 B.1.1 the marker segments, B.2.2 the frame header),
//! ICC.1:2022 annex B (the profile in a JPEG's APP2 segments and TIFF's tag 34675), Adobe's Photoshop File Formats
//! Specification (image resource 1039), TIFF 6.0 sections 2 and 16, the WebP
//! container (RFC 9649 2.7, `ICCP`) and Exif 2.32 (CIPA DC-008: 4.6.3 the Exif and interoperability IFDs, 4.6.5
//! ColorSpace, 4.6.7 the interoperability index). The sizes of pictures also from the GIF89a specification (the logical
//! screen descriptor), Microsoft's documentation of BITMAPINFOHEADER and RFC 9649 (2.5 to 2.7) with RFC 6386 9.1.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, PoisonError};

use craft_cms::builtin::cicp_rgb;
use craft_cms::curve::Curve;
use craft_cms::math::{rgb_to_xyz_matrix, xy_to_xyz};
use craft_cms::{Builtin, ColorSpace, Intent, Profile, Transform, TransformOptions};
use craft_image_codecs::{CodecError, DecodeOptions, Format, Image, Limits};
use photocraft_doc::{ColorMode, Document};

use crate::{Image8, PhotoError};

/// The largest picture file decoded here, in bytes.
const MAX_FILE: u64 = 1 << 30;
/// The largest ICC profile taken (a press's CMYK profile is 0.5 to 3 MB).
const MAX_PROFILE: usize = 32 << 20;
/// The most marker segments, chunks or directory entries looked through for a profile.
const MAX_STEPS: u32 = 4096;

/// A picture file that is read here ([`OwnStill::read`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwnStill {
    /// A PNG, JPEG, TIFF or WebP picture with an ICC profile of other colours than sRGB's.
    Profiled,
    /// A PNG picture of other colours than sRGB's, given in numbers (M6.1081).
    Noted,
    /// A JPEG in the DCF optional colour space, Adobe RGB (1998), without a profile.
    AdobeRgb,
    /// A CMYK picture without a profile.
    Cmyk,
    /// A Photoshop document in RGB with an ICC profile of other colours than sRGB's.
    Layered,
    /// A HEIC picture (HEVC in HEIF).
    Heic,
    /// An AVIF picture (AV1 in HEIF).
    Avif,
}

/// What the headers of a picture file say of its colours.
#[derive(Debug, PartialEq, Eq)]
enum Colours {
    /// An ICC profile.
    Profile(Vec<u8>),
    /// A PNG's numbers, made a profile.
    Noted(Vec<u8>),
    /// A PNG's numbers that say its light is brighter than a profile can tell (HDR: PQ or HLG).
    Bright,
    /// The DCF optional colour space: Adobe RGB (1998).
    AdobeRgb,
    /// Four inks, whose profile is not given.
    Cmyk,
}

/// How the picture file at `path` is read here, by its headers; `None` for every other file (a picture in sRGB, or
/// of which nothing is said, among them).
#[must_use]
pub fn own_still(path: &Path) -> Option<OwnStill> {
    let file = Bytes::open(path)?;
    let head = file.read(0, usize::try_from(file.length.min(4096)).ok()?)?;
    match colours(&file, &head) {
        Some(Colours::AdobeRgb) => Some(OwnStill::AdobeRgb),
        Some(Colours::Cmyk) => Some(OwnStill::Cmyk),
        Some(Colours::Noted(_) | Colours::Bright) => Some(OwnStill::Noted),
        // A profile that cannot be read says nothing.
        Some(Colours::Profile(profile)) => Profile::parse(&profile)
            .is_ok_and(|profile| !profile.same_colors(Builtin::Srgb.profile()))
            .then_some(if head.starts_with(b"8BPS") {
                OwnStill::Layered
            } else {
                OwnStill::Profiled
            }),
        None if head.get(4..8) == Some(b"ftyp") => match craft_image_codecs::detect(&head) {
            Some(Format::Heif) => Some(OwnStill::Heic),
            Some(Format::Avif) => Some(OwnStill::Avif),
            _ => None,
        },
        None => None,
    }
}

impl OwnStill {
    /// The picture at `path` in sRGB, upright, its alpha straight (opaque without one).
    ///
    /// # Errors
    ///
    /// When the file cannot be read or decoded, or is too large.
    pub fn read(self, path: &Path) -> Result<Image8, PhotoError> {
        if self == Self::Layered {
            return crate::load_image(path);
        }
        crate::apart::apart(|| self.read_whole(path))
    }

    /// [`OwnStill::read`] of any but a layered document.
    fn read_whole(self, path: &Path) -> Result<Image8, PhotoError> {
        let error = |message: String| PhotoError::Io {
            path: path.display().to_string(),
            message,
        };
        if matches!(self, Self::Heic | Self::Avif) {
            refuse_many_tiles(path)?;
        }
        let file = File::open(path).map_err(|e| error(e.to_string()))?;
        let bytes =
            craft_image_codecs::read_bounded(file, MAX_FILE).map_err(|e| error(e.to_string()))?;
        let options = DecodeOptions {
            limits: limits(),
            ..DecodeOptions::default()
        };
        let mut image =
            craft_image_codecs::decode_with(&bytes, &options).map_err(|e| error(e.to_string()))?;
        drop(bytes);
        let bright = heif_codes(path).map(|(_, transfer)| transfer);
        let bright = bright.filter(|transfer| matches!(transfer, 16 | 18));
        // M6.1513: where it says how bright it goes.
        let nits = Bytes::open(path).and_then(|file| said_light(&file));
        if self == Self::Noted {
            // (Without a profile, one of bright light is taken as its numbers say.)
            image.icc = Bytes::open(path).and_then(|file| match png_colours(&file) {
                Some(Colours::Noted(profile)) => Some(profile),
                _ => None,
            });
        }
        let (width, height) = image.dimensions();
        // M6.1096: HDR, and colours that no profile says, as those of a film beside it.
        let rgba = match crate::wide_colours::still_as_a_film(&image, bright, nits) {
            Some(rgba) => rgba,
            None => srgb_pixels(Some(self), image).map_err(|e| error(e.to_string()))?,
        };
        Ok(Image8 {
            width,
            height,
            rgba,
        })
    }
}

/// The pixels of `image`, a whole picture or some rows of one whose file is `own` ([`own_still`]), in sRGB: red, green,
/// blue and a straight alpha (opaque without one).
pub(crate) fn srgb_pixels(own: Option<OwnStill>, mut image: Image) -> Result<Vec<u8>, CodecError> {
    let profile = match own {
        // In sRGB, or in colours of which nothing is said.
        None => return image.into_rgba8(&limits()),
        Some(OwnStill::AdobeRgb) => Some(Builtin::AdobeRgbCompat),
        Some(OwnStill::Cmyk) => Some(Builtin::CoatedCmyk),
        Some(
            OwnStill::Profiled
            | OwnStill::Noted
            | OwnStill::Layered
            | OwnStill::Heic
            | OwnStill::Avif,
        ) => None,
    };
    if let Some(profile) = profile {
        image = image.with_icc(Some(profile.profile().to_bytes().to_vec()));
    }
    image
        .to_display_rgba8(Builtin::Srgb.profile(), to_srgb(), &limits())
        // A profile that does not fit the picture (an RGB one in a grey picture): the numbers as they are.
        .or_else(|_| image.try_to_rgba8(&limits()))
}

/// The most large pictures read whole at once.
const MOST_TURNS: usize = 2;
/// How many are being read, and who waits for their end.
static TURNS: (Mutex<usize>, Condvar) = (Mutex::new(0), Condvar::new());

/// The turn of a picture that takes much memory while it is read (M6.1079): no more than two have one, whatever they are
/// read for. A HEIC photo is read whole, and one of 48 megapixels takes 760 megabytes meanwhile: an import opened all of
/// its photos at once.
///
/// It is for threads of their own that read ahead, not for those of a rayon pool. The picture's reader works in such a
/// pool: one of its threads that has a turn may take up the next picture while it waits for a part of its own, and would
/// wait for itself.
#[derive(Debug)]
pub struct Turn(());

impl Turn {
    /// Waits for the turn of the file at `path`, to be read by this crate; `None` for one that needs none: a picture that
    /// is read a part at a time or has fewer than [`crate::LARGE_PICTURE`] pixels (a HEIC or an AVIF picture always has
    /// one), and any other file.
    #[must_use]
    pub fn to_read(path: &Path) -> Option<Self> {
        Self::of(
            path,
            &[Kind::Jpeg, Kind::Png, Kind::Tiff, Kind::Gif, Kind::Document],
        )
    }

    /// [`Self::to_read`] for a file that the media reader opens: it reads every picture whole.
    #[must_use]
    pub fn to_open(path: &Path) -> Option<Self> {
        Self::of(path, &[Kind::Document])
    }

    fn of(path: &Path, without: &[Kind]) -> Option<Self> {
        let header = Header::of(path);
        let (width, height) = header.size?;
        let large = u64::from(width) * u64::from(height) >= crate::LARGE_PICTURE;
        if without.contains(&header.kind) || !large && header.kind != Kind::Heif {
            return None;
        }
        let (turns, ended) = &TURNS;
        let mut taken = turns.lock().unwrap_or_else(PoisonError::into_inner);
        while *taken >= MOST_TURNS {
            taken = ended.wait(taken).unwrap_or_else(PoisonError::into_inner);
        }
        *taken += 1;
        Some(Self(()))
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        let (turns, ended) = &TURNS;
        let mut taken = turns.lock().unwrap_or_else(PoisonError::into_inner);
        *taken = taken.saturating_sub(1);
        ended.notify_one();
    }
}

/// Whether the file at `path` is a picture by its header, of those [`crate::load_image`] reads (PNG, JPEG, GIF, BMP, TIFF,
/// WebP), not a layered document.
#[must_use]
pub fn is_flat_picture(path: &Path) -> bool {
    size_in_header(path).is_some() && Header::of(path).kind != Kind::Document
}

/// The size (width, height) the headers of the picture file at `path` give, read without the picture itself; `None` for
/// a file of another kind than PNG, JPEG, GIF, BMP, TIFF, WebP and Photoshop's, or a damaged header.
pub(crate) fn size_in_header(path: &Path) -> Option<(u32, u32)> {
    let file = Bytes::open(path)?;
    let head = file.read(0, usize::try_from(file.length.min(32)).ok()?)?;
    let long = |at: usize| -> Option<[u8; 4]> { head.get(at..at.checked_add(4)?)?.try_into().ok() };
    let short = |at: usize| -> Option<u32> {
        let bytes = head.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(u32::from(u16::from_le_bytes(bytes)))
    };
    if head.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some((u32::from_be_bytes(long(16)?), u32::from_be_bytes(long(20)?)))
    } else if head.starts_with(b"8BPS") {
        // The height comes first.
        Some((u32::from_be_bytes(long(18)?), u32::from_be_bytes(long(14)?)))
    } else if head.starts_with(b"GIF8") {
        Some((short(6)?, short(8)?))
    } else if head.starts_with(b"BM") {
        // BITMAPINFOHEADER and those after it; the height is negative for a picture from its top down.
        let side = |at| Some(i32::from_le_bytes(long(at)?).unsigned_abs());
        (u32::from_le_bytes(long(14)?) >= 40).then_some((side(18)?, side(22)?))
    } else if head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP") {
        let three = |at: usize| {
            let bytes = head.get(at..at.checked_add(3)?)?;
            let value = bytes
                .iter()
                .rev()
                .fold(0, |sum, byte| sum << 8 | u32::from(*byte));
            value.checked_add(1)
        };
        match head.get(12..16)? {
            b"VP8X" => Some((three(24)?, three(27)?)),
            b"VP8 " => Some((short(26)? & 0x3fff, short(28)? & 0x3fff)),
            b"VP8L" => {
                let bits = u32::from_le_bytes(long(21)?);
                Some(((bits & 0x3fff) + 1, (bits >> 14 & 0x3fff) + 1))
            }
            _ => None,
        }
    } else if head.starts_with(b"II*\0") || head.starts_with(b"MM\0*") {
        let bytes = |at: u64, length: usize| file.read(at, length);
        let tiff = Directories::of(&bytes)?;
        let side = |tag| u32::try_from(tiff.entry(tiff.first, tag)?.number(&tiff)).ok();
        Some((side(256)?, side(257)?))
    } else if head.starts_with(&[0xff, 0xd8, 0xff]) {
        jpeg_size(&file)
    } else {
        None
    }
}

/// The size in a JPEG's first frame header (T.81 B.2.2: the sample precision, the height, the width).
fn jpeg_size(file: &Bytes) -> Option<(u32, u32)> {
    let mut at = 2u64;
    for _ in 0..MAX_STEPS {
        let &[0xff, marker, high, low] = file.read(at, 4)?.as_chunks::<4>().0.first()? else {
            return None;
        };
        at = match marker {
            0xff => at.checked_add(1)?,
            0x01 | 0xd0..=0xd8 => at.checked_add(2)?,
            0xd9 | 0xda => return None,
            0xc0..=0xcf if !matches!(marker, 0xc4 | 0xc8 | 0xcc) => {
                let &[h0, h1, w0, w1] = file
                    .read(at.checked_add(5)?, 4)?
                    .as_chunks::<4>()
                    .0
                    .first()?;
                let side = |bytes| u32::from(u16::from_be_bytes(bytes));
                return Some((side([w0, w1]), side([h0, h1])));
            }
            _ => at
                .checked_add(2)?
                .checked_add(u64::from(u16::from_be_bytes([high, low])))?,
        };
    }
    None
}

/// The size of the largest picture in the HEIF file (HEIC, AVIF) at `path`, as it is stored: the shown one, not its
/// thumbnail or a tile of it. (Which one is shown, and whether it is turned, is known once it is read.)
pub(crate) fn heif_size(path: &Path) -> Option<(u32, u32)> {
    let file = Bytes::open(path)?;
    let mut largest = None;
    heif_properties(&file, |kind, body, _| {
        if kind == b"ispe"
            && let Some(sides) = body.checked_add(4).and_then(|at| file.read(at, 8))
            && let [w0, w1, w2, w3, h0, h1, h2, h3] = *sides.as_slice()
        {
            let size = (
                u32::from_be_bytes([w0, w1, w2, w3]),
                u32::from_be_bytes([h0, h1, h2, h3]),
            );
            let pixels = |(width, height): (u32, u32)| u64::from(width) * u64::from(height);
            if largest.is_none_or(|largest| pixels(size) > pixels(largest)) {
                largest = Some(size);
            }
        }
    })?;
    largest
}

/// The colour primaries and the transfer (ITU-T H.273) the HEIF file (HEIC, AVIF) at `path` gives for a picture without a
/// profile: of bright light (HDR: PQ, 16, or HLG, 18) when one has it, else those of the first. `None` for a file with a
/// profile, or with none of these, or of another kind. M6.1513: an AVIF without a `colr` box, by its AV1 sequence header,
/// when that says it is of bright light (the decoder takes its light by it; one of HLG was taken back as PQ).
fn heif_codes(path: &Path) -> Option<(u16, u16)> {
    let file = Bytes::open(path)?;
    let (mut codes, mut profile, mut sequence) = (None::<(u16, u16)>, false, None);
    let bright = |codes: (u16, u16)| matches!(codes.1, 16 | 18);
    let mut av1 = false;
    heif_properties(&file, |kind, body, next| {
        // AV1 Codec ISOBMFF Binding 1.2.0 2.3.
        if kind == b"av1C" && sequence.is_none() {
            av1 = true;
            let length = usize::try_from(next.saturating_sub(body)).unwrap_or(usize::MAX);
            let config = file.read(body, length.min(crate::av1_header::MOST_BYTES));
            sequence = config
                .as_deref()
                .and_then(crate::av1_header::of_config)
                .filter(|&own| bright(own));
        }
        // ISO/IEC 14496-12 12.1.5: the kind, the primaries, the transfer, the matrix and the range.
        if kind != b"colr" {
            return;
        }
        if let Some(&[b'n', b'c', b'l', b'x', p0, p1, t0, t1]) = file.read(body, 8).as_deref() {
            let own = (u16::from_be_bytes([p0, p1]), u16::from_be_bytes([t0, t1]));
            if codes.is_none_or(|codes| bright(own) && !bright(codes)) {
                codes = Some(own);
            }
        } else {
            profile = true;
        }
    })?;
    if codes.is_none() && sequence.is_none() && av1 {
        // (The sequence header is in the picture's data where the `av1C` box leaves it out.)
        sequence = heif_item_starts(&file)
            .into_iter()
            .find_map(|(at, length)| {
                let head = file.read(at, length.min(crate::av1_header::MOST_BYTES))?;
                crate::av1_header::of_obus(&head)
            })
            .filter(|&own| bright(own));
    }
    codes.or(sequence).filter(|_| !profile)
}

/// Where the data of the items of the HEIF file `file` begin, and how long their first parts are, in the order its
/// item location box lists them (ISO/IEC 14496-12 8.11.3: versions 0 to 2, data in the file only). Empty for another
/// file, or one damaged before them.
fn heif_item_starts(file: &Bytes) -> Vec<(u64, usize)> {
    /// The most items looked at.
    const MOST_ITEMS: usize = 64;
    let Some(table) = heif_item_table(file) else {
        return Vec::new();
    };
    let mut bytes = table.as_slice();
    let mut take = |count: usize| -> Option<u64> {
        let (number, rest) = bytes.split_at_checked(count)?;
        bytes = rest;
        Some(
            number
                .iter()
                .fold(0u64, |value, &byte| (value << 8) | u64::from(byte)),
        )
    };
    let mut starts = Vec::new();
    let mut read = || -> Option<()> {
        let version = take(1)?;
        let _flags = take(3)?;
        let sizes = take(2)?;
        // offset_size, length_size, base_offset_size, then index_size (versions 1 and 2) or reserved: 4 bits each.
        let size = |at: u32| usize::try_from((sizes >> (12 - 4 * at)) & 0xF).unwrap_or(0);
        let (offset, length, base) = (size(0), size(1), size(2));
        let index = if version == 0 { 0 } else { size(3) };
        let wide = if version < 2 { 2 } else { 4 };
        let items = take(wide)?;
        for _ in 0..usize::try_from(items).ok()?.min(MOST_ITEMS) {
            let _id = take(wide)?;
            // (Construction method 0: the data are in the file.)
            let method = if version == 0 { 0 } else { take(2)? & 0xF };
            let _reference = take(2)?;
            let base = take(base)?;
            let extents = take(2)?;
            let mut first = None;
            for _ in 0..extents {
                let _index = take(index)?;
                let (at, long) = (take(offset)?, take(length)?);
                first = first.or(Some((at, long)));
            }
            if let Some((at, long)) = first.filter(|_| method == 0) {
                starts.push((base.checked_add(at)?, usize::try_from(long).ok()?));
            }
        }
        Some(())
    };
    let _ = read();
    starts
}

/// The contents of the item location box (`iloc`) of the HEIF file `file`, after its kind.
fn heif_item_table(file: &Bytes) -> Option<Vec<u8>> {
    let (body, next) = heif_meta_box(file, *b"iloc")?;
    let length = usize::try_from(next.checked_sub(body)?).ok()?;
    file.read(body, length.min(MAX_PROFILE))
}

/// Where the contents of the box `kind` in the `meta` box of the HEIF file `file` begin, and where it ends.
fn heif_meta_box(file: &Bytes, kind: [u8; 4]) -> Option<(u64, u64)> {
    let mut at = 0;
    let mut meta = None;
    for _ in 0..MAX_STEPS {
        let (found, body, next) = file.heif_box(at, file.length)?;
        if found == *b"meta" {
            meta = Some((body, next));
            break;
        }
        at = next;
    }
    let (meta, end) = meta?;
    // (`meta` has a version and flags before its boxes.)
    let mut at = meta.checked_add(4)?;
    for _ in 0..MAX_STEPS {
        let (found, body, next) = file.heif_box(at, end)?;
        if found == kind {
            return Some((body, next));
        }
        at = next;
    }
    None
}

/// M6.1517: the most tiles the grids of a HEIF picture (HEIC, AVIF) may be made of, all together. Its reader decodes
/// each tile on its own and keeps them: one of 255 x 255 tiles of 64 x 48 pixels (200 megapixels, of a file of 130 KB:
/// each tile the same one) took 108 seconds and 6.9 GB, one of 744 tiles of 512 x 512 (195 megapixels) 14 seconds and
/// 2.3 GB, of 4,096 tiles of 64 x 48 4 seconds and 371 MB. A camera's photo is of tiles of 256 or 512 pixels: those of the
/// most pixels read whole ([`crate::reduced`]'s 200 megapixels) are 3,052 at the most.
const MOST_TILES: u64 = 4096;

/// M6.1529: the most boxes looked through for the tiles of a HEIF picture, all together: at its top, in its `meta` boxes
/// and in their item reference boxes. A photo's are a few dozen; 4,100 empty boxes before the tiles' references (their
/// reader looks through all of them) hid a grid of more than [`MOST_TILES`], which was read.
const MOST_HEADER_BOXES: u32 = 16_384;

/// What [`heif_tiles`] finds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tiles {
    /// So many, of every grid.
    Counted(u64),
    /// Its headers are of more than [`MOST_HEADER_BOXES`] boxes.
    Uncounted,
}

/// M6.1517: how many tiles the grids of the HEIF file `file` are made of: the references of its `dimg` item references
/// (ISO/IEC 14496-12 8.11.12, the item reference box: versions 0 and 1; ISO/IEC 23008-12 6.6.2.3, a grid's tiles), of
/// every grid. `None` for another file (not of an `ftyp` box first), or one damaged before its `meta` box. M6.1529: of
/// every item reference box of every `meta` box, after any number of other boxes: an empty item reference box before
/// the one of the grid, or 4,100 empty boxes before it (in the file, in `meta` or in the item reference box), hid the
/// tiles, which the reader read all the same.
fn heif_tiles(file: &Bytes) -> Option<Tiles> {
    if file.heif_box(0, file.length)?.0 != *b"ftyp" {
        return None;
    }
    let mut steps = MOST_HEADER_BOXES;
    let mut tiles = 0u64;
    let Some(top) = heif_boxes(file, (0, file.length), &mut steps) else {
        return Some(Tiles::Uncounted);
    };
    for (_, meta, end) in top.into_iter().filter(|(kind, ..)| kind == b"meta") {
        // (`meta` has a version and flags before its boxes.)
        let Some(inside) = heif_boxes(file, (meta.checked_add(4)?, end), &mut steps) else {
            return Some(Tiles::Uncounted);
        };
        for (_, body, end) in inside.into_iter().filter(|(kind, ..)| kind == b"iref") {
            let Some(version) = file
                .read(body, 1)
                .and_then(|version| version.first().copied())
            else {
                continue;
            };
            // An item's number: 16 bits in version 0, 32 in version 1.
            let wide = if version == 0 { 2 } else { 4 };
            let Some(references) = heif_boxes(file, (body.checked_add(4)?, end), &mut steps) else {
                return Some(Tiles::Uncounted);
            };
            for (_, inside, _) in references.iter().filter(|(kind, ..)| kind == b"dimg") {
                if let Some(&[high, low]) = file
                    .read(inside.checked_add(wide)?, 2)
                    .as_deref()
                    .and_then(|count| count.as_chunks::<2>().0.first())
                {
                    tiles = tiles.saturating_add(u64::from(u16::from_be_bytes([high, low])));
                }
            }
        }
    }
    Some(Tiles::Counted(tiles))
}

/// M6.1529: the boxes of `file` from `at` to `end`, each with its kind, where its contents begin and where it ends, up to
/// one that is damaged (a reader cannot tell where the next would begin); `None` when `steps` (of every walk of the
/// file's) are used up before there.
fn heif_boxes(
    file: &Bytes,
    (mut at, end): (u64, u64),
    steps: &mut u32,
) -> Option<Vec<([u8; 4], u64, u64)>> {
    let mut boxes = Vec::new();
    while at < end {
        *steps = steps.checked_sub(1)?;
        let Some(found) = file.heif_box(at, end) else {
            break;
        };
        at = found.2;
        boxes.push(found);
    }
    Some(boxes)
}

/// M6.1517: refuses the HEIF picture (HEIC, AVIF) at `path` whose grids are made of more than [`MOST_TILES`] tiles,
/// before it is decoded. M6.1529: and one whose headers are of more than [`MOST_HEADER_BOXES`] boxes, which may hide
/// them.
///
/// # Errors
///
/// For such a picture.
pub(crate) fn refuse_many_tiles(path: &Path) -> Result<(), PhotoError> {
    let tiles = Bytes::open(path).and_then(|file| heif_tiles(&file));
    let message = match tiles {
        Some(Tiles::Counted(tiles)) if tiles > MOST_TILES => {
            format!("a picture made of {tiles} tiles is too large (at most {MOST_TILES} tiles)")
        }
        Some(Tiles::Uncounted) => format!(
            "a picture whose headers are of more than {MOST_HEADER_BOXES} boxes is not read (they may hide how large \
             it is)"
        ),
        _ => return Ok(()),
    };
    Err(PhotoError::Io {
        path: path.display().to_string(),
        message,
    })
}

/// M6.1513: the brightest light (cd/m²) a PNG, a HEIC or an AVIF picture says it has: its brightest pixel (MaxCLL) where it
/// says that, no brighter than the display it was made on, that display's otherwise (as a film's, [`crate::brighter_light`]
/// then says whether it counts). A PNG's `cLLI` and `mDCV` (W3C PNG specification, third edition, 11.3.2: in 0.0001
/// cd/m²), a HEIF file's `clli` and `mdcv` properties (ISO/IEC 23008-12; laid out as ITU-T H.265's SEI messages D.2.35
/// and D.2.28: MaxCLL in cd/m², the display's in 0.0001 cd/m²). `None` where it says neither.
fn said_light(file: &Bytes) -> Option<f32> {
    // (No light is near f32's largest.)
    #[allow(clippy::cast_possible_truncation)]
    let nits = |value: f64| (value.is_finite() && value > 0.0).then_some(value as f32);
    let (mut max_cll, mut mastering) = (None, None);
    let display = |bytes: &[u8]| {
        let &[a, b, c, d] = bytes.get(16..20)?.as_chunks::<4>().0.first()?;
        nits(f64::from(u32::from_be_bytes([a, b, c, d])) / 10_000.0)
    };
    let head = file.read(0, 8)?;
    if head.starts_with(b"\x89PNG\r\n\x1a\n") {
        if let Some(&[a, b, c, d, ..]) = png_chunk(file, *b"cLLI").as_deref() {
            max_cll = nits(f64::from(u32::from_be_bytes([a, b, c, d])) / 10_000.0);
        }
        mastering = png_chunk(file, *b"mDCV").as_deref().and_then(display);
    } else {
        heif_properties(file, |kind, body, _| match kind {
            b"clli" if max_cll.is_none() => {
                if let Some(&[a, b, ..]) = file.read(body, 4).as_deref() {
                    max_cll = nits(f64::from(u16::from_be_bytes([a, b])));
                }
            }
            b"mdcv" if mastering.is_none() => {
                mastering = file.read(body, 24).as_deref().and_then(display);
            }
            _ => {}
        })?;
    }
    let said = filmcraft_color::HdrMetadata {
        max_cll,
        mastering_max_nits: mastering,
        ..filmcraft_color::HdrMetadata::default()
    };
    said.peak_nits()
}

/// M6.1513: whether the picture at `path` is one of PQ that says it is brighter than is taken for one that says nothing
/// ([`said_light`]): what was made of it had its brightest parts white.
#[must_use]
pub fn is_bright_still(path: &Path) -> bool {
    let Some(file) = Bytes::open(path) else {
        return false;
    };
    let pq = match own_still(path) {
        Some(OwnStill::Noted) => {
            png_chunk(&file, *b"cICP").is_some_and(|codes| codes.get(1) == Some(&16))
        }
        Some(OwnStill::Heic | OwnStill::Avif) => {
            heif_codes(path).is_some_and(|(_, transfer)| transfer == 16)
        }
        _ => false,
    };
    let pq_colours = filmcraft_color::ColorInfo {
        transfer: filmcraft_color::Transfer::Pq,
        ..filmcraft_color::ColorInfo::SRGB_FULL
    };
    pq && crate::brighter_light(pq_colours, said_light(&file)).is_some()
}

/// Whether the file at `path` is a HEIC or an AVIF picture without a profile whose numbers are said to be of another light
/// than sRGB's (M6.1096: BT.709's curve was taken back, which made it brighter than a film of the same numbers, and HDR
/// was cut off at its reference white).
#[must_use]
pub fn is_heif_of_other_light(path: &Path) -> bool {
    // (2: not said.)
    heif_codes(path).is_some_and(|(_, transfer)| !matches!(transfer, 2 | 13))
}

/// Calls `each` with every property of the pictures in the HEIF file `file`: its kind, where its contents begin and where
/// they end. `None` for another file, or one damaged before them.
fn heif_properties(file: &Bytes, mut each: impl FnMut(&[u8; 4], u64, u64)) -> Option<()> {
    /// The most boxes looked through in one.
    const MOST_BOXES: u32 = 1024;
    // The contents of the first box `kind` between two places of the file.
    let find = |(mut at, end): (u64, u64), kind: &[u8; 4]| {
        for _ in 0..MOST_BOXES {
            let (found, body, next) = file.heif_box(at, end)?;
            if found == *kind {
                return Some((body, next));
            }
            at = next;
        }
        None
    };
    if find((0, file.length), b"ftyp")?.0 != 8 {
        return None;
    }
    // (`meta` has a version and flags before its boxes.)
    let (meta, end) = find((0, file.length), b"meta")?;
    let properties = find((meta.checked_add(4)?, end), b"iprp")?;
    let (mut at, end) = find(properties, b"ipco")?;
    for _ in 0..MOST_BOXES {
        let Some((kind, body, next)) = file.heif_box(at, end) else {
            break;
        };
        each(&kind, body, next);
        at = next;
    }
    Some(())
}

/// Whether the file at `path` is a PNG whose Exif data turn or mirror it (M6.1049: a title's still turned it, a menu did
/// not).
#[must_use]
pub fn is_turned_png(path: &Path) -> bool {
    let header = Header::of(path);
    header.kind == Kind::Png && header.orientation != 1
}

/// The kind of a picture file, as far as [`crate::reduced`] asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Jpeg,
    Png,
    Tiff,
    Gif,
    Webp,
    /// HEIC or AVIF.
    Heif,
    /// A Photoshop document.
    Document,
    Other,
}

/// What the headers of a picture file say of the picture (M6.1045).
pub(crate) struct Header {
    pub(crate) kind: Kind,
    /// Its size as it is stored.
    pub(crate) size: Option<(u32, u32)>,
    /// Exif's orientation of a JPEG or a PNG, or a TIFF's, 1 to 8 (1: as it is stored).
    pub(crate) orientation: u16,
    colours: Option<Colours>,
}

impl Header {
    /// That of the file at `path`; nothing is known of one that cannot be read.
    pub(crate) fn of(path: &Path) -> Self {
        let file = Bytes::open(path);
        let head = file
            .as_ref()
            .and_then(|file| file.read(0, usize::try_from(file.length.min(4096)).ok()?))
            .unwrap_or_default();
        let kind = if head.starts_with(&[0xff, 0xd8, 0xff]) {
            Kind::Jpeg
        } else if head.starts_with(b"\x89PNG\r\n\x1a\n") {
            Kind::Png
        } else if head.starts_with(b"II*\0") || head.starts_with(b"MM\0*") {
            Kind::Tiff
        } else if head.starts_with(b"8BPS") {
            Kind::Document
        } else if head.starts_with(b"GIF8") {
            Kind::Gif
        } else if head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP") {
            Kind::Webp
        } else if head.get(4..8) == Some(b"ftyp")
            && matches!(
                craft_image_codecs::detect(&head),
                Some(Format::Heif | Format::Avif)
            )
        {
            Kind::Heif
        } else {
            Kind::Other
        };
        let turned = file.as_ref().and_then(|file| match kind {
            Kind::Jpeg => orientation(&jpeg_exif(file)?),
            Kind::Png => orientation(&png_chunk(file, *b"eXIf")?),
            Kind::Tiff => orientation_in(&|at, length| file.read(at, length)),
            Kind::Gif | Kind::Webp | Kind::Heif | Kind::Document | Kind::Other => None,
        });
        let size = if kind == Kind::Heif {
            heif_size(path)
        } else {
            size_in_header(path)
        };
        Self {
            kind,
            size,
            orientation: turned.unwrap_or(1),
            colours: file.as_ref().and_then(|file| colours(file, &head)),
        }
    }

    /// `size`, as it is stored, upright.
    pub(crate) fn upright(&self, (width, height): (u32, u32)) -> (u32, u32) {
        if self.orientation >= 5 {
            (height, width)
        } else {
            (width, height)
        }
    }

    /// `image`, whose numbers are the file's, in sRGB; `None` when they are of four inks, or its profile is not of red,
    /// green and blue.
    pub(crate) fn in_srgb(&self, image: Image8) -> Option<Image8> {
        let own;
        let profile = match &self.colours {
            None => return Some(image),
            Some(Colours::Cmyk | Colours::Bright) => return None,
            Some(Colours::AdobeRgb) => Builtin::AdobeRgbCompat.profile(),
            Some(Colours::Profile(bytes) | Colours::Noted(bytes)) => match Profile::parse(bytes) {
                Ok(profile) => {
                    own = profile;
                    &own
                }
                // A profile that cannot be read says nothing.
                Err(_) => return Some(image),
            },
        };
        let srgb = Builtin::Srgb.profile();
        if profile.same_colors(srgb) {
            return Some(image);
        }
        if profile.color_space != ColorSpace::Rgb {
            return None;
        }
        let transform = Transform::with_options(profile, srgb, to_srgb()).ok()?;
        let mut rgba = vec![0; image.rgba.len()];
        transform
            .convert_u8(&image.rgba, 4, &mut rgba, 4, true)
            .ok()?;
        Some(Image8 { rgba, ..image })
    }
}

/// Exif's orientation (CIPA DC-008 4.6.4 A: tag 274), 1 to 8, in Exif data (a TIFF structure).
pub(crate) fn orientation(exif: &[u8]) -> Option<u16> {
    orientation_in(&|at, length| {
        let at = usize::try_from(at).ok()?;
        exif.get(at..at.checked_add(length)?).map(<[u8]>::to_vec)
    })
}

/// [`orientation`] in the TIFF structure whose `bytes` are read here and there.
fn orientation_in(bytes: &dyn Fn(u64, usize) -> Option<Vec<u8>>) -> Option<u16> {
    let tiff = Directories::of(bytes)?;
    u16::try_from(tiff.entry(tiff.first, 274)?.number(&tiff))
        .ok()
        .filter(|orientation| (1..=8).contains(orientation))
}

/// How colours are converted to sRGB: relative colorimetric with black point compensation.
fn to_srgb() -> TransformOptions {
    TransformOptions {
        intent: Intent::RelativeColorimetric,
        bpc: true,
        ..TransformOptions::default()
    }
}

/// The colours of an RGB document (M6.797): how a picture of it, made in the document's own colours, becomes sRGB.
pub(crate) struct DocumentColours(Option<Arc<Transform>>);

impl DocumentColours {
    /// Those of `doc`: nothing to convert for a document without a profile, with sRGB's, or of another mode than RGB
    /// (PhotoCraft's compositor gives a CMYK or Lab document in sRGB).
    pub(crate) fn of(doc: &Document) -> Self {
        /// The transforms of the last few profiles asked for: a menu's pictures are made again and again.
        static KNOWN: Mutex<Vec<(Arc<Vec<u8>>, Option<Arc<Transform>>)>> = Mutex::new(Vec::new());
        const MOST_KNOWN: usize = 8;
        let Some(profile) = doc
            .icc_profile
            .as_ref()
            .filter(|profile| doc.mode == ColorMode::Rgb && profile.len() <= MAX_PROFILE)
        else {
            return Self(None);
        };
        let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, transform)) = known.iter().find(|(bytes, _)| bytes == profile) {
            return Self(transform.clone());
        }
        let srgb = Builtin::Srgb.profile();
        let transform = Profile::parse(profile)
            .ok()
            .filter(|profile| profile.color_space == ColorSpace::Rgb && !profile.same_colors(srgb))
            .and_then(|profile| Transform::with_options(&profile, srgb, to_srgb()).ok())
            .map(Arc::new);
        if known.len() >= MOST_KNOWN {
            known.remove(0);
        }
        known.push((profile.clone(), transform.clone()));
        Self(transform)
    }

    /// `image`, a picture of the document, in sRGB.
    pub(crate) fn shown(&self, mut image: Image8) -> Image8 {
        if let Some(transform) = &self.0 {
            let mut rgba = vec![0; image.rgba.len()];
            if transform
                .convert_u8(&image.rgba, 4, &mut rgba, 4, true)
                .is_ok()
            {
                image.rgba = rgba;
            }
        }
        image
    }
}

/// M6.1507: the colours of an RGB document the other way ([`DocumentColours`]): how sRGB becomes the document's own
/// colours, so that what DiscCraft writes into it (a text's colour and its pixels) looks as it does in DiscCraft, there and
/// read back. Nothing to convert where [`DocumentColours`] has nothing.
pub(crate) struct IntoDocument(Option<Transform>);

impl IntoDocument {
    /// Those of `doc`.
    pub(crate) fn of(doc: &Document) -> Self {
        let Some(profile) = doc
            .icc_profile
            .as_ref()
            .filter(|profile| doc.mode == ColorMode::Rgb && profile.len() <= MAX_PROFILE)
        else {
            return Self(None);
        };
        let srgb = Builtin::Srgb.profile();
        Self(
            Profile::parse(profile)
                .ok()
                .filter(|profile| {
                    profile.color_space == ColorSpace::Rgb && !profile.same_colors(srgb)
                })
                .and_then(|profile| Transform::with_options(srgb, &profile, to_srgb()).ok()),
        )
    }

    /// Whether colours change.
    pub(crate) fn converts(&self) -> bool {
        self.0.is_some()
    }

    /// `rgba` (straight-alpha RGBA, sRGB) in the document's colours, its alpha as it is.
    pub(crate) fn pixels(&self, rgba: &mut [u8]) {
        if let Some(transform) = &self.0 {
            let mut out = vec![0; rgba.len()];
            if transform.convert_u8(rgba, 4, &mut out, 4, true).is_ok() {
                rgba.copy_from_slice(&out);
            }
        }
    }

    /// An sRGB colour in the document's colours.
    pub(crate) fn colour(&self, [r, g, b]: [u8; 3]) -> [u8; 3] {
        let mut pixel = [r, g, b, u8::MAX];
        self.pixels(&mut pixel);
        let [r, g, b, _] = pixel;
        [r, g, b]
    }
}

/// The sizes of picture taken: 65,500 pixels a side, 200 megapixels, 2 GB decoded.
pub(crate) fn limits() -> Limits {
    Limits::new(65_500, 65_500, 200_000_000, 2 << 30)
}

/// A file's bytes, read here and there.
struct Bytes {
    file: std::cell::RefCell<File>,
    length: u64,
}

impl Bytes {
    fn open(path: &Path) -> Option<Self> {
        let file = File::open(path).ok()?;
        let metadata = file.metadata().ok()?;
        metadata.is_file().then(|| Self {
            file: std::cell::RefCell::new(file),
            length: metadata.len(),
        })
    }

    /// `length` bytes at `at`, when the file has them all.
    fn read(&self, at: u64, length: usize) -> Option<Vec<u8>> {
        if at.checked_add(u64::try_from(length).ok()?)? > self.length {
            return None;
        }
        let mut file = self.file.try_borrow_mut().ok()?;
        file.seek(SeekFrom::Start(at)).ok()?;
        let mut bytes = vec![0; length];
        file.read_exact(&mut bytes).ok()?;
        Some(bytes)
    }

    /// The box at `at` of an ISO base media file, in a box or a file that ends at `end`: its kind, where its contents
    /// begin and where it ends.
    fn heif_box(&self, at: u64, end: u64) -> Option<([u8; 4], u64, u64)> {
        let &[a, b, c, d, k0, k1, k2, k3] = self.read(at, 8)?.as_chunks::<8>().0.first()?;
        let (body, length) = match u32::from_be_bytes([a, b, c, d]) {
            // To the end; a length of eight bytes after the kind.
            0 => (at.checked_add(8)?, end.checked_sub(at)?),
            1 => {
                let long = self.read(at.checked_add(8)?, 8)?;
                let long = u64::from_be_bytes(long.try_into().ok()?);
                (at.checked_add(16)?, long)
            }
            length => (at.checked_add(8)?, u64::from(length)),
        };
        let next = at.checked_add(length)?;
        (body <= next && next <= end).then_some(([k0, k1, k2, k3], body, next))
    }
}

/// What the headers of the PNG, JPEG, TIFF, WebP or Photoshop file beginning with `head` say of its colours; `None` when nothing,
/// or for another file.
fn colours(file: &Bytes, head: &[u8]) -> Option<Colours> {
    if head.starts_with(&[0xff, 0xd8, 0xff]) {
        jpeg_colours(file)
    } else if head.starts_with(b"\x89PNG\r\n\x1a\n") {
        png_colours(file)
    } else if head.starts_with(b"II*\0") || head.starts_with(b"MM\0*") {
        let bytes = |at: u64, length: usize| file.read(at, length);
        let tiff = Directories::of(&bytes)?;
        let cmyk = || {
            // PhotometricInterpretation 5: separated, the inks of CMYK unless InkSet says otherwise.
            let photometric = tiff.entry(tiff.first, 262)?.number(&tiff);
            (photometric == 5).then_some(Colours::Cmyk)
        };
        tiff.profile().map(Colours::Profile).or_else(cmyk)
    } else if head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP") {
        webp_profile(file).map(Colours::Profile)
    } else if head.starts_with(b"8BPS") {
        document_profile(file).map(Colours::Profile)
    } else {
        None
    }
}

/// A JPEG's profile, put together from its numbered APP2 segments (ICC.1 B.4), or the colours its Exif data or its
/// number of components names.
fn jpeg_colours(file: &Bytes) -> Option<Colours> {
    const PROFILE: &[u8] = b"ICC_PROFILE\0";
    const EXIF: &[u8] = b"Exif\0\0";
    let mut parts: Vec<(u8, Vec<u8>)> = Vec::new();
    let mut size = 0usize;
    let mut adobe_rgb = false;
    let mut cmyk = false;
    let mut at = 2u64;
    for _ in 0..MAX_STEPS {
        let Some(&[0xff, marker, high, low]) = file.read(at, 4).as_deref() else {
            break;
        };
        match marker {
            // A fill byte before the marker.
            0xff => {
                at = at.checked_add(1)?;
                continue;
            }
            // Markers without a segment.
            0x01 | 0xd0..=0xd8 => {
                at = at.checked_add(2)?;
                continue;
            }
            // The pictures' data, or the end.
            0xd9 | 0xda => break,
            _ => {}
        }
        let length = u16::from_be_bytes([high, low]);
        let Some(length) = length.checked_sub(2) else {
            break;
        };
        let body = at.checked_add(4)?;
        // A frame header (SOF: not the tables of 0xC4, 0xC8 and 0xCC): its sixth byte the number of components.
        if matches!(marker, 0xc0..=0xcf) && !matches!(marker, 0xc4 | 0xc8 | 0xcc) {
            cmyk = file.read(body.checked_add(5)?, 1).as_deref() == Some(&[4]);
        }
        if marker == 0xe1 || marker == 0xe2 {
            let Some(data) = file.read(body, usize::from(length)) else {
                break;
            };
            if marker == 0xe1
                && let Some(exif) = data.strip_prefix(EXIF)
            {
                adobe_rgb |= is_adobe_rgb(exif);
            } else if marker == 0xe2
                && let Some([number, _of, part @ ..]) = data.strip_prefix(PROFILE)
            {
                size = size.saturating_add(part.len());
                if size > MAX_PROFILE {
                    return None;
                }
                parts.push((*number, part.to_vec()));
            }
        }
        at = body.checked_add(u64::from(length))?;
    }
    if parts.is_empty() {
        return match (cmyk, adobe_rgb) {
            (true, _) => Some(Colours::Cmyk),
            (false, true) => Some(Colours::AdobeRgb),
            (false, false) => None,
        };
    }
    parts.sort_by_key(|(number, _)| *number);
    let profile = parts.into_iter().flat_map(|(_, part)| part).collect();
    Some(Colours::Profile(profile))
}

/// A JPEG's Exif data, in its first APP1 segment that has any (CIPA DC-008 4.7.2).
fn jpeg_exif(file: &Bytes) -> Option<Vec<u8>> {
    let mut at = 2u64;
    for _ in 0..MAX_STEPS {
        let &[0xff, marker, high, low] = file.read(at, 4)?.as_chunks::<4>().0.first()? else {
            return None;
        };
        let length = u16::from_be_bytes([high, low]);
        at = match marker {
            0xff => at.checked_add(1)?,
            0x01 | 0xd0..=0xd8 => at.checked_add(2)?,
            0xd9 | 0xda => return None,
            _ => {
                if marker == 0xe1
                    && let data =
                        file.read(at.checked_add(4)?, usize::from(length.checked_sub(2)?))?
                    && let Some(exif) = data.strip_prefix(b"Exif\0\0")
                {
                    return Some(exif.to_vec());
                }
                at.checked_add(2)?.checked_add(u64::from(length))?
            }
        };
    }
    None
}

/// Whether Exif data (a TIFF structure) names the DCF optional colour space, Adobe RGB: an uncalibrated ColorSpace and
/// the interoperability index `R03`.
fn is_adobe_rgb(exif: &[u8]) -> bool {
    let bytes = |at: u64, length: usize| {
        let at = usize::try_from(at).ok()?;
        exif.get(at..at.checked_add(length)?).map(<[u8]>::to_vec)
    };
    (|| {
        let tiff = Directories::of(&bytes)?;
        let exif = tiff.entry(tiff.first, 0x8769)?.number(&tiff);
        let interoperability = tiff.entry(exif, 0xa005)?.number(&tiff);
        let uncalibrated = tiff.entry(exif, 0xa001)?.number(&tiff) == 0xffff;
        let index = tiff.entry(interoperability, 0x0001)?.value;
        Some(uncalibrated && &index == b"R03\0")
    })()
    .unwrap_or(false)
}

/// The directories (IFDs) of a TIFF file or of Exif data (TIFF 6.0 section 2).
struct Directories<'a> {
    bytes: &'a dyn Fn(u64, usize) -> Option<Vec<u8>>,
    little: bool,
    /// Where the first directory is.
    first: u64,
}

/// One entry of a TIFF directory.
struct Entry {
    kind: u16,
    count: u32,
    /// The value, or where it is when it takes more than four bytes.
    value: [u8; 4],
}

impl<'a> Directories<'a> {
    fn of(bytes: &'a dyn Fn(u64, usize) -> Option<Vec<u8>>) -> Option<Self> {
        let head = bytes(0, 8)?;
        let little = match head.get(..4)? {
            b"II*\0" => true,
            b"MM\0*" => false,
            _ => return None,
        };
        let mut tiff = Self {
            bytes,
            little,
            first: 0,
        };
        tiff.first = u64::from(tiff.u32(head.get(4..8)?.try_into().ok()?));
        Some(tiff)
    }

    fn u16(&self, bytes: [u8; 2]) -> u16 {
        if self.little {
            u16::from_le_bytes(bytes)
        } else {
            u16::from_be_bytes(bytes)
        }
    }

    fn u32(&self, bytes: [u8; 4]) -> u32 {
        if self.little {
            u32::from_le_bytes(bytes)
        } else {
            u32::from_be_bytes(bytes)
        }
    }

    /// The entry `tag` of the directory at `directory`.
    fn entry(&self, directory: u64, tag: u16) -> Option<Entry> {
        let count = self.u16((self.bytes)(directory, 2)?.try_into().ok()?);
        let count = usize::from(count).min(usize::try_from(MAX_STEPS).ok()?);
        let entries = (self.bytes)(directory.checked_add(2)?, count.checked_mul(12)?)?;
        entries.as_chunks::<12>().0.iter().find_map(|entry| {
            let &[t0, t1, k0, k1, c0, c1, c2, c3, v0, v1, v2, v3] = entry;
            (self.u16([t0, t1]) == tag).then(|| Entry {
                kind: self.u16([k0, k1]),
                count: self.u32([c0, c1, c2, c3]),
                value: [v0, v1, v2, v3],
            })
        })
    }

    /// The ICC profile of a TIFF file's first picture (ICC.1 B.3: bytes, tag 34675).
    fn profile(&self) -> Option<Vec<u8>> {
        let entry = self.entry(self.first, 34_675)?;
        let length = usize::try_from(entry.count).ok()?;
        if !matches!(entry.kind, 1 | 7) || length <= 4 || length > MAX_PROFILE {
            return None;
        }
        (self.bytes)(u64::from(self.u32(entry.value)), length)
    }
}

impl Entry {
    /// The first number of the entry: a SHORT stands at the start of the value's four bytes, anything else here is a
    /// LONG.
    fn number(&self, tiff: &Directories<'_>) -> u64 {
        let [a, b, ..] = self.value;
        if self.kind == 3 {
            u64::from(tiff.u16([a, b]))
        } else {
            u64::from(tiff.u32(self.value))
        }
    }
}

/// What a PNG says of its colours, by the order in which its chunks count (PNG 4.3): a video's code points (`cICP`), a
/// profile, sRGB (`sRGB`), its gamma with its primaries (`gAMA`, `cHRM`). Without primaries they are sRGB's; primaries
/// without a gamma say nothing.
///
/// The browsers take them all, Photoshop the profile alone. Not taken as they are: what differs from sRGB only in the curve
/// of a video (BT.709, as ffmpeg notes in every frame it takes from one) or in 2.2 for sRGB's own, which the PNG
/// specification writes beside `sRGB`. The disc's video has such a curve, so that a frame taken from a film has the
/// film's colours beside it.
fn png_colours(file: &Bytes) -> Option<Colours> {
    /// sRGB's white, red, green and blue, as `cHRM` has them.
    const SRGB: [u32; 8] = [
        31_270, 32_900, 64_000, 33_000, 30_000, 60_000, 15_000, 6_000,
    ];
    const GAMMA: u32 = 45_455;
    // Grey: the profiles made here are of red, green and blue.
    if let Some(&[0 | 4]) = file.read(25, 1).as_deref() {
        return png_profile(file).map(Colours::Profile);
    }
    if let Some(&[primaries, transfer, 0, 1]) = png_chunk(file, *b"cICP").as_deref() {
        // BT.709 and SD video's, BT.2020, Display P3.
        let primaries = match primaries {
            1 | 2 | 5 | 6 | 7 => Some(1),
            9 | 12 => Some(u16::from(primaries)),
            _ => None,
        };
        match (primaries, transfer) {
            (Some(1), 1 | 2 | 4 | 6 | 13 | 14 | 15) => return None,
            (Some(_), 16 | 18) => return Some(Colours::Bright),
            (Some(primaries), 1 | 2 | 4 | 5 | 6 | 8 | 13 | 14 | 15) => {
                let transfer = if matches!(transfer, 5 | 8) {
                    u16::from(transfer)
                } else {
                    13
                };
                let profile = cicp_rgb(primaries, transfer, false)?;
                return Some(Colours::Noted(profile.to_bytes().to_vec()));
            }
            // None that is known: the next chunk counts.
            _ => {}
        }
    }
    if let Some(profile) = png_profile(file) {
        return Some(Colours::Profile(profile));
    }
    if png_chunk(file, *b"sRGB").is_some() {
        return None;
    }
    let gamma = u32::from_be_bytes(png_chunk(file, *b"gAMA")?.try_into().ok()?);
    let noted: Option<[u8; 32]> = png_chunk(file, *b"cHRM").and_then(|data| data.try_into().ok());
    let primaries = noted.map_or(SRGB, |noted| {
        let mut values = SRGB;
        for (value, bytes) in values.iter_mut().zip(noted.as_chunks::<4>().0) {
            *value = u32::from_be_bytes(*bytes);
        }
        values
    });
    let own = |value: u32, of: u32, within: u32| value.abs_diff(of) <= within;
    let same = primaries
        .iter()
        .zip(SRGB)
        .all(|(value, of)| own(*value, of, 500));
    // (A gamma of less than a tenth, or more than ten, is none.)
    if same && own(gamma, GAMMA, 1_500) || !(10_000..=1_000_000).contains(&gamma) {
        return None;
    }
    let part = |value: u32| f64::from(value) / 100_000.0;
    let [white, red, green, blue] = *primaries.as_chunks::<2>().0.as_array::<4>()?;
    let [white, red, green, blue] = [white, red, green, blue].map(|xy| xy.map(part));
    if white[1] <= 0.0 {
        return None;
    }
    let white = xy_to_xyz(white);
    let matrix = rgb_to_xyz_matrix(red, green, blue, white)?;
    let curve = Curve::gamma(1.0 / part(gamma)).ok()?;
    let curves = [curve.clone(), curve.clone(), curve];
    let profile = Profile::from_source_matrix(white, matrix, curves).ok()?;
    Some(Colours::Noted(profile.to_bytes().to_vec()))
}

/// A PNG's profile: its `iCCP` chunk, before the picture's data (a name, a compression method, the profile deflated).
fn png_profile(file: &Bytes) -> Option<Vec<u8>> {
    let data = png_chunk(file, *b"iCCP")?;
    let name = data.iter().take(80).position(|&byte| byte == 0)?;
    let deflated = data.get(name.checked_add(2)?..)?;
    miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(deflated, MAX_PROFILE).ok()
}

/// The data of a PNG's chunk `kind` before the picture's data.
fn png_chunk(file: &Bytes, kind: [u8; 4]) -> Option<Vec<u8>> {
    let mut at = 8u64;
    for _ in 0..MAX_STEPS {
        let &[a, b, c, d, k0, k1, k2, k3] = file.read(at, 8)?.as_chunks::<8>().0.first()?;
        let length = u32::from_be_bytes([a, b, c, d]);
        let body = at.checked_add(8)?;
        let found = [k0, k1, k2, k3];
        if found == kind {
            let length = usize::try_from(length).ok().filter(|&l| l <= MAX_PROFILE)?;
            return file.read(body, length);
        }
        if matches!(&found, b"IDAT" | b"IEND") {
            return None;
        }
        // The data and its check sum.
        at = body.checked_add(u64::from(length))?.checked_add(4)?;
    }
    None
}

/// A WebP file's profile: its `ICCP` chunk, before the picture's data.
fn webp_profile(file: &Bytes) -> Option<Vec<u8>> {
    let mut at = 12u64;
    for _ in 0..MAX_STEPS {
        let &[k0, k1, k2, k3, a, b, c, d] = file.read(at, 8)?.as_chunks::<8>().0.first()?;
        let length = u32::from_le_bytes([a, b, c, d]);
        let body = at.checked_add(8)?;
        match &[k0, k1, k2, k3] {
            b"ICCP" => {
                let length = usize::try_from(length).ok().filter(|&l| l <= MAX_PROFILE)?;
                return file.read(body, length);
            }
            b"VP8 " | b"VP8L" | b"ANIM" | b"ANMF" => return None,
            _ => {}
        }
        // A chunk of odd length has a byte of padding.
        at = body
            .checked_add(u64::from(length))?
            .checked_add(u64::from(length % 2))?;
    }
    None
}

/// The profile of an RGB Photoshop document: image resource 1039.
fn document_profile(file: &Bytes) -> Option<Vec<u8>> {
    // The colour mode, the header's last field: 3 is RGB.
    if file.read(24, 2)? != [0, 3] {
        return None;
    }
    document_resource(file, 1039)
}

/// M6.1282: the shape of the pixels of the picture file `path` (the width of one over its height, as small numbers)
/// when the file says they are not square: a PNG's `pHYs` chunk (W3C PNG third edition 11.3.5.3: how many pixels a unit
/// holds across and down, so a pixel is as wide as one over the first and as high as one over the second), a Photoshop
/// document's image resource 1064 (Adobe Photoshop File Formats Specification: a version of four bytes, then the width
/// of a pixel over its height as a double). `None` when it says nothing, or square pixels, or a shape no picture has
/// (wider or higher than four of the other). Encore CS6 takes a still's pixels so: a 720 x 480 PNG that says 10:11
/// fills a 4:3 DVD's frame, one that says nothing or 1:1 is a picture of 3:2 in it.
#[must_use]
pub fn pixel_aspect(path: &Path) -> Option<(u32, u32)> {
    stated_pixel_aspect(path).filter(|(num, den)| num != den)
}

/// M6.1285: [`pixel_aspect`], square pixels too: `Some((1, 1))` for a file that says its pixels are square (Photoshop
/// writes resource 1064 in every document, 1.0 for square pixels), `None` for one that says nothing (as a PSD that
/// another editor writes; M6.1296: DiscCraft states it in the PSDs it writes for a menu, [`crate::state_pixel_aspect`],
/// and PhotoCraft keeps it).
#[must_use]
pub fn stated_pixel_aspect(path: &Path) -> Option<(u32, u32)> {
    let file = Bytes::open(path)?;
    let head = file.read(0, 8)?;
    let (num, den) = if head == *b"\x89PNG\r\n\x1a\n" {
        let &[x0, x1, x2, x3, y0, y1, y2, y3, _unit] =
            png_chunk(&file, *b"pHYs")?.as_array::<9>()?;
        let across = u64::from(u32::from_be_bytes([x0, x1, x2, x3]));
        let down = u64::from(u32::from_be_bytes([y0, y1, y2, y3]));
        (down, across)
    } else if head.starts_with(b"8BPS") {
        let data = document_resource(&file, 1064)?;
        let &[_, _, _, _, a, b, c, d, e, f, g, h] = data.as_array::<12>()?;
        nearest_ratio(f64::from_be_bytes([a, b, c, d, e, f, g, h]))?
    } else {
        return None;
    };
    let shape = reduced(num, den)?;
    let (num, den) = (u64::from(shape.0), u64::from(shape.1));
    (num <= den.saturating_mul(4) && den <= num.saturating_mul(4)).then_some(shape)
}

/// `num` over `den` with no common factor, when both are more than 0 and fit 32 bits so.
fn reduced(num: u64, den: u64) -> Option<(u32, u32)> {
    if num == 0 || den == 0 {
        return None;
    }
    let (mut a, mut b) = (num, den);
    while b != 0 {
        (a, b) = (b, a % b);
    }
    Some((u32::try_from(num / a).ok()?, u32::try_from(den / a).ok()?))
}

/// The ratio of two whole numbers below 1000 nearest to `value` (a Photoshop document's 0.9090909 is 10:11).
fn nearest_ratio(value: f64) -> Option<(u64, u64)> {
    if !value.is_finite() || value <= 0.0 {
        return None;
    }
    let mut best: Option<(f64, u64, u64)> = None;
    for den in 1..1000u64 {
        // `as` on a value below 1000 times the shape, which is at most four.
        let num = (value * den as f64).round();
        if !(1.0..1000.0).contains(&num) {
            continue;
        }
        let off = (num / den as f64 - value).abs();
        if best.is_none_or(|(least, _, _)| off < least - 1e-12) {
            best = Some((off, num as u64, den));
        }
    }
    best.map(|(_, num, den)| (num, den))
}

/// The data of a Photoshop document's image resource `id`, in the section after the header and the colour mode data.
fn document_resource(file: &Bytes, id: u16) -> Option<Vec<u8>> {
    let number = |at: u64| -> Option<u64> {
        let bytes: [u8; 4] = file.read(at, 4)?.try_into().ok()?;
        Some(u64::from(u32::from_be_bytes(bytes)))
    };
    let section = number(26)?.checked_add(30)?;
    let end = number(section)?.checked_add(section)?.checked_add(4)?;
    let mut at = section.checked_add(4)?;
    for _ in 0..MAX_STEPS {
        if at >= end {
            return None;
        }
        // `8BIM`, the resource's number, its name (a length byte and that many, an even number in all), its size.
        let &[b'8', b'B', b'I', b'M', high, low, name] = file.read(at, 7)?.as_array::<7>()? else {
            return None;
        };
        let name = (u64::from(name) + 2) & !1;
        let size_at = at.checked_add(6)?.checked_add(name)?;
        let size = number(size_at)?;
        let data = size_at.checked_add(4)?;
        if u16::from_be_bytes([high, low]) == id {
            let size = usize::try_from(size).ok().filter(|&l| l <= MAX_PROFILE)?;
            return file.read(data, size);
        }
        at = data.checked_add(size)?.checked_add(size % 2)?;
    }
    None
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::{MOST_TURNS, Turn, heif_size, size_in_header};

    /// M6.1282: a PNG's `pHYs` (pixels a unit holds across, then down) and a Photoshop document's resource 1064 tell
    /// the shape of their pixels; nothing, square pixels and shapes no picture has are none.
    #[test]
    fn a_file_tells_the_shape_of_its_pixels() {
        let dir = disccraft_test_support::TempDir::new("photo-pixel-aspect").unwrap();
        let png = |name: &str, phys: Option<(u32, u32)>| {
            let chunk = |kind: &[u8], data: &[u8]| {
                let mut bytes = u32::try_from(data.len()).unwrap().to_be_bytes().to_vec();
                bytes.extend_from_slice(kind);
                bytes.extend_from_slice(data);
                bytes.extend_from_slice(&[0; 4]);
                bytes
            };
            let mut file = b"\x89PNG\r\n\x1a\n".to_vec();
            let mut header = 720u32.to_be_bytes().to_vec();
            header.extend_from_slice(&480u32.to_be_bytes());
            header.extend_from_slice(&[8, 2, 0, 0, 0]);
            file.extend(chunk(b"IHDR", &header));
            if let Some((across, down)) = phys {
                let mut data = across.to_be_bytes().to_vec();
                data.extend_from_slice(&down.to_be_bytes());
                data.push(0);
                file.extend(chunk(b"pHYs", &data));
            }
            file.extend(chunk(b"IDAT", &[]));
            file.extend(chunk(b"IEND", &[]));
            let path = dir.path().join(name);
            std::fs::write(&path, file).unwrap();
            super::pixel_aspect(&path)
        };
        // Encore's files: 11 across and 10 down is a pixel of 10:11 (D1 NTSC), 33 and 40 one of 40:33.
        assert_eq!(png("d1.png", Some((11, 10))), Some((10, 11)));
        assert_eq!(png("wide.png", Some((33, 40))), Some((40, 33)));
        assert_eq!(png("metres.png", Some((3150, 2835))), Some((9, 10)));
        assert_eq!(png("none.png", None), None);
        assert_eq!(png("square.png", Some((2835, 2835))), None);
        assert_eq!(png("zero.png", Some((0, 10))), None);
        assert_eq!(png("thin.png", Some((50, 10))), None);

        let psd = |name: &str, aspect: f64| {
            let mut file = b"8BPS\0\x01".to_vec();
            file.extend_from_slice(&[0; 6]);
            file.extend_from_slice(&3u16.to_be_bytes());
            file.extend_from_slice(&480u32.to_be_bytes());
            file.extend_from_slice(&720u32.to_be_bytes());
            file.extend_from_slice(&8u16.to_be_bytes());
            file.extend_from_slice(&3u16.to_be_bytes());
            // No colour mode data; one resource of 12 bytes.
            file.extend_from_slice(&0u32.to_be_bytes());
            let mut resource = b"8BIM".to_vec();
            resource.extend_from_slice(&1064u16.to_be_bytes());
            resource.extend_from_slice(&[0, 0]);
            resource.extend_from_slice(&12u32.to_be_bytes());
            resource.extend_from_slice(&2u32.to_be_bytes());
            resource.extend_from_slice(&aspect.to_be_bytes());
            file.extend_from_slice(&u32::try_from(resource.len()).unwrap().to_be_bytes());
            file.extend(resource);
            file.extend_from_slice(&[0; 8]);
            let path = dir.path().join(name);
            std::fs::write(&path, file).unwrap();
            super::pixel_aspect(&path)
        };
        assert_eq!(psd("d1.psd", 10.0 / 11.0), Some((10, 11)));
        assert_eq!(psd("pal.psd", 768.0 / 702.0), Some((128, 117)));
        assert_eq!(psd("square.psd", 1.0), None);
        assert_eq!(psd("nan.psd", f64::NAN), None);
        // M6.1285: square pixels that the file states, told from a file that says nothing.
        let stated = |name: &str| super::stated_pixel_aspect(&dir.path().join(name));
        assert_eq!(stated("square.psd"), Some((1, 1)));
        assert_eq!(stated("square.png"), Some((1, 1)));
        assert_eq!(stated("d1.psd"), Some((10, 11)));
        assert_eq!((stated("none.png"), stated("nan.psd")), (None, None));
    }

    /// The first bytes of a picture file of `width` x `height` in each format.
    fn headers(width: u32, height: u32) -> Vec<(&'static str, Vec<u8>)> {
        let (w, h) = (width.to_be_bytes(), height.to_be_bytes());
        let (wl, hl) = (width.to_le_bytes(), height.to_le_bytes());
        let png: [&[u8]; 5] = [
            b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR",
            &w,
            &h,
            &[8, 2, 0, 0, 0],
            &[0; 12],
        ];
        let psd: [&[u8]; 4] = [b"8BPS\0\x01\0\0\0\0\0\0\0\x03", &h, &w, &[0, 8, 0, 3]];
        let gif: [&[u8]; 4] = [b"GIF89a", &wl[..2], &hl[..2], &[0; 3]];
        // From its top down: the height is negative.
        let down = height.wrapping_neg().to_le_bytes();
        let bmp: [&[u8]; 6] = [b"BM", &[0; 12], &[40, 0, 0, 0], &wl, &down, &[0; 28]];
        let tiff: [&[u8]; 6] = [
            b"MM\0*\0\0\0\x08\0\x02",
            &[1, 0, 0, 4, 0, 0, 0, 1],
            &w,
            &[1, 1, 0, 4, 0, 0, 0, 1],
            &h,
            &[0; 4],
        ];
        let sides = [wl, hl].map(|side| u32::from_le_bytes(side).saturating_sub(1).to_le_bytes());
        let webp: [&[u8]; 4] = [
            b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\0\0\0\0",
            &sides[0][..3],
            &sides[1][..3],
            &[0; 8],
        ];
        // An application segment and a table before the frame header.
        let jpeg: [&[u8]; 6] = [
            &[
                0xff, 0xd8, 0xff, 0xe0, 0, 4, 1, 2, 0xff, 0xff, 0xc4, 0, 3, 0,
            ],
            &[0xff, 0xc2, 0, 17, 8],
            &h[2..],
            &w[2..],
            &[3],
            &[0; 9],
        ];
        [
            ("png", png.concat()),
            ("psd", psd.concat()),
            ("gif", gif.concat()),
            ("bmp", bmp.concat()),
            ("tif", tiff.concat()),
            ("webp", webp.concat()),
            ("jpg", jpeg.concat()),
        ]
        .into()
    }

    /// M6.1079: the size of a HEIC or an AVIF picture is that of the largest picture in it; a file cut short or damaged in
    /// its boxes has that one or none.
    #[test]
    fn a_heif_file_says_its_size() {
        let dir = disccraft_test_support::TempDir::new("photo-heif-size").unwrap();
        let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
        for name in ["four_colours.heic", "four_colours.avif"] {
            let path = data.join(name);
            let image = crate::load_image(&path).unwrap();
            let size = Some((image.width, image.height));
            assert_eq!(heif_size(&path), size, "{name}");
            let bytes = std::fs::read(&path).unwrap();
            let damaged = dir.path().join(name);
            for length in 0..bytes.len().min(1_000) {
                std::fs::write(&damaged, &bytes[..length]).unwrap();
                assert!(heif_size(&damaged).is_none_or(|found| Some(found) == size));
                let mut turned = bytes.clone();
                turned[length] ^= 0xff;
                std::fs::write(&damaged, &turned).unwrap();
                let _ = heif_size(&damaged);
            }
        }
        // A photo of tiles, and its thumbnail: three sizes.
        let named = |kind: &[u8; 4], body: Vec<u8>| {
            let length = u32::try_from(body.len() + 8).unwrap();
            [&length.to_be_bytes()[..], kind, &body].concat()
        };
        let size = |width: u32, height: u32| {
            let sides = [width.to_be_bytes(), height.to_be_bytes()].concat();
            named(b"ispe", [vec![0; 4], sides].concat())
        };
        let sizes = [size(512, 512), size(8_064, 6_048), size(416, 312)].concat();
        let properties = named(b"iprp", named(b"ipco", sizes));
        let file = [
            named(b"ftyp", b"heic\0\0\0\0mif1heic".to_vec()),
            named(b"meta", [vec![0; 4], properties].concat()),
        ];
        let path = dir.path().join("tiles.heic");
        std::fs::write(&path, file.concat()).unwrap();
        assert_eq!(heif_size(&path), Some((8_064, 6_048)));
    }

    /// M6.1079: two large pictures at most are read whole at once; a small one does not wait.
    #[test]
    fn two_large_pictures_are_read_at_once() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let dir = disccraft_test_support::TempDir::new("photo-turns").unwrap();
        for (name, sides) in [
            ("small.bmp", (600u32, 400u32)),
            ("large.bmp", (6_000, 4_000)),
        ] {
            let sides = [sides.0.to_le_bytes(), sides.1.to_le_bytes()].concat();
            let bytes = [&b"BM"[..], &[0; 12], &[40, 0, 0, 0], &sides, &[0; 28]].concat();
            std::fs::write(dir.path().join(name), bytes).unwrap();
        }
        // One read a part at a time has no turn here, the media reader reads it whole; a HEIC has one whatever its size.
        let png = dir.path().join("large.png");
        let headers = headers(6_000, 4_000);
        let (_, bytes) = headers.iter().find(|(kind, _)| *kind == "png").unwrap();
        std::fs::write(&png, bytes).unwrap();
        assert!(Turn::to_read(&png).is_none() && Turn::to_open(&png).is_some());
        let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
        assert!(Turn::to_read(&data.join("four_colours.heic")).is_some());
        let (reading, most) = (AtomicUsize::new(0), AtomicUsize::new(0));
        std::thread::scope(|scope| {
            for _ in 0..6 {
                let _ = scope.spawn(|| {
                    let _turn = Turn::to_read(&dir.path().join("large.bmp")).unwrap();
                    assert!(Turn::to_read(&dir.path().join("small.bmp")).is_none());
                    let now = reading.fetch_add(1, Ordering::SeqCst) + 1;
                    let _ = most.fetch_max(now, Ordering::SeqCst);
                    // Read until as many are read at once as may be (M6.1369: it read for 30 ms, which on a busy
                    // machine can end before the next one begins).
                    let started = std::time::Instant::now();
                    while most.load(Ordering::SeqCst) < MOST_TURNS
                        && started.elapsed() < disccraft_test_support::LONGEST_WAIT
                    {
                        std::thread::sleep(std::time::Duration::from_millis(1));
                    }
                    let _ = reading.fetch_sub(1, Ordering::SeqCst);
                });
            }
        });
        assert_eq!(most.load(Ordering::SeqCst), MOST_TURNS);
    }

    /// M6.998: a picture larger than is taken is refused by what its header says, and the file is named. PhotoCraft
    /// decoded it first.
    #[test]
    fn a_picture_too_large_is_refused_by_its_header() {
        let dir = disccraft_test_support::TempDir::new("photo-size").unwrap();
        for (kind, bytes) in headers(30_000, 8_193) {
            let path = dir.path().join(format!("huge.{kind}"));
            std::fs::write(&path, &bytes).unwrap();
            assert_eq!(size_in_header(&path), Some((30_000, 8_193)), "{kind}");
            let error = crate::load_image(&path).unwrap_err().to_string();
            assert!(
                error.contains(&format!("huge.{kind}")) && error.contains("30000 x 8193"),
                "{error}"
            );
            // Cut short anywhere: no size, or the whole one.
            for length in 0..bytes.len() {
                std::fs::write(&path, &bytes[..length]).unwrap();
                let size = size_in_header(&path);
                assert!(size.is_none_or(|size| size == (30_000, 8_193)), "{kind}");
            }
        }
        let path = dir.path().join("notes.txt");
        std::fs::write(&path, "no picture").unwrap();
        assert_eq!(size_in_header(&path), None);
    }
}
