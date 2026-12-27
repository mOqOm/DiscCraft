//! タイムライン ▸ オーディオトラックを追加… / 字幕トラックを追加… / オーディオトラックを削除 / 字幕トラックを削除
//! （Encore のタイムラインメニューと同じ項目。[docs/ui-parity.md](../../../docs/ui-parity.md) §3.1）。
//!
//! DiscCraft のトラックは必ずアセットを持つので、追加のときにアセットと言語をダイアログで選ぶ。オーディオ
//! トラックには、音声のファイルのほか、音声のある映像のファイル（その音声）も置ける（Encore と同じく、映像と
//! 音声は別のトラック）。

use crate::app::{DiscCraftApp, Selection};
use crate::gui_params;
use crate::i18n::{tl, tlf};

use craft_ui::sections::DialogRole;
use disccraft_menu::subtitle_file::LeftOut;
use disccraft_project::{AssetId, AssetKind, CueLook, SubtitleJustify, TimelineId};
use serde_json::{Value, json};

/// The width of the import dialog's Track and Justify choices.
const IMPORT_CHOICE_WIDTH: f32 = 120.0;

/// トラックの種類。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TrackKind {
    /// オーディオトラック。
    Audio,
    /// 字幕トラック。
    Subtitle,
}

impl TrackKind {
    /// ダイアログの見出し。
    fn title(self) -> &'static str {
        match self {
            Self::Audio => tl!("Add Audio Track"),
            Self::Subtitle => tl!("Add Subtitle Track"),
        }
    }

    /// 追加するコマンドとパラメータ。
    fn add_command(self, timeline: u64, asset: u64, language: &str) -> (&'static str, Value) {
        match self {
            Self::Audio => (
                "timeline.addAudioTrack",
                gui_params::add_audio_track(timeline, asset, language),
            ),
            Self::Subtitle => (
                "timeline.addSubtitleTrack",
                gui_params::add_subtitle_track(timeline, asset, language),
            ),
        }
    }

    /// 削除するコマンド。
    fn remove_command(self) -> &'static str {
        match self {
            Self::Audio => "timeline.removeAudioTrack",
            Self::Subtitle => "timeline.removeSubtitleTrack",
        }
    }
}

/// 「トラックを追加」ダイアログの状態。
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TrackDialog {
    /// 追加先のタイムライン。
    timeline: TimelineId,
    /// トラックの種類。
    kind: TrackKind,
    /// 選んだアセット。
    asset: Option<AssetId>,
    /// 言語コード（ja、en など）。
    language: String,
    /// M6.1475: Timeline ▸ Import Subtitles ▸ Text Script…'s place for the subtitles (`None` for Add Track).
    import: Option<ImportPlace>,
}

/// M6.1475: where Timeline ▸ Import Subtitles ▸ Text Script… puts what it reads, as Encore's import dialog
/// (docs/encore-behavior.md 9.118, 9.119): the track (`None`: a new one), the text frame (in [`CueLook::frame`]'s
/// units, shown in pixels of the title's picture), the side and the place from the top (100 %: the bottom).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ImportPlace {
    /// The subtitle track they go on; `None` for a new one.
    track: Option<usize>,
    /// The title's picture in pixels (720 x 480 on an NTSC DVD), which the frame's fields count in.
    size: (u32, u32),
    /// The text frame: left, top, right, bottom.
    frame: [u16; 4],
    /// The side.
    justify: SubtitleJustify,
    /// The place from the top, 0 to 100.
    from_top: u8,
    /// M6.1584: the lines of the text script that are left out, which the dialog tells of (Encore asks Skip, Skip All or
    /// Cancel of each before its dialog: docs/encore-behavior.md 9.139). M6.1594: how many, and the first of each kind.
    left_out: LeftOut,
}

/// The side and the place from the top that the last import was given (Encore's import dialog remembers them, and not
/// the text frame: docs/encore-behavior.md 9.118). At first Encore's: left, at the bottom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ImportLook {
    /// The side.
    pub(crate) justify: SubtitleJustify,
    /// The place from the top.
    pub(crate) from_top: u8,
}

impl Default for ImportLook {
    fn default() -> Self {
        Self {
            justify: SubtitleJustify::Left,
            from_top: 100,
        }
    }
}

/// `units` of [`CueLook::frame`] in pixels of a side `pixels` long.
fn to_pixels(units: u16, pixels: u32) -> u32 {
    let whole = u32::from(CueLook::FRAME_UNITS);
    (u32::from(units).saturating_mul(pixels) + whole / 2) / whole.max(1)
}

/// `pixels` of a side `side` long in [`CueLook::frame`]'s units (at most the whole side).
fn to_units(pixels: u32, side: u32) -> u16 {
    let whole = u32::from(CueLook::FRAME_UNITS);
    let units = (u64::from(pixels.min(side)) * u64::from(whole) + u64::from(side) / 2)
        / u64::from(side.max(1));
    u16::try_from(units).unwrap_or(CueLook::FRAME_UNITS)
}

/// M6.1584: the warnings of the lines of a text script that are left out, as the image script's (M6.1268): Encore asks
/// Skip, Skip All or Cancel of each, "Invalid line found in subtitle script" of a line that is no subtitle and "No text
/// found in script line" of a subtitle with no text (docs/encore-behavior.md 9.139). Before, the first refused the file.
fn left_out_rows(ui: &mut egui::Ui, left_out: &LeftOut) {
    if let Some(first) = &left_out.first_stray {
        crate::theme::status_label(
            ui,
            crate::theme::Status::Warning,
            tlf!(
                "{n} lines are not subtitles, such as line {number}: “{line}”",
                n = left_out.strays,
                number = first.number,
                line = quoted(&first.line)
            ),
        );
    }
    if let Some(first) = &left_out.first_textless {
        crate::theme::status_label(
            ui,
            crate::theme::Status::Warning,
            tlf!(
                "{n} subtitles have no text, such as line {number}: “{line}”",
                n = left_out.textless,
                number = first.number,
                line = quoted(&first.line)
            ),
        );
    }
    if !left_out.is_empty() {
        ui.label(tl!("OK leaves them out."));
    }
}

/// The most characters of a line left out that [`left_out_rows`] shows.
const QUOTED_CHARS: usize = 80;

/// M6.1594: `line` as [`left_out_rows`] shows it: its first [`QUOTED_CHARS`] characters, and "…" when it goes on. A line of
/// a file that is no script can be as long as the file (4 MB), and the dialog laid it out whole in each pass.
fn quoted(line: &str) -> String {
    let mut chars = line.chars();
    let mut shown: String = chars.by_ref().take(QUOTED_CHARS).collect();
    if chars.next().is_some() {
        shown.push('…');
    }
    shown
}

impl ImportPlace {
    /// The parameters of the import: `timeline.addSubtitleTrack`'s for a new track, else `subtitle.importToTrack`'s.
    fn command(&self, timeline: u64, asset: u64, language: &str) -> (&'static str, Value) {
        let mut params = match self.track {
            None => gui_params::add_subtitle_track(timeline, asset, language),
            Some(track) => json!({ "timeline": timeline, "track": track, "asset": asset }),
        };
        if let Some(map) = params.as_object_mut() {
            let _ = map.insert("justify".to_owned(), json!(self.justify.as_str()));
            let _ = map.insert("frame".to_owned(), json!(self.frame));
            // At the bottom is a subtitle's own place (left out, as before M6.1475).
            if self.from_top < 100 {
                let _ = map.insert("align".to_owned(), json!(self.from_top));
            }
        }
        let command = match self.track {
            None => "timeline.addSubtitleTrack",
            Some(_) => "subtitle.importToTrack",
        };
        (command, params)
    }
}

impl DiscCraftApp {
    /// タイムラインメニューの対象: 選択中のタイムライン、なければタイムラインビューアのタイムライン（Encore と
    /// 同じく、ビューアに出ているタイムラインにトラックを足せる）。
    pub(crate) fn selected_timeline(&self) -> Option<TimelineId> {
        match self.selection {
            Selection::Timeline(id) => Some(id),
            _ => self.viewer_timeline(),
        }
    }

    /// 選択中のタイムラインにある、`kind` のトラックの数。
    pub(crate) fn track_count(&self, kind: TrackKind) -> usize {
        let Some(timeline) = self
            .selected_timeline()
            .and_then(|id| self.session.project.timeline(id))
        else {
            return 0;
        };
        match kind {
            TrackKind::Audio => timeline.audio.len(),
            TrackKind::Subtitle => timeline.subtitles.len(),
        }
    }

    /// 「トラックを追加」ダイアログを開く。最初のアセットを選んでおく。
    pub(crate) fn open_track_dialog(&mut self, kind: TrackKind) {
        let Some(timeline) = self.selected_timeline() else {
            return;
        };
        let asset = self.track_assets(kind).first().map(|(id, _)| *id);
        let language = self.default_track_language(kind);
        self.track_dialog = Some(TrackDialog {
            timeline,
            kind,
            asset,
            language,
            import: None,
        });
    }

    /// 新しいトラックの言語の初め: 環境設定 ▸ タイムライン の言語、なければディスクのオーディオの言語、なければ
    /// DiscCraft の表示言語（M13.8 と同じ）。
    pub(crate) fn default_track_language(&self, kind: TrackKind) -> String {
        let preferred = match kind {
            TrackKind::Audio => &self.timeline_prefs.audio_language,
            TrackKind::Subtitle => &self.timeline_prefs.subtitle_language,
        };
        if !preferred.is_empty() {
            return preferred.clone();
        }
        self.session
            .project
            .settings
            .audio_language
            .clone()
            .unwrap_or_else(|| crate::i18n::current().code().to_owned())
    }

    /// プロジェクトパネルからタイムラインビューアへドロップされた項目（Encore と同じく、素材をタイムラインへ
    /// ドラッグして足す）: 映像はビデオトラックの最後へ（音はそれに付いて。空のタイムラインでは最初のクリップに）、
    /// 音声は音声トラック、字幕は字幕トラックとして、その場で足す（取り消せる）。
    pub(crate) fn drop_on_timeline(&mut self, timeline: TimelineId, item: u64) {
        let asset = AssetId(item);
        let Some(kind) = self
            .session
            .project
            .assets
            .get(&asset)
            .map(|asset| asset.kind)
        else {
            self.status =
                tl!("Drop audio, a video with sound or subtitles onto a timeline").to_string();
            return;
        };
        // Encore: a video dropped on the timeline is butted on to the end of the clips, with a chapter at the join,
        // and its sound goes with it (M6.579: a video with sound added only its sound as a track before, so an empty
        // timeline got no picture); on an empty timeline it becomes the first clip.
        // M6.1336: a picture goes on as a still clip, its length asked first (Encore's Edit Still Duration).
        if kind == disccraft_project::AssetKind::Image {
            self.ask_still_duration(crate::still_duration::StillThen::Drop(timeline, item));
            return;
        }
        if kind == disccraft_project::AssetKind::Video {
            if let Some(answer) = self.run_command(
                "timeline.appendVideo",
                serde_json::json!({ "timeline": timeline.0, "asset": item }),
            ) {
                // (M6.1040: what could not be taken of it is said rather.)
                self.status = crate::undecoded::source_words(&answer)
                    .unwrap_or_else(|| tl!("Added a video clip").to_string());
            }
            return;
        }
        let track = match kind {
            disccraft_project::AssetKind::Audio => Some(TrackKind::Audio),
            disccraft_project::AssetKind::Subtitle => Some(TrackKind::Subtitle),
            _ => None,
        };
        let Some(track) = track else {
            self.status =
                tl!("Drop audio, a video with sound or subtitles onto a timeline").to_string();
            return;
        };
        // M6.1000: subtitles whose file name says their language are in it, as through Import Subtitles.
        let named = (track == TrackKind::Subtitle)
            .then(|| self.session.project.assets.get(&asset))
            .flatten()
            .and_then(|found| {
                crate::subtitles::language_from_name(std::path::Path::new(&found.path))
            });
        let language = named.unwrap_or_else(|| self.default_track_language(track));
        let (command, params) = track.add_command(timeline.0, item, &language);
        if self.run_command(command, params).is_some() {
            self.status = match track {
                TrackKind::Audio => tl!("Added an audio track").to_string(),
                TrackKind::Subtitle => tl!("Added a subtitle track").to_string(),
            };
        }
    }

    /// `asset` を選んだ状態でトラックの追加ダイアログを開く（字幕を読み込み… の続き）。
    pub(crate) fn open_track_dialog_with(
        &mut self,
        timeline: TimelineId,
        kind: TrackKind,
        asset: AssetId,
        language: String,
    ) {
        self.track_dialog = Some(TrackDialog {
            timeline,
            kind,
            asset: Some(asset),
            language,
            import: None,
        });
    }

    /// M6.1475: the dialog of Timeline ▸ Import Subtitles ▸ Text Script… for the file read as `asset`, as Encore's
    /// import dialog opens (docs/encore-behavior.md 9.118): on the last subtitle track there is (a new one when there is
    /// none), in the title-safe frame each time, with the side and the place from the top the last import was given.
    /// M6.1584: it tells of the lines of the text script that are `left_out` (Encore asks of each, 9.139).
    pub(crate) fn open_subtitle_import(
        &mut self,
        timeline: TimelineId,
        (asset, left_out): (AssetId, LeftOut),
        language: String,
    ) {
        let tracks = self
            .session
            .project
            .timeline(timeline)
            .map_or(0, |found| found.subtitles.len());
        // M6.1522: the last that takes text (a track of a disc's subtitle pictures does not).
        let last = (0..tracks)
            .rev()
            .find(|track| self.picture_track_path(timeline, *track).is_none());
        let look = self.subtitle_import_look;
        self.track_dialog = Some(TrackDialog {
            timeline,
            kind: TrackKind::Subtitle,
            asset: Some(asset),
            language,
            import: Some(ImportPlace {
                track: last,
                size: self.import_frame_size(timeline),
                frame: CueLook::TITLE_SAFE,
                justify: look.justify,
                from_top: look.from_top,
                left_out,
            }),
        });
    }

    /// The picture of `timeline`'s title in pixels, as the disc has it (720 x 480 on an NTSC DVD, the HD frame of an HD
    /// Blu-ray title), which the import dialog's text frame is counted in.
    fn import_frame_size(&self, timeline: TimelineId) -> (u32, u32) {
        let project = &self.session.project;
        let found = project.timeline(timeline);
        let hd = match found {
            Some(found) => crate::preview_playback::title_hd(project, found),
            None => crate::preview_playback::disc_hd(&project.settings),
        };
        if let Some((width, height, _, _)) = hd {
            return (width, height);
        }
        let standard = found.map_or(project.settings.standard, |found| {
            crate::preview_playback::title_standard(project, found)
        });
        crate::properties::frame_size(standard)
    }

    /// 選択中のタイムラインの、見出しで選んだ `kind` のトラックを削除する（M6.1323。Encore と同じ。それまでは
    /// いちばん下のトラック）。選んだ場所はそのまま（Encore: 次のトラックが同じ番号で選ばれる）。
    pub(crate) fn remove_chosen_track(&mut self, kind: TrackKind) {
        let Some(timeline) = self.selected_timeline() else {
            return;
        };
        let subtitle = kind == TrackKind::Subtitle;
        let Some(track) = self.chosen_track(timeline, subtitle) else {
            return;
        };
        if self
            .run_command(
                kind.remove_command(),
                gui_params::remove_track(timeline.0, track),
            )
            .is_some()
        {
            self.choose_track(timeline, subtitle, track);
        }
    }

    /// `kind` のトラックに置けるアセット（id と名前、プロジェクトの順）。オーディオトラックには音声のファイルと、
    /// 音声のある映像のファイル（名前に「の音声」を添える）。
    fn track_assets(&mut self, kind: TrackKind) -> Vec<(AssetId, String)> {
        let candidates: Vec<(AssetId, AssetKind, String)> = self
            .session
            .project
            .assets
            .values()
            .map(|asset| (asset.id, asset.kind, asset.name.clone()))
            .collect();
        let mut out = Vec::new();
        for (id, asset_kind, name) in candidates {
            match (kind, asset_kind) {
                (TrackKind::Audio, AssetKind::Audio)
                | (TrackKind::Subtitle, AssetKind::Subtitle) => {
                    out.push((id, name));
                }
                (TrackKind::Audio, AssetKind::Video) if self.asset_probe(id).audio => {
                    out.push((id, tlf!("{name} (sound)", name = name)));
                }
                _ => {}
            }
        }
        out
    }

    /// 「トラックを追加」ダイアログ（開いているときだけ描く）。
    pub(crate) fn track_dialog_window(&mut self, ui: &mut egui::Ui) {
        let Some(mut state) = self.track_dialog.clone() else {
            return;
        };
        let assets = self.track_assets(state.kind);
        let tracks = self
            .session
            .project
            .timeline(state.timeline)
            .map_or(0, |found| found.subtitles.len());
        // M6.1522: which tracks take subtitles of text: not those of a disc's subtitle pictures, and none when the file
        // chosen is such pictures (it goes on a new track).
        let pictures = state.asset.is_some_and(|asset| {
            self.session
                .project
                .assets
                .get(&asset)
                .is_some_and(|asset| {
                    disccraft_build::is_picture_track(std::path::Path::new(&asset.path))
                })
        });
        let takes_text: Vec<bool> = (0..tracks)
            .map(|track| !pictures && self.picture_track_path(state.timeline, track).is_none())
            .collect();
        if let Some(place) = state.import.as_mut()
            && place
                .track
                .is_some_and(|track| takes_text.get(track) != Some(&true))
        {
            place.track = None;
        }

        let frame_ok = state
            .import
            .as_ref()
            .is_none_or(|place| CueLook::frame_is_valid(place.frame));
        // What an import into a track that is there takes off it (said before OK: it is the default on a timeline
        // with subtitle tracks, as in Encore).
        let replacing = match state.import.as_ref().and_then(|place| place.track) {
            Some(track) => match state.asset {
                Some(asset) => {
                    let shown = self.track_cues(state.timeline, track);
                    let read = self.subtitle_cues(asset);
                    replaced(&shown, &read)
                }
                None => 0,
            },
            None => 0,
        };
        let has_asset = state.asset.is_some() && frame_ok;
        let title = match state.import {
            Some(_) => tl!("Import Subtitles"),
            None => state.kind.title(),
        };
        let answer = crate::widgets::dialog("track_dialog", title)
            .button_if(tl!("OK"), DialogRole::Accept, has_asset)
            .button(tl!("Cancel"), DialogRole::Cancel)
            .show(ui, |ui| {
                ui.set_width(340.0);
                egui::Grid::new("track_dialog_grid")
                    .num_columns(2)
                    .spacing([8.0, 6.0])
                    .show(ui, |ui| {
                        ui.label(tl!("Asset:"));
                        let current = assets
                            .iter()
                            .find(|(id, _)| Some(*id) == state.asset)
                            .map_or_else(|| tl!("None").to_owned(), |(_, name)| name.clone());
                        if let Some(asset) = crate::select::Choice::new(tl!("Asset:"), state.asset)
                            .options(assets.iter().map(|(id, name)| (Some(*id), name.clone())))
                            .unlisted(current)
                            .width(220.0)
                            .show(ui)
                            .picked
                        {
                            state.asset = asset;
                        }
                        ui.end_row();

                        if let Some(place) = state.import.as_mut() {
                            import_track_row(ui, place, &takes_text);
                        }

                        ui.label(tl!("Language:"));
                        // (A track that is there keeps its language.)
                        let new_track = state
                            .import
                            .as_ref()
                            .is_none_or(|place| place.track.is_none());
                        let _ = ui.add_enabled_ui(new_track, |ui| {
                            ui.add(
                                crate::widgets::Text::singleline(&mut state.language)
                                    .desired_width(80.0),
                            );
                        });
                        ui.end_row();

                        if let Some(place) = state.import.as_mut() {
                            import_place_rows(ui, place);
                        }
                    });
                if !frame_ok {
                    ui.small(tl!(
                        "The text frame must be at least 2 % of the picture wide and high."
                    ));
                }
                if replacing > 0 {
                    ui.label(tlf!(
                        "{n} subtitles of this track will be replaced",
                        n = replacing
                    ));
                }
                if let Some(place) = &state.import {
                    left_out_rows(ui, &place.left_out);
                }
                if assets.is_empty() {
                    ui.small(match state.kind {
                        TrackKind::Audio => {
                            tl!("Import an audio file or a video with sound first.")
                        }
                        TrackKind::Subtitle => tl!("Import a subtitle file (.srt) first."),
                    });
                }
            });

        match answer.accepted() {
            Some(true) => {
                self.track_dialog = None;
                if let Some(asset) = state.asset {
                    let language = state.language.trim();
                    let (command, params) = match &state.import {
                        Some(place) => place.command(state.timeline.0, asset.0, language),
                        None => state.kind.add_command(state.timeline.0, asset.0, language),
                    };
                    let added = self.run_command(command, params);
                    if let (Some(place), Some(_)) = (&state.import, &added) {
                        // The next import starts with this one's side and place (Encore's dialog remembers them).
                        self.subtitle_import_look = ImportLook {
                            justify: place.justify,
                            from_top: place.from_top,
                        };
                    }
                    // Encore と同じく、足した字幕トラック（読み込んだトラック）をモニターに出す。
                    let shown = state
                        .import
                        .as_ref()
                        .and_then(|place| place.track)
                        .or_else(|| {
                            added
                                .as_ref()
                                .and_then(|value| value.get("track").and_then(Value::as_u64))
                                .and_then(|track| usize::try_from(track).ok())
                        });
                    if state.kind == TrackKind::Subtitle
                        && added.is_some()
                        && let Some(track) = shown
                    {
                        self.show_subtitle(state.timeline, Some(track));
                    }
                    // What went into the track that is there, and what it took off.
                    if let (Some(_), Some(answer)) =
                        (state.import.as_ref().and_then(|place| place.track), &added)
                    {
                        let count =
                            |key: &str| answer.get(key).and_then(Value::as_u64).unwrap_or(0);
                        self.status = match count("removed") {
                            0 => tlf!("Added {n} subtitles to the track", n = count("added")),
                            removed => tlf!(
                                "Added {n} subtitles to the track and took off the {removed} they overlapped",
                                n = count("added"),
                                removed = removed
                            ),
                        };
                    }
                }
            }
            Some(false) => self.track_dialog = None,
            None => self.track_dialog = Some(state),
        }
    }
}

/// How many of the subtitles `shown` (a track's, at their times on the timeline) overlap one of `read` (a file's, at its
/// own times), and so are taken off the track when the file is imported into it (as `subtitle.importToTrack` takes
/// them: docs/encore-behavior.md 9.120). Ends that only touch do not overlap.
fn replaced(
    shown: &[crate::subtitles::SubtitleCue],
    read: &[crate::subtitles::SubtitleCue],
) -> usize {
    let mut spans: Vec<(f64, f64)> = read.iter().map(|cue| (cue.start, cue.end)).collect();
    spans.sort_by(|one, other| one.0.total_cmp(&other.0));
    // The furthest end of the file's subtitles up to each.
    let mut furthest = f64::NEG_INFINITY;
    let reach: Vec<f64> = spans
        .iter()
        .map(|(_, end)| {
            furthest = furthest.max(*end);
            furthest
        })
        .collect();
    shown
        .iter()
        .filter(|cue| {
            let before = spans.partition_point(|(start, _)| *start < cue.end);
            before
                .checked_sub(1)
                .and_then(|last| reach.get(last))
                .is_some_and(|end| *end > cue.start)
        })
        .count()
}

/// The import dialog's Track: a new one, or one of the timeline's subtitle tracks (by its number, as Encore lists them)
/// that takes text (`takes_text`, M6.1522: not one of a disc's subtitle pictures).
fn import_track_row(ui: &mut egui::Ui, place: &mut ImportPlace, takes_text: &[bool]) {
    ui.label(tl!("Track:"));
    let options = std::iter::once((None, tl!("New").to_owned())).chain(
        (0..takes_text.len())
            .filter(|track| takes_text.get(*track) == Some(&true))
            .map(|track| (Some(track), track.saturating_add(1).to_string())),
    );
    if let Some(track) = crate::select::Choice::new(tl!("Track:"), place.track)
        .options(options)
        .width(IMPORT_CHOICE_WIDTH)
        .show(ui)
        .picked
    {
        place.track = track.filter(|track| takes_text.get(*track) == Some(&true));
    }
    ui.end_row();
}

/// The import dialog's text frame (in pixels of the title's picture), side and place from the top.
fn import_place_rows(ui: &mut egui::Ui, place: &mut ImportPlace) {
    let (width, height) = place.size;
    ui.label(tl!("Text Frame:"));
    ui.vertical(|ui| {
        let pairs = [
            [(0, tl!("Left:"), width), (2, tl!("Right:"), width)],
            [(1, tl!("Top:"), height), (3, tl!("Bottom:"), height)],
        ];
        for pair in pairs {
            ui.horizontal(|ui| {
                for (edge, label, side) in pair {
                    let Some(units) = place.frame.get_mut(edge) else {
                        continue;
                    };
                    ui.label(label);
                    let mut pixels = to_pixels(*units, side);
                    let changed = ui
                        .add(
                            crate::widgets::Number::new(&mut pixels)
                                .label(label)
                                .range(0..=side),
                        )
                        .changed();
                    if changed {
                        *units = to_units(pixels, side);
                    }
                }
            });
        }
    });
    ui.end_row();

    ui.label(tl!("Justify:"));
    if let Some(side) = crate::select::Choice::new(tl!("Justify:"), place.justify)
        .options(SubtitleJustify::ALL.map(|side| (side, crate::properties::justify_label(side))))
        .width(IMPORT_CHOICE_WIDTH)
        .show(ui)
        .picked
    {
        place.justify = side;
    }
    ui.end_row();

    ui.label(tl!("Vertical Alignment:"));
    let _ = ui.add(
        crate::widgets::Number::new(&mut place.from_top)
            .label(tl!("Vertical Alignment:"))
            .range(0..=100)
            .suffix(" %"),
    );
    ui.end_row();
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::TrackKind;
    use crate::app::Selection;
    use crate::i18n::{tl, tlf};
    use disccraft_project::{AssetId, TimelineId};
    use serde_json::json;

    /// M6.1522: Timeline ▸ Import Subtitles ▸ Text Script… does not offer a track of a disc's subtitle pictures (a `.sup`,
    /// a VobSub), which takes no text: it opens on the last track that does (a new one when none does), and a file of such
    /// pictures goes on a new track. Before, it opened on the last track, and OK on a `.sup` track stopped at "expected a
    /// start and an end timecode".
    #[test]
    fn subtitles_of_text_are_not_imported_into_a_tracks_pictures() {
        let dir = disccraft_test_support::TempDir::new("import-past-pictures").unwrap();
        let srt = dir.join("en.srt");
        std::fs::write(&srt, "1\n00:00:01,000 --> 00:00:02,000\nOne\n").unwrap();
        // (Its name says that it is pictures: what is in it is not read here.)
        let sup = dir.join("film.sup");
        std::fs::write(&sup, b"PG").unwrap();
        let mut window = crate::ui_test::Window::new();
        let project = &mut window.app.session.project;
        let text = project.add_asset(&srt).unwrap();
        let pictures = project.add_asset(&sup).unwrap();
        let timeline = project.add_empty_timeline(None).unwrap();
        let track = |asset| disccraft_project::SubtitleTrack {
            stream: 0,
            asset,
            language: "en".to_owned(),
            group: 0,
            spans: Vec::new(),
        };
        let opened_on = |window: &mut crate::ui_test::Window, asset, tracks: &[AssetId]| {
            window
                .app
                .session
                .project
                .timeline_mut(timeline)
                .unwrap()
                .subtitles = tracks.iter().map(|asset| track(*asset)).collect();
            window
                .app
                .open_subtitle_import(timeline, (asset, Default::default()), "en".to_owned());
            let _ = window.settle();
            let place = window
                .app
                .track_dialog
                .take()
                .and_then(|dialog| dialog.import)
                .unwrap();
            place.track
        };
        assert_eq!(opened_on(&mut window, text, &[text, text]), Some(1));
        assert_eq!(opened_on(&mut window, text, &[text, pictures]), Some(0));
        assert_eq!(opened_on(&mut window, text, &[pictures]), None);
        assert_eq!(opened_on(&mut window, pictures, &[text]), None);
    }

    /// M6.623: Project panel rows dropped on the Timeline Viewer (Encore): a sound becomes an audio track, subtitles
    /// a subtitle track, a picture (M6.1336) a still clip once its length is asked; the Add Track dialog's OK adds the
    /// track it shows.
    #[test]
    fn items_dropped_on_a_timeline_become_tracks() {
        let dir =
            std::env::temp_dir().join(format!("disccraft-timeline-drop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let files = crate::sweep_tests::write_files(&dir, false);
        let mut window = crate::ui_test::Window::new();
        let mut import = |path: &std::path::Path| {
            AssetId(
                window.run("asset.import", json!({ "path": path }))["asset"]
                    .as_u64()
                    .unwrap(),
            )
        };
        let sound = import(&files[1]);
        let _ = import(&files[2]);
        let _ = import(&files[3]);
        let made = window.run("timeline.create", json!({ "name": "Feature Film" }));
        let timeline = TimelineId(made["timeline"].as_u64().unwrap());
        window.app.select(Selection::Timeline(timeline));
        window
            .app
            .show_panel(crate::workspace::Panel::TimelineViewer);
        window.app.show_panel(crate::workspace::Panel::Project);
        let _ = window.settle_media();
        let tracks = |window: &crate::ui_test::Window| {
            let found = window.app.session.project.timeline(timeline).unwrap();
            (found.audio.len(), found.subtitles.len())
        };
        let (audio, subtitles) = tracks(&window);
        // A point in the viewer (its ruler's first time; the ruler's other times change with the window's width once
        // the media are read, and once a track makes the timeline longer).
        let onto = window.text_at("00;00;00;00");
        let drop_on_viewer = |window: &mut crate::ui_test::Window, row: &str| {
            let from = window.text_at(row);
            let _ = window.drag(from, onto);
            let _ = window.settle_media();
        };

        drop_on_viewer(&mut window, "sound.wav");
        assert_eq!(tracks(&window).0, audio + 1, "{}", window.app.status);
        drop_on_viewer(&mut window, "subtitles.srt");
        assert_eq!(tracks(&window).1, subtitles + 1, "{}", window.app.status);
        // M6.1336: a picture goes on as a still clip, its length asked first (Encore's Edit Still Duration).
        let from = window.text_at("picture.png");
        let _ = window.drag(from, onto);
        assert!(window.app.still_prompt.is_some(), "{}", window.app.status);
        let _ = window.settle();
        let _ = window.click(tl!("OK"));
        assert!(window.app.still_prompt.is_none());
        let found = window.app.session.project.timeline(timeline).unwrap();
        assert_eq!(found.videos().len(), 1);
        assert!(found.video_trim(0).end.is_some());

        window
            .app
            .open_track_dialog_with(timeline, TrackKind::Audio, sound, "en".to_owned());
        let _ = window.settle();
        let _ = window.click(tl!("OK"));
        assert!(window.app.track_dialog.is_none());
        assert_eq!(tracks(&window).0, audio + 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// M6.1533: a file that Timeline ▸ Import Subtitles cannot read is named with why, without its path and "invalid
    /// menu" twice; one with no subtitles is said to have none (the status bar said nothing, and no dialog opened). No
    /// dialog opens either way.
    #[test]
    fn a_subtitle_file_not_read_is_told() {
        let dir = disccraft_test_support::TempDir::new("import-subtitle-unread").unwrap();
        let broken = dir.join("broken.srt");
        std::fs::write(&broken, "no timing\nhere\n").unwrap();
        let empty = dir.join("empty.srt");
        std::fs::write(&empty, "").unwrap();
        let mut window = crate::ui_test::Window::new();
        window.app.language = crate::i18n::Language::En;
        let _ = window.settle();
        let timeline = window.app.session.project.add_empty_timeline(None).unwrap();
        window.app.import_subtitles_from(timeline, &broken);
        let _ = window.settle();
        assert!(window.app.track_dialog.is_none());
        assert_eq!(
            window.app.status,
            "“broken.srt” cannot be read as subtitles: block 1: missing timing line"
        );
        window.app.import_subtitles_from(timeline, &empty);
        let _ = window.settle();
        assert!(window.app.track_dialog.is_none());
        assert_eq!(window.app.status, "“empty.srt” has no subtitles.");
        window.app.language = crate::i18n::Language::Ja;
        let _ = window.settle();
        window.app.import_subtitles_from(timeline, &broken);
        let status = window.app.status.clone();
        assert!(
            status.contains("broken.srt") && !status.contains("invalid menu") && !status.is_ascii(),
            "{status}"
        );
        assert!(
            window
                .app
                .session
                .project
                .timeline(timeline)
                .unwrap()
                .subtitles
                .is_empty()
        );
    }

    /// M6.1542: a file that Timeline ▸ Import Subtitles cannot read, one with no subtitles and one that is no subtitle
    /// file leave no asset in the project and no step to undo (each stayed as an asset, with Undo Import Asset); the
    /// asset the project had of the same file is left as it is. A file that is read comes in as before.
    #[test]
    fn a_subtitle_file_not_read_is_not_imported() {
        let dir = disccraft_test_support::TempDir::new("import-subtitle-no-asset").unwrap();
        let broken = dir.join("broken.srt");
        std::fs::write(&broken, "no timing\nhere\n").unwrap();
        let empty = dir.join("empty.srt");
        std::fs::write(&empty, "").unwrap();
        let pictures = dir.join("bad.sup");
        std::fs::write(&pictures, b"not a PGS stream").unwrap();
        let video = dir.join("clip.mp4");
        std::fs::write(&video, b"not a movie").unwrap();
        let good = dir.join("good.srt");
        std::fs::write(&good, "1\n00:00:01,000 --> 00:00:02,000\nOne\n").unwrap();
        let mut window = crate::ui_test::Window::new();
        window.app.language = crate::i18n::Language::En;
        let _ = window.settle();
        let timeline = window.app.session.project.add_empty_timeline(None).unwrap();
        // The project's own asset of the broken file, imported before.
        let before = window
            .app
            .run_command("asset.import", crate::gui_params::import_asset(&broken))
            .and_then(|value| value.get("asset").and_then(serde_json::Value::as_u64))
            .unwrap();
        let assets = |window: &crate::ui_test::Window| -> Vec<(u64, String)> {
            let assets = &window.app.session.project.assets;
            assets
                .values()
                .map(|asset| (asset.id.0, asset.path.clone()))
                .collect()
        };
        let had = assets(&window);
        let depth = window.app.session.undo_depth();
        for (file, said) in [
            (
                &broken,
                "“broken.srt” cannot be read as subtitles: block 1: missing timing line",
            ),
            (&empty, "“empty.srt” has no subtitles."),
            (
                &pictures,
                "“bad.sup” cannot be read as subtitles: its subtitle pictures cannot be read",
            ),
            (&video, "“clip.mp4” is not a subtitle file."),
        ] {
            window.app.import_subtitles_from(timeline, file);
            let _ = window.settle();
            assert_eq!(window.app.status, said);
            assert!(window.app.track_dialog.is_none());
            assert_eq!(assets(&window), had, "{said}");
            assert_eq!(window.app.session.undo_depth(), depth, "{said}");
        }
        assert!(
            window
                .app
                .session
                .project
                .assets
                .contains_key(&AssetId(before))
        );
        window.app.import_subtitles_from(timeline, &good);
        let _ = window.settle();
        assert_eq!(window.app.status, "Read 1 subtitles");
        assert!(window.app.track_dialog.is_some());
        assert_eq!(assets(&window).len(), had.len() + 1);
        assert_eq!(window.app.session.undo_depth(), depth + 1);
    }

    /// M6.1584, Encore CS6 2026-12-27 (docs/encore-behavior.md 9.139): a text script whose lines Encore asks Skip, Skip
    /// All or Cancel of (a line before the first subtitle that is none, a subtitle with no text) opens the import dialog,
    /// which tells of them, and OK imports the rest, as Encore does after Skip. A script of such lines only has no
    /// subtitles. Before, the first line refused the file ("cannot be read as subtitles: line 1: expected a start and an
    /// end timecode").
    #[test]
    fn a_text_scripts_lines_left_out_are_told_in_the_import_dialog() {
        let dir = disccraft_test_support::TempDir::new("import-subtitle-left-out").unwrap();
        let mixed = dir.join("mixed.txt");
        std::fs::write(
            &mixed,
            "garbage first\n00:00:01:00 00:00:02:00 Hello\ncontinued text\n00:00:03:00 00:00:04:00\n\
             00:00:05:00 00:00:06:00 World\n",
        )
        .unwrap();
        let bad = dir.join("bad.txt");
        std::fs::write(&bad, "this is not a subtitle script\nhello world\n").unwrap();
        let mut window = crate::ui_test::Window::new();
        window.app.language = crate::i18n::Language::En;
        let _ = window.settle();
        let timeline = window.app.session.project.add_empty_timeline(None).unwrap();
        window.app.import_subtitles_from(timeline, &bad);
        let _ = window.settle();
        assert_eq!(window.app.status, "“bad.txt” has no subtitles.");
        assert!(window.app.track_dialog.is_none());

        window.app.import_subtitles_from(timeline, &mixed);
        let _ = window.settle();
        assert_eq!(window.app.status, "Read 2 subtitles");
        for told in [
            "1 lines are not subtitles, such as line 1: “garbage first”",
            "1 subtitles have no text, such as line 4: “00:00:03:00 00:00:04:00”",
            "OK leaves them out.",
        ] {
            assert!(window.shows(told), "{told}");
        }
        let _ = window.click(tl!("OK"));
        assert!(window.app.track_dialog.is_none(), "{}", window.app.status);
        let texts: Vec<String> = window
            .app
            .track_cues(timeline, 0)
            .iter()
            .map(|cue| cue.text.clone())
            .collect();
        assert_eq!(texts, ["Hello\ncontinued text", "World"]);
    }

    /// M6.1594: the dialog tells of a long line left out by its start, as long as a line of the dialog: the line was told
    /// whole, and a line of a file that is no script can be as long as the file (4 MB).
    #[test]
    fn a_long_line_left_out_is_told_by_its_start() {
        let dir = disccraft_test_support::TempDir::new("import-subtitle-long-line").unwrap();
        let script = dir.join("long.txt");
        let long = "g".repeat(20_000);
        std::fs::write(
            &script,
            format!("{long}\n00:00:01:00 00:00:02:00 Hello\n00:00:03:00 00:00:04:00 World\n"),
        )
        .unwrap();
        let mut window = crate::ui_test::Window::new();
        window.app.language = crate::i18n::Language::En;
        let _ = window.settle();
        let timeline = window.app.session.project.add_empty_timeline(None).unwrap();
        window.app.import_subtitles_from(timeline, &script);
        let _ = window.settle();
        assert_eq!(window.app.status, "Read 2 subtitles");
        let told = format!(
            "1 lines are not subtitles, such as line 1: “{}…”",
            "g".repeat(super::QUOTED_CHARS)
        );
        assert!(window.shows(&told), "{told}");
        assert!(window.shows(tl!("OK leaves them out.")));
        let longest = window
            .shown
            .iter()
            .map(|(text, _)| text.chars().count())
            .max();
        assert!(longest < Some(200), "{longest:?}");
        assert_eq!(super::quoted("short"), "short");
        assert_eq!(
            super::quoted(&"é".repeat(super::QUOTED_CHARS)),
            "é".repeat(super::QUOTED_CHARS)
        );
    }

    /// M6.1333: subtitles read through Timeline ▸ Import Subtitles come as Encore's import dialog first places them, left
    /// aligned in the title-safe frame, kept so in the project; a tag's place of its own (the top) stays.
    #[test]
    fn imported_subtitles_come_left_aligned_in_the_title_safe_frame() {
        use disccraft_project::CueLook;
        let dir = disccraft_test_support::TempDir::new("import-subtitle-place").unwrap();
        let srt = dir.join("en.srt");
        std::fs::write(
            &srt,
            "1\n00:00:01,000 --> 00:00:02,000\nOne\n\n2\n00:00:03,000 --> 00:00:04,000\n{\\an8}Two\n",
        )
        .unwrap();
        let mut window = crate::ui_test::Window::new();
        let timeline = window.app.session.project.add_empty_timeline(None).unwrap();
        window.app.import_subtitles_from(timeline, &srt);
        let _ = window.settle();
        assert!(window.app.track_dialog.is_some(), "{}", window.app.status);
        let _ = window.click(tl!("OK"));
        assert!(window.app.track_dialog.is_none());
        let project = &window.app.session.project;
        let asset = project.timeline(timeline).unwrap().subtitles[0].asset;
        let looks: Vec<CueLook> = project.assets[&asset]
            .cues
            .as_ref()
            .unwrap()
            .iter()
            .map(|cue| cue.look)
            .collect();
        let top = CueLook {
            align: Some(0),
            ..CueLook::default()
        };
        assert_eq!(looks, [CueLook::added(), top]);
        // What the track shows is what the project keeps.
        let shown = window.app.track_cues(timeline, 0);
        assert_eq!(shown.first().map(|cue| cue.look), Some(CueLook::added()));
    }

    /// M6.1475: Timeline ▸ Import Subtitles ▸ Text Script…'s dialog as Encore's (docs/encore-behavior.md 9.118, 9.119):
    /// the text frame in pixels of the title's picture (72 / 648 / 48 / 432 on an NTSC DVD), the side and the place from
    /// the top place the file's subtitles; the Track is a new one on a timeline without subtitles, else the last there is,
    /// into which the file's subtitles go in place of those they overlap. The next import starts with the side and the
    /// place the last was given, and with the frame in the title-safe area again. As that takes subtitles off the track
    /// by default, the dialog says how many before OK (nothing when none), the status bar says so after, and one Undo
    /// puts them back.
    #[test]
    fn the_import_dialog_places_and_remembers_as_encores() {
        use disccraft_project::{CueLook, SubtitleJustify};
        let dir = disccraft_test_support::TempDir::new("import-subtitle-dialog").unwrap();
        let first = dir.join("first.srt");
        std::fs::write(
            &first,
            "1\n00:00:01,000 --> 00:00:03,000\nOne\n\n2\n00:00:05,000 --> 00:00:06,000\nTwo\n",
        )
        .unwrap();
        let second = dir.join("second.srt");
        std::fs::write(&second, "1\n00:00:02,000 --> 00:00:04,000\nThree\n").unwrap();
        let mut window = crate::ui_test::Window::new();
        let timeline = window.app.session.project.add_empty_timeline(None).unwrap();
        let tracks = |window: &crate::ui_test::Window| {
            window
                .app
                .session
                .project
                .timeline(timeline)
                .unwrap()
                .subtitles
                .len()
        };

        window.app.import_subtitles_from(timeline, &first);
        let _ = window.settle();
        for shown in ["72", "648", "48", "432", tl!("New"), tl!("Left")] {
            assert!(window.shows(shown), "{shown}");
        }
        // (Typed and left with Tab: Enter is the dialog's OK.)
        let type_over = |window: &mut crate::ui_test::Window, field: &str, typed: &str| {
            let _ = window.click(field);
            let _ = window.press(egui::Key::A, egui::Modifiers::COMMAND);
            let _ = window.pass(vec![egui::Event::Text(typed.to_owned())]);
            let _ = window.press(egui::Key::Tab, egui::Modifiers::NONE);
        };
        type_over(&mut window, "72", "144");
        let _ = window.click(tl!("Left"));
        let _ = window.click(tl!("Center"));
        type_over(&mut window, "100", "40");
        assert!(window.shows("144"), "{}", window.app.status);
        let _ = window.click(tl!("OK"));
        assert!(window.app.track_dialog.is_none(), "{}", window.app.status);
        assert_eq!(tracks(&window), 1);
        let placed = CueLook {
            justify: Some(SubtitleJustify::Center),
            frame: Some([2000, 1000, 9000, 9000]),
            align: Some(40),
            ..CueLook::default()
        };
        let looks: Vec<CueLook> = window
            .app
            .track_cues(timeline, 0)
            .iter()
            .map(|cue| cue.look)
            .collect();
        assert_eq!(looks, [placed, placed]);

        // The next import: into the last track, with the side and the place remembered and the frame Encore's again.
        window.app.import_subtitles_from(timeline, &second);
        let _ = window.settle();
        let place = window
            .app
            .track_dialog
            .as_ref()
            .and_then(|dialog| dialog.import.clone())
            .unwrap();
        assert_eq!(place.track, Some(0));
        assert_eq!(place.frame, CueLook::TITLE_SAFE);
        assert_eq!(
            (place.justify, place.from_top),
            (SubtitleJustify::Center, 40)
        );
        assert!(window.shows("72") && window.shows(tl!("Center")));
        // One (1 to 3 s) lies under Three (2 to 4 s); Two (5 to 6 s) does not.
        let replacing = tlf!("{n} subtitles of this track will be replaced", n = 1);
        assert!(window.shows(&replacing));
        let _ = window.click(tl!("OK"));
        assert!(window.app.track_dialog.is_none(), "{}", window.app.status);
        assert_eq!(tracks(&window), 1);
        assert_eq!(
            window.app.status,
            tlf!(
                "Added {n} subtitles to the track and took off the {removed} they overlapped",
                n = 1,
                removed = 1
            )
        );
        let texts = |window: &mut crate::ui_test::Window| -> Vec<String> {
            window
                .app
                .track_cues(timeline, 0)
                .iter()
                .map(|cue| cue.text.clone())
                .collect()
        };
        assert_eq!(texts(&mut window), ["Three", "Two"]);
        let _ = window.run("edit.undo", json!({}));
        assert_eq!(texts(&mut window), ["One", "Two"]);

        // Nothing is said when nothing is taken off: a subtitle after the last of the track.
        let third = dir.join("third.srt");
        std::fs::write(&third, "1\n00:00:07,000 --> 00:00:08,000\nFour\n").unwrap();
        window.app.import_subtitles_from(timeline, &third);
        let _ = window.settle();
        let none = tlf!("{n} subtitles of this track will be replaced", n = 0);
        assert!(!window.shows(&replacing) && !window.shows(&none));
        let _ = window.click(tl!("OK"));
        assert_eq!(
            window.app.status,
            tlf!("Added {n} subtitles to the track", n = 1)
        );
        assert_eq!(texts(&mut window), ["One", "Two", "Four"]);
    }

    /// M6.1475: a track's subtitles that a file imported into it takes off are those it overlaps; ends that touch do not.
    #[test]
    fn the_subtitles_an_import_replaces_are_those_it_overlaps() {
        let cue = |start: f64, end: f64| crate::subtitles::SubtitleCue {
            number: 0,
            start,
            end,
            text: String::new(),
            look: disccraft_project::CueLook::default(),
            image: None,
        };
        let shown = [cue(0.0, 1.0), cue(1.0, 2.0), cue(2.5, 3.0), cue(4.0, 9.0)];
        assert_eq!(super::replaced(&shown, &[cue(2.0, 2.5)]), 0);
        assert_eq!(super::replaced(&shown, &[cue(5.0, 6.0)]), 1);
        assert_eq!(super::replaced(&shown, &[cue(9.0, 10.0), cue(0.5, 1.5)]), 2);
        assert_eq!(super::replaced(&shown, &[cue(0.0, 10.0)]), 4);
        assert_eq!(super::replaced(&shown, &[]), 0);
    }

    /// M6.1307: a video with sound dragged from the Project panel onto a timeline that has clips goes on its video track as
    /// Encore puts it, after the last clip, its sound beside it on the track of the clips' sounds (not an audio track of
    /// its own: so since M6.579; the notes still said otherwise).
    #[test]
    fn a_video_with_sound_dropped_on_a_timeline_is_its_next_clip() {
        let Some(ffmpeg) = disccraft_test_support::ffmpeg() else {
            eprintln!("ffmpeg not found; skipping");
            return;
        };
        let dir = disccraft_test_support::TempDir::new("drop-video-with-sound").unwrap();
        let make = |name: &str| {
            let video = dir.join(name);
            let made = std::process::Command::new(&ffmpeg)
                .args(["-v", "error", "-nostdin", "-y", "-f", "lavfi", "-i"])
                .args(["testsrc2=size=320x240:rate=30000/1001:duration=1", "-f"])
                .args(["lavfi", "-i", "sine=sample_rate=48000:duration=1"])
                .args(["-c:v", "mpeg2video", "-c:a", "ac3"])
                .arg(&video)
                .status();
            assert!(made.unwrap().success());
            video
        };
        let (first, second) = (make("first.mpg"), make("second.mpg"));
        let mut window = crate::ui_test::Window::new();
        let first = window.run("asset.import", json!({ "path": first }))["asset"].clone();
        let second = AssetId(
            window.run("asset.import", json!({ "path": second }))["asset"]
                .as_u64()
                .unwrap(),
        );
        let made = window.run(
            "timeline.create",
            json!({ "name": "Feature Film", "asset": first }),
        );
        let timeline = TimelineId(made["timeline"].as_u64().unwrap());
        let audio = window
            .app
            .session
            .project
            .timeline(timeline)
            .unwrap()
            .audio
            .len();
        window.app.select(Selection::Timeline(timeline));
        window
            .app
            .show_panel(crate::workspace::Panel::TimelineViewer);
        window.app.show_panel(crate::workspace::Panel::Project);
        let _ = window.settle_media();
        // (The viewer's row of the clips' sound: a video is a clip wherever on the viewer it is dropped.)
        let onto = window.text_at(&tlf!("Audio {n}:", n = 1));
        let from = window.text_at("second.mpg");
        let _ = window.drag(from, onto);
        let _ = window.settle_media();
        let found = window.app.session.project.timeline(timeline).unwrap();
        assert_eq!(found.more_video, [second], "{}", window.app.status);
        assert_eq!(window.app.status, tl!("Added a video clip"));
        assert_eq!(found.audio.len(), audio, "no audio track of its own");
        let sound = found.audio.first().unwrap();
        assert!(
            sound.more.iter().any(|clip| clip.asset == second),
            "its sound beside it: {sound:?}"
        );
    }

    /// M6.1040: the sound of a video that its timeline did not get is named, however the video came there. (Its drop on an
    /// empty timeline and File ▸ Import ▸ Timeline… said over it that all went well.)
    #[test]
    fn sound_left_out_of_a_dropped_video_is_said() {
        let Some(ffmpeg) = disccraft_test_support::ffmpeg() else {
            eprintln!("ffmpeg not found; skipping");
            return;
        };
        let dir = disccraft_test_support::TempDir::new("drop-true-hd").unwrap();
        let video = dir.join("a.mkv");
        let made = std::process::Command::new(ffmpeg)
            .args(["-v", "error", "-nostdin", "-y", "-f", "lavfi", "-i"])
            .args(["testsrc2=size=320x240:rate=30000/1001:duration=1", "-f"])
            .args(["lavfi", "-i", "sine=sample_rate=48000:duration=1"])
            .args(["-c:v", "mpeg2video", "-c:a", "truehd", "-strict", "-2"])
            .arg(&video)
            .status();
        assert!(made.unwrap().success());
        let mut window = crate::ui_test::Window::new();
        let asset = window.run("asset.import", json!({ "path": video }))["asset"].clone();
        let made = window.run("timeline.create", json!({ "name": "Feature Film" }));
        let timeline = TimelineId(made["timeline"].as_u64().unwrap());
        let is_said = |status: &str| status.contains("Dolby TrueHD");
        window
            .app
            .drop_on_timeline(timeline, asset.as_u64().unwrap());
        assert!(is_said(&window.app.status), "{}", window.app.status);
        window.app.status.clear();
        window.app.import_timeline_paths(&[video]);
        assert!(is_said(&window.app.status), "{}", window.app.status);
    }
}
