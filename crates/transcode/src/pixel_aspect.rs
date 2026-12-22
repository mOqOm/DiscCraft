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
    use super::{chosen_pixel_aspect, set_pixel_aspects, still_own_aspect};
    use std::path::Path;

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
