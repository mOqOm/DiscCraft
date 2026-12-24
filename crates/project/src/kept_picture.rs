//! M6.1330: a picture kept in a project file as its own pixels: the frozen picture in the video frame of a button
//! converted to an object ([`crate::ConvertedThumbnail::pixels`]), which Encore keeps as pixels too, so that the asset
//! it was taken from can go (docs/encore-behavior.md 9.79). Written as a PNG in base64; read as hostile input: the text,
//! the PNG and its size are bounded, and a picture that does not pass is dropped (the frame shows its own pixels).
//!
//! M6.1363: held as that PNG, shared by the project's copies (each step of undo is one), and unpacked where it is drawn:
//! a few kilobytes of PNG are up to 6 MB of pixels, and a small file of many of them took gigabytes at every edit.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::sync::Arc;

/// The widest picture kept (a Blu-ray menu's frame).
pub const MAX_KEPT_WIDTH: u16 = 1920;

/// The tallest picture kept.
pub const MAX_KEPT_HEIGHT: u16 = 1080;

/// The longest base64 text read: a PNG of the largest picture stored without compression, with room for its chunks.
const MAX_TEXT: usize = 12 * 1024 * 1024;

/// A picture of `width` x `height`, at most [`MAX_KEPT_WIDTH`] x [`MAX_KEPT_HEIGHT`], as a PNG of 8-bit RGB pixels.
#[derive(Clone, PartialEq, Eq)]
pub struct KeptPicture {
    width: u16,
    height: u16,
    png: Arc<[u8]>,
}

impl std::fmt::Debug for KeptPicture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "KeptPicture({}x{})", self.width, self.height)
    }
}

impl KeptPicture {
    /// The picture `rgb` (8 bits a channel, rows top down) of `width` x `height`; `None` when it is empty, larger than
    /// kept pictures are, or its bytes are not its size's.
    #[must_use]
    pub fn new(width: u16, height: u16, rgb: &[u8]) -> Option<Self> {
        let bytes = usize::from(width) * usize::from(height) * 3;
        if !size_fits(width, height) || rgb.len() != bytes {
            return None;
        }
        let png = png_of(width, height, rgb)?.into();
        Some(Self { width, height, png })
    }

    /// Its width in pixels.
    #[must_use]
    pub fn width(&self) -> u16 {
        self.width
    }

    /// Its height in pixels.
    #[must_use]
    pub fn height(&self) -> u16 {
        self.height
    }

    /// Its pixels (8 bits a channel, rows top down), unpacked; empty should its PNG not be read any more.
    #[must_use]
    pub fn rgb(&self) -> Vec<u8> {
        pixels_of(&self.png).map_or_else(Vec::new, |(_, _, rgb)| rgb)
    }

    /// The picture a PNG `png` holds, when it is an 8-bit RGB one of a kept picture's size, all of it there.
    fn from_png(png: Vec<u8>) -> Option<Self> {
        let (width, height, _) = pixels_of(&png)?;
        let png = png.into();
        Some(Self { width, height, png })
    }
}

/// Whether a kept picture may be `width` x `height`.
fn size_fits(width: u16, height: u16) -> bool {
    (1..=MAX_KEPT_WIDTH).contains(&width) && (1..=MAX_KEPT_HEIGHT).contains(&height)
}

/// `rgb` of `width` x `height` as a PNG; `None` when the encoder fails.
fn png_of(width: u16, height: u16, rgb: &[u8]) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, u32::from(width), u32::from(height));
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(rgb).ok()?;
    writer.finish().ok()?;
    Some(bytes)
}

/// The size and the pixels of the PNG `png`, when it is an 8-bit RGB one of a kept picture's size.
fn pixels_of(png: &[u8]) -> Option<(u16, u16, Vec<u8>)> {
    let limits = png::Limits {
        bytes: usize::from(MAX_KEPT_WIDTH) * usize::from(MAX_KEPT_HEIGHT) * 4,
    };
    let decoder = png::Decoder::new_with_limits(std::io::Cursor::new(png), limits);
    let mut reader = decoder.read_info().ok()?;
    let info = reader.info();
    if info.color_type != png::ColorType::Rgb
        || info.bit_depth != png::BitDepth::Eight
        || info.is_animated()
    {
        return None;
    }
    let width = u16::try_from(info.width).ok()?;
    let height = u16::try_from(info.height).ok()?;
    if !size_fits(width, height) {
        return None;
    }
    let mut rgb = vec![0u8; usize::from(width) * usize::from(height) * 3];
    let frame = reader.next_frame(&mut rgb).ok()?;
    let whole = frame.width == u32::from(width)
        && frame.height == u32::from(height)
        && frame.buffer_size() == rgb.len();
    whole.then_some((width, height, rgb))
}

impl Serialize for KeptPicture {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&base64::encode(&self.png))
    }
}

/// A kept picture from a project file, or `None` for one that is not a kept picture's PNG in base64 (M6.1330: read as
/// hostile input; such a picture is dropped and the frame shows its own pixels).
pub(crate) fn or_none<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<KeptPicture>, D::Error> {
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(match value {
        Some(serde_json::Value::String(text)) if text.len() <= MAX_TEXT => {
            base64::decode(&text).and_then(KeptPicture::from_png)
        }
        _ => None,
    })
}

/// Base64 (RFC 4648, with padding).
mod base64 {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    /// `bytes` in base64.
    pub(super) fn encode(bytes: &[u8]) -> String {
        let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
        for chunk in bytes.chunks(3) {
            let b = [
                chunk.first().copied().unwrap_or(0),
                chunk.get(1).copied().unwrap_or(0),
                chunk.get(2).copied().unwrap_or(0),
            ];
            let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
            for (place, shift) in [18u32, 12, 6, 0].into_iter().enumerate() {
                if place <= chunk.len() {
                    let index = usize::try_from((n >> shift) & 63).unwrap_or(0);
                    text.push(char::from(ALPHABET.get(index).copied().unwrap_or(b'A')));
                } else {
                    text.push('=');
                }
            }
        }
        text
    }

    /// The bytes of base64 `text`; `None` for text that is not base64 with padding.
    pub(super) fn decode(text: &str) -> Option<Vec<u8>> {
        let text = text.as_bytes();
        let (quads, rest) = text.as_chunks::<4>();
        if !rest.is_empty() {
            return None;
        }
        let value = |c: u8| -> Option<u32> {
            ALPHABET
                .iter()
                .position(|found| *found == c)
                .and_then(|at| u32::try_from(at).ok())
        };
        let mut bytes = Vec::with_capacity(text.len() / 4 * 3);
        for (number, quad) in quads.iter().enumerate() {
            let last = number + 1 == quads.len();
            let padding = quad.iter().rev().take_while(|c| **c == b'=').count();
            if padding > 2 || (padding > 0 && !last) {
                return None;
            }
            let mut n = 0u32;
            for (at, c) in quad.iter().enumerate() {
                let digit = if at >= 4 - padding { 0 } else { value(*c)? };
                n = (n << 6) | digit;
            }
            let [_, first, second, third] = n.to_be_bytes();
            bytes.extend_from_slice([first, second, third].get(..3 - padding)?);
        }
        Some(bytes)
    }

    #[cfg(test)]
    mod tests {
        use super::{decode, encode};

        #[test]
        fn base64_goes_there_and_back() {
            assert_eq!(encode(b""), "");
            assert_eq!(encode(b"f"), "Zg==");
            assert_eq!(encode(b"fo"), "Zm8=");
            assert_eq!(encode(b"foo"), "Zm9v");
            assert_eq!(encode(b"foobar"), "Zm9vYmFy");
            for length in 0..40u8 {
                let bytes: Vec<u8> = (0..length).map(|n| n.wrapping_mul(97)).collect();
                assert_eq!(decode(&encode(&bytes)), Some(bytes));
            }
            for bad in ["Zg=", "Z===", "Zg==Zg==", "Zm9*", "ab c"] {
                assert_eq!(decode(bad), None, "{bad}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{KeptPicture, MAX_KEPT_HEIGHT, MAX_KEPT_WIDTH, or_none};

    /// Reads a kept picture as a project file's field does.
    fn read(value: serde_json::Value) -> Option<KeptPicture> {
        or_none(value).ok().flatten()
    }

    #[test]
    fn a_kept_picture_goes_into_a_file_and_back() {
        let rgb: Vec<u8> = (0..5 * 3 * 3).map(|n| (n * 7) as u8).collect();
        let picture = KeptPicture::new(5, 3, &rgb).unwrap();
        let written = serde_json::to_value(&picture).unwrap();
        assert!(written.is_string());
        let again = read(written).unwrap();
        assert_eq!(again.rgb(), rgb);
        assert_eq!(again, picture);
    }

    #[test]
    fn a_kept_picture_takes_the_memory_of_its_png_once() {
        // M6.1363: a full frame of one colour is 6 MB of pixels in a few kilobytes of PNG; it was held as pixels, and
        // every copy of the project (each step of undo) had its own.
        let (w, h) = (MAX_KEPT_WIDTH, MAX_KEPT_HEIGHT);
        let rgb = vec![90; usize::from(w) * usize::from(h) * 3];
        let picture = KeptPicture::new(w, h, &rgb).unwrap();
        let read = read(serde_json::to_value(&picture).unwrap()).unwrap();
        assert!(read.png.len() < 100_000, "{}", read.png.len());
        assert!(std::sync::Arc::ptr_eq(&read.png, &read.clone().png));
        assert!(read.rgb() == rgb);
    }

    #[test]
    fn a_kept_picture_is_read_as_hostile_input() {
        // The wrong size for its bytes, nothing and too large are no kept pictures.
        assert!(KeptPicture::new(2, 2, &[0; 11]).is_none());
        assert!(KeptPicture::new(0, 2, &[]).is_none());
        let (w, h) = (MAX_KEPT_WIDTH + 1, 1);
        assert!(KeptPicture::new(w, h, &vec![0; usize::from(w) * 3]).is_none());
        assert!(KeptPicture::new(1, MAX_KEPT_HEIGHT + 1, &[0; 3 * 1081]).is_none());
        // Not base64, not a PNG, not a string, a cut PNG: dropped, not an error.
        let picture = KeptPicture::new(4, 4, &[200; 48]).unwrap();
        let text = serde_json::to_value(&picture).unwrap();
        let text = text.as_str().unwrap();
        for bad in [
            serde_json::json!("not base64!"),
            serde_json::json!(super::base64::encode(b"not a png")),
            serde_json::json!(12),
            serde_json::json!({"width": 4}),
            serde_json::json!(&text[..text.len() / 2 / 4 * 4]),
        ] {
            assert_eq!(read(bad.clone()), None, "{bad}");
        }
        // A PNG of another kind (grey) or larger than kept pictures are.
        let png = |(w, h): (u32, u32), color: png::ColorType, bytes: usize| {
            let mut out = Vec::new();
            let mut encoder = png::Encoder::new(&mut out, w, h);
            encoder.set_color(color);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&vec![0; bytes]).unwrap();
            writer.finish().unwrap();
            serde_json::json!(super::base64::encode(&out))
        };
        assert!(read(png((4, 4), png::ColorType::Rgb, 48)).is_some());
        assert_eq!(read(png((4, 4), png::ColorType::Grayscale, 16)), None);
        assert_eq!(read(png((4, 4), png::ColorType::Rgba, 64)), None);
        assert_eq!(read(png((1921, 1), png::ColorType::Rgb, 1921 * 3)), None);
        assert_eq!(read(png((1, 1081), png::ColorType::Rgb, 1081 * 3)), None);
        // Text longer than any kept picture's.
        assert_eq!(
            read(serde_json::json!("A".repeat(super::MAX_TEXT + 4))),
            None
        );
    }
}
