//! M6.1700: the pictures the Blu-ray build encodes beside the clips of an HD title that go on the disc as they are, for each
//! to end at the picture nearest its end on the timeline (the build's pictures of each clip, M6.810, and the room of one
//! that goes on as it is, M6.1165), which the estimate did not count. A clip of 23.976 pictures a second on a timeline of
//! 29.97 frames ends a picture short of its place every two or three joins, and has a picture encoded after its own:
//! twenty clips of a minute of 1080p23.976 H.264 made a BD-25 6.04 MB larger than its estimate (a picture of 735,105 bytes
//! for each of eight joins), ten 3.0 MB.
//!
//! What such a picture takes was measured on the encoder that makes it (software and hardware made the same; noise, which
//! takes the most): a key picture of H.264 coded alone at the rate the build gives it (the title's target, up to half again
//! the clip's own rate, no more than 30 Mbit/s or the target), of 1920 x 1080 442,415 bytes at 12 Mbit/s, 513,632 at 15.05,
//! 528,086 at 18.82, 615,775 at 24.11, 728,217 at 29.22 and 735,105 at 30 (23.976 pictures a second); of 1280 x 720 580,591
//! at 30 Mbit/s at 23.976 and 303,753 at 59.94. [`PutIn::bytes`] counts 0.13 bytes a pixel and 0.4 bytes for each bit the
//! rate gives a picture, a little more than each of them. MPEG-2 of a progressive title shows its last picture again
//! (M6.1173): 834 bytes of 1920 x 1080. Clips of 1080i (29.97 frames on a timeline of as many; MPEG-2 and H.264) had none:
//! their length is their pictures'.

use std::path::{Path, PathBuf};

use disccraft_project::{ClipTrim, Project, Timeline};

use crate::BdVideoFormat;

/// The bytes of a picture of MPEG-2 shown again ([`PutIn`]): 834 were measured of 1920 x 1080.
const AGAIN_BYTES: u64 = 1_024;

/// The most a picture encoded beside a clip that goes on the disc as it is is given, kilobits a second, unless the title's
/// target is more (`disccraft_bd`'s `MOST_BESIDE_KBPS`).
const MOST_BESIDE_KBPS: u32 = 30_000;

/// What a picture encoded alone takes of a pixel, hundredths of bytes, and of what its rate gives a picture, tenths of
/// bytes a bit ([`PutIn::bytes`]).
const PIXEL_HUNDREDTHS: u64 = 13;
const BIT_TENTHS: f64 = 4.0;

/// A clip of a title, as the build counts its pictures ([`put_in`]).
#[derive(Debug, Clone, Default)]
pub(super) struct Clip {
    /// The length of its file, seconds, as the timeline has it.
    pub(super) seconds: f64,
    /// A still's frames on the timeline (M6.1368), instead of its file's length.
    pub(super) still: Option<u64>,
    /// Its file, when it goes on the disc as it is.
    pub(super) kept: Option<PathBuf>,
    /// M6.1393: its last picture is held after its pictures (not counted here: what is encoded is held).
    pub(super) held: bool,
}

/// Pictures the build encodes after a clip, or several of one part of a file, that go on the disc as they are.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct PutIn {
    /// How many.
    pub(super) pictures: u64,
    /// The video's own rate, kilobits a second.
    own_kbps: f64,
    /// They are its last picture shown again (MPEG-2 of a progressive title), else encoded.
    again: bool,
    /// Their pixels.
    pixels: u64,
    /// Their rate, pictures a second.
    rate: (u32, u32),
}

impl PutIn {
    /// The bytes they take, at most, in a title whose target is no more than `title_kbps`.
    pub(super) fn bytes(&self, title_kbps: u32) -> u64 {
        if self.again {
            return self.pictures.saturating_mul(AGAIN_BYTES);
        }
        let most = f64::from(MOST_BESIDE_KBPS.max(title_kbps));
        let kbps = f64::from(title_kbps).max(self.own_kbps * 1.5).min(most);
        let each_second = f64::from(self.rate.0) / f64::from(self.rate.1.max(1));
        let bits = if each_second > 0.0 {
            kbps * 1000.0 / each_second
        } else {
            0.0
        };
        // `as` saturates; the bytes of a picture.
        let each =
            self.pixels.saturating_mul(PIXEL_HUNDREDTHS) / 100 + (bits * BIT_TENTHS / 10.0) as u64;
        self.pictures.saturating_mul(each)
    }
}

/// The frames a second of the disc's standard: what timelines and trims count.
pub(super) fn standard_rate(project: &Project) -> (u32, u32) {
    match project.settings.standard {
        disccraft_project::VideoStandard::Ntsc => (30_000, 1001),
        disccraft_project::VideoStandard::Pal => (25, 1),
    }
}

/// The picture of the rate `hd` nearest the start of frame `frame` of the rate `standard` (as the build has it).
pub(super) fn hd_pictures(frame: u64, standard: (u32, u32), hd: (u32, u32)) -> u64 {
    let numerator = u128::from(frame) * u128::from(standard.1) * u128::from(hd.0);
    let denominator = (u128::from(standard.0) * u128::from(hd.1)).max(1);
    u64::try_from((numerator + denominator / 2) / denominator).unwrap_or(u64::MAX)
}

/// The pictures the build of the title of `timeline` (in `format`) encodes after its clips `clips` (in its order) that go
/// on the disc as they are: those each is to show past its own, to end at the picture nearest its end on the timeline. One
/// that would show fewer is cut, or has pictures encoded in place of some of its own, which is not counted (no more than it
/// takes). None when the build encodes nothing (the disc is made of the clips' own video alone).
pub(super) fn put_in(
    project: &Project,
    timeline: &Timeline,
    clips: &[Clip],
    format: BdVideoFormat,
) -> Vec<PutIn> {
    if project.settings.bd_source_video_only {
        return Vec::new();
    }
    let standard = standard_rate(project);
    let hd = format.rate;
    let places = places(timeline, clips, (standard, hd));
    let mut found = Vec::new();
    let mut clip = 0;
    while let (Some(first), Some(place)) = (clips.get(clip), places.get(clip)) {
        // (M6.990: clips of one stretch of a file, one after another, go on as one part.)
        let (count, stretch) = timeline.video_stretch(clip);
        let next = clip.saturating_add(count.max(1));
        let alone = next >= clips.len() && clip == 0 && timeline.video_gap(clip) == 0;
        let last = clips.get(next.saturating_sub(1)).unwrap_or(first);
        let until = places.get(next.saturating_sub(1)).unwrap_or(place).until;
        let counted = first.kept.as_deref().filter(|_| !(alone || last.held));
        let own =
            counted.and_then(|path| own_part(path, first.seconds, (stretch, standard), format));
        if let Some(own) = own {
            let wanted = wanted(
                place.start,
                own.pictures,
                until,
                next >= clips.len(),
                (standard, hd),
            );
            let pictures = wanted.saturating_sub(own.pictures);
            if pictures > 0 {
                found.push(PutIn {
                    pictures,
                    own_kbps: own.kbps,
                    again: own.again,
                    pixels: u64::from(format.width).saturating_mul(u64::from(format.height)),
                    rate: hd,
                });
            }
        }
        clip = next;
    }
    found
}

/// Where a clip starts (the title's picture) and ends (the timeline's frame), as the build counts them.
#[derive(Debug, Clone, Copy)]
struct Place {
    start: u64,
    until: u64,
}

/// Where each of `clips` (in the timeline's order) starts and ends, as the build counts them (`disccraft_bd`'s
/// `clip_pictures`: its frames in whole frames of the disc's standard, from its file's length as the build reckons it, each
/// ending at the picture nearest its end; a gap in front of it is black of at least a picture).
fn places(
    timeline: &Timeline,
    clips: &[Clip],
    (standard, hd): ((u32, u32), (u32, u32)),
) -> Vec<Place> {
    let (mut frames, mut pictures) = (0_u64, 0_u64);
    let mut places = Vec::with_capacity(clips.len());
    for (index, clip) in clips.iter().enumerate() {
        let gap = u64::from(timeline.video_gap(index));
        frames = frames.saturating_add(gap);
        if gap > 0 {
            let black = hd_pictures(frames, standard, hd)
                .saturating_sub(pictures)
                .max(1);
            pictures = pictures.saturating_add(black);
        }
        let start = pictures;
        let trim = timeline.video_trim(index);
        let length = clip.still.unwrap_or_else(|| {
            // `as` saturates, and takes what is no number as 0 (the build's sum, in its order).
            let whole =
                (clip.seconds * f64::from(standard.0) / f64::from(standard.1)).round() as u64;
            let end = trim.end.map_or(whole, |end| u64::from(end).min(whole));
            end.saturating_sub(u64::from(trim.start))
        });
        frames = frames.saturating_add(length);
        let count = hd_pictures(frames, standard, hd)
            .saturating_sub(pictures)
            .max(1);
        pictures = pictures.saturating_add(count);
        places.push(Place {
            start,
            until: frames,
        });
    }
    places
}

/// How many pictures clips of `own` ones that start with the picture `start` of the title and end at the frame `until` of
/// the timeline are to be (`last`: none comes after them), as the build has them (`disccraft_bd`'s `Room::pictures`): up to
/// the one nearest their end, the last ones as they are unless the title would be more than a picture from its length.
fn wanted(
    start: u64,
    own: u64,
    until: u64,
    last: bool,
    (standard, hd): ((u32, u32), (u32, u32)),
) -> u64 {
    // (Times the two rates: whole numbers.)
    let picture = u128::from(hd.1) * u128::from(standard.0);
    let end = u128::from(start.saturating_add(own)) * picture;
    let wanted = u128::from(until) * u128::from(standard.1) * u128::from(hd.0);
    if last && end.abs_diff(wanted) <= picture {
        return own;
    }
    hd_pictures(until, standard, hd)
        .saturating_sub(start)
        .max(1)
}

/// What the part `stretch` of the file `path` (`seconds` long) that goes on the disc as it is has of its own.
struct Own {
    /// Its pictures.
    pictures: u64,
    /// Its rate, kilobits a second.
    kbps: f64,
    /// It is MPEG-2 of a progressive format: its last picture is shown again.
    again: bool,
}

/// [`Own`] of the part `stretch` (in frames of `standard`) of `path`: all its pictures when it is all of it, else as many as
/// its length makes.
fn own_part(
    path: &Path,
    seconds: f64,
    (stretch, standard): (ClipTrim, (u32, u32)),
    format: BdVideoFormat,
) -> Option<Own> {
    let file = crate::demux::kept_video_pictures(path, format.rate)?;
    let each_second = f64::from(format.rate.0) / f64::from(format.rate.1.max(1));
    let bytes = crate::demux::kept_video_bytes(path)?;
    // `as` is near enough for a file's pictures and bytes.
    let file_seconds = file as f64 / each_second;
    let kbps = if file_seconds > 0.0 {
        bytes as f64 * 8.0 / file_seconds / 1000.0
    } else {
        0.0
    };
    let pictures = if stretch == ClipTrim::default() {
        file
    } else {
        let second =
            |frame: u32| f64::from(frame) * f64::from(standard.1) / f64::from(standard.0.max(1));
        let end = stretch.end.map_or(seconds, |end| second(end).min(seconds));
        // `as` saturates, and takes what is no number as 0.
        let part = ((end - second(stretch.start)).max(0.0) * each_second)
            .round()
            .max(1.0) as u64;
        part.min(file)
    };
    Some(Own {
        pictures,
        kbps,
        again: crate::mpeg2_fits_bd(path, format) && !(format.is_sd() || format.interlaced),
    })
}

#[cfg(test)]
mod tests {
    use super::{Clip, PutIn, places, wanted};
    use disccraft_project::Project;
    use std::path::Path;

    /// Clips of 1,438 pictures of 23.976 (59.977 s) on a timeline of 29.97 are laid out as the build lays them out: 1,797.5
    /// frames each, which the build's sum makes 1,798 (the estimate's own made 1,797, and no picture short of the second
    /// clip's place). The second has a picture put after it, the last is as it is.
    #[test]
    fn clips_are_laid_out_as_the_build_lays_them_out() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::default();
        let movie = project.add_asset(Path::new("movie.m2ts"))?;
        let id = project.add_timeline(movie, None)?;
        project.timeline_mut(id).ok_or("no timeline")?.more_video = vec![movie; 2];
        let timeline = project.timelines.get(&id).ok_or("no timeline")?;
        let clip = Clip {
            seconds: 1438.0 * 1001.0 / 24_000.0,
            ..Clip::default()
        };
        let rates = ((30_000, 1001), (24_000, 1001));
        let laid = places(timeline, &[clip.clone(), clip.clone(), clip], rates);
        let at: Vec<(u64, u64)> = laid
            .iter()
            .map(|place| (place.start, place.until))
            .collect();
        assert_eq!(at, [(0, 1798), (1438, 3596), (2877, 5394)]);
        let last = laid.len() - 1;
        let wanted: Vec<u64> = (laid.iter().enumerate())
            .map(|(clip, place)| wanted(place.start, 1438, place.until, clip == last, rates))
            .collect();
        assert_eq!(wanted, [1438, 1439, 1438]);
        Ok(())
    }

    /// What a picture put after a clip is counted as is no less than the encoder made of noise (measured), and no more than
    /// a sixth more: of 1920 x 1080 at 23.976 at 30 Mbit/s 735,105 bytes, at 12 Mbit/s 442,415, of 1280 x 720 at 23.976 at
    /// 30 Mbit/s 580,591, at 59.94 303,753; of MPEG-2 shown again 834.
    #[test]
    fn a_picture_put_after_a_clip_is_counted_as_the_encoder_makes_it_at_most() {
        let picture = |(width, height): (u64, u64), rate, own_kbps, again| PutIn {
            pictures: 1,
            own_kbps,
            again,
            pixels: width * height,
            rate,
        };
        let film = (24_000, 1001);
        for (put_in, title_kbps, made) in [
            (
                picture((1920, 1080), film, 24_900.0, false),
                25_000,
                735_105,
            ),
            (picture((1920, 1080), film, 6_000.0, false), 12_000, 442_415),
            (picture((1280, 720), film, 20_200.0, false), 12_000, 580_591),
            (
                picture((1280, 720), (60_000, 1001), 20_000.0, false),
                12_000,
                303_753,
            ),
            (picture((1920, 1080), film, 33_000.0, true), 25_000, 834),
        ] {
            let counted = put_in.bytes(title_kbps);
            assert!(
                (made..made + made / 6 + 200).contains(&counted),
                "{put_in:?}: {counted} of {made}"
            );
        }
        // Several are as many times that.
        let three = PutIn {
            pictures: 3,
            ..picture((1920, 1080), film, 24_900.0, false)
        };
        assert_eq!(
            three.bytes(25_000),
            3 * picture((1920, 1080), film, 24_900.0, false).bytes(25_000)
        );
    }
}
