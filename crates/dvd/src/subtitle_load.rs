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
//! M6.1488: and a Blu-ray's drawn subtitles for its build ([`bd_subtitle_tracks`], [`DRAWN_BD_BYTES`] at the most), which drew
//! them once more too: their pictures packed as runs of pixels ([`PackedTracks`]), as drawn they take a 1080 frame's two
//! lines about 130 kB each.

use crate::DvdError;
use crate::source::TitleSubtitles;
use disccraft_m2tsmux::Graphic;
use disccraft_menu::subtitle::CueBitmap;
use disccraft_project::{
    Asset, DiscKind, DiscSettings, Project, SubtitleColorSet, SubtitleTrack, Timeline,
    VideoStandard,
};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

/// What the subtitles of a title take, from its start on.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Load {
    /// Of a Blu-ray's title: the units of its presentation graphics, all of its tracks', in the order they are decoded.
    pub(crate) graphics: Vec<Graphic>,
    /// Of a DVD's: each subpicture, when it is shown (27 MHz) and its packs, in that order.
    pub(crate) subpictures: Vec<(i64, u32)>,
}

/// What a title's subtitles are made of and drawn with.
#[derive(Clone, PartialEq)]
struct Key {
    /// The frame a Blu-ray's are drawn for (width, height); `None`: a DVD's subpictures.
    frame: Option<(u16, u16)>,
    /// The disc's settings, but for the language of its sound (M6.1421).
    settings: DiscSettings,
    tracks: Vec<SubtitleTrack>,
    colors: SubtitleColorSet,
    wide: bool,
    /// Each track's asset, and the size and time of its file.
    assets: Vec<(Option<Asset>, Option<(u64, u64)>)>,
}

impl Key {
    fn of(project: &Project, timeline: &Timeline, frame: Option<(u16, u16)>) -> Self {
        let assets = timeline.subtitles.iter().map(|track| {
            let asset = project.assets.get(&track.asset);
            let stamp = asset.and_then(|asset| stamp(Path::new(&asset.path)));
            (asset.cloned(), stamp)
        });
        let mut settings = project.settings.clone();
        settings.audio_language = None;
        Self {
            frame,
            settings,
            tracks: timeline.subtitles.clone(),
            colors: project.subtitle_colors_or_default(timeline.subtitle_colors),
            wide: timeline.wide(&project.settings),
            assets: assets.collect(),
        }
    }

    /// The files of its subtitles.
    fn paths(&self) -> Vec<PathBuf> {
        let assets = self.assets.iter().filter_map(|(asset, _)| asset.as_ref());
        assets.map(|asset| PathBuf::from(&asset.path)).collect()
    }

    /// M6.1495: the size and time of each picture file its subtitles show (an image script's: read when they are drawn).
    /// Not of what the key is told by, which the window asks for over and over: it would look at each of them each time.
    fn pictures(&self) -> Pictures {
        let assets = self.assets.iter().filter_map(|(asset, _)| asset.as_ref());
        let cues = assets.flat_map(|asset| asset.cues.iter().flatten());
        cues.filter_map(|cue| cue.image.as_ref())
            .map(|image| stamp(Path::new(&image.path)))
            .collect()
    }
}

/// The size and time of picture files.
type Pictures = Vec<Option<(u64, u64)>>;

/// Drawn subtitles kept for the build: which they are, their picture files as they were when they were drawn (M6.1495), and
/// they; the latest last.
type Drawn<T> = Mutex<Vec<(Key, Pictures, Arc<T>)>>;

/// The size and the time (nanoseconds) of the file at `path`.
pub(crate) fn stamp(path: &Path) -> Option<(u64, u64)> {
    let metadata = std::fs::metadata(path).ok()?;
    let modified = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |since| {
            u64::try_from(since.as_nanos()).unwrap_or(u64::MAX)
        });
    Some((metadata.len(), modified))
}

/// Where what is known of a title's subtitles is kept.
#[derive(Default)]
struct Slot {
    answer: OnceLock<Arc<Load>>,
    /// Whether a thread works it out (or has).
    started: AtomicBool,
}

/// What is known: each title's subtitles as they were asked about, the latest last.
type Known = Mutex<Vec<(Key, Arc<Slot>)>>;

static KNOWN: OnceLock<Known> = OnceLock::new();

/// The files of the subtitles being worked out on threads of their own, once for each.
static AHEAD: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// How many titles' subtitles are remembered, at the most.
const KNOWN_TITLES: usize = 64;

/// Where what is known of the subtitles `key` says is kept; `None` when it cannot be (they are worked out each time).
fn slot(key: &Key) -> Option<Arc<Slot>> {
    let mut known = KNOWN.get_or_init(Mutex::default).lock().ok()?;
    if let Some((_, slot)) = known.iter().find(|(other, _)| other == key) {
        return Some(Arc::clone(slot));
    }
    if known.len() >= KNOWN_TITLES {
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
    Some(slot)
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
    let Some(slot) = slot(&key) else {
        return Some(Arc::new(work_out(project, timeline, &key)));
    };
    if let Some(known) = slot.answer.get() {
        return Some(Arc::clone(known));
    }
    if !disccraft_transcode::waits_for_answers() {
        let known = ahead(project, timeline, &key, &slot);
        if known.is_none() {
            disccraft_transcode::note_not_waited();
        }
        return known;
    }
    slot.started.store(true, Ordering::Release);
    let known = slot
        .answer
        .get_or_init(|| Arc::new(work_out(project, timeline, &key)));
    Some(Arc::clone(known))
}

/// Starts working out on a thread of its own what the subtitles `key` of `timeline` say take, unless a thread works it out
/// already; what is known, when it is.
fn ahead(project: &Project, timeline: &Timeline, key: &Key, slot: &Arc<Slot>) -> Option<Arc<Load>> {
    if slot.started.swap(true, Ordering::AcqRel) {
        return slot.answer.get().cloned();
    }
    let paths = key.paths();
    if let Ok(mut ahead) = AHEAD.lock() {
        ahead.extend(paths.iter().cloned());
    }
    let (project, timeline, key) = (project.clone(), timeline.clone(), key.clone());
    let worked_out = Arc::clone(slot);
    let done = paths.clone();
    let spawned = std::thread::Builder::new()
        .name("disccraft-subtitle-load".to_owned())
        .spawn(move || {
            let _ = worked_out
                .answer
                .get_or_init(|| Arc::new(work_out(&project, &timeline, &key)));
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
        let Some(slot) = slot(&key) else {
            continue;
        };
        if slot.answer.get().is_some() {
            continue;
        }
        if ahead(project, timeline, &key, &slot).is_none() {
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
    let pictures = key.pictures();
    let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || match key.frame {
        Some(frame) => {
            let Ok(tracks) = crate::streams::subtitle_tracks_sized(project, timeline, 0, frame)
            else {
                return Load::default();
            };
            let graphics = subtitle_graphics(&tracks, frame, 0);
            // M6.1488: kept for the build (a Blu-ray's; the frame is what tells it from a DVD's that goes as it is).
            if project.settings.kind == DiscKind::BluRay {
                keep(
                    &DRAWN_BD,
                    (key, pictures, PackedTracks::of(tracks)),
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
    }));
    found.unwrap_or_default()
}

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

/// What is kept in `kept` of the subtitles `key` says. M6.1495: none when a picture file they show was changed since: a
/// build after the one the pictures were changed in still had them as they were.
fn kept_of<T>(kept: &Drawn<T>, key: &Key) -> Option<Arc<T>> {
    let (pictures, drawn) = {
        let kept = kept.lock().ok()?;
        let (_, pictures, drawn) = kept.iter().find(|(other, ..)| other == key)?;
        (pictures.clone(), Arc::clone(drawn))
    };
    (pictures == key.pictures()).then_some(drawn)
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
        .then(|| kept_of(&DRAWN, &Key::of(project, timeline, None)))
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
#[derive(Debug, PartialEq)]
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

impl PackedTracks {
    /// `tracks` packed (on several threads).
    fn of(tracks: Vec<crate::SubtitleTrack>) -> Self {
        let tracks = tracks.into_iter().map(|track| PackedTrack {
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
        });
        Self(tracks.collect())
    }

    /// The tracks for a title whose video starts at `first_pts` (27 MHz; they were drawn from 0): the cues and the segments
    /// that much later, as [`crate::subtitle_tracks_sized`] makes them (the pictures on several threads). `None` when a
    /// time would be out of range, or a picture's runs are not its pixels.
    fn unpacked(&self, first_pts: i64) -> Option<Vec<crate::SubtitleTrack>> {
        // (Segments are on the 90 kHz clock, from the title's start as `subtitle_tracks_sized` has it.)
        let start = first_pts / 300;
        let tracks = self.0.iter().map(|track| {
            let cues = crate::parallel::each(&track.cues, |cue| {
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
            let segments = track.segments.iter().map(|segment| {
                Some(crate::PgSegment {
                    pts: start.checked_add(segment.pts)?,
                    dts: start.checked_add(segment.dts)?,
                    data: segment.data.clone(),
                })
            });
            Some(crate::SubtitleTrack {
                language: track.language,
                cues: cues.into_iter().collect::<Option<_>>()?,
                segments: segments.collect::<Option<_>>()?,
            })
        });
        tracks.collect()
    }
}

impl Held for PackedTracks {
    fn held(&self) -> usize {
        let tracks = self.0.iter();
        tracks.fold(0_usize, |bytes, track| {
            let cues = track.cues.iter().fold(0_usize, |bytes, cue| {
                bytes
                    .saturating_add(cue.runs.len())
                    .saturating_add(std::mem::size_of::<PackedCue>())
            });
            let segments = track.segments.iter().fold(0_usize, |bytes, segment| {
                bytes
                    .saturating_add(segment.data.len())
                    .saturating_add(std::mem::size_of::<crate::PgSegment>())
            });
            bytes.saturating_add(cues).saturating_add(segments)
        })
    }
}

/// M6.1488: `pixels` as runs: each run of one value its value and then its length (LEB128: seven bits a byte, the lowest
/// first, the top bit set on all but the last).
fn runs_of(pixels: &[u8]) -> Vec<u8> {
    let mut runs = Vec::new();
    let mut rest = pixels;
    while let Some(&value) = rest.first() {
        let length = rest.iter().take_while(|pixel| **pixel == value).count();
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
    runs
}

/// M6.1488: the `count` pixels of `runs` ([`runs_of`]); `None` when they are not that many.
fn pixels_of(runs: &[u8], count: usize) -> Option<Vec<u8>> {
    let mut pixels = Vec::with_capacity(count);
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
        if length > count.checked_sub(pixels.len())? {
            return None;
        }
        pixels.resize(pixels.len().saturating_add(length), value);
    }
    (pixels.len() == count).then_some(pixels)
}

/// M6.1488: the subtitles of a Blu-ray's `timeline` of `project` as [`crate::subtitle_tracks_sized`] draws them for a title
/// whose video starts at `first_pts` (27 MHz) in a `frame` (width, height): from what was drawn of them for Project Check
/// (by [`bd_load`]) where they are the same, else drawn now. The build checks the project first, so it drew each subtitle
/// twice: 3,000 of two lines of Japanese in three tracks took the build of a disc of half an hour 28 s of the processors'
/// time, now 17 s (and 0.6 to 1 s less from its start to its end).
///
/// # Errors
///
/// As [`crate::subtitle_tracks_sized`].
pub fn bd_subtitle_tracks(
    project: &Project,
    timeline: &Timeline,
    first_pts: i64,
    frame: (u16, u16),
) -> Result<Vec<crate::SubtitleTrack>, DvdError> {
    let kept = (project.settings.kind == DiscKind::BluRay)
        .then(|| kept_of(&DRAWN_BD, &Key::of(project, timeline, Some(frame))))
        .flatten();
    if let Some(tracks) = kept.and_then(|packed| packed.unpacked(first_pts)) {
        return Ok(tracks);
    }
    crate::streams::subtitle_tracks_sized(project, timeline, first_pts, frame)
}

/// M6.1408: the units of the presentation graphics of `tracks` (drawn in a `frame`, from `start` on: 90 kHz), as a Blu-ray's
/// build makes them: each decoded when [`disccraft_pgs::time_display_sets`] says, not before `start`.
#[must_use]
pub fn subtitle_graphics(
    tracks: &[crate::SubtitleTrack],
    (width, height): (u16, u16),
    start: u64,
) -> Vec<Graphic> {
    let mut graphics = Vec::new();
    for track in tracks {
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
        graphics.extend(timed.iter().map(|segment| Graphic {
            decoded: segment.dts,
            bytes: segment.data.len(),
        }));
    }
    graphics.sort_by_key(|unit| unit.decoded);
    graphics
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
    use super::{Key, bd_load, bd_subtitle_tracks, dvd_load, dvd_subtitles};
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
        let made = bd_subtitle_tracks(&built, timeline, first, frame)?;
        assert_eq!(draws() - before, 0, "drawn again for the build");
        let anew = subtitle_tracks_sized(&built, timeline, first, frame)?;
        assert_eq!(made, anew);
        let cues = made.iter().flat_map(|track| &track.cues);
        assert_eq!(cues.clone().count(), 30);
        let first_shown = cues.clone().map(|cue| cue.start).min();
        assert_eq!(first_shown, Some(first));
        // What is kept of them.
        let drawn: usize = cues.map(|cue| cue.bitmap.pixels.len()).sum();
        let kept = super::kept_of(&super::DRAWN_BD, &Key::of(&project, timeline, Some(frame)));
        let held = super::Held::held(kept.ok_or("not kept")?.as_ref());
        assert!(held * 5 < drawn, "{held} of {drawn}");
        let before = draws();
        let other = bd_subtitle_tracks(&built, timeline, first, (1280, 720))?;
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
                        format!("{:?}", bd_subtitle_tracks(project, timeline, 0, frame)?)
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

    /// M6.1488: a picture's pixels come back from their runs, runs of one pixel and of many alike; runs that are not as many
    /// pixels, or end inside a length, are none.
    #[test]
    fn pixels_come_back_from_their_runs() {
        let mut pixels = vec![0_u8; 200_000];
        pixels.extend([1, 2, 3, 3, 1, 0]);
        pixels.extend(vec![2_u8; 129]);
        pixels.extend((0..1_000).map(|at| (at % 4) as u8));
        for picture in [pixels.as_slice(), &[], &[7], &[0, 0, 5]] {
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
            super::kept_of(&kept, &key(2)).is_some() && super::kept_of(&kept, &key(0)).is_none()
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
