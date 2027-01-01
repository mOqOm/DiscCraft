//! Plays a video asset in the monitor: a worker thread decodes the frame for the current time, in real time, and
//! keeps only the latest one; the UI takes it on every repaint. When decoding falls behind, frames are skipped,
//! not delayed.
//!
//! With sound (ROADMAP M6.175), a second worker decodes the audio ahead into a queue that the audio output's
//! callback takes from ([`AudioFeed::fill`]). Both follow one clock, started when the first picture is ready:
//! when the sound falls behind it (a late start, a slow decode), the late samples are skipped.
//!
//! M6.1481: an output that says when it plays what it takes ([`AudioFeed::fill_heard`]) has its sound kept to the clock as
//! it is heard: what it falls behind when it runs dry is skipped where it says it played the silence, and a hold-up its
//! buffer plays through skips nothing.
//!
//! M6.1484: when the output's buffer was chosen ([`AudioFeed::picture_waits`]), the picture's time runs behind the clock
//! by as much as the output says the sound is heard later than the picture comes up on the screen ([`PICTURE_LAG`]):
//! the first picture stays that much longer, and the sound starts with the clock as before.
//!
//! M6.1493: with the device's own buffer, the picture waits for a sound that started more than [`AUDIO_LATE_HEARD`] late
//! (the output held up at its start), by as much.

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use disccraft_transcode::slideshow::{ShowPictures, ViewedShow};
use disccraft_transcode::{AudioReader, FRAME_SNAP_SECONDS, FrameReader, front};

use crate::time_stretch::TimeStretch;

mod outlet;

pub use outlet::AudioOutlet;

/// The longest the worker sleeps before looking at the clock again.
const MAX_SLEEP: Duration = Duration::from_millis(20);
/// How far ahead of the clock the audio worker decodes, in seconds.
const AUDIO_AHEAD: f64 = 0.5;
/// How much sound one decode adds, in seconds.
const AUDIO_CHUNK: f64 = 0.1;
/// How far the sound may lag the clock before the late samples are skipped, in seconds, when the output does not say
/// when it plays them.
const AUDIO_LATE: f64 = 0.08;
/// M6.1643: how late after the clock the output's first callback may come, in seconds, with callbacks of `frames` frames at
/// `rate`, for the clock to start that much later, where the sound starts ([`AudioFeed::fill_heard`], [`Clock::start_later`]):
/// a callback and [`AUDIO_LATE_HEARD`]. Up to [`AUDIO_LATE`] the sound stays as late as it started, as before. Of an output
/// that asks for a whole buffer at a time, the first callback after the clock started (the first picture is there) comes up to
/// a callback after it, and a little less than that each time when the output calls as it starts (as the tests' does): the
/// picture is decoded a moment after that. With a big buffer chosen (85 ms for 4,096 frames at 48 kHz, 171 ms for 8,192) that
/// was more than AUDIO_LATE, and so much of the start of the sound was skipped at every start. M6.1674: while the picture
/// stands at its first for the sound ([`AudioFeed::hold_picture`]), up to [`MOST_PICTURE_DELAY`], as long as it stands there.
fn start_late(frames: usize, rate: f64) -> f64 {
    // `as`: frames of one callback.
    AUDIO_LATE.max(frames as f64 / rate.max(1.0) + AUDIO_LATE_HEARD)
}

/// How far the sound may fall behind after its start before the late samples are skipped at once, in seconds, when the
/// output says when it plays them (M6.1481, [`AudioFeed::fill_heard`]): what it falls behind where the output says it
/// played silence is skipped there ([`AUDIO_GAP`]); this is for the rest (the decoder too slow, so that the queue ran
/// out, or an output that ran dry and did not say where).
const AUDIO_LATE_HEARD: f64 = 0.02;
/// The least silence an output that says when it plays must say it played between two callbacks for the late sound to be
/// skipped there (M6.1481), in seconds: its times are off by about a millisecond from one callback to the next (up to
/// 1.7 ms in 7,575 callbacks on the PC measured).
const AUDIO_GAP: f64 = 0.003;
/// The longest an output may say it takes to play what it is handed (M6.1481), in seconds: one that says more is taken
/// not to know.
const AUDIO_MOST_LATENCY: f64 = 1.0;
/// How long a picture takes to come up on the screen after the player hands it over, in seconds (M6.1484): about what the
/// device's own output adds to the sound (on the PC measured, the picture came 34 to 51 ms after the sound's meter, and
/// the sound is heard 45 to 52 ms after it is handed over). The picture waits for an output whose buffer was chosen by
/// what it says the sound is heard later than this.
const PICTURE_LAG: f64 = 0.05;
/// The longest the picture waits for the sound, in seconds (M6.1484).
const MOST_PICTURE_DELAY: f64 = 1.0;
/// M6.1682: what [`Clock::later`] holds once the picture went on from its first without the sound: a time of nothing (it
/// counts from its zero), but not 0, which [`Clock::start_later`] takes the place of.
const GONE_ON: f64 = f64::MIN_POSITIVE;
/// The latest that a playback made ready still goes on where the one before it ended (M6.1515), in seconds: one that is later
/// starts with its first picture then, as one that was not ready.
const JOIN_LATE: f64 = 0.1;
/// The output rates a player decodes for (Hz).
const AUDIO_RATES: std::ops::RangeInclusive<u32> = 8_000..=384_000;
/// The playback speeds a player takes (M6.427): slower and faster ones are brought into this range.
const SPEEDS: std::ops::RangeInclusive<f64> = 0.25..=16.0;
/// The fastest playback whose sound is heard (M6.427); faster playback is silent.
pub const MAX_HEARD_SPEED: f64 = 2.0;

/// `speed` as a player uses it: within [`SPEEDS`], 1 when it is not a number.
fn usable_speed(speed: f64) -> f64 {
    if speed.is_finite() && speed > 0.0 {
        speed.clamp(*SPEEDS.start(), *SPEEDS.end())
    } else {
        1.0
    }
}

/// The sound of a playback: the file to take it from, and the output's rate.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerAudio {
    /// An audio file, or a video file with sound.
    pub path: PathBuf,
    /// The output device's sample rate (Hz).
    pub rate: u32,
    /// Where in the audio file to start (seconds), when that is not the picture's start position: a timeline's
    /// audio track runs along the whole timeline while the picture is one of its clips. Negative when the sound
    /// starts later than the playback does (an audio clip moved along its track): that long is silent first.
    pub from: Option<f64>,
    /// Where in the audio file the sound ends (seconds), when that is before the file's end: an audio clip whose
    /// out point is trimmed.
    pub until: Option<f64>,
    /// The sound as parts played one after the other (an audio track of several clips, from where the playback
    /// starts). When there are any, they are what plays: `path`, `from` and `until` are not looked at.
    pub parts: Vec<PlayerAudioPart>,
    /// Which sound stream of `path` plays (M6.418): 0 the first.
    pub stream: usize,
}

/// One part of a playback's sound: a stretch of a file, with silence in front.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerAudioPart {
    /// An audio file, or a video file with sound.
    pub path: PathBuf,
    /// Seconds of silence before the part (after the part before it has ended).
    pub silence: f64,
    /// Where in the file the part starts, seconds.
    pub from: f64,
    /// Where in the file the part ends, seconds (`None`: the file's end).
    pub until: Option<f64>,
    /// Which sound stream of the file plays (M6.418): 0 the first.
    pub stream: usize,
}

/// M6.574: whether the fields of a disc's frames, interlaced at `rate` (numerator, denominator) frames a second, are two
/// moments of the video of asset `asset`, and which comes first (`true` the top one): interlaced at that rate, or (M6.785)
/// progressive of another rate (M6.955: film is shown for three fields and two in turn). Made film for an NTSC DVD, other
/// video's frames are shown. The fields made of pictures of their own times come in the order the encode makes them
/// (the bottom one first on a DVD, M6.1319, and an NTSC SD Blu-ray, M6.1316; they had been shown the top one first);
/// M6.1321: in a clip of timeline `timeline`, in its title's format ([`disccraft_dvd::title_made_fields`]: an SD
/// Blu-ray's title kept HD the top one first). Film under 3:2 pulldown the top one first, as before. M6.1332: an asset's
/// own field order ([`disccraft_dvd::chosen_field_order`]): none where it is progressive, else that order of the fields
/// its title's format makes.
#[must_use]
pub fn kept_fields(
    project: &disccraft_project::Project,
    timeline: &disccraft_project::Timeline,
    id: disccraft_project::AssetId,
    rate: (u32, u32),
) -> Option<bool> {
    let asset = project.assets.get(&id)?;
    let file = asset.media_file();
    // M6.1359: film with any preset, as the DVD makes it (`disccraft_dvd`'s `film_of`).
    let film = asset.transcode_kbps.is_some()
        && project.settings.kind == disccraft_project::DiscKind::Dvd
        && project.settings.standard == disccraft_project::VideoStandard::Ntsc
        && (asset.transcode_film || (!asset.frame_blend && disccraft_transcode::is_film(&file)));
    if film {
        return if disccraft_transcode::is_film(&file) {
            disccraft_transcode::kept_fields(&file, rate)
        } else {
            None
        };
    }
    // M6.1332: in the asset's own field order of the fields its title's format makes, none where it is progressive.
    disccraft_transcode::chosen_fields_top_first(
        &file,
        rate,
        disccraft_dvd::title_made_fields(project, timeline),
        disccraft_dvd::chosen_field_order(project, asset),
    )
}

/// How many sound streams the file of asset `asset` has (M6.418): what an audio track of it can play.
#[must_use]
pub fn audio_stream_count(
    project: &disccraft_project::Project,
    asset: disccraft_project::AssetId,
) -> usize {
    project.assets.get(&asset).map_or(0, |asset| {
        disccraft_transcode::audio_stream_count(&asset.media_file())
    })
}

/// M6.1336: the frame still clip `clip` of `timeline` shows (width, height, RGB), as a DVD's frame of the project shows it:
/// its picture placed as its Scale says. `None` when the clip is not a still clip or its picture cannot be read.
/// M6.1353: as the Monitor shows a video's frames, at the shape of the timeline's title: the part of the frame the disc's
/// pictures fill, 640 x 480 or 853 x 480 on NTSC (768 x 576 or 1024 x 576 on PAL), placed as the build places it; a title a
/// Blu-ray makes in HD at its HD size, the picture on the HD frame as there (it was the DVD's frame of 720 pixels, shown
/// 3:2, and on an HD title placed as on a DVD).
#[must_use]
pub fn still_clip_frame(
    project: &disccraft_project::Project,
    timeline: disccraft_project::TimelineId,
    clip: usize,
) -> Option<(u32, u32, Vec<u8>)> {
    still_clip(project, timeline, clip)?.frame().ok()
}

/// M6.1585: what makes the frame of still clip `clip` of `timeline` ([`still_clip_frame`]), to make it later, on another thread:
/// a player's, which shows it ([`Player::start_still_clip`]). `None` when the clip is not a still clip.
#[must_use]
pub fn still_clip(
    project: &disccraft_project::Project,
    timeline: disccraft_project::TimelineId,
    clip: usize,
) -> Option<StillClip> {
    let found = project.timeline(timeline)?;
    let asset = project.assets.get(found.videos().get(clip)?)?;
    if asset.kind != disccraft_project::AssetKind::Image {
        return None;
    }
    // (M6.1414: a Blu-ray title may be in the other TV standard's SD.)
    let shown = disccraft_dvd::title_bd_video(project, found)
        .sd_standard(project.settings.standard)
        .unwrap_or(project.settings.standard);
    let standard = match shown {
        disccraft_project::VideoStandard::Ntsc => disccraft_transcode::Standard::Ntsc,
        disccraft_project::VideoStandard::Pal => disccraft_transcode::Standard::Pal,
    };
    let fit = match found.still_scale(clip) {
        disccraft_project::SlideScale::ScaleAndMatte => {
            disccraft_transcode::slideshow::SlideFit::ScaleAndMatte
        }
        disccraft_project::SlideScale::ScaleAndCrop => {
            disccraft_transcode::slideshow::SlideFit::ScaleAndCrop
        }
        disccraft_project::SlideScale::NoScale => disccraft_transcode::slideshow::SlideFit::NoScale,
    };
    let wide = found.wide(&project.settings);
    // (A Blu-ray title made in HD has its still made at its HD size, as `disccraft_bd`'s still format makes it.)
    let hd = disccraft_dvd::encodes_title(project, found)
        .then(|| disccraft_dvd::title_bd_video(project, found).hd())
        .flatten()
        .map(|(width, height, _, _)| (width, height));
    let size = hd.unwrap_or_else(|| {
        let height = match shown {
            disccraft_project::VideoStandard::Ntsc => 480,
            disccraft_project::VideoStandard::Pal => 576,
        };
        (
            if wide {
                height * 16 / 9
            } else {
                height * 4 / 3
            },
            height,
        )
    });
    Some(StillClip {
        path: asset.media_file().into_owned(),
        shown: (standard, wide, hd),
        fit: (fit, asset.ignore_alpha),
        size,
    })
}

/// M6.1585: a still clip's picture, as its frame is made ([`still_clip`]).
#[derive(Clone, Debug)]
pub struct StillClip {
    path: PathBuf,
    shown: (disccraft_transcode::Standard, bool, Option<(u32, u32)>),
    fit: (disccraft_transcode::slideshow::SlideFit, bool),
    size: (u32, u32),
}

impl StillClip {
    /// Its frame (width, height, RGB), or why it cannot be made. (Its picture is read and placed: some hundredths of a second
    /// for a photo of many megapixels.)
    pub fn frame(&self) -> Result<(u32, u32, Vec<u8>), String> {
        let rgb = disccraft_transcode::slideshow::still_frame_shown(
            &self.path, self.shown, self.fit, self.size,
        )
        .map_err(|error| error.to_string())?;
        Ok((self.size.0, self.size.1, rgb))
    }
}

/// The sound of an audio track of several clips from `from` seconds of the timeline on, as the parts a player
/// plays one after the other (M6.269): each clip's stretch of its file, with the silence up to it in front.
///
/// Empty for a track of one clip (which plays as before), and when a file is missing.
#[must_use]
pub fn audio_track_parts(
    project: &disccraft_project::Project,
    track: &disccraft_project::AudioTrack,
    frame_seconds: f64,
    from: f64,
) -> Vec<PlayerAudioPart> {
    if track.more.is_empty() {
        return Vec::new();
    }
    let mut parts = Vec::new();
    // The time on the timeline up to which the parts so far have sounded.
    let mut cursor = from.max(0.0);
    for (_, clip) in track.clips() {
        let Some(path) = project
            .assets
            .get(&clip.asset)
            .map(|asset| asset.media_file().into_owned())
        else {
            return Vec::new();
        };
        let start = f64::from(clip.start) * frame_seconds;
        let trim = f64::from(clip.trim_start) * frame_seconds;
        let until = clip.trim_end.map(|end| f64::from(end) * frame_seconds);
        // Where the clip ends on the timeline: its out point, or its file's end when that comes first (M6.1368: what
        // follows an out point past the file's end came early).
        // (M6.1380: a video's sound to its end when it goes on after its pictures.)
        let file = disccraft_dvd::clip_sound_seconds(project, clip.asset);
        let file_end = match (until, file) {
            (Some(until), Some(file)) => Some(until.min(file)),
            (until, file) => until.or(file),
        };
        let end = file_end.map(|end| start + (end - trim).max(0.0));
        if end.is_some_and(|end| end <= cursor) {
            continue;
        }
        let (silence, file_from) = if start >= cursor {
            (start - cursor, trim)
        } else {
            (0.0, trim + (cursor - start))
        };
        // The track's stream of each clip's file (M6.429); a file with fewer streams plays its first.
        let stream = if track.stream == 0
            || clip.asset == track.asset
            || disccraft_transcode::audio_stream_count(&path) > track.stream as usize
        {
            track.stream as usize
        } else {
            0
        };
        parts.push(PlayerAudioPart {
            path,
            silence,
            from: file_from,
            // M6.851: what follows is placed by this clip's end, so it is played up to there.
            until: file_end,
            stream,
        });
        match end {
            Some(end) => cursor = end,
            // A clip whose length is not known: what follows it cannot be placed.
            None => break,
        }
    }
    parts
}

/// M6.1380: where the sound of the one-clip audio track `track` ends in its file (seconds; frames of `frame_seconds`): its out
/// point, and the end of the sound of a video that goes on after its pictures ([`disccraft_dvd::sound_past_pictures`]), which
/// the player reads on to; `None`: the file's end.
#[must_use]
pub fn audio_track_until(
    project: &disccraft_project::Project,
    track: &disccraft_project::AudioTrack,
    frame_seconds: f64,
) -> Option<f64> {
    let out = track.trim_end.map(|end| f64::from(end) * frame_seconds);
    match disccraft_dvd::sound_past_pictures(project, track.asset) {
        Some(sound) => Some(out.map_or(sound, |out| out.min(sound))),
        None => out,
    }
}

#[derive(Debug, Default)]
struct AudioQueue {
    /// Decoded sound not yet played: interleaved stereo.
    samples: VecDeque<f32>,
    /// Frames taken from the start position on (played, or skipped to catch up with the clock).
    taken: u64,
    /// Frames the decoder should skip before decoding more (taken beyond what was queued).
    skip: u64,
    /// The decoder has stopped: the end of the sound, or an error.
    done: bool,
    /// Why there is no sound, when the decoder failed.
    error: Option<String>,
    /// The longest the output said it takes to play what it is handed, in seconds (M6.1481): with its buffer full. When
    /// it says less, its buffer had that much less in it.
    heard: Option<f64>,
    /// How late the sound was when the output first said when it plays, in frames (M6.1481): it keeps to that, as
    /// before; what it falls behind after that is skipped.
    allowed: Option<u64>,
    /// When the output plays the frame after the last it was handed, on its own clock in seconds, as it said then
    /// (M6.1481).
    next: Option<f64>,
    /// Not all of it was heard in time (M6.1528): it was not decoded yet, or was skipped to catch up with the clock.
    short: bool,
}

impl AudioQueue {
    /// Plays the next sound into the first `frames` frames of `out`: how many there were.
    fn take(&mut self, out: &mut [f32], channels: usize, frames: usize) -> usize {
        let mut taken = 0;
        for frame in out.chunks_mut(channels).take(frames) {
            if self.samples.len() < 2 {
                break;
            }
            let left = self.samples.pop_front().unwrap_or(0.0);
            let right = self.samples.pop_front().unwrap_or(0.0);
            match frame {
                [mono] => *mono = (left + right) * 0.5,
                [first, second, ..] => {
                    *first = left;
                    *second = right;
                }
                [] => {}
            }
            taken += 1;
        }
        taken
    }
}

#[derive(Debug)]
struct AudioShared {
    rate: u32,
    /// The playback speed (M6.427): the queue holds the sound already played at it (pitch kept).
    speed: f64,
    /// Where in its file the sound starts, and the own sound of a trimmed clip ends, in seconds (M6.1515).
    place: (f64, Option<f64>),
    /// The playback clock, started once the first frame is decoded.
    clock: Arc<Clock>,
    queue: Mutex<AudioQueue>,
    /// The output's buffer was chosen (M6.1484, [`AudioFeed::picture_waits`]): the picture waits for the sound.
    waits: AtomicBool,
}

/// The playback clock: its zero is when the first picture is ready. The picture's time runs behind it by `delay` when the
/// output's buffer was chosen and the sound is heard that much later than the picture comes up (M6.1484).
#[derive(Debug, Default)]
struct Clock {
    zero: OnceLock<Instant>,
    /// How long the picture waits for the sound, in seconds (the bits of an `f64` of 0 or more): it only grows.
    delay: AtomicU64,
    /// The picture's time last given, in seconds since the zero (the same): it does not go back when the delay grows.
    shown: AtomicU64,
    /// M6.1643: how much later than when the first picture was ready the clock counts from, in seconds (the same): the output's
    /// first callback came that much later ([`Self::start_later`]). M6.1682: [`GONE_ON`] once the picture went on from its
    /// first without the sound ([`Self::picture`]): it does not start later then.
    later: AtomicU64,
    /// M6.1643: the picture stands at its first until the output's first callback ([`AudioFeed::hold_picture`]).
    held: AtomicBool,
    /// M6.1495: the playback was made ready ahead of its time ([`Player::start_ready`]) and has not been let go: the clock
    /// does not start.
    kept_back: AtomicBool,
    /// M6.1515: the first picture is there: the playback may start at any moment.
    ready: AtomicBool,
    /// M6.1540: up to when the pictures of the file handed over last, in seconds since the zero (the bits of an `f64`): 0 before
    /// the first one, and infinite once there are no more to come.
    handed: AtomicU64,
}

/// How long a playback that is kept back sleeps between two looks at whether it may start or is stopped, at most (M6.1495:
/// [`Player::go`] and a stop wake it at once).
const KEPT_BACK_SLEEP: Duration = Duration::from_millis(100);

impl Clock {
    /// M6.1495: a clock that does not start before [`Player::go`].
    fn kept_back() -> Self {
        Self {
            kept_back: AtomicBool::new(true),
            ..Self::default()
        }
    }

    /// Waits until the playback may start: at once, but for one that is kept back. `false` when it was stopped before.
    fn may_start(&self, stop: &AtomicBool) -> bool {
        self.ready.store(true, Ordering::Release);
        while self.kept_back.load(Ordering::Acquire) {
            if stop.load(Ordering::Relaxed) {
                return false;
            }
            thread::park_timeout(KEPT_BACK_SLEEP);
        }
        true
    }

    /// Starts the clock, once (the first picture is ready). Its zero, also when it had started (M6.1643: as the first picture was
    /// ready, for [`Self::picture`]).
    fn start(&self) -> Instant {
        *self.zero.get_or_init(Instant::now)
    }

    /// M6.1643: has the clock start `seconds` later than its zero, once, where the sound starts (the output's first callback came
    /// that much later, a callback of a big buffer): whether it does now. The picture's time stands until then.
    fn start_later(&self, seconds: f64) -> bool {
        seconds.is_finite()
            && seconds > 0.0
            && self.zero.get().is_some()
            && self
                .later
                .compare_exchange(0, seconds.to_bits(), Ordering::Relaxed, Ordering::Relaxed)
                .is_ok()
    }

    /// M6.1515: goes on where the playback on `before` ends, `length` seconds after its zero, also when that is a moment
    /// away or ago, and has the picture as long behind the sound as there. `false`, and nothing changes, when this one is not
    /// ready, or that is more than [`JOIN_LATE`] ago: it starts on its own.
    fn follow(&self, before: &Self, length: f64) -> bool {
        if self.zero.get().is_some() {
            return true;
        }
        let end = before.get().and_then(|zero| {
            zero.checked_add(Duration::try_from_secs_f64(length).ok()?)
                .filter(|end| end.elapsed().as_secs_f64() <= JOIN_LATE)
        });
        let Some(end) = end.filter(|_| self.ready.load(Ordering::Acquire)) else {
            return false;
        };
        self.wait(f64::from_bits(before.delay.load(Ordering::Relaxed)));
        let _ = self.zero.get_or_init(|| end);
        true
    }

    /// Whether this one started where the playback on `before` ends, `length` seconds after its zero (M6.1515).
    fn goes_on(&self, before: &Self, length: f64) -> bool {
        let after = |(before, now): (Instant, Instant)| now.saturating_duration_since(before);
        let after = before.get().zip(self.get()).map(after);
        after.is_some_and(|after| (after.as_secs_f64() - length).abs() < 0.001)
    }

    /// How many seconds are left to `length` seconds after the zero (M6.1521): 0 when that is over, or it has none.
    fn left(&self, length: f64) -> f64 {
        self.seconds().map_or(0.0, |now| (length - now).max(0.0))
    }

    /// The seconds since the zero, once the clock has started: less than 0 before a zero that is to come (M6.1515).
    fn seconds(&self) -> Option<f64> {
        let zero = self.get()?;
        let to_come = zero.saturating_duration_since(Instant::now());
        Some(zero.elapsed().as_secs_f64() - to_come.as_secs_f64())
    }

    /// M6.1540: a picture was handed over that is shown up to `until` seconds after the zero (infinite: it was the last).
    fn hands(&self, until: f64) {
        // (The bits of times of 0 or more are in their order.)
        let until = until.max(f64::MIN_POSITIVE);
        let _ = self.handed.fetch_max(until.to_bits(), Ordering::Relaxed);
    }

    /// M6.1540: how many seconds ago the next picture of the file was to be there, which is still being decoded, on a playback of
    /// `length` seconds: 0 when it is not late, and for a playback without a file's pictures.
    fn late(&self, length: Option<f64>) -> f64 {
        // (M6.1643: not while the picture stands for the sound.)
        if self.zero.get().is_some_and(|zero| self.holds(*zero)) {
            return 0.0;
        }
        let handed = f64::from_bits(self.handed.load(Ordering::Relaxed));
        let delay = f64::from_bits(self.delay.load(Ordering::Relaxed));
        let now = self.seconds().map_or(0.0, |now| now - delay);
        let now = length.map_or(now, |length| now.min(length));
        if handed > 0.0 {
            (now - handed).max(0.0)
        } else {
            0.0
        }
    }

    /// M6.1643: the picture stands for the sound ([`AudioFeed::hold_picture`]), on a clock whose zero was `started`: at most
    /// [`MOST_PICTURE_DELAY`] (an output that does not call).
    fn holds(&self, started: Instant) -> bool {
        self.held.load(Ordering::Acquire) && started.elapsed().as_secs_f64() < MOST_PICTURE_DELAY
    }

    /// The zero, once the clock has started (M6.1643: that much later, [`Self::start_later`]).
    fn get(&self) -> Option<Instant> {
        let later = f64::from_bits(self.later.load(Ordering::Relaxed));
        let zero = self.zero.get().copied()?;
        Some(
            Duration::try_from_secs_f64(later)
                .ok()
                .and_then(|later| zero.checked_add(later))
                .unwrap_or(zero),
        )
    }

    /// The picture's time, in seconds since the zero `started`: the clock's less the delay, never back. (M6.1643: `started` is
    /// the zero as the first picture was ready.)
    ///
    /// M6.1682: a picture that stood at its first for the sound for MOST_PICTURE_DELAY, the output not having called, goes on
    /// from the zero, and the clock does not start later from then on ([`GONE_ON`]): the output's first callback, its clock read
    /// a moment before, had it start up to that much later after this, and the picture, which had gone on, stood where it
    /// was, ahead of its sound, as long (up to a second). Its sound is skipped to the clock instead, as one that comes later.
    fn picture(&self, started: Instant) -> f64 {
        let elapsed = started.elapsed().as_secs_f64();
        let held = self.holds(started);
        if !held && self.held.load(Ordering::Acquire) {
            let _ = self.later.compare_exchange(
                0,
                GONE_ON.to_bits(),
                Ordering::Relaxed,
                Ordering::Relaxed,
            );
        }
        let delay = f64::from_bits(self.delay.load(Ordering::Relaxed));
        let later = f64::from_bits(self.later.load(Ordering::Relaxed));
        let now = if held {
            0.0
        } else {
            (elapsed - delay - later).max(0.0)
        };
        // The bits of times of 0 or more are in their order.
        let shown = f64::from_bits(self.shown.fetch_max(now.to_bits(), Ordering::Relaxed));
        now.max(shown)
    }

    /// Has the picture wait `delay` seconds for the sound, at most [`MOST_PICTURE_DELAY`] (none for a time that is not
    /// one); a shorter wait than one given before keeps that one.
    fn wait(&self, delay: f64) {
        if delay.is_finite() && delay > 0.0 {
            let delay = delay.min(MOST_PICTURE_DELAY);
            self.delay.fetch_max(delay.to_bits(), Ordering::Relaxed);
        }
    }
}

/// The sound of a playing [`Player`] for the audio output's callback: interleaved stereo at the output's rate,
/// kept on the picture's clock.
#[derive(Clone, Debug)]
pub struct AudioFeed {
    shared: Arc<AudioShared>,
}

/// When an audio output plays what its callback is handed (M6.1481, [`AudioFeed::fill_heard`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutputTime {
    /// How long after the callback was called.
    pub latency: Duration,
    /// When, on the output's own clock: from any start that stays the same while it plays.
    pub at: Duration,
}

impl AudioFeed {
    /// M6.1484: the output's buffer was chosen (`waits`): its sound is heard later than the device's own buffer has it.
    /// The picture then waits for the sound by as much as the output (with [`Self::fill_heard`]) says the sound is heard
    /// after the clock, over [`PICTURE_LAG`], when its buffer is full. Not chosen (the device's own buffer), as before.
    pub fn picture_waits(&self, waits: bool) {
        self.shared.waits.store(waits, Ordering::Relaxed);
    }

    /// M6.1643: for the first sound an output plays (`holds`, its buffer chosen): the picture stands at its first until the
    /// output's first callback after the clock started (up to a callback after it: 171 ms for 8,192 frames at 48 kHz), and then
    /// waits for the sound from there. It went on from the clock's zero, and stood at the picture there while it waited: the first
    /// pictures came up before their sound. (Not for a picture on for more than [`MOST_PICTURE_DELAY`].) M6.1674: and the sound
    /// is heard from its start where that first callback comes up to MOST_PICTURE_DELAY late (an output held up as it starts,
    /// on a busy computer), the clock starting as much later: the picture stood at its first for it, and the start was skipped.
    pub fn hold_picture(&self, holds: bool) {
        self.shared.clock.held.store(holds, Ordering::Release);
    }

    /// Fills `out` (interleaved, `channels` per frame) with the next sound: left and right on the first two
    /// channels (their mix on a single one), silence on the rest and while nothing is decoded yet.
    pub fn fill(&self, out: &mut [f32], channels: usize) {
        self.fill_heard(out, channels, None);
    }

    /// [`Self::fill`] for an output that says when it plays what it takes (`heard`, M6.1481; `None`, or a latency of
    /// zero or over a second: it does not know, as before it runs). The sound is then kept to the clock as it is heard:
    /// when the output ran dry and played silence, as much sound is skipped where it says it played it; when the output
    /// was held up for less than its buffer plays, nothing is (it says it plays what it takes now that much sooner).
    pub fn fill_heard(&self, out: &mut [f32], channels: usize, heard: Option<OutputTime>) {
        out.fill(0.0);
        if channels == 0 {
            return;
        }
        if let Some(now) = self.shared.clock.seconds() {
            let _ = self.fill_at(out, channels, heard, now, None);
        }
    }

    /// [`Self::fill_heard`] at `now` seconds on the clock, up to the sound's frame `end` when there is one (M6.1515): how many
    /// frames of `out` are before it, once the sound has come there. The sound that ends sooner is silent up to there. As for
    /// the first sound the output plays ([`Self::fill_on`]).
    fn fill_at(
        &self,
        out: &mut [f32],
        channels: usize,
        heard: Option<OutputTime>,
        now: f64,
        end: Option<u64>,
    ) -> Option<usize> {
        self.fill_on(out, channels, heard, (now, true), end)
    }

    /// [`Self::fill_at`]. M6.1635: when it is the `first` sound the output plays (not one that follows another), nothing of it
    /// there yet is not said to be short: it starts that much later, which is no break in the sound (and is skipped of when it
    /// is later than the clock allows, which is said). A playback that was not made ready had nothing decoded yet for the
    /// output's first buffer after its first picture, also on a computer that keeps up.
    fn fill_on(
        &self,
        out: &mut [f32],
        channels: usize,
        heard: Option<OutputTime>,
        (mut now, first): (f64, bool),
        end: Option<u64>,
    ) -> Option<usize> {
        let mut queue = self.shared.queue.lock().ok()?;
        let heard = heard.filter(|heard| {
            heard.latency > Duration::ZERO && heard.latency.as_secs_f64() <= AUDIO_MOST_LATENCY
        });
        let latency = heard.map(|heard| heard.latency.as_secs_f64());
        // How much sooner the output plays what it takes now than with its buffer full.
        let sooner = latency.map_or(0.0, |latency| {
            let full = queue.heard.map_or(latency, |heard| heard.max(latency));
            queue.heard = Some(full);
            full - latency
        });
        let rate = f64::from(self.shared.rate);
        // The silence the output says it played since it was last handed sound: how much later than right after that it
        // plays what it takes now, on its own clock (less, or none, when it ran on).
        let at = heard.map(|heard| heard.at.as_secs_f64());
        let gap = match (at, queue.next) {
            (Some(at), Some(next)) => at - next,
            _ => 0.0,
        };
        queue.next = at.map(|at| at + (out.len() / channels) as f64 / rate);
        // Catch up with the clock: skip what should already have been heard.
        // `as` saturates; the clock is never negative.
        let due = ((now - sooner) * rate) as u64;
        let mut late = due.saturating_sub(queue.taken);
        // M6.1484: how much later than the clock the output says the sound is heard, while its buffer is full (the
        // longest it says), and what the sound may stay behind the clock by from its start.
        let mut heard_after: Option<(f64, u64)> = None;
        let skipped = match latency {
            Some(latency) => {
                // M6.1643: the first sound the output plays, the first time it says, up to a callback late (more than
                // AUDIO_LATE): the clock starts as much later, where the sound starts, and nothing of it is skipped. (With the
                // buffer chosen, the picture stood at its first up to here, `hold_picture`; else it went on from the zero, and
                // stands until the clock is there again.) Not for one that follows another, whose clock is where that one ends.
                // M6.1674: with the picture held, up to as long as it stands there.
                // `as`: frames of one callback; of a second.
                let late_by = late as f64 / rate;
                let held = self.shared.clock.held.load(Ordering::Acquire);
                let most = if held {
                    MOST_PICTURE_DELAY
                } else {
                    start_late(out.len() / channels, rate)
                };
                if first
                    && queue.allowed.is_none()
                    && late_by > AUDIO_LATE
                    && late_by <= most
                    && self.shared.clock.start_later(late_by)
                {
                    (now, late) = (now - late_by, 0);
                }
                // The first time the output says: the sound stays as late as it started, as before (more than
                // AUDIO_LATE is skipped now); what it falls behind after that is skipped where the output says it
                // played silence (an output may say so over a few callbacks once it runs again), or once it is
                // AUDIO_LATE_HEARD.
                let started_late = (late as f64) <= AUDIO_LATE * rate;
                let allowed = *queue
                    .allowed
                    .get_or_insert(if started_late { late } else { 0 });
                if sooner <= 0.0 {
                    heard_after = Some((latency, allowed));
                }
                late = late.saturating_sub(allowed);
                if late as f64 > AUDIO_LATE_HEARD * rate {
                    late
                } else if gap > AUDIO_GAP {
                    // `as` saturates.
                    late.min((gap * rate) as u64)
                } else {
                    0
                }
            }
            None if late as f64 > AUDIO_LATE * rate => late,
            None => 0,
        };
        let skipped = end.map_or(skipped, |end| skipped.min(end.saturating_sub(queue.taken)));
        if skipped > 0 {
            queue.short = true;
            let queued = u64::try_from(queue.samples.len() / 2).unwrap_or(u64::MAX);
            let dropped = skipped.min(queued);
            let drop_samples = usize::try_from(dropped.saturating_mul(2)).unwrap_or(usize::MAX);
            let drop_samples = drop_samples.min(queue.samples.len());
            queue.samples.drain(..drop_samples);
            queue.skip = queue.skip.saturating_add(skipped.saturating_sub(dropped));
            queue.taken = queue.taken.saturating_add(skipped);
        }
        if let Some((latency, allowed)) = heard_after {
            // M6.1484: the first sound handed now is heard `latency` on, and is due on the clock at its place in the
            // sound: the picture waits for what that is later than the picture's own way to the screen. A sound ahead
            // of the clock (handed before the clock started) is heard that much sooner; one behind it by more than it
            // started (the decoder slow: it is skipped, or is played up to AUDIO_LATE_HEARD late) is not waited for.
            let behind = now + latency - queue.taken as f64 / rate;
            let heard = behind.min(latency + allowed as f64 / rate);
            if self.shared.waits.load(Ordering::Relaxed) {
                self.shared.clock.wait(heard - PICTURE_LAG);
            } else if heard - latency > AUDIO_LATE_HEARD {
                // M6.1493: with the device's own buffer, the picture waits for a sound that started late (the output's
                // first callbacks held up, on a busy computer): by as much as it started late, when that is more than
                // AUDIO_LATE_HEARD (and up to AUDIO_LATE: more is skipped, as before). A start as usual (up to a
                // callback late), and the device's own time to play, are not waited for, as before.
                self.shared.clock.wait(heard - latency);
            }
        }
        // (M6.1643: the picture goes on from here, waiting for the sound.)
        self.shared.clock.held.store(false, Ordering::Release);
        let frames = out.len() / channels;
        let before = end.map(|end| end.saturating_sub(queue.taken));
        // (`None`: the end is not in these.)
        let before =
            before.and_then(|left| usize::try_from(left).ok().filter(|left| *left <= frames));
        let mut taken = queue.take(out, channels, before.unwrap_or(frames));
        // (M6.1635: nothing of the first sound there yet: it starts later.)
        let begins = first && queue.taken == 0 && taken == 0;
        queue.short |= taken < before.unwrap_or(frames) && !queue.done && !begins;
        if end.is_some() && queue.done {
            taken = before.unwrap_or(frames);
        }
        queue.taken = queue.taken.saturating_add(taken as u64);
        before.filter(|before| taken == *before)
    }

    /// The output's sample rate this sound is decoded at.
    pub fn rate(&self) -> u32 {
        self.shared.rate
    }

    /// Why there is no sound, when the audio could not be decoded.
    pub fn error(&self) -> Option<String> {
        self.shared
            .queue
            .lock()
            .ok()
            .and_then(|queue| queue.error.clone())
    }
}

/// One decoded frame.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerFrame {
    /// Position of the frame in the video, in seconds.
    pub seconds: f64,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// RGB24 pixels, row by row.
    pub rgb: Vec<u8>,
}

/// A video file held open for the monitor's still frames: scrubbing asks for frame after frame and reuses the
/// decoder. Frames come at a size (square pixels, the picture fitted in with bars), as the player gives them.
pub struct FrameSource {
    reader: FrameReader,
    path: PathBuf,
}

impl std::fmt::Debug for FrameSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FrameSource")
            .field("path", &self.path)
            .finish()
    }
}

impl FrameSource {
    /// Opens a video file to show pictures of it ([`FrameReader::open_to_show`]).
    ///
    /// # Errors
    ///
    /// When the file cannot be read as a video.
    pub fn open(path: &std::path::Path) -> Result<Self, String> {
        Ok(Self {
            reader: FrameReader::open_to_show(path).map_err(|error| error.to_string())?,
            path: path.to_path_buf(),
        })
    }

    /// [`FrameSource::open`] with a decoder of its own instead of the one the monitor shares with every other
    /// reader of the file (M6.486): for the Timeline viewer's pictures, taken here and there in a file, which moved
    /// the shared decoder away from where the monitor was playing (a stutter each time).
    ///
    /// # Errors
    ///
    /// When the file cannot be read as a video.
    pub fn open_own(path: &std::path::Path) -> Result<Self, String> {
        Ok(Self {
            reader: FrameReader::open_own(path).map_err(|error| error.to_string())?,
            path: path.to_path_buf(),
        })
    }

    /// M6.846: the same file for a disc of `fps` frames a second: [`FrameSource::frame`] gives the pictures the disc shows
    /// at its times ([`FrameReader::at_disc_fps`]).
    #[must_use]
    pub fn at_disc_fps(mut self, fps: f64) -> Self {
        self.reader = self.reader.at_disc_fps(fps);
        self
    }

    /// Whether `path` opens without a wait: it is open already (or was found not to be a video). When it is not,
    /// it is opened on a thread of its own from here on, and this is asked again later.
    #[must_use]
    pub fn ready(path: &std::path::Path) -> bool {
        if disccraft_transcode::media_open(path) {
            return true;
        }
        // (M6.1419: kept open while other files are opened, as one of the last few.)
        disccraft_transcode::warm_to_show(path);
        false
    }

    /// The file it reads.
    pub fn path(&self) -> &std::path::Path {
        &self.path
    }

    /// The frame at `seconds` (clamped to the file) at `size` (width, height).
    ///
    /// # Errors
    ///
    /// When the frame cannot be decoded.
    pub fn frame(&self, seconds: f64, (width, height): (u32, u32)) -> Result<PlayerFrame, String> {
        let (width, height, rgb) = self
            .reader
            .frame_sized(seconds, width, height)
            .map_err(|error| error.to_string())?;
        Ok(PlayerFrame {
            seconds,
            width,
            height,
            rgb,
        })
    }

    /// The first frame from `seconds` on that shows something, looked for every half second before `until`
    /// (Encore's "find bright poster frames for the timeline", M6.483: a clip that fades in from black shows its
    /// first lit picture, by the rule of a new timeline's poster frame); the frame at `seconds` when none does.
    /// `go_on` is asked before each frame is decoded: when it says no, the search stops with `None` (the timeline's
    /// pictures give way to playback, which needs the computer more).
    ///
    /// # Errors
    ///
    /// When the frame at `seconds` cannot be decoded.
    pub fn lit_frame(
        &self,
        seconds: f64,
        size: (u32, u32),
        until: f64,
        go_on: &dyn Fn() -> bool,
    ) -> Result<Option<PlayerFrame>, String> {
        /// How many half seconds are looked at, at most (ten seconds).
        const STEPS: u32 = 20;
        if !go_on() {
            return Ok(None);
        }
        let first = self.frame(seconds, size)?;
        if disccraft_transcode::is_poster_lit(&first.rgb) {
            return Ok(Some(first));
        }
        for step in 1..=STEPS {
            let at = seconds + f64::from(step) * disccraft_transcode::POSTER_STEP_SECONDS;
            // Also stops for an `until` that is not a number.
            if at.partial_cmp(&until) != Some(std::cmp::Ordering::Less) {
                break;
            }
            if !go_on() {
                return Ok(None);
            }
            match self.frame(at, size) {
                Ok(frame) if disccraft_transcode::is_poster_lit(&frame.rgb) => {
                    return Ok(Some(frame));
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
        Ok(Some(first))
    }
}

/// The name a Timeline viewer picture is remembered under (letters and digits, as the cache asks): its size and
/// where it was looked for, in milliseconds; and that the video at `path` is shown mirrored (M6.959: its pictures were
/// remembered as they are coded) or has HDR or wide colours (M6.1096: they were remembered in an ordinary video's), or
/// is an MPEG-2 video elementary stream (M6.1228: from an I picture without a sequence header to the next GOP, the next
/// GOP's picture was remembered before M6.1224). Opens the file when its colours are not known yet.
fn timeline_picture_kind(
    path: &std::path::Path,
    (seconds, until): (f64, f64),
    (width, height): (u32, u32),
) -> String {
    // `as` saturates; the times are a file's seconds.
    let ms = |value: f64| {
        if value.is_finite() {
            (value.max(0.0) * 1000.0).round() as u64
        } else {
            0
        }
    };
    let mirrored = if disccraft_transcode::is_mirrored(path) {
        "m"
    } else {
        ""
    };
    let wide = if disccraft_transcode::is_bright_film(path) {
        "b"
    } else if disccraft_transcode::has_wide_colours(path) {
        "w"
    } else {
        ""
    };
    let stream = if disccraft_transcode::is_mpeg2_stream(path) {
        "e"
    } else {
        ""
    };
    // M9.182: of a video whose colours the media readers read otherwise now.
    let read = if disccraft_transcode::colours_read_otherwise(path) {
        "o"
    } else {
        ""
    };
    format!(
        "tlpic{width}x{height}a{}b{}{mirrored}{wide}{stream}{read}",
        ms(seconds),
        ms(until)
    )
}

/// A picture of the Timeline viewer ([`FrameSource::lit_frame`] at `seconds` before `until`, at `size`) remembered
/// from an earlier run (M6.486): a project opens with its pictures at once instead of decoding them again.
#[must_use]
pub fn remembered_timeline_picture(
    path: &std::path::Path,
    seconds: f64,
    until: f64,
    size: (u32, u32),
) -> Option<PlayerFrame> {
    let blob = disccraft_transcode::cached_blob(
        &timeline_picture_kind(path, (seconds, until), size),
        path,
    )?;
    picture_from_blob(&blob, seconds, size)
}

/// Remembers a picture of the Timeline viewer for [`remembered_timeline_picture`] (with the file's other facts,
/// when the application keeps them).
pub fn remember_timeline_picture(
    path: &std::path::Path,
    (seconds, until): (f64, f64),
    size: (u32, u32),
    frame: &PlayerFrame,
) {
    disccraft_transcode::store_blob(
        &timeline_picture_kind(path, (seconds, until), size),
        path,
        &picture_blob(frame),
    );
}

/// A picture as it is kept on disk: its width and height (little-endian) and its RGB24 pixels.
fn picture_blob(frame: &PlayerFrame) -> Vec<u8> {
    let mut blob = Vec::with_capacity(frame.rgb.len().saturating_add(8));
    blob.extend_from_slice(&frame.width.to_le_bytes());
    blob.extend_from_slice(&frame.height.to_le_bytes());
    blob.extend_from_slice(&frame.rgb);
    blob
}

/// The picture kept in `blob` ([`picture_blob`]) when it is whole and no larger than `size`: a file changed or cut
/// short on disk gives nothing (and the picture is decoded again).
fn picture_from_blob(blob: &[u8], seconds: f64, size: (u32, u32)) -> Option<PlayerFrame> {
    let width = u32::from_le_bytes(blob.get(0..4)?.try_into().ok()?);
    let height = u32::from_le_bytes(blob.get(4..8)?.try_into().ok()?);
    let rgb = blob.get(8..)?;
    let expected = usize::try_from(
        u64::from(width)
            .checked_mul(u64::from(height))?
            .checked_mul(3)?,
    )
    .ok()?;
    if width == 0 || height == 0 || width > size.0 || height > size.1 || rgb.len() != expected {
        return None;
    }
    Some(PlayerFrame {
        seconds,
        width,
        height,
        rgb: rgb.to_vec(),
    })
}

/// What a [`FrameLoader`]'s frame is of.
#[derive(Clone, Debug, PartialEq)]
pub enum FrameOf {
    /// A video file.
    File(PathBuf),
    /// M6.1424: a slideshow, drawn as its build draws it.
    Show(Arc<ViewedShow>),
}

/// One still frame asked of a [`FrameLoader`].
#[derive(Clone, Debug, PartialEq)]
pub struct FrameRequest {
    /// The video file, or a slideshow.
    pub of: FrameOf,
    /// The frame's time in the file or the show, seconds.
    pub seconds: f64,
    /// The size it is wanted at (width, height).
    pub size: (u32, u32),
    /// The disc's frames a second: the picture is the one the disc shows at that time (M6.846).
    pub fps: f64,
    /// The caller's name for it (an asset and a frame number, say), given back with the frame.
    pub key: (u64, i64),
}

#[derive(Default)]
struct LoaderState {
    /// The newest frame asked for and not yet started on.
    request: Option<FrameRequest>,
    /// The last frame decoded and not yet taken.
    result: Option<(FrameRequest, Result<PlayerFrame, String>)>,
    /// A frame is being decoded.
    working: bool,
    /// M6.1443: the frame being decoded is not wanted any more ([`FrameLoader::forget`]).
    forgotten: bool,
    /// The loader was dropped.
    closed: bool,
}

/// Decodes the monitor's still frames on a thread of its own, so the interface never waits for a decoder (or for
/// a long file to open). Only the newest request is kept: while a frame is being decoded, a later request
/// replaces the one waiting, as scrubbing asks for frame after frame.
pub struct FrameLoader {
    state: Arc<(Mutex<LoaderState>, std::sync::Condvar)>,
}

impl std::fmt::Debug for FrameLoader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FrameLoader").finish_non_exhaustive()
    }
}

impl Default for FrameLoader {
    fn default() -> Self {
        Self::new()
    }
}

impl FrameLoader {
    /// Starts the loader's thread (when it cannot be started, requests are answered with an error).
    #[must_use]
    pub fn new() -> Self {
        let state = Arc::new((
            Mutex::new(LoaderState::default()),
            std::sync::Condvar::new(),
        ));
        let worker = Arc::clone(&state);
        let spawned = thread::Builder::new()
            .name("disccraft-frames".to_string())
            .spawn(move || {
                front::raise();
                load_frames(&worker);
            });
        if spawned.is_err()
            && let Ok(mut state) = state.0.lock()
        {
            state.closed = true;
        }
        Self { state }
    }

    /// Asks for a frame, in place of a request that is still waiting.
    pub fn request(&self, request: FrameRequest) {
        let Ok(mut state) = self.state.0.lock() else {
            return;
        };
        if state.closed {
            let error = Err("the frame loader is not running".to_string());
            state.result = Some((request, error));
            return;
        }
        state.request = Some(request);
        self.state.1.notify_one();
    }

    /// The newest decoded frame (or why it could not be decoded) since the last call, with its request.
    pub fn take(&self) -> Option<(FrameRequest, Result<PlayerFrame, String>)> {
        self.state.0.lock().ok()?.result.take()
    }

    /// M6.1443: gives up what was asked for: the frame waiting, the one being decoded and the one not taken yet.
    pub fn forget(&self) {
        if let Ok(mut state) = self.state.0.lock() {
            state.request = None;
            state.result = None;
            state.forgotten = state.working;
        }
    }

    /// Whether a frame is waiting or being decoded.
    #[must_use]
    pub fn busy(&self) -> bool {
        self.state
            .0
            .lock()
            .is_ok_and(|state| state.working || state.request.is_some())
    }
}

impl Drop for FrameLoader {
    fn drop(&mut self) {
        if let Ok(mut state) = self.state.0.lock() {
            state.closed = true;
            state.request = None;
        }
        self.state.1.notify_one();
    }
}

/// The loader's thread: decode the newest request, keeping the file open for the next.
fn load_frames(shared: &(Mutex<LoaderState>, std::sync::Condvar)) {
    let mut source: Option<(FrameSource, f64)> = None;
    let mut slides: Option<ShowPictures> = None;
    loop {
        let request = {
            let Ok(mut state) = shared.0.lock() else {
                return;
            };
            loop {
                if state.closed {
                    return;
                }
                if let Some(request) = state.request.take() {
                    state.working = true;
                    state.forgotten = false;
                    break request;
                }
                state = match shared.1.wait(state) {
                    Ok(state) => state,
                    Err(_) => return,
                };
            }
        };
        let decoded = catch_unwind(AssertUnwindSafe(|| {
            let path = match &request.of {
                FrameOf::File(path) => path,
                FrameOf::Show(show) => {
                    source = None;
                    let mut open = slides
                        .take()
                        .filter(|open| Arc::ptr_eq(open.show(), show))
                        .unwrap_or_else(|| ShowPictures::new(Arc::clone(show)));
                    let number = show_frame_number(request.seconds, show.fps());
                    let made = front::in_front(|| open.frame(number, request.size));
                    slides = Some(open);
                    let (rgb, _) = made.map_err(|error| error.to_string())?;
                    return Ok(PlayerFrame {
                        seconds: request.seconds,
                        width: request.size.0,
                        height: request.size.1,
                        rgb,
                    });
                }
            };
            slides = None;
            if source
                .as_ref()
                .is_none_or(|(open, fps)| open.path() != path.as_path() || *fps != request.fps)
            {
                source = None;
                let open = FrameSource::open(path)?.at_disc_fps(request.fps);
                source = Some((open, request.fps));
            }
            match &source {
                Some((open, _)) => front::in_front(|| open.frame(request.seconds, request.size)),
                None => Err("the video is not open".to_string()),
            }
        }))
        .unwrap_or_else(|_| Err("the frame decoder stopped unexpectedly".to_string()));
        let Ok(mut state) = shared.0.lock() else {
            return;
        };
        state.working = false;
        if !std::mem::take(&mut state.forgotten) {
            state.result = Some((request, decoded));
        }
    }
}

/// Where playback is.
#[derive(Clone, Debug, PartialEq)]
pub enum PlayerStatus {
    /// Frames are coming.
    Playing,
    /// The end of the video was reached.
    Ended,
    /// The video could not be decoded (or the worker failed).
    Failed(String),
}

/// What a player's worker shows: the pictures of a file, or black up to a time in seconds (M6.1323).
#[derive(Debug)]
enum Picture {
    /// A file, to its end, or (M6.1466) up to a time of it before that.
    File(PathBuf, Option<f64>),
    /// M6.1393: a file whose last picture is held after its pictures, up to a time of the file.
    Held(PathBuf, f64),
    Black(f64),
    /// M6.1336: a still clip's frame (width, height, RGB) up to a time.
    Still((u32, u32, Vec<u8>), f64),
    /// M6.1585: a still clip's picture, its frame made on the worker, up to a time.
    StillClip(StillClip, f64),
    /// M6.1424: a slideshow, to its end.
    Show(Arc<ViewedShow>),
}

#[derive(Debug)]
struct Shared {
    frame: Option<PlayerFrame>,
    status: PlayerStatus,
    /// Why only the sound plays, when the picture cannot be decoded.
    no_picture: Option<String>,
    /// M6.1576: why a picture after the first could not be made (the one before stayed up), until it is taken
    /// ([`Player::take_unmade`]); and whether one was taken: it is said once a playback.
    unmade: Option<String>,
    unmade_taken: bool,
    /// M6.1585: the time of the file where its playback ends, and how long that is on its clock, once the file is open
    /// ([`Player::file_end`], [`Player::length`]).
    end: Option<(f64, f64)>,
    /// M6.1674: when the picture in `frame` was handed over, of black and of a still ([`Player::take_frame_handed`]).
    #[cfg(test)]
    handed_at: Option<Instant>,
}

/// Real-time playback of one video file.
#[derive(Debug)]
pub struct Player {
    shared: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    audio: Option<(AudioFeed, Option<JoinHandle<()>>)>,
    clock: Arc<Clock>,
}

impl Player {
    /// Starts playing `path` from `from_seconds` at `fps` frames per second, without sound.
    pub fn start(path: PathBuf, from_seconds: f64, fps: f64) -> Self {
        Self::start_with_audio(path, None, from_seconds, fps)
    }

    /// Starts playing `path` from `from_seconds` at `fps` frames per second, with the sound of `audio` from the
    /// same position for the output to take ([`Player::audio`]).
    pub fn start_with_audio(
        path: PathBuf,
        audio: Option<PlayerAudio>,
        from_seconds: f64,
        fps: f64,
    ) -> Self {
        Self::start_sized(path, audio, from_seconds, fps, None)
    }

    /// [`Player::start_with_audio`], with the frames at `size` (width, height; square pixels, the picture fitted in
    /// with bars, as a Blu-ray HD title shows) instead of the 720 x 480 letterboxed frame.
    pub fn start_sized(
        path: PathBuf,
        audio: Option<PlayerAudio>,
        from_seconds: f64,
        fps: f64,
        size: Option<(u32, u32)>,
    ) -> Self {
        Self::start_at_speed((path, audio), (from_seconds, None), fps, size, 1.0)
    }

    /// [`Player::start_sized`] at `speed` times real time (M6.427; 0.5 half speed, 2 twice as fast, within
    /// 0.25 to 16). The sound keeps its pitch, and is not played above [`MAX_HEARD_SPEED`].
    ///
    /// M6.1466: up to `until` seconds of the file when that is before its end (a clip whose out point is trimmed): the last
    /// picture shown is the one before it, the file's own sound (an audio without a place of its own, [`PlayerAudio::from`])
    /// ends there, and then the playback has [`PlayerStatus::Ended`].
    pub fn start_at_speed(
        (path, audio): (PathBuf, Option<PlayerAudio>),
        (from_seconds, until): (f64, Option<f64>),
        fps: f64,
        size: Option<(u32, u32)>,
        speed: f64,
    ) -> Self {
        Self::start_with(
            (Picture::File(path, until), audio),
            from_seconds,
            (fps, None),
            size,
            speed,
        )
    }

    /// M6.1495: makes a playback of `path` ready and keeps it back until [`Player::go`]: its worker opens the file and
    /// decodes the first picture, and its sound is decoded [`AUDIO_AHEAD`] ahead. After that it plays as
    /// [`Player::start_at_speed`], or, when the last picture is `held`, as [`Player::start_held`] (up to `until`, or to the
    /// file's end without one). For the clip after the one that plays: the next does not wait for its file at the join.
    ///
    /// Dropped before it is let go, it does not wait for its workers. M6.1515: without a `path` it is black
    /// ([`Player::start_black`], up to `until`). M6.1528: with `fields`, as [`Player::start_fields`].
    pub fn start_ready(
        (path, audio): (Option<PathBuf>, Option<PlayerAudio>),
        (from_seconds, until, held): (f64, Option<f64>, bool),
        (fps, fields): (f64, Option<bool>),
        size: Option<(u32, u32)>,
        speed: f64,
    ) -> Self {
        let picture = match (path, until) {
            (None, until) => Picture::Black(until.unwrap_or(from_seconds)),
            (Some(path), Some(until)) if held => Picture::Held(path, until),
            (Some(path), until) => Picture::File(path, until),
        };
        Self::start_on(
            Clock::kept_back(),
            (picture, audio),
            from_seconds,
            (fps, fields),
            size,
            speed,
        )
    }

    /// M6.1515: [`Self::go`] for a playback that goes on where `before` ends, `length` seconds after its first picture: the
    /// clock runs on, and with it the picture and the sound, when this one is ready and it is not long past that; otherwise
    /// this one starts now. (Each started then: the time that took, up to 0.03 s on a computer with nothing else to do, was
    /// added at every join.)
    pub fn go_on(&self, before: &Self, length: f64) {
        // (M6.1521: not when the pictures of `before` were over long before that.)
        if before.clock.left(length) <= JOIN_LATE {
            let _ = self.clock.follow(&before.clock, length);
        }
        self.go();
    }

    /// How many seconds ago the playback was `length` seconds after its first picture (M6.1521): 0 before that, and
    /// not counting what the picture waits for the sound. More than a moment when its decoder is slow: its last picture is
    /// still to come.
    pub fn over_for(&self, length: f64) -> f64 {
        let delay = f64::from_bits(self.clock.delay.load(Ordering::Relaxed));
        self.clock
            .seconds()
            .map_or(0.0, |now| (now - delay - length).max(0.0))
    }

    /// Ends the playback without waiting for its workers, which are behind (M6.1521), or which what comes next does not need to
    /// have ended (M6.1538): they end on their own.
    pub fn leave(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.worker = None;
        self.audio = None;
    }

    /// Lets a playback go that was made ready ([`Player::start_ready`]); any other plays already.
    pub fn go(&self) {
        self.clock.kept_back.store(false, Ordering::Release);
        if let Some(worker) = &self.worker {
            worker.thread().unpark();
        }
    }

    /// M6.1654: whether its first picture is there: one made ready ([`Player::start_ready`]) may start at any moment, and the sound
    /// given to follow another ([`AudioOutlet::then`]) goes on from there when the output comes to it.
    #[must_use]
    pub fn is_ready(&self) -> bool {
        self.clock.ready.load(Ordering::Acquire)
    }

    /// M6.1323: plays black from `from_seconds` up to `until` seconds (a gap between a timeline's clips, which the disc
    /// plays black, as Encore's Monitor plays it through), with the sound of `audio`, at `speed` as
    /// [`Player::start_at_speed`]: a black frame of the shape of `size` tells the time of each frame, and then the
    /// playback has [`PlayerStatus::Ended`].
    pub fn start_black(
        audio: Option<PlayerAudio>,
        (from_seconds, until): (f64, f64),
        fps: f64,
        size: Option<(u32, u32)>,
        speed: f64,
    ) -> Self {
        Self::start_with(
            (Picture::Black(until), audio),
            from_seconds,
            (fps, None),
            size,
            speed,
        )
    }

    /// M6.1336: shows the frame `still` (width, height and RGB: a still clip's picture as the disc shows it) from
    /// `from_seconds` up to `until` seconds, as [`Player::start_black`] shows black.
    pub fn start_still(
        (still, audio): ((u32, u32, Vec<u8>), Option<PlayerAudio>),
        (from_seconds, until): (f64, f64),
        fps: f64,
        speed: f64,
    ) -> Self {
        Self::start_with(
            (Picture::Still(still, until), audio),
            from_seconds,
            (fps, None),
            None,
            speed,
        )
    }

    /// M6.1585: [`Self::start_still`] of still clip `still`, whose frame is made on the player's thread (it was made on the
    /// window's, at the join, and the sound waited for it); `ready`: as [`Self::start_ready`], kept back until it is let go
    /// ([`Self::go`], [`Self::go_on`]). A picture that cannot be made is black, and [`Self::no_picture`] says why.
    pub fn start_still_clip(
        (still, audio): (StillClip, Option<PlayerAudio>),
        (from_seconds, until): (f64, f64),
        fps: f64,
        speed: f64,
        ready: bool,
    ) -> Self {
        let clock = if ready {
            Clock::kept_back()
        } else {
            Clock::default()
        };
        Self::start_on(
            clock,
            (Picture::StillClip(still, until), audio),
            from_seconds,
            (fps, None),
            None,
            speed,
        )
    }

    /// M6.1424: plays slideshow `show` from `from_seconds` to its end at `size`, with the sound of `audio`, at `speed` as
    /// [`Player::start_at_speed`]: each frame drawn as the show's build draws it. Frames that take longer to draw than they
    /// last are left out; the sound goes on. A slide that cannot be read is black ([`Player::no_picture`] says why).
    pub fn start_show(
        show: Arc<ViewedShow>,
        audio: Option<PlayerAudio>,
        from_seconds: f64,
        size: (u32, u32),
        speed: f64,
    ) -> Self {
        let fps = show.fps();
        Self::start_with(
            (Picture::Show(show), audio),
            from_seconds,
            (fps, None),
            Some(size),
            speed,
        )
    }

    /// M6.1393: [`Player::start_fields`] of a video whose last picture is held after its pictures up to `until` seconds of
    /// its file (a QuickTime movie whose sound plays on after them, as Encore CS6 holds it: [`crate::held_seconds`]), at
    /// `speed` as [`Player::start_at_speed`]: the picture stays on to there, with the sound, and then the playback has
    /// [`PlayerStatus::Ended`]. (M6.1466: also there when that is before its last picture, its clip trimmed.)
    pub fn start_held(
        (path, audio): (PathBuf, Option<PlayerAudio>),
        (from_seconds, until): (f64, f64),
        (fps, top_first): (f64, Option<bool>),
        (size, speed): (Option<(u32, u32)>, f64),
    ) -> Self {
        Self::start_with(
            (Picture::Held(path, until), audio),
            from_seconds,
            (fps, top_first),
            size,
            speed,
        )
    }

    /// [`Player::start_sized`] of a video that is interlaced on the disc, its fields shown one after the other (M6.574:
    /// twice `fps` pictures a second, each field a whole picture, as a TV shows an interlaced disc): `top_first` when the
    /// top field of each frame comes first ([`kept_fields`]). Without a `size`, frames are shown. Up to `until` as
    /// [`Player::start_at_speed`].
    pub fn start_fields(
        (path, audio): (PathBuf, Option<PlayerAudio>),
        (from_seconds, until): (f64, Option<f64>),
        fps: f64,
        size: Option<(u32, u32)>,
        top_first: Option<bool>,
    ) -> Self {
        Self::start_with(
            (Picture::File(path, until), audio),
            from_seconds,
            (fps, top_first),
            size,
            1.0,
        )
    }

    /// Starts the worker and the sound: frames at `fps` a second, or their fields (`fields`: the top one first or
    /// not).
    fn start_with(
        what: (Picture, Option<PlayerAudio>),
        from_seconds: f64,
        rate: (f64, Option<bool>),
        size: Option<(u32, u32)>,
        speed: f64,
    ) -> Self {
        Self::start_on(Clock::default(), what, from_seconds, rate, size, speed)
    }

    /// [`Self::start_with`] on `clock`.
    fn start_on(
        clock: Clock,
        (picture, audio): (Picture, Option<PlayerAudio>),
        from_seconds: f64,
        (fps, fields): (f64, Option<bool>),
        size: Option<(u32, u32)>,
        speed: f64,
    ) -> Self {
        let speed = usable_speed(speed);
        let fields = fields.filter(|_| size.is_some());
        let shared = Arc::new(Mutex::new(Shared {
            frame: None,
            status: PlayerStatus::Playing,
            no_picture: None,
            unmade: None,
            unmade_taken: false,
            end: None,
            #[cfg(test)]
            handed_at: None,
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let clock = Arc::new(clock);
        let worker_shared = Arc::clone(&shared);
        let worker_stop = Arc::clone(&stop);
        let worker_clock = Arc::clone(&clock);
        let from = if from_seconds.is_finite() {
            from_seconds.max(0.0)
        } else {
            0.0
        };
        let fps = if fps.is_finite() && fps > 0.0 {
            fps
        } else {
            30.0
        };
        // With sound to play, a picture that cannot be decoded does not stop the playback.
        let sound = audio.is_some();
        // M6.1466: where the picture ends in its file, and its own sound with it.
        let own_end = match &picture {
            Picture::File(_, until) => *until,
            Picture::Held(_, until) => Some(*until),
            Picture::Black(_) | Picture::Still(..) | Picture::StillClip(..) | Picture::Show(_) => {
                None
            }
        };

        // M6.1733: a file its workers read that is closed after this is let go of again as they end ([`let_go_if_closed`]).
        let closes = disccraft_transcode::closes_so_far();
        let going = match &picture {
            Picture::File(path, _) | Picture::Held(path, _) => held_opens::going(path),
            _ => None,
        };
        let worker = thread::Builder::new()
            .name("disccraft-player".to_string())
            .spawn(move || {
                front::raise();
                let result = catch_unwind(AssertUnwindSafe(|| match &picture {
                    Picture::File(path, until) => play(
                        path,
                        ((from, End::At(*until)), (fps, fields), size, sound, speed),
                        &worker_shared,
                        &worker_stop,
                        &worker_clock,
                    ),
                    Picture::Held(path, until) => play(
                        path,
                        ((from, End::Held(*until)), (fps, fields), size, sound, speed),
                        &worker_shared,
                        &worker_stop,
                        &worker_clock,
                    ),
                    Picture::Black(until) => Ok(play_black(
                        (from, *until),
                        (fps, size, speed),
                        &worker_shared,
                        &worker_stop,
                        &worker_clock,
                    )),
                    Picture::Show(show) => Ok(play_show(
                        show,
                        from,
                        (size, speed),
                        &worker_shared,
                        (&worker_stop, &worker_clock),
                    )),
                    Picture::Still(still, until) => Ok(play_held(
                        (from, *until),
                        (fps, speed),
                        still,
                        &worker_shared,
                        (&worker_stop, &worker_clock),
                    )),
                    Picture::StillClip(still, until) => match still.frame() {
                        Ok(frame) => Ok(play_held(
                            (from, *until),
                            (fps, speed),
                            &frame,
                            &worker_shared,
                            (&worker_stop, &worker_clock),
                        )),
                        Err(message) => {
                            if let Ok(mut shared) = worker_shared.lock() {
                                shared.no_picture = Some(message);
                            }
                            Ok(play_black(
                                (from, *until),
                                (fps, Some(still.size), speed),
                                &worker_shared,
                                &worker_stop,
                                &worker_clock,
                            ))
                        }
                    },
                }));
                worker_clock.hands(f64::INFINITY);
                let status = match result {
                    Ok(Ok(status)) => status,
                    Ok(Err(message)) => PlayerStatus::Failed(message),
                    Err(_) => PlayerStatus::Failed("the player stopped unexpectedly".to_string()),
                };
                set_status(&worker_shared, status);
                if let Picture::File(path, _) | Picture::Held(path, _) = &picture {
                    let_go_if_closed(closes, [path.as_path()]);
                    held_opens::ended(path);
                }
                drop(going);
            });
        let worker = match worker {
            Ok(handle) => {
                // M6.1698: it comes first from now on, not only once it first runs.
                front::raise_started(&handle);
                Some(handle)
            }
            Err(error) => {
                set_status(&shared, PlayerStatus::Failed(error.to_string()));
                None
            }
        };

        let audio = audio
            .filter(|audio| AUDIO_RATES.contains(&audio.rate) && speed <= MAX_HEARD_SPEED)
            .map(|audio| {
                let place = audio.from.filter(|at| at.is_finite());
                let own_end = own_end.filter(|_| place.is_none());
                start_audio(
                    audio,
                    (place.unwrap_or(from), own_end),
                    (Arc::clone(&clock), speed),
                    &stop,
                )
            });

        Self {
            shared,
            stop,
            worker,
            audio,
            clock,
        }
    }

    /// The sound for the audio output, when the player was started with some.
    pub fn audio(&self) -> Option<AudioFeed> {
        self.audio.as_ref().map(|(feed, _)| feed.clone())
    }

    /// Why only the sound is playing, when the picture cannot be decoded (the frames are black then).
    pub fn no_picture(&self) -> Option<String> {
        self.shared
            .lock()
            .ok()
            .and_then(|shared| shared.no_picture.clone())
    }

    /// M6.1576: why a picture of the file after the first could not be made, once a playback: the picture before it stayed up,
    /// and the playback went on (it failed there before). `None` before that, and once it was taken.
    pub fn take_unmade(&self) -> Option<String> {
        let mut shared = self.shared.lock().ok()?;
        let message = shared.unmade.take()?;
        shared.unmade_taken = true;
        Some(message)
    }

    /// M6.1585: the time of its file where the playback ends: the end of the file's pictures, or where it was told to end
    /// before that (or to hold its last picture to); once the file is open. `None` before that, and for one that plays no
    /// file. (Past the last picture shown, when the last pictures could not be made.)
    pub fn file_end(&self) -> Option<f64> {
        let end = self.shared.lock().ok().and_then(|shared| shared.end);
        end.map(|(end, _)| end)
    }

    /// M6.1585: how long the playback is on its clock, from its first picture to the end of its file's playback
    /// ([`Self::file_end`]), as time passes; once the file is open.
    pub fn length(&self) -> Option<f64> {
        let end = self.shared.lock().ok().and_then(|shared| shared.end);
        end.map(|(_, length)| length)
    }

    /// The newest frame since the last call, if any.
    pub fn take_frame(&self) -> Option<PlayerFrame> {
        self.shared
            .lock()
            .ok()
            .and_then(|mut shared| shared.frame.take())
    }

    /// M6.1674: [`Self::take_frame`], and when it was handed over (of black and of a still): what a test times the picture by,
    /// as its own thread may take it later on a busy computer.
    #[cfg(test)]
    fn take_frame_handed(&self) -> Option<(PlayerFrame, Option<Instant>)> {
        let mut shared = self.shared.lock().ok()?;
        let frame = shared.frame.take()?;
        Some((frame, shared.handed_at.take()))
    }

    /// Where playback is.
    pub fn status(&self) -> PlayerStatus {
        self.shared.lock().map_or_else(
            |_| PlayerStatus::Failed("the player state is unavailable".to_string()),
            |shared| shared.status.clone(),
        )
    }

    /// The newest frame since the last look, if any, and where playback is, both of one moment: with
    /// [`PlayerStatus::Ended`] comes the last frame, when it was not taken before (M6.1460: asked for one after the other,
    /// the frames handed in between the two were lost with the player).
    pub fn poll(&self) -> (Option<PlayerFrame>, PlayerStatus) {
        self.shared.lock().map_or_else(
            |_| {
                let message = "the player state is unavailable".to_string();
                (None, PlayerStatus::Failed(message))
            },
            |mut shared| (shared.frame.take(), shared.status.clone()),
        )
    }

    /// M6.1576: where the playback is, in words, for a test that waits too long for it: whether it is kept back and has its first
    /// picture, how long its clock has run, up to when its pictures were handed over, how much sound is decoded ahead, whether
    /// its workers have ended, and its status. (Nothing here waits for a lock that another thread holds.)
    #[must_use]
    pub fn told(&self) -> String {
        let clock = &self.clock;
        let worker = |worker: Option<&JoinHandle<()>>| match worker {
            None => "none",
            Some(worker) if worker.is_finished() => "ended",
            Some(_) => "running",
        };
        let sound = self
            .audio
            .as_ref()
            .map(|(feed, _)| match feed.shared.queue.try_lock() {
                Ok(queue) => format!(
                    "{} frames ahead, {} taken, done {}, error {:?}",
                    queue.samples.len() / 2,
                    queue.taken,
                    queue.done,
                    queue.error
                ),
                Err(_) => "(held)".to_owned(),
            });
        let status = match self.shared.try_lock() {
            Ok(shared) => format!("{:?}", shared.status),
            Err(_) => "(held)".to_owned(),
        };
        format!(
            "kept back {}, first picture {}, clock {:?} s, handed up to {:.3} s, picture delay {:.3} s, worker {}, sound worker \
             {} ({}), status {status}",
            clock.kept_back.load(Ordering::Acquire),
            clock.ready.load(Ordering::Acquire),
            clock.seconds(),
            f64::from_bits(clock.handed.load(Ordering::Relaxed)),
            f64::from_bits(clock.delay.load(Ordering::Relaxed)),
            worker(self.worker.as_ref()),
            worker(self.audio.as_ref().and_then(|(_, worker)| worker.as_ref())),
            sound.as_deref().unwrap_or("no sound"),
        )
    }

    /// Stops playback and waits for the workers.
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        if let Some(worker) = self.audio.as_mut().and_then(|(_, worker)| worker.take()) {
            let _ = worker.join();
        }
    }
}

/// How long dropping a player waits for its workers to see the stop before it leaves them to end on their own
/// (M6.669). A worker sees it within a frame; one still opening a long file or seeking far into it does not.
const DROP_WAIT: Duration = Duration::from_millis(300);

impl Drop for Player {
    /// Tells the workers to stop and waits [`DROP_WAIT`] at most (M6.669): waiting for them to end held the window
    /// for as long as a worker was opening a long file or seeking into it, when the playback was stopped or the
    /// playhead moved just after it started. A worker left running ends at its next look at the stop.
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if self.clock.kept_back.load(Ordering::Acquire) {
            // M6.1495: made ready for later, and not wanted after all: its workers end on their own.
            if let Some(worker) = &self.worker {
                worker.thread().unpark();
            }
            return;
        }
        let deadline = Instant::now() + DROP_WAIT;
        let audio = self.audio.as_mut().and_then(|(_, worker)| worker.take());
        for worker in self.worker.take().into_iter().chain(audio) {
            while !worker.is_finished() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(2));
            }
            if worker.is_finished() {
                let _ = worker.join();
            }
        }
    }
}

/// M6.1733: lets go of the media files `paths` that a player's worker read (kept open by `disccraft_transcode`, for whatever asks
/// for them next), when one was closed since [`disccraft_transcode::closes_so_far`] said `closes`, as the player was made: the
/// project preview, closed, closes the files of the build's cache it played, and a worker of a player let go of then (one made
/// ready to come next) that opened its file only after that, as a busy computer let it, opened it again for good. It stayed open
/// until DiscCraft quit, and on Windows the cache's folder could not be renamed, moved or deleted (the project's, when it was
/// closed: its files, and their drive could not be taken out). M6.1739: not as a close of its own
/// ([`disccraft_transcode::let_go_if_closed`]): each player of the file made before it did it again as it ended, and so on, and
/// the file was opened anew again and again while it played.
fn let_go_if_closed<'a>(closes: u64, paths: impl IntoIterator<Item = &'a std::path::Path>) {
    for path in paths {
        disccraft_transcode::let_go_if_closed(closes, path);
    }
}

fn set_status(shared: &Mutex<Shared>, status: PlayerStatus) {
    if let Ok(mut shared) = shared.lock() {
        // A failure or the end is final; keep the first one.
        if shared.status == PlayerStatus::Playing {
            shared.status = status;
        }
    }
}

/// Starts the audio worker: it decodes `audio` from `from` seconds into the feed's queue, ahead of the clock.
fn start_audio(
    audio: PlayerAudio,
    from: (f64, Option<f64>),
    (clock, speed): (Arc<Clock>, f64),
    stop: &Arc<AtomicBool>,
) -> (AudioFeed, Option<JoinHandle<()>>) {
    let feed = AudioFeed {
        shared: Arc::new(AudioShared {
            rate: audio.rate,
            speed,
            place: from,
            clock,
            queue: Mutex::new(AudioQueue::default()),
            waits: AtomicBool::new(false),
        }),
    };
    let worker_feed = feed.clone();
    let worker_stop = Arc::clone(stop);
    let closes = disccraft_transcode::closes_so_far();
    let worker = thread::Builder::new()
        .name("disccraft-player-audio".to_string())
        .spawn(move || {
            front::raise();
            let result = catch_unwind(AssertUnwindSafe(|| {
                decode_audio(&audio, from, &worker_feed.shared, &worker_stop)
            }));
            let error = match result {
                Ok(Ok(())) => None,
                Ok(Err(message)) => Some(message),
                Err(_) => Some("the audio decoder stopped unexpectedly".to_string()),
            };
            if let Ok(mut queue) = worker_feed.shared.queue.lock() {
                queue.done = true;
                queue.error = error;
            }
            // (M6.1733: as the picture's worker does.)
            let parts = audio.parts.iter().map(|part| part.path.as_path());
            let_go_if_closed(closes, std::iter::once(audio.path.as_path()).chain(parts));
        });
    match worker {
        Ok(handle) => {
            front::raise_started(&handle);
            (feed, Some(handle))
        }
        Err(error) => {
            if let Ok(mut queue) = feed.shared.queue.lock() {
                queue.done = true;
                queue.error = Some(error.to_string());
            }
            (feed, None)
        }
    }
}

/// The audio worker: keep [`AUDIO_AHEAD`] seconds decoded past what was taken, until the end or a stop.
fn decode_audio(
    audio: &PlayerAudio,
    (from, own_end): (f64, Option<f64>),
    shared: &AudioShared,
    stop: &AtomicBool,
) -> Result<(), String> {
    // One part: the file from `from` (a negative `from` is silence first), up to the trimmed out point.
    let whole;
    let parts: &[PlayerAudioPart] = if audio.parts.is_empty() {
        whole = [PlayerAudioPart {
            path: audio.path.clone(),
            silence: (-from).max(0.0),
            from: from.max(0.0),
            until: audio.until,
            stream: audio.stream,
        }];
        &whole
    } else {
        &audio.parts
    };
    // At a speed other than 1, the sound goes into the queue already played at that speed (M6.427).
    let mut stretch = TimeStretch::new(shared.speed, audio.rate);
    for part in parts {
        if !decode_audio_part((part, own_end), audio.rate, shared, stop, &mut stretch)? {
            return Ok(());
        }
    }
    if let Some(stretch) = stretch.as_mut() {
        let rest = stretch.finish();
        let mut queue = shared.queue.lock().map_err(|error| error.to_string())?;
        queue.samples.extend(rest);
    }
    Ok(())
}

/// Decodes one part into the queue (through `stretch` when the speed is not 1); `false` when the playback was
/// stopped (no further part is wanted). M6.1466: up to `own_end` seconds of its file when that comes first (the own sound of
/// a clip whose out point is trimmed).
fn decode_audio_part(
    (part, own_end): (&PlayerAudioPart, Option<f64>),
    output_rate: u32,
    shared: &AudioShared,
    stop: &AtomicBool,
    stretch: &mut Option<TimeStretch>,
) -> Result<bool, String> {
    // What goes into the queue: the sound as it is, or played at the speed.
    let played = |stretch: &mut Option<TimeStretch>, samples: Vec<f32>| match stretch {
        Some(stretch) => stretch.push(&samples),
        None => samples,
    };
    let reader =
        AudioReader::open_stream(&part.path, part.stream).map_err(|error| error.to_string())?;
    let rate = f64::from(output_rate);
    let seconds = |value: f64| {
        if value.is_finite() {
            value.max(0.0)
        } else {
            0.0
        }
    };
    // `as` saturates; the positions are in files of at most hours.
    let mut position = (seconds(part.from) * rate) as u64;
    // Frames of silence before the sound starts.
    let mut silence = (seconds(part.silence) * rate) as u64;
    let ahead = (AUDIO_AHEAD * rate) as usize;
    let chunk = ((AUDIO_CHUNK * rate) as usize).max(1);
    // The frame the sound ends in front of, when the clip's out point is trimmed.
    let end = [part.until, own_end]
        .into_iter()
        .flatten()
        .filter(|until| until.is_finite())
        .map(|until| (until.max(0.0) * rate) as u64)
        .min();
    // M6.1380: the sound of a video that goes on after its last picture is read on to there (the reader ends the file there).
    let past = part
        .until
        .is_some_and(|until| until > reader.duration_seconds())
        && disccraft_transcode::sound_past_pictures(&part.path).is_some();
    while !stop.load(Ordering::Relaxed) {
        let queued = {
            let mut queue = shared.queue.lock().map_err(|error| error.to_string())?;
            // What the output skipped to catch up comes off the silence first, then off the sound. The output
            // counts in played frames: at a speed, that many times the speed of the file's.
            let mut skip = std::mem::take(&mut queue.skip);
            if skip > 0 && stretch.is_some() {
                // `as` saturates; the skips are of seconds at most.
                skip = (skip as f64 * shared.speed).round() as u64;
                // The sound jumps: the stretch starts again from there.
                *stretch = TimeStretch::new(shared.speed, output_rate);
            }
            let from_silence = skip.min(silence);
            silence -= from_silence;
            position = position.saturating_add(skip - from_silence);
            queue.samples.len() / 2
        };
        if queued >= ahead {
            thread::sleep(Duration::from_millis(10));
            continue;
        }
        if silence > 0 {
            let frames = silence.min(chunk as u64);
            silence -= frames;
            let samples = played(stretch, vec![0.0; frames as usize * 2]);
            let mut queue = shared.queue.lock().map_err(|error| error.to_string())?;
            queue.samples.extend(samples);
            continue;
        }
        // Up to the trimmed out point.
        let chunk = match end {
            Some(end) if position >= end => return Ok(true),
            Some(end) => chunk.min(usize::try_from(end - position).unwrap_or(chunk)),
            None => chunk,
        };
        let samples = match past {
            true => reader.read_stereo_on(position, chunk, output_rate),
            false => reader.read_stereo(position, chunk, output_rate),
        };
        let samples = samples.map_err(|error| error.to_string())?;
        let samples = match end {
            // M6.851: sound that ends before its out point is silent up to it: what follows is counted from there.
            Some(_) if samples.len() < 2 => vec![0.0; chunk.saturating_mul(2)],
            _ if samples.len() < 2 => return Ok(true),
            _ => samples,
        };
        let frames = u64::try_from(samples.len() / 2).unwrap_or(0);
        position = position.saturating_add(frames);
        let samples = played(stretch, samples);
        let mut queue = shared.queue.lock().map_err(|error| error.to_string())?;
        queue.samples.extend(samples);
    }
    Ok(false)
}

/// The size of the black frames of a playback without a picture: small, in the shape of `size`.
fn black_size(size: Option<(u32, u32)>) -> (u32, u32) {
    const WIDTH: u32 = 64;
    let (width, height) = size.filter(|(w, h)| *w > 0 && *h > 0).unwrap_or((720, 480));
    let rows = u64::from(WIDTH) * u64::from(height) / u64::from(width);
    (
        WIDTH,
        u32::try_from(rows).unwrap_or(WIDTH).clamp(1, 4 * WIDTH),
    )
}

/// The worker of a video whose picture cannot be decoded (`message` says why) but whose sound plays: the clock
/// runs to the end of the file, and a black frame tells the time of each frame.
fn play_sound_only(
    path: &std::path::Path,
    ((from, until), fps, size, speed): ((f64, End), f64, Option<(u32, u32)>, f64),
    message: &str,
    shared: &Mutex<Shared>,
    stop: &AtomicBool,
    clock: &Clock,
) -> Result<PlayerStatus, String> {
    // How long it plays: the file's length, as its header or its sound tells it.
    let end = disccraft_transcode::probe_video(path)
        .map(|probe| probe.seconds)
        .or_else(|_| disccraft_transcode::probe_audio_seconds(path))
        .map_err(|_| message.to_string())?;
    let end = until.of_file(end);
    if let Ok(mut shared) = shared.lock() {
        shared.no_picture = Some(message.to_string());
    }
    Ok(play_black(
        (from, end),
        (fps, size, speed),
        shared,
        stop,
        clock,
    ))
}

/// The worker of black from `from` up to `end` seconds ([`Player::start_black`], and a video whose picture cannot be
/// decoded): the clock runs to `end`, and a black frame of the shape of `size` tells the time of each frame.
fn play_black(
    (from, end): (f64, f64),
    (fps, size, speed): (f64, Option<(u32, u32)>, f64),
    shared: &Mutex<Shared>,
    stop: &AtomicBool,
    clock: &Clock,
) -> PlayerStatus {
    let (width, height) = black_size(size);
    let black = (
        width,
        height,
        vec![0u8; width as usize * height as usize * 3],
    );
    play_held((from, end), (fps, speed), &black, shared, (stop, clock))
}

/// The worker of [`Player::start_black`] and [`Player::start_still`]: the frame `(width, height, rgb)` for each frame's
/// time from `from` up to `end`.
fn play_held(
    (from, end): (f64, f64),
    (fps, speed): (f64, f64),
    (width, height, rgb): &(u32, u32, Vec<u8>),
    shared: &Mutex<Shared>,
    (stop, clock): (&AtomicBool, &Clock),
) -> PlayerStatus {
    if !end.is_finite() || from >= end {
        return PlayerStatus::Ended;
    }
    let (width, height) = (*width, *height);
    // (One that is kept back is a file's, whose picture could not be decoded.)
    if !clock.may_start(stop) {
        return PlayerStatus::Playing;
    }
    let started = clock.start();
    let mut shown: Option<i64> = None;
    // `as` saturates; the index only orders the frames.
    let last = last_frame_number(end, fps) as i64;
    while !stop.load(Ordering::Relaxed) {
        let now = from + clock.picture(started) * speed;
        let over = now >= end;
        if over && shown >= Some(last) {
            return PlayerStatus::Ended;
        }
        let index = if over {
            last
        } else {
            frame_number(now, fps) as i64
        };
        if shown == Some(index) {
            let next = (index.saturating_add(1)) as f64 / fps;
            thread::sleep(Duration::from_secs_f64(
                ((next - now) / speed).clamp(0.0, MAX_SLEEP.as_secs_f64()),
            ));
            continue;
        }
        if let Ok(mut shared) = shared.lock() {
            shared.frame = Some(PlayerFrame {
                seconds: index as f64 / fps,
                width,
                height,
                rgb: rgb.clone(),
            });
            #[cfg(test)]
            {
                shared.handed_at = Some(Instant::now());
            }
        }
        shown = Some(index);
    }
    PlayerStatus::Playing
}

/// The frame of a slideshow of `fps` frames a second that shows at `seconds`.
fn show_frame_number(seconds: f64, fps: f64) -> u64 {
    // `as` saturates: 0 for a time before the start or none.
    frame_number(seconds, fps) as u64
}

/// The worker of [`Player::start_show`]: the frame for the clock, until the show's end or a stop. The clock starts with the
/// first frame.
fn play_show(
    show: &Arc<ViewedShow>,
    from: f64,
    (size, speed): (Option<(u32, u32)>, f64),
    shared: &Mutex<Shared>,
    (stop, clock): (&AtomicBool, &Clock),
) -> PlayerStatus {
    let (fps, end) = (show.fps(), show.seconds());
    if from >= end {
        return PlayerStatus::Ended;
    }
    let size = size.unwrap_or((720, 480));
    // `as` saturates.
    let last = last_frame_number(end, fps) as u64;
    let mut pictures = ShowPictures::new(Arc::clone(show));
    let mut shown: Option<u64> = None;
    // A still slide's picture, drawn once for all its frames.
    let mut held: Option<(usize, Vec<u8>)> = None;
    while !stop.load(Ordering::Relaxed) {
        // (Before the first frame there is no clock yet.)
        let now = clock
            .get()
            .map_or(from, |began| from + clock.picture(began) * speed);
        let over = now >= end;
        let number = if over {
            last
        } else {
            show_frame_number(now, fps)
        };
        if over && shown >= Some(last) {
            return PlayerStatus::Ended;
        }
        if shown == Some(number) {
            let next = number.saturating_add(1) as f64 / fps;
            thread::sleep(Duration::from_secs_f64(
                ((next - now) / speed).clamp(0.0, MAX_SLEEP.as_secs_f64()),
            ));
            continue;
        }
        let kept = held
            .take()
            .filter(|(slide, _)| show.shows_still(number) == Some(*slide));
        let (picture, no_picture) = match kept {
            Some((slide, rgb)) => {
                held = Some((slide, rgb.clone()));
                ((size.0, size.1, rgb), None)
            }
            None => match front::in_front(|| pictures.frame(number, size)) {
                Ok((rgb, still)) => {
                    held = still.map(|slide| (slide, rgb.clone()));
                    ((size.0, size.1, rgb), None)
                }
                Err(error) => {
                    let (width, height) = black_size(Some(size));
                    let black = vec![0_u8; width as usize * height as usize * 3];
                    ((width, height, black), Some(error.to_string()))
                }
            },
        };
        let _ = clock.start();
        if let Ok(mut shared) = shared.lock() {
            let (width, height, rgb) = picture;
            shared.frame = Some(PlayerFrame {
                seconds: number as f64 / fps,
                width,
                height,
                rgb,
            });
            shared.no_picture = no_picture;
        }
        shown = Some(number);
        pictures.open_ahead(number);
    }
    PlayerStatus::Playing
}

/// M6.1424: the sound of a slideshow from `from` seconds up to its end at `end`, as the parts a player plays one after the
/// other: its `clips` (a file and its length, where that is known) in turn, over again with `looped`, as the build puts them
/// under the slides. Empty when there is no more sound from there.
#[must_use]
pub fn show_sound_parts(
    clips: &[(PathBuf, Option<f64>)],
    looped: bool,
    from: f64,
    end: f64,
) -> Vec<PlayerAudioPart> {
    /// The most parts: a clip of no length to speak of would be put there for ever.
    const MOST: usize = 10_000;
    let mut parts = Vec::new();
    let mut at = 0.0_f64;
    let mut index = 0_usize;
    for _ in 0..MOST {
        if at >= end {
            break;
        }
        let Some((path, length)) = clips.get(index) else {
            break;
        };
        let length = length.filter(|length| length.is_finite() && *length > 0.0);
        let ends = length.map(|length| at + length);
        if ends.is_none_or(|ends| ends > from) {
            parts.push(PlayerAudioPart {
                path: path.clone(),
                silence: 0.0,
                from: (from - at).max(0.0),
                until: length.map(|length| length.min(end - at)),
                stream: 0,
            });
        }
        // What follows a clip of unknown length is heard after it, but cannot be started from.
        at = ends.unwrap_or(at.max(from));
        index = index.saturating_add(1);
        if looped && length.is_some() && index >= clips.len() {
            index = 0;
        }
    }
    parts
}

/// The number of the frame showing at `seconds` (a float, to order the frames), taken as the picture is: a hair
/// later ([`FRAME_SNAP_SECONDS`]), so a play from a chapter (its start in seconds is a hair early about 1 time in 10
/// at 29.97) starts on the chapter's frame, not the one before it (M6.449).
fn frame_number(seconds: f64, fps: f64) -> f64 {
    ((seconds + FRAME_SNAP_SECONDS) * fps).floor()
}

/// The last frame that shows before `end` seconds (as [`frame_number`]).
///
/// M6.1460: a worker that was held up (a computer busy with other work, a last slide slow to draw) until the clock was past
/// the end hands this one in before it ends. It ended at once, and the playhead stayed where the picture had stopped, up to
/// seconds before the end.
fn last_frame_number(end: f64, fps: f64) -> f64 {
    frame_number(end - 2.0 * FRAME_SNAP_SECONDS, fps)
}

/// Where a file's playback ends.
#[derive(Clone, Copy, Debug)]
enum End {
    /// M6.1466: at this time of the file when that is before its end (its clip's out point trimmed), else at its end.
    At(Option<f64>),
    /// M6.1393: at this time, its last picture held when that is after the file's end.
    Held(f64),
}

impl End {
    /// The end, in seconds, of a file that is `file` seconds long.
    fn of_file(self, file: f64) -> f64 {
        match self {
            Self::At(Some(until)) if until.is_finite() => until.min(file),
            Self::Held(until) if until.is_finite() => until,
            Self::At(_) | Self::Held(_) => file,
        }
    }
}

/// The worker: decode the frame for the clock until the end (`until`) or a stop. The clock starts with the first frame.
fn play(
    path: &std::path::Path,
    ((from, until), (fps, fields), size, sound, speed): (
        (f64, End),
        (f64, Option<bool>),
        Option<(u32, u32)>,
        bool,
        f64,
    ),
    shared: &Mutex<Shared>,
    stop: &AtomicBool,
    clock: &Clock,
) -> Result<PlayerStatus, String> {
    #[cfg(test)]
    tests::slow_open(path);
    held_opens::wait(path);
    // M6.846: the pictures the disc shows, also of a file whose times are rounded.
    // M6.1501: what is made ready while something plays does not take its decoder, when that is of the same file.
    let kept_back = clock.kept_back.load(Ordering::Acquire);
    let open = || {
        #[cfg(test)]
        tests::opens(path);
        if kept_back {
            FrameReader::open_to_show_next(path)
        } else {
            FrameReader::open_to_show(path)
        }
    };
    // M6.1698: on the threads that decode what is shown, as its pictures are: the decoder did a part of the opening on the
    // program's shared ones (up to 1.39 s on a busy processor, for a playback made ready to go on where another ends).
    let opened = front::in_front(open);
    let reader = match opened {
        Ok(reader) => reader.at_disc_fps(fps),
        Err(error) if sound => {
            return play_sound_only(
                path,
                ((from, until), fps, size, speed),
                &error.to_string(),
                shared,
                stop,
                clock,
            );
        }
        Err(error) => return Err(error.to_string()),
    };
    // Pictures a second: the frames, or (M6.574) their fields, two a frame.
    let rate = if fields.is_some() { fps * 2.0 } else { fps };
    let picture_at = |index: i64| {
        if let Some(message) = unmade::for_tests(path, index) {
            return Err(message);
        }
        front::in_front(|| match (size, fields) {
            (Some(size), Some(top_first)) => reader.disc_field(index, (fps, top_first), size),
            (Some((width, height)), None) => reader.frame_sized(index as f64 / fps, width, height),
            (None, _) => reader.frame(index as f64 / fps),
        })
        .map_err(|error| error.to_string())
    };
    // (A picture asked for after the file's end is its last one.)
    let pictures_end = reader.duration_seconds();
    let end = until.of_file(pictures_end);
    if let Ok(mut shared) = shared.lock() {
        shared.end = Some((end, ((end - from) / speed).max(0.0)));
    }
    // The last picture, once it is decoded after the file's end (M6.1393: not decoded again for each frame it is held).
    let mut kept: Option<(u32, u32, Vec<u8>)> = None;
    if from >= end {
        return Ok(PlayerStatus::Ended);
    }
    // The first frame is decoded before the clock starts, so the sound waits for the picture.
    // `as` saturates; the index only orders the pictures.
    let first = frame_number(from, rate) as i64;
    let picture = match picture_at(first) {
        Ok(picture) => picture,
        Err(message) if sound => {
            return play_sound_only(
                path,
                ((from, until), fps, size, speed),
                &message,
                shared,
                stop,
                clock,
            );
        }
        Err(message) => return Err(message),
    };
    if !clock.may_start(stop) {
        return Ok(PlayerStatus::Playing);
    }
    let started = clock.start();
    let mut shown: Option<i64> = None;
    if let Ok(mut shared) = shared.lock() {
        let (width, height, rgb) = picture;
        shared.frame = Some(PlayerFrame {
            seconds: first as f64 / rate,
            width,
            height,
            rgb,
        });
        shown = Some(first);
    }
    // (A picture is shown up to the next one's time.)
    let hands = |index: i64| clock.hands((index.saturating_add(1) as f64 / rate - from) / speed);
    hands(first);
    // `as` saturates.
    let last = last_frame_number(end, rate) as i64;

    while !stop.load(Ordering::Relaxed) {
        // At a speed, the picture's time runs that many times as fast as the clock (M6.427).
        let now = from + clock.picture(started) * speed;
        let over = now >= end;
        if over && shown >= Some(last) {
            return Ok(PlayerStatus::Ended);
        }
        // `as` saturates; the index only orders the frames.
        let index = if over {
            last
        } else {
            frame_number(now, rate) as i64
        };
        if shown == Some(index) {
            let next = (index.saturating_add(1)) as f64 / rate;
            let wait =
                Duration::from_secs_f64(((next - now) / speed).clamp(0.0, MAX_SLEEP.as_secs_f64()));
            thread::sleep(wait);
            continue;
        }
        let seconds = index as f64 / rate;
        let past = seconds >= pictures_end;
        let (width, height, rgb) = match kept.as_ref().filter(|_| past) {
            Some(picture) => picture.clone(),
            None => match picture_at(index) {
                Ok(picture) => picture,
                // (It is over: the picture before stays.)
                Err(_) if over => return Ok(PlayerStatus::Ended),
                // M6.1576: one that cannot be made: the picture before stays up for its time, and the playback goes on to
                // the next that can be made, and to its end, with its sound; it is said once. (The playback failed there, and
                // what was made ready to come after it waited for its end for good: the preview stood still.)
                Err(message) => {
                    if let Ok(mut held) = shared.lock()
                        && held.unmade.is_none()
                        && !held.unmade_taken
                    {
                        held.unmade = Some(message);
                    }
                    shown = Some(index);
                    hands(index);
                    continue;
                }
            },
        };
        if past && kept.is_none() {
            kept = Some((width, height, rgb.clone()));
        }
        if let Ok(mut shared) = shared.lock() {
            shared.frame = Some(PlayerFrame {
                seconds,
                width,
                height,
                rgb,
            });
        }
        shown = Some(index);
        hands(index);
    }
    Ok(PlayerStatus::Playing)
}

pub use held_opens::{
    held_player_opens_for_tests, hold_player_opens_for_tests, player_workers_for_tests,
};
pub use unmade::unmade_pictures_for_tests;

/// M6.1733, for tests: a player's worker that opens its file later than its player was made, as one on a busy computer.
mod held_opens {
    use std::cell::Cell;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Mutex, PoisonError};
    use std::time::Duration;

    /// The marks of the files whose workers wait before they open them while a test says so, with how many waited, how
    /// many of those ended, and (M6.1751) how many workers of them, held or not, go on.
    static HELD: Mutex<Vec<Mark>> = Mutex::new(Vec::new());
    /// Whether there are any (not to look for each playback).
    static ANY: AtomicBool = AtomicBool::new(false);

    type Mark = (String, bool, u64, u64, u64);

    thread_local! {
        /// Whether this worker waited.
        static WAITED: Cell<bool> = const { Cell::new(false) };
    }

    /// The mark of `path` that holds its opening (`held` false: that held it), and what is counted of it.
    fn with_mark<R>(path: &Path, held: bool, of: impl FnOnce(&mut Mark) -> R) -> Option<R> {
        if !ANY.load(Ordering::Relaxed) {
            return None;
        }
        let mut marks = HELD.lock().unwrap_or_else(PoisonError::into_inner);
        let path = path.to_string_lossy();
        let found = marks
            .iter_mut()
            .find(|mark| (mark.1 || !held) && path.contains(mark.0.as_str()));
        found.map(of)
    }

    /// Before the worker opens the file at `path`: while a test holds it.
    pub(super) fn wait(path: &Path) {
        if with_mark(path, true, |mark| mark.2 = mark.2.saturating_add(1)).is_none() {
            return;
        }
        WAITED.with(|waited| waited.set(true));
        let started = std::time::Instant::now();
        while with_mark(path, true, |_| ()).is_some() && started.elapsed() < LONGEST_HOLD {
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The longest a worker is held: ten minutes, as the tests' longest wait.
    const LONGEST_HOLD: Duration = Duration::from_secs(600);

    /// The worker that read the file at `path` ends.
    pub(super) fn ended(path: &Path) {
        if WAITED.with(|waited| waited.replace(false)) {
            let _ = with_mark(path, false, |mark| mark.3 = mark.3.saturating_add(1));
        }
    }

    /// M6.1751: a player's worker of a file with a mark goes on until this goes (it is counted from before its thread starts).
    pub(super) struct Going(PathBuf);

    /// M6.1751: a worker of the file at `path` is to start.
    pub(super) fn going(path: &Path) -> Option<Going> {
        with_mark(path, false, |mark| mark.4 = mark.4.saturating_add(1))
            .map(|()| Going(path.to_path_buf()))
    }

    impl Drop for Going {
        fn drop(&mut self) {
            let _ = with_mark(&self.0, false, |mark| mark.4 = mark.4.saturating_sub(1));
        }
    }

    /// M6.1733, for tests: the workers of the players ([`super::Player`]) of the files whose path has `mark` in it wait before they
    /// open the file (`hold`) until the test lets them (`!hold`). They are counted ([`player_workers_for_tests`]) from the first
    /// time this is told of the mark, with either.
    #[doc(hidden)]
    pub fn hold_player_opens_for_tests(mark: &str, hold: bool) {
        let mut marks = HELD.lock().unwrap_or_else(PoisonError::into_inner);
        match marks.iter_mut().find(|known| known.0 == mark) {
            Some(known) => known.1 = hold,
            None => marks.push((mark.to_owned(), hold, 0, 0, 0)),
        }
        ANY.store(!marks.is_empty(), Ordering::Relaxed);
    }

    /// M6.1733, for tests: how many workers of the files of `mark` waited ([`hold_player_opens_for_tests`]), and how many of those
    /// ended.
    #[doc(hidden)]
    #[must_use]
    pub fn held_player_opens_for_tests(mark: &str) -> (u64, u64) {
        let marks = HELD.lock().unwrap_or_else(PoisonError::into_inner);
        let found = marks.iter().find(|known| known.0 == mark);
        found.map_or((0, 0), |known| (known.2, known.3))
    }

    /// M6.1751, for tests: how many picture workers of players of the files of `mark` have not ended: held or not, let go of by
    /// their player or not (a dropped player does not wait for its worker to end, or not for long). One reads its file until
    /// it ends.
    #[doc(hidden)]
    #[must_use]
    pub fn player_workers_for_tests(mark: &str) -> u64 {
        let marks = HELD.lock().unwrap_or_else(PoisonError::into_inner);
        let found = marks.iter().find(|known| known.0 == mark);
        found.map_or(0, |known| known.4)
    }
}

/// M6.1576, for tests: a picture of a file that cannot be made, as one of a damaged file, or one that a decoder could not make on
/// a busy computer.
mod unmade {
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Mutex, PoisonError};

    /// The marks of the files, and the numbers of the pictures of each that cannot be made.
    static UNMADE: Mutex<Vec<(String, Vec<i64>)>> = Mutex::new(Vec::new());
    /// Whether there are any (not to look for each picture of each playback).
    static ANY: AtomicBool = AtomicBool::new(false);

    /// Why picture `index` of the file at `path` cannot be made, when a test said so.
    pub(super) fn for_tests(path: &Path, index: i64) -> Option<String> {
        if !ANY.load(Ordering::Relaxed) {
            return None;
        }
        let unmade = UNMADE.lock().unwrap_or_else(PoisonError::into_inner);
        let path = path.to_string_lossy();
        let found = unmade
            .iter()
            .any(|(mark, at)| at.contains(&index) && path.contains(mark.as_str()));
        found.then(|| format!("picture {index} cannot be made (a test)"))
    }

    /// M6.1576, for tests: the pictures numbered `pictures` (as the playback counts them: fields, when it plays fields) of the
    /// files whose path has `mark` in it cannot be made by a [`super::Player`]; none ends it.
    #[doc(hidden)]
    pub fn unmade_pictures_for_tests(mark: &str, pictures: &[i64]) {
        let mut unmade = UNMADE.lock().unwrap_or_else(PoisonError::into_inner);
        unmade.retain(|(known, _)| known != mark);
        if !pictures.is_empty() {
            unmade.push((mark.to_owned(), pictures.to_vec()));
        }
        ANY.store(!unmade.is_empty(), Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AudioFeed, AudioQueue, AudioShared, OutputTime, Player, PlayerAudio, PlayerFrame,
        PlayerStatus, frame_number, picture_blob, picture_from_blob, timeline_picture_kind,
    };
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    /// The name of a file the player's worker is slow to open (a long file, or one a camera wrote without an index, read
    /// through first): until [`LET_OPEN`].
    const SLOW_FILE: &str = "slow-to-open.mpg";
    /// Whether a worker is opening [`SLOW_FILE`].
    static OPENING: AtomicBool = AtomicBool::new(false);
    /// Whether the opening of [`SLOW_FILE`] may end.
    static LET_OPEN: AtomicBool = AtomicBool::new(false);

    /// Holds the worker as a long file's opening does, until the test lets it go (tests only; other files open as they
    /// are). M6.1369: it was 4 s, and a drop that took longer than that on a busy machine would have been taken for one
    /// that waited for the opening.
    pub(super) fn slow_open(path: &std::path::Path) {
        if path.file_name().is_some_and(|name| name == SLOW_FILE) {
            OPENING.store(true, Ordering::SeqCst);
            let began = Instant::now();
            while !LET_OPEN.load(Ordering::SeqCst)
                && began.elapsed() < disccraft_test_support::LONGEST_WAIT
            {
                std::thread::sleep(Duration::from_millis(5));
            }
            OPENING.store(false, Ordering::SeqCst);
        }
    }

    /// The name of a file whose opening the tests note the thread of (M6.1698).
    const NOTED_FILE: &str = "noted-open.mpg";
    /// The names of the threads that opened [`NOTED_FILE`].
    static OPENED_ON: Mutex<Vec<Option<String>>> = Mutex::new(Vec::new());

    /// Notes the thread that opens [`NOTED_FILE`] (tests only).
    pub(super) fn opens(path: &std::path::Path) {
        if path.file_name().is_some_and(|name| name == NOTED_FILE) {
            let name = std::thread::current().name().map(str::to_string);
            OPENED_ON.lock().unwrap().push(name);
        }
    }

    /// The threads that the thread which started them raised: their names, and the starter.
    static RAISED: Mutex<Vec<(Option<String>, std::thread::ThreadId)>> = Mutex::new(Vec::new());

    fn raised(thread: &std::thread::JoinHandle<()>) {
        let name = thread.thread().name().map(str::to_string);
        RAISED
            .lock()
            .unwrap()
            .push((name, std::thread::current().id()));
    }

    /// M6.1698: a playback's threads come first from when they are started: the thread that starts them raises them (on a
    /// busy processor, one made ready to go on where another ends was served as any other thread for up to 0.67 s before it
    /// raised itself), and its file is opened on the threads that come first (the decoder opened it on the program's shared
    /// ones then: up to 1.39 s).
    #[test]
    fn a_playback_comes_first_from_its_start() {
        disccraft_transcode::front::set_raise_started(raised);
        let dir = disccraft_test_support::TempDir::new("player-first").unwrap();
        let path = dir.path().join(NOTED_FILE);
        std::fs::write(&path, b"not a video").unwrap();
        let audio = PlayerAudio {
            path: path.clone(),
            rate: 48_000,
            from: Some(0.0),
            until: None,
            parts: Vec::new(),
            stream: 0,
        };
        let player = Player::start_sized(path, Some(audio), 0.0, 25.0, Some((64, 48)));
        let here = std::thread::current().id();
        let raised: Vec<_> = RAISED
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, by)| *by == here)
            .map(|(name, _)| name.clone())
            .collect();
        let names =
            ["disccraft-player", "disccraft-player-audio"].map(|name| Some(name.to_string()));
        assert_eq!(
            raised, names,
            "raised by the thread that started them, as they were started"
        );
        let began = Instant::now();
        while OPENED_ON.lock().unwrap().is_empty() {
            assert!(
                began.elapsed() < disccraft_test_support::LONGEST_WAIT,
                "the file was not opened"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        drop(player);
        let opened = OPENED_ON.lock().unwrap().clone();
        let in_front = |name: &Option<String>| {
            name.as_deref()
                .is_some_and(|name| name.starts_with("disccraft-shown-"))
        };
        assert!(
            opened.len() == 1 && in_front(&opened[0]),
            "opened on {opened:?}"
        );
    }

    /// M6.669: a player stopped while its worker is still opening a long file lets go at once (the window waited
    /// for the opening to end: seconds, more for a file of hours), and the worker ends on its own afterwards.
    #[test]
    fn a_player_stopped_while_opening_lets_go_at_once() {
        let dir = disccraft_test_support::TempDir::new("player-slow-open").unwrap();
        let path = dir.path().join(SLOW_FILE);
        std::fs::write(&path, b"not a video").unwrap();
        let player = Player::start_sized(path, None, 0.0, 30.0, Some((64, 48)));
        let worker = Arc::downgrade(&player.stop);
        let started = Instant::now();
        while !OPENING.load(Ordering::SeqCst) {
            assert!(
                started.elapsed() < disccraft_test_support::LONGEST_WAIT,
                "the opening did not start"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        drop(player);
        // Back while the worker is still opening the file: the drop did not wait for the opening.
        assert!(
            OPENING.load(Ordering::SeqCst),
            "the drop waited for the opening"
        );
        LET_OPEN.store(true, Ordering::SeqCst);
        // The worker ends by itself (here: its file is not a video) before the folder goes.
        let let_go = Instant::now();
        while worker.strong_count() > 0 {
            assert!(
                let_go.elapsed() < disccraft_test_support::LONGEST_WAIT,
                "the worker did not end"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// M6.1460: a playback whose worker was held up past the end (a busy computer, a slide slow to draw) hands its last frame
    /// in before it ends. It ended with the frame from before the hold, so the Monitor's playhead stayed there, and Play
    /// went on from there instead of from the start.
    #[test]
    fn a_worker_held_up_past_the_end_still_shows_the_last_frame() {
        let dir = disccraft_test_support::TempDir::new("player-held-up").unwrap();
        let shared = || {
            Mutex::new(super::Shared {
                frame: None,
                no_picture: None,
                status: PlayerStatus::Playing,
                unmade: None,
                unmade_taken: false,
                end: None,
                handed_at: None,
            })
        };
        // The clock began ten seconds ago.
        let clock = super::Clock::default();
        let long_ago = Instant::now().checked_sub(Duration::from_secs(10));
        clock.zero.set(long_ago.unwrap()).unwrap();
        let stop = std::sync::atomic::AtomicBool::new(false);
        let last = |shared: &Mutex<super::Shared>| {
            let mut shared = shared.lock().unwrap();
            shared.frame.take().map(|frame| frame.seconds)
        };
        let near = |seen: Option<f64>, wanted: f64| {
            assert!(
                seen.is_some_and(|seen| (seen - wanted).abs() < 1e-6),
                "{seen:?}, not {wanted}"
            );
        };

        // Black and a still clip.
        let held = shared();
        let size = Some((64, 48));
        let ended = super::play_black((1.0, 3.0), (25.0, size, 1.0), &held, &stop, &clock);
        assert_eq!(ended, PlayerStatus::Ended);
        near(last(&held), 2.96);

        // A slideshow.
        let mut project = disccraft_project::Project::default();
        let show = project.add_slideshow(None).unwrap();
        let path = dir.path().join("grey.png");
        let mut encoder = png::Encoder::new(std::fs::File::create(&path).unwrap(), 16, 12);
        encoder.set_color(png::ColorType::Rgb);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&[200; 16 * 12 * 3]).unwrap();
        drop(writer);
        let asset = project.add_asset(&path).unwrap();
        let length = disccraft_project::Tick(4 * 254_016_000_000);
        let _ = project.add_slide(show, asset, length).unwrap();
        let viewed = crate::viewed_slideshow(
            &project,
            project.slideshow(show).unwrap(),
            (vec![length], disccraft_project::Tick::ZERO),
        )
        .unwrap();
        let (end, frame) = (viewed.seconds(), 1.0 / viewed.fps());
        let shown = shared();
        let ended = super::play_show(&Arc::new(viewed), 0.0, (size, 1.0), &shown, (&stop, &clock));
        assert_eq!(ended, PlayerStatus::Ended);
        near(last(&shown), end - frame);

        // A video.
        let Some(ffmpeg) = disccraft_test_support::ffmpeg() else {
            eprintln!("ffmpeg not found; the video is skipped");
            return;
        };
        let video = dir.path().join("two seconds.mkv");
        let made = std::process::Command::new(ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi"])
            .args(["-i", "color=gray:size=64x48:rate=25", "-frames:v", "50"])
            .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
            .arg(&video)
            .status();
        assert!(made.is_ok_and(|status| status.success()));
        let played = shared();
        let how = ((0.0, super::End::At(None)), (25.0, None), size, false, 1.0);
        let ended = super::play(&video, how, &played, &stop, &clock).unwrap();
        assert_eq!(ended, PlayerStatus::Ended);
        near(last(&played), 1.96);
        // (All of its pictures were handed over: none is late any more.)
        assert!(clock.late(Some(2.0)) < 1e-9);
    }

    /// M6.1495: a playback made ready ahead opens its file and decodes its first picture and its sound, and neither shows,
    /// is heard nor runs before it is let go; then it plays from its first frame to its end. One that is not wanted after
    /// all is dropped without waiting for its workers, which end on their own. M6.1654: it says when its first picture is there.
    #[test]
    fn a_playback_made_ready_plays_once_it_is_let_go() {
        let Some(ffmpeg) = disccraft_test_support::ffmpeg() else {
            eprintln!("ffmpeg not found; skipping");
            return;
        };
        let dir = disccraft_test_support::TempDir::new("player-ready").unwrap();
        let video = dir.path().join("two seconds.mkv");
        let made = std::process::Command::new(ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi"])
            .args(["-i", "color=gray:size=64x48:rate=25", "-frames:v", "50"])
            .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
            .arg(&video)
            .status();
        assert!(made.is_ok_and(|status| status.success()));
        let sound = dir.path().join("two seconds.wav");
        steady_wav(&sound, 2.0, 8_192);
        let ready = || {
            let audio = PlayerAudio {
                path: sound.clone(),
                rate: 48_000,
                from: Some(0.0),
                until: None,
                parts: Vec::new(),
                stream: 0,
            };
            let place = (1.0, Some(1.4), false);
            let size = Some((64, 48));
            Player::start_ready(
                (Some(video.clone()), Some(audio)),
                place,
                (25.0, None),
                size,
                1.0,
            )
        };
        let until = |what: &str, done: &dyn Fn() -> bool| {
            let began = Instant::now();
            while !done() {
                assert!(
                    began.elapsed() < disccraft_test_support::LONGEST_WAIT,
                    "{what}"
                );
                std::thread::sleep(Duration::from_millis(2));
            }
        };
        let player = ready();
        let feed = player.audio().unwrap();
        until("the sound is not decoded", &|| {
            !feed.shared.queue.lock().unwrap().samples.is_empty()
        });
        until("the first picture is not there", &|| player.is_ready());
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(player.poll(), (None, PlayerStatus::Playing));
        let mut out = [1.0_f32; 64];
        feed.fill(&mut out, 2);
        assert!(
            out.iter().all(|value| *value == 0.0),
            "heard before its time"
        );
        player.go();
        let mut first = None;
        let mut last = 0.0;
        loop {
            let (frame, status) = player.poll();
            if let Some(frame) = frame {
                last = frame.seconds;
                let _ = first.get_or_insert(last);
            }
            if status != PlayerStatus::Playing {
                assert_eq!(status, PlayerStatus::Ended);
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        // (A busy computer may leave frames out after the first.)
        assert!(first.is_some_and(|first| first >= 1.0), "{first:?}");
        assert!((last - 1.36).abs() < 1e-6, "{last}");

        let unwanted = ready();
        let worker = Arc::downgrade(&unwanted.stop);
        drop(unwanted);
        until("the workers did not end", &|| worker.strong_count() == 0);
    }

    /// M6.1576: a picture after the first that cannot be made leaves the one before it up for its time: the playback goes on to
    /// the next picture that can be made and to its end, on its clock, and says why once. (It failed there: in the preview, what
    /// was made ready to come after it waited for good.) One whose first picture cannot be made plays its sound only, or fails
    /// without a sound, as before.
    #[test]
    fn a_picture_that_cannot_be_made_leaves_the_one_before_up() {
        let Some(ffmpeg) = disccraft_test_support::ffmpeg() else {
            eprintln!("ffmpeg not found; skipping");
            return;
        };
        let dir = disccraft_test_support::TempDir::new("player-unmade").unwrap();
        let video = dir.path().join("two seconds.mkv");
        let made = std::process::Command::new(ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi"])
            .args(["-i", "color=gray:size=64x48:rate=25", "-frames:v", "50"])
            .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
            .arg(&video)
            .status();
        assert!(made.is_ok_and(|status| status.success()));
        let sound = dir.path().join("two seconds.wav");
        steady_wav(&sound, 2.0, 8_192);
        let audio = || PlayerAudio {
            path: sound.clone(),
            rate: 48_000,
            from: Some(0.0),
            until: None,
            parts: Vec::new(),
            stream: 0,
        };
        let mark = dir.path().to_string_lossy().into_owned();
        let play = |audio: Option<PlayerAudio>| {
            let player = Player::start_sized(video.clone(), audio, 0.0, 25.0, Some((64, 48)));
            let began = Instant::now();
            let mut times = Vec::new();
            let status = loop {
                let (frame, status) = player.poll();
                times.extend(frame.map(|frame| frame.seconds));
                if status != PlayerStatus::Playing {
                    break status;
                }
                assert!(
                    began.elapsed() < disccraft_test_support::LONGEST_WAIT,
                    "{times:?}"
                );
                std::thread::sleep(Duration::from_millis(1));
            };
            (player, status, times, began.elapsed())
        };
        // Pictures 10 to 24 (0.4 to 0.96 s) of the 50, said once. (So many: a busy computer may leave pictures out, which are
        // not asked for then.)
        let pictures: Vec<i64> = (10..25).collect();
        super::unmade_pictures_for_tests(&mark, &pictures);
        let (player, status, times, took) = play(Some(audio()));
        assert_eq!(status, PlayerStatus::Ended, "{times:?}");
        let unmade = |time: &&f64| (0.39..0.97).contains(*time);
        assert!(!times.iter().any(|time| unmade(&time)), "{times:?}");
        assert!(times.iter().any(|time| *time > 0.97), "{times:?}");
        // (A busy computer may leave pictures out, but the last.)
        assert!(
            times.last().is_some_and(|last| (last - 1.96).abs() < 1e-6),
            "{times:?}"
        );
        assert!(times.is_sorted(), "{times:?}");
        // On its clock: the two seconds went by.
        assert!(took >= Duration::from_millis(1_900), "{took:?}");
        let said = player.take_unmade();
        let of_one = |said: &str| (10..25).any(|at| said.contains(&format!("picture {at} ")));
        assert!(said.as_deref().is_some_and(of_one), "{said:?}");
        assert_eq!(player.take_unmade(), None);
        assert_eq!(player.no_picture(), None);
        // The first picture.
        super::unmade_pictures_for_tests(&mark, &[0]);
        let (player, status, _, _) = play(Some(audio()));
        assert_eq!(status, PlayerStatus::Ended);
        assert!(
            player
                .no_picture()
                .is_some_and(|why| why.contains("picture 0"))
        );
        let (player, status, _, _) = play(None);
        assert!(
            matches!(&status, PlayerStatus::Failed(why) if why.contains("picture 0")),
            "{status:?}"
        );
        assert_eq!(player.take_unmade(), None);
        super::unmade_pictures_for_tests(&mark, &[]);
    }

    /// M6.1460: the end comes with the frame handed in before it: asked for one after the other, a frame and an end between
    /// the two questions were an end without its last frame.
    #[test]
    fn the_end_is_told_with_the_last_frame() {
        let player = Player::start_black(None, (0.0, 0.2), 25.0, Some((64, 48)), 1.0);
        // The window is busy until the playback is over.
        let started = Instant::now();
        while player.status() == PlayerStatus::Playing {
            assert!(started.elapsed() < disccraft_test_support::LONGEST_WAIT);
            std::thread::sleep(Duration::from_millis(5));
        }
        let (frame, status) = player.poll();
        assert_eq!(status, PlayerStatus::Ended);
        assert!(frame.is_some_and(|frame| (frame.seconds - 0.16).abs() < 1e-6));
        assert!(player.poll().0.is_none());
    }

    /// M6.1323: a gap between a timeline's clips plays black for as long as it is, then ends: black frames of the
    /// shape asked for tell the times from its start, and it says no picture is missing.
    #[test]
    fn a_gap_plays_black_up_to_its_end() {
        // A busy computer can hold this thread up past the first frame, and the newest is taken: then it plays again, up
        // to 50 times, until the first frame taken is the gap's first (M6.1472, as M6.1461).
        for plays in 1.. {
            let started = Instant::now();
            let player = Player::start_black(None, (2.0, 2.4), 30.0, Some((640, 480)), 1.0);
            let mut times = Vec::new();
            while player.status() == PlayerStatus::Playing
                && started.elapsed() < disccraft_test_support::LONGEST_WAIT
            {
                if let Some(frame) = player.take_frame() {
                    assert_eq!((frame.width, frame.height), (64, 48));
                    assert!(frame.rgb.iter().all(|byte| *byte == 0));
                    times.push(frame.seconds);
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            assert_eq!(player.status(), PlayerStatus::Ended);
            assert!(player.no_picture().is_none());
            let took = started.elapsed();
            assert!(
                took >= Duration::from_millis(350),
                "it ended after {took:?}"
            );
            assert!(
                times.iter().all(|time| (2.0..2.4).contains(time)),
                "{times:?}"
            );
            if times
                .first()
                .is_some_and(|first| (first - 2.0).abs() < 0.05)
            {
                break;
            }
            assert!(plays < 50, "{times:?}");
        }
        // Nothing to play: it has ended at once.
        let none = Player::start_black(None, (3.0, 3.0), 30.0, None, 1.0);
        let waited = Instant::now();
        while none.status() == PlayerStatus::Playing
            && waited.elapsed() < disccraft_test_support::LONGEST_WAIT
        {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(none.status(), PlayerStatus::Ended);
    }

    /// The Timeline viewer's pictures kept on disk (M6.486): named with letters and digits only (what the cache
    /// accepts), read back as they were written, and a file cut short, padded or claiming a larger picture is not
    /// taken (it is decoded again).
    #[test]
    fn timeline_pictures_are_kept_and_checked_when_read_back() {
        let none = std::path::Path::new("no such video");
        for (seconds, until) in [
            (0.0, 1.5),
            (12.345, 99.9),
            (-3.0, f64::NAN),
            (f64::INFINITY, 1e300),
        ] {
            let kind = timeline_picture_kind(none, (seconds, until), (128, 72));
            assert!(kind.chars().all(|c| c.is_ascii_alphanumeric()), "{kind}");
        }
        assert_eq!(
            timeline_picture_kind(none, (1.5, 3.0), (128, 72)),
            "tlpic128x72a1500b3000"
        );
        let frame = PlayerFrame {
            seconds: 2.0,
            width: 4,
            height: 2,
            rgb: (0..24).collect(),
        };
        let blob = picture_blob(&frame);
        assert_eq!(picture_from_blob(&blob, 2.0, (128, 72)), Some(frame));
        // Cut short, one byte too many, bigger than asked for, empty or a zero size.
        assert_eq!(
            picture_from_blob(&blob[..blob.len() - 1], 2.0, (128, 72)),
            None
        );
        let mut longer = blob.clone();
        longer.push(0);
        assert_eq!(picture_from_blob(&longer, 2.0, (128, 72)), None);
        assert_eq!(picture_from_blob(&blob, 2.0, (2, 2)), None);
        assert_eq!(picture_from_blob(&[], 2.0, (128, 72)), None);
        assert_eq!(picture_from_blob(&[0; 8], 2.0, (128, 72)), None);
        // A size whose pixels overflow is refused, not allocated.
        let huge: Vec<u8> = [u32::MAX.to_le_bytes(), u32::MAX.to_le_bytes()].concat();
        assert_eq!(picture_from_blob(&huge, 2.0, (u32::MAX, u32::MAX)), None);
    }

    #[test]
    fn a_play_from_a_frame_start_starts_on_that_frame() {
        // Every frame start of three hours at 29.97 and 23.976, carried as seconds as a chapter's is (a test disc's
        // chapter 7, frame 31 238, started on 31 237).
        const TICKS_PER_SECOND: i64 = 254_016_000_000;
        for (numerator, denominator) in [(30_000_i64, 1001_i64), (24_000, 1001)] {
            let fps = numerator as f64 / denominator as f64;
            let frame_ticks = TICKS_PER_SECOND / numerator * denominator;
            for frame in 0..(3 * 3600 * numerator / denominator) {
                let seconds = (frame * frame_ticks) as f64 / TICKS_PER_SECOND as f64;
                assert_eq!(
                    frame_number(seconds, fps),
                    frame as f64,
                    "frame {frame} at {fps}"
                );
            }
        }
    }

    /// M6.851: the clips of a track are heard one after another, each at its own time: the second one was never heard
    /// when the first had no out point (its reader gave silence past its end for ever), and one whose file is shorter
    /// than its out point would not bring the next one forward.
    #[test]
    fn the_clips_of_a_track_play_one_after_another() {
        let dir = disccraft_test_support::TempDir::new("player-clips").expect("a folder");
        let (first, second) = (dir.join("first.wav"), dir.join("second.wav"));
        steady_wav(&first, 0.5, 8_192);
        steady_wav(&second, 0.5, 16_384);
        let part = |path: &PathBuf, until| super::PlayerAudioPart {
            path: path.clone(),
            silence: 0.0,
            from: 0.0,
            until,
            stream: 0,
        };
        for (until, gap) in [(None, 0), (Some(0.5), 0), (Some(0.75), 12_000)] {
            let shared = Arc::new(AudioShared {
                rate: 48_000,
                place: (0.0, None),
                speed: 1.0,
                clock: Arc::default(),
                waits: AtomicBool::new(false),
                queue: Mutex::default(),
            });
            let audio = PlayerAudio {
                stream: 0,
                parts: vec![part(&first, until), part(&second, None)],
                path: first.clone(),
                rate: 48_000,
                from: None,
                until: None,
            };
            let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let worker = {
                let (shared, stop) = (Arc::clone(&shared), Arc::clone(&stop));
                std::thread::spawn(move || super::decode_audio(&audio, (0.0, None), &shared, &stop))
            };
            // The queue is emptied as it is filled, up to more than there is.
            let mut heard: Vec<f32> = Vec::new();
            while !worker.is_finished() && heard.len() < 480_000 {
                heard.extend(shared.queue.lock().expect("a queue").samples.drain(..));
                std::thread::sleep(Duration::from_millis(1));
            }
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
            worker.join().expect("a worker").expect("sound");
            heard.extend(shared.queue.lock().expect("a queue").samples.drain(..));
            let levels: Vec<f32> = heard.iter().copied().step_by(2).collect();
            assert_eq!(levels.len(), 48_000 + gap, "{until:?}");
            let is = |from: usize, to: usize, level: f32| {
                levels[from..to]
                    .iter()
                    .all(|sample| (sample.abs() - level).abs() < 1e-3)
            };
            assert!(is(0, 24_000, 0.25), "{until:?}");
            assert!(is(24_000, 24_000 + gap, 0.0), "{until:?}");
            assert!(is(24_000 + gap, 48_000 + gap, 0.5), "{until:?}");
        }
    }

    /// A feed at `rate` whose clock started `ago` and whose queue holds `frames` stereo frames of (0.5, -0.5).
    fn queued_feed(rate: u32, ago: Duration, frames: usize) -> AudioFeed {
        let clock = super::Clock::default();
        let _ = clock
            .zero
            .set(Instant::now().checked_sub(ago).unwrap_or_else(Instant::now));
        let mut queue = AudioQueue::default();
        for _ in 0..frames {
            queue.samples.extend([0.5, -0.5]);
        }
        AudioFeed {
            shared: Arc::new(AudioShared {
                rate,
                place: (0.0, None),
                speed: 1.0,
                clock: Arc::new(clock),
                waits: AtomicBool::new(false),
                queue: Mutex::new(queue),
            }),
        }
    }

    fn taken(feed: &AudioFeed) -> (u64, u64, usize) {
        feed.shared.queue.lock().map_or((0, 0, 0), |queue| {
            (queue.taken, queue.skip, queue.samples.len() / 2)
        })
    }

    /// An MKV of MPEG-4 Part 2 video (DivX / Xvid, which craft-video does not decode) and AC-3, made with ffmpeg
    /// into the fixtures; `None` without ffmpeg.
    fn mpeg4_part2_fixture() -> Option<PathBuf> {
        let fixtures = disccraft_test_support::fixtures();
        let video = fixtures.join("mpeg4_part2_ac3.mkv");
        if video.is_file() {
            return Some(video);
        }
        let ffmpeg = disccraft_test_support::ffmpeg()?;
        // M6.1281: made beside it under a name of this thread's, and moved into place.
        disccraft_test_support::make_fixture(&video, |part| {
            std::process::Command::new(ffmpeg)
                .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
                .arg("testsrc2=size=640x480:rate=25")
                .args(["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000"])
                .args([
                    "-t", "2", "-c:v", "mpeg4", "-q:v", "4", "-c:a", "ac3", "-b:a", "192k",
                ])
                .arg(part)
                .status()
                .is_ok_and(|status| status.success())
        })
        .ok()?;
        Some(video)
    }

    /// M12.18: a video whose picture the decoder does not read (MPEG-4 Part 2: interlaced H.264 was the example
    /// until craft-video decoded it, M12.25) plays its sound, with black frames that tell the time; without sound
    /// to play, it fails as before.
    #[test]
    fn a_video_without_a_readable_picture_plays_its_sound() {
        let Some(video) = mpeg4_part2_fixture() else {
            disccraft_test_support::skipped("no ffmpeg for the MPEG-4 Part 2 fixture");
            return;
        };
        let wait = |what: &str, done: &dyn Fn() -> bool| {
            let start = Instant::now();
            while !done() {
                assert!(
                    start.elapsed() < disccraft_test_support::LONGEST_WAIT,
                    "{what}"
                );
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let silent = Player::start_sized(video.clone(), None, 0.5, 30.0, Some((640, 480)));
        wait("never failed", &|| silent.status() != PlayerStatus::Playing);
        assert!(matches!(silent.status(), PlayerStatus::Failed(_)));
        assert!(silent.no_picture().is_none());

        let audio = PlayerAudio {
            stream: 0,
            parts: Vec::new(),
            path: video.clone(),
            rate: 48_000,
            from: None,
            until: None,
        };
        // A busy computer can hold this thread up until the video has played (a second and a half; its late sound is
        // skipped to the clock, so none is left to hear): then it plays again, up to 50 times (M6.1472, as M6.1461).
        for plays in 1.. {
            let player = Player::start_sized(
                video.clone(),
                Some(audio.clone()),
                0.5,
                30.0,
                Some((640, 480)),
            );
            let frame = std::cell::RefCell::new(None);
            wait("no frame", &|| {
                *frame.borrow_mut() = player.take_frame();
                frame.borrow().is_some() || player.status() != PlayerStatus::Playing
            });
            let frame = frame.into_inner().expect("a frame");
            assert_eq!((frame.width, frame.height), (64, 48));
            assert!(frame.seconds >= 0.5 && frame.rgb.iter().all(|byte| *byte == 0));
            assert!(player.no_picture().is_some());
            // The sound comes: the fixture's tone.
            let feed = player.audio().expect("a feed");
            let heard = std::cell::Cell::new(false);
            wait("no sound", &|| {
                let mut out = vec![0.0_f32; 960];
                feed.fill(&mut out, 2);
                heard.set(out.iter().any(|sample| sample.abs() > 0.01));
                heard.get() || feed.error().is_some() || player.status() != PlayerStatus::Playing
            });
            assert_eq!(feed.error(), None);
            match player.status() {
                PlayerStatus::Playing => assert!(heard.get()),
                PlayerStatus::Ended if !heard.get() => {
                    assert!(plays < 50, "held up past the end each time");
                    continue;
                }
                PlayerStatus::Ended => {}
                PlayerStatus::Failed(message) => panic!("{message}"),
            }
            // It ends at the end of the file (2 seconds).
            wait("never ended", &|| player.status() != PlayerStatus::Playing);
            assert_eq!(player.status(), PlayerStatus::Ended);
            break;
        }
    }

    /// M12.25: interlaced H.264 (a camcorder's 1080i, made by x264 as MBAFF) plays its picture: craft-video decodes
    /// it now (storytold/craft-libs PRs #1992 and #2017, through the mOqOm fork).
    #[test]
    fn interlaced_h264_plays_its_picture() {
        let video =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/fixtures/h264_1080i.mkv");
        if !video.is_file() {
            disccraft_test_support::skipped(
                "no target/fixtures/h264_1080i.mkv (made by the Blu-ray tests with ffmpeg)",
            );
            return;
        }
        let player = Player::start_sized(video, None, 0.5, 30.0, Some((480, 270)));
        let start = Instant::now();
        let frame = loop {
            if let Some(frame) = player.take_frame() {
                break frame;
            }
            assert!(
                player.status() == PlayerStatus::Playing,
                "{:?}",
                player.status()
            );
            assert!(
                start.elapsed() < disccraft_test_support::LONGEST_WAIT,
                "no frame"
            );
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!((frame.width, frame.height), (480, 270));
        assert!(player.no_picture().is_none());
        // A picture, not black.
        assert!(frame.rgb.iter().filter(|byte| **byte > 40).count() > frame.rgb.len() / 4);
    }

    /// M12.19: still frames are decoded off the caller's thread; a request replaces the one still waiting. M6.1617: of
    /// the tests' video, made without ffmpeg (as the player's other tests that read one).
    #[test]
    fn the_loader_decodes_the_newest_request_on_its_own_thread() {
        use super::{FrameLoader, FrameRequest};
        let dir = disccraft_test_support::TempDir::new("frame-loader").expect("a folder");
        let video = dir.join("ntsc.m2v");
        disccraft_test_support::made::video(&video).expect("the tests' video");
        let loader = FrameLoader::new();
        assert!(!loader.busy() && loader.take().is_none());
        let request = |path: &PathBuf, frame: i64| FrameRequest {
            of: super::FrameOf::File(path.clone()),
            seconds: frame as f64 / 30.0,
            size: (640, 480),
            fps: 30.0,
            key: (7, frame),
        };
        // Asked in a burst: the last is answered, and nothing after it.
        for frame in 0..5 {
            loader.request(request(&video, frame));
        }
        let mut answered = Vec::new();
        let start = Instant::now();
        while loader.busy() || answered.last().is_none_or(|(key, _)| *key != (7, 4)) {
            assert!(
                start.elapsed() < disccraft_test_support::LONGEST_WAIT,
                "{answered:?}"
            );
            if let Some((asked, frame)) = loader.take() {
                let frame = frame.expect("a frame");
                assert_eq!((frame.width, frame.height), (640, 480));
                answered.push((asked.key, frame.rgb.len()));
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(answered.len() <= 5, "{answered:?}");
        assert!(answered.iter().all(|(_, len)| *len == 640 * 480 * 3));
        // A file that is not a video is an error, not a hang; the loader goes on after it.
        loader.request(request(&PathBuf::from("no such file.mp4"), 0));
        let start = Instant::now();
        let failed = loop {
            assert!(start.elapsed() < disccraft_test_support::LONGEST_WAIT);
            if let Some((_, result)) = loader.take() {
                break result;
            }
            std::thread::sleep(Duration::from_millis(2));
        };
        assert!(failed.is_err());
        loader.request(request(&video, 1));
        let start = Instant::now();
        while loader.take().is_none_or(|(_, frame)| frame.is_err()) {
            assert!(start.elapsed() < disccraft_test_support::LONGEST_WAIT);
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn the_feed_plays_left_and_right_on_the_first_channels() {
        let feed = queued_feed(1000, Duration::ZERO, 4);
        // Four channels: left, right, then silence.
        let mut out = vec![9.0_f32; 12];
        feed.fill(&mut out, 4);
        assert_eq!(
            out,
            vec![
                0.5, -0.5, 0.0, 0.0, 0.5, -0.5, 0.0, 0.0, 0.5, -0.5, 0.0, 0.0
            ]
        );
        // One channel: their mix. Past the queue: silence, not counted as played.
        let mut out = vec![9.0_f32; 3];
        feed.fill(&mut out, 1);
        assert_eq!(out, vec![0.0, 0.0, 0.0]);
        assert_eq!(taken(&feed), (4, 0, 0));
    }

    #[test]
    fn late_sound_is_skipped_to_the_clock() {
        // The clock is at 1 s (1000 frames) and nothing was taken: 1000 frames are late. 300 are queued: those
        // are dropped and the decoder is told to skip the other 700.
        let feed = queued_feed(1000, Duration::from_secs(1), 300);
        let mut out = vec![0.0_f32; 4];
        feed.fill(&mut out, 2);
        let (taken_frames, skip, queued) = taken(&feed);
        assert!((1000..1100).contains(&taken_frames), "{taken_frames}");
        assert!((700..800).contains(&skip), "{skip}");
        assert_eq!(queued, 0);
        assert_eq!(out, vec![0.0; 4]);
        // A little late (under the limit) is played, not skipped. A busy computer can hold this thread up past the limit
        // before it fills: then it is tried again, up to 50 times (M6.1472).
        for tried in 1.. {
            let feed = queued_feed(1000, Duration::from_millis(20), 300);
            let mut out = vec![0.0_f32; 2];
            feed.fill(&mut out, 2);
            let held_up =
                feed.shared.clock.get().is_none_or(|began| {
                    began.elapsed() >= Duration::from_secs_f64(super::AUDIO_LATE)
                });
            if !held_up {
                assert_eq!(out, vec![0.5, -0.5]);
                assert_eq!(taken(&feed), (1, 0, 299));
                break;
            }
            assert!(tried < 50, "held up past the limit each time");
        }
    }

    /// A WAV of `seconds` of one steady value (16-bit mono, 48 kHz).
    fn steady_wav(path: &std::path::Path, seconds: f64, value: i16) {
        let samples = (seconds * 48_000.0) as u32;
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + samples * 2).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16_u32.to_le_bytes());
        wav.extend_from_slice(&1_u16.to_le_bytes());
        wav.extend_from_slice(&1_u16.to_le_bytes());
        wav.extend_from_slice(&48_000_u32.to_le_bytes());
        wav.extend_from_slice(&96_000_u32.to_le_bytes());
        wav.extend_from_slice(&2_u16.to_le_bytes());
        wav.extend_from_slice(&16_u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(samples * 2).to_le_bytes());
        for _ in 0..samples {
            wav.extend_from_slice(&value.to_le_bytes());
        }
        std::fs::write(path, wav).unwrap();
    }

    /// M6.1573: a slideshow of 105 sounds (Encore CS6 takes as many) plays every one in turn.
    #[test]
    fn a_slideshows_105_sounds_play_one_after_the_other() {
        let dir = disccraft_test_support::TempDir::new("player-105-sounds").unwrap();
        // A louder one each time; together shorter than what is decoded ahead ([`AUDIO_AHEAD`]).
        let of = |number: i16| 1_000 + number * 200;
        let clips: Vec<(PathBuf, Option<f64>)> = (0..105)
            .map(|number| {
                let path = dir.join(format!("{number:03}.wav"));
                steady_wav(&path, 0.004, of(number));
                (path, Some(0.004))
            })
            .collect();
        let parts = super::show_sound_parts(&clips, false, 0.0, 10.0);
        assert_eq!(parts.len(), 105);
        let audio = PlayerAudio {
            stream: 0,
            path: clips[0].0.clone(),
            rate: 48_000,
            from: None,
            until: None,
            parts,
        };
        let shared = AudioShared {
            rate: 48_000,
            place: (0.0, None),
            speed: 1.0,
            clock: Arc::default(),
            waits: AtomicBool::new(false),
            queue: Mutex::new(AudioQueue::default()),
        };
        super::decode_audio(&audio, (0.0, None), &shared, &AtomicBool::new(false)).unwrap();
        let queue = shared.queue.lock().unwrap();
        let left: Vec<f32> = queue.samples.iter().step_by(2).copied().collect();
        assert_eq!(left.len(), 105 * 192);
        for (number, part) in (0_i16..).zip(left.as_chunks::<192>().0) {
            let want = f32::from(of(number)) / 32_768.0;
            assert!(
                (part[96].abs() - want).abs() < 0.001,
                "{number}: {}",
                part[96]
            );
        }
    }

    /// M6.269: the sound of a track of several clips plays as parts: each a stretch of its file, with its
    /// silence in front; and the parts of a track are worked out from where the playback starts.
    #[test]
    fn the_parts_of_a_sound_play_one_after_the_other() {
        use super::{PlayerAudioPart, audio_track_parts, decode_audio};
        use disccraft_project::{AudioClip, AudioTrack, Project};
        let dir =
            std::env::temp_dir().join(format!("disccraft-player-parts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (loud, soft) = (dir.join("loud.wav"), dir.join("soft.wav"));
        steady_wav(&loud, 0.5, 16_384);
        steady_wav(&soft, 0.5, 4_096);

        // 0.1 s of the loud file from its 0.1 s on, 0.05 s of silence, then 0.05 s of the soft file.
        let audio = PlayerAudio {
            stream: 0,
            path: loud.clone(),
            rate: 48_000,
            from: None,
            until: None,
            parts: vec![
                PlayerAudioPart {
                    stream: 0,
                    path: loud.clone(),
                    silence: 0.0,
                    from: 0.1,
                    until: Some(0.2),
                },
                PlayerAudioPart {
                    stream: 0,
                    path: soft.clone(),
                    silence: 0.05,
                    from: 0.0,
                    until: Some(0.05),
                },
            ],
        };
        let shared = AudioShared {
            rate: 48_000,
            place: (0.0, None),
            speed: 1.0,
            clock: Arc::default(),
            waits: AtomicBool::new(false),
            queue: Mutex::new(AudioQueue::default()),
        };
        decode_audio(
            &audio,
            (0.0, None),
            &shared,
            &std::sync::atomic::AtomicBool::new(false),
        )
        .unwrap();
        let queued: Vec<f32> = shared
            .queue
            .lock()
            .unwrap()
            .samples
            .iter()
            .copied()
            .collect();
        let left: Vec<f32> = queued.iter().step_by(2).copied().collect();
        assert_eq!(left.len(), 4_800 + 2_400 + 2_400);
        let level = |from: usize, to: usize| {
            let part = &left[from..to];
            part.iter().map(|value| value.abs()).sum::<f32>() / part.len() as f32
        };
        assert!(
            (level(100, 4_700) - 0.5).abs() < 0.02,
            "{}",
            level(100, 4_700)
        );
        assert!(level(4_900, 7_100) < 0.001, "{}", level(4_900, 7_100));
        assert!(
            (level(7_300, 9_500) - 0.125).abs() < 0.01,
            "{}",
            level(7_300, 9_500)
        );

        // A track: the loud file's first 0.3 s at the start, and the soft file from its 0.1 s on at 0.5 s of the
        // timeline (frames of a tenth of a second).
        let mut project = Project::default();
        let first = project.add_asset(&loud).unwrap();
        let second = project.add_asset(&soft).unwrap();
        let track = AudioTrack {
            trim_end: Some(3),
            more: vec![AudioClip {
                asset: second,
                start: 5,
                trim_start: 1,
                trim_end: None,
                end_gap: 0,
            }],
            ..AudioTrack::of(first)
        };
        let parts = |from: f64| -> Vec<(bool, f64, f64, Option<f64>)> {
            audio_track_parts(&project, &track, 0.1, from)
                .into_iter()
                .map(|part| {
                    let round = |value: f64| (value * 1000.0).round() / 1000.0;
                    (
                        part.path.ends_with("soft.wav"),
                        round(part.silence),
                        round(part.from),
                        part.until.map(round),
                    )
                })
                .collect()
        };
        assert_eq!(
            parts(0.0),
            [(false, 0.0, 0.0, Some(0.3)), (true, 0.2, 0.1, Some(0.5))]
        );
        // From inside the first clip; from the gap; from inside the second clip; from behind everything.
        assert_eq!(
            parts(0.2),
            [(false, 0.0, 0.2, Some(0.3)), (true, 0.2, 0.1, Some(0.5))]
        );
        assert_eq!(parts(0.4), [(true, 0.1, 0.1, Some(0.5))]);
        assert_eq!(parts(0.7), [(true, 0.0, 0.3, Some(0.5))]);
        assert_eq!(parts(5.0), []);
        // M6.1368: an out point past the end of the first file (0.5 s) is its end, and what follows keeps its place.
        let long = AudioTrack {
            trim_end: Some(20),
            more: vec![AudioClip {
                asset: second,
                start: 25,
                trim_start: 0,
                trim_end: None,
                end_gap: 0,
            }],
            ..AudioTrack::of(first)
        };
        let ends: Vec<(f64, Option<f64>)> = audio_track_parts(&project, &long, 0.1, 0.0)
            .into_iter()
            .map(|part| (part.silence, part.until))
            .collect();
        assert_eq!(ends, [(0.0, Some(0.5)), (2.0, Some(0.5))]);
        // A track of one clip has no parts: it plays as it always did.
        assert!(audio_track_parts(&project, &AudioTrack::of(first), 0.1, 0.0).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// M6.427: at a speed, the sound goes into the queue already played at it: half as long at twice the speed,
    /// twice as long at half, at the same level (the pitch is the time stretch's own test).
    #[test]
    fn the_sound_is_queued_at_the_playback_speed() {
        use super::decode_audio;
        let dir = std::env::temp_dir().join(format!("disccraft-speed-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let wav = dir.join("steady.wav");
        steady_wav(&wav, 0.8, 16_384);
        for (speed, seconds) in [(2.0, 0.4), (0.5, 1.6)] {
            let audio = PlayerAudio {
                stream: 0,
                path: wav.clone(),
                rate: 48_000,
                from: Some(0.0),
                // A fifth of a second of the file at half speed (the queue holds no more than its lead).
                until: Some(if speed < 1.0 { 0.2 } else { 0.8 }),
                parts: Vec::new(),
            };
            let shared = AudioShared {
                rate: 48_000,
                place: (0.0, None),
                speed,
                clock: Arc::default(),
                waits: AtomicBool::new(false),
                queue: Mutex::new(AudioQueue::default()),
            };
            decode_audio(
                &audio,
                (0.0, None),
                &shared,
                &std::sync::atomic::AtomicBool::new(false),
            )
            .unwrap();
            let left: Vec<f32> = shared
                .queue
                .lock()
                .unwrap()
                .samples
                .iter()
                .step_by(2)
                .copied()
                .collect();
            let expected = if speed < 1.0 { 0.4 } else { seconds } * 48_000.0;
            assert!(
                (left.len() as f64 - expected).abs() < 0.05 * 48_000.0,
                "{speed}: {} frames for {expected}",
                left.len()
            );
            let middle = &left[left.len() / 4..left.len() * 3 / 4];
            assert!(
                middle.iter().all(|value| (value - 0.5).abs() < 0.01),
                "{speed}: level"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An output that says it plays what it takes `latency` ms from now (M6.1481).
    fn output(latency: u64) -> Option<OutputTime> {
        Some(OutputTime {
            latency: Duration::from_millis(latency),
            at: Duration::from_secs(1) + Duration::from_millis(latency),
        })
    }

    /// A feed at 1000 Hz whose clock started `ago`, with 500 frames of (0.5, -0.5) queued, that has `taken` frames and
    /// was told `heard` seconds with its output's buffer full, at a start `allowed` frames late (M6.1481).
    fn heard_feed(ago: Duration, taken: u64, heard: f64, allowed: u64) -> AudioFeed {
        let feed = queued_feed(1000, ago, 500);
        if let Ok(mut queue) = feed.shared.queue.lock() {
            queue.taken = taken;
            queue.heard = Some(heard);
            queue.allowed = Some(allowed);
        }
        feed
    }

    /// Whether the feed's clock is `limit` or more past `ago` (this thread was held up).
    fn held_up(feed: &AudioFeed, ago: Duration, limit: Duration) -> bool {
        feed.shared
            .clock
            .get()
            .is_none_or(|began| began.elapsed() >= ago + limit)
    }

    /// M6.1481: when the output was held up for less than its buffer plays (here 100 ms of 170), it played on: it says it
    /// plays what it takes now that much sooner, and nothing is skipped. (Before, the 100 ms were taken for late sound
    /// and skipped, and the sound was 100 ms ahead of the picture from then on.)
    #[test]
    fn a_hold_up_the_outputs_buffer_plays_through_skips_nothing() {
        // A busy computer can hold this thread up past the limit before it fills: then it is tried again, up to 50 times.
        for tried in 1.. {
            // The clock is at 300 ms; the output took 200 frames, up to when it was held up, with its buffer full
            // (191 ms: 170 of buffer and 21 of the device).
            let ago = Duration::from_millis(300);
            let feed = heard_feed(ago, 200, 0.191, 0);
            let mut out = vec![0.0_f32; 110 * 2];
            feed.fill_heard(&mut out, 2, output(91));
            if !held_up(&feed, ago, Duration::from_millis(20)) {
                assert_eq!(taken(&feed), (310, 0, 390));
                assert!(out.iter().step_by(2).all(|left| *left == 0.5));
                break;
            }
            assert!(tried < 50, "held up past the limit each time");
        }
    }

    /// M6.1481: when the output ran dry and played silence (held up 70 ms with a buffer of 26: 44 ms of silence), the
    /// sound is late by that much, under the 80 ms that are skipped when the output does not say when it plays: now it
    /// says, and the 44 ms are skipped right after the silence. A lag under 20 ms (what its times may be off by) is
    /// played.
    #[test]
    fn sound_late_after_the_output_ran_dry_comes_back_to_the_clock() {
        // The clock is at 140 ms; the output took 70 frames, with its buffer full (47 ms), up to when it was held up. Now
        // its buffer is empty: it plays what it takes 21 ms from now. 44 frames are skipped (more when this thread is held
        // up meanwhile: then it is tried again, up to 50 times), then 10 played.
        for tried in 1.. {
            let ago = Duration::from_millis(140);
            let feed = heard_feed(ago, 70, 0.047, 0);
            let mut out = vec![0.0_f32; 10 * 2];
            feed.fill_heard(&mut out, 2, output(21));
            let (taken_frames, skip, queued) = taken(&feed);
            assert!(taken_frames >= 124, "{taken_frames}");
            assert_eq!(
                (skip, queued + usize::try_from(taken_frames).unwrap()),
                (0, 570)
            );
            assert!(out.iter().step_by(2).all(|left| *left == 0.5));
            if !held_up(&feed, ago, Duration::from_millis(10)) {
                assert!(taken_frames < 134, "{taken_frames}");
                break;
            }
            assert!(tried < 50, "held up each time");
        }
        // 15 ms late is played.
        for tried in 1.. {
            let ago = Duration::from_millis(100);
            let feed = heard_feed(ago, 59, 0.047, 0);
            let mut out = vec![0.0_f32; 2];
            feed.fill_heard(&mut out, 2, output(21));
            if !held_up(&feed, ago, Duration::from_millis(4)) {
                assert_eq!(taken(&feed), (60, 0, 499));
                break;
            }
            assert!(tried < 50, "held up past the limit each time");
        }
    }

    /// M6.1481: a sound that started late, up to the 80 ms skipped before, stays that late (as before), and comes back to
    /// that after the output has run dry; one that started later is skipped to the clock at once, as before.
    #[test]
    fn a_sound_keeps_to_how_late_it_started() {
        for tried in 1.. {
            // 60 ms late when the output first says when it plays: played.
            let ago = Duration::from_millis(60);
            let feed = queued_feed(1000, ago, 500);
            let mut out = vec![0.0_f32; 10 * 2];
            feed.fill_heard(&mut out, 2, output(47));
            if !held_up(&feed, ago, Duration::from_millis(20)) {
                assert_eq!(taken(&feed), (10, 0, 490));
                break;
            }
            assert!(tried < 50, "held up past the limit each time");
        }
        // 100 ms late: skipped.
        let feed = queued_feed(1000, Duration::from_millis(100), 500);
        let mut out = vec![0.0_f32; 10 * 2];
        feed.fill_heard(&mut out, 2, output(47));
        let (taken_frames, skip, _) = taken(&feed);
        assert!(taken_frames >= 110 && skip == 0, "{taken_frames}");
        // Started 30 ms late, at 160 ms it has 70 frames and runs dry (34 ms of silence): 34 skipped, 30 kept.
        for tried in 1.. {
            let ago = Duration::from_millis(160);
            let feed = heard_feed(ago, 70, 0.047, 30);
            let mut out = vec![0.0_f32; 10 * 2];
            feed.fill_heard(&mut out, 2, output(21));
            let (taken_frames, _, _) = taken(&feed);
            assert!(taken_frames >= 114, "{taken_frames}");
            if !held_up(&feed, ago, Duration::from_millis(10)) {
                assert!(taken_frames < 124, "{taken_frames}");
                break;
            }
            assert!(tried < 50, "held up each time");
        }
    }

    /// The frames a feed at 1000 Hz skips at each callback, `(seconds on the clock when the output called, latency in ms,
    /// frames handed, seconds on the clock when the feed filled them)` (M6.1481). The output's own clock is the feed's.
    fn skipped_at(callbacks: &[(f64, u64, usize, f64)]) -> Vec<u64> {
        let feed = queued_feed(1000, Duration::ZERO, 2000);
        callbacks
            .iter()
            .map(|&(called, latency, frames, now)| {
                let (before, _, queued) = taken(&feed);
                let mut out = vec![0.0_f32; frames * 2];
                let latency = Duration::from_millis(latency);
                let heard = OutputTime {
                    latency,
                    at: Duration::from_secs_f64(called) + latency,
                };
                feed.fill_at(&mut out, 2, Some(heard), now, None);
                let (after, _, _) = taken(&feed);
                // What it played is what it was handed, while there is sound queued.
                after - before - u64::try_from(frames.min(queued)).unwrap()
            })
            .collect()
    }

    /// M6.1481: an output that ran dry may say so over a few callbacks once it runs again (this computer's, after it was
    /// held up 40 ms: it said it plays what it takes 10 ms from then, then 22, 32 and 42 ms each 10 ms later, and 50 again;
    /// each time 10 ms later than right after what it took before). The late sound is skipped at each of those, as much
    /// as the output says it played silence before it, not more: there is no jump inside the sound. (With the 20 ms limit
    /// alone, 21 frames would be skipped where the output said it played 10 ms of silence; before M6.1481, none were, and
    /// the sound stayed 38 ms late.) A hold-up its buffer plays through skips nothing, and nothing is skipped while it
    /// plays on, also when the feed fills late in a callback (the output's times say when it plays, not when the feed is
    /// asked).
    #[test]
    fn late_sound_is_skipped_where_the_output_says_it_played_silence() {
        // 30 callbacks of 10 ms each 10 ms, with the output's buffer full (it plays what it takes 49 ms on).
        let steady = |from: f64, latency: u64| {
            (0..30).map(move |n| {
                let called = from + f64::from(n) * 0.01;
                (called, latency, 10, called)
            })
        };
        let mut callbacks: Vec<(f64, u64, usize, f64)> = steady(0.0, 49).collect();
        // This thread held up 8 ms in a callback before the feed filled.
        callbacks[15].3 += 0.008;
        callbacks.extend([
            (0.34, 10, 12, 0.34),
            (0.35, 22, 10, 0.35),
            (0.36, 32, 10, 0.36),
            (0.37, 42, 10, 0.37),
            (0.38, 50, 10, 0.38),
        ]);
        callbacks.extend(steady(0.39, 49));
        let skipped = skipped_at(&callbacks);
        assert!(skipped[..30].iter().all(|n| *n == 0), "{skipped:?}");
        // Each as much as the output says it played silence before it, within a frame (the clock is in seconds).
        for (frames, silence) in skipped[30..35].iter().zip([0, 10, 10, 10, 8]) {
            assert!(
                *frames <= silence && *frames + 1 >= silence,
                "{frames} for {silence}"
            );
        }
        assert!(skipped[35..].iter().all(|n| *n == 0), "{skipped:?}");
        // A big buffer (191 ms) held up 90 ms: the output plays on and says it plays what it takes 90 ms sooner, and takes
        // as much as it played.
        let mut callbacks: Vec<(f64, u64, usize, f64)> = steady(0.0, 191).collect();
        callbacks.extend([(0.39, 101, 100, 0.39), (0.40, 191, 10, 0.40)]);
        callbacks.extend(steady(0.41, 191));
        let skipped = skipped_at(&callbacks);
        assert!(skipped.iter().all(|n| *n == 0), "{skipped:?}");
    }

    /// M6.1481: a time an output says that is more than a second on is taken for one it does not know: it does not
    /// stop the feed from skipping late sound. (Taken for its buffer full, it would have sound 180 ms late played.)
    #[test]
    fn an_output_that_says_it_plays_seconds_on_is_taken_not_to_know() {
        let feed = queued_feed(1000, Duration::ZERO, 500);
        let mut out = vec![0.0_f32; 10 * 2];
        for (now, latency) in [(0.0, 47), (0.01, 5_000), (0.2, 47)] {
            let latency = Duration::from_millis(latency);
            let heard = OutputTime {
                latency,
                at: Duration::from_secs_f64(now) + latency,
            };
            feed.fill_at(&mut out, 2, Some(heard), now, None);
        }
        // 20 played, then 180 late: skipped, and 10 played.
        assert_eq!(taken(&feed), (210, 0, 290));
    }

    /// M6.1484: the picture's time runs behind the clock by the wait and never goes back when the wait grows; the wait is
    /// at most a second, and one that is not a time or is shorter than before is not taken.
    #[test]
    fn the_picture_waits_for_the_sound_up_to_a_second_and_never_goes_back() {
        let delay = |clock: &super::Clock| f64::from_bits(clock.delay.load(Ordering::Relaxed));
        let clock = super::Clock::default();
        clock.wait(f64::NAN);
        clock.wait(-1.0);
        clock.wait(f64::INFINITY);
        assert_eq!(delay(&clock), 0.0);
        clock.wait(5.0);
        assert_eq!(delay(&clock), 1.0);
        clock.wait(0.2);
        assert_eq!(delay(&clock), 1.0);
        // A clock that started 3 s ago gives 3 s, and still 3 s once the picture waits half a second.
        let clock = super::Clock::default();
        let started = Instant::now().checked_sub(Duration::from_secs(3)).unwrap();
        clock.zero.set(started).unwrap();
        let shown = clock.picture(started);
        assert!((3.0..3.5).contains(&shown), "{shown}");
        clock.wait(0.5);
        let held = clock.picture(started);
        assert!(held >= shown && held < 3.5, "{held}");
        // Before the wait is over the picture is at its start.
        let clock = super::Clock::default();
        let started = clock.start();
        clock.wait(0.5);
        assert_eq!(clock.picture(started), 0.0);
    }

    /// M6.1484: with the output's buffer chosen, the picture waits for the sound by what the output says the sound is
    /// heard after the clock, less the picture's own way to the screen, while its buffer is full (the longest it says):
    /// 171 ms on, for the sound that started 5 ms late, 126 ms; 181 ms on, 136 ms; a buffer that ran down (150 ms) does not
    /// change it. Sound handed ahead of the clock (before the clock started) is heard that much sooner: the picture does
    /// not wait for 171 ms (as before the fix: 121 ms). Nor for sound the decoder has not given yet (the queue empty: 10 ms
    /// behind the clock, as when it is slow): the wait stays at what it was from the start. With the device's own buffer,
    /// as before: the picture does not wait.
    #[test]
    fn with_the_outputs_buffer_chosen_the_picture_waits_for_the_sound() {
        let delay =
            |feed: &AudioFeed| f64::from_bits(feed.shared.clock.delay.load(Ordering::Relaxed));
        let heard = |latency: f64, now: f64| {
            Some(OutputTime {
                latency: Duration::from_secs_f64(latency),
                at: Duration::from_secs_f64(now + latency),
            })
        };
        let near = |delay: f64, expected: f64| {
            assert!((delay - expected).abs() < 1e-6, "{delay}, not {expected}")
        };
        for waits in [true, false] {
            let feed = queued_feed(1000, Duration::ZERO, 500);
            feed.picture_waits(waits);
            let mut out = vec![0.0_f32; 10 * 2];
            feed.fill_at(&mut out, 2, heard(0.171, 0.005), 0.005, None);
            assert_eq!(taken(&feed), (10, 0, 490));
            if !waits {
                assert_eq!(delay(&feed), 0.0);
                continue;
            }
            near(delay(&feed), 0.176 - super::PICTURE_LAG);
            feed.fill_at(&mut out, 2, heard(0.181, 0.015), 0.015, None);
            near(delay(&feed), 0.186 - super::PICTURE_LAG);
            feed.fill_at(&mut out, 2, heard(0.150, 0.025), 0.025, None);
            assert_eq!(taken(&feed), (30, 0, 470));
            near(delay(&feed), 0.186 - super::PICTURE_LAG);
        }
        // Handed 170 ms of sound before the output says when it plays (the clock 2 ms on): heard 13 ms after the clock,
        // then 23.
        let feed = queued_feed(1000, Duration::ZERO, 500);
        feed.picture_waits(true);
        let mut first = vec![0.0_f32; 170 * 2];
        feed.fill_at(&mut first, 2, None, 0.002, None);
        let mut out = vec![0.0_f32; 10 * 2];
        feed.fill_at(&mut out, 2, heard(0.171, 0.012), 0.012, None);
        feed.fill_at(&mut out, 2, heard(0.181, 0.022), 0.022, None);
        assert_eq!(taken(&feed), (190, 0, 310));
        assert_eq!(delay(&feed), 0.0);
        // No sound decoded yet: 5 ms late at the start, 15 ms later only 10 more (under AUDIO_LATE_HEARD, kept).
        let feed = queued_feed(1000, Duration::ZERO, 0);
        feed.picture_waits(true);
        feed.fill_at(&mut out, 2, heard(0.171, 0.005), 0.005, None);
        near(delay(&feed), 0.176 - super::PICTURE_LAG);
        feed.fill_at(&mut out, 2, heard(0.171, 0.015), 0.015, None);
        assert_eq!(taken(&feed), (0, 0, 0));
        near(delay(&feed), 0.176 - super::PICTURE_LAG);
    }

    /// M6.1493: with the device's own buffer, the picture waits for a sound that started late, by as much: the output's
    /// first callbacks held up (on a busy computer they came 86 to 90 ms apart), so that the first time the output says
    /// when it plays (22, then 32 ms on, as it fills) is 64 ms after the clock started: 64 ms. A start as usual (8 ms late,
    /// within a callback) is not waited for, nor one of 15 ms; one of 100 ms (over AUDIO_LATE) is skipped as before, and
    /// not waited for. (Before, the picture did not wait, and the sound stayed 64 ms behind it to the end.)
    #[test]
    fn with_the_devices_own_buffer_the_picture_waits_for_a_sound_that_started_late() {
        let heard = |latency: f64, now: f64| {
            Some(OutputTime {
                latency: Duration::from_secs_f64(latency),
                at: Duration::from_secs_f64(now + latency),
            })
        };
        for (start, waits, taken_then) in [
            (0.064, 0.064, (20, 0, 480)),
            (0.008, 0.0, (20, 0, 480)),
            (0.015, 0.0, (20, 0, 480)),
            (0.1, 0.0, (120, 0, 380)),
        ] {
            let feed = queued_feed(1000, Duration::ZERO, 500);
            let mut out = vec![0.0_f32; 10 * 2];
            feed.fill_at(&mut out, 2, heard(0.022, start), start, None);
            feed.fill_at(&mut out, 2, heard(0.032, start + 0.01), start + 0.01, None);
            assert_eq!(taken(&feed), taken_then, "{start}");
            let delay = f64::from_bits(feed.shared.clock.delay.load(Ordering::Relaxed));
            assert!(
                (delay - waits).abs() < 1e-6,
                "{start}: {delay}, not {waits}"
            );
        }
    }

    /// M6.1643: a sound whose output's first callback after the clock started comes up to a callback and AUDIO_LATE_HEARD after
    /// it, more than AUDIO_LATE (a callback of 171 ms, 168 ms late: a big buffer chosen), is heard from its start: the clock
    /// starts as much later, and the picture waits for the sound from there as for a start in time (with the buffer chosen, the
    /// output's time to play, 341 ms, less the picture's way to the screen; with the device's own, not). (Before, the 168 ms were
    /// skipped, and the sound said to be short.) A start up to AUDIO_LATE late (50 ms) is kept as late as before; more than a
    /// callback and AUDIO_LATE_HEARD late (200 ms), and a start 100 ms late with callbacks of 10 ms, are skipped as before. The
    /// limit is AUDIO_LATE for callbacks of 480 frames at 48 kHz, and of 2,400.
    #[test]
    fn a_start_up_to_a_callback_late_is_heard() {
        let heard = |latency: f64, now: f64| {
            Some(OutputTime {
                latency: Duration::from_secs_f64(latency),
                at: Duration::from_secs_f64(now + latency),
            })
        };
        for (frames, start, latency, waits, (taken_then, short), (waited, later)) in [
            (
                171,
                0.168,
                0.341,
                true,
                ((342, 0, 658), false),
                (0.291, 0.168),
            ),
            (
                171,
                0.168,
                0.341,
                false,
                ((342, 0, 658), false),
                (0.0, 0.168),
            ),
            (171, 0.05, 0.341, true, ((342, 0, 658), false), (0.341, 0.0)),
            (171, 0.2, 0.341, true, ((542, 0, 458), true), (0.291, 0.0)),
            (10, 0.1, 0.022, true, ((120, 0, 880), true), (0.0, 0.0)),
            (10, 0.1, 0.022, false, ((120, 0, 880), true), (0.0, 0.0)),
        ] {
            let case = format!("{frames} {start} {waits}");
            let feed = queued_feed(1000, Duration::ZERO, 1000);
            feed.picture_waits(waits);
            let mut out = vec![0.0_f32; frames * 2];
            feed.fill_at(&mut out, 2, heard(latency, start), start, None);
            let clock = &feed.shared.clock;
            let moved = f64::from_bits(clock.later.load(Ordering::Relaxed));
            assert!((moved - later).abs() < 1e-6, "{case}: {moved}, not {later}");
            // (The clock's time a callback on, from where it starts now.)
            let next = start + frames as f64 / 1000.0 - moved;
            feed.fill_at(&mut out, 2, heard(latency, next), next, None);
            assert_eq!(taken(&feed), taken_then, "{case}");
            let was_short = feed.shared.queue.lock().unwrap().short;
            assert_eq!(was_short, short, "{case}");
            let delay = f64::from_bits(clock.delay.load(Ordering::Relaxed));
            assert!(
                (delay - waited).abs() < 1e-6,
                "{case}: {delay}, not {waited}"
            );
        }
        assert_eq!(super::start_late(480, 48_000.0), super::AUDIO_LATE);
        assert_eq!(super::start_late(2_400, 48_000.0), super::AUDIO_LATE);
        assert!((super::start_late(8_192, 48_000.0) - 0.190_667).abs() < 1e-6);
    }

    /// M6.1674: a sound whose output's first callback comes later than a callback and AUDIO_LATE_HEARD after the clock started
    /// (200 ms and 900 ms with callbacks of 171 ms: an output held up as it starts, on a busy computer), while the picture
    /// stands at its first for it (`hold_picture`, its buffer chosen), is heard from its start too: the clock starts as much
    /// later, up to MOST_PICTURE_DELAY, as the picture stood there all the while, and the picture waits for the sound from
    /// there as for a start in time. Later than that (1.2 s), and with the picture not held (it went on from the zero), it is
    /// skipped as before. (Before, a start more than 191 ms late was skipped while the picture stood at its first: with 16 busy
    /// threads on the 4 processors of a_sound_that_starts_a_big_callback_late_is_heard_from_its_start, its first 195 to 205 ms
    /// in 10 of 20 starts.)
    #[test]
    fn a_start_the_picture_stands_for_is_heard_up_to_the_longest_it_waits() {
        let heard = |latency: f64, now: f64| {
            Some(OutputTime {
                latency: Duration::from_secs_f64(latency),
                at: Duration::from_secs_f64(now + latency),
            })
        };
        let frames = 171;
        for (start, holds, (taken_then, short), later) in [
            (0.2, true, ((342, 0, 1658), false), 0.2),
            (0.9, true, ((342, 0, 1658), false), 0.9),
            (1.2, true, ((1542, 0, 458), true), 0.0),
            (0.2, false, ((542, 0, 1458), true), 0.0),
        ] {
            let case = format!("{start} {holds}");
            let feed = queued_feed(1000, Duration::ZERO, 2000);
            feed.picture_waits(true);
            feed.hold_picture(holds);
            let mut out = vec![0.0_f32; frames * 2];
            feed.fill_at(&mut out, 2, heard(0.341, start), start, None);
            let clock = &feed.shared.clock;
            let moved = f64::from_bits(clock.later.load(Ordering::Relaxed));
            assert!((moved - later).abs() < 1e-6, "{case}: {moved}, not {later}");
            let next = start + frames as f64 / 1000.0 - moved;
            feed.fill_at(&mut out, 2, heard(0.341, next), next, None);
            assert_eq!(taken(&feed), taken_then, "{case}");
            let was_short = feed.shared.queue.lock().unwrap().short;
            assert_eq!(was_short, short, "{case}");
            let delay = f64::from_bits(clock.delay.load(Ordering::Relaxed));
            assert!((delay - 0.291).abs() < 1e-6, "{case}: {delay}, not 0.291");
        }
    }

    /// M6.1643: a clock that starts later ([`super::Clock::start_later`]) counts from there, once: its zero is that much later,
    /// and the picture's time, which went on from the zero, stands until the clock is there again; a clock that has not started
    /// does not.
    #[test]
    fn a_clock_that_starts_later_counts_from_there() {
        let clock = super::Clock::default();
        assert!(!clock.start_later(0.1));
        let started = Instant::now()
            .checked_sub(Duration::from_millis(200))
            .unwrap();
        clock.zero.set(started).unwrap();
        let before = clock.picture(started);
        assert!(before >= 0.2, "{before}");
        assert!(clock.start_later(0.15));
        assert!(!clock.start_later(0.05));
        let zero = clock.get().unwrap();
        assert!((zero.duration_since(started).as_secs_f64() - 0.15).abs() < 1e-6);
        let seconds = clock.seconds().unwrap();
        assert!((0.05..0.1).contains(&seconds), "{seconds}");
        // (Stands where it was, at least 0.2 s, until the clock is there.)
        let now = clock.picture(started);
        assert!(now >= before && now < before + 0.01, "{now}, {before}");
    }

    /// M6.1643: a picture held for the sound ([`AudioFeed::hold_picture`]) stands at its first, and is not late, until the
    /// output's first callback (or a second, MOST_PICTURE_DELAY: an output that does not call); then it goes on from there.
    /// M6.1674: from its first, also where that callback comes 200 ms late (more than a callback of 10 frames and
    /// AUDIO_LATE_HEARD): the clock starts as much later, as the picture stood there all the while, and the sound is heard from
    /// its start. (The start of the sound was skipped, and the picture went on from the clock's zero, 0.2 s on and late.) A
    /// callback later than MOST_PICTURE_DELAY (1.2 s) goes on from the zero, as before.
    #[test]
    fn a_picture_held_for_the_sound_stands_until_the_output_calls() {
        let held = |ago: u64| {
            let feed = queued_feed(1000, Duration::from_millis(ago), 500);
            feed.hold_picture(true);
            feed
        };
        let feed = held(200);
        let clock = &feed.shared.clock;
        clock.hands(0.04);
        let zero = clock.zero.get().copied().unwrap();
        assert_eq!(clock.picture(zero), 0.0);
        assert_eq!(clock.late(None), 0.0);
        let mut out = vec![0.0_f32; 10 * 2];
        let heard = OutputTime {
            latency: Duration::from_millis(22),
            at: Duration::from_millis(222),
        };
        let _ = feed.fill_at(&mut out, 2, Some(heard), 0.2, None);
        let now = clock.picture(zero);
        assert!((0.0..0.05).contains(&now), "{now}");
        assert!(clock.late(None) < 0.05);
        let feed = held(1_200);
        let clock = &feed.shared.clock;
        clock.hands(0.04);
        let zero = clock.zero.get().copied().unwrap();
        let heard = OutputTime {
            latency: Duration::from_millis(22),
            at: Duration::from_millis(1_222),
        };
        let _ = feed.fill_at(&mut out, 2, Some(heard), 1.2, None);
        let now = clock.picture(zero);
        assert!((1.2..1.3).contains(&now), "{now}");
        assert!(clock.late(None) > 1.1);
        let feed = held(1_100);
        let zero = feed.shared.clock.zero.get().copied().unwrap();
        assert!(feed.shared.clock.picture(zero) > 1.0);
    }

    /// M6.1682: a picture that went on from its first once it stood there for MOST_PICTURE_DELAY (the output did not call) is
    /// not put back by the output's first callback, its clock read a moment before that (here 0.95 s on, the picture asked for
    /// at 1.5 s): the clock does not start later, and the sound is skipped to it, as for a later callback. The clock started
    /// as much later (M6.1674), and the picture, which had gone on, stood where it was for as long, ahead of its sound (0.95 s
    /// here, up to a second where the callback came about a second after the clock started).
    #[test]
    fn a_picture_gone_on_from_its_first_is_not_put_back_by_the_output() {
        let feed = queued_feed(1000, Duration::from_millis(1_500), 2000);
        feed.picture_waits(true);
        feed.hold_picture(true);
        let clock = &feed.shared.clock;
        let zero = clock.zero.get().copied().unwrap();
        // (The picture's thread, as it stood for a second.)
        let shown = clock.picture(zero);
        assert!(shown >= 1.5, "{shown}");
        let heard = OutputTime {
            latency: Duration::from_millis(22),
            at: Duration::from_millis(972),
        };
        let mut out = vec![0.0_f32; 171 * 2];
        let _ = feed.fill_at(&mut out, 2, Some(heard), 0.95, None);
        let picture = clock.picture(zero);
        let sound = clock.seconds().unwrap();
        assert!(
            picture <= sound,
            "the picture at {picture} s, its sound at {sound} s"
        );
        // (Its first 950 frames skipped, then a callback's taken.)
        assert_eq!(taken(&feed), (1121, 0, 879));
    }

    /// A mono WAV of `seconds` at 48 kHz whose level tells its time: 1 and one more each 1/4000 of a second.
    fn timed_wav(path: &std::path::Path, seconds: u32) {
        let samples = 48_000 * seconds;
        let mut wav = b"RIFF".to_vec();
        wav.extend((36 + samples * 2).to_le_bytes());
        wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
        wav.extend(48_000_u32.to_le_bytes());
        wav.extend(96_000_u32.to_le_bytes());
        wav.extend(b"\x02\0\x10\0data");
        wav.extend((samples * 2).to_le_bytes());
        wav.extend((0..samples).flat_map(|at| (1 + (at / 12) as i16).to_le_bytes()));
        std::fs::write(path, wav).unwrap();
    }

    /// M6.1484: a playback whose output's buffer was chosen, and that says it plays what it takes 191 ms on, hands each
    /// picture over the picture's own way to the screen (50 ms) before its sound is heard, so that the two come up
    /// together; with the device's own buffer, as before, the picture is handed over with its sound, 191 ms before it is
    /// heard. (Before, with the chosen buffer too.)
    #[test]
    fn the_picture_is_handed_over_to_come_up_with_its_sound() {
        let dir = disccraft_test_support::TempDir::new("engine-picture-waits").unwrap();
        let wav = dir.path().join("times.wav");
        timed_wav(&wav, 3);
        for (waits, ahead) in [(true, super::PICTURE_LAG), (false, 0.191)] {
            // A busy computer can hold this thread (the output) up: then it plays again, up to 10 times.
            for tried in 1.. {
                let audio = PlayerAudio {
                    stream: 0,
                    path: wav.clone(),
                    rate: 48_000,
                    from: Some(0.0),
                    until: None,
                    parts: Vec::new(),
                };
                let player =
                    Player::start_black(Some(audio), (0.0, 2.0), 25.0, Some((16, 12)), 1.0);
                let feed = player.audio().unwrap();
                feed.picture_waits(waits);
                let began = Instant::now();
                let latency = Duration::from_millis(191);
                let mut out = vec![0.0_f32; 480 * 2];
                // The output: 10 ms each 10 ms on its own clock, each heard 191 ms after it is handed over; one held up
                // asks for the 10 ms of now, not for those it missed. (When it is heard, the sound's time then.)
                let mut handed: Vec<(f64, f64)> = Vec::new();
                let mut apart = Vec::new();
                let mut next = 0.0_f64;
                while player.status() == PlayerStatus::Playing {
                    assert!(began.elapsed() < disccraft_test_support::LONGEST_WAIT);
                    let now = began.elapsed().as_secs_f64();
                    if now >= next {
                        let heard = OutputTime {
                            latency,
                            at: Duration::from_secs_f64(now) + latency,
                        };
                        feed.fill_heard(&mut out, 2, Some(heard));
                        let level = f64::from(out[0]) * 32_768.0;
                        if level >= 1.0 {
                            handed.push((now + 0.191, (level - 1.0) / 4000.0));
                        }
                        next = ((now / 0.01).floor() + 1.0) * 0.01;
                    }
                    if let Some(frame) = player.take_frame() {
                        let now = began.elapsed().as_secs_f64();
                        // How far the picture is ahead of the sound heard now.
                        if let Some((at, sound)) = handed.iter().rev().find(|(at, _)| *at <= now) {
                            apart.push(frame.seconds - (sound + (now - at)));
                        }
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
                apart.sort_by(f64::total_cmp);
                let middle = apart.get(apart.len() / 2).copied().unwrap_or(f64::NAN);
                println!(
                    "{waits}: {} pictures, {:.1} ms ahead of the sound",
                    apart.len(),
                    middle * 1000.0
                );
                if apart.len() > 20 && (middle - ahead).abs() < 0.02 {
                    break;
                }
                assert!(
                    tried < 10,
                    "{waits}: {:.1} ms ahead, not {ahead}",
                    middle * 1000.0
                );
            }
        }
    }

    /// M6.1643: a playback whose output takes 8,192 frames at a time (171 ms, a big buffer), and says it plays them two
    /// callbacks on, and whose first callback after the clock started comes 168 ms after it (as an output that starts with a
    /// callback, and the first picture a moment after it): the sound is heard from its start, and the picture comes up with it,
    /// as with a start in time (`the_picture_is_handed_over_to_come_up_with_its_sound`): the buffer chosen, the picture's
    /// own way to the screen before its sound; the device's own, with it. With the buffer chosen, no picture but the first comes
    /// before the output's first callback. (Before, the first 168 ms of the sound were skipped, and the first pictures, of up
    /// to 168 ms, came before the callback, with no sound.)
    ///
    /// M6.1674: the output plays on its own clock, a buffer after the one before, and says so (as a device does): this thread
    /// held up on a busy computer takes the sound later, but it is heard when it was due. And the pictures are timed where they
    /// were handed over (`take_frame_handed`), not where this thread took them. (It said the sound was heard when this thread
    /// took it, and timed the pictures where it took them: with 16 busy threads on its 4 processors, the picture was 26 to 48
    /// ms ahead of the sound as this thread took it, where it was 49 ms as it was handed over.)
    #[test]
    fn a_sound_that_starts_a_big_callback_late_is_heard_from_its_start() {
        let dir = disccraft_test_support::TempDir::new("engine-big-callback").unwrap();
        let wav = dir.path().join("times.wav");
        timed_wav(&wav, 3);
        let long = 8_192.0 / 48_000.0;
        let latency = Duration::from_secs_f64(2.0 * long);
        for (waits, ahead) in [(true, super::PICTURE_LAG), (false, 2.0 * long)] {
            // A busy computer can hold this thread (the output) up: then it plays again, up to 10 times.
            for tried in 1.. {
                let audio = PlayerAudio {
                    stream: 0,
                    path: wav.clone(),
                    rate: 48_000,
                    from: Some(0.0),
                    until: None,
                    parts: Vec::new(),
                };
                let player =
                    Player::start_black(Some(audio), (0.0, 2.0), 25.0, Some((16, 12)), 1.0);
                let feed = player.audio().unwrap();
                feed.picture_waits(waits);
                // (As the output does as it starts.)
                feed.hold_picture(waits);
                let began = Instant::now();
                let zero = loop {
                    if let Some(zero) = feed.shared.clock.get() {
                        break zero;
                    }
                    assert!(began.elapsed() < disccraft_test_support::LONGEST_WAIT);
                    std::thread::sleep(Duration::from_millis(1));
                };
                let mut out = vec![0.0_f32; 8_192 * 2];
                // (When each callback is heard, the sound's time then; the sound's time first heard; the pictures that came
                // before the first callback.)
                let (mut handed, mut apart, mut first) =
                    (Vec::<(f64, f64)>::new(), Vec::new(), None);
                let mut early = Vec::new();
                let mut next = 0.168_f64;
                while player.status() == PlayerStatus::Playing {
                    assert!(began.elapsed() < disccraft_test_support::LONGEST_WAIT);
                    let now = zero.elapsed().as_secs_f64();
                    if now >= next {
                        // When the output plays what it takes: on its own clock, a buffer after the one before, and that much
                        // sooner after it takes it when it is held up (as a device says).
                        let plays = next + latency.as_secs_f64();
                        let heard = OutputTime {
                            latency: Duration::from_secs_f64((plays - now).max(0.0)),
                            at: Duration::from_secs_f64(plays),
                        };
                        feed.fill_heard(&mut out, 2, Some(heard));
                        let level = f64::from(out[0]) * 32_768.0;
                        if level >= 1.0 {
                            let sound = (level - 1.0) / 4000.0;
                            first.get_or_insert(sound);
                            handed.push((plays, sound));
                        }
                        next += long;
                    }
                    // (Timed where it was handed over: this thread may take it later on a busy computer.)
                    if let Some((frame, at)) = player.take_frame_handed() {
                        let taken = zero.elapsed().as_secs_f64();
                        let now =
                            at.map_or(taken, |at| at.saturating_duration_since(zero).as_secs_f64());
                        if handed.is_empty() && first.is_none() && now < 0.168 {
                            early.push(frame.seconds);
                        }
                        // How far the picture is ahead of the sound heard now.
                        if let Some((at, sound)) = handed.iter().rev().find(|(at, _)| *at <= now) {
                            apart.push(frame.seconds - (sound + (now - at)));
                        }
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
                apart.sort_by(f64::total_cmp);
                let middle = apart.get(apart.len() / 2).copied().unwrap_or(f64::NAN);
                let first = first.unwrap_or(f64::NAN);
                println!(
                    "{waits}: first heard {:.1} ms, {} pictures, {:.1} ms ahead of the sound, before the first callback {early:?}",
                    first * 1000.0,
                    apart.len(),
                    middle * 1000.0
                );
                let held = !waits || early.iter().all(|seconds| *seconds == 0.0);
                if first < 0.001 && held && apart.len() > 20 && (middle - ahead).abs() < 0.02 {
                    break;
                }
                assert!(
                    tried < 10,
                    "{waits}: first heard {:.1} ms, {:.1} ms ahead, not {ahead}, before the first callback {early:?}",
                    first * 1000.0,
                    middle * 1000.0
                );
            }
        }
    }

    #[test]
    fn the_feed_is_silent_until_the_picture_starts() {
        let feed = queued_feed(1000, Duration::ZERO, 4);
        let unstarted = AudioFeed {
            shared: Arc::new(AudioShared {
                rate: 1000,
                place: (0.0, None),
                speed: 1.0,
                clock: Arc::default(),
                waits: AtomicBool::new(false),
                queue: Mutex::new(AudioQueue::default()),
            }),
        };
        let mut out = vec![1.0_f32; 4];
        unstarted.fill(&mut out, 2);
        assert_eq!(out, vec![0.0; 4]);
        // No channels: nothing to fill, nothing taken.
        feed.fill(&mut [], 0);
        assert_eq!(taken(&feed), (0, 0, 4));
    }

    #[test]
    fn sound_comes_with_the_picture() {
        let dir = disccraft_test_support::TempDir::new("player-sound").expect("a folder");
        let (video, audio) = (dir.join("ntsc.m2v"), dir.join("ntsc.wav"));
        disccraft_test_support::made::video(&video).expect("the tests' video");
        disccraft_test_support::made::tone(&audio).expect("the tests' sound");
        let mut player = Player::start_with_audio(
            video,
            Some(PlayerAudio {
                stream: 0,
                parts: Vec::new(),
                path: audio,
                rate: 44_100,
                from: None,
                until: None,
            }),
            0.5,
            29.97,
        );
        let Some(feed) = player.audio() else {
            panic!("no feed");
        };
        assert_eq!(feed.rate(), 44_100);
        // Take the sound as an output would, 10 ms at a time, until some of it is not silent.
        let deadline = Instant::now() + disccraft_test_support::LONGEST_WAIT;
        let mut heard = false;
        let mut out = vec![0.0_f32; 441 * 2];
        while !heard && Instant::now() < deadline {
            feed.fill(&mut out, 2);
            heard = out.iter().any(|sample| sample.abs() > 1e-4);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(heard, "no sound: {:?}", feed.error());
        assert_eq!(feed.error(), None);
        player.stop();
    }

    #[test]
    fn a_file_without_sound_plays_silently() {
        let dir = disccraft_test_support::TempDir::new("player-silent").expect("a folder");
        let fixture = dir.join("ntsc.m2v");
        disccraft_test_support::made::video(&fixture).expect("the tests' video");
        let mut player = Player::start_with_audio(
            fixture.clone(),
            Some(PlayerAudio {
                stream: 0,
                parts: Vec::new(),
                path: fixture,
                rate: 48_000,
                from: None,
                until: None,
            }),
            0.0,
            29.97,
        );
        let Some(feed) = player.audio() else {
            panic!("no feed");
        };
        let deadline = Instant::now() + disccraft_test_support::LONGEST_WAIT;
        while feed.error().is_none() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(feed.error().is_some());
        let mut out = vec![1.0_f32; 8];
        feed.fill(&mut out, 2);
        assert_eq!(out, vec![0.0; 8]);
        // The picture plays on.
        assert_eq!(player.status(), PlayerStatus::Playing);
        // An output rate out of range: no sound at all.
        let silent = Player::start_with_audio(
            PathBuf::from("no-such-video.m2v"),
            Some(PlayerAudio {
                stream: 0,
                parts: Vec::new(),
                path: PathBuf::from("no-such-audio.wav"),
                rate: 0,
                from: None,
                until: None,
            }),
            0.0,
            29.97,
        );
        assert!(silent.audio().is_none());
        player.stop();
    }

    /// M6.1733: a file closed by its path (its project closed: `disccraft_transcode::close_media`) while the worker of a player of
    /// it waits to open it (held so, as on a busy computer) is not kept open once that worker ends, its player let go of; one
    /// played after that is, as before. It stayed open until DiscCraft quit.
    #[test]
    fn a_file_closed_before_a_players_worker_opened_it_is_let_go_of_then() {
        let dir = disccraft_test_support::TempDir::new("m1733-player-closed").expect("a folder");
        let fixture = dir.join("m1733-player-closed.m2v");
        disccraft_test_support::made::video(&fixture).expect("the tests' video");
        let mark = "m1733-player-closed";
        let held = |done: &dyn Fn((u64, u64)) -> bool| {
            let deadline = Instant::now() + disccraft_test_support::LONGEST_WAIT;
            while !done(super::held_player_opens_for_tests(mark)) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(5));
            }
            super::held_player_opens_for_tests(mark)
        };
        super::hold_player_opens_for_tests(mark, true);
        let player = Player::start(fixture.clone(), 0.0, 29.97);
        let waiting = held(&|(waited, _)| waited > 0);
        drop(player);
        disccraft_transcode::close_media(&fixture);
        super::hold_player_opens_for_tests(mark, false);
        let ended = held(&|(_, ended)| ended > 0);
        let closed = disccraft_transcode::media_open(&fixture);
        let mut player = Player::start(fixture.clone(), 0.0, 29.97);
        let deadline = Instant::now() + disccraft_test_support::LONGEST_WAIT;
        while player.take_frame().is_none() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        let after = disccraft_transcode::media_open(&fixture);
        player.stop();
        disccraft_transcode::close_media(&fixture);
        assert_eq!(
            (waiting, ended, closed, after),
            ((1, 0), (1, 1), false, true)
        );
    }

    /// M6.1739: a worker that lets go of a file closed before it opened it (M6.1733) does not close it again: what is made
    /// after the close is not let go of as it ends. Its letting go was a close of the file, which each player of it made before
    /// that did again as it ended, and so on: a file played again and again (a menu's loop made ready to come next, the
    /// Monitor going from place to place) was let go of each time one ended, and opened anew for the next.
    #[test]
    fn a_file_let_go_of_after_its_close_is_not_closed_again_by_the_players_after_it() {
        let dir = disccraft_test_support::TempDir::new("m1739-player-closes").expect("a folder");
        let fixture = dir.join("m1739-player-closes.m2v");
        disccraft_test_support::made::video(&fixture).expect("the tests' video");
        let mark = "m1739-player-closes";
        let until = |done: &dyn Fn() -> bool| {
            let deadline = Instant::now() + disccraft_test_support::LONGEST_WAIT;
            while !done() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(5));
            }
            done()
        };
        let ready = || {
            Player::start_ready(
                (Some(fixture.clone()), None),
                (0.0, None, false),
                (29.97, None),
                None,
                1.0,
            )
        };
        super::hold_player_opens_for_tests(mark, true);
        // One made before its project is closed, whose worker opens the file only after that (a busy computer).
        let before = Player::start(fixture.clone(), 0.0, 29.97);
        let _ = until(&|| super::held_player_opens_for_tests(mark).0 == 1);
        drop(before);
        disccraft_transcode::close_media(&fixture);
        let closed = disccraft_transcode::closes_so_far();
        // One made after it (the same project opened again), made ready.
        let mut after = ready();
        let _ = until(&|| super::held_player_opens_for_tests(mark).0 == 2);
        super::hold_player_opens_for_tests(mark, false);
        let first_ended =
            until(&|| super::held_player_opens_for_tests(mark).1 == 1 && after.is_ready());
        // The worker made before the close let go of it (as M6.1733): no close of it.
        let closed_again = disccraft_transcode::closed_since(closed, &fixture);
        // Another made ready meanwhile (to come next), and then the one made after the close ends: no close of it either.
        let made = disccraft_transcode::closes_so_far();
        let mut next = ready();
        let next_ready = until(&|| next.is_ready());
        after.stop();
        let second_ended = until(&|| super::held_player_opens_for_tests(mark).1 == 2);
        let closed_by_it = disccraft_transcode::closed_since(made, &fixture);
        next.stop();
        disccraft_transcode::close_media(&fixture);
        assert_eq!(
            (
                first_ended,
                closed_again,
                next_ready,
                second_ended,
                closed_by_it
            ),
            (true, false, true, true, false)
        );
    }

    #[test]
    fn a_missing_file_fails_without_panicking() {
        let mut player = Player::start(PathBuf::from("no-such-video.m2v"), 0.0, 29.97);
        let deadline = Instant::now() + disccraft_test_support::LONGEST_WAIT;
        while player.status() == PlayerStatus::Playing && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(matches!(player.status(), PlayerStatus::Failed(_)));
        assert_eq!(player.take_frame(), None);
        player.stop();
    }

    #[test]
    fn frames_come_and_stop_ends_the_worker() {
        let dir = disccraft_test_support::TempDir::new("player-frames").expect("a folder");
        let fixture = dir.join("ntsc.m2v");
        disccraft_test_support::made::video(&fixture).expect("the tests' video");
        let mut player = Player::start(fixture, 1.0, 29.97);
        let deadline = Instant::now() + disccraft_test_support::LONGEST_WAIT;
        let mut frame = None;
        while frame.is_none() && Instant::now() < deadline {
            frame = player.take_frame();
            std::thread::sleep(Duration::from_millis(10));
        }
        let frame = frame.unwrap_or_else(|| super::PlayerFrame {
            seconds: -1.0,
            width: 0,
            height: 0,
            rgb: Vec::new(),
        });
        // The first frame is the one that covers the start (it may begin a little before it).
        assert!(
            frame.seconds >= 1.0 - 1.0 / 29.97,
            "first frame at {}",
            frame.seconds
        );
        assert_eq!((frame.width, frame.height), (720, 480));
        assert_eq!(frame.rgb.len(), 720 * 480 * 3);
        player.stop();
        assert_eq!(player.status(), PlayerStatus::Playing);
    }
}
