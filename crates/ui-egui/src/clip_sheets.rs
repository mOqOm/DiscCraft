//! M6.1357: the sheets of a timeline's clips in the Properties panel, as Encore CS6's (docs/encore-behavior.md 9.94, 9.86):
//! Video Clip, Still Clip, Audio Clip and Subtitle Clip, for one clip or for several of one kind chosen together.
//!
//! A row the chosen clips share shows its value; where they differ, the name reads `<< n Values >>`, the sizes `--` and
//! the other rows are empty, as in Encore. Clips of different kinds chosen together get Encore's Mixed Selection. The
//! rows of a video, still or audio clip are read-only but a still clip's Scale; a subtitle clip's Text, Highlight,
//! Stroke, Justify and Vertical Alignment are set for every chosen subtitle clip at once (one step of Edit ▸ Undo).
//! (Encore's Video Clip has a Closed Caption row too: DiscCraft makes no closed captions.)

use disccraft_project::{AssetKind, SlideScale, TimelineId};
use egui::Ui;
use serde_json::{Value, json};

use crate::app::DiscCraftApp;
use crate::i18n::{tl, tlf};
use crate::properties::{
    committed_text, field_width, justify_label, prop_label, sheet_title, slide_scale_label,
    slide_stroke_label, text_row,
};
use crate::timeline_view::ClipPick;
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
struct ChosenCue {
    track: usize,
    index: usize,
    /// The track's own colour group.
    group: u8,
    cue: crate::subtitles::SubtitleCue,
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
        text_row(ui, tl!("Duration:"), &timecode(0));
        text_row(ui, tl!("In point:"), &timecode(1));
        text_row(ui, tl!("Out point:"), &timecode(2));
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
