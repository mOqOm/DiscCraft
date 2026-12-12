//! The reference pictures of H.264 video as its slices' headers name them (ITU-T H.264 8.2.1, 8.2.4 and 8.2.5): which
//! there are after each picture, the order each list of them starts in, and what a header says in a stream that has not
//! all of them, so that each index still means the picture it meant ([`crate::h264_start`], [`crate::h264_in_point`]).

use crate::h264_slice::{self, Header, Kind, ListChange, Marking, Pps};
use crate::h264_sps::Sps;

/// A short-term reference picture, as the stream counts it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Reference {
    pub(crate) frame_num: u32,
    /// Which fields of it are references: 1 the top one, 2 the bottom one.
    pub(crate) fields: u8,
    /// When it is shown ([`Order`]).
    pub(crate) order: i64,
    /// Its `frame_num` in the new stream; `None` when it is not in that one.
    pub(crate) own: Option<u32>,
}

/// Both fields of a frame.
const FRAME: u8 = 3;

pub(crate) fn fields_of(field: Option<bool>) -> u8 {
    match field {
        None => FRAME,
        Some(false) => 1,
        Some(true) => 2,
    }
}

/// One entry of a reference list (8.2.4.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Entry {
    /// The reference with this place in [`References::held`], and the fields of it that are meant.
    Held(usize, u8),
    /// One that is not in the new stream: no macroblock refers to it.
    Cut,
    /// It cannot be told which: that depends on how many were cut off.
    Unknown,
}

/// The reference pictures of a stream from its first I picture on (8.2.5).
#[derive(Debug, Clone)]
pub(crate) struct References {
    /// In decoding order.
    pub(crate) held: Vec<Reference>,
    /// Whether there may be others, from before the first I picture.
    pub(crate) others: bool,
    /// `MaxFrameNum`.
    pub(crate) frames: u32,
    /// `max_num_ref_frames`.
    pub(crate) most: usize,
}

impl References {
    /// Those of a stream with `sps` before its first picture: it may have had any number of them, which were cut off.
    pub(crate) fn cut_off(sps: &Sps) -> Option<Self> {
        Some(Self {
            held: Vec::new(),
            others: true,
            frames: 1_u32.checked_shl(u32::from(sps.slice.log2_max_frame_num))?,
            most: usize::from(sps.slice.references),
        })
    }

    /// The number (`PicNum`, 8.2.4.1) the picture of `header` knows the reference frame with `frame_num` by, or its
    /// field of the `same` parity as the picture's or of the other one.
    fn number(&self, frame_num: u32, header: &Header, same: bool) -> i64 {
        let own = i64::from(frame_num);
        let wrapped = if frame_num > header.frame_num {
            own - i64::from(self.frames)
        } else {
            own
        };
        if header.field.is_some() {
            wrapped * 2 + i64::from(same)
        } else {
            wrapped
        }
    }

    /// The picture's own number (`CurrPicNum`), and how many there are (`MaxPicNum`).
    fn current(&self, header: &Header) -> (i64, i64) {
        let own = i64::from(header.frame_num);
        if header.field.is_some() {
            (own * 2 + 1, i64::from(self.frames) * 2)
        } else {
            (own, i64::from(self.frames))
        }
    }

    /// The reference the picture of `header` knows by `number`: where it is in `held`, and the fields meant.
    fn find(&self, number: i64, header: &Header) -> Option<(usize, u8)> {
        let own = fields_of(header.field);
        let meant: &[(bool, u8)] = if header.field.is_some() {
            &[(true, own), (false, FRAME - own)]
        } else {
            &[(true, FRAME)]
        };
        self.held.iter().enumerate().find_map(|(index, held)| {
            meant
                .iter()
                .find(|(same, fields)| {
                    held.fields & fields == *fields
                        && self.number(held.frame_num, header, *same) == number
                })
                .map(|(_, fields)| (index, *fields))
        })
    }

    /// The reference a marking operation 1 of the picture of `header` takes away (8.2.5.4.1).
    fn named(&self, difference: u32, header: &Header) -> Option<(usize, u8)> {
        let (own, _) = self.current(header);
        self.find(own - i64::from(difference) - 1, header)
    }

    /// The marking of the picture of `header` without what it says of references that were cut off.
    pub(crate) fn marking(&self, header: &Header) -> Option<Marking> {
        let Marking::Operations(operations) = &header.marking else {
            return Some(header.marking.clone());
        };
        let mut kept = Vec::new();
        for &(kind, value) in operations {
            if kind != 1 || self.named(value, header).is_some() {
                kept.push((kind, value));
            } else if !self.others {
                return None;
            }
        }
        Some(Marking::Operations(kept))
    }

    /// The marking of a reference picture (`header` as the new stream has it) after which that has those references that
    /// it has in `after`; these are the ones before it. `None` when a frame would take one field of another.
    pub(crate) fn marking_to(&self, after: &Self, header: &Header) -> Option<Marking> {
        let (current, _) = self.current(header);
        let mut gone = Vec::new();
        for held in &self.held {
            let Some(own) = held.own else {
                continue;
            };
            let left = after
                .held
                .iter()
                .find(|left| left.frame_num == held.frame_num)
                .map_or(0, |left| left.fields);
            let fields = held.fields & !left;
            // Whether each field that goes has the parity of the picture's (a frame goes whole).
            let parities: &[bool] = match (header.field, fields) {
                (_, 0) => &[],
                (None, FRAME) => &[true],
                (None, _) => return None,
                (Some(_), FRAME) => &[true, false],
                (Some(_), one) if one == fields_of(header.field) => &[true],
                (Some(_), _) => &[false],
            };
            for same in parities {
                let back = current - self.number(own, header, *same) - 1;
                gone.push((1, u32::try_from(back).ok()?));
            }
        }
        // Without any to take away: the new stream has room for one more, as it has none that the stream has not.
        Some(if gone.is_empty() {
            Marking::Sliding
        } else {
            Marking::Operations(gone)
        })
    }

    /// The places in `held` of the references a list of the picture of `header`, shown at `at`, starts with, in order,
    /// and what comes after them without end when some were cut off. `own`: as the new stream has them.
    fn in_order(
        &self,
        header: &Header,
        at: i64,
        second: bool,
        own: bool,
    ) -> (Vec<usize>, Option<Entry>) {
        let others = self.others && !own;
        let sorted = |by: &dyn Fn(&Reference) -> Option<i64>| {
            let mut found: Vec<(i64, usize)> = self
                .held
                .iter()
                .enumerate()
                .filter(|(_, held)| !own || held.own.is_some())
                // (A field whose frame's other one is missing is no reference of a frame.)
                .filter(|(_, held)| header.field.is_some() || held.fields == FRAME)
                .filter_map(|(index, held)| Some((by(held)?, index)))
                .collect();
            found.sort_unstable();
            found
                .into_iter()
                .map(|(_, index)| index)
                .collect::<Vec<_>>()
        };
        if header.kind != Kind::B {
            // The newest first: those that were cut off are older than any that is held.
            let newest = sorted(&|held| Some(-self.number(held.frame_num, header, true)));
            return (newest, others.then_some(Entry::Cut));
        }
        // (The first field of the picture's own frame is among those before it.)
        let is_before =
            |held: &Reference| held.order < at || (header.field.is_some() && held.order == at);
        let before = sorted(&|held| is_before(held).then_some(-held.order));
        let after = sorted(&|held| (!is_before(held)).then_some(held.order));
        // Those that were cut off are shown before any that is held.
        let rest = if second && !after.is_empty() {
            Entry::Cut
        } else {
            Entry::Unknown
        };
        let both = match (second, others) {
            (true, _) => [after, before].concat(),
            (false, true) => before,
            (false, false) => [before, after].concat(),
        };
        (both, others.then_some(rest))
    }

    /// The first `active` entries a list of the picture starts with (8.2.4.2), as [`Self::in_order`].
    fn initial(
        &self,
        header: &Header,
        at: i64,
        second: bool,
        own: bool,
        active: usize,
    ) -> Vec<Entry> {
        let whole = |second: bool| {
            let (places, rest) = self.in_order(header, at, second, own);
            let of = |fields: u8| {
                let mut list: Vec<Entry> = places
                    .iter()
                    .filter(|place| {
                        self.held
                            .get(**place)
                            .is_some_and(|held| held.fields & fields == fields)
                    })
                    .map(|place| Entry::Held(*place, fields))
                    .collect();
                if let Some(rest) = rest {
                    list.resize(list.len().saturating_add(active).saturating_add(2), rest);
                }
                list
            };
            let same = fields_of(header.field);
            if same == FRAME {
                return of(FRAME);
            }
            // 8.2.4.2.5: by turns a field of the picture's parity and one of the other, then what is left of either.
            let (first, then) = (of(same), of(FRAME - same));
            let turns = first.len().min(then.len());
            let mut list: Vec<Entry> = first
                .iter()
                .zip(&then)
                .flat_map(|(first, then)| [*first, *then])
                .collect();
            list.extend(first.iter().skip(turns));
            list.extend(then.iter().skip(turns));
            list
        };
        let mut list = whole(second);
        if second && list.len() > 1 && list == whole(false) {
            list.swap(0, 1);
        }
        list.truncate(active);
        list
    }

    /// The `active` entries of a list of the picture of `header`, shown at `at` (8.2.4.3). `None` when they cannot be
    /// told, or the header names a reference that is not there.
    fn entries(&self, header: &Header, at: i64, second: bool, active: usize) -> Option<Vec<Entry>> {
        let mut list = self.initial(header, at, second, false, active);
        list.resize(active, Entry::Cut);
        let (own, numbers) = self.current(header);
        let mut named = own;
        let changes = header.lists.get(usize::from(second))?.iter().flatten();
        for (index, &(kind, value)) in changes.enumerate().take(active) {
            let difference = i64::from(value) + 1;
            named = if kind == 0 {
                named - difference
            } else {
                named + difference
            }
            .rem_euclid(numbers);
            let number = if named > own { named - numbers } else { named };
            let entry = match self.find(number, header) {
                Some((place, fields)) => Entry::Held(place, fields),
                None if self.others => Entry::Cut,
                None => return None,
            };
            list.insert(index, entry);
            let after = index + 1;
            let again = list.iter().skip(after).position(|other| *other == entry);
            match (entry, again) {
                (Entry::Held(..), Some(again)) => {
                    let _ = list.remove(after + again);
                }
                (Entry::Cut, Some(again)) => {
                    // Which of those it was cannot be told: one that is held may move up.
                    let moves = list
                        .iter()
                        .skip(after + again)
                        .any(|other| matches!(other, Entry::Held(..)));
                    if moves {
                        for other in list.iter_mut().skip(after + again) {
                            *other = Entry::Unknown;
                        }
                    }
                }
                _ => {}
            }
            list.truncate(active);
        }
        (!list.contains(&Entry::Unknown)).then_some(list)
    }

    /// Whether the new stream has all the references, and counts them as `shift` less than the stream does: what a
    /// header says of them (how far back each is) stays true.
    pub(crate) fn only_shifted(&self, shift: u32) -> bool {
        !self.others
            && self.held.iter().all(|held| {
                held.own.is_some_and(|own| {
                    (i64::from(held.frame_num) - i64::from(own) - i64::from(shift))
                        .rem_euclid(i64::from(self.frames.max(1)))
                        == 0
                })
            })
    }

    /// What the picture of `header`, shown at `at`, says of its lists in the new stream (where its header is `new`), so
    /// that each index means the reference it meant; in place of one that is not in that stream stands another. `None`
    /// when it cannot be told what they mean.
    pub(crate) fn lists(
        &self,
        header: &Header,
        at: i64,
        pps: &Pps,
        new: &Header,
    ) -> Option<[ListChange; 2]> {
        let mut lists = [None, None];
        let counts = h264_slice::active(header, pps);
        for ((second, list), count) in [false, true].into_iter().zip(&mut lists).zip(counts) {
            let count = usize::try_from(count).ok()?;
            if count > 0 {
                *list = self.list(header, at, second, count, new)?;
            }
        }
        Some(lists)
    }

    fn list(
        &self,
        header: &Header,
        at: i64,
        second: bool,
        count: usize,
        new: &Header,
    ) -> Option<ListChange> {
        let there = |entry: &Entry| {
            matches!(entry, Entry::Held(place, _)
                if self.held.get(*place).is_some_and(|held| held.own.is_some()))
        };
        let wanted = self.entries(header, at, second, count)?;
        let initial = self.initial(header, at, second, true, count);
        let same = |(wanted, initial): (&Entry, &Entry)| !there(wanted) || wanted == initial;
        if initial.len() == wanted.len() && wanted.iter().zip(&initial).all(same) {
            return Some(None);
        }
        let mut stands_in = *wanted
            .iter()
            .find(|entry| there(entry))
            .or_else(|| initial.first())?;
        let (own, numbers) = self.current(new);
        let mut before = own;
        let mut changes = Vec::with_capacity(count);
        for entry in &wanted {
            if there(entry) {
                stands_in = *entry;
            }
            let Entry::Held(place, fields) = stands_in else {
                return None;
            };
            let frame_num = self.held.get(place)?.own?;
            let number = self
                .number(frame_num, new, fields == fields_of(new.field))
                .rem_euclid(numbers);
            // (The same one again is as far back as there are numbers.)
            let back = match (before - number).rem_euclid(numbers) {
                0 => numbers,
                back => back,
            };
            let change = if back == numbers || back * 2 <= numbers {
                (0, back)
            } else {
                (1, numbers - back)
            };
            changes.push((change.0, u32::try_from(change.1 - 1).ok()?));
            before = number;
        }
        Some(Some(changes))
    }

    /// Takes in the picture of `header`, shown at `order`, once it is decoded (8.2.5); `own` is its `frame_num` in the
    /// new stream, when it is in that.
    pub(crate) fn decoded(&mut self, header: &Header, order: i64, own: Option<u32>) {
        if header.idr {
            self.held.clear();
            self.others = false;
        }
        if header.ref_idc == 0 {
            return;
        }
        let fields = fields_of(header.field);
        let second = header.field.is_some()
            && self.held.last().is_some_and(|held| {
                held.frame_num == header.frame_num && held.fields == FRAME - fields
            });
        if let Marking::Operations(operations) = &header.marking {
            for &(kind, value) in operations {
                if kind == 1
                    && let Some((index, fields)) = self.named(value, header)
                    && let Some(held) = self.held.get_mut(index)
                {
                    held.fields &= !fields;
                }
            }
            self.held.retain(|held| held.fields != 0);
        }
        if second && let Some(first) = self.held.last_mut() {
            first.fields = FRAME;
            first.order = first.order.min(order);
            return;
        }
        if self.held.len() >= self.most {
            // The oldest one goes (8.2.5.3).
            let oldest = (0..self.held.len()).min_by_key(|index| {
                self.held
                    .get(*index)
                    .map_or(i64::MAX, |held| self.number(held.frame_num, header, false))
            });
            if let Some(oldest) = oldest {
                let _ = self.held.remove(oldest);
            }
        }
        self.held.push(Reference {
            frame_num: header.frame_num,
            fields,
            order,
            own,
        });
        // With as many as there can be, none is from before.
        if self.held.len() >= self.most {
            self.others = false;
        }
    }
}

/// When pictures are shown (`PicOrderCnt`, 8.2.1), counted from what the first one says.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Order {
    /// `MaxPicOrderCntLsb`; 0 for a stream whose pictures are shown as they are decoded (picture order count type 2).
    pub(crate) size: i64,
    /// `prevPicOrderCntMsb` and `prevPicOrderCntLsb`.
    before: (i64, i64),
}

impl Order {
    pub(crate) fn new(sps: &Sps) -> Self {
        let size = match sps.slice.poc_type {
            0 => 1_i64
                .checked_shl(u32::from(sps.slice.log2_max_poc_lsb))
                .unwrap_or(0),
            _ => 0,
        };
        Self {
            size,
            before: (0, 0),
        }
    }

    /// Takes the picture of `header` for the first one.
    pub(crate) fn start_at(&mut self, header: &Header) {
        self.before = (0, i64::from(header.order_lsb));
    }

    /// The picture's: of a frame the first of its fields'.
    pub(crate) fn of(&mut self, header: &Header) -> i64 {
        if self.size == 0 {
            self.before.0 += 1;
            return self.before.0;
        }
        if header.idr {
            self.before = (0, 0);
        }
        let lsb = i64::from(header.order_lsb);
        let (high, low) = self.before;
        let high = if lsb < low && low - lsb >= self.size / 2 {
            high + self.size
        } else if lsb > low && lsb - low > self.size / 2 {
            high - self.size
        } else {
            high
        };
        if header.ref_idc != 0 {
            self.before = (high, lsb);
        }
        high + lsb + i64::from(header.order_bottom.min(0))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]
pub(crate) mod tests {
    use super::*;
    use crate::h264_slice::made;

    /// A reference: the number of the unit it is in, and its fields.
    type Named = Option<(u32, u8)>;

    /// What a picture's header says: the references of each list (without one that is not known), and the ones there are
    /// after it.
    #[derive(Debug)]
    pub(crate) struct Meant {
        lists: [Option<Vec<Named>>; 2],
        left: Vec<Named>,
    }

    impl Meant {
        /// Asserts that this is what `wanted`, the same picture's in another stream, says of the units that are `there`
        /// in this one.
        pub(crate) fn is_that_of(&self, wanted: &Self, there: &dyn Fn(u32) -> bool, name: &str) {
            let known = |named: &Named| named.filter(|(own, _)| there(*own));
            for (found, wanted) in self.lists.iter().zip(&wanted.lists) {
                let wanted = wanted.as_ref().unwrap_or_else(|| panic!("{name}: unknown"));
                let found = found.as_ref().unwrap_or_else(|| panic!("{name}: lost"));
                assert_eq!(found.len(), wanted.len(), "{name}");
                for (found, wanted) in found.iter().zip(wanted) {
                    if let Some(wanted) = known(wanted) {
                        assert_eq!(*found, Some(wanted), "{name}");
                    }
                }
            }
            let left = |of: &Self| of.left.iter().filter_map(known).collect::<Vec<_>>();
            assert_eq!(left(self), left(wanted), "{name}");
        }
    }

    impl References {
        /// What the picture of `header`, shown at `at`, of unit `own` says; takes it in.
        pub(crate) fn meant(
            &mut self,
            header: &Header,
            at: i64,
            pps: &Pps,
            own: Option<u32>,
        ) -> Meant {
            let counts = h264_slice::active(header, pps);
            let lists = [false, true].map(|second| {
                let count = usize::try_from(counts[usize::from(second)]).unwrap();
                let entries = self.entries(header, at, second, count)?;
                Some(
                    entries
                        .iter()
                        .map(|entry| match entry {
                            Entry::Held(place, fields) => {
                                Some((self.held[*place].own.unwrap_or(u32::MAX), *fields))
                            }
                            _ => None,
                        })
                        .collect(),
                )
            });
            self.decoded(header, at, own);
            let left = self.held.iter();
            Meant {
                lists,
                left: left.map(|held| Some((held.own?, held.fields))).collect(),
            }
        }
    }

    /// References decoded in order: the `frame_num` of each, its fields and when it is shown. Each is named by its
    /// `frame_num`.
    fn held(references: &[(u32, u8, i64)]) -> References {
        References {
            held: references
                .iter()
                .map(|&(frame_num, fields, order)| Reference {
                    frame_num,
                    fields,
                    order,
                    own: Some(frame_num),
                })
                .collect(),
            others: false,
            frames: 16,
            most: 4,
        }
    }

    fn list(references: &References, header: &Header, at: i64, second: bool) -> Vec<(u32, u8)> {
        references
            .entries(header, at, second, 8)
            .unwrap()
            .iter()
            .filter_map(|entry| match entry {
                Entry::Held(place, fields) => Some((references.held[*place].frame_num, *fields)),
                _ => None,
            })
            .collect()
    }

    fn header(kind: Kind, frame_num: u32, field: Option<bool>) -> Header {
        Header {
            frame_num,
            field,
            ..made::header(kind, 2)
        }
    }

    /// The order each list starts in, worked out by hand from 8.2.4.2.1 (P frames), 8.2.4.2.3 (B frames), 8.2.4.2.2 and
    /// 8.2.4.2.4 (fields, with 8.2.4.2.5).
    #[test]
    fn the_lists_start_in_the_order_of_the_standard() {
        // Decoded 14, 15, 0, 1 (the count starts again after 15): shown at 0, 12, 6, 24.
        let frames = held(&[(14, 3, 0), (15, 3, 12), (0, 3, 6), (1, 3, 24)]);
        let p = header(Kind::P, 2, None);
        assert_eq!(
            list(&frames, &p, 36, false),
            [(1, 3), (0, 3), (15, 3), (14, 3)]
        );
        let b = header(Kind::B, 2, None);
        assert_eq!(
            list(&frames, &b, 18, false),
            [(15, 3), (0, 3), (14, 3), (1, 3)]
        );
        assert_eq!(
            list(&frames, &b, 18, true),
            [(1, 3), (15, 3), (0, 3), (14, 3)]
        );
        // All before it: the first two of the second list change places.
        assert_eq!(
            list(&frames, &b, 30, false),
            [(1, 3), (15, 3), (0, 3), (14, 3)]
        );
        assert_eq!(
            list(&frames, &b, 30, true),
            [(15, 3), (1, 3), (0, 3), (14, 3)]
        );

        // Fields by turns, the picture's own parity first; of frame 0 only the top one is left.
        let fields = held(&[(15, 3, 0), (0, 1, 12), (1, 3, 24)]);
        let top = header(Kind::P, 2, Some(false));
        assert_eq!(
            list(&fields, &top, 36, false),
            [(1, 1), (1, 2), (0, 1), (15, 2), (15, 1)]
        );
        let bottom = header(Kind::P, 2, Some(true));
        assert_eq!(
            list(&fields, &bottom, 37, false),
            [(1, 2), (1, 1), (15, 2), (0, 1), (15, 1)]
        );
        let b = header(Kind::B, 2, Some(false));
        assert_eq!(
            list(&fields, &b, 18, false),
            [(0, 1), (15, 2), (15, 1), (1, 2), (1, 1)]
        );
        assert_eq!(
            list(&fields, &b, 18, true),
            [(1, 1), (1, 2), (0, 1), (15, 2), (15, 1)]
        );
        // The second field of a frame: the newest one of its own parity comes before its frame's first field.
        let second = held(&[(1, 3, 12), (2, 1, 24)]);
        let p = header(Kind::P, 2, Some(true));
        assert_eq!(list(&second, &p, 25, false), [(1, 2), (2, 1), (1, 1)]);
    }

    /// Changes of a list as a header names them (8.2.4.3.1), and a frame in it twice.
    #[test]
    fn a_header_changes_its_lists() {
        let frames = held(&[(14, 3, 0), (15, 3, 12), (0, 3, 24), (1, 3, 36)]);
        let mut p = header(Kind::P, 2, None);
        // Two back from its own number (2 - 2 = 0), then three more (-3: frame 13 + 16 ... 15 is 3 back of 2).
        p.lists[0] = Some(vec![(0, 1), (0, 0)]);
        assert_eq!(
            list(&frames, &p, 48, false)[..4],
            [(0, 3), (15, 3), (1, 3), (14, 3)]
        );
        // The newest twice (a list can weigh one picture in two ways), the second time a whole turn back.
        p.lists[0] = Some(vec![(0, 0), (0, 15)]);
        assert_eq!(list(&frames, &p, 48, false)[..3], [(1, 3), (1, 3), (0, 3)]);
        // One that is not there.
        p.lists[0] = Some(vec![(0, 7)]);
        assert_eq!(frames.entries(&p, 48, false, 4), None);
    }

    /// In a stream without some of the references every index left means what it did, also where the count of the frames
    /// is another.
    #[test]
    fn lists_are_named_whole_where_a_reference_is_missing() {
        let pps = Pps::parse(&made::pps(true, 30)).unwrap();
        let mut references = held(&[(13, 3, 0), (14, 3, 24), (15, 3, 12), (0, 3, 36)]);
        for (held, own) in references
            .held
            .iter_mut()
            .zip([None, Some(0), None, Some(1)])
        {
            held.own = own;
        }
        let mut own = header(Kind::B, 1, None);
        own.active = Some([4, 2]);
        let new = Header {
            frame_num: 2,
            ..own.clone()
        };
        // Shown at 30: 14 (24), 15 (12), 13 (0), 0 (36); and 0 (36), 14 (24).
        let lists = references.lists(&own, 30, &pps, &new).unwrap();
        // The first one is two back, then again, again, and then one on; the second list is as it starts.
        assert_eq!(lists, [Some(vec![(0, 1), (0, 15), (0, 15), (1, 0)]), None]);
        // Nothing to name when all that is missing comes last.
        own.active = Some([1, 2]);
        assert_eq!(references.lists(&own, 30, &pps, &new), Some([None, None]));
        assert!(!references.only_shifted(14));
        references.held.retain(|held| held.own.is_some());
        assert!(!references.only_shifted(14));
        references.held[1].own = Some(2);
        assert!(references.only_shifted(14));
    }

    #[test]
    fn what_goes_is_named_only_when_it_is_there() {
        let before = {
            let mut before = held(&[(13, 3, 0), (14, 3, 24), (15, 3, 12)]);
            for (held, own) in before.held.iter_mut().zip([None, Some(0), Some(1)]) {
                held.own = own;
            }
            before
        };
        let mut after = before.clone();
        after.held.retain(|held| held.frame_num == 15);
        let frame = header(Kind::P, 2, None);
        assert_eq!(
            before.marking_to(&after, &frame),
            Some(Marking::Operations(vec![(1, 1)]))
        );
        let field = header(Kind::P, 2, Some(true));
        assert_eq!(
            before.marking_to(&after, &field),
            Some(Marking::Operations(vec![(1, 3), (1, 4)]))
        );
        after.held = before.held[1..].to_vec();
        assert_eq!(before.marking_to(&after, &frame), Some(Marking::Sliding));
        // One field of a frame cannot be named by a frame.
        after.held[0].fields = 1;
        assert_eq!(before.marking_to(&after, &frame), None);
        assert_eq!(
            before.marking_to(&after, &field),
            Some(Marking::Operations(vec![(1, 3)]))
        );
    }
}
