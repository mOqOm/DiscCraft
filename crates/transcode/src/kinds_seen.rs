//! M6.1410: where the pictures of a program or transport stream change their kind ([`crate::other_kinds`]), seen in the one
//! reading of the whole file that makes its index ([`crate::ts_index`]).
//!
//! [`crate::picture_kinds`] looked at 1024 of a file's key pictures, one every ten seconds of three hours (each is read on
//! its own: all of a long recording's would take a hard disk minutes). A part shorter than that between two of them, an
//! advertisement in another shape or the change from one programme to the next, could be missed: it went on the disc as it
//! is, its pictures in the wrong shape or, of another size, pictures a DVD player cannot show. The index reads every byte
//! of the file once, in turn: [`Watched`] is the file as the index reads it, and sees the sequence headers (ISO/IEC 13818-2
//! 6.2.2.1) and the sequence parameter sets (ITU-T H.264 7.3.2.1.1) of each video stream on the way, in its transport
//! packets (ISO/IEC 13818-1 2.4.3.2) or its packs (2.5.3.3, and ISO/IEC 11172-1 2.4.3.2 of an MPEG-1 system stream), and
//! their PES packets (2.4.3.6). Only where a stream's kind changes is kept. What is read is looked at on a thread of its own
//! beside the reading, and only the bytes that can be the code of such a header are looked at closely ([`next_header`]),
//! so the index is not made more slowly. When the index is not made by reading the file (craft-media keeps it between
//! runs), or does not read all of it in turn, nothing is seen, and the key pictures are looked at as before.
//!
//! M6.1769: and where its Dolby Digital changes its form ([`crate::ac3_runs`]), in the PES packets of private stream 1.
//!
//! M6.1772: both are seen also where the index store first looks at a few places of the file (each run that uses the media
//! cache does: the window, the command line, MCP), before the index reads all of it in turn: what is read ahead of what was
//! read in turn is passed over, and seen as it is read in turn. Such a reading was taken for one that does not read all of
//! the file in turn, and nothing was seen: from M6.1410 on, the kinds of the pictures were seen in the tests alone, which
//! have no media cache. When the index is kept from before, the file is read through for it once
//! ([`crate::programmes::seen_by_reading`]).

use std::collections::HashMap;
use std::io;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::thread::JoinHandle;

use craft_media::source::ByteSource;

use crate::ac3_runs::{PRIVATE, SoundSeen, Walk};
use crate::h264_sps;
use crate::picture_kinds::{Kind, Mpeg2Kind};

/// A transport packet's sync byte, and its bytes.
const SYNC: u8 = 0x47;
const PACKET: usize = 188;
/// The bytes of a sequence header that are taken (with its matrices and the extension after it), and of a sequence
/// parameter set.
const SEQUENCE_BYTES: usize = 192;
const SET_BYTES: usize = 256;
/// How far into a PES packet's bytes its first start code is looked for, which tells how its stream is coded.
const CODING_BYTES: usize = 64;
/// The most changes of one stream that are kept: more is no recording, and it is looked at as before.
const MOST_CHANGES: usize = 4096;
/// How many bytes are held while packets are looked for, out of step: past it, nothing more is seen.
const MOST_HELD: usize = 4 << 20;
/// How many bytes of a file tell whether it is a transport or a program stream.
const FORM_BYTES: usize = 4096;

/// A stream of a file: a transport stream's PID, or a program stream's stream id (M6.1769: or the number of a substream of
/// its private stream 1, a DVD's Dolby Digital).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Of {
    Pid(u16),
    Ps(u8),
    Sub(u8),
}

/// How a stream's pictures are coded, as its first PES packets show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Coding {
    Mpeg2,
    H264,
}

/// Where the kind of a stream's pictures changes, and the kind; the first is the stream's first kind. Where: the time stamp
/// (PTS, 90 kHz, its 33 bits) of the PES packet the header is in, which is that of the first picture that starts in it,
/// at or before the header's own (`true`: the header's picture is the first key picture from there on); or, of a header in
/// a packet without one, that of the next packet that has one, which is of the header's picture or one after it in the
/// same GOP (`false`: the key picture at or before it).
pub(crate) type Changes = Vec<(i64, bool, Kind)>;

/// What was seen of each video stream of a file: `None` for one whose kind changed too often to keep.
pub(crate) type Seen = HashMap<Of, Option<Changes>>;

/// What is seen of one video stream.
#[derive(Default)]
struct Stream {
    coding: Option<Coding>,
    /// The time stamp of the PES packet being read.
    pts: Option<i64>,
    /// The last bytes of what came before: a start code may go on in the next packet.
    carry: Vec<u8>,
    /// A header being taken: its bytes, how many are taken, and the time stamp of the packet it began in.
    taking: Option<(Vec<u8>, usize, Option<i64>)>,
    /// A kind found in a packet without a time stamp: it is the next one's.
    pending: Option<Kind>,
    changes: Changes,
    /// Whether its kind changed too often.
    is_lost: bool,
}

impl Stream {
    /// A PES packet of the stream begins, of time stamp `pts`, with the elementary stream's bytes `bytes`. A transport
    /// stream's is H.264 when it starts with an access unit delimiter (which 13818-1 2.14.1 asks of each access unit); a
    /// program stream's (`!may_be_h264`) is MPEG video.
    fn begin(&mut self, pts: Option<i64>, bytes: &[u8], may_be_h264: bool) {
        self.pts = pts;
        if let Some(pts) = pts
            && let Some(kind) = self.pending.take()
        {
            self.change((pts, false), kind);
        }
        if self.coding.is_none() {
            self.coding = if may_be_h264 {
                coding_of(bytes)
            } else {
                Some(Coding::Mpeg2)
            };
        }
        self.take(bytes);
    }

    /// The next bytes of the elementary stream.
    fn take(&mut self, bytes: &[u8]) {
        let Some(coding) = self.coding else {
            return;
        };
        if self.is_lost {
            return;
        }
        // A header that began before goes on here.
        if let Some((taken, wanted, _)) = &mut self.taking {
            let more = wanted.saturating_sub(taken.len()).min(bytes.len());
            taken.extend_from_slice(bytes.get(..more).unwrap_or_default());
            if taken.len() >= *wanted {
                self.finish();
            }
        }
        // Start codes whose code is among the first three of these bytes, and whose prefix begins in the carry.
        let own = self.carry.len();
        let mut edge = [0_u8; 6];
        for (place, byte) in edge
            .iter_mut()
            .zip(self.carry.iter().chain(bytes.iter().take(3)))
        {
            *place = *byte;
        }
        for (code_at, &code) in bytes.iter().enumerate().take(3) {
            let at = own.saturating_add(code_at);
            if at >= 3 && edge.get(at.saturating_sub(3)..at) == Some(&[0, 0, 1][..]) {
                let rest = bytes.get(code_at.saturating_add(1)..).unwrap_or_default();
                self.code_at(coding, code, rest);
            }
        }
        let mut from = 3_usize;
        while let Some(code_at) = next_header(bytes, from, coding) {
            from = code_at.saturating_add(1);
            let code = bytes.get(code_at).copied().unwrap_or_default();
            self.code_at(coding, code, bytes.get(from..).unwrap_or_default());
        }
        // The last three bytes, with those before when there are fewer here.
        let keep = own.saturating_add(bytes.len()).saturating_sub(3).min(own);
        let _ = self.carry.drain(..keep);
        let last = bytes.len().saturating_sub(3);
        self.carry
            .extend_from_slice(bytes.get(last..).unwrap_or_default());
    }

    /// The start code of `code` begins here, `rest` the bytes after it: a header of the stream's kind is taken.
    fn code_at(&mut self, coding: Coding, code: u8, rest: &[u8]) {
        if self.taking.is_some() {
            return;
        }
        let wanted = match coding {
            Coding::Mpeg2 if code == 0xB3 => SEQUENCE_BYTES,
            // nal_unit_type 7 (forbidden_zero_bit 0).
            Coding::H264 if code & 0x9F == 0x07 => SET_BYTES,
            _ => return,
        };
        let mut taken = Vec::with_capacity(wanted);
        taken.extend_from_slice(&[0, 0, 1, code]);
        let more = wanted.saturating_sub(taken.len()).min(rest.len());
        taken.extend_from_slice(rest.get(..more).unwrap_or_default());
        let is_whole = taken.len() >= wanted;
        self.taking = Some((taken, wanted, self.pts));
        if is_whole {
            self.finish();
        }
    }

    /// The header taken is whole.
    fn finish(&mut self) {
        let Some((bytes, _, pts)) = self.taking.take() else {
            return;
        };
        let kind = match self.coding {
            Some(Coding::Mpeg2) => Mpeg2Kind::first_in(&bytes).map(Kind::Mpeg2),
            Some(Coding::H264) => {
                h264_sps::first_in_annex_b(&bytes).map(|sps| Kind::H264(Box::new(sps)))
            }
            None => None,
        };
        let Some(kind) = kind else {
            return;
        };
        match pts {
            Some(pts) => self.change((pts, true), kind),
            None => self.pending = Some(kind),
        }
    }

    /// The pictures are of `kind` from where `(pts, after)` says ([`Changes`]).
    fn change(&mut self, (pts, after): (i64, bool), kind: Kind) {
        if self
            .changes
            .last()
            .is_some_and(|(_, _, last)| last.goes_on_with(&kind))
        {
            return;
        }
        if self.changes.len() >= MOST_CHANGES {
            self.is_lost = true;
            self.changes = Vec::new();
            return;
        }
        self.changes.push((pts, after, kind));
    }
}

/// Where in `bytes`, at or after `from` (3 or more), the code of the next start code of a header that tells the kind of
/// pictures coded as `coding` is: a sequence header's (`00 00 01 B3`), or a sequence parameter set's (`00 00 01`, then
/// `forbidden_zero_bit` 0 and `nal_unit_type` 7). Eight bytes at a time: those that can be such a code are found as the
/// bytes that are 0 in the word made of them (the high bit of each of those is set in its test, and of a few others).
fn next_header(bytes: &[u8], from: usize, coding: Coding) -> Option<usize> {
    const ONES: u64 = 0x0101_0101_0101_0101;
    const HIGHS: u64 = 0x8080_8080_8080_8080;
    let (mask, code) = match coding {
        Coding::Mpeg2 => (0xFF_u8, 0xB3_u8),
        Coding::H264 => (0x9F, 0x07),
    };
    let (masks, codes) = (
        ONES.wrapping_mul(u64::from(mask)),
        ONES.wrapping_mul(u64::from(code)),
    );
    let is_at = |at: usize| {
        at >= 3
            && bytes.get(at).is_some_and(|byte| byte & mask == code)
            && bytes.get(at.wrapping_sub(3)..at) == Some(&[0, 0, 1][..])
    };
    let mut at = from;
    while let Some(word) = bytes.get(at..).and_then(<[u8]>::first_chunk::<8>) {
        let word = u64::from_le_bytes(*word) & masks ^ codes;
        let mut found = word.wrapping_sub(ONES) & !word & HIGHS;
        while found != 0 {
            let place = at.saturating_add(found.trailing_zeros() as usize / 8);
            if is_at(place) {
                return Some(place);
            }
            found &= found.wrapping_sub(1);
        }
        at = at.saturating_add(8);
    }
    (at..bytes.len()).find(|at| is_at(*at))
}

/// How the stream whose PES packet holds `bytes` is coded, as the first start code in them says; `None` when it does not.
fn coding_of(bytes: &[u8]) -> Option<Coding> {
    let head = bytes.get(..bytes.len().min(CODING_BYTES))?;
    let at = head.windows(3).position(|bytes| bytes == [0, 0, 1])?;
    match *bytes.get(at.checked_add(3)?)? {
        // A sequence header, a GOP, a picture, user data or an extension.
        0xB3 | 0xB8 | 0x00 | 0xB2 | 0xB5 => Some(Coding::Mpeg2),
        // An access unit delimiter (nal_ref_idc 0, nal_unit_type 9).
        0x09 => Some(Coding::H264),
        _ => None,
    }
}

/// A time stamp of five bytes (13818-1 2.4.3.7, 11172-1 2.4.4.2).
fn stamp(bytes: &[u8]) -> Option<i64> {
    let &[a, b, c, d, e] = bytes.first_chunk::<5>()?;
    Some(
        i64::from(a >> 1 & 7) << 30
            | i64::from(b) << 22
            | i64::from(c >> 1) << 15
            | i64::from(d) << 7
            | i64::from(e >> 1),
    )
}

/// When the first picture of the PES packet `pes` is shown, and the elementary stream's bytes in it: of the PES packets of
/// ISO/IEC 13818-1, and those of an MPEG-1 system stream (11172-1 2.4.3.3).
fn pes_parts(pes: &[u8]) -> (Option<i64>, &[u8]) {
    if pes.get(6).is_some_and(|byte| byte & 0xC0 == 0x80) {
        let pts = pes
            .get(7)
            .filter(|flags| *flags >> 6 & 0b10 != 0)
            .and_then(|_| stamp(pes.get(9..)?));
        let header = pes.get(8).map_or(usize::MAX, |length| usize::from(*length));
        return (
            pts,
            pes.get(9_usize.saturating_add(header)..)
                .unwrap_or_default(),
        );
    }
    // Up to 16 stuffing bytes, the buffer's size, and the time stamps.
    let mut at = 6_usize;
    while pes.get(at) == Some(&0xFF) && at < 22 {
        at = at.saturating_add(1);
    }
    if pes.get(at).is_some_and(|byte| byte & 0xC0 == 0x40) {
        at = at.saturating_add(2);
    }
    let (pts, stamps) = match pes.get(at) {
        Some(byte) if byte & 0xF0 == 0x20 => (stamp(pes.get(at..).unwrap_or_default()), 5),
        Some(byte) if byte & 0xF0 == 0x30 => (stamp(pes.get(at..).unwrap_or_default()), 10),
        Some(0x0F) => (None, 1),
        _ => (None, 0),
    };
    (
        pts,
        pes.get(at.saturating_add(stamps)..).unwrap_or_default(),
    )
}

/// What the file is made of, as far as it is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    Unknown,
    /// Transport packets so many bytes apart (188, or a Blu-ray's 192).
    Ts(usize),
    Ps,
    /// Neither: nothing is seen.
    Neither,
}

/// What is seen of a file read in turn.
struct Watch {
    length: u64,
    /// How much of the file was read in turn from its start.
    frontier: u64,
    /// Whether some of it was not.
    is_broken: bool,
    form: Form,
    /// The bytes read and not yet looked at, from their packet's or pack's start; and where the next one starts in them.
    held: Vec<u8>,
    at: usize,
    streams: Vec<(Of, Stream)>,
    /// Which of them each PID's (one more than its place; 0: none), and each program stream's video stream id's.
    pids: Vec<u16>,
    ids: [u16; 16],
    /// M6.1769: the streams of private stream 1, with their Dolby Digital ([`Walk`]); which of them each PID's, and each of a
    /// program stream's substreams 0x80 to 0x87.
    sounds: Vec<(Of, Walk)>,
    sound_pids: Vec<u16>,
    subs: [u16; 8],
}

impl Watch {
    fn new(length: u64) -> Self {
        Self {
            length,
            frontier: 0,
            is_broken: false,
            form: Form::Unknown,
            held: Vec::new(),
            at: 0,
            streams: Vec::new(),
            pids: Vec::new(),
            ids: [0; 16],
            sounds: Vec::new(),
            sound_pids: Vec::new(),
            subs: [0; 8],
        }
    }

    /// The bytes `bytes` from `offset` on were read.
    fn see(&mut self, offset: u64, bytes: &[u8]) {
        if self.is_broken {
            return;
        }
        let end = offset.saturating_add(bytes.len() as u64);
        if offset > self.frontier {
            // M6.1772: read ahead (craft-media's index store looks at a few places of a file first): passed over, and seen
            // when it is read in turn. (When the end is not reached in turn, nothing is seen.)
            return;
        }
        if end <= self.frontier {
            return;
        }
        let new = usize::try_from(self.frontier.saturating_sub(offset)).unwrap_or(usize::MAX);
        self.held
            .extend_from_slice(bytes.get(new..).unwrap_or_default());
        self.frontier = end;
        let is_end = end >= self.length;
        if self.form == Form::Unknown && (self.held.len() >= FORM_BYTES || is_end) {
            self.form = match crate::ts_streams::packet_layout(&self.held) {
                Some((first, size)) => {
                    self.at = first;
                    Form::Ts(size)
                }
                None if self.held.starts_with(&[0, 0, 1, 0xBA]) => Form::Ps,
                None => Form::Neither,
            };
        }
        match self.form {
            Form::Ts(size) => self.transport(size),
            Form::Ps => self.packs(),
            Form::Neither => self.lose(),
            Form::Unknown => {}
        }
        if self.held.len() > MOST_HELD {
            self.lose();
        }
    }

    /// Nothing more is seen.
    fn lose(&mut self) {
        self.is_broken = true;
        self.held = Vec::new();
        self.streams = Vec::new();
        self.pids = Vec::new();
        self.sounds = Vec::new();
        self.sound_pids = Vec::new();
    }

    /// The stream `of`, which the table's `slot` finds; added when it is not there yet.
    fn stream<'a>(
        streams: &'a mut Vec<(Of, Stream)>,
        slot: &mut u16,
        of: Of,
    ) -> Option<&'a mut Stream> {
        if *slot == 0 {
            streams.push((of, Stream::default()));
            *slot = u16::try_from(streams.len()).ok()?;
        }
        streams
            .get_mut(usize::from(*slot).checked_sub(1)?)
            .map(|(_, stream)| stream)
    }

    /// M6.1769: the stream of private stream 1 `of`, which the table's `slot` finds; added when it is not there yet.
    fn sound<'a>(sounds: &'a mut Vec<(Of, Walk)>, slot: &mut u16, of: Of) -> Option<&'a mut Walk> {
        if *slot == 0 {
            sounds.push((of, Walk::default()));
            *slot = u16::try_from(sounds.len()).ok()?;
        }
        sounds
            .get_mut(usize::from(*slot).checked_sub(1)?)
            .map(|(_, walk)| walk)
    }

    /// Looks at the transport packets held, `size` bytes apart.
    fn transport(&mut self, size: usize) {
        let mut at = self.at;
        while let Some(packet) = self.held.get(at..at.saturating_add(PACKET)) {
            if packet.first() != Some(&SYNC) {
                // Out of step: the next packet that two more follow in step.
                let found = (at.saturating_add(1)..self.held.len()).find(|from| {
                    (0..3).all(|on| {
                        let place = from.saturating_add(on * size);
                        self.held.get(place).is_none_or(|byte| *byte == SYNC)
                    })
                });
                let Some(found) = found else {
                    at = self.held.len();
                    break;
                };
                if found.saturating_add(2 * size) >= self.held.len() {
                    // (Told when more is read: looked for again from here.)
                    break;
                }
                at = found;
                continue;
            }
            self.packet_of(at);
            at = at.saturating_add(size);
        }
        let used = at.min(self.held.len());
        let _ = self.held.drain(..used);
        self.at = at.saturating_sub(used);
    }

    /// Looks at the packs held, and the packets in them.
    fn packs(&mut self) {
        let mut at = self.at;
        while let Some(head) = self.held.get(at..at.saturating_add(6)) {
            if head.get(..3) != Some(&[0, 0, 1][..]) {
                // Out of step: the next pack.
                let found = self
                    .held
                    .get(at.saturating_add(1)..)
                    .and_then(|rest| rest.windows(4).position(|bytes| bytes == [0, 0, 1, 0xBA]));
                match found {
                    Some(found) => at = at.saturating_add(1).saturating_add(found),
                    None => {
                        at = self.held.len().saturating_sub(3).max(at);
                        break;
                    }
                }
                continue;
            }
            let code = head.get(3).copied().unwrap_or_default();
            let length = match code {
                0xBA => {
                    let Some(&kind) = self.held.get(at.saturating_add(4)) else {
                        break;
                    };
                    if kind & 0xC0 == 0x40 {
                        let Some(&stuffing) = self.held.get(at.saturating_add(13)) else {
                            break;
                        };
                        14 + usize::from(stuffing & 7)
                    } else if kind & 0xF0 == 0x20 {
                        12
                    } else {
                        1
                    }
                }
                0xB9 => 4,
                0xBB..=0xFF => {
                    let length = head.get(4..6).unwrap_or_default();
                    let length = u16::from_be_bytes([
                        length.first().copied().unwrap_or_default(),
                        length.get(1).copied().unwrap_or_default(),
                    ]);
                    6 + usize::from(length)
                }
                // (No start code of an elementary stream comes between packs.)
                _ => 1,
            };
            let Some(packet) = self.held.get(at..at.saturating_add(length)) else {
                break;
            };
            if let Some(slot) = self.ids.get_mut(usize::from(code.wrapping_sub(0xE0)))
                && let Some(stream) = Self::stream(&mut self.streams, slot, Of::Ps(code))
            {
                let (pts, bytes) = pes_parts(packet);
                stream.begin(pts, bytes, false);
            } else if code == PRIVATE {
                // M6.1769: a substream of Dolby Digital, behind its number, how many frames start in it and where the first
                // one does (four bytes).
                let (pts, bytes) = pes_parts(packet);
                if let Some(&sub) = bytes.first()
                    && let Some(slot) = self.subs.get_mut(usize::from(sub.wrapping_sub(0x80)))
                    && let Some(walk) = Self::sound(&mut self.sounds, slot, Of::Sub(sub))
                {
                    walk.begin(pts, bytes.get(4..).unwrap_or_default());
                }
            }
            at = at.saturating_add(length);
        }
        let used = at.min(self.held.len());
        let _ = self.held.drain(..used);
        self.at = at.saturating_sub(used);
    }

    /// Looks at the transport packet at `at` of those held for the video streams' kinds.
    fn packet_of(&mut self, at: usize) {
        let Some(packet) = self.held.get(at..at.saturating_add(PACKET)) else {
            return;
        };
        let (Some(&flags), Some(&control)) = (packet.get(1), packet.get(3)) else {
            return;
        };
        // (One with an error, or scrambled, tells nothing.)
        if flags & 0x80 != 0 || control & 0xC0 != 0 {
            return;
        }
        let Some((pid, payload)) = crate::ts_streams::payload(packet) else {
            return;
        };
        if self.pids.is_empty() {
            self.pids = vec![0; 1 << 13];
            self.sound_pids = vec![0; 1 << 13];
        }
        // M6.1769: Dolby Digital in the PES packets of private stream 1.
        if let Some(sound) = self.sound_pids.get_mut(usize::from(pid)) {
            if flags & 0x40 != 0 {
                if let [0, 0, 1, PRIVATE, ..] = payload
                    && let Some(walk) = Self::sound(&mut self.sounds, sound, Of::Pid(pid))
                {
                    let (pts, bytes) = pes_parts(payload);
                    walk.begin(pts, bytes);
                    return;
                }
            } else if *sound != 0 {
                if let Some((_, walk)) = usize::from(*sound)
                    .checked_sub(1)
                    .and_then(|place| self.sounds.get_mut(place))
                {
                    walk.take(payload);
                }
                return;
            }
        }
        let Some(slot) = self.pids.get_mut(usize::from(pid)) else {
            return;
        };
        if flags & 0x40 != 0 {
            if let [0, 0, 1, id, ..] = payload
                && (0xE0..=0xEF).contains(id)
                && let Some(stream) = Self::stream(&mut self.streams, slot, Of::Pid(pid))
            {
                let (pts, bytes) = pes_parts(payload);
                stream.begin(pts, bytes, true);
            }
            return;
        }
        if let Some((_, stream)) = usize::from(*slot)
            .checked_sub(1)
            .and_then(|place| self.streams.get_mut(place))
        {
            stream.take(payload);
        }
    }

    /// What was seen, when all of the file was read in turn: of its video streams, and (M6.1769) of its Dolby Digital.
    fn seen(self) -> Option<(Seen, SoundSeen)> {
        let whole = !self.is_broken
            && self.frontier >= self.length
            && matches!(self.form, Form::Ts(_) | Form::Ps);
        whole.then(|| {
            let kinds = (self.streams.into_iter())
                .filter(|(_, stream)| stream.coding.is_some())
                .map(|(of, stream)| (of, (!stream.is_lost).then_some(stream.changes)))
                .collect();
            let sound = self.sounds.into_iter();
            (
                kinds,
                sound.map(|(of, walk)| (of, walk.changes())).collect(),
            )
        })
    }
}

/// How many reads may wait for the thread that looks at them; the reading waits past it.
const WAITING: usize = 4;

/// Where what is read is looked at.
enum Watcher {
    /// On a thread of its own, beside the reading (sent to it, and the buffers sent back).
    Apart {
        to: SyncSender<(u64, Vec<u8>)>,
        back: Mutex<Receiver<Vec<u8>>>,
        thread: JoinHandle<Watch>,
    },
    /// On the reading's, when no thread could be started.
    Here(Mutex<Watch>),
}

/// A file as its index reads it, which sees the kinds of its video streams' pictures on the way ([`Watched::seen`]), on a
/// thread of its own: the index is made in one thread, and is not kept waiting.
pub(crate) struct Watched<'a, S> {
    inner: &'a S,
    watcher: Watcher,
    /// M6.1772: how many bytes were read through it.
    read: AtomicU64,
}

impl<'a, S: ByteSource> Watched<'a, S> {
    pub(crate) fn new(inner: &'a S) -> Self {
        Self::apart(inner, true)
    }

    /// The file `inner`, looked at on a thread of its own when `apart`.
    fn apart(inner: &'a S, apart: bool) -> Self {
        let length = inner.len();
        if !apart {
            return Self {
                inner,
                watcher: Watcher::Here(Mutex::new(Watch::new(length))),
                read: AtomicU64::new(0),
            };
        }
        let (to, from) = sync_channel::<(u64, Vec<u8>)>(WAITING);
        let (give_back, back) = sync_channel::<Vec<u8>>(WAITING.saturating_add(2));
        let spawned = std::thread::Builder::new()
            .name("disccraft-kinds".into())
            .spawn(move || {
                let mut watch = Watch::new(length);
                for (offset, bytes) in from {
                    watch.see(offset, &bytes);
                    let _ = give_back.try_send(bytes);
                }
                watch
            });
        let watcher = match spawned {
            Ok(thread) => Watcher::Apart {
                to,
                back: Mutex::new(back),
                thread,
            },
            Err(_) => Watcher::Here(Mutex::new(Watch::new(length))),
        };
        Self {
            inner,
            watcher,
            read: AtomicU64::new(0),
        }
    }

    /// M6.1772: whether as many bytes were read through it as the file has (in turn or not): not when craft-media's index
    /// store kept its index from before, and looked at a few places of it alone.
    pub(crate) fn was_read(&self) -> bool {
        self.read.load(Ordering::Relaxed) >= self.inner.len()
    }

    /// M6.1772: reads all of the file through it, in turn, a mebibyte at a time.
    pub(crate) fn read_all(&self) -> io::Result<()> {
        const PIECE: u64 = 1 << 20;
        let length = self.inner.len();
        let mut buffer = Vec::new();
        let mut at = 0_u64;
        while at < length {
            let piece = length.saturating_sub(at).min(PIECE);
            buffer.resize(usize::try_from(piece).map_err(io::Error::other)?, 0);
            self.read_at(at, &mut buffer)?;
            at = at.saturating_add(piece);
        }
        Ok(())
    }

    /// Where the kinds of the pictures of each video stream change, when all of the file was read in turn (M6.1769: and
    /// where its Dolby Digital changes its form).
    pub(crate) fn seen(self) -> Option<(Seen, SoundSeen)> {
        let watch = match self.watcher {
            Watcher::Apart { to, thread, .. } => {
                drop(to);
                thread.join().ok()?
            }
            Watcher::Here(watch) => watch.into_inner().ok()?,
        };
        watch.seen()
    }
}

impl<S: ByteSource> ByteSource for Watched<'_, S> {
    fn len(&self) -> u64 {
        self.inner.len()
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        self.inner.read_at(offset, buf)?;
        let _ = self.read.fetch_add(buf.len() as u64, Ordering::Relaxed);
        match &self.watcher {
            Watcher::Apart { to, back, .. } => {
                let mut bytes = back
                    .lock()
                    .ok()
                    .and_then(|back| back.try_recv().ok())
                    .unwrap_or_default();
                bytes.clear();
                bytes.extend_from_slice(buf);
                // (When the thread is gone, nothing is seen: its end tells.)
                let _ = to.send((offset, bytes));
            }
            Watcher::Here(watch) => {
                if let Ok(mut watch) = watch.lock() {
                    watch.see(offset, buf);
                }
            }
        }
        Ok(())
    }

    fn content_version(&self) -> Option<Vec<u8>> {
        self.inner.content_version()
    }
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::indexing_slicing,
        clippy::cast_possible_truncation
    )]

    use super::*;

    /// A file in memory.
    struct Bytes(Vec<u8>);

    impl ByteSource for Bytes {
        fn len(&self) -> u64 {
            self.0.len() as u64
        }

        fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
            let from = usize::try_from(offset).unwrap_or(usize::MAX);
            let bytes = from
                .checked_add(buf.len())
                .and_then(|to| self.0.get(from..to))
                .ok_or_else(|| io::Error::from(io::ErrorKind::UnexpectedEof))?;
            buf.copy_from_slice(bytes);
            Ok(())
        }
    }

    /// What is seen of `bytes` read as an index reads a file: its start twice, then on in `chunk` bytes at a time. The same
    /// on a thread of its own as on the reading's.
    fn read_through(bytes: &[u8], chunk: usize) -> Option<Seen> {
        let [apart, here] = [true, false].map(|apart| read_in(bytes, chunk, apart));
        assert_eq!(told(apart.as_ref()), told(here.as_ref()));
        apart
    }

    /// What is seen, as words to compare.
    fn told(seen: Option<&Seen>) -> Option<Vec<String>> {
        let mut told: Vec<String> = seen?
            .iter()
            .map(|(of, changes)| {
                let changes = changes.as_ref().map(|changes| {
                    let kinds = changes
                        .iter()
                        .map(|(pts, after, kind)| (pts, after, kind_of(kind)));
                    kinds.collect::<Vec<_>>()
                });
                format!("{of:?} {changes:?}")
            })
            .collect();
        told.sort();
        Some(told)
    }

    /// A kind, as words.
    fn kind_of(kind: &Kind) -> String {
        match kind {
            Kind::Mpeg2(kind) => format!("{kind:?}"),
            Kind::H264(sps) => format!("{:?}", (sps.width, sps.height)),
        }
    }

    /// [`read_through`] on a thread of its own when `apart`.
    fn read_in(bytes: &[u8], chunk: usize, apart: bool) -> Option<Seen> {
        read_all_in(bytes, chunk, apart).map(|(kinds, _)| kinds)
    }

    /// [`read_in`], with what is seen of the Dolby Digital (M6.1769).
    fn read_all_in(bytes: &[u8], chunk: usize, apart: bool) -> Option<(Seen, SoundSeen)> {
        let file = Bytes(bytes.to_vec());
        let watched = Watched::apart(&file, apart);
        let mut buf = vec![0; 1000.min(bytes.len())];
        watched.read_at(0, &mut buf).unwrap();
        let mut buf = vec![0; 300.min(bytes.len())];
        watched.read_at(0, &mut buf).unwrap();
        let mut at = 0;
        while at < bytes.len() {
            let mut buf = vec![0; chunk.min(bytes.len() - at)];
            watched.read_at(at as u64, &mut buf).unwrap();
            at += buf.len();
        }
        watched.seen()
    }

    /// The time stamps and the kinds of the changes of `of` in what is seen.
    fn changes(seen: &Seen, of: Of) -> Vec<(i64, String)> {
        let changes = seen.get(&of).unwrap().as_ref().unwrap();
        changes
            .iter()
            .map(|(pts, _, own)| (*pts, kind_of(own)))
            .collect()
    }

    /// The five bytes of the time stamp `pts`, its marker `kind` (2: PTS alone).
    fn stamp_bytes(kind: u8, pts: i64) -> [u8; 5] {
        [
            kind << 4 | ((pts >> 29) as u8 & 0x0E) | 1,
            (pts >> 22) as u8,
            ((pts >> 14) as u8 & 0xFE) | 1,
            (pts >> 7) as u8,
            ((pts << 1) as u8 & 0xFE) | 1,
        ]
    }

    /// The MPEG-2 PES packet of video `es`, with the time stamp `pts`, and as long as it is when `sized`.
    fn pes(es: &[u8], pts: Option<i64>, sized: bool) -> Vec<u8> {
        let mut header = vec![0x80, 0, 0];
        if let Some(pts) = pts {
            header[1] = 0x80;
            header[2] = 5;
            header.extend(stamp_bytes(2, pts));
        }
        let length = if sized { header.len() + es.len() } else { 0 };
        let mut bytes = vec![0, 0, 1, 0xE0];
        bytes.extend((length as u16).to_be_bytes());
        bytes.extend(header);
        bytes.extend(es);
        bytes
    }

    /// The transport packets of `pes` on `pid`, `size` bytes each (a Blu-ray's four in front).
    fn packets(pid: u16, pes: &[u8], size: usize) -> Vec<u8> {
        let mut bytes = Vec::new();
        for (at, chunk) in pes.chunks(184).enumerate() {
            if size == 192 {
                bytes.extend([0; 4]);
            }
            let start = if at == 0 { 0x40 } else { 0 };
            bytes.extend([SYNC, start | (pid >> 8) as u8, pid as u8]);
            if chunk.len() == 184 {
                bytes.push(0x10);
            } else {
                // Stuffing in front of the last bytes.
                bytes.push(0x30);
                let field = 183 - chunk.len();
                bytes.push(field as u8);
                if field > 0 {
                    bytes.push(0);
                    bytes.extend(std::iter::repeat_n(0xFF, field - 1));
                }
            }
            bytes.extend(chunk);
        }
        bytes
    }

    /// A sequence header of 720 lines by `height` with the aspect and rate codes `codes`, and its extension.
    fn sequence(height: u16, codes: u8) -> Vec<u8> {
        let mut bytes = vec![
            0,
            0,
            1,
            0xB3,
            0x2D,
            (height >> 8) as u8,
            height as u8,
            codes,
        ];
        bytes.extend([0x10, 0, 0x20, 0]);
        bytes.extend([0, 0, 1, 0xB5, 0x14, 0x8A, 0x00, 0x01, 0x00, 0x00]);
        bytes
    }

    /// A picture's bytes of MPEG-2 video: user data of `filler` bytes, a sequence header when `header` says one, a GOP and
    /// the picture.
    fn picture(header: Option<(u16, u8)>, filler: usize) -> Vec<u8> {
        let mut bytes = vec![0, 0, 1, 0xB2];
        bytes.extend(std::iter::repeat_n(0x55, filler));
        if let Some((height, codes)) = header {
            bytes.extend(sequence(height, codes));
        }
        bytes.extend([
            0, 0, 1, 0xB8, 0, 8, 0, 0x40, 0, 0, 1, 0, 0, 0x0F, 0xFF, 0xF8,
        ]);
        bytes.extend([0, 0, 1, 1]);
        bytes.extend(std::iter::repeat_n(0x55, 300));
        bytes
    }

    /// 40 pictures of 4:3 PAL, the 11th and 12th 16:9, each in a PES packet of its own with a time stamp a frame after the one
    /// before, between packets of another stream with the bytes of a sequence header of 1080 lines in them.
    fn transport(size: usize) -> Vec<u8> {
        let mut bytes = Vec::new();
        for number in 0..40_usize {
            let codes = if (10..12).contains(&number) {
                0x33
            } else {
                0x23
            };
            // (The sequence header starts anywhere in a packet: at all of its places, over the pictures.)
            let es = picture(Some((576, codes)), number * 5 % 184);
            bytes.extend(packets(
                0x100,
                &pes(&es, Some(3600 * number as i64), false),
                size,
            ));
            let mut sound = vec![0, 0, 1, 0xC0, 0, 0, 0x80, 0, 0];
            sound.extend(sequence(1080, 0x33));
            bytes.extend(packets(0x101, &sound, size));
        }
        bytes
    }

    #[test]
    fn the_kinds_of_a_transport_stream_are_seen() {
        let a = format!("{:?}", Mpeg2Kind::first_in(&sequence(576, 0x23)).unwrap());
        let b = format!("{:?}", Mpeg2Kind::first_in(&sequence(576, 0x33)).unwrap());
        let wanted = vec![(0, a.clone()), (36_000, b), (43_200, a)];
        for size in [188, 192] {
            let bytes = transport(size);
            for chunk in [1, 7, 188, 777, 1 << 20] {
                let seen = read_through(&bytes, chunk).unwrap();
                assert_eq!(changes(&seen, Of::Pid(0x100)), wanted, "{size}, {chunk}");
                // (The other stream is no video.)
                assert_eq!(seen.len(), 1, "{size}, {chunk}");
            }
        }
    }

    /// M6.1772: the same, where the index store first looks at a few places of the file (each run with the media cache
    /// does), and the index reads all of it in turn after: what is read ahead is passed over. Before, nothing was seen
    /// then (`None`). Its end not read in turn after, nothing is.
    #[test]
    fn the_kinds_are_seen_past_a_look_ahead() {
        for size in [188, 192] {
            let bytes = transport(size);
            let wanted = told(read_through(&bytes, 777).as_ref());
            assert!(wanted.is_some(), "{size}");
            let file = Bytes(bytes.clone());
            let read = |watched: &Watched<'_, Bytes>, at: usize, length: usize| {
                let mut buf = vec![0; length.min(bytes.len() - at)];
                watched.read_at(at as u64, &mut buf).unwrap();
            };
            let ahead = [
                0,
                bytes.len() / 7,
                bytes.len() / 3,
                bytes.len() / 2,
                bytes.len() - 100,
            ];
            for apart in [true, false] {
                let watched = Watched::apart(&file, apart);
                for at in ahead {
                    read(&watched, at, 4096);
                }
                for at in (0..bytes.len()).step_by(777) {
                    read(&watched, at, 777);
                }
                let seen = watched.seen().map(|(kinds, _)| kinds);
                assert_eq!(told(seen.as_ref()), wanted, "{size}, {apart}");
                let watched = Watched::apart(&file, apart);
                for at in ahead {
                    read(&watched, at, 4096);
                }
                read(&watched, 0, bytes.len() / 2);
                assert!(watched.seen().is_none(), "{size}, {apart}");
            }
        }
    }

    /// Nothing is seen of a file that is not read whole in turn, nor of one that is neither stream; the time stamp of a
    /// header in a packet without one is the next packet's.
    #[test]
    fn what_is_not_read_in_turn_is_not_seen() {
        let bytes = transport(188);
        let file = Bytes(bytes.clone());
        // A part left out.
        let watched = Watched::new(&file);
        let mut buf = vec![0; 1000];
        watched.read_at(0, &mut buf).unwrap();
        watched.read_at(2000, &mut buf).unwrap();
        assert!(watched.seen().is_none());
        // Its end not read.
        let watched = Watched::new(&file);
        let mut buf = vec![0; bytes.len() - 10];
        watched.read_at(0, &mut buf).unwrap();
        assert!(watched.seen().is_none());
        // Of no stream.
        assert!(read_through(&[0x55; 5000], 777).is_none());
        assert!(read_through(&[], 777).is_none());
        // Without a time stamp.
        let mut bytes = Vec::new();
        for (number, (codes, pts)) in [(0x23, Some(0)), (0x33, None), (0x33, Some(7200))]
            .iter()
            .enumerate()
        {
            let es = picture(Some((576, *codes)), number);
            bytes.extend(packets(0x1E1, &pes(&es, *pts, false), 188));
        }
        let seen = read_through(&bytes, 500).unwrap();
        assert_eq!(
            changes(&seen, Of::Pid(0x1E1))
                .iter()
                .map(|(pts, _)| *pts)
                .collect::<Vec<_>>(),
            [0, 7200]
        );
    }

    /// A program stream's packs (a DVD's, and an MPEG-1 system stream's), whose packets hold parts of pictures.
    #[test]
    fn the_kinds_of_a_program_stream_are_seen() {
        for mpeg1 in [false, true] {
            let mut es = Vec::new();
            let mut starts = Vec::new();
            for number in 0..20_usize {
                starts.push(es.len());
                let codes = if number == 7 { 0x33 } else { 0x23 };
                es.extend(picture(Some((576, codes)), number * 3));
            }
            starts.push(es.len());
            // Packets of 200 bytes of it, each with the time stamp of a picture that starts in it.
            let mut bytes = Vec::new();
            for (at, part) in es.chunks(200).enumerate() {
                let from = at * 200;
                let first = starts
                    .iter()
                    .position(|start| (from..from + 200).contains(start));
                let pts = first.map(|number| 3600 * number as i64);
                let pack: &[u8] = if mpeg1 {
                    &[0, 0, 1, 0xBA, 0x21, 0, 1, 0, 1, 0x80, 0, 1]
                } else {
                    &[0, 0, 1, 0xBA, 0x44, 0, 4, 0, 4, 1, 1, 0x89, 0xC3, 0xF8]
                };
                bytes.extend(pack);
                if mpeg1 {
                    let mut header = vec![0xFF, 0x60, 0x00];
                    match pts {
                        Some(pts) => header.extend(stamp_bytes(2, pts)),
                        None => header.push(0x0F),
                    }
                    let length = header.len() + part.len();
                    bytes.extend([0, 0, 1, 0xE0]);
                    bytes.extend((length as u16).to_be_bytes());
                    bytes.extend(header);
                    bytes.extend(part);
                } else {
                    bytes.extend(pes(part, pts, true));
                }
                // Padding.
                bytes.extend([0, 0, 1, 0xBE, 0, 4, 0xFF, 0xFF, 0xFF, 0xFF]);
            }
            bytes.extend([0, 0, 1, 0xB9]);
            let seen = read_through(&bytes, 333).unwrap();
            let pts: Vec<i64> = changes(&seen, Of::Ps(0xE0))
                .iter()
                .map(|(pts, _)| *pts)
                .collect();
            assert_eq!(pts, [0, 7 * 3600, 8 * 3600], "{mpeg1}");
        }
    }

    /// M6.1769: a silent syncframe of Dolby Digital of `acmod` at 384 kbit/s, with the LFE channel when it is 5.1.
    fn syncframe(acmod: u8) -> Vec<u8> {
        disccraft_ac3enc::silent_frame(acmod, acmod == 7, 384).unwrap()
    }

    /// M6.1769: what is seen of the Dolby Digital of `of`: each change's time stamp, how many frames after it, and its acmod.
    fn sound_changes(seen: &SoundSeen, of: Of) -> Vec<(Option<(i64, u32)>, u8)> {
        let changes = seen.get(&of).unwrap().as_ref().unwrap();
        changes
            .iter()
            .map(|(time, _, form)| (*time, form.acmod))
            .collect()
    }

    /// M6.1769: where the Dolby Digital of a transport stream changes its form is seen in the reading of its index, beside
    /// the kinds of its pictures, in its PES packets of private stream 1 (their frames going on from one packet to the next):
    /// 2.0 channels, 5.1 from the 13th frame (the second in its packet), 2.0 again from the 25th (the first in its packet).
    /// Of a Blu-ray's packets of 192 bytes too; another stream's packets (MPEG audio) are not looked at.
    #[test]
    fn the_dolby_digital_of_a_transport_stream_is_seen() {
        for size in [188, 192] {
            let mut bytes = transport(size);
            for packet in 0..10_usize {
                let mut es = Vec::new();
                for frame in 0..3 {
                    let number = packet * 3 + frame;
                    es.extend(syncframe(if (13..24).contains(&number) { 7 } else { 2 }));
                }
                let mut pes = pes(&es, Some(9000 + 8640 * packet as i64), false);
                pes[3] = 0xBD;
                bytes.extend(packets(0x1100, &pes, size));
                let mut other = pes.clone();
                other[3] = 0xC0;
                bytes.extend(packets(0x1101, &other, size));
            }
            let (kinds, sound) = read_all_in(&bytes, 4000, true).unwrap();
            assert_eq!(kinds.len(), 1, "{size}");
            assert_eq!(sound.len(), 1, "{size}");
            assert_eq!(
                sound_changes(&sound, Of::Pid(0x1100)),
                [
                    (Some((9000, 0)), 2),
                    (Some((9000 + 8640 * 4, 1)), 7),
                    (Some((9000 + 8640 * 8, 0)), 2)
                ],
                "{size}"
            );
        }
    }

    /// M6.1769: where a few places of the file are read first, ahead of what is read in turn (as craft-media's index store
    /// does before the index reads it in turn), the Dolby Digital is still seen once all of it is read in turn after. It was
    /// not seen either: each run with the media cache read all of the sound again for it. (M6.1772: so are the kinds of the
    /// pictures, which were not told then.)
    #[test]
    fn the_dolby_digital_is_seen_past_a_look_ahead() {
        let mut bytes = transport(188);
        for packet in 0..10_usize {
            let es: Vec<u8> = (0..3)
                .flat_map(|frame| syncframe(if packet * 3 + frame >= 13 { 7 } else { 2 }))
                .collect();
            let mut pes = pes(&es, Some(9000 + 8640 * packet as i64), false);
            pes[3] = 0xBD;
            bytes.extend(packets(0x1100, &pes, 188));
        }
        let file = Bytes(bytes.clone());
        let read = |watched: &Watched<'_, Bytes>, at: usize, length: usize| {
            let mut buf = vec![0; length.min(bytes.len() - at)];
            watched.read_at(at as u64, &mut buf).unwrap();
        };
        for apart in [true, false] {
            let watched = Watched::apart(&file, apart);
            read(&watched, 0, 4000);
            for at in [bytes.len() / 3, bytes.len() / 2, bytes.len() - 100] {
                read(&watched, at, 100);
            }
            for at in (0..bytes.len()).step_by(4000) {
                read(&watched, at, 4000);
            }
            let (kinds, sound) = watched.seen().unwrap();
            // (M6.1772: and the kinds of the pictures, as without the look ahead.)
            let wanted = told(read_through(&bytes, 4000).as_ref());
            assert_eq!(told(Some(&kinds)), wanted, "{apart}");
            assert_eq!(
                sound_changes(&sound, Of::Pid(0x1100)),
                [(Some((9000, 0)), 2), (Some((9000 + 8640 * 4, 1)), 7)],
                "{apart}"
            );
            // (Its end not read in turn after: nothing.)
            let watched = Watched::apart(&file, apart);
            read(&watched, 0, 4000);
            read(&watched, bytes.len() - 100, 100);
            assert!(watched.seen().is_none(), "{apart}");
        }
    }

    /// M6.1769: the same of a DVD's program stream, whose Dolby Digital is substream 0x80 of private stream 1, each packet's
    /// frames behind its four bytes; a frame cut by the end of a packet goes on in the next.
    #[test]
    fn the_dolby_digital_of_a_program_stream_is_seen() {
        let mut es = Vec::new();
        for number in 0..20 {
            es.extend(syncframe(if number >= 7 { 6 } else { 2 }));
        }
        let frame = syncframe(2).len();
        let mut bytes = Vec::new();
        for (at, part) in es.chunks(2000).enumerate() {
            // The time stamp of the first frame that starts in the packet.
            let first = (at * 2000).div_ceil(frame);
            let pts = 3000 + 2880 * first as i64;
            bytes.extend([0, 0, 1, 0xBA, 0x44, 0, 4, 0, 4, 1, 1, 0x89, 0xC3, 0xF8]);
            let mut sub = vec![0x80, 2, 0, 1];
            sub.extend(part);
            let mut pes = pes(&sub, Some(pts), true);
            pes[3] = 0xBD;
            bytes.extend(pes);
        }
        bytes.extend([0, 0, 1, 0xB9]);
        let (_, sound) = read_all_in(&bytes, 333, false).unwrap();
        // (7 frames of 1,536 bytes are in the first five packets; the 8th starts in the sixth, 752 bytes after its start.)
        assert_eq!(
            sound_changes(&sound, Of::Sub(0x80)),
            [(Some((3000, 0)), 2), (Some((3000 + 2880 * 7, 0)), 6)]
        );
    }

    /// The parameter sets of 1080p 23.976 and of 720p 50 (from [`crate::h264_hrd`]'s tests).
    const FRAMES: [u8; 29] = [
        0x67, 0x64, 0x00, 0x29, 0xac, 0x2c, 0xa4, 0x01, 0xe0, 0x08, 0x9f, 0x97, 0x01, 0x6a, 0x02,
        0x02, 0x02, 0x80, 0x00, 0x01, 0xf4, 0x80, 0x00, 0x5d, 0xc0, 0x47, 0x8c, 0x18, 0x89,
    ];
    const FIFTY: [u8; 30] = [
        0x67, 0x64, 0x00, 0x29, 0xac, 0x2c, 0xa4, 0x01, 0x40, 0x16, 0xec, 0x05, 0xa8, 0x08, 0x08,
        0x0a, 0x00, 0x00, 0x03, 0x00, 0x02, 0x00, 0x00, 0x03, 0x00, 0xc9, 0x1e, 0x30, 0x62, 0x24,
    ];

    #[test]
    fn the_kinds_of_h264_are_seen() {
        let mut bytes = Vec::new();
        for number in 0..12_usize {
            let set: &[u8] = if (5..7).contains(&number) {
                &FIFTY
            } else {
                &FRAMES
            };
            let mut es = vec![0, 0, 0, 1, 9, 0xF0, 0, 0, 0, 1];
            es.extend(set);
            es.extend([0, 0, 0, 1, 0x68, 0xEE, 0x3C, 0x80, 0, 0, 1, 0x65]);
            es.extend(std::iter::repeat_n(0x55, 50 + number * 17));
            bytes.extend(packets(
                0x1011,
                &pes(&es, Some(1800 * number as i64), false),
                192,
            ));
        }
        let seen = read_through(&bytes, 4096).unwrap();
        let found = changes(&seen, Of::Pid(0x1011));
        assert_eq!(
            found,
            [
                (0, "(1920, 1088)".to_string()),
                (9000, "(1280, 720)".to_string()),
                (12_600, "(1920, 1088)".to_string())
            ]
        );
        // (Of MPEG-2 video, bytes that look like a parameter set's start are slices.)
        let mut es = picture(Some((576, 0x23)), 0);
        es.extend([0, 0, 1, 0x67, 0x64, 0x00]);
        let mut bytes = packets(0x100, &pes(&es, Some(0), false), 188);
        bytes.extend(packets(
            0x100,
            &pes(&picture(None, 3), Some(3600), false),
            188,
        ));
        let seen = read_through(&bytes, 4096).unwrap();
        assert_eq!(changes(&seen, Of::Pid(0x100)).len(), 1);
    }

    /// A stream whose kind changes more often than [`MOST_CHANGES`] is not told; any bytes, cut anywhere, do no harm.
    #[test]
    fn hostile_streams_do_no_harm() {
        let mut bytes = Vec::new();
        for number in 0..=MOST_CHANGES {
            let codes = if number % 2 == 0 { 0x23 } else { 0x33 };
            let es = picture(Some((576, codes)), 0);
            bytes.extend(packets(0x100, &pes(&es, Some(number as i64), false), 188));
        }
        let seen = read_through(&bytes, 1 << 16).unwrap();
        assert!(seen.get(&Of::Pid(0x100)).unwrap().is_none());
        // Cut anywhere, and changed bytes.
        let whole = transport(188);
        let mut state = 0x1234_5678_u32;
        for length in (0..whole.len()).step_by(97) {
            let _ = read_through(&whole[..length], 61);
        }
        for _ in 0..200 {
            let mut bytes = whole[..6000].to_vec();
            for _ in 0..20 {
                state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                let at = (state >> 8) as usize % bytes.len();
                bytes[at] = (state >> 24) as u8;
            }
            let _ = read_through(&bytes, 500);
        }
        // A program stream whose packets say they are long, or are not there.
        let mut bytes = vec![0, 0, 1, 0xBA, 0x44, 0, 4, 0, 4, 1, 1, 0x89, 0xC3, 0xF8];
        bytes.extend([0, 0, 1, 0xE0, 0xFF, 0xFF, 0x80, 0x80, 0xFF]);
        bytes.extend([0x55; 3000]);
        let _ = read_through(&bytes, 100);
        let random: Vec<u8> = (0..50_000_u32)
            .map(|n| (n.wrapping_mul(2_654_435_761) >> 13) as u8)
            .collect();
        let mut bytes = vec![0, 0, 1, 0xBA, 0x44, 0, 4, 0, 4, 1, 1, 0x89, 0xC3, 0xF8];
        bytes.extend(&random);
        let _ = read_through(&bytes, 1000);
        let mut bytes = transport(188)[..188 * 4].to_vec();
        bytes.extend(&random);
        let _ = read_through(&bytes, 1000);
    }
}
