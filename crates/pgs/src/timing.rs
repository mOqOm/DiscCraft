//! M6.884: when a player decodes the display sets of a presentation graphics stream (a Blu-ray's subtitles). It starts
//! with a set some time before it is shown: the graphics plane (or the windows of it) is cleared, the set's objects are
//! decoded one after another, and drawn into their windows. The stream says when each of it begins (its decoding time
//! stamps), and a player that keeps to them shows a subtitle late whose decoding starts when it is to be shown already.
//!
//! The rules are those of the decoder model in the patents on these streams (US 7,620,297 B2: `DECODEDURATION`,
//! `PLANEINITIALIZATIONTIME` and the time stamps of each segment).

use std::collections::{BTreeMap, BTreeSet};

use crate::TimedSegment;
use crate::segment::{ACQUISITION_POINT, ODS_TYPE, PCS_TYPE, PDS_TYPE, PaletteEntry, WDS_TYPE};

/// The bytes (pixels) of objects decoded a second: 128 Mbit/s.
const DECODE_RATE: u64 = 16_000_000;
/// The bytes of the graphics plane cleared or drawn a second: 256 Mbit/s.
const DRAW_RATE: u64 = 32_000_000;

/// The composition state bits of a set that starts an epoch.
const EPOCH_START: u8 = 0x80;
/// The flag of a set that changes the palette alone.
const PALETTE_UPDATE: u8 = 0x80;
/// M6.943: how long before it is shown such a set is decoded: nothing is cleared, decoded or drawn for it, but the player
/// has to have its palette by the picture from which it is used (a picture's time at 59.94 a second).
const PALETTE_LEAD: u64 = 1502;
/// The flag of an object's first fragment.
const FIRST: u8 = 0x80;
/// The flag of a composition object with a cropping rectangle (8 bytes more).
const CROPPED: u8 = 0x80;

/// The 90 kHz ticks it takes to handle `bytes` at `rate` bytes a second.
fn ticks(bytes: u64, rate: u64) -> u64 {
    bytes.saturating_mul(90_000).div_ceil(rate)
}

/// Two big-endian bytes of `body` at `at`.
fn number(body: &[u8], at: usize) -> Option<u64> {
    let bytes = body.get(at..)?.first_chunk::<2>()?;
    Some(u64::from(u16::from_be_bytes(*bytes)))
}

/// What a display set has its player do.
#[derive(Debug, Default)]
struct Set {
    /// Its segments: from here to the next set's.
    from: usize,
    /// When it is shown.
    shown: u64,
    /// Whether it says itself when its decoding starts.
    timed: bool,
    /// Whether it is left out: what it takes off the screen stays there until the next one is shown.
    gone: bool,
    epoch: bool,
    /// Whether it changes the palette alone.
    palette: bool,
    /// The pixels of the whole frame.
    frame: u64,
    /// The object and the window of each composition object.
    objects: Vec<(u64, u8)>,
    /// The windows and their pixels.
    windows: Vec<(u8, u64)>,
    /// The objects it brings, with their pixels, in the order they are decoded.
    brought: Vec<(u64, u64)>,
    /// When its decoding starts, and when the last of its objects is decoded.
    start: u64,
    ready: u64,
}

impl Set {
    /// The set whose composition segment is `body`.
    fn of(body: &[u8]) -> Option<Self> {
        let mut objects = Vec::new();
        let mut at = 11_usize;
        for _ in 0..*body.get(10)? {
            let object = body.get(at..at.checked_add(8)?)?;
            objects.push((number(object, 0)?, *object.get(2)?));
            let cropped = object.get(3)? & CROPPED != 0;
            at = at.checked_add(if cropped { 16 } else { 8 })?;
        }
        Some(Self {
            epoch: body.get(7)? & EPOCH_START != 0,
            palette: body.get(8)? & PALETTE_UPDATE != 0,
            frame: number(body, 0)?.saturating_mul(number(body, 2)?),
            objects,
            ..Self::default()
        })
    }

    /// Adds another of its segments.
    fn add(&mut self, kind: u8, body: &[u8]) {
        if kind == WDS_TYPE {
            let (windows, _) = body.get(1..).unwrap_or_default().as_chunks::<9>();
            self.windows.extend(windows.iter().filter_map(|window| {
                let pixels = number(window, 5)?.saturating_mul(number(window, 7)?);
                Some((*window.first()?, pixels))
            }));
        } else if kind == ODS_TYPE
            && body.get(3).is_some_and(|flags| flags & FIRST != 0)
            && let (Some(id), Some(width), Some(height)) =
                (number(body, 0), number(body, 7), number(body, 9))
        {
            self.brought.push((id, width.saturating_mul(height)));
        }
    }

    /// The time the drawing of window `id` takes.
    fn draw(&self, id: u8) -> u64 {
        let window = self.windows.iter().find(|(window, _)| *window == id);
        ticks(window.map_or(0, |(_, pixels)| *pixels), DRAW_RATE)
    }

    /// The time the drawing of all of its windows takes.
    fn draw_all(&self) -> u64 {
        ticks(
            self.windows.iter().map(|(_, pixels)| *pixels).sum(),
            DRAW_RATE,
        )
    }

    /// How long after the start of its decoding the objects it brings are decoded.
    fn decoded(&self) -> Vec<(u64, u64)> {
        let mut at = 0_u64;
        self.brought
            .iter()
            .map(|(id, pixels)| {
                at = at.saturating_add(ticks(*pixels, DECODE_RATE));
                (*id, at)
            })
            .collect()
    }

    /// How long before it is shown its decoding starts.
    fn lead(&self) -> u64 {
        if self.palette && !self.epoch {
            return PALETTE_LEAD;
        }
        let decoded = self.decoded();
        let ready = |object: u64| {
            let found = decoded.iter().find(|(id, _)| *id == object);
            found.map_or(0, |(_, at)| *at)
        };
        let mut lead = if self.epoch {
            ticks(self.frame, DRAW_RATE)
        } else {
            self.draw_all()
        };
        match *self.objects.as_slice() {
            [(one, window), (other, same)] if window == same => {
                lead = lead.max(ready(one)).max(ready(other));
                lead = lead.saturating_add(self.draw(window));
            }
            ref objects => {
                for (object, window) in objects {
                    lead = lead.max(ready(*object));
                    lead = lead.saturating_add(self.draw(*window));
                }
            }
        }
        lead
    }
}

/// `segments` (in their order) with the decoding and presentation times a player decodes them by. What is shown keeps its
/// time, and a display set that says when its decoding starts (a disc's own) is left as it is; one that says it starts when
/// it is shown gets the time it takes. Nothing is decoded before `earliest`, the start of the video.
///
/// A set that starts an epoch clears the whole plane when its decoding starts, so the one before it has to be off the
/// screen by then: a subtitle that ends less than that (about a tenth of a second on 1920 x 1080) before the next one
/// starts ends a little sooner. One that the next one follows at once stays until then, and so does (M6.1088) one that ends
/// so little before it that it would be off the screen for longer too soon than it is shown too long: a gap of a few
/// milliseconds between two subtitles (a cut of the timeline leaves such) had the first end two pictures before its time.
#[must_use]
pub fn time_display_sets(mut segments: Vec<TimedSegment>, earliest: u64) -> Vec<TimedSegment> {
    let Some(mut sets) = sets_of(&segments) else {
        return segments;
    };
    // The sets that take a subtitle off the screen too late for the next one; those that are not needed go.
    let mut gone = false;
    for at in 2..sets.len() {
        if let Some([shown, clear, next]) = sets.get_mut(at - 2..=at)
            && next.epoch
            && !next.timed
            && !clear.timed
            && clear.objects.is_empty()
            && !shown.objects.is_empty()
        {
            let start = next.shown.saturating_sub(next.lead());
            let soonest = shown.shown.saturating_add(clear.lead());
            let (sooner, longer) = (
                clear.shown.saturating_sub(start),
                next.shown.saturating_sub(clear.shown),
            );
            if longer < sooner {
                clear.gone = true;
                gone = true;
            } else if sooner > 0 && start >= soonest {
                clear.shown = start;
            }
        }
    }
    if gone {
        segments = without_the_gone(&mut sets, segments);
    }
    // When the set before was shown, and when all of it was decoded.
    let mut before = (earliest, earliest);
    for set in &mut sets {
        if !set.timed {
            let free = if set.epoch { before.0 } else { before.1 };
            let start = set.shown.saturating_sub(set.lead());
            set.start = start.max(free).max(earliest).min(set.shown);
            let decoding = set.decoded().last().map_or(0, |(_, at)| *at);
            set.ready = set.start.saturating_add(decoding).min(set.shown);
        }
        before = (set.shown, set.ready);
    }
    let mut ends = sets.iter().skip(1).map(|set| set.from).collect::<Vec<_>>();
    ends.push(segments.len());
    for (set, end) in sets.iter().zip(ends) {
        if !set.timed
            && let Some(own) = segments.get_mut(set.from..end)
        {
            set.time(own);
        }
    }
    segments
}

impl Set {
    /// Gives its segments `own` their times.
    fn time(&self, own: &mut [TimedSegment]) {
        let decoded = self.decoded();
        // The object being decoded: when it starts and when it is done.
        let mut object = (self.start, self.start);
        let mut objects = decoded
            .iter()
            .map(|(_, at)| self.start.saturating_add(*at).min(self.shown));
        for segment in own {
            let kind = segment.data.first().copied().unwrap_or(0);
            (segment.dts, segment.pts) = match kind {
                PCS_TYPE => (self.start, self.shown),
                WDS_TYPE => {
                    let drawn = self.shown.saturating_sub(self.draw_all());
                    (self.start, drawn.max(self.start))
                }
                ODS_TYPE => {
                    if segment.data.get(6).is_some_and(|flags| flags & FIRST != 0)
                        && let Some(done) = objects.next()
                    {
                        object = (object.1, done);
                    }
                    object
                }
                _ if kind == crate::segment::END_TYPE => (self.ready, self.ready),
                _ => (self.start, self.start),
            };
        }
    }
}

/// `segments` without those of the sets of `sets` that are [`Set::gone`], which go from it too.
fn without_the_gone(sets: &mut Vec<Set>, segments: Vec<TimedSegment>) -> Vec<TimedSegment> {
    let mut ends: Vec<usize> = sets.iter().skip(1).map(|set| set.from).collect();
    ends.push(segments.len());
    let mut kept = Vec::with_capacity(segments.len());
    let mut segments = segments.into_iter();
    for (set, end) in sets.iter_mut().zip(ends) {
        let own = segments.by_ref().take(end.saturating_sub(set.from));
        set.from = kept.len();
        if set.gone {
            own.for_each(drop);
        } else {
            kept.extend(own);
        }
    }
    sets.retain(|set| !set.gone);
    kept
}

/// M6.1555: how long (90 kHz, half a second) a subtitle has to stay up for [`repeat_on_screen`] to send it again.
const WORTH_REPEATING: u64 = 45_000;

/// M6.1555: the display sets that show again what is on the screen at each of `starts` (90 kHz: the pictures a player is
/// sent to, a chapter's), each with where in `segments` it goes (before that one). A player that starts there has not had
/// the set that showed it: a subtitle over a chapter was not there for one that went to the chapter.
///
/// Each is an acquisition point: the composition on the screen with its number, its windows, its palettes as they are
/// then, and its objects (and those that a set after it uses without bringing them), so a player that has them shows
/// what it did. It is shown at the start, or, when the sets around it leave no time to decode it (a subtitle that fades),
/// after the next of them that does. There is none where the subtitle comes with a set that starts anew no more than
/// `with` before the start (that set follows the picture itself), or is gone or replaced within half a second.
///
/// `segments` are as [`time_display_sets`] left them; none of them is changed.
#[must_use]
pub fn repeat_on_screen(
    segments: &[TimedSegment],
    starts: &[u64],
    with: u64,
) -> Vec<(usize, Vec<TimedSegment>)> {
    let Some(sets) = sets_of(segments) else {
        return Vec::new();
    };
    let track = Track { segments, sets };
    let mut starts = starts.to_vec();
    starts.sort_unstable();
    starts.dedup();
    let mut found: Vec<(usize, Vec<TimedSegment>)> = Vec::new();
    for again in starts
        .into_iter()
        .filter_map(|start| track.repeated(start, with))
    {
        // Two in the same place: the second is decoded after the first (two starts within one fade have the same set).
        let follows = |(at, before): &(usize, Vec<TimedSegment>)| {
            let ready = before.last().map(|segment| segment.dts);
            *at < again.0 || ready < again.1.first().map(|segment| segment.dts)
        };
        if found.last().is_none_or(follows) {
            found.push(again);
        }
    }
    found
}

/// The segments of a stream and its display sets.
struct Track<'a> {
    segments: &'a [TimedSegment],
    sets: Vec<Set>,
}

impl Track<'_> {
    /// The segments of the display set `set`.
    fn own(&self, set: usize) -> &[TimedSegment] {
        let from = self.sets.get(set).map_or(usize::MAX, |set| set.from);
        let end = self.sets.get(set.saturating_add(1));
        let end = end.map_or(self.segments.len(), |next| next.from);
        self.segments.get(from..end).unwrap_or_default()
    }

    /// Whether a player can start with the display set `set`.
    fn anew(&self, set: usize) -> bool {
        let first = self.own(set).first();
        first.is_some_and(|segment| crate::starts_anew(&segment.data))
    }

    /// The set of [`repeat_on_screen`] for `start`.
    fn repeated(&self, start: u64, with: u64) -> Option<(usize, Vec<TimedSegment>)> {
        let mut on = self.sets.partition_point(|set| set.shown <= start);
        loop {
            // The sets that made what is on the screen: from the last one a player can start with on.
            let last = on.checked_sub(1)?;
            let first = (0..on).rev().find(|set| self.anew(*set))?;
            let shown = self.sets.get(last)?;
            if shown.objects.is_empty() || self.sets.get(first)?.shown.saturating_add(with) >= start
            {
                return None;
            }
            let mut after = (on..self.sets.len()).skip_while(|set| {
                !self.anew(*set)
                    && self
                        .sets
                        .get(*set)
                        .is_some_and(|set| !set.objects.is_empty())
            });
            let until = after.next().and_then(|set| self.sets.get(set));
            let until = until.map_or(u64::MAX, |set| set.shown);
            let mut segments = self.all_of(first..on)?;
            let [mut set]: [Set; 1] = sets_of(&segments)?.try_into().ok()?;
            let lead = set.lead();
            set.shown = start
                .max(shown.shown.saturating_add(1))
                .max(shown.ready.saturating_add(lead));
            if set.shown.saturating_add(WORTH_REPEATING) > until {
                return None;
            }
            set.start = set.shown.saturating_sub(lead);
            let decoding = set.decoded().last().map_or(0, |(_, at)| *at);
            set.ready = set.start.saturating_add(decoding).min(set.shown);
            let next = self.sets.get(on);
            if next.is_none_or(|next| set.ready <= next.start && set.shown < next.shown) {
                set.time(&mut segments);
                let at = next.map_or(self.segments.len(), |next| next.from);
                return Some((at, segments));
            }
            on = on.checked_add(1)?;
        }
    }

    /// The acquisition point that shows what the sets `sets`, the first of which starts anew, have on the screen.
    fn all_of(&self, sets: std::ops::Range<usize>) -> Option<Vec<TimedSegment>> {
        let mut palettes: BTreeMap<u8, (u8, BTreeMap<u8, [u8; 4]>)> = BTreeMap::new();
        let mut objects: BTreeMap<u64, Vec<&[u8]>> = BTreeMap::new();
        let mut windows = None;
        let segments = sets.clone().flat_map(|set| self.own(set));
        for data in segments.map(|segment| segment.data.as_slice()) {
            let body = data.get(3..)?;
            match *data.first()? {
                WDS_TYPE => windows = Some(data),
                PDS_TYPE => {
                    let (&[id, version], entries) = body.split_first_chunk::<2>()?;
                    let palette = palettes.entry(id).or_default();
                    palette.0 = version;
                    let (entries, _) = entries.as_chunks::<5>();
                    let entries = entries.iter().map(|[id, color @ ..]| (*id, *color));
                    palette.1.extend(entries);
                }
                ODS_TYPE => {
                    let object = objects.entry(number(body, 0)?).or_default();
                    if body.get(3)? & FIRST != 0 {
                        object.clear();
                    }
                    object.push(data);
                }
                _ => {}
            }
        }
        // The objects that are shown, and those that the sets after these use as they are.
        let mut used: BTreeSet<u64> = BTreeSet::new();
        let last = sets.end.checked_sub(1)?;
        used.extend(self.sets.get(last)?.objects.iter().map(|(id, _)| *id));
        if used.iter().any(|id| !objects.contains_key(id)) {
            return None;
        }
        let mut brought: BTreeSet<u64> = BTreeSet::new();
        for at in (sets.end..self.sets.len()).take_while(|set| !self.anew(*set)) {
            let set = self.sets.get(at)?;
            brought.extend(set.brought.iter().map(|(id, _)| *id));
            let shown = set.objects.iter().map(|(id, _)| *id);
            used.extend(shown.filter(|id| !brought.contains(id)));
        }
        let mut composition = self.own(last).first()?.data.clone();
        *composition.get_mut(10)? = ACQUISITION_POINT;
        *composition.get_mut(11)? = 0;
        let mut data = vec![composition];
        data.extend(windows.map(<[u8]>::to_vec));
        for (id, (version, entries)) in palettes {
            let entries = entries
                .into_iter()
                .map(|(id, [y, cr, cb, alpha])| PaletteEntry {
                    id,
                    y,
                    cr,
                    cb,
                    alpha,
                });
            data.push(crate::pds(id, version, &entries.collect::<Vec<_>>()).ok()?);
        }
        let objects = objects.into_iter().filter(|(id, _)| used.contains(id));
        data.extend(objects.flat_map(|(_, object)| object).map(<[u8]>::to_vec));
        data.push(crate::end());
        let segments = data.into_iter().map(|data| TimedSegment {
            pts: 0,
            dts: 0,
            data,
        });
        Some(segments.collect())
    }
}

/// The display sets of `segments`; `None` when they do not start with one or one of them cannot be read.
fn sets_of(segments: &[TimedSegment]) -> Option<Vec<Set>> {
    let mut sets: Vec<Set> = Vec::new();
    for (from, segment) in segments.iter().enumerate() {
        let kind = *segment.data.first()?;
        let body = segment.data.get(3..)?;
        if kind == PCS_TYPE {
            sets.push(Set {
                from,
                shown: segment.pts,
                timed: segment.dts < segment.pts,
                start: segment.dts,
                ..Set::of(body)?
            });
        }
        let set = sets.last_mut()?;
        set.ready = set.ready.max(segment.dts);
        set.add(kind, body);
    }
    Some(sets)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::{repeat_on_screen, time_display_sets};
    use crate::{PaletteStep, Subtitle, TimedSegment, encode_changing_subtitles, encode_subtitles};

    fn subtitle(start: u64, end: u64) -> Subtitle {
        Subtitle {
            start,
            end,
            x: 100,
            y: 900,
            width: 1600,
            height: 100,
            pixels: vec![1; 160_000],
            palette: vec![crate::rgba_to_entry(1, [255; 4], 1080)],
            forced: false,
        }
    }

    /// Each segment's kind, decoding and presentation time.
    fn times(segments: &[TimedSegment]) -> Vec<(u8, u64, u64)> {
        segments
            .iter()
            .map(|segment| (segment.data[0], segment.dts, segment.pts))
            .collect()
    }

    fn timed(subtitles: &[Subtitle], earliest: u64) -> Vec<(u8, u64, u64)> {
        let segments = encode_subtitles(subtitles, 1920, 1080).unwrap();
        times(&time_display_sets(segments, earliest))
    }

    /// M6.884: the plane of 1920 x 1080 takes 5832 ticks to clear, 160,000 pixels 900 to decode and 450 to draw.
    #[test]
    fn a_subtitle_is_decoded_before_it_is_shown() {
        let found = timed(&[subtitle(900_000, 990_000)], 0);
        let start = 900_000 - 5832 - 450;
        assert_eq!(
            found,
            [
                (0x16, start, 900_000),
                (0x17, start, 900_000 - 450),
                (0x14, start, start),
                (0x15, start, start + 900),
                (0x80, start + 900, start + 900),
                // Off the screen: its window is cleared.
                (0x16, 990_000 - 450, 990_000),
                (0x17, 990_000 - 450, 990_000 - 450),
                (0x80, 990_000 - 450, 990_000 - 450),
            ]
        );
        // What says its times is not changed, and timing it again changes nothing.
        let segments = encode_subtitles(&[subtitle(900_000, 990_000)], 1920, 1080).unwrap();
        let once = time_display_sets(segments, 0);
        assert_eq!(time_display_sets(once.clone(), 0), once);
    }

    /// A subtitle that ends just before the next one ends when the next one's decoding clears the plane; one that the
    /// next one takes the place of stays, and (M6.1088) one that ends still nearer to it; and none is decoded before the video starts or before the set in front of it.
    #[test]
    fn subtitles_close_together_are_decoded_one_after_the_other() {
        let shown = |found: &[(u8, u64, u64)]| -> Vec<(u64, u64)> {
            let compositions = found.iter().filter(|(kind, ..)| *kind == 0x16);
            compositions.map(|(_, dts, pts)| (*dts, *pts)).collect()
        };
        let lead = 5832 + 450;
        let apart = timed(
            &[subtitle(900_000, 990_000), subtitle(993_600, 1_080_000)],
            0,
        );
        let next = 993_600 - lead;
        assert_eq!(shown(&apart)[1..3], [(next - 450, next), (next, 993_600)]);
        // Nine milliseconds, 5472 ticks less than the next one's decoding takes.
        let near = timed(
            &[
                subtitle(900_000, 990_000),
                subtitle(990_810, 1_080_000),
                subtitle(1_100_000, 1_110_000),
            ],
            0,
        );
        assert_eq!(
            shown(&near),
            [
                (900_000 - lead, 900_000),
                (990_810 - lead, 990_810),
                (1_080_000 - 450, 1_080_000),
                (1_100_000 - lead, 1_100_000),
                (1_110_000 - 450, 1_110_000),
            ]
        );
        let close = timed(
            &[subtitle(900_000, 990_000), subtitle(990_000, 1_080_000)],
            0,
        );
        assert_eq!(
            shown(&close)[..2],
            [(900_000 - lead, 900_000), (990_000 - lead, 990_000)]
        );
        // Shown for 2000 ticks only.
        let short = timed(
            &[subtitle(900_000, 902_000), subtitle(906_000, 990_000)],
            899_000,
        );
        assert_eq!(
            shown(&short)[..3],
            [(899_000, 900_000), (901_550, 902_000), (902_000, 906_000)]
        );
        for found in [apart, near, close, short] {
            assert!(found.iter().all(|(_, dts, pts)| dts <= pts), "{found:?}");
            assert!(found.windows(2).all(|pair| pair[0].1 <= pair[1].1));
        }
    }

    /// M6.1555: a subtitle that is on the screen where a player starts is there again, whole, for it: an acquisition point
    /// with the number of the one before it. One that comes with the start, is gone soon after it, or is not up has none.
    #[test]
    fn what_is_on_the_screen_is_sent_again_where_a_player_starts() {
        let segments = encode_subtitles(
            &[subtitle(900_000, 1_080_000), subtitle(1_080_000, 1_170_000)],
            1920,
            1080,
        );
        let segments = time_display_sets(segments.unwrap(), 0);
        let at = |start: u64| repeat_on_screen(&segments, &[start], 3_754);
        let found = at(990_000);
        let [(before, again)] = found.as_slice() else {
            panic!("{found:?}")
        };
        // In front of the second one.
        assert_eq!((*before, segments[*before].pts), (5, 1_080_000));
        let start = 990_000 - 900 - 450;
        assert_eq!(
            times(again),
            [
                (0x16, start, 990_000),
                (0x17, start, 990_000 - 450),
                (0x14, start, start),
                (0x15, start, start + 900),
                (0x80, start + 900, start + 900),
            ]
        );
        let mut same = segments[..5].to_vec();
        same[0].data[10] = 0x40;
        assert!(again.iter().zip(&same).all(|(a, b)| a.data == b.data));
        // Before it, with it (to a picture), half a second before it is replaced and less, when it is gone.
        for (start, sent) in [
            (899_999, 0),
            (900_000, 0),
            (903_754, 0),
            (903_755, 1),
            (1_035_000, 1),
            (1_035_001, 0),
            (1_080_000, 0),
            (1_125_000, 1),
            (1_125_001, 0),
            (1_170_000, 0),
            (2_000_000, 0),
        ] {
            assert_eq!(at(start).len(), sent, "{start}");
        }
        // One subtitle over three starts, two of them the same and one too near to the other to decode it again.
        let starts = [1_030_000, 1_100_000, 990_000, 990_000, 990_900];
        let found = repeat_on_screen(&segments, &starts, 0);
        let shown: Vec<_> = found.iter().map(|(at, set)| (*at, set[0].pts)).collect();
        assert_eq!(shown, [(5, 990_000), (5, 1_030_000), (10, 1_100_000)]);
    }

    /// M6.1555: a subtitle that changes its colours is sent again with those it has then, and, while it fades, after the
    /// step that leaves the time to decode it.
    #[test]
    fn a_fading_subtitle_is_sent_again_in_its_colours() {
        let color = |alpha: u8| crate::rgba_to_entry(1, [255, 255, 255, alpha], 1080);
        let step = |at: u64, alpha: u8| PaletteStep {
            at,
            palette: vec![color(alpha)],
        };
        let steps = vec![
            step(903_000, 100),
            step(906_000, 200),
            step(909_000, 255),
            step(1_000_000, 80),
        ];
        let segments =
            encode_changing_subtitles(&[(subtitle(900_000, 1_080_000), steps)], 1920, 1080);
        let segments = time_display_sets(segments.unwrap(), 0);
        for (start, shown, alpha) in [
            (904_000, 904_000, 100),
            // The step at 906,000 is decoded from 904,498 on, and this one would be until 905,050.
            (905_500, 906_001, 200),
            (950_000, 950_000, 255),
            (1_010_000, 1_010_000, 80),
        ] {
            let found = repeat_on_screen(&segments, &[start], 0);
            let (before, again) = &found[0];
            assert_eq!(again[0].pts, shown);
            assert_eq!(again[2].data[5..], [1, color(alpha).y, 128, 128, alpha]);
            assert_eq!(again[0].data[11], 0);
            // The number of the last step before it.
            let mut steps = segments[..*before].iter().filter(|one| one.data[0] == 0x16);
            assert_eq!(again[0].data[8..10], steps.next_back().unwrap().data[8..10]);
            // Decoded after what is before it and before what comes after it.
            assert!(segments[before - 1].dts <= again[0].dts);
            assert!(again.last().unwrap().dts <= segments[*before].dts);
            assert!(again[0].pts < segments[*before].pts);
        }
    }

    /// AGENTS.md rule 1: segments of a file from outside are read without a panic.
    #[test]
    fn segments_cut_short_stay_as_they_are() {
        let whole = encode_subtitles(&[subtitle(900_000, 990_000)], 1920, 1080).unwrap();
        for number in 0..whole.len() {
            for length in 0..whole[number].data.len().min(40) {
                let mut cut = whole.clone();
                cut[number].data.truncate(length);
                let timed = time_display_sets(cut.clone(), 0);
                assert_eq!(timed.len(), cut.len());
                assert!(timed.iter().all(|segment| segment.dts <= segment.pts));
                let again = repeat_on_screen(&timed, &[950_000], 0);
                assert!(again.iter().all(|(at, _)| *at <= timed.len()));
            }
        }
    }
}
