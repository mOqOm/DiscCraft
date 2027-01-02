use crate::build_panel::{
    BuildJob, ProblemView, SimulateSummary, Usage, parse_problems, parse_usage,
};
use crate::i18n::{Language, tl, tlf};
use crate::menu_editor::{CanvasDrag, HighlightPreview, MenuTexture};
use crate::menubar::ViewRequest;
use crate::monitor::PreviewState;
use crate::welcome::{Welcome, WelcomeChoice};
use crate::workspace::{Dock, Panel, WorkspaceId, load_language, load_recent, load_workspace};

use disccraft_build::{BuildReport, OutputKind};
use disccraft_engine::{Session, find_command};
use disccraft_project::{
    AssetId, Capacity, DiscKind, Link, MenuId, Rect, TimelineId, VideoStandard,
};

use crate::file_dialogs::{Then, ask};
use craft_dialogs::FileDialog;
use egui::{self, Context, Ui};
use serde_json::{self, Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// M6.1441: the longest the estimate and the check wait for the files being opened (`asset.pending`'s `"warming"`) while no
/// more of them are opened; then they are made while they are, as before (a file on a drive that does not answer is not to
/// hold them for good).
const OPENING_STILL: std::time::Duration = std::time::Duration::from_secs(5);

/// Current central-panel selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Selection {
    None,
    Asset(AssetId),
    Timeline(TimelineId),
    Menu(MenuId),
    Slideshow(u64),
    Playlist(u64),
    /// A chapter playlist.
    ChapterPlaylist(u64),
    /// A folder of the Project panel (M6.1197: a click chooses it, as in Encore).
    Folder(u64),
}

/// M6.593: text typed into a field of the Properties panel and not yet committed, with what it is for. When the
/// selection moves on before the field commits it (a click on the menu or another item, handled before the panel is
/// drawn, so the field is not there to commit), it is committed to that target, as Encore keeps a name typed and
/// left with a click (a tester, 2026-12-02: names and button texts were lost unless Enter was pressed).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PendingText {
    /// An item's name (the Name row), with the other rows of its combined sheet that take it too (M6.1270).
    Name {
        item: Selection,
        text: String,
        together: Vec<Selection>,
    },
    /// A button's text.
    ButtonText {
        menu: MenuId,
        button: usize,
        text: String,
    },
}

/// Desktop application state.
pub struct DiscCraftApp {
    pub(crate) session: Session,
    pub(crate) selection: Selection,
    /// The item copied in the Project panel (Copy in its right-click menu), for Paste to make a copy of.
    pub(crate) project_clipboard: Selection,
    /// M6.1696: Copy put the name of [`Self::project_clipboard`] on the system's clipboard: buttons found there at a paste
    /// were copied after it, in another DiscCraft ([`crate::context_menus`]' `copy_item`).
    pub(crate) project_clipboard_told: bool,
    pub(crate) status: String,
    /// M6.1403: the status bar's words when they are of the item chosen (a delete it refused), which go when another item
    /// is chosen: they stayed under every item chosen after it.
    pub(crate) status_of_chosen: Option<String>,
    pub(crate) language: Language,
    /// The interface's theme, shared with the other Craft apps (M9.81).
    pub(crate) themes: crate::theme_choice::Themes,
    /// 使っているワークスペース。
    pub(crate) workspace: WorkspaceId,
    /// 今のパネルの並び（craft-ui のドッキング。ワークスペースから始まり、ドラッグやウィンドウメニューで変わる）。
    pub(crate) dock: Dock,
    /// 並びが変わって、まだ設定に保存していない。
    pub(crate) dock_dirty: bool,
    /// フレームを最大化 で最大化しているフレームのパネル（Encore と同じく、もう一度選ぶと元の大きさに戻る）。
    pub(crate) maximized_panel: Option<crate::workspace::Panel>,
    /// 前のフレームで描いた各パネルの中身の場所（パネルのメニューの ドッキングを解除 で、浮かべる窓の場所と大きさ）。
    pub(crate) panel_bodies: Vec<(crate::workspace::Panel, egui::Rect)>,
    /// The panel Ctrl+F6 takes the keyboard to in this pass (M6.1181, [`DiscCraftApp::panel_step_keys`]).
    pub(crate) keyboard_to: Option<crate::workspace::Panel>,
    /// M6.1413: the panel the keyboard goes to in the next pass (a new timeline's Timeline Viewer, once it is in front).
    pub(crate) keyboard_soon: Option<crate::workspace::Panel>,
    /// M6.1598: the timeline opened from the Project panel, whose chapter point chosen in the Timeline Viewer Properties
    /// shows when the viewer next draws it (Encore's sheet of what the panel in use has chosen).
    pub(crate) chapter_sheet_soon: Option<TimelineId>,
    /// M6.1413: the Project panel's chosen row while another item is chosen for Properties and its viewer: the one chosen
    /// there before New ▸ Timeline made a timeline (Encore keeps it chosen). `Some(Selection::None)`: none. Choosing
    /// anything ends it.
    pub(crate) project_kept: Option<Selection>,
    /// M6.1413: the timeline Import ▸ Timeline… opened in the Timeline Viewer and the Monitor without choosing it (as Encore):
    /// they show it, and Properties what is chosen. Choosing anything ends it.
    pub(crate) opened_unchosen: Option<TimelineId>,
    /// The workspace chosen in the Tools panel's list in this pass: the panels are arranged so once they are all drawn
    /// (M6.1342).
    pub(crate) workspace_to: Option<crate::workspace::WorkspaceId>,
    /// What the docking reads of each panel (its tab's text), kept between frames: it reads them again only when they
    /// change (M9.54).
    pub(crate) dock_specs: craft_ui::contract::Tracked<crate::dock::DiscSpecs>,
    /// The tab menu to show (M9.55): its window, its panel, where it opens, and whether it opens in this frame.
    pub(crate) tab_menu: Option<(egui::ViewportId, crate::workspace::Panel, egui::Pos2, bool)>,
    /// The shortcuts pressed in a panel's own OS window, run by the main window's next pass (M9.55).
    pub(crate) queued_actions: Vec<crate::actions::Action>,
    /// Whether a modal dialog was open in the main window at the end of its last pass: the panels in their own OS
    /// windows take no input meanwhile (M9.55).
    pub(crate) modal_open: bool,
    /// M6.1445: what had the keyboard at the start of the last pass with no modal dialog open ([`Self::give_focus_back`]):
    /// egui's widget, where the keyboard is its own (M6.1554).
    focus_before_dialog: Option<egui::Id>,
    /// M6.1445: what had the keyboard when the modal dialog open now opened (`Some(None)`: nothing), to have it back
    /// when the dialog closes.
    dialog_opener: Option<Option<egui::Id>>,
    /// The menu bar's rows chosen since the last frame, as the UI runtime fired them (M9.54).
    pub(crate) fired_menu: Vec<craft_keymap::CommandRef>,
    /// The commands of the menu rows the last frame laid out: a fired row names one of them.
    pub(crate) menu_commands: crate::menu_model::Commands,
    /// The menu bar as last laid out, kept so the bar redraws its last run while nothing changed.
    pub(crate) menu_bar_model: craft_ui::contract::Tracked<craft_menu::MenuBar>,
    /// 名前を付けて保存したワークスペース（作った順）。
    pub(crate) user_workspaces: Vec<String>,
    /// 「新規ワークスペース…」ダイアログの名前の欄（開いているときだけ）。
    pub(crate) new_workspace: Option<String>,
    /// 開いたプロジェクトのタイムラインの波形を、次のフレームで裏で作り始める。
    pub(crate) preload_waveforms: bool,
    /// 次のフレームで名前の入力欄にフォーカスを移す（名前の変更）。
    pub(crate) focus_rename: bool,
    /// M6.1578 (docs/encore-behavior.md 9.138): what is typed in the Properties panel's **Name** or **Button text**
    /// field waits while the menu bar has the keyboard (a press on the bar took it, or one of its menus is open), as
    /// Encore's field keeps it then: the field has the keyboard back when the bar lets go of it with no row chosen
    /// ([`Self::bar_lets_typing_go`]).
    pub(crate) typing_held: bool,
    /// M6.1578: [`Self::typing_held`] and the bar let go of the keyboard on the last pass: a row chosen there comes on
    /// this pass, before the field has the keyboard back.
    held_bar_closed: bool,
    /// M6.1578: a click neither on the menu bar nor on one of its menus while [`Self::typing_held`]: what is typed goes
    /// in when the menu closes, as with a click elsewhere.
    held_press_elsewhere: bool,
    /// M6.1578: where the menu bar was drawn on the last pass (a press there takes the keyboard from a field and keeps
    /// what is typed).
    pub(crate) menu_bar_rect: Option<egui::Rect>,
    /// タイムラインのビューへの依頼（ズーム、チャプターポイントの追加と消去）。
    pub(crate) view_request: Option<ViewRequest>,
    /// 最後に開いたメニュー / タイムライン / スライドショー（ビューアは選択が変わっても表示を続ける）。
    pub(crate) last_menu: Option<MenuId>,
    pub(crate) last_timeline: Option<TimelineId>,
    pub(crate) last_slideshow: Option<u64>,
    pub(crate) last_chapter_playlist: Option<u64>,
    /// M6.539: ビューアで開いた項目（開いた順に 1 つずつ。Encore のビューアのタブの ▼ の一覧。閉じると外れる）。
    pub(crate) opened: Vec<Selection>,
    /// チャプター再生リストビューアで選んだマスターのチャプター（再生リスト, チャプター番号）とエントリ。
    pub(crate) chapter_playlist_pick: Option<(u64, usize)>,
    /// M6.425: every master chapter picked (Shift / Ctrl+click, Ctrl+A) for the chapter playlist of
    /// `chapter_playlist_pick`, which is the anchor of a Shift+click range.
    pub(crate) chapter_playlist_picks: Vec<usize>,
    pub(crate) chapter_entry_pick: Option<(u64, usize)>,
    /// アセットの `asset.probe` の結果（キーはアセット ID）。
    pub(crate) durations: BTreeMap<u64, crate::project_panel::ProbeInfo>,
    /// The length measured of each timeline shown.
    pub(crate) timeline_lengths: BTreeMap<u64, crate::timeline_view::DurationProbe>,
    /// アセットのサムネール（`asset.thumbnail` の結果。作れなかったものは `None`）。
    pub(crate) thumbnails: BTreeMap<u64, Option<egui::TextureHandle>>,
    /// 映像アセットの最後のフレーム（タイムラインのビデオトラックの末尾に描く）。M6.1787: ファイルとその中の所ごと
    /// （[`crate::timeline_view::LastFrameKey`]）。
    pub(crate) last_frames:
        BTreeMap<crate::timeline_view::LastFrameKey, Option<egui::TextureHandle>>,
    /// M6.1428: the one of them being made on a thread of its own.
    pub(crate) last_frame_making: Option<crate::timeline_view::LastFrameMaking>,
    /// M6.1788: the timelines whose clips' files were found open for their last frame, with the project's document and
    /// revision then (`clip_files_pending`).
    pub(crate) clip_files_ready: Vec<(u64, u64, u64)>,
    /// M6.1787, for tests: the picture the Timeline Viewer last chose for the end of its timeline's last clip (the clip's
    /// last frame, or a still clip's picture).
    #[cfg(test)]
    pub(crate) end_picture: Option<egui::TextureHandle>,
    /// M6.1336: the pictures of still clips on the timelines, per picture asset and Scale with the frame's shape and
    /// standard (as the Monitor shows them).
    pub(crate) still_thumbs: BTreeMap<(u64, u8), Option<egui::TextureHandle>>,
    /// オーディオトラックの波形（アセットごと、別のスレッドで作る）。
    pub(crate) waveforms: crate::waveforms::Waveforms,
    /// The file each asset had, and the document and revision it was looked at ([`Self::follow_asset_files`]).
    pub(crate) asset_files: BTreeMap<u64, AssetLook>,
    pub(crate) asset_files_at: Option<(u64, u64)>,
    /// Which of the assets' files are there.
    pub(crate) file_watch: crate::file_watch::FileWatch,
    /// The pictures along the video clips in the Timeline viewer (M6.483).
    pub(crate) clip_thumbs: crate::clip_thumbs::ClipThumbs,
    /// 起動時のようこそ画面と新規プロジェクトダイアログ。
    pub(crate) welcome: Welcome,
    /// The file dialogs asked for and their answers (M9.64, [`crate::file_dialogs`]).
    pub(crate) dialogs: craft_dialogs::Dialogs<(FileDialog, Then)>,
    /// 最近使ったプロジェクト（新しい順）。
    pub(crate) recent: Vec<PathBuf>,
    /// 「プロジェクトをチェック」のウィンドウ。
    pub(crate) check_window: crate::check_window::CheckWindow,
    /// 未保存の変更の確認のあとに実行する操作。
    pub(crate) pending_action: Option<crate::confirm::PendingAction>,
    /// M6.688: an action that ends the project, asked while a build, Transcode Now or Render of it runs (Stop / Cancel).
    pub(crate) stop_prompt: Option<crate::confirm::PendingAction>,
    /// M6.1504: a save over another program's save of the project's file, waiting on whether to replace it.
    pub(crate) outside_prompt: Option<crate::saved_outside::OutsidePrompt>,
    /// M6.1307: a Delete that takes timelines, waiting on the question asked for each (Encore's).
    pub(crate) pending_removal: Option<crate::confirm::PendingRemoval>,
    /// M6.1307: the question was answered Yes for every timeline of the Delete being made.
    pub(crate) removal_asked: bool,
    /// M6.1374: a colour set's Delete, waiting on the question Encore asks first.
    pub(crate) pending_set_removal: Option<crate::confirm::PendingSetRemoval>,
    /// M6.688: that action after Stop, run once the job has ended.
    pub(crate) after_stop: Option<crate::confirm::PendingAction>,
    /// ビルドの前のチェックで問題が見つかり、「表示 / 無視して続行 / キャンセル」を出しているか。
    pub(crate) build_prompt: Option<crate::build_panel::BuildPrompt>,
    /// The build or the writing that has ended, until its dialog is closed (M6.1144).
    pub(crate) build_done: Option<crate::build_done::BuildDone>,
    /// A build that waits for an answer: a drive has too little room for it (M6.1064).
    pub(crate) room_prompt: Option<disccraft_build::room::RoomShort>,
    /// M6.1304: a DVD build that waits for an answer: the project has features a DVD does not support (Encore's
    /// warning). Whether Don't show again is ticked in it.
    pub(crate) dvd_features_prompt: Option<bool>,
    /// M6.1391: menus just imported with more buttons than a DVD's page has (Encore's Too Many Buttons).
    pub(crate) many_buttons: Option<crate::many_buttons::ManyButtons>,
    /// M6.1603: the timelines a file put in the place of an asset's, shorter than it, left black on.
    pub(crate) shorter_file: Option<crate::shorter_file::ShorterFile>,
    /// M6.1336: pictures put on a timeline that wait for their still duration (Encore's Edit Still Duration).
    pub(crate) still_prompt: Option<crate::still_duration::StillAsk>,
    /// 失敗したビルドのエラー。OK を押すまでダイアログに出す（M6.503）。
    pub(crate) build_failure: Option<String>,
    /// The same in the window's language, when it is one of the errors it knows (M6.1146).
    pub(crate) build_reason: Option<crate::build_failure::Reason>,
    /// M6.1633: lower rates that make the disc fit, of a build that stopped as its DVD image is larger than two layers:
    /// Build Again to Fit in the dialog.
    pub(crate) build_fit: Option<disccraft_build::DiscFit>,
    /// The dialog of a project that could not be opened or saved (M6.966).
    pub(crate) project_failure: Option<crate::failures::ProjectFailure>,
    /// タイムライン ▸ FilmCraft のマーカーを読み込み… のダイアログ（開いている間だけ）。
    pub(crate) film_marker_dialog: Option<crate::filmcraft::FilmMarkerDialog>,
    /// FilmCraft で書き出している最中のシーケンス（終わるとタイムラインになる）。
    pub(crate) film_export: Option<crate::filmcraft::FilmExport>,
    /// 確認済みで、ウィンドウを閉じてよい。
    pub(crate) allow_close: bool,
    /// 環境設定ダイアログ。
    pub(crate) prefs: crate::prefs::PrefsWindow,
    /// Audio Hardware Settings (M6.1315, opened from Preferences ▸ Audio/Video Output) while it is open: the device
    /// and the buffer size chosen in it, kept on OK.
    pub(crate) audio_hardware: Option<crate::prefs::AudioHardware>,
    /// Reset Warning Dialogs (M6.1489, opened from Preferences ▸ General) while it is open: the warnings it lists, each
    /// ticked or not.
    pub(crate) reset_warnings: Option<crate::prefs::ResetWarnings>,
    /// 環境設定 ▸ タイムライン（起動時に読み、変えたら保存する）。
    pub(crate) timeline_prefs: crate::workspace::TimelinePrefs,
    /// Preferences ▸ Preview: the player the previews stand for.
    pub(crate) preview_prefs: crate::workspace::PreviewPrefs,
    /// ライブラリパネルの状態。
    pub(crate) library: crate::library_panel::LibraryState,
    /// ユーザーがライブラリに足した項目（`library.json`）。
    pub(crate) user_library: crate::user_library::UserLibrary,
    /// The characters of the next text typed (Encore: the Character panel with nothing selected), as the fields
    /// `menu.setText` takes; empty: the defaults.
    pub(crate) next_text: serde_json::Map<String, serde_json::Value>,
    /// The clip chosen in the timeline viewer (Edit ▸ Clear and Ripple Delete act on it).
    pub(crate) clip_selection: Option<(TimelineId, crate::timeline_view::ClipPick)>,
    /// M6.1352: the clips chosen with it (or with `cue_focus`) when several are ([`crate::timeline_view::ClipPicks`]).
    pub(crate) clip_picks: Option<crate::timeline_view::ClipPicks>,
    /// M6.1357: the chapter points chosen together with clips or with each other (Encore's Edit ▸ Select All and
    /// Shift+click on a flag), by their numbers: their timeline and the numbers, none when empty.
    pub(crate) chapter_picks: Option<(TimelineId, Vec<usize>)>,
    /// The Library's New Set / Rename Set dialog while it is open.
    pub(crate) library_set_dialog: Option<crate::library_panel::SetNameDraft>,
    /// Files being taken into the Library (M6.403: Add Items from Files… / Import Folder…), and the set the files
    /// chosen one by one go into.
    pub(crate) library_import: Option<(crate::library_files::LibraryImport, String)>,
    /// M6.491: the Blu-ray's subtitles being taken out after an import.
    pub(crate) bluray_subtitles: Option<crate::bluray_import::SubtitleTaking>,
    /// The previews of the Library's own files, by file (`None`: it could not be drawn).
    pub(crate) library_previews: std::collections::HashMap<String, Option<egui::TextureHandle>>,
    /// 「一定間隔でチャプターポイントを追加」ダイアログ。
    pub(crate) chapter_interval: Option<crate::context_menus::ChapterInterval>,
    /// モニターに映しているタイムラインのフレーム（アセット ID、フレーム番号、テクスチャ）。
    pub(crate) monitor_frame: Option<(u64, i64, egui::TextureHandle)>,
    /// モニターの静止画を裏のスレッドでデコードする（スクラブで画面を止めない。開いた映像は使い回す）。
    pub(crate) monitor_loader: disccraft_engine::FrameLoader,
    /// いまデコードを頼んでいるモニターのフレーム（アセット ID とフレーム番号、大きさ）。
    pub(crate) monitor_wanted: Option<((u64, i64), (u32, u32))>,
    /// モニターに絵を出せない理由（デコードできない映像。黒い画面の上に出す）。
    pub(crate) monitor_note: Option<String>,
    /// M6.1424: the slideshow the Monitor shows, laid out.
    pub(crate) kept_show: Option<crate::monitor_show::KeptShow>,
    /// ツールバーの「メニューを PhotoCraft で編集」に描く PhotoCraft のアイコン（初めて描くときに読む）。
    pub(crate) photocraft_icon: Option<egui::TextureHandle>,
    /// 読んだ字幕（ファイルのもの、タイムラインのトラックのもの）。
    pub(crate) subtitle_cache:
        BTreeMap<crate::subtitles::CueSource, std::sync::Arc<Vec<crate::subtitles::SubtitleCue>>>,
    /// Subtitles drawn as on the disc, by what they are drawn from (see `subtitle_texture`).
    pub(crate) drawn_subtitles:
        std::collections::HashMap<u64, Option<(egui::TextureHandle, [f32; 4])>>,
    /// The subtitle tracks of a disc's own pictures read for the Monitor and the preview (M6.830).
    pub(crate) picture_subtitles: crate::picture_subtitles::PictureSubtitles,
    /// タイムライン ▸ 字幕を書き出し で選んだトラック（メニューを閉じてから保存する）。
    pub(crate) subtitle_export: Option<(TimelineId, usize)>,
    /// The macOS menu bar (M16.4: craft-menu's native menus, as the other Crafting Apps have), when installed; the
    /// menus are drawn in the window otherwise.
    pub(crate) native_menu: Option<craft_menu::NativeMenu>,
    /// モニターの拡大率。
    pub(crate) monitor_zoom: crate::monitor::MonitorZoom,
    /// メニュービューアの拡大率。
    pub(crate) menu_zoom: crate::monitor::MonitorZoom,
    /// ツールバーで選んでいるツール（選択 / テキスト / ズーム）。
    pub(crate) tool: crate::menu_text::Tool,
    /// The tool's key held down (the tool before it comes back).
    pub(crate) held_tool: Option<crate::menu_text::HeldTool>,
    /// メニュービューアで選んでいるテキスト（ビューアのメニューのテキストの番号。選んだ順で、最後が主）。M6.1496: いくつも
    /// 選べる（ダイレクト選択ツールの枠と Shift のクリック。docs/encore-behavior.md 9.126）。
    pub(crate) selected_texts: Vec<usize>,
    /// ドラッグ中のテキスト。
    pub(crate) text_drag: Option<crate::menu_text::TextDrag>,
    /// メニュービューアで選んでいる画像 / シェイプ（番号。選んだ順で、最後が主）。M6.1496: いくつも選べる。
    pub(crate) selected_graphics: Vec<usize>,
    /// ドラッグ中の画像 / シェイプ。
    pub(crate) graphic_drag: Option<crate::menu_graphic::GraphicDrag>,
    /// ダイレクト選択ツールで選んでいる、選んでいるボタンの中の部品（文字 / ビデオサムネール）。
    pub(crate) selected_part: Option<crate::menu_tools::ButtonPart>,
    /// ダイレクト選択ツールでドラッグ中の部品。
    pub(crate) part_drag: Option<crate::menu_tools::PartDrag>,
    /// M6.1331: ダイレクト選択ツールで選んでいる、メニューの PSD のレイヤー（PSD のレイヤー ID。最後が主）。
    pub(crate) selected_psd_layers: Vec<u32>,
    /// M6.1331: ダイレクト選択ツールで動かしている / 拡大・縮小している PSD のレイヤー。
    pub(crate) layer_drag: Option<crate::psd_layer_tool::LayerDrag>,
    /// M6.1497: ダイレクト選択ツールでまとめて動かしている、メニューで選んだもの（文字、画像、ボタン、PSD のレイヤー）。
    pub(crate) choice_drag: Option<crate::menu_choice::ChoiceDrag>,
    /// M6.1497: 続けた矢印キーで動かしたもの（続けた押しを 1 回の取り消しに）。
    pub(crate) nudge_run: Option<crate::menu_choice::NudgeRun>,
    /// M6.1611, for the sweep's check of undo: the arrow keys' presses that went into the last step.
    #[cfg(test)]
    pub(crate) nudges: crate::menu_choice::Nudges,
    /// 回転ツールで回しているテキスト / 画像。
    pub(crate) rotate_drag: Option<crate::menu_tools::RotateDrag>,
    /// 最後に押したパネル（Encore と同じく、Delete キーなどはこのパネルの選択に効く）。
    pub(crate) active_panel: Option<crate::workspace::Panel>,
    /// レイヤーパネルで閉じているボタンセット（メニューとボタンの番号）。初めは開いている（Encore と同じ）。
    pub(crate) collapsed_layers: std::collections::HashSet<(MenuId, usize)>,
    /// レイヤーパネルで、初めの開き方から開け閉めしたページのフォルダー（`(#) ページ n`）。初めは、ビューアに
    /// 出ているページのフォルダーだけが開いている。
    pub(crate) toggled_pages: std::collections::HashSet<MenuId>,
    /// M10.47: PSD のレイヤーの木で、人が開け閉めしたグループ（ファイルのパスと、上からの番号の道）と、開いているか。
    /// 表示するページが変わってもそのまま（M10.48）。
    pub(crate) psd_groups_open: std::collections::HashMap<(String, Vec<usize>), bool>,
    /// ドラッグ中のボタンのルート（ルートを手で決めるとき）。
    pub(crate) route_drag: Option<crate::route_drag::RouteDrag>,
    /// 開いている「ユーザー操作」ダイアログ。
    pub(crate) user_ops_dialog: Option<crate::user_ops::UserOpsDialog>,
    /// 開いている「再生リストの名前」ダイアログ（Encore の 新規 ▸ 再生リスト…）の入力中の名前。
    pub(crate) playlist_name_dialog: Option<String>,
    /// M6.1304: the New Folder Name dialog while it is open (Encore's New ▸ Folder…): the name typed, and the folder the
    /// new one goes in (`None`: the top level).
    pub(crate) folder_name_dialog: Option<(String, Option<u64>)>,
    /// The Transcode Settings dialog, while it is open.
    pub(crate) transcode_settings_dialog: Option<crate::transcode_settings::TranscodeDraft>,
    /// The user's quality presets (name, kbit/s), and the Edit Quality Presets dialog's copy while it is open.
    pub(crate) quality_presets: Vec<crate::workspace::QualityPreset>,
    pub(crate) quality_presets_dialog: Option<crate::transcode_settings::PresetsDraft>,
    /// Timeline ▸ Edit Timeline Color Set…: the timeline whose dialog is open.
    pub(crate) timeline_color_set_dialog: Option<TimelineId>,
    /// Timeline ▸ Import Subtitles ▸ Image Script / FAB Image Script: the script being imported (Map Colors).
    pub(crate) image_script_import: Option<crate::image_script::ImageScriptImport>,
    /// M6.1299: the colours Map Colors starts with, as in Encore: white, red and black the first time, then those last
    /// confirmed with OK, until the app is closed (not saved).
    pub(crate) image_script_colors: disccraft_project::ImageCueColors,
    /// Where the video goes out (Preferences ▸ Audio/Video Output), and whether it stays up in the background.
    pub(crate) video_output: crate::video_out::VideoOutput,
    pub(crate) video_output_in_background: bool,
    /// Preferences ▸ General ▸ Playback quality: how large the Monitor plays a title's pictures (M6.341).
    pub(crate) playback_quality: crate::workspace::PlaybackQuality,
    /// The picture the Monitor showed of a title this frame: what goes out.
    pub(crate) video_out_frame: Option<crate::video_out::VideoFrame>,
    /// The Styles panel: the set shown, the style selected, the user's styles.
    pub(crate) styles: crate::styles_panel::StylesState,
    /// The XMP metadata read of assets' files, for the Metadata panel (by asset).
    pub(crate) metadata_cache:
        std::collections::HashMap<u64, std::sync::Arc<disccraft_engine::metadata::Metadata>>,
    /// What the Metadata panel's search field holds.
    pub(crate) metadata_search: String,
    /// M6.396 / M6.397: the Metadata panel's editable properties of the asset shown: the asset, the values read and
    /// the values being edited, by key (`dc:title`).
    pub(crate) metadata_draft: Option<(
        u64,
        std::collections::HashMap<String, String>,
        std::collections::HashMap<String, String>,
    )>,
    /// The Interpret Footage dialog, while it is open.
    pub(crate) interpret_footage_dialog: Option<crate::interpret_footage::InterpretDraft>,
    /// File ▸ Import ▸ Blu-ray…: the disc's playlists to choose from (M6.429).
    pub(crate) bluray_dialog: Option<crate::bluray_import::BlurayDraft>,
    /// 開いている「リンクの指定」ダイアログ（Ctrl+L）。
    pub(crate) link_dialog: Option<crate::link_dialog::LinkDialog>,
    /// The Drop Shadow dialog while it is open.
    pub(crate) shadow_dialog: Option<crate::shadow_dialog::ShadowDialog>,
    /// The rendered motion menu the project preview is playing (M6.334).
    pub(crate) preview_motion: Option<crate::project_preview::MotionPlay>,
    /// The motion menu that the preview's Render is rendering (M6.1145).
    pub(crate) preview_render: Option<disccraft_project::MenuId>,
    /// The Layer Effects dialog of an image or a shape, while it is open (M6.332).
    pub(crate) effects_dialog: Option<crate::effects_dialog::EffectsDialog>,
    /// The Menu Color Set dialog while it is open.
    pub(crate) color_set_dialog: Option<crate::color_set_dialog::ColorSetDialog>,
    /// M6.1562: the New Color Set dialog (Encore's) of the Menu Color Set dialog or a timeline's or slideshow's colour
    /// set, while it is open.
    pub(crate) new_color_set: Option<crate::color_set_dialog::NewColorSet>,
    /// プロジェクトパネルの概要に出すメニューのサムネール（メニューの id → メニューのハッシュとテクスチャ）。
    pub(crate) menu_thumbnails: std::collections::HashMap<u64, (u64, Option<egui::TextureHandle>)>,
    /// ビデオのアセットの最初のフレーム（モーションメニューの背景を絵で見せる。アセットの id → RGB と大きさ）。
    /// このコンピューターのフォントのファミリー（フォントの一覧に使う。初めて使うときに読む）。
    pub(crate) font_families: Option<std::sync::Arc<Vec<String>>>,
    /// PhotoCraft で編集中のメニューの PSD（保存されたらメニューに反映する）。
    pub(crate) external_edits: Vec<crate::photocraft::ExternalEdit>,
    /// M6.750: メニューの PSD を書いているスレッド（書けたら開くか、保存したと出す）。
    pub(crate) psd_writes: Vec<crate::photocraft::PsdWrite>,
    /// M6.753: 裏のスレッドで動いている作業（ライブラリのレイヤーセットのレイヤーの PSD を書く）。
    pub(crate) background: Vec<crate::background::BackgroundJob>,
    /// 最後に PSD を調べた時刻（秒。1 秒ごとに調べる）。
    pub(crate) external_check: f64,
    /// リンクの欄の ▶ ▸ コピー で覚えたリンク。
    pub(crate) link_clipboard: Option<disccraft_project::Link>,
    /// プロジェクトパネルに出す項目の種類（Encore の左下の絞り込み）。
    pub(crate) project_filter: crate::project_panel::ProjectFilter,
    /// プロジェクトの表で隠している列（`ProjectColumn::ALL` の番号）。
    pub(crate) hidden_project_columns: Vec<usize>,
    /// 表の列の幅（見出しの右端をドラッグして決めたもの。設定に保存する）。
    pub(crate) column_widths: crate::theme::ColumnWidths,
    /// 列の幅が変わって、まだ設定に保存していない。
    pub(crate) column_widths_dirty: bool,
    /// プロジェクトの表で畳んでいるフォルダー。
    pub(crate) collapsed_folders: Vec<u64>,
    /// 名前を入力中のフォルダーと、その入力。
    pub(crate) renaming_folder: Option<(u64, String)>,
    /// 新規 ▸ で作る項目を入れるフォルダー（フォルダーの行の右クリックから作っているあいだだけ）。
    pub(crate) new_item_folder: Option<u64>,
    /// M6.1269: the rows of the Project panel chosen together with Ctrl or Shift, as in Encore (the chosen item among
    /// them); empty while one row or none is chosen.
    pub(crate) project_picks: Vec<Selection>,
    /// M6.1269: the row a Shift+click in the Project panel chooses from (the one clicked last without Shift).
    pub(crate) project_anchor: Option<Selection>,
    /// M6.1270: the rows of one kind chosen together whose combined sheet is being drawn (or whose link dialog or pick
    /// whip is being applied): a command that sets something of the shown item is made for each of them too
    /// ([`crate::combined`]).
    pub(crate) combined: Option<crate::combined::Combined>,
    /// M6.1270: the combined sheet's rows a pick whip dragged from it links (until the drag ends).
    pub(crate) whip_combined: Option<crate::combined::Combined>,
    /// フローチャートのノードにサムネールを出す（Encore の「すべてのサムネールを表示」）。
    pub(crate) flow_thumbnails: bool,
    /// フローチャートでボタンを隠しているメニュー（ノードの右クリックの「ボタンを表示」を外したもの）。
    pub(crate) flow_hidden_buttons: Vec<MenuId>,
    /// フローチャートの拡大率（Encore のフローチャートとトレイの間のスライダー。1 で Encore のいつもの大きさ）。
    pub(crate) flow_zoom: f32,
    /// フローチャートのノードに出すチャプターの絵（タイムライン、チャプター、その時刻、クリップの並びごと。M6.432、
    /// 見えなくなったものは捨てる M6.436）。
    pub(crate) flow_frames:
        std::collections::BTreeMap<(u64, u32, i64, u64), Option<egui::TextureHandle>>,
    /// フローチャートで親ごとに揃えるリンク（Encore: 最後にクリックしたボタンの行か子の箱のリンク。選択を外しても残り、
    /// 開き直すと既定の並び。M6.440）。
    pub(crate) flow_focus:
        std::collections::BTreeMap<crate::flowchart::NodeId, crate::flowchart::Port>,
    /// リンクを揃え直したクリックの的（次の描画で画面の同じ位置に留まるようスクロールする）。
    pub(crate) flow_anchor: Option<crate::flowchart::FlowAnchor>,
    /// フローチャートでクリックした場所（項目そのものか、その繰り返しか。Encore はそこだけ青く光らせ、ほかは灰色）。
    pub(crate) flow_clicked: Option<crate::flowchart::AnchorItem>,
    /// フローチャートの箱の絵になるチャプターのポスター（タイムラインはチャプター 1、チャプター再生リストは最初の項目。
    /// M6.439、鍵は `flow_frames` と同じ）。
    pub(crate) flow_node_frames:
        std::collections::BTreeMap<(u64, u32, i64, u64), Option<egui::TextureHandle>>,
    /// M6.1397: フローチャートのチャプターの絵のうち、別のスレッドで作っているもの（1 度に 1 枚）。
    pub(crate) flow_making: Option<crate::flowchart::FlowMaking>,
    /// M6.1397: フローチャートの前の描画で見えていた箱（木とトレイ）。チャプターの絵は見えている箱のものだけ作る。
    pub(crate) flow_in_sight: std::collections::BTreeSet<crate::flowchart::NodeId>,
    /// M6.1397: 今の描画で見えている箱（描きながら集める）。
    pub(crate) flow_seen: std::collections::BTreeSet<crate::flowchart::NodeId>,
    /// メニュービューアでピクセルをテレビ画面の縦横比に補正する（Encore の「テレビ画面に合わせてメニュー
    /// ピクセルを校正」。外すと 720x480 をそのままの比率で出す）。
    pub(crate) correct_pixel_aspect: bool,
    /// 表ごとの並べ替え（表の id → 列と向き）。
    pub(crate) table_sorts: std::collections::HashMap<&'static str, crate::theme::TableSort>,
    /// The first frame of each motion menu's video (asset, for a 16:9 menu: M6.406).
    pub(crate) first_frames:
        std::collections::HashMap<(u64, bool), Option<(std::sync::Arc<Vec<u8>>, usize, usize)>>,
    /// Frames of videos at a time (asset, ticks, what is asked of it), for a pop-up menu's background and the video
    /// thumbnails in the editor.
    pub(crate) timed_frames: std::collections::HashMap<
        (u64, i64, crate::menu_editor::FrameAsk),
        Option<(std::sync::Arc<Vec<u8>>, usize, usize)>,
    >,
    /// モニターに出す字幕トラック（タイムライン → 決めたときのトラック数と、出すトラック）。Encore の字幕トラックの
    /// 見出しの切り替えと同じく 0 本か 1 本で、表示の状態なので保存も取り消しもしない。M6.1335: Encore と同じく、開いた
    /// プロジェクトではどれも出さず（`reset_state`）、トラックの数が変わると（足したとき）いちばん新しいトラックを出す。
    pub(crate) shown_subtitles: std::collections::HashMap<TimelineId, (usize, Option<usize>)>,
    /// モニターで聞くオーディオトラック（タイムライン → 選んだときのトラック数と、選んだトラック）。
    pub(crate) heard_audio: std::collections::HashMap<TimelineId, (usize, usize)>,
    /// M6.1323: タイムラインの見出しで選んだトラック（タイムラインと字幕かどうか → 選んだときのトラック数と、選んだ
    /// トラック）。Encore と同じくオーディオと字幕で 1 本ずつ。表示の状態なので保存も取り消しもしない。M6.1335: Encore と
    /// 同じく、開いたプロジェクトでは字幕トラックをどれも選ばない（`reset_state`）。
    pub(crate) chosen_tracks: std::collections::HashMap<(TimelineId, bool), (usize, Option<usize>)>,
    /// M6.1323: 再生ヘッドが空き（クリップの間）にあるタイムライン（最後に描いたとき）。Encore と同じく、そこでは
    /// ポスターフレームを設定 と フレームをファイルとして保存… が灰色。
    pub(crate) playhead_in_gap: Option<TimelineId>,
    /// M6.1348: 再生ヘッドが、ビデオ、音、字幕の終わりより後（終わりより後に残ったチャプターの黒）にあるタイムライン（最後に
    /// 描いたとき）。Encore と同じく、そこでは チャプターポイントを追加 が灰色。M6.1590: 99 個のチャプターのタイムラインも。
    /// M6.1598: 再生ヘッドがチャプターポイントの上にあるものも（[`DiscCraftApp::chapter_adds_at`]。タイムラインビューアと
    /// モニターが描くときに覚える）。
    pub(crate) no_chapter_at_playhead: Option<TimelineId>,
    /// M6.1487: タイムラインビューアで選んでいるチャプターポイント（タイムラインと番号。最後に描いたとき）。Encore と同じく、
    /// ビューアで何も選んでいないとき 編集 ▸ クリア が灰色。
    pub(crate) viewer_chapter: Option<(TimelineId, usize)>,
    /// Which audio tracks are DTS, by their files and their sound stream (M6.1040).
    pub(crate) dts_tracks:
        std::cell::RefCell<std::collections::HashMap<(Vec<std::path::PathBuf>, u32), bool>>,
    /// モニターで入力中の字幕（字幕を追加したあとと、モニターの字幕をダブルクリックしたとき）。
    pub(crate) subtitle_edit: Option<crate::subtitle_edit::SubtitleEdit>,
    /// タイムラインの再生（タイムライン ▸ 再生、Space）。
    pub(crate) playback: Option<crate::playback::Playback>,
    /// M6.1437: a playback that goes on from the playhead when the mouse button is let go.
    pub(crate) play_on: Option<crate::playback::PlayOn>,
    /// M6.1740: the Monitor whose playhead the user put somewhere while it played (`note_playhead_put`): the playback goes
    /// on from there at the next pass, however near it is to where it played.
    pub(crate) playhead_put: Option<crate::monitor_show::OnMonitor>,
    /// M6.1635: the output of a playback of the Monitor that ended at the end of its timeline or slideshow, until the end of its
    /// sound is heard.
    pub(crate) monitor_heard: Option<crate::playback::HeardOut>,
    /// M6.1654: the longest that a clip made ready to come next on the Monitor took to have its first picture, in seconds, since
    /// the Monitor was last started.
    pub(crate) monitor_ready_took: f64,
    /// M6.1674: when the Monitor last looked at what to make ready next while it played ([`Self::make_next_ready`]), and the
    /// longest it went without looking since it was last started, in seconds: a window held up on a busy computer.
    pub(crate) monitor_looked: Option<std::time::Instant>,
    pub(crate) monitor_look_gap: f64,
    /// M6.1682: when the Monitor looked after going [`Self::monitor_look_gap`] without looking.
    pub(crate) monitor_look_gap_at: Option<std::time::Instant>,
    /// M6.1437: the slide to choose and show once the slides before it were removed while their show played.
    pub(crate) slide_to_show: Option<(u64, usize)>,
    /// How fast the Monitor plays a timeline (M6.427): 1 real time, 2 twice as fast. From the speed menu under
    /// the Monitor and J / K / L.
    pub(crate) playback_speed: f64,
    /// タイムラインのビデオクリップの位置（タイムラインごと。M6.1370）。
    pub(crate) clip_cache: crate::playback::ClipCache,
    /// Why an asset's video is converted for the project's Blu-ray (M6.376), by asset and Blu-ray format: read from
    /// the file once.
    pub(crate) bd_mismatch_cache: std::collections::HashMap<
        (u64, disccraft_project::BdVideo),
        Option<disccraft_build::BdMismatch>,
    >,
    /// ビルド結果のプレビューで再生しているタイトル。
    pub(crate) preview_playback: Option<crate::preview_playback::PreviewPlayback>,
    /// What the title or menu that the preview starts next comes after (M6.1521: its sound output, M6.1528: and what was made
    /// ready).
    pub(crate) preview_before: Option<crate::preview_playback::Before>,
    /// M6.1684: how the window looks at what the preview plays, for what is made ready ahead.
    pub(crate) preview_looks: crate::project_preview::PreviewLooks,
    /// The preview goes on over a join now (M6.1528).
    pub(crate) preview_joining: bool,
    /// When a lost sound output was last looked for, and when it last came back (M6.1528).
    pub(crate) sound_returns: (Option<std::time::Instant>, Option<std::time::Instant>),
    /// プロジェクトプレビューの窓（開いているときだけ）。
    pub(crate) project_preview: Option<crate::project_preview::ProjectPreview>,
    /// プレビューのタイトルの再生を一時停止している。
    pub(crate) preview_paused: bool,
    /// A Random or Shuffle chapter playlist's play order in the preview (its title, and the entries still to
    /// play, the one playing first), kept while it plays.
    pub(crate) preview_order: Option<(u8, Vec<u16>)>,
    /// 次にプレビューのタイトルを再生し始める位置（秒。一時停止からの再生、オーディオ / 字幕の切り替え）。
    pub(crate) preview_resume: Option<f64>,
    /// The slides' pictures shown in the preview, by asset (larger than the project's thumbnails).
    pub(crate) preview_slides: std::collections::HashMap<u64, Option<egui::TextureHandle>>,
    pub(crate) menu_texture: Option<MenuTexture>,
    /// M6.694: the menu's picture was asked for while a document of it was still being read: it is drawn again (the
    /// picture before stays until then).
    pub(crate) menu_texture_reading: bool,
    /// プロジェクトプレビューで再生中のタイトルに重ねる Blu-ray のポップアップメニューの絵（透明度つき。M6.624: 裏の
    /// スレッドで、タイトルが再生し始めたときから用意する）。
    pub(crate) popup_pages: crate::popup_prepare::PopupPages,
    /// メニュービューアで選んでいるボタン（選んだ順。最後が主で、プロパティはそのシートを出す）。
    pub(crate) selected_buttons: Vec<usize>,
    /// M6.593: what is being typed in a name or button text field, until it is committed ([`PendingText`]).
    pub(crate) pending_text: Option<PendingText>,
    /// M6.1518: whether the Properties panel's **Name** or **Button text** field was drawn on this pass (what is typed
    /// there is committed on the next pass when it was not: [`Self::commit_hidden_typing`]).
    pub(crate) typed_field_shown: bool,
    /// 編集 ▸ コピー / 切り取りしたボタン。
    pub(crate) button_clipboard: crate::button_edit::Clip,
    /// The layer last copied or cut (Edit ▸ Paste as Subpicture makes it a button's subpicture): a graphic layer, or
    /// (M6.1386) a layer of a menu's PSD.
    pub(crate) layer_clipboard: Option<crate::menu_graphic::CopiedLayer>,
    /// M6.1498: what Edit ▸ Copy kept of what the direct selection tool chose on a menu together, for Edit ▸ Paste.
    pub(crate) choice_clipboard: Option<crate::menu_choice::CopiedChoice>,
    /// M6.1318: the Character panel menu's Show Asian Text Options (Encore's): whether the panel shows Tsume,
    /// Mojikumi and Kinsoku. `None` follows the interface's language (on in Japanese, as in Encore's Japanese version).
    pub(crate) asian_text_options: Option<bool>,
    /// M6.1318: a change chosen in the Character panel's menu (Encore's kinsoku methods and Burasagari), given by the
    /// panel to what it shows when it draws next.
    pub(crate) character_change: Option<serde_json::Value>,
    /// The character format the Character panel showed last (the checks of its menu).
    pub(crate) character_format: Option<disccraft_project::TextFormat>,
    /// このフレームで Ctrl+V されたときのシステムのクリップボードの文字列。
    pub(crate) pasted_text: Option<String>,
    /// オブジェクト ▸ 整列 ▸ セーフエリアに相対的に整列。
    pub(crate) align_to_safe_area: bool,
    /// オブジェクト ▸ 均等配置 ▸ セーフエリアに相対的に均等配置。
    pub(crate) distribute_to_safe_area: bool,
    /// キャンバスの何もないところからのドラッグ（範囲で選ぶ）。
    pub(crate) marquee: Option<crate::menu_editor::Marquee>,
    pub(crate) button_label: String,
    pub(crate) button_label_menu: Option<MenuId>,
    pub(crate) button_label_button: Option<usize>,
    pub(crate) bg_color: [f32; 3],
    pub(crate) color_menu: Option<MenuId>,
    pub(crate) rename_key: Option<(&'static str, u64)>,
    pub(crate) rename_value: String,
    pub(crate) slide_asset: Option<AssetId>,
    /// スライドショービューアで選んだスライド（スライドショーの id, 番号）。プロパティはスライドのシートになる。
    pub(crate) slide_focus: Option<(u64, usize)>,
    /// M6.1276: the other slides chosen with `slide_focus` in its show (Ctrl / Shift+click in the slideshow viewer, as in
    /// Encore): [`Self::chosen_slides`].
    pub(crate) slide_picks: Vec<usize>,
    /// M6.1280: a slide's transition and Pan & Zoom taken by Copy Attributes in the slideshow viewer, for Paste
    /// Attributes (as Encore's, also into another slideshow).
    pub(crate) slide_attributes: Option<disccraft_project::SlideAttributes>,
    /// 再生リストのシートで選んだ項目（再生リストの id, 番号）。
    pub(crate) playlist_item_pick: Option<(u64, usize)>,
    pub(crate) canvas_drag: Option<CanvasDrag>,
    /// ドラッグ中のボタンの今の矩形（番号と矩形）。
    pub(crate) drag_rects: Vec<(usize, Rect)>,
    /// メニュービューアにセーフエリアを重ねるか（Encore のバーのボタン。M6.489 から初めは出さない）。
    pub(crate) show_safe_areas: bool,
    /// モニターにセーフエリアを重ねるか（Encore のモニターのボタン。初めは出さない）。
    pub(crate) show_monitor_safe_areas: bool,
    pub(crate) show_routing: bool,
    /// 表示 ▸ ガイドを表示 / ガイドにスナップ / ガイドをロック（ガイドを表示は M6.489 から初めはオフ。新規ガイドを
    /// 打つとオンになる）。
    pub(crate) show_guides: bool,
    pub(crate) snap_to_guides: bool,
    pub(crate) lock_guides: bool,
    /// 「新規ガイド」ダイアログ。
    pub(crate) guide_dialog: Option<crate::guides::GuideDialog>,
    /// ドラッグ中のガイド。
    pub(crate) guide_drag: Option<crate::guides::GuideDrag>,
    /// タイムラインのチャプターポイントの横に名前を出すか（表示 ▸ チャプター名を表示）。
    pub(crate) show_chapter_names: bool,
    /// タイムライン ▸ オーディオトラックを追加… / 字幕トラックを追加… のダイアログ。
    pub(crate) track_dialog: Option<crate::track_dialog::TrackDialog>,
    /// M6.1475: the side and the place from the top that the last subtitle import was given (the next one starts so).
    pub(crate) subtitle_import_look: crate::track_dialog::ImportLook,
    /// ヘルプ ▸ DiscCraft について… のダイアログを開いているか。
    pub(crate) about_open: bool,
    /// ヘルプ ▸ システム互換性レポート… が開いている。
    pub(crate) system_report_open: bool,
    /// Help ▸ Check for Updates… and the check at start (M9.65, [`crate::updates`]).
    pub(crate) updates: crate::updates::Updates,
    /// The control channel of `disccraft --control` (M9.74, M9.82: craft-automation's, [`crate::control`]): `None`
    /// unless it was asked for.
    pub(crate) control: Option<crate::control::Control>,
    /// The autosave and the copies an earlier run left (M9.71, [`crate::recovery`]).
    pub(crate) recovery: crate::recovery::Recovery,
    /// M9.72: the requests of later launches (a project double-clicked while DiscCraft runs); `None` until the desktop
    /// app starts answering them ([`Self::serve_later_launches`]), and in tests.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) instance: Option<crate::instance::Instance>,
    /// ログに書いた最後のステータス（同じ文を何度も書かない）。
    pub(crate) logged_status: String,
    /// タイムラインビューアで選んだチャプターポイント。プロパティパネルはこのときチャプターのシートを出す。
    pub(crate) chapter_focus: Option<(TimelineId, usize)>,
    /// タイムラインビューアで選んだ字幕（タイムライン、字幕トラック、字幕の番号）。プロパティはそのシートになる。
    pub(crate) cue_focus: Option<(TimelineId, usize, usize)>,
    /// M6.1230: the subtitle clip Edit ▸ Copy or Cut kept, for Paste.
    pub(crate) cue_clipboard: Option<crate::subtitle_clips::CueClip>,
    /// M6.1354: what Fix Gaps did, said until OK is pressed as Encore says it: every gap fixed (`true`), or some left.
    pub(crate) gaps_told: Option<bool>,
    /// チャプターのシートの入力欄が表しているチャプター（タイムラインの id, 番号）。
    pub(crate) chapter_key: Option<(u64, usize)>,
    /// チャプターのシートの名前の入力欄。
    pub(crate) chapter_name_value: String,
    /// チャプターのシートのインの入力欄。
    pub(crate) chapter_in_value: String,
    /// チャプターのシートのポスターフレームの入力欄。
    pub(crate) chapter_poster_value: String,
    /// メニュービューアで全部のボタンに重ねるサブピクチャの状態（Encore の 標準 / 選択時 / アクティベート時。
    /// M6.489: 初めはどれでもない。1 つずつで、押しているものをもう一度押すと消える）。
    pub(crate) highlight_preview: Option<HighlightPreview>,
    pub(crate) preview: PreviewState,
    pub(crate) build_output: OutputKind,
    pub(crate) build_path: String,
    /// M6.1175: the Location DiscCraft filled in itself ([`Self::follow_location`]); `None`: the user's, or none yet.
    pub(crate) filled_location: Option<crate::build_panel::FilledLocation>,
    pub(crate) build_job: BuildJob,
    /// 「今すぐトランスコード」の裏の仕事（ビルドと同じキャッシュに変換だけを作る）。
    pub(crate) transcode_job: BuildJob,
    pub(crate) last_build: Option<BuildReport>,
    /// The user manual's screenshot script being played (M15.1, `DISCCRAFT_CAPTURE`).
    pub(crate) doc_capture: Option<crate::doc_capture::DocCapture>,
    pub(crate) last_output_kind: Option<OutputKind>,
    pub(crate) simulate: Option<SimulateSummary>,
    /// The structural check of the built disc (M6.716), from the preview or Simulate.
    pub(crate) disc_check: Option<crate::disc_check::DiscCheck>,
    pub(crate) usage: Option<Usage>,
    pub(crate) problems: Vec<ProblemView>,
    /// A media file is still being opened on its own thread (a long file takes seconds): the estimate, the check
    /// and the transcode status wait for it instead of holding up the window.
    pub(crate) media_pending: bool,
    /// M6.1441: whether media files were being read or opened when the window last asked (`asset.pending`'s `"pending"`
    /// and `"warming"`; not only thumbnails being made).
    pub(crate) files_being_read: bool,
    /// M6.1441: how many files were being opened when the window last asked, and since when that many ([`OPENING_STILL`]).
    pub(crate) opening: Option<(usize, std::time::Instant)>,
    /// M6.1441: a check was made while files were being read: it is made again once they are.
    pub(crate) checked_while_read: bool,
    /// The assets whose files are being read, and what the status bar said before that (M6.1062).
    pub(crate) media_waiting: std::collections::BTreeSet<u64>,
    pub(crate) status_before_media: String,
    /// What the last refresh after an edit could not work out, and why (said already).
    pub(crate) refresh_error: Option<String>,
    pub(crate) usage_dirty: bool,
    pub(crate) check_dirty: bool,
    /// M6.1376: the estimate and the check the user asked for (Refresh Usage, Check Project), said in the status bar when
    /// their answers come.
    pub(crate) usage_asked: bool,
    pub(crate) check_asked: bool,
    /// M6.1616: Use the Usual Bit Rate was pressed: the next refresh takes the lower rates back first, off this thread.
    pub(crate) forget_fit_due: bool,
    /// M6.1376: the link targets of the project as it is ([`DiscCraftApp::kept_link_targets`]), without and with the
    /// chapters.
    pub(crate) kept_targets: std::cell::RefCell<[Option<crate::menu_editor::KeptTargets>; 2]>,
    /// The estimate, check and transcode status being worked out after an edit, off this thread (M6.671).
    pub(crate) refresh_job: Option<crate::refresh::Job>,
    /// Waits for [`Self::refresh_job`] in the pass that starts it (the headless test window: what it draws then is
    /// what a pass drew when the work was done on this thread).
    pub(crate) wait_refresh: bool,
    /// A refresh job starts once this is no longer set: nothing (a test holds it, to see that the window goes on).
    pub(crate) refresh_hold: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    /// M6.1290: whether each slideshow is rendered, for the line over its slides' tiles (worked out off this thread).
    pub(crate) render_lines: crate::render_lines::RenderLines,
    /// M6.694: the window's pass waits for the layered documents (PSDs) it draws, and a command reads its file when
    /// asked, as before (the headless test window); otherwise a document not read yet is read on a thread of its
    /// own and drawn when it is ([`disccraft_photo::NoWait`], [`Self::after_reading`]).
    pub(crate) wait_reads: bool,
    /// M6.694: what waits for its documents to be read on threads of their own ([`Self::after_reading`]).
    pub(crate) pending_reads: Vec<crate::document_reads::PendingRead>,
    /// M6.1399: the edits put off until what they need of a video is read, in the order they were asked
    /// ([`Self::run_command_for`]).
    pub(crate) put_off: std::collections::VecDeque<crate::put_off::PutOffEdit>,
    /// M6.1413: what waits for those edits to be made (a close, an open, a build), with its dialog meanwhile.
    pub(crate) after_put_off: Option<crate::put_off::AfterPutOff>,
    /// M6.1663: since when the edits put off whose files are read wait for a pass without the user's input
    /// ([`Self::poll_put_off`]).
    pub(crate) put_off_held: Option<std::time::Instant>,
    /// M6.1675: the steps of the edits put off since Stop Reading left out imports or timelines, while one asked for before
    /// it is still to be made ([`crate::put_off::LeftOut`]).
    pub(crate) put_off_left: Option<crate::put_off::LeftOut>,
    /// M6.1693: the subtitle clips the Subtitle Clip sheet moved while edits were put off, which a time typed behind them
    /// follows ([`Self::type_cue_time`]); emptied when one is typed with none put off.
    pub(crate) cue_moves: Vec<crate::clip_sheets::CueMove>,
    /// アセットごとのトランスコードステータス（`asset.transcodeStatus`）。
    pub(crate) transcode: BTreeMap<u64, crate::project_panel::TranscodeState>,
    /// The assets the running build or Transcode Now has to transcode, as they were when it started: the Progress
    /// panel lists those not transcoded yet (Encore's list of the transcodes, M6.340).
    pub(crate) transcode_queue: Vec<u64>,
    /// When the Progress panel last had the transcode status looked at again while a job ran.
    pub(crate) transcode_queue_checked: Option<std::time::Instant>,
    /// Whether each video asset would fit a DVD and a Blu-ray as it is (`asset.transcodeStatus`'s "fitsDvd" and
    /// "fitsBluray"), whether or not a preset of its own transcodes it all the same.
    pub(crate) transcode_fits: BTreeMap<u64, (bool, bool)>,
    /// M6.1478: what a build takes out into its cache of the videos that go on a DVD as they are, and is not there yet
    /// (`asset.transcodeStatus`'s "takenOutBytes", worked out off this thread: it reads the files), for the check of the
    /// room before a build. M6.1530: and all else it makes there but the titles a Blu-ray encodes itself
    /// (`disccraft_build::room::taken_out`).
    pub(crate) taken_out: u64,
    /// M6.1711: the videos "Untranscoded" only as the build makes again in its place what its cache has of them
    /// (`asset.transcodeStatus`'s "madeAgain"): the check of the room before a build counts none of it.
    pub(crate) made_again: std::collections::BTreeSet<u64>,
    /// M6.1798: the assets transcoded for the other kind of disc (`asset.transcodeStatus`'s "otherKind").
    pub(crate) transcoded_other: std::collections::BTreeSet<u64>,
    /// Why a video that is otherwise a DVD's is converted for one (`asset.transcodeStatus`'s "dvdReason", M6.1033).
    pub(crate) dvd_reasons: BTreeMap<u64, Value>,
    /// M6.1769: why an asset's Dolby Digital is converted rather than going on as it is (`asset.transcodeStatus`'s
    /// "soundReason": it changes its form where a title plays it).
    pub(crate) sound_reasons: BTreeMap<u64, Value>,
    /// トランスコードステータスを問い合わせたときのビルドの出力先。変わったら問い合わせ直す。
    pub(crate) transcode_for: Option<(PathBuf, OutputKind)>,
    pub(crate) transcode_dirty: bool,
    /// The Build panel's disc output and the writing of discs (M9.35).
    pub(crate) disc: crate::disc_writer::DiscWriter,
    /// The Build panel's Source (M6.504, M6.754).
    pub(crate) build_source: crate::build_source::BuildSource,
    /// The Build Progress dialog's timing and the taskbar button (M6.505).
    pub(crate) progress_watch: crate::build_progress::ProgressWatch,
    /// File ▸ Create Disc Label…'s dialog while it is open (M6.506).
    pub(crate) disc_label: Option<crate::disc_label::DiscLabelDialog>,
}

/// What an asset's length and pictures come from: its file, and how that is read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AssetLook {
    path: String,
    composition: Option<String>,
    pixel_aspect: Option<(u32, u32)>,
    ignore_alpha: bool,
}

impl AssetLook {
    fn of(asset: &disccraft_project::Asset) -> Self {
        Self {
            path: asset.path.clone(),
            composition: asset.composition.clone(),
            pixel_aspect: asset.pixel_aspect,
            ignore_alpha: asset.ignore_alpha,
        }
    }
}

/// The menu a command made (`{"menu": id}`).
pub(crate) fn menu_of(made: Option<&Value>) -> Option<u64> {
    made?.get("menu")?.as_u64()
}

impl DiscCraftApp {
    /// Creates a new application state.
    pub fn new(ctx: &Context) -> Self {
        // The settings file (M9.62): a `workspace.json` of the versions before is written to `config.toml` once.
        crate::workspace::open_settings();
        // Preferences that are not the window's own: the audio output device, and how many transcodes run at
        // a time.
        crate::audio_out::choose_device(crate::workspace::load_audio_device());
        crate::audio_out::choose_buffer(crate::workspace::load_audio_buffer());
        disccraft_build::set_parallel_transcodes(
            usize::try_from(crate::workspace::load_parallel_transcodes()).unwrap_or(0),
        );
        disccraft_platform::bound_transcodes_by_memory();
        disccraft_platform::bound_transcodes_by_room();
        disccraft_platform::decode_what_is_shown_first();
        disccraft_platform::use_for_transcodes(crate::workspace::load_hardware_encoder());
        // M6.1618: without Media Foundation, NVIDIA's own encoder is looked for (Preferences ▸ Memory asks) on a thread
        // of its own.
        disccraft_platform::look_for_nvenc_soon();
        disccraft_platform::set_hardware_speed(crate::workspace::load_hardware_speed());
        disccraft_platform::use_gpu_conversion(crate::workspace::load_gpu_conversion());
        ctx.request_repaint();

        crate::help::log(&format!(
            "DiscCraft {} started on {} ({})",
            disccraft_project::version::text(),
            std::env::consts::OS,
            std::env::consts::ARCH
        ));
        let (workspace, dock, user_workspaces) = load_workspace();
        let language = load_language();
        crate::i18n::set_current(language);
        let user_library = crate::user_library::UserLibrary::load();

        Self {
            session: Session::new(),
            selection: Selection::None,
            project_clipboard: Selection::None,
            project_clipboard_told: false,
            status: tl!("DiscCraft started").to_string(),
            status_of_chosen: None,
            language,
            themes: crate::theme_choice::Themes::open(ctx, crate::workspace::load_theme_choice()),
            workspace,
            dock,
            dock_dirty: false,
            maximized_panel: None,
            panel_bodies: Vec::new(),
            keyboard_to: None,
            keyboard_soon: None,
            chapter_sheet_soon: None,
            project_kept: None,
            opened_unchosen: None,
            workspace_to: None,
            dock_specs: craft_ui::contract::Tracked::default(),
            tab_menu: None,
            queued_actions: Vec::new(),
            modal_open: false,
            focus_before_dialog: None,
            dialog_opener: None,
            fired_menu: Vec::new(),
            menu_commands: crate::menu_model::Commands::default(),
            menu_bar_model: craft_ui::contract::Tracked::new(craft_menu::MenuBar::new(Vec::new())),
            user_workspaces,
            new_workspace: None,
            preload_waveforms: false,
            focus_rename: false,
            typing_held: false,
            held_bar_closed: false,
            held_press_elsewhere: false,
            menu_bar_rect: None,
            view_request: None,
            last_menu: None,
            last_timeline: None,
            last_slideshow: None,
            last_chapter_playlist: None,
            opened: Vec::new(),
            chapter_playlist_pick: None,
            chapter_playlist_picks: Vec::new(),
            chapter_entry_pick: None,
            durations: BTreeMap::new(),
            timeline_lengths: BTreeMap::new(),
            thumbnails: BTreeMap::new(),
            last_frames: BTreeMap::new(),
            last_frame_making: None,
            clip_files_ready: Vec::new(),
            #[cfg(test)]
            end_picture: None,
            still_thumbs: BTreeMap::new(),
            waveforms: crate::waveforms::Waveforms::default(),
            asset_files: BTreeMap::new(),
            asset_files_at: None,
            file_watch: crate::file_watch::FileWatch::default(),
            clip_thumbs: crate::clip_thumbs::ClipThumbs::default(),
            welcome: Welcome::opened(),
            dialogs: {
                let ctx = ctx.clone();
                craft_dialogs::Dialogs::new(craft_dialogs::Wake::new(move || ctx.request_repaint()))
            },
            recent: load_recent(),
            check_window: crate::check_window::CheckWindow::default(),
            pending_action: None,
            stop_prompt: None,
            outside_prompt: None,
            pending_removal: None,
            removal_asked: false,
            pending_set_removal: None,
            after_stop: None,
            build_prompt: None,
            build_done: None,
            room_prompt: None,
            dvd_features_prompt: None,
            many_buttons: None,
            shorter_file: None,
            still_prompt: None,
            build_failure: None,
            build_reason: None,
            build_fit: None,
            project_failure: None,
            film_marker_dialog: None,
            film_export: None,
            allow_close: false,
            prefs: crate::prefs::PrefsWindow::default(),
            audio_hardware: None,
            reset_warnings: None,
            timeline_prefs: crate::workspace::load_timeline_prefs(),
            preview_prefs: crate::workspace::load_preview_prefs(),
            library: crate::library_panel::LibraryState {
                set: crate::library_panel::LibrarySet::left_with(&user_library),
                ..Default::default()
            },
            user_library,
            clip_selection: None,
            clip_picks: None,
            chapter_picks: None,
            next_text: serde_json::Map::new(),
            library_set_dialog: None,
            library_import: None,
            bluray_subtitles: None,
            library_previews: std::collections::HashMap::new(),
            chapter_interval: None,
            monitor_frame: None,
            monitor_loader: disccraft_engine::FrameLoader::new(),
            monitor_wanted: None,
            monitor_note: None,
            kept_show: None,
            photocraft_icon: None,
            playback: None,
            monitor_heard: None,
            monitor_ready_took: 0.0,
            monitor_looked: None,
            monitor_look_gap: 0.0,
            monitor_look_gap_at: None,
            play_on: None,
            playhead_put: None,
            slide_to_show: None,
            playback_speed: 1.0,
            clip_cache: crate::playback::ClipCache::default(),
            bd_mismatch_cache: std::collections::HashMap::new(),
            preview_playback: None,
            preview_before: None,
            preview_looks: crate::project_preview::PreviewLooks::default(),
            preview_joining: false,
            sound_returns: (None, None),
            project_preview: None,
            preview_paused: false,
            preview_order: None,
            preview_resume: None,
            preview_slides: std::collections::HashMap::new(),
            monitor_zoom: crate::monitor::MonitorZoom::Fit,
            menu_zoom: crate::monitor::MonitorZoom::Fit,
            tool: crate::menu_text::Tool::Selection,
            held_tool: None,
            selected_texts: Vec::new(),
            text_drag: None,
            selected_graphics: Vec::new(),
            graphic_drag: None,
            selected_part: None,
            selected_psd_layers: Vec::new(),
            layer_drag: None,
            choice_drag: None,
            nudge_run: None,
            #[cfg(test)]
            nudges: crate::menu_choice::Nudges::default(),
            part_drag: None,
            rotate_drag: None,
            active_panel: None,
            collapsed_layers: std::collections::HashSet::new(),
            toggled_pages: std::collections::HashSet::new(),
            psd_groups_open: std::collections::HashMap::new(),
            route_drag: None,
            user_ops_dialog: None,
            playlist_name_dialog: None,
            folder_name_dialog: None,
            transcode_settings_dialog: None,
            quality_presets: crate::workspace::load_quality_presets(),
            quality_presets_dialog: None,
            timeline_color_set_dialog: None,
            image_script_import: None,
            image_script_colors: disccraft_project::ImageCueColors::START,
            interpret_footage_dialog: None,
            bluray_dialog: None,
            video_output: crate::video_out::VideoOutput::from_setting(
                crate::workspace::load_video_output().0,
            ),
            video_output_in_background: crate::workspace::load_video_output().1,
            playback_quality: crate::workspace::load_playback_quality(),
            video_out_frame: None,
            styles: crate::styles_panel::StylesState {
                user: crate::styles_panel::UserStyles::load(),
                ..Default::default()
            },
            metadata_cache: std::collections::HashMap::new(),
            metadata_search: String::new(),
            metadata_draft: None,
            link_dialog: None,
            shadow_dialog: None,
            preview_motion: None,
            preview_render: None,
            effects_dialog: None,
            color_set_dialog: None,
            new_color_set: None,
            menu_thumbnails: std::collections::HashMap::new(),
            first_frames: std::collections::HashMap::new(),
            timed_frames: std::collections::HashMap::new(),
            shown_subtitles: std::collections::HashMap::new(),
            heard_audio: std::collections::HashMap::new(),
            chosen_tracks: std::collections::HashMap::new(),
            playhead_in_gap: None,
            no_chapter_at_playhead: None,
            viewer_chapter: None,
            dts_tracks: std::cell::RefCell::default(),
            subtitle_edit: None,
            font_families: None,
            external_edits: Vec::new(),
            psd_writes: Vec::new(),
            background: Vec::new(),
            external_check: 0.0,
            link_clipboard: None,
            table_sorts: std::collections::HashMap::new(),
            project_filter: crate::project_panel::ProjectFilter::default(),
            flow_thumbnails: true,
            collapsed_folders: Vec::new(),
            renaming_folder: None,
            new_item_folder: None,
            project_picks: Vec::new(),
            project_anchor: None,
            combined: None,
            whip_combined: None,
            flow_hidden_buttons: Vec::new(),
            flow_zoom: 1.0,
            flow_frames: std::collections::BTreeMap::new(),
            flow_node_frames: std::collections::BTreeMap::new(),
            flow_making: None,
            flow_in_sight: std::collections::BTreeSet::new(),
            flow_seen: std::collections::BTreeSet::new(),
            flow_focus: std::collections::BTreeMap::new(),
            flow_anchor: None,
            flow_clicked: None,
            correct_pixel_aspect: true,
            column_widths: crate::workspace::load_settings().column_widths,
            column_widths_dirty: false,
            hidden_project_columns: crate::project_panel::ProjectColumn::ALL
                .iter()
                .enumerate()
                .filter(|(_, column)| !column.shown_by_default())
                .map(|(index, _)| index)
                .collect(),
            subtitle_cache: BTreeMap::new(),
            drawn_subtitles: std::collections::HashMap::new(),
            picture_subtitles: crate::picture_subtitles::PictureSubtitles::default(),
            subtitle_export: None,
            native_menu: None,
            menu_texture: None,
            popup_pages: crate::popup_prepare::PopupPages::default(),
            selected_buttons: Vec::new(),
            pending_text: None,
            typed_field_shown: false,
            button_clipboard: crate::button_edit::Clip::default(),
            layer_clipboard: None,
            choice_clipboard: None,
            asian_text_options: None,
            character_change: None,
            character_format: None,
            menu_texture_reading: false,
            pasted_text: None,
            align_to_safe_area: false,
            distribute_to_safe_area: false,
            marquee: None,
            button_label: String::new(),
            button_label_menu: None,
            button_label_button: None,
            bg_color: [0.0, 0.0, 0.0],
            color_menu: None,
            rename_key: None,
            rename_value: String::new(),
            slide_asset: None,
            slide_focus: None,
            slide_picks: Vec::new(),
            slide_attributes: None,
            playlist_item_pick: None,
            canvas_drag: None,
            drag_rects: Vec::new(),
            show_safe_areas: false,
            show_monitor_safe_areas: false,
            show_routing: false,
            show_guides: false,
            snap_to_guides: true,
            lock_guides: false,
            guide_dialog: None,
            guide_drag: None,
            show_chapter_names: false,
            track_dialog: None,
            subtitle_import_look: crate::track_dialog::ImportLook::default(),
            about_open: false,
            system_report_open: false,
            control: None,
            // Not while the manual's screenshots are taken: their pictures must not depend on GitHub.
            #[cfg(not(target_arch = "wasm32"))]
            instance: None,
            updates: crate::updates::Updates::new(
                crate::workspace::load_check_updates_at_start()
                    && std::env::var_os("DISCCRAFT_CAPTURE").is_none(),
            ),
            // Not asked while the manual's screenshots are taken: their pictures must not depend on an earlier run.
            recovery: crate::recovery::Recovery::new(
                crate::recovery::interval(crate::workspace::load_autosave_minutes()),
                std::env::var_os("DISCCRAFT_CAPTURE").is_none(),
            ),
            logged_status: String::new(),
            chapter_focus: None,
            cue_focus: None,
            cue_clipboard: None,
            gaps_told: None,
            chapter_key: None,
            chapter_name_value: String::new(),
            chapter_in_value: String::new(),
            chapter_poster_value: String::new(),
            highlight_preview: None,
            preview: PreviewState::default(),
            build_output: OutputKind::Folder,
            build_path: String::new(),
            filled_location: None,
            build_job: BuildJob::default(),
            transcode_job: BuildJob::default(),
            last_build: None,
            doc_capture: crate::doc_capture::from_env(),
            last_output_kind: None,
            simulate: None,
            disc_check: None,
            usage: None,
            problems: Vec::new(),
            media_pending: false,
            files_being_read: false,
            opening: None,
            checked_while_read: false,
            media_waiting: std::collections::BTreeSet::new(),
            status_before_media: String::new(),
            refresh_error: None,
            usage_dirty: true,
            transcode: BTreeMap::new(),
            transcode_queue: Vec::new(),
            transcode_queue_checked: None,
            transcode_fits: BTreeMap::new(),
            taken_out: 0,
            made_again: std::collections::BTreeSet::new(),
            transcoded_other: std::collections::BTreeSet::new(),
            dvd_reasons: BTreeMap::new(),
            sound_reasons: BTreeMap::new(),
            transcode_for: None,
            transcode_dirty: true,
            disc: crate::disc_writer::DiscWriter::default(),
            build_source: crate::build_source::BuildSource::default(),
            progress_watch: crate::build_progress::ProgressWatch::default(),
            disc_label: None,
            check_dirty: true,
            usage_asked: false,
            check_asked: false,
            forget_fit_due: false,
            kept_targets: std::cell::RefCell::default(),
            refresh_job: None,
            // Unit tests drive the window pass by pass and look at what it shows: they wait (M6.671).
            wait_refresh: cfg!(test),
            refresh_hold: None,
            render_lines: crate::render_lines::RenderLines::default(),
            // The same for the documents a pass draws and the commands read (M6.694).
            wait_reads: cfg!(test),
            pending_reads: Vec::new(),
            put_off: std::collections::VecDeque::new(),
            after_put_off: None,
            put_off_held: None,
            put_off_left: None,
            cue_moves: Vec::new(),
        }
    }

    /// Opens a project file.
    pub fn open_path(&mut self, path: &Path) -> Result<(), String> {
        let session = Session::open(path)?;
        // M6.1403: the Build panel's place of the project before, and the one kept for this one.
        self.remember_build_place();
        // M6.1427: and the media files it kept open, that this one does not use, closed.
        self.session.close_media_for(&session.project);
        self.session = session;
        self.reset_state();
        self.restore_build_place();
        self.preload_viewers();
        self.welcome = Welcome::default();
        // M6.885: the files that are gone are told, and what brings them back.
        let mut missing = self
            .session
            .project
            .assets
            .values()
            .filter(|asset| asset.offline);
        self.status = match missing.next() {
            None => tlf!("Opened: {path}", path = path.display()),
            Some(first) => tlf!(
                "Opened: {path}. Files not found: {count} ({name} first). Choose Replace Asset… for one, and the others that moved with it are found too.",
                path = path.display(),
                count = 1 + missing.count(),
                name = first.name
            ),
        };
        self.remember(path);
        Ok(())
    }

    /// Before each frame, from eframe's `raw_input_hook` (M9.54): the UI runtime's input for the frame, in the
    /// interface's language and appearance.
    pub fn framework_input(&mut self, ctx: &egui::Context) {
        // M9.81: the theme the suite's selection and Preferences agree on, its colours set before the frame draws.
        if self.themes.sync()
            && let Err(error) = crate::workspace::save_theme_choice(self.themes.choice())
        {
            crate::help::log(&format!("the theme could not be saved: {error}"));
        }
        self.themes.apply(ctx);
        let fired = crate::framework::before_input(ctx, self.language);
        self.fired_menu.extend(fired);
    }

    /// M6.1445: the keyboard goes back where it was when a modal dialog closes, as in Windows and the Craft apps (craft-ui
    /// gives it back to a control of its own that opened the dialog): to the row, the canvas or the field that had it
    /// when the dialog opened, a shortcut opening it from there (Ctrl+F6 into the timeline, then Ctrl+K). It went
    /// nowhere, and the next arrow or Delete went to no panel until a click. Only while nothing else took the keyboard,
    /// and only to what is still drawn. Read at the start of the pass, before this pass's dialogs are drawn: the pass a
    /// dialog opens in has already moved the keyboard into it.
    ///
    /// M6.1554: not to a Craft control of a panel (a combo box of Properties), whose keyboard is egui's focus on the
    /// window's arena, the dock's widget: craft-ui gives that back itself when its dialog had the keyboard, and when the
    /// dialog never had it (the Build Progress dialog), craft-ui has let the control go by the time it closes. The arena
    /// given egui's focus then has the keyboard on a stop of its own, the splitter between the Tools panel and the
    /// panels, with craft-ui's ring round it (seen in the gaps between the panels). The keyboard goes nowhere then, as
    /// it did before M6.1445.
    fn give_focus_back(&mut self, ctx: &egui::Context) {
        let focused = ctx.memory(|memory| memory.focused());
        if craft_ui::runtime::overlay::any_open(ctx, craft_ui::runtime::overlay::OpenFilter::Modal)
        {
            if self.dialog_opener.is_none() {
                self.dialog_opener = Some(self.focus_before_dialog);
            }
            return;
        }
        if let Some(Some(opener)) = self.dialog_opener.take()
            && focused.is_none()
            && ctx.read_response(opener).is_some()
        {
            ctx.memory_mut(|memory| memory.request_focus(opener));
        }
        self.focus_before_dialog = ctx.memory(|memory| memory.focused()).filter(|focused| {
            craft_ui::runtime::focus::focused_rec(ctx).is_none_or(|rec| rec.stop.id == *focused)
        });
    }

    /// Draws the whole UI.
    pub fn ui(&mut self, ui: &mut Ui) {
        frame_rate_log();
        // M6.694: the pass does not wait for a layered document (a PSD) to be read: a large one takes PhotoCraft's
        // reader seconds on a busy machine (photocraft#19880). What is not read yet is read on a thread of its own,
        // and the window looks again until it is (the commands the pass runs read what they need, `run_command_for`).
        let _no_wait = disccraft_photo::NoWait::begin(!self.wait_reads);
        // M6.1367: nor for what is worked out of a video on a thread of its own: whether H.264 goes on a Blu-ray as it is
        // (all of a long recording's pictures read: seconds to a minute). Until it is known the pass, and the commands it runs
        // (a chapter or a cut put on the file's GOPs), take it as going on as it is, as the file's headers say; the
        // estimate, the check and the transcode status wait for it off this thread (M6.671), and what the user asks to be
        // checked now waits for it here without holding the window (`after_looking`).
        let _no_wait_media = disccraft_build::NoWait::begin(!self.wait_reads);
        let _again = crate::document_reads::AgainWhileReading(ui.ctx().clone());
        self.poll_reads();
        self.poll_put_off(ui.ctx());
        // Strings are looked up per thread; set the language before anything is drawn. The words the project makes up
        // (default names, a menu's PSD and PhotoCraft layers) follow it too (M6.433), whatever project is open.
        crate::i18n::set_current(self.language);
        crate::view_memory::follow(self.session.document());
        self.session
            .set_words(disccraft_project::Words::from_code(self.language.code()));
        // M9.66: the font stack orders its faces for the interface language.
        crate::fonts::follow_language(ui.ctx(), self.language);
        // M9.54: the keys stay DiscCraft's while no field has the focus, and an Escape no framework component took
        // reaches its dialogs, drags and fields as before.
        crate::framework::host_window(ui);
        crate::framework::give_back_escape(ui.ctx());
        self.give_focus_back(ui.ctx());
        crate::accessible::note_focus_start(ui.ctx());
        // M6.1186: Ctrl+Space on a row with the keyboard is its list's, not a press of the row.
        crate::list_keys::begin_pass(ui.ctx());
        // M9.64: the file dialogs' answers go on to what they were asked for.
        self.pump_dialogs(ui.ctx());
        // M9.72: a project a later launch handed over opens here, the window in front.
        #[cfg(not(target_arch = "wasm32"))]
        self.answer_later_launches(ui.ctx());
        // M9.74: the control channel's requests run on this pass, against the project the window shows.
        self.serve_control(ui);
        // M6.593: text typed for something no longer selected is committed to it.
        self.commit_hidden_typing();
        // M15.1: the user manual's screenshot script, when one runs.
        self.play_capture(ui);

        // M6.697: what the window does on this pass for what the user did (a click, a key, a drop, a drag let go) is
        // one Edit ▸ Undo, however many commands it runs (a menu imported with the Title button and First Play set to
        // it). The control channel's requests and the screenshot script above stay a step each.
        self.session.begin_undo_group();
        if let Some(result) = self.build_job.poll() {
            self.handle_build_result(result);
        }
        self.poll_writing(ui.ctx());
        // M6.505: while the Build Progress dialog is up, no key reaches the window under it.
        self.hold_keys(ui.ctx());

        if self.build_job.is_running() {
            ui.ctx().request_repaint();
        }
        self.poll_transcode_now(ui.ctx());
        // M6.688: a close, open or new project that waited for the job it stopped.
        self.resume_after_stop(ui.ctx());
        // M6.1413: and one (or a build) that waited for the edits put off.
        self.resume_after_put_off(ui.ctx());
        self.poll_bluray_subtitles(ui.ctx());
        self.poll_disc_check(ui.ctx());
        // M6.621: every pass, as the other jobs (it was only while the Library's tab was drawn: with another tab of its
        // dock in front, the files copied were not taken in until the tab came back).
        self.poll_library_import(ui.ctx());

        self.validate_selection();
        self.follow_asset_files();
        self.watch_files(ui.ctx());

        self.follow_location();
        let target = self.transcode_place();
        let transcode_due = self.transcode_dirty || self.transcode_for.as_ref() != Some(&target);
        if (self.usage_dirty || self.check_dirty || transcode_due || self.media_pending)
            && !self.wait_for_media(ui.ctx())
        {
            // M6.671: on a snapshot of the project, off this thread.
            self.start_refresh(ui.ctx(), transcode_due);
        }
        self.finish_refresh(false);
        self.poll_render_lines(ui.ctx());

        // The window's ground under the menu bar, in the look on screen (M6.480).
        ui.painter()
            .rect_filled(ui.max_rect(), 0.0, crate::theme::APP_BG);
        self.menu_bar(ui);
        self.tool_keys(ui.ctx());
        self.start_preloading_waveforms(ui.ctx());
        self.poll_playback(ui.ctx());
        self.poll_preview_playback(ui.ctx());
        // The timeline's pictures wait while something plays (they made the monitor stutter).
        let playing =
            self.is_playing() || self.preview_playback.is_some() || self.project_preview.is_some();
        self.clip_thumbs.set_paused(playing);
        self.poll_psd_writes(ui.ctx());
        self.poll_background(ui.ctx());
        self.poll_picture_subtitles(ui.ctx());
        self.poll_external_edits(ui.ctx());
        self.draw_groups(ui);
        // Files dropped on the window while a build runs are not imported (the window waits for the build).
        if !self.job_running() {
            self.accept_dropped_files(ui.ctx());
        }
        // パネルが矢印キーを使わなかったときだけ（メニュービューアのボタンを動かすのが先）。
        self.step_frames_by_keys(ui.ctx());
        self.check_window(ui);
        self.prefs_window(ui);
        self.chapter_interval_dialog(ui);
        self.disc_label_window(ui);
        self.new_workspace_dialog(ui);
        self.project_preview_window(ui.ctx());
        self.track_dialog_window(ui);
        self.guide_dialog_window(ui);
        self.user_ops_window(ui);
        self.playlist_name_window(ui);
        self.folder_name_window(ui);
        self.transcode_settings_window(ui);
        self.quality_presets_window(ui);
        self.library_set_window(ui);
        self.timeline_color_set_window(ui);
        self.image_script_window(ui);
        self.video_output_window(ui.ctx());
        // The next frame's picture is whatever the Monitor shows then.
        self.video_out_frame = None;
        self.interpret_footage_window(ui);
        self.bluray_import_window(ui);
        self.link_window(ui);
        self.shadow_window(ui);
        self.effects_window(ui);
        self.color_set_window(ui);
        self.new_color_set_window(ui);
        self.about_window(ui);
        self.system_report_window(ui);
        self.updates_ui(ui);
        self.recovery_ui(ui);
        self.show_welcome(ui);
        self.show_confirm(ui);
        self.show_outside_prompt(ui);
        self.show_stop_prompt(ui);
        self.show_put_off_wait(ui);
        self.show_removal_prompt(ui);
        self.show_set_removal_prompt(ui);
        self.show_build_prompt(ui);
        self.show_dvd_features_prompt(ui);
        self.show_many_buttons(ui);
        self.show_shorter_file(ui);
        self.show_still_prompt(ui);
        self.show_room_prompt(ui);
        self.show_build_failure(ui);
        self.show_gaps_told(ui);
        self.show_project_failure(ui);
        self.show_writer_prompt(ui);
        self.show_build_progress(ui);
        self.show_build_done(ui);
        self.show_film_marker_dialog(ui);
        self.poll_film_export(ui.ctx());
        // M9.55: the panels in their own OS windows take no input while a modal dialog is open here (egui's or, M9.90,
        // a Craft dialog).
        self.modal_open = ui.ctx().memory(|memory| memory.top_modal_layer().is_some())
            || craft_ui::runtime::overlay::any_open(
                ui.ctx(),
                craft_ui::runtime::overlay::OpenFilter::Modal,
            );
        // M6.1186: the mark of the keyboard on a row, tile or canvas drawn by hand, over what was drawn there.
        crate::accessible::mark_focus(ui.ctx());
        // M6.518: the pick whip's tether goes over every panel and window, so it is drawn last.
        let _ = crate::pickwhip::draw_tether(ui.ctx());
        // M6.1270: a combined sheet's pick whip that was let go of anywhere links nothing more.
        if !crate::pickwhip::any_dragged(ui.ctx()) {
            self.whip_combined = None;
        }
        // M9.82: the control channel's input this pass carried has run; its replies, and the screenshots', go out.
        self.finish_control(ui.ctx());
        self.session.end_undo_group();
        // M6.1412: a title's format whose file this pass began to read is found again once the files are read.
        crate::title_formats::titles_changed();
        if crate::title_formats::began_reading() {
            self.media_pending = true;
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(250));
        }
        // What the status bar said, for the session log (Help ▸ Reveal Log Files…).
        if self.status != self.logged_status {
            crate::help::log(&format!("status: {}", self.status));
            self.logged_status.clone_from(&self.status);
        }
    }

    /// ようこそ画面と新規プロジェクトダイアログを描き、選ばれたことを実行する。
    fn show_welcome(&mut self, ui: &mut Ui) {
        // M6.1768: the question about unsaved work an earlier run left comes first. The start screen was over it, and
        // nothing told of the work until a project was made or opened there, or it was closed.
        if self.recovery.asks() {
            return;
        }
        let Some(choice) = self.welcome.show(ui, &self.recent) else {
            return;
        };

        use crate::confirm::PendingAction;
        match choice {
            WelcomeChoice::NewProject(form) => {
                self.confirm_or_run(ui.ctx(), PendingAction::NewProject(form));
            }
            WelcomeChoice::ProjectSettings(form) => self.apply_project_settings(&form),
            WelcomeChoice::Open => self.confirm_or_run(ui.ctx(), PendingAction::OpenProject),
            WelcomeChoice::OpenRecent(path) => {
                self.confirm_or_run(ui.ctx(), PendingAction::OpenRecent(path));
            }
            WelcomeChoice::Exit => self.confirm_or_run(ui.ctx(), PendingAction::Exit),
            WelcomeChoice::Forget(path) => match crate::workspace::forget_recent(&path) {
                Ok(recent) => self.recent = recent,
                Err(_) => self.recent.retain(|existing| existing != &path),
            },
        }
    }

    /// 新規プロジェクトダイアログの結果でプロジェクトを作り直す。
    pub(crate) fn apply_new_project(&mut self, form: &crate::new_project::NewProjectForm) {
        self.new_project();
        self.set_disc_kind(form.kind);
        self.set_disc_standard(form.standard);
        // A Blu-ray starts in the format picked in the dialog (HD unless SD was chosen, M6.357), its codec as Encore's
        // New Project dialog's: the default 1080i in H.264 (M10.43 PAL's 25, M6.1247 NTSC's 29.97). `disc.setKind`
        // gave it that already (M6.1247); another format picked has the automatic codec.
        if form.kind == DiscKind::BluRay {
            self.follow_blu_ray_form(form, true);
        }
        if form.wide {
            let _ = self.run_command("disc.setAspect", json!({ "aspect": "16:9" }));
        }
        self.set_capacity(form.capacity);
        if let Some(path) = form.project_path() {
            self.save_to(&path);
        }
    }

    /// プロジェクト設定ダイアログの結果を反映する（変わったものだけコマンドを送る）。
    fn apply_project_settings(&mut self, form: &crate::new_project::NewProjectForm) {
        let settings = self.session.project.settings.clone();
        if form.kind == DiscKind::BluRay && settings.kind != DiscKind::BluRay {
            // M6.1644: in the dialog's format, so that the menus move once (an SD Blu-ray's 4:3 menus came back 16:9
            // from Encore's HD format).
            let video = form.bd_video.id();
            let _ = self.run_command("disc.setKind", json!({ "kind": "bluRay", "video": video }));
        } else if form.kind != settings.kind {
            self.set_disc_kind(form.kind);
        }
        // M6.1247: a DVD made a Blu-ray has Encore's format from `disc.setKind`; the one the dialog shows goes on
        // over it, and an untouched DVD's codec is a new project's.
        if form.kind == DiscKind::BluRay {
            self.follow_blu_ray_form(form, form.bd_codec.is_none());
        }
        if form.wide != settings.widescreen {
            let aspect = if form.wide { "16:9" } else { "4:3" };
            let _ = self.run_command("disc.setAspect", json!({ "aspect": aspect }));
        }
        if form.capacity != self.session.project.settings.capacity {
            self.set_capacity(form.capacity);
        }
    }

    /// M6.1247: the project's Blu-ray format (and with `codec`, its codec) made the dialog's, with the commands that
    /// change them, after `disc.setKind` may have given a DVD Encore's.
    fn follow_blu_ray_form(&mut self, form: &crate::new_project::NewProjectForm, codec: bool) {
        if form.bd_video != self.session.project.settings.bd_video {
            let _ = self.run_command(
                "disc.setBlurayVideo",
                json!({ "video": form.bd_video.id() }),
            );
        }
        let wanted = form.bd_codec();
        if codec && wanted != self.session.project.settings.bd_codec {
            let _ = self.run_command("disc.setBlurayCodec", json!({ "codec": wanted.id() }));
        }
    }

    /// プロジェクト設定ダイアログを開く。
    pub(crate) fn open_project_settings(&mut self) {
        let form = crate::new_project::NewProjectForm::for_project(
            self.session.path.as_deref(),
            &self.session.project.settings,
        );
        self.welcome.start_project_settings(form);
    }

    /// プロジェクトを閉じて、ようこそ画面に戻る（Encore と同じ）。
    pub(crate) fn close_project(&mut self) {
        self.new_project();
        self.welcome = Welcome::opened();
    }

    /// 最近使ったプロジェクトに足す（保存できなくても編集は止めない）。
    pub(crate) fn remember(&mut self, path: &Path) {
        match crate::workspace::remember_recent(path) {
            Ok(recent) => self.recent = recent,
            Err(_) => {
                crate::welcome::add_recent(&mut self.recent, path, crate::workspace::RECENT_LIMIT)
            }
        }
    }

    /// 表示言語を切り替えて設定に保存する（次のフレームから新しい言語で描く）。
    pub(crate) fn set_language(&mut self, language: Language) {
        self.language = language;
        crate::i18n::set_current(language);
        self.status = tlf!("Language: {name}", name = language.name());

        if let Err(error) = crate::workspace::save_language(language) {
            self.status = tlf!(
                "Language: {name} (could not save: {error})",
                name = language.name(),
                error
            );
        }
    }

    /// ワークスペースを切り替える。今のワークスペースの並びを覚えてから、切り替え先の覚えている並び（なければ
    /// その初期の並び）にし、設定に保存する。
    pub(crate) fn set_workspace(&mut self, id: WorkspaceId) {
        let mut result =
            crate::workspace::save_workspace(&self.workspace, &self.dock, &self.user_workspaces);
        let settings = crate::workspace::load_settings();
        self.dock.replace(
            crate::workspace::saved_dock(&settings, &id)
                .unwrap_or_else(|| crate::workspace::default_dock(&settings, &id)),
        );
        self.workspace = id;
        if result.is_ok() {
            result = crate::workspace::save_workspace(
                &self.workspace,
                &self.dock,
                &self.user_workspaces,
            );
        }
        self.dock_dirty = false;
        self.workspace_status(result);
    }

    /// ワークスペースをリセットする: 名前を付けたものは保存したときの並び、組み込みのものはその初期の並びへ。
    pub(crate) fn reset_workspace(&mut self) {
        let default = crate::workspace::reset_layout(&self.workspace);
        self.dock.reset(&default);
        let result =
            crate::workspace::save_workspace(&self.workspace, &self.dock, &self.user_workspaces);
        self.dock_dirty = false;
        self.workspace_status(result);
    }

    /// 今の並びに名前を付けて保存し、そのワークスペースに切り替える。同じ名前があれば置き換える。
    pub(crate) fn save_new_workspace(&mut self, name: &str) {
        let name: String = name
            .trim()
            .chars()
            .take(crate::workspace::WORKSPACE_NAME_LIMIT)
            .collect();
        if name.is_empty() {
            return;
        }
        if !self.user_workspaces.contains(&name) {
            if self.user_workspaces.len() >= crate::workspace::USER_WORKSPACE_LIMIT {
                self.status = tl!("Too many workspaces; delete one first.").to_owned();
                return;
            }
            self.user_workspaces.push(name.clone());
        }
        // 離れるワークスペースの並びも覚えておく。
        let mut result =
            crate::workspace::save_workspace(&self.workspace, &self.dock, &self.user_workspaces);
        let mut dock = self.dock.clone();
        dock.saved = Some(dock.layout().clone());
        self.dock = dock;
        self.workspace = WorkspaceId::User(name);
        if result.is_ok() {
            result = crate::workspace::save_workspace(
                &self.workspace,
                &self.dock,
                &self.user_workspaces,
            );
        }
        self.dock_dirty = false;
        self.workspace_status(result);
    }

    /// 名前を付けたワークスペースを消す。使っていたら初期設定のワークスペースに戻る。
    pub(crate) fn delete_workspace(&mut self, name: &str) {
        self.user_workspaces.retain(|other| other != name);
        if self.workspace == WorkspaceId::User(name.to_owned()) {
            self.workspace = WorkspaceId::default();
            let settings = crate::workspace::load_settings();
            self.dock.replace(
                crate::workspace::saved_dock(&settings, &self.workspace)
                    .unwrap_or_else(|| crate::workspace::default_dock(&settings, &self.workspace)),
            );
        }
        let result =
            crate::workspace::save_workspace(&self.workspace, &self.dock, &self.user_workspaces);
        self.dock_dirty = false;
        self.workspace_status(result);
    }

    fn workspace_status(&mut self, result: Result<(), String>) {
        let name = self.workspace.label();
        self.status = match result {
            Ok(()) => tlf!("Workspace: {name}", name = name),
            Err(error) => tlf!(
                "Workspace: {name} (save failed: {error})",
                name = name,
                error = error
            ),
        };
    }

    /// 「新規ワークスペース…」ダイアログ（開いているときだけ描く）。
    fn new_workspace_dialog(&mut self, ui: &mut egui::Ui) {
        let Some(mut name) = self.new_workspace.take() else {
            return;
        };
        let named = !name.trim().is_empty();
        let mut submitted = false;
        let answer = crate::widgets::dialog("new_workspace", tl!("New Workspace"))
            .button_if(tl!("OK"), craft_ui::sections::DialogRole::Accept, named)
            .button(tl!("Cancel"), craft_ui::sections::DialogRole::Cancel)
            .show(ui, |ui| {
                ui.set_width(320.0);
                ui.horizontal(|ui| {
                    ui.label(tl!("Name:"));
                    submitted |= crate::widgets::Text::singleline(&mut name)
                        .label(tl!("Name:"))
                        .focus_when_none()
                        .show(ui)
                        .submitted();
                });
                if self.user_workspaces.contains(&name.trim().to_owned()) {
                    ui.small(tl!("A workspace with this name is replaced."));
                }
            });
        // Enter in the field is the OK, once there is a name.
        let done = answer
            .accepted()
            .or((submitted && !name.trim().is_empty()).then_some(true));
        match done {
            Some(true) => self.save_new_workspace(&name),
            Some(false) => {}
            None => self.new_workspace = Some(name),
        }
    }

    pub(crate) fn new_project(&mut self) {
        self.remember_build_place();
        let session = Session::new();
        // M6.1427: the media files the project kept open are closed.
        self.session.close_media_for(&session.project);
        self.session = session;
        self.reset_state();
        self.status = tl!("Created a new project").to_string();
    }

    pub(crate) fn open_project(&mut self) {
        ask(
            FileDialog::open().filter(tl!("DiscCraft project"), &["dcproj"]),
            Then::OpenProject,
        );
    }

    /// File ▸ Save / Save As…: a project with a file is saved there; Save As, or a project with no file yet, asks
    /// where first (the save then happens when the answer comes, [`Self::save_project_to`]).
    pub(crate) fn save_project(&mut self, save_as: bool) {
        self.save_project_then(save_as, None);
    }

    /// [`Self::save_project`], then `after` (a close or exit that waited for the save) once it is saved.
    pub(crate) fn save_project_then(
        &mut self,
        save_as: bool,
        after: Option<crate::confirm::PendingAction>,
    ) {
        // M6.1511: with what is typed in a field.
        self.commit_typing();
        if save_as || self.session.path.is_none() {
            ask(
                FileDialog::save().filter(tl!("DiscCraft project"), &["dcproj"]),
                Then::SaveProject { save_as, after },
            );
            return;
        }
        // (M6.1663: now, without the edits put off: `saved_without_put_off`.)
        self.save_project_now();
    }

    /// Saves the project to its file now (M6.1504: once asked, when another program saved it after it was opened here).
    fn save_project_now(&mut self) {
        let target = self.session.path.clone().unwrap_or_default();
        if self.asks_before_saving_over(&target, &mut None) {
            return;
        }
        let result = self.session.save(None);
        self.saved(&target, result);
    }

    /// Saves the project to `path` (the Save dialog's answer), then runs `after` when it was saved. M6.1504: over the
    /// project's own file, once asked when another program saved it after it was opened here (Save As to another file is
    /// asked by the system's Save dialog).
    ///
    /// M6.1663: now, also while edits are put off until their files are read ([`Self::put_off`]): the project as it is, without
    /// them (the status bar says so, [`Self::saved_without_put_off`]); they are made once their files are read, and the
    /// project has unsaved changes again then. The save waited in line behind them (M6.1413), and while a drive did not answer
    /// the project could not be saved, and its work was lost when DiscCraft was closed.
    pub(crate) fn save_project_to(
        &mut self,
        ctx: &Context,
        path: &Path,
        _save_as: bool,
        mut after: Option<crate::confirm::PendingAction>,
    ) {
        if self.asks_before_saving_over(path, &mut after) {
            return;
        }
        let result = self.save_taking_caches(path);
        self.saved(path, result);
        if !self.session.dirty
            && let Some(action) = after
        {
            self.run_pending(ctx, action);
        }
    }

    /// Reports the result of a save to `path` and remembers the file.
    fn saved(&mut self, path: &Path, result: Result<PathBuf, String>) {
        match result {
            Ok(saved) => {
                let said = tlf!("Saved: {path}", path = saved.display());
                self.status.clone_from(&said);
                self.remember(&saved);
                self.remember_build_place();
                self.tell_left_behind(&saved);
                if self.status == said {
                    self.saved_without_put_off(&saved);
                }
            }
            Err(error) => self.tell_not_saved(path, &error),
        }
    }

    /// 決まった場所に保存する（新規プロジェクトダイアログで場所を指定したとき）。
    fn save_to(&mut self, path: &Path) {
        if let Some(dir) = path.parent()
            && let Err(error) = std::fs::create_dir_all(dir)
        {
            self.tell_not_saved(path, &error.to_string());
            return;
        }
        let result = self.save_taking_caches(path);
        self.saved(path, result);
    }

    /// Saves the project to `path`; a project saved for the first time takes its transcodes along (M6.636): those its
    /// builds kept at the Location, and (M6.1356) those that builds over the control channel kept beside their output,
    /// each folder once.
    fn save_taking_caches(&mut self, path: &Path) -> Result<PathBuf, String> {
        let unsaved_cache = self.unsaved_cache();
        let engines = self.session.unsaved_cache().map(Path::to_path_buf);
        let result = self.session.save(Some(path));
        self.adopt_cache(unsaved_cache.clone());
        self.adopt_cache_of_engine(
            engines.filter(|engines| Some(engines) != unsaved_cache.as_ref()),
        );
        result
    }

    /// M6.636: the cache of a project not saved yet (beside the build's output), before its first save.
    pub(crate) fn unsaved_cache(&self) -> Option<PathBuf> {
        if self.session.path.is_some() {
            return None;
        }
        // M6.1175: where its transcodes are, also when they could not go along with the Location.
        if self.location_is_filled()
            && let Some(filled) = &self.filled_location
        {
            return filled.cache.clone();
        }
        self.cache_at_location()
    }

    /// The cache the next build or transcode of a project not saved yet uses.
    pub(crate) fn cache_at_location(&self) -> Option<PathBuf> {
        if self.session.path.is_some() {
            return None;
        }
        self.cache_options()
            .map(|options| disccraft_build::cache_dir(&options))
    }

    /// M6.636: once saved, the project takes the transcodes its builds kept beside the output (`unsaved`) into its
    /// own cache beside the project file.
    pub(crate) fn adopt_cache(&self, unsaved: Option<PathBuf>) {
        let (Some(old), Some(new)) = (unsaved, self.project_cache()) else {
            return;
        };
        let _ = disccraft_build::adopt_output_cache(&old, &new, self.location_is_filled());
    }

    /// M6.1356: once saved, the project takes the transcodes that builds over the control channel kept beside their
    /// output (`engines`, [`disccraft_engine::Session::unsaved_cache`]) too, as the engine's own save does; their
    /// folder stays.
    pub(crate) fn adopt_cache_of_engine(&self, engines: Option<PathBuf>) {
        let (Some(old), Some(new)) = (engines, self.project_cache()) else {
            return;
        };
        let _ = disccraft_build::adopt_output_cache(&old, &new, false);
    }

    pub(crate) fn undo(&mut self) {
        if find_command("edit.undo").is_some() {
            self.run_command("edit.undo", json!({}));
            return;
        }

        match self.session.undo() {
            Ok(()) => {
                self.subtitle_cache.clear();
                self.status = tl!("Undone").to_string();
                self.mark_dirty();
            }
            Err(error) => self.status = crate::undecoded::error_words(&error),
        }
    }

    pub(crate) fn redo(&mut self) {
        if find_command("edit.redo").is_some() {
            self.run_command("edit.redo", json!({}));
            return;
        }

        match self.session.redo() {
            Ok(()) => {
                self.subtitle_cache.clear();
                self.status = tl!("Redone").to_string();
                self.mark_dirty();
            }
            Err(error) => self.status = crate::undecoded::error_words(&error),
        }
    }

    /// 開いたプロジェクトのタイムラインを、選ばずにタイムラインビューアへ読み込んでおく（スライドショーも
    /// スライドショービューアへ）。ビューアに出たタイムラインは、その映像のフレームとモニターの映像を作り始め、
    /// 次のフレームでほかのタイムラインのオーディオの波形も裏で作り始める（切り替えたときにすぐ出る）。
    pub(crate) fn preload_viewers(&mut self) {
        let project = &self.session.project;
        self.last_timeline = preload_timeline(project);
        self.last_slideshow = project.slideshows.keys().next().copied();
        // ビューアに出ているので、開いた項目（M6.539）。
        let shown = [
            self.last_timeline.map(Selection::Timeline),
            self.last_slideshow.map(Selection::Slideshow),
        ];
        for selection in shown.into_iter().flatten() {
            self.note_opened(selection);
        }
        self.preload_waveforms = true;
    }

    /// プロジェクトのすべてのタイムラインのオーディオトラックの波形を、裏で作り始める（開いた直後に 1 回）。
    fn start_preloading_waveforms(&mut self, ctx: &Context) {
        if !std::mem::take(&mut self.preload_waveforms) {
            return;
        }
        let assets: Vec<(u64, PathBuf)> = self
            .session
            .project
            .timelines
            .values()
            .flat_map(|timeline| timeline.audio.iter().map(|track| track.asset))
            .filter_map(|asset| {
                self.session
                    .project
                    .assets
                    .get(&asset)
                    .map(|found| (asset.0, PathBuf::from(&found.path)))
            })
            .collect();
        for (asset, path) in assets {
            let _ = self.waveforms.get(asset, path, ctx);
        }
    }

    /// Another project is in the window: what was shown, read or begun for the one before goes. Most of it is kept by
    /// the numbers of its items, which another project's items have too.
    pub(crate) fn reset_state(&mut self) {
        crate::view_memory::follow(self.session.document());
        self.forget_begun();
        self.bluray_subtitles = None;
        self.selection = Selection::None;
        self.project_clipboard = Selection::None;
        self.cue_clipboard = None;
        // (Copied buttons say which project they are from, `button_edit::Clip`.)
        self.link_clipboard = None;
        self.layer_clipboard = None;
        self.choice_clipboard = None;
        self.last_menu = None;
        self.last_timeline = None;
        self.last_slideshow = None;
        self.last_chapter_playlist = None;
        self.opened.clear();
        self.chapter_playlist_pick = None;
        self.chapter_playlist_picks.clear();
        self.chapter_entry_pick = None;
        self.durations.clear();
        crate::title_formats::clear();
        self.thumbnails.clear();
        self.last_frames.clear();
        // (M6.1428: one still being made is of the project before.)
        self.last_frame_making = None;
        self.still_thumbs.clear();
        self.first_frames.clear();
        self.timed_frames.clear();
        self.menu_thumbnails.clear();
        self.bd_mismatch_cache.clear();
        self.waveforms.clear();
        self.clip_thumbs.clear();
        self.timeline_lengths.clear();
        self.monitor_frame = None;
        self.monitor_wanted = None;
        self.kept_show = None;
        // A frame it is still decoding is not taken for the new project's.
        self.monitor_loader = disccraft_engine::FrameLoader::new();
        self.asset_files.clear();
        // (M6.1667: told of the files opened again as before: those of the project before are not told again.)
        let told = self.file_watch.opened_again;
        self.file_watch = crate::file_watch::FileWatch::default();
        self.file_watch.opened_again = told;
        self.clip_cache.clear();
        // M6.1335: as Encore opens a project, no subtitle track is shown in the monitor nor chosen on its header (the
        // eye is not kept in the project file); a track added later is both.
        self.shown_subtitles.clear();
        self.chosen_tracks.clear();
        for (id, timeline) in &self.session.project.timelines {
            let count = timeline.subtitles.len();
            let _ = self.shown_subtitles.insert(*id, (count, None));
            let _ = self.chosen_tracks.insert((*id, true), (count, None));
        }
        self.heard_audio.clear();
        self.dts_tracks.borrow_mut().clear();
        self.stop_playback();
        self.preview_playback = None;
        self.preview_slides.clear();
        self.flow_frames.clear();
        self.flow_node_frames.clear();
        self.flow_making = None;
        self.flow_focus.clear();
        self.flow_anchor = None;
        self.flow_clicked = None;
        self.metadata_cache.clear();
        self.subtitle_cache.clear();
        self.drawn_subtitles.clear();
        self.picture_subtitles = crate::picture_subtitles::PictureSubtitles::default();
        self.subtitle_edit = None;
        self.selected_buttons.clear();
        self.button_label_menu = None;
        self.button_label_button = None;
        self.button_label.clear();
        self.color_menu = None;
        self.menu_texture = None;
        self.rename_key = None;
        self.rename_value.clear();
        self.chapter_focus = None;
        self.chapter_key = None;
        self.slide_asset = None;
        self.slide_focus = None;
        self.slide_picks.clear();
        self.playlist_item_pick = None;
        self.canvas_drag = None;
        self.drag_rects.clear();
        self.marquee = None;
        self.build_path.clear();
        self.filled_location = None;
        self.build_job = BuildJob::default();
        self.last_build = None;
        self.last_output_kind = None;
        self.simulate = None;
        self.disc_check = None;
        self.usage = None;
        self.problems.clear();
        self.usage_dirty = true;
        self.check_dirty = true;
        self.transcode.clear();
        self.made_again.clear();
        self.transcoded_other.clear();
        self.transcode_dirty = true;
        self.render_lines = crate::render_lines::RenderLines::default();
    }

    /// M6.969: what the project that was open had begun does not end in the one that takes its place: files open in
    /// other apps (a save in PhotoCraft went into the new project's menu of the same number), documents being read or
    /// written, dialogs about its items, and what was picked, typed or dragged.
    fn forget_begun(&mut self) {
        // M6.1061: its preview's window closes (it stayed, its remote answering from the new project).
        self.project_preview = None;
        self.build_done = None;
        self.preview = PreviewState::default();
        self.preview_motion = None;
        self.preview_before = None;
        self.preview_order = None;
        self.preview_resume = None;
        self.preview_paused = false;
        self.popup_pages = crate::popup_prepare::PopupPages::default();
        self.build_failure = None;
        self.room_prompt = None;
        self.dvd_features_prompt = None;
        self.many_buttons = None;
        self.shorter_file = None;
        self.still_prompt = None;
        self.media_waiting.clear();
        self.status_before_media.clear();
        self.refresh_error = None;
        self.external_edits.clear();
        self.pending_reads.clear();
        self.put_off.clear();
        self.put_off_left = None;
        self.after_put_off = None;
        self.project_kept = None;
        self.opened_unchosen = None;
        self.background.clear();
        // Save Menu as File… still says where the file is.
        self.psd_writes
            .retain(crate::photocraft::PsdWrite::is_saving);
        self.film_export = None;
        self.film_marker_dialog = None;
        self.chapter_interval = None;
        self.subtitle_export = None;
        self.user_ops_dialog = None;
        self.playlist_name_dialog = None;
        self.folder_name_dialog = None;
        self.transcode_settings_dialog = None;
        self.timeline_color_set_dialog = None;
        self.image_script_import = None;
        self.interpret_footage_dialog = None;
        self.bluray_dialog = None;
        self.link_dialog = None;
        self.shadow_dialog = None;
        self.effects_dialog = None;
        self.color_set_dialog = None;
        self.new_color_set = None;
        self.guide_dialog = None;
        self.track_dialog = None;
        self.disc_label = None;
        self.clip_selection = None;
        self.clip_picks = None;
        self.chapter_picks = None;
        self.selected_texts.clear();
        self.selected_graphics.clear();
        self.selected_part = None;
        self.selected_psd_layers.clear();
        self.pending_text = None;
        self.metadata_draft = None;
        self.cue_focus = None;
        self.text_drag = None;
        self.graphic_drag = None;
        self.part_drag = None;
        self.layer_drag = None;
        self.choice_drag = None;
        self.nudge_run = None;
        self.rotate_drag = None;
        self.route_drag = None;
        self.guide_drag = None;
        self.collapsed_layers.clear();
        self.toggled_pages.clear();
        self.collapsed_folders.clear();
        self.renaming_folder = None;
        self.new_item_folder = None;
        self.project_picks.clear();
        self.project_anchor = None;
        self.flow_hidden_buttons.clear();
    }

    /// M6.969: forgets what was read of an asset whose file is another one now: Edit ▸ Undo of Replace Asset… put the
    /// file back but the length and the pictures stayed the other's, and an asset imported after an undone import has
    /// the number of the one undone.
    fn follow_asset_files(&mut self) {
        let now = (self.session.document(), self.session.revision);
        if self.asset_files_at == Some(now) {
            return;
        }
        self.asset_files_at = Some(now);
        let assets = &self.session.project.assets;
        let changed: Vec<u64> = self
            .asset_files
            .iter()
            .filter(|(id, look)| {
                assets
                    .get(&AssetId(**id))
                    .is_none_or(|asset| AssetLook::of(asset) != **look)
            })
            .map(|(id, _)| *id)
            .collect();
        self.asset_files = assets
            .iter()
            .map(|(id, asset)| (id.0, AssetLook::of(asset)))
            .collect();
        for id in changed {
            self.forget_pictures(Some(AssetId(id)));
        }
    }

    pub(crate) fn mark_dirty(&mut self) {
        self.usage_dirty = true;
        self.check_dirty = true;
        self.transcode_dirty = true;
        crate::title_formats::titles_changed();
    }

    pub(crate) fn validate_selection(&mut self) {
        // M6.1269: of the rows chosen together, those still there.
        let project = &self.session.project;
        self.project_picks
            .retain(|pick| selection_there(project, *pick));
        // M6.1413: a row kept chosen in the Project panel, while it is there.
        if let Some(kept) = self.project_kept
            && kept != Selection::None
            && !selection_there(project, kept)
        {
            self.project_kept = None;
        }
        match self.selection {
            Selection::Asset(id) => {
                if !self.session.project.assets.contains_key(&id) {
                    self.selection = Selection::None;
                }
            }
            Selection::Timeline(id) => {
                if self.session.project.timeline(id).is_none() {
                    self.selection = Selection::None;
                }
            }
            Selection::Menu(id) => match self.session.project.menu(id) {
                Some(menu) => {
                    // 取り消しなどでボタンが減ったら、なくなった番号を選択から外す。
                    let count = menu.buttons.len();
                    self.selected_buttons.retain(|index| *index < count);
                    // M6.1707: and the layers of its PSD that are locked now.
                    self.let_go_of_locked_psd_layers(id);
                }
                None => {
                    self.selection = Selection::None;
                    self.menu_texture = None;
                }
            },
            Selection::Slideshow(id) => {
                if !self.session.project.slideshows.contains_key(&id) {
                    self.selection = Selection::None;
                }
            }
            Selection::Playlist(id) => {
                if !self.session.project.playlists.contains_key(&id) {
                    self.selection = Selection::None;
                }
            }
            Selection::ChapterPlaylist(id) => {
                if !self.session.project.chapter_playlists.contains_key(&id) {
                    self.selection = Selection::None;
                }
            }
            Selection::Folder(id) => {
                if !self.session.project.folders.contains_key(&id) {
                    self.selection = Selection::None;
                }
            }
            Selection::None => {}
        }
    }

    /// タイムラインビューアでチャプターポイントを選んだ（`None` は選択を外した）。タイムラインを選択し、
    /// プロパティパネルにチャプターのシートを出す。
    pub(crate) fn focus_chapter(&mut self, timeline: TimelineId, index: Option<usize>) {
        match index {
            Some(index) => {
                self.select(Selection::Timeline(timeline));
                self.chapter_focus = Some((timeline, index));
            }
            None => {
                if self
                    .chapter_focus
                    .is_some_and(|(focused, _)| focused == timeline)
                {
                    self.chapter_focus = None;
                }
            }
        }
    }

    pub(crate) fn select(&mut self, selection: Selection) {
        self.select_showing(selection, true);
    }

    /// Bring the viewer of `selection` forward (Encore opens it on a double click).
    pub(crate) fn show_viewer(&mut self, selection: Selection) {
        let panel = match selection {
            Selection::Menu(_) => Panel::MenuViewer,
            Selection::Timeline(_) => Panel::TimelineViewer,
            Selection::Slideshow(_) => Panel::SlideshowViewer,
            Selection::Playlist(_) => Panel::Properties,
            Selection::ChapterPlaylist(_) => Panel::ChapterPlaylist,
            Selection::Asset(_) | Selection::Folder(_) | Selection::None => return,
        };
        self.show_panel(panel);
    }

    /// [`Self::show_viewer`] of an item opened by a double-click in the results of Check Project (M6.1584,
    /// docs/encore-behavior.md 9.139) and in the flowchart (M6.1590, 9.140): a timeline or a slideshow brings the Monitor
    /// forward too, as Encore's (only the Timeline Viewer or the Slideshow Viewer came forward).
    pub(crate) fn open_viewer(&mut self, selection: Selection) {
        self.monitor_for(selection);
        self.show_viewer(selection);
    }

    /// The Monitor in front (before the viewer, which takes the keyboard) for the timeline or the slideshow `selection`.
    fn monitor_for(&mut self, selection: Selection) {
        if matches!(selection, Selection::Timeline(_) | Selection::Slideshow(_)) {
            self.show_panel(Panel::Monitor);
        }
    }

    /// M6.1194: the status bar says that the preferences went back to their defaults at this start (Ctrl and Shift were
    /// held, and M6.1198: Reset was chosen in [`crate::ResetQuestion`]).
    pub fn tell_preferences_reset(&mut self) {
        crate::help::log("preferences reset to their defaults: Ctrl+Shift held at start");
        self.status =
            tl!("Preferences reset to their defaults (Ctrl+Shift held at start)").to_owned();
    }

    /// Opens `selection` as Encore's double-click and Enter in the Project panel do (M6.1194; Encore's "Open asset" and
    /// "Open selected asset"): it is chosen, and its viewer comes forward also when it was chosen already (a click on a
    /// chosen item changes nothing). An asset has no viewer of its own: the panel's preview shows it, as when chosen. A
    /// folder opens if it was closed and closes if it was open (M6.1197; Encore: "Open/close folders: Double-click").
    /// A timeline or a slideshow brings the Monitor forward too, as every Open of Encore's does (M6.1584: the Project
    /// panel's double-click and Enter, 9.139; M6.1590: the Timelines panel's double-click and Open in the right-click
    /// menus, 9.140). Before, only its viewer came forward.
    pub(crate) fn open_item(&mut self, selection: Selection) {
        self.select(selection);
        if let Selection::Folder(folder) = selection {
            self.fold_folder(folder, None);
        }
        self.monitor_for(selection);
        self.show_viewer(selection);
    }

    /// [`Self::open_item`] from the Project panel (its double-click and Enter). M6.1598, as Encore's (docs/encore-behavior.md
    /// 9.141): a timeline's or a slideshow's viewer is the panel in use after, with the keyboard, as M6.1413's new timeline
    /// (Timeline ▸ Add Chapter Point and its * add to the timeline opened), and with a chapter point chosen in the Timeline
    /// Viewer, Properties shows that chapter's sheet. (Before, the Project panel stayed in use, and Properties showed the
    /// timeline's.) A menu, an asset and a folder leave the Project panel in use, as before (not measured in Encore).
    pub(crate) fn open_from_project(&mut self, selection: Selection) {
        self.open_item(selection);
        self.use_viewer_of(selection);
    }

    /// M6.1598: the viewer of the timeline or the slideshow `selection` just opened is the panel in use, with the
    /// keyboard, and a timeline's chapter point chosen in the Timeline Viewer has its sheet in Properties
    /// ([`Self::open_from_project`]). M6.1652: also after one opened in the flowchart (the double-click of its box or
    /// of its item in the tray, and Open in their right-click menus), as Encore's (docs/encore-behavior.md 9.150; the
    /// Flowchart stayed in use). Not after one opened in the results of Check Project, which Encore leaves in use.
    /// Nothing for anything else.
    pub(crate) fn use_viewer_of(&mut self, selection: Selection) {
        let viewer = match selection {
            Selection::Timeline(id) => {
                self.chapter_sheet_soon = Some(id);
                Panel::TimelineViewer
            }
            Selection::Slideshow(_) => Panel::SlideshowViewer,
            _ => return,
        };
        self.active_panel = Some(viewer);
        self.keyboard_soon = Some(viewer);
    }

    /// Opens the Project panel's folder `folder` (`Some(true)`), closes it (`Some(false)`), or turns it the other way
    /// (`None`).
    pub(crate) fn fold_folder(&mut self, folder: u64, open: Option<bool>) {
        let closed = self.collapsed_folders.contains(&folder);
        if open.unwrap_or(closed) {
            self.collapsed_folders.retain(|id| *id != folder);
        } else if !closed {
            self.collapsed_folders.push(folder);
        }
    }

    /// [`Self::select`]. `show`: bring the item's viewer forward (the flowchart's click does not, as Encore's: its
    /// double-click opens the item).
    pub(crate) fn select_showing(&mut self, selection: Selection, show: bool) {
        // M6.1269: one item chosen (the Project panel chooses several after this).
        self.project_picks.clear();
        // M6.1413: what is chosen is what the Project panel and the viewers show again.
        self.project_kept = None;
        self.opened_unchosen = None;
        // フローチャートでクリックした場所は、選び直したら忘れる（フローチャートのクリックは選んだ後で覚え直す）。
        self.flow_clicked = None;
        // 項目を選び直したら（同じタイムラインやメニューでも）プロパティはその項目のシートに戻す。
        self.chapter_focus = None;
        self.chapter_sheet_soon = None;
        self.chapter_picks = None;
        self.cue_focus = None;
        self.slide_focus = None;
        self.slide_picks.clear();
        self.selected_buttons.clear();
        self.selected_texts.clear();
        self.selected_graphics.clear();
        self.selected_part = None;
        self.selected_psd_layers.clear();
        if self.selection == selection {
            return;
        }

        self.selection = selection;
        // M6.1403: the words of the item chosen before go with it.
        if let Some(said) = self.status_of_chosen.take()
            && self.status == said
        {
            self.status.clear();
        }

        match selection {
            Selection::Menu(id) => self.last_menu = Some(id),
            Selection::Timeline(id) => self.last_timeline = Some(id),
            Selection::Slideshow(id) => self.last_slideshow = Some(id),
            Selection::ChapterPlaylist(id) => self.last_chapter_playlist = Some(id),
            Selection::Playlist(_)
            | Selection::Asset(_)
            | Selection::Folder(_)
            | Selection::None => {}
        }
        self.note_opened(selection);
        if show {
            self.show_viewer(selection);
        }

        self.selected_buttons.clear();
        self.button_label_menu = None;
        self.button_label_button = None;
        self.button_label.clear();
        self.color_menu = None;
        self.menu_texture = None;
        self.rename_key = None;
        self.rename_value.clear();
        self.canvas_drag = None;
        self.drag_rects.clear();
        self.marquee = None;
    }

    pub(crate) fn run_command(&mut self, id: &str, params: Value) -> Option<Value> {
        self.run_command_for(id, params).ok()
    }

    /// M6.1652: `timeline.moveChapter` with `params`, from the drag of a chapter's marker and the In of its sheet, as
    /// [`Self::run_command`]. Where another chapter is on the GOP it would go to, it stays where it was and the status
    /// bar says nothing, as in Encore CS6 (docs/encore-behavior.md 9.150; it said the engine's English, "there is
    /// already a chapter at this GOP"). M6.1757: nor where Encore CS6 keeps it ([`Self::chapter_moves_to`]: near the start,
    /// the end and the other chapter points; docs/encore-behavior.md 9.163). (A time that cannot be read is the engine's
    /// to refuse.)
    pub(crate) fn move_chapter(&mut self, params: Value) -> Option<Value> {
        if let Some((id, index, seconds)) = self.chapter_move_asked(&params)
            && !self.chapter_moves_to(id, index, seconds)
        {
            return None;
        }
        let status = self.status.clone();
        match self.run_command_for("timeline.moveChapter", params) {
            Ok(value) => Some(value),
            Err(error) => {
                if error.ends_with(disccraft_engine::CHAPTER_GOP_TAKEN) {
                    self.status = status;
                }
                None
            }
        }
    }

    /// M6.1757: `timeline.addChapter` at `ticks` of timeline `id` from Add Chapter Point (the Monitor's button, the
    /// Timeline menu and its *, the timeline's right-click menu), as [`Self::run_command`]: 0.4 seconds or more from the
    /// other chapter points (`"apart"`), as Encore CS6 adds one (docs/encore-behavior.md 9.163); where none goes, nothing
    /// is added and the status bar says nothing. It went where it was asked for (on a GOP, the one at or before it),
    /// however near another one.
    pub(crate) fn add_chapter_at(&mut self, id: TimelineId, ticks: i64) -> Option<Value> {
        let status = self.status.clone();
        let params = json!({ "timeline": id.0, "time": ticks, "apart": true });
        match self.run_command_for("timeline.addChapter", params) {
            Ok(value) => Some(value),
            Err(error) => {
                if error.ends_with(disccraft_engine::CHAPTER_TOO_NEAR) {
                    self.status = status;
                }
                None
            }
        }
    }

    /// M6.1757: the timeline, the chapter point and the time (seconds) `timeline.moveChapter` `params` ask for: its
    /// `"timecode"` on the frames of the timeline's timecode, or its `"time"` in ticks. `None` where they cannot be read.
    fn chapter_move_asked(&self, params: &Value) -> Option<(TimelineId, usize, f64)> {
        let id = TimelineId(params.get("timeline")?.as_u64()?);
        let index = usize::try_from(params.get("chapter")?.as_u64()?).ok()?;
        let ticks = match params.get("timecode").and_then(Value::as_str) {
            Some(typed) => {
                let (num, den) = crate::timeline_view::timecode_rate(&self.session.project, id);
                let rate = disccraft_project::FrameRate::new(i64::from(num), i64::from(den));
                disccraft_project::parse_time_at(typed, rate).ok()?.0
            }
            None => params.get("time")?.as_i64()?,
        };
        Some((id, index, crate::timeline_view::ticks_to_seconds(ticks)))
    }

    /// [`Self::run_command`], with the error's text (M9.74: the control channel passes it on). M6.1270: in a combined
    /// sheet a command that sets something of the shown item is made for every other chosen item too, in the same
    /// pass (one undo step); an error of those is the status.
    pub(crate) fn run_command_for(&mut self, id: &str, params: Value) -> Result<Value, String> {
        self.run_command_answering(id, params, None)
    }

    /// M6.1689: [`Self::run_command`], with `then` given its answer once it is made: now, or, put off, when the edits before
    /// it are ([`Self::put_off_command`]). An edit put off answered nothing to the window's code that asked for it: the
    /// Subtitle Clip sheet chose its clips again by the numbers the answer gives, and they stayed chosen by the places they
    /// had had, other subtitles once they went past them.
    pub(crate) fn run_command_then(
        &mut self,
        id: &str,
        params: Value,
        then: impl FnOnce(&mut Self, &Value) + 'static,
    ) -> Option<Value> {
        self.run_command_answering(id, params, Some(Box::new(then)))
            .ok()
    }

    /// [`Self::run_command_for`], `then` given the answer ([`Self::run_command_then`]).
    fn run_command_answering(
        &mut self,
        id: &str,
        params: Value,
        then: Option<crate::put_off::Answered>,
    ) -> Result<Value, String> {
        // M6.1399: an edit asked for while one is put off is made after it, in the order they were asked. (One the control
        // channel sends waits: those put off are made first, waiting for what they need.)
        if !self.put_off.is_empty() && crate::put_off::waits_in_line(id) {
            if disccraft_build::waits_for_answers() {
                self.make_put_off(true);
            } else {
                let copies = self.spread_of(id, &params);
                // M6.1695: not when it names by their numbers items an edit put off may number again.
                if self.command_numbers_wait(id, &params, &copies) {
                    return Err(self.refused_behind_put_off());
                }
                self.put_off_command(id, params, copies, Vec::new(), then);
                return Err(disccraft_engine::STILL_READING.to_owned());
            }
        }
        let copies = self.spread_of(id, &params);
        let result = self.run_command_spread(id, params.clone(), copies.clone());
        match &result {
            Ok(value) => {
                if let Some(then) = then {
                    then(self, value);
                }
            }
            Err(error) if error == disccraft_engine::STILL_READING => {
                self.put_off_command(id, params, copies, disccraft_build::unread(), then);
            }
            Err(_) => {}
        }
        result
    }

    /// [`Self::run_command_for`] now, not behind an edit put off. M6.1399: the window's edit (not the headless test window's)
    /// is not made while an MPEG-2 video's GOPs it needs are read on a thread of their own (seconds after a long file is
    /// imported): it says [`disccraft_engine::STILL_READING`], and nothing is changed. (What only asks something waits, as
    /// before, and so do Undo and Redo, which the engine does not take back.)
    pub(crate) fn run_command_now(&mut self, id: &str, params: Value) -> Result<Value, String> {
        let copies = self.spread_of(id, &params);
        self.run_command_spread(id, params, copies)
    }

    /// M6.1270: the commands that make `id` with `params` for the other items chosen with the one it names, while their
    /// combined sheet is drawn ([`crate::combined::Combined::spread`]); none else.
    fn spread_of(&self, id: &str, params: &Value) -> Vec<Value> {
        self.combined
            .as_ref()
            .map(|combined| combined.spread(id, params))
            .unwrap_or_default()
    }

    /// [`Self::run_command_now`], made for the other chosen items with `copies` (M6.1663: those chosen when it was asked for,
    /// for an edit put off: [`Self::put_off_command`]).
    pub(crate) fn run_command_spread(
        &mut self,
        id: &str,
        params: Value,
        copies: Vec<Value>,
    ) -> Result<Value, String> {
        let _put_off =
            disccraft_build::PutOff::begin(!self.wait_reads && crate::put_off::is_put_off(id));
        let value = self.run_one_command(id, params)?;
        let status = self.status.clone();
        let mut failed = false;
        for copy in copies {
            failed |= self.run_one_command(id, copy).is_err();
        }
        if !failed {
            self.status = status;
        }
        Ok(value)
    }

    /// Runs one command for [`Self::run_command_for`].
    fn run_one_command(&mut self, id: &str, params: Value) -> Result<Value, String> {
        // M6.694: a command reads the documents it needs, waiting for them, inside the window's pass too (a file it
        // reads for the first time is read beforehand on a thread of its own: `after_reading`).
        let _wait = disccraft_photo::NoWait::begin(false);
        match self.session.execute(id, &params) {
            Ok(value) => {
                crate::help::log(id);
                // 字幕の編集と取り消し / やり直しのあとは、覚えている字幕を読み直す（編集した字幕はプロジェクトにある）。
                // タイムラインのクリップの編集も（字幕が一緒に動く。M6.820）、アセットとディスクの設定も。
                if ["subtitle.", "edit.", "timeline.", "asset.", "disc."]
                    .iter()
                    .any(|kind| id.starts_with(kind))
                {
                    self.subtitle_cache.clear();
                }
                self.status = crate::undecoded::source_words(&value)
                    .unwrap_or_else(|| summarize_result(&value));
                self.mark_dirty();
                Ok(value)
            }
            // (M6.1399: made once it is read.)
            Err(error) if error == disccraft_engine::STILL_READING => {
                self.status = crate::put_off::reading_words(&disccraft_build::unread());
                Err(error)
            }
            Err(error) => {
                crate::help::log(&format!("{id} failed: {error}"));
                self.status = crate::undecoded::error_words(&error);
                Err(error)
            }
        }
    }

    /// 読み取り専用のクエリを実行する。ステータス欄と dirty フラグを変えない
    /// （モニターのように毎フレーム呼び出しうるコマンド用）。
    /// [`Self::run_query`] for what may fail as a matter of course (a thumbnail or a frame of a video whose
    /// picture does not decode, of a file that is offline): nothing is said in the status bar; the caller shows
    /// the lack of a picture where the picture goes.
    pub(crate) fn run_query_quiet(&mut self, id: &str, params: Value) -> Option<Value> {
        self.session.execute(id, &params).ok()
    }

    /// `asset.frame` with `params`, its pixels as bytes (M6.1376: not as JSON, a million numbers a picture): `None`
    /// while the file is still being opened (`media_pending`: asked again once it is), `Some(None)` when it gives no
    /// picture (quietly, as [`Self::run_query_quiet`]).
    pub(crate) fn asset_frame(
        &mut self,
        params: &Value,
    ) -> Option<Option<disccraft_engine::FramePicture>> {
        match self.session.asset_frame(params) {
            Ok(disccraft_engine::FrameAnswer::Picture(picture)) => Some(Some(picture)),
            Ok(disccraft_engine::FrameAnswer::Pending) => {
                self.media_pending = true;
                None
            }
            Err(_) => Some(None),
        }
    }

    pub(crate) fn run_query(&mut self, id: &str, params: Value) -> Option<Value> {
        let misses = disccraft_photo::misses();
        match self.session.execute(id, &params) {
            Ok(value) => Some(value),
            Err(error) => {
                // M6.694: a document still being read (the pass does not wait for it) is no error: the window asks
                // again once it is read.
                if disccraft_photo::misses() == misses {
                    self.status = crate::undecoded::error_words(&error);
                }
                None
            }
        }
    }

    /// Whether a media file of the project is still being opened (each is opened on a thread of its own:
    /// `asset.pending`). While one is, the status bar says so and the window is drawn again shortly; when the
    /// last is open, what was shown without it (lengths, thumbnails) is asked for again.
    fn wait_for_media(&mut self, ctx: &egui::Context) -> bool {
        let answer = self.session.execute("asset.pending", &json!({})).ok();
        let ids = |name: &str| -> Vec<u64> {
            let ids = answer.as_ref().and_then(|value| value.get(name));
            let ids = ids.and_then(Value::as_array).into_iter().flatten();
            ids.filter_map(Value::as_u64).collect()
        };
        let listed = |name: &str| !ids(name).is_empty();
        let pending = listed("pending");
        let opened = ids("warming").len();
        self.files_being_read = pending || opened > 0;
        if !self.files_being_read {
            self.opening = None;
        }
        // A file whose length is known but whose pictures are not open yet holds nothing back; the window is
        // drawn again now and then until its thumbnail and frames can be had. M6.1441: but the estimate and the check
        // wait while files are opened (for [`OPENING_STILL`] at most while no more of them are). They were made at once
        // and opened themselves those not opened yet, and the check was made again once they were: of 1,000 files just
        // imported, 13 seconds of checking with 2,600 files opened, then 4 more.
        if !pending && listed("opening") {
            self.media_pending = true;
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
            if opened == 0 {
                return false;
            }
            let now = std::time::Instant::now();
            // (Since when as many have been opened.)
            let since = match self.opening {
                Some((before, since)) if before == opened => since,
                _ => {
                    self.opening = Some((opened, now));
                    now
                }
            };
            return now.duration_since(since) < OPENING_STILL;
        }
        if pending {
            let reading = tl!("Reading media…");
            if !self.media_pending && self.status != reading {
                // M6.1062: what was said before (the files an import or the project is without) is said again once the
                // files are read: it was gone before it could be seen.
                self.status_before_media = std::mem::replace(&mut self.status, reading.to_owned());
            }
            self.media_waiting.extend(ids("pending"));
            self.media_pending = true;
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        } else if self.media_pending {
            self.media_pending = false;
            // What the check says of a file can change once it is open (a picture that does not decode); so can the
            // format of its titles (M6.1412). M6.1441: a check made after they were opened (while only thumbnails were
            // being made) is not made again.
            if std::mem::take(&mut self.checked_while_read) {
                self.check_dirty = true;
            }
            crate::title_formats::files_read();
            let before = std::mem::take(&mut self.status_before_media);
            if self.status == tl!("Reading media…") {
                self.status = match before.is_empty() {
                    true => tl!("Media read").to_owned(),
                    false => before,
                };
            }
            self.tell_unreadable();
            ctx.request_repaint();
        }
        pending
    }

    /// 編集のたびに自動で走る容量の見積もり。ステータスバーの表示は変えない（失敗したときはエラーを残す）。
    /// 見積もれたかを返す。
    pub(crate) fn refresh_usage(&mut self) -> bool {
        self.cancel_refresh();
        self.usage_dirty = false;
        // A query: through `run_command` it would mark the project edited and start the check, which started
        // this again, on every frame.
        let asked = disccraft_build::not_waited();
        let Some(value) = self.run_query("disc.usage", json!({})) else {
            return false;
        };
        self.usage = parse_usage(&value);
        // M6.1718: worked out without what is read on a thread of its own (a Matroska file's video, read through for its
        // bytes and frames): worked out again off this thread, which waits for it. It stayed until the next edit.
        if disccraft_build::not_waited() != asked {
            self.usage_dirty = true;
        }
        true
    }

    /// Starts working out what an edit left due (the estimate, the check, the transcode status) on a snapshot of the
    /// project, off this thread (M6.671); after the job running, when one is.
    fn start_refresh(&mut self, ctx: &egui::Context, transcode_due: bool) {
        if self.refresh_job.is_some() {
            return;
        }
        let transcode = transcode_due.then(|| self.transcode_params());
        // M6.1290: what has the transcode status asked for again can change whether the slideshows are rendered too.
        if let Some(params) = &transcode {
            self.render_lines.ask_again(params.clone());
        }
        let want = crate::refresh::Want {
            usage: self.usage_dirty,
            check: self.check_dirty,
            transcode,
            forget_fit: self.forget_fit_due,
            hold: self.refresh_hold.clone(),
        };
        if !want.any() {
            return;
        }
        self.forget_fit_due = false;
        self.checked_while_read |= want.check && self.files_being_read;
        self.usage_dirty = false;
        self.check_dirty = false;
        self.refresh_job = Some(crate::refresh::start(
            self.session.project.clone(),
            self.session.path.clone(),
            want,
            ctx,
        ));
        if self.wait_refresh {
            self.finish_refresh(true);
        }
    }

    /// Takes the answers of the job started by [`Self::start_refresh`] when they are ready (`block`: waits for
    /// them).
    pub(crate) fn finish_refresh(&mut self, block: bool) {
        let Some(answers) = self.refresh_job.as_ref().and_then(|job| job.answers(block)) else {
            return;
        };
        self.refresh_job = None;
        let Some(answers) = answers else {
            return;
        };
        let mut failed = None;
        // (What the user asked for is said when it comes; what failed is said again.)
        let mut asked = false;
        match answers.usage {
            Some(Ok(value)) => {
                self.usage = parse_usage(&value);
                if std::mem::take(&mut self.usage_asked) {
                    self.status = tl!("Usage updated").to_string();
                }
            }
            Some(Err(error)) => {
                asked |= std::mem::take(&mut self.usage_asked);
                failed = Some(error);
            }
            None => {}
        }
        match answers.check {
            Some(Ok(value)) => {
                self.problems = parse_problems(&value);
                if std::mem::take(&mut self.check_asked) {
                    self.status = tl!("Check updated").to_string();
                }
            }
            Some(Err(error)) => {
                asked |= std::mem::take(&mut self.check_asked);
                failed = Some(error);
            }
            None => {}
        }
        match answers.transcode {
            Some(Ok(value)) => self.apply_transcode(&value),
            Some(Err(error)) => failed = Some(error),
            None => {}
        }
        // M6.1062: said once. It came after every edit, in place of what the edit said, for as long as a film's drive
        // was away (and that files are gone or held is told by `file_watch`).
        if failed != self.refresh_error || asked {
            if let Some(error) = &failed
                && !self.files_amiss()
            {
                self.status = crate::undecoded::error_words(error);
            }
            self.refresh_error = failed;
        }
    }

    /// Gives up the job running (what it was to work out is due again): something is worked out at once instead.
    pub(crate) fn cancel_refresh(&mut self) {
        if let Some(job) = self.refresh_job.take() {
            self.usage_dirty |= job.want.usage;
            self.check_dirty |= job.want.check;
            self.transcode_dirty |= job.want.transcode.is_some();
            self.forget_fit_due |= job.want.forget_fit;
        }
    }

    /// 利用者が頼んだ容量の更新（容量を更新）。M6.1367: ビデオについて別のスレッドで求めているもの（H.264 が Blu-ray にそのまま
    /// 入るか、MPEG-2 の GOP）が分かってから（窓は待たない: `after_looking`）。M6.1376: 編集のあとの見積もりと同じく、このスレッド
    /// の外で（タイムライン 200、クリップ 2,000 のプロジェクトで窓が 3 秒止まった）。結果は来たときにステータスバーに出す。
    pub(crate) fn update_usage(&mut self, ctx: &egui::Context) {
        let ctx = ctx.clone();
        self.after_looking(move |app| {
            app.usage_asked = true;
            // (The job running works it out for the project as it is, unless it was edited since that started.)
            if !app.refresh_job.as_ref().is_some_and(|job| job.want.usage) {
                app.usage_dirty = true;
            }
            app.start_refresh(&ctx, false);
        });
    }

    /// 編集のたびに自動で走るチェック。ステータスバーの表示（保存しました など）は変えない。
    pub(crate) fn refresh_check(&mut self) {
        self.cancel_refresh();
        self.check_dirty = false;
        self.checked_while_read |= self.files_being_read;
        // A query, as `refresh_usage`. When it fails, the error stays in the status bar.
        if let Some(value) = self.run_query("project.check", json!({})) {
            self.problems = parse_problems(&value);
        }
    }

    /// 利用者が頼んだチェック（プロジェクトをチェック、開始ボタン）。M6.1367: ビデオについて別のスレッドで求めているものが
    /// 分かってから（窓は待たない: `after_looking`）。M6.1376: 編集のあとのチェックと同じく、このスレッドの外で。窓が待つと、
    /// クリップ 2,000 のプロジェクトで 4 秒近く止まった。結果は来たときにステータスバーに出す。
    pub(crate) fn check_project(&mut self, ctx: &egui::Context) {
        let ctx = ctx.clone();
        self.after_looking(move |app| {
            app.check_asked = true;
            if !app.refresh_job.as_ref().is_some_and(|job| job.want.check) {
                app.check_dirty = true;
            }
            app.start_refresh(&ctx, false);
        });
    }

    pub(crate) fn handle_build_result(&mut self, result: Result<BuildReport, String>) {
        self.job_ran();
        self.look_again_for_rendered_menu();
        // The image of a disc to write (M9.35): written now, once for each copy.
        if self.disc.building {
            self.disc.building = false;
            match result {
                Ok(_) => {
                    self.disc.copy = 1;
                    self.refresh_media();
                    self.start_writing();
                }
                Err(error) if disccraft_build::was_stopped(&error) => {
                    self.end_writing(tl!("Build stopped").to_owned());
                }
                // M6.1000: in the dialog, as any build that fails (M6.503): a disc's said so in the status bar only.
                Err(error) => {
                    self.end_writing(error.clone());
                    self.tell_build_failure(error);
                }
            }
            return;
        }
        match result {
            Ok(report) => {
                self.status = tlf!("Build finished: {path}", path = report.output.display());
                // M6.1569: and that it is larger than the disc the project is for. M6.1679: and that video was kept over
                // its bit rate for want of room.
                let too_large = crate::build_done::too_large_words(&report);
                let kept_over = crate::build_done::kept_over_words(&report);
                for words in too_large.into_iter().chain(kept_over) {
                    self.status = format!("{} / {words}", self.status);
                    crate::help::log(&format!("build: {words}"));
                }
                // M6.515: a DVD image's layer break goes into the project (saved with it).
                if self.build_job.output_kind == Some(disccraft_build::OutputKind::Iso)
                    && self.session.project.settings.kind == disccraft_project::DiscKind::Dvd
                {
                    self.session.note_built_image(
                        &report.output,
                        report.total_bytes,
                        report.layer_break.as_ref(),
                    );
                }
                let done = crate::build_done::BuildDone::built(&report, &self.session.project);
                self.say_done(done);
                self.last_build = Some(report);
                self.last_output_kind = self.build_job.output_kind;
                self.simulate = None;
                self.disc_check = None;
                self.transcode_dirty = true;
            }
            Err(error) => {
                if disccraft_build::was_stopped(&error) {
                    self.status = tl!("Build stopped").to_owned();
                } else {
                    // M6.503: said in a dialog, as Encore does. The panel only went back to its settings, with the
                    // error in the status bar and under Result, out of sight at the panel's foot.
                    self.tell_build_failure(error);
                }
                self.simulate = None;
                self.disc_check = None;
            }
        }
    }

    pub(crate) fn import_assets(&mut self) {
        ask(
            FileDialog::open_many().filter(tl!("Media"), &crate::file_drop::MEDIA_EXTENSIONS),
            Then::ImportAssets,
        );
    }

    /// File ▸ Import ▸ Timeline… (Encore's タイムラインとして読み込み): each chosen video becomes an asset and a
    /// timeline named after it, in one undo step. The last one opens in the Timeline panel; the first becomes First
    /// Play when nothing plays first yet (as a new timeline does).
    pub(crate) fn import_timeline_files(&mut self) {
        ask(
            FileDialog::open_many()
                .title(tl!("Import as Timeline"))
                // M6.1335: sounds too, as in Encore; M6.1336: and pictures.
                .filter(tl!("Media files"), &crate::file_drop::timeline_extensions())
                .filter(tl!("Video files"), &crate::file_drop::video_extensions()),
            Then::ImportTimelines,
        );
    }

    /// The files chosen for File ▸ Import ▸ Timeline…. M6.1336: when there are pictures among them, their still duration is
    /// asked first, as Encore asks it.
    pub(crate) fn import_timeline_paths(&mut self, paths: &[PathBuf]) {
        let picture = |path: &PathBuf| {
            disccraft_project::AssetKind::guess_from_path(path)
                == disccraft_project::AssetKind::Image
        };
        if paths.iter().any(picture) {
            self.ask_still_duration(crate::still_duration::StillThen::Import(paths.to_vec()));
            return;
        }
        self.import_timeline_paths_for(paths, None);
    }

    /// The files chosen for File ▸ Import ▸ Timeline…, the pictures among them as still clips of `still_seconds`. M6.1422:
    /// the videos and sounds among them are opened on threads of their own first, off the window's thread: their assets and
    /// timelines are made once they are open, as one Edit ▸ Undo, as they would have been at once (the status bar says the
    /// first is being read). Made at once, the command held the window while they were opened: 1.2 to 1.7 seconds for a
    /// 30-minute MPEG-2 transport stream, 0.8 to 0.9 for a program stream, 0.5 to 1.1 for an H.264 one. So are they made
    /// after the edits put off before them, and those asked for meanwhile after them.
    pub(crate) fn import_timeline_paths_for(
        &mut self,
        paths: &[PathBuf],
        still_seconds: Option<u32>,
    ) {
        let kinds = paths.iter().map(|path| {
            (
                disccraft_project::AssetKind::guess_from_path(path),
                path.clone(),
            )
        });
        let opening = self.still_asked(kinds, disccraft_build::Ahead::Timeline);
        if opening.is_empty() && self.put_off.is_empty() {
            self.import_timelines_now(paths, still_seconds);
            return;
        }
        let paths = paths.to_vec();
        let renumbers = crate::put_off_numbers::Renumbers::nothing();
        self.put_off_reading(opening, renumbers, move |app| {
            app.import_timelines_now(&paths, still_seconds);
        });
    }

    /// [`Self::import_timeline_paths_for`] now.
    fn import_timelines_now(&mut self, paths: &[PathBuf], still_seconds: Option<u32>) {
        let paths: Vec<Value> = paths
            .iter()
            .map(|path| Value::from(path.to_string_lossy().into_owned()))
            .collect();
        let mut params = json!({ "paths": paths });
        if let (Some(seconds), Some(fields)) = (still_seconds, params.as_object_mut()) {
            let _ = fields.insert("stillSeconds".to_owned(), Value::from(seconds));
        }
        let Some(imported) = self.run_command("timeline.import", params) else {
            return;
        };
        let ids = |key: &str| -> Vec<u64> {
            imported
                .get(key)
                .and_then(Value::as_array)
                .map(|ids| ids.iter().filter_map(Value::as_u64).collect())
                .unwrap_or_default()
        };
        let (assets, timelines) = (ids("assets"), ids("timelines"));
        for id in assets.iter().chain(&timelines) {
            self.place_new_item(*id);
        }
        if let Some(first) = timelines.first()
            && self.session.project.settings.first_play == Link::NotSet
        {
            self.set_first_play(&Link::Timeline {
                id: TimelineId(*first),
                chapter: 0,
            });
        }
        if let Some(last) = timelines.last() {
            self.open_unchosen(TimelineId(*last));
        }
        // (M6.1040: what could not be taken of them is said rather.)
        self.status = crate::undecoded::source_words(&imported)
            .unwrap_or_else(|| tl!("Imported as timelines").to_owned());
    }

    /// File ▸ Import ▸ Slideshow… (Encore's スライドショーとして読み込み): the chosen images become the slides of one
    /// new slideshow (in file name order, named after the first), which opens in the Slideshow panel.
    pub(crate) fn import_slideshow_files(&mut self) {
        ask(
            FileDialog::open_many()
                .title(tl!("Import as Slideshow"))
                .filter(tl!("Image files"), &disccraft_project::IMAGE_EXTENSIONS),
            Then::ImportSlideshow,
        );
    }

    /// The images chosen for File ▸ Import ▸ Slideshow….
    pub(crate) fn import_slideshow_paths(&mut self, paths: &[PathBuf]) {
        let paths: Vec<Value> = paths
            .iter()
            .map(|path| Value::from(path.to_string_lossy().into_owned()))
            .collect();
        let Some(imported) = self.run_command("slideshow.import", json!({ "paths": paths })) else {
            return;
        };
        let assets: Vec<u64> = imported
            .get("assets")
            .and_then(Value::as_array)
            .map(|ids| ids.iter().filter_map(Value::as_u64).collect())
            .unwrap_or_default();
        for id in &assets {
            self.place_new_item(*id);
        }
        if let Some(id) = imported.get("slideshow").and_then(Value::as_u64) {
            self.place_new_item(id);
            self.select(Selection::Slideshow(id));
        }
        self.status = tl!("Imported as a slideshow").to_owned();
    }

    /// Imports `path` as an asset (placed in the Project panel's open folder); its id, or `None` when it could not
    /// be imported (the status bar says why).
    ///
    /// M6.1151: and what is to be said of it ([`crate::undecoded::source_words`]).
    pub(crate) fn import_asset(&mut self, path: &Path) -> Option<(u64, Option<String>)> {
        let imported = self.run_command("asset.import", crate::gui_params::import_asset(path))?;
        let id = imported.get("asset").and_then(Value::as_u64)?;
        self.place_new_item(id);
        Some((id, crate::undecoded::source_words(&imported)))
    }

    /// Encore の「アセットを置き換え…」「アセットを検索…」: 別のファイルを選んで差し替える（名前とリンクはそのまま。
    /// 同じ種類の素材だけ）。覚えていた長さやサムネールは取り直す。
    pub(crate) fn relink_asset(&mut self, id: AssetId) {
        let Some(asset) = self.session.project.assets.get(&id).cloned() else {
            return;
        };
        let mut dialog = FileDialog::open().title(tl!("Locate Asset"));
        if let Some(parent) = Path::new(&asset.path).parent().filter(|dir| dir.is_dir()) {
            dialog = dialog.directory(parent);
        }
        ask(dialog, Then::RelinkAsset(id));
    }

    /// The file chosen to replace asset `id`'s. M6.1603: once the files it needs are read (the clips of a long MPEG-2 video
    /// stay where they are by its GOPs, which are read on a thread of their own, M6.1399), as an edit put off is; then what it
    /// did to the clips is said ([`Self::tell_of_replaced_file`]).
    ///
    /// M6.1725: and once what it asks of the new file is asked ahead, on a thread of its own, the file opened there as a
    /// timeline's is ([`Self::still_asked_opening`]; the status bar says it is being read): it opened the file on the window's
    /// thread, which read all of a program or transport stream for its index (30 to 66 MiB of files of 12 seconds), held
    /// for a tenth of a second or more for each reading on a network drive. A small file on a local disk is asked in a
    /// moment, and replaced at once, as before. Put off, it is one Edit ▸ Undo, and what is asked for meanwhile waits in
    /// line behind it, as behind any edit put off.
    pub(crate) fn relink_asset_to(&mut self, id: AssetId, path: &Path) {
        let path = path.to_path_buf();
        let kind = self.session.project.assets.get(&id).map(|asset| asset.kind);
        let asking = match kind {
            Some(kind) if !disccraft_build::waits_for_answers() => self.still_asked_opening(
                [(kind, path.clone())],
                disccraft_build::Ahead::Timeline,
                true,
            ),
            _ => Vec::new(),
        };
        if !self.put_off.is_empty() {
            if disccraft_build::waits_for_answers() {
                self.make_put_off(true);
            } else {
                self.put_off(asking, move |app| app.relink_asset_now(id, &path));
                return;
            }
        }
        if !asking.is_empty() {
            self.put_off(asking, move |app| app.relink_asset_now(id, &path));
            return;
        }
        if let Err(paths) = self.relink_asset_now(id, &path) {
            self.put_off(paths, move |app| app.relink_asset_now(id, &path));
        }
    }

    /// [`Self::relink_asset_to`] now: `Err` with the files it waits for while they are being read.
    fn relink_asset_now(&mut self, id: AssetId, path: &Path) -> Result<(), Vec<PathBuf>> {
        let params =
            serde_json::json!({ "asset": id.0, "path": path.to_string_lossy(), "others": true });
        let answer = match self.run_command_now("asset.setPath", params) {
            Ok(answer) => answer,
            Err(error) if error == disccraft_engine::STILL_READING => {
                return Err(disccraft_build::unread());
            }
            Err(_) => return Ok(()),
        };
        // M6.885: the others that had moved with it.
        let found: Vec<u64> = answer
            .get("found")
            .and_then(Value::as_array)
            .map(|found| found.iter().filter_map(Value::as_u64).collect())
            .unwrap_or_default();
        for id in found.iter().copied().chain(std::iter::once(id.0)) {
            self.forget_pictures(Some(AssetId(id)));
        }
        self.transcode_dirty = true;
        self.tell_of_replaced_file(&answer);
        if !found.is_empty() {
            self.status = tlf!(
                "Other files found that had moved with it: {count}",
                count = found.len()
            );
        }
        Ok(())
    }

    /// New Timeline of the asset chosen in the Project panel: a video's timeline, a sound's (no video, the sound on audio
    /// track 1) or, once its still duration is asked, a picture's (one still clip), as Import ▸ Timeline… makes of their
    /// files; another kind (a subtitle file) chosen, an empty timeline. M6.1387: the sound was the timeline's video,
    /// which could not be read, the picture a still clip of ten hours, and the subtitle file a video that could not be
    /// read either.
    pub(crate) fn create_timeline(&mut self, asset_id: AssetId) {
        let kind = self
            .session
            .project
            .assets
            .get(&asset_id)
            .map(|asset| asset.kind);
        match kind {
            Some(disccraft_project::AssetKind::Image) => {
                self.ask_still_duration(crate::still_duration::StillThen::Create(asset_id.0));
            }
            Some(disccraft_project::AssetKind::Video | disccraft_project::AssetKind::Audio) => {
                self.create_timeline_of(asset_id, None);
            }
            Some(_) => self.create_empty_timeline(),
            None => {}
        }
    }

    /// The timeline of `asset_id` (a picture's still clip `still_seconds` long). M6.1416: a video or sound file still being
    /// opened on a thread of its own (just imported) is waited for off the window's thread: the timeline is made, and opened,
    /// once it is open ([`Self::put_off`]; the status bar says it is being read), as one Edit ▸ Undo. Made at once, it held
    /// the window for as long as the opening took, and as long again to read the streams (2 to 5 seconds for a 30-minute
    /// MPEG-2 transport stream). So is one asked for while an edit is put off, after it.
    pub(crate) fn create_timeline_of(&mut self, asset_id: AssetId, still_seconds: Option<u32>) {
        let renumbers = crate::put_off_numbers::Renumbers::nothing();
        self.once_opened(asset_id, renumbers, move |app| {
            app.make_timeline_of(asset_id, still_seconds);
        });
    }

    /// Does `then` once the file of `asset_id` is open (M6.1416): now, or put off until it is (M6.1695: it may number
    /// `renumbers` again).
    pub(crate) fn once_opened(
        &mut self,
        asset_id: AssetId,
        renumbers: crate::put_off_numbers::Renumbers,
        mut then: impl FnMut(&mut Self) + 'static,
    ) {
        let opening = self.file_still_opened(asset_id);
        if opening.is_none() && self.put_off.is_empty() {
            then(self);
            return;
        }
        self.put_off_reading(opening.into_iter().collect(), renumbers, then);
    }

    /// M6.1416: the file of video or sound asset `asset` while it is being opened on a thread of its own (begun here when it
    /// is still to be opened); `None` once it is open, for another kind of asset, and in the headless test window, which
    /// waits for its files ([`Self::wait_reads`]).
    fn file_still_opened(&self, asset: AssetId) -> Option<PathBuf> {
        let found = self.session.project.assets.get(&asset)?;
        self.still_opened(found.kind, found.media_file().into_owned())
    }

    /// M6.1416 (M6.1422: also for File ▸ Import ▸ Timeline…, before its assets are made): the media file `path` of an asset
    /// of `kind` while it is being opened on a thread of its own (begun here when it is still to be opened): a video's or a
    /// sound's; `None` once it is open, for another kind, and in the headless test window ([`Self::wait_reads`]).
    ///
    /// M6.1660: and while what the timeline asks of the file is asked ahead of it ([`Self::still_asked`]): it read the file's
    /// headers on the window's thread, 70 to 470 readings (the file was opened first here only when its facts were not known,
    /// and the window opened a Matroska file whose header tells them, half a minute for a long one).
    fn still_opened(&self, kind: disccraft_project::AssetKind, path: PathBuf) -> Option<PathBuf> {
        self.still_asked([(kind, path)], disccraft_build::Ahead::Timeline)
            .pop()
    }

    /// [`Self::create_timeline_of`] now.
    fn make_timeline_of(&mut self, asset_id: AssetId, still_seconds: Option<u32>) {
        let Some(video) = self.asset_id_value(&asset_id) else {
            return;
        };

        let mut params = crate::gui_params::timeline_create(video);
        if let (Some(seconds), Some(fields)) = (still_seconds, params.as_object_mut()) {
            fields.insert("stillSeconds".to_owned(), Value::from(seconds));
        }
        let created = self.run_command("timeline.create", params);
        let left_out = created.as_ref().and_then(crate::undecoded::source_words);
        let id = created.and_then(|value| value.get("timeline").and_then(Value::as_u64));
        if let Some(id) = id {
            self.place_new_item(id);
            self.open_made_timeline(TimelineId(id), true);
        }

        if let Some(id) = id {
            self.first_timeline_plays_first(TimelineId(id));
        }
        // M6.962: (making it the First Play said something else.)
        if let Some(words) = left_out {
            self.status = words;
        }
    }

    /// Like Encore: the first timeline becomes the disc's First Play.
    pub(crate) fn first_timeline_plays_first(&mut self, id: TimelineId) {
        if self.session.project.settings.first_play == Link::NotSet {
            self.set_first_play(&Link::Timeline { id, chapter: 0 });
        }
    }

    /// M6.579: Encore's New Timeline with no video selected: an empty timeline, shown in the Timeline panel, onto
    /// which videos and sounds are dragged from the Project panel.
    pub(crate) fn create_empty_timeline(&mut self) {
        let created = self.run_command("timeline.create", json!({}));
        let Some(id) = created.and_then(|value| value.get("timeline").and_then(Value::as_u64))
        else {
            return;
        };
        self.place_new_item(id);
        self.open_made_timeline(TimelineId(id), false);
        self.status = tl!("Drag a video from the Project panel onto the timeline").to_string();
    }

    /// M6.1413: the timeline New ▸ Timeline (Ctrl+T) made opens as Encore's (docs/encore-behavior.md 9.105): in the Timeline
    /// Viewer, with the Monitor in front showing it, and it takes the keyboard and Properties. Made of an asset (`kept`), the
    /// Project panel keeps what was chosen there; an empty one is chosen there too (M6.579).
    fn open_made_timeline(&mut self, id: TimelineId, kept: bool) {
        self.open_made(Selection::Timeline(id), kept);
    }

    /// [`Self::open_made_timeline`] of the timeline or the slideshow `made` (M6.1562: New ▸ Slideshow's, as Encore's): in
    /// its viewer, with the Monitor in front showing it, the keyboard and Properties at it; with `kept`, the Project panel
    /// keeps what was chosen there.
    fn open_made(&mut self, made: Selection, kept: bool) {
        let viewer = match made {
            Selection::Slideshow(_) => crate::workspace::Panel::SlideshowViewer,
            _ => crate::workspace::Panel::TimelineViewer,
        };
        let before = (self.project_selection(), self.project_picks.clone());
        self.show_panel(crate::workspace::Panel::Monitor);
        self.select(made);
        if kept {
            self.project_kept = Some(before.0);
            self.project_picks = before.1;
        }
        self.active_panel = Some(viewer);
        self.keyboard_soon = Some(viewer);
    }

    /// M6.1413: Import ▸ Timeline…'s timeline opens as Encore's: in the Timeline Viewer and the Monitor, while the keyboard,
    /// what is chosen and Properties stay as they are.
    fn open_unchosen(&mut self, id: TimelineId) {
        self.opened_unchosen = Some(id);
        self.last_timeline = Some(id);
        self.note_opened(Selection::Timeline(id));
        self.show_panel(crate::workspace::Panel::Monitor);
        self.show_panel(crate::workspace::Panel::TimelineViewer);
    }

    /// New Menu (Ctrl+M, and Menu in the lists of new items). M6.1452: as in Encore, the default menu of the set the
    /// Library shows, for the project's television standard ([`Self::library_default_menu`]); an empty menu when that set
    /// has none.
    pub(crate) fn create_menu(&mut self) {
        self.create_menu_as(crate::menu_commands::MenuImport::Menu);
    }

    /// New Pop-up Menu (M6.1467, Encore's): the same menu, for a Blu-ray's pop-up.
    pub(crate) fn create_popup_menu(&mut self) {
        self.create_menu_as(crate::menu_commands::MenuImport::Popup);
    }

    fn create_menu_as(&mut self, how: crate::menu_commands::MenuImport) {
        match self.library_default_menu() {
            Some(pick) => self.new_menu_from(pick, how),
            None => {
                // M6.1444: named by the project, as Encore numbers it ("Menu", then "Menu 2"; every one was "Menu").
                let popup = how == crate::menu_commands::MenuImport::Popup;
                let created = self.run_command("menu.create", json!({ "popup": popup }));
                self.new_menu_made(menu_of(created.as_ref()), self.new_item_folder);
            }
        }
    }

    /// What New Menu does with the menu `id` it made; `folder`: the Project panel's folder it was asked for in.
    pub(crate) fn new_menu_made(&mut self, id: Option<u64>, folder: Option<u64>) {
        if let Some(id) = id {
            self.adopt_new_menu(MenuId(id));
        }
        // The new menu opens in the menu viewer.
        if let Some(id) = id {
            let before = std::mem::replace(&mut self.new_item_folder, folder);
            self.place_new_item(id);
            self.new_item_folder = before;
            self.select(Selection::Menu(MenuId(id)));
        }
    }

    /// Like Encore: a menu made (not a pop-up menu, M6.1467) becomes the disc's Title button (the remote's Title / Top
    /// Menu key) while it is not set, and First Play while nothing plays first (docs/encore-behavior.md 9.138: only
    /// while each is Not Set: a timeline made first keeps First Play, and so does the Stop that a removed one left).
    pub(crate) fn adopt_new_menu(&mut self, id: MenuId) {
        let stands = self
            .session
            .project
            .menu(id)
            .is_some_and(|menu| !menu.popup);
        let link = Link::Menu { id, button: None };
        if stands && self.session.project.settings.title_remote == Link::NotSet {
            self.set_title_remote(&link);
        }
        if stands && self.session.project.settings.first_play == Link::NotSet {
            self.set_first_play(&link);
        }
    }

    /// 新規 ▸ で作った項目を、フォルダーの行から作ったならそのフォルダーへ入れる。M6.1269: そうでなければ、Encore と
    /// 同じくプロジェクトパネルで選んでいるフォルダーの中か、選んでいる項目の隣へ（読み込んだアセットも）。
    pub(crate) fn place_new_item(&mut self, id: u64) {
        if let Some(folder) = self.new_item_folder.or_else(|| self.new_folder_place()) {
            let _ = self.run_command(
                "project.moveToFolder",
                json!({ "id": id, "folder": folder }),
            );
        }
    }

    /// Where a new folder goes when nothing says where (M6.1197; Encore's help: "To create a folder at a specific level
    /// of the hierarchy, select an item currently at that level"): beside the item chosen in the Project panel, inside
    /// the folder chosen there, at the root with nothing chosen.
    pub(crate) fn new_folder_place(&self) -> Option<u64> {
        let project = &self.session.project;
        match self.selection {
            Selection::Folder(folder) => Some(folder).filter(|id| project.folders.contains_key(id)),
            Selection::Menu(menu) => project.folder_of(project.menu_root(menu).0),
            other => crate::project_panel::selection_item_id(other)
                .and_then(|item| project.folder_of(item)),
        }
    }

    /// 新規 ▸ フォルダー…（`parent` の中、または root）。M6.1304: Encore と同じく、まず名前を聞く（「New Folder
    /// Name」のダイアログ、初めは「Untitled Folder」を選んだ状態）。それまでは作ってから行の中で名前を打った（M6.1197）。
    /// M6.1444: その場所のフォルダーにその名前があれば、Encore と同じく番号を付けたもの（「Untitled Folder 2」）。
    pub(crate) fn create_folder(&mut self, parent: Option<u64>) {
        let name = self.session.project.untitled_folder(parent);
        self.folder_name_dialog = Some((name, parent));
    }

    /// The folder the New Folder Name dialog named `name` (an empty one is the name it showed first), in `parent`
    /// (`None`: the top level), chosen in the Project panel with its folder open. Its id.
    pub(crate) fn create_folder_named(&mut self, name: &str, parent: Option<u64>) -> Option<u64> {
        let untitled = self.session.project.untitled_folder(parent);
        let name = name.trim();
        let name = if name.is_empty() {
            untitled.as_str()
        } else {
            name
        };
        let mut params = serde_json::Map::new();
        let _ = params.insert("name".to_owned(), Value::from(name));
        if let Some(parent) = parent {
            let _ = params.insert("parent".to_owned(), Value::from(parent));
        }
        let id = self
            .run_command("project.createFolder", Value::Object(params))
            .and_then(|value| value.get("folder").and_then(Value::as_u64))?;
        self.collapsed_folders
            .retain(|folder| Some(*folder) != parent);
        self.select(Selection::Folder(id));
        Some(id)
    }

    /// 新規 ▸ 再生リスト…: Encore と同じく、まず名前を聞く。M6.1444: 初めの名前は、その名前のプレイリストがあれば
    /// Encore と同じく番号を付けたもの（「Untitled Playlist 2」）。
    pub(crate) fn create_playlist(&mut self) {
        self.playlist_name_dialog = Some(self.session.project.untitled_playlist());
    }

    /// 名前の決まった再生リストを作り、選ぶ（空の名前は初めに出した名前。打った名前はほかと同じでもそのまま）。
    pub(crate) fn create_playlist_named(&mut self, name: &str) {
        let untitled = self.session.project.untitled_playlist();
        let name = name.trim();
        let name = if name.is_empty() {
            untitled.as_str()
        } else {
            name
        };
        let id = self
            .run_command("playlist.create", crate::gui_params::create_named(name))
            .and_then(|value| value.get("playlist").and_then(Value::as_u64));

        if let Some(id) = id {
            self.place_new_item(id);
            self.select(Selection::Playlist(id));
        }
    }

    /// 新規チャプター再生リスト（Encore: タイムラインの右クリック 新規 ▸ チャプター再生リスト）。名前は
    /// 「<タイムライン> チャプター再生リスト」。作るとビューアに開く。
    pub(crate) fn create_chapter_playlist(&mut self, timeline: TimelineId) {
        // M6.1444: the project names it, numbered as Encore numbers it ("Main Chapter Playlist 2").
        let params = serde_json::json!({ "timeline": timeline.0 });
        let id = self
            .run_command("chapterplaylist.create", params)
            .and_then(|value| value.get("chapterPlaylist").and_then(Value::as_u64));

        if let Some(id) = id {
            self.place_new_item(id);
            self.select(Selection::ChapterPlaylist(id));
        }
    }

    /// New ▸ Slideshow (Ctrl+G). M6.1562, as Encore's (docs/encore-behavior.md 9.136): of the assets chosen in the Project
    /// panel, in one Edit ▸ Undo: the pictures are its slides and the sounds its audio, each in the order of their names,
    /// and it is named after the first picture (else the first sound; M6.1444: else the project's "Untitled Slideshow").
    /// It opens in the Slideshow Viewer, with the Monitor showing it, the keyboard and Properties at it, while the Project
    /// panel keeps what was chosen. (It was always empty, chosen, and not opened.)
    pub(crate) fn create_slideshow(&mut self) {
        let chosen: Vec<Value> = self
            .project_chosen()
            .into_iter()
            .filter_map(|pick| match pick {
                Selection::Asset(asset) => Some(Value::from(asset.0)),
                _ => None,
            })
            .collect();
        let mut params = crate::gui_params::create_slideshow(self.timeline_prefs.still_seconds);
        if !chosen.is_empty()
            && let Some(fields) = params.as_object_mut()
        {
            let _ = fields.insert("assets".to_owned(), Value::Array(chosen));
        }
        let id = self
            .run_command("slideshow.create", params)
            .and_then(|value| value.get("slideshow").and_then(Value::as_u64));

        if let Some(id) = id {
            self.place_new_item(id);
            self.open_made(Selection::Slideshow(id), true);
        }
    }

    /// M6.593: commits [`PendingText`] when what it was typed for is no longer what the Properties panel shows.
    pub(crate) fn commit_pending_text(&mut self) {
        self.commit_pending(false);
    }

    /// [`Self::commit_pending_text`] at the start of a pass, and M6.1518 (docs/encore-behavior.md 9.132): what is typed
    /// in a field the last pass did not draw (another tab of the Properties panel's group clicked, the panel closed or
    /// under a frame maximized), as Encore's field commits when another tab of its group is clicked. It was kept
    /// with the name as it was until a click elsewhere, a save or a close.
    fn commit_hidden_typing(&mut self) {
        if std::mem::take(&mut self.typed_field_shown) {
            self.commit_pending_text();
        } else {
            self.commit_typing();
        }
    }

    /// M6.1511: commits what is typed in the Properties panel's **Name** or **Button text** field, also while the field
    /// still has the keyboard: before a save (it saved the name as it was, and the project was left as saved, so that
    /// an exit after it asked nothing and what was typed was lost) and before a close, an exit or another project.
    pub(crate) fn commit_typing(&mut self) {
        self.commit_pending(true);
    }

    /// M6.1578 (docs/encore-behavior.md 9.138): whether the menu bar takes the keyboard from a text field on this pass:
    /// a press on the bar, or one of its menus open or the bar holding the keys. Encore's field keeps what is typed then
    /// (no step of the history while its menus are open, nor after Escape or a click on the bar closes them) and has the
    /// keyboard back after. A click on the bar committed it, as a click elsewhere does.
    pub(crate) fn bar_takes_typing(&self, ctx: &egui::Context) -> bool {
        if craft_menu::bar::is_open(ctx) || craft_menu::bar::is_focused(ctx) {
            return true;
        }
        pressed_at(ctx)
            .zip(self.menu_bar_rect)
            .is_some_and(|(at, bar)| bar.contains(at))
    }

    /// M6.1578: whether a click on this pass is neither on the menu bar nor on one of its menus (a layer above the
    /// panels'): a click elsewhere, which closes the menu. Its press does not come to the window (the open menu takes
    /// it, and the panel under it gets no click), only its release.
    fn clicked_off_the_bar(&self, ctx: &egui::Context) -> bool {
        clicked_at(ctx).is_some_and(|at| {
            let on_bar = self.menu_bar_rect.is_some_and(|bar| bar.contains(at));
            let on_menu = ctx
                .layer_id_at(at)
                .is_some_and(|layer| layer.order > egui::Order::Middle);
            !on_bar && !on_menu
        })
    }

    /// M6.1578 (docs/encore-behavior.md 9.138): what becomes of what is typed held for the menu bar
    /// ([`Self::typing_held`]) once the bar lets go of the keyboard, after the bar's rows ran on this pass: the field has
    /// the keyboard back to go on typing (Escape, a click on the bar or on the open menu's name), as Encore's field, or
    /// what is typed goes in when a click elsewhere closed the menu (as a click elsewhere commits it). A row chosen
    /// comes from the UI runtime on the pass after the menu closes, so the field waits one pass for it.
    pub(crate) fn bar_lets_typing_go(&mut self, ctx: &egui::Context) {
        if !self.typing_held {
            self.held_bar_closed = false;
            self.held_press_elsewhere = false;
            return;
        }
        self.held_press_elsewhere |= self.clicked_off_the_bar(ctx);
        if craft_menu::bar::is_open(ctx) || craft_menu::bar::is_focused(ctx) {
            self.held_bar_closed = false;
            return;
        }
        if !std::mem::replace(&mut self.held_bar_closed, true) {
            return;
        }
        let elsewhere = std::mem::take(&mut self.held_press_elsewhere);
        self.typing_held = false;
        self.held_bar_closed = false;
        if self.pending_text.is_none() {
            return;
        }
        if elsewhere {
            self.commit_typing();
        } else {
            self.focus_rename = self.typed_is_shown();
        }
    }

    /// M6.1578 (docs/encore-behavior.md 9.138): runs a row of the menu bar chosen while what is typed is held for it.
    /// Edit ▸ Undo and Redo and the rows of Edit ▸ History take back the project's steps, not what is typed, which stays
    /// in the field with the keyboard (Encore's); the others run with what is typed gone in first (as before:
    /// [`Self::run_action`]; Encore's File ▸ Save takes it).
    pub(crate) fn run_held_bar_row(
        &mut self,
        ui: &egui::Ui,
        command: crate::menu_model::MenuCommand,
    ) {
        self.typing_held = false;
        self.held_bar_closed = false;
        self.held_press_elsewhere = false;
        if !command.keeps_typing() {
            // The rows that are not an action (a recent project, a workspace, the language…) too, as when a click on
            // the bar committed it.
            self.commit_typing();
            self.run_menu_command(ui, command);
            return;
        }
        let typed = self.pending_text.take();
        let button = match &typed {
            Some(PendingText::ButtonText { menu, button, .. }) => self
                .session
                .project
                .menu(*menu)
                .map(|menu| (menu.buttons.get(*button).cloned(), menu.buttons.len())),
            _ => None,
        };
        self.run_menu_command(ui, command);
        if self.pending_text.is_none() {
            self.pending_text = typed.and_then(|typed| self.still_typed(typed, button));
            self.focus_rename = self.typed_is_shown();
        }
    }

    /// M6.1586: what was typed, after steps were taken back or done again under it: with its item, or with its button (as
    /// it was before the steps, and how many its menu had) at the number that button has now. `None` when the steps took
    /// the item or the button away: the text went into another button, and the name field of the item chosen next took the
    /// keyboard.
    fn still_typed(
        &mut self,
        typed: PendingText,
        was: Option<(Option<disccraft_project::Button>, usize)>,
    ) -> Option<PendingText> {
        match typed {
            PendingText::Name {
                item,
                text,
                mut together,
            } => {
                self.name_of(item)?;
                together.retain(|other| self.name_of(*other).is_some());
                Some(PendingText::Name {
                    item,
                    text,
                    together,
                })
            }
            PendingText::ButtonText { menu, button, text } => {
                let (was, count) = was?;
                let mut was = was?;
                let buttons = &self.session.project.menu(menu)?.buttons;
                // The routes count the buttons, so they change with the numbers.
                let mut is_it = |now: &disccraft_project::Button| {
                    was.routes = now.routes;
                    *now == was
                };
                let now = if buttons.get(button).is_some_and(&mut is_it) {
                    button
                } else if let Some(moved) = buttons.iter().position(is_it) {
                    moved
                } else if buttons.len() == count {
                    // The steps changed the button itself.
                    button
                } else {
                    return None;
                };
                if now != button && self.selection == Selection::Menu(menu) {
                    // The field stays on the button that is typed in.
                    self.selected_buttons.retain(|chosen| *chosen != now);
                    for chosen in &mut self.selected_buttons {
                        if *chosen == button {
                            *chosen = now;
                        }
                    }
                    self.button_label_menu = Some(menu);
                    self.button_label_button = Some(now);
                    self.button_label.clone_from(&text);
                }
                Some(PendingText::ButtonText {
                    menu,
                    button: now,
                    text,
                })
            }
        }
    }

    /// M6.1586: whether what is typed is of what the Properties panel shows, so that its field can have the keyboard.
    pub(crate) fn typed_is_shown(&self) -> bool {
        match &self.pending_text {
            Some(PendingText::Name { item, .. }) => self.selection == *item,
            Some(PendingText::ButtonText { menu, button, .. }) => {
                self.selection == Selection::Menu(*menu)
                    && self.selected_buttons.last() == Some(button)
            }
            None => false,
        }
    }

    /// [`Self::commit_pending_text`], or with `shown` also the text of what the Properties panel shows.
    fn commit_pending(&mut self, shown: bool) {
        let Some(pending) = self.pending_text.take() else {
            return;
        };
        match &pending {
            PendingText::Name {
                item,
                text,
                together,
            } => {
                if self.selection == *item && !shown {
                    self.pending_text = Some(pending);
                    return;
                }
                let current = self.name_of(*item);
                if let Some((kind, id)) = selection_key_of(*item)
                    && current.is_some_and(|name| name.trim() != text.trim())
                {
                    let (command, params) = rename_command(kind, id, text);
                    let _ = self.run_command(command, params);
                    // M6.1270: a name typed in a combined sheet goes to every row chosen with it.
                    for other in together {
                        if let Some((kind, id)) = selection_key_of(*other) {
                            let (command, params) = rename_command(kind, id, text);
                            let _ = self.run_command(command, params);
                        }
                    }
                }
            }
            PendingText::ButtonText { menu, button, text } => {
                if self.selection == Selection::Menu(*menu)
                    && self.selected_buttons.last() == Some(button)
                    && !shown
                {
                    self.pending_text = Some(pending);
                    return;
                }
                let current = self
                    .session
                    .project
                    .menu(*menu)
                    .and_then(|found| found.buttons.get(*button))
                    .map(|found| found.label.clone());
                if current.is_some_and(|label| label != *text) {
                    let _ = self.run_command(
                        "button.setLabel",
                        crate::gui_params::button_label(menu.0, *button, text),
                    );
                }
            }
        }
    }

    pub(crate) fn rename_selection(&mut self, name: &str) {
        let Some((kind, id)) = self.selection_key() else {
            self.status = tl!("Choose an item to rename").to_string();
            return;
        };

        let (command, params) = rename_command(kind, id, name);
        self.run_command(command, params);
    }

    /// 選択中の項目の `project.rename` 用の種別と ID。
    /// 項目を丸ごと削除する（`project.remove`）。リンクは未設定に戻り、取り消しで元に戻せる。
    pub(crate) fn remove_object(&mut self, selection: Selection) {
        if self.ask_before_removing(selection, false) {
            return;
        }
        // M6.1197 / M6.1269: a folder goes with what is in it, as Encore clears one (`project.removeFolder`, undone in
        // one step); not while something outside it uses an asset in it (Encore refuses it all then).
        if let Selection::Folder(folder) = selection {
            let project = &self.session.project;
            if let Some((asset, user)) = project.folder_user(folder) {
                let name = |id: u64| project.folders.get(&id).map(|item| item.name.clone());
                let asset = project
                    .assets
                    .get(&asset)
                    .map(|item| item.name.clone())
                    .unwrap_or_default();
                self.status = tlf!(
                    "Cannot delete {folder}: {user} uses {asset}, which is in it.",
                    folder = name(folder).unwrap_or_default(),
                    user = user,
                    asset = asset
                );
                self.status_of_chosen = Some(self.status.clone());
                return;
            }
            if self
                .run_command(
                    "project.removeFolder",
                    json!({ "folder": folder, "withContents": true }),
                )
                .is_some()
            {
                if self.selection == selection {
                    self.select(Selection::None);
                }
                self.status = tl!("Deleted").to_string();
            }
            return;
        }
        let Some((kind, id)) = selection_key_of(selection) else {
            return;
        };
        // 使用中のアセットは消せない。先に分かりやすい言葉で知らせる。
        if let Selection::Asset(asset) = selection
            && let Some(user) = self.session.project.asset_user(asset)
        {
            self.status = tlf!("Cannot delete: {user} uses this asset.", user = user);
            self.status_of_chosen = Some(self.status.clone());
            return;
        }
        let removed = self.run_command("project.remove", json!({ "kind": kind, "id": id }));
        if removed.is_some() {
            if self.selection == selection {
                self.select(Selection::None);
            }
            self.status = tl!("Deleted").to_string();
        }
    }

    /// M6.1307: what the Delete of `selection` takes: it alone, or with `chosen` every row chosen with it in the Project
    /// panel when it is among them ([`Self::remove_chosen`]).
    fn removal_picks(&self, selection: Selection, chosen: bool) -> Vec<Selection> {
        if !chosen {
            return vec![selection];
        }
        // (A menu's row is its first page's.)
        let row = match selection {
            Selection::Menu(menu) => Selection::Menu(self.session.project.menu_root(menu)),
            other => other,
        };
        let picks = self.project_chosen();
        if picks.len() < 2 || !picks.contains(&row) {
            vec![selection]
        } else {
            picks
        }
    }

    /// M6.1307: after No to the question before timelines are deleted ([`Self::show_removal_prompt`]): what was chosen
    /// goes but the timelines asked about and a folder that holds one, as Encore deleted a menu chosen with two timelines
    /// and kept them.
    pub(crate) fn remove_all_but_timelines(&mut self, pending: &crate::confirm::PendingRemoval) {
        let project = &self.session.project;
        let holds = |folder: u64| {
            pending.timelines.iter().any(|id| {
                project
                    .folder_of(id.0)
                    .is_some_and(|parent| project.folder_is_inside(parent, folder))
            })
        };
        let picks: Vec<Selection> = self
            .removal_picks(pending.selection, pending.chosen)
            .into_iter()
            .filter(|pick| match pick {
                Selection::Timeline(id) => !pending.timelines.contains(id),
                Selection::Folder(folder) => !holds(*folder),
                _ => true,
            })
            .collect();
        self.remove_picks(picks);
    }

    /// M6.1307: whether the Delete of `selection` (with the rows chosen with it when `chosen`) waits on the question Encore
    /// asks before it deletes timelines ([`Self::show_removal_prompt`]): once, for those it takes, with those in a folder
    /// that goes too. (Not once it was answered, and not for a folder that is not deleted.)
    fn ask_before_removing(&mut self, selection: Selection, chosen: bool) -> bool {
        if self.removal_asked {
            return false;
        }
        let picks = self.removal_picks(selection, chosen);
        let project = &self.session.project;
        let mut ask: Vec<TimelineId> = Vec::new();
        for pick in picks {
            match pick {
                Selection::Timeline(id) if project.timeline(id).is_some() => ask.push(id),
                Selection::Folder(folder) if project.folder_user(folder).is_none() => {
                    ask.extend(project.timelines.keys().copied().filter(|id| {
                        project
                            .folder_of(id.0)
                            .is_some_and(|parent| project.folder_is_inside(parent, folder))
                    }));
                }
                _ => {}
            }
        }
        // (Once each: a timeline chosen with the folder it is in.)
        let mut seen = std::collections::BTreeSet::new();
        ask.retain(|id| seen.insert(*id));
        if ask.is_empty() {
            return false;
        }
        self.pending_removal = Some(crate::confirm::PendingRemoval {
            selection,
            chosen,
            timelines: ask,
        });
        true
    }

    /// M6.1269: Delete of `selection` and, when it is among them, of every row chosen with it in the Project panel (Ctrl
    /// or Shift, as in Encore): one step of Edit ▸ Undo, as all a pass does. An asset in use stays, and the status bar
    /// says who uses it.
    pub(crate) fn remove_chosen(&mut self, selection: Selection) {
        if self.ask_before_removing(selection, true) {
            return;
        }
        let picks = self.removal_picks(selection, true);
        if picks.len() < 2 {
            self.remove_object(selection);
            return;
        }
        self.remove_picks(picks);
    }

    /// M6.1269: deletes each of `picks` (one step of Edit ▸ Undo, as all a pass does); the status bar keeps the words of
    /// an asset that stays.
    fn remove_picks(&mut self, picks: Vec<Selection>) {
        let mut refused = None;
        for pick in picks {
            // (Gone with a folder chosen with it.)
            if !selection_there(&self.session.project, pick) {
                continue;
            }
            self.remove_object(pick);
            if let Selection::Asset(asset) = pick
                && self.session.project.assets.contains_key(&asset)
            {
                let _ = refused.get_or_insert_with(|| self.status.clone());
            }
        }
        if let Some(words) = refused {
            self.status_of_chosen = Some(words.clone());
            self.status = words;
        }
    }

    /// M6.1269: moves the Project panel's item or folder `id` into `folder` (to the root with `None`) and, when it is
    /// among them, every row chosen with it. A folder does not go into itself or one inside it, and what is in a folder
    /// that moves goes along in it.
    pub(crate) fn move_chosen_to(&mut self, id: u64, folder: Option<u64>) {
        for item in self.moved_to(id, folder) {
            let _ = self.run_command(
                "project.moveToFolder",
                json!({ "id": item, "folder": folder }),
            );
        }
    }

    /// M6.1509: what [`Self::move_chosen_to`] moves into `folder` (`None`: the project's root) for the row `id`: it, or
    /// the rows chosen with it (M6.1269), but for what is there already, a folder into itself or into one inside it,
    /// and what moves with a folder that moves (M6.1518: a chapter playlist moves too, as in Encore). Nothing: the row
    /// of **Move to Folder ▸** is grey (it ran the command with nothing to move, “Command succeeded”).
    pub(crate) fn moved_to(&self, id: u64, folder: Option<u64>) -> Vec<u64> {
        let chosen: Vec<u64> = self
            .project_chosen()
            .into_iter()
            .filter_map(crate::project_panel::selection_item_id)
            .collect();
        let moving = if chosen.len() > 1 && chosen.contains(&id) {
            chosen
        } else {
            vec![id]
        };
        let project = &self.session.project;
        let folders: Vec<u64> = moving
            .iter()
            .copied()
            .filter(|item| project.folders.contains_key(item))
            .collect();
        moving
            .iter()
            .copied()
            .filter(|item| {
                // What a folder can hold: an item of the project, or a folder.
                let held = project.item_exists(*item) || project.folders.contains_key(item);
                // Into itself, or into a folder inside it.
                let into_itself =
                    folder.is_some_and(|target| project.folder_is_inside(target, *item));
                // Inside another folder that moves.
                let parent = project
                    .folders
                    .get(item)
                    .and_then(|moved| moved.parent)
                    .or_else(|| project.folder_of(*item));
                let carried = parent.is_some_and(|parent| {
                    folders
                        .iter()
                        .any(|other| *other != *item && project.folder_is_inside(parent, *other))
                });
                held && parent != folder && !into_itself && !carried
            })
            .collect()
    }

    pub(crate) fn selection_key(&self) -> Option<(&'static str, u64)> {
        selection_key_of(self.selection)
    }

    /// スライドを足す（デュレーションはスライドショーの設定）。
    pub(crate) fn add_slide(&mut self, slideshow: u64, asset: AssetId) {
        let Some(asset) = self.asset_id_value(&asset) else {
            return;
        };

        self.run_command(
            "slideshow.addSlide",
            crate::gui_params::add_slide(slideshow, asset, None),
        );
    }

    pub(crate) fn remove_slide(&mut self, slideshow: u64, index: usize) {
        self.run_command(
            "slideshow.removeSlide",
            crate::gui_params::remove_slide(slideshow, index),
        );
    }

    /// 再生リストに項目（タイムライン / スライドショー / チャプター再生リスト）を足す。足した項目を選ぶ。
    pub(crate) fn add_playlist_entry(
        &mut self,
        playlist: u64,
        item: disccraft_project::PlaylistItem,
    ) {
        let added = self.run_command(
            "playlist.addItem",
            crate::gui_params::playlist_entry(playlist, item),
        );
        if let Some(index) = added
            .as_ref()
            .and_then(|value| value.get("item"))
            .and_then(Value::as_u64)
            .and_then(|index| usize::try_from(index).ok())
        {
            self.playlist_item_pick = Some((playlist, index));
        }
    }

    pub(crate) fn remove_playlist_item(&mut self, playlist: u64, index: usize) {
        let removed = self.run_command(
            "playlist.removeItem",
            crate::gui_params::remove_playlist_item(playlist, index),
        );
        if removed.is_some() {
            let remaining = self
                .session
                .project
                .playlist(playlist)
                .map_or(0, |list| list.items.len());
            self.playlist_item_pick = (remaining > 0).then(|| (playlist, index.min(remaining - 1)));
        }
    }

    pub(crate) fn move_playlist_item(&mut self, playlist: u64, from: usize, to: usize) {
        let moved = self.run_command(
            "playlist.moveItem",
            json!({ "playlist": playlist, "from": from, "to": to }),
        );
        if moved.is_some() {
            self.playlist_item_pick = Some((playlist, to));
        }
    }

    pub(crate) fn set_slideshow_end_action(&mut self, slideshow: u64, link: &Link) {
        self.run_link_command(
            "slideshow.setEndAction",
            json!({ "slideshow": slideshow }),
            link,
        );
    }

    pub(crate) fn set_playlist_end_action(&mut self, playlist: u64, link: &Link) {
        self.run_link_command(
            "playlist.setEndAction",
            json!({ "playlist": playlist }),
            link,
        );
    }

    pub(crate) fn set_chapter_playlist_end_action(&mut self, playlist: u64, link: &Link) {
        self.run_link_command(
            "chapterplaylist.setEndAction",
            json!({ "chapterPlaylist": playlist }),
            link,
        );
    }

    pub(crate) fn set_default_button(&mut self, menu_id: MenuId, index: usize) {
        let Some(menu) = self.menu_id_value(&menu_id) else {
            return;
        };

        self.run_command(
            "menu.setDefaultButton",
            crate::gui_params::set_default_button(menu, index),
        );
    }

    /// ボタンの位置と大きさを変える（`button.setRect`）。
    /// 失敗時は `Session` が自動でロールバックするので、ドラッグ中の表示だけがずれる。
    pub(crate) fn set_button_rect(&mut self, menu_id: MenuId, index: usize, rect: Rect) {
        let Some(menu) = self.menu_id_value(&menu_id) else {
            return;
        };

        self.run_command(
            "button.setRect",
            crate::gui_params::set_button_rect(menu, index, rect),
        );
    }

    pub(crate) fn set_end_action(&mut self, timeline_id: TimelineId, link: &Link) {
        let Some(timeline) = self.timeline_id_value(&timeline_id) else {
            return;
        };

        self.run_link_command(
            "timeline.setEndAction",
            json!({ "timeline": timeline }),
            link,
        );
    }

    /// メニューのエンドアクション（静止メニューのデュレーションが過ぎたとき、モーションメニューが 1 回流れたとき）。
    pub(crate) fn set_menu_end_action(&mut self, menu_id: MenuId, link: &Link) {
        let Some(menu) = self.menu_id_value(&menu_id) else {
            return;
        };
        self.run_link_command("menu.setEndAction", json!({ "menu": menu }), link);
    }

    /// 静止メニューのデュレーション（秒）。`None` はボタンが押されるまで出したまま（静止）。
    pub(crate) fn set_menu_duration(&mut self, menu_id: MenuId, seconds: Option<u32>) {
        let Some(menu) = self.menu_id_value(&menu_id) else {
            return;
        };
        self.run_command(
            "menu.setDuration",
            crate::gui_params::menu_duration(menu, seconds),
        );
    }

    /// タイムラインのリモートメニュー（再生中にリモコンのメニューボタンを押したときの飛び先）。
    pub(crate) fn set_menu_remote(&mut self, timeline_id: TimelineId, link: &Link) {
        let Some(timeline) = self.timeline_id_value(&timeline_id) else {
            return;
        };

        self.run_link_command(
            "timeline.setMenuRemote",
            json!({ "timeline": timeline }),
            link,
        );
    }

    pub(crate) fn add_button(&mut self, menu_id: MenuId) {
        let Some(menu) = self.menu_id_value(&menu_id) else {
            return;
        };

        self.run_command(
            "menu.addButton",
            json!({ "menu": menu, "label": tl!("Button") }),
        );
    }

    pub(crate) fn set_button_label(&mut self, menu_id: MenuId, index: usize) {
        let Some(menu) = self.menu_id_value(&menu_id) else {
            return;
        };

        self.run_command(
            "button.setLabel",
            crate::gui_params::button_label(menu, index, &self.button_label),
        );
    }

    pub(crate) fn set_button_link(&mut self, menu_id: MenuId, index: usize, link: &Link) {
        let Some(menu) = self.menu_id_value(&menu_id) else {
            return;
        };

        let button = u64::try_from(index).unwrap_or(u64::MAX);

        self.run_link_command(
            "button.setLink",
            json!({ "menu": menu, "button": button }),
            link,
        );
    }

    pub(crate) fn set_background_color(&mut self, menu_id: MenuId) {
        let Some(menu) = self.menu_id_value(&menu_id) else {
            return;
        };

        self.run_command(
            "menu.setBackground",
            crate::gui_params::background_color(menu, rgb_from_f32(self.bg_color)),
        );
    }

    /// 動画の背景（モーションメニュー）。`seconds` はループの長さ（なければ動画の長さ。M6.1145）。
    pub(crate) fn set_background_video(
        &mut self,
        menu_id: MenuId,
        asset: AssetId,
        seconds: Option<u32>,
    ) {
        let mut params = json!({ "menu": menu_id.0, "video": asset.0 });
        if let (Some(seconds), Some(params)) = (seconds, params.as_object_mut()) {
            let _ = params.insert("seconds".to_owned(), json!(seconds));
        }
        self.run_command("menu.setBackground", params);
    }

    pub(crate) fn set_background_image(&mut self, menu_id: MenuId, asset: AssetId) {
        let Some(menu) = self.menu_id_value(&menu_id) else {
            return;
        };

        let Some(asset) = self.asset_id_value(&asset) else {
            return;
        };

        self.run_command(
            "menu.setBackground",
            crate::gui_params::background_image(menu, asset),
        );
    }

    /// A menu made from a PSD without its motion video: the PSD's layers but its bottom one, black in its place, as
    /// Encore leaves it (M6.1278).
    pub(crate) fn set_background_without_video(&mut self, menu_id: MenuId, document: AssetId) {
        let (Some(menu), Some(asset)) =
            (self.menu_id_value(&menu_id), self.asset_id_value(&document))
        else {
            return;
        };
        self.run_command(
            "menu.setBackground",
            crate::gui_params::background_without_video(menu, asset),
        );
    }

    pub(crate) fn set_first_play(&mut self, link: &Link) {
        self.run_link_command("nav.setFirstPlay", json!({}), link);
    }

    pub(crate) fn set_title_remote(&mut self, link: &Link) {
        self.run_link_command("nav.setTitleRemote", json!({}), link);
    }

    pub(crate) fn set_disc_kind(&mut self, kind: DiscKind) {
        match serde_json::to_value(kind) {
            Ok(value) => {
                self.run_command("disc.setKind", json!({ "kind": value }));
            }
            Err(error) => self.status = error.to_string(),
        }
    }

    pub(crate) fn set_disc_standard(&mut self, standard: VideoStandard) {
        match serde_json::to_value(standard) {
            Ok(value) => {
                self.run_command("disc.setStandard", json!({ "standard": value }));
            }
            Err(error) => self.status = error.to_string(),
        }
    }

    pub(crate) fn set_capacity(&mut self, capacity: Capacity) {
        match serde_json::to_value(capacity) {
            Ok(value) => {
                self.run_command("disc.setCapacity", json!({ "capacity": value }));
            }
            Err(error) => self.status = error.to_string(),
        }
    }

    fn asset_id_value(&mut self, id: &AssetId) -> Option<u64> {
        match asset_id_u64(id) {
            Ok(value) => Some(value),
            Err(error) => {
                self.status = error;
                None
            }
        }
    }

    fn timeline_id_value(&mut self, id: &TimelineId) -> Option<u64> {
        match timeline_id_u64(id) {
            Ok(value) => Some(value),
            Err(error) => {
                self.status = error;
                None
            }
        }
    }

    fn menu_id_value(&mut self, id: &MenuId) -> Option<u64> {
        match menu_id_u64(id) {
            Ok(value) => Some(value),
            Err(error) => {
                self.status = error;
                None
            }
        }
    }

    /// [`Self::run_link_command`] for other modules (a link field that has no setter of its own).
    pub(crate) fn run_link_command_pub(&mut self, id: &str, base: Value, link: &Link) -> bool {
        self.run_link_command(id, base, link)
    }

    fn run_link_command(&mut self, id: &str, base: Value, link: &Link) -> bool {
        let Value::Object(map) = base else {
            self.status = tl!("The command parameters are invalid").to_string();
            return false;
        };

        let params = match crate::gui_params::with_target(map, link) {
            Ok(params) => params,
            Err(error) => {
                self.status = error;
                return false;
            }
        };

        let steps = self.session.undo_depth();
        let done = self.run_command(id, params).is_some();
        self.name_link_step(steps, link);
        done
    }

    /// Names the step a link command just added after the place the link goes to (M6.530: Edit ▸ Undo and History
    /// say "Set Link → Making: Chapter 1"). `steps` is how many steps there were before the command.
    pub(crate) fn name_link_step(&mut self, steps: usize, link: &Link) {
        if self.session.undo_depth() > steps {
            let place = crate::menu_editor::link_label(&self.session.project, link);
            self.session.note_last_step(place);
        }
    }
}

/// M6.1269: whether what `selection` names is still in `project` (a row of the Project panel).
fn selection_there(project: &disccraft_project::Project, selection: Selection) -> bool {
    match selection {
        Selection::Asset(id) => project.assets.contains_key(&id),
        Selection::Timeline(id) => project.timeline(id).is_some(),
        Selection::Menu(id) => project.menu(id).is_some(),
        Selection::Slideshow(id) => project.slideshows.contains_key(&id),
        Selection::Playlist(id) => project.playlists.contains_key(&id),
        Selection::ChapterPlaylist(id) => project.chapter_playlists.contains_key(&id),
        Selection::Folder(id) => project.folders.contains_key(&id),
        Selection::None => false,
    }
}

/// 選択の種類と ID（`project.rename` / `project.remove` の kind と id）。
fn selection_key_of(selection: Selection) -> Option<(&'static str, u64)> {
    match selection {
        Selection::Asset(id) => Some(("asset", id.0)),
        Selection::Timeline(id) => Some(("timeline", id.0)),
        Selection::Menu(id) => Some(("menu", id.0)),
        Selection::Slideshow(id) => Some(("slideshow", id)),
        Selection::Playlist(id) => Some(("playlist", id)),
        Selection::ChapterPlaylist(id) => Some(("chapterPlaylist", id)),
        Selection::Folder(id) => Some(("folder", id)),
        Selection::None => None,
    }
}

/// The command and parameters that rename the item of `kind` and `id` (a folder has its own: M6.1197).
fn rename_command(kind: &str, id: u64, name: &str) -> (&'static str, Value) {
    if kind == "folder" {
        let name = name.trim();
        (
            "project.renameFolder",
            json!({ "folder": id, "name": name }),
        )
    } else {
        ("project.rename", crate::gui_params::rename(kind, id, name))
    }
}

/// M6.1578: where the pointer was pressed on this pass, if it was.
fn pressed_at(ctx: &egui::Context) -> Option<egui::Pos2> {
    ctx.input(|input| {
        input
            .pointer
            .any_pressed()
            .then(|| input.pointer.interact_pos())
            .flatten()
    })
}

/// M6.1578: where the pointer was pressed or let go of on this pass, if it was.
fn clicked_at(ctx: &egui::Context) -> Option<egui::Pos2> {
    ctx.input(|input| {
        let pointer = &input.pointer;
        (pointer.any_pressed() || pointer.any_released())
            .then(|| pointer.interact_pos())
            .flatten()
    })
}

fn summarize_result(value: &Value) -> String {
    if let Some(text) = value.as_str() {
        return text.to_string();
    }

    if let Some(message) = value.get("message").and_then(Value::as_str) {
        return message.to_string();
    }

    // M6.992: a chapter in a clip that goes on a Blu-ray as it is, which has no I picture there.
    let text = |name: &str| value.get(name).and_then(Value::as_str);
    if let (Some(time), Some(start)) = (text("timecode"), text("playsFrom")) {
        return tlf!(
            "Chapter at {time}: players start it at {start}, the last I-picture before it (the clip goes on the disc as it is)",
            time = time,
            start = start
        );
    }

    tl!("Command succeeded").to_string()
}

fn value_to_u64(value: Value) -> Result<u64, String> {
    if let Some(number) = value.as_u64() {
        return Ok(number);
    }

    if let Some(text) = value.as_str() {
        return text.parse::<u64>().map_err(|error| error.to_string());
    }

    if let Some(object) = value.as_object() {
        for key in ["id", "value", "raw"] {
            if let Some(inner) = object.get(key) {
                if let Some(number) = inner.as_u64() {
                    return Ok(number);
                }

                if let Some(text) = inner.as_str()
                    && let Ok(number) = text.parse::<u64>()
                {
                    return Ok(number);
                }
            }
        }
    }

    Err(tl!("Cannot convert the ID to a number").to_string())
}

fn asset_id_u64(id: &AssetId) -> Result<u64, String> {
    value_to_u64(serde_json::to_value(id).map_err(|error| error.to_string())?)
}

fn timeline_id_u64(id: &TimelineId) -> Result<u64, String> {
    value_to_u64(serde_json::to_value(id).map_err(|error| error.to_string())?)
}

fn menu_id_u64(id: &MenuId) -> Result<u64, String> {
    value_to_u64(serde_json::to_value(id).map_err(|error| error.to_string())?)
}

/// Converts an RGB byte tuple to a lowercase hex string.
pub(crate) fn rgb_to_hex(rgb: [u8; 3]) -> String {
    let [r, g, b] = rgb;
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// Parses a `#rrggbb` or `rrggbb` string into RGB bytes.
pub(crate) fn hex_to_rgb(hex: &str) -> Option<[u8; 3]> {
    let text = hex.trim();
    let text = text.strip_prefix('#').unwrap_or(text);

    let mut chunks = text.as_bytes().chunks(2);
    let r = parse_hex_pair(chunks.next()?)?;
    let g = parse_hex_pair(chunks.next()?)?;
    let b = parse_hex_pair(chunks.next()?)?;

    if chunks.next().is_some() {
        return None;
    }

    Some([r, g, b])
}

fn parse_hex_pair(chunk: &[u8]) -> Option<u8> {
    if chunk.len() != 2 {
        return None;
    }

    let text = std::str::from_utf8(chunk).ok()?;
    u8::from_str_radix(text, 16).ok()
}

pub(crate) fn rgb_to_f32(rgb: [u8; 3]) -> [f32; 3] {
    let [r, g, b] = rgb;
    [u8_to_f32(r), u8_to_f32(g), u8_to_f32(b)]
}

pub(crate) fn rgb_from_f32(rgb: [f32; 3]) -> [u8; 3] {
    let [r, g, b] = rgb;
    [f32_to_u8(r), f32_to_u8(g), f32_to_u8(b)]
}

fn u8_to_f32(value: u8) -> f32 {
    f32::from(value) / 255.0
}

fn f32_to_u8(value: f32) -> u8 {
    let scaled = (value.clamp(0.0, 1.0) * 255.0).round();
    if !scaled.is_finite() {
        return 0;
    }

    u8::try_from(scaled as i32).unwrap_or(0)
}

/// 開いたプロジェクトでタイムラインビューアに読み込むタイムライン: ファーストプレイがタイムラインならそれ、
/// なければいちばん初めに作ったもの。タイムラインがなければ `None`。
pub(crate) fn preload_timeline(
    project: &disccraft_project::Project,
) -> Option<disccraft_project::TimelineId> {
    let first_play = match &project.settings.first_play {
        disccraft_project::Link::Timeline { id, .. } => Some(*id),
        _ => None,
    };
    first_play
        .filter(|id| project.timeline(*id).is_some())
        .or_else(|| project.timelines.keys().next().copied())
}

#[cfg(test)]
mod preload_tests {
    use super::preload_timeline;
    use disccraft_project::{Link, Project};
    use std::path::Path;

    #[test]
    fn the_first_play_timeline_is_preloaded_else_the_first()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::default();
        assert_eq!(preload_timeline(&project), None);
        let asset = project.add_asset(Path::new("movie.m2v"))?;
        let main = project.add_timeline(asset, Some("本編".to_owned()))?;
        let extra = project.add_timeline(asset, Some("おまけ".to_owned()))?;
        assert_eq!(preload_timeline(&project), Some(main));
        project.settings.first_play = Link::Timeline {
            id: extra,
            chapter: 0,
        };
        assert_eq!(preload_timeline(&project), Some(extra));
        Ok(())
    }
}

#[cfg(test)]
mod dialog_clash_tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::{DiscCraftApp, Selection};
    use crate::actions::Action;
    use disccraft_project::MenuId;
    use serde_json::json;

    fn texts(shape: &egui::Shape, out: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(text) => out.push(text.galley.text().to_owned()),
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| texts(shape, out)),
            _ => {}
        }
    }

    /// M6.598: the app's own dialogs open and stay with no widget id used twice in a pass (debug builds painted
    /// "Second use of widget ID" over them: on the frame a dialog opened, and on every frame in Preferences).
    #[test]
    fn the_dialogs_show_with_no_id_clash() {
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let mut app = DiscCraftApp::new(&ctx);
        app.welcome.open = false;
        let created = app
            .run_command("menu.create", json!({ "name": "Menu" }))
            .unwrap();
        let menu = MenuId(created["menu"].as_u64().unwrap());
        app.run_command(
            "menu.addButton",
            json!({ "menu": menu.0, "label": "Button" }),
        );
        let escape = egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let actions = [
            Action::NewProject,
            Action::NewPlaylist,
            Action::ProjectSettings,
            Action::DiscUserOps,
            Action::CheckProject,
            Action::Preferences,
            Action::About,
            Action::EditQualityPresets,
            Action::EditMenuColorSet,
            Action::SetMenuUserOps,
            Action::SpecifyLink,
            Action::DropShadow,
        ];
        for action in actions {
            app.select(Selection::Menu(menu));
            app.selected_buttons = vec![0];
            let mut painted = Vec::new();
            for pass in 0..4 {
                let events = if pass == 3 {
                    vec![escape.clone()]
                } else {
                    Vec::new()
                };
                let input = egui::RawInput {
                    events,
                    ..Default::default()
                };
                let mut output = ctx.run_ui(input, |ui| {
                    if pass == 0 {
                        app.run_action(ui, action);
                    }
                    app.ui(ui);
                });
                output.textures_delta.clear();
                output
                    .shapes
                    .iter()
                    .for_each(|clipped| texts(&clipped.shape, &mut painted));
            }
            let clashes: Vec<_> = painted
                .iter()
                .filter(|text| text.contains("use of"))
                .collect();
            assert!(clashes.is_empty(), "{action:?}: {clashes:?}");
        }
    }
}

#[cfg(test)]
mod pending_text_tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::{DiscCraftApp, PendingText, Selection};
    use disccraft_project::MenuId;
    use serde_json::json;

    /// M6.593: a name and a button text typed and left by selecting something else are committed to what they were
    /// typed for, once; while that is still selected they wait (the field commits them itself).
    #[test]
    fn typed_text_follows_its_target_when_the_selection_moves() {
        let mut app = DiscCraftApp::new(&egui::Context::default());
        let created = app
            .run_command("menu.create", json!({ "name": "Menu" }))
            .unwrap();
        let menu = MenuId(created["menu"].as_u64().unwrap());
        app.run_command(
            "menu.addButton",
            json!({ "menu": menu.0, "label": "Button" }),
        );
        let label = |app: &DiscCraftApp| {
            app.session.project.menu(menu).unwrap().buttons[0]
                .label
                .clone()
        };

        app.select(Selection::Menu(menu));
        app.selected_buttons = vec![0];
        app.pending_text = Some(PendingText::ButtonText {
            menu,
            button: 0,
            text: "Play".to_owned(),
        });
        app.commit_pending_text();
        assert_eq!(
            label(&app),
            "Button",
            "committed while the button was still selected"
        );
        assert!(app.pending_text.is_some());

        app.selected_buttons.clear();
        app.commit_pending_text();
        assert_eq!(label(&app), "Play");
        assert_eq!(app.pending_text, None);

        app.pending_text = Some(PendingText::Name {
            item: Selection::Menu(menu),
            text: "Main".to_owned(),
            together: Vec::new(),
        });
        app.commit_pending_text();
        assert_eq!(
            app.session.project.menu(menu).unwrap().name,
            "Menu",
            "renamed while still selected"
        );
        app.select(Selection::None);
        app.commit_pending_text();
        assert_eq!(app.session.project.menu(menu).unwrap().name, "Main");
        assert_eq!(app.pending_text, None);
        // One step each, as a commit in the field makes.
        app.undo();
        assert_eq!(app.session.project.menu(menu).unwrap().name, "Menu");
        assert_eq!(label(&app), "Play");
    }
}

#[cfg(test)]
mod blu_ray_format_tests {
    use crate::new_project::NewProjectForm;
    use disccraft_project::{BdCodec, BdVideo, Capacity, DiscKind, VideoStandard};

    fn format(window: &crate::ui_test::Window) -> (DiscKind, BdVideo, BdCodec) {
        let settings = &window.app.session.project.settings;
        (settings.kind, settings.bd_video, settings.bd_codec)
    }

    /// M6.1247: a new Blu-ray from the New Project dialog is Encore's 1080i in H.264 for either TV standard; another
    /// format picked there has the automatic codec, as before (SD stays MPEG-2).
    #[test]
    fn a_new_blu_ray_is_the_dialogs() {
        let mut window = crate::ui_test::Window::new();
        let blu_ray = NewProjectForm {
            kind: DiscKind::BluRay,
            ..NewProjectForm::default()
        };
        window.app.apply_new_project(&blu_ray);
        assert_eq!(
            format(&window),
            (DiscKind::BluRay, BdVideo::Hd1080i59, BdCodec::H264)
        );
        let mut pal = blu_ray.clone();
        pal.standard = VideoStandard::Pal;
        pal.follow_standard(VideoStandard::Ntsc);
        window.app.apply_new_project(&pal);
        assert_eq!(
            format(&window),
            (DiscKind::BluRay, BdVideo::Hd1080i50, BdCodec::H264)
        );
        for picked in [BdVideo::Sd, BdVideo::Hd1080p23] {
            let mut form = blu_ray.clone();
            form.bd_video = picked;
            window.app.apply_new_project(&form);
            assert_eq!(format(&window), (DiscKind::BluRay, picked, BdCodec::Auto));
        }
        window.app.apply_new_project(&NewProjectForm::default());
        assert_eq!(format(&window), (DiscKind::Dvd, BdVideo::Sd, BdCodec::Auto));
    }

    /// M6.1247: Project Settings makes a DVD a Blu-ray in Encore's format of its TV standard (the dialog shows it
    /// before OK), and one Edit ▸ Undo gives the DVD back; a format picked there goes on, SD with the automatic codec;
    /// a Blu-ray made a DVD and a Blu-ray again keeps its own.
    #[test]
    fn project_settings_make_a_dvd_encores_blu_ray() {
        let mut window = crate::ui_test::Window::new();
        for (standard, video) in [
            (VideoStandard::Ntsc, BdVideo::Hd1080i59),
            (VideoStandard::Pal, BdVideo::Hd1080i50),
        ] {
            window.app.apply_new_project(&NewProjectForm {
                standard,
                ..NewProjectForm::default()
            });
            let dvd = window.app.session.project.settings.clone();
            let mut form = NewProjectForm::for_project(None, &dvd);
            assert_eq!((form.bd_video, form.bd_codec()), (video, BdCodec::H264));
            form.kind = DiscKind::BluRay;
            form.fit_capacity();
            window.app.session.begin_undo_group();
            window.app.apply_project_settings(&form);
            window.app.session.end_undo_group();
            assert_eq!(format(&window), (DiscKind::BluRay, video, BdCodec::H264));
            assert_eq!(window.app.session.project.settings.capacity, Capacity::Bd25);
            window.app.undo();
            assert_eq!(window.app.session.project.settings, dvd);

            // SD picked in the dialog.
            form.bd_video = BdVideo::Sd;
            window.app.apply_project_settings(&form);
            assert_eq!(
                format(&window),
                (DiscKind::BluRay, BdVideo::Sd, BdCodec::Auto)
            );

            // A Blu-ray's own format comes back after a DVD.
            let _ = window.run(
                "disc.setBlurayVideo",
                serde_json::json!({ "video": "1080p23.976" }),
            );
            let mut back = NewProjectForm::for_project(None, &window.app.session.project.settings);
            back.kind = DiscKind::Dvd;
            back.fit_capacity();
            window.app.apply_project_settings(&back);
            let mut again = NewProjectForm::for_project(None, &window.app.session.project.settings);
            assert_eq!(again.bd_video, BdVideo::Hd1080p23);
            again.kind = DiscKind::BluRay;
            again.fit_capacity();
            window.app.apply_project_settings(&again);
            assert_eq!(
                format(&window),
                (DiscKind::BluRay, BdVideo::Hd1080p23, BdCodec::Auto)
            );
        }
    }

    /// M6.1644: a DVD made an SD Blu-ray in Project Settings keeps its 4:3 menu as it was, its button where it was
    /// (the menus went onto Encore's HD format first and came back 16:9, the button in the middle three quarters), and
    /// one Edit ▸ Undo gives the DVD back.
    #[test]
    fn project_settings_make_a_dvd_an_sd_blu_ray_with_its_menus_as_they_were() {
        let mut window = crate::ui_test::Window::new();
        window.app.apply_new_project(&NewProjectForm::default());
        let made = window.run("menu.create", serde_json::json!({ "name": "Main" }));
        let menu = made.get("menu").and_then(serde_json::Value::as_u64);
        let rect = serde_json::json!({ "x": 100, "y": 100, "w": 200, "h": 60 });
        let _ = window.run(
            "menu.addButton",
            serde_json::json!({ "menu": menu, "label": "Play", "target": "stop", "rect": rect }),
        );
        let shape = |window: &crate::ui_test::Window| {
            let found = menu.and_then(|id| {
                window
                    .app
                    .session
                    .project
                    .menu(disccraft_project::MenuId(id))
            });
            found.map(|found| {
                let button = found.buttons.first().map(|button| button.rect);
                (
                    found.widescreen,
                    button.and_then(|rect| serde_json::to_value(rect).ok()),
                )
            })
        };
        assert_eq!(shape(&window), Some((false, Some(rect.clone()))));
        let dvd = window.app.session.project.settings.clone();
        let mut form = NewProjectForm::for_project(None, &dvd);
        form.kind = DiscKind::BluRay;
        form.bd_video = BdVideo::Sd;
        form.fit_capacity();
        window.app.session.begin_undo_group();
        window.app.apply_project_settings(&form);
        window.app.session.end_undo_group();
        assert_eq!(
            format(&window),
            (DiscKind::BluRay, BdVideo::Sd, BdCodec::Auto)
        );
        assert_eq!(shape(&window), Some((false, Some(rect.clone()))));
        window.app.undo();
        assert_eq!(window.app.session.project.settings, dvd);
        assert_eq!(shape(&window), Some((false, Some(rect))));
    }
}

#[cfg(test)]
mod refresh_tests {
    use super::DiscCraftApp;

    /// The automatic estimate and check leave nothing to do behind them. They used to run through the editing
    /// path, which marked the project edited again, so each started the other (and the transcode status) on
    /// every frame drawn.
    /// M6.671: after an edit the window is drawn again at once; the estimate, the check and the transcode status
    /// are worked out on a snapshot of the project off its thread (they took a few hundred milliseconds of every
    /// edit's pass), come in a later pass, and are what working them out here gives.
    #[test]
    fn an_edit_is_estimated_and_checked_off_the_windows_thread() {
        let mut window = crate::ui_test::Window::new();
        window.app.wait_refresh = false;
        let _ = window.pass(Vec::new());
        window.app.finish_refresh(true);
        // The job does not end (it is held): the passes after the edit do not wait for it, and it is still there.
        let hold = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        window.app.refresh_hold = Some(std::sync::Arc::clone(&hold));
        let _ = window.run("menu.create", serde_json::json!({}));
        let _ = window.pass(Vec::new());
        let _ = window.pass(Vec::new());
        assert!(
            window.app.refresh_job.is_some(),
            "nothing is being worked out, or the window waited for it"
        );
        assert!(!window.app.usage_dirty && !window.app.check_dirty);
        hold.store(false, std::sync::atomic::Ordering::Release);
        window.app.refresh_hold = None;
        window.app.finish_refresh(true);
        assert!(window.app.refresh_job.is_none());
        let (usage, problems) = (
            format!("{:?}", window.app.usage),
            format!("{:?}", window.app.problems),
        );
        // What the window's own session works out now.
        assert!(window.app.refresh_usage());
        window.app.refresh_check();
        assert_eq!(usage, format!("{:?}", window.app.usage));
        assert_eq!(problems, format!("{:?}", window.app.problems));
        assert!(
            problems.contains("code"),
            "the check found nothing to say: {problems}"
        );
    }

    /// M6.671: a check asked for at once gives up the job running, and what that job was to work out is due again.
    #[test]
    fn a_check_asked_for_gives_up_the_job_running() {
        let mut window = crate::ui_test::Window::new();
        window.app.wait_refresh = false;
        let hold = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        window.app.refresh_hold = Some(std::sync::Arc::clone(&hold));
        let _ = window.run("menu.create", serde_json::json!({}));
        let _ = window.pass(Vec::new());
        assert!(window.app.refresh_job.is_some());
        window.app.refresh_check();
        hold.store(false, std::sync::atomic::Ordering::Release);
        assert!(window.app.refresh_job.is_none());
        assert!(
            window.app.usage_dirty,
            "the estimate the job was to make is due again"
        );
        assert!(!window.app.check_dirty);
    }

    /// M6.1403: the status bar's words of a delete refused (an asset in use) go once another item is chosen: they stayed
    /// under every item chosen after it. Words of something else stay.
    #[test]
    fn a_refused_delete_is_said_of_its_own_item() {
        use super::Selection;
        let mut window = crate::ui_test::Window::new();
        let timeline = window.timeline_with_video();
        let asset = window
            .app
            .session
            .project
            .timeline(disccraft_project::TimelineId(timeline))
            .map(|found| found.video)
            .unwrap_or(disccraft_project::AssetId(0));
        window.app.select(Selection::Asset(asset));
        window.app.remove_object(Selection::Asset(asset));
        assert!(
            window.app.session.project.assets.contains_key(&asset),
            "the asset stays"
        );
        let refused = window.app.status.clone();
        assert!(!refused.is_empty());
        let _ = window.pass(Vec::new());
        assert_eq!(window.app.status, refused, "said while it is chosen");
        window
            .app
            .select(Selection::Timeline(disccraft_project::TimelineId(timeline)));
        assert_eq!(window.app.status, "", "it went with its item");
        // Other words stay when the choice changes.
        window.app.status = "Saved".to_owned();
        window.app.select(Selection::Asset(asset));
        assert_eq!(window.app.status, "Saved");
    }

    /// M6.1376: Check Project and Refresh Usage are worked out off the window's thread, as after an edit: the window does
    /// not wait for them (in a project of 2,000 clips the check held it almost four seconds), and the status bar says
    /// so when they come.
    #[test]
    fn a_check_asked_for_does_not_hold_the_window() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let mut window = crate::ui_test::Window::new();
        window.app.wait_refresh = false;
        let _ = window.run("menu.create", serde_json::json!({}));
        let _ = window.pass(Vec::new());
        window.app.finish_refresh(true);
        let ctx = window.ctx.clone();
        for usage in [false, true] {
            let hold = std::sync::Arc::new(AtomicBool::new(true));
            window.app.refresh_hold = Some(std::sync::Arc::clone(&hold));
            window.app.status.clear();
            window.app.problems.clear();
            match usage {
                true => window.app.update_usage(&ctx),
                false => window.app.check_project(&ctx),
            }
            let _ = window.pass(Vec::new());
            let want = window.app.refresh_job.as_ref().map(|job| job.want.clone());
            assert!(
                want.is_some_and(|want| want.usage == usage && want.check != usage),
                "worked out on the window's thread"
            );
            assert_eq!(window.app.status, "", "said before it came");
            hold.store(false, Ordering::Release);
            window.app.refresh_hold = None;
            window.app.finish_refresh(true);
            let said = match usage {
                true => crate::i18n::tl!("Usage updated"),
                false => crate::i18n::tl!("Check updated"),
            };
            assert_eq!(window.app.status, said);
            assert!(!window.app.check_asked && !window.app.usage_asked);
        }
        assert!(
            format!("{:?}", window.app.problems).contains("code") || window.app.usage.is_some()
        );
    }

    #[test]
    fn the_automatic_estimate_and_check_do_not_start_each_other() {
        let mut app = DiscCraftApp::new(&egui::Context::default());
        app.usage_dirty = true;
        app.check_dirty = true;
        app.transcode_dirty = false;
        assert!(app.refresh_usage());
        app.refresh_check();
        assert!(!app.usage_dirty, "the check asked for the estimate again");
        assert!(!app.check_dirty, "the estimate asked for the check again");
        assert!(
            !app.transcode_dirty,
            "the transcode status was asked for again"
        );
    }

    /// M6.503: a build that fails says so in a dialog (the error kept until OK); one that was stopped does not.
    #[test]
    fn a_failed_build_opens_the_failure_dialog() {
        let mut app = DiscCraftApp::new(&egui::Context::default());
        let error = "mux error: invalid input: mux rate exceeded at 7302.428 s".to_owned();
        app.handle_build_result(Err(error.clone()));
        assert_eq!(app.build_failure.as_deref(), Some(error.as_str()));
        assert_eq!(app.status, error);

        let mut app = DiscCraftApp::new(&egui::Context::default());
        app.handle_build_result(Err("the transcode was stopped".to_owned()));
        assert_eq!(app.build_failure, None);
    }
}

/// With `DISCCRAFT_FPS_LOG` set, the passes of each second go to the log ("passes 30/s"): to see how playback keeps up
/// (several windows each wait for the display's refresh). Nothing without it.
fn frame_rate_log() {
    use std::sync::Mutex;
    use std::time::Instant;
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    static COUNT: Mutex<Option<(Instant, u32)>> = Mutex::new(None);
    if !*ON.get_or_init(|| std::env::var_os("DISCCRAFT_FPS_LOG").is_some()) {
        return;
    }
    let Ok(mut count) = COUNT.lock() else {
        return;
    };
    let now = Instant::now();
    let (start, passes) = count.get_or_insert((now, 0));
    *passes += 1;
    if now.duration_since(*start).as_secs_f32() >= 1.0 {
        let frames = SHOWN_FRAMES.swap(0, std::sync::atomic::Ordering::Relaxed);
        crate::help::log(&format!("passes {passes}/s, preview frames {frames}/s"));
        *count = Some((now, 0));
    }
}

/// The Project Preview's pictures taken from its player since the last line of [`frame_rate_log`].
static SHOWN_FRAMES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// One more picture shown by the Project Preview (counted for [`frame_rate_log`]).
pub(crate) fn count_shown_frame() {
    let _ = SHOWN_FRAMES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

#[cfg(test)]
mod new_timeline_tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::Selection;
    use crate::workspace::Panel;
    use disccraft_project::{AssetId, TimelineId};
    use serde_json::json;

    /// A second of mono silence at 48 kHz, as a WAV file at `path`.
    fn silence(path: &std::path::Path) {
        let samples: u32 = 48_000;
        let mut bytes = b"RIFF".to_vec();
        bytes.extend((36 + samples * 2).to_le_bytes());
        bytes.extend(b"WAVEfmt ");
        bytes.extend(16_u32.to_le_bytes());
        bytes.extend([1, 0, 1, 0]);
        bytes.extend(48_000_u32.to_le_bytes());
        bytes.extend(96_000_u32.to_le_bytes());
        bytes.extend([2, 0, 16, 0]);
        bytes.extend(b"data");
        bytes.extend((samples * 2).to_le_bytes());
        bytes.resize(bytes.len() + (samples * 2) as usize, 0);
        std::fs::write(path, bytes).unwrap();
    }

    /// The timeline made last.
    fn newest(window: &crate::ui_test::Window) -> TimelineId {
        *window.app.session.project.timelines.keys().last().unwrap()
    }

    /// M6.1416: New Timeline (Ctrl+T) of a file still being opened on a thread of its own (just imported; here opened as
    /// slowly as a long file on a network drive) does not wait for it on the window's thread: the status bar says it is being
    /// read, and an edit asked for meanwhile waits behind it. Once the file is open the timeline is made and opened as it
    /// would have been at once, before that edit, and one Edit ▸ Undo takes it away. (The window waited for the opening, and
    /// as long again to read the file's streams: 2 to 5 seconds for a 30-minute MPEG-2 transport stream.)
    #[test]
    fn a_timeline_of_a_file_still_opened_is_made_once_it_is_open() {
        /// Longer than the window's passes below take on a busy machine; ended by the test.
        const OPENED_SLOWLY: std::time::Duration = std::time::Duration::from_secs(30);
        let dir = disccraft_test_support::TempDir::new("ui-new-timeline-opening").unwrap();
        let mark = "Opened slowly";
        let song = dir.join(format!("{mark}.wav"));
        silence(&song);
        let mut window = crate::ui_test::Window::new();
        window.app.wait_reads = false;
        let asset = window.app.session.project.add_asset(&song).unwrap();
        disccraft_transcode::slow_opens_for_tests(mark, OPENED_SLOWLY);
        window.app.select(Selection::Asset(asset));
        window.app.show_panel(Panel::Project);
        window.app.active_panel = Some(Panel::Project);
        let _ = window.settle();
        let _ = window.press(egui::Key::T, egui::Modifiers::COMMAND);
        assert!(window.app.session.project.timelines.is_empty());
        assert_eq!(
            window.app.status,
            crate::put_off::reading_words(std::slice::from_ref(&song))
        );
        let _ = window.settle();
        assert!(window.app.session.project.timelines.is_empty());
        assert!(disccraft_transcode::warming(&song));
        // An edit meanwhile (from the window's menus) waits behind it.
        let renamed = {
            let _no_wait = disccraft_build::NoWait::begin(true);
            window
                .app
                .run_command_for("disc.setName", json!({ "name": "Meanwhile" }))
        };
        assert_eq!(renamed, Err(disccraft_engine::STILL_READING.to_owned()));

        disccraft_transcode::slow_opens_for_tests(mark, std::time::Duration::ZERO);
        let began = std::time::Instant::now();
        while !window.app.put_off.is_empty() {
            assert!(began.elapsed() < disccraft_test_support::LONGEST_WAIT);
            let _ = window.pass(Vec::new());
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let _ = window.settle();
        let made = newest(&window);
        assert_eq!(window.app.viewer_timeline(), Some(made));
        assert!(window.app.panel_front(Panel::TimelineViewer));
        assert_eq!(window.app.project_chosen(), [Selection::Asset(asset)]);
        let sound = window.app.session.project.timeline(made);
        assert_eq!(
            sound.and_then(|timeline| timeline.audio.first().map(|track| track.asset)),
            Some(asset)
        );
        assert_eq!(window.app.session.project.settings.name, "Meanwhile");
        let undo = window.app.session.undo_labels().len();
        assert_eq!(undo, 2, "{:?}", window.app.session.undo_labels());
        // The edit asked for meanwhile, then the timeline: one Edit ▸ Undo each.
        window.app.session.undo().unwrap();
        assert!(!window.app.session.project.timelines.is_empty());
        window.app.session.undo().unwrap();
        assert!(window.app.session.project.timelines.is_empty());
    }

    /// M6.1422: File ▸ Import ▸ Timeline… of a file still to be opened (here opened as slowly as a long file on a network
    /// drive) does not hold the window while it is opened: nothing is made meanwhile, the status bar says it is being read,
    /// and an edit asked for meanwhile waits behind it. Once it is open the asset and the timeline are made and the timeline
    /// opened as they would have been at once, before that edit, and one Edit ▸ Undo takes both away. (The window waited for
    /// the opening: 1.2 to 1.7 seconds for a 30-minute MPEG-2 transport stream.)
    #[test]
    fn a_timeline_imported_of_a_file_still_opened_is_made_once_it_is_open() {
        /// Longer than the window's passes below take on a busy machine; ended by the test.
        const OPENED_SLOWLY: std::time::Duration = std::time::Duration::from_secs(30);
        let dir = disccraft_test_support::TempDir::new("ui-import-timeline-opening").unwrap();
        let mark = "Imported slowly";
        let song = dir.join(format!("{mark}.wav"));
        silence(&song);
        let mut window = crate::ui_test::Window::new();
        window.app.wait_reads = false;
        let _ = window.settle();
        disccraft_transcode::slow_opens_for_tests(mark, OPENED_SLOWLY);
        window
            .app
            .import_timeline_paths_for(std::slice::from_ref(&song), None);
        let project = |window: &crate::ui_test::Window| {
            let project = &window.app.session.project;
            (project.assets.len(), project.timelines.len())
        };
        assert_eq!(project(&window), (0, 0));
        assert_eq!(
            window.app.status,
            crate::put_off::reading_words(std::slice::from_ref(&song))
        );
        let _ = window.settle();
        assert_eq!(project(&window), (0, 0));
        assert!(disccraft_transcode::warming(&song));
        // An edit meanwhile (from the window's menus) waits behind it.
        let renamed = {
            let _no_wait = disccraft_build::NoWait::begin(true);
            window
                .app
                .run_command_for("disc.setName", json!({ "name": "Meanwhile" }))
        };
        assert_eq!(renamed, Err(disccraft_engine::STILL_READING.to_owned()));

        disccraft_transcode::slow_opens_for_tests(mark, std::time::Duration::ZERO);
        let began = std::time::Instant::now();
        while !window.app.put_off.is_empty() {
            assert!(began.elapsed() < disccraft_test_support::LONGEST_WAIT);
            let _ = window.pass(Vec::new());
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let _ = window.settle();
        assert_eq!(project(&window), (1, 1));
        let made = newest(&window);
        assert_eq!(window.app.viewer_timeline(), Some(made));
        assert_eq!(window.app.session.project.settings.name, "Meanwhile");
        let undo = window.app.session.undo_labels().len();
        assert_eq!(undo, 2, "{:?}", window.app.session.undo_labels());
        // The edit asked for meanwhile, then the asset and its timeline together.
        window.app.session.undo().unwrap();
        assert_eq!(project(&window), (1, 1));
        window.app.session.undo().unwrap();
        assert_eq!(project(&window), (0, 0));
    }

    /// M6.1413, as Encore's (docs/encore-behavior.md 9.105): Timeline ▸ New Timeline (Ctrl+T) of the asset chosen in the
    /// Project panel opens the timeline in the Timeline Viewer, with the Monitor in front showing it; the keyboard and
    /// Properties go to it, and the Project panel keeps the asset chosen. File ▸ Import ▸ Timeline… opens its timeline in the
    /// Timeline Viewer and the Monitor too, but what is chosen, Properties and the keyboard stay where they were (also with a
    /// timeline chosen). Choosing something ends both. (The timeline made of an asset stayed in the Project panel only.)
    #[test]
    fn a_timeline_made_of_a_chosen_asset_opens_as_encores() {
        let dir = disccraft_test_support::TempDir::new("ui-new-timeline-opens").unwrap();
        let (song, other, third) = (
            dir.join("song.wav"),
            dir.join("other.wav"),
            dir.join("third.wav"),
        );
        for path in [&song, &other, &third] {
            silence(path);
        }
        let mut window = crate::ui_test::Window::new();
        let asset = window.run("asset.import", json!({ "path": &song }))["asset"]
            .as_u64()
            .map(AssetId)
            .unwrap();
        window.app.select(Selection::Asset(asset));
        window.app.show_panel(Panel::Project);
        window.app.active_panel = Some(Panel::Project);
        let _ = window.settle();

        // New Timeline of the chosen asset.
        let _ = window.press(egui::Key::T, egui::Modifiers::COMMAND);
        let _ = window.settle();
        let made = newest(&window);
        assert_eq!(
            window.app.selection,
            Selection::Timeline(made),
            "Properties"
        );
        assert_eq!(window.app.project_chosen(), [Selection::Asset(asset)]);
        assert_eq!(window.app.viewer_timeline(), Some(made));
        assert!(window.app.panel_front(Panel::TimelineViewer));
        assert!(window.app.panel_front(Panel::Monitor));
        assert_eq!(window.app.active_panel, Some(Panel::TimelineViewer));
        assert!(
            window.app.keyboard_soon.is_none(),
            "the keyboard went there"
        );
        // New Timeline again is of the asset the Project panel has chosen (its own New ▸ Timeline too).
        assert_eq!(window.app.project_selection(), Selection::Asset(asset));
        let _ = window.press(egui::Key::T, egui::Modifiers::COMMAND);
        let _ = window.settle();
        let again = newest(&window);
        assert_ne!(again, made);
        let sound = |id| {
            let timeline = window.app.session.project.timeline(id);
            timeline.and_then(|timeline| timeline.audio.first().map(|track| track.asset))
        };
        assert_eq!(sound(again), Some(asset));
        assert_eq!(window.app.project_chosen(), [Selection::Asset(asset)]);
        // Choosing something ends it.
        window.app.select(Selection::Asset(asset));
        assert_eq!(window.app.project_kept, None);

        // Import ▸ Timeline…: opened, nothing else changes.
        window.app.active_panel = Some(Panel::Project);
        window
            .app
            .import_timeline_paths(std::slice::from_ref(&other));
        let _ = window.settle();
        let imported = newest(&window);
        assert_ne!(imported, made);
        assert_eq!(window.app.selection, Selection::Asset(asset));
        assert_eq!(window.app.viewer_timeline(), Some(imported));
        assert!(window.app.panel_front(Panel::TimelineViewer));
        assert!(window.app.panel_front(Panel::Monitor));
        assert_eq!(window.app.active_panel, Some(Panel::Project));
        // With a timeline chosen, too: it stays chosen while the viewer shows the one imported.
        window.app.select(Selection::Timeline(made));
        window
            .app
            .import_timeline_paths(std::slice::from_ref(&third));
        let _ = window.settle();
        let third_made = newest(&window);
        assert_eq!(window.app.selection, Selection::Timeline(made));
        assert_eq!(window.app.viewer_timeline(), Some(third_made));
        window.app.select(Selection::Asset(asset));
        assert_eq!(window.app.opened_unchosen, None);
    }

    /// M6.1562, as Encore's (docs/encore-behavior.md 9.136): New ▸ Slideshow (Ctrl+G) with pictures and a sound chosen in
    /// the Project panel makes a slideshow of them, the pictures in the order of their names (not the order they were
    /// chosen in) and the sound as its audio, named after the first picture; it opens in the Slideshow Viewer, with the
    /// Monitor in front, the keyboard and Properties at it, and the Project panel keeps the assets chosen. One Edit ▸ Undo
    /// takes it away. With nothing chosen, the empty "Untitled Slideshow" opens the same way and nothing is chosen in the
    /// Project panel. (It was always empty, chosen in the Project panel, and not opened.)
    #[test]
    fn a_slideshow_is_made_of_the_chosen_pictures_and_opened() {
        let dir = disccraft_test_support::TempDir::new("ui-new-slideshow-of-chosen").unwrap();
        let picture = disccraft_test_support::pictures::stored_png(64, 48, [200, 80, 20]);
        let (late, early, song) = (
            dir.join("p003.png"),
            dir.join("p001.png"),
            dir.join("a.wav"),
        );
        for path in [&late, &early] {
            std::fs::write(path, &picture).unwrap();
        }
        silence(&song);
        let mut window = crate::ui_test::Window::new();
        window.app.language = crate::i18n::Language::En;
        let mut import = |path: &std::path::Path| {
            window.run("asset.import", json!({ "path": path }))["asset"]
                .as_u64()
                .map(AssetId)
                .unwrap()
        };
        let (late, early, song) = (import(&late), import(&early), import(&song));
        let picks = vec![
            Selection::Asset(late),
            Selection::Asset(song),
            Selection::Asset(early),
        ];
        window.app.select(Selection::Asset(late));
        window.app.project_picks = picks.clone();
        window.app.show_panel(Panel::Project);
        window.app.active_panel = Some(Panel::Project);
        let _ = window.settle();
        let shows = |window: &crate::ui_test::Window| window.app.session.project.slideshows.len();
        let before = shows(&window);

        let _ = window.press(egui::Key::G, egui::Modifiers::COMMAND);
        let _ = window.settle();
        assert_eq!(shows(&window), before + 1);
        let (&made, show) = window
            .app
            .session
            .project
            .slideshows
            .last_key_value()
            .unwrap();
        assert_eq!(show.name, "p001");
        let slides: Vec<AssetId> = show.slides.iter().map(|slide| slide.asset).collect();
        assert_eq!(slides, [early, late]);
        assert_eq!(show.audio_list(), [song]);
        assert_eq!(
            window.app.selection,
            Selection::Slideshow(made),
            "Properties"
        );
        assert_eq!(window.app.project_chosen(), picks);
        assert_eq!(window.app.viewer_slideshow(), Some(made));
        assert!(window.app.panel_front(Panel::SlideshowViewer));
        assert!(window.app.panel_front(Panel::Monitor));
        assert_eq!(window.app.active_panel, Some(Panel::SlideshowViewer));
        assert!(
            window.app.keyboard_soon.is_none(),
            "the keyboard went there"
        );
        window.app.undo();
        let _ = window.settle();
        assert_eq!(shows(&window), before);

        // Nothing chosen: the empty "Untitled Slideshow", opened, and still nothing chosen in the Project panel.
        window.app.select(Selection::None);
        window.app.active_panel = Some(Panel::Project);
        let _ = window.settle();
        let _ = window.press(egui::Key::G, egui::Modifiers::COMMAND);
        let _ = window.settle();
        let (&empty, show) = window
            .app
            .session
            .project
            .slideshows
            .last_key_value()
            .unwrap();
        assert!(show.name.starts_with("Untitled Slideshow"), "{}", show.name);
        assert!(show.slides.is_empty() && show.audio_list().is_empty());
        assert_eq!(window.app.selection, Selection::Slideshow(empty));
        assert!(window.app.project_chosen().is_empty());
        assert_eq!(window.app.viewer_slideshow(), Some(empty));
        assert_eq!(window.app.active_panel, Some(Panel::SlideshowViewer));
    }
}

#[cfg(test)]
mod closed_media_tests {
    #![allow(clippy::unwrap_used)]

    use serde_json::json;
    use std::path::Path;

    /// Whether the media file `path` is open, or opens within the longest wait. Let go meanwhile, it is opened again: only
    /// the last few files stay open, and the tests that run beside this one open theirs (M6.1472: in a run of all of them
    /// it was let go before it was asked about, and this waited for the whole of the longest wait).
    fn opened(path: &Path) -> bool {
        let began = std::time::Instant::now();
        while !disccraft_transcode::media_open(path)
            && began.elapsed() < disccraft_test_support::LONGEST_WAIT
        {
            disccraft_transcode::warm(path);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        disccraft_transcode::media_open(path)
    }

    /// M6.1427: File ▸ New ▸ Project (and Close Project) and a project opened in place of another close the media files the
    /// project before kept open. They stayed open until DiscCraft quit: on Windows the folder they were in could not be
    /// moved or renamed in Explorer, nor their drive ejected.
    #[test]
    fn a_project_closed_closes_its_media_files() {
        let dir = disccraft_test_support::TempDir::new("ui-closed-media").unwrap();
        let (first, second) = (dir.join("first.png"), dir.join("second.png"));
        let picture = disccraft_test_support::pictures::stored_png(64, 48, [200, 80, 20]);
        for path in [&first, &second] {
            std::fs::write(path, &picture).unwrap();
        }
        let mut window = crate::ui_test::Window::new();
        let _ = window.run("asset.import", json!({ "path": &first }));
        disccraft_transcode::warm(&first);
        assert!(opened(&first));
        window.app.new_project();
        assert!(!disccraft_transcode::media_open(&first));

        // A saved project of the first file, opened in place of one of the second.
        let saved = dir.join("First.dcproj");
        let mut other = disccraft_engine::Session::new();
        let _ = other
            .execute("asset.import", &json!({ "path": &first }))
            .unwrap();
        let _ = other.save(Some(&saved)).unwrap();
        let _ = window.run("asset.import", json!({ "path": &second }));
        disccraft_transcode::warm(&second);
        assert!(opened(&second));
        window.app.open_path(&saved).unwrap();
        assert!(!disccraft_transcode::media_open(&second));
    }
}
