//! M6.1352: several clips of a timeline chosen together, as in Encore CS6 (docs/encore-behavior.md 9.94). Shift+click
//! adds a clip to those chosen or takes it away; a box dragged from an empty place of the tracks chooses the clips it
//! touches (with Shift, it adds or takes away each); Select All in Track (a track header's right-click, or a double click
//! on its name) and Edit ▸ Select All choose a track's clips or all of them. A drag of one of them moves them all, a drag
//! of an edge of one trims that edge of each, and Edit ▸ Clear, Ripple Delete and Cut take them all away: each one step
//! of Edit ▸ Undo (the engine's `timeline.moveClips`, `timeline.trimClips`, `timeline.clearClips` and
//! `timeline.rippleDeleteClips`). Which clips are chosen is the window's, not the project's: it is not undone.
//!
//! M6.1357: chapter points are chosen with them as in Encore: Edit ▸ Select All chooses them all, and Shift+click on a
//! flag adds one or takes it away. Edit ▸ Clear (and Cut) takes them away with the clips, the first chapter point left.
//! M6.1358: so does Ripple Delete, and a drag of one of them (or of the flag of one of the chapter points) moves them all,
//! each chapter point to a GOP start (docs/encore-behavior.md 9.97).

use disccraft_project::TimelineId;
use serde_json::{Value, json};

use crate::DiscCraftApp;
use crate::timeline_view::{ClipPick, TrackOf, seconds_to_ticks};
use crate::workspace::Panel;

impl DiscCraftApp {
    /// The clips `picks` of timeline `id` as the engine's commands for several clips name them (a subtitle clip by its
    /// number among its file's subtitles). One that is no longer there is left out.
    pub(crate) fn engine_clips(&mut self, id: TimelineId, picks: &[ClipPick]) -> Vec<Value> {
        picks
            .iter()
            .filter_map(|pick| match *pick {
                ClipPick::Video(clip) => Some(json!({ "kind": "video", "clip": clip })),
                ClipPick::Audio(track, clip) => {
                    Some(json!({ "kind": "audio", "track": track, "clip": clip }))
                }
                ClipPick::Cue(track, cue) => {
                    let number = self.track_cues(id, track).get(cue)?.number;
                    Some(json!({ "kind": "subtitle", "track": track, "cue": number }))
                }
            })
            .collect()
    }

    /// The clips chosen together in the timeline the Edit menu acts on (the Timeline Viewer's, while it is in front and
    /// a list panel is not the one in use), when there are several (M6.1357: or chapter points chosen with them).
    pub(crate) fn several_chosen(&self) -> Option<(TimelineId, Vec<ClipPick>)> {
        let id = self.subtitle_edit_timeline()?;
        let picks = self.chosen_clips(id);
        self.several_in(id, &picks).then_some((id, picks))
    }

    /// Whether the clips `picks` and the chapter points chosen with them in timeline `id` are several.
    pub(crate) fn several_in(&self, id: TimelineId, picks: &[ClipPick]) -> bool {
        picks.len().saturating_add(self.chosen_chapters(id).len()) > 1
    }

    /// M6.1357: the chapter points of timeline `id` chosen together with clips or with each other, by their numbers.
    pub(crate) fn chosen_chapters(&self, id: TimelineId) -> Vec<usize> {
        self.chapter_picks
            .as_ref()
            .filter(|(timeline, _)| *timeline == id)
            .map(|(_, chapters)| chapters.clone())
            .unwrap_or_default()
    }

    /// M6.1357: Shift+click on chapter point `chapter` of timeline `id` (Encore): added to what is chosen, or taken away
    /// when it is chosen; the chapter point chosen alone before (`alone`) is one of them then. With no clip chosen, one
    /// chapter point left is the one chosen alone: it is returned, for the viewer to choose.
    pub(crate) fn toggle_chapter(
        &mut self,
        id: TimelineId,
        chapter: usize,
        alone: Option<usize>,
    ) -> Option<usize> {
        let mut chapters = self.chosen_chapters(id);
        if let Some(alone) = alone.filter(|alone| !chapters.contains(alone)) {
            chapters.push(alone);
        }
        match chapters.iter().position(|chosen| *chosen == chapter) {
            Some(at) => {
                let _ = chapters.remove(at);
            }
            None => chapters.push(chapter),
        }
        if self.chosen_clips(id).is_empty() && chapters.len() < 2 {
            self.chapter_picks = None;
            return chapters.first().copied();
        }
        self.chapter_focus = None;
        self.select_keeping(id);
        self.chapter_picks = (!chapters.is_empty()).then_some((id, chapters));
        None
    }

    /// Timeline `id` chosen (for the Properties panel), the clips chosen in it kept when it is already.
    fn select_keeping(&mut self, id: TimelineId) {
        if self.selection != crate::app::Selection::Timeline(id) {
            self.select(crate::app::Selection::Timeline(id));
        }
    }

    /// Whether Cut and Copy take the several clips chosen together: as in Encore, not when they are all subtitle clips
    /// (Encore greys both out then).
    pub(crate) fn several_cut(&self) -> bool {
        self.several_chosen()
            .is_some_and(|(_, picks)| cut_takes(&picks))
    }

    /// M6.1516: the video or sound clip chosen alone in the timeline the Edit menu acts on (as [`Self::several_chosen`]
    /// gives several), which Encore CS6's Edit ▸ Cut, Copy and Ripple Delete take in the Timeline panel
    /// (docs/encore-behavior.md 9.130). A subtitle clip alone is [`Self::chosen_subtitle_clip`]'s.
    pub(crate) fn clip_chosen_alone(&self) -> Option<(TimelineId, ClipPick)> {
        let id = self.subtitle_edit_timeline()?;
        let picks = self.chosen_clips(id);
        if self.several_in(id, &picks) {
            return None;
        }
        match picks.as_slice() {
            [pick @ (ClipPick::Video(_) | ClipPick::Audio(..))] => Some((id, *pick)),
            _ => None,
        }
    }

    /// M6.1516: whether the Timeline Viewer is the panel in use, where Encore CS6's Edit menu acts on what is chosen in
    /// the timeline and not on the timeline itself: Copy, Duplicate and Rename… are grey there with nothing chosen
    /// (docs/encore-behavior.md 9.130). Before, they copied, duplicated and renamed the timeline.
    pub(crate) fn in_timeline_viewer(&self) -> bool {
        self.select_all_timeline().is_some()
    }

    /// The timeline whose clips Edit ▸ Select All and Deselect All choose (Encore: with the timeline in use): the
    /// Timeline Viewer's, while it is the panel in use.
    pub(crate) fn select_all_timeline(&self) -> Option<TimelineId> {
        if self.active_panel != Some(Panel::TimelineViewer) {
            return None;
        }
        self.viewer_timeline()
    }

    /// Edit ▸ Select All in the Timeline Viewer: every clip of the timeline, of each of its tracks, and (M6.1357) every
    /// chapter point, as in Encore.
    pub(crate) fn choose_all_clips(&mut self, id: TimelineId) {
        let mut picks = self.track_picks(id, TrackOf::Video);
        let (audio, subtitles) = self
            .session
            .project
            .timeline(id)
            .map_or((0, 0), |timeline| {
                (timeline.audio.len(), timeline.subtitles.len())
            });
        for track in 0..audio {
            picks.extend(self.track_picks(id, TrackOf::Audio(track)));
        }
        for track in 0..subtitles {
            picks.extend(self.track_picks(id, TrackOf::Subtitle(track)));
        }
        let chapters = self
            .session
            .project
            .timeline(id)
            .map_or(0, |timeline| timeline.chapters.len());
        self.choose_clips(id, picks);
        self.chapter_focus = None;
        self.select_keeping(id);
        self.chapter_picks = (chapters > 0).then(|| (id, (0..chapters).collect()));
    }

    /// Shift+click on clip `pick` of timeline `id`: added to the clips chosen, or taken away from them when it is one.
    pub(crate) fn toggle_clip(&mut self, id: TimelineId, pick: ClipPick) {
        let mut picks = self.chosen_clips(id);
        match picks.iter().position(|chosen| *chosen == pick) {
            Some(at) => {
                let _ = picks.remove(at);
            }
            None => picks.push(pick),
        }
        // M6.1357: the chapter points chosen stay chosen.
        let chapters = self.chapter_picks.take();
        self.choose_clips(id, picks);
        self.chapter_picks = chapters.filter(|(timeline, _)| *timeline == id);
    }

    /// The clips `picks` of timeline `id` and (M6.1357) the chapter points chosen with them, as the engine's commands for
    /// several clips name them.
    fn engine_picks(&mut self, id: TimelineId, picks: &[ClipPick]) -> Vec<Value> {
        let mut clips = self.engine_clips(id, picks);
        clips.extend(
            self.chosen_chapters(id)
                .into_iter()
                .map(|chapter| json!({ "kind": "chapter", "chapter": chapter })),
        );
        clips
    }

    /// Edit ▸ Clear (and Cut) of the clips `picks` of timeline `id` (Encore's Clear Timeline Objects): each leaves its
    /// place empty, as one step. M6.1357: the timeline's last video clip goes too, and the chapter points chosen with them
    /// but the first (Encore).
    pub(crate) fn clear_clips(&mut self, id: TimelineId, picks: &[ClipPick]) {
        let clips = self.engine_picks(id, picks);
        self.let_go_of_clips(id);
        let _ = self.run_command(
            "timeline.clearClips",
            json!({ "timeline": id.0, "clips": clips }),
        );
    }

    /// Edit ▸ Ripple Delete of the clips `picks` of timeline `id`: each track closes up on its own, as one step. M6.1358:
    /// the chapter points chosen with them go too, but the first (Encore CS6).
    pub(crate) fn ripple_delete_clips(&mut self, id: TimelineId, picks: &[ClipPick]) {
        let clips = self.engine_picks(id, picks);
        self.let_go_of_clips(id);
        let _ = self.run_command(
            "timeline.rippleDeleteClips",
            json!({ "timeline": id.0, "clips": clips }),
        );
    }

    /// The chosen clips of timeline `id` dragged together by `seconds` (later when more than 0): they stay chosen. M6.1358:
    /// and the chapter points chosen with them, each to a GOP start (Encore CS6; the first stays at the start).
    pub(crate) fn move_clips(&mut self, id: TimelineId, seconds: f64) -> Option<f64> {
        let picks = self.chosen_clips(id);
        let clips = self.engine_picks(id, &picks);
        // M6.1677: how far they went (seconds), when they did.
        let moved = self.run_command(
            "timeline.moveClips",
            json!({ "timeline": id.0, "clips": clips, "by": seconds_to_ticks(seconds) }),
        )?;
        let by = moved.get("by").and_then(serde_json::Value::as_i64)?;
        Some(crate::timeline_view::ticks_to_seconds(by))
    }

    /// The edge (`out`: the out point) of the chosen clips of timeline `id` dragged by `seconds`: that edge of each.
    pub(crate) fn trim_clips(&mut self, id: TimelineId, out: bool, seconds: f64) {
        let picks = self.chosen_clips(id);
        let clips = self.engine_clips(id, &picks);
        let _ = self.run_command(
            "timeline.trimClips",
            json!({
                "timeline": id.0,
                "clips": clips,
                "edge": if out { "out" } else { "in" },
                "by": seconds_to_ticks(seconds),
            }),
        );
    }
}

/// Whether Cut and Copy take `picks`: not when they are all subtitle clips (Encore greys both out then).
pub(crate) fn cut_takes(picks: &[ClipPick]) -> bool {
    picks.iter().any(|pick| !matches!(pick, ClipPick::Cue(..)))
}
