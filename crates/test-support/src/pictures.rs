//! Pictures written by hand for the tests that open them (M6.1284), each byte where the format puts it: a PNG (W3C PNG
//! third edition: 5.2 the signature, 5.3 a chunk and its CRC, 11.2.1 `IHDR`, 11.2.4 `IDAT`, 11.2.5 `IEND`) whose zlib
//! stream (RFC 1950) keeps the rows in stored deflate blocks (RFC 1951 3.2.4), so that each pixel's bytes stand in the
//! file as they are; and a BMP of 24 bits a pixel (a `BITMAPFILEHEADER` and a `BITMAPINFOHEADER`, the rows from the
//! bottom up, each filled to four bytes, a pixel's bytes blue, green, red); and (M6.1564) an AVI of such pictures, not
//! compressed (Microsoft's AVI RIFF File Reference: `AVIMAINHEADER`, `AVISTREAMHEADER`, the `BITMAPINFOHEADER` as the
//! stream's format, a `00db` chunk for each frame and the `idx1` index, `AVIOLDINDEX`).

/// The most bytes a stored deflate block holds (RFC 1951 3.2.4: LEN is 16 bits).
const MOST_STORED: usize = 0xFFFF;

/// A PNG of `width` x `height` pixels of RGB of 8 bits, every one of them `colour`, its rows not filtered (filter type
/// 0) and stored, not compressed.
#[must_use]
pub fn stored_png(width: u32, height: u32, colour: [u8; 3]) -> Vec<u8> {
    let row_pixels = usize::try_from(width).unwrap_or(0);
    let rows = usize::try_from(height).unwrap_or(0);
    let mut row = vec![0u8];
    row.extend(colour.repeat(row_pixels));
    let raw = row.repeat(rows);
    let mut header = Vec::with_capacity(13);
    header.extend_from_slice(&width.to_be_bytes());
    header.extend_from_slice(&height.to_be_bytes());
    // 8 bits, RGB (colour type 2), deflate, the adaptive filters, not interlaced.
    header.extend_from_slice(&[8, 2, 0, 0, 0]);
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.extend(png_chunk(b"IHDR", &header));
    png.extend(png_chunk(b"IDAT", &zlib_stored(&raw)));
    png.extend(png_chunk(b"IEND", &[]));
    png
}

/// A chunk of a PNG file of type `kind` holding `data`: its length, its type, the data and the CRC of the type and the
/// data.
#[must_use]
pub fn png_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let length = u32::try_from(data.len()).unwrap_or(u32::MAX);
    let mut chunk = length.to_be_bytes().to_vec();
    chunk.extend_from_slice(kind);
    chunk.extend_from_slice(data);
    let crc = png_crc(chunk.get(4..).unwrap_or_default());
    chunk.extend_from_slice(&crc.to_be_bytes());
    chunk
}

/// The PNG file `png` with `chunk` (one [`png_chunk`] makes) right after its `IHDR`, before any other chunk (where every
/// chunk may stand, `iCCP` and the text chunks among them); `png` as it is when it does not start with a PNG's signature
/// and `IHDR`.
#[must_use]
pub fn with_chunk_after_header(png: &[u8], chunk: &[u8]) -> Vec<u8> {
    // The signature (8 bytes) and IHDR (4 + 4 + 13 + 4).
    const AFTER_HEADER: usize = 33;
    if png.get(12..16) != Some(b"IHDR") {
        return png.to_vec();
    }
    let (start, rest) = png.split_at(AFTER_HEADER.min(png.len()));
    [start, chunk, rest].concat()
}

/// `data` as a zlib stream (RFC 1950) of stored deflate blocks: the bytes as they are, after a header that says deflate
/// with a 32 KB window, and the Adler-32 of `data` at its end.
#[must_use]
pub fn zlib_stored(data: &[u8]) -> Vec<u8> {
    // CMF 0x78 (deflate, 32 KB window) and FLG 0x01: 0x7801 is a multiple of 31 (FCHECK).
    let mut stream = vec![0x78, 0x01];
    let blocks = data.chunks(MOST_STORED).collect::<Vec<_>>();
    let last = blocks.len().saturating_sub(1);
    for (at, block) in blocks.iter().enumerate() {
        let length = u16::try_from(block.len()).unwrap_or(u16::MAX);
        // BFINAL on the last one, BTYPE 00 (stored); the rest of the byte is skipped to its end.
        stream.push(u8::from(at == last));
        stream.extend_from_slice(&length.to_le_bytes());
        stream.extend_from_slice(&(!length).to_le_bytes());
        stream.extend_from_slice(block);
    }
    if blocks.is_empty() {
        stream.extend_from_slice(&[1, 0, 0, 0xFF, 0xFF]);
    }
    stream.extend_from_slice(&adler32(data).to_be_bytes());
    stream
}

/// A BMP of `width` x `height` pixels of 24 bits, every one of them `colour` (red, green, blue), not compressed.
#[must_use]
pub fn flat_bmp(width: u32, height: u32, colour: [u8; 3]) -> Vec<u8> {
    let [red, green, blue] = colour;
    let row_pixels = usize::try_from(width).unwrap_or(0);
    let rows = usize::try_from(height).unwrap_or(0);
    let mut row = [blue, green, red].repeat(row_pixels);
    row.resize(row.len().next_multiple_of(4), 0);
    let pixels = row.repeat(rows);
    let pixel_bytes = u32::try_from(pixels.len()).unwrap_or(u32::MAX);
    // The file header (14 bytes) and the information header (40).
    let offset = 14u32 + 40;
    let mut bmp = b"BM".to_vec();
    bmp.extend_from_slice(&offset.saturating_add(pixel_bytes).to_le_bytes());
    bmp.extend_from_slice(&[0; 4]);
    bmp.extend_from_slice(&offset.to_le_bytes());
    bmp.extend_from_slice(&40u32.to_le_bytes());
    // A positive height: the rows from the bottom up.
    bmp.extend_from_slice(&i32::try_from(width).unwrap_or(i32::MAX).to_le_bytes());
    bmp.extend_from_slice(&i32::try_from(height).unwrap_or(i32::MAX).to_le_bytes());
    bmp.extend_from_slice(&1u16.to_le_bytes());
    bmp.extend_from_slice(&24u16.to_le_bytes());
    // BI_RGB, the size of the pixels, 72 pixels an inch (2835 a metre) both ways, no palette.
    bmp.extend_from_slice(&0u32.to_le_bytes());
    bmp.extend_from_slice(&pixel_bytes.to_le_bytes());
    bmp.extend_from_slice(&2835u32.to_le_bytes());
    bmp.extend_from_slice(&2835u32.to_le_bytes());
    bmp.extend_from_slice(&[0; 8]);
    bmp.extend(pixels);
    bmp
}

/// M6.1564: an AVI of the pictures `frames` (each `width` x `height` of RGB of 8 bits, its top row first), `rate`
/// frames a second (numerator, denominator), not compressed: each frame a `00db` chunk of 24 bits a pixel as a BMP has
/// them, indexed as a key frame.
#[must_use]
pub fn rgb_avi(frames: &[Vec<u8>], (width, height): (u32, u32), (num, den): (u32, u32)) -> Vec<u8> {
    let row_pixels = usize::try_from(width).unwrap_or(0);
    let row_bytes = (row_pixels * 3).next_multiple_of(4);
    let image = row_bytes * usize::try_from(height).unwrap_or(0);
    let image_bytes = u32::try_from(image).unwrap_or(u32::MAX);
    let count = u32::try_from(frames.len()).unwrap_or(u32::MAX);
    let little = |values: &[u32]| -> Vec<u8> {
        values
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect()
    };
    // dwMicroSecPerFrame, dwMaxBytesPerSec, dwPaddingGranularity, dwFlags (AVIF_HASINDEX), dwTotalFrames,
    // dwInitialFrames, dwStreams, dwSuggestedBufferSize, dwWidth, dwHeight, dwReserved.
    let micros =
        u32::try_from(1_000_000 * u64::from(den) / u64::from(num.max(1))).unwrap_or(u32::MAX);
    let per_second = u64::from(image_bytes) * u64::from(num) / u64::from(den.max(1));
    let per_second = u32::try_from(per_second).unwrap_or(u32::MAX);
    let main = little(&[
        micros,
        per_second,
        0,
        0x10,
        count,
        0,
        1,
        image_bytes,
        width,
        height,
        0,
        0,
        0,
        0,
    ]);
    // fccType, fccHandler, dwFlags, wPriority and wLanguage, dwInitialFrames, dwScale, dwRate, dwStart, dwLength,
    // dwSuggestedBufferSize, dwQuality (the default), dwSampleSize, rcFrame (left and top, right and bottom).
    let mut stream = b"vidsDIB ".to_vec();
    let corner = (width & 0xFFFF) | (height & 0xFFFF) << 16;
    stream.extend(little(&[
        0,
        0,
        0,
        den,
        num,
        0,
        count,
        image_bytes,
        u32::MAX,
        0,
        0,
        corner,
    ]));
    // A BITMAPINFOHEADER: 24 bits, BI_RGB, the rows from the bottom up (a positive height), no palette.
    let format = little(&[40, width, height, 1 | 24 << 16, 0, image_bytes, 0, 0, 0, 0]);
    let list = |kind: &[u8; 4], body: &[u8]| riff_chunk(b"LIST", &[kind.as_slice(), body].concat());
    let stream_list = list(
        b"strl",
        &[riff_chunk(b"strh", &stream), riff_chunk(b"strf", &format)].concat(),
    );
    let headers = list(b"hdrl", &[riff_chunk(b"avih", &main), stream_list].concat());
    let mut movi = Vec::new();
    let mut index = Vec::new();
    for frame in frames {
        let mut pixels = Vec::with_capacity(image);
        for row in frame.chunks(row_pixels.max(1) * 3).rev() {
            let start = pixels.len();
            pixels.extend(
                row.as_chunks::<3>()
                    .0
                    .iter()
                    .flat_map(|rgb| rgb.iter().rev()),
            );
            pixels.resize(start + row_bytes, 0);
        }
        pixels.resize(image, 0);
        // (The offset from the `movi` of the list, as most files have it.)
        let offset = u32::try_from(movi.len() + 4).unwrap_or(u32::MAX);
        index.extend(b"00db");
        index.extend(little(&[0x10, offset, image_bytes]));
        movi.extend(riff_chunk(b"00db", &pixels));
    }
    let body = [
        b"AVI ".to_vec(),
        headers,
        list(b"movi", &movi),
        riff_chunk(b"idx1", &index),
    ]
    .concat();
    riff_chunk(b"RIFF", &body)
}

/// A RIFF chunk: `id`, the length of `body`, `body` and a byte to make it even.
fn riff_chunk(id: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let length = u32::try_from(body.len()).unwrap_or(u32::MAX);
    let mut chunk = id.to_vec();
    chunk.extend_from_slice(&length.to_le_bytes());
    chunk.extend_from_slice(body);
    if body.len() % 2 == 1 {
        chunk.push(0);
    }
    chunk
}

/// The CRC of a PNG's chunk (W3C PNG third edition, 5.5 and Annex D): CRC-32 of ISO 3309, its bits from the lowest,
/// the register starting at all ones and inverted at the end.
fn png_crc(data: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for byte in data {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// The Adler-32 of `data` (RFC 1950 8.2): two sums modulo 65521.
fn adler32(data: &[u8]) -> u32 {
    const BASE: u32 = 65_521;
    let (mut first, mut second) = (1u32, 0u32);
    for byte in data {
        first = (first + u32::from(*byte)) % BASE;
        second = (second + first) % BASE;
    }
    (second << 16) | first
}

#[cfg(test)]
mod tests {
    use super::{
        adler32, flat_bmp, png_chunk, png_crc, stored_png, with_chunk_after_header, zlib_stored,
    };

    /// The check values of the two sums: RFC 1950's Adler-32 of "Wikipedia" and the CRC-32 of "123456789".
    #[test]
    fn the_sums_are_the_formats() {
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
        assert_eq!(png_crc(b"123456789"), 0xCBF4_3926);
        // IEND's CRC, which every PNG ends with.
        assert_eq!(png_chunk(b"IEND", &[]), b"\0\0\0\0IEND\xAE\x42\x60\x82");
    }

    /// The pixels stand in a stored PNG as they are, in blocks of at most 65 535 bytes, the last one final.
    #[test]
    fn a_stored_png_holds_its_pixels_as_they_are() {
        let png = stored_png(720, 480, [71, 71, 71]);
        assert!(
            png.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\x02\xd0\0\0\x01\xe0\x08\x02")
        );
        // (A filter byte before each row of 2160 bytes.)
        let raw = 480 * (1 + 720 * 3);
        let stream = zlib_stored(&vec![71; raw]);
        assert_eq!(stream.len(), 2 + raw + 5 * raw.div_ceil(0xFFFF) + 4);
        assert_eq!(stream.get(2..7), Some(&[0, 0xFF, 0xFF, 0, 0][..]));
        assert_eq!(zlib_stored(&[]), [0x78, 1, 1, 0, 0, 0xFF, 0xFF, 0, 0, 0, 1]);
        let text = png_chunk(b"tEXt", b"Comment\0x");
        let with = with_chunk_after_header(&png, &text);
        assert_eq!(with.len(), png.len() + text.len());
        assert_eq!(with.get(37..41), Some(&b"tEXt"[..]));
    }

    /// A BMP's rows are filled to four bytes, its pixels blue first.
    #[test]
    fn a_bmp_has_its_rows_filled() {
        let bmp = flat_bmp(3, 2, [1, 2, 3]);
        assert_eq!(bmp.len(), 54 + 2 * 12);
        assert_eq!(bmp.get(2..6), Some(&78u32.to_le_bytes()[..]));
        assert_eq!(
            bmp.get(54..66),
            Some(&[3, 2, 1, 3, 2, 1, 3, 2, 1, 0, 0, 0][..])
        );
    }
}
