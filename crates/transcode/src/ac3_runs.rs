//! M6.1769: where the Dolby Digital (AC-3) of a program or transport stream, or of a raw `.ac3` file, changes its form: its
//! channels (acmod and lfeon), its bit rate (frmsizecod) or its sampling frequency (fscod), from the syncinfo and the bsi of
//! each of its syncframes (ETSI TS 102 366 V1.4.1, 4.3.1 and 4.3.2; ATSC A/52 5.3).
//!
//! A recording of a broadcast changes its Dolby Digital on the way: 2.0 channels in a programme, 5.1 in the film after it.
//! A disc says the form of each of a title's sound streams once, and the multiplexer takes a stream of one form only. What
//! went on a disc as it is was looked at by its first frame and by the frames of another size: 2.0 and 5.1 channels at the
//! same bit rate went as they were, and the build stopped ("inconsistent AC-3 stream"); frames at 44.1 kHz were taken for
//! damaged ones and left out, and the disc was silent there.
//!
//! The frames of a program or transport stream are seen in the one reading of the whole file that makes its index
//! ([`crate::kinds_seen::Watched`], beside the kinds of its pictures): the PES packets of private stream 1 (ISO/IEC 13818-1
//! 2.4.3.7; of a program stream, the substreams 0x80 to 0x87 of Dolby Digital behind their four bytes, as a DVD has them),
//! and in them each whole syncframe whose two CRCs check ([`crate::bd_ac3`]). Only where the form changes is kept, with the
//! time stamp of the PES packet the frame starts in ([`Walk`]). When the index is not made by reading the file (craft-media
//! keeps it between runs) and what was seen then is not remembered either, each frame is read by the index
//! ([`crate::NearUnits`]); a raw file is read from its start. What is found is remembered in the media cache's facts.
//!
//! As [`crate::flac_pcm`]'s (M6.1723), a thread that does not wait ([`crate::NoWait`]: the window's) is not kept waiting
//! while it is found: it is found on a thread of its own, the asker is told nothing is known ([`crate::note_not_waited`]),
//! and a thread that waits (the check's, the estimate's, a build's) waits for that finding.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, LazyLock, Mutex, MutexGuard, PoisonError};

use craft_media::mpegts::{Codec, File, StreamId};

use crate::Ac3Form;
use crate::bd_ac3::{self, SYNC, Syncframe};
use crate::kinds_seen::Of;

/// The forms of a Dolby Digital stream, each with when it starts: seconds after the file's first picture (of a raw file, or
/// one without pictures, its first frame). The first is the stream's first form; each after it is another than the one
/// before it.
pub type Ac3Runs = Arc<[(f64, Ac3Form)]>;

/// The remembered fact ([`crate::media_cache::remember`]): each Dolby Digital stream's number in the index and its runs
/// (`number=seconds,rate,kbps,acmod,lfe;…|…`), empty for a file with none.
const FACT: &str = "ac3 runs 1";

/// Nominal bit rates by frmsizecod / 2, kbit/s (Table 4.13).
const KBPS: [u32; 19] = [
    32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384, 448, 512, 576, 640,
];
/// The highest bsid of AC-3 (4.4.2.1: an E-AC-3 frame's is 16).
const MAX_BSID: u8 = 8;
/// The most changes of one stream that are kept: more is no recording (and it is not known).
const MOST_CHANGES: usize = 4096;
/// The most time stamps of packets held for frames that have not come yet: more is no Dolby Digital.
const MOST_STAMPS: usize = 16;
/// Samples a syncframe holds (4.1).
const SAMPLES: f64 = 1536.0;
/// The bits of a time stamp (ISO/IEC 13818-1 2.4.3.7).
const STAMPS: i64 = 1 << 33;
/// The PES packets' stream_id of private stream 1, which Dolby Digital is carried in (13818-1 Table 2-22).
pub(crate) const PRIVATE: u8 = 0xBD;

/// The form of the syncframe that `frame` starts with, at any of the three sampling frequencies (4.4.1.3, 4.4.1.4: fscod and
/// frmsizecod; 4.4.2.3: acmod, and the fields after it up to lfeon, 4.4.2.4 to 4.4.2.7); `None` for other bytes, and for E-AC-3.
pub(crate) fn form_of(frame: &[u8]) -> Option<Ac3Form> {
    let &[s0, s1, _, _, code, bsi, first, second] = frame.first_chunk::<8>()?;
    if [s0, s1] != SYNC || bsi >> 3 > MAX_BSID {
        return None;
    }
    let sample_rate = match code >> 6 {
        0 => 48_000,
        1 => 44_100,
        2 => 32_000,
        _ => return None,
    };
    let kbps = *KBPS.get(usize::from((code & 0x3F) >> 1))?;
    let bits = u16::from_be_bytes([first, second]);
    let acmod = (bits >> 13) as u8;
    // cmixlev (3 front channels), surmixlev (a surround channel), dsurmod (2/0): two bits each before lfeon.
    let mut at = 3_u16;
    if acmod & 1 != 0 && acmod != 1 {
        at += 2;
    }
    if acmod & 4 != 0 {
        at += 2;
    }
    if acmod == 2 {
        at += 2;
    }
    Some(Ac3Form {
        sample_rate,
        kbps,
        acmod,
        lfe: bits >> (15 - at) & 1 == 1,
    })
}

/// How long a frame of `form` plays, seconds.
fn frame_seconds(form: Ac3Form) -> f64 {
    SAMPLES / f64::from(form.sample_rate.max(1))
}

/// Where a stream's form changes ([`Walk`]): the time stamp (90 kHz) of the PES packet its first frame of that form starts in
/// (or of the last one before it that had one) and how many frames after the first frame that starts in that packet it is;
/// how long the frames before it play, seconds; and the form. The first is the stream's first form.
pub(crate) type Changes = Vec<(Option<(i64, u32)>, f64, Ac3Form)>;

/// What was seen of each stream of private stream 1 of a file ([`crate::kinds_seen`]): `None` for one whose form changed
/// too often to keep.
pub(crate) type SoundSeen = HashMap<Of, Option<Changes>>;

/// The syncframes of one stream of Dolby Digital, walked as its bytes come: only the first bytes of each are looked at
/// (its syncinfo and bsi, [`form_of`]), and the rest passed over by its size (Table 4.13), so that the index is not made more
/// slowly. A frame counts once the syncword of the next one follows it where it ends (so a damaged one, or the bytes of
/// something else, is passed over), and a form once two frames in a row have it (so a frame whose header alone is damaged
/// is no change).
#[derive(Debug, Default)]
pub(crate) struct Walk {
    /// How many bytes of the stream came before those being taken.
    taken: u64,
    /// How many bytes of the frame being passed over are still to come.
    skip: usize,
    /// The first bytes of what may be a frame, as they come, and where in the stream it starts.
    head: Vec<u8>,
    start: u64,
    /// Whether a frame ended just before `start`: one is looked for there, not searched for.
    in_step: bool,
    /// The frame before, until the syncword after it is seen: when it starts, how long the frames before it play, its form.
    unsure: Option<(Option<(i64, u32)>, f64, Ac3Form)>,
    /// A frame of another form than the one the stream has, which a second one of that form makes a change.
    other: Option<(Option<(i64, u32)>, f64, Ac3Form)>,
    /// Where in the stream the PES packets begin whose time stamps no frame has taken yet, and their stamps.
    stamps: Vec<(u64, i64)>,
    /// When the last frame starts: a stamp and how many frames after it.
    last: Option<(i64, u32)>,
    /// How long the frames counted play, seconds.
    played: f64,
    changes: Changes,
    /// Whether its form changed too often.
    is_lost: bool,
}

/// The bytes of a frame that are looked at ([`form_of`]).
const HEAD: usize = 8;

impl Walk {
    /// A PES packet begins, of time stamp `pts`, with the stream's bytes `bytes` (13818-1 2.4.3.7: the time stamp is that of
    /// the first frame that starts in it).
    pub(crate) fn begin(&mut self, pts: Option<i64>, bytes: &[u8]) {
        if let Some(pts) = pts {
            if self.stamps.len() >= MOST_STAMPS {
                let _ = self.stamps.remove(0);
            }
            self.stamps.push((self.taken, pts));
        }
        self.take(bytes);
    }

    /// The next bytes of the stream.
    pub(crate) fn take(&mut self, bytes: &[u8]) {
        if self.is_lost {
            return;
        }
        let mut at = 0_usize;
        while at < bytes.len() {
            let rest = bytes.get(at..).unwrap_or_default();
            if self.skip > 0 {
                let passed = self.skip.min(rest.len());
                self.skip -= passed;
                at = at.saturating_add(passed);
                continue;
            }
            if self.head.is_empty() && !self.in_step {
                // Out of step: the next syncword (or a byte that may be its first, at the end).
                let found = rest.windows(2).position(|pair| pair == SYNC);
                let found =
                    found.or_else(|| (rest.last() == Some(&SYNC[0])).then(|| rest.len() - 1));
                let Some(found) = found else {
                    break;
                };
                at = at.saturating_add(found);
            }
            let rest = bytes.get(at..).unwrap_or_default();
            if self.head.is_empty() {
                self.start = self.taken.saturating_add(at as u64);
            }
            let wanted = HEAD.saturating_sub(self.head.len()).min(rest.len());
            self.head
                .extend_from_slice(rest.get(..wanted).unwrap_or_default());
            at = at.saturating_add(wanted);
            if self.head.len() >= HEAD {
                self.looked_at();
            }
        }
        self.taken = self.taken.saturating_add(bytes.len() as u64);
    }

    /// The first bytes of what may be a frame are there ([`Self::head`]).
    fn looked_at(&mut self) {
        let head = std::mem::take(&mut self.head);
        let frame = form_of(&head).and_then(|form| {
            let code = *head.get(4)?;
            let bytes = bd_ac3::frame_words(code >> 6, code & 0x3F)?.saturating_mul(2);
            (bytes >= HEAD).then_some((form, bytes))
        });
        let Some((form, bytes)) = frame else {
            // No frame: the one before is not counted, and a syncword is looked for after this one's first byte.
            self.unsure = None;
            self.in_step = false;
            let again = head.get(1..).unwrap_or_default();
            let found = again.windows(2).position(|pair| pair == SYNC);
            let found = found.or_else(|| (again.last() == Some(&SYNC[0])).then(|| again.len() - 1));
            if let Some(found) = found {
                self.start = self.start.saturating_add(1).saturating_add(found as u64);
                self.head = again.get(found..).unwrap_or_default().to_vec();
            } else {
                self.head = head;
                self.head.clear();
            }
            return;
        };
        if self.in_step
            && let Some(before) = self.unsure.take()
        {
            self.count(before);
        }
        // (The first frame that starts at or after where a packet begins has its stamp.)
        let begun = self
            .stamps
            .iter()
            .take_while(|(from, _)| *from <= self.start)
            .count();
        let time = match begun.checked_sub(1).and_then(|last| self.stamps.get(last)) {
            Some(&(_, pts)) => Some((pts, 0)),
            None => self.last.map(|(pts, after)| (pts, after.saturating_add(1))),
        };
        let _ = self.stamps.drain(..begun);
        self.last = time;
        self.unsure = Some((time, self.played, form));
        self.skip = bytes - HEAD;
        self.in_step = true;
        self.head = head;
        self.head.clear();
    }

    /// A frame is counted: when it starts, how long those before it play, its form.
    fn count(&mut self, (time, played, form): (Option<(i64, u32)>, f64, Ac3Form)) {
        self.played += frame_seconds(form);
        if self.changes.last().is_some_and(|(_, _, own)| *own == form) {
            self.other = None;
            return;
        }
        match self.other.take() {
            Some(first) if first.2 == form => {
                if self.changes.len() >= MOST_CHANGES {
                    self.is_lost = true;
                    self.changes = Vec::new();
                    return;
                }
                self.changes.push(first);
            }
            _ => self.other = Some((time, played, form)),
        }
    }

    /// Where its form changes, unless it changed too often.
    pub(crate) fn changes(self) -> Option<Changes> {
        (!self.is_lost).then_some(self.changes)
    }
}

/// The runs of each Dolby Digital stream of the index `file` (each by its number) from what the reading that made it saw
/// (`seen`): each change at the frame whose PES packet has its time stamp, which `as_clocked` (the same index with the times
/// the file states) has. `None` when one cannot be placed, or was not seen. Of recordings joined one after the other
/// (`is_joined`), whose clocks may say the same times again, only times said once are placed.
pub(crate) fn placed(
    file: &File,
    as_clocked: &File,
    seen: &SoundSeen,
    is_joined: bool,
) -> Option<Vec<(usize, Vec<(f64, Ac3Form)>)>> {
    let start = crate::leading::video_start_90k(file);
    let same = std::ptr::eq(file, as_clocked);
    let mut all = Vec::new();
    for (number, stream) in file.streams.iter().enumerate() {
        if stream.codec != Codec::Ac3 {
            continue;
        }
        let of = match stream.id {
            StreamId::Pid(pid) => Of::Pid(pid),
            StreamId::Ps {
                stream_id: PRIVATE,
                sub_id: Some(sub),
            } => Of::Sub(sub),
            _ => return None,
        };
        let changes = seen.get(&of)?.as_ref()?;
        let stated = &as_clocked.streams.get(number)?.units;
        let start = start.or_else(|| stream.units.iter().find_map(|unit| unit.pts))?;
        let said_once = |pts: i64| {
            !is_joined
                || stated
                    .iter()
                    .filter(|unit| unit.pts.is_some_and(|own| same_stamp(own, pts)))
                    .take(2)
                    .count()
                    == 1
        };
        let mut from = 0_usize;
        let mut runs: Vec<(f64, Ac3Form)> = Vec::with_capacity(changes.len());
        for (place, (time, played, form)) in changes.iter().enumerate() {
            let seconds = match (place, time) {
                // (The first form starts with the stream.)
                (0, _) => stream
                    .units
                    .iter()
                    .find_map(|unit| unit.pts)
                    .map_or(0.0, |pts| apart(pts, start) as f64 / 90_000.0),
                (_, Some((pts, after))) => {
                    if !said_once(*pts) {
                        return None;
                    }
                    let clock = if same {
                        *pts
                    } else {
                        let found = stated
                            .get(from..)?
                            .iter()
                            .position(|unit| unit.pts.is_some_and(|own| same_stamp(own, *pts)))?;
                        from = from.saturating_add(found);
                        stream.units.get(from)?.pts?
                    };
                    // (The frames after the stamped one are of the form before this one.)
                    let before = runs.last().map_or(*form, |(_, form)| *form);
                    apart(clock, start) as f64 / 90_000.0
                        + f64::from(*after) * frame_seconds(before)
                }
                (_, None) => {
                    // (No time stamp before it: as long after the first frame as the frames before it play.)
                    let first = runs.first().map_or(0.0, |(seconds, _)| *seconds);
                    first + played
                }
            };
            runs.push((seconds, *form));
        }
        all.push((number, runs));
    }
    Some(all)
}

/// Whether two time stamps are the same, of 33 bits.
fn same_stamp(one: i64, other: i64) -> bool {
    one.rem_euclid(STAMPS) == other.rem_euclid(STAMPS)
}

/// How long after `start` the time stamp `pts` is, 90 kHz, where a clock of 33 bits went round between them.
fn apart(pts: i64, start: i64) -> i64 {
    let apart = pts.saturating_sub(start);
    if apart.abs() < STAMPS / 2 {
        return apart;
    }
    let apart = apart.rem_euclid(STAMPS);
    if apart >= STAMPS / 2 {
        apart - STAMPS
    } else {
        apart
    }
}

/// What is found of a file: each Dolby Digital stream by its number in the index (a raw file's: 0), and its runs.
type Found = Arc<[(usize, Ac3Runs)]>;

/// Remembers what was found of the file `path` (in the media cache's facts).
pub(crate) fn remember(path: &Path, found: &[(usize, Vec<(f64, Ac3Form)>)]) {
    crate::media_cache::remember(FACT, path, &told(found));
}

/// M6.1772: [`remember`], when nothing is remembered of `path` yet: seen in a reading of the file made again for the kinds of
/// its pictures ([`crate::programmes::seen_by_reading`]), which is not read again for this.
pub(crate) fn remember_unless_known(path: &Path, found: &[(usize, Vec<(f64, Ac3Form)>)]) {
    if crate::media_cache::fact(FACT, path).is_none() {
        remember(path, found);
    }
}

/// `found` as a fact.
fn told(found: &[(usize, Vec<(f64, Ac3Form)>)]) -> String {
    let streams = found.iter().map(|(number, runs)| {
        let runs = runs
            .iter()
            .map(|(seconds, form)| format!("{seconds:.4},{}", form.told()));
        format!("{number}={}", runs.collect::<Vec<_>>().join(";"))
    });
    streams.collect::<Vec<_>>().join("|")
}

/// [`told`] read back.
fn heard(text: &str) -> Option<Vec<(usize, Vec<(f64, Ac3Form)>)>> {
    if text.is_empty() {
        return Some(Vec::new());
    }
    text.split('|')
        .map(|stream| {
            let (number, runs) = stream.split_once('=')?;
            let runs = runs.split(';').map(|run| {
                let (seconds, form) = run.split_once(',')?;
                Some((seconds.parse().ok()?, Ac3Form::heard(form)?))
            });
            Some((number.parse().ok()?, runs.collect::<Option<Vec<_>>>()?))
        })
        .collect()
}

/// `found` as it is kept.
fn kept(found: Vec<(usize, Vec<(f64, Ac3Form)>)>) -> Found {
    found
        .into_iter()
        .map(|(number, runs)| (number, Ac3Runs::from(runs)))
        .collect()
}

/// M6.1769: the forms of the Dolby Digital stream `stream` (its number in the index, [`crate::ts_index::open`]) of the program
/// or transport stream `path`, or (whatever `stream` is) of the raw AC-3 file `path`, each with when it starts: all of its
/// syncframes are looked at (in the reading that makes a stream's index, or read for it). `None` when that is not known: no
/// such stream, a file that cannot be read, or (on a thread that does not wait, the window's: [`crate::NoWait`]) one that
/// is being found on a thread of its own meanwhile.
#[must_use]
pub fn ac3_runs(path: &Path, stream: usize) -> Option<Ac3Runs> {
    let found = found(path)?;
    let raw = crate::raw_ac3::is_raw_ac3(path);
    found
        .iter()
        .find(|(number, _)| raw || *number == stream)
        .map(|(_, runs)| Arc::clone(runs))
}

/// M6.1776: [`ac3_runs`] of the stream `stream` of `path` when it is known without reading the file: found in this run, or
/// remembered in the media cache's facts. `None` when it is not.
pub(crate) fn remembered(path: &Path, stream: usize) -> Option<Ac3Runs> {
    known_without_reading(path)?
        .iter()
        .find(|(number, _)| *number == stream)
        .map(|(_, runs)| Arc::clone(runs))
}

/// M6.1776: whether the Dolby Digital of any stream of `path` changes its sampling frequency on the way, when that is known
/// without reading the file ([`remembered`]); `None` when it is not.
pub(crate) fn rate_changes(path: &Path) -> Option<bool> {
    let found = known_without_reading(path)?;
    Some(found.iter().any(|(_, runs)| {
        let first = runs.first().map(|(_, form)| form.sample_rate);
        runs.iter().any(|(_, form)| Some(form.sample_rate) != first)
    }))
}

/// What [`ac3_runs`] tells of `path`, found in this run or remembered in the media cache's facts.
fn known_without_reading(path: &Path) -> Option<Found> {
    let known = slot(path).and_then(|slot| match &*lock(&slot.state) {
        State::Known(found) => Some(Arc::clone(found)),
        _ => None,
    });
    known.or_else(|| {
        let remembered = crate::media_cache::fact(FACT, path).and_then(|text| heard(&text));
        remembered.map(kept)
    })
}

/// M6.1769: how near a change of the form of a file's Dolby Digital a part of it that a title plays may start or end and still
/// be of one form, seconds: three frames, as frames a little before and after the part may be heard with it (where a
/// recording's times are uneven).
pub const AC3_CHANGE_NEAR: f64 = 0.1;

/// M6.1769: the numbers of the runs of `runs` ([`ac3_runs`]) that the parts `parts` (seconds of the file, from and up to)
/// play, in order: each that one of them is within [`AC3_CHANGE_NEAR`] of.
#[must_use]
pub fn ac3_runs_played(runs: &[(f64, Ac3Form)], parts: &[(f64, f64)]) -> Vec<usize> {
    let ends = runs.iter().skip(1).map(|(start, _)| *start);
    let spans = runs
        .iter()
        .map(|(start, _)| *start)
        .zip(ends.chain([f64::INFINITY]));
    let is_played = |(start, end): &(f64, f64)| {
        (parts.iter())
            .any(|(from, to)| *start < to + AC3_CHANGE_NEAR && from - AC3_CHANGE_NEAR < *end)
    };
    let spans = spans.enumerate().filter(|(_, span)| is_played(span));
    spans.map(|(number, _)| number).collect()
}

/// M6.1769: of a part of a file's Dolby Digital that goes on a disc as it is (its frames taken out: [`crate::write_ac3`]),
/// the form of its frames when they are all of one at 48 kHz, where the file's frames change their form (`Some(None)`: they
/// do in the part too). `None` where that is not known, the file's are of one form, or the part is moved with pictures that
/// close up or is of sound heard as one with another stream's: as before, by the form of the file's frames.
pub(crate) fn played_form(clip: &crate::SoundClip<'_>) -> Option<Option<Ac3Form>> {
    if clip.moved.is_some() {
        return None;
    }
    let number = match crate::raw_ac3::is_raw_ac3(clip.path) {
        true => 0,
        false => {
            if crate::moved_sound::is_joined(clip.path) {
                return None;
            }
            let (_, file) = crate::ts_index::opened(clip.path)?;
            let order = crate::undecoded::in_order(clip.path, &file);
            order.get(clip.stream).copied().flatten()?
        }
    };
    let runs = ac3_runs(clip.path, number).filter(|runs| runs.len() > 1)?;
    let seconds = |time: i64| time as f64 / 90_000.0;
    let part = (seconds(clip.from), clip.to.map_or(f64::INFINITY, seconds));
    let played = ac3_runs_played(&runs, &[part]);
    let mut forms = played
        .iter()
        .filter_map(|run| runs.get(*run))
        .map(|(_, form)| *form);
    let first = forms.next()?;
    Some((first.sample_rate == 48_000 && forms.all(|form| form == first)).then_some(first))
}

/// Whether a file's Dolby Digital may be looked at here: a raw AC-3 file, a program or a transport stream.
fn is_looked_at(path: &Path) -> bool {
    crate::raw_ac3::is_raw_ac3(path)
        || crate::ts_probe::looks_like_ts(path)
        || crate::ts_probe::looks_like_ps(path)
}

/// What is found of the file at `path` ([`ac3_runs`]).
fn found(path: &Path) -> Option<Found> {
    let waits = crate::waits_for_answers();
    let slot = slot(path)?;
    let mut state = lock(&slot.state);
    loop {
        match &*state {
            State::Known(known) => return Some(Arc::clone(known)),
            State::Finding if waits => {
                state = slot
                    .ended
                    .wait(state)
                    .unwrap_or_else(PoisonError::into_inner);
            }
            State::Finding => {
                drop(state);
                crate::note_not_waited();
                return None;
            }
            State::Failed if !waits => return None,
            State::Unasked | State::Failed => {
                drop(state);
                match first_look(&slot, path) {
                    Look::Known(known) => return Some(known),
                    Look::Other => return None,
                    Look::Asked => {}
                }
                state = lock(&slot.state);
                if !matches!(*state, State::Unasked | State::Failed) {
                    // (Another thread began finding it meanwhile.)
                    continue;
                }
                *state = State::Finding;
                drop(state);
                let counted = Counted::begin();
                if waits {
                    return find_into(&slot, path, counted);
                }
                find_ahead(&slot, path, counted);
                crate::note_not_waited();
                return None;
            }
        }
    }
}

/// M6.1769: starts finding what [`ac3_runs`] tells of the file at `path` on a thread of its own when it is a program or
/// transport stream or a raw AC-3 file and that is not known, in memory or in the media cache; whether it is being found
/// (what the user asks to be checked now waits for it: `disccraft_dvd::still_looked_at`).
#[must_use]
pub fn look_at_ac3_runs(path: &Path) -> bool {
    let Some(slot) = slot(path) else {
        return false;
    };
    match &*lock(&slot.state) {
        State::Known(_) => return false,
        State::Finding => return true,
        State::Unasked | State::Failed => {}
    }
    if !matches!(first_look(&slot, path), Look::Asked) {
        return false;
    }
    let mut state = lock(&slot.state);
    match &*state {
        State::Known(_) => false,
        State::Finding => true,
        State::Unasked | State::Failed => {
            *state = State::Finding;
            drop(state);
            find_ahead(&slot, path, Counted::begin());
            true
        }
    }
}

/// M6.1769: whether what [`ac3_runs`] tells of the file at `path` (as it is now) is being found ([`look_at_ac3_runs`]).
#[must_use]
pub fn looking_at_ac3_runs(path: &Path) -> bool {
    let Some((len, time)) = crate::media_cache::file_stamp(path) else {
        return false;
    };
    let slot = lock(&SLOTS).get(&(path.to_path_buf(), len, time)).cloned();
    slot.is_some_and(|slot| matches!(*lock(&slot.state), State::Finding))
}

/// M6.1769: whether that of any file is ([`looking_at_ac3_runs`]): the window looks again shortly.
#[must_use]
pub fn looking_at_any_ac3_runs() -> bool {
    FINDING.load(Ordering::Acquire) > 0
}

/// What is known of a file before it is read ([`first_look`]).
enum Look {
    /// What was found, remembered.
    Known(Found),
    /// It is none of the files looked at (or it cannot be opened now).
    Other,
    /// It is to be read.
    Asked,
}

/// What is known of the file at `path` for `slot` without reading it: remembered (and so known in `slot` from now on), none
/// of the files looked at, or one to read.
fn first_look(slot: &Slot, path: &Path) -> Look {
    let remembered = crate::media_cache::fact(FACT, path).and_then(|text| heard(&text));
    // M6.1780: of a raw file, with its damaged places (not remembered before).
    let remembered = remembered.filter(|_| {
        !crate::raw_ac3::is_raw_ac3(path) || crate::media_cache::fact(DAMAGE, path).is_some()
    });
    if let Some(found) = remembered {
        let found = kept(found);
        let mut state = lock(&slot.state);
        if matches!(*state, State::Unasked | State::Failed) {
            *state = State::Known(Arc::clone(&found));
        }
        return Look::Known(found);
    }
    if is_looked_at(path) {
        Look::Asked
    } else {
        Look::Other
    }
}

/// What is known of one file (as it is).
#[derive(Debug)]
enum State {
    /// Not asked yet (or the thread that was to find it could not be started).
    Unasked,
    /// A thread finds it.
    Finding,
    Known(Found),
    /// It could not be found.
    Failed,
}

/// Where what is known of one file (as it is) is kept, for every thread that asks of it.
struct Slot {
    state: Mutex<State>,
    /// Told when a finding of it ends.
    ended: Condvar,
}

/// A file asked about: its path, size and time ([`crate::media_cache::file_stamp`]).
type Key = (PathBuf, u64, u64);

/// The files asked about.
static SLOTS: LazyLock<Mutex<HashMap<Key, Arc<Slot>>>> = LazyLock::new(Mutex::default);

/// How many files are being found ([`looking_at_any_ac3_runs`]).
static FINDING: AtomicUsize = AtomicUsize::new(0);

/// How many files are known at the most; past that, all but those being found are forgotten.
const KEPT_FILES: usize = 10_000;

/// Counts a file being found while it lives ([`FINDING`]), from before its thread is started.
struct Counted;

impl Counted {
    fn begin() -> Self {
        let _ = FINDING.fetch_add(1, Ordering::AcqRel);
        Self
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        let _ = FINDING.fetch_sub(1, Ordering::AcqRel);
    }
}

/// `mutex`, locked (also when a thread ended in a panic while it held it: what it holds is set at once).
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Where what is known of the file at `path` as it is now is kept; `None` when it is not there.
fn slot(path: &Path) -> Option<Arc<Slot>> {
    let (len, time) = crate::media_cache::file_stamp(path)?;
    let key = (path.to_path_buf(), len, time);
    let mut slots = lock(&SLOTS);
    if slots.len() >= KEPT_FILES && !slots.contains_key(&key) {
        slots.retain(|_, slot| matches!(*lock(&slot.state), State::Finding));
    }
    let slot = slots.entry(key).or_insert_with(|| {
        Arc::new(Slot {
            state: Mutex::new(State::Unasked),
            ended: Condvar::new(),
        })
    });
    Some(Arc::clone(slot))
}

/// Finds it of the file at `path` on this thread for `slot` (counted while it does), remembers it (in the media cache's
/// facts too), and tells the threads that wait for it. A panic, a reading that failed on the way and a file that changed
/// meanwhile are a file that could not be found.
fn find_into(slot: &Slot, path: &Path, counted: Counted) -> Option<Found> {
    let before = (
        crate::read_trouble::failures_for(path),
        crate::media_cache::file_stamp(path),
    );
    let found = if for_tests::read_from_the_file(path) {
        std::panic::catch_unwind(|| find_now(path)).ok().flatten()
    } else {
        None
    };
    // M6.1780: and of a raw file, its damaged places.
    let (found, damage) = found.map_or((None, None), |(found, damage)| (Some(found), damage));
    let after = (
        crate::read_trouble::failures_for(path),
        crate::media_cache::file_stamp(path),
    );
    let found = found.filter(|_| after == before);
    if let Some(found) = &found {
        remember(path, found);
        if let Some(damage) = damage {
            crate::media_cache::remember(DAMAGE, path, &damage.told());
        }
    }
    let found = found.map(kept);
    *lock(&slot.state) = found
        .as_ref()
        .map_or(State::Failed, |found| State::Known(Arc::clone(found)));
    slot.ended.notify_all();
    for_tests::found(path);
    drop(counted);
    found
}

/// Finds it for `slot` on a thread of its own.
fn find_ahead(slot: &Arc<Slot>, path: &Path, counted: Counted) {
    let (finding, owned) = (Arc::clone(slot), path.to_path_buf());
    let spawned = std::thread::Builder::new()
        .name("disccraft-ac3-runs".to_owned())
        .spawn(move || {
            let _ = find_into(&finding, &owned, counted);
        });
    if spawned.is_err() {
        // (No thread: the next asker finds it.)
        *lock(&slot.state) = State::Unasked;
        slot.ended.notify_all();
    }
}

/// What [`ac3_runs`] tells of the file at `path`, found now: of a program or transport stream, what the reading that made
/// its index saw (M6.1779: or, of one whose index was kept from before, a reading of all of it in turn, which tells the kinds
/// of its pictures too: [`crate::ts_index::ac3_seen`]), or else each of its frames read by the index; of a raw file, its
/// frames from its start.
fn find_now(path: &Path) -> Option<(Vec<(usize, Vec<(f64, Ac3Form)>)>, Option<Ac3Damage>)> {
    if crate::raw_ac3::is_raw_ac3(path) {
        return walked(path).map(|(runs, damage)| (vec![(0, runs)], Some(damage)));
    }
    let (source, file) = crate::ts_index::opened(path)?;
    if let Some(seen) = crate::ts_index::ac3_seen(path) {
        return Some((seen.to_vec(), None));
    }
    let in_blocks = crate::ts_probe::looks_like_ps(path);
    let start = crate::leading::video_start_90k(&file);
    let mut all = Vec::new();
    for (number, stream) in file.streams.iter().enumerate() {
        if stream.codec != Codec::Ac3 {
            continue;
        }
        let mut near = if in_blocks {
            crate::NearUnits::in_blocks(&source, &file, number)
        } else {
            crate::NearUnits::new(&source, &file, number)
        };
        let start = start.or_else(|| stream.units.iter().find_map(|unit| unit.pts))?;
        let mut runs: Vec<(f64, Ac3Form)> = Vec::new();
        let mut last: Option<f64> = None;
        for (unit, own) in stream.units.iter().enumerate() {
            let bytes = near.read(unit).ok()?;
            let form = match bd_ac3::starts_with(&bytes) {
                Syncframe::Whole(_) => form_of(&bytes),
                Syncframe::Cut | Syncframe::None => None,
            };
            // (A damaged one says nothing.)
            let Some(form) = form else {
                continue;
            };
            let seconds = own.pts.map_or_else(
                || last.map_or(0.0, |last| last + frame_seconds(form)),
                |pts| apart(pts, start) as f64 / 90_000.0,
            );
            last = Some(seconds);
            if runs.last().is_none_or(|(_, own)| *own != form) {
                if runs.len() >= MOST_CHANGES {
                    return None;
                }
                runs.push((seconds, form));
            }
        }
        all.push((number, runs));
    }
    Some((all, None))
}

/// The runs of the raw AC-3 file `path`, its frames walked from its start, and (M6.1780: in the same reading) its damaged
/// places; `None` when it cannot be read, or its form changes too often. (One that does not start with a syncframe is not
/// read as sound, `crate::raw_ac3`: nothing of its damage is told.)
fn walked(path: &Path) -> Option<(Vec<(f64, Ac3Form)>, Ac3Damage)> {
    let mut file = crate::read_trouble::open_file(path).ok()?;
    let mut walk = Walk::default();
    let mut mend = crate::ac3_mend::Walk::default();
    let mut buffer = vec![0_u8; 1 << 20];
    let mut starts = None;
    loop {
        let read = file.read(&mut buffer).ok()?;
        if read == 0 {
            break;
        }
        let bytes = buffer.get(..read).unwrap_or_default();
        let _ = starts.get_or_insert_with(|| form_of(bytes).is_some());
        walk.take(bytes);
        mend.take(bytes, &mut |_| {});
    }
    let changes = walk.changes()?;
    let runs: Vec<(f64, Ac3Form)> = changes
        .into_iter()
        .map(|(_, played, form)| (played, form))
        .collect();
    let found = mend.end(&mut |_| {});
    // (Of a file of one form at 48 kHz only: another goes through the decoder, M6.1769.)
    let is_one = matches!(runs.as_slice(), [(_, form)] if form.sample_rate == 48_000);
    let damage = match found.form {
        Some(_) if is_one && !found.is_lost && starts == Some(true) => {
            Ac3Damage::of(&found.silent(), found.cut > 0, found.frames)
        }
        _ => Ac3Damage::Unknown,
    };
    Some((runs, damage))
}

/// The fact of a raw file's damaged places ([`Ac3Damage::told`]).
const DAMAGE: &str = "ac3 damage 1";

/// The most damaged places of a file told one by one ([`Ac3Damage`]).
const TOLD_PLACES: usize = 64;

/// M6.1780: what the Dolby Digital of a raw AC-3 file that goes on a disc as it is (frames of one form at 48 kHz) has that
/// is damaged, and is made silent there ([`crate::ac3_mend`]).
#[derive(Debug, Clone, PartialEq)]
pub enum Ac3Damage {
    /// Not known of it: its form changes, it is not at 48 kHz (it is converted), or it has no whole frame.
    Unknown,
    /// Its damaged places: how many frames it has on a disc (the silent ones in those places too), how many places, how long
    /// they play in all (seconds), and the first of them (up to 64), each with when it starts and how long it plays (seconds
    /// of the file). No place: none is damaged. And whether its end is cut off in the middle of a frame (or has other bytes
    /// after its last whole frame), which are left out: no silence is put there.
    Places {
        frames: u64,
        count: usize,
        seconds: f64,
        first: Vec<(f64, f64)>,
        cut: bool,
    },
}

impl Ac3Damage {
    /// Of the silent places `silent` ([`crate::ac3_mend::Found::silent`]), whether its end is `cut`, and how many `frames` it
    /// has on a disc.
    fn of(silent: &[(f64, f64)], cut: bool, frames: u64) -> Self {
        Self::Places {
            frames,
            count: silent.len(),
            seconds: silent.iter().fold(0.0, |all, (_, long)| all + long),
            first: silent.iter().take(TOLD_PLACES).copied().collect(),
            cut,
        }
    }

    /// Whether the file goes on a disc as a copy with its damage mended ([`crate::mend_ac3`]): it has a damaged place, or a
    /// cut end.
    #[must_use]
    pub fn is_mended(&self) -> bool {
        matches!(self, Self::Places { count, cut, .. } if *count > 0 || *cut)
    }

    /// How many frames the file has on a disc, the silent ones in its damaged places too; `None` when not known.
    #[must_use]
    pub fn frames(&self) -> Option<u64> {
        match self {
            Self::Places { frames, .. } => Some(*frames),
            Self::Unknown => None,
        }
    }

    /// As a fact: `-` when not known, else `frames,count,seconds,cut` (cut: 1 or 0) and each place told `;start,length`.
    fn told(&self) -> String {
        match self {
            Self::Unknown => "-".to_owned(),
            Self::Places {
                frames,
                count,
                seconds,
                first,
                cut,
            } => {
                let places = first
                    .iter()
                    .map(|(start, long)| format!(";{start:.4},{long:.4}"));
                let cut = u8::from(*cut);
                let places = places.collect::<String>();
                format!("{frames},{count},{seconds:.4},{cut}{places}")
            }
        }
    }

    /// [`Self::told`] read back.
    fn heard(told: &str) -> Option<Self> {
        if told == "-" {
            return Some(Self::Unknown);
        }
        let mut parts = told.split(';');
        let (frames, rest) = parts.next()?.split_once(',')?;
        let (count, rest) = rest.split_once(',')?;
        let (seconds, cut) = rest.split_once(',')?;
        let first = parts.map(|place| {
            let (start, long) = place.split_once(',')?;
            Some((start.parse().ok()?, long.parse().ok()?))
        });
        Some(Self::Places {
            frames: frames.parse().ok()?,
            count: count.parse().ok()?,
            seconds: seconds.parse().ok()?,
            first: first.collect::<Option<Vec<_>>>()?,
            cut: cut == "1",
        })
    }
}

/// M6.1780: the damaged places of the Dolby Digital of the raw AC-3 file `path`, found in the reading of all its frames that
/// tells its runs ([`ac3_runs`]): as that, `None` where it is not known yet (on a thread that does not wait, while it is
/// being found), the file cannot be read, or it is no raw AC-3 file.
#[must_use]
pub fn ac3_damage(path: &Path) -> Option<Ac3Damage> {
    if !crate::raw_ac3::is_raw_ac3(path) {
        return None;
    }
    let _ = found(path)?;
    crate::media_cache::fact(DAMAGE, path).and_then(|told| Ac3Damage::heard(&told))
}

pub use for_tests::{ac3_runs_found_for_tests, slow_ac3_runs_for_tests};

/// M6.1769, for tests: how the runs of a file are found ([`found`]): slower (a long file on a hard disk), and counted. The
/// files of the other tests running beside are not touched (each test names its own).
mod for_tests {
    use std::path::Path;
    use std::sync::{Mutex, PoisonError};
    use std::time::Duration;

    /// The marks whose files are found slower, and by how much.
    static SLOWER: Mutex<Vec<(String, Duration)>> = Mutex::new(Vec::new());
    /// The marks whose files are counted, and how many findings of them ended.
    static COUNTED: Mutex<Vec<(String, u64)>> = Mutex::new(Vec::new());

    /// Whether the path `path` has `mark` in it.
    fn marked(path: &Path, mark: &str) -> bool {
        path.to_string_lossy().contains(mark)
    }

    /// The file at `path` is about to be read: where a test says so, later (until the delay is over, or the test ends it).
    /// Whether it can be read (always).
    pub(super) fn read_from_the_file(path: &Path) -> bool {
        let started = std::time::Instant::now();
        loop {
            let delay = {
                let slower = SLOWER.lock().unwrap_or_else(PoisonError::into_inner);
                slower
                    .iter()
                    .find(|(mark, _)| marked(path, mark))
                    .map(|(_, delay)| *delay)
            };
            let left = delay.map_or(Duration::ZERO, |delay| {
                delay.saturating_sub(started.elapsed())
            });
            if left.is_zero() {
                return true;
            }
            std::thread::sleep(left.min(Duration::from_millis(10)));
        }
    }

    /// A finding of the file at `path` ended.
    pub(super) fn found(path: &Path) {
        let mut counted = COUNTED.lock().unwrap_or_else(PoisonError::into_inner);
        for (mark, count) in counted.iter_mut() {
            if marked(path, mark) {
                *count = count.saturating_add(1);
            }
        }
    }

    /// M6.1769, for tests: the files whose path has `mark` in it are found `delay` later (a long file on a hard disk); a zero
    /// delay ends it, also for those waiting to be found.
    #[doc(hidden)]
    pub fn slow_ac3_runs_for_tests(mark: &str, delay: Duration) {
        let mut slower = SLOWER.lock().unwrap_or_else(PoisonError::into_inner);
        slower.retain(|(known, _)| known != mark);
        if !delay.is_zero() {
            slower.push((mark.to_owned(), delay));
        }
    }

    /// M6.1769, for tests: how many findings of the files whose path has `mark` in it have ended since a test first asked for
    /// `mark` (that first ask starts the count and says 0).
    #[doc(hidden)]
    pub fn ac3_runs_found_for_tests(mark: &str) -> u64 {
        let mut counted = COUNTED.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, count)) = counted.iter().find(|(known, _)| known == mark) {
            return *count;
        }
        counted.push((mark.to_owned(), 0));
        0
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::{Ac3Damage, Walk, ac3_damage, form_of, heard, told};
    use crate::Ac3Form;

    /// A silent syncframe of `acmod`, `lfe` and `kbps` at 48 kHz (whose CRCs check).
    fn frame(acmod: u8, lfe: bool, kbps: u32) -> Vec<u8> {
        disccraft_ac3enc::silent_frame(acmod, lfe, kbps).unwrap()
    }

    fn form(acmod: u8, lfe: bool, kbps: u32) -> Ac3Form {
        Ac3Form {
            sample_rate: 48_000,
            kbps,
            acmod,
            lfe,
        }
    }

    /// M6.1769: the form of a syncframe is read of every layout, with and without the LFE channel, and at 44.1 and 32 kHz
    /// too (the fields before lfeon differ with acmod: 4.4.2.4 to 4.4.2.6).
    #[test]
    fn a_frames_form_is_read() {
        for acmod in 0..8 {
            for lfe in [false, true] {
                for kbps in [192, 448] {
                    assert_eq!(
                        form_of(&frame(acmod, lfe, kbps)),
                        Some(form(acmod, lfe, kbps)),
                        "{acmod} {lfe} {kbps}"
                    );
                }
            }
        }
        // (fscod 1 and 2 of the same frame.)
        let mut other = frame(7, true, 384);
        other[4] = other[4] & 0x3F | 0x40;
        assert_eq!(
            form_of(&other).map(|form| (form.sample_rate, form.kbps, form.acmod, form.lfe)),
            Some((44_100, 384, 7, true))
        );
        other[4] = other[4] & 0x3F | 0x80;
        assert_eq!(form_of(&other).map(|form| form.sample_rate), Some(32_000));
        other[4] |= 0xC0;
        assert_eq!(form_of(&other), None);
        // (E-AC-3: bsid 16.)
        let mut plus = frame(2, false, 192);
        plus[5] = 16 << 3;
        assert_eq!(form_of(&plus), None);
        assert_eq!(form_of(&[0x0B, 0x77, 0, 0]), None);
    }

    /// M6.1769: a stream's frames are found however its bytes come (a byte at a time, in packets of 184 bytes), with the time
    /// stamp of the PES packet each form starts in; a frame whose header is damaged, and bytes between frames that are none,
    /// are passed over, and a single frame of another form is no change.
    #[test]
    fn where_a_streams_form_changes_is_found() {
        let (two, six) = (frame(2, false, 384), frame(7, true, 384));
        let mut damaged = two.clone();
        damaged[4] |= 0xC0;
        // Three PES packets: 2.0 with a single 5.1 frame and a damaged one in it, then 2.0 and 5.1 (from its third frame, with
        // bytes that look like a frame's start after it), then 5.1.
        let packets: Vec<(i64, Vec<u8>)> = vec![
            (1000, [&two[..], &two, &six, &two, &damaged, &two].concat()),
            (
                1000 + 6 * 2880,
                [&two[..], &two, &six, &[0x0B, 0x77, 1, 2, 3], &six, &six].concat(),
            ),
            (1000 + 12 * 2880, [&six[..], &six].concat()),
        ];
        for chunk in [1, 7, 184, 100_000] {
            let mut walk = Walk::default();
            for (pts, bytes) in &packets {
                let mut chunks = bytes.chunks(chunk);
                walk.begin(Some(*pts), chunks.next().unwrap());
                for more in chunks {
                    walk.take(more);
                }
            }
            let changes = walk.changes().unwrap();
            let changes: Vec<_> = changes
                .iter()
                .map(|(time, _, form)| (*time, form.acmod))
                .collect();
            assert_eq!(
                changes,
                vec![(Some((1000, 0)), 2), (Some((1000 + 6 * 2880, 2)), 7)],
                "{chunk}"
            );
        }
    }

    /// M6.1769: how long the frames before a change play is counted by their own rates (a raw file has no time stamps).
    #[test]
    fn a_raw_streams_changes_are_timed_by_its_frames() {
        let (two, six) = (frame(2, false, 192), frame(6, false, 448));
        let mut bytes = Vec::new();
        for number in 0..40 {
            bytes.extend(if (10..25).contains(&number) {
                &six
            } else {
                &two
            });
        }
        let mut walk = Walk::default();
        for part in bytes.chunks(1000) {
            walk.take(part);
        }
        let changes = walk.changes().unwrap();
        let changes: Vec<_> = changes
            .iter()
            .map(|(time, played, form)| (*time, (played * 1000.0).round(), form.acmod))
            .collect();
        assert_eq!(
            changes,
            [(None, 0.0, 2), (None, 320.0, 6), (None, 800.0, 2)]
        );
    }

    /// M6.1769: what is found is remembered and read back as it was; an empty fact is a file without Dolby Digital.
    #[test]
    fn runs_are_remembered() {
        let found = vec![
            (
                1,
                vec![(0.0, form(2, false, 384)), (4.0107, form(7, true, 384))],
            ),
            (3, vec![(-0.5, form(6, false, 448))]),
        ];
        assert_eq!(heard(&told(&found)), Some(found));
        assert_eq!(heard(""), Some(Vec::new()));
        assert_eq!(heard("1=x"), None);
    }

    /// M6.1780: where a raw AC-3 file of one form at 48 kHz is damaged is found as its runs are, and remembered: each place
    /// with when it starts and how long it plays, and whether its end is cut off. A file whose form changes (converted) is not
    /// told of.
    #[test]
    fn where_a_raw_file_is_damaged_is_found_and_remembered() {
        let dir = disccraft_test_support::TempDir::new("ac3-runs-damage").unwrap();
        let two = frame(2, false, 192);
        let clean: Vec<u8> = (0..100).flat_map(|_| two.clone()).collect();
        let mut damaged = clean.clone();
        let mut state = 7_u32;
        for byte in &mut damaged[40 * 768..45 * 768] {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            *byte = match (state >> 16) as u8 {
                0x0B => 0,
                other => other,
            };
        }
        let cut = &clean[..clean.len() - 100];
        let six: Vec<u8> = (0..40).flat_map(|_| frame(7, true, 448)).collect();
        let changing = [&clean[..], &six, &clean].concat();
        let write = |name: &str, bytes: &[u8]| {
            let path = dir.join(name);
            std::fs::write(&path, bytes).unwrap();
            path
        };
        let head = write("head.ac3", &clean[100..]);
        let (clean, damaged, cut, changing) = (
            write("clean.ac3", &clean),
            write("damaged.ac3", &damaged),
            write("cut.ac3", cut),
            write("changing.ac3", &changing),
        );
        let places = |frames, count, seconds, first: Vec<(f64, f64)>, cut| Ac3Damage::Places {
            frames,
            count,
            seconds,
            first,
            cut,
        };
        let found = ac3_damage(&damaged).unwrap();
        assert_eq!(found.told(), "100,1,0.1600,0;1.2800,0.1600");
        assert!(found.is_mended());
        // (Its five frames of damaged bytes are five silent ones.)
        assert_eq!(found.frames(), Some(100));
        let heard = Ac3Damage::heard(&found.told()).unwrap();
        assert_eq!(heard.told(), found.told());
        assert_eq!(
            ac3_damage(&clean),
            Some(places(100, 0, 0.0, Vec::new(), false))
        );
        assert!(!ac3_damage(&clean).unwrap().is_mended());
        let found = ac3_damage(&cut).unwrap();
        assert_eq!(found, places(99, 0, 0.0, Vec::new(), true));
        assert!(found.is_mended());
        assert_eq!(Ac3Damage::heard(&found.told()), Some(found));
        assert_eq!(ac3_damage(&changing), Some(Ac3Damage::Unknown));
        // (One cut at its start is not read as sound: nothing is told of it.)
        assert_eq!(ac3_damage(&head), Some(Ac3Damage::Unknown));
        assert_eq!(Ac3Damage::heard("-"), Some(Ac3Damage::Unknown));
        assert_eq!(Ac3Damage::heard("1,0.5"), None);
        assert_eq!(Ac3Damage::heard("1,0.5,0"), None);
        assert_eq!(Ac3Damage::Unknown.frames(), None);
        // (Not of another file.)
        assert_eq!(ac3_damage(&dir.join("clean.wav")), None);
    }
}
