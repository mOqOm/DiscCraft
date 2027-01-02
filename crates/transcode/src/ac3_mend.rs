//! M6.1780: the damaged places of a raw Dolby Digital (AC-3) file that goes on a disc as it is, and that file with silent
//! frames in their place.
//!
//! A recording made where the reception was bad, or a file read back from a damaged disk, has bytes in its sound that
//! are no syncframe: some lost, some wrong. The multiplexer reads a raw file's frames one after the other from the
//! syncword of each (ETSI TS 102 366 V1.4.1 4.3.1 and 4.4.1; ATSC A/52 5.3 and 5.4.1), and the build stopped at the
//! first such place ("AC-3 sync word not found", at a cut end "truncated AC-3 frame").
//!
//! Here the file is walked frame by frame. A syncframe whose syncinfo and bsi are those of the file's first whole frame
//! (the same sampling frequency, bit rate, channels and LFE channel: [`crate::ac3_runs::form_of`]) and whose two CRCs
//! check (6.10.1: the register is zero after the first 5/8 of the syncframe and after the rest, the syncword left out)
//! is kept. The bytes up to the next such frame are a damaged place, and as many silent frames of that form take their
//! place as frames of that size it takes to hold them, rounded up: bytes made wrong are whole frames of it, and where bytes
//! were lost (a recording missing packets of its sound), what is left of the frames they were in is less than those
//! frames (the frames before and after a place are of the same form: a file whose form changes is converted, M6.1769, and
//! walked for nothing here). A place at the start (a first frame whose CRCs
//! do not check) is made silent too, so that what follows stays at its time; the bytes after the last whole frame (a cut
//! end) are left out. (A file that does not start with a syncframe is not read at all, as before: `crate::raw_ac3`.)
//!
//! A frame of that form which is as long as the form says and is followed by the next frame's syncword, but whose CRCs
//! do not check, is damaged inside ([`Kind::Inside`]). It is made silent only while such frames are few and short: a
//! program that writes wrong CRCs (or none) makes a file whose every frame is of this kind, though it sounds right, and
//! such a file went on the disc as it was and still does ([`Found::inside_is_damage`]).

use std::io::{Read, Write};
use std::path::Path;

use crate::Ac3Form;
use crate::bd_ac3::{self, SYNC, Syncframe};

/// What a damaged place is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Bytes that are no frame of the file's form.
    Bytes,
    /// Frames of the file's form, in step, whose CRCs do not check.
    Inside,
}

/// A damaged place: how many frames of the file come before it (silent ones too), how many silent frames take its place,
/// and what it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Place {
    pub(crate) frame: u64,
    pub(crate) frames: u64,
    pub(crate) kind: Kind,
}

/// The most places kept: past that, the file is no recording of sound with damage in it.
const MOST_PLACES: usize = 100_000;

/// M6.1780: frames damaged inside ([`Kind::Inside`]) are damage only while they are no more than one in this many of the
/// file's frames. Measured (docs/backlog.md) with bits of a minute of ffmpeg's Dolby Digital (stereo at 192 kbit/s, 5.1
/// at 448) turned over at random: one in 20 is about where 75 to 90 % of the seconds have such a frame (one bit in 100,000
/// to 300,000), and the sound is broken all along, silent or not; a program that writes wrong CRCs makes them all so.
pub const AC3_INSIDE_SHARE: u64 = 20;
/// M6.1780: nor while more than this many of them come one after the other (a quarter of a second): a part of a file that
/// was written with wrong CRCs. Where bits were turned over at random and fewer than one in 20 frames was damaged, no more
/// than 2 came one after the other; bytes made wrong in a run (a burst, packets of another stream in their place) are no
/// frames ([`Kind::Bytes`]).
pub const AC3_INSIDE_RUN: u64 = 8;

/// What the walk of a file found ([`Walk`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Found {
    /// The form of its frames (of its first whole one) and their size, bytes; `None` when it has no whole frame.
    pub(crate) form: Option<(Ac3Form, usize)>,
    /// How many frames it has on a disc: those kept, those damaged inside and the silent ones.
    pub(crate) frames: u64,
    pub(crate) places: Vec<Place>,
    /// How many frames are damaged inside, and the most of them one after the other.
    pub(crate) inside: u64,
    pub(crate) longest_inside: u64,
    /// Whether there were more places than are kept.
    pub(crate) is_lost: bool,
    /// The bytes after its last whole frame, which are left out (an end cut off in the middle of a frame).
    pub(crate) cut: u64,
}

impl Found {
    /// Whether its frames that are damaged inside are taken for damage ([`AC3_INSIDE_SHARE`], [`AC3_INSIDE_RUN`]).
    pub(crate) fn inside_is_damage(&self) -> bool {
        self.inside.saturating_mul(AC3_INSIDE_SHARE) <= self.frames
            && self.longest_inside <= AC3_INSIDE_RUN
    }

    /// Its damaged places that are made silent: each with when it starts and how long it plays, seconds.
    pub(crate) fn silent(&self) -> Vec<(f64, f64)> {
        let Some((form, _)) = self.form else {
            return Vec::new();
        };
        let frame = bd_ac3::SAMPLES as f64 / f64::from(form.sample_rate.max(1));
        let inside = self.inside_is_damage();
        let places = self.places.iter().filter(|place| place.frames > 0);
        let places = places.filter(|place| inside || place.kind == Kind::Bytes);
        let mut silent: Vec<(f64, f64)> = Vec::new();
        for place in places {
            let (start, length) = (place.frame as f64 * frame, place.frames as f64 * frame);
            match silent.last_mut() {
                // (Places one after the other are one.)
                Some((before, long)) if (*before + *long - start).abs() < frame / 2.0 => {
                    *long += length;
                }
                _ => silent.push((start, length)),
            }
        }
        silent
    }
}

/// What the walk gives, frame by frame, as it goes ([`Walk::take`]).
pub(crate) enum Piece<'a> {
    /// A whole frame.
    Frame(&'a [u8]),
    /// A frame damaged inside.
    Inside(&'a [u8]),
    /// So many silent frames.
    Silent(u64),
}

/// The walk of a raw AC-3 file's bytes, as they come.
#[derive(Debug, Default)]
pub(crate) struct Walk {
    /// The bytes not walked yet.
    held: Vec<u8>,
    /// The bytes of the damaged place being passed over (none: 0).
    bad: u64,
    /// The frames damaged inside one after the other up to here.
    inside_run: u64,
    found: Found,
}

impl Walk {
    /// The next bytes of the file: each frame found in them (and in those before) given to `give`.
    pub(crate) fn take(&mut self, bytes: &[u8], give: &mut impl FnMut(Piece<'_>)) {
        self.held.extend_from_slice(bytes);
        let used = self.walk(false, give);
        let _ = self.held.drain(..used);
    }

    /// The end of the file: what it found.
    pub(crate) fn end(mut self, give: &mut impl FnMut(Piece<'_>)) -> Found {
        let _ = self.walk(true, give);
        // (The bytes after the last whole frame are a cut end, and left out.)
        self.found.cut = self.bad;
        self.found
    }

    /// Walks the held bytes as far as it can (`ended`: all of them); how many it used.
    fn walk(&mut self, ended: bool, give: &mut impl FnMut(Piece<'_>)) -> usize {
        let held = std::mem::take(&mut self.held);
        let mut at = 0_usize;
        while let Some(rest) = held.get(at..).filter(|rest| !rest.is_empty()) {
            match self.step(rest, ended) {
                Step::More => break,
                Step::Frame(len) => {
                    self.kept(Piece::Frame(rest.get(..len).unwrap_or_default()), give);
                    at = at.saturating_add(len);
                }
                Step::Inside(len) => {
                    self.kept(Piece::Inside(rest.get(..len).unwrap_or_default()), give);
                    at = at.saturating_add(len);
                }
                Step::Bad(len) => {
                    self.bad = self.bad.saturating_add(len as u64);
                    at = at.saturating_add(len);
                }
            }
        }
        self.held = held;
        at
    }

    /// What `rest` (of held bytes; `ended`: all there are) starts with.
    fn step(&mut self, rest: &[u8], ended: bool) -> Step {
        match bd_ac3::starts_with(rest) {
            Syncframe::Whole(len) => {
                let form = crate::ac3_runs::form_of(rest);
                match (self.found.form, form) {
                    (None, Some(form)) => {
                        self.found.form = Some((form, len));
                        return Step::Frame(len);
                    }
                    (Some(own), Some(form)) if own == (form, len) => return Step::Frame(len),
                    _ => {}
                }
            }
            Syncframe::Cut if !ended => return Step::More,
            Syncframe::Cut | Syncframe::None => {}
        }
        if let Some((form, len)) = self.found.form
            && rest.starts_with(&SYNC)
            && crate::ac3_runs::form_of(rest) == Some(form)
            && frame_len(rest) == Some(len)
        {
            match rest.get(len..len.saturating_add(SYNC.len())) {
                Some(next) if next == SYNC => return Step::Inside(len),
                // (The last frame of the file, as long as it is meant to be.)
                None if ended && rest.len() == len => return Step::Inside(len),
                None if !ended => return Step::More,
                _ => {}
            }
        }
        // A damaged byte: on to the next byte that may start a syncword.
        let next = rest
            .get(1..)
            .unwrap_or_default()
            .iter()
            .position(|byte| *byte == SYNC[0]);
        match next {
            Some(next) => Step::Bad(next.saturating_add(1)),
            None if ended => Step::Bad(rest.len()),
            // (The last byte may be the first of a syncword.)
            None if rest.len() > 1 => Step::Bad(rest.len() - 1),
            None => Step::More,
        }
    }

    /// A frame (whole or damaged inside) is walked: the damaged place before it ends.
    fn kept(&mut self, piece: Piece<'_>, give: &mut impl FnMut(Piece<'_>)) {
        self.close(give);
        if let Piece::Inside(_) = piece {
            self.inside_run = self.inside_run.saturating_add(1);
            self.found.inside = self.found.inside.saturating_add(1);
            self.found.longest_inside = self.found.longest_inside.max(self.inside_run);
            self.place(1, Kind::Inside);
        } else {
            self.inside_run = 0;
        }
        self.found.frames = self.found.frames.saturating_add(1);
        give(piece);
    }

    /// The damaged place passed over ends here: as many silent frames as it takes to hold it, rounded up (none: it is
    /// noted no more).
    fn close(&mut self, give: &mut impl FnMut(Piece<'_>)) {
        let bad = std::mem::take(&mut self.bad);
        let Some((_, len)) = self.found.form else {
            return;
        };
        let frames = bad.div_ceil((len as u64).max(1));
        if frames == 0 {
            return;
        }
        self.place(frames, Kind::Bytes);
        self.found.frames = self.found.frames.saturating_add(frames);
        give(Piece::Silent(frames));
    }

    /// Notes a damaged place of `frames` frames where the next frame is.
    fn place(&mut self, frames: u64, kind: Kind) {
        if self.found.places.len() >= MOST_PLACES {
            self.found.is_lost = true;
            return;
        }
        self.found.places.push(Place {
            frame: self.found.frames,
            frames,
            kind,
        });
    }
}

/// What the walk does with the bytes at hand ([`Walk::step`]).
enum Step {
    /// It needs more of them.
    More,
    /// A whole frame of so many bytes.
    Frame(usize),
    /// A frame damaged inside.
    Inside(usize),
    /// So many damaged bytes.
    Bad(usize),
}

/// The size of the syncframe `frame` starts with, bytes, as its syncinfo says (Table 4.13).
fn frame_len(frame: &[u8]) -> Option<usize> {
    let code = *frame.get(4)?;
    Some(bd_ac3::frame_words(code >> 6, code & 0x3F)?.saturating_mul(2))
}

/// Walks all of `reader`; `give` is given each frame.
pub(crate) fn walk_all(mut reader: impl Read, give: &mut impl FnMut(Piece<'_>)) -> Option<Found> {
    let mut walk = Walk::default();
    let mut buffer = vec![0_u8; 1 << 20];
    loop {
        let read = reader.read(&mut buffer).ok()?;
        if read == 0 {
            break;
        }
        walk.take(buffer.get(..read).unwrap_or_default(), give);
    }
    Some(walk.end(give))
}

/// M6.1780: writes the raw AC-3 file `path` to `out` with its damaged places silent ([`Found::silent`]), as the walk of it
/// `found` (read before, or `None`: read now) says; how many silent frames it put in.
///
/// # Errors
///
/// When the file cannot be read or `out` written, or it has no whole frame of AC-3.
pub(crate) fn write_mended(path: &Path, out: &Path, found: Option<&Found>) -> std::io::Result<u64> {
    let invalid =
        |what: &str| std::io::Error::new(std::io::ErrorKind::InvalidData, what.to_owned());
    let open = || crate::read_trouble::open_file(path);
    let walked;
    let found = match found {
        Some(found) => found,
        None => {
            walked = walk_all(open()?, &mut |_| {}).ok_or_else(|| invalid("cannot be read"))?;
            &walked
        }
    };
    let Some((form, _)) = found.form else {
        return Err(invalid("no frame of Dolby Digital in it"));
    };
    let silent = disccraft_ac3enc::silent_frame(form.acmod, form.lfe, form.kbps)
        .map_err(|err| invalid(&err.to_string()))?;
    let inside = found.inside_is_damage();
    let mut writer = std::io::BufWriter::with_capacity(1 << 20, std::fs::File::create(out)?);
    let (mut written, mut failed) = (0_u64, None);
    let mut put = |bytes: &[u8]| {
        if failed.is_none()
            && let Err(err) = writer.write_all(bytes)
        {
            failed = Some(err);
        }
    };
    let again = walk_all(open()?, &mut |piece| match piece {
        Piece::Frame(frame) => put(frame),
        Piece::Inside(frame) if !inside => put(frame),
        Piece::Inside(_) => {
            written = written.saturating_add(1);
            put(&silent);
        }
        Piece::Silent(frames) => {
            written = written.saturating_add(frames);
            (0..frames).for_each(|_| put(&silent));
        }
    });
    if let Some(err) = failed {
        return Err(err);
    }
    writer.flush()?;
    // (The file changed while it was read.)
    if again.as_ref() != Some(found) {
        return Err(invalid("it changed while it was read"));
    }
    Ok(written)
}

/// M6.1780: writes the raw AC-3 file `path` (frames of one form at 48 kHz) to `out` with its damaged places silent: as many
/// silent frames of its form as fit in each ([`crate::ac3_damage`] tells where they are). Gives how many silent frames it put
/// in.
///
/// # Errors
///
/// [`TranscodeError::Io`] when the file cannot be read or `out` written, it has no whole frame of AC-3, or it changes while
/// it is read.
pub fn mend_ac3(path: &Path, out: &Path) -> Result<u64, crate::TranscodeError> {
    write_mended(path, out, None).map_err(|err| crate::TranscodeError::Io {
        path: path.display().to_string(),
        message: err.to_string(),
    })
}

#[cfg(test)]
#[allow(clippy::indexing_slicing)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{Found, mend_ac3, walk_all};

    /// The bytes of a frame of the tone ([`tone`]).
    const FRAME: usize = 768;
    /// How long a frame plays, seconds.
    const PLAYS: f64 = 0.032;

    /// `seconds` of a tone that rises (each frame unlike the others), stereo at 192 kbit/s, from DiscCraft's own AC-3
    /// encoder, in `dir`.
    fn tone(dir: &Path, seconds: u32) -> Vec<u8> {
        let wav = dir.join("tone.wav");
        let samples = 48_000 * seconds;
        let data: Vec<u8> = (0..samples)
            .flat_map(|n| {
                let at = f64::from(n) / 48_000.0;
                let value = (at * (300.0 + 100.0 * at) * std::f64::consts::TAU).sin();
                let value = (value * 8_000.0) as i16;
                [value, value]
            })
            .flat_map(i16::to_le_bytes)
            .collect();
        let mut bytes = b"RIFF".to_vec();
        bytes.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        for (value, width) in [
            (16_u32, 4),
            (1, 2),
            (2, 2),
            (48_000, 4),
            (192_000, 4),
            (4, 2),
            (16, 2),
        ] {
            bytes.extend_from_slice(&value.to_le_bytes()[..width]);
        }
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&data);
        std::fs::write(&wav, bytes).unwrap();
        let ac3 = dir.join("tone.ac3");
        let encoded = disccraft_ac3enc::encode_wav(&wav, &ac3).unwrap();
        assert_eq!(encoded.kbps, 192);
        std::fs::read(&ac3).unwrap()
    }

    /// `count` bytes that are no syncframe (none of them starts a syncword).
    fn garbage(count: usize, seed: u32) -> Vec<u8> {
        let mut state = seed;
        (0..count)
            .map(|_| {
                state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                match (state >> 16) as u8 {
                    0x0B => 0x0C,
                    byte => byte,
                }
            })
            .collect()
    }

    /// The silent frame of the tone's form.
    fn silent() -> Vec<u8> {
        disccraft_ac3enc::silent_frame(2, false, 192).unwrap()
    }

    /// What the walk of `bytes` finds, and the copy with its damage mended, with how many silent frames it put in.
    fn mended(dir: &Path, bytes: &[u8]) -> (Found, Vec<u8>, u64) {
        let (path, out): (PathBuf, PathBuf) = (dir.join("in.ac3"), dir.join("out.ac3"));
        std::fs::write(&path, bytes).unwrap();
        let found = walk_all(std::fs::File::open(&path).unwrap(), &mut |_| {}).unwrap();
        let written = mend_ac3(&path, &out).unwrap();
        (found, std::fs::read(&out).unwrap(), written)
    }

    /// Whether the places `silent` are those `expected` (start, length: seconds).
    fn places_are(silent: &[(f64, f64)], expected: &[(f64, f64)]) -> bool {
        silent.len() == expected.len()
            && silent
                .iter()
                .zip(expected)
                .all(|((start, long), (want, wanted))| {
                    (start - want).abs() < 1e-6 && (long - wanted).abs() < 1e-6
                })
    }

    /// M6.1780: bytes of a raw AC-3 file that are no frames (made wrong, lost) are as many silent frames of its form as it
    /// takes to hold them, rounded up, and the frames before and after stay as they are and where they were; the bytes after
    /// the last whole frame are left out.
    #[test]
    fn damaged_bytes_are_as_many_silent_frames() {
        let dir = disccraft_test_support::TempDir::new("ac3-mend-bytes").unwrap();
        let tone = tone(dir.path(), 8);
        assert_eq!(tone.len() % FRAME, 0);
        let frames: Vec<&[u8]> = tone.chunks(FRAME).collect();
        let count = frames.len();
        let silent = silent();
        assert_eq!(silent.len(), FRAME);
        // Undamaged: the file as it is.
        let (found, out, written) = mended(dir.path(), &tone);
        assert_eq!(
            (found.frames, found.places.len(), found.cut, written),
            (count as u64, 0, 0, 0)
        );
        assert_eq!(out, tone);
        // Ten frames of bytes made wrong from the middle of frame 50: frames 50 to 60 (both cut into) are silent.
        let mut wrong = tone.clone();
        wrong.splice(50 * FRAME + 384..60 * FRAME + 384, garbage(10 * FRAME, 1));
        let (found, out, written) = mended(dir.path(), &wrong);
        assert_eq!(
            (found.frames, written, out.len()),
            (count as u64, 11, tone.len())
        );
        assert!(
            places_are(&found.silent(), &[(50.0 * PLAYS, 11.0 * PLAYS)]),
            "{:?}",
            found.silent()
        );
        let out: Vec<&[u8]> = out.chunks(FRAME).collect();
        assert_eq!(out[..50], frames[..50]);
        assert!(out[50..61].iter().all(|frame| *frame == silent));
        assert_eq!(out[61..], frames[61..]);
        // 1000 bytes lost in frame 100: what is left of it and of frame 101 (536 bytes) is one silent frame.
        let mut lost = tone.clone();
        lost.drain(100 * FRAME + 100..100 * FRAME + 1100);
        let (found, out, written) = mended(dir.path(), &lost);
        assert_eq!((found.frames, written), (count as u64 - 1, 1));
        assert!(places_are(&found.silent(), &[(100.0 * PLAYS, PLAYS)]));
        let out: Vec<&[u8]> = out.chunks(FRAME).collect();
        assert_eq!(
            (out[..100] == frames[..100], out[100] == &silent[..]),
            (true, true)
        );
        assert_eq!(out[101..], frames[102..]);
        // A cut end: the rest of the last frame is left out, and nothing is silent.
        let cut = &tone[..tone.len() - 300];
        let (found, out, written) = mended(dir.path(), cut);
        assert_eq!(
            (found.frames, found.cut, written),
            (count as u64 - 1, 468, 0)
        );
        assert!(found.silent().is_empty());
        assert_eq!(out, tone[..tone.len() - FRAME]);
        // Bytes made wrong at the start, in the first frame: it is silent, and the others stay at their times.
        let mut start = tone.clone();
        start.splice(10..200, garbage(190, 2));
        let (found, out, _) = mended(dir.path(), &start);
        assert!(
            places_are(&found.silent(), &[(0.0, PLAYS)]),
            "{:?}",
            found.silent()
        );
        assert_eq!(
            (out[..FRAME] == silent[..], out[FRAME..] == tone[FRAME..]),
            (true, true)
        );
    }

    /// `frames` with the byte 400 of each frame whose number `is_damaged` says turned over: its CRCs do not check, and it is
    /// as long as the others and where it is meant to be.
    fn damaged_inside(frames: &[&[u8]], is_damaged: impl Fn(usize) -> bool) -> Vec<u8> {
        let mut bytes = Vec::new();
        for (number, frame) in frames.iter().enumerate() {
            let mut frame = frame.to_vec();
            if is_damaged(number) {
                frame[400] ^= 0xFF;
            }
            bytes.extend(frame);
        }
        bytes
    }

    /// M6.1780: a frame whose CRCs do not check but that is in step is silent while such frames are few and short; a file
    /// with many of them, or with a long run of them (a program that writes wrong CRCs: its sound is right), goes as it is.
    #[test]
    fn frames_damaged_inside_are_silent_only_while_they_are_few_and_short() {
        let dir = disccraft_test_support::TempDir::new("ac3-mend-inside").unwrap();
        let tone = tone(dir.path(), 8);
        let frames: Vec<&[u8]> = tone.chunks(FRAME).collect();
        let count = frames.len();
        let silent = silent();
        // Three frames, and eight one after the other (AC3_INSIDE_RUN): silent.
        let few = damaged_inside(&frames, |number| {
            [30, 90, 91].contains(&number) || (150..158).contains(&number)
        });
        let (found, out, written) = mended(dir.path(), &few);
        assert_eq!((found.inside, found.longest_inside, written), (11, 8, 11));
        assert!(found.inside_is_damage());
        assert!(places_are(
            &found.silent(),
            &[
                (30.0 * PLAYS, PLAYS),
                (90.0 * PLAYS, 2.0 * PLAYS),
                (150.0 * PLAYS, 8.0 * PLAYS)
            ]
        ));
        let out: Vec<&[u8]> = out.chunks(FRAME).collect();
        for (number, frame) in out.iter().enumerate() {
            let is_silent = [30, 90, 91].contains(&number) || (150..158).contains(&number);
            assert_eq!(*frame == &silent[..], is_silent, "{number}");
            if !is_silent {
                assert_eq!(*frame, frames[number]);
            }
        }
        // Nine one after the other: the file as it is (with bytes made wrong elsewhere, those are silent still).
        let run = damaged_inside(&frames, |number| (150..159).contains(&number));
        let (found, out, written) = mended(dir.path(), &run);
        assert_eq!((found.longest_inside, written), (9, 0));
        assert!(!found.inside_is_damage() && found.silent().is_empty());
        assert_eq!(out, run);
        let mut both = run.clone();
        both.splice(20 * FRAME..21 * FRAME, garbage(FRAME, 3));
        let (found, out, written) = mended(dir.path(), &both);
        assert_eq!(written, 1);
        assert!(places_are(&found.silent(), &[(20.0 * PLAYS, PLAYS)]));
        assert_eq!(
            (
                out[..20 * FRAME] == run[..20 * FRAME],
                out[21 * FRAME..] == run[21 * FRAME..]
            ),
            (true, true)
        );
        // One in 20 spread over the file (AC3_INSIDE_SHARE): silent; one more: as it is.
        let spread = |many: usize| {
            damaged_inside(&frames, move |number| {
                number % 19 == 7 && number / 19 < many
            })
        };
        let allowed = count / 20;
        let (found, _, written) = mended(dir.path(), &spread(allowed));
        assert_eq!((found.inside, written), (allowed as u64, allowed as u64));
        let (found, out, written) = mended(dir.path(), &spread(allowed + 1));
        assert_eq!((found.inside, written), (allowed as u64 + 1, 0));
        assert_eq!(out, spread(allowed + 1));
        // Every frame but the first written with wrong CRCs: as it is, nothing silent.
        let all = damaged_inside(&frames, |number| number > 0);
        let (found, out, written) = mended(dir.path(), &all);
        assert_eq!(
            (found.frames, found.inside, written),
            (count as u64, count as u64 - 1, 0)
        );
        assert!(found.silent().is_empty());
        assert_eq!(out, all);
    }
}
