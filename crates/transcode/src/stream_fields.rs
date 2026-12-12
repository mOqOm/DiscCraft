//! Where the two fields of an interlaced stream's frames come from (a DVD's, a 1080i Blu-ray's): interlaced video at
//! the stream's own frame rate keeps its fields, each scaled on its own (M12.26, M12.37); a progressive source with
//! (about) twice as many frames, or more, gives each field a frame of its own (M6.785): made whole frames, every
//! second one of a 59.94p or 50p clip was left out, and its motion was half as fine on the disc as in the footage.

use filmcraft_time::{FrameRate, Tick};

use crate::TICKS_PER_SECOND;
use crate::source::Source;

/// How an interlaced stream's frames take their two fields from the source; none of these: both from the one frame
/// shown at the frame's time, scaled whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FieldsFrom {
    /// The two fields of an interlaced source's frame at the same rate, the top one first or not.
    Fields(bool),
    /// M6.785: two frames of a progressive source of more of them: the top field, the first, from the one shown at the
    /// frame's time, the bottom one from the one shown half a frame later.
    Frames,
}

impl FieldsFrom {
    /// Where the fields of a stream interlaced at `rate` (numerator, denominator) frames a second come from; `None`: each
    /// frame whole from one of the source's.
    pub(crate) fn of(source: &Source, rate: (u32, u32)) -> Option<Self> {
        let frames = source.info().video.as_ref()?.frame_rate;
        match crate::deinterlace::field_order(source) {
            Some(top_first) => same_rate(frames, rate).then_some(Self::Fields(top_first)),
            None => (frames.den > 0 && rate.1 > 0)
                .then(|| frames.num as f64 / frames.den as f64)
                .filter(|frames| is_twice_as_fast(*frames, f64::from(rate.0) / f64::from(rate.1)))
                .map(|_| Self::Frames),
        }
    }

    /// Whether the stream's top field comes first.
    pub(crate) fn top_first(self) -> bool {
        match self {
            Self::Fields(top_first) => top_first,
            Self::Frames => true,
        }
    }
}

/// `frames` a second and `rate` (numerator, denominator) are the same.
fn same_rate(frames: FrameRate, (num, den): (u32, u32)) -> bool {
    frames.den != 0
        && i128::from(frames.num) * i128::from(den) == i128::from(num) * i128::from(frames.den)
}

/// M6.785: whether a progressive source of `frames` a second gives each field of a stream interlaced at `rate` frames a
/// second a frame of its own: it has more than one and a half times as many (59.94 or 50 a second for a disc of 29.97
/// or 25, and 48 for either). One of fewer (23.976, 25 or 29.97) would give many of the stream's frames two fields of
/// different frames and the others two of one: it goes on as whole frames.
pub(crate) fn is_twice_as_fast(frames: f64, rate: f64) -> bool {
    frames.is_finite() && rate > 0.0 && frames > 1.5 * rate
}

/// The moments of a frame's two fields, the first at `time`, the second half a frame of `rate` later, in a source as
/// long as `duration` (past its end: the first's moment again).
pub(crate) fn moments(time: Tick, (num, den): (u32, u32), duration: Tick) -> [Tick; 2] {
    let half = i128::from(TICKS_PER_SECOND) * i128::from(den) / (2 * i128::from(num.max(1)));
    let second = i64::try_from(half)
        .ok()
        .and_then(|half| time.0.checked_add(half))
        .filter(|second| *second < duration.0)
        .unwrap_or(time.0);
    [time, Tick(second)]
}

#[cfg(test)]
mod tests {
    use super::{is_twice_as_fast, moments};
    use filmcraft_time::Tick;

    const NTSC: (u32, u32) = (30_000, 1001);
    const PAL: (u32, u32) = (25, 1);

    #[test]
    fn a_fast_progressive_source_gives_each_field_a_frame() {
        let discs = [30_000.0 / 1001.0, 25.0];
        for frames in [
            60_000.0 / 1001.0,
            60.0,
            50.0,
            48_000.0 / 1001.0,
            120.0,
            240.0,
        ] {
            for disc in discs {
                assert!(is_twice_as_fast(frames, disc), "{frames} for {disc}");
            }
        }
        for frames in [24_000.0 / 1001.0, 24.0, 25.0, 30_000.0 / 1001.0, 30.0, 0.0] {
            for disc in discs {
                assert!(!is_twice_as_fast(frames, disc), "{frames} for {disc}");
            }
        }
        for (frames, disc) in [(f64::NAN, 25.0), (f64::INFINITY, 25.0), (50.0, 0.0)] {
            assert!(!is_twice_as_fast(frames, disc), "{frames} for {disc}");
        }
        assert!(!is_twice_as_fast(50.0, f64::NAN));
    }

    #[test]
    fn the_second_field_is_half_a_frame_later() {
        let long = Tick(i64::MAX);
        // 1001/60000 and 1/50 of 254,016,000,000.
        assert_eq!(
            moments(Tick(1000), NTSC, long),
            [Tick(1000), Tick(4_237_834_600)]
        );
        assert_eq!(moments(Tick(0), PAL, long), [Tick(0), Tick(5_080_320_000)]);
        // At the source's end its last frame is both.
        assert_eq!(
            moments(Tick(10), PAL, Tick(5_080_320_010)),
            [Tick(10), Tick(10)]
        );
        assert_eq!(
            moments(Tick(i64::MAX), PAL, long),
            [Tick(i64::MAX), Tick(i64::MAX)]
        );
        assert_eq!(moments(Tick(7), (0, 1), Tick(8)), [Tick(7), Tick(7)]);
    }
}
