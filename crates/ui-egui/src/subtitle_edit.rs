//! Encore's five subtitle buttons in the Monitor, right of the safe-area button: go to the previous / next subtitle,
//! trim a subtitle's in / out point to the current time, and add a subtitle at the current time, which is then typed
//! on the monitor. A subtitle on the monitor can be double-clicked to change its text. The behaviour follows what
//! Encore CS6 does (docs/encore-subtitles.md):
//!
//! - previous / next go to the start of the nearest subtitle starting before / after the current time;
//! - the trims work only while the playhead is inside a subtitle, and leave it at least 13 frames long; the out
//!   point is the current frame (the subtitle ends before it);
//! - a subtitle is added only where the default two seconds fit before the next subtitle;
//! - previous / next also choose the subtitle clip they go to (M6.1303), as a click on it in the timeline does;
//! - while typing, Enter starts a new line; Esc or a click elsewhere ends typing and keeps the text; a
//!   double-clicked subtitle starts with all its text selected;
//! - while typing, the five buttons are greyed out, and the clip in the timeline shows the text as it is typed, its
//!   lines one after another (M6.1303; they could be pressed, which ended typing, and the clip changed when typing
//!   ended, to its first line);
//! - a subtitle is typed in its text frame, shown with its eight handles, and an added one is left aligned at the
//!   bottom of the title-safe area (M6.1306: it was typed in a box at the bottom middle and centred); the frame of the
//!   subtitle clip chosen in the timeline shows on the monitor while it is shown there, stays chosen when typing
//!   ends, and is moved by dragging it or resized by its handles, for that subtitle only.
//!
//! The buttons act on the subtitle track shown in the monitor (the first track when none was picked) and are greyed
//! out when there is no subtitle track or nothing for them to do. Edits go through the engine's `subtitle.addCue` /
//! `subtitle.setCue` (undoable); the first edit copies the subtitle file's cues into the project and leaves the file
//! as it is.

use crate::DiscCraftApp;
use crate::i18n::tl;
use crate::timeline_view::{seconds_to_ticks, set_playhead_seconds, ticks_to_seconds};
use crate::tool_icons::Glyph;
use crate::widgets::CraftTips as _;
use disccraft_project::{CueLook, TimelineId};
use egui::{Rect, Ui, pos2, vec2};
use serde_json::{Value, json};

/// Ticks per second (`filmcraft-time`).
const TICKS_PER_SECOND: i128 = 254_016_000_000;

/// The eight handles of a subtitle's text frame on the Monitor, as Encore's box has them: where each stands on the frame
/// (0 its left or top, 1 its right or bottom) and which of its edges it drags (left, top, right, bottom).
const FRAME_HANDLES: [((f32, f32), [bool; 4]); 8] = [
    ((0.0, 0.0), [true, true, false, false]),
    ((0.5, 0.0), [false, true, false, false]),
    ((1.0, 0.0), [false, true, true, false]),
    ((1.0, 0.5), [false, false, true, false]),
    ((1.0, 1.0), [false, false, true, true]),
    ((0.5, 1.0), [false, false, false, true]),
    ((0.0, 1.0), [true, false, false, true]),
    ((0.0, 0.5), [true, false, false, false]),
];

/// The side of a text frame's handle.
const FRAME_HANDLE: egui::Vec2 = vec2(7.0, 7.0);

/// A subtitle's text frame ([`CueLook::frame`]'s units) where it lies on `screen`, the picture on the Monitor.
pub(crate) fn frame_rect(frame: [u16; 4], screen: Rect) -> Rect {
    let units = f32::from(CueLook::FRAME_UNITS);
    let [left, top, right, bottom] = frame.map(f32::from);
    let at = |x: f32, y: f32| {
        pos2(
            screen.min.x + screen.width() * x / units,
            screen.min.y + screen.height() * y / units,
        )
    };
    Rect::from_min_max(at(left, top), at(right, bottom))
}

/// `start` (a valid frame) moved by `(dx, dy)` in [`CueLook::frame`]'s units, or with `handle` (of [`FRAME_HANDLES`])
/// the edges that handle drags, kept inside the picture and at least [`CueLook::SMALLEST_FRAME`] wide and high.
pub(crate) fn dragged_frame(
    start: [u16; 4],
    handle: Option<usize>,
    (dx, dy): (i32, i32),
) -> [u16; 4] {
    let units = i32::from(CueLook::FRAME_UNITS);
    let least = i32::from(CueLook::SMALLEST_FRAME);
    let [left, top, right, bottom] = start.map(i32::from);
    let edges = match handle.and_then(|handle| FRAME_HANDLES.get(handle)) {
        // The whole frame, as far as the picture's edges.
        None => {
            let dx = dx.max(-left).min(units - right);
            let dy = dy.max(-top).min(units - bottom);
            [left + dx, top + dy, right + dx, bottom + dy]
        }
        Some((_, [drags_left, drags_top, drags_right, drags_bottom])) => {
            let moved = |edge: i32, by: i32, drags: bool, (low, high): (i32, i32)| {
                if drags {
                    edge.saturating_add(by).max(low).min(high)
                } else {
                    edge
                }
            };
            [
                moved(left, dx, *drags_left, (0, right - least)),
                moved(top, dy, *drags_top, (0, bottom - least)),
                moved(right, dx, *drags_right, (left + least, units)),
                moved(bottom, dy, *drags_bottom, (top + least, units)),
            ]
        }
    };
    edges.map(|edge| u16::try_from(edge.max(0).min(units)).unwrap_or(0))
}

/// A text frame being dragged on the Monitor: the subtitle's (its number among the file's), where it was, the handle
/// (`None`: the whole frame) and where it is now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct FrameDrag {
    cue: usize,
    start: [u16; 4],
    handle: Option<usize>,
    now: [u16; 4],
}

/// Draws a subtitle's text frame `rect` with its eight handles, as Encore shows a subtitle's box, cut to `clip`.
fn paint_frame(painter: &egui::Painter, rect: Rect) {
    let line = egui::Stroke::new(crate::theme::HAIRLINE, crate::theme::GUIDE_ACCENT.get());
    painter.rect_stroke(rect, 0.0, line, egui::StrokeKind::Middle);
    for (at, _) in FRAME_HANDLES {
        let handle = Rect::from_center_size(
            rect.min + vec2(rect.width() * at.0, rect.height() * at.1),
            FRAME_HANDLE,
        );
        painter.rect_filled(handle, 0.0, crate::theme::ON_CONTENT);
        painter.rect_stroke(handle, 0.0, line, egui::StrokeKind::Inside);
    }
}

/// The pointer's cursor over a handle (of [`FRAME_HANDLES`]) of a text frame.
fn handle_cursor(handle: usize) -> egui::CursorIcon {
    match handle {
        0 | 4 => egui::CursorIcon::ResizeNwSe,
        2 | 6 => egui::CursorIcon::ResizeNeSw,
        1 | 5 => egui::CursorIcon::ResizeVertical,
        _ => egui::CursorIcon::ResizeHorizontal,
    }
}

/// One of the Monitor's subtitle buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SubtitleButton {
    Previous,
    Next,
    TrimIn,
    TrimOut,
    Add,
}

impl SubtitleButton {
    /// The buttons in Encore's order.
    pub(crate) const ALL: [Self; 5] = [
        Self::Previous,
        Self::Next,
        Self::TrimIn,
        Self::TrimOut,
        Self::Add,
    ];

    fn glyph(self) -> Glyph {
        match self {
            Self::Previous => Glyph::SubtitlePrevious,
            Self::Next => Glyph::SubtitleNext,
            Self::TrimIn => Glyph::SubtitleTrimIn,
            Self::TrimOut => Glyph::SubtitleTrimOut,
            Self::Add => Glyph::SubtitleAdd,
        }
    }

    fn tooltip(self) -> &'static str {
        match self {
            Self::Previous => tl!("Previous Subtitle"),
            Self::Next => tl!("Next Subtitle"),
            Self::TrimIn => tl!("Trim Subtitle In Point to Here"),
            Self::TrimOut => tl!("Trim Subtitle Out Point to Here"),
            Self::Add => tl!("Add Subtitle"),
        }
    }
}

/// What a button does now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SubtitleStep {
    /// Move the playhead to this time (ticks) and choose this subtitle (its place among the track's), the one starting
    /// there.
    Go(i64, usize),
    /// Move this subtitle's in point to the current time.
    TrimIn(usize),
    /// Move this subtitle's out point to the current time.
    TrimOut(usize),
    /// Add a subtitle from the current time to this time (ticks).
    Add(i64),
}

/// The shortest subtitle a trim button leaves, in frames at `num` / `den` frames a second. Encore CS6 greys the trims
/// out until more than 0.4 seconds stay: 13 frames in NTSC and 11 in PAL (dragging a subtitle's edge stops one frame
/// shorter, at 12 and 10).
pub(crate) fn min_subtitle_frames(num: u32, den: u32) -> i64 {
    // The nominal rate (30 for 29.97): `as` is exact for a frame rate.
    let nominal = (f64::from(num) / f64::from(den.max(1))).round() as i64;
    nominal.saturating_mul(2) / 5 + 1
}

/// What `button` does at `now` (ticks) on a track's subtitles (`(start, end)` in ticks, sorted by start), or `None`
/// when it has nothing to do, as Encore CS6 decides it (`frame` is one frame, `added` the length of an added
/// subtitle and `shortest` the shortest subtitle a trim leaves, in ticks):
///
/// - previous / next: the start of the last subtitle starting before now / the first starting after, and that subtitle.
///   A subtitle file's
///   times are not on frames: the start is the first frame that shows the subtitle (M6.1000: the time itself is between
///   two frames, and from there the nearest frame can be the one before it, so that Next went to the same subtitle
///   again and again);
/// - trim in / out: only inside a subtitle, and only when at least `shortest` ([`min_subtitle_frames`]) is left of it (the out
///   point is the current frame, so the subtitle ends before it);
/// - add: where no subtitle is shown and `added` fits before the next one.
pub(crate) fn subtitle_step(
    button: SubtitleButton,
    cues: &[(i64, i64)],
    now: i64,
    (frame, added, shortest): (i64, i64, i64),
) -> Option<SubtitleStep> {
    let under = cues
        .iter()
        .enumerate()
        .find(|(_, (start, end))| *start <= now && now < *end)
        .map(|(index, &(start, end))| (index, start, end));
    let one = frame.max(1);
    let first_frame = |start: i64| {
        // (Times that went through seconds and back are a tick or so off.)
        let frames = start.saturating_sub(one / 1000).div_euclid(one);
        let over = start.saturating_sub(frames.saturating_mul(one)) > one / 1000;
        frames.saturating_add(i64::from(over)).saturating_mul(one)
    };
    match button {
        SubtitleButton::Previous => cues
            .iter()
            .enumerate()
            .map(|(index, &(start, _))| (first_frame(start), index))
            .filter(|&(start, _)| start < now)
            .max()
            .map(|(start, index)| SubtitleStep::Go(start, index)),
        SubtitleButton::Next => cues
            .iter()
            .enumerate()
            .map(|(index, &(start, _))| (first_frame(start), index))
            .filter(|&(start, _)| start > now)
            .min()
            .map(|(start, index)| SubtitleStep::Go(start, index)),
        SubtitleButton::TrimIn => under
            // Less than a frame after its start (a subtitle file's times are not on frames) is its start.
            .filter(|&(_, start, end)| {
                now.saturating_sub(start) >= frame && end.saturating_sub(now) >= shortest
            })
            .map(|(index, _, _)| SubtitleStep::TrimIn(index)),
        SubtitleButton::TrimOut => under
            .filter(|&(_, start, _)| now.saturating_sub(start) >= shortest)
            .map(|(index, _, _)| SubtitleStep::TrimOut(index)),
        SubtitleButton::Add => {
            let end = now.saturating_add(added);
            let fits = cues
                .iter()
                .map(|&(start, _)| start)
                .filter(|&start| start > now)
                .min()
                .is_none_or(|next| next >= end);
            (under.is_none() && fits).then_some(SubtitleStep::Add(end))
        }
    }
}

/// `seconds` on the frame grid (`num` / `den` frames a second), in ticks.
pub(crate) fn frame_ticks(seconds: f64, num: u32, den: u32) -> i64 {
    if !seconds.is_finite() || num == 0 || den == 0 {
        return 0;
    }
    // `as` saturates; a playhead is far inside the range.
    let frames = (seconds * f64::from(num) / f64::from(den)).round() as i128;
    let ticks = frames.saturating_mul(TICKS_PER_SECOND * i128::from(den)) / i128::from(num);
    i64::try_from(ticks).unwrap_or(0)
}

/// A subtitle being typed on the monitor.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SubtitleEdit {
    pub(crate) timeline: TimelineId,
    pub(crate) track: usize,
    /// Its number among the file's subtitles.
    pub(crate) cue: usize,
    pub(crate) text: String,
    /// The text before typing (Esc goes back to it; an unchanged text is not sent).
    pub(crate) original: String,
    /// Give the text box the keyboard on its first frame.
    pub(crate) focus: bool,
    /// Start with all the text selected (a double-clicked subtitle, as in Encore).
    pub(crate) select_all: bool,
}

impl DiscCraftApp {
    /// The subtitle track the Monitor's subtitle buttons act on: the one shown in the monitor, else the first.
    pub(crate) fn subtitle_target(&self, timeline: TimelineId) -> Option<usize> {
        let tracks = &self.session.project.timeline(timeline)?.subtitles;
        let track = self.shown_subtitle(timeline).unwrap_or(0);
        (track < tracks.len()).then_some(track)
    }

    /// A subtitle track's cues as `(start, end)` ticks on its timeline.
    fn subtitle_spans(&mut self, timeline: TimelineId, track: usize) -> Vec<(i64, i64)> {
        self.track_cues(timeline, track)
            .iter()
            .map(|cue| (seconds_to_ticks(cue.start), seconds_to_ticks(cue.end)))
            .collect()
    }

    /// The five subtitle buttons from `at` (left edge, 24-point squares 2 apart) for timeline `id` at `now`
    /// (seconds) on a `num` / `den` frame grid.
    pub(crate) fn subtitle_buttons(
        &mut self,
        ui: &mut Ui,
        at: egui::Pos2,
        id: TimelineId,
        now: f64,
        (num, den): (u32, u32),
    ) {
        // M6.1522: a disc's subtitle pictures go on the disc as they are: none is added or trimmed there (the engine
        // refuses it), and they have no clips to go to.
        let target = self
            .subtitle_target(id)
            .filter(|track| self.picture_track_path(id, *track).is_none());
        let cues = target
            .map(|track| self.subtitle_spans(id, track))
            .unwrap_or_default();
        let now_ticks = frame_ticks(now, num, den);
        // One frame, and Encore's two seconds on the frame grid (60 frames in NTSC, 50 in PAL).
        let frame = frame_ticks(f64::from(den) / f64::from(num.max(1)), num, den).max(1);
        // `as` is exact for a second's count of frames.
        // The preference's length (Encore: Subtitle Duration), two seconds unless changed.
        let added_frames = (f64::from(self.timeline_prefs.subtitle_seconds.max(1)) * f64::from(num)
            / f64::from(den.max(1)))
        .round() as i64;
        let added = frame.saturating_mul(added_frames);
        let shortest = frame.saturating_mul(min_subtitle_frames(num, den));
        // M6.1303: Encore greys the five out while a subtitle is typed (docs/encore-subtitles.md 2.); a click on one
        // ends typing, as a click anywhere else does.
        let typing = self
            .subtitle_edit
            .as_ref()
            .is_some_and(|edit| edit.timeline == id);
        let mut pressed = None;
        for (index, button) in SubtitleButton::ALL.into_iter().enumerate() {
            // `as` is exact for five buttons.
            let rect = Rect::from_min_size(
                pos2(at.x + index as f32 * 26.0, at.y),
                crate::theme::BAR_SQUARE,
            );
            let step = target
                .filter(|_| !typing)
                .and_then(|_| subtitle_step(button, &cues, now_ticks, (frame, added, shortest)));
            if subtitle_button(ui, rect, button, step.is_some())
                && let (Some(track), Some(step)) = (target, step)
            {
                pressed = Some((track, step));
            }
        }
        if let Some((track, step)) = pressed {
            self.run_subtitle_step(ui.ctx(), (id, track), step, now_ticks);
        }
    }

    fn run_subtitle_step(
        &mut self,
        ctx: &egui::Context,
        (id, track): (TimelineId, usize),
        step: SubtitleStep,
        now: i64,
    ) {
        // The subtitle's number among the file's.
        let cues = self.track_cues(id, track);
        let number = |cue: usize| cues.get(cue).map(|cue| cue.number);
        match step {
            SubtitleStep::Go(time, cue) => {
                set_playhead_seconds(ctx, id, ticks_to_seconds(time));
                // M6.1740: while it plays, it plays on from there, however near (Encore CS6, docs/encore-behavior.md
                // 9.155: `note_playhead_put`).
                self.note_playhead_put(crate::monitor_show::OnMonitor::Timeline(id));
                // M6.1303: and the subtitle clip there is chosen, as in Encore (docs/encore-subtitles.md 1.): the
                // Properties panel shows it, and Edit ▸ Clear takes it off.
                self.choose_subtitle_clip(ctx, (id, track, cue));
            }
            SubtitleStep::TrimIn(cue) => {
                let _ = self.run_track_command(
                    "subtitle.setCue",
                    (id, track),
                    &json!({ "cue": number(cue), "start": now }),
                );
            }
            SubtitleStep::TrimOut(cue) => {
                let _ = self.run_track_command(
                    "subtitle.setCue",
                    (id, track),
                    &json!({ "cue": number(cue), "end": now }),
                );
            }
            SubtitleStep::Add(end) => {
                self.stop_playback();
                let added = self.run_track_command(
                    "subtitle.addCue",
                    (id, track),
                    &json!({ "start": now, "end": end }),
                );
                let cue = added
                    .as_ref()
                    .and_then(|value| value.get("cue"))
                    .and_then(Value::as_u64)
                    .and_then(|cue| usize::try_from(cue).ok());
                if let Some(cue) = cue {
                    // Show the new subtitle while it is typed, and choose it: its frame stays chosen when typing
                    // ends, as in Encore (M6.1306).
                    set_playhead_seconds(ctx, id, ticks_to_seconds(now));
                    self.choose_typed_clip(ctx, (id, track), cue);
                    self.subtitle_edit = Some(SubtitleEdit {
                        timeline: id,
                        track,
                        cue,
                        text: String::new(),
                        original: String::new(),
                        focus: true,
                        select_all: false,
                    });
                }
            }
        }
    }

    /// Chooses subtitle clip `cue` (its number among the file's) of `track`, the one being typed (M6.1306: its frame
    /// stays chosen when typing ends, as in Encore).
    fn choose_typed_clip(
        &mut self,
        ctx: &egui::Context,
        (id, track): (TimelineId, usize),
        cue: usize,
    ) {
        let place = self
            .track_cues(id, track)
            .iter()
            .position(|shown| shown.number == cue);
        if let Some(place) = place {
            self.choose_subtitle_clip(ctx, (id, track, place));
        }
    }

    /// Starts typing the subtitle shown at `seconds` on timeline `id` (a double-click on it in the monitor).
    pub(crate) fn edit_shown_subtitle(
        &mut self,
        ctx: &egui::Context,
        id: TimelineId,
        seconds: f64,
    ) {
        let Some(track) = self.subtitle_target(id) else {
            return;
        };
        let cues = self.track_cues(id, track);
        let Some((cue, text)) =
            crate::subtitles::cue_at(&cues, seconds).map(|cue| (cue.number, cue.text.clone()))
        else {
            return;
        };
        self.choose_typed_clip(ctx, (id, track), cue);
        self.stop_playback();
        self.subtitle_edit = Some(SubtitleEdit {
            timeline: id,
            track,
            cue,
            original: text.clone(),
            text,
            focus: true,
            select_all: true,
        });
    }

    /// The look of the subtitle being typed: its own, else that of an added one.
    fn typed_look(&mut self) -> CueLook {
        let Some((timeline, track, cue)) = self
            .subtitle_edit
            .as_ref()
            .map(|edit| (edit.timeline, edit.track, edit.cue))
        else {
            return CueLook::added();
        };
        self.track_cues(timeline, track)
            .iter()
            .find(|shown| shown.number == cue)
            .map_or_else(CueLook::added, |shown| shown.look)
    }

    /// The text box for the subtitle being typed, in its text frame on `screen` (the picture; drawing is cut to
    /// `clip`). As in Encore, Enter starts a new line, and Esc or a click elsewhere ends typing and keeps the text.
    /// M6.1306: the frame shows with its handles, as Encore's box, and the lines are set to the subtitle's side and
    /// stand on the frame's bottom (an added subtitle: left aligned in the title-safe area); it was a box at the bottom
    /// middle, centred.
    // egui's text field over the picture, at the subtitle's own size and set as the subtitle shows.
    #[allow(clippy::disallowed_types)]
    pub(crate) fn subtitle_edit_box(&mut self, ui: &mut Ui, (screen, clip): (Rect, Rect)) {
        let look = self.typed_look();
        let Some(edit) = self.subtitle_edit.as_mut() else {
            return;
        };
        let frame = frame_rect(look.area(), screen);
        let size = (screen.height() / 18.0).clamp(10.0, 40.0);
        // `as` is exact for the few lines a subtitle holds.
        let lines = edit.text.split('\n').count().clamp(1, 4) as f32;
        let height = size * 1.35 * lines + 10.0;
        let width = frame.width().max(120.0);
        let side = look.justify.unwrap_or_default();
        let left = match side {
            disccraft_project::SubtitleJustify::Left => frame.min.x,
            disccraft_project::SubtitleJustify::Center => frame.center().x - width / 2.0,
            disccraft_project::SubtitleJustify::Right => frame.max.x - width,
        };
        // Between the frame's top and its bottom as the subtitle's alignment puts it (at the bottom unless it has its own).
        let top = frame.min.y + (frame.height() - height) * f32::from(look.vertical()) / 100.0;
        let rect = Rect::from_min_size(pos2(left, top), vec2(width, height));
        paint_frame(&ui.painter().with_clip_rect(clip), frame);
        let align = match side {
            disccraft_project::SubtitleJustify::Left => egui::Align2::LEFT_TOP,
            disccraft_project::SubtitleJustify::Center => egui::Align2::CENTER_TOP,
            disccraft_project::SubtitleJustify::Right => egui::Align2::RIGHT_TOP,
        };
        let id = ui.scope_id().with("monitor_subtitle_edit");
        let response = ui.put(
            rect,
            egui::TextEdit::multiline(&mut edit.text)
                .id(id)
                .font(egui::FontId::proportional(size))
                .align(align)
                .desired_rows(1)
                .hint_text(tl!("Type the subtitle")),
        );
        crate::accessible::name_field(&response, tl!("Subtitle"));
        // M6.1303: the timeline's clip shows the text as it is typed (drawn before this box in a frame).
        if response.changed() {
            ui.ctx().request_repaint();
        }
        if edit.focus {
            response.request_focus();
            edit.focus = false;
            if edit.select_all {
                edit.select_all = false;
                let end = edit.text.chars().count();
                let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
                state
                    .cursor
                    .set_char_range(Some(egui::text::CCursorRange::two(
                        egui::text::CCursor::new(0),
                        egui::text::CCursor::new(end),
                    )));
                state.store(ui.ctx(), id);
            }
            return;
        }
        if response.lost_focus() {
            self.finish_subtitle_edit();
        }
    }

    /// The text frame of the subtitle clip chosen in the Timeline Viewer while timeline `id` shows it at `seconds` on the
    /// Monitor (M6.1306, as Encore shows a chosen subtitle's box with its eight handles), on `screen` (the picture;
    /// drawing is cut to `clip`): dragged, the frame moves, and a handle drags its edges; the subtitle is set in its new
    /// frame, its own, when the button is let go (one Ctrl+Z). A double-click inside types its text. False when no
    /// text subtitle shown there is chosen.
    pub(crate) fn subtitle_frame_box(
        &mut self,
        ui: &mut Ui,
        (screen, clip): (Rect, Rect),
        id: TimelineId,
        seconds: f64,
    ) -> bool {
        let shown = self.shown_subtitle(id);
        let Some((track, place)) = self
            .cue_focus
            .filter(|(timeline, track, _)| *timeline == id && Some(*track) == shown)
            .map(|(_, track, place)| (track, place))
        else {
            return false;
        };
        let cues = self.track_cues(id, track);
        let Some((cue, area)) = cues
            .get(place)
            .filter(|cue| cue.image.is_none() && cue.start <= seconds && seconds < cue.end)
            .map(|cue| (cue.number, cue.look.area()))
        else {
            return false;
        };
        let key = ui.scope_id().with("monitor_subtitle_frame");
        let dragging = ui
            .data(|data| data.get_temp::<FrameDrag>(key))
            .filter(|drag| drag.cue == cue);
        let rect = frame_rect(dragging.map_or(area, |drag| drag.now), screen);
        let body = ui
            .interact(rect, key.with("body"), egui::Sense::click_and_drag())
            .named(tl!("Subtitle"), (true, false))
            .tip(tl!(
                "Drag to move the subtitle's frame. Double-click to change its text"
            ));
        if body.hovered() || body.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Move);
        }
        let mut drags = vec![(None, body.clone())];
        for (handle, (at, _)) in FRAME_HANDLES.iter().enumerate() {
            let around = Rect::from_center_size(
                rect.min + vec2(rect.width() * at.0, rect.height() * at.1),
                FRAME_HANDLE * 2.0,
            );
            let response = ui
                .interact(around, key.with(("handle", handle)), egui::Sense::drag())
                .named(tl!("Resize the subtitle's frame"), (true, false));
            if response.hovered() || response.dragged() {
                ui.ctx().set_cursor_icon(handle_cursor(handle));
            }
            drags.push((Some(handle), response));
        }
        paint_frame(&ui.painter().with_clip_rect(clip), rect);
        let origin = ui.input(|input| input.pointer.press_origin());
        let units = f32::from(CueLook::FRAME_UNITS);
        for (handle, response) in drags {
            if response.drag_started() {
                let drag = FrameDrag {
                    cue,
                    start: area,
                    handle,
                    now: area,
                };
                ui.data_mut(|data| data.insert_temp(key, drag));
            }
            if let (true, Some(mut drag), Some(origin), Some(now)) = (
                response.dragged(),
                ui.data(|data| data.get_temp::<FrameDrag>(key)),
                origin,
                response.interact_pointer_pos(),
            ) {
                let moved = now - origin;
                // `as` saturates; a drag is far inside the range.
                let by = (
                    (moved.x / screen.width().max(1.0) * units).round() as i32,
                    (moved.y / screen.height().max(1.0) * units).round() as i32,
                );
                drag.now = dragged_frame(drag.start, drag.handle, by);
                ui.data_mut(|data| data.insert_temp(key, drag));
            }
            if response.drag_stopped() {
                let drag = ui.data_mut(|data| data.remove_temp::<FrameDrag>(key));
                if let Some(drag) = drag.filter(|drag| drag.cue == cue && drag.now != drag.start) {
                    let _ = self.run_track_command(
                        "subtitle.setCue",
                        (id, track),
                        &json!({ "cue": cue, "frame": drag.now }),
                    );
                }
            }
        }
        if body.double_clicked() {
            self.edit_shown_subtitle(ui.ctx(), id, seconds);
        }
        true
    }

    /// Keeps the typed text (when it changed) and stops typing.
    pub(crate) fn finish_subtitle_edit(&mut self) {
        let Some(edit) = self.subtitle_edit.take() else {
            return;
        };
        if edit.text != edit.original {
            let _ = self.run_track_command(
                "subtitle.setCue",
                (edit.timeline, edit.track),
                &json!({ "cue": edit.cue, "text": edit.text }),
            );
        }
    }

    /// Stops typing a subtitle of another timeline than the one in the monitor (its box is not shown there).
    pub(crate) fn drop_stale_subtitle_edit(&mut self, shown: Option<TimelineId>) {
        if self
            .subtitle_edit
            .as_ref()
            .is_some_and(|edit| Some(edit.timeline) != shown)
        {
            self.finish_subtitle_edit();
        }
    }
}

/// One subtitle button: its glyph (dimmed when it has nothing to do) and Encore's tooltip. True when clicked.
fn subtitle_button(ui: &mut Ui, rect: Rect, button: SubtitleButton, enabled: bool) -> bool {
    let response = ui
        .interact(
            rect,
            ui.scope_id()
                .with(("monitor_subtitle_button", button as u8)),
            if enabled {
                egui::Sense::click()
            } else {
                egui::Sense::hover()
            },
        )
        .named(button.tooltip(), (enabled, false))
        .tip(button.tooltip());
    // Encore's bar (M6.476): a raised box and a gold icon under the pointer.
    let hovered = enabled && response.hovered();
    if hovered {
        crate::theme::hover_box(ui.painter(), rect.shrink2(crate::theme::BAR_BOX_INSET));
    }
    let color = if hovered {
        crate::theme::HOVER_ICON.get()
    } else if enabled {
        crate::theme::BAR_ICON.get()
    } else {
        ui.visuals().weak_text_color().gamma_multiply(0.6)
    };
    crate::tool_icons::paint(
        ui.painter(),
        Rect::from_center_size(rect.center(), crate::theme::BAR_ICON_SIZE),
        button.glyph(),
        color,
    );
    enabled && response.clicked()
}

#[cfg(test)]
mod tests {
    use super::{SubtitleButton, SubtitleStep, frame_ticks, min_subtitle_frames, subtitle_step};

    const S: i64 = 254_016_000_000;

    /// As Encore CS6 does it: previous / next go to subtitle starts; the trims work only inside a subtitle and leave
    /// 13 frames; adding needs a time with no subtitle and two seconds before the next one.
    #[test]
    fn each_button_knows_what_it_does_now() {
        use SubtitleButton::{Next, Previous, TrimIn, TrimOut};
        // NTSC frames: subtitles at frames 0..60 and 150..210, as measured in Encore.
        let f = 8_475_667_200_i64;
        let cues = [(0, 60 * f), (150 * f, 210 * f)];
        let at = |button, frame: i64| subtitle_step(button, &cues, frame * f, (f, 60 * f, 13 * f));

        // M6.1303: with the subtitle they go to.
        assert_eq!(at(Previous, 105), Some(SubtitleStep::Go(0, 0)));
        assert_eq!(at(Previous, 150), Some(SubtitleStep::Go(0, 0)));
        assert_eq!(at(Previous, 151), Some(SubtitleStep::Go(150 * f, 1)));
        assert_eq!(at(Previous, 0), None);
        assert_eq!(at(Next, 0), Some(SubtitleStep::Go(150 * f, 1)));
        assert_eq!(at(Next, 30), Some(SubtitleStep::Go(150 * f, 1)));
        assert_eq!(at(Next, 150), None);

        // Inside the first subtitle: the in point up to frame 47 (13 frames stay), the out point from frame 13.
        assert_eq!(at(TrimIn, 30), Some(SubtitleStep::TrimIn(0)));
        assert_eq!(at(TrimIn, 47), Some(SubtitleStep::TrimIn(0)));
        assert_eq!(at(TrimIn, 48), None);
        assert_eq!(at(TrimIn, 0), None);
        assert_eq!(at(TrimOut, 12), None);
        assert_eq!(at(TrimOut, 13), Some(SubtitleStep::TrimOut(0)));
        assert_eq!(at(TrimOut, 59), Some(SubtitleStep::TrimOut(0)));
        // Between subtitles and after the last nothing trims.
        for frame in [60, 105, 300] {
            assert_eq!(at(TrimIn, frame), None);
            assert_eq!(at(TrimOut, frame), None);
        }
    }

    /// M6.1000: a subtitle file's times lie between frames: Next and Previous go to the first frame that shows the
    /// subtitle, each press one subtitle further (from the time itself, the nearest frame could be the one before it,
    /// and Next stayed where it was).
    #[test]
    fn next_goes_on_from_a_subtitle_that_starts_between_frames() {
        use SubtitleButton::{Next, Previous};
        // NTSC: 1.010 s is 30.27 frames, 2.000 s 59.94, 3.003 s frame 90.
        let f = 8_475_667_200_i64;
        let ms = S / 1000;
        let cues = [
            (1010 * ms, 1900 * ms),
            (2000 * ms, 2900 * ms),
            (3003 * ms, 4000 * ms),
        ];
        let walk = |button, from: i64| {
            let (mut now, mut seen) = (from * f, Vec::new());
            while let Some(SubtitleStep::Go(to, _)) =
                subtitle_step(button, &cues, now, (f, 60 * f, 13 * f))
            {
                // Where the playhead is set, as seconds, and back on the frame grid.
                #[allow(clippy::cast_precision_loss)]
                let seconds = to as f64 / S as f64;
                now = frame_ticks(seconds, 30_000, 1001);
                seen.push(now / f);
                assert!(seen.len() < 9, "{seen:?}");
            }
            seen
        };
        assert_eq!(walk(Next, 0), [31, 60, 90]);
        assert_eq!(walk(Previous, 120), [90, 60, 31]);
    }

    /// Adding, as Encore CS6 does it: not on a subtitle, and two seconds must fit before the next one.
    #[test]
    fn a_subtitle_is_added_where_two_seconds_fit() {
        use SubtitleButton::{Add, Previous};
        let f = 8_475_667_200_i64;
        let cues = [(0, 60 * f), (150 * f, 210 * f)];
        let at = |button, frame: i64| subtitle_step(button, &cues, frame * f, (f, 60 * f, 13 * f));

        // Frame 90 fits before the subtitle at 150, 91 does not.
        assert_eq!(at(Add, 30), None);
        assert_eq!(at(Add, 150), None);
        assert_eq!(at(Add, 60), Some(SubtitleStep::Add(120 * f)));
        assert_eq!(at(Add, 90), Some(SubtitleStep::Add(150 * f)));
        assert_eq!(at(Add, 91), None);
        assert_eq!(at(Add, 105), None);
        assert_eq!(at(Add, 210), Some(SubtitleStep::Add(270 * f)));
        assert_eq!(
            subtitle_step(Add, &[], 0, (f, 60 * f, 13 * f)),
            Some(SubtitleStep::Add(60 * f))
        );
        assert_eq!(subtitle_step(Previous, &[], f, (f, 60 * f, 13 * f)), None);
    }

    /// The trims leave more than 0.4 seconds, as measured in Encore CS6: 13 frames in NTSC, 11 in PAL.
    #[test]
    fn the_shortest_subtitle_follows_the_frame_rate() {
        use SubtitleButton::{TrimIn, TrimOut};
        assert_eq!(min_subtitle_frames(30_000, 1001), 13);
        assert_eq!(min_subtitle_frames(25, 1), 11);
        assert_eq!(min_subtitle_frames(24_000, 1001), 10);
        assert_eq!(min_subtitle_frames(0, 0), 1);
        // PAL: a subtitle at frames 50..100 (2:00 to 4:00); the out point trims from 2:11, not at 2:10.
        let f = S / 25;
        let cues = [(50 * f, 100 * f)];
        let at = |button, frame: i64| {
            subtitle_step(
                button,
                &cues,
                frame * f,
                (f, 50 * f, min_subtitle_frames(25, 1) * f),
            )
        };
        assert_eq!(at(TrimOut, 60), None);
        assert_eq!(at(TrimOut, 61), Some(SubtitleStep::TrimOut(0)));
        assert_eq!(at(TrimIn, 89), Some(SubtitleStep::TrimIn(0)));
        assert_eq!(at(TrimIn, 90), None);
    }

    /// M6.1303, as in Encore (docs/encore-subtitles.md 1. and 2.): Next Subtitle and Previous Subtitle choose the
    /// subtitle clip they go to (the Properties panel shows it); while a subtitle is typed the five buttons are greyed
    /// out, and its clip in the timeline shows the text typed so far, its lines one after another; when typing ends the
    /// text is kept and the buttons are back. (They chose nothing, could be pressed while typing, and the clip changed
    /// when typing ended, to its first line.)
    #[test]
    fn the_buttons_choose_the_clip_and_wait_while_typing() -> Result<(), Box<dyn std::error::Error>>
    {
        use crate::i18n::tl;
        use serde_json::{Value, json};
        let dir = disccraft_test_support::TempDir::new("subtitle-buttons")?;
        let srt = dir.path().join("words.srt");
        std::fs::write(
            &srt,
            "1\n00:00:01,000 --> 00:00:02,500\nHello\n\n2\n00:00:03,000 --> 00:00:09,000\nAgain\n",
        )?;
        let mut window = crate::ui_test::Window::new();
        window.app.language = crate::i18n::Language::En;
        window.ctx.enable_accesskit();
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
        for panel in [
            crate::workspace::Panel::TimelineViewer,
            crate::workspace::Panel::Monitor,
        ] {
            window.app.show_panel(panel);
        }
        let _ = window.settle();
        let names = [
            tl!("Previous Subtitle"),
            tl!("Next Subtitle"),
            tl!("Trim Subtitle In Point to Here"),
            tl!("Trim Subtitle Out Point to Here"),
            tl!("Add Subtitle"),
        ];
        let pressable = |window: &crate::ui_test::Window| -> Vec<bool> {
            let buttons = window.buttons();
            names
                .iter()
                .map(|name| buttons.iter().any(|(told, on)| told == name && *on))
                .collect()
        };
        let press = |window: &mut crate::ui_test::Window, name: &str| {
            window.ask(name, egui::accesskit::Action::Click);
        };
        let playhead = |window: &crate::ui_test::Window| {
            crate::timeline_view::playhead_seconds(&window.ctx, id)
        };

        // Next: the first subtitle's first frame (1.001 s in NTSC), and it is chosen; again: the second; Previous:
        // back to the first. (At 0 s only Next: two seconds do not fit before the first subtitle.)
        assert_eq!(pressable(&window), [false, true, false, false, false]);
        press(&mut window, tl!("Next Subtitle"));
        assert_eq!(window.app.cue_focus, Some((id, 0, 0)));
        assert!(
            (playhead(&window) - 1.001).abs() < 1e-3,
            "{}",
            playhead(&window)
        );
        press(&mut window, tl!("Next Subtitle"));
        assert_eq!(window.app.cue_focus, Some((id, 0, 1)));
        assert!(
            (playhead(&window) - 3.003).abs() < 1e-3,
            "{}",
            playhead(&window)
        );
        assert!(
            window.shows(tl!("Subtitle Clip")),
            "the Properties panel shows it"
        );
        press(&mut window, tl!("Previous Subtitle"));
        assert_eq!(window.app.cue_focus, Some((id, 0, 0)));

        // Typing the first: the buttons are greyed out, and its clip shows the lines typed so far.
        let number = window.app.track_cues(id, 0).first().map(|cue| cue.number);
        window.app.subtitle_edit = Some(super::SubtitleEdit {
            timeline: id,
            track: 0,
            cue: number.ok_or("no subtitle")?,
            text: "Hi\nthere".to_owned(),
            original: "Hello".to_owned(),
            focus: false,
            select_all: false,
        });
        let _ = window.settle();
        assert_eq!(pressable(&window), [false; 5]);
        // (The Properties panel shows the saved text until typing ends.)
        assert!(window.shows("Hi there"));
        assert_eq!(
            window
                .app
                .track_cues(id, 0)
                .first()
                .map(|cue| cue.text.clone()),
            Some("Hello".to_owned()),
            "not saved yet"
        );
        // Typing ends: the text is kept, the clip shows it, and the buttons are back.
        window.app.finish_subtitle_edit();
        let _ = window.settle();
        assert_eq!(
            window
                .app
                .track_cues(id, 0)
                .first()
                .map(|cue| cue.text.clone()),
            Some("Hi\nthere".to_owned())
        );
        assert!(window.shows("Hi there"));
        // (At the subtitle's first frame: Next only.)
        assert_eq!(pressable(&window), [false, true, false, false, false]);
        Ok(())
    }

    /// M6.1306: a text frame moves as a whole as far as the picture's edges, and a handle drags its own edges, no closer
    /// than the smallest frame to the other side.
    #[test]
    fn a_frame_is_moved_and_resized_inside_the_picture() {
        use super::dragged_frame;
        use disccraft_project::CueLook;
        let safe = CueLook::TITLE_SAFE;
        assert_eq!(
            dragged_frame(safe, None, (500, -300)),
            [1_500, 700, 9_500, 8_700]
        );
        // Not past the picture's edges, and the same size.
        assert_eq!(
            dragged_frame(safe, None, (-5_000, 5_000)),
            [0, 2_000, 8_000, 10_000]
        );
        // The right-bottom corner, the top and the left.
        assert_eq!(
            dragged_frame(safe, Some(4), (-1_000, 200)),
            [1_000, 1_000, 8_000, 9_200]
        );
        assert_eq!(
            dragged_frame(safe, Some(1), (300, 700)),
            [1_000, 1_700, 9_000, 9_000]
        );
        assert_eq!(
            dragged_frame(safe, Some(7), (-2_000, 900)),
            [0, 1_000, 9_000, 9_000]
        );
        // At least the smallest frame, whichever way it is dragged.
        let least = CueLook::SMALLEST_FRAME;
        assert_eq!(
            dragged_frame(safe, Some(0), (20_000, 20_000)),
            [9_000 - least, 9_000 - least, 9_000, 9_000]
        );
        assert_eq!(
            dragged_frame(safe, Some(4), (-20_000, -20_000)),
            [1_000, 1_000, 1_000 + least, 1_000 + least]
        );
        // No handle there: the frame as it was moved; a frame past the picture comes back inside it.
        assert_eq!(
            dragged_frame(safe, Some(8), (100, 100)),
            [1_100, 1_100, 9_100, 9_100]
        );
        assert!(CueLook::frame_is_valid(dragged_frame(
            [0, 0, 60_000, 200],
            None,
            (i32::MAX, i32::MIN)
        )));
    }

    /// M6.1306: as in Encore, a subtitle added in the Monitor is typed in its text frame, the title-safe area, shown
    /// with its handles, its lines from the frame's left and on its bottom; when typing ends the frame stays chosen,
    /// and dragging it moves it, or a handle resizes it, for that subtitle only (one Ctrl+Z each). A subtitle of the
    /// file is in the old subtitle area, a little taller. (It was typed in a box at the bottom middle, centred, and had
    /// no frame.)
    #[test]
    fn a_subtitle_is_typed_and_moved_in_its_frame() -> Result<(), Box<dyn std::error::Error>> {
        use crate::i18n::tl;
        use disccraft_project::CueLook;
        use egui::accesskit::Role;
        use serde_json::json;
        let dir = disccraft_test_support::TempDir::new("subtitle-frame")?;
        let film = dir.path().join("film.m2v");
        crate::evening_tests::video(&film, 10);
        let srt = dir.path().join("words.srt");
        std::fs::write(&srt, "1\n00:00:01,000 --> 00:00:02,000\nOld\n")?;
        let mut window = crate::ui_test::Window::new();
        window.app.language = crate::i18n::Language::En;
        window.ctx.enable_accesskit();
        let (_, id) = crate::evening_tests::film(&mut window, &film, 0);
        let imported = window.run("asset.import", json!({ "path": srt }));
        let asset = imported
            .get("asset")
            .and_then(serde_json::Value::as_u64)
            .ok_or("asset")?;
        let _ = window.run(
            "timeline.addSubtitleTrack",
            json!({ "timeline": id.0, "asset": asset }),
        );
        window.app.show_panel(crate::workspace::Panel::Monitor);
        crate::timeline_view::set_playhead_seconds(&window.ctx, id, 4.0);
        let _ = window.settle_media();

        // Add Subtitle: typed in its frame; "Hi" typed, Esc ends typing and keeps it, and the clip stays chosen.
        window.ask(tl!("Add Subtitle"), egui::accesskit::Action::Click);
        let _ = window.settle();
        assert!(window.app.subtitle_edit.is_some());
        assert_eq!(window.app.cue_focus, Some((id, 0, 1)));
        let field = |window: &crate::ui_test::Window| {
            window
                .told()
                .iter()
                .find(|(_, node)| {
                    matches!(node.role(), Role::TextInput | Role::MultilineTextInput)
                        && node.label() == Some("Subtitle")
                })
                .and_then(|(_, node)| node.bounds())
        };
        let typed = field(&window).ok_or("the field")?;
        let _ = window.pass(vec![egui::Event::Text("Hi".to_owned())]);
        let _ = window.press(egui::Key::Escape, egui::Modifiers::NONE);
        assert!(window.app.subtitle_edit.is_none());
        let added = window
            .app
            .track_cues(id, 0)
            .get(1)
            .cloned()
            .ok_or("added")?;
        assert_eq!(added.text, "Hi");
        assert_eq!(added.look, CueLook::added());
        assert_eq!(window.app.cue_focus, Some((id, 0, 1)));

        // The chosen subtitle's frame, from its eight handles.
        let frame = |window: &crate::ui_test::Window| -> Option<egui::Rect> {
            let handles: Vec<egui::Pos2> = window
                .told()
                .iter()
                .filter(|(_, node)| node.label() == Some(tl!("Resize the subtitle's frame")))
                .filter_map(|(_, node)| node.bounds())
                .map(|bounds| {
                    egui::pos2(
                        ((bounds.x0 + bounds.x1) / 2.0) as f32,
                        ((bounds.y0 + bounds.y1) / 2.0) as f32,
                    )
                })
                .collect();
            (handles.len() == 8).then(|| egui::Rect::from_points(&handles))
        };
        let safe = frame(&window).ok_or("the frame")?;
        // The field stood on the frame's bottom, from its left, as wide.
        let near = |a: f64, b: f32| (a - f64::from(b)).abs() < 2.0;
        assert!(
            near(typed.x0, safe.left()) && near(typed.y1, safe.bottom()),
            "{typed:?} {safe:?}"
        );
        assert!(
            near(typed.x1 - typed.x0, safe.width()),
            "{typed:?} {safe:?}"
        );
        // The file's subtitle: the old area, as wide, 84 % of the picture high to the frame's 80 %.
        crate::timeline_view::set_playhead_seconds(&window.ctx, id, 1.5);
        window.app.cue_focus = Some((id, 0, 0));
        let _ = window.settle();
        let old = frame(&window).ok_or("the old frame")?;
        assert!((old.left() - safe.left()).abs() < 1.0 && (old.width() - safe.width()).abs() < 1.0);
        let ratio = safe.height() / old.height();
        assert!((ratio - 0.8 / 0.84).abs() < 0.01, "{ratio}");

        // Dragged: the frame moves, the same size, and only this subtitle's.
        crate::timeline_view::set_playhead_seconds(&window.ctx, id, 4.5);
        window.app.cue_focus = Some((id, 0, 1));
        let _ = window.settle();
        let _ = window.drag(safe.center(), safe.center() - egui::vec2(30.0, 40.0));
        let look = |window: &mut crate::ui_test::Window, cue: usize| {
            window.app.track_cues(id, 0).get(cue).map(|cue| cue.look)
        };
        let moved = look(&mut window, 1)
            .and_then(|look| look.frame)
            .ok_or("a frame")?;
        let [left, top, right, bottom] = moved;
        assert!(left < 1_000 && top < 1_000, "{moved:?}");
        assert_eq!((right - left, bottom - top), (8_000, 8_000));
        assert_eq!(look(&mut window, 0).map(|look| look.frame), Some(None));
        window.run("edit.undo", json!({}));
        assert_eq!(
            look(&mut window, 1).map(|look| look.frame),
            Some(Some(CueLook::TITLE_SAFE))
        );
        // A handle: the right-bottom corner pulled in.
        let _ = window.settle();
        let corner = frame(&window).ok_or("the frame again")?.right_bottom();
        let _ = window.drag(corner, corner - egui::vec2(50.0, 50.0));
        let resized = look(&mut window, 1)
            .and_then(|look| look.frame)
            .ok_or("a frame")?;
        let [left, top, right, bottom] = resized;
        assert_eq!((left, top), (1_000, 1_000));
        assert!(right < 9_000 && bottom < 9_000, "{resized:?}");
        Ok(())
    }

    /// The current time goes to the frame grid exactly (NTSC and PAL).
    #[test]
    fn the_playhead_lands_on_a_frame() {
        assert_eq!(frame_ticks(1.0, 25, 1), S);
        assert_eq!(frame_ticks(1.02, 25, 1), S + S / 25);
        // NTSC frame 30 is 1.001 s.
        assert_eq!(frame_ticks(1.0, 30_000, 1001), 30 * 8_475_667_200);
        assert_eq!(frame_ticks(f64::NAN, 25, 1), 0);
        assert_eq!(frame_ticks(1.0, 0, 1), 0);
    }
}
