//! プロパティパネル（Encore と同じ形のプロパティシート。[docs/ui-parity.md](../../../docs/ui-parity.md) §3.3）。
//!
//! 上に選択中のものの種類（ディスク / アセット / タイムライン / メニュー …）を見出しとして出し、その下に
//! 右寄せのラベルと値を 1 行ずつ並べる。リンク欄はピックウィップを左、選択欄を右に置く。グループの間は区切り線。
//! 何も選んでいないときはディスクのプロパティを出す。

use crate::app::{DiscCraftApp, Selection};
use crate::flowchart::{NodeId, Port};
use crate::i18n::{tl, tlf};
use crate::menu_editor::link_label;
use crate::timeline_view::{chapter_label, set_selected_chapter, ticks_to_seconds};
use crate::widgets::CraftMenuRows as _;
use crate::widgets::CraftTips as _;
use crate::widgets::CraftWidgets as _;

use disccraft_project::{
    AssetId, Capacity, DiscKind, Link, MenuColorSetKind, MenuId, TimelineId, VideoStandard,
    format_time,
};
use egui::{Align, Layout, Ui};
use serde_json::json;

/// The size of the mark drawn on a colour's swatch.
const SWATCH_MARK_TEXT: f32 = 14.0;

/// ラベルの列の幅。
const LABEL_WIDTH: f32 = 130.0;
/// The most of a narrow sheet's width the column of labels takes when its labels are short.
const LABEL_SHARE: f32 = 0.4;
/// 選択欄の幅。
const FIELD_WIDTH: f32 = 130.0;
/// リンクの欄の後ろの ▶ の幅（間を含む）。
const LINK_BUTTON: f32 = 40.0;

/// What the frame of a playlist's list takes beside the list.
const LIST_FRAME: f32 = 8.0;
/// The narrowest a playlist's list gets beside its buttons.
const MIN_LIST: f32 = 110.0;
/// What a color of a color set takes in its row: the well, the opacity and the gaps.
const COLOR_AND_OPACITY: f32 = 95.0;
/// The gap between the wells and the opacities of a color set: two colors fit beside each other in a panel as wide as
/// DiscCraft opens it.
const COLOR_GAP: f32 = 2.0;
/// What a field keeps clear at the sheet's right edge.
const FIELD_MARGIN: f32 = 8.0;
/// The narrowest a field gets in a narrow panel.
const MIN_FIELD: f32 = 64.0;

/// 行の残りをパネルの右端まで埋める欄の幅（Encore の選択欄とリンクの欄は右端まで伸びる。M6.464）。`after` は
/// その後ろに置くもの（リンクの欄の ▶）の幅。狭いパネルでも [`MIN_FIELD`] より狭くしない。
pub(crate) fn field_width(ui: &Ui, after: f32) -> f32 {
    let row = ui.available_width();
    let room = sheet_range(ui).map_or(row, |sheet| row.min(sheet.max - ui.cursor().min.x));
    (room - after - FIELD_MARGIN).max(MIN_FIELD)
}

/// Where a sheet that begins here has its left and right edge. (egui's `available_width` grows with a row that ran out
/// of the panel, and every field after it ran out too: M6.1004.)
pub(crate) fn begin_sheet(ui: &Ui) {
    let sheet = (
        ui.ctx().cumulative_pass_nr(),
        ui.clip_rect(),
        ui.max_rect().x_range(),
    );
    ui.data_mut(|data| data.insert_temp(sheet_key(), sheet));
}

/// How wide a field is beside these buttons: what they leave of the row, and with too little left for the field the whole
/// row (they go under it then, in a [`wrapped_rest`]).
pub(crate) fn field_beside(ui: &Ui, buttons: &[&str]) -> f32 {
    let taken: f32 = buttons
        .iter()
        .map(|text| crate::theme::button_room(ui, text))
        .sum();
    if ui.available_width() - taken < MIN_FIELD {
        ui.available_width()
    } else {
        ui.available_width() - taken
    }
}

/// The rest of a row: controls that go on in another line when the panel is too narrow for them.
pub(crate) fn wrapped_rest(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let size = egui::vec2(field_width(ui, -FIELD_MARGIN), ui.spacing().interact_size.y);
    let layout = Layout::left_to_right(Align::Center).with_main_wrap(true);
    let _ = ui.allocate_ui_with_layout(size, layout, add);
}

/// Begins another line of a [`wrapped_rest`] when a color with its opacity has no room in this one.
fn room_for_color(ui: &mut Ui) {
    if ui.available_size_before_wrap().x < COLOR_AND_OPACITY {
        ui.end_row();
    }
}

fn sheet_key() -> egui::Id {
    egui::Id::unique("property_sheet_range")
}

/// The edges of the sheet `ui` is in ([`begin_sheet`]); `None` outside of one (a dialog's rows).
fn sheet_range(ui: &Ui) -> Option<egui::Rangef> {
    ui.data(|data| data.get_temp::<(u64, egui::Rect, egui::Rangef)>(sheet_key()))
        .filter(|(pass, clip, _)| *pass == ui.ctx().cumulative_pass_nr() && *clip == ui.clip_rect())
        .map(|(_, _, range)| range)
}

/// What a button of a playlist's sheet asks for.
enum PlaylistAct {
    Add(disccraft_project::PlaylistItem),
    Move(usize, usize),
    Remove,
}

impl DiscCraftApp {
    /// プロパティのシート。
    pub(crate) fn property_sheet(&mut self, ui: &mut Ui) {
        begin_sheet(ui);
        // M6.1269: rows of different kinds chosen together in the Project panel (Encore's sheet for them).
        let chosen = self.project_chosen();
        let mixed = chosen
            .windows(2)
            .any(|pair| matches!(pair, [one, other] if std::mem::discriminant(one) != std::mem::discriminant(other)));
        if mixed {
            sheet_title(ui, tl!("Mixed Selection"));
            ui.label(tl!("Objects of different types are selected"));
            return;
        }
        // M6.1270: rows of one kind: the kind's sheet, for all of them (Encore's combined sheet).
        if let Some(combined) = self.combined_rows() {
            self.with_combined(Some(combined), |app| app.combined_sheet(ui));
            return;
        }
        // M6.1357: clips of a timeline chosen, one or several together: Encore's sheet of their kind for all of them (Video
        // Clip, Still Clip, Audio Clip, Subtitle Clip), or its Mixed Selection for clips of different kinds
        // ([`crate::clip_sheets`]). M6.1352 showed the timeline's sheet for video and audio clips.
        if let Selection::Timeline(id) = self.selection
            && self.focused_chapter(id).is_none()
            && self.chosen_clips_sheet(ui, id)
        {
            return;
        }
        // M6.1358: chapter points chosen together, and no clip: Encore's Chapter sheet for all of them.
        if let Selection::Timeline(id) = self.selection
            && self.chosen_clips(id).is_empty()
            && self.chosen_chapters(id).len() > 1
        {
            let chapters = self.chosen_chapters(id);
            self.chapters_sheet(ui, id, &chapters);
            return;
        }
        // M6.1496 (docs/encore-behavior.md 9.124, 9.126): on a menu, buttons chosen with things in no button (texts,
        // images, layers of its PSD in no set): Encore's Mixed Selection.
        if let Selection::Menu(id) = self.selection
            && self.menu_choice_mixed(id)
        {
            sheet_title(ui, tl!("Mixed Selection"));
            ui.label(tl!("Objects of different types are selected"));
            return;
        }
        match self.selection {
            // 何も選んでいなければディスクの設定。ディスクのパネルが別のグループで見えているときは、同じ欄を
            // 2 つ出さない（欄の id が重なる）。
            Selection::None if self.panel_front(crate::workspace::Panel::Disc) => {
                ui.label(tl!("Nothing selected"));
            }
            Selection::None => self.disc_sheet(ui),
            Selection::Asset(id) => self.asset_sheet(ui, id),
            Selection::Timeline(id) => match (self.focused_chapter(id), self.focused_cue(id)) {
                (Some(index), _) => self.chapter_sheet(ui, id, index),
                (None, Some((track, cue))) => self.subtitle_clips_sheet(ui, id, &[(track, cue)]),
                (None, None) => self.timeline_sheet(ui, id),
            },
            Selection::Menu(id) => match (self.selected_menu_text(id), self.focused_button(id)) {
                (Some(index), _) => self.text_sheet(ui, id, index),
                (None, Some(index)) => self.button_sheet(ui, id, index),
                (None, None) => match self.selected_menu_graphic(id) {
                    Some(index) => self.graphic_sheet(ui, id, index),
                    None => self.menu_sheet(ui, id),
                },
            },
            Selection::Slideshow(id) => match self.focused_slide(id) {
                // M6.1276: slides chosen together: one sheet for all of them, as Encore's.
                Some(index) => {
                    let combined = self.combined_slides(id, index);
                    self.with_combined(combined, |app| app.slide_sheet(ui, id, index));
                }
                None => self.slideshow_sheet(ui, id),
            },
            Selection::Playlist(id) => self.playlist_sheet(ui, id),
            Selection::ChapterPlaylist(id) => self.chapter_playlist_sheet(ui, id),
            // M6.1197: a folder chosen in the Project panel: its name.
            Selection::Folder(_) => {
                sheet_title(ui, tl!("Folder"));
                self.name_row(ui);
            }
        }
    }

    /// M6.1270: the sheet of several rows of one kind chosen together: the kind's own sheet for the item shown (never
    /// a chapter's, a cue's, a button's or a slide's), whose fields stand for all of them ([`crate::combined`]).
    fn combined_sheet(&mut self, ui: &mut Ui) {
        match self.selection {
            Selection::Asset(id) => self.asset_sheet(ui, id),
            Selection::Timeline(id) => self.timeline_sheet(ui, id),
            Selection::Menu(id) => self.menu_sheet(ui, id),
            Selection::Slideshow(id) => self.slideshow_sheet(ui, id),
            Selection::Playlist(id) => self.playlist_sheet(ui, id),
            Selection::ChapterPlaylist(id) => self.chapter_playlist_sheet(ui, id),
            Selection::Folder(_) | Selection::None => {}
        }
    }

    /// ディスク（何も選んでいないとき、とディスクのタブ）。
    pub(crate) fn disc_sheet(&mut self, ui: &mut Ui) {
        sheet_title(ui, tl!("Disc"));

        // Encore と同じく、いちばん上に名前と説明。名前は ISO のボリュームラベルにもなる。
        let name = self.session.project.settings.name.clone();
        let mut changed_name = None;
        ui.horizontal(|ui| {
            prop_label(ui, tl!("Name:"));
            let (response, text) = committed_text(ui, "disc_name", &name, false);
            let _ = response.tip(tl!(
                "Also the volume label of the ISO image (letters and digits only)"
            ));
            changed_name = text;
        });
        if let Some(name) = changed_name {
            let _ = self.run_command("disc.setName", serde_json::json!({ "name": name }));
        }
        let description = self.session.project.settings.description.clone();
        let mut changed_description = None;
        ui.horizontal_top(|ui| {
            prop_label(ui, tl!("Description:"));
            changed_description = committed_text(ui, "disc_description", &description, true).1;
        });
        if let Some(description) = changed_description {
            let _ = self.run_command(
                "disc.setDescription",
                serde_json::json!({ "description": description }),
            );
        }
        ui.divider();

        let first_play = self.session.project.settings.first_play.clone();
        let targets = self.kept_link_targets(true);
        if let Some(link) = self.link_row(
            ui,
            tl!("First Play:"),
            Port::FirstPlay,
            &first_play,
            &targets,
        ) {
            self.set_first_play(&link);
        }
        // 上書き（Encore のディスクの「上書き」）: ファーストプレイの先のタイトルが終わったあとの行き先。M6.1615
        // (docs/encore-behavior.md 9.116, 9.143): as Encore's, also beside a menu that ends with a title (in place of its
        // end action).
        let project = &self.session.project;
        let can_override =
            first_play.plays_title() || project.first_play_menu_that_ends().is_some();
        let held_menu = match &first_play {
            Link::Menu { id, .. } => project
                .menu(*id)
                .is_some_and(|menu| menu.end_action.plays_title()),
            _ => false,
        };
        let tip = if held_menu {
            tl!(
                "Let the menu end first: turn Still off in Duration:, or set a Loop # other than Infinite"
            )
        } else {
            tl!(
                "Set the first play to a timeline, slideshow or playlist, or to a menu that ends with one, first"
            )
        };
        let current = self
            .session
            .project
            .settings
            .first_play_override
            .clone()
            .unwrap_or(Link::NotSet);
        let mut chosen = None;
        let _ = ui
            .add_enabled_ui(can_override, |ui| {
                chosen =
                    self.link_row(ui, tl!("Override:"), Port::DiscOverride, &current, &targets);
            })
            .response
            .disabled_tip(tip);
        if let Some(link) = chosen {
            let _ =
                self.run_link_command_pub("nav.setFirstPlayOverride", serde_json::json!({}), &link);
        }
        ui.divider();

        let title = self.session.project.settings.title_remote.clone();
        // M6.1265: as Encore's, a menu, a timeline from its start, a slideshow, a playlist, a chapter playlist or Stop.
        let title_targets: Vec<(String, Link)> = self
            .kept_link_targets(false)
            .iter()
            .filter(|(_, link)| link.suits_title_button())
            .cloned()
            .collect();
        if let Some(link) = self.link_row(
            ui,
            tl!("Title Button:"),
            Port::TitleButton,
            &title,
            &title_targets,
        ) {
            self.set_title_remote(&link);
        }
        // M6.1310: Encore's Main Timeline (a DVD numbers its title 1): a timeline or a whole chapter playlist, the
        // first timeline until another is set; it cannot be cleared.
        let main = self.session.project.main_title();
        let main_targets: Vec<(String, Link)> = self
            .kept_link_targets(false)
            .iter()
            .filter(|(_, link)| link.suits_main_timeline())
            .cloned()
            .collect();
        if let Some(link) = self.link_row(
            ui,
            tl!("Main Timeline:"),
            Port::MainTimeline,
            &main,
            &main_targets,
        ) {
            let _ = self.run_link_command_pub("nav.setMainTimeline", serde_json::json!({}), &link);
        }
        ui.divider();
        self.disc_stream_rows(ui);
        ui.divider();
        // Encore と同じく、ディスクのユーザー操作（ファーストプレイと、すべてのタイトルとメニュー）。
        let disc_ops = self.session.project.settings.prohibited_ops.clone();
        self.user_ops_row(ui, crate::user_ops::UserOpsTarget::Disc, &disc_ops);
        ui.divider();

        self.disc_format_rows(ui);
    }

    /// Encore の「オーディオを設定」「字幕を設定」: ディスクが始まるときに選ぶトラック。
    fn disc_stream_rows(&mut self, ui: &mut Ui) {
        let settings = self.session.project.settings.clone();
        if let Some(track) = audio_choice_row(
            ui,
            tl!("Set Audio:"),
            "disc_audio_default",
            settings.audio_default,
        ) {
            let _ = self.run_command("disc.setAudio", serde_json::json!({ "track": track }));
        }
        // 言語を持たない音声（素材の音、スライドショーの音、言語が空のトラック）の言語。初期値は表示言語。
        let display = tlf!(
            "Display language ({code})",
            code = crate::i18n::current().code()
        );
        let own = settings
            .audio_language
            .as_deref()
            .filter(|code| !crate::timeline_view::LANGUAGES.contains(code));
        let mut languages: Vec<(Option<&str>, &str)> = vec![(None, display.as_str())];
        for code in own
            .into_iter()
            .chain(crate::timeline_view::LANGUAGES.iter().copied())
        {
            languages.push((Some(code), code));
        }
        // M6.1258: changed only by a pick in its open list, as a track heading's language (M6.1255): the list keeps the
        // keyboard once used, and the arrows, Home, End and the wheel over it stepped the disc's language unseen. The
        // wheel over it scrolls the panel.
        if let Some(language) = choice_row_with(
            ui,
            tl!("Audio language:"),
            "disc_audio_language",
            settings.audio_language.as_deref(),
            &languages,
            true,
        ) {
            let _ = self.run_command(
                "disc.setAudioLanguage",
                serde_json::json!({ "language": language }),
            );
        }
        if let Some(choice) = subtitle_choice_row(
            ui,
            tl!("Set Subtitle:"),
            "disc_subtitle_default",
            settings.subtitle_default,
        ) {
            let _ = self.run_command(
                "disc.setSubtitle",
                serde_json::json!({ "track": subtitle_value(choice) }),
            );
        }
    }

    /// A project changed to SD can still clear its HD-only guards. FLAC applies to both profiles.
    fn bluray_guard_rows(&mut self, ui: &mut Ui, settings: &disccraft_project::DiscSettings) {
        let hd = settings.bd_video.hd().is_some();
        let mut source = settings.bd_source_video_only;
        let mut audio = settings.bd_reject_audio_tail;
        // M6.738: craft-ui's check box (the design system's), greyed where it cannot be turned on.
        let source_changed = ui
            .add_enabled_ui(hd || source, |ui| {
                ui.check(&mut source, tl!("Keep source video")).tip(tl!(
                    "Stop if a title clip cannot be copied at its exact source frame rate. A clip's own transcode preset still applies."
                ))
            })
            .inner
            .changed();
        if source_changed {
            let _ = self.run_command(
                "disc.setBluraySourceVideoOnly",
                serde_json::json!({ "on": source }),
            );
        }
        let audio_changed = ui
            .add_enabled_ui(hd || audio, |ui| {
                ui.check(&mut audio, tl!("Reject audio truncation")).tip(tl!(
                    "Stop if the build would drop audio units at or beyond the end of the video."
                ))
            })
            .inner
            .changed();
        if audio_changed {
            let _ = self.run_command(
                "disc.setBlurayRejectAudioTail",
                serde_json::json!({ "on": audio }),
            );
        }
        let mut flac = settings.bd_require_flac_lpcm;
        if ui.check(&mut flac, tl!("Require LPCM for FLAC")).tip(tl!(
            "Stop if a FLAC file on a timeline audio track would be converted to Dolby Digital. Use a whole compatible file or clear this option to allow conversion."
        )).changed() {
            let _ = self.run_command(
                "disc.setBlurayRequireFlacLpcm",
                serde_json::json!({ "on": flac }),
            );
        }
        if !hd && (source || audio) {
            ui.label(tl!("Turn off the active HD-only options to build in SD."));
        }
    }

    /// オーサリングモード、テレビ方式、縦横比、容量。
    fn disc_format_rows(&mut self, ui: &mut Ui) {
        let settings = self.session.project.settings.clone();

        // Encore と同じく、オーサリングモードと縦横比はラジオボタン（Blu-ray が先）。
        let kinds = [(DiscKind::BluRay, "Blu-ray"), (DiscKind::Dvd, "DVD")];
        if let Some(kind) = radio_row(
            ui,
            tl!("Authoring mode:"),
            Some(settings.kind),
            &kinds,
            true,
        ) {
            self.set_disc_kind(kind);
        }

        let standards = [(VideoStandard::Ntsc, "NTSC"), (VideoStandard::Pal, "PAL")];
        if let Some(standard) = choice_row(
            ui,
            tl!("TV standard:"),
            "sheet_standard",
            settings.standard,
            &standards,
        ) {
            self.set_disc_standard(standard);
        }

        let aspects = [(false, "4:3"), (true, "16:9")];
        // M6.1403: an HD Blu-ray's titles are 16:9 whatever the disc's aspect (it is an SD format's): it read 4:3, as
        // a new Blu-ray has it.
        let hd = crate::preview_playback::disc_hd(&settings).is_some();
        if let Some(wide) = radio_row(
            ui,
            tl!("Aspect ratio:"),
            Some(settings.widescreen || hd),
            &aspects,
            !hd,
        ) {
            self.set_widescreen(wide);
        }

        // Encore's Blu-ray transcode settings: the titles' video (SD MPEG-2, HD H.264, or 1080i MPEG-2).
        if settings.kind == DiscKind::BluRay {
            let videos: Vec<(disccraft_project::BdVideo, &str)> = disccraft_project::BdVideo::ALL
                .iter()
                .map(|video| (*video, bd_video_name(*video)))
                .collect();
            if let Some(video) = choice_row(
                ui,
                tl!("Blu-ray video:"),
                "sheet_bd_video",
                settings.bd_video,
                &videos,
            ) {
                let _ = self.run_command(
                    "disc.setBlurayVideo",
                    serde_json::json!({ "video": video.id() }),
                );
            }
            // Encore's Codec (M12.28): 1080i as MPEG-2 (the automatic choice) or as H.264; every format as MPEG-2
            // (M10.39).
            let codecs: Vec<(disccraft_project::BdCodec, &str)> = disccraft_project::BdCodec::ALL
                .iter()
                .map(|codec| (*codec, bd_codec_name(*codec)))
                .collect();
            if let Some(codec) = choice_row(
                ui,
                tl!("Blu-ray codec:"),
                "sheet_bd_codec",
                settings.bd_codec,
                &codecs,
            ) {
                let _ = self.run_command(
                    "disc.setBlurayCodec",
                    serde_json::json!({ "codec": codec.id() }),
                );
            }
            self.bluray_guard_rows(ui, &settings);
        }

        let capacities: Vec<(Capacity, &str)> =
            crate::build_view::capacity_list(settings.kind, settings.capacity)
                .into_iter()
                .map(|capacity| (capacity, capacity_name(capacity)))
                .collect();
        if let Some(capacity) = choice_row(
            ui,
            tl!("Disc capacity:"),
            "sheet_capacity",
            settings.capacity,
            &capacities,
        ) {
            self.set_capacity(capacity);
        }
        // Custom: its size beside (Encore's Size ▸ Custom).
        if let Capacity::Custom { bytes } = settings.capacity {
            let mut changed = None;
            ui.horizontal(|ui| {
                prop_label(ui, tl!("Custom size:"));
                changed = crate::build_view::custom_capacity_box(
                    ui,
                    "sheet_custom_capacity",
                    settings.kind,
                    bytes,
                );
            });
            if let Some(bytes) = changed {
                self.set_capacity(Capacity::Custom { bytes });
            }
        }
    }

    /// アセット。
    /// アセット（Encore と同じ並び: 名前、説明、トランスコード、場所と種類、長さや寸法）。
    fn asset_sheet(&mut self, ui: &mut Ui, id: AssetId) {
        sheet_title(ui, tl!("Asset"));
        self.name_row(ui);

        let Some(asset) = self.session.project.assets.get(&id).cloned() else {
            return;
        };
        self.description_row(ui, "asset", id.0, &asset.description);
        ui.divider();
        self.composition_row(ui, id, &asset);

        if let Some((dvd, bluray)) = self.transcode_columns(id) {
            // Encore's sheet: the DVD and Blu-ray quality presets as combos, each with its status, then the two
            // rendering checkboxes.
            let unneeded = crate::project_panel::TranscodeState::Unneeded;
            let applies = |state: crate::project_panel::TranscodeState| {
                state != crate::project_panel::TranscodeState::NotApplicable
            };
            let mut dvd_pick = None;
            let mut bluray_pick = None;
            // M6.1270: assets chosen together whose settings differ: empty fields, and -- for the statuses.
            let dvd_mixed = self.differs(|app, other| {
                let found = app.session.project.assets.get(&AssetId(other))?;
                Some((
                    crate::transcode_settings::dvd_setting_name(found),
                    app.passes_through_kinds(AssetId(other)).0,
                ))
            });
            let bluray_mixed = self.differs(|app, other| {
                let found = app.session.project.assets.get(&AssetId(other))?;
                Some((
                    found.bluray_transcode.clone(),
                    found.bluray_video,
                    found.bluray_codec,
                    app.passes_through_kinds(AssetId(other)).1,
                ))
            });
            let columns = |app: &mut Self, other: u64| app.transcode_columns(AssetId(other));
            let dvd_status = self.told(dvd.status_label().to_owned(), |app, other| {
                columns(app, other).map(|(state, _)| state.status_label().to_owned())
            });
            let bluray_status = self.told(bluray.status_label().to_owned(), |app, other| {
                columns(app, other).map(|(_, state)| state.status_label().to_owned())
            });
            ui.horizontal(|ui| {
                prop_label(ui, tl!("DVD Transcode:"));
                if applies(dvd) {
                    let fits = self.passes_through_kinds(id).0;
                    dvd_pick = self.dvd_preset_combo(
                        ui,
                        "sheet_dvd_preset",
                        &asset,
                        (fits, field_width(ui, 0.0), dvd_mixed),
                    );
                } else {
                    ui.label(dvd.setting_label());
                }
            });
            // Why it is converted rather than going on as it is, on the status's tooltip, as for a Blu-ray below.
            let converted = |state: crate::project_panel::TranscodeState| {
                matches!(
                    state,
                    crate::project_panel::TranscodeState::Untranscoded
                        | crate::project_panel::TranscodeState::Transcoded
                )
            };
            // M6.1769: that its Dolby Digital changes its form where a title plays it, and is converted into one, on the status
            // of the project's kind of disc whatever that says (its video may go on as it is).
            let kind = self.session.project.settings.kind;
            let sound_reason = self.sound_reasons.get(&id.0).and_then(sound_reason_text);
            let with_sound = |reason: Option<String>, of: disccraft_project::DiscKind| match (
                reason,
                sound_reason.clone().filter(|_| of == kind),
            ) {
                (Some(reason), Some(sound)) => Some(format!("{reason}\n{sound}")),
                (reason, sound) => reason.or(sound),
            };
            let dvd_reason = converted(dvd)
                .then(|| dvd_reason_text(self.dvd_reasons.get(&id.0)?))
                .flatten();
            let dvd_reason = with_sound(dvd_reason, disccraft_project::DiscKind::Dvd);
            ui.horizontal(|ui| {
                prop_label(ui, tl!("DVD Transcode Status:"));
                let status = ui.add(egui::Label::new(dvd_status).wrap());
                if let Some(reason) = dvd_reason {
                    let _ = status.tip(reason);
                }
            });
            ui.horizontal(|ui| {
                prop_label(ui, tl!("Blu-ray Transcode:"));
                if applies(bluray) {
                    // Encore's whole list (M10.42); Transcode Settings… keeps the one of the chosen format.
                    bluray_pick = self.bluray_list_combo(
                        ui,
                        "sheet_bluray_preset",
                        &asset,
                        (bluray == unneeded, bluray_mixed),
                    );
                } else {
                    ui.label(bluray.setting_label());
                }
            });
            // Why it is converted rather than going on as it is (M6.376: what a tester asked), on the status's
            // tooltip: Encore's sheet has no row for it (M6.384). M6.1317: MPEG-2 with a GOP longer than a second; M6.1334:
            // a buffer over its level's; M6.1361: H.264 that would not play right as it is. (M6.1367: what is worked out of
            // the file on a thread of its own is not waited for: an MPEG-2 video's GOPs being read give no reason yet, and
            // H.264 not known yet none either.)
            let reason = converted(bluray)
                .then(|| {
                    let project = &self.session.project;
                    if disccraft_build::reading_groups(&asset.media_file()) {
                        return None;
                    }
                    match disccraft_build::bd_misfit(project, id) {
                        Some(disccraft_build::BdMisfit::LongGop(gop)) => {
                            return Some(bd_long_gop_text(gop, &project.settings));
                        }
                        Some(disccraft_build::BdMisfit::Buffer(buffer)) => {
                            return Some(bd_buffer_text(buffer));
                        }
                        // M6.1361.
                        Some(disccraft_build::BdMisfit::Frames { kept, room }) => {
                            return Some(tlf!(
                                "A decoder keeps {kept} of its frames, more than the {room} the stream says or its level allows, as graphics cards' exports that refer to B pictures do",
                                kept,
                                room
                            ));
                        }
                        Some(disccraft_build::BdMisfit::Times) => {
                            return Some(
                                tl!("Its pictures' messages say other times than they can be decoded at").to_owned(),
                            );
                        }
                        None => {}
                    }
                    if let Some(mismatch) = self.bd_mismatch(id, &asset) {
                        return Some(mismatch_text(mismatch));
                    }
                    // M6.1674: whether its pictures change on the way only where it would go on as it is otherwise (each of
                    // its key pictures is read for it).
                    let project = &self.session.project;
                    let video = crate::title_formats::asset_bd_video(project, id);
                    let fits = disccraft_build::video_fits_bluray_but_for_kinds(project, id, video);
                    (fits && disccraft_build::plays_other_kinds(project, &asset.media_file()))
                        .then(|| mismatch_text(disccraft_build::BdMismatch::Changes))
                })
                .flatten();
            let reason = with_sound(reason, disccraft_project::DiscKind::BluRay);
            ui.horizontal(|ui| {
                prop_label(ui, tl!("Blu-ray Transcode Status:"));
                let status = ui.add(egui::Label::new(bluray_status).wrap());
                if let Some(reason) = reason {
                    let _ = status.tip(reason);
                }
            });
            if asset.transcode_audio != disccraft_project::TranscodeAudio::DolbyDigital {
                text_row(
                    ui,
                    tl!("DVD Transcode Audio:"),
                    crate::transcode_settings::audio_name(asset.transcode_audio),
                );
            }
            // Encore's rendering checkboxes, for either kind of disc (M6.327): shown grey here, as in Encore's sheet,
            // and changed in Transcode Settings (M6.384).
            let mut rendering = (asset.max_render_quality, asset.frame_blend);
            let _ = ui
                .horizontal(|ui| {
                    prop_label(ui, "");
                    ui.add_enabled_ui(false, |ui| {
                        ui.vertical(|ui| {
                            crate::transcode_settings::rendering_checkboxes(ui, &mut rendering)
                        })
                    })
                })
                .response
                .tip(tl!("Changed in Transcode Settings…"));
            if let Some(picked) = dvd_pick {
                self.apply_dvd_pick(id, picked);
            }
            if let Some(picked) = bluray_pick {
                self.apply_bluray_list(id, picked);
            }
            ui.divider();
        }

        // M6.1270: assets chosen together: Encore's << n Assets >> for where they are and for differing kinds, -- for
        // another row that differs.
        let assets_text = self
            .combined
            .as_ref()
            .map(crate::combined::Combined::assets_text);
        text_row(
            ui,
            tl!("Location:"),
            assets_text.as_deref().unwrap_or(&asset.path),
        );
        let category = |app: &mut Self, other: u64| {
            let kind = app.session.project.assets.get(&AssetId(other))?.kind;
            let sound = app.asset_probe(AssetId(other)).audio;
            Some(media_category(kind, sound).to_owned())
        };
        let mine = category(self, id.0).unwrap_or_default();
        let shown = self.told(mine, category);
        text_row(
            ui,
            tl!("Media category:"),
            match &assets_text {
                Some(text) if shown == crate::combined::DIFFERS => text,
                _ => &shown,
            },
        );
        let format = |app: &mut Self, other: u64| {
            let kind = app.session.project.assets.get(&AssetId(other))?.kind;
            Some(crate::project_panel::asset_kind_label(kind).to_owned())
        };
        let mine = format(self, id.0).unwrap_or_default();
        let shown = self.told(mine, format);
        text_row(ui, tl!("Format:"), &shown);
        let modified = |app: &mut Self, other: u64| {
            app.asset_probe(AssetId(other))
                .modified
                .map(crate::project_panel::modified_text)
        };
        if let Some(mine) = modified(self, id.0) {
            let shown = self.told(mine, modified);
            text_row(ui, tl!("Last modified:"), &shown);
        }
        // Locate Asset… finds one asset: not in a combined sheet.
        if asset.offline && self.combined.is_none() {
            ui.horizontal(|ui| {
                prop_label(ui, "");
                crate::theme::status_label(ui, crate::theme::Status::Warning, tl!("Offline"));
                if ui.push_button(tl!("Locate Asset…")).clicked() {
                    self.relink_asset(id);
                }
            });
        }
        ui.divider();

        // Each row as the asset `other` has it (none: it has no such row).
        let rows: [(&str, AssetFact); 5] = [
            (tl!("Duration:"), |app, other| {
                let probe = app.asset_probe(other);
                Some(app.duration_text_at(probe.seconds?, probe.fps))
            }),
            (tl!("Frame rate:"), |app, other| {
                app.asset_probe(other).fps.map(fps_text)
            }),
            // Encore's フィールドタイプ, after the frame rate.
            (tl!("Field type:"), |app, other| {
                app.asset_probe(other)
                    .field
                    .map(|field| field.label().to_owned())
            }),
            (tl!("Size:"), |app, other| {
                let path = app.session.project.assets.get(&other)?.path.clone();
                let metadata = std::fs::metadata(path).ok()?;
                Some(crate::build_panel::format_bytes(metadata.len()))
            }),
            (tl!("Dimensions:"), |app, other| {
                let (width, height) = app.asset_probe(other).dimensions?;
                Some(format!("{width}x{height}"))
            }),
        ];
        for (label, fact) in rows {
            if let Some(mine) = fact(self, id) {
                let shown = self.told(mine, |app, other| fact(app, AssetId(other)));
                text_row(ui, label, &shown);
            }
        }
    }

    /// タイムライン。
    fn timeline_sheet(&mut self, ui: &mut Ui, id: TimelineId) {
        sheet_title(ui, tl!("Timeline"));
        self.name_row(ui);

        let Some(timeline) = self.session.project.timeline(id).cloned() else {
            return;
        };
        self.description_row(ui, "timeline", id.0, &timeline.description);
        ui.divider();
        let targets = self.kept_link_targets(false);
        let port = Port::EndAction(NodeId::Timeline(id));
        if let Some(link) =
            self.link_row(ui, tl!("End Action:"), port, &timeline.end_action, &targets)
        {
            self.set_end_action(id, &link);
        }
        // 上書き: エンドアクションの先のタイトルが終わったあと、その終了アクションの代わりに行く先。
        // エンドアクションがタイトル（タイムライン・スライドショー・再生リスト）のときだけ使える。M6.1270: 複数の
        // タイムラインを選んでいれば、どれかがそうなら使える（Encore）。
        let can_override = self.any_chosen(id.0, |app, other| {
            app.session
                .project
                .timeline(TimelineId(other))
                .is_some_and(|found| found.end_action.plays_title())
        });
        let current = timeline.override_link.clone().unwrap_or(Link::NotSet);
        let mut chosen = None;
        let _ = ui
            .add_enabled_ui(can_override, |ui| {
                chosen =
                    self.link_row(ui, tl!("Override:"), Port::Override(id), &current, &targets);
            })
            .response
            .disabled_tip(tl!(
                "Set the end action to a timeline, slideshow or playlist first"
            ));
        if let Some(link) = chosen {
            let _ = self.run_link_command_pub(
                "timeline.setOverride",
                serde_json::json!({ "timeline": id.0 }),
                &link,
            );
        }
        // M6.363: the title's own parental level, and what plays in its place when it is not raised.
        let level_mixed = self.differs(|app, other| {
            app.session
                .project
                .timeline(TimelineId(other))
                .map(|found| found.parental_level)
        });
        if let Some(level) = self.title_parental_level_row(
            ui,
            "timeline_parental_level",
            (timeline.parental_level, level_mixed),
        ) {
            let _ = self.run_command(
                "timeline.setParentalLevel",
                serde_json::json!({ "timeline": id.0, "level": level }),
            );
        }
        let asks = self.any_chosen(id.0, |app, other| {
            let disc = app.session.project.settings.parental_level;
            app.session
                .project
                .timeline(TimelineId(other))
                .is_some_and(|found| found.effective_parental_level(disc).is_some())
        });
        let mut alternative = None;
        let _ = ui
            .add_enabled_ui(asks, |ui| {
                alternative = self.link_row(
                    ui,
                    tl!("If Not Allowed:"),
                    Port::ParentalAlternative(id),
                    &timeline.parental_alternative,
                    &targets,
                );
            })
            .response
            .tip(tl!(
                "What plays in the title's place on a player below its parental level (not set: it stops)"
            ))
            .disabled_tip(tl!("Set a parental level first"));
        if let Some(link) = alternative {
            let _ = self.run_link_command_pub(
                "timeline.setParentalAlternative",
                serde_json::json!({ "timeline": id.0 }),
                &link,
            );
        }
        // 再生中にリモコンのメニューボタンを押したときの飛び先。未設定なら何も起きない（Blu-ray ではメニューだけ、
        // ポップアップメニューとして）。
        let remote_targets = self.kept_link_targets(true);
        if let Some(link) = self.link_row(
            ui,
            tl!("Remote Menu:"),
            Port::MenuRemote(id),
            &timeline.menu_remote,
            &remote_targets,
        ) {
            self.set_menu_remote(id, &link);
        }
        // M6.579: Encore's "Set Pop-up Menu": the pop-up menu the remote's Pop-up Menu key opens over this title on a
        // Blu-ray disc. Only menus set as a Blu-ray pop-up menu are listed (their first pages).
        let mut popups: Vec<(Option<u64>, String)> = vec![(None, tl!("Not set").to_string())];
        popups.extend(
            self.session
                .project
                .menus
                .values()
                .filter(|menu| menu.popup && menu.page_of.is_none())
                .map(|menu| (Some(menu.id.0), menu.name.clone())),
        );
        let popup_of = |app: &Self, other: u64| {
            let project = &app.session.project;
            match project.timeline(TimelineId(other))?.popup_menu {
                disccraft_project::Link::Menu { id: menu, .. } => {
                    Some(Some(project.menu_root(menu).0))
                }
                _ => Some(None),
            }
        };
        let current = popup_of(self, id.0).flatten();
        let borrowed: Vec<(Option<u64>, &str)> = popups
            .iter()
            .map(|(value, name)| (*value, name.as_str()))
            .collect();
        let at = (!self.differs(popup_of))
            .then(|| borrowed.iter().position(|(value, _)| *value == current))
            .flatten();
        let popup_field = ui.scope(|ui| {
            choice_row_at(
                ui,
                tl!("Pop-up Menu:"),
                "timeline_popup_menu",
                at,
                &borrowed,
                false,
            )
        });
        let _ = popup_field.response.tip(tl!(
            "The Blu-ray pop-up menu the remote's Pop-up Menu button opens over this timeline (menus set as a Blu-ray pop-up menu)"
        ));
        if let Some(menu) = popup_field.inner {
            let _ = self.run_command(
                "timeline.setPopupMenu",
                serde_json::json!({ "timeline": id.0, "menu": menu }),
            );
        }
        self.user_ops_row(
            ui,
            crate::user_ops::UserOpsTarget::Timeline(id),
            &timeline.prohibited_ops,
        );
        ui.divider();

        let video = self.timeline_video_name(&timeline);
        // The whole timeline: its clips added up. M6.1403: one with nothing on it lasts 00;00;00;00, as in Encore's Project
        // panel (the row was left out, and its video was "Unknown").
        let seconds = Some(self.timeline_seconds(timeline.id))
            .filter(|seconds| *seconds > 0.0 || timeline.plays_nothing());
        // (M6.1406: an HD title's own frames.)
        let source_fps = self.timeline_row_fps(timeline.id);

        // Encore と同じく、エンコード後のサイズ（ディスクの使用量の見積もり。まだなければ --）。
        let size = self
            .usage
            .as_ref()
            .and_then(|usage| usage.timelines.get(&id.0))
            .map_or_else(
                || "--".to_owned(),
                |bytes| crate::build_panel::format_bytes(*bytes),
            );
        // Encore と同じく縦横比のラジオボタン。選ぶとこのタイムラインだけの設定になる。
        // M6.1403: a title made in HD is 16:9, and its aspect cannot be chosen (it read the disc's 4:3).
        let wide_of = |app: &Self, other: u64| {
            let project = &app.session.project;
            project
                .timeline(TimelineId(other))
                .map(|found| shown_wide(project, found))
        };
        let wide = shown_wide(&self.session.project, &timeline);
        let hd = crate::preview_playback::title_hd(&self.session.project, &timeline).is_some();
        let shown = (!self.differs(wide_of)).then_some(wide);
        if let Some(choice) = radio_row(
            ui,
            tl!("Aspect ratio:"),
            shown,
            &[(false, "4:3"), (true, "16:9")],
            !hd,
        ) {
            let aspect = if choice { "16:9" } else { "4:3" };
            let _ = self.run_command(
                "timeline.setAspect",
                serde_json::json!({ "timeline": id.0, "aspect": aspect }),
            );
        }
        // M6.1270: in a combined sheet a row the timelines differ in reads --.
        let size = self.told(size, |app, other| {
            let bytes = app.usage.as_ref()?.timelines.get(&other).copied();
            Some(bytes.map_or_else(|| "--".to_owned(), crate::build_panel::format_bytes))
        });
        let video = self.told(video, |app, other| {
            let found = app.session.project.timeline(TimelineId(other))?.clone();
            Some(app.timeline_video_name(&found))
        });
        text_row(ui, tl!("Encoded Size:"), &size);
        text_row(ui, tl!("Video:"), &video);
        if let Some(seconds) = seconds {
            let mine = self.duration_text_at(seconds, source_fps);
            let shown = self.told(mine, |app, other| {
                let seconds = app.timeline_seconds(TimelineId(other));
                let fps = app.timeline_row_fps(TimelineId(other));
                Some(app.duration_text_at(seconds, fps))
            });
            text_row(ui, tl!("Duration:"), &shown);
        }
        // M6.1387: the frame of its title on the disc, as the Project panel's summary says it (an HD Blu-ray's title
        // 1920x1080 at its own rate); they gave the TV standard's SD frame, 720x480 29.97 fps on an HD Blu-ray too.
        let frame = |app: &mut Self, other: u64| {
            let (size, (num, den)) =
                crate::project_panel::title_frame(&app.session.project, TimelineId(other));
            Some((fps_text(f64::from(num) / f64::from(den.max(1))), size))
        };
        let rate = |app: &mut Self, other: u64| frame(app, other).map(|(rate, _)| rate);
        let size = |app: &mut Self, other: u64| {
            frame(app, other).map(|(_, (width, height))| format!("{width}x{height}"))
        };
        let (mine_rate, mine_size) = (rate(self, id.0), size(self, id.0));
        let rate = self.told(mine_rate.unwrap_or_default(), rate);
        let size = self.told(mine_size.unwrap_or_default(), size);
        text_row(ui, tl!("Frame rate:"), &rate);
        text_row(ui, tl!("Dimensions:"), &size);
        let count = |app: &mut Self, other: u64, of: fn(&disccraft_project::Timeline) -> usize| {
            app.session
                .project
                .timeline(TimelineId(other))
                .map(|found| of(found).to_string())
        };
        let counts: [(&str, fn(&disccraft_project::Timeline) -> usize); 3] = [
            (tl!("Audio tracks:"), |found| found.audio.len()),
            (tl!("Subtitle tracks:"), |found| found.subtitles.len()),
            (tl!("Chapters:"), |found| found.chapters.len()),
        ];
        for (label, of) in counts {
            let shown = self.told(of(&timeline).to_string(), |app, other| {
                count(app, other, of)
            });
            text_row(ui, label, &shown);
        }
        self.subtitle_color_rows(ui, id, &timeline);
    }

    /// Timeline ▸ Edit Timeline Color Set… (Encore: a dialog of the timeline's colour set): the rows the
    /// timeline's Properties have, in a dialog of their own.
    pub(crate) fn timeline_color_set_window(&mut self, ui: &mut Ui) {
        let Some(id) = self.timeline_color_set_dialog else {
            return;
        };
        let Some(timeline) = self.session.project.timeline(id).cloned() else {
            self.timeline_color_set_dialog = None;
            return;
        };
        // The colours apply as they are chosen: Close is the one answer.
        let answer = crate::widgets::dialog("timeline_color_set_dialog", tl!("Timeline Color Set"))
            .button(tl!("Close"), craft_ui::sections::DialogRole::Accept)
            .show(ui, |ui| {
                ui.set_width(460.0);
                ui.label(timeline.name.as_str());
                self.subtitle_color_rows(ui, id, &timeline);
            });
        if answer.accepted().is_some() {
            self.timeline_color_set_dialog = None;
        }
    }

    /// タイムラインカラーセット（Encore の「タイムラインカラーセットを編集」）: 3 つのグループの文字とストロークの色と
    /// 不透明度、字幕トラックごとのグループ。色を選んでいる間は手元に持ち、選び終えたら 1 回のコマンドにする。
    fn subtitle_color_rows(
        &mut self,
        ui: &mut Ui,
        id: TimelineId,
        timeline: &disccraft_project::Timeline,
    ) {
        self.color_set_rows(
            ui,
            ("timeline.setSubtitleColors", "timeline"),
            id.0,
            timeline.subtitle_colors,
        );
        // 字幕トラックごとのグループ（M6.1270: タイムラインごとにトラックが違うので、まとめたシートにはない）。
        if self.combined.is_some() {
            return;
        }
        for (track, subtitle) in timeline.subtitles.iter().enumerate() {
            let mut chosen = None;
            ui.horizontal(|ui| {
                prop_label(ui, &tlf!("Subtitle {n}:", n = track.saturating_add(1)));
                let group_name = |group: u8| tlf!("Group {n}", n = group.saturating_add(1));
                let width = field_width(ui, 0.0);
                chosen = crate::select::Choice::new(
                    tlf!("Subtitle {n}:", n = track.saturating_add(1)),
                    subtitle.group,
                )
                .options(
                    (0..disccraft_project::SubtitleColorSet::GROUPS)
                        .map(|group| (group, group_name(group))),
                )
                .unlisted(group_name(subtitle.group))
                .width(width)
                .show(ui)
                .picked;
            });
            if let Some(group) = chosen.filter(|group| *group != subtitle.group) {
                let _ = self.run_command(
                    "timeline.setSubtitleGroup",
                    json!({"timeline": id.0, "track": track, "group": group.saturating_add(1)}),
                );
            }
        }
    }

    /// タイムラインビューアで選ばれている、`id` のチャプターポイントの番号。
    fn focused_chapter(&self, id: TimelineId) -> Option<usize> {
        let (timeline, index) = self.chapter_focus?;
        let count = self.session.project.timeline(id)?.chapters.len();
        (timeline == id && index < count).then_some(index)
    }

    /// チャプターポイント（Encore と同じく、名前、チャプター番号、イン）。
    fn chapter_sheet(&mut self, ui: &mut Ui, id: TimelineId, index: usize) {
        sheet_title(ui, tl!("Chapter"));
        let Some(chapter) = self
            .session
            .project
            .timeline(id)
            .and_then(|timeline| timeline.chapters.get(index))
            .cloned()
        else {
            return;
        };
        let name = chapter_label(&chapter.name, index);
        // M6.1406: in its title's frames, as the commands count them (and take what is typed).
        let project = &self.session.project;
        let in_point = crate::title_formats::timeline_timecode(project, id, chapter.time);
        let poster = chapter
            .poster
            .map(|poster| crate::title_formats::timeline_timecode(project, id, poster))
            .unwrap_or_default();

        // 入力中でないときは、取り消しなどで変わった値に入力欄を合わせる。
        let name_id = ui.make_persistent_id("chapter_name");
        let in_id = ui.make_persistent_id("chapter_in");
        let poster_id = ui.make_persistent_id("chapter_poster");
        let key = (id.0, index);
        let changed = self.chapter_key != Some(key);
        self.chapter_key = Some(key);
        if changed || !ui.memory(|memory| memory.has_focus(name_id)) {
            self.chapter_name_value.clone_from(&name);
        }
        if changed || !ui.memory(|memory| memory.has_focus(in_id)) {
            self.chapter_in_value.clone_from(&in_point);
        }
        if changed || !ui.memory(|memory| memory.has_focus(poster_id)) {
            self.chapter_poster_value.clone_from(&poster);
        }

        ui.horizontal(|ui| {
            prop_label(ui, tl!("Name:"));
            let response = crate::widgets::Text::singleline(&mut self.chapter_name_value)
                .label(tl!("Name:"))
                .id_source(name_id)
                .edit_target((id.0, index))
                .desired_width(field_width(ui, 0.0))
                .show(ui);
            if response.committed() && self.chapter_name_value.trim() != name.trim() {
                let typed = self.chapter_name_value.clone();
                let _ = self.run_command(
                    "timeline.renameChapter",
                    json!({"timeline": id.0, "chapter": index, "name": typed}),
                );
            }
        });
        ui.divider();

        text_row(
            ui,
            tl!("Chapter Number:"),
            &index.saturating_add(1).to_string(),
        );
        // 最初のチャプターポイントはタイムラインの先頭から動かせない。
        if index == 0 {
            text_row(ui, tl!("In:"), &in_point);
        } else {
            ui.horizontal(|ui| {
                prop_label(ui, tl!("In:"));
                let response = crate::widgets::Text::singleline(&mut self.chapter_in_value)
                    .label(tl!("In:"))
                    .id_source(in_id)
                    .edit_target((id.0, index))
                    .desired_width(field_width(ui, 0.0).min(FIELD_WIDTH))
                    .show(ui);
                if response.committed() && self.chapter_in_value.trim() != in_point {
                    let typed = self.chapter_in_value.trim().to_owned();
                    let moved = self.move_chapter(
                        json!({"timeline": id.0, "chapter": index, "timecode": typed}),
                    );
                    // 時刻の順に並べ直されるので、移った先の番号を選び直す。
                    let new_index = moved
                        .as_ref()
                        .and_then(|value| value.get("chapter"))
                        .and_then(serde_json::Value::as_u64)
                        .and_then(|value| usize::try_from(value).ok());
                    if let Some(new_index) = new_index {
                        self.chapter_focus = Some((id, new_index));
                        set_selected_chapter(ui.ctx(), id, Some(new_index));
                    }
                }
            });
        }
        // ポスターフレーム（Encore と同じタイムコードの欄。空にするとチャプターの頭に戻る）。
        ui.horizontal(|ui| {
            prop_label(ui, tl!("Poster Frame:"));
            let response = crate::widgets::Text::singleline(&mut self.chapter_poster_value)
                .label(tl!("Poster Frame:"))
                .id_source(poster_id)
                .edit_target((id.0, index))
                .desired_width(field_width(ui, 0.0).min(FIELD_WIDTH))
                .hint_text(in_point.as_str())
                .show(ui);
            if response.committed() && self.chapter_poster_value.trim() != poster {
                let typed = self.chapter_poster_value.trim().to_owned();
                let params = if typed.is_empty() {
                    json!({"timeline": id.0, "chapter": index, "time": serde_json::Value::Null})
                } else {
                    json!({"timeline": id.0, "chapter": index, "timecode": typed})
                };
                let _ = self.run_command("timeline.setPosterFrame", params);
            }
        });
        self.chapter_link_rows(ui, id, index, &chapter);
        // M13.18: another video for players below a parental level (a DVD parental block, M13.17; M6.548: a
        // Blu-ray's parental versions too).
        ui.divider();
        self.chapter_parental_rows(ui, id, index);
    }

    /// M6.1358: chapter points `chapters` of timeline `id` chosen together: Encore CS6's Chapter sheet for them
    /// (docs/encore-behavior.md 9.97). The name they share, else `<< n Values >>` (a name typed there names them all); no
    /// chapter number and no In; the poster frame they share, else dashes; the End Action and the Override they share,
    /// else empty, and one chosen there is each one's (one step).
    fn chapters_sheet(&mut self, ui: &mut Ui, id: TimelineId, chapters: &[usize]) {
        sheet_title(ui, tl!("Chapter"));
        let Some(timeline) = self.session.project.timeline(id) else {
            return;
        };
        let found: Vec<(usize, disccraft_project::Chapter)> = chapters
            .iter()
            .filter_map(|index| {
                timeline
                    .chapters
                    .get(*index)
                    .map(|chapter| (*index, chapter.clone()))
            })
            .collect();
        let count = found.len();
        let names: Vec<String> = found
            .iter()
            .map(|(index, chapter)| chapter_label(&chapter.name, *index))
            .collect();
        let name = one_of(&names).unwrap_or_else(|| tlf!("<< {n} Values >>", n = count));
        let key = format!(
            "{}_{}",
            id.0,
            chapters
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("_")
        );
        let mut renamed = None;
        ui.horizontal(|ui| {
            prop_label(ui, tl!("Name:"));
            renamed = committed_text(ui, &format!("chapters_name_{key}"), &name, false).1;
        });
        if let Some(typed) = renamed.filter(|typed| typed.trim() != name.trim()) {
            for (index, _) in &found {
                let _ = self.run_command(
                    "timeline.renameChapter",
                    json!({"timeline": id.0, "chapter": index, "name": typed}),
                );
            }
        }
        ui.divider();
        text_row(ui, tl!("Chapter Number:"), "");
        text_row(ui, tl!("In:"), "");
        // (M6.1406: in its title's frames.)
        let rate = crate::title_formats::timecode_rate_of(&self.session.project, id);
        let posters: Vec<String> = found
            .iter()
            .map(|(_, chapter)| {
                disccraft_project::format_time_at(chapter.poster.unwrap_or(chapter.time), rate)
            })
            .collect();
        // (Encore: dashes in the timecode's shape.)
        let differ = || {
            disccraft_project::format_time_at(disccraft_project::Tick(0), rate)
                .chars()
                .map(|found| if found.is_ascii_digit() { '-' } else { found })
                .collect::<String>()
        };
        text_row(
            ui,
            tl!("Poster Frame:"),
            &one_of(&posters).unwrap_or_else(differ),
        );
        ui.divider();
        let targets = self.kept_link_targets(false);
        let Some((first, _)) = found.first() else {
            return;
        };
        let ends: Vec<Link> = found
            .iter()
            .map(|(_, chapter)| chapter.end_action.clone())
            .collect();
        let end = one_of(&ends);
        let port = Port::ChapterEndAction {
            timeline: id,
            chapter: *first,
        };
        if let Some(link) = self.link_row(
            ui,
            tl!("End Action:"),
            port,
            end.as_ref().unwrap_or(&Link::NotSet),
            &targets,
        ) {
            for (index, _) in &found {
                let base = json!({"timeline": id.0, "chapter": index});
                let _ = self.run_link_command_pub("timeline.setChapterEndAction", base, &link);
            }
        }
        let overrides: Vec<Link> = found
            .iter()
            .map(|(_, chapter)| chapter.override_link.clone().unwrap_or(Link::NotSet))
            .collect();
        let current = one_of(&overrides).unwrap_or(Link::NotSet);
        let plays_title = found
            .iter()
            .all(|(_, chapter)| chapter.end_action.plays_title());
        let override_targets: Vec<(String, Link)> = targets
            .iter()
            .filter(|(_, link)| *link != Link::LastMenu)
            .cloned()
            .collect();
        let port = Port::ChapterOverride {
            timeline: id,
            chapter: *first,
        };
        let mut chosen = None;
        let _ = ui
            .add_enabled_ui(plays_title, |ui| {
                chosen = self.link_row(ui, tl!("Override:"), port, &current, &override_targets);
            })
            .response
            .disabled_tip(tl!(
                "Set the end action to a timeline, slideshow or playlist first"
            ));
        if let Some(link) = chosen {
            for (index, _) in &found {
                let base = json!({"timeline": id.0, "chapter": index});
                let _ = self.run_link_command_pub("timeline.setChapterOverride", base, &link);
            }
        }
    }

    /// M6.1310: the chapter's End Action (where to go once it has played; not set plays on) and Override (where to go
    /// after the title the end action plays; grey unless it plays one), below its poster frame as in Encore.
    fn chapter_link_rows(
        &mut self,
        ui: &mut Ui,
        id: TimelineId,
        index: usize,
        chapter: &disccraft_project::Chapter,
    ) {
        // Below a line, as in Encore.
        ui.divider();
        let targets = self.kept_link_targets(false);
        let base = json!({"timeline": id.0, "chapter": index});
        let port = Port::ChapterEndAction {
            timeline: id,
            chapter: index,
        };
        if let Some(link) =
            self.link_row(ui, tl!("End Action:"), port, &chapter.end_action, &targets)
        {
            let _ = self.run_link_command_pub("timeline.setChapterEndAction", base.clone(), &link);
        }
        let current = chapter.override_link.clone().unwrap_or(Link::NotSet);
        let port = Port::ChapterOverride {
            timeline: id,
            chapter: index,
        };
        // Encore's chapter Override has no Return to Last Menu.
        let override_targets: Vec<(String, Link)> = targets
            .iter()
            .filter(|(_, link)| *link != Link::LastMenu)
            .cloned()
            .collect();
        let mut chosen = None;
        let _ = ui
            .add_enabled_ui(chapter.end_action.plays_title(), |ui| {
                chosen = self.link_row(ui, tl!("Override:"), port, &current, &override_targets);
            })
            .response
            .disabled_tip(tl!(
                "Set the end action to a timeline, slideshow or playlist first"
            ));
        if let Some(link) = chosen {
            let _ = self.run_link_command_pub("timeline.setChapterOverride", base, &link);
        }
    }

    /// The chapter's parental alternative (M13.18): the video a player set below the level plays in the chapter's
    /// place, and the level (2 to 8; 8 when a video is first chosen).
    fn chapter_parental_rows(&mut self, ui: &mut Ui, id: TimelineId, index: usize) {
        let current = self.session.project.timeline(id).and_then(|timeline| {
            timeline
                .parental_chapters
                .iter()
                .find(|parental| parental.chapter == index)
                .copied()
        });
        let videos = self.assets_of(disccraft_project::AssetKind::Video);
        let asset = current.map(|parental| parental.alternative);
        let level = current.map_or(8, |parental| parental.level);
        let shown = asset
            .and_then(|asset| videos.iter().find(|(video, _)| *video == asset))
            .map_or_else(|| tl!("None").to_owned(), |(_, name)| name.clone());
        let mut chosen = (asset, level);
        let _ = ui
            .horizontal(|ui| {
                prop_label(ui, tl!("Parental Alternative:"));
                // M6.526: a video dropped here becomes the alternative.
                let slot = crate::pickwhip::AssetSlot::ChapterParental {
                    timeline: id,
                    chapter: index,
                };
                self.asset_pick_whip(ui, slot);
                let width = field_width(ui, 0.0);
                let field = crate::select::Choice::new(tl!("Parental Alternative:"), chosen.0)
                    .option(None, tl!("None"))
                    .options(videos.iter().map(|(video, name)| (Some(*video), name.clone())))
                    .unlisted(shown)
                    .width(width)
                    .show(ui);
                if let Some(video) = field.picked {
                    chosen.0 = video;
                }
                crate::pickwhip::mark_asset_source(ui, slot, field.response.rect);
            })
            .response
            .tip(tl!(
                "The video a player set below the level plays in this chapter's place (a DVD parental block)"
            ));
        let _ = ui
            .add_enabled_ui(chosen.0.is_some(), |ui| {
                ui.horizontal(|ui| {
                    prop_label(ui, tl!("For Levels Below:"));
                    let width = field_width(ui, 0.0);
                    if let Some(level) = crate::select::Choice::new(tl!("For Levels Below:"), chosen.1)
                        .options((2..=8u8).map(|choice| (choice, choice.to_string())))
                        .unlisted(chosen.1.to_string())
                        .width(width)
                        .show(ui)
                        .picked
                    {
                        chosen.1 = level;
                    }
                });
            })
            .response
            .tip(tl!(
                "Players set below this parental level play the alternative; players at it or above, and players with no level set, play the chapter"
            ))
            .disabled_tip(tl!("Choose an alternative video first"));
        if chosen != (asset, level) {
            let params = match chosen.0 {
                Some(video) => json!({
                    "timeline": id.0, "chapter": index, "level": chosen.1, "asset": video.0
                }),
                None => {
                    json!({"timeline": id.0, "chapter": index, "level": serde_json::Value::Null})
                }
            };
            let _ = self.run_command("timeline.setParentalChapter", params);
        }
    }

    /// メニュービューアで選ばれている、`id` のメニューのボタンの番号。
    fn focused_button(&self, id: MenuId) -> Option<usize> {
        let index = self.primary_button()?;
        let count = self.session.project.menu(id)?.buttons.len();
        (index < count).then_some(index)
    }

    /// メニュー（Encore の「基本」タブにあたる項目のうち DiscCraft にあるもの）。
    fn menu_sheet(&mut self, ui: &mut Ui, id: MenuId) {
        sheet_title(ui, tl!("Menu"));
        let Some(menu) = self.session.project.menu(id).cloned() else {
            return;
        };
        // Encore の 基本 / モーション / ポップアップ のタブ。
        let tab_id = egui::Id::unique("menu_sheet_tab");
        let mut tab = ui.data(|data| data.get_temp::<u8>(tab_id)).unwrap_or(0);
        if let Some(picked) = crate::widgets::segmented(
            ui,
            tl!("Menu"),
            tab,
            [(0_u8, tl!("Basic")), (1, tl!("Motion")), (2, tl!("Pop-up"))],
        ) {
            tab = picked;
        }
        ui.data_mut(|data| data.insert_temp(tab_id, tab));
        ui.divider();
        match tab {
            1 => {
                self.menu_motion_rows(ui, &menu);
                return;
            }
            2 => {
                self.menu_popup_rows(ui, &menu);
                return;
            }
            _ => {}
        }
        self.name_row(ui);
        self.description_row(ui, "menu", id.0, &menu.description);
        ui.divider();
        // Encore の「基本」と同じく名前の次にエンドアクション。デュレーションは「モーション」の項目。
        let targets = self.kept_link_targets(true);
        let port = Port::EndAction(NodeId::Menu(id));
        // M6.528: a menu can resume the title it was called from (its override cannot, as in Encore).
        let resumable = with_resume(&targets);
        if let Some(link) =
            self.link_row(ui, tl!("End Action:"), port, &menu.end_action, &resumable)
        {
            self.set_menu_end_action(id, &link);
        }
        // 上書き: エンドアクションの先のタイトルが終わったあとの行き先（Encore のメニューの「上書き」）。
        // M6.1465 (docs/encore-behavior.md 9.116): as Encore's, only while the menu ends too (a duration, Still off; a
        // motion menu's loops other than Infinite); a value set before stays shown, and is built as before.
        let plays_title = |app: &Self, other: u64| {
            app.session
                .project
                .menu(MenuId(other))
                .is_some_and(|found| found.end_action.plays_title())
        };
        let can_override = self.any_chosen(id.0, |app, other| {
            plays_title(app, other)
                && app
                    .session
                    .project
                    .menu(MenuId(other))
                    .is_some_and(|found| found.hold_seconds().is_some())
        });
        let tip = if self.any_chosen(id.0, plays_title) {
            tl!(
                "Let the menu end first: turn Still off in Duration:, or set a Loop # other than Infinite"
            )
        } else {
            tl!("Set the end action to a timeline, slideshow or playlist first")
        };
        let current = menu.override_link.clone().unwrap_or(Link::NotSet);
        let mut chosen = None;
        let _ = ui
            .add_enabled_ui(can_override, |ui| {
                chosen = self.link_row(
                    ui,
                    tl!("Override:"),
                    Port::MenuOverride(id),
                    &current,
                    &targets,
                );
            })
            .response
            .disabled_tip(tip);
        if let Some(link) = chosen {
            let _ = self.run_link_command_pub(
                "menu.setOverride",
                serde_json::json!({ "menu": id.0 }),
                &link,
            );
        }
        ui.divider();
        let buttons: Vec<(usize, String)> = menu
            .buttons
            .iter()
            .enumerate()
            .map(|(index, button)| (index, button_title(index, &button.label)))
            .collect();
        let current = usize::try_from(menu.default_button).unwrap_or(usize::MAX);
        let mixed = self.differs(|app, other| {
            app.session
                .project
                .menu(MenuId(other))
                .map(|found| found.default_button)
        });
        let current_text = buttons
            .iter()
            .find(|(index, _)| *index == current)
            .map_or_else(|| tl!("None").to_owned(), |(_, text)| text.clone());
        // M6.1272: Encore greys the field for menus whose buttons differ (it lists the buttons of one menu).
        let same_buttons = !self.differs(|app, other| {
            menu_of(app, other).map(|found| {
                found
                    .buttons
                    .iter()
                    .enumerate()
                    .map(|(index, button)| button_title(index, &button.label))
                    .collect::<Vec<_>>()
            })
        });
        ui.horizontal(|ui| {
            prop_label(ui, tl!("Default button:"));
            let width = field_width(ui, 0.0);
            let chosen = ui
                .add_enabled_ui(same_buttons, |ui| {
                    crate::select::Choice::new(tl!("Default button:"), current)
                        .options(buttons.iter().cloned())
                        .unlisted(if mixed { String::new() } else { current_text })
                        .mixed(mixed)
                        .width(width)
                        .show(ui)
                        .picked
                })
                .inner;
            if let Some(index) = chosen {
                self.set_default_button(id, index);
            }
        });
        // Encore の「オフセット」: リモコンの数字キーで数えるボタンの番号の始まり（チャプターの 2 ページ目を 7 から、など）。
        // M6.1272: menus chosen together with different offsets: a grey `<< n Values >>` (Encore).
        let offset_differs = self
            .combined
            .as_ref()
            .filter(|_| {
                self.differs(|app, other| menu_of(app, other).map(|found| found.button_offset))
            })
            .map(crate::combined::Combined::values_text);
        if let Some(text) = offset_differs {
            ui.horizontal(|ui| {
                prop_label(ui, tl!("Offset:"));
                ui.add_enabled_ui(false, |ui| {
                    let _ = committed_text(ui, "menu_offset_values", &text, false);
                });
            });
        } else {
            let mut offset = menu.button_offset;
            ui.horizontal(|ui| {
                prop_label(ui, tl!("Offset:"));
                let response = ui.add(
                    crate::widgets::Number::new(&mut offset)
                        .range(0..=disccraft_project::MAX_BUTTON_OFFSET),
                );
                if (response.drag_stopped() || (response.changed() && !response.dragged()))
                    && offset != menu.button_offset
                {
                    let _ = self.run_command(
                        "menu.setButtonOffset",
                        serde_json::json!({ "menu": id.0, "offset": offset }),
                    );
                }
            });
        }
        // M6.1267: Encore のカラーセットとボタンのルートの自動設定はメニューに 1 つ（どのページを見ていても同じ）。
        // DiscCraft ではどのページも同じものを持ち、ここには最初のページのものを出して、そこへ設定する。
        let root = self.session.project.menu_root(id);
        let first = self.session.project.menu(root).unwrap_or(&menu);
        let (kind, auto_route) = (color_set_choice(first), first.auto_route);
        // M6.1270: menus chosen together that differ in these: an empty field and the mixed mark.
        let kind_mixed = self.differs(|app, other| menu_root_of(app, other).map(color_set_choice));
        let route_mixed =
            self.differs(|app, other| menu_root_of(app, other).map(|found| found.auto_route));
        // Encore の「カラーセット」: 自動（ハイライトの色から）/ メニューの既定（M6.1275: プロジェクトに 1 つのセット）/
        // プロジェクトの名前の付いたセット（M6.1377: それを使うメニューが共有する。Encore と同じ）。メニューだけのセット
        // （ファイルから読んだものや前の版で選んだ名前付きのセットの写し）は「カスタム」と出す。
        ui.horizontal(|ui| {
            prop_label(ui, tl!("Color Set:"));
            let width = field_width(ui, 0.0);
            let names: Vec<String> = self
                .session
                .project
                .menu_color_sets
                .keys()
                .cloned()
                .collect();
            let chosen = crate::select::Choice::new(tl!("Color Set:"), kind)
                .option((MenuColorSetKind::Automatic, None), tl!("Automatic"))
                .option((MenuColorSetKind::MenuDefault, None), tl!("Menu Default"))
                .options(
                    names
                        .into_iter()
                        .map(|name| ((MenuColorSetKind::Named, Some(name.clone())), name)),
                )
                .unlisted(if kind_mixed { "" } else { tl!("Custom") })
                .mixed(kind_mixed)
                .width(width)
                .show(ui)
                .picked;
            // M6.1272, M6.1275: Menu Default is the project's one set: chosen for several menus together, they all
            // take it (the shown one's colours start it when the project has none yet). M6.1377: a named set too.
            let params = match chosen {
                Some((MenuColorSetKind::Automatic, _)) => {
                    Some(serde_json::json!({ "menu": root.0, "colorSet": null }))
                }
                Some((MenuColorSetKind::MenuDefault, _)) => {
                    Some(serde_json::json!({ "menu": root.0, "menuDefault": true }))
                }
                Some((MenuColorSetKind::Named, Some(name))) => {
                    Some(serde_json::json!({ "menu": root.0, "colorSetName": name }))
                }
                Some((MenuColorSetKind::Custom | MenuColorSetKind::Named, _)) | None => None,
            };
            if let Some(params) = params {
                let _ = self.run_command("menu.replaceColorSet", params);
            }
        });
        // Encore の「ボタンのルートを自動設定」: 外すとボタンのシートで上下左右の行き先を選べる。
        ui.horizontal(|ui| {
            prop_label(ui, "");
            let shown = (!route_mixed).then_some(auto_route);
            if let (_, Some(on)) = sheet_check(ui, shown, tl!("Automatically Route Buttons")) {
                let _ = self.run_command(
                    "menu.setAutoRoute",
                    serde_json::json!({ "menu": root.0, "on": on }),
                );
            }
        });
        // M6.1275: Encore has no Operations row for a pop-up menu (docs/encore-behavior.md 9.56); a combined sheet with a
        // menu that is not one has it. Operations set before stay and the build uses them (a pop-up menu is a menu like
        // the others on a DVD, and on a Blu-ray disc where a link shows it as a menu of its own).
        let all_popups = self.combined.as_ref().map_or(menu.popup, |combined| {
            combined
                .ids()
                .into_iter()
                .all(|other| menu_of(self, other).is_some_and(|found| found.popup))
        });
        if !all_popups {
            self.user_ops_row(
                ui,
                crate::user_ops::UserOpsTarget::Menu(id),
                &menu.prohibited_ops,
            );
        }
        ui.divider();
        // Encore と同じ 4:3 / 16:9 のラジオボタン。DVD のメニューはすべて最初のメニューの縦横比になる。
        let wide_mixed = self.differs(|app, other| {
            app.session
                .project
                .menu(MenuId(other))
                .map(|found| found.widescreen)
        });
        if let Some(wide) = radio_row(
            ui,
            tl!("Aspect ratio:"),
            (!wide_mixed).then_some(menu.widescreen),
            &[(false, "4:3"), (true, "16:9")],
            true,
        ) {
            let aspect = if wide { "16:9" } else { "4:3" };
            let _ = self.run_command(
                "menu.setAspect",
                serde_json::json!({ "menu": id.0, "aspect": aspect }),
            );
        }
        ui.divider();
        // Encore の ハイライトをリッチカラーで書き出し（Blu-ray のハイライトを 256 色の絵に）。
        let rich_mixed = self.differs(|app, other| {
            app.session
                .project
                .menu(MenuId(other))
                .map(|found| found.rich_highlights)
        });
        let picked = ui
            .horizontal(|ui| {
                prop_label(ui, "");
                let shown = (!rich_mixed).then_some(menu.rich_highlights);
                let (response, picked) =
                    sheet_check(ui, shown, tl!("Export Highlights in Rich Color"));
                let _ = response.tip(tl!(
                    "When enabled, rich color highlights are exported for Blu-ray as 256-color images."
                ));
                picked
            })
            .inner;
        if let Some(rich) = picked {
            let _ = self.run_command(
                "menu.setRichHighlights",
                serde_json::json!({ "menu": id.0, "on": rich }),
            );
        }
        // ここから下は Encore ではレイヤーやパネルで決める DiscCraft の項目（ボタンの文字のフォント、背景、
        // ハイライトの色）。M6.1270: Encore の項目だけの、まとめたシートにはない。
        if self.combined.is_some() {
            return;
        }
        ui.divider();
        if let Some(font) = self.font_row(ui, "menu_label_font", menu.label_font.as_deref()) {
            let _ = self.run_command(
                "menu.setLabelFont",
                serde_json::json!({ "menu": id.0, "font": font }),
            );
        }
        self.menu_look_rows(ui, &menu);
        ui.divider();
        text_row(ui, tl!("Buttons:"), &menu.buttons.len().to_string());
    }

    /// The menu sheet's モーション tab (Encore): the background video, its loop, the menu's audio and duration.
    fn menu_motion_rows(&mut self, ui: &mut Ui, menu: &disccraft_project::Menu) {
        use disccraft_project::MenuBackground;
        let videos = self.assets_of(disccraft_project::AssetKind::Video);
        let current = match menu.background {
            MenuBackground::Video { asset, .. } => Some(asset),
            _ => None,
        };
        // M6.1272: menus chosen together with different videos: an empty field (Encore).
        let mixed = self.differs(|app, other| {
            menu_of(app, other).map(|found| match found.background {
                MenuBackground::Video { asset, .. } => Some(asset),
                _ => None,
            })
        });
        let shown = if mixed {
            String::new()
        } else {
            current
                .and_then(|asset| videos.iter().find(|(video, _)| *video == asset))
                .map_or_else(|| tl!("None").to_owned(), |(_, name)| name.clone())
        };
        let mut chosen: Option<Option<AssetId>> = None;
        ui.horizontal(|ui| {
            prop_label(ui, tl!("Video:"));
            self.asset_pick_whip(ui, crate::pickwhip::AssetSlot::MenuVideo(menu.id));
            let width = field_width(ui, 0.0);
            let field = crate::select::Choice::new(tl!("Video:"), current)
                .option(None, tl!("None"))
                .options(
                    videos
                        .iter()
                        .map(|(asset, name)| (Some(*asset), name.clone())),
                )
                .unlisted(shown)
                .mixed(mixed)
                .width(width)
                .show(ui);
            chosen = field.picked;
            crate::pickwhip::mark_asset_source(
                ui,
                crate::pickwhip::AssetSlot::MenuVideo(menu.id),
                field.response.rect,
            );
        });
        match chosen.filter(|choice| mixed || *choice != current) {
            Some(Some(asset)) => self.set_background_video(menu.id, asset, None),
            // なし: 動かない背景に戻す。PSD から作ったメニューは PSD に（M6.402）、ほかは色に。M6.1272: chosen
            // together, each menu its own.
            Some(None) => {
                let mut menus = vec![menu.id];
                if let Some(combined) = &self.combined {
                    menus.extend(combined.others.iter().map(|other| MenuId(*other)));
                }
                self.with_combined(None, |app| {
                    for id in menus {
                        app.still_background(id);
                    }
                });
            }
            _ => {}
        }
        // The loop's length is DiscCraft's own row (M6.1272: not in the combined sheet, which has Encore's rows).
        if let (MenuBackground::Video { asset, seconds, .. }, None) =
            (&menu.background, &self.combined)
        {
            self.loop_row(ui, menu.id, *asset, *seconds);
        }
        self.menu_audio_row(ui, menu);
        self.duration_row(ui, menu);
        ui.divider();
        self.motion_buttons_row(ui, menu);
        self.loop_point_row(ui, menu);
        self.loops_row(ui, menu);
    }

    /// A menu with a video background back to a still one: when it was made from a PSD (M6.402), the PSD's layers but
    /// its bottom one over black, as Encore leaves it (M6.1278: it went back to the whole PSD); else a colour.
    fn still_background(&mut self, id: MenuId) {
        use disccraft_project::MenuBackground;
        match self.session.project.menu(id).map(|menu| &menu.background) {
            Some(MenuBackground::Video {
                layers: Some(document),
                ..
            }) => {
                let document = *document;
                self.set_background_without_video(id, document);
            }
            Some(MenuBackground::Video { .. }) => self.set_background_color(id),
            _ => {}
        }
    }

    /// Encore の モーションボタン: ビデオサムネールのボタンを動かす（メニューの全部のボタン）。
    fn motion_buttons_row(&mut self, ui: &mut Ui, menu: &disccraft_project::Menu) {
        let mixed =
            self.differs(|app, other| menu_of(app, other).map(|found| found.animate_buttons));
        let picked = ui
            .horizontal(|ui| {
                prop_label(ui, "");
                let (response, picked) = sheet_check(
                    ui,
                    (!mixed).then_some(menu.animate_buttons),
                    tl!("Motion Buttons"),
                );
                let _ = response.tip(tl!("Set menu buttons to motion buttons"));
                picked
            })
            .inner;
        if let Some(on) = picked {
            let _ = self.run_command(
                "menu.setAnimateButtons",
                serde_json::json!({ "menu": menu.id.0, "on": on }),
            );
        }
    }

    /// Encore の ループポイント: 2 回目からはここから流す（空ならはじめから）。ビデオの背景か、モーションボタンの
    /// とき。
    fn loop_point_row(&mut self, ui: &mut Ui, menu: &disccraft_project::Menu) {
        let video = self.any_chosen(menu.id.0, |app, other| {
            menu_of(app, other).is_some_and(|found| {
                matches!(
                    found.background,
                    disccraft_project::MenuBackground::Video { .. }
                ) || found.animate_buttons
            })
        });
        let mixed = self.differs(|app, other| menu_of(app, other).map(|found| found.loop_point));
        let text = match menu.loop_point {
            Some(point) if !mixed => {
                disccraft_project::format_time(point, &self.session.project.settings)
            }
            _ => String::new(),
        };
        let mut typed = None;
        ui.add_enabled_ui(video, |ui| {
            ui.horizontal(|ui| {
                prop_label(ui, tl!("Loop Point:"));
                typed =
                    committed_text(ui, &format!("menu_loop_point_{}", menu.id.0), &text, false).1;
            });
        });
        if let Some(text) = typed.filter(|typed| typed.trim() != text) {
            let value = if text.trim().is_empty() {
                serde_json::Value::Null
            } else {
                serde_json::Value::String(text.trim().to_owned())
            };
            let _ = self.run_command(
                "menu.setLoopPoint",
                serde_json::json!({ "menu": menu.id.0, "timecode": value }),
            );
        }
    }

    /// Encore の ループ回数: なし / 2 / 3 / 17 / 20 / 40 / 128 / 1024 / 無限（数は打ち込める）。モーションメニュー
    /// （ビデオか音声のあるメニュー）のときだけ選べる。
    fn loops_row(&mut self, ui: &mut Ui, menu: &disccraft_project::Menu) {
        use disccraft_project::MenuLoops;
        let motion = self.any_chosen(menu.id.0, |app, other| {
            menu_of(app, other).is_some_and(|found| {
                matches!(
                    found.background,
                    disccraft_project::MenuBackground::Video { .. }
                ) || found.audio.is_some()
                    || found.animate_buttons
            })
        });
        // M6.1272: menus chosen together that loop differently: an empty field (Encore).
        let mixed =
            self.differs(|app, other| menu_of(app, other).map(|found| found.effective_loops()));
        let current = menu.effective_loops();
        let label = |loops: MenuLoops| match loops {
            MenuLoops::Once => tl!("None").to_owned(),
            MenuLoops::Times(n) => n.to_string(),
            MenuLoops::Forever => tl!("Infinite").to_owned(),
        };
        let mut chosen: Option<MenuLoops> = None;
        ui.add_enabled_ui(motion, |ui| {
            ui.horizontal(|ui| {
                prop_label(ui, tl!("Loop #:"));
                let choices = [
                    MenuLoops::Once,
                    MenuLoops::Times(2),
                    MenuLoops::Times(3),
                    MenuLoops::Times(17),
                    MenuLoops::Times(20),
                    MenuLoops::Times(40),
                    MenuLoops::Times(128),
                    MenuLoops::Times(1024),
                    MenuLoops::Forever,
                ];
                if let Some(choice) = crate::select::Choice::new(tl!("Loop #:"), current)
                    .options(choices.map(|choice| (choice, label(choice))))
                    .unlisted(if mixed { String::new() } else { label(current) })
                    .mixed(mixed)
                    .width(90.0)
                    .show(ui)
                    .picked
                {
                    chosen = Some(choice);
                }
                // Encore と同じく、ほかの回数も打ち込める。取り込んだ Blu-ray Disc の 2 回の再生は 1（M6.1668）。
                if let (MenuLoops::Times(times), false) = (current, mixed) {
                    let mut value = times;
                    let response = ui.add(
                        crate::widgets::Number::new(&mut value)
                            .range(times.clamp(1, 2)..=disccraft_project::MAX_MENU_LOOPS),
                    );
                    if (response.drag_stopped() || (response.changed() && !response.dragged()))
                        && value != times
                    {
                        chosen = Some(MenuLoops::Times(value));
                    }
                }
            });
        });
        if menu.end_action == Link::NotSet && motion && self.combined.is_none() {
            ui.weak(tl!(
                "Without an end action the menu repeats (None: it stops on the last picture)."
            ));
        }
        if let Some(loops) = chosen.filter(|loops| mixed || *loops != current) {
            let value = match loops {
                MenuLoops::Once => serde_json::json!("once"),
                MenuLoops::Forever => serde_json::json!("forever"),
                MenuLoops::Times(n) => serde_json::json!(n),
            };
            let _ = self.run_command(
                "menu.setLoops",
                serde_json::json!({ "menu": menu.id.0, "loops": value }),
            );
        }
    }

    /// The menu sheet's ポップアップ tab (Encore): "Set as Blu-ray Pop-up Menu".
    fn menu_popup_rows(&mut self, ui: &mut Ui, menu: &disccraft_project::Menu) {
        // M6.1272: menus chosen together that differ in it: the mixed mark (Encore).
        let mixed = self.differs(|app, other| menu_of(app, other).map(|found| found.popup));
        ui.horizontal(|ui| {
            prop_label(ui, "");
            let shown = (!mixed).then_some(menu.popup);
            if let (_, Some(on)) = sheet_check(ui, shown, tl!("Set as Blu-ray Pop-up Menu")) {
                let _ = self.run_command(
                    "menu.setPopup",
                    serde_json::json!({ "menu": menu.id.0, "on": on }),
                );
            }
        });
        ui.divider();
        // Encore の 背景 タイムライン / 背景フレーム: ビューアでポップアップをそのタイムラインの絵の上に見せる。
        // M6.579: Encore lists only the timelines this pop-up opens over (their Pop-up Menu); one chosen before
        // stays listed.
        let root = self.session.project.menu_root(menu.id);
        let project = &self.session.project;
        let timelines: Vec<(disccraft_project::TimelineId, String)> = project
            .timelines
            .iter()
            .filter(|(id, timeline)| {
                project
                    .timeline_popup(timeline)
                    .is_some_and(|popup| project.menu_root(popup) == root)
                    || menu
                        .popup_background
                        .is_some_and(|background| background.timeline == **id)
            })
            .map(|(id, timeline)| (*id, timeline.name.clone()))
            .collect();
        let current = menu.popup_background.map(|background| background.timeline);
        // M6.1272: the background is each pop-up's own (Encore greys it in the combined sheet); empty when they differ.
        let background_mixed =
            self.differs(|app, other| menu_of(app, other).map(|found| found.popup_background));
        let shown = if background_mixed || mixed {
            String::new()
        } else {
            current
                .and_then(|id| timelines.iter().find(|(timeline, _)| *timeline == id))
                .map_or_else(|| tl!("None").to_owned(), |(_, name)| name.clone())
        };
        let mut chosen: Option<Option<disccraft_project::TimelineId>> = None;
        let mut typed: Option<String> = None;
        ui.add_enabled_ui(menu.popup && self.combined.is_none(), |ui| {
            ui.horizontal(|ui| {
                prop_label(ui, tl!("Background Timeline:"));
                let width = field_width(ui, 0.0);
                chosen = crate::select::Choice::new(tl!("Background Timeline:"), current)
                    .option(None, tl!("None"))
                    .options(
                        timelines
                            .iter()
                            .map(|(timeline, name)| (Some(*timeline), name.clone())),
                    )
                    .unlisted(shown.clone())
                    .mixed(background_mixed || mixed)
                    .width(width)
                    .show(ui)
                    .picked;
            });
            ui.add_enabled_ui(current.is_some(), |ui| {
                ui.horizontal(|ui| {
                    prop_label(ui, tl!("Background Frame:"));
                    let text = match menu.popup_background {
                        // (M6.1406: in the timeline's title's frames, as `menu.setPopupBackground` takes it.)
                        Some(background) if !background_mixed && !mixed => {
                            crate::title_formats::timeline_timecode(
                                &self.session.project,
                                background.timeline,
                                background.time,
                            )
                        }
                        _ => String::new(),
                    };
                    typed = committed_text(
                        ui,
                        &format!("menu_popup_frame_{}", menu.id.0),
                        &text,
                        false,
                    )
                    .1;
                });
            });
        });
        if let Some(timeline) = chosen.filter(|timeline| *timeline != current) {
            let _ = self.run_command(
                "menu.setPopupBackground",
                serde_json::json!({ "menu": menu.id.0, "timeline": timeline.map(|id| id.0) }),
            );
        }
        if let (Some(text), Some(timeline)) = (typed, current) {
            let _ = self.run_command(
                "menu.setPopupBackground",
                serde_json::json!({ "menu": menu.id.0, "timeline": timeline.0, "timecode": text.trim() }),
            );
        }
        ui.label(tl!(
            "A Blu-ray pop-up menu opens over the video of the timelines that choose it as their Pop-up Menu (in the timeline's properties). On a DVD, and when this is off, it is an ordinary menu."
        ));
        ui.label(tl!(
            "To see how the pop-up looks over the video, choose one of those timelines and a frame above (the viewer only)."
        ));
    }

    /// The disc's aspect ratio: every title takes it (the timelines' own aspects are reset to follow it; the
    /// monitor shows the new shape at once). Menus keep theirs.
    fn set_widescreen(&mut self, wide: bool) {
        let aspect = if wide { "16:9" } else { "4:3" };
        let _ = self.run_command("disc.setAspect", serde_json::json!({ "aspect": aspect }));
    }

    /// デュレーション: 静止メニューは「静止」（ボタンが押されるまで）か秒数。過ぎるとエンドアクションへ。
    /// モーションメニューは動画の長さで、1 回流れたらエンドアクションへ（なければ繰り返す）。
    fn duration_row(&mut self, ui: &mut Ui, menu: &disccraft_project::Menu) {
        use disccraft_project::MenuBackground;
        let motion_length = |found: &disccraft_project::Menu| match found.background {
            MenuBackground::Video { seconds, .. } => Some(tlf!("{n} s (motion)", n = seconds)),
            _ => None,
        };
        // M6.1272: in the combined sheet, motion menus chosen with still ones read `--` (Encore's field is empty).
        if self
            .differs(|app, other| menu_of(app, other).map(|found| motion_length(found).is_some()))
        {
            text_row(ui, tl!("Duration:"), crate::combined::DIFFERS);
            return;
        }
        if let Some(length) = motion_length(menu) {
            let text = self.told(length, |app, other| {
                menu_of(app, other).and_then(motion_length)
            });
            text_row(ui, tl!("Duration:"), &text);
            return;
        }
        let key = egui::Id::unique("menu_duration").with(menu.id.0);
        let mut still = menu.duration_seconds.is_none();
        // M6.1272: menus chosen together that differ: the mixed mark, an empty number.
        let still_mixed = self.differs(|app, other| {
            menu_of(app, other).map(|found| found.duration_seconds.is_none())
        });
        let seconds_mixed =
            self.differs(|app, other| menu_of(app, other).map(|found| found.duration_seconds));
        // Encore: モーションボタンにすると デュレーション は 15 秒になり、無限に保持する は選べなくなる（チェックは残る）。
        let animated = !self.any_chosen(menu.id.0, |app, other| {
            menu_of(app, other).is_some_and(|found| !found.animate_buttons)
        });
        // ドラッグ中の値は画面のメモリーに置き、離したときに 1 回だけ確定する（取り消しが 1 回で済むように）。
        let mut seconds = ui
            .ctx()
            .data(|data| data.get_temp::<u32>(key))
            .or(menu.duration_seconds)
            .unwrap_or(if animated {
                disccraft_project::MOTION_BUTTONS_SECONDS
            } else {
                DEFAULT_MENU_SECONDS
            });
        let mut chosen = None;
        ui.horizontal(|ui| {
            prop_label(ui, tl!("Duration:"));
            let shown = (!still_mixed).then_some(still);
            // M6.1359 (docs/encore-behavior.md 9.96): Encore's Hold Forever of menus that differ shows the mixed mark, and
            // a click holds them all (its other mixed checkboxes go off).
            if let Some(on) = ui
                .add_enabled_ui(!animated, |ui| {
                    ui.check_mixed(shown, tl!("Still"))
                        .1
                        .map(|on| shown.is_none() || on)
                })
                .inner
            {
                still = on;
                chosen = Some((!still).then_some(seconds));
            }
            if !still || still_mixed || animated {
                let response = ui.add(
                    crate::widgets::Number::new(&mut seconds)
                        .range(1..=disccraft_project::MAX_MENU_SECONDS)
                        .suffix(tl!(" s"))
                        .blank(seconds_mixed),
                );
                if response.dragged() {
                    ui.ctx().data_mut(|data| data.insert_temp(key, seconds));
                } else if response.drag_stopped() || response.changed() {
                    ui.ctx().data_mut(|data| data.remove::<u32>(key));
                    chosen = Some(Some(seconds));
                }
            }
        });
        // A menu with audio plays again when the time is up (the Loop # row says so).
        if !still
            && !animated
            && menu.audio.is_none()
            && menu.end_action == Link::NotSet
            && self.combined.is_none()
        {
            ui.weak(tl!(
                "Set an end action to leave the menu when the time is up."
            ));
        }
        if let Some(value) =
            chosen.filter(|value| still_mixed || seconds_mixed || *value != menu.duration_seconds)
        {
            self.set_menu_duration(menu.id, value);
        }
    }

    /// 背景の色と画像、ハイライトの色。
    fn menu_look_rows(&mut self, ui: &mut Ui, menu: &disccraft_project::Menu) {
        self.sync_menu_colors(menu);
        self.background_rows(ui, menu);

        // カラーセット（Encore）: ハイライトグループ 1・2 の選択時 / アクティベート時の色（M6.1298: グループ 3 の
        // ボタンのある前のメニューは 3 も）。グループ 1 の選択時が従来のハイライトの色。
        let set = menu.color_set_or_default();
        let groups = usize::from(self.session.project.highlight_groups(menu.id));
        let mut change: Option<(u8, Option<[u8; 3]>, Option<[u8; 3]>)> = None;
        for (index, group) in set.groups.iter().enumerate().take(groups) {
            let number = u8::try_from(index.saturating_add(1)).unwrap_or(1);
            ui.horizontal(|ui| {
                prop_label(ui, &tlf!("Highlight {n}:", n = number));
                let mut selected = crate::app::rgb_to_f32(group.selected);
                if ui
                    .color_well(tl!("Color:"), &mut selected)
                    .tip(tl!("Selected"))
                    .changed()
                {
                    change = Some((number, Some(crate::app::rgb_from_f32(selected)), None));
                }
                ui.label(tl!("Activated:"));
                let mut activated = crate::app::rgb_to_f32(group.activated);
                if ui
                    .color_well(tl!("Color:"), &mut activated)
                    .tip(tl!("Activated"))
                    .changed()
                {
                    change = Some((number, None, Some(crate::app::rgb_from_f32(activated))));
                }
            });
        }
        if let Some((group, selected, activated)) = change {
            let mut params = serde_json::Map::new();
            let _ = params.insert("menu".to_owned(), serde_json::Value::from(menu.id.0));
            let _ = params.insert("group".to_owned(), serde_json::Value::from(group));
            if let Some([r, g, b]) = selected {
                let _ = params.insert(
                    "selected".to_owned(),
                    serde_json::Value::from(format!("#{r:02X}{g:02X}{b:02X}")),
                );
            }
            if let Some([r, g, b]) = activated {
                let _ = params.insert(
                    "activated".to_owned(),
                    serde_json::Value::from(format!("#{r:02X}{g:02X}{b:02X}")),
                );
            }
            let _ = self.run_command("menu.setColorSet", serde_json::Value::Object(params));
        }
    }

    /// ボタンのシートの 文字 タブ: ボタンの文字のフォントスタイルと書式（Encore の文字パネル）。フォントは
    /// メニューのボタンの文字のフォント（基本 タブ）。
    pub(crate) fn button_character_rows(
        &mut self,
        ui: &mut Ui,
        id: MenuId,
        index: usize,
        button: &disccraft_project::Button,
    ) {
        let family = self
            .session
            .project
            .menu(id)
            .and_then(|menu| menu.label_font.clone());
        if let Some(style) = crate::menu_text::font_style_row(
            ui,
            "button_label_font_style",
            family.as_deref(),
            button.label_font_style.as_deref(),
        ) {
            let _ = self.run_command(
                "button.setLabelFormat",
                serde_json::json!({ "menu": id.0, "button": index, "fontStyle": style }),
            );
        }
        if let Some(fields) = self.format_rows(ui, button.label_format) {
            let mut params = serde_json::json!({ "menu": id.0, "button": index });
            if let (Some(params), Some(fields)) = (params.as_object_mut(), fields.as_object()) {
                for (key, value) in fields {
                    let _ = params.insert(key.clone(), value.clone());
                }
            }
            let _ = self.run_command("button.setLabelFormat", params);
        }
    }

    /// ボタンのシートの トランジション タブ（Encore）: ボタンを押したあと、リンク先の前に再生するビデオ。
    fn button_transition_rows(
        &mut self,
        ui: &mut Ui,
        id: MenuId,
        index: usize,
        button: &disccraft_project::Button,
    ) {
        let videos = self.assets_of(disccraft_project::AssetKind::Video);
        let current = button
            .transition
            .and_then(|asset| videos.iter().find(|(video, _)| *video == asset))
            .map_or_else(|| tl!("None").to_owned(), |(_, name)| name.clone());
        let mut chosen: Option<Option<disccraft_project::AssetId>> = None;
        ui.horizontal(|ui| {
            prop_label(ui, tl!("Asset:"));
            self.asset_pick_whip(
                ui,
                crate::pickwhip::AssetSlot::ButtonTransition { menu: id, index },
            );
            let width = field_width(ui, 0.0);
            let field = crate::select::Choice::new(tl!("Asset:"), button.transition)
                .option(None, tl!("None"))
                .options(
                    videos
                        .iter()
                        .map(|(asset, name)| (Some(*asset), name.clone())),
                )
                .unlisted(current.clone())
                .width(width)
                .show(ui);
            chosen = field.picked;
            crate::pickwhip::mark_asset_source(
                ui,
                crate::pickwhip::AssetSlot::ButtonTransition { menu: id, index },
                field.response.rect,
            );
        });
        if let Some(asset) = chosen.filter(|asset| *asset != button.transition) {
            let _ = self.run_command(
                "button.setTransition",
                serde_json::json!({ "menu": id.0, "button": index, "asset": asset.map(|asset| asset.0) }),
            );
        }
        ui.small(tl!(
            "Played after the button is activated, before its link."
        ));
    }

    /// ボタンの番号（Encore と同じく選んで変えられる。ほかのボタンは詰めて並べ直す）。
    fn number_row(&mut self, ui: &mut Ui, id: MenuId, index: usize) {
        let count = self
            .session
            .project
            .menu(id)
            .map_or(0, |menu| menu.buttons.len());
        let mut chosen = None;
        ui.horizontal(|ui| {
            prop_label(ui, tl!("Number:"));
            chosen = crate::select::Choice::new(tl!("Number:"), index)
                .options((0..count).map(|number| (number, number.saturating_add(1).to_string())))
                .unlisted(index.saturating_add(1).to_string())
                .width(60.0)
                .show(ui)
                .picked;
        });
        if let Some(to) = chosen.filter(|to| *to != index) {
            self.renumber_button(id, index, to);
        }
    }

    /// 背景: 色 / 画像（SVG や PSD も）/ 動画（モーションメニュー。ループの秒数）を選び、その中身を選ぶ。
    fn background_rows(&mut self, ui: &mut Ui, menu: &disccraft_project::Menu) {
        use disccraft_project::MenuBackground;
        let kind = match menu.background {
            MenuBackground::Color { .. } => 0,
            MenuBackground::Image { .. } => 1,
            MenuBackground::Video { .. } => 2,
        };
        let kinds = [tl!("Color"), tl!("Image"), tl!("Video")];
        // ビデオ（モーションメニュー）は モーション タブで選ぶ。ここでは今の状態を見せるだけ。
        let video_tab = kind == 2;
        let images = self.image_assets();
        let videos = self.assets_of(disccraft_project::AssetKind::Video);
        let mut chosen_kind = None;
        ui.horizontal(|ui| {
            prop_label(ui, tl!("Background:"));
            // M6.526: a picture or a video dropped here becomes the background.
            let slot = crate::pickwhip::AssetSlot::MenuBackground(menu.id);
            self.asset_pick_whip(ui, slot);
            let mut choice = crate::select::Choice::new(tl!("Background:"), kind).width(90.0);
            for (index, label) in kinds.iter().enumerate() {
                // 画像と動画は、そのアセットがあるときだけ選べる。
                let available = match index {
                    1 => !images.is_empty(),
                    2 => false,
                    _ => true,
                };
                choice.add_enabled(index, *label, available);
            }
            let field = choice.show(ui);
            chosen_kind = field.picked;
            crate::pickwhip::mark_asset_source(ui, slot, field.response.rect);
            if kind == 0 && ui.color_well(tl!("Color:"), &mut self.bg_color).changed() {
                self.set_background_color(menu.id);
            }
            if video_tab {
                ui.weak(tl!("(Motion tab)"));
            }
        });
        match chosen_kind.filter(|chosen| *chosen != kind) {
            Some(0) => self.set_background_color(menu.id),
            Some(1) => {
                if let Some((asset, _)) = images.first() {
                    self.set_background_image(menu.id, *asset);
                }
            }
            Some(2) => {
                if let Some((asset, _)) = videos.first() {
                    self.set_background_video(menu.id, *asset, None);
                }
            }
            _ => {}
        }

        match &menu.background {
            MenuBackground::Image { asset, bottom, .. } => {
                // (The picture there already stays as it is: a PSD without its bottom layer too, M6.1278.) M6.1293: a
                // picture in the place of a PSD's bottom layer shows as the menu's picture.
                let shown = bottom.unwrap_or(*asset);
                if let Some(chosen) = asset_choice(
                    ui,
                    "menu_background_image",
                    tl!("Image:"),
                    &images,
                    Some(shown),
                )
                .filter(|chosen| *chosen != shown)
                {
                    self.set_background_image(menu.id, chosen);
                }
            }
            MenuBackground::Video { .. } | MenuBackground::Color { .. } => {}
        }
    }

    /// モーションメニューのループの長さ（1 秒から 6 時間まで。M6.1401: 30 秒までだった）。ドラッグを離したときに 1 回だけ確定する。
    fn loop_row(&mut self, ui: &mut Ui, menu: MenuId, asset: AssetId, seconds: u32) {
        let key = egui::Id::unique("menu_loop_seconds").with(menu.0);
        let mut value = ui
            .ctx()
            .data(|data| data.get_temp::<u32>(key))
            .unwrap_or(seconds);
        let mut chosen = None;
        ui.horizontal(|ui| {
            prop_label(ui, tl!("Loop:"));
            let response = ui.add(
                crate::widgets::Number::new(&mut value)
                    .range(1..=disccraft_project::MAX_MOVING_MENU_SECONDS)
                    .suffix(tl!(" s")),
            );
            if response.dragged() {
                ui.ctx().data_mut(|data| data.insert_temp(key, value));
            } else if response.drag_stopped() || response.changed() {
                ui.ctx().data_mut(|data| data.remove::<u32>(key));
                chosen = Some(value);
            }
        });
        if let Some(value) = chosen.filter(|value| *value != seconds) {
            self.set_background_video(menu, asset, Some(value));
        }
    }

    /// オーディオ: メニューといっしょに流す音声（なし / 音声のアセット）。静止メニューは音声の長さで繰り返す。
    fn menu_audio_row(&mut self, ui: &mut Ui, menu: &disccraft_project::Menu) {
        let sounds = self.assets_of(disccraft_project::AssetKind::Audio);
        // M6.1272: menus chosen together with different audio: an empty field (Encore).
        let mixed = self.differs(|app, other| menu_of(app, other).map(|found| found.audio));
        let current = if mixed {
            String::new()
        } else {
            menu.audio
                .and_then(|asset| sounds.iter().find(|(id, _)| *id == asset))
                .map_or_else(|| tl!("None").to_owned(), |(_, name)| name.clone())
        };
        let mut chosen: Option<Option<AssetId>> = None;
        ui.horizontal(|ui| {
            prop_label(ui, tl!("Audio:"));
            self.asset_pick_whip(ui, crate::pickwhip::AssetSlot::MenuAudio(menu.id));
            let width = field_width(ui, 0.0);
            let shown = crate::select::Choice::new(tl!("Audio:"), menu.audio)
                .option(None, tl!("None"))
                .options(
                    sounds
                        .iter()
                        .map(|(asset, name)| (Some(*asset), name.clone())),
                )
                .unlisted(current.clone())
                .mixed(mixed)
                .width(width)
                .show(ui);
            chosen = shown.picked;
            let field = shown.response;
            crate::pickwhip::mark_asset_source(
                ui,
                crate::pickwhip::AssetSlot::MenuAudio(menu.id),
                field.rect,
            );
        });
        if let Some(audio) = chosen.filter(|audio| mixed || *audio != menu.audio) {
            self.run_command(
                "menu.setAudio",
                serde_json::json!({ "menu": menu.id.0, "asset": audio.map(|asset| asset.0) }),
            );
        }
    }

    /// ボタン（メニュービューアでボタンを選んだとき）。ボタンテキスト、番号、リンク。
    fn button_sheet(&mut self, ui: &mut Ui, id: MenuId, index: usize) {
        sheet_title(ui, tl!("Button"));
        let count = self.selected_buttons.len();
        if count > 1 {
            // いくつも選んでいるときは、最後に選んだボタンのシートを出す。
            ui.label(tlf!("{n} buttons selected", n = count));
        }
        let Some(button) = self
            .session
            .project
            .menu(id)
            .and_then(|menu| menu.buttons.get(index))
            .cloned()
        else {
            return;
        };

        // Encore の 基本 / トランジション のタブ。文字 は Encore の文字パネル（ボタンの文字のレイヤー）に当たる。
        let tab_id = egui::Id::unique("button_sheet_tab");
        let mut tab = ui.data(|data| data.get_temp::<u8>(tab_id)).unwrap_or(0);
        if let Some(picked) = crate::widgets::segmented(
            ui,
            tl!("Button"),
            tab,
            [
                (0_u8, tl!("Basic")),
                (1, tl!("Transition")),
                (2, tl!("Character")),
            ],
        ) {
            tab = picked;
        }
        ui.data_mut(|data| data.insert_temp(tab_id, tab));
        ui.divider();
        match tab {
            1 => {
                self.button_transition_rows(ui, id, index, &button);
                return;
            }
            2 => {
                self.button_character_rows(ui, id, index, &button);
                // M6.342: the layer effects of the button's text.
                self.effects_row(ui, id, crate::effects_dialog::EffectsTarget::Button(index));
                return;
            }
            _ => {}
        }

        // 名前（Encore の「名前」。ボタンテキストと同期しているときはテキストに従う）。
        let name_key = format!("button_name_{}_{}", id.0, index);
        let mut typed_name = None;
        ui.horizontal(|ui| {
            prop_label(ui, tl!("Name:"));
            ui.add_enabled_ui(!button.sync_name && !button.name_from_link, |ui| {
                ui.set_max_width(208.0);
                typed_name = committed_text(ui, &name_key, &button.name, false).1;
            });
        });
        if let Some(name) = typed_name.filter(|name| !name.trim().is_empty()) {
            let _ = self.run_command(
                "button.setName",
                serde_json::json!({ "menu": id.0, "button": index, "name": name.trim() }),
            );
        }
        self.sync_button_label(id, index, &button.label);
        // M6.595: while nothing is typed, the field shows the button's text as it is now (after an undo too).
        let typing = matches!(&self.pending_text, Some(crate::app::PendingText::ButtonText { menu, button: typed, .. })
            if *menu == id && *typed == index);
        if !typing {
            self.button_label.clone_from(&button.label);
        }
        ui.horizontal(|ui| {
            prop_label(ui, tl!("Button text:"));
            // 編集 ▸ 名前の変更… とキャンバスの右クリックの「名前の変更…」はここに来る。
            let response = crate::widgets::Text::singleline(&mut self.button_label)
                .label(tl!("Button text:"))
                .desired_width(field_width(ui, 0.0))
                .request_focus(self.focus_rename)
                .edit_target((id.0, index))
                .show(ui);
            self.typed_field_shown = true;
            if response.has_focus() {
                self.focus_rename = false;
            }
            // M6.593: Enter, Tab or a click elsewhere (a text typed and left with a click was lost). M6.1578
            // (docs/encore-behavior.md 9.138): not a click on the menu bar, as the Name field.
            let held =
                response.committed() && !response.submitted() && self.bar_takes_typing(ui.ctx());
            self.typing_held |= held;
            let committed = response.committed() && !held;
            if committed && self.button_label != button.label {
                self.set_button_label(id, index);
            }
            // M6.1511: Escape puts the text back, as in Encore.
            if response.escaped() && !committed {
                self.button_label.clone_from(&button.label);
            }
            // M6.593: kept with its button until it is committed (a click that deselects the button runs first).
            // M6.1511: and while the field's menu has the keyboard.
            let for_this = |pending: &Option<crate::app::PendingText>| {
                matches!(pending, Some(crate::app::PendingText::ButtonText { menu, button, .. })
                    if *menu == id && *button == index)
            };
            if !committed
                && (response.typing() || self.typing_held)
                && self.button_label != button.label
            {
                self.pending_text = Some(crate::app::PendingText::ButtonText {
                    menu: id,
                    button: index,
                    text: self.button_label.clone(),
                });
            } else if for_this(&self.pending_text) {
                self.pending_text = None;
            }
        });
        self.number_row(ui, id, index);
        // 種類（Encore のボタンの「種類」）: 標準 / チャプター / 次へ / 前へ / メイン。
        ui.horizontal(|ui| {
            prop_label(ui, tl!("Kind:"));
            let width = field_width(ui, 0.0);
            let chosen = crate::select::Choice::new(tl!("Kind:"), button.kind)
                .options(
                    disccraft_project::ButtonKind::ALL.map(|kind| (kind, button_kind_label(kind))),
                )
                .width(width)
                .show(ui)
                .picked;
            if let Some(kind) = chosen {
                let _ = self.run_command(
                    "button.setKind",
                    serde_json::json!({ "menu": id.0, "button": index, "kind": kind.as_str() }),
                );
            }
        });
        // ハイライト（Encore のボタンの「ハイライト」）: カラーセットのグループ 1・2（M6.1298: Encore と同じ。前に
        // グループ 3 のボタンを作ったメニューは 3 も）。
        let groups = self.session.project.highlight_groups(id);
        ui.horizontal(|ui| {
            prop_label(ui, tl!("Highlight:"));
            let width = field_width(ui, 0.0);
            let chosen = crate::select::Choice::new(tl!("Highlight:"), button.highlight_group)
                .options((1..=groups).map(|group| (group, tlf!("Group {n}", n = group))))
                .unlisted(tlf!("Group {n}", n = button.highlight_group))
                .width(width)
                .show(ui)
                .picked;
            if let Some(group) = chosen {
                let _ = self.run_command(
                    "button.setHighlightGroup",
                    serde_json::json!({ "menu": id.0, "button": index, "group": group }),
                );
            }
        });
        self.route_rows(ui, id, index);
        ui.divider();

        let targets = self.kept_link_targets(true);
        let port = Port::Button { menu: id, index };
        // M6.528: a button can resume the title its menu was called from (its override cannot, as in Encore).
        let resumable = with_resume(&targets);
        if let Some(link) = self.link_row(ui, tl!("Link:"), port, &button.link, &resumable) {
            self.set_button_link(id, index, &link);
        }
        // 上書き: このボタンで再生したタイトルが終わったあとの行き先（リンクがタイトルのときだけ）。
        let can_override = button.link.plays_title();
        let current = button.override_link.clone().unwrap_or(Link::NotSet);
        let mut chosen = None;
        let _ = ui
            .add_enabled_ui(can_override, |ui| {
                chosen = self.link_row(
                    ui,
                    tl!("Override:"),
                    Port::ButtonOverride { menu: id, index },
                    &current,
                    &targets,
                );
            })
            .response
            .disabled_tip(tl!(
                "Set the link to a timeline, slideshow or playlist first"
            ));
        if let Some(link) = chosen {
            let _ = self.run_link_command_pub(
                "button.setOverride",
                serde_json::json!({ "menu": id.0, "button": index }),
                &link,
            );
        }
        // Encore のリンクの指定の「オーディオ」「字幕」: このボタンで飛ぶときに選ぶトラック。
        if let Some(audio) = audio_choice_row(ui, tl!("Audio:"), "button_audio", button.audio) {
            let _ = self.run_command(
                "button.setStreams",
                serde_json::json!({ "menu": id.0, "button": index, "audio": audio }),
            );
        }
        if let Some(subtitle) =
            subtitle_choice_row(ui, tl!("Subtitle:"), "button_subtitle", button.subtitle)
        {
            let _ = self.run_command(
                "button.setStreams",
                serde_json::json!({ "menu": id.0, "button": index, "subtitle": subtitle_value(subtitle) }),
            );
        }
        // 選んだだけで決定になるボタン（次のページへ、など）。
        let mut auto = button.auto_activate;
        ui.horizontal(|ui| {
            prop_label(ui, "");
            if ui.check(&mut auto, tl!("Auto Activate")).changed() {
                self.run_command(
                    "button.setAutoActivate",
                    crate::gui_params::auto_activate(id.0, index, auto),
                );
            }
        });
        // Encore の「テキストサブピクチャを作成」: ハイライトをボタンの文字の形にする（外すと枠）。
        let mut text_subpicture = button.text_subpicture;
        ui.horizontal(|ui| {
            prop_label(ui, "");
            if ui
                .check(&mut text_subpicture, tl!("Create Text Subpicture"))
                .changed()
            {
                let _ = self.run_command(
                    "button.setTextSubpicture",
                    serde_json::json!({ "menu": id.0, "button": index, "on": text_subpicture }),
                );
            }
        });
        // Encore の「ボタンテキストと名前を同期」「リンク先から名前を設定」。
        let mut sync = button.sync_name;
        let mut from_link = button.name_from_link;
        let mut options: Option<serde_json::Value> = None;
        ui.horizontal(|ui| {
            prop_label(ui, "");
            if ui
                .check(&mut sync, tl!("Sync Button Text and Name"))
                .changed()
            {
                options = Some(serde_json::json!({ "syncName": sync }));
            }
        });
        ui.horizontal(|ui| {
            prop_label(ui, "");
            if ui
                .check(&mut from_link, tl!("Set Name from Link"))
                .changed()
            {
                options = Some(serde_json::json!({ "nameFromLink": from_link }));
            }
        });
        if let Some(mut fields) = options
            && let Some(map) = fields.as_object_mut()
        {
            let _ = map.insert("menu".to_owned(), serde_json::Value::from(id.0));
            let _ = map.insert("button".to_owned(), serde_json::Value::from(index));
            let _ = self.run_command("button.setNameOptions", fields);
        }
    }

    /// ボタンのルート（上 / 下 / 左 / 右の行き先）。メニューが自動で決めているときは出さない。
    fn route_rows(&mut self, ui: &mut Ui, id: MenuId, index: usize) {
        let Some(menu) = self.session.project.menu(id) else {
            return;
        };
        if menu.auto_route {
            return;
        }
        let count = menu.buttons.len();
        let names: Vec<String> = menu
            .buttons
            .iter()
            .enumerate()
            .map(|(i, button)| {
                let text = if button.label.trim().is_empty() {
                    button.name.clone()
                } else {
                    button.label.clone()
                };
                format!("{}: {text}", i.saturating_add(1))
            })
            .collect();
        let current = disccraft_menu::button_routes(menu, &self.session.project.settings.routing)
            .get(index)
            .copied()
            .unwrap_or((0, 0, 0, 0));
        let directions = [
            ("up", tl!("Up:"), current.0),
            ("down", tl!("Down:"), current.1),
            ("left", tl!("Left:"), current.2),
            ("right", tl!("Right:"), current.3),
        ];
        let mut change: Option<(&str, u8)> = None;
        for (key, label, value) in directions {
            ui.horizontal(|ui| {
                prop_label(ui, label);
                let text = usize::from(value)
                    .checked_sub(1)
                    .and_then(|i| names.get(i).cloned())
                    .unwrap_or_else(|| tl!("None").to_owned());
                let width = field_width(ui, 0.0);
                let mut choice = crate::select::Choice::new(label, value)
                    .option(0, tl!("None"))
                    .unlisted(text)
                    .width(width);
                for (i, name) in names.iter().enumerate().take(count) {
                    choice.add(
                        u8::try_from(i.saturating_add(1)).unwrap_or(u8::MAX),
                        name.clone(),
                    );
                }
                if let Some(number) = choice.show(ui).picked {
                    change = Some((key, number));
                }
            });
        }
        if let Some((key, number)) = change {
            let _ = self.run_command(
                "button.setRoutes",
                serde_json::json!({ "menu": id.0, "button": index, key: number }),
            );
        }
    }

    /// スライドショー。
    /// スライドショー（Encore の「基本」: 名前、説明、エンドアクション、スライドのデュレーション、全体のデュレーション）。
    fn slideshow_sheet(&mut self, ui: &mut Ui, id: u64) {
        sheet_title(ui, tl!("Slideshow"));
        self.name_row(ui);

        let Some(slideshow) = self.session.project.slideshow(id).cloned() else {
            return;
        };
        self.description_row(ui, "slideshow", id, &slideshow.description);
        // スライドの字幕（字幕を作成）のカラーセット。
        self.color_set_rows(
            ui,
            ("slideshow.setSubtitleColors", "slideshow"),
            id,
            slideshow.subtitle_colors,
        );
        ui.divider();
        let targets = self.kept_link_targets(false);
        let port = Port::EndAction(NodeId::Slideshow(id));
        if let Some(link) = self.link_row(
            ui,
            tl!("End Action:"),
            port,
            &slideshow.end_action,
            &targets,
        ) {
            self.set_slideshow_end_action(id, &link);
        }
        self.slideshow_link_rows(ui, id, &slideshow, &targets);
        let level_mixed = self.differs(|app, other| {
            app.session
                .project
                .slideshow(other)
                .map(|found| found.parental_level)
        });
        if let Some(level) = self.title_parental_level_row(
            ui,
            "slideshow_parental_level",
            (slideshow.parental_level, level_mixed),
        ) {
            let _ = self.run_command(
                "slideshow.setParentalLevel",
                serde_json::json!({ "slideshow": id, "level": level }),
            );
        }
        ui.divider();
        ui.horizontal(|ui| {
            prop_label(ui, "");
            ui.scope(|ui| {
                crate::theme::item_gap_x(ui, crate::theme::TIGHT_GAP);
                self.slide_duration_row(ui, id, "sheet");
            });
        });
        ui.horizontal(|ui| {
            prop_label(ui, "");
            self.manual_advance_row(ui, id);
        });
        ui.divider();
        // Encore の「トランジション」タブ: トランジションとデュレーション。
        ui.horizontal(|ui| {
            prop_label(ui, tl!("Transition:"));
            self.transition_combo(ui, id, "sheet");
        });
        ui.horizontal(|ui| {
            prop_label(ui, tl!("Transition duration:"));
            ui.scope(|ui| {
                ui.set_max_width(FIELD_WIDTH + 8.0);
                self.transition_duration_row(ui, id, "sheet");
            });
        });
        self.show_transition_option_rows(ui, id, &slideshow);
        ui.divider();
        // M6.1272: Encore の「オーディオ」タブ: the audio list, the pick whip and list that add to it, and its check
        // boxes (the slideshow viewer's rows).
        ui.label(tl!("Audio"));
        self.slideshow_audio_rows(ui, id, "sheet");
        ui.divider();

        let rows: [(&str, ItemFact); 2] = [
            (tl!("Slides:"), |app, other| {
                let found = app.session.project.slideshow(other)?;
                Some(found.slides.len().to_string())
            }),
            (tl!("Total duration:"), |app, other| {
                app.session.project.slideshow(other)?;
                let ticks = app.slideshow_ticks(other);
                Some(app.duration_text(ticks_to_seconds(ticks)))
            }),
        ];
        for (label, fact) in rows {
            if let Some(mine) = fact(self, id) {
                let shown = self.told(mine, fact);
                text_row(ui, label, &shown);
            }
        }
    }

    /// M6.1286: the options of the slideshow's transition (those its kind takes; none for slideshows chosen together
    /// whose transitions differ).
    fn show_transition_option_rows(
        &mut self,
        ui: &mut Ui,
        id: u64,
        slideshow: &disccraft_project::Slideshow,
    ) {
        let kind_mixed = self.differs(|app, other| {
            app.session
                .project
                .slideshow(other)
                .map(|found| found.transition)
        });
        if kind_mixed {
            return;
        }
        let mixed = crate::transition_options::Mixed::of(|key| {
            self.differs(|app, other| {
                app.session
                    .project
                    .slideshow(other)
                    .map(|found| key(&found.transition_options))
            })
        });
        let changed = crate::transition_options::rows(
            ui,
            &format!("slideshow {id}"),
            slideshow.transition,
            slideshow.transition_options,
            mixed,
        );
        if let Some((name, value)) = changed {
            let mut params = serde_json::Map::new();
            let _ = params.insert("slideshow".to_owned(), json!(id));
            let _ = params.insert(name.to_owned(), value);
            let _ = self.run_command("slideshow.setTransition", serde_json::Value::Object(params));
        }
    }

    /// The slideshow's override and remote menu, and the operations it prohibits (M6.873; as a timeline's).
    fn slideshow_link_rows(
        &mut self,
        ui: &mut Ui,
        id: u64,
        slideshow: &disccraft_project::Slideshow,
        targets: &[(String, Link)],
    ) {
        let current = slideshow.override_link.clone().unwrap_or(Link::NotSet);
        let mut chosen = None;
        let can_override = self.any_chosen(id, |app, other| {
            app.session
                .project
                .slideshow(other)
                .is_some_and(|found| found.end_action.plays_title())
        });
        let _ = ui
            .add_enabled_ui(can_override, |ui| {
                let port = Port::SlideshowOverride(id);
                chosen = self.link_row(ui, tl!("Override:"), port, &current, targets);
            })
            .response
            .disabled_tip(tl!(
                "Set the end action to a timeline, slideshow or playlist first"
            ));
        if let Some(link) = chosen {
            let _ = self.run_link_command_pub(
                "slideshow.setOverride",
                json!({ "slideshow": id }),
                &link,
            );
        }
        let remote_targets = self.kept_link_targets(true);
        if let Some(link) = self.link_row(
            ui,
            tl!("Remote Menu:"),
            Port::SlideshowMenuRemote(id),
            &slideshow.menu_remote,
            &remote_targets,
        ) {
            let _ = self.run_link_command_pub(
                "slideshow.setMenuRemote",
                json!({ "slideshow": id }),
                &link,
            );
        }
        self.user_ops_row(
            ui,
            crate::user_ops::UserOpsTarget::Slideshow(id),
            &slideshow.prohibited_ops,
        );
    }

    /// スライドのトランジション（そのスライドから次への切り替わり。M6.1283）の行: 種類（スライドショーの設定と一致 /
    /// 各種類）と、独自のときの長さ。M6.1276: for slides chosen together, an empty field where they differ (Encore's).
    /// M6.1286: and the options of its own transition.
    fn slide_transition_rows(
        &mut self,
        ui: &mut Ui,
        id: u64,
        index: usize,
        slideshow: &disccraft_project::Slideshow,
        slide: &disccraft_project::Slide,
    ) {
        use disccraft_project::TransitionKind;
        let own = slide.transition_out;
        let kind_mixed = self.slides_differ(id, |_, other| {
            other.transition_out.map(|transition| transition.kind)
        });
        let mut chosen: Option<Option<TransitionKind>> = None;
        ui.horizontal(|ui| {
            prop_label(ui, tl!("Transition:"));
            let current_text = match own {
                _ if kind_mixed => "",
                Some(transition) => crate::slideshow_view::transition_label(transition.kind),
                None => tl!("Match slideshow setting"),
            };
            chosen = crate::select::Choice::new(
                tl!("Transition:"),
                own.map(|transition| transition.kind),
            )
            .option(None, tl!("Match slideshow setting"))
            .options(
                TransitionKind::ALL
                    .map(|kind| (Some(kind), crate::slideshow_view::transition_label(kind))),
            )
            .unlisted(current_text)
            .mixed(kind_mixed)
            .width(field_width(ui, 0.0).min(200.0))
            .show(ui)
            .picked;
        });
        let current = own.map(|transition| transition.kind);
        match chosen {
            Some(None) if own.is_some() || kind_mixed => {
                let _ = self.run_command(
                    "slideshow.setSlideTransition",
                    json!({"slideshow": id, "slide": index, "kind": serde_json::Value::Null}),
                );
            }
            Some(Some(kind)) if current != Some(kind) || kind_mixed => {
                let _ = self.run_command(
                    "slideshow.setSlideTransition",
                    json!({"slideshow": id, "slide": index, "kind": kind.as_str()}),
                );
            }
            _ => {}
        }
        // 長さ: 独自のトランジションのときだけ変えられる（一致のときはスライドショーの長さを薄く）。
        let length_of = |other: &disccraft_project::Slide| {
            other
                .transition_out
                .map_or(slideshow.transition_duration, |transition| {
                    transition.duration
                })
        };
        let duration = if self.slides_differ(id, |_, other| length_of(other)) {
            String::new()
        } else {
            format_time(length_of(slide), &self.session.project.settings)
        };
        let mut typed = None;
        ui.horizontal(|ui| {
            prop_label(ui, tl!("Transition duration:"));
            ui.add_enabled_ui(own.is_some() && !kind_mixed, |ui| {
                ui.set_max_width(FIELD_WIDTH + 8.0);
                typed = committed_text(
                    ui,
                    &format!("slide_transition_duration_{id}_{index}"),
                    &duration,
                    false,
                )
                .1;
            });
        });
        let typed = typed.and_then(|text| {
            self.show_time_typed(&text, crate::slideshow_view::ShowTime::Transition)
        });
        if let (Some(text), Some(transition)) = (typed, own) {
            let _ = self.run_command(
                "slideshow.setSlideTransition",
                json!({"slideshow": id, "slide": index, "kind": transition.kind.as_str(), "timecode": text}),
            );
        }
        // M6.1286: the options of its own transition (Encore keeps them while it matches the show's, which plays the
        // show's).
        if let Some(transition) = own.filter(|_| !kind_mixed) {
            let mixed = crate::transition_options::Mixed::of(|key| {
                self.slides_differ(id, |_, other| key(&other.transition_options))
            });
            let changed = crate::transition_options::rows(
                ui,
                &format!("slide {id} {index}"),
                transition.kind,
                slide.transition_options,
                mixed,
            );
            if let Some((name, value)) = changed {
                let mut params = serde_json::Map::new();
                let _ = params.insert("slideshow".to_owned(), json!(id));
                let _ = params.insert("slide".to_owned(), json!(index));
                let _ = params.insert("kind".to_owned(), json!(transition.kind.as_str()));
                let _ = params.insert(name.to_owned(), value);
                let _ = self.run_command(
                    "slideshow.setSlideTransition",
                    serde_json::Value::Object(params),
                );
            }
        }
    }

    /// スライドショービューアで選んだ、`id` のスライドショーのスライドの番号。
    fn focused_slide(&self, id: u64) -> Option<usize> {
        let (show, index) = self.slide_focus?;
        let count = self.session.project.slideshow(id)?.slides.len();
        (show == id && index < count).then_some(index)
    }

    /// M6.1276: whether the slides of show `id` chosen together (the combined sheet of [`Self::combined_slides`])
    /// differ in what `value` gives; never for one slide.
    fn slides_differ<T: PartialEq>(
        &self,
        id: u64,
        value: impl Fn(&Self, &disccraft_project::Slide) -> T,
    ) -> bool {
        self.differs(|app, other| {
            let slide = usize::try_from(other)
                .ok()
                .and_then(|index| app.session.project.slideshow(id)?.slides.get(index));
            slide.map(|slide| value(app, slide))
        })
    }

    /// スライド（Encore の「基本」のうち DiscCraft にあるもの: 名前、場所、形式、デュレーション、スライドショーの
    /// 設定と一致、インポイント、アウトポイント）。M6.1276: also for slides chosen together (Encore's, docs/encore-behavior.md
    /// 9.7): a field they differ in is empty (a drop-down too), a check box shows the mixed mark, and what is set goes to
    /// every chosen slide in one step; the location and the in and out points are empty.
    fn slide_sheet(&mut self, ui: &mut Ui, id: u64, index: usize) {
        sheet_title(ui, tl!("Slide"));
        let Some(slideshow) = self.session.project.slideshow(id).cloned() else {
            return;
        };
        let Some(slide) = slideshow.slides.get(index).cloned() else {
            return;
        };
        let combined = self.combined.is_some();
        let settings = self.session.project.settings.clone();
        let asset = self.session.project.assets.get(&slide.asset).cloned();
        let name = if self.slides_differ(id, |app, other| app.session.project.slide_name(other)) {
            String::new()
        } else {
            self.session.project.slide_name(&slide)
        };
        let mut changed_name = None;
        ui.horizontal(|ui| {
            prop_label(ui, tl!("Name:"));
            changed_name = committed_text(ui, &format!("slide_name_{id}_{index}"), &name, false).1;
        });
        if let Some(name) = changed_name {
            let _ = self.run_command(
                "slideshow.setSlideText",
                json!({"slideshow": id, "slide": index, "name": name}),
            );
        }
        let description = if self.slides_differ(id, |_, other| other.description.clone()) {
            String::new()
        } else {
            slide.description.clone()
        };
        let mut changed_description = None;
        ui.horizontal_top(|ui| {
            prop_label(ui, tl!("Description:"));
            changed_description = committed_text(
                ui,
                &format!("slide_description_{id}_{index}"),
                &description,
                true,
            )
            .1;
        });
        if let Some(description) = changed_description {
            let _ = self.run_command(
                "slideshow.setSlideText",
                json!({"slideshow": id, "slide": index, "description": description}),
            );
        }
        ui.divider();
        if let Some(asset) = &asset {
            // Encore's Location is empty for slides chosen together.
            let location = if combined { "" } else { asset.path.as_str() };
            text_row(ui, tl!("Location:"), location);
            let kind_of = |app: &Self, other: &disccraft_project::Slide| {
                app.session
                    .project
                    .assets
                    .get(&other.asset)
                    .map(|found| found.kind)
            };
            let format = if self.slides_differ(id, kind_of) {
                ""
            } else {
                crate::project_panel::asset_kind_label(asset.kind)
            };
            text_row(ui, tl!("Format:"), format);
            ui.divider();
        }

        // デュレーション（タイムコードで入力）と、スライドショーの設定と一致のチェック。
        let duration = if self.slides_differ(id, |_, other| other.duration) {
            String::new()
        } else {
            format_time(slide.duration, &settings)
        };
        let mut typed = None;
        ui.horizontal(|ui| {
            prop_label(ui, tl!("Duration:"));
            let (_, committed) = committed_text(
                ui,
                &format!("slide_duration_{id}_{index}"),
                &duration,
                false,
            );
            typed = committed;
        });
        let typed = typed
            .and_then(|text| self.show_time_typed(&text, crate::slideshow_view::ShowTime::Slide));
        if let Some(text) = typed {
            let _ = self.run_command(
                "slideshow.setSlideDuration",
                json!({"slideshow": id, "slide": index, "timecode": text}),
            );
        }
        let matching =
            |other: &disccraft_project::Slide| other.duration == slideshow.slide_duration;
        let matches = matching(&slide);
        let shown = (!self.slides_differ(id, |_, other| matching(other))).then_some(matches);
        let mut wanted = None;
        ui.horizontal(|ui| {
            prop_label(ui, "");
            wanted = sheet_check(ui, shown, tl!("Match slideshow setting")).1;
        });
        if wanted == Some(true) && (!matches || shown.is_none()) {
            let _ = self.run_command(
                "slideshow.setSlideDuration",
                json!({"slideshow": id, "slide": index, "time": slideshow.slide_duration.0}),
            );
        }
        ui.divider();
        // スケール（Encore と同じ 3 択）。
        let scale_mixed = self.slides_differ(id, |_, other| other.scale);
        let mut chosen_scale = None;
        ui.horizontal(|ui| {
            prop_label(ui, tl!("Scale:"));
            chosen_scale = crate::select::Choice::new(tl!("Scale:"), slide.scale)
                .options(
                    disccraft_project::SlideScale::ALL
                        .map(|scale| (scale, slide_scale_label(scale))),
                )
                .mixed(scale_mixed)
                .width(field_width(ui, 0.0).min(200.0))
                .show(ui)
                .picked;
        });
        if let Some(scale) = chosen_scale.filter(|scale| *scale != slide.scale || scale_mixed) {
            let _ = self.run_command(
                "slideshow.setSlideScale",
                json!({"slideshow": id, "slide": index, "scale": scale.as_str()}),
            );
        }
        ui.divider();
        // 手動で進める（Encore: このスライドは、観る人が次へ進めるまで出したまま）。スライドショー全体が手動なら
        // どのスライドも止まるので、チェックは入ったまま変えられない。
        let whole_show = slideshow.manual_advance;
        let manual = if whole_show {
            Some(true)
        } else {
            (!self.slides_differ(id, |_, other| other.manual_advance))
                .then_some(slide.manual_advance)
        };
        let mut picked_manual = None;
        ui.horizontal(|ui| {
            prop_label(ui, "");
            let _ = ui
                .add_enabled_ui(!whole_show, |ui| {
                    let (response, picked) = sheet_check(ui, manual, tl!("Manual advance"));
                    picked_manual = picked;
                    response
                })
                .inner
                .tip(tl!(
                    "This slide holds until the viewer presses Next or Enter"
                ));
        });
        if let (false, Some(wanted)) = (whole_show, picked_manual) {
            let _ = self.run_command(
                "slideshow.setManualAdvance",
                json!({"slideshow": id, "slide": index, "manual": wanted}),
            );
        }
        // 字幕を作成（Encore: スライドの名前や説明を、そのスライドの間だけ字幕として出す）。
        let subtitle_shown =
            (!self.slides_differ(id, |_, other| other.subtitle)).then_some(slide.subtitle);
        let mut picked_subtitle = None;
        ui.horizontal(|ui| {
            prop_label(ui, "");
            let (response, picked) = sheet_check(ui, subtitle_shown, tl!("Create Subtitle"));
            let _ = response.tip(tl!("Create a subtitle that matches the slide"));
            picked_subtitle = picked;
        });
        if let Some(subtitle) = picked_subtitle {
            let _ = self.run_command(
                "slideshow.setSlideSubtitle",
                json!({"slideshow": id, "slide": index, "on": subtitle}),
            );
        }
        // 次を含む: 名前 / 説明（「字幕を作成」がオンのときだけ選べる）。M6.1276: each sets only its own.
        let subtitled = self.any_chosen(index as u64, |app, other| {
            app.session
                .project
                .slideshow(id)
                .and_then(|show| show.slides.get(usize::try_from(other).ok()?))
                .is_some_and(|other| other.subtitle)
        });
        let with_name = (!self.slides_differ(id, |_, other| other.subtitle_without_name))
            .then_some(!slide.subtitle_without_name);
        let with_description = (!self.slides_differ(id, |_, other| other.subtitle_description))
            .then_some(slide.subtitle_description);
        let mut picked_name = None;
        let mut picked_description = None;
        ui.horizontal(|ui| {
            prop_label(ui, tl!("Include:"));
            ui.add_enabled_ui(subtitled, |ui| {
                picked_name = sheet_check(ui, with_name, tl!("Name")).1;
                picked_description = sheet_check(ui, with_description, tl!("Description")).1;
            });
        });
        if let Some(name) = picked_name {
            let _ = self.run_command(
                "slideshow.setSlideSubtitle",
                json!({"slideshow": id, "slide": index, "name": name}),
            );
        }
        if let Some(description) = picked_description {
            let _ = self.run_command(
                "slideshow.setSlideSubtitle",
                json!({"slideshow": id, "slide": index, "description": description}),
            );
        }
        // ハイライト（Encore: 字幕のカラーグループ）。
        let group_mixed = self.slides_differ(id, |_, other| other.subtitle_group);
        let mut chosen_group = None;
        ui.horizontal(|ui| {
            prop_label(ui, tl!("Highlight:"));
            let group_name = |group: u8| tlf!("Group {n}", n = group.saturating_add(1));
            let width = field_width(ui, 0.0);
            let shown = if group_mixed {
                String::new()
            } else {
                group_name(slide.subtitle_group)
            };
            chosen_group = crate::select::Choice::new(tl!("Highlight:"), slide.subtitle_group)
                .options(
                    (0..disccraft_project::SubtitleColorSet::GROUPS)
                        .map(|group| (group, group_name(group))),
                )
                .unlisted(shown)
                .mixed(group_mixed)
                .enabled(subtitled)
                .width(width)
                .show(ui)
                .picked;
        });
        if let Some(group) =
            chosen_group.filter(|group| *group != slide.subtitle_group || group_mixed)
        {
            let _ = self.run_command(
                "slideshow.setSlideSubtitle",
                json!({"slideshow": id, "slide": index, "group": group.saturating_add(1)}),
            );
        }
        // ストロークと整列（Encore: 字幕の縁取りと、上からの位置。100 % が下）。
        let stroke_mixed = self.slides_differ(id, |_, other| other.subtitle_stroke);
        let align_mixed = self.slides_differ(id, |_, other| other.subtitle_align);
        let mut chosen_stroke = None;
        let mut align = slide.subtitle_align;
        ui.horizontal(|ui| {
            prop_label(ui, tl!("Stroke:"));
            let width = field_width(ui, 0.0);
            chosen_stroke = crate::select::Choice::new(tl!("Stroke:"), slide.subtitle_stroke)
                .options(
                    disccraft_project::SlideStroke::ALL
                        .map(|stroke| (stroke, slide_stroke_label(stroke))),
                )
                .mixed(stroke_mixed)
                .enabled(subtitled)
                .width(width)
                .show(ui)
                .picked;
        });
        let mut align_done = false;
        ui.horizontal(|ui| {
            prop_label(ui, tl!("Vertical Alignment:"));
            ui.add_enabled_ui(subtitled, |ui| {
                let response = ui.add(
                    crate::widgets::Number::new(&mut align)
                        .range(0..=100)
                        .suffix(" %")
                        .blank(align_mixed),
                );
                align_done = response.drag_stopped() || response.lost_focus();
                // The value while it is being dragged or typed.
                let editing = egui::Id::unique(("slide_align_edit", id, index));
                if response.dragged() || response.has_focus() {
                    ui.data_mut(|data| data.insert_temp(editing, align));
                } else if let Some(pending) = ui.data_mut(|data| data.remove_temp::<u8>(editing)) {
                    align = pending;
                    align_done = true;
                }
            });
        });
        if let Some(stroke) =
            chosen_stroke.filter(|stroke| *stroke != slide.subtitle_stroke || stroke_mixed)
        {
            let _ = self.run_command(
                "slideshow.setSlideSubtitle",
                json!({"slideshow": id, "slide": index, "stroke": stroke.as_str()}),
            );
        }
        if align_done && (align != slide.subtitle_align || align_mixed) {
            let _ = self.run_command(
                "slideshow.setSlideSubtitle",
                json!({"slideshow": id, "slide": index, "align": align}),
            );
        }
        ui.divider();
        // トランジション（Encore のスライドの「トランジション」タブ）: このスライドから次への切り替わりの、スライドショー
        // の設定か、このスライドだけのもの。M6.1283: 最後のスライドには切り替わりがない（Encore と同じく、値は残して
        // 薄く出す）。
        let last = index.saturating_add(1) >= slideshow.slides.len();
        let _ = ui.add_enabled_ui(!last, |ui| {
            self.slide_transition_rows(ui, id, index, &slideshow, &slide);
        });
        ui.divider();
        // エフェクト（Encore のスライドの「エフェクト」タブ）: パンとズーム / パン / ズーム。M6.1276: for slides chosen
        // together, the pan and the zoom can be set when all of them have it on (Encore greys them otherwise), and each
        // sets only its own.
        let effect_mixed = self.slides_differ(id, |_, other| other.effect.is_some());
        let effect_shown = (!effect_mixed).then_some(slide.effect.is_some());
        // M6.1280: while it is off, the values it keeps, greyed (as Encore's).
        let effect = slide.pan_zoom();
        let pan_mixed = self.slides_differ(id, |_, other| other.pan_zoom().pan);
        let zoom_mixed = self.slides_differ(id, |_, other| other.pan_zoom().zoom);
        let can_set = effect_shown == Some(true);
        let mut picked_effect = None;
        ui.horizontal(|ui| {
            prop_label(ui, "");
            let (response, picked) = sheet_check(ui, effect_shown, tl!("Pan & Zoom"));
            let _ = response.tip(tl!("The picture moves slowly while the slide is up"));
            picked_effect = picked;
        });
        let mut picked_pan = None;
        ui.horizontal(|ui| {
            prop_label(ui, tl!("Pan:"));
            let width = field_width(ui, 0.0);
            picked_pan = crate::select::Choice::new(tl!("Pan:"), effect.pan)
                .options(
                    disccraft_project::SlidePan::ALL
                        .map(|choice| (choice, slide_pan_label(choice))),
                )
                .mixed(pan_mixed)
                .enabled(can_set)
                .width(width)
                .show(ui)
                .picked;
        });
        let mut picked_zoom = None;
        ui.horizontal(|ui| {
            prop_label(ui, tl!("Zoom:"));
            let width = field_width(ui, 0.0);
            picked_zoom = crate::select::Choice::new(tl!("Zoom:"), effect.zoom)
                .options(
                    disccraft_project::SlideZoom::ALL
                        .map(|choice| (choice, slide_zoom_label(choice))),
                )
                .mixed(zoom_mixed)
                .enabled(can_set)
                .width(width)
                .show(ui)
                .picked;
        });
        if let Some(on) = picked_effect {
            let _ = self.run_command(
                "slideshow.setSlideEffect",
                json!({"slideshow": id, "slide": index, "on": on}),
            );
        } else if can_set {
            if let Some(pan) = picked_pan.filter(|pan| *pan != effect.pan || pan_mixed) {
                let _ = self.run_command(
                    "slideshow.setSlideEffect",
                    json!({"slideshow": id, "slide": index, "pan": pan.as_str()}),
                );
            }
            if let Some(zoom) = picked_zoom.filter(|zoom| *zoom != effect.zoom || zoom_mixed) {
                let _ = self.run_command(
                    "slideshow.setSlideEffect",
                    json!({"slideshow": id, "slide": index, "zoom": zoom.as_str()}),
                );
            }
        }
        ui.divider();
        // M6.874: as the disc plays it (a show fitted to its audio). M6.1276: empty for slides chosen together, as
        // Encore's.
        let lengths = self.slide_ticks(id);
        let in_point = lengths
            .iter()
            .take(index)
            .fold(0_i64, |sum, length| sum.saturating_add(*length));
        let out_point = in_point.saturating_add(lengths.get(index).copied().unwrap_or(0));
        let point = |ticks: i64| {
            if combined {
                String::new()
            } else {
                format_time(disccraft_project::Tick(ticks), &settings)
            }
        };
        text_row(ui, tl!("In point:"), &point(in_point));
        text_row(ui, tl!("Out point:"), &point(out_point));
    }

    /// 再生リスト（Encore のシート: 名前 / タイムライン の一覧（ピックウィップ、▶ の リンクの指定、上へ / 下へ、
    /// 削除）/ エンドアクション。項目はタイムライン・スライドショー・チャプター再生リスト）。
    fn playlist_sheet(&mut self, ui: &mut Ui, id: u64) {
        sheet_title(ui, tl!("Playlist"));
        self.name_row(ui);
        ui.divider();

        let Some(playlist) = self.session.project.playlist(id).cloned() else {
            return;
        };
        // M6.1270: playlists chosen together whose lists differ: an empty list (Encore), to which a title is added at
        // the end of each.
        let items_of = |app: &Self, other: u64| {
            let found = app.session.project.playlist(other)?;
            Some((found.items.clone(), found.item_streams.clone()))
        };
        let mut shown = playlist.clone();
        if self.differs(items_of) {
            shown.items.clear();
            shown.item_streams.clear();
        }
        self.playlist_items_rows(ui, id, &shown);
        ui.divider();

        let targets = self.kept_link_targets(false);
        let port = Port::EndAction(NodeId::Playlist(id));
        let mut chosen = None;
        let has_items = self.any_chosen(id, |app, other| {
            app.session
                .project
                .playlist(other)
                .is_some_and(|found| !found.items.is_empty())
        });
        let _ = ui
            .add_enabled_ui(has_items, |ui| {
                chosen =
                    self.link_row(ui, tl!("End Action:"), port, &playlist.end_action, &targets);
            })
            .response
            .disabled_tip(tl!("Add an item to the playlist first"));
        if let Some(link) = chosen {
            self.set_playlist_end_action(id, &link);
        }
    }

    /// 「タイムライン:」の一覧と、その右の ピックウィップ / ▶ / 上へ / 下へ / 削除。
    fn playlist_items_rows(
        &mut self,
        ui: &mut Ui,
        id: u64,
        playlist: &disccraft_project::Playlist,
    ) {
        let pick = self
            .playlist_item_pick
            .filter(|(list, index)| *list == id && *index < playlist.items.len())
            .map(|(_, index)| index);
        let mut picked = None;
        let mut removed = None;
        let mut act = None;
        ui.horizontal_top(|ui| {
            prop_label(ui, tl!("Timelines:"));
            // M6.1004: the buttons are beside the list, and under it where there is no room for both (squeezed, they
            // showed "…" instead of ▶ ▲ ▼).
            let buttons = crate::theme::button_room(ui, tl!("Remove"));
            let beside = field_width(ui, buttons) > MIN_LIST;
            let list = field_width(ui, if beside { buttons } else { LIST_FRAME });
            let entries = playlist.items.len();
            ui.vertical(|ui| {
            let frame = egui::Frame::group(ui.style()).inner_margin(crate::theme::TIGHT_GAP);
            frame.show(ui, |ui| {
                ui.set_width(list);
                ui.set_min_height(120.0);
                egui::ScrollArea::vertical()
                    .id_salt(("playlist_items", id))
                    .max_height(160.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.vertical(|ui| {
                        if playlist.items.is_empty() {
                            ui.weak(tl!("Drag timelines, slideshows or chapter playlists here, or use ▶."));
                        }
                        for (index, item) in playlist.items.iter().enumerate() {
                            let name = playlist_item_label(&self.session.project, *item);
                            let text = format!("{} {name}", index.saturating_add(1));
                            let mut response = ui.list_row(pick == Some(index), text);
                            // M6.1304: as in Encore's list, no audio and subtitle numbers on the row ("a:Chapter 1",
                            // docs/encore-behavior.md 9.46); the pointer over it names them ("A2, S3", M6.1262).
                            let streams = streams_marks(playlist.item_streams_of(index));
                            if !streams.is_empty() {
                                response = response.tip(streams);
                            }
                            if response.clicked() {
                                picked = Some(index);
                            }
                            if response.double_clicked() {
                                removed = Some(index);
                            }
                        }
                        });
                    });
            });
            if !beside {
                wrapped_rest(ui, |ui| act = self.playlist_buttons(ui, id, (pick, entries)));
            }
            });
            if beside {
                ui.vertical(|ui| {
                    crate::theme::item_gap_y(ui, crate::theme::TIGHT_GAP);
                    act = self.playlist_buttons(ui, id, (pick, entries));
                });
            }
        });
        match act {
            Some(PlaylistAct::Add(item)) => self.add_playlist_entry(id, item),
            Some(PlaylistAct::Move(from, to)) => self.move_playlist_item(id, from, to),
            Some(PlaylistAct::Remove) => removed = pick,
            None => {}
        }
        if let Some(index) = picked {
            self.playlist_item_pick = Some((id, index));
        }
        if let Some(index) = removed {
            self.remove_playlist_item(id, index);
        }
    }

    /// The buttons of the playlist's list (pick whip, ▶, ▲, ▼, Remove), with the picked entry and how many there are.
    fn playlist_buttons(
        &mut self,
        ui: &mut Ui,
        id: u64,
        (pick, entries): (Option<usize>, usize),
    ) -> Option<PlaylistAct> {
        let mut act = None;
        self.pick_whip(ui, Port::PlaylistItems(id));
        let name = tl!("Add an item or remove the selected one");
        crate::widgets::symbol_menu(ui, "▶", name, |ui| {
            crate::widgets::submenu(ui, tl!("Specify Link"), |ui| {
                // M6.1274: a timeline opens onto its chapters and a chapter playlist onto its entries, as a link
                // field's ▶ does: an item can play from one, as in Encore.
                for (name, items) in playlist_candidates(&self.session.project) {
                    if let [(_, item)] = items.as_slice() {
                        if ui.menu_item(name).clicked() {
                            act = Some(PlaylistAct::Add(*item));
                        }
                        continue;
                    }
                    let _ = sub_menu(ui, name, false, |ui| {
                        for (text, item) in &items {
                            if ui.menu_item(text.as_str()).clicked() {
                                act = Some(PlaylistAct::Add(*item));
                            }
                        }
                    });
                }
            });
            if ui
                .menu_item_enabled(pick.is_some(), tl!("Delete"))
                .clicked()
            {
                act = Some(PlaylistAct::Remove);
            }
            ui.divider();
            // M6.1262: Encore's Specify Link… of a playlist adds an item in the dialog, with the audio and subtitle it
            // selects before it plays.
            if ui.menu_item(tl!("Specify Link…")).clicked() {
                self.open_link_dialog_for(Port::PlaylistItems(id), &Link::NotSet);
            }
        });
        let up = pick.filter(|index| *index > 0);
        let down = pick.filter(|index| index.saturating_add(1) < entries);
        if ui
            .add_enabled(up.is_some(), crate::widgets::button("▲"))
            .named(tl!("Up"), (up.is_some(), false))
            .tip(tl!("Up"))
            .clicked()
            && let Some(index) = up
        {
            act = Some(PlaylistAct::Move(index, index.saturating_sub(1)));
        }
        if ui
            .add_enabled(down.is_some(), crate::widgets::button("▼"))
            .named(tl!("Down"), (down.is_some(), false))
            .tip(tl!("Down"))
            .clicked()
            && let Some(index) = down
        {
            act = Some(PlaylistAct::Move(index, index.saturating_add(1)));
        }
        if ui
            .add_enabled(pick.is_some(), crate::widgets::button(tl!("Remove")))
            .tip(tl!("Remove the selected entry (or double-click it)"))
            .clicked()
        {
            act = Some(PlaylistAct::Remove);
        }
        act
    }

    /// チャプター再生リスト（Encore のシート: 名前 / 説明 / エンドアクション / 上書き / カラーセット / ユーザー操作 /
    /// 縦横比 / エンコード後のサイズ / デュレーション / オーディオトラック / 字幕トラック。カラーセットはない）。
    fn chapter_playlist_sheet(&mut self, ui: &mut Ui, id: u64) {
        sheet_title(ui, tl!("Chapter Playlist"));
        self.name_row(ui);

        let Some(playlist) = self.session.project.chapter_playlist(id).cloned() else {
            return;
        };
        self.description_row(ui, "chapterPlaylist", id, &playlist.description);
        ui.divider();
        let targets = self.kept_link_targets(false);
        let port = Port::EndAction(NodeId::ChapterPlaylist(id));
        if let Some(link) =
            self.link_row(ui, tl!("End Action:"), port, &playlist.end_action, &targets)
        {
            self.set_chapter_playlist_end_action(id, &link);
        }
        let level_mixed = self.differs(|app, other| {
            app.session
                .project
                .chapter_playlist(other)
                .map(|found| found.parental_level)
        });
        if let Some(level) = self.title_parental_level_row(
            ui,
            "chapter_playlist_parental_level",
            (playlist.parental_level, level_mixed),
        ) {
            let _ = self.run_command(
                "chapterplaylist.setParentalLevel",
                serde_json::json!({ "chapterPlaylist": id, "level": level }),
            );
        }
        let can_override = self.any_chosen(id, |app, other| {
            app.session
                .project
                .chapter_playlist(other)
                .is_some_and(|found| found.end_action.plays_title())
        });
        let current = playlist.override_link.clone().unwrap_or(Link::NotSet);
        let mut chosen = None;
        let _ = ui
            .add_enabled_ui(can_override, |ui| {
                chosen = self.link_row(
                    ui,
                    tl!("Override:"),
                    Port::ChapterPlaylistOverride(id),
                    &current,
                    &targets,
                );
            })
            .response
            .disabled_tip(tl!(
                "Set the end action to a timeline, slideshow or playlist first"
            ));
        if let Some(link) = chosen {
            let _ = self.run_link_command_pub(
                "chapterplaylist.setOverride",
                serde_json::json!({ "chapterPlaylist": id }),
                &link,
            );
        }
        ui.divider();
        ui.horizontal(|ui| {
            prop_label(ui, tl!("Playback:"));
            self.playback_order_combo(ui, id, playlist.order, "sheet");
        });
        self.user_ops_row(
            ui,
            crate::user_ops::UserOpsTarget::ChapterPlaylist(id),
            &playlist.prohibited_ops,
        );
        ui.divider();

        // Each row as the chapter playlist `other` has it (none: it has no such row); M6.1270: -- in a combined sheet
        // when they differ.
        let rows: [(&str, ItemFact); 6] = [
            (tl!("Aspect ratio:"), |app, other| {
                app.session.project.chapter_playlist(other)?;
                Some(
                    match master_of(app, other) {
                        Some(timeline) if shown_wide(&app.session.project, timeline) => "16:9",
                        Some(_) => "4:3",
                        None => "--",
                    }
                    .to_owned(),
                )
            }),
            (tl!("Master timeline:"), |app, other| {
                app.session.project.chapter_playlist(other)?;
                Some(master_of(app, other).map_or_else(
                    || tl!("(missing)").to_owned(),
                    |timeline| timeline.name.clone(),
                ))
            }),
            (tl!("Entries:"), |app, other| {
                let found = app.session.project.chapter_playlist(other)?;
                Some(found.chapters.len().to_string())
            }),
            (tl!("Duration:"), |app, other| {
                let seconds = app.chapter_playlist_seconds(other)?;
                // (M6.1406: in its master timeline's title's frames.)
                let master = app.session.project.chapter_playlist(other)?.timeline;
                Some(app.timeline_seconds_text(master, seconds))
            }),
            (tl!("Audio tracks:"), |app, other| {
                Some(master_of(app, other)?.audio.len().max(1).to_string())
            }),
            (tl!("Subtitle tracks:"), |app, other| {
                Some(master_of(app, other)?.subtitles.len().to_string())
            }),
        ];
        for (label, fact) in rows {
            if let Some(mine) = fact(self, id) {
                let shown = self.told(mine, fact);
                text_row(ui, label, &shown);
            }
        }
    }

    /// EffectCraft のプロジェクトのアセット: どのコンポジションを使うか（プロジェクトでアクティブなものか、名前で選ぶ）。
    /// コンポジションの一覧はアセットごとに 1 回だけ読む。
    fn composition_row(&mut self, ui: &mut Ui, id: AssetId, asset: &disccraft_project::Asset) {
        if !std::path::Path::new(&asset.path)
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("ecproj"))
        {
            return;
        }
        let list_id = egui::Id::unique(("asset_compositions", id.0));
        let listed = ui.data(|data| data.get_temp::<(Vec<String>, Option<String>)>(list_id));
        let (names, active) = match listed {
            Some(listed) => listed,
            None => {
                let value = self.run_query("asset.compositions", json!({ "asset": id.0 }));
                let names: Vec<String> = value
                    .as_ref()
                    .and_then(|value| value.get("compositions"))
                    .and_then(serde_json::Value::as_array)
                    .map(|list| {
                        list.iter()
                            .filter_map(|name| name.as_str().map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default();
                let active = value
                    .as_ref()
                    .and_then(|value| value.get("active"))
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned);
                let listed = (names, active);
                ui.data_mut(|data| data.insert_temp(list_id, listed.clone()));
                listed
            }
        };
        let active_label = match &active {
            Some(name) => tlf!("Active in the Project ({name})", name = name),
            None => tl!("Active in the Project").to_owned(),
        };
        let mut chosen: Option<Option<String>> = None;
        ui.horizontal(|ui| {
            prop_label(ui, tl!("Composition:"));
            // A composition the file no longer has still shows by its name.
            let shown = asset
                .composition
                .clone()
                .unwrap_or_else(|| active_label.clone());
            chosen = crate::select::Choice::new(tl!("Composition:"), asset.composition.clone())
                .option(None, active_label.clone())
                .options(names.iter().map(|name| (Some(name.clone()), name.clone())))
                .unlisted(shown)
                .width(field_width(ui, 0.0).min(220.0))
                .show(ui)
                .picked;
        });
        if let Some(composition) = chosen.filter(|chosen| *chosen != asset.composition) {
            let done = self.run_command(
                "asset.setComposition",
                json!({ "asset": id.0, "composition": composition }),
            );
            if done.is_some() {
                // Another composition: its pictures and length are read again.
                self.forget_pictures(Some(id));
            }
        }
        ui.divider();
    }

    /// カラーセットの欄（タイムラインとスライドショーで共通）: 3 つのグループの文字とストロークの色と不透明度。色を
    /// 選んでいる間は手元に持ち、選び終えたら 1 回のコマンド（`command` に `{owner: id, groups}`）にする。
    /// M6.1320: Timeline Default を選んでいるときの色はプロジェクトの Timeline Default のもので、変えるとそれを使う
    /// タイムラインとスライドショーのすべてが変わる（Encore と同じ。`"timelineDefault": true`）。
    fn color_set_rows(
        &mut self,
        ui: &mut Ui,
        (command, owner): (&'static str, &'static str),
        id: u64,
        own: Option<disccraft_project::SubtitleColorSet>,
    ) {
        ui.divider();
        // カラーセット: 初期設定、プロジェクトの名前付きのセット（Encore のダイアログの一覧）、またはその場の色。
        let current = self.session.project.subtitle_colors_or_default(own);
        let named: Vec<(String, disccraft_project::SubtitleColorSet)> = self
            .session
            .project
            .subtitle_color_sets
            .iter()
            .map(|(name, set)| (name.clone(), *set))
            .collect();
        // M6.1382: the named set it is on, which it shares (as in Encore); a copy of one's colours is Custom.
        let holder = match owner {
            "slideshow" => disccraft_project::SubtitleSetHolder::Slideshow(id),
            _ => disccraft_project::SubtitleSetHolder::Timeline(TimelineId(id)),
        };
        let matching = self
            .session
            .project
            .named_subtitle_set_of(holder)
            .map(str::to_owned);
        let shown = match (&matching, own) {
            (Some(name), _) => name.clone(),
            (None, Some(_)) => tl!("Custom").to_owned(),
            (None, None) => tl!("Timeline Default").to_owned(),
        };
        // M6.1270: items chosen together whose sets differ: an empty field, and any set picked goes to all.
        let mixed = self.differs(|app, other| {
            let project = &app.session.project;
            match owner {
                "slideshow" => project.slideshow(other).map(|found| {
                    (
                        found.named_subtitle_set().map(str::to_owned),
                        found.subtitle_colors,
                    )
                }),
                _ => project.timeline(TimelineId(other)).map(|found| {
                    (
                        found.named_subtitle_set().map(str::to_owned),
                        found.subtitle_colors,
                    )
                }),
            }
        });
        let mut pick: Option<Option<String>> = None;
        ui.horizontal(|ui| {
            prop_label(ui, tl!("Color Set:"));
            // The timeline's default, a named set, or (unlisted) a set of its own: Custom.
            let current = if own.is_none() {
                Some(None)
            } else {
                matching.clone().map(Some)
            };
            let width = field_width(ui, 0.0);
            pick = crate::select::Choice::new(tl!("Color Set:"), current)
                .option(Some(None), tl!("Timeline Default"))
                .options(
                    named
                        .iter()
                        .map(|(name, _)| (Some(Some(name.clone())), name.clone())),
                )
                .unlisted(if mixed { String::new() } else { shown.clone() })
                .mixed(mixed)
                .width(width)
                .show(ui)
                .picked
                .flatten();
        });
        match pick {
            Some(None) if own.is_some() || mixed => {
                let _ = self.run_command(command, json!({ owner: id, "groups": null }));
            }
            Some(Some(name)) if mixed || matching.as_ref() != Some(&name) => {
                let _ = self.run_command("colorset.apply", json!({ owner: id, "name": name }));
            }
            _ => {}
        }
        // M6.1272: the rows below are DiscCraft's (Encore has them in its Color Set dialog), for one item's colours:
        // the combined sheet has the drop-down alone, as Encore's sheet.
        if self.combined.is_some() {
            return;
        }
        // 新規（今の色に名前を付けてプロジェクトに持つ）と 削除。M6.1562: 新規 は Encore と同じく「新しいカラーセット」の
        // ダイアログで名前を聞く（初めは「‹今のセット› のコピー」）。それまではここに名前の欄があった。
        let (mut save, mut delete) = (false, false);
        ui.horizontal(|ui| {
            prop_label(ui, "");
            save = ui.push_button(tl!("New…")).clicked();
            delete = ui
                .add_enabled(matching.is_some(), crate::widgets::button(tl!("Delete")))
                .clicked();
        });
        if save {
            self.ask_new_color_set(
                crate::color_set_dialog::NewSetOf::Subtitles { owner, id },
                &shown,
                None,
            );
        } else if delete && let Some(name) = &matching {
            // M6.1374: as in Encore, after its question (Yes / No).
            self.pending_set_removal = Some(crate::confirm::PendingSetRemoval {
                command: "colorset.delete",
                name: name.clone(),
            });
        }
        let pending_id = egui::Id::unique(("subtitle_colors_edit", command, id));
        let mut edit = ui
            .data(|data| data.get_temp::<disccraft_project::SubtitleColorSet>(pending_id))
            .unwrap_or(current);
        for (index, group) in edit.groups.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                prop_label(ui, &tlf!("Group {n}", n = index.saturating_add(1)));
                // M6.1004: a color that has no room in the row goes to the next line (the third was out of sight).
                wrapped_rest(ui, |ui| {
                    crate::theme::item_gap_x(ui, COLOR_GAP);
                    for color in [&mut group.fill, &mut group.stroke] {
                        room_for_color(ui);
                        let _ = ui.color_well_u8(tl!("Color:"), &mut color.rgb);
                        let _ = ui.add(
                            crate::widgets::Number::new(&mut color.opacity)
                                .range(0..=100)
                                .suffix(" %"),
                        );
                    }
                    // アンチエイリアスの色: 自分の色を持つときだけ変えられる（持たないときは塗りとストロークの中間）。
                    // その前に Encore の「塗りおよびストロークからアンチエイリアスカラーを作成」: M6.1329、Encore と同じく
                    // グループごと（名前はヒントに。行を増やすと 3 つ目のグループがシートの外に出る）。外すと今の中間の色から
                    // 変えられる。
                    room_for_color(ui);
                    let mut derived = group.antialias.is_none();
                    let made = tl!("Create anti-alias color from fill and stroke");
                    let check = ui.check(&mut derived, "");
                    let enabled = check.enabled();
                    // Named for a screen reader as the text beside it would name it.
                    check.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, derived, made)
                    });
                    if check.tip(made).changed() {
                        group.antialias = (!derived).then(|| group.antialias_color());
                    }
                    let mut antialias = group.antialias_color();
                    ui.add_enabled_ui(group.antialias.is_some(), |ui| {
                        let _ = ui.color_well_u8(tl!("Color:"), &mut antialias.rgb);
                        let _ = ui.add(
                            crate::widgets::Number::new(&mut antialias.opacity)
                                .range(0..=100)
                                .suffix(" %"),
                        );
                    });
                    if group.antialias.is_some() {
                        group.antialias = Some(antialias);
                    }
                });
            })
            .response
            .tip(tl!("Fill, stroke and anti-alias colors with their opacity"));
        }
        // M6.1453: while a field is typed in, not while anything has the keyboard: after a colour was picked, its
        // colour well kept the keyboard, and the edit waited until a later gesture took it away (it was not saved).
        let busy = egui::Popup::is_any_open(ui.ctx())
            || ui.input(|input| input.pointer.any_down())
            || crate::widgets::typing_in_a_field(ui.ctx());
        if edit == current {
            ui.data_mut(|data| data.remove::<disccraft_project::SubtitleColorSet>(pending_id));
        } else if busy {
            ui.data_mut(|data| data.insert_temp(pending_id, edit));
        } else {
            ui.data_mut(|data| data.remove::<disccraft_project::SubtitleColorSet>(pending_id));
            let groups: Vec<serde_json::Value> = edit
                .groups
                .iter()
                .map(|group| {
                    let mut entry = json!({
                        "fill": group.fill.rgb,
                        "fillOpacity": group.fill.opacity,
                        "stroke": group.stroke.rgb,
                        "strokeOpacity": group.stroke.opacity,
                    });
                    // A set with its own anti-alias colour (from a file or a command) keeps it.
                    if let (Some(color), Some(map)) = (group.antialias, entry.as_object_mut()) {
                        let _ = map.insert("antialias".to_owned(), json!(color.rgb));
                        let _ = map.insert("antialiasOpacity".to_owned(), json!(color.opacity));
                    }
                    entry
                })
                .collect();
            // M6.1320: on the Timeline Default, the project's (every timeline and slideshow on it changes).
            let _ = self.run_command(
                command,
                json!({ owner: id, "groups": groups, "timelineDefault": own.is_none() }),
            );
        }
        // 書き出し / 読み込み（Encore のカラーセットのダイアログのボタン）と、初期設定に戻す。M6.1329: ファイルは
        // メニューと同じ Encore の .cs（読み込みは前の .dccolors も）。書き出しの名前は選んでいるセットの名前。
        ui.horizontal(|ui| {
            prop_label(ui, "");
            if ui.push_button(tl!("Export…")).clicked() {
                let name = match (&matching, own) {
                    (Some(name), _) => name.clone(),
                    (None, None) => tl!("Timeline Default").to_owned(),
                    (None, Some(_)) => String::new(),
                };
                let file = if name.trim().is_empty() {
                    "colors.cs".to_owned()
                } else {
                    format!("{}.cs", disccraft_project::file_stem_for(&name, "colors"))
                };
                crate::file_dialogs::ask(
                    craft_dialogs::FileDialog::save()
                        .filter(tl!("Color Set Files"), &["cs"])
                        .file_name(file),
                    crate::file_dialogs::Then::SubtitleColors {
                        owner,
                        id,
                        export: Some(name),
                    },
                );
            }
            if ui.push_button(tl!("Import…")).clicked() {
                crate::file_dialogs::ask(
                    craft_dialogs::FileDialog::open()
                        .filter(tl!("Color Set Files"), &["cs", "dccolors"]),
                    crate::file_dialogs::Then::SubtitleColors {
                        owner,
                        id,
                        export: None,
                    },
                );
            }
            if own.is_some() && ui.push_button(tl!("Reset to Default")).clicked() {
                let _ = self.run_command(command, json!({ owner: id, "groups": null }));
            }
        });
    }

    /// Exports (`export`, with the name the file gives the set) or imports the subtitle colour set of `owner` `id` to
    /// or from the file chosen. M6.1329: as in Encore (and its Menu Color Set dialog, M6.1318), an imported set joins
    /// the project's named sets under the file's name; when a set has that name already, the colours are the timeline's
    /// own, and M6.1562: New Color Set asks for a name, at first "Copy of" the file's, under Encore's message.
    pub(crate) fn subtitle_colors_file(
        &mut self,
        (owner, id): (&'static str, u64),
        export: Option<String>,
        path: &std::path::Path,
    ) {
        if let Some(name) = export {
            if self
                .run_query(
                    "colorset.export",
                    json!({ owner: id, "path": path.to_string_lossy(), "name": name }),
                )
                .is_some()
            {
                self.status = tlf!("Exported: {path}", path = path.display());
            }
            return;
        }
        let Some(read) = self.run_command(
            "colorset.import",
            // (M6.1570: a set named as the list shows the default by could not be told from it: New refuses it too.)
            json!({
                owner: id,
                "path": path.to_string_lossy(),
                "reserved": [tl!("Timeline Default")],
            }),
        ) else {
            return;
        };
        let name = read
            .get("name")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        let taken = read.get("taken").and_then(serde_json::Value::as_bool) == Some(true);
        if taken {
            let notice = crate::color_set_dialog::taken_notice(name);
            self.ask_new_color_set(
                crate::color_set_dialog::NewSetOf::Subtitles { owner, id },
                name,
                Some(notice),
            );
        }
    }

    /// タイムラインビューアで選んだ字幕（`id` のタイムラインの、字幕トラックと字幕の番号）。
    fn focused_cue(&self, id: TimelineId) -> Option<(usize, usize)> {
        let (timeline, track, cue) = self.cue_focus?;
        (timeline == id).then_some((track, cue))
    }

    /// 説明の行（Encore のプロパティの「説明」。フォーカスが外れたときに確定）。
    fn description_row(&mut self, ui: &mut Ui, kind: &str, id: u64, current: &str) {
        // M6.1270, M6.1272: Encore's text in a combined sheet whose items' descriptions differ (left as it is, it
        // changes none of them).
        let current =
            if self.differs(|app, other| description_of(&app.session.project, kind, other)) {
                tl!("<< Multiple Values >>")
            } else {
                current
            };
        let mut changed = None;
        ui.horizontal_top(|ui| {
            prop_label(ui, tl!("Description:"));
            changed = committed_text(ui, &format!("{kind}_description"), current, true).1;
        });
        if let Some(description) = changed {
            let _ = self.run_command(
                "project.setDescription",
                serde_json::json!({ "kind": kind, "id": id, "description": description }),
            );
        }
    }

    /// 名前の行（Enter で確定。名前の変更 Alt+Ctrl+R でここにフォーカスが来る）。
    fn name_row(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            prop_label(ui, tl!("Name:"));
            self.rename_field(ui);
        });
    }

    /// リンクの行: ラベル、ピックウィップ、選択欄。選ばれたリンクを返す。
    /// A title's own parental level (M6.363): the disc's, none, or 1 to 8. The new choice when it changes.
    fn title_parental_level_row(
        &mut self,
        ui: &mut Ui,
        id_source: &str,
        (current, mixed): (Option<u8>, bool),
    ) -> Option<Option<u8>> {
        let disc = self.session.project.settings.parental_level;
        let name = |level: Option<u8>| match level {
            None if (1..=8).contains(&disc) => tlf!("Disc's ({level})", level = disc),
            None => tl!("Disc's (none)").to_owned(),
            Some(0) => tl!("None").to_owned(),
            Some(level) => level.to_string(),
        };
        let mut chosen = None;
        let _ = ui
            .horizontal(|ui| {
                prop_label(ui, tl!("Parental level:"));
                let width = field_width(ui, 0.0);
                if let Some(choice) = crate::select::Choice::new(tl!("Parental level:"), current).id_source(id_source)
                    .options(
                        [None, Some(0)]
                            .into_iter()
                            .chain((1..=8).map(Some))
                            .map(|choice| (choice, name(choice))),
                    )
                    .unlisted(if mixed { String::new() } else { name(current) })
                    .mixed(mixed)
                    .width(width)
                    .show(ui)
                    .picked
                {
                    chosen = Some(choice);
                }
            })
            .response
            .tip(
                if self.session.project.settings.kind == disccraft_project::DiscKind::BluRay {
                    // M6.543: a Blu-ray asks the player's age setting.
                    tl!(
                        "A Blu-ray player whose parental age is below the level's does not play the title (levels 1 to 8: all ages, 6, 10, 13, 15, 17, 18 and 21)"
                    )
                } else {
                    tl!("A player set to a lower level asks for its password before the title plays")
                },
            );
        chosen
    }

    /// Why asset `id`'s video is converted for the project's Blu-ray (HD formats), read once per asset and format.
    fn bd_mismatch(
        &mut self,
        id: AssetId,
        asset: &disccraft_project::Asset,
    ) -> Option<disccraft_build::BdMismatch> {
        // (M6.1321: or the HD format an SD Blu-ray keeps it in.)
        let video = crate::title_formats::asset_bd_video(&self.session.project, id);
        let format = disccraft_build::BdVideoFormat::of_video(video)?;
        if let Some(known) = self.bd_mismatch_cache.get(&(id.0, video)) {
            return *known;
        }
        let found = disccraft_build::bd_mismatch(&asset.media_file(), format);
        let _ = self.bd_mismatch_cache.insert((id.0, video), found);
        found
    }

    fn link_row(
        &mut self,
        ui: &mut Ui,
        label: &str,
        port: Port,
        current: &Link,
        targets: &[(String, Link)],
    ) -> Option<Link> {
        let mut selected = None;
        let mut current_label = if port == Port::MainTimeline {
            main_timeline_label(&self.session.project, current)
        } else {
            link_label(&self.session.project, current)
        };
        // Encore: a field whose link selects tracks also names them (「ntsc:チャプター 1; A2, S1」): the First Play's
        // (the disc's Set Audio / Set Subtitle), an end action's and an override's (M6.1256), the Title button's and a
        // Menu Remote's (M6.1262). A button's have their own rows below its link.
        if *current != Link::NotSet
            && !matches!(port, Port::Button { .. })
            && let Some(streams) = crate::flowchart::port_streams(&self.session.project, &port)
        {
            current_label.push_str(&streams_suffix(streams));
        }
        // M6.1270: a combined sheet's field whose items link to different places reads << n Values >>, and any link
        // picked in it goes to all of them.
        let differing = self.differing_link(&port);
        if let Some(text) = &differing {
            current_label.clone_from(text);
        }
        // M6.1411: the field has all the targets once it is used, until they change; else the one it shows (the Disc
        // sheet's First Play has every chapter of the project).
        let use_key = ui.scope_id().with(("link_row_use", format!("{port:?}")));
        let targets_now = (
            self.session.document(),
            self.session.revision,
            crate::i18n::current(),
        );
        let used = crate::select::in_use(ui, use_key, &targets_now);
        ui.horizontal(|ui| {
            prop_label(ui, label);
            self.pick_whip(ui, port);
            // The targets under a heading for each kind; a long list has the list's filter field (M6.519).
            let mut choice = crate::select::Choice::new(label, current.clone())
                .id_source(("link_row", format!("{port:?}")))
                .unlisted(current_label.clone())
                .mixed(differing.is_some())
                .width(field_width(ui, LINK_BUTTON));
            if targets.len() > LINK_FILTER_FROM {
                choice = choice.searchable();
            }
            if !used {
                // (One of them when the link is none of them, so that the field is drawn as with all: it shows the
                // link's own name then.)
                let shown = targets
                    .iter()
                    .find(|(_, link)| link == current)
                    .or_else(|| targets.first());
                if let Some((name, link)) = shown {
                    let mut entry = craft_ui::contract::Entry::new(link.clone(), name.clone());
                    if link == current && differing.is_none() {
                        entry = entry.closed_label(current_label.clone());
                    }
                    if link != current
                        && let Some(why) = link_not_for(&port, link)
                    {
                        entry = entry.enabled(false).disabled_reason(why);
                    }
                    choice.add_entry(entry);
                }
                #[cfg(test)]
                OFFERED.with(|offered| offered.set(offered.get() + u64::from(shown.is_some())));
            }
            let mut group = None;
            for (name, link) in targets.iter().filter(|_| used) {
                #[cfg(test)]
                OFFERED.with(|offered| offered.set(offered.get() + 1));
                let heading = link_group(link);
                if let Some(text) = heading
                    && heading != group
                {
                    choice.add_entry(craft_ui::contract::Entry::heading(crate::i18n::t(text)));
                }
                group = heading;
                let mut entry = craft_ui::contract::Entry::new(link.clone(), name.clone());
                if link == current && differing.is_none() {
                    // The field names the link's streams too.
                    entry = entry.closed_label(current_label.clone());
                }
                // M6.1567: shown grey, with why (the disc's fields' Last menu); but the link the field has (from a
                // project made before) stays as it was, so that the field shows it.
                if link != current
                    && let Some(why) = link_not_for(&port, link)
                {
                    entry = entry.enabled(false).disabled_reason(why);
                }
                choice.add_entry(entry);
            }
            let field = choice.show(ui);
            crate::select::note_use(ui, use_key, &targets_now, used, &field.response);
            if field.picked.is_some() {
                selected = field.picked;
            }
            crate::pickwhip::mark_link_source(ui, port, field.response.rect);
            // Encore のリンクの欄の ▶: コピー / 貼り付け / 削除、項目ごとのサブメニュー（メニューのボタン、
            // タイムラインのチャプター）、前のメニューに戻る / 停止。
            crate::widgets::symbol_menu(ui, "▶", tl!("Link"), |ui| {
                let pick = match port {
                    Port::TitleButton => Pick::TitleButton,
                    Port::MainTimeline => Pick::Whole,
                    _ => Pick::Targets,
                };
                if let Some(link) = self.link_menu(ui, current, targets, &port, pick) {
                    selected = Some(link);
                }
                ui.divider();
                // Encore の ▶ の最後の「リンクの指定…」: この欄のためのダイアログ。
                if ui.menu_item(tl!("Specify Link…")).clicked() {
                    self.open_link_dialog_for(port, current);
                }
            });
        });
        selected
    }

    /// The ▶ menu of the link field `port`, which "Link Back to Here" comes back to ([`link_back_here`]). `pick`: what it
    /// takes of a timeline's chapters and a chapter playlist's entries ([`Pick`]). Returns the chosen link. (M6.1567: what
    /// the field does not take, [`link_not_for`], is grey, with why, and is not pasted.)
    pub(crate) fn link_menu(
        &mut self,
        ui: &mut Ui,
        current: &Link,
        targets: &[(String, Link)],
        port: &Port,
        pick: Pick,
    ) -> Option<Link> {
        let mut chosen = None;
        let here = link_back_here(port);
        let allowed = |link: &Link| {
            targets.iter().any(|(_, target)| target == link) && link_not_for(port, link).is_none()
        };
        // Encore's ▶ starts with Cut: the link goes to the clipboard and the field is not set.
        if ui
            .menu_item_enabled(
                *current != Link::NotSet && allowed(&Link::NotSet),
                tl!("Cut"),
            )
            .clicked()
        {
            self.link_clipboard = Some(current.clone());
            chosen = Some(Link::NotSet);
        }
        if ui
            .menu_item_enabled(*current != Link::NotSet, tl!("Copy"))
            .clicked()
        {
            self.link_clipboard = Some(current.clone());
        }
        let paste = self.link_clipboard.clone().filter(|link| allowed(link));
        if ui
            .menu_item_enabled(paste.is_some(), tl!("Paste"))
            .clicked()
        {
            chosen = paste;
        }
        if ui
            .menu_item_enabled(
                *current != Link::NotSet && allowed(&Link::NotSet),
                tl!("Delete"),
            )
            .clicked()
        {
            chosen = Some(Link::NotSet);
        }
        ui.divider();

        let project = self.session.project.clone();
        // メニュー: 初期設定のボタンと、ボタンごと。
        // Encore と同じく、後のページはそのメニューの下に「ページ N ▸」。
        // M6.519: the item the field links to now is marked, and so is the menu or timeline it is in.
        let page_items = |ui: &mut Ui, id: MenuId, menu: &disccraft_project::Menu| {
            let mut picked = None;
            let whole = Link::Menu { id, button: None };
            if ui.menu_check(*current == whole, tl!("Default")).clicked() {
                picked = Some(whole);
            }
            for (index, button) in menu.buttons.iter().enumerate() {
                let Ok(number) = u32::try_from(index) else {
                    continue;
                };
                let text = if button.label.trim().is_empty() {
                    tlf!("Button {n}", n = index.saturating_add(1))
                } else {
                    button.label.clone()
                };
                let link = Link::Menu {
                    id,
                    button: Some(number),
                };
                if ui.menu_check(*current == link, text).clicked() {
                    picked = Some(link);
                }
            }
            picked
        };
        for (id, menu) in &project.menus {
            let whole = Link::Menu {
                id: *id,
                button: None,
            };
            if !allowed(&whole) || project.is_menu_page(*id) {
                continue;
            }
            let pages = project.menu_pages(*id);
            let here = matches!(current, Link::Menu { id: target, .. } if pages.contains(target));
            let _ = sub_menu(ui, menu.name.as_str(), here, |ui| {
                if let Some(link) = page_items(ui, *id, menu) {
                    chosen = Some(link);
                }
                for (number, page) in pages.iter().copied().enumerate().skip(1) {
                    let Some(page_menu) = project.menu(page) else {
                        continue;
                    };
                    let on_page =
                        matches!(current, Link::Menu { id: target, .. } if *target == page);
                    let _ = sub_menu(ui, tlf!("Page {n}", n = number), on_page, |ui| {
                        if let Some(link) = page_items(ui, page, page_menu) {
                            chosen = Some(link);
                        }
                    });
                }
            });
        }
        // タイムライン: チャプターごと（チャプターを選べない欄は 1 つ目だけ）。
        if let Some(link) = timeline_items(ui, &project, (current, targets), pick) {
            chosen = Some(link);
        }
        // スライドショーと再生リストはそのまま選ぶ。
        for (text, link) in targets {
            if matches!(link, Link::Slideshow { .. } | Link::Playlist { .. })
                && ui.menu_check(current == link, text.as_str()).clicked()
            {
                chosen = Some(link.clone());
            }
        }
        // チャプターの再生リスト（M6.1141 まで抜けていた）: M6.1266 から、Encore と同じく項目ごと（チャプターの名前）。
        // 先頭は全体。項目を選べない欄（タイトルボタン）と項目のないリストは、全体をそのまま選ぶ。
        for (id, list) in &project.chapter_playlists {
            // M6.1310: the main timeline's lists its entries, each of which sets the whole list, as Encore's.
            if pick == Pick::Whole {
                if allowed(&Link::chapter_playlist(*id))
                    && let Some(link) = whole_list_item(ui, &project, current, (*id, list))
                {
                    chosen = Some(link);
                }
                continue;
            }
            let items: Vec<(String, Link)> = targets
                .iter()
                .filter(|(_, link)| {
                    matches!(link, Link::ChapterPlaylist { id: target, .. } if target == id)
                })
                .map(|(text, link)| match link {
                    Link::ChapterPlaylist { entry: Some(_), .. } => {
                        (link_sub_label(&project, link), link.clone())
                    }
                    _ => (text.clone(), link.clone()),
                })
                .collect();
            if let [(text, link)] = items.as_slice() {
                if ui.menu_check(current == link, text.as_str()).clicked() {
                    chosen = Some(link.clone());
                }
                continue;
            }
            if items.is_empty() {
                continue;
            }
            let here = matches!(current, Link::ChapterPlaylist { id: target, .. } if target == id);
            let _ = sub_menu(ui, list.name.as_str(), here, |ui| {
                for (text, link) in &items {
                    if ui.menu_check(current == link, text.as_str()).clicked() {
                        chosen = Some(link.clone());
                    }
                }
            });
        }
        ui.divider();
        // Encore's "Link Back to Here" (M6.527): the field's own item, so that it comes back to where it is.
        let back = here.filter(|link| allowed(link));
        if ui
            .add_enabled_ui(back.is_some(), |ui| {
                ui.menu_check(back.as_ref() == Some(current), tl!("Link Back to Here"))
            })
            .inner
            .clicked()
        {
            chosen = back;
        }
        // Encore's order: Return to Last Menu, Resume (a menu's buttons and end action only), Stop.
        for link in [Link::LastMenu, Link::Resume, Link::Stop] {
            let row = ui
                .add_enabled_ui(allowed(&link), |ui| {
                    ui.menu_check(*current == link, link_label(&project, &link))
                })
                .inner;
            let row = match link_not_for(port, &link) {
                Some(why) => row.disabled_tip(why),
                None => row,
            };
            if row.clicked() {
                chosen = Some(link);
            }
        }
        chosen
    }

    /// M6.1403: the Video row of `timeline`'s sheet: its first clip's file, or None when it has no video (nothing on it, or
    /// sound only), which read "Unknown".
    fn timeline_video_name(&self, timeline: &disccraft_project::Timeline) -> String {
        if timeline.is_empty() {
            return tl!("None").to_owned();
        }
        self.asset_display_name(timeline.video)
    }

    fn asset_display_name(&self, id: AssetId) -> String {
        self.session
            .project
            .assets
            .get(&id)
            .map(|asset| asset.name.clone())
            .unwrap_or_else(|| tl!("Unknown").to_string())
    }
}

/// The timelines of a link field's ▶ menu, each with its chapters as `pick` lists them ([`menu_chapters`]); the link
/// chosen, if one is.
fn timeline_items(
    ui: &mut Ui,
    project: &disccraft_project::Project,
    (current, targets): (&Link, &[(String, Link)]),
    pick: Pick,
) -> Option<Link> {
    let mut chosen = None;
    for (id, timeline) in &project.timelines {
        let chapters = menu_chapters(project, targets, *id, pick != Pick::Targets);
        if chapters.is_empty() {
            continue;
        }
        let here = matches!(current, Link::Timeline { id: target, .. } if target == id);
        let _ = sub_menu(ui, timeline.name.as_str(), here, |ui| {
            for (text, link) in &chapters {
                if ui.menu_check(current == link, text.as_str()).clicked() {
                    match pick {
                        Pick::Targets => chosen = Some(link.clone()),
                        Pick::TitleButton => {}
                        // M6.1310: any chapter sets the whole timeline (Encore's Main Timeline names no chapter).
                        Pick::Whole => {
                            chosen = Some(Link::Timeline {
                                id: *id,
                                chapter: 0,
                            });
                        }
                    }
                }
            }
        });
    }
    chosen
}

/// M6.1310: chapter playlist `list` in the main timeline's ▶ menu, as Encore's: its entries, each of which sets the
/// whole list (a list without entries is an item of its own). Returns the whole list when one is chosen.
fn whole_list_item(
    ui: &mut Ui,
    project: &disccraft_project::Project,
    current: &Link,
    (id, list): (u64, &disccraft_project::ChapterPlaylist),
) -> Option<Link> {
    let whole = Link::chapter_playlist(id);
    let entries: Vec<String> = (0..list.chapters.len())
        .filter_map(|entry| u32::try_from(entry).ok())
        .map(|entry| {
            link_sub_label(
                project,
                &Link::ChapterPlaylist {
                    id,
                    entry: Some(entry),
                },
            )
        })
        .collect();
    if entries.is_empty() {
        return ui
            .menu_check(*current == whole, list.name.as_str())
            .clicked()
            .then_some(whole);
    }
    let mut chosen = None;
    let _ = sub_menu(ui, list.name.as_str(), *current == whole, |ui| {
        for (index, text) in entries.iter().enumerate() {
            if ui
                .menu_check(*current == whole && index == 0, text.as_str())
                .clicked()
            {
                chosen = Some(whole.clone());
            }
        }
    });
    chosen
}

/// What a link field's ▶ menu takes of a timeline's chapters and a chapter playlist's entries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pick {
    /// The chapters and entries the field's targets have.
    Targets,
    /// The Title button's (M6.1304, as Encore's): its timelines list every chapter and take none of them (a timeline
    /// is set from the field's list or the Specify Link dialog).
    TitleButton,
    /// The main timeline's (M6.1310, as Encore's): every chapter and entry listed, each setting the whole timeline or
    /// chapter playlist.
    Whole,
}

/// The main timeline's field (M6.1310): the timeline's or the chapter playlist's name alone, as Encore's.
fn main_timeline_label(project: &disccraft_project::Project, link: &Link) -> String {
    match link {
        Link::Timeline { id, .. } => project.timeline(*id).map_or_else(
            || link_label(project, link),
            |timeline| timeline.name.clone(),
        ),
        Link::ChapterPlaylist { id, .. } => project
            .chapter_playlist(*id)
            .map_or_else(|| link_label(project, link), |list| list.name.clone()),
        other => link_label(project, other),
    }
}

/// A sub menu of the ▶ menu of a link field, shown selected when the field links into it (M6.519).
fn sub_menu<R>(
    ui: &mut Ui,
    text: impl Into<String>,
    selected: bool,
    mut add_contents: impl FnMut(&mut Ui) -> R,
) -> Option<R> {
    // A Craft submenu row (M9.89); the row that holds the current target shows no mark of its own.
    let _ = selected;
    let mut result = None;
    crate::widgets::submenu(ui, text, |ui| result = Some(add_contents(ui)));
    result
}

/// `targets` with Resume after the last menu (M6.528): the targets of a menu's buttons and end action, the links that
/// run in a menu and can go back to the title the menu was called from.
pub(crate) fn with_resume(targets: &[(String, Link)]) -> Vec<(String, Link)> {
    let mut with = targets.to_vec();
    let at = with
        .iter()
        .position(|(_, link)| *link == Link::LastMenu)
        .map_or(with.len(), |index| index.saturating_add(1));
    with.insert(at, (tl!("Resume").to_string(), Link::Resume));
    with
}

/// M6.1567, as Encore's (docs/encore-behavior.md 9.116; the user's decision of 2026-12-26): why the field `port` does not
/// take `link`, which its list, its ▶ and Specify Link… show grey: the disc's First Play and Override have no Return to
/// Last Menu, as no menu has played when the disc starts. A project that has it keeps it, shown in the field and built
/// as before, and the commands still take it.
pub(crate) fn link_not_for(port: &Port, link: &Link) -> Option<&'static str> {
    match (port, link) {
        (Port::FirstPlay | Port::DiscOverride, Link::LastMenu) => Some(tl!(
            "No menu has played yet when the disc starts, so there is no last menu to go back to"
        )),
        _ => None,
    }
}

/// Where Encore's "Link Back to Here" sends the field `port` (M6.527): back to the item the field belongs to. A
/// button's own menu with that button highlighted, a timeline from its start, the menu, slideshow, playlist or chapter
/// playlist itself. The disc's fields and a playlist's item list have no item to come back to.
pub(crate) fn link_back_here(port: &Port) -> Option<Link> {
    let node = match port {
        Port::Button { menu, index } | Port::ButtonOverride { menu, index } => {
            return Some(Link::Menu {
                id: *menu,
                button: u32::try_from(*index).ok(),
            });
        }
        Port::EndAction(node) => *node,
        Port::MenuRemote(id) | Port::Override(id) | Port::ParentalAlternative(id) => {
            NodeId::Timeline(*id)
        }
        // M6.1310: a chapter's fields come back to the chapter.
        Port::ChapterEndAction { timeline, chapter }
        | Port::ChapterOverride { timeline, chapter } => {
            return Some(Link::Timeline {
                id: *timeline,
                chapter: u32::try_from(*chapter).ok()?,
            });
        }
        Port::MenuOverride(id) => NodeId::Menu(*id),
        Port::ChapterPlaylistOverride(id) => NodeId::ChapterPlaylist(*id),
        Port::SlideshowOverride(id) | Port::SlideshowMenuRemote(id) => NodeId::Slideshow(*id),
        Port::FirstPlay
        | Port::TitleButton
        | Port::DiscOverride
        | Port::MainTimeline
        | Port::PlaylistItems(_) => {
            return None;
        }
    };
    Some(match node {
        NodeId::Menu(id) => Link::Menu { id, button: None },
        NodeId::Timeline(id) => Link::Timeline { id, chapter: 0 },
        NodeId::Slideshow(id) => Link::Slideshow { id },
        NodeId::Playlist(id) => Link::Playlist { id },
        NodeId::ChapterPlaylist(id) => Link::chapter_playlist(id),
        NodeId::FirstPlay => return None,
    })
}

/// A link field's list has a filter box once it has more targets than this (M6.519).
const LINK_FILTER_FROM: usize = 12;

#[cfg(test)]
thread_local! {
    /// How many targets the link fields of this thread were given (M6.1411).
    static OFFERED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// The heading a link target is listed under in a link field's list (English, translated when drawn); the actions
/// (Not set, Stop, Last menu, Resume) come first, under none.
fn link_group(link: &Link) -> Option<&'static str> {
    match link {
        Link::NotSet | Link::Stop | Link::LastMenu | Link::Resume => None,
        Link::Timeline { .. } => Some("Timelines"),
        Link::Menu { .. } => Some("Menus"),
        Link::Slideshow { .. } => Some("Slideshows"),
        Link::Playlist { .. } => Some("Playlists"),
        Link::ChapterPlaylist { .. } => Some("Chapter Playlists"),
    }
}

/// Whether a link target's `name` is kept by the filter `filter` (any part of it, case ignored).
pub(crate) fn link_kept(name: &str, filter: &str) -> bool {
    let filter = filter.trim();
    filter.is_empty() || name.to_lowercase().contains(&filter.to_lowercase())
}

/// 入力欄。入力中の文字は欄が持ち、フォーカスが外れたとき（1 行の欄は Enter でも）に、変わっていれば
/// その文字を返す。フォーカスがないときは `current` を映す。
pub(crate) fn committed_text(
    ui: &mut Ui,
    id_source: &str,
    current: &str,
    multiline: bool,
) -> (egui::Response, Option<String>) {
    committed_text_focused(ui, id_source, current, multiline, false)
}

/// [`committed_text`] that takes the keyboard in this pass when `focus` (Edit ▸ Rename… brings a person there).
pub(crate) fn committed_text_focused(
    ui: &mut Ui,
    id_source: &str,
    current: &str,
    multiline: bool,
    focus: bool,
) -> (egui::Response, Option<String>) {
    // The field keeps what is typed until it commits (craft-ui's typing run): Enter in a one-line field or leaving
    // the field.
    let mut buffer = current.to_owned();
    let edit = if multiline {
        // Encore's Description box is 175 high (13 rows at the 11-point text; M6.464).
        crate::widgets::Text::multiline(&mut buffer).desired_rows(13)
    } else {
        crate::widgets::Text::singleline(&mut buffer)
    };
    // Encore と同じく、パネルの右端まで広げる。
    let width = field_width(ui, 0.0);
    let shown = edit
        .id_source(id_source)
        .desired_width(width)
        .request_focus(focus)
        .show(ui);
    // M6.593: when craft-ui commits the typing run (Enter, Tab, a click elsewhere: the click's pass commits, the
    // keyboard is reported lost only in the next, so the two never met for a click).
    let committed = (shown.committed() && buffer != current).then(|| buffer.clone());
    (shown.response, committed)
}

/// The part of a link's label after the item's name: a chapter ("チャプター 1") or a menu's button.
fn link_sub_label(project: &disccraft_project::Project, link: &Link) -> String {
    let label = link_label(project, link);
    match label.split_once(':') {
        Some((_, rest)) => rest.trim().to_owned(),
        None => label,
    }
}

/// 字幕の揃えの名前。
pub(crate) fn justify_label(side: disccraft_project::SubtitleJustify) -> &'static str {
    match side {
        disccraft_project::SubtitleJustify::Left => tl!("Left"),
        disccraft_project::SubtitleJustify::Center => tl!("Center"),
        disccraft_project::SubtitleJustify::Right => tl!("Right"),
    }
}

/// スライドの字幕のストロークの名前。
pub(crate) fn slide_stroke_label(stroke: disccraft_project::SlideStroke) -> &'static str {
    match stroke {
        disccraft_project::SlideStroke::None => tl!("None"),
        disccraft_project::SlideStroke::Thin => tl!("Thin"),
        disccraft_project::SlideStroke::Medium => tl!("Medium"),
        disccraft_project::SlideStroke::Thick => tl!("Thick"),
        disccraft_project::SlideStroke::ExtraThick => tl!("Extra Thick"),
    }
}

/// スライドのスケールの名前（Encore の一覧の名前）。
pub(crate) fn slide_scale_label(scale: disccraft_project::SlideScale) -> &'static str {
    match scale {
        disccraft_project::SlideScale::ScaleAndMatte => tl!("Scale and Apply Matte"),
        disccraft_project::SlideScale::ScaleAndCrop => tl!("Scale and Crop"),
        disccraft_project::SlideScale::NoScale => tl!("Do Not Scale"),
    }
}

/// Encore の「メディアのカテゴリ」: 素材の中身の種類。
/// Encore's メディアのカテゴリ: a video with sound (`sound`) is "Video and audio", one without "Video".
pub(crate) fn media_category(kind: disccraft_project::AssetKind, sound: bool) -> &'static str {
    use disccraft_project::AssetKind;
    match kind {
        AssetKind::Video if sound => tl!("Video and audio"),
        AssetKind::Video => tl!("Video"),
        AssetKind::Audio => tl!("Audio"),
        AssetKind::Image => tl!("Still image"),
        AssetKind::Subtitle => tl!("Subtitles"),
        AssetKind::Other => tl!("Other"),
    }
}

/// シートの見出し（選択中のものの種類）。
/// What a playlist can hold, with Encore's names, as its ▶ lists them: every timeline with its chapters (M6.1274: an
/// item plays it from one; the first is the whole timeline), every slideshow, and every chapter playlist, whole and
/// from each of its entries (M6.1274, by their chapters' names). A title with one choice is one row of the ▶.
fn playlist_candidates(
    project: &disccraft_project::Project,
) -> Vec<(String, Vec<(String, disccraft_project::PlaylistItem)>)> {
    use disccraft_project::PlaylistItem;
    let mut out = Vec::new();
    for (id, timeline) in &project.timelines {
        let chapters = (0..timeline.chapters.len().max(1))
            .filter_map(|index| {
                let item = PlaylistItem::timeline_chapter(*id, u32::try_from(index).ok()?);
                Some((link_sub_label(project, &item.link()), item))
            })
            .collect();
        out.push((tlf!("Timeline: {name}", name = timeline.name), chapters));
    }
    for (id, slideshow) in &project.slideshows {
        let name = tlf!("Slideshow: {name}", name = slideshow.name);
        out.push((name.clone(), vec![(name, PlaylistItem::Slideshow(*id))]));
    }
    for (id, playlist) in &project.chapter_playlists {
        let name = tlf!("Chapter Playlist: {name}", name = playlist.name);
        let mut items = vec![(name.clone(), PlaylistItem::ChapterPlaylist(*id))];
        for index in 0..playlist.chapters.len() {
            let Ok(entry) = u32::try_from(index) else {
                continue;
            };
            let item = PlaylistItem::ChapterPlaylistEntry { id: *id, entry };
            items.push((link_sub_label(project, &item.link()), item));
        }
        out.push((name, items));
    }
    out
}

/// How a playlist's list shows item `item`: the title's name, and M6.1274 a chapter or an entry as a link field shows it
/// (Encore's "c:Chapter 3", "c Chapter Playlist:Chapter 2"); "(missing)" for what the project does not have.
fn playlist_item_label(
    project: &disccraft_project::Project,
    item: disccraft_project::PlaylistItem,
) -> String {
    use disccraft_project::PlaylistItem;
    if !item.exists_in(project) {
        return tl!("(missing)").to_string();
    }
    match item {
        PlaylistItem::TimelineChapter { .. } | PlaylistItem::ChapterPlaylistEntry { .. } => {
            link_label(project, &item.link())
        }
        PlaylistItem::Timeline(_)
        | PlaylistItem::Slideshow(_)
        | PlaylistItem::ChapterPlaylist(_) => item.name_in(project).unwrap_or_default(),
    }
}

/// M6.1358: the value every one of `values` has (`None`: they differ, or there is none).
fn one_of<T: PartialEq + Clone>(values: &[T]) -> Option<T> {
    let first = values.first()?;
    values
        .iter()
        .all(|value| value == first)
        .then(|| first.clone())
}

pub(crate) fn sheet_title(ui: &mut Ui, title: &str) {
    let height = ui.spacing().interact_size.y + 4.0;
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), height),
        egui::Sense::hover(),
    );
    ui.painter()
        .rect_filled(rect, crate::theme::FRAME_RADIUS, crate::theme::HEADER);
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        title,
        egui::FontId::proportional(SWATCH_MARK_TEXT),
        crate::theme::TEXT_STRONG.get(),
    );
    ui.add_space(crate::theme::TIGHT_GAP);
}

/// A button kind as Encore shows it.
pub(crate) fn button_kind_label(kind: disccraft_project::ButtonKind) -> &'static str {
    use disccraft_project::ButtonKind;
    match kind {
        ButtonKind::Normal => tl!("Normal"),
        ButtonKind::Chapter => tl!("Chapter"),
        ButtonKind::Next => tl!("Next"),
        ButtonKind::Previous => tl!("Previous"),
        ButtonKind::Main => tl!("Main"),
    }
}

/// 右寄せのラベル（幅をそろえる）。
pub(crate) fn prop_label(ui: &mut Ui, text: &str) {
    // 長いラベル（DVD トランスコードステータス: など）は左に切れないよう、その幅まで広げる。
    let text_width = egui::WidgetText::from(text)
        .into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            egui::TextStyle::Body,
        )
        .size()
        .x;
    // 同じシートのいちばん長いラベルに幅をそろえる（Encore と同じく右寄せの列になる）。幅は前のフレームで
    // 測ったもの。
    let gap = ui.spacing().item_spacing.x;
    // M6.1004: in a narrow panel the column is only as wide as its labels, and leaves the fields the room they need at
    // least (a longer label ends in "…").
    let (least, most) = sheet_range(ui).map_or((LABEL_WIDTH, f32::INFINITY), |sheet| {
        let least = LABEL_WIDTH.min(sheet.span() * LABEL_SHARE);
        let field = MIN_FIELD + FIELD_MARGIN + gap;
        (least, (sheet.span() - field).max(least))
    });
    let wanted = (text_width + gap).min(most);
    let key = egui::Id::unique("prop_label_column");
    let pass = ui.ctx().cumulative_pass_nr();
    let (seen_pass, column, growing) = ui
        .data(|data| data.get_temp::<(u64, f32, f32)>(key))
        .unwrap_or((pass, least, least));
    let (column, growing) = if seen_pass == pass {
        (column, growing.max(wanted))
    } else {
        (growing, wanted.max(least))
    };
    ui.data_mut(|data| data.insert_temp(key, (pass, column, growing)));
    if wanted > column {
        ui.ctx().request_repaint();
    }
    let size = egui::vec2(column.max(wanted), ui.spacing().interact_size.y);
    ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
        if text_width > size.x {
            ui.add(egui::Label::new(text).truncate());
        } else {
            ui.label(text);
        }
    });
}

/// Blu-ray のタイトルの映像の表示名。
pub(crate) fn bd_video_name(video: disccraft_project::BdVideo) -> &'static str {
    match video {
        disccraft_project::BdVideo::Sd => tl!("SD (MPEG-2)"),
        // (M6.1414: an SD title of an HD disc, never a choice.)
        disccraft_project::BdVideo::Sd480i => "720x480 59.94i",
        disccraft_project::BdVideo::Sd576i => "720x576 50i",
        // Each HD format is MPEG-2 or H.264 as the codec asks (M12.28, M10.39).
        disccraft_project::BdVideo::Hd1080p23 => "1920x1080 23.976p",
        disccraft_project::BdVideo::Hd1080p24 => "1920x1080 24p",
        disccraft_project::BdVideo::Hd1080i59 => "1920x1080 59.94i",
        disccraft_project::BdVideo::Hd1080i50 => "1920x1080 50i",
        disccraft_project::BdVideo::Hd1440p23 => "1440x1080 23.976p",
        disccraft_project::BdVideo::Hd1440p24 => "1440x1080 24p",
        disccraft_project::BdVideo::Hd1440i59 => "1440x1080 59.94i",
        disccraft_project::BdVideo::Hd1440i50 => "1440x1080 50i",
        disccraft_project::BdVideo::Hd720p59 => "1280x720 59.94p",
        disccraft_project::BdVideo::Hd720p50 => "1280x720 50p",
        disccraft_project::BdVideo::Hd720p23 => "1280x720 23.976p",
        disccraft_project::BdVideo::Hd720p24 => "1280x720 24p",
    }
}

/// Blu-ray の映像のコーデックの表示名（M12.28。MPEG-2 はすべての形式: M10.39、H.264 は SD も: M10.41）。
pub(crate) fn bd_codec_name(codec: disccraft_project::BdCodec) -> &'static str {
    match codec {
        disccraft_project::BdCodec::Auto => tl!("Automatic (MPEG-2 for SD and 1080i)"),
        disccraft_project::BdCodec::H264 => tl!("H.264 (every format)"),
        disccraft_project::BdCodec::Mpeg2 => tl!("MPEG-2 (every format)"),
    }
}

/// Why a video that is otherwise a DVD's is converted for one, in words (`asset.transcodeStatus`'s "dvdReason").
fn dvd_reason_text(reason: &serde_json::Value) -> Option<String> {
    let number = |key: &str| reason.get(key).and_then(serde_json::Value::as_i64);
    Some(match reason.get("code")?.as_str()? {
        "longGop" => tlf!(
            "A GOP of {n} frames at {time}: a DVD takes up to {most}",
            n = number("frames")?,
            time = reason.get("timecode")?.as_str()?,
            most = number("most")?
        ),
        "shape" => {
            tl!("Another shape (4:3 or 16:9) than its timeline's: black bars keep it").to_owned()
        }
        "changes" => mismatch_text(disccraft_build::BdMismatch::Changes),
        "cut" => {
            tl!("Trimmed inside a GOP: with its clips cut at GOPs, it would go on the DVD as it is")
                .to_owned()
        }
        _ => return None,
    })
}

/// M6.1769: why the Dolby Digital of an asset's file is converted rather than going on the disc as it is, in words
/// (`asset.transcodeStatus`'s "soundReason"): it changes its form (its channels, bit rate or sampling frequency) where a title
/// plays it.
fn sound_reason_text(reason: &serde_json::Value) -> Option<String> {
    if reason.get("code")?.as_str()? != "dolbyDigitalChanges" {
        return None;
    }
    let form = |key: &str| {
        let form = reason.get(key)?;
        let number = |key: &str| form.get(key).and_then(serde_json::Value::as_u64);
        Some(tlf!(
            "{layout} channels at {kbps} kbit/s and {khz} kHz",
            layout = form.get("channels")?.as_str()?,
            kbps = number("kbps")?,
            khz = kilohertz(number("sampleRate")?)
        ))
    };
    Some(tlf!(
        "Its Dolby Digital changes from {from} to {to} at {time} of the file: it is converted into one form for the disc",
        from = form("from")?,
        to = form("to")?,
        time = reason.get("timecode")?.as_str()?
    ))
}

/// M6.1769: a sampling frequency, kHz (48, 44.1, 32).
pub(crate) fn kilohertz(rate: u64) -> String {
    if rate.is_multiple_of(1000) {
        (rate / 1000).to_string()
    } else {
        format!("{:.1}", rate as f64 / 1000.0)
    }
}

/// M6.1317: the GOP longer than a second that has MPEG-2 converted for a Blu-ray, in words.
fn bd_long_gop_text(
    gop: disccraft_build::BdLongGop,
    settings: &disccraft_project::DiscSettings,
) -> String {
    tlf!(
        "A GOP of {n} frames at {time}: MPEG-2 on a Blu-ray takes up to {most}",
        n = gop.frames,
        time = format_time(gop.start, settings),
        most = gop.most
    )
}

/// M6.1334: why video whose headers ask for a buffer over its level's is converted for a Blu-ray, in words (Mbit, Mbit/s).
/// M6.1343: or over a Blu-ray player's, with where such video comes from.
fn bd_buffer_text(buffer: disccraft_build::BdBuffer) -> String {
    let mega = |bits: u64| format!("{:.2}", bits as f64 / 1_000_000.0);
    let (asked, rate) = (mega(buffer.asked.1), mega(buffer.asked.0));
    let (most, top) = (mega(buffer.most.1), mega(buffer.most.0));
    if buffer.disc {
        tlf!(
            "A buffer of {asked} Mbit at {rate} Mbit/s: more than a Blu-ray player has ({most} Mbit at {top} Mbit/s), as graphics cards' exports often ask",
            asked,
            rate,
            most,
            top
        )
    } else {
        tlf!(
            "A buffer of {asked} Mbit at {rate} Mbit/s: its level allows {most} Mbit at {top} Mbit/s",
            asked,
            rate,
            most,
            top
        )
    }
}

/// Why `mismatch` keeps a video from going on a Blu-ray as it is, in words (M6.376).
fn mismatch_text(mismatch: disccraft_build::BdMismatch) -> String {
    use disccraft_build::BdMismatch;
    match mismatch {
        BdMismatch::Codec => tl!("Not H.264 (nor HD MPEG-2 that fits the format)").to_owned(),
        BdMismatch::Profile(profile) => tlf!(
            "H.264 profile {profile}: a Blu-ray takes Main or High",
            profile = match profile {
                66 => "Baseline".to_owned(),
                110 => "High 10".to_owned(),
                122 => "High 4:2:2".to_owned(),
                244 => "High 4:4:4".to_owned(),
                other => other.to_string(),
            }
        ),
        BdMismatch::Chroma => tl!("Not 4:2:0 at 8 bits (10-bit or 4:2:2)").to_owned(),
        BdMismatch::Level(level) => tlf!(
            "H.264 level {level}: a Blu-ray takes up to 4.1",
            level = format!("{}.{}", level / 10, level % 10)
        ),
        BdMismatch::Size(width, height) => tlf!(
            "{width} x {height}: not the Blu-ray video's size",
            width = width,
            height = height
        ),
        BdMismatch::Scan(true) => {
            tl!("Interlaced, and the Blu-ray video is progressive").to_owned()
        }
        BdMismatch::Scan(false) => {
            tl!("Progressive, and the Blu-ray video is interlaced").to_owned()
        }
        BdMismatch::Rate(fps) => tlf!(
            "{rate} fps: not the Blu-ray video's frame rate",
            rate = format!("{fps:.3}")
        ),
        BdMismatch::Bitrate(mbps) => tlf!(
            "{rate} Mbps on average: a Blu-ray takes up to 40",
            rate = format!("{mbps:.1}")
        ),
        BdMismatch::Gaps => {
            tl!("Pictures are missing in the middle (lost packets or a pause)").to_owned()
        }
        BdMismatch::Start => {
            tl!(
                "The pictures start more than a minute after the sound, or at a place a disc cannot start at"
            )
            .to_owned()
        }
        BdMismatch::Turned => {
            tl!("Shown turned (a phone held upright): turned as it is transcoded").to_owned()
        }
        BdMismatch::Mirrored => {
            tl!("Shown mirrored (a phone's front camera): mirrored as it is transcoded").to_owned()
        }
        BdMismatch::Colours => {
            tl!("Other colors than a Blu-ray video's (HDR, BT.2020, full range and so on): converted as it is transcoded").to_owned()
        }
        BdMismatch::Changes => {
            tl!("The pictures change their size, shape, frame rate or scanning on the way").to_owned()
        }
        BdMismatch::Sd => {
            tl!("SD video: only an SD Blu-ray in MPEG-2 takes it as it is").to_owned()
        }
    }
}

/// ディスク容量の表示名（BDXL は層の数も）。
fn capacity_name(capacity: Capacity) -> &'static str {
    match capacity {
        Capacity::Dvd5 => "DVD5 (4.7 GB)",
        Capacity::Dvd9 => "DVD9 (8.5 GB)",
        Capacity::Bd25 => "BD25 (25 GB)",
        Capacity::Bd50 => "BD50 (50 GB)",
        Capacity::Bd100 => tl!("BD100 (100 GB, BDXL 3 layers)"),
        Capacity::Bd128 => tl!("BD128 (128 GB, BDXL 4 layers)"),
        Capacity::Custom { .. } => tl!("Custom"),
    }
}

/// アセットを 1 つ選ぶ行。選び直したらそのアセットを返す。
fn asset_choice(
    ui: &mut Ui,
    id: &str,
    label: &str,
    assets: &[(AssetId, String)],
    current: Option<AssetId>,
) -> Option<AssetId> {
    let mut chosen = None;
    ui.horizontal(|ui| {
        prop_label(ui, label);
        let width = field_width(ui, 0.0);
        chosen = crate::select::Choice::new(label, current)
            .id_source(id)
            .options(
                assets
                    .iter()
                    .map(|(asset, name)| (Some(*asset), name.clone())),
            )
            .unlisted(tl!("None"))
            .width(width)
            .show(ui)
            .picked
            .flatten();
    });
    chosen
}

/// デュレーションを静止から秒数にしたときの初めの値（秒）。
const DEFAULT_MENU_SECONDS: u32 = 30;

/// ボタンの一覧での表示（「1: 本編を再生」。テキストがなければ「ボタン 1」）。
fn button_title(index: usize, label: &str) -> String {
    let number = index.saturating_add(1);
    if label.trim().is_empty() {
        tlf!("Button {n}", n = number)
    } else {
        format!("{number}: {label}")
    }
}

/// What a menu's **Color Set:** shows (M6.1377): its kind, with the name of the project's set it is on.
fn color_set_choice(menu: &disccraft_project::Menu) -> (MenuColorSetKind, Option<String>) {
    (
        menu.color_set_kind(),
        menu.named_color_set().map(str::to_owned),
    )
}

/// 読み取り専用の行。
/// A read-only row of an asset's sheet as an asset has it (none: it has no such row).
type AssetFact = fn(&mut DiscCraftApp, AssetId) -> Option<String>;
/// The first page of the menu `id`.
fn menu_root_of(app: &DiscCraftApp, id: u64) -> Option<&disccraft_project::Menu> {
    let project = &app.session.project;
    project.menu(project.menu_root(MenuId(id)))
}

/// The menu (page) `id`.
fn menu_of(app: &DiscCraftApp, id: u64) -> Option<&disccraft_project::Menu> {
    app.session.project.menu(MenuId(id))
}

/// The master timeline of the chapter playlist `id`.
fn master_of(app: &DiscCraftApp, id: u64) -> Option<&disccraft_project::Timeline> {
    let project = &app.session.project;
    project.timeline(project.chapter_playlist(id)?.timeline)
}

/// A read-only row of a sheet as the item of the sheet's kind with the id given has it (none: it has no such row).
type ItemFact = fn(&mut DiscCraftApp, u64) -> Option<String>;

/// The description of the item `id` of `kind` (a [`crate::combined::Combined::kind`]).
fn description_of(project: &disccraft_project::Project, kind: &str, id: u64) -> Option<String> {
    match kind {
        "asset" => project
            .assets
            .get(&AssetId(id))
            .map(|item| item.description.clone()),
        "timeline" => project
            .timeline(TimelineId(id))
            .map(|item| item.description.clone()),
        "menu" => project
            .menu(MenuId(id))
            .map(|item| item.description.clone()),
        "slideshow" => project.slideshow(id).map(|item| item.description.clone()),
        "chapterPlaylist" => project
            .chapter_playlist(id)
            .map(|item| item.description.clone()),
        _ => None,
    }
}

/// A check box of a sheet (M6.1270): `value` is `None` in a combined sheet whose items differ in it (the mixed mark),
/// and a click on that turns it off for all of them, as Encore's. The response and the value picked, if any.
pub(crate) fn sheet_check(
    ui: &mut Ui,
    value: Option<bool>,
    label: &str,
) -> (egui::Response, Option<bool>) {
    let (response, picked) = ui.check_mixed(value, label);
    (response, picked.map(|on| value.is_some() && on))
}

pub(crate) fn text_row(ui: &mut Ui, label: &str, value: &str) {
    ui.horizontal(|ui| {
        prop_label(ui, label);
        // 値が長いとき（場所のパス、トランスコードステータス）はパネルの幅で折り返す。
        ui.add(egui::Label::new(value).wrap());
    });
}

/// 選択欄の行。選ばれた値を返す。
/// A row of radio buttons (Encore's 4:3 / 16:9 and authoring mode). Returns the choice when it changes.
/// `current` is `None` for items chosen together whose values differ (M6.1270: none is on).
/// M6.1403: whether `timeline`'s title is shown 16:9: its aspect, or made in HD (always 16:9).
fn shown_wide(
    project: &disccraft_project::Project,
    timeline: &disccraft_project::Timeline,
) -> bool {
    timeline.wide(&project.settings)
        || crate::preview_playback::title_hd(project, timeline).is_some()
}

fn radio_row<T: Copy + PartialEq + Send + Sync + 'static>(
    ui: &mut Ui,
    label: &str,
    current: Option<T>,
    choices: &[(T, &str)],
    enabled: bool,
) -> Option<T> {
    let mut selected = None;
    ui.horizontal(|ui| {
        prop_label(ui, label);
        ui.add_enabled_ui(enabled, |ui| {
            selected = crate::widgets::radio_group(ui, label, current, |ui| {
                ui.horizontal(|ui| {
                    for (value, text) in choices {
                        let _ = crate::widgets::radio(ui, Some(*value), *text);
                    }
                });
            })
            .flatten();
        })
        .response
        .disabled_tip(tl!("Not available here."));
    });
    selected
}

/// An audio track combo: 変更なし と 1 … 8。
pub(crate) fn audio_choice_row(
    ui: &mut Ui,
    label: &str,
    id: &str,
    current: Option<u8>,
) -> Option<Option<u8>> {
    let numbers: Vec<String> = (1..=8).map(|n| n.to_string()).collect();
    let mut audio: Vec<(Option<u8>, &str)> = vec![(None, tl!("No Change"))];
    for (index, text) in numbers.iter().enumerate() {
        if let Ok(n) = u8::try_from(index + 1) {
            audio.push((Some(n), text.as_str()));
        }
    }
    choice_row(ui, label, id, current, &audio)
}

/// A subtitle combo: 変更なし / オフ と 1 … 32。
pub(crate) fn subtitle_choice_row(
    ui: &mut Ui,
    label: &str,
    id: &str,
    current: disccraft_project::SubtitleDefault,
) -> Option<disccraft_project::SubtitleDefault> {
    use disccraft_project::SubtitleDefault;
    let numbers: Vec<String> = (1..=32).map(|n| n.to_string()).collect();
    let mut subtitles: Vec<(SubtitleDefault, &str)> = vec![
        (SubtitleDefault::NoChange, tl!("No Change")),
        (SubtitleDefault::Off, tl!("Off")),
    ];
    for (index, text) in numbers.iter().enumerate() {
        if let Ok(n) = u8::try_from(index + 1) {
            subtitles.push((SubtitleDefault::Stream(n), text.as_str()));
        }
    }
    choice_row(ui, label, id, current, &subtitles)
}

/// The command value of a subtitle choice (`null` / `"off"` / the track number).
pub(crate) fn subtitle_value(choice: disccraft_project::SubtitleDefault) -> serde_json::Value {
    use disccraft_project::SubtitleDefault;
    match choice {
        SubtitleDefault::NoChange => serde_json::Value::Null,
        SubtitleDefault::Off => serde_json::Value::from("off"),
        SubtitleDefault::Stream(n) => serde_json::Value::from(n),
    }
}

fn choice_row<T: Copy + PartialEq>(
    ui: &mut Ui,
    label: &str,
    id: &str,
    current: T,
    choices: &[(T, &str)],
) -> Option<T> {
    choice_row_with(ui, label, id, current, choices, false)
}

/// A [`choice_row`] that changes, with `pick_only`, only by a pick in its open list
/// ([`crate::select::Choice::pick_only`]).
fn choice_row_with<T: Copy + PartialEq>(
    ui: &mut Ui,
    label: &str,
    id: &str,
    current: T,
    choices: &[(T, &str)],
    pick_only: bool,
) -> Option<T> {
    // The field chooses among the choices' places (a value may borrow, which the field cannot keep).
    let at = choices.iter().position(|(value, _)| *value == current);
    choice_row_at(ui, label, id, at, choices, pick_only)
}

/// A [`choice_row_with`] whose current value is the choice at `at` (none: an empty field, M6.1270's items chosen
/// together whose values differ).
fn choice_row_at<T: Copy + PartialEq>(
    ui: &mut Ui,
    label: &str,
    id: &str,
    at: Option<usize>,
    choices: &[(T, &str)],
    pick_only: bool,
) -> Option<T> {
    let mut selected = None;
    ui.horizontal(|ui| {
        prop_label(ui, label);
        let width = field_width(ui, 0.0);
        let mut choice = crate::select::Choice::new(label, at)
            .id_source(id)
            .options(
                choices
                    .iter()
                    .enumerate()
                    .map(|(index, (_, text))| (Some(index), *text)),
            )
            .unlisted("")
            .width(width);
        if pick_only {
            choice = choice.pick_only();
        }
        selected = choice
            .show(ui)
            .picked
            .flatten()
            .and_then(|index| choices.get(index))
            .map(|(value, _)| *value);
    });
    selected
}

/// テレビ方式の画面サイズ（今のトランスコードの出力）。
pub(crate) fn frame_size(standard: VideoStandard) -> (u32, u32) {
    match standard {
        VideoStandard::Ntsc => (720, 480),
        VideoStandard::Pal => (720, 576),
    }
}

/// フレームレートの表示（29.97 fps など）。
#[cfg(test)]
fn frame_rate_text(standard: VideoStandard) -> String {
    let (num, den) = crate::timeline_view::frame_rate(standard);
    fps_text(f64::from(num) / f64::from(den.max(1)))
}

/// fps の値の表示（24 fps、29.97 fps など）。
pub(crate) fn fps_text(fps: f64) -> String {
    if (fps - fps.round()).abs() < 0.001 {
        format!("{fps:.0} fps")
    } else {
        format!("{fps:.2} fps")
    }
}

/// The chapters of timeline `id` in a link field's ▶ menu: the ones `targets` has. `title_button`: every chapter
/// of the timeline when the field takes the timeline at all, none of them to be chosen (M6.1304, as Encore's Title
/// button; docs/encore-behavior.md 9.49).
fn menu_chapters(
    project: &disccraft_project::Project,
    targets: &[(String, Link)],
    id: TimelineId,
    title_button: bool,
) -> Vec<(String, Link)> {
    let chapters: Vec<(String, Link)> = targets
        .iter()
        .filter(|(_, link)| matches!(link, Link::Timeline { id: target, .. } if *target == id))
        .map(|(_, link)| (link_sub_label(project, link), link.clone()))
        .collect();
    let count = project
        .timeline(id)
        .map_or(0, |timeline| timeline.chapters.len());
    if !title_button || chapters.is_empty() {
        return chapters;
    }
    (0..count.max(1))
        .filter_map(|index| u32::try_from(index).ok())
        .map(|chapter| {
            let link = Link::Timeline { id, chapter };
            (link_sub_label(project, &link), link)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{frame_rate_text, frame_size};
    use disccraft_project::VideoStandard;

    #[test]
    fn bluray_guards_can_be_saved_undone_and_cleared_on_sd() {
        #![allow(clippy::unwrap_used)]
        use crate::i18n::tl;
        use crate::workspace::{DockLayout, Panel};
        use craft_behavior::dock::Node;
        use disccraft_project::BdVideo;
        use serde_json::json;

        let dir = disccraft_test_support::TempDir::new("disc-guards").unwrap();
        let path = dir.join("test.dcproj");
        let mut window = crate::ui_test::Window::new();
        window.run("file.new", json!({ "kind": "bluRay" }));
        window.run("disc.setBlurayVideo", json!({ "video": "1080p24" }));
        // Maximise the Disc panel so the test need not depend on the default dock's scroll offset.
        window.app.dock.reset(&DockLayout::new(
            Some(Node::tabs(vec![Panel::Disc], 0)),
            Vec::new(),
        ));
        let _ = window.settle();

        let flags = |window: &crate::ui_test::Window| {
            let s = &window.app.session.project.settings;
            (s.bd_source_video_only, s.bd_reject_audio_tail)
        };
        let flac = |w: &crate::ui_test::Window| w.app.session.project.settings.bd_require_flac_lpcm;
        assert!(!flac(&window));
        let _ = window.click(tl!("Require LPCM for FLAC"));
        assert!(flac(&window));
        assert_eq!(flags(&window), (false, false));
        window.app.undo();
        assert!(!flac(&window));
        let _ = window.settle();
        let _ = window.click(tl!("Require LPCM for FLAC"));
        let undo_depth = window.app.session.undo_depth();
        assert_eq!(flags(&window), (false, false));
        let _ = window.click(tl!("Keep source video"));
        let _ = window.click(tl!("Reject audio truncation"));
        assert_eq!(flags(&window), (true, true));
        assert_eq!(window.app.session.undo_depth(), undo_depth + 2);
        window.app.undo();
        assert_eq!(flags(&window), (true, false));
        let _ = window.settle();
        let _ = window.click(tl!("Reject audio truncation"));
        window.run("file.saveAs", json!({ "path": path }));
        window.app.open_path(&path).unwrap();
        assert_eq!(flags(&window), (true, true));
        assert!(flac(&window));

        window.app.show_panel(Panel::Disc);
        let _ = window.settle();
        let _ = window.click("1920x1080 24p");
        let _ = window.click(tl!("SD (MPEG-2)"));
        assert_eq!(window.app.session.project.settings.bd_video, BdVideo::Sd);
        assert_eq!(flags(&window), (true, true));
        assert!(window.shows(tl!("Turn off the active HD-only options to build in SD.")));
        let _ = window.click(tl!("Keep source video"));
        let _ = window.click(tl!("Reject audio truncation"));
        assert_eq!(flags(&window), (false, false));
        let _ = window.click(tl!("Keep source video"));
        let _ = window.click(tl!("Reject audio truncation"));
        assert_eq!(flags(&window), (false, false));
        assert!(flac(&window));
        let _ = window.click(tl!("Require LPCM for FLAC"));
        assert!(!flac(&window));
        window.run("file.save", json!({}));
        window.app.open_path(&path).unwrap();
        assert_eq!(flags(&window), (false, false));
        assert_eq!(window.app.session.project.settings.bd_video, BdVideo::Sd);
    }

    /// M6.527: "Link Back to Here" goes back to the field's own item: a button's menu with that button, a timeline
    /// from its start, a menu or a list itself; the disc's fields have none.
    #[test]
    fn link_back_here_is_the_fields_own_item() {
        use super::link_back_here;
        use crate::flowchart::{NodeId, Port};
        use disccraft_project::{Link, MenuId, TimelineId};
        assert_eq!(
            link_back_here(&Port::Button {
                menu: MenuId(2),
                index: 3
            }),
            Some(Link::Menu {
                id: MenuId(2),
                button: Some(3)
            })
        );
        assert_eq!(
            link_back_here(&Port::EndAction(NodeId::Timeline(TimelineId(4)))),
            Some(Link::Timeline {
                id: TimelineId(4),
                chapter: 0
            })
        );
        assert_eq!(
            link_back_here(&Port::MenuRemote(TimelineId(4))),
            Some(Link::Timeline {
                id: TimelineId(4),
                chapter: 0
            })
        );
        assert_eq!(
            link_back_here(&Port::MenuOverride(MenuId(5))),
            Some(Link::Menu {
                id: MenuId(5),
                button: None
            })
        );
        assert_eq!(
            link_back_here(&Port::EndAction(NodeId::Playlist(7))),
            Some(Link::Playlist { id: 7 })
        );
        assert_eq!(link_back_here(&Port::FirstPlay), None);
        assert_eq!(link_back_here(&Port::DiscOverride), None);
        assert_eq!(link_back_here(&Port::PlaylistItems(7)), None);
    }

    /// M6.519: a link field's list puts its targets under a heading for each kind (the actions first, under none),
    /// and its filter keeps a target when any part of its name matches, case ignored.
    #[test]
    fn link_targets_are_listed_by_kind_and_filtered_by_name() {
        use super::{link_group, link_kept};
        use disccraft_project::{Link, MenuId, TimelineId};
        assert_eq!(link_group(&Link::Stop), None);
        assert_eq!(
            link_group(&Link::Timeline {
                id: TimelineId(1),
                chapter: 2
            }),
            Some("Timelines")
        );
        assert_eq!(
            link_group(&Link::Menu {
                id: MenuId(1),
                button: None
            }),
            Some("Menus")
        );
        assert!(link_kept("Menu: Main", ""));
        assert!(link_kept("Menu: Main", "  main "));
        assert!(link_kept("メイキング: チャプター 1", "メイキ"));
        assert!(!link_kept("Menu: Main", "trip"));
    }

    #[test]
    fn frame_rates_read_like_the_standard() {
        assert_eq!(frame_rate_text(VideoStandard::Ntsc), "29.97 fps");
        assert_eq!(frame_rate_text(VideoStandard::Pal), "25 fps");
        assert_eq!(frame_size(VideoStandard::Pal), (720, 576));
    }

    /// M6.1387: a timeline's **Frame rate:** and **Dimensions:** in Properties are its title's on the disc, as the
    /// Project panel's summary gives them (M6.1362): an HD Blu-ray's 1920x1080 at its own rate, a DVD's SD frame. They
    /// gave the TV standard's SD frame for every timeline, 720x480 29.97 fps on an HD Blu-ray too.
    #[test]
    fn a_timelines_sheet_gives_its_titles_frame() {
        use crate::app::Selection;
        use crate::workspace::{DockLayout, Panel};
        use craft_behavior::dock::Node;
        use disccraft_project::TimelineId;
        use serde_json::json;

        let mut window = crate::ui_test::Window::new();
        let _ = window.run("file.new", json!({ "kind": "bluRay" }));
        let _ = window.run("disc.setBlurayVideo", json!({ "video": "1080p23.976" }));
        let made = window.run("timeline.create", json!({}));
        let id = made.get("timeline").and_then(serde_json::Value::as_u64);
        window.app.dock.reset(&DockLayout::new(
            Some(Node::tabs(vec![Panel::Properties], 0)),
            Vec::new(),
        ));
        window
            .app
            .select(Selection::Timeline(TimelineId(id.unwrap())));
        let _ = window.settle();
        assert!(window.shows("1920x1080"), "{:?}", window.shown);
        assert!(window.shows("23.98 fps"), "{:?}", window.shown);
        assert!(!window.shows("720x480"));
        let _ = window.run("disc.setKind", json!({ "kind": "dvd" }));
        let _ = window.settle();
        assert!(window.shows("720x480"), "{:?}", window.shown);
        assert!(window.shows("29.97 fps"), "{:?}", window.shown);
    }

    /// M6.1403: the sheet of a timeline with nothing on it says it lasts 00;00;00;00, as Encore's Project panel does, and
    /// that it has no video: the Duration row was left out and the video read "Unknown". So does the Project panel's
    /// Timelines tab (it read --).
    #[test]
    fn an_empty_timelines_sheet_says_it_lasts_nothing() {
        use crate::app::Selection;
        use crate::i18n::tl;
        use crate::workspace::{DockLayout, Panel};
        use craft_behavior::dock::Node;
        use disccraft_project::TimelineId;
        use serde_json::json;

        let mut window = crate::ui_test::Window::new();
        let made = window.run("timeline.create", json!({}));
        let id = made.get("timeline").and_then(serde_json::Value::as_u64);
        window.app.dock.reset(&DockLayout::new(
            Some(Node::tabs(vec![Panel::Properties], 0)),
            Vec::new(),
        ));
        window
            .app
            .select(Selection::Timeline(TimelineId(id.unwrap_or_default())));
        let _ = window.settle();
        assert!(window.shows("00;00;00;00"), "{:?}", window.shown);
        assert!(window.shows(tl!("None")), "{:?}", window.shown);
        assert!(!window.shows(tl!("Unknown")), "{:?}", window.shown);
        assert_eq!(
            window
                .app
                .shown_timeline_seconds(TimelineId(id.unwrap_or_default())),
            Some(0.0)
        );
    }

    /// M6.1403: a Blu-ray made in HD reads 16:9 in the Disc and the timeline sheets, where its aspect cannot be chosen:
    /// it read 4:3, the aspect a new Blu-ray has. Made SD, the disc's own choice is there again.
    #[test]
    fn an_hd_blu_ray_reads_sixteen_by_nine() {
        use crate::app::Selection;
        use crate::workspace::{DockLayout, Panel};
        use craft_behavior::dock::Node;
        use disccraft_project::TimelineId;
        use egui::accesskit::{Role, Toggled};
        use serde_json::json;

        let mut window = crate::ui_test::Window::new();
        window.ctx.enable_accesskit();
        let _ = window.run("file.new", json!({ "kind": "bluRay" }));
        let _ = window.run("disc.setBlurayVideo", json!({ "video": "1080p24" }));
        assert!(crate::preview_playback::disc_hd(&window.app.session.project.settings).is_some());
        let made = window.run("timeline.create", json!({}));
        let id = TimelineId(
            made.get("timeline")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or_default(),
        );
        window.app.dock.reset(&DockLayout::new(
            Some(Node::tabs(vec![Panel::Properties], 0)),
            Vec::new(),
        ));
        // The aspect's buttons: whether 16:9 is on, and whether they can be pressed.
        let aspect = |window: &mut crate::ui_test::Window, chosen: Selection| {
            window.app.select(chosen);
            let _ = window.settle();
            let buttons: Vec<_> = window
                .told()
                .iter()
                .filter(|(_, node)| {
                    node.role() == Role::RadioButton && matches!(node.label(), Some("4:3" | "16:9"))
                })
                .map(|(_, node)| {
                    (
                        node.label() == Some("16:9"),
                        node.toggled(),
                        node.is_disabled(),
                    )
                })
                .collect();
            assert_eq!(buttons.len(), 2, "{buttons:?}");
            let wide = buttons
                .iter()
                .any(|(wide, on, _)| *wide && *on == Some(Toggled::True));
            (wide, buttons.iter().all(|(_, _, disabled)| *disabled))
        };
        assert_eq!(
            aspect(&mut window, Selection::None),
            (true, true),
            "the disc"
        );
        assert_eq!(
            aspect(&mut window, Selection::Timeline(id)),
            (true, true),
            "the timeline"
        );
        let _ = window.run("disc.setBlurayVideo", json!({ "video": "sd" }));
        assert_eq!(
            aspect(&mut window, Selection::None),
            (false, false),
            "the disc in SD"
        );
        assert_eq!(
            aspect(&mut window, Selection::Timeline(id)),
            (false, false),
            "the timeline in SD"
        );
    }

    /// M6.1343: the reason a video is converted for a Blu-ray says, in words, when its buffer is more than a Blu-ray
    /// player has, and where such video comes from; one over its level's is told as before (M6.1334).
    #[test]
    fn a_buffer_over_a_blu_ray_players_is_told_in_words() {
        use crate::i18n::{Language, set_current};
        use disccraft_build::BdBuffer;
        set_current(Language::Ja);
        let (asked, most) = ((20_000_000, 40_000_000), (40_000_000, 30_000_000));
        let text = super::bd_buffer_text(BdBuffer {
            asked,
            most,
            disc: true,
        });
        assert!(
            text.contains("20.00 Mbit/s で 40.00 Mbit")
                && text.contains("Blu-ray のプレーヤーの上限 40.00 Mbit/s で 30.00 Mbit")
                && text.contains("グラフィックスカード"),
            "{text}"
        );
        let (asked, most) = ((25_000_000, 9_011_200), (60_000_000, 7_340_032));
        let text = super::bd_buffer_text(BdBuffer {
            asked,
            most,
            disc: false,
        });
        assert!(
            text.contains("レベルの上限は 60.00 Mbit/s で 7.34 Mbit") && !text.contains("Blu-ray"),
            "{text}"
        );
    }

    /// M6.1278 (Encore: docs/encore-behavior.md 9.18): the Motion tab's None on a menu made from a PSD leaves black in
    /// the place of its bottom layer, its other layers over it, as Encore does (it went back to the whole PSD); Undo
    /// gives the video back.
    #[test]
    fn no_video_leaves_a_psd_menu_black_under_its_layers() {
        #![allow(clippy::unwrap_used)]
        use disccraft_project::{MenuBackground, MenuId};
        use serde_json::json;

        let dir = disccraft_test_support::TempDir::new("psd-no-video").unwrap();
        let psd = crate::sweep_tests::write_menu_psd(&dir);
        let mut window = crate::ui_test::Window::new();
        let imported = window.run("menu.import", json!({ "path": psd.to_string_lossy() }));
        let menu = MenuId(
            imported
                .get("menu")
                .and_then(serde_json::Value::as_u64)
                .unwrap(),
        );
        let background = |window: &crate::ui_test::Window| {
            let project = &window.app.session.project;
            project.menu(menu).unwrap().background.clone()
        };
        let document = background(&window).document().unwrap();
        let video = window
            .app
            .session
            .project
            .add_asset(&dir.join("loop.m2v"))
            .unwrap();
        window.app.set_background_video(menu, video, Some(5));
        let with_video = background(&window);
        assert_eq!(with_video.document(), Some(document));
        // The colour at (x, y) of the menu as the disc shows it, near `expected`.
        let shows = |window: &crate::ui_test::Window, (x, y): (usize, usize), expected: [u8; 3]| {
            let project = &window.app.session.project;
            let drawn = disccraft_menu::render_menu(project, project.menu(menu).unwrap()).unwrap();
            let at = (y * usize::from(drawn.width) + x) * 3;
            let pixel = drawn.rgb.get(at..at + 3).unwrap();
            pixel
                .iter()
                .zip(expected)
                .all(|(got, want)| got.abs_diff(want) <= 2)
        };

        window.app.still_background(menu);
        assert_eq!(
            background(&window),
            MenuBackground::Image {
                asset: document,
                without_bottom_layer: true,
                bottom: None,
            }
        );
        // Black where the PSD's Background (dark blue) was; its Star and the Play button over it.
        assert!(shows(&window, (20, 20), [0, 0, 0]));
        assert!(shows(&window, (60, 60), [255, 220, 0]));
        assert!(shows(&window, (100, 330), [255, 255, 255]));

        window.app.undo();
        assert_eq!(background(&window), with_video);
    }

    /// M6.1674: an MP4 that a DVD and a Blu-ray convert all the same (720 x 480 H.264 of square pixels, on a DVD project) is
    /// not looked through for pictures of another kind (each of its key pictures, M6.1503) when its properties are shown after
    /// a timeline of it is made and edited, nor for its DVD transcode's name: that tells only of a file that would go on as it
    /// is otherwise, and of one whose pixels are not square. Before, the Blu-ray status's tooltip, the project's check and that
    /// name each looked through it (on a slow drive, 100 ms a reading, the tooltip's about 90 seconds after the edit, M6.1660).
    /// M6.1688: its file opened slowly, the properties are looked at once it is read.
    #[test]
    fn a_file_converted_all_the_same_is_not_looked_through_for_pictures_of_another_kind() {
        #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
        use crate::i18n::tl;
        use disccraft_project::AssetId;
        use serde_json::json;
        let dir = disccraft_test_support::TempDir::new("kinds-not-looked").unwrap();
        let path = dir.join("film.mp4");
        let Some(ffmpeg) = disccraft_test_support::ffmpeg() else {
            eprintln!("ffmpeg not found; skipping");
            return;
        };
        let made = std::process::Command::new(&ffmpeg)
            .args(["-v", "error", "-nostdin", "-y", "-f", "lavfi", "-i"])
            .arg("testsrc2=size=720x480:rate=30000/1001:duration=5")
            .args([
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=500:sample_rate=48000:duration=5",
            ])
            .args([
                "-c:v", "libx264", "-g", "15", "-pix_fmt", "yuv420p", "-c:a", "aac",
            ])
            .arg(&path)
            .status();
        assert!(made.unwrap().success());
        let mut window = crate::ui_test::Window::new();
        window.app.language = crate::i18n::Language::En;
        window.app.new_project();
        // M6.1688: its file opened slowly, as on a busy computer (ended however the test ends).
        struct OpenedSlowly;
        impl Drop for OpenedSlowly {
            fn drop(&mut self) {
                disccraft_transcode::slow_opens_for_tests(
                    "kinds-not-looked",
                    std::time::Duration::ZERO,
                );
            }
        }
        let _slowly = OpenedSlowly;
        disccraft_transcode::slow_opens_for_tests(
            "kinds-not-looked",
            std::time::Duration::from_millis(300),
        );
        let asset = window.run("asset.import", json!({ "path": path }))["asset"]
            .as_u64()
            .unwrap();
        let made = window.run("timeline.create", json!({ "asset": asset }));
        let timeline = made["timeline"].as_u64().unwrap();
        window
            .app
            .select(crate::app::Selection::Asset(AssetId(asset)));
        // M6.1688: once it is read (the estimate, the check and the transcode status wait for it). Three passes went by before
        // that on a busy computer, and the asset's properties had no Blu-ray status yet.
        let _ = window.settle_media();
        let shown = window.shows(tl!("Blu-ray Transcode Status:"));
        let second = 254_016_000_000_i64;
        let chapter = json!({ "timeline": timeline, "time": 2 * second });
        let _ = window.run("timeline.addChapter", chapter);
        let _ = window.settle();
        let cache = dir.join("cache");
        std::fs::create_dir_all(&cache).unwrap();
        let statuses = disccraft_build::transcode_status(&window.app.session.project, Some(&cache));
        // (Not looked through yet: looking begins now, and goes on to its end before the folder goes.)
        let looked = !disccraft_transcode::look_at_kinds(&path);
        let began = std::time::Instant::now();
        while disccraft_transcode::looking_at_kinds(&path) {
            assert!(began.elapsed() < disccraft_test_support::LONGEST_WAIT);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(shown, "{:?}", window.shown);
        assert_eq!(
            statuses.get(&AssetId(asset)),
            Some(&disccraft_build::TranscodeStatus::Untranscoded)
        );
        assert!(!looked, "looked through for pictures of another kind");
    }
}

/// What Encore CS6 appends to a link field for the tracks its link selects (the First Play's are the disc's Set Audio /
/// Set Subtitle), in the interface's language: 「; A2, S1」 for audio track 2 and subtitle track 1, 「SX」 for subtitles
/// off (M6.1265, as Encore's fields show it), only the parts that are set (nothing when both are "no change").
pub(crate) fn streams_suffix(streams: disccraft_project::LinkStreams) -> String {
    streams_suffix_in(streams, crate::i18n::current())
}

/// [`streams_suffix`] as the interface in `language` shows it. M6.1304: Encore's English fields put ", " between the
/// destination and the numbers too ("b:Chapter 1, A3, SX"), its Japanese ones "; " (「ntsc:チャプター 1; A2, S1」).
pub(crate) fn streams_suffix_in(
    streams: disccraft_project::LinkStreams,
    language: crate::i18n::Language,
) -> String {
    let marks = streams_marks(streams);
    let separator = match language {
        crate::i18n::Language::En => ", ",
        crate::i18n::Language::Ja => "; ",
    };
    if marks.is_empty() {
        String::new()
    } else {
        format!("{separator}{marks}")
    }
}

/// The tracks a link selects as Encore's fields name them ("A2, S1", "SX" for subtitles off), empty when it selects
/// none.
fn streams_marks(streams: disccraft_project::LinkStreams) -> String {
    use disccraft_project::SubtitleDefault;
    let mut parts = Vec::new();
    if let Some(track) = streams.audio {
        parts.push(format!("A{track}"));
    }
    match streams.subtitle {
        SubtitleDefault::NoChange => {}
        SubtitleDefault::Off => parts.push("SX".to_owned()),
        SubtitleDefault::Stream(track) => parts.push(format!("S{track}")),
    }
    parts.join(", ")
}

#[cfg(test)]
mod long_list_tests {
    #![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

    use crate::app::Selection;
    use crate::ui_test::Window;
    use crate::workspace::Panel;
    use disccraft_project::{Link, TimelineId};
    use egui::accesskit::Role;
    use serde_json::json;

    /// Where the link field named `label` is.
    fn field(window: &Window, label: &str) -> egui::Rect {
        let (_, node) = window
            .told()
            .iter()
            .find(|(_, node)| node.role() == Role::ComboBox && node.label() == Some(label))
            .unwrap_or_else(|| panic!("no {label:?} field"));
        let at = node.bounds().unwrap();
        egui::Rect::from_min_max(
            egui::pos2(at.x0 as f32, at.y0 as f32),
            egui::pos2(at.x1 as f32, at.y1 as f32),
        )
    }

    /// The link targets the link fields were given in a pass with `events`.
    fn offered(window: &mut Window, events: Vec<egui::Event>) -> u64 {
        super::OFFERED.with(|offered| offered.set(0));
        let _ = window.pass(events);
        super::OFFERED.with(std::cell::Cell::get)
    }

    /// The texts painted in `rect`.
    fn texts_in(window: &Window, rect: egui::Rect) -> Vec<String> {
        window
            .shown
            .iter()
            .filter(|(_, at)| rect.contains(at.center()))
            .map(|(text, _)| text.clone())
            .collect()
    }

    fn first_play(window: &Window) -> Link {
        window.app.session.project.settings.first_play.clone()
    }

    /// M6.1411: a link field is given all its targets once it is in use (the pointer over it, the keyboard on it, its
    /// list open), and keeps them until the project changes; else only the one it shows, and it is drawn as with all.
    /// The Disc sheet's First Play lists every chapter of the project, and craft-ui's `Select` measures every option it
    /// is given, its list closed too, whenever they change: the first pass of the Disc panel and the first pass after a
    /// rename (which changes the names) took 0.1 to 0.2 s in a project of 4,000 chapters. Its list still lists them
    /// all, and picks.
    #[test]
    fn a_link_field_has_all_its_targets_only_while_in_use() {
        let mut window = Window::new();
        window.app.language = crate::i18n::Language::En;
        window.ctx.enable_accesskit();
        // The keys pass the UI runtime first, as in the app.
        window.runtime_keys = true;
        let timeline = window.timeline_with_video();
        for k in 1..30_i64 {
            let _ = window.run(
                "timeline.addChapter",
                json!({ "timeline": timeline, "time": k * 254_016_000_000_i64 }),
            );
        }
        window.app.select(Selection::None);
        window.app.show_panel(Panel::Disc);
        let _ = window.pass(vec![egui::Event::PointerGone]);
        let _ = window.settle();
        let targets = window.app.kept_link_targets(true).len();
        assert!(targets > 30, "{targets}");
        let fields = window
            .told()
            .iter()
            .filter(|(_, node)| {
                node.role() == Role::ComboBox
                    && matches!(
                        node.label(),
                        Some("First Play" | "Override" | "Title Button" | "Main Timeline")
                    )
            })
            .count();
        assert!(fields >= 4, "{fields}");
        let fields = u64::try_from(fields).unwrap();
        // Closed and not pointed at: the link each shows.
        let quiet = offered(&mut window, Vec::new());
        assert!(quiet <= fields, "{quiet} targets given to {fields} fields");
        let rect = field(&window, "First Play");
        let closed = texts_in(&window, rect);
        assert!(!closed.is_empty());

        // The pointer over it: all of them, and the field is as it was.
        let all = u64::try_from(targets).unwrap();
        let over = offered(&mut window, vec![egui::Event::PointerMoved(rect.center())]);
        assert!(over >= all, "{over} of {targets}");
        let _ = window.pass(Vec::new());
        assert_eq!(field(&window, "First Play"), rect);
        assert_eq!(texts_in(&window, rect), closed);
        // Kept with the pointer elsewhere (not measured again), until they change: a rename.
        let _ = window.pass(vec![egui::Event::PointerGone]);
        let kept = offered(&mut window, Vec::new());
        assert!(kept >= all, "{kept} of {targets} kept");
        let _ = window.run(
            "project.rename",
            crate::gui_params::rename("timeline", timeline, "Renamed"),
        );
        let renamed = offered(&mut window, Vec::new());
        assert!(renamed <= fields, "{renamed} after a rename");
        let _ = window.settle();
        assert_eq!(field(&window, "First Play"), rect);

        // Its list lists them all while open, the pointer over the list, and picks the last chapter.
        let _ = window.click_at(rect.center(), egui::PointerButton::Primary);
        let below = rect.center() + egui::vec2(0.0, rect.height() * 3.0);
        let open = offered(&mut window, vec![egui::Event::PointerMoved(below)]);
        assert!(open >= all, "{open} of {targets} in the open list");
        let _ = window.pass(vec![egui::Event::Text("Chapter 30".to_owned())]);
        let _ = window.settle();
        let (_, at) = window
            .shown
            .iter()
            .find(|(text, _)| text.starts_with("Renamed: Chapter 30 ("))
            .cloned()
            .unwrap_or_else(|| panic!("no chapter 30 in the list: {:?}", window.shown));
        let _ = window.click_at(at.center(), egui::PointerButton::Primary);
        let _ = window.settle();
        assert_eq!(
            first_play(&window),
            Link::Timeline {
                id: TimelineId(timeline),
                chapter: 29
            }
        );
        // A change, the pointer elsewhere: one each again.
        let _ = window.pass(vec![egui::Event::PointerGone]);
        let _ = window.run(
            "project.rename",
            crate::gui_params::rename("timeline", timeline, "Again"),
        );
        let quiet = offered(&mut window, Vec::new());
        assert!(quiet <= fields, "{quiet} after the pick and a rename");
        // The keyboard on it (here an accessibility client puts it there): all of them while it has it.
        let node = window
            .told()
            .iter()
            .find(|(_, node)| node.role() == Role::ComboBox && node.label() == Some("First Play"))
            .map(|(id, _)| *id)
            .unwrap();
        window.ask_of(node, egui::accesskit::Action::Focus);
        let focused = offered(&mut window, Vec::new());
        assert!(
            focused >= all,
            "{focused} of {targets} with the keyboard on it"
        );
    }
}

#[cfg(test)]
mod menu_override_tests {
    #![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

    use crate::app::Selection;
    use crate::ui_test::Window;
    use crate::workspace::Panel;
    use disccraft_project::{Link, MenuId, TimelineId};
    use egui::accesskit::Role;
    use serde_json::json;

    /// Whether the menu sheet's Override field is grey, and the tips told of the sheet's grey rows.
    fn menu_override(window: &mut Window) -> (bool, String) {
        let _ = window.settle();
        let (_, node) = window
            .told()
            .iter()
            .find(|(_, node)| node.role() == Role::ComboBox && node.label() == Some("Override"))
            .unwrap_or_else(|| panic!("no Override field"));
        let grey = node.is_disabled();
        let tips: Vec<&str> = window
            .told()
            .iter()
            .filter_map(|(_, node)| node.description())
            .collect();
        (grey, tips.join(" | "))
    }

    /// M6.1465 (docs/encore-behavior.md 9.116): as Encore's, a menu's Override is usable only while the menu ends: its
    /// end action plays a title and the menu is not held (a still menu's Hold Forever, Still here). Encore greys it
    /// with Hold Forever on even when the end action plays a timeline; DiscCraft let it be chosen. A value set before
    /// stays shown, grey.
    #[test]
    fn a_menus_override_waits_for_the_menu_to_end() {
        let mut window = Window::new();
        window.app.language = crate::i18n::Language::En;
        window.ctx.enable_accesskit();
        let timeline = window.timeline_with_video();
        let made = window.run("menu.create", json!({ "name": "Main" }));
        let menu = MenuId(made["menu"].as_u64().unwrap());
        window.app.select(Selection::Menu(menu));
        window.app.show_panel(Panel::Properties);

        // No end action: grey, with the old tip.
        let (grey, tip) = menu_override(&mut window);
        assert!(grey);
        assert!(tip.contains("Set the end action"), "{tip:?}");
        assert!(!tip.contains("Let the menu end first"), "{tip:?}");

        // A timeline at its end, the menu held (Still): grey still, and it says why.
        let link = Link::Timeline {
            id: TimelineId(timeline),
            chapter: 0,
        };
        window.app.set_menu_end_action(menu, &link);
        window.app.set_menu_duration(menu, None);
        let held = window.app.session.project.menu(menu).unwrap();
        assert!(held.end_action.plays_title() && held.hold_seconds().is_none());
        let (grey, tip) = menu_override(&mut window);
        assert!(grey, "a held menu's Override is grey");
        assert!(tip.contains("Let the menu end first"), "{tip:?}");

        // A duration: the menu ends, and the Override is usable.
        window.app.set_menu_duration(menu, Some(10));
        assert!(!menu_override(&mut window).0);
        window
            .app
            .session
            .project
            .menu_mut(menu)
            .unwrap()
            .override_link = Some(Link::Stop);

        // Held again: grey, the value kept and shown.
        window.app.set_menu_duration(menu, None);
        assert!(menu_override(&mut window).0);
        assert_eq!(
            window.app.session.project.menu(menu).unwrap().override_link,
            Some(Link::Stop)
        );
        let (_, node) = window
            .told()
            .iter()
            .find(|(_, node)| node.role() == Role::ComboBox && node.label() == Some("Override"))
            .unwrap();
        assert_eq!(node.value(), Some("Stop"));
    }

    /// M6.1615 (docs/encore-behavior.md 9.116, 9.143): as Encore's, the disc's Override is usable beside a first play
    /// that shows a menu that ends with a title, not only one that plays a title. While the menu is held (Still), it is
    /// grey and says why; beside a menu that ends with no title, grey with the first play's tip. Before, it was grey
    /// beside any menu.
    #[test]
    fn the_disc_override_is_usable_beside_a_menu_that_ends() {
        let mut window = Window::new();
        window.app.language = crate::i18n::Language::En;
        window.ctx.enable_accesskit();
        let timeline = window.timeline_with_video();
        let made = window.run("menu.create", json!({ "name": "Main" }));
        let menu = MenuId(made["menu"].as_u64().unwrap());
        let play = Link::Timeline {
            id: TimelineId(timeline),
            chapter: 0,
        };
        window.app.set_menu_end_action(menu, &play);
        window.app.set_menu_duration(menu, None);
        window.app.set_first_play(&Link::Menu {
            id: menu,
            button: None,
        });
        window.app.select(Selection::None);
        window.app.show_panel(Panel::Disc);
        let _ = window.pass(vec![egui::Event::PointerGone]);

        // Held (Still): grey, and it says why.
        let (grey, tip) = menu_override(&mut window);
        assert!(grey, "beside a held menu the Override is grey");
        assert!(tip.contains("Let the menu end first"), "{tip:?}");

        // A duration: the menu ends with the timeline, and the Override is usable.
        window.app.set_menu_duration(menu, Some(10));
        assert!(!menu_override(&mut window).0, "beside a menu that ends");

        // A menu that ends with Stop: grey, with the first play's tip.
        window.app.set_menu_end_action(menu, &Link::Stop);
        let (grey, tip) = menu_override(&mut window);
        assert!(grey);
        assert!(tip.contains("or to a menu that ends with one"), "{tip:?}");

        // A timeline as the first play: usable, as before.
        window.app.set_first_play(&play);
        assert!(!menu_override(&mut window).0);
    }
}

#[cfg(test)]
mod disc_last_menu_tests {
    #![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

    use crate::app::Selection;
    use crate::flowchart::{NodeId, Port};
    use crate::ui_test::Window;
    use crate::workspace::Panel;
    use disccraft_project::{Link, TimelineId};
    use egui::accesskit::Role;

    const WHY: &str =
        "No menu has played yet when the disc starts, so there is no last menu to go back to";

    /// The screen box of the accessibility node `node`.
    fn bounds(node: &egui::accesskit::Node) -> egui::Rect {
        let at = node.bounds().unwrap();
        egui::Rect::from_min_max(
            egui::pos2(at.x0 as f32, at.y0 as f32),
            egui::pos2(at.x1 as f32, at.y1 as f32),
        )
    }

    /// The Disc sheet's link field `label`: its box, and the box of its ▶ (the "Link" button on its row).
    fn field(window: &Window, label: &str) -> (egui::Rect, egui::Rect) {
        let (_, node) = (window.told().iter())
            .find(|(_, node)| node.role() == Role::ComboBox && node.label() == Some(label))
            .unwrap_or_else(|| panic!("no {label} field"));
        let field = bounds(node);
        let arrow = (window.told().iter())
            .filter(|(_, node)| node.role() == Role::Button && node.label() == Some("Link"))
            .map(|(_, node)| bounds(node))
            .find(|arrow| field.y_range().contains(arrow.center().y))
            .unwrap_or_else(|| panic!("no ▶ beside {label}"));
        (field, arrow)
    }

    /// The last node named `name`: whether it is grey, and its description (the tip of a grey row).
    fn row(window: &Window, name: &str) -> (bool, String) {
        let node = window
            .told_as(name)
            .unwrap_or_else(|| panic!("no {name:?}: {:?}", window.shown));
        (
            node.is_disabled(),
            node.description().unwrap_or_default().to_owned(),
        )
    }

    fn close(window: &mut Window) {
        let _ = window.press(egui::Key::Escape, egui::Modifiers::NONE);
        let _ = window.pass(vec![egui::Event::PointerGone]);
        let _ = window.settle();
    }

    /// The disc's First Play and Override.
    fn disc_links(window: &Window) -> (Link, Option<Link>) {
        let settings = &window.app.session.project.settings;
        (
            settings.first_play.clone(),
            settings.first_play_override.clone(),
        )
    }

    /// A window with a timeline that the First Play plays (`start`), the Disc sheet shown.
    fn disc_sheet() -> (Window, u64, Link) {
        let mut window = Window::new();
        window.app.language = crate::i18n::Language::En;
        window.ctx.enable_accesskit();
        let timeline = window.timeline_with_video();
        let start = Link::Timeline {
            id: TimelineId(timeline),
            chapter: 0,
        };
        // (The commands leave the First Play not set; the window sets it to the first timeline made.)
        window.app.set_first_play(&start);
        window.app.select(Selection::None);
        window.app.show_panel(Panel::Disc);
        let _ = window.pass(vec![egui::Event::PointerGone]);
        let _ = window.settle();
        assert_eq!(disc_links(&window), (start.clone(), None));
        (window, timeline, start)
    }

    /// The field `label`'s list: Last menu is there, and neither a click on it nor the keys (the list open, the arrow
    /// keys towards it: Not set, Stop, Last menu, the chapter First Play plays; Enter) choose it.
    fn not_in_the_list(window: &mut Window, label: &str, start: &Link) {
        let before = disc_links(window);
        let (at, _) = field(window, label);
        let _ = window.click_at(at.center(), egui::PointerButton::Primary);
        let (_, last) = (window.shown.iter())
            .find(|(text, rect)| text == "Last menu" && rect.top() >= at.top())
            .cloned()
            .unwrap_or_else(|| panic!("{label}: no Last menu in the list: {:?}", window.shown));
        let _ = window.click_at(last.center(), egui::PointerButton::Primary);
        assert_eq!(disc_links(window), before, "{label}: the list's Last menu");
        close(window);
        let id = (window.told().iter())
            .find(|(_, node)| node.role() == Role::ComboBox && node.label() == Some(label))
            .map(|(id, _)| *id)
            .unwrap();
        window.ask_of(id, egui::accesskit::Action::Focus);
        let _ = window.press(egui::Key::Space, egui::Modifiers::NONE);
        let (key, times) = match label {
            "First Play" => (egui::Key::ArrowUp, 1),
            _ => (egui::Key::ArrowDown, 2),
        };
        for _ in 0..times {
            let _ = window.press(key, egui::Modifiers::NONE);
        }
        let _ = window.press(egui::Key::Enter, egui::Modifiers::NONE);
        let keyed = disc_links(window);
        assert!(
            keyed.0 != Link::LastMenu && keyed.1 != Some(Link::LastMenu),
            "{label}: the keys chose Last menu"
        );
        close(window);
        window.app.set_first_play(start);
        let _ = window.app.run_link_command_pub(
            "nav.setFirstPlayOverride",
            serde_json::json!({}),
            &Link::NotSet,
        );
        let _ = window.settle();
        assert_eq!(disc_links(window), before, "{label}");
    }

    /// The field `label`'s ▶: Last menu is grey with why, not pasted, and a click on it sets nothing.
    fn not_in_the_arrow(window: &mut Window, label: &str) {
        let before = disc_links(window);
        let (_, arrow) = field(window, label);
        window.app.link_clipboard = Some(Link::LastMenu);
        let _ = window.click_at(arrow.center(), egui::PointerButton::Primary);
        assert_eq!(row(window, "Last menu"), (true, WHY.to_owned()), "{label}");
        assert!(row(window, "Paste").0, "{label}: Last menu is not pasted");
        let (_, last) = (window.shown.iter())
            .rfind(|(text, _)| text == "Last menu")
            .cloned()
            .unwrap();
        let _ = window.click_at(last.center(), egui::PointerButton::Primary);
        assert_eq!(disc_links(window), before, "{label}: the ▶'s Last menu");
        close(window);
    }

    /// The link the dialog has chosen, while it is open.
    fn chosen(window: &Window) -> Option<Link> {
        (window.app.link_dialog.as_ref()).map(|dialog| dialog.chosen.clone())
    }

    /// Specify Link… of the field `label`: Last menu is grey with why; neither its click nor Enter in the filter
    /// chooses it.
    fn not_in_the_dialog(window: &mut Window, label: &str) {
        let before = disc_links(window);
        let (_, arrow) = field(window, label);
        let _ = window.click_at(arrow.center(), egui::PointerButton::Primary);
        let _ = window.click("Specify Link…");
        let was = chosen(window);
        assert!(was.is_some(), "{label}: no dialog");
        assert_eq!(row(window, "Last menu"), (true, WHY.to_owned()), "{label}");
        let _ = window.click("Last menu");
        assert_eq!(chosen(window), was, "{label}: the dialog's Last menu");
        let _ = window.type_into("Filter", "Last menu");
        let entered = chosen(window);
        assert_ne!(
            entered,
            Some(Link::LastMenu),
            "{label}: Enter in the filter"
        );
        if entered.is_some() {
            let _ = window.click("Cancel");
        }
        assert!(window.app.link_dialog.is_none());
        assert_eq!(disc_links(window), before, "{label}");
    }

    /// M6.1567 (docs/encore-behavior.md 9.116; the user's decision of 2026-12-26): as Encore's, the disc's First Play and
    /// Override do not take Return to Last Menu (Last menu): it is grey in the field's list, its ▶ (and is not pasted)
    /// and Specify Link…, with why, and the mouse, the keys and Enter in the dialog's filter pass it by. DiscCraft let it
    /// be chosen.
    #[test]
    fn the_discs_first_play_and_override_have_no_last_menu() {
        let (mut window, _, start) = disc_sheet();
        for label in ["First Play", "Override"] {
            not_in_the_list(&mut window, label, &start);
            not_in_the_arrow(&mut window, label);
            not_in_the_dialog(&mut window, label);
        }
    }

    /// M6.1567: another field (a timeline's End Action) still takes Last menu, and so do the commands of the disc's
    /// fields; a project that has it there (one saved before) keeps it, shown in the field.
    #[test]
    fn the_last_menu_stays_where_it_was() {
        let (mut window, timeline, start) = disc_sheet();
        window.app.open_link_dialog_for(
            Port::EndAction(NodeId::Timeline(TimelineId(timeline))),
            &Link::NotSet,
        );
        let _ = window.settle();
        assert!(!row(&window, "Last menu").0);
        let _ = window.click("Last menu");
        assert_eq!(chosen(&window), Some(Link::LastMenu));
        let _ = window.click("Cancel");

        let shown = |window: &Window, label: &str| {
            (window.told().iter())
                .find(|(_, node)| node.role() == Role::ComboBox && node.label() == Some(label))
                .and_then(|(_, node)| node.value())
                .map(str::to_owned)
        };
        window.app.set_first_play(&Link::LastMenu);
        let _ = window.settle();
        assert_eq!(disc_links(&window), (Link::LastMenu, None));
        assert_eq!(shown(&window, "First Play").as_deref(), Some("Last menu"));
        window.app.set_first_play(&start);
        let _ = window.app.run_link_command_pub(
            "nav.setFirstPlayOverride",
            serde_json::json!({}),
            &Link::LastMenu,
        );
        let _ = window.settle();
        assert_eq!(shown(&window, "Override").as_deref(), Some("Last menu"));
        assert_eq!(disc_links(&window), (start, Some(Link::LastMenu)));
    }
}

#[cfg(test)]
mod first_play_tests {
    use super::streams_suffix_in;
    use crate::i18n::Language;
    use disccraft_project::{LinkStreams, SubtitleDefault};

    #[test]
    fn the_first_play_field_names_the_set_streams() {
        let suffix = |streams| streams_suffix_in(streams, Language::Ja);
        let mut streams = LinkStreams::default();
        assert_eq!(suffix(streams), "");
        streams.audio = Some(2);
        streams.subtitle = SubtitleDefault::Stream(1);
        // As read in Encore CS6: 「ntsc:チャプター 1; A2, S1」.
        assert_eq!(suffix(streams), "; A2, S1");
        streams.audio = None;
        assert_eq!(suffix(streams), "; S1");
        // M6.1265: subtitles off, as Encore's fields show it.
        streams.subtitle = SubtitleDefault::Off;
        assert_eq!(suffix(streams), "; SX");
    }

    /// M6.1304: Encore's English fields separate the numbers from the destination with ", " ("b:Chapter 1, A3, SX",
    /// docs/encore-behavior.md 9.46 and 9.49), its Japanese ones with "; ".
    #[test]
    fn the_english_fields_separate_the_numbers_with_a_comma() {
        let streams = LinkStreams {
            audio: Some(3),
            subtitle: SubtitleDefault::Off,
        };
        assert_eq!(streams_suffix_in(streams, Language::En), ", A3, SX");
        assert_eq!(streams_suffix_in(streams, Language::Ja), "; A3, SX");
        let subtitle = LinkStreams {
            audio: None,
            subtitle: SubtitleDefault::Stream(2),
        };
        assert_eq!(streams_suffix_in(subtitle, Language::En), ", S2");
        assert_eq!(streams_suffix_in(LinkStreams::default(), Language::En), "");
    }

    /// M6.1304: as Encore's, a playlist's list of items shows no audio and subtitle numbers ("a:Chapter 1",
    /// docs/encore-behavior.md 9.46); the row's tip names them.
    #[test]
    #[allow(clippy::unwrap_used)]
    fn a_playlists_list_shows_no_numbers() {
        use crate::app::Selection;
        use crate::ui_test::Window;
        use serde_json::json;
        let mut window = Window::new();
        window.app.language = Language::En;
        let timeline = window.timeline_with_video();
        let made = window.run("playlist.create", json!({ "name": "Tour" }));
        let playlist = made
            .get("playlist")
            .and_then(serde_json::Value::as_u64)
            .unwrap();
        let _ = window.run(
            "playlist.addItem",
            json!({ "playlist": playlist, "timeline": timeline, "audio": 2, "subtitle": 3 }),
        );
        let streams = window
            .app
            .session
            .project
            .playlists
            .values()
            .next()
            .unwrap();
        assert_eq!(super::streams_marks(streams.item_streams_of(0)), "A2, S3");
        window.app.select(Selection::Playlist(playlist));
        let _ = window.settle();
        let shown: Vec<&str> = window.shown.iter().map(|(text, _)| text.as_str()).collect();
        assert!(shown.iter().any(|text| text.starts_with("1 ")), "{shown:?}");
        assert!(!shown.iter().any(|text| text.contains("A2")), "{shown:?}");
    }

    /// M6.1304: as Encore's, the Title button's ▶ lists every chapter of a timeline (none of which it takes); a field
    /// that takes chapters lists those it takes, and one that takes the timeline's start only, that one.
    #[test]
    #[allow(clippy::unwrap_used)]
    fn the_title_buttons_menu_lists_every_chapter() {
        use disccraft_project::{Link, Project, Tick};
        let mut project = Project::default();
        let video = project.add_asset(std::path::Path::new("main.m2v")).unwrap();
        let timeline = project.add_timeline(video, None).unwrap();
        let _ = project
            .add_chapter(timeline, Tick(254_016_000_000), None)
            .unwrap();
        let chapter = |chapter| Link::Timeline {
            id: timeline,
            chapter,
        };
        let listed = |targets: &[(String, Link)], title_button| -> Vec<Link> {
            super::menu_chapters(&project, targets, timeline, title_button)
                .into_iter()
                .map(|(_, link)| link)
                .collect()
        };
        let starts: Vec<(String, Link)> = crate::menu_editor::link_targets(&project, false)
            .into_iter()
            .filter(|(_, link)| link.suits_title_button())
            .collect();
        assert_eq!(listed(&starts, false), [chapter(0)]);
        assert_eq!(listed(&starts, true), [chapter(0), chapter(1)]);
        let every = crate::menu_editor::link_targets(&project, true);
        assert_eq!(listed(&every, false), [chapter(0), chapter(1)]);
        // A timeline the field does not take at all is not listed.
        assert!(listed(&[], true).is_empty());
    }
}

/// スライドのパン（Encore のエフェクトの「パン」）の表示名。
fn slide_pan_label(pan: disccraft_project::SlidePan) -> &'static str {
    use disccraft_project::SlidePan;
    // M6.1273: Encore's sixteen, by where the frame goes over the picture.
    match pan {
        SlidePan::None => tl!("None"),
        SlidePan::Up => tl!("North to South"),
        SlidePan::Right => tl!("East to West"),
        SlidePan::Down => tl!("South to North"),
        SlidePan::Left => tl!("West to East"),
        SlidePan::NorthwestToSoutheast => tl!("Northwest to Southeast"),
        SlidePan::NortheastToSouthwest => tl!("Northeast to Southwest"),
        SlidePan::SoutheastToNorthwest => tl!("Southeast to Northwest"),
        SlidePan::SouthwestToNortheast => tl!("Southwest to Northeast"),
        SlidePan::NorthToCenter => tl!("North to Center"),
        SlidePan::EastToCenter => tl!("East to Center"),
        SlidePan::SouthToCenter => tl!("South to Center"),
        SlidePan::WestToCenter => tl!("West to Center"),
        SlidePan::NorthwestToCenter => tl!("Northwest to Center"),
        SlidePan::NortheastToCenter => tl!("Northeast to Center"),
        SlidePan::SoutheastToCenter => tl!("Southeast to Center"),
        SlidePan::SouthwestToCenter => tl!("Southwest to Center"),
    }
}

/// スライドのズーム（Encore のエフェクトの「ズーム」）の表示名。
fn slide_zoom_label(zoom: disccraft_project::SlideZoom) -> &'static str {
    match zoom {
        disccraft_project::SlideZoom::In => tl!("Zoom In"),
        disccraft_project::SlideZoom::Out => tl!("Zoom Out"),
        disccraft_project::SlideZoom::None => tl!("None"),
    }
}

#[cfg(test)]
mod category_tests {
    use super::media_category;
    use crate::i18n::tl;
    use disccraft_project::AssetKind;

    /// M6.319: Encore's media category: a video file with sound is "Video and audio" (h264_aac.mp4: ビデオと
    /// オーディオ), one without "Video" (ntsc.m2v: ビデオ); the other kinds whatever their sound.
    #[test]
    fn a_video_without_sound_is_video() {
        assert_eq!(
            media_category(AssetKind::Video, true),
            tl!("Video and audio")
        );
        assert_eq!(media_category(AssetKind::Video, false), tl!("Video"));
        assert_eq!(tl!("Video"), "ビデオ");
        assert_eq!(media_category(AssetKind::Audio, false), tl!("Audio"));
        assert_eq!(media_category(AssetKind::Image, true), tl!("Still image"));
    }
}
