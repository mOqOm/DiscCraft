//! プロジェクトプレビュー（Encore の ファイル ▸ プレビュー）。ビルドせずに、プロジェクトのディスクを別の窓で
//! 試す: ナビゲーションはビルドが書くのと同じモデル（`disccraft_dvd::preview_model`）を VM で動かし、メニューは
//! プロジェクトから描いてハイライトを重ね、タイトルは素材から映像と音つきで再生する（[`crate::preview_playback`]）。
//!
//! 窓の下の操作バーは Encore と同じ並び: 拡大率、オーディオと字幕、今の項目（名前、ボタンかチャプター、
//! 静止画か再生の時刻）、タイトル / メニュー、十字キーと決定、前のチャプター・停止・一時停止・再生・次のチャプター・
//! チャプター番号、そして「ここで終了」（見ている項目を開いて終わる）と「終了して戻る」（開く前の選択に戻る）。
//!
//! M6.514: 見た目も Encore のプレビューに近づけた: 初めは 100 %（実寸で真ん中）、拡大率は画面の絵の下、今の項目は
//! アイコン付きの 3 行の明るめの箱、タイトル / メニューは絵のボタン、十字キーは丸い 1 つの部品。絵は Craft のアイコンと
//! DiscCraft の描いた形で、Encore の絵柄は写さない（AGENTS.md ルール 2）。

use crate::DiscCraftApp;
use crate::app::Selection;
use crate::i18n::{tl, tlf};
use crate::icons::{self, Icon};
use crate::monitor::{MonitorZoom, RemoteKey, parse_preview_state};
use crate::playback::{Ended, LEFT_BEHIND, MOST_READY, PREPARE_LEAST, READY_AHEAD, sound_follows};
use crate::preview_playback::{TitleKind, title_kind};
use crate::widgets::CraftMenuRows as _;
use crate::widgets::CraftTips as _;
use crate::widgets::CraftWidgets as _;
use craft_theme::ColorToken;
use disccraft_project::UserOp;

use egui::{Context, Ui, ViewportBuilder, ViewportId};
use serde_json::{Value, json};

/// How far in the output button stands, over the magnification list (Encore's place).
const OUTPUT_INDENT: f32 = 27.0;
/// The size of the icons of the bar's sound and subtitle lists.
const READOUT_ICON: egui::Vec2 = egui::vec2(16.0, 16.0);
/// The rounding of the readout's box (where it plays, the chapter, the time).
const READOUT_RADIUS: u8 = 6;
/// The room inside the readout's box.
const READOUT_PADDING: egui::Margin = egui::Margin::symmetric(8, 4);
/// The size of an icon before a readout's line.
const READOUT_ROW_ICON: egui::Vec2 = egui::vec2(13.0, 13.0);
/// The size of a transport button (Play, Stop…).
const TRANSPORT_BUTTON: egui::Vec2 = egui::vec2(26.0, 22.0);
/// The size of the Stop button's square.
const STOP_MARK: egui::Vec2 = egui::vec2(9.0, 9.0);
/// The rounding of that square.
const STOP_RADIUS: f32 = 1.0;
/// The side of the remote's arrow pad.
const ARROW_PAD: f32 = 62.0;

/// The room between the groups of the bar under the picture.
const BAR_GAP: f32 = 6.0;
/// The room between the rows of the bar's columns of buttons.
const BAR_ROW_GAP: f32 = 2.0;
/// The room between the lines of the readout (where it plays, the chapter, the time).
const READOUT_ROW_GAP: f32 = 1.0;
/// The room between an icon of the readout and its words.
const READOUT_GAP: f32 = 5.0;

/// 開いているプロジェクトプレビュー。
#[derive(Clone)]
pub(crate) struct ProjectPreview {
    /// 開く前の選択（「終了して戻る」で戻る）。
    return_to: Selection,
    /// チャプター番号の欄。
    chapter_text: String,
    /// 映像の拡大率。
    pub(crate) zoom: MonitorZoom,
    /// M6.571: the display (from 1, as the system lists them) the picture fills, in a window of its own without a
    /// frame; the preview's window then holds the bar alone. `None`: the picture is in the preview's window.
    fullscreen: Option<u32>,
    /// M6.1142: the bar over a picture that fills the bar's own display.
    rest: BarRest,
    /// M6.1168: what is left off the disc, as the status bar says it when the preview opens.
    left_off: Option<String>,
    /// M6.1673: the build's cache it plays the rendered motion menus and the titles' converted video from.
    cache: std::sync::Arc<PreviewCache>,
}

/// M6.1673: the build's cache that a project preview reads (the motion menus rendered there, the titles' video converted
/// there for the disc), whose files are closed when the preview closes: its window closed, or another project took the
/// place of its own. DiscCraft kept them open until it quit, also after File ▸ New, and the cache's folder (and, of a
/// project not saved yet, the disc's folder it is in) could not be renamed, moved or deleted on Windows, nor its drive
/// taken out.
#[derive(Debug, Default)]
struct PreviewCache(Option<std::path::PathBuf>);

impl Drop for PreviewCache {
    fn drop(&mut self) {
        if let Some(cache) = &self.0 {
            disccraft_build::close_media_in(cache);
        }
    }
}

/// How long the bar stays over a picture that fills its display, in seconds, while nothing is touched (M6.1142).
const BAR_REST: f64 = 3.0;
/// How far the pointer goes to be moving, in points (a window shown or hidden under it tells where it is again).
const POINTER_STIR: f32 = 1.0;
/// How far the bar's window lies over the picture's display to be over it, in pixels.
const BAR_OVER: i64 = 8;

/// M6.1142: when the bar hides. Full screen on the display the bar is on, the bar's window lies over the picture: it
/// goes after [`BAR_REST`] without the pointer moving or a key, and comes back with either. It stays while the pointer
/// is on it or one of its lists is open, and always when it is beside the picture (on another display, or in the
/// preview's window).
#[derive(Clone, Debug, Default, PartialEq)]
struct BarRest {
    /// When something was last touched (the main window's time).
    touched: Option<f64>,
    /// The bar is hidden.
    hidden: bool,
    /// The bar's window lies over the picture.
    over: bool,
    /// The pointer is on the bar, or one of its lists is open.
    in_use: bool,
    /// The pointer moved or a key was pressed since the last pass.
    stirred: bool,
    /// Where the pointer was last in the bar's window, and in the picture's.
    pointer: [Option<egui::Pos2>; 2],
}

impl BarRest {
    /// At `now`, after a pass of the windows: whether the bar is to be seen, and the seconds until it hides.
    fn step(&mut self, now: f64) -> (bool, Option<f64>) {
        let stirred = std::mem::take(&mut self.stirred);
        if !self.over || self.in_use || stirred || self.touched.is_none() {
            self.touched = Some(now);
            self.hidden = false;
        }
        if !self.over {
            return (true, None);
        }
        let left = self.touched.map_or(0.0, |at| at + BAR_REST - now);
        self.hidden = self.hidden || left <= 0.0;
        (!self.hidden, (!self.hidden).then_some(left))
    }

    /// Takes what came into one of the two windows (0 the bar's, 1 the picture's) this pass.
    fn watch(&mut self, ctx: &Context, window: usize) {
        use egui::Event;
        let Some(last) = self.pointer.get_mut(window) else {
            return;
        };
        self.stirred |= ctx.input(|input| {
            let at = input.pointer.latest_pos();
            let moved = at
                .zip(*last)
                .is_some_and(|(at, last)| at.distance(last) > POINTER_STIR);
            if at.is_some() && (moved || last.is_none()) {
                *last = at;
            }
            moved
                || input.events.iter().any(|event| {
                    matches!(
                        event,
                        Event::Key { pressed: true, .. }
                            | Event::Text(_)
                            | Event::PointerButton { .. }
                            | Event::MouseWheel { .. }
                            | Event::Touch { .. }
                    )
                })
        });
    }
}

/// Whether a window whose inside is at `window` (points, `scale` pixels each) lies over `display`.
fn lies_over(window: egui::Rect, scale: f32, display: disccraft_platform::Display) -> bool {
    // `as` saturates.
    let pixels = |points: f32| (points * scale).round() as i64;
    let (x, y) = (i64::from(display.x), i64::from(display.y));
    let across =
        pixels(window.right()).min(x + i64::from(display.width)) - pixels(window.left()).max(x);
    let down =
        pixels(window.bottom()).min(y + i64::from(display.height)) - pixels(window.top()).max(y);
    across > BAR_OVER && down > BAR_OVER
}

impl ProjectPreview {
    /// Where the picture is shown: full screen on `display` (from 1), or in the window (`None`).
    pub(crate) fn set_fullscreen(&mut self, display: Option<u32>) {
        self.fullscreen = display;
    }

    /// The display the picture fills (from 1), `None` in the preview's window.
    #[cfg(test)]
    pub(crate) fn fullscreen(&self) -> Option<u32> {
        self.fullscreen
    }
}

/// プレビューの終わり方。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Exit {
    /// ここで終了: 見ているメニュー / タイムライン（その時刻）を開いて終わる。
    Here,
    /// 終了して戻る: 開く前の選択に戻って終わる（窓の × も同じ）。
    Return,
}

/// 再生中のタイトルに重ねる Blu-ray のポップアップメニューの絵: メニューを黒の上と白の上に 1 回ずつ描き、
/// 2 枚の差から画素ごとの色と不透明度を出す（ポップアップの地は透けて、下のタイトルが見える）。メニューが
/// 変わるまで覚えておく（M6.624: 描くのは [`crate::popup_prepare`] の裏のスレッド）。
#[derive(Clone)]
pub(crate) struct PopupTexture {
    /// 透明度つきの絵。
    texture: egui::TextureHandle,
    /// メニューのフレームの大きさ。
    frame: (u16, u16),
}

impl PopupTexture {
    pub(crate) fn new(texture: egui::TextureHandle, frame: (u16, u16)) -> Self {
        Self { texture, frame }
    }
}

/// 黒の上（`black`）と白の上（`white`）に描いた同じ絵から、透明度つきの RGBA（ストレート）を出す。不透明度は
/// 白と黒の差のいちばん小さいチャンネルから（重ねた絵の不透明度は全チャンネルで同じ）。
pub(crate) fn matte(black: &[u8], white: &[u8]) -> Vec<u8> {
    let mut rgba = Vec::with_capacity(black.len() / 3 * 4);
    let (black, _) = black.as_chunks::<3>();
    let (white, _) = white.as_chunks::<3>();
    for (b, w) in black.iter().zip(white) {
        let spread = b
            .iter()
            .zip(w)
            .map(|(b, w)| w.saturating_sub(*b))
            .min()
            .unwrap_or(255);
        let alpha = 255_u8.saturating_sub(spread);
        if alpha == 0 {
            rgba.extend_from_slice(&[0, 0, 0, 0]);
            continue;
        }
        for channel in b {
            // Over black the colour is premultiplied by the opacity; undo it.
            let straight = (u16::from(*channel) * 255 / u16::from(alpha)).min(255);
            rgba.push(u8::try_from(straight).unwrap_or(255));
        }
        rgba.push(alpha);
    }
    rgba
}

/// 窓の大きさ（Encore のプロジェクトプレビューと同じくらい）: the first size, before the bar under the picture has
/// been measured.
const WINDOW_SIZE: [f32; 2] = [1040.0, 680.0];

/// M6.582: the Project Preview's magnifications, Encore's: 100 % (the disc's frame, 1920 × 1080 for an HD Blu-ray)
/// and 50 %.
const PREVIEW_ZOOMS: [MonitorZoom; 2] = [MonitorZoom::Percent(100), MonitorZoom::Percent(50)];

/// The bar under the picture, until it has been measured (width, height).
const BAR_SIZE_GUESS: [f32; 2] = [820.0, 78.0];

/// What the window leaves of a display for its own frame and the taskbar, when a picture at its magnification would
/// not fit (Encore's window then ran off the display, its bar out of reach).
const DISPLAY_MARGIN: f32 = 96.0;

/// The window that holds `picture` above a bar of `bar` (width, height): as wide as the wider, the picture shrunk in
/// its shape when the window would not fit a display of `display` (M6.582).
fn preview_window_size(
    picture: egui::Vec2,
    bar: egui::Vec2,
    display: Option<egui::Vec2>,
) -> egui::Vec2 {
    let mut picture = picture;
    if let Some(display) = display.filter(|size| size.x > 0.0 && size.y > 0.0) {
        let room = egui::vec2(
            (display.x - DISPLAY_MARGIN).max(320.0),
            (display.y - DISPLAY_MARGIN - bar.y).max(180.0),
        );
        let shrink = (room.x / picture.x.max(1.0))
            .min(room.y / picture.y.max(1.0))
            .min(1.0);
        picture *= shrink;
    }
    egui::vec2(picture.x.max(bar.x).round(), (picture.y + bar.y).round())
}

/// Where `display` is, said so that displays of one size are told apart: the main one, or left / right / above /
/// below it (by its centre against the main display's).
fn display_place(
    display: disccraft_platform::Display,
    primary: Option<disccraft_platform::Display>,
) -> &'static str {
    let Some(primary) = primary.filter(|_| !display.primary) else {
        return tl!("main");
    };
    let centre = |d: disccraft_platform::Display| {
        (
            i64::from(d.x) + i64::from(d.width) / 2,
            i64::from(d.y) + i64::from(d.height) / 2,
        )
    };
    let ((x, y), (px, py)) = (centre(display), centre(primary));
    let (dx, dy) = (x - px, y - py);
    if dx.abs() >= dy.abs() {
        if dx < 0 { tl!("left") } else { tl!("right") }
    } else if dy < 0 {
        tl!("above")
    } else {
        tl!("below")
    }
}

/// The preview's window: the picture with the bar under it, or the bar alone.
pub(crate) const BAR_WINDOW: &str = "disccraft_project_preview";
/// The window of the picture that fills a display.
const FULL_SCREEN_WINDOW: &str = "disccraft_project_preview_fullscreen";

/// M6.571: the preview window's height while the picture fills a display: the bar and a line saying where it is.
const BAR_WINDOW_HEIGHT: f32 = 150.0;

impl DiscCraftApp {
    /// ファイル ▸ プレビュー: ビルドせずに、プロジェクトのディスクをファーストプレイから（`start` があれば
    /// そのメニュー / タイトルから）別の窓でプレビューする。
    pub(crate) fn open_project_preview(&mut self, start: Value) {
        self.stop_playback();
        self.preview_playback = None;
        // (Its plays are counted from the start again: the menu that was on screen is not taken for the one that starts.)
        self.preview_motion = None;
        self.preview_before = None;
        self.preview_looks = PreviewLooks::default();
        self.preview_paused = false;
        self.preview_resume = None;
        self.preview_slides.clear();
        if !self.preview_player_accepts() {
            return;
        }
        let start = self.with_player_settings(start);
        let Some(state) = self.run_query("preview.open", start) else {
            return;
        };
        self.preview = parse_preview_state(&state);
        self.note_parental_stop();
        let return_to = self
            .project_preview
            .as_ref()
            .map_or(self.selection, |open| open.return_to);
        let fullscreen = self
            .project_preview
            .as_ref()
            .and_then(|open| open.fullscreen);
        // (Started again from somewhere else, it keeps what it has open of the same cache.)
        let cache = self
            .cache_options()
            .map(|options| disccraft_build::cache_dir(&options));
        let cache = self
            .project_preview
            .as_ref()
            .map(|open| std::sync::Arc::clone(&open.cache))
            .filter(|open| open.0 == cache)
            .unwrap_or_else(|| std::sync::Arc::new(PreviewCache(cache)));
        self.project_preview = Some(ProjectPreview {
            return_to,
            chapter_text: String::new(),
            // M6.514: at its own size, as Encore's preview starts (100 %), not stretched to the window.
            zoom: MonitorZoom::Percent(100),
            fullscreen,
            rest: BarRest::default(),
            left_off: left_off_text(&state),
            cache,
        });
        self.status = self
            .project_preview
            .as_ref()
            .and_then(|open| open.left_off.clone())
            .unwrap_or_else(|| tl!("Project Preview").to_owned());
    }

    /// What is left off the disc of the preview, while the status bar says it (M6.1168).
    pub(crate) fn left_off_on_the_status_bar(&self) -> Option<String> {
        let left_off = self.project_preview.as_ref()?.left_off.clone();
        left_off.filter(|left_off| *left_off == self.status)
    }

    /// プロジェクトプレビューの窓（開いているときだけ）。
    pub(crate) fn project_preview_window(&mut self, ctx: &Context) {
        if self.project_preview.is_none() {
            return;
        }
        if self.preview.popup_available || self.preview.popup.is_some() {
            self.prepare_title_popup();
        }
        let title = if self.preview.bluray {
            tl!("Project Preview (Blu-ray)")
        } else {
            tl!("Project Preview")
        };
        let fullscreen = self
            .project_preview
            .as_ref()
            .and_then(|open| open.fullscreen)
            .and_then(crate::video_out::display);
        // M6.582: as Encore's, the window is as large as the picture at its magnification and its size is not the
        // user's to change (no maximising): the picture fills it.
        let bar_size_id = egui::Id::unique("disccraft_project_preview_bar_size");
        let bar = ctx
            .data(|data| data.get_temp::<egui::Vec2>(bar_size_id))
            .unwrap_or(egui::Vec2::from(BAR_SIZE_GUESS));
        let zoom = self
            .project_preview
            .as_ref()
            .map_or(MonitorZoom::Percent(100), |open| open.zoom);
        let picture = self.preview_picture_size(zoom);
        let mut builder = ViewportBuilder::default()
            .with_title(title)
            .with_inner_size(preview_window_size(picture, bar, None))
            .with_resizable(false)
            .with_maximize_button(false)
            .with_min_inner_size([320.0, BAR_WINDOW_HEIGHT]);
        // M6.571: while the picture fills a display, the bar's window stays above it (on the same display the picture
        // would hide it).
        if fullscreen.is_some() {
            builder = builder.with_window_level(egui::WindowLevel::AlwaysOnTop);
        }
        // M6.1142: and there it hides while nothing is touched.
        let shown = self.bar_shown(ctx, fullscreen.is_some());
        builder = builder.with_visible(shown);
        // (The bar under the picture scrolls sideways when the window is made narrower than its buttons.)
        let exit = ctx.show_viewport_immediate(
            ViewportId::from_hash_of(BAR_WINDOW),
            builder,
            |ui, class| {
                // M9.54: the remote's keys (arrows, Enter) stay the preview's. (Shown inside the main window, the
                // main window's keys are its.)
                if class != egui::ViewportClass::EmbeddedWindow {
                    crate::framework::host_window(ui);
                    crate::framework::give_back_escape(ui.ctx());
                }
                let mut exit = None;
                if ui.ctx().input(|input| input.viewport().close_requested()) {
                    exit = Some(Exit::Return);
                }
                if let Some(display) = fullscreen
                    && class != egui::ViewportClass::EmbeddedWindow
                {
                    self.watch_bar_window(ui.ctx(), display);
                }
                let shown_bar = egui::Panel::bottom("project_preview_bar")
                    .frame(crate::theme::bar_frame())
                    .show_separator_line(false)
                    .show(ui, |ui| {
                        let (chosen, width) = self.preview_bar(ui);
                        if let Some(chosen) = chosen {
                            exit = Some(chosen);
                        }
                        width
                    });
                let measured = egui::vec2(
                    shown_bar.inner + crate::theme::GROUP_GAP * 2.0,
                    shown_bar.response.rect.height(),
                );
                ui.ctx()
                    .data_mut(|data| data.insert_temp(bar_size_id, measured));
                // M6.571: the window holds the bar alone while the picture fills a display, and its own size again
                // after.
                let bar_only = fullscreen.is_some();
                let was_bar_only_id = egui::Id::unique("disccraft_project_preview_bar_only");
                let was_bar_only = ui
                    .ctx()
                    .data(|data| data.get_temp::<bool>(was_bar_only_id))
                    .unwrap_or(false);
                if bar_only != was_bar_only && bar_only && class != egui::ViewportClass::EmbeddedWindow {
                    let width = ui
                        .ctx()
                        .input(|input| input.viewport().inner_rect)
                        .map_or(WINDOW_SIZE[0], |rect| rect.width());
                    ui.ctx()
                        .send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                            width,
                            BAR_WINDOW_HEIGHT,
                        )));
                }
                if bar_only != was_bar_only {
                    ui.ctx()
                        .data_mut(|data| data.insert_temp(was_bar_only_id, bar_only));
                }
                // M6.582: the window follows the picture's size at the magnification (and the bar's), as Encore's.
                // Asked for once each time the size it should be changes (the system may give another).
                let asked_id = egui::Id::unique("disccraft_project_preview_asked_size");
                // Not when the preview is drawn inside the main window (the manual's captures): the size would be the
                // main window's.
                let embedded = class == egui::ViewportClass::EmbeddedWindow;
                let wanted = (!bar_only && !embedded).then(|| {
                    let display = ui.ctx().input(|input| input.viewport().monitor_size);
                    preview_window_size(picture, measured, display)
                });
                let asked = ui.ctx().data(|data| data.get_temp::<egui::Vec2>(asked_id));
                if let Some(wanted) = wanted
                    && asked.is_none_or(|asked| (asked - wanted).length() > 1.5)
                {
                    ui.ctx()
                        .send_viewport_cmd(egui::ViewportCommand::InnerSize(wanted));
                    ui.ctx()
                        .data_mut(|data| data.insert_temp(asked_id, wanted));
                } else if wanted.is_none() {
                    ui.ctx().data_mut(|data| data.remove::<egui::Vec2>(asked_id));
                }
                egui::CentralPanel::default()
                    .frame(egui::Frame::new().fill(crate::theme::PICTURE_BLACK))
                    .show(ui, |ui| {
                        if bar_only {
                            ui.centered_and_justified(|ui| {
                                ui.colored_label(
                                    crate::theme::PICTURE_NOTE,
                                    tl!("Shown full screen. Esc there brings it back into this window."),
                                );
                            });
                        } else {
                            self.preview_screen(ui, false);
                        }
                    });
                self.preview_keyboard(ui);
                exit
            },
        );
        if let Some(display) = fullscreen {
            self.project_preview_fullscreen(ctx, display);
        }
        if let Some(exit) = exit {
            self.exit_project_preview(ctx, exit);
        }
    }

    /// M6.1142: whether the bar is to be seen now ([`BarRest`]); asks for a pass when it is to hide. The keys go to the
    /// picture's window then, when the bar's had them.
    fn bar_shown(&mut self, ctx: &Context, full_screen: bool) -> bool {
        let Some(open) = self.project_preview.as_mut() else {
            return true;
        };
        if !full_screen {
            open.rest = BarRest::default();
            return true;
        }
        let was_hidden = open.rest.hidden;
        let (shown, left) = open.rest.step(ctx.input(|input| input.time));
        if let Some(left) = left {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(
                left.clamp(0.0, BAR_REST),
            ));
        }
        let bar = ViewportId::from_hash_of(BAR_WINDOW);
        let focused = ctx.input(|input| {
            let window = input.raw.viewports.get(&bar);
            window.and_then(|window| window.focused) == Some(true)
        });
        if !shown && !was_hidden && focused {
            ctx.send_viewport_cmd_to(
                ViewportId::from_hash_of(FULL_SCREEN_WINDOW),
                egui::ViewportCommand::Focus,
            );
        }
        shown
    }

    /// M6.1142: what the bar's window tells [`BarRest`] while the picture fills `display`. Esc there brings the picture
    /// back too while the bar lies over it: the bar has the keys once it is back.
    fn watch_bar_window(&mut self, ctx: &Context, display: disccraft_platform::Display) {
        let Some(open) = self.project_preview.as_mut() else {
            return;
        };
        let typing = ctx.memory(|memory| memory.focused().is_some());
        let (place, on_it, escape) = ctx.input(|input| {
            (
                input.viewport().inner_rect,
                input.pointer.has_pointer(),
                input.key_pressed(egui::Key::Escape),
            )
        });
        // (A window that does not tell where it is stays.)
        open.rest.over =
            place.is_some_and(|place| lies_over(place, ctx.pixels_per_point(), display));
        let list = egui::Popup::is_any_open(ctx)
            || craft_ui::runtime::overlay::any_open(
                ctx,
                craft_ui::runtime::overlay::OpenFilter::Keys,
            );
        open.rest.in_use = !open.rest.hidden && (on_it || list);
        open.rest.watch(ctx, 0);
        if escape && open.rest.over && !list && !typing {
            open.fullscreen = None;
        }
    }

    /// M6.571: the preview's picture filling a display (Encore's preview can be shown on another monitor): a window
    /// without a frame that covers `display`, above the other windows and the taskbar, with the bar in the preview's own
    /// window. The arrow keys and Enter there are the remote's as in the preview's window; Esc (or the window closing)
    /// brings the picture back into the preview's window.
    fn project_preview_fullscreen(&mut self, ctx: &Context, display: disccraft_platform::Display) {
        let title = tl!("Project Preview (Full Screen)");
        let place = crate::video_out::in_points(display, ctx.pixels_per_point());
        let builder = ViewportBuilder::default()
            .with_title(title)
            .with_position(place.min)
            .with_inner_size(place.size())
            .with_decorations(false)
            .with_window_level(egui::WindowLevel::AlwaysOnTop);
        let back = ctx.show_viewport_immediate(
            ViewportId::from_hash_of(FULL_SCREEN_WINDOW),
            builder,
            |ui, class| {
                if class != egui::ViewportClass::EmbeddedWindow {
                    crate::framework::host_window(ui);
                    crate::framework::give_back_escape(ui.ctx());
                }
                crate::video_out::cover(ui.ctx(), display);
                if let Some(open) = self.project_preview.as_mut() {
                    open.rest.watch(ui.ctx(), 1);
                }
                let back = ui.ctx().input(|input| {
                    input.viewport().close_requested() || input.key_pressed(egui::Key::Escape)
                });
                egui::CentralPanel::default()
                    .frame(egui::Frame::new().fill(crate::theme::PICTURE_BLACK))
                    .show(ui, |ui| self.preview_screen(ui, true));
                self.preview_keyboard(ui);
                back
            },
        );
        if back && let Some(open) = self.project_preview.as_mut() {
            open.fullscreen = None;
        }
    }

    /// 映像: メニュー（ハイライトつき）、再生中のタイトル、それ以外は今の場所の説明。
    fn preview_screen(&mut self, ui: &mut Ui, full_screen: bool) {
        // M6.571: full screen, the disc's picture fills the display in its shape; in the window too, which is as
        // large as the picture at its magnification (M6.582).
        let _ = full_screen;
        let zoom = MonitorZoom::Fit;
        let state = self.preview.clone();
        if self.preview_stopped() {
            self.preview_motion = None;
            ui.centered_and_justified(|ui| {
                ui.colored_label(
                    crate::theme::PICTURE_NOTE,
                    tl!("Stopped. Press Play to start again."),
                );
            });
            return;
        }
        if let Some(menu) = &state.menu {
            let Some(project_menu) = self
                .menu_for_pgcn(menu.pgcn)
                .and_then(|id| self.session.project.menu(id).cloned())
            else {
                self.preview_motion = None;
                ui.centered_and_justified(|ui| {
                    ui.colored_label(crate::theme::TEXT_WEAK.get(), state.label.clone());
                });
                return;
            };
            let highlight = usize::from(menu.button.saturating_sub(1));
            // A rendered motion menu plays (M6.334), as in Encore's preview; otherwise the still picture.
            let moving = self.menu_playing(ui.ctx(), menu.pgcn, &project_menu);
            ui.centered_and_justified(|ui| {
                let _ = self.menu_canvas_over(
                    ui,
                    &project_menu,
                    (Some(highlight), zoom),
                    moving.as_ref(),
                );
            });
            return;
        }
        self.preview_motion = None;
        if let Some(picture) = self.preview_picture() {
            let area = ui.max_rect();
            // The television of Preferences ▸ Preview: a 16:9 title on a 4:3 one is letterboxed or panned and
            // scanned.
            let (screen, frame) =
                crate::monitor::tv_screen(picture.wide, &self.preview_prefs, area, zoom);
            ui.painter()
                .rect_filled(screen, 0.0, crate::theme::PICTURE_BLACK);
            let clipped = ui.painter().with_clip_rect(screen.intersect(area));
            if picture.fitted {
                // A slide: on black, in its own shape, moved by its pan and zoom (as on the disc).
                crate::preview_playback::draw_slides(
                    &clipped,
                    frame,
                    (&picture.texture, picture.view),
                    picture.blend.as_ref(),
                );
            } else {
                clipped.image(
                    picture.texture.id(),
                    frame,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    crate::theme::NO_TINT,
                );
            }
            if let Some(subtitle) = &picture.subtitle {
                let painter = ui.painter().clone();
                let _ = self.draw_shown_subtitle(ui.ctx(), &painter, (frame, area), subtitle);
            }
            // Blu-ray のポップアップメニュー: タイトルは再生を続け、その上にメニューとハイライトを重ねる。
            if let Some(popup) = &state.popup {
                self.draw_popup(ui, popup.pgcn, popup.button, frame);
            }
            return;
        }
        ui.centered_and_justified(|ui| {
            ui.colored_label(crate::theme::TEXT_WEAK.get(), state.label.clone());
        });
    }

    /// Menu `menu` (on the preview's PGC `pgcn`) plays on: the picture of a motion menu that has been rendered into the
    /// build's cache (File ▸ Render ▸ Motion Menu, or a build): Encore's preview plays a motion menu, its motion
    /// buttons too, once it is rendered. `None` (the still picture) for a menu that is not moving or not rendered.
    ///
    /// M6.1538: each play ends when it does on the disc, and the navigation says what comes: the menu again from its loop
    /// point, or where its end action leads. The time of a menu whose still picture is shown goes by too.
    fn menu_playing(
        &mut self,
        ctx: &Context,
        pgcn: u16,
        menu: &disccraft_project::Menu,
    ) -> Option<egui::TextureHandle> {
        let told = self.preview.menu_play;
        let number = told.map(|told| told.number);
        let shown = self.preview_motion.as_ref();
        if shown.is_none_or(|play| play.shows() != (pgcn, menu.id) || play.number != number) {
            self.start_menu(pgcn, menu);
            // (Its name beside the picture says whether it is rendered.)
            ctx.request_repaint();
        }
        // The user waits for it to be rendered: its time does not go by.
        let waits = matches!(
            self.motion_menu_rendering(menu.id),
            MotionRendering::Running(_)
        );
        let play = self.preview_motion.as_mut()?;
        play.show_pictures(ctx);
        if let Some(error) = play.failed.take() {
            self.status = tlf!(
                "Cannot play: {message}",
                message = crate::undecoded::error_words(&error)
            );
        }
        if waits {
            play.began = std::time::Instant::now();
        }
        let moving = play.player.is_some();
        // (A disc that does not tell the times of its menus: a motion menu plays again and again.)
        let end = told.map_or(play.seconds.filter(|_| moving), |told| told.seconds);
        let picture = play.texture.clone();
        let Some(end) = end else {
            if moving {
                ctx.request_repaint_after(MENU_PASS);
            }
            return picture;
        };
        let left = play.is_left_behind();
        if left || play.is_over(end) {
            return self.menu_ended(ctx, (pgcn, menu), left).or(picture);
        }
        let to_go = (end - play.place()).max(0.0);
        if to_go <= READY_AHEAD && play.goes_on.is_none() {
            self.make_menu_next_ready(ctx, end);
        }
        if moving {
            self.make_menu_plays_ready(ctx);
        }
        let pass = if to_go > READY_AHEAD {
            to_go - READY_AHEAD
        } else {
            to_go
        };
        ctx.request_repaint_after(if moving {
            MENU_PASS
        } else {
            std::time::Duration::from_secs_f64(pass.clamp(0.001, 3_600.0))
        });
        picture
    }

    /// The play of `menu` that the navigation tells of starts.
    fn start_menu(&mut self, pgcn: u16, menu: &disccraft_project::Menu) {
        let told = self.preview.menu_play;
        let number = told.map(|told| told.number);
        // M6.1528: at the end of a title that leads here: the menu made ready, on the output of the title's sound.
        let mut before = self.preview_before.take();
        let mut from = told.map_or(0.0, |told| told.from);
        let mut texture = None;
        if let Some(play) = self.preview_motion.take() {
            if play.shows() == (pgcn, menu.id) {
                texture.clone_from(&play.texture);
            } else if number.is_some() && play.number == number {
                // (A Blu-ray menu's page is turned while it plays.)
                from = play.place();
            }
            before = crate::preview_playback::Before::broken_off(play.out);
        }
        let ready = before.as_mut().and_then(|before| before.next.menu.take());
        let mut play = ready
            .filter(|play| play.shows() == (pgcn, menu.id))
            .unwrap_or_else(|| Box::new(self.motion_play(pgcn, menu)));
        play.number = number;
        play.texture = texture.or(play.texture);
        if let Err(message) = play.start(from, before.map(|before| before.ended)) {
            self.status = tlf!("Playing without sound: {message}", message = message);
        }
        self.preview_motion = Some(*play);
    }

    /// The play of the menu shown is over (`left`: its last pictures are still to come): the navigation goes on. The picture
    /// of the menu when that is the menu again.
    fn menu_ended(
        &mut self,
        ctx: &Context,
        (pgcn, menu): (u16, &disccraft_project::Menu),
        left: bool,
    ) -> Option<egui::TextureHandle> {
        let mut play = self.preview_motion.take()?;
        let next = play.goes_on.take().unwrap_or_default();
        let texture = play.texture.take();
        let ended = crate::preview_playback::Before::new(play.ended(left), next);
        self.preview_before = Some(ended);
        if self.preview.menu_play.is_some() {
            self.send_remote(RemoteKey::Finish);
        } else {
            // (Not told: again.)
            let again = self.preview_before.as_mut();
            if let Some(again) = again.filter(|before| before.next.menu.is_none()) {
                again.next.menu = Some(Box::new(play.again()));
            }
        }
        ctx.request_repaint();
        let state = &self.preview;
        if state.menu.as_ref().is_some_and(|shown| shown.pgcn == pgcn) {
            self.start_menu(pgcn, menu);
            let play = self.preview_motion.as_mut()?;
            play.texture = texture.or(play.texture.take());
            return play.texture.clone();
        }
        if state.title.is_some() {
            self.preview_goes_on(ctx);
        }
        texture
    }

    /// M6.1528: makes what comes after the menu that plays ready, as after a title: the menu again, or where its end action
    /// leads. (The menu stood still and was silent while its file was opened again.)
    fn make_menu_next_ready(&mut self, ctx: &Context, end: f64) {
        let Some(play) = self.preview_motion.as_ref() else {
            return;
        };
        let rate = play.player.as_ref().and_then(|player| player.audio());
        let rate = rate.map(|feed| feed.rate());
        let next = if self.preview.menu_play.is_some() {
            let state = self.run_query_quiet("preview.state", json!({ "next": "end" }));
            let state = state.map(|state| parse_preview_state(&state));
            state.map(|state| self.preview_next_of(ctx, &state, rate))
        } else {
            let mut again = play.again();
            again.ready_from(play.loop_from, rate);
            Some(crate::preview_playback::NextUp::of_menu(again))
        };
        if let Some(play) = self.preview_motion.as_mut() {
            let mut next = next.unwrap_or_default();
            let length = (end - play.from).max(0.0);
            let given = next
                .player()
                .is_some_and(|ready| sound_follows(play.out.as_ref(), length, ready));
            next.given(given);
            play.goes_on = Some(next);
        }
    }

    /// M6.1684: makes the plays of a motion menu after the one made ready next ready too, one after the other, as the Monitor
    /// does the clips after the next (M6.1643; M6.1654: only as they are needed): one after the last made ready, whose sound
    /// was given to follow, once the output is to take the sound after that one in less time than making one ready takes and
    /// the longest the window went without looking at the preview lately ([`PreviewLooks`]); [`MOST_READY`] ahead at most. The
    /// play after the next was made ready only once the next one showed: a window held up at the end of a title (or of a play)
    /// for most of a short play of the menu after it (a second, on a DVD) made the play after that ready as the output was to
    /// take its sound, and on a busy computer that came late (12,336 frames of silence, with 1.2 s between two looks).
    pub(crate) fn make_menu_plays_ready(&mut self, ctx: &Context) {
        #[cfg(test)]
        if crate::preview_playback::NOTHING_READY.with(std::cell::Cell::get) {
            return;
        }
        let moving = self.preview_playback.is_some()
            || self
                .preview_motion
                .as_ref()
                .is_some_and(|play| play.player.is_some());
        // (Not the time paused, or of a still menu, whose picture is not looked at until it ends.)
        if self.preview_paused || !moving {
            self.preview_looks.looked = None;
            return;
        }
        self.preview_looks.look();
        for _ in 0..MOST_READY {
            let Some((first, left, rate)) = self.menu_plays_begin() else {
                return;
            };
            let mut made = (self.preview_looks.took, 0.0_f64);
            let Some((next, out)) = self.menu_plays_next() else {
                return;
            };
            let lead = out.map_or(0.0, crate::audio_out::AudioOut::takes_ahead);
            let (last, count, length) = next.last_ready(&mut made);
            let open = last.given && last.goes_on.is_none();
            let told = last.number.is_some();
            let mut again = last.again();
            self.preview_looks.took = made.0;
            let takes = PREPARE_LEAST.max(made.0.max(made.1) + self.preview_looks.gap);
            if count >= MOST_READY || !open || left + length - lead > takes {
                return;
            }
            let after = if told {
                let steps = std::iter::once(first).chain(std::iter::repeat_n(json!("end"), count));
                let steps: Vec<Value> = steps.collect();
                let state = self.run_query_quiet("preview.state", json!({ "next": steps }));
                let Some(state) = state.map(|state| parse_preview_state(&state)) else {
                    return;
                };
                self.preview_next_of(ctx, &state, rate)
            } else {
                // (Not told: again, from its loop point.)
                again.ready_from(again.loop_from, rate);
                crate::preview_playback::NextUp::of_menu(again)
            };
            if let Some((next, out)) = self.menu_plays_next() {
                next.followed_by(out, after);
            }
        }
    }

    /// M6.1684: where the plays made ready after what the preview plays begin ([`Self::make_menu_plays_ready`]): the step of
    /// the navigation to what comes after that, how long it plays on by the clock, seconds, and the rate of its sound.
    fn menu_plays_begin(&self) -> Option<(Value, f64, Option<u32>)> {
        if self.preview_playback.is_some() {
            return self.title_steps_on();
        }
        let play = self.preview_motion.as_ref()?;
        let told = self.preview.menu_play;
        let end = told.map_or(play.seconds, |told| told.seconds)?;
        let rate = play
            .player
            .as_ref()
            .and_then(disccraft_engine::Player::audio);
        let rate = rate.map(|feed| feed.rate());
        Some((json!("end"), (end - play.place()).max(0.0), rate))
    }

    /// M6.1684: how many plays of menus are made ready after what the preview plays, one after the other.
    #[cfg(test)]
    pub(crate) fn menu_plays_made_ready(&mut self) -> usize {
        self.menu_plays_next()
            .map_or(0, |(next, _)| next.count_ready())
    }

    /// M6.1684: the first play of a menu made ready after what the preview plays, and the output of that one's sound.
    fn menu_plays_next(
        &mut self,
    ) -> Option<(&mut MotionPlay, Option<&crate::audio_out::AudioOut>)> {
        if self.preview_playback.is_some() {
            return self.title_menu_next();
        }
        self.preview_motion.as_mut()?.menu_next()
    }

    /// Menu `menu` at `pgcn` for what comes next: the one that plays now again, or another, not started yet.
    pub(crate) fn next_motion_play(&self, pgcn: u16, menu: &disccraft_project::Menu) -> MotionPlay {
        let now = self.preview_motion.as_ref();
        now.filter(|play| play.shows() == (pgcn, menu.id))
            .map_or_else(|| self.motion_play(pgcn, menu), MotionPlay::again)
    }

    /// Menu `menu` (on the preview's PGC `pgcn`), not started yet: what a build has rendered of it when it moves, and its
    /// sound.
    pub(crate) fn motion_play(&self, pgcn: u16, menu: &disccraft_project::Menu) -> MotionPlay {
        let project = &self.session.project;
        let moves = menu.is_motion();
        let path = self
            .cache_options()
            .filter(|_| moves)
            .and_then(|options| disccraft_build::rendered_motion_menu(project, &options, menu.id));
        let frame = disccraft_project::frame_size(&project.settings);
        let height = 480_u32;
        // Square pixels in the menu's shape, as the still is shown.
        let width =
            (f64::from(height) * f64::from(crate::menu_editor::menu_aspect(menu, frame))).round();
        // (M6.1401: as much of the sound as the disc has.)
        let fps = self.preview_fps();
        let seconds = path.as_ref().and_then(|_| {
            disccraft_build::menu_play_seconds(project, menu.id)
                .or_else(|| menu.motion_seconds().map(f64::from))
        });
        // (M6.1538: in whole pictures, as it is.)
        let seconds = seconds.map(|seconds| (seconds * fps).round() / fps);
        let sound = path
            .as_ref()
            .and_then(|_| menu_sound(project, menu))
            .map(|sound| (sound, seconds));
        MotionPlay {
            pgcn,
            menu: menu.id,
            number: None,
            moves,
            began: std::time::Instant::now(),
            over: false,
            failed: None,
            path,
            player: None,
            sound,
            out: None,
            texture: None,
            loop_from: menu
                .effective_loop_point()
                .map_or(0.0, |point| point.seconds()),
            fps,
            // `as` is of a picture's width.
            size: (width as u32, height),
            seconds,
            from: 0.0,
            shown: None,
            next: None,
            made: None,
            given: false,
            goes_on: None,
        }
    }

    /// 再生中のタイトルの画面 `screen` に、Blu-ray のポップアップメニュー（PGCN `pgcn`）を重ね、`button` を
    /// ハイライトする。
    pub(crate) fn draw_popup(&mut self, ui: &mut Ui, pgcn: u16, button: u8, screen: egui::Rect) {
        let Some(menu) = self
            .menu_for_pgcn(pgcn)
            .and_then(|id| self.session.project.menu(id).cloned())
        else {
            return;
        };
        let hash = self.picture_hash(&menu);
        // M6.624: the page made on its thread (asked for when the title started, else now); until it is, the title
        // plays on without it rather than stopping while it is drawn here.
        let Some((cached, highlights)) = self.popup_pages.get(ui.ctx(), hash) else {
            self.popup_pages.ask(hash, &self.session.project, &menu);
            return;
        };
        // ハイライトの形は、そのページと一緒に作った覚えから。
        self.menu_texture = Some(highlights);
        let frame = cached.frame;
        ui.painter().image(
            cached.texture.id(),
            screen,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            crate::theme::NO_TINT,
        );
        self.draw_buttons(
            ui,
            &menu,
            frame,
            screen,
            Some(usize::from(button.saturating_sub(1))),
        );
    }

    /// M6.624: every page of the pop-up of the title playing in the preview, asked for on its thread as soon as the
    /// title plays (Encore's preview has the pop-up ready before Pop-up Menu is pressed).
    pub(crate) fn prepare_title_popup(&mut self) {
        let Some(timeline) = self
            .preview_playback_timeline()
            .and_then(|id| self.session.project.timeline(id))
        else {
            return;
        };
        let project = &self.session.project;
        let Some(root) = project.timeline_popup(timeline) else {
            return;
        };
        let pages: Vec<disccraft_project::Menu> = project
            .menu_pages(root)
            .into_iter()
            .filter_map(|id| project.menu(id).cloned())
            .collect();
        for page in pages {
            let hash = self.picture_hash(&page);
            if !self.popup_pages.has(hash) {
                self.popup_pages.ask(hash, &self.session.project, &page);
            }
        }
    }

    /// 下の操作バー（Encore と同じ並び）。押された終わり方と、ボタンの並びの幅（窓の幅の下限、M6.582）を返す。
    fn preview_bar(&mut self, ui: &mut Ui) -> (Option<Exit>, f32) {
        let mut exit = None;
        let mut width = BAR_SIZE_GUESS[0];
        // A Blu-ray's bar has one button more (Pop-up Menu) and was wider than the window: its last buttons
        // (Exit Here, Exit and Return) were cut off. The window is as wide as the bar now; a narrower display scrolls
        // it.
        let scroll = egui::ScrollArea::horizontal()
            .id_salt("project_preview_bar")
            .auto_shrink([false, true]);
        let _ = scroll.show(ui, |ui| {
            let row = ui.horizontal(|ui| self.preview_bar_buttons(ui));
            exit = row.inner;
            width = row.response.rect.width();
        });
        (exit, width)
    }

    /// The disc's picture at the preview's magnification `zoom` (M6.582, Encore's): at 100 % the disc's frame, as high
    /// as its lines (480 NTSC, 576 PAL, 1080 an HD Blu-ray) and as wide as its shape (an HD frame is always 16:9), at
    /// 50 % half that.
    fn preview_picture_size(&self, zoom: MonitorZoom) -> egui::Vec2 {
        let settings = &self.session.project.settings;
        let (_, lines) = disccraft_project::frame_size(settings);
        let hd = lines > 576;
        let aspect = if hd || settings.widescreen {
            16.0 / 9.0
        } else {
            4.0 / 3.0
        };
        let scale = match zoom {
            MonitorZoom::Percent(percent) => f32::from(percent) / 100.0,
            MonitorZoom::Fit => 1.0,
        };
        let height = f32::from(lines) * scale;
        egui::vec2((height * aspect).round(), height.round())
    }

    /// The buttons of [`Self::preview_bar`], left to right.
    fn preview_bar_buttons(&mut self, ui: &mut Ui) -> Option<Exit> {
        let mut exit = None;
        ui.horizontal(|ui| {
            crate::theme::item_gap_x(ui, BAR_GAP);
            // 拡大率（M6.514: Encore と同じく、画面の絵の下に拡大率）。
            if let Some(open) = self.project_preview.as_mut() {
                ui.vertical(|ui| {
                    crate::theme::item_gap_y(ui, BAR_ROW_GAP);
                    // M6.571: the screen above the magnification is Encore's output button: where the picture is
                    // shown (this window, or a display full screen).
                    ui.horizontal(|ui| {
                        ui.add_space(OUTPUT_INDENT);
                        let name = tl!("Where the picture is shown");
                        let shown = open.fullscreen.is_some();
                        let response = crate::icons::icon_button(ui, Icon::Monitor, name, shown);
                        crate::widgets::popup_menu(ui, &response, name, |ui| {
                            if ui
                                .menu_check(open.fullscreen.is_none(), tl!("In This Window"))
                                .clicked()
                            {
                                open.fullscreen = None;
                            }
                            let displays = disccraft_platform::displays();
                            let primary = displays.iter().find(|display| display.primary).copied();
                            for (number, display) in (1_u32..).zip(displays.iter().copied()) {
                                let label = tlf!(
                                    "Full Screen on Display {n} ({width} × {height}, {place})",
                                    n = number,
                                    width = display.width,
                                    height = display.height,
                                    place = display_place(display, primary)
                                );
                                if ui
                                    .menu_check(open.fullscreen == Some(number), label)
                                    .clicked()
                                {
                                    open.fullscreen = Some(number);
                                }
                            }
                        });
                    });
                    crate::monitor::zoom_combo_of(
                        ui,
                        "project_preview_zoom",
                        &mut open.zoom,
                        &PREVIEW_ZOOMS,
                    );
                });
            }
            ui.divider();
            self.preview_streams(ui);
            ui.divider();
            self.preview_info(ui);
            ui.divider();
            self.preview_remote(ui);
            ui.divider();
            self.preview_transport(ui);
            ui.divider();
            ui.vertical(|ui| {
                if ui
                    .add_sized([110.0, 22.0], crate::widgets::button(tl!("Exit Here")))
                    .tip(tl!("Close the preview and open what it shows"))
                    .clicked()
                {
                    exit = Some(Exit::Here);
                }
                if ui
                    .add_sized(
                        [110.0, 22.0],
                        crate::widgets::button(tl!("Exit and Return")),
                    )
                    .tip(tl!("Close the preview and go back to where you were"))
                    .clicked()
                {
                    exit = Some(Exit::Return);
                }
                // M6.1145: a motion menu stands still here until it is rendered, as File ▸ Render ▸ Motion Menu does.
                let menu = self.unrendered_motion_menu();
                let idle = !self.build_job.is_running() && !self.transcode_job.is_running();
                let render = ui
                    .add_enabled_ui(idle && menu.is_some(), |ui| {
                        ui.add_sized([110.0, 22.0], crate::widgets::button(tl!("Render")))
                            .tip(tl!("A motion menu stands still here until it is rendered"))
                    })
                    .inner;
                if let Some(menu) = menu.filter(|_| render.clicked()) {
                    self.start_render(disccraft_build::Render::MotionMenus(Some(menu)));
                    self.preview_render = self.transcode_job.is_running().then_some(menu);
                }
            });
        });
        exit
    }

    /// The motion menu the preview shows, when its still picture is shown because it is not rendered (M6.1145).
    fn unrendered_motion_menu(&self) -> Option<disccraft_project::MenuId> {
        if self.preview_stopped() {
            return None;
        }
        let shown = self.menu_for_pgcn(self.preview.menu.as_ref()?.pgcn)?;
        self.preview_motion
            .as_ref()
            .filter(|play| play.menu == shown && play.moves && play.path.is_none())
            .map(|play| play.menu)
    }

    /// How the rendering of motion menu `menu`, the one the preview shows, stands.
    fn motion_menu_rendering(&self, menu: disccraft_project::MenuId) -> MotionRendering {
        if self.unrendered_motion_menu() != Some(menu) {
            return MotionRendering::Done;
        }
        if self.preview_render != Some(menu) || !self.transcode_job.is_running() {
            return MotionRendering::Missing;
        }
        let percent = self
            .transcode_job
            .current_progress()
            // `as` is kept within 0 to 100.
            .map(|(_, fraction)| (fraction * 100.0).round().clamp(0.0, 100.0) as u32);
        MotionRendering::Running(percent)
    }

    /// M6.1145: a render or a build has ended: the menu the preview shows may be rendered now, and plays then.
    pub(crate) fn look_again_for_rendered_menu(&mut self) {
        self.preview_render = None;
        let _ = self
            .preview_motion
            .take_if(|play| play.moves && play.path.is_none());
        self.forget_preview_next();
    }

    /// オーディオと字幕の選択（タイトルの再生中だけ。数はそのタイムラインのトラックの数）。
    fn preview_streams(&mut self, ui: &mut Ui) {
        let (audio_count, subtitle_count) = self.preview_stream_counts();
        let audio = self.preview.audio.unwrap_or(1);
        let subtitle = self.preview.subtitle;
        let mut chosen_audio = None;
        let mut chosen_subtitle = None;
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                ui.add_enabled_ui(audio_count > 0, |ui| {
                    let (rect, _) = ui.allocate_exact_size(READOUT_ICON, egui::Sense::hover());
                    icons::paint(ui.painter(), rect, Icon::Speaker, ui.visuals().text_color());
                    chosen_audio = crate::select::Choice::new(tl!("Audio Track"), audio)
                        .options((1..=audio_count.max(1)).map(|track| (track, track.to_string())))
                        .unlisted(audio.to_string())
                        .width(48.0)
                        .show(ui)
                        .picked;
                })
                .response
                .tip(tl!("Audio Track"));
            });
            ui.horizontal(|ui| {
                ui.add_enabled_ui(subtitle_count > 0, |ui| {
                    let (rect, _) = ui.allocate_exact_size(READOUT_ICON, egui::Sense::hover());
                    icons::paint(
                        ui.painter(),
                        rect,
                        Icon::Captions,
                        ui.visuals().text_color(),
                    );
                    let shown = subtitle.map_or_else(|| tl!("Off").to_owned(), |n| n.to_string());
                    chosen_subtitle = crate::select::Choice::new(tl!("Subtitle Track"), subtitle)
                        .option(None, tl!("Off"))
                        .options((1..=subtitle_count).map(|track| (Some(track), track.to_string())))
                        .unlisted(shown)
                        .width(48.0)
                        .show(ui)
                        .picked;
                })
                .response
                .tip(tl!("Subtitle Track"));
            });
        });
        if chosen_audio.is_some() || chosen_subtitle.is_some() {
            let mut params = serde_json::Map::new();
            if let Some(track) = chosen_audio {
                let _ = params.insert("audio".to_owned(), json!(track));
            }
            if let Some(track) = chosen_subtitle {
                let value = track.map_or_else(|| json!("off"), |n| json!(n));
                let _ = params.insert("subtitle".to_owned(), value);
            }
            if let Some(state) = self.run_query("preview.streams", Value::Object(params)) {
                self.preview = parse_preview_state(&state);
            }
        }
    }

    /// 再生中のタイトルのオーディオと字幕のトラックの数（タイムラインのとき。メニューやほかは 0）。
    fn preview_stream_counts(&self) -> (u8, u8) {
        let Some((title, _)) = self.preview.title.filter(|_| self.preview.open) else {
            return (0, 0);
        };
        let project = &self.session.project;
        let timeline = match title_kind(self.previewed(), title) {
            Some(TitleKind::Timeline(id)) => project.timeline(id),
            // A chapter playlist plays its master timeline's streams.
            Some(TitleKind::ChapterPlaylist(id)) => project
                .chapter_playlists
                .get(&id)
                .and_then(|list| project.timeline(list.timeline)),
            // A slideshow: its sound (silence when it has none), and one subtitle stream when a slide makes a
            // subtitle (Create Subtitle), as the build gives it.
            Some(TitleKind::Slideshow(id)) => {
                let subtitles = project
                    .slideshow(id)
                    .is_some_and(|show| show.slides.iter().any(|slide| slide.subtitle));
                return (1, u8::from(subtitles));
            }
            None => None,
        };
        let Some(timeline) = timeline else {
            return (0, 0);
        };
        // トラックがなければ、映像の素材の音の 1 本。
        let audio = u8::try_from(timeline.audio.len().max(1))
            .unwrap_or(8)
            .min(8);
        let subtitles = u8::try_from(timeline.subtitles.len()).unwrap_or(32).min(32);
        (audio, subtitles)
    }

    /// 今の項目: 名前、ボタン（メニュー）かチャプター（タイトル）、静止画 / モーション か再生の時刻。M6.514: Encore と
    /// 同じく 3 行それぞれに小さなアイコン（Craft のアイコン）を付け、角の丸い明るめの箱に。
    fn preview_info(&mut self, ui: &mut Ui) {
        let rows = self.preview_info_lines();
        // M6.572: whether the title shows the disc's picture or the footage a build still encodes (also on the
        // status bar when it starts); on the box's hover, so that the box keeps Encore's three rows.
        let disc_picture = self
            .preview_playback
            .as_ref()
            .filter(|_| self.preview.title.is_some() && !self.preview_stopped())
            .and_then(|playback| playback.disc_picture.note());
        let response = egui::Frame::new()
            .fill(INFO_BOX.get())
            .stroke(egui::Stroke::new(crate::theme::HAIRLINE, INFO_EDGE.get()))
            .corner_radius(READOUT_RADIUS)
            .inner_margin(READOUT_PADDING)
            .show(ui, |ui| {
                ui.set_width(190.0);
                ui.vertical(|ui| {
                    crate::theme::item_gap_y(ui, READOUT_ROW_GAP);
                    let color = crate::theme::TEXT_STRONG.get();
                    for (icon, text) in rows {
                        ui.horizontal(|ui| {
                            crate::theme::item_gap_x(ui, READOUT_GAP);
                            let (rect, _) =
                                ui.allocate_exact_size(READOUT_ROW_ICON, egui::Sense::hover());
                            if let Some(icon) = icon {
                                icons::paint(ui.painter(), rect, icon, color);
                            }
                            ui.add(
                                egui::Label::new(egui::RichText::new(text).color(color)).truncate(),
                            );
                        });
                    }
                });
            })
            .response;
        let left_off = self.project_preview.as_ref();
        let left_off = left_off.and_then(|open| open.left_off.as_deref());
        let notes: Vec<&str> = disc_picture.into_iter().chain(left_off).collect();
        if !notes.is_empty() {
            response.tip(notes.join("\n"));
        }
    }

    /// The item box's three rows: the menu or title (its icon and name), the button or chapter, and still /
    /// motion or the time played.
    fn preview_info_lines(&self) -> [(Option<Icon>, String); 3] {
        let state = &self.preview;
        if self.preview_stopped() {
            return [
                (Some(Icon::Square), tl!("Stopped").to_owned()),
                (None, String::new()),
                (None, String::new()),
            ];
        }
        let project = &self.session.project;
        if let Some(menu) = &state.menu {
            let found = self
                .menu_for_pgcn(menu.pgcn)
                .and_then(|id| project.menu(id));
            let name = found.map_or_else(|| state.label.clone(), |menu| menu.name.clone());
            let motion = found.is_some_and(disccraft_project::Menu::is_motion);
            let kind = match found.filter(|_| motion) {
                None => tl!("Still").to_owned(),
                Some(menu) => match self.motion_menu_rendering(menu.id) {
                    MotionRendering::Done => tl!("Motion").to_owned(),
                    // M6.1145: what is shown is its still picture.
                    MotionRendering::Missing => tl!("Motion (not rendered)").to_owned(),
                    MotionRendering::Running(None) => tl!("Rendering").to_owned(),
                    MotionRendering::Running(Some(percent)) => {
                        tlf!("Rendering {percent}%", percent = percent)
                    }
                },
            };
            return [
                (Some(Icon::ListView), name),
                (
                    Some(Icon::Selection),
                    tlf!("Button {n}", n = format!("{:02}", menu.button)),
                ),
                (Some(if motion { Icon::Film } else { Icon::Image }), kind),
            ];
        }
        if let Some((title, chapter)) = state.title {
            let name = title_name(self.previewed(), project, title);
            // M6.1406: in the frames of its timeline's title (a chapter playlist's master's), as the Timeline Viewer
            // counts them.
            let disc = self.previewed();
            let (num, den) = title_timeline(disc, title).map_or_else(
                || crate::timeline_view::frame_rate(disc.settings.standard),
                |id| crate::timeline_view::timecode_rate(disc, id),
            );
            let time = match self.preview_position() {
                Some(seconds) if self.preview_paused => tlf!(
                    "Paused {time}",
                    time = crate::timeline_view::timecode(seconds, num, den)
                ),
                Some(seconds) => crate::timeline_view::timecode(seconds, num, den),
                None => String::new(),
            };
            return [
                (Some(Icon::Film), name),
                (
                    Some(Icon::Marker),
                    tlf!("Chapter {n}", n = format!("{chapter:02}")),
                ),
                (Some(Icon::Clock), time),
            ];
        }
        [
            (None, state.label.clone()),
            (None, String::new()),
            (None, String::new()),
        ]
    }

    /// タイトル / メニューのボタンと、十字キーと決定。M6.514: Encore と同じく、タイトルとメニューは絵のボタン
    /// （Craft のアイコン）を縦に並べ、十字キーは丸い 1 つの部品に。
    fn preview_remote(&mut self, ui: &mut Ui) {
        let open = !self.preview_stopped();
        let playing = open && self.preview.menu.is_none();
        let mut key = None;
        ui.vertical(|ui| {
            crate::theme::item_gap_y(ui, BAR_ROW_GAP);
            if transport_button(ui, Icon::Type, open, tl!("Title")) {
                key = Some(RemoteKey::Title);
            }
            // M6.1670: also in a menu, where it goes back to the title it was pressed in (Encore CS6's preview).
            if transport_button(ui, Icon::ListView, open, tl!("Menu")) {
                key = Some(RemoteKey::Menu);
            }
            // Blu-ray のリモコンのポップアップメニューのボタン（タイトルにポップアップがあるときだけ）。
            if self.preview.bluray
                && transport_button(
                    ui,
                    Icon::Grid,
                    playing && (self.preview.popup_available || self.preview.popup.is_some()),
                    tl!("Pop-up Menu"),
                )
            {
                key = Some(RemoteKey::Popup);
            }
        });
        if let Some(pressed) = arrow_pad(ui, open) {
            key = Some(pressed);
        }
        if let Some(key) = key {
            self.press_remote(key);
        }
    }

    /// 前のチャプター、停止、一時停止、再生、次のチャプター、エンドアクション、チャプター番号。
    fn preview_transport(&mut self, ui: &mut Ui) {
        let stopped = self.preview_stopped();
        let open = !stopped;
        let in_title = open && self.preview.title.is_some();
        let mut action: Option<&str> = None;
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                if transport_button(ui, Icon::PrevEdit, in_title, tl!("Previous Chapter")) {
                    action = Some("previous");
                }
                // 停止: 四角を描く（Craft のアイコンには停止がない）。
                let (rect, response) =
                    ui.allocate_exact_size(TRANSPORT_BUTTON, egui::Sense::click());
                let response = response.named(tl!("Stop"), (open, false)).tip(tl!("Stop"));
                let color = if open {
                    ui.visuals().text_color()
                } else {
                    ui.visuals().weak_text_color()
                };
                ui.painter().rect_filled(
                    egui::Rect::from_center_size(rect.center(), STOP_MARK),
                    STOP_RADIUS,
                    color,
                );
                if open && response.clicked() {
                    action = Some("stop");
                }
                if transport_button(
                    ui,
                    Icon::Pause,
                    in_title && !self.preview_paused,
                    tl!("Pause"),
                ) {
                    action = Some("pause");
                }
                let can_play = !open || (in_title && self.preview_paused);
                if transport_button(ui, Icon::Play, can_play, tl!("Play")) {
                    action = Some("play");
                }
                if transport_button(ui, Icon::NextEdit, in_title, tl!("Next Chapter")) {
                    action = Some("next");
                }
            });
            ui.horizontal(|ui| {
                if transport_button(ui, Icon::GoToOut, in_title, tl!("Run the End Action")) {
                    action = Some("finish");
                }
                let Some(preview) = self.project_preview.as_mut() else {
                    return;
                };
                let field = crate::widgets::Text::singleline(&mut preview.chapter_text)
                    .label(tl!("Go to Chapter"))
                    .desired_width(32.0)
                    .hint_text(
                        self.preview
                            .title
                            .map(|(_, chapter)| chapter.to_string())
                            .unwrap_or_default(),
                    )
                    .enabled(in_title)
                    .show(ui);
                let entered = field.submitted();
                if (transport_button(ui, Icon::ChevronRight, in_title, tl!("Go to Chapter"))
                    || entered)
                    && !preview.chapter_text.trim().is_empty()
                {
                    action = Some("chapter");
                }
            });
        });
        match action {
            Some(key @ ("previous" | "next")) => self.press_preview_key(key),
            Some("chapter") => {
                let text = self
                    .project_preview
                    .as_mut()
                    .map(|preview| std::mem::take(&mut preview.chapter_text))
                    .unwrap_or_default();
                match text.trim().parse::<u16>() {
                    Ok(_)
                        if [UserOp::ChapterPlay, UserOp::TimeSearch]
                            .iter()
                            .any(|operation| self.preview.prohibits(*operation)) => {}
                    Ok(chapter) => {
                        self.preview_paused = false;
                        if let Some(state) =
                            self.run_query("preview.chapter", json!({ "chapter": chapter }))
                        {
                            self.preview = parse_preview_state(&state);
                        }
                    }
                    Err(_) => self.status = tl!("Enter a chapter number").to_owned(),
                }
            }
            // M6.1659: before, what the disc prohibits was done.
            Some("stop") if self.preview.prohibits(UserOp::Stop) => {}
            Some("pause") if self.preview.prohibits(UserOp::Pause) => {}
            Some("stop") => {
                self.preview_paused = false;
                self.close_preview();
            }
            Some("pause") => self.preview_paused = true,
            Some("play") if stopped => {
                // 止めたあとの再生: ファーストプレイからもう一度。
                self.open_project_preview(json!({}));
            }
            Some("play") => {
                self.preview_paused = false;
                self.preview_resume = self.preview_position();
                self.preview_playback = None;
            }
            Some("finish") => {
                self.preview_paused = false;
                self.send_remote(RemoteKey::Finish);
            }
            _ => {}
        }
    }

    /// プレビューが止まっているか: 閉じた（停止ボタン）か、ディスクが止まった（エンドアクションが停止など）。
    fn preview_stopped(&self) -> bool {
        !self.preview.open || (self.preview.menu.is_none() && self.preview.title.is_none())
    }

    /// プレビューの窓でのキー: 矢印と Enter はリモコン、Space は一時停止 / 再生（文字の入力中は奪わない）。M6.1002:
    /// Encore のヘルプのほかのキーも。Home / Insert / End は タイトル / メニュー / エンドアクションのボタン、
    /// Ctrl+← / Ctrl+→ は前 / 次のチャプター、1〜9 はその番号のボタン、Ctrl+= / Ctrl+-（テンキーは + / -）は拡大率。
    fn preview_keyboard(&mut self, ui: &mut Ui) {
        if ui.ctx().memory(|memory| memory.focused().is_some()) {
            return;
        }
        let steps = preview_zoom_key(ui);
        if steps != 0
            && let Some(open) = self.project_preview.as_mut()
        {
            // (M6.1742: a step for each press.)
            for _ in 0..steps.unsigned_abs() {
                open.zoom = stepped_zoom(open.zoom, steps > 0);
            }
        }
        if !self.preview.open {
            return;
        }
        let command = egui::Modifiers::COMMAND;
        // (M6.1742: a chapter for each press.)
        let chapter = [
            (egui::Key::ArrowLeft, "previous"),
            (egui::Key::ArrowRight, "next"),
        ]
        .into_iter()
        .map(|(key, name)| {
            let times = ui.input_mut(|input| crate::panel_keys::presses(input, command, key));
            (name, times)
        })
        .find(|(_, times)| *times > 0);
        if let Some((key, times)) = chapter.filter(|_| self.preview.title.is_some()) {
            for _ in 0..times {
                self.press_preview_key(key);
            }
        }
        let pressed = |key| ui.input(|input| !input.modifiers.command && input.key_pressed(key));
        let digit = [
            (egui::Key::Num1, "1"),
            (egui::Key::Num2, "2"),
            (egui::Key::Num3, "3"),
            (egui::Key::Num4, "4"),
            (egui::Key::Num5, "5"),
            (egui::Key::Num6, "6"),
            (egui::Key::Num7, "7"),
            (egui::Key::Num8, "8"),
            (egui::Key::Num9, "9"),
        ]
        .into_iter()
        .find(|(key, _)| pressed(*key))
        .map(|(_, digit)| digit);
        let menu = self.preview.menu.is_some() || self.preview.popup.is_some();
        if let Some(digit) = digit.filter(|_| menu) {
            self.press_preview_key(digit);
        }
        let remote = [
            (egui::Key::ArrowUp, RemoteKey::Up),
            (egui::Key::ArrowDown, RemoteKey::Down),
            (egui::Key::ArrowLeft, RemoteKey::Left),
            (egui::Key::ArrowRight, RemoteKey::Right),
            (egui::Key::Enter, RemoteKey::Enter),
            (egui::Key::Home, RemoteKey::Title),
            (egui::Key::Insert, RemoteKey::Menu),
            (egui::Key::End, RemoteKey::Finish),
        ]
        .into_iter()
        .find(|(key, _)| pressed(*key))
        .map(|(_, remote)| remote)
        // As the buttons of the bar can be pressed: the end action belongs to a title (M6.1670: Menu works in a menu
        // too).
        .filter(|remote| match remote {
            RemoteKey::Finish => self.preview.title.is_some(),
            _ => true,
        });
        let space = pressed(egui::Key::Space);
        if let Some(key) = remote {
            // M6.1742: an arrow for each press (as a remote's pressed one by one); the others once.
            let arrow = match key {
                RemoteKey::Up => Some(egui::Key::ArrowUp),
                RemoteKey::Down => Some(egui::Key::ArrowDown),
                RemoteKey::Left => Some(egui::Key::ArrowLeft),
                RemoteKey::Right => Some(egui::Key::ArrowRight),
                _ => None,
            };
            let times = arrow.map_or(1, |arrow| {
                let times = ui.input(|input| input.num_presses(arrow));
                times.clamp(1, crate::panel_keys::MOST_PRESSES)
            });
            for _ in 0..times {
                self.press_remote(key);
            }
        } else if space && self.preview.title.is_some() {
            if self.preview_paused {
                self.preview_paused = false;
                self.preview_resume = self.preview_position();
                self.preview_playback = None;
            } else if !self.preview.prohibits(UserOp::Pause) {
                self.preview_paused = true;
            }
        }
    }

    /// A key of the remote, by its button in the window or its key on the keyboard: a paused title plays on (M6.1621: from
    /// where it was, also when the key leaves it there).
    ///
    /// M6.1659: a key that the disc prohibits does nothing (a paused title stays so).
    pub(crate) fn press_remote(&mut self, key: RemoteKey) {
        if self.preview.prohibits_key(key) {
            return;
        }
        self.preview_paused = false;
        self.send_remote(key);
    }

    /// A key of the player's remote that has no button of its own in [`RemoteKey`]: the chapters, the digits.
    fn press_preview_key(&mut self, key: &str) {
        let operation = match key {
            "next" => UserOp::NextChapter,
            "previous" => UserOp::PreviousChapter,
            _ => UserOp::ButtonSelect,
        };
        if self.preview.prohibits(operation) {
            return;
        }
        self.preview_paused = false;
        self.forget_preview_next();
        if let Some(state) = self.run_query("preview.key", json!({ "key": key })) {
            self.preview = parse_preview_state(&state);
        }
    }

    /// Closes the Project Preview as its window's close box does (the manual's screenshot script, M15.1).
    pub(crate) fn close_project_preview_window(&mut self, ctx: &Context) {
        self.exit_project_preview(ctx, Exit::Return);
    }

    /// プレビューを閉じる。ここで終了なら見ている項目を開き（タイトルはその時刻）、戻るなら開く前の選択へ。
    fn exit_project_preview(&mut self, ctx: &Context, exit: Exit) {
        let Some(open) = self.project_preview.take() else {
            return;
        };
        let here = match exit {
            Exit::Here => self.preview_here(),
            Exit::Return => None,
        };
        self.preview_paused = false;
        self.preview_resume = None;
        self.close_preview();
        match here {
            Some((selection, seconds)) => {
                self.select(selection);
                if let (Selection::Timeline(id), Some(seconds)) = (selection, seconds) {
                    crate::timeline_view::set_playhead_seconds(ctx, id, seconds);
                }
            }
            None => self.select(open.return_to),
        }
    }

    /// 見ている項目: メニュー、タイムライン（今の時刻）。
    fn preview_here(&self) -> Option<(Selection, Option<f64>)> {
        if let Some(menu) = &self.preview.menu {
            return self
                .menu_for_pgcn(menu.pgcn)
                .map(|id| (Selection::Menu(id), None));
        }
        let (title, _) = self.preview.title?;
        match title_kind(self.previewed(), title)? {
            // (A button's transition is a title of the disc, no item of the project. M6.1375: a slideshow or a chapter
            // playlist with nothing to play is a timeline there, with its number.)
            TitleKind::Timeline(id) => {
                let project = &self.session.project;
                if project.timeline(id).is_some() {
                    Some((Selection::Timeline(id), self.preview_position()))
                } else if project.slideshow(id.0).is_some() {
                    Some((Selection::Slideshow(id.0), None))
                } else {
                    let list = project.chapter_playlists.get(&id.0);
                    list.map(|_| (Selection::ChapterPlaylist(id.0), None))
                }
            }
            TitleKind::Slideshow(id) => Some((Selection::Slideshow(id), None)),
            TitleKind::ChapterPlaylist(id) => Some((Selection::ChapterPlaylist(id), None)),
        }
    }
}

/// How many steps larger (positive) or smaller the keys pressed this pass make the preview's picture: Ctrl+= and Ctrl+-,
/// or `+` and `-` alone (the numeric keypad's, as egui tells no keypad from the main keys). M6.1742: a step for each press
/// (it was one step however many times they were pressed in a pass, and the first of the keys pressed said which way).
fn preview_zoom_key(ui: &Ui) -> i32 {
    let (command, none) = (egui::Modifiers::COMMAND, egui::Modifiers::NONE);
    [
        (command, egui::Key::Equals, 1),
        (command, egui::Key::Plus, 1),
        (none, egui::Key::Plus, 1),
        (command, egui::Key::Minus, -1),
        (none, egui::Key::Minus, -1),
    ]
    .into_iter()
    .map(|(modifiers, key, step)| {
        let times = ui.input_mut(|input| crate::panel_keys::presses(input, modifiers, key));
        step * i32::try_from(times).unwrap_or(0)
    })
    .sum::<i32>()
    .clamp(-MOST_ZOOMS, MOST_ZOOMS)
}

/// M6.1742: the most steps of [`preview_zoom_key`] a pass goes (more than [`PREVIEW_ZOOMS`] has).
const MOST_ZOOMS: i32 = 16;

/// The magnification of [`PREVIEW_ZOOMS`] next to `zoom`, larger or smaller.
fn stepped_zoom(zoom: MonitorZoom, larger: bool) -> MonitorZoom {
    let percent = |zoom: MonitorZoom| match zoom {
        MonitorZoom::Percent(percent) => percent,
        MonitorZoom::Fit => 100,
    };
    let now = percent(zoom);
    let beyond = PREVIEW_ZOOMS.into_iter().filter(|choice| {
        if larger {
            percent(*choice) > now
        } else {
            percent(*choice) < now
        }
    });
    let next = if larger {
        beyond.min_by_key(|choice| percent(*choice))
    } else {
        beyond.max_by_key(|choice| percent(*choice))
    };
    next.unwrap_or(zoom)
}

/// The item box's ground and edge (M6.514).
const INFO_BOX: crate::theme::Shade =
    crate::theme::Shade::gray(108, 206).role(ColorToken::SurfaceRaised);
const INFO_EDGE: crate::theme::Shade =
    crate::theme::Shade::gray(136, 172).role(ColorToken::LineBorder);
/// The arrow pad: its ring, its edge, the Enter button in the middle (and under the pointer).
const PAD_RING: crate::theme::Shade =
    crate::theme::Shade::gray(82, 214).role(ColorToken::SurfaceControl);
const PAD_EDGE: crate::theme::Shade =
    crate::theme::Shade::gray(34, 150).role(ColorToken::LineControlEdge);
const PAD_ENTER: crate::theme::Shade =
    crate::theme::Shade::gray(112, 236).role(ColorToken::SurfaceKnob);
const PAD_LIT: crate::theme::Shade =
    crate::theme::Shade::gray(140, 250).role(ColorToken::StateHover);

/// Which part of the arrow pad centred on `center` (outer radius `outer`, Enter's radius `inner`) is at `offset`
/// from its centre: Enter in the middle, else the arrow of the quarter it is in; `None` outside the pad.
fn pad_part(offset: egui::Vec2, outer: f32, inner: f32) -> Option<RemoteKey> {
    let distance = offset.length();
    if distance > outer {
        return None;
    }
    if distance <= inner {
        return Some(RemoteKey::Enter);
    }
    Some(if offset.x.abs() > offset.y.abs() {
        if offset.x > 0.0 {
            RemoteKey::Right
        } else {
            RemoteKey::Left
        }
    } else if offset.y > 0.0 {
        RemoteKey::Down
    } else {
        RemoteKey::Up
    })
}

/// The remote's arrows and Enter as one round pad (M6.514, as the remote in Encore's preview; DiscCraft's own
/// drawing): a ring with an arrow at each quarter and a round Enter button in the middle. The key pressed.
fn arrow_pad(ui: &mut Ui, enabled: bool) -> Option<RemoteKey> {
    // The pad is ARROW_PAD square.
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ARROW_PAD, ARROW_PAD), sense);
    let response = response.named(tl!("Arrows and Enter of the remote"), (enabled, false));
    let center = rect.center();
    let outer = ARROW_PAD / 2.0 - 1.0;
    let inner = outer * 0.4;
    let under = response
        .hover_pos()
        .filter(|_| enabled)
        .and_then(|pos| pad_part(pos - center, outer, inner));
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let faded = |color: egui::Color32| {
            if enabled {
                color
            } else {
                color.gamma_multiply(0.45)
            }
        };
        painter.circle(
            center,
            outer,
            faded(PAD_RING.get()),
            egui::Stroke::new(crate::theme::HAIRLINE, PAD_EDGE.get()),
        );
        let arrow = faded(crate::theme::TEXT.get());
        let lit = crate::theme::TEXT_STRONG.get();
        for (key, direction) in [
            (RemoteKey::Up, egui::vec2(0.0, -1.0)),
            (RemoteKey::Right, egui::vec2(1.0, 0.0)),
            (RemoteKey::Down, egui::vec2(0.0, 1.0)),
            (RemoteKey::Left, egui::vec2(-1.0, 0.0)),
        ] {
            let at = center + direction * ((inner + outer) / 2.0 + 1.0);
            let across = egui::vec2(-direction.y, direction.x);
            let points = vec![
                at + direction * 4.0,
                at - direction * 3.0 + across * 4.5,
                at - direction * 3.0 - across * 4.5,
            ];
            let color = if under == Some(key) { lit } else { arrow };
            painter.add(egui::Shape::convex_polygon(
                points,
                color,
                egui::Stroke::NONE,
            ));
        }
        let enter = if under == Some(RemoteKey::Enter) {
            PAD_LIT.get()
        } else {
            faded(PAD_ENTER.get())
        };
        painter.circle(
            center,
            inner - 2.0,
            enter,
            egui::Stroke::new(crate::theme::HAIRLINE, PAD_EDGE.get()),
        );
    }
    let response = response.tip(match under {
        Some(RemoteKey::Enter) => tl!("Enter"),
        Some(RemoteKey::Up) => tl!("Up"),
        Some(RemoteKey::Down) => tl!("Down"),
        Some(RemoteKey::Left) => tl!("Left"),
        Some(RemoteKey::Right) => tl!("Right"),
        _ => tl!("Arrows and Enter of the remote"),
    });
    if !response.clicked() {
        return None;
    }
    response
        .interact_pointer_pos()
        .and_then(|pos| pad_part(pos - center, outer, inner))
}

/// 操作バーの小さなアイコンのボタン。押されたか。
fn transport_button(ui: &mut Ui, icon: Icon, enabled: bool, tip: &str) -> bool {
    let response = ui
        .add_enabled_ui(enabled, |ui| {
            crate::icons::icon_button(ui, icon, tip, false)
        })
        .inner;
    enabled && response.clicked()
}

/// 題番号のタイトルの名前。番号は `disc`（ディスクにあるとおりのプロジェクト）のもの、名前は `project` の今のもの。
/// M6.1406: the timeline whose title's frames the times of title `title` of `disc` count: its own, or a chapter
/// playlist's master (none for a slideshow's).
fn title_timeline(
    disc: &disccraft_project::Project,
    title: u8,
) -> Option<disccraft_project::TimelineId> {
    match title_kind(disc, title)? {
        TitleKind::Timeline(id) => Some(id),
        TitleKind::ChapterPlaylist(id) => disc.chapter_playlists.get(&id).map(|list| list.timeline),
        TitleKind::Slideshow(_) => None,
    }
}

fn title_name(
    disc: &disccraft_project::Project,
    project: &disccraft_project::Project,
    title: u8,
) -> String {
    let name = match title_kind(disc, title) {
        Some(TitleKind::Timeline(id)) => {
            let timeline = project.timeline(id).or_else(|| disc.timeline(id));
            timeline.map(|timeline| timeline.name.clone())
        }
        Some(TitleKind::Slideshow(id)) => project.slideshow(id).map(|show| show.name.clone()),
        Some(TitleKind::ChapterPlaylist(id)) => {
            let list = project.chapter_playlists.get(&id);
            list.map(|list| list.name.clone())
        }
        None => None,
    };
    name.unwrap_or_else(|| tlf!("Title {n}", n = title))
}

/// What `preview.open` says is left off the disc, in the window's words (M6.1168). `None`: nothing.
fn left_off_text(state: &Value) -> Option<String> {
    let left = state.get("leftOff")?.as_array()?.iter();
    let names: Vec<String> = left
        .filter_map(|left| Some(left.get("name")?.as_str()?.to_owned()))
        .collect();
    (!names.is_empty()).then(|| {
        tlf!(
            "Left off the disc, as nothing leads there and it would stop the build: {names}",
            names = crate::build_panel::names_text(&names)
        )
    })
}

/// How the rendering of the motion menu the preview shows stands.
enum MotionRendering {
    /// It plays.
    Done,
    /// It is not rendered: its still picture is shown.
    Missing,
    /// It is being rendered, so many percent of it (not known at first).
    Running(Option<u32>),
}

/// How soon the picture of a motion menu is looked at again.
const MENU_PASS: std::time::Duration = std::time::Duration::from_millis(15);
/// The least a play of a menu lasts, seconds: a few pictures.
const SHORTEST_PLAY: f64 = 0.1;

/// A menu on screen in the project preview: a rendered motion menu playing (M6.334), or (M6.1538) a still picture whose
/// time goes by.
pub(crate) struct MotionPlay {
    /// The preview's PGC it plays on, and its menu.
    pgcn: u16,
    menu: disccraft_project::MenuId,
    /// Which play of a menu it is, as the navigation counts them (`None`: it does not).
    number: Option<u64>,
    /// Whether it is a motion menu.
    moves: bool,
    /// When it started, whether its player has come to its end, and why that stopped, when it could not go on (M6.1576: or why
    /// a picture of it could not be made, and it went on), to be said.
    began: std::time::Instant,
    over: bool,
    failed: Option<String>,
    /// The rendered video (`None`: not rendered, the still is shown).
    path: Option<std::path::PathBuf>,
    player: Option<disccraft_engine::Player>,
    /// The menu's sound (M6.1146): its file, and where in it one play of the menu ends.
    sound: Option<(std::path::PathBuf, Option<f64>)>,
    out: Option<crate::audio_out::AudioOut>,
    texture: Option<egui::TextureHandle>,
    /// Where each play after the first starts (the menu's loop point), seconds.
    loop_from: f64,
    fps: f64,
    size: (u32, u32),
    /// How long the menu is, seconds, when the project knows that; where this play of it started, and the time of the
    /// picture shown.
    seconds: Option<f64>,
    from: f64,
    shown: Option<f64>,
    /// M6.1528: this play made ready, the rate its sound is decoded at and where it starts.
    next: Option<(disccraft_engine::Player, Option<u32>, f64)>,
    /// M6.1684: when it was made ready, until its first picture was seen to be there ([`PreviewLooks::took`]).
    made: Option<std::time::Instant>,
    /// M6.1684: its sound was given to follow on the output of what plays before it ([`sound_follows`]), and so may be those of
    /// the plays made ready after it ([`DiscCraftApp::make_menu_plays_ready`]): it goes on there as it is.
    given: bool,
    /// What comes after it, once that was looked at to be made ready.
    goes_on: Option<crate::preview_playback::NextUp>,
}

/// M6.1684: how the window looks at what the preview plays, for the plays of menus made ready ahead
/// ([`DiscCraftApp::make_menu_plays_ready`]), as the Monitor's (M6.1674, M6.1682).
#[derive(Default)]
pub(crate) struct PreviewLooks {
    /// When it last looked (`None`: not while it was paused, or showed a still menu).
    looked: Option<std::time::Instant>,
    /// The longest it went without looking, kept for [`READY_AHEAD`] seconds after it (unless a longer one comes), and when.
    gap: f64,
    gap_at: Option<std::time::Instant>,
    /// The longest that a play made ready took to have its first picture, seconds.
    took: f64,
}

impl PreviewLooks {
    /// It looks now.
    fn look(&mut self) {
        let now = std::time::Instant::now();
        if let Some(before) = self.looked.replace(now) {
            let gap = now.saturating_duration_since(before).as_secs_f64();
            let since = |at: std::time::Instant| now.saturating_duration_since(at).as_secs_f64();
            let kept = self.gap_at.is_some_and(|at| since(at) < READY_AHEAD);
            if gap >= self.gap || !kept {
                (self.gap, self.gap_at) = (gap, Some(now));
            }
        }
    }
}

impl MotionPlay {
    /// The PGC and the menu it is of.
    fn shows(&self) -> (u16, disccraft_project::MenuId) {
        (self.pgcn, self.menu)
    }

    /// The same menu, not started yet.
    fn again(&self) -> Self {
        Self {
            path: self.path.clone(),
            sound: self.sound.clone(),
            player: None,
            out: None,
            texture: None,
            shown: None,
            over: false,
            failed: None,
            next: None,
            made: None,
            given: false,
            goes_on: None,
            ..*self
        }
    }

    /// M6.1684: says whether its sound was given to follow on the output of what plays before it.
    pub(crate) fn given_as(&mut self, given: bool) {
        self.given = given;
    }

    /// M6.1684: the number of the play it is, as the navigation tells of it (`None`: it does not), before it starts.
    pub(crate) fn told_as(&mut self, number: Option<u64>) {
        self.number = number;
    }

    /// M6.1684: the play of a menu made ready after it, and its output.
    fn menu_next(&mut self) -> Option<(&mut Self, Option<&crate::audio_out::AudioOut>)> {
        let next = self.goes_on.as_mut()?.menu.as_deref_mut()?;
        Some((next, self.out.as_ref()))
    }

    /// M6.1684: the last of it and the plays of menus made ready after it, one after the other, how many they are, and how
    /// long they play from where each was made ready, seconds. `made`: the longest that one made ready took to have its first
    /// picture (and it is not taken again), and that one still to come has taken so far.
    fn last_ready(&mut self, made: &mut (f64, f64)) -> (&mut Self, usize, f64) {
        if let Some(at) = self.made {
            let since = at.elapsed().as_secs_f64();
            if self
                .next
                .as_ref()
                .is_some_and(|(player, ..)| player.is_ready())
            {
                made.0 = made.0.max(since);
                self.made = None;
            } else {
                made.1 = made.1.max(since);
            }
        }
        let length = self.ready().map_or(0.0, |(_, length)| length);
        match self.goes_on {
            Some(crate::preview_playback::NextUp {
                menu: Some(ref mut after),
                ..
            }) => {
                let (last, count, rest) = after.last_ready(made);
                (last, count + 1, length + rest)
            }
            _ => (self, 1, length),
        }
    }

    /// M6.1684: the last of it and the plays of menus made ready after it.
    fn last_mut(&mut self) -> &mut Self {
        match self.goes_on {
            Some(crate::preview_playback::NextUp {
                menu: Some(ref mut after),
                ..
            }) => after.last_mut(),
            _ => self,
        }
    }

    /// M6.1684: how many they are.
    #[cfg(test)]
    fn count_ready(&self) -> usize {
        match &self.goes_on {
            Some(crate::preview_playback::NextUp {
                menu: Some(after), ..
            }) => after.count_ready() + 1,
            _ => 1,
        }
    }

    /// M6.1684: `after` comes after the last of it and the plays made ready after it, with its sound given to follow that one's
    /// on `out`.
    fn followed_by(
        &mut self,
        out: Option<&crate::audio_out::AudioOut>,
        mut after: crate::preview_playback::NextUp,
    ) {
        let last = self.last_mut();
        let length = last.ready().map_or(0.0, |(_, length)| length);
        let given = after
            .player()
            .is_some_and(|ready| sound_follows(out, length, ready));
        after.given(given);
        last.goes_on = Some(after);
    }

    /// Where in the menu it is, seconds: the picture shown, or by the clock.
    fn place(&self) -> f64 {
        match &self.player {
            Some(_) => self.shown.unwrap_or(self.from),
            None => self.from + self.began.elapsed().as_secs_f64(),
        }
    }

    /// What was made ready to come after it is not what does any more.
    pub(crate) fn forget_next(&mut self) {
        if let (Some(_), Some(out)) = (self.goes_on.take(), &self.out) {
            out.alone();
        }
    }

    /// Whether it has come to `end`, seconds.
    fn is_over(&self, end: f64) -> bool {
        match &self.player {
            Some(_) => self.over,
            None => self.began.elapsed().as_secs_f64() >= (end - self.from).max(SHORTEST_PLAY),
        }
    }

    /// Takes the pictures that are due from the player.
    fn show_pictures(&mut self, ctx: &Context) {
        let Some(player) = &self.player else {
            return;
        };
        let (frame, status) = player.poll();
        // M6.1576: a picture that could not be made: the one before it stays up, and the menu goes on; said once.
        if let Some(error) = player.take_unmade() {
            self.failed = Some(error);
        }
        if let Some(frame) = frame {
            let (width, height) = (frame.width as usize, frame.height as usize);
            self.shown = Some(frame.seconds);
            if frame.rgb.len() == width * height * 3 {
                let image = egui::ColorImage::from_rgb([width, height], &frame.rgb);
                match self.texture.as_mut() {
                    Some(texture) => texture.set(image, egui::TextureOptions::LINEAR),
                    None => {
                        self.texture = Some(ctx.load_texture(
                            "preview_motion_menu",
                            image,
                            egui::TextureOptions::LINEAR,
                        ));
                    }
                }
            }
        }
        self.over = status == disccraft_engine::PlayerStatus::Ended;
        if let disccraft_engine::PlayerStatus::Failed(error) = status {
            self.failed = Some(error);
            // (Its time goes on by the clock.)
            self.from = self.place();
            self.began = std::time::Instant::now();
            self.player = None;
            self.out = None;
        }
    }

    /// Plays the rendered menu from `from` seconds into it, with the menu's sound from the same place, after `before` (M6.1521:
    /// on its output; M6.1528: and from its end on, when this play was made ready). Nothing is played for a menu that is not
    /// rendered.
    ///
    /// # Errors
    ///
    /// Why the sound is not heard; the picture plays without it.
    fn start(&mut self, from: f64, mut before: Option<Ended>) -> Result<(), String> {
        (self.player, self.out, self.shown) = (None, None, None);
        self.from = from;
        (self.began, self.over) = (std::time::Instant::now(), false);
        let next = self.next.take();
        let Some(path) = self.path.clone() else {
            return Ok(());
        };
        let device = self
            .sound
            .as_ref()
            .map(|_| crate::audio_out::AudioDevice::open_default());
        let (device, failed) = match device {
            Some(Ok(device)) => (Some(device), None),
            Some(Err(message)) => (None, Some(message)),
            None => (None, None),
        };
        let rate = device.as_ref().map(crate::audio_out::AudioDevice::rate);
        let next = next.filter(|(_, ready, at)| *ready == rate && (at - from).abs() < 1e-6);
        // M6.1684: its sound was given to follow on the output it comes on, and so may be those of the plays made ready after
        // it: the output goes on as it is (a play of it would let go of those). Else those are made ready again.
        let on = before.as_ref().and_then(|before| before.out.as_ref());
        let on = on
            .zip(device.as_ref())
            .is_some_and(|(out, device)| out.is_on(device));
        let given = on && self.given && next.is_some();
        if !given {
            self.goes_on = None;
        }
        // M6.1635: after a title or a play that ended, what is left of its sound is heard before that of this play, which was not
        // made ready (as after a clip, M6.1632). It was cut off where the output was.
        let after = next.is_none()
            && before
                .as_ref()
                .is_some_and(|before| before.player.is_some());
        let out = Ended::output(&mut before, next.is_some() || after);
        let player = next.map_or_else(|| self.player_of(path, from, rate), |(player, ..)| player);
        let played = match (device, player.audio()) {
            (Some(_), Some(_)) if given => Ok(out),
            (Some(device), Some(feed)) => device.play_on_as(feed, out, after).map(Some),
            _ => Ok(None),
        };
        if let Ok(Some(out)) = &played
            && !given
        {
            out.ends(self.length(from));
        }
        Ended::go_on(before, &player);
        self.player = Some(player);
        self.out = played?;
        failed.map_or(Ok(()), Err)
    }

    /// The time in it of the picture shown.
    #[cfg(test)]
    pub(crate) fn shown(&self) -> Option<f64> {
        self.shown
    }

    #[cfg(test)]
    pub(crate) fn plays(&self) -> bool {
        self.player.is_some()
    }

    /// How long a play from `from` seconds on is (0 when that is not known).
    fn length(&self, from: f64) -> f64 {
        self.seconds
            .map_or(0.0, |seconds| (seconds - from).max(0.0))
    }

    /// What this play leaves for the next, `left` when its last pictures are still to come.
    fn ended(&mut self, left: bool) -> Ended {
        Ended {
            player: self.player.take(),
            out: self.out.take(),
            length: self.length(self.from),
            ready: None,
            left,
        }
    }

    /// Its output, when it is left for a title. M6.1538: its decoder ends on its own, as what comes is of another file: it was
    /// waited for (0.015 s) before the title was opened.
    pub(crate) fn into_out(self) -> Option<crate::audio_out::AudioOut> {
        if let Some(player) = self.player {
            player.leave();
        }
        self.out
    }

    /// M6.1528: makes its play from `from` seconds on ready, its sound for an output of `rate` (`None`: not known, nothing
    /// sounds now).
    pub(crate) fn ready_from(&mut self, from: f64, rate: Option<u32>) {
        // (Not one of less than a few pictures.)
        let Some(path) = self
            .path
            .clone()
            .filter(|_| self.length(from) >= SHORTEST_PLAY)
        else {
            return;
        };
        let rate = self.sound.as_ref().and_then(|_| {
            rate.or_else(|| {
                let device = crate::audio_out::AudioDevice::open_default().ok()?;
                Some(device.rate())
            })
        });
        self.next = Some((self.player_of(path, from, rate), rate, from));
        self.made = Some(std::time::Instant::now());
    }

    /// Its play, when it was made ready, and how long that is.
    pub(crate) fn ready(&self) -> Option<(&disccraft_engine::Player, f64)> {
        let (player, _, from) = self.next.as_ref()?;
        Some((player, self.length(*from)))
    }

    /// Whether this play was over a while ago, its last pictures still to come, and the next is ready (as in the Monitor,
    /// M6.1521).
    fn is_left_behind(&self) -> bool {
        let length = self.length(self.from);
        let over = |player: &disccraft_engine::Player| player.over_for(length) > LEFT_BEHIND;
        let ready = self
            .goes_on
            .as_ref()
            .is_some_and(|next| next.player().is_some());
        ready && length > 0.0 && self.player.as_ref().is_some_and(over)
    }

    /// The player, kept back, of the rendered menu at `path` from `from` seconds into it, with its sound for an output of `rate`
    /// samples a second.
    fn player_of(
        &self,
        path: std::path::PathBuf,
        from: f64,
        rate: Option<u32>,
    ) -> disccraft_engine::Player {
        let audio = self.sound.clone().zip(rate).map(|((path, until), rate)| {
            disccraft_engine::PlayerAudio {
                path,
                rate,
                from: None,
                // (A hair more: the whole frame that the menu ends on.)
                until: until.map(|until| until + 1e-6),
                parts: Vec::new(),
                stream: 0,
            }
        });
        disccraft_engine::Player::start_ready(
            (Some(path), audio),
            (from, None, false),
            (self.fps, None),
            Some(self.size),
            1.0,
        )
    }
}

/// The sound of `menu` on the disc: the file of its audio (a video's own sound when that is its audio). `None` for a silent
/// menu, as a menu without audio is whatever its background sounds like.
fn menu_sound(
    project: &disccraft_project::Project,
    menu: &disccraft_project::Menu,
) -> Option<std::path::PathBuf> {
    let asset = project.assets.get(&menu.audio?)?;
    Some(std::path::PathBuf::from(asset.path.as_str()))
}

#[cfg(test)]
mod popup_tests {
    use super::matte;

    /// Opaque pixels keep their colour; the see-through background becomes transparent; a half-opaque grey keeps
    /// its colour at half the opacity.
    #[test]
    fn the_matte_finds_colour_and_opacity() {
        // Opaque red, transparent, and grey 200 at 50 % (100 over black, 100 + 127 over white).
        let black = [255, 0, 0, 0, 0, 0, 100, 100, 100];
        let white = [255, 0, 0, 255, 255, 255, 227, 227, 227];
        let rgba = matte(&black, &white);
        assert_eq!(rgba.get(0..4), Some(&[255, 0, 0, 255][..]));
        assert_eq!(rgba.get(4..8), Some(&[0, 0, 0, 0][..]));
        assert_eq!(rgba.get(11), Some(&128));
        assert!(rgba.get(8).is_some_and(|grey| grey.abs_diff(199) <= 1));
        // Odd lengths do not panic.
        assert_eq!(matte(&[1, 2], &[3, 4]), Vec::<u8>::new());
    }
}

#[cfg(test)]
mod zoom_key_tests {
    use egui::{Key, Modifiers};

    /// M6.1742: the preview's zoom keys pressed several times in one pass (quickly one after another, which a busy window
    /// gets in one pass) are as many steps, the two ways adding up, at most `MOST_ZOOMS`. (They were a step, the way of the
    /// first key found.)
    #[test]
    fn the_zoom_keys_pressed_again_in_a_pass_are_as_many_steps() {
        let steps = |keys: &[(Modifiers, Key)]| {
            let ctx = egui::Context::default();
            let events = keys
                .iter()
                .flat_map(|(modifiers, key)| {
                    [true, false].map(|pressed| egui::Event::Key {
                        key: *key,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: *modifiers,
                    })
                })
                .collect();
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let mut found = 0;
            let mut output = ctx.run_ui(input, |ui| found = super::preview_zoom_key(ui));
            output.textures_delta.clear();
            found
        };
        let (none, command) = (Modifiers::NONE, Modifiers::COMMAND);
        assert_eq!(steps(&[(none, Key::Plus)]), 1);
        assert_eq!(steps(&[(none, Key::Plus); 3]), 3);
        assert_eq!(
            steps(&[
                (command, Key::Equals),
                (command, Key::Minus),
                (none, Key::Minus)
            ]),
            -1
        );
        assert_eq!(steps(&[(none, Key::Minus); 20]), -super::MOST_ZOOMS);
        assert_eq!(steps(&[]), 0);
    }
}

#[cfg(test)]
mod pad_tests {
    use super::pad_part;
    use crate::monitor::RemoteKey;
    use egui::vec2;

    /// M6.514: the round pad's middle is Enter, each quarter its arrow, and outside it nothing.
    #[test]
    fn the_pad_is_split_into_enter_and_four_arrows() {
        let (outer, inner) = (30.0, 12.0);
        assert_eq!(
            pad_part(vec2(0.0, 0.0), outer, inner),
            Some(RemoteKey::Enter)
        );
        assert_eq!(
            pad_part(vec2(5.0, -6.0), outer, inner),
            Some(RemoteKey::Enter)
        );
        assert_eq!(
            pad_part(vec2(2.0, -20.0), outer, inner),
            Some(RemoteKey::Up)
        );
        assert_eq!(
            pad_part(vec2(-3.0, 22.0), outer, inner),
            Some(RemoteKey::Down)
        );
        assert_eq!(
            pad_part(vec2(-25.0, 4.0), outer, inner),
            Some(RemoteKey::Left)
        );
        assert_eq!(
            pad_part(vec2(18.0, 9.0), outer, inner),
            Some(RemoteKey::Right)
        );
        assert_eq!(pad_part(vec2(25.0, 25.0), outer, inner), None);
    }
}

#[cfg(test)]
mod bar_rest_tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::{BAR_WINDOW, BarRest, FULL_SCREEN_WINDOW, lies_over};
    use egui::{ViewportId, pos2, vec2};
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use std::rc::Rc;

    /// M6.1142: over the picture the bar goes after three seconds in which nothing was touched, never while it is in
    /// use, and comes back with a touch; beside the picture it stays.
    #[test]
    fn the_bar_goes_when_nothing_is_touched_and_comes_back() {
        let mut rest = BarRest {
            over: true,
            ..BarRest::default()
        };
        assert_eq!(rest.step(10.0), (true, Some(3.0)));
        assert_eq!(rest.step(12.0), (true, Some(1.0)));
        assert_eq!(rest.step(13.0), (false, None));
        assert_eq!(rest.step(60.0), (false, None));
        rest.stirred = true;
        assert_eq!(rest.step(61.0), (true, Some(3.0)));
        rest.in_use = true;
        assert_eq!(rest.step(90.0), (true, Some(3.0)));
        rest.in_use = false;
        assert!(rest.step(92.9).0);
        assert!(!rest.step(93.1).0);
        rest.over = false;
        assert_eq!(rest.step(200.0), (true, None));
        assert_eq!(rest.step(300.0), (true, None));
    }

    /// A window over the display's edge is over it; one beside it, or only its border, is not.
    #[test]
    fn the_bars_window_is_over_the_display_it_is_on() {
        let display = disccraft_platform::Display {
            x: 1920,
            y: 0,
            width: 1920,
            height: 1080,
            primary: false,
        };
        let at = |x: f32, y: f32| egui::Rect::from_min_size(pos2(x, y), vec2(800.0, 150.0));
        assert!(lies_over(at(2000.0, 100.0), 1.0, display));
        assert!(lies_over(at(1800.0, 100.0), 1.0, display));
        assert!(!lies_over(at(1000.0, 100.0), 1.0, display));
        assert!(!lies_over(at(1125.0, 100.0), 1.0, display));
        // In points of a display at 150 %.
        assert!(lies_over(at(1300.0, 100.0), 1.5, display));
        assert!(!lies_over(at(2600.0, 100.0), 1.5, display));
    }

    /// The preview's windows as the system shows them.
    #[derive(Default)]
    struct Windows {
        /// Whether each window was last to be seen.
        seen: BTreeMap<ViewportId, bool>,
        /// What each gets in the next pass.
        events: BTreeMap<ViewportId, Vec<egui::Event>>,
        /// Where the bar's window is.
        bar: Option<egui::Rect>,
        time: f64,
    }

    /// M6.1142: with the picture full screen on the display the bar is on, the bar's window is hidden after three
    /// seconds without a touch, and the pointer over the picture or a key there brings it back; with the bar on another
    /// display it stays.
    #[test]
    fn the_bars_window_hides_over_a_picture_that_fills_its_display() {
        let Some(display) = disccraft_platform::displays().first().copied() else {
            return;
        };
        let mut window = crate::ui_test::Window::new();
        let menu = window.run("menu.create", serde_json::json!({ "name": "Main" }))["menu"].clone();
        let _ = window.run(
            "menu.addButton",
            serde_json::json!({ "menu": menu, "label": "Play" }),
        );
        let dir = disccraft_test_support::TempDir::new("preview-bar").unwrap();
        let video = dir.join("film.m2v");
        crate::evening_tests::video(&video, 2);
        let asset =
            window.run("asset.import", serde_json::json!({ "path": video }))["asset"].clone();
        let _ = window.run("timeline.create", serde_json::json!({ "asset": asset }));
        let windows = Rc::new(RefCell::new(Windows::default()));
        let shown = Rc::clone(&windows);
        window.ctx.set_embed_viewports(false);
        egui::Context::set_immediate_viewport_renderer(move |ctx, viewport| {
            let id = viewport.ids.this;
            let bar = id == ViewportId::from_hash_of(BAR_WINDOW);
            let (events, place, time) = {
                let mut windows = shown.borrow_mut();
                let seen = viewport.builder.visible.unwrap_or(true);
                let _ = windows.seen.insert(id, seen);
                let events = windows.events.remove(&id).unwrap_or_default();
                let place = windows.bar.filter(|_| bar);
                (events, place, windows.time)
            };
            let mut input = egui::RawInput {
                viewport_id: id,
                time: Some(time),
                events,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(1280.0, 720.0),
                )),
                ..Default::default()
            };
            let _ = input.viewports.insert(
                id,
                egui::ViewportInfo {
                    inner_rect: place,
                    ..Default::default()
                },
            );
            let mut draw = viewport.viewport_ui_cb;
            // (Nothing is painted: its textures go nowhere.)
            ctx.run_ui(input, |ui| draw(ui)).textures_delta.clear();
        });
        let at = |x: i32| {
            egui::Rect::from_min_size(
                pos2(x as f32 + 100.0, display.y as f32 + 100.0),
                vec2(800.0, 150.0),
            )
        };
        windows.borrow_mut().bar = Some(at(display.x));
        window.app.open_project_preview(serde_json::json!({}));
        assert!(
            window.app.project_preview.is_some(),
            "{}",
            window.app.status
        );
        window
            .app
            .project_preview
            .as_mut()
            .unwrap()
            .set_fullscreen(Some(1));
        let (bar, picture) = (
            ViewportId::from_hash_of(BAR_WINDOW),
            ViewportId::from_hash_of(FULL_SCREEN_WINDOW),
        );
        // A pass of the window is a quarter of a second.
        let wait = |window: &mut crate::ui_test::Window, passes: usize| {
            for _ in 0..passes {
                let _ = window.pass(Vec::new());
                windows.borrow_mut().time += 0.25;
            }
        };
        let seen = || windows.borrow().seen.get(&bar).copied();
        let send = |id, event: egui::Event| {
            let _ = windows.borrow_mut().events.insert(id, vec![event]);
        };
        wait(&mut window, 4);
        assert_eq!(windows.borrow().seen.get(&picture), Some(&true));
        assert_eq!(seen(), Some(true));
        wait(&mut window, 14);
        assert_eq!(seen(), Some(false));
        // (The first the window hears of the pointer is where it is, not that it moved.)
        send(picture, egui::Event::PointerMoved(pos2(600.0, 300.0)));
        wait(&mut window, 2);
        assert_eq!(seen(), Some(false));
        send(picture, egui::Event::PointerMoved(pos2(640.0, 300.0)));
        wait(&mut window, 2);
        assert_eq!(seen(), Some(true));
        wait(&mut window, 14);
        assert_eq!(seen(), Some(false));
        send(
            picture,
            egui::Event::Key {
                key: egui::Key::ArrowDown,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            },
        );
        wait(&mut window, 2);
        assert_eq!(seen(), Some(true));
        // With the pointer on the bar it stays, and goes once the pointer has left it.
        send(bar, egui::Event::PointerMoved(pos2(100.0, 100.0)));
        wait(&mut window, 20);
        assert_eq!(seen(), Some(true));
        send(bar, egui::Event::PointerGone);
        wait(&mut window, 16);
        assert_eq!(seen(), Some(false));
        // On another display nothing lies over the picture.
        let beside = display.x.saturating_add_unsigned(display.width);
        windows.borrow_mut().bar = Some(at(beside));
        wait(&mut window, 30);
        assert_eq!(seen(), Some(true));
        // Back in the preview's window the bar is there, however long nothing is touched.
        windows.borrow_mut().bar = Some(at(display.x));
        window
            .app
            .project_preview
            .as_mut()
            .unwrap()
            .set_fullscreen(None);
        wait(&mut window, 30);
        assert_eq!(seen(), Some(true));
    }
}

#[cfg(test)]
mod rendered_menu_tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

    use crate::i18n::Language;
    use crate::ui_test::Window;
    use serde_json::json;
    use std::time::{Duration, Instant};

    /// Two seconds of a tone, 48 kHz stereo.
    fn tone(path: &std::path::Path) {
        let samples: Vec<u8> = (0..96_000_u32)
            .flat_map(|at| {
                let wave = (f64::from(at) * 440.0 * std::f64::consts::TAU / 48_000.0).sin();
                let sample = ((wave * 8000.0) as i16).to_le_bytes();
                [sample, sample].concat()
            })
            .collect();
        let size = u32::try_from(samples.len()).unwrap();
        let mut wav = Vec::new();
        wav.extend(b"RIFF");
        wav.extend((36 + size).to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend(16_u32.to_le_bytes());
        wav.extend([1, 0, 2, 0]);
        wav.extend(48_000_u32.to_le_bytes());
        wav.extend(192_000_u32.to_le_bytes());
        wav.extend([4, 0, 16, 0]);
        wav.extend(b"data");
        wav.extend(size.to_le_bytes());
        wav.extend(samples);
        std::fs::write(path, wav).unwrap();
    }

    /// M6.1145, M6.1146: the preview says that a motion menu is not rendered (it stands still), its Render
    /// renders it, and then it plays with the menu's sound, which was not heard.
    #[test]
    fn a_motion_menu_is_rendered_from_the_preview_and_heard() {
        let dir = disccraft_test_support::TempDir::new("preview-motion").unwrap();
        let sound = dir.join("tone.wav");
        tone(&sound);
        let mut window = Window::new();
        window.app.language = Language::En;
        window.app.build_path = dir.join("disc").to_string_lossy().into_owned();
        let video = dir.join("film.m2v");
        crate::evening_tests::video(&video, 2);
        let asset = window.run("asset.import", json!({ "path": video }))["asset"].clone();
        let film = window.run("timeline.create", json!({ "asset": asset }))["timeline"].clone();
        let menu = window.run("menu.create", json!({ "name": "Main" }))["menu"].clone();
        let play =
            json!({ "menu": menu, "label": "Play", "target": { "timeline": film, "chapter": 0 } });
        let _ = window.run("menu.addButton", play);
        let first = json!({ "target": { "menu": menu, "button": null } });
        let _ = window.run("nav.setFirstPlay", first);
        window.app.open_project_preview(json!({}));
        let _ = window.settle();
        assert!(
            window.shows("Still"),
            "{} {:?}",
            window.app.status,
            window.shown
        );
        // A still menu has nothing to render.
        let _ = window.click("Render");
        assert!(!window.app.transcode_job.is_running());
        let ctx = window.ctx.clone();
        window.app.close_project_preview_window(&ctx);

        let asset = window.run("asset.import", json!({ "path": sound }))["asset"].clone();
        let _ = window.run("menu.setAudio", json!({ "menu": menu, "asset": asset }));
        window.app.open_project_preview(json!({}));
        // M6.1538: (The menu as it was before is not taken for the one that starts.)
        assert!(window.app.preview_motion.is_none());
        let _ = window.settle();
        assert!(
            window.shows("Motion (not rendered)"),
            "{} {:?}",
            window.app.status,
            window.shown
        );
        let _ = window.click("Render");
        let started = Instant::now();
        while !window.shows("Motion") && started.elapsed() < disccraft_test_support::LONGEST_WAIT {
            std::thread::sleep(Duration::from_millis(20));
            let _ = window.pass(Vec::new());
        }
        assert!(window.shows("Motion"), "{}", window.app.status);

        let play = window.app.preview_motion.as_ref().unwrap();
        let player = play.player_of(play.path.clone().unwrap(), 0.0, Some(48_000));
        player.go();
        let feed = player.audio().expect("the menu's sound");
        let mut heard = false;
        while !heard && started.elapsed() < disccraft_test_support::LONGEST_WAIT {
            let mut samples = vec![0.0_f32; 960];
            feed.fill(&mut samples, 2);
            heard = samples.iter().any(|sample| sample.abs() > 0.01);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(heard, "{:?}", feed.error());

        // M6.1521: it plays again and again on one output (each play opened one).
        let device = crate::audio_out::written::Written::default();
        crate::audio_out::written::open_on(Some(&device));
        let play = window.app.preview_motion.as_mut().unwrap();
        play.out = None;
        for _ in 0..3 {
            let before = play.ended(false);
            play.start(0.0, Some(before)).unwrap();
        }
        crate::audio_out::written::open_on(None);
        assert_eq!(device.played.lock().unwrap().opened, 1);
    }

    /// The players' workers of the files whose path has the mark in it wait before they open them, until this goes (also when
    /// the test fails before it lets them).
    struct HeldOpens(&'static str);

    impl Drop for HeldOpens {
        fn drop(&mut self) {
            disccraft_engine::hold_player_opens_for_tests(self.0, false);
        }
    }

    /// M6.1673: the preview closed closes the files of the build's cache that it played (a menu rendered there). They
    /// stayed open until DiscCraft quit, also after File ▸ New, and on Windows the cache's folder (of a project not saved
    /// yet, the disc's folder it is in) could not be renamed, moved or deleted, nor its drive taken out. M6.1733: and so does
    /// the worker of a play of the menu made ready to come next that opens the file only after that (held so, as on a busy
    /// computer), once it ends: it kept the file open. (M6.1751: moved once every worker of the file ended, not only the one
    /// held: a closed preview does not wait for them, and each reads the file until it ends, late on a busy computer.)
    #[test]
    fn the_preview_closed_lets_go_of_what_it_played_from_the_cache() {
        let dir = disccraft_test_support::TempDir::new("preview-lets-go").unwrap();
        let sound = dir.join("tone.wav");
        tone(&sound);
        let mut window = Window::new();
        window.app.language = Language::En;
        let disc = dir.join("disc");
        window.app.build_path = disc.to_string_lossy().into_owned();
        let video = dir.join("film.m2v");
        crate::evening_tests::video(&video, 2);
        let asset = window.run("asset.import", json!({ "path": video }))["asset"].clone();
        let film = window.run("timeline.create", json!({ "asset": asset }))["timeline"].clone();
        let menu = window.run("menu.create", json!({ "name": "Main" }))["menu"].clone();
        let play =
            json!({ "menu": menu, "label": "Play", "target": { "timeline": film, "chapter": 0 } });
        let _ = window.run("menu.addButton", play);
        let first = json!({ "target": { "menu": menu, "button": null } });
        let _ = window.run("nav.setFirstPlay", first);
        let asset = window.run("asset.import", json!({ "path": sound }))["asset"].clone();
        let _ = window.run("menu.setAudio", json!({ "menu": menu, "asset": asset }));
        let shown = |window: &Window| {
            let play = window.app.preview_motion.as_ref()?;
            play.shown()?;
            play.path.clone()
        };
        let mark = "preview-lets-go";
        // (Its workers are counted from here on.)
        disccraft_engine::hold_player_opens_for_tests(mark, false);
        window.app.open_project_preview(json!({}));
        let _ = window.settle();
        let _ = window.click("Render");
        let started = Instant::now();
        while shown(&window).is_none() && started.elapsed() < disccraft_test_support::LONGEST_WAIT {
            std::thread::sleep(Duration::from_millis(20));
            let _ = window.pass(Vec::new());
        }
        let rendered = shown(&window).expect("the rendered menu played");
        assert!(rendered.starts_with(&disc), "{}", rendered.display());
        // (A play of it made ready now, whose worker waits to open it.)
        disccraft_engine::hold_player_opens_for_tests(mark, true);
        let held = HeldOpens(mark);
        window
            .app
            .preview_motion
            .as_mut()
            .unwrap()
            .ready_from(0.0, Some(48_000));
        let waited = |done: &dyn Fn((u64, u64)) -> bool| {
            let started = Instant::now();
            while !done(disccraft_engine::held_player_opens_for_tests(mark))
                && started.elapsed() < disccraft_test_support::LONGEST_WAIT
            {
                std::thread::sleep(Duration::from_millis(10));
            }
            disccraft_engine::held_player_opens_for_tests(mark)
        };
        let _ = waited(&|(holding, _)| holding > 0);

        let ctx = window.ctx.clone();
        window.app.close_project_preview_window(&ctx);
        for _ in 0..5 {
            let _ = window.pass(Vec::new());
        }
        assert!(window.app.preview_motion.is_none());
        assert!(!disccraft_transcode::media_open(&rendered));
        drop(held);
        let (holding, ended) = waited(&|(holding, ended)| ended >= holding);
        assert_eq!(
            (
                holding > 0,
                ended,
                disccraft_transcode::media_open(&rendered)
            ),
            (true, holding, false),
            "the file opened after the preview closed is open"
        );
        // (The play that was shown, and one the preview had made ready itself, may still read it: let go of, not ended.)
        let started = Instant::now();
        while disccraft_engine::player_workers_for_tests(mark) > 0
            && started.elapsed() < disccraft_test_support::LONGEST_WAIT
        {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            (
                disccraft_engine::player_workers_for_tests(mark),
                disccraft_transcode::media_open(&rendered)
            ),
            (0, false),
            "the workers of the closed preview's plays ended, and the file is closed"
        );
        let moved = dir.join("moved");
        std::fs::rename(&disc, &moved).expect("the disc's folder with the cache in it moved");
        std::fs::rename(&moved, &disc).unwrap();

        // Opened again, the preview plays it again.
        window.app.open_project_preview(json!({}));
        let started = Instant::now();
        while shown(&window).is_none() && started.elapsed() < disccraft_test_support::LONGEST_WAIT {
            std::thread::sleep(Duration::from_millis(20));
            let _ = window.pass(Vec::new());
        }
        assert_eq!(shown(&window), Some(rendered));
    }

    /// M6.1676: the preview plays the motion menu that a build in the window made, with a timeline of sound alone in the
    /// project too. It said **Motion (not rendered)** and showed the menu standing still: the build named the menus in its
    /// cache by the project as it built it, with the language the window gives the audio (and a black video for the
    /// timeline of sound alone).
    #[test]
    fn the_preview_plays_the_motion_menu_a_build_in_the_window_made() {
        use disccraft_project::{AudioTrack, Link};
        let dir = disccraft_test_support::TempDir::new("preview-built-menu").unwrap();
        let sound = dir.join("tone.wav");
        tone(&sound);
        let mut window = Window::new();
        window.app.language = Language::En;
        let disc = dir.join("disc");
        window.app.build_output = disccraft_build::OutputKind::Folder;
        window.app.build_path = disc.to_string_lossy().into_owned();
        let video = dir.join("film.m2v");
        crate::evening_tests::video(&video, 2);
        let asset = window.run("asset.import", json!({ "path": video }))["asset"].clone();
        let film = window.run("timeline.create", json!({ "asset": asset }))["timeline"].clone();
        let menu = window.run("menu.create", json!({ "name": "Main" }))["menu"].clone();
        let play =
            json!({ "menu": menu, "label": "Play", "target": { "timeline": film, "chapter": 0 } });
        let _ = window.run("menu.addButton", play);
        let first = json!({ "target": { "menu": menu, "button": null } });
        let _ = window.run("nav.setFirstPlay", first);
        let asset = window.run("asset.import", json!({ "path": sound }))["asset"].clone();
        let _ = window.run("menu.setAudio", json!({ "menu": menu, "asset": asset }));
        let project = &mut window.app.session.project;
        let sound = *project.assets.keys().last().unwrap();
        let alone = project.add_empty_timeline(Some("Tone".to_owned())).unwrap();
        project
            .timeline_mut(alone)
            .unwrap()
            .audio
            .push(AudioTrack::of(sound));
        let film = *project.timelines.keys().next().unwrap();
        project.timeline_mut(film).unwrap().end_action = Link::Timeline {
            id: alone,
            chapter: 0,
        };

        window.app.request_build();
        let _ = window.settle();
        if !window.app.build_job.is_running() {
            assert!(window.shows("Ignore and Continue"), "{}", window.app.status);
            let _ = window.click("Ignore and Continue");
        }
        assert!(window.app.build_job.is_running(), "{}", window.app.status);
        let started = Instant::now();
        while window.app.job_running() {
            assert!(
                started.elapsed() < disccraft_test_support::LONGEST_WAIT,
                "{}",
                window.app.status
            );
            let _ = window.pass(Vec::new());
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(
            disc.join("VIDEO_TS").join("VIDEO_TS.IFO").is_file(),
            "{}",
            window.app.status
        );

        window.app.open_project_preview(json!({}));
        let started = Instant::now();
        let shown = |window: &Window| {
            let play = window.app.preview_motion.as_ref()?;
            play.shown()?;
            play.path.clone()
        };
        while shown(&window).is_none() && started.elapsed() < disccraft_test_support::LONGEST_WAIT {
            std::thread::sleep(Duration::from_millis(20));
            let _ = window.pass(Vec::new());
            if window.shows("Motion (not rendered)") {
                break;
            }
        }
        assert!(
            !window.shows("Motion (not rendered)"),
            "the preview did not find the menu the build made"
        );
        let played = shown(&window).expect("the menu the build made played");
        assert!(played.starts_with(&disc), "{}", played.display());
        assert!(window.shows("Motion"), "{:?}", window.shown);
        // (The build ended, so nothing renders it.)
        assert!(!window.app.transcode_job.is_running());
    }
}

#[cfg(test)]
mod left_off_tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

    use crate::app::Selection;
    use crate::i18n::Language;
    use crate::monitor::RemoteKey;
    use crate::ui_test::Window;
    use disccraft_project::{Link, MenuBackground, MenuId, Tick, TimelineId, UserOp};
    use serde_json::json;

    /// A window with a film of two seconds, and a menu that plays it, the disc's first. With `unused`, there are a slideshow
    /// and a menu whose picture is gone before them, which nothing leads to.
    fn window(
        dir: &std::path::Path,
        kind: &str,
        unused: bool,
    ) -> (Window, TimelineId, MenuId, MenuId) {
        let video = dir.join("film.m2v");
        crate::evening_tests::video(&video, 2);
        let mut window = Window::new();
        window.app.language = Language::En;
        let _ = window.run("disc.setKind", json!({ "kind": kind }));
        let mut bare = MenuId(0);
        if unused {
            let project = &mut window.app.session.project;
            let gone = project.add_asset(&dir.join("gone.png")).unwrap();
            let show = project.add_slideshow(Some("Unused".to_owned())).unwrap();
            project
                .add_slide(show, gone, Tick(254_016_000_000))
                .unwrap();
            bare = project.add_menu(Some("Bare".to_owned())).unwrap();
            project.menu_mut(bare).unwrap().background = MenuBackground::image(gone);
        }
        let asset = window.run("asset.import", json!({ "path": video }))["asset"].clone();
        let film = json!({ "asset": asset, "name": "Film" });
        let film = window.run("timeline.create", film)["timeline"].clone();
        let menu = window.run("menu.create", json!({ "name": "Main" }))["menu"].clone();
        let play =
            json!({ "menu": menu, "label": "Play", "target": { "timeline": film, "chapter": 0 } });
        let _ = window.run("menu.addButton", play);
        // (Else the Title button leads to the first menu there is.)
        for start in ["nav.setFirstPlay", "nav.setTitleRemote"] {
            let first = json!({ "target": { "menu": menu, "button": null } });
            let _ = window.run(start, first);
        }
        let _ = window.settle();
        let film = TimelineId(film.as_u64().unwrap());
        (window, film, MenuId(menu.as_u64().unwrap()), bare)
    }

    /// M6.1168: the preview of a project whose disc goes without what nothing leads to opens, says what that is (also
    /// while the film plays), and shows and names the items that are on the disc. It said "the project check found
    /// errors: timeline 1 has no video", though the build worked.
    #[test]
    fn the_preview_opens_without_what_is_left_off_the_disc() {
        for kind in ["dvd", "bluRay"] {
            let dir = disccraft_test_support::TempDir::new("preview-left-off").unwrap();
            let (mut window, film, main, bare) = window(dir.path(), kind, true);
            let left = "Left off the disc, as nothing leads there and it would stop the build: Unused, Bare";
            window.app.open_project_preview(json!({}));
            assert!(
                window.app.project_preview.is_some(),
                "{kind}: {}",
                window.app.status
            );
            let _ = window.settle();
            assert_eq!(window.app.status, left, "{kind}");
            let shown = |window: &Window| window.app.preview_info_lines()[0].1.clone();
            assert_eq!(shown(&window), "Main", "{kind}");
            let here = window.app.preview_here();
            assert_eq!(here, Some((Selection::Menu(main), None)), "{kind}");

            window.app.send_remote(RemoteKey::Enter);
            let _ = window.pass(Vec::new());
            assert_eq!(shown(&window), "Film", "{kind}");
            assert_eq!(window.app.preview_playback_timeline(), Some(film), "{kind}");
            let here = window.app.preview_here().map(|(item, _)| item);
            assert_eq!(here, Some(Selection::Timeline(film)), "{kind}");
            assert_eq!(window.app.status, left, "{kind}");
            assert_eq!(window.app.preview_stream_counts(), (1, 0), "{kind}");

            for (from, name) in [
                (Selection::Timeline(film), "Film"),
                (Selection::Menu(main), "Main"),
                // What is left off can be looked at all the same.
                (Selection::Menu(bare), "Bare"),
            ] {
                window.app.preview_from(from);
                let _ = window.pass(Vec::new());
                assert_eq!(shown(&window), name, "{kind}: {}", window.app.status);
            }
        }
    }

    /// M6.1375: a menu without buttons and a slideshow without slides are on the disc: the preview shows the one, where the
    /// arrows and Enter do nothing and the Title button leads on, and plays the other under its name, to its end action.
    #[test]
    fn a_menu_without_buttons_and_an_empty_slideshow_are_shown() {
        for kind in ["dvd", "bluRay"] {
            let dir = disccraft_test_support::TempDir::new("preview-empty").unwrap();
            let (mut window, _, main, _) = window(dir.path(), kind, false);
            let project = &mut window.app.session.project;
            let bare = project.add_menu(Some("Bare".to_owned())).unwrap();
            let blank = project.add_slideshow(Some("Blank".to_owned())).unwrap();
            project.slideshows.get_mut(&blank).unwrap().end_action = Link::Menu {
                id: main,
                button: None,
            };
            let shown = |window: &Window| window.app.preview_info_lines()[0].1.clone();

            window.app.preview_from(Selection::Menu(bare));
            let _ = window.settle();
            for key in [RemoteKey::Down, RemoteKey::Enter] {
                window.app.send_remote(key);
                let _ = window.pass(Vec::new());
                assert_eq!(shown(&window), "Bare", "{kind}: {}", window.app.status);
            }
            assert!(window.app.menu_texture.is_some(), "{kind}");
            window.app.send_remote(RemoteKey::Title);
            let _ = window.pass(Vec::new());
            assert_eq!(shown(&window), "Main", "{kind}");

            window.app.preview_from(Selection::Slideshow(blank));
            let _ = window.pass(Vec::new());
            assert_eq!(shown(&window), "Blank", "{kind}: {}", window.app.status);
            let here = window.app.preview_here();
            assert_eq!(here, Some((Selection::Slideshow(blank), None)), "{kind}");
            let started = std::time::Instant::now();
            while shown(&window) != "Main" {
                assert!(
                    started.elapsed() < disccraft_test_support::LONGEST_WAIT,
                    "{kind}: {}",
                    window.app.status
                );
                std::thread::sleep(std::time::Duration::from_millis(15));
                let _ = window.pass(Vec::new());
            }
        }
    }

    /// M6.1168: a button's transition plays, under its name, and then the film its button leads to: the title the disc has
    /// for it is none of the project's, and the preview stood on black.
    #[test]
    fn a_buttons_transition_plays_and_leads_on() {
        let dir = disccraft_test_support::TempDir::new("preview-transition").unwrap();
        let (mut window, film, main, _) = window(dir.path(), "dvd", false);
        let sweep = dir.join("sweep.m2v");
        crate::evening_tests::video(&sweep, 1);
        let asset = window.run("asset.import", json!({ "path": sweep }))["asset"].clone();
        let set = json!({ "menu": main.0, "button": 0, "asset": asset });
        let _ = window.run("button.setTransition", set);
        window.app.open_project_preview(json!({}));
        let _ = window.settle();
        window.app.send_remote(RemoteKey::Enter);
        let _ = window.pass(Vec::new());
        assert_eq!(window.app.preview_info_lines()[0].1, "Transition: Play");
        let item = window.app.preview_here();
        assert_eq!(item, None, "no item of the project");
        let started = std::time::Instant::now();
        while window.app.preview_playback_timeline() != Some(film) {
            assert!(
                started.elapsed() < disccraft_test_support::LONGEST_WAIT,
                "{}",
                window.app.status
            );
            std::thread::sleep(std::time::Duration::from_millis(15));
            let _ = window.pass(Vec::new());
        }
        assert_eq!(window.app.preview_info_lines()[0].1, "Film");
    }

    /// M6.1176: each button of the preview's bar has a name for assistive technology, also while it cannot be pressed.
    /// They show a picture alone, and had at most a description.
    #[test]
    fn the_bars_buttons_have_names() {
        let dir = disccraft_test_support::TempDir::new("preview-names").unwrap();
        let (mut window, _, _, _) = window(dir.path(), "bluRay", false);
        window.app.open_project_preview(json!({}));
        window.ctx.enable_accesskit();
        let _ = window.settle();
        // On the menu: nothing plays, the remote works (M6.1670: Menu too, as Encore's).
        let on_menu = [
            ("Where the picture is shown", true),
            ("Title", true),
            ("Menu", true),
            ("Pop-up Menu", false),
            ("Arrows and Enter of the remote", true),
            ("Previous Chapter", false),
            ("Stop", true),
            ("Pause", false),
            ("Play", false),
            ("Next Chapter", false),
            ("Run the End Action", false),
            ("Go to Chapter", false),
        ];
        let buttons = window.buttons();
        for (name, enabled) in on_menu {
            assert!(
                buttons.contains(&(name.to_owned(), enabled)),
                "{name}: {buttons:?}"
            );
        }
        assert!(window.unnamed().is_empty(), "{:?}", window.unnamed());

        // In the film they can be pressed.
        window.app.send_remote(RemoteKey::Enter);
        let _ = window.pass(Vec::new());
        let buttons = window.buttons();
        for name in ["Menu", "Previous Chapter", "Pause", "Run the End Action"] {
            assert!(
                buttons.contains(&(name.to_owned(), true)),
                "{name}: {buttons:?}"
            );
        }
        assert!(window.unnamed().is_empty(), "{:?}", window.unnamed());
    }

    /// M6.1670: Menu in a menu goes back to the title it was pressed in, as Encore CS6's preview does
    /// (docs/encore-behavior.md 9.5, 9.151, 9.154), by the button and by the Insert key, for a DVD and a Blu-ray; in a
    /// menu with no title to go back to it does nothing and says nothing. Before, neither the button nor the key worked
    /// in a menu.
    #[test]
    fn menu_in_a_menu_goes_back_to_the_title() {
        for kind in ["dvd", "bluRay"] {
            for key in [None, Some(egui::Key::Insert)] {
                let dir = disccraft_test_support::TempDir::new("preview-menu-in-menu").unwrap();
                let (mut window, film, _, _) = window(dir.path(), kind, false);
                // M6.1795: the film plays again and again: back in it, it plays on, and on a busy computer the two seconds
                // left of it were over before the window was looked at (it went on to where a title without an end action
                // does).
                let again =
                    json!({ "timeline": film.0, "target": { "timeline": film.0, "chapter": 0 } });
                let _ = window.run("timeline.setEndAction", again);
                window.app.open_project_preview(json!({}));
                window.ctx.enable_accesskit();
                let _ = window.settle();
                let press = |window: &mut Window| {
                    if let Some(key) = key {
                        crate::menu_bar_tests::key(window, key);
                    } else {
                        window.press_button("Menu");
                    }
                    let _ = window.pass(Vec::new());
                };
                let shown = |window: &Window| window.app.preview_info_lines()[0].1.clone();
                assert_eq!(shown(&window), "Main", "{kind} {key:?}");
                let before = window.app.status.clone();
                press(&mut window);
                assert_eq!(shown(&window), "Main", "{kind} {key:?}");
                assert_eq!(window.app.status, before, "{kind} {key:?}");

                window.app.send_remote(RemoteKey::Enter);
                // Paused: the title does not play to its end meanwhile.
                window.app.preview_paused = true;
                let _ = window.settle();
                assert_eq!(shown(&window), "Film", "{kind} {key:?}");
                window.app.send_remote(RemoteKey::Menu);
                let _ = window.settle();
                assert_eq!(shown(&window), "Main", "{kind} {key:?}");
                press(&mut window);
                assert_eq!(
                    shown(&window),
                    "Film",
                    "{kind} {key:?}: {}",
                    window.app.status
                );
                assert!(window.app.preview.title.is_some(), "{kind} {key:?}");
            }
        }
    }

    /// M6.1795: a test that presses the preview's Menu button presses that one, not the menu bar's Menu or the Monitor's,
    /// in whatever order assistive technology was told of them. (It took the last one: now and then, on a busy computer, the
    /// menu bar's, and the preview stayed where it was.)
    #[test]
    fn the_button_a_test_presses_does_not_depend_on_the_order() {
        for other_way in [false, true] {
            let dir = disccraft_test_support::TempDir::new("preview-pressed").unwrap();
            let (mut window, _, _, _) = window(dir.path(), "dvd", false);
            window.app.open_project_preview(json!({}));
            window.ctx.enable_accesskit();
            window.app.send_remote(RemoteKey::Enter);
            // (Paused: the title does not play to its end meanwhile.)
            window.app.preview_paused = true;
            let _ = window.settle();
            let shown = |window: &Window| window.app.preview_info_lines()[0].1.clone();
            assert_eq!(shown(&window), "Film", "{other_way}");
            if other_way {
                window.told_in_another_order();
            }
            window.press_button("Menu");
            assert_eq!(shown(&window), "Main", "{other_way}");
        }
    }

    /// M6.1659: the preview's buttons and keys do nothing where the disc prohibits them, also on a paused title, which stays
    /// paused; they work where it does not. Before, Stop closed the preview, Pause paused, the others went on, and a
    /// prohibited Menu key said that the timeline had no menu.
    #[test]
    fn what_the_disc_prohibits_does_nothing_in_the_window() {
        let dir = disccraft_test_support::TempDir::new("preview-prohibited").unwrap();
        let (mut window, film, main, _) = window(dir.path(), "dvd", false);
        let ops = [
            UserOp::Stop,
            UserOp::Pause,
            UserOp::NextChapter,
            UserOp::PreviousChapter,
            UserOp::ChapterPlay,
            UserOp::TitleMenu,
            UserOp::RootMenu,
        ];
        let project = &mut window.app.session.project;
        project
            .add_chapter(film, Tick(254_016_000_000), None)
            .unwrap();
        let remote = Link::Menu {
            id: main,
            button: None,
        };
        project.timeline_mut(film).unwrap().menu_remote = remote;
        window.ctx.enable_accesskit();
        for prohibited in [true, false] {
            let ops = if prohibited { ops.to_vec() } else { Vec::new() };
            let project = &mut window.app.session.project;
            project.timeline_mut(film).unwrap().prohibited_ops = ops;
            let mut wrong = Vec::new();
            for (name, key) in [
                ("Title", None),
                ("Menu", None),
                ("Previous Chapter", None),
                ("Next Chapter", None),
                ("Go to Chapter", None),
                ("Stop", None),
                ("Title", Some(egui::Key::Home)),
                ("Menu", Some(egui::Key::Insert)),
            ] {
                window.app.open_project_preview(json!({}));
                window.app.send_remote(RemoteKey::Enter);
                // Paused: the title does not play on by itself meanwhile.
                window.app.preview_paused = true;
                let _ = window.settle();
                assert!(window.app.preview.title.is_some(), "{name}");
                let before = window.app.status.clone();
                if let Some(key) = key {
                    crate::menu_bar_tests::key(&mut window, key);
                } else if name == "Go to Chapter" {
                    let preview = window.app.project_preview.as_mut().unwrap();
                    preview.chapter_text = "2".to_owned();
                    let _ = window.settle();
                    window.press_button(name);
                } else {
                    window.press_button(name);
                }
                let stays = window.app.preview_paused && window.app.preview.title.is_some();
                if stays != prohibited || prohibited && window.app.status != before {
                    wrong.push(format!("{name} {key:?}: {}", window.app.status));
                }
                window.app.preview_paused = false;
            }
            window.app.open_project_preview(json!({}));
            window.app.send_remote(RemoteKey::Enter);
            let _ = window.pass(Vec::new());
            window.press_button("Pause");
            if window.app.preview.title.is_some() && window.app.preview_paused == prohibited {
                wrong.push("Pause".to_owned());
            }
            assert!(wrong.is_empty(), "prohibited: {prohibited}: {wrong:#?}");
        }
    }
}
