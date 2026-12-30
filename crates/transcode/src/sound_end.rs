//! M6.1380: the sound that plays on after the pictures of a video file. Encore makes a program stream (its MPEG importer) and a
//! QuickTime movie as long as their longest stream, and their sound clips as long as their sound; that of other files (MP4,
//! AVI, a transport stream) it cuts at their last picture (docs/encore-behavior.md 9.103). DiscCraft lets the sound of those two
//! play on when it goes on for [`PAST_PICTURES`] or more after their pictures: a recording whose sound ends a few frames after
//! its last picture keeps ending there, so that recordings put one after the other stay joined (Encore leaves the gap of those
//! frames between them, which its own check then refuses).
//!
//! The media reader makes such a file as long as its pictures (M6.827, M6.1082) and gives silence after the end of a sound, so
//! how long the sound is is read from the file:
//!
//! - a QuickTime movie: the end of each sound track's last sample on the movie's time line (ISO/IEC 14496-12, 8.6.1: its
//!   composition time and its duration; 8.6.6: the edit list, whose segments end it where they end it first), from the movie's
//!   start ([`crate::file_start::of_mp4`]);
//! - a program stream: the time of each sound stream's last frame (of its last packet, for LPCM) and how long that plays, as
//!   long as those before it do, from the start of the video ([`crate::leading::video_start_90k`], where the media reader
//!   starts such a file), on the file's times as its index puts them one after the other where the recording was joined.
//!
//! M6.1394: the window does not wait for it ([`crate::NoWait`]): a long program stream is read through for its index. Until
//! it is known the window is told the sound ends with the pictures, and it is worked out on a thread of its own
//! ([`look_at_sound_end`]).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use craft_media::isobmff::{self, Mp4File};
use craft_media::mpegts::{Codec, Kind, Stream};

/// How long the sound of a program stream or a QuickTime movie has to go on after its last picture to be heard after it
/// (seconds). Shorter, it ends with the pictures, as the sound of every video file did before M6.1380.
pub const PAST_PICTURES: f64 = 1.0;

/// What the answer of [`sound_past_pictures`] is remembered under in the probe cache.
const FACT: &str = "sound past pictures";

/// M6.1394: the files whose sound is being worked out on threads of their own ([`look_at_sound_end`]).
static LOOKING: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);

/// M6.1380: how long the sound of the video file `path` plays, in seconds from its first picture, when it is a program stream
/// or a QuickTime movie whose longest sound goes on [`PAST_PICTURES`] or more after its pictures; `None` for other files and
/// when it does not. What is found is remembered in the probe cache.
///
/// M6.1394: on a thread that does not wait ([`crate::NoWait`]: the window's), `None` until it is known: it is worked out on
/// a thread of its own meanwhile ([`look_at_sound_end`]), and [`crate::not_waited`] counts it.
#[must_use]
pub fn sound_past_pictures(path: &Path) -> Option<f64> {
    if let Some(known) = remembered(path) {
        return known;
    }
    if !crate::waits_for_answers() && look_at_sound_end(path) {
        crate::note_not_waited();
        return None;
    }
    worked_out(path)
}

/// M6.1394: whether how long the sound of the video file `path` plays is known ([`sound_past_pictures`] answers at once).
#[must_use]
pub fn sound_end_known(path: &Path) -> bool {
    remembered(path).is_some()
}

/// M6.1394: starts working out on a thread of its own how long the sound of the program stream or QuickTime movie `path`
/// plays ([`sound_past_pictures`]), when it is not known and nothing works it out yet; whether it is being worked out
/// (`false`: it is known, or the file is of another kind, which is told at once).
pub fn look_at_sound_end(path: &Path) -> bool {
    if remembered(path).is_some() || !may_play_on(path) {
        return false;
    }
    let Ok(mut looking) = LOOKING.lock() else {
        return false;
    };
    let looking = looking.get_or_insert_with(HashSet::new);
    if looking.contains(path) {
        return true;
    }
    let owned = path.to_path_buf();
    let started = std::thread::Builder::new()
        .name("disccraft-sound-end".to_string())
        .spawn(move || {
            // (A panic leaves nothing remembered: the file is asked again.)
            let _ = std::panic::catch_unwind(|| {
                remembered(&owned).is_none() && worked_out(&owned).is_some()
            });
            if let Ok(mut looking) = LOOKING.lock()
                && let Some(looking) = looking.as_mut()
            {
                let _ = looking.remove(&owned);
            }
        });
    if started.is_err() {
        return false;
    }
    let _ = looking.insert(path.to_path_buf());
    true
}

/// M6.1394: whether how long the sound of the file `path` plays is being worked out ([`look_at_sound_end`]).
#[must_use]
pub fn looking_at_sound_end(path: &Path) -> bool {
    LOOKING.lock().ok().is_some_and(|looking| {
        looking
            .as_ref()
            .is_some_and(|looking| looking.contains(path))
    })
}

/// M6.1394: whether that of any file is ([`looking_at_sound_end`]): the window looks again shortly.
#[must_use]
pub fn looking_at_sound_ends() -> bool {
    LOOKING
        .lock()
        .ok()
        .is_some_and(|looking| looking.as_ref().is_some_and(|looking| !looking.is_empty()))
}

/// M6.1393: how long the QuickTime movie `path` is shown when its sound plays on after its pictures ([`sound_past_pictures`]),
/// in seconds from its first picture: to the end of its sound, its last picture held there, as Encore CS6's importer makes
/// the movie as long as its longest stream (docs/encore-behavior.md 9.103). `None` for a program stream (whose title goes on
/// in black, as Encore's), any other file, and a movie whose sound ends with its pictures.
#[must_use]
pub fn held_seconds(path: &Path) -> Option<f64> {
    /// What the probe cache remembers of whether the file is a QuickTime movie (lengths are asked of it often).
    const MOVIE: &str = "a QuickTime movie";
    let sound = sound_past_pictures(path)?;
    let movie = match crate::media_cache::fact(MOVIE, path) {
        Some(known) => known == "1",
        None => {
            let mut head = [0_u8; 12];
            let read = crate::read_trouble::open_file(path)
                .ok()
                .and_then(|mut file| crate::mkv_probe::read_at(&mut file, 0, &mut head));
            let movie = read == Some(head.len()) && is_quicktime(&head);
            crate::media_cache::remember(MOVIE, path, if movie { "1" } else { "0" });
            movie
        }
    };
    movie.then_some(sound)
}

/// What the probe cache remembers of [`sound_past_pictures`] for `path`: `Some(None)` when its sound ends with its pictures.
fn remembered(path: &Path) -> Option<Option<f64>> {
    let known = crate::media_cache::fact(FACT, path)?.parse::<f64>().ok()?;
    Some((known.is_finite() && known > 0.0).then_some(known))
}

/// Whether the file `path` starts as a program stream or a QuickTime movie, whose sound may play on after its pictures.
/// M6.1660: kept while the file stays as it is: the window asked it of a video whose sound was being read in each pass.
pub(crate) fn may_play_on(path: &Path) -> bool {
    static KNOWN: crate::Answers<(), bool> = crate::Answers::new();
    let ask = || {
        let mut head = [0_u8; 12];
        let mut file = crate::read_trouble::open_file(path).ok()?;
        let read = crate::mkv_probe::read_at(&mut file, 0, &mut head);
        Some(
            read == Some(head.len()) && (is_quicktime(&head) || head.starts_with(&[0, 0, 1, 0xBA])),
        )
    };
    KNOWN.of_read(path, (), ask).unwrap_or(false)
}

/// [`sound_past_pictures`] read from the file, and remembered.
fn worked_out(path: &Path) -> Option<f64> {
    let sound = read(path).filter(|seconds| seconds.is_finite() && *seconds > 0.0);
    // (Nothing is remembered of a file whose pictures cannot be read now.)
    let pictures = match sound {
        Some(_) => Some(crate::probe_seconds(path).ok()?),
        None => None,
    };
    let past = sound
        .zip(pictures)
        .filter(|(sound, pictures)| *sound >= pictures + PAST_PICTURES)
        .map(|(sound, _)| sound);
    crate::media_cache::remember(FACT, path, &past.unwrap_or(0.0).to_string());
    past
}

/// How long the longest sound of the program stream or QuickTime movie `path` plays from its first picture (seconds).
fn read(path: &Path) -> Option<f64> {
    let mut head = [0_u8; 12];
    let mut file = crate::read_trouble::open_file(path).ok()?;
    if crate::mkv_probe::read_at(&mut file, 0, &mut head) != Some(head.len()) {
        return None;
    }
    if is_quicktime(&head) {
        return of_movie(&isobmff::open(&file).ok()?);
    }
    if head.starts_with(&[0, 0, 1, 0xBA]) {
        return of_program_stream(path);
    }
    None
}

/// Whether a file that starts with `head` is a QuickTime movie: its `ftyp` names QuickTime's brand, or it has none (a movie
/// from before it), not an MP4 file.
fn is_quicktime(head: &[u8; 12]) -> bool {
    match head.get(4..8) {
        Some(b"ftyp") => head.get(8..12) == Some(b"qt  "),
        Some(b"moov" | b"mdat" | b"wide" | b"free" | b"skip") => true,
        _ => false,
    }
}

/// [`read`] of a program stream: each sound stream's units are its frames (LPCM: its packets), with the times of those that
/// start a packet.
fn of_program_stream(path: &Path) -> Option<f64> {
    let (_, file) = crate::ts_index::opened(path)?;
    let start = crate::leading::video_start_90k(&file)?;
    let sounds = file
        .streams
        .iter()
        .filter(|stream| stream.kind() == Kind::Audio);
    let end = sounds.filter_map(stream_end_90k).max_by(f64::total_cmp)?;
    Some((end - start as f64) / 90_000.0)
}

/// When the sound of `sound` ends (90 kHz): the time of its last timed unit, and what follows it played as long as the units
/// from the timed one before it do.
fn stream_end_90k(sound: &Stream) -> Option<f64> {
    let units = &sound.units;
    let timed = || {
        units
            .iter()
            .enumerate()
            .filter_map(|(number, unit)| unit.pts.map(|time| (number, time)))
    };
    let (last, at) = timed().next_back()?;
    let (before, then) = timed().rfind(|(_, time)| *time < at)?;
    // How much of the sound a unit is (LPCM: its bytes).
    let measure = |unit: &craft_media::mpegts::Unit| match sound.codec {
        Codec::LpcmDvd | Codec::LpcmBluray => f64::from(unit.size),
        _ => 1.0,
    };
    let between: f64 = units.get(before..last)?.iter().map(measure).sum();
    let after: f64 = units.get(last..)?.iter().map(measure).sum();
    (between > 0.0).then(|| at as f64 + (at - then) as f64 / between * after)
}

/// [`read`] of a QuickTime movie with a video track.
fn of_movie(file: &Mp4File) -> Option<f64> {
    let video = file.track_of_kind(isobmff::TrackKind::Video)?;
    let sounds = file.tracks.iter();
    let sounds = sounds.filter(|track| track.kind == isobmff::TrackKind::Audio);
    let end = sounds.filter_map(|track| track_end_ns(file, track)).max()?;
    let length = end.checked_sub(crate::file_start::of_mp4(file, video)?)?;
    (length > 0).then(|| length as f64 / 1e9)
}

/// When `track` of `file` ends on the movie's time line (nanoseconds).
fn track_end_ns(file: &Mp4File, track: &isobmff::Track) -> Option<i64> {
    let last = track
        .samples
        .iter()
        .filter_map(|sample| sample.pts.checked_add(i64::from(sample.duration)))
        .max()?;
    let end = crate::file_start::mp4_ns(last.checked_add(track.edit_offset)?, track.timescale)?;
    if track.edits.is_empty() {
        return Some(end);
    }
    // The edit list's segments, in the movie's time scale, end the track where they end before its samples do.
    let edited = track
        .edits
        .iter()
        .try_fold(0_u64, |sum, edit| sum.checked_add(edit.segment_duration))?;
    Some(end.min(crate::file_start::mp4_ns(
        i64::try_from(edited).ok()?,
        file.timescale,
    )?))
}
