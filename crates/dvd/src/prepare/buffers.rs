//! M6.1334: video that a Blu-ray title would take as it is but for the buffer its own headers ask a decoder for, more than
//! their level allows ([`crate::buffer_over_level`]: MPEG-2's `vbv_buffer_size`, H.264's HRD parameters). It is converted,
//! as Encore CS6 converts such MPEG-2 (1440 x 1080 and 1280 x 720 of High-1440 with a buffer of 9.01 Mbit,
//! docs/encore-behavior.md 9.81), and as any other video that does not fit is: a player need not play it, and the disc's
//! own check (`check-disc --streams`) says so. It went on the disc as it was. Where the project keeps its source's video
//! (Keep Source Video), it goes on as it is and is told of ([`bd_big_buffers`]).
//!
//! M6.1343: so is H.264 within its level that asks for more than a Blu-ray's 40 Mbit/s or 30 Mbit of buffer (the same
//! check's error): graphics cards' exports ask for a buffer of two seconds at their rate (NVIDIA's at 20 Mbit/s and more,
//! 40 Mbit). Cameras' AVCHD (Encore's sample clips: 20.9 Mbit/s and 16.7 Mbit), x264's Blu-ray settings (40 Mbit/s and
//! 30 Mbit) and Windows' own encoder (none) ask for no more.
//!
//! M6.1349: such H.264 that needs no more than a player has, though it asks for more, goes on as it is with DiscCraft's own
//! HRD parameters and messages ([`crate::hrd_rewritten`]): most graphics cards' exports.
//!
//! M6.1361: and so is H.264 that would not play right otherwise ([`crate::h264_misfit`]): a decoder keeps more of its frames
//! than it says or its level allows, or its own messages say times it cannot be decoded at and DiscCraft cannot write its
//! own. All that decides whether such video goes on as it is asks [`bd_player_misfit_in`] (the estimate, the transcode
//! status and its reason, the check, the build).

use super::{BdMisfit, asset_goes_as_is, played_parts};
use crate::{BdBuffer, BdVideoFormat, H264Misfit};
use disccraft_project::{AssetId, AssetKind, DiscKind, Project};
use std::path::Path;

/// M6.1334: what the video at `path` asks a decoder for, more than its level allows (M6.1343: or a Blu-ray's H.264 may
/// ask for), which has it converted for a Blu-ray rather than going on as it is. `None` when it asks no more, on a DVD, or
/// where the project keeps its source's video (Keep Source Video): it goes on as it is then, and is told of
/// ([`bd_big_buffers`]). M6.1349: and H.264 that needs no more than a player has, which goes on as it is with DiscCraft's
/// HRD ([`crate::hrd_rewritten`], in the format its titles are made in: `BdVideoFormat::of_file`).
#[must_use]
pub fn bd_big_buffer(project: &Project, path: &Path) -> Option<BdBuffer> {
    bd_big_buffer_in(project, path, BdVideoFormat::of_file(project, path))
}

/// M6.1349: [`bd_big_buffer`] on a title of `format` (`None`: an SD one).
#[must_use]
pub fn bd_big_buffer_in(
    project: &Project,
    path: &Path,
    format: Option<BdVideoFormat>,
) -> Option<BdBuffer> {
    if project.settings.kind != DiscKind::BluRay || project.settings.bd_source_video_only {
        return None;
    }
    let buffer = crate::buffer_over_level(path)?;
    let told = format.is_some_and(|format| crate::hrd_rewritten(path, format));
    (!told).then_some(buffer)
}

/// M6.1361: why the video at `path` is converted for a Blu-ray title of `format` (`None`: an SD one) that takes it as it is
/// otherwise, so that a player plays it right: its headers ask a decoder for more than its level allows or than a Blu-ray
/// player has ([`bd_big_buffer_in`]), or it is H.264 of which a decoder keeps more frames than it says or its level allows,
/// or whose own messages say times it cannot be decoded at ([`crate::h264_misfit`]). `None` when it plays right as it is,
/// on a DVD, and where the project keeps its source's video (Keep Source Video): it goes on as it is then, and is told of
/// ([`bd_player_misfits`]).
#[must_use]
pub fn bd_player_misfit_in(
    project: &Project,
    path: &Path,
    format: Option<BdVideoFormat>,
) -> Option<BdMisfit> {
    if project.settings.kind != DiscKind::BluRay || project.settings.bd_source_video_only {
        return None;
    }
    player_misfit(path, format, false)
}

/// M6.1361: [`bd_player_misfit_in`] in the format its titles are made in (`BdVideoFormat::of_file`).
#[must_use]
pub fn bd_player_misfit(project: &Project, path: &Path) -> Option<BdMisfit> {
    bd_player_misfit_in(project, path, BdVideoFormat::of_file(project, path))
}

/// [`bd_player_misfit_in`] whatever the project keeps; with `gaps`, and H.264 with pictures missing that its own messages
/// do not say, which goes on as it is all the same ([`H264Misfit::Gaps`], M6.1398), as [`BdMisfit::Times`].
fn player_misfit(path: &Path, format: Option<BdVideoFormat>, gaps: bool) -> Option<BdMisfit> {
    if let Some(buffer) = crate::buffer_over_level(path) {
        let told = format.is_some_and(|format| crate::hrd_rewritten(path, format));
        return (!told).then_some(BdMisfit::Buffer(buffer));
    }
    match crate::h264_misfit(path, format?)? {
        H264Misfit::Frames { kept, room } => Some(BdMisfit::Frames { kept, room }),
        H264Misfit::Times => Some(BdMisfit::Times),
        H264Misfit::Gaps => gaps.then_some(BdMisfit::Times),
    }
}

/// M6.1334: the videos that `project`'s titles have on a Blu-ray as they are, though their headers ask a decoder for more than
/// their level allows (only where the project keeps its source's video: they are converted otherwise). M6.1349: not H.264
/// that needs no more than a player has (its headers are written anew, [`crate::hrd_rewritten`]). M6.1361: and H.264 that
/// would not play right otherwise ([`bd_player_misfit_in`]). M6.1398: and H.264 with pictures missing that its own messages do
/// not say, whose headers DiscCraft cannot write anew, also where the project does not keep its source's video (it goes on
/// as it is then too: [`H264Misfit::Gaps`]).
#[must_use]
pub fn bd_player_misfits(project: &Project) -> Vec<(AssetId, BdMisfit)> {
    if project.settings.kind != DiscKind::BluRay {
        return Vec::new();
    }
    let videos = project.assets.values();
    let videos = videos.filter(|asset| asset.kind == AssetKind::Video);
    let misfits = videos.filter_map(|asset| {
        let path = asset.media_file();
        // (The file is not looked into when no title plays it.)
        if played_parts(project, &path).is_empty() || !asset_goes_as_is(project, asset.id) {
            return None;
        }
        let misfit = player_misfit(&path, BdVideoFormat::of_file(project, &path), true)?;
        Some((asset.id, misfit))
    });
    misfits.collect()
}
