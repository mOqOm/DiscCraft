//! 再生の音（ROADMAP M6.175）。OS の既定の出力デバイス（cpal: Windows は WASAPI、macOS は Core Audio、Linux は
//! ALSA）に、engine の [`AudioFeed`] から音を渡す。デバイスがない・開けないときは、音なしで映像だけを再生する。
//!
//! M6.1786: the tests never open the system's output, nor do they play the system's sound at the end of a job
//! ([`crate::build_done`]): a test that chose no output of its own (`written::open_on`) plays on one that keeps the time
//! of a device and is heard by nobody ([`Device::Silent`]), as the app does with `DISCCRAFT_NO_SOUND=1` and while the
//! manual's pictures are taken ([`heard_by_nobody`]). Before, the tests that played with no window of their own (whose
//! sandbox has none, [`crate::sandbox`]) played on the system's default output, in `cargo xtask ci` too.

#[cfg(not(test))]
use crate::i18n::{tl, tlf};
#[cfg(not(test))]
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, SampleFormat, StreamConfig, SupportedBufferSize};
#[cfg(not(test))]
use cpal::{FromSample, SizedSample};
#[cfg(not(test))]
use disccraft_engine::OutputTime;
use disccraft_engine::{AudioFeed, AudioOutlet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// 開いた出力デバイス（まだ鳴らしていない）。
pub(crate) struct AudioDevice {
    device: Device,
    config: StreamConfig,
    #[cfg_attr(
        test,
        expect(
            dead_code,
            reason = "M6.1786: the system's outputs alone take it, and the tests open none"
        )
    )]
    format: SampleFormat,
}

enum Device {
    /// The system's (M6.1786: never in the tests).
    #[cfg(not(test))]
    System(cpal::Device),
    /// M6.1786: one that keeps the time of a device and is heard by nobody ([`silent`]).
    Silent,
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
    #[cfg(not(test))]
    System(cpal::Stream),
    Silent(silent::Playing),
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
#[cfg(not(test))]
fn name_of(device: &cpal::Device) -> Option<String> {
    device
        .description()
        .ok()
        .map(|description| description.name().to_owned())
}

/// The names of the output devices the system has now, in its order.
#[cfg(not(test))]
pub(crate) fn device_names() -> Vec<String> {
    cpal::default_host()
        .output_devices()
        .map(|devices| devices.filter_map(|device| name_of(&device)).collect())
        .unwrap_or_default()
}

/// M6.1786: in the tests, the names of two devices of no system's (the tests do not ask the system for its own, and do
/// not see how many it has or what they are called).
#[cfg(test)]
pub(crate) fn device_names() -> Vec<String> {
    written::DEVICE_NAMES.map(str::to_owned).to_vec()
}

/// M6.1786: whether the sound is heard by nobody: while the manual's pictures are taken (`DISCCRAFT_CAPTURE`) and with
/// `DISCCRAFT_NO_SOUND=1` (a check a program drives through the control channel, for one), playback plays on
/// [`Device::Silent`] and a job that ends plays no sound of the system's.
#[cfg(not(test))]
pub(crate) fn heard_by_nobody() -> bool {
    nobody_hears(
        std::env::var_os("DISCCRAFT_CAPTURE").is_some(),
        std::env::var_os("DISCCRAFT_NO_SOUND").as_deref(),
    )
}

/// [`heard_by_nobody`] with the manual's pictures being taken (`capture`) and the value of `DISCCRAFT_NO_SOUND`.
fn nobody_hears(capture: bool, no_sound: Option<&std::ffi::OsStr>) -> bool {
    capture || no_sound.is_some_and(|value| value == "1")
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
        Self::open_system()
    }

    /// M6.1786: in the tests, never the system's output: [`Self::silent`].
    #[cfg(test)]
    fn open_system() -> Result<Self, String> {
        Ok(Self::silent())
    }

    /// The device chosen in Preferences, else the system's default. M6.1786: none where the sound is heard by nobody
    /// ([`heard_by_nobody`]): [`Self::silent`].
    #[cfg(not(test))]
    fn open_system() -> Result<Self, String> {
        if heard_by_nobody() {
            return Ok(Self::silent());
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

    /// M6.1786: [`Device::Silent`], as the system's shared output opens: 48 kHz in stereo, with the buffer chosen
    /// (M6.1315) or its own of 10 ms.
    fn silent() -> Self {
        let samples = *BUFFER
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Self {
            device: Device::Silent,
            config: StreamConfig {
                channels: 2,
                sample_rate: silent::RATE,
                buffer_size: buffer_size(samples, &SupportedBufferSize::Unknown),
            },
            format: SampleFormat::F32,
        }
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
            #[cfg(not(test))]
            Device::System(device) => device.id().ok(),
            Device::Silent => own_id(format!("silent {}", self.config.sample_rate)),
            #[cfg(test)]
            Device::Written(_) => written::id(self.config.sample_rate),
        };
        (id, self.config)
    }

    /// The stream of `outlet`, started. M6.1484: with the buffer chosen, the picture waits for the sound.
    fn started(&self, outlet: &AudioOutlet, lost: &Arc<AtomicBool>) -> Result<Stream, String> {
        outlet.picture_waits(self.config.buffer_size != BufferSize::Default);
        match &self.device {
            #[cfg(not(test))]
            Device::System(device) => {
                let stream = self.stream(device, (outlet.clone(), Arc::clone(lost)))?;
                stream.play().map_err(|error| error.to_string())?;
                Ok(Stream::System(stream))
            }
            Device::Silent => silent::play(outlet, &self.config).map(Stream::Silent),
            #[cfg(test)]
            Device::Written(written) => written
                .play((outlet, lost), &self.config)
                .map(Stream::Written),
        }
    }

    #[cfg(not(test))]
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

    #[cfg(not(test))]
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
#[cfg(not(test))]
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

/// An id of one of DiscCraft's own outputs (named `name`), as the system's devices have theirs (M6.1515: whether to open
/// another).
fn own_id(name: String) -> Option<cpal::DeviceId> {
    cpal::ALL_HOSTS
        .first()
        .map(|host| cpal::DeviceId::new(*host, name))
}

/// M6.1786: an output that takes what a device takes, a buffer at a time at its pace, says when that is heard, and lets
/// nobody hear it.
mod silent {
    use cpal::{BufferSize, StreamConfig};
    use disccraft_engine::{AudioOutlet, OutputTime};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    /// Its rate, as the system's shared output has it most often.
    pub(super) const RATE: u32 = 48_000;
    /// Its own buffer, in frames: 10 ms at 48 kHz, as the system's shared output on Windows.
    const OWN_BUFFER: u32 = 480;

    /// It plays until it is dropped.
    pub(super) struct Playing {
        stop: Arc<AtomicBool>,
        thread: Option<std::thread::JoinHandle<()>>,
    }

    impl Drop for Playing {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }

    /// Plays what `outlet` gives as `config` says, on a thread of its own, until it is dropped.
    pub(super) fn play(outlet: &AudioOutlet, config: &StreamConfig) -> Result<Playing, String> {
        let outlet = outlet.clone();
        run(config, move |out, channels, heard| {
            outlet.fill_heard(out, channels, Some(heard));
        })
    }

    /// Hands `fill` a buffer of `config` at a time, at its pace, with when it is heard, until it is dropped.
    pub(super) fn run(
        config: &StreamConfig,
        mut fill: impl FnMut(&mut [f32], usize, OutputTime) + Send + 'static,
    ) -> Result<Playing, String> {
        // (A buffer of at most what Audio Hardware Settings offers, of one frame at least.)
        let frames = match config.buffer_size {
            BufferSize::Fixed(frames) => {
                frames.clamp(1, *crate::workspace::AUDIO_BUFFER_SAMPLES.end())
            }
            BufferSize::Default => OWN_BUFFER,
        };
        let (rate, channels) = (
            config.sample_rate.max(1),
            usize::from(config.channels.max(1)),
        );
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let thread = std::thread::Builder::new()
            .name("silent sound output".to_owned())
            .spawn(move || {
                // (As the system's: not held up by the decoders.)
                disccraft_platform::raise_this_thread(true);
                let long =
                    Duration::from_nanos(u64::from(frames) * 1_000_000_000 / u64::from(rate));
                let mut out = vec![0.0; frames as usize * channels];
                let (started, mut at) = (Instant::now(), Duration::ZERO);
                while !stopped.load(Ordering::Relaxed) {
                    // (It plays what it takes when the buffer before is played, and the one it is given is full, as
                    // the tests' written output: M6.1515.)
                    let heard = OutputTime {
                        latency: (started + at + long + long)
                            .saturating_duration_since(Instant::now()),
                        at,
                    };
                    fill(&mut out, channels, heard);
                    at += long;
                    std::thread::sleep((started + at).saturating_duration_since(Instant::now()));
                }
            })
            .map_err(|error| error.to_string())?;
        Ok(Playing {
            stop,
            thread: Some(thread),
        })
    }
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

    /// The outputs that this thread opens from now on are `written` (`None`: as in every other test, none is there in a
    /// window's sandbox, and [`super::Device::Silent`] out of one: M6.1786).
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
        super::own_id(format!("written {rate}"))
    }

    /// M6.1786: what [`super::device_names`] says in the tests.
    pub(crate) const DEVICE_NAMES: [&str; 2] = ["Speakers (a test's)", "Headphones (a test's)"];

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
    use super::{AudioDevice, Device, buffer_size, chosen_or_own, nobody_hears, own_id, silent};
    use cpal::{BufferSize, StreamConfig, SupportedBufferSize};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    /// M6.1786: a test that chose no output of its own plays on one that keeps the time of a device and is heard by
    /// nobody, as the system's shared output opens (48 kHz in stereo): never on the system's. (Before, the tests with no
    /// window of their own played on the system's default output, in `cargo xtask ci` too.)
    #[test]
    fn a_test_opens_no_output_of_the_systems() {
        super::written::open_on(None);
        let device = AudioDevice::open_system().unwrap();
        let silent = own_id(format!("silent {}", silent::RATE));
        assert_eq!(device.opened().0, silent, "the system's output");
        assert!(matches!(device.device, Device::Silent));
        assert_eq!((device.rate(), device.config.channels), (48_000, 2));
        assert_eq!(super::device_names(), super::written::DEVICE_NAMES);
    }

    /// M6.1786: the silent output takes a buffer at a time (the device's own of 10 ms, or the one chosen) at the pace of a
    /// device, never ahead of it, each heard after the one before, until it is dropped.
    #[test]
    fn the_silent_output_keeps_the_time_of_a_device() {
        for (buffer, frames) in [
            (BufferSize::Default, 480_u32),
            (BufferSize::Fixed(2_400), 2_400),
        ] {
            let config = StreamConfig {
                channels: 2,
                sample_rate: 48_000,
                buffer_size: buffer,
            };
            let shared = Arc::new(Mutex::new(Vec::new()));
            let started = Instant::now();
            let playing = silent::run(&config, {
                let shared = Arc::clone(&shared);
                move |out, channels, heard| {
                    shared.lock().unwrap().push((out.len(), channels, heard))
                }
            })
            .unwrap();
            std::thread::sleep(Duration::from_millis(400));
            drop(playing);
            let (elapsed, taken) = (started.elapsed(), shared.lock().unwrap().clone());
            std::thread::sleep(Duration::from_millis(100));
            assert_eq!(
                shared.lock().unwrap().len(),
                taken.len(),
                "{frames}: taken once dropped"
            );
            let long = Duration::from_micros(u64::from(frames) * 1_000_000 / 48_000);
            let most = usize::try_from(elapsed.as_micros() / long.as_micros()).unwrap() + 1;
            assert!(
                (3..=most).contains(&taken.len()),
                "{frames}: {} of {most}",
                taken.len()
            );
            for (index, (samples, channels, heard)) in taken.iter().enumerate() {
                assert_eq!((*samples, *channels), (frames as usize * 2, 2));
                assert_eq!(
                    heard.at,
                    long * u32::try_from(index).unwrap(),
                    "{frames}: {index}"
                );
                assert!(
                    heard.latency <= long * 2,
                    "{frames}: {index}: {:?}",
                    heard.latency
                );
            }
        }
    }

    /// M6.1786: no other code of the window names cpal (an output of the system's is opened in this file alone, and not
    /// in the tests), and the system's sound at the end of a job is played in one place (not in the tests either).
    #[test]
    fn no_other_code_of_the_window_plays_on_the_system() {
        fn files(folder: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    files(&path, found);
                } else if path.extension().is_some_and(|extension| extension == "rs") {
                    found.push(path);
                }
            }
        }
        let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut found = Vec::new();
        files(&source, &mut found);
        assert!(found.len() > 100, "{}", source.display());
        let naming = |word: &str| -> Vec<String> {
            let mut naming: Vec<String> = found
                .iter()
                .filter(|path| std::fs::read_to_string(path).unwrap().contains(word))
                .map(|path| path.strip_prefix(&source).unwrap().display().to_string())
                .collect();
            naming.sort();
            naming
        };
        assert_eq!(
            (naming("cpal"), naming(&["alert", "::job_ended"].concat())),
            (
                vec!["audio_out.rs".to_owned()],
                vec!["build_done.rs".to_owned()]
            )
        );
    }

    /// M6.1786: the sound is heard by nobody while the manual's pictures are taken, and with `DISCCRAFT_NO_SOUND=1`.
    #[test]
    fn nobody_hears_the_manuals_pictures_or_a_check_that_says_so() {
        let said = [None, Some("1"), Some("0"), Some(""), Some("yes")];
        let heard: Vec<(bool, bool)> = said
            .iter()
            .map(|value| {
                let value = value.map(std::ffi::OsStr::new);
                (nobody_hears(false, value), nobody_hears(true, value))
            })
            .collect();
        assert_eq!(
            heard,
            [
                (false, true),
                (true, true),
                (false, true),
                (false, true),
                (false, true)
            ]
        );
    }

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
