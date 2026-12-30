//! M12.52: the transcodes' pictures scaled and converted to 4:2:0 on the graphics card, with craft-libs' craft-gpu-yuv
//! (its render passes: up to 4 × 4 bilinear taps an output sample, BT.601 / BT.709 at limited range) on a headless
//! wgpu device. [`use_gpu_conversion`] registers it with the transcodes (`disccraft_transcode::set_gpu_converter`);
//! the device opens at the first picture and stays for the run. No adapter, a device that does not open, or a
//! conversion that fails is an error the transcodes answer by keeping to the CPU. M6.1355: so is a device lost under
//! way (the graphics card's driver updated or started again) or out of memory, which wgpu tells the device's handlers
//! ([`Failure`]) and not the call that met it (its own handler ends the program), or panics.

use craft_gpu_yuv::{Conversion, Converter, Format, Matrix, Planes, Range, Source};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

/// Lets the transcodes scale and convert on the graphics card the pictures that go through RGB (Preferences ▸ Memory,
/// `DISCCRAFT_GPU_CONVERSION=1`), or not. The device opens at the first such picture; without one they stay on the
/// processor.
pub fn use_gpu_conversion(on: bool) {
    let converter: Option<Arc<dyn disccraft_transcode::GpuConverter>> =
        on.then(|| Arc::new(Lazy) as Arc<dyn disccraft_transcode::GpuConverter>);
    disccraft_transcode::set_gpu_converter(converter);
}

/// The graphics card the conversion runs on, opening it if it is not open yet; `None` when there is none that opens.
pub fn gpu_adapter() -> Option<String> {
    device().map(|gpu| gpu.name.clone())
}

/// M6.1683: the backends of a wgpu instance DiscCraft makes (the conversion's here, the window's and its trials' in
/// ui-egui), of those it would use (`usual`): on Windows without OpenGL, and those `WGPU_BACKEND` says where it says
/// which. On Windows wgpu's OpenGL starts a thread for each instance (with a hidden window and a context of the driver's),
/// which ends, unwaited, when the instance is let go. In ending it holds Windows' loader lock, and waits in NVIDIA's driver
/// (nvoglv64.dll) for a lock of the driver's: a thread that makes a Vulkan instance or device then holds that lock while it
/// waits for the loader's, and both stop for good, with every thread that begins or ends after them (M6.1664, M6.1683). wgpu
/// takes a card of Vulkan's or Direct3D 12's before OpenGL's; where there is none, the window is drawn with OpenGL all the
/// same ([`window_backends`]).
#[must_use]
pub fn instance_backends(usual: wgpu::Backends) -> wgpu::Backends {
    wgpu::Backends::from_env().unwrap_or(if cfg!(windows) {
        usual.difference(wgpu::Backends::GL)
    } else {
        usual
    })
}

/// M6.1683: whether DiscCraft's windows are drawn with OpenGL on Windows ([`window_backends`]), when it was asked.
static WINDOW_ON_OPENGL: OnceLock<bool> = OnceLock::new();

/// M6.1683: the backends of the instance of a window drawn with the graphics card (of `usual`): [`instance_backends`], but
/// on Windows where neither Vulkan nor Direct3D 12 has a card (an old one, a virtual machine's), OpenGL's and Direct3D 12's
/// without Vulkan's. Direct3D 12 would have only its renderer on the processor (WARP), which drew DiscCraft's window of
/// 1920 × 1080 in some 230 ms, and OpenGL on a card in 1. Asked the first time, for the run. The conversion does not open
/// in a run whose windows are drawn with OpenGL ([`GpuYuv::open`]), and the windows make no Vulkan instance
/// ([`processor_window_backends`] too): the thread of OpenGL's that ends then meets none.
#[must_use]
pub fn window_backends(usual: wgpu::Backends) -> wgpu::Backends {
    window_choice(usual, wgpu::Backends::from_env(), cfg!(windows), |asked| {
        *WINDOW_ON_OPENGL.get_or_init(|| !has_a_card(asked))
    })
}

/// M6.1683: the backends of the instance of a window drawn on the processor, or of a trial that makes none: those of
/// [`instance_backends`], without Vulkan in a run whose windows are drawn with OpenGL ([`window_backends`]).
#[must_use]
pub fn processor_window_backends(usual: wgpu::Backends) -> wgpu::Backends {
    beside_opengl(
        instance_backends(usual),
        WINDOW_ON_OPENGL.get().copied().unwrap_or(false),
    )
}

/// `backends`, without Vulkan where the windows are drawn with OpenGL (`on_opengl`).
fn beside_opengl(backends: wgpu::Backends, on_opengl: bool) -> wgpu::Backends {
    if on_opengl {
        backends.difference(wgpu::Backends::VULKAN)
    } else {
        backends
    }
}

/// [`window_backends`] with `chosen` from `WGPU_BACKEND`, on `windows` or not: `on_opengl` says whether there is no card
/// of the backends it is given.
fn window_choice(
    usual: wgpu::Backends,
    chosen: Option<wgpu::Backends>,
    windows: bool,
    on_opengl: impl FnOnce(wgpu::Backends) -> bool,
) -> wgpu::Backends {
    if let Some(chosen) = chosen {
        return chosen;
    }
    if !windows || !usual.contains(wgpu::Backends::GL) {
        return usual;
    }
    let without = usual.difference(wgpu::Backends::GL);
    if on_opengl(without) {
        without.difference(wgpu::Backends::VULKAN) | wgpu::Backends::GL
    } else {
        without
    }
}

/// Whether `backends` have an adapter that is not the system's renderer on the processor (one that panics as it is
/// looked for is taken for one: the window is then drawn without OpenGL, by WARP where it is all there is). Vulkan's are
/// looked for first, and the others only where it has none: its instance takes the time (its driver is loaded then, and
/// stays for the window's), and the adapters of Direct3D 12 take some 0.3 s more to list.
fn has_a_card(backends: wgpu::Backends) -> bool {
    let vulkan = backends.intersection(wgpu::Backends::VULKAN);
    [vulkan, backends.difference(vulkan)]
        .into_iter()
        .filter(|backends| !backends.is_empty())
        .any(|backends| {
            std::panic::catch_unwind(|| {
                let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
                    backends,
                    ..wgpu::InstanceDescriptor::new_without_display_handle()
                });
                pollster::block_on(instance.enumerate_adapters(backends))
                    .iter()
                    .any(|adapter| adapter.get_info().device_type != wgpu::DeviceType::Cpu)
            })
            .unwrap_or(true)
        })
}

/// The device, opened the first time it is asked for.
fn device() -> Option<&'static GpuYuv> {
    static DEVICE: OnceLock<Option<GpuYuv>> = OnceLock::new();
    DEVICE.get_or_init(GpuYuv::open).as_ref()
}

/// The converter the transcodes are given: the device opens when the first picture comes.
struct Lazy;

impl disccraft_transcode::GpuConverter for Lazy {
    fn convert(
        &self,
        rgba: &[u8],
        source: (u32, u32),
        output: (u32, u32),
        bt709: bool,
    ) -> Result<Vec<u8>, String> {
        let gpu = device().ok_or_else(|| "no graphics card opens".to_owned())?;
        let matrix = if bt709 { Matrix::Bt709 } else { Matrix::Bt601 };
        gpu.convert(
            rgba,
            source,
            output,
            Conversion::new(Format::I420, matrix, Range::Limited),
        )
    }
}

/// A source texture, the planes and the read-back buffer of one size and conversion, made once and used for every
/// frame of that size.
struct Frames {
    texture: wgpu::Texture,
    source: Source,
    planes: Planes,
    buffer: wgpu::Buffer,
}

/// A source size, an output size and a conversion as a map key.
type FramesKey = (u32, u32, u32, u32, Conversion);

/// Why the device can no longer be used, once it cannot: the first error wgpu told its handlers.
#[derive(Clone, Default)]
struct Failure(Arc<OnceLock<String>>);

impl Failure {
    /// Told of what goes wrong with `device` from now on.
    fn watch(device: &wgpu::Device) -> Self {
        let failure = Self::default();
        let lost = failure.clone();
        device.set_device_lost_callback(move |reason, message| {
            let _ = lost
                .0
                .set(format!("the device was lost ({reason:?}): {message}"));
        });
        let erred = failure.clone();
        device.on_uncaptured_error(Arc::new(move |error: wgpu::Error| {
            let _ = erred.0.set(error.to_string());
        }));
        failure
    }

    /// An error once something went wrong.
    fn check(&self) -> Result<(), String> {
        self.0.get().map_or(Ok(()), |error| Err(error.clone()))
    }
}

/// The instance the conversion's device is made with (wgpu's own backends but OpenGL on Windows: [`instance_backends`]).
fn instance(thresholds: wgpu::MemoryBudgetThresholds) -> wgpu::Instance {
    let usual = wgpu::InstanceDescriptor::new_without_display_handle();
    wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: instance_backends(usual.backends),
        memory_budget_thresholds: thresholds,
        ..usual
    })
}

/// The graphics device the transcodes convert on.
pub struct GpuYuv {
    device: wgpu::Device,
    queue: wgpu::Queue,
    failure: Failure,
    /// What the device is.
    name: String,
    converters: Mutex<HashMap<Conversion, Converter>>,
    frames: Mutex<HashMap<FramesKey, Frames>>,
}

impl GpuYuv {
    /// A headless device on the first adapter the system offers (a high-performance one first). M6.1683: none in a run
    /// whose windows are drawn with OpenGL on Windows ([`window_backends`]).
    fn open() -> Option<Self> {
        Self::open_beside(WINDOW_ON_OPENGL.get().copied().unwrap_or(false))
    }

    /// [`Self::open`] beside windows drawn with OpenGL on Windows (`on_opengl`) or not.
    fn open_beside(on_opengl: bool) -> Option<Self> {
        if on_opengl {
            return None;
        }
        Self::open_within(wgpu::MemoryBudgetThresholds::default())
    }

    /// [`Self::open`] with wgpu refusing what would go over `thresholds` of the graphics card's memory (none by
    /// default; the tests' way to run out of it).
    fn open_within(thresholds: wgpu::MemoryBudgetThresholds) -> Option<Self> {
        // (wgpu panics as it takes back a device it could make only half of, the card being full.)
        std::panic::catch_unwind(|| Self::open_device(thresholds)).unwrap_or(None)
    }

    fn open_device(thresholds: wgpu::MemoryBudgetThresholds) -> Option<Self> {
        let instance = instance(thresholds);
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        }))
        .ok()?;
        let name = adapter.get_info().name;
        let descriptor = wgpu::DeviceDescriptor {
            label: Some("disccraft transcode"),
            required_limits: adapter.limits(),
            ..Default::default()
        };
        let (device, queue) = pollster::block_on(adapter.request_device(&descriptor)).ok()?;
        let failure = Failure::watch(&device);
        Some(Self {
            device,
            queue,
            failure,
            name,
            converters: Mutex::new(HashMap::new()),
            frames: Mutex::new(HashMap::new()),
        })
    }

    /// `rgba` (`source` wide and high, 4 bytes a pixel) scaled to `output` (both sides even) and converted by
    /// `conversion`, as one packed frame (craft-gpu-yuv's plane layout).
    ///
    /// # Errors
    ///
    /// When the sizes do not fit the picture or the device, or the device fails (from then on always).
    pub fn convert(
        &self,
        rgba: &[u8],
        source: (u32, u32),
        output: (u32, u32),
        conversion: Conversion,
    ) -> Result<Vec<u8>, String> {
        let (sw, sh) = source;
        let expected = u64::from(sw) * u64::from(sh) * 4;
        if u64::try_from(rgba.len()).ok() != Some(expected) {
            return Err(format!(
                "{} bytes for a {sw} × {sh} RGBA picture",
                rgba.len()
            ));
        }
        self.failure.check()?;
        let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.convert_on_device(rgba, source, output, conversion)
        }))
        .unwrap_or_else(|_| {
            // wgpu panics on a buffer made with its bytes in it, as the converter's are, when the card has no memory for it.
            // (The reason is told already, when it told its handlers one.)
            let error = "the graphics device could not make a buffer".to_owned();
            let _ = self.failure.0.set(error.clone());
            Err(error)
        });
        // (A picture that did not get to the device is not one.)
        self.failure.check()?;
        made
    }

    /// [`Self::convert`] of a picture that has the bytes its size says.
    fn convert_on_device(
        &self,
        rgba: &[u8],
        (sw, sh): (u32, u32),
        output: (u32, u32),
        conversion: Conversion,
    ) -> Result<Vec<u8>, String> {
        let mut converters = self
            .converters
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let converter = converters
            .entry(conversion)
            .or_insert_with(|| Converter::new(&self.device, conversion));
        let mut all_frames = self.frames.lock().unwrap_or_else(PoisonError::into_inner);
        let frames = match all_frames.entry((sw, sh, output.0, output.1, conversion)) {
            std::collections::hash_map::Entry::Occupied(made) => made.into_mut(),
            std::collections::hash_map::Entry::Vacant(place) => {
                place.insert(self.frames_for(converter, (sw, sh), output)?)
            }
        };
        let size = wgpu::Extent3d {
            width: sw,
            height: sh,
            depth_or_array_layers: 1,
        };
        self.queue.write_texture(
            frames.texture.as_image_copy(),
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(sw * 4),
                rows_per_image: Some(sh),
            },
            size,
        );
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        converter
            .draw(&mut encoder, &frames.source, &frames.planes)
            .map_err(|error| error.to_string())?;
        frames
            .planes
            .copy_to_buffer(&mut encoder, &frames.buffer, 0)
            .map_err(|error| error.to_string())?;
        let _ = self.queue.submit([encoder.finish()]);
        self.failure.check()?;
        let (sender, receiver) = std::sync::mpsc::channel();
        frames
            .buffer
            .map_async(wgpu::MapMode::Read, .., move |result| {
                let _ = sender.send(result);
            });
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|error| error.to_string())?;
        receiver
            .recv()
            .map_err(|error| error.to_string())?
            .map_err(|error| error.to_string())?;
        let mut frame = vec![0; frames.planes.layout().frame_bytes()];
        let unpacked = {
            let view = frames
                .buffer
                .get_mapped_range(..)
                .map_err(|error| error.to_string())?;
            frames.planes.layout().unpack(&view, &mut frame)
        };
        frames.buffer.unmap();
        unpacked.map_err(|error| error.to_string())?;
        Ok(frame)
    }

    /// The texture, planes and read-back buffer of one size and conversion.
    fn frames_for(
        &self,
        converter: &Converter,
        (sw, sh): (u32, u32),
        (w, h): (u32, u32),
    ) -> Result<Frames, String> {
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("disccraft transcode source"),
            size: wgpu::Extent3d {
                width: sw,
                height: sh,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let source = converter.bind(
            &self.device,
            &texture.create_view(&wgpu::TextureViewDescriptor::default()),
        );
        let planes = converter
            .planes(&self.device, w, h)
            .map_err(|error| error.to_string())?;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("disccraft transcode planes"),
            size: planes.layout().buffer_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        Ok(Frames {
            texture,
            source,
            planes,
            buffer,
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )]

    use super::*;

    /// On a machine with a graphics card: the device's conversion is craft-gpu-yuv's CPU reference of the same
    /// conversion within a code value or two, scaled down, up and at the same size (the craft-gpu-yuv crate's own
    /// tolerance), and the packed frame's size is the layout's.
    #[test]
    fn the_device_converts_as_the_reference_does() {
        let Some(gpu) = device() else {
            eprintln!("no graphics adapter: skipped");
            return;
        };
        let (sw, sh) = (96, 64);
        let rgba: Vec<u8> = (0..sw * sh)
            .flat_map(|i| {
                let (x, y) = (i % sw, i / sw);
                [
                    (x * 255 / sw) as u8,
                    (y * 255 / sh) as u8,
                    ((x ^ y) * 3) as u8,
                    255,
                ]
            })
            .collect();
        for (output, matrix) in [
            ((48, 32), Matrix::Bt601),
            ((160, 96), Matrix::Bt709),
            ((96, 64), Matrix::Bt709),
        ] {
            let conversion = Conversion::new(Format::I420, matrix, Range::Limited);
            let on_gpu = gpu.convert(&rgba, (sw, sh), output, conversion).unwrap();
            let reference =
                craft_gpu_yuv::cpu::convert(&rgba, sw, sh, conversion, output.0, output.1).unwrap();
            assert_eq!(on_gpu.len(), reference.len());
            let most = on_gpu
                .iter()
                .zip(&reference)
                .map(|(&a, &b)| a.abs_diff(b))
                .max()
                .unwrap_or(0);
            assert!(most <= 2, "{output:?}: {most}");
        }
        // A picture of the wrong size is refused.
        assert!(
            gpu.convert(
                &rgba[..100],
                (sw, sh),
                (48, 32),
                Conversion::new(Format::I420, Matrix::Bt601, Range::Limited)
            )
            .is_err()
        );
    }

    /// M6.1683: on Windows the conversion's instance has no OpenGL: no thread of wgpu's OpenGL is there while it lives (one
    /// was, which could stop DiscCraft for good as it ended: [`instance_backends`]). Unless `WGPU_BACKEND` says which.
    #[cfg(windows)]
    #[test]
    fn the_conversions_instance_has_no_opengl_on_windows() {
        let instance = instance(wgpu::MemoryBudgetThresholds::default());
        let opengl = crate::crash::thread_names_for_tests()
            .iter()
            .filter(|name| *name == "wgpu-hal WGL Instance Thread")
            .count();
        drop(instance);
        if wgpu::Backends::from_env().is_some() {
            eprintln!("WGPU_BACKEND says which: skipped");
            return;
        }
        assert_eq!(opengl, 0, "threads of wgpu's OpenGL");
        assert_eq!(
            instance_backends(wgpu::Backends::all()),
            wgpu::Backends::all().difference(wgpu::Backends::GL)
        );
    }

    /// M6.1683: a window is drawn with OpenGL on Windows only where neither Vulkan nor Direct3D 12 has a card (not with
    /// WARP, some 200 times slower), and then without Vulkan, as the windows drawn on the processor; `WGPU_BACKEND` chooses
    /// for itself, and on the other systems nothing changes. The conversion does not open beside it.
    #[test]
    fn a_window_is_drawn_with_opengl_only_where_there_is_no_other_card() {
        use wgpu::Backends;
        let all = Backends::all();
        let without = all.difference(Backends::GL);
        let (primary, gl, vulkan) = (Backends::PRIMARY, Backends::GL, Backends::VULKAN);
        let cases = [
            // (usual, WGPU_BACKEND, Windows, a card without OpenGL) → (backends, asked about the card with)
            ((all, None, true, true), (without, Some(without))),
            (
                (all, None, true, false),
                (without.difference(vulkan) | gl, Some(without)),
            ),
            ((all, Some(gl), true, true), (gl, None)),
            ((all, Some(vulkan), true, false), (vulkan, None)),
            ((all, None, false, false), (all, None)),
            ((primary, None, true, false), (primary, None)),
        ];
        for ((usual, chosen, windows, card), (backends, asked)) in cases {
            let mut seen = None;
            let got = window_choice(usual, chosen, windows, |backends| {
                seen = Some(backends);
                !card
            });
            assert_eq!(
                (got, seen),
                (backends, asked),
                "{usual:?} {chosen:?} {windows} {card}"
            );
        }
        assert_eq!(beside_opengl(without, true), without.difference(vulkan));
        assert_eq!(beside_opengl(without, false), without);
        assert!(GpuYuv::open_beside(true).is_none());
    }

    /// M6.1355: a device lost between two pictures (the driver started again) and one out of memory answer the next
    /// picture with an error, and every one after it: the transcode goes on on the processor. They ended the program
    /// (wgpu's own handler of an error nobody asked about), or the job with it.
    #[test]
    fn a_lost_device_and_one_out_of_memory_are_errors() {
        let conversion = Conversion::new(Format::I420, Matrix::Bt709, Range::Limited);
        let picture = vec![90; 64 * 48 * 4];
        let convert = |gpu: &GpuYuv, output| gpu.convert(&picture, (64, 48), output, conversion);
        let Some(gpu) = GpuYuv::open() else {
            eprintln!("no graphics adapter: skipped");
            return;
        };
        assert!(convert(&gpu, (32, 24)).is_ok());
        gpu.device.destroy();
        for output in [(32, 24), (48, 32)] {
            let error = convert(&gpu, output).unwrap_err();
            eprintln!("a lost device: {error}");
        }
        // Out of memory: wgpu may use a few hundredths of the card's memory, and refuses what would go over it before it asks
        // the card. Each size keeps a texture of 256 MB; what is refused is that, or a buffer the converter makes with its
        // bytes in it, at which wgpu panics.
        let large = vec![0; 8000 * 8000 * 4];
        for hundredths in [3, 4, 5] {
            let Some(full) = GpuYuv::open_within(wgpu::MemoryBudgetThresholds {
                for_resource_creation: Some(hundredths),
                for_device_loss: None,
            }) else {
                continue;
            };
            let refused = (0..6).find_map(|n| {
                let rows = 8000 - n;
                let picture = &large[..8000 * rows as usize * 4];
                let made = full.convert(picture, (8000, rows), (32, 24), conversion);
                made.err()
            });
            // (A card with more memory than that, or one that does not say how much is used, makes them all.)
            let Some(error) = refused else {
                eprintln!("{}: not out of memory", full.name);
                continue;
            };
            eprintln!("{hundredths} %: {error}");
            assert!(convert(&full, (32, 24)).is_err());
        }
    }
}
