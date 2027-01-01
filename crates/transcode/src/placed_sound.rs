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

/// How long the sound frames of a stream are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FrameLength {
    /// The samples of one, and how many there are a second (M6.854: at 44.1 kHz a frame is no whole number of the
    /// clock's ticks, so frames counted in those move away from their times).
    pub(crate) samples: i64,
    pub(crate) rate: i64,
}

impl FrameLength {
    /// Frames of `ticks` of the clock (90 kHz; 0: not known).
    pub(crate) fn of_ticks(ticks: i64) -> Self {
        Self {
            samples: ticks.max(0),
            rate: 90_000,
        }
    }

    /// How long `frames` of them last (90 kHz).
    pub(crate) fn ticks(self, frames: i64) -> i64 {
        let rate = i128::from(self.rate.max(1));
        let ticks = i128::from(self.samples) * i128::from(frames) * 90_000;
        i64::try_from((ticks + rate / 2).div_euclid(rate)).unwrap_or(i64::MAX)
    }
}

/// The runs of the sound frames that are heard at `times` (90 kHz, in the file's order; `None`: after the one before):
/// a new one where a frame is off from where the ones before it put it by more than half a frame (and a hundredth of a
/// second, as a clock may be a little uneven).
///
/// M6.854: only when none of the frames of a second from there on is where those before put it. Some programs write
/// times that are up to 60 ms off in turn, of sound that has no gap (an MPEG-1 program stream of ffmpeg's, for one): a tenth of it and
/// more was cut or silent. Near the end, where too few are left to tell, such times are left as they are. (A disc that
/// gets the sound as it is goes by the same rule: M6.826, `in_time` in disccraft-dvd's `demux`.)
pub(crate) fn runs(times: &[Option<i64>], length: FrameLength) -> Vec<Run> {
    agreed_runs(times, length, (a_second_of(length), allowed(length)))
}

/// How many frames there are in a second.
fn a_second_of(length: FrameLength) -> usize {
    let ticks = length.ticks(1).max(1);
    usize::try_from((90_000 + ticks - 1) / ticks).unwrap_or(usize::MAX)
}

/// M6.1110: [`runs`] for frames that a disc gets as they are, each at the nearest place there is for it. A new run also
/// starts where the frames from there on are all off by the same, however little (a recording joined to another by copying):
/// they were put where those before them had them, and then to the place nearest to that, up to a frame from their time in
/// all.
pub(crate) fn close_runs(times: &[Option<i64>], length: FrameLength) -> Vec<Run> {
    /// How many frames are looked at, and how many of them have to say a time: of those that are left there, where a
    /// recording is shorter than that; and in sound whose times waver.
    const AHEAD: usize = 32;
    const TIMED: usize = 3;
    /// The fewest frames of a recording between others.
    const ALIKE: usize = 8;
    let place = |frame: u64| usize::try_from(frame).unwrap_or(usize::MAX);
    // How much later than where `run` puts it the frame `number` is heard, if it says so.
    let off = |run: &Run, number: usize| {
        let since = i64::try_from(number.saturating_sub(place(run.frame))).unwrap_or(i64::MAX);
        let time = times.get(number).copied().flatten()?;
        Some(time.saturating_sub(run.at.saturating_add(length.ticks(since))))
    };
    let runs = runs(times, length);
    let ends = runs.iter().skip(1).map(|next| place(next.frame));
    let ends = ends.chain([times.len()]);
    let mut close: Vec<Run> = Vec::with_capacity(runs.len());
    for (wide, end) in runs.iter().zip(ends) {
        let mut run = *wide;
        close.push(run);
        let mut wavers = false;
        for frame in place(wide.frame)..end {
            let Some(first) = off(&run, frame).filter(|off| off.saturating_abs() > SAME) else {
                continue;
            };
            let ahead = frame..frame.saturating_add(AHEAD).min(end);
            let is_same = |number: &usize| {
                let off = off(&run, *number);
                off.is_none_or(|off| off.saturating_sub(first).saturating_abs() <= SAME)
            };
            let alike = ahead.clone().take_while(is_same).count();
            let timed = ahead.take(alike).filter_map(|number| off(&run, number));
            let is_enough = if frame.saturating_add(alike) == end {
                !wavers
            } else {
                alike == AHEAD || (!wavers && alike >= ALIKE)
            };
            // (Off by more, and yet no run of its own: such times waver.)
            let is_near = |off: i64| off.saturating_abs() <= allowed(length);
            if is_enough && timed.count() >= TIMED && off(wide, frame).is_some_and(is_near) {
                let since = i64::try_from(frame.saturating_sub(place(run.frame)));
                let since = length.ticks(since.unwrap_or(i64::MAX));
                run = Run {
                    at: run.at.saturating_add(since).saturating_add(first),
                    frame: u64::try_from(frame).unwrap_or(u64::MAX),
                };
                close.push(run);
            } else {
                wavers = true;
            }
        }
    }
    close
}

/// How far apart (90 kHz: 2 ms) times are the same: some files round them to a millisecond.
const SAME: i64 = 180;

/// M6.1203: `runs` ([`close_runs`]) of frames read from the middle of their stream, the first one at the place of a frame
/// counted from `first` (90 kHz: when the stream's first frame is heard) that is the nearest to where its frames are on average,
/// when their times waver (a quarter of them or more are off from where it puts them). Such a run was where the first frame
/// read says, and the times of an MPEG-1 program stream of ffmpeg's are up to 40 ms off in turn: the sound of a clip trimmed
/// there was that much early or late, by where its part started. (Read from the start, the run is at that first frame.)
///
/// M6.1295: where the times of the frames at the stream's start (`head`: when each of them is heard, `None`: after the one
/// before) waver too, the run's average is taken as far from where its frames are as theirs is from the frames counted from
/// `first`. When that puts the run off the frames counted from `first` by more than both averages may be unsure of, the stream has
/// a step between (a recording joined to another, whose sound does not end on a frame) and the run is there, on the frames after
/// the step: it was put on the frames counted from `first` too, up to half a frame (16 ms of Dolby Digital) off. Only when both
/// parts are of [`LONG`] seconds and more: the average of a few seconds of such times is up to 8 ms off. `head` is asked only
/// then.
pub(crate) fn counted_from(
    first: i64,
    mut runs: Vec<Run>,
    times: &[Option<i64>],
    length: FrameLength,
    head: impl FnOnce() -> Vec<Option<i64>>,
) -> Vec<Run> {
    let end = runs.get(1).map_or(times.len(), |next| {
        usize::try_from(next.frame).unwrap_or(usize::MAX)
    });
    let Some(run) = runs.first_mut() else {
        return runs;
    };
    let start = usize::try_from(run.frame).unwrap_or(usize::MAX);
    let offs = offsets(times.get(start..end).unwrap_or_default(), run.at, length);
    let Some(here) = Wavering::of(&offs, length) else {
        return runs;
    };
    let average = run.at.saturating_add(here.mean);
    let usual = here.unsure.and_then(|unsure| {
        let at_start = at_start(first, &head(), length)?;
        Some((at_start, unsure))
    });
    let Some((at_start, unsure)) = usual else {
        run.at = counted(first, average, length);
        return runs;
    };
    let at = average.saturating_sub(at_start.mean);
    let on_count = counted(first, at, length);
    let off = i128::from(at.saturating_sub(on_count));
    // (More than four times as far as the two averages are unsure.)
    let doubt = at_start.unsure.unwrap_or(i128::MAX).saturating_add(unsure);
    let is_step = off.saturating_abs() > i128::from(SAME)
        && off.saturating_mul(off) > doubt.saturating_mul(16);
    run.at = if is_step { at } else { on_count };
    runs
}

/// The place of a frame counted from `first` (90 kHz) that is the nearest to `at`.
fn counted(first: i64, at: i64, length: FrameLength) -> i64 {
    let frame = length.ticks(1).max(1);
    let since = at
        .saturating_sub(first)
        .saturating_add(frame / 2)
        .div_euclid(frame);
    first.saturating_add(length.ticks(since))
}

/// How much later than counted from `at` each frame of `times` that says its time is heard, beside its number there.
fn offsets(times: &[Option<i64>], at: i64, length: FrameLength) -> Vec<(usize, i64)> {
    let frames = times.iter().zip(0_i64..).enumerate();
    frames
        .filter_map(|(number, (time, since))| {
            let off = time
                .as_ref()?
                .saturating_sub(at.saturating_add(length.ticks(since)));
            Some((number, off))
        })
        .collect()
}

/// M6.1295: the least number of seconds of frames whose times waver that tell where they are on average, beside a step.
const LONG: usize = 8;

/// The times of a stretch of frames that waver: how much later than counted they are heard on average, and how unsure that is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Wavering {
    /// The mean of how much later (90 kHz) each is, without the earliest and the latest eighth (of which a time that is off
    /// once is one).
    mean: i64,
    /// The square of how far that mean may be from where they are, from the means of each second of them (the times of a
    /// program stream of ffmpeg's are early for seconds and late for seconds); `None` with fewer than [`LONG`] seconds.
    unsure: Option<i128>,
}

impl Wavering {
    /// Of the frames of `offs` (each how much later than counted, beside its number), when a quarter of them or more are off by
    /// more than [`SAME`].
    fn of(offs: &[(usize, i64)], length: FrameLength) -> Option<Self> {
        let wavers = offs.iter().filter(|(_, off)| off.saturating_abs() > SAME);
        if offs.is_empty() || wavers.count().saturating_mul(4) < offs.len() {
            return None;
        }
        let mut sorted: Vec<i64> = offs.iter().map(|(_, off)| *off).collect();
        sorted.sort_unstable();
        let eighth = sorted.len() / 8;
        let kept = sorted
            .get(eighth..sorted.len().saturating_sub(eighth))
            .unwrap_or_default();
        let (&low, &high) = (kept.first()?, kept.last()?);
        let mean = mean_of(kept.iter().copied())?;
        let second = a_second_of(length).max(1);
        let mut seconds = std::collections::BTreeMap::<usize, Vec<i64>>::new();
        for (number, off) in offs.iter().filter(|(_, off)| (low..=high).contains(off)) {
            seconds.entry(number / second).or_default().push(*off);
        }
        let means: Vec<i64> = seconds
            .into_values()
            .filter_map(|offs| mean_of(offs.into_iter()))
            .collect();
        Some(Self {
            mean,
            unsure: (means.len() >= LONG).then(|| unsure(&means)).flatten(),
        })
    }
}

/// The mean of `values` (rounded down); `None` without any.
fn mean_of(values: impl Iterator<Item = i64>) -> Option<i64> {
    let (sum, count) = values.fold((0_i128, 0_i128), |(sum, count), value| {
        (
            sum.saturating_add(i128::from(value)),
            count.saturating_add(1),
        )
    });
    i64::try_from(sum.checked_div_euclid(count)?).ok()
}

/// The square of the standard error of the mean of `means` (at least two).
fn unsure(means: &[i64]) -> Option<i128> {
    let count = i128::try_from(means.len()).ok()?;
    let mean = i128::from(mean_of(means.iter().copied())?);
    let squares = means.iter().map(|value| {
        let apart = i128::from(*value).saturating_sub(mean);
        apart.saturating_mul(apart)
    });
    let squares = squares.fold(0_i128, i128::saturating_add);
    squares.checked_div(count.saturating_sub(1).saturating_mul(count))
}

/// M6.1295: the times of the frames at a stream's start (`head`; `None`: after the one before), of its first run: how much later
/// than counted from `first` (90 kHz) they are heard on average, when they waver and are of [`LONG`] seconds and more.
fn at_start(first: i64, head: &[Option<i64>], length: FrameLength) -> Option<Wavering> {
    let end = runs(head, length).get(1).map_or(head.len(), |next| {
        usize::try_from(next.frame).unwrap_or(usize::MAX)
    });
    let offs = offsets(head.get(..end).unwrap_or_default(), first, length);
    Wavering::of(&offs, length).filter(|head| head.unsure.is_some())
}

/// How far (90 kHz) a frame may be from where those before it put it: half of one, and a hundredth of a second.
fn allowed(length: FrameLength) -> i64 {
    // Frames of no known length follow each other.
    if length.samples > 0 {
        (length.ticks(1) / 2).max(900)
    } else {
        i64::MAX
    }
}

/// The runs a new one of which starts wherever a frame is off: [`runs`] before M6.854, and how the media reader plays a
/// stream.
pub(crate) fn strict_runs(times: &[Option<i64>], length: FrameLength) -> Vec<Run> {
    agreed_runs(times, length, (1, allowed(length)))
}

/// The runs that start where none of the `agreeing` frames from there on is where the ones before put it, but for `allowed`
/// (90 kHz).
fn agreed_runs(
    times: &[Option<i64>],
    length: FrameLength,
    (agreeing, allowed): (usize, i64),
) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    let mut wavers = false;
    for (frame, time) in times.iter().enumerate() {
        let Some(mut at) = *time else {
            continue;
        };
        if let Some(run) = runs.last() {
            // How much later than where its run puts it the frame `number` is heard.
            let off = |number: usize, time: i64| {
                let frames = u64::try_from(number).unwrap_or(u64::MAX);
                let frames = i64::try_from(frames.saturating_sub(run.frame)).unwrap_or(i64::MAX);
                time.saturating_sub(run.at.saturating_add(length.ticks(frames)))
            };
            let first = off(frame, at);
            if first.saturating_abs() <= allowed {
                continue;
            }
            let ahead = times.get(frame..).unwrap_or_default();
            // How much of it each of those is off too (negative: the other way).
            let (mut least, mut returns) = (i64::MAX, false);
            for (number, time) in (frame..).zip(ahead).take(agreeing) {
                if let Some(time) = *time {
                    let off = off(number, time);
                    returns |= off.saturating_abs() <= allowed;
                    least = least.min(off.saturating_mul(first.signum()));
                }
            }
            // Where it was a second ago; frames off both ways by more are two gaps, unless the times waver anyway.
            if returns || (wavers && least <= allowed) {
                wavers = true;
                continue;
            }
            if wavers {
                if ahead.len() < agreeing {
                    continue;
                }
                at = at.saturating_sub(first.saturating_sub(least.saturating_mul(first.signum())));
            }
        }
        runs.push(Run {
            at,
            frame: u64::try_from(frame).unwrap_or(u64::MAX),
        });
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

/// The sound of the file `media` (its stream `stream`), each run of it at its time.
pub(crate) struct PlacedSound {
    media: Arc<dyn MediaSource>,
    stream: usize,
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
        let length = i128::from(media.info().duration.0.max(0));
        let frames = i128::from(frames.max(1));
        let place = |frame: u64| {
            Tick(i64::try_from(length * i128::from(frame).min(frames) / frames).unwrap_or(i64::MAX))
        };
        Self::placed_at(media, runs, place, first)
    }

    /// M6.1776: [`PlacedSound::new`] of sound whose frames are not all of one length in `media` (Dolby Digital that goes to
    /// 44.1 kHz on the way): frame number `frame` of the file starts at `place(frame)` of it.
    pub(crate) fn placed_at(
        media: Arc<dyn MediaSource>,
        runs: &[Run],
        place: impl Fn(u64) -> Tick,
        first: i64,
    ) -> Option<Self> {
        let mut info = media.info().clone();
        info.video = None;
        info.audio_streams.truncate(1);
        let channels = usize::try_from(info.audio_streams.first()?.channels).ok()?;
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
        info.duration = end_of(&places);
        Some(Self {
            media,
            stream: 0,
            info,
            channels,
            places,
        })
    }

    /// M6.1130: the sound stream `stream` of `media`, which plays its samples one after the other from where the first one
    /// is, whatever their times say (LPCM in a stream): each run of `sound` at its time, counted from the time `first`
    /// (90 kHz). `None` without such a stream.
    pub(crate) fn of_samples(
        media: Arc<dyn MediaSource>,
        stream: usize,
        sound: &SampleRuns,
        first: i64,
    ) -> Option<Self> {
        let mut info = media.info().clone();
        info.video = None;
        info.audio_streams = vec![info.audio_streams.get(stream)?.clone()];
        let channels = usize::try_from(info.audio_streams.first()?.channels).ok()?;
        let per_90k = TICKS_PER_SECOND / 90_000;
        let at = |run: &Run| run.at.saturating_sub(first).saturating_mul(per_90k);
        let rate = i128::from(sound.rate.max(1));
        // How long the samples before number `sample` last.
        let length = |sample: u64| {
            let ticks = i128::from(sample).saturating_mul(i128::from(TICKS_PER_SECOND)) / rate;
            i64::try_from(ticks).unwrap_or(i64::MAX)
        };
        let begins = sound.runs.first()?;
        let begins = at(begins).saturating_sub(length(begins.frame));
        let place = |sample: u64| Tick(begins.saturating_add(length(sample)));
        let places: Vec<Place> = sound
            .runs
            .iter()
            .enumerate()
            .map(|(number, run)| Place {
                at: Tick(at(run)),
                from: place(run.frame),
                to: place(
                    sound
                        .runs
                        .get(number.saturating_add(1))
                        .map_or(sound.samples, |next| next.frame),
                ),
            })
            .collect();
        info.duration = end_of(&places);
        Some(Self {
            media,
            stream,
            info,
            channels,
            places,
        })
    }
}

/// Sound ends where its last run does.
fn end_of(places: &[Place]) -> Tick {
    places.last().map_or(Tick(0), |last| {
        let length = last.to.0.saturating_sub(last.from.0);
        Tick(last.at.0.saturating_add(length).max(0))
    })
}

/// M6.1130: LPCM in runs: the number of a run's first sample (of each channel) is its `frame`.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct SampleRuns {
    pub(crate) runs: Vec<Run>,
    /// How many samples there are, and how many a second.
    pub(crate) samples: u64,
    pub(crate) rate: u32,
}

impl SampleRuns {
    /// The runs of packets that have so many bits each and are heard at such a time (90 kHz; `None`: after the one before),
    /// of LPCM with `frame` bits a sample of all channels and `rate` samples a second. The packets may be of any length. The
    /// time of one may be that of any sample in it (ffmpeg's, when it copies a DVD's, moves slowly from the first to the last
    /// and back), so a new run starts where a second of them are off by more than a packet.
    pub(crate) fn of(
        packets: impl Iterator<Item = (u64, Option<i64>)>,
        frame: u64,
        rate: u32,
    ) -> Option<Self> {
        /// How uneven a clock may be beside that (90 kHz: 2 ms; a DVD's times are those of 80 samples).
        const UNEVEN: i64 = 180;
        if frame == 0 || rate == 0 {
            return None;
        }
        let mut bits = 0_u64;
        // The sample each packet starts with, and when it is heard.
        let packets: Vec<(u64, Option<i64>)> = packets
            .map(|(length, time)| {
                let sample = bits / frame;
                bits = bits.saturating_add(length);
                (sample, time)
            })
            .collect();
        let samples = bits / frame;
        let ticks = |sample: u64| {
            let ticks = u128::from(sample) * 90_000 / u128::from(rate);
            i64::try_from(ticks).unwrap_or(i64::MAX)
        };
        // As if they were all of one length.
        let count = i64::try_from(packets.len().max(1)).unwrap_or(i64::MAX);
        let length = FrameLength::of_ticks((ticks(samples) / count).max(1));
        let even: Vec<Option<i64>> = (0_i64..)
            .zip(&packets)
            .map(|(number, (sample, time))| {
                let before = length.ticks(number).saturating_sub(ticks(*sample));
                Some((*time)?.saturating_add(before))
            })
            .collect();
        let allowed = allowed(length).max(length.ticks(1).saturating_add(UNEVEN));
        let runs = agreed_runs(&even, length, (a_second_of(length), allowed))
            .into_iter()
            .filter_map(|run| {
                let (sample, _) = packets.get(usize::try_from(run.frame).ok()?)?;
                let number = i64::try_from(run.frame).ok()?;
                let before = length.ticks(number).saturating_sub(ticks(*sample));
                Some(Run {
                    at: run.at.saturating_sub(before),
                    frame: *sample,
                })
            })
            .collect();
        Some(Self {
            runs,
            samples,
            rate,
        })
    }
}

/// A file some of whose sound streams are played where they are placed, and all else as the media reader reads it
/// (M6.854).
struct Steadied {
    media: Arc<dyn MediaSource>,
    info: MediaInfo,
    sounds: Vec<Option<PlacedSound>>,
}

/// `media` with those of its sound streams that `sounds` holds played from there; `media` itself when it holds none.
pub(crate) fn steadied(
    media: Arc<dyn MediaSource>,
    sounds: Vec<Option<PlacedSound>>,
) -> Arc<dyn MediaSource> {
    if sounds.iter().all(Option::is_none) {
        return media;
    }
    let mut info = media.info().clone();
    for (stream, sound) in info.audio_streams.iter_mut().zip(&sounds) {
        if let Some(own) = sound
            .as_ref()
            .and_then(|sound| sound.info.audio_streams.first())
        {
            stream.channels = own.channels;
        }
    }
    Arc::new(Steadied {
        media,
        info,
        sounds,
    })
}

impl MediaSource for Steadied {
    fn info(&self) -> &MediaInfo {
        &self.info
    }

    fn video_frame(
        &self,
        req: FrameRequest,
    ) -> Result<Arc<filmcraft_frame::VideoFrame>, MediaError> {
        self.media.video_frame(req)
    }

    fn audio(
        &self,
        start: i64,
        frames: usize,
        sample_rate: u32,
    ) -> Result<AudioBuffer, MediaError> {
        match self.sounds.first() {
            Some(Some(sound)) => sound.audio(start, frames, sample_rate),
            _ => self.media.audio(start, frames, sample_rate),
        }
    }

    fn audio_stream(
        &self,
        stream: usize,
        start: i64,
        frames: usize,
        sample_rate: u32,
    ) -> Result<AudioBuffer, MediaError> {
        match self.sounds.get(stream) {
            Some(Some(sound)) => sound.audio(start, frames, sample_rate),
            _ => self.media.audio_stream(stream, start, frames, sample_rate),
        }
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
            let read = self
                .media
                .audio_stream(self.stream, from, length, sample_rate)?;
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
    use super::{
        FrameLength, Place, Run, SampleRuns, close_runs, counted_from, parts, runs, strict_runs,
    };
    use crate::TICKS_PER_SECOND;
    use filmcraft_time::Tick;

    fn times(of: &[i64]) -> Vec<Option<i64>> {
        of.iter().copied().map(Some).collect()
    }

    /// Ten minutes of AAC at 44.1 kHz (a frame is 2 089.8 ticks of the clock) are one run; with frames a whole number of
    /// ticks long, a new one starts every half a minute.
    #[test]
    fn frames_of_a_broken_number_of_ticks_follow_each_other() {
        let exact = FrameLength {
            samples: 1_024,
            rate: 44_100,
        };
        let even: Vec<i64> = (0..26_000).map(|frame| 500 + exact.ticks(frame)).collect();
        assert_eq!(runs(&times(&even), exact), [Run { at: 500, frame: 0 }]);
        assert!(runs(&times(&even), FrameLength::of_ticks(2_089)).len() > 15);
    }

    /// Sound frames of 32 ms.
    #[test]
    fn runs_start_where_frames_do_not_follow() {
        let length = FrameLength::of_ticks(2880);
        let even: Vec<i64> = (0..10).map(|frame| 500 + frame * 2880).collect();
        assert_eq!(runs(&times(&even), length), [Run { at: 500, frame: 0 }]);
        // A clock a little uneven, a frame without a time, and nothing.
        let uneven: Vec<Option<i64>> = (0..10)
            .map(|frame| (frame != 4).then_some(500 + frame * 2880 + frame % 3 * 400))
            .collect();
        assert_eq!(runs(&uneven, length), [Run { at: 500, frame: 0 }]);
        assert_eq!(runs(&[], length), []);
        assert_eq!(
            runs(&times(&[0, 90_000]), FrameLength::of_ticks(0)),
            [Run { at: 0, frame: 0 }]
        );
        // Two frames lost, then one that starts 20 ms before the one before it ends.
        let broken: Vec<i64> = (0..3)
            .map(|frame| frame * 2880)
            .chain((5..8).map(|frame| frame * 2880))
            .chain((0..2).map(|frame| 8 * 2880 - 1800 + frame * 2880))
            .collect();
        assert_eq!(
            runs(&times(&broken), length),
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

    /// M6.1130: LPCM is in packets of any length: what comes after a pause, after an overlap and after a lost packet starts at
    /// its time, and a packet whose time is a few samples off or missing goes on where the one before it ends.
    #[test]
    fn samples_are_placed_by_the_times_of_their_packets() {
        // 16-bit stereo; a recording is 100 packets of 502 and 503 samples in turn.
        let samples = |packet: i64| 502 + packet % 2;
        let recording = |start: i64| {
            let mut time = start * 15;
            (0..100_i64).map(move |packet| {
                let at = time / 8;
                time += samples(packet) * 15;
                let stated = (packet % 7 != 3).then_some(at + packet % 3 * 40);
                (u64::try_from(samples(packet) * 32).unwrap(), stated)
            })
        };
        // (In samples.) A pause of two seconds, an overlap of 20 ms, and one of 5 ms, which is too little to tell.
        let third = 2 * 50_250 + 96_000 - 960;
        let starts = [0, 50_250 + 96_000, third, third + 50_250 - 240];
        let packets = || starts.into_iter().flat_map(recording);
        let sound = SampleRuns::of(packets(), 32, 48_000).unwrap();
        assert_eq!((sound.samples, sound.rate), (4 * 50_250, 48_000));
        let expected: Vec<Run> = (0..3)
            .zip(starts)
            .map(|(number, start)| Run {
                at: start * 15 / 8,
                frame: number * 50_250,
            })
            .collect();
        assert_eq!(sound.runs, expected);
        // Two packets lost in the middle of the first one.
        let lossy = packets().enumerate();
        let lossy = lossy.filter(|(number, _)| !(40..42).contains(number));
        let sound = SampleRuns::of(lossy.map(|(_, packet)| packet), 32, 48_000).unwrap();
        assert_eq!(sound.runs.len(), 4);
        assert_eq!(sound.runs.get(1).unwrap().frame, 40 * 502 + 20);
        assert_eq!(SampleRuns::of(packets(), 0, 48_000), None);
        assert_eq!(
            SampleRuns::of(std::iter::empty(), 32, 48_000).unwrap().runs,
            []
        );
    }

    /// M6.1110: sound that goes on a little early or late from a place on (a recording joined to another) is put there, whose
    /// times are rounded to milliseconds too; times that waver leave it whole.
    #[test]
    fn a_small_step_is_kept_to() {
        let length = FrameLength::of_ticks(2880);
        for step in [-1300_i64, 900] {
            let exact = |frame: i64| frame * 2880 + if frame < 100 { 0 } else { step };
            let rounded = |frame: i64| (exact(frame) + 45).div_euclid(90) * 90;
            for (rounds, time) in [(false, &exact as &dyn Fn(i64) -> i64), (true, &rounded)] {
                let times: Vec<Option<i64>> = (0..200).map(|frame| Some(time(frame))).collect();
                assert_eq!(runs(&times, length).len(), 1);
                let close = close_runs(&times, length);
                let places: Vec<u64> = close.iter().map(|run| run.frame).collect();
                assert_eq!(places, [0, 100], "{step}, {rounds}");
                assert_eq!(close.last().unwrap().at, time(100));
                // (And where not every frame says its time.)
                let some: Vec<Option<i64>> = (0..200)
                    .map(|frame| (frame % 7 == 2 || frame == 0).then(|| time(frame)))
                    .collect();
                let close = close_runs(&some, length);
                assert_eq!(close.len(), 2, "{step}, {rounds}");
            }
        }
        // Recordings of 12 frames, early and late in turn, and a last one of 4.
        let turn = |turns: &[i64], frame: i64, each: i64| {
            let turn = frame / each % i64::try_from(turns.len()).unwrap();
            frame * 2880 + turns.get(usize::try_from(turn).unwrap()).unwrap()
        };
        let time = |frame: i64| turn(&[0, 1300, -1300], frame, 12);
        let times: Vec<Option<i64>> = (0..100).map(|frame| Some(time(frame))).collect();
        let close = close_runs(&times, length);
        let expected: Vec<Run> = (0..9)
            .map(|number| Run {
                at: time(number * 12),
                frame: u64::try_from(number).unwrap() * 12,
            })
            .collect();
        assert_eq!(close, expected);
        let waver = [0, -1200, 2100, -3600, 900, 1800, -2400];
        let times: Vec<Option<i64>> = (0..400).map(|frame| Some(turn(&waver, frame, 1))).collect();
        assert_eq!(close_runs(&times, length), runs(&times, length));
    }

    /// M6.854: times that waver by up to 60 ms (an MPEG-1 program stream of ffmpeg's) leave sound without a gap alone; one
    /// where three frames are missing is where they are, though the times waver on.
    #[test]
    fn times_that_waver_are_no_gaps() {
        let length = FrameLength::of_ticks(2880);
        let waver = [0, -1200, 2100, -3600, 900, 1800, -2400];
        let off = |frame: i64| {
            let number = usize::try_from(frame).unwrap() % waver.len();
            waver.get(number).copied().unwrap()
        };
        let even: Vec<i64> = (0..300)
            .map(|frame| 9000 + frame * 2880 + off(frame))
            .collect();
        assert_eq!(runs(&times(&even), length), [Run { at: 9000, frame: 0 }]);
        assert!(strict_runs(&times(&even), length).len() > 100);
        let lossy: Vec<i64> = (0..100)
            .chain(103..300)
            .map(|frame| 9000 + frame * 2880 + off(frame))
            .collect();
        let found = runs(&times(&lossy), length);
        let [_, after] = found.as_slice() else {
            panic!("{found:?}");
        };
        assert!((99..=101).contains(&after.frame), "{found:?}");
        // Within half a frame and the waver of where they are.
        let due = 9000 + (i64::try_from(after.frame).unwrap() + 3) * 2880;
        assert!((after.at - due).abs() <= 3600, "{found:?}");
        // Steady times again, whose last frames are too few to tell.
        let end: Vec<i64> = (0..40)
            .map(|frame| frame * 2880)
            .chain([41 * 2880 + 1800])
            .collect();
        assert_eq!(runs(&times(&end), length).len(), 2);
    }

    /// M6.1203: frames read from the middle of a stream whose times waver are where frames counted from its first one are,
    /// whichever of them is read first; frames whose times do not waver stay where they say, on a step of their own too.
    #[test]
    fn a_wavering_middle_is_counted_from_the_start() {
        let length = FrameLength::of_ticks(2880);
        // (ms: 0, 16, -8, 24, 8, -16, 32, 8, 0, 16) in turn, of every second or third frame, as in a program stream.
        let waver = [0, 1440, -720, 2160, 720, -1440, 2880, 720, 0, 1440];
        let said = |frame: i64| {
            let turn = usize::try_from(frame).unwrap() % waver.len();
            [0, 2]
                .contains(&(frame % 5))
                .then(|| frame * 2880 + waver.get(turn).copied().unwrap())
        };
        let first = said(0).unwrap();
        // (M6.1295: with those of the stream's start, which waver alike, too: there is no step between.)
        let head = || (0..320).map(said).collect::<Vec<_>>();
        for from in [100, 102, 105, 107, 110, 112] {
            let times: Vec<Option<i64>> = (from..from + 300).map(said).collect();
            let close = close_runs(&times, length);
            assert_eq!(close.len(), 1, "{from}");
            let expected = [Run {
                at: from * 2880,
                frame: 0,
            }];
            assert_eq!(
                counted_from(first, close.clone(), &times, length, Vec::new),
                expected,
                "{from}"
            );
            assert_eq!(
                counted_from(first, close, &times, length, head),
                expected,
                "{from}"
            );
        }
        // A step that stays (a recording joined to another), or a time that is off once, is no waver.
        for (step, once) in [(1300, false), (0, true)] {
            let times: Vec<Option<i64>> = (100..400)
                .map(|frame| {
                    Some(frame * 2880 + step + if once && frame == 150 { 2000 } else { 0 })
                })
                .collect();
            let close = close_runs(&times, length);
            let head = || -> Vec<Option<i64>> { panic!("the start is looked at") };
            assert_eq!(
                counted_from(0, close.clone(), &times, length, head),
                close,
                "{step}"
            );
        }
    }

    /// The times of frames of `length`, of every second or third one (as in a program stream), that waver by up to a frame in
    /// turn (of 32 ms: 0, 16, -8, 24, 8, -16, 32, 8, 0, 16 ms), and are `step` later from the frame `after` on; `once`: a frame
    /// that is off by so much more, once.
    fn wavering(
        length: FrameLength,
        (after, step): (i64, i64),
        once: Option<(i64, i64)>,
    ) -> impl Fn(i64) -> Option<i64> {
        let waver = [0, 1440, -720, 2160, 720, -1440, 2880, 720, 0, 1440];
        move |frame: i64| {
            let turn = usize::try_from(frame).unwrap() % waver.len();
            let waver = waver.get(turn).copied().unwrap() * length.ticks(1) / 2880;
            let step = if frame >= after { step } else { 0 };
            let once = once
                .filter(|(at, _)| *at == frame)
                .map_or(0, |(_, off)| off);
            [0, 2]
                .contains(&(frame % 5))
                .then(|| length.ticks(frame) + waver + step + once)
        }
    }

    /// M6.1295: frames read from the middle of a stream whose times waver, behind a step (a recording joined to another, whose
    /// sound does not end on a frame), are on the frames behind the step: they were on those counted from the stream's start, as
    /// far off as the step is from them (up to half a frame). A step too small to tell from the waver, a time that is off once, and
    /// too few seconds before or behind the step leave them counted from the start.
    #[test]
    fn a_wavering_middle_behind_a_step_is_on_its_own_frames() {
        let dolby = FrameLength {
            samples: 1_536,
            rate: 48_000,
        };
        let dts = FrameLength {
            samples: 512,
            rate: 48_000,
        };
        // (Frames a second of each: 31.25 and 93.75.)
        let seconds = |length: FrameLength, seconds: f64| {
            (seconds * 90_000.0 / length.ticks(1) as f64) as i64
        };
        // Ten seconds of the start, a step at 11.2 s, and ten seconds from 12.2 s.
        let placed = |length: FrameLength,
                      said: &dyn Fn(i64) -> Option<i64>,
                      (head, from, read): (f64, f64, f64)| {
            let from = seconds(length, from) / 5 * 5;
            let times: Vec<Option<i64>> = (from..from + seconds(length, read)).map(said).collect();
            let close = close_runs(&times, length);
            assert_eq!(close.len(), 1);
            let head = || (0..seconds(length, head)).map(said).collect();
            let found = counted_from(said(0).unwrap(), close, &times, length, head);
            let [run] = found.as_slice() else {
                panic!("{found:?}");
            };
            assert_eq!(run.frame, 0);
            run.at - length.ticks(from)
        };
        let parts = (10.0, 12.2, 10.0);
        for (length, step) in [
            (dolby, 1_170),
            (dolby, -900),
            (dolby, 2_880 + 1_170),
            (dolby, -2_880 - 400),
            (dts, 270),
            (dts, -400),
        ] {
            let said = wavering(length, (seconds(length, 11.2), step), None);
            let off = placed(length, &said, parts);
            // (Within a millisecond: of where they are on average.)
            assert!(
                (off - step).abs() <= 90,
                "{}, {step}: {off}",
                length.ticks(1)
            );
        }
        // Left counted from the start: a step of less than 2 ms, …
        let said = wavering(dolby, (seconds(dolby, 11.2), 150), None);
        assert_eq!(placed(dolby, &said, parts), 0);
        // … times that are off once at the start and behind it, …
        for once in [(100, 90_000), (500, -50_000), (40, 1_000)] {
            let said = wavering(dolby, (0, 0), Some(once));
            assert_eq!(placed(dolby, &said, parts), 0, "{once:?}");
        }
        // … and fewer than eight seconds of the start, or of the part.
        let said = wavering(dolby, (seconds(dolby, 11.2), 1_170), None);
        assert_eq!(placed(dolby, &said, (6.0, 12.2, 10.0)), 0);
        assert_eq!(placed(dolby, &said, (10.0, 12.2, 6.0)), 0);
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
