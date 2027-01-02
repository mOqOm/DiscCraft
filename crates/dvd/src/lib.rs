//! DiscCraft DVD-Video VIDEO_TS builder for milestone M3.
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]

pub mod cache;
mod chapter_subtitles;
mod close_chapters;
pub use close_chapters::close_chapters;
mod closed_up;
mod cue_layout;
mod cue_shown;
mod cut_length;
pub use cue_shown::{CueColors, cues_drawn_at, subtitle_picture};
mod aside_menus;
mod menus;
/// The register that counts a moving menu's plays (the preview keeps it over a page turn).
pub use disccraft_nav::MENU_LOOPS_GPRM;
/// M6.1680: the registers of the playlist that plays and of the override that waits.
pub use disccraft_nav::PLAYLIST_AND_OVERRIDE_GPRMS;
pub use menus::{
    ClipPlays, HdMotionMenu, MenuBytes, MenuSound, MenuTimes, MotionMenu, PreviewNames, clip_plays,
    encode_hd_motion_menu, encode_motion_menu, hd_menu_options, menu_play_seconds,
    menu_plays_again, menu_times, menus_cut,
};
mod thumbnails;
pub use thumbnails::{ThumbnailFrame, source_picture, still_thumbnails};
mod ac3_track;
mod demux;
mod demux_mkv;
mod demux_mp4;
mod dts_track;
mod mended_ac3;
pub use dts_track::{DtsTrack, disc_dts, of_track as dts_of_track};
mod film_pace;
mod for_image;
pub use for_image::VobsForImage;
mod h264_cut;
mod h264_open;
mod kept_hrd;
pub use kept_hrd::{H264Misfit, h264_mended, h264_misfit, hrd_rewritten};
#[doc(hidden)]
pub use kept_hrd::{
    forget_h264_looks_for_tests, h264_looks_for_tests, h264_mend_reads_for_tests,
    h264_mends_for_tests, slow_h264_looks_for_tests, slow_h264_mends_for_tests,
};
mod join_pictures;
pub mod sei_times;
pub use join_pictures::{PicturePart, join_pictures};
mod on_time;
mod open_start;
mod output;
mod parental;
mod pgs_spu;
mod picture_track;
pub use picture_track::{
    PictureTrack, SubtitlePicture, is_picture_track, picture_subtitle_times, picture_subtitles_end,
};
pub use vobsub::vobsub_streams;
mod prepare;
mod project_look;
mod read_again;
pub use project_look::{ProjectLook, asset_walks, clip_walks};
pub use read_again::{CHANGED, FileStamp, GONE, ReadAgain, Watched};
mod preview;
mod sup;
mod vobsub;
pub use cut_length::LONGEST_AGAIN;
pub use demux::same_rate as same_bd_rate;
pub use demux::{
    BdBuffer, BdMismatch, BdVideoFormat, FoundForABuild, Passthrough, TsUnits, bd_mismatch,
    buffer_over_level, demux_h264_for_bd, demux_mpeg2_for_bd, demux_video_for_bd, h264_fits_bd,
    mpeg2_fits_bd, narrow_h264_width, narrow_mpeg2_width, video_fits_bd,
};
pub use demux_mkv::H264Samples;
#[doc(hidden)]
pub use demux_mkv::{
    fail_matroska_reads_for_tests, matroska_read_throughs, matroska_reads_for_tests,
    slow_matroska_reads_for_tests,
};
/// M6.1769: the form of a Dolby Digital stream (its channels, rate and sampling rate) an [`Ac3Change`] tells.
pub use disccraft_transcode::Ac3Form;
pub use disccraft_transcode::OneLook;
pub use h264_cut::{
    CutPoints, Encoded, TrimmedClip, TrimmedPassthrough, bd_cut_points, cut_index_dir,
};
pub use h264_open::{fits_a_buffer, fits_the_buffer};
/// M6.1658: the cache the estimates look for rendered slideshows in.
pub use prepare::ShowsIn;
/// M6.1694: for the tests of that alone.
#[doc(hidden)]
pub use prepare::UncountedFileSystem;
/// M6.1712: the rate of an SD Blu-ray's title of another format.
pub use prepare::hd_on_sd_title_bitrate;
/// M6.1769: where the Dolby Digital of a file changes its form in what a disc plays of it.
pub use prepare::{Ac3Change, DamagedSound, ac3_change, damaged_sound};
pub use prepare::{
    BdLongGop, BdMisfit, ClipOverRoom, DvdMisfit, Estimate, HdBudget, LAYER0_MAX_SECTORS,
    LayerEstimate, LongGop, OverRoom, PaceMisfit, PlayedIn, TimelineRate, TooMuchSound,
    TranscodeStatus, any_still_looked_at, asset_dvd_film, asset_goes_as_is, bd_big_buffer,
    bd_big_buffer_in, bd_long_gops, bd_misfit, bd_mpeg2_long_gop, bd_player_misfit,
    bd_player_misfit_in, bd_player_misfits, chosen_field_order, clips_over_room,
    container_gop_starts, dvd_mismatch, encode_hd_slideshow, estimate, file_still_looked_at,
    frames_anew, hd_budget, hd_budgets, hd_default_kbps, hd_menu_kbps, hd_slideshow_rendered,
    is_put_on_time, is_too_much_sound, long_gop_cuts, long_gops, made_fields, mux_bytes,
    pace_misfits, plays_other_kinds, rooms_too_small, sound_frames_at, sound_made_bytes,
    sound_only_frames, sound_only_seconds, still_looked_at, taken_out_bytes, timeline_rates,
    title_room_kbps, too_much_sound, transcode_status, transcoded_video, video_fits_as_is,
    video_fits_bluray_as, video_fits_bluray_but_for_kinds, video_fits_disc, with_black_for_sound,
};
pub use prepare::{
    CHAPTER_TAIL_FRAMES, audio_clip_end_frame, black_after_video, built_black_seconds,
    check_gap_length, check_title_length, content_end_frame, hd_black_made_bytes,
    hd_black_notes_of, is_built_black, note_hd_blacks, sound_end_frame, sound_file_frames,
    title_end_frame, with_black_after_video,
};
pub use prepare::{ClipSizes, SILENCE_SECONDS, clip_sizes, with_silent_tracks};
/// M6.1616: a disc that came out larger than the project's, made again at lower rates so that it fits.
pub use prepare::{DiscFit, FitWatch, disc_fit, forget_fit};
pub use prepare::{
    TitleNotes, black_made_bytes, converted_video_bytes, joined_video_bytes,
    motion_menus_made_bytes, note_titles, title_notes_of,
};
pub use prepare::{as_built, has_still_clips, is_still, still_frames, with_rendered_stills};
pub use prepare::{clip_sound_seconds, held_seconds, sound_past_pictures};
pub use sup::PgSegment;

pub use preview::{disc_model, preview_model, preview_project};
mod source;
mod stops;
mod title_format;
pub use stops::{
    BuildStop, Fault, LeftOff, StopItem, barely_sent, build_stops, certain_stops, chapters_moved,
    counted_on_the_disc, left_off, of_the_disc, refusal, sound_left_out, undecodable_message,
    with_parental_titles, without,
};
pub use title_format::{
    asset_bd_codec, asset_bd_mpeg2, asset_bd_video, asset_timecode_rate, asset_timecode_rate_by,
    encodes_any_title, encodes_asset, encodes_title, format_of_its_own, has_hd_on_sd, hd_on_sd,
    known_file_format, known_film, source_bd_video, timecode_rate_of, timecode_rate_without_video,
    timeline_timecode, timeline_timecode_rate, timeline_timecode_rate_by, title_bd_codec,
    title_bd_video, title_made_fields, titles_clips_behind,
};
pub mod streams;
pub use streams::{
    SubtitleCue, SubtitleTrack, TitleAudio, TitleSource, TitleStreams, load_timeline_for_hd,
    load_title_streams, load_title_streams_for_hd, pgs_subtitle, slide_subtitles_sized,
    subtitle_tracks_sized,
};
mod parallel;
pub use parallel::set_parallel_transcodes;
mod subtitle_load;
pub use subtitle_load::{SubtitleTracks, bd_subtitles, subtitle_graphics};

/// M6.1673: closes the media files kept open in a folder (a build's cache): see `disccraft_transcode::close_media_in`.
pub use disccraft_transcode::close_media_in;
/// M6.1563: lets the readers of the files converted since the last time go, with the pictures they decoded ahead: see
/// `disccraft_transcode::let_go_of_converted_pictures`.
pub use disccraft_transcode::let_go_of_converted_pictures;
/// M6.1394: works out on a thread of its own how long the sound of a video plays (whether it plays on after its
/// pictures), and tells whether that is being worked out. M6.1725: the control channel waits for it before a command
/// marks a file so.
pub use disccraft_transcode::look_at_sound_end;
/// M6.1416: whether a media file is open (its length known), opening it on a thread of its own, and whether it is still
/// being opened so. M6.1660: what the window asks of a file's headers, asked ahead of it on a thread of its own, and whether
/// it is open as media.
pub use disccraft_transcode::{
    Ahead, ask_ahead, asked_ahead, asked_count, asking_ahead, media_open, probe_ready,
    wait_for_asked, warm, warming,
};
/// M6.1367: a thread that does not wait for what is worked out of media files on threads of their own (the window's), and
/// whether an MPEG-2 video's GOPs are being read. M6.1399: an edit put off while they are, and those it found unread.
pub use disccraft_transcode::{
    NoWait, PutOff, not_waited, reading_groups, slow_group_reads_for_tests, unread,
    waits_for_answers,
};
/// Asks the running transcodes to stop, lets them run again, and what a stopped one says: see
/// `disccraft_transcode::request_stop`.
pub use disccraft_transcode::{STOPPED, clear_stop, request_stop, stop_requested};
/// M6.1663: whether reading a file failed after a moment (an edit put off waits for it no more).
pub use disccraft_transcode::{reading_failed_since, reading_failures};

/// Tells the media reader what `project` chose for its files' pictures (Interpret Footage: a pixel aspect ratio
/// of the project's choosing), before the project is built, transcoded or asked for its transcode status. The
/// engine does the same for a project that is open. M6.1456: and which files' sound that moved to another PID on the way
/// is heard as one ([`Project::joined_sound_paths`]), for as long as what it gives lives (the build holds it).
#[must_use = "the sound that moved is heard as one only while this lives"]
pub fn sync_media_choices(project: &Project) -> disccraft_transcode::JoinedSounds {
    disccraft_transcode::set_pixel_aspects(project.pixel_aspects());
    let joined = disccraft_transcode::JoinedSounds::new();
    joined.set(project.joined_sound_paths());
    joined
}

/// UOP0, Time play / Time search: prohibited in the first play PGC and in menus (it means nothing there), as
/// Encore writes them.
pub(crate) const UOP_TIME_PLAY: u32 = 0x0000_0001;
mod vmg;
mod vts;

use std::path::{Path, PathBuf};

use disccraft_ifo::{IfoError, Standard, TitleEntry, VmCommand, VmgMenus};
use disccraft_nav::{ChapterPlaylistNav, Cmd, CompiledNav, DiscMenus, NavError, TitleNav, compile};
use disccraft_project::{
    DiscKind, Project, Slideshow, Tick, Timeline, TimelineId, VideoStandard, has_errors,
};
use disccraft_psmux::es::VideoStream;
use disccraft_psmux::mux::MuxError;
use thiserror::Error;

/// Errors returned while building a DVD-Video folder.
#[derive(Debug, Error)]
pub enum DvdError {
    /// Filesystem error.
    #[error("io error at {path:?}: {message}")]
    Io {
        /// Path involved in the failure.
        path: PathBuf,
        /// Human-readable message.
        message: String,
    },
    /// Input is understood but not supported.
    #[error("unsupported: {0}")]
    Unsupported(String),
    /// Input is invalid or inconsistent.
    #[error("invalid: {0}")]
    Invalid(String),
    /// Program stream muxing failed.
    #[error("mux error: {0}")]
    Mux(String),
    /// The video and the sound of a title are more than a DVD is read in time for.
    #[error("mux error: {0}")]
    Late(String),
    /// IFO/BUP writing or validation failed.
    #[error("ifo error: {0}")]
    Ifo(String),
}

impl From<MuxError> for DvdError {
    fn from(err: MuxError) -> Self {
        match err {
            MuxError::Late(message, _) => Self::Late(message),
            err => Self::Mux(err.to_string()),
        }
    }
}

impl From<IfoError> for DvdError {
    fn from(err: IfoError) -> Self {
        Self::Ifo(err.to_string())
    }
}

/// Maps navigation compilation errors to invalid project errors.
impl From<NavError> for DvdError {
    fn from(err: NavError) -> Self {
        Self::Invalid(err.to_string())
    }
}

/// Create an I/O error with path context.
pub(crate) fn io_error(path: &Path, err: std::io::Error) -> DvdError {
    DvdError::Io {
        path: path.to_path_buf(),
        message: err.to_string(),
    }
}

/// Convert navigation command bytes to IFO VM commands.
pub(crate) fn vm_commands(cmds: &[Cmd]) -> Vec<VmCommand> {
    cmds.iter().copied().map(VmCommand).collect()
}

/// Per-title build result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TitleReport {
    /// Timeline id for timeline titles, slideshow id for slideshow titles, chapter playlist id for chapter
    /// playlist titles.
    pub timeline: u64,
    /// One-based title number (the TT_SRPT entry).
    pub title: u8,
    /// One-based VTS number.
    pub vts: u8,
    /// Number of chapters / cells.
    pub chapters: usize,
    /// Title VOBS sector count.
    pub sectors: u32,
    /// Title duration in 90 kHz ticks.
    pub duration_90k: u32,
    /// The cell (1-based, in the title's program chain) that starts at the manual layer break, when it is in this
    /// title, or at the one the build of a dual-layer image puts there itself ([`BreakAt`]).
    pub layer_break_cell: Option<u8>,
}

/// M6.1483: where the build of a dual-layer image puts its layer break itself (自動) when no cell of the disc starts
/// where it goes (Encore CS6 makes one there too): a cell of its own, that starts no program and that a player may
/// pause at, at the VOBU that starts `time_90k` after the start of title set `vts`'s title (its VOBU_S_PTM after that
/// of the title set's first VOBU). A title set that is no timeline's has none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BreakAt {
    /// The title set.
    pub vts: u8,
    /// From the start of its title (90 kHz).
    pub time_90k: u64,
}

/// The frame (at the disc's rate) nearest to `ticks` from a title's start, and that frame's time in 90 kHz ticks:
/// where the build puts a chapter or the manual layer break.
#[must_use]
pub fn frame_of(ticks: i64, standard: disccraft_project::VideoStandard) -> (u64, u64) {
    let frame = prepare::frame_at(ticks, standard);
    let per_frame: u64 = match standard {
        disccraft_project::VideoStandard::Ntsc => 3_003,
        disccraft_project::VideoStandard::Pal => 3_600,
    };
    (frame, frame.saturating_mul(per_frame))
}

/// Complete VIDEO_TS build result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DvdBuildReport {
    /// Path to the written VIDEO_TS folder.
    pub video_ts: PathBuf,
    /// Titles in VTS order.
    pub titles: Vec<TitleReport>,
    /// Total bytes written.
    pub total_bytes: u64,
}

/// Built title reports and VMG inputs.
pub(crate) struct BuiltTitles {
    /// Per-title reports.
    pub(crate) reports: Vec<TitleReport>,
    /// VMG title search pointer entries.
    pub(crate) entries: Vec<TitleEntry>,
    /// VTS attribute blocks.
    pub(crate) attrs: Vec<Vec<u8>>,
    /// Total bytes written for all title sets.
    pub(crate) total_bytes: u64,
}

/// Convert a project tick to a 27 MHz timestamp.
/// The lines a subpicture may cover on a frame `frame_height` lines high: 478 on 525/60 (NTSC), 573 on 625/50 (PAL).
/// (Wikipedia's DVD-Video article gives 720 x 478 and 720 x 537; 537 reads as 573 with two digits swapped, as the
/// 625/50 frame has 576 lines.)
pub(crate) fn subpicture_lines(frame_height: u16) -> u16 {
    if frame_height <= 480 { 478 } else { 573 }
}

/// Cuts the rows of a subpicture at `y` that fall below the area a subpicture may cover on a frame
/// `frame_height` lines high (see [`subpicture_lines`]).
pub(crate) fn fit_subpicture(bitmap: &mut disccraft_spu::Bitmap, y: u16, frame_height: u16) {
    let rows = subpicture_lines(frame_height).saturating_sub(y);
    if bitmap.height > rows {
        bitmap.height = rows.max(1);
        bitmap
            .pixels
            .truncate(usize::from(bitmap.width).saturating_mul(usize::from(bitmap.height)));
    }
}

pub fn ticks_to_27m(t: Tick) -> i64 {
    t.0.checked_div(9408).unwrap_or(i64::MIN)
}

/// Convert allowed region codes to the DVD prohibited-region mask.
pub fn region_mask(regions: &[u8]) -> u8 {
    if regions.is_empty() {
        return 0;
    }

    let mut mask = 0xffu8;
    for &region in regions {
        if (1..=8).contains(&region)
            && let Some(bit) = 1u8.checked_shl(u32::from(region - 1))
        {
            mask &= !bit;
        }
    }
    mask
}

/// Progress panel ▸ Stop while the titles are multiplexed: the build ends before the next title set is written
/// (one that is being written is finished first).
fn stop_between_titles() -> Result<(), DvdError> {
    if stop_requested() {
        return Err(DvdError::Unsupported(STOPPED.to_string()));
    }
    Ok(())
}

/// Build a DVD-Video folder from a project.
///
/// # Errors
///
/// Returns [`DvdError::Invalid`] for invalid projects or navigation,
/// [`DvdError::Unsupported`] for unsupported media, and I/O, mux, or IFO
/// errors when writing fails.
pub fn build_video_ts(project: &Project, out_dir: &Path) -> Result<DvdBuildReport, DvdError> {
    build_video_ts_with(
        project,
        out_dir,
        &out_dir.join("disccraft-cache"),
        &mut |_, _| {},
    )
}

/// Encore's Transcode Now: makes the transcodes a build of `project` would make and keeps them in `cache_dir`,
/// where the build then finds them. With `only`, just those of the timelines that play that asset. For a DVD (a
/// Blu-ray's SD titles in MPEG-2: [`transcode_bd_titles_now`]; those it encodes itself are made by
/// `disccraft_bd::transcode_now`).
///
/// # Errors
///
/// As a build's transcodes: media that cannot be read or converted, and I/O errors.
pub fn transcode_now(
    project: &Project,
    cache_dir: &Path,
    only: Option<disccraft_project::AssetId>,
    progress: &mut dyn FnMut(&str, f32),
) -> Result<(), DvdError> {
    // (M6.1655: what each title is made of, as the build notes it.)
    let notes = prepare::title_notes(project, cache_dir);
    transcode_titles_now(project, cache_dir, (only, &notes), progress)
}

/// M6.1655: [`transcode_now`] of the titles in MPEG-2 of an SD Blu-ray, `project` as its build has changed it for itself,
/// with `notes` of what each of them is made of worked out before that ([`title_notes_of`]), as its build has them.
///
/// # Errors
///
/// As [`transcode_now`].
pub fn transcode_bd_titles_now(
    project: &Project,
    cache_dir: &Path,
    (only, notes): (Option<disccraft_project::AssetId>, &TitleNotes),
    progress: &mut dyn FnMut(&str, f32),
) -> Result<(), DvdError> {
    transcode_titles_now(project, cache_dir, (only, notes.notes()), progress)
}

/// [`transcode_now`], with `notes` ([`prepare::title_notes`]) of the project as the build is given it. M6.1655: and each
/// title as the build prepares it ([`ReadyTitle::of`]), of the timelines that play `only`: a DVD's with the videos in
/// place of its parental chapters (with `only`, of the timelines whose chapters that asset takes the place of too), which
/// were left to the build (it converted them, and the transcode status said they were not until then); and the video of
/// each noted ([`prepare::note_title_videos`]): the room the next build asked for counted the video joined of its clips,
/// and its black, again (of a DVD's 10-second title with 50 seconds of sound after it, 11.12 MB of nothing it wrote).
fn transcode_titles_now(
    project: &Project,
    cache_dir: &Path,
    (only, notes): (Option<disccraft_project::AssetId>, &[(u64, PathBuf)]),
    progress: &mut dyn FnMut(&str, f32),
) -> Result<(), DvdError> {
    let sounded = prepare::as_built(project, cache_dir, &|_, _| None)?;
    let project: &Project = &sounded;
    let budget = prepare::budget(project)?;
    prepare::prepare_all_of(project, cache_dir, &budget, progress, true, only)?;
    let plays = |timeline: &disccraft_project::Timeline| {
        only.is_none_or(|asset| {
            let alternatives = timeline.parental_chapters.iter();
            prepare::timeline_uses(timeline, asset)
                || alternatives
                    .map(|parental| parental.alternative)
                    .any(|alternative| alternative == asset)
        })
    };
    let mut videos = std::collections::BTreeMap::new();
    for timeline in project.timelines.values() {
        if !plays(timeline) || encodes_title(project, timeline) {
            continue;
        }
        let extended =
            parental::extended_timeline(project, timeline, (cache_dir, &budget), progress)?;
        let played = extended.as_ref().map_or(timeline, |(extended, _)| extended);
        let prepared = prepare::prepare_title(project, played, cache_dir, &budget, progress)?;
        let _ = videos.insert(timeline.id.0, prepared.video_path);
    }
    prepare::note_title_videos(notes, |id| videos.get(&id).cloned(), cache_dir);
    Ok(())
}

pub use disccraft_transcode::slideshow::Motion as SlideMotion;
/// M6.1283: the parts of the slideshow transitions, which the preview draws as the build does.
pub use disccraft_transcode::transitions as slide_transitions;
pub use menus::{
    loop_seconds, render_hd_motion_menus, render_motion_menus, rendered_hd_motion_menu,
    rendered_motion_menu,
};
pub use prepare::slide_motion;
pub use prepare::transition_kind as slide_transition;
/// M6.1286: the renderer's options of a transition, which the preview draws with as the build does.
pub use prepare::transition_options as slide_transition_options;
pub use prepare::{revert_transcodes, revert_transcodes_of, undecodable_videos, with_clip_sounds};
pub use prepare::{show_black, shown_black, viewed_slideshow};

/// File ▸ Render ▸ Slideshow: transcodes the slideshows (`only`: one of them) into `cache_dir`, at the rate the
/// whole project gives them, so a build with that cache takes them as they are. Returns how many.
///
/// # Errors
///
/// When a slideshow's pictures or sound cannot be read or encoded, or the cache cannot be written.
pub fn render_slideshows(
    project: &Project,
    cache_dir: &Path,
    only: Option<u64>,
    progress: &mut dyn FnMut(&str, f32),
) -> Result<usize, DvdError> {
    let budget = prepare::budget(project)?;
    prepare::prepare_slideshows(project, cache_dir, &budget, progress, only)
}

/// M6.1290: whether each slideshow of `project` is rendered into `cache_dir` for the project as it is now (File ▸ Render ▸
/// Slideshow, or a build that made it): the files a build would take as they are, by the keys it looks them up by, at the
/// rates the whole project gives the shows. For a DVD, or a Blu-ray with SD MPEG-2 video (an HD Blu-ray's:
/// `disccraft_bd::rendered_slideshows`). None is when those rates cannot be worked out. Reads every slide's file and probes
/// the project's media: ask it off the window's thread.
#[must_use]
pub fn rendered_slideshows(
    project: &Project,
    cache_dir: &Path,
) -> std::collections::BTreeMap<u64, RenderedShow> {
    let budget = prepare::budget(project).ok();
    project
        .slideshows
        .iter()
        .map(|(id, slideshow)| {
            let rendered = match &budget {
                Some(budget) => prepare::slideshow_rendered(project, slideshow, cache_dir, budget),
                None => RenderedShow::not(slideshow),
            };
            (*id, rendered)
        })
        .collect()
}

/// M6.1300: what of a slideshow is rendered into a build's cache, for the project as it is now.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RenderedShow {
    /// The show's pictures and sound as a build takes them (File ▸ Render ▸ Slideshow, or a build that made them).
    pub whole: bool,
    /// Each slide's tile: whether the pieces it stands for are rendered (its pan and zoom, the transitions into and out of
    /// it: Encore's line over the tile, docs/encore-behavior.md 9.10).
    pub slides: Vec<bool>,
}

impl RenderedShow {
    /// Nothing of `slideshow` rendered.
    #[must_use]
    pub fn not(slideshow: &disccraft_project::Slideshow) -> Self {
        Self {
            whole: false,
            slides: vec![false; slideshow.slides.len()],
        }
    }
}

/// Whether `timeline` plays `asset` (a video clip or an audio track).
#[must_use]
pub fn timeline_uses(
    timeline: &disccraft_project::Timeline,
    asset: disccraft_project::AssetId,
) -> bool {
    prepare::timeline_uses(timeline, asset)
}

/// Like [`build_video_ts`], with an explicit transcode cache folder and a progress callback
/// (`(asset name, fraction 0..=1)` while an asset is being transcoded).
pub fn build_video_ts_with(
    project: &Project,
    out_dir: &Path,
    cache_dir: &Path,
    progress: &mut dyn FnMut(&str, f32),
) -> Result<DvdBuildReport, DvdError> {
    build(project, out_dir, cache_dir, progress, (None, None))
}

/// [`build_video_ts_with`] with the layer break the build of a dual-layer image puts itself at `at` (M6.1483).
///
/// # Errors
///
/// As [`build_video_ts_with`].
pub fn build_video_ts_breaking(
    project: &Project,
    out_dir: &Path,
    cache_dir: &Path,
    progress: &mut dyn FnMut(&str, f32),
    at: Option<BreakAt>,
) -> Result<DvdBuildReport, DvdError> {
    build(project, out_dir, cache_dir, progress, (None, at))
}

/// [`build_video_ts_with`] for a disc image (M6.1214): the folder is whole but for the titles' VOBs (`VTS_xx_1.VOB` on),
/// which are planned and given back, to be written where the image has them. The report is the folder's.
///
/// # Errors
///
/// As [`build_video_ts_with`].
pub fn build_video_ts_for_image(
    project: &Project,
    out_dir: &Path,
    cache_dir: &Path,
    progress: &mut dyn FnMut(&str, f32),
) -> Result<(DvdBuildReport, Vec<VobsForImage>), DvdError> {
    build_video_ts_for_image_breaking(project, out_dir, cache_dir, progress, None)
}

/// [`build_video_ts_for_image`] with the layer break the build of a dual-layer image puts itself at `at` (M6.1483).
///
/// # Errors
///
/// As [`build_video_ts_with`].
pub fn build_video_ts_for_image_breaking(
    project: &Project,
    out_dir: &Path,
    cache_dir: &Path,
    progress: &mut dyn FnMut(&str, f32),
    at: Option<BreakAt>,
) -> Result<(DvdBuildReport, Vec<VobsForImage>), DvdError> {
    let mut later = Vec::new();
    let report = build(
        project,
        out_dir,
        cache_dir,
        progress,
        (Some(&mut later), at),
    )?;
    Ok((report, later))
}

/// [`build_video_ts_with`], or (with `later`, where the titles' VOBs go) [`build_video_ts_for_image`]; with the layer break
/// the build of a dual-layer image puts itself at `at`.
fn build(
    project: &Project,
    out_dir: &Path,
    cache_dir: &Path,
    progress: &mut dyn FnMut(&str, f32),
    (later, at): (Option<&mut Vec<VobsForImage>>, Option<BreakAt>),
) -> Result<DvdBuildReport, DvdError> {
    // M6.1530: what each timeline's title is made of, for the room the next build asks for to know its joined video.
    let notes = prepare::title_notes(project, cache_dir);
    // M6.1335: a sound-only timeline plays over black; M6.1336: a still clip plays a video of its picture.
    let sounded = prepare::as_built(project, cache_dir, &|_, _| None)?;
    let project: &Project = &sounded;
    // M6.1499: what is read again once the disc made there before is taken away.
    let mut again = ReadAgain::of(project, true);
    // (M6.1243: what each file's clips make of it is found once, not for each clip.)
    let _same = ProjectLook::new(project);
    // M6.867: what would stop it once its conversions have run.
    if let Some(problem) = refusal(project) {
        return Err(DvdError::Invalid(problem));
    }
    let (title_count, vts_count) = validate_project(project)?;
    let mut prep = PrepareCtx {
        cache_dir,
        budget: prepare::budget(project)?,
        progress,
        later,
        title_set_menus: None,
        layer_break: at,
        ready: Ready::default(),
        read_again: ReadAgain::default(),
    };
    // Transcode the titles in parallel first; the titles below then come from the cache.
    prepare::prepare_all(project, prep.cache_dir, &prep.budget, prep.progress)?;
    let nav = compile(project)?;
    // M6.1301: the menus of the other aspect ratio than the first menu's go into a title set's menus.
    let placed = aside_menus::disc_menus(project, &nav)?;
    // M6.1499: every title as it is muxed, before the disc made before goes (a file moved, renamed or deleted while it was
    // converted stopped the build once `VIDEO_TS` was cleaned: each title asked its files for their sizes and times
    // again); and what is read again after that is looked at last.
    prep.ready = Ready::of(project, &mut prep)?;
    let ready = &prep.ready.timelines;
    let video = |timeline| {
        ready
            .get(&timeline)
            .map(|title| title.prepared.video_path.clone())
    };
    prepare::note_title_videos(&notes, video, cache_dir);
    for path in prep.ready.read_files(cache_dir) {
        again.by_places_now(&path);
    }
    again.still_there()?;
    prep.read_again = again;

    let video_ts = output::prepare_video_ts(out_dir)?;
    let standard = ifo_standard(project.settings.standard);

    let menus = build_menus_if_needed(project, &placed, &video_ts, standard, cache_dir)?;
    let mut menu_bytes = menus.as_ref().map_or(0, |(_, bytes)| *bytes);
    let menus = menus.map(|(menus, _)| menus);
    if let Some(set) = &placed.title_set {
        let (set_menus, bytes) =
            menus::build_title_set_menus(project, set, &video_ts, standard, cache_dir)?;
        menu_bytes = menu_bytes.saturating_add(bytes);
        prep.title_set_menus = Some((set.vts, set_menus));
    }

    let parental_blocks = parental::has_parental_blocks(project);
    let vmg_set_sectors =
        vmg::vmg_set_sectors(title_count, vts_count, menus.as_ref(), parental_blocks)?;
    let built = build_titles(
        project,
        &nav,
        &video_ts,
        standard,
        vmg_set_sectors,
        &mut prep,
    )?;

    let first_play = vm_commands(&nav.first_play);
    let vmg_bytes = vmg::write_vmg(
        &video_ts,
        &built.entries,
        &built.attrs,
        (standard, project.menus_wide()),
        (&first_play, nav.first_play_prohibited_ops),
        menus,
        (&project.settings.regions, parental_blocks),
    )?;

    let total_bytes = built
        .total_bytes
        .checked_add(menu_bytes)
        .and_then(|x| x.checked_add(vmg_bytes))
        .ok_or_else(|| DvdError::Invalid("total byte count overflow".to_string()))?;

    Ok(DvdBuildReport {
        video_ts,
        titles: built.reports,
        total_bytes,
    })
}

/// Validate project-level constraints. Returns the title count (timelines, slideshows and chapter playlists)
/// and the title set count (timelines and slideshows: a chapter playlist shares its master's title set).
pub(crate) fn validate_project(project: &Project) -> Result<(usize, usize), DvdError> {
    if project.settings.kind != DiscKind::Dvd {
        return Err(DvdError::Unsupported(
            "only DVD-Video projects are supported".to_string(),
        ));
    }
    validate_contents(project)
}

/// [`validate_project`] without the disc kind: the project's files are all in it, and it has 1 to 99 titles. (M6.1375:
/// what else its check has against it stops the build only where a disc cannot hold it, [`refusal`]; Encore CS6's goes on
/// too, after Ignore and Continue, and so does its Project Preview.) The errors are named by their messages.
pub(crate) fn validate_contents(project: &Project) -> Result<(usize, usize), DvdError> {
    let problems: Vec<_> = project
        .check()
        .into_iter()
        .filter(|problem| problem.code == "missingAsset")
        .collect();
    if has_errors(&problems) {
        let errors: Vec<String> = problems
            .iter()
            .filter(|problem| problem.severity == disccraft_project::Severity::Error)
            .map(|problem| stops::with_its_name(project, &problem.message))
            .collect();
        return Err(DvdError::Invalid(format!(
            "the project check found errors: {}",
            errors.join("; ")
        )));
    }

    let vts_count = project
        .timelines
        .len()
        .checked_add(project.slideshows.len())
        .ok_or_else(|| DvdError::Invalid("too many titles".to_string()))?;
    let title_count = vts_count
        .checked_add(project.chapter_playlists.len())
        .ok_or_else(|| DvdError::Invalid("too many titles".to_string()))?;

    if vts_count == 0 || title_count > 99 {
        return Err(DvdError::Invalid(
            "DVD projects require between 1 and 99 titles".to_string(),
        ));
    }

    Ok((title_count, vts_count))
}

/// Build menu tables only when menus or hidden PGCs exist.
fn build_menus_if_needed(
    project: &Project,
    placed: &DiscMenus,
    video_ts: &Path,
    standard: Standard,
    cache_dir: &Path,
) -> Result<Option<(VmgMenus, u64)>, DvdError> {
    if project.menus.is_empty() && placed.hidden.is_empty() && placed.vmgm.is_empty() {
        return Ok(None);
    }

    let (menus, bytes) = menus::build_menus(project, placed, video_ts, standard, cache_dir)?;
    Ok(Some((menus, bytes)))
}

/// Inputs for turning assets into DVD-compliant streams (see `prepare.rs`).
struct PrepareCtx<'a> {
    cache_dir: &'a Path,
    budget: prepare::Budget,
    progress: &'a mut dyn FnMut(&str, f32),
    /// M6.1214: where the titles' VOBs go when they are written into a disc image later, not into the folder now.
    later: Option<&'a mut Vec<VobsForImage>>,
    /// M6.1301: the menus of a title set (its VTSN) that are more than its root menu, with their `VTS_xx_0.VOB`.
    title_set_menus: Option<(u8, disccraft_ifo::VtsMenus)>,
    /// M6.1483: where the build of a dual-layer image puts its layer break itself.
    layer_break: Option<BreakAt>,
    /// M6.1499: the titles prepared before the disc made before goes, by their timeline's or slideshow's id.
    ready: Ready,
    /// M6.1514: the files the timelines play as they were when the build began, for a title converted again.
    read_again: ReadAgain,
}

/// A timeline's title as it is prepared for its title set: its timeline extended by its parental chapters' alternatives,
/// and the files it is muxed from.
struct ReadyTitle {
    extended: Option<(disccraft_project::Timeline, parental::ParentalPlan)>,
    prepared: prepare::PreparedTitle,
}

/// M6.1499: every title of a disc prepared for its title set (its conversions in the cache), before the disc made before
/// is taken away; what is muxed after that reads no file of the project again but those it is muxed from straight.
#[derive(Default)]
struct Ready {
    timelines: std::collections::BTreeMap<u64, ReadyTitle>,
    slideshows: std::collections::BTreeMap<u64, prepare::PreparedTitle>,
}

impl Ready {
    /// Every title of `project`, prepared with `prep`'s cache and budget.
    fn of(project: &Project, prep: &mut PrepareCtx<'_>) -> Result<Self, DvdError> {
        let mut ready = Self::default();
        for timeline in project.timelines.values() {
            let title = ReadyTitle::of(project, timeline, prep)?;
            let _ = ready.timelines.insert(timeline.id.0, title);
        }
        for id in slideshow_ids(project) {
            let slideshow = project
                .slideshows
                .get(&id)
                .ok_or_else(|| DvdError::Invalid("slideshow does not exist".to_string()))?;
            let prepared = prepare::prepare_slideshow(
                project,
                slideshow,
                prep.cache_dir,
                &prep.budget,
                prep.progress,
            )?;
            let _ = ready.slideshows.insert(id, prepared);
        }
        Ok(ready)
    }

    /// The files the titles are muxed from that are not in `cache_dir`: the project's own.
    fn read_files(&self, cache_dir: &Path) -> Vec<PathBuf> {
        let titles = self.timelines.values().map(|title| &title.prepared);
        let all = titles
            .chain(self.slideshows.values())
            .flat_map(prepare::PreparedTitle::files);
        let mut files: Vec<PathBuf> = Vec::new();
        for path in all.filter(|path| !path.starts_with(cache_dir)) {
            if !files.iter().any(|file| file == path) {
                files.push(path.to_path_buf());
            }
        }
        files
    }
}

impl ReadyTitle {
    /// `timeline`'s title, prepared with `prep`'s cache and budget.
    fn of(
        project: &Project,
        timeline: &disccraft_project::Timeline,
        prep: &mut PrepareCtx<'_>,
    ) -> Result<Self, DvdError> {
        // M13.17: a timeline with parental chapters is built extended by its alternatives, as a parental block.
        let extended = parental::extended_timeline(
            project,
            timeline,
            (prep.cache_dir, &prep.budget),
            prep.progress,
        )?;
        let source_timeline = extended.as_ref().map_or(timeline, |(extended, _)| extended);
        let prepared = prepare::prepare_title(
            project,
            source_timeline,
            prep.cache_dir,
            &prep.budget,
            prep.progress,
        )?;
        Ok(Self { extended, prepared })
    }
}

impl PrepareCtx<'_> {
    /// Title set `vts` of `loaded`, built into `video_ts` ([`vts::build_title_set`]); its VOBs are kept for a disc image
    /// when they are written there.
    fn build_title_set(
        &mut self,
        mut loaded: source::LoadedTitle,
        (video_ts, vts, standard): (&Path, u8, Standard),
        nav: &TitleNav,
        more: (&[&ChapterPlaylistNav], Option<&parental::ParentalPlan>),
    ) -> Result<vts::BuiltVts, DvdError> {
        let for_image = self.later.is_some();
        let menus = self
            .title_set_menus
            .as_ref()
            .filter(|(set, _)| *set == vts)
            .map(|(_, menus)| menus);
        let (built, planned) = vts::build_title_set(
            &mut loaded,
            (video_ts, for_image),
            vts,
            standard,
            (nav, menus),
            more,
        )?;
        if let (Some(later), Some(planned)) = (self.later.as_deref_mut(), planned) {
            later.push(VobsForImage::new(vts, planned, loaded));
        }
        Ok(built)
    }
}

struct BuildAccumulator {
    next_start: u32,
    reports: Vec<TitleReport>,
    /// Title search pointer entries with their title numbers (title sets are built in VTS order, which is not
    /// title order once chapter playlists join their master's title set).
    entries: Vec<(u8, TitleEntry)>,
    attrs: Vec<Vec<u8>>,
    total_bytes: u64,
    index: usize,
}

fn build_titles(
    project: &Project,
    nav: &CompiledNav,
    video_ts: &Path,
    standard: Standard,
    vmg_set_sectors: u32,
    prep: &mut PrepareCtx<'_>,
) -> Result<BuiltTitles, DvdError> {
    let total_titles = project
        .timelines
        .len()
        .checked_add(project.slideshows.len())
        .ok_or_else(|| DvdError::Invalid("too many titles".to_string()))?;

    let mut acc = BuildAccumulator {
        next_start: vmg_set_sectors,
        reports: Vec::with_capacity(total_titles),
        entries: Vec::with_capacity(total_titles),
        attrs: Vec::with_capacity(total_titles),
        total_bytes: 0,
        index: 0,
    };

    build_timeline_titles(project, nav, video_ts, standard, prep, &mut acc)?;
    build_slideshow_titles(project, nav, video_ts, standard, prep, &mut acc)?;

    acc.entries.sort_by_key(|(title, _)| *title);
    for (index, (title, _)) in acc.entries.iter().enumerate() {
        if usize::from(*title) != index.saturating_add(1) {
            return Err(DvdError::Invalid(
                "title numbers are not contiguous".to_string(),
            ));
        }
    }
    acc.reports.sort_by_key(|report| report.title);

    Ok(BuiltTitles {
        reports: acc.reports,
        entries: acc.entries.into_iter().map(|(_, entry)| entry).collect(),
        attrs: acc.attrs,
        total_bytes: acc.total_bytes,
    })
}

fn build_timeline_titles(
    project: &Project,
    nav: &CompiledNav,
    video_ts: &Path,
    standard: Standard,
    prep: &mut PrepareCtx<'_>,
    acc: &mut BuildAccumulator,
) -> Result<(), DvdError> {
    for timeline in project.timelines.values() {
        let vts = next_vts(acc)?;
        let title_nav = nav_title(nav, timeline)?;
        let extras: Vec<&ChapterPlaylistNav> = nav
            .chapter_playlists
            .iter()
            .filter(|extra| extra.timeline == timeline.id)
            .collect();
        let place = (video_ts, vts, standard);
        let (built, layer_break_cell) =
            build_timeline_title(project, timeline, place, (title_nav, &extras), prep)?;

        let start = record_built(
            acc,
            timeline.id.0,
            title_nav.title,
            vts,
            built.title_set_sectors,
            built.chapters,
            built.chapters_u16,
            built.vobs_sectors,
            built.duration_90k,
            built.vts_attr_block,
            built.total_bytes,
        )?;
        // The title's mask: its parental block's PGCs' parental IDs (M13.17).
        if let Some((_, entry)) = acc.entries.last_mut() {
            entry.parental_mask = built.parental_mask;
        }
        // The title's report (just recorded) says where its layer break's cell is.
        if let Some(report) = acc.reports.last_mut() {
            report.layer_break_cell =
                layer_break_cell.and_then(|cell| u8::try_from(cell.saturating_add(1)).ok());
        }
        for (extra, nav_extra) in built.extras.iter().zip(&extras) {
            acc.reports.push(TitleReport {
                timeline: nav_extra.chapter_playlist,
                title: nav_extra.title,
                vts,
                chapters: extra.chapters,
                sectors: built.vobs_sectors,
                duration_90k: extra.duration_90k,
                layer_break_cell: None,
            });
            acc.entries.push((
                nav_extra.title,
                TitleEntry {
                    chapters: extra.chapters_u16,
                    vts,
                    vts_ttn: nav_extra.vts_ttn,
                    vts_start_sector: start,
                    parental_mask: 0,
                },
            ));
        }
    }

    Ok(())
}

/// Builds the title set of `timeline`; also gives its layer break's cell (the manual one, or the one the build puts).
///
/// A conversion keeps to what the disc carries beside the sound from its own first picture on. Where clips are joined,
/// or cut out of the middle of it, large pictures may follow large ones all the same, and the multiplexer cannot send
/// them in time: the build ended there, after all the conversions. They are converted again then
/// ([`prepare::Budget::after_late`]).
fn build_timeline_title(
    project: &Project,
    timeline: &disccraft_project::Timeline,
    place: (&Path, u8, Standard),
    nav: (&TitleNav, &[&ChapterPlaylistNav]),
    prep: &mut PrepareCtx<'_>,
) -> Result<(vts::BuiltVts, Option<usize>), DvdError> {
    let usual = prep.budget;
    let ready = prep.ready.timelines.remove(&timeline.id.0);
    let mut built = build_timeline_title_at(project, timeline, place, nav, (prep, ready));
    if prepare::converts_video(project, timeline) {
        let mut next = None;
        while matches!(built, Err(DvdError::Late(_))) {
            let next = next.get_or_insert_with(|| usual.after_late(project, timeline).into_iter());
            let Some(budget) = next.next() else {
                break;
            };
            #[cfg(test)]
            BEFORE_MADE_AGAIN.with_borrow_mut(|before| {
                if let Some(before) = before.as_mut() {
                    before();
                }
            });
            // M6.1514: from the files it plays, which went or cannot be read: said so (the disc made before is gone).
            if let Err(error) = prep
                .read_again
                .there_to_convert_again(project, timeline, place.0)
            {
                prep.budget = usual;
                return Err(error);
            }
            prep.budget = budget;
            built = build_timeline_title_at(project, timeline, place, nav, (prep, None));
        }
        prep.budget = usual;
    }
    built.map_err(|error| match error {
        DvdError::Late(detail) => DvdError::Unsupported(format!(
            "timeline \"{}\": its video and sound are more than a DVD plays in time ({detail}): lower the video's \
             bit rate in Transcode Settings, or use fewer or smaller audio tracks",
            timeline.name
        )),
        other => other,
    })
}

#[cfg(test)]
thread_local! {
    /// M6.1514: what a test does on this thread just before a title is converted again ([`build_timeline_title`]).
    pub(crate) static BEFORE_MADE_AGAIN: std::cell::RefCell<Option<Box<dyn FnMut()>>> =
        const { std::cell::RefCell::new(None) };
}

/// [`build_timeline_title`] with the conversions as the budget of `prep` has them: of the title `ready` prepared (M6.1499),
/// or prepared now.
fn build_timeline_title_at(
    project: &Project,
    timeline: &disccraft_project::Timeline,
    (video_ts, vts, standard): (&Path, u8, Standard),
    (title_nav, extras): (&TitleNav, &[&ChapterPlaylistNav]),
    (prep, ready): (&mut PrepareCtx<'_>, Option<ReadyTitle>),
) -> Result<(vts::BuiltVts, Option<usize>), DvdError> {
    let ready = match ready {
        Some(ready) => ready,
        None => ReadyTitle::of(project, timeline, prep)?,
    };
    let (source_timeline, plan) = match &ready.extended {
        Some((extended, plan)) => (extended, Some(plan)),
        None => (timeline, None),
    };
    let prepared = &ready.prepared;
    let at = prep.layer_break.filter(|at| at.vts == vts);
    let loaded = source::load_title_breaking(
        project,
        source_timeline,
        project.settings.standard,
        (prepared, at.map(|at| at.time_90k)),
    )?;
    stop_between_titles()?;
    let layer_break_cell = loaded.layer_break_cell;
    let built =
        prep.build_title_set(loaded, (video_ts, vts, standard), title_nav, (extras, plan))?;
    Ok((built, layer_break_cell))
}

fn build_slideshow_titles(
    project: &Project,
    nav: &CompiledNav,
    video_ts: &Path,
    standard: Standard,
    prep: &mut PrepareCtx<'_>,
    acc: &mut BuildAccumulator,
) -> Result<(), DvdError> {
    for id in slideshow_ids(project) {
        let vts = next_vts(acc)?;
        let slideshow = project
            .slideshows
            .get(&id)
            .ok_or_else(|| DvdError::Invalid("slideshow does not exist".to_string()))?;

        let prepared = match prep.ready.slideshows.remove(&id) {
            Some(prepared) => prepared,
            None => prepare::prepare_slideshow(
                project,
                slideshow,
                prep.cache_dir,
                &prep.budget,
                prep.progress,
            )?,
        };
        let loaded =
            load_slideshow_title(project, slideshow, project.settings.standard, &prepared)?;
        let title_nav = slideshow_title_nav(nav, id)?;
        stop_between_titles()?;
        let built =
            prep.build_title_set(loaded, (video_ts, vts, standard), &title_nav, (&[], None))?;

        let _ = record_built(
            acc,
            slideshow.id,
            title_nav.title,
            vts,
            built.title_set_sectors,
            built.chapters,
            built.chapters_u16,
            built.vobs_sectors,
            built.duration_90k,
            built.vts_attr_block,
            built.total_bytes,
        )?;
    }

    Ok(())
}

fn next_vts(acc: &mut BuildAccumulator) -> Result<u8, DvdError> {
    let vts = vts_number(acc.index)?;
    acc.index = acc
        .index
        .checked_add(1)
        .ok_or_else(|| DvdError::Invalid("title index overflow".to_string()))?;
    Ok(vts)
}

/// Records a built title set and its first title; returns the title set's start sector.
#[allow(clippy::too_many_arguments)]
fn record_built(
    acc: &mut BuildAccumulator,
    timeline_id: u64,
    title: u8,
    vts: u8,
    title_set_sectors: u32,
    chapters: usize,
    chapters_u16: u16,
    vobs_sectors: u32,
    duration_90k: u32,
    vts_attr_block: Vec<u8>,
    built_total_bytes: u64,
) -> Result<u32, DvdError> {
    let start = acc.next_start;
    acc.next_start = acc
        .next_start
        .checked_add(title_set_sectors)
        .ok_or_else(|| DvdError::Invalid("disc sector count overflow".to_string()))?;

    acc.reports.push(TitleReport {
        timeline: timeline_id,
        title,
        vts,
        chapters,
        sectors: vobs_sectors,
        duration_90k,
        layer_break_cell: None,
    });

    acc.entries.push((
        title,
        TitleEntry {
            chapters: chapters_u16,
            vts,
            vts_ttn: 1,
            vts_start_sector: start,
            parental_mask: 0,
        },
    ));

    acc.attrs.push(vts_attr_block);

    acc.total_bytes = acc
        .total_bytes
        .checked_add(built_total_bytes)
        .ok_or_else(|| DvdError::Invalid("total byte count overflow".to_string()))?;

    Ok(start)
}

/// Find compiled navigation for one timeline.
fn nav_title<'a>(nav: &'a CompiledNav, timeline: &Timeline) -> Result<&'a TitleNav, DvdError> {
    nav.titles
        .iter()
        .find(|title| title.timeline == timeline.id)
        .ok_or_else(|| DvdError::Invalid("missing compiled title".to_string()))
}

fn slideshow_title_nav(nav: &CompiledNav, slideshow: u64) -> Result<TitleNav, DvdError> {
    let entry = nav
        .slideshows
        .iter()
        .find(|entry| entry.slideshow == slideshow)
        .ok_or_else(|| DvdError::Invalid("missing compiled slideshow".to_string()))?;

    Ok(TitleNav {
        timeline: TimelineId(slideshow),
        title: entry.title,
        pre: entry.pre.clone(),
        post: entry.post.clone(),
        menu_remote: entry.menu_remote.clone(),
        prohibited_ops: entry.prohibited_ops,
        chapter_ends: Vec::new(),
    })
}

pub(crate) fn slideshow_ids(project: &Project) -> Vec<u64> {
    let mut ids: Vec<u64> = project.slideshows.keys().copied().collect();
    ids.sort_unstable();
    ids
}

pub(crate) fn load_slideshow_title(
    project: &Project,
    slideshow: &Slideshow,
    standard: VideoStandard,
    prepared: &prepare::PreparedTitle,
) -> Result<source::LoadedTitle, DvdError> {
    let video_path = &prepared.video_path;
    let (video, video_data) =
        source::load_video(video_path, source::input_bytes(project, video_path))?;

    validate_video(&video, standard)?;
    let first_pts = first_pts(&video)?;
    let durations = prepare::effective_slide_durations(project, slideshow)?;
    let cell_starts = slideshow_cell_starts(&durations, project.most_chapters())?;

    let soundtrack = prepared
        .transcoded_audio
        .as_ref()
        .ok_or_else(|| DvdError::Invalid("slideshow audio missing".to_string()))?;
    let audio = vec![source::load_soundtrack(
        soundtrack,
        first_pts,
        source::audio_language(project),
        project,
    )?];

    // Encore's "Create Subtitle": the name of each slide that asks for it, shown while the slide is up.
    let mut subpictures = Vec::new();
    let mut subtitle_languages = Vec::new();
    // The show's own colour set, or the project's Timeline Default (M6.1320).
    let slide_colors = project.subtitle_colors_or_default(slideshow.subtitle_colors);
    if slideshow.slides.iter().any(|slide| slide.subtitle) {
        let height = if standard == VideoStandard::Ntsc {
            480
        } else {
            576
        };
        let mut units = Vec::new();
        let mut at = 0_i64;
        for (slide, duration) in slideshow.slides.iter().zip(&durations) {
            let start = Tick(at);
            at = at.saturating_add(duration.0);
            let name = project.slide_subtitle_text(slide);
            if disccraft_menu::subtitle::text_shows(&name) {
                let cue = disccraft_menu::subtitle::Cue {
                    start,
                    end: Tick(at),
                    text: name,
                    look: disccraft_project::CueLook::default(),
                    image: None,
                };
                units.extend(source::subtitle_unit_styled(
                    &cue,
                    first_pts,
                    height,
                    source::slide_cue_style(slide),
                    source::spu_look(&slide_colors, slide.subtitle_group),
                )?);
            }
        }
        subpictures.push(units);
        subtitle_languages.push(source::audio_language(project));
    }

    let program_cells = (0..cell_starts.len()).collect();
    Ok(source::LoadedTitle {
        video,
        video_data,
        audio,
        cell_starts,
        program_cells,
        layer_break_cell: None,
        first_pts,
        ntsc: standard == VideoStandard::Ntsc,
        wide: project.settings.widescreen,
        subpictures,
        subtitle_languages,
        palette: source::subtitle_palette(&slide_colors),
        // 手動で進める: そのスライドのセルを無限の静止にして、リモコンの次へ / 決定で進む（スライドショー全体か、
        // スライドごと）。
        cell_stills: slideshow
            .held_chapters(project.most_chapters())
            .into_iter()
            .map(|held| if held { 0xFF } else { 0 })
            .collect(),
    })
}

/// The cells' start times (27 MHz) from the slides' (built) durations: a cell, which is a chapter, for each slide.
/// M6.1048: at most `most` of them, the last one with all the slides that are left, as Encore has it. (A show had at
/// most 99 slides.)
fn slideshow_cell_starts(durations: &[Tick], most: usize) -> Result<Vec<i64>, DvdError> {
    if durations.is_empty() {
        return Err(DvdError::Invalid("slideshow has no slides".to_string()));
    }

    let mut starts = Vec::with_capacity(durations.len().min(most));
    let mut elapsed = 0i64;

    for (index, duration) in durations.iter().enumerate().take(most) {
        if duration.0 < 0 {
            return Err(DvdError::Invalid(
                "slide duration must not be negative".to_string(),
            ));
        }

        if index == 0 {
            starts.push(0);
        } else {
            let time = ticks_to_27m(Tick(elapsed));
            if time < 0 {
                return Err(DvdError::Invalid("slide start time overflow".to_string()));
            }
            if let Some(prev) = starts.last().copied()
                && prev >= time
            {
                return Err(DvdError::Invalid(
                    "slide start times must be strictly increasing".to_string(),
                ));
            }
            starts.push(time);
        }

        elapsed = elapsed
            .checked_add(duration.0)
            .ok_or_else(|| DvdError::Invalid("slide duration overflow".to_string()))?;
    }

    Ok(starts)
}

fn validate_video(video: &VideoStream, standard: VideoStandard) -> Result<(), DvdError> {
    let sequence = &video.sequence;
    let (want_width, want_height, want_rate) = match standard {
        VideoStandard::Ntsc => (720u16, 480u16, 4u8),
        VideoStandard::Pal => (720u16, 576u16, 3u8),
    };

    if sequence.width != want_width {
        return Err(DvdError::Unsupported(format!(
            "video width {} is not {want_width} for {standard:?}",
            sequence.width
        )));
    }
    if sequence.height != want_height {
        return Err(DvdError::Unsupported(format!(
            "video height {} is not {want_height} for {standard:?}",
            sequence.height
        )));
    }
    if sequence.frame_rate_code != want_rate {
        return Err(DvdError::Unsupported(format!(
            "video frame_rate_code {} is not {want_rate} for {standard:?}",
            sequence.frame_rate_code
        )));
    }
    if sequence.aspect_code != 2 && sequence.aspect_code != 3 {
        return Err(DvdError::Unsupported(
            "DVD video must be 4:3 (aspect_code 2) or 16:9 (aspect_code 3)".to_string(),
        ));
    }

    let bit_rate = u64::from(sequence.bit_rate_400)
        .checked_mul(400)
        .ok_or_else(|| DvdError::Invalid("video bit rate overflow".to_string()))?;
    if bit_rate > 9_800_000 {
        return Err(DvdError::Unsupported(format!(
            "video bit rate {bit_rate} exceeds DVD maximum 9800000"
        )));
    }

    Ok(())
}

fn first_pts(video: &VideoStream) -> Result<i64, DvdError> {
    video
        .pictures
        .iter()
        .map(|picture| picture.pts)
        .min()
        .ok_or_else(|| DvdError::Invalid("video has no pictures".to_string()))
}

/// Convert a zero-based timeline index to a one-based VTS number.
fn vts_number(index: usize) -> Result<u8, DvdError> {
    let value = index
        .checked_add(1)
        .ok_or_else(|| DvdError::Invalid("timeline index overflow".to_string()))?;

    u8::try_from(value)
        .map_err(|_| DvdError::Invalid("too many timelines for one byte VTS ids".to_string()))
}

/// Convert the project video standard to the IFO standard.
fn ifo_standard(standard: VideoStandard) -> Standard {
    match standard {
        VideoStandard::Ntsc => Standard::Ntsc,
        VideoStandard::Pal => Standard::Pal,
    }
}

#[cfg(test)]
mod tests {
    use super::{region_mask, slideshow_cell_starts, ticks_to_27m};
    use disccraft_project::{Project, Tick};
    use std::error::Error;
    use std::path::Path;

    const TICKS_PER_SECOND: i64 = 254_016_000_000;

    #[test]
    fn ticks_to_27m_one_second() {
        assert_eq!(ticks_to_27m(Tick(254_016_000_000)), 27_000_000);
    }

    #[test]
    fn region_masks() {
        assert_eq!(region_mask(&[]), 0x00);
        assert_eq!(region_mask(&[2]), 0xFD);
    }

    #[test]
    fn slideshow_cell_starts_cumulative() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let asset = project.add_asset(Path::new("slide.png"))?;
        let id = project.add_slideshow(None)?;

        project.add_slide(id, asset, Tick(2 * TICKS_PER_SECOND))?;
        project.add_slide(id, asset, Tick(3 * TICKS_PER_SECOND))?;
        project.add_slide(id, asset, Tick(4 * TICKS_PER_SECOND))?;

        let starts = {
            let slideshow = project.slideshow(id).ok_or("missing slideshow")?;
            let durations: Vec<Tick> = slideshow
                .slides
                .iter()
                .map(|slide| slide.duration)
                .collect();
            slideshow_cell_starts(&durations, 99)?
        };

        assert_eq!(
            starts,
            vec![
                0,
                ticks_to_27m(Tick(2 * TICKS_PER_SECOND)),
                ticks_to_27m(Tick(5 * TICKS_PER_SECOND)),
            ]
        );

        Ok(())
    }
}
