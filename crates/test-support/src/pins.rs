//! M6.1564: what DiscCraft's encoders make, pinned by tests beside the version that the caches keep it under (a still
//! menu's sample, M6.1556; a DVD title's conversion; a Blu-ray title's HD encode; a motion menu): when the encoders
//! make something else and the version was not raised, a test fails and says where to raise it. Here: whether the
//! pinned numbers hold on this machine ([`encoders_pinned_here`]), the hash they are taken with ([`fnv1a`]) and the
//! movie they are made from ([`movie`]), written by hand so that no encoder or decoder of DiscCraft's makes it.

use std::path::Path;

/// The frames a second of [`movie`]: 29.97.
pub const MOVIE_RATE: (u32, u32) = (30_000, 1001);

/// Whether the pinned numbers hold here: on Windows on x86-64 with AVX2 and FMA, where they were taken. Elsewhere the
/// encoders' arithmetic may come out otherwise in its last bits, and so may what they make: the C library's `pow`,
/// `exp`, `sin` and `cos` (the MPEG-2 encoder's rate control and its DCT's table use them) are other libraries on Linux
/// and macOS, and Windows' own takes other code on a processor without FMA. M6.1564: of 2,000,000 random numbers each,
/// Windows' code without FMA gave 2 `pow`s, 2,898 `exp`s, 22,794 `cos`s and 23,272 `sin`s otherwise in the last bit (no
/// `ln`, `exp2` or `log2`), and with it turned off (`_set_FMA3_enable`) the MPEG-2 encoder made another video of every
/// pinned picture and movie, and two other still menu samples; the H.264 encoder made the same. DiscCraft's own sums
/// with AVX2 ([`std::arch`] through `pulp`, in the scaling and the deinterlacing) make what the plain ones make: with
/// them alone, every pinned number was the same. There the tests see instead that what is made is whole and the same
/// each time. `DISCCRAFT_TEST_UNPINNED` (set to anything) asks for that here too.
#[must_use]
pub fn encoders_pinned_here() -> bool {
    std::env::var_os("DISCCRAFT_TEST_UNPINNED").is_none() && pinned_machine()
}

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
fn pinned_machine() -> bool {
    std::arch::is_x86_feature_detected!("avx2") && std::arch::is_x86_feature_detected!("fma")
}

#[cfg(not(all(target_os = "windows", target_arch = "x86_64")))]
fn pinned_machine() -> bool {
    false
}

/// FNV-1a (64 bits) of `bytes`: the same in every build (the standard library's hasher may change).
#[must_use]
pub fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// Writes at `path` an AVI of `frames` pictures of `width` x `height` at [`MOVIE_RATE`], not compressed: a gradient
/// whose blue grows from frame to frame, and a square of noise that moves across it (a camera's picture has detail
/// that moves). The frames are made by the numbers alone, so the file is the same in every build. Its [`fnv1a`].
///
/// # Errors
///
/// When the file cannot be written.
pub fn movie(path: &Path, frames: u32, (width, height): (u32, u32)) -> std::io::Result<u64> {
    let side = height / 3;
    let pictures: Vec<Vec<u8>> = (0..frames)
        .map(|frame| {
            let (left, top) = (width / 6 + frame * 6, height / 3 + frame * 2);
            let mut rgb = Vec::with_capacity(rgb_bytes((width, height)));
            for y in 0..height {
                for x in 0..width {
                    let (u, v) = (x.wrapping_sub(left), y.wrapping_sub(top));
                    rgb.extend(if u < side && v < side {
                        let noise = (u.wrapping_mul(0x9E37_79B1) ^ v.wrapping_mul(0x85EB_CA77))
                            .wrapping_mul(0xC2B2_AE3D)
                            >> 24;
                        let noise = u8::try_from(noise).unwrap_or(u8::MAX);
                        [noise, 255 - noise, noise / 2]
                    } else {
                        [
                            part_of(x, width),
                            part_of(y, height),
                            u8::try_from((96 + frame * 4).min(255)).unwrap_or(u8::MAX),
                        ]
                    });
                }
            }
            rgb
        })
        .collect();
    let avi = crate::pictures::rgb_avi(&pictures, (width, height), MOVIE_RATE);
    std::fs::write(path, &avi)?;
    Ok(fnv1a(&avi))
}

/// `at` of `whole` as a level of 255.
fn part_of(at: u32, whole: u32) -> u8 {
    u8::try_from(u64::from(at) * 255 / u64::from(whole.max(1))).unwrap_or(u8::MAX)
}

/// The bytes of a picture of `width` x `height` of RGB of 8 bits.
fn rgb_bytes((width, height): (u32, u32)) -> usize {
    usize::try_from(u64::from(width) * u64::from(height) * 3).unwrap_or(0)
}
