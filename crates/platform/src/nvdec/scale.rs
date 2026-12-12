//! M12.69 / M12.70: pictures scaled on the card by DiscCraft's own kernels (`scale.ptx`) with the arithmetic of the
//! processor's path (`scale_plane_filtered`, crates/transcode/src/resample.rs), so the pictures are the same to the
//! bit: the moments of an interlaced picture's fields ([`super::moments`]) and the pictures of a progressive source.
//! The decoder's own scaler, which took the progressive ones before, came out some three VMAF points behind it
//! (docs/adr/0002-gpu-conversion.md).

use std::ffi::c_void;

use super::{GpuScale, GpuTaps, field_rows};
use crate::cuda::imp::Context;

/// The kernels' PTX, compiled by the driver when loaded.
const SCALE_PTX: &str = include_str!("scale.ptx");
/// The threads of a block of the kernels (x and y).
const BLOCK: u32 = 16;
/// The rows of the scaled samples are this many bytes apart, rounded up from their width.
const PITCH_ALIGN: u32 = 256;

/// An axis's taps in device memory: each output sample's first source sample, its weights, how many a sample.
#[derive(Clone, Copy)]
struct Axis {
    firsts: u64,
    weights: u64,
    count: u32,
}

/// The frames a picture goes into: the pictures' place there (left, top, width, height), the frame's bytes a row and
/// its rows (the chroma after them).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Frames {
    pub(super) area: [u32; 4],
    pub(super) pitch: u32,
    pub(super) rows: u32,
}

impl Frames {
    /// Where the pictures' luma or their `chroma` starts in the frame at `to`.
    pub(super) fn place(&self, to: u64, chroma: bool) -> Plane {
        let [x, y, _, _] = self.area;
        let above = if chroma {
            self.rows.saturating_add(y / 2)
        } else {
            y
        };
        let offset = u64::from(above)
            .saturating_mul(u64::from(self.pitch))
            .saturating_add(u64::from(x));
        (to.saturating_add(offset), self.pitch)
    }
}

/// A plane in device memory: its address and its bytes a row.
pub(super) type Plane = (u64, u32);

/// What scales the source's pictures into their place in a frame.
pub(super) struct Scaler {
    module: *mut c_void,
    /// The kernels `scale_across` and `scale_down`.
    kernels: [*mut c_void; 2],
    /// The size of the pictures scaled.
    shown: (u32, u32),
    frames: Frames,
    /// The taps of the luma across and down and of the chroma across and down.
    axes: [Axis; 4],
    /// The planes scaled across, one at a time.
    across: Plane,
    /// All the device memory, freed by [`Scaler::close`].
    made: Vec<u64>,
}

impl Scaler {
    /// Loads the kernels and the taps (the context current): pictures `shown` large into the place `frames` gives
    /// them.
    pub(super) fn open(
        context: &Context,
        wanted: &GpuScale,
        shown: (u32, u32),
        frames: Frames,
    ) -> Result<Self, String> {
        let [_, _, width, height] = frames.area;
        wanted.check(shown, (width, height))?;
        let ptx = std::ffi::CString::new(SCALE_PTX)
            .map_err(|_| "GPU transcode: the kernels' text".to_string())?;
        let none = Axis {
            firsts: 0,
            weights: 0,
            count: 0,
        };
        let mut scaler = Self {
            module: context.load(&ptx)?,
            kernels: [std::ptr::null_mut(); 2],
            shown,
            frames,
            axes: [none; 4],
            across: (0, 0),
            made: Vec::new(),
        };
        match scaler.load(context, wanted) {
            Ok(()) => Ok(scaler),
            Err(error) => {
                scaler.close(context);
                Err(error)
            }
        }
    }

    /// The module's kernels, the taps in device memory and the memory between the two passes.
    fn load(&mut self, context: &Context, wanted: &GpuScale) -> Result<(), String> {
        self.kernels = [
            context.function(self.module, c"scale_across")?,
            context.function(self.module, c"scale_down")?,
        ];
        let [luma_across, luma_down] = &wanted.luma;
        let [chroma_across, chroma_down] = &wanted.chroma;
        self.axes = [
            self.axis(context, luma_across)?,
            self.axis(context, luma_down)?,
            self.axis(context, chroma_across)?,
            self.axis(context, chroma_down)?,
        ];
        // The across pass's 32-bit samples of one plane at a time (the luma's rows are the most).
        let [_, _, width, _] = self.frames.area;
        let pitch = width
            .saturating_mul(4)
            .div_ceil(PITCH_ALIGN)
            .saturating_mul(PITCH_ALIGN);
        let bytes = u64::from(pitch).saturating_mul(u64::from(self.shown.1));
        let across = context.alloc(usize::try_from(bytes).unwrap_or(usize::MAX))?;
        self.made.push(across);
        self.across = (across, pitch);
        Ok(())
    }

    /// One axis's taps copied into device memory.
    fn axis(&mut self, context: &Context, taps: &GpuTaps) -> Result<Axis, String> {
        let firsts: Vec<u8> = taps.first.iter().flat_map(|at| at.to_le_bytes()).collect();
        let weights: Vec<u8> = taps
            .weights
            .iter()
            .flat_map(|weight| weight.to_le_bytes())
            .collect();
        let mut upload = |bytes: &[u8]| {
            let to = context.alloc(bytes.len())?;
            self.made.push(to);
            context.upload(to, bytes)?;
            Ok::<_, String>(to)
        };
        Ok(Axis {
            firsts: upload(&firsts)?,
            weights: upload(&weights)?,
            count: taps.count,
        })
    }

    /// Scales the picture at `from` (NV12 of the size shown, its chroma after its luma's rows) into its place in the
    /// frame at `to`: the whole picture, or only the lines of the frame that belong to one field (`field`, its
    /// [`super::field_parity`]). The kernels run on the card in the order given.
    pub(super) fn picture(
        &self,
        context: &Context,
        (from, from_pitch): Plane,
        to: u64,
        field: Option<u32>,
    ) -> Result<(), String> {
        let [_, y, width, height] = self.frames.area;
        let [luma_across, luma_down, chroma_across, chroma_down] = self.axes;
        let chroma_from =
            from.saturating_add(u64::from(from_pitch).saturating_mul(u64::from(self.shown.1)));
        for (chroma, from, rows, (top, height), (across, down)) in [
            (
                false,
                from,
                self.shown.1,
                (y, height),
                (luma_across, luma_down),
            ),
            (
                true,
                chroma_from,
                self.shown.1 / 2,
                (y / 2, height / 2),
                (chroma_across, chroma_down),
            ),
        ] {
            self.scale_across(context, (from, from_pitch), (width, rows), chroma, across)?;
            // A 4:2:0 frame's chroma lines alternate between the fields as its luma's do, from the frame's top.
            let (first_row, step, made) = match field {
                Some(parity) => {
                    let first_row = parity.wrapping_add(top) % 2;
                    (first_row, 2, field_rows(height, first_row))
                }
                None => (0, 1, height),
            };
            let place = self.frames.place(to, chroma);
            self.scale_down(context, place, (width, made), (first_row, step), down)?;
        }
        Ok(())
    }

    /// Runs `scale_across` for a plane of `rows` rows at `from` into [`Scaler::across`], `width` bytes wide.
    fn scale_across(
        &self,
        context: &Context,
        (mut from, mut from_pitch): Plane,
        (mut width, mut rows): (u32, u32),
        pairs: bool,
        mut axis: Axis,
    ) -> Result<(), String> {
        let (mut to, mut to_pitch) = self.across;
        let mut pair = u32::from(pairs);
        let mut arguments: [*mut c_void; 10] = [
            (&raw mut to).cast(),
            (&raw mut to_pitch).cast(),
            (&raw mut from).cast(),
            (&raw mut from_pitch).cast(),
            (&raw mut width).cast(),
            (&raw mut rows).cast(),
            (&raw mut pair).cast(),
            (&raw mut axis.firsts).cast(),
            (&raw mut axis.weights).cast(),
            (&raw mut axis.count).cast(),
        ];
        // SAFETY: `scale_across` takes exactly (u64, u32, u64, u32, u32 x 3, u64 x 2, u32), as these values are. Its
        // threads inside `width` x `rows` write one 32-bit word each of `self.across` (`width` words a row, the
        // luma's rows at most) and read the picture's plane at the taps' samples, which `GpuScale::check` found
        // inside it, and the taps of `width` (or half as many pairs') samples, uploaded whole.
        unsafe { context.launch(self.kernels[0], blocks(width, rows), &mut arguments) }
    }

    /// Runs `scale_down` from [`Scaler::across`] into the plane at `to`: `rows` rows of `width` bytes, every `step`th
    /// from `first_row`.
    fn scale_down(
        &self,
        context: &Context,
        (mut to, mut to_pitch): Plane,
        (mut width, mut rows): (u32, u32),
        (mut first_row, mut step): (u32, u32),
        mut axis: Axis,
    ) -> Result<(), String> {
        let (mut from, mut from_pitch) = self.across;
        let mut arguments: [*mut c_void; 11] = [
            (&raw mut to).cast(),
            (&raw mut to_pitch).cast(),
            (&raw mut from).cast(),
            (&raw mut from_pitch).cast(),
            (&raw mut width).cast(),
            (&raw mut rows).cast(),
            (&raw mut first_row).cast(),
            (&raw mut step).cast(),
            (&raw mut axis.firsts).cast(),
            (&raw mut axis.weights).cast(),
            (&raw mut axis.count).cast(),
        ];
        // SAFETY: `scale_down` takes exactly (u64, u32, u64, u32, u32 x 4, u64 x 2, u32), as these values are. Its
        // threads inside `width` x `rows` write one byte each of the pictures' area of a frame buffer (the rows
        // `first_row + step x` are below the area's height, `field_rows`), and read `self.across` at the taps' rows,
        // which `GpuScale::check` found inside it, and the taps of the area's rows, uploaded whole.
        unsafe { context.launch(self.kernels[1], blocks(width, rows), &mut arguments) }
    }

    /// Frees the device memory and the kernels (the context current, its work done).
    pub(super) fn close(self, context: &Context) {
        for memory in self.made {
            context.free(memory);
        }
        context.unload(self.module);
    }
}

/// The blocks of threads that cover `width` x `height`, and a block's threads.
pub(super) fn blocks(width: u32, height: u32) -> ((u32, u32), (u32, u32)) {
    (
        (width.div_ceil(BLOCK), height.div_ceil(BLOCK)),
        (BLOCK, BLOCK),
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
pub(super) mod tests {
    use super::{Frames, Scaler};
    use crate::cuda::imp::Context;
    use disccraft_transcode::hd::{GpuScale, reference_picture};

    /// A picture's Y', Cb and Cr planes.
    pub(in crate::nvdec) type Planes = [Vec<u8>; 3];

    /// Frame `index` of an interlaced source of `size`: a grain that stays, one that moves (each field its own moment)
    /// and one new each frame, side by side, over the whole range of a byte (the estimates and the scaler reach their
    /// limits).
    pub(in crate::nvdec) fn woven(size: (usize, usize), index: usize) -> Planes {
        let hash = |x: usize, y: usize, z: usize| {
            let mut value = (x as u64)
                .wrapping_mul(0x9E37_79B9_7F4A_7C15)
                .wrapping_add((y as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F))
                .wrapping_add((z as u64).wrapping_mul(0x1656_67B1_9E37_79F9));
            value ^= value >> 29;
            value = value.wrapping_mul(0xBF58_476D_1CE4_E5B9);
            (value >> 40) as u8
        };
        let plane = |(width, height): (usize, usize), seed: usize| {
            let mut out = Vec::with_capacity(width * height);
            for y in 0..height {
                let moment = 2 * index + y % 2;
                for x in 0..width {
                    out.push(match 4 * x / width {
                        0 => hash(x, y, seed),
                        1 => hash((x + 3 * moment) / 5, y / 4, seed),
                        2 => {
                            (128.0 + 100.0 * ((x + 2 * moment) as f64 / 7.0 + y as f64 / 3.0).sin())
                                as u8
                        }
                        _ => hash(x, y, seed + 7 * index + 1),
                    });
                }
            }
            out
        };
        let half = (size.0 / 2, size.1 / 2);
        [plane(size, 1), plane(half, 2), plane(half, 3)]
    }

    /// `planes` as NV12 of `pitch` bytes a row.
    pub(in crate::nvdec) fn nv12(
        planes: &Planes,
        (width, height): (usize, usize),
        pitch: usize,
    ) -> Vec<u8> {
        let [y, u, v] = planes;
        let mut out = vec![0x55; pitch * height * 3 / 2];
        for row in 0..height {
            out[row * pitch..row * pitch + width]
                .copy_from_slice(&y[row * width..(row + 1) * width]);
        }
        for row in 0..height / 2 {
            for x in 0..width / 2 {
                let at = (height + row) * pitch + 2 * x;
                out[at] = u[row * width / 2 + x];
                out[at + 1] = v[row * width / 2 + x];
            }
        }
        out
    }

    /// Whether the frame `given` (NV12, `width` samples shown a row) has in its area the samples of `planes` (by the
    /// frame's line: its luma's or its chroma's), and `around` (luma, chroma) elsewhere.
    pub(in crate::nvdec) fn same<'a>(
        given: &[u8],
        frames: Frames,
        (width, around): (u32, [u8; 2]),
        planes: impl Fn(usize) -> &'a Planes,
    ) {
        let [left, top, columns, rows] = frames.area.map(|value| value as usize);
        let (pitch, lines) = (frames.pitch as usize, frames.rows as usize);
        for line in 0..lines {
            for x in 0..width as usize {
                let inside =
                    (left..left + columns).contains(&x) && (top..top + rows).contains(&line);
                let wanted = if inside {
                    planes(line)[0][(line - top) * columns + x - left]
                } else {
                    around[0]
                };
                assert_eq!(given[line * pitch + x], wanted, "luma {x}, {line}");
            }
        }
        for line in 0..lines / 2 {
            for x in 0..width as usize {
                let inside = (left..left + columns).contains(&x)
                    && (top / 2..(top + rows) / 2).contains(&line);
                let wanted = if inside {
                    let plane = &planes(line)[1 + (x - left) % 2];
                    plane[(line - top / 2) * (columns / 2) + (x - left) / 2]
                } else {
                    around[1]
                };
                assert_eq!(
                    given[(lines + line) * pitch + x],
                    wanted,
                    "chroma {x}, {line}"
                );
            }
        }
    }

    /// M12.70: the card's pictures of another size are the processor's path's to the bit: made smaller (by less than
    /// half, by half, by more), larger, narrower only (fields that stay apart, M12.60), with bands around them; the
    /// rest of the frame as it was. Nothing without an NVIDIA card.
    #[test]
    fn the_cards_scaler_is_the_processors() {
        let Ok(context) = Context::create() else {
            eprintln!("skipped: no NVIDIA card");
            return;
        };
        let size = |value: u32| value as usize;
        type Shape = ((u32, u32), [u32; 4], (u32, u32), bool);
        let shapes: [Shape; 8] = [
            // 1080p to 720p's scale, and 4K to 1080p's and to 720p's (by more than half: the sharper filter).
            ((480, 270), [0, 0, 320, 180], (320, 180), false),
            ((640, 360), [0, 0, 320, 180], (320, 180), false),
            ((960, 540), [0, 0, 320, 180], (320, 180), false),
            // Other shapes: bands above and below, beside.
            ((640, 266), [0, 24, 320, 132], (320, 180), false),
            ((480, 360), [40, 0, 240, 180], (320, 180), false),
            // Made larger, and one way each.
            ((320, 180), [0, 0, 480, 270], (480, 270), false),
            ((320, 240), [60, 0, 360, 200], (480, 200), false),
            // Fields that stay apart: 1440 x 1080 to 1920 x 1080, its lines kept.
            ((360, 270), [0, 0, 480, 270], (480, 270), true),
        ];
        for (shown, area, frame, fields) in shapes {
            let frames = Frames {
                area,
                pitch: frame.0.div_ceil(256) * 256,
                rows: frame.1,
            };
            let wanted = GpuScale::new(shown, (area[2], area[3]), fields).unwrap();
            let wanted = crate::hw_video::scale_of(&wanted);
            let scaler = Scaler::open(&context, &wanted, shown, frames).unwrap();
            let source = woven((size(shown.0), size(shown.1)), 1);
            let pitch = shown.0.div_ceil(64) * 64 + 64;
            let bytes = nv12(&source, (size(shown.0), size(shown.1)), size(pitch));
            let surface = context.alloc(bytes.len()).unwrap();
            context.upload(surface, &bytes).unwrap();
            let blank = vec![0xAA; size(frames.pitch) * size(frame.1) * 3 / 2];
            let out = context.alloc(blank.len()).unwrap();
            context.upload(out, &blank).unwrap();
            scaler
                .picture(&context, (surface, pitch), out, None)
                .unwrap();
            let given = context.download(out, blank.len()).unwrap();
            let reference = reference_picture(
                source.each_ref().map(Vec::as_slice),
                (size(shown.0), size(shown.1)),
                (size(area[2]), size(area[3])),
                fields,
            )
            .unwrap();
            same(&given, frames, (frame.0, [0xAA; 2]), |_| &reference);
            context.synchronize().unwrap();
            context.free(surface);
            context.free(out);
            scaler.close(&context);
        }
        context.pop();
    }

    /// M12.69: taps that are not the pictures' sizes, or that reach past them, are refused (the kernels read where the
    /// taps say).
    #[test]
    fn taps_of_other_sizes_are_refused() {
        let wanted = GpuScale::new((64, 48), (32, 24), false).unwrap();
        let good = crate::hw_video::scale_of(&wanted);
        assert!(good.check((64, 48), (32, 24)).is_ok());
        assert!(good.check((64, 48), (32, 26)).is_err());
        assert!(good.check((62, 48), (32, 24)).is_err());
        assert!(good.check((64, 46), (32, 24)).is_err());
        assert!(good.check((0, 0), (0, 0)).is_err());
        let mut past = good.clone();
        past.luma[0].first[3] = 64;
        assert!(past.check((64, 48), (32, 24)).is_err());
        past.luma[0].first[3] = u32::MAX;
        assert!(past.check((64, 48), (32, 24)).is_err());
        let mut short = good.clone();
        short.chroma[1].weights.pop();
        assert!(short.check((64, 48), (32, 24)).is_err());
        let mut none = good;
        none.luma[1].count = 0;
        assert!(none.check((64, 48), (32, 24)).is_err());
    }
}
