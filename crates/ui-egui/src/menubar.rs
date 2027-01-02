//! メニューバーとキーボードショートカットの実行（[docs/ui-parity.md](../../../docs/ui-parity.md) §3.1）。
//!
//! メニューの並び（ファイル / 編集 / オブジェクト / メニュー / タイムライン / 表示 / ウィンドウ / ヘルプ）とキーの割り当ては
//! Encore の既定に合わせる。キーとメニューは同じ [`Action`] を通り、[`DiscCraftApp::run_action`] で実行する。

use crate::DiscCraftApp;
use crate::actions::{Action, pasted_text, pressed_actions};
use crate::app::Selection;
use crate::i18n::{Language, tl, tlf};
use crate::menu_editor::HighlightPreview;
use crate::menu_model::{self, Commands, MenuCommand, MenuSink, ModelSink, layout_label};
use crate::track_dialog::TrackKind;
use crate::workspace::Panel;
use craft_menu::{Gate, ItemRole, LayoutOptions, MenuBarUi, MenuRole, Platforms, Target};

use crate::orient::OrientChange;
use disccraft_build::OutputKind;
use disccraft_project::{Align, Arrange, Axis};
use egui::Ui;

/// M6.1305: View ▸ Show Menu Image and Show Normal / Selected / Activated Subpicture, grey (and their keys doing
/// nothing) unless the Menu Viewer is the panel in use ([`DiscCraftApp::highlight_views_usable`]).
pub(crate) fn highlight_view(action: Action) -> bool {
    matches!(
        action,
        Action::ShowMenuImage | Action::ShowNormal | Action::ShowSelected | Action::ShowActivated
    )
}

/// M6.1272: the Edit menu's rows that are grey while the Properties panel is the one in use (Encore CS6: all but Undo,
/// Redo, History and Preferences), whose keys then do nothing. M6.1692: the Flowchart's and the Monitor's too
/// ([`DiscCraftApp::edit_rows_shut`]).
pub(crate) fn greyed_in_properties(action: Action) -> bool {
    matches!(
        action,
        Action::Cut
            | Action::Copy
            | Action::Paste
            | Action::PasteAsSubpicture
            | Action::Duplicate
            | Action::UpdateMarkersFromSource
            | Action::RippleDelete
            | Action::Rename
            | Action::Clear
            | Action::EditOriginal
            | Action::EditMenuInPhotoCraft
            | Action::SelectAll
            | Action::DeselectAll
    )
}

/// M6.1706 (Encore CS6, docs/encore-behavior.md 9.160): the panels in use where every row of Encore's Object menu is
/// grey and its keys do nothing, whatever is chosen (measured; the Menu Viewer and the Layers panel use them, the panels
/// not measured are as before).
const OBJECT_ROWS_SHUT_IN: [Panel; 10] = [
    Panel::Project,
    Panel::Menus,
    Panel::Timelines,
    Panel::Build,
    Panel::Properties,
    Panel::Character,
    Panel::Metadata,
    Panel::Library,
    Panel::Styles,
    Panel::TimelineViewer,
];

/// M6.1706: whether `action` is a row of the Object menu ([`DiscCraftApp::object_items`]).
pub(crate) fn object_row(action: Action) -> bool {
    matches!(
        action,
        Action::ConvertToButton
            | Action::ConvertToReplacementLayer
            | Action::ConvertToObject
            | Action::CreateSubpicture
            | Action::ThreadText
            | Action::UnthreadText
            | Action::SpecifyLink
            | Action::DropShadow
            | Action::FlipHorizontal
            | Action::FlipVertical
            | Action::Rotate180
            | Action::RotateClockwise
            | Action::RotateCounterClockwise
            | Action::BringToFront
            | Action::BringForward
            | Action::SendBackward
            | Action::SendToBack
            | Action::AlignLeft
            | Action::AlignHorizontalCenter
            | Action::AlignRight
            | Action::AlignTop
            | Action::AlignVerticalCenter
            | Action::AlignBottom
            | Action::AlignToSafeArea
            | Action::DistributeVertically
            | Action::DistributeHorizontally
            | Action::DistributeToSafeArea
    )
}

/// M6.1706: the Object menu's rows written to `sink`, every one grey that [`DiscCraftApp::object_row_shut`] says is.
struct ShutObjectRows<'a> {
    sink: &'a mut dyn MenuSink,
    app: &'a DiscCraftApp,
}

impl MenuSink for ShutObjectRows<'_> {
    fn action(&mut self, action: Action, enabled: bool) {
        self.sink
            .action(action, enabled && !self.app.object_row_shut(action));
    }
    fn action_as(&mut self, label: &str, action: Action, enabled: bool) {
        self.sink
            .action_as(label, action, enabled && !self.app.object_row_shut(action));
    }
    fn check(&mut self, action: Action, checked: bool) {
        self.sink
            .check_if(action, checked, !self.app.object_row_shut(action));
    }
    fn check_if(&mut self, action: Action, checked: bool, enabled: bool) {
        self.sink.check_if(
            action,
            checked,
            enabled && !self.app.object_row_shut(action),
        );
    }
    fn command(&mut self, label: String, command: MenuCommand, enabled: bool, radio: Option<bool>) {
        self.sink.command(label, command, enabled, radio);
    }
    fn note(&mut self, text: &str) {
        self.sink.note(text);
    }
    fn separator(&mut self) {
        self.sink.separator();
    }
    fn submenu(&mut self, label: &str, enabled: bool, build: &mut dyn FnMut(&mut dyn MenuSink)) {
        let app = self.app;
        self.sink.submenu(label, enabled, &mut |sink| {
            build(&mut ShutObjectRows { sink, app });
        });
    }
}

/// The room around each menu's name in the bar.
const MENU_NAME_PADDING: egui::Vec2 = egui::vec2(9.0, 3.0);

/// 状態を持つビュー（タイムラインのズームと再生ヘッド）への依頼。次にそのビューを描くときに取り出す。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ViewRequest {
    /// ズームイン（正）/ ズームアウト（負）の段の数（M6.1742: 1 回のパスに何度押しても、その分だけ。前はズームインと
    /// ズームアウトの 1 つずつで、何度押しても 1 段）。
    Zoom(i32),
    /// 全体をウィンドウに合わせる。
    Fit,
    /// 再生ヘッドの位置にチャプターポイントを追加する。
    AddChapterPoint,
    /// 選択中のチャプターポイントを消去する。
    Clear,
}

impl DiscCraftApp {
    /// メニューバーを描き、このフレームで押されたショートカットと選ばれた項目を実行する。メニューは craft-menu で
    /// 描く（M16.4。ほかの Crafting Apps と同じ見た目と操作、Alt か F10 でキーボードから）。
    pub(crate) fn menu_bar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        // Ctrl+V の文字列は、貼り付けのイベントが消費される前に取っておく。
        let pasted = pasted_text(&ctx);
        // While a menu is open or the keyboard is on the bar (Alt, F10), the keys drive the bar.
        let bar_has_keys = craft_menu::bar::is_open(&ctx) || craft_menu::bar::is_focused(&ctx);
        let mut pressed = if bar_has_keys {
            Vec::new()
        } else {
            pressed_actions(&ctx)
        };
        if pressed.contains(&Action::Paste) {
            self.pasted_text = pasted;
        }
        // M9.55: the shortcuts pressed in a panel's own OS window in the last frame.
        pressed.append(&mut self.queued_actions);
        // M6.1374: Ctrl+7 (View ▸ Show Button Routing) only while the Menu Viewer is the panel in use, as in Encore
        // (encore-behavior.md 6.4, like Ctrl+2 to Ctrl+5). The View menu's row works anywhere (Encore not seen there).
        if !self.highlight_views_usable() {
            pressed.retain(|action| *action != Action::ShowRouting);
        }
        let modal = ctx.memory(|memory| memory.top_modal_layer().is_some())
            || craft_ui::runtime::overlay::any_open(
                &ctx,
                craft_ui::runtime::overlay::OpenFilter::Modal,
            );
        // M6.969: the window behind a dialog takes no shortcut, as its menus take no click: Ctrl+M made a menu there,
        // also while a build ran. The start screen's own choices keep theirs.
        if modal {
            // (M6.1768: not up yet while the question about unsaved work is.)
            let start =
                self.welcome.open && self.welcome.new_project.is_none() && !self.recovery.asks();
            pressed.retain(|action| {
                start
                    && matches!(
                        action,
                        Action::NewProject | Action::OpenProject | Action::Exit
                    )
            });
        }

        if !modal && !bar_has_keys {
            self.workspace_keys(&ctx);
            // M6.1413: a new timeline's Timeline Viewer, in front by now.
            if let Some(panel) = self.keyboard_soon.take() {
                self.keyboard_to = Some(panel);
            }
            self.panel_step_keys(&ctx);
        }

        // The rows chosen in the menus the last frame showed come back from the UI runtime as fired commands (M9.54);
        // each names a row of the menus as that frame laid them out.
        let fired = std::mem::take(&mut self.fired_menu);
        let mut chosen: Vec<MenuCommand> = fired
            .iter()
            .filter_map(|command| self.menu_commands.get(command).cloned())
            .collect();
        let mut commands = Commands::default();
        let model = self.menu_model(&mut commands);
        let options = LayoutOptions::new("DiscCraft").label(&layout_label);
        let gate = Gate::default()
            .modal(modal)
            .text_editing(ctx.text_edit_focused());
        if let Some(native) = self.native_menu.as_mut() {
            // macOS: the system's menu bar, kept up to date with what the menus show.
            native.set_gate(gate);
            let key = craft_ui::contract::Tracked::new(model.clone());
            let _ = native.sync_with(&key, || craft_menu::mac_layout(&model, &options));
            chosen.extend(
                native
                    .take_clicks(&ctx)
                    .iter()
                    .filter_map(|command| commands.get(command).cloned()),
            );
        } else {
            let laid_out = craft_menu::layout(&model, Target::current(), &options).bar;
            if *self.menu_bar_model != laid_out {
                self.menu_bar_model.edit(|bar| *bar = laid_out);
            }
            // Room around the menus' names, as before (the names were packed together).
            crate::theme::button_padding(ui, MENU_NAME_PADDING);
            // M6.1578: where it is, for a press there that takes the keyboard from a field (`bar_takes_typing`).
            let top = ui.cursor().top();
            let _ = MenuBarUi::new(&self.menu_bar_model)
                .keyboard(!gate.modal)
                .show(ui);
            let across = ui.max_rect().x_range();
            self.menu_bar_rect = Some(egui::Rect::from_x_y_ranges(across, top..=ui.cursor().top()));
        }
        self.menu_commands = commands;

        let mut run: Vec<MenuCommand> = pressed.into_iter().map(MenuCommand::Action).collect();
        run.extend(chosen);
        for command in run {
            // M6.1578 (docs/encore-behavior.md 9.138): with what is typed in a field held for the bar.
            if self.typing_held {
                self.run_held_bar_row(ui, command);
            } else {
                self.run_menu_command(ui, command);
            }
        }
        // M6.1696: the text of a Ctrl+V is its paste's alone. One that no paste took (in another panel, behind a dialog, or
        // a row copied here pasted) stayed, and a later Edit ▸ Paste from the bar pasted the buttons it held, copied in
        // another DiscCraft before, in the place of those copied here since.
        self.pasted_text = None;
        self.bar_lets_typing_go(&ctx);
        if let Some((timeline, track)) = self.subtitle_export.take() {
            self.export_subtitles(timeline, track);
        }
    }

    /// Puts the menus in macOS's menu bar (craft-menu's native menus, as the other Crafting Apps have them). Call it
    /// once, on the main thread, from eframe's creator closure. Elsewhere, or when AppKit refuses, nothing happens and
    /// the menus stay in the window.
    pub fn install_native_menu(&mut self, ctx: &egui::Context) {
        #[cfg(target_os = "macos")]
        {
            let mut commands = Commands::default();
            let model = self.menu_model(&mut commands);
            let options = LayoutOptions::new("DiscCraft").label(&layout_label);
            self.native_menu =
                craft_menu::mac::install(ctx, &craft_menu::mac_layout(&model, &options).bar);
        }
        #[cfg(not(target_os = "macos"))]
        let _ = ctx;
    }

    /// The key equivalents the macOS menu bar took, given back to egui as the key presses they were (eframe's
    /// `raw_input_hook`).
    pub fn native_menu_input(&mut self, ctx: &egui::Context) {
        if let Some(native) = self.native_menu.as_mut() {
            native.poll(ctx);
        }
    }

    /// The menu bar's model, before the layout: the menus in Encore's order (File, Edit, Object, Menu, Timeline, View,
    /// Window, Help), with the roles craft-menu's layouts place them by.
    pub(crate) fn menu_model(&self, commands: &mut Commands) -> craft_menu::MenuBar {
        let menus = vec![
            self.top_menu(commands, tl!("File"), MenuRole::File, Self::file_menu),
            self.top_menu(commands, tl!("Edit"), MenuRole::Edit, Self::edit_menu),
            self.top_menu(commands, tl!("Object"), MenuRole::Other, Self::object_menu),
            self.top_menu(commands, tl!("Menu"), MenuRole::Other, Self::menu_menu),
            self.top_menu(
                commands,
                tl!("Timeline"),
                MenuRole::Other,
                Self::timeline_menu,
            ),
            self.top_menu(commands, tl!("View"), MenuRole::View, Self::view_menu),
            self.top_menu(commands, tl!("Window"), MenuRole::Window, Self::window_menu),
            self.top_menu(commands, tl!("Help"), MenuRole::Help, Self::help_menu),
        ];
        menu_model::bar(menus)
    }

    /// One top-level menu: `rows` writes its rows.
    fn top_menu(
        &self,
        commands: &mut Commands,
        title: &str,
        role: MenuRole,
        rows: fn(&Self, &mut dyn MenuSink),
    ) -> craft_menu::Menu {
        let mut sink = ModelSink::new(commands);
        rows(self, &mut sink);
        sink.menu(title, role)
    }

    /// Runs what a menu row or a shortcut chose.
    pub(crate) fn run_menu_command(&mut self, ui: &Ui, command: MenuCommand) {
        match command {
            MenuCommand::Action(action) => self.run_action(ui, action),
            MenuCommand::OpenRecent(path) => {
                self.confirm_or_run(ui.ctx(), crate::confirm::PendingAction::OpenRecent(path));
            }
            MenuCommand::Workspace(id) => self.set_workspace(id),
            MenuCommand::NewWorkspace => self.new_workspace = Some(String::new()),
            MenuCommand::DeleteWorkspace(name) => self.delete_workspace(&name),
            MenuCommand::ResetWorkspace => self.reset_workspace(),
            MenuCommand::Language(language) => self.set_language(language),
            MenuCommand::History { undo, steps } => {
                if steps > 0 {
                    let command = if undo { "edit.undo" } else { "edit.redo" };
                    let _ = self.run_command(command, serde_json::json!({ "steps": steps }));
                }
            }
            MenuCommand::Render(what) => self.start_render(what),
            MenuCommand::CreateTimeline(asset) => self.create_timeline(asset),
            MenuCommand::ExportSubtitles(timeline, track) => {
                self.subtitle_export = Some((timeline, track));
            }
        }
    }

    fn file_menu(&self, m: &mut dyn MenuSink) {
        m.submenu(tl!("New"), true, &mut |m| {
            m.action(Action::NewProject, true);
            m.action(Action::NewMenu, true);
            m.action(Action::NewPopupMenu, true);
            // M6.579: with no video selected, an empty timeline (Encore).
            m.action(Action::NewTimeline, true);
            m.action(Action::NewSlideshow, true);
            m.action(Action::NewPlaylist, true);
            let timeline = matches!(self.selection, Selection::Timeline(_));
            m.action(Action::NewChapterPlaylist, timeline);
            // M6.1269: as in Encore, last, and only while the Project panel is the one in use.
            m.separator();
            m.action(Action::NewFolder, self.active_panel == Some(Panel::Project));
        });
        m.action(Action::OpenProject, true);
        m.separator();
        m.action(Action::CloseProject, true);
        // Encore: 閉じる（使っているビューアに出ているものを閉じる。M6.1307: ほかのパネルを使っているときは灰色）。
        m.action(Action::CloseViewer, self.viewer_to_close().is_some());
        m.action(Action::Save, true);
        m.action(Action::SaveAs, true);
        m.separator();
        m.submenu(tl!("Import"), true, &mut |m| {
            m.action(Action::ImportAsset, true);
            m.action(Action::ImportMenu, true);
            m.action(Action::ImportPopupMenu, true);
            // メニューページはビューアに開いているメニューのページになる。
            m.action(Action::ImportMenuPage, self.viewer_menu().is_some());
            m.action(Action::ImportTimeline, true);
            m.action(Action::ImportBluray, true);
            m.action(Action::ImportSlideshow, true);
        });
        // Encore: アセットを置き換え… / アセットを検索…（選んだアセットに。検索はファイルが見つからないときだけ）。
        let chosen_asset = match self.selection {
            Selection::Asset(id) => self.session.project.assets.get(&id),
            _ => None,
        };
        m.action(Action::ReplaceAsset, chosen_asset.is_some());
        m.action(
            Action::LocateAsset,
            chosen_asset.is_some_and(|asset| asset.offline),
        );
        m.separator();
        // Encore: トランスコード ▸ トランスコード設定… / 今すぐトランスコード / オリジナルに戻す（選んだアセットに）。
        m.submenu(tl!("Transcode"), true, &mut |m| {
            use crate::project_panel::TranscodeState;
            let idle = !self.build_job.is_running() && !self.transcode_job.is_running();
            let state = match self.selection {
                Selection::Asset(id) => self.transcode_state(id),
                _ => None,
            };
            let any = self
                .session
                .project
                .assets
                .keys()
                .any(|id| self.transcode_state(*id) == Some(TranscodeState::Untranscoded));
            let settable =
                matches!(self.selection, Selection::Asset(id) if self.has_transcode_settings(id));
            m.action(Action::TranscodeSettings, settable);
            m.action(
                Action::TranscodeNow,
                idle && state == Some(TranscodeState::Untranscoded),
            );
            m.action(Action::TranscodeAll, idle && any);
            m.action(
                Action::RevertToOriginal,
                idle && state == Some(TranscodeState::Transcoded),
            );
            m.separator();
            m.action(Action::EditQualityPresets, true);
        });
        // Encore: トランスコードされたファイルを検索 ▸ DVD… / Blu-ray…（選んだビデオのアセットに）。
        let video = matches!(self.selection, Selection::Asset(id) if self.is_video_asset(id));
        m.submenu(tl!("Locate Transcoded File"), video, &mut |m| {
            m.action_as(tl!("DVD…"), Action::LocateTranscodedDvd, true);
            m.action_as(tl!("Blu-ray…"), Action::LocateTranscodedBluray, true);
        });
        m.separator();
        m.action(Action::ProjectSettings, true);
        // Encore: フッテージを変換…（選んだビデオのアセットに）。
        let interpretable =
            matches!(self.selection, Selection::Asset(id) if self.can_interpret_footage(id));
        m.action(Action::InterpretFootage, interpretable);
        m.separator();
        // Encore: DVD-ROM フォルダーを選択… / ディスクのユーザー操作を設定…
        m.action(Action::ChooseRomFolder, true);
        m.action(Action::DiscUserOps, true);
        m.separator();
        m.action(Action::SetFirstPlay, self.selection_node().is_some());
        m.action(Action::Preview, true);
        // Encore: レンダリング ▸ プロジェクト / モーションメニュー / スライドショー（ビルドより先にキャッシュに作る）。
        m.submenu(tl!("Render"), true, &mut |m| {
            let idle = !self.build_job.is_running() && !self.transcode_job.is_running();
            let any = self.session.project.assets.keys().any(|id| {
                self.transcode_state(*id)
                    == Some(crate::project_panel::TranscodeState::Untranscoded)
            });
            m.action_as(tl!("Project"), Action::TranscodeAll, idle && any);
            // The selected motion menu (an HD Blu-ray's too: M6.387), the selected slideshow.
            let motion = match self.selection {
                Selection::Menu(id) => self
                    .session
                    .project
                    .menu(id)
                    .filter(|menu| menu.is_motion())
                    .map(|menu| menu.id),
                _ => None,
            };
            m.command(
                tl!("Motion Menu").to_owned(),
                MenuCommand::Render(disccraft_build::Render::MotionMenus(motion)),
                idle && motion.is_some(),
                None,
            );
            let slideshow = match self.selection {
                Selection::Slideshow(id) => Some(id),
                _ => None,
            };
            m.command(
                tl!("Slideshow").to_owned(),
                MenuCommand::Render(disccraft_build::Render::Slideshows(slideshow)),
                idle && slideshow.is_some(),
                None,
            );
        });
        m.action(Action::CheckProject, true);
        m.submenu(tl!("Build"), true, &mut |m| {
            m.action(Action::BuildFolder, true);
            m.action(Action::BuildImage, true);
        });
        // M6.506 (DiscCraft's own): the disc's label, for PhotoCraft to print on a printable disc.
        m.action(Action::CreateDiscLabel, true);
        // M6.509: the label linked to the project.
        let labelled = self.session.project.settings.disc_label.is_some();
        m.action(Action::OpenDiscLabel, labelled);
        self.recent_items(m);
        m.separator();
        m.action(Action::Exit, true);
    }

    /// 最近使ったプロジェクト（Encore と同じく終了の上に番号付きで並べる）。選ぶと開く。
    fn recent_items(&self, m: &mut dyn MenuSink) {
        if self.recent.is_empty() {
            return;
        }
        m.separator();
        for (index, path) in self.recent.iter().enumerate().take(4) {
            // Encore と同じく途中を省いた形（1 C:\Users\...\名前.ncor。M9.37: 長いパスでメニューが広く高くなり、
            // 低い画面で下の項目が外に出ていた）。
            let text = format!("{} {}", index.saturating_add(1), short_path(path));
            m.command(text, MenuCommand::OpenRecent(path.clone()), true, None);
        }
    }

    /// 選択中の項目のフローチャートのノード（ファーストプレイにできるもの）。
    fn selection_node(&self) -> Option<crate::flowchart::NodeId> {
        use crate::flowchart::NodeId;
        match self.selection {
            Selection::Timeline(id) => Some(NodeId::Timeline(id)),
            Selection::Menu(id) => Some(NodeId::Menu(id)),
            Selection::Slideshow(id) => Some(NodeId::Slideshow(id)),
            Selection::Playlist(id) => Some(NodeId::Playlist(id)),
            Selection::ChapterPlaylist(id) => Some(NodeId::ChapterPlaylist(id)),
            Selection::Asset(_) | Selection::Folder(_) | Selection::None => None,
        }
    }

    /// Encore と同じく、取り消し / クリップボード / 名前の変更 / 消去と選択 / 環境設定 の順。
    pub(crate) fn edit_menu(&self, m: &mut dyn MenuSink) {
        // 取り消す / やり直す操作の名前を出す（「元に戻す: ボタンを追加」「やり直せません」）。
        let undo = undo_text(self.session.undo_label(), self.session.undo_detail(), true);
        m.action_as(&undo, Action::Undo, self.session.can_undo());
        let redo = undo_text(self.session.redo_label(), self.session.redo_detail(), false);
        m.action_as(&redo, Action::Redo, self.session.can_redo());
        self.history_menu(m);
        m.separator();
        self.clipboard_items(m);
        // M6.1272: as in Encore, the rows for what is chosen are grey while the Properties panel is the one in use
        // (M6.1692: the Flowchart or the Monitor too).
        let open = !self.edit_rows_shut();
        // Encore: ソースからマーカーを更新（すべてのマーカーを置換）。
        m.action(
            Action::UpdateMarkersFromSource,
            open && self.viewer_timeline().is_some(),
        );
        // Encore: リップル削除（選んだクリップを消して詰める）。M6.1230: 選んだ字幕クリップも。M6.1352: and several clips
        // chosen together. M6.1516: only what is chosen, as in Encore CS6 (docs/encore-behavior.md 9.130); before, the
        // video clip under the playhead with nothing chosen, when the timeline had more than one.
        m.action(
            Action::RippleDelete,
            open && (self.clip_chosen_alone().is_some()
                || self.chosen_subtitle_clip().is_some()
                || self.several_chosen().is_some()),
        );
        m.separator();
        // M6.1487: not for a Mixed Selection on a menu, as its right-click's Rename… (Properties has no name for it).
        // M6.1516: nor in the Timeline Viewer in use (Encore CS6: grey there, a clip chosen or not).
        m.action(
            Action::Rename,
            open && self.selection != Selection::None
                && !self.greyed_for_a_mixed_choice(Action::Rename)
                && !self.in_timeline_viewer(),
        );
        m.separator();
        m.action(Action::Clear, open && self.can_clear());
        // M6.1354: also the picture of a still clip chosen in the Timeline Viewer, as in Encore CS6.
        m.action(
            Action::EditOriginal,
            open && self.edit_original_target().is_some(),
        );
        m.action(
            Action::EditMenuInPhotoCraft,
            open && self.viewer_menu().is_some(),
        );
        let menu = self.edit_menu_target().is_some();
        // M6.1269: in the Project panel, its rows (Encore's "Select all" and "Deselect all" of the panel's keys).
        let rows = self.active_panel == Some(Panel::Project);
        // M6.1276: in the Slideshow Viewer, its slides (as in Encore).
        let slides = self.active_panel == Some(Panel::SlideshowViewer);
        // M6.1352: in the Timeline Viewer, its clips (as in Encore).
        let timeline = self.select_all_timeline();
        let any_slide = self
            .viewer_slideshow()
            .and_then(|show| self.session.project.slideshow(show))
            .is_some_and(|show| !show.slides.is_empty());
        m.action(
            Action::SelectAll,
            open && if slides {
                any_slide
            } else if let Some(id) = timeline {
                self.session.project.timeline(id).is_some()
            } else {
                menu || rows
            },
        );
        let deselect = if slides {
            self.slide_focus.is_some()
        } else if let Some(id) = timeline {
            !self.chosen_clips(id).is_empty()
        } else {
            !self.selected_buttons.is_empty() || (rows && self.selection != Selection::None)
        };
        m.action(Action::DeselectAll, open && deselect);
        m.separator();
        m.action(Action::Preferences, true);
        // The interface language: in the app menu on macOS (as the other Crafting Apps have it); on Windows and Linux
        // it is in Preferences ▸ Interface.
        m.submenu_with(
            tl!("Language"),
            Some(ItemRole::Language),
            Platforms::MAC,
            &mut |m| {
                for language in Language::ALL {
                    m.command(
                        language.name().to_owned(),
                        MenuCommand::Language(language),
                        true,
                        Some(self.language == language),
                    );
                }
            },
        );
    }

    /// 切り取り / コピー / 貼り付け / 複製（編集メニューとキャンバスの右クリックで共通）。
    pub(crate) fn clipboard_items(&self, m: &mut dyn MenuSink) {
        let menu = self.edit_menu_target().is_some();
        let selected = menu && !self.selected_buttons.is_empty();
        // With no menu buttons chosen, Copy / Paste / Duplicate act on the item chosen in the Project panel. M6.1516: not
        // on the timeline in the Timeline Viewer in use (Encore CS6 greys them there with nothing chosen).
        // M6.1687: Copy keeps an asset too (Encore CS6, docs/encore-behavior.md 9.157), which only Paste in the Menu
        // Viewer uses ([`Self::menu_paste_target`]); Duplicate does not make one.
        let item = !selected && !self.in_timeline_viewer() && self.copies(self.selection);
        let duplicate_item =
            !selected && !self.in_timeline_viewer() && self.copyable_item(self.selection).is_some();
        let paste_buttons = menu && !self.button_clipboard.buttons.is_empty();
        // M6.1687: grey in the Timeline Viewer in use (Encore CS6, after a timeline was copied); in the Menu Viewer in
        // use, the copied row goes on its menu.
        let paste_item = (!self.in_timeline_viewer()
            && self.copyable_item(self.project_clipboard).is_some())
            || self.menu_paste_target().is_some();
        // A graphic layer chosen in the menu is cut or copied for Paste as Subpicture (Encore); M6.1386: a layer of
        // the menu's PSD chosen with the Direct Selection tool is copied (Encore's).
        let graphic = self
            .edit_menu_target()
            .is_some_and(|menu| self.selected_menu_graphic(menu).is_some());
        let psd_layer = self
            .edit_menu_target()
            .is_some_and(|menu| !self.chosen_psd_layers(menu).is_empty());
        // M6.1498: what the direct selection tool chose together (a text or an image alone too), copied and pasted as
        // Encore copies its layers.
        let objects = self.can_copy_menu_choice();
        let paste_objects = menu && self.choice_clipboard.is_some();
        // M6.1230: the subtitle clip chosen in the Timeline Viewer, and one copied for Paste there; M6.1268: Duplicate
        // there copies the subtitle track the Monitor shows (Encore's Duplicate Track).
        // M6.1352: one subtitle clip alone; several clips chosen together (Encore: Cut takes them away; Copy keeps
        // nothing to paste; both grey for subtitle clips alone).
        let cue = self.chosen_subtitle_clip().is_some() && self.several_chosen().is_none();
        let several = self.several_cut();
        // M6.1516: a video or sound clip chosen alone (Encore CS6 cuts and copies it; Copy keeps nothing to paste, as for
        // several clips).
        let alone = self.clip_chosen_alone().is_some();
        let paste_cue = self.subtitle_paste_track().is_some();
        let track_copy = self.subtitle_track_to_duplicate().is_some();
        // M6.1272: grey while the Properties panel is the one in use (Encore; M6.1692: the Flowchart or the Monitor too).
        let open = !self.edit_rows_shut();
        // M6.1692: buttons chosen in the Menus panel in use are copied, not cut nor duplicated (Encore CS6).
        let kept = !self.buttons_chosen_in_the_menus_panel();
        m.action(
            Action::Cut,
            open && kept
                && (selected || graphic || psd_layer || objects || cue || several || alone),
        );
        m.action(
            Action::Copy,
            open && (selected
                || item
                || graphic
                || psd_layer
                || objects
                || cue
                || several
                || alone),
        );
        m.action(
            Action::Paste,
            open && (paste_buttons || paste_objects || paste_item || paste_cue),
        );
        m.action(
            Action::PasteAsSubpicture,
            open && menu && self.layer_clipboard.is_some() && self.selected_buttons.len() == 1,
        );
        m.action(
            Action::Duplicate,
            open && kept && (selected || objects || duplicate_item || track_copy),
        );
    }

    /// M6.1692 (Encore CS6, docs/encore-behavior.md 9.158): whether buttons of a menu are chosen in the Menus panel in use
    /// (its list of the menu's buttons), where Encore's Edit ▸ Cut and Duplicate are grey and their keys do nothing (Copy,
    /// Rename…, Clear, Select All and Deselect All work).
    pub(crate) fn buttons_chosen_in_the_menus_panel(&self) -> bool {
        self.active_panel == Some(Panel::Menus)
            && self.edit_menu_target().is_some()
            && !self.selected_buttons.is_empty()
    }

    /// M6.1305: whether View ▸ Show Menu Image and the three Show … Subpicture rows (Ctrl+2 to Ctrl+5) can be chosen:
    /// as in Encore, only while the Menu Viewer is the panel in use (its canvas has the focus). Otherwise they are grey
    /// and their keys do nothing ([`highlight_view`]); the Menu Viewer's own buttons for them work all the same.
    pub(crate) fn highlight_views_usable(&self) -> bool {
        self.active_panel == Some(Panel::MenuViewer) && self.panel_front(Panel::MenuViewer)
    }

    /// M6.1272: whether the Properties panel is the one in use, where Encore's Edit menu has only Undo, Redo, History
    /// and Preferences: the rows for what is chosen are grey, and their keys do nothing ([`greyed_in_properties`]).
    /// M6.1692 (Encore CS6, docs/encore-behavior.md 9.158): the Flowchart and the Monitor in use too, whatever is chosen
    /// or copied (before, Copy, Paste, Duplicate, Rename… and Edit Menu in PhotoCraft were not grey there, and Ctrl+D
    /// duplicated the menu chosen).
    pub(crate) fn edit_rows_shut(&self) -> bool {
        matches!(
            self.active_panel,
            Some(Panel::Properties | Panel::Flowchart | Panel::Monitor)
        )
    }

    /// M6.1706 (Encore CS6, docs/encore-behavior.md 9.160): the panel in use that greys every row of the Object menu and
    /// stops their keys ([`OBJECT_ROWS_SHUT_IN`]): the Project, Menus, Timelines, Build, Properties, Character,
    /// Metadata, Library and Styles panels and the Timeline Viewer, as Encore's (a click in the Menu Viewer or the Layers
    /// panel makes them usable again). Before, they worked from any panel: an arrow key or Align moved buttons chosen in
    /// the Menus panel, also those of a locked set of the menu's PSD, which Encore never moves.
    pub(crate) fn object_rows_shut_by(&self) -> Option<Panel> {
        self.active_panel
            .filter(|panel| OBJECT_ROWS_SHUT_IN.contains(panel))
    }

    /// M6.1706: whether the Object menu's row `action` is grey and its key and the control channel's `ui.action` do
    /// nothing ([`Self::object_rows_shut_by`]). Specify Link… of a timeline, slideshow, playlist or chapter playlist is
    /// not (Encore was measured with buttons and a menu chosen).
    pub(crate) fn object_row_shut(&self, action: Action) -> bool {
        object_row(action)
            && self.object_rows_shut_by().is_some()
            && (action != Action::SpecifyLink || matches!(self.selection, Selection::Menu(_)))
    }

    /// M6.1706: why the control channel's `ui.action` does not run the Object menu's row `action`
    /// ([`Self::object_row_shut`]).
    pub(crate) fn object_row_refusal(&self, action: Action) -> Option<String> {
        let panel = self.object_rows_shut_by()?;
        self.object_row_shut(action).then(|| {
            format!(
                "`{action:?}` is a row of the Object menu, grey while the {panel:?} panel is the one in use (as in \
                 Encore); click in the Menu Viewer or the Layers panel first (ui.click)"
            )
        })
    }

    /// Whether `action`'s row is grey for a Mixed Selection (buttons chosen with a text, an image or a layer in no set):
    /// M6.1487 (docs/encore-behavior.md 9.130), Edit ▸ Rename… (Properties has no name for it), Object ▸ Convert to
    /// Object and Specify Link…, as Encore's (its Convert to Button and Convert to Replacement Layer work then:
    /// M6.1518). M6.1520: the menu bar's rows and the Object rows of the Menu Viewer's right-click ask it, and so does
    /// [`Self::run_action`], so that their keys and the control channel's `ui.action` do nothing then too.
    fn greyed_for_a_mixed_choice(&self, action: Action) -> bool {
        match action {
            Action::Rename => {
                matches!(self.selection, Selection::Menu(menu) if self.menu_choice_mixed(menu))
            }
            Action::ConvertToObject | Action::SpecifyLink => self
                .edit_menu_target()
                .is_some_and(|menu| self.menu_choice_mixed(menu)),
            _ => false,
        }
    }

    /// The menu bar's Object menu.
    fn object_menu(&self, m: &mut dyn MenuSink) {
        self.object_items(m, Action::SpecifyLink.label());
    }

    /// オブジェクト ▸ アレンジ / 整列 / 均等配置（メニューバーとキャンバスの右クリックで共通）。`link` names the
    /// Specify Link… row (the menu canvas says there when it sets the menu's end action, M6.1141).
    pub(crate) fn object_items(&self, m: &mut dyn MenuSink, link: &str) {
        // M6.1706: grey while a panel that is no Menu Viewer nor Layers panel is the one in use (Encore).
        if self.object_rows_shut_by().is_some() {
            self.object_rows(&mut ShutObjectRows { sink: m, app: self }, link);
        } else {
            self.object_rows(m, link);
        }
    }

    /// The rows of [`Self::object_items`].
    fn object_rows(&self, m: &mut dyn MenuSink, link: &str) {
        // Encore の並び: ボタンに変換 / オブジェクトに変換、それからアレンジ / 整列 / 均等配置。
        let target = self.edit_menu_target();
        // M6.1518 (docs/encore-behavior.md 9.132): every text and image chosen, also with buttons (Encore's Mixed
        // Selection) or with one another, as Encore's Convert to Button. It was grey but for one chosen alone.
        // M6.1523 (9.133): and every layer of the menu's PSD chosen that is in no button set.
        let objects_chosen = target.is_some_and(|menu| {
            !self.chosen_menu_texts(menu).is_empty()
                || !self.chosen_menu_graphics(menu).is_empty()
                || !self.psd_layers_to_convert(menu).is_empty()
        });
        m.action(Action::ConvertToButton, objects_chosen);
        // Encore: 置換レイヤーに変換（Ctrl+J）は選んだグラフィックに。置換レイヤーはオブジェクトに変換 で戻す。
        // M6.1518: every image chosen that is not one yet, also with other things (Encore's Mixed Selection).
        let replacement = target
            .and_then(|menu| {
                let index = self.selected_menu_graphic(menu)?;
                self.session.project.menu(menu)?.graphics.get(index)
            })
            .map(|graphic| graphic.replacement);
        // M6.1524 (9.133): and every layer of the menu's PSD chosen, in a button set or not.
        m.action(
            Action::ConvertToReplacementLayer,
            target.is_some_and(|menu| {
                !self.graphics_to_replace(menu).is_empty()
                    || !self.psd_layers_to_replace(menu).is_empty()
            }),
        );
        m.action(
            Action::ConvertToObject,
            target.is_some()
                && !self.greyed_for_a_mixed_choice(Action::ConvertToObject)
                && (!self.selected_buttons.is_empty() || replacement == Some(true)),
        );
        m.action(
            Action::CreateSubpicture,
            target.is_some() && !self.selected_buttons.is_empty(),
        );
        // M6.766 (beyond Encore): a paragraph text's left-out lines go on into another frame.
        m.separator();
        let (threadable, threaded) = target
            .and_then(|menu| {
                let index = self.selected_menu_text(menu)?;
                let found = self.session.project.menu(menu)?;
                let text = found.texts.get(index)?;
                Some((
                    disccraft_menu::threadable(text)
                        && disccraft_menu::next_frame(found, index).is_none(),
                    text.thread.is_some(),
                ))
            })
            .unwrap_or_default();
        m.action(Action::ThreadText, threadable);
        m.action(Action::UnthreadText, threaded);
        m.separator();
        m.action_as(
            link,
            Action::SpecifyLink,
            self.link_dialog_target().is_some()
                && !self.greyed_for_a_mixed_choice(Action::SpecifyLink),
        );
        m.separator();
        m.action(Action::DropShadow, self.shadow_dialog_target().is_some());
        m.separator();
        // Encore: 水平方向に反転 / 垂直方向に反転 / 回転 ▸ がアレンジの上に並ぶ。
        let orient = self.shadow_dialog_target().is_some();
        m.action(Action::FlipHorizontal, orient);
        m.action(Action::FlipVertical, orient);
        m.submenu(tl!("Rotate"), true, &mut |m| {
            for action in [
                Action::Rotate180,
                Action::RotateClockwise,
                Action::RotateCounterClockwise,
            ] {
                m.action(action, orient);
            }
        });
        m.submenu(tl!("Arrange"), true, &mut |m| {
            let enabled = self.edit_menu_target().is_some() && !self.selected_buttons.is_empty();
            for action in [
                Action::BringToFront,
                Action::BringForward,
                Action::SendBackward,
                Action::SendToBack,
            ] {
                m.action(action, enabled);
            }
        });
        m.submenu(tl!("Align"), true, &mut |m| {
            let enabled = self.can_arrange(self.align_to_safe_area);
            for action in [
                Action::AlignLeft,
                Action::AlignHorizontalCenter,
                Action::AlignRight,
            ] {
                m.action(action, enabled);
            }
            m.separator();
            for action in [
                Action::AlignTop,
                Action::AlignVerticalCenter,
                Action::AlignBottom,
            ] {
                m.action(action, enabled);
            }
            m.separator();
            m.check(Action::AlignToSafeArea, self.align_to_safe_area);
        });
        m.submenu(tl!("Distribute"), true, &mut |m| {
            let enabled = self.can_arrange(self.distribute_to_safe_area);
            m.action(Action::DistributeVertically, enabled);
            m.action(Action::DistributeHorizontally, enabled);
            m.separator();
            m.check(Action::DistributeToSafeArea, self.distribute_to_safe_area);
        });
    }

    fn menu_menu(&self, m: &mut dyn MenuSink) {
        m.action_as(tl!("New Menu"), Action::NewMenu, true);
        // ビューアのメニューにチャプターボタンがあれば Encore と同じくそれにリンクを入れ、なければ選択中のタイムラインから
        // メニューを作る（DiscCraft 独自）。
        let timeline = self.selected_timeline().is_some();
        m.action(
            Action::CreateChapterIndex,
            timeline || self.viewer_menu_has_chapter_buttons(),
        );
        m.action(
            Action::CreateMultiPageChapterIndex,
            timeline || self.viewer_menu_has_chapter_buttons(),
        );
        // Encore: メニューを置き換え…（ビューアのメニューを PSD のデザインに。リンクは番号で残す）。
        m.action(Action::ReplaceMenu, self.viewer_menu().is_some());
        m.action(Action::AddMenuPage, self.viewer_menu().is_some());
        m.separator();
        let menu = matches!(self.selection, Selection::Menu(_));
        m.action(Action::AddButton, menu);
        m.separator();
        // Encore の並び: カラーセット / ユーザー操作、ファイル / テンプレート / After Effects、終了時の動作。
        let open = self.viewer_menu().is_some();
        m.action(Action::EditMenuColorSet, open);
        m.action(Action::SetMenuUserOps, open);
        m.separator();
        m.action(Action::SaveMenuAsFile, open);
        m.action(Action::SaveMenuAsTemplate, open);
        // Encore: After Effects コンポジションを作成…
        m.action(Action::CreateEffectCraftComposition, open);
        m.separator();
        m.action(Action::SetMenuEnd, open);
    }

    /// Encore と同じく、作成 / トラック / チャプターポイントの順。
    fn timeline_menu(&self, m: &mut dyn MenuSink) {
        // Encore の「新規タイムライン」はいつでも選べる。DiscCraft のタイムラインはビデオが要るので、ビデオを
        // 選んでいなければビデオの一覧から選ぶ。
        let video = match self.selection {
            Selection::Asset(id) => self
                .session
                .project
                .assets
                .get(&id)
                .filter(|asset| asset.kind == disccraft_project::AssetKind::Video)
                .map(|_| id),
            _ => None,
        };
        if video.is_some() {
            m.action_as(tl!("New Timeline"), Action::NewTimeline, true);
        } else {
            m.submenu(tl!("New Timeline"), true, &mut |m| {
                let videos: Vec<(disccraft_project::AssetId, String)> = self
                    .session
                    .project
                    .assets
                    .values()
                    .filter(|asset| asset.kind == disccraft_project::AssetKind::Video)
                    .map(|asset| (asset.id, asset.name.clone()))
                    .collect();
                if videos.is_empty() {
                    m.note(tl!("Import a video first"));
                }
                for (id, name) in videos {
                    m.command(name, MenuCommand::CreateTimeline(id), true, None);
                }
            });
        }
        m.action_as(tl!("New Slideshow"), Action::NewSlideshow, true);
        // Encore の「新規チャプター再生リスト」: 選んでいるタイムラインがマスターになる。
        let selected_timeline = self.selected_timeline().is_some();
        m.action_as(
            tl!("New Chapter Playlist"),
            Action::NewChapterPlaylist,
            selected_timeline,
        );
        m.separator();
        let timeline = self.selected_timeline().is_some();
        m.action(Action::AddAudioTrack, timeline);
        m.action(Action::AddSubtitleTrack, timeline);
        let audio = self.track_count(TrackKind::Audio) > 0;
        // M6.1335: as in Encore, the subtitle track that goes is the chosen one, and none is chosen in a project as it is
        // opened (greyed out until a header is clicked or a track added).
        let subtitles = self.track_count(TrackKind::Subtitle) > 0
            && self
                .selected_timeline()
                .is_some_and(|timeline| self.chosen_track(timeline, true).is_some());
        m.action(Action::RemoveAudioTrack, audio);
        m.action(Action::RemoveSubtitleTrack, subtitles);
        m.separator();
        // 字幕の読み込み ▸（Encore と同じ 3 つ）: テキストスクリプト（SRT、WebVTT も読む）、FAB 画像スクリプト、
        // 画像スクリプト。書き出しは SRT かテキストスクリプト。
        m.submenu(tl!("Import Subtitles"), timeline, &mut |m| {
            m.action_as(tl!("Text Script…"), Action::ImportSubtitles, true);
            m.action(Action::ImportFabImageScript, true);
            m.action(Action::ImportImageScript, true);
            // M6.422（DiscCraft だけ）: タイムラインの動画（mkv）の中の字幕を字幕トラックに。
            m.separator();
            m.action(Action::ImportSourceSubtitles, true);
        });
        self.export_subtitles_menu(m);
        m.separator();
        // M6.1596: of the timeline it adds to (`chapter_point_timeline`).
        let target = self.chapter_point_timeline();
        // M6.1348: Encore greys it with the playhead past the end of the video, the sound and the subtitles (in the black
        // after a chapter left past them). M6.1598: and on a chapter point.
        let past = target.is_some_and(|id| self.no_chapter_at_playhead == Some(id));
        // M6.1590: and on a timeline of 99 chapters (docs/encore-behavior.md 9.140).
        let full = target.is_some_and(|id| self.chapters_full(id));
        m.action(Action::AddChapterPoint, target.is_some() && !past && !full);
        m.action(Action::AddChapterPointsAtInterval, timeline);
        // M6.1323: Encore greys it (and Save Frame as File…) with the playhead in a gap of the timeline in the viewer.
        let in_gap = self
            .viewer_timeline()
            .is_some_and(|id| self.playhead_in_gap == Some(id));
        m.action(Action::SetPosterFrame, timeline && !in_gap);
        // FilmCraft のプロジェクトのマーカーをチャプターに（Encore は Premiere Pro のチャプターマーカーを読む）。
        m.action(Action::ImportFilmCraftMarkers, timeline);
        m.action(Action::ImportSourceChapters, timeline);
        m.action(Action::NewTimelineFromFilmCraft, true);
        m.separator();
        // Encore と同じく最後に再生。再生中にもう一度選ぶと止まる。
        m.action(Action::EditTimelineColorSet, timeline);
        m.action(
            Action::BringTracksIntoView,
            self.viewer_timeline()
                .and_then(|id| self.session.project.timeline(id))
                .is_some_and(|timeline| {
                    !timeline.audio.is_empty() || !timeline.subtitles.is_empty()
                }),
        );
        m.action(Action::SetTimelineUserOps, timeline);
        m.action(Action::SaveFrameAsFile, timeline && !in_gap);
        m.action(Action::Play, self.on_monitor().is_some());
        m.action(Action::PlayFaster, self.on_monitor().is_some());
        m.action(Action::PlaySlower, self.on_monitor().is_some());
        m.action(Action::StopPlayback, self.is_playing());
    }

    /// タイムライン ▸ 字幕を書き出し ▸ 字幕トラックの一覧。選ぶとメニューを閉じてから保存先を聞く。M6.1522: ディスクの
    /// 字幕の絵のトラック（`.sup`、VobSub）は、書き出す文字がないので灰。
    fn export_subtitles_menu(&self, m: &mut dyn MenuSink) {
        let tracks: Vec<(String, disccraft_project::TimelineId, usize, bool)> = self
            .selected_timeline()
            .and_then(|id| self.session.project.timeline(id))
            .map(|timeline| {
                timeline
                    .subtitles
                    .iter()
                    .enumerate()
                    .map(|(index, track)| {
                        let label = tlf!(
                            "Subtitle {n}: {language}",
                            n = index.saturating_add(1),
                            language = track.language
                        );
                        let text = self.picture_track_path(timeline.id, index).is_none();
                        (label, timeline.id, index, text)
                    })
                    .collect()
            })
            .unwrap_or_default();
        m.submenu(tl!("Export Subtitles"), !tracks.is_empty(), &mut |m| {
            if tracks.is_empty() {
                m.note(tl!("(none)"));
            }
            for (label, timeline, track, text) in &tracks {
                m.command(
                    label.clone(),
                    MenuCommand::ExportSubtitles(*timeline, *track),
                    *text,
                    None,
                );
            }
        });
    }

    fn view_menu(&self, m: &mut dyn MenuSink) {
        m.action(Action::ZoomIn, true);
        m.action(Action::ZoomOut, true);
        m.action(Action::FitInWindow, true);
        m.action(Action::ActualSize, self.panel_front(Panel::MenuViewer));
        m.separator();
        // M6.765: Encore の 4 つから 1 つ: ハイライトなし（Show Menu Image）か、どれかの状態のハイライト。
        // M6.1305: Encore と同じく、メニュービューアのキャンバスにフォーカスがないと 4 つとも灰色。
        let usable = self.highlight_views_usable();
        m.check_if(
            Action::ShowMenuImage,
            self.highlight_preview.is_none(),
            usable,
        );
        let states = [
            (Action::ShowNormal, HighlightPreview::Normal),
            (Action::ShowSelected, HighlightPreview::Selected),
            (Action::ShowActivated, HighlightPreview::Activated),
        ];
        for (action, state) in states {
            m.check_if(action, self.highlight_preview == Some(state), usable);
        }
        m.separator();
        m.check(Action::ShowSafeAreas, self.show_safe_areas);
        m.separator();
        // Encore: ガイドを表示 / ガイドにスナップ / ガイドをロック / ガイドを消去 / 新規ガイド…
        let menu_shown = matches!(self.selection, Selection::Menu(_));
        m.check(Action::ShowGuides, self.show_guides);
        m.check(Action::SnapToGuides, self.snap_to_guides);
        m.check(Action::LockGuides, self.lock_guides);
        m.action(Action::ClearGuides, self.has_guides());
        m.action(Action::NewGuide, menu_shown);
        m.separator();
        m.check(Action::ShowRouting, self.show_routing);
        m.separator();
        m.check(Action::ShowChapterNames, self.show_chapter_names);
    }

    fn window_menu(&self, m: &mut dyn MenuSink) {
        // Encore と同じく、ワークスペースを選び、名前を付けて保存し、消し、リセットする。
        m.submenu(tl!("Workspace"), true, &mut |m| {
            for id in self.workspace_ids() {
                let selected = self.workspace == id;
                m.command(id.label(), MenuCommand::Workspace(id), true, Some(selected));
            }
            m.separator();
            m.command(
                tl!("New Workspace…").to_owned(),
                MenuCommand::NewWorkspace,
                true,
                None,
            );
            m.submenu(
                tl!("Delete Workspace"),
                !self.user_workspaces.is_empty(),
                &mut |m| {
                    if self.user_workspaces.is_empty() {
                        m.note(tl!("(none)"));
                    }
                    for name in &self.user_workspaces {
                        m.command(
                            name.clone(),
                            MenuCommand::DeleteWorkspace(name.clone()),
                            true,
                            None,
                        );
                    }
                },
            );
            let reset = tlf!("Reset “{name}”", name = self.workspace.label());
            m.command(reset, MenuCommand::ResetWorkspace, true, None);
        });
        m.separator();
        for action in WINDOW_ACTIONS {
            m.check(action, self.window_shown(action));
        }
    }

    /// ウィンドウメニューの項目が今表示されているか（パネルはタブグループの前面に出ているか）。
    fn window_shown(&self, action: Action) -> bool {
        match (action, window_panel(action)) {
            (Action::WindowCheck, _) => self.check_window.open,
            (_, Some(panel)) => self.panel_front(panel),
            _ => false,
        }
    }

    /// タイムラインビューアが前面に出ているか。
    fn timeline_viewer_shown(&self) -> bool {
        self.panel_front(Panel::TimelineViewer)
    }

    /// M6.1596: the timeline Timeline ▸ Add Chapter Point (and its *) adds a chapter point to, at its playhead.
    /// M6.1598, as Encore CS6 (docs/encore-behavior.md 9.141): the timeline of the panel in use, the Timeline Viewer's
    /// (in front) or the Monitor's (in front, showing a timeline, not a disc's preview); the Timeline Viewer adds it to
    /// the timeline it shows (M6.1413: also one opened unchosen), which the Monitor shows too. With another panel in use
    /// (the Project panel, the Timelines panel, the Menu Viewer, the Flowchart, …), whatever is chosen there, there is
    /// none: the row is grey and * adds none. (M6.1596 took the Timeline Viewer's while it was in front, or while a
    /// timeline was chosen anywhere.) Opening a timeline from the Project panel or a chapter's row puts the Timeline
    /// Viewer in use, as Encore's.
    fn chapter_point_timeline(&self) -> Option<disccraft_project::TimelineId> {
        match self.active_panel {
            Some(Panel::TimelineViewer) if self.timeline_viewer_shown() => self.viewer_timeline(),
            Some(Panel::Monitor) if self.panel_front(Panel::Monitor) => {
                let previewed = self.preview.open && self.project_preview.is_none();
                match self.on_monitor() {
                    Some(crate::monitor_show::OnMonitor::Timeline(id)) if !previewed => Some(id),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// 消去できるもの（最後に押したプロジェクト / メニュー / タイムラインのパネルで選んでいる項目、メニューの選択中の
    /// ボタン、タイムラインの選択中のチャプターポイント）があるか。
    pub(crate) fn can_clear(&self) -> bool {
        let in_list = match self.active_panel {
            Some(Panel::Project) => self.selection != Selection::None,
            Some(Panel::Menus) => matches!(self.selection, Selection::Menu(_)),
            Some(Panel::Timelines) => matches!(self.selection, Selection::Timeline(_)),
            Some(Panel::SlideshowViewer) => self.slide_focus.is_some(),
            _ => false,
        };
        if in_list {
            return true;
        }
        match self.selection {
            // M6.1505: a layer of the menu's PSD chosen with the direct selection tool too (one in no set alone).
            Selection::Menu(id) => {
                self.panel_front(Panel::MenuViewer) && self.has_menu_object_chosen(id)
            }
            Selection::Timeline(id) => self.timeline_viewer_shown() && self.clearable_in(id),
            _ => false,
        }
    }

    /// M6.1487: whether timeline `id`'s viewer has something chosen that Edit ▸ Clear takes away there (as the viewer
    /// clears it): clips, a subtitle clip, chapter points chosen together, or a chapter point but the first. Encore CS6
    /// greys Clear with nothing chosen in the Timeline panel; before, it could be chosen and did nothing.
    fn clearable_in(&self, id: disccraft_project::TimelineId) -> bool {
        let picks = self.chosen_clips(id);
        !picks.is_empty()
            || self.several_in(id, &picks)
            || (self.viewer_chapter).is_some_and(|(timeline, index)| timeline == id && index > 0)
    }

    /// 1 つのコマンドを実行する（メニューのクリックとショートカットで共通）。
    /// M6.697: as one Edit ▸ Undo, however many commands the action runs.
    pub(crate) fn run_action(&mut self, ui: &Ui, action: Action) {
        // M6.1272: what the Edit menu greys while the Properties panel is in use, its keys too (Encore; M6.1692: the
        // Flowchart and the Monitor too).
        if self.edit_rows_shut() && greyed_in_properties(action) {
            return;
        }
        // M6.1706: the Object menu's rows while a panel that greys them is the one in use (Encore).
        if self.object_row_shut(action) {
            return;
        }
        // M6.1305: Ctrl+2 to Ctrl+5 only while the Menu Viewer is the panel in use (Encore).
        if highlight_view(action) && !self.highlight_views_usable() {
            return;
        }
        // M6.1520: what Encore greys for a Mixed Selection (M6.1487, docs/encore-behavior.md 9.130), its keys and the
        // control channel's `ui.action` too (before, Ctrl+L opened the link dialog of the buttons chosen with the
        // text, and Ctrl+Alt+R asked the Properties panel for a Name field it does not show).
        if self.greyed_for_a_mixed_choice(action) {
            return;
        }
        // M6.1692: Cut and Duplicate of buttons chosen in the Menus panel in use (Encore greys them there).
        if matches!(action, Action::Cut | Action::Duplicate)
            && self.buttons_chosen_in_the_menus_panel()
        {
            return;
        }
        // M6.1520: with what is typed in the Properties panel's Name or Button text field, as a row chosen from the
        // menu bar commits it (M6.1578: but Undo, Redo and History, `run_held_bar_row`): the keys that work while a
        // field has the keyboard (Preview, F10's Progress panel…) and the control channel's `ui.action` ran with the
        // name as it was. (Its own step, before the action's.)
        self.commit_typing();
        self.session.begin_undo_group();
        self.run_action_once(ui, action);
        self.session.end_undo_group();
    }

    /// Timeline ▸ Import Subtitles ▸ Subtitles in the Video, and what it did in the status line.
    fn import_source_subtitles(&mut self) {
        if let Some(timeline) = self.viewer_timeline() {
            let result = self.run_command(
                "timeline.importSourceSubtitles",
                serde_json::json!({ "timeline": timeline.0 }),
            );
            let count = |key: &str| {
                result
                    .as_ref()
                    .and_then(|value| value.get(key))
                    .and_then(serde_json::Value::as_u64)
            };
            if let (Some(added), Some(extended)) = (count("added"), count("extended")) {
                self.status = match (added, extended) {
                    (0, 0) if count("there").is_some_and(|there| there > 0) => {
                        tl!("The subtitles in the video are on the timeline already").to_string()
                    }
                    (0, 0) => tl!("The video has no subtitles to take").to_string(),
                    (_, 0) => tlf!("Added {n} subtitle tracks from the video", n = added),
                    _ => tlf!(
                        "Subtitles of the other clips: {extended} tracks extended, {added} added",
                        extended = extended,
                        added = added
                    ),
                };
                // M6.1041: which of them were not taken, and why.
                if let Some(words) = result.as_ref().and_then(crate::undecoded::subtitle_words) {
                    self.status = if count("there") == Some(0) && (added, extended) == (0, 0) {
                        words
                    } else {
                        format!("{} / {words}", self.status)
                    };
                }
            }
        }
    }

    /// Edit ▸ Cut, Copy, Paste and Duplicate: of a graphic layer, menu buttons, the subtitle clip chosen in the
    /// Timeline Viewer (M6.1230; Duplicate there copies the subtitle track, M6.1268) or the item chosen in the Project
    /// panel.
    /// Edit ▸ Paste (M6.1687: split from [`Self::run_clipboard_action`]).
    fn paste_clipboard(&mut self, ui: &Ui) {
        // Buttons copied here or in another DiscCraft (the system clipboard's text) go into the menu.
        let from_system = self
            .pasted_text
            .as_deref()
            .is_some_and(|text| crate::button_edit::parse_clipboard(text).is_some());
        let item = self.copies(self.project_clipboard);
        // M6.1696: buttons there after Copy put the name of the Project panel row on it were copied after the row, in
        // another DiscCraft (buttons copied here forget it), as after things chosen together (M6.1498): they are what
        // Paste makes, and not the row. The row was pasted in their place: on the menu in the Menu Viewer (M6.1687: a
        // sound copied made the menu's audio, a video a timeline), else a copy of it.
        let later = from_system && item && self.project_clipboard_told;
        let buttons = self.edit_menu_target().is_some()
            && (!self.button_clipboard.buttons.is_empty() || (from_system && (!item || later)));
        // M6.1498: what was chosen together and copied last (buttons copied in another DiscCraft after it
        // are on the system's clipboard, and pasted).
        let objects =
            self.edit_menu_target().is_some() && self.choice_clipboard.is_some() && !from_system;
        if objects {
            let _ = self.paste_menu_choice();
        } else if buttons {
            self.paste_buttons();
        } else if self.subtitle_paste_track().is_some() {
            // M6.1230: a copied subtitle clip, at the playhead of the timeline in the viewer.
            self.paste_subtitle_clip(ui.ctx());
        } else if later {
            // M6.1696: (Not the row copied before them, where they are not pasted.)
        } else if let Some(menu) = self.menu_paste_target() {
            // M6.1687: the Project panel row copied last goes on the menu (Encore CS6).
            self.paste_on_menu(menu);
        } else if !self.in_timeline_viewer() {
            // M6.1687: not in the Timeline Viewer in use, where Encore CS6 greys it.
            self.duplicate_item(self.project_clipboard);
        }
    }

    fn run_clipboard_action(&mut self, ui: &Ui, action: Action) {
        match action {
            Action::Cut => {
                // M6.1498: what the direct selection tool chose together is kept for Paste and goes, as Clear takes
                // it (a graphic alone is kept for Paste as Subpicture too, as before); else what Paste made goes.
                let objects = self.copy_menu_choice(ui.ctx());
                if !objects {
                    self.choice_clipboard = None;
                }
                if objects {
                    let _ = self.copy_selected_graphic() || self.copy_chosen_psd_layer();
                    if !self.remove_menu_choice() {
                        self.remove_selected_buttons();
                    }
                } else if self.copy_selected_graphic() {
                    let _ = self.remove_selected_graphic();
                } else if self.copy_chosen_psd_layer() {
                    // M6.1505: layers of the menu's PSD chosen alone (kept for Paste as Subpicture, as Copy keeps
                    // them) go as Clear takes them: their sets' buttons stay over the layers left.
                    let _ = self.remove_menu_choice();
                } else if let Some((id, picks)) = self.several_chosen() {
                    // M6.1352: several clips chosen together go, as Clear takes them (Encore; not subtitle clips alone,
                    // for which Cut is grey).
                    if crate::timeline_picks::cut_takes(&picks) {
                        self.clear_clips(id, &picks);
                    }
                } else if let Some(chosen) = self.chosen_subtitle_clip() {
                    self.cut_subtitle_clip(ui.ctx(), chosen);
                } else if self.clip_chosen_alone().is_some() {
                    // M6.1516: a video or sound clip chosen alone goes as Clear takes it (Encore CS6).
                    self.view_request = Some(ViewRequest::Clear);
                } else {
                    self.cut_buttons(ui.ctx());
                }
            }
            Action::Copy => {
                // A graphic layer chosen in the menu, or a layer of its PSD chosen with the Direct Selection tool
                // (M6.1386), for Paste as Subpicture; else menu buttons when some are chosen; else the item chosen in
                // the Project panel. What was copied last is what Paste makes.
                // M6.1498: what the direct selection tool chose together is kept for Paste too; else what Paste made
                // goes.
                let objects = self.copy_menu_choice(ui.ctx());
                if !objects {
                    self.choice_clipboard = None;
                }
                let graphic = self.copy_selected_graphic() || self.copy_chosen_psd_layer();
                if objects || graphic {
                    // Kept for Paste as Subpicture.
                } else if self.copy_buttons(ui.ctx()) {
                    self.project_clipboard = Selection::None;
                } else if self.several_chosen().is_some() || self.clip_chosen_alone().is_some() {
                    // M6.1352: nothing of several clips is kept for Paste (Encore's stays greyed out). M6.1516: nor of a
                    // video or sound clip alone (before, the timeline was copied).
                } else if let Some(chosen) = self.chosen_subtitle_clip() {
                    // M6.1230: the subtitle clip chosen in the Timeline Viewer.
                    let _ = self.copy_subtitle_clip(ui.ctx(), chosen);
                } else if !self.in_timeline_viewer() && self.copies(self.selection) {
                    self.copy_item(ui.ctx(), self.selection);
                }
            }
            Action::Paste => self.paste_clipboard(ui),
            Action::Duplicate => {
                let buttons =
                    self.edit_menu_target().is_some() && !self.selected_buttons.is_empty();
                // M6.1505: what the direct selection tool chose together (a text or an image alone too), as Encore
                // duplicates its layers.
                if self.duplicate_menu_choice() {
                    // Duplicated, chosen.
                } else if buttons {
                    self.duplicate_buttons();
                } else if let Some(track) = self.subtitle_track_to_duplicate() {
                    self.duplicate_subtitle_track(track);
                } else if !self.in_timeline_viewer() {
                    // M6.1516: not the timeline in the Timeline Viewer in use (its key did as the grey row does not).
                    self.duplicate_item(self.selection);
                }
            }
            _ => {}
        }
    }

    /// [`Self::run_action`]'s action.
    fn run_action_once(&mut self, ui: &Ui, action: Action) {
        match action {
            Action::NewProject
            | Action::OpenProject
            | Action::CloseProject
            | Action::ProjectSettings
            | Action::SetFirstPlay
            | Action::Save
            | Action::SaveAs
            | Action::ImportAsset
            | Action::ImportMenu
            | Action::ImportPopupMenu
            | Action::ImportMenuPage
            | Action::ImportTimeline
            | Action::ImportBluray
            | Action::ImportSlideshow
            | Action::Exit => self.run_file_action(ui, action),
            Action::NewMenu
            | Action::NewPopupMenu
            | Action::NewTimeline
            | Action::NewSlideshow
            | Action::NewPlaylist
            | Action::NewChapterPlaylist
            | Action::NewFolder
            | Action::AddButton => self.run_create_action(action),
            Action::CreateChapterIndex => self.create_chapter_index(false),
            Action::CreateDiscLabel => self.open_disc_label(),
            Action::OpenDiscLabel => self.open_disc_label_file(),
            Action::CreateMultiPageChapterIndex => self.create_chapter_index(true),
            Action::CheckProject | Action::Preview | Action::BuildFolder | Action::BuildImage => {
                self.run_build_action(ui.ctx(), action);
            }
            Action::AddChapterPointsAtInterval => self.open_chapter_interval(),
            Action::Play => self.toggle_playback(ui.ctx()),
            Action::PlayFaster => self.play_faster(ui.ctx()),
            Action::PlaySlower => self.play_slower(ui.ctx()),
            Action::StopPlayback => self.stop_playback(),
            Action::AddAudioTrack => self.open_track_dialog(TrackKind::Audio),
            Action::AddSubtitleTrack => self.open_track_dialog(TrackKind::Subtitle),
            Action::RemoveAudioTrack => self.remove_chosen_track(TrackKind::Audio),
            Action::RemoveSubtitleTrack => self.remove_chosen_track(TrackKind::Subtitle),
            Action::ImportSubtitles => self.import_subtitles(),
            Action::ImportFabImageScript => self.import_image_script(true),
            Action::ImportImageScript => self.import_image_script(false),
            Action::ImportFilmCraftMarkers => self.import_filmcraft_markers(),
            Action::ImportSourceSubtitles => self.import_source_subtitles(),
            Action::ImportSourceChapters => {
                if let Some(timeline) = self.viewer_timeline() {
                    let result = self.run_command(
                        "timeline.importSourceChapters",
                        serde_json::json!({ "timeline": timeline.0 }),
                    );
                    if let Some(added) = result
                        .as_ref()
                        .and_then(|value| value.get("added"))
                        .and_then(serde_json::Value::as_u64)
                    {
                        self.status = if added == 0 {
                            tl!("The source has no chapters to add").to_string()
                        } else {
                            tlf!("Added {n} chapter points from the source", n = added)
                        };
                    }
                }
            }
            Action::NewTimelineFromFilmCraft => self.new_timeline_from_filmcraft(),
            Action::About => self.about_open = true,
            Action::JoinDiscord => self.open_link(ui.ctx(), crate::help::DISCORD),
            Action::ArtCraftWebsite => self.open_link(ui.ctx(), crate::help::WEBSITE),
            Action::DiscCraftOnGitHub => self.open_link(ui.ctx(), crate::help::GITHUB),
            Action::ReportIssue => self.open_link(ui.ctx(), crate::help::ISSUES),
            Action::RevealLogFiles => self.reveal_log_files(),
            Action::SystemReport => self.system_report_open = true,
            Action::CheckForUpdates => self.check_for_updates(ui.ctx()),
            Action::Help => {
                let url = crate::help::manual_url(self.language);
                self.open_link(ui.ctx(), url);
            }
            Action::Undo => self.undo(),
            Action::Redo => self.redo(),
            // M6.1516: its key does nothing in the Timeline Viewer in use, as its grey row.
            Action::Rename if self.in_timeline_viewer() => {}
            Action::Rename => self.start_rename(),
            Action::Preferences => self.prefs.open = true,
            Action::Clear => self.clear_selection(),
            Action::PasteAsSubpicture => self.paste_as_subpicture(),
            Action::Cut | Action::Copy | Action::Paste | Action::Duplicate => {
                self.run_clipboard_action(ui, action);
            }
            Action::SelectAll if self.active_panel == Some(Panel::Project) => {
                self.choose_all_rows();
            }
            // M6.1352: the clips of the timeline in the Timeline Viewer.
            Action::SelectAll | Action::DeselectAll if self.select_all_timeline().is_some() => {
                if let Some(id) = self.select_all_timeline() {
                    if action == Action::SelectAll {
                        self.choose_all_clips(id);
                    } else {
                        self.let_go_of_clips(id);
                    }
                    // (M6.1357: Select All chooses the chapter points together, none of them alone.)
                    crate::timeline_view::set_selected_chapter(ui.ctx(), id, None);
                }
            }
            // M6.1276: the slides of the Slideshow Viewer.
            Action::SelectAll | Action::DeselectAll
                if self.active_panel == Some(Panel::SlideshowViewer) =>
            {
                let _ = self.choose_all_slides(action == Action::SelectAll);
            }
            Action::SelectAll => self.select_all_buttons(),
            Action::DeselectAll if self.active_panel == Some(Panel::Project) => {
                self.select(Selection::None);
            }
            Action::DeselectAll => self.deselect_all_buttons(),
            Action::EditMenuInPhotoCraft => {
                if let Some(menu) = self.viewer_menu() {
                    self.edit_menu_in_photocraft(menu);
                }
            }
            Action::DiscUserOps => self.open_disc_user_ops(),
            Action::ReplaceAsset | Action::LocateAsset => {
                if let Selection::Asset(asset) = self.selection {
                    self.relink_asset(asset);
                }
            }
            Action::InterpretFootage => {
                if let Selection::Asset(asset) = self.selection
                    && self.can_interpret_footage(asset)
                {
                    self.open_interpret_footage(asset);
                }
            }
            Action::ChooseRomFolder => self.pick_rom_content(),
            Action::UpdateMarkersFromSource => {
                if let Some(timeline) = self.viewer_timeline()
                    && let Some(added) = self
                        .run_command(
                            "timeline.importSourceChapters",
                            serde_json::json!({ "timeline": timeline.0, "replace": true }),
                        )
                        .as_ref()
                        .and_then(|value| value.get("added"))
                        .and_then(serde_json::Value::as_u64)
                {
                    self.status = tlf!(
                        "Replaced the chapter points with {n} from the source",
                        n = added
                    );
                }
            }
            Action::CloseViewer => self.close_viewer(),
            Action::EditQualityPresets => self.open_quality_presets(),
            Action::EditTimelineColorSet => {
                self.timeline_color_set_dialog = self.viewer_timeline();
            }
            Action::RippleDelete => self.ripple_delete_chosen(),
            Action::SetPosterFrame => self.set_poster_frame_at_playhead(ui.ctx()),
            Action::SetTimelineUserOps => self.open_timeline_user_ops(),
            Action::BringTracksIntoView => self.bring_tracks_into_view(ui.ctx()),
            Action::SaveFrameAsFile => self.save_frame_as_file(ui.ctx()),
            Action::EditOriginal => {
                if let Some(asset) = self.edit_original_target() {
                    self.edit_original(asset);
                }
            }
            Action::TranscodeSettings => {
                if let Selection::Asset(asset) = self.selection {
                    self.open_transcode_settings(asset);
                }
            }
            Action::TranscodeNow => {
                if let Selection::Asset(asset) = self.selection {
                    self.start_transcode_now(Some(asset));
                }
            }
            Action::TranscodeAll => self.start_transcode_now(None),
            Action::LocateTranscodedDvd | Action::LocateTranscodedBluray => {
                if let Selection::Asset(asset) = self.selection {
                    let kind = if action == Action::LocateTranscodedDvd {
                        disccraft_project::DiscKind::Dvd
                    } else {
                        disccraft_project::DiscKind::BluRay
                    };
                    self.locate_transcoded(asset, kind);
                }
            }
            Action::RevertToOriginal => {
                if let Selection::Asset(asset) = self.selection {
                    self.revert_to_original(asset);
                }
            }
            Action::CreateEffectCraftComposition => {
                if let Some(menu) = self.viewer_menu() {
                    self.create_effectcraft_composition(menu);
                }
            }
            Action::EditMenuColorSet => self.open_color_set_dialog(),
            Action::SetMenuUserOps => self.open_menu_user_ops(),
            Action::SaveMenuAsFile => self.save_menu_as_file(),
            Action::ReplaceMenu => self.replace_menu_from_file(),
            Action::AddMenuPage => self.add_menu_page(),
            Action::SaveMenuAsTemplate => self.save_menu_as_template(),
            Action::SetMenuEnd => self.open_menu_end_action(),
            Action::AlignLeft
            | Action::AlignHorizontalCenter
            | Action::AlignRight
            | Action::AlignTop
            | Action::AlignVerticalCenter
            | Action::AlignBottom
            | Action::AlignToSafeArea
            | Action::BringToFront
            | Action::BringForward
            | Action::SendBackward
            | Action::SendToBack
            | Action::DistributeVertically
            | Action::DistributeHorizontally
            | Action::DistributeToSafeArea
            | Action::ConvertToButton
            | Action::ConvertToObject
            | Action::ConvertToReplacementLayer
            | Action::CreateSubpicture
            | Action::ThreadText
            | Action::UnthreadText
            | Action::SpecifyLink
            | Action::DropShadow
            | Action::FlipHorizontal
            | Action::FlipVertical
            | Action::Rotate180
            | Action::RotateClockwise
            | Action::RotateCounterClockwise => self.run_object_action(action),
            Action::AddChapterPoint => self.add_chapter_point(ui.ctx()),
            Action::ZoomIn | Action::ZoomOut | Action::FitInWindow | Action::ActualSize => {
                self.run_view_action(action);
            }
            Action::ShowMenuImage
            | Action::ShowNormal
            | Action::ShowSelected
            | Action::ShowActivated
            | Action::ShowSafeAreas
            | Action::ShowRouting
            | Action::ShowGuides
            | Action::SnapToGuides
            | Action::LockGuides
            | Action::ShowAllThumbnails
            | Action::ShowChapterNames => self.run_overlay_action(action),
            Action::ClearGuides => self.clear_guides(),
            Action::NewGuide => self.open_guide_dialog(),
            Action::WindowBuild
            | Action::WindowCheck
            | Action::WindowDisc
            | Action::WindowFlowchart
            | Action::WindowMenus
            | Action::WindowMonitor
            | Action::WindowProject
            | Action::WindowProperties
            | Action::WindowTimelines
            | Action::WindowLayers
            | Action::WindowProgress
            | Action::WindowCharacter
            | Action::WindowStyles
            | Action::WindowMetadata
            | Action::WindowLibrary
            | Action::WindowMenuViewer
            | Action::WindowSlideshowViewer
            | Action::WindowTimelineViewer
            | Action::WindowTools => self.toggle_window(action),
        }
    }

    fn run_file_action(&mut self, ui: &Ui, action: Action) {
        match action {
            Action::NewProject => self.welcome.start_new_project(&self.recent),
            Action::OpenProject => {
                self.confirm_or_run(ui.ctx(), crate::confirm::PendingAction::OpenProject);
            }
            Action::CloseProject => {
                self.confirm_or_run(ui.ctx(), crate::confirm::PendingAction::CloseProject);
            }
            Action::ProjectSettings => self.open_project_settings(),
            Action::SetFirstPlay => {
                if let Some(link) = self.selection_node().and_then(crate::flowchart::link_to) {
                    self.set_first_play(&link);
                }
            }
            Action::Save => self.save_project(false),
            Action::SaveAs => self.save_project(true),
            Action::ImportAsset => self.import_assets(),
            Action::ImportMenu => self.import_menu_file(crate::menu_commands::MenuImport::Menu),
            Action::ImportPopupMenu => {
                self.import_menu_file(crate::menu_commands::MenuImport::Popup);
            }
            Action::ImportMenuPage => {
                if let Some(menu) = self.viewer_menu() {
                    self.import_menu_file(crate::menu_commands::MenuImport::Page(menu));
                }
            }
            Action::ImportTimeline => self.import_timeline_files(),
            Action::ImportBluray => self.import_bluray(),
            Action::ImportSlideshow => self.import_slideshow_files(),
            Action::Exit => self.confirm_or_run(ui.ctx(), crate::confirm::PendingAction::Exit),
            _ => {}
        }
    }

    fn run_create_action(&mut self, action: Action) {
        match (action, self.selection) {
            (Action::NewMenu, _) => self.create_menu(),
            (Action::NewPopupMenu, _) => self.create_popup_menu(),
            // M6.1413: of the asset the Project panel has chosen (it stays chosen there after a timeline is made of it).
            (Action::NewTimeline, _) => match self.project_selection() {
                Selection::Asset(asset) => self.create_timeline(asset),
                _ => self.create_empty_timeline(),
            },
            (Action::NewSlideshow, _) => self.create_slideshow(),
            (Action::NewPlaylist, _) => self.create_playlist(),
            (Action::NewChapterPlaylist, Selection::Timeline(timeline)) => {
                self.create_chapter_playlist(timeline);
            }
            (Action::NewChapterPlaylist, _) => {
                self.status = tl!("Select a timeline in the Project panel first").to_string();
            }
            (Action::AddButton, Selection::Menu(menu)) => self.add_button(menu),
            // M6.1002 / M6.1269: as in Encore, only from the Project panel (File ▸ New ▸ Folder… is grey elsewhere);
            // M6.1304: its name is asked for in the New Folder Name dialog first.
            (Action::NewFolder, _) if self.active_panel == Some(Panel::Project) => {
                self.create_folder(self.new_folder_place());
            }
            _ => {}
        }
    }

    fn run_build_action(&mut self, ctx: &egui::Context, action: Action) {
        match action {
            Action::CheckProject => {
                // Encore では浮動パネルが開く。
                self.check_window.open = true;
                self.check_project(ctx);
            }
            // Encore の ファイル ▸ プレビュー: ビルドせずに、プロジェクトプレビューの窓で。
            Action::Preview => self.open_project_preview(serde_json::json!({})),
            Action::BuildFolder => {
                self.show_build_tab();
                self.build_output = OutputKind::Folder;
            }
            Action::BuildImage => {
                self.show_build_tab();
                self.build_output = OutputKind::Iso;
            }
            _ => {}
        }
    }

    /// 「一定間隔でチャプターポイントを追加」ダイアログを、選択中のタイムラインに開く。M6.1741: over the whole timeline
    /// ([`Self::timeline_seconds`]: its clips, its sound and its subtitles), as the ruler's menu counts it (the timeline's
    /// first video clip was counted: of one of several clips, only the points in the first were added).
    fn open_chapter_interval(&mut self) {
        let Some(id) = self.selected_timeline() else {
            return;
        };
        if self.session.project.timeline(id).is_none() {
            return;
        }
        let duration = self.timeline_seconds(id);
        self.chapter_interval = Some(crate::context_menus::ChapterInterval {
            timeline: id,
            minutes: 5.0,
            duration,
        });
    }

    /// 名前の変更: プロパティパネルを出して、名前の入力欄にフォーカスを移す。
    pub(crate) fn start_rename(&mut self) {
        if self.selection == Selection::None {
            return;
        }
        // M6.1197: a folder is named in its row, as after its Rename… (Encore's help: "Select a folder in the Project
        // panel, and then choose Edit > Rename").
        if let Selection::Folder(folder) = self.selection {
            self.rename_folder(folder);
            return;
        }
        self.show_panel(Panel::Properties);
        self.focus_rename = true;
    }

    /// オブジェクトメニューの項目。
    fn run_object_action(&mut self, action: Action) {
        match action {
            Action::AlignLeft => self.align_selected(Align::Left),
            Action::AlignHorizontalCenter => self.align_selected(Align::HorizontalCenter),
            Action::AlignRight => self.align_selected(Align::Right),
            Action::AlignTop => self.align_selected(Align::Top),
            Action::AlignVerticalCenter => self.align_selected(Align::VerticalCenter),
            Action::AlignBottom => self.align_selected(Align::Bottom),
            Action::AlignToSafeArea => self.align_to_safe_area = !self.align_to_safe_area,
            Action::BringToFront => self.arrange_selected(Arrange::BringToFront),
            Action::BringForward => self.arrange_selected(Arrange::BringForward),
            Action::SendBackward => self.arrange_selected(Arrange::SendBackward),
            Action::SendToBack => self.arrange_selected(Arrange::SendToBack),
            Action::DistributeVertically => self.distribute_selected(Axis::Vertical),
            Action::DistributeHorizontally => self.distribute_selected(Axis::Horizontal),
            Action::DistributeToSafeArea => {
                self.distribute_to_safe_area = !self.distribute_to_safe_area;
            }
            Action::ConvertToButton => self.convert_selected_to_button(),
            Action::ConvertToObject => {
                if !self.set_selected_replacement(false) {
                    self.convert_selected_buttons_to_objects();
                }
            }
            Action::ConvertToReplacementLayer => {
                let _ = self.set_selected_replacement(true);
            }
            Action::CreateSubpicture => {
                if let Some(menu) = self.edit_menu_target() {
                    let made = self
                        .run_command(
                            "button.createSubpicture",
                            serde_json::json!({ "menu": menu.0, "buttons": self.selected_buttons }),
                        )
                        .and_then(|made| made.get("buttons")?.as_u64());
                    if let Some(made) = made {
                        self.status = tlf!("Subpictures created: {n}", n = made);
                    }
                }
            }
            Action::ThreadText => self.thread_selected_text(),
            Action::UnthreadText => self.unthread_selected_text(),
            Action::SpecifyLink => self.open_link_dialog(),
            Action::DropShadow => self.open_shadow_dialog(),
            Action::FlipHorizontal => self.orient_selected(OrientChange::FlipHorizontal),
            Action::FlipVertical => self.orient_selected(OrientChange::FlipVertical),
            Action::Rotate180 => self.orient_selected(OrientChange::Rotate180),
            Action::RotateClockwise => self.orient_selected(OrientChange::RotateClockwise),
            Action::RotateCounterClockwise => {
                self.orient_selected(OrientChange::RotateCounterClockwise);
            }
            _ => {}
        }
    }

    /// オブジェクト ▸ ボタンに変換: 選んでいるテキスト、または画像 / シェイプをボタンにして、そのボタンを選ぶ。
    /// M6.1518 (docs/encore-behavior.md 9.132): every text and image chosen, each a button of its own, also when they
    /// are chosen with buttons (Encore's Mixed Selection) or with one another, as Encore's Convert to Button: the
    /// buttons and the layers of the PSD chosen with them stay as they are, and the new buttons are what is chosen (one
    /// step of the history, as the pass's commands are). It was grey but for a text or an image chosen alone.
    fn convert_selected_to_button(&mut self) {
        let Some(menu) = self.edit_menu_target() else {
            return;
        };
        let mut texts = self.chosen_menu_texts(menu);
        texts.sort_unstable();
        texts.dedup();
        let mut graphics = self.chosen_menu_graphics(menu);
        graphics.sort_unstable();
        graphics.dedup();
        let mut made = Vec::new();
        // M6.1523 (docs/encore-behavior.md 9.133): the layers of the menu's PSD in no set, each a set and a button of its
        // own (the lowest first), under what DiscCraft added to the menu.
        let layers = self.psd_layers_to_convert(menu);
        if !layers.is_empty() {
            let params = serde_json::json!({ "menu": menu.0, "layers": layers });
            let buttons = self
                .run_command("menu.convertPsdLayersToButtons", params)
                .and_then(|value| value.get("buttons")?.as_array().cloned())
                .unwrap_or_default();
            made.extend(
                (buttons.iter())
                    .filter_map(serde_json::Value::as_u64)
                    .filter_map(|index| usize::try_from(index).ok()),
            );
        }
        // A graphic stays (as the button's picture) and a text goes: the texts from the last, so that the indexes of
        // those left do not move.
        let params = (graphics.iter())
            .map(|index| serde_json::json!({ "menu": menu.0, "graphic": index }))
            .chain(
                (texts.iter().rev())
                    .map(|index| serde_json::json!({ "menu": menu.0, "text": index })),
            );
        for params in params.collect::<Vec<_>>() {
            if let Some(index) = self
                .run_command("menu.convertToButton", params)
                .and_then(|value| value.get("button").and_then(serde_json::Value::as_u64))
                .and_then(|index| usize::try_from(index).ok())
            {
                made.push(index);
            }
        }
        if made.is_empty() {
            return;
        }
        // The objects are buttons now (a text is gone, a graphic stays as the button's picture).
        self.selected_texts.clear();
        self.selected_graphics.clear();
        self.selected_psd_layers.clear();
        self.set_button_selection(menu, made);
    }

    /// Object ▸ Thread Text into New Frame (M6.766): the selected text's left-out lines go on in a new frame of the
    /// same size, which is selected.
    fn thread_selected_text(&mut self) {
        let Some(menu) = self.edit_menu_target() else {
            return;
        };
        let Some(index) = self.selected_menu_text(menu) else {
            return;
        };
        if let Some(next) = self
            .run_command(
                "menu.threadText",
                serde_json::json!({ "menu": menu.0, "index": index }),
            )
            .and_then(|value| value.get("index").and_then(serde_json::Value::as_u64))
            .and_then(|next| usize::try_from(next).ok())
        {
            self.select_menu_text(menu, next);
        }
    }

    /// Object ▸ Remove Text Threading (M6.766): the selected text stays selected, unless it was an empty frame
    /// that went.
    fn unthread_selected_text(&mut self) {
        let Some(menu) = self.edit_menu_target() else {
            return;
        };
        let Some(index) = self.selected_menu_text(menu) else {
            return;
        };
        let removed: Vec<usize> = self
            .run_command(
                "menu.unthreadText",
                serde_json::json!({ "menu": menu.0, "index": index }),
            )
            .and_then(|value| {
                value.get("removed")?.as_array().map(|removed| {
                    removed
                        .iter()
                        .filter_map(serde_json::Value::as_u64)
                        .filter_map(|removed| usize::try_from(removed).ok())
                        .collect()
                })
            })
            .unwrap_or_default();
        self.selected_texts = if removed.contains(&index) {
            Vec::new()
        } else {
            vec![index.saturating_sub(removed.iter().filter(|gone| **gone < index).count())]
        };
    }

    /// オブジェクト ▸ オブジェクトに変換: 選んでいるボタンをテキストに戻す（後ろの番号から）。
    fn convert_selected_buttons_to_objects(&mut self) {
        let Some(menu) = self.edit_menu_target() else {
            return;
        };
        let mut indexes = std::mem::take(&mut self.selected_buttons);
        indexes.sort_unstable();
        indexes.dedup();
        for index in indexes.into_iter().rev() {
            let _ = self.run_command(
                "menu.convertToObject",
                serde_json::json!({ "menu": menu.0, "button": index }),
            );
        }
    }

    /// Edit ▸ Clear (Delete): removes what is selected in the panel last pressed, as in Encore — the item in the
    /// Project panel, the menu (or its selected buttons) in the Menus panel, the timeline in the Timelines panel;
    /// in the viewers the buttons, texts and graphics of the menu, or the timeline's selection.
    fn clear_selection(&mut self) {
        let item = matches!(
            self.selection,
            Selection::Asset(_)
                | Selection::Timeline(_)
                | Selection::Menu(_)
                | Selection::Slideshow(_)
                | Selection::Playlist(_)
                | Selection::ChapterPlaylist(_)
        );
        match self.active_panel {
            // M6.1197: a folder chosen there too.
            Some(Panel::Project) if item || matches!(self.selection, Selection::Folder(_)) => {
                // M6.1269: and the rows chosen with it.
                self.remove_chosen(self.selection);
                return;
            }
            Some(Panel::Menus) if matches!(self.selection, Selection::Menu(_)) => {
                if self.selected_buttons.is_empty() {
                    self.remove_object(self.selection);
                } else {
                    self.remove_selected_buttons();
                }
                return;
            }
            Some(Panel::Timelines) if matches!(self.selection, Selection::Timeline(_)) => {
                self.remove_object(self.selection);
                return;
            }
            // M6.1187: the slide chosen in the Slideshow Viewer (Delete took it from the viewer before the viewer saw
            // the key). M6.1276: all the slides chosen there, in one step (Encore's Remove Slides).
            Some(Panel::SlideshowViewer) if self.slide_focus.is_some() => {
                self.remove_chosen_slides();
                return;
            }
            _ => {}
        }
        match self.selection {
            Selection::Menu(_) if self.panel_front(Panel::MenuViewer) => {
                // M6.1497: texts and images chosen with other things go with them.
                if !self.remove_menu_choice()
                    && !self.remove_selected_text()
                    && !self.remove_selected_graphic()
                {
                    self.remove_selected_buttons();
                }
            }
            Selection::Timeline(_) if self.timeline_viewer_shown() => {
                self.view_request = Some(ViewRequest::Clear);
            }
            _ => {}
        }
    }

    fn run_view_action(&mut self, action: Action) {
        // M6.757: Encore の表示メニューのズームは、前に出ているビューアのもの。メニュービューアなら、その拡大率を
        // 1 段上げる / 下げる / 全体表示 / 100%。
        if self.zooms_menu_viewer() {
            self.menu_zoom = match action {
                Action::ZoomIn => self.menu_zoom.step(true),
                Action::ZoomOut => self.menu_zoom.step(false),
                Action::FitInWindow => crate::monitor::MonitorZoom::Fit,
                _ => crate::monitor::MonitorZoom::Percent(100),
            };
            return;
        }
        let request = match action {
            Action::ZoomIn | Action::ZoomOut => {
                // M6.1742: the presses of a pass add up (`crate::actions::repeats`).
                let step = if action == Action::ZoomIn { 1 } else { -1 };
                let before = match self.view_request {
                    Some(ViewRequest::Zoom(steps)) => steps,
                    _ => 0,
                };
                ViewRequest::Zoom(before.saturating_add(step))
            }
            Action::FitInWindow => ViewRequest::Fit,
            // 100% はメニュービューアだけ。
            _ => return,
        };
        if !self.timeline_viewer_shown() {
            return;
        }
        self.view_request = Some(request);
    }

    /// Timeline ▸ Add Chapter Point and its *: a chapter point at the playhead of [`Self::chapter_point_timeline`]. The
    /// Timeline Viewer in use adds it as it draws, at its playhead. M6.1602: the Monitor in use adds it at its playhead
    /// at once, as its Add Chapter button does (the playhead it shares with the Timeline Viewer). It went through the
    /// Timeline Viewer, put in front for it: with the Monitor's frame maximized the viewer was not drawn, and nothing
    /// was added until the frame was back to its size (then at the playhead of that time); with the Monitor in one
    /// frame with the Timeline Viewer, the viewer came in front of it, and the next * and the row did nothing (the
    /// Monitor in use was not in front).
    fn add_chapter_point(&mut self, ctx: &egui::Context) {
        let Some(id) = self.chapter_point_timeline() else {
            return;
        };
        if self.active_panel == Some(Panel::Monitor) {
            let now = self.monitor_playhead(ctx, crate::monitor_show::OnMonitor::Timeline(id));
            // (M6.1757: 0.4 seconds from the others, `add_chapter_at`.)
            if self.chapter_adds_at(id, now) {
                let _ = self.add_chapter_at(id, crate::timeline_view::seconds_to_ticks(now));
            }
            return;
        }
        self.view_request = Some(ViewRequest::AddChapterPoint);
    }

    /// M6.757: 表示メニューのズームがメニュービューアに効くか: メニュービューアが前に出ていて、タイムラインビューアが
    /// 出ていないか、両方が出ていて最後に押したのがメニュービューア。
    fn zooms_menu_viewer(&self) -> bool {
        if !self.panel_front(Panel::MenuViewer) {
            return false;
        }
        !self.timeline_viewer_shown() || self.active_panel == Some(Panel::MenuViewer)
    }

    fn run_overlay_action(&mut self, action: Action) {
        match action {
            // M6.765: Encore の表示メニューのこの 4 つは 1 つを選ぶ: 選んでいるものをもう一度選んでも変わらず、
            // ハイライトを消すのは Show Menu Image（Ctrl+2）。メニュービューアのハイライトのボタンは押し直しで消える
            // （M6.489、toggle_highlight_preview）。
            Action::ShowMenuImage => self.highlight_preview = None,
            Action::ShowNormal => self.highlight_preview = Some(HighlightPreview::Normal),
            Action::ShowSelected => self.highlight_preview = Some(HighlightPreview::Selected),
            Action::ShowActivated => self.highlight_preview = Some(HighlightPreview::Activated),
            Action::ShowSafeAreas => self.show_safe_areas = !self.show_safe_areas,
            Action::ShowRouting => self.show_routing = !self.show_routing,
            Action::ShowGuides => self.show_guides = !self.show_guides,
            Action::SnapToGuides => self.snap_to_guides = !self.snap_to_guides,
            Action::LockGuides => self.lock_guides = !self.lock_guides,
            Action::ShowAllThumbnails => self.toggle_flow_thumbnails(),
            Action::ShowChapterNames => self.show_chapter_names = !self.show_chapter_names,
            _ => {}
        }
    }

    /// ビルドのタブを前面に出す。
    pub(crate) fn show_build_tab(&mut self) {
        self.show_panel(Panel::Build);
    }

    /// パネルの表示を切り替える: 前面に出ているパネルなら閉じ、そうでなければ前面に出す（閉じていれば開く）。
    fn toggle_window(&mut self, action: Action) {
        match (action, window_panel(action)) {
            (Action::WindowCheck, _) => self.check_window.open = !self.check_window.open,
            (_, Some(panel)) => self.toggle_panel(panel),
            _ => {}
        }
    }
}

/// ウィンドウメニューの項目のパネル。
fn window_panel(action: Action) -> Option<Panel> {
    Some(match action {
        Action::WindowBuild => Panel::Build,
        Action::WindowDisc => Panel::Disc,
        Action::WindowFlowchart => Panel::Flowchart,
        Action::WindowMenus => Panel::Menus,
        Action::WindowMonitor => Panel::Monitor,
        Action::WindowProject => Panel::Project,
        Action::WindowProperties => Panel::Properties,
        Action::WindowTimelines => Panel::Timelines,
        Action::WindowLayers => Panel::Layers,
        Action::WindowProgress => Panel::Progress,
        Action::WindowCharacter => Panel::Character,
        Action::WindowStyles => Panel::Styles,
        Action::WindowMetadata => Panel::Metadata,
        Action::WindowLibrary => Panel::Library,
        Action::WindowMenuViewer => Panel::MenuViewer,
        Action::WindowSlideshowViewer => Panel::SlideshowViewer,
        Action::WindowTimelineViewer => Panel::TimelineViewer,
        // M6.1308: a panel, as in Encore (before, the bar above the panels: M6.339).
        Action::WindowTools => Panel::Tools,
        _ => return None,
    })
}

/// ウィンドウメニューに並べるパネル（Encore と同じ順。ディスクは DiscCraft だけのパネルで、英語名の順の位置に置く）。
const WINDOW_ACTIONS: [Action; 19] = [
    Action::WindowBuild,
    Action::WindowCharacter,
    Action::WindowCheck,
    Action::WindowDisc,
    Action::WindowFlowchart,
    Action::WindowLayers,
    Action::WindowLibrary,
    Action::WindowMenus,
    Action::WindowMetadata,
    Action::WindowMonitor,
    Action::WindowProgress,
    Action::WindowProject,
    Action::WindowProperties,
    Action::WindowTimelines,
    Action::WindowTools,
    Action::WindowMenuViewer,
    Action::WindowSlideshowViewer,
    Action::WindowStyles,
    Action::WindowTimelineViewer,
];

impl DiscCraftApp {
    /// Edit ▸ History ▸: the steps that can be redone (the farthest first), then the ones that can be undone (the newest
    /// first). Choosing "Undo X" takes X back too, with every step above it; choosing "Redo X" redoes up to and
    /// including X. The steps' names are the commands' English labels, translated (M16.3).
    fn history_menu(&self, m: &mut dyn MenuSink) {
        let redo = self.session.redo_labels();
        let undo = self.session.undo_labels();
        let (redo_details, undo_details) =
            (self.session.redo_details(), self.session.undo_details());
        let named = |label: &str, detail: Option<&Option<String>>| {
            step_name(label, detail.and_then(Option::as_deref))
        };
        m.submenu(
            tl!("History"),
            !redo.is_empty() || !undo.is_empty(),
            &mut |m| {
                if redo.is_empty() && undo.is_empty() {
                    m.note(tl!("(none)"));
                }
                for (index, label) in redo.iter().enumerate() {
                    m.command(
                        tlf!(
                            "Redo {action}",
                            action = named(label, redo_details.get(index))
                        ),
                        MenuCommand::History {
                            undo: false,
                            steps: redo.len().saturating_sub(index),
                        },
                        true,
                        None,
                    );
                }
                for (index, label) in undo.iter().rev().enumerate() {
                    let detail = undo
                        .len()
                        .checked_sub(index.saturating_add(1))
                        .and_then(|at| undo_details.get(at));
                    m.command(
                        tlf!("Undo {action}", action = named(label, detail)),
                        MenuCommand::History {
                            undo: true,
                            steps: index.saturating_add(1),
                        },
                        true,
                        None,
                    );
                }
            },
        );
    }
}

/// A step's name: the command's English label, translated, and what the step did when it was named (M6.530:
/// "Set Link → Making: Chapter 1").
fn step_name(label: &str, detail: Option<&str>) -> String {
    let label = crate::i18n::t(label);
    match detail {
        Some(detail) => format!("{label} → {detail}"),
        None => label.to_owned(),
    }
}

/// Edit ▸ Undo / Redo with the name of the step ("Undo Add Button"); the command's English label is translated.
fn undo_text(label: Option<&str>, detail: Option<&str>, undo: bool) -> String {
    match (label, undo) {
        (Some(label), true) => tlf!("Undo {action}", action = step_name(label, detail)),
        (Some(label), false) => tlf!("Redo {action}", action = step_name(label, detail)),
        (None, true) => tl!("Can't Undo").to_owned(),
        (None, false) => tl!("Can't Redo").to_owned(),
    }
}

/// A recent project's path as Encore's File menu shows it: its first two parts, "...", and the file name
/// (`C:\Users\...\DCSUBTEST.ncor`); a path of four parts or fewer as it is.
pub(crate) fn short_path(path: &std::path::Path) -> String {
    let parts: Vec<String> = path
        .components()
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .collect();
    if parts.len() <= 4 {
        return path.display().to_string();
    }
    let separator = std::path::MAIN_SEPARATOR;
    let clean = |part: &str| part.trim_end_matches(['\\', '/']).to_owned();
    let first = parts.first().map_or_else(String::new, |part| clean(part));
    let second = parts.get(1).map_or_else(String::new, |part| clean(part));
    let name = parts.last().map_or("", String::as_str);
    // A root ("\") has nothing left once cleaned: the drive and the root are one part to show.
    if second.is_empty() {
        let third = parts.get(2).map_or_else(String::new, |part| clean(part));
        return format!("{first}{separator}{third}{separator}...{separator}{name}");
    }
    format!("{first}{separator}{second}{separator}...{separator}{name}")
}

#[cfg(test)]
mod tests {
    use super::short_path;
    use std::path::Path;

    /// M6.969: a shortcut does not reach the window behind a dialog, also not behind the Build Progress dialog (Ctrl+M
    /// made a menu there); on the start screen, those of its own choices work.
    #[test]
    fn a_shortcut_does_nothing_behind_a_dialog() {
        use egui::{Key, Modifiers};
        let mut window = crate::ui_test::Window::new();
        let menus = |window: &crate::ui_test::Window| window.app.session.project.menus.len();
        let keys = [
            (Key::M, Modifiers::COMMAND),
            (Key::Z, Modifiers::COMMAND),
            (Key::Delete, Modifiers::NONE),
        ];
        let _ = window.press(keys[0].0, keys[0].1);
        assert_eq!(menus(&window), 1, "no dialog");

        window.app.build_failure = Some("stopped".to_owned());
        let _ = window.settle();
        for (key, modifiers) in keys {
            let _ = window.press(key, modifiers);
            assert_eq!(menus(&window), 1, "{key:?}");
        }
        assert!(window.app.build_failure.is_some());
        window.app.build_failure = None;
        window.app.build_job.begin();
        let _ = window.settle();
        for (key, modifiers) in keys {
            let _ = window.press(key, modifiers);
            assert_eq!(menus(&window), 1, "{key:?}, while a build runs");
        }
        window.app.build_job.finish(Err("stopped".to_owned()));
        window.app.build_failure = None;
        let _ = window.settle();

        window.app.session.dirty = false;
        window.app.welcome.open = true;
        let _ = window.settle();
        let _ = window.press(Key::M, Modifiers::COMMAND);
        assert_eq!(menus(&window), 1, "on the start screen");
        let _ = window.press(Key::N, Modifiers::COMMAND);
        assert!(window.app.welcome.new_project.is_some());
    }

    /// M6.757: View ▸ Zoom In / Zoom Out / Fit in Window / Actual Size (Ctrl+1) change the Menu Viewer's zoom when it is
    /// in front (and was last clicked, when the Timeline Viewer is in front too), as Encore's do the viewer in front;
    /// the timeline's zoom otherwise (Actual Size is the Menu Viewer's only).
    #[test]
    fn the_view_zoom_goes_to_the_viewer_in_front() {
        use crate::actions::Action;
        use crate::monitor::MonitorZoom;
        use crate::workspace::Panel;
        let mut app = crate::DiscCraftApp::new(&egui::Context::default());
        app.show_panel(Panel::MenuViewer);
        app.active_panel = Some(Panel::MenuViewer);
        assert!(app.panel_front(Panel::MenuViewer));
        assert_eq!(app.menu_zoom, MonitorZoom::Fit);
        let steps = [
            (Action::ZoomIn, MonitorZoom::Percent(100)),
            (Action::ZoomIn, MonitorZoom::Percent(200)),
            (Action::ZoomOut, MonitorZoom::Percent(100)),
            (Action::ZoomOut, MonitorZoom::Percent(75)),
            (Action::FitInWindow, MonitorZoom::Fit),
            (Action::ActualSize, MonitorZoom::Percent(100)),
        ];
        for (action, zoom) in steps {
            app.run_view_action(action);
            assert_eq!(app.menu_zoom, zoom, "{action:?}");
            assert!(app.view_request.is_none(), "not the timeline's");
        }

        app.show_panel(Panel::TimelineViewer);
        app.active_panel = Some(Panel::TimelineViewer);
        app.run_view_action(Action::ActualSize);
        assert!(app.view_request.is_none(), "no 100 % for the timeline");
        app.run_view_action(Action::ZoomIn);
        assert_eq!(app.view_request, Some(super::ViewRequest::Zoom(1)));
        assert_eq!(
            app.menu_zoom,
            MonitorZoom::Percent(100),
            "the menu's as it was"
        );
    }

    /// M6.765: View ▸ Show Menu Image (Ctrl+2) and Show Normal / Selected / Activated Subpicture (Ctrl+3 to 5) choose
    /// one of four, as Encore's: choosing the one shown keeps it, and Show Menu Image takes the highlights away.
    #[test]
    fn the_view_menu_chooses_one_of_four_highlight_views() {
        use crate::actions::Action;
        use crate::menu_editor::HighlightPreview;
        let mut app = crate::DiscCraftApp::new(&egui::Context::default());
        assert_eq!(app.highlight_preview, None, "the menu image to begin with");
        let steps = [
            (Action::ShowSelected, Some(HighlightPreview::Selected)),
            (Action::ShowSelected, Some(HighlightPreview::Selected)),
            (Action::ShowActivated, Some(HighlightPreview::Activated)),
            (Action::ShowMenuImage, None),
            (Action::ShowMenuImage, None),
            (Action::ShowNormal, Some(HighlightPreview::Normal)),
        ];
        for (action, shown) in steps {
            app.run_overlay_action(action);
            assert_eq!(app.highlight_preview, shown, "{action:?}");
        }
    }

    /// The View menu's check rows, and whether each can be chosen.
    #[derive(Default)]
    struct CheckRows(Vec<(crate::actions::Action, bool)>);

    impl crate::menu_model::MenuSink for CheckRows {
        fn action(&mut self, _: crate::actions::Action, _: bool) {}
        fn action_as(&mut self, _: &str, _: crate::actions::Action, _: bool) {}
        fn check(&mut self, action: crate::actions::Action, _: bool) {
            self.0.push((action, true));
        }
        fn check_if(&mut self, action: crate::actions::Action, _: bool, enabled: bool) {
            self.0.push((action, enabled));
        }
        fn command(&mut self, _: String, _: super::MenuCommand, _: bool, _: Option<bool>) {}
        fn note(&mut self, _: &str) {}
        fn separator(&mut self) {}
        fn submenu(&mut self, _: &str, _: bool, build: &mut dyn FnMut(&mut dyn super::MenuSink)) {
            build(self);
        }
    }

    /// M6.1305, as in Encore: View ▸ Show Menu Image and Show Normal / Selected / Activated Subpicture are grey, and
    /// Ctrl+2 to Ctrl+5 do nothing, unless the Menu Viewer is the panel in use (Encore: its canvas has the focus). The
    /// other check rows of the View menu stay as they were.
    #[test]
    fn the_highlight_views_wait_for_the_menu_viewer() {
        use crate::actions::Action;
        use crate::app::Selection;
        use crate::menu_editor::HighlightPreview;
        use crate::workspace::Panel;
        use egui::{Key, Modifiers};
        let mut window = crate::ui_test::Window::new();
        let made = window.run("menu.create", serde_json::json!({ "name": "Main" }));
        let menu = made.get("menu").and_then(serde_json::Value::as_u64);
        let menu = disccraft_project::MenuId(menu.unwrap_or_default());
        window.app.select(Selection::Menu(menu));
        window.app.show_panel(Panel::MenuViewer);
        let _ = window.settle();
        let rows = |window: &crate::ui_test::Window| {
            let mut rows = CheckRows::default();
            window.app.view_menu(&mut rows);
            rows.0
        };
        let views = [
            Action::ShowMenuImage,
            Action::ShowNormal,
            Action::ShowSelected,
            Action::ShowActivated,
        ];
        window.app.active_panel = Some(Panel::Project);
        let grey = rows(&window);
        for view in views {
            assert!(grey.contains(&(view, false)), "{view:?} in {grey:?}");
        }
        assert!(grey.contains(&(Action::ShowSafeAreas, true)), "{grey:?}");
        for key in [Key::Num3, Key::Num4, Key::Num5] {
            window.app.active_panel = Some(Panel::Project);
            let _ = window.press(key, Modifiers::COMMAND);
            assert_eq!(window.app.highlight_preview, None, "{key:?}");
        }
        window.app.active_panel = Some(Panel::MenuViewer);
        let usable = rows(&window);
        for view in views {
            assert!(usable.contains(&(view, true)), "{view:?} in {usable:?}");
        }
        let _ = window.press(Key::Num4, Modifiers::COMMAND);
        assert_eq!(
            window.app.highlight_preview,
            Some(HighlightPreview::Selected)
        );
        // Ctrl+2 elsewhere leaves the highlights shown.
        window.app.active_panel = Some(Panel::Project);
        let _ = window.press(Key::Num2, Modifiers::COMMAND);
        assert_eq!(
            window.app.highlight_preview,
            Some(HighlightPreview::Selected)
        );
        window.app.active_panel = Some(Panel::MenuViewer);
        let _ = window.press(Key::Num2, Modifiers::COMMAND);
        assert_eq!(window.app.highlight_preview, None);
        // M6.1374: Ctrl+7 (Show Button Routing) too: nothing in the Project panel, a toggle in the Menu Viewer. The
        // View menu's row stays as it was (Encore not seen there).
        let routing = window.app.show_routing;
        window.app.active_panel = Some(Panel::Project);
        let _ = window.press(Key::Num7, Modifiers::COMMAND);
        assert_eq!(window.app.show_routing, routing);
        assert!(rows(&window).contains(&(Action::ShowRouting, true)));
        window.app.active_panel = Some(Panel::MenuViewer);
        let _ = window.press(Key::Num7, Modifiers::COMMAND);
        assert_eq!(window.app.show_routing, !routing);
    }

    /// M6.766 (GitHub #97): Object ▸ Thread Text into New Frame threads the selected paragraph text into a new frame
    /// and selects it; Remove Text Threading leaves each frame the text it shows, and the selection where it was.
    #[test]
    fn the_object_menu_threads_a_text_into_a_new_frame() -> Result<(), Box<dyn std::error::Error>> {
        use crate::actions::Action;
        let mut app = crate::DiscCraftApp::new(&egui::Context::default());
        let menu = app
            .session
            .execute("menu.create", &serde_json::json!({"name": "Main"}))?
            .get("menu")
            .and_then(serde_json::Value::as_u64)
            .ok_or("no menu")?;
        let story = "The quick brown fox jumps over the lazy dog and runs into the forest where the birds sing";
        app.session.execute(
            "menu.addText",
            &serde_json::json!({"menu": menu, "text": story, "x": 40, "y": 30, "boxWidth": 200}),
        )?;
        app.session.execute(
            "menu.setText",
            &serde_json::json!({"menu": menu, "index": 0, "boxHeight": 60}),
        )?;
        let menu = disccraft_project::MenuId(menu);
        app.show_panel(crate::workspace::Panel::MenuViewer);
        app.select_menu_text(menu, 0);
        app.run_object_action(Action::ThreadText);
        assert_eq!(app.selected_texts, [1]);
        let texts = |app: &crate::DiscCraftApp| {
            app.session
                .project
                .menu(menu)
                .map(|found| found.texts.clone())
                .unwrap_or_default()
        };
        assert!(texts(&app).iter().all(|text| text.thread.is_some()));
        assert!(
            texts(&app)
                .get(1)
                .is_some_and(|text| story.ends_with(&text.text))
        );
        app.run_object_action(Action::UnthreadText);
        assert_eq!(app.selected_texts, [1]);
        let texts = texts(&app);
        assert_eq!(texts.len(), 2);
        assert!(
            texts
                .iter()
                .all(|text| text.thread.is_none() && !text.text.is_empty())
        );
        Ok(())
    }

    /// Encore's File menu shows a recent project as `C:\Users\...\DCSUBTEST.ncor`; a short path as it is.
    /// The labels of a laid-out menu's rows (a separator as "-").
    fn labels(menu: &craft_menu::Menu) -> Vec<String> {
        menu.children
            .iter()
            .map(|node| match node {
                craft_menu::Node::Item(item) => item.label.clone(),
                craft_menu::Node::Submenu { label, .. } => format!("{label} ▸"),
                craft_menu::Node::Separator => "-".to_owned(),
                craft_menu::Node::Standard { label, .. } => label.clone(),
                _ => "?".to_owned(),
            })
            .collect()
    }

    /// M16.4: the menus are craft-menu's, laid out as the other Crafting Apps' are. On Windows About is last in
    /// Help, Preferences last in Edit and Exit last in File, and the language is chosen in Preferences; on macOS
    /// they and the language go to the app menu. Every row runs a command the bar can give back.
    #[test]
    fn the_menus_are_laid_out_as_the_other_crafting_apps() {
        use crate::menu_model::Commands;
        use craft_menu::{LayoutOptions, Target};
        let before = crate::i18n::current();
        let app = crate::DiscCraftApp::new(&egui::Context::default());
        crate::i18n::set_current(crate::i18n::Language::En);
        let mut commands = Commands::default();
        let model = app.menu_model(&mut commands);
        let options = LayoutOptions::new("DiscCraft");

        let windows = craft_menu::layout(&model, Target::Windows, &options).bar;
        let titles: Vec<&str> = windows
            .menus
            .iter()
            .map(|menu| menu.title.as_str())
            .collect();
        assert_eq!(
            titles,
            [
                "File", "Edit", "Object", "Menu", "Timeline", "View", "Window", "Help"
            ]
        );
        let last = |title: &str| {
            windows
                .menus
                .iter()
                .find(|menu| menu.title == title)
                .and_then(|menu| labels(menu).last().cloned())
        };
        assert_eq!(last("File").as_deref(), Some("Exit"));
        assert_eq!(last("Edit").as_deref(), Some("Preferences…"));
        assert_eq!(last("Help").as_deref(), Some("About DiscCraft"));
        assert!(
            windows
                .menus
                .iter()
                .all(|menu| !labels(menu).contains(&"Language ▸".to_owned())),
            "the language is in Preferences on Windows"
        );
        for item in windows.items() {
            if item.command.id == "disccraft.menu" {
                assert!(commands.get(&item.command).is_some(), "{}", item.label);
            }
        }

        let mac = craft_menu::layout(&model, Target::Mac, &options).bar;
        let app_menu = mac.menus.first().map(labels).unwrap_or_default();
        assert_eq!(
            mac.menus.first().map(|menu| menu.title.as_str()),
            Some("DiscCraft")
        );
        assert!(
            app_menu.contains(&"About DiscCraft".to_owned()),
            "{app_menu:?}"
        );
        assert!(app_menu.contains(&"Language ▸".to_owned()), "{app_menu:?}");
        crate::i18n::set_current(before);
    }

    #[test]
    fn a_recent_project_is_shown_as_encore_shows_it() {
        if cfg!(windows) {
            assert_eq!(
                short_path(Path::new(r"C:\Users\me\Documents\Discs\Movie.dcproj")),
                r"C:\Users\...\Movie.dcproj"
            );
            assert_eq!(
                short_path(Path::new(r"C:\Discs\Movie.dcproj")),
                r"C:\Discs\Movie.dcproj"
            );
        } else {
            assert_eq!(
                short_path(Path::new("/home/me/Discs/Movies/Movie.dcproj")),
                "/home/.../Movie.dcproj"
            );
            assert_eq!(
                short_path(Path::new("/home/Movie.dcproj")),
                "/home/Movie.dcproj"
            );
        }
    }
}
