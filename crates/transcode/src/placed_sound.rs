//! Sound taken out of a transport stream ([`crate::ts_audio`]), played where the stream has it (M6.776).
//!
//! The frames taken out stand one after the other in their file. In the stream they do not always: recordings joined
//! end to end have a little too much or too little sound at each joint (a sound frame does not end where a picture
//! does), and packets lost on the way take sound with them. Played as it stands in the file, the sound would move away
//! from the picture with every joint and every loss. A [`Run`] is a stretch of frames that do follow each other;
//! between two runs there is silence, and one that starts before the one before it ends cuts that one short.

use std::sync::Arc;

use filmcraft_frame::AudioBuffer;
use filmcraft_media::{FrameRequest, MediaError, MediaInfo, MediaSource};
use filmcraft_time::Tick;

use crate::TICKS_PER_SECOND;

/// A stretch of sound frames that follow each other in the stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Run {
    /// When its first frame is heard (90 kHz, the stream's clock).
    pub(crate) at: i64,
    /// That frame's number in the file the sound was taken out into.
    pub(crate) frame: u64,
}

/// The runs of the sound frames that are heard at `times` (90 kHz, in the file's order; `None`: after the one before):
/// a new one where a frame is off from where the ones before it put it by more than half a frame (and a hundredth of a
/// second, as a clock may be a little uneven).
pub(crate) fn runs(times: &[Option<i64>], length: i64) -> Vec<Run> {
    // Frames of no known length follow each other.
    let allowed = if length > 0 {
        (length / 2).max(900)
    } else {
        i64::MAX
    };
    let mut runs: Vec<Run> = Vec::new();
    for (frame, time) in (0_u64..).zip(times) {
        let Some(at) = *time else {
            continue;
        };
        let follows = runs.last().is_some_and(|run| {
            let frames = i64::try_from(frame.saturating_sub(run.frame)).unwrap_or(i64::MAX);
            let due = run.at.saturating_add(length.saturating_mul(frames));
            at.saturating_sub(due).saturating_abs() <= allowed
        });
        if !follows {
            runs.push(Run { at, frame });
        }
    }
    runs
}

/// A run in the media reader's time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Place {
    /// When it starts, counted from the first picture (before it: negative).
    at: Tick,
    /// Where it starts and ends in the file.
    from: Tick,
    to: Tick,
}

/// The sound of the file `media` (its first stream), each run of it at its time.
pub(crate) struct PlacedSound {
    media: Arc<dyn MediaSource>,
    info: MediaInfo,
    channels: usize,
    places: Vec<Place>,
}

impl PlacedSound {
    /// `media`'s sound, `frames` frames of it in `runs`, counted from the time `first` (90 kHz); `None` without sound.
    pub(crate) fn new(
        media: Arc<dyn MediaSource>,
        runs: &[Run],
        frames: u64,
        first: i64,
    ) -> Option<Self> {
        let mut info = media.info().clone();
        info.video = None;
        info.audio_streams.truncate(1);
        let channels = usize::try_from(info.audio_streams.first()?.channels).ok()?;
        let length = i128::from(info.duration.0.max(0));
        let frames = i128::from(frames.max(1));
        let place = |frame: u64| {
            Tick(i64::try_from(length * i128::from(frame).min(frames) / frames).unwrap_or(i64::MAX))
        };
        let per_90k = TICKS_PER_SECOND / 90_000;
        let places: Vec<Place> = runs
            .iter()
            .enumerate()
            .map(|(number, run)| Place {
                at: Tick(run.at.saturating_sub(first).saturating_mul(per_90k)),
                from: place(run.frame),
                to: runs
                    .get(number.saturating_add(1))
                    .map_or(info.duration, |next| place(next.frame)),
            })
            .collect();
        // It ends where its last run does.
        info.duration = places.last().map_or(Tick(0), |last| {
            let length = last.to.0.saturating_sub(last.from.0);
            Tick(last.at.0.saturating_add(length).max(0))
        });
        Some(Self {
            media,
            info,
            channels,
            places,
        })
    }
}

/// The sample frame at `time`, `rate` of them a second.
fn sample(time: Tick, rate: u32) -> i64 {
    let ticks = i128::from(TICKS_PER_SECOND);
    i64::try_from((i128::from(time.0) * i128::from(rate) + ticks / 2).div_euclid(ticks))
        .unwrap_or(i64::MAX)
}

/// The parts of the sample frames `start..end` that the runs `places` (in order) fill: for each the first one, the
/// first after it, and where in the file the first one is.
fn parts(
    places: &[Place],
    (start, end): (i64, i64),
    rate: u32,
) -> impl Iterator<Item = (i64, i64, i64)> {
    let before = places
        .partition_point(|place| sample(place.at, rate) <= start)
        .saturating_sub(1);
    places
        .iter()
        .enumerate()
        .skip(before)
        .map_while(move |(number, place)| {
            let at = sample(place.at, rate);
            (at < end).then(|| {
                let next = places
                    .get(number.saturating_add(1))
                    .map_or(i64::MAX, |next| sample(next.at, rate));
                let from = sample(place.from, rate);
                let length = sample(place.to, rate).saturating_sub(from);
                let first = at.max(start);
                let last = at.saturating_add(length).min(next).min(end);
                (first, last, from.saturating_add(first.saturating_sub(at)))
            })
        })
        .filter(|(first, last, _)| first < last)
}

impl MediaSource for PlacedSound {
    fn info(&self) -> &MediaInfo {
        &self.info
    }

    fn video_frame(
        &self,
        _req: FrameRequest,
    ) -> Result<Arc<filmcraft_frame::VideoFrame>, MediaError> {
        Err(MediaError::NoStream("video"))
    }

    fn audio(
        &self,
        start: i64,
        frames: usize,
        sample_rate: u32,
    ) -> Result<AudioBuffer, MediaError> {
        let mut sound = AudioBuffer::silence(sample_rate, self.channels, frames);
        let end = start.saturating_add(i64::try_from(frames).unwrap_or(i64::MAX));
        for (first, last, from) in parts(&self.places, (start, end), sample_rate) {
            let length = usize::try_from(last.saturating_sub(first)).unwrap_or(0);
            let read = self.media.audio_stream(0, from, length, sample_rate)?;
            let at = usize::try_from(first.saturating_sub(start)).unwrap_or(0);
            for (out, samples) in sound.channels.iter_mut().zip(&read.channels) {
                for (out, sample) in out.iter_mut().skip(at).zip(samples.iter().take(length)) {
                    *out = *sample;
                }
            }
        }
        Ok(sound)
    }
}

#[cfg(test)]
mod tests {
    use super::{Place, Run, parts, runs};
    use crate::TICKS_PER_SECOND;
    use filmcraft_time::Tick;

    fn times(of: &[i64]) -> Vec<Option<i64>> {
        of.iter().copied().map(Some).collect()
    }

    /// Sound frames of 32 ms.
    #[test]
    fn runs_start_where_frames_do_not_follow() {
        let even: Vec<i64> = (0..10).map(|frame| 500 + frame * 2880).collect();
        assert_eq!(runs(&times(&even), 2880), [Run { at: 500, frame: 0 }]);
        // A clock a little uneven, a frame without a time, and nothing.
        let uneven: Vec<Option<i64>> = (0..10)
            .map(|frame| (frame != 4).then_some(500 + frame * 2880 + frame % 3 * 400))
            .collect();
        assert_eq!(runs(&uneven, 2880), [Run { at: 500, frame: 0 }]);
        assert_eq!(runs(&[], 2880), []);
        assert_eq!(runs(&times(&[0, 90_000]), 0), [Run { at: 0, frame: 0 }]);
        // Two frames lost, then one that starts 20 ms before the one before it ends.
        let broken: Vec<i64> = (0..3)
            .map(|frame| frame * 2880)
            .chain((5..8).map(|frame| frame * 2880))
            .chain((0..2).map(|frame| 8 * 2880 - 1800 + frame * 2880))
            .collect();
        assert_eq!(
            runs(&times(&broken), 2880),
            [
                Run { at: 0, frame: 0 },
                Run {
                    at: 5 * 2880,
                    frame: 3
                },
                Run {
                    at: 8 * 2880 - 1800,
                    frame: 6
                },
            ]
        );
    }

    #[test]
    fn runs_are_read_at_their_times() {
        let second = |seconds: i64| Tick(seconds * TICKS_PER_SECOND);
        // Ten samples a second: the file's seconds 0 to 2 at 1, 2 to 5 at 4 (a second of silence before it) and 5 to 6
        // at 6 (the one before it is cut by a second).
        let places = [(1, 0, 2), (4, 2, 5), (6, 5, 6)].map(|(at, from, to)| Place {
            at: second(at),
            from: second(from),
            to: second(to),
        });
        let read = |start, end| parts(&places, (start, end), 10).collect::<Vec<_>>();
        assert_eq!(read(0, 100), [(10, 30, 0), (40, 60, 20), (60, 70, 50)]);
        assert_eq!(read(0, 10), []);
        assert_eq!(read(15, 18), [(15, 18, 5)]);
        assert_eq!(read(25, 45), [(25, 30, 15), (40, 45, 20)]);
        assert_eq!(read(30, 40), []);
        assert_eq!(read(58, 62), [(58, 60, 38), (60, 62, 50)]);
        assert_eq!(read(70, 80), []);
        // Sound that starts before the first picture.
        let early = [Place {
            at: Tick(-TICKS_PER_SECOND / 2),
            from: second(0),
            to: second(2),
        }];
        assert_eq!(parts(&early, (0, 20), 10).collect::<Vec<_>>(), [(0, 15, 5)]);
    }
}
