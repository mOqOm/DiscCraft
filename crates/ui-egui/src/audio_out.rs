//! 再生の音（ROADMAP M6.175）。OS の既定の出力デバイス（cpal: Windows は WASAPI、macOS は Core Audio、Linux は
//! ALSA）に、engine の [`AudioFeed`] から音を渡す。デバイスがない・開けないときは、音なしで映像だけを再生する。

use crate::i18n::{tl, tlf};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, FromSample, SampleFormat, SizedSample, StreamConfig, SupportedBufferSize};
use disccraft_engine::{AudioFeed, AudioOutlet, OutputTime};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// 開いた出力デバイス（まだ鳴らしていない）。
pub(crate) struct AudioDevice {
    device: Device,
    config: StreamConfig,
    format: SampleFormat,
}

enum Device {
    System(cpal::Device),
    /// An output that writes down what it plays.
    #[cfg(test)]
    Written(written::Written),
}

/// 鳴っている出力。落とすと止まる。
pub(crate) struct AudioOut {
    _stream: Stream,
    /// What it plays: one playback's sound after another's (M6.1515).
    outlet: AudioOutlet,
    /// The device it was opened on, when it can be told from others, and how.
    opened: (Option<cpal::DeviceId>, StreamConfig),
    /// The device is gone, or the output has to be opened again.
    lost: Arc<AtomicBool>,
}

#[expect(dead_code, reason = "held for as long as it plays")]
enum Stream {
    System(cpal::Stream),
    #[cfg(test)]
    Written(written::Playing),
}

impl AudioOut {
    /// M6.1515: has the sound of `next`, a playback made ready, follow the one that plays, which is `length` seconds long on
    /// its clock ([`AudioOutlet::then`]).
    pub(crate) fn then(&self, next: AudioFeed, length: f64) {
        self.outlet.then(next, length);
    }

    /// M6.1521: the sound given last ends `length` seconds after its playback's start ([`AudioOutlet::ends`]).
    pub(crate) fn ends(&self, length: f64) {
        self.outlet.ends(length);
    }

    /// M6.1521: the output kept for the playback that comes after the one it played, which is not heard any more.
    pub(crate) fn kept(self) -> Self {
        self.outlet.silence();
        self
    }

    /// M6.1528: nothing comes after the sound that plays now ([`AudioOutlet::alone`]).
    pub(crate) fn alone(&self) {
        self.outlet.alone();
    }

    /// M6.1628: whether the end of the sound given last is still to be heard ([`AudioOutlet::sound_left`]): let go of now, the
    /// output cuts it off. Not on a device that is gone.
    pub(crate) fn sound_left(&self) -> bool {
        !self.is_lost() && self.outlet.sound_left()
    }

    /// M6.1654: how long before the picture of what it plays shows, it takes the sound for it, in seconds, where that is longer
    /// than with the device's own buffer ([`AudioOutlet::takes_ahead`]; 0 on a device that is gone).
    pub(crate) fn takes_ahead(&self) -> f64 {
        if self.is_lost() {
            0.0
        } else {
            self.outlet.takes_ahead()
        }
    }

    /// Whether the device is gone, or has to be opened again: nothing is heard.
    pub(crate) fn is_lost(&self) -> bool {
        self.lost.load(Ordering::Relaxed)
    }

    /// Whether `device`, opened now, is the one that plays, as it was opened.
    pub(crate) fn is_on(&self, device: &AudioDevice) -> bool {
        self.opened.0.is_some() && self.opened == device.opened() && !self.is_lost()
    }
}

/// The output device chosen in Preferences ▸ Audio/Video Output (its name); `None`: the system's default.
static CHOSEN: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Chooses the output device playback uses from now on, by name (`None`: the system's default).
pub(crate) fn choose_device(name: Option<String>) {
    *CHOSEN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = name.filter(|name| !name.is_empty());
}

/// The buffer size chosen in Audio Hardware Settings (M6.1315), in samples; `None`: the device's own.
static BUFFER: std::sync::Mutex<Option<u32>> = std::sync::Mutex::new(None);

/// Chooses the buffer size of the output playback opens from now on, in samples (`None`: the device's own).
pub(crate) fn choose_buffer(samples: Option<u32>) {
    *BUFFER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) =
        samples.filter(|samples| *samples > 0);
}

/// The buffer `samples` asks for, within what the device takes (`supported`, when it says).
///
/// M6.1484: a range of one size is not what the device takes but the period it works in (Windows' shared mode says
/// 480 to 480 at 48 kHz): the size chosen is asked for as it is. It was brought to the period, and the setting did
/// nothing.
fn buffer_size(samples: Option<u32>, supported: &SupportedBufferSize) -> BufferSize {
    match (samples, supported) {
        (None, _) => BufferSize::Default,
        (Some(samples), SupportedBufferSize::Range { min, max }) if min < max => {
            BufferSize::Fixed(samples.clamp(*min, *max))
        }
        (Some(samples), _) => BufferSize::Fixed(samples),
    }
}

/// A device's name as the system shows it.
fn name_of(device: &cpal::Device) -> Option<String> {
    device
        .description()
        .ok()
        .map(|description| description.name().to_owned())
}

/// The names of the output devices the system has now, in its order.
pub(crate) fn device_names() -> Vec<String> {
    cpal::default_host()
        .output_devices()
        .map(|devices| devices.filter_map(|device| name_of(&device)).collect())
        .unwrap_or_default()
}

impl AudioDevice {
    /// 既定の出力デバイスとその既定の形式。環境設定で選んだデバイスがあればそれを使い、なくなっていれば（抜かれた
    /// など）既定のデバイスに戻る。
    pub(crate) fn open_default() -> Result<Self, String> {
        #[cfg(test)]
        if let Some(device) = written::device() {
            return device;
        }
        if !crate::sandbox::allows("play sound") {
            return Err("no sound in the UI sweep".to_owned());
        }
        let host = cpal::default_host();
        let chosen = CHOSEN
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let named = chosen.and_then(|name| {
            host.output_devices()
                .ok()?
                .find(|device| name_of(device).as_deref() == Some(name.as_str()))
        });
        let device = named
            .or_else(|| host.default_output_device())
            .ok_or_else(|| tl!("the system has no sound output device").to_owned())?;
        let supported = device
            .default_output_config()
            .map_err(|error| error.to_string())?;
        let samples = *BUFFER
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let buffer = buffer_size(samples, supported.buffer_size());
        let mut config: StreamConfig = supported.config();
        config.buffer_size = buffer;
        Ok(Self {
            device: Device::System(device),
            format: supported.sample_format(),
            config,
        })
    }

    /// サンプリング周波数（Hz）。音はこの周波数でデコードする。
    pub(crate) fn rate(&self) -> u32 {
        self.config.sample_rate
    }

    /// `feed` の音を鳴らし始める。A buffer size the device does not take (M6.1315), to open or to start (M6.1484), gives
    /// way to its own.
    pub(crate) fn play(self, feed: AudioFeed) -> Result<AudioOut, String> {
        self.play_on(feed, None)
    }

    /// M6.1515: [`Self::play`] on `out`, which played the clip before, when that is this device: it plays on (it was closed and
    /// opened again, and the sound was gone for that time). Another device, one that was lost, or another setting is opened, as
    /// before.
    pub(crate) fn play_on(
        self,
        feed: AudioFeed,
        out: Option<AudioOut>,
    ) -> Result<AudioOut, String> {
        self.play_on_as(feed, out, false)
    }

    /// M6.1632: [`Self::play_on`] once what is left of the sound that `out` plays is heard ([`AudioOutlet::play_after`]): for a
    /// playback after one that ended, which was not made ready.
    pub(crate) fn play_after(
        self,
        feed: AudioFeed,
        out: Option<AudioOut>,
    ) -> Result<AudioOut, String> {
        self.play_on_as(feed, out, true)
    }

    /// M6.1635: [`Self::play_after`] when `after`, else [`Self::play_on`].
    pub(crate) fn play_on_as(
        mut self,
        feed: AudioFeed,
        out: Option<AudioOut>,
        after: bool,
    ) -> Result<AudioOut, String> {
        if let Some(out) = out.filter(|out| out.is_on(&self)) {
            if after {
                out.outlet.play_after(feed);
            } else {
                out.outlet.play(feed);
            }
            return Ok(out);
        }
        // (The other one is closed by now: one sound at a time.)
        let opened = self.opened();
        let lost = Arc::new(AtomicBool::new(false));
        let outlet = AudioOutlet::new(feed);
        let chosen = self.config.buffer_size;
        let stream = chosen_or_own(chosen != BufferSize::Default, |with_chosen| {
            self.config.buffer_size = if with_chosen {
                chosen
            } else {
                BufferSize::Default
            };
            self.started(&outlet, &lost)
        })?;
        Ok(AudioOut {
            _stream: stream,
            outlet,
            opened,
            lost,
        })
    }

    /// The device, when it can be told from others, and how it is opened.
    fn opened(&self) -> (Option<cpal::DeviceId>, StreamConfig) {
        let id = match &self.device {
            Device::System(device) => device.id().ok(),
            #[cfg(test)]
            Device::Written(_) => written::id(self.config.sample_rate),
        };
        (id, self.config)
    }

    /// The stream of `outlet`, started. M6.1484: with the buffer chosen, the picture waits for the sound.
    fn started(&self, outlet: &AudioOutlet, lost: &Arc<AtomicBool>) -> Result<Stream, String> {
        outlet.picture_waits(self.config.buffer_size != BufferSize::Default);
        // (There are two in the tests.)
        #[allow(clippy::infallible_destructuring_match)]
        let device = match &self.device {
            Device::System(device) => device,
            #[cfg(test)]
            Device::Written(written) => {
                return written
                    .play((outlet, lost), &self.config)
                    .map(Stream::Written);
            }
        };
        let stream = self.stream(device, (outlet.clone(), Arc::clone(lost)))?;
        stream.play().map_err(|error| error.to_string())?;
        Ok(Stream::System(stream))
    }

    fn stream(
        &self,
        device: &cpal::Device,
        feed: (AudioOutlet, Arc<AtomicBool>),
    ) -> Result<cpal::Stream, String> {
        match self.format {
            SampleFormat::F32 => self.build::<f32>(device, feed),
            SampleFormat::F64 => self.build::<f64>(device, feed),
            SampleFormat::I16 => self.build::<i16>(device, feed),
            SampleFormat::I32 => self.build::<i32>(device, feed),
            SampleFormat::U16 => self.build::<u16>(device, feed),
            SampleFormat::U8 => self.build::<u8>(device, feed),
            SampleFormat::I8 => self.build::<i8>(device, feed),
            other => Err(tlf!(
                "the sound output device takes samples of a kind DiscCraft does not make ({format})",
                format = other
            )),
        }
    }

    fn build<T>(
        &self,
        device: &cpal::Device,
        (feed, lost): (AudioOutlet, Arc<AtomicBool>),
    ) -> Result<cpal::Stream, String>
    where
        T: SizedSample + FromSample<f32>,
    {
        let channels = usize::from(self.config.channels);
        // コールバックの中で毎回確保しないよう、f32 の作業領域を使い回す。
        let mut scratch: Vec<f32> = Vec::new();
        // M6.1481: the output's own clock starts at its first callback.
        let mut began: Option<cpal::StreamInstant> = None;
        device
            .build_output_stream(
                self.config,
                move |data: &mut [T], info: &cpal::OutputCallbackInfo| {
                    // M6.1481: when what is handed over now is heard: how long after this (none before the stream runs),
                    // and when on the output's clock.
                    let stamp = info.timestamp();
                    let began = *began.get_or_insert(stamp.callback);
                    let heard = OutputTime {
                        latency: stamp.playback.duration_since(stamp.callback),
                        at: stamp.playback.duration_since(began),
                    };
                    if scratch.len() != data.len() {
                        scratch.resize(data.len(), 0.0);
                    }
                    feed.fill_heard(&mut scratch, channels, Some(heard));
                    for (out, value) in data.iter_mut().zip(&scratch) {
                        *out = T::from_sample(value.clamp(-1.0, 1.0));
                    }
                },
                // 途切れ（アンダーラン）やデバイスの切り替えは、再生を止めずに続ける。
                // M6.1515: one that is over for good is opened again for the next clip.
                move |error| {
                    if is_lost(error.kind()) {
                        lost.store(true, Ordering::Relaxed);
                    }
                },
                None,
            )
            .map_err(|error| error.to_string())
    }
}

/// Whether an output that says this plays no more (M6.1515).
fn is_lost(error: cpal::ErrorKind) -> bool {
    // (A device that another took the place of plays on there: `DeviceChanged`.)
    matches!(
        error,
        cpal::ErrorKind::DeviceNotAvailable
            | cpal::ErrorKind::HostUnavailable
            | cpal::ErrorKind::StreamInvalidated
            | cpal::ErrorKind::BackendError
            | cpal::ErrorKind::Other
    )
}

/// Starts the output with the buffer chosen (`chosen`, given `true`) and, when the device does not take it, with its own
/// (given `false`): M6.1315 when it does not open, M6.1484 also when it does not start.
fn chosen_or_own<T>(
    chosen: bool,
    mut start: impl FnMut(bool) -> Result<T, String>,
) -> Result<T, String> {
    if chosen && let Ok(started) = start(true) {
        return Ok(started);
    }
    start(false)
}

/// An output for the tests (M6.1515): it takes what a device of 48 kHz takes, a buffer every 10 ms, says when it plays it, and
/// writes down where it was silent.
#[cfg(test)]
pub(crate) mod written {
    #![allow(clippy::unwrap_used)]

    use super::{AudioDevice, Device};
    use cpal::{BufferSize, SampleFormat, StreamConfig};
    use disccraft_engine::{AudioOutlet, OutputTime};
    use std::cell::RefCell;
    use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    const RATE: u32 = 48_000;

    /// What the outputs opened of it played, one after the other.
    #[derive(Clone, Default)]
    pub(crate) struct Written {
        pub(crate) played: Arc<Mutex<Played>>,
        /// The buffer chosen, in frames (0: the device's own, of 480).
        pub(crate) buffer: u32,
        /// What goes wrong with it, from then on (M6.1521).
        pub(crate) state: Arc<State>,
    }

    /// An output that is taken away or replaced while something plays (M6.1521).
    #[derive(Default)]
    pub(crate) struct State {
        /// Its rate (0: 48 kHz): another one is another device.
        pub(crate) rate: AtomicU32,
        /// There is none.
        pub(crate) gone: AtomicBool,
        /// It is there and does not open.
        pub(crate) shut: AtomicBool,
        /// The outputs open now say that they are lost, and take no more.
        pub(crate) lost: AtomicU32,
        /// M6.1628: once they played so many frames (`Played::samples`), the outputs take nothing more until it is 0 again: a
        /// device whose next buffers come late (0: none). Once only for each `Played` ([`Played::held`]).
        pub(crate) held_from: AtomicUsize,
        /// M6.1645: and no longer than so many milliseconds on the output's own clock (0: until `held_from` is 0). A device is
        /// late by its own time: the test's thread that lets it go may be held up itself on a busy computer, and an output held
        /// for longer than the sound may lag its clock has its late frames skipped (as the test did, for good: 75 to 275 ms).
        pub(crate) held_most: AtomicU64,
    }

    /// M6.1645: the time the outputs held back what they took ([`State::held_from`]), on their own thread.
    #[derive(Clone, Copy, Debug, Default)]
    pub(crate) struct Held {
        /// What they had played when they began, and when.
        pub(crate) at: usize,
        pub(crate) since: Option<Instant>,
        /// When they took again (let go by the test, or by [`State::held_most`]), or were closed ([`Self::closed`]).
        pub(crate) until: Option<Instant>,
        /// The output was closed while it held back what it was to play.
        pub(crate) closed: bool,
    }

    impl Held {
        /// How long they held back, up to now while they still do.
        pub(crate) fn time(&self) -> Option<Duration> {
            let since = self.since?;
            Some(
                self.until
                    .unwrap_or_else(Instant::now)
                    .saturating_duration_since(since),
            )
        }

        /// Whether they hold back now.
        pub(crate) fn holds(&self) -> bool {
            self.since.is_some() && self.until.is_none()
        }

        /// Whether they took again after they held back (were not closed before).
        pub(crate) fn went_on(&self) -> bool {
            self.until.is_some() && !self.closed
        }

        /// Whether to take nothing more now, with `samples` played, held from `from` (0: not) for `most` ms (0: for as long).
        fn back(&mut self, samples: usize, from: usize, most: u64) -> bool {
            let now = Instant::now();
            let Some(since) = self.since else {
                if from > 0 && samples >= from {
                    self.at = samples;
                    self.since = Some(now);
                    return true;
                }
                return false;
            };
            if self.until.is_some() {
                return false;
            }
            let over =
                most > 0 && now.saturating_duration_since(since) >= Duration::from_millis(most);
            if from == 0 || over {
                self.until = Some(now);
                return false;
            }
            true
        }
    }

    impl State {
        fn rate(&self) -> u32 {
            match self.rate.load(Ordering::SeqCst) {
                0 => RATE,
                rate => rate,
            }
        }
    }

    /// (Every frame of an output, and the outputs one after the other with the time between them.)
    #[derive(Default)]
    pub(crate) struct Played {
        pub(crate) opened: usize,
        /// The outputs open now, and the rate of the last.
        pub(crate) open: usize,
        pub(crate) rate: u32,
        /// The left samples, from the first that was not silent.
        pub(crate) samples: Vec<f32>,
        /// M6.1595: where in `samples` each output's own begin (the time between it and the one before is silent before that).
        pub(crate) starts: Vec<usize>,
        /// It was not all in time ([`AudioOutlet::fell_behind`]): what is silent may be so because the computer is busy.
        pub(crate) behind: bool,
        /// M6.1645: what the outputs held back ([`State::held_from`]).
        pub(crate) held: Held,
        until: Option<Instant>,
    }

    impl Played {
        /// The silences between the first sound and the last, in frames.
        pub(crate) fn silences(&self) -> Vec<usize> {
            self.silences_after_sound()
                .into_iter()
                .map(|(_, silent)| silent)
                .collect()
        }

        /// M6.1681: [`Self::silences`], each with how much sound came before it, in frames: where it is in the sound.
        pub(crate) fn silences_after_sound(&self) -> Vec<(usize, usize)> {
            let (mut all, mut silent, mut sound) = (Vec::new(), 0, 0);
            for sample in &self.samples {
                if sample.abs() < 1e-5 {
                    silent += 1;
                } else {
                    // (A wave goes through zero.)
                    if silent > 4 {
                        all.push((sound, silent));
                    } else {
                        sound += silent;
                    }
                    sound += 1;
                    silent = 0;
                }
            }
            all
        }
    }

    thread_local! {
        static THIS: RefCell<Option<Written>> = const { RefCell::new(None) };
    }

    /// The outputs that this thread opens from now on are `written` (`None`: none is there, as in every other test).
    pub(crate) fn open_on(written: Option<&Written>) {
        THIS.with(|this| *this.borrow_mut() = written.cloned());
    }

    pub(super) fn device() -> Option<Result<AudioDevice, String>> {
        let written = THIS.with(|this| this.borrow().clone())?;
        if written.state.gone.load(Ordering::SeqCst) {
            return Some(Err("no output".to_owned()));
        }
        let sample_rate = written.state.rate();
        let buffer_size = match written.buffer {
            0 => BufferSize::Default,
            frames => BufferSize::Fixed(frames),
        };
        Some(Ok(AudioDevice {
            device: Device::Written(written),
            config: StreamConfig {
                channels: 2,
                sample_rate,
                buffer_size,
            },
            format: SampleFormat::F32,
        }))
    }

    pub(super) fn id(rate: u32) -> Option<cpal::DeviceId> {
        cpal::ALL_HOSTS
            .first()
            .map(|host| cpal::DeviceId::new(*host, format!("written {rate}")))
    }

    pub(crate) struct Playing {
        stop: Arc<AtomicBool>,
        thread: Option<std::thread::JoinHandle<()>>,
    }

    impl Drop for Playing {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            let _ = self.thread.take().unwrap().join();
        }
    }

    impl Written {
        pub(super) fn play(
            &self,
            (outlet, lost): (&AudioOutlet, &Arc<AtomicBool>),
            config: &StreamConfig,
        ) -> Result<Playing, String> {
            if self.state.shut.load(Ordering::SeqCst) {
                return Err("it does not open".to_owned());
            }
            let rate = config.sample_rate;
            let (state, lost) = (Arc::clone(&self.state), Arc::clone(lost));
            let losses = state.lost.load(Ordering::SeqCst);
            let frames = match config.buffer_size {
                BufferSize::Fixed(frames) => frames,
                BufferSize::Default => 480,
            };
            let stop = Arc::new(AtomicBool::new(false));
            let (stopped, outlet) = (Arc::clone(&stop), outlet.clone());
            let played = Arc::clone(&self.played);
            let thread = std::thread::spawn(move || {
                // (As the system's: not held up by the decoders.)
                disccraft_platform::raise_this_thread(true);
                let long = Duration::from_secs_f64(f64::from(frames) / f64::from(rate));
                let started = Instant::now();
                {
                    let mut played = played.lock().unwrap();
                    played.opened += 1;
                    played.open += 1;
                    played.rate = rate;
                    if let Some(until) = played.until {
                        let closed = started.saturating_duration_since(until).as_secs_f64();
                        let frames = (closed * f64::from(rate)) as usize;
                        played.samples.extend(std::iter::repeat_n(0.0, frames));
                    }
                    let start = played.samples.len();
                    played.starts.push(start);
                }
                let mut out = vec![0.0; frames as usize * 2];
                let mut at = Duration::ZERO;
                while !stopped.load(Ordering::Relaxed) {
                    if state.lost.load(Ordering::SeqCst) != losses {
                        lost.store(true, Ordering::Relaxed);
                        break;
                    }
                    let held = state.held_from.load(Ordering::SeqCst);
                    let most = state.held_most.load(Ordering::SeqCst);
                    let back = {
                        let mut played = played.lock().unwrap();
                        let samples = played.samples.len();
                        played.held.back(samples, held, most)
                    };
                    if back {
                        std::thread::sleep(Duration::from_millis(1));
                        continue;
                    }
                    // (It plays what it takes when the buffer before is played, and the one it is given is full.)
                    let heard = OutputTime {
                        latency: (started + at + long + long)
                            .saturating_duration_since(Instant::now()),
                        at,
                    };
                    outlet.fill_heard(&mut out, 2, Some(heard));
                    at += long;
                    {
                        let mut played = played.lock().unwrap();
                        let samples = out.iter().copied().step_by(2);
                        played.behind |= outlet.fell_behind();
                        let begun = !played.samples.is_empty();
                        played
                            .samples
                            .extend(samples.skip_while(|sample| !begun && *sample == 0.0));
                    }
                    let next = started + at;
                    std::thread::sleep(next.saturating_duration_since(Instant::now()));
                }
                let mut played = played.lock().unwrap();
                played.until = Some(Instant::now());
                played.open -= 1;
                if played.held.holds() {
                    played.held.closed = true;
                    played.held.until = Some(Instant::now());
                }
            });
            Ok(Playing {
                stop,
                thread: Some(thread),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{buffer_size, chosen_or_own};
    use cpal::{BufferSize, SupportedBufferSize};

    /// M6.1484: a device that does not take the buffer chosen (to open or to start: the same error) plays with its own;
    /// one that takes it is asked once; with none chosen, its own at once, and its error is told.
    #[test]
    fn a_buffer_the_device_does_not_take_gives_way_to_its_own() {
        for (chosen, takes, asked, started) in [
            (true, false, vec![true, false], Ok("own")),
            (true, true, vec![true], Ok("chosen")),
            (false, true, vec![false], Ok("own")),
        ] {
            let mut tried = Vec::new();
            let result = chosen_or_own(chosen, |with_chosen| {
                tried.push(with_chosen);
                match (with_chosen, takes) {
                    (true, false) => Err("not taken".to_owned()),
                    (true, true) => Ok("chosen"),
                    (false, _) => Ok("own"),
                }
            });
            assert_eq!(tried, asked);
            assert_eq!(result, started.map_err(|error: &str| error.to_owned()));
        }
        let mut tried = 0;
        let result: Result<(), String> = chosen_or_own(true, |_| {
            tried += 1;
            Err("no device".to_owned())
        });
        assert_eq!((tried, result), (2, Err("no device".to_owned())));
    }

    /// M6.1484: a device that says one size (the period of Windows' shared mode) is asked for the size chosen, as it is.
    /// (Before, every size was brought to the period, 480, and did nothing.) A range is kept to, and no size chosen is
    /// the device's own.
    #[test]
    fn the_buffer_chosen_is_asked_for() {
        let period = SupportedBufferSize::Range { min: 480, max: 480 };
        for samples in [64, 480, 2048, 8192] {
            assert_eq!(
                buffer_size(Some(samples), &period),
                BufferSize::Fixed(samples)
            );
        }
        let range = SupportedBufferSize::Range {
            min: 256,
            max: 4096,
        };
        assert_eq!(buffer_size(Some(64), &range), BufferSize::Fixed(256));
        assert_eq!(buffer_size(Some(2048), &range), BufferSize::Fixed(2048));
        assert_eq!(buffer_size(Some(8192), &range), BufferSize::Fixed(4096));
        assert_eq!(
            buffer_size(Some(2048), &SupportedBufferSize::Unknown),
            BufferSize::Fixed(2048)
        );
        assert_eq!(buffer_size(None, &period), BufferSize::Default);
    }
}
