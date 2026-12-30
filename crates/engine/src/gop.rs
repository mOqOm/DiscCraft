//! Where the GOPs of an MPEG-2 video start, for placing chapters as Encore CS6 does.
//!
//! Encore puts a chapter on the first displayed frame of a GOP (docs/encore-behavior.md 7.1 and 9.9): the last GOP
//! start at or before the playhead, or the next one when a chapter is already there. Where those are is read out of the
//! file once, with what else its GOPs tell ([`disccraft_transcode::groups`]). Only streams that are used as they are
//! have GOPs to respect; an asset that is transcoded gets its GOPs from the transcode (which starts one at every
//! chapter). M6.1652: a chapter added or moved in an MPEG-1 or MPEG-2 file that is converted goes to the file's GOPs
//! all the same, as Encore's does (docs/encore-behavior.md 9.150).

use std::path::Path;
use std::sync::Arc;

pub(crate) use disccraft_transcode::Gops;
pub(crate) use disccraft_transcode::read_groups_ahead as prefetch;

/// GOP starts of the files scanned so far. Every session of the process shares them: a file is scanned once, by the
/// thread that asks first or ahead of time ([`prefetch`]), and remembered on disk with its other facts (M6.668), so a
/// session opened later does not read the file through again.
#[derive(Default)]
pub(crate) struct GopCache;

impl GopCache {
    /// The display frame each GOP of the MPEG-2 video at `path` starts on, in order (an elementary stream, or the
    /// video of a program stream), or `None` when the file is neither (or cannot be read). When the file is being
    /// scanned ahead ([`prefetch`]), waits for that scan instead of reading the file a second time.
    #[allow(clippy::unused_self)]
    pub(crate) fn starts(&mut self, path: &Path) -> Option<Arc<Gops>> {
        disccraft_transcode::groups(path).map(|groups| Arc::clone(&groups.gops))
    }
}

/// The frame a chapter asked for at `frame` goes to: the last GOP start at or before it, or — when a chapter
/// already sits there (`taken`) — the next GOP start. `None` when no GOP start is free.
pub(crate) fn chapter_frame(
    starts: &[i64],
    frame: i64,
    taken: impl Fn(i64) -> bool,
) -> Option<i64> {
    let after = starts.partition_point(|start| *start <= frame);
    let at = after
        .checked_sub(1)
        .and_then(|index| starts.get(index).copied());
    match at {
        Some(start) if !taken(start) => Some(start),
        _ => starts.get(after).copied().filter(|start| !taken(*start)),
    }
}

/// M6.1323: the frame a chapter goes to that a clip of MPEG-2 used as it is came under (one in an empty stretch, or past the
/// end): the nearest GOP start, the earlier one when both are as near, as Encore CS6's build puts such a chapter (and writes
/// it back into its project), or the other one beside it when that one is taken. Only one between `bounds` (the chapters
/// before and after it, so that the chapters keep their order). `None` when neither is free.
pub(crate) fn nearest_chapter_frame(
    starts: &[i64],
    frame: i64,
    (after, before): (i64, i64),
    taken: impl Fn(i64) -> bool,
) -> Option<i64> {
    let later = starts.partition_point(|start| *start <= frame);
    let earlier = later.checked_sub(1).and_then(|index| starts.get(index));
    [earlier, starts.get(later)]
        .into_iter()
        .flatten()
        .copied()
        .filter(|start| *start > after && *start < before && !taken(*start))
        .min_by_key(|start| (start.abs_diff(frame), *start))
}

/// M6.1652: the frame a chapter moved to `frame` goes to, as Encore CS6 puts one dragged by its marker or given a time
/// in the In of its Properties (docs/encore-behavior.md 9.150): the nearest GOP start, the earlier one when both are as
/// near. `None` when a chapter is already there (`taken`): Encore leaves the chapter where it was.
pub(crate) fn moved_chapter_frame(
    starts: &[i64],
    frame: i64,
    taken: impl Fn(i64) -> bool,
) -> Option<i64> {
    nearest_chapter_frame(starts, frame, (i64::MIN, i64::MAX), |_| false)
        .filter(|start| !taken(*start))
}

#[cfg(test)]
mod tests {
    use super::{chapter_frame, moved_chapter_frame, nearest_chapter_frame};

    /// M6.1323: as Encore CS6's build moved chapters left between two GOPs of a clip used as it is (GOPs every 13 frames):
    /// frame 9 to 13, frame 54 to 52.
    #[test]
    fn a_chapter_a_clip_came_under_goes_to_the_nearest_gop() {
        let starts: Vec<i64> = (0..10).map(|gop| gop * 13).collect();
        let free = |_: i64| false;
        let open = (i64::MIN, i64::MAX);
        assert_eq!(nearest_chapter_frame(&starts, 9, open, free), Some(13));
        assert_eq!(nearest_chapter_frame(&starts, 54, open, free), Some(52));
        assert_eq!(nearest_chapter_frame(&starts, 26, open, free), Some(26));
        // As near to both: the earlier one.
        let even: Vec<i64> = vec![0, 12, 24];
        assert_eq!(nearest_chapter_frame(&even, 6, open, free), Some(0));
        // The nearest is taken, or past the next chapter: the other one.
        assert_eq!(
            nearest_chapter_frame(&starts, 9, open, |frame| frame == 13),
            Some(0)
        );
        assert_eq!(
            nearest_chapter_frame(&starts, 9, (i64::MIN, 11), free),
            Some(0)
        );
        assert_eq!(
            nearest_chapter_frame(&starts, 9, (0, i64::MAX), free),
            Some(13)
        );
        // Neither: nowhere.
        assert_eq!(nearest_chapter_frame(&starts, 9, (0, 12), free), None);
        assert_eq!(nearest_chapter_frame(&[], 9, open, free), None);
    }

    /// M6.1652: as Encore CS6 put chapters moved by their markers and by the In of their Properties (GOPs every 13
    /// frames, 9.150): frame 245 to 247, 240 to 234, 192 to 195; none when another chapter is on the nearest one.
    #[test]
    fn a_moved_chapter_goes_to_the_nearest_gop_if_it_is_free() {
        let starts: Vec<i64> = (0..30).map(|gop| gop * 13).collect();
        let free = |_: i64| false;
        assert_eq!(moved_chapter_frame(&starts, 245, free), Some(247));
        assert_eq!(moved_chapter_frame(&starts, 240, free), Some(234));
        assert_eq!(moved_chapter_frame(&starts, 192, free), Some(195));
        assert_eq!(moved_chapter_frame(&starts, 153, free), Some(156));
        assert_eq!(moved_chapter_frame(&starts, 234, free), Some(234));
        // As near to both: the earlier one.
        assert_eq!(moved_chapter_frame(&[0, 12, 24], 6, free), Some(0));
        // The nearest is taken: it stays (not the other one beside it).
        assert_eq!(
            moved_chapter_frame(&starts, 245, |frame| frame == 247),
            None
        );
        assert_eq!(moved_chapter_frame(&[], 9, free), None);
    }

    #[test]
    fn a_chapter_goes_to_the_gop_before_it_or_the_next_free_one() {
        // NTSC clip with a GOP every 13 frames, as measured in Encore CS6.
        let starts: Vec<i64> = (0..10).map(|gop| gop * 13).collect();
        let free = |_: i64| false;
        assert_eq!(chapter_frame(&starts, 13, free), Some(13));
        assert_eq!(chapter_frame(&starts, 25, free), Some(13));
        assert_eq!(chapter_frame(&starts, 26, free), Some(26));
        // The GOP before is taken (the first chapter sits on frame 0): the next one.
        assert_eq!(chapter_frame(&starts, 5, |frame| frame == 0), Some(13));
        assert_eq!(chapter_frame(&starts, 30, |frame| frame == 26), Some(39));
        // Both taken, or past the last GOP with it taken: nowhere.
        assert_eq!(
            chapter_frame(&starts, 30, |frame| frame == 26 || frame == 39),
            None
        );
        assert_eq!(chapter_frame(&starts, 500, |frame| frame == 117), None);
        assert_eq!(chapter_frame(&starts, 500, free), Some(117));
    }
}
