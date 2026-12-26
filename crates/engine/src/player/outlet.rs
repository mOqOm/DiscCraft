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
}

impl Sound {
    fn new(feed: AudioFeed) -> Self {
        Self { feed, length: None }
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
    /// M6.1521: since when `now`, which comes after another, waits for its first picture.
    waits: Option<Instant>,
    /// M6.1528: [`AudioOutlet::fell_behind`], up to `now`.
    behind: bool,
    /// The sounds that come after it, one after the other: more than one when the window is ahead of the output (M6.1521).
    next: VecDeque<Sound>,
    /// Those before `now`, the last one last: let go of outside the output's callback, which is not to wait for memory given
    /// back.
    before: Vec<Sound>,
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
                waits: None,
                behind: false,
                next: VecDeque::new(),
                before: Vec::with_capacity(4),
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
        feeds.behind |= feeds.over.is_some();
        feeds.next.push_back(Sound::new(next));
        let before = std::mem::take(&mut feeds.before);
        // (The last one is asked for its clock while the one after it waits.)
        let mut before = before.into_iter();
        feeds.before = Vec::with_capacity(4);
        if feeds.waits.is_some()
            && let Some(last) = before.next_back()
        {
            feeds.before.push(last);
        }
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
        feeds.behind = true;
        let next = std::mem::take(&mut feeds.next);
        let before = std::mem::replace(&mut feeds.before, Vec::with_capacity(4));
        let now = std::mem::replace(&mut feeds.now, Sound::new(feed));
        (feeds.over, feeds.waits) = (None, Some(Instant::now()));
        drop(feeds);
        drop((next, before, now));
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

    /// Whether the sound was not without a break so far (M6.1528): what came next was not there in time ([`Self::then`]) or was not
    /// known before ([`Self::play`]), or the sound of a playback was decoded, or asked for, too late. On a computer that keeps
    /// up it is `false` as long as each playback was made ready. M6.1540: also whether the pictures of a playback are late now
    /// while its sound goes on: its decoder is held up ([`PICTURES_LATE`]; asked for at every buffer, none is missed).
    #[must_use]
    pub fn fell_behind(&self) -> bool {
        let feeds = self.feeds();
        feeds.behind
            || feeds.now.is_short()
            || feeds.now.is_unseen()
            || feeds.before.iter().any(Sound::is_unseen)
    }

    /// M6.1484: [`AudioFeed::picture_waits`], for what plays now and what comes after it.
    pub fn picture_waits(&self, waits: bool) {
        self.feeds().now.feed.picture_waits(waits);
    }

    /// [`AudioFeed::fill_heard`] with what plays now and, from its end on, what comes next.
    pub fn fill_heard(&self, out: &mut [f32], channels: usize, heard: Option<OutputTime>) {
        self.feeds().fill(out, channels, heard);
    }
}

impl Feeds {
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
            let Some(filled) = self.now.feed.fill_at(out, channels, heard, now, end) else {
                return;
            };
            at = filled;
        }
        loop {
            let since = *self.over.get_or_insert_with(Instant::now);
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
            queue.short |= taken < wanted && !queue.done;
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
        let before = std::mem::replace(&mut self.now, next);
        let (clock, length) = (self.now.clock(), before.length.unwrap_or(0.0));
        let follows = clock.follow(before.clock(), length);
        let on = clock.goes_on(before.clock(), length);
        self.now.feed.output_as(&before.feed, on);
        self.over = None;
        self.waits = (!follows).then_some(since);
        self.behind |= !follows || !on || before.is_short();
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

    /// M6.1528: what is not decoded in time, or is given after the sound before it is over, is said to be behind.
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
