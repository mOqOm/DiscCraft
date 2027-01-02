//! モニターの下の操作部（2 段）。
//!
//! 1. Encore の操作バー（M6.476。Encore CS6 で並びと動きを確かめ、描き方は DiscCraft のもの）: 左に今の時刻（青、
//!    等幅）と拡大率とセーフエリア、中ほどに 字幕の 5 つのボタン | 巻き戻し・再生 / 停止・早送り（M6.1308: Alt で
//!    前 / 次の GOP）| 前のチャプター・今のチャプターの番号・次のチャプター・チャプターを追加、右に再生の速さ（M6.427）と
//!    「ビルド結果を開く」とタイムラインの長さ。狭いときは速さ、ビルド結果を開く、字幕のボタンの順に隠す。
//! 2. 小さなタイムライン（スクラブバー。FilmCraft（MIT OR Apache-2.0）の `panels/monitor.rs` の `mini_timeline`
//!    の描き方を移したもの。M9.12）: 目盛り、チャプターポイントの旗、青い再生ヘッド。押す・ドラッグで動かす。

use crate::DiscCraftApp;
use crate::accessible::{Accessible as _, Item};
use crate::craft_timeline::{self, style};
use crate::i18n::{tl, tlf};
use crate::icons::{self, Icon};
use crate::monitor_show::OnMonitor;
use crate::timeline_view::{frame_rate, set_playhead_seconds, timecode};
use crate::widgets::CraftTips as _;

use disccraft_project::TimelineId;
use egui::{Align2, FontId, Rect, Sense, Stroke, Ui, pos2, vec2};
use serde_json::json;

/// The size of the magnification list.
const ZOOM_LIST: egui::Vec2 = egui::vec2(96.0, 24.0);
/// The size of the current time.
const TIME_TEXT: f32 = 12.5;
/// The size of the chapter number.
const NUMBER_TEXT: f32 = 12.0;

/// 1 段目（操作バー）の高さ。
const ROW1: f32 = 26.0;
/// スクラブバーの高さ。
const SCRUB: f32 = 22.0;
/// 操作部全体の高さ。
pub(crate) const CONTROLS_HEIGHT: f32 = 2.0 + ROW1 + 4.0 + SCRUB + 6.0;
/// 左右の余白（FilmCraft と同じ 14 pt）。
const SIDE: f32 = 14.0;
/// 再生の速さのメニューの幅。
const SPEED_WIDTH: f32 = 64.0;
/// 「ビルド結果を開く」の幅。
const OPEN_WIDTH: f32 = 120.0;
/// 右の項目の前の空き。
const EXTRA_GAP: f32 = 8.0;
/// 操作バーのボタンの間隔と、マウスが乗ったときの箱の大きさ（Encore: 25 おきに 23 × 16）。
const BAR_PITCH: f32 = 25.0;
/// The box under the pointer (Encore: 23 × 16).
const BAR_BOX: egui::Vec2 = vec2(23.0, 16.0);
/// ボタンのアイコンの大きさ（描いた絵が Encore のアイコンと同じくらいの 10 前後になる大きさ）。
const BAR_ICON_SIZE: f32 = 18.0;
/// ボタンのまとまりの間の区切り線の場所の幅と、線の高さ（Encore: 18）。
const SEPARATOR: f32 = 10.0;
const SEPARATOR_HEIGHT: f32 = 18.0;
/// 字幕の 5 つのボタンの幅（`subtitle_buttons` が 26 おきに置く）。
const SUBTITLES_WIDTH: f32 = 5.0 * 26.0;
/// 巻き戻し・再生・早送り と、前のチャプター・番号・次のチャプター・チャプターを追加 の幅。
const MIDDLE_WIDTH: f32 = 3.0 * BAR_PITCH + SEPARATOR + 4.0 * BAR_PITCH;
/// M6.1743: how far → and Step Forward take the playhead of a timeline, in seconds: past its end as far as they are
/// pressed, as in Encore CS6 (docs/encore-behavior.md 9.161), up to a day (a time far past any disc's, which the
/// timecodes and the ticks still hold). M6.1749: where 24;00;00;00 of the timecode cannot be read ([`furthest`]).
const FURTHEST_SECONDS: f64 = 86_400.0;

/// M6.1749: how far the playhead of a timeline or a slideshow whose end is at `end` goes past it, in seconds, its times
/// counted at `(num, den)` frames a second: to 24;00;00;00 of its timecode, as Encore CS6's → and Step Forward, a time
/// typed (one frame further, [`typed_furthest`]) and the ruler (docs/encore-behavior.md 9.162; M6.1743 took a day, two
/// frames further in the drop-frame timecode of NTSC), or `end` where that is further.
pub(crate) fn furthest(end: f64, (num, den): (u32, u32)) -> f64 {
    let rate = disccraft_project::FrameRate::new(i64::from(num), i64::from(den.max(1)));
    let day = disccraft_project::parse_time_at("24000000", rate).map_or(FURTHEST_SECONDS, |time| {
        crate::timeline_view::ticks_to_seconds(time.0)
    });
    if end.is_finite() { end.max(day) } else { day }
}

/// M6.1749: how far a time typed for the playhead goes (`furthest` of [`furthest`], its frames `fps` a second): a frame
/// past it, as Encore CS6 puts a time typed past 24;00;00;00 at 24;00;00;01 (docs/encore-behavior.md 9.162).
pub(crate) fn typed_furthest(furthest: f64, fps: f64) -> f64 {
    if fps.is_finite() && fps > 0.0 {
        furthest + 1.0 / fps
    } else {
        furthest
    }
}

/// 操作バーのボタンの操作。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Transport {
    StepBack,
    PlayStop,
    StepForward,
    PreviousChapter,
    NextChapter,
    AddChapter,
}

/// 操作バーの中ほどのボタンの置き場所と、入る項目。
#[derive(Clone, Copy, Debug, PartialEq)]
struct BarLayout {
    /// 中ほどのボタン（字幕のボタンを出すときはその左端から）の左端。
    start: f32,
    /// 字幕の 5 つのボタンを出すか。
    subtitles: bool,
    /// 再生の速さを出すか。
    speed: bool,
    /// 「ビルド結果を開く」を出すか。
    open: bool,
}

/// 操作バーの中ほどのボタンを Encore と同じくバーの中央 `center` に置き、`left`（セーフエリアの右）から `right`
/// （タイムラインの長さの左）の間に入る DiscCraft の項目を決める。入らないときは速さ、ビルド結果を開く、字幕の
/// ボタンの順に隠し、それでも入らなければ左に寄せる。`titled` でないもの（スライドショー、M6.1424）に字幕のボタンはない。
fn bar_layout((left, right): (f32, f32), center: f32, titled: bool) -> BarLayout {
    for (subtitles, speed, open) in [
        (true, true, true),
        (true, false, true),
        (true, false, false),
        (false, false, false),
    ] {
        let subtitles = subtitles && titled;
        let middle = MIDDLE_WIDTH
            + if subtitles {
                SUBTITLES_WIDTH + SEPARATOR
            } else {
                0.0
            };
        let extras = if speed { SPEED_WIDTH + EXTRA_GAP } else { 0.0 }
            + if open { OPEN_WIDTH + EXTRA_GAP } else { 0.0 };
        let room = right - extras;
        if left + middle <= room {
            return BarLayout {
                start: (center - middle / 2.0).clamp(left, room - middle),
                subtitles,
                speed,
                open,
            };
        }
    }
    BarLayout {
        start: left,
        subtitles: false,
        speed: false,
        open: false,
    }
}

impl DiscCraftApp {
    /// タイムラインを映しているモニターの操作部（2 段）。
    /// M6.1424: a slideshow's too, whose chapters are its slides; the subtitles' buttons and Add Chapter are a timeline's.
    pub(crate) fn timeline_controls(&mut self, ui: &mut Ui, on: OnMonitor) {
        let timeline = match on {
            OnMonitor::Timeline(id) => Some(id),
            OnMonitor::Show(_) => None,
        };
        let ctx = ui.ctx().clone();
        // (The subtitles' buttons place them on the standard's frames, M6.1406: the time is shown, typed, dragged and
        // stepped in its title's.)
        let (num, den) = frame_rate(self.session.project.settings.standard);
        let (tc_num, tc_den) = self.monitor_rate(on);
        let fps = f64::from(tc_num) / f64::from(tc_den.max(1));
        let step = 1.0 / fps.max(1.0);
        let now = self.monitor_playhead(&ctx, on);
        let end = self.monitor_end(on, now, step);
        let points = self.monitor_chapters(on);
        let chapter = crate::monitor::chapter_number(&points, now);

        let width = ui.available_width();
        let (area, _) = ui.allocate_exact_size(vec2(width, CONTROLS_HEIGHT), Sense::hover());

        // 1 段目: Encore の操作バー。左に拡大率とセーフエリア、右端に今の時刻（M6.483: Encore と同じオレンジの
        // ホットテキスト。横にドラッグで 1 点 1 フレーム、押すと打ち込める）。
        let row1 = Rect::from_min_size(
            pos2(area.min.x + SIDE, area.min.y + 2.0),
            vec2((width - 2.0 * SIDE).max(1.0), ROW1),
        );
        let painter = ui.painter().clone();
        let zoom_rect = Rect::from_min_size(pos2(row1.min.x, row1.min.y + 1.0), ZOOM_LIST);
        let mut zoom = self.monitor_zoom;
        ui.scope_builder(egui::UiBuilder::new().max_rect(zoom_rect), |ui| {
            crate::monitor::zoom_combo(ui, "monitor_zoom", &mut zoom);
        });
        self.monitor_zoom = zoom;
        // Encore と同じく、拡大率の右にセーフエリアの表示 / 非表示。
        let safe = Rect::from_min_size(
            pos2(zoom_rect.max.x + 6.0, zoom_rect.min.y),
            crate::theme::BAR_SQUARE,
        );
        crate::monitor::safe_area_button(ui, safe, &mut self.show_monitor_safe_areas);
        let now_text = timecode(now, tc_num, tc_den);
        let time_font = FontId::proportional(TIME_TEXT);
        // M9.77: measured with tabular figures, so the controls left of the time stay put while it runs.
        let time_width = crate::hot_text::tabular_width(&painter, &now_text, &time_font);
        // M6.1749: a time dragged or typed goes past the end too, as in Encore CS6 (docs/encore-behavior.md 9.162; it was
        // kept to the end).
        let far = furthest(end, (tc_num, tc_den));
        let mut moved_to: Option<f64> = None;
        match crate::hot_text::hot_timecode(
            ui,
            ui.scope_id().with("monitor_time"),
            (row1.right_center(), Align2::RIGHT_CENTER),
            (tl!("Playhead"), &now_text),
            time_font,
        ) {
            crate::hot_text::HotChange::Frames(frames) => {
                // `as` is exact for a drag's frames.
                moved_to = Some((now + frames as f64 * step).clamp(0.0, far));
            }
            crate::hot_text::HotChange::Typed(text) => {
                let rate = disccraft_project::FrameRate::new(i64::from(tc_num), i64::from(tc_den));
                match disccraft_project::parse_time_at(&text, rate) {
                    Ok(time) => {
                        let seconds = crate::timeline_view::ticks_to_seconds(time.0);
                        moved_to = Some(seconds.clamp(0.0, typed_furthest(far, fps)));
                    }
                    Err(_) => self.status = crate::timeline_view::not_a_time(&text),
                }
            }
            crate::hot_text::HotChange::None => {}
        }

        // 中ほど: 字幕の 5 つのボタン | 巻き戻し・再生・早送り | 前のチャプター・番号・
        // 次のチャプター・チャプターを追加（Encore の並び）。
        let right = row1.max.x - time_width - 16.0;
        let layout = bar_layout(
            (safe.max.x + 10.0, right),
            row1.center().x,
            timeline.is_some(),
        );
        let middle_y = row1.center().y;
        let lines = egui::Rangef::new(
            middle_y - SEPARATOR_HEIGHT / 2.0,
            middle_y + SEPARATOR_HEIGHT / 2.0,
        );
        let slot = |x: f32| Rect::from_center_size(pos2(x + BAR_PITCH / 2.0, middle_y), BAR_BOX);
        let mut x = layout.start;
        if let Some(id) = timeline.filter(|_| layout.subtitles) {
            self.subtitle_buttons(ui, pos2(x, safe.min.y), id, now, (num, den));
            x += SUBTITLES_WIDTH;
            crate::theme::bar_separator(&painter, x + SEPARATOR / 2.0 - 1.0, lines);
            x += SEPARATOR;
        }
        let playing = self.is_playing();
        let mut pressed = None;
        for (icon, action, tip) in [
            // M6.1308: Encore's tooltips (a click steps one frame; with Alt, to a GOP).
            (
                Icon::StepBack,
                Transport::StepBack,
                tl!("Step Backward - Hold Alt for previous GOP"),
            ),
            (
                if playing { Icon::Pause } else { Icon::Play },
                Transport::PlayStop,
                tl!("Play"),
            ),
            (
                Icon::StepFwd,
                Transport::StepForward,
                tl!("Step Forward - Hold Alt for next GOP"),
            ),
        ] {
            if bar_button(ui, slot(x), icon, true, tip) {
                pressed = Some(action);
            }
            x += BAR_PITCH;
        }
        crate::theme::bar_separator(&painter, x + SEPARATOR / 2.0 - 1.0, lines);
        x += SEPARATOR;
        if bar_button(ui, slot(x), Icon::PrevEdit, true, tl!("Previous Chapter")) {
            pressed = Some(Transport::PreviousChapter);
        }
        x += BAR_PITCH;
        // 今のチャプターの番号（Encore: 2 桁。ツールチップは「チャプター 01」）。
        let number = format!("{chapter:02}");
        let number_rect = Rect::from_min_size(pos2(x, row1.min.y), vec2(BAR_PITCH, ROW1));
        painter.text(
            number_rect.center(),
            Align2::CENTER_CENTER,
            &number,
            FontId::proportional(NUMBER_TEXT),
            crate::theme::BAR_ICON.get(),
        );
        let _ = ui
            .interact(
                number_rect,
                ui.scope_id().with("monitor_chapter_number"),
                Sense::hover(),
            )
            .tip(tlf!("Chapter {n}", n = number));
        x += BAR_PITCH;
        // Encore: 最後のチャプターでは灰色。
        // M6.1424: after a slideshow's last slide, its first one (as in Encore).
        let next = crate::monitor::next_point(&points, now).or_else(|| {
            (timeline.is_none() && points.len() > 1)
                .then(|| points.first().copied())
                .flatten()
        });
        if bar_button(
            ui,
            slot(x),
            Icon::NextEdit,
            next.is_some(),
            tl!("Next Chapter"),
        ) {
            pressed = Some(Transport::NextChapter);
        }
        x += BAR_PITCH;
        // Encore: タイムラインの頭（チャプター 1 がある）では灰色。ツールチップは Encore の英語版と同じ「Add Chapter」（M6.1315）。
        // M6.1348: ビデオ、音、字幕の終わりより後（残ったチャプターの黒）でも。M6.1598: ほかのチャプターポイントの上でも
        // （Encore と同じ。docs/encore-behavior.md 9.141）。タイムラインメニューの行のために覚える（タイムラインビューアが
        // 後ろでも）。
        let fits = timeline.is_some_and(|id| self.chapter_adds_at(id, now));
        if let Some(id) = timeline {
            self.note_chapter_at_playhead(id, fits);
        }
        if bar_button(
            ui,
            slot(x),
            Icon::Marker,
            now >= step / 2.0 && fits,
            tl!("Add Chapter"),
        ) {
            pressed = Some(Transport::AddChapter);
        }

        // 右: タイムラインの長さの左に「ビルド結果を開く」、その左に再生の速さ。
        let mut extra_right = right;
        if layout.open {
            let open_rect = Rect::from_min_size(
                pos2(extra_right - OPEN_WIDTH, middle_y - 11.0),
                vec2(OPEN_WIDTH, crate::theme::BAR_CONTROL_HEIGHT),
            );
            let open = ui.put(open_rect, crate::widgets::button(tl!("Open Build Output")));
            if open.clicked() {
                self.open_preview();
            }
            extra_right = open_rect.min.x - EXTRA_GAP;
        }
        if layout.speed {
            let speed_rect = Rect::from_min_size(
                pos2(extra_right - SPEED_WIDTH, middle_y - 11.0),
                vec2(SPEED_WIDTH, crate::theme::BAR_CONTROL_HEIGHT),
            );
            let mut speed = self.playback_speed;
            ui.scope_builder(egui::UiBuilder::new().max_rect(speed_rect), |ui| {
                // The speeds as their places in the list (a speed is a float, which a list cannot compare as a key).
                let at = crate::playback::PLAYBACK_SPEEDS
                    .iter()
                    .position(|step| (step - speed).abs() < 1e-9);
                let shown = crate::select::Choice::new(tl!("Speed"), at)
                    .options(
                        crate::playback::PLAYBACK_SPEEDS
                            .iter()
                            .enumerate()
                            .map(|(index, step)| (Some(index), crate::playback::speed_label(*step))),
                    )
                    .unlisted(crate::playback::speed_label(speed))
                    .width(SPEED_WIDTH)
                    .show(ui);
                if let Some(step) = shown
                    .picked
                    .flatten()
                    .and_then(|index| crate::playback::PLAYBACK_SPEEDS.get(index))
                {
                    speed = *step;
                }
                let _ = shown.response.tip(tl!(
                        "Playback speed (J slower, L faster, K stop). The sound keeps its pitch up to 2×; faster playback is silent."
                    ));
            });
            if (speed - self.playback_speed).abs() > 1e-9 {
                self.set_playback_speed(&ctx, speed);
            }
        }

        // 2 段目: スクラブバー。
        let bar = Rect::from_min_size(
            pos2(row1.min.x, row1.max.y + 4.0),
            vec2(row1.width(), SCRUB),
        );
        if let Some(seconds) = scrub_bar(ui, bar, (now, end, fps), &now_text, &points) {
            self.set_monitor_playhead(&ctx, on, seconds);
            // M6.1740: however near (`note_playhead_put`).
            self.note_playhead_put(on);
        }

        // M6.1308: with Alt, as in Encore, to the previous or the next GOP of MPEG-2 that goes on the disc as it is.
        // M6.1743: a frame steps on past a timeline's end (`furthest`); a step to a GOP stops it playing, as in Encore CS6
        // (docs/encore-behavior.md 9.161: a frame's step plays on from there). M6.1749, as Encore CS6's
        // (docs/encore-behavior.md 9.162): with Alt where there is no GOP to go to (past the video, video whose GOPs are
        // not known, a slideshow), it stops playing and the playhead stays (it stepped a frame); a slideshow's frames step
        // past its end too (they stopped there).
        let alt = ctx.input(|input| input.modifiers.alt);
        let target = match pressed {
            Some(Transport::StepBack | Transport::StepForward) if alt => {
                let forward = pressed == Some(Transport::StepForward);
                let gop = timeline.and_then(|id| self.gop_step(&ctx, id, now, forward));
                self.stop_playback();
                gop
            }
            Some(Transport::StepBack) => Some(step_frames(now, -1, fps, far)),
            Some(Transport::PlayStop) => {
                self.toggle_playback(&ctx);
                None
            }
            Some(Transport::StepForward) => Some(step_frames(now, 1, fps, far)),
            Some(Transport::PreviousChapter) => {
                Some(crate::monitor::prev_point(&points, now, step))
            }
            Some(Transport::NextChapter) => next,
            Some(Transport::AddChapter) => {
                // M6.1348: none in the black after a chapter left past the end (Encore CS6 greys it there). M6.1598: nor
                // on a chapter point.
                // M6.1757: 0.4 seconds from the others (`add_chapter_at`).
                if let Some(id) = timeline.filter(|id| self.chapter_adds_at(*id, now)) {
                    let _ = self.add_chapter_at(id, crate::timeline_view::seconds_to_ticks(now));
                }
                None
            }
            None => None,
        };
        if let Some(seconds) = target.or(moved_to) {
            // M6.1437: 再生中なら、そこから続く（Encore と同じ。`poll_playback`）。
            self.set_monitor_playhead(&ctx, on, seconds);
            // M6.1740: however near that is to where it plays (a step of a frame or a GOP, a chapter, a time typed or
            // dragged): `note_playhead_put`.
            self.note_playhead_put(on);
        }
    }

    /// ← / → で、タイムラインビューアのタイムラインを 1 フレームずつ戻す / 進める（押し続けると続けて送る。
    /// 再生中なら、そこから再生が続く（M6.1437））。Home / End で頭と終わりへ（Encore と同じ。M6.476 でモニターの 先頭へ / 末尾へ の
    /// ボタンの代わりに）。Page Up / Page Down は前 / 次のチャプターポイントか編集点（クリップの境目と終わり）へ
    /// （M6.1002）。文字の入力中と、モニターでビルドしたディスクをプレビューしている間（矢印は
    /// リモコン）は何もしない。メニュービューアで選んだボタンを矢印で動かしたときは、そちらが先にキーを使う。
    /// M6.1741: in the whole timeline (→ and ← stopped at the end of its first video clip, and → did not step where it had
    /// no video). M6.1743, as in Encore CS6 (docs/encore-behavior.md 9.161): End goes to a timeline's last frame, → goes on
    /// past its end ([`furthest`]), and Page Up and Page Down stop at its subtitle clips and audio clips too
    /// ([`Self::edit_points`]). M6.1757, as in Encore CS6 (docs/encore-behavior.md 9.163): only with the Monitor, the
    /// timeline viewer or the slideshow viewer in use (or no panel yet), and none of them with Alt held.
    pub(crate) fn step_frames_by_keys(&mut self, ctx: &egui::Context) {
        // M6.519: an open list or menu takes the arrow keys (M6.1002: a dialog too).
        if !self.keys_are_the_panels(ctx) || (self.project_preview.is_none() && self.preview.open) {
            return;
        }
        // M6.1757: another panel in use keeps them (they moved the playhead and chose the slide from the Project, the
        // Properties, the Library and the Layers panels).
        // M6.1763: not one closed or behind another tab, nor the Tools in a window or a group of theirs (a tool is used in another panel; Encore's
        // Tools panel is never outlined as the one in use): none is in use then, and the keys did nothing.
        let used = self
            .active_panel
            .filter(|panel| *panel != crate::workspace::Panel::Tools && self.panel_front(*panel));
        if !monitor_keys_in(used) {
            return;
        }
        let Some(on) = self.on_monitor() else {
            return;
        };
        // M6.1187: a row or a tile with the keyboard keeps the arrows, Home and End for its list.
        let row = crate::panel_keys::row_has_keys(ctx);
        // M6.1742: as many frames and edit points as presses (a frame for all of them: `consume_key` takes every press).
        let none = egui::Modifiers::NONE;
        let (frames, jump) = ctx.input_mut(|input| {
            // M6.1757: pressed with Alt held, they do nothing (they were the keys alone: `count_and_consume_key` matches
            // them with Alt too). By the presses' own keys: Alt may be let go in the same pass.
            for key in MONITOR_KEYS {
                let _ = input.count_and_consume_key(egui::Modifiers::ALT, key);
            }
            let mut frames = 0_i32;
            if !row {
                let count = |times: usize| i32::try_from(times).unwrap_or(0);
                let back = count(crate::panel_keys::presses(
                    input,
                    none,
                    egui::Key::ArrowLeft,
                ));
                let on = count(crate::panel_keys::presses(
                    input,
                    none,
                    egui::Key::ArrowRight,
                ));
                frames = on.saturating_sub(back);
            }
            let jump = if !row && input.consume_key(none, egui::Key::Home) {
                Some(Jump::Start)
            } else if !row && input.consume_key(none, egui::Key::End) {
                Some(Jump::End)
            } else {
                match crate::panel_keys::presses(input, none, egui::Key::PageUp) {
                    0 => match crate::panel_keys::presses(input, none, egui::Key::PageDown) {
                        0 => None,
                        times => Some(Jump::Next(times)),
                    },
                    times => Some(Jump::Previous(times)),
                }
            };
            (frames, jump)
        });
        if frames == 0 && jump.is_none() {
            return;
        }
        // (M6.1406: a frame of its title.)
        let (num, den) = self.monitor_rate(on);
        let fps = f64::from(num) / f64::from(den.max(1));
        let now = self.monitor_playhead(ctx, on);
        // M6.1749: a slideshow's go from slide to slide, as in Encore CS6 (docs/encore-behavior.md 9.162).
        if let OnMonitor::Show(id) = on {
            let slides = match jump {
                Some(Jump::Start) => SlideKey::Start,
                Some(Jump::End) => SlideKey::Last,
                Some(Jump::Previous(times)) => {
                    SlideKey::By(-i64::try_from(times).unwrap_or(i64::MAX))
                }
                Some(Jump::Next(times)) => SlideKey::By(i64::try_from(times).unwrap_or(i64::MAX)),
                None => SlideKey::By(i64::from(frames)),
            };
            self.slide_by_keys(ctx, id, now, slides);
            return;
        }
        let end = self.monitor_end(on, now, 1.0 / fps.max(1.0));
        let to = match jump {
            Some(Jump::Start) => 0.0,
            // M6.1743: a timeline's last frame, as in Encore CS6 (docs/encore-behavior.md 9.161; the start of an empty
            // one). It went to the end, a frame after it.
            Some(Jump::End) => last_frame(self.monitor_seconds(on), fps),
            Some(Jump::Previous(times)) => {
                let points = self.edit_points(on, fps);
                (0..times).fold(now, |at, _| {
                    crate::monitor::prev_point(&points, at, 1.0 / fps)
                })
            }
            Some(Jump::Next(times)) => {
                let points = self.edit_points(on, fps);
                (0..times).fold(now, |at, _| {
                    crate::monitor::next_point(&points, at).unwrap_or(at)
                })
            }
            None => step_frames(now, frames, fps, furthest(end, (num, den))),
        };
        self.set_monitor_playhead(ctx, on, to);
        // M6.1740: however near that is to where it plays (`note_playhead_put`).
        self.note_playhead_put(on);
    }

    /// M6.1749: ← and →, Page Up and Page Down, Home and End (`key`) on slideshow `id`, its playhead at `now`, as Encore
    /// CS6's Monitor has them (docs/encore-behavior.md 9.162): → and Page Down to the next slide, ← and Page Up to the one
    /// before (as many as pressed), End to the last one, each where the transition into it ends, and chosen in the
    /// slideshow viewer ([`Self::go_to_slide`]); nowhere forward from the last slide and back from the first; Home to the
    /// start. From the slide at the playhead; past the show's end, from the slide chosen (the last one when none is).
    /// They stepped a frame, End went to the show's end, Page Up and Page Down to the slides' first frames and its end.
    fn slide_by_keys(&mut self, ctx: &egui::Context, id: u64, now: f64, key: SlideKey) {
        let on = OnMonitor::Show(id);
        let Some((show, places)) = self.viewed_show(id) else {
            return;
        };
        let Some(last) = places.len().checked_sub(1) else {
            return;
        };
        let from = if now + 0.5 / show.fps() < show.seconds() {
            crate::monitor_show::slide_showing(&places, now)
        } else {
            None
        };
        let from = from
            .or_else(|| {
                self.slide_focus
                    .filter(|(show, index)| *show == id && *index <= last)
                    .map(|(_, index)| index)
            })
            .unwrap_or(last);
        let to = match key {
            SlideKey::Start => {
                self.set_monitor_playhead(ctx, on, 0.0);
                self.note_playhead_put(on);
                return;
            }
            SlideKey::Last => last,
            SlideKey::By(slides) => {
                let to = i64::try_from(from)
                    .unwrap_or(i64::MAX)
                    .saturating_add(slides)
                    .clamp(0, i64::try_from(last).unwrap_or(i64::MAX));
                match usize::try_from(to) {
                    Ok(to) if to != from => to,
                    _ => return,
                }
            }
        };
        self.choose_slides(id, to, &[to]);
        self.go_to_slide(ctx, id, to);
    }

    /// M6.1741: how far the playhead of what the Monitor shows (`on`, its playhead at `now`) goes, where the Monitor's bar
    /// ends (M6.1743: a slideshow's → and End stop there; a timeline's go past it and to its last frame): the end of the
    /// whole timeline (its clips, its sound and its subtitles, [`Self::monitor_seconds`]) or slideshow, at least a frame
    /// (`step`); `now` while it has no length.
    pub(crate) fn monitor_end(&mut self, on: OnMonitor, now: f64, step: f64) -> f64 {
        Some(self.monitor_seconds(on))
            .filter(|seconds| *seconds > 0.0)
            .unwrap_or(now)
            .max(step)
    }

    /// Where the previous (`forward` false) or the next GOP of the timeline `id` starts from `now` (seconds), as the
    /// engine finds it; `None` where there is none to go to (M6.1749: the playhead stays; it stepped a frame).
    /// M6.1399: while the GOPs are read (just after the file is imported) the playhead stays at `now` and goes to the
    /// GOP once they are read ([`Self::put_off`]): the window waited for them.
    pub(crate) fn gop_step(
        &mut self,
        ctx: &egui::Context,
        id: TimelineId,
        now: f64,
        forward: bool,
    ) -> Option<f64> {
        let asked = json!({
            "timeline": id.0,
            "time": crate::timeline_view::seconds_to_ticks(now),
            "forward": forward,
        });
        match self.step_gop(&asked) {
            Ok(found) => gop_time(&found),
            Err(error) if error == disccraft_engine::STILL_READING => {
                let ctx = ctx.clone();
                let kind = crate::put_off::PutOffKind::Other;
                let renumbers = crate::put_off_numbers::Renumbers::nothing();
                self.put_off_as(
                    kind,
                    disccraft_build::unread(),
                    renumbers,
                    move |app| match app.step_gop(&asked) {
                        Err(error) if error == disccraft_engine::STILL_READING => {
                            Err(disccraft_build::unread())
                        }
                        answer => {
                            if let Some(to) = answer.ok().as_ref().and_then(gop_time) {
                                set_playhead_seconds(&ctx, id, to);
                            }
                            Ok(())
                        }
                    },
                );
                Some(now)
            }
            Err(_) => None,
        }
    }

    /// `timeline.stepGop` with `asked`, put off by the window ([`Self::gop_step`]).
    fn step_gop(&mut self, asked: &serde_json::Value) -> Result<serde_json::Value, String> {
        let _put_off = disccraft_build::PutOff::begin(!self.wait_reads);
        self.session.execute("timeline.stepGop", asked)
    }

    /// Where Page Up and Page Down stop: the chapter points, and where the video clips start and end.
    /// (M6.1424: a slideshow's slides and its end.) M6.1743: and where the subtitle clips and the audio clips start and
    /// end, as in Encore CS6 (docs/encore-behavior.md 9.161; on a timeline without video too), on the frame of `fps` a
    /// second nearest each (a subtitle from 1 s at frame 30 of NTSC, where a second of sound ends), a frame that
    /// several of them share once.
    fn edit_points(&mut self, on: OnMonitor, fps: f64) -> Vec<f64> {
        let mut points = self.monitor_chapters(on);
        let OnMonitor::Timeline(id) = on else {
            points.push(self.monitor_seconds(on));
            return points;
        };
        for clip in self.timeline_clips(id) {
            points.extend([clip.start, clip.start + clip.duration]);
        }
        points.extend(self.subtitle_edges(id));
        points.extend(self.sound_clip_edges(id));
        let fps = if fps.is_finite() { fps.max(1.0) } else { 1.0 };
        let mut points: Vec<f64> = points
            .into_iter()
            .filter(|point| point.is_finite())
            .map(|point| (point * fps).round().max(0.0) / fps)
            .collect();
        points.sort_by(f64::total_cmp);
        points.dedup_by(|later, earlier| (*later - *earlier).abs() < 1e-6);
        points
    }

    /// M6.1743: where the subtitle clips of timeline `id` start and end, in seconds (a track of a disc's own pictures, where
    /// its last one ends).
    fn subtitle_edges(&mut self, id: TimelineId) -> Vec<f64> {
        let tracks = self
            .session
            .project
            .timeline(id)
            .map_or(0, |timeline| timeline.subtitles.len());
        let mut edges = Vec::new();
        for track in 0..tracks {
            if self.picture_track_path(id, track).is_some() {
                edges.extend(self.picture_subtitles_seconds(id, track));
                continue;
            }
            edges.extend(
                self.track_cues(id, track)
                    .iter()
                    .flat_map(|cue| [cue.start, cue.end]),
            );
        }
        edges
    }
}

/// M6.1749: where a slideshow's keys take its playhead ([`DiscCraftApp::slide_by_keys`]).
#[derive(Clone, Copy)]
enum SlideKey {
    /// Home: the start.
    Start,
    /// End: the last slide.
    Last,
    /// → and Page Down (forward), ← and Page Up (back): as many slides.
    By(i64),
}

/// Home / End / Page Up / Page Down で動かす先（M6.1742: Page Up と Page Down は押した回数も）。
#[derive(Clone, Copy)]
enum Jump {
    Start,
    End,
    Previous(usize),
    Next(usize),
}

/// The time (seconds) a `timeline.stepGop` answer goes to; `None` where there is no GOP to go to (M6.1749).
fn gop_time(found: &serde_json::Value) -> Option<f64> {
    found
        .get("time")
        .and_then(serde_json::Value::as_i64)
        .map(crate::timeline_view::ticks_to_seconds)
}

/// M6.1743: the time of the last frame of `seconds` at `fps` frames a second (the last that starts before `seconds`;
/// 0 where it has no frame).
pub(crate) fn last_frame(seconds: f64, fps: f64) -> f64 {
    if !(seconds.is_finite() && seconds > 0.0 && fps.is_finite() && fps > 0.0) {
        return 0.0;
    }
    let frames = ((seconds * fps - 1e-6).ceil() - 1.0).max(0.0);
    frames / fps
}

/// M6.1757: the keys of the Monitor's playhead (and of a slideshow's slides on it).
const MONITOR_KEYS: [egui::Key; 6] = [
    egui::Key::ArrowLeft,
    egui::Key::ArrowRight,
    egui::Key::Home,
    egui::Key::End,
    egui::Key::PageUp,
    egui::Key::PageDown,
];

/// M6.1757: whether the Monitor's keys (← →, Home, End, Page Up, Page Down) are for it with `panel` in use: the Monitor,
/// the timeline viewer and the slideshow viewer, or no panel yet (Encore CS6 keeps them in the Project, the Properties,
/// the Library and the Layers panels: docs/encore-behavior.md 9.163).
pub(crate) fn monitor_keys_in(panel: Option<crate::workspace::Panel>) -> bool {
    use crate::workspace::Panel;
    matches!(
        panel,
        None | Some(Panel::Monitor | Panel::TimelineViewer | Panel::SlideshowViewer)
    )
}

/// `now` から `frames` フレーム（負なら戻る）動かした時刻。フレームの頭にそろえ、0 から `end` の間に収める。
pub(crate) fn step_frames(now: f64, frames: i32, fps: f64, end: f64) -> f64 {
    let end = if end.is_finite() { end.max(0.0) } else { 0.0 };
    let now = if now.is_finite() { now } else { 0.0 };
    if !(fps.is_finite() && fps > 0.0) {
        return now.clamp(0.0, end);
    }
    let frame = (now * fps).round() + f64::from(frames);
    (frame / fps).clamp(0.0, end)
}

/// Encore の操作バーのボタン（M6.476）: アイコン（押せないときは暗く）と、マウスが乗ったときの箱と金色のアイコン。
/// 押されたか。
fn bar_button(ui: &mut Ui, rect: Rect, icon: Icon, enabled: bool, tip: &str) -> bool {
    let response = ui
        .interact(
            rect,
            ui.scope_id().with(("monitor_transport", tip)),
            if enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        )
        .named(tip, (enabled, false))
        .tip(tip);
    let hovered = enabled && response.hovered();
    if hovered {
        crate::theme::hover_box(ui.painter(), rect);
    }
    let color = if hovered {
        crate::theme::HOVER_ICON.get()
    } else if enabled {
        crate::theme::BAR_ICON.get()
    } else {
        ui.visuals().weak_text_color().gamma_multiply(0.6)
    };
    icons::paint(
        ui.painter(),
        Rect::from_center_size(rect.center(), vec2(BAR_ICON_SIZE, BAR_ICON_SIZE)),
        icon,
        color,
    );
    enabled && response.clicked()
}

/// FilmCraft の小さなタイムライン: 目盛り（FilmCraft の定規と同じ刻み）、チャプターポイントの旗、青い再生ヘッド。
/// 押すかドラッグした位置の秒（フレームにそろえる）を返す。`(now, end, fps)` は再生ヘッド、長さ、フレームレート。
fn scrub_bar(
    ui: &mut Ui,
    bar: Rect,
    (now, end, fps): (f64, f64, f64),
    shown: &str,
    points: &[f64],
) -> Option<f64> {
    let response = ui
        .interact(
            bar,
            ui.scope_id().with("monitor_scrub"),
            Sense::click_and_drag(),
        )
        .item(|| Item::slider(tl!("Playhead"), shown.to_owned()));
    let painter = ui.painter();
    let x_of = |seconds: f64| bar.min.x + ((seconds / end).clamp(0.0, 1.0) as f32) * bar.width();

    // 目盛り: 小さいものは 3.5 pt、大きいものは 8 pt（大きいものは 110 pt 以上、小さいものは 12 pt 以上離す）。
    let frames = (end * fps).max(1.0);
    let frame_px = f64::from(bar.width()) / frames;
    // `as` saturates; the base is a small frame count.
    let base = fps.round().max(1.0) as i64;
    let (minor, major) = craft_timeline::ruler_steps(frame_px, base);
    let mut frame = 0i64;
    for _ in 0..512 {
        // Frame numbers on screen are small; exact in f64.
        let x = bar.min.x + (frame as f64 * frame_px) as f32;
        if x > bar.max.x + 0.5 {
            break;
        }
        let height = if frame % major == 0 { 8.0 } else { 3.5 };
        painter.line_segment(
            [pos2(x, bar.max.y - height), pos2(x, bar.max.y)],
            Stroke::new(crate::theme::HAIRLINE, style::RULER_TICK),
        );
        frame = frame.saturating_add(minor);
    }

    // チャプターポイント: 緑の旗（FilmCraft のマーカー）。
    for point in points {
        let x = x_of(*point);
        craft_timeline::marker_glyph(
            painter,
            Rect::from_min_max(pos2(x - 4.0, bar.min.y), pos2(x + 4.0, bar.min.y + 10.0)),
            3.0,
            craft_timeline::MarkerPart::Whole,
            style::MARKER.get(),
        );
    }

    // 再生ヘッド: 線の上に青い三角。
    let x = x_of(now);
    let head = bar.max.y - 11.0;
    painter.add(egui::Shape::convex_polygon(
        vec![
            pos2(x - 5.5, head),
            pos2(x + 5.5, head),
            pos2(x + 5.5, head + 5.0),
            pos2(x, head + 9.0),
            pos2(x - 5.5, head + 5.0),
        ],
        style::PLAYHEAD_HEAD_BOTTOM,
        Stroke::NONE,
    ));
    painter.line_segment(
        [pos2(x, head + 8.0), pos2(x, bar.max.y)],
        Stroke::new(crate::theme::HAIRLINE, style::PLAYHEAD_LINE),
    );

    // M6.1677: a drag moves it as the pointer moves: held still, a playback goes on from there, as in Encore
    // (docs/encore-behavior.md 9.155; it was put back under the pointer every pass, and the playback waited). M6.1685: and
    // where the drag begins, which a press held still begins too: a slow click (held longer than a click) moved it nowhere.
    if !(response.clicked()
        || response.drag_started()
        || response.dragged() && response.drag_delta().x.abs() > 0.0)
    {
        return None;
    }
    let pointer = response.interact_pointer_pos()?;
    let fraction = f64::from(((pointer.x - bar.min.x) / bar.width().max(1.0)).clamp(0.0, 1.0));
    Some(snap_to_frame(fraction * end, fps))
}

/// `seconds` をいちばん近いフレームの頭にそろえる。
pub(crate) fn snap_to_frame(seconds: f64, fps: f64) -> f64 {
    if fps <= 0.0 || !seconds.is_finite() {
        return seconds.max(0.0);
    }
    ((seconds * fps).round() / fps).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::{
        BarLayout, EXTRA_GAP, MIDDLE_WIDTH, OPEN_WIDTH, SEPARATOR, SPEED_WIDTH, SUBTITLES_WIDTH,
        bar_layout, snap_to_frame, step_frames,
    };

    #[test]
    fn arrow_keys_step_one_frame_within_the_timeline() {
        let fps = 30000.0 / 1001.0;
        let next = step_frames(1.0, 1, fps, 6.0);
        assert_eq!((next * fps).round(), (1.0_f64 * fps).round() + 1.0);
        let back = step_frames(next, -1, fps, 6.0);
        assert_eq!((back * fps).round(), (1.0_f64 * fps).round());
        // 頭より前、終わりより後には行かない。
        assert_eq!(step_frames(0.0, -1, fps, 6.0), 0.0);
        assert_eq!(step_frames(6.0, 1, fps, 6.0), 6.0);
        // 押し続けて 1 フレームに何回か来ても、その分だけ進む。
        let three = step_frames(0.0, 3, 25.0, 6.0);
        assert!((three - 0.12).abs() < 1e-9);
        // 壊れた値でも落ちない。
        assert_eq!(step_frames(f64::NAN, 1, 25.0, 6.0), 0.04);
        assert_eq!(step_frames(2.0, 1, 0.0, 6.0), 2.0);
        assert_eq!(step_frames(2.0, 1, 25.0, f64::NAN), 0.0);
    }

    #[test]
    fn a_scrub_lands_on_a_frame() {
        let fps = 30_000.0 / 1001.0;
        let snapped = snap_to_frame(1.02, fps);
        // Frame 31 of 29.97 fps.
        assert!((snapped - 31.0 / fps).abs() < 1e-9, "{snapped}");
        assert_eq!(snap_to_frame(-1.0, fps), 0.0);
        assert_eq!(snap_to_frame(f64::NAN, fps), 0.0);
        assert_eq!(snap_to_frame(2.0, 0.0), 2.0);
    }

    #[test]
    fn the_bar_centres_encores_buttons_and_drops_extras_when_narrow() {
        let full = SUBTITLES_WIDTH + SEPARATOR + MIDDLE_WIDTH;
        let extras = SPEED_WIDTH + OPEN_WIDTH + 2.0 * EXTRA_GAP;
        // Wide: everything, the middle in the bar's centre (Encore).
        let wide = bar_layout((270.0, 1000.0), 540.0, true);
        assert_eq!(
            wide,
            BarLayout {
                start: 540.0 - full / 2.0,
                subtitles: true,
                speed: true,
                open: true,
            }
        );
        // Room only just for all of it: pushed right up to the left end.
        let tight = bar_layout((100.0, 100.0 + full + extras), 900.0, true);
        assert!(tight.subtitles && tight.speed && tight.open);
        assert_eq!(tight.start, 100.0);
        // A little narrower: the speed menu goes first, then Open Build Output, then the subtitle buttons.
        let no_speed = bar_layout((100.0, 100.0 + full + extras - 1.0), 400.0, true);
        assert!(no_speed.subtitles && !no_speed.speed && no_speed.open);
        let no_open = bar_layout((100.0, 100.0 + full + OPEN_WIDTH), 400.0, true);
        assert!(no_open.subtitles && !no_open.speed && !no_open.open);
        let bare = bar_layout((100.0, 100.0 + full - 1.0), 200.0, true);
        assert_eq!(
            bare,
            BarLayout {
                start: 200.0 - MIDDLE_WIDTH / 2.0,
                subtitles: false,
                speed: false,
                open: false,
            }
        );
        // A slideshow has no subtitles' buttons, however wide the bar.
        let show = bar_layout((270.0, 1000.0), 540.0, false);
        assert!(!show.subtitles && show.speed && show.open);
        assert_eq!(show.start, 540.0 - MIDDLE_WIDTH / 2.0);
        // No room at all: at the left, nothing extra.
        let none = bar_layout((100.0, 120.0), 110.0, true);
        assert_eq!(none.start, 100.0);
        assert!(!none.subtitles && !none.speed && !none.open);
    }
}
