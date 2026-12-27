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
//!
//! M6.1556: what a picture is coded in is remembered between runs of the program too, in the media cache's facts (the command
//! line coded every such menu again for each check and build): by the picture drawn, how it is coded, and the version of the
//! encoders ([`SAMPLE_VERSION`], pinned by a test) and of DiscCraft. What is read from there is taken as what may be damaged:
//! anything a start cannot be coded in is coded again. The build codes each menu as large as it is whatever the answer; the
//! answer sets what the disc is estimated at, and the titles' rate where it is fitted to the disc
//! ([`crate::prepare`]'s `capacity_bits`), so it has to be the one this program codes.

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
/// How many menus' and pictures' sizes are remembered, at the least ([`room_for`]).
const KNOWN_MENUS: usize = 64;
/// And at the most.
const MOST_KNOWN_MENUS: usize = 1_000;
/// M6.1556: the version of what the pictures of menus are coded in ([`Sample`]) as it is remembered between runs of the
/// program ([`sample_about`]): raised whenever the encoders, [`coded`] or [`Sample::of`] make another of a picture, so that
/// what an older program found is not taken. The test `what_the_encoders_make_is_pinned_beside_the_version` pins what they
/// make of a few pictures beside it.
const SAMPLE_VERSION: u32 = 1;
/// The kind of answer they are remembered as ([`disccraft_transcode::remember_answer`]).
const SAMPLE_KIND: &str = "stillmenu";
/// The most bytes a GOP of the start of a menu's video that is remembered may have (what is read from a file may be damaged
/// or written by another program): one of 4.5 seconds at a Blu-ray's 40 Mbit/s is 22.5 MB.
const MOST_GOP_BYTES: u64 = 64 << 20;
/// And the most pictures: 4.5 seconds of 60 a second are 270.
const MOST_GOP_PICTURES: u64 = 1_000;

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

    /// M6.1556: as it is remembered between runs of the program: its numbers.
    fn text(self) -> String {
        let Self {
            first,
            second,
            later,
            first_pictures,
            pictures,
        } = self;
        format!("{first} {second} {later} {first_pictures} {pictures}")
    }

    /// What [`Sample::text`] wrote, when it is what the start of a menu's video can be coded in; `None` for anything else
    /// (a damaged or hostile file: other than five numbers, or GOPs of no bytes or pictures, or of more than any of a start
    /// has: [`MOST_GOP_BYTES`], [`MOST_GOP_PICTURES`]).
    fn of_text(text: &str) -> Option<Self> {
        let numbers: Vec<u64> = text
            .split(' ')
            .map(str::parse)
            .collect::<Result<_, _>>()
            .ok()?;
        let [first, second, later, first_pictures, pictures] = numbers.as_slice() else {
            return None;
        };
        let bytes = [*first, *second, *later];
        let counted = [*first_pictures, *pictures];
        let fits = bytes
            .iter()
            .all(|bytes| (1..=MOST_GOP_BYTES).contains(bytes))
            && counted
                .iter()
                .all(|count| (1..=MOST_GOP_PICTURES).contains(count));
        fits.then_some(Self {
            first: *first,
            second: *second,
            later: *later,
            first_pictures: *first_pictures,
            pictures: *pictures,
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
    /// The pictures and documents of the project it may be drawn from, each with the size and the time of its file.
    /// M6.1539: one list for the keys of all the menus of the project as it is ([`slot_in`]): a project of 1,000 pictures
    /// had them in each of its menus' keys.
    pictures: Arc<[Stamped]>,
    /// The others it may be drawn from: its background, and the videos its buttons' pictures are of.
    own: Vec<Stamped>,
    thumbnails: Vec<MenuThumbnail>,
}

/// An asset a menu may be drawn from, with the size and the time of its file.
type Stamped = (Asset, Option<(u64, u64)>);

impl Key {
    fn of(project: &Project, menu: &Menu, coding: Coding) -> Self {
        let thumbnails = super::menu_thumbnails(project, menu);
        let background = match &menu.background {
            MenuBackground::Image { asset, .. } => Some(*asset),
            _ => None,
        };
        let is_picture = |asset: &&Asset| matches!(asset.kind, AssetKind::Image | AssetKind::Other);
        let drawn = |asset: &&Asset| {
            !is_picture(asset)
                && (Some(asset.id) == background
                    || thumbnails
                        .iter()
                        .any(|thumbnail| thumbnail.source.asset == asset.id))
        };
        let stamped = |asset: &Asset| {
            (
                asset.clone(),
                crate::subtitle_load::stamp(&asset.media_file()),
            )
        };
        let pictures = project.assets.values().filter(is_picture).map(stamped);
        let own = project.assets.values().filter(drawn).map(stamped);
        Self {
            coding,
            menu: menu.clone(),
            settings: project.settings.clone(),
            pictures: pictures.collect(),
            own: own.collect(),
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

/// How many menus' (and pictures') sizes are remembered while `project` is asked about: [`KNOWN_MENUS`], or as many as it has
/// menus whose pictures stand still ([`MOST_KNOWN_MENUS`] at the most). M6.1539: always the 64 at the most, as
/// [`crate::subtitle_load`]'s titles were (M6.1519), and the check and the estimate ask of all of a project's menus in turn:
/// with more of them, each was forgotten before it was asked about again, and each check drew and coded all of their
/// pictures again. What is kept of a menu is what it is drawn from (the key) and a few numbers.
fn room_for(project: &Project) -> usize {
    let menus = project.menus.values();
    let still = menus.filter(|menu| stands_still(menu)).count();
    still.clamp(KNOWN_MENUS, MOST_KNOWN_MENUS)
}

/// Where what is known of `key` is kept, `room` of them at the most ([`room_for`]); `None` when it cannot be (it is worked
/// out each time).
fn slot(key: &Key, room: usize) -> Option<Arc<Slot>> {
    let mut known = KNOWN.lock().ok()?;
    Some(slot_in(&mut known, key, room))
}

/// [`slot`] in `known`.
fn slot_in(known: &mut Vec<(Key, Arc<Slot>)>, key: &Key, room: usize) -> Arc<Slot> {
    if let Some((_, slot)) = known.iter().find(|(other, _)| other == key) {
        return Arc::clone(slot);
    }
    if known.len() >= room {
        // (The oldest that is known goes; what is worked out stays.)
        if let Some(old) = known
            .iter()
            .position(|(_, slot)| slot.answer.get().is_some())
        {
            let _ = known.remove(old);
        }
    }
    let slot = Arc::new(Slot::default());
    let mut key = key.clone();
    // (M6.1539: the pictures of the project as it is, kept once for the keys of all its menus, asked about in turn.)
    if let Some((last, _)) = known.last()
        && last.pictures == key.pictures
    {
        key.pictures = Arc::clone(&last.pictures);
    }
    known.push((key, Arc::clone(&slot)));
    slot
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
    let room = room_for(project);
    let answer = match slot(&key, room) {
        None => sampled(project, menu, &key.coding, room),
        Some(slot) => match slot.answer.get() {
            Some(known) => *known,
            None if !disccraft_transcode::waits_for_answers() => {
                if ahead((project, &mut None), menu, (&key, room), &slot) {
                    disccraft_transcode::note_not_waited();
                    return StillVideo::NotYet;
                }
                slot.answer.get().copied().flatten()
            }
            None => {
                slot.started.store(true, Ordering::Release);
                *slot
                    .answer
                    .get_or_init(|| sampled(project, menu, &key.coding, room))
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

/// Starts working out on a thread of its own what the video of `menu` (`key`, with `room` for so many: [`room_for`]) is coded
/// in, unless a thread works it out already. Whether it is not known yet. The thread has a copy of `project` (`copy`: one for
/// all the threads started with it).
fn ahead(
    (project, copy): (&Project, &mut Option<Arc<Project>>),
    menu: &Menu,
    (key, room): (&Key, usize),
    slot: &Arc<Slot>,
) -> bool {
    if slot.started.swap(true, Ordering::AcqRel) {
        return slot.answer.get().is_none();
    }
    let sound = sound_path(project, menu);
    if let (Ok(mut ahead), Some(sound)) = (AHEAD.lock(), &sound) {
        ahead.push(sound.clone());
    }
    let project = Arc::clone(copy.get_or_insert_with(|| Arc::new(project.clone())));
    let (menu, coding) = (menu.clone(), key.coding.clone());
    let worked_out = Arc::clone(slot);
    let done = sound.clone();
    let spawned = std::thread::Builder::new()
        .name("disccraft-still-menu".to_owned())
        .spawn(move || {
            let _ = worked_out
                .answer
                .get_or_init(|| sampled(&project, &menu, &coding, room));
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
    let (room, mut copy) = (room_for(project), None);
    let mut paths = Vec::new();
    for menu in menus {
        let Some(play) = plays.get(&menu.id) else {
            continue;
        };
        let Some(coding) = Coding::of(project, menu, play) else {
            continue;
        };
        let key = Key::of(project, menu, coding);
        let Some(slot) = slot(&key, room) else {
            continue;
        };
        if slot.answer.get().is_none()
            && ahead((project, &mut copy), menu, (&key, room), &slot)
            && let Some(path) = sound_path(project, menu)
        {
            paths.push(path);
        }
    }
    paths
}

/// What the start of the video of `menu` is coded in as `coding` says: its picture drawn and coded (as one drawn before
/// was, when it is the same: `room` of them are remembered; M6.1556: and as one was in another run of the program). `None`
/// when it cannot be drawn or coded (the build says why).
fn sampled(project: &Project, menu: &Menu, coding: &Coding, room: usize) -> Option<Sample> {
    let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let play = Play::open(project, menu, MotionSource::Still, coding.format());
        let picture = play.first().ok()?;
        let size = (picture.width, picture.height);
        let drawn = (coding.clone(), picture_hash(&picture.rgb, size));
        let about = sample_about(&drawn, size);
        let sample = match known_sample(&drawn, &about) {
            Some(sample) => sample,
            None => {
                let _one = CODING.lock();
                // (Another thread may have coded the same picture while this one waited.)
                match known_sample(&drawn, &about) {
                    Some(sample) => sample,
                    None => {
                        let sample = Sample::of(&coded(&play, &picture.rgb, coding).ok()?.0)?;
                        disccraft_transcode::remember_answer(SAMPLE_KIND, &about, &sample.text());
                        sample
                    }
                }
            }
        };
        if let Ok(mut known) = DRAWN.lock()
            && !known.iter().any(|(other, _)| *other == drawn)
        {
            if known.len() >= room {
                let _ = known.remove(0);
            }
            known.push((drawn, sample));
        }
        Some(sample)
    }));
    found.ok().flatten()
}

/// M6.1556: what the [`Sample`] of a picture `drawn` (how it is coded and a hash of it) of `size` is remembered about between
/// runs of the program: with [`SAMPLE_VERSION`] and the release (a new one codes each once again).
fn sample_about((coding, hash): &(Coding, u64), (width, height): (u16, u16)) -> String {
    let release = disccraft_project::version::number();
    format!("{SAMPLE_VERSION} {release} {coding:?} {width}x{height} {hash:016x}")
}

/// What the picture `drawn` is coded in, when it is known: drawn before in this run, or remembered from another under `about`
/// ([`sample_about`]). M6.1556: the check and the estimate of a project of 100 menus whose pictures stand still coded all of
/// them again in each run (half a minute on a busy PC), and the command line runs once for each build.
fn known_sample(drawn: &(Coding, u64), about: &str) -> Option<Sample> {
    let before = DRAWN.lock().ok().and_then(|known| {
        known
            .iter()
            .find(|(other, _)| other == drawn)
            .map(|(_, sample)| *sample)
    });
    before.or_else(|| Sample::of_text(&disccraft_transcode::remembered_answer(SAMPLE_KIND, about)?))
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
/// its pictures; and the video.
fn coded(
    play: &Play<'_>,
    rgb: &[u8],
    coding: &Coding,
) -> Result<(Vec<(u64, u64)>, Vec<u8>), TranscodeError> {
    let (num, den) = coding.format().rate();
    let per_second = f64::from(num) / f64::from(den.max(1));
    // `as`: a few hundred.
    let frames = (SAMPLE_SECONDS * per_second).ceil() as u64;
    let mut groups: Vec<(u64, u64)> = Vec::new();
    let data = match coding {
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
            data
        }
        Coding::Hd(options) => {
            // H.264 of a detailed picture takes a second or more to code a second of it, and is coded at its rate: when its
            // first GOP comes near that, it is counted at it.
            if options.codec == HdCodec::H264 {
                // `as`: a few dozen.
                let first = hd_groups(options, rgb, per_second.ceil() as u64 + 1)?;
                let average = f64::from(options.target_kbps) * 1000.0;
                let near = Sample::of(&first.0)
                    .is_some_and(|sample| sample.rate(per_second) >= NEAR_THE_RATE * average);
                if near {
                    return Ok(first);
                }
            }
            let (found, data) = hd_groups(options, rgb, frames)?;
            groups = found;
            data
        }
    };
    Ok((groups, data))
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
/// that does not move has its two fields of one moment): each its bytes and its pictures; and the video.
fn hd_groups(
    options: &HdOptions,
    rgb: &[u8],
    frames: u64,
) -> Result<(Vec<(u64, u64)>, Vec<u8>), TranscodeError> {
    let mut encoder = H264Frames::of_fields(options, None)?;
    for _ in 0..frames {
        encoder.push_rgb(rgb)?;
    }
    let (data, units) = encoder.finish_in_time(&mut |again, encoder| {
        again.into_iter().try_for_each(|_| encoder.push_rgb(rgb))
    })?;
    let mut groups = Vec::new();
    for unit in &units {
        add_to(&mut groups, unit.keyframe, u64::from(unit.len));
    }
    Ok((groups, data))
}

#[cfg(test)]
#[allow(clippy::indexing_slicing)]
mod tests {
    use std::error::Error;
    use std::path::Path;

    use disccraft_project::{BdCodec, BdVideo, DiscKind, MenuBackground, MenuId, Project};
    use disccraft_test_support::pins::{encoders_pinned_here, fnv1a};

    use super::{Coding, MotionSource, Play, Sample, StillVideo, still_video};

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

    /// M6.1539: the menus of a project of more menus whose pictures stand still than [`super::KNOWN_MENUS`], asked about in
    /// turn twice, are all known the second time (they were forgotten before they were asked about again: each check drew
    /// and coded every picture again); another menu takes the place of the oldest one worked out, and the pictures coded
    /// are remembered as many.
    #[test]
    fn every_menu_of_a_large_project_is_remembered() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let sound = project.add_asset(Path::new("sound.wav"))?;
        for at in 0..150 {
            let picture = project.add_asset(Path::new(&format!("picture-{at}.png")))?;
            let menu = project.add_menu(None)?;
            let found = project.menu_mut(menu).ok_or("menu")?;
            found.background = MenuBackground::image(picture);
            found.audio = Some(sound);
        }
        // (A menu whose picture does not stand still takes no room.)
        let _ = project.add_menu(None)?;
        let coding = super::Coding::Dvd {
            standard: disccraft_transcode::Standard::Ntsc,
            rates: (6_000_000, 8_000_000),
            wide: false,
        };
        let keys: Vec<super::Key> = project
            .menus
            .values()
            .filter(|menu| super::stands_still(menu))
            .map(|menu| super::Key::of(&project, menu, coding.clone()))
            .collect();
        let room = super::room_for(&project);
        assert_eq!(room, 150);
        assert_eq!(super::room_for(&Project::default()), super::KNOWN_MENUS);
        let mut known = Vec::new();
        let first: Vec<_> = keys
            .iter()
            .map(|key| {
                let slot = super::slot_in(&mut known, key, room);
                let _ = slot.answer.set(None);
                slot
            })
            .collect();
        for (key, before) in keys.iter().zip(&first) {
            let again = super::slot_in(&mut known, key, room);
            assert!(
                std::sync::Arc::ptr_eq(&again, before),
                "a menu was forgotten"
            );
        }
        assert_eq!(known.len(), 150);
        // (The project's 150 pictures are kept once for all of them.)
        let pictures = known.first().map(|(key, _)| &key.pictures).ok_or("key")?;
        assert_eq!(pictures.len(), 150);
        assert!(
            known
                .iter()
                .all(|(key, _)| std::sync::Arc::ptr_eq(&key.pictures, pictures))
        );
        // Another menu's, when as many are known as there is room for, takes the place of the oldest one worked out.
        let mut other = project.clone();
        let menu = other.menus.values_mut().next().ok_or("menu")?;
        menu.name = "Another".to_owned();
        let menu = other.menus.values().next().ok_or("menu")?;
        let other = super::Key::of(&other, menu, coding);
        let _ = super::slot_in(&mut known, &other, room);
        assert_eq!(known.len(), 150);
        let oldest = known.first().map(|(key, _)| key);
        assert!(oldest.is_some_and(|key| Some(key) == keys.get(1)));
        Ok(())
    }

    /// A picture of `size` at `path` for [`what_the_encoders_make_is_pinned_beside_the_version`]: a gradient, and in its
    /// middle a square whose every pixel is another.
    fn pinned_picture(path: &Path, (width, height): (u32, u32)) -> Result<(), Box<dyn Error>> {
        let file = std::io::BufWriter::new(std::fs::File::create(path)?);
        let mut encoder = png::Encoder::new(file, width, height);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut seed = 0x1556_u32;
        let mut pixels = Vec::new();
        for y in 0..height {
            for x in 0..width {
                let square = (width / 3..width * 2 / 3).contains(&x)
                    && (height / 3..height * 2 / 3).contains(&y);
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let noise = (seed >> 24) as u8;
                let across = (x * 255 / width.max(1)) as u8;
                let down = (y * 255 / height.max(1)) as u8;
                pixels.extend(if square {
                    [noise, noise / 2, 255 - noise]
                } else {
                    [across, down, 128]
                });
            }
        }
        encoder.write_header()?.write_image_data(&pixels)?;
        Ok(())
    }

    /// M6.1556: what the encoders make of the start of a still menu's video, pinned beside [`super::SAMPLE_VERSION`]: what
    /// the menus' pictures are coded in is remembered between runs of the program under that version, and is taken while
    /// the program codes them so (an older one's otherwise). The menu's picture drawn, the video coded of it and the
    /// [`Sample`] counted of that, on a DVD and on a Blu-ray in H.264 (1080p and 1080i) and in MPEG-2.
    ///
    /// When the video or the sample is another, the encoders or the counting changed: raise the version and pin the new
    /// numbers. When only the picture drawn is another (the menus are drawn otherwise), pin the new numbers alone: the
    /// samples are remembered by the pictures' hashes. M6.1564: elsewhere than where they were pinned
    /// ([`disccraft_test_support::pins::encoders_pinned_here`]), each sample is one that is remembered as it is, and the
    /// video is the same when coded again.
    #[test]
    fn what_the_encoders_make_is_pinned_beside_the_version() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("disccraft-still-menu-pinned")?;
        let sound = dir.path().join("sound.wav");
        silence(&sound, 10)?;
        let discs = [
            (DiscKind::Dvd, BdVideo::Sd, BdCodec::Auto, (720, 480)),
            (
                DiscKind::BluRay,
                BdVideo::Hd1080p23,
                BdCodec::H264,
                (1920, 1080),
            ),
            (
                DiscKind::BluRay,
                BdVideo::Hd1080i59,
                BdCodec::H264,
                (1920, 1080),
            ),
            (
                DiscKind::BluRay,
                BdVideo::Hd1080p23,
                BdCodec::Mpeg2,
                (1920, 1080),
            ),
        ];
        let mut found = Vec::new();
        for (at, (kind, video, codec, size)) in discs.into_iter().enumerate() {
            let background = dir.path().join(format!("picture-{at}.png"));
            pinned_picture(&background, size)?;
            let (mut project, id) = still_menu((kind, video), &background, &sound)?;
            project.settings.bd_codec = codec;
            let menu = project.menu(id).ok_or("menu")?;
            let plays = super::super::plays(&project, &super::super::room::sound_seconds);
            let play = plays.get(&id).ok_or("play")?;
            let coding = Coding::of(&project, menu, play).ok_or("coding")?;
            let play = Play::open(&project, menu, MotionSource::Still, coding.format());
            let picture = play.first()?;
            let (groups, video) = super::coded(&play, &picture.rgb, &coding)?;
            let sample = Sample::of(&groups).ok_or("sample")?;
            if !encoders_pinned_here() {
                assert_eq!(Sample::of_text(&sample.text()), Some(sample), "disc {at}");
                let (_, again) = super::coded(&play, &picture.rgb, &coding)?;
                assert!(again == video, "disc {at}: the same video coded again");
            }
            found.push((fnv1a(&picture.rgb), fnv1a(&video), sample.text()));
        }
        if !encoders_pinned_here() {
            return Ok(());
        }
        let pinned: [(u64, u64, &str); 4] = [
            (
                0x6aaa_169b_2b6e_89d6,
                0xfaf3_c9ed_6503_2a5d,
                "82135 149383 133827 16 18",
            ),
            (
                0x9e83_608c_88e6_6581,
                0x6a64_04c8_4bfc_5b25,
                "625613 560910 560910 24 24",
            ),
            (
                0x9e83_608c_88e6_6581,
                0xfe44_c5c3_25e2_2e67,
                "639243 569927 569927 30 30",
            ),
            (
                0x9e83_608c_88e6_6581,
                0xfd05_de35_0a34_7099,
                "589349 439127 786776 22 22",
            ),
        ];
        let pinned: Vec<_> = pinned
            .into_iter()
            .map(|(drawn, video, sample)| (drawn, video, sample.to_owned()))
            .collect();
        let shown: Vec<String> = found
            .iter()
            .map(|(drawn, video, sample)| format!("({drawn:#018x}, {video:#018x}, \"{sample}\"),"))
            .collect();
        assert_eq!(
            (super::SAMPLE_VERSION, &found),
            (1, &pinned),
            "a still menu's start is coded or counted otherwise: the samples remembered between runs are not what the \
             program makes now. Raise SAMPLE_VERSION in crates/dvd/src/menus/still_size.rs and pin these with it there \
             (on Windows on x86-64 with AVX2 and FMA; when only the pictures' hashes, the first numbers, are another, pin \
             them alone):\n{}",
            shown.join("\n")
        );
        Ok(())
    }

    /// M6.1556: what a menu's picture is coded in is remembered under what it is about ([`super::sample_about`]: the
    /// version, how it is coded and the picture's hash) and taken from there when the program has forgotten it, as another
    /// run of it does. What is remembered there is read as what may be damaged or hostile: anything but five numbers that
    /// a start can have is coded again (and the true answer remembered), without a panic. One that can be is taken as it
    /// is: the menu is counted otherwise (and the build codes it as large as it is: `still_menus_kept`). One remembered by
    /// another version is not taken.
    #[test]
    fn a_still_menus_size_is_taken_as_remembered_and_coded_again_when_damaged()
    -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("disccraft-still-menu-remembered")?;
        let sound = dir.path().join("sound.wav");
        silence(&sound, 10)?;
        let background = dir.path().join("picture.png");
        // (A picture of its own: what is remembered is the process's.)
        pinned_picture(&background, (720, 476))?;
        let (project, id) = still_menu((DiscKind::Dvd, BdVideo::Sd), &background, &sound)?;
        let menu = project.menu(id).ok_or("menu")?;
        let plays = super::super::plays(&project, &super::super::room::sound_seconds);
        let play = plays.get(&id).ok_or("play")?;
        let coding = Coding::of(&project, menu, play).ok_or("coding")?;
        let drawn_play = Play::open(&project, menu, MotionSource::Still, coding.format());
        let picture = drawn_play.first()?;
        let size = (picture.width, picture.height);
        let drawn = (coding.clone(), super::picture_hash(&picture.rgb, size));
        let about = super::sample_about(&drawn, size);
        let forget = || {
            if let Ok(mut known) = super::DRAWN.lock() {
                known.retain(|(other, _)| *other != drawn);
            }
        };
        let remembered = || disccraft_transcode::remembered_answer(super::SAMPLE_KIND, &about);
        let sampled = || super::sampled(&project, menu, &coding, super::KNOWN_MENUS);
        assert_eq!(remembered(), None);
        let coded = sampled().ok_or("coded")?;
        assert_eq!(remembered(), Some(coded.text()));
        // Another run of the program: taken as remembered.
        forget();
        assert_eq!(sampled(), Some(coded));
        // Damaged or hostile: coded again, and what it is remembered.
        let largest = format!("{} 1 1 1 1", super::MOST_GOP_BYTES + 1);
        let many = format!("1 1 1 1 {}", super::MOST_GOP_PICTURES + 1);
        let hostile = [
            "",
            "-1 2 3 4 5",
            "NaN NaN NaN NaN NaN",
            "inf 1 1 1 1",
            "1e400 1 1 1 1",
            "1.5 1 1 1 1",
            "18446744073709551615 1 1 1 1",
            "18446744073709551616 1 1 1 1",
            "0 0 0 0 0",
            "1 1 1 0 1",
            "1 2 3",
            "1 2 3 4 5 6",
            " 1 2 3 4 5",
            "1  2 3 4 5",
            "a b c d e",
            largest.as_str(),
            many.as_str(),
        ];
        for text in hostile {
            disccraft_transcode::remember_answer(super::SAMPLE_KIND, &about, text);
            forget();
            assert_eq!(sampled(), Some(coded), "{text:?}");
            assert_eq!(remembered(), Some(coded.text()), "{text:?}");
        }
        // One that can be is taken (it is not coded again), and counted.
        let other = Sample {
            later: coded.later * 2,
            ..coded
        };
        disccraft_transcode::remember_answer(super::SAMPLE_KIND, &about, &other.text());
        forget();
        assert_eq!(sampled(), Some(other));
        // Of another version: not taken.
        forget();
        disccraft_transcode::remember_answer(super::SAMPLE_KIND, &about, &coded.text());
        let older = about.replacen(&format!("{} ", super::SAMPLE_VERSION), "0 ", 1);
        assert_ne!(older, about);
        disccraft_transcode::remember_answer(super::SAMPLE_KIND, &older, &other.text());
        assert_eq!(sampled(), Some(coded));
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
