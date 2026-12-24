//! M6.1420: what the video of a menu whose picture stands still under its sound takes of the disc. It was counted at the
//! rate a moving menu's video is coded at (6 Mbit/s on a DVD, 15 on a Blu-ray in HD), and such a picture is coded in much
//! less: a plain one in 0.7 Mbit/s on a DVD and 0.8 on a Blu-ray in H.264, a photo in 3.6 on a DVD and 11.6 on a Blu-ray in
//! MPEG-2. Its GOPs are all alike after the first two or three, so the first seconds of it are coded as the build codes
//! them, and the rest of it is counted as large as the last of those GOPs, a little larger; one that comes near the rate is
//! counted at it at least (a photo in a Blu-ray's H.264 is coded at the rate).
//!
//! Coding them takes a second or two in HD, so what is found is remembered while the menu and what it is drawn from stay as
//! they are (and while its picture stays as it is: an edit of its links draws it again, and does not code it). As
//! [`crate::subtitle_load`], a thread that does not wait ([`disccraft_transcode::NoWait`]: the window's) is not told it while
//! it is worked out on a thread of its own, and counts the menu at its video's peak rate meanwhile, which is more; what the
//! user asks to be checked waits for it ([`crate::still_looked_at`]). The build, Transcode Now, the estimate and the window's
//! transcode status (all of which wait) count the same.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use disccraft_project::{
    Asset, AssetKind, DiscSettings, Menu, MenuBackground, MenuThumbnail, Project,
};
use disccraft_psmux::es::parse_video;
use disccraft_transcode::hd::{H264Frames, HdCodec, HdOptions};
use disccraft_transcode::{Standard, TranscodeError};

use super::play::{Play, PlayFormat};
use super::room::PlayOnDisc;
use super::{MotionSource, run_on_disc};

/// How long the start of a menu's video is that is coded, seconds: four GOPs of a Blu-ray's (a second at most) and a part of
/// a fifth, seven of a DVD's.
const SAMPLE_SECONDS: f64 = 4.5;
/// How much larger than the last GOPs of its start the later ones of a menu are counted: an HD menu's MPEG-2 grew by 1.5
/// percent from its third GOP to its fifth (a photo of a crowd), and stayed so.
const LATER_MARGIN: f64 = 1.03;
/// The part of its average rate from which the GOPs of a menu's start are taken to come to that rate later: those of an HD
/// menu's H.264 of a photo of a crowd were 75 to 94 percent of it and grew, then were about it (whose of a plain picture
/// stay as they are, and a DVD's and an HD menu's MPEG-2 are no more than about two thirds of it: their buffer holds no
/// larger picture).
const NEAR_THE_RATE: f64 = 0.7;
/// How much more than its average rate a menu's video coded near it is counted: an HD menu's H.264 of a detailed picture
/// came to 14.97 and 14.98 Mbit/s of its 15 in two and a half minutes (a photo of a crowd, and a picture of noise).
const AT_THE_RATE: f64 = 1.02;
/// How many menus' and pictures' sizes are remembered, at the most.
const KNOWN_MENUS: usize = 64;

/// How a menu's video is coded.
#[derive(Clone, Debug, PartialEq)]
enum Coding {
    /// A DVD's, or a Blu-ray disc's with standard-definition menus: MPEG-2 of `standard` at the average and the peak rate,
    /// 16:9 or not.
    Dvd {
        standard: Standard,
        rates: (u32, u32),
        wide: bool,
    },
    /// A Blu-ray disc's with HD menus.
    Hd(HdOptions),
}

impl Coding {
    /// Of `menu` on `project`'s disc, played as `play` says. `None` on a Blu-ray in HD whose menus are not coded.
    fn of(project: &Project, menu: &Menu, play: &PlayOnDisc) -> Option<Self> {
        let settings = &project.settings;
        if settings.kind == disccraft_project::DiscKind::BluRay && settings.bd_video.hd().is_some()
        {
            return super::hd_menu_options(settings).map(Self::Hd);
        }
        Some(Self::Dvd {
            standard: super::transcode_standard(crate::ifo_standard(settings.standard)),
            rates: play.rates,
            wide: project.menu_wide_on_disc(menu),
        })
    }

    fn format(&self) -> PlayFormat<'_> {
        match self {
            Self::Dvd { standard, .. } => PlayFormat::Dvd(*standard),
            Self::Hd(options) => PlayFormat::Hd(options),
        }
    }
}

/// What the start of a menu's video is coded in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Sample {
    /// The bytes of its first GOP, and of its second.
    first: u64,
    second: u64,
    /// The most bytes of a GOP after those two (of the second when there are no more).
    later: u64,
    /// The pictures of its first GOP (a DVD's has 16 of the 18 of the others: the B pictures before its first are in none),
    /// and the fewest of one after it.
    first_pictures: u64,
    pictures: u64,
}

impl Sample {
    /// Of the GOPs `groups` of a video, each its bytes and its pictures, in their order; the last one may have been cut.
    fn of(groups: &[(u64, u64)]) -> Option<Self> {
        let whole = match groups.split_last() {
            Some((_, whole)) if !whole.is_empty() => whole,
            _ => groups,
        };
        let bytes = |at: usize| whole.get(at).map(|(bytes, _)| *bytes);
        let first = bytes(0)?;
        let second = bytes(1).unwrap_or(first);
        let later = whole
            .iter()
            .skip(2)
            .map(|(bytes, _)| *bytes)
            .max()
            .unwrap_or(second);
        let first_pictures = whole.first().map(|(_, pictures)| *pictures)?;
        let pictures = whole.iter().skip(1).map(|(_, pictures)| *pictures).min();
        Some(Self {
            first,
            second,
            later,
            first_pictures,
            pictures: pictures.unwrap_or(first_pictures).max(1),
        })
    }

    /// The bits a second of its GOPs after the first two, at `per_second` pictures a second.
    fn rate(self, per_second: f64) -> f64 {
        self.later as f64 * 8.0 * per_second / self.pictures as f64
    }

    /// The bits of video of `frames` on the disc whose GOPs start on each of `starts` as well as every [`Sample::pictures`]:
    /// each run from one of those starts to the next one as large as the start of the video is, its first two GOPs too.
    fn bits(self, frames: u64, starts: &[u64]) -> f64 {
        let later = self.later as f64 * LATER_MARGIN;
        let most = (self.first.max(self.second) as f64).max(later);
        let mut bounds: Vec<u64> = starts
            .iter()
            .copied()
            .filter(|start| *start < frames)
            .collect();
        bounds.sort_unstable();
        bounds.dedup();
        let mut from = 0_u64;
        let mut bytes = 0.0_f64;
        for to in bounds.into_iter().chain([frames]) {
            let after_the_first = to.saturating_sub(from).saturating_sub(self.first_pictures);
            let groups = after_the_first.div_ceil(self.pictures).saturating_add(1);
            let at_start = groups.min(2);
            bytes += most * at_start as f64 + later * (groups - at_start) as f64;
            from = to;
        }
        bytes * 8.0
    }
}

/// What a menu's picture and its coding are made of.
#[derive(Clone, PartialEq)]
struct Key {
    coding: Coding,
    menu: Menu,
    settings: DiscSettings,
    /// The pictures and documents it may be drawn from, the videos its buttons' pictures are of: each with the size and the
    /// time of its file.
    assets: Vec<(Asset, Option<(u64, u64)>)>,
    thumbnails: Vec<MenuThumbnail>,
}

impl Key {
    fn of(project: &Project, menu: &Menu, coding: Coding) -> Self {
        let thumbnails = super::menu_thumbnails(project, menu);
        let background = match &menu.background {
            MenuBackground::Image { asset, .. } => Some(*asset),
            _ => None,
        };
        let drawn = |asset: &&Asset| {
            matches!(asset.kind, AssetKind::Image | AssetKind::Other)
                || Some(asset.id) == background
                || thumbnails
                    .iter()
                    .any(|thumbnail| thumbnail.source.asset == asset.id)
        };
        let assets = project.assets.values().filter(drawn);
        let assets = assets.map(|asset| {
            (
                asset.clone(),
                crate::subtitle_load::stamp(&asset.media_file()),
            )
        });
        Self {
            coding,
            menu: menu.clone(),
            settings: project.settings.clone(),
            assets: assets.collect(),
            thumbnails,
        }
    }
}

/// Where what is known of a menu's video is kept.
#[derive(Default)]
struct Slot {
    /// `None`: its picture could not be drawn or coded.
    answer: OnceLock<Option<Sample>>,
    /// Whether a thread works it out (or has).
    started: AtomicBool,
}

/// What is known: each menu as it was asked about, the latest last.
static KNOWN: Mutex<Vec<(Key, Arc<Slot>)>> = Mutex::new(Vec::new());
/// What the pictures drawn are coded in: each by how it is coded and a hash of its picture.
static DRAWN: Mutex<Vec<((Coding, u64), Sample)>> = Mutex::new(Vec::new());
/// The sound files of the menus being worked out on threads of their own, once for each.
static AHEAD: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
/// Held while a menu is coded: one at a time (the encoders take all the processors).
static CODING: Mutex<()> = Mutex::new(());

/// Where what is known of `key` is kept; `None` when it cannot be (it is worked out each time).
fn slot(key: &Key) -> Option<Arc<Slot>> {
    let mut known = KNOWN.lock().ok()?;
    if let Some((_, slot)) = known.iter().find(|(other, _)| other == key) {
        return Some(Arc::clone(slot));
    }
    if known.len() >= KNOWN_MENUS {
        // (The oldest that is known goes; what is worked out stays.)
        if let Some(old) = known
            .iter()
            .position(|(_, slot)| slot.answer.get().is_some())
        {
            let _ = known.remove(old);
        }
    }
    let slot = Arc::new(Slot::default());
    known.push((key.clone(), Arc::clone(&slot)));
    Some(slot)
}

/// What the video of `menu` takes of the disc as it plays there (`play`), bits, when its picture stands still under its
/// sound.
pub(crate) enum StillVideo {
    /// Its picture moves (or it has no sound), or it could not be drawn or coded: it is counted at its rate.
    Moves,
    /// Its video, as big as it is coded.
    Bits(f64),
    /// It is being worked out on a thread of its own, for a thread that does not wait.
    NotYet,
}

/// Whether `menu`'s picture stands still under its sound: what is coded of it is one picture again and again.
pub(crate) fn stands_still(menu: &Menu) -> bool {
    menu.audio.is_some()
        && !matches!(menu.background, MenuBackground::Video { .. })
        && !menu.plays_buttons()
}

/// [`StillVideo`] of `menu`, which plays as `play` says on `project`'s disc.
pub(crate) fn still_video(project: &Project, menu: &Menu, play: &PlayOnDisc) -> StillVideo {
    if !stands_still(menu) {
        return StillVideo::Moves;
    }
    let Some(coding) = Coding::of(project, menu, play) else {
        return StillVideo::Moves;
    };
    let key = Key::of(project, menu, coding);
    let answer = match slot(&key) {
        None => sampled(project, menu, &key.coding),
        Some(slot) => match slot.answer.get() {
            Some(known) => *known,
            None if !disccraft_transcode::waits_for_answers() => {
                if ahead(project, menu, &key, &slot) {
                    disccraft_transcode::note_not_waited();
                    return StillVideo::NotYet;
                }
                slot.answer.get().copied().flatten()
            }
            None => {
                slot.started.store(true, Ordering::Release);
                *slot
                    .answer
                    .get_or_init(|| sampled(project, menu, &key.coding))
            }
        },
    };
    let Some(sample) = answer else {
        return StillVideo::Moves;
    };
    let (run, (num, den)) = run_on_disc(project, menu, play.seconds);
    let bits = sample.bits(run.frames(), &run.gop_starts());
    // A picture coded near its rate is coded at it in the end.
    let per_second = f64::from(num) / f64::from(den.max(1));
    let average = f64::from(play.rates.0);
    if sample.rate(per_second) < NEAR_THE_RATE * average {
        return StillVideo::Bits(bits);
    }
    StillVideo::Bits(bits.max(average * AT_THE_RATE * run.frames() as f64 / per_second))
}

/// Starts working out on a thread of its own what the video of `menu` (`key`) is coded in, unless a thread works it out
/// already. Whether it is not known yet.
fn ahead(project: &Project, menu: &Menu, key: &Key, slot: &Arc<Slot>) -> bool {
    if slot.started.swap(true, Ordering::AcqRel) {
        return slot.answer.get().is_none();
    }
    let sound = sound_path(project, menu);
    if let (Ok(mut ahead), Some(sound)) = (AHEAD.lock(), &sound) {
        ahead.push(sound.clone());
    }
    let (project, menu, coding) = (project.clone(), menu.clone(), key.coding.clone());
    let worked_out = Arc::clone(slot);
    let done = sound.clone();
    let spawned = std::thread::Builder::new()
        .name("disccraft-still-menu".to_owned())
        .spawn(move || {
            let _ = worked_out
                .answer
                .get_or_init(|| sampled(&project, &menu, &coding));
            forget(done.as_deref());
        });
    if spawned.is_err() {
        // (No thread: the next asker works it out.)
        slot.started.store(false, Ordering::Release);
        forget(sound.as_deref());
    }
    true
}

/// The sound file of `menu`.
fn sound_path(project: &Project, menu: &Menu) -> Option<PathBuf> {
    let asset = project.assets.get(&menu.audio?)?;
    Some(asset.media_file().into_owned())
}

/// The sound file `path` is not worked out any more (once).
fn forget(path: Option<&Path>) {
    if let (Ok(mut ahead), Some(path)) = (AHEAD.lock(), path)
        && let Some(at) = ahead.iter().position(|other| other == path)
    {
        let _ = ahead.remove(at);
    }
}

/// Whether the video of a menu with the sound file at `path` is being worked out on a thread of its own.
pub(crate) fn working_out_for(path: &Path) -> bool {
    AHEAD
        .lock()
        .is_ok_and(|ahead| ahead.iter().any(|other| other == path))
}

/// Whether any menu's video is being worked out on a thread of its own.
pub(crate) fn working_out() -> bool {
    AHEAD.lock().is_ok_and(|ahead| !ahead.is_empty())
}

/// The sound files of `project`'s menus whose pictures stand still and whose video is being worked out on a thread of its
/// own (those not known yet are started now): what Project Check and the estimate the user asks for wait for.
pub(crate) fn still_worked_out(project: &Project) -> Vec<PathBuf> {
    let menus: Vec<&Menu> = project
        .menus
        .values()
        .filter(|menu| stands_still(menu))
        .collect();
    if menus.is_empty() {
        return Vec::new();
    }
    let plays = super::plays(project, &super::room::sound_seconds);
    let mut paths = Vec::new();
    for menu in menus {
        let Some(play) = plays.get(&menu.id) else {
            continue;
        };
        let Some(coding) = Coding::of(project, menu, play) else {
            continue;
        };
        let key = Key::of(project, menu, coding);
        let Some(slot) = slot(&key) else {
            continue;
        };
        if slot.answer.get().is_none()
            && ahead(project, menu, &key, &slot)
            && let Some(path) = sound_path(project, menu)
        {
            paths.push(path);
        }
    }
    paths
}

/// What the start of the video of `menu` is coded in as `coding` says: its picture drawn and coded (as one drawn before
/// was, when it is the same). `None` when it cannot be drawn or coded (the build says why).
fn sampled(project: &Project, menu: &Menu, coding: &Coding) -> Option<Sample> {
    let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let play = Play::open(project, menu, MotionSource::Still, coding.format());
        let picture = play.first().ok()?;
        let drawn = (
            coding.clone(),
            picture_hash(&picture.rgb, (picture.width, picture.height)),
        );
        let known = DRAWN.lock().ok().and_then(|known| {
            known
                .iter()
                .find(|(other, _)| *other == drawn)
                .map(|(_, sample)| *sample)
        });
        if known.is_some() {
            return known;
        }
        let sample = {
            let _one = CODING.lock();
            Sample::of(&coded(&play, &picture.rgb, coding).ok()?)?
        };
        if let Ok(mut known) = DRAWN.lock() {
            if known.len() >= KNOWN_MENUS {
                let _ = known.remove(0);
            }
            known.push((drawn, sample));
        }
        Some(sample)
    }));
    found.ok().flatten()
}

/// A hash of the picture `rgb` of `size`.
fn picture_hash(rgb: &[u8], size: (u16, u16)) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    size.hash(&mut hasher);
    rgb.hash(&mut hasher);
    hasher.finish()
}

/// The GOPs of the first [`SAMPLE_SECONDS`] of `play`'s video, its picture `rgb`, coded as `coding` says: each its bytes and
/// its pictures.
fn coded(play: &Play<'_>, rgb: &[u8], coding: &Coding) -> Result<Vec<(u64, u64)>, TranscodeError> {
    let (num, den) = coding.format().rate();
    let per_second = f64::from(num) / f64::from(den.max(1));
    // `as`: a few hundred.
    let frames = (SAMPLE_SECONDS * per_second).ceil() as u64;
    let mut groups: Vec<(u64, u64)> = Vec::new();
    match coding {
        Coding::Dvd {
            standard, rates, ..
        } => {
            let mut data = Vec::new();
            let whole = 0..frames;
            let pieces = std::slice::from_ref(&whole);
            play.dvd_video((*standard, *rates), pieces, &[], &mut |piece| {
                data.extend_from_slice(piece);
                Ok(())
            })?;
            let video =
                parse_video(&data, 0).map_err(|error| TranscodeError::Encode(error.to_string()))?;
            for picture in &video.pictures {
                let bytes = u64::try_from(picture.len).unwrap_or(u64::MAX);
                add_to(&mut groups, picture.gop_start, bytes);
            }
        }
        Coding::Hd(options) => {
            // H.264 of a detailed picture takes a second or more to code a second of it, and is coded at its rate: when its
            // first GOP comes near that, it is counted at it.
            if options.codec == HdCodec::H264 {
                // `as`: a few dozen.
                let first = hd_groups(options, rgb, per_second.ceil() as u64 + 1)?;
                let average = f64::from(options.target_kbps) * 1000.0;
                let near = Sample::of(&first)
                    .is_some_and(|sample| sample.rate(per_second) >= NEAR_THE_RATE * average);
                if near {
                    return Ok(first);
                }
            }
            groups = hd_groups(options, rgb, frames)?;
        }
    }
    Ok(groups)
}

/// Adds a picture of `bytes` to the GOPs `groups` (each its bytes and its pictures): to the last one, unless it `starts` one.
fn add_to(groups: &mut Vec<(u64, u64)>, starts: bool, bytes: u64) {
    match groups.last_mut() {
        Some((sum, pictures)) if !starts => {
            *sum = sum.saturating_add(bytes);
            *pictures = pictures.saturating_add(1);
        }
        _ => groups.push((bytes, 1)),
    }
}

/// The GOPs of `frames` of the picture `rgb` coded with `options` as the build codes a menu's (`Play::hd_video`: a picture
/// that does not move has its two fields of one moment): each its bytes and its pictures.
fn hd_groups(
    options: &HdOptions,
    rgb: &[u8],
    frames: u64,
) -> Result<Vec<(u64, u64)>, TranscodeError> {
    let mut encoder = H264Frames::of_fields(options, None)?;
    for _ in 0..frames {
        encoder.push_rgb(rgb)?;
    }
    let (_, units) = encoder.finish_in_time(&mut |again, encoder| {
        again.into_iter().try_for_each(|_| encoder.push_rgb(rgb))
    })?;
    let mut groups = Vec::new();
    for unit in &units {
        add_to(&mut groups, unit.keyframe, u64::from(unit.len));
    }
    Ok(groups)
}

#[cfg(test)]
#[allow(clippy::indexing_slicing)]
mod tests {
    use std::error::Error;
    use std::path::Path;

    use disccraft_project::{BdVideo, DiscKind, MenuBackground, MenuId, Project};

    use super::{Sample, StillVideo, still_video};

    /// A picture of `size` at `path`: one colour, or (`noise`) every pixel another.
    fn picture(path: &Path, size: (u32, u32), noise: bool) -> Result<(), Box<dyn Error>> {
        let file = std::io::BufWriter::new(std::fs::File::create(path)?);
        let mut encoder = png::Encoder::new(file, size.0, size.1);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut seed = 0x2545_f491_u32;
        let pixels = (0..size.0 * size.1 * 3).map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            if noise { (seed >> 24) as u8 } else { 90 }
        });
        encoder
            .write_header()?
            .write_image_data(&pixels.collect::<Vec<u8>>())?;
        Ok(())
    }

    /// `seconds` of 48 kHz 16-bit stereo silence at `path`.
    fn silence(path: &Path, seconds: u32) -> Result<(), Box<dyn Error>> {
        let data = 48_000 * 4 * seconds;
        let mut wav = [b"RIFF", &(36 + data).to_le_bytes()[..], b"WAVEfmt "].concat();
        wav.extend(16_u32.to_le_bytes());
        wav.extend([1_u16, 2].map(u16::to_le_bytes).as_flattened());
        wav.extend(
            [48_000_u32, 48_000 * 4]
                .map(u32::to_le_bytes)
                .as_flattened(),
        );
        wav.extend([4_u16, 16].map(u16::to_le_bytes).as_flattened());
        wav.extend([b"data", &data.to_le_bytes()[..]].concat());
        wav.resize(wav.len() + data as usize, 0);
        std::fs::write(path, wav)?;
        Ok(())
    }

    /// A disc of `kind` in `video` with one menu: the picture at `background` behind it and the sound at `sound`, no
    /// duration of its own.
    fn still_menu(
        (kind, video): (DiscKind, BdVideo),
        background: &Path,
        sound: &Path,
    ) -> Result<(Project, MenuId), Box<dyn Error>> {
        let mut project = Project::default();
        project.settings.kind = kind;
        project.settings.bd_video = video;
        let picture = project.add_asset(background)?;
        let sound = project.add_asset(sound)?;
        let menu = project.add_menu(None)?;
        let found = project.menu_mut(menu).ok_or("menu")?;
        found.background = MenuBackground::image(picture);
        found.audio = Some(sound);
        Ok((project, menu))
    }

    /// What the video of the menu `id` of `project` is counted at, and what the build codes it in, bytes.
    fn counted_and_coded(
        project: &Project,
        id: MenuId,
        cache: &Path,
    ) -> Result<(f64, u64), Box<dyn Error>> {
        let menu = project.menu(id).ok_or("menu")?;
        let plays = super::super::plays(project, &super::super::room::sound_seconds);
        let play = plays.get(&id).ok_or("play")?;
        let StillVideo::Bits(bits) = still_video(project, menu, play) else {
            return Err("not counted".into());
        };
        let coded = match super::super::hd_menu_options(&project.settings) {
            Some(options) => {
                let made = super::super::encode_hd_motion_menu(project, menu, cache, &options)?;
                made.units.iter().map(|unit| u64::from(unit.len)).sum()
            }
            None => super::super::encode_motion_menu(project, menu, cache)?
                .video
                .len() as u64,
        };
        Ok((bits / 8.0, coded))
    }

    /// M6.1420: a still picture under 20 seconds of sound is counted at least as large as the build codes it and less than
    /// a third larger: a plain one and one whose every pixel is another, on a DVD and on a Blu-ray in HD (H.264 and
    /// MPEG-2). They were counted at the menus' rate: 6 Mbit/s on a DVD (the plain one was coded in 0.7) and 15 or 25 on a
    /// Blu-ray.
    #[test]
    fn a_still_menu_counts_about_as_large_as_it_is_coded() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("disccraft-still-menu-size")?;
        let sound = dir.path().join("sound.wav");
        silence(&sound, 20)?;
        let discs = [
            ((DiscKind::Dvd, BdVideo::Sd), (720, 480), false),
            ((DiscKind::Dvd, BdVideo::Sd), (720, 480), true),
            ((DiscKind::BluRay, BdVideo::Hd1080p23), (1920, 1080), false),
            ((DiscKind::BluRay, BdVideo::Hd1080p23), (1920, 1080), true),
            ((DiscKind::BluRay, BdVideo::Hd1080i59), (1920, 1080), true),
        ];
        for (at, (disc, size, noise)) in discs.into_iter().enumerate() {
            let background = dir.path().join(format!("picture-{at}.png"));
            picture(&background, size, noise)?;
            let (project, menu) = still_menu(disc, &background, &sound)?;
            let cache = dir.path().join(format!("cache-{at}"));
            let (counted, coded) = counted_and_coded(&project, menu, &cache)?;
            let coded = coded as f64;
            assert!(
                coded <= counted && counted < coded * 1.3,
                "{disc:?} {noise}: {counted} {coded}"
            );
        }
        Ok(())
    }

    /// The GOPs of a start that grow into the later ones (an HD menu's MPEG-2) are counted as large as those, and a short
    /// play has its first ones.
    #[test]
    fn a_play_is_as_large_as_its_gops() {
        let sample = Sample::of(&[(500, 28), (1_085, 28), (1_344, 28), (1_364, 28), (900, 23)]);
        let Some(sample) = sample else {
            return assert!(sample.is_some());
        };
        assert_eq!(
            sample,
            Sample {
                first: 500,
                second: 1_085,
                later: 1_364,
                first_pictures: 28,
                pictures: 28
            }
        );
        let later = 1_364.0 * super::LATER_MARGIN;
        // 4,496 pictures: 161 GOPs, of which the first two as large as the later ones.
        let bits = sample.bits(4_496, &[]);
        assert!((bits / 8.0 - 161.0 * later).abs() < 1.0, "{bits}");
        // A loop point at picture 14 starts a GOP: 1 before it, 161 after it.
        let bits = sample.bits(4_496, &[14]);
        assert!((bits / 8.0 - 162.0 * later).abs() < 1.0, "{bits}");
        // A first GOP larger than the later ones counts so at the start of each run, its second one too.
        let sample = Sample::of(&[(3_000, 18), (2_000, 18), (2_000, 18), (100, 3)]);
        let bits = sample.map(|sample| sample.bits(90, &[36]));
        assert_eq!(
            bits,
            Some((4.0 * 3_000.0 + 2_000.0 * super::LATER_MARGIN) * 8.0)
        );
        // A DVD's first GOP has 16 pictures, the others 18: 20 seconds are 34 GOPs.
        let sample = Sample::of(&[(11_733, 16), (12_309, 18), (12_309, 18), (10_297, 11)]);
        let bits = sample.map(|sample| sample.bits(600, &[]));
        assert_eq!(bits, Some(34.0 * 12_309.0 * super::LATER_MARGIN * 8.0));
    }
}
