//! 「プロジェクトをチェック」の浮動ウィンドウ（Encore と同じ形。docs/ui-parity.md §3.5）。
//!
//! 上にチェックする項目のチェックボックスと「開始」、下に結果の表（種類 / 問題）と件数を出す。

use crate::DiscCraftApp;
use crate::build_panel::{ProblemView, problem_label};
use crate::i18n::{tl, tlf};
use crate::widgets::CraftTips as _;
use crate::widgets::CraftWidgets as _;

/// The window's size until it is resized: wide enough for the categories' three columns and Start beside them.
const WINDOW_SIZE: egui::Vec2 = egui::vec2(720.0, 400.0);
/// The least it may be resized to.
const WINDOW_MIN: egui::Vec2 = egui::vec2(700.0, 280.0);

/// Kinds of problems the window can look for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CheckCategory {
    /// Button links (Encore: ボタンリンク): targets, links not set, buttons off the frame, the default button.
    ButtonLinks,
    /// First play.
    FirstPlay,
    /// Orphans: items nothing links to.
    Orphans,
    /// End actions.
    EndActions,
    /// Title button.
    TitleButton,
    /// Playlists and slideshows.
    Playlists,
    /// Overrides.
    Overrides,
    /// Remote menus.
    RemoteMenus,
    /// Overlapping buttons (and too many of them).
    OverlappingButtons,
    /// Menu total size: menus without buttons, durations, mixed aspect ratios, Blu-ray menu media.
    MenuSize,
    /// Disc capacity.
    Capacity,
    /// Chapters and trims.
    Chapters,
    /// Timelines whose streams are over the disc's bit rate (Encore: 高すぎるタイムラインビットレート).
    TimelineBitrate,
    /// Subtitles whose text does not fit (Encore: 字幕テキストのオーバーフロー).
    SubtitleOverflow,
    /// Subtitles too close to the one before on a Blu-ray disc (Encore: 字幕の間隔).
    SubtitleSpacing,
    /// A chapter playlist's random or shuffle play that the disc cannot give in full (Encore: 再生の種類, M6.337).
    PlaybackType,
    /// Track and title limits (DiscCraft).
    StreamLimits,
    /// Media files (DiscCraft).
    Media,
    /// Other problems.
    Other,
}

impl CheckCategory {
    /// All categories, in Encore's order (three columns: ボタンリンク / ファーストプレイ / 孤立, エンドアクション /
    /// タイトルボタン / 再生リスト, 上書き / リモートメニュー / 重なったボタン, メニューの合計サイズ / ディスク容量 /
    /// チャプターおよびトリム, 高すぎるタイムラインビットレート / 字幕テキストのオーバーフロー / 字幕の間隔 / 再生の種類),
    /// then DiscCraft's own.
    pub(crate) const ALL: [CheckCategory; 19] = [
        Self::ButtonLinks,
        Self::FirstPlay,
        Self::Orphans,
        Self::EndActions,
        Self::TitleButton,
        Self::Playlists,
        Self::Overrides,
        Self::RemoteMenus,
        Self::OverlappingButtons,
        Self::MenuSize,
        Self::Capacity,
        Self::Chapters,
        Self::TimelineBitrate,
        Self::SubtitleOverflow,
        Self::SubtitleSpacing,
        Self::PlaybackType,
        Self::StreamLimits,
        Self::Media,
        Self::Other,
    ];

    /// Checkbox label for this category.
    #[must_use]
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::ButtonLinks => tl!("Button Links"),
            Self::FirstPlay => tl!("First play"),
            Self::Orphans => tl!("Orphans"),
            Self::EndActions => tl!("End actions"),
            Self::TitleButton => tl!("Title Button"),
            Self::Playlists => tl!("Playlists"),
            Self::Overrides => tl!("Overrides"),
            Self::RemoteMenus => tl!("Remote Menus"),
            Self::OverlappingButtons => tl!("Overlapping Buttons"),
            Self::MenuSize => tl!("Menu Total Size"),
            Self::Capacity => tl!("Disc capacity"),
            Self::Chapters => tl!("Chapters and Trims"),
            Self::TimelineBitrate => tl!("Timeline Bitrate Too High"),
            Self::SubtitleOverflow => tl!("Subtitle Text Overflow"),
            // M6.1354: Encore's name of the item.
            Self::SubtitleSpacing => tl!("Subtitle Gaps"),
            Self::PlaybackType => tl!("Playback Type"),
            Self::StreamLimits => tl!("Track and title limits"),
            Self::Media => tl!("Media files"),
            Self::Other => tl!("Other"),
        }
    }

    /// Category of a problem code.
    #[must_use]
    pub(crate) fn of_code(code: &str) -> Self {
        match code {
            "missingTarget" | "missingButton" | "buttonLinkNotSet" | "buttonOutOfFrame"
            | "badDefaultButton" | "buttonUnreachable" | "menuWithoutExit" => Self::ButtonLinks,
            "firstPlayNotSet" => Self::FirstPlay,
            "unreachableMenu" | "unreachableTimeline" | "leftOff" => Self::Orphans,
            "endActionNotSet" | "resumeOutsideMenu" | "lastMenuWithoutMenu" => Self::EndActions,
            "resumeUnreachable" => Self::ButtonLinks,
            "emptyPlaylist"
            | "emptySlideshow"
            | "badSlideDuration"
            | "emptyChapterPlaylist"
            | "tooManyEntries" => Self::Playlists,
            "menuRemoteNotMenu" | "popupUnused" | "popupWithoutButtons" => Self::RemoteMenus,
            "buttonsOverlap" | "tooManyButtons" => Self::OverlappingButtons,
            "menuWithoutButtons" | "menuDuration" | "menuDurationCut" | "menuAspectMix"
            | "wideMenuButtons" => Self::MenuSize,
            "chapterOrder" | "firstChapter" | "tooManyChapters" | "chaptersShareGop"
            | "chapterMoved" | "chaptersClose" | "trimNotAtGop" | "soundPastEnd"
            | "titleTooLong" | "playlistTooLong" | "emptyClip" => Self::Chapters,
            "timelineBitrateTooHigh" | "tooMuchSound" => Self::TimelineBitrate,
            "subtitleTextOverflow" | "subtitleCharacters" => Self::SubtitleOverflow,
            "subtitleSpacing" => Self::SubtitleSpacing,
            "sourceTooLarge" | "sourceNotCopied" | "optionNeedsHd" => Self::Media,
            "playbackType" => Self::PlaybackType,
            "assetOffline"
            | "missingAsset"
            | "unsupportedMedia"
            | "undecodableVideo"
            | "unreadableFile"
            | "undecodedSound"
            | "partOfDts"
            | "soundLeftOut"
            | "romContent"
            | "flacLpcm"
            | "longGop"
            | "bdLongGop"
            | "bdBigBuffer"
            | "bdKeptFrames"
            | "bdOwnTimes"
            | "picturesLeftOut"
            | "gopShortened"
            | "dolbyDigitalDamaged" => Self::Media,
            "tooManyAudio" | "tooManySubtitles" | "tooManyTitles" | "noTitles" => {
                Self::StreamLimits
            }
            "capacityExceeded"
            | "discTooLarge"
            | "lowBitrate"
            | "layer0TooLarge"
            | "layer1LargerThanLayer0" => Self::Capacity,
            _ => Self::Other,
        }
    }
}

/// State of the window.
#[derive(Clone, Debug)]
pub(crate) struct CheckWindow {
    /// The window is shown.
    pub(crate) open: bool,
    /// Which categories are checked, in `CheckCategory::ALL` order (all true by default).
    pub(crate) enabled: [bool; 19],
}

/// Default state for the check window.
impl Default for CheckWindow {
    /// Creates a closed window with all categories enabled.
    fn default() -> Self {
        Self {
            open: false,
            enabled: [true; 19],
        }
    }
}

impl CheckWindow {
    /// Whether problems of `category` are shown.
    #[must_use]
    pub(crate) fn shows(&self, category: CheckCategory) -> bool {
        CheckCategory::ALL
            .iter()
            .zip(self.enabled.iter())
            .any(|(&cat, &enabled)| cat == category && enabled)
    }
}

/// Problems whose category is enabled.
#[must_use]
pub(crate) fn visible_problems<'a>(
    window: &CheckWindow,
    problems: &'a [ProblemView],
) -> Vec<&'a ProblemView> {
    problems
        .iter()
        .filter(|problem| window.shows(CheckCategory::of_code(&problem.code)))
        .collect()
}

/// Severity text for the table.
#[must_use]
pub(crate) fn severity_label(severity: &str) -> &'static str {
    // Same matching as `theme::Status::of_severity` (the engine may send "Error" or "error").
    let lower = severity.to_lowercase();
    if lower.contains("error") {
        tl!("Error")
    } else if lower.contains("warn") {
        tl!("Warning")
    } else {
        tl!("Info")
    }
}

impl DiscCraftApp {
    /// Draw the window when open.
    pub(crate) fn check_window(&mut self, ui: &mut egui::Ui) {
        if !self.check_window.open {
            return;
        }
        // M9.90: Craft's modeless dialog (no backdrop: the project stays editable while it is open), sized by its edges.
        let answer = crate::widgets::dialog("check_window", tl!("Check Project"))
            .modeless()
            // Wide enough for the categories' three columns and Start beside them.
            .resizable(WINDOW_SIZE, WINDOW_MIN)
            .show(ui, |ui| self.draw_check_window(ui));
        if answer == crate::widgets::DialogAnswer::Closed {
            self.check_window.open = false;
        }
    }

    /// Draw the contents of the check window.
    fn draw_check_window(&mut self, ui: &mut egui::Ui) {
        let _ = ui.horizontal(|ui| {
            self.draw_category_group(ui);
            self.draw_start_button(ui);
        });

        if let Some((subject, open)) = self.draw_results(ui) {
            self.choose_checked(subject, open);
        }
    }

    /// M6.1536: a click on a line of the results chooses its item, as in Encore (docs/encore-behavior.md 9.134): the
    /// Properties panel shows it and the viewers stay as they are; a button's line chooses its menu and the button, the
    /// disc's line the disc. A double-click opens the item in its viewer too, as one in the Project panel (a button's
    /// menu in the Menu Viewer, the button chosen). They did nothing. M6.1584 (9.139): a timeline's or a slideshow's
    /// double-click brings the Monitor forward too, as Encore's.
    fn choose_checked(&mut self, subject: Option<Subject>, open: bool) {
        use crate::app::Selection;
        let (selection, button) = match subject {
            Some(("timeline", id, _)) => {
                (Selection::Timeline(disccraft_project::TimelineId(id)), None)
            }
            Some(("menu", id, button)) => (Selection::Menu(disccraft_project::MenuId(id)), button),
            Some(("playlist", id, _)) => (Selection::Playlist(id), None),
            Some(("slideshow", id, _)) => (Selection::Slideshow(id), None),
            Some(("chapter playlist", id, _)) => (Selection::ChapterPlaylist(id), None),
            Some(("asset", id, _)) => (Selection::Asset(disccraft_project::AssetId(id)), None),
            _ => (Selection::None, None),
        };
        self.select_showing(selection, false);
        if open {
            self.open_viewer(selection);
        }
        let Selection::Menu(menu) = selection else {
            return;
        };
        let held = self
            .session
            .project
            .menu(menu)
            .map_or(0, |menu| menu.buttons.len());
        if let Some(index) = button.filter(|index| *index < held) {
            self.selected_buttons = vec![index];
        }
    }

    /// Draw the category checkbox group.
    fn draw_category_group(&mut self, ui: &mut egui::Ui) {
        let enabled = &mut self.check_window.enabled;

        let _ = ui.group(|ui| {
            let _ = ui.label(tl!("Check for"));
            Self::draw_category_grid(ui, enabled);
        });
    }

    /// Draw the category checkboxes in a three-column grid.
    fn draw_category_grid(ui: &mut egui::Ui, enabled: &mut [bool; 19]) {
        // M6.1403: a group's gap between the columns. With the items' gap, a long name in Japanese (タイムラインの
        // ビットレートが高すぎます) ran almost into the box of the next column.
        let rows = ui.spacing().item_spacing.y;
        let _ = egui::Grid::new("check_categories")
            .num_columns(3)
            .spacing(egui::vec2(crate::theme::GROUP_GAP, rows))
            .show(ui, |ui| {
                for (index, (category, enabled)) in CheckCategory::ALL
                    .into_iter()
                    .zip(enabled.iter_mut())
                    .enumerate()
                {
                    let _ = ui.check(enabled, category.label());

                    if (index + 1) % 3 == 0 {
                        ui.end_row();
                    }
                }
            });
    }

    /// Draw the start button.
    fn draw_start_button(&mut self, ui: &mut egui::Ui) {
        let _ = ui.vertical(|ui| {
            if ui
                .add_sized([88.0, 28.0], crate::theme::default_button(tl!("Start")))
                .clicked()
            {
                self.check_project(ui.ctx());
            }
        });
    }

    /// Draw the results table and footer. Returns the item of the line clicked (M6.1536), and whether it was clicked twice.
    fn draw_results(&self, ui: &mut egui::Ui) -> Option<(Option<Subject>, bool)> {
        let visible = visible_problems(&self.check_window, &self.problems);
        let rows = check_rows(&self.session.project, &visible);
        let count = rows.len();

        let clicked = egui::ScrollArea::vertical()
            .max_height(220.0)
            .show(ui, |ui| Self::draw_results_grid(ui, &rows))
            .inner;

        let _ = ui.label(tlf!("{count} items found.", count = count));
        clicked.and_then(|(line, twice)| rows.get(line).map(|row| (row.subject, twice)))
    }

    /// Draw the results grid: the item's name and its problem; several problems fold under "n errors" (Encore). Returns
    /// the line clicked (M6.1536: anywhere on it, its fold too, as Encore chooses the item of a line clicked), and whether
    /// it was clicked twice.
    fn draw_results_grid(ui: &mut egui::Ui, rows: &[CheckRow]) -> Option<(usize, bool)> {
        // M6.1089 (GitHub PR #138): a name takes a third of the width at the most, and a long problem goes on in the lines
        // below, as wide as the rest.
        let width = ui.available_width();
        // M6.1519: a line out of sight takes the room its cells took when it was last drawn, without being drawn
        // ([`DrawnLines`]). Each pass drew every line: 1,000 of them took 90 to 180 ms of each pass while the window was
        // open on this PC.
        let kept = ui.make_persistent_id("check_results_drawn");
        let mut lines: DrawnLines = ui.data(|data| data.get_temp(kept)).unwrap_or_default();
        let every = lines.draws_every(ui);
        let run = (width.to_bits(), ui.is_sizing_pass());
        let mut drawn = lines.take(run);
        drawn.resize(rows.len(), DrawnRow::default());
        let stops = stops_drawn(rows, &drawn);
        let mut resized = false;
        // (Not while the dialog measures its body: that is not where the lines are.)
        let (clicked, twice) = ui.input(|input| {
            (
                input.pointer.primary_clicked(),
                input
                    .pointer
                    .button_double_clicked(egui::PointerButton::Primary),
            )
        });
        let clicks = clicked && !ui.is_sizing_pass() && ui.is_visible();
        let mut chosen = None;
        #[cfg(test)]
        if !ui.is_sizing_pass() {
            RESULTS_IN_SIGHT.set(ui.clip_rect());
        }
        let _ = crate::theme::table("check_results")
            .num_columns(2)
            .show(ui, |ui| {
                let _ = ui.strong(tl!("Name"));
                let _ = ui.strong(tl!("Problem"));
                ui.end_row();

                for ((index, row), drawn) in rows.iter().enumerate().zip(drawn.iter_mut()) {
                    let key = DrawnRow::key(row, width);
                    // (Each cell has an id of its own: the widgets of a line keep theirs whichever lines are drawn.)
                    let cell = |which: usize| {
                        egui::UiBuilder::new()
                            .id_salt(("check_row_cell", index, which))
                            .layout(egui::Layout::top_down(egui::Align::Min))
                    };
                    let stop = stops.get(index).copied().unwrap_or(true);
                    if !every && !stop && drawn.stands_for(key, ui) {
                        for (which, size) in drawn.cells.into_iter().enumerate() {
                            let _ = ui.scope_builder(cell(which), |ui| ui.set_min_size(size));
                        }
                        ui.end_row();
                        continue;
                    }
                    #[cfg(test)]
                    LINES_DRAWN.set(LINES_DRAWN.get().saturating_add(1));
                    let name = ui.scope_builder(cell(0), |ui| {
                        ui.set_max_width(width / 3.0);
                        let _ = ui.label(row.name.as_str());
                    });
                    let problems = ui.scope_builder(cell(1), |ui| {
                        // (The table does not know its columns yet when it is first drawn.)
                        ui.set_max_width(ui.available_width().max(width / 2.0));
                        Self::draw_row_problems(ui, index, &row.problems);
                    });
                    let cells = [name.response.rect.size(), problems.response.rect.size()];
                    resized |= drawn.key == Some(key) && drawn.cells != cells;
                    let line = name.response.rect.union(problems.response.rect);
                    if clicks && chosen.is_none() && ui.rect_contains_pointer(line) {
                        chosen = Some((index, twice));
                    }
                    *drawn = DrawnRow {
                        key: Some(key),
                        cells,
                        focused: holds_focus(ui, line),
                    };
                    ui.end_row();
                }
            });
        lines.keep(ui, run, drawn, resized);
        ui.data_mut(|data| data.insert_temp(kept, lines));
        chosen
    }

    /// Draw the problems of line `index` of the results.
    fn draw_row_problems(ui: &mut egui::Ui, index: usize, problems: &[(String, String)]) {
        let problem = |ui: &mut egui::Ui, (severity, text): &(String, String)| {
            let _ = problem_label(ui, severity, text.as_str()).tip(severity_label(severity));
        };
        if let [only] = problems {
            problem(ui, only);
            return;
        }
        let _ = crate::widgets::fold(
            ui,
            ("check_row", index),
            tlf!("{count} errors", count = problems.len()),
            (false, None),
            |ui| problems.iter().for_each(|found| problem(ui, found)),
        );
    }
}

#[cfg(test)]
thread_local! {
    /// M6.1519: how many lines of the results this thread has drawn ([`DiscCraftApp::draw_results_grid`]).
    static LINES_DRAWN: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// M6.1519: where the results were last in sight.
    static RESULTS_IN_SIGHT: std::cell::Cell<egui::Rect> = const { std::cell::Cell::new(egui::Rect::NOTHING) };
}

/// M6.1519: in how many runs (a width, and whether it is the dialog's measuring of its body) the lines of the results are
/// kept as they were drawn, at the most.
const KEPT_RUNS: usize = 4;

/// M6.1519: the lines of the results as they were last drawn ([`DiscCraftApp::draw_results_grid`]). A line out of sight
/// is not drawn while it is as it was drawn (its text, the width, how its cells came out in sight: a change of the
/// letters' size draws them all again) and the keyboard does not stop at it or near its focus ([`stops_drawn`]);
/// every line is drawn while a reader of the screen listens (it is told all of them), in a pass with a key pressed or
/// after the focus moved (Tab, the arrows and F6 may move it to a line out of sight), and while text of labels is
/// chosen (egui lets go of the choice when its ends are not drawn).
#[derive(Clone, Debug, Default)]
struct DrawnLines {
    /// The lines of each run ([`KEPT_RUNS`]), the latest first: the dialog measures its body in runs of its own, in other
    /// widths too, and they come out otherwise.
    runs: Vec<((u32, bool), Vec<DrawnRow>)>,
    /// The widget the keyboard's focus was in after the lines were last drawn.
    focus: Option<egui::Id>,
    /// The pass they were last drawn in, and whether every line is drawn in it.
    pass: Option<(u64, bool)>,
}

impl DrawnLines {
    /// Whether every line is drawn in this run (decided once a pass, in its first).
    fn draws_every(&mut self, ui: &egui::Ui) -> bool {
        let pass = ui.ctx().cumulative_pass_nr();
        if let Some((drawn, every)) = self.pass
            && drawn == pass
        {
            return every;
        }
        let keys = ui.input(|input| {
            let pressed =
                |event: &egui::Event| matches!(event, egui::Event::Key { pressed: true, .. });
            input.raw.events.iter().any(pressed)
        });
        let chosen = ui
            .ctx()
            .with_plugin::<egui::text_selection::LabelSelectionState, _>(|state| {
                state.has_selection()
            })
            .unwrap_or(false);
        let every = crate::accessible::listens(ui.ctx())
            || ui.memory(|memory| memory.options.screen_reader || memory.focused() != self.focus)
            || keys
            || chosen;
        self.pass = Some((pass, every));
        every
    }

    /// The lines as they were last drawn in `run`, taken out.
    fn take(&mut self, run: (u32, bool)) -> Vec<DrawnRow> {
        let at = self.runs.iter().position(|(drawn, _)| *drawn == run);
        at.map(|at| self.runs.remove(at).1).unwrap_or_default()
    }

    /// Keeps `drawn`, the lines of `run`, with where the focus is now. A line in sight that came out of another size than
    /// it did before (the letters' size changed) forgets every line, and the pass is drawn again: those out of sight took
    /// the room of their old size.
    fn keep(&mut self, ui: &egui::Ui, run: (u32, bool), drawn: Vec<DrawnRow>, resized: bool) {
        self.focus = ui.memory(|memory| memory.focused());
        if resized {
            self.runs.clear();
            ui.ctx()
                .request_discard("the lines of the check's results came out of another size");
            return;
        }
        self.runs.truncate(KEPT_RUNS - 1);
        self.runs.insert(0, (run, drawn));
    }
}

/// M6.1519: which lines of the results are drawn out of sight too, of those the keyboard stops at (a line of several
/// problems: Tab goes through their folds): the first and the last, each the focus was in when it was last drawn, and
/// the ones before and after it. The framework's Tab and Shift+Tab move the focus to a stop of the pass before.
fn stops_drawn(rows: &[CheckRow], drawn: &[DrawnRow]) -> Vec<bool> {
    let stops: Vec<usize> = rows
        .iter()
        .enumerate()
        .filter(|(_, row)| row.problems.len() > 1)
        .map(|(index, _)| index)
        .collect();
    let mut kept = vec![false; rows.len()];
    let mut keep = |stop: Option<&usize>| {
        if let Some(line) = stop.and_then(|index| kept.get_mut(*index)) {
            *line = true;
        }
    };
    keep(stops.first());
    keep(stops.last());
    for (at, index) in stops.iter().enumerate() {
        if drawn.get(*index).is_some_and(|line| line.focused) {
            keep(Some(index));
            keep(at.checked_sub(1).and_then(|before| stops.get(before)));
            keep(stops.get(at + 1));
        }
    }
    kept
}

/// M6.1519: whether the keyboard's focus is in a widget drawn in `line` (the fold of a line of several problems).
fn holds_focus(ui: &egui::Ui, line: egui::Rect) -> bool {
    let focused = ui.memory(|memory| memory.focused());
    let widget = focused.and_then(|id| ui.ctx().read_response(id));
    widget.is_some_and(|widget| line.contains(widget.rect.center()))
}

/// M6.1519: a line of the results as it was last drawn ([`DrawnLines`]).
#[derive(Clone, Debug, Default)]
struct DrawnRow {
    /// What it was drawn of ([`Self::key`]); `None`: not drawn yet.
    key: Option<u64>,
    /// The size of each of its cells.
    cells: [egui::Vec2; 2],
    /// Whether the keyboard's focus was in it.
    focused: bool,
}

impl DrawnRow {
    /// What the line `row` is drawn of, in a table `width` wide (its fold, open or shut, is drawn while it is in sight).
    fn key(row: &CheckRow, width: f32) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        (row, width.to_bits()).hash(&mut hasher);
        hasher.finish()
    }

    /// Whether the room of the cells stands for the line of `key` that would be drawn next in `ui`: it is as it was drawn,
    /// and out of sight.
    fn stands_for(&self, key: u64, ui: &egui::Ui) -> bool {
        let top = ui.cursor().min.y;
        let clip = ui.clip_rect();
        let [name, problems] = self.cells;
        let height = name.y.max(problems.y);
        let unseen = top > clip.max.y || top + height < clip.min.y;
        self.key == Some(key) && unseen
    }
}

/// One line of the results: an item of the project and what is wrong with it (Encore: 名前 / 問題, one line per item).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct CheckRow {
    /// The item's name (the disc for problems that belong to no item).
    pub(crate) name: String,
    /// Severity and text of each problem.
    pub(crate) problems: Vec<(String, String)>,
    /// M6.1536: the item a click on the line chooses ([`problem_subject`]); `None`: the disc.
    pub(crate) subject: Option<Subject>,
}

/// M6.1536: an item of the project a problem is about: its kind, its id, and the button's index for `menu N button M`
/// ([`problem_subject`]).
pub(crate) type Subject = (&'static str, u64, Option<usize>);

/// The item a problem message starts with: its kind, its id, and the button's index for `menu N button M`.
fn problem_subject(message: &str) -> Option<Subject> {
    const KINDS: [&str; 6] = [
        "chapter playlist",
        "timeline",
        "menu",
        "playlist",
        "slideshow",
        "asset",
    ];
    let (kind, rest) = KINDS.iter().find_map(|kind| {
        let rest = message.strip_prefix(kind)?.strip_prefix(' ')?;
        Some((*kind, rest))
    })?;
    let mut words = rest.split(' ');
    let id = words.next()?.parse().ok()?;
    let button = match (kind, words.next(), words.next()) {
        ("menu", Some("button"), Some(index)) => index.parse().ok(),
        _ => None,
    };
    Some((kind, id, button))
}

/// What stops a build of `project` for certain, for people: each item's name (the disc's for what is no item's) with what is
/// wrong with it, in the window's language (M6.1143).
pub(crate) fn certain_stops(project: &disccraft_project::Project) -> Vec<CheckRow> {
    stop_rows(project, |_| true)
}

/// Those of [`certain_stops`] that a build which failed with `error` refused: it names them (M6.1146).
pub(crate) fn stops_named_in(project: &disccraft_project::Project, error: &str) -> Vec<CheckRow> {
    stop_rows(project, |stop| match stop.item.name(project) {
        Some(name) => error.contains(&format!("\"{name}\"")),
        None => error.contains(&stop.message),
    })
}

fn stop_rows(
    project: &disccraft_project::Project,
    of: impl Fn(&disccraft_build::Fault) -> bool,
) -> Vec<CheckRow> {
    let stops: Vec<ProblemView> = disccraft_build::certain_stops(project)
        .into_iter()
        .filter(of)
        .map(|stop| ProblemView {
            severity: "error".to_owned(),
            code: stop.code,
            message: stop.message,
        })
        .collect();
    check_rows(project, &stops.iter().collect::<Vec<_>>())
}

/// The name of the item a problem is about (`None`: the disc, or an item that no longer exists).
fn subject_name(project: &disccraft_project::Project, message: &str) -> Option<String> {
    let (kind, id, button) = problem_subject(message)?;
    match kind {
        "timeline" => project
            .timeline(disccraft_project::TimelineId(id))
            .map(|timeline| timeline.name.clone()),
        "menu" => {
            let menu = project.menu(disccraft_project::MenuId(id))?;
            Some(match button.and_then(|index| menu.buttons.get(index)) {
                Some(button) => format!("{}: {}", menu.name, button.name),
                None => menu.name.clone(),
            })
        }
        "playlist" => project.playlist(id).map(|playlist| playlist.name.clone()),
        "slideshow" => project
            .slideshow(id)
            .map(|slideshow| slideshow.name.clone()),
        "chapter playlist" => project
            .chapter_playlist(id)
            .map(|playlist| playlist.name.clone()),
        "asset" => project
            .assets
            .get(&disccraft_project::AssetId(id))
            .map(|asset| asset.name.clone()),
        _ => None,
    }
}

/// The text of a problem: Encore's wording for the problems Encore reports, the engine's message for the rest.
pub(crate) fn problem_text(problem: &ProblemView) -> String {
    match problem.code.as_str() {
        "buttonLinkNotSet" => tl!("The link is not set.").to_owned(),
        "endActionNotSet" => tl!("The end action is not set.").to_owned(),
        // M6.528, M6.529: Resume where it cannot go back to a title.
        "resumeOutsideMenu" => {
            tl!("The end action is Resume, which only a menu can do: playback stops here.").to_owned()
        }
        // M6.1531: an end action or override to the last menu where the project has none.
        "lastMenuWithoutMenu" => tl!(
            "It goes to the last menu, and the project has no menu: playback stops here."
        )
        .to_owned(),
        "resumeUnreachable" => tl!(
            "Resume does nothing here: no title's Menu button nor the Title button shows this menu."
        )
        .to_owned(),
        // M6.498: a DVD9's layers at a manual layer break.
        "layer0TooLarge" => {
            tl!("More comes before the layer break than layer 0 holds.").to_owned()
        }
        "layer1LargerThanLayer0" => tl!(
            "More comes after the layer break than before it (layer 1 holds no more than layer 0)."
        )
        .to_owned(),
        // M6.579: a pop-up menu no timeline chooses as its Pop-up Menu.
        "popupUnused" => tl!(
            "No timeline opens this pop-up menu: choose it as the Pop-up Menu in a timeline's properties."
        )
        .to_owned(),
        // M6.1533: one that a timeline chooses, without buttons: it does not pop up.
        "popupWithoutButtons" => tl!(
            "This pop-up menu has no buttons: it does not pop up over the timelines that choose it."
        )
        .to_owned(),
        "unreachableTimeline" => tl!("Orphaned timeline").to_owned(),
        "unreachableMenu" => tl!("Orphaned menu").to_owned(),
        // M6.1143.
        "leftOff" => tl!(
            "Orphaned, and it would stop the build: it is left off the disc."
        )
        .to_owned(),
        // M6.867: what stopped the build without a word here.
        "noTitles" => tl!("There is no timeline or slideshow to put on the disc.").to_owned(),
        // M6.1161: with Reject audio truncation.
        "soundPastEnd" => tlf!(
            "Audio track {n} goes on past the end of the title, and Reject audio truncation is on.",
            n = number_after(&problem.message, "audio track ")
        ),
        "chaptersShareGop" => tlf!(
            "Chapters {a} and {b} fall in the same GOP of the video, which goes on the disc as it is.",
            a = number_after(&problem.message, "chapters "),
            b = number_after(&problem.message, " and ")
        ),
        // M6.1117.
        "chapterMoved" => tlf!(
            "Chapters {a} and {b} fall in the same GOP of the video, which goes on the disc as it is: one starts at the GOP beside it.",
            a = number_after(&problem.message, "chapters "),
            b = number_after(&problem.message, " and ")
        ),
        "chaptersClose" => tlf!(
            "Chapters {a} and {b} are less than half a second apart.",
            a = number_after(&problem.message, "chapters "),
            b = number_after(&problem.message, " and ")
        ),
        "trimNotAtGop" => tlf!(
            "Clip {n} is trimmed inside a GOP of its video, which goes on the disc as it is.",
            n = number_after(&problem.message, "clip ")
        ),
        // M6.1368: what stopped the build with nothing said here.
        "titleTooLong" => {
            let hours = number_after(&problem.message, " would last ");
            if problem.message.contains(" has a gap ") {
                tlf!(
                    "A gap before a video clip would last {n} hours: a title has 10 at the most.",
                    n = hours
                )
            } else if problem.message.contains(" has a picture ") {
                tlf!(
                    "A picture on the video track would last {n} hours: a title has 10 at the most.",
                    n = hours
                )
            } else {
                tlf!(
                    "The title would last {n} hours, up to the end of its last audio clip, subtitle or chapter: it has 10 at the most.",
                    n = hours
                )
            }
        }
        "playlistTooLong" => {
            // (From the end: the playlist's name is in front, and may say anything.)
            let (name, rest) = problem
                .message
                .rsplit_once("\" would last ")
                .unwrap_or_default();
            tlf!(
                "The chapter playlist “{name}” would last {n} hours: a DVD title has 13 at the most.",
                name = name.split_once('"').map_or("", |(_, name)| name),
                n = number_after(rest, "")
            )
        }
        "emptyClip" if problem.message.contains(" has only sound ") => {
            tl!("The timeline's audio clips have nothing left to play: each is trimmed to nothing.").to_owned()
        }
        "emptyClip" => tlf!(
            "Clip {n} has nothing left to play: it is trimmed to nothing.",
            n = number_after(&problem.message, "clip ")
        ),
        "sourceNotCopied" => uncopied_text(&problem.message),
        "optionNeedsHd" => {
            let option = if problem.message.starts_with("Keep Source") {
                tl!("Keep source video")
            } else {
                tl!("Reject audio truncation")
            };
            tlf!(
                "“{option}” is on, and only an HD Blu-ray has it: turn it off, or choose an HD video format.",
                option = option
            )
        }
        // M6.1033.
        "longGop" => tlf!(
            "The video is converted for the DVD: it has a GOP of {n} frames, and a DVD takes {most} at the most.",
            n = number_after(&problem.message, " GOP of "),
            most = number_after(&problem.message, "more than the ")
        ),
        // M6.1034.
        "bdLongGop" => {
            let place = problem.message.split_once(" frames at ");
            let place = place.and_then(|(_, place)| place.split(' ').next());
            tlf!(
                "The video goes on the disc as it is, with a GOP of {n} frames at {time}: a Blu-ray's has {most} at the most. A quality preset converts it.",
                n = number_after(&problem.message, " GOP of "),
                time = place.unwrap_or_default(),
                most = number_after(&problem.message, "more than the ")
            )
        }
        // M6.1334. M6.1343: or more than a Blu-ray player has, in words for one who keeps such video as it is.
        "bdBigBuffer" => {
            let mega = |bits: u64| format!("{:.2}", bits as f64 / 1_000_000.0);
            let level = problem.message.split_once("more than the ");
            let level = level.map_or("", |(_, rest)| rest);
            let asked = mega(number_after(&problem.message, " buffer of "));
            let rate = mega(number_after(&problem.message, " bits at "));
            let (most, top) = (
                mega(number_after(level, "")),
                mega(number_after(level, " bits at ")),
            );
            if level.contains(" of a Blu-ray player") {
                tlf!(
                    "The video goes on the disc as it is, asking for a buffer of {asked} Mbit at {rate} Mbit/s: more than a Blu-ray player has ({most} Mbit at {top} Mbit/s), as graphics cards' exports often ask. Some players may not play it right. A quality preset converts it.",
                    asked,
                    rate,
                    most,
                    top
                )
            } else {
                tlf!(
                    "The video goes on the disc as it is, asking for a buffer of {asked} Mbit at {rate} Mbit/s: its level allows {most} Mbit at {top} Mbit/s. A quality preset converts it.",
                    asked,
                    rate,
                    most,
                    top
                )
            }
        }
        // M6.1361: H.264 kept as it is with the source's video though a player may not play it right.
        "bdKeptFrames" => tlf!(
            "The video goes on the disc as it is, though a decoder keeps {kept} of its frames, more than the {room} the stream says or its level allows. Some players may not play it right. A quality preset converts it.",
            kept = number_after(&problem.message, " keep "),
            room = number_after(&problem.message, "more than the ")
        ),
        "bdOwnTimes" => tl!("The video goes on the disc as it is, though its pictures' messages say other times than they are decoded at. Some players may not play it right. A quality preset converts it.").to_owned(),
        // M6.1322: an asset's own GOP (its quality preset's N Frames). M6.1328: on a Blu-ray too.
        "gopShortened" if problem.message.contains("a Blu-ray allows") => tlf!(
            "Its quality preset's GOP of {n} frames is longer than a Blu-ray takes: it is made {most} frames long.",
            n = number_after(&problem.message, " GOP of "),
            most = number_after(&problem.message, "more than the ")
        ),
        "gopShortened" => tlf!(
            "Its quality preset's GOP of {n} frames is longer than a DVD takes: it is made {most} frames long.",
            n = number_after(&problem.message, " GOP of "),
            most = number_after(&problem.message, "more than the ")
        ),
        // M6.1149.
        "picturesLeftOut" => pace_text(&problem.message),
        "layerBreakPastEnd" => tl!("The layer break is past the end of the video.").to_owned(),
        "unreadableFile" => {
            let reason = problem.message.split_once("cannot be read: ");
            tlf!(
                "The file cannot be read: {message}",
                message = reason.map_or("", |(_, reason)| reason)
            )
        }
        // M6.962: sound DiscCraft has no decoder for.
        "undecodedSound" => tlf!(
            "DiscCraft cannot decode its {kind} sound.",
            kind = sound_kinds(&problem.message, " has ")
        ),
        // M6.763: with Keep Source Video.
        "sourceTooLarge" => tlf!(
            "The video is {size}: larger than a Blu-ray's 1920x1080, and Keep source video is on.",
            size = words_between(&problem.message, " a ", " source")
        ),
        "partOfDts" if problem.message.contains("its videos") => tl!(
            "Some videos of the title have DTS sound and others sound of another kind: DTS goes on the disc as it is, so it cannot play on with other sound. Give the timeline audio tracks."
        )
        .to_owned(),
        "partOfDts" => tlf!(
            "Audio track {n} has DTS sound beside sound of another kind: DTS goes on the disc as it is, so only clips of the same DTS can be on one track.",
            n = number_after(&problem.message, "audio track ")
        ),
        // M6.1089: with Require LPCM for FLAC.
        "flacLpcm" => {
            let n = number_after(&problem.message, "audio track ");
            let file = words_between(&problem.message, "\"", "\" would be converted");
            if problem.message.ends_with("joined to another clip") {
                tlf!(
                    "Audio track {n}: “{file}” would be converted to Dolby Digital, and Require LPCM for FLAC is on. Blu-ray LPCM takes a FLAC file used whole: not cut, moved or joined to another clip.",
                    n = n,
                    file = file
                )
            } else {
                tlf!(
                    "Audio track {n}: “{file}” would be converted to Dolby Digital, and Require LPCM for FLAC is on. Blu-ray LPCM takes FLAC of 16 or 24 bits at 48, 96 or 192 kHz, in a speaker layout it has.",
                    n = n,
                    file = file
                )
            }
        }
        "soundLeftOut" => tlf!(
            "The title plays without the {kinds} sound of its video, which DiscCraft cannot decode.",
            kinds = sound_kinds(&problem.message, " without the ")
        ),
        // M6.1780.
        "dolbyDigitalDamaged" => damaged_text(&problem.message),
        "romContent" => tlf!(
            "The ROM content cannot go on the disc: {message}",
            message = problem.message
        ),
        "firstPlayNotSet" => tl!("First Play is not set.").to_owned(),
        "menuWithoutButtons" => tl!("The menu has no buttons.").to_owned(),
        "buttonsOverlap" => tl!("Buttons overlap.").to_owned(),
        "buttonOutOfFrame" => tl!("The button lies outside the frame.").to_owned(),
        "badDefaultButton" => tl!("The default button does not exist.").to_owned(),
        // M6.698: a button no starting button leads to by the arrow keys.
        "buttonUnreachable" => tl!(
            "The arrow keys cannot reach this button from the button the menu opens on."
        )
        .to_owned(),
        // M6.699: a menu whose links stay among menus for good.
        "menuWithoutExit" => tl!(
            "This menu's links lead only to other menus: nothing goes on to a title, stops, or returns."
        )
        .to_owned(),
        "tooManyButtons" => tl!("There are too many buttons.").to_owned(),
        "wideMenuButtons" => tl!(
            "The 16:9 menu has more than 18 buttons, so on a 4:3 television the highlights are not on the buttons."
        )
        .to_owned(),
        "graphicOutOfFrame" => tl!("A layer lies outside the frame.").to_owned(),
        "emptySlideshow" => tl!("The slideshow has no slides.").to_owned(),
        "emptyPlaylist" => tl!("The playlist has no items.").to_owned(),
        "emptyChapterPlaylist" => tl!("The chapter playlist has no entries.").to_owned(),
        "assetOffline" => tl!("The file is offline.").to_owned(),
        "undecodableVideo" => {
            tl!("The picture cannot be decoded, so the video cannot be converted for this disc.")
                .to_owned()
        }
        "tooManyChapters" => tl!("There are more than 99 chapters.").to_owned(),
        "tooManyAudio" => tl!("There are more than 8 audio tracks.").to_owned(),
        "tooManySubtitles" => tl!("There are more than 32 subtitle tracks.").to_owned(),
        "firstChapter" => tl!("The first chapter is not at the start.").to_owned(),
        "chapterOrder" => tl!("The chapters are out of order.").to_owned(),
        "timelineBitrateTooHigh" => bitrate_text(&problem.message),
        // M6.1246.
        "tooMuchSound" => sound_text(&problem.message),
        "subtitleTextOverflow" => overflow_text(&problem.message),
        "subtitleSpacing" => spacing_text(&problem.message),
        "subtitleCharacters" => characters_text(&problem.message),
        "menuCharacters" => {
            let characters = problem.message.split_once("without a font: ");
            tlf!(
                "No font was found on this computer for some characters of the menu: {text}",
                text = characters.map_or("", |(_, characters)| characters)
            )
        }
        "playbackType" => {
            tl!("On a DVD, random and shuffle play pick from the first 64 entries only.").to_owned()
        }
        // M15.30: the engine's other problems in the window's language (they showed its English message).
        "capacityExceeded" => match numbers(&problem.message)[..] {
            [needed, capacity] if problem.message.starts_with("estimated") => tlf!(
                "The project needs about {needed}, more than the disc holds ({capacity}).",
                needed = crate::build_panel::format_bytes(needed),
                capacity = crate::build_panel::format_bytes(capacity)
            ),
            // The estimate itself failed for want of room: its reason (M6.1712: in words, where it is the video's room).
            _ => too_long_words(&problem.message).unwrap_or_else(|| {
                tlf!(
                    "The project does not fit on the disc: {message}",
                    message = problem.message
                )
            }),
        },
        // M6.1569: of a disc that was built (not in the project's check).
        "discTooLarge" => match numbers(&problem.message)[..] {
            [needed, capacity] => tlf!(
                "The disc was made, but does not fit on the disc chosen: it takes {needed}, {over} more than the {capacity} the disc holds. Lower the video's bit rate, take something off the disc, or choose a larger one.",
                needed = crate::build_panel::format_bytes(needed),
                over = crate::build_panel::format_bytes(needed.saturating_sub(capacity)),
                capacity = crate::build_panel::format_bytes(capacity)
            ),
            _ => problem.message.clone(),
        },
        "unsupportedMedia" => tlf!(
            "The disc's size cannot be estimated: {message}",
            message = problem.message
        ),
        "lowBitrate" => match numbers(&problem.message)[..] {
            [rate, least] => tlf!(
                "The video's bit rate ({rate}) is below {least}: the picture may be poor. Shorten the titles or choose a larger disc.",
                rate = bits_text(rate),
                least = bits_text(least)
            ),
            _ => tl!("The video's bit rate is low: the picture may be poor.").to_owned(),
        },
        "menuAspectMix" => match problem.message.rsplit_once(" as ") {
            Some((_, aspect)) => tlf!(
                "The menus mix 4:3 and 16:9: the disc shows every menu as {aspect}.",
                aspect = aspect
            ),
            None => tl!("The menus mix 4:3 and 16:9.").to_owned(),
        },
        "menuDuration" => tlf!(
            "The menu's duration must be from 1 to {most} seconds.",
            most = disccraft_project::MAX_MENU_SECONDS
        ),
        // M6.1401 (M6.1390).
        "menuDurationCut" => {
            // (Of the menu, there, whole.)
            let numbers = numbers(&problem.message);
            let time = |at: usize| {
                let seconds = numbers.get(at).copied().unwrap_or(0);
                crate::build_panel::elapsed_text(seconds)
            };
            tlf!(
                "One play of the menu is {there} on the disc, not {whole}: the disc has no room for more of its menus.",
                there = time(1),
                whole = time(2)
            )
        }
        "missingAsset" => tl!("A file it uses is missing, or is not of the kind it needs.").to_owned(),
        // M6.1392: an entry of a chapter playlist, which is no link.
        "missingTarget"
            if problem.message.starts_with("chapter playlist ")
                && problem.message.contains(" targets missing chapter ") =>
        {
            tl!("An entry's chapter no longer exists: the disc is made without the entry.").to_owned()
        }
        "missingTarget" => tl!("A link goes to an item that no longer exists.").to_owned(),
        // M6.892: every link but a button's own; First Play's and the Title Button's are in no item's row.
        "missingButton" => {
            let text = tl!(
                "The link chooses a button the menu does not have: the menu opens on its default button."
            );
            if problem.message.starts_with("First Play") {
                format!("{}: {text}", tl!("First Play"))
            } else if problem.message.starts_with("the Title Button") {
                format!("{}: {text}", tl!("Title Button"))
            } else {
                text.to_owned()
            }
        }
        "layerBreakTimeline" => tl!("The layer break's timeline no longer exists.").to_owned(),
        "layerBreakTime" => tl!("The layer break is before the timeline's start.").to_owned(),
        "layerBreakUnused" => {
            tl!("The manual layer break is used only on a dual-layer DVD (DVD9).").to_owned()
        }
        "tooManyTitles" => tl!("A DVD holds at most 99 titles.").to_owned(),
        "tooManyEntries" => tl!("There are more than 99 entries.").to_owned(),
        "badSlideDuration" => {
            tl!("A slide's duration must be from 0.5 seconds to 1 hour.").to_owned()
        }
        "badParentalLevel" => tl!("The parental level is out of range.").to_owned(),
        "badParentalChapter" => tlf!(
            "A chapter's parental alternative cannot be used: the chapter must exist, its level be 2 to 8 and the alternative a video, at most {most} in a timeline.",
            most = disccraft_project::MAX_PARENTAL_CHAPTERS
        ),
        "badRegion" => tl!("The DVD region is not one of 1 to 8.").to_owned(),
        "subtitleCues" => tl!(
            "The subtitles cannot be used: each must start before it ends and after the one before, and a picture subtitle needs its file and a place in the frame."
        )
        .to_owned(),
        "idMismatch" | "nextId" => tl!(
            "The project file does not hold together: it was changed outside DiscCraft."
        )
        .to_owned(),
        _ => problem.message.clone(),
    }
}

/// M6.1533: the problems of an edit the engine refused (after its "validation failed: ": `code: message`, joined by
/// "; "), each as the Check Project window says it. A piece that does not begin with a code belongs to the message
/// before it (a message may hold "; " of its own).
pub(crate) fn refusal_words(problems: &str) -> String {
    let is_code = |word: &str| {
        word.chars().next().is_some_and(|c| c.is_ascii_lowercase())
            && word.chars().all(|c| c.is_ascii_alphanumeric())
    };
    let mut found: Vec<ProblemView> = Vec::new();
    for piece in problems.split("; ") {
        let own = piece.split_once(": ").filter(|(code, _)| is_code(code));
        match (own, found.last_mut()) {
            (Some((code, message)), _) => found.push(ProblemView {
                severity: "error".to_owned(),
                code: code.to_owned(),
                message: message.to_owned(),
            }),
            (None, Some(last)) => {
                last.message.push_str("; ");
                last.message.push_str(piece);
            }
            (None, None) => found.push(ProblemView {
                severity: "error".to_owned(),
                code: String::new(),
                message: piece.to_owned(),
            }),
        }
    }
    let texts: Vec<String> = found.iter().map(problem_text).collect();
    texts.join(" ")
}

/// The number an engine message has after the first `words`.
fn number_after(message: &str, words: &str) -> u64 {
    message
        .split_once(words)
        .and_then(|(_, rest)| numbers(rest).first().copied())
        .unwrap_or_default()
}

/// A clip that Keep source video cannot copy to its title (M6.1368, `sourceNotCopied`).
fn uncopied_text(message: &str) -> String {
    let n = number_after(message, "clip ");
    let rates = message
        .split_once(" plays at ")
        .and_then(|(_, rest)| rest.split_once(" frames a second, not at its title's "));
    if let Some((own, title)) = rates {
        let title = title.split(',').next().unwrap_or_default();
        return tlf!(
            "Clip {n} plays at {own} frames a second and its title at {title}: it cannot be copied, and Keep source video is on.",
            n = n,
            own = own,
            title = title
        );
    }
    if message.contains(" uneven lengths") {
        tlf!(
            "The frames of clip {n} are of uneven lengths: it cannot be copied, and Keep source video is on.",
            n = n
        )
    } else if message.contains(" another coding ") {
        tlf!(
            "Clip {n} is H.264 in an MPEG-2 title, or MPEG-2 in an H.264 one: it cannot be copied, and Keep source video is on.",
            n = n
        )
    } else if let Some((_, rest)) = message.split_once(" shows its first picture ") {
        // M6.1381.
        let seconds = rest.split_once(' ').map_or("", |(seconds, _)| seconds);
        tlf!(
            "Clip {n} shows its first picture {seconds} seconds after its sound: the frames before it are converted, and Keep source video is on.",
            n = n,
            seconds = seconds
        )
    } else if let Some((_, rest)) = message.split_once(" holds its last picture ") {
        // M6.1393.
        let seconds = rest.split_once(' ').map_or("", |(seconds, _)| seconds);
        tlf!(
            "Clip {n} holds its last picture {seconds} seconds after it, to the end of its sound: those pictures are converted, and Keep source video is on.",
            n = n,
            seconds = seconds
        )
    } else if message.contains(" starts on a frame ") {
        tlf!(
            "Clip {n} starts on a frame that needs those before it: it cannot be copied from there, and Keep source video is on.",
            n = n
        )
    } else {
        tlf!(
            "A Blu-ray does not take the video of clip {n} as it is: it cannot be copied, and Keep source video is on.",
            n = n
        )
    }
}

/// A video with pictures that its Blu-ray format does not show (`disccraft_dvd::PaceMisfit`).
fn pace_text(message: &str) -> String {
    // (From the end: the video's name is in front, and may say anything.)
    let (video, rest) = message.rsplit_once("\" has ").unwrap_or(("", message));
    let file = video.split_once('"').map_or("", |(_, name)| name);
    let (rate, rest) = rest.split_once(" pictures a second, ").unwrap_or_default();
    let (format, rest) = rest.split_once(" shows ").unwrap_or_default();
    let (shown, rest) = rest.split_once(", ").unwrap_or_default();
    match rest.split_once("shown by ") {
        Some((_, fits)) => tlf!(
            "“{file}” has {n} pictures a second, and {format} shows {shown}: some are left out, and movement is not smooth. All of them are shown by {fits}.",
            file = file,
            n = rate,
            format = format,
            shown = shown,
            fits = fits
        ),
        None => tlf!(
            "“{file}” has {n} pictures a second, and {format} shows {shown}: some are left out, and movement is not smooth.",
            file = file,
            n = rate,
            format = format,
            shown = shown
        ),
    }
}

/// What sound a message names: the words from `before` up to " sound".
fn sound_kinds<'a>(message: &'a str, before: &str) -> &'a str {
    words_between(message, before, " sound")
}

/// Dolby Digital that is damaged where a title plays it (M6.1780, `dolbyDigitalDamaged`).
fn damaged_text(message: &str) -> String {
    let seconds = words_between(message, " of the file (", " seconds");
    if message.contains(" places from ") {
        tlf!(
            "Its Dolby Digital is damaged in {n} places from {time} of the file ({seconds} seconds in all): the disc is silent there. If that sound matters, use another recording or file of it that is not damaged there.",
            n = number_after(message, " Dolby Digital in "),
            time = words_between(message, " places from ", " of the file"),
            seconds = seconds
        )
    } else {
        tlf!(
            "Its Dolby Digital is damaged at {time} of the file ({seconds} seconds): the disc is silent there. If that sound matters, use another recording or file of it that is not damaged there.",
            time = words_between(message, " Dolby Digital at ", " of the file"),
            seconds = seconds
        )
    }
}

/// The words of `message` from `before` up to `after`.
fn words_between<'a>(message: &'a str, before: &str, after: &str) -> &'a str {
    message
        .split_once(before)
        .and_then(|(_, rest)| rest.split_once(after))
        .map_or("", |(words, _)| words)
}

/// A clip of a Blu-ray whose video is more than the title's sound leaves it (`disccraft_dvd::ClipOverRoom`): one that stops
/// the build, or one that may (M6.1031); or a DVD's streams over what its drive reads. M6.1408: with what is said of the
/// title's subtitles where they are counted with it.
fn bitrate_text(message: &str) -> String {
    let text = over_text(message);
    if message.contains(", with the subtitles,") {
        let subtitles = tl!(
            "The timeline's subtitles take part of the stream too: fewer subtitle tracks leave the video more."
        );
        return format!("{text} {subtitles}");
    }
    text
}

/// What [`disccraft_dvd::ClipOverRoom`] says the room is beside (from the end of its words).
const ROOM_BESIDE: &str = " kbit/s of sound a Blu-ray's stream has room for ";

/// M6.1439: a build's error `message` that is a Blu-ray clip not sent in time (`disccraft_dvd::ClipOverRoom`, as the build
/// found it once the clip was made, or at its start), in the window's words; `None` for any other error.
pub(crate) fn over_room_words(message: &str) -> Option<String> {
    (message.contains("send \"") && message.contains(ROOM_BESIDE)).then(|| bitrate_text(message))
}

/// [`bitrate_text`] but for the subtitles.
fn over_text(message: &str) -> String {
    let over = || {
        // (From the end: the clip's name is in front, and may say anything.)
        let (clip, room) = message.rsplit_once(ROOM_BESIDE)?;
        let rate = number_after(room, "");
        // (Cut to a tenth, not rounded: a rate there is room for. What a clip takes is no less than is said.)
        let tenths = |tenths: u64| format!("{}.{}", tenths / 10, tenths % 10);
        let rate = (rate > 0).then(|| tenths(rate / 100))?;
        let (_, clip) = clip.split_once(" send \"")?;
        if message.ends_with("; the build stops if the video takes that much") {
            let (clip, _) = clip.rsplit_once("\" in time: ")?;
            return Some(tlf!(
                "The bit rate chosen for “{clip}” is more than a Blu-ray has room for beside the timeline's sound ({rate} Mbps at most): the build stops if the video takes it.",
                clip = clip,
                rate = rate
            ));
        }
        let (clip, taken) = clip.rsplit_once("\" in time at ")?;
        let (time, taken) = taken.split_once(": ")?;
        if message.ends_with("; the build stops if it does not") {
            return Some(tlf!(
                "“{clip}” goes on the disc as it is and takes about as much as a Blu-ray has room for beside the timeline's sound ({rate} Mbps) at {time}: the build stops there if it cannot be sent in time.",
                clip = clip,
                rate = rate,
                time = time
            ));
        }
        // (M6.1398: what the build found of video DiscCraft converted at a bit rate it worked out itself.)
        if message.contains("; the disc was made all the same, and a player may stop there") {
            return Some(tlf!(
                "“{clip}”, converted at a bit rate DiscCraft worked out for it, cannot be sent in time at {time} beside the timeline's sound: it takes {needed} Mbps, and a Blu-ray has room for {rate} Mbps. The disc was made all the same, and a player may stop there. Choose a lower bit rate for the clip, use Dolby Digital in place of LPCM, or use fewer audio tracks.",
                clip = clip,
                time = time,
                needed = tenths(number_after(taken, "it takes ").div_ceil(100)),
                rate = rate
            ));
        }
        // (M6.1439: what the build found of video converted at the bit rate chosen for it, once it was made.)
        if taken.starts_with("converted at the bit rate chosen for it") {
            return Some(tlf!(
                "“{clip}”, converted at the bit rate chosen for it, cannot be sent in time at {time} beside the timeline's sound, so the build stops: it takes {needed} Mbps, and a Blu-ray has room for {rate} Mbps. Choose a lower bit rate for the clip in Transcode Settings, use Dolby Digital in place of LPCM, or use fewer audio tracks.",
                clip = clip,
                time = time,
                needed = tenths(number_after(taken, "it takes ").div_ceil(100)),
                rate = rate
            ));
        }
        Some(tlf!(
            "“{clip}” goes on the disc as it is and cannot be sent in time at {time} beside the timeline's sound, so the build stops: it takes {needed} Mbps, and a Blu-ray has room for {rate} Mbps. Convert the clip or lower its bit rate, use Dolby Digital in place of LPCM, or use fewer audio tracks.",
            clip = clip,
            time = time,
            needed = tenths(number_after(taken, "it takes ").div_ceil(100)),
            rate = rate
        ))
    };
    over().unwrap_or_else(|| tl!("The timeline's bit rate is too high.").to_owned())
}

/// M6.1246: a DVD timeline whose sound leaves the video converted beside it too little (`disccraft_dvd::TooMuchSound`): what
/// it takes, by audio track, and the most there is room for.
fn sound_text(message: &str) -> String {
    let told = || {
        let rate = number_after(message, " has sound of ");
        let most = number_after(message, " room for less than ");
        let tracks = words_between(message, " bits per second (", "), and a DVD ");
        let tracks: Vec<String> = tracks
            .split(", ")
            .filter_map(|track| {
                let (number, rate) = track.strip_prefix("audio track ")?.split_once(": ")?;
                Some(format!("{number}: {}", exact_mbps(rate.parse().ok()?)))
            })
            .collect();
        (rate > 0 && most > 0 && !tracks.is_empty()).then(|| {
            tlf!(
                "The timeline's sound takes {rate} (audio tracks {tracks}), and a DVD has room for less than {most} of sound beside video that is converted, so the build stops. Use Dolby Digital in place of PCM, or fewer audio tracks, or PCM of fewer channels.",
                rate = exact_mbps(rate),
                tracks = tracks.join(" / "),
                most = exact_mbps(most)
            )
        })
    };
    told().unwrap_or_else(|| {
        tl!(
            "The timeline's sound leaves too little room for the video that is converted beside it on a DVD, so the build stops. Use Dolby Digital in place of PCM, or fewer audio tracks, or PCM of fewer channels."
        )
        .to_owned()
    })
}

/// A bit rate in bits per second as megabits to the kilobit, up (7.68 Mbps, 4.608 Mbps): a limit not to be rounded.
fn exact_mbps(bits: u64) -> String {
    let kbps = bits.div_ceil(1000);
    let fraction = format!("{:03}", kbps % 1000);
    let fraction = fraction.trim_end_matches('0');
    if fraction.is_empty() {
        format!("{} Mbps", kbps / 1000)
    } else {
        format!("{}.{fraction} Mbps", kbps / 1000)
    }
}

/// The whole numbers in an engine message, in order (the bytes and bit rates of the capacity problems).
fn numbers(message: &str) -> Vec<u64> {
    message
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|digits| digits.parse().ok())
        .collect()
}

/// M6.1712: the estimate's stop for want of room for the video that is converted ("the timelines are too long for the disc
/// capacity (12 s at 0 kbit/s; at least 1000 kbit/s is needed)", and the HD titles' "… in HD (…)" and "… with HD titles
/// (… of HD at …)"), in the window's words: the rate left for that video, or that the rest of the disc leaves it none, and
/// the least it needs. The Project Check, the status bar and **Build Failed** said the engine's English, with a rate below
/// 0 where nothing was left ("(12 s at -1340 kbit/s)").
pub(crate) fn too_long_words(message: &str) -> Option<String> {
    let (_, told) = message.split_once(" too long for the disc capacity")?;
    let (_, told) = told.split_once('(')?;
    let seconds = numbers(told).first().copied()?;
    let rate = number_after(told, " at ");
    let least = number_after(told, "; at least ");
    if least == 0 {
        return None;
    }
    let least = crate::transcode_settings::mbps_text(u32::try_from(least).unwrap_or(u32::MAX));
    // (Less than would show as 0.1 Mbps is none.)
    if rate < 50 {
        return Some(tlf!(
            "The sound, the menus and the rest of the disc leave no room for the video to convert ({seconds} s), which needs {least} at least. Take something off the disc, or choose a larger one.",
            seconds = seconds,
            least = least
        ));
    }
    Some(tlf!(
        "The video to convert ({seconds} s) would have {rate} on this disc, less than the {least} it needs at least. Take something off the disc, or choose a larger one.",
        seconds = seconds,
        rate = crate::transcode_settings::mbps_text(u32::try_from(rate).unwrap_or(u32::MAX)),
        least = least
    ))
}

/// A bit rate in bits per second, as megabits.
fn bits_text(bits: u64) -> String {
    let kbps = u32::try_from(bits / 1000).unwrap_or(u32::MAX);
    crate::transcode_settings::mbps_text(kbps)
}

/// Encore's wording of a subtitle that overflows its text frame: the subtitle track with the in and out points
/// (字幕のオーバーフロー: 字幕トラック 1、00;00;04;00 から 00;00;06;01 まで), or the slide of a slideshow.
fn overflow_text(message: &str) -> String {
    let place = message
        .split_once("subtitle overflow: ")
        .map(|(_, place)| place);
    let track = place.and_then(|place| {
        let (track, span) = place.strip_prefix("subtitle track ")?.split_once(", ")?;
        let (start, end) = span.split_once(" to ")?;
        Some(tlf!(
            "Subtitle overflow: subtitle track {n}, {a} to {b}",
            n = track,
            a = start,
            b = end
        ))
    });
    let slide = place.and_then(|place| {
        let slide = place.strip_prefix("slide ")?;
        Some(tlf!("Subtitle overflow: slide {n}", n = slide))
    });
    track
        .or(slide)
        .unwrap_or_else(|| tl!("Subtitle text does not fit.").to_owned())
}

/// The wording of subtitles with characters that no font has: the track with the first one's time, or the slide, and
/// the characters.
fn characters_text(message: &str) -> String {
    let found = message
        .split_once("without a font: ")
        .and_then(|(_, place)| place.split_once(": "));
    let track = found.and_then(|(place, characters)| {
        let (track, start) = place.strip_prefix("subtitle track ")?.split_once(", ")?;
        Some(tlf!(
            "No font was found on this computer for some characters of subtitle track {n} (the first at {a}): {text}",
            n = track,
            a = start,
            text = characters
        ))
    });
    let slide = found.and_then(|(place, characters)| {
        let slide = place.strip_prefix("slide ")?;
        Some(tlf!(
            "No font was found on this computer for some characters of the subtitle of slide {n}: {text}",
            n = slide,
            text = characters
        ))
    });
    track.or(slide).unwrap_or_else(|| {
        tl!("No font was found on this computer for some characters of the subtitles.").to_owned()
    })
}

/// The wording of a subtitle track whose subtitles are too close on a Blu-ray disc (M6.1354: one row a track, as Encore
/// CS6's): the track and where the first gap is.
fn spacing_text(message: &str) -> String {
    message
        .split_once(": subtitle track ")
        .and_then(|(_, place)| {
            let (track, rest) = place.split_once(", ")?;
            let (_, first) = rest.split_once(" the first ")?;
            let (start, _) = first.split_once(" to ")?;
            Some(tlf!(
                "Subtitles too close for Blu-ray output: subtitle track {n} (the first at {a})",
                n = track,
                a = start
            ))
        })
        .unwrap_or_else(|| tl!("Subtitles too close for Blu-ray output.").to_owned())
}

/// The results by item, in the order the items first appear.
#[must_use]
pub(crate) fn check_rows(
    project: &disccraft_project::Project,
    visible: &[&ProblemView],
) -> Vec<CheckRow> {
    let mut rows: Vec<CheckRow> = Vec::new();
    // M6.1519: where each name's line is (found by going through the lines: 1,000 of them each pass the window was open).
    let mut lines: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for problem in visible {
        let named = subject_name(project, &problem.message);
        // (An item gone since the check is the disc's line, as it is named.)
        let subject = named
            .as_ref()
            .and_then(|_| problem_subject(&problem.message));
        let name = named.unwrap_or_else(|| tl!("Disc").to_owned());
        let entry = (problem.severity.clone(), problem_text(problem));
        match lines.get(&name).and_then(|line| rows.get_mut(*line)) {
            Some(row) => row.problems.push(entry),
            None => {
                let _ = lines.insert(name.clone(), rows.len());
                rows.push(CheckRow {
                    name,
                    problems: vec![entry],
                    subject,
                });
            }
        }
    }
    rows
}

/// Tests for the check window.
#[cfg(test)]
mod spacing_tests {
    use crate::i18n::{Language, set_current, tl};

    /// M6.1519: of many lines of results only those in sight are drawn once they have been, and those are where they are
    /// when every line is drawn (as while a reader of the screen listens), scrolled to the middle too. The fold of a line
    /// keeps the keyboard's focus, and Tab goes on to the next line's and Shift+Tab back, as when every line is drawn.
    /// Every line was drawn in each pass.
    #[test]
    fn only_the_lines_in_sight_are_drawn() {
        use crate::build_panel::ProblemView;
        let mut window = crate::ui_test::Window::new();
        let project = &mut window.app.session.project;
        let video = project.add_asset(std::path::Path::new("clip.m2v")).unwrap();
        let mut problems = Vec::new();
        for line in 0..200 {
            let timeline = project.add_timeline(video, None).unwrap();
            project.timeline_mut(timeline).unwrap().name = format!("Line {line:03}");
            problems.push(ProblemView {
                severity: "warning".to_owned(),
                code: "leftOff".to_owned(),
                message: format!("timeline {} is left off the disc", timeline.0),
            });
        }
        window.app.problems = problems;
        window.app.check_window.open = true;
        // (The Project panel names the timelines too.)
        let lines = |shown: &[(String, egui::Rect)]| -> Vec<(String, egui::Rect)> {
            let in_sight = super::RESULTS_IN_SIGHT.get();
            let lines = shown.iter().filter(|(text, rect)| {
                text.starts_with("Line ") && in_sight.contains(rect.center())
            });
            lines.cloned().collect()
        };
        // (Over a line in the middle of those in sight: the dialog moves as the pointer comes over it.)
        let scroll = |window: &mut crate::ui_test::Window, delta: f32| {
            let shown = lines(window.settle());
            let at = shown
                .get(shown.len() / 2)
                .map(|(_, line)| line.center())
                .unwrap();
            let wheel = egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, delta),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers: egui::Modifiers::NONE,
            };
            let _ = window.pass(vec![egui::Event::PointerMoved(at), wheel]);
            // (Until it has scrolled all the way.)
            for _ in 0..30 {
                let _ = window.pass(Vec::new());
            }
        };
        let _ = window.settle();
        // (The check adds lines of its own.)
        let app = &window.app;
        let rows = super::check_rows(
            &app.session.project,
            &super::visible_problems(&app.check_window, &app.problems),
        );
        let rows = rows.len();
        let mut scrolled = false;
        loop {
            let _ = window.settle();
            super::LINES_DRAWN.set(0);
            let shown = lines(window.pass(Vec::new()));
            let drawn = super::LINES_DRAWN.get();
            // (Those in sight and the stops of the keyboard near its focus, in each run of the pass: the dialog measures
            // its body too. Every line was drawn in each.)
            assert!(
                !shown.is_empty() && drawn < rows / 3,
                "{drawn} of {rows} lines drawn, {} in sight",
                shown.len()
            );
            window.ctx.enable_accesskit();
            let _ = window.settle();
            super::LINES_DRAWN.set(0);
            let all = lines(window.pass(Vec::new()));
            let drawn = super::LINES_DRAWN.get();
            assert!(
                rows > 200 && drawn >= rows && drawn.is_multiple_of(rows),
                "{drawn} of {rows}"
            );
            assert_eq!(shown, all);
            window.ctx.disable_accesskit();
            if scrolled {
                assert!(
                    shown.iter().all(|(text, _)| text.as_str() > "Line 050"),
                    "{shown:?}"
                );
                break;
            }
            scroll(&mut window, -1500.0);
            scrolled = true;
        }

        let focused =
            |window: &crate::ui_test::Window| window.ctx.memory(|memory| memory.focused());
        // The focus on a line's fold, and where Tab or Shift+Tab (`keys`) take it on from there, a pass after each.
        let walk = |window: &mut crate::ui_test::Window,
                    from: egui::Id,
                    keys: [egui::Modifiers; 6],
                    every: bool| {
            window.ctx.memory_mut(|memory| memory.request_focus(from));
            let mut held = Vec::new();
            for key in [None].into_iter().chain(keys.map(Some)) {
                if let Some(modifiers) = key {
                    let _ = window.press(egui::Key::Tab, modifiers);
                }
                let _ = window.settle();
                super::LINES_DRAWN.set(0);
                let _ = window.pass(Vec::new());
                let drawn = super::LINES_DRAWN.get();
                assert!(
                    every || drawn < rows / 3,
                    "{key:?}: {drawn} of {rows} lines drawn"
                );
                held.push(focused(window));
            }
            held
        };
        // On from the last line in sight and back, back from the first and on again: to lines out of sight.
        let (on, back) = (egui::Modifiers::NONE, egui::Modifiers::SHIFT);
        for (last, keys) in [
            (true, [on, on, on, back, back, back]),
            (false, [back, back, back, on, on, on]),
        ] {
            let in_sight = lines(window.settle());
            let (_, line) = if last {
                in_sight.last()
            } else {
                in_sight.first()
            }
            .cloned()
            .unwrap();
            // (The fold of the line: the panels have widgets of their own across from it.)
            let results = super::RESULTS_IN_SIGHT.get();
            let on_line = |widget: egui::Response| {
                let at = widget.rect.center();
                results.contains(at) && (at.y - line.center().y).abs() < line.height()
            };
            let candidates = window
                .ctx
                .memory(|memory| memory.focus_candidates().to_vec());
            let from = candidates.iter().map(|candidate| candidate.id).find(|id| {
                let widget = window.ctx.read_response(*id);
                widget.is_some_and(on_line)
            });
            let from = from.unwrap();
            let skipped = walk(&mut window, from, keys, false);
            // (As while every line is drawn.)
            window.ctx.enable_accesskit();
            let all = walk(&mut window, from, keys, true);
            window.ctx.disable_accesskit();
            // (Each key moved it.)
            let moved = all.windows(2).all(|pair| pair.first() != pair.get(1));
            assert!(all.iter().all(Option::is_some) && moved, "{all:?}");
            assert_eq!(
                skipped,
                all,
                "from the {} line",
                if last { "last" } else { "first" }
            );
        }
    }

    /// M6.1403: in Japanese, a group's gap parts the categories' columns, and Start is beside the last column. A long
    /// name ran almost into the box of the next column.
    #[test]
    fn the_categories_columns_are_apart() {
        set_current(Language::Ja);
        let mut window = crate::ui_test::Window::new();
        window.app.check_window.open = true;
        let shown = window.settle().to_vec();
        let style = window.ctx.global_style();
        let (icon, spacing) = (style.spacing.icon_width, style.spacing.icon_spacing);
        let at = |text: &str| {
            shown
                .iter()
                .find(|(shown, _)| shown == text)
                .map(|(_, rect)| *rect)
        };
        let row = [
            tl!("Timeline Bitrate Too High"),
            tl!("Subtitle Text Overflow"),
            tl!("Subtitle Gaps"),
        ];
        let rects: Vec<_> = row.iter().filter_map(|text| at(text)).collect();
        assert_eq!(rects.len(), 3, "{row:?} in {shown:?}");
        for (left, right) in rects.iter().zip(rects.iter().skip(1)) {
            let gap = right.left() - (icon + spacing) - left.right();
            eprintln!("gap {gap}");
            assert!(
                gap >= crate::theme::GROUP_GAP - 1.0,
                "{gap} between {left:?} and {right:?}"
            );
        }
        let start = at(tl!("Start"));
        let last = rects.last().map(|rect| rect.right());
        assert!(
            start
                .zip(last)
                .is_some_and(|(start, last)| start.left() > last),
            "Start {start:?} after {last:?}"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{CheckCategory, CheckWindow, overflow_text, severity_label, visible_problems};
    use crate::build_panel::ProblemView;
    use crate::i18n::{Language, set_current};

    /// The overflow of a timeline's subtitle names its track and times; a slide's names the slide (whatever the
    /// language of the words around them).
    #[test]
    fn overflow_names_the_subtitle() {
        let text = overflow_text(
            "timeline 3 subtitle overflow: subtitle track 1, 00;00;04;00 to 00;00;06;01",
        );
        assert!(
            text.contains(" 1") && text.contains("00;00;04;00") && text.contains("00;00;06;01"),
            "{text}"
        );
        assert!(!text.contains("timeline 3"), "{text}");
        let text = overflow_text("slideshow 9 subtitle overflow: slide 2");
        assert!(text.contains(" 2") && !text.contains('9'), "{text}");
        assert!(!overflow_text("something else").contains("something"));
    }

    /// M6.909, M6.1031: a clip over the room its title's sound leaves is shown with its name, whatever that is, the most there
    /// is room for, and, where it stops the build, with what it takes and when.
    #[test]
    fn a_clip_over_the_room_names_the_room() {
        // (As `disccraft_dvd::ClipOverRoom` says it.)
        let room = "beside 13824 kbit/s of sound a Blu-ray's stream has room for";
        let stops = |clip: &str, rate: u32| {
            super::bitrate_text(&format!(
                "timeline 3 cannot send \"{clip}\" in time at 00;00;07;00: as it is, it takes 34210 kbit/s, and {room} {rate} \
                 kbit/s; convert the clip, give it a lower bit rate, use Dolby Digital in place of LPCM, or fewer sounds"
            ))
        };
        let near = |clip: &str, rate: u32| {
            super::bitrate_text(&format!(
                "timeline 3 may not send \"{clip}\" in time at 00;00;07;00: as it is, it takes 34210 kbit/s, and {room} {rate} \
                 kbit/s; the build stops if it does not"
            ))
        };
        let chosen = |clip: &str, rate: u32| {
            super::bitrate_text(&format!(
                "timeline 3 may not send \"{clip}\" in time: its bit rate of 34210 kbit/s was chosen, and {room} {rate} \
                 kbit/s; the build stops if the video takes that much"
            ))
        };
        let odd = "9\" in time at 1: it takes 5 kbit/s of sound a Blu-ray's stream has room for 6";
        for clip in ["movie", odd] {
            let texts = [
                stops(clip, 31_626),
                near(clip, 31_626),
                chosen(clip, 31_626),
            ];
            let has = |words: &str| texts.each_ref().map(|text| text.contains(words));
            assert_eq!(has(clip), [true; 3], "{texts:?}");
            assert_eq!(has("31.6 Mbps"), [true; 3], "{texts:?}");
            assert_eq!(has("34.3 Mbps"), [true, false, false], "{texts:?}");
            assert_eq!(has("00;00;07;00"), [true, true, false], "{texts:?}");
            assert!(texts[0] != texts[1] && texts[1] != texts[2]);
        }
        // M6.1439: video converted at the bit rate chosen for it that the build found not in time once it was made has
        // words of its own (it had those of video that goes on the disc as it is).
        let made = super::bitrate_text(&format!(
            "invalid project: \"Movie\" cannot send \"movie\" in time at 00;00;07;00: converted at the bit rate chosen for \
             it, it takes 34210 kbit/s, and {room} 31626 kbit/s; choose a lower bit rate, use Dolby Digital in place of \
             LPCM, or fewer sounds"
        ));
        assert!(
            made.contains("movie")
                && made.contains("00;00;07;00")
                && made.contains("34.3 Mbps")
                && made.contains("31.6 Mbps"),
            "{made}"
        );
        assert_ne!(made, stops("movie", 31_626));
        let dvd = super::bitrate_text(
            "timeline 7 bit rate 10536000 exceeds 9800000 bits per second (video 9000000, audio 1536000)",
        );
        assert!(!dvd.is_empty() && !dvd.contains("Mbps"), "{dvd}");
        // Sound that leaves the video nothing: there is no rate to name.
        assert_eq!(stops("movie", 0), dvd);
        // M6.1408: what it takes with the timeline's subtitles.
        let with = super::bitrate_text(&format!(
            "timeline 3 cannot send \"movie\" in time at 00;00;07;00: as it is, with the subtitles, it takes 34210 kbit/s, \
             and {room} 31626 kbit/s; convert the clip, give it a lower bit rate, use Dolby Digital in place of LPCM, fewer \
             sounds or fewer subtitle tracks"
        ));
        let subtitles = crate::i18n::tl!(
            "The timeline's subtitles take part of the stream too: fewer subtitle tracks leave the video more."
        );
        assert_eq!(with, format!("{} {subtitles}", stops("movie", 31_626)));
        // (A DVD's too.)
        let dvd_with = super::bitrate_text(
            "timeline 7 has peaks of its bit rate that, with the subtitles, leave the sound no room (video 9200000, audio \
             448000, 448000 with its packs)",
        );
        assert_eq!(dvd_with, format!("{dvd} {subtitles}"));
    }

    /// M6.1712: a disc that leaves the video it converts too little room, or none, says so in the window's words, with no
    /// rate below 0: in the Project Check, in the status bar (the estimate after an edit) and in **Build Failed**. They
    /// said the engine's English, which had a rate below 0 where nothing was left ("(12 s at -1340 kbit/s)").
    #[test]
    fn a_disc_without_room_for_its_converted_video_says_so() {
        set_current(Language::Ja);
        let none = "invalid: the timelines are too long for the disc capacity (12 s at 0 kbit/s; at least 1000 kbit/s is \
                    needed)";
        let little = "invalid: the timelines are too long for the disc capacity (3600 s at 900 kbit/s; at least 1000 \
                      kbit/s is needed)";
        let hd = "invalid: the titles are too long for the disc capacity with HD titles (600 s of HD at 0 kbit/s; at \
                  least 3000 kbit/s is needed)";
        let problem = |message: &str| {
            super::problem_text(&ProblemView {
                severity: "error".to_owned(),
                code: "capacityExceeded".to_owned(),
                message: message.to_owned(),
            })
        };
        let told = [none, little, hd].map(|message| {
            [
                problem(message),
                crate::undecoded::error_words(message),
                crate::build_failure::words_of(message).unwrap_or_default(),
            ]
        });
        let [none, little, hd] = told.map(|[check, status, build]| {
            assert_eq!((&status, &build), (&check, &check));
            check
        });
        assert_eq!(
            [none, little, hd],
            [
                "音、メニューなど、ディスクのほかのものが場所を取り、変換するビデオ（12 秒）の入る所が残りません（少なくとも 1 Mbps 要ります）。ディスクに入れるものを減らすか、大きいディスクを選んでください。",
                "変換するビデオ（3600 秒）は、このディスクでは 0.9 Mbps にしかならず、少なくとも要る 1 Mbps に足りません。ディスクに入れるものを減らすか、大きいディスクを選んでください。",
                "音、メニューなど、ディスクのほかのものが場所を取り、変換するビデオ（600 秒）の入る所が残りません（少なくとも 3 Mbps 要ります）。ディスクに入れるものを減らすか、大きいディスクを選んでください。",
            ]
        );
        // (Another stop of the estimate keeps its reason.)
        let other =
            problem("invalid: the menus and the subtitles take more than the disc capacity leaves");
        assert!(other.contains("the menus and the subtitles"), "{other}");
    }

    /// Every problem the engine reports shows in the window's words, not its English message (M15.30); the
    /// capacity problems keep their sizes.
    #[test]
    fn the_engines_problems_are_in_the_windows_words() {
        set_current(Language::Ja);
        let view = |code: &str, message: &str| ProblemView {
            severity: "error".to_owned(),
            code: code.to_owned(),
            message: message.to_owned(),
        };
        for (code, message) in [
            (
                "missingTarget",
                "menu 1 button 0 targets missing timeline 4",
            ),
            (
                "missingTarget",
                "chapter playlist 5 entry 1 targets missing chapter 7 of timeline 2",
            ),
            (
                "missingButton",
                "First Play chooses button 4 of menu 1, which has 3: the menu opens on its default button",
            ),
            (
                "missingAsset",
                "timeline 2 references missing video asset 7",
            ),
            (
                "menuDuration",
                "menu 3 must stay between 1 and 64800 seconds",
            ),
            (
                "menuDurationCut",
                "menu 3 plays 4200 of its 7384 seconds: the disc has no room for more of its menus",
            ),
            (
                "menuAspectMix",
                "menus mix 4:3 and 16:9; the disc shows every menu as 16:9",
            ),
            (
                "layerBreakTimeline",
                "the layer break's timeline 5 does not exist",
            ),
            (
                "layerBreakTime",
                "the layer break time is before the timeline's start",
            ),
            (
                "layerBreakUnused",
                "the manual layer break is used only for a dual-layer DVD (DVD9)",
            ),
            ("tooManyTitles", "DVD supports at most 99 titles, found 120"),
            (
                "tooManyEntries",
                "chapter playlist 1 has more than 99 entries",
            ),
            (
                "badSlideDuration",
                "slideshow 1 slide 0 duration is outside 0.5s..=1h",
            ),
            ("badParentalLevel", "parental level 9 is outside 1..=8"),
            (
                "lastMenuWithoutMenu",
                "timeline 2 end action is Return to Last Menu, and the project has no menu: playback stops there",
            ),
            (
                "popupWithoutButtons",
                "menu 3 is a timeline's Pop-up Menu, but has no buttons: no pop-up menu shows on the disc",
            ),
            (
                "badParentalChapter",
                "a parental alternative of \"Main\": level 1 is outside 2..=8",
            ),
            ("badRegion", "DVD region 9 is outside 1..=8"),
            (
                "subtitleCues",
                "subtitle asset 3: subtitle 2 is out of order",
            ),
            (
                "subtitleCharacters",
                "timeline 3 subtitles have characters without a font: subtitle track 1, 00;00;01;00: \u{e000} (U+E000)",
            ),
            (
                "subtitleCharacters",
                "slideshow 3 subtitles have characters without a font: slide 2: \u{e000} (U+E000)",
            ),
            (
                "menuCharacters",
                "menu 3 has characters without a font: \u{e000} (U+E000)",
            ),
            (
                "noTitles",
                "the project has no timeline or slideshow to put on a disc",
            ),
            (
                "soundPastEnd",
                "timeline 2 audio track 1 goes on past the end of the title (00;00;04;00), and Reject Blu-ray Audio Truncation is on: trim its end or turn the option off",
            ),
            (
                "chaptersShareGop",
                "timeline 2 chapters 1 and 2 (00;00;00;00 and 00;00;00;03) fall in the same GOP of the video, which goes on the disc as it is",
            ),
            (
                "chapterMoved",
                "timeline 2 chapters 1 and 2 (00;00;00;00 and 00;00;00;03) fall in the same GOP of the video, which goes on the disc as it is: one starts at the GOP beside it",
            ),
            (
                "chaptersClose",
                "timeline 2 chapters 2 and 3 are less than half a second apart (frames: 1)",
            ),
            (
                "trimNotAtGop",
                "timeline 2 clip 1 is trimmed to a frame that starts no GOP of its video, which goes on the disc as it is",
            ),
            (
                "titleTooLong",
                "timeline 2 has a gap before a video clip that would last 12 hours (a title has 10 at most)",
            ),
            (
                "titleTooLong",
                "timeline 2 has a picture on its video track that would last 12 hours (a title has 10 at most)",
            ),
            (
                "titleTooLong",
                "timeline 2 with its sound, subtitles and chapters would last 12 hours (a title has 10 at most)",
            ),
            (
                "playlistTooLong",
                "timeline 2 chapter playlist \"The \"best\" of it\" would last 16 hours (a title of a DVD has 13 at most)",
            ),
            (
                "emptyClip",
                "timeline 2 has only sound with nothing left to play: its start is at its end or after it",
            ),
            (
                "emptyClip",
                "timeline 2 clip 1 has nothing left to play: its end is at its start or before it",
            ),
            (
                "sourceNotCopied",
                "timeline 2 clip 1 plays at 25.000 frames a second, not at its title's 23.976, and Keep Source Video is on: turn it off, or choose a transcode preset for the clip",
            ),
            (
                "sourceNotCopied",
                "timeline 2 clip 1 cannot go on the disc as it is, and Keep Source Video is on: turn it off, or choose a transcode preset for the clip",
            ),
            (
                "sourceNotCopied",
                "timeline 2 clip 1 is of another coding than its title, and Keep Source Video is on: turn it off, or choose a transcode preset for the clip",
            ),
            (
                "sourceNotCopied",
                "timeline 2 clip 1 starts on a frame that cannot be decoded without those before it, and Keep Source Video is on: turn it off, or choose a transcode preset for the clip",
            ),
            (
                "sourceNotCopied",
                "timeline 2 clip 1 has frames of uneven lengths, and Keep Source Video is on: turn it off, or choose a transcode preset for the clip",
            ),
            (
                "sourceNotCopied",
                "timeline 2 clip 1 shows its first picture 2.5 seconds after its sound, and Keep Source Video is on: turn it off, or choose a transcode preset for the clip",
            ),
            (
                "sourceNotCopied",
                "timeline 2 clip 1 holds its last picture 14.0 seconds after it, to the end of its sound, and Keep Source Video is on: turn it off, or choose a transcode preset for the clip",
            ),
            (
                "optionNeedsHd",
                "Reject Blu-ray Audio Truncation is on, which only an HD Blu-ray has: turn it off, or choose an HD video format",
            ),
            (
                "longGop",
                "asset 3 has a GOP of 25 frames at frame 120, more than the 18 a DVD allows, and is converted for it",
            ),
            (
                "gopShortened",
                "asset 3 has its own GOP of 18 frames, more than the 15 a DVD allows, and is made 15 frames long",
            ),
            (
                "gopShortened",
                "asset 3 has its own GOP of 30 frames, more than the 24 a Blu-ray allows, and is made 24 frames long",
            ),
            (
                "bdLongGop",
                "asset 3 has a GOP of 250 frames at 00;00;10;10 of the file, more than the 24 of a Blu-ray, and goes on the disc as it is",
            ),
            (
                "bdBigBuffer",
                "asset 3 asks for a buffer of 9011200 bits at 25000000 bit/s, more than the 7340032 bits at 60000000 bit/s of its level, and goes on the disc as it is",
            ),
            (
                "bdBigBuffer",
                "asset 3 asks for a buffer of 40000000 bits at 20000000 bit/s, more than the 30000000 bits at 40000000 bit/s of a Blu-ray player, and goes on the disc as it is",
            ),
            (
                "bdKeptFrames",
                "asset 3 has a decoder keep 5 frames, more than the 4 it says or its level allows, and goes on the disc as it is",
            ),
            (
                "bdOwnTimes",
                "asset 3 has pictures whose messages say other times than they are decoded at, and goes on the disc as it is",
            ),
            (
                "picturesLeftOut",
                "timeline 2: \"a.mp4\" has 25 pictures a second, 1080p24 shows 24, and some are left out; all of them are shown by 1080i50",
            ),
            (
                "picturesLeftOut",
                "menu 4: \"a.mp4\" has 37 pictures a second, 1080p24 shows 24, and some are left out",
            ),
            (
                "layerBreakPastEnd",
                "timeline 2 layer break (00;00;05;00) is past the end of the video (00;00;04;00)",
            ),
            (
                "unreadableFile",
                "asset 1 cannot be read: unsupported media: unrecognised format",
            ),
            (
                "undecodedSound",
                "asset 1 has Dolby TrueHD sound, which DiscCraft cannot decode",
            ),
            (
                "sourceTooLarge",
                "asset 1 is too large: a 3840x2160 source cannot be copied to an HD Blu-ray profile without a transcode preset to convert it",
            ),
            (
                "partOfDts",
                "timeline 2 audio track 1 has DTS sound beside sound of another kind; DTS goes on the disc as it is, and only clips of the same DTS can be on one track",
            ),
            (
                "partOfDts",
                "timeline 2: some of its videos have DTS sound and others sound of another kind; DTS goes on the disc as it is, so it cannot play on with other sound",
            ),
            (
                "flacLpcm",
                "timeline 2 audio track 1: \"a.flac\" would be converted to Dolby Digital, and Require LPCM for FLAC is on: Blu-ray LPCM takes a FLAC file used whole, not cut, moved or joined to another clip",
            ),
            (
                "flacLpcm",
                "timeline 2 audio track 1: \"a.flac\" would be converted to Dolby Digital, and Require LPCM for FLAC is on: Blu-ray LPCM takes FLAC of 16 or 24 bits at 48, 96 or 192 kHz, in a speaker layout it has",
            ),
            (
                "soundLeftOut",
                "timeline 2 plays without the DTS sound of its video, which DiscCraft cannot decode",
            ),
            (
                "dolbyDigitalDamaged",
                "asset 2 has damaged Dolby Digital at 00;00;04;00 of the file (0.03 seconds): the disc is silent there. If that sound matters, use another recording or file of it that is not damaged there",
            ),
            (
                "dolbyDigitalDamaged",
                "asset 2 has damaged Dolby Digital in 3 places from 00;00;04;00 of the file (2.02 seconds in all): the disc is silent there. If that sound matters, use another recording or file of it that is not damaged there",
            ),
            (
                "tooMuchSound",
                "timeline 2 has sound of 9216000 bits per second (audio track 1: 4608000, audio track 2: 4608000), and a DVD has room for less than 7680000 beside video that is converted: use Dolby Digital in place of PCM, or fewer audio tracks, or PCM of fewer channels",
            ),
            ("idMismatch", "asset key 3 does not match id 4"),
            ("nextId", "menu id 9 is not below next_id 4"),
            (
                "capacityExceeded",
                "estimated 5000000000 bytes exceeds capacity 4700000000 bytes",
            ),
            (
                "discTooLarge",
                "the disc was made, but takes 4800000000 bytes, more than the 4700000000 bytes of the disc chosen: lower the video's bit rate, take something off the disc, or choose a larger one",
            ),
            (
                "lowBitrate",
                "video bitrate 1500000 is below 2000000 bits per second",
            ),
        ] {
            let text = super::problem_text(&view(code, message));
            assert!(
                !text.is_empty() && !text.contains(message) && !text.is_ascii(),
                "{code}: {text}"
            );
        }
        let text = super::problem_text(&view(
            "capacityExceeded",
            "estimated 5000000000 bytes exceeds capacity 4700000000 bytes",
        ));
        assert!(
            text.contains("4.66 GiB") && text.contains("4.38 GiB"),
            "{text}"
        );
        // (The estimate itself failed: its numbers are seconds and a bit rate.)
        let text = super::problem_text(&view(
            "capacityExceeded",
            "invalid: the timelines are too long for the disc capacity (36000 s at 900 kbit/s; at least 1000 kbit/s is \
             needed)",
        ));
        assert!(
            text.contains("36000 ") && text.contains("0.9 Mbps"),
            "{text}"
        );
        // M6.867: the numbers of the chapters, not of the timeline.
        for (code, message, numbers) in [
            (
                "chaptersShareGop",
                "timeline 7 chapters 4 and 5 (00;00;00;00 and 00;00;00;03) fall in the same GOP of the video, which goes on the disc as it is",
                ["4", "5"],
            ),
            (
                "soundPastEnd",
                "timeline 7 audio track 2 goes on past the end of the title (00;00;04;00), and Reject Blu-ray Audio Truncation is on: trim its end or turn the option off",
                ["2", ""],
            ),
            (
                "titleTooLong",
                "timeline 7 with its sound, subtitles and chapters would last 12 hours (a title has 10 at most)",
                ["12", "10"],
            ),
            (
                "playlistTooLong",
                "timeline 7 chapter playlist \"The \"best\" of it\" would last 16 hours (a title of a DVD has 13 at most)",
                ["「The \"best\" of it」", "16 "],
            ),
            (
                "emptyClip",
                "timeline 7 clip 3 has nothing left to play: its end is at its start or before it",
                ["3", ""],
            ),
            (
                "sourceNotCopied",
                "timeline 7 clip 3 plays at 25.000 frames a second, not at its title's 50.000, and Keep Source Video is on: turn it off, or choose a transcode preset for the clip",
                ["25.000", " 50.000 "],
            ),
            (
                "sourceNotCopied",
                "timeline 7 clip 3 shows its first picture 2.5 seconds after its sound, and Keep Source Video is on: turn it off, or choose a transcode preset for the clip",
                ["3", "2.5 "],
            ),
            (
                "sourceNotCopied",
                "timeline 7 clip 3 holds its last picture 14.0 seconds after it, to the end of its sound, and Keep Source Video is on: turn it off, or choose a transcode preset for the clip",
                ["3", "14.0 "],
            ),
            (
                "optionNeedsHd",
                "Keep Source Video is on, which only an HD Blu-ray has: turn it off, or choose an HD video format",
                ["元の映像を維持", "HD"],
            ),
            (
                "longGop",
                "asset 7 has a GOP of 25 frames at frame 120, more than the 18 a DVD allows, and is converted for it",
                ["25", "18"],
            ),
            (
                "gopShortened",
                "asset 7 has its own GOP of 18 frames, more than the 15 a DVD allows, and is made 15 frames long",
                ["18", "15"],
            ),
            (
                "bdLongGop",
                "asset 7 has a GOP of 250 frames at 00;00;10;10 of the file, more than the 24 of a Blu-ray, and goes on the disc as it is",
                ["00;00;10;10 に 250 ", "24"],
            ),
            (
                "bdBigBuffer",
                "asset 7 asks for a buffer of 2293760 bits at 8000000 bit/s, more than the 1835008 bits at 15000000 bit/s of its level, and goes on the disc as it is",
                ["2.29", "1.84"],
            ),
            // M6.1343: more than a Blu-ray player has, said as that.
            (
                "bdBigBuffer",
                "asset 7 asks for a buffer of 40000000 bits at 20000000 bit/s, more than the 30000000 bits at 40000000 bit/s of a Blu-ray player, and goes on the disc as it is",
                [
                    "20.00 Mbit/s で 40.00 Mbit",
                    "Blu-ray のプレーヤーの上限 (40.00 Mbit/s で 30.00 Mbit)",
                ],
            ),
            // M6.1361: the frames a decoder keeps, and the most it may.
            (
                "bdKeptFrames",
                "asset 7 has a decoder keep 5 frames, more than the 4 it says or its level allows, and goes on the disc as it is",
                ["5 ", "4 "],
            ),
        ] {
            let text = super::problem_text(&view(code, message));
            assert!(
                numbers.iter().all(|number| text.contains(number)) && !text.contains('7'),
                "{text}"
            );
        }
        // M6.962: what the sound is, and how large the video.
        for (code, message, kinds) in [
            (
                "undecodedSound",
                "asset 1 has Dolby TrueHD sound, which DiscCraft cannot decode",
                "Dolby TrueHD",
            ),
            (
                "sourceTooLarge",
                "asset 7 is too large: a 3840x2160 source cannot be copied to an HD Blu-ray profile without a transcode preset to convert it",
                "3840x2160",
            ),
            (
                "soundLeftOut",
                "timeline 7 plays without the DTS / MLP sound of its video, which DiscCraft cannot decode",
                "DTS / MLP",
            ),
            // M6.1780.
            (
                "dolbyDigitalDamaged",
                "asset 7 has damaged Dolby Digital in 3 places from 00;00;04;00 of the file (2.02 seconds in all): the disc is silent there. If that sound matters, use another recording or file of it that is not damaged there",
                "00;00;04;00 から 3 か所で、Dolby Digital が壊れています（合わせて 2.02 秒）",
            ),
            (
                "dolbyDigitalDamaged",
                "asset 7 has damaged Dolby Digital at 00;00;04;00 of the file (0.03 seconds): the disc is silent there. If that sound matters, use another recording or file of it that is not damaged there",
                "00;00;04;00 で、Dolby Digital が壊れています（0.03 秒）",
            ),
        ] {
            let text = super::problem_text(&view(code, message));
            assert!(text.contains(kinds) && !text.contains('7'), "{text}");
        }
        let text = super::problem_text(&view(
            "lowBitrate",
            "video bitrate 1500000 is below 2000000 bits per second",
        ));
        assert!(
            text.contains("1.5 Mbps") && text.contains("2 Mbps"),
            "{text}"
        );
        // M6.1246: the sound by audio track, and the limit to the kilobit (not 7.7); not the timeline's number.
        let sound = |tracks: &str| {
            view(
                "tooMuchSound",
                &format!(
                    "timeline 3 has sound of 9216000 bits per second ({tracks}), and a DVD has room for less than 7680000 \
                     beside video that is converted: use Dolby Digital in place of PCM, or fewer audio tracks, or PCM of \
                     fewer channels"
                ),
            )
        };
        let tracks = sound("audio track 1: 4608000, audio track 2: 4608000");
        let text = super::problem_text(&tracks);
        assert_eq!(
            text,
            "タイムラインの音声は 9.216 Mbps（オーディオトラック 1: 4.608 Mbps / 2: 4.608 Mbps）ですが、DVD で変換するビデオと\
             一緒に入れられる音声は 7.68 Mbps 未満なので、ビルドが止まります。PCM の代わりに Dolby Digital を使うか、オーディオ\
             トラックを減らすか、PCM のチャンネルを減らしてください。"
        );
        set_current(Language::En);
        assert_eq!(
            super::problem_text(&tracks),
            "The timeline's sound takes 9.216 Mbps (audio tracks 1: 4.608 Mbps / 2: 4.608 Mbps), and a DVD has room for \
             less than 7.68 Mbps of sound beside video that is converted, so the build stops. Use Dolby Digital in place \
             of PCM, or fewer audio tracks, or PCM of fewer channels."
        );
        // (DTS at 1509.75 kbit/s, up to the kilobit.)
        let dts = super::problem_text(&sound("audio track 1: 1509750, audio track 2: 4608000"));
        assert!(
            dts.contains("(audio tracks 1: 1.51 Mbps / 2: 4.608 Mbps)"),
            "{dts}"
        );
        // Of its video's own sound, which names no track.
        let own = super::problem_text(&sound("its video's own"));
        assert!(
            own.starts_with("The timeline's sound leaves too little room"),
            "{own}"
        );
        assert_eq!(
            CheckCategory::of_code("tooMuchSound"),
            CheckCategory::TimelineBitrate
        );
    }

    /// Maps one code for every category and an unknown code.
    #[test]
    fn of_code_maps_each_category() {
        assert_eq!(
            CheckCategory::of_code("missingTarget"),
            CheckCategory::ButtonLinks
        );
        assert_eq!(
            CheckCategory::of_code("buttonUnreachable"),
            CheckCategory::ButtonLinks
        );
        // M6.699: a loop of menus is about the links between them (GitHub PR #40 filed it under End Actions).
        assert_eq!(
            CheckCategory::of_code("menuWithoutExit"),
            CheckCategory::ButtonLinks
        );
        assert_eq!(
            CheckCategory::of_code("endActionNotSet"),
            CheckCategory::EndActions
        );
        assert_eq!(
            CheckCategory::of_code("lastMenuWithoutMenu"),
            CheckCategory::EndActions
        );
        assert_eq!(
            CheckCategory::of_code("popupWithoutButtons"),
            CheckCategory::RemoteMenus
        );
        assert_eq!(
            CheckCategory::of_code("firstPlayNotSet"),
            CheckCategory::FirstPlay
        );
        assert_eq!(
            CheckCategory::of_code("unreachableMenu"),
            CheckCategory::Orphans
        );
        assert_eq!(
            CheckCategory::of_code("chapterOrder"),
            CheckCategory::Chapters
        );
        assert_eq!(CheckCategory::of_code("assetOffline"), CheckCategory::Media);
        assert_eq!(
            CheckCategory::of_code("tooManyAudio"),
            CheckCategory::StreamLimits
        );
        assert_eq!(
            CheckCategory::of_code("capacityExceeded"),
            CheckCategory::Capacity
        );
        assert_eq!(
            CheckCategory::of_code("buttonsOverlap"),
            CheckCategory::OverlappingButtons
        );
        assert_eq!(
            CheckCategory::of_code("menuWithoutButtons"),
            CheckCategory::MenuSize
        );
        assert_eq!(
            CheckCategory::of_code("emptySlideshow"),
            CheckCategory::Playlists
        );
        assert_eq!(CheckCategory::of_code("unknown"), CheckCategory::Other);
    }

    /// Hides problems from disabled categories.
    #[test]
    fn visible_problems_hides_disabled_category() {
        let mut window = CheckWindow::default();

        for (enabled, category) in window.enabled.iter_mut().zip(CheckCategory::ALL) {
            *enabled = category != CheckCategory::ButtonLinks;
        }

        let problems = vec![
            ProblemView {
                severity: "error".to_owned(),
                code: "missingTarget".to_owned(),
                message: "link".to_owned(),
            },
            ProblemView {
                severity: "warning".to_owned(),
                code: "unknown".to_owned(),
                message: "other".to_owned(),
            },
        ];

        let visible = visible_problems(&window, &problems);

        assert_eq!(visible.len(), 1);
        assert!(visible.iter().any(|problem| problem.message == "other"));
    }

    /// Uses the current language for severity labels.
    #[test]
    fn severity_label_uses_current_language() {
        set_current(Language::En);

        assert_eq!(severity_label("error"), "Error");
        assert_eq!(severity_label("warning"), "Warning");
        assert_eq!(severity_label("info"), "Info");

        set_current(Language::Ja);
    }

    /// Default window is closed and has every category enabled.
    #[test]
    fn default_window_is_closed_with_all_categories_enabled() {
        let window = CheckWindow::default();

        assert!(!window.open);
        assert!(window.enabled.iter().all(|enabled| *enabled));
    }

    /// Encore lists one line per item, and words the common problems its own way.
    #[test]
    fn results_are_grouped_by_item() -> Result<(), Box<dyn std::error::Error>> {
        set_current(Language::En);
        let mut project = disccraft_project::Project::default();
        let video = project.add_asset(std::path::Path::new("a.m2v"))?;
        let timeline = project.add_timeline(video, None)?;
        let name = project
            .timeline(timeline)
            .map(|timeline| timeline.name.clone())
            .unwrap_or_default();
        let problem = |code: &str, message: String| ProblemView {
            severity: "warning".to_owned(),
            code: code.to_owned(),
            message,
        };
        let problems = [
            problem(
                "endActionNotSet",
                format!("timeline {} end action is not set", timeline.0),
            ),
            problem(
                "capacityExceeded",
                "estimated 9 bytes exceeds capacity 1 bytes".to_owned(),
            ),
            problem(
                "unreachableTimeline",
                format!("timeline {} is unreachable", timeline.0),
            ),
        ];
        let visible: Vec<&ProblemView> = problems.iter().collect();
        let rows = super::check_rows(&project, &visible);
        assert_eq!(rows.len(), 2);
        let first = rows.first().ok_or("no rows")?;
        assert_eq!(first.name, name);
        let texts: Vec<&str> = first
            .problems
            .iter()
            .map(|(_, text)| text.as_str())
            .collect();
        assert_eq!(texts, ["The end action is not set.", "Orphaned timeline"]);
        let second = rows.get(1).ok_or("one row")?;
        assert_eq!(second.name, "Disc");
        // A problem with wording of its own, and one that keeps the engine's message.
        let more = [
            problem("menuWithoutButtons", "menu 99 has no buttons".to_owned()),
            problem("navigation", "something else".to_owned()),
        ];
        let visible: Vec<&ProblemView> = more.iter().collect();
        let texts: Vec<String> = super::check_rows(&project, &visible)
            .iter()
            .flat_map(|row| row.problems.iter().map(|(_, text)| text.clone()))
            .collect();
        assert_eq!(texts, ["The menu has no buttons.", "something else"]);
        set_current(Language::Ja);
        Ok(())
    }

    /// M6.1089 (GitHub PR #138): a long problem goes on in the lines below, beside a long name too, and folded under "n
    /// errors" too: it ran out of the window, where it cannot be read.
    #[test]
    fn a_long_problem_stays_inside_the_window() {
        const WIDTH: f32 = 680.0;
        let problem = ("error".to_owned(), "The file cannot be read. ".repeat(12));
        let row = |name: &str, count: usize| super::CheckRow {
            name: name.to_owned(),
            problems: vec![problem.clone(); count],
            subject: None,
        };
        let rows = [
            row("Timeline 1", 1),
            row(&"A long name of a timeline ".repeat(6), 1),
            row("Menu 1", 2),
        ];
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let mut heights = Vec::new();
        for _ in 0..4 {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.set_width(WIDTH);
                let _ = crate::DiscCraftApp::draw_results_grid(ui, &rows);
                assert!(ui.min_rect().width() <= WIDTH + 1.0, "{:?}", ui.min_rect());
                heights.push(ui.min_rect().height());
            });
            output.textures_delta.clear();
        }
        // Two lines of text at least in each of the first two rows, and what is drawn settles.
        let last = heights
            .split_last()
            .map(|(last, before)| (*last, before.last().copied()));
        assert!(
            last.is_some_and(|(last, before)| last > 100.0 && Some(last) == before),
            "{heights:?}"
        );
    }

    /// M6.601 (a tester's crash): clicking "n errors" in the results opens the item's problems under it. It panicked:
    /// the fold sits in a cell of the table, which lays out across, and egui indents only a column.
    #[test]
    fn opening_an_items_problems_shows_them() {
        fn texts(shape: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
            match shape {
                egui::Shape::Text(text) => out.push((
                    text.galley.text().to_owned(),
                    text.galley.rect.translate(text.pos.to_vec2()),
                )),
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| texts(shape, out)),
                _ => {}
            }
        }
        let rows = [super::CheckRow {
            name: "Menu 1".to_owned(),
            problems: vec![
                ("error".to_owned(), "first problem".to_owned()),
                ("warning".to_owned(), "second problem".to_owned()),
            ],
            subject: None,
        }];
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let frame = |events: Vec<egui::Event>, time: f64| {
            let input = egui::RawInput {
                events,
                time: Some(time),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                let _ = crate::DiscCraftApp::draw_results_grid(ui, &rows);
            });
            output.textures_delta.clear();
            let mut painted = Vec::new();
            output
                .shapes
                .iter()
                .for_each(|clipped| texts(&clipped.shape, &mut painted));
            painted
        };
        let closed = frame(Vec::new(), 0.0);
        assert!(!closed.iter().any(|(text, _)| text == "first problem"));
        // The fold's heading: the one text with the count (the name has a 1, the problems are hidden).
        let heading = closed
            .iter()
            .find(|(text, _)| text.contains('2'))
            .map(|(_, rect)| rect.center());
        assert!(heading.is_some(), "no heading in {closed:?}");
        let at = heading.unwrap_or_default();
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let _ = frame(vec![egui::Event::PointerMoved(at), press(true)], 0.1);
        let _ = frame(vec![press(false)], 0.2);
        let open = frame(Vec::new(), 0.3);
        for text in ["first problem", "second problem"] {
            assert!(
                open.iter().any(|(shown, _)| shown == text),
                "{text} in {open:?}"
            );
        }
    }

    /// The item is read from the head of the engine's message.
    #[test]
    fn the_subject_is_read_from_the_message() {
        assert_eq!(
            super::problem_subject("menu 4 button 2 has no link"),
            Some(("menu", 4, Some(2)))
        );
        assert_eq!(
            super::problem_subject("chapter playlist 7 has no entries"),
            Some(("chapter playlist", 7, None))
        );
        // M6.698: the arrow-key check's message names the menu and the button (GitHub PR #39 had a colon after the
        // menu, which filed it under the disc).
        assert_eq!(
            super::problem_subject(
                "menu 3 button 0 cannot be reached with the arrow keys from the button the menu opens on"
            ),
            Some(("menu", 3, Some(0)))
        );
        assert_eq!(super::problem_subject("menus mix 4:3 and 16:9"), None);
        assert_eq!(super::problem_subject("timeline x"), None);
    }

    /// M6.1536: a click on a line of the results chooses its item, as in Encore (docs/encore-behavior.md 9.134): a
    /// button's line its menu and the button, a timeline's the timeline, the disc's the disc, the viewers staying as
    /// they are. A double-click on the button's line opens the menu in the Menu Viewer with the button chosen, and on the
    /// timeline's the Timeline Viewer. They did nothing. M6.1584 (9.139): a timeline's and a slideshow's double-click
    /// bring the Monitor forward too, as Encore's (the Menu Viewer stayed in front of it); the disc's leaves the viewers.
    #[test]
    fn a_line_clicked_chooses_its_item() {
        #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
        use crate::app::Selection;
        use crate::build_panel::ProblemView;
        use crate::workspace::Panel;
        use serde_json::json;
        let mut window = crate::ui_test::Window::new();
        let menu = window.run("menu.create", json!({"name": "Scenes"}))["menu"]
            .as_u64()
            .unwrap();
        for label in ["Go", "Back"] {
            let _ = window.run("menu.addButton", json!({"menu": menu, "label": label}));
        }
        let timeline = window.timeline_with_video();
        let show = window.run("slideshow.create", json!({"name": "Photos"}))["slideshow"]
            .as_u64()
            .unwrap();
        let project = &window.app.session.project;
        let found = project.menu(disccraft_project::MenuId(menu)).unwrap();
        let button = format!("{}: {}", found.name, found.buttons[1].name);
        let timeline_name = (project.timeline(disccraft_project::TimelineId(timeline)))
            .unwrap()
            .name
            .clone();
        let problem = |code: &str, message: String| ProblemView {
            severity: "warning".to_owned(),
            code: code.to_owned(),
            message,
        };
        window.app.problems = vec![
            problem("linkNotSet", format!("menu {menu} button 1 has no link")),
            problem(
                "endActionNotSet",
                format!("timeline {timeline} end action is not set"),
            ),
            problem(
                "endActionNotSet",
                format!("slideshow {show} end action is not set"),
            ),
            problem(
                "capacityExceeded",
                "estimated 9 bytes exceeds capacity 1 bytes".to_owned(),
            ),
        ];
        window.app.check_window.open = true;
        window.app.select(Selection::None);
        window.app.show_panel(Panel::TimelineViewer);
        let _ = window.settle();
        let menu_id = disccraft_project::MenuId(menu);
        let _ = window.click(&button);
        assert_eq!(window.app.selection, Selection::Menu(menu_id));
        assert_eq!(window.app.selected_buttons, [1]);
        assert!(
            window.app.panel_front(Panel::TimelineViewer),
            "the viewers stay"
        );
        let _ = window.click(crate::i18n::tl!("Disc"));
        assert_eq!(window.app.selection, Selection::None);
        let _ = window.click(&timeline_name);
        assert_eq!(
            window.app.selection,
            Selection::Timeline(disccraft_project::TimelineId(timeline))
        );
        // Twice: the item opens in its viewer.
        let twice = |window: &mut crate::ui_test::Window, text: &str| {
            let at = window.text_at(text);
            let press = |pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            let events = vec![
                egui::Event::PointerMoved(at),
                press(true),
                press(false),
                press(true),
                press(false),
            ];
            let _ = window.pass(events);
            let _ = window.settle();
        };
        twice(&mut window, &button);
        assert_eq!(window.app.selection, Selection::Menu(menu_id));
        assert_eq!(window.app.selected_buttons, [1]);
        assert!(window.app.panel_front(Panel::MenuViewer), "the menu opened");
        twice(&mut window, &timeline_name);
        assert!(
            window.app.panel_front(Panel::TimelineViewer),
            "the timeline opened"
        );
        assert!(window.app.panel_front(Panel::Monitor), "with the Monitor");
        window.app.show_panel(Panel::MenuViewer);
        twice(&mut window, "Photos");
        assert_eq!(window.app.selection, Selection::Slideshow(show));
        assert!(
            window.app.panel_front(Panel::SlideshowViewer),
            "the slideshow opened"
        );
        assert!(window.app.panel_front(Panel::Monitor), "with the Monitor");
        window.app.show_panel(Panel::MenuViewer);
        twice(&mut window, crate::i18n::tl!("Disc"));
        assert_eq!(window.app.selection, Selection::None);
        assert!(
            window.app.panel_front(Panel::MenuViewer),
            "the viewers stay"
        );
        assert!(window.app.panel_front(Panel::SlideshowViewer));
    }
}
