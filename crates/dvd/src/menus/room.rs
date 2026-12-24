//! M6.1401: how long the moving menus of a disc play, and at what rate their video is coded. A menu plays all of its
//! background video or its sound, as Encore's does (docs/encore-behavior.md 9.107). A DVD has the menus of a domain (the
//! VMGM's, the title set's) in one VOB file, which holds less than 1 GB: when they are more than that, their video is coded
//! at a lower rate, down to a floor, and what still does not fit is left off the end of the longest ones, which the project's
//! check tells ([`menus_cut`]).

use std::collections::BTreeMap;
use std::path::Path;

use disccraft_project::{
    DiscKind, MAX_MENU_SECONDS, MAX_MOVING_MENU_SECONDS, Menu, MenuBackground, MenuId, Project,
};
use disccraft_psmux::sink::{SECTOR, VOB_FILE_MAX_SECTORS};

use super::{DVD_BITRATE, background_seconds, seconds_on_disc};
use crate::DvdError;
use crate::prepare::{MIN_VIDEO_BITRATE, hd_menu_kbps};

/// The lowest average rate of a menu whose picture stands still under its sound, bits a second: a picture of some 70 KB
/// twice a second. (A moving one's is a title's.)
const STILL_FLOOR: u32 = 1_000_000;
/// The rates that are tried, bits a second apart.
const STEP: usize = 100_000;
/// What a second of a VOB takes besides its streams' packets, bits: the navigation packs, two a second, and the packs that
/// the end of a GOP fills up.
const PER_SECOND: f64 = 60_000.0;
/// What the packs add to a menu's video, and what its sound takes in them, bits a second: six frames of 320 bytes in a pack.
const IN_PACKS: f64 = 1.0115;
const SOUND: f64 = 1_536_000.0 * 2048.0 / 1920.0;
/// What a menu takes whatever its length is, bytes: a still one's picture, and the highlight's subpictures.
const EACH: f64 = 300_000.0;
/// The part of the VOB file that is planned with: a rate is what comes out on the average.
const PLANNED: f64 = 0.985;
/// The shortest play a menu is cut to, seconds: a shorter one is on the disc more than once ([`super::run`]).
const SHORTEST: u32 = 10;

/// One play of a moving menu as it is on the disc.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PlayOnDisc {
    /// How long it is, seconds.
    pub(crate) seconds: f64,
    /// How long it would be by itself: its background video, its sound or its duration.
    pub(crate) whole: f64,
    /// The average and the peak rate of its video, bits a second.
    pub(crate) rates: (u32, u32),
}

/// The plays of `project`'s moving menus on its disc. `probe` gives a sound file's length; a menu whose length cannot be
/// told is not among them.
pub(crate) fn plays(
    project: &Project,
    probe: &dyn Fn(&Path) -> Result<f64, DvdError>,
) -> BTreeMap<MenuId, PlayOnDisc> {
    let mut plays: BTreeMap<MenuId, PlayOnDisc> = project
        .menus
        .values()
        .filter(|menu| menu.is_motion())
        .filter_map(|menu| Some((menu.id, by_itself(project, menu, probe)?)))
        .collect();
    if project.settings.kind == DiscKind::Dvd {
        let first = project.menus_wide();
        for in_the_vmgm in [true, false] {
            let there: Vec<&Menu> = project
                .menus
                .values()
                .filter(|menu| (project.menu_wide_on_disc(menu) == first) == in_the_vmgm)
                .collect();
            Domain::of(project, &there, &plays).fit(&mut plays);
        }
    }
    plays
}

/// The play of the moving menu `menu` on a disc that has room for it: on a Blu-ray every one's is. `None` when its length
/// cannot be told.
pub(crate) fn by_itself(
    project: &Project,
    menu: &Menu,
    probe: &dyn Fn(&Path) -> Result<f64, DvdError>,
) -> Option<PlayOnDisc> {
    let settings = &project.settings;
    let rates = if settings.kind == DiscKind::BluRay && settings.bd_video.hd().is_some() {
        let (average, peak) = hd_menu_kbps(settings.bd_codec.mpeg2(settings.bd_video));
        (average.saturating_mul(1000), peak.saturating_mul(1000))
    } else {
        DVD_BITRATE
    };
    let whole = whole_seconds(project, menu, probe)?;
    Some(PlayOnDisc {
        seconds: whole.min(f64::from(MAX_MOVING_MENU_SECONDS)),
        whole,
        rates,
    })
}

/// The length of the sound file at `path`, seconds.
pub(crate) fn sound_seconds(path: &Path) -> Result<f64, DvdError> {
    disccraft_transcode::probe_audio_seconds(path)
        .map_err(|error| DvdError::Unsupported(error.to_string()))
}

/// How long one play of `menu` is by itself: its video's loop or its duration, else its sound. `None` when that cannot be
/// read.
fn whole_seconds(
    project: &Project,
    menu: &Menu,
    probe: &dyn Fn(&Path) -> Result<f64, DvdError>,
) -> Option<f64> {
    let most = f64::from(MAX_MENU_SECONDS);
    if let MenuBackground::Video { asset, seconds, .. } = menu.background {
        let seconds = seconds.clamp(1, MAX_MENU_SECONDS);
        return Some(background_seconds(project, menu, asset, seconds));
    }
    // The menu's duration: motion buttons have one (15 s by default, as in Encore), and it goes before the audio's length
    // (M6.899).
    if let Some(seconds) = menu.motion_seconds() {
        return Some(f64::from(seconds.clamp(1, MAX_MENU_SECONDS)));
    }
    let sound = project.assets.get(&menu.audio?)?;
    probe(Path::new(sound.path.as_str()))
        .ok()
        .filter(|seconds| seconds.is_finite())
        .map(|seconds| seconds.clamp(1.0, most))
}

/// What a second of a moving menu takes of its VOB, bits: its video at `rate`, and its sound when it has some.
pub(crate) fn bits_a_second(rate: u32, sound: bool) -> f64 {
    vob_bits(f64::from(rate), 1.0, sound)
}

/// What `seconds` of a moving menu take of its VOB, bits: its `video` bits, and its sound when it has some.
pub(crate) fn vob_bits(video: f64, seconds: f64, sound: bool) -> f64 {
    video * IN_PACKS + seconds * (PER_SECOND + if sound { SOUND } else { 0.0 })
}

/// The moving menus of a DVD whose cells are in one VOB file.
struct Domain<'a> {
    project: &'a Project,
    /// Each with its play's length, its video's lowest rate and whether it has sound.
    moving: Vec<(&'a Menu, f64, u32, bool)>,
    /// The bits the file has for them.
    room: f64,
}

impl<'a> Domain<'a> {
    fn of(project: &'a Project, menus: &[&'a Menu], plays: &BTreeMap<MenuId, PlayOnDisc>) -> Self {
        let bytes = f64::from(VOB_FILE_MAX_SECTORS) * SECTOR as f64 * PLANNED;
        let moving = menus
            .iter()
            .filter_map(|menu| {
                let still = !matches!(menu.background, MenuBackground::Video { .. })
                    && !menu.plays_buttons();
                let floor = if still {
                    STILL_FLOOR
                } else {
                    MIN_VIDEO_BITRATE
                };
                let whole = plays.get(&menu.id)?.seconds;
                Some((*menu, whole, floor, menu.audio.is_some()))
            })
            .collect();
        Self {
            project,
            moving,
            room: (bytes - EACH * menus.len() as f64).max(0.0) * 8.0,
        }
    }

    /// Whether the menus fit, their video at `rate` and none longer than `longest` seconds.
    fn fits(&self, rate: u32, longest: f64) -> bool {
        let bits: f64 = self
            .moving
            .iter()
            .map(|(menu, whole, floor, sound)| {
                let there = seconds_on_disc(self.project, menu, whole.min(longest));
                there * bits_a_second(rate.max(*floor), *sound)
            })
            .sum();
        bits <= self.room
    }

    /// Gives the menus' `plays` the rate, and the longest ones the length, at which the file holds them.
    fn fit(&self, plays: &mut BTreeMap<MenuId, PlayOnDisc>) {
        let (most, peak) = DVD_BITRATE;
        let rate = (STILL_FLOOR..=most)
            .rev()
            .step_by(STEP)
            .find(|rate| self.fits(*rate, f64::INFINITY));
        let (rate, longest) = match rate {
            Some(rate) => (rate, None),
            None => {
                // The most whole seconds that fit.
                let (mut fits, mut over) = (SHORTEST, MAX_MOVING_MENU_SECONDS);
                while over - fits > 1 {
                    let middle = fits + (over - fits) / 2;
                    if self.fits(STILL_FLOOR, f64::from(middle)) {
                        fits = middle;
                    } else {
                        over = middle;
                    }
                }
                (STILL_FLOOR, Some(f64::from(fits)))
            }
        };
        for (menu, whole, floor, _) in &self.moving {
            if let Some(play) = plays.get_mut(&menu.id) {
                play.rates = (rate.max(*floor), peak);
                play.seconds = longest.map_or(*whole, |longest| whole.min(longest));
            }
        }
    }
}

/// The menus of `project` whose play is not whole on its disc, with the seconds of it there and those it has: a DVD's VOB
/// file holds no more, and a menu's sound no more than [`MAX_MOVING_MENU_SECONDS`].
#[must_use]
pub fn menus_cut(project: &Project) -> Vec<(MenuId, u32, u32)> {
    plays(project, &sound_seconds)
        .into_iter()
        .filter(|(_, play)| play.seconds < play.whole)
        // `as` saturates; a play is hours at most.
        .map(|(menu, play)| (menu, play.seconds as u32, play.whole.round() as u32))
        .collect()
}

/// How long one play of the moving menu `menu` is on `project`'s disc, seconds. `None` when it does not move, or its length
/// cannot be told.
#[must_use]
pub fn menu_play_seconds(project: &Project, menu: MenuId) -> Option<f64> {
    plays(project, &sound_seconds)
        .get(&menu)
        .map(|play| play.seconds)
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod tests {
    use super::{PlayOnDisc, bits_a_second, plays};
    use crate::menus::DVD_BITRATE;
    use disccraft_project::{BdVideo, DiscKind, MenuBackground, MenuId, Project};
    use std::error::Error;
    use std::path::Path;

    /// The plays of `project`'s menus, its sound files `sound` seconds long.
    fn plays_of(project: &Project, sound: f64) -> Vec<PlayOnDisc> {
        plays(project, &|_| Ok(sound)).into_values().collect()
    }

    /// A menu of `project` with a video of `seconds` behind it.
    fn moving(project: &mut Project, seconds: u32) -> Result<MenuId, Box<dyn Error>> {
        let asset = project.add_asset(Path::new("loop.mp4"))?;
        let menu = project.add_menu(None)?;
        project.menu_mut(menu).ok_or("menu")?.background = MenuBackground::Video {
            asset,
            seconds,
            layers: None,
        };
        Ok(menu)
    }

    /// M6.1401: a menu plays all of its sound, or of its video, on every kind of disc, at the rate it had.
    #[test]
    fn a_menu_is_as_long_as_its_sound_and_its_video() -> Result<(), Box<dyn Error>> {
        for (kind, video, rate) in [
            (DiscKind::Dvd, BdVideo::Sd, DVD_BITRATE.0),
            (DiscKind::BluRay, BdVideo::Sd, DVD_BITRATE.0),
            (DiscKind::BluRay, BdVideo::Hd1080p23, 15_000_000),
        ] {
            let mut project = Project::default();
            project.settings.kind = kind;
            project.settings.bd_video = video;
            let music = project.add_asset(Path::new("music.wav"))?;
            let menu = project.add_menu(None)?;
            project.menu_mut(menu).ok_or("menu")?.audio = Some(music);
            let _ = moving(&mut project, 400)?;
            let found: Vec<_> = plays_of(&project, 150.5)
                .iter()
                .map(|play| (play.seconds, play.whole, play.rates.0))
                .collect();
            assert_eq!(found, [(150.5, 150.5, rate), (400.0, 400.0, rate)]);
            // Hours of it: a Blu-ray has the room, up to what one sound file holds.
            let long = plays_of(&project, 80_000.0)[0];
            assert_eq!(long.whole, 64_800.0);
            match kind {
                DiscKind::BluRay => assert_eq!(long.seconds, 21_600.0),
                DiscKind::Dvd => assert!(long.seconds < 3_200.0, "{long:?}"),
            }
        }
        Ok(())
    }

    /// The bytes that `plays` take, each with sound or none.
    fn bytes(plays: &[(PlayOnDisc, bool)]) -> f64 {
        let bits = plays
            .iter()
            .map(|(play, sound)| play.seconds * bits_a_second(play.rates.0, *sound));
        bits.sum::<f64>() / 8.0
    }

    /// M6.1401: the menus of a DVD that are more than a VOB file holds are coded at a lower rate; and only what does not fit at
    /// the lowest one is left out, of the longest ones.
    #[test]
    fn a_dvds_long_menus_share_the_vob_file() -> Result<(), Box<dyn Error>> {
        const FILE: f64 = 1_073_739_776.0;
        let mut project = Project::default();
        let _ = moving(&mut project, 300)?;
        let _ = moving(&mut project, 900)?;
        // 20 minutes are 910 MB at 6 Mbit/s.
        let whole = plays_of(&project, 0.0);
        assert!(whole.iter().all(|play| play.rates == DVD_BITRATE));

        // 40 minutes more are coded at a lower rate, all three, and are whole.
        let _ = moving(&mut project, 2_400)?;
        let lower = plays_of(&project, 0.0);
        let rate = lower[0].rates.0;
        assert!((2_000_000..2_600_000).contains(&rate), "{rate}");
        assert!(lower.iter().all(|play| play.rates == (rate, DVD_BITRATE.1)));
        assert_eq!(
            lower.iter().map(|play| play.seconds).collect::<Vec<_>>(),
            [300.0, 900.0, 2_400.0]
        );
        let there = bytes(&lower.iter().map(|play| (*play, false)).collect::<Vec<_>>());
        assert!((0.9 * FILE..0.99 * FILE).contains(&there), "{there}");

        // With two hours the longest are cut to one length, and the others stay as they are.
        let _ = moving(&mut project, 7_200)?;
        let cut = plays_of(&project, 0.0);
        assert!(cut.iter().all(|play| play.rates.0 == 2_000_000));
        let seconds: Vec<f64> = cut.iter().map(|play| play.seconds).collect();
        assert_eq!(seconds[..2], [300.0, 900.0]);
        assert!((1_000.0..2_400.0).contains(&seconds[2]), "{seconds:?}");
        assert_eq!(seconds[2], seconds[3]);
        assert_eq!(cut[3].whole, 7_200.0);
        let there = bytes(&cut.iter().map(|play| (*play, false)).collect::<Vec<_>>());
        assert!((0.97 * FILE..0.99 * FILE).contains(&there), "{there}");
        assert_eq!(super::menus_cut(&project).len(), 2);

        // A menu of the other shape is in the title set's file, which has room of its own.
        let ids: Vec<MenuId> = project.menus.keys().copied().collect();
        project.menu_mut(ids[3]).ok_or("menu")?.widescreen = !project.menus_wide();
        let apart = plays_of(&project, 0.0);
        assert_eq!(apart[2].seconds, 2_400.0);
        assert_eq!(apart[2].rates.0, rate);
        assert!((3_500.0..4_200.0).contains(&apart[3].seconds), "{apart:?}");
        // On a Blu-ray all are whole.
        project.settings.kind = DiscKind::BluRay;
        project.settings.bd_video = BdVideo::Sd;
        assert!(super::menus_cut(&project).is_empty());
        Ok(())
    }

    /// M6.1401: the picture of a menu that stands still under its sound takes a lower rate than one that moves.
    #[test]
    fn an_hour_of_sound_fits_over_a_still_picture() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let music = project.add_asset(Path::new("music.wav"))?;
        let menu = project.add_menu(None)?;
        project.menu_mut(menu).ok_or("menu")?.audio = Some(music);
        let hour = plays_of(&project, 3_000.0)[0];
        assert_eq!(hour.seconds, 3_000.0);
        assert!((1_000_000..1_300_000).contains(&hour.rates.0), "{hour:?}");
        let longer = plays_of(&project, 7_200.0)[0];
        assert!((3_000.0..3_200.0).contains(&longer.seconds), "{longer:?}");
        // With a duration of its own it is that long.
        project.menu_mut(menu).ok_or("menu")?.duration_seconds = Some(700);
        let told = plays_of(&project, 7_200.0)[0];
        assert_eq!((told.seconds, told.rates), (700.0, DVD_BITRATE));
        Ok(())
    }
}
