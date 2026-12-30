//! What a project's menus and subtitles take on its disc (M6.930). The titles had been given the whole disc but for a 4
//! percent reserve: four 20-second menus with video behind them take 61 MB of a DVD, 150 MB of a Blu-ray in HD, and a
//! disc with more of them came out larger than its blank.

use std::path::Path;

use disccraft_project::{DiscKind, Menu, MenuId, Project, Timeline};

use super::asset_path;
use super::hd_budget::MUX_OVERHEAD_PER_MILLE;
use crate::DvdError;
use crate::menus::StillVideo;
use crate::source::{SubtitleFile, subtitle_file};

/// A menu's sound: 48 kHz 16-bit stereo LPCM, bits a second.
const MENU_SOUND_BITRATE: f64 = 1_536_000.0;
/// M6.1420: what a menu's sound and video take of a Blu-ray disc's stream: its sound 1.94 Mbit/s in its packets (measured,
/// a menu's clip of a still picture in HD with 150 seconds of sound: 51.9 MB, 15.0 of it the pictures' video), its video
/// 4.4 percent more than it is. (They were counted with 4 percent more for both, which a menu counted at its rate hid.)
const MENU_SOUND_ON_BLU_RAY: f64 = 1_950_000.0;
const MENU_VIDEO_ON_BLU_RAY: f64 = 1.05;
/// What a still menu with a photo behind it takes (measured, with its buttons' pictures), bytes: on a DVD or a Blu-ray in
/// SD, and in HD.
const STILL_SD_BYTES: u64 = 200_000;
const STILL_HD_BYTES: u64 = 1_400_000;
/// What subtitles drawn from a text file take of the disc for each byte of the file (measured with two lines of Arial at
/// the usual size: 4 KB a subtitle on a DVD, 11 in SD and 30 in HD on a Blu-ray; 89 bytes of an SRT each).
const DRAWN_DVD: u64 = 46;
const DRAWN_BD_SD: u64 = 127;
const DRAWN_BD_HD: u64 = 338;
/// The packs a subtitle takes on a DVD (of these 4 KB, with some room for larger ones; M6.1037), which have to go at once.
const SUBTITLE_PACKS: u32 = 3;
/// A text file larger than this is no subtitle file that a disc could hold.
const MOST_TEXT_BYTES: u64 = 10_000_000;

/// What the menus and the subtitles take on the disc, bytes (multiplexed).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Extras {
    pub(crate) menu_bytes: u64,
    pub(crate) subtitle_bytes: u64,
    /// M6.1616: what is taken off the titles for a disc of the project as it is that came out larger than its capacity
    /// ([`super::fit`]): the budgets set it once they have their keys; 0 here.
    pub(crate) fit_bytes: u64,
}

impl Extras {
    /// What `project`'s take; `probe` gives a sound file's length (a file that cannot be read counts nothing: the project
    /// check names it).
    pub(crate) fn of(project: &Project, probe: &dyn Fn(&Path) -> Result<f64, DvdError>) -> Self {
        Self {
            menu_bytes: menu_bytes(project, probe),
            subtitle_bytes: subtitle_bytes(project),
            fit_bytes: 0,
        }
    }

    /// The bytes to take off what the titles may have of a disc of `capacity` bytes. The reserve holds the first half
    /// percent: the rates of a disc with still menus and a few subtitles, and so its transcodes, stay as they were. M6.1616:
    /// and what is taken off for a disc that came out too large, whole.
    pub(crate) fn off_the_titles(self, capacity: u64) -> u64 {
        self.menu_bytes
            .saturating_add(self.subtitle_bytes)
            .saturating_sub(capacity / 200)
            .saturating_add(self.fit_bytes)
    }
}

/// Whether the disc's menus are in HD.
fn hd(project: &Project) -> bool {
    project.settings.kind == DiscKind::BluRay && project.settings.bd_video.hd().is_some()
}

fn menu_bytes(project: &Project, probe: &dyn Fn(&Path) -> Result<f64, DvdError>) -> u64 {
    let mut stills = 0_u64;
    let mut bits = 0.0_f64;
    let moving = moving_menus(project, probe, &mut |_| {
        stills = stills.saturating_add(1);
    });
    for ((menu, play), video) in moving.iter().zip(still_videos(project, &moving)) {
        // M6.1179, M6.1180: a short loop is there several times.
        let seconds = crate::menus::seconds_on_disc(project, menu, play.seconds);
        bits += moving_menu_bits(project, (menu, play), (seconds, video));
    }
    let still = if hd(project) {
        STILL_HD_BYTES
    } else {
        STILL_SD_BYTES
    };
    // `as` saturates; a menu is a few hours at most.
    let moving = (bits / 8.0).max(0.0) as u64;
    moving.saturating_add(stills.saturating_mul(still))
}

/// The moving menus of `project` that the disc has, each with how it plays; `still` hears of each still menu. The later
/// pages of a menu that a Blu-ray holds as one play over the first page's clip are not among them. M6.1401: as long as the
/// disc has them, and at the rate it does. M6.1420: a menu as long as its sound is as long as the build finds its sound file
/// (the titles' probe reads videos: such a menu without a duration of its own was left out).
fn moving_menus<'a>(
    project: &'a Project,
    probe: &dyn Fn(&Path) -> Result<f64, DvdError>,
    still: &mut dyn FnMut(&Menu),
) -> Vec<(&'a Menu, crate::menus::PlayOnDisc)> {
    let groups = project.composed_pages();
    let shared = |index: usize| {
        groups
            .iter()
            .any(|group| group.iter().skip(1).any(|page| *page == index))
    };
    let length = |path: &Path| crate::menus::sound_seconds(path).or_else(|_| probe(path));
    let mut plays = crate::menus::plays(project, &length);
    let mut moving = Vec::new();
    for (_, menu) in project
        .menus
        .values()
        .enumerate()
        .filter(|(index, _)| !shared(*index))
    {
        if !menu.is_motion() {
            still(menu);
        } else if let Some(play) = plays.remove(&menu.id) {
            moving.push((menu, play));
        }
    }
    moving
}

/// [`StillVideo`] of each of `menus` (M6.1623: all of those not known started before any is waited for).
fn still_videos(project: &Project, menus: &[(&Menu, crate::menus::PlayOnDisc)]) -> Vec<StillVideo> {
    let menus: Vec<_> = menus.iter().map(|(menu, play)| (*menu, play)).collect();
    crate::menus::still_videos(project, &menus)
}

/// What the moving menu `menu`, which plays as `play` says, takes for `seconds` of it, bits, its video as `video` says.
fn moving_menu_bits(
    project: &Project,
    (menu, play): (&Menu, &crate::menus::PlayOnDisc),
    (seconds, video): (f64, StillVideo),
) -> f64 {
    let has_sound = menu.audio.is_some();
    // M6.1420: the video of a picture that stands still under its sound as large as it is coded, which is a fifth to a half
    // of its rate (at its peak rate while that is worked out on a thread of its own, for the window).
    let peak = f64::from(play.rates.1) * seconds;
    let video = match video {
        StillVideo::Bits(bits) => bits.min(peak),
        StillVideo::NotYet => peak,
        StillVideo::Moves => f64::from(play.rates.0) * seconds,
    };
    let sound = |rate: f64| if has_sound { rate * seconds } else { 0.0 };
    match project.settings.kind {
        // (Of a DVD's at a low rate, the sound's packets are more of it.)
        DiscKind::Dvd => {
            let there = (video + sound(MENU_SOUND_BITRATE)) * MUX_OVERHEAD_PER_MILLE / 1000.0;
            there.max(crate::menus::vob_bits(video, seconds, has_sound))
        }
        DiscKind::BluRay => video * MENU_VIDEO_ON_BLU_RAY + sound(MENU_SOUND_ON_BLU_RAY),
    }
}

/// M6.1530: what the moving menus of `project` that are `wanted` take in the build's cache, bytes: one play of each, which
/// the disc has several times when it is a short loop ([`menu_bytes`]).
pub(super) fn motion_menus_bytes(
    project: &Project,
    probe: &dyn Fn(&Path) -> Result<f64, DvdError>,
    wanted: &dyn Fn(MenuId) -> bool,
) -> u64 {
    let mut menus = moving_menus(project, probe, &mut |_| {});
    menus.retain(|(menu, _)| wanted(menu.id));
    let videos = still_videos(project, &menus);
    let bits = menus
        .iter()
        .zip(videos)
        .map(|((menu, play), video)| moving_menu_bits(project, (menu, play), (play.seconds, video)))
        .sum::<f64>();
    // `as` saturates; a menu is a few hours at most.
    (bits / 8.0).max(0.0) as u64
}

/// The most packs of subtitles a DVD's `timeline` has to send at once: where all of its tracks have one (M6.1037).
pub(crate) fn subtitle_packs(timeline: &Timeline) -> u32 {
    let tracks = u32::try_from(timeline.subtitles.len()).unwrap_or(u32::MAX);
    tracks.saturating_mul(SUBTITLE_PACKS)
}

fn subtitle_bytes(project: &Project) -> u64 {
    let drawn = match project.settings.kind {
        DiscKind::Dvd => DRAWN_DVD,
        DiscKind::BluRay if hd(project) => DRAWN_BD_HD,
        DiscKind::BluRay => DRAWN_BD_SD,
    };
    let size = |path: &Path| std::fs::metadata(path).map_or(0, |metadata| metadata.len());
    let mut total = 0_u64;
    // A file of pictures counts as it is, once for the tracks of a timeline that are streams in it.
    for timeline in project.timelines.values() {
        let mut pictures = std::collections::BTreeSet::new();
        for track in &timeline.subtitles {
            let Ok(path) = asset_path(project, track.asset) else {
                continue;
            };
            let bytes = match subtitle_file(&path) {
                SubtitleFile::Text => {
                    let bytes = size(&path);
                    if bytes > MOST_TEXT_BYTES {
                        continue;
                    }
                    bytes.saturating_mul(drawn)
                }
                _ if !pictures.insert(track.asset) => continue,
                SubtitleFile::VobSub => size(&path.with_extension("sub")),
                SubtitleFile::Pgs => size(&path),
            };
            total = total.saturating_add(bytes);
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::path::Path;

    use disccraft_project::{
        BdVideo, Capacity, DiscKind, Link, MenuBackground, MenuId, Project, SubtitleTrack,
    };

    use super::super::{budget_with_probe, estimate_with_probe};
    use super::Extras;
    use crate::DvdError;

    /// Every file plays for two hours.
    fn probe(_path: &Path) -> Result<f64, DvdError> {
        Ok(7200.0)
    }

    /// A two-hour film on a disc of `kind`.
    fn film(kind: DiscKind) -> Result<Project, Box<dyn Error>> {
        let mut project = Project::default();
        project.settings.kind = kind;
        let asset = project.add_asset(Path::new("film.mp4"))?;
        let _ = project.add_timeline(asset, None)?;
        Ok(project)
    }

    /// A menu with 30 seconds of video behind it.
    fn moving(project: &mut Project) -> Result<MenuId, Box<dyn Error>> {
        let asset = project.add_asset(Path::new("loop.mp4"))?;
        let menu = project.add_menu(None)?;
        let _ = project.add_button(menu, "Play".to_owned(), None, Link::Stop)?;
        project.menu_mut(menu).ok_or("menu")?.background = MenuBackground::Video {
            asset,
            seconds: 30,
            layers: None,
        };
        Ok(menu)
    }

    /// M6.930: what moving menus take of the disc comes off the film's rate, and is in the estimate, which stays within
    /// the capacity: 20 of them take 470 MB, which the disc came out larger by. Still ones leave the rate alone.
    #[test]
    fn moving_menus_take_their_room_from_the_titles() -> Result<(), Box<dyn Error>> {
        for kind in [DiscKind::Dvd, DiscKind::BluRay] {
            let mut project = film(kind)?;
            project.settings.bd_video = disccraft_project::BdVideo::Sd;
            project.settings.capacity = Capacity::Dvd5;
            let plain = estimate_with_probe(&project, &probe)?;
            for _ in 0..4 {
                let _ = project.add_menu(None)?;
            }
            let stills = estimate_with_probe(&project, &probe)?;
            assert_eq!(stills.menu_bytes, 4 * 200_000);
            assert_eq!(stills.video_bitrate, plain.video_bitrate);
            for _ in 0..20 {
                let _ = moving(&mut project)?;
            }
            let estimate = estimate_with_probe(&project, &probe)?;
            assert!(
                (450_000_000..490_000_000).contains(&estimate.menu_bytes),
                "{estimate:?}"
            );
            assert!(
                estimate.video_bitrate + 400_000 < plain.video_bitrate,
                "{estimate:?}"
            );
            for found in [&plain, &stills, &estimate] {
                let share = found.estimated_bytes as f64 / found.capacity_bytes as f64;
                assert!((0.97..0.995).contains(&share), "{share} {found:?}");
            }
        }
        Ok(())
    }

    /// The same on a Blu-ray in HD, whose menus are coded at 15 Mbit/s; the pages of one menu play over one clip.
    #[test]
    fn hd_menus_take_their_room_from_the_titles() -> Result<(), Box<dyn Error>> {
        let mut project = film(DiscKind::BluRay)?;
        project.settings.bd_video = disccraft_project::BdVideo::Hd1080p23;
        project.settings.capacity = Capacity::Custom {
            bytes: 10_000_000_000,
        };
        let plain = estimate_with_probe(&project, &probe)?;
        let first = moving(&mut project)?;
        let one = Extras::of(&project, &probe).menu_bytes;
        // 30 s at 15 Mbit/s.
        assert!((56_000_000..60_000_000).contains(&one), "{one}");
        let page = project.add_menu_page(first)?;
        let _ = project.add_button(page, "Play".to_owned(), None, Link::Stop)?;
        assert_eq!(Extras::of(&project, &probe).menu_bytes, one);
        for _ in 0..19 {
            let _ = moving(&mut project)?;
        }
        let estimate = estimate_with_probe(&project, &probe)?;
        assert_eq!(estimate.menu_bytes, 20 * one);
        assert!(estimate.video_bitrate < plain.video_bitrate, "{estimate:?}");
        assert!(
            estimate.estimated_bytes < estimate.capacity_bytes,
            "{estimate:?}"
        );
        Ok(())
    }

    /// A still picture with sound plays as long as its sound, or its duration. M6.1401: all of the sound, where it was two
    /// minutes at most; of two hours of it, what a DVD's menus have room for. M6.1420: its plain picture as large as it is
    /// coded, a tenth of a second's sound (it was counted at the menus' 6 Mbit/s).
    #[test]
    fn a_menu_with_sound_plays_as_long_as_its_sound() -> Result<(), Box<dyn Error>> {
        let mut project = film(DiscKind::Dvd)?;
        let music = project.add_asset(Path::new("music.wav"))?;
        let menu = project.add_menu(None)?;
        project.menu_mut(menu).ok_or("menu")?.audio = Some(music);
        let whole = Extras::of(&project, &|_| Ok(150.0)).menu_bytes;
        let per_second = whole / 150;
        assert!(
            ((1_536_000 + 60_000) / 8..(2_000_000 + 60_000) / 8).contains(&per_second),
            "{whole}"
        );
        let near = |bytes: u64, seconds: u64| {
            bytes.abs_diff(per_second * seconds) < per_second * seconds / 50
        };
        // (At the lowest rate, with which the VOB file holds 52 minutes of it.)
        let most = Extras::of(&project, &probe).menu_bytes;
        assert!(near(most, 3_120), "{most}");
        project.menu_mut(menu).ok_or("menu")?.duration_seconds = Some(20);
        let part = Extras::of(&project, &probe).menu_bytes;
        assert!(near(part, 20), "{part}");
        // M6.1179: a short loop is there until it makes ten seconds; played three times, so often and no more.
        let found = project.menu_mut(menu).ok_or("menu")?;
        found.duration_seconds = Some(8);
        let short = Extras::of(&project, &probe).menu_bytes;
        assert!(near(short, 16), "{short}");
        let found = project.menu_mut(menu).ok_or("menu")?;
        found.loops = Some(disccraft_project::MenuLoops::Times(2));
        found.end_action = Link::Stop;
        let three = Extras::of(&project, &probe).menu_bytes;
        assert!(near(three, 24), "{three}");
        Ok(())
    }

    /// Reads a video as two hours long (`.mp4`), and no sound file, as the titles' probe.
    fn videos_only(path: &Path) -> Result<f64, DvdError> {
        match path.extension().and_then(|ext| ext.to_str()) {
            Some("mp4") => Ok(7200.0),
            _ => Err(DvdError::Unsupported("no video".to_owned())),
        }
    }

    /// A menu with the sound at `path` behind its plain picture on `project`'s disc.
    fn with_sound(project: &mut Project, path: &Path) -> Result<MenuId, Box<dyn Error>> {
        let music = project.add_asset(path)?;
        let menu = project.add_menu(None)?;
        project.menu_mut(menu).ok_or("menu")?.audio = Some(music);
        Ok(menu)
    }

    /// M6.1420: a menu as long as its sound file counts its sound as long as the build reads it, where it took nothing of the
    /// disc (the titles' probe reads no sound file), and as much with a duration as long (counted at the menus' rate of 6
    /// Mbit/s, 15 in HD): its plain picture as it is coded.
    #[test]
    fn a_menu_as_long_as_its_sound_file_is_counted() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("disccraft-menu-sound-bytes")?;
        let path =
            super::super::hd_budget::tests::wav(&dir.path().join("music.wav"), (2, 48_000), 40)?;
        let discs = [
            (DiscKind::Dvd, BdVideo::Sd),
            (DiscKind::BluRay, BdVideo::Sd),
            (DiscKind::BluRay, BdVideo::Hd1080p23),
        ];
        for (kind, video) in discs {
            let mut project = film(kind)?;
            project.settings.bd_video = video;
            let menu = with_sound(&mut project, &path)?;
            let bytes = Extras::of(&project, &videos_only).menu_bytes;
            let sound = 40 * 1_536_000 / 8;
            assert!(
                (sound..sound + 40 * 2_000_000 / 8).contains(&bytes),
                "{video:?} {bytes}"
            );
            project.menu_mut(menu).ok_or("menu")?.duration_seconds = Some(40);
            assert_eq!(
                Extras::of(&project, &videos_only).menu_bytes,
                bytes,
                "{video:?}"
            );
        }
        Ok(())
    }

    /// M6.1420: on a disc with room for all of it the titles' rate stays as it was, and so their transcodes, with a menu as
    /// long as its sound file (which was not counted) or with a duration as long (counted at the menus' rate).
    #[test]
    fn a_disc_with_room_keeps_its_rate() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("disccraft-menu-sound-room")?;
        let path =
            super::super::hd_budget::tests::wav(&dir.path().join("music.wav"), (2, 48_000), 60)?;
        let hour = |path: &Path| videos_only(path).map(|seconds| seconds / 2.0);
        let rates = |project: &Project| -> Result<(u32, Option<u32>), Box<dyn Error>> {
            let hd = super::super::hd_budget::hd_budget_with_probe(project, &hour)?;
            Ok((
                budget_with_probe(project, &hour)?.video_bitrate,
                hd.map(|hd| hd.target_kbps),
            ))
        };
        let discs = [
            (DiscKind::Dvd, BdVideo::Sd, Capacity::Dvd5),
            (DiscKind::BluRay, BdVideo::Sd, Capacity::Bd25),
            (DiscKind::BluRay, BdVideo::Hd1080p23, Capacity::Bd25),
        ];
        for (kind, video, capacity) in discs {
            let mut project = film(kind)?;
            project.settings.bd_video = video;
            project.settings.capacity = capacity;
            let plain = rates(&project)?;
            let menu = with_sound(&mut project, &path)?;
            assert_eq!(rates(&project)?, plain, "{video:?}");
            project.menu_mut(menu).ok_or("menu")?.duration_seconds = Some(60);
            assert_eq!(rates(&project)?, plain, "{video:?}");
        }
        Ok(())
    }

    /// M6.1420: the window's thread does not wait while the start of a still menu's video is coded on a thread of its own: it
    /// counts it at its peak rate, more than it is, and once it is known as large as it is coded, as a thread that waits.
    #[test]
    fn the_window_counts_a_still_menu_at_its_peak_until_it_is_coded() -> Result<(), Box<dyn Error>>
    {
        let dir = disccraft_test_support::TempDir::new("disccraft-menu-sound-ahead")?;
        let path =
            super::super::hd_budget::tests::wav(&dir.path().join("music.wav"), (2, 48_000), 30)?;
        let mut project = film(DiscKind::Dvd)?;
        let menu = with_sound(&mut project, &path)?;
        // (A name no other test's menu has: what is known of it is not known before.)
        project.menu_mut(menu).ok_or("menu")?.name = "Counted at its peak first".to_owned();
        let (at_peak, asked) = {
            let _window = disccraft_transcode::NoWait::begin(true);
            let before = disccraft_transcode::not_waited();
            let bytes = Extras::of(&project, &videos_only).menu_bytes;
            (bytes, disccraft_transcode::not_waited() != before)
        };
        assert!(asked);
        let started = std::time::Instant::now();
        while crate::menus::still_menu_working_out_for(&path) && started.elapsed().as_secs() < 120 {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let known = {
            let _window = disccraft_transcode::NoWait::begin(true);
            let before = disccraft_transcode::not_waited();
            let bytes = Extras::of(&project, &videos_only).menu_bytes;
            assert_eq!(disccraft_transcode::not_waited(), before);
            bytes
        };
        assert!(known < at_peak, "{known} {at_peak}");
        assert_eq!(Extras::of(&project, &videos_only).menu_bytes, known);
        // 30 seconds of the menus' peak rate, 8 Mbit/s, and its sound.
        assert!(at_peak > 30 * (8_000_000 + 1_536_000) / 8, "{at_peak}");
        Ok(())
    }

    /// M6.1180: a Blu-ray's loop shorter than 20 seconds is there about 30 seconds long.
    #[test]
    fn a_blu_rays_short_loop_takes_the_room_of_its_plays() -> Result<(), Box<dyn Error>> {
        let mut project = film(DiscKind::BluRay)?;
        let music = project.add_asset(Path::new("music.wav"))?;
        let menu = project.add_menu(None)?;
        project.menu_mut(menu).ok_or("menu")?.audio = Some(music);
        let mut bytes = |seconds: u32| {
            project.menu_mut(menu).ok_or("menu")?.duration_seconds = Some(seconds);
            Ok::<_, Box<dyn Error>>(Extras::of(&project, &probe).menu_bytes)
        };
        let (long, short) = (bytes(20)?, bytes(8)?);
        // (M6.1420: its video as its GOPs are coded, the first two of each play as large as the start of one.)
        assert!(
            (short * 20).abs_diff(long * 32) < long * 32 / 100,
            "{long} {short}"
        );
        Ok(())
    }

    /// M6.936: menus and ROM content a little larger leave the film's rate, and so its transcode, as it was; the disc has
    /// room for it all the same.
    #[test]
    fn small_changes_leave_the_rate_alone() -> Result<(), Box<dyn Error>> {
        let mut project = film(DiscKind::Dvd)?;
        project.settings.capacity = Capacity::Dvd5;
        let mut last = None;
        for _ in 0..4 {
            last = Some(moving(&mut project)?);
        }
        let menu = last.ok_or("menu")?;
        let seconds = |project: &mut Project, length: u32| -> Result<(), Box<dyn Error>> {
            let menu = project.menu_mut(menu).ok_or("menu")?;
            let MenuBackground::Video { seconds, .. } = &mut menu.background else {
                return Err("background".into());
            };
            *seconds = length;
            Ok(())
        };
        // (30 seconds are one step.)
        seconds(&mut project, 40)?;
        let before = budget_with_probe(&project, &probe)?.video_bitrate;
        seconds(&mut project, 43)?;
        assert_eq!(budget_with_probe(&project, &probe)?.video_bitrate, before);
        seconds(&mut project, 80)?;
        let long = estimate_with_probe(&project, &probe)?;
        assert!(long.video_bitrate < before, "{long:?}");
        assert!(long.estimated_bytes < long.capacity_bytes, "{long:?}");

        let dir = disccraft_test_support::TempDir::new("rom-room")?;
        let file = dir.path().join("notes.txt");
        let mut project = film(DiscKind::Dvd)?;
        project.settings.capacity = Capacity::Dvd5;
        project.settings.rom_content = Some(dir.path().to_string_lossy().into_owned());
        let mut rates = Vec::new();
        for bytes in [3_000_000, 3_100_000, 40_000_000] {
            std::fs::write(&file, vec![0; bytes])?;
            let found = estimate_with_probe(&project, &probe)?;
            assert!(found.estimated_bytes < found.capacity_bytes, "{found:?}");
            rates.push(found.video_bitrate);
        }
        assert!(
            matches!(rates[..], [first, second, third] if first == second && third < first),
            "{rates:?}"
        );
        Ok(())
    }

    /// The subtitles of a text file count about as large as they are drawn; a film with 32 languages of them leaves its
    /// video less of the disc.
    #[test]
    fn many_subtitles_take_their_room_too() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("subtitle-room")?;
        let path = dir.path().join("film.srt");
        // As large as a film's with 1500 subtitles.
        std::fs::write(&path, vec![b' '; 130_000])?;
        let mut project = film(DiscKind::Dvd)?;
        project.settings.capacity = Capacity::Dvd5;
        let asset = project.add_asset(&path)?;
        let rate_with = |project: &mut Project, tracks: usize| -> Result<u32, Box<dyn Error>> {
            let timeline = project.timelines.values_mut().next().ok_or("timeline")?;
            timeline.subtitles = vec![
                SubtitleTrack {
                    asset,
                    stream: 0,
                    language: String::new(),
                    group: 0,
                    spans: Vec::new(),
                };
                tracks
            ];
            Ok(budget_with_probe(project, &probe)?.video_bitrate)
        };
        let plain = rate_with(&mut project, 0)?;
        assert_eq!(rate_with(&mut project, 3)?, plain);
        let many = rate_with(&mut project, 32)?;
        assert!(
            Extras::of(&project, &probe)
                .subtitle_bytes
                .abs_diff(32 * 6_000_000)
                < 1_000_000
        );
        assert!(many + 150_000 < plain, "{many} {plain}");
        Ok(())
    }
}
