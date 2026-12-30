//! M6.1355: the graphics device the window is drawn with is lost, and the window goes on.
//!
//! A graphics card forgets everything when its driver is updated or starts again (a driver that did not answer for two
//! seconds), sometimes after the computer slept or a remote desktop was opened, and wgpu gives a device up for good after a
//! single allocation or submission the driver refused. From then on nothing can be drawn with it: egui-wgpu skips every
//! frame ("Dropped frame with error: Validation"), and eframe has no way to give the window another device. So the
//! window stood still for ever with the user's unsaved work behind it.
//!
//! DiscCraft ends that run of eframe and starts another (`apps/disccraft/src/window.rs`): a new window where the old one
//! was, on a new device, with the same `egui::Context` and the same [`DiscCraftApp`]. The project, its undo steps, the
//! dialogs open and the jobs that run are untouched; what the new renderer lacks is the pixels of the textures, which
//! egui gives a renderer only once. [`KeptPictures`] keeps them and gives them again.
//!
//! * [`Graphics`]: whether what one run of eframe draws with still can (the device's lost callback, wgpu's errors, frames
//!   the surface did not give), and whether another could be made ([`Graphics::try_out`]).
//! * [`Renewals`]: when to try again, on the graphics card or on the processor (the system's software renderer), and
//!   when to stop trying.
//! * [`WindowPlace`]: where the window was.
//! * [`DiscCraftApp`]'s part: the copy of unsaved work as soon as the device is lost, what the status bar says after,
//!   and the jobs while there is no window.

use crate::app::DiscCraftApp;
use crate::i18n::{tl, tlf};
use eframe::egui_wgpu::{
    NativeAdapterSelectorMethod, RenderState, RendererOptions, WgpuConfiguration, WgpuSetup,
    WgpuSetupCreateNew, WgpuSetupExisting,
};
use eframe::wgpu;
use egui::epaint::{ColorImage, ImageData, ImageDelta};
use egui::{Context, FullOutput, TextureId, TextureOptions};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

/// Frames in a row the window's surface did not give, after which the window is taken for lost although the device
/// never said so.
const FRAMES_NOT_GIVEN: u32 = 10;

/// Lines in the log about errors of one device (an error a frame would fill it).
const ERRORS_TOLD: u32 = 20;

// ---------------------------------------------------------------------------------------------------------------
// The device
// ---------------------------------------------------------------------------------------------------------------

/// What draws a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawnBy {
    /// The graphics card, as egui-wgpu chooses it.
    Usual,
    /// The processor, by the system's own renderer.
    Software,
    /// Nothing: a window that cannot be made, for trying what follows it.
    Nothing,
}

/// What one run of eframe draws its windows with, and whether it still can.
#[derive(Clone, Default)]
pub struct Graphics(Arc<State>);

#[derive(Default)]
struct State {
    /// Nothing can be drawn any more.
    lost: AtomicBool,
    /// The surface did not give a frame since [`Graphics::drawn`] asked last.
    not_given: AtomicBool,
    /// How many passes in a row it did not.
    in_a_row: AtomicU32,
    errors: AtomicU32,
    device: OnceLock<wgpu::Device>,
    /// When the window was made ([`Graphics::watch`]).
    made: OnceLock<Instant>,
}

/// M6.1554: when DiscCraft started, for the log of a lost device ([`started`]).
static STARTED: OnceLock<Instant> = OnceLock::new();

/// When DiscCraft started: noted the first time this is called, at the start of `main`.
pub fn started() -> Instant {
    *STARTED.get_or_init(Instant::now)
}

/// M6.1554: what the window's device had taken (its allocator's report), for the log of a lost device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Taken {
    /// The allocations that live.
    pub allocations: usize,
    /// The bytes they use.
    pub used: u64,
    /// The bytes of the memory blocks reserved for them.
    pub reserved: u64,
}

impl Graphics {
    /// What eframe makes the window's device with.
    pub fn configuration(&self, drawn_by: DrawnBy) -> WgpuConfiguration {
        let usual = WgpuConfiguration::default();
        let answer = Arc::clone(&usual.on_surface_status);
        let state = Arc::clone(&self.0);
        let mut configuration = WgpuConfiguration {
            on_surface_status: Arc::new(move |status| {
                use wgpu::CurrentSurfaceTexture::{Lost, Outdated, Validation};
                if matches!(status, Validation | Lost | Outdated) {
                    state.not_given.store(true, Ordering::Release);
                }
                answer(status)
            }),
            ..usual
        };
        let selector: Option<NativeAdapterSelectorMethod> = match drawn_by {
            DrawnBy::Usual => None,
            DrawnBy::Software => Some(Arc::new(software_adapter)),
            DrawnBy::Nothing => Some(Arc::new(|_, _| Err("no window, for a trial".to_owned()))),
        };
        let mut setup = WgpuSetupCreateNew {
            native_adapter_selector: selector,
            ..WgpuSetupCreateNew::without_display_handle()
        };
        // M6.1683: on Windows without OpenGL, whose thread could stop DiscCraft for good as it ended, but for a window drawn
        // with the card where there is none other than OpenGL's (and then none has Vulkan).
        let usual = setup.instance_descriptor.backends;
        setup.instance_descriptor.backends = match drawn_by {
            DrawnBy::Usual => disccraft_platform::gpu_convert::window_backends(usual),
            DrawnBy::Software | DrawnBy::Nothing => {
                disccraft_platform::gpu_convert::processor_window_backends(usual)
            }
        };
        configuration.wgpu_setup = WgpuSetup::CreateNew(setup);
        configuration
    }

    /// Tries out what a new window would be drawn with, before the window is made. M6.1637: after the device of the trial
    /// before is let go ([`Self::tried_gone`]), waiting for that; the device of this one is kept for some seconds too.
    ///
    /// # Errors
    ///
    /// When wgpu panics, which it does where the card has no memory for a new device (a buffer made with its bytes in it, a
    /// device it could make only half of). In the window's own run that would be DiscCraft's end: winit cannot go on after a
    /// panic. A device that cannot be made is no error here: the window's run says so itself, and it alone knows its display.
    pub fn try_out(drawn_by: DrawnBy) -> Result<(), String> {
        try_device(Self::default().configuration(drawn_by))
    }

    /// M6.1637: whether the device [`Self::try_out`] made last is let go, letting it go once it is old enough
    /// ([`TRIED_KEPT`]). No window is to be made while it is not: one device of DiscCraft's on the card at a time, and the
    /// driver's threads that came with the one tried have run.
    pub fn tried_gone() -> bool {
        tried_left(Instant::now()).is_none()
    }

    /// Told, from now on, when the device `cc`'s window is drawn with is lost or runs out of memory (wgpu's own answer to
    /// an error nobody asked about ends the program).
    pub fn watch(&self, cc: &eframe::CreationContext<'_>) {
        let Some(render) = cc.wgpu_render_state.as_ref() else {
            return;
        };
        let adapter = render.adapter.get_info();
        crate::help::log(&format!(
            "The window is drawn with {} ({:?}, {:?}; {} {})",
            adapter.name, adapter.backend, adapter.device_type, adapter.driver, adapter.driver_info
        ));
        let (state, ctx) = (Arc::clone(&self.0), cc.egui_ctx.clone());
        render.set_device_lost_callback(move |reason, message| {
            log::error!("The graphics device was lost ({reason:?}): {message}");
            state.lost.store(true, Ordering::Release);
            // (The next pass is where the window is given up.)
            ctx.request_repaint();
        });
        let (state, ctx) = (Arc::clone(&self.0), cc.egui_ctx.clone());
        render
            .device
            .on_uncaptured_error(Arc::new(move |error: wgpu::Error| {
                if state.errors.fetch_add(1, Ordering::Relaxed) < ERRORS_TOLD {
                    log::error!("The graphics device said: {error}");
                }
                if ends_the_drawing(&error) {
                    state.lost.store(true, Ordering::Release);
                    ctx.request_repaint();
                }
            }));
        if render.is_device_lost() {
            self.0.lost.store(true, Ordering::Release);
        }
        let _ = self.0.device.set(render.device.clone());
        let _ = self.0.made.set(Instant::now());
    }

    /// M6.1554: what the window's device has taken now; `None` without a device, or where its backend does not say (GL). A
    /// lost device still says: the report is its allocator's own count.
    pub fn taken(&self) -> Option<Taken> {
        let report = self.0.device.get()?.generate_allocator_report()?;
        Some(Taken {
            allocations: report.allocations.len(),
            used: report.total_allocated_bytes,
            reserved: report.total_reserved_bytes,
        })
    }

    /// How long ago the window was made; `None` before it was.
    pub fn age(&self) -> Option<Duration> {
        self.0.made.get().map(Instant::elapsed)
    }

    /// Whether nothing can be drawn with it any more.
    pub fn is_lost(&self) -> bool {
        self.0.lost.load(Ordering::Acquire)
    }

    /// Once a pass of the window: whether the frames before came to it. A surface that gives no frame [`FRAMES_NOT_GIVEN`]
    /// passes in a row is lost; one that gave none is asked again soon.
    pub fn drawn(&self, ctx: &Context) {
        if !self.0.not_given.swap(false, Ordering::AcqRel) {
            self.0.in_a_row.store(0, Ordering::Relaxed);
            return;
        }
        if self.0.in_a_row.fetch_add(1, Ordering::Relaxed) + 1 >= FRAMES_NOT_GIVEN
            && !self.0.lost.swap(true, Ordering::AcqRel)
        {
            log::error!("The window's surface gives no frame: a new window is made");
        }
        ctx.request_repaint_after(Duration::from_millis(100));
    }

    /// The device is lost, as after a driver that started again: for trying what DiscCraft does then.
    pub fn lose(&self) {
        match self.0.device.get() {
            Some(device) => {
                device.destroy();
                // (Its callback is called by a poll.)
                let _ = device.poll(wgpu::PollType::Poll);
            }
            None => self.0.lost.store(true, Ordering::Release),
        }
    }
}

/// M6.1637: how long the device [`Graphics::try_out`] made is kept after the trial before it is let go, and before another
/// device (the window's that follows the trial, or another trial's) is made. NVIDIA's Vulkan driver starts threads of its own
/// with each device, below the program's priority. Let go at once, as it was, the device could be gone before one of them
/// got to run, and that thread then called through what the driver had freed: DiscCraft ended (0xC0000005 in that thread, at
/// an address that is no code). The trials are made on the window's thread, which comes first while a build fills the
/// processor, and the driver's threads then come last. Nothing tells when they have run: the driver says nothing of them,
/// and DiscCraft cannot look at threads it did not start. So the device is kept for a time: under loads (sixteen test
/// processes beside a load, or a build's own in one) they waited at most 2.8 seconds to first run, and Windows runs a
/// thread that has waited about 4 seconds anyway; twice that.
const TRIED_KEPT: Duration = Duration::from_secs(8);

/// The device of the last trial (with when it was made), until [`TRIED_KEPT`] after: one at a time, so that no more than
/// one device is kept on the card (each takes some 200 MB of its memory), and none is made beside it. Whatever is kept when
/// DiscCraft ends goes with it, without being waited for.
static TRIED: Mutex<Option<(Instant, Tried)>> = Mutex::new(None);

/// One trial at a time (on the window's thread there is no other; the tests have several).
static TRYING: Mutex<()> = Mutex::new(());

/// What a trial made, kept after it (the renderer goes at once: the driver's threads come with the device).
#[derive(Default)]
struct Tried {
    device: Option<(wgpu::Adapter, wgpu::Device, wgpu::Queue)>,
    instance: Option<wgpu::Instance>,
}

/// [`Graphics::try_out`] with `configuration`.
fn try_device(configuration: WgpuConfiguration) -> Result<(), String> {
    let _one = TRYING.lock().unwrap_or_else(PoisonError::into_inner);
    tried_in_turn(&configuration, |_| wgpu::TextureFormat::Bgra8Unorm)
}

/// [`try_device`] when its turn has come: after the device of the last trial is let go (waiting for that), the trial,
/// whose device is kept in [`TRIED`].
fn tried_in_turn(configuration: &WgpuConfiguration, target: Target) -> Result<(), String> {
    while let Some(wait) = tried_left(Instant::now()) {
        std::thread::sleep(wait);
    }
    let (made, tried) = trial(configuration, target);
    if tried.device.is_some() {
        *TRIED.lock().unwrap_or_else(PoisonError::into_inner) = Some((Instant::now(), tried));
    }
    made
}

/// Lets the device of the last trial go if it was made [`TRIED_KEPT`] before `now`; how long it is kept still.
fn tried_left(now: Instant) -> Option<Duration> {
    let gone = {
        let mut tried = TRIED.lock().unwrap_or_else(PoisonError::into_inner);
        let left = tried
            .as_ref()
            .map(|(made, _)| (*made + TRIED_KEPT).saturating_duration_since(now));
        match left {
            Some(left) if !left.is_zero() => return Some(left),
            _ => tried.take(),
        }
    };
    // (Let go outside the lock; whatever wgpu does then is no end of DiscCraft.)
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || drop(gone)));
    None
}

/// The trial of [`try_device`] (the renderer's pictures in the format `target` chooses), and what it made, a device whose
/// renderer panicked included.
fn trial(configuration: &WgpuConfiguration, target: Target) -> (Result<(), String>, Tried) {
    let mut tried = Tried::default();
    let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        pollster::block_on(make(configuration, target, &mut tried))
    }));
    let made = match made {
        Ok(made) => {
            if let Err(error) = made {
                log::warn!("No graphics device to try: {error}");
            }
            Ok(())
        }
        Err(_) => Err("no graphics device can be made now".to_owned()),
    };
    (made, tried)
}

/// What egui-wgpu's `RenderState::create_without_surface` makes of `configuration`, the instance and the device put in
/// `tried` as soon as they are there. For a device of its own (`WgpuSetup::CreateNew`, as every window's) the adapter is
/// chosen as that function chooses it (egui-wgpu 0.37: the selector given, or the power preference), and the renderer is
/// made for the device.
async fn make(
    configuration: &WgpuConfiguration,
    target: Target,
    tried: &mut Tried,
) -> Result<(), String> {
    let instance = configuration.wgpu_setup.new_instance().await;
    tried.instance = Some(instance.clone());
    let made = if let WgpuSetup::CreateNew(setup) = &configuration.wgpu_setup {
        let adapters = instance
            .enumerate_adapters(setup.instance_descriptor.backends)
            .await;
        let adapter = match &setup.native_adapter_selector {
            Some(select) => select(&adapters, None)?,
            None => instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: setup.power_preference,
                    compatible_surface: None,
                    force_fallback_adapter: false,
                    apply_limit_buckets: false,
                })
                .await
                .map_err(|error| error.to_string())?,
        };
        let (device, queue) = adapter
            .request_device(&(setup.device_descriptor)(&adapter))
            .await
            .map_err(|error| error.to_string())?;
        tried.device = Some((adapter.clone(), device.clone(), queue.clone()));
        let existing = WgpuConfiguration {
            wgpu_setup: WgpuSetup::Existing(WgpuSetupExisting {
                instance: instance.clone(),
                adapter,
                device,
                queue,
            }),
            ..configuration.clone()
        };
        RenderState::create_without_surface(
            &existing,
            &instance,
            target,
            RendererOptions::default(),
        )
        .await
    } else {
        RenderState::create_without_surface(
            configuration,
            &instance,
            target,
            RendererOptions::default(),
        )
        .await
    };
    made.map(drop).map_err(|error| error.to_string())
}

/// The format of a renderer's pictures, chosen for an adapter (egui-wgpu's `create_without_surface`).
type Target = fn(&wgpu::AdapterInfo) -> wgpu::TextureFormat;

/// Whether the drawing cannot go on after `error`: what could not be made is missing for good (egui has given the picture it
/// was for), so all of it is made again. A call wgpu found wrong costs the frame it was in at most.
fn ends_the_drawing(error: &wgpu::Error) -> bool {
    matches!(
        error,
        wgpu::Error::OutOfMemory { .. } | wgpu::Error::Internal { .. }
    )
}

/// The system's renderer on the processor (Windows' WARP, Mesa's llvmpipe) of `adapters`.
fn software_adapter(
    adapters: &[wgpu::Adapter],
    surface: Option<&wgpu::Surface<'_>>,
) -> Result<wgpu::Adapter, String> {
    adapters
        .iter()
        .filter(|adapter| adapter.get_info().device_type == wgpu::DeviceType::Cpu)
        .find(|adapter| surface.is_none_or(|surface| adapter.is_surface_supported(surface)))
        .cloned()
        .ok_or_else(|| "the system has no renderer without a graphics card".to_owned())
}

// ---------------------------------------------------------------------------------------------------------------
// The pictures
// ---------------------------------------------------------------------------------------------------------------

/// The bytes of pictures kept at most ([`KeptPictures`]); DiscCraft's window seldom holds a tenth of it.
const KEPT_BYTES: usize = 256 * 1024 * 1024;

/// One picture the renderer has.
struct Kept {
    image: Arc<ColorImage>,
    options: TextureOptions,
}

impl Kept {
    fn bytes(&self) -> usize {
        self.image.pixels.len().saturating_mul(4)
    }
}

/// The pixels of every picture the window's renderer has (the fonts' and the icons' atlas, thumbnails, the menu on the
/// canvas…), as egui gave them to it, to give all of them to a new one. A picture is shared with egui's own message to the
/// renderer, not copied (but for the atlases, which are changed a piece at a time).
pub struct KeptPictures {
    kept: BTreeMap<TextureId, Kept>,
    bytes: usize,
    /// The most kept.
    most: usize,
    /// What is no longer kept, being too much: the largest pictures.
    let_go: BTreeSet<TextureId>,
    /// The next output gives them all.
    again: bool,
}

impl Default for KeptPictures {
    fn default() -> Self {
        Self::within(KEPT_BYTES)
    }
}

impl KeptPictures {
    /// Pictures of `most` bytes in all at most.
    fn within(most: usize) -> Self {
        Self {
            kept: BTreeMap::new(),
            bytes: 0,
            most,
            let_go: BTreeSet::new(),
            again: false,
        }
    }

    /// Keeps the pictures of `ctx`'s window from now on (called before its first pass; once for a context).
    pub fn keep(ctx: &Context) {
        if ctx.plugin_opt::<Self>().is_none() {
            ctx.add_plugin(Self::default());
        }
    }

    /// The window of `ctx` has a new renderer, which gets every picture with the next pass. Gives whether some are missing
    /// (they were too large to keep).
    pub fn give_again(ctx: &Context) -> bool {
        ctx.with_plugin(|pictures: &mut Self| {
            pictures.again = true;
            !pictures.let_go.is_empty()
        })
        .unwrap_or(false)
    }

    /// M6.1554: how many pictures of `ctx`'s window are kept, and their bytes.
    pub fn kept(ctx: &Context) -> Option<(usize, usize)> {
        ctx.with_plugin(|pictures: &mut Self| (pictures.kept.len(), pictures.bytes))
    }

    /// The picture `id` as egui now has it after `delta`.
    fn set(&mut self, id: TextureId, delta: &ImageDelta) {
        let ImageData::Color(image) = &delta.image;
        let Some([left, top]) = delta.pos else {
            let _ = self.let_go.remove(&id);
            self.forget(id);
            let kept = Kept {
                image: Arc::clone(image),
                options: delta.options,
            };
            self.bytes = self.bytes.saturating_add(kept.bytes());
            let _ = self.kept.insert(id, kept);
            return;
        };
        let Some(kept) = self.kept.get_mut(&id) else {
            return;
        };
        kept.options = delta.options;
        put(Arc::make_mut(&mut kept.image), image, (left, top));
    }

    fn forget(&mut self, id: TextureId) {
        if let Some(kept) = self.kept.remove(&id) {
            self.bytes = self.bytes.saturating_sub(kept.bytes());
        }
    }

    /// Lets the largest pictures go until the rest are within the most kept.
    fn within_bounds(&mut self) {
        while self.bytes > self.most {
            let Some(largest) = self
                .kept
                .iter()
                .max_by_key(|(_, kept)| kept.bytes())
                .map(|(id, _)| *id)
            else {
                return;
            };
            self.forget(largest);
            let _ = self.let_go.insert(largest);
        }
    }
}

impl egui::Plugin for KeptPictures {
    fn debug_name(&self) -> &'static str {
        "disccraft kept pictures"
    }

    fn output_hook(&mut self, ctx: &Context, output: &mut FullOutput) {
        let delta = &mut output.textures_delta;
        for (id, changes) in &delta.set {
            for change in changes {
                self.set(*id, change);
            }
        }
        self.within_bounds();
        if std::mem::take(&mut self.again) {
            // (A new renderer may take smaller pictures than the one before; egui-wgpu refuses a larger one by ending the
            // program.)
            let most = ctx.input(|input| input.max_texture_side);
            for (id, kept) in &self.kept {
                let [width, height] = kept.image.size;
                if width <= most && height <= most {
                    delta.push(*id, ImageDelta::full(Arc::clone(&kept.image), kept.options));
                } else {
                    let _ = delta.set.remove(id);
                }
            }
        }
        // Gone after this output is painted.
        for id in &delta.free {
            self.forget(*id);
            let _ = self.let_go.remove(id);
        }
    }
}

/// Puts `piece` into `whole` at `(left, top)`; what lies outside is left out.
fn put(whole: &mut ColorImage, piece: &ColorImage, (left, top): (usize, usize)) {
    let [width, height] = whole.size;
    let [piece_width, piece_height] = piece.size;
    let columns = piece_width.min(width.saturating_sub(left));
    let rows = piece_height.min(height.saturating_sub(top));
    if columns == 0 {
        return;
    }
    for row in 0..rows {
        let from = row * piece_width;
        let to = (top + row) * width + left;
        if let (Some(into), Some(pixels)) = (
            whole.pixels.get_mut(to..to + columns),
            piece.pixels.get(from..from + columns),
        ) {
            into.copy_from_slice(pixels);
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// When to try again
// ---------------------------------------------------------------------------------------------------------------

/// What comes after a window that was lost or could not be made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    /// A new window, after `wait`; drawn by the processor when `software`.
    Again {
        /// How long to wait first.
        wait: Duration,
        /// Without the graphics card.
        software: bool,
    },
    /// No window can be had.
    GiveUp,
}

/// The windows lost within this time tell a graphics card that does not work from one that started again.
const SOON: Duration = Duration::from_mins(1);

/// How often the graphics card may be lost within [`SOON`] before the processor draws instead.
const LOST_SOON: usize = 3;

/// The waits before the windows that could not be made are tried again: a driver being updated is away for some ten seconds.
const WAITS: [Duration; 5] = [
    Duration::from_millis(500),
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
    Duration::from_secs(8),
];

/// The windows lost and not made so far, and what to do next.
#[derive(Debug, Default)]
pub struct Renewals {
    /// When the windows of the last [`SOON`] were lost.
    lost: Vec<Instant>,
    /// Windows that could not be made since the last that could.
    failed: usize,
    /// The processor draws, for the rest of this run.
    software: bool,
}

impl Renewals {
    /// The window was lost at `now`.
    pub fn lost(&mut self, now: Instant) -> Next {
        self.failed = 0;
        self.lost
            .retain(|then| now.saturating_duration_since(*then) < SOON);
        self.lost.push(now);
        if self.lost.len() >= LOST_SOON {
            if self.software {
                return Next::GiveUp;
            }
            self.software = true;
            self.lost.clear();
        }
        self.again(Duration::ZERO)
    }

    /// A new window could not be made.
    pub fn failed(&mut self) -> Next {
        let wait = WAITS.get(self.failed).copied();
        self.failed += 1;
        match wait {
            Some(wait) => self.again(wait),
            None if self.software => Next::GiveUp,
            None => {
                self.software = true;
                // One more try, and one after it.
                self.failed = WAITS.len() - 1;
                self.again(Duration::ZERO)
            }
        }
    }

    fn again(&self, wait: Duration) -> Next {
        Next::Again {
            wait,
            software: self.software,
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Where the window was
// ---------------------------------------------------------------------------------------------------------------

/// Where the window is, in the screen's own pixels, for the one that takes its place.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WindowPlace {
    /// Its left and top, and the width and height inside it, when it was last neither maximized nor full screen.
    normal: Option<((i32, i32), (u32, u32))>,
    /// Its left and top as it is now.
    at: Option<(i32, i32)>,
    maximized: bool,
    full_screen: bool,
    focused: bool,
}

/// How far inside the window it takes the place of a maximized one starts, so that it is maximized on the same display (a
/// maximized window begins a few pixels outside of it).
const INSIDE: i32 = 48;

impl WindowPlace {
    /// The place of a window that has none yet: maximized, as Encore starts.
    pub fn at_start() -> Self {
        Self {
            maximized: true,
            focused: true,
            ..Self::default()
        }
    }

    /// Notes where `frame`'s window is (called each pass of it; not while it is minimized, which has no place).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn note(&mut self, frame: &eframe::Frame) {
        let Some(window) = frame.winit_window() else {
            return;
        };
        if window.is_minimized() == Some(true) {
            return;
        }
        let Ok(position) = window.outer_position() else {
            // (Wayland does not say.)
            self.maximized = window.is_maximized();
            self.focused = window.has_focus();
            return;
        };
        let size = window.inner_size();
        self.see(
            ((position.x, position.y), (size.width, size.height)),
            (window.is_maximized(), window.fullscreen().is_some()),
            window.has_focus(),
        );
    }

    /// A window at `place` (its left and top, the width and height inside it), maximized or full screen or neither.
    fn see(
        &mut self,
        place: ((i32, i32), (u32, u32)),
        (maximized, full_screen): (bool, bool),
        focused: bool,
    ) {
        self.at = Some(place.0);
        self.maximized = maximized;
        self.full_screen = full_screen;
        self.focused = focused;
        if !maximized && !full_screen && place.1.0 > 0 && place.1.1 > 0 {
            self.normal = Some(place);
        }
    }

    /// `builder` for a window here.
    pub fn build(&self, builder: egui::ViewportBuilder) -> egui::ViewportBuilder {
        let builder = builder
            .with_maximized(self.maximized)
            .with_active(self.focused);
        if self.full_screen {
            builder.with_fullscreen(true)
        } else {
            builder
        }
    }

    /// The left and top, and the width and height inside it where they are known, a new window is put at before it shows.
    fn put_at(&self) -> Option<((i32, i32), Option<(u32, u32)>)> {
        let size = self.normal.map(|(_, size)| size);
        if self.maximized || self.full_screen {
            let (left, top) = self.at?;
            return Some((
                (left.saturating_add(INSIDE), top.saturating_add(INSIDE)),
                size,
            ));
        }
        self.normal.map(|(at, size)| (at, Some(size)))
    }

    /// Puts the window `cc` made, which does not show yet, here.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn put(&self, cc: &eframe::CreationContext<'_>) {
        let (Some(window), Some((at, size))) = (cc.winit_window(), self.put_at()) else {
            return;
        };
        // (Changed, not made: their types are winit's.)
        if let Some((width, height)) = size {
            let mut inside = window.inner_size();
            (inside.width, inside.height) = (width, height);
            let _ = window.request_inner_size(inside);
        }
        if let Ok(mut position) = window.outer_position() {
            (position.x, position.y) = at;
            window.set_outer_position(position);
        }
        // Moving a window takes its being maximized back.
        if self.maximized {
            window.set_maximized(true);
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// DiscCraft's part
// ---------------------------------------------------------------------------------------------------------------

/// Adds a line to DiscCraft's log.
pub fn log(text: &str) {
    crate::help::log(text);
}

/// Shows [`DiscCraftApp::no_window`]'s words in the system's own box, and waits for the answer: whether to try again. (Not
/// where the system has no such box: they go to the terminal.)
pub fn ask_without_window((text, buttons): &(String, (&str, &str))) -> bool {
    disccraft_platform::alert::try_again("DiscCraft", text, *buttons).unwrap_or_else(|| {
        use std::io::Write;
        let _ = writeln!(std::io::stderr(), "{text}");
        false
    })
}

/// Bytes in mebibytes, for the log.
fn mebibytes(bytes: u64) -> String {
    // (The log's tenths of a mebibyte: `as` is exact to 2^53 bytes.)
    format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0))
}

impl DiscCraftApp {
    /// The window's graphics device was lost: what DiscCraft was doing goes into the log (M6.1554), and a copy of the unsaved
    /// work is written now, in case no window comes back.
    pub fn graphics_lost(&mut self, ctx: &Context, graphics: &Graphics) {
        crate::help::log(&self.loss_note(ctx, graphics));
        if let Err(error) = self.keep_a_copy() {
            log::error!("No copy of the unsaved work: {error}");
        }
    }

    /// M6.1554: what the log says of a lost device beside wgpu's reason: how long DiscCraft and the window had run, what
    /// DiscCraft was doing (a build of which kind and how long it had run, a transcode, a disc written, something playing)
    /// and whether the transcodes may use the graphics card, and what the window's device had taken. No path and no name:
    /// the log goes to whoever the user sends it to.
    pub(crate) fn loss_note(&self, ctx: &Context, graphics: &Graphics) -> String {
        let seconds = |duration: Duration| format!("{:.1} s", duration.as_secs_f64());
        let mut doing = Vec::new();
        if self.build_job.is_running() {
            let disc = match self.session.project.settings.kind {
                disccraft_project::DiscKind::Dvd => "DVD",
                disccraft_project::DiscKind::BluRay => "Blu-ray",
            };
            let output = match self.build_job.output_kind {
                Some(disccraft_build::OutputKind::Folder) => "folder",
                Some(disccraft_build::OutputKind::Iso) => "image (ISO)",
                Some(disccraft_build::OutputKind::Ddp) => "DDP image",
                None => "disc",
            };
            doing.push(format!(
                "a build of a {disc} {output}, {} s in",
                self.build_job.elapsed_seconds()
            ));
        }
        if self.transcode_job.is_running() {
            doing.push(format!(
                "a transcode, {} s in",
                self.transcode_job.elapsed_seconds()
            ));
        }
        if self.disc.is_writing() {
            doing.push("a disc being written".to_owned());
        }
        if self.is_playing() {
            doing.push("the Monitor playing".to_owned());
        }
        if self.preview_playback.is_some() && !self.preview_paused {
            doing.push("the preview playing".to_owned());
        }
        let doing = if doing.is_empty() {
            "nothing".to_owned()
        } else {
            doing.join(", ")
        };
        let on = |on: bool| if on { "on" } else { "off" };
        let taken = graphics.taken().map_or_else(
            || "not told".to_owned(),
            |taken| {
                format!(
                    "{} allocations, {} used of {} reserved",
                    taken.allocations,
                    mebibytes(taken.used),
                    mebibytes(taken.reserved)
                )
            },
        );
        let kept = KeptPictures::kept(ctx).map_or_else(
            || "not kept".to_owned(),
            |(count, bytes)| {
                format!(
                    "{count} ({})",
                    mebibytes(u64::try_from(bytes).unwrap_or(u64::MAX))
                )
            },
        );
        format!(
            "When the graphics device was lost: DiscCraft had run {}, this window {}; running: {doing} (hardware encoder {}, \
             conversion on the graphics card {}); the window's device: {taken}; pictures kept: {kept}",
            seconds(started().elapsed()),
            graphics
                .age()
                .map_or_else(|| "not made".to_owned(), seconds),
            on(crate::workspace::load_hardware_encoder()),
            on(crate::workspace::load_gpu_conversion()),
        )
    }

    /// Whether the window can be given up for a new one now: not while a dialog of the system's is open over it.
    pub fn may_change_window(&self) -> bool {
        !self.dialogs.is_open()
    }

    /// The window is a new one, drawn by `drawn_by`; `missing`: some pictures could not be given to its
    /// renderer, so the large ones are made again.
    pub fn window_renewed(&mut self, ctx: &Context, drawn_by: DrawnBy, missing: bool) {
        if missing {
            self.menu_texture = None;
            self.preview_slides.clear();
            self.monitor_frame = None;
            self.popup_pages = crate::popup_prepare::PopupPages::default();
        }
        self.taskbar_button_is_new();
        crate::i18n::set_current(self.language);
        self.status = if drawn_by == DrawnBy::Software {
            tl!(
                "The graphics card stopped working. DiscCraft draws its window without it until it is started again; your work goes on."
            )
        } else {
            tl!("The graphics card started again, and DiscCraft made its window anew. Your work goes on.")
        }
        .to_owned();
        crate::help::log(&self.status);
        ctx.request_repaint();
    }

    /// While there is no window: what a job that runs waits for (the disc of a finished build is written). Gives whether one
    /// runs.
    pub fn go_on_without_window(&mut self, ctx: &Context) -> bool {
        self.follow_the_jobs(ctx)
    }

    /// No window can be had: the unsaved work is left as the copy the next start offers. Gives what to tell the user, and
    /// the two answers: try again, and close.
    pub fn no_window(&mut self) -> (String, (&'static str, &'static str)) {
        crate::i18n::set_current(self.language);
        let kept = self.keep_a_copy();
        let mut text = tl!(
            "DiscCraft cannot draw its window any more: the graphics card, or its driver, does not answer."
        )
        .to_owned();
        text.push_str("\n\n");
        text.push_str(&match kept {
            Ok(true) => {
                tl!("Your unsaved work is kept. DiscCraft offers it the next time it starts.")
                    .to_owned()
            }
            Ok(false) => tl!("Everything is saved.").to_owned(),
            Err(error) => tlf!(
                "Your unsaved work could not be kept: {error}",
                error = error
            ),
        });
        if self.job_running() || self.transcode_job.is_running() {
            text.push_str("\n\n");
            text.push_str(tl!(
                "What DiscCraft is making goes on to its end, and DiscCraft closes after it."
            ));
        }
        text.push_str("\n\n");
        text.push_str(tl!(
            "Retry makes the window again. Cancel closes DiscCraft."
        ));
        (text, (tl!("Retry"), tl!("Cancel")))
    }

    /// DiscCraft closes without a window: the copy of what is unsaved by now stays for the next start.
    pub fn close_without_window(&mut self) {
        match self.keep_a_copy() {
            Ok(false) => self.recovery_exiting(),
            Ok(true) => {}
            Err(error) => log::error!("No copy of the unsaved work: {error}"),
        }
    }
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
pub(crate) mod tests {
    use super::{
        DrawnBy, Graphics, INSIDE, Kept, KeptPictures, LOST_SOON, Next, Renewals, SOON, WAITS,
        WindowPlace,
    };
    use crate::ui_test::Window;
    use egui::epaint::{ColorImage, ImageDelta};
    use egui::{Color32, Context, TextureId, TextureOptions};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    /// The windows lost now and then are made anew at once; a card lost again and again is left for the processor, and
    /// when that does not last either there is no window. One that cannot be made is waited for, as long as a driver's
    /// update takes, before the processor is asked, and then nobody.
    #[test]
    fn the_card_is_tried_before_the_processor() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let again = |wait, software| Next::Again { wait, software };
        let mut renewals = Renewals::default();
        for minutes in 0..5 {
            assert_eq!(
                renewals.lost(at(minutes * SOON.as_secs())),
                again(Duration::ZERO, false)
            );
        }
        let mut renewals = Renewals::default();
        for software in [false, true] {
            for time in 1..LOST_SOON {
                assert_eq!(
                    renewals.lost(at(time as u64)),
                    again(Duration::ZERO, software)
                );
            }
            if !software {
                assert_eq!(renewals.lost(at(9)), again(Duration::ZERO, true));
            }
        }
        assert_eq!(renewals.lost(at(10)), Next::GiveUp);

        let mut renewals = Renewals::default();
        assert_eq!(renewals.lost(start), again(Duration::ZERO, false));
        for wait in WAITS {
            assert_eq!(renewals.failed(), again(wait, false));
        }
        assert!(WAITS.iter().sum::<Duration>() > Duration::from_secs(10));
        assert_eq!(renewals.failed(), again(Duration::ZERO, true));
        assert_eq!(renewals.failed(), again(WAITS[WAITS.len() - 1], true));
        assert_eq!(renewals.failed(), Next::GiveUp);
        // A window made in between is a new start.
        let mut renewals = Renewals::default();
        assert_eq!(renewals.failed(), again(WAITS[0], false));
        assert_eq!(renewals.lost(start), again(Duration::ZERO, false));
        assert_eq!(renewals.failed(), again(WAITS[0], false));
    }

    /// The new window is where the old one was: at its place and size, or maximized on the same display, going back to the
    /// place it had before it was maximized.
    #[test]
    fn a_new_window_takes_the_place_of_the_old() {
        let mut place = WindowPlace::at_start();
        assert_eq!(place.put_at(), None);
        let builder = place.build(egui::ViewportBuilder::default());
        assert_eq!(
            (builder.maximized, builder.active),
            (Some(true), Some(true))
        );
        // Maximized from the start on the second display.
        place.see(((1912, -8), (1920, 1057)), (true, false), true);
        assert_eq!(place.put_at(), Some(((1912 + INSIDE, -8 + INSIDE), None)));
        // Made smaller, moved, and another program in front.
        place.see(((100, 50), (1280, 800)), (false, false), false);
        assert_eq!(place.put_at(), Some(((100, 50), Some((1280, 800)))));
        let builder = place.build(egui::ViewportBuilder::default());
        assert_eq!(
            (builder.maximized, builder.active, builder.fullscreen),
            (Some(false), Some(false), None)
        );
        // Maximized again: the size to go back to stays.
        place.see(((-8, -8), (1920, 1057)), (true, false), true);
        assert_eq!(
            place.put_at(),
            Some(((-8 + INSIDE, -8 + INSIDE), Some((1280, 800))))
        );
        place.see(((0, 0), (1920, 1080)), (false, true), true);
        assert_eq!(
            place.build(egui::ViewportBuilder::default()).fullscreen,
            Some(true)
        );
    }

    /// M6.1683: on Windows the instances of the windows and of their trials have no OpenGL: no thread of wgpu's OpenGL is
    /// there while they live (one was, which could stop DiscCraft for good as it ended, when another thread made a Vulkan
    /// device then: `disccraft_platform::gpu_convert::instance_backends`). Unless `WGPU_BACKEND` says which, or there is no
    /// card of Vulkan's or Direct3D 12's: then the usual window's has OpenGL, and none has Vulkan (`window_backends`).
    #[cfg(windows)]
    #[test]
    fn the_instances_of_windows_have_no_opengl_on_windows() {
        let instances: Vec<_> = [DrawnBy::Usual, DrawnBy::Software, DrawnBy::Nothing]
            .into_iter()
            .map(|drawn_by| {
                let configuration = Graphics::default().configuration(drawn_by);
                let super::WgpuSetup::CreateNew(setup) = &configuration.wgpu_setup else {
                    panic!("not a device of its own");
                };
                let backends = setup.instance_descriptor.backends;
                let instance = pollster::block_on(configuration.wgpu_setup.new_instance());
                (drawn_by, backends, instance)
            })
            .collect();
        let opengl = disccraft_platform::crash::thread_names_for_tests()
            .iter()
            .filter(|name| *name == "wgpu-hal WGL Instance Thread")
            .count();
        let backends: Vec<_> = instances
            .iter()
            .map(|(drawn_by, backends, _)| (*drawn_by, *backends))
            .collect();
        drop(instances);
        if eframe::wgpu::Backends::from_env().is_some() {
            eprintln!("WGPU_BACKEND says which: skipped");
            return;
        }
        use eframe::wgpu::Backends;
        let on_opengl = disccraft_platform::gpu_convert::window_backends(Backends::all())
            .contains(Backends::GL);
        assert!(
            opengl <= usize::from(on_opengl),
            "threads of wgpu's OpenGL: {opengl}"
        );
        for (drawn_by, backends) in backends {
            assert!(
                backends.contains(Backends::GL) == (drawn_by == DrawnBy::Usual && on_opengl)
                    && !(on_opengl && backends.contains(Backends::VULKAN))
                    && !backends.is_empty(),
                "{drawn_by:?}: {backends:?}"
            );
        }
    }

    /// A graphics card with (almost) no memory left for a new window's device: whatever wgpu does then, panics included, is an
    /// answer. (wgpu is told to refuse what goes over a few hundredths of the card's memory; the card is not filled.)
    #[test]
    fn a_full_card_is_no_panic() {
        for hundredths in [0, 1, 2, 3, 4, 50] {
            let mut configuration = Graphics::default().configuration(DrawnBy::Usual);
            let super::WgpuSetup::CreateNew(setup) = &mut configuration.wgpu_setup else {
                panic!("not a device of its own");
            };
            setup.instance_descriptor.memory_budget_thresholds =
                eframe::wgpu::MemoryBudgetThresholds {
                    for_resource_creation: Some(hundredths),
                    for_device_loss: None,
                };
            eprintln!("{hundredths} %: {:?}", super::try_device(configuration));
        }
        assert_eq!(Graphics::try_out(DrawnBy::Nothing), Ok(()));
    }

    /// M6.1637: the device a trial made is not let go with the trial, also when what is made after it panics (as the
    /// renderer does when the card is full), but kept for a time: the driver's threads that came with it may not have run
    /// yet. No other is made meanwhile.
    #[test]
    fn what_was_tried_is_let_go_later() {
        fn panics(_: &eframe::wgpu::AdapterInfo) -> eframe::wgpu::TextureFormat {
            panic!("after the device, for the test");
        }
        let _one = super::TRYING
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let configuration = Graphics::default().configuration(DrawnBy::Usual);
        let made = super::tried_in_turn(&configuration, panics);
        let kept = super::TRIED
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .map(|(made, tried)| (*made, tried.device.is_some()));
        eprintln!("{made:?}, kept {kept:?}");
        // (Without a device there is no panic: the renderer's format is not asked for.)
        assert_eq!(
            made.is_err(),
            kept.is_some_and(|(_, device)| device),
            "the device is let go"
        );
        if let Some((made, _)) = kept {
            assert!(!Graphics::tried_gone(), "let go at once");
            while !Graphics::tried_gone() {
                std::thread::sleep(Duration::from_millis(50));
            }
            assert!(made.elapsed() >= super::TRIED_KEPT, "let go too soon");
        }
    }

    fn picture(size: [usize; 2], colour: Color32) -> Arc<ColorImage> {
        Arc::new(ColorImage::filled(size, colour))
    }

    /// A renderer without a graphics card: the pictures it was given.
    #[derive(Default)]
    pub(crate) struct Renderer(std::collections::BTreeMap<TextureId, ColorImage>);

    impl Renderer {
        /// The colour in the middle of picture `id`.
        pub(crate) fn middle(&self, id: TextureId) -> Option<[u8; 3]> {
            let picture = self.0.get(&id)?;
            let [width, height] = picture.size;
            let [red, green, blue, _] = picture
                .pixels
                .get(height / 2 * width + width / 2)?
                .to_array();
            Some([red, green, blue])
        }

        /// Takes `output`'s pictures, and fails on what a real one cannot do: change a picture it does not have, or paint
        /// with one.
        pub(crate) fn paint(&mut self, output: &mut egui::FullOutput) {
            for (id, changes) in &output.textures_delta.set {
                for change in changes {
                    let egui::ImageData::Color(image) = &change.image;
                    match change.pos {
                        None => {
                            let _ = self.0.insert(*id, (**image).clone());
                        }
                        Some([left, top]) => {
                            let whole = self
                                .0
                                .get_mut(id)
                                .unwrap_or_else(|| panic!("a piece of {id:?}, which is not there"));
                            super::put(whole, image, (left, top));
                        }
                    }
                }
            }
            for clipped in &output.shapes {
                self.has(&clipped.shape);
            }
            for id in &output.textures_delta.free {
                let _ = self.0.remove(id);
            }
            output.textures_delta.clear();
        }

        fn has(&self, shape: &egui::Shape) {
            match shape {
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| self.has(shape)),
                egui::Shape::PaintChunk(shapes) => {
                    shapes.iter().for_each(|clipped| self.has(&clipped.shape));
                }
                egui::Shape::Callback(_) | egui::Shape::Noop => {}
                shape => {
                    let id = shape.texture_id();
                    assert!(self.0.contains_key(&id), "{id:?} is not there");
                }
            }
        }
    }

    /// A pass of a window that shows `pictures`.
    fn pass(ctx: &Context, renderer: &mut Renderer, pictures: &[egui::TextureHandle]) {
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let _ = ui.label("words");
            for picture in pictures {
                let _ = ui.image(picture);
            }
        });
        renderer.paint(&mut output);
    }

    /// What a new renderer gets is what the old one had: the pictures whole, the pieces changed in them, not those let go
    /// since; and from then on only the changes, as before.
    #[test]
    fn a_new_renderer_gets_every_picture() {
        let ctx = Context::default();
        KeptPictures::keep(&ctx);
        KeptPictures::keep(&ctx);
        let mut old = Renderer::default();
        let load = |name: &str, colour| {
            ctx.load_texture(name, picture([64, 32], colour), TextureOptions::NEAREST)
        };
        let mut pictures = vec![
            load("red", Color32::RED),
            load("green", Color32::GREEN),
            load("gone", Color32::BLUE),
        ];
        pass(&ctx, &mut old, &pictures);
        // A piece of the first at its lower right, one of the pictures let go.
        pictures[0].set_partial(
            [60, 30],
            picture([4, 2], Color32::WHITE),
            TextureOptions::NEAREST,
        );
        let gone = pictures.pop().unwrap().id();
        pass(&ctx, &mut old, &pictures);
        pass(&ctx, &mut old, &pictures);
        assert!(!old.0.contains_key(&gone));

        let mut new = Renderer::default();
        assert!(!KeptPictures::give_again(&ctx));
        // (The pass that gives them has a change of its own.)
        pictures[1].set_partial(
            [0, 0],
            picture([1, 1], Color32::BLACK),
            TextureOptions::NEAREST,
        );
        let before = old.0.clone();
        pass(&ctx, &mut new, &pictures);
        assert_eq!(
            new.0.keys().collect::<Vec<_>>(),
            before.keys().collect::<Vec<_>>()
        );
        // The first texture is the fonts'.
        assert!(new.0.len() == 3);
        for (id, image) in &before {
            if *id != pictures[1].id() {
                assert!(new.0[id] == *image, "{id:?}");
            }
        }
        let first = &new.0[&pictures[0].id()];
        assert_eq!(first[(59, 30)], Color32::RED);
        assert_eq!(first[(60, 30)], Color32::WHITE);
        let second = &new.0[&pictures[1].id()];
        assert_eq!(
            (second[(0, 0)], second[(1, 0)]),
            (Color32::BLACK, Color32::GREEN)
        );
        // Nothing twice.
        let mut output = ctx.run_ui(egui::RawInput::default(), |_| {});
        assert!(output.textures_delta.is_empty());
        output.textures_delta.clear();
    }

    /// Too much to keep: the largest pictures go first, and are said to be missing; they are kept again once they are smaller.
    #[test]
    fn the_largest_pictures_are_let_go_first() {
        let id = TextureId::Managed;
        let mut pictures = KeptPictures::within(4 * 100);
        let set = |pictures: &mut KeptPictures, n, width| {
            let image = picture([width, 1], Color32::RED);
            pictures.set(id(n), &ImageDelta::full(image, TextureOptions::LINEAR));
            pictures.within_bounds();
        };
        set(&mut pictures, 1, 40);
        set(&mut pictures, 2, 50);
        assert!(pictures.let_go.is_empty() && pictures.bytes == 4 * 90);
        set(&mut pictures, 3, 20);
        assert_eq!(pictures.let_go.iter().copied().collect::<Vec<_>>(), [id(2)]);
        assert_eq!(pictures.bytes, 4 * 60);
        assert_eq!(
            pictures.kept.values().map(Kept::bytes).sum::<usize>(),
            4 * 60
        );
        // One larger than all of the room, alone.
        set(&mut pictures, 1, 400);
        assert_eq!(pictures.kept.keys().copied().collect::<Vec<_>>(), [id(3)]);
        set(&mut pictures, 1, 30);
        set(&mut pictures, 2, 30);
        assert!(pictures.let_go.is_empty());
    }

    /// M6.1554: the log of a lost device says how long DiscCraft and the window had run, what ran (a build of which disc and
    /// output and how long it had run, a transcode), whether the transcodes may use the graphics card, what the window's
    /// device had taken and the pictures kept; and neither the project's name nor its folder.
    #[test]
    fn a_lost_device_is_logged_with_what_ran() {
        let mut window = Window::new();
        window.keep_pictures();
        let _ = window.run(
            "disc.setName",
            serde_json::json!({ "name": "Summer Holiday" }),
        );
        let _ = window.run("menu.create", serde_json::json!({ "name": "Main" }));
        let _ = window.settle();
        let folder = std::env::temp_dir();
        window.app.session.path = Some(folder.join("Summer Holiday.dcproj"));
        let graphics = Graphics::default();
        let idle = window.app.loss_note(&window.ctx, &graphics);
        assert!(
            idle.starts_with("When the graphics device was lost: DiscCraft had run "),
            "{idle}"
        );
        assert!(idle.contains(" s, this window not made; running: nothing (hardware encoder off, conversion on the graphics card off); the window's device: not told; pictures kept: "), "{idle}");
        let (pictures, _) = KeptPictures::kept(&window.ctx).unwrap();
        assert!(
            pictures > 0 && idle.contains(&format!("pictures kept: {pictures} (")),
            "{idle}"
        );

        window.app.build_job.begin();
        window.app.build_job.output_kind = Some(disccraft_build::OutputKind::Iso);
        window.app.transcode_job.begin();
        let busy = window.app.loss_note(&window.ctx, &graphics);
        assert!(
            busy.contains(
                "running: a build of a DVD image (ISO), 0 s in, a transcode, 0 s in (hardware"
            ),
            "{busy}"
        );
        window.app.session.project.settings.kind = disccraft_project::DiscKind::BluRay;
        window.app.build_job.output_kind = Some(disccraft_build::OutputKind::Folder);
        window.app.transcode_job = crate::build_panel::BuildJob::default();
        let blu_ray = window.app.loss_note(&window.ctx, &graphics);
        assert!(
            blu_ray.contains("running: a build of a Blu-ray folder, 0 s in (hardware"),
            "{blu_ray}"
        );
        let folder = folder.to_string_lossy();
        for note in [&idle, &busy, &blu_ray] {
            assert!(
                !note.contains("Summer") && !note.contains(folder.trim_end_matches(['/', '\\'])),
                "{note}"
            );
        }
        window.app.build_job = crate::build_panel::BuildJob::default();
    }

    /// M6.1554: what a device has taken is told, and still after it is lost (the allocator's own count). Not where no device
    /// can be made, nor on GL, whose backend does not count.
    #[test]
    fn a_devices_memory_is_told_after_it_is_lost() {
        // M6.1664: in its turn, as a trial (after the device of the last one is let go), and what it made is kept as a
        // trial's is, let go by the next one. Its instance let go at its end while a_full_card_is_no_panic was asking
        // NVIDIA's Vulkan driver for a device stopped both threads and every one that began or ended after them, for
        // good (the thread of wgpu's OpenGL, which ends when its instance is let go, waited in the driver with Windows'
        // loader lock; the other, in the driver, for that lock): 2 runs of 15 of these tests, that one included.
        let _one = super::TRYING
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        while let Some(wait) = super::tried_left(Instant::now()) {
            std::thread::sleep(wait);
        }
        let configuration = Graphics::default().configuration(DrawnBy::Usual);
        let (instance, made) = pollster::block_on(async {
            let instance = configuration.wgpu_setup.new_instance().await;
            let made = super::RenderState::create_without_surface(
                &configuration,
                &instance,
                |_| eframe::wgpu::TextureFormat::Bgra8Unorm,
                super::RendererOptions::default(),
            )
            .await;
            (instance, made)
        });
        let device = made.as_ref().ok().map(|render| {
            (
                render.adapter.clone(),
                render.device.clone(),
                render.queue.clone(),
            )
        });
        let tried = super::Tried {
            device,
            instance: Some(instance),
        };
        *super::TRIED
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some((Instant::now(), tried));
        let Ok(render) = made else {
            eprintln!("skipped: no graphics device");
            return;
        };
        let graphics = Graphics::default();
        assert_eq!(graphics.taken(), None);
        let _ = graphics.0.device.set(render.device.clone());
        let backend = render.adapter.get_info().backend;
        let Some(taken) = graphics.taken() else {
            assert_eq!(
                backend,
                eframe::wgpu::Backend::Gl,
                "no report on {backend:?}"
            );
            return;
        };
        eprintln!("{backend:?}: {taken:?}");
        assert!(taken.reserved >= taken.used, "{taken:?}");
        graphics.lose();
        assert!(graphics.taken().is_some(), "a lost device says nothing");
    }

    /// The whole window: with an unsaved project, a menu on the canvas and a dialog open, a new renderer has every picture the
    /// next pass paints with, the project and what can be undone are as they were, and the unsaved work has a copy.
    #[test]
    fn the_window_goes_on_with_a_new_renderer() {
        let mut window = Window::new();
        window.keep_pictures();
        let _ = window.run("menu.create", serde_json::json!({ "name": "Main" }));
        let _ = window.settle();
        let _ = window.run("menu.create", serde_json::json!({ "name": "Second" }));
        let _ = window.settle();
        let (dirty, before) = (window.app.session.dirty, window.shown.clone());
        assert!(dirty);
        let copies = window.app.recovery_copies();
        window
            .app
            .graphics_lost(&window.ctx.clone(), &Graphics::default());
        assert_eq!(window.app.recovery_copies(), copies + 1);

        assert!(window.app.may_change_window());
        window.new_renderer(DrawnBy::Usual);
        // (The status bar says what happened.)
        let after = window.settle().to_vec();
        let card = crate::i18n::tl!(
            "The graphics card started again, and DiscCraft made its window anew. Your work goes on."
        );
        assert_eq!(window.app.status, card);
        for (text, at) in &before {
            assert!(
                after.contains(&(text.clone(), *at)) || at.min.y > 950.0,
                "{text:?} at {at:?} is gone"
            );
        }
        assert!(window.app.session.dirty);
        let _ = window.run("edit.undo", serde_json::json!({}));
        assert_eq!(window.app.session.project.menus.len(), 1);
        let _ = window.settle();
    }
}
