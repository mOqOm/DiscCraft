//! Pictures longer than a document may be (M6.1045): panoramas and large scans, made smaller while they are read. GIF and
//! WebP pictures too (M6.1234).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::path::{Path, PathBuf};

use craft_cms::Builtin;
use craft_image_codecs::{ChannelLayout, EncodeOptions, Format, Image, encode};
use disccraft_photo::{
    Image8, LARGE_PICTURE, is_read, load_image, load_menu_background, picture_size,
    reduced_picture, small_picture,
};
use disccraft_test_support::TempDir;

/// The longest side of a picture as a document (a menu's picture).
const LONGEST: u32 = 8192;
const WIDTH: u32 = 10_000;
const HEIGHT: u32 = 240;
/// The four quarters of a test picture: the top left, the top right, the bottom left, the bottom right.
const QUARTERS: [[u8; 3]; 4] = [[200, 40, 40], [40, 180, 60], [40, 60, 200], [128, 128, 128]];

/// A picture of [`QUARTERS`], with `rest` after each colour (an alpha).
fn quarters(rest: &[u8]) -> Vec<u8> {
    let mut pixels = Vec::new();
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let quarter = usize::from(y >= HEIGHT / 2) * 2 + usize::from(x >= WIDTH / 2);
            pixels.extend_from_slice(&QUARTERS[quarter]);
            pixels.extend_from_slice(rest);
        }
    }
    pixels
}

/// The middles of the four quarters of `image`.
fn middles(image: &Image8) -> [[u8; 4]; 4] {
    let at = |x: u32, y: u32| {
        let at = (((y * image.height / 4) * image.width + x * image.width / 4) * 4) as usize;
        image.rgba[at..at + 4].try_into().unwrap()
    };
    [at(1, 1), at(3, 1), at(1, 3), at(3, 3)]
}

fn assert_quarters(image: &Image8, expected: [[u8; 4]; 4], within: u8, what: &str) {
    for (got, expected) in middles(image).into_iter().zip(expected) {
        let near = got
            .iter()
            .zip(expected)
            .all(|(got, expected)| got.abs_diff(expected) <= within);
        assert!(near, "{what}: {got:?} for {expected:?}");
    }
}

fn opaque([r, g, b]: [u8; 3]) -> [u8; 4] {
    [r, g, b, 255]
}

fn file(dir: &TempDir, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.path().join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

fn encoded(image: &Image, format: Format) -> Vec<u8> {
    encode(image, format, &EncodeOptions::default()).unwrap()
}

fn panorama() -> Image {
    Image::from_u8(WIDTH, HEIGHT, ChannelLayout::Rgb, quarters(&[])).unwrap()
}

/// A panorama is a menu's picture, as long as one may be, whatever kind its file is; its size is the file's. It was
/// refused ("too large").
#[test]
fn a_panorama_is_a_picture_of_a_menu() {
    let dir = TempDir::new("photo-panorama").unwrap();
    let panorama = panorama();
    for (name, format) in [
        ("wide.png", Format::Png),
        ("wide.jpg", Format::Jpeg),
        ("wide.tif", Format::Tiff),
        ("wide.webp", Format::WebP),
    ] {
        let path = file(&dir, name, &encoded(&panorama, format));
        assert_eq!(picture_size(&path).unwrap(), (WIDTH, HEIGHT), "{name}");
        for image in [load_image(&path), load_menu_background(&path)] {
            let image = image.unwrap();
            let height = (HEIGHT * LONGEST + WIDTH / 2) / WIDTH;
            assert_eq!((image.width, image.height), (LONGEST, height), "{name}");
            assert_quarters(&image, QUARTERS.map(opaque), 2, name);
        }
    }
}

/// Its colours are those its profile says, as a smaller picture's are.
#[test]
fn a_panorama_keeps_the_colours_of_its_profile() {
    let dir = TempDir::new("photo-panorama-profile").unwrap();
    let profile = Builtin::AdobeRgbCompat.profile().to_bytes().to_vec();
    let small = quarters(&[])
        .as_chunks::<{ (WIDTH * 3) as usize }>()
        .0
        .iter()
        .flat_map(|row| row[(WIDTH * 3 / 2 - 60) as usize..][..120].to_vec())
        .collect();
    let small = Image::from_u8(40, HEIGHT, ChannelLayout::Rgb, small).unwrap();
    for (name, format) in [
        ("wide.png", Format::Png),
        ("wide.jpg", Format::Jpeg),
        ("wide.webp", Format::WebP),
    ] {
        let with = |image: Image| encoded(&image.with_icc(Some(profile.clone())), format);
        let wide = load_image(&file(&dir, name, &with(panorama()))).unwrap();
        let small =
            load_image(&file(&dir, &format!("small-{name}"), &with(small.clone()))).unwrap();
        assert_eq!(wide.width, LONGEST);
        // (The red's and the green's numbers are far from sRGB's.)
        assert!(middles(&small)[0][0] > QUARTERS[0][0] + 20);
        // (The JPEG's own rounding, stretched by the profile.)
        assert_quarters(&wide, middles(&small), 4, name);
    }
}

/// A picture with transparent parts keeps them, and their colours do not run into the others.
#[test]
fn a_panorama_keeps_its_transparent_parts() {
    let dir = TempDir::new("photo-panorama-alpha").unwrap();
    let mut pixels = quarters(&[255]);
    // Every other column transparent, and green: half there, of the colour of the others.
    for pixel in pixels.as_chunks_mut::<8>().0 {
        pixel[4..8].copy_from_slice(&[0, 255, 0, 0]);
    }
    let image = Image::from_u8(WIDTH, HEIGHT, ChannelLayout::Rgba, pixels).unwrap();
    for (name, format) in [("stripes.png", Format::Png), ("stripes.webp", Format::WebP)] {
        let path = file(&dir, name, &encoded(&image, format));
        let image = load_image(&path).unwrap();
        assert_eq!(image.width, LONGEST);
        // (8,192 pixels of 10,000: each is of one or two columns.)
        for quarter in 0..4 {
            let (x, y) = (quarter % 2 * 2 + 1, quarter / 2 * 2 + 1);
            let row = y * image.height / 4 * image.width;
            let from = ((row + x * image.width / 4) * 4) as usize;
            let mut alphas = 0u32;
            for pixel in image.rgba[from..from + 400].as_chunks::<4>().0 {
                alphas += u32::from(pixel[3]);
                let colour = QUARTERS[quarter as usize];
                let near = pixel.iter().zip(colour).all(|(a, b)| a.abs_diff(b) <= 3);
                assert!(near || pixel[3] < 3, "{name}: {pixel:?} for {colour:?}");
            }
            assert!((120..136).contains(&(alphas / 100)), "{name}: {alphas}");
        }
    }
}

/// A panorama stored on its side (Exif's orientation) is upright, and its size is the upright one.
#[test]
fn a_panorama_stored_on_its_side_is_upright() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/jpeg/long_turned.jpg");
    assert_eq!(picture_size(&path).unwrap(), (48, 9000));
    let image = load_image(&path).unwrap();
    assert_eq!((image.width, image.height), (44, LONGEST));
    // Stored: more red to the right, more blue to the bottom. Turned a quarter clockwise: down and to the left.
    let at = |x: u32, y: u32| &image.rgba[((y * image.width + x) * 4) as usize..][..4];
    assert!(at(22, 100)[0] < 10 && at(22, 8000)[0] > 240);
    assert!(at(2, 4000)[2] > 220 && at(41, 4000)[2] < 35);
}

/// A layered document of that size is still too large: its layers would have to be made smaller.
#[test]
fn a_layered_document_that_long_is_too_large() {
    let dir = TempDir::new("photo-long-document").unwrap();
    let header: [&[u8]; 4] = [
        b"8BPS\0\x01\0\0\0\0\0\0\0\x03",
        &HEIGHT.to_be_bytes(),
        &WIDTH.to_be_bytes(),
        &[0, 8, 0, 3],
    ];
    let path = file(&dir, "long.psd", &header.concat());
    let error = load_image(&path).unwrap_err().to_string();
    assert!(error.contains("10000 x 240"), "{error}");
}

/// M6.1046: a thumbnail of any of them has the picture's shape and colours, and the picture is not kept for it.
#[test]
fn a_small_picture_has_the_shape_and_the_colours() {
    let dir = TempDir::new("photo-small").unwrap();
    let panorama = panorama();
    for (name, format) in [
        ("wide.png", Format::Png),
        ("wide.jpg", Format::Jpeg),
        ("wide.tif", Format::Tiff),
        ("wide.bmp", Format::Bmp),
        ("wide.webp", Format::WebP),
    ] {
        let path = file(&dir, name, &encoded(&panorama, format));
        let image = small_picture(&path, 1000).unwrap();
        assert_eq!((image.width, image.height), (1000, 24), "{name}");
        assert_quarters(&image, QUARTERS.map(opaque), 2, name);
        assert!(!is_read(&path), "{name}");
        // One smaller than asked for stays as it is.
        let image = small_picture(&path, 20_000).unwrap();
        assert_eq!((image.width, image.height), (WIDTH, HEIGHT), "{name}");
    }
}

/// M6.1046: a photo is read no smaller than it is asked for, and its own size is told; one that would have to be read whole
/// for that is left to the other readers.
#[test]
fn a_photo_is_read_as_large_as_it_is_needed() {
    let dir = TempDir::new("photo-as-needed").unwrap();
    let panorama = panorama();
    for (name, format) in [
        ("wide.png", Format::Png),
        ("wide.jpg", Format::Jpeg),
        ("wide.tif", Format::Tiff),
        ("wide.webp", Format::WebP),
    ] {
        let path = file(&dir, name, &encoded(&panorama, format));
        let read = |least| reduced_picture(&path, 0, |_| Some(least));
        for (least, size) in [
            ((5000, 120), (5000, 120)),
            ((2400, 50), (2500, 60)),
            ((4000, 60), (5000, 120)),
        ] {
            let picture = read(least).unwrap();
            assert_eq!(picture.size, (WIDTH, HEIGHT), "{name}");
            let image = &picture.image;
            assert_eq!((image.width, image.height), size, "{name} {least:?}");
            assert_quarters(image, QUARTERS.map(opaque), 2, name);
        }
        assert!(read((5001, 10)).is_none(), "{name}");
        let few = u64::from(WIDTH * HEIGHT) + 1;
        assert!(reduced_picture(&path, few, |_| Some((100, 100))).is_none());
    }
    let path = file(&dir, "wide.bmp", &encoded(&panorama, Format::Bmp));
    assert!(reduced_picture(&path, 0, |_| Some((100, 100))).is_none());
}

/// How the pixels of a TIFF are parted.
#[derive(Clone, Copy)]
enum Parts {
    /// Strips of so many rows.
    Strips(u32),
    /// Tiles of so many pixels across and down.
    Tiles(u32, u32),
    /// A strip for each of a pixel's samples.
    Planes,
}

/// A TIFF, uncompressed, of `size` pixels whose samples of `bits` bits `pixel` gives, with the tags `more` (a tag, its
/// values as SHORTs) beside the ones every picture has.
fn tiff(
    size: (u32, u32),
    (photometric, bits, samples): (u32, u32, u32),
    parts: Parts,
    more: &[(u16, Vec<u32>)],
    pixel: impl Fn(u32, u32) -> Vec<u16>,
) -> Vec<u8> {
    // The samples `of` a pixel in the rectangle, rows of whole bytes; nothing but zeros outside the picture.
    let part = |left: u32, top: u32, across: u32, down: u32, of: std::ops::Range<u32>| {
        let mut bytes = Vec::new();
        for y in top..top + down {
            let mut row = Vec::new();
            for x in left..left + across {
                let inside = x < size.0 && y < size.1;
                let pixel = if inside {
                    pixel(x, y)
                } else {
                    vec![0; samples as usize]
                };
                row.extend(of.clone().map(|sample| pixel[sample as usize]));
            }
            match bits {
                1 => bytes.extend(row.chunks(8).map(|bits| {
                    bits.iter()
                        .enumerate()
                        .fold(0, |byte, (at, bit)| byte | (*bit as u8) << (7 - at))
                })),
                8 => bytes.extend(row.iter().map(|sample| *sample as u8)),
                _ => bytes.extend(row.iter().flat_map(|sample| sample.to_le_bytes())),
            }
        }
        bytes
    };
    let mut tags: Vec<(u16, Vec<u32>)> = more.to_vec();
    let (chunks, places, lengths): (Vec<Vec<u8>>, u16, u16) = match parts {
        Parts::Strips(rows) => {
            tags.push((278, vec![rows]));
            let tops = (0..size.1).step_by(rows as usize);
            let strip = |top: u32| part(0, top, size.0, rows.min(size.1 - top), 0..samples);
            (tops.map(strip).collect(), 273, 279)
        }
        Parts::Planes => {
            tags.extend([(278, vec![size.1]), (284, vec![2])]);
            let plane = |sample: u32| part(0, 0, size.0, size.1, sample..sample + 1);
            ((0..samples).map(plane).collect(), 273, 279)
        }
        Parts::Tiles(across, down) => {
            tags.extend([(322, vec![across]), (323, vec![down])]);
            let tops = (0..size.1).step_by(down as usize);
            let tiles = tops.flat_map(|top| {
                let lefts = (0..size.0).step_by(across as usize);
                lefts.map(move |left| (left, top))
            });
            let tile = |(left, top)| part(left, top, across, down, 0..samples);
            (tiles.map(tile).collect(), 324, 325)
        }
    };
    tags.extend([
        (256, vec![size.0]),
        (257, vec![size.1]),
        (258, vec![bits; samples as usize]),
        (259, vec![1]),
        (262, vec![photometric]),
        (277, vec![samples]),
        (
            lengths,
            chunks.iter().map(|chunk| chunk.len() as u32).collect(),
        ),
    ]);
    let mut file = b"II*\0\0\0\0\0".to_vec();
    let mut at = Vec::new();
    for chunk in &chunks {
        at.push(file.len() as u32);
        file.extend(chunk);
    }
    tags.push((places, at));
    tags.sort();
    // The places and the lengths are LONGs; values of more than four bytes are beside the directory.
    let mut directory = (tags.len() as u16).to_le_bytes().to_vec();
    for (tag, values) in tags {
        let long = tag == places || tag == lengths;
        let mut bytes: Vec<u8> = values
            .iter()
            .flat_map(|value| value.to_le_bytes()[..if long { 4 } else { 2 }].to_vec())
            .collect();
        if bytes.len() > 4 {
            file.resize(file.len().next_multiple_of(2), 0);
            let place = file.len() as u32;
            file.extend(&bytes);
            bytes = place.to_le_bytes().to_vec();
        }
        bytes.resize(4, 0);
        directory.extend(tag.to_le_bytes());
        directory.extend(if long { 4u16 } else { 3 }.to_le_bytes());
        directory.extend((values.len() as u32).to_le_bytes());
        directory.extend(bytes);
    }
    directory.extend([0; 4]);
    file.resize(file.len().next_multiple_of(2), 0);
    let place = file.len() as u32;
    file[4..8].copy_from_slice(&place.to_le_bytes());
    file.extend(directory);
    file
}

/// M6.1079: a TIFF read some rows at a time is the averages of the whole one, whatever it holds and however it is
/// parted. It was read whole first, with four bytes a pixel and more beside the file.
#[test]
fn a_tiff_read_in_parts_is_the_averages_of_the_whole_one() {
    let dir = TempDir::new("photo-tiff-parts").unwrap();
    let size = (150u32, 110u32);
    let level = |x: u32, y: u32, of: u32| (40 + (x + 2 * y * (of + 1) / 3 + of * 30) % 200) as u16;
    let samples = |count: u32| move |x: u32, y: u32| (0..count).map(|of| level(x, y, of)).collect();
    let colours = (0..768).map(|at| at * 37 % 256 * 257).collect::<Vec<u32>>();
    let strips = Parts::Strips(7);
    let wide = |x: u32, y: u32| (0..3).map(|of| level(x, y, of) * 257 + 100).collect();
    let dots = |x: u32, y: u32| vec![u16::from((x / 3 + y / 5).is_multiple_of(2))];
    let turned = |way| [(274, vec![way])];
    let files = [
        ("strips", tiff(size, (2, 8, 3), strips, &[], samples(3))),
        (
            "one strip",
            tiff(size, (2, 8, 3), Parts::Strips(110), &[], samples(3)),
        ),
        (
            "tiles",
            tiff(size, (2, 8, 3), Parts::Tiles(64, 48), &[], samples(3)),
        ),
        (
            "planes",
            tiff(size, (2, 8, 3), Parts::Planes, &[], samples(3)),
        ),
        ("16 bits", tiff(size, (2, 16, 3), strips, &[], wide)),
        ("grey", tiff(size, (1, 8, 1), strips, &[], samples(1))),
        (
            "white is zero",
            tiff(size, (0, 8, 1), strips, &[], samples(1)),
        ),
        ("one bit", tiff(size, (0, 1, 1), strips, &[], dots)),
        (
            "palette",
            tiff(size, (3, 8, 1), strips, &[(320, colours)], samples(1)),
        ),
        ("inks", tiff(size, (5, 8, 4), strips, &[], samples(4))),
        (
            "alpha",
            tiff(size, (2, 8, 4), strips, &[(338, vec![2])], samples(4)),
        ),
        (
            "turned left",
            tiff(size, (2, 8, 3), strips, &turned(8), samples(3)),
        ),
        (
            "turned right",
            tiff(
                size,
                (2, 8, 3),
                Parts::Tiles(64, 48),
                &turned(6),
                samples(3),
            ),
        ),
    ];
    for (name, bytes) in files {
        let path = file(&dir, &format!("{name}.tif"), &bytes);
        let whole = load_image(&path).unwrap();
        let picture = reduced_picture(&path, 0, |(width, height)| Some((width / 2, height / 2)));
        let picture = picture.unwrap_or_else(|| panic!("{name}: not read in parts"));
        let sideways = name.starts_with("turned");
        let shown = if sideways { (size.1, size.0) } else { size };
        assert_eq!((whole.width, whole.height), shown, "{name}");
        assert_eq!(picture.size, shown, "{name}");
        let (width, height) = (shown.0 / 2, shown.1 / 2);
        assert_eq!((picture.image.width, picture.image.height), (width, height));
        let sample = |x: u32, y: u32, of: u32| {
            f64::from(whole.rgba[((y * whole.width + x) * 4 + of) as usize])
        };
        for (at, pixel) in picture.image.rgba.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (at as u32 % width * 2, at as u32 / width * 2);
            let four = [(x, y), (x + 1, y), (x, y + 1), (x + 1, y + 1)];
            let alpha: f64 = four.iter().map(|(x, y)| sample(*x, *y, 3)).sum();
            for of in 0..3 {
                // (A colour counts as much as it is opaque.)
                let sum: f64 = four
                    .iter()
                    .map(|(x, y)| sample(*x, *y, of) * sample(*x, *y, 3))
                    .sum();
                let off = f64::from(pixel[of as usize]) - sum / alpha;
                assert!(off.abs() <= 1.5, "{name} at {x}, {y}: {off} off");
            }
            assert!((f64::from(pixel[3]) - alpha / 4.0).abs() <= 1.0, "{name}");
        }
    }
}

/// M6.1079: a large picture of a kind that is read whole is given smaller at once, and one that is not large is left to
/// be read as any picture.
#[test]
fn a_large_picture_of_another_kind_is_given_smaller() {
    let dir = TempDir::new("photo-large-others").unwrap();
    // A BMP of 256 greys, its rows from the top.
    let bmp = |width: u32, height: u32| {
        let mut bytes = b"BM\0\0\0\0\0\0\0\0\x36\x04\0\0\x28\0\0\0".to_vec();
        bytes.extend(width.to_le_bytes());
        bytes.extend((height as i32).wrapping_neg().to_le_bytes());
        bytes.extend([1, 0, 8, 0]);
        bytes.extend([0; 24]);
        bytes.extend((0..=255u8).flat_map(|grey| [grey, grey, grey, 0]));
        let row: Vec<u8> = (0..width)
            .map(|x| if x < width / 2 { 60 } else { 190 })
            .collect();
        bytes.extend(row.repeat(height as usize));
        bytes
    };
    let least = |(width, height): (u32, u32)| Some((width / 4, height / 4));
    let large = file(&dir, "large.bmp", &bmp(6_000, 4_000));
    let picture = reduced_picture(&large, 0, least).unwrap();
    assert_eq!(picture.size, (6_000, 4_000));
    assert_eq!((picture.image.width, picture.image.height), (1_500, 1_000));
    let pixels = picture.image.rgba.as_chunks::<4>().0;
    assert_eq!(
        [pixels[600_100], pixels[601_400]],
        [[60, 60, 60, 255], [190, 190, 190, 255]]
    );
    let small = file(&dir, "small.bmp", &bmp(600, 400));
    assert!(reduced_picture(&small, 0, least).is_none());
}

/// A GIF of `screen` pixels whose one frame, of `size` pixels at `at`, has the first three colours of [`QUARTERS`] that
/// `index` gives (3: transparent).
fn gif(
    screen: (u16, u16),
    (at, size): ((u16, u16), (u16, u16)),
    interlaced: bool,
    index: impl Fn(u16, u16) -> u8,
) -> Vec<u8> {
    let mut encoder =
        gif::Encoder::new(Vec::new(), screen.0, screen.1, QUARTERS.as_flattened()).unwrap();
    // An interlaced one's rows are stored in four passes (GIF89a appendix E); the encoder writes them as they come.
    let rows: Vec<u16> = if interlaced {
        [(0, 8), (4, 8), (2, 4), (1, 2)]
            .into_iter()
            .flat_map(|(first, every)| (first..size.1).step_by(every))
            .collect()
    } else {
        (0..size.1).collect()
    };
    let index = &index;
    let pixels: Vec<u8> = rows
        .into_iter()
        .flat_map(|y| (0..size.0).map(move |x| index(x, y)))
        .collect();
    let frame = gif::Frame {
        left: at.0,
        top: at.1,
        width: size.0,
        height: size.1,
        interlaced,
        transparent: Some(3),
        buffer: pixels.into(),
        ..gif::Frame::default()
    };
    encoder.write_frame(&frame).unwrap();
    encoder.into_inner().unwrap()
}

/// The pixel at (`x`, `y`) of `image`.
fn pixel(image: &Image8, x: u32, y: u32) -> [u8; 4] {
    let at = ((y * image.width + x) * 4) as usize;
    image.rgba[at..at + 4].try_into().unwrap()
}

/// M6.1234: a GIF read a row at a time is the one shown as any picture, made smaller: interlaced or not, its frame where
/// it is placed on the screen, its transparent parts, and transparent around it.
#[test]
fn a_gif_is_read_a_row_at_a_time() {
    let dir = TempDir::new("photo-gif-rows").unwrap();
    // Bands of eight rows of the three colours in turn, the right half one further; a transparent square.
    let index = |x: u16, y: u16| {
        if (16..32).contains(&x) && (8..24).contains(&y) {
            3
        } else {
            ((y / 8 + u16::from(x >= 48)) % 3) as u8
        }
    };
    let least = |(width, height): (u32, u32)| Some((width / 4, height / 4));
    for (screen, frame) in [
        ((96, 64), ((0, 0), (96, 64))),
        ((128, 96), ((32, 16), (64, 48))),
    ] {
        for interlaced in [false, true] {
            let name = format!("{screen:?}-{interlaced}.gif");
            let path = file(&dir, &name, &gif(screen, frame, interlaced, index));
            let shown = load_image(&path).unwrap();
            let picture = reduced_picture(&path, 0, least).unwrap();
            let (width, height) = (u32::from(screen.0), u32::from(screen.1));
            assert_eq!(picture.size, (width, height), "{name}");
            let image = picture.image;
            assert_eq!(
                (image.width, image.height),
                (width / 4, height / 4),
                "{name}"
            );
            // (Each pixel is of four by four of one colour.)
            for y in 0..height / 4 {
                for x in 0..width / 4 {
                    let (got, expected) = (pixel(&image, x, y), pixel(&shown, x * 4, y * 4));
                    let same = got == expected || (got[3] == 0 && expected[3] == 0);
                    assert!(same, "{name} ({x}, {y}): {got:?} for {expected:?}");
                    // Where the frame is, the colour it gives there.
                    let (left, top) = (u32::from(frame.0.0), u32::from(frame.0.1));
                    let inside = (x * 4).checked_sub(left).zip((y * 4).checked_sub(top));
                    let colour = inside
                        .filter(|&(x, y)| x < u32::from(frame.1.0) && y < u32::from(frame.1.1))
                        .map(|(x, y)| index(x as u16, y as u16))
                        .filter(|&index| index < 3);
                    match colour {
                        Some(index) => assert_eq!(
                            got,
                            opaque(QUARTERS[usize::from(index)]),
                            "{name} ({x}, {y})"
                        ),
                        None => assert_eq!(got[3], 0, "{name} ({x}, {y})"),
                    }
                }
            }
            let corner = pixel(&image, 0, 0)[3];
            assert_eq!(corner, if frame.0 == (0, 0) { 255 } else { 0 }, "{name}");
        }
    }
}

/// M6.1234: a GIF that says it has more rows than its data holds is read as far as the data goes, the rest
/// transparent. It was refused: this one at once, a file of 118 kB that says 65,535 rows after 140 megabytes ("image
/// truncated"; as a slide, after 490 in the media reader).
#[test]
fn a_gif_taller_than_its_data_is_read_as_far_as_it_goes() {
    let dir = TempDir::new("photo-gif-tall").unwrap();
    let mut bytes = gif((1920, 1080), ((0, 0), (1920, 1080)), false, |x, y| {
        ((x / 960 + y / 540) % 3) as u8
    });
    // The frame's descriptor, after the colour table and the extensions (GIF89a 18 to 23).
    let mut at = 13 + 3 * (2 << (bytes[10] & 7));
    while bytes[at] == 0x21 {
        at += 2;
        while bytes[at] != 0 {
            at += usize::from(bytes[at]) + 1;
        }
        at += 1;
    }
    assert_eq!(bytes[at], 0x2c);
    let rows = u16::MAX.to_le_bytes();
    // (The separator, where it is and its width, then its height.)
    bytes[at + 7..at + 9].copy_from_slice(&rows);
    let frame = file(&dir, "frame.gif", &bytes);
    bytes[8..10].copy_from_slice(&rows);
    let tall = file(&dir, "tall.gif", &bytes);
    assert!(bytes.len() < 200_000, "{}", bytes.len());
    assert_eq!(picture_size(&tall).unwrap(), (1920, 65_535));
    let red = opaque(QUARTERS[0]);
    let near =
        |got: [u8; 4], expected: [u8; 4]| got.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 2);
    // A thumbnail, a menu's picture and a slide.
    let thumbnail = small_picture(&tall, 256).unwrap();
    assert_eq!(thumbnail.height, 256);
    let menu = load_image(&tall).unwrap();
    assert_eq!((menu.width, menu.height), (240, LONGEST));
    let slide = reduced_picture(&tall, LARGE_PICTURE, |_| Some((60, 2048))).unwrap();
    assert_eq!(slide.size, (1920, 65_535));
    assert_eq!((slide.image.width, slide.image.height), (120, 4096));
    for image in [&thumbnail, &menu, &slide.image] {
        // The data's 1,080 rows at the top, and below them nothing.
        assert!(near(pixel(image, 0, 0), red), "{:?}", pixel(image, 0, 0));
        let bottom = pixel(image, image.width - 1, image.height - 1);
        assert_eq!(bottom[3], 0, "{bottom:?}");
        let rows = image.height * 1080 / 65_535;
        assert_eq!(pixel(image, 0, rows / 2)[3], 255, "{rows}");
        assert_eq!(pixel(image, 0, rows + 2)[3], 0, "{rows}");
    }
    // A frame longer than the screen is cut where the screen ends.
    let image = small_picture(&frame, 256).unwrap();
    assert_eq!((image.width, image.height), (256, 144));
    assert!(near(pixel(&image, 0, 0), red));
    assert_eq!(pixel(&image, 255, 143)[3], 255);
}

/// M6.1234: a large WebP is read whole in its own pixels and given smaller at once, as a slide or a menu's picture; one
/// of 48 megapixels took 330 megabytes.
#[test]
fn a_large_webp_is_given_smaller() {
    let dir = TempDir::new("photo-large-webp").unwrap();
    let (width, height) = (6000u32, 4000u32);
    let pixels = (0..height)
        .flat_map(|y| {
            (0..width).flat_map(move |x| {
                QUARTERS[usize::from(y >= height / 2) * 2 + usize::from(x >= width / 2)]
            })
        })
        .collect();
    let image = Image::from_u8(width, height, ChannelLayout::Rgb, pixels).unwrap();
    let path = file(&dir, "large.webp", &encoded(&image, Format::WebP));
    let picture = reduced_picture(&path, LARGE_PICTURE, |_| Some((1500, 1000))).unwrap();
    assert_eq!(picture.size, (width, height));
    assert_eq!((picture.image.width, picture.image.height), (1500, 1000));
    assert_quarters(&picture.image, QUARTERS.map(opaque), 0, "large.webp");
    assert!(!is_read(&path));
    let menu = load_image(&path).unwrap();
    assert_eq!((menu.width, menu.height), (3000, 2000));
    assert_quarters(&menu, QUARTERS.map(opaque), 0, "large.webp");
}

/// M6.1234: a WebP of more than 80 megapixels is refused before it is read: as much memory as one of 200 read whole at
/// four bytes a pixel (its reader takes up to ten).
#[test]
fn a_webp_too_large_to_read_whole_is_refused() {
    let dir = TempDir::new("photo-huge-webp").unwrap();
    // A lossless one's header (RFC 9649 3.2: the signature, the width and the height less one in 14 bits each).
    let webp = |width: u32, height: u32| {
        let bits = (width - 1) | (height - 1) << 14;
        let body = [&[0x2f][..], &bits.to_le_bytes(), &[0; 8]].concat();
        let chunk = [&b"VP8L"[..], &(body.len() as u32).to_le_bytes(), &body].concat();
        let size = (4 + chunk.len()) as u32;
        [&b"RIFF"[..], &size.to_le_bytes(), b"WEBP", &chunk].concat()
    };
    for (width, height, name) in [
        (10_000, 10_000, "square.webp"),
        (16_000, 6_000, "wide.webp"),
    ] {
        let path = file(&dir, name, &webp(width, height));
        let too_large = format!("{width} x {height} pixels is too large");
        for error in [
            small_picture(&path, 256).unwrap_err(),
            load_image(&path).unwrap_err(),
        ] {
            let error = error.to_string();
            assert!(
                error.contains(&too_large) && error.contains("80 megapixels"),
                "{error}"
            );
        }
        assert!(reduced_picture(&path, LARGE_PICTURE, |_| Some((100, 100))).is_none());
    }
}

/// An ISO base media box (ISO/IEC 14496-12 4.2), and one with a version and flags.
fn iso_box(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    [&(8 + body.len() as u32).to_be_bytes()[..], kind, body].concat()
}

fn full_box(kind: &[u8; 4], version: u8, body: &[u8]) -> Vec<u8> {
    iso_box(kind, &[&[version, 0, 0, 0][..], body].concat())
}

/// An AVIF picture (ISO/IEC 23008-12 6.6.2.3) of a grid of `rows` x `columns` tiles, each the picture of the AVIF file
/// `tile` (whose size is said to be `size`): item 1 that picture, item 2 the grid, which is shown.
fn avif_grid(tile: &[u8], size: (u32, u32), grid: (u32, u32)) -> Vec<u8> {
    avif_grid_with(tile, size, grid, &|boxes| boxes, &[])
}

/// [`avif_grid`] with the boxes of its `meta` (`hdlr`, `pitm`, `iloc`, `iinf`, `iref`, `iprp`) as `boxes` makes them.
fn avif_grid_with(
    tile: &[u8],
    size: (u32, u32),
    (rows, columns): (u32, u32),
    boxes: &dyn Fn(Vec<Vec<u8>>) -> Vec<Vec<u8>>,
    top: &[u8],
) -> Vec<u8> {
    // The tile's properties and data, as ffmpeg writes a picture: `ipco` holds `ispe`, `pixi`, `av1C` and `colr`, and
    // `iloc` (version 0, four-byte offsets and lengths) one extent.
    let found = |kind: &[u8]| tile.windows(4).position(|at| at == kind).unwrap() - 4;
    let whole = |at: usize| {
        &tile[at..at + u32::from_be_bytes(tile[at..at + 4].try_into().unwrap()) as usize]
    };
    let properties: Vec<u8> = [b"pixi", b"av1C", b"colr"]
        .iter()
        .flat_map(|kind| whole(found(*kind)).to_vec())
        .collect();
    let iloc = found(b"iloc");
    let extent =
        |at: usize| u32::from_be_bytes(tile[iloc + at..iloc + at + 4].try_into().unwrap()) as usize;
    let (offset, length) = (extent(22), extent(26));
    let data = &tile[offset..offset + length];
    let ispe = |(width, height): (u32, u32)| {
        full_box(
            b"ispe",
            0,
            &[width.to_be_bytes(), height.to_be_bytes()].concat(),
        )
    };
    let (width, height) = (size.0 * columns, size.1 * rows);
    let grid = [
        &[0, 1, (rows - 1) as u8, (columns - 1) as u8][..],
        &width.to_be_bytes(),
        &height.to_be_bytes(),
    ]
    .concat();
    let ipco = iso_box(
        b"ipco",
        &[ispe(size), properties, ispe((width, height))].concat(),
    );
    // Item 1: the tile's size, pixi, av1C (essential) and colr; item 2: the grid's size.
    let ipma = full_box(
        b"ipma",
        0,
        &[
            &2u32.to_be_bytes()[..],
            &[0, 1, 4, 1, 2, 0x83, 4],
            &[0, 2, 1, 5],
        ]
        .concat(),
    );
    let infe =
        |id: u8, kind: &[u8; 4]| full_box(b"infe", 2, &[&[0, id, 0, 0][..], kind, &[0]].concat());
    let iinf = full_box(
        b"iinf",
        0,
        &[&[0, 2][..], &infe(1, b"av01"), &infe(2, b"grid")].concat(),
    );
    let count = rows * columns;
    let references: Vec<u8> = (0..count).flat_map(|_| [0, 1]).collect();
    let dimg = iso_box(
        b"dimg",
        &[&[0, 2][..], &(count as u16).to_be_bytes(), &references].concat(),
    );
    let iref = full_box(b"iref", 0, &dimg);
    let meta = |base: u32| {
        let at = |more: usize| (base + more as u32).to_be_bytes();
        let items = [
            &[0, 1, 0, 0, 0, 1][..],
            &at(0),
            &(length as u32).to_be_bytes(),
        ]
        .concat();
        let grids = [
            &[0, 2, 0, 0, 0, 1][..],
            &at(length),
            &(grid.len() as u32).to_be_bytes(),
        ]
        .concat();
        let iloc = full_box(b"iloc", 0, &[&[0x44, 0, 0, 2][..], &items, &grids].concat());
        let hdlr = full_box(b"hdlr", 0, &[&[0; 4][..], b"pict", &[0; 13]].concat());
        let pitm = full_box(b"pitm", 0, &[0, 2]);
        full_box(
            b"meta",
            0,
            &boxes(vec![
                hdlr,
                pitm,
                iloc,
                iinf.clone(),
                iref.clone(),
                iso_box(b"iprp", &[ipco.clone(), ipma.clone()].concat()),
            ])
            .concat(),
        )
    };
    let ftyp = iso_box(b"ftyp", b"avif\0\0\0\0avifmif1miaf");
    let base = ftyp.len() + top.len() + meta(0).len() + 8;
    let mdat = iso_box(b"mdat", &[data, &grid].concat());
    [ftyp, top.to_vec(), meta(base as u32), mdat].concat()
}

/// M6.1517: a HEIF picture whose grid is made of more than 4,096 tiles is refused before it is decoded. One of 255 x 255
/// tiles, each the same one of 64 x 48 pixels (a file of 130 KB), was read for 108 seconds and took 6.9 GB, its
/// thumbnail in the command line 6 minutes. A grid of fewer is read.
#[test]
fn a_heif_picture_of_too_many_tiles_is_refused() {
    let dir = TempDir::new("photo-many-tiles").unwrap();
    let tile =
        std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/four_colours.avif"))
            .unwrap();
    let path = file(&dir, "four.avif", &avif_grid(&tile, (640, 480), (2, 2)));
    let picture = load_image(&path).unwrap();
    assert_eq!((picture.width, picture.height), (1280, 960));
    assert_eq!(picture_size(&path).unwrap(), (1280, 960));
    let small = small_picture(&path, 64).unwrap();
    assert_eq!((small.width, small.height), (64, 48));
    // 17 x 241: 15,424 x 816 pixels of tiles said to be of 64 x 48 (what they hold is not read).
    let path = file(&dir, "many.avif", &avif_grid(&tile, (64, 48), (17, 241)));
    for error in [
        small_picture(&path, 64).unwrap_err(),
        load_image(&path).unwrap_err(),
    ] {
        let error = error.to_string();
        assert!(error.contains("made of 4097 tiles is too large"), "{error}");
    }
    assert!(reduced_picture(&path, 0, |_| Some((100, 100))).is_none());
}

/// M6.1529: the tiles are counted however the headers hide them: an empty item reference box before the grid's, or 4,100
/// empty boxes before its references (at the file's top, in its `meta` box or in the item reference box). Each hid the
/// 4,097 tiles of [`a_heif_picture_of_too_many_tiles_is_refused`], which were read in 16 to 24 seconds (the reader looks
/// through all of them). A picture whose headers are of more than 16,384 boxes is refused; a grid of 4 tiles laid out
/// so is read.
#[test]
fn a_heif_picture_does_not_hide_its_tiles() {
    let dir = TempDir::new("photo-hidden-tiles").unwrap();
    let tile =
        std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/four_colours.avif"))
            .unwrap();
    let empty =
        |count: usize| -> Vec<u8> { (0..count).flat_map(|_| iso_box(b"free", &[])).collect() };
    type Boxes = Box<dyn Fn(Vec<Vec<u8>>) -> Vec<Vec<u8>>>;
    let free_in_meta = |count: usize| -> Boxes {
        Box::new(move |mut boxes: Vec<Vec<u8>>| {
            boxes.splice(4..4, (0..count).map(|_| iso_box(b"free", &[])));
            boxes
        })
    };
    let layouts: Vec<(&str, Boxes, Vec<u8>)> = vec![
        (
            "an empty item reference box first",
            Box::new(|mut boxes: Vec<Vec<u8>>| {
                boxes.insert(4, full_box(b"iref", 0, &[]));
                boxes
            }),
            Vec::new(),
        ),
        ("4,100 empty boxes in meta", free_in_meta(4100), Vec::new()),
        (
            "4,100 references before the grid's",
            Box::new(|mut boxes: Vec<Vec<u8>>| {
                let grid = boxes[4][12..].to_vec();
                let others = (0..4100).flat_map(|_| iso_box(b"cdsc", &[0, 1, 0, 0]));
                boxes[4] = full_box(b"iref", 0, &[others.collect(), grid].concat());
                boxes
            }),
            Vec::new(),
        ),
        (
            "4,100 empty boxes before meta",
            Box::new(|boxes| boxes),
            empty(4100),
        ),
    ];
    for (name, boxes, top) in &layouts {
        let path = file(
            &dir,
            "four.avif",
            &avif_grid_with(&tile, (640, 480), (2, 2), &**boxes, top),
        );
        let picture = load_image(&path).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_eq!((picture.width, picture.height), (1280, 960), "{name}");
        let path = file(
            &dir,
            "many.avif",
            &avif_grid_with(&tile, (64, 48), (17, 241), &**boxes, top),
        );
        for error in [
            small_picture(&path, 64).map(|_| ()).unwrap_err(),
            load_image(&path).map(|_| ()).unwrap_err(),
        ] {
            let error = error.to_string();
            assert!(
                error.contains("made of 4097 tiles is too large"),
                "{name}: {error}"
            );
        }
    }
    let path = file(
        &dir,
        "boxes.avif",
        &avif_grid_with(&tile, (640, 480), (2, 2), &*free_in_meta(16_400), &[]),
    );
    let error = load_image(&path).map(|_| ()).unwrap_err().to_string();
    assert!(
        error.contains("headers are of more than 16384 boxes"),
        "{error}"
    );
    assert!(reduced_picture(&path, 0, |_| Some((100, 100))).is_none());
}
