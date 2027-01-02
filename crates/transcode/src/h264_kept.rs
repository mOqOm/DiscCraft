//! M6.1349: the frames a decoder keeps of an H.264 stream that goes on a disc as it is, with the times its pictures are
//! decoded and shown there (ITU-T H.264 C.2.4: a picture is kept while others refer to it, 8.2.5, or until it is shown),
//! against what the stream says a decoder needs (`max_dec_frame_buffering`) and no more than its level allows
//! (`MaxDpbFrames`, A.3.1). An encoder that refers to B pictures and to four frames at 1080 lines (NVIDIA's, in its
//! exports of a camera's clip) keeps one more than that while a B picture waits to be shown: such a stream is converted
//! rather than given DiscCraft's HRD parameters ([`crate::h264_hrd::Hrd::told`]), as the disc's check would find it keeps
//! too many.

use crate::h264_hrd::{SPS, nals, pictures, room};
use crate::h264_refs::References;
use crate::h264_slice::{Header, Marking, Pps, Slice};
use crate::h264_sps::{self, Sps};

/// How far apart (90 kHz) two times may be and still be one: an index's times of a frame are rounded.
const SAME: i64 = 2;

/// PPS NAL units' type (table 7-1).
const PPS: u8 = 8;
/// M6.1778: and an IDR picture's slices'.
const IDR: u8 = 5;

/// A picture a decoder keeps.
#[derive(Debug, Clone, Copy)]
struct Held {
    /// Which access unit it is, in decoding order (M6.1361: not its `frame_num`, which a picture from before an IDR
    /// picture, or from before the numbers wrapped, may have too).
    unit: i64,
    /// Others may refer to it.
    reference: bool,
    /// When it is shown (90 kHz).
    shown: i64,
}

/// The decoded picture buffer of a stream, picture by picture in decoding order.
#[derive(Debug, Clone)]
pub struct Kept {
    sps: Sps,
    sets: Vec<Pps>,
    references: References,
    held: Vec<Held>,
    /// The access units decoded so far.
    units: i64,
    /// The most frames it may keep.
    room: usize,
    /// M6.1778: it goes on where the sequence parameter set changes ([`Self::through_changes`]).
    follows: bool,
}

impl Kept {
    /// The buffer of a stream whose sequence parameter set is `set` (a NAL unit, [`crate::h264_hrd::parameter_set`]).
    /// `None` when its level is not one a disc has.
    #[must_use]
    pub fn new(set: &[u8]) -> Option<Self> {
        let sps = h264_sps::parse(set.get(1..)?)?;
        let room = usize::try_from(room(set)?).ok()?;
        Self::with(sps, room)
    }

    /// M6.1778: [`Self::new`] of a recording whose sequence parameter set may change on the way, at an IDR picture
    /// (7.4.1.2.1): the buffer goes on there with as many frames as the new one has room for. Those decoded before that
    /// wait to be shown are kept until they are (C.2.2: at an IDR picture all are no longer referred to, and they are
    /// taken out without being shown only where `no_output_of_prior_pics_flag` is 1 or taken to be, which is not read:
    /// they are counted, as many as may be kept).
    #[must_use]
    pub fn through_changes(set: &[u8]) -> Option<Self> {
        Some(Self {
            follows: true,
            ..Self::new(set)?
        })
    }

    /// M6.1361: the buffer of a stream whose first access unit (Annex B) is `unit`, by the sequence parameter set in it.
    #[must_use]
    pub fn of_first(unit: &[u8]) -> Option<Self> {
        let found = nals(unit, true);
        let nal = found.iter().find(|nal| nal.kind == SPS)?;
        Self::new(unit.get(nal.start..nal.end)?)
    }

    fn with(sps: Sps, room: usize) -> Option<Self> {
        Some(Self {
            references: References::cut_off(&sps)?,
            sps,
            sets: Vec::new(),
            held: Vec::new(),
            units: 0,
            room,
            follows: false,
        })
    }

    /// The most frames it may keep: what the stream says a decoder needs, no more than its level allows (M6.1778: what the
    /// last sequence parameter set says, [`Self::through_changes`]).
    #[must_use]
    pub fn room(&self) -> usize {
        self.room
    }

    /// M6.1361: the most frames it refers to (`max_num_ref_frames`).
    #[must_use]
    pub fn references(&self) -> u8 {
        self.sps.slice.references
    }

    /// Decodes the access unit `unit` (Annex B, its parameter sets with it) at `decoded`, to be shown at `shown` (90 kHz).
    /// `None` when the buffer then has more frames than there is room for, or what the unit does with them cannot be
    /// told ([`Self::held`]).
    pub fn decode(&mut self, unit: &[u8], times: (i64, i64)) -> Option<()> {
        (self.held(unit, times)? <= self.room).then_some(())
    }

    /// M6.1361: [`Self::decode`], and how many frames the buffer has then (more than [`Self::room`] too). `None` when what
    /// the unit does with them cannot be told: its slices' headers cannot be read (long-term references among them), it
    /// has another sequence parameter set (M6.1778: but at an IDR picture of [`Self::through_changes`]'s), it ends all
    /// references (`memory_management_control_operation` 5), or it is more than a frame's two fields.
    pub fn held(&mut self, unit: &[u8], times: (i64, i64)) -> Option<usize> {
        let taken = self.take(unit)?;
        Some(self.held_taken(&taken, times))
    }

    /// M6.1367: what [`Self::held`] reads of the access unit `unit` (Annex B, its parameter sets with it), in decoding order:
    /// taken while the unit is read for something else ([`Self::held_taken`] counts it later), so that a file is read once.
    /// `None` as for [`Self::held`].
    pub fn take(&mut self, unit: &[u8]) -> Option<Taken> {
        let found = nals(unit, self.sps.frame_mbs_only);
        let idr = found.iter().any(|nal| nal.kind == IDR);
        for nal in &found {
            let bytes = unit.get(nal.start..nal.end)?;
            match nal.kind {
                SPS => {
                    let sps = h264_sps::parse(bytes.get(1..)?)?;
                    if sps != self.sps {
                        if !self.follows || !idr {
                            return None;
                        }
                        // M6.1778: (the IDR picture's slices are read by the new one.)
                        self.room = usize::try_from(room(bytes)?).ok()?;
                        self.references = References::cut_off(&sps)?;
                        self.sps = sps;
                    }
                }
                PPS => {
                    let pps = Pps::parse(bytes)?;
                    self.sets.retain(|known| known.id != pps.id);
                    self.sets.push(pps);
                }
                _ => {}
            }
        }
        let pictures = pictures(unit, &found);
        if pictures.is_empty() || pictures.len() > 2 {
            return None;
        }
        let mut headers = Vec::with_capacity(pictures.len());
        for picture in pictures {
            let slice = picture.iter().find(|nal| matches!(nal.kind, 1 | 5))?;
            let header =
                Slice::parse(unit.get(slice.start..slice.end)?, &self.sps, &self.sets)?.header;
            if let Marking::Operations(operations) = &header.marking
                && operations.iter().any(|(operation, _)| *operation == 5)
            {
                return None;
            }
            // (What the slices refer to is not looked at: only what they keep.)
            headers.push(Header {
                lists: [None, None],
                ..header
            });
        }
        Some(Taken(headers.into_boxed_slice()))
    }

    /// M6.1367: [`Self::held`] of an access unit taken before ([`Self::take`]), decoded at `decoded` and shown at `shown`
    /// (90 kHz): how many frames the buffer has then.
    pub fn held_taken(&mut self, taken: &Taken, (decoded, shown): (i64, i64)) -> usize {
        let headers = &taken.0;
        let reference = headers.iter().any(|header| header.ref_idc != 0);
        let unit = self.units;
        self.units = self.units.saturating_add(1);
        // The references are told apart by the unit they came in (their `order` here).
        for header in headers {
            self.references.decoded(header, unit, None);
        }
        // Those no other picture may refer to any more, and those shown by now, go (C.2.4).
        let referred = &self.references.held;
        for held in &mut self.held {
            held.reference &= referred.iter().any(|known| known.order == held.unit);
        }
        // (A damaged file's times may be any.)
        let after = decoded.saturating_add(SAME);
        self.held
            .retain(|held| held.reference || held.shown > after);
        if reference || shown > after {
            self.held.push(Held {
                unit,
                reference,
                shown,
            });
        }
        self.held.len()
    }

    /// M6.1367: the access unit `first` took ([`Self::take`]) with the one after it, when that holds the other field of its
    /// frame (a file whose samples are a field each); `None` when they are more than two pictures.
    #[must_use]
    pub fn joined(first: Taken, second: &Taken) -> Option<Taken> {
        let mut headers = first.0.into_vec();
        headers.extend(second.0.iter().cloned());
        (headers.len() <= 2).then(|| Taken(headers.into_boxed_slice()))
    }
}

/// M6.1367: what [`Kept`] takes of an access unit ([`Kept::take`]): the headers of its pictures' first slices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Taken(Box<[Header]>);

/// M6.1361: the most frames a decoder may keep of a stream that refers to `references` frames at the most
/// (`max_num_ref_frames`), whose pictures are decoded and shown at `times` (90 kHz, in decoding order), told without
/// reading the pictures: those it refers to, and all of those decoded but not shown yet (a picture no other refers to is
/// kept only while it waits to be shown, C.2.4). When it is no more than a stream's room, it keeps no more than that
/// ([`Kept::held`] counts no more); else its pictures tell. `None` when the pictures are not decoded one after another
/// (a time before the one before it).
#[must_use]
pub fn most_held(references: u8, times: impl IntoIterator<Item = (i64, i64)>) -> Option<usize> {
    use std::cmp::Reverse;
    use std::collections::BinaryHeap;
    let mut waiting = BinaryHeap::new();
    let (mut most, mut last) = (0, i64::MIN);
    for (decoded, shown) in times {
        if decoded < last {
            return None;
        }
        last = decoded;
        waiting.push(Reverse(shown));
        // (Decoded in order: one shown by now is not kept for a later one.)
        while waiting
            .peek()
            .is_some_and(|Reverse(shown)| *shown <= decoded + SAME)
        {
            let _ = waiting.pop();
        }
        most = most.max(waiting.len());
    }
    Some(most + usize::from(references.max(1)))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;
    use crate::h264_slice::{Header, Kind, made};
    use crate::h264_sps::tests::SPS_1080I;

    /// An access unit of the picture parameter set `pps` and one slice with `header`.
    fn unit(header: &Header, sps: &Sps, pps: &[u8]) -> Vec<u8> {
        let set = Pps::parse(pps).unwrap();
        let slice = made::slice(header, &[0xAB, 0xCD], sps, &set);
        [&[0, 0, 0, 1][..], pps, &[0, 0, 0, 1], &slice].concat()
    }

    /// Pictures in decoding order: their kind, which is shown when (in frames), whether others refer to it, its
    /// `frame_num`; decoded `delay` frames before the first is shown, a frame apart, `references` of them referred to at the
    /// most; an I picture whose `frame_num` is 0 is an IDR picture. How many were decoded before the buffer had no room for
    /// one of them.
    fn kept(pictures: &[(Kind, i64, bool, u32)], delay: i64, references: u8, room: usize) -> usize {
        let mut sps = h264_sps::parse(&SPS_1080I).unwrap();
        sps.slice.references = references;
        let mut kept = Kept::with(sps, room).unwrap();
        let pps = made::pps(false, 26);
        let frame = 3_750;
        for (at, &(kind, shown, reference, frame_num)) in pictures.iter().enumerate() {
            let mut header = made::header(kind, if reference { 3 } else { 0 });
            header.frame_num = frame_num;
            if kind == Kind::I && frame_num == 0 {
                header.idr = true;
                header.marking = Marking::Idr;
            }
            let decoded = (at as i64 - delay) * frame;
            if kept
                .decode(&unit(&header, &sps, &pps), (decoded, shown * frame))
                .is_none()
            {
                return at;
            }
        }
        pictures.len()
    }

    /// M6.1778: a buffer that goes on through changes ([`Kept::through_changes`]) takes another sequence parameter set at an
    /// IDR picture, with its room, and counts on those decoded before it that wait to be shown; at another picture what it
    /// keeps cannot be told, nor at an IDR picture by one that does not go on through them (as before).
    #[test]
    fn another_parameter_set_is_taken_at_an_idr_picture() {
        // (The processor's 1080i, which says its clock: level_idc 4.1, and 4.0 in the other one.)
        let own = crate::h264_hrd::tests::FIELDS.to_vec();
        let sps = h264_sps::parse(&own[1..]).unwrap();
        let mut other = own.clone();
        other[3] = 40;
        let pps = made::pps(false, 26);
        let frame = 3_750;
        let picture = |kind, reference: bool, frame_num| {
            let mut header = made::header(kind, if reference { 3 } else { 0 });
            header.frame_num = frame_num;
            if kind == Kind::I {
                header.idr = true;
                header.marking = Marking::Idr;
            }
            unit(&header, &sps, &pps)
        };
        let with = |set: &[u8], unit: Vec<u8>| [&[0, 0, 0, 1][..], set, &unit].concat();
        let idr = |set: &[u8]| with(set, picture(Kind::I, true, 0));
        let mut kept = Kept::through_changes(&own).unwrap();
        let room = kept.room();
        // An IDR picture shown two frames later, a P picture shown after the B picture decoded after it (the P picture
        // with the same set again, which is no change).
        assert_eq!(kept.held(&idr(&own), (0, 2 * frame)), Some(1));
        let p = picture(Kind::P, true, 1);
        assert_eq!(
            kept.held(&with(&own, p.clone()), (frame, 4 * frame)),
            Some(2)
        );
        let b = picture(Kind::B, false, 2);
        assert_eq!(kept.held(&b, (2 * frame, 3 * frame)), Some(3));
        // The other one at an IDR picture: the P picture is still to be shown.
        assert_eq!(kept.held(&idr(&other), (3 * frame, 5 * frame)), Some(2));
        assert_eq!(kept.room(), room);
        // And back, at a P picture.
        assert_eq!(kept.held(&with(&own, p), (4 * frame, 6 * frame)), None);
        let mut first = Kept::new(&own).unwrap();
        assert_eq!(first.held(&idr(&own), (0, frame)), Some(1));
        assert_eq!(first.held(&idr(&other), (frame, 2 * frame)), None);
    }

    /// M6.1363: times at the ends of what they are counted in (a damaged file's) end no program.
    #[test]
    fn pictures_with_times_of_any_size_are_taken() {
        let mut sps = h264_sps::parse(&SPS_1080I).unwrap();
        sps.slice.references = 2;
        let mut kept = Kept::with(sps, 4).unwrap();
        let mut header = made::header(Kind::I, 3);
        header.idr = true;
        header.marking = Marking::Idr;
        let unit = unit(&header, &sps, &made::pps(false, 26));
        for times in [(i64::MAX, i64::MAX), (i64::MIN, i64::MAX), (0, i64::MIN)] {
            assert_eq!(kept.decode(&unit, times), Some(()));
        }
    }

    /// NVIDIA's encoder's B pictures, the middle one of three referred to, and four frames referred to: a decoder keeps the
    /// four and the last B picture while it waits to be shown, five, one more than 1080 lines at level 4.1 have room for.
    #[test]
    fn a_b_picture_waiting_beside_four_references_needs_a_fifth_frame() {
        use Kind::{B, I, P};
        let card = [
            (I, 0, true, 0),
            (P, 4, true, 1),
            (B, 2, true, 2),
            (B, 1, false, 3),
            (B, 3, false, 3),
            (P, 8, true, 3),
            (B, 6, true, 4),
            (B, 5, false, 5),
            (B, 7, false, 5),
            (P, 12, true, 5),
            (B, 10, true, 6),
            (B, 9, false, 7),
            (B, 11, false, 7),
        ];
        // The B picture shown at 7 waits a frame beside the four.
        assert_eq!(kept(&card, 2, 4, 4), 8);
        assert_eq!(kept(&card, 2, 4, 5), card.len());
        // Three referred to: room for all.
        assert_eq!(kept(&card, 2, 3, 4), card.len());
        // Decoded a frame earlier than they have to be, the I picture waits beside the others that are referred to.
        assert_eq!(kept(&card, 3, 4, 4), 5);
    }

    /// M6.1361: what the times alone tell of the frames kept: those referred to and all of those waiting to be shown, no fewer
    /// than the pictures do. NVIDIA's encoder's B pictures, decoded two frames before they are shown, have two waiting:
    /// with four referred to, six may be kept (five are); pictures shown as they are decoded have none waiting, and those
    /// referred to are all that may be kept. Times out of order tell nothing.
    #[test]
    fn the_frames_that_may_be_kept_are_told_from_the_times() {
        let frame = 3_750;
        let shown = [0, 4, 2, 1, 3, 8, 6, 5, 7, 12, 10, 9, 11];
        let times = |delay: i64| {
            (shown.iter().enumerate())
                .map(move |(at, shown)| ((at as i64 - delay) * frame, shown * frame))
        };
        assert_eq!(most_held(4, times(2)), Some(6));
        assert_eq!(most_held(3, times(2)), Some(5));
        // A frame sooner, a third waits.
        assert_eq!(most_held(4, times(3)), Some(7));
        let in_turn = (0..10).map(|at| (at * frame, at * frame));
        assert_eq!(most_held(4, in_turn.clone()), Some(4));
        // (None referred to is one: a decoder has the picture it decodes.)
        assert_eq!(most_held(0, in_turn), Some(1));
        assert_eq!(most_held(4, [(0, 0), (frame, frame), (0, 2 * frame)]), None);
    }

    /// M6.1361: an IDR picture ends the references before it, though one of them has its `frame_num` (0) too. (Before, that
    /// one was kept beside the new ones, and x264's streams of four references were said to need a fifth frame.)
    #[test]
    fn an_idr_picture_ends_the_references_before_it() {
        use Kind::{I, P};
        let two = [
            (I, 0, true, 0),
            (P, 1, true, 1),
            (I, 2, true, 0),
            (P, 3, true, 1),
            (P, 4, true, 2),
            (P, 5, true, 3),
        ];
        assert_eq!(kept(&two, 0, 2, 2), two.len());
    }

    /// A stream of I, P and two B pictures no other refers to, one picture referred to: decoded as late as they can be, a
    /// decoder keeps that one only (the B pictures are shown as they are decoded); a frame earlier, the one before it too
    /// while it waits to be shown.
    #[test]
    fn pictures_shown_as_they_are_decoded_are_not_kept() {
        use Kind::{B, I, P};
        let plain = [
            (I, 0, true, 0),
            (P, 3, true, 1),
            (B, 1, false, 2),
            (B, 2, false, 2),
            (P, 6, true, 2),
            (B, 4, false, 3),
            (B, 5, false, 3),
        ];
        assert_eq!(kept(&plain, 1, 1, 1), plain.len());
        assert_eq!(kept(&plain, 2, 1, 1), 1);
        assert_eq!(kept(&plain, 2, 1, 2), plain.len());
    }
}
