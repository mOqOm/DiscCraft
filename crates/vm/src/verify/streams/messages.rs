//! M6.1734: the buffer and the times that the HRD parameters and messages of an H.264 stream say (H.264 C.1, C.3), checked
//! as the disc's check checks them ([`super::coded`]) before the stream goes on a disc: a build that puts a recording on a
//! Blu-ray as it is asks it whether the recording's own messages would be found wrong there, and writes DiscCraft's in
//! their place then (`disccraft_dvd`). The rules and what they allow are the disc's check's own, so what the build keeps
//! is what the check passes; it shares nothing with what writes the streams.

use super::super::{Out, Problem, Severity};
use super::avc::Avc;
use super::found::Found;

/// The access units of an H.264 stream with the times of the PES packets they will be in ([`H264Messages::take`]), and the
/// errors the disc's check finds in what their own HRD parameters and messages say of the buffer and the times
/// ([`H264Messages::errors`]).
#[derive(Default)]
pub struct H264Messages {
    avc: Avc,
}

impl H264Messages {
    /// The next access unit `unit` (Annex B, in the order they are decoded in), whose PES packet says `pts` and `dts`
    /// (90 kHz; the first one's may be any: what counts is how far the others are from it).
    pub fn take(&mut self, (pts, dts): (i64, i64), unit: &[u8]) {
        // (What it finds of the headers is the disc's check's to tell.)
        let mut unheard = Found::default();
        let _starts = self.avc.take((pts, dts), unit, &mut unheard);
    }

    /// The errors the disc's check finds in the buffer and the times (`buffer` and `timing`), each kind once with how many
    /// like it there are, as its report says them (the file empty). None when the stream's parameter sets say no buffer.
    /// M6.1773: and where the buffer its parameter sets say changes, which the check warns of (it counts the buffer on as
    /// H.264 C.1.1 does; the rate and the size it says before do not hold for the pictures behind): a build writes
    /// DiscCraft's one buffer in its place then, as it does in a title of recordings that say other ones (M6.1771).
    #[must_use]
    pub fn errors(&self) -> Vec<Problem> {
        let mut found = Found::default();
        let _lines = self.avc.check_buffer(&mut found);
        let mut out = Out::default();
        found.report("", &mut out);
        let mut problems = out.into_report(None).problems;
        problems.retain(|problem| problem.severity == Severity::Error);
        let mut changes = Found::default();
        self.avc.check_buffer_changes(&mut changes);
        let mut out = Out::default();
        changes.report("", &mut out);
        problems.extend(out.into_report(None).problems);
        problems
    }
}
