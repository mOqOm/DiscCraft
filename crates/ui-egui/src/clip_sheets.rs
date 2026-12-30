//! M6.1357: the sheets of a timeline's clips in the Properties panel, as Encore CS6's (docs/encore-behavior.md 9.94, 9.86):
//! Video Clip, Still Clip, Audio Clip and Subtitle Clip, for one clip or for several of one kind chosen together.
//!
//! A row the chosen clips share shows its value; where they differ, the name reads `<< n Values >>`, the sizes `--` and
//! the other rows are empty, as in Encore. Clips of different kinds chosen together get Encore's Mixed Selection. The
//! rows of a video, still or audio clip are read-only but a still clip's Scale; a subtitle clip's Text, Highlight,
//! Stroke, Justify and Vertical Alignment are set for every chosen subtitle clip at once (one step of Edit ▸ Undo), and
//! (M6.1677) its Duration and In point too, and the Out point of one alone.
//! (Encore's Video Clip has a Closed Caption row too: DiscCraft makes no closed captions.)

use std::collections::{BTreeMap, BTreeSet};

use disccraft_project::{AssetKind, SlideScale, TimelineId};
use egui::Ui;
use serde_json::{Value, json};

use crate::app::DiscCraftApp;
use crate::i18n::{tl, tlf};
use crate::properties::{
    committed_text, field_width, justify_label, prop_label, sheet_title, slide_scale_label,
    slide_stroke_label, text_row,
};
use crate::timeline_view::{ClipPick, seconds_to_ticks};
use crate::widgets::CraftWidgets;

/// The kind of a timeline's clip, which chooses its sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ClipKind {
    /// A clip of a video file.
    Video,
    /// A still clip (a picture on the video track, M6.1336).
    Still,
    /// A clip of an audio track.
    Audio,
    /// A subtitle clip.
    Subtitle,
}

/// What a video, still or audio clip's sheet shows of it.
struct ClipRows {
    name: String,
    location: String,
    format: String,
    /// Where it starts in its file, seconds.
    source_in: f64,
    /// How long it plays, seconds (`None` until its file has been read).
    duration: Option<f64>,
    /// Where it starts on the timeline, seconds.
    start: f64,
    /// Its file's size, bytes.
    original: Option<u64>,
    /// About what it takes on the disc, bytes (the disc's estimate).
    encoded: Option<u64>,
    /// A still clip's scale.
    scale: Option<SlideScale>,
}

/// A subtitle clip chosen: its track, its place among the clips the track shows, and what it is.
#[derive(Clone)]
pub(crate) struct ChosenCue {
    track: usize,
    index: usize,
    /// The track's own colour group.
    group: u8,
    cue: crate::subtitles::SubtitleCue,
}

/// M6.1693: a subtitle clip a time was typed for in the Subtitle Clip sheet behind an edit put off: its track, its text,
/// and where the timeline showed it then (ticks).
#[derive(Clone)]
struct TypedCue {
    track: usize,
    text: String,
    at: (i64, i64),
}

/// M6.1693: a subtitle clip a time typed in the Subtitle Clip sheet moved ([`DiscCraftApp::type_cue_time`]): its timeline,
/// track and text, and from where to where on the timeline (ticks). A time typed behind an edit put off follows the clip
/// it was typed for by them.
#[derive(Clone, Debug)]
pub(crate) struct CueMove {
    timeline: TimelineId,
    track: usize,
    text: String,
    from: (i64, i64),
    to: (i64, i64),
}

/// M6.1693: how many ticks apart the times of a subtitle clip may be and still be its own: the timeline's times go
/// through seconds, a tick off past 4½ hours (M6.1685), and the engine puts a time a tick off another subtitle's edge at
/// that edge. (No two clips of a track overlap, nor is one as short.)
const CUE_NEAR: u64 = 2;

/// M6.1693: whether a subtitle clip's start and end `one` are those of `other` ([`CUE_NEAR`]).
fn near(one: (i64, i64), other: (i64, i64)) -> bool {
    one.0.abs_diff(other.0) <= CUE_NEAR && one.1.abs_diff(other.1) <= CUE_NEAR
}

/// M6.1677: a time row of the Subtitle Clip sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CueRow {
    Duration,
    In,
    Out,
}

/// M6.1677: the shortest subtitle clip the Subtitle Clip sheet makes, in ticks at `num` / `den` frames a second: a
/// Duration typed shorter makes it this long, as in Encore CS6 (12 frames in NTSC, where 0;05 made 0;12: as short as a
/// drag of its edge leaves it, a frame less than the trim buttons; 10 in PAL, not measured).
fn shortest_cue(num: u32, den: u32) -> i64 {
    let frames = crate::subtitle_edit::min_subtitle_frames(num, den).saturating_sub(1);
    frames
        .saturating_mul(254_016_000_000_i64.saturating_mul(i64::from(den)) / i64::from(num.max(1)))
}

/// M6.1677: where the chosen subtitle clips of a track go when `time` (ticks) is typed in the Subtitle Clip sheet's
/// `row`, as Encore CS6 puts them (docs/encore-behavior.md 9.155). `clips` are the track's clips on the timeline
/// (start and end, in order), `chosen` the places among them of those chosen, and `shortest` the shortest a clip is
/// made. Gives each chosen clip's place among `clips` and where it is to be, or `None` when none moves.
///
/// - Duration: each keeps its In-Point and lasts `time` (at least `shortest`), up to the next clip's start (not to the
///   end of the timeline: a subtitle may go past it, and the timeline grows).
/// - Out-Point (of one clip): it keeps its In-Point and ends at `time`, at least `shortest` after its start and up to
///   the next clip's start.
/// - In-Point: they go one after another from `time`, in their order and each as long as it is, with no gaps between
///   them; where they would overlap a clip not chosen they go to the free place nearest to `time` that holds them all
///   (past other clips too: the earlier of two as near).
fn placed_cues(
    clips: &[(i64, i64)],
    chosen: &[usize],
    row: CueRow,
    time: i64,
    shortest: i64,
) -> Option<Vec<(usize, i64, i64)>> {
    let mut chosen: Vec<usize> = chosen
        .iter()
        .copied()
        .filter(|index| *index < clips.len())
        .collect();
    chosen.sort_unstable();
    chosen.dedup();
    let next_start = |index: usize| {
        clips
            .get(index + 1..)
            .and_then(|after| after.iter().map(|(start, _)| *start).min())
    };
    let ended = |index: usize, start: i64, end: i64| {
        let end = next_start(index).map_or(end, |next| end.min(next));
        (end > start).then_some(end)
    };
    let placed: Vec<(usize, i64, i64)> = match row {
        CueRow::Duration => chosen
            .iter()
            .filter_map(|index| {
                let (start, end) = *clips.get(*index)?;
                let wanted = start.saturating_add(time.max(shortest));
                Some((*index, start, ended(*index, start, wanted).unwrap_or(end)))
            })
            .collect(),
        CueRow::Out => {
            let [index] = chosen.as_slice() else {
                return None;
            };
            let (start, end) = *clips.get(*index)?;
            let wanted = time.max(start.saturating_add(shortest));
            vec![(*index, start, ended(*index, start, wanted).unwrap_or(end))]
        }
        CueRow::In => {
            let lengths: Vec<i64> = chosen
                .iter()
                .filter_map(|index| {
                    clips
                        .get(*index)
                        .map(|(start, end)| end.saturating_sub(*start))
                })
                .collect();
            let total = lengths
                .iter()
                .fold(0_i64, |total, length| total.saturating_add(*length));
            // The free places between the clips not chosen (the last one goes on and on).
            let mut others: Vec<(i64, i64)> = clips
                .iter()
                .enumerate()
                .filter(|(index, _)| !chosen.contains(index))
                .map(|(_, place)| *place)
                .collect();
            others.sort_unstable();
            let mut free: Vec<(i64, i64)> = Vec::new();
            let mut from = 0_i64;
            for (start, end) in others {
                free.push((from, start));
                from = from.max(end);
            }
            free.push((from, i64::MAX));
            let mut best: Option<i64> = None;
            for (from, to) in free {
                if to.saturating_sub(from) < total {
                    continue;
                }
                let at = time.clamp(from, to.saturating_sub(total).max(from));
                if best.is_none_or(|best| at.abs_diff(time) < best.abs_diff(time)) {
                    best = Some(at);
                }
            }
            let mut at = best?;
            chosen
                .iter()
                .zip(lengths)
                .map(|(index, length)| {
                    let start = at;
                    at = at.saturating_add(length);
                    (*index, start, at)
                })
                .collect()
        }
    };
    let moves = placed
        .iter()
        .any(|(index, start, end)| clips.get(*index) != Some(&(*start, *end)));
    moves.then_some(placed)
}

/// The text of a row the chosen clips share (`Some`), else `None`.
fn shared<T: PartialEq + Clone>(values: &[T]) -> Option<T> {
    let first = values.first()?;
    values
        .iter()
        .all(|value| value == first)
        .then(|| first.clone())
}

impl DiscCraftApp {
    /// What kind of clip `pick` of timeline `id` is (`None`: no longer there).
    pub(crate) fn clip_kind(&self, id: TimelineId, pick: ClipPick) -> Option<ClipKind> {
        match pick {
            ClipPick::Video(clip) => {
                let timeline = self.session.project.timeline(id)?;
                let video = *timeline.videos().get(clip)?;
                let asset = self.session.project.assets.get(&video)?;
                Some(if asset.kind == AssetKind::Image {
                    ClipKind::Still
                } else {
                    ClipKind::Video
                })
            }
            ClipPick::Audio(track, number) => {
                let timeline = self.session.project.timeline(id)?;
                let _ = timeline.audio.get(track)?.clip(number)?;
                Some(ClipKind::Audio)
            }
            ClipPick::Cue(..) => Some(ClipKind::Subtitle),
        }
    }

    /// The sheet of the clips chosen in timeline `id`, when one or more are: `false` when none is (the timeline's sheet
    /// is shown instead).
    pub(crate) fn chosen_clips_sheet(&mut self, ui: &mut Ui, id: TimelineId) -> bool {
        let picks = self.chosen_clips(id);
        let kinds: Option<Vec<ClipKind>> =
            picks.iter().map(|pick| self.clip_kind(id, *pick)).collect();
        let Some(kinds) = kinds else {
            return false;
        };
        // M6.1357: clips and chapter points chosen together are of different types too (Encore).
        let with_chapters = !kinds.is_empty() && !self.chosen_chapters(id).is_empty();
        let Some(kind) = shared(&kinds).filter(|_| !with_chapters) else {
            if kinds.is_empty() {
                return false;
            }
            sheet_title(ui, tl!("Mixed Selection"));
            ui.label(tl!("Objects of different types are selected"));
            return true;
        };
        match kind {
            ClipKind::Subtitle => {
                let cues: Vec<(usize, usize)> = picks
                    .iter()
                    .filter_map(|pick| match *pick {
                        ClipPick::Cue(track, cue) => Some((track, cue)),
                        _ => None,
                    })
                    .collect();
                self.subtitle_clips_sheet(ui, id, &cues);
            }
            kind => self.media_clips_sheet(ui, id, kind, &picks),
        }
        true
    }

    /// What the sheet shows of clip `pick` of timeline `id`.
    fn clip_rows(&mut self, id: TimelineId, pick: ClipPick) -> Option<ClipRows> {
        let (num, den) = crate::timeline_view::frame_rate(self.session.project.settings.standard);
        let frame = f64::from(den.max(1)) / f64::from(num.max(1));
        let sizes = self
            .usage
            .as_ref()
            .and_then(|usage| usage.clips.get(&id.0))
            .cloned()
            .unwrap_or_default();
        let (asset, source_in, duration, start, encoded, scale) = match pick {
            ClipPick::Video(clip) => {
                let span = self.timeline_clips(id).get(clip).cloned()?;
                let timeline = self.session.project.timeline(id)?;
                let still = self
                    .session
                    .project
                    .assets
                    .get(&span.asset)
                    .is_some_and(|asset| asset.kind == AssetKind::Image);
                let scale = still.then(|| timeline.still_scale(clip));
                let encoded = sizes.videos.get(clip).copied().flatten();
                (
                    span.asset,
                    span.source,
                    Some(span.duration),
                    span.start,
                    encoded,
                    scale,
                )
            }
            ClipPick::Audio(track, number) => {
                let clip = self
                    .session
                    .project
                    .timeline(id)?
                    .audio
                    .get(track)?
                    .clip(number)?;
                let file = self.asset_probe(clip.asset).sound_seconds();
                let trim_start = f64::from(clip.trim_start) * frame;
                let trim_end = clip.trim_end.map(|end| f64::from(end) * frame);
                let duration = crate::timeline_view::audio_clip_length(file, trim_start, trim_end);
                let encoded = sizes
                    .audio
                    .get(track)
                    .and_then(|clips| clips.get(number))
                    .copied()
                    .flatten();
                let start = f64::from(clip.start) * frame;
                (clip.asset, trim_start, duration, start, encoded, None)
            }
            ClipPick::Cue(..) => return None,
        };
        let original = self.asset_probe(asset).size;
        let found = self.session.project.assets.get(&asset)?;
        Some(ClipRows {
            name: crate::project_panel::name_with_extension(&found.name, &found.path),
            location: found.path.clone(),
            format: crate::project_panel::asset_kind_label(found.kind).to_owned(),
            source_in,
            duration,
            start,
            original,
            encoded,
            scale,
        })
    }

    /// Encore's Video Clip, Still Clip or Audio Clip sheet (`kind`) of the clips `picks` of timeline `id`.
    fn media_clips_sheet(
        &mut self,
        ui: &mut Ui,
        id: TimelineId,
        kind: ClipKind,
        picks: &[ClipPick],
    ) {
        sheet_title(
            ui,
            match kind {
                ClipKind::Still => tl!("Still Clip"),
                ClipKind::Audio => tl!("Audio Clip"),
                ClipKind::Video | ClipKind::Subtitle => tl!("Video Clip"),
            },
        );
        let rows: Vec<ClipRows> = picks
            .iter()
            .filter_map(|pick| self.clip_rows(id, *pick))
            .collect();
        let count = rows.len();
        let column = |of: &dyn Fn(&ClipRows) -> String| -> Option<String> {
            shared(&rows.iter().map(of).collect::<Vec<String>>())
        };
        let name =
            column(&|row| row.name.clone()).unwrap_or_else(|| tlf!("<< {n} Values >>", n = count));
        text_row(ui, tl!("Name:"), &name);
        text_row(
            ui,
            tl!("Location:"),
            &column(&|row| row.location.clone()).unwrap_or_default(),
        );
        text_row(
            ui,
            tl!("Format:"),
            &column(&|row| row.format.clone()).unwrap_or_default(),
        );
        // Timecodes at the disc's rate (M6.1406: its title's, an HD title's own); a length not known yet reads `--`.
        let time = |app: &Self, seconds: Option<f64>| {
            seconds.map_or_else(
                || crate::combined::DIFFERS.to_owned(),
                |s| app.timeline_seconds_text(id, s),
            )
        };
        let times: Vec<[String; 4]> = rows
            .iter()
            .map(|row| {
                [
                    time(self, Some(row.source_in)),
                    time(self, row.duration),
                    time(self, Some(row.start)),
                    time(self, row.duration.map(|duration| row.start + duration)),
                ]
            })
            .collect();
        let timecode = |at: usize| -> String {
            shared(
                &times
                    .iter()
                    .map(|four| four.get(at).cloned().unwrap_or_default())
                    .collect::<Vec<String>>(),
            )
            .unwrap_or_default()
        };
        if kind != ClipKind::Still {
            text_row(ui, tl!("Source In:"), &timecode(0));
        }
        text_row(ui, tl!("Duration:"), &timecode(1));
        text_row(ui, tl!("In point:"), &timecode(2));
        text_row(ui, tl!("Out point:"), &timecode(3));
        let bytes = |of: &dyn Fn(&ClipRows) -> Option<u64>| -> String {
            shared(&rows.iter().map(of).collect::<Vec<Option<u64>>>())
                .flatten()
                .map_or_else(
                    || crate::combined::DIFFERS.to_owned(),
                    crate::build_panel::format_bytes,
                )
        };
        text_row(ui, tl!("Original:"), &bytes(&|row| row.original));
        text_row(ui, tl!("Encoded:"), &bytes(&|row| row.encoded));
        if kind == ClipKind::Still {
            let scales: Vec<SlideScale> = rows.iter().filter_map(|row| row.scale).collect();
            self.still_scale_row(ui, id, picks, &scales);
        }
    }

    /// A still clip's Scale (Encore's list in the Still Clip sheet; M6.1336 had it in the clip's right-click menu): set
    /// for every chosen still clip.
    fn still_scale_row(
        &mut self,
        ui: &mut Ui,
        id: TimelineId,
        picks: &[ClipPick],
        scales: &[SlideScale],
    ) {
        let current = scales.last().copied().unwrap_or_default();
        let mixed = shared(scales).is_none();
        let mut picked = None;
        ui.horizontal(|ui| {
            prop_label(ui, tl!("Scale:"));
            let width = field_width(ui, 0.0);
            picked = crate::select::Choice::new(tl!("Scale:"), current)
                .options(SlideScale::ALL.map(|scale| (scale, slide_scale_label(scale))))
                .mixed(mixed)
                .width(width)
                .show(ui)
                .picked;
        });
        let Some(scale) = picked.filter(|scale| mixed || *scale != current) else {
            return;
        };
        for pick in picks {
            if let ClipPick::Video(clip) = *pick {
                let _ = self.run_command(
                    "timeline.setStillScale",
                    json!({"timeline": id.0, "clip": clip, "scale": scale.as_str()}),
                );
            }
        }
    }

    /// Encore's Subtitle Clip sheet (text, duration, in and out points, highlight, stroke, justify, vertical alignment)
    /// of the subtitle clips `picks` (each its track and its place among the clips the track shows) of timeline `id`;
    /// the last is the one chosen last. Highlight, stroke and alignment are the clip's own or its track's (the
    /// default).
    pub(crate) fn subtitle_clips_sheet(
        &mut self,
        ui: &mut Ui,
        id: TimelineId,
        picks: &[(usize, usize)],
    ) {
        sheet_title(ui, tl!("Subtitle Clip"));
        let clips = self.chosen_cues(id, picks);
        let Some(primary) = clips.last().cloned() else {
            self.cue_focus = None;
            return;
        };
        let count = clips.len();
        // Sets `extra` of every chosen clip (a subtitle by its number among its file's subtitles).
        let set = |app: &mut Self, extra: &Value, texts_only: bool| {
            for clip in &clips {
                if texts_only && clip.cue.image.is_some() {
                    continue;
                }
                let mut extra = extra.clone();
                if let Some(map) = extra.as_object_mut() {
                    let _ = map.insert("cue".to_owned(), json!(clip.cue.number));
                }
                let _ = app.run_track_command("subtitle.setCue", (id, clip.track), &extra);
            }
        };
        let key = format!("{}_{}_{}_{count}", id.0, primary.track, primary.index);

        let texts: Vec<String> = clips.iter().map(|clip| clip.cue.text.clone()).collect();
        let text = shared(&texts).unwrap_or_else(|| tlf!("<< {n} Values >>", n = count));
        let mut changed_text = None;
        if primary.cue.image.is_some() {
            // A picture subtitle (an image script's) has its file's name for a text, as in Encore (M6.1303; this row
            // was Picture:).
            let labels: Vec<String> = clips
                .iter()
                .map(|clip| crate::subtitles::cue_label(&clip.cue))
                .collect();
            let label = shared(&labels).unwrap_or(text);
            text_row(ui, tl!("Text:"), &label);
        } else {
            ui.horizontal_top(|ui| {
                prop_label(ui, tl!("Text:"));
                changed_text = committed_text(ui, &format!("cue_text_{key}"), &text, true).1;
            });
        }
        if let Some(text) = changed_text {
            set(self, &json!({ "text": text }), true);
        }
        ui.divider();
        let times: Vec<[String; 3]> = clips
            .iter()
            .map(|clip| {
                // (M6.1406: in its title's frames.)
                let (start, end) = (clip.cue.start, clip.cue.end);
                [
                    self.timeline_seconds_text(id, (end - start).max(0.0)),
                    self.timeline_seconds_text(id, start),
                    self.timeline_seconds_text(id, end),
                ]
            })
            .collect();
        let timecode = |at: usize| -> String {
            shared(
                &times
                    .iter()
                    .map(|three| three.get(at).cloned().unwrap_or_default())
                    .collect::<Vec<String>>(),
            )
            .unwrap_or_default()
        };
        // M6.1677: Encore's Duration, In-Point and Out-Point are typed (docs/encore-behavior.md 9.155): a Duration and an
        // In-Point for every clip chosen, an Out-Point for one alone (what Encore does with one for several is not
        // known). They were read-only.
        let mut typed: Option<(CueRow, String)> = None;
        for (row, label, at) in [
            (CueRow::Duration, tl!("Duration:"), 0),
            (CueRow::In, tl!("In point:"), 1),
            (CueRow::Out, tl!("Out point:"), 2),
        ] {
            if row == CueRow::Out && count > 1 {
                text_row(ui, label, &timecode(at));
                continue;
            }
            ui.horizontal(|ui| {
                prop_label(ui, label);
                let field = format!("cue_time_{at}_{key}");
                if let Some(text) = committed_text(ui, &field, &timecode(at), false).1 {
                    typed = Some((row, text));
                }
            });
        }
        if let Some((row, text)) = typed {
            self.type_cue_time(id, &clips, row, &text);
        }
        ui.divider();

        // ハイライト（カラーグループ）: トラックのグループか、この字幕だけのグループ。
        let groups: Vec<Option<u8>> = clips.iter().map(|clip| clip.cue.look.group).collect();
        let shared_group = shared(&groups);
        let current_group = primary.cue.look.group;
        let track_group = tlf!(
            "Track Setting (Group {n})",
            n = primary.group.saturating_add(1)
        );
        let mut group_choice: Option<Option<u8>> = None;
        ui.horizontal(|ui| {
            prop_label(ui, tl!("Highlight:"));
            let group_name = |group: u8| tlf!("Group {n}", n = group.saturating_add(1));
            let width = field_width(ui, 0.0);
            let unlisted = match shared_group {
                Some(group) => group.map_or_else(|| track_group.clone(), group_name),
                None => String::new(),
            };
            group_choice = crate::select::Choice::new(tl!("Highlight:"), current_group)
                .option(None, track_group.clone())
                .options(
                    (0..disccraft_project::SubtitleColorSet::GROUPS)
                        .map(|group| (Some(group), group_name(group))),
                )
                .unlisted(unlisted)
                .mixed(shared_group.is_none())
                .width(width)
                .show(ui)
                .picked;
        });
        if let Some(choice) =
            group_choice.filter(|choice| shared_group.is_none() || *choice != current_group)
        {
            let group = json!({ "group": choice.map(|group| u64::from(group) + 1) });
            set(self, &group, false);
        }

        // 画像の字幕は描いてあるとおりに出る（位置もスクリプトのとおり）。M6.1303: Encore と同じく、ストロークは
        // 「不明」、整列は「なし」で、どちらも灰色（これまでは出さなかった）。揃えは DiscCraft の行で、画像にはない。
        if primary.cue.image.is_some() {
            self.picture_cue_rows(ui, &key);
            return;
        }
        self.cue_look_rows(ui, &clips, &key, &set);
    }

    /// The subtitle clips `picks` of timeline `id` (each its track and its place among the clips the track shows), as the
    /// Subtitle Clip sheet shows them.
    pub(crate) fn chosen_cues(
        &mut self,
        id: TimelineId,
        picks: &[(usize, usize)],
    ) -> Vec<ChosenCue> {
        let mut clips: Vec<ChosenCue> = Vec::new();
        for (track, index) in picks.iter().copied() {
            let Some(group) = self
                .session
                .project
                .timeline(id)
                .and_then(|timeline| timeline.subtitles.get(track))
                .map(|subtitle| subtitle.group)
            else {
                continue;
            };
            let cues = self.track_cues(id, track);
            if let Some(cue) = cues.get(index).cloned() {
                clips.push(ChosenCue {
                    track,
                    index,
                    group,
                    cue,
                });
            }
        }
        clips
    }

    /// M6.1677: `text` typed in the `row` of the Subtitle Clip sheet of the chosen `clips` of timeline `id`: the clips of
    /// each track go where Encore CS6 puts them ([`placed_cues`]), through `subtitle.placeCues` (all in one undo step),
    /// and stay chosen where they are then (one that went past others is in another place among them).
    ///
    /// M6.1689: the tracks' in one command (`"tracks"`): all of them or none, one Edit ▸ Undo also when it is put off behind
    /// an edit that waits for a file, and the clips are chosen again once it is made, by its answer (not when something
    /// else is chosen by then, as an import's asset). It was a command of each track: put off, each was a step of its own,
    /// and the window had no answer and left chosen the places the clips had had, where other subtitles were then; the
    /// tracks before one the engine refused moved.
    ///
    /// M6.1693: behind an edit put off, where the clips go is worked out once the edits before it are made, from where the
    /// clips typed for are then ([`Self::cues_typed`]: those a time typed before moved are followed). It was worked out
    /// when it was typed, from where the window showed them, and given the subtitles' numbers then: a second time typed
    /// for a clip the first moved past others went to the subtitle that had its number then, from where the clip had been.
    pub(crate) fn type_cue_time(
        &mut self,
        id: TimelineId,
        clips: &[ChosenCue],
        row: CueRow,
        text: &str,
    ) {
        let (num, den) = crate::timeline_view::timecode_rate(&self.session.project, id);
        let rate = disccraft_project::FrameRate::new(i64::from(num), i64::from(den));
        let Ok(time) = disccraft_project::parse_time_at(text, rate) else {
            self.status = crate::timeline_view::not_a_time(text);
            return;
        };
        let (time, shortest) = (time.0, shortest_cue(num, den));
        // (One the control channel sends comes after those put off, made first: M6.1399.)
        if !self.put_off.is_empty() && disccraft_build::waits_for_answers() {
            self.make_put_off(true);
        }
        if self.put_off.is_empty() {
            // (No time typed waits to follow a clip.)
            self.cue_moves.clear();
            let picks = self.chosen_clips(id);
            if let Some((params, then)) = self.cues_placed(id, clips, row, (time, shortest), picks)
            {
                let _ = self.run_command_then("subtitle.placeCues", params, then);
            }
            return;
        }
        let typed: Vec<TypedCue> = clips
            .iter()
            .map(|clip| TypedCue {
                track: clip.track,
                text: clip.cue.text.clone(),
                at: (
                    seconds_to_ticks(clip.cue.start),
                    seconds_to_ticks(clip.cue.end),
                ),
            })
            .collect();
        // M6.1695: not behind another edit that may number the subtitles or the tracks again.
        if self.numbers_wait(&crate::put_off_numbers::typed_cues(id.0), true) {
            let _ = self.refused_behind_put_off();
            return;
        }
        let since = self.cue_moves.len();
        self.put_off_typed_cues(move |app| {
            let clips = app.cues_typed(id, &typed, since);
            let picks: Vec<ClipPick> = clips
                .iter()
                .map(|clip| ClipPick::Cue(clip.track, clip.index))
                .collect();
            let Some((params, then)) = app.cues_placed(id, &clips, row, (time, shortest), picks)
            else {
                return Ok(());
            };
            match app.run_command_spread("subtitle.placeCues", params, Vec::new()) {
                Err(error) if error == disccraft_engine::STILL_READING => {
                    Err(disccraft_build::unread())
                }
                Ok(answer) => {
                    then(app, &answer);
                    Ok(())
                }
                Err(_) => Ok(()),
            }
        });
    }

    /// M6.1693: the clips of `typed` where timeline `id` shows them now, moved by the times typed since (from `since` on
    /// [`Self::cue_moves`]); those not found (moved or taken away by another edit) are left out.
    fn cues_typed(&mut self, id: TimelineId, typed: &[TypedCue], since: usize) -> Vec<ChosenCue> {
        let moves = self.cue_moves.get(since..).unwrap_or_default().to_vec();
        let mut picks = Vec::new();
        for cue in typed {
            let at = moves
                .iter()
                .filter(|moved| {
                    moved.timeline == id && moved.track == cue.track && moved.text == cue.text
                })
                .fold(
                    cue.at,
                    |at, moved| {
                        if near(moved.from, at) { moved.to } else { at }
                    },
                );
            let shown = self.track_cues(id, cue.track);
            if let Some(index) = shown.iter().position(|now| {
                now.text == cue.text
                    && near((seconds_to_ticks(now.start), seconds_to_ticks(now.end)), at)
            }) {
                picks.push((cue.track, index));
            }
        }
        self.chosen_cues(id, &picks)
    }

    /// The `subtitle.placeCues` of `clips` of timeline `id` for `time` typed in `row` (and the shortest clip made, ticks),
    /// and what is made with its answer: the moves are kept ([`Self::cue_moves`]), and the clips are chosen again where
    /// they are then while the clips chosen are still `picks`. `None` when none moves.
    fn cues_placed(
        &mut self,
        id: TimelineId,
        clips: &[ChosenCue],
        row: CueRow,
        (time, shortest): (i64, i64),
        picks: Vec<ClipPick>,
    ) -> Option<(Value, crate::put_off::Answered)> {
        let tracks: BTreeSet<usize> = clips.iter().map(|clip| clip.track).collect();
        // Each track's moves, and the numbers of the ones moved before.
        let mut asked: Vec<Value> = Vec::new();
        let mut moved: Vec<(usize, Vec<usize>)> = Vec::new();
        let mut made: Vec<CueMove> = Vec::new();
        for track in tracks {
            let cues = self.track_cues(id, track);
            let places: Vec<(i64, i64)> = cues
                .iter()
                .map(|cue| (seconds_to_ticks(cue.start), seconds_to_ticks(cue.end)))
                .collect();
            let chosen: Vec<usize> = clips
                .iter()
                .filter(|clip| clip.track == track)
                .map(|clip| clip.index)
                .collect();
            let Some(placed) = placed_cues(&places, &chosen, row, time, shortest) else {
                continue;
            };
            let Some(mut on) = self.track_params(id, track) else {
                continue;
            };
            let mut was = Vec::new();
            let mut moves = Vec::new();
            for (index, start, end) in placed {
                if let (Some(cue), Some(from)) = (cues.get(index), places.get(index)) {
                    was.push(cue.number);
                    moves.push(json!({ "cue": cue.number, "start": start, "end": end }));
                    made.push(CueMove {
                        timeline: id,
                        track,
                        text: cue.text.clone(),
                        from: *from,
                        to: (start, end),
                    });
                }
            }
            if let Some(map) = on.as_object_mut() {
                let _ = map.remove("timeline");
                let _ = map.insert("cues".to_owned(), Value::Array(moves));
            }
            asked.push(on);
            moved.push((track, was));
        }
        if asked.is_empty() {
            return None;
        }
        let chosen: Vec<(usize, usize)> = clips
            .iter()
            .map(|clip| (clip.track, clip.cue.number))
            .collect();
        let params = json!({ "timeline": id.0, "tracks": asked });
        let then: crate::put_off::Answered = Box::new(move |app, answer| {
            app.cue_moves.extend(made);
            if app.chosen_clips(id) != picks {
                return;
            }
            // Each moved one's number afterwards, by its track and its number before.
            let mut numbers: BTreeMap<(usize, usize), usize> = BTreeMap::new();
            let told = answer
                .get("tracks")
                .and_then(Value::as_array)
                .map(Vec::as_slice)
                .unwrap_or_default();
            for ((track, was), told) in moved.iter().zip(told) {
                let now = told
                    .get("cues")
                    .and_then(Value::as_array)
                    .map(|now| now.iter().filter_map(Value::as_u64))
                    .into_iter()
                    .flatten();
                for (was, now) in was.iter().zip(now) {
                    if let Ok(now) = usize::try_from(now) {
                        let _ = numbers.insert((*track, *was), now);
                    }
                }
            }
            let mut picks = Vec::new();
            for (track, number) in chosen {
                let number = numbers.get(&(track, number)).copied().unwrap_or(number);
                let cues = app.track_cues(id, track);
                if let Some(index) = cues.iter().position(|cue| cue.number == number) {
                    picks.push(ClipPick::Cue(track, index));
                }
            }
            app.choose_clips(id, picks);
        });
        Some((params, then))
    }

    /// The greyed rows of a picture subtitle's sheet: its stroke unknown, its alignment none.
    fn picture_cue_rows(&mut self, ui: &mut Ui, key: &str) {
        ui.horizontal(|ui| {
            prop_label(ui, tl!("Stroke:"));
            let width = field_width(ui, 0.0);
            ui.add_enabled_ui(false, |ui| {
                let _ = crate::select::Choice::new(tl!("Stroke:"), ())
                    .unlisted(tl!("Unknown"))
                    .width(width)
                    .show(ui);
            });
        });
        ui.horizontal(|ui| {
            prop_label(ui, tl!("Vertical Alignment:"));
            ui.add_enabled_ui(false, |ui| {
                let (field, _) =
                    committed_text(ui, &format!("cue_align_{key}"), tl!("None"), false);
                crate::accessible::name_field(
                    &field,
                    tl!("Vertical Alignment:").trim_end_matches([':', '：']),
                );
            });
        });
    }

    /// The stroke, justify and vertical alignment of the text subtitles `clips` (the last the one chosen last), each
    /// set for all of them by `set`.
    fn cue_look_rows(
        &mut self,
        ui: &mut Ui,
        clips: &[ChosenCue],
        key: &str,
        set: &dyn Fn(&mut Self, &Value, bool),
    ) {
        let Some(primary) = clips.last() else {
            return;
        };
        // ストローク。
        let strokes: Vec<_> = clips
            .iter()
            .map(|clip| clip.cue.look.stroke.unwrap_or_default())
            .collect();
        let shared_stroke = shared(&strokes);
        let current_stroke = primary.cue.look.stroke.unwrap_or_default();
        let mut stroke_choice = None;
        ui.horizontal(|ui| {
            prop_label(ui, tl!("Stroke:"));
            let width = field_width(ui, 0.0);
            stroke_choice = crate::select::Choice::new(tl!("Stroke:"), current_stroke)
                .options(
                    disccraft_project::SlideStroke::ALL
                        .map(|stroke| (stroke, slide_stroke_label(stroke))),
                )
                .mixed(shared_stroke.is_none())
                .width(width)
                .show(ui)
                .picked;
        });
        if let Some(stroke) =
            stroke_choice.filter(|stroke| shared_stroke.is_none() || *stroke != current_stroke)
        {
            set(self, &json!({ "stroke": stroke.as_str() }), true);
        }

        // 揃え（左 / 中央 / 右。Encore の文字パネルの段落の揃え）。
        let sides: Vec<_> = clips
            .iter()
            .map(|clip| clip.cue.look.justify.unwrap_or_default())
            .collect();
        let shared_side = shared(&sides);
        let current_justify = primary.cue.look.justify.unwrap_or_default();
        let mut justify_choice = None;
        ui.horizontal(|ui| {
            prop_label(ui, tl!("Justify:"));
            let width = field_width(ui, 0.0);
            justify_choice = crate::select::Choice::new(tl!("Justify:"), current_justify)
                .options(
                    disccraft_project::SubtitleJustify::ALL.map(|side| (side, justify_label(side))),
                )
                .mixed(shared_side.is_none())
                .width(width)
                .show(ui)
                .picked;
        });
        if let Some(side) =
            justify_choice.filter(|side| shared_side.is_none() || *side != current_justify)
        {
            set(self, &json!({ "justify": side.as_str() }), true);
        }

        // 整列（上からの位置。100 % が下）。複数で違うときは空の欄に打つ。
        let aligns: Vec<u8> = clips
            .iter()
            .map(|clip| clip.cue.look.align.unwrap_or(100))
            .collect();
        let Some(current_align) = shared(&aligns) else {
            let mut typed = None;
            ui.horizontal(|ui| {
                prop_label(ui, tl!("Vertical Alignment:"));
                let (field, committed) =
                    committed_text(ui, &format!("cue_aligns_{key}"), "", false);
                crate::accessible::name_field(
                    &field,
                    tl!("Vertical Alignment:").trim_end_matches([':', '：']),
                );
                typed = committed;
            });
            let align =
                typed.and_then(|text| text.trim().trim_end_matches('%').trim().parse::<u8>().ok());
            if let Some(align) = align.filter(|align| *align <= 100) {
                set(self, &json!({ "align": align }), true);
            }
            return;
        };
        let mut align = current_align;
        let mut align_done = false;
        ui.horizontal(|ui| {
            prop_label(ui, tl!("Vertical Alignment:"));
            let response = ui.add(
                crate::widgets::Number::new(&mut align)
                    .range(0..=100)
                    .suffix(" %"),
            );
            align_done = response.drag_stopped() || response.lost_focus();
            let editing = egui::Id::unique(("cue_align_edit", key));
            if response.dragged() || response.has_focus() {
                ui.data_mut(|data| data.insert_temp(editing, align));
            } else if let Some(pending) = ui.data_mut(|data| data.remove_temp::<u8>(editing)) {
                align = pending;
                align_done = true;
            }
        });
        if align_done && align != current_align {
            set(self, &json!({ "align": align }), true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{CueRow, placed_cues};

    /// A timecode in frames at 30 a second (what the sheet measures in does not change where clips go).
    fn tc(seconds: i64, frames: i64) -> i64 {
        seconds * 30 + frames
    }

    /// M6.1677: where the chosen subtitle clips go for a Duration, an In-Point or an Out-Point typed in the Subtitle
    /// Clip sheet, as measured in Encore CS6 (docs/encore-behavior.md 9.155; 12 frames the shortest).
    #[test]
    fn typed_times_put_the_chosen_clips_where_encore_does() {
        let place = |clips: &[(i64, i64)], chosen: &[usize], row, time| {
            placed_cues(clips, chosen, row, time, 12)
        };
        let s = |seconds: i64| tc(seconds, 0);
        // Duration: up to the next clip's start (Three 14 + 15 s ends at Four, 12 s), not up to the end of the
        // timeline, at least 12 frames (0;05 makes 0;12), for each chosen.
        let four = [
            (s(8), s(10)),
            (s(10), s(13)),
            (s(14), s(20)),
            (s(26), s(30)),
        ];
        assert_eq!(
            place(&four, &[2], CueRow::Duration, s(15)),
            Some(vec![(2, s(14), s(26))])
        );
        assert_eq!(
            place(&four, &[3], CueRow::Duration, s(15)),
            Some(vec![(3, s(26), s(41))])
        );
        assert_eq!(
            place(&four, &[3, 0], CueRow::Duration, 5),
            Some(vec![(0, s(8), s(8) + 12), (3, s(26), s(26) + 12)])
        );
        // In-Point: one after another from it, gaps closed (One 8-10 and Two 11-14, In 42: 42-44 and 44-47; In 8 from
        // 0;10 and 3: 8-10 and 10-13), else the free place nearest that holds them (In 20 against Three at 14: 9-14).
        let apart = [
            (s(8), s(10)),
            (s(11), s(14)),
            (s(14), s(26)),
            (s(26), s(41)),
        ];
        assert_eq!(
            place(&apart, &[0, 1], CueRow::In, s(42)),
            Some(vec![(0, s(42), s(44)), (1, s(44), s(47))])
        );
        let early = [(tc(0, 10), tc(2, 10)), (s(3), s(6)), (s(14), s(26))];
        assert_eq!(
            place(&early, &[1, 0], CueRow::In, s(8)),
            Some(vec![(0, s(8), s(10)), (1, s(10), s(13))])
        );
        let close = [
            (s(8), s(10)),
            (s(10), s(13)),
            (s(14), s(26)),
            (s(26), s(41)),
        ];
        assert_eq!(
            place(&close, &[0, 1], CueRow::In, s(20)),
            Some(vec![(0, s(9), s(11)), (1, s(11), s(14))])
        );
        // Three (12 s) In 30 before Four at 32;20: 20;20-32;20. Two (3 s) In 33: after Four (47;20), nearer than
        // before Three (17;20). One (0;12) In 21 before Three at 20;20: 20;08-20;20.
        let (two, one) = ((s(6), s(9)), (s(9), tc(9, 12)));
        let three = [two, one, (s(14), s(26)), (tc(32, 20), tc(47, 20))];
        assert_eq!(
            place(&three, &[2], CueRow::In, s(30)),
            Some(vec![(2, tc(20, 20), tc(32, 20))])
        );
        let moved = [two, one, (tc(20, 20), tc(32, 20)), (tc(32, 20), tc(47, 20))];
        assert_eq!(
            place(&moved, &[0], CueRow::In, s(33)),
            Some(vec![(0, tc(47, 20), tc(50, 20))])
        );
        let after = [
            one,
            (tc(20, 20), tc(32, 20)),
            (tc(32, 20), tc(47, 20)),
            (tc(47, 20), tc(50, 20)),
        ];
        assert_eq!(
            place(&after, &[0], CueRow::In, s(21)),
            Some(vec![(0, tc(20, 8), tc(20, 20))])
        );
        // Two places as near (before Four, 8-10, and after it, 14-16, for 11): the earlier.
        let middle = [(s(0), s(2)), (s(10), s(14))];
        assert_eq!(
            place(&middle, &[0], CueRow::In, s(11)),
            Some(vec![(0, s(8), s(10))])
        );
        // Out-Point of one: up to the next clip's start (One Out 12 with Two at 11: 11), at least 12 frames long; of
        // several, nothing.
        let pair = [(s(9), s(10)), (s(11), s(14))];
        assert_eq!(
            place(&pair, &[0], CueRow::Out, s(12)),
            Some(vec![(0, s(9), s(11))])
        );
        assert_eq!(
            place(&pair, &[1], CueRow::Out, s(10)),
            Some(vec![(1, s(11), s(11) + 12)])
        );
        assert_eq!(place(&pair, &[0, 1], CueRow::Out, s(20)), None);
        // Where they are already, and none there: nothing moves.
        assert_eq!(place(&pair, &[0], CueRow::In, s(9)), None);
        assert_eq!(place(&pair, &[1], CueRow::Duration, s(3)), None);
        assert_eq!(place(&pair, &[5], CueRow::In, s(30)), None);
    }
}
