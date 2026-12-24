//! M6.1158: when the pictures of recordings that go on a Blu-ray as they are are decoded.
//!
//! A file says when a picture is shown, and it is decoded as many pictures earlier as the recording's order asks for. A
//! recording that says what buffer it needs says that too, picture by picture (`dpb_output_delay`), and the times of the
//! packets have to be the same (ITU-T H.222.0 2.4.3.7). x264 counts on two pictures waiting for others (a B picture that others
//! refer to), also in a recording where never more than one does: each of its pictures was decoded a picture later on the disc
//! than it says itself. M6.1356: and the other way round, NVIDIA's encoder in a transport stream that ffmpeg wrote, whose
//! packets have each picture decoded a picture sooner than its messages say: decoded later, when they say.

use disccraft_dvd::sei_times::{self, frames_sooner};

use super::chapter_gops::Part;
use super::hd::{HdReader, HdSource};

/// The parts of a title of `rate` with the pictures of its recordings, which go on the disc as they are, decoded when they say
/// themselves. A title with a recording that says nothing stays as it is. M6.1165: what is encoded says nothing: it is decoded
/// in time for the recording behind it ([`super::hd::join_hd_clips`]). M6.1361: how many frames sooner is told by
/// [`disccraft_dvd::sei_times`], as what a title takes of a file is told before the title is made; a recording whose
/// messages cannot be met stays as it is (they are written anew, or it is converted, where DiscCraft decides it).
pub(crate) fn as_they_say(mut parts: Vec<Part>, rate: (u32, u32)) -> Vec<Part> {
    let sooner = parts.iter().map(|part| match part.0 {
        HdSource::Encoded(_) => Some(Some(0)),
        _ => sooner(part, rate),
    });
    let Some(sooner) = sooner.collect::<Option<Vec<Option<i64>>>>() else {
        return parts;
    };
    for ((_, units), frames) in parts.iter_mut().zip(sooner) {
        let Some(frames) = frames else {
            continue;
        };
        for unit in units.iter_mut() {
            unit.dts = sei_times::moved(unit.dts, frames, rate).unwrap_or(unit.dts);
        }
    }
    parts
}

/// How many pictures sooner the pictures of `part` are decoded by their own messages (M6.1356: fewer than none, later):
/// [`frames_sooner`]. One whose messages DiscCraft writes in place of its own ([`HdSource::told`], M6.1349) is only decoded
/// sooner, as its buffer was found from its own times: else it stays as it is, as the messages it gets say the disc's times.
fn sooner((source, units): &Part, rate: (u32, u32)) -> Option<Option<i64>> {
    let reader = HdReader::of(vec![(0, 0, source.clone())], units);
    let times: Vec<(i64, i64)> = units.iter().map(|unit| (unit.dts, unit.pts)).collect();
    let said = sei_times::said(&times, rate, &mut |unit| reader.read_coded(unit).ok());
    frames_sooner(said, source.told().is_some())
}
