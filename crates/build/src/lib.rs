//! DiscCraft build orchestration (L3).
//!
//! This crate turns a project document into a disc output folder. It is a thin
//! layer over format-specific builders and keeps engine/UI code free of build
//! implementation details.

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]

use disccraft_udf::image::{
    DVD_ROOT_NAMES, DvdMaking, ImageFile, MadeVideo, dvd_file_order, unused_before,
    write_dvd_iso_into, write_dvd_iso_making,
};
use disccraft_udf::tree::{
    MadeFile, Making, TreeContent, TreeFile, udf250_iso_sectors, write_udf250_iso_making,
};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::Instant;

/// M6.1671: what follows a step's name while its video is encoded again to keep to its bit rate.
pub use disccraft_bd::STEP_AGAIN;
/// M6.1739: what follows a step's name while its H.264, which goes on the disc as it is, is read for its HRD messages.
pub use disccraft_bd::STEP_READ;
/// M6.1744: whether a Blu-ray's Top Menu key goes nowhere, for the preview.
pub use disccraft_bd::top_menu_goes_nowhere;
use disccraft_bd::{BdBuildReport, build_bdmv_for_image, build_bdmv_with};
/// A Blu-ray menu's pages built as one interactive composition (M10.26), for the preview.
/// A pop-up menu's pages built as one composition over the title (GitHub issue #13), for the preview.
pub use disccraft_bd::{PAGE_PICTURE_BUTTON, menu_page_groups, popup_page_groups};
/// M6.1447: the user operations a Blu-ray's UO mask table prohibits (a playlist imported before a menu).
pub use disccraft_bd::{prohibited_by, uo_mask};
/// M6.1348: the frames of black a chapter past the end of the rest of a title gets (the timeline shows them too).
pub use disccraft_dvd::CHAPTER_TAIL_FRAMES;
/// M6.1300: what of a slideshow is rendered ([`rendered_slideshows`]).
pub use disccraft_dvd::RenderedShow;
pub use disccraft_dvd::TranscodeStatus;
/// M6.1673: closes the media files kept open in a folder (the project preview's cache): see
/// `disccraft_transcode::close_media_in`.
pub use disccraft_dvd::close_media_in;
/// M6.1415: whether a file is film, if that is known without reading it (for `asset_timecode_rate_by`).
pub use disccraft_dvd::known_film;
/// M6.1394: works out on a thread of its own how long the sound of a video plays, and tells whether that is being
/// worked out (M6.1725: the control channel waits for it before a command marks a file so).
pub use disccraft_dvd::look_at_sound_end;
/// How long one play of a moving menu is on the disc (the preview plays its sound that long).
pub use disccraft_dvd::menu_play_seconds;
/// Whether the titles play pictures of a video that are of another kind than its first ones (why it is transcoded).
pub use disccraft_dvd::plays_other_kinds;
/// M6.1661: how many frames a sound lasts in its title, as Encore CS6 counts them (the screen shows a timeline of sound
/// that long).
pub use disccraft_dvd::sound_frames_at;
/// M6.1354: whether a timeline's subtitles need five frames between them (Fix Gaps), the frames they are counted in, and
/// the gaps that are less.
pub use disccraft_dvd::streams::{
    MIN_SUBTITLE_GAP_FRAMES, close_subtitles, subtitle_gap_frames, subtitle_gap_rate,
    subtitle_gap_rate_of,
};
/// Whether a video asset would fit a Blu-ray title in a format as it is (for a format being chosen).
pub use disccraft_dvd::video_fits_bluray_as;
/// M6.1674: whether it would but for its pictures changing on the way (which only then is looked for).
pub use disccraft_dvd::video_fits_bluray_but_for_kinds;
/// Whether a video asset would fit a disc of a kind as it is (for the column of the other kind of disc).
pub use disccraft_dvd::video_fits_disc;
/// M6.1769: where the Dolby Digital of a file changes its form in what a disc plays of it.
pub use disccraft_dvd::{Ac3Change, Ac3Form, ac3_change};
/// M6.1416: whether a media file is open (its length known), opening it on a thread of its own, and whether it is still
/// being opened so: the window makes a timeline of it once it is. M6.1660: what the window asks of a file's headers, asked
/// ahead of it on a thread of its own, and whether it is open as media (told without reading it).
pub use disccraft_dvd::{
    Ahead, ask_ahead, asked_ahead, asked_count, asking_ahead, media_open, probe_ready,
    wait_for_asked, warm, warming,
};
/// The usual target and peak bitrate (kbit/s) of HD video, MPEG-2 or H.264 (the New Project dialog says them).
pub use disccraft_dvd::{
    BdBuffer, BdLongGop, BdMisfit, BdMismatch, BdVideoFormat, bd_misfit, bd_mismatch,
    hd_default_kbps,
};
use disccraft_dvd::{
    BreakAt, DvdBuildReport, DvdError, VobsForImage, build_video_ts_breaking,
    build_video_ts_for_image_breaking,
};
/// What a drawn subtitle track shows at one moment, as the disc draws it (the Monitor and the preview show that).
pub use disccraft_dvd::{CueColors, SILENCE_SECONDS, cues_drawn_at, subtitle_picture};
/// M6.1616: lower rates that make a disc that came out too large fit ([`BuildReport::fit`]), how they are found for a
/// project, and taken back.
pub use disccraft_dvd::{DiscFit, disc_fit, forget_fit};
/// Why a video asset that is a DVD's by its first pictures is converted for one all the same.
pub use disccraft_dvd::{DvdMisfit, dvd_mismatch};
/// An item a build leaves off the disc, and what stops one for certain.
pub use disccraft_dvd::{Fault, LeftOff, StopItem, certain_stops, left_off};
/// M6.1367: what a thread is told while it does not wait for what is worked out of media files on threads of their own (the
/// window's), and whether an MPEG-2 video's GOPs are being read. M6.1399: an edit put off while they are, and those it found
/// unread.
pub use disccraft_dvd::{
    NoWait, PutOff, not_waited, reading_groups, slow_group_reads_for_tests, unread,
    waits_for_answers,
};
/// What a track of a disc's own subtitle pictures (`.sup`, VobSub) shows, as the disc shows it.
pub use disccraft_dvd::{
    PictureTrack, SubtitlePicture, is_picture_track, picture_subtitle_times, picture_subtitles_end,
};
/// A slide's pan and zoom as the build moves its picture (the preview shows it the same way).
pub use disccraft_dvd::{SlideMotion, slide_motion};
/// M6.1367: what the window does not wait for: what is worked out of a project's videos on threads of their own (whether
/// H.264 goes on a Blu-ray as it is, an MPEG-2 video's GOPs), the window's [`NoWait`], and whether it was told without them.
pub use disccraft_dvd::{any_still_looked_at, file_still_looked_at, still_looked_at};
/// M6.1321: the Blu-ray format each title is made in (an SD Blu-ray keeps video of an HD format HD; M6.1326: an HD one
/// too, [`source_bd_video`]), and whether the Blu-ray build encodes it.
pub use disccraft_dvd::{
    asset_bd_video, encodes_asset, encodes_title, hd_on_sd, source_bd_video, title_bd_video,
};
/// Whether a video asset fits the project's disc as it is (a quality preset of its own transcodes it all the same), and
/// whether it goes on it as it is.
pub use disccraft_dvd::{asset_goes_as_is, video_fits_as_is};
/// M6.1406: the frame rate a timeline's timecodes count, in the window as in the commands (M6.1415: its first video clip's,
/// as Encore has it; the window's of what it keeps of the files, `asset_timecode_rate_by`).
pub use disccraft_dvd::{
    asset_timecode_rate, asset_timecode_rate_by, timecode_rate_of, timecode_rate_without_video,
    timeline_timecode, timeline_timecode_rate, timeline_timecode_rate_by,
};
#[doc(hidden)]
pub use disccraft_dvd::{
    forget_h264_looks_for_tests, h264_looks_for_tests, slow_h264_looks_for_tests,
};
/// M6.1412: an asset's titles' Blu-ray format from what the window keeps of the files, which it does not read (M6.1414: and
/// of the titles' clips).
pub use disccraft_dvd::{format_of_its_own, known_file_format, titles_clips_behind};
/// M6.1718, for tests: how many times this thread read a Matroska file through for its video's bytes and frames, and the
/// readings of the files a test marks (slower, counted).
#[doc(hidden)]
pub use disccraft_dvd::{
    matroska_read_throughs, matroska_reads_for_tests, slow_matroska_reads_for_tests,
};
/// M6.1663: whether reading a file failed after a moment (an edit put off waits for it no more).
pub use disccraft_dvd::{reading_failed_since, reading_failures};
/// M6.1283: the parts of a slideshow's transitions as the build draws them (the preview draws them the same way).
pub use disccraft_dvd::{slide_transition, slide_transition_options, slide_transitions};

/// The transcode status of every asset in `project` (`disccraft_dvd::transcode_status`). On an HD Blu-ray, a
/// video whose H.264 for the project's format is in `cache_dir` is [`TranscodeStatus::Transcoded`] (the DVD
/// status knows the MPEG-2 of an SD disc only), and so (M6.1321) is one an SD Blu-ray keeps HD, in its HD format.
/// M6.1711: as the build uses it (`disccraft_bd::hd_cached`): one there that the build makes again is not.
#[must_use]
pub fn transcode_status(
    project: &Project,
    cache_dir: Option<&Path>,
) -> std::collections::BTreeMap<disccraft_project::AssetId, TranscodeStatus> {
    transcode_states(project, cache_dir).status
}

/// M6.1711: [`transcode_status`], and which of the videos it has as [`TranscodeStatus::Untranscoded`] are so only as the
/// build makes again in their place what the cache has of them (`disccraft_bd::HdCached::MadeAgain`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TranscodeStates {
    /// Every asset's status.
    pub status: std::collections::BTreeMap<disccraft_project::AssetId, TranscodeStatus>,
    /// The videos whose HD video the cache has, over its bit rate, that the build takes away and encodes again in its
    /// place: the room it asks for before it begins counts none of it ([`room`]).
    pub made_again: std::collections::BTreeSet<disccraft_project::AssetId>,
}

/// M6.1711: [`TranscodeStates`] of `project` with `cache_dir`, as [`transcode_status`] works it out.
#[must_use]
pub fn transcode_states(project: &Project, cache_dir: Option<&Path>) -> TranscodeStates {
    let mut made_again = std::collections::BTreeSet::new();
    let _joined = disccraft_dvd::sync_media_choices(project);
    // M6.1636: of what the build made, at the rates it works out ([`as_rated`]; M6.1633: they had a Blu-ray's parental
    // versions alone). The project's own assets (a transcode located with its sound has the sound as another).
    let rated = match cache_dir {
        Some(_) => as_rated(project),
        None => std::borrow::Cow::Borrowed(project),
    };
    let rated = rated.as_ref();
    // M6.1717: what is found of the clips that play each file found once for all the assets.
    let _same = disccraft_dvd::ProjectLook::new(rated);
    let mut all = disccraft_dvd::transcode_status(rated, cache_dir);
    all.retain(|asset, _| project.assets.contains_key(asset));
    // HD, or SD H.264 (M10.41), or (M6.1321) video an SD disc keeps HD: the Blu-ray build's own encodes.
    if let Some(cache) = cache_dir {
        let mut encoded = std::collections::BTreeSet::new();
        for (asset, status) in &mut all {
            let video = project
                .assets
                .get(asset)
                .is_some_and(|asset| asset.kind == disccraft_project::AssetKind::Video)
                && disccraft_dvd::encodes_asset(rated, *asset);
            if video && *status == TranscodeStatus::Untranscoded {
                encoded.insert(*asset);
            } else if video && *status == TranscodeStatus::Transcoded {
                // An SD transcode left in the cache says nothing about the HD title.
                *status = TranscodeStatus::Untranscoded;
            }
        }
        // (M6.1717: of all of them at once: the HD bit rates were worked out for each, from all the files.)
        for (asset, cached) in disccraft_bd::hd_cached_of(rated, cache, &encoded) {
            match cached {
                disccraft_bd::HdCached::Made => {
                    all.insert(asset, TranscodeStatus::Transcoded);
                }
                disccraft_bd::HdCached::MadeAgain => {
                    made_again.insert(asset);
                }
                disccraft_bd::HdCached::Unmade => {}
            }
        }
    }
    // A video whose transcoded files were located for this kind of disc (and are there) is transcoded, as in
    // Encore after Locate Transcoded File.
    for asset in project.assets.values() {
        let located = asset
            .located(project.settings.kind)
            .is_some_and(|located| Path::new(&located.video).is_file());
        if located {
            all.insert(asset.id, TranscodeStatus::Transcoded);
            made_again.remove(&asset.id);
        }
    }
    TranscodeStates {
        status: all,
        made_again,
    }
}

/// M6.1798: the assets of `project` that a disc of the other kind would find transcoded ([`transcode_status`]) with `cache`,
/// the project's for that kind ([`project_cache_dir`]), once the project is made that kind (`DiscSettings::take_kind`); with
/// no cache there, those whose transcoded files were located for it. What is found of `project` itself is not disturbed.
#[must_use]
pub fn transcoded_for_other_kind(
    project: &Project,
    cache: Option<&Path>,
) -> std::collections::BTreeSet<disccraft_project::AssetId> {
    let kind = project.settings.kind.other();
    let cache = cache.filter(|cache| cache.is_dir());
    let located = (project.assets.values()).any(|asset| asset.located(kind).is_some());
    if cache.is_none() && !located {
        return std::collections::BTreeSet::new();
    }
    let mut other = project.clone();
    other.settings.take_kind(kind);
    other.retarget_menus(&project.settings);
    transcode_status(&other, cache)
        .into_iter()
        .filter(|(_, status)| *status == TranscodeStatus::Transcoded)
        .map(|(asset, _)| asset)
        .collect()
}

/// Where a clip's disc video ([`disc_video`]) starts in the clip's own file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiscVideoStart {
    /// At the file's start: the whole file was encoded (an SD disc's video, a located transcode).
    File,
    /// At the clip's in point: the clip's trimmed stretch alone was encoded (an HD Blu-ray's).
    InPoint,
}

/// M6.572: the video of clip `clip` of timeline `timeline` as the disc will carry it, when a build has made it: a
/// transcoded file located for the disc's kind (Encore's Locate Transcoded File), the HD Blu-ray's encode of the clip,
/// or the SD encode of the clip's file, each in the build's transcode cache `cache_dir` and for the project as it is
/// now. The Project Preview plays it so that what it shows is the disc's picture. `None` when the clip is not encoded
/// yet, or its file goes on the disc as it is (then the file itself is the disc's picture).
#[must_use]
pub fn disc_video(
    project: &Project,
    cache_dir: &Path,
    timeline: disccraft_project::TimelineId,
    clip: usize,
) -> Option<(PathBuf, DiscVideoStart)> {
    let asset = *project.timeline(timeline)?.videos().get(clip)?;
    if let Some(located) = project.assets.get(&asset)?.located(project.settings.kind)
        && Path::new(&located.video).is_file()
    {
        return Some((PathBuf::from(&located.video), DiscVideoStart::File));
    }
    let _joined = disccraft_dvd::sync_media_choices(project);
    // (M6.1636: at the rates the build works out, [`as_rated`].)
    let rated = as_rated(project);
    // (M6.1321: and an HD title of an SD Blu-ray.)
    if disccraft_dvd::encodes_title(project, project.timeline(timeline)?) {
        return disccraft_bd::hd_clip_video(&rated, cache_dir, timeline, clip)
            .map(|es| (es, DiscVideoStart::InPoint));
    }
    // (M6.1716: that title's conversion of it.)
    disccraft_dvd::transcoded_video(&rated, cache_dir, (timeline, clip))
        .map(|path| (path, DiscVideoStart::File))
}

/// The project as a build sees it: button transitions become hidden titles (Encore's button Transition),
/// transcoded files located for the disc's kind take their assets' place (Encore's Locate Transcoded File), and a
/// title of several clips without audio tracks gets its clips' own sound.
/// M6.1143: what nothing leads to and would stop the build is not among it, and is named beside it.
fn for_build(project: &Project) -> Result<(Project, Vec<LeftOff>), String> {
    disccraft_dvd::of_the_disc(project)
        // A title of several clips without audio tracks plays its clips' own sound (M6.378).
        .map(|(located, left)| (disccraft_dvd::with_clip_sounds(&located), left))
        .map_err(|error| error.to_string())
}

/// M6.1636: `project` as its build works the rates of its titles out of it: as the build sees it ([`for_build`]: the
/// buttons' transitions as hidden titles, without what is left off), with a Blu-ray's versions of the titles whose chapters
/// have parental alternatives ([`with_parental`]). What is looked for in the build's cache is looked for so: the transcode
/// status, the Project Preview's disc video, Revert to Original, the slideshows' render and whether they are rendered, and
/// the room a build asks for. They looked at the project as it is, whose titles had the room the hidden ones take: of a disc
/// that the hidden titles made tight, the build's encodes were not found (Revert to Original took none away, the preview
/// played the footage), a Blu-ray's build rendered its slideshows again, and the room asked for was that of the titles
/// alone. `project` itself when the build cannot see it (the build says why).
fn as_rated(project: &Project) -> std::borrow::Cow<'_, Project> {
    rated_of(project).map_or(std::borrow::Cow::Borrowed(project), std::borrow::Cow::Owned)
}

thread_local! {
    /// M6.1722: what [`rated_of`] made last on this thread: in which look ([`disccraft_dvd::OneLook::current`]), of
    /// which project.
    static RATED: std::cell::RefCell<Option<(u64, Project, Option<Project>)>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
thread_local! {
    /// M6.1722, for tests: how many times this thread made a project as its build works the rates of its titles out of
    /// it ([`rated_of`]).
    static RATINGS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// [`as_rated`] `project` (`None` when the build cannot see it). M6.1722: made once while a [`disccraft_dvd::OneLook`]
/// is held and the project stays as it is: the window's status after each edit made it twice (for the room the build takes
/// in its cache, and for the status), the check of the room before a build three times, 2 to 15 seconds each of 1,000
/// videos in a test build.
fn rated_of(project: &Project) -> Option<Project> {
    let look = disccraft_dvd::OneLook::current();
    let kept = RATED.with_borrow(|rated| {
        let (of, kept, rated) = rated.as_ref()?;
        (look == Some(*of) && kept == project).then(|| rated.clone())
    });
    if let Some(rated) = kept {
        return rated;
    }
    #[cfg(test)]
    RATINGS.set(RATINGS.get().saturating_add(1));
    let rated = for_build(project).ok().map(|(disc, _)| with_parental(disc));
    if let Some(look) = look {
        RATED.set(Some((look, project.clone(), rated.clone())));
    }
    rated
}

/// M6.1636: `project` with the hidden titles a Blu-ray's build adds for the versions of its titles whose chapters have
/// parental alternatives (`disccraft_dvd::with_parental_titles`, M6.1633), as their rates are counted; `project` as it is
/// without them, and when they cannot be made (the build says why).
fn with_parental(project: Project) -> Project {
    let parental = project.settings.kind == DiscKind::BluRay
        && (project.timelines.values()).any(|timeline| !timeline.parental_chapters.is_empty());
    if !parental {
        return project;
    }
    disccraft_dvd::with_parental_titles(project.clone()).unwrap_or(project)
}

/// The project for a job on one item of it: as the build sees it, so that the build takes what the job makes; the whole of
/// it when the item is `left_off` the disc, which the user asks for all the same (a menu that nothing leads to with a
/// button's picture gone, rendered for the preview).
fn for_job(
    project: &Project,
    left_off: impl FnOnce(&Project, &[LeftOff]) -> bool,
) -> Result<Project, String> {
    let (disc, left) = for_build(project)?;
    if left.is_empty() || !left_off(&disc, &left) {
        return Ok(disc);
    }
    project
        .with_faults_as_built()
        .with_transitions_expanded()
        .and_then(|expanded| expanded.with_located_transcodes())
        .map(|located| disccraft_dvd::with_clip_sounds(&located))
        .map_err(|error| error.to_string())
}

/// Whether `menu` is among what is left off the disc.
fn menu_left_off(left: &[LeftOff], menu: disccraft_project::MenuId) -> bool {
    left.iter().any(|left| left.item == StopItem::Menu(menu))
}

/// Whether slideshow `show` is among what is left off the disc.
fn slideshow_left_off(left: &[LeftOff], show: u64) -> bool {
    left.iter()
        .any(|left| left.item == StopItem::Slideshow(show))
}

/// Whether a timeline of `project` plays `asset`.
fn plays(project: &Project, asset: disccraft_project::AssetId) -> bool {
    project.timelines.values().any(|timeline| {
        timeline.video == asset
            || timeline.more_video.contains(&asset)
            // (M6.1662: any clip of an audio track, not only its first.)
            || timeline
                .audio
                .iter()
                .any(|track| track.assets().any(|played| played == asset))
    })
}
use disccraft_project::{BD_ROOT_NAMES, DiscKind, Problem, Project, Severity};

mod bd_folder;
mod layer;
mod placing;
pub mod room;
mod source;
mod writing;
/// M6.1499: what a build that ended with an error says of a file it reads that went or changed while it ran.
pub use disccraft_dvd::{CHANGED as CHANGED_WHILE_BUILDING, GONE as GONE_WHILE_BUILDING};
pub use layer::{
    LayerBreak, LayerBreakPlace, frame_90k, image_layer_break, layer_break_for, millis, time_text,
};
pub use source::{STEP_FILES, Source, build_from_source};
pub use writing::WRITES_THERE;

/// M6.1579: what a build to an image says when the image an earlier build made there is read-only: it cannot replace
/// it (on Windows the system refuses, "access is denied", os error 5), and it says so at its start rather than once the
/// new image is written.
pub const READ_ONLY_IMAGE: &str = "the image there is read-only";

/// M6.1800: what a Blu-ray build to an image says when the image at its place is a DVD's ([`check_other_image`]).
pub const DVD_IMAGE_THERE: &str = "the image there is a DVD's";

/// M6.1800: what a DVD build to an image says when the image at its place is a Blu-ray Disc's ([`check_other_image`]).
pub const BLU_RAY_IMAGE_THERE: &str = "the image there is a Blu-ray Disc's";

/// Supported build output kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputKind {
    /// Disc folder: `VIDEO_TS` for a DVD project, `BDMV` for a Blu-ray project.
    Folder,
    /// Disc image. DVD: UDF 1.02 + ISO 9660 bridge; the folder is built next to it (`<name>.files`) and goes once
    /// the image is written (M6.632: the transcode cache stays there). The titles' VOBs (a Blu-ray's large clips) are
    /// written only where the image has them (M6.1214, M6.1052).
    Iso,
    /// DDP image of a DVD, for replication (Encore's DDP Image): a folder holding the image as `MAIN.DAT` with
    /// `CONTROL.DAT` and `DDPID` (`disccraft_ddp`); the VIDEO_TS folder is built next to it (`<name>.files`), but for
    /// the titles' VOBs (M6.1214), and goes once the image is written.
    /// Encore makes none for a Blu-ray.
    Ddp,
}

/// Build request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildOptions {
    /// Output kind.
    pub output: OutputKind,
    /// Output directory.
    pub path: PathBuf,
    /// A cache named for builds to share (the command line's `--cache`): transcoded media is kept there between
    /// builds and nothing is removed from it (see [`cache_dir`]).
    pub cache: Option<PathBuf>,
    /// DiscCraft's display language (ISO 639-1): the language of audio without its own when the project names
    /// none (`DiscSettings::audio_language`). `None` leaves such audio without a language.
    pub audio_language: Option<String>,
    /// M6.633: the cache of a saved project, beside its file ([`project_cache_dir`]): the transcodes stay with the
    /// project, and the output gets only the disc. Without it (a project not saved yet) the cache is beside the
    /// output.
    pub project_cache: Option<PathBuf>,
}

/// Build result.
#[derive(Clone, Debug, PartialEq)]
pub struct BuildReport {
    /// Written output path.
    pub output: PathBuf,
    /// Number of titles.
    pub titles: usize,
    /// Total chapters across titles.
    pub chapters: usize,
    /// Total bytes written.
    pub total_bytes: u64,
    /// Wall-clock build time in seconds.
    pub seconds: f64,
    /// The layer break of a dual-layer DVD image (DVD-9), read back from the image and written next to it as
    /// `<name>.layerbreak.txt`.
    pub layer_break: Option<LayerBreak>,
    /// M6.1143: the items left off the disc, as nothing leads to them and they would have stopped the build.
    pub left_off: Vec<LeftOff>,
    /// M6.1398: what the build found when it made the titles' video that a player may not play right, the disc made all the
    /// same, as the project's check says such a thing (a warning `timelineBitrateTooHigh`, `timeline N …`): a clip that
    /// DiscCraft converted at a bit rate it worked out itself and that is not in time beside its title's sound
    /// (`disccraft_dvd::OverRoom::Own`). M6.1569: and that the disc came out larger than the project's holds
    /// ([`DISC_TOO_LARGE`]).
    pub warnings: Vec<Problem>,
    /// M6.1532: the folders of the other kind's disc made before in the folder the disc was built in ([`other_discs`]),
    /// left as they are.
    pub other_discs: Vec<PathBuf>,
    /// M6.1616: what the disc took more than its capacity, bytes, with [`DISC_TOO_LARGE`] (0: it fits).
    pub over_bytes: u64,
    /// M6.1616: how a disc that came out too large can be made again at lower rates so that it fits
    /// ([`disccraft_dvd::disc_fit`]); `None` for one that fits, and where lower rates would not make it fit.
    pub fit: Option<disccraft_dvd::DiscFit>,
    /// M6.1616: what the rates of the titles DiscCraft converted at a rate of its own were lowered to take off the disc,
    /// bytes, after a build of the project as it is that came out too large ([`disccraft_dvd::DiscFit::remember`]); 0: the
    /// usual rates.
    pub fitted_bytes: u64,
}

/// M6.1569: the code of the [`BuildReport::warnings`] of a disc that came out larger than the one the project is for.
pub const DISC_TOO_LARGE: &str = "discTooLarge";

/// M6.1679: the code of the [`BuildReport::warnings`] of a clip's video that came out over its bit rate and was not
/// converted again to keep to it, as the cache's drive had no room for another copy of it (`timeline N "clip" came out
/// at …`: [`disccraft_bd::KeptOver`]).
pub const VIDEO_KEPT_OVER: &str = "videoKeptOver";

/// M6.1569: what a build says at its end when the disc it made takes `bytes` as it is written, its file system and its
/// layers' padding too, and the project's disc holds fewer. Only the estimate was held against the capacity: one that
/// counted too little made a disc that could not be written, and nothing said so before the writing. The disc is made all
/// the same: it may be written on a larger one.
fn over_capacity(project: &Project, bytes: u64) -> Option<Problem> {
    let capacity = project.settings.capacity.bytes();
    (bytes > capacity).then(|| Problem {
        severity: Severity::Warning,
        code: DISC_TOO_LARGE.to_owned(),
        message: format!(
            "the disc was made, but takes {bytes} bytes, more than the {capacity} bytes of the disc chosen: lower the \
             video's bit rate, take something off the disc, or choose a larger one"
        ),
    })
}

/// M6.1569: says at the end of `report` when the disc it made takes `bytes` and the project's disc holds fewer
/// ([`over_capacity`]); M6.1616: and by how much ([`BuildReport::over_bytes`]). M6.1780: and, as the project's check does,
/// where the Dolby Digital its titles play is damaged and the disc is silent ([`disccraft_check::damaged_sound`]).
fn note_size(project: &Project, report: &mut BuildReport, bytes: u64) {
    report
        .warnings
        .extend(disccraft_check::damaged_sound(project));
    if let Some(problem) = over_capacity(project, bytes) {
        report.warnings.push(problem);
        report.over_bytes = bytes.saturating_sub(project.settings.capacity.bytes());
    }
}

/// M6.1577: the bytes of the files of the ROM content `rom`, as a disc folder has them when what an image of it would
/// take cannot be told (a name too long for an image's file system, which a folder keeps): the folder's own files were
/// held against the capacity without them.
fn rom_file_bytes(rom: &TreeContent) -> u64 {
    (rom.files.iter())
        .map(|file| std::fs::metadata(&file.source).map_or(0, |found| found.len()))
        .fold(0, u64::saturating_add)
}

/// Asks the transcodes of the running build or Transcode Now to stop (Encore's Progress panel ▸ Stop). The job
/// ends with an error that [`was_stopped`] tells from a failure; what it had transcoded so far stays in the cache.
/// M6.1631: the request is the running jobs', and ends with them: with none running it does nothing. (It stayed asked
/// until the next job began, and stopped meanwhile what codes or converts without a job: the estimate's menus whose
/// still picture plays under a sound coded nothing until then.)
pub fn request_stop() {
    let mut jobs = JOBS.lock().unwrap_or_else(PoisonError::into_inner);
    if jobs.running == 0 {
        return;
    }
    jobs.asked = true;
    disccraft_dvd::request_stop();
    // An image that is being written stops at its next chunk (M6.278).
    disccraft_udf::request_cancel();
}

/// M6.1631: the builds, Transcode Nows and Renders that run: how many, and whether they are asked to stop
/// ([`request_stop`]).
struct Jobs {
    running: usize,
    asked: bool,
}

/// The jobs that run.
static JOBS: Mutex<Jobs> = Mutex::new(Jobs {
    running: 0,
    asked: false,
});
/// Told when one of them ends.
static JOB_ENDED: Condvar = Condvar::new();

/// M6.1631: a build, Transcode Now or Render that runs: the stop asked of it ends when it does, with the others that
/// run with it. One begun while the ones that run are asked to stop waits until they have ended: the request is not
/// taken back from under them (they would run on), nor does it stop the new one.
pub(crate) struct Job;

impl Job {
    /// The job begins, once the ones that are asked to stop have ended.
    pub(crate) fn begin() -> Self {
        let mut jobs = JOBS.lock().unwrap_or_else(PoisonError::into_inner);
        while jobs.running > 0 && jobs.asked {
            jobs = JOB_ENDED.wait(jobs).unwrap_or_else(PoisonError::into_inner);
        }
        if jobs.running == 0 {
            // (Nor does a request made by other means than [`request_stop`] stop it.)
            disccraft_dvd::clear_stop();
            disccraft_udf::clear_cancel();
        }
        jobs.running = jobs.running.saturating_add(1);
        Self
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        let mut jobs = JOBS.lock().unwrap_or_else(PoisonError::into_inner);
        jobs.running = jobs.running.saturating_sub(1);
        if jobs.running == 0 {
            jobs.asked = false;
            disccraft_dvd::clear_stop();
            disccraft_udf::clear_cancel();
        }
        JOB_ENDED.notify_all();
    }
}

/// Whether `error` (of [`build`], [`build_with_progress`] or [`transcode_now`]) says the job was stopped.
#[must_use]
pub fn was_stopped(error: &str) -> bool {
    error.contains(disccraft_dvd::STOPPED) || error.contains(disccraft_udf::CANCELLED)
}

/// Progress panel ▸ Stop between the steps of a build that are not transcodes (before the image is written,
/// between the files of the ROM content): the build ends there. Writing the image itself is not interrupted.
fn stop_before_step() -> Result<(), String> {
    if disccraft_dvd::stop_requested() {
        return Err(disccraft_dvd::STOPPED.to_string());
    }
    Ok(())
}

/// Sets how many transcodes a build (and Transcode Now) runs at a time; 0 runs one for every core of the CPU.
pub fn set_parallel_transcodes(most: usize) {
    disccraft_dvd::set_parallel_transcodes(most);
}

/// The transcode cache a build with `options` uses: the cache named for builds to share; else the project's
/// ([`BuildOptions::project_cache`], M6.633), unless it cannot be written ([`ready_cache`]); else `disccraft-cache`
/// inside the disc folder (for an image, inside the `<name>.files` folder built next to it).
#[must_use]
pub fn cache_dir(options: &BuildOptions) -> PathBuf {
    let own = || {
        options
            .project_cache
            .as_ref()
            .filter(|own| !is_read_only(own))
    };
    match options.cache.as_ref().or_else(own) {
        Some(cache) => cache.clone(),
        None => output_cache_dir(options),
    }
}

/// The projects' caches that could not be written when a job began.
static READ_ONLY: Mutex<std::collections::BTreeSet<PathBuf>> =
    Mutex::new(std::collections::BTreeSet::new());

fn is_read_only(cache: &Path) -> bool {
    READ_ONLY.lock().is_ok_and(|known| known.contains(cache))
}

/// [`cache_dir`] for a job that begins now and writes there. M6.1064: the folder of a project may be one that can only be
/// read (a disc, a write-protected stick, another's shared folder): its transcodes go beside the output then. Wherever
/// the disc was to go, such a build stopped at its first transcode.
fn ready_cache(options: &BuildOptions) -> PathBuf {
    if options.cache.is_none()
        && let Some(own) = &options.project_cache
    {
        let writable = can_be_written(own);
        if let Ok(mut known) = READ_ONLY.lock() {
            let _ = match writable {
                true => known.remove(own),
                false => known.insert(own.clone()),
            };
        }
    }
    cache_dir(options)
}

/// Whether files can be made in `folder` (made when it is not there).
fn can_be_written(folder: &Path) -> bool {
    let file = folder.join(format!(".disccraft-{}", std::process::id()));
    let made = std::fs::create_dir_all(folder).is_ok() && std::fs::write(&file, b"").is_ok();
    let _ = std::fs::remove_file(&file);
    made
}

/// M6.633: where a saved project's transcodes are kept: `<name>.cache` beside the project file, a folder for each
/// kind of disc (a build keeps only what it uses, M6.630, so a DVD's and a Blu-ray's are kept apart).
#[must_use]
pub fn project_cache_dir(project_file: &Path, kind: DiscKind) -> PathBuf {
    project_cache_root(project_file).join(match kind {
        DiscKind::Dvd => "DVD",
        DiscKind::BluRay => "Blu-ray",
    })
}

/// The folder of a saved project's caches: `<name>.cache` beside the project file. (Public for `disccraft-cli mcp`,
/// which checks it against its roots before a command that uses it: M6.1132.)
#[must_use]
pub fn project_cache_root(project_file: &Path) -> PathBuf {
    let stem = project_file
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("project");
    project_file
        .parent()
        .unwrap_or(Path::new("."))
        .join(format!("{stem}.cache"))
}

/// M6.636: a project saved under another name or in another folder takes its transcodes along: `<old name>.cache`
/// becomes `<new name>.cache`. Nothing moves when there is none, when the new one is there already, or when it
/// cannot be renamed (another drive: the next build converts again). Returns whether it moved.
///
/// M6.685: while a build (or Transcode Now, or Render) works in it, it is not moved from under it: the move waits
/// until the job ends (and returns `false` now).
pub fn move_project_cache(old_file: &Path, new_file: &Path) -> bool {
    let (from, to) = (project_cache_root(old_file), project_cache_root(new_file));
    if wait_while_in_use(&from, &to, Move::Project) {
        return false;
    }
    move_project_now(&from, &to)
}

/// [`move_project_cache`] of the cache folder `from` to `to`, now.
fn move_project_now(from: &Path, to: &Path) -> bool {
    let same = |a: &Path, b: &Path| std::path::absolute(a).ok() == std::path::absolute(b).ok();
    if same(from, to) || !from.is_dir() || to.exists() {
        return false;
    }
    move_folder(from, to)
}

/// M6.636: a project saved for the first time takes the transcodes its builds kept beside the output (`old`,
/// `disccraft-cache`) into its own cache (`new`), and an image's `<name>.files` left empty goes. Returns whether
/// they moved. M6.685: not while a job works in `old` (the move waits until it ends, as [`move_project_cache`]).
///
/// M6.1175: `folder_too`: the disc folder `old` is in goes as well when nothing else is in it (DiscCraft made it for the
/// transcodes, and the disc will be somewhere else).
pub fn adopt_output_cache(old: &Path, new: &Path, folder_too: bool) -> bool {
    if wait_while_in_use(old, new, Move::Adopt { folder_too }) {
        return false;
    }
    adopt_now(old, new, folder_too)
}

/// [`adopt_output_cache`], now.
fn adopt_now(old: &Path, new: &Path, folder_too: bool) -> bool {
    if old == new || !old.is_dir() || new.exists() || !move_folder(old, new) {
        return false;
    }
    if let Some(files) = old.parent()
        && (folder_too
            || files
                .extension()
                .is_some_and(|extension| extension == "files"))
        && std::fs::read_dir(files).is_ok_and(|mut entries| entries.next().is_none())
    {
        let _ = std::fs::remove_dir(files);
    }
    true
}

/// M6.685: the transcode caches the running jobs (builds, Transcode Now, Render) work in, as absolute paths (one
/// entry a job).
static CACHES_IN_USE: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// M6.685: the cache moves asked for while a job worked in the folder: `(from, to, what)`, made when no job works
/// in `from` any more.
static MOVES_WAITING: Mutex<Vec<(PathBuf, PathBuf, Move)>> = Mutex::new(Vec::new());

/// Which of the cache moves is waiting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Move {
    /// [`move_project_cache`].
    Project,
    /// [`adopt_output_cache`].
    Adopt { folder_too: bool },
}

/// A lock that a job that panicked while holding it did not leave unusable.
fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// `path` from the root (as given when it cannot be made so), for comparing folders however they were named.
fn from_root(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

/// M6.685: a running job's hold on its transcode cache: while it lasts, saving the project elsewhere does not move
/// the folder the job reads and writes (Save As in the middle of a build made the build fail when its transcodes
/// were no longer where it had put them); the move is made when the last job working there ends.
struct CacheInUse(PathBuf);

impl CacheInUse {
    fn new(cache: &Path) -> Self {
        let dir = from_root(cache);
        locked(&CACHES_IN_USE).push(dir.clone());
        Self(dir)
    }
}

impl Drop for CacheInUse {
    fn drop(&mut self) {
        let last = {
            let mut in_use = locked(&CACHES_IN_USE);
            if let Some(at) = in_use.iter().position(|dir| *dir == self.0) {
                let _ = in_use.swap_remove(at);
            }
            !in_use.contains(&self.0)
        };
        // M6.1673: the files of the cache that the jobs opened are closed when the last of them ends: the folder (and the
        // output folder a project not saved yet has it in) could not be moved, renamed or deleted on Windows until
        // DiscCraft quit.
        if last {
            disccraft_dvd::close_media_in(&self.0);
        }
        make_waiting_moves();
    }
}

/// Whether a running job works in `folder` or in a folder inside it.
fn in_use(folder: &Path) -> bool {
    let folder = from_root(folder);
    locked(&CACHES_IN_USE)
        .iter()
        .any(|dir| dir.starts_with(&folder))
}

/// When a job works in `from`, notes the move to `to` for when it ends and says so (`true`).
fn wait_while_in_use(from: &Path, to: &Path, what: Move) -> bool {
    // The waiting moves are locked before the jobs are looked at (as [`make_waiting_moves`] does), so a job that
    // ends meanwhile makes this move.
    let mut waiting = locked(&MOVES_WAITING);
    if !in_use(from) {
        return false;
    }
    if matches!(what, Move::Adopt { .. }) {
        // (The last place a cache beside an output is to go to is where it goes.)
        waiting.retain(|(at, _, what)| at != from || !matches!(what, Move::Adopt { .. }));
    }
    waiting.push((from.to_path_buf(), to.to_path_buf(), what));
    true
}

/// Makes the waiting moves of the folders no job works in now.
fn make_waiting_moves() {
    let ready: Vec<(PathBuf, PathBuf, Move)> = {
        let mut waiting = locked(&MOVES_WAITING);
        let (ready, still): (Vec<_>, Vec<_>) =
            waiting.drain(..).partition(|(from, _, _)| !in_use(from));
        *waiting = still;
        ready
    };
    for (from, to, what) in ready {
        let _ = match what {
            Move::Project => move_project_now(&from, &to),
            Move::Adopt { folder_too } => adopt_now(&from, &to, folder_too),
        };
    }
}

/// Renames the folder `from` to `to`, making `to`'s parent. M6.1189: again while another program reads a file in it for
/// a moment (Windows renames no folder with a file open in it, however it was opened). M6.1673: the files in it that
/// DiscCraft keeps open to read them again are closed first (what still reads one keeps it until it is done).
fn move_folder(from: &Path, to: &Path) -> bool {
    disccraft_dvd::close_media_in(from);
    to.parent()
        .is_none_or(|parent| std::fs::create_dir_all(parent).is_ok())
        && disccraft_project::rename(from, to).is_ok()
}

/// [`disccraft_ddp::finish`], each change of the image just written made again while another program reads it for a
/// moment (M6.1189: a virus scanner looking at the new file).
pub(crate) fn finish_ddp_image(
    dir: &Path,
    layout: &disccraft_ddp::Layout,
) -> Result<(), disccraft_ddp::DdpError> {
    disccraft_ddp::finish_with(dir, layout, &|path, change| {
        disccraft_project::retried(path, change)
    })
}

/// The cache beside the output: `disccraft-cache` inside the disc folder, or inside `<name>.files` beside an image. A
/// build uses it, or takes it away when the project has a cache of its own.
#[must_use]
pub fn output_cache_dir(options: &BuildOptions) -> PathBuf {
    let folder = match options.output {
        OutputKind::Folder => options.path.clone(),
        OutputKind::Iso => image_folder(&options.path),
        OutputKind::Ddp => work_folder(&options.path),
    };
    folder.join("disccraft-cache")
}

/// The name of an image file without its extension (`disc` when it has none DiscCraft can read).
fn image_stem(image: &Path) -> &str {
    image.file_stem().and_then(|s| s.to_str()).unwrap_or("disc")
}

/// Where an image's disc folder is built: `<name>.files` beside it, the name shortened when the image's is near the
/// longest a folder keeps (M6.681: a 251–255 character image name could not have its `.files` folder).
fn image_folder(image: &Path) -> PathBuf {
    image.with_file_name(disccraft_project::fitted_name(image_stem(image), ".files"))
}

/// The note of a dual-layer image's layer break: `<name>.layerbreak.txt` beside the image (or the DDP folder),
/// fitted as [`image_folder`] is.
fn layer_break_note(beside: &Path, name: &str) -> PathBuf {
    beside.with_file_name(disccraft_project::fitted_name(name, ".layerbreak.txt"))
}

/// M6.1132: the files and folders a build with `options` makes, writes over or takes away at and beside its output,
/// without the project's ROM content and the transcode cache ([`output_cache_dir`]): for `disccraft-cli mcp`, which
/// checks each against its write roots first. What a build makes under another name belongs here too.
#[must_use]
pub fn output_files(options: &BuildOptions) -> Vec<PathBuf> {
    let path = &options.path;
    let inside = |names: &[&str]| names.iter().map(|name| path.join(name)).collect::<Vec<_>>();
    let mut files = match options.output {
        OutputKind::Folder => [DVD_ROOT_NAMES, BD_ROOT_NAMES]
            .iter()
            .flat_map(|names| inside(names))
            .collect(),
        OutputKind::Iso => vec![
            image_part(path),
            image_folder(path),
            layer_break_note(path, image_stem(path)),
        ],
        OutputKind::Ddp => {
            let mut files = inside(&[
                disccraft_ddp::MAIN_FILE,
                disccraft_ddp::CONTROL_FILE,
                disccraft_ddp::ID_FILE,
            ]);
            files.extend(inside(&disccraft_ddp::LAYER_FOLDERS));
            files.push(work_folder(path));
            files.push(layer_break_note(path, ddp_name(path)));
            files
        }
    };
    files.insert(0, path.clone());
    files
}

/// M6.1532: the folders of the other kind's disc in the folder a disc folder of `kind` is built in: a Blu-ray's `BDMV`
/// and `CERTIFICATE` where a DVD is built, a DVD's `VIDEO_TS` and `AUDIO_TS` where a Blu-ray is (the place chosen is a
/// disc folder already, or the same name is built as the other kind). A build takes away only the files of its own kind
/// made before, so the other disc stays beside the new one, where a player, or a check of the folder, may take it. It may
/// be the only copy of that disc, so it is told, not taken away. Nothing for an image or a DDP image: either holds its
/// own disc only. M6.1541: nor when none of them holds a file ([`holds_a_file`]).
#[must_use]
pub fn other_discs(kind: DiscKind, options: &BuildOptions) -> Vec<PathBuf> {
    if options.output != OutputKind::Folder {
        return Vec::new();
    }
    let names: &[&str] = match kind {
        DiscKind::Dvd => &BD_ROOT_NAMES,
        DiscKind::BluRay => &DVD_ROOT_NAMES,
    };
    let found: Vec<PathBuf> = names
        .iter()
        .filter_map(|name| source::child(&options.path, name))
        .collect();
    // M6.1541: only when one of them holds a file: folders with nothing but folders in them are no disc a player or a
    // check takes (they were told as one: a DVD's `AUDIO_TS`, which is empty, left after its `VIDEO_TS` was deleted).
    let mut looks = MOST_LOOKED_IN_OTHER_DISCS;
    if found.iter().any(|folder| holds_a_file(folder, &mut looks)) {
        found
    } else {
        Vec::new()
    }
}

/// M6.1541: how many entries of the other kind's folders [`other_discs`] looks at, at the most, for a file in them.
const MOST_LOOKED_IN_OTHER_DISCS: usize = 4096;

/// Whether the folder `dir`, or a folder in it, holds anything but folders (a file, a link), with `looks` entries
/// looked at at the most: past them, or where a folder cannot be read, it is taken to (it is told rather than not).
fn holds_a_file(dir: &Path, looks: &mut usize) -> bool {
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            return true;
        };
        for entry in entries {
            let Some(left) = looks.checked_sub(1) else {
                return true;
            };
            *looks = left;
            // (Its own kind, a link not followed: a link is something.)
            match entry.and_then(|entry| Ok((entry.file_type()?, entry.path()))) {
                Ok((kind, path)) if kind.is_dir() => folders.push(path),
                _ => return true,
            }
        }
    }
    false
}

/// M6.681: what the output path cannot be, said before the long part of the build rather than at its end: an image
/// whose name is a folder there, a disc folder (or DDP folder) whose name is a file there, and (on Windows) a name in
/// the path that ends with a dot or a space, which Windows takes off when it makes the folder (the build then made
/// `out` for `out. ` and failed to find it).
fn check_output_path(options: &BuildOptions) -> Result<(), String> {
    let path = &options.path;
    if cfg!(windows)
        && let Some(name) = path.components().find_map(|part| match part {
            std::path::Component::Normal(name) => name
                .to_str()
                .filter(|name| name.ends_with('.') || name.ends_with(' ')),
            _ => None,
        })
    {
        return Err(format!(
            "{}: the name \"{name}\" ends with a dot or a space, which Windows does not keep; choose another name",
            path.display()
        ));
    }
    match options.output {
        OutputKind::Iso if path.is_dir() => Err(format!(
            "{}: a folder of that name is there; choose a file name for the image",
            path.display()
        )),
        // M6.1579: the image is not made to replace one it cannot (nor is its read-only setting taken away: it may have
        // been set to keep it).
        OutputKind::Iso if is_read_only_file(path) => Err(read_only_image(path)),
        OutputKind::Folder | OutputKind::Ddp if path.is_file() => Err(format!(
            "{}: a file of that name is there; choose a folder",
            path.display()
        )),
        _ => Ok(()),
    }
}

/// M6.1800: an image of the other kind's disc where an image of a disc of `kind` is built (a DVD's, with its
/// `VIDEO_TS/VIDEO_TS.IFO`, where a Blu-ray is built; a Blu-ray Disc's, with its `BDMV/index.bdmv`, where a DVD is) is
/// not replaced: said before the long part of the build, naming it. It may be the only copy of that disc, as the other
/// kind's folders beside a disc folder ([`other_discs`]), which stay; but an image holds one disc, so the new one cannot
/// go beside it. Both kinds' images of a project were named `<name>.iso` by default, and the one built later took the
/// place of the other without a word (they are named for the kind since). An image of the same kind is a build of the
/// disc again and is replaced, as before, asking nothing; so is a file that is no disc image (it cannot be read as UDF,
/// or holds neither disc).
fn check_other_image(kind: DiscKind, options: &BuildOptions) -> Result<(), String> {
    let path = &options.path;
    if options.output != OutputKind::Iso || !path.is_file() {
        return Ok(());
    }
    let Ok(files) = disccraft_udf::browse::ImageSource::open(std::slice::from_ref(path))
        .and_then(|image| disccraft_udf::browse::list_files(&image))
    else {
        return Ok(());
    };
    let holds = |kind: DiscKind| {
        files
            .iter()
            .any(|file| file.path.eq_ignore_ascii_case(source::start_file(kind)))
    };
    let (other, there, built) = match kind {
        DiscKind::Dvd => (DiscKind::BluRay, BLU_RAY_IMAGE_THERE, "DVD"),
        DiscKind::BluRay => (DiscKind::Dvd, DVD_IMAGE_THERE, "Blu-ray Disc"),
    };
    if holds(other) && !holds(kind) {
        return Err(format!(
            "ISO: {}: {there}, which a {built} build does not replace (it may be the only copy of that disc): choose another file name, or move or delete that image first",
            path.display()
        ));
    }
    Ok(())
}

/// M6.1563: lets the readers of the files that a job converted go when it ends, with the pictures they decoded ahead
/// ([`disccraft_dvd::let_go_of_converted_pictures`]).
struct LetsGoOfPictures;

impl Drop for LetsGoOfPictures {
    fn drop(&mut self) {
        disccraft_dvd::let_go_of_converted_pictures();
    }
}

/// Build a disc output from a project.
pub fn build(project: &Project, options: &BuildOptions) -> Result<BuildReport, String> {
    build_with_progress(project, options, &mut |_, _| {})
}

/// Encore's Transcode Now: makes the transcodes a build with `options` would make, in that build's cache
/// ([`cache_dir`]), without writing a disc. With `only`, just those of the timelines that play that asset.
/// `progress` is called as in [`build_with_progress`].
///
/// # Errors
///
/// The first transcode that fails, as a build would say it.
pub fn transcode_now(
    project: &Project,
    options: &BuildOptions,
    only: Option<disccraft_project::AssetId>,
    progress: &mut dyn FnMut(&str, f32),
) -> Result<(), String> {
    let _lets_go = LetsGoOfPictures;
    let _job = Job::begin();
    let _joined = disccraft_dvd::sync_media_choices(project);
    let expanded = for_job(project, |disc, _| {
        only.is_some_and(|asset| !plays(disc, asset))
    })?;
    let cache = ready_cache(options);
    let _in_use = CacheInUse::new(&cache);
    // (M6.1357: as the build makes them.)
    let expanded =
        disccraft_dvd::with_silent_tracks(&expanded, &cache).map_err(|error| error.to_string())?;
    match expanded.settings.kind {
        DiscKind::Dvd => disccraft_dvd::transcode_now(&expanded, &cache, only, progress)
            .map_err(|error| error.to_string()),
        DiscKind::BluRay => disccraft_bd::transcode_now(&expanded, &cache, only, progress)
            .map_err(|error| error.to_string()),
    }
}

/// What File ▸ Render makes ahead of a build (Encore: Render ▸ Project / Motion Menu / Slideshow).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Render {
    /// Everything a build would transcode (as Transcode Now of every asset).
    Project,
    /// The motion menus' pictures (`Some`: one menu); an HD Blu-ray's at its HD size (M6.387).
    MotionMenus(Option<disccraft_project::MenuId>),
    /// The slideshows (`Some`: one).
    Slideshows(Option<u64>),
}

/// The motion menu `menu` as File ▸ Render ▸ Motion Menu (or a build with `options`) left it in the build's cache,
/// when it is there and still the menu as it is, for the project preview to play (M6.334): its MPEG-2 video, or an
/// HD Blu-ray's pictures in a transport stream (M6.387). `None` for a menu not rendered.
#[must_use]
pub fn rendered_motion_menu(
    project: &Project,
    options: &BuildOptions,
    menu: disccraft_project::MenuId,
) -> Option<std::path::PathBuf> {
    let expanded = for_job(project, |_, left| menu_left_off(left, menu)).ok()?;
    let cache = cache_dir(options);
    match expanded.settings.kind {
        DiscKind::Dvd => disccraft_dvd::rendered_motion_menu(&expanded, menu, &cache),
        DiscKind::BluRay => disccraft_bd::rendered_motion_menu(&expanded, menu, &cache),
    }
}

/// M6.1290: whether each slideshow of `project` is rendered into the cache a build with `options` uses, for the project as
/// it is now (File ▸ Render ▸ Slideshow, or a build that made it); M6.1300: and each slide's tile, what Encore's red or
/// green line over it says (the markers of the pieces it stands for). The files are looked for by the keys the build
/// looks them up by, in the project as [`render`] makes it: a show the build leaves off the disc as File ▸ Render ▸
/// Slideshow makes it alone. None is when there is no cache yet or the project cannot be built as it is. Working the
/// keys out reads every slide's file and probes the project's media for the rates: ask it off the window's thread.
#[must_use]
pub fn rendered_slideshows(
    project: &Project,
    options: &BuildOptions,
) -> std::collections::BTreeMap<u64, RenderedShow> {
    let mut found: std::collections::BTreeMap<u64, RenderedShow> = project
        .slideshows
        .iter()
        .map(|(id, show)| (*id, RenderedShow::not(show)))
        .collect();
    let cache = cache_dir(options);
    if !cache.is_dir() {
        return found;
    }
    let _joined = disccraft_dvd::sync_media_choices(project);
    let Ok((disc, left)) = for_build(project) else {
        return found;
    };
    // (M6.1636: at the rates the build works out, with a Blu-ray's parental versions too: [`as_rated`].)
    let rendered = |project: Project| {
        let project = with_parental(project);
        match project.settings.kind {
            DiscKind::Dvd => disccraft_dvd::rendered_slideshows(&project, &cache),
            DiscKind::BluRay => disccraft_bd::rendered_slideshows(&project, &cache),
        }
    };
    found.extend(rendered(disc));
    let alone: Vec<u64> = found
        .keys()
        .copied()
        .filter(|show| slideshow_left_off(&left, *show))
        .collect();
    if !alone.is_empty()
        && let Ok(whole) = for_job(project, |_, _| true)
    {
        let mut whole = rendered(whole);
        for show in alone {
            if let Some(rendered) = whole.remove(&show) {
                found.insert(show, rendered);
            }
        }
    }
    found
}

/// File ▸ Render: makes `what` into the cache a build with `options` uses, so the build takes it as it is.
/// Returns how many items were made or found ready (0 for [`Render::Project`]).
///
/// # Errors
///
/// The first one that cannot be made, as a build would say it; stopped as [`was_stopped`] tells.
pub fn render(
    project: &Project,
    options: &BuildOptions,
    what: Render,
    progress: &mut dyn FnMut(&str, f32),
) -> Result<usize, String> {
    let _lets_go = LetsGoOfPictures;
    if what == Render::Project {
        return transcode_now(project, options, None, progress).map(|()| 0);
    }
    let _job = Job::begin();
    let _joined = disccraft_dvd::sync_media_choices(project);
    let expanded = for_job(project, |_, left| match what {
        Render::Project => false,
        Render::MotionMenus(only) => only.is_some_and(|menu| menu_left_off(left, menu)),
        Render::Slideshows(only) => only.is_some_and(|show| slideshow_left_off(left, show)),
    })?;
    // M6.1676: the project as the project preview finds its motion menus ([`rendered_motion_menu`]).
    let previewed = expanded.clone();
    // M6.1636: at the rates its build works out, with a Blu-ray's parental versions ([`as_rated`]): its build took no
    // slideshow rendered for a disc they made tight.
    let expanded = with_parental(expanded);
    let cache = ready_cache(options);
    let _in_use = CacheInUse::new(&cache);
    // M6.1676: the menus it makes are named in the cache by that project too (it is another with parental versions).
    let _preview_names = disccraft_dvd::PreviewNames::of(previewed, &cache);
    match what {
        Render::Project => Ok(0),
        Render::MotionMenus(only) => match expanded.settings.kind {
            DiscKind::Dvd => disccraft_dvd::render_motion_menus(&expanded, &cache, only, progress)
                .map_err(|error| error.to_string()),
            DiscKind::BluRay => {
                disccraft_bd::render_motion_menus(&expanded, &cache, only, progress)
                    .map_err(|error| error.to_string())
            }
        },
        Render::Slideshows(only) => match expanded.settings.kind {
            DiscKind::Dvd => disccraft_dvd::render_slideshows(&expanded, &cache, only, progress)
                .map_err(|error| error.to_string()),
            DiscKind::BluRay => disccraft_bd::render_slideshows(&expanded, &cache, only, progress)
                .map_err(|error| error.to_string()),
        },
    }
}

/// Encore's Revert to Original: removes `asset`'s transcodes from the cache a build with `options` uses, so that
/// its status is "Untranscoded" again and the next build (or Transcode Now) converts it anew. Returns how many
/// files went.
///
/// # Errors
///
/// When the asset does not exist or the cache folder cannot be read.
pub fn revert_to_original(
    project: &Project,
    options: &BuildOptions,
    asset: disccraft_project::AssetId,
) -> Result<usize, String> {
    revert_to_original_of(project, options, &[asset])
}

/// M6.1722: [`revert_to_original`] of each of `assets` (Encore's of the assets chosen), the project as its build rates it
/// made once and the rates worked out once: each went through the whole project for them (3 seconds for a video of an HD
/// Blu-ray of 1,000, each in a title of its own, in a test build).
///
/// # Errors
///
/// When an asset does not exist or the cache folder cannot be read.
pub fn revert_to_original_of(
    project: &Project,
    options: &BuildOptions,
    assets: &[disccraft_project::AssetId],
) -> Result<usize, String> {
    // M6.1731: none, when one of them is not there: what was made of the others went first (a Blu-ray's HD video, of a video
    // whose transcode is located what was made of its own file), and then it said that it failed, as one alone that is not
    // there does, which took nothing out.
    if assets
        .iter()
        .any(|asset| !project.assets.contains_key(asset))
    {
        return Err(
            disccraft_dvd::DvdError::Invalid("asset does not exist".to_string()).to_string(),
        );
    }
    // (The files of the project, which the project as rated and the keys of what was made of them ask about, looked at
    // once.)
    let _look = disccraft_dvd::OneLook::new();
    let cache = cache_dir(options);
    // (M6.1636: what the build made, at the rates it works out: [`as_rated`]. Of a video whose transcoded file is located,
    // what was made of its own file, as before: the build has the located file in its place.)
    let located = |asset: &disccraft_project::AssetId| {
        (project.assets.get(asset))
            .and_then(|found| found.located(project.settings.kind))
            .is_some_and(|located| Path::new(&located.video).is_file())
    };
    let (as_it_is, rated): (Vec<_>, Vec<_>) = assets.iter().copied().partition(located);
    let revert = |project: &Project, assets: &[disccraft_project::AssetId]| match assets {
        [] => Ok(0),
        _ => match project.settings.kind {
            DiscKind::Dvd => disccraft_dvd::revert_transcodes_of(project, &cache, assets)
                .map_err(|error| error.to_string()),
            DiscKind::BluRay => disccraft_bd::revert_transcodes_of(project, &cache, assets)
                .map_err(|error| error.to_string()),
        },
    };
    let removed = revert(project, &as_it_is)?;
    let more = match rated.is_empty() {
        true => 0,
        false => revert(&as_rated(project), &rated)?,
    };
    Ok(removed.saturating_add(more))
}

/// The step [`build_with_progress`] names while it writes the disc image (after the folder).
pub const STEP_IMAGE: &str = "disc image";

/// Like [`build`], telling `progress` what it is doing as it goes: the name of the media it is transcoding (or
/// [`STEP_IMAGE`]) and how far that is, from 0 to 1. `progress` is called on the calling thread.
pub fn build_with_progress(
    project: &Project,
    options: &BuildOptions,
    progress: &mut dyn FnMut(&str, f32),
) -> Result<BuildReport, String> {
    let _lets_go = LetsGoOfPictures;
    let started = Instant::now();
    let _job = Job::begin();
    // M6.1616: the keys of the rates the build works out, and what they take off, for a disc that comes out too large.
    let _fit_watch = disccraft_dvd::FitWatch::new();
    let _ = layer::too_large_image();
    let asked = project;
    let _joined = disccraft_dvd::sync_media_choices(project);
    let (mut expanded, left_off) = for_build(project)?;
    // M6.1676: the project as the project preview finds its motion menus ([`rendered_motion_menu`]).
    let previewed = expanded.clone();
    if expanded.settings.audio_language.is_none() {
        expanded
            .settings
            .audio_language
            .clone_from(&options.audio_language);
    }
    let cache = ready_cache(options);
    let _in_use = CacheInUse::new(&cache);
    // M6.1676: the motion menus it makes are named in its cache by that project too: the preview did not find them once
    // the build gave the audio a language, or a timeline of sound alone black.
    let _preview_names = disccraft_dvd::PreviewNames::of(previewed, &cache);
    // M6.1499: another build that writes the same disc now stops this one; what builds that ended with their program left
    // half made in the cache goes.
    let _writing = writing::Writing::take(options, None)?;
    let _ = disccraft_dvd::cache::remove_stale_parts(&cache);
    // M6.1357: an audio track left empty plays a moment of silence.
    let expanded =
        disccraft_dvd::with_silent_tracks(&expanded, &cache).map_err(|error| error.to_string())?;
    let project = expanded.as_ref();
    // M6.630: the build's own cache (not one named for builds to share) keeps only what this build uses.
    let tracking = options
        .cache
        .is_none()
        .then(|| disccraft_dvd::cache::track(&cache));
    // M6.1499: what a file the build reads that went or changed while it ran did is said with the error it ended with.
    let watched = disccraft_dvd::Watched::of(project);
    let built = build_output(project, options, (cache.as_path(), started), progress)
        .map(|report| BuildReport {
            left_off,
            other_discs: other_discs(project.settings.kind, options),
            fitted_bytes: disccraft_dvd::FitWatch::taken_off(),
            // M6.1616: worked out only for a disc that does not fit (after its build, on the build's thread).
            fit: (report.over_bytes > 0)
                .then(|| disccraft_dvd::disc_fit(asked, report.over_bytes))
                .flatten(),
            ..report
        })
        .map_err(|error| {
            if was_stopped(&error) {
                error
            } else {
                watched.told(error)
            }
        });
    // M6.1633: an image or a DDP image larger than two layers is not made, and so there was no Build Again to Fit (a folder
    // had it): the lower rates that make the disc fit are worked out as for one that came out larger than the project's,
    // here (on the build's thread), and kept for its error ([`fit_after`]).
    if let Err(error) = &built
        && let Some(bytes) = layer::too_large_image()
    {
        let holds = asked
            .settings
            .capacity
            .bytes()
            .min(two_layer_sectors() * 2048);
        if let Some(fit) = disccraft_dvd::disc_fit(asked, bytes.saturating_sub(holds)) {
            keep_fit(error, fit);
        }
    }
    if built.is_ok()
        && let Some(tracking) = tracking
    {
        let _ = tracking.prune();
        if options.project_cache.is_some() {
            remove_output_cache(options);
        }
    }
    built
}

/// M6.1633: the lower rates that would make the discs of the builds that stopped as their DVD image is larger than two
/// layers fit, by the error each ended with, the latest last.
static STOPPED_FITS: std::sync::Mutex<Vec<(String, disccraft_dvd::DiscFit)>> =
    std::sync::Mutex::new(Vec::new());

/// How many of [`STOPPED_FITS`] are kept (a few builds side by side).
const STOPPED_FITS_KEPT: usize = 8;

/// M6.1633: keeps `fit` for the build that ended with `error` ([`fit_after`]).
fn keep_fit(error: &str, fit: disccraft_dvd::DiscFit) {
    if let Ok(mut kept) = STOPPED_FITS.lock() {
        kept.retain(|(said, _)| said != error);
        kept.push((error.to_owned(), fit));
        let over = kept.len().saturating_sub(STOPPED_FITS_KEPT);
        kept.drain(..over);
    }
}

/// M6.1633: the lower rates that would make the disc of the build that ended with `error` fit, when it ended so as its
/// DVD image or DDP image came out larger than a dual-layer DVD holds (which cannot be made, M6.1569), worked out as for a
/// disc that came out larger than the project's ([`BuildReport::fit`]: [`disccraft_dvd::DiscFit::remember`] keeps them for
/// the next build). `error` may say more after the build's words. `None` for any other error, and where lower rates would
/// not make it fit.
#[must_use]
pub fn fit_after(error: &str) -> Option<disccraft_dvd::DiscFit> {
    let kept = STOPPED_FITS.lock().ok()?;
    let mut found = kept.iter().rev();
    found
        .find(|(said, _)| error.contains(said.as_str()))
        .map(|(_, fit)| fit.clone())
}

/// [`fit_after`] says `fit` of `error` (for the tests of what shows it).
#[doc(hidden)]
pub fn keep_fit_for_tests(error: &str, fit: disccraft_dvd::DiscFit) {
    keep_fit(error, fit);
}

/// M6.1616: [`build_with_progress`], built again at lower rates when the disc does not fit and they would make it
/// ([`BuildReport::fit`]; M6.1633: or, of a DVD image larger than two layers, [`fit_after`] its error), at most `most`
/// times (`build.start`'s `fit`, `disccraft-cli build --fit`). Each plan is kept for the project as it is
/// ([`disccraft_dvd::DiscFit::remember`]). Returns the last build's report and how many times the disc was built again.
///
/// # Errors
///
/// The last build's, as [`build_with_progress`] says it.
pub fn build_to_fit(
    project: &Project,
    options: &BuildOptions,
    most: u64,
    progress: &mut dyn FnMut(&str, f32),
) -> Result<(BuildReport, u64), String> {
    let mut rebuilt = 0;
    loop {
        let built = build_with_progress(project, options, progress);
        let fit = match &built {
            Ok(report) => report.fit.clone(),
            Err(error) => fit_after(error),
        };
        match fit {
            Some(fit) if rebuilt < most => {
                fit.remember();
                rebuilt += 1;
            }
            _ => return built.map(|report| (report, rebuilt)),
        }
    }
}

/// M6.633: a build whose cache is its project's leaves nothing beside the output: the cache earlier builds kept
/// there (`disccraft-cache` in the disc folder, or in `<name>.files` beside an image) goes, and so does a
/// `<name>.files` left empty.
fn remove_output_cache(options: &BuildOptions) {
    let old = output_cache_dir(options);
    if old == cache_dir(options) {
        return;
    }
    let _ = std::fs::remove_dir_all(&old);
    if !matches!(options.output, OutputKind::Folder)
        && let Some(files) = old.parent()
        && std::fs::read_dir(files).is_ok_and(|mut entries| entries.next().is_none())
    {
        let _ = std::fs::remove_dir(files);
    }
}

/// The build of [`build_with_progress`] after its preparation: the output `options` asks for.
fn build_output(
    project: &Project,
    options: &BuildOptions,
    at: (&Path, Instant),
    progress: &mut dyn FnMut(&str, f32),
) -> Result<BuildReport, String> {
    check_output_path(options)?;
    check_other_image(project.settings.kind, options)?;
    // The ROM content is read before the long part of the build, so a folder that is gone is said at once.
    let rom = rom_tree(project)?;
    // M6.691: and a name an image's file system cannot hold, which was said once the image was written (after
    // every transcode); a disc folder keeps it, as the disk it is on does.
    if matches!(options.output, OutputKind::Iso | OutputKind::Ddp) {
        check_rom_names(&rom)?;
    }
    match (project.settings.kind, options.output) {
        (DiscKind::Dvd, OutputKind::Folder) => {
            let mut report = build_dvd_folder(project, (&options.path, &rom), at, progress)?;
            let rom_bytes = copy_rom(project, &rom, &options.path)
                .inspect_err(|_| unfinish_folder(&options.path, DiscKind::Dvd))?;
            report.total_bytes = report.total_bytes.saturating_add(rom_bytes);
            Ok(report)
        }
        (DiscKind::Dvd, OutputKind::Iso) => {
            build_dvd_iso(project, (&options.path, &rom), at, progress)
        }
        (DiscKind::BluRay, OutputKind::Folder) => {
            let mut report = build_bd_folder(project, &options.path, at, progress)?;
            // (An image of it would be this large; what cannot be told is not told.)
            let sectors = bd_image_files(&options.path, &rom).and_then(|(files, dirs)| {
                udf250_iso_sectors(&files, &dirs).map_err(|error| error.to_string())
            });
            // (M6.1577: what cannot be laid out, a ROM name too long for an image, is held at its files, the ROM
            // content's too.)
            let disc = sectors.map_or_else(
                |_| report.total_bytes.saturating_add(rom_file_bytes(&rom)),
                |sectors| u64::from(sectors) * 2048,
            );
            note_size(project, &mut report, disc);
            let rom_bytes = copy_rom(project, &rom, &options.path)
                .inspect_err(|_| unfinish_folder(&options.path, DiscKind::BluRay))?;
            report.total_bytes = report.total_bytes.saturating_add(rom_bytes);
            Ok(report)
        }
        (DiscKind::BluRay, OutputKind::Iso) => {
            build_bd_iso(project, (&options.path, &rom), at, progress)
        }
        (DiscKind::Dvd, OutputKind::Ddp) => {
            build_dvd_ddp(project, (&options.path, &rom), at, progress)
        }
        (DiscKind::BluRay, OutputKind::Ddp) => Err(
            "a DDP image is made for a DVD only (as in Encore): build a Blu-ray folder or image"
                .to_string(),
        ),
    }
}

/// The name of a DDP image's folder (the disc's name when it has none).
fn ddp_name(dir: &Path) -> &str {
    dir.file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or("disc")
}

/// Where a DDP image's VIDEO_TS folder is built: `<name>.files` beside the DDP folder.
fn work_folder(dir: &Path) -> PathBuf {
    dir.with_file_name(disccraft_project::fitted_name(ddp_name(dir), ".files"))
}

/// M6.684: the file a disc image is written to until it is whole: `<name>.part` beside it (`disc.iso.part`). A
/// build stopped, failed or ended with the program (closed, crashed) part way through the image never leaves a file
/// at the image's own name that is not a whole image, and the image an earlier build made stays until the new one
/// takes its place. One left by a build that ended with the program is written over by the next.
fn image_part(image: &Path) -> PathBuf {
    let name = image
        .file_name()
        .map_or_else(|| std::ffi::OsString::from("disc.iso"), ToOwned::to_owned);
    // M6.681: within the file system's 255 characters, as the image's other companions.
    match name.to_str() {
        Some(name) => image.with_file_name(disccraft_project::fitted_name(name, ".part")),
        None => {
            let mut name = name;
            name.push(".part");
            image.with_file_name(name)
        }
    }
}

/// Puts the whole image `part` in place of `image` (an earlier build's goes). When it cannot (the image is open in
/// a player: M6.1183, another program that reads it for a moment is waited out, a few seconds), the part goes and
/// the build says so.
fn publish_image(part: &Path, image: &Path) -> Result<(), String> {
    disccraft_project::finish_file(part, image).map_err(|error| {
        let _ = std::fs::remove_file(part);
        // M6.1579: one made read-only while the build ran (the build refuses one that is at its start).
        if is_read_only_file(image) {
            return read_only_image(image);
        }
        format!("ISO: {}: {error}", image.display())
    })
}

/// M6.1579: whether `path` is a file (not a link) that is read-only.
fn is_read_only_file(path: &Path) -> bool {
    std::fs::symlink_metadata(path)
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().readonly())
}

/// M6.1579: the error of an image at `image` that is read-only ([`READ_ONLY_IMAGE`]), with what to do.
fn read_only_image(image: &Path) -> String {
    format!(
        "ISO: {}: {READ_ONLY_IMAGE}, so the build cannot replace it: clear its read-only setting, or choose another file name",
        image.display()
    )
}

/// M6.632: once the image is written, the disc folder it was made from (`own`: `VIDEO_TS` / `BDMV`, as large as the
/// image) goes from `folder` (`<name>.files`); the build's transcode cache stays there for the next build, and the
/// folder goes when nothing is left in it (a cache of its own elsewhere). The preview reads the image itself.
fn remove_disc_folder(folder: &Path, own: &[&str]) {
    for name in own {
        let _ = std::fs::remove_dir_all(folder.join(name));
    }
    if std::fs::read_dir(folder).is_ok_and(|mut entries| entries.next().is_none()) {
        let _ = std::fs::remove_dir(folder);
    }
}

/// M6.1052: what is done with a file once it is in the image: one of the disc folder in `folder` (`own`: as for
/// [`remove_disc_folder`]) goes at once, so that the disc is not on the drive twice until the image is whole.
fn once_in_the_image(folder: &Path, own: &[&str]) -> impl Fn(&Path) + use<> {
    let own: Vec<PathBuf> = own.iter().map(|name| folder.join(name)).collect();
    move |file| {
        if own.iter().any(|own| file.starts_with(own)) {
            let _ = std::fs::remove_file(file);
        }
    }
}

/// The project's ROM content (Encore's DVD-ROM / BD-ROM content: files a computer sees beside the video) as files
/// and folders of the disc's root; none when the project has none.
///
/// # Errors
///
/// As [`Project::disc_rom_content`].
fn rom_tree(project: &Project) -> Result<TreeContent, String> {
    let content = project.disc_rom_content()?;
    Ok(TreeContent {
        files: content
            .files
            .into_iter()
            .map(|file| TreeFile {
                path: file.path,
                source: file.source,
            })
            .collect(),
        folders: content.folders,
    })
}

/// The first ROM content file (or folder) whose path holds a name too long for a disc image's UDF file system (M6.691: 127
/// characters of a Japanese name, 254 of a Latin one), as the message the build gives.
fn check_rom_names(rom: &TreeContent) -> Result<(), String> {
    let files = rom.files.iter().map(|file| &file.path);
    match files.chain(&rom.folders).find(|path| {
        path.split('/')
            .any(|name| !disccraft_udf::desc::name_fits(name))
    }) {
        Some(path) => Err(format!(
            "ROM content: \"{path}\": a name is too long for a disc's file system ({}); shorten it",
            disccraft_udf::desc::NAME_LIMIT
        )),
        None => Ok(()),
    }
}

/// M6.689: a disc folder whose ROM content was cut short (stopped between its files, or a file that could not be
/// copied) is made to look as unfinished as one stopped before its navigation (M6.684): the file a player starts
/// from goes with its backup (DVD `VIDEO_TS/VIDEO_TS.IFO` and `.BUP`, Blu-ray `BDMV/index.bdmv` and
/// `BDMV/BACKUP/index.bdmv`), so neither a player nor a later step takes the folder for a whole disc. The streams and
/// the ROM files already copied stay; the next build writes over them.
fn unfinish_folder(root: &Path, kind: DiscKind) {
    let starts: &[&[&str]] = match kind {
        DiscKind::Dvd => &[&["VIDEO_TS", "VIDEO_TS.IFO"], &["VIDEO_TS", "VIDEO_TS.BUP"]],
        DiscKind::BluRay => &[&["BDMV", "index.bdmv"], &["BDMV", "BACKUP", "index.bdmv"]],
    };
    for parts in starts {
        let mut path = root.to_path_buf();
        path.extend(parts.iter());
        let _ = std::fs::remove_file(path);
    }
}

/// Copies a file with its date, as the disc images have it (M6.902): Windows does, the other systems do not.
fn copy_dated(from: &Path, to: &Path) -> std::io::Result<u64> {
    let copied = std::fs::copy(from, to)?;
    if let Ok(modified) = std::fs::metadata(from).and_then(|data| data.modified()) {
        let _ = std::fs::File::options()
            .write(true)
            .open(to)
            .and_then(|file| file.set_modified(modified));
    }
    Ok(copied)
}

/// Copies the ROM content into the disc folder `root` (beside `VIDEO_TS` / `BDMV`) and returns its bytes.
fn copy_rom(project: &Project, rom: &TreeContent, root: &Path) -> Result<u64, String> {
    if rom.files.is_empty() && rom.folders.is_empty() {
        return Ok(0);
    }
    // A disc folder inside the content folder would become part of the content of the next build.
    let content = project.settings.rom_content.as_deref().unwrap_or_default();
    if let (Ok(content), Ok(root)) = (Path::new(content).canonicalize(), root.canonicalize())
        && root.starts_with(&content)
    {
        return Err(
            "the output folder is inside the ROM content folder; choose another place".to_string(),
        );
    }
    for folder in &rom.folders {
        let mut target = root.to_path_buf();
        target.extend(folder.split('/'));
        std::fs::create_dir_all(&target)
            .map_err(|e| format!("ROM content: {}: {e}", target.display()))?;
    }
    let mut bytes = 0_u64;
    for file in &rom.files {
        stop_before_step()?;
        let mut target = root.to_path_buf();
        target.extend(file.path.split('/'));
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        let same = matches!(
            (file.source.canonicalize(), target.canonicalize()),
            (Ok(source), Ok(target)) if source == target
        );
        let copied = if same {
            std::fs::metadata(&target).map(|metadata| metadata.len())
        } else {
            // M6.689: a copy that failed part way leaves no part of the file under its name.
            copy_dated(&file.source, &target).inspect_err(|_| {
                let _ = std::fs::remove_file(&target);
            })
        }
        .map_err(|e| format!("ROM content: {}: {e}", file.source.display()))?;
        bytes = bytes.saturating_add(copied);
    }
    Ok(bytes)
}

fn build_bd_folder(
    project: &Project,
    path: &Path,
    (cache, started): (&Path, Instant),
    progress: &mut dyn FnMut(&str, f32),
) -> Result<BuildReport, String> {
    match catch_unwind(AssertUnwindSafe(|| {
        build_bdmv_with(project, path, cache, &mut *progress)
    })) {
        Ok(Ok(report)) => Ok(report_from_bd(project, report, started)),
        Ok(Err(err)) => Err(err.to_string()),
        Err(_) => Err("internal error during build".to_string()),
    }
}

/// A clip of a Blu-ray image of fewer bytes than this is in the disc folder until it is copied ([`build_bdmv_for_image`]).
const LEAST_APART: u64 = if cfg!(test) { 0 } else { 64_000_000 };

/// Build the `BDMV` folder next to the image (`<name>.files`), then write a UDF 2.50 image of it. The titles' large clips
/// are written only where the image has them, and what is in the folder goes as it gets there (M6.1052: the disc was on the
/// drive twice, and written twice).
fn build_bd_iso(
    project: &Project,
    (iso, rom): (&Path, &TreeContent),
    (cache, started): (&Path, Instant),
    progress: &mut dyn FnMut(&str, f32),
) -> Result<BuildReport, String> {
    let stem = image_stem(iso);
    let folder = image_folder(iso);
    let (report, clips) = catch_unwind(AssertUnwindSafe(|| {
        build_bdmv_for_image(project, &folder, (cache, LEAST_APART), &mut *progress)
    }))
    .map_err(|_| "internal error during build".to_string())
    .and_then(|built| built.map_err(|error| error.to_string()))
    // M6.1102: what there is of the disc folder is no use to anyone (the transcode cache stays).
    .inspect_err(|_| remove_disc_folder(&folder, &BD_ROOT_NAMES))?;
    let mut report = report_from_bd(project, report, started);
    progress(STEP_IMAGE, 0.0);
    stop_before_step().inspect_err(|_| remove_disc_folder(&folder, &BD_ROOT_NAMES))?;
    let (files, dirs) = bd_image_files(&folder, rom)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
    // M6.684: written beside the image and put in its place once whole.
    let part = image_part(iso);
    let copied = once_in_the_image(&folder, &BD_ROOT_NAMES);
    let made = clips.into_iter().map(|clip| MadeFile {
        path: clip.path().to_string(),
        size: clip.bytes(),
        write: {
            let clip = Mutex::new(Some(clip));
            Box::new(move |out| {
                // (It goes once it is written, with what was read ahead of its streams.)
                let clip = clip.lock().ok().and_then(|mut clip| clip.take());
                let clip = clip.ok_or_else(|| "written twice".to_string())?;
                clip.write(out).map_err(|error| error.to_string())
            })
        },
    });
    let making = Making {
        made: made.collect(),
        copied: Some(&copied),
    };
    let label = disc_label(project, stem);
    let iso_report = catch_unwind(AssertUnwindSafe(|| {
        write_udf250_iso_making(&files, &dirs, &making, &label, &part, now)
    }))
    .map_err(|_| "internal error while writing the ISO image".to_string())
    .and_then(|written| written.map_err(|e| format!("ISO: {e}")))
    .inspect_err(|_| {
        // What was written of the image is no image: it is not left for a player to open. Nor is the disc folder
        // it was made from (M6.681: as large as the disc; the transcode cache in `<name>.files` stays).
        let _ = std::fs::remove_file(&part);
        remove_disc_folder(&folder, &BD_ROOT_NAMES);
    })?;
    let published = publish_image(&part, iso);
    remove_disc_folder(&folder, &BD_ROOT_NAMES);
    published?;
    progress(STEP_IMAGE, 1.0);
    report.output = iso.to_path_buf();
    report.total_bytes = u64::from(iso_report.sectors) * 2048;
    let bytes = report.total_bytes;
    note_size(project, &mut report, bytes);
    report.seconds = started.elapsed().as_secs_f64();
    Ok(report)
}

/// The files and the directories of the image of the Blu-ray in `folder` with the ROM content `rom`.
fn bd_image_files(
    folder: &Path,
    rom: &TreeContent,
) -> Result<(Vec<TreeFile>, Vec<String>), String> {
    let mut files = Vec::new();
    collect_tree(folder, &folder.join("BDMV"), &mut files)?;
    // The directories that stay empty (AUXDATA, BDJO, JAR, META, CERTIFICATE) are in the image as in the folder.
    let mut dirs = Vec::new();
    collect_dirs(folder, &folder.join("BDMV"), &mut dirs)?;
    // The BD-J signing folder (named CERTIFICATE on the disc). Not named so here: code scanning takes a variable
    // called that for a certificate, and the folder's path in an error message for one written to a log.
    // M6.754: with its files (`id.bdmv` and its copy in BACKUP, M6.626), which the image left out.
    let signing_folder = folder.join("CERTIFICATE");
    if signing_folder.is_dir() {
        dirs.push("CERTIFICATE".to_string());
        collect_dirs(folder, &signing_folder, &mut dirs)?;
        collect_tree(folder, &signing_folder, &mut files)?;
    }
    files.extend(rom.files.iter().cloned());
    dirs.extend(rom.folders.iter().cloned());
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok((files, dirs))
}

/// List every file below `dir` with its path relative to `root` ('/' separated).
fn collect_tree(root: &Path, dir: &Path, out: &mut Vec<TreeFile>) -> Result<(), String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in entries {
        let path = entry.map_err(|e| format!("{}: {e}", dir.display()))?.path();
        if path.is_dir() {
            collect_tree(root, &path, out)?;
        } else {
            let relative = path
                .strip_prefix(root)
                .map_err(|e| format!("{}: {e}", path.display()))?;
            let parts: Vec<String> = relative
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect();
            out.push(TreeFile {
                path: parts.join("/"),
                source: path,
            });
        }
    }
    Ok(())
}

/// The directories under `dir` (paths relative to `root`, with `/`), whether files are in them or not.
fn collect_dirs(root: &Path, dir: &Path, out: &mut Vec<String>) -> Result<(), String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in entries {
        let path = entry.map_err(|e| format!("{}: {e}", dir.display()))?.path();
        if path.is_dir() {
            let relative = path
                .strip_prefix(root)
                .map_err(|e| format!("{}: {e}", path.display()))?;
            let parts: Vec<String> = relative
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect();
            out.push(parts.join("/"));
            collect_dirs(root, &path, out)?;
        }
    }
    Ok(())
}

/// The volume label of an image: the disc name as it is, Japanese included (the UDF volume identifier keeps its
/// case, spaces and characters, as Encore writes it; the image writer makes the ISO 9660 one of d-characters from it,
/// or from the file name), at most 30 characters; the file name when the disc has no name.
fn disc_label(project: &Project, stem: &str) -> String {
    let name = project.settings.name.trim();
    if name.is_empty() {
        volume_label(stem)
    } else {
        name.chars().take(30).collect()
    }
}

/// The volume label made from an image's name, at most 32 characters: ASCII letters in upper case, digits, and (M6.681)
/// the letters and digits of other scripts as they are (a Japanese name was all `_`); anything else `_`. The image
/// keeps it as it is on UDF, and makes the ISO 9660 one its own way (d-characters).
fn volume_label(stem: &str) -> String {
    stem.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_uppercase()
            } else if !c.is_ascii() && c.is_alphanumeric() {
                c
            } else {
                '_'
            }
        })
        .take(32)
        .collect()
}

fn report_from_bd(project: &Project, report: BdBuildReport, started: Instant) -> BuildReport {
    // Report the disc root (the folder that holds BDMV): players open that folder, not BDMV itself.
    let output = report
        .bdmv
        .parent()
        .map_or_else(|| report.bdmv.clone(), Path::to_path_buf);
    BuildReport {
        output,
        titles: report.titles.len(),
        chapters: report.titles.iter().map(|title| title.chapters).sum(),
        total_bytes: report.total_bytes,
        seconds: started.elapsed().as_secs_f64(),
        layer_break: None,
        left_off: Vec::new(),
        warnings: (report.late.iter())
            .map(|late| Problem {
                severity: Severity::Warning,
                code: "timelineBitrateTooHigh".to_owned(),
                message: format!("timeline {} {}", late.timeline.0, late.problem(project)),
            })
            // M6.1679: and the video kept over its bit rate for want of room.
            .chain(report.kept_over.iter().map(|kept| Problem {
                severity: Severity::Warning,
                code: VIDEO_KEPT_OVER.to_owned(),
                message: format!("timeline {} {}", kept.timeline.0, kept.problem()),
            }))
            .collect(),
        other_discs: Vec::new(),
        over_bytes: 0,
        fit: None,
        fitted_bytes: 0,
    }
}

fn build_dvd_folder(
    project: &Project,
    (path, rom): (&Path, &TreeContent),
    (cache, started): (&Path, Instant),
    progress: &mut dyn FnMut(&str, f32),
) -> Result<BuildReport, String> {
    let mut report = build_video_ts_checked(project, path, cache, progress, None)?;
    // M6.1483: a DVD-9's folder has the cell of its automatic layer break where its image (with `rom`) would make one
    // (no cell starts between its middle and the end of layer 0), as Encore CS6's has: the folder is built again with
    // it then (where it goes is worked out of the folder's files as an image of them would have them).
    let dual = project.settings.capacity == disccraft_project::Capacity::Dvd9
        && project.settings.layer_break.is_none();
    if dual && let Some(at) = planned_break(project, (path, rom), (&report, &[]))? {
        report = build_video_ts_checked(project, path, cache, progress, Some(at))?;
    }
    // (What cannot be laid out is held at its files, M6.1577: the ROM content's too, which is copied after.)
    let disc = dvd_folder_on_disc(project, (path, rom), &report)
        .unwrap_or_else(|_| report.total_bytes.saturating_add(rom_file_bytes(rom)));
    let mut report = report_from_dvd(&report, started);
    note_size(project, &mut report, disc);
    Ok(report)
}

/// M6.1569: the bytes an image of the built `folder` (`dvd`) with `rom` would have, as [`write_dvd_image_with_break`]
/// writes it: a dual-layer one's title set moved so that its layer break starts an ECC block.
fn dvd_folder_on_disc(
    project: &Project,
    (folder, rom): (&Path, &TreeContent),
    dvd: &DvdBuildReport,
) -> Result<u64, String> {
    let files = video_ts_files(folder, &[])?;
    let before = unused_before(&files, &[]);
    let placed = layer::Placed::new(&files, &before, (rom, &[]))?;
    // (A folder whose image could have no layer break is as large all the same.)
    let found = layer::layer_break(project, dvd, &placed).ok().flatten();
    let gap = found.map_or(0, |found| {
        (ECC_BLOCK_SECTORS - found.sector % ECC_BLOCK_SECTORS) % ECC_BLOCK_SECTORS
    });
    Ok((u64::from(placed.sectors()) + u64::from(gap)) * 2048)
}

/// The VIDEO_TS build, with a panic reported as an error; with the layer break the build puts itself `at`.
fn build_video_ts_checked(
    project: &Project,
    path: &Path,
    cache: &Path,
    progress: &mut dyn FnMut(&str, f32),
    at: Option<BreakAt>,
) -> Result<DvdBuildReport, String> {
    let result = catch_unwind(AssertUnwindSafe(|| {
        build_video_ts_breaking(project, path, cache, &mut *progress, at)
    }));
    match result {
        Ok(Ok(report)) => Ok(report),
        Ok(Err(err)) => Err(dvd_error_message(project, &err)),
        Err(_) => Err("internal error during build".to_string()),
    }
}

/// [`build_video_ts_checked`] for a disc image (M6.1214): the titles' VOBs are not in the folder, and are given back to be
/// written where the image has them.
fn build_video_ts_for_image_checked(
    project: &Project,
    path: &Path,
    cache: &Path,
    progress: &mut dyn FnMut(&str, f32),
    at: Option<BreakAt>,
) -> Result<(DvdBuildReport, Vec<VobsForImage>), String> {
    let result = catch_unwind(AssertUnwindSafe(|| {
        build_video_ts_for_image_breaking(project, path, cache, &mut *progress, at)
    }));
    match result {
        Ok(Ok(built)) => Ok(built),
        Ok(Err(err)) => Err(dvd_error_message(project, &err)),
        Err(_) => Err("internal error during build".to_string()),
    }
}

/// [`build_video_ts_for_image_checked`] for the disc image of `folder` with `rom`: built again with a cell of its own
/// where the image's automatic layer break goes, when no cell starts there (M6.1483, [`layer::auto_break`]: Encore CS6
/// makes one; the build stopped).
fn built_for_image(
    project: &Project,
    (folder, rom): (&Path, &TreeContent),
    cache: &Path,
    progress: &mut dyn FnMut(&str, f32),
) -> Result<(DvdBuildReport, Vec<VobsForImage>), String> {
    let (dvd, vobs) = build_video_ts_for_image_checked(project, folder, cache, progress, None)?;
    match planned_break(project, (folder, rom), (&dvd, &vobs))? {
        None => Ok((dvd, vobs)),
        Some(at) => {
            // (What was read for the first goes before the second is made.)
            drop(vobs);
            build_video_ts_for_image_checked(project, folder, cache, progress, Some(at))
        }
    }
}

/// Where the build puts the automatic layer break of the disc image of the built `folder` (`dvd`; its titles' VOBs
/// `vobs` made where the image has them, none when they are all in the folder) with `rom` itself
/// ([`layer::auto_break`]).
fn planned_break(
    project: &Project,
    (folder, rom): (&Path, &TreeContent),
    (dvd, vobs): (&DvdBuildReport, &[VobsForImage]),
) -> Result<Option<BreakAt>, String> {
    let files = video_ts_files(folder, vobs)?;
    let before = unused_before(&files, &[]);
    let placed = layer::Placed::new(&files, &before, (rom, vobs))?;
    layer::auto_break(project, dvd, &placed)
}

fn build_dvd_iso(
    project: &Project,
    (iso, rom): (&Path, &TreeContent),
    (cache, started): (&Path, Instant),
    progress: &mut dyn FnMut(&str, f32),
) -> Result<BuildReport, String> {
    let stem = image_stem(iso);
    let folder = image_folder(iso);
    // M6.1102: one that fails halfway leaves none of it. M6.1214: the titles' VOBs are written only into the image.
    let (dvd, vobs) = built_for_image(project, (&folder, rom), cache, progress)
        .inspect_err(|_| remove_disc_folder(&folder, &DVD_ROOT_NAMES))?;
    let mut report = report_from_dvd(&dvd, started);
    progress(STEP_IMAGE, 0.0);
    stop_before_step().inspect_err(|_| remove_disc_folder(&folder, &DVD_ROOT_NAMES))?;
    // M6.684: written beside the image and put in its place once whole (the layer break is found in it there).
    let part = image_part(iso);
    let (sectors, layer_break) = write_dvd_image_with_break(
        (project, &dvd, vobs),
        (&folder, rom, &disc_label(project, stem)),
        (&part, None),
        &layer_break_note(iso, stem),
    )
    // M6.681: an image that could not be written leaves no disc folder beside it (the transcode cache stays).
    .inspect_err(|_| {
        let _ = std::fs::remove_file(&part);
        remove_disc_folder(&folder, &DVD_ROOT_NAMES);
    })?;
    let published = publish_image(&part, iso);
    remove_disc_folder(&folder, &DVD_ROOT_NAMES);
    published?;
    progress(STEP_IMAGE, 1.0);
    report.output = iso.to_path_buf();
    report.total_bytes = u64::from(sectors) * 2048;
    let bytes = report.total_bytes;
    note_size(project, &mut report, bytes);
    report.layer_break = layer_break;
    report.seconds = started.elapsed().as_secs_f64();
    Ok(report)
}

/// The sectors of an ECC block: layer 0 of a dual-layer DVD (opposite track path) ends at the end of one (ECMA-267
/// §25), so its layer break is at the start of one.
const ECC_BLOCK_SECTORS: u32 = 16;

/// Writes the DVD image (as [`write_dvd_files`]) and, for a dual-layer one, chooses its layer break (as
/// [`layer::layer_break`], written to `note`) at the start of an ECC block: when the break's cell starts elsewhere, the
/// title set holding it is moved that many sectors later (a gap left before it in the image, its start moved in
/// `VIDEO_TS.IFO` / `.BUP`). The image is written once its break is settled (M6.1010: it was written again for a moved
/// one). The titles' VOBs `vobs` are made where the image has them (M6.1214). With `layers`, a DDP image's folder, a
/// dual-layer image is not written to `image` but straight into its layers' folders there, as a finished DDP image
/// (M6.1214: not copied out of a whole MAIN.DAT). Returns the image's sectors and its layer break.
fn write_dvd_image_with_break(
    (project, dvd, vobs): (&Project, &disccraft_dvd::DvdBuildReport, Vec<VobsForImage>),
    (folder, rom, label): (&Path, &TreeContent, &str),
    (image, layers): (&Path, Option<&Path>),
    note: &Path,
) -> Result<(u32, Option<layer::LayerBreak>), String> {
    let mut gaps: Vec<(String, u32)> = Vec::new();
    // A move can make the automatic choice another cell; a few tries settle it.
    for _ in 0..4 {
        let files = video_ts_files(folder, &vobs)?;
        let before = unused_before(&files, &gaps);
        let placed = layer::Placed::new(&files, &before, (rom, &vobs))?;
        let found = layer::layer_break(project, dvd, &placed)?;
        let off = found
            .as_ref()
            .map_or(0, |found| found.sector % ECC_BLOCK_SECTORS);
        if off == 0 {
            let split = layers.zip(found.as_ref()).map(|(dir, found)| {
                let layout = disccraft_ddp::Layout {
                    sectors: placed.sectors(),
                    layer_break: Some(found.sector),
                };
                (dir, layout)
            });
            let copied = once_in_the_image(folder, &DVD_ROOT_NAMES);
            let making = DvdMaking {
                made: vobs.into_iter().map(made_video).collect(),
                copied: Some(&copied),
            };
            let sectors = match split {
                Some(split) => {
                    write_dvd_layers(&files, rom, label, (image, split), (&before, &making))
                }
                None => write_dvd_files(&files, rom, label, image, (&before, &making)),
            }?;
            if let Some(found) = &found {
                layer::write_note(note, found, project.settings.standard)?;
            }
            return Ok((sectors, found));
        }
        let vts = found
            .and_then(|found| found.place)
            .map(|place| place.vts)
            .ok_or_else(|| "the layer break is at no title cell's start".to_string())?;
        let gap = ECC_BLOCK_SECTORS - off;
        layer::shift_title_sets(&folder.join("VIDEO_TS"), vts, gap)?;
        let name = format!("VTS_{vts:02}_0.IFO");
        match gaps.iter_mut().find(|(file, _)| *file == name) {
            Some((_, sectors)) => *sectors = sectors.saturating_add(gap),
            None => gaps.push((name, gap)),
        }
    }
    Err("the layer break could not be put at the start of an ECC block".to_string())
}

/// The video files of the built `folder` (its VIDEO_TS) and the titles' VOBs that are made as the image is written
/// (`made`, M6.1214: at the paths they would have in it), in the disc's order.
fn video_ts_files(folder: &Path, made: &[VobsForImage]) -> Result<Vec<ImageFile>, String> {
    let video_ts = folder.join("VIDEO_TS");
    let mut names: Vec<String> = std::fs::read_dir(&video_ts)
        .map_err(|e| format!("{}: {e}", video_ts.display()))?
        .filter_map(Result::ok)
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    let made_names = made.iter().flat_map(VobsForImage::files);
    names.extend(made_names.map(|(name, _)| name.clone()));
    Ok(dvd_file_order(&names)
        .into_iter()
        .map(|name| ImageFile {
            source: video_ts.join(&name),
            name,
        })
        .collect())
}

/// The titles' VOBs `vobs` as files of the image that are made where it has them (M6.1214).
fn made_video(vobs: VobsForImage) -> MadeVideo<'static> {
    let files = vobs.files().to_vec();
    let vobs = Mutex::new(Some(vobs));
    MadeVideo {
        files,
        write: Box::new(move |out| {
            // (It goes once it is written, with what was read for it.)
            let vobs = vobs.lock().ok().and_then(|mut vobs| vobs.take());
            let vobs = vobs.ok_or_else(|| "written twice".to_string())?;
            vobs.write(out).map_err(|error| error.to_string())
        }),
    }
}

/// Writes the DVD image of the video files `files` (named as on the disc, in the disc's order), each with `before`
/// unused sectors before it, and the ROM content to `image`, labelled `label`; returns its size in sectors. Those of
/// `making` are made as it is written; `making` is told of each of the others once it is in the image. An image that
/// fails is removed: what was written of it is no image.
fn write_dvd_files(
    files: &[ImageFile],
    rom: &TreeContent,
    label: &str,
    image: &Path,
    (before, making): (&[u32], &DvdMaking<'_>),
) -> Result<u32, String> {
    #[cfg(test)]
    tests::IMAGES_WRITTEN.with(|count| count.set(count.get() + 1));
    let now = image_time();
    catch_unwind(AssertUnwindSafe(|| {
        write_dvd_iso_making(files, before, rom, (label, image, now), making)
    }))
    .map_err(|_| "internal error while writing the ISO image".to_string())
    .and_then(|written| written.map_err(|e| format!("ISO: {e}")))
    .map(|written| written.sectors)
    .inspect_err(|_| {
        let _ = std::fs::remove_file(image);
    })
}

/// [`write_dvd_files`] for a dual-layer DDP image laid out as `layout`: written straight into its layers' folders in
/// `dir` and finished there (M6.1214); `image` names it (its MAIN.DAT). What was written of one that fails is left for
/// the caller to take away.
fn write_dvd_layers(
    files: &[ImageFile],
    rom: &TreeContent,
    label: &str,
    (image, (dir, layout)): (&Path, (&Path, disccraft_ddp::Layout)),
    (before, making): (&[u32], &DvdMaking<'_>),
) -> Result<u32, String> {
    #[cfg(test)]
    tests::IMAGES_WRITTEN.with(|count| count.set(count.get() + 1));
    let now = image_time();
    catch_unwind(AssertUnwindSafe(|| {
        let mut layers =
            disccraft_ddp::LayerFiles::create(dir, &layout).map_err(|e| e.to_string())?;
        let written = write_dvd_iso_into(
            files,
            before,
            rom,
            (label, image, now),
            (making, &mut layers),
        )
        .map_err(|e| format!("ISO: {e}"))?;
        layers.finish(dir).map_err(|e| e.to_string())?;
        Ok(written.sectors)
    }))
    .map_err(|_| "internal error while writing the ISO image".to_string())
    .and_then(|written| written)
}

/// The time an image is made at, in seconds since 1970 (0 when the clock is before it).
fn image_time() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0))
}

/// Builds the VIDEO_TS folder beside `dir` (`<name>.files`), but for the titles' VOBs (M6.1214), then writes the DDP image
/// into `dir`: the disc image as MAIN.DAT, the VOBs made where it has them, then CONTROL.DAT and DDPID (Encore's DDP
/// Image). A dual-layer disc's layer break is chosen as for an image and written beside the folder
/// (`<name>.layerbreak.txt`); its image is split between the layers' folders (M14.4, [`disccraft_ddp::LAYER_FOLDERS`]),
/// as it is written (M6.1214).
fn build_dvd_ddp(
    project: &Project,
    (dir, rom): (&Path, &TreeContent),
    (cache, started): (&Path, Instant),
    progress: &mut dyn FnMut(&str, f32),
) -> Result<BuildReport, String> {
    let name = ddp_name(dir);
    let (dvd, vobs) = built_for_image(project, (&work_folder(dir), rom), cache, progress)
        .inspect_err(|_| remove_disc_folder(&work_folder(dir), &DVD_ROOT_NAMES))?;
    let mut report = report_from_dvd(&dvd, started);
    progress(STEP_IMAGE, 0.0);
    stop_before_step().inspect_err(|_| remove_disc_folder(&work_folder(dir), &DVD_ROOT_NAMES))?;
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    // What an earlier DDP image left in the folder goes first: it would not match the new image.
    clear_ddp_whole(dir)?;
    let remove_all = || clear_ddp(dir);
    let main = dir.join(disccraft_ddp::MAIN_FILE);
    let note = layer_break_note(dir, name);
    let (sectors, layer_break) = write_dvd_image_with_break(
        (project, &dvd, vobs),
        (&work_folder(dir), rom, &disc_label(project, name)),
        (&main, Some(dir)),
        &note,
    )
    // M6.681: and the VIDEO_TS folder it was being made from (the transcode cache stays).
    .inspect_err(|_| {
        remove_all();
        remove_disc_folder(&work_folder(dir), &DVD_ROOT_NAMES);
    })?;
    let layout = disccraft_ddp::Layout {
        sectors,
        layer_break: layer_break.as_ref().map(|found| found.sector),
    };
    let main_sectors = layout
        .main_sectors()
        .and_then(|main_sectors| {
            // M6.1214: a dual-layer image was finished in its layers' folders as it was written.
            if layout.layer_break.is_none() {
                finish_ddp_image(dir, &layout)?;
            }
            Ok(main_sectors)
        })
        .map_err(|error| error.to_string())
        .inspect_err(|_| {
            remove_all();
            remove_disc_folder(&work_folder(dir), &DVD_ROOT_NAMES);
        })?;
    progress(STEP_IMAGE, 1.0);
    remove_disc_folder(&work_folder(dir), &DVD_ROOT_NAMES);
    report.output = dir.to_path_buf();
    report.total_bytes = u64::from(main_sectors) * disccraft_ddp::SECTOR_BYTES;
    let bytes = report.total_bytes;
    note_size(project, &mut report, bytes);
    report.layer_break = layer_break;
    report.seconds = started.elapsed().as_secs_f64();
    Ok(report)
}

/// M6.1499: [`clear_ddp`], but none of it unless all can go: a file another program holds so that it cannot be deleted (a
/// player) left half of it.
fn clear_ddp_whole(dir: &Path) -> Result<(), String> {
    for file in ddp_files(dir) {
        disccraft_project::removable(&file)
            .map_err(|error| format!("DDP: {}: {error}", file.display()))?;
    }
    clear_ddp(dir);
    Ok(())
}

/// The files of what a DDP image puts in `dir` that are there ([`clear_ddp`]).
fn ddp_files(dir: &Path) -> Vec<PathBuf> {
    let top = [
        disccraft_ddp::MAIN_FILE,
        disccraft_ddp::CONTROL_FILE,
        disccraft_ddp::ID_FILE,
    ];
    let mut files: Vec<PathBuf> = top
        .iter()
        .map(|name| dir.join(name))
        .filter(|file| file.is_file())
        .collect();
    for folder in disccraft_ddp::LAYER_FOLDERS {
        let mut tree = Vec::new();
        if collect_tree(&dir.join(folder), &dir.join(folder), &mut tree).is_ok() {
            files.extend(tree.into_iter().map(|file| file.source));
        }
    }
    files
}

/// Takes out of `dir` what a DDP image puts there: MAIN.DAT, CONTROL.DAT, DDPID and a dual-layer image's folders.
fn clear_ddp(dir: &Path) {
    for file in [
        disccraft_ddp::MAIN_FILE,
        disccraft_ddp::CONTROL_FILE,
        disccraft_ddp::ID_FILE,
    ] {
        let _ = std::fs::remove_file(dir.join(file));
    }
    // A dual-layer image's folders (M14.4).
    for folder in disccraft_ddp::LAYER_FOLDERS {
        let _ = std::fs::remove_dir_all(dir.join(folder));
    }
}

fn report_from_dvd(report: &DvdBuildReport, started: Instant) -> BuildReport {
    let chapters = report.titles.iter().map(|title| title.chapters).sum();

    BuildReport {
        output: report.video_ts.clone(),
        titles: report.titles.len(),
        chapters,
        total_bytes: report.total_bytes,
        seconds: started.elapsed().as_secs_f64(),
        layer_break: None,
        left_off: Vec::new(),
        warnings: Vec::new(),
        other_discs: Vec::new(),
        over_bytes: 0,
        fit: None,
        fitted_bytes: 0,
    }
}

fn dvd_error_message(_project: &Project, err: &DvdError) -> String {
    err.to_string()
}

#[cfg(test)]
mod tests {
    use super::{
        BuildOptions, OutputKind, STEP_IMAGE, adopt_output_cache, build, build_with_progress,
        cache_dir, disc_label, move_project_cache, project_cache_dir, ready_cache,
    };
    use disccraft_project::{DiscKind, Project};
    use disccraft_udf::tree::{TreeContent, TreeFile};
    use std::error::Error;
    use std::path::{Path, PathBuf};

    /// M6.1541: the other kind's folders in a disc folder are told ([`super::other_discs`]) when one of them holds a file,
    /// however deep and whatever the case of their names, all of them then (a DVD's empty `AUDIO_TS` too); folders with
    /// nothing in them but folders are no disc. Before, an empty `AUDIO_TS` left after its `VIDEO_TS` was deleted, or a
    /// `CERTIFICATE` with its empty `BACKUP`, was told as a disc made before that a player may play.
    #[test]
    fn empty_folders_are_no_other_disc() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("other-discs-empty")?;
        let disc = dir.join("disc");
        let folder = BuildOptions {
            output: OutputKind::Folder,
            path: disc.clone(),
            cache: None,
            audio_language: None,
            project_cache: None,
        };
        let told = |kind| super::other_discs(kind, &folder);
        std::fs::create_dir_all(disc.join("AUDIO_TS"))?;
        std::fs::create_dir_all(disc.join("CERTIFICATE").join("BACKUP"))?;
        std::fs::create_dir_all(disc.join("bdmv").join("PLAYLIST"))?;
        assert!(
            told(DiscKind::BluRay).is_empty(),
            "{:?}",
            told(DiscKind::BluRay)
        );
        assert!(told(DiscKind::Dvd).is_empty(), "{:?}", told(DiscKind::Dvd));
        // A file deep in one of them: all of them.
        std::fs::write(
            disc.join("bdmv").join("PLAYLIST").join("00000.mpls"),
            b"MPLS",
        )?;
        assert_eq!(
            told(DiscKind::Dvd),
            [disc.join("bdmv"), disc.join("CERTIFICATE")]
        );
        std::fs::create_dir_all(disc.join("VIDEO_TS"))?;
        assert!(told(DiscKind::BluRay).is_empty());
        std::fs::write(disc.join("VIDEO_TS").join("VIDEO_TS.IFO"), b"DVDVIDEO-VMG")?;
        assert_eq!(
            told(DiscKind::BluRay),
            [disc.join("VIDEO_TS"), disc.join("AUDIO_TS")]
        );
        // An image holds its own disc only, as before.
        let iso = BuildOptions {
            output: OutputKind::Iso,
            ..folder.clone()
        };
        assert!(super::other_discs(DiscKind::BluRay, &iso).is_empty());
        Ok(())
    }

    /// M6.1189: a project's transcodes are moved while another program reads one of them for a moment (Windows
    /// renames no folder with a file open in it: access denied). Before, they stayed behind, and the next build
    /// converted again.
    #[cfg(windows)]
    #[test]
    fn a_folder_held_for_a_moment_is_moved() -> Result<(), Box<dyn Error>> {
        use disccraft_test_support::held::{hold, share};
        use std::time::Duration;
        let dir = disccraft_test_support::TempDir::new("move-held")?;
        let from = dir.join("old.cache");
        std::fs::create_dir_all(from.join("transcodes"))?;
        let file = from.join("transcodes").join("made.m2v");
        std::fs::write(&file, b"made")?;
        let held = hold(&file, share::READ_WRITE, Duration::from_millis(300))?;
        let to = dir.join("saved").join("new.cache");
        assert!(super::move_folder(&from, &to));
        assert_eq!(
            std::fs::read(to.join("transcodes").join("made.m2v"))?,
            b"made"
        );
        held.release();
        Ok(())
    }

    /// M6.1189: a dual-layer DDP image is split while another program reads the image just written for a moment (the
    /// move into layer 0's folder is refused, used by another process). Before, the build of the image stopped.
    #[cfg(windows)]
    #[test]
    fn a_ddp_image_held_for_a_moment_is_split() -> Result<(), Box<dyn Error>> {
        use disccraft_test_support::held::{hold, share};
        use std::time::Duration;
        let dir = disccraft_test_support::TempDir::new("ddp-held")?;
        let ddp = dir.join("ddp");
        std::fs::create_dir_all(&ddp)?;
        let main = ddp.join(disccraft_ddp::MAIN_FILE);
        std::fs::write(&main, vec![1u8; 40 * 2048])?;
        let layout = disccraft_ddp::Layout {
            sectors: 40,
            layer_break: Some(32),
        };
        let held = hold(&main, share::READ_WRITE, Duration::from_millis(300))?;
        super::finish_ddp_image(&ddp, &layout)?;
        let [first, second] = disccraft_ddp::LAYER_FOLDERS.map(|folder| ddp.join(folder));
        assert_eq!(
            std::fs::metadata(first.join(disccraft_ddp::MAIN_FILE))?.len(),
            32 * 2048
        );
        assert_eq!(
            std::fs::metadata(second.join(disccraft_ddp::MAIN_FILE))?.len(),
            16 * 2048
        );
        assert!(!main.exists());
        held.release();
        Ok(())
    }

    /// M6.1499: when a file of the DDP image made before is held by another program that does not let it be deleted (a
    /// player), none of it goes and the build says which and that it is used by another process; once it is let go, all of
    /// it goes. Before, the other files went and the build stopped as it wrote the held one.
    #[cfg(windows)]
    #[test]
    fn a_ddp_image_whose_file_is_held_is_left_whole() -> Result<(), Box<dyn Error>> {
        use disccraft_test_support::held::{hold, share};
        use std::time::Duration;
        let dir = disccraft_test_support::TempDir::new("ddp-held-long")?;
        let [first, second] = disccraft_ddp::LAYER_FOLDERS.map(|folder| dir.join(folder));
        let files = [
            dir.join(disccraft_ddp::CONTROL_FILE),
            dir.join(disccraft_ddp::ID_FILE),
            first.join(disccraft_ddp::MAIN_FILE),
            first.join(disccraft_ddp::ID_FILE),
            second.join(disccraft_ddp::MAIN_FILE),
        ];
        for file in &files {
            std::fs::create_dir_all(file.parent().ok_or("no folder")?)?;
            std::fs::write(file, b"last build")?;
        }
        let held = hold(&files[2], share::READ, Duration::from_secs(30))?;
        let error = super::clear_ddp_whole(&dir).err().unwrap_or_default();
        held.release();
        assert!(
            error.contains(disccraft_ddp::MAIN_FILE) && error.contains("(os error 32)"),
            "{error}"
        );
        for file in &files {
            assert_eq!(std::fs::read(file)?, b"last build", "{}", file.display());
        }
        super::clear_ddp_whole(&dir)?;
        assert!(files.iter().all(|file| !file.exists()) && !first.exists());
        Ok(())
    }

    thread_local! {
        /// The DVD images written by this thread.
        pub(crate) static IMAGES_WRITTEN: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
        /// M6.1483: the sectors a single layer holds for this thread's builds (none: a DVD's).
        pub(crate) static SINGLE_LAYER: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
        /// M6.1633: and two layers (none: a DVD's).
        pub(crate) static TWO_LAYERS: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
    }

    /// `pictures` pictures of a moving pattern in a DVD's MPEG-2.
    fn small_film(pictures: usize) -> Result<Vec<u8>, Box<dyn Error>> {
        use disccraft_mpeg2venc::encoder::{Encoder, EncoderConfig, Format};
        let mut encoder = Encoder::new(EncoderConfig {
            standard: disccraft_mpeg2venc::Standard::Ntsc,
            gop_size: 15,
            bitrate: 2_000_000,
            max_bitrate: 8_000_000,
            wide: false,
            format: Format::Sd,
            pulldown: false,
        })?;
        let mut stream = Vec::new();
        for shade in 0..pictures {
            let y = (0..720 * 480).map(|at| ((at * 7 + shade * at / 64) % 200) as u8);
            stream.extend(encoder.encode_frame(&disccraft_mpeg2venc::Frame420 {
                width: 720,
                height: 480,
                y: y.collect(),
                cb: vec![128; 360 * 240],
                cr: vec![128; 360 * 240],
            })?);
        }
        stream.extend(encoder.finish());
        Ok(stream)
    }

    /// M6.1010: a dual-layer image is written once, its layer break settled before that: a break whose cell was not at
    /// the start of an ECC block (the first one, 15 times of 16) had the whole image written again. The image has the
    /// break where the report says it is.
    #[test]
    fn a_dual_layer_image_is_written_once() -> Result<(), Box<dyn Error>> {
        use disccraft_project::{Capacity, LayerBreakPoint, Link, Tick};
        let dir = disccraft_test_support::TempDir::new("written-once")?;
        let video = dir.join("film.m2v");
        std::fs::write(&video, small_film(120)?)?;
        let mut moved = 0;
        for frame in [75_i64, 90, 105] {
            let mut project = Project::default();
            let asset = project.add_asset(&video)?;
            let timeline = project.add_timeline(asset, None)?;
            project.settings.first_play = Link::Timeline {
                id: timeline,
                chapter: 0,
            };
            project.settings.capacity = Capacity::Dvd9;
            let time = Tick(frame * 8_475_667_200);
            project.settings.layer_break = Some(LayerBreakPoint { timeline, time });
            let image = dir.join(format!("disc{frame}.iso"));
            IMAGES_WRITTEN.with(|count| count.set(0));
            let report = build(
                &project,
                &BuildOptions {
                    output: OutputKind::Iso,
                    path: image.clone(),
                    cache: None,
                    audio_language: None,
                    project_cache: None,
                },
            )?;
            assert_eq!(IMAGES_WRITTEN.with(std::cell::Cell::get), 1);
            let found = report.layer_break.ok_or("no layer break")?;
            assert_eq!(found.sector % 16, 0);
            assert_eq!(
                found.place.ok_or("no place")?.time_90k,
                u64::try_from(frame)? * 3003
            );
            // The title set's files are later in the image by what its break had to be moved.
            let listed = disccraft_udf::read::list_udf(&image)?;
            let end = |name: &str| {
                let file = listed.iter().find(|file| file.path == name);
                file.map(|file| file.sector + file.size.div_ceil(2048) as u32)
            };
            let set = listed
                .iter()
                .find(|file| file.path == "VIDEO_TS/VTS_01_0.IFO")
                .ok_or("no title set")?;
            let gap = set.sector - end("VIDEO_TS/VIDEO_TS.BUP").ok_or("no manager")?;
            moved += u32::from(gap > 0);
            assert!(gap < 16);
            let nav = disccraft_udf::browse::ImageSource::open(std::slice::from_ref(&image))?;
            let mut pack = [0_u8; 4];
            nav.read_at(u64::from(found.sector) * 2048, &mut pack)?;
            assert_eq!(pack, [0, 0, 1, 0xBA]);
        }
        assert!(moved > 0, "no break had to be moved");
        Ok(())
    }

    /// M6.1569: a disc that came out larger than the project's holds is made and said to be too large, with its size as it
    /// is written: a disc folder at the size its image has (its file system, the ROM content and, of a dual-layer DVD, the
    /// title set moved for the layer break: not the sum of its files), an image and a DDP image at their own. One that
    /// just fits says nothing. (Nothing was said of any.)
    #[test]
    fn a_disc_larger_than_its_capacity_is_told_of() -> Result<(), Box<dyn Error>> {
        use disccraft_project::{BdVideo, Capacity, Link, Tick};
        let dir = disccraft_test_support::TempDir::new("too-large")?;
        let video = dir.join("film.m2v");
        std::fs::write(&video, small_film(300)?)?;
        let rom = dir.join("rom");
        std::fs::create_dir_all(rom.join("empty"))?;
        std::fs::write(rom.join("read me.txt"), vec![b'a'; 5000])?;
        let mut moved = false;
        for (kind, layers, outputs) in [
            (
                DiscKind::Dvd,
                None,
                &[OutputKind::Folder, OutputKind::Ddp][..],
            ),
            (
                DiscKind::Dvd,
                Some(64),
                &[OutputKind::Folder, OutputKind::Ddp][..],
            ),
            (DiscKind::BluRay, None, &[OutputKind::Folder][..]),
        ] {
            SINGLE_LAYER.with(|sectors| sectors.set(layers));
            let mut project = Project::default();
            project.settings.kind = kind;
            project.settings.bd_video = BdVideo::Sd;
            project.settings.rom_content = Some(rom.to_string_lossy().into_owned());
            let asset = project.add_asset(&video)?;
            let timeline = project.add_timeline(asset, None)?;
            // (Past the middle: the layer break of the dual-layer one.)
            project.add_chapter(timeline, Tick(270 * 8_475_667_200), None)?;
            project.settings.first_play = Link::Timeline {
                id: timeline,
                chapter: 0,
            };
            let mut number = 0;
            // What is made at a capacity: its size, and the warning.
            let mut made = |output: OutputKind, bytes: u64| -> Result<_, Box<dyn Error>> {
                number += 1;
                project.settings.capacity = Capacity::Custom { bytes };
                let options = BuildOptions {
                    output,
                    path: dir.join(format!("{kind:?}-{layers:?}-{number}")),
                    cache: None,
                    audio_language: None,
                    project_cache: None,
                };
                let report = build(&project, &options)?;
                assert!(report.output.exists());
                let told = report.warnings.iter();
                let told = told.filter(|problem| problem.code == super::DISC_TOO_LARGE);
                let told: Vec<String> = told.map(|problem| problem.message.clone()).collect();
                Ok((report, told))
            };
            let (image, told) = made(OutputKind::Iso, 1_000_000_000)?;
            assert!(told.is_empty(), "{told:?}");
            if let Some(found) = &image.layer_break {
                let listed = disccraft_udf::read::list_udf(&image.output)?;
                let file = |name: &str| listed.iter().find(|file| file.path == name);
                let manager = file("VIDEO_TS/VIDEO_TS.BUP").ok_or("no manager")?;
                let set = file("VIDEO_TS/VTS_01_0.IFO").ok_or("no title set")?;
                moved =
                    u64::from(set.sector) > u64::from(manager.sector) + manager.size.div_ceil(2048);
                assert_eq!(found.sector % 16, 0);
            }
            assert_eq!(image.layer_break.is_some(), layers.is_some());
            let (_, told) = made(OutputKind::Iso, image.total_bytes)?;
            assert!(told.is_empty(), "{told:?}");
            let (_, told) = made(OutputKind::Iso, image.total_bytes - 1)?;
            assert_eq!(told.len(), 1, "{kind:?} {layers:?}");
            for output in outputs {
                // (A DDP image is whole ECC blocks.)
                let size = match output {
                    OutputKind::Ddp => (image.total_bytes / 2048).next_multiple_of(16) * 2048,
                    _ => image.total_bytes,
                };
                let (report, told) = made(*output, size)?;
                assert!(told.is_empty(), "{kind:?} {layers:?} {output:?}: {told:?}");
                assert!(report.total_bytes <= size);
                let (_, told) = made(*output, size - 1)?;
                let [told] = &told[..] else {
                    panic!("{kind:?} {layers:?} {output:?}: {told:?}");
                };
                assert!(told.contains(&format!("takes {size} bytes")), "{told}");
                assert!(told.contains(&format!("the {} bytes", size - 1)), "{told}");
            }
        }
        SINGLE_LAYER.with(|sectors| sectors.set(None));
        assert!(moved, "no title set had to be moved for the layer break");
        Ok(())
    }

    /// M6.1633: a DVD image or DDP image larger than two layers is not made (M6.1569) and had no Build Again to Fit, which
    /// a folder had: the build that stops there works out the lower rates that make the disc fit, as for a disc that came
    /// out larger than the project's ([`super::fit_after`] its error, which says the size). Built again at them
    /// ([`super::build_to_fit`]), the disc is made, as large as two layers at the most; another error has none. A layer
    /// break set by hand says the size too: it was told to move the break, which no place put right. (Two layers
    /// of this thread hold fewer sectors than the disc takes at its usual rate, 8 Mbit/s on a disc of room to spare: a
    /// capacity of a tenth more than it takes, larger than two layers. The video is noise, of which the encoder spends the
    /// whole rate it is given, as `tests/all/disc_fit.rs` makes it.)
    #[test]
    fn an_image_larger_than_two_layers_can_be_built_again_to_fit() -> Result<(), Box<dyn Error>> {
        use disccraft_project::{Capacity, Link};
        assert!(super::fit_after("the disc came out at 1 bytes").is_none());
        let Some(ffmpeg) = disccraft_test_support::ffmpeg() else {
            disccraft_test_support::skipped("ffmpeg not found: no noise to build");
            return Ok(());
        };
        let movie = disccraft_test_support::fixtures().join("fit_noise_sd.mp4");
        disccraft_test_support::make_fixture(&movie, |part| {
            std::process::Command::new(&ffmpeg)
                .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
                .arg("testsrc2=size=720x480:rate=30000/1001,noise=alls=40:allf=t")
                .args(["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000"])
                .args([
                    "-t", "10", "-c:v", "libx264", "-crf", "16", "-pix_fmt", "yuv420p",
                ])
                .args(["-c:a", "aac", "-shortest"])
                .arg(part)
                .status()
                .is_ok_and(|status| status.success())
        })?;
        let dir = disccraft_test_support::TempDir::new("two-layers")?;
        for output in [OutputKind::Iso, OutputKind::Ddp] {
            let mut project = Project::default();
            let asset = project.add_asset(&movie)?;
            let timeline = project.add_timeline(asset, None)?;
            project.settings.first_play = Link::Timeline {
                id: timeline,
                chapter: 0,
            };
            project.settings.capacity = Capacity::Custom { bytes: 50_000_000 };
            let options = |name: &str| BuildOptions {
                output,
                path: dir.join(format!("{output:?}-{name}")),
                cache: Some(dir.join(format!("{output:?}-cache"))),
                audio_language: None,
                project_cache: None,
            };
            TWO_LAYERS.with(|sectors| sectors.set(None));
            let usual = build(&project, &options("usual"))?;
            assert!(
                usual.fit.is_none() && usual.warnings.is_empty(),
                "{usual:?}"
            );
            project.settings.capacity = Capacity::Custom {
                bytes: usual.total_bytes / 10 * 11,
            };
            let most = usual.total_bytes / 2048 - 40;
            TWO_LAYERS.with(|sectors| sectors.set(Some(most)));
            let Err(error) = build(&project, &options("larger")) else {
                panic!("{output:?}: an image larger than two layers was made");
            };
            assert!(
                error.contains("more than a dual-layer DVD holds"),
                "{error}"
            );
            let fit = super::fit_after(&error).ok_or("no plan")?;
            // (What the image takes more than two layers: about the 40 sectors, a DDP image's in whole ECC blocks.)
            assert!((1..=56 * 2048).contains(&fit.over_bytes), "{fit:?}");
            assert!(
                0 < fit.bitrate_after && fit.bitrate_after < fit.bitrate_before,
                "{fit:?}"
            );
            // (And what is said after it.)
            assert_eq!(
                super::fit_after(&format!("{error}; and more")),
                Some(fit.clone())
            );
            let (made, rebuilt) =
                super::build_to_fit(&project, &options("fitted"), 2, &mut |_, _| {})?;
            assert_eq!(rebuilt, 1, "{made:?}");
            assert!(made.total_bytes <= most * 2048, "{made:?}");
            assert!(made.fitted_bytes > 0 && made.fit.is_none(), "{made:?}");
            assert!(disccraft_dvd::forget_fit(&project));
        }
        let mut project = Project::default();
        let asset = project.add_asset(&movie)?;
        let timeline = project.add_timeline(asset, None)?;
        project.settings.first_play = Link::Timeline {
            id: timeline,
            chapter: 0,
        };
        project.settings.capacity = Capacity::Dvd9;
        project.settings.layer_break = Some(disccraft_project::LayerBreakPoint {
            timeline,
            time: disccraft_project::Tick(5 * 254_016_000_000),
        });
        TWO_LAYERS.with(|sectors| sectors.set(Some(1_000)));
        let options = BuildOptions {
            output: OutputKind::Iso,
            path: dir.join("by-hand.iso"),
            cache: Some(dir.join("Iso-cache")),
            audio_language: None,
            project_cache: None,
        };
        let Err(error) = build(&project, &options) else {
            panic!("an image larger than two layers was made with its layer break set by hand");
        };
        assert!(
            error.contains("more than a dual-layer DVD holds"),
            "{error}"
        );
        TWO_LAYERS.with(|sectors| sectors.set(None));
        Ok(())
    }

    /// M6.1577: a disc folder whose ROM content has a name too long for an image's file system (a folder keeps it,
    /// M6.691), so that what an image of it would take cannot be told, is held against the capacity at its files with
    /// the ROM content's: it was held at the disc's own files alone, and one that the ROM content took past the
    /// capacity was not told of.
    #[test]
    fn a_folder_that_cannot_be_laid_out_counts_its_rom_content() -> Result<(), Box<dyn Error>> {
        use disccraft_project::{BdVideo, Capacity, Link};
        const ROM_BYTES: u64 = 256 << 10;
        let dir = disccraft_test_support::TempDir::new("too-large-rom")?;
        let video = dir.join("film.m2v");
        std::fs::write(&video, small_film(60)?)?;
        let rom = dir.join("rom");
        std::fs::create_dir_all(&rom)?;
        // (128 Japanese letters: one more than a file identifier holds.)
        let name: String = std::iter::repeat_n('\u{3042}', 128).collect();
        let bytes = vec![7_u8; usize::try_from(ROM_BYTES)?];
        std::fs::write(rom.join(format!("{name}.bin")), bytes)?;
        for kind in [DiscKind::Dvd, DiscKind::BluRay] {
            let mut project = Project::default();
            project.settings.kind = kind;
            project.settings.bd_video = BdVideo::Sd;
            let asset = project.add_asset(&video)?;
            let timeline = project.add_timeline(asset, None)?;
            project.settings.first_play = Link::Timeline {
                id: timeline,
                chapter: 0,
            };
            let mut number = 0;
            // What a disc folder at a capacity is said to be: its files' bytes, and the warning's words.
            let mut made = |project: &Project, bytes: u64| -> Result<_, Box<dyn Error>> {
                number += 1;
                let mut project = project.clone();
                project.settings.capacity = Capacity::Custom { bytes };
                let options = BuildOptions {
                    output: OutputKind::Folder,
                    path: dir.join(format!("{kind:?}-{number}")),
                    cache: None,
                    audio_language: None,
                    project_cache: None,
                };
                let report = build(&project, &options)?;
                let told = report.warnings.iter();
                let told = told.filter(|problem| problem.code == super::DISC_TOO_LARGE);
                let told: Vec<String> = told.map(|problem| problem.message.clone()).collect();
                Ok((report.total_bytes, told))
            };
            let (own, told) = made(&project, 1 << 40)?;
            assert!(told.is_empty(), "{kind:?}: {told:?}");
            project.settings.rom_content = Some(rom.to_string_lossy().into_owned());
            // Room for the disc's own files and half the ROM content (a disc that holds less than the ROM content is
            // refused before it is built).
            let capacity = own + ROM_BYTES / 2;
            assert!(ROM_BYTES < capacity, "{kind:?}: {own}");
            let (with_rom, told) = made(&project, capacity)?;
            assert_eq!(with_rom, own + ROM_BYTES, "{kind:?}");
            let [told] = &told[..] else {
                panic!("{kind:?}: {told:?}");
            };
            assert!(
                told.contains(&format!("takes {with_rom} bytes")),
                "{kind:?}: {told}"
            );
            assert!(
                told.contains(&format!("the {capacity} bytes")),
                "{kind:?}: {told}"
            );
            let (_, told) = made(&project, with_rom)?;
            assert!(told.is_empty(), "{kind:?}: {told:?}");
        }
        Ok(())
    }

    /// M6.1483: an image that needs two layers (here: a small one, a single layer held fewer sectors), with no cell that
    /// starts between its middle and the end of layer 0, has its automatic layer break where Encore CS6 puts its own: at a
    /// cell the build makes at the first VOBU from the middle on (moved to the start of an ECC block), which starts no
    /// program and which a player may pause at (also after a chapter before the middle). A DDP image breaks there too, and
    /// a DVD-9's disc folder has the cell. Before, the build stopped ("no cell boundary fits the layer break"). With a
    /// chapter past the middle the break is at it, as before, and no cell is made (Encore makes its own there too).
    #[test]
    fn a_dual_layer_image_breaks_at_a_cell_of_its_own() -> Result<(), Box<dyn Error>> {
        use disccraft_project::{Capacity, Link, Tick};
        use disccraft_udf::browse::ImageSource;
        let dir = disccraft_test_support::TempDir::new("own-break")?;
        let video = dir.join("film.m2v");
        std::fs::write(&video, small_film(300)?)?;
        let project = |chapter: Option<i64>| -> Result<Project, Box<dyn Error>> {
            let mut project = Project::default();
            let asset = project.add_asset(&video)?;
            let timeline = project.add_timeline(asset, None)?;
            if let Some(frame) = chapter {
                project.add_chapter(timeline, Tick(frame * 8_475_667_200), None)?;
            }
            project.settings.first_play = Link::Timeline {
                id: timeline,
                chapter: 0,
            };
            project.settings.capacity = Capacity::Dvd9;
            Ok(project)
        };
        let build_to = |project: &Project, output, path: PathBuf| {
            let options = BuildOptions {
                output,
                path,
                cache: None,
                audio_language: None,
                project_cache: None,
            };
            build(project, &options)
        };
        // The title's cells as the IFO has them: (first sector, seamless), its programs' cells and its VOBUs.
        let cells = |ifo: &[u8]| -> Result<(Vec<(u32, bool)>, Vec<u8>, Vec<u32>), Box<dyn Error>> {
            let vtsi = disccraft_ifo::read_vtsi(ifo)?;
            let pgc = vtsi.pgcs.first().ok_or("no title")?;
            let cells = pgc.cells.iter().map(|c| (c.first_sector, c.seamless));
            Ok((
                cells.collect(),
                pgc.program_entry_cells.clone(),
                vtsi.vobu_starts,
            ))
        };
        SINGLE_LAYER.with(|sectors| sectors.set(Some(64)));
        // (The chapter's frame, the image, the programs' first cells, the cells' seamless flags, the break's cell.)
        let cases: [(Option<i64>, &str, &[u8], &[bool], u8); 3] = [
            (None, "disc.iso", &[1], &[false, false], 2),
            (Some(30), "before.iso", &[1, 2], &[false, true, false], 3),
            (Some(270), "after.iso", &[1, 2], &[false, true], 2),
        ];
        for (chapter, name, want_programs, want_seamless, cell) in cases {
            let image = dir.join(name);
            let report = build_to(&project(chapter)?, OutputKind::Iso, image.clone())?;
            let found = report.layer_break.ok_or("no layer break")?;
            assert!(!found.manual);
            assert_eq!(found.sector % 16, 0, "{name}");
            let half = found.total_sectors.div_ceil(2);
            assert!(
                found.sector >= half,
                "{name}: {} of {}",
                found.sector,
                found.total_sectors
            );
            assert_eq!(found.place.ok_or("no place")?.cell, cell, "{name}");
            let listed = disccraft_udf::read::list_udf(&image)?;
            let ifo = listed
                .iter()
                .find(|file| file.path == "VIDEO_TS/VTS_01_0.IFO")
                .ok_or("no title set")?;
            let mut data = vec![0_u8; usize::try_from(ifo.size)?];
            ImageSource::open(std::slice::from_ref(&image))?
                .read_at(u64::from(ifo.sector) * 2048, &mut data)?;
            let (cells, programs, vobus) = cells(&data)?;
            let seamless: Vec<bool> = cells.iter().map(|(_, seamless)| *seamless).collect();
            assert_eq!(
                (programs.as_slice(), seamless.as_slice()),
                (want_programs, want_seamless),
                "{name}"
            );
            let (first, _) = *cells.get(usize::from(cell) - 1).ok_or("no break cell")?;
            let vob = found.sector - first;
            if chapter == Some(270) {
                continue;
            }
            // The first VOBU from the middle on: the one before it starts before the middle.
            let at = vobus
                .iter()
                .position(|start| *start == first)
                .ok_or("no VOBU there")?;
            let before = vobus
                .get(at.checked_sub(1).ok_or("the first VOBU")?)
                .ok_or("none")?;
            assert!(vob + before < half, "{name}: VOBU {at}");
        }
        let report = build_to(&project(None)?, OutputKind::Ddp, dir.join("ddp"))?;
        let found = report.layer_break.ok_or("no DDP layer break")?;
        assert_eq!(
            (found.sector % 16, found.place.ok_or("no place")?.cell),
            (0, 2)
        );
        for (chapter, name, want) in [
            (None, "folder", vec![false, false]),
            (Some(270), "kept", vec![false, true]),
        ] {
            build_to(&project(chapter)?, OutputKind::Folder, dir.join(name))?;
            let ifo = std::fs::read(dir.join(name).join("VIDEO_TS").join("VTS_01_0.IFO"))?;
            let (cells, _, _) = cells(&ifo)?;
            let seamless: Vec<bool> = cells.iter().map(|(_, seamless)| *seamless).collect();
            assert_eq!(seamless, want, "{name}");
        }
        SINGLE_LAYER.with(|sectors| sectors.set(None));
        Ok(())
    }

    /// M6.1052: an image has the clips of the titles where they are from the disc folder, and they were never in one: the
    /// folder the rest is in goes file by file. M6.1214: a DVD's titles' VOBs too (its folder went file by file).
    #[test]
    fn an_images_clips_are_in_no_folder() -> Result<(), Box<dyn Error>> {
        use disccraft_project::{AudioTrack, Link};
        use disccraft_udf::read::list_udf;
        let dir = disccraft_test_support::TempDir::new("no-folder")?;
        let (video, sound) = (dir.join("film.m2v"), dir.join("sound.wav"));
        std::fs::write(&video, small_film(60)?)?;
        // Two seconds of 16-bit stereo.
        let bytes = 384_000_u32;
        let [riff, rate, second, data] = [36 + bytes, 48_000, 192_000, bytes].map(u32::to_le_bytes);
        let head = [
            b"RIFF",
            &riff[..],
            b"WAVEfmt \x10\0\0\0\x01\0\x02\0",
            &rate,
            &second,
        ];
        let samples = (0..bytes)
            .map(|at| (at * 31 / 7) as u8)
            .collect::<Vec<u8>>();
        let rest = [&[4, 0, 16, 0][..], b"data", &data, &samples].concat();
        std::fs::write(&sound, [head.concat(), rest].concat())?;

        for kind in [DiscKind::BluRay, DiscKind::Dvd] {
            let mut project = Project::default();
            project.settings.kind = kind;
            let (video, sound) = (project.add_asset(&video)?, project.add_asset(&sound)?);
            let titles = [
                project.add_timeline(video, None)?,
                project.add_timeline(video, None)?,
            ];
            for title in titles {
                let timeline = project.timeline_mut(title).ok_or("no title")?;
                timeline.audio = vec![AudioTrack::of(sound)];
            }
            project.settings.first_play = Link::Timeline {
                id: titles[0],
                chapter: 0,
            };
            let of = |output: OutputKind, path: PathBuf| BuildOptions {
                output,
                path,
                cache: Some(dir.join("cache")),
                audio_language: None,
                project_cache: None,
            };
            let folder = dir.join(format!("{kind:?}"));
            let _ = build(&project, &of(OutputKind::Folder, folder.clone()))?;
            let image = folder.with_extension("iso");
            let (streams_in, is_stream): (&str, fn(&str) -> bool) = match kind {
                DiscKind::BluRay => ("BDMV/STREAM", |name| name.ends_with(".m2ts")),
                DiscKind::Dvd => ("VIDEO_TS", |name| {
                    name.contains("VTS_") && name.ends_with(".VOB") && !name.ends_with("_0.VOB")
                }),
            };
            let clips = folder.with_extension("files").join(streams_in);
            let mut in_the_folder = None;
            let options = of(OutputKind::Iso, image.clone());
            let report = build_with_progress(&project, &options, &mut |step, done| {
                if step == STEP_IMAGE && done == 0.0 {
                    let names = std::fs::read_dir(&clips).into_iter().flatten().flatten();
                    let names = names.filter_map(|entry| entry.file_name().into_string().ok());
                    in_the_folder = Some(names.filter(|name| is_stream(name)).count());
                }
            })?;
            assert_eq!(in_the_folder, Some(0));
            assert!(!folder.with_extension("files").exists());
            let disc = std::fs::read(&image)?;
            assert_eq!(report.total_bytes, disc.len() as u64);
            let (mut files, mut streams) = (0, 0);
            for file in list_udf(&image)? {
                let start = file.sector as usize * 2048;
                let found = disc.get(start..start + file.size as usize);
                let data = std::fs::read(folder.join(&file.path))?;
                assert!(found == Some(&data[..]), "{}", file.path);
                files += 1;
                streams += u32::from(is_stream(&file.path));
            }
            assert!(files > 5);
            assert_eq!(streams, 2);
        }
        Ok(())
    }

    /// M6.1102: an image whose disc folder cannot be written to its end leaves none of it beside the image, as one that
    /// cannot be written itself does (a stopped DVD image left gigabytes); the image of an earlier build stays.
    #[test]
    fn an_image_that_fails_leaves_no_disc_folder() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("fails-halfway")?;
        let (video, sound) = (dir.join("film.m2v"), dir.join("sound.wav"));
        std::fs::write(&video, small_film(60)?)?;
        // Six channels of 24 bits at 192 kHz (27.6 Mbit/s): two of them are more than a Blu-ray's stream carries.
        let bytes = 6 * 3 * 192_000_u32;
        let fmt: Vec<u8> = [1_u16, 6]
            .into_iter()
            .flat_map(u16::to_le_bytes)
            .chain([192_000_u32, bytes].into_iter().flat_map(u32::to_le_bytes))
            .chain([18_u16, 24].into_iter().flat_map(u16::to_le_bytes))
            .collect();
        let head = [
            &b"RIFF"[..],
            &(36 + bytes).to_le_bytes(),
            b"WAVEfmt \x10\0\0\0",
            &fmt,
            b"data",
            &bytes.to_le_bytes(),
        ];
        std::fs::write(&sound, [head.concat(), vec![0; bytes as usize]].concat())?;
        let mut project = Project::default();
        project.settings.kind = DiscKind::BluRay;
        let (video, sound) = (project.add_asset(&video)?, project.add_asset(&sound)?);
        let title = project.add_timeline(video, None)?;
        let timeline = project.timeline_mut(title).ok_or("no title")?;
        timeline.audio = vec![disccraft_project::AudioTrack::of(sound); 2];
        let image = dir.join("disc.iso");
        std::fs::write(&image, b"an earlier build's")?;
        let options = BuildOptions {
            output: OutputKind::Iso,
            path: image.clone(),
            cache: Some(dir.join("cache")),
            audio_language: None,
            project_cache: None,
        };
        let failed = build(&project, &options).err().ok_or("it was built")?;
        assert!(
            failed.contains("more than a Blu-ray's stream carries"),
            "{failed}"
        );
        assert!(!dir.join("disc.files").exists());
        assert!(!dir.join("disc.iso.part").exists());
        assert_eq!(std::fs::read(&image)?, b"an earlier build's");
        Ok(())
    }

    #[test]
    fn the_volume_label_comes_from_the_disc_name() {
        let mut project = Project::default();
        assert_eq!(disc_label(&project, "my-disc"), "MY_DISC");
        // The disc name as it is (the UDF volume identifier; the ISO 9660 one is made from it by the image writer).
        project.settings.name = "Summer Trip 2026".to_owned();
        assert_eq!(disc_label(&project, "my-disc"), "Summer Trip 2026");
        // A Japanese name is kept (UDF holds it; ISO 9660 takes the file name).
        project.settings.name = "夏の旅行".to_owned();
        assert_eq!(disc_label(&project, "trip"), "夏の旅行");
        // No name: the file name.
        project.settings.name = "  ".to_owned();
        assert_eq!(disc_label(&project, "trip"), "TRIP");
        // At most 30 characters (a UDF dstring of 32 bytes).
        project.settings.name = "x".repeat(40);
        assert_eq!(disc_label(&project, "trip").len(), 30);
    }

    #[test]
    fn cache_dir_follows_the_output() {
        let folder = BuildOptions {
            output: OutputKind::Folder,
            path: PathBuf::from("out"),
            cache: None,
            audio_language: None,
            project_cache: None,
        };
        assert_eq!(cache_dir(&folder), Path::new("out").join("disccraft-cache"));
        let iso = BuildOptions {
            output: OutputKind::Iso,
            path: Path::new("out").join("movie.iso"),
            cache: None,
            audio_language: None,
            project_cache: None,
        };
        // A cache of its own (shared by builds).
        let shared = BuildOptions {
            cache: Some(PathBuf::from("cache")),
            ..iso.clone()
        };
        assert_eq!(cache_dir(&shared), Path::new("cache"));
        assert_eq!(
            cache_dir(&iso),
            Path::new("out").join("movie.files").join("disccraft-cache")
        );
        // M6.633: a saved project's own, beside its file, a folder for each kind of disc; a shared one still wins.
        let file = Path::new("work").join("Trip.dcproj");
        let own = project_cache_dir(&file, DiscKind::BluRay);
        assert_eq!(own, Path::new("work").join("Trip.cache").join("Blu-ray"));
        assert_eq!(
            project_cache_dir(&file, DiscKind::Dvd),
            Path::new("work").join("Trip.cache").join("DVD")
        );
        let saved = BuildOptions {
            project_cache: Some(own.clone()),
            ..iso.clone()
        };
        assert_eq!(cache_dir(&saved), own);
        let both = BuildOptions {
            cache: Some(PathBuf::from("cache")),
            ..saved
        };
        assert_eq!(cache_dir(&both), Path::new("cache"));
    }

    /// M6.1064: a project in a folder that can only be read is converted beside the output; in its own cache again once
    /// the folder can be written.
    #[test]
    fn a_project_that_can_only_be_read_is_converted_beside_the_output() -> Result<(), Box<dyn Error>>
    {
        let dir = disccraft_test_support::TempDir::new("read-only-project")?;
        // (A file in the cache's place: no folder can be made there, on every system.)
        std::fs::write(dir.join("Trip.cache"), b"")?;
        let own = project_cache_dir(&dir.join("Trip.dcproj"), DiscKind::Dvd);
        let options = BuildOptions {
            output: OutputKind::Folder,
            path: dir.join("disc"),
            cache: None,
            audio_language: None,
            project_cache: Some(own.clone()),
        };
        let beside = dir.join("disc").join("disccraft-cache");
        assert_eq!(ready_cache(&options), beside);
        assert_eq!(cache_dir(&options), beside, "where its state is looked for");
        std::fs::remove_file(dir.join("Trip.cache"))?;
        assert_eq!(ready_cache(&options), own);
        assert_eq!(cache_dir(&options), own);
        assert_eq!(std::fs::read_dir(&own)?.count(), 0, "nothing left there");
        Ok(())
    }

    /// M6.636: a project saved elsewhere takes its cache along (not over one that is there); a project saved for
    /// the first time takes the cache beside the output, and an image's `<name>.files` left empty goes.
    #[test]
    fn a_projects_cache_goes_where_it_is_saved() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("move-project-cache")?;
        let (old, new) = (
            dir.join("Trip.dcproj"),
            dir.join("other").join("Trip 2.dcproj"),
        );
        let file = dir.join("Trip.cache").join("DVD").join("aaaa.m2v");
        std::fs::create_dir_all(file.parent().ok_or("parent")?)?;
        std::fs::write(&file, b"m2v")?;
        assert!(!move_project_cache(&old, &old), "the same file");
        assert!(move_project_cache(&old, &new));
        assert!(!dir.join("Trip.cache").exists());
        let moved = dir
            .join("other")
            .join("Trip 2.cache")
            .join("DVD")
            .join("aaaa.m2v");
        assert!(moved.is_file());
        // Not over a cache that is there already, nor when there is none.
        std::fs::create_dir_all(dir.join("Trip.cache"))?;
        assert!(!move_project_cache(&old, &new));
        assert!(!move_project_cache(
            &dir.join("None.dcproj"),
            &dir.join("Some.dcproj")
        ));

        let output = dir.join("out").join("disc.files").join("disccraft-cache");
        std::fs::create_dir_all(&output)?;
        std::fs::write(output.join("bbbb.m2v"), b"m2v")?;
        let own = project_cache_dir(&dir.join("New.dcproj"), DiscKind::BluRay);
        assert!(adopt_output_cache(&output, &own, false));
        assert!(own.join("bbbb.m2v").is_file());
        assert!(
            !dir.join("out").join("disc.files").exists(),
            "the empty .files went"
        );
        assert!(dir.join("out").is_dir());
        assert!(
            !adopt_output_cache(&output, &own, false),
            "nothing left to take"
        );

        // M6.1175: a disc folder made for the transcodes alone goes with them, when that is asked for.
        for (name, folder_too, disc) in [
            ("a_DVD", true, false),
            ("b_DVD", false, false),
            ("c_DVD", true, true),
        ] {
            let folder = dir.join("out").join(name);
            let output = folder.join("disccraft-cache");
            std::fs::create_dir_all(&output)?;
            if disc {
                std::fs::create_dir_all(folder.join("VIDEO_TS"))?;
            }
            let own = project_cache_dir(&dir.join(format!("{name}.dcproj")), DiscKind::Dvd);
            assert!(adopt_output_cache(&output, &own, folder_too));
            assert_eq!(folder.exists(), disc || !folder_too, "{name}");
        }

        // While a job works in it, it waits, and goes to the last place asked for.
        let folder = dir.join("out").join("d_DVD");
        let output = folder.join("disccraft-cache");
        std::fs::create_dir_all(&output)?;
        let places = ["e_DVD", "f_DVD"].map(|name| dir.join("out").join(name).join("cache"));
        {
            let _job = crate::CacheInUse::new(&output);
            for place in &places {
                assert!(!adopt_output_cache(&output, place, true));
            }
            assert!(output.is_dir());
        }
        assert_eq!(places.map(|place| place.is_dir()), [false, true]);
        assert!(!folder.exists());
        Ok(())
    }

    #[test]
    fn blu_ray_project_without_titles_fails() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        project.settings.kind = DiscKind::BluRay;
        let dir = disccraft_test_support::TempDir::new("build-bd-empty")?;
        let options = BuildOptions {
            output: OutputKind::Folder,
            path: dir.join("disc"),
            cache: None,
            audio_language: None,
            project_cache: None,
        };
        match build(&project, &options) {
            Ok(_) => Err("expected an empty Blu-ray project to fail".into()),
            Err(_) => Ok(()),
        }
    }

    /// M6.681: an image named near the 255 characters a folder keeps still gets its `<name>.files` folder and its
    /// layer-break note (the name shortened at a character); a usual name is as before.
    #[test]
    fn an_image_named_near_the_limit_gets_its_folder_and_note() {
        let short = Path::new("out").join("movie.iso");
        assert_eq!(
            super::image_folder(&short),
            Path::new("out").join("movie.files")
        );
        assert_eq!(
            super::layer_break_note(&short, "movie"),
            Path::new("out").join("movie.layerbreak.txt")
        );
        let stem = "映".repeat(251);
        let long = Path::new("out").join(format!("{stem}.iso"));
        for path in [
            super::image_folder(&long),
            super::layer_break_note(&long, &stem),
            super::work_folder(&Path::new("out").join(&stem)),
        ] {
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let units = disccraft_project::name_units(&name);
            assert!(units <= disccraft_project::MOST_NAME_UNITS, "{units} units");
            assert!(name.starts_with('映'));
        }
    }

    /// M6.681: an image path that is a folder, a disc folder path that is a file, and (on Windows) a name ending
    /// with a dot or a space are refused before the build, naming the path; a usual path passes.
    #[test]
    fn an_output_path_that_cannot_be_written_is_refused_first() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("build-output-path")?;
        let folder = dir.path().join("taken.iso");
        std::fs::create_dir_all(&folder)?;
        let file = dir.path().join("taken");
        std::fs::write(&file, b"x")?;
        let options = |output, path: PathBuf| BuildOptions {
            output,
            path,
            cache: None,
            audio_language: None,
            project_cache: None,
        };
        let refused = |options: BuildOptions| super::check_output_path(&options).err();
        let said =
            refused(options(OutputKind::Iso, folder.clone())).ok_or("a folder as the image")?;
        assert!(
            said.contains("taken.iso") && said.contains("folder"),
            "{said}"
        );
        for output in [OutputKind::Folder, OutputKind::Ddp] {
            let said = refused(options(output, file.clone())).ok_or("a file as the folder")?;
            assert!(said.contains("taken") && said.contains("file"), "{said}");
        }
        let dotted = refused(options(
            OutputKind::Folder,
            dir.path().join("out. ").join("x"),
        ));
        assert_eq!(dotted.is_some(), cfg!(windows));
        assert!(
            refused(options(
                OutputKind::Folder,
                dir.path().join("新しい フォルダー")
            ))
            .is_none()
        );
        assert!(refused(options(OutputKind::Iso, dir.path().join("ディスク.iso"))).is_none());
        Ok(())
    }

    /// M6.691: an image whose ROM content holds a name its file system cannot hold is refused before anything is
    /// transcoded, naming the file (it was refused once the image was written; on a Blu-ray naming no file); a
    /// folder takes it. 127 Japanese characters fit, 128 do not.
    #[test]
    fn a_rom_name_too_long_for_an_image_is_refused_first() -> Result<(), Box<dyn Error>> {
        let file = |path: String| TreeFile {
            path,
            source: PathBuf::from("x"),
        };
        let content = |path: String| TreeContent {
            files: vec![file(path)],
            folders: Vec::new(),
        };
        let fits = content(format!("おまけ/{}.txt", "あ".repeat(123)));
        assert!(super::check_rom_names(&fits).is_ok());
        let long = format!("おまけ/写真/{}.txt", "あ".repeat(124));
        let said = super::check_rom_names(&content(long.clone()))
            .err()
            .ok_or("a name of 128 characters")?;
        assert!(said.contains(&long) && said.contains("too long"), "{said}");
        assert!(super::check_rom_names(&content(format!("a/{}", "x".repeat(255)))).is_err());
        // M6.791: a folder without files is on the disc too, so its name counts as well.
        let folder = TreeContent {
            files: Vec::new(),
            folders: vec!["あ".repeat(128)],
        };
        assert!(super::check_rom_names(&folder).is_err());

        // Through a build: the source is missing, so a build that got as far as transcoding would say that. One
        // Japanese letter makes the image count every character as two bytes; a folder takes the name on every system
        // (Linux keeps 255 bytes, 85 Japanese letters).
        let dir = disccraft_test_support::TempDir::new("build-rom-names")?;
        let content = dir.path().join("rom");
        std::fs::create_dir_all(&content)?;
        std::fs::write(content.join(format!("あ{}.txt", "a".repeat(123))), b"x")?;
        let mut project = Project::default();
        let asset = project.add_asset(&dir.path().join("missing.mp4"))?;
        let timeline = project.add_timeline(asset, Some("Main".to_string()))?;
        project.settings.first_play = disccraft_project::Link::Timeline {
            id: timeline,
            chapter: 0,
        };
        project.settings.rom_content = Some(content.display().to_string());
        let options = |output, path: PathBuf| BuildOptions {
            output,
            path,
            cache: Some(dir.path().join("cache")),
            audio_language: None,
            project_cache: None,
        };
        for kind in [DiscKind::Dvd, DiscKind::BluRay] {
            project.settings.kind = kind;
            let said = super::build(
                &project,
                &options(OutputKind::Iso, dir.path().join("disc.iso")),
            )
            .err()
            .ok_or("an image with the long name")?;
            assert!(
                said.contains("ROM content") && said.contains("too long"),
                "{said}"
            );
            let folder = super::build(
                &project,
                &options(OutputKind::Folder, dir.path().join("disc")),
            )
            .err()
            .unwrap_or_default();
            assert!(!folder.contains("too long"), "{folder}");
        }
        Ok(())
    }

    /// M6.1579: an image that an earlier build made read-only is not replaced, and the build says so at its start, naming
    /// it and what to do, before anything is transcoded (it wrote the whole new image, then failed to put it in place with
    /// "access is denied" (os error 5), saying nothing of the setting); the image and its setting stay. One made read-only
    /// while the build ran is told the same when the new image is to take its place.
    #[test]
    fn a_read_only_image_is_told_at_the_start_and_kept() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("build-read-only-image")?;
        let image = dir.path().join("disc.iso");
        std::fs::write(&image, b"made before")?;
        let set = |path: &Path, read_only: bool| -> std::io::Result<()> {
            let mut permissions = std::fs::metadata(path)?.permissions();
            permissions.set_readonly(read_only);
            std::fs::set_permissions(path, permissions)
        };
        set(&image, true)?;
        // The source is missing: a build that got as far as transcoding would say that.
        let mut project = Project::default();
        let asset = project.add_asset(&dir.path().join("missing.mp4"))?;
        let timeline = project.add_timeline(asset, Some("Main".to_string()))?;
        project.settings.first_play = disccraft_project::Link::Timeline {
            id: timeline,
            chapter: 0,
        };
        let options = BuildOptions {
            output: OutputKind::Iso,
            path: image.clone(),
            cache: Some(dir.path().join("cache")),
            audio_language: None,
            project_cache: None,
        };
        for kind in [DiscKind::Dvd, DiscKind::BluRay] {
            project.settings.kind = kind;
            let said = super::build(&project, &options)
                .err()
                .ok_or("a build over a read-only image")?;
            assert!(
                said.contains(super::READ_ONLY_IMAGE)
                    && said.contains("disc.iso")
                    && said.contains("choose another file name"),
                "{said}"
            );
            assert_eq!(std::fs::read(&image)?, b"made before");
            assert!(std::fs::metadata(&image)?.permissions().readonly());
            assert!(!dir.path().join("disc.files").exists());
        }
        // One that is not read-only is as before.
        set(&image, false)?;
        let said = super::build(&project, &options).err().unwrap_or_default();
        assert!(!said.contains(super::READ_ONLY_IMAGE), "{said}");
        // Made read-only while the build ran (on Windows the system refuses to replace it; elsewhere a read-only file is
        // replaced as any other, by the folder's permissions).
        let part = dir.path().join("disc.iso.part");
        std::fs::write(&part, b"made now")?;
        set(&image, true)?;
        let published = super::publish_image(&part, &image);
        if cfg!(windows) {
            let said = published.err().ok_or("put over a read-only image")?;
            assert!(said.contains(super::READ_ONLY_IMAGE), "{said}");
            assert_eq!(std::fs::read(&image)?, b"made before");
            assert!(!part.exists());
        } else {
            assert!(published.is_ok());
        }
        if image.exists() {
            set(&image, false)?;
        }
        Ok(())
    }

    /// M6.1800: an image is not built over an image of the other kind's disc: a Blu-ray over a DVD's, a DVD over a
    /// Blu-ray Disc's, from a project and from a disc folder, said at the start with the file, and the image made before
    /// stays as it was (the one built later replaced it without a word; both were `<name>.iso` by default). The same disc
    /// built again, a file that is no disc image, and an image with the first files of both discs are replaced as before.
    #[test]
    fn an_image_of_the_other_disc_is_not_built_over() -> Result<(), Box<dyn Error>> {
        use disccraft_project::Link;
        let dir = disccraft_test_support::TempDir::new("build-other-image")?;
        let video = dir.join("film.m2v");
        std::fs::write(&video, small_film(30)?)?;
        let mut project = Project::default();
        let asset = project.add_asset(&video)?;
        let timeline = project.add_timeline(asset, None)?;
        project.settings.first_play = Link::Timeline {
            id: timeline,
            chapter: 0,
        };
        let options = |output, path: PathBuf| BuildOptions {
            output,
            path,
            cache: Some(dir.join("cache")),
            audio_language: None,
            project_cache: None,
        };
        let holds = |image: &Path, name: &str| -> Result<bool, Box<dyn Error>> {
            let listed = disccraft_udf::read::list_udf(image)?;
            Ok(listed.iter().any(|file| file.path == name))
        };
        for (first, then) in [
            (DiscKind::Dvd, DiscKind::BluRay),
            (DiscKind::BluRay, DiscKind::Dvd),
        ] {
            let image = dir.join(format!("{first:?}.iso"));
            project.settings.kind = first;
            let _ = build(&project, &options(OutputKind::Iso, image.clone()))?;
            let made = std::fs::read(&image)?;
            let (own, there) = match first {
                DiscKind::Dvd => ("VIDEO_TS/VIDEO_TS.IFO", super::DVD_IMAGE_THERE),
                DiscKind::BluRay => ("BDMV/index.bdmv", super::BLU_RAY_IMAGE_THERE),
            };
            assert!(holds(&image, own)?, "{first:?}");
            project.settings.kind = then;
            let said = build(&project, &options(OutputKind::Iso, image.clone()))
                .err()
                .ok_or_else(|| format!("a {then:?} image was built over the {first:?} one"))?;
            assert!(
                said.contains(there)
                    && said.contains(&image.display().to_string())
                    && said.contains("choose another file name"),
                "{said}"
            );
            assert!(
                std::fs::read(&image)? == made,
                "{first:?}: the image changed"
            );
            // From the disc folder of the other kind.
            let folder = dir.join(format!("{then:?}"));
            let _ = build(&project, &options(OutputKind::Folder, folder.clone()))?;
            let said = super::build_from_source(
                &project,
                &super::Source::Folder(folder),
                &options(OutputKind::Iso, image.clone()),
                &mut |_, _| {},
            )
            .err()
            .ok_or("an image from the folder was built over it")?;
            assert!(said.contains(there), "{said}");
            assert!(
                std::fs::read(&image)? == made,
                "{first:?}: the image changed"
            );
            // The same disc again.
            project.settings.kind = first;
            let _ = build(&project, &options(OutputKind::Iso, image.clone()))?;
            assert!(holds(&image, own)?, "{first:?} again");
        }
        // A file that is no disc image.
        let other = dir.join("other.iso");
        std::fs::write(&other, b"no disc")?;
        project.settings.kind = DiscKind::BluRay;
        let _ = build(&project, &options(OutputKind::Iso, other.clone()))?;
        assert!(holds(&other, "BDMV/index.bdmv")?);
        // An image with the first files of both discs (a DVD whose ROM content holds a Blu-ray's `BDMV`) is not
        // stopped: the same disc built again replaces it, as before.
        let rom = dir.join("rom");
        std::fs::create_dir_all(rom.join("BDMV"))?;
        std::fs::write(rom.join("BDMV").join("index.bdmv"), b"INDX0200")?;
        project.settings.kind = DiscKind::Dvd;
        project.settings.rom_content = Some(rom.display().to_string());
        let both = dir.join("both.iso");
        let _ = build(&project, &options(OutputKind::Iso, both.clone()))?;
        assert!(holds(&both, "VIDEO_TS/VIDEO_TS.IFO")? && holds(&both, "BDMV/index.bdmv")?);
        let _ = build(&project, &options(OutputKind::Iso, both.clone()))?;
        assert!(holds(&both, "VIDEO_TS/VIDEO_TS.IFO")? && holds(&both, "BDMV/index.bdmv")?);
        Ok(())
    }

    /// M6.681: a label made from a Japanese image name keeps its letters (it was all `_`); ASCII is as before.
    #[test]
    fn a_label_from_a_japanese_name_keeps_its_letters() {
        assert_eq!(super::volume_label("my disc-1"), "MY_DISC_1");
        assert_eq!(super::volume_label("運動会２０２６"), "運動会２０２６");
        assert_eq!(super::volume_label("旅行 😀 ビデオ"), "旅行___ビデオ");
    }
}

/// Sectors a single-layer DVD holds (4.7 GB); larger DVD-9 images need a layer break.
pub const SINGLE_LAYER_SECTORS: u32 = 2_295_104;

/// [`SINGLE_LAYER_SECTORS`], which a test of this crate may make fewer (M6.1483: a small disc that needs two layers).
fn single_layer_sectors() -> u32 {
    #[cfg(test)]
    if let Some(sectors) = tests::SINGLE_LAYER.with(std::cell::Cell::get) {
        return sectors;
    }
    SINGLE_LAYER_SECTORS
}

/// Largest layer-0 size of a dual-layer DVD±R in sectors.
pub const LAYER0_MAX_SECTORS: u32 = 2_086_912;

/// The sectors a dual-layer DVD holds (two layers of [`LAYER0_MAX_SECTORS`]), which a test of this crate may make fewer
/// (M6.1633: a small disc larger than two layers).
fn two_layer_sectors() -> u64 {
    #[cfg(test)]
    if let Some(sectors) = tests::TWO_LAYERS.with(std::cell::Cell::get) {
        return sectors;
    }
    u64::from(LAYER0_MAX_SECTORS) * 2
}

/// Choose the layer break of a dual-layer image: the smallest cell start that keeps layer 0 at least as large as layer 1
/// (break ≥ half of the image) and fits layer 0. `cell_starts` are absolute image sectors.
pub fn choose_layer_break(total_sectors: u32, cell_starts: &[u32]) -> Option<u32> {
    let half = total_sectors.div_ceil(2);
    cell_starts
        .iter()
        .copied()
        .filter(|&s| s >= half && s <= LAYER0_MAX_SECTORS)
        .min()
}

#[cfg(test)]
mod layer_tests {
    use super::choose_layer_break;

    #[test]
    fn layer_break_is_the_first_cell_past_half() {
        let cells = [300, 1_500_000, 1_900_000, 2_050_000, 2_100_000];
        assert_eq!(choose_layer_break(3_800_000, &cells), Some(1_900_000));
        assert_eq!(choose_layer_break(4_000_000, &cells), Some(2_050_000));
        assert_eq!(choose_layer_break(4_400_000, &cells), None); // 2_200_000 > layer 0
    }
}
