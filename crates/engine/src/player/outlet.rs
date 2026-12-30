//! M6.1515: what an audio output plays that stays open over the clips of a timeline: the sound of one playback, and at its end
//! that of the next, in the same buffer. Each clip had an output of its own, closed at the clip's end and opened again: the
//! sound was gone for 0.02 to 0.06 seconds at every join.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use super::{AudioFeed, OutputTime};

/// The longest that the sound waits at a join for the next clip's first picture (M6.1521): then it goes on, and the picture comes
/// where the sound is, as within a clip whose decoder is slow.
const SOUND_WAIT: Duration = Duration::from_millis(300);
/// What comes next was started that much before the end of the sound that plays, or more: not where that ends (M6.1521).
const EARLY: Duration = Duration::from_millis(5);
/// How late the next picture of a playback's file may be before the playback is said to have fallen behind, in seconds (M6.1540):
/// more than a slow picture or two.
const PICTURES_LATE: f64 = 0.2;

/// The sound for an audio output's callback: a playback's, then the next one's.
#[derive(Clone, Debug)]
pub struct AudioOutlet {
    feeds: Arc<Mutex<Feeds>>,
}

/// The sound of one playback, and how long that is on its clock (seconds, from its first picture to its end), when that is known:
/// it is not heard past there, also when what the playback reads goes on (a track).
#[derive(Clone, Debug)]
struct Sound {
    feed: AudioFeed,
    length: Option<f64>,
    /// M6.1635: it was given as that of a playback made ready ([`AudioOutlet::then`]).
    ready: bool,
}

impl Sound {
    fn new(feed: AudioFeed) -> Self {
        Self {
            feed,
            length: None,
            ready: false,
        }
    }

    fn is(&self, feed: &AudioFeed) -> bool {
        Arc::ptr_eq(&self.feed.shared, &feed.shared)
    }

    fn is_short(&self) -> bool {
        self.feed.shared.queue.lock().is_ok_and(|queue| queue.short)
    }

    /// M6.1540: whether its playback's pictures are not there in time: the decoder is held up, or too slow.
    fn is_unseen(&self) -> bool {
        self.clock().late(self.length) > PICTURES_LATE
    }

    fn clock(&self) -> &super::Clock {
        &self.feed.shared.clock
    }
}

#[derive(Debug)]
struct Feeds {
    now: Sound,
    /// M6.1521: since when the sound of `now` is over.
    over: Option<Instant>,
    /// M6.1628: when the output plays the end of the sound of `now`, from the callback that took it.
    heard_by: Option<Instant>,
    /// M6.1521: since when `now`, which comes after another, waits for its first picture.
    waits: Option<Instant>,
    /// M6.1528: [`AudioOutlet::fell_behind`], up to `now` (M6.1635: the computer did not keep up).
    late: bool,
    /// M6.1635: [`AudioOutlet::not_made_ready`], up to `now`.
    unready: bool,
    /// M6.1635: `now` is the sound the output began with, or was played in the place of another ([`AudioOutlet::play`]):
    /// nothing of it there yet for the output's first buffers is no break in the sound ([`AudioFeed::fill_on`]). M6.1638: also
    /// one that follows another without having been made ready ([`AudioOutlet::play_after`]).
    first: bool,
    /// The sounds that come after it, one after the other: more than one when the window is ahead of the output (M6.1521).
    next: VecDeque<Sound>,
    /// Those before `now`, the last one last: let go of outside the output's callback, which is not to wait for memory given
    /// back.
    before: Vec<Sound>,
    /// M6.1654: how long the output's last callback was, in seconds (0 before the first).
    callback: f64,
}

impl AudioOutlet {
    /// Plays the sound of `feed`, which may have come from another output: that counted time from another start, and took
    /// another time to play what it was handed.
    pub fn new(feed: AudioFeed) -> Self {
        if let Ok(mut queue) = feed.shared.queue.lock() {
            (queue.heard, queue.allowed, queue.next) = (None, None, None);
        }
        Self {
            feeds: Arc::new(Mutex::new(Feeds {
                now: Sound::new(feed),
                over: None,
                heard_by: None,
                waits: None,
                late: false,
                unready: false,
                first: true,
                next: VecDeque::new(),
                before: Vec::with_capacity(4),
                callback: 0.0,
            })),
        }
    }

    fn feeds(&self) -> std::sync::MutexGuard<'_, Feeds> {
        self.feeds.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Has the sound given last ([`Self::new`], [`Self::play`], [`Self::then`]) end `length` seconds after its playback's first
    /// picture (M6.1521: the sound of a track went on past the end of its clip until the next one was there, and was heard
    /// again with that).
    pub fn ends(&self, length: f64) {
        let mut feeds = self.feeds();
        feeds.last().length = Some(length).filter(|length| length.is_finite() && *length > 0.0);
    }

    /// Has the sound of `next`, a playback made ready ([`super::Player::start_ready`]), follow that of the one given last, which
    /// is `length` seconds long on its clock (from its first picture to its end): where that ends the next one's clock starts,
    /// when it is ready then, and else where it is started ([`super::Player::go_on`]), [`SOUND_WAIT`] later at most; it is
    /// silent up to there.
    pub fn then(&self, next: AudioFeed, length: f64) {
        self.ends(length);
        let mut feeds = self.feeds();
        feeds.late |= feeds.over.is_some();
        let before = feeds.push_next(next, true);
        drop(feeds);
        drop(before);
    }

    /// Plays the sound of `feed` from now on (it is silent until its playback starts, [`SOUND_WAIT`] at most); when it is what
    /// plays or comes next already ([`Self::then`]), that stays as it is, and nothing comes after it.
    pub fn play(&self, feed: AudioFeed) {
        let mut feeds = self.feeds();
        let place = if feeds.now.is(&feed) {
            Some(0)
        } else {
            feeds
                .next
                .iter()
                .position(|next| next.is(&feed))
                .map(|at| at + 1)
        };
        if let Some(place) = place {
            let rest = feeds.next.split_off(place);
            drop(feeds);
            drop(rest);
            return;
        }
        feed.output_as(&feeds.now.feed, false);
        // (M6.1635: what was skipped of the sound that played is said, as at a join.)
        feeds.late |= feeds.now.is_short();
        (feeds.unready, feeds.first) = (true, true);
        let next = std::mem::take(&mut feeds.next);
        let before = std::mem::replace(&mut feeds.before, Vec::with_capacity(4));
        let now = std::mem::replace(&mut feeds.now, Sound::new(feed));
        (feeds.over, feeds.heard_by, feeds.waits) = (None, None, Some(Instant::now()));
        drop(feeds);
        drop((next, before, now));
    }

    /// M6.1632: [`Self::play`] once what is left of the sound that plays now is heard: when that has an end ([`Self::ends`]) that
    /// the output has not taken yet, and nothing is to follow it, the sound of `feed` follows it there as that of a playback
    /// made ready does ([`Self::then`]: from where its playback starts on, silent up to there); else from now on. For a
    /// playback after one that ended, which was not made ready: the sound of that one was cut off where the output was, and
    /// what the output had not taken of its end was not heard (on a busy computer, the last 2 ms of a clip whose length was not
    /// known when it started, when its sound went on past its pictures).
    pub fn play_after(&self, feed: AudioFeed) {
        let mut feeds = self.feeds();
        let left = feeds.next.is_empty()
            && feeds.now.length.is_some()
            && feeds.over.is_none()
            && !feeds.now.is(&feed);
        if !left {
            drop(feeds);
            self.play(feed);
            return;
        }
        // (Not known before, as with `play`.)
        feeds.unready = true;
        let before = feeds.push_next(feed, false);
        drop(feeds);
        drop(before);
    }

    /// M6.1528: nothing comes after the sound that plays now: what was given with [`Self::then`] is let go of (it goes on
    /// elsewhere than it was to).
    pub fn alone(&self) {
        let mut feeds = self.feeds();
        let next = std::mem::take(&mut feeds.next);
        drop(feeds);
        drop(next);
    }

    /// M6.1521: plays nothing until the next [`Self::play`], and what is left of the sound that played is not heard any more:
    /// for an output that is kept while the next playback is still to be made.
    pub fn silence(&self) {
        let rate = self.feeds().now.feed.shared.rate;
        self.play(AudioFeed {
            shared: Arc::new(super::AudioShared {
                rate,
                speed: 1.0,
                place: (0.0, None),
                clock: Arc::default(),
                queue: Mutex::default(),
                waits: std::sync::atomic::AtomicBool::new(false),
            }),
        });
    }

    /// Whether the sound was not without a break so far because the computer did not keep up (M6.1528): what was made ready
    /// to come next was not there in time ([`Self::then`]), or the sound of a playback was decoded, or asked for, too late (and
    /// what was late was skipped). On a computer that keeps up it is `false`. M6.1540: also whether the pictures of a playback
    /// are late now while its sound goes on: its decoder is held up ([`PICTURES_LATE`]; asked for at every buffer, none is
    /// missed). M6.1635: not a sound that was not made ready ([`Self::not_made_ready`]), which said so on any computer: a test
    /// played again, as on a busy computer, whatever was heard after it.
    #[must_use]
    pub fn fell_behind(&self) -> bool {
        let feeds = self.feeds();
        feeds.late
            || feeds.now.is_short()
            || feeds.now.is_unseen()
            || feeds.before.iter().any(Sound::is_unseen)
    }

    /// M6.1635: whether a sound was given that was not made ready ([`Self::play`], [`Self::play_after`]), so far: it does not
    /// follow the one before without a break, also on a computer that keeps up.
    #[must_use]
    pub fn not_made_ready(&self) -> bool {
        self.feeds().unready
    }

    /// M6.1628: whether the sound given last has an end ([`Self::ends`]) that is not heard yet: the output still has to take it,
    /// or plays what it took last after this (as long after the callback that took the end as the output said it takes to
    /// play, or else a buffer's time). Let go of now, the output cuts that off. `false` for a sound without an end, and while
    /// another is to follow it ([`Self::then`]).
    #[must_use]
    pub fn sound_left(&self) -> bool {
        let feeds = self.feeds();
        feeds.next.is_empty()
            && feeds.now.length.is_some()
            && feeds.heard_by.is_none_or(|by| Instant::now() < by)
    }

    /// M6.1654: how long before the picture of what plays now shows, the output takes its sound, in seconds, where that is longer
    /// than with the device's own buffer: as long as the picture waits for the sound (the output's buffer was chosen,
    /// [`Self::picture_waits`], and it says it plays what it takes later than the picture comes up, [`super::PICTURE_LAG`]),
    /// and its last callback. 0 while the picture does not wait: the output takes the sound up to a callback ahead of it, as
    /// with the device's own buffer (and before it has said when it plays). For the window to have what comes after a playback
    /// ready by then: 0.46 s with 8,192 frames at 48 kHz (as the tests' output says), 0.21 s with 4,096.
    #[must_use]
    pub fn takes_ahead(&self) -> f64 {
        let feeds = self.feeds();
        // (Of the one before while what plays now waits for its playback to start: its clock follows that one's.)
        let waiting = feeds.now.clock().get().is_none();
        let sound = feeds
            .before
            .last()
            .filter(|_| waiting)
            .unwrap_or(&feeds.now);
        let shared = &sound.feed.shared;
        let delay = f64::from_bits(
            shared
                .clock
                .delay
                .load(std::sync::atomic::Ordering::Relaxed),
        );
        if shared.waits.load(std::sync::atomic::Ordering::Relaxed) && delay > 0.0 {
            delay + feeds.callback
        } else {
            0.0
        }
    }

    /// M6.1484: [`AudioFeed::picture_waits`], for what plays now and what comes after it. M6.1643: as the output starts: the
    /// picture of what plays now stands at its first until the output's first callback when it waits ([`AudioFeed::hold_picture`]).
    pub fn picture_waits(&self, waits: bool) {
        let feeds = self.feeds();
        feeds.now.feed.picture_waits(waits);
        feeds.now.feed.hold_picture(waits);
    }

    /// [`AudioFeed::fill_heard`] with what plays now and, from its end on, what comes next.
    pub fn fill_heard(&self, out: &mut [f32], channels: usize, heard: Option<OutputTime>) {
        self.feeds().fill(out, channels, heard);
    }
}

impl Feeds {
    /// Has the sound of `next` follow the one given last: what came before `now`, to be let go of outside the output's callback
    /// (but the last one, which is asked for its clock while `now` waits).
    fn push_next(&mut self, next: AudioFeed, ready: bool) -> Vec<Sound> {
        self.next.push_back(Sound {
            ready,
            ..Sound::new(next)
        });
        let mut before = std::mem::replace(&mut self.before, Vec::with_capacity(4));
        if self.waits.is_some()
            && let Some(last) = before.pop()
        {
            self.before.push(last);
        }
        before
    }

    /// The sound given last.
    fn last(&mut self) -> &mut Sound {
        self.next.back_mut().unwrap_or(&mut self.now)
    }

    /// The frame of `now` at which it ends, when that is known.
    fn end(&self) -> Option<u64> {
        let next = self.next.front().map(|next| &next.feed);
        self.now
            .length
            .map(|length| end_frame(&self.now.feed, next, length))
    }

    fn fill(&mut self, out: &mut [f32], channels: usize, heard: Option<OutputTime>) {
        out.fill(0.0);
        if channels == 0 {
            return;
        }
        // `as`: frames of one callback.
        self.callback = (out.len() / channels) as f64 / f64::from(self.now.feed.shared.rate.max(1));
        // M6.1521: the sound goes on without the picture when that takes long.
        if self.waits.is_some_and(|since| self.starts(since)) {
            self.waits = None;
        }
        let mut at = 0;
        if self.over.is_none() && !self.given_up() {
            let Some(now) = self.now.clock().seconds() else {
                return;
            };
            let end = self.end();
            let Some(filled) = self
                .now
                .feed
                .fill_on(out, channels, heard, (now, self.first), end)
            else {
                return;
            };
            at = filled;
        }
        loop {
            let since = match self.over {
                Some(since) => since,
                None => {
                    let since = Instant::now();
                    let rate = self.now.feed.shared.rate;
                    self.over = Some(since);
                    self.heard_by =
                        since.checked_add(heard_in(heard, at, out.len() / channels, rate));
                    since
                }
            };
            if !self.follow_on(since) {
                return;
            }
            // (What comes next may be over in this buffer too.)
            let end = self.end();
            let Some(rest) = out.get_mut(at * channels..) else {
                return;
            };
            let Ok(mut queue) = self.now.feed.shared.queue.lock() else {
                return;
            };
            let frames = rest.len() / channels;
            let left = end.map(|end| end.saturating_sub(queue.taken));
            let left = left.and_then(|left| usize::try_from(left).ok());
            let left = left.filter(|left| *left <= frames);
            let wanted = left.unwrap_or(frames);
            let mut taken = queue.take(rest, channels, wanted);
            // (M6.1638: nothing yet of one that was not made ready, as of the first sound: it starts later.)
            let begins = self.first && queue.taken == 0 && taken == 0;
            queue.short |= taken < wanted && !queue.done && !begins;
            if left.is_some() && queue.done {
                taken = wanted;
            }
            queue.taken = queue.taken.saturating_add(taken as u64);
            drop(queue);
            if left != Some(taken) {
                return;
            }
            at += taken;
        }
    }

    /// Whether what comes next was started before the end of `now` (whose pictures ended before that): it is heard from now on.
    fn given_up(&self) -> bool {
        let next = self.next.front().and_then(|next| next.clock().get());
        next.is_some_and(|start| {
            let end = self
                .now
                .clock()
                .get()
                .zip(self.now.length)
                .and_then(|(zero, length)| {
                    zero.checked_add(Duration::try_from_secs_f64(length).ok()?)
                });
            end.is_none_or(|end| end.saturating_duration_since(start) > EARLY)
        })
    }

    /// Goes over to what comes next, `now` being over since `since`: whether that is heard at once.
    fn follow_on(&mut self, since: Instant) -> bool {
        let Some(next) = self.next.pop_front() else {
            return false;
        };
        let ready = next.ready;
        let before = std::mem::replace(&mut self.now, next);
        let (clock, length) = (self.now.clock(), before.length.unwrap_or(0.0));
        let follows = clock.follow(before.clock(), length);
        let on = clock.goes_on(before.clock(), length);
        self.now.feed.output_as(&before.feed, on);
        // (M6.1638: nothing yet of one that was not made ready, for the output's first buffer after its playback started, is no
        // break either, as of one played at once: it was said to be behind on any computer.)
        (self.over, self.heard_by, self.first) = (None, None, !ready);
        self.waits = (!follows).then_some(since);
        // (M6.1635: one that was not made ready does not follow on time, also on a computer that keeps up.)
        if ready {
            self.late |= !follows || !on;
        } else {
            self.unready |= !follows || !on;
        }
        self.late |= before.is_short();
        self.before.push(before);
        follows
    }

    /// M6.1521: whether `now` waits no longer: it has started, or starts here. Ready a little late, it goes on where the one
    /// before ended; later than that, or when it has waited [`SOUND_WAIT`] since `since` for its picture, with this buffer.
    fn starts(&self, since: Instant) -> bool {
        let clock = self.now.clock();
        if clock.get().is_some() {
            return true;
        }
        let before = self.before.last();
        if let Some((before, length)) = before.and_then(|before| Some((before, before.length?)))
            && clock.follow(before.clock(), length)
        {
            let on = clock.goes_on(before.clock(), length);
            self.now.feed.output_as(&before.feed, on);
            return true;
        }
        let waited = since.elapsed();
        let long = Duration::from_secs_f64(super::JOIN_LATE);
        let ready = clock.ready.load(std::sync::atomic::Ordering::Acquire) && waited > long;
        // (Without its sound, it is started by its picture.)
        let queue = self.now.feed.shared.queue.lock();
        let there = queue.is_ok_and(|queue| !queue.samples.is_empty());
        if there && (ready || waited >= SOUND_WAIT) {
            let _ = clock.start();
        }
        clock.get().is_some()
    }
}

/// M6.1628: how long after a callback that is handed `frames` frames the output plays the frame `at` of them: as long as it
/// says it takes to play what it takes (`heard`), or else a buffer of them, and the frames before that one.
fn heard_in(heard: Option<OutputTime>, at: usize, frames: usize, rate: u32) -> Duration {
    let latency = heard.map(|heard| heard.latency).filter(|latency| {
        *latency > Duration::ZERO && latency.as_secs_f64() <= super::AUDIO_MOST_LATENCY
    });
    let rate = f64::from(rate.max(1));
    // `as`: frames of one buffer.
    let seconds =
        |frames: usize| Duration::try_from_secs_f64(frames as f64 / rate).unwrap_or_default();
    latency
        .unwrap_or_else(|| seconds(frames))
        .saturating_add(seconds(at))
}

/// The frame of `now` at which its playback of `length` seconds ends and `next` starts. Of one sound that goes on (a track, or
/// clips of a file one after the other), the one that the next is decoded from: counted from the length alone it could be one
/// off, which is a click.
fn end_frame(now: &AudioFeed, next: Option<&AudioFeed>, length: f64) -> u64 {
    let now = &now.shared;
    let rate = f64::from(now.rate);
    // `as` saturates; the positions are in files of at most hours.
    let long = (length * rate).round() as u64;
    let (from, own_end) = now.place;
    let place = |seconds: f64| (seconds * rate).trunc();
    let Some(end) = own_end.or(next.map(|next| next.shared.place.0)) else {
        return long;
    };
    let exact = (place(end) - place(from)) as u64;
    if (now.speed - 1.0).abs() < f64::EPSILON && exact.abs_diff(long) <= 2 {
        exact
    } else {
        long
    }
}

impl AudioFeed {
    /// Takes over what is known of the output that played `before`; when it goes on right where that ended (`on`), also how
    /// late its sound was.
    fn output_as(&self, before: &Self, on: bool) {
        self.picture_waits(
            before
                .shared
                .waits
                .load(std::sync::atomic::Ordering::Relaxed),
        );
        // (One after the other: no two locks at a time.)
        let known = before.shared.queue.lock().ok();
        let known = known.map(|queue| (queue.heard, queue.allowed, queue.next));
        if let Some((heard, allowed, next)) = known
            && let Ok(mut queue) = self.shared.queue.lock()
        {
            queue.heard = heard;
            queue.next = next;
            queue.allowed = allowed.filter(|_| on);
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use super::super::{AudioFeed, AudioQueue, AudioShared, Clock, OutputTime, Player};
    use super::{AudioOutlet, SOUND_WAIT};

    const RATE: u32 = 48_000;

    /// The sound of a playback from `place` of its file on, of `frames` frames of `value` and no more.
    fn feed(clock: Clock, place: f64, frames: usize, value: f32) -> AudioFeed {
        AudioFeed {
            shared: Arc::new(AudioShared {
                rate: RATE,
                speed: 1.0,
                place: (place, None),
                clock: Arc::new(clock),
                queue: Mutex::new(AudioQueue {
                    samples: vec![value; frames * 2].into(),
                    done: true,
                    ..AudioQueue::default()
                }),
                waits: AtomicBool::new(false),
            }),
        }
    }

    /// A clock that started `ago` seconds ago.
    fn started(ago: f64) -> Clock {
        let clock = Clock::default();
        let zero = Instant::now().checked_sub(Duration::from_secs_f64(ago));
        clock.zero.set(zero.unwrap()).unwrap();
        clock
    }

    fn ready() -> Clock {
        let clock = Clock::kept_back();
        clock.ready.store(true, Ordering::Relaxed);
        clock
    }

    /// The left samples of the next `frames` frames.
    fn played(outlet: &AudioOutlet, frames: usize, at: f64) -> Vec<f32> {
        let heard = OutputTime {
            latency: Duration::from_millis(20),
            at: Duration::from_secs_f64(at),
        };
        let mut out = vec![9.0; frames * 2];
        outlet.fill_heard(&mut out, 2, Some(heard));
        out.chunks(2).map(|frame| frame[0]).collect()
    }

    /// The sound of the next clip follows in the same buffer, at the frame at which the clip ends, also when the sound of the
    /// first is over before; its clock goes on from there, and how late the sound was is kept.
    #[test]
    fn the_next_sound_follows_in_the_same_buffer() {
        for (sound, silent) in [(1000, 0), (700, 300)] {
            let first = feed(started(0.004), 0.0, sound, 0.5);
            let zero = first.shared.clock.get().unwrap();
            let next = feed(ready(), 1000.0 / 48_000.0, 48_000, 0.25);
            let outlet = AudioOutlet::new(first.clone());
            let length = 1000.0 / 48_000.0;
            outlet.then(next.clone(), length);
            // (A sound that comes next already stays so.)
            outlet.play(next.clone());
            let mut all = played(&outlet, 960, 0.0);
            assert!(next.shared.clock.get().is_none());
            all.extend(played(&outlet, 960, 0.02));
            let wanted = [vec![0.5; sound], vec![0.0; silent], vec![0.25; 920]];
            assert_eq!(all, wanted.concat());
            assert!(!outlet.fell_behind());
            let start = next.shared.clock.get().unwrap() - zero;
            assert!((start.as_secs_f64() - length).abs() < 1e-6);
            let (first, next) = (first.shared.queue.lock(), next.shared.queue.lock());
            let (first, next) = (first.unwrap(), next.unwrap());
            assert_eq!((next.taken, next.skip), (920, 0));
            assert!(next.allowed.is_some() && next.allowed == first.allowed);
        }
    }

    /// M6.1654: an output whose buffer was chosen takes the sound ahead of the picture by as long as the picture waits for it and
    /// a callback: of 8,192 frames, said to be heard 341 ms on (two callbacks, as the tests' output says), 291 and 171 ms; of
    /// 4,096 said 171 ms on, 121 and 85 ms. Of 480 frames said 20 ms on, nothing: the picture does not wait (as with the
    /// device's own buffer, also when that says 341 ms). Nothing before the first callback; and while the next sound waits for
    /// its playback to start, the time of the one before it.
    #[test]
    fn the_sound_is_taken_ahead_by_the_pictures_wait_and_a_callback() {
        let rate = f64::from(RATE);
        let cases = [
            (
                8_192,
                0.341,
                true,
                0.341 - super::super::PICTURE_LAG + 8_192.0 / rate,
            ),
            (
                4_096,
                0.171,
                true,
                0.171 - super::super::PICTURE_LAG + 4_096.0 / rate,
            ),
            (480, 0.02, true, 0.0),
            (8_192, 0.341, false, 0.0),
        ];
        for (frames, latency, waits, on_time) in cases {
            let first = feed(started(0.0), 0.0, 1_000, 0.5);
            let outlet = AudioOutlet::new(first.clone());
            outlet.picture_waits(waits);
            assert_eq!(outlet.takes_ahead(), 0.0);
            let next = feed(Clock::kept_back(), 1_000.0 / rate, 48_000, 0.25);
            outlet.then(next.clone(), 1_000.0 / rate);
            let heard = OutputTime {
                latency: Duration::from_secs_f64(latency),
                at: Duration::ZERO,
            };
            let mut out = vec![9.0; frames * 2];
            outlet.fill_heard(&mut out, 2, Some(heard));
            // (The next one waits for its first picture.)
            assert!(next.shared.clock.get().is_none());
            let found = outlet.takes_ahead();
            // M6.1682: the picture waits for as late as the sound starts after the clock's zero too (M6.1484: the frames the
            // output may play behind the clock), which is the time this test takes from the clock's zero to the callback: it was
            // taken to be nothing, and a run held up 3.2 ms between the two on a busy computer failed.
            let ahead = |late: f64| {
                let waited = latency - super::super::PICTURE_LAG + late;
                if waits && waited > 0.0 {
                    waited + frames as f64 / rate
                } else {
                    0.0
                }
            };
            assert!((ahead(0.0) - on_time).abs() < 1e-9);
            let allowed = first.shared.queue.lock().unwrap().allowed.unwrap();
            let late = allowed as f64 / rate;
            assert!(
                (found - ahead(late)).abs() < 1e-9,
                "{frames} {latency} {waits}, {late} s late: {found}, not {}",
                ahead(late)
            );
        }
    }

    /// A next clip that is not ready where the first ends is waited for in silence, and is heard once it starts; so is one that
    /// is played instead.
    #[test]
    fn a_sound_that_is_not_ready_is_waited_for_in_silence() {
        let first = feed(started(0.0), 0.0, 48_000, 0.5);
        let next = feed(Clock::kept_back(), 0.01, 48_000, 0.25);
        let outlet = AudioOutlet::new(first);
        outlet.then(next.clone(), 0.01);
        let all = played(&outlet, 960, 0.0);
        assert_eq!(all, [vec![0.5; 480], vec![0.0; 480]].concat());
        assert!(outlet.fell_behind());
        assert_eq!(played(&outlet, 480, 0.02), vec![0.0; 480]);
        let _ = next.shared.clock.start();
        assert_eq!(played(&outlet, 480, 0.03), vec![0.25; 480]);

        let other = feed(Clock::default(), 0.0, 48_000, 0.75);
        outlet.play(other.clone());
        assert_eq!(played(&outlet, 480, 0.04), vec![0.0; 480]);
        let _ = other.shared.clock.start();
        assert_eq!(played(&outlet, 480, 0.05), vec![0.75; 480]);
    }

    /// M6.1632: a sound played after one whose end the output has not taken yet follows that end, as one made ready, and waits
    /// in silence for its playback to start; it is said not to have been made ready (M6.1635: and not to be behind, on a
    /// computer that keeps up; it said so). After an end that was taken, after
    /// a sound without an end, and in the place of one that is to follow, it is heard from now on, as with `play`; the sound that
    /// plays stays so. (`play` cuts off what is left of the end: the last 240 frames here.)
    #[test]
    fn a_sound_played_after_another_follows_its_end() {
        let first = || feed(started(0.0), 0.0, 48_000, 0.5);
        let other = || feed(Clock::default(), 0.015, 48_000, 0.75);
        let outlet = AudioOutlet::new(first());
        outlet.ends(0.015);
        assert_eq!(played(&outlet, 480, 0.0), vec![0.5; 480]);
        assert!(!outlet.fell_behind());
        let next = other();
        outlet.play_after(next.clone());
        assert!(outlet.not_made_ready() && !outlet.fell_behind());
        let wanted = [vec![0.5; 240], vec![0.0; 240]].concat();
        assert_eq!(played(&outlet, 480, 0.01), wanted);
        assert_eq!(played(&outlet, 480, 0.02), vec![0.0; 480]);
        let _ = next.shared.clock.start();
        assert_eq!(played(&outlet, 480, 0.03), vec![0.75; 480]);
        assert!(!outlet.fell_behind());
        // (The sound that plays.)
        outlet.play_after(next);
        assert_eq!(played(&outlet, 480, 0.04), vec![0.75; 480]);

        let outlet = AudioOutlet::new(first());
        outlet.ends(0.015);
        let _ = played(&outlet, 480, 0.0);
        outlet.play(other());
        assert_eq!(played(&outlet, 480, 0.01), vec![0.0; 480], "play");

        for ends in [Some(0.005), None] {
            let outlet = AudioOutlet::new(first());
            if let Some(length) = ends {
                outlet.ends(length);
            }
            let _ = played(&outlet, 480, 0.0);
            let next = other();
            outlet.play_after(next.clone());
            assert_eq!(played(&outlet, 480, 0.01), vec![0.0; 480], "{ends:?}");
            let _ = next.shared.clock.start();
            assert_eq!(played(&outlet, 480, 0.02), vec![0.75; 480], "{ends:?}");
        }

        let outlet = AudioOutlet::new(first());
        outlet.then(feed(ready(), 0.015, 48_000, 0.25), 0.015);
        let next = other();
        outlet.play_after(next.clone());
        let _ = next.shared.clock.start();
        assert_eq!(
            played(&outlet, 480, 0.0),
            vec![0.75; 480],
            "in the place of one to follow"
        );
    }

    /// M6.1528: what is not decoded in time, or is given after the sound before it is over, is said to be behind. M6.1635: a
    /// sound that was not made ready is not, on a computer that keeps up; it is said not to have been made ready. One that was
    /// not decoded in time is said to be behind also when another is played after it.
    #[test]
    fn it_says_when_it_fell_behind() {
        let slow = feed(started(0.0), 0.0, 100, 0.5);
        slow.shared.queue.lock().unwrap().done = false;
        let outlet = AudioOutlet::new(slow);
        assert!(!outlet.fell_behind());
        let _ = played(&outlet, 480, 0.0);
        assert!(outlet.fell_behind());

        let outlet = AudioOutlet::new(feed(started(0.0), 0.0, 48_000, 0.5));
        outlet.ends(0.01);
        assert_eq!(played(&outlet, 960, 0.0)[480..], vec![0.0; 480]);
        assert!(!outlet.fell_behind());
        outlet.then(feed(ready(), 0.01, 48_000, 0.25), 0.01);
        assert!(outlet.fell_behind());
        assert!(!outlet.not_made_ready());

        // M6.1635: played without having been made ready, at once or after the end of the one that plays.
        for after in [false, true] {
            let outlet = AudioOutlet::new(feed(started(0.0), 0.0, 48_000, 0.5));
            outlet.ends(0.01);
            let _ = played(&outlet, 240, 0.0);
            let next = feed(Clock::default(), 0.0, 48_000, 0.25);
            if after {
                outlet.play_after(next.clone());
            } else {
                outlet.play(next.clone());
            }
            let _ = played(&outlet, 480, 0.005);
            let _ = next.shared.clock.start();
            let _ = played(&outlet, 480, 0.015);
            assert!(outlet.not_made_ready(), "{after}");
            assert!(!outlet.fell_behind(), "{after}");
        }
        let slow = feed(started(0.0), 0.0, 100, 0.5);
        slow.shared.queue.lock().unwrap().done = false;
        let outlet = AudioOutlet::new(slow);
        let _ = played(&outlet, 480, 0.0);
        outlet.play(feed(Clock::default(), 0.0, 48_000, 0.25));
        assert!(outlet.fell_behind(), "short, then another");

        // M6.1540: the pictures, up to so many seconds, of a playback of 0.8 seconds that is over.
        for (pictures, behind) in [
            (None, false),
            (Some(0.5), true),
            (Some(0.7), false),
            (Some(f64::INFINITY), false),
        ] {
            let sound = feed(started(10.0), 0.0, 48_000, 0.5);
            if let Some(until) = pictures {
                sound.shared.clock.hands(until);
            }
            let outlet = AudioOutlet::new(sound);
            outlet.ends(0.8);
            assert_eq!(outlet.fell_behind(), behind, "{pictures:?}");
        }
    }

    /// M6.1635: nothing yet of the sound the output begins with, for its first buffer (a playback that was not made ready, whose
    /// sound is decoded as it starts), is not said to be behind: the sound starts that much later. Nor of one played in the place
    /// of another. Of one made ready, at its join, it is. (The first said so on any computer: a test played again, as on a busy
    /// one, whatever was heard after it.)
    #[test]
    fn a_sound_not_there_yet_as_it_starts_is_not_behind() {
        let empty = |clock| {
            let sound = feed(clock, 0.0, 0, 0.5);
            sound.shared.queue.lock().unwrap().done = false;
            sound
        };
        let decoded = |sound: &AudioFeed| {
            let samples = &mut sound.shared.queue.lock().unwrap().samples;
            samples.extend(vec![0.5; 9_600]);
        };
        let sound = empty(started(0.0));
        let outlet = AudioOutlet::new(sound.clone());
        assert_eq!(played(&outlet, 480, 0.0), vec![0.0; 480]);
        assert!(!outlet.fell_behind());
        decoded(&sound);
        assert_eq!(played(&outlet, 480, 0.01), vec![0.5; 480]);
        assert!(!outlet.fell_behind());

        let outlet = AudioOutlet::new(feed(started(0.0), 0.0, 48_000, 0.25));
        let _ = played(&outlet, 480, 0.0);
        let next = empty(Clock::default());
        outlet.play(next.clone());
        let _ = next.shared.clock.start();
        assert_eq!(played(&outlet, 480, 0.01), vec![0.0; 480]);
        decoded(&next);
        assert_eq!(played(&outlet, 480, 0.02), vec![0.5; 480]);
        assert!(!outlet.fell_behind() && outlet.not_made_ready());

        // (The first sound ended 10 ms ago: the next one's clock goes on from there.)
        let outlet = AudioOutlet::new(feed(started(0.02), 0.0, 48_000, 0.25));
        outlet.ends(0.01);
        let next = empty(ready());
        outlet.then(next.clone(), 0.01);
        assert_eq!(played(&outlet, 480, 0.0), vec![0.25; 480]);
        assert!(!outlet.fell_behind());
        let _ = played(&outlet, 480, 0.01);
        assert!(outlet.fell_behind() && !outlet.not_made_ready());
    }

    /// M6.1638: nor of one played after the end of another ([`AudioOutlet::play_after`]), which was not made ready either: its
    /// playback started before the output took that end (it follows in the same buffer), or after (it waits in silence). It was
    /// said to be behind, on any computer: a test played again, as on a busy one, whatever was heard after it.
    #[test]
    fn a_sound_played_after_another_and_not_there_yet_is_not_behind() {
        for started_before in [false, true] {
            // (Its pictures over 5 ms ago, and the output behind: the next one starts after that.)
            let outlet = AudioOutlet::new(feed(started(0.02), 0.0, 48_000, 0.5));
            outlet.ends(0.015);
            assert_eq!(played(&outlet, 480, 0.0), vec![0.5; 480]);
            let next = feed(Clock::default(), 0.0, 0, 0.25);
            next.shared.queue.lock().unwrap().done = false;
            outlet.play_after(next.clone());
            if started_before {
                let _ = next.shared.clock.start();
            }
            let end = played(&outlet, 480, 0.01);
            assert_eq!(end, [vec![0.5; 240], vec![0.0; 240]].concat());
            let _ = next.shared.clock.start();
            assert_eq!(played(&outlet, 480, 0.02), vec![0.0; 480]);
            let found = (outlet.fell_behind(), outlet.not_made_ready());
            assert_eq!(found, (false, true), "{started_before}");
            next.shared
                .queue
                .lock()
                .unwrap()
                .samples
                .extend(vec![0.25; 9_600]);
            assert!(played(&outlet, 480, 0.03).contains(&0.25));
        }
    }

    /// M6.1628: a sound with an end is left (its output is not to be let go of) until the output took its end and played it: as
    /// long after that callback as the output said it takes to play, or else a buffer's time. Not one without an end, nor one
    /// that another is to follow.
    #[test]
    fn a_sound_is_left_until_its_end_is_heard() {
        let take = |outlet: &AudioOutlet, latency: Option<u64>| {
            let heard = latency.map(|ms| OutputTime {
                latency: Duration::from_millis(ms),
                at: Duration::ZERO,
            });
            let mut out = vec![0.0; 480 * 2];
            outlet.fill_heard(&mut out, 2, heard);
        };
        let sound = || feed(started(0.0), 0.0, 48_000, 0.5);
        let outlet = AudioOutlet::new(sound());
        take(&outlet, Some(500));
        assert!(!outlet.sound_left(), "without an end");
        outlet.ends(0.02);
        assert!(outlet.sound_left(), "its end still to be taken");
        // (Half a second to play: long past the look after it, also on a busy computer.)
        take(&outlet, Some(500));
        assert!(outlet.sound_left(), "its end taken, and still to be played");
        // (A millisecond to play, or a buffer's 10 ms: its end is heard before the look 50 ms later.)
        for latency in [Some(1), None] {
            let outlet = AudioOutlet::new(sound());
            outlet.ends(0.005);
            take(&outlet, latency);
            std::thread::sleep(Duration::from_millis(50));
            assert!(!outlet.sound_left(), "{latency:?}");
        }
        let outlet = AudioOutlet::new(sound());
        outlet.then(feed(ready(), 0.02, 48_000, 0.25), 0.02);
        assert!(!outlet.sound_left(), "another to follow it");
    }

    /// M6.1521: at a join the sound waits [`SOUND_WAIT`] at most for the next clip's first picture, and then goes on from the
    /// clip's start; one that has none yet starts with its picture, and so does a playback that comes after no other.
    #[test]
    fn a_sound_waits_only_so_long_for_the_picture() {
        let ago = |waited: Duration| Instant::now().checked_sub(waited).unwrap();
        let join = |frames: usize| {
            let first = feed(started(0.0), 0.0, 48_000, 0.5);
            let next = feed(Clock::kept_back(), 0.01, frames, 0.25);
            let outlet = AudioOutlet::new(first);
            outlet.then(next.clone(), 0.01);
            assert_eq!(played(&outlet, 960, 0.0)[480..], vec![0.0; 480]);
            (outlet, next)
        };
        let (outlet, next) = join(48_000);
        assert!(outlet.feeds().waits.is_some());
        // (A minute that is to come: a busy computer may take its time here.)
        let to_come = Instant::now() + Duration::from_secs(60);
        outlet.feeds().waits = Some(to_come);
        assert_eq!(played(&outlet, 480, 0.02), vec![0.0; 480]);
        assert!(next.shared.clock.get().is_none());
        outlet.feeds().waits = Some(ago(SOUND_WAIT));
        assert_eq!(played(&outlet, 480, 0.03), vec![0.25; 480]);
        assert!(next.shared.clock.seconds().unwrap() < 5.0);
        assert!(outlet.feeds().waits.is_none());

        let (outlet, next) = join(0);
        outlet.feeds().waits = Some(ago(Duration::from_secs(5)));
        assert_eq!(played(&outlet, 480, 0.02), vec![0.0; 480]);
        assert!(next.shared.clock.get().is_none());

        // One that is played after another without having been made ready.
        let other = feed(Clock::default(), 0.0, 48_000, 0.75);
        outlet.play(other);
        outlet.feeds().waits = Some(ago(SOUND_WAIT));
        assert_eq!(played(&outlet, 480, 0.03), vec![0.75; 480]);

        // Nothing of the one before is left, and what comes after it is heard.
        outlet.silence();
        assert_eq!(played(&outlet, 480, 0.04), vec![0.0; 480]);
        outlet.play(feed(started(0.0), 0.0, 48_000, 0.5));
        assert_eq!(played(&outlet, 480, 0.05), vec![0.5; 480]);

        let alone = AudioOutlet::new(feed(Clock::default(), 0.0, 48_000, 0.5));
        assert!(alone.feeds().waits.is_none());
        assert_eq!(played(&alone, 480, 0.0), vec![0.0; 480]);
    }

    /// M6.1521: the window may be a clip ahead of the output (one with a big buffer): the clip between is heard whole, also when
    /// it fits into the buffer.
    #[test]
    fn a_clip_given_before_the_one_before_it_is_heard() {
        let first = feed(started(0.0), 0.0, 48_000, 0.5);
        let (second, third) = (
            feed(ready(), 0.01, 48_000, 0.25),
            feed(ready(), 0.015, 48_000, 0.75),
        );
        let outlet = AudioOutlet::new(first);
        outlet.then(second.clone(), 0.01);
        outlet.play(second.clone());
        outlet.then(third.clone(), 0.005);
        let wanted = [vec![0.5; 480], vec![0.25; 240], vec![0.75; 480]];
        assert_eq!(played(&outlet, 1_200, 0.0), wanted.concat());
        let zero = |feed: &AudioFeed| feed.shared.clock.get().unwrap();
        let length = (zero(&third) - zero(&second)).as_secs_f64();
        assert!((length - 0.005).abs() < 1e-6);
    }

    /// M6.1521: a playback whose pictures end seconds before its clip does not hold up the next one, which started that much
    /// later than it was let go.
    #[test]
    fn pictures_that_end_early_do_not_hold_up_the_next() {
        let before = Player::start_black(None, (0.0, 100.0), 30.0, None, 1.0);
        let next = Player::start_ready(
            (None, None),
            (0.0, Some(1.0), false),
            (30.0, None),
            None,
            1.0,
        );
        let begun = Instant::now();
        while before.clock.get().is_none() || !next.clock.ready.load(Ordering::Acquire) {
            assert!(begun.elapsed() < disccraft_test_support::LONGEST_WAIT);
            std::thread::sleep(Duration::from_millis(2));
        }
        next.go_on(&before, 100.0);
        while next.clock.get().is_none() {
            assert!(begun.elapsed() < disccraft_test_support::LONGEST_WAIT);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(next.clock.seconds().unwrap() >= 0.0);
    }

    /// M6.1521: a sound is not heard past its clip's end, also when nothing comes after it yet; and one that is started before
    /// the end of the one before (whose pictures were over) is heard at once.
    #[test]
    fn a_sound_ends_with_its_clip() {
        let first = feed(started(0.0), 0.0, 48_000, 0.5);
        let outlet = AudioOutlet::new(first);
        outlet.ends(0.01);
        let wanted = [vec![0.5; 480], vec![0.0; 480]].concat();
        assert_eq!(played(&outlet, 960, 0.0), wanted);
        assert_eq!(played(&outlet, 480, 0.02), vec![0.0; 480]);
        // (Given after that, when the end is long ago.)
        let next = feed(started(0.0), 0.01, 48_000, 0.25);
        outlet.then(next, 0.01);
        assert_eq!(played(&outlet, 480, 0.03), vec![0.25; 480]);

        let outlet = AudioOutlet::new(feed(started(0.0), 0.0, 96_000, 0.5));
        let next = feed(ready(), 2.0, 48_000, 0.25);
        outlet.then(next.clone(), 2.0);
        assert_eq!(played(&outlet, 480, 0.0), vec![0.5; 480]);
        let _ = next.shared.clock.start();
        assert_eq!(played(&outlet, 480, 0.01), vec![0.25; 480]);
    }

    /// The clocks of clips made ready follow one another without the time that each took to start, and one that comes long after
    /// the end of the one before starts then.
    #[test]
    fn a_clock_goes_on_from_the_one_before() {
        let before = started(0.03);
        before.wait(0.1);
        let next = ready();
        assert!(next.follow(&before, 0.02));
        assert!((next.seconds().unwrap() - 0.01).abs() < 0.02);
        assert!(next.goes_on(&before, 0.02));
        // The picture stays as long behind the sound.
        assert!(next.picture(next.get().unwrap()) < 1e-9);
        // An end that is to come.
        let next = ready();
        assert!(next.follow(&before, 5.0) && next.seconds().unwrap() < 0.0);
        for (next, length) in [(Clock::kept_back(), 0.02), (ready(), -1.0)] {
            assert!(!next.follow(&before, length) && next.get().is_none());
        }
        let next = ready();
        assert!(!next.follow(&started(1.0), 0.5) && next.get().is_none());
    }
}
