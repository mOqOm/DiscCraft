//! M6.1384: what may not change where the parts of a title's H.264 meet, each with its own parameter sets (a clip that goes
//! on the disc as it is, and one DiscCraft encoded beside it; ITU-T H.264 7.4.1.2.1: a parameter set changes at an IDR
//! picture).
//!
//! - The buffer is said all through or nowhere. A decoder's model of it (C.1) goes on from the buffering period it starts at
//!   to the end of the stream (C.1.1: it is not started again), and through pictures whose parameter sets have no HRD
//!   parameters it cannot: their messages do not say when they leave the buffer (D.2.3: no delays without them), and nothing
//!   says how fast their bits come (E.2.1, NOTE 14). A Blu-ray's video says it throughout.
//! - The frames a decoder keeps (`max_dec_frame_buffering`, or what its level allows when it is not said) and the size of a
//!   frame stay as they are at an IDR picture before which pictures wait to be shown: where one changes, a decoder that goes
//!   by Annex C drops them (C.4.4, `no_output_of_prior_pics_flag` taken to be 1; 7.4.3: a decoder may, but should not).

use super::super::Severity::Error;
use super::avc::{Avc, frames_allowed};
use super::found::Found;
use super::h264::Sps;

/// What of a parameter set a decoder's picture buffer goes by (C.4.4): the frames it keeps, and a frame's macroblocks across
/// and down.
fn kept(sps: &Sps) -> (u32, u32, u32) {
    let frames = sps
        .limits
        .map_or_else(|| frames_allowed(sps), |limits| limits.kept);
    (frames, sps.width, sps.height)
}

impl Avc {
    /// Checks where the parameter sets of the pictures change.
    pub(super) fn check_parts(&self, found: &mut Found) {
        let mut before: Option<&Sps> = None;
        for (at, coded) in self.coded.iter().enumerate() {
            let Some(sps) = self.sps(coded) else {
                continue;
            };
            let Some(last) = before.replace(sps) else {
                continue;
            };
            let says = sps.nal_hrd.is_some();
            if says != last.nal_hrd.is_some() {
                found.add(
                    Error,
                    ("buffer", "partly"),
                    || self.place(at),
                    || {
                        let (own, other) = if says {
                            ("says", "does not")
                        } else {
                            ("does not say", "does")
                        };
                        format!(
                            "its parameter set {own} what buffer it needs, and that of the picture before {other}: the model of the buffer (H.264 C.1) cannot go on through the stream, as a Blu-ray's does"
                        )
                    },
                );
            }
            let (now, then) = (kept(sps), kept(last));
            if !coded.picture.idr || coded.number != 0 || now == then {
                continue;
            }
            // (The frames decoded before it that are shown after it is decoded: of the last 64 pictures, as a decoder keeps
            // no more than 16 frames.)
            let earlier = self
                .coded
                .get(..at)
                .unwrap_or_default()
                .iter()
                .rev()
                .take(64);
            let waiting = earlier
                .filter(|other| other.number == 0 && other.pts > coded.dts)
                .count();
            if waiting > 0 {
                found.add(
                    Error,
                    ("level", "kept changes"),
                    || self.place(at),
                    || {
                        let what = if (now.1, now.2) == (then.1, then.2) {
                            format!("max_dec_frame_buffering is {} from it on, {} before", now.0, then.0)
                        } else {
                            "the size of a frame changes at it".to_string()
                        };
                        format!(
                            "{what}: a decoder that goes by H.264 Annex C drops the pictures it has not shown yet there (C.4.4; {waiting} not shown by their times)"
                        )
                    },
                );
            }
        }
    }
}
