//! M6.1671: whether the drive of an HD encode has room for the stream once more, for a pass that makes it again to keep to
//! its bit rate ([`super::later_passes`], [`super::finer_pass`]): the stream it came out as stays until the new one is
//! whole, so there are two of it for a while. The room a build asks for before it begins counts one (Not Enough Free
//! Space): a pass that the drive has no room for is not made, and the stream stays as it came out, rather than filling
//! the drive under the build's other files.

use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

/// Tells the bytes that can still be written where a path is (the platform's).
type FreeRoom = fn(&Path) -> Option<u64>;

static FREE_ROOM: OnceLock<FreeRoom> = OnceLock::new();

/// The bytes the passes made again at this moment are held to write, on any drive.
static PROMISED: AtomicU64 = AtomicU64::new(0);

/// How large a stream made again for coming out over its target is taken to come out, at least, as a share of the target:
/// a tenth over (the processor's finer decisions at the target came out 0.97 to 1.007 times it, a short one up to 1.025).
/// M6.1682: and as large as it came out before ([`room_again`]).
const AGAIN_ROOM: f64 = 1.1;

/// Who tells the room left on a drive, once for the program (the platform's). Without one, a pass made again is not held
/// back for the room.
pub fn set_free_room(free: FreeRoom) {
    let _ = FREE_ROOM.set(free);
}

/// The room a pass made again holds while it writes ([`room_again`]): let go when it ends, however it ends.
pub(super) struct Promised(u64);

impl Drop for Promised {
    fn drop(&mut self) {
        let _ = PROMISED.fetch_sub(self.0, Ordering::Relaxed);
    }
}

/// The room for the stream `es_out` of `written` bytes, over its target of `target`, made again beside it, held until it is
/// let go; `None` when the drive has less free than that stream ([`AGAIN_ROOM`] of the target, or `written` where that is
/// more) and the ones the other passes made again at this moment are held to write.
///
/// M6.1682: as large as it is, at least: a pass made again may come out no smaller (made lower at the encoder's floor: a
/// still slide of 1080p noise at 1.2 Mbit/s came out 3.26 times it, then 3.23), and is written whole before it is known.
/// The room held was a tenth over the target, a third of that one.
pub(super) fn room_again(es_out: &Path, written: u64, target: u64) -> Option<Promised> {
    room_of(es_out, room_for(written, target))
}

/// M6.1689: `bytes` held on the drive of `es_out` until they are let go; `None` when it has less free than them and the
/// ones the other passes made again at this moment are held to write ([`room_again`]).
pub(super) fn room_of(es_out: &Path, bytes: u64) -> Option<Promised> {
    let held = PROMISED.fetch_add(bytes, Ordering::Relaxed);
    let promised = Promised(bytes);
    let folder = es_out
        .parent()
        .filter(|folder| !folder.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let free = FREE_ROOM.get().and_then(|free| free(folder));
    match free {
        Some(free) if free < held.saturating_add(bytes) => None,
        _ => Some(promised),
    }
}

/// The bytes [`room_again`] holds for a stream of `written` bytes over its target of `target` (M6.1679: and what is said
/// of a stream kept over its target for want of them: [`super::room_to_make_again_bytes`]).
pub(super) fn room_for(written: u64, target: u64) -> u64 {
    // `as` saturates; a stream's bytes are far inside the range.
    ((target as f64 * AGAIN_ROOM).ceil() as u64).max(written)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::{room_again, set_free_room};
    use std::path::Path;
    use std::sync::atomic::{AtomicU64, Ordering};

    /// The room of the drive of the folders named so, as the test says; the others' is not told (nothing is held back there:
    /// the other tests of this program make passes again).
    static FREE: AtomicU64 = AtomicU64::new(0);

    fn free(folder: &Path) -> Option<u64> {
        folder
            .ends_with("room-told")
            .then(|| FREE.load(Ordering::Relaxed))
    }

    /// M6.1682: a stream made again holds room for as large as it came out, where that is more than a tenth over its target:
    /// one of 4 units over a target of 1 is not made again on a drive with 3 free, and is with 5. (It was with 3: it held
    /// 1.1.) Of one less than a tenth over, a tenth over is held. (Units of 10^14 bytes: the other tests' passes hold far
    /// less meanwhile.)
    #[test]
    fn a_stream_made_again_has_room_for_as_large_as_it_is() {
        set_free_room(free);
        let es = Path::new("room-told").join("title.h264");
        let unit = 100_000_000_000_000_u64;
        let mut found = Vec::new();
        for (room, written) in [(3, 4), (5, 4), (1, 1)] {
            FREE.store(room * unit, Ordering::Relaxed);
            found.push(room_again(&es, written * unit, unit).is_some());
        }
        // (Of one at its target: a tenth over, more than 1 and less than 1.2.)
        FREE.store(unit * 12 / 10, Ordering::Relaxed);
        found.push(room_again(&es, unit, unit).is_some());
        assert_eq!(found, [false, true, false, true]);
    }
}
