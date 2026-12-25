//! M6.1230: Edit ▸ Cut, Copy, Paste and Ripple Delete of the subtitle clip chosen in the Timeline Viewer, and
//! (M6.1268) Edit ▸ Duplicate there. M6.1268 found in Encore (docs/encore-subtitles.md, 4.) that Ripple Delete is as
//! here, that Cut, Copy and Paste are greyed out for a subtitle clip (DiscCraft keeps them, as other clip edits have
//! them), and that Duplicate copies the subtitle track the Monitor shows ("Duplicate Track"). Cut, Copy and Paste
//! follow DiscCraft's other clip edits and Encore's rules for subtitle clips (one never overlaps another: a move onto
//! one is not made, Add Subtitle is not offered where two seconds do not fit):
//!
//! - Copy keeps the clip's text, length, look (colour group, stroke, place, side) and picture; Cut also takes the clip
//!   off its track, as Clear does (M6.1221). What was copied last is what Paste makes: a copied Project panel item or
//!   menu buttons are forgotten, and the other way round.
//! - Paste puts a copy at the playhead (on its frame), where Add Subtitle puts a new one: on the track of the chosen
//!   subtitle clip, else on the track it was copied from, else on the track the Monitor shows. A clip that would start
//!   inside another or run into the next one is not put there (the status bar says so).
//! - Duplicate (Encore's Duplicate Track, M6.1268): a copy of the subtitle track the Monitor shows (else the first),
//!   whichever clip is chosen, goes after the last track, and the Monitor shows it. It is made when a subtitle clip is
//!   chosen or the Timeline Viewer is the panel worked in (in the Project panel, Duplicate copies the timeline).
//! - Ripple Delete takes the clip off and moves the clips after it on its track up by its length (`subtitle.removeCue`
//!   with `ripple`); the video, the chapters and the other tracks stay.
//!
//! The pasted clip is the chosen one then. Each edit is one Edit ▸ Undo.

use crate::app::{DiscCraftApp, Selection};
use crate::i18n::tl;
use crate::subtitle_edit::frame_ticks;
use crate::timeline_view::{frame_rate, playhead_seconds, seconds_to_ticks};
use crate::workspace::Panel;
use disccraft_project::TimelineId;
use serde_json::{Value, json};

/// A copied subtitle clip: what Paste makes a copy of.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CueClip {
    /// How long it lasts, in ticks.
    pub(crate) length: i64,
    /// Its text.
    pub(crate) text: String,
    /// Its own colour group, stroke, place and side.
    pub(crate) look: disccraft_project::CueLook,
    /// The picture it shows instead of text (an image script's subtitle).
    pub(crate) image: Option<disccraft_project::CueImage>,
    /// The timeline and the subtitle track it was copied from: Paste's track there when no clip is chosen.
    pub(crate) from: (TimelineId, usize),
}

/// The width of what Fix Gaps says (M6.1354).
const GAPS_TOLD_WIDTH: f32 = 400.0;

impl DiscCraftApp {
    /// M6.1354: what Fix Gaps did, as Encore says it after the gaps of a track are fixed (an OK closes it).
    pub(crate) fn show_gaps_told(&mut self, ui: &mut egui::Ui) {
        let Some(all) = self.gaps_told else {
            return;
        };
        let answer = crate::widgets::dialog("gaps_told", tl!("Fix Gaps"))
            .button(tl!("OK"), craft_ui::sections::DialogRole::Accept)
            .show(ui, |ui| {
                ui.set_width(GAPS_TOLD_WIDTH);
                if all {
                    ui.label(tl!("Subtitle gaps were successfully fixed."));
                } else {
                    ui.label(tl!(
                        "Some gaps could not be fixed automatically. Those clips are of the minimum allowed duration. Fix them manually."
                    ));
                }
            })
            .accepted();
        if answer.is_some() {
            self.gaps_told = None;
        }
    }

    /// The timeline whose subtitle clips the Edit menu acts on: the chosen one, when the Timeline Viewer is in front and
    /// the Project, Menus or Timelines panel is not the one worked in (their item is then the one, as for Clear). M6.1354:
    /// and its still clip, for Edit Original.
    pub(crate) fn subtitle_edit_timeline(&self) -> Option<TimelineId> {
        let Selection::Timeline(id) = self.selection else {
            return None;
        };
        let lists = matches!(
            self.active_panel,
            Some(Panel::Project | Panel::Menus | Panel::Timelines)
        );
        (!lists && self.panel_front(Panel::TimelineViewer)).then_some(id)
    }

    /// The subtitle clip chosen in the Timeline Viewer that Edit ▸ Cut, Copy, Duplicate and Ripple Delete act on: its
    /// timeline, its subtitle track and its place among the clips the track shows.
    pub(crate) fn chosen_subtitle_clip(&self) -> Option<(TimelineId, usize, usize)> {
        let id = self.subtitle_edit_timeline()?;
        self.cue_focus.filter(|(timeline, _, _)| *timeline == id)
    }

    /// The timeline and the subtitle track Edit ▸ Paste puts the copied subtitle clip on: the track of the chosen
    /// subtitle clip, else the track it was copied from (on that timeline), else the one Add Subtitle uses (the one the
    /// Monitor shows). `None` with no subtitle clip copied or no subtitle track there.
    pub(crate) fn subtitle_paste_track(&self) -> Option<(TimelineId, usize)> {
        let clip = self.cue_clipboard.as_ref()?;
        let id = self.subtitle_edit_timeline()?;
        let tracks = self.session.project.timeline(id)?.subtitles.len();
        let chosen = self
            .cue_focus
            .filter(|(timeline, track, _)| *timeline == id && *track < tracks)
            .map(|(_, track, _)| track);
        let from = (clip.from.0 == id && clip.from.1 < tracks).then_some(clip.from.1);
        let track = chosen.or(from).or_else(|| self.subtitle_target(id))?;
        // M6.1522: not onto a disc's subtitle pictures (Edit ▸ Paste is grey).
        self.picture_track_path(id, track)
            .is_none()
            .then_some((id, track))
    }

    /// The subtitle clip `cue` of `track` as a [`CueClip`].
    fn cue_clip(&mut self, (id, track, cue): (TimelineId, usize, usize)) -> Option<(CueClip, i64)> {
        let cues = self.track_cues(id, track);
        let found = cues.get(cue)?;
        let (start, end) = (seconds_to_ticks(found.start), seconds_to_ticks(found.end));
        let length = end.saturating_sub(start);
        let clip = CueClip {
            length,
            text: found.text.clone(),
            look: found.look,
            image: found.image.clone(),
            from: (id, track),
        };
        (length > 0).then_some((clip, end))
    }

    /// Edit ▸ Copy of the chosen subtitle clip. Its text goes to the system clipboard too. Returns whether there was one.
    pub(crate) fn copy_subtitle_clip(
        &mut self,
        ctx: &egui::Context,
        chosen: (TimelineId, usize, usize),
    ) -> bool {
        let Some((clip, _)) = self.cue_clip(chosen) else {
            return false;
        };
        if !clip.text.is_empty() {
            ctx.copy_text(clip.text.clone());
        }
        self.cue_clipboard = Some(clip);
        // What was copied last is what Paste makes (M6.1506: not the things a menu's direct selection tool chose).
        self.project_clipboard = Selection::None;
        self.button_clipboard.buttons.clear();
        self.choice_clipboard = None;
        true
    }

    /// Edit ▸ Cut of the chosen subtitle clip: copied, then taken off its track as Clear does.
    pub(crate) fn cut_subtitle_clip(
        &mut self,
        ctx: &egui::Context,
        chosen: (TimelineId, usize, usize),
    ) {
        if self.copy_subtitle_clip(ctx, chosen) {
            if self.cue_focus == Some(chosen) {
                self.cue_focus = None;
            }
            let (id, track, cue) = chosen;
            self.clear_cue(id, track, cue);
        }
    }

    /// Edit ▸ Paste of the copied subtitle clip: a copy at the playhead's frame on [`Self::subtitle_paste_track`].
    pub(crate) fn paste_subtitle_clip(&mut self, ctx: &egui::Context) {
        if let Some(target) = self.subtitle_paste_track() {
            self.paste_subtitle_clip_on(ctx, target);
        }
    }

    /// A copy of the copied subtitle clip at the playhead's frame on subtitle track `track` of timeline `id` (Edit ▸
    /// Paste, and a subtitle clip's right-click Paste on its own track).
    pub(crate) fn paste_subtitle_clip_on(
        &mut self,
        ctx: &egui::Context,
        (id, track): (TimelineId, usize),
    ) {
        let Some(clip) = self.cue_clipboard.clone() else {
            return;
        };
        let (num, den) = frame_rate(self.session.project.settings.standard);
        let at = frame_ticks(playhead_seconds(ctx, id), num, den);
        if !self.subtitle_clip_fits((id, track), at, clip.length) {
            self.status = tl!("The copied subtitle clip does not fit at the playhead").to_owned();
            return;
        }
        self.put_subtitle_clip((id, track), at, &clip);
    }

    /// M6.1268: the subtitle track Edit ▸ Duplicate copies (Encore's Duplicate Track in the Timeline panel): the one the
    /// Monitor shows (else the first) of the timeline in the viewer, when a subtitle clip is chosen there or the viewer
    /// is the panel worked in.
    pub(crate) fn subtitle_track_to_duplicate(&self) -> Option<(TimelineId, usize)> {
        let id = self.subtitle_edit_timeline()?;
        let worked_in = self.active_panel == Some(Panel::TimelineViewer);
        if !worked_in && self.chosen_subtitle_clip().is_none() {
            return None;
        }
        Some((id, self.subtitle_target(id)?))
    }

    /// Edit ▸ Duplicate in the Timeline Viewer (Encore's Duplicate Track): a copy of subtitle track `track` after the
    /// last one, which the Monitor then shows.
    pub(crate) fn duplicate_subtitle_track(&mut self, (id, track): (TimelineId, usize)) {
        let made = self.run_command(
            "timeline.duplicateSubtitleTrack",
            json!({ "timeline": id.0, "track": track }),
        );
        let copy = made
            .as_ref()
            .and_then(|made| made.get("track"))
            .and_then(Value::as_u64)
            .and_then(|copy| usize::try_from(copy).ok());
        if let Some(copy) = copy {
            self.show_subtitle(id, Some(copy));
        }
    }

    /// Edit ▸ Ripple Delete of the chosen subtitle clip (M6.1230): it goes, and the clips after it on its track move up
    /// by its length.
    pub(crate) fn ripple_delete_subtitle_clip(&mut self, chosen: (TimelineId, usize, usize)) {
        let (id, track, cue) = chosen;
        let Some(number) = self
            .track_cues(id, track)
            .get(cue)
            .map(|found| found.number)
        else {
            return;
        };
        if self.cue_focus == Some(chosen) {
            self.cue_focus = None;
        }
        let _ = self.run_track_command(
            "subtitle.removeCue",
            (id, track),
            &json!({ "cue": number, "ripple": true }),
        );
    }

    /// Chooses subtitle clip `cue` of `track` (its place among the clips the track shows), as a click on it in the
    /// Timeline Viewer does: the timeline is selected, its chosen chapter point and video or audio clip let go of, and
    /// the Properties panel shows the subtitle clip (M6.1303: the Monitor's Previous Subtitle and Next Subtitle choose
    /// the one they go to, as Encore's do).
    pub(crate) fn choose_subtitle_clip(
        &mut self,
        ctx: &egui::Context,
        (id, track, cue): (TimelineId, usize, usize),
    ) {
        self.select(Selection::Timeline(id));
        crate::timeline_view::set_selected_chapter(ctx, id, None);
        self.let_go_of_clips(id);
        self.cue_focus = Some((id, track, cue));
    }

    /// Whether a clip `length` ticks long fits on `track` from `at`: it starts inside no clip and runs into none.
    /// M6.1522: none goes on a track of a disc's subtitle pictures.
    pub(crate) fn subtitle_clip_fits(
        &mut self,
        (id, track): (TimelineId, usize),
        at: i64,
        length: i64,
    ) -> bool {
        let end = at.saturating_add(length);
        at >= 0
            && self.picture_track_path(id, track).is_none()
            && self
                .track_cues(id, track)
                .iter()
                .all(|cue| seconds_to_ticks(cue.end) <= at || seconds_to_ticks(cue.start) >= end)
    }

    /// Puts a copy of `clip` on `track` from `at`, and chooses it.
    fn put_subtitle_clip(&mut self, (id, track): (TimelineId, usize), at: i64, clip: &CueClip) {
        let look = clip.look;
        let extra = json!({
            "start": at,
            "end": at.saturating_add(clip.length),
            "text": clip.text,
            "group": look.group.map(|group| u64::from(group) + 1),
            "stroke": look.stroke.map(disccraft_project::SlideStroke::as_str),
            "align": look.align,
            "justify": look.justify.map(disccraft_project::SubtitleJustify::as_str),
            // M6.1306: and its text frame (none for a subtitle of a file).
            "frame": look.frame,
            "image": clip.image.as_ref().and_then(|image| serde_json::to_value(image).ok()),
        });
        let number = self
            .run_track_command("subtitle.addCue", (id, track), &extra)
            .as_ref()
            .and_then(|value| value.get("cue"))
            .and_then(Value::as_u64)
            .and_then(|cue| usize::try_from(cue).ok());
        let Some(number) = number else {
            return;
        };
        let shown = self
            .track_cues(id, track)
            .iter()
            .position(|cue| cue.number == number);
        self.select(Selection::Timeline(id));
        self.cue_focus = shown.map(|cue| (id, track, cue));
    }
}
