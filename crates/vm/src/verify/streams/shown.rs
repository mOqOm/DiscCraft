//! M6.1396 (GitHub issue #73): when the pictures of an H.264 stream are shown, as their PES packets say it (the messages say
//! the same, [`super::coded`]): all of a coded video sequence before any of the next one (ITU-T H.264 D.2.3), and as far
//! apart as `fixed_frame_rate_flag` says (E.2.1, Table E-6).

use super::super::Severity::Error;
use super::avc::{Avc, Coded, SAME, seconds};
use super::found::Found;
use super::h264::Sps;

/// A picture as it is shown: when (seconds from the first one's decoding on), its coded video sequence and where it is.
type Shown = (f64, usize, usize);

/// How many ticks of the clock a picture is shown for when the frames come evenly (`DeltaTfiDivisor`, Table E-6).
fn ticks_shown(sps: &Sps, coded: &Coded) -> f64 {
    let field = coded.picture.header.field.is_some();
    let how = coded.picture.timing.and_then(|(.., how)| how);
    match how.filter(|_| sps.pictures_say) {
        Some(1 | 2) => 1.0,
        Some(5 | 6) => 3.0,
        Some(7) => 4.0,
        Some(8) => 6.0,
        Some(_) => 2.0,
        None if field => 1.0,
        None => 2.0,
    }
}

/// Whether the clocks of two parameter sets both say a fixed rate and have ticks of one length.
fn fixed_alike(one: &Sps, other: &Sps) -> bool {
    match (one.clock, other.clock) {
        (Some((units, scale, true)), Some((other_units, other_scale, true))) => {
            u64::from(units) * u64::from(other_scale) == u64::from(other_units) * u64::from(scale)
        }
        _ => false,
    }
}

impl Avc {
    /// Each picture as it is shown, in the order they are shown.
    fn shown(&self) -> Vec<Shown> {
        let first = self.coded.first().map_or(0, |coded| coded.dts);
        let mut sequence = 0;
        let mut shown = Vec::with_capacity(self.coded.len());
        for (at, coded) in self.coded.iter().enumerate() {
            // (The second field of an IDR frame is not one.)
            if coded.picture.idr && at > 0 && coded.number == 0 {
                sequence += 1;
            }
            let time = seconds(coded.pts - first) + self.tick(coded) * coded.number as f64;
            shown.push((time, sequence, at));
        }
        shown.sort_by(|one, other| one.0.total_cmp(&other.0).then(one.2.cmp(&other.2)));
        shown
    }

    pub(super) fn check_shown(&self, found: &mut Found) {
        let shown = self.shown();
        // The coded video sequence each picture before it in the order they are shown is of, the latest of them.
        let mut latest = 0;
        for &(time, sequence, at) in &shown {
            if sequence < latest {
                found.add(
                    Error,
                    ("timing", "sequences shown"),
                    || self.place(at),
                    || {
                        format!(
                            "it is shown at {time:.3} s, after a picture of the coded video sequence that follows its own (an IDR picture and those after it)"
                        )
                    },
                );
            }
            latest = latest.max(sequence);
        }
        for &[(time, sequence, at), (next_time, next_sequence, next_at)] in shown.array_windows() {
            let (Some(coded), Some(next)) = (self.coded.get(at), self.coded.get(next_at)) else {
                continue;
            };
            let (Some(sps), Some(next_sps)) = (self.sps(coded), self.sps(next)) else {
                continue;
            };
            if !matches!(sps.clock, Some((_, _, true)))
                || sequence != next_sequence && !fixed_alike(sps, next_sps)
            {
                continue;
            }
            let ticks = ticks_shown(sps, coded);
            let passed = next_time - time;
            let wanted = self.tick(coded) * ticks;
            if (passed - wanted).abs() > SAME {
                found.add(
                    Error,
                    ("timing", "fixed rate"),
                    || self.place(at),
                    || {
                        format!(
                            "the next picture is shown {:.2} ms after it, and fixed_frame_rate_flag says {:.2} ({ticks} ticks)",
                            passed * 1e3,
                            wanted * 1e3
                        )
                    },
                );
            }
        }
    }
}
