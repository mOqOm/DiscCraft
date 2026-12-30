//! M6.1672: a moving menu's play kept in the build's cache by what its encoder is given: how it codes the pictures and
//! the pictures themselves, one after another. The cache found a play only under a name made of the whole project
//! ([`super::motion_cache_key`]), so that any edit (a chapter added to a title, a timeline renamed, another menu changed,
//! the project's folder moved, the black of a timeline of sound alone made again) made the next build encode every moving
//! menu again (20 seconds of a 720p menu: 35 to 40 seconds a build). A play is now kept under the name of what it is made
//! of, and the project's name only points to it: when the project's name is another, the pictures are drawn (without
//! encoding them) and a play of the same pictures coded the same way is taken. As the pictures are what the encoder takes,
//! nothing that changes them can be left out of the name, whatever it is drawn from; how they are coded is the encoder's
//! settings as it is given them, all of them in their words.
//!
//! A play's files are named `<prefix><probe>-<whole>`: `probe` of how it is coded, how many pictures it has and its first
//! picture drawn (which every build draws anyway), `whole` of how it is coded and every picture. The pictures are drawn to
//! find `whole` only when the cache holds a play of the same `probe`: an edit of the menu itself (its first picture is
//! another) is encoded at once, as before.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

use disccraft_mpeg2venc::Frame420;

/// The most entries of the cache's folder looked at for plays of a probe.
const MOST_ENTRIES: usize = 1_000_000;
/// The longest pointer file read, bytes.
const POINTER_MOST: u64 = 64;

/// What the encoder of a play is given, as far as it has been given it.
#[derive(Clone)]
pub(super) struct MadeOf {
    hasher: DefaultHasher,
    pictures: u64,
}

impl MadeOf {
    /// Before the first picture, of a play coded as `coding` says.
    pub(super) fn new(coding: &str) -> Self {
        let mut hasher = DefaultHasher::new();
        coding.hash(&mut hasher);
        Self {
            hasher,
            pictures: 0,
        }
    }

    /// The next picture, by its hash ([`picture_420`], [`picture_rgb`]).
    pub(super) fn add(&mut self, picture: u64) {
        picture.hash(&mut self.hasher);
        self.pictures = self.pictures.saturating_add(1);
    }

    /// How many pictures it has been given.
    pub(super) fn pictures(&self) -> u64 {
        self.pictures
    }

    /// The hash of all it has been given.
    pub(super) fn whole(&self) -> u64 {
        let mut hasher = self.hasher.clone();
        self.pictures.hash(&mut hasher);
        hasher.finish()
    }
}

/// The hash of a picture as a DVD's encoder takes it.
pub(super) fn picture_420(frame: &Frame420) -> u64 {
    let mut hasher = DefaultHasher::new();
    (frame.width, frame.height).hash(&mut hasher);
    frame.y.hash(&mut hasher);
    frame.cb.hash(&mut hasher);
    frame.cr.hash(&mut hasher);
    hasher.finish()
}

/// The hash of a picture as an HD Blu-ray disc's encoder takes it: its pixels (RGB24).
pub(super) fn picture_rgb(rgb: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    rgb.hash(&mut hasher);
    hasher.finish()
}

/// The name of a play by what it is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Made {
    /// Of how it is coded, how many pictures it has, and its first picture drawn.
    pub(super) probe: u64,
    /// Of how it is coded and all its pictures.
    pub(super) whole: u64,
}

impl Made {
    /// The name of its files (without their extension) after `prefix`.
    pub(super) fn name(self, prefix: &str) -> String {
        format!("{prefix}{:016x}-{:016x}", self.probe, self.whole)
    }

    /// The name written in a pointer file.
    fn text(self) -> String {
        format!("{:016x}-{:016x}", self.probe, self.whole)
    }

    /// The name `text` (as [`Made::text`] writes it); `None` when it is not one.
    fn of_text(text: &str) -> Option<Self> {
        let (probe, whole) = text.trim().split_once('-')?;
        let hex = |part: &str| {
            (part.len() == 16)
                .then(|| u64::from_str_radix(part, 16).ok())
                .flatten()
        };
        Some(Self {
            probe: hex(probe)?,
            whole: hex(whole)?,
        })
    }
}

/// The probe of a play coded as `coding` of `pictures` pictures, the first of which drawn is `first` (RGB24): what is
/// known before its pictures are drawn.
pub(super) fn probe(coding: &str, pictures: u64, first: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    coding.hash(&mut hasher);
    pictures.hash(&mut hasher);
    picture_rgb(first).hash(&mut hasher);
    hasher.finish()
}

/// The `whole` of the plays of `probe` kept in `cache_dir` under `prefix`, whose marker (`.ok`) is there.
pub(super) fn kept_of(cache_dir: &Path, prefix: &str, probe: u64) -> Vec<u64> {
    let start = format!("{prefix}{probe:016x}-");
    let Ok(entries) = std::fs::read_dir(cache_dir) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .take(MOST_ENTRIES)
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let whole = name.strip_prefix(&start)?.strip_suffix(".ok")?;
            (whole.len() == 16)
                .then(|| u64::from_str_radix(whole, 16).ok())
                .flatten()
        })
        .collect()
}

/// The play the pointer file `path` points to; `None` when there is none, or it is not one.
pub(super) fn pointed_to(path: &Path) -> Option<Made> {
    let metadata = std::fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > POINTER_MOST {
        return None;
    }
    Made::of_text(&std::fs::read_to_string(path).ok()?)
}

/// Writes the pointer file `path` to the play `made`: written whole under another name first. (A pointer that cannot be
/// written only means that the next build draws the pictures again to find the play.)
pub(super) fn point(path: &Path, made: Made) {
    if pointed_to(path) == Some(made) {
        return;
    }
    let mut part = path.as_os_str().to_owned();
    part.push(format!(".{}.part", crate::prepare::part_tag()));
    let part = PathBuf::from(part);
    if std::fs::write(&part, made.text()).is_err()
        || disccraft_project::finish_file(&part, path).is_err()
    {
        let _ = std::fs::remove_file(&part);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use disccraft_test_support::TempDir;
    use std::error::Error;

    /// A name is read back as it is written, and what is not one is not taken for one.
    #[test]
    fn a_pointer_is_read_as_it_is_written() -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new("motion-made-pointer")?;
        let path = dir.join("motion-0123456789abcdef.made");
        let made = Made {
            probe: 0x0123_4567_89ab_cdef,
            whole: u64::MAX,
        };
        point(&path, made);
        assert_eq!(pointed_to(&path), Some(made));
        assert_eq!(
            made.name("motion-"),
            "motion-0123456789abcdef-ffffffffffffffff"
        );
        for wrong in [
            "",
            "-",
            "0123-4567",
            "0123456789abcdef-",
            "0123456789abcdeg-ffffffffffffffff",
        ] {
            std::fs::write(&path, wrong)?;
            assert_eq!(pointed_to(&path), None, "{wrong:?}");
        }
        std::fs::write(&path, "0".repeat(100))?;
        assert_eq!(pointed_to(&path), None);
        // The plays of a probe, by their markers.
        for name in [
            "motion-0123456789abcdef-0000000000000001.ok",
            "motion-0123456789abcdef-0000000000000002.m2v",
            "motion-0123456789abcdef-zz.ok",
            "motion-hd-0123456789abcdef-0000000000000003.ok",
            "motion-1123456789abcdef-0000000000000004.ok",
        ] {
            std::fs::write(dir.join(name), b"ok")?;
        }
        assert_eq!(kept_of(&dir, "motion-", made.probe), vec![1]);
        assert_eq!(kept_of(&dir, "motion-hd-", made.probe), vec![3]);
        Ok(())
    }

    /// What is given makes the hash: the same pictures in the same order coded the same way, the same.
    #[test]
    fn a_play_is_named_after_what_it_is_made_of() {
        let made = |coding: &str, pictures: &[u64]| {
            let mut made = MadeOf::new(coding);
            pictures.iter().for_each(|&picture| made.add(picture));
            made.whole()
        };
        assert_eq!(made("a", &[1, 2]), made("a", &[1, 2]));
        assert_ne!(made("a", &[1, 2]), made("b", &[1, 2]));
        assert_ne!(made("a", &[1, 2]), made("a", &[2, 1]));
        assert_ne!(made("a", &[1, 2]), made("a", &[1, 2, 2]));
        assert_ne!(picture_rgb(&[0, 0, 0]), picture_rgb(&[0, 0, 1]));
        let frame = Frame420 {
            width: 2,
            height: 2,
            y: vec![16; 4],
            cb: vec![128],
            cr: vec![128],
        };
        let mut other = frame.clone();
        other.cr[0] = 127;
        assert_ne!(picture_420(&frame), picture_420(&other));
    }

    /// How a play is coded comes into its name as the words of the encoder's settings, which name every one of them: a
    /// setting added to either encoder's is a field to list here (the lists fail to build without it), and its words
    /// must say it.
    #[test]
    fn the_words_of_how_a_play_is_coded_name_every_setting() -> Result<(), Box<dyn Error>> {
        use disccraft_transcode::TranscodeOptions;
        use disccraft_transcode::hd::{HdOptions, HdPreset};
        let dvd = TranscodeOptions::default();
        let TranscodeOptions {
            standard: _,
            video_bitrate: _,
            max_bitrate: _,
            wide: _,
            gop_starts: _,
            mode: _,
            film: _,
            quality: _,
            rendering: _,
            scan_file: _,
            made_fields: _,
            gop: _,
            min_bitrate: _,
            field_order: _,
            held_to: _,
        } = &dvd;
        let names = [
            "standard",
            "video_bitrate",
            "max_bitrate",
            "wide",
            "gop_starts",
            "mode",
            "film",
            "quality",
            "rendering",
            "scan_file",
            "made_fields",
            "gop",
            "min_bitrate",
            "field_order",
            "held_to",
        ];
        let words = format!("{dvd:?}");
        for name in names {
            assert!(words.contains(&format!("{name}: ")), "{name} in {words}");
        }
        let settings = disccraft_project::DiscSettings {
            kind: disccraft_project::DiscKind::BluRay,
            bd_video: disccraft_project::BdVideo::Hd720p23,
            ..disccraft_project::DiscSettings::default()
        };
        let hd = crate::hd_menu_options(&settings).ok_or("no HD menus")?;
        let HdOptions {
            width: _,
            height: _,
            fps_num: _,
            fps_den: _,
            target_kbps: _,
            max_kbps: _,
            codec: _,
            quality: _,
            rendering: _,
            mode: _,
            interlaced: _,
            wide: _,
            preset:
                HdPreset {
                    gop: _,
                    min_kbps: _,
                    field_top_first: _,
                },
        } = &hd;
        let names = [
            "width",
            "height",
            "fps_num",
            "fps_den",
            "target_kbps",
            "max_kbps",
            "codec",
            "quality",
            "rendering",
            "mode",
            "interlaced",
            "wide",
            "preset",
            "gop",
            "min_kbps",
            "field_top_first",
        ];
        let words = format!("{hd:?}");
        for name in names {
            assert!(words.contains(&format!("{name}: ")), "{name} in {words}");
        }
        Ok(())
    }
}
