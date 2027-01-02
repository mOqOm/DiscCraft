use crate::accessible::{Accessible as _, Item, listens, painted};
use crate::app::DiscCraftApp;
use crate::craft_timeline;
use crate::i18n::{tl, tlf};
use crate::menubar::ViewRequest;
use crate::widgets::CraftMenuRows as _;
use crate::widgets::CraftTips as _;
use crate::widgets::CraftWidgets as _;
use craft_theme::ColorToken;
use disccraft_project::{FrameRate, TimelineId, VideoStandard, format_frames};
use egui::{Color32, Id, Rect, Response, Stroke, Ui};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// The rounding of a drop target's outline over the timeline.
const DROP_RADIUS: f32 = 4.0;
/// The room above and below the timeline's toolbar.
const TOOLBAR_MARGIN: egui::Margin = egui::Margin::symmetric(0, 3);
/// The size of the timecodes in the header and the ruler.
const TIME_TEXT: f32 = 12.0;
/// The size of a track's and a clip's words.
const LABEL_TEXT: f32 = 11.0;
/// The size of a chapter's name on the ruler.
const CHAPTER_TEXT: f32 = 10.0;
/// The size of a chapter flag's number.
const FLAG_TEXT: f32 = 9.0;
/// The height of a chapter flag's face.
const FLAG_HEIGHT: f32 = 10.0;
/// The size of a track's language list in its header.
const LANGUAGE_LIST: egui::Vec2 = egui::vec2(60.0, 20.0);
/// The width of an audio clip's wave line.
const WAVE_LINE: f32 = 1.2;
/// The rounding of a clip's and a flag's corners.
const CLIP_RADIUS: f32 = 2.0;
/// The rounding of a subtitle cue's block.
const CUE_RADIUS: f32 = 3.0;
/// The size of the icon inside a track's mark box.
const MARK_ICON: egui::Vec2 = egui::vec2(14.0, 14.0);
/// The size of a header's ◂ ▸ (the previous and next clip).
const STEP_ARROW_SIZE: egui::Vec2 = egui::vec2(11.0, 16.0);
/// The size of a poster frame's mark on the ruler.
const POSTER_MARK: egui::Vec2 = egui::vec2(8.0, 6.0);

/// Pixels per second at zoom 1.0.
const BASE_SCALE: f32 = 8.0;
/// Ticks per second used by the project timeline.
const TICKS_PER_SECOND: i64 = 254_016_000_000;
/// Height of the timeline canvas in points.
const CANVAS_HEIGHT: f32 = 150.0;
/// Marker hit tolerance in points.
const HIT_TOLERANCE: f32 = 6.0;

/// Converts a time in seconds to an x coordinate on the timeline canvas.
pub(crate) fn time_to_x(seconds: f64, origin_x: f32, scale: f32) -> f32 {
    let seconds = if seconds.is_finite() && seconds > 0.0 {
        seconds
    } else {
        0.0
    };
    let px = f64::from(origin_x) + seconds * f64::from(BASE_SCALE) * f64::from(scale);

    if !px.is_finite() {
        return origin_x;
    }
    if px > f64::from(f32::MAX) {
        return f32::MAX;
    }
    if px < f64::from(f32::MIN) {
        return f32::MIN;
    }
    px as f32
}

/// Converts an x coordinate on the timeline canvas to a non-negative time in seconds.
pub(crate) fn x_to_time(x: f32, origin_x: f32, scale: f32) -> f64 {
    let px_per_second = f64::from(BASE_SCALE) * f64::from(scale);
    if !px_per_second.is_finite() || px_per_second <= 0.0 {
        return 0.0;
    }

    let seconds = (f64::from(x) - f64::from(origin_x)) / px_per_second;
    if seconds.is_finite() && seconds > 0.0 {
        seconds
    } else {
        0.0
    }
}

/// Returns the frame rate as frames per second, or zero when invalid.
fn frames_per_second(fps_num: u32, fps_den: u32) -> f64 {
    if fps_num == 0 || fps_den == 0 {
        return 0.0;
    }

    let fps = f64::from(fps_num) / f64::from(fps_den);
    if fps.is_finite() && fps > 0.0 {
        fps
    } else {
        0.0
    }
}

/// Returns the index of the frame shown at `seconds` (0 for a bad time or rate).
fn frame_index(seconds: f64, fps: f64) -> i64 {
    if fps <= 0.0 || !seconds.is_finite() || seconds <= 0.0 {
        return 0;
    }

    // The nearest frame, like the monitor (a 6.0 s clip at 29.97 lasts 180 frames, "00;00;06;00"). `as` saturates.
    (seconds * fps).round() as i64
}

/// The project's frame rate as a FilmCraft rate.
fn rate_of(fps_num: u32, fps_den: u32) -> FrameRate {
    FrameRate::new(i64::from(fps_num), i64::from(fps_den)).sane()
}

/// Formats seconds as a timecode like Encore: 29.97 as drop-frame "HH;MM;SS;FF", the other rates as "HH:MM:SS:FF"
/// (M6.1415: 59.94 too).
pub(crate) fn timecode(seconds: f64, fps_num: u32, fps_den: u32) -> String {
    let fps = frames_per_second(fps_num, fps_den);
    format_frames(frame_index(seconds, fps), rate_of(fps_num, fps_den))
}

/// Returns the index of the first marker within tolerance of x.
pub(crate) fn hit_marker(markers_x: &[f32], x: f32, tolerance: f32) -> Option<usize> {
    let tolerance = if tolerance.is_finite() && tolerance > 0.0 {
        tolerance
    } else {
        0.0
    };

    markers_x
        .iter()
        .enumerate()
        .find(|(_, marker_x)| (*marker_x - x).abs() <= tolerance)
        .map(|(index, _)| index)
}

/// M6.1439: what the status bar says of `text` typed as a time that is not one (it said the parser's English, "invalid
/// timecode: …"), with how one is written ([`disccraft_project::parse_time_at`]).
pub(crate) fn not_a_time(text: &str) -> String {
    tlf!(
        "“{text}” is not a time: type the hours, minutes, seconds and frames (00:00:04:14), or their digits alone (414)",
        text = text.trim()
    )
}

/// Converts project ticks to seconds.
pub(crate) fn ticks_to_seconds(ticks: i64) -> f64 {
    ticks as f64 / TICKS_PER_SECOND as f64
}

/// Converts seconds to project ticks with rounding.
pub(crate) fn seconds_to_ticks(seconds: f64) -> i64 {
    if !seconds.is_finite() {
        return 0;
    }

    // `as` from f64 saturates at the i64 range.
    (seconds * TICKS_PER_SECOND as f64).round() as i64
}

/// Returns the project frame rate as numerator and denominator.
pub(crate) fn frame_rate(standard: VideoStandard) -> (u32, u32) {
    match standard {
        VideoStandard::Ntsc => (30000, 1001),
        VideoStandard::Pal => (25, 1),
    }
}

/// M6.1406: the frames the window shows and takes the times of timeline `id` in, as the commands do
/// (`disccraft_build::timecode_rate_of`; M6.1412: as the window keeps it, [`crate::title_formats`]): M6.1415, as Encore's
/// timeline counts them, its first video clip's rate (23.976 for film on an NTSC DVD, an HD title's own on a Blu-ray),
/// else the disc's (the TV standard's, [`frame_rate`], for a rate that cannot be one). The times stay on the TV
/// standard's frames.
pub(crate) fn timecode_rate(project: &disccraft_project::Project, id: TimelineId) -> (u32, u32) {
    let rate = crate::title_formats::timecode_rate_of(project, id);
    let parts = (u32::try_from(rate.num), u32::try_from(rate.den));
    match parts {
        (Ok(num), Ok(den)) if num > 0 && den > 0 => (num, den),
        _ => frame_rate(project.settings.standard),
    }
}

/// M6.1406: dashes in the shape of a timecode at `(num, den)` frames a second (`--;--;--;--` where frames are dropped,
/// `--:--:--:--` else), for a time there is none of (Encore).
pub(crate) fn no_timecode(num: u32, den: u32) -> String {
    timecode(0.0, num, den)
        .chars()
        .map(|found| if found.is_ascii_digit() { '-' } else { found })
        .collect()
}

/// Builds an egui temp-memory key for timeline state.
fn timeline_key(name: &str, id: u64) -> Id {
    crate::view_memory::key(name).with(id)
}

/// How soon the viewer looks again for the length of a file still being opened.
const MEDIA_LOOK: std::time::Duration = std::time::Duration::from_millis(250);

/// Returns a fallback duration when a probe is unavailable.
fn fallback_duration(chapters: &[ChapterSnapshot]) -> f64 {
    let last = chapters
        .iter()
        .map(|chapter| chapter.time)
        .fold(0.0_f64, f64::max);

    if !last.is_finite() {
        return 60.0;
    }
    (last + 30.0).max(60.0)
}

/// Returns the time to draw for a marker, using drag state when active.
fn marker_time(drag: Option<MarkerDrag>, index: usize, chapter_time: f64) -> f64 {
    match drag {
        Some(drag) if drag.marker == index => drag.time,
        _ => chapter_time,
    }
}

/// M6.1428: a video clip's last frame being made on a thread of its own ([`DiscCraftApp::clip_last_frame`]).
pub(crate) struct LastFrameMaking {
    /// What it is of ([`LastFrameKey`]).
    key: LastFrameKey,
    /// Its texture's name.
    name: String,
    /// The picture, as it comes (`None`: none there).
    coming: std::sync::mpsc::Receiver<Option<disccraft_engine::FramePicture>>,
}

/// M6.1787: what a clip's last frame is kept by: its video asset and the place in its file, in microseconds.
pub(crate) type LastFrameKey = (u64, i64);

/// M6.1787: how many last frames are kept at most ([`DiscCraftApp::keep_last_frame`]): each trim of a last clip is
/// another picture, of 128 x 72.
pub(crate) const LAST_FRAMES_KEPT: usize = 64;

/// M6.1787: the picture at the end of the last of `clips` (in the order of the track, the one it is drawn on): its video
/// asset and the place in its file, half a frame of its title (at `rate`, numerator and denominator) before the end of its
/// trim, inside the title's last frame. `None` without a clip or while its length is not known.
pub(crate) fn last_picture(
    clips: &[crate::playback::ClipSpan],
    rate: (u32, u32),
) -> Option<(disccraft_project::AssetId, f64)> {
    let clip = clips.last()?;
    if !(clip.duration > 0.0 && clip.duration.is_finite() && clip.source.is_finite()) {
        return None;
    }
    let half = 0.5 * f64::from(rate.1.max(1)) / f64::from(rate.0.max(1));
    Some((
        clip.asset,
        clip.source.max(0.0) + (clip.duration - half).max(0.0),
    ))
}

/// Cached result of probing a timeline's video asset.
#[derive(Clone)]
pub(crate) struct DurationProbe {
    /// The video clips that were probed (the first clip and the ones after it).
    videos: Vec<u64>,
    /// Whether the probe has already been attempted.
    done: bool,
    /// Probed duration in seconds, or zero when unknown.
    seconds: f64,
    /// Where each clip after the first starts, in seconds.
    joins: Vec<f64>,
    /// Where every clip plays, as (start, end) in seconds (empty: one clip over the whole duration).
    spans: Vec<(f64, f64)>,
    /// Where each of those clips starts in its file, in seconds (its trimmed in point).
    sources: Vec<f64>,
}

impl DurationProbe {
    /// Whether a file of `asset` was measured.
    pub(crate) fn measured(&self, asset: u64) -> bool {
        self.videos.contains(&asset)
    }

    /// The length measured, in seconds (0: unknown).
    #[cfg(test)]
    pub(crate) fn seconds(&self) -> f64 {
        self.seconds
    }

    /// M6.1788: the length, once it was measured.
    #[cfg(test)]
    pub(crate) fn found_seconds(&self) -> Option<f64> {
        self.done.then_some(self.seconds)
    }
}

/// A chapter marker dragged out of the Timeline panel (M6.579; Encore): dropped on a menu's button in the menu
/// viewer, it links the button to the chapter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ChapterLink {
    /// The marker's timeline.
    pub(crate) timeline: TimelineId,
    /// The chapter's index (0 for the first).
    pub(crate) chapter: u32,
}

/// Drag state for a chapter marker.
#[derive(Clone, Copy)]
struct MarkerDrag {
    /// Index of the dragged marker.
    marker: usize,
    /// Current dragged time in seconds.
    time: f64,
}

/// Owned chapter data used by the timeline view.
struct ChapterSnapshot {
    /// Chapter time in seconds.
    time: f64,
    /// Chapter name.
    name: String,
    /// Poster frame in seconds, when one is set.
    poster: Option<f64>,
}

/// One audio or subtitle track row under the video.
struct TrackRow {
    /// Track header, e.g. "Audio 1:".
    label: String,
    /// Index among the tracks of its kind.
    index: usize,
    /// ISO 639-1 language ("" when not set).
    language: String,
    /// Clip name drawn in the bar.
    clip: String,
    /// Subtitle track (drawn in a different colour).
    subtitle: bool,
    /// The cues of a subtitle track, drawn as blocks at their times.
    cues: Option<std::sync::Arc<Vec<crate::subtitles::SubtitleCue>>>,
    /// M6.1354: the subtitles less than five frames apart on a title that needs the gaps
    /// (`disccraft_build::subtitle_gap_rate`), each the earlier and the later of a gap by their places in `cues`: Encore's
    /// red marks at the clips' edges and the warning in the track's header.
    close: Vec<(usize, usize)>,
    /// The track's asset (its waveform is looked up by it).
    asset: disccraft_project::AssetId,
    /// An audio track's waveform peaks, once worked out.
    peaks: Option<crate::waveforms::Peaks>,
    /// Where an audio track's clip starts on the timeline, seconds.
    start: f64,
    /// How long an audio track's clip is, seconds (`None` until its file has been read: drawn to the end). M6.1619: with
    /// the black it keeps after its sound.
    length: Option<f64>,
    /// M6.1619: the black an audio track's clip keeps after its sound, seconds (the end of `length`): hatched.
    kept: f64,
    /// How much of its file's head an audio track's clip leaves out, seconds (its in point trimmed).
    trim_start: f64,
    /// The clips of an audio track after its first (M6.269); the fields above are the first clip's.
    more: Vec<MoreClip>,
}

impl TrackRow {
    /// M6.1357: whether the row is an audio track with no clips (Encore keeps a track whose every clip was taken off).
    fn is_empty_sound(&self) -> bool {
        !self.subtitle && self.asset == disccraft_project::NO_SOUND && self.more.is_empty()
    }
}

/// A clip of an audio track after its first.
struct MoreClip {
    /// Its number on the track (1 the second clip).
    number: usize,
    /// The name drawn in it.
    name: String,
    /// Its sound file.
    asset: disccraft_project::AssetId,
    /// Where it starts on the timeline, seconds.
    start: f64,
    /// How long it is, seconds (`None` until its file has been read). M6.1619: with the black it keeps after its sound.
    length: Option<f64>,
    /// M6.1619: the black it keeps after its sound, seconds (the end of `length`).
    kept: f64,
    /// How much of its file's head it leaves out, seconds.
    trim_start: f64,
    /// Its file's waveform peaks, once worked out.
    peaks: Option<crate::waveforms::Peaks>,
}

/// One clip of an audio track as it lies on the track: its number, where it starts and ends (seconds), how much
/// of its file's head it leaves out, its name and its file.
struct ClipBox<'a> {
    number: usize,
    start: f64,
    end: f64,
    /// M6.1619: the black it keeps after its sound, seconds (before `end`): hatched, as Encore CS6 draws it.
    kept: f64,
    trim_start: f64,
    name: &'a str,
    /// Its file's waveform peaks, when worked out.
    peaks: Option<&'a crate::waveforms::Peaks>,
}

/// The clips of an audio track's row, the first clip first (a clip whose length is not known runs to the end of
/// the timeline). None on an empty track (M6.1357).
fn clip_boxes(track: &TrackRow, duration: f64) -> Vec<ClipBox<'_>> {
    let span = |start: f64, length: Option<f64>| {
        let end = length.map_or(duration.max(start), |length| start + length);
        (start, end.max(start))
    };
    let (start, end) = span(track.start, track.length);
    std::iter::once(ClipBox {
        number: 0,
        start,
        end,
        kept: track.kept.min(end - start),
        trim_start: track.trim_start,
        name: &track.clip,
        peaks: track.peaks.as_ref(),
    })
    .filter(|_| !track.is_empty_sound())
    .chain(track.more.iter().map(|clip| {
        let (start, end) = span(clip.start, clip.length);
        ClipBox {
            number: clip.number,
            start,
            end,
            kept: clip.kept.min(end - start),
            trim_start: clip.trim_start,
            name: &clip.name,
            peaks: clip.peaks.as_ref(),
        }
    }))
    .collect()
}

/// Owned snapshot of timeline data used for drawing and interaction.
struct TimelineSnapshot {
    /// Timeline id as u64.
    id: u64,
    /// Video asset id.
    video: u64,
    /// Video asset display name.
    asset_name: String,
    /// The video clips after the first (Encore: more videos butted on to the end): asset id and name.
    more_video: Vec<(u64, String)>,
    /// Where each of those clips starts, in seconds (filled in with the duration).
    joins: Vec<f64>,
    /// Where every clip plays, as (start, end) in seconds (filled in with the duration).
    spans: Vec<(f64, f64)>,
    /// Where each clip starts in its file, in seconds (filled in with the duration; empty for one whole clip).
    sources: Vec<f64>,
    /// The empty stretches in front of the clips, in frames (so a moved clip is measured again).
    gaps: Vec<u64>,
    /// The clips' trims as numbers (start, end + 1 or 0), so a changed trim is measured again.
    trims: Vec<u64>,
    /// M6.1605: the black the timeline keeps after its last clip, in frames of the disc's standard.
    end_gap: u32,
    /// Chapter snapshots.
    chapters: Vec<ChapterSnapshot>,
    /// Audio and subtitle tracks, in that order.
    tracks: Vec<TrackRow>,
    /// Numerator of the project frame rate.
    fps_num: u32,
    /// Denominator of the project frame rate.
    fps_den: u32,
    /// M6.1406: the frames its times are shown, typed and stepped in ([`timecode_rate`]: an HD title's own), numerator.
    tc_num: u32,
    /// Its denominator.
    tc_den: u32,
}

/// Mutable interaction state stored in egui temp memory.
#[derive(Clone, Copy)]
struct TimelineInteraction {
    /// Playhead time in seconds.
    playhead: f64,
    /// Selected chapter index, if any.
    selected: Option<usize>,
    /// Active marker drag, if any.
    drag: Option<MarkerDrag>,
}

/// Data needed to draw one timeline frame.
struct TimelineFrame<'a> {
    /// Timeline snapshot.
    snapshot: &'a TimelineSnapshot,
    /// The visible canvas (ruler and rows).
    canvas: Rect,
    /// Where time 0 is (left of the canvas when the view is scrolled).
    origin_x: f32,
    /// Timeline duration in seconds.
    duration: f64,
    /// Zoom factor: points a second over [`BASE_SCALE`].
    zoom: f32,
    /// Playhead time in seconds.
    playhead: f64,
    /// Selected chapter index.
    selected: Option<usize>,
    /// Active marker drag.
    drag: Option<MarkerDrag>,
    /// The video clip's last frame (drawn at the end of the video bar).
    last: Option<egui::TextureHandle>,
    /// The pictures along each video clip (Encore): per clip, where each starts in the timeline (the clip's head and
    /// its chapter points) and its picture when it is ready.
    pictures: Vec<Vec<(f64, Option<egui::TextureHandle>)>>,
    /// Whether chapter names are drawn next to the chapter points (View ▸ Show Chapter Names).
    show_names: bool,
    /// A video clip being dragged along the track: the clip and how far, in seconds.
    clip_move: Option<(usize, f64)>,
    /// An audio track's clip being dragged along its track: the track and how far, in seconds.
    audio_move: Option<(usize, usize, f64)>,
    /// A subtitle clip being dragged (moved or trimmed): its subtitle track, its number, and where it would be
    /// (start, end in seconds).
    cue_move: Option<(usize, usize, f64, f64)>,
    /// The clips chosen in this timeline (outlined; Edit ▸ Clear and Ripple Delete act on them).
    picks: BTreeSet<ClipPick>,
    /// M6.1357: the chapter points chosen with them (drawn as the one chosen alone is).
    chapter_picks: Vec<usize>,
    /// M6.1221: the subtitle clip chosen in this timeline (outlined; Edit ▸ Clear acts on it): its subtitle track and
    /// its place among the clips the track shows.
    chosen_cue: Option<(usize, usize)>,
    /// M6.1352: the chosen clips being dragged together: the edge held (`None` their bodies: moved) and how far, in
    /// seconds.
    group_move: Option<(Option<bool>, f64)>,
    /// M6.1352: the box being dragged to choose clips.
    marquee: Option<Rect>,
}

/// A clip chosen in the timeline viewer by clicking it (Encore: a selected clip, which Edit ▸ Clear and Ripple
/// Delete act on).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum ClipPick {
    /// A video clip (0 the first).
    Video(usize),
    /// A clip of an audio track: the track and the clip's number on it (0 the first).
    Audio(usize, usize),
    /// M6.1352: a subtitle clip, among others chosen with it: its subtitle track and its place among the clips the track
    /// shows (as `cue_focus` holds one alone).
    Cue(usize, usize),
}

/// M6.1352: a track of a timeline: its video track, or an audio or subtitle track by its place among those of its kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TrackOf {
    /// The video track.
    Video,
    /// An audio track.
    Audio(usize),
    /// A subtitle track.
    Subtitle(usize),
}

impl TrackOf {
    /// The track of an audio or subtitle track's row.
    fn of_row(row: &TrackRow) -> Self {
        if row.subtitle {
            TrackOf::Subtitle(row.index)
        } else {
            TrackOf::Audio(row.index)
        }
    }
}

/// M6.1352: the clips chosen together in a Timeline Viewer (Encore: several selected clips, of any of its tracks), in
/// the order they were chosen. The last is the one `clip_selection` (a video or audio clip) or `cue_focus` (a subtitle
/// clip) holds; while that one is still held, the others are chosen with it. Whatever chooses another clip alone, or
/// none, through those two lets go of the others too.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ClipPicks {
    /// Their timeline.
    pub(crate) timeline: TimelineId,
    /// Every clip chosen, the last the one held alone.
    pub(crate) picks: Vec<ClipPick>,
}

/// Where a subtitle clip is held to be dragged in the timeline: its body (moved along the track) or its in or out
/// edge (trimmed).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CueGrip {
    /// Moved along the track.
    Body,
    /// Its in point.
    In,
    /// Its out point.
    Out,
}

impl CueGrip {
    fn code(self) -> u8 {
        match self {
            CueGrip::Body => 0,
            CueGrip::In => 1,
            CueGrip::Out => 2,
        }
    }

    fn of(code: u8) -> Self {
        match code {
            1 => CueGrip::In,
            2 => CueGrip::Out,
            _ => CueGrip::Body,
        }
    }
}

/// Where subtitle clip `index` of `cues` (each `(start, end)` in seconds, in order) goes when held by `grip` and
/// dragged `shift` seconds: by whole `frame`s, kept off its neighbours and at least `shortest` seconds long. With
/// snapping on (`snap`: its reach in seconds), a moved clip snaps as Encore's Snap Subtitle Clips does (M6.1268): its
/// start to the end of the clip before it, its end to the start of the clip after it, whichever is nearer; a trimmed
/// edge does not snap. `None` for no such clip.
pub(crate) fn dragged_cue(
    cues: &[(f64, f64)],
    index: usize,
    grip: CueGrip,
    shift: f64,
    (frame, shortest): (f64, f64),
    snap: Option<f64>,
) -> Option<(f64, f64)> {
    let (start, end) = *cues.get(index)?;
    let previous_end = index
        .checked_sub(1)
        .and_then(|previous| cues.get(previous))
        .map(|previous| previous.1);
    let next_start = cues.get(index.saturating_add(1)).map(|next| next.0);
    let before = previous_end.map_or(0.0, |end| end.max(0.0));
    let after = next_start.unwrap_or(f64::INFINITY);
    let steps = if frame > 0.0 && frame.is_finite() {
        (shift / frame).round() * frame
    } else {
        shift
    };
    let length = end - start;
    match grip {
        CueGrip::Body => {
            let moved = start + steps;
            // How far to go to the nearer neighbour within reach.
            let pull = snap
                .and_then(|reach| {
                    [
                        previous_end.map(|edge| edge - moved),
                        next_start.map(|edge| edge - (moved + length)),
                    ]
                    .into_iter()
                    .flatten()
                    .filter(|by| by.abs() <= reach)
                    .min_by(|a, b| a.abs().total_cmp(&b.abs()))
                })
                .unwrap_or(0.0);
            let moved = moved + pull;
            let latest = (after - length).max(before);
            Some((
                moved.max(before).min(latest),
                moved.max(before).min(latest) + length,
            ))
        }
        CueGrip::In => {
            let moved = start + steps;
            // A clip already shorter than the shortest is not shortened further.
            let latest = (end - shortest).max(start).max(before);
            Some((moved.max(before).min(latest), end))
        }
        CueGrip::Out => {
            let moved = end + steps;
            let earliest = (start + shortest).min(end);
            Some((start, moved.max(earliest).min(after.max(earliest))))
        }
    }
}

/// Timeline view methods for the desktop application.
impl DiscCraftApp {
    /// Draws the timeline viewer for one title timeline: a header column (the big current time, the toolbar, the track
    /// names and languages) beside the ruler and the tracks, and under them the timeline switcher and the Craft
    /// apps' zoom scroll bar (ROADMAP M9.8).
    /// A Project panel row dragged over the timeline viewer: outlines the viewer, and on release adds the item as a
    /// track ([`DiscCraftApp::drop_on_timeline`]).
    fn accept_timeline_drop(&mut self, ui: &Ui, id: TimelineId, area: Rect) {
        let Some(payload) = egui::DragAndDrop::payload::<crate::project_panel::DragRow>(ui.ctx())
        else {
            return;
        };
        // (M6.1487: not where a floating panel lies over the viewer: the row is dropped on that panel.)
        if !ui.input(|i| i.pointer.interact_pos()).is_some_and(|at| {
            area.contains(at) && crate::widgets::uncovered(ui.ctx(), ui.layer_id(), at)
        }) {
            return;
        }
        let _ = ui.painter().rect_stroke(
            area.shrink(2.0),
            DROP_RADIUS,
            egui::Stroke::new(crate::theme::THICK_LINE, crate::theme::DROP_ACCENT.get()),
            egui::StrokeKind::Inside,
        );
        if !ui.input(|i| i.pointer.any_released()) {
            return;
        }
        let _ = egui::DragAndDrop::take_payload::<crate::project_panel::DragRow>(ui.ctx());
        // A sound file dropped on an audio track's row becomes another clip of that track, butted on to the end of
        // its last clip wherever on the row it is dropped (M6.579: Encore, checked on the tester's project; the
        // time under the pointer left the clip a frame off the picture's join); anywhere else the item is added as
        // a track, as before.
        let target = ui.data_mut(|data| data.remove_temp::<(usize, f64)>(drop_target_key(id.0)));
        let sound = self
            .session
            .project
            .assets
            .get(&disccraft_project::AssetId(payload.0))
            .is_some_and(|asset| asset.kind == disccraft_project::AssetKind::Audio);
        if let (Some((track, _)), true) = (target, sound) {
            if self
                .run_command(
                    "timeline.addAudioClip",
                    json!({
                        "timeline": id.0,
                        "track": track,
                        "asset": payload.0,
                    }),
                )
                .is_some()
            {
                self.status = tl!("Added an audio clip").to_string();
            }
            return;
        }
        self.drop_on_timeline(id, payload.0);
    }

    pub(crate) fn timeline_view(&mut self, ui: &mut Ui, id: TimelineId) {
        let area = ui.max_rect();
        // 字幕トラックの字幕を読んでおく（スナップショットに入れて、トラックの上に並べる）。
        self.load_timeline_cues(id);
        let Some(mut snapshot) = self.timeline_snapshot(id) else {
            ui.label(tl!("No timeline selected"));
            return;
        };
        // The audio clips' waveforms (worked out once per asset, on a thread of their own): every clip's file,
        // the second and later clips' too.
        for track in snapshot.tracks.iter_mut().filter(|track| !track.subtitle) {
            let file = |app: &Self, asset: disccraft_project::AssetId| {
                app.session
                    .project
                    .assets
                    .get(&asset)
                    .map(|found| found.media_file().into_owned())
            };
            if let Some(path) = file(self, track.asset) {
                track.peaks = self.waveforms.get(track.asset.0, path, ui.ctx());
            }
            for clip in &mut track.more {
                if let Some(path) = file(self, clip.asset) {
                    clip.peaks = self.waveforms.get(clip.asset.0, path, ui.ctx());
                }
            }
        }

        let length = self.timeline_duration(&mut snapshot);
        let duration = length.unwrap_or_else(|| fallback_duration(&snapshot.chapters));
        let view_key = timeline_key("timeline_view", id.0);
        let mut view = ui
            .data(|data| data.get_temp::<craft_timeline::View>(view_key))
            .unwrap_or_default();
        let mut interaction = TimelineInteraction {
            playhead: timeline_playhead(ui, id),
            selected: selected_chapter(ui.ctx(), id),
            drag: timeline_drag(ui, id),
        };
        let played_at = interaction.playhead;
        // M6.1598: opened from the Project panel, Properties shows the chapter point chosen here, as Encore's (the sheet
        // of what the panel in use has chosen: docs/encore-behavior.md 9.141).
        if let Some(opened) = self.chapter_sheet_soon.take()
            && opened == id
            && let Some(index) =
                (interaction.selected).filter(|index| *index < snapshot.chapters.len())
        {
            self.chapter_focus = Some((id, index));
        }
        self.timeline_requests(id, &mut interaction, &mut view, duration);

        let _ = egui::Panel::bottom(Id::unique("timeline_bar").with(id.0))
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.inner_margin(TOOLBAR_MARGIN))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    // （タイムラインの切り替えは、Encore と同じくタブの ▼。）
                    let start = ui.cursor().min.x;
                    // The zoom scroll bar spans the tracks, under them.
                    let top = ui.cursor().min.y;
                    let left = start + HEADER_WIDTH;
                    let right = (ui.max_rect().max.x - 4.0).max(left + 60.0);
                    let bar = Rect::from_min_max(
                        egui::pos2(left, top + 5.0),
                        egui::pos2(right, top + 15.0),
                    );
                    let _ = ui.allocate_rect(bar, egui::Sense::hover());
                    craft_timeline::zoom_scrollbar(
                        ui,
                        bar,
                        &mut view,
                        duration,
                        Id::unique("timeline_zoombar").with(id.0),
                    );
                });
            });

        // M6.1323: the rows of the chosen audio and subtitle tracks, for Timeline ▸ Bring Tracks Into View.
        let chosen = (self.chosen_track(id, false), self.chosen_track(id, true));
        let chosen_rows: Vec<(f32, f32)> = snapshot
            .tracks
            .iter()
            .zip(track_rows_geometry(&snapshot.tracks))
            .filter(|(track, _)| {
                Some(track.index) == if track.subtitle { chosen.1 } else { chosen.0 }
            })
            .map(|(_, row)| row)
            .collect();
        let _ = egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                // Timeline ▸ Bring Tracks Into View asked for the chosen tracks to be in sight.
                let bring = ui
                    .data_mut(|data| data.remove_temp::<bool>(track_view_key(id.0)))
                    .unwrap_or(false);
                let mut rows = egui::ScrollArea::vertical()
                    .id_salt(timeline_key("timeline_rows", id.0))
                    .auto_shrink([false, false]);
                if bring {
                    let seen = ui.data(|data| data.get_temp::<(f32, f32)>(rows_seen_key(id.0)));
                    rows = rows.vertical_scroll_offset(into_view(seen, &chosen_rows));
                }
                let shown = rows.show(ui, |ui| {
                    let height = canvas_height(&snapshot.tracks);
                    let _ = ui.horizontal_top(|ui| {
                        crate::theme::item_gap_x(ui, 0.0);
                        self.track_headers(ui, &snapshot, id, height, &mut interaction, duration);
                        self.timeline_scroll(
                            ui,
                            &snapshot,
                            id,
                            duration,
                            &mut view,
                            &mut interaction,
                        );
                    });
                    rows_wheel(ui);
                });
                ui.data_mut(|data| {
                    data.insert_temp(
                        rows_seen_key(id.0),
                        (shown.state.clamped_offset().y, shown.inner_rect.height()),
                    );
                });
            });
        if length.is_none() {
            // Fitted to the window once the length is known.
            view.fit_pending = true;
            ui.ctx().request_repaint_after(MEDIA_LOOK);
        }
        ui.data_mut(|data| data.insert_temp(view_key, view));
        // M6.1740: the playhead moved here while it plays (a click or a drag on the ruler, a clip moved, a step to a clip's
        // edge, Ctrl+wheel, a time typed, a double click on a subtitle clip, Preview from Here) plays on from where it was
        // put, however near that is to where it played (`note_playhead_put`).
        if (interaction.playhead - played_at).abs() > 0.0 {
            self.note_playhead_put(crate::monitor_show::OnMonitor::Timeline(id));
        }
        timeline_store_state(ui, id, &interaction);
        self.viewer_chapter = interaction.selected.map(|index| (id, index));
        // M6.1323: Encore greys Set Poster Frame and Save Frame as File… with the playhead in a gap (M6.1335: and on a
        // timeline with no video, which plays black; M6.1344: and after the video, while the sound goes on).
        // M6.1743: and at the end and past it, where → takes the playhead (docs/encore-behavior.md 9.161).
        // M6.1752: from half a frame of its title before it (half of the standard's was a whole frame of a 720p title
        // of 59.94 or 50).
        let half = 0.5 / frames_per_second(snapshot.tc_num, snapshot.tc_den).max(1.0);
        let gap = snapshot.video == disccraft_project::NO_VIDEO.0
            || in_a_gap(&snapshot.spans, interaction.playhead)
            || after_the_video(&snapshot.spans, duration, interaction.playhead)
            || length.is_some_and(|length| length > 0.0 && interaction.playhead >= length - half);
        if gap {
            self.playhead_in_gap = Some(id);
        } else if self.playhead_in_gap == Some(id) {
            self.playhead_in_gap = None;
        }
        // M6.1348: and Add Chapter Point in the black after a chapter left past the end of the rest (M6.1590: and on a
        // timeline of 99 chapters; M6.1598: and on a chapter point).
        let adds = self.chapter_adds_at(id, interaction.playhead);
        self.note_chapter_at_playhead(id, adds);
        self.accept_timeline_drop(ui, id, area);
    }

    /// The canvas with the ruler, the video and track bars, the chapter points and the playhead: the visible part of
    /// the timeline, at the view's zoom and scroll (eased, following the playhead while playing; the wheel scrolls it
    /// in time, as Encore's does (M6.1218), zooms with Alt, and with Ctrl moves the playhead a frame a notch:
    /// M6.1205; with Shift it scrolls the tracks up and down, [`rows_wheel`]).
    fn timeline_scroll(
        &mut self,
        ui: &mut Ui,
        snapshot: &TimelineSnapshot,
        id: TimelineId,
        duration: f64,
        view: &mut craft_timeline::View,
        interaction: &mut TimelineInteraction,
    ) {
        let height = canvas_height(&snapshot.tracks);
        // M6.1336: a still clip at the end shows its picture there.
        let last_asset = snapshot
            .more_video
            .last()
            .map_or(snapshot.video, |(asset, _)| *asset);
        let last = match self.still_thumb(ui.ctx(), id, snapshot.more_video.len(), last_asset) {
            Some(texture) => texture,
            None => self.clip_last_frame(ui.ctx(), id, (snapshot.tc_num, snapshot.tc_den)),
        };
        #[cfg(test)]
        self.end_picture.clone_from(&last);
        let (canvas, response) = ui.allocate_exact_size(
            egui::vec2(ui.available_width().max(60.0), height),
            egui::Sense::click_and_drag(),
        );
        let response = response.item(|| {
            let timeline = self.session.project.timeline(id);
            let name = timeline.map_or("", |timeline| timeline.name.as_str());
            Item::area(name, tl!("Timeline"))
        });
        crate::panel_keys::panel_canvas(&response);
        let dt = f64::from(ui.input(|input| input.stable_dt));
        if view.animate(
            dt,
            canvas,
            duration,
            interaction.playhead,
            self.is_playing(),
        ) {
            ui.ctx().request_repaint();
        }
        view.left = canvas.min.x;
        // M6.525: a pick whip held near the left or right edge scrolls the timeline, to reach a chapter marker out of
        // sight.
        let edge = crate::pickwhip::edge_delta(ui, canvas, false);
        if edge.x != 0.0 && view.pps > 0.0 {
            view.scroll = (view.scroll - f64::from(edge.x) / view.pps).max(0.0);
            view.target_scroll = view.scroll;
            ui.ctx().request_repaint();
        }
        let origin_of =
            |view: &craft_timeline::View| canvas.min.x - (view.scroll * view.pps) as f32;
        let zoom_of = |view: &craft_timeline::View| (view.pps / f64::from(BASE_SCALE)) as f32;
        let (origin_x, zoom) = (origin_of(view), zoom_of(view));
        // M6.1205: Ctrl+wheel (⌘ on a Mac) moves the playhead a frame a notch, back when rolled up and forward when
        // rolled down, as Encore's help has it ("Move current-time indicator one frame left: Ctrl + scroll wheel roll
        // up"; "… one frame right: Ctrl + scroll wheel roll down"), and a playback goes on from there, as with
        // ← / → (M6.1437); the Monitor follows. It is taken before the wheel below, which scrolled sideways with it.
        if let Some(frames) = wheel_frames(ui, canvas, id) {
            // (M6.1406: a frame of its title.)
            let (num, den) = timecode_rate(&self.session.project, id);
            let fps = f64::from(num) / f64::from(den.max(1));
            // M6.1743: past the end too, as → (Encore's help gives them the same words; 9.161 has → go on). M6.1749: as
            // far as → goes (`furthest`), which Encore CS6's goes (docs/encore-behavior.md 9.162).
            let far = crate::monitor_controls::furthest(duration, (num, den));
            interaction.playhead =
                crate::monitor_controls::step_frames(interaction.playhead, frames, fps, far);
            ui.ctx().request_repaint();
        }
        let scrolled = craft_timeline::wheel_scroll(ui, canvas, view, duration, |x| {
            x_to_time(x, origin_x, zoom)
        });
        if scrolled {
            ui.ctx().request_repaint();
        }
        // The wheel was the timeline's: the rows do not scroll with it. M6.1218: nor with what egui eases out of its
        // notch over the frames after it (Alt + wheel's too, which egui takes for up and down): over the canvas only
        // Shift + wheel scrolls the rows.
        if scrolled
            || (ui.rect_contains_pointer(canvas) && !ui.input(|input| shift_wheel(input.modifiers)))
        {
            ui.input_mut(|input| input.smooth_scroll_delta = egui::Vec2::ZERO);
        }
        let in_view = (
            x_to_time(canvas.min.x, origin_x, zoom),
            x_to_time(canvas.max.x, origin_x, zoom),
        );
        let pictures = self.clip_pictures(ui.ctx(), snapshot, duration, in_view);
        let frame = TimelineFrame {
            snapshot,
            canvas,
            origin_x,
            duration,
            zoom,
            playhead: interaction.playhead,
            selected: interaction.selected,
            drag: interaction.drag,
            last,
            pictures,
            show_names: self.show_chapter_names,
            audio_move: ui
                .data(|data| {
                    data.get_temp::<(usize, usize, f32, f32)>(timeline_key("audio_move_drag", id.0))
                })
                .map(|(track, clip, pressed_x, now_x)| {
                    (
                        track,
                        clip,
                        f64::from(now_x - pressed_x) / (f64::from(BASE_SCALE) * f64::from(zoom)),
                    )
                }),
            clip_move: ui
                .data(|data| {
                    data.get_temp::<(usize, f32, f32)>(timeline_key("clip_move_drag", id.0))
                })
                .map(|(clip, pressed_x, now_x)| {
                    (
                        clip,
                        f64::from(now_x - pressed_x) / (f64::from(BASE_SCALE) * f64::from(zoom)),
                    )
                }),
            cue_move: None,
            picks: self.chosen_clips(id).into_iter().collect(),
            chapter_picks: self.chosen_chapters(id),
            chosen_cue: self
                .cue_focus
                .filter(|(timeline, _, _)| *timeline == id)
                .map(|(_, track, cue)| (track, cue)),
            group_move: ui
                .data(|data| data.get_temp::<GroupDragState>(timeline_key("group_drag", id.0)))
                .map(|(pressed_x, now_x, grip)| {
                    let edge = match CueGrip::of(grip) {
                        CueGrip::Body => None,
                        CueGrip::In => Some(false),
                        CueGrip::Out => Some(true),
                    };
                    (
                        edge,
                        f64::from(now_x - pressed_x) / (f64::from(BASE_SCALE) * f64::from(zoom)),
                    )
                }),
            marquee: ui
                .data(|data| data.get_temp::<MarqueeState>(timeline_key("marquee", id.0)))
                .map(|(from, to, _, _)| Rect::from_two_pos(from, to)),
        };
        // A subtitle clip being dragged: where it would go, drawn as an outline.
        let cue_move = ui
            .data(|data| data.get_temp::<CueDragState>(timeline_key("cue_drag", id.0)))
            .and_then(|state| self.cue_drag_result(&frame, state));
        let frame = TimelineFrame { cue_move, ..frame };
        // M6.1357: a drag of several clips chosen together snaps, as Encore's does; M6.1358: and of one video or audio clip.
        let group_move = frame
            .group_move
            .map(|(edge, shift)| (edge, self.group_shift(&frame, edge, shift)));
        let clip_move = frame.clip_move.map(|(clip, shift)| {
            (
                clip,
                self.snapped_shift(&frame, &BTreeSet::from([ClipPick::Video(clip)]), shift),
            )
        });
        let audio_move = frame.audio_move.map(|(track, clip, shift)| {
            (
                track,
                clip,
                self.snapped_shift(
                    &frame,
                    &BTreeSet::from([ClipPick::Audio(track, clip)]),
                    shift,
                ),
            )
        });
        let frame = TimelineFrame {
            group_move,
            clip_move,
            audio_move,
            ..frame
        };

        timeline_draw(&ui.painter().with_clip_rect(canvas), &frame);
        let before = interaction.selected;
        self.timeline_handle_input(ui, &frame, &response, interaction);
        if interaction.selected != before {
            self.focus_chapter(id, interaction.selected);
            // A chapter point chosen lets go of a chosen clip.
            if interaction.selected.is_some() {
                self.clip_selection = None;
            }
        }
        // A click on a subtitle clip selects it: the Properties panel shows the subtitle clip (as in Encore). A
        // click anywhere else in the viewer lets go of it. M6.1352: of all the clips chosen; Shift+click added or took
        // away the clip as it was pressed, and a clip among several chosen stays among them (Encore).
        if response.clicked()
            && let Some(point) = response.interact_pointer_pos()
        {
            let shift = ui.input(|input| input.modifiers.shift);
            // A click on no clip lets go of the chosen clips (a click on one chose it as it was let go). M6.1358: nor on the flag
            // of a chapter point chosen with them.
            let on_chosen_flag = marker_at(&frame, point.x)
                .is_some_and(|index| self.on_several_chosen(&frame, index));
            if clip_at(&frame, point).is_none()
                && cue_at_point(&frame, point).is_none()
                && !shift
                && !on_chosen_flag
            {
                self.let_go_of_clips(id);
            }
            if let Some((track, cue)) = cue_at_point(&frame, point).filter(|_| !shift) {
                let pick = ClipPick::Cue(track, cue);
                let chosen = self.chosen_clips(id);
                if chosen.len() < 2 || !chosen.contains(&pick) {
                    self.choose_clips(id, vec![pick]);
                }
                // M6.748: a double click also takes the playhead to the clip's start, so the Monitor shows it
                // there (Encore CS6; it does not start typing in it). A chapter point under it keeps it.
                if response.double_clicked()
                    && interaction.selected.is_none()
                    && let Some(start) = cue_start(&frame, track, cue)
                {
                    interaction.playhead = start.clamp(0.0, frame.duration.max(0.0));
                }
            }
        }
        self.tell_clips(ui, &frame, &response, interaction);
        self.note_drop_target(ui, &frame, id);
        self.timeline_pick_whip(ui, &frame, &response, id);
        self.timeline_context_menu(ui, &frame, &response, id, interaction);
    }

    /// M6.1181: the clips, the subtitles and the chapter points of the timeline for assistive technology. A press on one
    /// chooses it, as a click does.
    fn tell_clips(
        &mut self,
        ui: &Ui,
        frame: &TimelineFrame<'_>,
        canvas: &Response,
        interaction: &mut TimelineInteraction,
    ) {
        if !listens(ui.ctx()) {
            return;
        }
        let id = TimelineId(frame.snapshot.id);
        let across = |start: f64, end: f64, top: f32, height: f32| {
            let x = |seconds| time_to_x(seconds, frame.origin_x, frame.zoom);
            let y = frame.canvas.min.y + top;
            Rect::from_min_max(egui::pos2(x(start), y), egui::pos2(x(end), y + height))
        };
        let mut clip = None;
        let names = std::iter::once(&frame.snapshot.asset_name)
            .chain(frame.snapshot.more_video.iter().map(|(_, name)| name));
        for (index, ((start, end), name)) in clip_spans_of(frame).into_iter().zip(names).enumerate()
        {
            let pick = ClipPick::Video(index);
            let what = || Item::entry(name, tl!("Video"), frame.picks.contains(&pick));
            let place = across(start, end, VIDEO_TOP, VIDEO_HEIGHT);
            if painted(ui, canvas, ("video", index), place, what) {
                clip = Some(pick);
            }
        }
        let mut cue = None;
        let rows = track_rows_geometry(&frame.snapshot.tracks);
        for (track, (top, height)) in frame.snapshot.tracks.iter().zip(rows) {
            let label = track.label.trim_end_matches([':', '：']);
            for (index, found) in track.cues.iter().flat_map(|cues| cues.iter()).enumerate() {
                let chosen = frame.picks.contains(&ClipPick::Cue(track.index, index));
                let what = || Item::entry(&crate::subtitles::cue_label(found), label, chosen);
                let place = across(found.start, found.end, top, height);
                if painted(ui, canvas, ("cue", track.index, index), place, what) {
                    cue = Some((track.index, index));
                }
            }
            if track.subtitle {
                continue;
            }
            for found in clip_boxes(track, frame.duration) {
                let pick = ClipPick::Audio(track.index, found.number);
                let what = || Item::entry(found.name, label, frame.picks.contains(&pick));
                let place = across(found.start, found.end, top, height);
                if painted(
                    ui,
                    canvas,
                    ("audio", track.index, found.number),
                    place,
                    what,
                ) {
                    clip = Some(pick);
                }
            }
        }
        let mut point = None;
        for (index, chapter) in frame.snapshot.chapters.iter().enumerate() {
            let x = time_to_x(chapter.time, frame.origin_x, frame.zoom);
            let band = RULER_HEIGHT - FLAG_BAND / 2.0;
            let flag = Rect::from_center_size(
                egui::pos2(x, frame.canvas.min.y + band),
                egui::vec2(2.0 * HIT_TOLERANCE, FLAG_BAND),
            );
            let what = || {
                let label = chapter_label(&chapter.name, index);
                let chosen = frame.selected == Some(index) || frame.chapter_picks.contains(&index);
                crate::project_panel::chapter_entry(index, &label, chosen)
            };
            if painted(ui, canvas, ("chapter", index), flag, what) {
                point = Some(index);
            }
        }
        if let Some(index) = point {
            interaction.selected = Some(index);
            self.clip_selection = None;
            self.focus_chapter(id, Some(index));
        } else if let Some(pick) = clip {
            interaction.selected = None;
            self.pick_clip(id.0, pick);
        } else if let Some((track, index)) = cue {
            interaction.selected = None;
            self.choose_clips(id, vec![ClipPick::Cue(track, index)]);
        }
    }

    /// A pick whip dropped on a chapter marker links to that chapter (Encore). Elsewhere the timeline is no drop
    /// target (Encore links nothing on its clips or its empty canvas, M6.1311); the flag under the whip is framed
    /// while it hovers. M6.1615 (docs/encore-behavior.md 9.145): as Encore's, only on the flag itself, not on the clip
    /// under it, the ruler above it or beside it (before, anywhere a few points either side of the chapter's time); a
    /// later flag covers an earlier one.
    fn timeline_pick_whip(
        &mut self,
        ui: &Ui,
        frame: &TimelineFrame<'_>,
        response: &Response,
        id: TimelineId,
    ) {
        use crate::pickwhip::{PickWhip, dragged, marker_link_for_drop, released};
        let hovering = response.dnd_hover_payload::<PickWhip>().is_some();
        let Some(point) = ui
            .ctx()
            .pointer_hover_pos()
            .filter(|point| frame.canvas.contains(*point))
        else {
            return;
        };
        let markers_x: Vec<f32> = frame
            .snapshot
            .chapters
            .iter()
            .map(|chapter| time_to_x(chapter.time, frame.origin_x, frame.zoom))
            .collect();
        let band = flag_band(ruler_of(frame.canvas));
        let hit = markers_x
            .iter()
            .enumerate()
            .rev()
            .find(|(index, x)| {
                flag_rect(band, **x, flag_width(ui.painter(), *index)).contains(point)
            })
            .map(|(index, _)| index);
        // Only a marker links, to its chapter (M6.1304: the Title button takes no chapter, as Encore's).
        let drop = |port| marker_link_for_drop(port, id, hit);
        // Marked when a drop links here; the pointer says whether it does (M6.518, M6.1311). An asset field's pick
        // whip is refused (M6.520).
        crate::pickwhip::refuse_asset_whip(response);
        let hovering = hovering
            && dragged(ui.ctx()).is_some_and(|port| {
                let links = drop(port).is_some();
                crate::pickwhip::aim(ui.ctx(), links);
                links
            });
        if hovering
            && let Some(index) = hit
            && let Some(x) = markers_x.get(index)
        {
            // M6.1311: Encore's black frame round the flag.
            let flag = flag_rect(band, *x, flag_width(ui.painter(), index));
            crate::pickwhip::mark_marker(ui.painter(), flag);
        }
        if let Some(payload) = released::<PickWhip>(response)
            && let Some((command, base, link)) = drop(payload.0)
        {
            self.apply_link(command, base, &link);
        }
    }

    /// Chooses a clip of timeline `timeline` (outlined; Edit ▸ Clear and Ripple Delete act on it), and the timeline.
    fn pick_clip(&mut self, timeline: u64, pick: ClipPick) {
        self.choose_clips(TimelineId(timeline), vec![pick]);
    }

    /// Lets go of the clip and the subtitle chosen in timeline `id` (Encore's Next Clip past the last clip), and of the
    /// clips chosen with them.
    pub(crate) fn let_go_of_clips(&mut self, id: TimelineId) {
        if self
            .clip_selection
            .is_some_and(|(timeline, _)| timeline == id)
        {
            self.clip_selection = None;
        }
        if self
            .cue_focus
            .is_some_and(|(timeline, _, _)| timeline == id)
        {
            self.cue_focus = None;
        }
        if self
            .clip_picks
            .as_ref()
            .is_some_and(|picks| picks.timeline == id)
        {
            self.clip_picks = None;
        }
        // M6.1357: and of the chapter points chosen with them.
        if self
            .chapter_picks
            .as_ref()
            .is_some_and(|(timeline, _)| *timeline == id)
        {
            self.chapter_picks = None;
        }
    }

    /// The clip chosen alone in timeline `id`: the subtitle clip `cue_focus` holds, else the clip `clip_selection` holds.
    fn clip_anchor(&self, id: TimelineId) -> Option<ClipPick> {
        if let Some((_, track, cue)) = self.cue_focus.filter(|(timeline, _, _)| *timeline == id) {
            return Some(ClipPick::Cue(track, cue));
        }
        self.clip_selection
            .filter(|(timeline, _)| *timeline == id)
            .map(|(_, pick)| pick)
    }

    /// M6.1352: every clip chosen in timeline `id`, in the order they were chosen (the last the one held alone).
    pub(crate) fn chosen_clips(&self, id: TimelineId) -> Vec<ClipPick> {
        let Some(anchor) = self.clip_anchor(id) else {
            return Vec::new();
        };
        match &self.clip_picks {
            Some(picks) if picks.timeline == id && picks.picks.last() == Some(&anchor) => {
                picks.picks.clone()
            }
            _ => vec![anchor],
        }
    }

    /// M6.1352: chooses the clips `picks` of timeline `id` (in that order; none lets go of its clips), and the timeline.
    pub(crate) fn choose_clips(&mut self, id: TimelineId, picks: Vec<ClipPick>) {
        let mut seen = BTreeSet::new();
        let mut chosen = picks;
        chosen.retain(|pick| seen.insert(*pick));
        let Some(anchor) = chosen.last().copied() else {
            self.let_go_of_clips(id);
            return;
        };
        self.select(crate::app::Selection::Timeline(id));
        match anchor {
            ClipPick::Cue(track, cue) => {
                self.clip_selection = None;
                self.cue_focus = Some((id, track, cue));
            }
            pick => {
                self.cue_focus = None;
                self.clip_selection = Some((id, pick));
            }
        }
        self.clip_picks = (chosen.len() > 1).then_some(ClipPicks {
            timeline: id,
            picks: chosen,
        });
    }

    /// Encore's ◂ / ▸ of an audio or subtitle track's header: the playhead goes to the start of the clip before it /
    /// after it on that track (past the last clip, to its end), and that clip is chosen.
    fn step_track_clip(
        &mut self,
        id: TimelineId,
        track: &TrackRow,
        interaction: &mut TimelineInteraction,
        duration: f64,
        forward: bool,
    ) {
        if track.subtitle {
            let cues = track_step_spans(track, duration);
            if let Some((time, cue)) = clip_step(&cues, interaction.playhead, forward) {
                interaction.playhead = time;
                self.let_go_of_clips(id);
                if let Some(cue) = cue {
                    self.select(crate::app::Selection::Timeline(id));
                    self.cue_focus = Some((id, track.index, cue));
                }
            }
            return;
        }
        let boxes = sorted_audio_boxes(track, duration);
        let spans: Vec<(f64, f64)> = boxes.iter().map(|(start, end, _)| (*start, *end)).collect();
        if let Some((time, clip)) = clip_step(&spans, interaction.playhead, forward) {
            interaction.playhead = time;
            match clip.and_then(|index| boxes.get(index)) {
                Some((_, _, number)) => {
                    self.pick_clip(id.0, ClipPick::Audio(track.index, *number));
                }
                None => self.let_go_of_clips(id),
            }
        }
    }

    /// Edit ▸ Clear on a chosen clip: a video clip leaves its place empty (M6.1357: the only one too, and the video
    /// track is left empty, as in Encore CS6); an audio clip is taken off its track (M6.1357: the track stays when it
    /// was its only clip, as in Encore; the track went too).
    pub(crate) fn clear_clip(&mut self, id: TimelineId, pick: ClipPick) {
        match pick {
            ClipPick::Video(clip) => {
                let _ = self.run_command(
                    "timeline.removeVideo",
                    json!({"timeline": id.0, "clip": clip, "ripple": false}),
                );
            }
            ClipPick::Audio(track, clip) => {
                let _ = self.run_command(
                    "timeline.removeAudioClip",
                    json!({"timeline": id.0, "track": track, "clip": clip}),
                );
            }
            ClipPick::Cue(track, cue) => self.clear_cue(id, track, cue),
        }
    }

    /// M6.1221: Edit ▸ Clear on a chosen subtitle clip, and the right-click's Clear Subtitle Clip (Encore: Clear with a
    /// subtitle clip selected): clip `cue` of those subtitle track `track` of timeline `id` shows goes from its file's
    /// subtitles in the project (the file is not changed). It is found by its number among the file's subtitles, which
    /// `subtitle.removeCue` takes: a track whose video was trimmed or moved shows them from another place, or not all
    /// of them. The track stays when its last clip goes. M6.1242: only from this track, as in Encore: a track whose
    /// file another track shows too gets a copy of its own first (the command is given the track).
    pub(crate) fn clear_cue(&mut self, id: TimelineId, track: usize, cue: usize) {
        let Some(number) = self
            .track_cues(id, track)
            .get(cue)
            .map(|found| found.number)
        else {
            return;
        };
        let _ = self.run_track_command("subtitle.removeCue", (id, track), &json!({"cue": number}));
    }

    /// Where a dragged subtitle clip would go ([`dragged_cue`]): its track, its number and its (start, end) in
    /// seconds; a moved clip snapped (Preferences ▸ Timelines ▸ Snap subtitle clips) to the clips before and after it
    /// on its track, as in Encore (M6.1268: not to the playhead, the chapter points, other tracks or the start).
    fn cue_drag_result(
        &self,
        frame: &TimelineFrame<'_>,
        (track, cue, grip, pressed_x, now_x): CueDragState,
    ) -> Option<(usize, usize, f64, f64)> {
        let row = frame
            .snapshot
            .tracks
            .iter()
            .find(|row| row.subtitle && row.index == track)?;
        let cues: Vec<(f64, f64)> = row
            .cues
            .as_ref()?
            .iter()
            .map(|found| (found.start, found.end))
            .collect();
        let pps = f64::from(BASE_SCALE) * f64::from(frame.zoom);
        if !(pps.is_finite() && pps > 0.0) {
            return None;
        }
        let (num, den) = (frame.snapshot.fps_num, frame.snapshot.fps_den);
        let step = f64::from(den.max(1)) / f64::from(num.max(1));
        // `as` is exact for a count of frames.
        let shortest = crate::subtitle_edit::min_subtitle_frames(num, den) as f64 * step;
        let snap = self
            .timeline_prefs
            .snap_subtitles
            .then(|| snap_reach(frame));
        let shift = f64::from(now_x - pressed_x) / pps;
        let (start, end) =
            dragged_cue(&cues, cue, CueGrip::of(grip), shift, (step, shortest), snap)?;
        Some((track, cue, start, end))
    }

    /// A Project panel row dragged over an audio track's row: where it would go (the track, and the end of its last
    /// clip, where Encore butts a sound dropped on the track, M6.579), marked on the row and kept for the drop
    /// ([`DiscCraftApp::accept_timeline_drop`]).
    fn note_drop_target(&self, ui: &Ui, frame: &TimelineFrame<'_>, id: TimelineId) {
        let key = drop_target_key(id.0);
        let dragging =
            egui::DragAndDrop::has_payload_of_type::<crate::project_panel::DragRow>(ui.ctx());
        let target = ui
            .input(|i| i.pointer.interact_pos())
            .filter(|point| {
                dragging
                    && point.x >= frame.origin_x
                    && frame.canvas.contains(*point)
                    && crate::widgets::uncovered(ui.ctx(), ui.layer_id(), *point)
            })
            .and_then(|point| {
                let row = audio_row_at(frame, point)?;
                let track = frame
                    .snapshot
                    .tracks
                    .iter()
                    .find(|track| !track.subtitle && track.index == row)?;
                // The end of its last clip (a clip not read yet runs to the end of the timeline).
                let end = |start: f64, length: Option<f64>| {
                    length.map_or(frame.duration, |length| start + length)
                };
                let time = track
                    .more
                    .last()
                    .map_or(end(track.start, track.length), |clip| {
                        end(clip.start, clip.length)
                    })
                    .clamp(0.0, frame.duration);
                Some((row, time))
            });
        match target {
            Some((row, time)) => {
                // Where the clip will start, across the row under the pointer.
                let top = frame
                    .snapshot
                    .tracks
                    .iter()
                    .zip(track_rows_geometry(&frame.snapshot.tracks))
                    .find(|(track, _)| !track.subtitle && track.index == row)
                    .map(|(_, (top, height))| (frame.canvas.min.y + top, height));
                if let Some((y, height)) = top {
                    let x = time_to_x(time, frame.origin_x, frame.zoom);
                    let _ = ui.painter().line_segment(
                        [egui::pos2(x, y), egui::pos2(x, y + height)],
                        egui::Stroke::new(
                            crate::theme::THICK_LINE,
                            crate::theme::DROP_ACCENT.get(),
                        ),
                    );
                }
                ui.data_mut(|data| data.insert_temp(key, (row, time)));
            }
            None => ui.data_mut(|data| data.remove::<(usize, f64)>(key)),
        }
    }

    /// The pictures along each video clip (M6.483, as Encore shows them): the frame at the clip's head and at each
    /// chapter point in it. Only the pictures of the stretch `in_view` (seconds) are asked for; they are decoded on
    /// a thread of their own ([`crate::clip_thumbs`]).
    fn clip_pictures(
        &mut self,
        ctx: &egui::Context,
        snapshot: &TimelineSnapshot,
        duration: f64,
        in_view: (f64, f64),
    ) -> Vec<Vec<(f64, Option<egui::TextureHandle>)>> {
        let spans = if snapshot.spans.is_empty() {
            vec![(0.0, duration)]
        } else {
            snapshot.spans.clone()
        };
        let assets: Vec<u64> = std::iter::once(snapshot.video)
            .chain(snapshot.more_video.iter().map(|(asset, _)| *asset))
            .collect();
        let fps = frames_per_second(snapshot.fps_num, snapshot.fps_den).max(1.0);
        let chapters: Vec<f64> = snapshot
            .chapters
            .iter()
            .map(|chapter| chapter.time)
            .collect();
        let mut out = Vec::with_capacity(spans.len());
        for (index, (start, end)) in spans.iter().enumerate() {
            let path = assets.get(index).and_then(|asset| {
                self.session
                    .project
                    .assets
                    .get(&disccraft_project::AssetId(*asset))
                    .map(|found| (*asset, std::path::PathBuf::from(&found.path)))
            });
            let Some((asset, path)) = path else {
                out.push(Vec::new());
                continue;
            };
            let starts = picture_starts(*start, *end, &chapters, 0.5 / fps);
            // M6.1336: a still clip shows its picture, as the Monitor shows it, at its head and at each chapter.
            if let Some(texture) = self.still_thumb(ctx, TimelineId(snapshot.id), index, asset) {
                out.push(starts.iter().map(|at| (*at, texture.clone())).collect());
                continue;
            }
            let source = snapshot.sources.get(index).copied().unwrap_or(0.0);
            let mut pictures = Vec::with_capacity(starts.len());
            for (n, at) in starts.iter().enumerate() {
                let until = starts.get(n + 1).copied().unwrap_or(*end);
                let texture = if until >= in_view.0 && *at <= in_view.1 {
                    let seconds = at - start + source;
                    // `as` saturates; a frame number in a file is small.
                    let key = (asset, (seconds * fps).round() as i64);
                    self.clip_thumbs
                        .get(ctx, key, &path, (seconds, until - start + source))
                } else {
                    None
                };
                pictures.push((*at, texture));
            }
            out.push(pictures);
        }
        out
    }

    /// M6.1336: when clip `clip` of timeline `id` is a still clip (picture `asset`), its picture as the Monitor shows it
    /// (cached per picture, Scale, frame shape, standard and HD title; `None` inside when the picture does not read).
    fn still_thumb(
        &mut self,
        ctx: &egui::Context,
        id: TimelineId,
        clip: usize,
        asset: u64,
    ) -> Option<Option<egui::TextureHandle>> {
        let project = &self.session.project;
        let found = project.assets.get(&disccraft_project::AssetId(asset))?;
        if found.kind != disccraft_project::AssetKind::Image {
            return None;
        }
        let timeline = project.timeline(id)?;
        let scale = timeline.still_scale(clip);
        // The Scale's number, with the frame's shape and standard the picture is placed on.
        let number = disccraft_project::SlideScale::ALL
            .iter()
            .position(|found| *found == scale)
            .and_then(|at| u8::try_from(at).ok())
            .unwrap_or(0)
            | if timeline.wide(&project.settings) {
                0x10
            } else {
                0
            }
            | if crate::preview_playback::title_standard(project, timeline) == VideoStandard::Pal {
                0x20
            } else {
                0
            }
            // (M6.1353: and whether its title is made in HD, whose frame it is placed on.)
            | if crate::preview_playback::title_hd(project, timeline).is_some() {
                0x40
            } else {
                0
            };
        if let Some(cached) = self.still_thumbs.get(&(asset, number)) {
            return Some(cached.clone());
        }
        let texture = disccraft_engine::still_clip_frame(project, id, clip).and_then(
            |(width, height, rgb)| {
                let picture = disccraft_engine::PlayerFrame {
                    seconds: 0.0,
                    width,
                    height,
                    rgb,
                };
                crate::monitor::rgb_texture(ctx, &format!("still_thumb_{asset}_{number}"), &picture)
            },
        );
        let _ = self.still_thumbs.insert((asset, number), texture.clone());
        Some(texture)
    }

    /// M6.1788: whether a file that the engine measures timeline `id`'s clips with (`timeline.clips`) is still being opened or
    /// asked ahead, as `asset.probe` says without waiting (which begins it): a video clip's, and an audio track's, as the
    /// answer has the title's length, to the end of its sound. Not for a timeline of one whole clip, which is measured by its
    /// asset's own length (`Self::timeline_clips`), nor in the headless test window, which waits for its files. What was found
    /// is kept for the project as it is (`clip_files_ready`): it is asked in each pass. One that is not there, or cannot be
    /// opened, is not pending (`asset.probe` answers at once), so the picture and the length come without it.
    fn clip_files_pending(&mut self, id: TimelineId) -> bool {
        if self.wait_reads {
            return false;
        }
        let now = (self.session.document(), self.session.revision, id.0);
        self.clip_files_ready
            .retain(|(document, revision, _)| (*document, *revision) == (now.0, now.1));
        if self.clip_files_ready.contains(&now) {
            return false;
        }
        let Some(timeline) = self.session.project.timeline(id) else {
            return false;
        };
        if timeline.more_video.is_empty()
            && timeline.video_trims.is_empty()
            && !timeline.has_video_gaps()
        {
            return false;
        }
        let mut assets: Vec<u64> = timeline.videos().iter().map(|asset| asset.0).collect();
        let sounds = timeline.audio.iter().flat_map(|track| track.clips());
        assets.extend(sounds.map(|(_, clip)| clip.asset.0));
        assets.retain(|asset| *asset != disccraft_project::NO_VIDEO.0);
        assets.sort_unstable();
        assets.dedup();
        let pending = assets.into_iter().any(|asset| {
            let answer =
                self.run_query_quiet("asset.probe", json!({ "asset": asset, "wait": false }));
            crate::project_panel::is_pending(answer.as_ref())
        });
        if pending {
            self.media_pending = true;
        } else {
            self.clip_files_ready.push(now);
        }
        pending
    }

    /// The last frame of timeline `id`'s last video clip, drawn at its end: the picture at the end of its trim
    /// ([`last_picture`], its title's frames at `rate`), cached by its file and the place in it. M6.1787: it was the first
    /// clip's file at the timeline's length (less a frame of the disc's standard), cached by the file: the first clip's
    /// picture after another clip, the picture at the clip's length from the start of its file after a trimmed start, and
    /// one past a trimmed end after a gap or with more sound or subtitles after the video (the file's last). M6.1428: it is
    /// read and decoded on a thread of its own, one at a time, and kept when it comes ([`Self::take_last_frame`]): the
    /// window's thread made it, in the first pass after a timeline was opened, 0.25 to 0.4 seconds for a 30-minute H.264
    /// 1080p video in a release build (the GOP before its end decoded). While its file is still opening, it is asked again
    /// once it is open. The headless test window, which waits for reads ([`DiscCraftApp::wait_reads`]), makes it at once.
    pub(crate) fn clip_last_frame(
        &mut self,
        ctx: &egui::Context,
        id: TimelineId,
        rate: (u32, u32),
    ) -> Option<egui::TextureHandle> {
        self.take_last_frame(ctx);
        // M6.1788: not while a file whose length the clips are measured with is still being opened (asked again once it is).
        if self.clip_files_pending(id) {
            return None;
        }
        let clips = self.timeline_clips(id);
        let (video, seconds) = last_picture(&clips, rate)?;
        // (`as` saturates: the microseconds are only a key.)
        let key: LastFrameKey = (video.0, (seconds * 1e6).round() as i64);
        if let Some(cached) = self.last_frames.get(&key) {
            return cached.clone();
        }
        if self.last_frame_making.is_some() {
            return None;
        }
        let name = format!("clip_last_frame_{}_{}", key.0, key.1);
        // Not waited for: asked again once the file is open. M6.1782: of the size and shape of the pictures along the
        // clip (`clip_thumbs`); it was the 720 x 480 frame of a 4:3 screen, with black bands above and below a 16:9 video.
        let (width, height) = crate::clip_thumbs::THUMB_SIZE;
        let asked = self.session.frame_asked(&json!({
            "asset": video.0,
            "seconds": seconds,
            "width": width,
            "height": height,
            "wait": false,
        }));
        let making = match asked {
            Ok(disccraft_engine::FrameAsked::ToMake(making)) => making,
            Ok(disccraft_engine::FrameAsked::Answered(disccraft_engine::FrameAnswer::Pending)) => {
                self.media_pending = true;
                return None;
            }
            Ok(disccraft_engine::FrameAsked::Answered(disccraft_engine::FrameAnswer::Picture(
                picture,
            ))) => {
                let texture = crate::project_panel::picture_texture(ctx, &name, &picture);
                self.keep_last_frame(key, texture.clone());
                return texture;
            }
            Err(_) => {
                self.keep_last_frame(key, None);
                return None;
            }
        };
        let make = move || match making.make() {
            Ok(disccraft_engine::FrameAnswer::Picture(picture)) => Some(picture),
            _ => None,
        };
        if self.wait_reads {
            let texture = make()
                .and_then(|picture| crate::project_panel::picture_texture(ctx, &name, &picture));
            self.keep_last_frame(key, texture.clone());
            return texture;
        }
        let (send, coming) = std::sync::mpsc::channel();
        let wake = ctx.clone();
        let started = std::thread::Builder::new()
            .name("timeline-last-frame".to_owned())
            .spawn(move || {
                let _ = send.send(make());
                wake.request_repaint();
            });
        if started.is_ok() {
            self.last_frame_making = Some(LastFrameMaking { key, name, coming });
        } else {
            self.keep_last_frame(key, None);
        }
        None
    }

    /// M6.1787: keeps a last frame, and no more than [`LAST_FRAMES_KEPT`] of them (others go, to be made again when
    /// they are drawn).
    pub(crate) fn keep_last_frame(
        &mut self,
        key: LastFrameKey,
        texture: Option<egui::TextureHandle>,
    ) {
        let _ = self.last_frames.insert(key, texture);
        while self.last_frames.len() > LAST_FRAMES_KEPT {
            let Some(other) = self.last_frames.keys().copied().find(|kept| *kept != key) else {
                break;
            };
            let _ = self.last_frames.remove(&other);
        }
    }

    /// M6.1428: keeps the last frame made on a thread of its own ([`Self::clip_last_frame`]) once it has come.
    fn take_last_frame(&mut self, ctx: &egui::Context) {
        let Some(making) = self.last_frame_making.take() else {
            return;
        };
        let made = match making.coming.try_recv() {
            Ok(picture) => picture.and_then(|picture| {
                crate::project_panel::picture_texture(ctx, &making.name, &picture)
            }),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => None,
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                self.last_frame_making = Some(making);
                return;
            }
        };
        self.keep_last_frame(making.key, made);
    }

    /// Builds an owned snapshot of the timeline data needed by the view.
    fn timeline_snapshot(&mut self, id: TimelineId) -> Option<TimelineSnapshot> {
        let timeline = &self.session.project.timeline(id)?.clone();
        let (fps_num, fps_den) = frame_rate(self.session.project.settings.standard);
        let (tc_num, tc_den) = timecode_rate(&self.session.project, id);

        // Encore shows a clip by its file's name with the extension (00001.m2ts), as the Project panel does
        // (M6.482).
        let asset_name = match self.session.project.assets.get(&timeline.video) {
            Some(asset) => crate::project_panel::name_with_extension(&asset.name, &asset.path),
            None => String::new(),
        };

        let chapters = timeline
            .chapters
            .iter()
            .map(|chapter| ChapterSnapshot {
                time: ticks_to_seconds(chapter.time.0),
                name: chapter.name.clone(),
                poster: chapter.poster.map(|poster| ticks_to_seconds(poster.0)),
            })
            .collect();

        let tracks = self.track_rows(timeline);

        let more_video = timeline
            .more_video
            .iter()
            .map(|asset| {
                let name = self
                    .session
                    .project
                    .assets
                    .get(asset)
                    .map_or_else(String::new, |found| {
                        crate::project_panel::name_with_extension(&found.name, &found.path)
                    });
                (asset.0, name)
            })
            .collect();

        Some(TimelineSnapshot {
            id: id.0,
            video: timeline.video.0,
            end_gap: timeline.end_gap,
            asset_name,
            more_video,
            joins: Vec::new(),
            spans: Vec::new(),
            sources: Vec::new(),
            gaps: timeline
                .video_gaps
                .iter()
                .map(|gap| u64::from(*gap))
                .collect(),
            trims: timeline
                .video_trims
                .iter()
                .flat_map(|trim| {
                    [
                        u64::from(trim.start),
                        trim.end.map_or(0, |end| u64::from(end).saturating_add(1)),
                    ]
                })
                .collect(),
            chapters,
            tracks,
            fps_num,
            fps_den,
            tc_num,
            tc_den,
        })
    }

    /// Track rows for the audio and subtitle tracks of `timeline`.
    fn track_rows(&mut self, timeline: &disccraft_project::Timeline) -> Vec<TrackRow> {
        let (num, den) = frame_rate(self.session.project.settings.standard);
        let frame = f64::from(den.max(1)) / f64::from(num.max(1));
        // (M6.1357: an empty track's first clip is none, nothing long.)
        let lengths: Vec<Option<f64>> = timeline
            .audio
            .iter()
            .map(|track| {
                if track.is_empty() {
                    Some(0.0)
                } else {
                    self.asset_probe(track.asset).sound_seconds()
                }
            })
            .collect();
        // The lengths of the files of each track's further clips.
        let more_lengths: Vec<Vec<Option<f64>>> = timeline
            .audio
            .iter()
            .map(|track| {
                track
                    .more
                    .iter()
                    .map(|clip| self.asset_probe(clip.asset).sound_seconds())
                    .collect()
            })
            .collect();
        // M6.1076: how many sound streams the files of each track have, its first clip's first.
        let streams: Vec<Vec<Option<u32>>> = timeline
            .audio
            .iter()
            .map(|track| {
                let more = track.more.iter().map(|clip| clip.asset);
                let assets = std::iter::once(track.asset).chain(more);
                let counted = assets.map(|asset| self.asset_probe(asset).streams);
                counted.collect()
            })
            .collect();
        let name = |asset: &disccraft_project::AssetId| {
            self.session
                .project
                .assets
                .get(asset)
                .map(|asset| crate::project_panel::name_with_extension(&asset.name, &asset.path))
                .unwrap_or_default()
        };
        // M6.424: a clip playing another sound stream of its file than the first says which. (M6.1076: a file without the
        // track's stream plays its first; and the further clips say it too.)
        let heard = |asset: &disccraft_project::AssetId,
                     stream: u32,
                     streams: Option<&Option<u32>>| {
            let has_it = streams.is_none_or(|streams| streams.is_none_or(|count| stream < count));
            if stream > 0 && has_it {
                tlf!(
                    "{clip} (Stream {n})",
                    clip = name(asset),
                    n = stream.saturating_add(1)
                )
            } else {
                name(asset)
            }
        };
        let audio = timeline.audio.iter().enumerate().map(|(index, track)| {
            // (M6.1619: with the black it keeps after its sound.)
            let (length, kept) = audio_clip_extent(
                lengths.get(index).copied().flatten(),
                &track.first_clip(),
                (num, den),
            );
            TrackRow {
                label: tlf!("Audio {n}:", n = index.saturating_add(1)),
                index,
                language: track.language.clone(),
                clip: heard(
                    &track.asset,
                    track.stream,
                    streams.get(index).and_then(|streams| streams.first()),
                ),
                subtitle: false,
                cues: None,
                close: Vec::new(),
                asset: track.asset,
                peaks: None,
                start: f64::from(track.start) * frame,
                length,
                kept,
                trim_start: f64::from(track.trim_start) * frame,
                more: track
                    .more
                    .iter()
                    .enumerate()
                    .map(|(at, clip)| {
                        let file = more_lengths
                            .get(index)
                            .and_then(|lengths| lengths.get(at))
                            .copied()
                            .flatten();
                        let (length, kept) = audio_clip_extent(file, clip, (num, den));
                        MoreClip {
                            number: at.saturating_add(1),
                            name: heard(
                                &clip.asset,
                                track.stream,
                                streams
                                    .get(index)
                                    .and_then(|streams| streams.get(at.saturating_add(1))),
                            ),
                            asset: clip.asset,
                            start: f64::from(clip.start) * frame,
                            length,
                            kept,
                            trim_start: f64::from(clip.trim_start) * frame,
                            peaks: None,
                        }
                    })
                    .collect(),
            }
        });
        let gap_rate = subtitle_gap_rate(&self.session.project, timeline);
        let subtitles = timeline.subtitles.iter().enumerate().map(|(index, track)| {
            let cues = self.cues_while_typing(timeline.id, index);
            let close = cues
                .as_deref()
                .map(|cues| close_gaps(cues, gap_rate))
                .unwrap_or_default();
            TrackRow {
                label: tlf!("Subtitle {n}:", n = index.saturating_add(1)),
                index,
                language: track.language.clone(),
                clip: name(&track.asset),
                subtitle: true,
                cues,
                close,
                asset: track.asset,
                peaks: None,
                start: 0.0,
                length: None,
                kept: 0.0,
                trim_start: 0.0,
                more: Vec::new(),
            }
        });
        audio.chain(subtitles).collect()
    }

    /// Returns the timeline duration, probing the video asset once per timeline (and again when the file of one of its
    /// clips is another one, [`Self::forget_pictures`]; M6.1061: kept by the clips' numbers, it stayed the length of the
    /// file before a Replace Asset…, and of the project open before this one). `None` while one of its files is still
    /// being opened: the window does not stand still until a long recording on a slow disk is read.
    fn timeline_duration(&mut self, snapshot: &mut TimelineSnapshot) -> Option<f64> {
        // M6.1335: a sound-only timeline is as long as its longest audio track (every frame it is heard in).
        if snapshot.video == disccraft_project::NO_VIDEO.0
            && snapshot
                .tracks
                .iter()
                .any(|row| !row.subtitle && !row.is_empty_sound())
        {
            // (M6.1605: and the black it keeps after it.)
            let kept = kept_black_seconds(snapshot);
            let rate = (snapshot.fps_num, snapshot.fps_den);
            return sound_only_seconds(&snapshot.tracks, rate).map(|sound| sound.max(kept));
        }
        let videos: Vec<u64> = std::iter::once(snapshot.video)
            .chain(snapshot.more_video.iter().map(|(asset, _)| *asset))
            // A marker no asset id takes, then the trims: a different trim is a different measurement.
            .chain(std::iter::once(u64::MAX))
            .chain(snapshot.trims.iter().copied())
            // And the gaps: a moved clip is another measurement too.
            .chain(std::iter::once(u64::MAX))
            .chain(snapshot.gaps.iter().copied())
            .collect();
        let mut probe = match self.timeline_lengths.get(&snapshot.id) {
            Some(probe) if probe.videos == videos => probe.clone(),
            _ => DurationProbe {
                videos,
                done: false,
                seconds: 0.0,
                joins: Vec::new(),
                spans: Vec::new(),
                sources: Vec::new(),
            },
        };

        if !probe.done {
            let videos = std::iter::once(snapshot.video)
                .chain(snapshot.more_video.iter().map(|(asset, _)| *asset))
                .filter(|asset| *asset != disccraft_project::NO_VIDEO.0);
            for asset in videos.collect::<Vec<u64>>() {
                let params = json!({ "asset": asset, "wait": false });
                let answer = self.run_query_quiet("asset.probe", params);
                if crate::project_panel::is_pending(answer.as_ref()) {
                    return None;
                }
                // M6.1367: nor while an MPEG-2 video's GOPs are read on a thread of their own (M6.668: its clips are as long
                // as they say): asked again when they are.
                let file = (self.session.project.assets).get(&disccraft_project::AssetId(asset));
                if file.is_some_and(|file| disccraft_build::reading_groups(&file.media_file())) {
                    return None;
                }
            }
            // M6.1788: nor, for the engine's measure of several clips, while an audio track's file is being opened: the
            // title's length goes to the end of its sound (the window's thread opened the file for that).
            if self.clip_files_pending(TimelineId(snapshot.id)) {
                return None;
            }
            probe.done = true;
            // M6.579: an empty timeline has no length until a video is put on it.
            if snapshot.video == disccraft_project::NO_VIDEO.0 {
            } else if snapshot.more_video.is_empty()
                && snapshot.trims.is_empty()
                && snapshot.gaps.iter().all(|gap| *gap == 0)
            {
                if let Some(value) = self.run_query("asset.probe", json!({"asset": snapshot.video}))
                    && let Some(seconds) = value.get("seconds").and_then(Value::as_f64)
                    && seconds.is_finite()
                    && seconds > 0.0
                {
                    probe.seconds = seconds;
                }
            } else if let Some(value) =
                self.run_query("timeline.clips", json!({"timeline": snapshot.id}))
            {
                // Several clips: the engine adds their lengths up (frame-exact for MPEG-2 streams).
                let seconds =
                    |field: Option<&Value>| field.and_then(Value::as_i64).map(ticks_to_seconds);
                probe.seconds = seconds(value.get("duration")).unwrap_or(0.0);
                probe.spans = value
                    .get("clips")
                    .and_then(Value::as_array)
                    .map(|clips| {
                        clips
                            .iter()
                            .filter_map(|clip| {
                                let start = seconds(clip.get("start"))?;
                                Some((start, start + seconds(clip.get("duration"))?))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                probe.sources = value
                    .get("clips")
                    .and_then(Value::as_array)
                    .map(|clips| {
                        clips
                            .iter()
                            .map(|clip| seconds(clip.get("sourceStart")).unwrap_or(0.0))
                            .collect()
                    })
                    .unwrap_or_default();
                probe.joins = probe
                    .spans
                    .iter()
                    .skip(1)
                    .map(|(start, _)| *start)
                    .collect();
            }
            let _ = self.timeline_lengths.insert(snapshot.id, probe.clone());
        }
        snapshot.joins.clone_from(&probe.joins);
        snapshot.spans.clone_from(&probe.spans);
        snapshot.sources.clone_from(&probe.sources);

        let video = if probe.seconds > 0.0 {
            probe.seconds
        } else {
            fallback_duration(&snapshot.chapters)
        };
        // M6.1344: as in Encore CS6, the timeline goes on to the end of its sound when that is after its video's (black
        // there); the video's clip is then drawn up to its own end. (Not while a sound's length is still being read, nor
        // while the video's cannot be.) M6.1348: and to the end of its subtitles, and 12 frames past a chapter an edit
        // left past those, as the disc's title ([`title_seconds`]).
        let fps = f64::from(snapshot.fps_num) / f64::from(snapshot.fps_den.max(1));
        let ready = probe.seconds > 0.0;
        let sound = sound_only_seconds(&snapshot.tracks, (snapshot.fps_num, snapshot.fps_den))
            .filter(|_| ready && snapshot.tracks.iter().any(|row| !row.subtitle));
        // (The clips' own end: what was measured with them may have counted a sound edited since.)
        let video_end = snapshot.spans.last().map_or(video, |(_, end)| *end);
        // M6.1354: and of a disc's own pictures (a VobSub, a `.sup`), by their times in the file.
        let pictures: Vec<f64> = snapshot
            .tracks
            .iter()
            .filter(|row| row.subtitle)
            .filter_map(|row| self.picture_subtitles_seconds(TimelineId(snapshot.id), row.index))
            .collect();
        let subtitles = snapshot
            .tracks
            .iter()
            .filter(|row| row.subtitle)
            .filter_map(|row| row.cues.as_ref())
            .flat_map(|cues| cues.iter().map(|cue| cue.end))
            .chain(pictures);
        let chapters = snapshot.chapters.iter().skip(1).map(|chapter| chapter.time);
        // M6.1605: the video goes on in the black kept after the last clip (drawn on its end: [`clip_spans_of`]).
        let kept = kept_black_seconds(snapshot);
        let end = if ready {
            title_seconds((video_end + kept, sound), subtitles, chapters, fps)
        } else {
            video_end
        };
        if end > video_end + 0.5 / fps.max(1.0) {
            if snapshot.spans.is_empty() {
                snapshot.spans = vec![(0.0, video_end)];
                snapshot.sources = vec![0.0];
            }
            Some(end)
        } else {
            Some(video_end)
        }
    }

    /// Requests from the menus and shortcuts: View ▸ Zoom In / Zoom Out (about the playhead), Fit in Window, add a
    /// chapter point at the playhead, and delete the selected chapter point.
    fn timeline_requests(
        &mut self,
        id: TimelineId,
        interaction: &mut TimelineInteraction,
        view: &mut craft_timeline::View,
        duration: f64,
    ) {
        let width = (view.width).max(1.0);
        let playhead_x = view.left + ((interaction.playhead - view.scroll) * view.pps) as f32;
        match self.view_request.take() {
            // M6.1742: a step for each press (one after another, as when pressed in passes of their own).
            Some(ViewRequest::Zoom(steps)) => {
                let factor = if steps > 0 { 1.25 } else { 1.0 / 1.25 };
                let most = u32::try_from(crate::panel_keys::MOST_PRESSES).unwrap_or(1);
                for _ in 0..steps.unsigned_abs().min(most) {
                    view.zoom_about(factor, interaction.playhead, playhead_x, width, duration);
                }
            }
            Some(ViewRequest::Fit) => view.fit_pending = true,
            Some(ViewRequest::AddChapterPoint) => {
                self.add_chapter_at_playhead(id, interaction.playhead, duration);
            }
            Some(ViewRequest::Clear) => {
                // A chosen clip is cleared (its place left empty); else the chosen subtitle clip (M6.1221: Encore's
                // Clear with a subtitle clip selected, which the Properties panel shows); else the chosen chapter
                // point (the first cannot be removed). M6.1352: several clips chosen together go together (Encore's
                // Clear Timeline Objects).
                let picks = self.chosen_clips(id);
                if self.several_in(id, &picks) {
                    self.clear_clips(id, &picks);
                } else if let Some((_, pick)) =
                    self.clip_selection.filter(|(timeline, _)| *timeline == id)
                {
                    self.clip_selection = None;
                    self.clear_clip(id, pick);
                } else if let Some((_, track, cue)) =
                    self.cue_focus.filter(|(timeline, _, _)| *timeline == id)
                {
                    self.cue_focus = None;
                    self.clear_cue(id, track, cue);
                } else if let Some(index) = interaction.selected.filter(|index| *index > 0) {
                    let _ = self.run_command(
                        "timeline.removeChapter",
                        json!({"timeline": id.0, "chapter": index}),
                    );
                    interaction.selected = None;
                    interaction.drag = None;
                }
            }
            other => self.view_request = other,
        }
    }

    /// Adds a chapter point at the playhead (kept inside the clip).
    fn add_chapter_at_playhead(&mut self, id: TimelineId, playhead: f64, duration: f64) {
        // M6.1348: none in the black after a chapter left past the end (Encore CS6 greys Add Chapter Point there).
        // M6.1598: nor on a chapter point.
        if !self.chapter_adds_at(id, playhead) {
            return;
        }
        // (M6.1757: 0.4 seconds from the others, `add_chapter_at`.)
        let _ = self.add_chapter_at(id, seconds_to_ticks(playhead.clamp(0.0, duration)));
    }

    /// Encore's timeline and source times in the timeline header (M6.483): hot text that a drag moves a frame a point
    /// and a click lets be typed. The source time is where the playhead is in the video clip under it (none in a
    /// gap); a typed source time goes to that time in the clip's file, within the clip.
    fn header_times(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        snapshot: &TimelineSnapshot,
        id: TimelineId,
        interaction: &mut TimelineInteraction,
        duration: f64,
    ) {
        let painter = ui.painter().clone();
        let at = |x: f32, y: f32| egui::pos2(rect.min.x + x, rect.min.y + y);
        let time_font = egui::FontId::proportional(TIME_TEXT);
        // M6.1406: in its title's frames, shown, typed and dragged, as the commands count them.
        let (tc_num, tc_den) = (snapshot.tc_num, snapshot.tc_den);
        let tc_rate = rate_of(tc_num, tc_den);
        let fps = frames_per_second(tc_num, tc_den).max(1.0);
        let frame_seconds = 1.0 / fps;
        let playhead = interaction.playhead;
        let mut moved_to: Option<f64> = None;
        let mut typed = false;
        match crate::hot_text::hot_timecode(
            ui,
            Id::unique("timeline_time").with(id.0),
            (at(HEADER_TIME_X, 22.0), egui::Align2::LEFT_TOP),
            (tl!("Playhead"), &timecode(playhead, tc_num, tc_den)),
            time_font.clone(),
        ) {
            crate::hot_text::HotChange::Frames(frames) => {
                // `as` is exact for a drag's frames.
                moved_to = Some(playhead + frames as f64 * frame_seconds);
            }
            crate::hot_text::HotChange::Typed(text) => {
                match disccraft_project::parse_time_at(&text, tc_rate) {
                    Ok(time) => {
                        moved_to = Some(ticks_to_seconds(time.0));
                        typed = true;
                    }
                    Err(_) => self.status = not_a_time(&text),
                }
            }
            crate::hot_text::HotChange::None => {}
        }
        // The source time: where the playhead is in the video clip under it (Encore); none in a gap.
        let spans = if snapshot.spans.is_empty() {
            vec![(0.0, duration)]
        } else {
            snapshot.spans.clone()
        };
        let under = spans.iter().enumerate().find(|(index, (start, end))| {
            playhead >= *start
                && (playhead < *end || (*index + 1 == spans.len() && playhead <= *end))
        });
        match under {
            Some((index, (start, end))) => {
                let source = snapshot.sources.get(index).copied().unwrap_or(0.0);
                match crate::hot_text::hot_timecode(
                    ui,
                    Id::unique("timeline_source_time").with(id.0),
                    (at(HEADER_SOURCE_X, 22.0), egui::Align2::LEFT_TOP),
                    (
                        tl!("Source"),
                        &timecode(playhead - start + source, tc_num, tc_den),
                    ),
                    time_font,
                ) {
                    crate::hot_text::HotChange::Frames(frames) => {
                        // `as` is exact for a drag's frames.
                        moved_to = Some(playhead + frames as f64 * frame_seconds);
                    }
                    crate::hot_text::HotChange::Typed(text) => {
                        match disccraft_project::parse_time_at(&text, tc_rate) {
                            // A time in the clip's file: there in the timeline, within the clip.
                            Ok(time) => {
                                moved_to = Some(
                                    (start + ticks_to_seconds(time.0) - source).clamp(*start, *end),
                                );
                            }
                            Err(_) => self.status = not_a_time(&text),
                        }
                    }
                    crate::hot_text::HotChange::None => {}
                }
            }
            None => {
                painter.text(
                    at(HEADER_SOURCE_X, 22.0),
                    egui::Align2::LEFT_TOP,
                    no_timecode(tc_num, tc_den),
                    time_font,
                    craft_timeline::style::TEXT_DIM.get(),
                );
            }
        }
        // M6.1749: past the end too, as in Encore CS6 (docs/encore-behavior.md 9.162; it was kept to the end): as far as →
        // goes, a time typed a frame further.
        if let Some(seconds) = moved_to {
            let far = crate::monitor_controls::furthest(duration.max(0.0), (tc_num, tc_den));
            let far = if typed {
                crate::monitor_controls::typed_furthest(far, fps)
            } else {
                far
            };
            interaction.playhead = seconds.clamp(0.0, far);
        }
    }

    /// The tools at the bottom right of the header (`rect`, painted with `painter`): the display settings, then adding a
    /// chapter point at the playhead.
    fn header_tools(
        &mut self,
        ui: &mut Ui,
        painter: &egui::Painter,
        rect: Rect,
        id: TimelineId,
        interaction: &TimelineInteraction,
        duration: f64,
    ) {
        let at = |x: f32, y: f32| egui::pos2(rect.min.x + x, rect.min.y + y);
        let tools = [
            (
                crate::icons::Icon::Wrench,
                "settings",
                tl!("Timeline Display Settings"),
            ),
            // M6.1489 (docs/encore-behavior.md 9.125): Encore's tip.
            (crate::icons::Icon::Marker, "marker", tl!("Add Chapter")),
        ];
        let mut x = HEADER_WIDTH - 2.0 * HEADER_TOOL - 6.0;
        for (icon, key, tip) in tools {
            let button = Rect::from_min_size(
                at(x, RULER_HEIGHT - HEADER_TOOL - 3.0),
                egui::vec2(HEADER_TOOL, HEADER_TOOL),
            );
            // M6.1598: Add Chapter is grey where Add Chapter Point adds none (on a chapter point, on a timeline of 99, in
            // the black after a chapter left past the end), as Encore CS6's (docs/encore-behavior.md 9.141).
            let enabled = key != "marker" || self.chapter_adds_at(id, interaction.playhead);
            let sense = if enabled {
                egui::Sense::click()
            } else {
                egui::Sense::hover()
            };
            let response = ui
                .interact(button, Id::unique(("timeline_tool", key)).with(id.0), sense)
                .named(tip, (enabled, false))
                .tip(tip);
            let hovered = enabled && response.hovered();
            if hovered {
                crate::theme::hover_box(painter, button);
            }
            crate::icons::paint(
                painter,
                button.shrink(4.0),
                icon,
                if hovered {
                    crate::theme::HOVER_ICON.get()
                } else if enabled {
                    craft_timeline::style::TEXT_DIM.get()
                } else {
                    ui.visuals().weak_text_color().gamma_multiply(0.6)
                },
            );
            if key == "marker" && enabled && response.clicked() {
                self.add_chapter_at_playhead(id, interaction.playhead, duration);
            }
            if key == "settings" {
                crate::widgets::popup_menu(ui, &response, tl!("Timeline"), |ui| {
                    let shown = self.show_chapter_names;
                    if ui.menu_check(shown, tl!("Show Chapter Names")).clicked() {
                        self.show_chapter_names = !shown;
                    }
                });
            }
            x += HEADER_TOOL + 2.0;
        }
    }

    /// The header column: the current time ("Timeline:" and, inside the clip, "Source:") with the add-chapter-point
    /// button, then a header per row: "Video", and each audio and subtitle track with its language as a list.
    fn track_headers(
        &mut self,
        ui: &mut Ui,
        snapshot: &TimelineSnapshot,
        id: TimelineId,
        height: f32,
        interaction: &mut TimelineInteraction,
        duration: f64,
    ) {
        let (rect, _) =
            ui.allocate_exact_size(egui::vec2(HEADER_WIDTH, height), egui::Sense::hover());
        let painter = ui.painter().clone();
        // Encore's timeline header (M6.483): "Timeline:" and "Source:" with the times under them as hot text (orange,
        // dotted under; drag sideways a frame a point, click to type), and the tools at the bottom right (Encore's
        // add-chapter mark there; DiscCraft's display settings beside it).
        let at = |x: f32, y: f32| egui::pos2(rect.min.x + x, rect.min.y + y);
        painter.rect_filled(
            Rect::from_min_max(rect.min, at(HEADER_WIDTH, RULER_HEIGHT)),
            0.0,
            craft_timeline::style::TL_BG,
        );
        let label_font = egui::FontId::proportional(LABEL_TEXT);
        for (x, label) in [
            (HEADER_TIME_X, tl!("Timeline:")),
            (HEADER_SOURCE_X, tl!("Source timecode:")),
        ] {
            painter.text(
                at(x, 6.0),
                egui::Align2::LEFT_TOP,
                label,
                label_font.clone(),
                craft_timeline::style::TEXT.get(),
            );
        }
        self.header_times(ui, rect, snapshot, id, interaction, duration);

        self.header_tools(ui, &painter, rect, id, interaction, duration);

        // Track headers as Encore draws them (M6.474): a small box at the left with the track's mark (the video's
        // eye, an audio track's speaker, a subtitle track's eye), the name after it, and the language list.
        let video = Rect::from_min_max(
            at(0.0, VIDEO_TOP),
            at(HEADER_WIDTH, VIDEO_TOP + VIDEO_HEIGHT),
        );
        // Encore's video track is the only one in its rows, so it is always the chosen one.
        header_row(&painter, video, tl!("Video"), true);
        // M6.1352: its right-click menu has Encore's one item, Select All in Track.
        let video_name = ui
            .interact(
                Rect::from_min_max(
                    egui::pos2(mark_box(video).max.x, video.min.y),
                    egui::pos2(video.max.x - STEP_ARROW_SIZE.x * 2.0, video.max.y),
                ),
                Id::unique("track_header").with((id.0, "video")),
                egui::Sense::click(),
            )
            .named(tl!("Video"), (true, true));
        self.select_all_on_double_click(&video_name, id, TrackOf::Video);
        crate::widgets::context_menu(ui, &video_name, tl!("Video"), |ui| {
            self.select_all_in_track_item(ui, id, TrackOf::Video);
        });
        // Encore's video eye shows the track is seen; clicking it changes nothing (measured), so it is only drawn.
        let eye = mark_box(video);
        paint_mark_box(&painter, eye, false);
        crate::icons::paint(
            &painter,
            mark_icon(eye),
            crate::icons::Icon::Eye,
            craft_timeline::style::ICON_ACTIVE.get(),
        );
        // Encore's ◂ ▸ (Previous Clip / Next Clip) at the right of every track header.
        let spans: Vec<(f64, f64)> = if snapshot.video == disccraft_project::NO_VIDEO.0 {
            Vec::new()
        } else if snapshot.spans.is_empty() {
            vec![(0.0, duration)]
        } else {
            snapshot.spans.clone()
        };
        let reach = step_reach(&spans, interaction.playhead);
        if let Some(forward) = step_arrows(ui, &painter, video, (id.0, 0, 0), reach)
            && let Some((time, clip)) = clip_step(&spans, interaction.playhead, forward)
        {
            interaction.playhead = time;
            match clip {
                Some(clip) => self.pick_clip(id.0, ClipPick::Video(clip)),
                None => self.let_go_of_clips(id),
            }
        }

        for (track, (top, row_h)) in snapshot
            .tracks
            .iter()
            .zip(track_rows_geometry(&snapshot.tracks))
        {
            let row = Rect::from_min_max(at(0.0, top), at(HEADER_WIDTH, top + row_h));
            // M6.1323: a click on the header chooses the track (Encore: one audio and one subtitle track at a time;
            // Timeline ▸ Bring Tracks Into View and Remove Audio / Subtitle Track go to it): on its name, between the
            // box and the language list, which do their own.
            let chosen = self.chosen_track(id, track.subtitle) == Some(track.index);
            let name_area = Rect::from_min_max(
                egui::pos2(mark_box(row).max.x, row.min.y),
                egui::pos2(language_list_left(row).max(row.min.x), row.max.y),
            );
            let pick = ui
                .interact(
                    name_area,
                    Id::unique("track_header").with((id.0, track.subtitle, track.index)),
                    egui::Sense::click(),
                )
                .named(&track.label, (true, chosen));
            if pick.clicked() || pick.secondary_clicked() {
                // M6.1335: a right-click chooses the track too (Encore), and its menu acts on it.
                self.choose_track(id, track.subtitle, track.index);
            }
            self.select_all_on_double_click(&pick, id, TrackOf::of_row(track));
            if track.subtitle {
                crate::widgets::context_menu(ui, &pick, &track.label, |ui| {
                    self.subtitle_track_items(ui, (id, track.index));
                    ui.divider();
                    self.select_all_in_track_item(ui, id, TrackOf::Subtitle(track.index));
                });
            } else {
                crate::widgets::context_menu(ui, &pick, &track.label, |ui| {
                    self.audio_header_menu(ui, id, track.index);
                });
            }
            header_row(&painter, row, &track.label, chosen);
            gap_warning(ui, &painter, row, (id, track));
            let mark = mark_box(row);
            if !track.subtitle {
                // The speaker marks the audio track heard in the monitor (Encore: the box at the left of an audio
                // track's header; a new track takes it).
                let heard = self.heard_audio(id) == Some(track.index);
                let response = ui
                    .interact(
                        mark,
                        Id::unique("audio_heard").with((id.0, track.index)),
                        egui::Sense::click(),
                    )
                    .named(tl!("Hear This Track in Monitor"), (true, heard))
                    .tip(tl!("Hear This Track in Monitor"));
                paint_mark_box(&painter, mark, response.hovered());
                paint_speaker(
                    &painter,
                    mark_icon(mark).shrink(1.0),
                    if heard {
                        craft_timeline::style::ICON_ACTIVE.get()
                    } else {
                        craft_timeline::style::TEXT_DIM.get()
                    },
                    heard,
                );
                if response.clicked() {
                    // Encore: the speaker also chooses the track.
                    self.set_heard_audio(id, track.index);
                    self.choose_track(id, false, track.index);
                }
            }
            if track.subtitle {
                // The eye shows the track's subtitles in the monitor (Encore: one track or none).
                let shown = self.shown_subtitle(id) == Some(track.index);
                let response = ui
                    .interact(
                        mark,
                        Id::unique("subtitle_shown").with((id.0, track.index)),
                        egui::Sense::click(),
                    )
                    .named(tl!("Show Subtitles in Monitor"), (true, shown))
                    .tip(tl!("Show Subtitles in Monitor"));
                paint_mark_box(&painter, mark, response.hovered());
                crate::icons::paint(
                    &painter,
                    mark_icon(mark),
                    if shown {
                        crate::icons::Icon::Eye
                    } else {
                        crate::icons::Icon::EyeOff
                    },
                    if shown {
                        craft_timeline::style::ICON_ACTIVE.get()
                    } else {
                        craft_timeline::style::TEXT_DIM.get()
                    },
                );
                if response.clicked() {
                    // Encore: the eye also chooses the track.
                    self.toggle_shown_subtitle(id, track.index);
                    self.choose_track(id, true, track.index);
                }
            }
            let reach = step_reach(&track_step_spans(track, duration), interaction.playhead);
            if let Some(forward) = step_arrows(
                ui,
                &painter,
                row,
                (id.0, 1 + u8::from(track.subtitle), track.index),
                reach,
            ) {
                self.step_track_clip(id, track, interaction, duration, forward);
            }
            // The language list, left of the ◂ ▸ (Encore's place).
            let combo = Rect::from_min_size(
                egui::pos2(language_list_left(row), row.center().y - 10.0),
                LANGUAGE_LIST,
            );
            // An audio track without a language of its own gets the disc's, else the display language.
            let fallback = if track.subtitle {
                String::new()
            } else {
                self.session
                    .project
                    .settings
                    .audio_language
                    .clone()
                    .unwrap_or_else(|| crate::i18n::current().code().to_owned())
            };
            if let Some(language) = language_list(ui, combo, id, track, &fallback) {
                let kind = if track.subtitle { "subtitle" } else { "audio" };
                let _ = self.run_command(
                    "timeline.setTrackLanguage",
                    json!({"timeline": id.0, "kind": kind, "track": track.index, "language": language}),
                );
            }
        }
    }

    /// Right-click menu of the timeline canvas: add a chapter point at the clicked time, delete the chapter point
    /// under the pointer, or add chapter points at an interval.
    fn timeline_context_menu(
        &mut self,
        ui: &mut Ui,
        frame: &TimelineFrame<'_>,
        response: &Response,
        id: TimelineId,
        interaction: &mut TimelineInteraction,
    ) {
        let key = timeline_key("timeline_context", id.0);
        if response.secondary_clicked()
            && let Some(point) = response.interact_pointer_pos()
        {
            let time = x_to_time(point.x, frame.origin_x, frame.zoom).clamp(0.0, frame.duration);
            let markers_x: Vec<f32> = frame
                .snapshot
                .chapters
                .iter()
                .map(|chapter| time_to_x(chapter.time, frame.origin_x, frame.zoom))
                .collect();
            let hit = hit_marker(&markers_x, point.x, HIT_TOLERANCE);
            ui.data_mut(|data| data.insert_temp(key, (time, hit)));
            // The audio track's row and the clip that were clicked, for the audio clip items.
            let row = audio_row_at(frame, point);
            let clip = audio_clip_at(frame, point).map(|(_, clip)| clip);
            ui.data_mut(|data| data.insert_temp(audio_context_key(id.0), (row, clip)));
            // M6.1221: and the subtitle clip, for its Clear.
            let cue = cue_at_point(frame, point);
            ui.data_mut(|data| data.insert_temp(cue_context_key(id.0), cue));
            // M6.1354: and a subtitle track where it has no clip, for Encore's menu of the track (which it chooses,
            // as a right-click on its header does).
            let empty_subtitles = subtitle_row_at(frame, point).filter(|_| cue.is_none());
            if let Some(track) = empty_subtitles {
                self.choose_track(id, true, track);
            }
            ui.data_mut(|data| data.insert_temp(subtitle_row_key(id.0), empty_subtitles));
            // M6.1352: as in Encore, a right-click on a clip that is not chosen chooses it alone; on one of several
            // chosen, the menu is theirs.
            let pick = clip_at(frame, point)
                .map(|(pick, _)| pick)
                .or_else(|| cue.map(|(track, cue)| ClipPick::Cue(track, cue)));
            let chosen = self.chosen_clips(id);
            let group = pick.is_some_and(|pick| chosen.len() > 1 && chosen.contains(&pick));
            if let Some(pick) = pick.filter(|_| !group) {
                self.choose_clips(id, vec![pick]);
            }
            ui.data_mut(|data| data.insert_temp(group_context_key(id.0), group));
            ui.data_mut(|data| data.insert_temp(video_context_key(id.0), VideoRows::AtItsTime));
        } else if crate::widgets::menu_key(response) {
            // M6.1181: from the keyboard, the menu at the playhead, of the chosen chapter point (and subtitle clip).
            // M6.1487: and of the clip chosen alone: a sound clip's menu is its track's, and Clear Video Clip and Ripple
            // Delete take the video clip chosen (before, the keys had no sound clip's rows, and those two took the clip
            // under the playhead). M6.1520: with a sound clip chosen alone, those two are grey (they took the video
            // clip under the playhead, which may be far from the sound clip: the mouse's take the one under it).
            let time = frame.playhead.clamp(0.0, frame.duration);
            ui.data_mut(|data| data.insert_temp(key, (time, frame.selected)));
            let chosen = self.chosen_clips(id);
            let (audio, video) = match chosen.as_slice() {
                [ClipPick::Audio(track, clip)] => ((Some(*track), Some(*clip)), VideoRows::Grey),
                [ClipPick::Video(clip)] => ((None, None), VideoRows::Chosen(*clip)),
                _ => ((None, None), VideoRows::AtItsTime),
            };
            ui.data_mut(|data| data.insert_temp(audio_context_key(id.0), audio));
            ui.data_mut(|data| data.insert_temp(video_context_key(id.0), video));
            ui.data_mut(|data| data.insert_temp(cue_context_key(id.0), frame.chosen_cue));
            let no_row: Option<usize> = None;
            ui.data_mut(|data| data.insert_temp(subtitle_row_key(id.0), no_row));
            let group = self.chosen_clips(id).len() > 1;
            ui.data_mut(|data| data.insert_temp(group_context_key(id.0), group));
        }

        let Some((time, hit)) = ui.data(|data| data.get_temp::<(f64, Option<usize>)>(key)) else {
            return;
        };
        let duration = frame.duration;
        // The clip under the pointer (Encore: Clear on a clip); from the keyboard the one chosen (M6.1520: none with a
        // sound clip chosen alone).
        let video_rows = ui
            .data(|data| data.get_temp::<VideoRows>(video_context_key(id.0)))
            .unwrap_or(VideoRows::AtItsTime);
        let video_clip = match video_rows {
            VideoRows::Chosen(clip) => Some(clip),
            VideoRows::AtItsTime => Some(
                frame
                    .snapshot
                    .joins
                    .iter()
                    .filter(|join| **join <= time)
                    .count(),
            ),
            VideoRows::Grey => None,
        };
        let (audio_row, audio_clip) = ui
            .data(|data| data.get_temp::<(Option<usize>, Option<usize>)>(audio_context_key(id.0)))
            .unwrap_or((None, None));
        let cue_clip = ui
            .data(|data| data.get_temp::<Option<(usize, usize)>>(cue_context_key(id.0)))
            .flatten();
        let group = ui
            .data(|data| data.get_temp::<bool>(group_context_key(id.0)))
            .unwrap_or(false);
        let empty_subtitles = ui
            .data(|data| data.get_temp::<Option<usize>>(subtitle_row_key(id.0)))
            .flatten();
        crate::widgets::context_menu(ui, response, tl!("Timeline"), |ui| {
            // M6.1352: on one of several clips chosen together, Encore's menu of a clip, for all of them.
            if group {
                self.several_clips_menu(ui, id, cue_clip.map(|(track, _)| track));
                return;
            }
            // M6.1303: on a subtitle clip, Encore's menu of a subtitle clip, and nothing else.
            if let Some((track, cue)) = cue_clip {
                self.subtitle_clip_menu(ui, (id, track, cue));
                return;
            }
            // M6.1354: where a subtitle track has no clip, Encore's menu of the track.
            if let Some(track) = empty_subtitles {
                self.empty_subtitles_menu(ui, (id, track));
                return;
            }
            // On an audio track's row (M6.269): another clip of a sound file at this time, and Clear on a clip.
            if let Some(track) = audio_row {
                let sounds: Vec<(u64, String)> = self
                    .session
                    .project
                    .assets
                    .values()
                    .filter(|asset| asset.kind == disccraft_project::AssetKind::Audio)
                    .map(|asset| (asset.id.0, asset.name.clone()))
                    .collect();
                crate::widgets::submenu(ui, tl!("Add Audio Clip Here"), |ui| {
                    if sounds.is_empty() {
                        let _ = ui.menu_item_enabled(false, tl!("(no audio assets)"));
                    }
                    for (asset, name) in &sounds {
                        if ui.menu_item(name).clicked() {
                            let _ = self.run_command(
                                "timeline.addAudioClip",
                                json!({
                                    "timeline": id.0,
                                    "track": track,
                                    "asset": asset,
                                    "time": seconds_to_ticks(time),
                                }),
                            );
                        }
                    }
                });
                // (M6.1357: the track's only clip too; the track stays, empty, as in Encore CS6.)
                if let Some(clip) = audio_clip
                    && ui.menu_item(tl!("Clear Audio Clip")).clicked()
                {
                    let _ = self.run_command(
                        "timeline.removeAudioClip",
                        json!({"timeline": id.0, "track": track, "clip": clip}),
                    );
                }
                // Which sound stream of its file the track plays (M6.418), when the file has several (an MKV's
                // languages, a camcorder's second stereo pair).
                let played = self
                    .session
                    .project
                    .timeline(id)
                    .and_then(|timeline| timeline.audio.get(track))
                    .map(|track| (track.asset, track.stream as usize));
                if let Some((asset, current)) = played {
                    let streams =
                        disccraft_engine::audio_stream_count(&self.session.project, asset);
                    if streams > 1 {
                        crate::widgets::submenu(ui, tl!("Sound Stream"), |ui| {
                            for stream in 0..streams {
                                let label = tlf!("Stream {n}", n = stream + 1);
                                if ui.menu_check(stream == current, label).clicked() {
                                    let _ = self.run_command(
                                        "timeline.setAudioStream",
                                        json!({"timeline": id.0, "track": track, "stream": stream}),
                                    );
                                }
                            }
                        });
                    }
                }
                let _ = ui.divider();
            }
            // M6.1357: the only clip too, as in Encore CS6 (the video track is left empty).
            let has_video = self
                .session
                .project
                .timeline(id)
                .is_some_and(|found| !found.is_empty());
            if has_video {
                // Encore: Clear leaves the clip's place empty; Ripple Delete closes it up.
                if ui
                    .menu_item_enabled(video_clip.is_some(), tl!("Clear Video Clip"))
                    .clicked()
                    && let Some(clip) = video_clip
                {
                    let _ = self.run_command(
                        "timeline.removeVideo",
                        json!({"timeline": id.0, "clip": clip, "ripple": false}),
                    );
                }
                if ui
                    .menu_item_enabled(video_clip.is_some(), tl!("Ripple Delete"))
                    .tip(tl!(
                        "Removes the clip and moves the clips after it up into its place"
                    ))
                    .clicked()
                    && let Some(clip) = video_clip
                {
                    let _ = self.run_command(
                        "timeline.removeVideo",
                        json!({"timeline": id.0, "clip": clip, "ripple": true}),
                    );
                }
                let _ = ui.divider();
            }
            // M6.1348: not in the black after a chapter left past the end, as in Encore CS6. M6.1487: nor on a chapter
            // point (a marker right-clicked, from the keys the point chosen or one at the playhead: the first is at
            // the start), as in Encore CS6 (docs/encore-behavior.md 6.3): before, it added another point a little way
            // off the marker, and at the start told "invalid project: chapter time must be positive".
            let snapshot = &frame.snapshot;
            let half = 0.5 / frames_per_second(snapshot.tc_num, snapshot.tc_den).max(1.0);
            let on_point = hit.is_some()
                || (snapshot.chapters.iter()).any(|chapter| (chapter.time - time).abs() < half);
            let fits = !on_point && self.chapter_fits(id, time);
            if ui
                .menu_item_enabled(fits, tl!("Add Chapter Point Here"))
                .clicked()
            {
                // (M6.1757: 0.4 seconds from the others, `add_chapter_at`.)
                let _ = self.add_chapter_at(id, seconds_to_ticks(time));
            }
            // The first chapter point cannot be removed.
            let removable = hit.filter(|index| *index > 0);
            if ui
                .menu_item_enabled(removable.is_some(), tl!("Delete Chapter Point"))
                .clicked()
                && let Some(index) = removable
            {
                let _ = self.run_command(
                    "timeline.removeChapter",
                    json!({"timeline": id.0, "chapter": index}),
                );
            }
            // Encore: その時刻を含むチャプターのポスターフレームにする。空きには絵がない（M6.1323）。
            let containing = frame
                .snapshot
                .chapters
                .iter()
                .rposition(|chapter| chapter.time <= time)
                .filter(|_| {
                    !(in_a_gap(&frame.snapshot.spans, time)
                        || after_the_video(&frame.snapshot.spans, frame.duration, time))
                });
            if ui
                .menu_item_enabled(containing.is_some(), tl!("Set Poster Frame"))
                .clicked()
                && let Some(index) = containing
            {
                let _ = self.run_command(
                    "timeline.setPosterFrame",
                    json!({"timeline": id.0, "chapter": index, "time": seconds_to_ticks(time)}),
                );
            }
            if ui
                .menu_item(tl!("Add Chapter Points at Interval…"))
                .clicked()
            {
                self.chapter_interval = Some(crate::context_menus::ChapterInterval {
                    timeline: id,
                    minutes: 5.0,
                    duration,
                });
            }
            ui.divider();
            if crate::actions::menu_check(
                ui,
                crate::actions::Action::ShowChapterNames,
                self.show_chapter_names,
            ) {
                self.show_chapter_names = !self.show_chapter_names;
            }
            ui.divider();
            if ui.menu_item(tl!("Preview from Here")).clicked() {
                // 再生ヘッドはこのフレームの終わりに `interaction` から書き戻されるので、そちらも動かす。
                interaction.playhead = time;
                set_playhead_seconds(ui.ctx(), id, time);
                if !self.is_playing() {
                    self.toggle_playback(ui.ctx());
                }
            }
        });
    }

    /// The right-click menu of a subtitle clip (`clip`: its timeline, track and place among the track's clips), in
    /// Encore's order (M6.1303, docs/encore-subtitles.md 6.): Cut, Copy, Paste, Clear, Ripple Delete, Update Markers from
    /// Source (greyed out), Add Subtitle Track, Delete Subtitle Track, Import Subtitles ▸, Export Subtitles ▸ and Fix
    /// Gaps. Encore greys Cut, Copy and Paste out for a subtitle clip; DiscCraft keeps them (the user's decision of
    /// 2026-12-17). Fix Gaps (M6.1354, Encore's: on a Blu-ray title whose frame is not 720x480, every gap of the track
    /// shorter than 5 frames is widened; grey where none is, as on a DVD). The clip items act on the clip
    /// under the pointer (Paste on its track, at the playhead), the others as the Timeline menu's do. (M6.1221 and
    /// M6.1230 had Cut / Copy / Clear / Ripple Delete Subtitle Clip above the timeline's own items.)
    fn subtitle_clip_menu(&mut self, ui: &mut Ui, clip: (TimelineId, usize, usize)) {
        use crate::actions::{Action, menu_item};
        let (id, track, cue) = clip;
        if menu_item(ui, Action::Cut, true) {
            self.cut_subtitle_clip(ui.ctx(), clip);
        }
        if menu_item(ui, Action::Copy, true) {
            let _ = self.copy_subtitle_clip(ui.ctx(), clip);
        }
        if menu_item(ui, Action::Paste, self.cue_clipboard.is_some()) {
            self.paste_subtitle_clip_on(ui.ctx(), (id, track));
        }
        if menu_item(ui, Action::Clear, true) {
            if self.cue_focus == Some(clip) {
                self.cue_focus = None;
            }
            self.clear_cue(id, track, cue);
        }
        if menu_item(ui, Action::RippleDelete, true) {
            self.ripple_delete_subtitle_clip(clip);
        }
        let _ = menu_item(ui, Action::UpdateMarkersFromSource, false);
        self.subtitle_track_items(ui, (id, track));
    }

    /// M6.1354: the right-click menu of a subtitle track where it has no clip, in Encore's order: Paste (on the track, at
    /// the playhead; Encore greys it out, DiscCraft keeps it as on a clip, docs/encore-behavior.md 10), Add Subtitle
    /// Track, Delete Subtitle Track, Import Subtitles ▸, Export Subtitles ▸ and Fix Gaps.
    fn empty_subtitles_menu(&mut self, ui: &mut Ui, (id, track): (TimelineId, usize)) {
        use crate::actions::{Action, menu_item};
        // M6.1522: grey on a track of a disc's subtitle pictures, which takes no clip.
        let paste = self.cue_clipboard.is_some() && self.picture_track_path(id, track).is_none();
        if menu_item(ui, Action::Paste, paste) {
            self.paste_subtitle_clip_on(ui.ctx(), (id, track));
        }
        self.subtitle_track_items(ui, (id, track));
    }

    /// M6.1352: the right-click menu of one of several clips chosen together, as Encore's menu of a clip: Cut, Copy,
    /// Paste (greyed out: as in Encore, nothing copied of several clips is pasted), Clear, Ripple Delete and Update
    /// Markers from Source (greyed out). Cut takes them away as Clear does, Copy keeps nothing (Encore's leave Paste
    /// greyed out). M6.1354: on a subtitle clip (of subtitle track `subtitles`), the items of its track after them, as
    /// Encore's (Fix Gaps fixes the whole track, whichever clips are chosen).
    fn several_clips_menu(&mut self, ui: &mut Ui, id: TimelineId, subtitles: Option<usize>) {
        use crate::actions::{Action, menu_item};
        let picks = self.chosen_clips(id);
        // Greyed out for subtitle clips alone, as Encore's are.
        let cut = crate::timeline_picks::cut_takes(&picks);
        if menu_item(ui, Action::Cut, cut) {
            self.clear_clips(id, &picks);
        }
        // Nothing of several clips is kept for Paste.
        let _ = menu_item(ui, Action::Copy, cut);
        let _ = menu_item(ui, Action::Paste, false);
        if menu_item(ui, Action::Clear, true) {
            self.clear_clips(id, &picks);
        }
        if menu_item(ui, Action::RippleDelete, true) {
            self.ripple_delete_clips(id, &picks);
        }
        let _ = menu_item(ui, Action::UpdateMarkersFromSource, false);
        if let Some(track) = subtitles {
            self.subtitle_track_items(ui, (id, track));
        }
    }

    /// M6.1335: the right-click menu of an audio track's header, as Encore's (Add Audio Track, Remove Audio Track: the
    /// track right-clicked, which the click chose), and (M6.1352) Select All in Track after a line.
    fn audio_header_menu(&mut self, ui: &mut Ui, id: TimelineId, track: usize) {
        use crate::actions::{Action, menu_item};
        for action in [Action::AddAudioTrack, Action::RemoveAudioTrack] {
            if menu_item(ui, action, true) {
                self.run_action(ui, action);
            }
        }
        ui.divider();
        self.select_all_in_track_item(ui, id, TrackOf::Audio(track));
    }

    /// M6.1352: Encore's Select All in Track, the last item of a track header's right-click menu (the video header's only
    /// one): every clip of the track is chosen, and no other. Greyed out on a track with no clip, as Encore's is.
    fn select_all_in_track_item(&mut self, ui: &mut Ui, id: TimelineId, track: TrackOf) {
        let picks = self.track_picks(id, track);
        if ui
            .menu_item_enabled(!picks.is_empty(), tl!("Select All in Track"))
            .clicked()
        {
            self.choose_clips(id, picks);
        }
    }

    /// M6.1352: a double click on a track header's name chooses the track's clips (Encore's Select All in Track).
    fn select_all_on_double_click(&mut self, name: &Response, id: TimelineId, track: TrackOf) {
        if name.double_clicked() {
            let picks = self.track_picks(id, track);
            self.choose_clips(id, picks);
        }
    }

    /// M6.1352: the clips of `track` of timeline `id`, in their order on it.
    pub(crate) fn track_picks(&mut self, id: TimelineId, track: TrackOf) -> Vec<ClipPick> {
        match track {
            TrackOf::Video => {
                let clips = self
                    .session
                    .project
                    .timeline(id)
                    .map_or(0, |timeline| timeline.videos().len());
                (0..clips).map(ClipPick::Video).collect()
            }
            TrackOf::Audio(track) => {
                let Some(found) = self
                    .session
                    .project
                    .timeline(id)
                    .and_then(|timeline| timeline.audio.get(track))
                else {
                    return Vec::new();
                };
                let mut clips: Vec<(u32, usize)> = (0..=found.more.len())
                    .filter_map(|number| Some((found.clip(number)?.start, number)))
                    .collect();
                clips.sort_unstable();
                clips
                    .into_iter()
                    .map(|(_, number)| ClipPick::Audio(track, number))
                    .collect()
            }
            TrackOf::Subtitle(track) => {
                let cues = self.track_cues(id, track).len();
                (0..cues).map(|cue| ClipPick::Cue(track, cue)).collect()
            }
        }
    }

    /// The items of a subtitle track: Add Subtitle Track, Delete Subtitle Track, Import Subtitles ▸, Export Subtitles ▸
    /// and Fix Gaps (M6.1354: the track's gaps), the end of a subtitle clip's menu and (M6.1335) the menu of a subtitle
    /// track's header, as Encore's (the header's ends with Select All in Track, M6.1352).
    fn subtitle_track_items(&mut self, ui: &mut Ui, (id, track): (TimelineId, usize)) {
        use crate::actions::{Action, menu_item};
        for action in [Action::AddSubtitleTrack, Action::RemoveSubtitleTrack] {
            if menu_item(ui, action, true) {
                self.run_action(ui, action);
            }
        }
        crate::widgets::submenu(ui, tl!("Import Subtitles"), |ui| {
            if ui.menu_item(tl!("Text Script…")).clicked() {
                self.run_action(ui, Action::ImportSubtitles);
            }
            for action in [Action::ImportFabImageScript, Action::ImportImageScript] {
                if menu_item(ui, action, true) {
                    self.run_action(ui, action);
                }
            }
            ui.divider();
            if menu_item(ui, Action::ImportSourceSubtitles, true) {
                self.run_action(ui, Action::ImportSourceSubtitles);
            }
        });
        let languages: Vec<String> = self
            .session
            .project
            .timeline(id)
            .map(|timeline| {
                let tracks = timeline.subtitles.iter();
                tracks.map(|track| track.language.clone()).collect()
            })
            .unwrap_or_default();
        // M6.1522: a track of a disc's subtitle pictures has no text to export.
        let texts: Vec<bool> = (0..languages.len())
            .map(|index| self.picture_track_path(id, index).is_none())
            .collect();
        crate::widgets::submenu(ui, tl!("Export Subtitles"), |ui| {
            for (index, language) in languages.iter().enumerate() {
                let label = tlf!(
                    "Subtitle {n}: {language}",
                    n = index.saturating_add(1),
                    language = language
                );
                let text = texts.get(index).copied().unwrap_or(true);
                if ui.menu_item_enabled(text, label).clicked() {
                    self.subtitle_export = Some((id, index));
                }
            }
        });
        // M6.1354: Encore's Fix Gaps (docs/encore-behavior.md 9.95): every gap of the track, as Encore's (from a clip's
        // menu too); greyed out when none is less than five frames, as on a title that needs no gap.
        let gaps = self.fix_gaps_params((id, track));
        if ui
            .menu_item_enabled(gaps.is_some(), tl!("Fix Gaps"))
            .clicked()
            && let Some(params) = gaps
            && let Some(done) = self.run_command("subtitle.fixGaps", params)
        {
            // Encore says how it went: every gap fixed, or some left as they are.
            let left = done.get("left").and_then(Value::as_u64).unwrap_or(0);
            self.gaps_told = Some(left == 0);
        }
    }

    /// M6.1354: what `subtitle.fixGaps` is given for subtitle track `track` of timeline `id`; `None` when Fix Gaps is
    /// grey, as in Encore: no gap of the track is less than five frames, or the title needs none (a DVD's, a 720x480
    /// Blu-ray title's).
    pub(crate) fn fix_gaps_params(&mut self, (id, track): (TimelineId, usize)) -> Option<Value> {
        let project = &self.session.project;
        let rate = subtitle_gap_rate(project, project.timeline(id)?)?;
        project.timeline(id)?.subtitles.get(track)?;
        let cues = self.track_cues(id, track);
        (!close_gaps(&cues, Some(rate)).is_empty())
            .then(|| json!({ "timeline": id.0, "track": track }))
    }

    /// A subtitle clip pressed, dragged or let go of in the timeline (Encore: moving a subtitle clip along its
    /// track, or trimming it by an edge): whether the pointer was the subtitle clip's (nothing else then takes it).
    fn handle_cue_drag(
        &mut self,
        ui: &Ui,
        frame: &TimelineFrame<'_>,
        response: &Response,
        interaction: &mut TimelineInteraction,
    ) -> bool {
        let marker_drag = interaction.drag.is_some();
        let pointer = ui.input(|input| input.pointer.interact_pos());
        // A subtitle clip being dragged (Encore: moving a subtitle clip along its track, or trimming it by an edge).
        // On release it goes where the outline is, through `subtitle.setCue` (one undo step).
        let cue_key = timeline_key("cue_drag", frame.snapshot.id);
        if let Some(state) = ui.data(|data| data.get_temp::<CueDragState>(cue_key)) {
            let (track, cue, grip, pressed_x, _) = state;
            let now_x = pointer.map_or(pressed_x, |point| point.x);
            let state = (track, cue, grip, pressed_x, now_x);
            if ui.input(|input| input.pointer.any_released()) {
                ui.data_mut(|data| data.remove::<CueDragState>(cue_key));
                // A press and release without moving is a click (it selects the clip), not a move.
                if (now_x - pressed_x).abs() >= 3.0
                    && let Some((_, _, start, end)) = self.cue_drag_result(frame, state)
                    && let Some(number) = frame
                        .snapshot
                        .tracks
                        .iter()
                        .find(|row| row.subtitle && row.index == track)
                        .and_then(|row| row.cues.as_ref()?.get(cue))
                        .map(|cue| cue.number)
                {
                    let id = TimelineId(frame.snapshot.id);
                    let moved = self.run_track_command(
                        "subtitle.setCue",
                        (id, track),
                        &json!({
                            "cue": number,
                            "start": seconds_to_ticks(start),
                            "end": seconds_to_ticks(end),
                        }),
                    );
                    // M6.1677: moved while it plays, the playback goes on from its new start (Encore).
                    if moved.is_some() && CueGrip::of(grip) == CueGrip::Body {
                        self.moved_while_playing(id, false, Some(start), interaction);
                    }
                }
            } else {
                ui.ctx()
                    .set_cursor_icon(if CueGrip::of(grip) == CueGrip::Body {
                        egui::CursorIcon::Grabbing
                    } else {
                        egui::CursorIcon::ResizeHorizontal
                    });
                ui.data_mut(|data| data.insert_temp(cue_key, state));
                ui.ctx().request_repaint();
            }
            return true;
        }
        if let Some(point) = pointer
            && frame.canvas.contains(point)
            && response.contains_pointer()
            && !marker_drag
            && let Some((track, cue, grip)) = cue_grip_at(frame, point)
            // A chapter point's line runs through the clip: a press on it drags the chapter, as before.
            && (grip != CueGrip::Body
                || hit_marker(
                    &frame
                        .snapshot
                        .chapters
                        .iter()
                        .map(|chapter| time_to_x(chapter.time, frame.origin_x, frame.zoom))
                        .collect::<Vec<f32>>(),
                    point.x,
                    HIT_TOLERANCE,
                )
                .is_none())
        {
            if grip != CueGrip::Body {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            if ui.input(|input| input.pointer.button_pressed(egui::PointerButton::Primary))
                && !ui.input(|input| input.pointer.any_released())
            {
                ui.data_mut(|data| {
                    data.insert_temp(cue_key, (track, cue, grip.code(), point.x, point.x));
                });
                return true;
            }
        }
        false
    }

    /// Handles pointer interaction with the timeline canvas.
    /// A video clip's body being dragged, when it is: true (the input is its).
    fn handle_video_move(
        &mut self,
        ui: &mut Ui,
        frame: &TimelineFrame<'_>,
        pointer: Option<egui::Pos2>,
    ) -> bool {
        // A video clip's body being dragged (Encore: moving a clip along the track). On release the engine puts
        // the clip there, by frames, between its neighbours.
        let move_key = timeline_key("clip_move_drag", frame.snapshot.id);
        if let Some((clip, pressed_x, _)) =
            ui.data(|data| data.get_temp::<(usize, f32, f32)>(move_key))
        {
            let now_x = pointer.map_or(pressed_x, |point| point.x);
            if ui.input(|input| input.pointer.any_released()) {
                ui.data_mut(|data| data.remove::<(usize, f32, f32)>(move_key));
                // A press and release without moving is a click, not a move: it chooses the clip.
                if (now_x - pressed_x).abs() < 3.0 {
                    self.pick_clip(frame.snapshot.id, ClipPick::Video(clip));
                }
                if (now_x - pressed_x).abs() >= 3.0
                    && let Some((start, _)) = clip_spans_of(frame).get(clip).copied()
                {
                    let shift = f64::from(now_x - pressed_x)
                        / (f64::from(BASE_SCALE) * f64::from(frame.zoom));
                    // M6.1358: it snaps as Encore's does ([`snapped_group_shift`]).
                    let shift =
                        self.snapped_shift(frame, &BTreeSet::from([ClipPick::Video(clip)]), shift);
                    let moved = self.run_command(
                        "timeline.moveVideo",
                        json!({
                            "timeline": frame.snapshot.id,
                            "clip": clip,
                            "time": seconds_to_ticks((start + shift).max(0.0)),
                        }),
                    );
                    // M6.1677: moved while it plays, the playback stops (Encore).
                    if moved.is_some() && self.plays_timeline(TimelineId(frame.snapshot.id)) {
                        self.stop_playback();
                    }
                }
            } else {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                ui.data_mut(|data| data.insert_temp(move_key, (clip, pressed_x, now_x)));
                ui.ctx().request_repaint();
            }
            return true;
        }
        false
    }

    fn timeline_handle_input(
        &mut self,
        ui: &mut Ui,
        frame: &TimelineFrame<'_>,
        response: &Response,
        interaction: &mut TimelineInteraction,
    ) {
        // M6.1352: several clips chosen together, Shift+click and the box (Encore).
        if self.handle_several_clips(ui, frame, response, interaction) {
            return;
        }
        let pointer = ui.input(|input| input.pointer.interact_pos());

        // A video clip's edge being dragged (Encore: trimming a clip by its edge). On release the engine moves
        // the in or out point to the nearest GOP start.
        let edge_key = timeline_key("clip_edge_drag", frame.snapshot.id);
        if let Some((clip, out_edge)) = ui.data(|data| data.get_temp::<(usize, bool)>(edge_key)) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            if ui.input(|input| input.pointer.any_released()) {
                ui.data_mut(|data| data.remove::<(usize, bool)>(edge_key));
                if let Some(point) = pointer {
                    let time = x_to_time(point.x, frame.origin_x, frame.zoom).max(0.0);
                    let _ = self.run_command(
                        "timeline.trimVideo",
                        json!({
                            "timeline": frame.snapshot.id,
                            "clip": clip,
                            "edge": if out_edge { "out" } else { "in" },
                            "time": seconds_to_ticks(time),
                        }),
                    );
                }
            }
            return;
        }
        if self.handle_video_move(ui, frame, pointer) {
            return;
        }
        if self.handle_cue_drag(ui, frame, response, interaction) {
            return;
        }
        // An audio clip's edge being dragged (M6.254: trimming its in or out point). On release the engine trims
        // it to the nearest frame.
        let audio_edge_key = timeline_key("audio_edge_drag", frame.snapshot.id);
        if let Some((track, clip, out_edge)) =
            ui.data(|data| data.get_temp::<(usize, usize, bool)>(audio_edge_key))
        {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            if ui.input(|input| input.pointer.any_released()) {
                ui.data_mut(|data| data.remove::<(usize, usize, bool)>(audio_edge_key));
                if let Some(point) = pointer {
                    let time = x_to_time(point.x, frame.origin_x, frame.zoom).max(0.0);
                    let _ = self.run_command(
                        "timeline.trimAudio",
                        json!({
                            "timeline": frame.snapshot.id,
                            "track": track,
                            "clip": clip,
                            "edge": if out_edge { "out" } else { "in" },
                            "time": seconds_to_ticks(time),
                        }),
                    );
                }
            }
            return;
        }
        if let Some(point) = pointer
            && frame.canvas.contains(point)
            && response.contains_pointer()
            && interaction.drag.is_none()
            && let Some(edge) = audio_edge_at(frame, point)
        {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            if ui.input(|input| input.pointer.button_pressed(egui::PointerButton::Primary)) {
                ui.data_mut(|data| data.insert_temp(audio_edge_key, edge));
                return;
            }
        }
        // An audio track's clip being dragged (Encore: moving an audio clip along its track). On release the engine
        // starts its sound at the nearest frame.
        let audio_key = timeline_key("audio_move_drag", frame.snapshot.id);
        if let Some((track, clip, pressed_x, _)) =
            ui.data(|data| data.get_temp::<(usize, usize, f32, f32)>(audio_key))
        {
            let now_x = pointer.map_or(pressed_x, |point| point.x);
            if ui.input(|input| input.pointer.any_released()) {
                ui.data_mut(|data| data.remove::<(usize, usize, f32, f32)>(audio_key));
                let start = frame
                    .snapshot
                    .tracks
                    .iter()
                    .find(|row| !row.subtitle && row.index == track)
                    .and_then(|row| {
                        clip_boxes(row, frame.duration)
                            .into_iter()
                            .find(|found| found.number == clip)
                            .map(|found| found.start)
                    });
                // A press and release without moving is a click, not a move: it chooses the clip.
                if (now_x - pressed_x).abs() < 3.0 {
                    self.pick_clip(frame.snapshot.id, ClipPick::Audio(track, clip));
                }
                if (now_x - pressed_x).abs() >= 3.0
                    && let Some(start) = start
                {
                    let shift = f64::from(now_x - pressed_x)
                        / (f64::from(BASE_SCALE) * f64::from(frame.zoom));
                    // M6.1358: it snaps as a drag of several audio clips does ([`snapped_group_shift`]).
                    let shift = self.snapped_shift(
                        frame,
                        &BTreeSet::from([ClipPick::Audio(track, clip)]),
                        shift,
                    );
                    let time = (start + shift).max(0.0);
                    let moved = self.run_command(
                        "timeline.moveAudio",
                        json!({
                            "timeline": frame.snapshot.id,
                            "track": track,
                            "clip": clip,
                            "time": seconds_to_ticks(time),
                        }),
                    );
                    // M6.1677: moved while it plays, the playback goes on from its new start (Encore).
                    if moved.is_some() {
                        let id = TimelineId(frame.snapshot.id);
                        self.moved_while_playing(id, false, Some(time), interaction);
                    }
                }
            } else {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                ui.data_mut(|data| data.insert_temp(audio_key, (track, clip, pressed_x, now_x)));
                ui.ctx().request_repaint();
            }
            return;
        }
        if let Some(point) = pointer
            && frame.canvas.contains(point)
            && response.contains_pointer()
            && interaction.drag.is_none()
            && let Some((track, clip)) = audio_clip_at(frame, point)
            && ui.input(|input| input.pointer.button_pressed(egui::PointerButton::Primary))
            && !ui.input(|input| input.pointer.any_released())
        {
            ui.data_mut(|data| data.insert_temp(audio_key, (track, clip, point.x, point.x)));
            return;
        }
        if let Some(point) = pointer
            && frame.canvas.contains(point)
            && response.contains_pointer()
            && interaction.drag.is_none()
            && let Some(clip) = clip_body_at(frame, point)
            && ui.input(|input| input.pointer.button_pressed(egui::PointerButton::Primary))
            && !ui.input(|input| input.pointer.any_released())
            // A chapter point's line runs through the clip: a press on it drags the chapter, as before.
            && hit_marker(
                &frame
                    .snapshot
                    .chapters
                    .iter()
                    .map(|chapter| time_to_x(chapter.time, frame.origin_x, frame.zoom))
                    .collect::<Vec<f32>>(),
                point.x,
                HIT_TOLERANCE,
            )
            .is_none()
        {
            let move_key = timeline_key("clip_move_drag", frame.snapshot.id);
            ui.data_mut(|data| data.insert_temp(move_key, (clip, point.x, point.x)));
            return;
        }
        if let Some(point) = pointer
            && frame.canvas.contains(point)
            && response.contains_pointer()
            && let Some(edge) = clip_edge_at(frame, point)
        {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            if ui.input(|input| input.pointer.button_pressed(egui::PointerButton::Primary)) {
                ui.data_mut(|data| data.insert_temp(edge_key, edge));
                return;
            }
        }

        if let Some(drag) = interaction.drag {
            self.continue_marker_drag(ui, frame, interaction, drag, pointer);
            return;
        }

        let Some(point) = pointer else {
            return;
        };
        // 手前にポップアップ（右クリックメニューなど）があるときは、キャンバスの押下として扱わない。
        if !frame.canvas.contains(point) || !response.contains_pointer() {
            return;
        }

        let markers_x: Vec<f32> = frame
            .snapshot
            .chapters
            .iter()
            .map(|chapter| time_to_x(chapter.time, frame.origin_x, frame.zoom))
            .collect();
        let hit = hit_marker(&markers_x, point.x, HIT_TOLERANCE);

        if response.double_clicked() {
            interaction.selected = hit;
            return;
        }

        // 何もないところをドラッグすると、再生ヘッドがついてくる（スクラブ）。M6.1677: as the pointer moves: held still, a
        // playback goes on from there as in Encore (docs/encore-behavior.md 9.155; the playhead was put back under the
        // pointer every pass, and the playback waited for the button to be let go).
        if response.dragged_by(egui::PointerButton::Primary)
            && !ui.input(|input| input.pointer.button_pressed(egui::PointerButton::Primary))
        {
            if response.drag_delta().x.abs() > 0.0 {
                interaction.playhead =
                    x_to_time(point.x, frame.origin_x, frame.zoom).clamp(0.0, far_on(frame));
            }
            return;
        }

        if ui.input(|input| input.pointer.button_pressed(egui::PointerButton::Primary)) {
            // M6.1357: Shift+click on a flag adds its chapter point to what is chosen, or takes it away (Encore).
            if let Some(index) = hit
                && ui.input(|input| input.modifiers.shift)
            {
                let id = TimelineId(frame.snapshot.id);
                interaction.selected = self.toggle_chapter(id, index, interaction.selected);
                return;
            }
            // M6.1358: a press on the flag of a chapter point chosen with others drags them all, and the clips chosen with
            // them (Encore CS6); let go without moving, they stay chosen.
            if let Some(index) = hit
                && self.on_several_chosen(frame, index)
            {
                if !ui.input(|input| input.pointer.any_released()) {
                    let key = timeline_key("group_drag", frame.snapshot.id);
                    let state: GroupDragState = (point.x, point.x, CueGrip::Body.code());
                    ui.data_mut(|data| data.insert_temp(key, state));
                }
                return;
            }
            if let Some(index) = hit {
                interaction.selected = Some(index);
                // A press and release in the same frame is a click, not the start of a drag.
                let released = ui.input(|input| input.pointer.any_released());
                // Every marker drags (the first only out of the timeline, to link it, M6.579).
                if !released && let Some(chapter) = frame.snapshot.chapters.get(index) {
                    interaction.drag = Some(MarkerDrag {
                        marker: index,
                        time: chapter.time,
                    });
                }
                return;
            }

            interaction.playhead =
                x_to_time(point.x, frame.origin_x, frame.zoom).clamp(0.0, far_on(frame));
            interaction.selected = None;
        }
    }

    /// A marker being dragged, each frame until the button is let go: in the timeline it moves (not the first),
    /// out of it it carries a link to its chapter instead (M6.579).
    fn continue_marker_drag(
        &mut self,
        ui: &Ui,
        frame: &TimelineFrame<'_>,
        interaction: &mut TimelineInteraction,
        drag: MarkerDrag,
        pointer: Option<egui::Pos2>,
    ) {
        // M6.579: out of the timeline the marker carries a link to its chapter (Encore: dropped on a menu's
        // button it links the button there) and stays where it is.
        let out = pointer.is_none_or(|point| !frame.canvas.contains(point));
        let carried = ChapterLink {
            timeline: TimelineId(frame.snapshot.id),
            chapter: u32::try_from(drag.marker).unwrap_or(u32::MAX),
        };
        if out {
            egui::DragAndDrop::set_payload(ui.ctx(), carried);
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else if egui::DragAndDrop::payload::<ChapterLink>(ui.ctx())
            .is_some_and(|payload| *payload == carried)
        {
            egui::DragAndDrop::clear_payload(ui.ctx());
        }
        if ui.input(|input| input.pointer.any_released()) {
            if out {
                interaction.drag = None;
            } else {
                self.finish_marker_drag(frame, interaction, drag);
            }
            return;
        }

        let original = frame
            .snapshot
            .chapters
            .get(drag.marker)
            .map_or(drag.time, |chapter| chapter.time);
        // The first chapter stays at the start; it is dragged only to link it.
        let time = match pointer {
            Some(point) if !out && drag.marker != 0 => {
                x_to_time(point.x, frame.origin_x, frame.zoom).clamp(0.0, frame.duration)
            }
            _ => original,
        };
        interaction.drag = Some(MarkerDrag {
            marker: drag.marker,
            time,
        });
    }

    /// Completes a marker drag and runs the move command when needed.
    fn finish_marker_drag(
        &mut self,
        frame: &TimelineFrame<'_>,
        interaction: &mut TimelineInteraction,
        drag: MarkerDrag,
    ) {
        interaction.drag = None;

        let Some(chapter) = frame.snapshot.chapters.get(drag.marker) else {
            return;
        };
        if (drag.time - chapter.time).abs() <= 0.001 {
            return;
        }

        let ticks = seconds_to_ticks(drag.time);
        let _ = self.move_chapter(json!({
            "timeline": frame.snapshot.id,
            "chapter": drag.marker,
            "time": ticks
        }));
    }
}

/// Reads the timeline playhead from egui temp memory.
fn timeline_playhead(ui: &Ui, id: TimelineId) -> f64 {
    let key = timeline_key("timeline_playhead", id.0);
    match ui.data(|data| data.get_temp::<f64>(key)) {
        Some(time) if time.is_finite() && time >= 0.0 => time,
        _ => 0.0,
    }
}

/// The playhead of timeline `id` in seconds (0 when it has not been moved yet). Used by the monitor.
pub(crate) fn playhead_seconds(ctx: &egui::Context, id: TimelineId) -> f64 {
    let key = timeline_key("timeline_playhead", id.0);
    match ctx.data(|data| data.get_temp::<f64>(key)) {
        Some(time) if time.is_finite() && time >= 0.0 => time,
        _ => 0.0,
    }
}

/// M6.1218: Shift + wheel over the Timeline Viewer's tracks and their headings scrolls them up and down. Encore's help
/// gives no wheel for that (its plain wheel scrolls the timeline in time: [`craft_timeline::wheel_scroll`]); egui
/// takes Shift + wheel for sideways, which the rows do not scroll, so it is turned up and down here, before the rows'
/// scroll area reads it. Call it last in the rows' scroll area.
fn rows_wheel(ui: &Ui) {
    if !ui.rect_contains_pointer(ui.clip_rect()) {
        return;
    }
    ui.input_mut(|input| {
        if shift_wheel(input.modifiers) {
            let delta = input.smooth_scroll_delta;
            input.smooth_scroll_delta = egui::vec2(0.0, delta.x + delta.y);
        }
    });
}

/// M6.1218: whether the wheel with `modifiers` held scrolls the tracks up and down: Shift alone (with Alt it zooms,
/// with Ctrl it moves the playhead).
fn shift_wheel(modifiers: egui::Modifiers) -> bool {
    modifiers.shift && !modifiers.alt && !modifiers.command
}

/// Where the view of timeline `id` is going: the time at its left edge (seconds) and its zoom (points a second).
#[cfg(test)]
pub(crate) fn view_scroll(ctx: &egui::Context, id: TimelineId) -> Option<(f64, f64)> {
    let key = timeline_key("timeline_view", id.0);
    let view = ctx.data(|data| data.get_temp::<craft_timeline::View>(key))?;
    Some((view.target_scroll, view.target_pps))
}

/// M6.1205: the whole frames the Ctrl / ⌘ + wheel over the timeline `id`'s `canvas` turned on this pass, a notch a
/// frame, positive forward (rolled down); `None` when it did not turn a whole frame. What a smooth wheel or a trackpad
/// turns short of a frame is kept for its next turn while Ctrl stays down, so that a slow gesture adds up to frames.
fn wheel_frames(ui: &Ui, canvas: Rect, id: TimelineId) -> Option<i32> {
    let key = timeline_key("wheel_frames", id.0);
    let Some(notches) = craft_timeline::take_command_wheel(ui, canvas) else {
        if !ui.input(|input| input.modifiers.command) {
            ui.data_mut(|data| data.remove::<f32>(key));
        }
        return None;
    };
    let before = ui.data(|data| data.get_temp::<f32>(key)).unwrap_or(0.0);
    let turned = (before + notches).clamp(-10_000.0, 10_000.0);
    let whole = turned.trunc();
    ui.data_mut(|data| data.insert_temp(key, turned - whole));
    (whole != 0.0).then_some(whole as i32)
}

/// Move the playhead of timeline `id` (the monitor's transport buttons).
pub(crate) fn set_playhead_seconds(ctx: &egui::Context, id: TimelineId, seconds: f64) {
    let key = timeline_key("timeline_playhead", id.0);
    let seconds = if seconds.is_finite() {
        seconds.max(0.0)
    } else {
        0.0
    };
    ctx.data_mut(|data| data.insert_temp(key, seconds));
}

/// The name shown for a chapter: its own name, with the default "Chapter N" names (and empty names) in the display
/// language, like Encore's "チャプター N".
pub(crate) fn chapter_label(name: &str, index: usize) -> String {
    let number = if name.trim().is_empty() {
        Some(index.saturating_add(1).to_string())
    } else {
        name.strip_prefix("Chapter ")
            .filter(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()))
            .map(str::to_owned)
    };
    match number {
        Some(n) => tlf!("Chapter {n}", n = n),
        None => name.to_owned(),
    }
}

/// Selects a chapter point in the timeline viewer (for example after its In point moved it to another index).
pub(crate) fn set_selected_chapter(ctx: &egui::Context, id: TimelineId, index: Option<usize>) {
    ctx.data_mut(|data| data.insert_temp(timeline_key("timeline_selected", id.0), index));
}

/// The chapter point chosen in the timeline viewer, from egui temp memory.
pub(crate) fn selected_chapter(ctx: &egui::Context, id: TimelineId) -> Option<usize> {
    let key = timeline_key("timeline_selected", id.0);
    ctx.data(|data| data.get_temp::<Option<usize>>(key))
        .unwrap_or_default()
}

/// Reads the active marker drag from egui temp memory.
fn timeline_drag(ui: &Ui, id: TimelineId) -> Option<MarkerDrag> {
    let key = timeline_key("timeline_drag", id.0);
    ui.data(|data| data.get_temp::<Option<MarkerDrag>>(key))
        .unwrap_or_default()
}

/// Stores timeline interaction state in egui temp memory.
fn timeline_store_state(ui: &mut Ui, id: TimelineId, interaction: &TimelineInteraction) {
    ui.data_mut(|data| {
        data.insert_temp(
            timeline_key("timeline_playhead", id.0),
            interaction.playhead,
        );
        data.insert_temp(
            timeline_key("timeline_selected", id.0),
            interaction.selected,
        );
        data.insert_temp(timeline_key("timeline_drag", id.0), interaction.drag);
    });
}

/// Draws the complete timeline canvas.
fn timeline_draw(painter: &egui::Painter, frame: &TimelineFrame<'_>) {
    draw_rows(painter, frame);
    draw_ruler(painter, frame);
    draw_video_bar(painter, frame);
    draw_track_bars(painter, frame);
    draw_group_drag(painter, frame);
    draw_markers(painter, frame);
    draw_playhead(painter, frame);
}

/// Draws the lanes behind each row, across the whole canvas (the Craft timeline's track background, a subtitle
/// lane in the caption colour), with a separator under each.
fn draw_rows(painter: &egui::Painter, frame: &TimelineFrame<'_>) {
    let canvas = frame.canvas;
    let band = |top: f32, bottom: f32| {
        Rect::from_min_max(
            egui::pos2(canvas.min.x, canvas.min.y + top),
            egui::pos2(canvas.max.x, canvas.min.y + bottom),
        )
    };
    painter.rect_filled(
        band(RULER_HEIGHT, canvas.height()),
        0.0,
        craft_timeline::style::TL_BG,
    );
    let separator = |rect: Rect| {
        painter.hline(
            rect.x_range(),
            rect.max.y - 0.5,
            Stroke::new(crate::theme::HAIRLINE, craft_timeline::style::SEPARATOR),
        );
    };
    separator(band(VIDEO_TOP, VIDEO_TOP + VIDEO_HEIGHT));
    for (track, (top, height)) in frame
        .snapshot
        .tracks
        .iter()
        .zip(track_rows_geometry(&frame.snapshot.tracks))
    {
        let lane = band(top, top + height);
        if track.subtitle {
            painter.rect_filled(lane, 0.0, craft_timeline::style::CAPTION_LANE);
        }
        separator(lane);
    }
}

/// Draws the time ruler as Encore lays it out (M6.475; the strides are the Craft apps', FilmCraft's): timecodes far
/// enough apart (every label on a tick), the ticks hanging over a light line, and under it a dark band for the
/// chapter flags, the ticks reaching into it as far again.
/// M6.1406: the ticks and the timecodes in its title's frames ([`timecode_rate`]: an HD title's own, a tick on each of
/// 24 frames a second for 1080p23.976 zoomed in).
fn draw_ruler(painter: &egui::Painter, frame: &TimelineFrame<'_>) {
    let fps = frames_per_second(frame.snapshot.tc_num, frame.snapshot.tc_den);
    if fps <= 0.0 {
        return;
    }
    let rate = rate_of(frame.snapshot.tc_num, frame.snapshot.tc_den);
    let ruler = Rect::from_min_max(
        frame.canvas.min,
        egui::pos2(frame.canvas.max.x, frame.canvas.min.y + RULER_HEIGHT),
    );
    painter.rect_filled(ruler, 0.0, craft_timeline::style::TL_BG);
    let band = flag_band(ruler);
    painter.rect_filled(band, 0.0, FLAG_BAND_FILL);
    // The light line the ticks hang from, and a dimmer one under it (Encore: 179 and 148).
    let line = band.min.y - 2.0;
    painter.hline(
        ruler.x_range(),
        line + 0.5,
        Stroke::new(crate::theme::HAIRLINE, RULER_LINE),
    );
    painter.hline(
        ruler.x_range(),
        line + 1.5,
        Stroke::new(crate::theme::HAIRLINE, RULER_LINE_DIM),
    );
    let pps = f64::from(BASE_SCALE) * f64::from(frame.zoom);
    let (minor, per_label) = encore_ruler_steps(pps / fps);
    let label_y = line - 18.0;
    let at_frame = |f: i64| frame.origin_x + (f as f64 / fps * pps) as f32;
    // `as` saturates; the frames only bound the loop.
    let first = (((f64::from(ruler.min.x - frame.origin_x)) / pps * fps).floor() as i64).max(0);
    let last = ((f64::from(ruler.max.x - frame.origin_x)) / pps * fps).ceil() as i64 + 1;
    let mut f = (first / minor) * minor;
    let mut count = 0_u32;
    while f <= last && count < 10_000 {
        let x = at_frame(f);
        let tick = f / minor;
        let major = tick % per_label == 0;
        let h = tick_height(tick);
        painter.line_segment(
            [egui::pos2(x, line - h), egui::pos2(x, line)],
            Stroke::new(crate::theme::HAIRLINE, craft_timeline::style::RULER_TICK),
        );
        painter.line_segment(
            [egui::pos2(x, band.min.y), egui::pos2(x, band.min.y + h)],
            Stroke::new(crate::theme::HAIRLINE, RULER_TICK_IN_BAND),
        );
        if major {
            painter.text(
                egui::pos2(x + 1.0, label_y),
                egui::Align2::CENTER_CENTER,
                format_frames(f, rate),
                egui::FontId::proportional(LABEL_TEXT),
                craft_timeline::style::RULER_TEXT.get(),
            );
        }
        f = f.saturating_add(minor);
        count += 1;
    }
}

/// The ruler's ticks as Encore spaces them (M6.479, measured: a tick every 8 px, a timecode every 32 ticks, 256 px):
/// `(frames between ticks, ticks between timecodes)` for `frame_px` pixels a frame. The ticks stay on whole frames;
/// zoomed in past 8 px a frame, there is a tick on every frame and the timecodes stay about 256 px apart (on a long
/// tick).
fn encore_ruler_steps(frame_px: f64) -> (i64, i64) {
    const TICK_PX: f64 = 8.0;
    const LABEL_PX: f64 = 256.0;
    if !(frame_px.is_finite() && frame_px > 0.0) {
        return (1, 32);
    }
    // `as` saturates; a frame count on a ruler is small.
    let minor = ((TICK_PX / frame_px).round() as i64).max(1);
    // Minor ticks are frame_px * minor apart; a timecode every few long ticks (every 4 ticks), 256 px apart.
    let tick_px = frame_px * minor as f64;
    let long_ticks = ((LABEL_PX / (tick_px * 4.0)).round() as i64).clamp(1, 8);
    (minor, long_ticks * 4)
}

/// A tick's height from its number (Encore: 8 every fourth tick, 6 every other one, 4 for the rest).
fn tick_height(tick: i64) -> f32 {
    if tick % 4 == 0 {
        8.0
    } else if tick % 2 == 0 {
        6.0
    } else {
        4.0
    }
}

/// Where a video clip from `start` to `end` shows a picture (M6.483, Encore): its head, then each chapter point in
/// it (sorted; a point within `near` seconds of the one before, or of the clip's ends, adds none).
fn picture_starts(start: f64, end: f64, chapters: &[f64], near: f64) -> Vec<f64> {
    let mut inside: Vec<f64> = chapters
        .iter()
        .copied()
        .filter(|time| time.is_finite() && *time > start + near && *time < end - near)
        .collect();
    inside.sort_by(f64::total_cmp);
    let mut starts = vec![start];
    for time in inside {
        if starts.last().is_none_or(|last| time - last > near) {
            starts.push(time);
        }
    }
    starts
}

/// A small speaker (DiscCraft's own drawing): the box and cone, and two sound waves when `on`.
fn paint_speaker(painter: &egui::Painter, rect: Rect, color: egui::Color32, on: bool) {
    let (w, h) = (rect.width(), rect.height());
    let at = |x: f32, y: f32| egui::pos2(rect.min.x + w * x, rect.min.y + h * y);
    let _ = painter.add(egui::Shape::convex_polygon(
        vec![
            at(0.0, 0.35),
            at(0.25, 0.35),
            at(0.55, 0.1),
            at(0.55, 0.9),
            at(0.25, 0.65),
            at(0.0, 0.65),
        ],
        color,
        egui::Stroke::NONE,
    ));
    if on {
        let stroke = egui::Stroke::new(WAVE_LINE, color);
        let _ = painter.line_segment([at(0.7, 0.35), at(0.7, 0.65)], stroke);
        let _ = painter.line_segment([at(0.9, 0.2), at(0.9, 0.8)], stroke);
    }
}

/// Where every video clip plays, as (start, end) in seconds: the measured spans, or one clip over the whole
/// duration. M6.1605: the last goes on over the black the timeline keeps after it ([`kept_black`]), as a clip whose file
/// no longer fills it does in Encore CS6: its out edge, which trims it, is at the end of that black.
fn clip_spans_of(frame: &TimelineFrame<'_>) -> Vec<(f64, f64)> {
    // M6.579: an empty timeline has no clip.
    if frame.snapshot.video == disccraft_project::NO_VIDEO.0 {
        Vec::new()
    } else if frame.snapshot.spans.is_empty() {
        vec![(0.0, frame.duration)]
    } else {
        let mut spans = frame.snapshot.spans.clone();
        if let Some((_, end)) = spans.last_mut() {
            *end += kept_black_seconds(frame.snapshot);
        }
        spans
    }
}

/// M6.1605: the seconds of black `snapshot`'s timeline keeps after its last clip.
fn kept_black_seconds(snapshot: &TimelineSnapshot) -> f64 {
    f64::from(snapshot.end_gap) * f64::from(snapshot.fps_den.max(1))
        / f64::from(snapshot.fps_num.max(1))
}

/// M6.1605: where the black kept after the last clip is drawn (start, end seconds): from the end of its own pictures (on a
/// timeline of sound alone, from its start). `None` without it.
fn kept_black(frame: &TimelineFrame<'_>) -> Option<(f64, f64)> {
    let kept = kept_black_seconds(frame.snapshot);
    if kept <= 0.0 {
        return None;
    }
    let start = if frame.snapshot.video == disccraft_project::NO_VIDEO.0 {
        0.0
    } else {
        frame.snapshot.spans.last().map(|(_, end)| *end)?
    };
    Some((start, start + kept))
}

/// The video clip whose body is under `point` (not its edges, which trim it).
fn clip_body_at(frame: &TimelineFrame<'_>, point: egui::Pos2) -> Option<usize> {
    let top = frame.canvas.min.y + VIDEO_TOP;
    if point.y < top || point.y > top + VIDEO_HEIGHT || clip_edge_at(frame, point).is_some() {
        return None;
    }
    let seconds = x_to_time(point.x, frame.origin_x, frame.zoom);
    if point.x < frame.origin_x {
        return None;
    }
    clip_spans_of(frame)
        .iter()
        .position(|(start, end)| seconds >= *start && seconds < *end)
}

/// The video clip edge under `point`, as (clip, whether it is the clip's out edge): within a few points of a
/// clip's end from inside it, or of its start from inside it, on the video bar.
fn clip_edge_at(frame: &TimelineFrame<'_>, point: egui::Pos2) -> Option<(usize, bool)> {
    const REACH: f32 = 5.0;
    let top = frame.canvas.min.y + VIDEO_TOP;
    if point.y < top || point.y > top + VIDEO_HEIGHT {
        return None;
    }
    for (clip, (start, end)) in clip_spans_of(frame).iter().enumerate() {
        let (left, right) = (
            time_to_x(*start, frame.origin_x, frame.zoom),
            time_to_x(*end, frame.origin_x, frame.zoom),
        );
        if point.x <= right && right - point.x <= REACH {
            return Some((clip, true));
        }
        if point.x >= left && point.x - left <= REACH {
            return Some((clip, false));
        }
    }
    // M6.1605: on a timeline of sound alone, the end of the black it keeps (clip 0's out edge to the engine).
    if frame.snapshot.video == disccraft_project::NO_VIDEO.0
        && let Some((_, end)) = kept_black(frame)
    {
        let right = time_to_x(end, frame.origin_x, frame.zoom);
        if point.x <= right && right - point.x <= REACH {
            return Some((0, true));
        }
    }
    None
}

/// A video clip's ground and the name on it, its lower edge, and the line between its pictures (Encore, measured:
/// (161,179,192), black, (135,144,153) and 206; the same in both looks).
const VIDEO_CLIP: Color32 = crate::theme::rgb(161, 179, 192);
const VIDEO_CLIP_NAME: Color32 = crate::theme::gray(0);
const VIDEO_CLIP_EDGE: Color32 = crate::theme::rgb(135, 144, 153);
const PICTURE_LINE: Color32 = crate::theme::gray(206);

/// Draws the video clips as Encore does (M6.483): a light blue-grey clip with its file's name in black, and under
/// the name the frame at the clip's head and at each chapter point, each from its place to the next (cut off where
/// the next begins; the clip's ground shows where a stretch is wider than its picture), a light line between them,
/// and the last clip's last frame at its end. The corner marks show where the clip reaches the media's first and
/// last frame.
fn draw_video_bar(painter: &egui::Painter, frame: &TimelineFrame<'_>) {
    let origin_x = frame.origin_x;
    let spans = clip_spans_of(frame);
    let top = frame.canvas.min.y + VIDEO_TOP + 1.0;
    let bottom = frame.canvas.min.y + VIDEO_TOP + VIDEO_HEIGHT - 1.0;
    let names = std::iter::once(frame.snapshot.asset_name.as_str()).chain(
        frame
            .snapshot
            .more_video
            .iter()
            .map(|(_, name)| name.as_str()),
    );
    let last = spans.len().saturating_sub(1);
    // One body per clip (Encore: the clips on the video track, with the gaps between them left empty).
    for (index, ((start, end), name)) in spans.iter().zip(names).enumerate() {
        let left = time_to_x(*start, origin_x, frame.zoom);
        let right = time_to_x(*end, origin_x, frame.zoom);
        if right <= left {
            continue;
        }
        let body = Rect::from_min_max(egui::pos2(left, top), egui::pos2(right, bottom));
        painter.rect_filled(body, 0.0, VIDEO_CLIP);
        painter.hline(
            body.x_range(),
            body.max.y - 0.5,
            Stroke::new(crate::theme::HAIRLINE, VIDEO_CLIP_EDGE),
        );
        let strip = Rect::from_min_max(
            egui::pos2(body.min.x + 1.0, body.min.y + craft_timeline::NAME_BAND),
            egui::pos2(body.max.x - 1.0, body.max.y - 1.0),
        );
        let pictures = frame.pictures.get(index).map_or(&[][..], Vec::as_slice);
        let mut covered = strip.min.x;
        for (n, (at, texture)) in pictures.iter().enumerate() {
            let x = time_to_x(*at, origin_x, frame.zoom)
                .max(strip.min.x)
                .round();
            let next = pictures.get(n + 1).map_or(strip.max.x, |(time, _)| {
                time_to_x(*time, origin_x, frame.zoom)
            });
            if next < frame.canvas.min.x || x > frame.canvas.max.x {
                continue;
            }
            if n > 0 {
                painter.vline(
                    x - 0.5,
                    strip.y_range(),
                    Stroke::new(crate::theme::HAIRLINE, PICTURE_LINE),
                );
            }
            if let Some(texture) = texture {
                let size = texture.size_vec2();
                let width = strip.height() * size.x / size.y.max(1.0);
                let place = Rect::from_min_size(
                    egui::pos2(x, strip.min.y),
                    egui::vec2(width, strip.height()),
                );
                let room = Rect::from_min_max(
                    egui::pos2(x, strip.min.y),
                    egui::pos2((next - 1.0).min(strip.max.x), strip.max.y),
                );
                painter
                    .with_clip_rect(room.intersect(painter.clip_rect()))
                    .image(
                        texture.id(),
                        place,
                        Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        crate::theme::NO_TINT,
                    );
                covered = covered.max(place.max.x.min(room.max.x));
            }
        }
        // The last clip's last frame at its end, when the stretch before it leaves room (Encore: the clip's head,
        // its chapter points and its end).
        if index == last
            && let Some(texture) = &frame.last
        {
            let size = texture.size_vec2();
            let width = strip.height() * size.x / size.y.max(1.0);
            if strip.max.x - width > covered + 4.0 {
                let at = Rect::from_min_size(
                    egui::pos2(strip.max.x - width, strip.min.y),
                    egui::vec2(width, strip.height()),
                );
                crate::project_panel::draw_fitted(painter, at, texture);
            }
        }
        // M6.1605: the black kept after the last clip, over the end of its body.
        if index == last {
            draw_kept_black(painter, frame, (top, bottom));
        }
        craft_timeline::clip_name_and_edges(painter, body, name, (true, true), VIDEO_CLIP_NAME);
        // The chosen clip: outlined.
        if frame.picks.contains(&ClipPick::Video(index)) {
            let _ = painter.rect_stroke(
                body,
                CLIP_RADIUS,
                egui::Stroke::new(crate::theme::THICK_LINE, crate::theme::ON_CONTENT),
                egui::StrokeKind::Inside,
            );
        }
    }
    // (M6.1605: on a timeline of sound alone, the black it keeps on its own.)
    if spans.is_empty() {
        draw_kept_black(painter, frame, (top, bottom));
    }
    // A clip being dragged along the track (Encore: moving a clip): an outline where it would start.
    if let Some((clip, shift)) = frame.clip_move
        && let Some((start, end)) = spans.get(clip)
    {
        let ghost = Rect::from_min_max(
            egui::pos2(
                time_to_x((start + shift).max(0.0), origin_x, frame.zoom),
                top,
            ),
            egui::pos2(
                time_to_x((end + shift).max(0.0), origin_x, frame.zoom),
                bottom,
            ),
        );
        let _ = painter.rect_stroke(
            ghost,
            CLIP_RADIUS,
            egui::Stroke::new(crate::theme::MID_LINE, craft_timeline::style::RULER_TEXT),
            egui::StrokeKind::Inside,
        );
    }
}

/// M6.1605: the black a timeline keeps after its last clip ([`kept_black`]) from `top` to `bottom` of the video bar: dark,
/// with lines across it (Encore CS6 draws the part of a clip its file no longer fills with lines across it).
fn draw_kept_black(painter: &egui::Painter, frame: &TimelineFrame<'_>, (top, bottom): (f32, f32)) {
    let Some((start, end)) = kept_black(frame) else {
        return;
    };
    let (left, right) = (
        time_to_x(start, frame.origin_x, frame.zoom),
        time_to_x(end, frame.origin_x, frame.zoom),
    );
    if right <= left {
        return;
    }
    draw_hatch(
        painter,
        Rect::from_min_max(egui::pos2(left, top), egui::pos2(right, bottom)),
    );
}

/// M6.1605: `place` dark, with lines across it (Encore CS6 draws the part of a clip its file no longer fills so). M6.1619:
/// an audio clip's black after its sound too.
fn draw_hatch(painter: &egui::Painter, place: Rect) {
    if place.width() <= 0.0 || place.height() <= 0.0 {
        return;
    }
    let (left, right) = (place.min.x, place.max.x);
    painter.rect_filled(place, 0.0, KEPT_BLACK);
    let lines = painter.with_clip_rect(place.intersect(painter.clip_rect()));
    let height = place.height();
    let stroke = Stroke::new(crate::theme::HAIRLINE, KEPT_BLACK_LINE);
    // (From the left of the visible part: hours of black are not drawn line by line.)
    let mut x = left.max(painter.clip_rect().min.x - height) - height;
    let stop = right.min(painter.clip_rect().max.x);
    while x < stop {
        let _ = lines.line_segment(
            [
                egui::pos2(x, place.max.y),
                egui::pos2(x + height, place.min.y),
            ],
            stroke,
        );
        x += KEPT_BLACK_STEP;
    }
}

/// M6.1605: the ground of the black kept after the last clip, its lines, and how far apart they are.
const KEPT_BLACK: Color32 = crate::theme::gray(40);
const KEPT_BLACK_LINE: Color32 = crate::theme::gray(110);
const KEPT_BLACK_STEP: f32 = 8.0;

/// Height of the ruler band at the top of the canvas (the Craft ruler: markers row, timecodes, ticks), as tall as
/// the header column's current time and toolbar.
const RULER_HEIGHT: f32 = 56.0;
/// Top of the video bar, relative to the canvas.
const VIDEO_TOP: f32 = RULER_HEIGHT;
/// Height of the video bar (taller than the audio and subtitle bars, to show the clip's frames).
const VIDEO_HEIGHT: f32 = 56.0;
/// Top of the first track row (below the chapter labels), relative to the canvas.
const TRACKS_TOP: f32 = VIDEO_TOP + VIDEO_HEIGHT + 18.0;
/// Height of an audio track row (room for its waveform) and of a subtitle track row (the Craft caption row).
const AUDIO_ROW: f32 = 40.0;
const SUBTITLE_ROW: f32 = 28.0;

/// M6.1788: `disccraft_build::subtitle_gap_rate` of `timeline`'s title by its format as the window keeps it
/// (`crate::title_formats`), which opens no file: the window's thread opened the title's first file for its format when
/// that was not open yet (reading all of an MPEG-2 elementary stream, a program or a transport stream: 13 MB of a 12 MB
/// `.m2v` when a Blu-ray project was opened, in `crate::window_reads_tests` on a busy machine). While the file is still to
/// be read, the disc's format; the gaps are found again once it is.
fn subtitle_gap_rate(
    project: &disccraft_project::Project,
    timeline: &disccraft_project::Timeline,
) -> Option<(u32, u32)> {
    if project.settings.kind != disccraft_project::DiscKind::BluRay {
        return None;
    }
    let video = crate::title_formats::title_bd_video(project, timeline);
    disccraft_build::subtitle_gap_rate_of(project, video)
}

/// The top (relative to the canvas) and height of each audio and subtitle track row, in order.
fn track_rows_geometry(tracks: &[TrackRow]) -> Vec<(f32, f32)> {
    let mut top = TRACKS_TOP;
    tracks
        .iter()
        .map(|track| {
            let height = if track.subtitle {
                SUBTITLE_ROW
            } else {
                AUDIO_ROW
            };
            let row = (top, height);
            top += height;
            row
        })
        .collect()
}

/// A track header row as Encore draws it (M6.478, measured): a lighter grey than the timeline (102), a dark line
/// along the top with a blue-grey one under it and a dark line along the bottom, and the name in light grey after
/// the mark box (the Craft badge, V1 / A1 / S1, is gone since M6.474).
/// M6.1323: `chosen` is the track picked in its rows (Encore: the video's header always, and the one audio and one
/// subtitle track clicked last), drawn lighter; the others are darker, their names a little dimmer. M6.1335: the
/// chosen one's name is bold, as in Encore (the video's too).
fn header_row(painter: &egui::Painter, row: Rect, name: &str, chosen: bool) {
    painter.rect_filled(row, 0.0, if chosen { HEADER_ROW } else { HEADER_ROW_IDLE });
    painter.hline(
        row.x_range(),
        row.min.y + 0.5,
        Stroke::new(crate::theme::HAIRLINE, HEADER_ROW_EDGE),
    );
    painter.hline(
        row.x_range(),
        row.min.y + 1.5,
        Stroke::new(crate::theme::HAIRLINE, HEADER_ROW_TOP),
    );
    painter.hline(
        row.x_range(),
        row.max.y - 0.5,
        Stroke::new(crate::theme::HAIRLINE, HEADER_ROW_EDGE),
    );
    // M6.1335: the chosen track's name in bold, as Encore sets it, in the Craft stack's semibold.
    let font = if chosen {
        crate::fonts::strong_font(painter.ctx(), LABEL_TEXT)
    } else {
        egui::FontId::proportional(LABEL_TEXT)
    };
    painter.with_clip_rect(row.shrink(1.0)).text(
        egui::pos2(row.min.x + MARK_NAME_X, row.center().y),
        egui::Align2::LEFT_CENTER,
        name,
        font,
        if chosen {
            HEADER_ROW_TEXT.get()
        } else {
            HEADER_ROW_TEXT_IDLE.get()
        },
    );
}

/// A track header row's ground, its dark top and bottom lines, the blue-grey line under the top, and the name
/// (Encore: 102, 54, (85,110,110) and 217). The ground and the name of a track that is not the chosen one (M6.1323,
/// Encore: 64 and 198).
const HEADER_ROW: crate::theme::Shade =
    crate::theme::Shade::gray(102, 209).role(ColorToken::SurfaceChrome);
const HEADER_ROW_IDLE: crate::theme::Shade =
    crate::theme::Shade::gray(64, 228).role(ColorToken::SurfaceChrome);
const HEADER_ROW_TEXT_IDLE: crate::theme::Shade =
    crate::theme::Shade::gray(198, 64).role(ColorToken::TextNormal);
const HEADER_ROW_EDGE: crate::theme::Shade =
    crate::theme::Shade::gray(54, 179).role(ColorToken::LineBorder);
const HEADER_ROW_TOP: crate::theme::Shade = crate::theme::Shade::new(
    crate::theme::rgb(85, 110, 110),
    crate::theme::rgb(174, 199, 199),
)
.role(ColorToken::AccentSoft);
const HEADER_ROW_TEXT: crate::theme::Shade =
    crate::theme::Shade::gray(217, 40).role(ColorToken::TextNormal);

/// Centre of the mark box from a header's left edge, the box's size, and where the track's name starts (Encore:
/// the box at 15–30, the name from 37).
const MARK_CENTER_X: f32 = 22.0;
/// The size of a track's mark box.
const MARK_SIZE: egui::Vec2 = egui::vec2(18.0, 16.0);
/// Where a track's name starts.
const MARK_NAME_X: f32 = 36.0;
/// M6.1354: the warning of a subtitle track whose clips are too close for a Blu-ray title (Encore's ⚠ at the left of the
/// language list), and how far its centre is from the list.
const GAP_WARNING: egui::Vec2 = egui::vec2(12.0, 12.0);
const GAP_WARNING_RIGHT: f32 = 10.0;
/// The mark box, etched into the header (Encore: a light edge outside, a dark one inside, the ground a little
/// darker than the header; M6.478). Lighter under the pointer when the box does something.
const MARK_FILL: crate::theme::Shade =
    crate::theme::Shade::gray(99, 205).role(ColorToken::SurfaceControl);
const MARK_FILL_HOVER: crate::theme::Shade =
    crate::theme::Shade::gray(116, 222).role(ColorToken::StateHover);
const MARK_OUTER: crate::theme::Shade =
    crate::theme::Shade::gray(122, 240).role(ColorToken::LineControlEdge);
const MARK_INNER: crate::theme::Shade =
    crate::theme::Shade::gray(84, 165).role(ColorToken::LineDivider);

/// The box at the left of a track header that holds its mark, centred on the row.
fn mark_box(row: Rect) -> Rect {
    Rect::from_center_size(
        egui::pos2(row.min.x + MARK_CENTER_X, row.center().y),
        MARK_SIZE,
    )
}

/// Where the mark is drawn inside its box (an icon of the Craft set is drawn on a square).
fn mark_icon(mark: Rect) -> Rect {
    Rect::from_center_size(mark.center(), MARK_ICON)
}

/// Width the ◂ ▸ take at the right of a track header.
const STEP_ARROWS_WIDTH: f32 = 26.0;

/// Where a track header's language list starts, left of the ◂ ▸ (Encore's place).
fn language_list_left(row: Rect) -> f32 {
    row.max.x - 66.0 - STEP_ARROWS_WIDTH
}
/// The ◂ ▸ when they go somewhere and when there is nowhere to go (Encore: 202 and 132; M6.478).
const STEP_ARROW: crate::theme::Shade =
    crate::theme::Shade::gray(202, 70).role(ColorToken::TextMuted);
const STEP_ARROW_DIM: crate::theme::Shade =
    crate::theme::Shade::gray(132, 168).role(ColorToken::TextDisabled);

/// Encore's ◂ ▸ at the right of a track header (Previous Clip, Next Clip): `Some(false)` when ◂ was clicked,
/// `Some(true)` for ▸. `can` says whether each (◂, ▸) has somewhere to go; one that has not is dim and does
/// nothing, as in Encore (◂ at the head of the timeline). Under the pointer, Encore's raised box with the
/// triangle gold. The triangles are plain shapes (DiscCraft's own drawing).
fn step_arrows(
    ui: &mut Ui,
    painter: &egui::Painter,
    row: Rect,
    id_source: (u64, u8, usize),
    can: (bool, bool),
) -> Option<bool> {
    let mut clicked = None;
    for (forward, enabled, from_right, tip) in [
        (false, can.0, 19.0, tl!("Previous Clip")),
        (true, can.1, 8.0, tl!("Next Clip")),
    ] {
        let hit = Rect::from_center_size(
            egui::pos2(row.max.x - from_right, row.center().y),
            STEP_ARROW_SIZE,
        );
        let response = ui
            .interact(
                hit,
                Id::unique(("clip_step", forward)).with(id_source),
                if enabled {
                    egui::Sense::click()
                } else {
                    egui::Sense::hover()
                },
            )
            .named(tip, (enabled, false))
            .tip(tip);
        let hovered = enabled && response.hovered();
        if hovered {
            crate::theme::hover_box(painter, hit);
        }
        let color = if hovered {
            crate::theme::HOVER_ICON.get()
        } else if enabled {
            STEP_ARROW.get()
        } else {
            STEP_ARROW_DIM.get()
        };
        let (x, y) = (hit.center().x, hit.center().y);
        let (back, front) = if forward { (-2.5, 3.0) } else { (2.5, -3.0) };
        painter.add(egui::Shape::convex_polygon(
            vec![
                egui::pos2(x + back, y - 5.5),
                egui::pos2(x + front, y),
                egui::pos2(x + back, y + 5.5),
            ],
            color,
            Stroke::NONE,
        ));
        if enabled && response.clicked() {
            clicked = Some(forward);
        }
    }
    clicked
}

/// Whether ◂ and ▸ have somewhere to go from `playhead` on a track whose clips are `spans`.
fn step_reach(spans: &[(f64, f64)], playhead: f64) -> (bool, bool) {
    (
        clip_step(spans, playhead, false).is_some(),
        clip_step(spans, playhead, true).is_some(),
    )
}

/// An audio track's clips as (start, end, number), in order of their start.
fn sorted_audio_boxes(track: &TrackRow, duration: f64) -> Vec<(f64, f64, usize)> {
    let mut boxes: Vec<(f64, f64, usize)> = clip_boxes(track, duration)
        .iter()
        .map(|clip| (clip.start, clip.end, clip.number))
        .collect();
    boxes.sort_by(|a, b| a.0.total_cmp(&b.0));
    boxes
}

/// What ◂ ▸ step through on a track row: a subtitle track's subtitles, an audio track's clips (in order).
fn track_step_spans(track: &TrackRow, duration: f64) -> Vec<(f64, f64)> {
    if track.subtitle {
        track
            .cues
            .as_deref()
            .map(|cues| cues.iter().map(|cue| (cue.start, cue.end)).collect())
            .unwrap_or_default()
    } else {
        sorted_audio_boxes(track, duration)
            .iter()
            .map(|(start, end, _)| (*start, *end))
            .collect()
    }
}

/// Encore's Previous Clip / Next Clip on a track whose clips are `spans` ((start, end) in seconds): where the
/// playhead goes from `playhead`, and the index of the clip chosen there. Next: the first clip starting after the
/// playhead; past the last one, the end of the last clip with no clip chosen. Previous: the last clip starting
/// before the playhead (from inside a clip, that clip's start). `None` when there is nowhere to go. Measured in
/// Encore CS6 (encore-behavior.md 9.28).
fn clip_step(spans: &[(f64, f64)], playhead: f64, forward: bool) -> Option<(f64, Option<usize>)> {
    // Within this much of a clip's start, the playhead is at it (a frame is far longer).
    const NEAR: f64 = 1e-4;
    let clips = spans
        .iter()
        .enumerate()
        .filter(|(_, (start, end))| start.is_finite() && end.is_finite());
    if forward {
        if let Some((index, (start, _))) = clips
            .clone()
            .filter(|(_, (start, _))| *start > playhead + NEAR)
            .min_by(|a, b| a.1.0.total_cmp(&b.1.0))
        {
            return Some((*start, Some(index)));
        }
        let end = clips.map(|(_, (_, end))| *end).max_by(f64::total_cmp)?;
        (end > playhead + NEAR).then_some((end, None))
    } else {
        clips
            .filter(|(_, (start, _))| *start < playhead - NEAR)
            .max_by(|a, b| a.1.0.total_cmp(&b.1.0))
            .map(|(index, (start, _))| (*start, Some(index)))
    }
}

/// The mark box: etched into the header, lighter while the pointer is over a box that does something.
fn paint_mark_box(painter: &egui::Painter, mark: Rect, hovered: bool) {
    use egui::emath::GuiRounding as _;
    let mark = mark.round_to_pixels(painter.pixels_per_point());
    let fill = if hovered { MARK_FILL_HOVER } else { MARK_FILL };
    painter.rect_filled(mark, 0.0, fill);
    painter.rect_stroke(
        mark,
        0.0,
        Stroke::new(crate::theme::HAIRLINE, MARK_OUTER),
        egui::StrokeKind::Inside,
    );
    painter.rect_stroke(
        mark.shrink(1.0),
        0.0,
        Stroke::new(crate::theme::HAIRLINE, MARK_INNER),
        egui::StrokeKind::Inside,
    );
}
/// Width of the track header column.
const HEADER_WIDTH: f32 = 200.0;
/// Where the timeline's and the source's times start in the header (Encore: 18 and 96 of its 216), and the size of
/// the tools at its bottom right.
const HEADER_TIME_X: f32 = 10.0;
/// Where the source's time starts in the header.
const HEADER_SOURCE_X: f32 = 92.0;
/// The size of the tools at the header's bottom right.
const HEADER_TOOL: f32 = 22.0;
/// The languages offered in a track header (ISO 639-1), like the list in Encore. A track's own language is kept
/// in the list even when it is not one of these.
pub(crate) const LANGUAGES: &[&str] = &[
    "ja", "en", "zh", "ko", "fr", "de", "es", "it", "pt", "ru", "nl", "sv", "no", "da", "fi", "pl",
    "th",
];

/// Canvas height for the audio and subtitle rows `tracks`.
fn canvas_height(tracks: &[TrackRow]) -> f32 {
    let rows: f32 = track_rows_geometry(tracks)
        .iter()
        .map(|(_, height)| height)
        .sum();
    (TRACKS_TOP + rows + 8.0).max(CANVAS_HEIGHT)
}

/// The language list of a track header. Returns the language chosen this frame.
fn language_list(
    ui: &mut Ui,
    rect: Rect,
    id: TimelineId,
    track: &TrackRow,
    fallback: &str,
) -> Option<String> {
    let id_source = (id.0, track.subtitle, track.index);
    // Without a language of its own the track shows the one it gets (`fallback`), or "--".
    let shown = match (track.language.is_empty(), fallback.is_empty()) {
        (false, _) => track.language.clone(),
        (true, false) => fallback.to_owned(),
        (true, true) => "--".to_owned(),
    };
    // 親の行の並びを動かさない子の Ui に置く（行のカーソルが戻って、キャンバスが見出しに重なるのを防ぐ）。
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    let own = (!track.language.is_empty() && !LANGUAGES.contains(&track.language.as_str()))
        .then_some(track.language.as_str());
    // M6.1255: the language changes only by a pick in the open list. The list keeps the keyboard after it was opened
    // (until a press elsewhere), and a closed list stepped its value with the arrows, Home, End and the wheel: the
    // timeline's own keys (a frame back, its end) and the wheel that scrolls the tracks over their headings changed
    // the track's language unseen (a user's Japanese subtitle track was found Polish, `pl`, as End, to the last
    // language, and Left Arrow, one back, make it). No entry is stepped, and the wheel over the list scrolls the tracks
    // (M6.1258: `Choice::pick_only`, also the disc's audio language).
    crate::select::Choice::new(tl!("Language:"), track.language.clone())
        .id_source(("track_language", id_source))
        .options(
            own.into_iter()
                .chain(LANGUAGES.iter().copied())
                .map(|code| (code.to_owned(), code)),
        )
        .unlisted(shown)
        .width(rect.width() - 8.0)
        .pick_only()
        .show(&mut child)
        .picked
}

/// M6.1335: how long a sound-only timeline of the audio `rows` plays at `rate` (frames a second, as a fraction): up to
/// the end of its last audio clip, in the frames Encore counts for its sound (as the build's black and Encore's DVD:
/// `disccraft_build::sound_frames_at`; M6.1661: they were its whole frames). M6.1344: and when the sound of a timeline
/// with video ends. `None` while a clip's file is still being read.
fn sound_only_seconds(rows: &[TrackRow], rate: (u32, u32)) -> Option<f64> {
    let (num, den) = (rate.0, rate.1.max(1));
    let fps = f64::from(num) / f64::from(den);
    let mut end = 0.0_f64;
    for row in rows.iter().filter(|row| !row.subtitle) {
        if !row.is_empty_sound() {
            end = end.max(row.start + row.length?);
        }
        for clip in &row.more {
            end = end.max(clip.start + clip.length?);
        }
    }
    if !(fps > 0.0 && end.is_finite() && end > 0.0) {
        return Some(1.0 / fps.max(1.0));
    }
    let frames = f64::from(disccraft_build::sound_frames_at(end, num, den));
    Some(frames / fps)
}

/// M6.1348: where a timeline ends on the disc, as `disccraft_dvd::title_end_frame`, at `fps`: the end of its video and
/// its sound (`video` and `sound`, seconds) and of its subtitles (their ends `subtitle_ends`; a frame a subtitle shows a
/// part of counts), and 12 frames after a chapter at or past that (of the times of its chapters after the first,
/// `chapters`: one an edit of the sound or the subtitles left there, which Encore CS6 keeps and makes the title go on to).
pub(crate) fn title_seconds(
    (video, sound): (f64, Option<f64>),
    subtitle_ends: impl IntoIterator<Item = f64>,
    chapters: impl IntoIterator<Item = f64>,
    fps: f64,
) -> f64 {
    let fps = fps.max(1.0);
    let subtitles = subtitle_ends
        .into_iter()
        .filter(|end| end.is_finite() && *end > 0.0)
        .fold(None, |last: Option<f64>, end| {
            Some(last.map_or(end, |last| last.max(end)))
        })
        .map(|end| (end * fps - 0.001).ceil().max(1.0) / fps);
    let base = [Some(video), sound, subtitles]
        .into_iter()
        .flatten()
        .fold(video, f64::max);
    let tail = f64::from(disccraft_build::CHAPTER_TAIL_FRAMES);
    chapters
        .into_iter()
        .map(|time| (time * fps).round())
        .filter(|frame| frame.is_finite() && *frame >= (base * fps).round())
        .map(|frame| (frame + tail) / fps)
        .fold(base, f64::max)
}

/// How long an audio clip is, seconds: its file's length (`None` while unknown) less what its in point leaves
/// out, or up to its trimmed out point.
pub(crate) fn audio_clip_length(
    file: Option<f64>,
    trim_start: f64,
    trim_end: Option<f64>,
) -> Option<f64> {
    let end = match (trim_end, file) {
        (Some(end), Some(file)) => end.min(file),
        (Some(end), None) => end,
        (None, Some(file)) => file,
        (None, None) => return None,
    };
    Some((end - trim_start).max(0.0))
}

/// M6.1619: how long audio clip `clip` lies on its track, seconds (`None` until its file's length `file` is known: drawn to
/// the end), and the black it keeps after its sound at the end of that: to the frame of the title it ends at, as the disc
/// makes it ([`disccraft_dvd::audio_clip_end_frame`]: M6.1661, in the frames Encore counts, `sound_frames_at`; before,
/// the whole frames, a frame short of the title the black now goes to). `rate`: frames a second, as a fraction.
pub(crate) fn audio_clip_extent(
    file: Option<f64>,
    clip: &disccraft_project::AudioClip,
    rate: (u32, u32),
) -> (Option<f64>, f64) {
    let (num, den) = (rate.0.max(1), rate.1.max(1));
    let frame = f64::from(den) / f64::from(num);
    let trim_end = clip.trim_end.map(|end| f64::from(end) * frame);
    let Some(sound) = audio_clip_length(file, f64::from(clip.trim_start) * frame, trim_end) else {
        return (None, 0.0);
    };
    if clip.end_gap == 0 {
        return (Some(sound), 0.0);
    }
    let start = f64::from(clip.start) * frame;
    let kept = start + sound + f64::from(clip.end_gap) * frame;
    let end = f64::from(disccraft_build::sound_frames_at(kept, num, den)) * frame;
    let length = (end - start).max(sound);
    (Some(length), length - sound)
}

/// Where Timeline ▸ Bring Tracks Into View asks the timeline's rows to bring the chosen tracks into sight.
fn track_view_key(timeline: u64) -> egui::Id {
    timeline_key("timeline_track_view", timeline)
}

/// Where the timeline's rows keep how far they were scrolled and how tall their view was, the last time drawn.
fn rows_seen_key(timeline: u64) -> egui::Id {
    timeline_key("timeline_rows_seen", timeline)
}

/// M6.1323: the scroll of the timeline's rows that brings the chosen tracks' rows (top and height, from the top of
/// the rows) into sight: as it was when they are in sight, else moved just far enough (Encore scrolls its audio
/// rows and its subtitle rows so, each to its chosen track; DiscCraft's share one scroll, so both rows when they fit
/// together, else the audio track's). `seen` is the scroll and the view's height the last time the rows were drawn;
/// before that, the first row a little below the top.
fn into_view(seen: Option<(f32, f32)>, rows: &[(f32, f32)]) -> f32 {
    let span = |(top, height): (f32, f32)| (top, top + height);
    let (top, bottom) = match rows {
        [first, second, ..] => {
            let (a, b) = (span(*first), span(*second));
            let both = (a.0.min(b.0), a.1.max(b.1));
            match seen {
                Some((_, view)) if both.1 - both.0 > view => a,
                _ => both,
            }
        }
        [only] => span(*only),
        [] => return seen.map_or(0.0, |(offset, _)| offset),
    };
    let Some((offset, view)) = seen else {
        return (top - 8.0).max(0.0);
    };
    if top < offset {
        top
    } else if bottom > offset + view {
        (bottom - view).max(0.0)
    } else {
        offset
    }
    .max(0.0)
}

impl DiscCraftApp {
    /// Timeline ▸ Bring Tracks Into View (Encore: Alt+Ctrl+T): the timeline in the viewer scrolls up or down just
    /// far enough to show the chosen audio and subtitle tracks (M6.1323; before, the audio track heard).
    pub(crate) fn bring_tracks_into_view(&mut self, ctx: &egui::Context) {
        let Some(id) = self.viewer_timeline() else {
            return;
        };
        ctx.data_mut(|data| data.insert_temp(track_view_key(id.0), true));
        self.show_panel(crate::workspace::Panel::TimelineViewer);
    }

    /// M6.1323: the audio (or subtitle) track chosen in `timeline`'s rows, `None` without such tracks.
    pub(crate) fn chosen_track(&self, timeline: TimelineId, subtitle: bool) -> Option<usize> {
        chosen_among(
            self.chosen_tracks.get(&(timeline, subtitle)).copied(),
            self.track_total(timeline, subtitle),
        )
    }

    /// M6.1323: choose `track` among `timeline`'s audio (or subtitle) tracks (a click on its header).
    pub(crate) fn choose_track(&mut self, timeline: TimelineId, subtitle: bool, track: usize) {
        let count = self.track_total(timeline, subtitle);
        let _ = self
            .chosen_tracks
            .insert((timeline, subtitle), (count, Some(track)));
    }

    /// How many audio (or subtitle) tracks `timeline` has.
    fn track_total(&self, timeline: TimelineId, subtitle: bool) -> usize {
        self.session
            .project
            .timeline(timeline)
            .map_or(0, |timeline| {
                if subtitle {
                    timeline.subtitles.len()
                } else {
                    timeline.audio.len()
                }
            })
    }
}

/// M6.1323: whether `seconds` is in a gap between the clips `spans` (start and end; none: one clip over the whole
/// timeline): in none of them, with one after it.
fn in_a_gap(spans: &[(f64, f64)], seconds: f64) -> bool {
    !spans
        .iter()
        .any(|(start, end)| seconds >= *start && seconds < *end)
        && spans.iter().any(|(start, _)| *start > seconds)
}

/// M6.1344: whether `seconds` is after the video clips `spans` of a timeline of `duration` that goes on past them (its sound
/// does, over black). A timeline of one whole clip has its span only then.
fn after_the_video(spans: &[(f64, f64)], duration: f64, seconds: f64) -> bool {
    spans
        .last()
        .is_some_and(|(_, end)| seconds >= *end && duration > *end + 1e-6)
}

/// M6.1323: the track chosen among `count`: the one picked while the timeline had as many tracks, else the newest
/// (Encore: a new track is the chosen one, as it is the one heard). Display state, neither saved nor undone.
fn chosen_among(choice: Option<(usize, Option<usize>)>, count: usize) -> Option<usize> {
    let newest = count.checked_sub(1)?;
    match choice {
        Some((tracks, track)) if tracks == count => track.map(|track| track.min(newest)),
        _ => Some(newest),
    }
}

/// Where the context menu keeps the audio row and clip it was opened on.
/// Where a dragged Project panel row would go on an audio track (see `note_drop_target`).
fn drop_target_key(timeline: u64) -> egui::Id {
    timeline_key("timeline_drop_target", timeline)
}

fn audio_context_key(timeline: u64) -> egui::Id {
    timeline_key("timeline_context_audio", timeline)
}

/// M6.1487: where the timeline's right-click menu keeps the video clip its Clear Video Clip and Ripple Delete take
/// ([`VideoRows`]).
fn video_context_key(timeline: u64) -> egui::Id {
    timeline_key("timeline_context_video", timeline)
}

/// M6.1520: which video clip the timeline's right-click menu's Clear Video Clip and Ripple Delete take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VideoRows {
    /// The one at the menu's time: where the mouse right-clicked, or from the keys with nothing chosen, the playhead's.
    AtItsTime,
    /// From the keys, the one chosen alone (M6.1487).
    Chosen(usize),
    /// None: from the keys with a sound clip chosen alone.
    Grey,
}

/// M6.1352: whether the timeline's right-click menu is that of several clips chosen together.
fn group_context_key(timeline: u64) -> egui::Id {
    timeline_key("group_context", timeline)
}

/// M6.1354: where the timeline's right-click menu keeps the subtitle track it was opened on where the track has no clip.
fn subtitle_row_key(timeline: u64) -> egui::Id {
    timeline_key("timeline_context_subtitles", timeline)
}

/// M6.1221: where the timeline's right-click menu keeps the subtitle clip it was opened on (its subtitle track and its
/// place among the track's clips; the chosen one when the menu came from the keyboard).
fn cue_context_key(timeline: u64) -> egui::Id {
    timeline_key("timeline_context_cue", timeline)
}

/// The edge of an audio clip under `point` (within reach of it): the audio track's index, the clip's number on
/// it, and whether it is the clip's end (its out point) rather than its start.
fn audio_edge_at(frame: &TimelineFrame<'_>, point: egui::Pos2) -> Option<(usize, usize, bool)> {
    const REACH: f32 = 5.0;
    frame
        .snapshot
        .tracks
        .iter()
        .zip(track_rows_geometry(&frame.snapshot.tracks))
        .find_map(|(track, (top, height))| {
            let rows = (frame.canvas.min.y + top)..=(frame.canvas.min.y + top + height);
            if track.subtitle || !rows.contains(&point.y) {
                return None;
            }
            clip_boxes(track, frame.duration)
                .into_iter()
                .find_map(|clip| {
                    let (left, right) = (
                        time_to_x(clip.start, frame.origin_x, frame.zoom),
                        time_to_x(clip.end, frame.origin_x, frame.zoom),
                    );
                    if point.x <= right && right - point.x <= REACH {
                        Some((track.index, clip.number, true))
                    } else if point.x >= left && point.x - left <= REACH && point.x <= right {
                        Some((track.index, clip.number, false))
                    } else {
                        None
                    }
                })
        })
}

/// The audio track whose row is under `point` (its index among the audio tracks).
fn audio_row_at(frame: &TimelineFrame<'_>, point: egui::Pos2) -> Option<usize> {
    frame
        .snapshot
        .tracks
        .iter()
        .zip(track_rows_geometry(&frame.snapshot.tracks))
        .find_map(|(track, (top, height))| {
            let rows = (frame.canvas.min.y + top)..=(frame.canvas.min.y + top + height);
            (!track.subtitle && rows.contains(&point.y)).then_some(track.index)
        })
}

/// M6.1354: the subtitle track (its index among the subtitle tracks) whose row is under `point`, right of the headers.
fn subtitle_row_at(frame: &TimelineFrame<'_>, point: egui::Pos2) -> Option<usize> {
    if point.x < frame.origin_x {
        return None;
    }
    frame
        .snapshot
        .tracks
        .iter()
        .zip(track_rows_geometry(&frame.snapshot.tracks))
        .find_map(|(track, (top, height))| {
            let rows = (frame.canvas.min.y + top)..=(frame.canvas.min.y + top + height);
            (track.subtitle && rows.contains(&point.y)).then_some(track.index)
        })
}

/// The audio clip under `point`: its track (the index among the audio tracks) and its number on the track.
fn audio_clip_at(frame: &TimelineFrame<'_>, point: egui::Pos2) -> Option<(usize, usize)> {
    if point.x < frame.origin_x {
        return None;
    }
    let seconds = x_to_time(point.x, frame.origin_x, frame.zoom);
    frame
        .snapshot
        .tracks
        .iter()
        .zip(track_rows_geometry(&frame.snapshot.tracks))
        .find_map(|(track, (top, height))| {
            let rows = (frame.canvas.min.y + top)..=(frame.canvas.min.y + top + height);
            if track.subtitle || !rows.contains(&point.y) {
                return None;
            }
            clip_boxes(track, frame.duration)
                .into_iter()
                .find(|clip| seconds >= clip.start && seconds < clip.end)
                .map(|clip| (track.index, clip.number))
        })
}

/// Draws one clip per audio track (the Craft audio clip colour, its name band) and each subtitle track's cues.
fn draw_track_bars(painter: &egui::Painter, frame: &TimelineFrame<'_>) {
    let origin_x = frame.origin_x;
    let right = time_to_x(frame.duration, origin_x, frame.zoom);
    if right <= origin_x {
        return;
    }

    for (track, (top, height)) in frame
        .snapshot
        .tracks
        .iter()
        .zip(track_rows_geometry(&frame.snapshot.tracks))
    {
        let lane = Rect::from_min_max(
            egui::pos2(origin_x, frame.canvas.min.y + top + 1.0),
            egui::pos2(right, frame.canvas.min.y + top + height - 1.0),
        );
        if let Some(cues) = &track.cues {
            let chosen: BTreeSet<usize> = frame
                .picks
                .iter()
                .filter_map(|pick| match pick {
                    ClipPick::Cue(chosen, cue) if *chosen == track.index => Some(*cue),
                    _ => None,
                })
                .collect();
            draw_cues(painter, frame, lane, (cues, &track.close), &chosen);
            // Being dragged: an outline where it would go.
            if let Some((moved, _, start, end)) = frame.cue_move
                && moved == track.index
            {
                let block = Rect::from_min_max(
                    egui::pos2(time_to_x(start, origin_x, frame.zoom), lane.min.y + 1.0),
                    egui::pos2(time_to_x(end, origin_x, frame.zoom), lane.max.y - 1.0),
                );
                let _ = painter.rect_stroke(
                    block,
                    CUE_RADIUS,
                    egui::Stroke::new(crate::theme::MID_LINE, craft_timeline::style::RULER_TEXT),
                    egui::StrokeKind::Inside,
                );
            }
            continue;
        }
        if track.subtitle {
            continue;
        }
        // The audio clips: each where its sound starts (it may have been moved along the track), for its length.
        for clip in clip_boxes(track, frame.duration) {
            let lane = Rect::from_min_max(
                egui::pos2(time_to_x(clip.start, origin_x, frame.zoom), lane.min.y),
                egui::pos2(time_to_x(clip.end, origin_x, frame.zoom), lane.max.y),
            );
            if lane.width() <= 0.0 {
                continue;
            }
            craft_timeline::clip_body(painter, lane, craft_timeline::style::CLIP_AUDIO.get());
            // M6.1619: the black it keeps after its sound, hatched (Encore CS6, docs/encore-behavior.md 9.146); the
            // waveform is its sound's.
            let heard =
                time_to_x(clip.end - clip.kept, origin_x, frame.zoom).clamp(lane.min.x, lane.max.x);
            if clip.kept > 0.0 {
                let hatch = Rect::from_min_max(egui::pos2(heard, lane.min.y), lane.max);
                draw_hatch(painter, hatch.shrink2(egui::vec2(0.0, 1.0)));
            }
            // Each clip's own file's waveform.
            if let Some(peaks) = clip.peaks {
                let pps = f64::from(BASE_SCALE) * f64::from(frame.zoom);
                let (start, trim_start) = (clip.start, clip.trim_start);
                let lane = Rect::from_min_max(lane.min, egui::pos2(heard, lane.max.y));
                craft_timeline::draw_waveform(
                    painter,
                    lane,
                    peaks,
                    // The time in the file: the clip's head is its trimmed in point.
                    |x| f64::from(x - origin_x) / pps - start + trim_start,
                    craft_timeline::darker(craft_timeline::style::CLIP_AUDIO.get()),
                );
            }
            craft_timeline::clip_name_and_edges(
                painter,
                lane,
                clip.name,
                (true, true),
                craft_timeline::style::CLIP_NAME.get(),
            );
            // The chosen clip: outlined.
            if frame
                .picks
                .contains(&ClipPick::Audio(track.index, clip.number))
            {
                let _ = painter.rect_stroke(
                    lane,
                    CLIP_RADIUS,
                    egui::Stroke::new(crate::theme::THICK_LINE, crate::theme::ON_CONTENT),
                    egui::StrokeKind::Inside,
                );
            }
            // Being dragged: an outline where it would start.
            if let Some((moved, number, shift)) = frame.audio_move
                && moved == track.index
                && number == clip.number
            {
                let by =
                    time_to_x((clip.start + shift).max(0.0), origin_x, frame.zoom) - lane.min.x;
                let _ = painter.rect_stroke(
                    lane.translate(egui::vec2(by, 0.0)),
                    CLIP_RADIUS,
                    egui::Stroke::new(crate::theme::MID_LINE, craft_timeline::style::RULER_TEXT),
                    egui::StrokeKind::Inside,
                );
            }
        }
    }
}

/// A subtitle clip being dragged: its subtitle track, its number, the grip ([`CueGrip`] code), and the pointer's x
/// when pressed and now.
type CueDragState = (usize, usize, u8, f32, f32);

/// How near (points) an edge of a subtitle clip a press trims it instead of moving it.
const CUE_EDGE: f32 = 4.0;

/// How near (points) a moved clip's edge snaps to another edge (M6.1268: Encore snapped a subtitle clip 15 frames at its
/// first zoom, a frame a pixel, and not 16). M6.1358: and at least [`SNAP_FRAMES`] ([`snap_reach`]).
const SNAP_POINTS: f32 = 15.0;

/// M6.1358: how near (frames) a moved clip's edge snaps however far the timeline is zoomed in (Encore CS6: 11 frames at two
/// and at four pixels a frame, and not 12; 15 at a pixel a frame, docs/encore-behavior.md 9.52 and 9.97).
const SNAP_FRAMES: u32 = 11;

/// The subtitle clip under `point` and where it is held: its subtitle track, its number and the grip (an edge
/// within [`CUE_EDGE`], else its body).
fn cue_grip_at(frame: &TimelineFrame<'_>, point: egui::Pos2) -> Option<(usize, usize, CueGrip)> {
    if point.x < frame.origin_x - CUE_EDGE {
        return None;
    }
    frame
        .snapshot
        .tracks
        .iter()
        .zip(track_rows_geometry(&frame.snapshot.tracks))
        .find_map(|(track, (top, height))| {
            let rows = (frame.canvas.min.y + top)..=(frame.canvas.min.y + top + height);
            let cues = track.cues.as_ref().filter(|_| rows.contains(&point.y))?;
            cues.iter().enumerate().find_map(|(number, cue)| {
                let left = time_to_x(cue.start, frame.origin_x, frame.zoom);
                let right = time_to_x(cue.end, frame.origin_x, frame.zoom);
                let grip = if (point.x - left).abs() <= CUE_EDGE && right - left > 3.0 * CUE_EDGE {
                    CueGrip::In
                } else if (point.x - right).abs() <= CUE_EDGE {
                    CueGrip::Out
                } else if point.x > left && point.x < right {
                    CueGrip::Body
                } else {
                    return None;
                };
                Some((track.index, number, grip))
            })
        })
}

/// The subtitle clip under `point`: its subtitle track (counted among the subtitle tracks) and its number.
fn cue_at_point(frame: &TimelineFrame<'_>, point: egui::Pos2) -> Option<(usize, usize)> {
    let seconds = x_to_time(point.x, frame.origin_x, frame.zoom);
    if point.x < frame.origin_x {
        return None;
    }
    frame
        .snapshot
        .tracks
        .iter()
        .zip(track_rows_geometry(&frame.snapshot.tracks))
        .find_map(|(track, (top, height))| {
            let rows = (frame.canvas.min.y + top)..=(frame.canvas.min.y + top + height);
            let cues = track.cues.as_ref().filter(|_| rows.contains(&point.y))?;
            let cue = cues
                .iter()
                .position(|cue| cue.start <= seconds && seconds < cue.end)?;
            Some((track.index, cue))
        })
}

/// Where cue `cue` of subtitle track `track` ([`cue_at_point`]'s numbers) starts, in seconds.
fn cue_start(frame: &TimelineFrame<'_>, track: usize, cue: usize) -> Option<f64> {
    frame
        .snapshot
        .tracks
        .iter()
        .filter(|row| row.index == track)
        .find_map(|row| row.cues.as_ref()?.get(cue))
        .map(|found| found.start)
}

/// M6.1354: Encore's warning on the header `row` of a subtitle track (`track` of timeline `id`) whose clips are less
/// than five frames apart on a title that needs the gaps, with its tip.
fn gap_warning(ui: &Ui, painter: &egui::Painter, row: Rect, (id, track): (TimelineId, &TrackRow)) {
    if track.close.is_empty() {
        return;
    }
    let warning = Rect::from_center_size(
        egui::pos2(language_list_left(row) - GAP_WARNING_RIGHT, row.center().y),
        GAP_WARNING,
    );
    let tip = tl!("Clips don't have safe gaps for BD export.");
    let response = ui.interact(
        warning,
        Id::unique("subtitle_gaps").with((id.0, track.index)),
        egui::Sense::hover(),
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, tip));
    let _ = response.tip(tip);
    crate::theme::paint_status_mark(painter, warning, crate::theme::Status::Warning);
}

/// The width of the red mark at the edge of a subtitle clip too close to the next (M6.1354).
const GAP_EDGE: f32 = 3.0;

/// M6.1354: the pairs of `cues` (their places) with less than five frames of `rate` between them, in their order on the
/// timeline, as `disccraft_build::close_subtitles` finds them; none when the title needs no gap (`rate` is `None`).
fn close_gaps(
    cues: &[crate::subtitles::SubtitleCue],
    rate: Option<(u32, u32)>,
) -> Vec<(usize, usize)> {
    let Some(rate) = rate else {
        return Vec::new();
    };
    let mut order: Vec<(f64, f64, usize)> = cues
        .iter()
        .enumerate()
        .map(|(at, cue)| (cue.start, cue.end, at))
        .collect();
    order.sort_by(|a, b| a.0.total_cmp(&b.0));
    order
        .windows(2)
        .filter_map(|pair| {
            let (Some(earlier), Some(later)) = (pair.first(), pair.get(1)) else {
                return None;
            };
            (disccraft_build::subtitle_gap_frames(later.0 - earlier.1, rate)
                < disccraft_build::MIN_SUBTITLE_GAP_FRAMES)
                .then_some((earlier.2, later.2))
        })
        .collect()
}

/// Draws a subtitle track's cues as the Craft apps draw captions: a rounded block in the caption colour per cue, with
/// its text ([`crate::subtitles::cue_label`]) and (M6.1354) Encore's red marks at the edges of the clips too close.
fn draw_cues(
    painter: &egui::Painter,
    frame: &TimelineFrame<'_>,
    lane: Rect,
    (cues, close): (&[crate::subtitles::SubtitleCue], &[(usize, usize)]),
    chosen: &BTreeSet<usize>,
) {
    let origin_x = frame.origin_x;
    let visible = frame.canvas.x_range();
    for (index, cue) in cues.iter().enumerate() {
        let left = time_to_x(cue.start, origin_x, frame.zoom);
        let right = time_to_x(cue.end, origin_x, frame.zoom).max(left + 1.0);
        if right < visible.min || left > visible.max {
            continue;
        }
        let block = Rect::from_min_max(
            egui::pos2(left, lane.min.y + 1.0),
            egui::pos2(right, lane.max.y - 1.0),
        );
        painter.rect_filled(block, CUE_RADIUS, craft_timeline::style::CAPTION);
        if block.width() > 14.0 {
            let text = crate::subtitles::cue_label(cue);
            painter
                .with_clip_rect(block.shrink2(egui::vec2(crate::theme::TIGHT_GAP, 0.0)))
                .text(
                    egui::pos2(block.min.x + 5.0, block.center().y),
                    egui::Align2::LEFT_CENTER,
                    text,
                    egui::FontId::proportional(LABEL_TEXT),
                    crate::theme::ON_CONTENT,
                );
        }
        // M6.1354: Encore's red mark at the edge of a clip that is less than five frames from the next or the one
        // before, on a title that needs the gaps.
        let edges = [
            (
                close.iter().any(|(earlier, _)| *earlier == index),
                block.max.x,
            ),
            (close.iter().any(|(_, later)| *later == index), block.min.x),
        ];
        for (_, x) in edges.into_iter().filter(|(close, _)| *close) {
            let x = x.clamp(block.min.x + GAP_EDGE / 2.0, block.max.x - GAP_EDGE / 2.0);
            painter.line_segment(
                [egui::pos2(x, block.min.y), egui::pos2(x, block.max.y)],
                Stroke::new(GAP_EDGE, crate::theme::ERROR_TEXT.get()),
            );
        }
        // M6.1221: the chosen clip: outlined, as a chosen video or audio clip is.
        if chosen.contains(&index) {
            let _ = painter.rect_stroke(
                block,
                CUE_RADIUS,
                egui::Stroke::new(crate::theme::THICK_LINE, crate::theme::ON_CONTENT),
                egui::StrokeKind::Inside,
            );
        }
    }
}

/// Draws chapter markers.
fn draw_markers(painter: &egui::Painter, frame: &TimelineFrame<'_>) {
    let origin_x = frame.origin_x;
    // Encore's numbered flags in the ruler's bottom band (M6.475), a faint line through the video row.
    let ruler = Rect::from_min_max(
        frame.canvas.min,
        egui::pos2(frame.canvas.max.x, frame.canvas.min.y + RULER_HEIGHT),
    );
    let band = flag_band(ruler);
    let top = frame.canvas.min.y + RULER_HEIGHT;
    let bottom = frame.canvas.min.y + VIDEO_TOP + VIDEO_HEIGHT;

    for (index, chapter) in frame.snapshot.chapters.iter().enumerate() {
        let time = marker_time(frame.drag, index, chapter.time);
        let x = time_to_x(time, origin_x, frame.zoom);
        if x < frame.canvas.min.x - 20.0 || x > frame.canvas.max.x + 20.0 {
            continue;
        }

        let selected = frame.selected == Some(index) || frame.chapter_picks.contains(&index);
        let dragging = match frame.drag {
            Some(drag) => drag.marker == index,
            None => false,
        };

        let color = if index == 0 {
            crate::theme::TEXT_WEAK.get()
        } else if selected {
            craft_timeline::style::SELECTED_BORDER.get()
        } else {
            craft_timeline::style::MARKER.get()
        };

        // Encore draws no line through the video row (its pictures change at each chapter point, M6.483); one shows
        // where a chapter point being dragged would go.
        if dragging {
            painter.line_segment(
                [egui::pos2(x, top), egui::pos2(x, bottom)],
                Stroke::new(crate::theme::MID_LINE, color.gamma_multiply(0.9)),
            );
        }
        chapter_flag(painter, band, x, index, selected);

        // ポスターフレームは小さな絵の枠で（チャプターと同じ色）。ルーラーの上の端に。
        if let Some(poster) = chapter.poster {
            let px = time_to_x(poster, origin_x, frame.zoom);
            if px >= frame.canvas.min.x - 20.0 && px <= frame.canvas.max.x + 20.0 {
                let picture =
                    egui::Rect::from_center_size(egui::pos2(px, ruler.min.y + 6.0), POSTER_MARK);
                let _ = painter.rect_stroke(
                    picture,
                    0.0,
                    Stroke::new(crate::theme::HAIRLINE, color),
                    egui::StrokeKind::Inside,
                );
            }
        }

        let label = if dragging {
            timecode(time, frame.snapshot.tc_num, frame.snapshot.tc_den)
        } else if frame.show_names {
            chapter_label(&chapter.name, index)
        } else {
            continue;
        };

        painter.text(
            egui::pos2(x + 4.0, bottom + 2.0),
            egui::Align2::LEFT_TOP,
            label,
            egui::FontId::proportional(CHAPTER_TEXT),
            crate::theme::TEXT_WEAK.get(),
        );
    }
}

/// Draws the playhead as Encore does (M6.484): a yellow head on the ruler's tick row (above the flag band), an
/// orange-red line through the flag band and a red one down through the rows.
fn draw_playhead(painter: &egui::Painter, frame: &TimelineFrame<'_>) {
    let x = time_to_x(frame.playhead, frame.origin_x, frame.zoom);
    if x < frame.canvas.min.x - 1.0 || x > frame.canvas.max.x + 1.0 {
        return;
    }
    let ruler = Rect::from_min_max(
        frame.canvas.min,
        egui::pos2(frame.canvas.max.x, frame.canvas.min.y + RULER_HEIGHT),
    );
    let ticks = Rect::from_min_max(ruler.min, egui::pos2(ruler.max.x, flag_band(ruler).min.y));
    craft_timeline::draw_playhead(painter, x, ticks, ruler.max.y, frame.canvas.max.y);
}

/// Height of the ruler's bottom band, where the chapter flags hang (Encore: 16).
const FLAG_BAND: f32 = 16.0;
/// The band's fill, the light line over it and the dimmer line under that, the ticks reaching into the band
/// (Encore's greys 41, 179, 148 and 148, set against DiscCraft's darker timeline).
const FLAG_BAND_FILL: crate::theme::Shade =
    crate::theme::Shade::gray(34, 153).role(ColorToken::SurfaceSunken);
const RULER_LINE: crate::theme::Shade =
    crate::theme::Shade::gray(170, 250).role(ColorToken::LineMark);
const RULER_LINE_DIM: crate::theme::Shade =
    crate::theme::Shade::gray(120, 76).role(ColorToken::LineDivider);
const RULER_TICK_IN_BAND: crate::theme::Shade =
    crate::theme::Shade::gray(105, 110).role(ColorToken::LineDivider);
/// A chapter flag: its face and edge, a chosen flag's face, and the number on it.
const FLAG_FACE: crate::theme::Shade =
    crate::theme::Shade::gray(232, 250).role(ColorToken::SurfaceRaised);
const FLAG_EDGE: crate::theme::Shade =
    crate::theme::Shade::gray(120, 150).role(ColorToken::LineBorder);
const FLAG_CHOSEN: Color32 = crate::theme::rgb(0, 114, 178);
/// The number on a chosen flag.
const FLAG_CHOSEN_NUMBER: Color32 = crate::theme::gray(255);
const FLAG_NUMBER: Color32 = crate::theme::gray(40);

/// The ruler's bottom band, where the chapter flags hang.
fn flag_band(ruler: Rect) -> Rect {
    Rect::from_min_max(
        egui::pos2(ruler.min.x, (ruler.max.y - FLAG_BAND).max(ruler.min.y)),
        ruler.max,
    )
}

/// M6.1749: how far a press or a drag on the timeline of `frame` takes its playhead: past its end as far as → goes, as
/// Encore CS6's ruler (docs/encore-behavior.md 9.162; it was kept to the end).
fn far_on(frame: &TimelineFrame<'_>) -> f64 {
    let rate = (frame.snapshot.tc_num, frame.snapshot.tc_den);
    crate::monitor_controls::furthest(frame.duration.max(0.0), rate)
}

/// The ruler at the top of the timeline's canvas.
fn ruler_of(canvas: Rect) -> Rect {
    Rect::from_min_max(
        canvas.min,
        egui::pos2(canvas.max.x, canvas.min.y + RULER_HEIGHT),
    )
}

/// How wide a flag is for a number `text_width` wide.
fn flag_width_of(text_width: f32) -> f32 {
    (text_width + 4.0).max(9.0).round()
}

/// How wide chapter `index`'s flag is.
fn flag_width(painter: &egui::Painter, index: usize) -> f32 {
    let number = index.saturating_add(1).to_string();
    let galley = painter.layout_no_wrap(number, egui::FontId::proportional(FLAG_TEXT), FLAG_NUMBER);
    flag_width_of(galley.size().x)
}

/// A flag `width` wide at `x` in the flag band, from the tip of its point to the bottom of its label.
fn flag_rect(band: Rect, x: f32, width: f32) -> Rect {
    let left = (x - width / 2.0).round();
    Rect::from_min_max(
        egui::pos2(left, band.min.y),
        egui::pos2(left + width, band.min.y + 4.0 + FLAG_HEIGHT),
    )
}

/// A chapter flag as Encore shows one (M6.475): a light label with the chapter's number (1 the first), hanging
/// under the tick line from a short point at the chapter's time. The shape is DiscCraft's own (a rounded label and
/// a narrow point), not Encore's. A later flag covers an earlier one where they meet, as in Encore.
fn chapter_flag(painter: &egui::Painter, band: Rect, x: f32, index: usize, chosen: bool) {
    let number = index.saturating_add(1).to_string();
    // M6.481: the chosen flag is a strong blue with a white number, far from the other flags' white in lightness
    // as well as colour (it was a light blue, near white for those who see blue and yellow alike).
    let ink = if chosen {
        FLAG_CHOSEN_NUMBER
    } else {
        FLAG_NUMBER
    };
    let galley = painter.layout_no_wrap(number, egui::FontId::proportional(FLAG_TEXT), ink);
    let whole = flag_rect(band, x, flag_width_of(galley.size().x));
    let face = Rect::from_min_max(egui::pos2(whole.min.x, band.min.y + 4.0), whole.max);
    let fill = if chosen { FLAG_CHOSEN } else { FLAG_FACE.get() };
    painter.add(egui::Shape::convex_polygon(
        vec![
            egui::pos2(x - 2.5, face.min.y + 0.5),
            egui::pos2(x, band.min.y),
            egui::pos2(x + 2.5, face.min.y + 0.5),
        ],
        fill,
        Stroke::NONE,
    ));
    painter.rect(
        face,
        CLIP_RADIUS,
        fill,
        Stroke::new(crate::theme::HAIRLINE, FLAG_EDGE.get()),
        egui::StrokeKind::Inside,
    );
    painter.galley(face.center() - galley.size() / 2.0, galley, ink);
}

/// M6.1352: a drag of the clips chosen together (Encore: several selected clips dragged, or an edge of one of them):
/// the pointer's x when pressed and now, and what is held ([`CueGrip`] code: the body moves them, an edge trims that edge
/// of each).
type GroupDragState = (f32, f32, u8);

/// M6.1352: a box dragged from an empty place of the tracks (Encore's marquee): where it was pressed and is now, whether
/// Shift was held (each clip it touches is added or taken away), and the clips chosen when it was pressed.
type MarqueeState = (egui::Pos2, egui::Pos2, bool, Vec<ClipPick>);

/// How far (points) the pointer goes before a press is a drag, not a click.
const DRAG_REACH: f32 = 3.0;

/// M6.1352: the clip under `point` and where it is held (`None` its body; `Some(true)` its out edge, `Some(false)` its in
/// edge), as the presses of the timeline find them: a subtitle clip, an audio clip's edge, then its body, a video clip's
/// body, then its edge. A body under a chapter point's line is the chapter point's.
fn clip_at(frame: &TimelineFrame<'_>, point: egui::Pos2) -> Option<(ClipPick, Option<bool>)> {
    let on_marker = || {
        hit_marker(
            &frame
                .snapshot
                .chapters
                .iter()
                .map(|chapter| time_to_x(chapter.time, frame.origin_x, frame.zoom))
                .collect::<Vec<f32>>(),
            point.x,
            HIT_TOLERANCE,
        )
        .is_some()
    };
    if let Some((track, cue, grip)) = cue_grip_at(frame, point) {
        let edge = match grip {
            CueGrip::Body if on_marker() => return None,
            CueGrip::Body => None,
            CueGrip::In => Some(false),
            CueGrip::Out => Some(true),
        };
        return Some((ClipPick::Cue(track, cue), edge));
    }
    if let Some((track, clip, out)) = audio_edge_at(frame, point) {
        return Some((ClipPick::Audio(track, clip), Some(out)));
    }
    if let Some((track, clip)) = audio_clip_at(frame, point) {
        return Some((ClipPick::Audio(track, clip), None));
    }
    if let Some(clip) = clip_body_at(frame, point) {
        return (!on_marker()).then_some((ClipPick::Video(clip), None));
    }
    clip_edge_at(frame, point).map(|(clip, out)| (ClipPick::Video(clip), Some(out)))
}

/// M6.1352: where each clip of the timeline is drawn, as (clip, its box): the video clips, the audio clips, the subtitle
/// clips.
fn clip_rects(frame: &TimelineFrame<'_>) -> Vec<(ClipPick, Rect)> {
    let (origin, zoom) = (frame.origin_x, frame.zoom);
    let x = |seconds: f64| time_to_x(seconds, origin, zoom);
    let top = frame.canvas.min.y + VIDEO_TOP;
    let mut rects: Vec<(ClipPick, Rect)> = clip_spans_of(frame)
        .into_iter()
        .enumerate()
        .map(|(clip, (start, end))| {
            (
                ClipPick::Video(clip),
                Rect::from_min_max(
                    egui::pos2(x(start), top),
                    egui::pos2(x(end), top + VIDEO_HEIGHT),
                ),
            )
        })
        .collect();
    for (track, (row_top, height)) in frame
        .snapshot
        .tracks
        .iter()
        .zip(track_rows_geometry(&frame.snapshot.tracks))
    {
        let (low, high) = (
            frame.canvas.min.y + row_top + 1.0,
            frame.canvas.min.y + row_top + height - 1.0,
        );
        if let Some(cues) = &track.cues {
            for (index, cue) in cues.iter().enumerate() {
                rects.push((
                    ClipPick::Cue(track.index, index),
                    Rect::from_min_max(
                        egui::pos2(x(cue.start), low),
                        egui::pos2(x(cue.end).max(x(cue.start) + 1.0), high),
                    ),
                ));
            }
        } else if !track.subtitle {
            for clip in clip_boxes(track, frame.duration) {
                rects.push((
                    ClipPick::Audio(track.index, clip.number),
                    Rect::from_min_max(
                        egui::pos2(x(clip.start), low),
                        egui::pos2(x(clip.end), high),
                    ),
                ));
            }
        }
    }
    rects
}

/// M6.1357: where each clip of the timeline lies, seconds: its start and end.
fn clip_times(frame: &TimelineFrame<'_>) -> Vec<(ClipPick, f64, f64)> {
    let mut times: Vec<(ClipPick, f64, f64)> = clip_spans_of(frame)
        .into_iter()
        .enumerate()
        .map(|(clip, (start, end))| (ClipPick::Video(clip), start, end))
        .collect();
    for track in &frame.snapshot.tracks {
        if let Some(cues) = &track.cues {
            for (index, cue) in cues.iter().enumerate() {
                times.push((ClipPick::Cue(track.index, index), cue.start, cue.end));
            }
        } else if !track.subtitle {
            for clip in clip_boxes(track, frame.duration) {
                times.push((
                    ClipPick::Audio(track.index, clip.number),
                    clip.start,
                    clip.end,
                ));
            }
        }
    }
    times
}

/// M6.1358: the chapter point whose flag (or line) is at `x` on `frame`.
fn marker_at(frame: &TimelineFrame<'_>, x: f32) -> Option<usize> {
    let markers_x: Vec<f32> = frame
        .snapshot
        .chapters
        .iter()
        .map(|chapter| time_to_x(chapter.time, frame.origin_x, frame.zoom))
        .collect();
    hit_marker(&markers_x, x, HIT_TOLERANCE)
}

/// M6.1358: the track a clip is on, for what its edges snap to: the video track, an audio track or a subtitle track.
fn lane_of(pick: ClipPick) -> (u8, usize) {
    match pick {
        ClipPick::Video(_) => (0, 0),
        ClipPick::Audio(track, _) => (1, track),
        ClipPick::Cue(track, _) => (2, track),
    }
}

/// M6.1357: where a drag of the clips `picks` by `shift` seconds lands when it snaps, as Encore's drag of clips does
/// (M6.1358: docs/encore-behavior.md 9.97): the edge of one of them nearest to an edge on its own track, as the track was
/// when the drag began, goes onto it when it is within `reach` seconds. The edges of the clips dragged are among them (so a
/// drag shorter than the reach goes back where it was, and one clip's edge goes onto where another dragged one was); a
/// subtitle clip's track gives the edges of the subtitles not dragged only with `cue_neighbours` (Snap subtitle clips). The
/// edges of the other tracks, the start of the timeline, the playhead and the chapter points are not snapped to.
fn snapped_group_shift(
    times: &[(ClipPick, f64, f64)],
    picks: &BTreeSet<ClipPick>,
    shift: f64,
    (reach, cue_neighbours): (f64, bool),
) -> f64 {
    let moving: Vec<&(ClipPick, f64, f64)> = times
        .iter()
        .filter(|(pick, _, _)| picks.contains(pick))
        .collect();
    // The edges of each track something is dragged on, in order.
    let mut edges: BTreeMap<(u8, usize), Vec<f64>> = moving
        .iter()
        .map(|(pick, _, _)| (lane_of(*pick), Vec::new()))
        .collect();
    for (pick, from, to) in times {
        let lane = lane_of(*pick);
        if (lane.0 != 2 || cue_neighbours || picks.contains(pick))
            && let Some(found) = edges.get_mut(&lane)
        {
            found.extend([*from, *to]);
        }
    }
    for found in edges.values_mut() {
        found.sort_by(f64::total_cmp);
    }
    let pull = moving
        .iter()
        .flat_map(|(pick, start, end)| {
            let edges = edges
                .get(&lane_of(*pick))
                .map(Vec::as_slice)
                .unwrap_or_default();
            [start + shift, end + shift].map(|to| nearest_edge(edges, to) - to)
        })
        .filter(|by| by.is_finite() && by.abs() <= reach)
        .min_by(|one, other| one.abs().total_cmp(&other.abs()));
    shift + pull.unwrap_or(0.0)
}

/// The one of `edges` (in order) nearest to `time`; not a number when there is none.
fn nearest_edge(edges: &[f64], time: f64) -> f64 {
    let after = edges.partition_point(|edge| *edge < time);
    let later = edges.get(after).copied().unwrap_or(f64::NAN);
    let earlier = after
        .checked_sub(1)
        .and_then(|before| edges.get(before))
        .copied()
        .unwrap_or(f64::NAN);
    // (A missing one is not a number, which is no nearer than the other.)
    if (time - earlier) <= (later - time) || later.is_nan() {
        earlier
    } else {
        later
    }
}

/// M6.1358: how far (seconds) a moved clip's edge reaches to snap on `frame`: [`SNAP_POINTS`], and [`SNAP_FRAMES`] frames
/// when they are wider (Encore CS6, docs/encore-behavior.md 9.97).
fn snap_reach(frame: &TimelineFrame<'_>) -> f64 {
    let pps = f64::from(BASE_SCALE) * f64::from(frame.zoom);
    let points = if pps.is_finite() && pps > 0.0 {
        f64::from(SNAP_POINTS) / pps
    } else {
        0.0
    };
    // (M6.1406: frames of its title.)
    let (num, den) = (frame.snapshot.tc_num, frame.snapshot.tc_den);
    let frames = f64::from(SNAP_FRAMES) * f64::from(den.max(1)) / f64::from(num.max(1));
    points.max(frames)
}

/// M6.1352: what the box `area` chooses, from the clips `base` chosen when it was pressed: with `toggle` (Shift) each clip
/// it touches is added or taken away, else the clips it touches and no other (Encore).
fn marquee_picks(
    frame: &TimelineFrame<'_>,
    area: Rect,
    toggle: bool,
    base: &[ClipPick],
) -> Vec<ClipPick> {
    let touched: Vec<ClipPick> = clip_rects(frame)
        .into_iter()
        .filter(|(_, rect)| rect.intersects(area))
        .map(|(pick, _)| pick)
        .collect();
    if !toggle {
        return touched;
    }
    let (was, now): (BTreeSet<ClipPick>, BTreeSet<ClipPick>) = (
        base.iter().copied().collect(),
        touched.iter().copied().collect(),
    );
    base.iter()
        .copied()
        .filter(|pick| !now.contains(pick))
        .chain(touched.into_iter().filter(|pick| !was.contains(pick)))
        .collect()
}

/// M6.1352: while the chosen clips are dragged together, an outline of each where it would go (moved, or the edge held
/// moved: by `shift` seconds); and the box of a marquee being dragged.
fn draw_group_drag(painter: &egui::Painter, frame: &TimelineFrame<'_>) {
    if let Some((edge, shift)) = frame.group_move {
        let by = shift * f64::from(BASE_SCALE) * f64::from(frame.zoom);
        let by = by as f32;
        for (pick, rect) in clip_rects(frame) {
            if !frame.picks.contains(&pick) {
                continue;
            }
            let ghost = match edge {
                None => rect.translate(egui::vec2(by, 0.0)),
                Some(true) => Rect::from_min_max(
                    rect.min,
                    egui::pos2((rect.max.x + by).max(rect.min.x + 1.0), rect.max.y),
                ),
                Some(false) => Rect::from_min_max(
                    egui::pos2((rect.min.x + by).min(rect.max.x - 1.0), rect.min.y),
                    rect.max,
                ),
            };
            let _ = painter.rect_stroke(
                ghost,
                CLIP_RADIUS,
                egui::Stroke::new(crate::theme::MID_LINE, craft_timeline::style::RULER_TEXT),
                egui::StrokeKind::Inside,
            );
        }
    }
    if let Some(area) = frame.marquee {
        painter.rect_filled(area, 0.0, crate::theme::white_alpha(24));
        let _ = painter.rect_stroke(
            area,
            0.0,
            egui::Stroke::new(crate::theme::HAIRLINE, crate::theme::white_alpha(200)),
            egui::StrokeKind::Inside,
        );
    }
}

impl DiscCraftApp {
    /// M6.1357: how far a drag of several clips chosen together moves them, `shift` seconds dragged: snapped as Encore's
    /// is ([`snapped_shift`]; M6.1358: whatever Snap subtitle clips says, which Encore's drag of several clips does not
    /// follow); a drag of an edge (`edge`: `Some`) is not snapped.
    ///
    /// [`snapped_shift`]: Self::snapped_shift
    fn group_shift(&self, frame: &TimelineFrame<'_>, edge: Option<bool>, shift: f64) -> f64 {
        if edge.is_some() {
            return shift;
        }
        self.snapped_shift(frame, &frame.picks, shift)
    }

    /// M6.1677: clips of timeline `id` dropped where they were dragged to, while it plays, as Encore CS6's Monitor goes on
    /// (docs/encore-behavior.md 9.155): with a `video` clip among them, the playback stops and the playhead stays; else the
    /// playhead goes to where the first of them starts now (`start`), and the playback goes on from there. (Before, it went
    /// on from where it was. M6.1740: also when that is near where it played.)
    fn moved_while_playing(
        &mut self,
        id: TimelineId,
        video: bool,
        start: Option<f64>,
        interaction: &mut TimelineInteraction,
    ) {
        if !self.plays_timeline(id) {
            return;
        }
        if video {
            self.stop_playback();
        } else if let Some(start) = start.filter(|start| start.is_finite()) {
            interaction.playhead = start.max(0.0);
        }
    }

    /// M6.1358: whether chapter point `index` of `frame`'s timeline is chosen together with other chapter points or clips
    /// (a drag of its flag moves them all).
    fn on_several_chosen(&self, frame: &TimelineFrame<'_>, index: usize) -> bool {
        let id = TimelineId(frame.snapshot.id);
        self.chosen_chapters(id).contains(&index) && self.several_in(id, &self.chosen_clips(id))
    }

    /// M6.1358: where a drag of the clips `picks` by `shift` seconds lands, snapped as Encore CS6's drag of clips is
    /// ([`snapped_group_shift`], [`snap_reach`]): to the subtitles beside a dragged subtitle clip only while Preferences ▸
    /// Timelines ▸ Snap subtitle clips is on.
    fn snapped_shift(
        &self,
        frame: &TimelineFrame<'_>,
        picks: &BTreeSet<ClipPick>,
        shift: f64,
    ) -> f64 {
        let reach = (snap_reach(frame), self.timeline_prefs.snap_subtitles);
        snapped_group_shift(&clip_times(frame), picks, shift, reach)
    }

    /// M6.1352: the presses and drags of several clips chosen together (Encore): a drag of them or of an edge of one in
    /// progress, a box being dragged, Shift+click on a clip (added or taken away, no drag), a press on one of several
    /// chosen clips (a drag of them all; let go without moving, they stay chosen), and a press on an empty place of the
    /// tracks below the ruler (a box; let go without moving, it lets go of the clips and the chapter point: the playhead
    /// stays, as in Encore). Whether the pointer was theirs (nothing else then takes it).
    fn handle_several_clips(
        &mut self,
        ui: &Ui,
        frame: &TimelineFrame<'_>,
        response: &Response,
        interaction: &mut TimelineInteraction,
    ) -> bool {
        let id = TimelineId(frame.snapshot.id);
        let pointer = ui.input(|input| input.pointer.interact_pos());
        let released = ui.input(|input| input.pointer.any_released());
        let group_key = timeline_key("group_drag", id.0);
        if let Some((pressed_x, _, grip)) =
            ui.data(|data| data.get_temp::<GroupDragState>(group_key))
        {
            let now_x = pointer.map_or(pressed_x, |point| point.x);
            if released {
                ui.data_mut(|data| data.remove::<GroupDragState>(group_key));
                // A press and release without moving is a click: the clips stay chosen (Encore).
                if (now_x - pressed_x).abs() >= DRAG_REACH {
                    let shift = f64::from(now_x - pressed_x)
                        / (f64::from(BASE_SCALE) * f64::from(frame.zoom));
                    let edge = match CueGrip::of(grip) {
                        CueGrip::Body => None,
                        CueGrip::In => Some(false),
                        CueGrip::Out => Some(true),
                    };
                    let shift = self.group_shift(frame, edge, shift);
                    match CueGrip::of(grip) {
                        CueGrip::Body => {
                            let picks = frame.picks.clone();
                            if let Some(by) = self.move_clips(id, shift).filter(|by| by.abs() > 0.0)
                            {
                                // M6.1677: where the first of them starts now (Encore's for one moved alone).
                                let first = clip_times(frame)
                                    .into_iter()
                                    .filter(|(pick, _, _)| picks.contains(pick))
                                    .map(|(_, start, _)| start + by)
                                    .reduce(f64::min);
                                let video =
                                    picks.iter().any(|pick| matches!(pick, ClipPick::Video(_)));
                                self.moved_while_playing(id, video, first, interaction);
                            }
                        }
                        CueGrip::In => self.trim_clips(id, false, shift),
                        CueGrip::Out => self.trim_clips(id, true, shift),
                    }
                }
            } else {
                ui.ctx()
                    .set_cursor_icon(if CueGrip::of(grip) == CueGrip::Body {
                        egui::CursorIcon::Grabbing
                    } else {
                        egui::CursorIcon::ResizeHorizontal
                    });
                ui.data_mut(|data| data.insert_temp(group_key, (pressed_x, now_x, grip)));
                ui.ctx().request_repaint();
            }
            return true;
        }
        let marquee_key = timeline_key("marquee", id.0);
        if let Some((from, _, toggle, base)) =
            ui.data(|data| data.get_temp::<MarqueeState>(marquee_key))
        {
            let to = pointer.unwrap_or(from);
            let area = Rect::from_two_pos(from, to);
            let moved = (to - from).length() >= DRAG_REACH;
            if moved {
                // (M6.1357: Shift keeps the chapter points chosen.)
                let chapters = self.chapter_picks.take().filter(|_| toggle);
                self.choose_clips(id, marquee_picks(frame, area, toggle, &base));
                if toggle {
                    self.chapter_picks = chapters;
                }
            }
            if released {
                ui.data_mut(|data| data.remove::<MarqueeState>(marquee_key));
                if !moved && !toggle {
                    self.let_go_of_clips(id);
                }
            } else {
                ui.data_mut(|data| data.insert_temp(marquee_key, (from, to, toggle, base)));
                ui.ctx().request_repaint();
            }
            return true;
        }
        let Some(point) = pointer else {
            return false;
        };
        let pressed = ui.input(|input| input.pointer.button_pressed(egui::PointerButton::Primary));
        if !pressed
            || interaction.drag.is_some()
            || !frame.canvas.contains(point)
            || !response.contains_pointer()
        {
            return false;
        }
        let shift = ui.input(|input| input.modifiers.shift);
        match clip_at(frame, point) {
            Some((pick, _)) if shift => {
                self.toggle_clip(id, pick);
                true
            }
            Some((pick, edge)) => {
                let chosen = self.chosen_clips(id);
                // (M6.1358: one clip and chapter points chosen with it are several too.)
                if !chosen.contains(&pick) || !self.several_in(id, &chosen) {
                    return false;
                }
                if !released {
                    let grip = match edge {
                        None => CueGrip::Body,
                        Some(false) => CueGrip::In,
                        Some(true) => CueGrip::Out,
                    };
                    ui.data_mut(|data| {
                        data.insert_temp(group_key, (point.x, point.x, grip.code()))
                    });
                }
                true
            }
            None => {
                // Below the ruler, off the chapter points' lines.
                let markers_x: Vec<f32> = frame
                    .snapshot
                    .chapters
                    .iter()
                    .map(|chapter| time_to_x(chapter.time, frame.origin_x, frame.zoom))
                    .collect();
                if point.y <= ruler_of(frame.canvas).max.y
                    || hit_marker(&markers_x, point.x, HIT_TOLERANCE).is_some()
                {
                    return false;
                }
                if !shift {
                    interaction.selected = None;
                }
                let base = self.chosen_clips(id);
                if released {
                    if !shift {
                        self.let_go_of_clips(id);
                    }
                } else {
                    ui.data_mut(|data| data.insert_temp(marquee_key, (point, point, shift, base)));
                }
                true
            }
        }
    }
}

/// Unit tests for pure timeline helpers.
#[cfg(test)]
mod tests {
    use super::{
        BTreeSet, ClipPick, chapter_label, clip_step, encore_ruler_steps, hit_marker,
        picture_starts, snapped_group_shift, step_reach, tick_height, time_to_x, timecode,
        x_to_time,
    };

    /// M6.1076: a clip is named with the sound stream it plays where its file has that one: a logo with one sound, in front
    /// of a film in two languages, plays that one on both tracks.
    #[test]
    fn a_clip_names_the_sound_stream_it_plays() {
        #![allow(clippy::unwrap_used)]
        use crate::i18n::tlf;
        use crate::project_panel::ProbeInfo;
        use disccraft_project::{AudioClip, AudioTrack};
        let mut window = crate::ui_test::Window::new();
        let project = &mut window.app.session.project;
        let [logo, film] = ["logo.mp4", "film.mkv"]
            .map(|name| project.add_asset(std::path::Path::new(name)).unwrap());
        let timeline = project.add_timeline(logo, None).unwrap();
        let tracks = [0, 1].map(|stream| AudioTrack {
            asset: logo,
            language: String::new(),
            stream,
            start: 0,
            trim_start: 0,
            trim_end: None,
            more: vec![AudioClip {
                asset: film,
                start: 300,
                trim_start: 0,
                trim_end: None,
                end_gap: 0,
            }],
            end_gap: 0,
        });
        let mut timeline = project.timeline(timeline).unwrap().clone();
        timeline.audio = tracks.to_vec();
        let mut names = |streams: [Option<u32>; 2]| {
            for (asset, streams) in [logo, film].into_iter().zip(streams) {
                let probe = ProbeInfo {
                    seconds: Some(10.0),
                    streams,
                    ..ProbeInfo::default()
                };
                let _ = window.app.durations.insert(asset.0, probe);
            }
            let rows = window.app.track_rows(&timeline).into_iter();
            let names = rows.flat_map(|row| {
                let more = row.more.into_iter().map(|clip| clip.name);
                std::iter::once(row.clip).chain(more)
            });
            names.collect::<Vec<_>>()
        };
        let [logo, film] = ["logo.mp4", "film.mkv"].map(str::to_owned);
        let second = |name: &str| tlf!("{clip} (Stream {n})", clip = name, n = 2);
        let both = [&logo, &film, &logo, &second(&film)].map(String::clone);
        assert_eq!(names([Some(1), Some(2)]), both);
        // Not counted yet: the track's stream is named.
        let unknown = [&logo, &film, &second(&logo), &film].map(String::clone);
        assert_eq!(names([None, Some(1)]), unknown);
    }

    /// Encore's pictures along a video clip (M6.483): the clip's head and each chapter point inside it, once each.
    #[test]
    fn a_clip_shows_a_picture_at_its_head_and_each_chapter_point() {
        let chapters = [0.0, 10.0, 10.01, 50.0, 99.99, 120.0, 150.0];
        assert_eq!(
            picture_starts(0.0, 100.0, &chapters, 0.02),
            vec![0.0, 10.0, 50.0]
        );
        // The second clip: its head (a chapter point is there too) and the point inside it.
        assert_eq!(
            picture_starts(100.0, 200.0, &[100.0, 120.0, f64::NAN], 0.02),
            vec![100.0, 120.0]
        );
        assert_eq!(picture_starts(5.0, 6.0, &[], 0.02), vec![5.0]);
    }

    /// Encore's ruler (M6.479): a tick every 8 px on whole frames, taller every second and fourth one, a timecode
    /// every 32 ticks (256 px); zoomed in, a tick on every frame with the timecodes still about 256 px apart.
    #[test]
    fn the_ruler_ticks_are_as_fine_as_encores() {
        assert_eq!(encore_ruler_steps(8.0 / 256.0), (256, 32));
        assert_eq!(encore_ruler_steps(0.5), (16, 32));
        // 9 px ticks: seven long ticks (252 px) between timecodes.
        assert_eq!(encore_ruler_steps(3.0), (3, 28));
        // A frame wider than a tick: every frame, a timecode every two long ticks (320 px).
        assert_eq!(encore_ruler_steps(40.0), (1, 8));
        assert_eq!(encore_ruler_steps(1000.0), (1, 4));
        // Broken input does not stop the ruler.
        assert_eq!(encore_ruler_steps(0.0), (1, 32));
        assert_eq!(encore_ruler_steps(f64::NAN), (1, 32));
        assert_eq!(
            (0..5).map(tick_height).collect::<Vec<_>>(),
            [8.0, 4.0, 6.0, 4.0, 8.0]
        );
    }

    /// Encore dims ◂ where there is no clip to go back to (the head of the timeline) and ▸ past the end of the last
    /// clip (M6.478).
    #[test]
    fn the_clip_arrows_dim_where_there_is_nowhere_to_go() {
        let spans = [(0.0, 100.0), (100.0, 170.0)];
        assert_eq!(step_reach(&spans, 0.0), (false, true));
        assert_eq!(step_reach(&spans, 50.0), (true, true));
        assert_eq!(step_reach(&spans, 170.0), (true, false));
        // A track with nothing on it goes nowhere.
        assert_eq!(step_reach(&[], 10.0), (false, false));
    }

    /// Encore's Previous Clip / Next Clip (measured, encore-behavior.md 9.28): next goes to the next clip's start and
    /// chooses it, past the last clip to its end with none chosen; previous goes to the start of the clip the
    /// playhead is in (or, at a start, the clip before).
    #[test]
    fn previous_and_next_clip_go_where_encore_goes() {
        let spans = [(0.0, 100.0), (100.0, 170.0), (170.0, 250.0)];
        assert_eq!(clip_step(&spans, 0.0, true), Some((100.0, Some(1))));
        assert_eq!(clip_step(&spans, 100.0, true), Some((170.0, Some(2))));
        assert_eq!(clip_step(&spans, 170.0, true), Some((250.0, None)));
        assert_eq!(clip_step(&spans, 250.0, true), None);
        assert_eq!(clip_step(&spans, 135.0, false), Some((100.0, Some(1))));
        assert_eq!(clip_step(&spans, 100.0, false), Some((0.0, Some(0))));
        assert_eq!(clip_step(&spans, 250.0, false), Some((170.0, Some(2))));
        assert_eq!(clip_step(&spans, 0.0, false), None);
        // Clips out of order, with gaps; a broken time goes nowhere.
        let spans = [(50.0, 60.0), (0.0, 10.0)];
        assert_eq!(clip_step(&spans, 20.0, true), Some((50.0, Some(0))));
        assert_eq!(clip_step(&spans, 20.0, false), Some((0.0, Some(1))));
        assert_eq!(clip_step(&spans, f64::NAN, true), None);
        assert_eq!(clip_step(&[], 0.0, true), None);
    }

    /// M6.299: a dragged subtitle clip moves by whole frames, stays off its neighbours and the start, keeps at least
    /// the shortest length when trimmed, and snaps to the nearest snap point within reach.
    #[test]
    fn a_subtitle_clip_is_double_clicked_as_in_encore() -> Result<(), Box<dyn std::error::Error>> {
        use serde_json::{Value, json};
        let dir = disccraft_test_support::TempDir::new("subtitle-double-click")?;
        let srt = dir.path().join("words.srt");
        std::fs::write(
            &srt,
            "1\n00:00:01,000 --> 00:00:02,500\nHello\n\n2\n00:00:03,000 --> 00:00:09,000\nAgain\n",
        )?;
        let mut window = crate::ui_test::Window::new();
        let made = window.run("timeline.create", json!({ "name": "Main" }));
        let timeline = made
            .get("timeline")
            .and_then(Value::as_u64)
            .ok_or("timeline")?;
        let imported = window.run("asset.import", json!({ "path": srt }));
        let asset = imported
            .get("asset")
            .and_then(Value::as_u64)
            .ok_or("asset")?;
        let _ = window.run(
            "timeline.addSubtitleTrack",
            json!({ "timeline": timeline, "asset": asset }),
        );
        let id = disccraft_project::TimelineId(timeline);
        window.app.select(crate::app::Selection::Timeline(id));
        window
            .app
            .show_panel(crate::workspace::Panel::TimelineViewer);
        let _ = window.settle();
        // Near the end of the second clip, well past its start.
        let label = window.text_at("Again");
        let at = label + egui::vec2(60.0, 0.0);
        let mut events = Vec::new();
        for pressed in [true, false, true, false] {
            events.push(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
        let _ = window.pass(vec![egui::Event::PointerMoved(at)]);
        let _ = window.pass(events);
        let _ = window.settle();
        assert_eq!(window.app.cue_focus, Some((id, 0, 1)));
        let playhead = super::playhead_seconds(&window.ctx, id);
        assert!(
            (playhead - 3.0).abs() < 1e-6,
            "the playhead is at {playhead}"
        );
        Ok(())
    }

    /// M6.1323 (measured in Encore CS6): one audio track is chosen, the newest until a header is clicked; the choice
    /// stays where it was when the track there is removed.
    #[test]
    fn the_newest_track_is_chosen_until_another_is_clicked() {
        use super::chosen_among;
        assert_eq!(chosen_among(None, 0), None);
        assert_eq!(chosen_among(None, 3), Some(2));
        // Track 1 of 3 clicked.
        assert_eq!(chosen_among(Some((3, Some(0))), 3), Some(0));
        // A track added since: the new one.
        assert_eq!(chosen_among(Some((3, Some(0))), 4), Some(3));
        // Kept in range.
        assert_eq!(chosen_among(Some((3, Some(5))), 3), Some(2));
        assert_eq!(chosen_among(Some((0, Some(0))), 0), None);
        // M6.1335: none (subtitle tracks of a project as it is opened, as in Encore), until a track is added.
        assert_eq!(chosen_among(Some((2, None)), 2), None);
        assert_eq!(chosen_among(Some((2, None)), 3), Some(2));
    }

    /// M6.1788: the Timeline panel of a Blu-ray project just opened, a subtitle track on a timeline of an MPEG-2 elementary
    /// stream that is still to be opened (new to DiscCraft, on a busy machine), finds the gaps between the subtitles (which a
    /// title whose frame is not 720x480 needs) by the title's format as the window keeps it, opening no file: the window's
    /// thread opened the `.m2v` for its format, reading all of it (13 MB of a 12 MB file in `crate::window_reads_tests`).
    /// Once it is open, the gaps are marked.
    #[test]
    fn a_blu_rays_subtitle_gaps_open_no_file_on_the_windows_thread() {
        #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
        use disccraft_test_support::{LONGEST_WAIT, TempDir};
        use serde_json::json;
        let Some(ffmpeg) = disccraft_test_support::ffmpeg() else {
            eprintln!("ffmpeg not found; skipping");
            return;
        };
        let dir = TempDir::new("gaps-open-no-file").unwrap();
        let video = dir.join("clip.m2v");
        let made = std::process::Command::new(&ffmpeg)
            .args(["-v", "error", "-nostdin", "-y", "-f", "lavfi", "-i"])
            .args(["testsrc2=size=1280x720:rate=60000/1001:duration=4"])
            .args([
                "-c:v",
                "mpeg2video",
                "-q:v",
                "2",
                "-g",
                "15",
                "-f",
                "mpeg2video",
            ])
            .arg(&video)
            .status();
        assert!(made.unwrap().success());
        // Two subtitles 50 ms apart: a gap of less than five frames.
        let words = dir.join("words.srt");
        let srt =
            "1\n00:00:01,000 --> 00:00:02,000\nOne\n\n2\n00:00:02,050 --> 00:00:03,000\nTwo\n";
        std::fs::write(&words, srt).unwrap();
        let mut window = crate::ui_test::Window::new();
        let _ = window.run(
            "file.new",
            json!({ "kind": "bluRay", "discardChanges": true }),
        );
        let asset = window.run("asset.import", json!({ "path": video }))["asset"].clone();
        let made = window.run("timeline.create", json!({ "asset": asset }));
        let id = disccraft_project::TimelineId(made["timeline"].as_u64().unwrap());
        let words_asset = window.run("asset.import", json!({ "path": words }))["asset"].clone();
        let track = json!({ "timeline": id.0, "asset": words_asset });
        let _ = window.run("timeline.addSubtitleTrack", track);
        let saved = dir.join("saved.dcproj");
        let _ = window.run("file.saveAs", json!({ "path": saved }));
        // Its video copied to another folder: a file new to the process.
        let again = dir.join("m1788-gaps");
        std::fs::create_dir_all(&again).unwrap();
        let moved = again.join("clip.m2v");
        let _ = std::fs::copy(&video, &moved).unwrap();
        let escaped = |path: &std::path::Path| {
            let text = serde_json::to_string(&path.display().to_string()).unwrap();
            text.trim_matches('"').to_owned()
        };
        let text = std::fs::read_to_string(&saved).unwrap();
        assert!(text.contains(&escaped(&video)), "{text}");
        let reopened = dir.join("reopened.dcproj");
        std::fs::write(&reopened, text.replace(&escaped(&video), &escaped(&moved))).unwrap();
        let _ = window.run("file.new", json!({ "kind": "dvd", "discardChanges": true }));
        // Opened as on screen, the video not opened meanwhile by the thread that is to open it.
        disccraft_transcode::slow_opens_for_tests("m1788-gaps", LONGEST_WAIT);
        window.app.wait_reads = false;
        window.app.wait_refresh = false;
        {
            let _photos = disccraft_photo::NoWait::begin(true);
            let _media = disccraft_build::NoWait::begin(true);
            window.app.open_or_tell(&reopened);
        }
        let timeline = window.app.session.project.timeline(id).unwrap().clone();
        let gaps = |window: &mut crate::ui_test::Window| {
            let _photos = disccraft_photo::NoWait::begin(true);
            let _media = disccraft_build::NoWait::begin(true);
            let rows = window.app.track_rows(&timeline);
            rows.iter()
                .filter(|row| row.subtitle)
                .map(|row| row.close.len())
                .sum::<usize>()
        };
        disccraft_transcode::count_reads_for_tests();
        let before = disccraft_transcode::reads_here_for_tests().bytes;
        for _ in 0..3 {
            let _ = gaps(&mut window);
        }
        let read = disccraft_transcode::reads_here_for_tests().bytes - before;
        let size = std::fs::metadata(&moved).unwrap().len();
        let opened = disccraft_build::media_open(&moved);
        disccraft_transcode::slow_opens_for_tests("m1788-gaps", std::time::Duration::ZERO);
        assert!(size > 1 << 20, "{size}");
        assert_eq!(
            (read < 256 << 10, opened),
            (true, false),
            "the window's thread read {read} bytes, the video's file is {size}"
        );
        // Once it is open: the gap.
        let started = std::time::Instant::now();
        while gaps(&mut window) == 0 {
            assert!(started.elapsed() < LONGEST_WAIT, "no gap marked");
            let _ = window.pass(Vec::new());
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    /// M6.1323: a gap is between two clips, not inside one, nor after the last.
    #[test]
    fn a_gap_is_between_two_clips() {
        use super::in_a_gap;
        let spans = [(0.0, 6.0), (9.0, 15.0)];
        assert!(!in_a_gap(&spans, 5.9));
        assert!(in_a_gap(&spans, 6.0));
        assert!(in_a_gap(&spans, 8.9));
        assert!(!in_a_gap(&spans, 9.0));
        assert!(!in_a_gap(&spans, 15.0));
        assert!(!in_a_gap(&[], 3.0));
    }

    /// M6.1323: Bring Tracks Into View scrolls only as far as it must (Encore: the chosen track at the bottom of the
    /// view when it was below it), both chosen rows when they fit, else the audio track's.
    #[test]
    fn bringing_tracks_into_view_scrolls_as_little_as_it_can() {
        use super::into_view;
        // In sight: the scroll stays.
        assert_eq!(into_view(Some((50.0, 300.0)), &[(100.0, 40.0)]), 50.0);
        // Below the view: it comes up to its bottom.
        assert_eq!(into_view(Some((0.0, 300.0)), &[(400.0, 40.0)]), 140.0);
        // Above the view: to its top.
        assert_eq!(into_view(Some((500.0, 300.0)), &[(100.0, 40.0)]), 100.0);
        // An audio and a subtitle track that fit together; a pair that does not, the audio track's.
        assert_eq!(
            into_view(Some((0.0, 300.0)), &[(200.0, 40.0), (400.0, 28.0)]),
            128.0
        );
        assert_eq!(
            into_view(Some((0.0, 300.0)), &[(200.0, 40.0), (900.0, 28.0)]),
            0.0
        );
        // Not yet drawn: the row a little below the top; no tracks: no scroll.
        assert_eq!(into_view(None, &[(400.0, 40.0)]), 392.0);
        assert_eq!(into_view(Some((70.0, 300.0)), &[]), 70.0);
    }

    /// M6.1323: a click on an audio track's header chooses it (and on its speaker, which also makes it heard), and
    /// Timeline ▸ Remove Audio Track removes the chosen track, as Encore does, not the bottom one.
    #[test]
    fn a_header_click_chooses_the_track_remove_removes() {
        #![allow(clippy::unwrap_used)]
        use crate::i18n::tlf;
        use disccraft_project::AudioTrack;
        let mut window = crate::ui_test::Window::new();
        let id = disccraft_project::TimelineId(window.timeline_with_video());
        let project = &mut window.app.session.project;
        let sound = project
            .add_asset(std::path::Path::new("sound.wav"))
            .unwrap();
        let track = |language: &str| AudioTrack {
            asset: sound,
            language: language.to_owned(),
            stream: 0,
            start: 0,
            trim_start: 0,
            trim_end: None,
            more: Vec::new(),
            end_gap: 0,
        };
        project.timeline_mut(id).unwrap().audio = vec![track("en"), track("fr"), track("de")];
        window.app.select(crate::app::Selection::Timeline(id));
        window
            .app
            .show_panel(crate::workspace::Panel::TimelineViewer);
        let _ = window.settle();
        assert_eq!(window.app.chosen_track(id, false), Some(2));
        let _ = window.click(&tlf!("Audio {n}:", n = 2));
        assert_eq!(window.app.chosen_track(id, false), Some(1));
        // The header's click left the speaker where it was.
        assert_eq!(window.app.heard_audio(id), Some(2));
        let ctx = window.ctx.clone();
        window
            .app
            .remove_chosen_track(crate::track_dialog::TrackKind::Audio);
        let languages: Vec<String> = window
            .app
            .session
            .project
            .timeline(id)
            .unwrap()
            .audio
            .iter()
            .map(|track| track.language.clone())
            .collect();
        assert_eq!(languages, ["en", "de"]);
        // The next track is chosen in its place.
        assert_eq!(window.app.chosen_track(id, false), Some(1));
        window.app.bring_tracks_into_view(&ctx);
        let _ = window.settle();
    }

    /// M6.1335 (measured in Encore CS6): a right-click on a track's header chooses the track and opens Encore's menu of
    /// the header: Add / Remove Audio Track on an audio track's (the track right-clicked goes), Add / Remove Subtitle
    /// Track, Import Subtitles, Export Subtitles and Fix Gaps on a subtitle track's.
    #[test]
    fn a_track_header_has_encores_menu() {
        #![allow(clippy::unwrap_used)]
        use crate::i18n::{tl, tlf};
        use disccraft_project::{AudioTrack, SubtitleTrack};
        let mut window = crate::ui_test::Window::new();
        let id = disccraft_project::TimelineId(window.timeline_with_video());
        let project = &mut window.app.session.project;
        let sound = project
            .add_asset(std::path::Path::new("sound.wav"))
            .unwrap();
        let words = project
            .add_asset(std::path::Path::new("words.srt"))
            .unwrap();
        let track = |language: &str| AudioTrack {
            asset: sound,
            language: language.to_owned(),
            stream: 0,
            start: 0,
            trim_start: 0,
            trim_end: None,
            more: Vec::new(),
            end_gap: 0,
        };
        let timeline = project.timeline_mut(id).unwrap();
        timeline.audio = vec![track("en"), track("fr"), track("de")];
        timeline.subtitles = vec![SubtitleTrack {
            asset: words,
            stream: 0,
            language: "en".to_owned(),
            group: 0,
            spans: Vec::new(),
        }];
        window.app.select(crate::app::Selection::Timeline(id));
        window
            .app
            .show_panel(crate::workspace::Panel::TimelineViewer);
        let _ = window.settle();
        let _ = window.right_click(&tlf!("Audio {n}:", n = 1));
        assert_eq!(window.app.chosen_track(id, false), Some(0));
        assert!(window.shows(tl!("Add Audio Track…")));
        let _ = window.click(tl!("Delete Audio Track"));
        let languages: Vec<String> = window
            .app
            .session
            .project
            .timeline(id)
            .unwrap()
            .audio
            .iter()
            .map(|track| track.language.clone())
            .collect();
        assert_eq!(languages, ["fr", "de"], "the track right-clicked goes");
        let _ = window.settle();
        let _ = window.right_click(&tlf!("Subtitle {n}:", n = 1));
        assert_eq!(window.app.chosen_track(id, true), Some(0));
        for item in [
            tl!("Add Subtitle Track…"),
            tl!("Delete Subtitle Track"),
            tl!("Import Subtitles"),
            tl!("Export Subtitles"),
            tl!("Fix Gaps"),
        ] {
            assert!(window.shows(item), "{item}");
        }
    }

    /// M6.1335 (measured in Encore CS6): a project as it is opened shows none of its subtitle tracks in the monitor and
    /// chooses none (the eye is not kept in the file); a subtitle track added takes both; a click on a subtitle
    /// header's name chooses it and leaves the eye where it was, a click on its eye moves the eye and chooses it.
    #[test]
    fn an_opened_project_shows_no_subtitles_a_new_track_takes_the_eye() {
        #![allow(clippy::unwrap_used)]
        use crate::i18n::tlf;
        use disccraft_project::SubtitleTrack;
        let mut window = crate::ui_test::Window::new();
        let id = disccraft_project::TimelineId(window.timeline_with_video());
        let project = &mut window.app.session.project;
        let words = project
            .add_asset(std::path::Path::new("words.srt"))
            .unwrap();
        let track = SubtitleTrack {
            asset: words,
            stream: 0,
            language: "en".to_owned(),
            group: 0,
            spans: Vec::new(),
        };
        project.timeline_mut(id).unwrap().subtitles = vec![track.clone(), track.clone()];
        // As the project is opened.
        window.app.reset_state();
        assert_eq!(window.app.shown_subtitle(id), None);
        assert_eq!(window.app.chosen_track(id, true), None);
        // A track added: shown and chosen.
        window
            .app
            .session
            .project
            .timeline_mut(id)
            .unwrap()
            .subtitles
            .push(track);
        assert_eq!(window.app.shown_subtitle(id), Some(2));
        assert_eq!(window.app.chosen_track(id, true), Some(2));
        window.app.select(crate::app::Selection::Timeline(id));
        window
            .app
            .show_panel(crate::workspace::Panel::TimelineViewer);
        let _ = window.settle();
        let _ = window.click(&tlf!("Subtitle {n}:", n = 1));
        assert_eq!(window.app.chosen_track(id, true), Some(0));
        assert_eq!(
            window.app.shown_subtitle(id),
            Some(2),
            "the name leaves the eye"
        );
        window.app.toggle_shown_subtitle(id, 1);
        assert_eq!(window.app.shown_subtitle(id), Some(1));
        window.app.toggle_shown_subtitle(id, 1);
        assert_eq!(
            window.app.shown_subtitle(id),
            None,
            "the eye clicked again goes off"
        );
    }

    #[test]
    fn a_subtitle_clip_is_dragged_trimmed_and_snapped() {
        use super::{CueGrip, dragged_cue};
        let cues = [(1.0, 2.0), (3.0, 4.0), (6.0, 7.0)];
        let grid = (0.5, 0.5);
        // Moved by 0.6 s: a whole frame of 0.5.
        assert_eq!(
            dragged_cue(&cues, 1, CueGrip::Body, 0.6, grid, None),
            Some((3.5, 4.5))
        );
        // Not into the next clip, nor the one before.
        assert_eq!(
            dragged_cue(&cues, 1, CueGrip::Body, 5.0, grid, None),
            Some((5.0, 6.0))
        );
        assert_eq!(
            dragged_cue(&cues, 1, CueGrip::Body, -5.0, grid, None),
            Some((2.0, 3.0))
        );
        assert_eq!(
            dragged_cue(&cues, 0, CueGrip::Body, -5.0, grid, None),
            Some((0.0, 1.0))
        );
        // Trimmed: never shorter than the shortest, nor past a neighbour.
        assert_eq!(
            dragged_cue(&cues, 1, CueGrip::In, 2.0, grid, None),
            Some((3.5, 4.0))
        );
        assert_eq!(
            dragged_cue(&cues, 1, CueGrip::In, -3.0, grid, None),
            Some((2.0, 4.0))
        );
        assert_eq!(
            dragged_cue(&cues, 1, CueGrip::Out, -2.0, grid, None),
            Some((3.0, 3.5))
        );
        assert_eq!(
            dragged_cue(&cues, 1, CueGrip::Out, 9.0, grid, None),
            Some((3.0, 6.0))
        );
        // Snapped (M6.1268, as Encore): a moved clip's end to the next clip's start, its start to the previous
        // clip's end, within reach; a trimmed edge is not.
        assert_eq!(
            dragged_cue(&cues, 1, CueGrip::Body, 1.5, grid, Some(0.6)),
            Some((5.0, 6.0))
        );
        assert_eq!(
            dragged_cue(&cues, 1, CueGrip::Body, -0.5, grid, Some(0.6)),
            Some((2.0, 3.0))
        );
        // Out of reach: by frames only.
        assert_eq!(
            dragged_cue(&cues, 1, CueGrip::Body, 0.5, grid, Some(0.6)),
            Some((3.5, 4.5))
        );
        assert_eq!(
            dragged_cue(&cues, 1, CueGrip::Out, 1.5, grid, Some(0.6)),
            Some((3.0, 5.5))
        );
        assert_eq!(
            dragged_cue(&cues, 1, CueGrip::In, -0.5, grid, Some(0.6)),
            Some((2.5, 4.0))
        );
        // The first clip has nothing before it to snap to (not the start).
        assert_eq!(
            dragged_cue(&cues, 0, CueGrip::Body, -0.5, grid, Some(0.6)),
            Some((0.5, 1.5))
        );
        assert_eq!(dragged_cue(&cues, 3, CueGrip::Body, 1.0, grid, None), None);
    }

    /// Checks that time and x coordinates round trip.
    #[test]
    fn time_round_trip() {
        let x = time_to_x(12.5, 20.0, 2.0);
        let seconds = x_to_time(x, 20.0, 2.0);
        assert!((seconds - 12.5).abs() < 1e-3);
    }

    /// Checks that x_to_time never returns a negative time.
    #[test]
    fn x_to_time_never_negative() {
        assert_eq!(x_to_time(0.0, 100.0, 1.0), 0.0);
    }

    /// NTSC shows drop-frame timecode with semicolons, as in Encore.
    #[test]
    fn timecode_ntsc() {
        assert_eq!(timecode(3723.5, 30000, 1001), "01;02;03;15");
        assert_eq!(timecode(6.0 * 1.001, 30000, 1001), "00;00;06;00");
        assert_eq!(timecode(-1.0, 30000, 1001), "00;00;00;00");
        assert_eq!(timecode(f64::NAN, 30000, 1001), "00;00;00;00");
    }

    /// PAL shows non-drop timecode with colons.
    #[test]
    fn timecode_pal() {
        assert_eq!(timecode(61.0, 25, 1), "00:01:01:00");
        assert_eq!(timecode(1.0, 0, 0), "00:00:00:00");
    }

    /// M6.1406: the dashes of no time have the shape of the time's (`--;--;--;--` where frames are dropped).
    #[test]
    fn no_time_has_the_times_shape() {
        assert_eq!(super::no_timecode(30000, 1001), "--;--;--;--");
        assert_eq!(super::no_timecode(24000, 1001), "--:--:--:--");
        assert_eq!(super::no_timecode(25, 1), "--:--:--:--");
    }

    /// M6.1406: on an HD Blu-ray the window says the times of a timeline in its title's frames, as the commands do
    /// (M6.1403): a chapter's time `timeline.addChapter` gives back and `timeline.list` lists is what the Timeline Viewer's
    /// and the Monitor's playhead read there, and the chapter's In in Properties; ← steps back a frame of the title; the
    /// subtitles the checks find too close are at the times their clips' sheet gives them; and every timecode the window
    /// shows (the ruler's too) has the title's shape. 1080p23.976 counts 24 frames a second without dropping any, 720p59.94
    /// 60 (M6.1415: without dropping any either, as Encore's, docs/encore-behavior.md 9.108), 1080i50 25. (The window said
    /// 29.97 drop-frame times on an NTSC disc: the chapter typed as 00:00:04:12 read 00;00;04;15.)
    #[test]
    fn the_window_says_an_hd_titles_times_as_the_commands_do() {
        #![allow(clippy::unwrap_used)]
        use crate::app::Selection;
        use crate::workspace::{DockLayout, Panel};
        use craft_behavior::Axis;
        use craft_behavior::dock::{Node, SplitSize};
        use disccraft_project::TimelineId;
        use egui::accesskit::Role;
        use serde_json::{Value, json};

        let dir = disccraft_test_support::TempDir::new("hd-title-times").unwrap();
        let srt = dir.join("words.srt");
        let words =
            "1\n00:00:01,000 --> 00:00:02,500\nHello\n\n2\n00:00:02,540 --> 00:00:08,000\nAgain\n";
        std::fs::write(&srt, words).unwrap();
        // (TV standard, HD format, the chapter's time, a frame before it, the separator.)
        let cases = [
            ("ntsc", "1080p23.976", "00:00:04:12", "00:00:04:11", ':'),
            ("ntsc", "720p59.94", "00:00:04:12", "00:00:04:11", ':'),
            ("pal", "1080i50", "00:00:04:12", "00:00:04:11", ':'),
        ];
        for (standard, video, typed, before, separator) in cases {
            let mut window = crate::ui_test::Window::new();
            window.app.language = crate::i18n::Language::En;
            window.ctx.enable_accesskit();
            window.runtime_keys = true;
            let _ = window.run("file.new", json!({ "kind": "bluRay" }));
            let _ = window.run("disc.setStandard", json!({ "standard": standard }));
            let _ = window.run("disc.setBlurayVideo", json!({ "video": video }));
            let made = window.run("timeline.create", json!({ "name": "Main" }));
            let id = made.get("timeline").and_then(Value::as_u64).unwrap();
            let imported = window.run("asset.import", json!({ "path": srt }));
            let asset = imported.get("asset").and_then(Value::as_u64).unwrap();
            let track = json!({ "timeline": id, "asset": asset });
            let _ = window.run("timeline.addSubtitleTrack", track);
            let added = window.run(
                "timeline.addChapter",
                json!({ "timeline": id, "timecode": typed }),
            );
            assert_eq!(
                added.get("timecode"),
                Some(&json!(typed)),
                "{video}: {added}"
            );
            let listed = window.run("timeline.list", json!({}));
            assert!(listed.to_string().contains(typed), "{video}: {listed}");

            // The Monitor and Properties above the Timeline Viewer.
            let above = Node::split(
                Axis::X,
                SplitSize::Ratio(0.5),
                Node::tabs(vec![Panel::Monitor], 0),
                Node::tabs(vec![Panel::Properties], 0),
            );
            let root = Node::split(
                Axis::Y,
                SplitSize::Ratio(0.5),
                above,
                Node::tabs(vec![Panel::TimelineViewer], 0),
            );
            window
                .app
                .dock
                .reset(&DockLayout::new(Some(root), Vec::new()));
            let timeline = TimelineId(id);
            window.app.select(Selection::Timeline(timeline));
            let _ = window.settle_timeline(id);
            let ticks = added.get("time").and_then(Value::as_i64).unwrap();
            let seconds = super::ticks_to_seconds(ticks);
            super::set_playhead_seconds(&window.ctx, timeline, seconds);
            let _ = window.settle();
            let playheads = |window: &crate::ui_test::Window| -> Vec<String> {
                let told = window.told().iter().map(|(_, node)| node);
                let times = told.filter(|node| {
                    node.role() == Role::SpinButton
                        && node.label() == Some(crate::i18n::tl!("Playhead"))
                });
                times
                    .map(|node| node.value().unwrap_or("").to_owned())
                    .collect()
            };
            // The Timeline Viewer's and the Monitor's.
            assert_eq!(playheads(&window), [typed, typed], "{video}");
            // Every timecode shown is the title's.
            let shape = |text: &str| {
                let bytes = text.as_bytes();
                bytes.len() == 11
                    && bytes.iter().enumerate().all(|(at, byte)| {
                        if at % 3 == 2 {
                            matches!(byte, b':' | b';')
                        } else {
                            byte.is_ascii_digit()
                        }
                    })
            };
            let shown: Vec<&String> = window
                .shown
                .iter()
                .map(|(text, _)| text)
                .filter(|text| shape(text))
                .collect();
            assert!(shown.len() > 2, "{video}: the ruler's {:?}", window.shown);
            assert!(
                shown
                    .iter()
                    .all(|text| !text.contains(if separator == ':' { ';' } else { ':' })),
                "{video}: {shown:?}"
            );

            // ← steps back a frame of the title.
            let _ = window.press(egui::Key::ArrowLeft, egui::Modifiers::NONE);
            assert_eq!(playheads(&window), [before, before], "{video}");

            // The chapter's In in Properties.
            window.app.chapter_focus = Some((timeline, 1));
            let _ = window.settle();
            let field = window.told_as(crate::i18n::tl!("In:"));
            assert_eq!(
                field.and_then(|field| field.value()),
                Some(typed),
                "{video}"
            );

            // The subtitles the checks find too close, at the times their clips' sheet gives.
            let checked = window.run("project.check", json!({}));
            let problems = checked.get("problems").and_then(Value::as_array).unwrap();
            let close = problems
                .iter()
                .find(|problem| problem.get("code") == Some(&json!("subtitleSpacing")))
                .and_then(|problem| problem.get("message").and_then(Value::as_str))
                .unwrap_or_else(|| panic!("{video}: {checked}"));
            let (_, first) = close.split_once(" the first ").unwrap();
            let (end, start) = first.split_once(" to ").unwrap();
            assert!(shape(end) && shape(start), "{video}: {close}");
            for (cue, time) in [(0, end), (1, start)] {
                let ctx = window.ctx.clone();
                window.app.choose_subtitle_clip(&ctx, (timeline, 0, cue));
                let _ = window.settle();
                assert!(window.shows(time), "{video}: {time} {:?}", window.shown);
            }
        }
    }

    /// M6.1415: on a DVD the window says a timeline's times in its first video clip's rate, as the commands do: on NTSC a
    /// clip of film (23.976 progressive video, Automatic) counts 24 frames a second without dropping any, so a chapter typed
    /// as 00:00:00:12 is half a second in, and `timeline.addChapter`, `timeline.list`, the Timeline Viewer's and the
    /// Monitor's playheads and the chapter's In in Properties all say 00:00:00:12; a 29.97 preset chosen for the clip makes
    /// them all 29.97 drop-frame at once (00;00;00;15). (The window and the commands said 00;00;00;12 for what was typed,
    /// two frames of 29.97 earlier.)
    #[test]
    fn the_window_says_a_dvd_timelines_times_as_the_commands_do() {
        #![allow(clippy::unwrap_used)]
        use crate::app::Selection;
        use crate::workspace::{DockLayout, Panel};
        use craft_behavior::Axis;
        use craft_behavior::dock::{Node, SplitSize};
        use disccraft_mpeg2venc::encoder::FrameRate as Rate;
        use disccraft_project::TimelineId;
        use egui::accesskit::Role;
        use serde_json::{Value, json};

        let dir = disccraft_test_support::TempDir::new("dvd-timeline-times").unwrap();
        let film = dir.join("film.m2v");
        let video = crate::title_formats::tests::progressive_720(Rate::Fps23_976, 36);
        std::fs::write(&film, video).unwrap();
        let mut window = crate::ui_test::Window::new();
        window.app.language = crate::i18n::Language::En;
        window.ctx.enable_accesskit();
        window.runtime_keys = true;
        let _ = window.run("file.new", json!({ "kind": "dvd" }));
        let imported = window.run("asset.import", json!({ "path": film }));
        let asset = imported.get("asset").and_then(Value::as_u64).unwrap();
        let made = window.run("timeline.create", json!({ "asset": asset }));
        let id = made.get("timeline").and_then(Value::as_u64).unwrap();
        let above = Node::split(
            Axis::X,
            SplitSize::Ratio(0.5),
            Node::tabs(vec![Panel::Monitor], 0),
            Node::tabs(vec![Panel::Properties], 0),
        );
        let root = Node::split(
            Axis::Y,
            SplitSize::Ratio(0.5),
            above,
            Node::tabs(vec![Panel::TimelineViewer], 0),
        );
        window
            .app
            .dock
            .reset(&DockLayout::new(Some(root), Vec::new()));
        let timeline = TimelineId(id);
        window.app.select(Selection::Timeline(timeline));
        let _ = window.settle_media();
        assert!(window.settle_timeline(id));
        let typed = "00:00:00:12";
        let added = window.run(
            "timeline.addChapter",
            json!({ "timeline": id, "timecode": typed }),
        );
        assert_eq!(added.get("timecode"), Some(&json!(typed)), "{added}");
        let ticks = added.get("time").and_then(Value::as_i64).unwrap();
        let half = disccraft_project::FrameRate::FPS_29_97.tick_of(15).0;
        assert_eq!(ticks, half);
        let playheads = |window: &crate::ui_test::Window| -> Vec<String> {
            let told = window.told().iter().map(|(_, node)| node);
            let times = told.filter(|node| {
                node.role() == Role::SpinButton
                    && node.label() == Some(crate::i18n::tl!("Playhead"))
            });
            times
                .map(|node| node.value().unwrap_or("").to_owned())
                .collect()
        };
        super::set_playhead_seconds(&window.ctx, timeline, super::ticks_to_seconds(ticks));
        window.app.chapter_focus = Some((timeline, 1));
        for (preset, shown) in [
            (None, typed),
            (Some(json!({ "asset": asset, "kbps": 7000 })), "00;00;00;15"),
        ] {
            if let Some(preset) = preset {
                let _ = window.run("asset.setTranscode", preset);
            }
            let _ = window.settle();
            let listed = window.run("timeline.list", json!({}));
            assert!(listed.to_string().contains(shown), "{shown}: {listed}");
            // The Timeline Viewer's and the Monitor's.
            assert_eq!(playheads(&window), [shown, shown]);
            let field = window.told_as(crate::i18n::tl!("In:"));
            assert_eq!(field.and_then(|field| field.value()), Some(shown));
        }
    }

    /// Checks marker hit tolerance.
    #[test]
    fn chapter_labels_translate_default_names_only() {
        assert!(chapter_label("Chapter 3", 0).contains('3'));
        assert!(chapter_label("", 4).contains('5'));
        assert_eq!(chapter_label("Opening", 1), "Opening");
        assert_eq!(chapter_label("Chapter One", 1), "Chapter One");
    }

    #[test]
    fn hit_marker_tolerance() {
        let markers = [10.0_f32, 20.0_f32, 30.0_f32];
        assert_eq!(hit_marker(&markers, 21.0, 2.0), Some(1));
        assert_eq!(hit_marker(&markers, 15.0, 2.0), None);
    }

    /// M6.1357, M6.1358: dragged clips snap as Encore CS6's do (docs/encore-behavior.md 9.97): an edge of one of them
    /// goes onto the nearest edge of its own track within the reach (the dragged clips' own edges as they were among them,
    /// so a short drag goes back), not onto another track's, the start of the timeline or a subtitle beside it unless
    /// Snap subtitle clips is on; farther, they go as dragged.
    #[test]
    fn clips_dragged_together_snap_to_the_nearest_edge() {
        let times = [
            (ClipPick::Video(0), 0.0, 3.0),
            (ClipPick::Video(1), 5.0, 8.0),
            (ClipPick::Video(2), 9.0, 12.0),
            (ClipPick::Cue(0, 0), 10.0, 11.0),
            (ClipPick::Cue(0, 1), 14.0, 15.0),
            (ClipPick::Audio(0, 0), 13.5, 20.0),
            (ClipPick::Audio(1, 0), 6.0, 7.0),
        ];
        let picks = BTreeSet::from([ClipPick::Video(0), ClipPick::Cue(0, 0)]);
        let near = |one: f64, other: f64| (one - other).abs() < 1e-9;
        let reach = (0.5, false);
        // The video clip's end to the next video clip's start.
        assert!(near(snapped_group_shift(&times, &picks, 1.8, reach), 2.0));
        // Not to the sound's start on another track (the subtitle clip's end would go there at 2.5; the video clip's end is
        // out of a shorter reach of the next one's start).
        assert!(near(
            snapped_group_shift(&times, &picks, 2.4, (0.3, false)),
            2.4
        ));
        // Out of reach: as dragged.
        assert!(near(snapped_group_shift(&times, &picks, 1.0, reach), 1.0));
        // A drag shorter than the reach goes back where it was.
        assert!(near(snapped_group_shift(&times, &picks, 0.4, reach), 0.0));
        assert!(near(snapped_group_shift(&times, &picks, -0.3, reach), 0.0));
        // One dragged clip's edge onto where another dragged one was: the second video clip's end to the third's start.
        let both = BTreeSet::from([ClipPick::Video(1), ClipPick::Video(2)]);
        assert!(near(snapped_group_shift(&times, &both, 1.3, reach), 1.0));
        // The subtitle beside a dragged subtitle clip only with Snap subtitle clips on.
        let cue = BTreeSet::from([ClipPick::Cue(0, 0)]);
        assert!(near(snapped_group_shift(&times, &cue, 2.8, reach), 2.8));
        assert!(near(
            snapped_group_shift(&times, &cue, 2.8, (0.5, true)),
            3.0
        ));
        // An audio clip to an edge of its own track only (the video clip's at 8.0 is another track's), its own among them.
        let sound = BTreeSet::from([ClipPick::Audio(1, 0)]);
        assert!(near(snapped_group_shift(&times, &sound, 1.6, reach), 1.6));
        assert!(near(snapped_group_shift(&times, &sound, 0.8, reach), 1.0));
    }

    /// M6.1428: the last frame of a timeline's video, drawn at the end of its bar, is read and decoded off the window's
    /// thread and drawn once it is made. The window's thread made it in the first pass after the timeline was opened in
    /// the viewer: 0.25 to 0.4 seconds for a 30-minute H.264 1080p video in a release build.
    #[test]
    fn a_clips_last_frame_is_made_off_the_windows_thread() {
        #![allow(clippy::unwrap_used)]
        use disccraft_mpeg2venc::encoder::FrameRate as Rate;
        use disccraft_test_support::LONGEST_WAIT;
        use std::time::{Duration, Instant};
        let dir = disccraft_test_support::TempDir::new("last-frame-off-thread").unwrap();
        let file = dir.join("Clip.m2v");
        let video = crate::title_formats::tests::progressive_720(Rate::Fps29_97, 30);
        std::fs::write(&file, video).unwrap();
        let mut window = crate::ui_test::Window::new();
        let project = &mut window.app.session.project;
        let asset = project.add_asset(&file).unwrap();
        let id = project.add_timeline(asset, None).unwrap();
        // Opened and its GOPs read, as the viewer finds a file some time after it is imported.
        disccraft_transcode::warm(&file);
        let began = Instant::now();
        while disccraft_transcode::warming(&file) {
            assert!(began.elapsed() < LONGEST_WAIT);
            std::thread::sleep(Duration::from_millis(5));
        }
        let _ = disccraft_transcode::groups(&file);
        window.app.wait_reads = false;
        window.app.wait_refresh = false;
        window.app.select(crate::app::Selection::Timeline(id));
        window
            .app
            .show_panel(crate::workspace::Panel::TimelineViewer);
        let before = disccraft_engine::frames_made_here();
        let began = Instant::now();
        let made = |window: &crate::ui_test::Window| {
            let mut made = window.app.last_frames.iter();
            made.find(|((of, _), _)| *of == asset.0)
                .map(|(_, made)| made.is_some())
        };
        while made(&window).is_none() {
            assert!(began.elapsed() < LONGEST_WAIT);
            let _ = window.pass(Vec::new());
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(made(&window), Some(true), "drawn once it is made");
        assert_eq!(
            disccraft_engine::frames_made_here() - before,
            0,
            "none made on the window's thread"
        );
    }

    /// M6.1652: a chapter given a time in the In of its sheet in Properties goes to the nearest GOP of the MPEG-2 clip
    /// (an HD file that a DVD converts), and where another chapter is on that GOP it stays where it was and the status
    /// bar says nothing, as in Encore CS6 (docs/encore-behavior.md 9.150). The status bar said the engine's English
    /// ("there is already a chapter at this GOP").
    #[test]
    fn a_chapter_typed_onto_a_gop_with_a_chapter_stays_quietly() {
        #![allow(clippy::unwrap_used)]
        use crate::i18n::tl;
        use disccraft_mpeg2venc::encoder::FrameRate as Rate;
        use egui::accesskit::{Action, Role};
        use serde_json::json;
        let dir = disccraft_test_support::TempDir::new("chapter-gop-taken").unwrap();
        let file = dir.join("Clip.m2v");
        // 60 frames with a GOP every 12: on frames 0, 12, 24, 36 and 48.
        let video = crate::title_formats::tests::progressive_720(Rate::Fps29_97, 60);
        std::fs::write(&file, video).unwrap();
        let mut window = crate::ui_test::Window::new();
        window.ctx.enable_accesskit();
        let project = &mut window.app.session.project;
        let asset = project.add_asset(&file).unwrap();
        let id = project.add_timeline(asset, None).unwrap();
        let rate = project.settings.frame_rate();
        for frame in [12, 24] {
            let time = rate.tick_of(frame).0;
            let _ = window.run(
                "timeline.addChapter",
                json!({"timeline": id.0, "time": time}),
            );
        }
        window.app.select(crate::app::Selection::Timeline(id));
        window
            .app
            .show_panel(crate::workspace::Panel::TimelineViewer);
        window.app.show_panel(crate::workspace::Panel::Properties);
        let frames = |window: &crate::ui_test::Window| -> Vec<i64> {
            let found = window.app.session.project.timeline(id).unwrap();
            let times = found.chapters.iter().map(|chapter| chapter.time);
            times.map(|time| rate.frame_at(time)).collect()
        };
        assert_eq!(frames(&window), [0, 12, 24]);
        // Frame 23: the GOP of frame 24 has a chapter (M6.1757: and it is less than 0.4 seconds from it). Frame 38: to the
        // GOP of frame 36 (M6.1757: 35 is less than 0.4 seconds after the chapter at 24, and stays).
        for (typed, want) in [
            ("00;00;00;23", [0, 12, 24]),
            ("00;00;01;05", [0, 12, 24]),
            ("00;00;01;08", [0, 24, 36]),
        ] {
            window.app.chapter_focus = Some((id, 1));
            window.app.status = "before".to_owned();
            let _ = window.settle();
            let field = window.told().iter().find(|(_, node)| {
                node.role() == Role::TextInput && node.label() == Some(tl!("In:"))
            });
            let field = field.map(|(field, _)| *field).unwrap();
            window.ask_of(field, Action::Focus);
            let _ = window.press(egui::Key::A, egui::Modifiers::COMMAND);
            let _ = window.pass(vec![egui::Event::Text(typed.to_owned())]);
            let _ = window.press(egui::Key::Enter, egui::Modifiers::NONE);
            let _ = window.settle();
            assert_eq!(frames(&window), want, "{typed}");
            assert!(
                !window.app.status.contains("already a chapter"),
                "{typed}: {}",
                window.app.status
            );
        }
    }

    /// M6.1439: a time typed at a playhead (the Timeline Viewer's, the Monitor's) that is not one says how one is written,
    /// in the window's language: it said the parser's English ("invalid timecode: …").
    #[test]
    fn a_typed_time_that_is_not_one_says_how_to_write_one() {
        #![allow(clippy::unwrap_used)]
        use crate::i18n::{Language, tl};
        let mut window = crate::ui_test::Window::new();
        window.app.language = Language::Ja;
        window.ctx.enable_accesskit();
        let id = disccraft_project::TimelineId(window.timeline_with_video());
        window.app.select(crate::app::Selection::Timeline(id));
        window
            .app
            .show_panel(crate::workspace::Panel::TimelineViewer);
        let _ = window.settle();
        let words = super::not_a_time("soon");
        assert!(!words.is_ascii() && words.contains("soon"), "{words}");
        // (Each playhead's time, where assistive technology is told it is.)
        let playheads: Vec<egui::Pos2> = window
            .told()
            .iter()
            .filter(|(_, node)| node.label() == Some(tl!("Playhead")))
            // (Not the Monitor's slider.)
            .filter(|(_, node)| node.role() == egui::accesskit::Role::SpinButton)
            .filter_map(|(_, node)| node.bounds())
            .map(|b| egui::pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32))
            .collect();
        assert_eq!(playheads.len(), 2, "the viewer's and the Monitor's");
        for at in playheads {
            window.app.status.clear();
            let _ = window.click_at(at, egui::PointerButton::Primary);
            let _ = window.press(egui::Key::A, egui::Modifiers::COMMAND);
            let _ = window.pass(vec![egui::Event::Text("soon".to_owned())]);
            let _ = window.press(egui::Key::Enter, egui::Modifiers::NONE);
            assert_eq!(window.app.status, words, "at {at:?}");
        }
    }

    /// M6.1489 (docs/encore-behavior.md 9.125): the Timeline Viewer's button that adds a chapter at the playhead (beside
    /// Timeline Display Settings) is Add Chapter, as Encore's tip (and the Monitor's); it was Add Chapter at Playhead.
    #[test]
    fn the_viewers_chapter_button_is_add_chapter() {
        let mut window = crate::ui_test::Window::new();
        window.app.language = crate::i18n::Language::En;
        window.ctx.enable_accesskit();
        let id = disccraft_project::TimelineId(window.timeline_with_video());
        window.app.select(crate::app::Selection::Timeline(id));
        window
            .app
            .show_panel(crate::workspace::Panel::TimelineViewer);
        let _ = window.settle();
        let rows = |name: &str| -> Vec<f64> {
            window
                .told()
                .iter()
                .filter(|(_, node)| node.label() == Some(name))
                .filter_map(|(_, node)| node.bounds())
                .map(|b| b.y0)
                .collect()
        };
        let settings = rows("Timeline Display Settings");
        assert_eq!(settings.len(), 1, "the viewer's header tools");
        let row = settings.first().copied().unwrap();
        let beside: Vec<f64> = rows("Add Chapter")
            .into_iter()
            .filter(|y| (y - row).abs() < 1.0)
            .collect();
        assert_eq!(beside.len(), 1, "{:?}", rows("Add Chapter"));
        assert!(rows("Add Chapter at Playhead").is_empty());
    }
}
