//! The pixel aspect ratio a file's pictures are taken to have when the project says so (Encore's Interpret
//! Footage: "Specify pixel aspect ratio"), instead of what the file says.
//!
//! As with the chosen compositions (`crate::session`), the engine and a build pass the project's choices here, so
//! that every use of a file (its pictures in the Monitor, whether it is 16:9, a transcode) sees them the same way.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::TranscodeError;

/// The files with a pixel aspect ratio of the project's choosing (by full path): width over height of a pixel.
static CHOSEN: Mutex<Vec<(PathBuf, (u32, u32))>> = Mutex::new(Vec::new());

/// Says which files' pictures have a pixel aspect ratio other than their own. The list replaces the one before.
pub fn set_pixel_aspects(chosen: Vec<(PathBuf, (u32, u32))>) {
    let chosen = chosen
        .into_iter()
        .filter(|(_, (width, height))| *width > 0 && *height > 0)
        .map(|(path, aspect)| (std::path::absolute(&path).unwrap_or(path), aspect))
        .collect();
    *CHOSEN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = chosen;
}

/// The pixel aspect ratio chosen for the file at `path`, if one is.
#[must_use]
pub fn chosen_pixel_aspect(path: &Path) -> Option<(u32, u32)> {
    let chosen = CHOSEN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if chosen.is_empty() {
        return None;
    }
    let absolute = std::path::absolute(path).ok();
    let path = absolute.as_deref().unwrap_or(path);
    chosen
        .iter()
        .find(|(file, _)| file == path)
        .map(|(_, aspect)| *aspect)
}

/// The pixel aspect ratio the still `path` is taken to have when the project chose none: what the media reader read
/// from it (`read`), else what its file says ([`disccraft_photo::pixel_aspect`]: a PNG's `pHYs`, a Photoshop
/// document's pixel aspect ratio), else square, whatever its size. M6.1282: Encore CS6 takes a still so: a 720 x 480
/// PNG that says nothing, or square pixels, is a picture of 3:2 on a 4:3 DVD (720 x 436 between bars) and on its menus,
/// though its Interpret Footage names "SD NTSC (0.9091)"; one that says 10:11 fills the frame, one that says 40:33 is
/// 16:9. M6.320 had given every still of a DVD frame's size SD pixels, and the reader leaves a PNG's `pHYs` out.
#[must_use]
pub fn still_own_aspect(path: &Path, read: (u32, u32)) -> (u32, u32) {
    if read.0 > 0 && read.1 > 0 && read != (1, 1) {
        read
    } else {
        disccraft_photo::pixel_aspect(path).unwrap_or((1, 1))
    }
}

/// The pixel aspect ratio the still `input` has of its own (what its file says, else square), whatever is chosen for
/// it.
///
/// # Errors
///
/// When the file cannot be opened as a picture.
pub fn still_pixel_aspect(input: &Path) -> Result<(u32, u32), TranscodeError> {
    let source = crate::source::Source::open(input)?;
    let video = source
        .info()
        .video
        .as_ref()
        .ok_or_else(|| TranscodeError::Unsupported("not a picture".to_string()))?;
    Ok(still_own_aspect(input, video.par))
}

/// The pixel aspect ratio the video file `input` says its pictures have (width over height of a pixel; square
/// when it says none), whatever is chosen for it.
///
/// # Errors
///
/// When the file cannot be opened as video.
pub fn pixel_aspect(input: &Path) -> Result<(u32, u32), TranscodeError> {
    let source = crate::source::Source::open(input)?;
    let aspect = source
        .info()
        .video
        .as_ref()
        .map_or((1, 1), |video| video.par);
    Ok(if aspect.0 == 0 || aspect.1 == 0 {
        (1, 1)
    } else {
        aspect
    })
}

/// M6.1385: whether pictures of the video at `input` may have been drawn with pixels not their own: those of another
/// size than its first ones (M6.994, an HD part of a recording after an SD one) were drawn with the pixels its file
/// says, when not square. The conversions' caches make them again (also of those whose other pictures are of the same
/// size, which did not change: they are made once more).
#[must_use]
pub fn drew_others_with_its_pixels(input: &Path) -> bool {
    // (M6.1674: its pixels first: that its pictures change is looked for through all of its key pictures.)
    remembered_pixel_aspect(input).is_some_and(|par| par.0 != par.1)
        && !crate::other_kinds(input).is_empty()
}

/// M6.1722: [`pixel_aspect`] of `input`, remembered with the file ([`crate::media_cache::fact`]). The keys of a Blu-ray's
/// encodes ask it of each video ([`drew_others_with_its_pixels`]), and each time it opened the file, once the files were
/// more than the program keeps open: of the window's transcode status after each edit, a third of the time of 300 videos of
/// an HD Blu-ray, each in a title of its own, in a test build.
fn remembered_pixel_aspect(input: &Path) -> Option<(u32, u32)> {
    const FACT: &str = "pixel aspect";
    let known = crate::media_cache::fact(FACT, input).or_else(|| {
        let (num, den) = pixel_aspect(input).ok()?;
        let told = format!("{num} {den}");
        crate::media_cache::remember(FACT, input, &told);
        Some(told)
    })?;
    let (num, den) = known.split_once(' ')?;
    Some((num.parse().ok()?, den.parse().ok()?))
}

/// M6.836: whether the pictures of the video at `input` were drawn too narrow on a disc of `standard`, on a title that is
/// 16:9 when `wide`: those that stand between black bars at their left and right there. The conversions' caches make them
/// again. The file's own shape is remembered.
#[must_use]
pub fn was_drawn_narrow(input: &Path, standard: crate::Standard, wide: bool) -> bool {
    picture_shape(input)
        .is_some_and(|(size, par)| crate::picture::was_drawn_narrow(size, par, (standard, wide)))
}

/// M6.1279: whether the pictures of the video at `input` go elsewhere on a disc of `standard`, on a title that is 16:9
/// when `wide`, now that a picture lies in the middle [`crate::ACTIVE_WIDTH`] of the frame's 720 pixels: they were drawn
/// over all of them (or between bars of the old size). The conversions' caches make them again.
#[must_use]
pub fn moved_by_the_active_width(input: &Path, standard: crate::Standard, wide: bool) -> bool {
    picture_shape(input).is_some_and(|(size, par)| {
        crate::picture::moved_by_the_active_width(size, par, (standard, wide))
    })
}

/// M6.1316: whether the pictures of the video at `input` go elsewhere on an SD Blu-ray's H.264 of `standard`, on a title
/// that is 16:9 when `wide`, now that a picture lies in the middle of the frame as on a DVD: they were fitted into all
/// 720 pixels. The encodes' caches make them again.
#[must_use]
pub fn moved_on_an_sd_blu_ray(input: &Path, standard: crate::Standard, wide: bool) -> bool {
    picture_shape(input)
        .is_some_and(|(size, par)| crate::hd::sd_picture_moved(size, par, (standard, wide)))
}

/// M6.1307: whether the pictures of the video at `input` lie otherwise on a DVD of `standard`, on a title that is 16:9 when
/// `wide`, now that their width is to the nearest two pixels (a 4:3 one on a PAL disc 702 wide from pixel 9, 704 from
/// pixel 8 before). The conversions' caches make them again.
#[must_use]
pub fn placed_in_twos(input: &Path, standard: crate::Standard, wide: bool) -> bool {
    picture_shape(input)
        .is_some_and(|(size, par)| crate::picture::placed_in_twos(size, par, (standard, wide)))
}

/// M6.951: whether the pictures of the video at `input` are made another size for a disc of `standard`, on a title that is
/// 16:9 when `wide`. Without "Use Maximum Render Quality" those came out a little dark: the conversions' caches make them
/// again.
#[must_use]
pub fn is_resized(input: &Path, standard: crate::Standard, wide: bool) -> bool {
    picture_shape(input)
        .is_some_and(|(size, par)| crate::picture::is_resized(size, par, (standard, wide)))
}

/// The width and height of the pictures of the video at `input`, as it is turned.
#[must_use]
pub fn picture_size(input: &Path) -> Option<(u32, u32)> {
    picture_shape(input).map(|(size, _)| size)
}

/// M6.1297: the pixels Encore CS6's Interpret Footage names an asset's own ("Use the Asset's Pixel Aspect Ratio: …"),
/// which is not always the shape the pictures are drawn at. It knows three: square pixels, those of standard definition
/// at 4:3 and those of standard definition at 16:9, named for the project's standard (SD NTSC (0.9091), SD NTSC
/// Widescreen (1.2121), or PAL's).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NamedPixels {
    /// Square Pixels (1.0).
    Square,
    /// SD NTSC (0.9091) or SD PAL (1.0940).
    Standard,
    /// SD NTSC Widescreen (1.2121) or SD PAL Widescreen (1.4587).
    Wide,
}

/// M6.1297: what Encore CS6's Interpret Footage names the pixels of the asset at `input` (a still when `still`), as
/// measured in the VM (docs/encore-behavior.md 9.62).
///
/// - A still by what its file states ([`disccraft_photo::stated_pixel_aspect`]: a PNG's `pHYs`, a Photoshop document's
///   resource 1064; a JPEG's density is not taken), between bounds (open at both ends): above 0.89 and below 0.91 or
///   above 1.05 and below 1.10 is standard definition, above 1.19 and below 1.22 or above 1.40 and below 1.46 is 16:9,
///   anything else (nothing, 1:1, 4:3, 2:1) square. One of a DVD frame's size (704 or 720 by 480 or 576) named square is
///   standard definition: a 720 x 480 PNG that says nothing is named SD NTSC (0.9091), though drawn of square pixels.
/// - MPEG-1 and MPEG-2 video, square whatever it says.
/// - Other video by the pixels its file states: square for 1:1, 4:3, 3:2 and 2:1 (HD's), else by the picture's shape
///   over its whole width: below 1.58 standard definition, from 1.58 16:9 (640 x 480 at 13:11, 1.576, is standard
///   definition; at 32:27, 1.580, 16:9; 1920 x 1080 at 10:11 is 16:9).
///
/// # Errors
///
/// When the file cannot be opened as a picture or video.
pub fn named_pixels(input: &Path, still: bool) -> Result<NamedPixels, TranscodeError> {
    let source = crate::source::Source::open(input)?;
    let video = source
        .info()
        .video
        .as_ref()
        .ok_or_else(|| TranscodeError::Unsupported("no pictures".to_string()))?;
    let size = (video.width, video.height);
    Ok(if still {
        named_still(size, disccraft_photo::stated_pixel_aspect(input))
    } else {
        let mpeg = video.codec.starts_with("MPEG-1") || video.codec.starts_with("MPEG-2");
        named_video(size, video.par, mpeg)
    })
}

/// [`named_pixels`] of a still of `size` whose file states `stated`.
fn named_still((width, height): (u32, u32), stated: Option<(u32, u32)>) -> NamedPixels {
    let named = stated.map_or(NamedPixels::Square, |(num, den)| {
        let value = f64::from(num) / f64::from(den.max(1));
        let within = |low: f64, high: f64| low < value && value < high;
        if within(0.89, 0.91) || within(1.05, 1.10) {
            NamedPixels::Standard
        } else if within(1.19, 1.22) || within(1.40, 1.46) {
            NamedPixels::Wide
        } else {
            NamedPixels::Square
        }
    });
    let frame = matches!(width, 704 | 720) && matches!(height, 480 | 576);
    if frame && named == NamedPixels::Square {
        NamedPixels::Standard
    } else {
        named
    }
}

/// [`named_pixels`] of video of `size` whose file states `par`, MPEG-1 or MPEG-2 video when `mpeg`.
fn named_video((width, height): (u32, u32), (num, den): (u32, u32), mpeg: bool) -> NamedPixels {
    let shape = (u64::from(num), u64::from(den));
    let square = [(1, 1), (4, 3), (3, 2), (2, 1)]
        .iter()
        .any(|&(a, b)| shape.0 * b == shape.1 * a);
    if mpeg || num == 0 || den == 0 || height == 0 || square {
        return NamedPixels::Square;
    }
    // width · num / (height · den) ≥ 1.58, in whole numbers.
    let wide =
        u128::from(width) * u128::from(num) * 100 >= u128::from(height) * u128::from(den) * 158;
    if wide {
        NamedPixels::Wide
    } else {
        NamedPixels::Standard
    }
}

/// The size of the pictures of the video at `input` and the shape of their pixels: the chosen one, else the file's own
/// (remembered).
fn picture_shape(input: &Path) -> Option<((u32, u32), (u32, u32))> {
    const FACT: &str = "picture shape";
    let known = crate::media_cache::fact(FACT, input).or_else(|| {
        let source = crate::source::Source::open(input).ok()?;
        let ((width, height), par) = source.own_shape()?;
        let shape = format!("{width} {height} {} {}", par.0, par.1);
        crate::media_cache::remember(FACT, input, &shape);
        Some(shape)
    })?;
    let numbers: Vec<u32> = known
        .split(' ')
        .filter_map(|number| number.parse().ok())
        .collect();
    let &[width, height, num, den] = numbers.as_slice() else {
        return None;
    };
    let par = chosen_pixel_aspect(input).unwrap_or((num, den));
    Some(((width, height), par))
}

#[cfg(test)]
mod tests {
    use super::{
        NamedPixels, chosen_pixel_aspect, named_still, named_video, set_pixel_aspects,
        still_own_aspect,
    };
    use std::path::Path;

    /// M6.1722: what a video's pixels are is remembered with the file as it is (each key of a Blu-ray's encodes of it opened
    /// it again), not of a file that does not open, and is asked again of the file that takes its place.
    #[test]
    fn a_videos_pixels_are_remembered_with_the_file_as_it_is() {
        let dir = disccraft_test_support::TempDir::new("pixels-remembered").unwrap();
        let (video, broken) = (dir.join("video.m2v"), dir.join("broken.m2v"));
        disccraft_test_support::made::video(&video).unwrap();
        std::fs::write(&broken, b"not a video").unwrap();
        let known = |path: &Path| crate::media_cache::fact("pixel aspect", path);
        let asked = [&video, &broken].map(|path| super::drew_others_with_its_pixels(path));
        let kept = [&video, &broken].map(|path| known(path).is_some());
        std::fs::write(&video, b"another file in its place").unwrap();
        assert_eq!(
            (asked, kept, known(&video)),
            ([false, false], [true, false], None)
        );
    }

    /// M6.1297: Encore CS6's Interpret Footage names stills' pixels by what the file states (PNG `pHYs`, PSD resource
    /// 1064), between bounds open at both ends, and those of a DVD frame's size that it would name square as standard
    /// definition's. All measured in the VM (NTSC DVD project; PNG, and PSD alike).
    #[test]
    fn a_stills_pixels_are_named_as_encore_names_them() {
        use NamedPixels::{Square as Q, Standard as S, Wide as W};
        let not_a_frame: [(Option<(u32, u32)>, NamedPixels); 51] = [
            (None, Q),
            (Some((1, 1)), Q),
            (Some((10, 11)), S),
            (Some((40, 33)), W),
            (Some((128, 117)), S),
            (Some((512, 351)), W),
            (Some((4, 3)), Q),
            (Some((2, 1)), Q),
            (Some((1, 2)), Q),
            (Some((3, 4)), Q),
            (Some((8, 9)), Q),
            (Some((9, 10)), S),
            (Some((19, 20)), Q),
            (Some((21, 20)), Q),
            (Some((12, 11)), S),
            (Some((59, 54)), S),
            (Some((16, 15)), S),
            (Some((11, 10)), Q),
            (Some((32, 27)), Q),
            (Some((6, 5)), W),
            (Some((5, 4)), Q),
            (Some((13, 10)), Q),
            (Some((7, 5)), Q),
            (Some((118, 81)), W),
            (Some((3, 2)), Q),
            (Some((64, 45)), W),
            // The bounds, in ten-thousandths.
            (Some((8899, 10000)), Q),
            (Some((8900, 10000)), Q),
            (Some((8920, 10000)), S),
            (Some((9099, 10000)), S),
            (Some((9100, 10000)), Q),
            (Some((9135, 10000)), Q),
            (Some((10500, 10000)), Q),
            (Some((10599, 10000)), S),
            (Some((10875, 10000)), S),
            (Some((10999, 10000)), S),
            (Some((11000, 10000)), Q),
            (Some((11899, 10000)), Q),
            (Some((11900, 10000)), Q),
            (Some((11975, 10000)), W),
            (Some((12160, 10000)), W),
            (Some((12199, 10000)), W),
            (Some((12200, 10000)), Q),
            (Some((14000, 10000)), Q),
            (Some((14099, 10000)), W),
            (Some((14530, 10000)), W),
            (Some((14599, 10000)), W),
            (Some((14600, 10000)), Q),
            (Some((14630, 10000)), Q),
            (Some((12250, 10000)), Q),
            (Some((10620, 10000)), S),
        ];
        for size in [
            (640, 480),
            (720, 486),
            (768, 576),
            (1440, 1080),
            (1920, 1080),
            (500, 300),
        ] {
            for (stated, named) in not_a_frame {
                assert_eq!(named_still(size, stated), named, "{size:?} {stated:?}");
            }
        }
        // A DVD frame's size: standard definition unless 16:9.
        for size in [(720, 480), (720, 576), (704, 480), (704, 576)] {
            for (stated, named) in not_a_frame {
                let named = if named == W { W } else { S };
                assert_eq!(named_still(size, stated), named, "{size:?} {stated:?}");
            }
        }
    }

    /// M6.1297: Encore CS6's Interpret Footage names video's pixels square for MPEG-2 (elementary and program streams,
    /// whatever their aspect ratio) and for 1:1, 4:3, 3:2 and 2:1, else standard definition's below a picture of 1.58 and
    /// 16:9's from it. Measured in the VM with H.264 (MP4), DV and uncompressed AVI and MPEG-2.
    #[test]
    fn a_videos_pixels_are_named_as_encore_names_them() {
        use NamedPixels::{Square as Q, Standard as S, Wide as W};
        let measured: [((u32, u32), (u32, u32), bool, NamedPixels); 52] = [
            // MPEG-2: 4:3, 16:9 and square, NTSC, PAL and HD.
            ((720, 480), (8, 9), true, Q),
            ((720, 480), (32, 27), true, Q),
            ((720, 480), (1, 1), true, Q),
            ((720, 576), (16, 15), true, Q),
            ((720, 576), (64, 45), true, Q),
            ((1440, 1080), (4, 3), true, Q),
            ((1920, 1080), (1, 1), true, Q),
            // Uncompressed AVI, H.264.
            ((640, 480), (1, 1), false, Q),
            ((720, 480), (1, 1), false, Q),
            ((1280, 720), (1, 1), false, Q),
            ((720, 480), (10, 11), false, S),
            ((720, 480), (8, 9), false, S),
            ((720, 480), (40, 33), false, W),
            ((720, 480), (32, 27), false, W),
            ((720, 480), (12, 11), false, W),
            ((720, 480), (59, 54), false, W),
            ((720, 480), (16, 11), false, W),
            ((720, 480), (4, 3), false, Q),
            ((720, 480), (3, 2), false, Q),
            ((720, 480), (21, 20), false, S),
            ((720, 480), (61, 57), false, W),
            ((720, 480), (18, 17), false, W),
            ((720, 480), (19, 18), false, W),
            ((720, 480), (37, 35), false, W),
            ((720, 480), (53, 50), false, W),
            ((720, 576), (16, 15), false, S),
            ((720, 576), (12, 11), false, S),
            ((720, 576), (59, 54), false, S),
            ((720, 576), (64, 45), false, W),
            ((1440, 1080), (4, 3), false, Q),
            ((1280, 720), (40, 33), false, W),
            ((1920, 1080), (10, 11), false, W),
            ((640, 480), (10, 11), false, S),
            ((640, 480), (12, 11), false, S),
            ((640, 480), (19, 20), false, S),
            ((640, 480), (21, 20), false, S),
            ((640, 480), (87, 80), false, S),
            ((640, 480), (9, 8), false, S),
            ((640, 480), (93, 80), false, S),
            ((640, 480), (7, 6), false, S),
            ((640, 480), (13, 11), false, S),
            ((640, 480), (32, 27), false, W),
            ((640, 480), (63, 53), false, W),
            ((640, 480), (6, 5), false, W),
            ((640, 480), (97, 73), false, W),
            ((640, 480), (76, 51), false, W),
            ((640, 480), (77, 51), false, W),
            ((640, 480), (11, 5), false, W),
            ((640, 480), (4, 3), false, Q),
            ((640, 480), (3, 2), false, Q),
            ((640, 480), (2, 1), false, Q),
            ((640, 480), (99, 50), false, W),
        ];
        for (size, par, mpeg, named) in measured {
            assert_eq!(
                named_video(size, par, mpeg),
                named,
                "{size:?} {par:?} {mpeg}"
            );
        }
        // What no file has.
        assert_eq!(named_video((720, 480), (0, 1), false), Q);
        assert_eq!(named_video((720, 0), (10, 11), false), Q);
    }

    /// M6.1282: a still whose file says nothing has square pixels, whatever its size (M6.320 gave one of a DVD frame's
    /// size SD pixels); what the reader read of it stays.
    #[test]
    fn a_still_that_says_nothing_has_square_pixels() {
        let none = Path::new("no such picture.png");
        assert_eq!(still_own_aspect(none, (1, 1)), (1, 1));
        assert_eq!(still_own_aspect(none, (0, 1)), (1, 1));
        assert_eq!(still_own_aspect(none, (40, 33)), (40, 33));
    }

    #[test]
    fn a_chosen_aspect_is_found_by_the_files_full_path() {
        // (One test owns the list: it is the process's.)
        assert_eq!(chosen_pixel_aspect(Path::new("clip.mp4")), None);
        set_pixel_aspects(vec![
            ("clip.mp4".into(), (40, 33)),
            ("bad.mp4".into(), (0, 1)),
        ]);
        let full = std::path::absolute("clip.mp4").unwrap_or_default();
        assert_eq!(chosen_pixel_aspect(&full), Some((40, 33)));
        assert_eq!(chosen_pixel_aspect(Path::new("clip.mp4")), Some((40, 33)));
        assert_eq!(chosen_pixel_aspect(Path::new("other.mp4")), None);
        assert_eq!(chosen_pixel_aspect(Path::new("bad.mp4")), None);
        set_pixel_aspects(Vec::new());
        assert_eq!(chosen_pixel_aspect(&full), None);
    }
}
