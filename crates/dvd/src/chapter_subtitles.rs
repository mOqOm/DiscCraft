//! M6.1560: a subtitle that is on the screen where a chapter starts, sent again there.
//!
//! A player that goes to a chapter reads its cell from the first VOBU on, and never has a subpicture unit that was sent
//! before it: a subtitle over the chapter did not show (seen in VLC with libdvdnav) until the next one. Encore CS6 sends it
//! twice (docs/encore-behavior.md 9.135): another unit with the same picture is in the first VOBU of the chapter's cell and
//! takes it off the screen when it is to go. Encore's first unit has no end; here it ends at the chapter, as a subtitle
//! without one stayed for seconds over a chapter that does not follow (a chapter playlist's next entry, in VLC).

use std::collections::BTreeSet;

use disccraft_psmux::mux::{MuxError, MuxInput, SubpictureUnit};
use disccraft_spu::{Look, decode_looks, decode_spu};

use crate::source::LoadedTitle;
use crate::vts::mux_input;

/// How long (27 MHz, half a second) a subtitle has to stay up after a chapter's start to be sent again there.
const WORTH_REPEATING: i64 = 13_500_000;
/// The 27 MHz ticks of one step of a control sequence's delay (1024 / 90000 seconds).
const STEP: i64 = 1024 * 300;
/// How many times a title too full for all of them is multiplexed again without those where it was.
const TRIES: usize = 4;
/// How long (27 MHz) after what comes late a unit is shown that may have taken its place: both are sent before that.
const BESIDE: i64 = 27_000_000;

/// A title's subtitle streams.
type Streams = Vec<Vec<SubpictureUnit>>;

/// The start of a chapter, where a player may go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Chapter {
    /// When its first picture is shown (27 MHz, as the units' times).
    shown: i64,
    /// When the first one of its VOBU is decoded: the units shown from then on are in it already.
    decoded: i64,
}

/// Multiplexes the title `loaded` (`multiplex`) with the subtitles on the screen at its chapters sent again there. The
/// units it was made with are left in `loaded`.
pub(crate) fn sent_again<T>(
    loaded: &mut LoadedTitle,
    mut multiplex: impl FnMut(&MuxInput<'_>) -> Result<T, MuxError>,
) -> Result<T, MuxError> {
    let chapters = chapters(loaded);
    let mut units = std::mem::take(&mut loaded.subpictures);
    let made = as_many_as_fit(&mut units, &chapters, |units| {
        multiplex(&MuxInput {
            subpictures: units.to_vec(),
            ..mux_input(loaded)
        })
    });
    loaded.subpictures = units;
    made
}

/// `multiplex` with the units on the screen at each of `chapters` sent again there: where that makes data late, without
/// those around that time, then without any, as `streams` was. `streams` has what it was made with then.
fn as_many_as_fit<T>(
    streams: &mut Streams,
    chapters: &[Chapter],
    mut multiplex: impl FnMut(&Streams) -> Result<T, MuxError>,
) -> Result<T, MuxError> {
    let mut without = BTreeSet::new();
    for _ in 0..TRIES {
        let (more, at) = again(streams, chapters, &without);
        if at.is_empty() {
            break;
        }
        let late = match multiplex(&more) {
            Err(MuxError::Late(_, late)) => late,
            made => {
                *streams = more;
                return made;
            }
        };
        // (Data are late for what was sent before them.)
        let Some(taken) = at.range(..=late.saturating_add(BESIDE)).next_back() else {
            break;
        };
        without.insert(*taken);
    }
    multiplex(streams)
}

/// The chapters of `loaded` that a player can come to from elsewhere, each on the group of pictures that the multiplexer
/// starts its cell with (the nearest, the first of two as near); not the title's start, where nothing is on the screen.
fn chapters(loaded: &LoadedTitle) -> Vec<Chapter> {
    if loaded.subpictures.iter().all(Vec::is_empty) {
        return Vec::new();
    }
    let mut groups: Vec<Chapter> = Vec::new();
    for picture in &loaded.video.pictures {
        match groups.last_mut() {
            Some(group) if !picture.gop_start => group.shown = group.shown.min(picture.pts),
            _ => groups.push(Chapter {
                shown: picture.pts,
                decoded: picture.dts,
            }),
        }
    }
    let first = groups.first().map_or(loaded.first_pts, |group| group.shown);
    let starts = loaded.program_cells.iter().filter(|cell| **cell > 0);
    starts
        .filter_map(|cell| {
            let at = first.checked_add(*loaded.cell_starts.get(*cell)?)?;
            let away = |group: &&Chapter| group.shown.abs_diff(at);
            groups.iter().min_by_key(away).copied()
        })
        .collect()
}

/// `streams` with the units that are on the screen at one of `chapters` (in order) sent again there, but at those
/// `without` (their times), and the times of the chapters that have some.
fn again(
    streams: &[Vec<SubpictureUnit>],
    chapters: &[Chapter],
    without: &BTreeSet<i64>,
) -> (Streams, BTreeSet<i64>) {
    let mut at = BTreeSet::new();
    let streams = streams.iter().map(|units| {
        let mut sent = Vec::with_capacity(units.len());
        for (number, unit) in units.iter().enumerate() {
            let next = units.get(number.saturating_add(1));
            let next = next.map_or(i64::MAX, |next| next.pts);
            let from = chapters.partition_point(|chapter| chapter.decoded <= unit.pts);
            let whole = unit;
            let mut unit = whole.clone();
            for chapter in chapters.get(from..).unwrap_or_default() {
                if chapter.shown.saturating_add(WORTH_REPEATING) >= next {
                    break;
                }
                if without.contains(&chapter.shown) {
                    continue;
                }
                // (What goes on is the unit's as it was, not of what went on from the chapter before: its steps are rounded.)
                let after = parted(whole, chapter.shown).map(|parts| parts.1);
                let before = parted(&unit, chapter.shown).map(|parts| parts.0);
                let (Some(before), Some(after)) = (before, after) else {
                    continue;
                };
                at.insert(chapter.shown);
                sent.push(before);
                unit = after;
            }
            sent.push(unit);
        }
        sent
    });
    (streams.collect(), at)
}

/// The unit `unit` up to `at` (27 MHz), and one that shows it from then on, in the colours it has then, to its end. `None`
/// when it is not on the screen at `at`, or not much longer, or cannot be read.
fn parted(unit: &SubpictureUnit, at: i64) -> Option<(SubpictureUnit, SubpictureUnit)> {
    // (Most units are far from any chapter: their end is read first, without their picture.)
    let looks = decode_looks(&unit.data).ok()?;
    let time = |delay: u16| {
        unit.pts
            .saturating_add(i64::from(delay).saturating_mul(STEP))
    };
    let start = looks.first()?.delay;
    if time(start) >= at {
        return None;
    }
    let whole = decode_spu(&unit.data).ok()?;
    let stop = whole.params.stop_delay.map(time);
    if stop.is_some_and(|stop| stop <= at.saturating_add(WORTH_REPEATING)) {
        return None;
    }
    // The steps from `at` to `time`, no less.
    let steps = |time: i64| {
        let after = time.saturating_sub(at).max(0);
        u16::try_from(after.saturating_add(STEP - 1) / STEP).unwrap_or(u16::MAX)
    };
    let shown = looks.partition_point(|look| time(look.delay) <= at);
    let (before, after) = looks.split_at_checked(shown)?;
    let mut later: Vec<Look> = vec![before.last()?.clone()];
    let stop = stop.map(steps);
    for look in after {
        let delay = steps(time(look.delay));
        if stop.is_some_and(|stop| stop <= delay) {
            break;
        }
        // (Two within one step: the later one.)
        if later.len() > 1 && later.last().is_some_and(|last| last.delay >= delay) {
            let _ = later.pop();
        }
        later.push(Look {
            delay,
            ..look.clone()
        });
    }
    let mut rest = whole.clone();
    rest.params.stop_delay = stop;
    let rest = SubpictureUnit {
        pts: at,
        data: rest.encode_looks(&later).ok()?,
    };
    let mut first = whole;
    // It stops a step after the other comes, at most, so that there is no gap, and does not stay when what plays next is
    // not that chapter.
    let end = at.saturating_sub(unit.pts).saturating_add(STEP - 1) / STEP;
    let mut before = before.to_vec();
    if let Ok(end) = u16::try_from(end) {
        first.params.stop_delay = Some(end);
        before.retain(|look| look.delay < end);
    }
    // (One that comes up later than its time says so itself: it stays as it is.)
    let data = if start == 0 {
        first.encode_looks(&before).ok()?
    } else {
        unit.data.clone()
    };
    Some((
        SubpictureUnit {
            pts: unit.pts,
            data,
        },
        rest,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use disccraft_spu::{Bitmap, SpuParams, encode_spu};

    const SECOND: i64 = 27_000_000;

    /// A unit at `start` (seconds) that stops after `stop` steps, forced or not.
    fn unit(start: i64, stop: Option<u16>, forced: bool) -> SubpictureUnit {
        let bitmap = Bitmap {
            width: 40,
            height: 10,
            pixels: (0..400).map(|pixel| (pixel % 4) as u8).collect(),
        };
        let params = SpuParams {
            x: 300,
            y: 400,
            colors: [0, 1, 2, 3],
            alpha: [0, 15, 8, 4],
            forced,
            stop_delay: stop,
        };
        SubpictureUnit {
            pts: start * SECOND,
            data: encode_spu(&bitmap, &params).unwrap(),
        }
    }

    /// Chapters at `seconds`, each first decoded a tenth of a second before.
    fn at(seconds: &[i64]) -> Vec<Chapter> {
        let chapter = |second: &i64| Chapter {
            shown: second * SECOND,
            decoded: second * SECOND - SECOND / 10,
        };
        seconds.iter().map(chapter).collect()
    }

    /// Each unit's time and end, in seconds.
    fn times(units: &[SubpictureUnit]) -> Vec<(f64, Option<f64>)> {
        let seconds = |ticks: i64| (ticks as f64 / SECOND as f64 * 50.0).round() / 50.0;
        let time = |unit: &SubpictureUnit| {
            let stop = decode_spu(&unit.data).unwrap().params.stop_delay;
            let stop = stop.map(|stop| seconds(unit.pts + i64::from(stop) * STEP));
            (seconds(unit.pts), stop)
        };
        units.iter().map(time).collect()
    }

    /// `seconds` in steps, no less.
    fn steps(seconds: f64) -> u16 {
        (seconds * 90_000.0 / 1024.0).ceil() as u16
    }

    #[test]
    fn a_unit_over_chapters_is_sent_again_at_each() {
        let first = unit(1, Some(steps(8.0)), true);
        let other = unit(3, Some(steps(1.0)), false);
        let streams = vec![vec![first.clone()], vec![other.clone()]];
        let (sent, chapters) = again(&streams, &at(&[2, 5, 8, 12]), &BTreeSet::new());
        let (one, two) = (sent[0].as_slice(), sent[1].as_slice());
        let near = |found: Vec<(f64, Option<f64>)>, wanted: &[(f64, f64)]| {
            assert_eq!(found.len(), wanted.len(), "{found:?}");
            for ((start, stop), (from, to)) in found.iter().zip(wanted) {
                let stop = stop.unwrap();
                assert!(
                    start == from && (0.0..0.04).contains(&(stop - to)),
                    "{found:?}"
                );
            }
        };
        near(
            times(one),
            &[(1.0, 2.0), (2.0, 5.0), (5.0, 8.0), (8.0, 9.0)],
        );
        assert_eq!(two, [other]);
        assert_eq!(chapters, [2, 5, 8].map(|at| at * SECOND).into());
        let whole = decode_spu(&first.data).unwrap();
        for unit in one {
            let part = decode_spu(&unit.data).unwrap();
            assert_eq!(part.bitmap, whole.bitmap);
            assert!(part.params.forced);
            assert_eq!((part.params.x, part.params.y), (300, 400));
        }
        // At the ones left out it goes on.
        let (sent, _) = again(&streams, &at(&[2, 5, 8, 12]), &[5 * SECOND].into());
        near(times(&sent[0]), &[(1.0, 2.0), (2.0, 8.0), (8.0, 9.0)]);

        // Over many chapters its end stays where it was.
        let long = unit(0, Some(steps(41.0)), false);
        let every: Vec<i64> = (1..40).collect();
        let (sent, _) = again(&[vec![long]], &at(&every), &BTreeSet::new());
        assert_eq!(sent[0].len(), 40);
        near(times(&sent[0][39..]), &[(39.0, 41.0)]);
    }

    #[test]
    fn units_not_over_a_chapter_stay_as_they_were() {
        let streams = vec![vec![
            // Gone before the chapter; half a second after it; replaced then; at it; in its first VOBU already.
            unit(1, Some(steps(0.9)), false),
            unit(4, Some(steps(1.45)), false),
            unit(9, None, false),
            unit(10, Some(steps(1.0)), false),
            SubpictureUnit {
                pts: 20 * SECOND - SECOND / 20,
                ..unit(0, Some(steps(3.0)), false)
            },
            SubpictureUnit {
                pts: 29 * SECOND,
                data: vec![1, 2, 3],
            },
        ]];
        let (sent, chapters) = again(&streams, &at(&[2, 5, 10, 20, 30]), &BTreeSet::new());
        assert_eq!(sent, streams);
        assert!(chapters.is_empty());
    }

    #[test]
    fn a_unit_whose_look_changes_goes_on_with_the_look_it_has() {
        let whole = decode_spu(&unit(0, Some(steps(6.0)), false).data).unwrap();
        let look = |seconds: f64, alpha: u8| Look {
            delay: steps(seconds),
            colors: [0, 1, 2, 3],
            alpha: [0, alpha, 0, 0],
            changes: Vec::new(),
        };
        // It fades in, and out over the chapter's start.
        let looks = [
            look(0.0, 5),
            look(0.5, 15),
            look(3.9, 10),
            look(4.2, 5),
            look(5.0, 1),
        ];
        let unit = SubpictureUnit {
            pts: 0,
            data: whole.encode_looks(&looks).unwrap(),
        };
        let (before, after) = parted(&unit, 4 * SECOND).unwrap();
        let shown = |unit: &SubpictureUnit| -> Vec<(i64, u8)> {
            let looks = decode_looks(&unit.data).unwrap();
            let tenth = |look: &Look| {
                (unit.pts + i64::from(look.delay) * STEP + SECOND / 20) / (SECOND / 10)
            };
            looks
                .iter()
                .map(|look| (tenth(look), look.alpha[1]))
                .collect()
        };
        assert_eq!(shown(&before), [(0, 5), (5, 15), (39, 10)]);
        assert_eq!(shown(&after), [(40, 10), (42, 5), (50, 1)]);
        assert_eq!(times(&[after])[0].0, 4.0);

        // It changes just when the chapter starts, and within the last step before its end.
        let start = i64::from(steps(4.0)) * STEP;
        let looks = [look(0.0, 5), look(4.0, 10), look(5.99, 3)];
        let unit = SubpictureUnit {
            pts: 0,
            data: whole
                .encode_looks(&looks)
                .unwrap_or_else(|_| whole.encode_looks(&looks[..2]).unwrap()),
        };
        let (before, after) = parted(&unit, start).unwrap();
        assert_eq!(shown(&before), [(0, 5)]);
        assert_eq!(shown(&after)[0], (40, 10));
        assert!(parted(&unit, start + STEP / 2).is_some());
    }

    #[test]
    fn a_title_too_full_is_made_without_those_that_make_it_late() {
        let once = vec![vec![unit(1, Some(steps(8.0)), false)]];
        let chapters = at(&[2, 5, 8]);
        // Nothing more fits at 5 s: what is shown a little later comes late.
        let full = |units: &Streams, at: i64| units[0].iter().any(|unit| unit.pts == at * SECOND);
        let mut streams = once.clone();
        let mut tries = 0;
        let made = as_many_as_fit(&mut streams, &chapters, |units| {
            tries += 1;
            if full(units, 5) {
                return Err(MuxError::Late("late".to_owned(), 5 * SECOND + SECOND / 2));
            }
            Ok(units.clone())
        });
        assert_eq!(made.unwrap(), streams);
        assert_eq!(tries, 2);
        let starts: Vec<i64> = streams[0].iter().map(|unit| unit.pts / SECOND).collect();
        assert_eq!(starts, [1, 2, 8]);

        // Late with any, and late as it was.
        let mut streams = once.clone();
        let made = as_many_as_fit(&mut streams, &chapters, |units| {
            if units[0].len() > 1 {
                return Err(MuxError::Late("late".to_owned(), 0));
            }
            Ok(())
        });
        assert!(made.is_ok());
        assert_eq!(streams, once);
        let made = as_many_as_fit(&mut streams, &chapters, |_| -> Result<(), _> {
            Err(MuxError::Late("late".to_owned(), 30 * SECOND))
        });
        assert!(matches!(made, Err(MuxError::Late(..))));
        assert_eq!(streams, once);
    }
}
