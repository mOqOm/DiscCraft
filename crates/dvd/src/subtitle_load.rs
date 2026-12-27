//! M6.1408: what the subtitles of a title take of a disc's stream, and when: the segments of a Blu-ray's presentation
//! graphics as the build makes them (drawn text's from its pictures, a PGS or VobSub file's as they go on the disc), and a
//! DVD's subpictures with their packs. Project Check counted only so much a second for them (a hundredth of a Blu-ray's
//! stream more, three packs of a DVD's for each track once a second), and a title with many tracks of subtitles every half
//! second was said to fit and was late in the multiplexer: now what goes beside its video is counted where it is
//! ([`crate::clips_over_room`], the DVD's check of what it sends in time, and the peak of what DiscCraft converts at a rate
//! it works out itself).
//!
//! Drawing thousands of subtitles takes seconds, so what is found is remembered while the subtitles and how they are drawn
//! stay as they are, and the window's thread does not wait for it (M6.1367's [`disccraft_transcode::NoWait`]): it is worked
//! out on a thread of its own, and what the user asks to be checked waits for it ([`crate::still_looked_at`]).
//!
//! M6.1421: the build checks the project it makes the disc of, which has the language of its sound from the build's options,
//! and that does not change how subtitles are drawn: it is not what they are known by, or the build drew them all again. A
//! DVD's subpictures as they were drawn are kept for the build's multiplexer too ([`dvd_subtitles`], [`DRAWN_BYTES`] at the
//! most), which drew them once more.
//!
//! M6.1488: and a Blu-ray's drawn subtitles for its build ([`bd_subtitles`], [`DRAWN_BD_BYTES`] at the most), which drew
//! them once more too: their pictures packed as runs of pixels ([`PackedTracks`]), as drawn they take a 1080 frame's two
//! lines about 130 kB each.
//!
//! M6.1545: what the build keeps of them until it writes each title's clip is packed too ([`SubtitleTracks`]), a title's
//! tracks are drawn and packed one at a time, and the subtitles of a few titles at a time ([`MOST_DRAWN_AT_ONCE`]).

use crate::DvdError;
use crate::source::TitleSubtitles;
use disccraft_m2tsmux::Graphic;
use disccraft_menu::subtitle::CueBitmap;
use disccraft_project::{
    Asset, DiscKind, DiscSettings, Project, SubtitleColorSet, SubtitleTrack, Timeline,
    VideoStandard,
};
use std::hash::{BuildHasher, RandomState};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, PoisonError};

/// What the subtitles of a title take, from its start on.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Load {
    /// Of a Blu-ray's title: the units of its presentation graphics, all of its tracks', in the order they are decoded.
    pub(crate) graphics: Vec<Graphic>,
    /// Of a DVD's: each subpicture, when it is shown (27 MHz) and its packs, in that order.
    pub(crate) subpictures: Vec<(i64, u32)>,
}

/// What a title's subtitles are made of and drawn with. M6.1519: its tracks first, which tell one title's from another's
/// soonest (the keys of a project's titles all have the same settings, and finding one among hundreds compared them
/// whole with each).
#[derive(Clone, Debug, PartialEq)]
struct Key {
    tracks: Vec<SubtitleTrack>,
    /// The frame a Blu-ray's are drawn for (width, height); `None`: a DVD's subpictures.
    frame: Option<(u16, u16)>,
    colors: SubtitleColorSet,
    wide: bool,
    /// The disc's settings, but for the language of its sound (M6.1421).
    settings: DiscSettings,
    /// Each track's asset: its file, what tells the asset ([`Told`]) and the size and time of the file.
    assets: Vec<Option<(PathBuf, Told, Option<(u64, u64)>)>>,
}

/// M6.1544: what tells an asset, its subtitles' cues with it, from another: a hash of all of it, with a key of its own
/// (random, of this run). The rest of a [`Key`] (the tracks, which name their assets, and the settings) must be the same
/// too, so only the asset's own states before could be taken for it, each one in 2^64. The key held a copy of the asset,
/// and the titles remembered (up to [`MOST_KNOWN_TITLES`]) a copy of all their subtitles: in a project of 200 titles of
/// three tracks of 1,500 subtitles, 170 MB beside the project's 212 MB.
type Told = u64;

/// M6.1544: [`Told`] of `asset`.
fn told(asset: &Asset) -> Told {
    static KEY: OnceLock<RandomState> = OnceLock::new();
    KEY.get_or_init(RandomState::new).hash_one(asset)
}

impl Key {
    fn of(project: &Project, timeline: &Timeline, frame: Option<(u16, u16)>) -> Self {
        let assets = timeline.subtitles.iter().map(|track| {
            let asset = project.assets.get(&track.asset)?;
            let path = PathBuf::from(&asset.path);
            let stamp = stamp(&path);
            Some((path, told(asset), stamp))
        });
        let mut settings = project.settings.clone();
        settings.audio_language = None;
        Self {
            tracks: timeline.subtitles.clone(),
            frame,
            colors: project.subtitle_colors_or_default(timeline.subtitle_colors),
            wide: timeline.wide(&project.settings),
            settings,
            assets: assets.collect(),
        }
    }

    /// The files of its subtitles.
    fn paths(&self) -> Vec<PathBuf> {
        let assets = self.assets.iter().flatten();
        assets.map(|(path, ..)| path.clone()).collect()
    }
}

/// M6.1495: the size and time of each picture file the subtitles of `timeline` of `project` show (an image script's: read
/// when they are drawn). Not of what a [`Key`] is told by, which the window asks for over and over: it would look at each
/// of them each time (M6.1581: the check and the estimate look at them, [`load`]). M6.1544: of the project, as the key holds no cues.
fn pictures(project: &Project, timeline: &Timeline) -> Pictures {
    let assets = timeline.subtitles.iter();
    let assets = assets.filter_map(|track| project.assets.get(&track.asset));
    let cues = assets.flat_map(|asset| asset.cues.iter().flatten());
    cues.filter_map(|cue| cue.image.as_ref())
        .map(|image| stamp(Path::new(&image.path)))
        .collect()
}

/// The size and time of picture files.
type Pictures = Vec<Option<(u64, u64)>>;

/// Drawn subtitles kept for the build: which they are, their picture files as they were when they were drawn (M6.1495), and
/// they; the latest last.
type Drawn<T> = Mutex<Vec<(Key, Pictures, Arc<T>)>>;

/// The size and the time (nanoseconds) of the file at `path` (M6.1539: as the check's look saw it,
/// [`disccraft_transcode::file_stamp`]).
pub(crate) fn stamp(path: &Path) -> Option<(u64, u64)> {
    disccraft_transcode::file_stamp(path)
}

/// Where what is known of a title's subtitles is kept.
#[derive(Default)]
struct Slot {
    /// With the picture files they show as they were when it was worked out (M6.1581).
    answer: OnceLock<(Pictures, Arc<Load>)>,
    /// Whether a thread works it out (or has).
    started: AtomicBool,
}

/// What is known: each title's subtitles as they were asked about, the latest last.
type Known = Mutex<Vec<(Key, Arc<Slot>)>>;

static KNOWN: OnceLock<Known> = OnceLock::new();

/// The files of the subtitles being worked out on threads of their own, once for each.
static AHEAD: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// How many titles' subtitles are remembered, at the least ([`room_for`]).
const KNOWN_TITLES: usize = 64;
/// And at the most: more than a Blu-ray's titles (999).
const MOST_KNOWN_TITLES: usize = 1_000;

/// How many titles' subtitles are remembered while `project` is asked about: [`KNOWN_TITLES`], or as many as it has
/// timelines with subtitles ([`MOST_KNOWN_TITLES`] at the most). M6.1519: always the 64 at the most, and the window, the
/// check and the estimate ask of all of a project's titles in turn: with more of them, each was forgotten before it was
/// asked about again, and each check drew all of their subtitles again (a project of 200 timelines with 25 subtitles each:
/// the window's thread copied the project for each of the threads it started, and the longest pass of a check took 146
/// to 385 ms on this PC). What is kept of a title is what tells its subtitles (the key: M6.1544, no copy of them) and a
/// few numbers of each segment.
fn room_for(project: &Project) -> usize {
    let titles = project.timelines.values();
    let subtitled = titles
        .filter(|timeline| !timeline.subtitles.is_empty())
        .count();
    subtitled.clamp(KNOWN_TITLES, MOST_KNOWN_TITLES)
}

/// Where what is known of the subtitles `key` says is kept, `room` of them at the most ([`room_for`]); `None` when it
/// cannot be (they are worked out each time).
fn slot(key: &Key, room: usize) -> Option<Arc<Slot>> {
    let mut known = KNOWN.get_or_init(Mutex::default).lock().ok()?;
    Some(slot_in(&mut known, key, room))
}

/// [`slot`] in `known`.
fn slot_in(known: &mut Vec<(Key, Arc<Slot>)>, key: &Key, room: usize) -> Arc<Slot> {
    if let Some((_, slot)) = known.iter().find(|(other, _)| other == key) {
        return Arc::clone(slot);
    }
    if known.len() >= room {
        // (The oldest that is known goes; what is worked out stays.)
        let old = known
            .iter()
            .position(|(_, slot)| slot.answer.get().is_some());
        if let Some(old) = old {
            let _ = known.remove(old);
        }
    }
    let slot = Arc::new(Slot::default());
    known.push((key.clone(), Arc::clone(&slot)));
    slot
}

/// What the subtitles of `timeline` take on a Blu-ray's title drawn in a `frame` (width, height): its graphics. `None` while
/// it is worked out on a thread of its own, on a thread that does not wait ([`disccraft_transcode::NoWait`]).
pub(crate) fn bd_load(
    project: &Project,
    timeline: &Timeline,
    frame: (u16, u16),
) -> Option<Arc<Load>> {
    load(project, timeline, Some(frame))
}

/// What the subtitles of `timeline` take on a DVD: its subpictures. `None` as [`bd_load`].
pub(crate) fn dvd_load(project: &Project, timeline: &Timeline) -> Option<Arc<Load>> {
    load(project, timeline, None)
}

/// The frame a Blu-ray's `timeline` is drawn in, as the build makes it ([`crate::BdVideoFormat`]: an SD one's 720 wide).
pub(crate) fn bd_frame(project: &Project, timeline: &Timeline) -> (u16, u16) {
    let format = crate::BdVideoFormat::of_asset(project, timeline.video);
    let size = |pixels: u32| u16::try_from(pixels).unwrap_or(u16::MAX);
    match format {
        Some(format) => (size(format.width), size(format.height)),
        None if project.settings.standard == disccraft_project::VideoStandard::Pal => (720, 576),
        None => (720, 480),
    }
}

fn load(project: &Project, timeline: &Timeline, frame: Option<(u16, u16)>) -> Option<Arc<Load>> {
    if timeline.subtitles.is_empty() {
        return Some(Arc::default());
    }
    let key = Key::of(project, timeline, frame);
    let Some(slot) = slot(&key, room_for(project)) else {
        return Some(Arc::new(work_out(project, timeline, &key)));
    };
    let waits = disccraft_transcode::waits_for_answers();
    // M6.1581: a picture file changed since is looked at again by the check and the estimate, once in each of their looks
    // at the files; not by the window's thread, which asks over and over.
    let slot = match slot.answer.get() {
        Some((_, known)) if !waits => return Some(Arc::clone(known)),
        Some((shown, known)) if *shown == pictures(project, timeline) => {
            return Some(Arc::clone(known));
        }
        Some(_) => anew(&key, &slot, room_for(project)),
        None => slot,
    };
    if !waits {
        let known = ahead((project, &mut None), timeline, &key, &slot);
        if known.is_none() {
            disccraft_transcode::note_not_waited();
        }
        return known;
    }
    slot.started.store(true, Ordering::Release);
    let known = slot.answer.get_or_init(|| told_of(project, timeline, &key));
    Some(Arc::clone(&known.1))
}

/// M6.1581: where what is known is kept in place of `old`, whose answer is of picture files that have changed: a new
/// one, unless another thread has put one there already.
fn anew(key: &Key, old: &Arc<Slot>, room: usize) -> Arc<Slot> {
    let mut known = KNOWN
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    known.retain(|(_, slot)| !Arc::ptr_eq(slot, old));
    slot_in(&mut known, key, room)
}

/// [`work_out`], with the picture files as they were before.
fn told_of(project: &Project, timeline: &Timeline, key: &Key) -> (Pictures, Arc<Load>) {
    let shown = pictures(project, timeline);
    (shown, Arc::new(work_out(project, timeline, key)))
}

/// Starts working out on a thread of its own what the subtitles `key` of `timeline` of `project` say take, unless a thread
/// works it out already; what is known, when it is. M6.1519: the threads started for a project's titles together share a
/// copy of it (`copy`: made by the first of them), as they did not: one each, on the window's thread.
fn ahead(
    (project, copy): (&Project, &mut Option<Arc<Project>>),
    timeline: &Timeline,
    key: &Key,
    slot: &Arc<Slot>,
) -> Option<Arc<Load>> {
    if slot.started.swap(true, Ordering::AcqRel) {
        return slot.answer.get().map(|(_, known)| Arc::clone(known));
    }
    let paths = key.paths();
    if let Ok(mut ahead) = AHEAD.lock() {
        ahead.extend(paths.iter().cloned());
    }
    let project = Arc::clone(copy.get_or_insert_with(|| Arc::new(project.clone())));
    let (timeline, key) = (timeline.clone(), key.clone());
    let worked_out = Arc::clone(slot);
    let done = paths.clone();
    let spawned = std::thread::Builder::new()
        .name("disccraft-subtitle-load".to_owned())
        .spawn(move || {
            let _ = worked_out
                .answer
                .get_or_init(|| told_of(&project, &timeline, &key));
            forget(&done);
        });
    if spawned.is_err() {
        // (No thread: the next asker works it out.)
        slot.started.store(false, Ordering::Release);
        forget(&paths);
    }
    None
}

/// The files of `paths` are not worked out any more (once each).
fn forget(paths: &[PathBuf]) {
    if let Ok(mut ahead) = AHEAD.lock() {
        for path in paths {
            if let Some(at) = ahead.iter().position(|other| other == path) {
                let _ = ahead.remove(at);
            }
        }
    }
}

/// Whether the subtitles of the file at `path` are being worked out on a thread of their own.
pub(crate) fn working_out_for(path: &Path) -> bool {
    AHEAD
        .lock()
        .is_ok_and(|ahead| ahead.iter().any(|other| other == path))
}

/// Whether any title's subtitles are being worked out on a thread of their own.
pub(crate) fn working_out() -> bool {
    AHEAD.lock().is_ok_and(|ahead| !ahead.is_empty())
}

/// The files of the subtitles of `project`'s titles that are being worked out on threads of their own (those not known yet
/// are started now): what Project Check asks of them ([`crate::clips_over_room`], the DVD's own check, the bit rates of the
/// Blu-ray's titles).
pub(crate) fn still_worked_out(project: &Project) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let (room, mut copy) = (room_for(project), None);
    for timeline in project.timelines.values() {
        if timeline.subtitles.is_empty() {
            continue;
        }
        let frame = match project.settings.kind {
            DiscKind::BluRay => Some(bd_frame(project, timeline)),
            // (A DVD's are asked of where its video goes on the disc as it is.)
            DiscKind::Dvd if kept(project, timeline) => None,
            DiscKind::Dvd => continue,
        };
        let key = Key::of(project, timeline, frame);
        let Some(slot) = slot(&key, room) else {
            continue;
        };
        if slot.answer.get().is_some() {
            continue;
        }
        if ahead((project, &mut copy), timeline, &key, &slot).is_none() {
            paths.extend(key.paths());
        }
    }
    paths
}

/// Whether a clip of `timeline` goes on a DVD as it is.
fn kept(project: &Project, timeline: &Timeline) -> bool {
    let videos = timeline.videos().into_iter();
    let mut assets = videos.filter_map(|video| project.assets.get(&video));
    assets.any(|asset| crate::prepare::passes_through(project, &asset.media_file()))
}

/// What the subtitles of `timeline` (which `key` says) take: a Blu-ray's drawn in its frame, or (none) a DVD's, which are kept
/// for the build's multiplexer. Subtitles that cannot be read or drawn take nothing here (Project Check names them).
fn work_out(project: &Project, timeline: &Timeline, key: &Key) -> Load {
    // (As they are before they are read.)
    let pictures = pictures(project, timeline);
    let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        let _turn = drawing(project, timeline);
        work_out_now(project, timeline, (key, pictures))
    }));
    found.unwrap_or_default()
}

/// [`work_out`], once it is the title's turn ([`drawing`]).
fn work_out_now(project: &Project, timeline: &Timeline, (key, pictures): (&Key, Pictures)) -> Load {
    match key.frame {
        Some(frame) => {
            // M6.1488: kept for the build (a Blu-ray's; the frame is what tells it from a DVD's that goes as it is).
            let kept = project.settings.kind == DiscKind::BluRay;
            // M6.1545: one track at a time, its pictures packed as it is drawn (all of the title's were drawn first).
            let mut graphics = Vec::new();
            let mut packed = Vec::with_capacity(timeline.subtitles.len());
            let drawn = crate::streams::each_subtitle_track_sized(
                project,
                timeline,
                (0, frame),
                &mut |track| {
                    graphics.extend(track_graphics(&track, frame, 0));
                    if kept {
                        packed.push(PackedTrack::of(track));
                    }
                },
            );
            if drawn.is_err() {
                return Load::default();
            }
            // (As `subtitle_graphics` has them.)
            graphics.sort_by_key(|unit| unit.decoded);
            if kept {
                keep(
                    &DRAWN_BD,
                    (key, pictures, PackedTracks(packed)),
                    DRAWN_BD_BYTES,
                );
            }
            Load {
                graphics,
                subpictures: Vec::new(),
            }
        }
        None => {
            let standard = project.settings.standard;
            let loaded = crate::source::load_subtitles(project, timeline, 0, i64::MAX, standard);
            let Ok(loaded) = loaded else {
                return Load::default();
            };
            let subpictures = subpictures_of(&loaded);
            keep(&DRAWN, (key, pictures, loaded), DRAWN_BYTES);
            Load {
                graphics: Vec::new(),
                subpictures,
            }
        }
    }
}

/// M6.1545: how many subtitles are being drawn at once, all titles' together, at the most: as a title's tracks are drawn
/// one after another, each packed as it is drawn, a title counts the subtitles of its largest track ([`drawing`]; one of
/// more is drawn alone). Project Check started a thread for each title whose subtitles were not known, all at once, and
/// each held the pictures of all its subtitles as they were drawn (128 kB each of two lines in a 1080 frame): ten titles
/// of three tracks of 1,500 subtitles took 8.2 GB. 12,000 of them in a 1080 frame are some 1.5 GB, eight such tracks:
/// more than enough to keep the processor busy, as the drawing of one goes on several of its cores. (The tests' is
/// smaller, so that a few titles of a few subtitles are enough to fill it.)
const MOST_DRAWN_AT_ONCE: usize = if cfg!(test) { 1_000 } else { 12_000 };

/// How many subtitles are being drawn ([`drawing`]), and what tells a title waiting for its turn that one has ended.
static DRAWING: (Mutex<usize>, Condvar) = (Mutex::new(0), Condvar::new());

/// A title's turn to draw its subtitles ([`drawing`]), and how many they are: given back when it goes.
struct Turn(usize);

impl Drop for Turn {
    fn drop(&mut self) {
        let (drawing, ended) = &DRAWING;
        let mut drawn = drawing.lock().unwrap_or_else(PoisonError::into_inner);
        *drawn = drawn.saturating_sub(self.0);
        ended.notify_all();
    }
}

/// M6.1545: the turn of `timeline` of `project` to draw its subtitles, once those being drawn and those of its largest
/// track are not more than [`MOST_DRAWN_AT_ONCE`] (or none are being drawn).
fn drawing(project: &Project, timeline: &Timeline) -> Turn {
    let tracks = timeline.subtitles.iter();
    let cues = tracks.map(|track| {
        let asset = project.assets.get(&track.asset);
        let text = asset.filter(|asset| {
            crate::source::subtitle_file(Path::new(&asset.path))
                == crate::source::SubtitleFile::Text
        });
        // (A file's are read once: M6.1376.)
        let cues = text.and_then(|asset| {
            disccraft_menu::subtitle_file::track_cues(track, asset, &project.settings).ok()
        });
        cues.map_or(1, |cues| cues.len())
    });
    let count = cues.max().unwrap_or(1).clamp(1, MOST_DRAWN_AT_ONCE);
    let (drawing, ended) = &DRAWING;
    let mut drawn = drawing.lock().unwrap_or_else(PoisonError::into_inner);
    while *drawn > 0 && drawn.saturating_add(count) > MOST_DRAWN_AT_ONCE {
        drawn = ended.wait(drawn).unwrap_or_else(PoisonError::into_inner);
    }
    *drawn = drawn.saturating_add(count);
    #[cfg(test)]
    MOST_DRAWN.fetch_max(*drawn, Ordering::Relaxed);
    Turn(count)
}

/// M6.1545: the most subtitles that were drawn at once ([`drawing`]).
#[cfg(test)]
static MOST_DRAWN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// M6.1421: a DVD title's subtitles as they were drawn for the check (from the timeline's start to no end), and which they
/// are; the latest last.
type Kept = Drawn<TitleSubtitles>;

static DRAWN: Kept = Mutex::new(Vec::new());

/// M6.1421: how many bytes the DVD subpictures kept for the build take at the most, all titles' together: a subtitle of two
/// long lines takes about 4 kB, so about 8,000 of them (three tracks of a film of two hours). Those of a title that are
/// more are not kept, and the build draws them again.
const DRAWN_BYTES: usize = 32 << 20;

/// What is kept of drawn subtitles: how many bytes it holds.
trait Held {
    fn held(&self) -> usize;
}

impl Held for TitleSubtitles {
    fn held(&self) -> usize {
        self.bytes()
    }
}

/// Keeps the subtitles `drawn` of the title `key` says in `kept`, the oldest going while all that is kept is more than
/// `most` bytes.
fn keep<T: Held>(kept: &Drawn<T>, (key, pictures, drawn): (&Key, Pictures, T), most: usize) {
    let bytes = drawn.held();
    let Ok(mut kept) = kept.lock() else {
        return;
    };
    kept.retain(|(other, ..)| other != key);
    if bytes > most {
        return;
    }
    let mut held = kept.iter().fold(0_usize, |held, (.., other)| {
        held.saturating_add(other.held())
    });
    while held.saturating_add(bytes) > most && !kept.is_empty() {
        let (.., gone) = kept.remove(0);
        held = held.saturating_sub(gone.held());
    }
    kept.push((key.clone(), pictures, Arc::new(drawn)));
}

/// What is kept in `kept` of the subtitles `key` of `timeline` of `project` says. M6.1495: none when a picture file they
/// show was changed since: a build after the one the pictures were changed in still had them as they were.
fn kept_of<T>(
    kept: &Drawn<T>,
    key: &Key,
    (project, timeline): (&Project, &Timeline),
) -> Option<Arc<T>> {
    let (pictures, drawn) = {
        let kept = kept.lock().ok()?;
        let (_, pictures, drawn) = kept.iter().find(|(other, ..)| other == key)?;
        (pictures.clone(), Arc::clone(drawn))
    };
    (pictures == self::pictures(project, timeline)).then_some(drawn)
}

/// M6.1421: the subtitles of a DVD's `timeline` of `project` as [`crate::source::load_subtitles`] loads them for a title whose
/// video starts at `first_pts` and ends at `end` (27 MHz) in `standard`: from what was drawn of them for Project Check (by
/// [`dvd_load`]) where they are the same, else drawn now.
pub(crate) fn dvd_subtitles(
    project: &Project,
    timeline: &Timeline,
    (first_pts, end): (i64, i64),
    standard: VideoStandard,
) -> Result<TitleSubtitles, DvdError> {
    let kept = (standard == project.settings.standard && project.settings.kind == DiscKind::Dvd)
        .then(|| {
            kept_of(
                &DRAWN,
                &Key::of(project, timeline, None),
                (project, timeline),
            )
        })
        .flatten();
    if let Some(moved) = kept.and_then(|drawn| drawn.from(first_pts, end)) {
        return Ok(moved);
    }
    crate::source::load_subtitles(project, timeline, first_pts, end, standard)
}

/// M6.1488: a Blu-ray title's subtitles as they were drawn for the check (from the timeline's start on, in the frame of the
/// key), and which they are; the latest last.
type KeptTracks = Drawn<PackedTracks>;

static DRAWN_BD: KeptTracks = Mutex::new(Vec::new());

/// M6.1488: how many bytes the Blu-ray subtitles kept for the build take at the most, all titles' together: packed, a subtitle
/// of two lines of Japanese in a 1080 frame takes about 26 kB (as drawn 130 kB), so about 5,000 of them. Those of a title
/// that are more are not kept, and the build draws them again.
const DRAWN_BD_BYTES: usize = 128 << 20;

/// M6.1488: a Blu-ray title's drawn subtitle tracks ([`crate::SubtitleTrack`]), each picture's pixels packed as runs.
#[derive(Debug, Default, PartialEq)]
struct PackedTracks(Vec<PackedTrack>);

#[derive(Debug, PartialEq)]
struct PackedTrack {
    language: Option<[u8; 2]>,
    cues: Vec<PackedCue>,
    /// A PGS or VobSub file's segments, as they are.
    segments: Vec<crate::PgSegment>,
}

#[derive(Debug, PartialEq)]
struct PackedCue {
    /// When it is shown and taken off (27 MHz).
    times: (i64, i64),
    /// Its picture's left, top, width and height.
    place: [u16; 4],
    /// Its pixels ([`runs_of`]).
    runs: Vec<u8>,
    colors: [[u8; 4]; 3],
}

impl PackedTrack {
    /// `track` packed (its pictures on several threads).
    fn of(track: crate::SubtitleTrack) -> Self {
        Self {
            language: track.language,
            cues: crate::parallel::each(&track.cues, |cue| {
                let picture = &cue.bitmap;
                PackedCue {
                    times: (cue.start, cue.end),
                    place: [picture.x, picture.y, picture.width, picture.height],
                    runs: runs_of(&picture.pixels),
                    colors: cue.colors,
                }
            }),
            segments: track.segments,
        }
    }

    /// The track for a title whose video starts at `first_pts` (27 MHz; it was drawn from 0): its cues and segments that
    /// much later, as [`crate::subtitle_tracks_sized`] makes them (the pictures on several threads). `None` when a time
    /// would be out of range, or a picture's runs are not its pixels.
    fn unpacked(&self, first_pts: i64) -> Option<crate::SubtitleTrack> {
        // (Segments are on the 90 kHz clock, from the title's start as `subtitle_tracks_sized` has it.)
        let start = first_pts / 300;
        let cues = crate::parallel::each(&self.cues, |cue| {
            let [x, y, width, height] = cue.place;
            let count = usize::from(width).checked_mul(usize::from(height))?;
            Some(crate::SubtitleCue {
                start: first_pts.checked_add(cue.times.0)?,
                end: first_pts.checked_add(cue.times.1)?,
                bitmap: CueBitmap {
                    x,
                    y,
                    width,
                    height,
                    pixels: pixels_of(&cue.runs, count)?,
                },
                colors: cue.colors,
            })
        });
        let segments = self.segments.iter().map(|segment| {
            Some(crate::PgSegment {
                pts: start.checked_add(segment.pts)?,
                dts: start.checked_add(segment.dts)?,
                data: segment.data.clone(),
            })
        });
        Some(crate::SubtitleTrack {
            language: self.language,
            cues: cues.into_iter().collect::<Option<_>>()?,
            segments: segments.collect::<Option<_>>()?,
        })
    }
}

/// M6.1545: how many bytes of drawn subtitle pictures the titles a build makes may keep as they were drawn, all of them
/// together, until it writes their clips ([`SubtitleTracks`]): a title with three tracks of 1,500 subtitles in a 1080
/// frame takes some 770 MB. Each track drawn when they hold that much is packed ([`runs_of`]), in about a sixth of it, and
/// comes back from its runs as its clip is written: the build of ten such titles took 10.2 GB at the most and now 4.9 GB,
/// with 4 % more of the processors' time (as long from its start to its end). A build of less is made as before.
const MOST_HELD_DRAWN: usize = if cfg!(test) { 0 } else { 1 << 30 };

/// M6.1545: how many bytes of drawn subtitle pictures are kept as they were drawn now ([`MOST_HELD_DRAWN`]).
static HELD_DRAWN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// M6.1545: a Blu-ray title's drawn subtitle tracks as its build keeps them until it writes the title's clip, each as it was
/// drawn or, past [`MOST_HELD_DRAWN`], its pictures' pixels packed as runs ([`runs_of`]): the build kept the tracks of all
/// of a disc's titles as they were drawn until it had written the last clip (three titles of three tracks of 1,500
/// subtitles in a 1080 frame, 2.3 GB; ten, 7.7 GB). The disc is the same, byte for byte.
#[derive(Clone, Debug, Default)]
pub struct SubtitleTracks(Arc<Vec<KeptTrack>>);

/// M6.1545: a track of [`SubtitleTracks`].
#[derive(Debug)]
enum KeptTrack {
    Drawn(DrawnTrack),
    Packed(PackedTrack),
}

/// M6.1545: a track kept as it was drawn, counted in [`HELD_DRAWN`] while it is.
#[derive(Debug)]
struct DrawnTrack {
    track: crate::SubtitleTrack,
    bytes: usize,
}

impl Drop for DrawnTrack {
    fn drop(&mut self) {
        // (What was added for it: it is never less.)
        HELD_DRAWN.fetch_sub(self.bytes, Ordering::Relaxed);
    }
}

impl KeptTrack {
    /// `track` as it was drawn while the tracks kept so hold no more than `most` bytes with it, else packed.
    fn of(track: crate::SubtitleTrack, most: usize) -> Self {
        let pixels = track.cues.iter().map(|cue| cue.bitmap.pixels.len());
        let bytes = pixels.fold(0_usize, usize::saturating_add);
        let mut held = HELD_DRAWN.load(Ordering::Relaxed);
        let taken = loop {
            let Some(with) = held.checked_add(bytes).filter(|with| *with <= most) else {
                break false;
            };
            match HELD_DRAWN.compare_exchange_weak(held, with, Ordering::Relaxed, Ordering::Relaxed)
            {
                Ok(_) => break true,
                Err(now) => held = now,
            }
        };
        if taken {
            Self::Drawn(DrawnTrack { track, bytes })
        } else {
            Self::Packed(PackedTrack::of(track))
        }
    }
}

impl SubtitleTracks {
    /// `tracks`, as they were drawn, kept so ([`MOST_HELD_DRAWN`]).
    #[must_use]
    pub fn of(tracks: Vec<crate::SubtitleTrack>) -> Self {
        let tracks = tracks
            .into_iter()
            .map(|track| KeptTrack::of(track, MOST_HELD_DRAWN));
        Self(Arc::new(tracks.collect()))
    }

    /// How many tracks there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether there are none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Track `index` (from 0) as it was drawn; `None` when there is no such track.
    ///
    /// # Errors
    ///
    /// When its pictures do not come back from their runs (they always do).
    pub fn track(
        &self,
        index: usize,
    ) -> Result<Option<std::borrow::Cow<'_, crate::SubtitleTrack>>, DvdError> {
        match self.0.get(index) {
            None => Ok(None),
            Some(KeptTrack::Drawn(drawn)) => Ok(Some(std::borrow::Cow::Borrowed(&drawn.track))),
            Some(KeptTrack::Packed(packed)) => {
                let unpacked = packed.unpacked(0).ok_or_else(|| {
                    DvdError::Invalid("drawn subtitles could not be read back".to_owned())
                })?;
                Ok(Some(std::borrow::Cow::Owned(unpacked)))
            }
        }
    }

    /// All of them, as they were drawn.
    ///
    /// # Errors
    ///
    /// As [`Self::track`].
    pub fn tracks(&self) -> Result<Vec<crate::SubtitleTrack>, DvdError> {
        let tracks = (0..self.len()).filter_map(|index| self.track(index).transpose());
        tracks
            .map(|track| track.map(std::borrow::Cow::into_owned))
            .collect()
    }
}

impl Held for PackedTracks {
    fn held(&self) -> usize {
        let tracks = self.0.iter().map(PackedTrack::held);
        tracks.fold(0_usize, usize::saturating_add)
    }
}

impl PackedTrack {
    /// How many bytes it holds ([`Held`]).
    fn held(&self) -> usize {
        let cues = self.cues.iter().fold(0_usize, |bytes, cue| {
            bytes
                .saturating_add(cue.runs.len())
                .saturating_add(std::mem::size_of::<PackedCue>())
        });
        let segments = self.segments.iter().fold(0_usize, |bytes, segment| {
            bytes
                .saturating_add(segment.data.len())
                .saturating_add(std::mem::size_of::<crate::PgSegment>())
        });
        cues.saturating_add(segments)
    }
}

/// M6.1488: `pixels` as runs: each run of one value its value and then its length (LEB128: seven bits a byte, the lowest
/// first, the top bit set on all but the last).
fn runs_of(pixels: &[u8]) -> Vec<u8> {
    let mut runs = Vec::new();
    let mut rest = pixels;
    while let Some(&value) = rest.first() {
        let length = run_length(rest, value);
        runs.push(value);
        let mut left = length;
        loop {
            let low = u8::try_from(left & 0x7F).unwrap_or_default();
            left >>= 7;
            if left == 0 {
                runs.push(low);
                break;
            }
            runs.push(low | 0x80);
        }
        rest = rest.get(length..).unwrap_or_default();
    }
    // M6.1545: as long as it is, which is what is counted of it ([`DRAWN_BD_BYTES`]): it held up to twice that.
    runs.shrink_to_fit();
    runs
}

/// M6.1545: how many of `pixels` are `value` from the first on, eight at a time (the first of eight that is not is the
/// lowest byte of theirs that differs).
fn run_length(pixels: &[u8], value: u8) -> usize {
    let eight = u64::from_le_bytes([value; 8]);
    let (words, rest) = pixels.as_chunks::<8>();
    for (index, word) in words.iter().enumerate() {
        let other = u64::from_le_bytes(*word) ^ eight;
        if other != 0 {
            let same = usize::try_from(other.trailing_zeros() / 8).unwrap_or_default();
            return index.saturating_mul(8).saturating_add(same);
        }
    }
    let whole = words.len().saturating_mul(8);
    whole.saturating_add(rest.iter().take_while(|pixel| **pixel == value).count())
}

/// M6.1488: the `count` pixels of `runs` ([`runs_of`]); `None` when they are not that many. M6.1545: written over pixels of 0,
/// as most of a subtitle's are, its background.
fn pixels_of(runs: &[u8], count: usize) -> Option<Vec<u8>> {
    let mut pixels = vec![0_u8; count];
    let mut at = 0_usize;
    let mut bytes = runs.iter();
    while let Some(&value) = bytes.next() {
        let mut length = 0_usize;
        let mut shift = 0_u32;
        loop {
            let byte = *bytes.next()?;
            let part = usize::from(byte & 0x7F).checked_shl(shift)?;
            length = length.checked_add(part)?;
            if byte & 0x80 == 0 {
                break;
            }
            shift = shift.checked_add(7).filter(|shift| *shift < usize::BITS)?;
        }
        let end = at.checked_add(length).filter(|end| *end <= count)?;
        if value != 0 {
            pixels.get_mut(at..end)?.fill(value);
        }
        at = end;
    }
    (at == count).then_some(pixels)
}

/// M6.1488: the subtitles of a Blu-ray's `timeline` of `project` as [`crate::subtitle_tracks_sized`] draws them for a title
/// whose video starts at `first_pts` (27 MHz) in a `frame` (width, height): from what was drawn of them for Project Check
/// (by [`bd_load`]) where they are the same, else drawn now. The build checks the project first, so it drew each subtitle
/// twice: 3,000 of two lines of Japanese in three tracks took the build of a disc of half an hour 28 s of the processors'
/// time, now 17 s (and 0.6 to 1 s less from its start to its end). M6.1545: each track `placed` (an HD title's
/// moved where its pictures are) as it is drawn, or as it comes back from what was kept, and then kept ([`SubtitleTracks`]):
/// one track at a time.
///
/// # Errors
///
/// As [`crate::subtitle_tracks_sized`].
pub fn bd_subtitles(
    project: &Project,
    timeline: &Timeline,
    first_pts: i64,
    frame: (u16, u16),
    placed: &mut dyn FnMut(&mut crate::SubtitleTrack),
) -> Result<SubtitleTracks, DvdError> {
    let kept = (project.settings.kind == DiscKind::BluRay)
        .then(|| {
            let key = Key::of(project, timeline, Some(frame));
            kept_of(&DRAWN_BD, &key, (project, timeline))
        })
        .flatten();
    let unpacked = kept.and_then(|packed| {
        let tracks = packed.0.iter().map(|track| track.unpacked(first_pts));
        tracks.collect::<Option<Vec<_>>>()
    });
    if let Some(tracks) = unpacked {
        let tracks = tracks.into_iter().map(|mut track| {
            placed(&mut track);
            KeptTrack::of(track, MOST_HELD_DRAWN)
        });
        return Ok(SubtitleTracks(Arc::new(tracks.collect())));
    }
    let _turn = drawing(project, timeline);
    let mut tracks = Vec::with_capacity(timeline.subtitles.len());
    crate::streams::each_subtitle_track_sized(
        project,
        timeline,
        (first_pts, frame),
        &mut |mut track| {
            placed(&mut track);
            tracks.push(KeptTrack::of(track, MOST_HELD_DRAWN));
        },
    )?;
    Ok(SubtitleTracks(Arc::new(tracks)))
}

/// M6.1408: the units of the presentation graphics of `tracks` (drawn in a `frame`, from `start` on: 90 kHz), as a Blu-ray's
/// build makes them: each decoded when [`disccraft_pgs::time_display_sets`] says, not before `start`.
#[must_use]
pub fn subtitle_graphics(
    tracks: &[crate::SubtitleTrack],
    frame: (u16, u16),
    start: u64,
) -> Vec<Graphic> {
    let mut graphics = Vec::new();
    for track in tracks {
        graphics.extend(track_graphics(track, frame, start));
    }
    graphics.sort_by_key(|unit| unit.decoded);
    graphics
}

/// [`subtitle_graphics`] of `track` alone, in the order its display sets are timed.
fn track_graphics(
    track: &crate::SubtitleTrack,
    (width, height): (u16, u16),
    start: u64,
) -> Vec<Graphic> {
    let segments: Vec<disccraft_pgs::TimedSegment> = if track.segments.is_empty() {
        let shown = track.cues.iter().filter_map(|cue| {
            let shown = (
                u64::try_from(cue.start / 300).ok()?,
                u64::try_from(cue.end / 300).ok()?,
            );
            Some(crate::streams::pgs_subtitle(cue, shown, height))
        });
        let subtitles: Vec<_> = shown.collect();
        disccraft_pgs::encode_subtitles(&subtitles, width, height).unwrap_or_default()
    } else {
        let segments = track.segments.iter().filter_map(|segment| {
            Some(disccraft_pgs::TimedSegment {
                pts: u64::try_from(segment.pts).ok()?,
                dts: u64::try_from(segment.dts).ok()?,
                data: segment.data.clone(),
            })
        });
        segments.collect()
    };
    let timed = disccraft_pgs::time_display_sets(segments, start);
    let graphics = timed.iter().map(|segment| Graphic {
        decoded: segment.dts,
        bytes: segment.data.len(),
    });
    graphics.collect()
}

/// The subpictures of a DVD's title `loaded` from its timeline's start, when each is shown (27 MHz from its start) and its
/// packs.
fn subpictures_of(loaded: &TitleSubtitles) -> Vec<(i64, u32)> {
    let units = loaded.streams.iter().flatten();
    let mut found: Vec<(i64, u32)> = units
        .map(|unit| {
            (
                unit.pts,
                disccraft_psmux::mux::subpicture_packs(unit.data.len()),
            )
        })
        .collect();
    found.sort_by_key(|(pts, _)| *pts);
    found
}

/// M6.1408: gives `timeline` of `project` `tracks` tracks of `count` subtitles of two long lines, one every `every` half
/// seconds, each shown for 0.4 s (edited in the project: no file).
#[cfg(test)]
pub(crate) fn give_subtitles(
    project: &mut Project,
    timeline: disccraft_project::TimelineId,
    tracks: usize,
    (count, every): (usize, usize),
) -> Result<(), Box<dyn std::error::Error>> {
    const HALF: i64 = 127_008_000_000;
    let cue = |at: usize| disccraft_project::SubtitleCue {
        start: disccraft_project::Tick((at * every) as i64 * HALF),
        end: disccraft_project::Tick((at * every) as i64 * HALF + HALF * 4 / 5),
        text: format!(
            "Subtitle number {at}, a long line of text to fill it\nand a second line of words, {at}"
        ),
        look: disccraft_project::CueLook::default(),
        image: None,
    };
    for track in 0..tracks {
        let subs = project.add_asset(Path::new(&format!("subs-{track}.srt")))?;
        let asset = project.assets.get_mut(&subs).ok_or("asset")?;
        asset.cues = Some((0..count).map(cue).collect());
        let timeline = project.timeline_mut(timeline).ok_or("timeline")?;
        timeline.subtitles.push(SubtitleTrack {
            stream: 0,
            asset: subs,
            language: "en".to_owned(),
            group: 0,
            spans: Vec::new(),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Key, Load, bd_load, bd_subtitles, dvd_load, dvd_subtitles};
    use crate::source::{SUBTITLE_LOADS, TitleSubtitles, load_subtitles};
    use crate::streams::{SUBTITLE_DRAWS, subtitle_tracks_sized};
    use disccraft_project::{DiscKind, Project, VideoStandard};
    use disccraft_psmux::mux::SubpictureUnit;
    use std::error::Error;
    use std::path::Path;
    use std::sync::{Arc, Mutex};

    /// A title of a movie with a track of `count` subtitles, one every half second.
    fn project(kind: DiscKind, count: usize) -> Result<Project, Box<dyn Error>> {
        let mut project = Project::default();
        project.settings.kind = kind;
        let video = project.add_asset(Path::new("movie.mp4"))?;
        let timeline = project.add_timeline(video, None)?;
        super::give_subtitles(&mut project, timeline, 1, (count, 1))?;
        Ok(project)
    }

    /// What is counted of drawn subtitles is what the build makes of them: each subtitle shown and taken off a Blu-ray's
    /// screen, each a DVD's subpicture of its packs, at their times; and what is known is remembered, also on a thread
    /// that does not wait, until the subtitles change.
    #[test]
    fn the_subtitles_are_counted_as_they_go_on_the_disc() -> Result<(), Box<dyn Error>> {
        let project = project(DiscKind::BluRay, 6)?;
        let timeline = project.timelines.values().next().ok_or("timeline")?;
        let load = bd_load(&project, timeline, (1920, 1080)).ok_or("not known")?;
        // A display set to show each and one to take it off: five segments and three.
        assert_eq!(load.graphics.len(), 6 * 5 + 6 * 3);
        let large = load
            .graphics
            .iter()
            .filter(|unit| unit.bytes > 2_000)
            .count();
        assert_eq!(large, 6, "{:?}", load.graphics);
        assert!(load.graphics.is_sorted_by_key(|unit| unit.decoded));
        // (Decoded before each is shown, half a second apart.)
        let last = load.graphics.last().ok_or("none")?;
        assert!((200_000..270_000).contains(&last.decoded), "{last:?}");
        {
            let _window = disccraft_transcode::NoWait::begin(true);
            let again = bd_load(&project, timeline, (1920, 1080)).ok_or("not remembered")?;
            assert!(std::sync::Arc::ptr_eq(&load, &again));
        }
        let dvd = project_of_kind(&project, DiscKind::Dvd);
        let timeline = dvd.timelines.values().next().ok_or("timeline")?;
        let load = dvd_load(&dvd, timeline).ok_or("not known")?;
        let times: Vec<i64> = load
            .subpictures
            .iter()
            .map(|(pts, _)| pts / 13_500_000)
            .collect();
        assert_eq!(times, [0, 1, 2, 3, 4, 5]);
        assert!(
            load.subpictures
                .iter()
                .all(|(_, packs)| (2..=4).contains(packs)),
            "{load:?}"
        );
        // Another subtitle is another load.
        let more = project_of_kind(&super::tests::project(DiscKind::Dvd, 7)?, DiscKind::Dvd);
        let timeline = more.timelines.values().next().ok_or("timeline")?;
        assert_eq!(
            dvd_load(&more, timeline)
                .ok_or("not known")?
                .subpictures
                .len(),
            7
        );
        assert!(Key::of(&dvd, timeline, None) != Key::of(&more, timeline, None));
        Ok(())
    }

    /// M6.1421: the build of a DVD takes the subpictures drawn for Project Check, and draws none again, also where it checks
    /// the disc it makes (whose sound has a language from the build's options); they are the same as those it drew. Where
    /// a subtitle would be cut at the end of the video, they are drawn again.
    #[test]
    fn the_build_takes_the_subpictures_drawn_for_the_check() -> Result<(), Box<dyn Error>> {
        let mut project = project(DiscKind::Dvd, 30)?;
        // (Of its own: no other test's.)
        project.settings.name = "the build takes the subpictures".to_owned();
        let timeline = project.timelines.values().next().ok_or("timeline")?;
        let loads = || SUBTITLE_LOADS.get();
        let before = loads();
        let load = dvd_load(&project, timeline).ok_or("not known")?;
        assert_eq!((load.subpictures.len(), loads() - before), (30, 1));
        let mut built = project.clone();
        built.settings.audio_language = Some("ja".to_owned());
        let again = dvd_load(&built, timeline).ok_or("not known")?;
        assert!(
            Arc::ptr_eq(&load, &again),
            "drawn again for the build's check"
        );
        // A title whose video starts at 0.3 s and ends after the last subtitle has gone (at 14.9 s), then while it is shown.
        let first = 8_100_000;
        for (end, drawn) in [(first + 540_000_000, 0), (first + 396_900_000, 1)] {
            let before = loads();
            let made = dvd_subtitles(&built, timeline, (first, end), VideoStandard::Ntsc)?;
            assert_eq!(loads() - before, drawn, "{end}");
            let anew = load_subtitles(&built, timeline, first, end, VideoStandard::Ntsc)?;
            assert_eq!(made, anew, "{end}");
            assert_eq!(made.streams.iter().flatten().count(), 30, "{end}");
        }
        Ok(())
    }

    /// M6.1488: the build of a Blu-ray takes the subtitles drawn for Project Check, and draws none again, also where it
    /// checks the disc it makes (whose sound has a language from the build's options): they are the same as those it drew,
    /// at the title's times, and they are kept in a fifth of what they take drawn. Drawn for another frame, they are drawn
    /// again.
    #[test]
    fn a_blu_rays_build_takes_the_subtitles_drawn_for_the_check() -> Result<(), Box<dyn Error>> {
        let mut project = project(DiscKind::BluRay, 30)?;
        // (Of its own: no other test's.)
        project.settings.name = "a Blu-ray's build takes the subtitles".to_owned();
        let timeline = project.timelines.values().next().ok_or("timeline")?;
        let draws = || SUBTITLE_DRAWS.get();
        let frame = (1920, 1080);
        let before = draws();
        let load = bd_load(&project, timeline, frame).ok_or("not known")?;
        assert_eq!((load.graphics.len(), draws() - before), (30 * 8, 1));
        let mut built = project.clone();
        built.settings.audio_language = Some("ja".to_owned());
        // A title whose video starts at 0.3 s.
        let first = 8_100_000;
        let before = draws();
        let made = bd_subtitles(&built, timeline, first, frame, &mut |_| {})?.tracks()?;
        assert_eq!(draws() - before, 0, "drawn again for the build");
        let anew = subtitle_tracks_sized(&built, timeline, first, frame)?;
        assert_eq!(made, anew);
        let cues = made.iter().flat_map(|track| &track.cues);
        assert_eq!(cues.clone().count(), 30);
        let first_shown = cues.clone().map(|cue| cue.start).min();
        assert_eq!(first_shown, Some(first));
        // What is kept of them.
        let drawn: usize = cues.map(|cue| cue.bitmap.pixels.len()).sum();
        let key = Key::of(&project, timeline, Some(frame));
        let kept = super::kept_of(&super::DRAWN_BD, &key, (&project, timeline));
        let held = super::Held::held(kept.ok_or("not kept")?.as_ref());
        assert!(held * 5 < drawn, "{held} of {drawn}");
        let before = draws();
        let other = bd_subtitles(&built, timeline, first, (1280, 720), &mut |_| {})?.tracks()?;
        assert_eq!((draws() - before, other.len()), (1, 1));
        Ok(())
    }

    /// M6.1495: subtitles that show picture files (an image script's) are drawn again for the build when a picture was changed
    /// after they were drawn for the check, on a Blu-ray and a DVD. The script and the project stay as they were, so the disc
    /// had the picture from before.
    #[test]
    fn a_changed_picture_is_drawn_again_for_the_build() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("subtitle-pictures")?;
        let picture = dir.join("one.png");
        // White on black: `rows` of its 16 rows.
        let write = |rows: usize| -> Result<(), Box<dyn Error>> {
            let mut encoder = png::Encoder::new(std::fs::File::create(&picture)?, 32, 16);
            encoder.set_color(png::ColorType::Rgb);
            let mut pixels = vec![255_u8; 32 * 3 * rows];
            pixels.resize(32 * 3 * 16, 0);
            Ok(encoder.write_header()?.write_image_data(&pixels)?)
        };
        for kind in [DiscKind::BluRay, DiscKind::Dvd] {
            write(4)?;
            let mut project = project(kind, 1)?;
            project.settings.name = "a changed picture".to_owned();
            let id = project
                .timelines
                .values()
                .next()
                .and_then(|timeline| timeline.subtitles.first())
                .map(|track| track.asset)
                .ok_or("subtitles")?;
            let asset = project.assets.get_mut(&id).ok_or("asset")?;
            asset.cues = Some(vec![disccraft_project::SubtitleCue {
                start: disccraft_project::Tick(0),
                end: disccraft_project::Tick(254_016_000_000),
                image: Some(disccraft_project::CueImage {
                    path: picture.to_string_lossy().into_owned(),
                    area: [100, 100, 132, 116],
                    colors: disccraft_project::ImageCueColors::START,
                }),
                text: String::new(),
                look: disccraft_project::CueLook::default(),
            }]);
            let timeline = project.timelines.values().next().ok_or("timeline")?;
            let frame = (720, 480);
            let drawn = |project: &Project| -> Result<String, Box<dyn Error>> {
                let _ = match kind {
                    DiscKind::BluRay => bd_load(project, timeline, frame),
                    DiscKind::Dvd => dvd_load(project, timeline),
                };
                Ok(match kind {
                    DiscKind::BluRay => {
                        format!(
                            "{:?}",
                            bd_subtitles(project, timeline, 0, frame, &mut |_| {})?.tracks()?
                        )
                    }
                    DiscKind::Dvd => {
                        let whole = (0, i64::MAX);
                        let made = dvd_subtitles(project, timeline, whole, VideoStandard::Ntsc)?;
                        format!("{:?}", made.streams)
                    }
                })
            };
            let before = drawn(&project)?;
            write(12)?;
            let after = drawn(&project)?;
            assert!(before != after, "{kind:?}: the picture from before");
        }
        Ok(())
    }

    /// M6.1581: what the check and the estimate say subtitles that show picture files take is worked out again when a
    /// picture was changed since, on a Blu-ray and a DVD: it was that of the picture from before until the project or the
    /// script changed. The window's thread goes on with what is known, without looking at the pictures.
    #[test]
    fn a_changed_picture_is_estimated_again() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("estimated-pictures")?;
        for kind in [DiscKind::BluRay, DiscKind::Dvd] {
            let picture = dir.join(format!("{kind:?}.png"));
            // Stripes one pixel wide in `rows` of its 160 rows: more of them take more.
            let write = |rows: usize| -> Result<(), Box<dyn Error>> {
                let file = std::fs::File::create(&picture)?;
                let mut encoder = png::Encoder::new(file, 640, 160);
                encoder.set_color(png::ColorType::Grayscale);
                let mut pixels = [255_u8, 0].repeat(320 * rows);
                pixels.resize(640 * 160, 0);
                Ok(encoder.write_header()?.write_image_data(&pixels)?)
            };
            write(4)?;
            let mut project = project(kind, 1)?;
            project.settings.name = "a changed picture, estimated".to_owned();
            let track = project.timelines.values().next();
            let track = track.and_then(|timeline| timeline.subtitles.first());
            let id = track.map(|track| track.asset).ok_or("subtitles")?;
            let asset = project.assets.get_mut(&id).ok_or("asset")?;
            asset.cues = Some(vec![disccraft_project::SubtitleCue {
                start: disccraft_project::Tick(0),
                end: disccraft_project::Tick(254_016_000_000),
                image: Some(disccraft_project::CueImage {
                    path: picture.to_string_lossy().into_owned(),
                    area: [40, 100, 680, 260],
                    colors: disccraft_project::ImageCueColors::START,
                }),
                text: String::new(),
                look: disccraft_project::CueLook::default(),
            }]);
            let timeline = project.timelines.values().next().ok_or("timeline")?;
            let asked = || match kind {
                DiscKind::BluRay => bd_load(&project, timeline, (720, 480)),
                DiscKind::Dvd => dvd_load(&project, timeline),
            };
            let taken = |load: &Load| {
                let graphics = load.graphics.iter().map(|unit| unit.bytes);
                let packs = load.subpictures.iter().map(|(_, packs)| u64::from(*packs));
                graphics.map(|bytes| bytes as u64).chain(packs).sum::<u64>()
            };
            let before = asked().ok_or("not known")?;
            let same = asked().ok_or("not known")?;
            assert!(Arc::ptr_eq(&before, &same), "{kind:?}: worked out twice");
            write(120)?;
            {
                let _window = disccraft_transcode::NoWait::begin(true);
                let shown = asked().ok_or("not known")?;
                assert!(Arc::ptr_eq(&before, &shown), "{kind:?}: the window");
            }
            let after = asked().ok_or("not known")?;
            assert!(
                taken(&after) > taken(&before),
                "{kind:?}: {} and then {}",
                taken(&before),
                taken(&after)
            );
            let _window = disccraft_transcode::NoWait::begin(true);
            let shown = asked().ok_or("not known")?;
            assert!(Arc::ptr_eq(&after, &shown), "{kind:?}: the window, after");
        }
        Ok(())
    }

    /// M6.1488: a picture's pixels come back from their runs, runs of one pixel and of many alike; runs that are not as many
    /// pixels, or end inside a length, are none. M6.1545: also runs of about eight, wherever they start (they are looked at
    /// eight pixels at a time).
    #[test]
    fn pixels_come_back_from_their_runs() {
        let mut pixels = vec![0_u8; 200_000];
        pixels.extend([1, 2, 3, 3, 1, 0]);
        pixels.extend(vec![2_u8; 129]);
        pixels.extend((0..1_000).map(|at| (at % 4) as u8));
        for length in [7, 8, 9, 15, 16, 17, 23, 1, 0, 64] {
            pixels.extend(vec![(length % 3) as u8; length]);
            pixels.push(9);
        }
        let mut eights = vec![4_u8; 3];
        eights.extend([0_u8; 13]);
        for picture in [
            pixels.as_slice(),
            &[],
            &[7],
            &[0, 0, 5],
            eights.as_slice(),
            &[3; 8],
            &[0; 9],
        ] {
            let runs = super::runs_of(picture);
            assert_eq!(
                super::pixels_of(&runs, picture.len()).as_deref(),
                Some(picture)
            );
        }
        let runs = super::runs_of(&pixels);
        assert!(runs.len() < 3_000, "{}", runs.len());
        assert_eq!(super::pixels_of(&runs, pixels.len() - 1), None);
        assert_eq!(super::pixels_of(&runs, pixels.len() + 1), None);
        // A value with no length, and a length that goes on past the end.
        assert_eq!(super::pixels_of(&[1], 1), None);
        assert_eq!(super::pixels_of(&[1, 0x81], 1), None);
        assert_eq!(
            super::pixels_of(
                &[
                    1, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF
                ],
                1
            ),
            None
        );
    }

    /// M6.1421: what is kept of the drawn subpictures is no more than so many bytes: the oldest go, and a title's that are
    /// more are not kept (nor what was kept of them before).
    #[test]
    fn what_is_kept_of_the_subpictures_is_bounded() -> Result<(), Box<dyn Error>> {
        let project = project(DiscKind::Dvd, 1)?;
        let timeline = project.timelines.values().next().ok_or("timeline")?;
        let key = |count: usize| {
            let mut project = project.clone();
            project.settings.name = format!("{count}");
            Key::of(&project, timeline, None)
        };
        let drawn = |bytes: usize| TitleSubtitles {
            streams: vec![vec![SubpictureUnit {
                pts: 0,
                data: vec![0; bytes],
            }]],
            languages: vec![None],
            palette: [0; 16],
            latest: disccraft_project::Tick(0),
        };
        let one = drawn(1000).bytes();
        let kept = Mutex::new(Vec::new());
        let held = |kept: &super::Kept| -> Vec<String> {
            let kept = kept.lock().map(|kept| {
                kept.iter()
                    .map(|(key, ..)| key.settings.name.clone())
                    .collect()
            });
            kept.unwrap_or_default()
        };
        for count in 0..3 {
            super::keep(&kept, (&key(count), Vec::new(), drawn(1000)), one * 2);
        }
        assert_eq!(held(&kept), ["1", "2"]);
        assert!(
            super::kept_of(&kept, &key(2), (&project, timeline)).is_some()
                && super::kept_of(&kept, &key(0), (&project, timeline)).is_none()
        );
        super::keep(&kept, (&key(2), Vec::new(), drawn(3000)), one * 2);
        assert_eq!(held(&kept), ["1"]);
        super::keep(&kept, (&key(3), Vec::new(), drawn(1000)), one * 2);
        assert_eq!(held(&kept), ["1", "3"]);
        Ok(())
    }

    /// M6.1421: a Blu-ray's SD title draws its subtitles as presentation graphics only: they were drawn as a DVD's
    /// subpictures too, and left.
    #[test]
    fn a_blu_rays_sd_title_draws_no_subpictures() -> Result<(), Box<dyn Error>> {
        let project = project(DiscKind::BluRay, 5)?;
        let timeline = project.timelines.values().next().ok_or("timeline")?;
        let loaded = load_subtitles(&project, timeline, 0, i64::MAX, VideoStandard::Ntsc)?;
        assert_eq!(loaded.streams, [Vec::<SubpictureUnit>::new()]);
        assert_eq!(loaded.languages, [Some(*b"en")]);
        let dvd = project_of_kind(&project, DiscKind::Dvd);
        let loaded = load_subtitles(&dvd, timeline, 0, i64::MAX, VideoStandard::Ntsc)?;
        assert_eq!(loaded.streams.iter().flatten().count(), 5);
        Ok(())
    }

    /// M6.1519: what is known of each title of a project with more titles with subtitles than 64 is still there when it
    /// is asked about again after all the others, as the window, the check and the estimate ask (only the 64 asked
    /// about last were, and each check drew them all again).
    #[test]
    fn every_title_of_a_large_project_is_remembered() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        project.settings.kind = DiscKind::BluRay;
        let video = project.add_asset(Path::new("movie.mp4"))?;
        for title in 0..150 {
            let timeline = project.add_timeline(video, None)?;
            let subs = project.add_asset(Path::new(&format!("title-{title}.srt")))?;
            let asset = project.assets.get_mut(&subs).ok_or("asset")?;
            asset.cues = Some(vec![disccraft_project::SubtitleCue {
                start: disccraft_project::Tick(0),
                end: disccraft_project::Tick(254_016_000_000),
                text: format!("Title {title}"),
                look: disccraft_project::CueLook::default(),
                image: None,
            }]);
            let timeline = project.timeline_mut(timeline).ok_or("timeline")?;
            timeline.subtitles.push(disccraft_project::SubtitleTrack {
                stream: 0,
                asset: subs,
                language: "en".to_owned(),
                group: 0,
                spans: Vec::new(),
            });
        }
        // (One more without subtitles takes no room.)
        let _ = project.add_timeline(video, None)?;
        let keys: Vec<Key> = project
            .timelines
            .values()
            .filter(|timeline| !timeline.subtitles.is_empty())
            .map(|timeline| Key::of(&project, timeline, Some((720, 480))))
            .collect();
        let mut known = Vec::new();
        let room = super::room_for(&project);
        let first: Vec<_> = keys
            .iter()
            .map(|key| {
                let slot = super::slot_in(&mut known, key, room);
                // (Worked out at once, as the threads of short subtitles are while the others are asked about.)
                let _ = slot.answer.set(Default::default());
                slot
            })
            .collect();
        for (key, before) in keys.iter().zip(&first) {
            let again = super::slot_in(&mut known, key, room);
            assert!(Arc::ptr_eq(&again, before), "a title was forgotten");
        }
        assert_eq!(known.len(), 150);
        assert_eq!(room, 150);
        assert_eq!(super::room_for(&Project::default()), super::KNOWN_TITLES);
        // Another title's, when as many are known as there is room for, takes the place of the oldest one worked out.
        let small = super::tests::project(DiscKind::BluRay, 3)?;
        let timeline = small.timelines.values().next().ok_or("timeline")?;
        let other = Key::of(&small, timeline, Some((720, 480)));
        let _ = super::slot_in(&mut known, &other, room);
        assert_eq!(known.len(), 150);
        let oldest = known.first().map(|(key, _)| key);
        assert!(oldest.is_some_and(|key| Some(key) == keys.get(1)));
        Ok(())
    }

    /// M6.1544: a title's subtitles are known by what tells them, not by a copy of them: the key of a title of three tracks
    /// of 1,500 subtitles holds none of them (it held them all: 170 MB for 200 such titles), and tells each change of them,
    /// and of their assets, as before. What was worked out of them is there for the same subtitles, and not for others.
    #[test]
    fn a_title_is_known_without_a_copy_of_its_subtitles() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        project.settings.kind = DiscKind::BluRay;
        let video = project.add_asset(Path::new("movie.mp4"))?;
        let title = project.add_timeline(video, None)?;
        super::give_subtitles(&mut project, title, 3, (1_500, 1))?;
        let timeline = project.timelines.get(&title).ok_or("timeline")?.clone();
        let frame = Some((1920, 1080));
        let key = Key::of(&project, &timeline, frame);
        let held = format!("{key:?}").len();
        assert!(held < 8_000, "{held} bytes");
        assert!(key == Key::of(&project.clone(), &timeline, frame));
        let assets: Vec<_> = timeline.subtitles.iter().map(|track| track.asset).collect();
        type Change = fn(&mut disccraft_project::Asset);
        let changes: [(&str, usize, Change); 6] = [
            ("a letter", 2, |asset| {
                if let Some(cue) = asset.cues.as_mut().and_then(|cues| cues.get_mut(1_000)) {
                    cue.text.push('!');
                }
            }),
            ("a tick", 0, |asset| {
                if let Some(cue) = asset.cues.as_mut().and_then(|cues| cues.first_mut()) {
                    cue.end.0 += 1;
                }
            }),
            ("the alignment", 1, |asset| {
                if let Some(cue) = asset.cues.as_mut().and_then(|cues| cues.last_mut()) {
                    cue.look.align = Some(2);
                }
            }),
            ("a picture", 1, |asset| {
                if let Some(cue) = asset.cues.as_mut().and_then(|cues| cues.get_mut(7)) {
                    cue.image = Some(disccraft_project::CueImage {
                        path: "seven.png".to_owned(),
                        area: [0, 0, 16, 16],
                        colors: disccraft_project::ImageCueColors::START,
                    });
                }
            }),
            ("the file", 0, |asset| asset.path.push_str(".srt")),
            ("the name", 2, |asset| asset.name.push('2')),
        ];
        for (change, track, how) in changes {
            let mut changed = project.clone();
            let id = assets.get(track).ok_or("track")?;
            how(changed.assets.get_mut(id).ok_or("asset")?);
            assert!(Key::of(&changed, &timeline, frame) != key, "{change}");
        }
        // What is worked out.
        let project = super::tests::project(DiscKind::BluRay, 20)?;
        let timeline = project.timelines.values().next().ok_or("timeline")?;
        let load = bd_load(&project, timeline, (1920, 1080)).ok_or("not known")?;
        let again = bd_load(&project.clone(), timeline, (1920, 1080)).ok_or("not known")?;
        assert!(Arc::ptr_eq(&load, &again), "worked out again");
        let mut changed = project.clone();
        let track = timeline.subtitles.first().ok_or("track")?;
        let asset = changed.assets.get_mut(&track.asset).ok_or("asset")?;
        let cues = asset.cues.as_mut().ok_or("cues")?;
        cues.truncate(19);
        let other = bd_load(&changed, timeline, (1920, 1080)).ok_or("not known")?;
        assert_eq!(
            (load.graphics.len(), other.graphics.len()),
            (20 * 8, 19 * 8)
        );
        Ok(())
    }

    /// M6.1545: the subtitles of a project's titles, worked out on threads of their own all at once as Project Check starts
    /// them, are drawn a few titles at a time: not more than [`super::MOST_DRAWN_AT_ONCE`] subtitles at once, all titles'
    /// together, each title counted by its largest track (each held the pictures of all its subtitles as drawn: ten titles
    /// of three tracks of 1,500 subtitles in a 1080 frame took 8.2 GB). What is worked out is as before.
    #[test]
    fn the_titles_subtitles_are_drawn_a_few_at_a_time() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        project.settings.kind = DiscKind::BluRay;
        // (Of its own: no other test's.)
        project.settings.name = "drawn a few at a time".to_owned();
        let video = project.add_asset(Path::new("movie.mp4"))?;
        for _ in 0..6 {
            let title = project.add_timeline(video, None)?;
            super::give_subtitles(&mut project, title, 2, (300, 1))?;
        }
        let _ = super::still_worked_out(&project);
        let _window = disccraft_transcode::NoWait::begin(true);
        let started = std::time::Instant::now();
        let known = loop {
            let loads = project
                .timelines
                .values()
                .map(|timeline| bd_load(&project, timeline, super::bd_frame(&project, timeline)));
            let loads: Option<Vec<_>> = loads.collect();
            if let Some(loads) = loads {
                break loads;
            }
            assert!(started.elapsed().as_secs() < 120, "not worked out");
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        let counted: Vec<_> = known.iter().map(|load| load.graphics.len()).collect();
        assert_eq!(counted, [2 * 300 * 8; 6]);
        let most = super::MOST_DRAWN.load(std::sync::atomic::Ordering::Relaxed);
        assert!(
            (300..=super::MOST_DRAWN_AT_ONCE).contains(&most),
            "{most} at once"
        );
        Ok(())
    }

    /// M6.1545: what a Blu-ray's build keeps of a title's subtitles until it writes its clip is packed past what it may keep
    /// as drawn ([`super::MOST_HELD_DRAWN`]; nothing here): those drawn for the check come back from what was kept of them,
    /// and those drawn for the build (for another frame) are packed as they are drawn, each track `placed` first. Each comes
    /// back as it was drawn and placed. The build kept them as drawn, three to five times as much.
    #[test]
    fn a_build_keeps_the_subtitles_packed() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        project.settings.kind = DiscKind::BluRay;
        project.settings.name = "a build keeps the subtitles packed".to_owned();
        let video = project.add_asset(Path::new("movie.mp4"))?;
        let title = project.add_timeline(video, None)?;
        super::give_subtitles(&mut project, title, 3, (40, 1))?;
        let timeline = project.timelines.get(&title).ok_or("timeline")?;
        let frame = (1920, 1080);
        let _ = bd_load(&project, timeline, frame).ok_or("not known")?;
        let first = 8_100_000;
        let draws = || SUBTITLE_DRAWS.get();
        // As an HD title's places move them.
        let later = |track: &mut crate::SubtitleTrack| {
            for cue in &mut track.cues {
                cue.start += 3_003;
                cue.end += 3_003;
            }
        };
        for (frame, drawn_now) in [(frame, 0), ((1280, 720), 1)] {
            let before = draws();
            let mut placed = 0;
            let kept = bd_subtitles(&project, timeline, first, frame, &mut |track| {
                placed += 1;
                later(track);
            })?;
            assert_eq!((draws() - before, placed), (drawn_now, 3), "{frame:?}");
            let tracks = kept.tracks()?;
            let mut drawn = subtitle_tracks_sized(&project, timeline, first, frame)?;
            drawn.iter_mut().for_each(later);
            assert_eq!(tracks, drawn);
            assert_eq!((kept.len(), tracks.len()), (3, 3));
            let pixels: usize = tracks
                .iter()
                .flat_map(|track| &track.cues)
                .map(|cue| cue.bitmap.pixels.len())
                .sum();
            let held = kept.0.iter().map(|track| match track {
                super::KeptTrack::Packed(packed) => Ok(packed.held()),
                super::KeptTrack::Drawn(_) => Err("kept as drawn"),
            });
            let held = held.sum::<Result<usize, _>>()?;
            assert!(
                held * 3 < pixels,
                "{held} of {pixels} bytes held for {frame:?}"
            );
            assert!(kept.track(3)?.is_none());
        }
        Ok(())
    }

    /// M6.1545: a build keeps subtitle tracks as they were drawn while all it keeps so is no more than it may keep, and packs
    /// those past it; what it keeps so is counted until it lets them go. Both come back as they were drawn.
    #[test]
    fn tracks_are_kept_as_drawn_up_to_a_bound() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        project.settings.kind = DiscKind::BluRay;
        project.settings.name = "tracks are kept as drawn up to a bound".to_owned();
        let video = project.add_asset(Path::new("movie.mp4"))?;
        let title = project.add_timeline(video, None)?;
        super::give_subtitles(&mut project, title, 2, (40, 1))?;
        let timeline = project.timelines.get(&title).ok_or("timeline")?;
        let tracks = subtitle_tracks_sized(&project, timeline, 0, (1920, 1080))?;
        let bytes: Vec<usize> = tracks
            .iter()
            .map(|track| track.cues.iter().map(|cue| cue.bitmap.pixels.len()).sum())
            .collect();
        assert!(bytes.iter().all(|bytes| *bytes > 0), "{bytes:?}");
        // (Other tests keep none as drawn: they may keep nothing so.)
        let held = || super::HELD_DRAWN.load(std::sync::atomic::Ordering::Relaxed);
        let before = held();
        let most = before + bytes[0] + bytes[1] / 2;
        let kept: Vec<_> = tracks
            .iter()
            .map(|track| super::KeptTrack::of(track.clone(), most))
            .collect();
        assert!(matches!(
            kept[..],
            [super::KeptTrack::Drawn(_), super::KeptTrack::Packed(_)]
        ));
        assert_eq!(held() - before, bytes[0]);
        let kept = super::SubtitleTracks(Arc::new(kept));
        assert!(matches!(
            kept.track(0)?,
            Some(std::borrow::Cow::Borrowed(_))
        ));
        assert_eq!(kept.tracks()?, tracks);
        let copy = kept.clone();
        drop(kept);
        assert_eq!(held() - before, bytes[0]);
        drop(copy);
        assert_eq!(held(), before);
        Ok(())
    }

    fn project_of_kind(project: &Project, kind: DiscKind) -> Project {
        let mut project = project.clone();
        project.settings.kind = kind;
        project
    }

    /// On a thread that does not wait, what is not known yet is worked out on a thread of its own, and is there once it is.
    #[test]
    fn the_window_does_not_wait_for_the_subtitles() -> Result<(), Box<dyn Error>> {
        let project = project(DiscKind::BluRay, 40)?;
        let timeline = project.timelines.values().next().ok_or("timeline")?;
        let frame = (1280, 720);
        let told = {
            let _window = disccraft_transcode::NoWait::begin(true);
            let before = disccraft_transcode::not_waited();
            let told = bd_load(&project, timeline, frame);
            (told.is_none(), disccraft_transcode::not_waited() != before)
        };
        assert_eq!(told, (true, true));
        let track = timeline.subtitles.first().ok_or("track")?;
        let path = Path::new(&project.assets.get(&track.asset).ok_or("asset")?.path).to_path_buf();
        let started = std::time::Instant::now();
        while super::working_out_for(&path) && started.elapsed().as_secs() < 60 {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let _window = disccraft_transcode::NoWait::begin(true);
        let load = bd_load(&project, timeline, frame).ok_or("not known")?;
        assert_eq!(load.graphics.len(), 40 * 5 + 40 * 3);
        Ok(())
    }
}
