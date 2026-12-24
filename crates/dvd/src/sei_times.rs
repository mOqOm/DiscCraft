//! M6.1361: when the pictures of a recording that goes on a Blu-ray as it is are decoded there (M6.1158, M6.1356: the
//! Blu-ray's titles, `disccraft_bd`'s `own_times`, from here): as its own messages say (`dpb_output_delay`, D.2.3), which may
//! be sooner or later than its packets or samples say. What a title takes of a file is told from the same times before the
//! title is made ([`crate::hrd_rewritten`]): the frames a decoder keeps of it, and whether its messages can be met.

use disccraft_transcode::h264_joins::shown_after;

/// The most pictures a decoder keeps: its messages are not met further from its times than that.
const MOST_KEPT: i64 = 16;

/// What the messages of a recording's pictures say of when they are decoded, against the times of its packets or samples.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Said {
    /// Nothing (its parameter set says no buffer, or a picture no time), or it cannot be read.
    Nothing,
    /// So many frames sooner than its times say (fewer than none: later), each of those looked at alike.
    Sooner(i64),
    /// Not so: some sooner than others, further from its times than a decoder keeps pictures, or later than some of them
    /// are shown (M6.1356: such a recording went on the disc with its own times, and the disc's check found each of its
    /// pictures decoded at another time than its message says).
    Otherwise,
}

/// What the messages of a recording's pictures say of when they are decoded: its access units' `times` (decoded, shown;
/// 90 kHz, in the order they are decoded in), a frame of `rate` apart; `read` gives a unit's bytes (Annex B). Its first unit
/// and three others are read (the second, the middle one, the last).
pub fn said(
    times: &[(i64, i64)],
    rate: (u32, u32),
    read: &mut dyn FnMut(usize) -> Option<Vec<u8>>,
) -> Said {
    let Some(last) = times.len().checked_sub(1) else {
        return Said::Nothing;
    };
    let Some(first) = read(0) else {
        return Said::Nothing;
    };
    let mut found = None;
    // (The first one of a recording cut at an open group may have been moved: it counts only alone.)
    for at in [last.min(1), last / 2, last] {
        let (Some(&(decoded, shown)), Some(unit)) = (times.get(at), read(at)) else {
            return Said::Nothing;
        };
        let Some(said) = shown_after(&first, &unit) else {
            return Said::Nothing;
        };
        let frames = frame_of_90k(said, rate);
        let own = frame_of_90k(shown, rate)
            .zip(frame_of_90k(decoded, rate))
            .and_then(|(shown, decoded)| shown.checked_sub(decoded));
        let Some(sooner) = frames
            .zip(own)
            .and_then(|(said, own)| said.checked_sub(own))
        else {
            return Said::Nothing;
        };
        if *found.get_or_insert(sooner) != sooner {
            return Said::Otherwise;
        }
    }
    let Some(frames) = found else {
        return Said::Nothing;
    };
    if !(-MOST_KEPT..=MOST_KEPT).contains(&frames) {
        return Said::Otherwise;
    }
    // (Decoded later, none after it is shown.)
    let late = |&(decoded, shown): &(i64, i64)| moved(decoded, frames, rate) > Some(shown);
    if frames < 0 && times.iter().any(late) {
        return Said::Otherwise;
    }
    Said::Sooner(frames)
}

/// How many frames sooner than its times a recording that `said` is decoded on a disc: `told`, one whose messages DiscCraft
/// writes in place of its own (M6.1349: only sooner, as its buffer was found from its own times; its messages say the disc's
/// times then), or not. `None`: its times stay as they are, and so do those of the title it is in (it says nothing);
/// `Some(None)`: its own times stay (M6.1361: its messages cannot be met, and are written anew or converted where DiscCraft
/// decides it).
#[must_use]
pub fn frames_sooner(said: Said, told: bool) -> Option<Option<i64>> {
    match (said, told) {
        (Said::Sooner(frames), true) => Some(Some(frames.max(0))),
        (Said::Sooner(frames), false) => Some(Some(frames)),
        (Said::Nothing, false) => None,
        _ => Some(None),
    }
}

/// M6.1398: whether pictures are missing between the first and the last of those whose `times` (decoded, shown; 90 kHz)
/// these are: two are shown more than a frame and a half of `rate` apart, and none between them (a film's frame on an
/// interlaced title is shown for three fields at most). That is a file's whose samples are a frame apart but for a few,
/// within M6.1158's span: an MP4's, a Matroska file's (a transport stream with pictures missing is converted, M6.777). A
/// recording's own messages, which an encoder counts a frame apart, do not say the disc's times after such a place, and
/// its parameter set may say a fixed rate that its pictures do not keep to (E.2.1). M6.1402: also of the part of a
/// Blu-ray's title that is such a recording (`disccraft_bd`, which has its parameter set say no fixed rate then).
#[must_use]
pub fn pictures_missing(times: &[(i64, i64)], rate: (u32, u32)) -> bool {
    let mut shown: Vec<i64> = times.iter().map(|&(_, shown)| shown).collect();
    shown.sort_unstable();
    // (Apart × rate × 2 > 3 × 90 000 × its divisor: more than a frame and a half.)
    let most = i128::from(rate.1).saturating_mul(3 * 90_000);
    shown.array_windows().any(|[one, next]| {
        let apart = i128::from(*next).saturating_sub(i128::from(*one));
        apart.saturating_mul(i128::from(rate.0)).saturating_mul(2) > most
    })
}

/// `time` (90 kHz), `frames` of `rate` sooner: on the frame it is nearest, so many frames before it.
#[must_use]
pub fn moved(time: i64, frames: i64, rate: (u32, u32)) -> Option<i64> {
    frame_to_90k(frame_of_90k(time, rate)?.checked_sub(frames)?, rate)
}

/// The frame of `rate` nearest to `time` (90 kHz).
fn frame_of_90k(time: i64, rate: (u32, u32)) -> Option<i64> {
    let denominator = i128::from(rate.1).checked_mul(90_000)?;
    if denominator == 0 {
        return None;
    }
    let numerator = i128::from(time).checked_mul(i128::from(rate.0))?;
    let frame = numerator
        .checked_mul(2)?
        .checked_add(denominator)?
        .div_euclid(denominator.checked_mul(2)?);
    i64::try_from(frame).ok()
}

/// The 90 kHz time of frame `frame` of `rate`, rounded down.
fn frame_to_90k(frame: i64, rate: (u32, u32)) -> Option<i64> {
    if rate.0 == 0 {
        return None;
    }
    let value = i128::from(frame)
        .checked_mul(90_000)?
        .checked_mul(i128::from(rate.1))?
        .div_euclid(i128::from(rate.0));
    i64::try_from(value).ok()
}

#[cfg(test)]
mod tests {
    use super::pictures_missing;

    /// M6.1398: a picture missing is told, and pictures shown a frame apart, two fields of a frame and a film's frames on an
    /// interlaced title (shown for two fields and three) are not.
    #[test]
    fn pictures_missing_are_told_from_the_times_they_are_shown_at() {
        let at = |shown: &[i64]| shown.iter().map(|&shown| (0, shown)).collect::<Vec<_>>();
        let ntsc = (60_000, 1001);
        assert!(!pictures_missing(&at(&[0, 1501, 3003, 4504, 6006]), ntsc));
        assert!(pictures_missing(&at(&[0, 1501, 4504, 6006]), ntsc));
        // (In the order they are decoded in.)
        assert!(!pictures_missing(&at(&[0, 4504, 1501, 3003]), ntsc));
        assert!(pictures_missing(&at(&[0, 6006, 1501, 3003]), ntsc));
        let interlaced = (30_000, 1001);
        assert!(!pictures_missing(&at(&[0, 1501, 3003, 4504]), interlaced));
        let film = at(&[0, 4504, 7508, 12_012, 15_015]);
        assert!(!pictures_missing(&film, interlaced));
        assert!(pictures_missing(&at(&[0, 6006, 9009]), interlaced));
        assert!(!pictures_missing(&at(&[]), ntsc));
        assert!(!pictures_missing(&at(&[i64::MIN, i64::MAX]), (0, 0)));
    }
}
