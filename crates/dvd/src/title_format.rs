//! M6.1321: the Blu-ray format each title is made in. On a Blu-ray whose titles are SD, Encore CS6 keeps video of a
//! Blu-ray HD size HD ([`BdVideo::of_source`], docs/encore-behavior.md 9.81): its titles are made in that HD format, in the
//! disc's codec, beside the SD titles, and the menus stay SD. M6.1326: on an HD Blu-ray too, as Encore CS6 has it: video of
//! an HD format's size and rate is made in that format (1080p25 on a 1080i 29.97 disc as 1080i25, 720p50 as 720p50).
//! M6.1414: and other video in the nearest one, by its size and then by its rate (720p25 there as 1080i25, 1600 x 900 at
//! 23.976 as 1080p23.976), SD video in SD on an HD disc too (720 x 480 as 480i, 720 x 576 as 576i), and what is left in the
//! disc's (or the asset's own, chosen in Transcode Settings). Everything that asks which format a title is in (the build,
//! the check, the transcode status, the estimate, the preview) asks here, so they agree.
//!
//! The answer comes from what the video file is (its frame size and rate, read once and remembered with the file: a
//! changed file is read again) and from the project's settings as they are when asked, so it follows both.

use std::collections::HashMap;
use std::path::Path;

use disccraft_project::{AssetId, AssetKind, BdCodec, BdVideo, DiscKind, Project, Timeline};

use crate::project_look::remembered;

/// The format the video at `path` is made in on a Blu-ray of `project` where that is not the disc's own
/// ([`BdVideo::of_source`]); `None` when it is, or the file cannot be read.
fn format_of(project: &Project, path: &Path) -> Option<BdVideo> {
    let found = remembered(project, "title format", path, || {
        let probe = disccraft_transcode::probe_video(path).ok()?;
        Some((probe.width, probe.height, probe.fps))
    })?;
    let (width, height, fps) = found;
    project
        .settings
        .bd_video
        .of_source((width, height), fps, project.settings.standard)
}

/// Whether `project` is a Blu-ray whose titles are SD ([`BdVideo::Sd`]): the one where a video may still be HD.
fn sd_blu_ray(project: &Project) -> bool {
    project.settings.kind == DiscKind::BluRay && project.settings.bd_video.is_sd()
}

/// The format of its own video asset `asset` is made in on a Blu-ray ([`source_bd_video`]), where nothing else decides it:
/// `None` on an HD Blu-ray for an asset with a format of its own (M6.325, Transcode Settings), and as [`source_bd_video`]
/// says.
fn own_format(project: &Project, asset: AssetId) -> Option<BdVideo> {
    format_of_its_own(
        project,
        asset,
        |id| file_format(project, id),
        |id| clips_behind(project, id),
    )
}

/// The format of its own video asset `asset` is made in on a Blu-ray of `project`, as [`asset_bd_video`] has it before
/// anything of the project's: `None` where the asset's own choice or the project's decides it. `of_file` answers what the
/// file of an asset gives alone ([`known_file_format`]) and `behind` the assets of the clips behind it in the titles it
/// starts ([`titles_clips_behind`]): the window, which keeps both, asks here too (M6.1412), so that it and the build agree.
#[must_use]
pub fn format_of_its_own(
    project: &Project,
    asset: AssetId,
    of_file: impl Fn(AssetId) -> Option<BdVideo>,
    behind: impl FnOnce(AssetId) -> Vec<AssetId>,
) -> Option<BdVideo> {
    let own = project.assets.get(&asset)?.bluray_video;
    if !project.settings.bd_video.is_sd() && own.is_some_and(|video| video.hd().is_some()) {
        return None;
    }
    format_by_file(project, asset, of_file, behind)
}

/// [`source_bd_video`] with `of_file` and `behind` as [`format_of_its_own`] has them.
fn format_by_file(
    project: &Project,
    asset: AssetId,
    of_file: impl Fn(AssetId) -> Option<BdVideo>,
    behind: impl FnOnce(AssetId) -> Vec<AssetId>,
) -> Option<BdVideo> {
    if project.settings.kind != DiscKind::BluRay {
        return None;
    }
    let found = project.assets.get(&asset)?;
    if found.kind != AssetKind::Video || found.located(DiscKind::BluRay).is_some() {
        return None;
    }
    let format = of_file(asset)?;
    // (Only an SD one of an HD disc asks what else is in its titles.)
    let mixed = format.is_sd()
        && !project.settings.bd_video.is_sd()
        && behind(asset)
            .into_iter()
            .any(|other| of_file(other) != Some(format));
    (!mixed).then_some(format)
}

/// What the file of video asset `asset` gives alone ([`BdVideo::of_source`]): `None` for an asset that is not a video, one
/// made in the disc's format, and one that cannot be read.
fn file_format(project: &Project, asset: AssetId) -> Option<BdVideo> {
    let found = project.assets.get(&asset)?;
    (found.kind == AssetKind::Video)
        .then(|| format_of(project, &found.media_file()))
        .flatten()
}

/// M6.1412: [`file_format`] of `asset` when it can be told without reading its file: `None` while the file is still to be
/// read, which is then begun on a thread of its own (`disccraft_transcode::warm`). For the window, whose pass does not wait
/// on a file: on a network drive or a disk that has gone to sleep, reading one (or only asking for its size) can take
/// seconds.
#[must_use]
pub fn known_file_format(project: &Project, asset: AssetId) -> Option<Option<BdVideo>> {
    if project.settings.kind == DiscKind::BluRay
        && let Some(found) = project.assets.get(&asset)
        && found.kind == AssetKind::Video
    {
        let path = found.media_file();
        if !disccraft_transcode::probe_ready(&path) {
            disccraft_transcode::warm(&path);
            return None;
        }
    }
    Some(file_format(project, asset))
}

/// The assets of the clips behind the first one, of every timeline that starts with video asset `asset`.
fn clips_behind(project: &Project, asset: AssetId) -> Vec<AssetId> {
    if let Some(behind) = crate::project_look::behind_of(project) {
        return behind.get(&asset).cloned().unwrap_or_default();
    }
    let starts = project.timelines.values().filter(|one| one.video == asset);
    starts.flat_map(others_in).collect()
}

/// The assets of `timeline`'s clips that are not its first one's.
fn others_in(timeline: &Timeline) -> Vec<AssetId> {
    let mut others = timeline.videos();
    others.retain(|other| *other != timeline.video);
    others
}

/// For each asset that starts a timeline of `project` with clips of others behind it, those others (each once): found in
/// one walk through the timelines.
#[must_use]
pub fn titles_clips_behind(project: &Project) -> HashMap<AssetId, Vec<AssetId>> {
    let mut behind: HashMap<AssetId, Vec<AssetId>> = HashMap::new();
    for timeline in project.timelines.values() {
        let others = others_in(timeline);
        if !others.is_empty() {
            behind.entry(timeline.video).or_default().extend(others);
        }
    }
    for others in behind.values_mut() {
        others.sort_unstable();
        others.dedup();
    }
    behind
}

/// M6.1326: the format video asset `asset` takes on a Blu-ray of `project` from what its file is, as Encore CS6 has it
/// ([`BdVideo::of_source`]), whatever format of its own it has: `None` on a DVD, for an asset that is not a video, one whose
/// Blu-ray transcode was located (Encore's Locate Transcoded File: the file located is what goes on the disc, made for
/// the disc's format), and video made in the disc's format (M6.388: also 1440 x 1080 on a 1920 x 1080 disc: its title is the
/// disc's, whose width the title's clips choose). Transcode Settings shows it where the asset has no format of its own.
///
/// M6.1414: on an HD Blu-ray, an SD one ([`BdVideo::Sd480i`], [`BdVideo::Sd576i`]) only where every title that starts with the
/// asset has nothing but video of that format: Encore makes the clips behind an SD one SD too, HD ones with them; here such a
/// title is HD, as it was.
#[must_use]
pub fn source_bd_video(project: &Project, asset: AssetId) -> Option<BdVideo> {
    format_by_file(
        project,
        asset,
        |id| file_format(project, id),
        |id| clips_behind(project, id),
    )
}

/// The Blu-ray format the titles of video asset `asset` are made in: an HD Blu-ray's own format of the asset (M6.325), the
/// one Encore makes of its video (M6.1321 on an SD Blu-ray, M6.1326 and M6.1414 on an HD one), else the disc's
/// ([`Project::asset_bd_video`]).
#[must_use]
pub fn asset_bd_video(project: &Project, asset: AssetId) -> BdVideo {
    own_format(project, asset).unwrap_or_else(|| project.asset_bd_video(asset))
}

/// The Blu-ray format timeline `timeline`'s title is made in: its video's ([`asset_bd_video`]).
#[must_use]
pub fn title_bd_video(project: &Project, timeline: &Timeline) -> BdVideo {
    asset_bd_video(project, timeline.video)
}

/// M6.1403 / M6.1406: the frame rate the timecodes of timeline `timeline` count, in the window and in the commands'
/// answers, as Encore's timeline shows them: M6.1415, its first video clip's ([`timeline_timecode_rate_by`] of
/// [`asset_timecode_rate`]). Its positions stay on the TV standard's frames; only the words of a time are its rate's.
#[must_use]
pub fn timeline_timecode_rate(
    project: &Project,
    timeline: &Timeline,
) -> disccraft_project::FrameRate {
    timeline_timecode_rate_by(project, timeline, |asset| {
        Some(asset_timecode_rate(project, asset))
    })
}

/// M6.1415: the frame rate the timecodes of timeline `timeline` count, as Encore's timeline has them
/// (docs/encore-behavior.md 9.108): the rate its first video clip in time order is converted to, as `rate_of` finds it
/// ([`asset_timecode_rate`]; `None`: not known yet, as the window may ask it, [`asset_timecode_rate_by`]). Stills and
/// sound are not counted. With no video clip, or none known, the disc's ([`timecode_rate_without_video`]). It follows the
/// clips and their settings as they are: a clip put in front, deleted or moved, and another preset, change it at once
/// (they were the TV standard's frames on a DVD, and an HD title's on a Blu-ray).
#[must_use]
pub fn timeline_timecode_rate_by(
    project: &Project,
    timeline: &Timeline,
    rate_of: impl FnOnce(AssetId) -> Option<disccraft_project::FrameRate>,
) -> disccraft_project::FrameRate {
    let video = |asset: &AssetId| {
        project
            .assets
            .get(asset)
            .is_some_and(|found| found.kind == AssetKind::Video)
    };
    let first = timeline.videos().into_iter().find(video);
    first
        .and_then(rate_of)
        .unwrap_or_else(|| timecode_rate_without_video(project))
}

/// M6.1415: the timecode rate of a timeline with no video clip, as Encore has it: a Blu-ray's format's (an SD one's, and a
/// DVD's, the TV standard's: 29.97 drop-frame on NTSC, 25 on PAL).
#[must_use]
pub fn timecode_rate_without_video(project: &Project) -> disccraft_project::FrameRate {
    let settings = &project.settings;
    (settings.kind == DiscKind::BluRay)
        .then(|| own_rate(settings.bd_video, settings.standard))
        .flatten()
        .unwrap_or_else(|| settings.frame_rate())
}

/// The frame rate of a Blu-ray title made in `video` on a disc of TV standard `standard`: `None` for the standard's own SD
/// format (M6.1414: an SD one of an HD disc, or of the other standard, has its own).
fn own_rate(
    video: BdVideo,
    standard: disccraft_project::VideoStandard,
) -> Option<disccraft_project::FrameRate> {
    if video == BdVideo::Sd {
        return None;
    }
    let (_, (num, den)) = video.coded(standard);
    Some(disccraft_project::FrameRate::new(
        i64::from(num),
        i64::from(den),
    ))
}

/// M6.1415: the frame rate video asset `asset` is converted to, which a timeline whose first video clip it is counts its
/// timecodes in ([`timeline_timecode_rate_by`]), as Encore's Properties gives it for the clip: on a Blu-ray its titles'
/// format's ([`asset_bd_video`]; an SD disc's the TV standard's); on a PAL DVD 25; on an NTSC DVD 23.976 when it is made
/// film, else 29.97: with a preset of its own, the preset's (Encore's NTSC DV 23.976 ones are film), with Automatic a
/// video that is film (`disccraft_transcode::is_film`) unless its frames are to be blended. Its file is read as needed.
#[must_use]
pub fn asset_timecode_rate(project: &Project, asset: AssetId) -> disccraft_project::FrameRate {
    asset_timecode_rate_by(
        project,
        asset,
        || asset_bd_video(project, asset),
        |path| Some(disccraft_transcode::is_film(path)),
    )
    .unwrap_or_else(|| project.settings.frame_rate())
}

/// M6.1415: whether the file at `path` is film, if that is known: `None` while it is still to be read, which is then begun
/// on a thread of its own (for [`asset_timecode_rate_by`]).
#[must_use]
pub fn known_film(path: &Path) -> Option<bool> {
    disccraft_transcode::known_film(path)
}

/// M6.1415: [`asset_timecode_rate`], with `bd_video` for its Blu-ray format and `film` for whether a file is film (`None`:
/// not known yet, and neither is the rate then): the window, whose pass does not wait on a file, gives what it keeps of
/// them.
#[must_use]
pub fn asset_timecode_rate_by(
    project: &Project,
    asset: AssetId,
    bd_video: impl FnOnce() -> BdVideo,
    film: impl FnOnce(&Path) -> Option<bool>,
) -> Option<disccraft_project::FrameRate> {
    let settings = &project.settings;
    if settings.kind == DiscKind::BluRay {
        return Some(
            own_rate(bd_video(), settings.standard).unwrap_or_else(|| settings.frame_rate()),
        );
    }
    let Some(found) = project.assets.get(&asset) else {
        return Some(settings.frame_rate());
    };
    if settings.standard == disccraft_project::VideoStandard::Pal {
        return Some(settings.frame_rate());
    }
    let is_film = if found.transcode_kbps.is_some() {
        found.transcode_film
    } else {
        !found.frame_blend && film(&found.media_file())?
    };
    Some(if is_film {
        disccraft_project::FrameRate::FPS_23_976
    } else {
        settings.frame_rate()
    })
}

/// M6.1406: [`timeline_timecode_rate`] of timeline `id` (M6.1415: the disc's when there is no such timeline,
/// [`timecode_rate_without_video`]).
#[must_use]
pub fn timecode_rate_of(
    project: &Project,
    id: disccraft_project::TimelineId,
) -> disccraft_project::FrameRate {
    project.timeline(id).map_or_else(
        || timecode_rate_without_video(project),
        |timeline| timeline_timecode_rate(project, timeline),
    )
}

/// M6.1406: `t` on timeline `id` as a timecode of its own rate ([`timeline_timecode_rate`]).
#[must_use]
pub fn timeline_timecode(
    project: &Project,
    id: disccraft_project::TimelineId,
    t: disccraft_project::Tick,
) -> String {
    disccraft_project::format_time_at(t, timecode_rate_of(project, id))
}

/// The codec choice the titles of video asset `asset` are made with: [`Project::asset_bd_codec`], and for one of a format of
/// its own on an SD Blu-ray the disc's codec (MPEG-2 for every format when the SD titles are MPEG-2, H.264 when they are H.264),
/// as Encore codes it.
#[must_use]
pub fn asset_bd_codec(project: &Project, asset: AssetId) -> BdCodec {
    if sd_blu_ray(project) && own_format(project, asset).is_some() {
        return if project.settings.bd_codec.mpeg2(BdVideo::Sd) {
            BdCodec::Mpeg2
        } else {
            BdCodec::H264
        };
    }
    project.asset_bd_codec(asset)
}

/// The codec choice timeline `timeline`'s title is made with: its video's ([`asset_bd_codec`]).
#[must_use]
pub fn title_bd_codec(project: &Project, timeline: &Timeline) -> BdCodec {
    asset_bd_codec(project, timeline.video)
}

/// Whether the titles of video asset `asset` are coded as MPEG-2 (else H.264): its codec for its format.
#[must_use]
pub fn asset_bd_mpeg2(project: &Project, asset: AssetId) -> bool {
    asset_bd_codec(project, asset).mpeg2(asset_bd_video(project, asset))
}

/// Whether timeline `timeline`'s title is HD on an SD Blu-ray: kept HD ([`asset_bd_video`]). M6.1414: or in the SD format of
/// the other TV standard (576i25 on an NTSC disc), which the Blu-ray build encodes as it does an HD one.
#[must_use]
pub fn hd_on_sd(project: &Project, timeline: &Timeline) -> bool {
    sd_blu_ray(project) && own_format(project, timeline.video).is_some()
}

/// Whether any title of `project` is HD on an SD Blu-ray ([`hd_on_sd`]).
#[must_use]
pub fn has_hd_on_sd(project: &Project) -> bool {
    sd_blu_ray(project)
        && project
            .timelines
            .values()
            .any(|timeline| hd_on_sd(project, timeline))
}

/// Whether the Blu-ray build encodes timeline `timeline`'s video itself (HD, or SD as H.264), rather than taking the
/// DVD's MPEG-2 ([`disccraft_project::DiscSettings::bd_encodes_titles`], and an HD title on an SD Blu-ray).
#[must_use]
pub fn encodes_title(project: &Project, timeline: &Timeline) -> bool {
    project.settings.kind == DiscKind::BluRay
        && (project.settings.bd_encodes_titles() || hd_on_sd(project, timeline))
}

/// Whether the Blu-ray build encodes the titles of video asset `asset` itself (HD, or SD as H.264), rather than taking the
/// DVD's MPEG-2: [`disccraft_project::DiscSettings::bd_encodes_titles`], and an asset kept HD on an SD Blu-ray.
#[must_use]
pub fn encodes_asset(project: &Project, asset: AssetId) -> bool {
    project.settings.kind == DiscKind::BluRay
        && (project.settings.bd_encodes_titles()
            || (sd_blu_ray(project) && own_format(project, asset).is_some()))
}

/// Whether the Blu-ray build encodes the video of any title of `project` itself ([`encodes_title`]).
#[must_use]
pub fn encodes_any_title(project: &Project) -> bool {
    project.settings.kind == DiscKind::BluRay
        && (project.settings.bd_encodes_titles() || has_hd_on_sd(project))
}

/// Which of the fields made of pictures of their own times (a source of another rate) come first in timeline
/// `timeline`'s title ([`disccraft_transcode::MadeFields`]), every clip's, as the title's encode makes them in its
/// format ([`title_bd_video`]): the Project Preview shows the fields in that order (it had shown them the top one first
/// since M6.1316 and M6.1319).
#[must_use]
pub fn title_made_fields(
    project: &Project,
    timeline: &Timeline,
) -> disccraft_transcode::MadeFields {
    made_fields_in(project, title_bd_video(project, timeline))
}

/// M6.1316: which of the fields made of pictures of their own times come first in a title of `project` made in Blu-ray
/// format `video`, as Encore makes them: in an NTSC SD Blu-ray title the bottom one (its MPEG-2's; they were the top one first,
/// as on a DVD); M6.1319: on a DVD, NTSC and PAL, the bottom one where they are a progressive source's pictures (59.94p,
/// 50p, 25p on NTSC; they were the top one first). An HD title's, and a PAL Blu-ray's, the top one.
pub(crate) fn made_fields_in(project: &Project, video: BdVideo) -> disccraft_transcode::MadeFields {
    use disccraft_transcode::MadeFields;
    match project.settings.kind {
        DiscKind::Dvd => MadeFields::PicturesBottomFirst,
        DiscKind::BluRay
            if video.sd_standard(project.settings.standard)
                == Some(disccraft_project::VideoStandard::Ntsc) =>
        {
            MadeFields::BottomFirst
        }
        DiscKind::BluRay => MadeFields::TopFirst,
    }
}
