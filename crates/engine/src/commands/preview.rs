//! ディスクの VM プレビュー（`preview.*`）。
//!
//! プレビューはディスクのナビゲーションを [`disccraft_vm`] で動かし、リモコン操作だけを受け取ります。
//! ディスクは 3 通りで開きます: ビルドせずにプロジェクトから（Encore のプロジェクトプレビュー。ビルドが
//! 書くのと同じモデルを `disccraft_dvd::preview_model` で作る）、ビルドした `VIDEO_TS` から、ビルドした `BDMV`
//! から（HDMV の解釈器 [`disccraft_vm::BdVm`]。プレイリストをプロジェクトのタイムラインとメニューに対応させて、
//! 画面には DVD と同じ形の状態を返す）。
//! 開いたモデルと現在の位置をセッションに保持します（プロジェクト文書ではないので Undo には入りません）。

use super::always_enabled;
use crate::params::opt_str;
use crate::{CommandResult, CommandSpec, Session};
use disccraft_build::StopItem;
use disccraft_project::{DiscKind, MenuId, Project, Timeline, TimelineId, UserOp};
use disccraft_vm::{
    BdDisc, BdLocation, BdState, BdVm, DiscFiles, DiscModel, Key, Location, MenuStart, Registers,
    Vm, load_bdmv_from, load_video_ts_from,
};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

mod menu_play;
use menu_play::MenuPlay;

/// M6.1659: the user operations that keep a number typed for a chapter from going there.
const CHAPTER_OPS: [UserOp; 2] = [UserOp::ChapterPlay, UserOp::TimeSearch];
/// The Blu-ray's UO mask table (field 0 in the most significant bit): the subtitles on or off, and another subtitle.
const UO_SUBTITLE_SHOWN: u64 = 1 << (63 - 26);
const UO_SUBTITLE_CHANGE: u64 = 1 << (63 - 27);

/// プレビューの状態。
pub(crate) struct Preview {
    /// 読み込んだディスク。
    model: Option<DiscModel>,
    /// 現在の位置。
    location: Location,
    /// VM のレジスタ（GPRM と SPRM）。キーを押す間も持ち越す（再生リストや上書きがタイトルをまたいで続く）。
    registers: Registers,
    /// Blu-ray のプロジェクトのプレビューか。
    bluray: bool,
    /// Blu-ray のタイトルごとの、ポップアップメニュー（リモートメニューがポップアップのメニューなら、そのページの
    /// PGCN。最初のページが先。ないタイトルは空）。モデルのタイトルの順（タイムライン、スライドショー、チャプター
    /// 再生リスト）。
    popups: Vec<Vec<u16>>,
    /// 再生中のタイトルの上に出ているポップアップメニュー（PGCN とハイライトしているボタン）。
    popup: Option<(u16, u8)>,
    /// ビルドした Blu-ray を開いているときのディスク（このときは上の DVD のモデルを使わない）。
    bd: Option<BdPreview>,
    /// M6.1168: ディスクにあるとおりのプロジェクト（ディスクに入れないものはなく、ボタンのトランジションは隠しタイトル）。
    /// メニューとタイトルの番号は、これで数えたもの。
    project: Option<Box<Project>>,
    /// プロジェクトから開いたとき、ビルドがディスクに入れないもの。
    left_off: Vec<disccraft_build::LeftOff>,
    /// M6.1746: whether the Title key of the Blu-ray that the project makes goes nowhere
    /// ([`disccraft_build::top_menu_goes_nowhere`]).
    title_key_goes_nowhere: bool,
    /// M6.1538: the menu's play, in a preview of the project (not of a built disc).
    menu_play: Option<MenuPlay>,
    /// M6.1680: the preview of a built DVD, whose MENU key in a menu does what the disc's navigation does (the root menu
    /// of the title played last, [`Vm::menu_key_on_the_disc`]); in the project's preview it resumes, as in Encore CS6's.
    disc_menu_key: bool,
}

/// ビルドした Blu-ray のプレビュー: ナビゲーション、今の状態、プレイリストとプロジェクトの対応。
pub(crate) struct BdPreview {
    disc: BdDisc,
    state: BdState,
    /// プレイリストの並び（[`bd_layout`]）。
    layout: BdLayout,
    /// タイムラインごとのポップアップメニューのページ（メニューの順の 1 から。IG のページ n が n 番目）。
    popups: Vec<Vec<u16>>,
    /// ページを 1 つの IG にまとめたメニュー（M10.26）: まとまりごとのメニューの順（0 から、最初のページが先）。
    /// 最初のページのプレイリストで IG のページ n を見ているときは、n 番目のページのメニュー。
    groups: Vec<Vec<usize>>,
}

/// ビルドした Blu-ray のプレイリストの番号の並び（[`bd_layout`]）。
struct BdLayout {
    /// タイトルのプレイリストごとの、プレビューが知らせるタイトル（DVD と同じ番号: タイムライン、スライドショー、
    /// チャプター再生リストの順）と、再生する視聴制限の版（[`disccraft_project::Timeline::parental_variants`] の
    /// 番号。視聴制限のチャプターのあるタイムラインだけ）。
    titles: BTreeMap<u32, (u32, Option<usize>)>,
    /// M6.1310: タイムラインの部分（チャプターの終了時のアクション）のプレイリストごとの、その最初のチャプター
    /// （0 から。[`disccraft_project::Project::bd_chapter_parts`]）。マーク m はチャプター m + これ。
    parts: BTreeMap<u32, u32>,
    /// M6.1651: タイムラインの部分のうち、タイムライン（その版）の最後の部分でないもののプレイリスト。その最後の
    /// マークで次のチャプターを押しても、プレーヤーは何もしない（次の印がない。encore-behavior.md 9.149）。
    inner_parts: BTreeSet<u32>,
    /// メニューのプレイリストの最初の番号（プロジェクトのメニューの順に続く）。
    menu_base: u32,
}

/// ビルドした Blu-ray のプレイリストの番号の並び（Blu-ray のビルドと同じ）: タイムラインのタイトル、視聴制限の
/// チャプターの代わりの映像の隠しタイトル（M6.548）、スライドショー、中身のあるチャプター再生リスト、視聴制限の版
/// （M6.548）、タイムラインの部分（M6.1310: チャプターの終了時のアクションで分けたもの）、そしてメニューが 1 つずつ
/// （M6.555: 再生リストはプレイリストを持たず、項目のタイトルのプレイリストを順に再生する）。M6.552: タイトルのプレイリストを、プレビューが知らせるタイトルの番号と版に読み替える表も（隠し
/// タイトルはタイトルとして数えない。版はそのタイムラインのタイトルの別の版）。
fn bd_layout(project: &Project) -> BdLayout {
    let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    let timelines = count(project.timelines.len());
    let slideshows = count(project.slideshows.len());
    let versions = project.bd_parental_versions();
    // The hidden titles a build adds for parental chapters' alternative videos (after the timelines).
    let hidden = count(
        project
            .with_parental_clips()
            .map_or(0, |(_, clips)| clips.len()),
    );
    let mut titles = BTreeMap::new();
    let title_of = |index: usize| count(index).saturating_add(1);
    // M6.1310: the title the preview reports for a timeline is its DVD title (the main timeline's is 1); its playlist
    // stays in the timelines' order, as the Blu-ray numbers them.
    let order = project.dvd_timeline_order();
    let reported = |id: &TimelineId| {
        order
            .iter()
            .position(|known| known == id)
            .map_or(0, title_of)
    };
    for (index, id) in project.timelines.keys().enumerate() {
        let parental = versions.iter().any(|(timeline, _)| timeline == id);
        titles.insert(title_of(index), (reported(id), parental.then_some(0)));
    }
    let mut next = timelines.saturating_add(hidden).saturating_add(1);
    for index in 0..project.slideshows.len() {
        titles.insert(next, (timelines.saturating_add(title_of(index)), None));
        next = next.saturating_add(1);
    }
    for (index, list) in project.chapter_playlists.values().enumerate() {
        if list.chapters.is_empty() {
            continue;
        }
        let title = timelines
            .saturating_add(slideshows)
            .saturating_add(title_of(index));
        titles.insert(next, (title, None));
        next = next.saturating_add(1);
    }
    for (timeline, variant) in versions {
        if project.timelines.contains_key(&timeline) {
            titles.insert(next, (reported(&timeline), Some(variant)));
        }
        next = next.saturating_add(1);
    }
    let mut parts = BTreeMap::new();
    let mut inner_parts = BTreeSet::new();
    // M6.1378: a part of a parental version plays that version.
    let chapter_parts = project.bd_chapter_parts();
    for (index, (timeline, version, first)) in chapter_parts.iter().enumerate() {
        titles.insert(next, (reported(timeline), *version));
        parts.insert(next, count(*first));
        // M6.1651: another part of the same timeline (and version) comes after it.
        if chapter_parts
            .get(index.saturating_add(1))
            .is_some_and(|(after, kind, _)| after == timeline && kind == version)
        {
            inner_parts.insert(next);
        }
        next = next.saturating_add(1);
    }
    BdLayout {
        titles,
        parts,
        inner_parts,
        menu_base: next,
    }
}

/// `path` のビルドしたディスク（M6.631: フォルダー、ディスクイメージ、DDP イメージのフォルダー。イメージは中を
/// 直接読む）と、それが Blu-ray（`index.bdmv` のある `BDMV`）か。DVD は `VIDEO_TS` フォルダーのファイル。M6.1532: DVD と
/// Blu-ray の両方があるフォルダー（DVD のあった場所にビルドした Blu-ray。どちらのビルドもほかの種類を消さない）では、
/// プロジェクトの種類 `kind` のほう（`check-disc` とビルドパネルの検査、ソースからのビルドと同じ）。いつも Blu-ray だった。
fn built_disc(path: &Path, kind: DiscKind) -> Result<(DiscFiles, bool), String> {
    let files = DiscFiles::open(path).map_err(|error| error.to_string())?;
    let blu_ray = files.has("index.bdmv") || files.has("BDMV/index.bdmv");
    let dvd = files.has("VIDEO_TS.IFO") || files.has("VIDEO_TS/VIDEO_TS.IFO");
    if blu_ray && !(dvd && kind == DiscKind::Dvd) {
        Ok((files, true))
    } else if files.has("VIDEO_TS.IFO") {
        Ok((files, false))
    } else {
        Ok((files.sub("VIDEO_TS"), false))
    }
}

/// Whether the Blu-ray's UO mask table `mask` prohibits `operation`.
fn prohibits(mask: u64, operation: UserOp) -> bool {
    disccraft_build::prohibited_by(mask).contains(&operation)
}

impl BdPreview {
    fn open(
        files: &DiscFiles,
        project: &Project,
        (languages, parental): ((Option<[u8; 3]>, Option<[u8; 3]>), Option<u8>),
    ) -> Result<Self, String> {
        let disc = load_bdmv_from(files).map_err(|error| error.to_string())?;
        // M6.543: the player's parental level (1 to 8) as the age a Blu-ray reads in PSR13.
        let age = parental.and_then(disccraft_project::bd_parental_age);
        let state = BdVm::start_with_player(&disc, languages, age)
            .map_err(|error| error.to_string())?
            .state()
            .clone();
        let layout = bd_layout(project);
        let (popups, groups) = {
            let mut bluray = project.clone();
            bluray.settings.kind = DiscKind::BluRay;
            (
                popup_menus(&bluray),
                disccraft_build::menu_page_groups(&bluray),
            )
        };
        Ok(Self {
            disc,
            state,
            layout,
            popups,
            groups,
        })
    }

    /// The state with the menu's button `number` (as [`Self::state`] counts them, from 1) selected; `None` without a
    /// menu on screen or such a button.
    fn with_button(&self, number: u8) -> Option<BdState> {
        let vm = BdVm::restore(&self.disc, self.state.clone());
        let (menu, view) = vm.menu()?;
        let id = menu
            .pages
            .get(usize::from(view.page))?
            .buttons
            .iter()
            .filter(|button| button.id < disccraft_build::PAGE_PICTURE_BUTTON)
            .nth(usize::from(number).checked_sub(1)?)?
            .id;
        let mut state = self.state.clone();
        state.menu.as_mut()?.button = id;
        Some(state)
    }

    fn press(&mut self, key: &str) -> Result<(), String> {
        // M6.1002: a digit is the button of that number, pressed.
        if let Some(number) = button_digit(key) {
            if BdVm::restore(&self.disc, self.state.clone()).numbers_prohibited() {
                return Ok(());
            }
            let Some(state) = self.with_button(number) else {
                return Ok(());
            };
            self.state = state;
            return self.press("enter");
        }
        let mut vm = BdVm::restore(&self.disc, self.state.clone());
        let result = match key {
            "up" => vm.press(Key::Up),
            "down" => vm.press(Key::Down),
            "left" => vm.press(Key::Left),
            "right" => vm.press(Key::Right),
            "enter" => vm.press(Key::Enter),
            "finish" => vm.finish(),
            "title" => vm.top_menu(),
            // Blu-ray のリモコンのポップアップ / メニューのキー: ポップアップのあるタイトルではそれを出し入れする。
            "menu" | "popup" => {
                vm.popup_key();
                Ok(())
            }
            "next" | "previous" => {
                let BdLocation::Playing { playlist, mark } = vm.state().location else {
                    return Err("not in a title".to_string());
                };
                let marks = self
                    .disc
                    .playlists
                    .get(&playlist)
                    .map_or(0, |found| found.marks);
                let last = key == "next" && mark.saturating_add(1) >= marks;
                if last && self.layout.inner_parts.contains(&playlist) {
                    // M6.1651: on the last chapter of a part of a timeline (the disc plays the title in parts, after
                    // each chapter with an end action of its own: M6.1310) that is not its last, there is no mark to go
                    // to, and a player does nothing (VLC, with Encore's disc as with DiscCraft's). Before, its playlist
                    // ended there, and the chapter's end action ran.
                    Ok(())
                } else if last && playlist < self.layout.menu_base {
                    // M6.555: Next on a title's last chapter ends its playlist (a project playlist goes on with its
                    // next item, a title runs its end action), as in the DVD's preview.
                    vm.finish()
                } else if key == "next" {
                    vm.jump_mark(mark.saturating_add(1))
                } else {
                    vm.jump_mark(mark.saturating_sub(1))
                }
            }
            other => return Err(format!("unknown key \"{other}\"")),
        };
        result.map_err(|error| error.to_string())?;
        self.state = vm.state().clone();
        Ok(())
    }

    /// M6.1310: 再生中のプレイリストがタイムラインの部分なら、その最初のチャプター（0 から）とマークの数。
    fn part(&self) -> Option<(u32, u32)> {
        let BdLocation::Playing { playlist, .. } = self.state.location else {
            return None;
        };
        let first = self.layout.parts.get(&playlist).copied()?;
        let marks = self
            .disc
            .playlists
            .get(&playlist)
            .map_or(0, |found| found.marks);
        Some((first, marks))
    }

    /// プレーヤーのチャプター番号（画面の再生が次のチャプターへ進んだときも）: 再生中のプレイリストのマーク
    /// （M6.1310: タイムラインの部分では、その部分の中の端まで）。
    fn chapter(&mut self, chapter: u16) -> Result<(), String> {
        let mark = u32::from(chapter.saturating_sub(1));
        let mark = match self.part() {
            Some((first, marks)) => mark.saturating_sub(first).min(marks.saturating_sub(1)),
            None => mark,
        };
        let mut vm = BdVm::restore(&self.disc, self.state.clone());
        vm.jump_mark(mark).map_err(|error| error.to_string())?;
        self.state = vm.state().clone();
        Ok(())
    }

    /// M6.1310: the playlist played on into chapter `chapter` ([`Preview::played_into`]): past a part of a timeline's
    /// last chapter the part has ended, and its movie object goes on (the chapter's end action); otherwise its mark.
    fn played_into(&mut self, chapter: u16) -> Result<(), String> {
        if let Some((first, marks)) = self.part()
            && u32::from(chapter.saturating_sub(1)) >= first.saturating_add(marks)
        {
            let mut vm = BdVm::restore(&self.disc, self.state.clone());
            vm.finish().map_err(|error| error.to_string())?;
            self.state = vm.state().clone();
            return Ok(());
        }
        self.chapter(chapter)
    }

    /// The audio and subtitle keys; `asked`: the viewer's, which the disc may prohibit (M6.1659).
    fn streams(&mut self, audio: Option<u8>, subtitle: Option<Option<u8>>, asked: bool) {
        let mask = if asked {
            BdVm::restore(&self.disc, self.state.clone()).uo_mask()
        } else {
            0
        };
        let audio = audio.filter(|_| !prohibits(mask, UserOp::AudioChange));
        let (shown, track) = self.state.subtitle;
        let subtitle = subtitle.filter(|wanted| {
            let turned = wanted.is_some() != shown;
            let other = wanted.is_some_and(|wanted| u16::from(wanted) != track);
            !(turned && mask & UO_SUBTITLE_SHOWN != 0 || other && mask & UO_SUBTITLE_CHANGE != 0)
        });
        if let Some(track) = audio {
            self.state.audio = u16::from(track);
        }
        match subtitle {
            Some(Some(track)) => self.state.subtitle = (true, u16::from(track)),
            Some(None) => self.state.subtitle.0 = false,
            None => {}
        }
    }

    /// プレイリスト `playlist` が知らせるタイトルと視聴制限の版（[`BdLayout::titles`]。表にないもの（隠しタイトル）
    /// はその番号のまま）。
    fn title(&self, playlist: u32) -> (u32, Option<usize>) {
        self.layout
            .titles
            .get(&playlist)
            .copied()
            .unwrap_or((playlist, None))
    }

    /// DVD のプレビューと同じ形の状態。メニューのプレイリストはプロジェクトのメニューの順（`pgcn`）、
    /// タイトルはプレイリストの番号（タイムラインの順）とマーク（チャプター）。ボタンはページの中の順の 1 から。
    fn state(&self) -> Value {
        let vm = BdVm::restore(&self.disc, self.state.clone());
        let shown = vm.menu();
        // ページの絵のボタン（M10.26）は選べないので数えない。
        let button_number = |id: u16| -> u64 {
            shown
                .and_then(|(menu, view)| {
                    menu.pages
                        .get(usize::from(view.page))?
                        .buttons
                        .iter()
                        .filter(|button| button.id < disccraft_build::PAGE_PICTURE_BUTTON)
                        .position(|button| button.id == id)
                })
                .map_or(0, |index| {
                    u64::try_from(index).unwrap_or(0).saturating_add(1)
                })
        };
        let location = match self.state.location {
            BdLocation::Stopped => Value::String("stopped".to_string()),
            BdLocation::Playing { playlist, .. } if playlist >= self.layout.menu_base => {
                let index = playlist - self.layout.menu_base;
                // ページを 1 つの IG にまとめたメニューは、IG のページ n が n 番目のページ（0 ページ目は振り分け）。
                let page = shown.map_or(0, |(_, view)| usize::from(view.page));
                let pgcn = self
                    .groups
                    .iter()
                    .find(|group| {
                        group
                            .first()
                            .is_some_and(|first| u32::try_from(*first).ok() == Some(index))
                    })
                    .and_then(|group| group.get(page.checked_sub(1)?))
                    .and_then(|menu| u32::try_from(*menu).ok())
                    .unwrap_or(index);
                json!({
                    "menu": {
                        "pgcn": pgcn + 1,
                        "button": shown.map_or(0, |(_, view)| button_number(view.button)),
                    }
                })
            }
            // M6.1310: a timeline's part's marks are its chapters from its first.
            BdLocation::Playing { playlist, mark } => json!({
                "title": {
                    "title": self.title(playlist).0,
                    "chapter": mark
                        .saturating_add(1)
                        .saturating_add(self.layout.parts.get(&playlist).copied().unwrap_or(0)),
                }
            }),
        };
        // M6.552: the title a parental version is of, and the version.
        let (title, variant) = match self.state.location {
            BdLocation::Playing { playlist, .. } if playlist < self.layout.menu_base => {
                self.title(playlist)
            }
            _ => (0, None),
        };
        let popup_pages: &[u16] = usize::try_from(title)
            .ok()
            .and_then(|title| title.checked_sub(1))
            .and_then(|index| self.popups.get(index))
            .map_or(&[], Vec::as_slice);
        // ページのあるポップアップは、IG のページ n が n 番目のページのメニュー。
        let popup = match shown {
            Some((menu, view)) if menu.popup && view.open => popup_pages
                .get(usize::from(view.page))
                .or(popup_pages.first())
                .map_or(
                    Value::Null,
                    |pgcn| json!({ "pgcn": pgcn, "button": button_number(view.button) }),
                ),
            _ => Value::Null,
        };
        let (subtitle_on, subtitle_track) = self.state.subtitle;
        let prohibited = disccraft_build::prohibited_by(vm.uo_mask());
        json!({
            "open": true,
            "prohibited": prohibited.into_iter().map(UserOp::name).collect::<Vec<_>>(),
            "bluray": true,
            "built": true,
            "location": location,
            "popup": popup,
            "popupAvailable": vm.has_popup() && !popup_pages.is_empty(),
            "audio": (self.state.audio > 0).then_some(self.state.audio),
            "variant": variant,
            "subtitle": { "on": subtitle_on, "track": (subtitle_track > 0).then_some(subtitle_track) },
            "menus": [],
            "titles": [],
        })
    }
}

impl Default for Preview {
    fn default() -> Self {
        Self {
            model: None,
            location: Location::Stopped,
            registers: Registers::default(),
            bluray: false,
            popups: Vec::new(),
            popup: None,
            bd: None,
            project: None,
            left_off: Vec::new(),
            title_key_goes_nowhere: false,
            menu_play: None,
            disc_menu_key: false,
        }
    }
}

/// Blu-ray のプロジェクトの、タイトルごとのポップアップメニュー（[`Preview::popups`]）。タイムラインの
/// ポップアップメニュー（M6.579。なければリモートメニュー）が「Blu-ray のポップアップメニューに設定」した
/// ボタンのあるメニューなら（`Project::timeline_popup`）、そのページの PGCN
/// （メニューの順。ページがまとめてポップアップになるメニューは全ページ、最初のページが先。そうでなければその
/// メニューだけ）。スライドショーは、リモートメニューがポップアップのとき（`Project::slideshow_popup`、M6.942）。
/// チャプター再生リストは、元のタイムラインのもの（M6.849）。DVD では空。
fn popup_menus(project: &Project) -> Vec<Vec<u16>> {
    if project.settings.kind != DiscKind::BluRay {
        return Vec::new();
    }
    let groups = disccraft_build::popup_page_groups(project);
    let pgcn = |index: usize| u16::try_from(index.saturating_add(1)).ok();
    let pages = |popup: Option<MenuId>| match popup {
        Some(id) => {
            project
                .menus
                .keys()
                .position(|key| *key == id)
                .map_or_else(Vec::new, |index| {
                    groups
                        .iter()
                        .find(|group| group.contains(&index))
                        .map_or_else(|| vec![index], Clone::clone)
                        .into_iter()
                        .filter_map(pgcn)
                        .collect()
                })
        }
        None => Vec::new(),
    };
    let popup = |timeline: &Timeline| pages(project.timeline_popup(timeline));
    let lists = project
        .chapter_playlists
        .values()
        .map(|list| project.timeline(list.timeline).map_or_else(Vec::new, popup));
    // By the title the preview reports (M6.1310: the main timeline's first).
    project
        .dvd_timeline_order()
        .into_iter()
        .filter_map(|id| project.timeline(id))
        .map(popup)
        .chain(
            project
                .slideshows
                .values()
                .map(|show| pages(project.slideshow_popup(show))),
        )
        .chain(lists)
        .collect()
}

impl Preview {
    /// ディスクを開いてファーストプレイを走らせる。`start` があればそこから（Encore の「ここからプレビューする」:
    /// メニューならそのメニュー、タイトルならそのチャプターの頭。レジスタは初期値）。
    pub(crate) fn open(
        &mut self,
        files: &DiscFiles,
        start: Option<Location>,
        parental: Option<u8>,
    ) -> Result<(), String> {
        let model = load_video_ts_from(files).map_err(|error| error.to_string())?;
        self.open_model(model, start, parental)?;
        self.disc_menu_key = true;
        Ok(())
    }

    /// `model` を開いてファーストプレイ（または `start`）から走らせる。
    ///
    /// `parental`: the player's parental level (1 to 8), when it has one set. A disc of a higher level asks for
    /// the player's password, which the preview has no one to give: it stops, as a locked player does.
    pub(crate) fn open_model(
        &mut self,
        model: DiscModel,
        start: Option<Location>,
        parental: Option<u8>,
    ) -> Result<(), String> {
        let vm = match (start, parental) {
            (Some(location), _) => {
                Vm::restore(&model, location).map_err(|error| error.to_string())?
            }
            (None, Some(level)) => Vm::start_with_parental_level(&model, level, false)
                .map_err(|error| error.to_string())?,
            (None, None) => Vm::start(&model).map_err(|error| error.to_string())?,
        };

        self.location = *vm.location();
        self.registers = vm.registers();
        // The level stays the player's for the titles that follow (a title checks it again).
        if let (Some(level), Some(slot)) = (parental, self.registers.sprm.get_mut(13)) {
            *slot = u16::from(level);
        }
        self.model = Some(model);
        self.menu_play = None;
        self.bluray = false;
        self.popups = Vec::new();
        self.popup = None;
        self.bd = None;
        self.disc_menu_key = false;
        Ok(())
    }

    /// ビルドした Blu-ray（`BDMV` か、それを入れたフォルダー、またはそのイメージ）を開いてファーストプレイから。
    /// プレイリストと `project` のタイムライン・メニューの対応はビルドと同じ並びから。
    pub(crate) fn open_bd(
        &mut self,
        files: &DiscFiles,
        project: &Project,
        player: ((Option<[u8; 3]>, Option<[u8; 3]>), Option<u8>),
    ) -> Result<(), String> {
        let bd = BdPreview::open(files, project, player)?;
        self.model = None;
        self.menu_play = None;
        self.location = Location::Stopped;
        self.registers = Registers::default();
        self.bluray = true;
        self.popups = Vec::new();
        self.popup = None;
        self.bd = Some(bd);
        Ok(())
    }

    /// 開いたのが Blu-ray のプロジェクトなら、そのタイトルのポップアップメニューを覚える。
    pub(crate) fn set_bluray(&mut self, project: &Project) {
        self.bluray = project.settings.kind == DiscKind::BluRay;
        self.popups = popup_menus(project);
    }

    /// 再生中のタイトルのポップアップメニューの最初のページの PGCN（Blu-ray で、そのタイトルにあるとき）。
    fn title_popup(&self) -> Option<u16> {
        self.title_popup_pages().first().copied()
    }

    /// 再生中のタイトルのポップアップメニューのページの PGCN（最初のページが先。ないときは空）。
    fn title_popup_pages(&self) -> &[u16] {
        let Location::Title { title, .. } = self.location else {
            return &[];
        };
        usize::from(title)
            .checked_sub(1)
            .and_then(|index| self.popups.get(index))
            .map_or(&[], Vec::as_slice)
    }

    /// M6.1659: the user operations that what plays (the title, or the menu on screen) prohibits, as the disc has them: a
    /// Blu-ray's are those of its UO mask table.
    pub(crate) fn prohibited(&self) -> Vec<UserOp> {
        if let Some(bd) = &self.bd {
            let vm = BdVm::restore(&bd.disc, bd.state.clone());
            return disccraft_build::prohibited_by(vm.uo_mask());
        }
        let Some(vm) = self.model.as_ref().and_then(|model| {
            Vm::restore_with_registers(model, self.location, self.registers).ok()
        }) else {
            return Vec::new();
        };
        let ops: Vec<UserOp> = UserOp::ALL
            .into_iter()
            .filter(|op| vm.prohibits(op.uop()))
            .collect();
        if self.bluray {
            // M6.1744: a disc whose Top Menu key goes nowhere masks the key.
            let nowhere = *vm.location() != Location::Stopped && self.title_key_goes_nowhere;
            let key: &[UserOp] = if nowhere { &[UserOp::TitleMenu] } else { &[] };
            return disccraft_build::prohibited_by(disccraft_build::uo_mask(&[&ops, key]));
        }
        ops
    }

    /// 再生中のタイトルか出ているメニューが、ユーザー操作 `operation` を禁じているか（M6.1657）。
    fn prohibits(&self, operation: UserOp) -> bool {
        self.prohibited().contains(&operation)
    }

    /// ポップアップメニューが出ている間のキー: 十字キーはそのボタンを移り、決定はボタンのリンクへ（ポップアップは
    /// 閉じる。リンクがそのポップアップ自身かその別のページなら、出たままそのページへ）。メニュー / ポップアップの
    /// キーで閉じる。タイトルはその間も再生を続ける（Blu-ray のポップアップメニュー）。ほかのキーはポップアップを
    /// 閉じてから。M6.1657: タイトルがボタンの選択かタイトルメニューのキーを禁じていれば、そのキーは何もしない（ディスクの
    /// プレイリストの UO マスクと同じ）。
    fn press_in_popup(&mut self, key: &str, pgcn: u16, button: u8) -> Result<bool, String> {
        let pressed = match key {
            "menu" | "popup" => {
                self.popup = None;
                return Ok(true);
            }
            "up" | "down" | "left" | "right" | "enter" if self.prohibits(UserOp::ButtonSelect) => {
                return Ok(true);
            }
            "title" if self.prohibits(UserOp::TitleMenu) => return Ok(true),
            "up" => Key::Up,
            "down" => Key::Down,
            "left" => Key::Left,
            "right" => Key::Right,
            "enter" => Key::Enter,
            // チャプターのキーは、ポップアップを出したままタイトルの中を動く（M6.1621: 最後のチャプターの次は、タイトルの
            // 再生の終わりで閉じる。`press`）。
            "next" | "previous" => return Ok(false),
            _ => {
                self.popup = None;
                return Ok(false);
            }
        };
        let pages = self.title_popup_pages().to_vec();
        let model = self.model.as_ref().ok_or("preview is not open")?;
        let mut vm =
            Vm::restore_with_registers(model, Location::Menu { pgcn, button }, self.registers)
                .map_err(|error| error.to_string())?;
        vm.press_over_title(pressed)
            .map_err(|error| error.to_string())?;
        match *vm.location() {
            // ハイライトが動いた（または決定しても同じポップアップに残った、そのポップアップの別のページへ移った）。
            Location::Menu {
                pgcn: shown,
                button,
            } if shown == pgcn || pages.contains(&shown) => self.popup = Some((shown, button)),
            location => {
                let (registers, start) = (vm.registers(), vm.menu_start());
                self.popup = None;
                self.gone((location, registers), start, Some(key));
            }
        }
        Ok(true)
    }

    /// 読み込んだモデルを直接使う（テスト用）。
    #[cfg(test)]
    pub(crate) fn with_model(model: DiscModel) -> Result<Self, String> {
        let vm = Vm::start(&model).map_err(|error| error.to_string())?;

        Ok(Self {
            location: *vm.location(),
            registers: vm.registers(),
            model: Some(model),
            ..Self::default()
        })
    }

    /// リモコンキーを送る。`finish` はタイトルを終わらせる。Blu-ray では、ポップアップメニューのあるタイトルの
    /// 再生中に `menu`（`popup`）でそのポップアップを映像の上に出し、出ている間はキーがポップアップに行く。
    ///
    /// M6.1002: `1`〜`9` は出ているメニュー（ポップアップも）のその番号のボタンを選んで決定する（Encore のプレビューの
    /// 数字のキー。プレーヤーのリモコンの数字と同じ）。メニューが出ていない、その番号のボタンがないときは何もしない。
    pub(crate) fn press(&mut self, key: &str) -> Result<(), String> {
        // M6.1659: the chapter keys the disc prohibits do nothing (before, they went there); M6.1744: and the Title key,
        // which goes nowhere on some Blu-rays.
        let operation = match key {
            "title" => Some(UserOp::TitleMenu),
            "next" => Some(UserOp::NextChapter),
            "previous" => Some(UserOp::PreviousChapter),
            _ => None,
        };
        if operation.is_some_and(|op| self.prohibits(op)) {
            return Ok(());
        }
        if let Some(bd) = self.bd.as_mut() {
            return bd.press(key);
        }
        if self.model.is_none() {
            return Err("preview is not open".to_string());
        }
        if let Some(number) = button_digit(key) {
            return self.press_button(number);
        }
        if let Some((pgcn, button)) = self.popup
            && self.press_in_popup(key, pgcn, button)?
        {
            return Ok(());
        }
        if matches!(key, "menu" | "popup")
            && let Some(pgcn) = self.title_popup()
        {
            // M6.1657: a title that prohibits the Menu key keeps its pop-up menu closed, as on the disc.
            if !self.prohibits(UserOp::RootMenu) {
                self.popup = Some((pgcn, 1));
            }
            return Ok(());
        }
        // ポップアップのないところのポップアップキー: プレーヤーは何もしない。
        if key == "popup" {
            return Ok(());
        }
        let model = self.model.as_ref().ok_or("preview is not open")?;
        let mut vm = Vm::restore_with_registers(model, self.location, self.registers)
            .map_err(|error| error.to_string())?;

        match key {
            "up" => vm.press(Key::Up),
            "down" => vm.press(Key::Down),
            "left" => vm.press(Key::Left),
            "right" => vm.press(Key::Right),
            "enter" => vm.press(Key::Enter),
            "finish" => match vm.location() {
                Location::Menu { .. } | Location::VtsMenu { .. } => vm.time_out_menu(),
                _ => vm.finish_title(),
            },
            "menu" if self.disc_menu_key => vm.menu_key_on_the_disc(),
            "menu" => vm.menu_key(),
            "title" => vm.title_key(),
            // The player's chapter keys (|◀◀ ▶▶|): the chapter before or after, within the title.
            // Next on the last chapter ends the title (its end action runs), as in Encore's preview.
            "next" => {
                // M6.1621: there a play of the title ends, and its pop-up menu closes.
                if let Location::Title { title, chapter } = *vm.location()
                    && last_chapter(model, title, chapter)
                {
                    self.popup = None;
                }
                vm.next_chapter()
            }
            "previous" => {
                let Location::Title { chapter, .. } = *vm.location() else {
                    return Err("not in a title".to_string());
                };
                vm.jump_chapter(chapter.saturating_sub(1))
            }
            other => return Err(format!("unknown key \"{other}\"")),
        }
        .map_err(|error| error.to_string())?;

        let start = vm.menu_start();
        self.gone((*vm.location(), vm.registers()), start, Some(key));
        Ok(())
    }

    /// The digit `number` on the remote ([`Self::press`]).
    fn press_button(&mut self, number: u8) -> Result<(), String> {
        // M6.1657: before, the button was selected (and not pressed).
        if self.prohibits(UserOp::ButtonSelect) {
            return Ok(());
        }
        let model = self.model.as_ref().ok_or("preview is not open")?;
        let there = |location| Vm::restore(model, location).is_ok();
        if let Some((pgcn, _)) = self.popup {
            let button = number;
            if there(Location::Menu { pgcn, button }) {
                self.popup = Some((pgcn, button));
                return self.press("enter");
            }
            return Ok(());
        }
        let wanted = match self.location {
            Location::Menu { pgcn, .. } => Location::Menu {
                pgcn,
                button: number,
            },
            Location::VtsMenu { vts, pgcn, .. } => Location::VtsMenu {
                vts,
                pgcn,
                button: number,
            },
            Location::Title { .. } | Location::Stopped => return Ok(()),
        };
        if there(wanted) {
            self.location = wanted;
            return self.press("enter");
        }
        Ok(())
    }

    /// プレーヤーのチャプター番号の入力: 再生中のタイトルの `chapter` へ（端を越えたら最初か最後）。
    pub(crate) fn chapter(&mut self, chapter: u16) -> Result<(), String> {
        if let Some(bd) = self.bd.as_mut() {
            return bd.chapter(chapter);
        }
        let model = self.model.as_ref().ok_or("preview is not open")?;
        let mut vm = Vm::restore_with_registers(model, self.location, self.registers)
            .map_err(|error| error.to_string())?;
        vm.jump_chapter(chapter)
            .map_err(|error| error.to_string())?;
        self.location = *vm.location();
        self.registers = vm.registers();
        Ok(())
    }

    /// M6.1310: the title playing has played on into chapter `chapter`: each chapter it leaves behind has ended, and
    /// its end action (Encore's chapter End Action, the commands of its last cell) runs; one that goes elsewhere leaves
    /// the title there. A chapter before the one playing is a jump ([`Self::chapter`]).
    pub(crate) fn played_into(&mut self, chapter: u16) -> Result<(), String> {
        if let Some(bd) = self.bd.as_mut() {
            return bd.played_into(chapter);
        }
        let model = self.model.as_ref().ok_or("preview is not open")?;
        let mut vm = Vm::restore_with_registers(model, self.location, self.registers)
            .map_err(|error| error.to_string())?;
        let Location::Title { title, .. } = *vm.location() else {
            return Err("not in a title".to_string());
        };
        let here = |location: &Location| match *location {
            Location::Title {
                title: now,
                chapter,
            } if now == title => Some(chapter),
            _ => None,
        };
        // (M6.1363: one that goes back in the title is not played on from there: chapters that go back were ended again and
        // again.)
        while let Some(now) = here(vm.location()).filter(|now| *now < chapter) {
            // M6.1621: a chapter with an end action of its own ends a play of the title (the disc plays the title in parts, a
            // playlist each), and its pop-up menu closes.
            if last_chapter(model, title, now) || has_end_action(model, title, now) {
                self.popup = None;
            }
            vm.end_chapter().map_err(|error| error.to_string())?;
            if here(vm.location()) != Some(now.saturating_add(1)) {
                break;
            }
        }
        let start = vm.menu_start();
        self.gone((*vm.location(), vm.registers()), start, None);
        Ok(())
    }

    /// M6.1528: the state where the disc goes on by itself when the title that plays has played into its chapter `chapter`
    /// ([`Self::played_into`]), or without one to its end (M6.1538: a menu's, when one play of it is over); the preview stays
    /// where it is. For what comes next to be made ready. M6.1684: after each of `steps` in turn: what comes after that too.
    fn goes_on_to(&mut self, steps: &[Option<u16>]) -> Result<Value, String> {
        let kept = (self.location, self.registers, self.popup, self.menu_play);
        let disc = self.bd.as_ref().map(|bd| bd.state.clone());
        let gone = steps.iter().try_for_each(|step| match *step {
            Some(chapter) => self.played_into(chapter),
            None => self.press("finish"),
        });
        let state = gone.map(|()| self.state());
        (self.location, self.registers, self.popup, self.menu_play) = kept;
        if let (Some(bd), Some(disc)) = (self.bd.as_mut(), disc) {
            bd.state = disc;
        }
        state
    }

    /// プレーヤーのオーディオ / 字幕のキー: オーディオトラック（1〜8）と字幕トラック（1〜32、`Some(None)` は消す）。
    /// `asked`: 見る人のキー（ディスクが禁じていれば何もしない。M6.1659）。そうでなければプレーヤーが自分で選んだもの。
    pub(crate) fn streams(
        &mut self,
        audio: Option<u8>,
        subtitle: Option<Option<u8>>,
        asked: bool,
    ) -> Result<(), String> {
        if let Some(bd) = self.bd.as_mut() {
            bd.streams(audio, subtitle, asked);
            return Ok(());
        }
        // M6.1659: before, the keys that the disc prohibits worked.
        let prohibited = if asked { self.prohibited() } else { Vec::new() };
        let audio = audio.filter(|_| !prohibited.contains(&UserOp::AudioChange));
        let subtitle = subtitle.filter(|_| !prohibited.contains(&UserOp::SubtitleChange));
        let model = self.model.as_ref().ok_or("preview is not open")?;
        let mut vm = Vm::restore_with_registers(model, self.location, self.registers)
            .map_err(|error| error.to_string())?;
        if let Some(track) = audio {
            vm.set_audio_track(track)
                .map_err(|error| error.to_string())?;
        }
        if let Some(track) = subtitle {
            vm.set_subtitle_track(track)
                .map_err(|error| error.to_string())?;
        }
        self.registers = vm.registers();
        Ok(())
    }

    /// M6.1168: the disc that was opened is `project`, and `left_off` is what a build leaves off it.
    fn set_project(&mut self, project: Project, left_off: Vec<disccraft_build::LeftOff>) {
        self.project = Some(Box::new(project));
        self.left_off = left_off;
    }

    /// The project as the disc in the preview has it (M6.1168): the numbers of its menus and titles are the state's.
    pub(crate) fn project(&self) -> Option<&Project> {
        self.project.as_deref().filter(|_| self.is_open())
    }

    /// 現在の状態を JSON にする。
    pub(crate) fn state(&self) -> Value {
        let mut state = self.disc_state();
        if self.is_open()
            && let Some(state) = state.as_object_mut()
        {
            let left = self.left_off.iter().map(super::build::left_off_json);
            let _ = state.insert("leftOff".to_string(), Value::Array(left.collect()));
            // (A built Blu-ray does not tell it.)
            let _ = state.entry("menuPlay").or_insert(Value::Null);
        }
        state
    }

    /// [`Self::state`] without what is left off the disc.
    fn disc_state(&self) -> Value {
        if let Some(bd) = &self.bd {
            return bd.state();
        }
        let Some(model) = self.model.as_ref() else {
            return json!({ "open": false });
        };

        let menus: Vec<Value> = model
            .vmgm
            .iter()
            .enumerate()
            .map(|(index, menu)| {
                json!({
                    "pgcn": index.saturating_add(1),
                    "buttons": menu.buttons.len(),
                    "hasCells": menu.has_cells,
                })
            })
            .collect();

        let (subtitle_on, subtitle_track) = {
            let vm = Vm::restore_with_registers(model, self.location, self.registers);
            vm.as_ref().map(Vm::subtitle_track).unwrap_or((false, None))
        };
        let audio_track = Vm::restore_with_registers(model, self.location, self.registers)
            .ok()
            .and_then(|vm| vm.audio_track());
        // M13.19: the version of a title with parental chapters the player plays (0: every chapter as it is).
        let variant = Vm::restore_with_registers(model, self.location, self.registers)
            .ok()
            .and_then(|vm| vm.title_variant());
        let titles: Vec<Value> = model
            .titles
            .iter()
            .enumerate()
            .map(|(index, title)| {
                json!({ "title": index.saturating_add(1), "chapters": title.chapters })
            })
            .collect();

        let mut map = Map::new();
        map.insert("open".to_string(), Value::Bool(true));
        map.insert("location".to_string(), location_value(self.location));
        map.insert("bluray".to_string(), Value::Bool(self.bluray));
        let prohibited = self.prohibited().into_iter().map(UserOp::name);
        map.insert("prohibited".to_string(), prohibited.collect());
        map.insert(
            "menuPlay".to_string(),
            self.menu_play.map_or(Value::Null, MenuPlay::state),
        );
        map.insert(
            "popup".to_string(),
            self.popup.map_or(
                Value::Null,
                |(pgcn, button)| json!({ "pgcn": pgcn, "button": button }),
            ),
        );
        map.insert(
            "popupAvailable".to_string(),
            Value::Bool(self.title_popup().is_some()),
        );
        map.insert("audio".to_string(), json!(audio_track));
        map.insert("variant".to_string(), json!(variant));
        map.insert(
            "subtitle".to_string(),
            json!({ "on": subtitle_on, "track": subtitle_track }),
        );
        map.insert("menus".to_string(), Value::Array(menus));
        map.insert("titles".to_string(), Value::Array(titles));
        Value::Object(map)
    }

    /// Sets the player's country (SPRM12, ISO 3166 alpha-2; M13.19).
    pub(crate) fn set_country(&mut self, country: [u8; 2]) {
        if let Some(slot) = self.registers.sprm.get_mut(12) {
            *slot = u16::from_be_bytes(country);
        }
    }

    /// 現在の位置（テストと将来の制御チャネル用）。
    #[cfg(test)]
    pub(crate) fn location(&self) -> Location {
        self.location
    }

    pub(crate) fn is_open(&self) -> bool {
        self.model.is_some() || self.bd.is_some()
    }

    pub(crate) fn close(&mut self) {
        self.model = None;
        self.location = Location::Stopped;
        self.popup = None;
        self.bd = None;
        self.menu_play = None;
        self.project = None;
        self.left_off = Vec::new();
        self.disc_menu_key = false;
    }
}

/// An item of the project the preview starts at (`preview.open`'s `from`; M6.1168).
#[derive(Clone, Copy)]
enum Start {
    Menu(MenuId),
    Timeline(TimelineId),
    Slideshow(u64),
    ChapterPlaylist(u64),
}

impl Start {
    /// `preview.open`'s `from`: `{"menu": 5}` and so on, by the item's id in `project`.
    fn read(params: &Value, project: &Project) -> Result<Option<Self>, String> {
        let from = match params.get("from") {
            None | Some(Value::Null) => return Ok(None),
            Some(from) => from,
        };
        let words = "parameter \"from\" must be one of {\"menu\": id}, {\"timeline\": id}, {\"slideshow\": id} and \
                     {\"chapterPlaylist\": id}";
        let mut fields = from.as_object().ok_or(words)?.iter();
        let (Some((kind, id)), None) = (fields.next(), fields.next()) else {
            return Err(words.to_string());
        };
        let id = id.as_u64().ok_or(words)?;
        let (start, there) = match kind.as_str() {
            "menu" => (Self::Menu(MenuId(id)), project.menu(MenuId(id)).is_some()),
            "timeline" => (
                Self::Timeline(TimelineId(id)),
                project.timeline(TimelineId(id)).is_some(),
            ),
            "slideshow" => (Self::Slideshow(id), project.slideshow(id).is_some()),
            "chapterPlaylist" => (
                Self::ChapterPlaylist(id),
                project.chapter_playlists.contains_key(&id),
            ),
            _ => return Err(words.to_string()),
        };
        if there {
            Ok(Some(start))
        } else {
            Err(format!(
                "parameter \"from\": the project has no {kind} {id}"
            ))
        }
    }

    /// The item that is not to be left off the disc for it.
    fn item(self, project: &Project) -> Option<StopItem> {
        match self {
            Self::Menu(id) => Some(StopItem::Menu(id)),
            Self::Timeline(id) => Some(StopItem::Timeline(id)),
            Self::Slideshow(id) => Some(StopItem::Slideshow(id)),
            Self::ChapterPlaylist(id) => {
                let list = project.chapter_playlists.get(&id)?;
                Some(StopItem::Timeline(list.timeline))
            }
        }
    }

    /// Where it is on the disc of `project`: the menu with `button` selected, or the title at `chapter`.
    fn place(self, project: &Project, button: u8, chapter: u16) -> Option<Location> {
        // The titles are the timelines, the slideshows and the chapter playlists, each by its id.
        let shows = project.timelines.len();
        let lists = shows.saturating_add(project.slideshows.len());
        // M6.1375: one with nothing to play is a timeline with nothing on it there.
        let start = match self {
            Self::Slideshow(id) | Self::ChapterPlaylist(id)
                if project.timelines.contains_key(&TimelineId(id)) =>
            {
                Self::Timeline(TimelineId(id))
            }
            start => start,
        };
        let (before, index) = match start {
            Self::Menu(id) => {
                let index = project.menus.keys().position(|key| *key == id)?;
                let pgcn = u16::try_from(index.saturating_add(1)).ok()?;
                return Some(Location::Menu { pgcn, button });
            }
            // M6.1310: the main timeline's title is 1.
            Self::Timeline(id) => (
                0,
                project
                    .dvd_timeline_order()
                    .iter()
                    .position(|key| *key == id)?,
            ),
            Self::Slideshow(id) => (shows, project.slideshows.keys().position(|key| *key == id)?),
            Self::ChapterPlaylist(id) => {
                let mut keys = project.chapter_playlists.keys();
                (lists, keys.position(|key| *key == id)?)
            }
        };
        let title = u8::try_from(before.saturating_add(index).saturating_add(1)).ok()?;
        Some(Location::Title { title, chapter })
    }
}

fn location_value(location: Location) -> Value {
    match location {
        Location::Stopped => Value::String("stopped".to_string()),
        Location::Menu { pgcn, button } => json!({ "menu": { "pgcn": pgcn, "button": button } }),
        // M6.715: a title set's menu, on another tool's disc (DiscCraft keeps its menus in the VMGM).
        Location::VtsMenu { vts, pgcn, button } => {
            json!({ "vtsMenu": { "vts": vts, "pgcn": pgcn, "button": button } })
        }
        Location::Title { title, chapter } => {
            json!({ "title": { "title": title, "chapter": chapter } })
        }
    }
}

/// M6.1621: whether `chapter` is the last chapter of title `title` of `model`, where the title's end action runs (also for a
/// title it does not have: nothing plays on in that).
fn last_chapter(model: &DiscModel, title: u8, chapter: u16) -> bool {
    usize::from(title)
        .checked_sub(1)
        .and_then(|index| model.titles.get(index))
        .is_none_or(|found| chapter >= found.chapters)
}

/// M6.1621: whether chapter `chapter` of title `title` of `model` has an end action of its own (Encore's chapter End Action, the
/// commands of its last cell, M6.1310). A Blu-ray plays such a title in parts, each to the end of one of these in a playlist
/// of its own ([`BdPreview::played_into`]); what the end action plays begins with the pop-up menu closed, as every playlist
/// does ([`BdVm`]).
fn has_end_action(model: &DiscModel, title: u8, chapter: u16) -> bool {
    usize::from(title)
        .checked_sub(1)
        .and_then(|index| model.titles.get(index))
        .is_some_and(|found| {
            found
                .cell_commands
                .iter()
                .any(|cell| cell.chapter == chapter)
        })
}

/// The button a digit of the remote names: "1" to "9".
fn button_digit(key: &str) -> Option<u8> {
    key.parse()
        .ok()
        .filter(|number| key.len() == 1 && (1..=9).contains(number))
}

pub(crate) const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        id: "preview.open",
        label: "Open Preview",
        menu: &["Preview"],
        shortcut: None,
        params: r#"{"path"?: "a built disc: its VIDEO_TS folder, the folder holding BDMV (one that holds a VIDEO_TS too: the disc of the project's kind), a disc image (.iso) or a DDP image's folder, read in place (without it, from the project without building)", "menu"?: the VMGM's PGCN, "button"?: n (with menu, the button selected; from 1), "title"?: n, "chapter"?: n, "from"?: {"menu"|"timeline"|"slideshow"|"chapterPlaylist": id} (an item of the project, in place of menu and title, also one that is left off the disc; menu, title and from are refused for a built Blu-ray, which plays from its First Play), "parentalLevel"?: 1..8 (the player's parental level; a built Blu-ray reads it as an age in PSR13), "audioLanguage"?: "en" and so on (a built Blu-ray: the player's audio language), "subtitleLanguage"?: the same for subtitles, "country"?: "JP" and so on (the player's country, ISO 3166, which picks a DVD parental block's version; default US)}"#,
        enabled: always_enabled,
        run: run_open,
        journal: false,
    },
    CommandSpec {
        id: "preview.key",
        label: "Remote Control Key",
        menu: &["Preview"],
        shortcut: None,
        params: r#"{"key": "up"|"down"|"left"|"right"|"enter"|"finish" (what plays has ended: a title, or one play of a menu)|"menu"|"title"|"next"|"previous"|"1" to "9" (the menu's button of that number, pressed)}"#,
        enabled: enabled_open,
        run: run_key,
        journal: false,
    },
    CommandSpec {
        id: "preview.chapter",
        label: "Go to Chapter",
        menu: &["Preview"],
        shortcut: None,
        params: r#"{"chapter": n, "played"?: bool (the title has played on into it), "player"?: bool (the player goes there by itself, not the viewer: also where the disc prohibits it)}"#,
        enabled: enabled_open,
        run: run_chapter,
        journal: false,
    },
    CommandSpec {
        id: "preview.streams",
        label: "Choose Audio and Subtitles",
        menu: &["Preview"],
        shortcut: None,
        params: r#"{"audio"?: 1..8, "subtitle"?: 1..32 | "off", "player"?: bool (the player's own choice, not the viewer's: also where the disc prohibits it)}"#,
        enabled: enabled_open,
        run: run_streams,
        journal: false,
    },
    CommandSpec {
        id: "preview.state",
        label: "Preview State",
        menu: &["Preview"],
        shortcut: None,
        params: r#"{"next"?: "end" | n (where the disc goes on by itself: the state when the title or the menu that plays has played to its end, or the title into its chapter n; the preview stays where it is) | ["end" | n, …] (16 at most: one after the other, the state after the last)} → {…, "prohibited": [names, as disc.setUserOps takes them] (what the disc prohibits where it is: those keys do nothing), "menuPlay": {"play": n (goes up with every play of a menu), "from": seconds (where in the menu the play starts: 0, or its loop point), "seconds": s | null (where it ends: "finish" is what comes then; null: the menu stays until a button is pressed)} | null (no menu, or a built disc)}"#,
        enabled: always_enabled,
        run: run_state,
        journal: false,
    },
    CommandSpec {
        id: "preview.close",
        label: "Close Preview",
        menu: &["Preview"],
        shortcut: None,
        params: "{}",
        enabled: always_enabled,
        run: run_close,
        journal: false,
    },
];

fn enabled_open(session: &Session) -> Result<(), String> {
    if session.preview.is_open() {
        Ok(())
    } else {
        Err("preview is not open".to_string())
    }
}

/// What `preview.open` says when a built Blu-ray is asked to start at a menu, a title or an item.
const BD_FROM_FIRST_PLAY: &str = "a built Blu-ray plays from its First Play: \"menu\", \"title\" and \"from\" \
     are for a built DVD and for the project";

fn run_open(session: &mut Session, params: &Value) -> CommandResult {
    let path = opt_str(params, "path")?.filter(|path| !path.trim().is_empty());
    let small = |name: &str| -> Result<Option<u16>, String> {
        match params.get(name) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => value
                .as_u64()
                .and_then(|n| u16::try_from(n).ok())
                .filter(|n| *n > 0)
                .map(Some)
                .ok_or_else(|| format!("parameter \"{name}\" must be a positive number")),
        }
    };
    // M13.19: the player's country (SPRM12), with which a DVD's parental block looks its level's mask up; a player
    // always has one, so the preview's is the United States unless it is given.
    let country: [u8; 2] = match opt_str(params, "country")?.filter(|code| !code.is_empty()) {
        None => *b"US",
        Some(code) => code
            .to_ascii_uppercase()
            .as_bytes()
            .try_into()
            .ok()
            .filter(|code: &[u8; 2]| code.iter().all(u8::is_ascii_uppercase))
            .ok_or_else(|| "parameter \"country\" must be a two-letter code".to_string())?,
    };
    let parental = match params.get("parentalLevel") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_u64()
                .and_then(|level| u8::try_from(level).ok())
                .filter(|level| (1..=8).contains(level))
                .ok_or_else(|| "parameter \"parentalLevel\" must be 1 to 8".to_string())?,
        ),
    };
    // Encore's ここからプレビューする on a button (M6.338): the menu with that button selected.
    let button = small("button")?
        .map(|button| {
            u8::try_from(button).map_err(|_| "parameter \"button\" is too large".to_string())
        })
        .transpose()?
        .unwrap_or(1);
    let chapter = small("chapter")?.unwrap_or(1);
    let from = Start::read(params, &session.project)?;
    // M6.1168: the project as the disc has it: without what a build leaves off it (which stopped the preview), and (as
    // Encore's project preview, without a build) with the buttons' transitions as hidden titles.
    let item = from.and_then(|from| from.item(&session.project));
    let (project, left_off) = match disccraft_dvd::preview_project(&session.project, item) {
        // (A disc that is there plays, whatever the project is now.)
        Err(_) if path.is_some() => (session.project.clone(), Vec::new()),
        made => made.map_err(|error| error.to_string())?,
    };
    let start = if let Some(from) = from {
        let place = from.place(&project, button, chapter);
        Some(place.ok_or("parameter \"from\": the item has no number on the disc")?)
    } else if let Some(pgcn) = small("menu")? {
        Some(Location::Menu { pgcn, button })
    } else if let Some(title) = small("title")? {
        let title =
            u8::try_from(title).map_err(|_| "parameter \"title\" is too large".to_string())?;
        Some(Location::Title { title, chapter })
    } else {
        None
    };
    let kind = session.project.settings.kind;
    let built = path
        .map(|path| built_disc(Path::new(&path), kind))
        .transpose()?;
    match built {
        // ビルドした Blu-ray: HDMV の解釈器で。
        Some((files, true)) => {
            // M6.1644: it plays from its First Play, as a player does: a menu, title or item to start at (the numbers
            // of a DVD's) is refused, not let go of (it had played from the First Play as if it had been asked for).
            if start.is_some() {
                return Err(BD_FROM_FIRST_PLAY.to_string());
            }
            // The player's languages (ISO 639-1, Preferences > Preview; M6.369) choose the streams while the
            // disc chooses none.
            let language = |name: &str| -> Result<Option<[u8; 3]>, String> {
                match opt_str(params, name)?.filter(|code| !code.is_empty()) {
                    None => Ok(None),
                    Some(code) => {
                        let two: [u8; 2] = code
                            .to_ascii_lowercase()
                            .as_bytes()
                            .try_into()
                            .map_err(|_| {
                                format!("parameter \"{name}\" must be a two-letter code")
                            })?;
                        Ok(Some(disccraft_bdmv::iso639_2(Some(two))))
                    }
                }
            };
            let languages = (language("audioLanguage")?, language("subtitleLanguage")?);
            session
                .preview
                .open_bd(&files, &project, (languages, parental))?;
            session.preview.set_project(project, Vec::new());
        }
        Some((files, false)) => {
            session.preview.open(&files, start, parental)?;
            session.preview.set_country(country);
            session.preview.set_project(project, Vec::new());
        }
        // Encore のプロジェクトプレビュー: ビルドせずに、ビルドが書くのと同じナビゲーションで。
        None => {
            let model =
                disccraft_dvd::preview_model(&project).map_err(|error| error.to_string())?;
            session.preview.open_model(model, start, parental)?;
            session.preview.set_country(country);
            session.preview.set_bluray(&project);
            // (Of the project as the build has it: a playlist of an empty chapter playlist alone is there.)
            session.preview.title_key_goes_nowhere =
                disccraft_build::top_menu_goes_nowhere(&session.project.with_faults_as_built());
            session.preview.set_project(project, left_off);
            session.preview.follow_menus();
        }
    }
    Ok(session.preview.state())
}

fn run_key(session: &mut Session, params: &Value) -> CommandResult {
    let key = opt_str(params, "key")?.unwrap_or_else(|| "enter".to_string());
    session.preview.press(&key)?;
    Ok(session.preview.state())
}

/// M6.1659: whether the viewer asks for what `params` say, which the disc may prohibit; not what the player does by itself
/// (`player`).
fn asked(params: &Value) -> bool {
    params.get("player").and_then(Value::as_bool) != Some(true)
}

fn run_chapter(session: &mut Session, params: &Value) -> CommandResult {
    let chapter = params
        .get("chapter")
        .and_then(Value::as_u64)
        .and_then(|n| u16::try_from(n).ok())
        .ok_or_else(|| "parameter \"chapter\" must be a chapter number".to_string())?;
    // M6.1310: the picture played into the chapter, so the chapters before it ended: their end actions run.
    if params.get("played").and_then(Value::as_bool) == Some(true) {
        session.preview.played_into(chapter)?;
    } else if !asked(params)
        || !session
            .preview
            .prohibited()
            .iter()
            .any(|op| CHAPTER_OPS.contains(op))
    {
        session.preview.chapter(chapter)?;
    }
    Ok(session.preview.state())
}

fn run_streams(session: &mut Session, params: &Value) -> CommandResult {
    let audio = match params.get("audio") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_u64()
                .and_then(|n| u8::try_from(n).ok())
                .ok_or_else(|| "parameter \"audio\" must be 1 to 8".to_string())?,
        ),
    };
    let subtitle = match params.get("subtitle") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) if text == "off" => Some(None),
        Some(value) => Some(Some(
            value
                .as_u64()
                .and_then(|n| u8::try_from(n).ok())
                .ok_or_else(|| "parameter \"subtitle\" must be 1 to 32 or \"off\"".to_string())?,
        )),
    };
    session.preview.streams(audio, subtitle, asked(params))?;
    Ok(session.preview.state())
}

/// M6.1684: the most steps that `preview.state` goes on by (`"next"` as a list): more than the preview makes ready ahead.
const MOST_STEPS: usize = 16;

fn run_state(session: &mut Session, params: &Value) -> CommandResult {
    let step = |next: &Value| match next {
        Value::String(end) if end == "end" => Ok(None),
        chapter => chapter
            .as_u64()
            .and_then(|n| u16::try_from(n).ok())
            .map(Some)
            .ok_or_else(|| "parameter \"next\" must be \"end\" or a chapter number".to_string()),
    };
    let steps = match params.get("next") {
        None | Some(Value::Null) => return Ok(session.preview.state()),
        Some(Value::Array(steps)) if steps.len() > MOST_STEPS => {
            return Err(format!("parameter \"next\" has at most {MOST_STEPS} steps"));
        }
        Some(Value::Array(steps)) => steps.iter().map(step).collect::<Result<Vec<_>, _>>()?,
        Some(next) => vec![step(next)?],
    };
    session.preview.goes_on_to(&steps)
}

fn run_close(session: &mut Session, _params: &Value) -> CommandResult {
    session.preview.close();
    Ok(json!({ "open": false }))
}

#[cfg(test)]
mod tests {
    use super::Preview;
    use crate::Session;
    use disccraft_vm::{ButtonModel, DiscModel, Location, MenuPgcModel, TitleModel};
    use serde_json::{Value, json};
    use std::error::Error;

    /// ファーストプレイ → メニュー 1（ボタン 2 つ）→ タイトル 1（2 チャプター）→ メニューへ戻る。
    fn sample_disc() -> DiscModel {
        DiscModel {
            parental: None,
            title_sets: Vec::new(),
            title_menu: None,
            first_play: vec![[0x30, 0x06, 0x00, 0x01, 0x00, 0xC0, 0x00, 0x00]],
            vmgm: vec![MenuPgcModel {
                prohibited_ops: 0,
                pre: Vec::new(),
                post: Vec::new(),
                has_cells: true,
                buttons: vec![
                    ButtonModel {
                        command: [0x30, 0x02, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00],
                        up: 2,
                        down: 2,
                        left: 1,
                        right: 1,
                        auto_action: false,
                    },
                    ButtonModel {
                        command: [0x30, 0x02, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00],
                        up: 1,
                        down: 1,
                        left: 2,
                        right: 2,
                        auto_action: false,
                    },
                ],
                default_button: 0,
                cell_commands: Vec::new(),
            }],
            titles: vec![TitleModel {
                chapter_cells: Vec::new(),
                prohibited_ops: 0,
                pre: Vec::new(),
                post: vec![[0x30, 0x08, 0x00, 0x01, 0x00, 0xC0, 0x00, 0x00]],
                chapters: 2,
                // MENU: JumpSS VMGM pgcn 1.
                menu_remote: vec![[0x30, 0x06, 0x00, 0x01, 0x00, 0xC0, 0x00, 0x00]],
                cell_commands: Vec::new(),
            }],
        }
    }

    fn location_of(state: &Value) -> Option<Location> {
        let location = state.get("location")?;

        if let Some(menu) = location.get("menu") {
            return Some(Location::Menu {
                pgcn: menu.get("pgcn")?.as_u64()? as u16,
                button: menu.get("button")?.as_u64()? as u8,
            });
        }

        if let Some(title) = location.get("title") {
            return Some(Location::Title {
                title: title.get("title")?.as_u64()? as u8,
                chapter: title.get("chapter")?.as_u64()? as u16,
            });
        }

        None
    }

    /// M6.533: during a title, MENU shows the root menu; its Resume button (RSM), or MENU again, goes back to where
    /// the title was (the preview kept only the place and the registers between keys, and lost that point).
    #[test]
    fn resume_goes_back_to_where_menu_was_pressed() -> Result<(), Box<dyn Error>> {
        let mut disc = sample_disc();
        if let Some(menu) = disc.vmgm.first_mut()
            && let Some(button) = menu.buttons.first_mut()
        {
            button.command = [0x20, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10];
        }
        let mut preview = Preview::with_model(disc)?;
        // The menu's second button plays the title; Next goes to its chapter 2.
        preview.press("down")?;
        preview.press("enter")?;
        preview.press("next")?;
        let playing = Location::Title {
            title: 1,
            chapter: 2,
        };
        assert_eq!(location_of(&preview.state()), Some(playing));
        preview.press("menu")?;
        // The menu opens on its first button, which resumes.
        assert_eq!(
            location_of(&preview.state()),
            Some(Location::Menu { pgcn: 1, button: 1 })
        );
        preview.press("enter")?;
        assert_eq!(location_of(&preview.state()), Some(playing));

        // MENU, then MENU again in the menu: back to the title too.
        preview.press("menu")?;
        preview.press("menu")?;
        assert_eq!(location_of(&preview.state()), Some(playing));
        Ok(())
    }

    #[test]
    fn registers_carry_over_between_keys() -> Result<(), Box<dyn Error>> {
        // Title 1 sets GPRM7 = 1 and plays title 2. Title 2 stops when GPRM7 != GPRM5 (= 0), else goes to the menu.
        let mut disc = sample_disc();
        disc.first_play = vec![[0x30, 0x02, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00]];
        disc.titles = vec![
            TitleModel {
                chapter_cells: Vec::new(),
                prohibited_ops: 0,
                pre: Vec::new(),
                post: vec![
                    [0x71, 0x00, 0x00, 0x07, 0x00, 0x01, 0x00, 0x00],
                    [0x30, 0x02, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00],
                ],
                chapters: 1,
                menu_remote: Vec::new(),
                cell_commands: Vec::new(),
            },
            TitleModel {
                chapter_cells: Vec::new(),
                prohibited_ops: 0,
                pre: Vec::new(),
                post: vec![
                    [0x71, 0x00, 0x00, 0x05, 0x00, 0x00, 0x00, 0x00],
                    // if (GPRM7 != GPRM5) Exit
                    [0x30, 0x31, 0x00, 0x00, 0x00, 0x00, 0x07, 0x05],
                    [0x30, 0x08, 0x00, 0x01, 0x00, 0xC0, 0x00, 0x00],
                ],
                chapters: 1,
                menu_remote: Vec::new(),
                cell_commands: Vec::new(),
            },
        ];
        let mut preview = Preview::with_model(disc)?;
        preview.press("finish")?;
        assert_eq!(
            location_of(&preview.state()),
            Some(Location::Title {
                title: 2,
                chapter: 1
            })
        );
        preview.press("finish")?;
        assert_eq!(location_of(&preview.state()), None, "stopped, not the menu");
        Ok(())
    }

    /// M6.1528: `preview.state` with `next` says where the disc goes on by itself, and the preview stays where it was with its
    /// registers: title 1 sets GPRM7 and plays title 2 only while GPRM7 is 0, so a register left set would change the answer.
    #[test]
    fn where_the_disc_goes_on_is_asked_without_going_there() -> Result<(), Box<dyn Error>> {
        let mut disc = sample_disc();
        disc.first_play = vec![[0x30, 0x02, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00]];
        let menu = vec![[0x30, 0x06, 0x00, 0x01, 0x00, 0xC0, 0x00, 0x00]];
        disc.titles = vec![
            TitleModel {
                chapter_cells: Vec::new(),
                prohibited_ops: 0,
                pre: Vec::new(),
                post: vec![
                    // if (GPRM7 != GPRM5) Exit
                    [0x30, 0x31, 0x00, 0x00, 0x00, 0x00, 0x07, 0x05],
                    [0x71, 0x00, 0x00, 0x07, 0x00, 0x01, 0x00, 0x00],
                    [0x30, 0x02, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00],
                ],
                chapters: 2,
                menu_remote: menu.clone(),
                cell_commands: Vec::new(),
            },
            TitleModel {
                chapter_cells: Vec::new(),
                prohibited_ops: 0,
                pre: Vec::new(),
                post: Vec::new(),
                chapters: 1,
                menu_remote: menu,
                cell_commands: Vec::new(),
            },
        ];
        let mut session = Session::new();
        session.preview = Preview::with_model(disc)?;
        let at = |title, chapter| Some(Location::Title { title, chapter });
        let before = session.preview.state();
        assert_eq!(location_of(&before), at(1, 1));
        // (M6.1684: also after a list of steps, one after the other.)
        let mut twice = None;
        for _ in 0..2 {
            let end = super::run_state(&mut session, &json!({ "next": "end" }))?;
            assert_eq!(location_of(&end), at(2, 1));
            let chapter = super::run_state(&mut session, &json!({ "next": 2 }))?;
            assert_eq!(location_of(&chapter), at(1, 2));
            let then = super::run_state(&mut session, &json!({ "next": [2, "end"] }))?;
            assert_eq!(location_of(&then), at(2, 1));
            let one = super::run_state(&mut session, &json!({ "next": ["end"] }))?;
            assert_eq!(one, end);
            twice = Some(super::run_state(
                &mut session,
                &json!({ "next": ["end", "end"] }),
            )?);
            assert_eq!(
                super::run_state(&mut session, &json!({ "next": [] }))?,
                before
            );
            assert_eq!(super::run_state(&mut session, &json!({}))?, before);
        }
        let too_many = vec![json!("end"); 17];
        for wrong in [
            json!("start"),
            json!(-1),
            json!(70_000),
            json!(1.5),
            json!(["end", "start"]),
            json!([["end"]]),
            json!(too_many),
        ] {
            assert!(super::run_state(&mut session, &json!({ "next": wrong })).is_err());
            assert_eq!(super::run_state(&mut session, &json!({}))?, before);
        }
        session.preview.press("finish")?;
        assert_eq!(location_of(&session.preview.state()), at(2, 1));
        session.preview.press("finish")?;
        assert_eq!(Some(session.preview.state()), twice);
        Ok(())
    }

    /// M6.1002: a digit presses the menu's button of that number, as on a player's remote; a digit without a button,
    /// and one while a title plays, does nothing.
    #[test]
    fn a_digit_presses_the_button_of_its_number() -> Result<(), Box<dyn Error>> {
        let mut disc = sample_disc();
        // The second button: JumpSS VMGM pgcn 1 (the menu again), the first: the title.
        if let Some(button) = disc
            .vmgm
            .first_mut()
            .and_then(|menu| menu.buttons.get_mut(1))
        {
            button.command = [0x30, 0x06, 0x00, 0x01, 0x00, 0xC0, 0x00, 0x00];
        }
        let mut preview = Preview::with_model(disc)?;
        preview.press("3")?;
        assert_eq!(
            location_of(&preview.state()),
            Some(Location::Menu { pgcn: 1, button: 1 })
        );
        preview.press("1")?;
        let title = Some(Location::Title {
            title: 1,
            chapter: 1,
        });
        assert_eq!(location_of(&preview.state()), title);
        preview.press("2")?;
        assert_eq!(location_of(&preview.state()), title);
        assert!(preview.press("0").is_err());
        assert!(preview.press("12").is_err());
        Ok(())
    }

    #[test]
    fn preview_tracks_the_remote() -> Result<(), Box<dyn Error>> {
        let mut preview = Preview::with_model(sample_disc())?;
        let state = preview.state();

        assert_eq!(
            location_of(&state),
            Some(Location::Menu { pgcn: 1, button: 1 })
        );
        assert_eq!(
            state.get("menus").and_then(Value::as_array).map(Vec::len),
            Some(1)
        );
        assert_eq!(
            state.get("titles").and_then(Value::as_array).map(Vec::len),
            Some(1)
        );

        preview.press("down")?;
        assert_eq!(
            location_of(&preview.state()),
            Some(Location::Menu { pgcn: 1, button: 2 })
        );

        preview.press("enter")?;
        assert_eq!(
            location_of(&preview.state()),
            Some(Location::Title {
                title: 1,
                chapter: 1
            })
        );

        // メニュー外では矢印キーが使えない。
        assert!(preview.press("up").is_err());

        // 再生中のメニューボタンはリモートメニューへ。メニューに戻ったらタイトルへ入り直す。
        preview.press("menu")?;
        assert!(matches!(
            location_of(&preview.state()),
            Some(Location::Menu { pgcn: 1, .. })
        ));
        preview.press("enter")?;

        preview.press("finish")?;
        assert_eq!(
            location_of(&preview.state()),
            Some(Location::Menu { pgcn: 1, button: 1 })
        );

        preview.close();
        assert_eq!(
            preview.state().get("open").and_then(Value::as_bool),
            Some(false)
        );

        Ok(())
    }

    #[test]
    fn preview_commands_require_an_open_disc() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();

        assert_eq!(
            session.preview.state().get("open").and_then(Value::as_bool),
            Some(false)
        );

        let error = session
            .execute("preview.key", &json!({ "key": "up" }))
            .err()
            .ok_or("expected a closed-preview error")?;
        assert!(error.contains("preview is not open"), "{error}");

        Ok(())
    }

    /// Encore のプロジェクトプレビュー: ビルドせずにプロジェクトから開き、メニューのボタンでタイトルへ。
    #[test]
    fn the_project_previews_without_a_build() -> Result<(), Box<dyn Error>> {
        use disccraft_project::Link;
        let dir =
            std::env::temp_dir().join(format!("disccraft-preview-project-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        // The preview reads no media: an empty file stands for the video.
        let video = dir.join("movie.m2v");
        std::fs::write(&video, b"")?;
        let mut session = Session::new();
        let asset = session.project.add_asset(&video)?;
        let timeline = session.project.add_timeline(asset, None)?;
        let menu = session.project.add_menu(Some("Top".to_owned()))?;
        session.project.add_button(
            menu,
            "Play".to_owned(),
            None,
            Link::Timeline {
                id: timeline,
                chapter: 0,
            },
        )?;
        session.project.settings.first_play = Link::Menu {
            id: menu,
            button: None,
        };

        // M6.338: from the menu with one of its buttons selected (Encore's ここからプレビューする on a button).
        session
            .project
            .add_button(menu, "Stop".to_owned(), None, Link::Stop)?;
        session.execute("preview.open", &json!({ "menu": 1, "button": 2 }))?;
        assert_eq!(
            session.preview.location(),
            Location::Menu { pgcn: 1, button: 2 }
        );
        let state = session.execute("preview.open", &json!({}))?;
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(state.get("open").and_then(Value::as_bool), Some(true));
        assert_eq!(
            session.preview.location(),
            Location::Menu { pgcn: 1, button: 1 }
        );
        session.execute("preview.key", &json!({ "key": "enter" }))?;
        assert_eq!(
            session.preview.location(),
            Location::Title {
                title: 1,
                chapter: 1
            }
        );
        // The previous key and the chapter number stay within the title's one chapter (next on the last chapter
        // ends the title, as in Encore's preview); the stream keys set SPRM1 / SPRM2.
        session.execute("preview.key", &json!({ "key": "previous" }))?;
        session.execute("preview.chapter", &json!({ "chapter": 9 }))?;
        assert_eq!(
            session.preview.location(),
            Location::Title {
                title: 1,
                chapter: 1
            }
        );
        let state = session.execute("preview.streams", &json!({ "audio": 2, "subtitle": 3 }))?;
        assert_eq!(state.get("audio").and_then(Value::as_u64), Some(2));
        assert_eq!(
            state.pointer("/subtitle/track").and_then(Value::as_u64),
            Some(3)
        );
        assert!(
            session
                .execute("preview.streams", &json!({ "audio": 0 }))
                .is_err()
        );
        Ok(())
    }

    /// M6.1363: chapters whose end actions go back in their own title (a part of it that plays again and again) take the
    /// preview back there when the picture plays into the chapter after them, on a DVD and on a Blu-ray. The preview had
    /// run the end actions of chapters 1 and 2 in turn for ever (the window stood still), and one that plays its own
    /// chapter again was passed over.
    #[test]
    fn chapters_that_go_back_in_their_title_are_played_again() -> Result<(), Box<dyn Error>> {
        use disccraft_project::{Chapter, DiscKind, Link, Tick};
        let dir = disccraft_test_support::TempDir::new("engine-preview-chapter-loop")?;
        let video = dir.join("movie.m2v");
        std::fs::write(&video, b"")?;
        for kind in [DiscKind::Dvd, DiscKind::BluRay] {
            // The chapter whose end action goes to a chapter of the same timeline (from 0), and where the preview is after
            // it has played from the first chapter into the second, the third and the fourth.
            for (ending, target, shown) in [
                (2, 0, [2, 1, 4]),
                (2, 1, [2, 2, 4]),
                (1, 0, [1, 3, 4]),
                (1, 2, [3, 3, 4]),
            ] {
                let mut session = Session::new();
                session.project.settings.kind = kind;
                let asset = session.project.add_asset(&video)?;
                let id = session.project.add_timeline(asset, None)?;
                session.project.settings.first_play = Link::Timeline { id, chapter: 0 };
                let rate = session.project.settings.frame_rate();
                let timeline = session.project.timeline_mut(id).ok_or("timeline")?;
                for frames in [90, 180, 270] {
                    timeline.chapters.push(Chapter {
                        time: Tick(rate.tick_of(frames).0),
                        ..Default::default()
                    });
                }
                timeline
                    .chapters
                    .get_mut(ending - 1)
                    .ok_or("chapter")?
                    .end_action = Link::Timeline {
                    id,
                    chapter: target,
                };
                for (from, into, there) in [(1, 2, shown[0]), (2, 3, shown[1]), (3, 4, shown[2])] {
                    session.execute("preview.open", &json!({}))?;
                    session.execute("preview.chapter", &json!({ "chapter": from }))?;
                    let state = session.execute(
                        "preview.chapter",
                        &json!({ "chapter": into, "played": true }),
                    )?;
                    assert_eq!(
                        state.pointer("/location/title/chapter"),
                        Some(&json!(there)),
                        "{kind:?}: the end of chapter {ending} goes to {}, played from {from} into {into}",
                        target + 1
                    );
                }
            }
        }
        Ok(())
    }

    /// M6.257: the preview's player can have a parental level; a disc of a higher level does not play on it.
    #[test]
    fn the_previews_player_has_a_parental_level() -> Result<(), Box<dyn Error>> {
        use disccraft_project::Link;
        let dir =
            std::env::temp_dir().join(format!("disccraft-preview-parental-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let video = dir.join("movie.m2v");
        std::fs::write(&video, b"")?;
        let mut session = Session::new();
        let asset = session.project.add_asset(&video)?;
        let timeline = session.project.add_timeline(asset, None)?;
        session.project.settings.first_play = Link::Timeline {
            id: timeline,
            chapter: 0,
        };
        session.project.settings.parental_level = 6;
        let playing = Location::Title {
            title: 1,
            chapter: 1,
        };
        // A player with no level set, and one set as high as the disc: the title plays.
        session.execute("preview.open", &json!({}))?;
        assert_eq!(session.preview.location(), playing);
        session.execute("preview.open", &json!({ "parentalLevel": 6 }))?;
        assert_eq!(session.preview.location(), playing);
        // One set lower: the disc asks for the password, there is no one to give it, and it stops.
        session.execute("preview.open", &json!({ "parentalLevel": 5 }))?;
        assert_eq!(session.preview.location(), Location::Stopped);
        // A disc without a level plays on any player.
        session.project.settings.parental_level = 0;
        session.execute("preview.open", &json!({ "parentalLevel": 1 }))?;
        assert_eq!(session.preview.location(), playing);
        assert!(
            session
                .execute("preview.open", &json!({ "parentalLevel": 9 }))
                .is_err()
        );
        // M6.363: the title asks 4 of its own and plays a second title in its place when it is not raised.
        let other = session.project.add_timeline(asset, None)?;
        session.execute(
            "timeline.setParentalLevel",
            &json!({ "timeline": timeline.0, "level": 4 }),
        )?;
        session.execute(
            "timeline.setParentalAlternative",
            &json!({ "timeline": timeline.0, "target": { "timeline": other.0 } }),
        )?;
        session.execute("preview.open", &json!({ "parentalLevel": 3 }))?;
        assert_eq!(
            session.preview.location(),
            Location::Title {
                title: 2,
                chapter: 1
            }
        );
        session.execute("preview.open", &json!({ "parentalLevel": 4 }))?;
        assert_eq!(session.preview.location(), playing);
        // A title cannot stand in for itself; levels past 8 are refused.
        assert!(
            session
                .execute(
                    "timeline.setParentalAlternative",
                    &json!({ "timeline": timeline.0, "target": { "timeline": timeline.0 } }),
                )
                .is_err()
        );
        assert!(
            session
                .execute(
                    "timeline.setParentalLevel",
                    &json!({ "timeline": timeline.0, "level": 9 }),
                )
                .is_err()
        );
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// M13.19: a DVD title with a chapter for level 5 that has a parental alternative: the state says which version
    /// of it the player plays, as the built disc's parental block chooses (M13.17): every chapter as it is on a player
    /// with no level, or one set to 5 or more; the alternative's version on one set lower.
    #[test]
    fn the_preview_says_which_parental_version_plays() -> Result<(), Box<dyn Error>> {
        use disccraft_project::{Chapter, Link, ParentalChapter, Tick};
        let dir = std::env::temp_dir().join(format!(
            "disccraft-preview-parental-version-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir)?;
        let (video, cut) = (dir.join("movie.m2v"), dir.join("cut.m2v"));
        std::fs::write(&video, b"")?;
        std::fs::write(&cut, b"")?;
        let mut session = Session::new();
        session.project.settings.kind = disccraft_project::DiscKind::Dvd;
        let asset = session.project.add_asset(&video)?;
        let alternative = session.project.add_asset(&cut)?;
        let timeline = session.project.add_timeline(asset, None)?;
        session.project.settings.first_play = Link::Timeline {
            id: timeline,
            chapter: 0,
        };
        let edited = session
            .project
            .timeline_mut(timeline)
            .ok_or("no timeline")?;
        edited.chapters.push(Chapter {
            // A second in (ticks of a 29.97 frame times 30).
            time: Tick(30 * 8_475_667_200),
            name: String::new(),
            poster: None,
            ..Default::default()
        });
        edited.parental_chapters = vec![ParentalChapter {
            chapter: 1,
            level: 5,
            alternative,
        }];
        for (level, version) in [
            (None, 0),
            (Some(8), 0),
            (Some(5), 0),
            (Some(4), 1),
            (Some(1), 1),
        ] {
            let params = level.map_or_else(|| json!({}), |level| json!({ "parentalLevel": level }));
            let state = session.execute("preview.open", &params)?;
            assert_eq!(
                state.get("variant"),
                Some(&json!(version)),
                "level {level:?}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// A Blu-ray project previews too; a timeline whose remote menu is a pop-up menu shows it over the title with
    /// the menu key, its buttons take the arrows and Enter (here to the second chapter), and the key closes it.
    #[test]
    fn a_bluray_project_previews_with_its_popup_menu() -> Result<(), Box<dyn Error>> {
        use disccraft_project::{DiscKind, Link, Tick};
        let dir =
            std::env::temp_dir().join(format!("disccraft-preview-popup-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let video = dir.join("movie.m2v");
        std::fs::write(&video, b"")?;
        let mut session = Session::new();
        session.project.settings.kind = DiscKind::BluRay;
        let asset = session.project.add_asset(&video)?;
        let timeline = session.project.add_timeline(asset, None)?;
        session
            .project
            .add_chapter(timeline, Tick(5 * 254_016_000_000), None)?;
        let popup = session.project.add_menu(Some("Scenes".to_owned()))?;
        if let Some(menu) = session.project.menus.get_mut(&popup) {
            menu.buttons.clear();
            menu.popup = true;
        }
        for chapter in [0, 1] {
            session.project.add_button(
                popup,
                format!("Scene {}", chapter + 1),
                None,
                Link::Timeline {
                    id: timeline,
                    chapter,
                },
            )?;
        }
        if let Some(found) = session.project.timeline_mut(timeline) {
            found.menu_remote = Link::Menu {
                id: popup,
                button: None,
            };
        }
        session.project.settings.first_play = Link::Timeline {
            id: timeline,
            chapter: 0,
        };
        // M6.849: a title each for the timeline, a slideshow (without a pop-up) and a chapter playlist of the timeline
        // (with its pop-up).
        let mut more = session.project.clone();
        let slides = more.add_slideshow(None)?;
        let _ = more.add_chapter_playlist(timeline, None)?;
        assert_eq!(super::popup_menus(&more), vec![vec![1], vec![], vec![1]]);
        // M6.942: the slideshow's remote menu is the pop-up.
        if let Some(found) = more.slideshow_mut(slides) {
            found.menu_remote = Link::Menu {
                id: popup,
                button: None,
            };
        }
        assert_eq!(super::popup_menus(&more), vec![vec![1], vec![1], vec![1]]);

        let state = session.execute("preview.open", &json!({}))?;
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(state.get("bluray").and_then(Value::as_bool), Some(true));
        assert_eq!(
            state.get("popupAvailable").and_then(Value::as_bool),
            Some(true)
        );
        let title = Location::Title {
            title: 1,
            chapter: 1,
        };
        assert_eq!(session.preview.location(), title);

        // The menu key shows the pop-up over the playing title.
        let state = session.execute("preview.key", &json!({ "key": "menu" }))?;
        assert_eq!(
            state.pointer("/popup/pgcn").and_then(Value::as_u64),
            Some(1)
        );
        assert_eq!(
            state.pointer("/popup/button").and_then(Value::as_u64),
            Some(1)
        );
        assert_eq!(session.preview.location(), title);
        // The arrows move within it; the title goes on.
        let state = session.execute("preview.key", &json!({ "key": "down" }))?;
        let button = state.pointer("/popup/button").and_then(Value::as_u64);
        assert!(button.is_some());
        assert_eq!(session.preview.location(), title);
        // The key again closes it.
        let state = session.execute("preview.key", &json!({ "key": "popup" }))?;
        assert_eq!(state.get("popup"), Some(&Value::Null));
        // Enter on the second scene plays its chapter and closes the pop-up.
        session.execute("preview.key", &json!({ "key": "popup" }))?;
        session.preview.popup = Some((1, 2));
        let state = session.execute("preview.key", &json!({ "key": "enter" }))?;
        assert_eq!(state.get("popup"), Some(&Value::Null));
        assert_eq!(
            session.preview.location(),
            Location::Title {
                title: 1,
                chapter: 2
            }
        );
        Ok(())
    }

    /// GitHub issue #13: a pop-up menu with pages stays over the playing title when its button goes to its other
    /// page (that page's menu is drawn), and back.
    #[test]
    fn a_popups_pages_turn_over_the_title_in_the_preview() -> Result<(), Box<dyn Error>> {
        use disccraft_project::{DiscKind, Link, Tick};
        let dir = std::env::temp_dir().join(format!(
            "disccraft-preview-popup-pages-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir)?;
        let video = dir.join("movie.m2v");
        std::fs::write(&video, b"")?;
        let mut session = Session::new();
        session.project.settings.kind = DiscKind::BluRay;
        let asset = session.project.add_asset(&video)?;
        let timeline = session.project.add_timeline(asset, None)?;
        session
            .project
            .add_chapter(timeline, Tick(5 * 254_016_000_000), None)?;
        let popup = session.project.add_menu(Some("Scenes".to_owned()))?;
        if let Some(menu) = session.project.menus.get_mut(&popup) {
            menu.buttons.clear();
            menu.popup = true;
        }
        let page = session.project.add_menu_page(popup)?;
        session.project.add_button(
            popup,
            "Scene 1".to_owned(),
            None,
            Link::Timeline {
                id: timeline,
                chapter: 0,
            },
        )?;
        session.project.add_button(
            popup,
            "More".to_owned(),
            None,
            Link::Menu {
                id: page,
                button: Some(0),
            },
        )?;
        session.project.add_button(
            page,
            "Back".to_owned(),
            None,
            Link::Menu {
                id: popup,
                button: Some(1),
            },
        )?;
        session.project.add_button(
            page,
            "Scene 2".to_owned(),
            None,
            Link::Timeline {
                id: timeline,
                chapter: 1,
            },
        )?;
        if let Some(found) = session.project.timeline_mut(timeline) {
            found.menu_remote = Link::Menu {
                id: popup,
                button: None,
            };
        }
        session.project.settings.first_play = Link::Timeline {
            id: timeline,
            chapter: 0,
        };

        session.execute("preview.open", &json!({}))?;
        let _ = std::fs::remove_dir_all(&dir);
        let title = Location::Title {
            title: 1,
            chapter: 1,
        };
        session.execute("preview.key", &json!({ "key": "menu" }))?;
        // More: the second page (the second menu), its first button, over the same title.
        session.preview.popup = Some((1, 2));
        let state = session.execute("preview.key", &json!({ "key": "enter" }))?;
        assert_eq!(
            state.pointer("/popup/pgcn").and_then(Value::as_u64),
            Some(2)
        );
        assert_eq!(
            state.pointer("/popup/button").and_then(Value::as_u64),
            Some(1)
        );
        assert_eq!(session.preview.location(), title);
        // Back: the first page's More.
        let state = session.execute("preview.key", &json!({ "key": "enter" }))?;
        assert_eq!(
            state.pointer("/popup/pgcn").and_then(Value::as_u64),
            Some(1)
        );
        assert_eq!(
            state.pointer("/popup/button").and_then(Value::as_u64),
            Some(2)
        );
        assert_eq!(session.preview.location(), title);
        Ok(())
    }

    /// M6.552: a built Blu-ray's playlists read as the DVD's titles: the timelines first (one with parental chapters
    /// plays its first version), the hidden title of the parental alternative not counted, the slideshow and the
    /// chapter playlist after the timelines, the parental versions as their timeline's title; the menus after them.
    /// M6.555: a project playlist has no playlist of its own (it plays its items' titles').
    #[test]
    fn a_built_blurays_playlists_read_as_the_dvds_titles() -> Result<(), Box<dyn Error>> {
        use super::bd_layout;
        use disccraft_project::{DiscKind, ParentalChapter, PlaylistItem, Project, Tick};
        use std::path::Path;
        let mut project = Project::default();
        project.settings.kind = DiscKind::BluRay;
        let movie = project.add_asset(Path::new("movie.m2v"))?;
        let other = project.add_asset(Path::new("other.m2v"))?;
        let plain = project.add_timeline(movie, Some("Plain".to_owned()))?;
        let parental = project.add_timeline(movie, Some("Parental".to_owned()))?;
        for at in [1, 2] {
            project.add_chapter(parental, Tick(at * 254_016_000_000), None)?;
        }
        project
            .timeline_mut(parental)
            .ok_or("no timeline")?
            .parental_chapters = vec![
            ParentalChapter {
                chapter: 1,
                level: 6,
                alternative: other,
            },
            ParentalChapter {
                chapter: 2,
                level: 4,
                alternative: other,
            },
        ];
        let show = project.add_slideshow(None)?;
        let list = project.add_playlist(None)?;
        project.add_playlist_item(list, plain)?;
        let chapters = project.add_chapter_playlist(parental, None)?;
        for chapter in [1, 2] {
            project.add_chapter_playlist_entry(chapters, chapter, None)?;
        }
        for item in [
            PlaylistItem::ChapterPlaylist(chapters),
            PlaylistItem::Slideshow(show),
            PlaylistItem::Timeline(parental),
        ] {
            project.add_playlist_entry(list, item, None)?;
        }
        project.add_menu(None)?;
        let layout = bd_layout(&project);
        // Playlists: 1 and 2 the timelines, 3 the hidden title, 4 the slideshow, 5 the chapter playlist, 6 and 7 the
        // parental versions (for levels 4-5 and 1-3), 8 the menu.
        let titles: Vec<(u32, (u32, Option<usize>))> = layout.titles.into_iter().collect();
        assert_eq!(
            titles,
            [
                (1, (1, None)),
                (2, (2, Some(0))),
                (4, (3, None)),
                (5, (4, None)),
                (6, (2, Some(1))),
                (7, (2, Some(2))),
            ]
        );
        assert_eq!(layout.menu_base, 8);
        // M6.1378: with an end action on its first chapter, each version plays in two parts (8 to 13), as its version,
        // from chapters 1 and 2; the menu after them.
        let found = project.timeline_mut(parental).ok_or("no timeline")?;
        found.chapters.first_mut().ok_or("no chapter")?.end_action = disccraft_project::Link::Stop;
        let layout = bd_layout(&project);
        let parts: Vec<(u32, Option<(u32, Option<usize>)>, Option<u32>)> = (8..14)
            .map(|playlist| {
                (
                    playlist,
                    layout.titles.get(&playlist).copied(),
                    layout.parts.get(&playlist).copied(),
                )
            })
            .collect();
        assert_eq!(
            parts,
            [
                (8, Some((2, Some(0))), Some(0)),
                (9, Some((2, Some(0))), Some(1)),
                (10, Some((2, Some(1))), Some(0)),
                (11, Some((2, Some(1))), Some(1)),
                (12, Some((2, Some(2))), Some(0)),
                (13, Some((2, Some(2))), Some(1)),
            ]
        );
        assert_eq!(layout.menu_base, 14);
        Ok(())
    }

    /// M6.552: a built Blu-ray whose title has a parental chapter plays the title's parental version (a playlist of
    /// its own) on a player set below the chapter's level; the preview reports it as the title, in the version that
    /// replaces the chapter (as the DVD's, M13.19), and its next chapter in the same version. Uses the tests' video,
    /// made without ffmpeg (M6.1617: the one the Blu-ray tests make, when it was there).
    #[test]
    fn a_built_blurays_parental_version_previews_as_its_title() -> Result<(), Box<dyn Error>> {
        use disccraft_project::{DiscKind, Link, ParentalChapter, Tick};
        let dir = disccraft_test_support::TempDir::new("preview-bd-parental")?;
        let video = dir.join("video.m2v");
        disccraft_test_support::made::video(&video)?;
        // The alternative: the same video as another file (another asset).
        let alternative = dir.join("alternative.m2v");
        std::fs::copy(&video, &alternative)?;
        let mut session = Session::new();
        let p = &mut session.project;
        p.settings.kind = DiscKind::BluRay;
        let asset = p.add_asset(&video)?;
        let other = p.add_asset(&alternative)?;
        let timeline = p.add_timeline(asset, None)?;
        for at in [2, 4] {
            p.add_chapter(timeline, Tick(at * 254_016_000_000), None)?;
        }
        // Chapter 2 for level 6 (17 years); below it, the alternative.
        p.timeline_mut(timeline)
            .ok_or("no timeline")?
            .parental_chapters = vec![ParentalChapter {
            chapter: 1,
            level: 6,
            alternative: other,
        }];
        p.settings.first_play = Link::Timeline {
            id: timeline,
            chapter: 0,
        };
        let out = dir.join("out");
        let _ = disccraft_build::build(
            &session.project,
            &disccraft_build::BuildOptions {
                output: disccraft_build::OutputKind::Folder,
                path: out.clone(),
                cache: None,
                audio_language: None,
                project_cache: None,
            },
        )?;
        let path = out.to_string_lossy();
        for (level, variant) in [(None, 0), (Some(8), 0), (Some(6), 0), (Some(4), 1)] {
            let params = level.map_or_else(
                || json!({ "path": path }),
                |level| json!({ "path": path, "parentalLevel": level }),
            );
            let state = session.execute("preview.open", &params)?;
            assert_eq!(
                (
                    state.pointer("/location/title/title"),
                    state.pointer("/location/title/chapter"),
                    state.get("variant"),
                ),
                (Some(&json!(1)), Some(&json!(1)), Some(&json!(variant))),
                "level {level:?}"
            );
        }
        let state = session.execute("preview.key", &json!({ "key": "next" }))?;
        assert_eq!(
            (
                state.pointer("/location/title/title"),
                state.pointer("/location/title/chapter"),
                state.get("variant"),
            ),
            (Some(&json!(1)), Some(&json!(2)), Some(&json!(1)))
        );
        Ok(())
    }

    /// M6.553: a built Blu-ray's project playlist plays its items as the titles they are (M6.555: their own
    /// playlists in turn, as a DVD's playlist does): a timeline at its chapters, the remote's chapter keys through
    /// them, Next on the last chapter on into the next item, the end of an item the next item, the last ending the
    /// playlist. Uses the tests' video, made without ffmpeg (M6.1617: the one the Blu-ray tests make, when it was
    /// there).
    #[test]
    fn a_built_blurays_playlist_previews_its_items_as_their_titles() -> Result<(), Box<dyn Error>> {
        use disccraft_project::{DiscKind, Link, PlaylistItem, Tick};
        let dir = disccraft_test_support::TempDir::new("preview-bd-playlist")?;
        let video = dir.join("video.m2v");
        disccraft_test_support::made::video(&video)?;
        let mut session = Session::new();
        let p = &mut session.project;
        p.settings.kind = DiscKind::BluRay;
        let asset = p.add_asset(&video)?;
        let first = p.add_timeline(asset, None)?;
        for at in [2, 4] {
            p.add_chapter(first, Tick(at * 254_016_000_000), None)?;
        }
        let second = p.add_timeline(asset, None)?;
        let chapters = p.add_chapter_playlist(first, None)?;
        for chapter in [2, 0] {
            p.add_chapter_playlist_entry(chapters, chapter, None)?;
        }
        let list = p.add_playlist(None)?;
        for item in [
            PlaylistItem::Timeline(first),
            PlaylistItem::ChapterPlaylist(chapters),
            PlaylistItem::Timeline(second),
        ] {
            p.add_playlist_entry(list, item, None)?;
        }
        p.settings.first_play = Link::Playlist { id: list };
        let out = dir.join("out");
        let _ = disccraft_build::build(
            &session.project,
            &disccraft_build::BuildOptions {
                output: disccraft_build::OutputKind::Folder,
                path: out.clone(),
                cache: None,
                audio_language: None,
                project_cache: None,
            },
        )?;
        let at = |state: &Value| {
            (
                state
                    .pointer("/location/title/title")
                    .and_then(Value::as_u64),
                state
                    .pointer("/location/title/chapter")
                    .and_then(Value::as_u64),
            )
        };
        // Titles: 1 and 2 the timelines, 3 the chapter playlist; the playlist plays their playlists in turn.
        let state = session.execute("preview.open", &json!({ "path": out.to_string_lossy() }))?;
        assert_eq!(at(&state), (Some(1), Some(1)));
        // The picture has played into the first timeline's third chapter; Previous goes back through its chapters.
        let state = session.execute("preview.chapter", &json!({ "chapter": 3 }))?;
        assert_eq!(at(&state), (Some(1), Some(3)));
        let state = session.execute("preview.key", &json!({ "key": "previous" }))?;
        assert_eq!(at(&state), (Some(1), Some(2)));
        // Its end: the chapter playlist, its first entry, then its second; Next on its last entry: the second
        // timeline.
        let state = session.execute("preview.key", &json!({ "key": "finish" }))?;
        assert_eq!(at(&state), (Some(3), Some(1)));
        let state = session.execute("preview.key", &json!({ "key": "next" }))?;
        assert_eq!(at(&state), (Some(3), Some(2)));
        let state = session.execute("preview.key", &json!({ "key": "next" }))?;
        assert_eq!(at(&state), (Some(2), Some(1)));
        // The last item's end ends the playlist.
        let state = session.execute("preview.key", &json!({ "key": "finish" }))?;
        assert_eq!(at(&state), (None, None));
        Ok(())
    }

    /// M6.1644: a built Blu-ray asked to start at a title, a menu or an item of the project says it plays from its
    /// First Play (it had played from there as if it had been asked for), and the preview that was open stays; a
    /// built DVD starts where it is asked. Uses the tests' video, made without ffmpeg.
    #[test]
    fn a_built_blu_ray_does_not_let_a_start_go() -> Result<(), Box<dyn Error>> {
        use disccraft_project::{DiscKind, Link, Tick};
        let dir = disccraft_test_support::TempDir::new("preview-bd-start")?;
        let video = dir.join("video.m2v");
        disccraft_test_support::made::video(&video)?;
        let mut session = Session::new();
        let p = &mut session.project;
        let asset = p.add_asset(&video)?;
        let first = p.add_timeline(asset, None)?;
        p.add_chapter(first, Tick(2 * 254_016_000_000), None)?;
        let second = p.add_timeline(asset, None)?;
        p.settings.first_play = Link::Timeline {
            id: first,
            chapter: 0,
        };
        let at = |state: &Value| {
            (
                state
                    .pointer("/location/title/title")
                    .and_then(Value::as_u64),
                state
                    .pointer("/location/title/chapter")
                    .and_then(Value::as_u64),
            )
        };
        for kind in [DiscKind::Dvd, DiscKind::BluRay] {
            session.project.settings.kind = kind;
            let out = dir.join(format!("{kind:?}"));
            let _ = disccraft_build::build(
                &session.project,
                &disccraft_build::BuildOptions {
                    output: disccraft_build::OutputKind::Folder,
                    path: out.clone(),
                    cache: None,
                    audio_language: None,
                    project_cache: None,
                },
            )?;
            let path = out.to_string_lossy().to_string();
            let state = session.execute("preview.open", &json!({ "path": path }))?;
            assert_eq!(at(&state), (Some(1), Some(1)), "{kind:?}");
            let starts = [
                json!({ "path": path, "title": 2 }),
                json!({ "path": path, "title": 1, "chapter": 2 }),
                json!({ "path": path, "from": { "timeline": second } }),
                json!({ "path": path, "menu": 1 }),
            ];
            for start in starts {
                let opened = session.execute("preview.open", &start);
                if kind == DiscKind::BluRay {
                    let said = opened.err().map(|error| error.to_string());
                    assert!(
                        said.as_deref()
                            .is_some_and(|said| said.contains("First Play")),
                        "{start}: {said:?}"
                    );
                    let state = session.execute("preview.state", &json!({}))?;
                    assert_eq!(at(&state), (Some(1), Some(1)), "{start}");
                } else if start.get("menu").is_none() {
                    let state = opened?;
                    let asked = if start.get("from").is_some() {
                        (Some(2), Some(1))
                    } else {
                        (
                            start.get("title").and_then(Value::as_u64),
                            Some(start.get("chapter").and_then(Value::as_u64).unwrap_or(1)),
                        )
                    };
                    assert_eq!(at(&state), asked, "{start}");
                }
            }
        }
        Ok(())
    }

    /// M6.555: a built Blu-ray's project playlist asks each item's parental level and plays its version for the
    /// player's age, as the item's own title does (and a DVD's playlist): with no level set or at level 8 (21 years),
    /// the first version and then the second timeline; at level 4 (13 years), the version for it, and below the second
    /// timeline's own level 6 (17 years) what plays in its place (nothing set: the player stops). Uses the tests' video,
    /// made without ffmpeg (M6.1617: the one the Blu-ray tests make, when it was there).
    #[test]
    fn a_built_blurays_playlist_asks_each_items_parental_level() -> Result<(), Box<dyn Error>> {
        use disccraft_project::{DiscKind, Link, ParentalChapter, PlaylistItem, Tick};
        let dir = disccraft_test_support::TempDir::new("preview-bd-playlist-parental")?;
        let video = dir.join("video.m2v");
        disccraft_test_support::made::video(&video)?;
        let alternative = dir.join("alternative.m2v");
        std::fs::copy(&video, &alternative)?;
        let mut session = Session::new();
        let p = &mut session.project;
        p.settings.kind = DiscKind::BluRay;
        let asset = p.add_asset(&video)?;
        let other = p.add_asset(&alternative)?;
        let first = p.add_timeline(asset, None)?;
        for at in [2, 4] {
            p.add_chapter(first, Tick(at * 254_016_000_000), None)?;
        }
        p.timeline_mut(first)
            .ok_or("no timeline")?
            .parental_chapters = vec![ParentalChapter {
            chapter: 1,
            level: 6,
            alternative: other,
        }];
        let second = p.add_timeline(asset, None)?;
        p.timeline_mut(second).ok_or("no timeline")?.parental_level = Some(6);
        let list = p.add_playlist(None)?;
        for item in [
            PlaylistItem::Timeline(first),
            PlaylistItem::Timeline(second),
        ] {
            p.add_playlist_entry(list, item, None)?;
        }
        p.settings.first_play = Link::Playlist { id: list };
        let out = dir.join("out");
        let _ = disccraft_build::build(
            &session.project,
            &disccraft_build::BuildOptions {
                output: disccraft_build::OutputKind::Folder,
                path: out.clone(),
                cache: None,
                audio_language: None,
                project_cache: None,
            },
        )?;
        let path = out.to_string_lossy();
        let at = |state: &Value| {
            (
                state
                    .pointer("/location/title/title")
                    .and_then(Value::as_u64),
                state
                    .pointer("/location/title/chapter")
                    .and_then(Value::as_u64),
            )
        };
        for (level, variant, second_plays) in
            [(None, 0, true), (Some(8), 0, true), (Some(4), 1, false)]
        {
            let params = level.map_or_else(
                || json!({ "path": path }),
                |level| json!({ "path": path, "parentalLevel": level }),
            );
            let state = session.execute("preview.open", &params)?;
            assert_eq!(
                (at(&state), state.get("variant")),
                ((Some(1), Some(1)), Some(&json!(variant))),
                "level {level:?}"
            );
            let state = session.execute("preview.key", &json!({ "key": "finish" }))?;
            let expected = if second_plays {
                (Some(2), Some(1))
            } else {
                (None, None)
            };
            assert_eq!(at(&state), expected, "level {level:?}");
        }
        Ok(())
    }

    /// M6.1657: the keys a title or a menu prohibits do nothing in a Blu-ray's preview, the project's as the built disc's:
    /// before, the built disc went to the title menu, opened the pop-up menu and pressed the buttons, and the project
    /// opened a title's pop-up menu and pressed its buttons.
    #[test]
    fn a_blurays_prohibited_keys_do_nothing_in_the_preview() -> Result<(), Box<dyn Error>> {
        use disccraft_project::{DiscKind, Link, UserOp};
        let videos = disccraft_test_support::TempDir::new("prohibited-video")?;
        let video = videos.join("video.m2v");
        disccraft_test_support::made::video(&video)?;
        let dir = disccraft_test_support::TempDir::new("prohibited-bd")?;
        let mut wrong = Vec::new();
        // Whether it starts in the title (else in the menu), what that prohibits, the keys pressed first, and those that
        // do nothing then.
        let cases: [(bool, &[UserOp], &[&str], &[&str]); 3] = [
            (
                true,
                &[UserOp::TitleMenu, UserOp::RootMenu],
                &[],
                &["title", "menu", "popup"],
            ),
            (
                true,
                &[UserOp::TitleMenu, UserOp::ButtonSelect],
                &["popup"],
                &["down", "enter", "2", "title"],
            ),
            (
                false,
                &[UserOp::TitleMenu, UserOp::ButtonSelect],
                &[],
                &["down", "enter", "2", "title"],
            ),
        ];
        for (index, (in_title, prohibited, first, keys)) in cases.into_iter().enumerate() {
            let mut session = Session::new();
            let p = &mut session.project;
            p.settings.kind = DiscKind::BluRay;
            let asset = p.add_asset(&video)?;
            let timeline = p.add_timeline(asset, None)?;
            let to = |id| Link::Menu { id, button: None };
            let mut menus = Vec::new();
            for name in ["Top", "Popup", "Other"] {
                let menu = p.add_menu(Some(name.to_owned()))?;
                p.menus.get_mut(&menu).ok_or("menu")?.buttons.clear();
                menus.push(menu);
            }
            let [top, popup, other] = menus[..] else {
                return Err("menus".into());
            };
            for menu in [top, popup] {
                for button in ["One", "Two"] {
                    p.add_button(menu, button.to_owned(), None, to(other))?;
                }
            }
            p.menus.get_mut(&popup).ok_or("menu")?.popup = true;
            let play = Link::Timeline {
                id: timeline,
                chapter: 0,
            };
            p.add_button(other, "Play".to_owned(), None, play.clone())?;
            p.timeline_mut(timeline).ok_or("timeline")?.menu_remote = to(popup);
            if in_title {
                p.timeline_mut(timeline).ok_or("timeline")?.prohibited_ops = prohibited.to_vec();
            } else {
                p.menus.get_mut(&top).ok_or("menu")?.prohibited_ops = prohibited.to_vec();
            }
            p.settings.first_play = if in_title { play } else { to(top) };
            p.settings.title_remote = to(other);
            let out = dir.join(format!("disc{index}"));
            let _ = disccraft_build::build(
                &session.project,
                &disccraft_build::BuildOptions {
                    output: disccraft_build::OutputKind::Folder,
                    path: out.clone(),
                    cache: None,
                    audio_language: None,
                    project_cache: None,
                },
            )?;
            for open in [json!({}), json!({ "path": out.to_string_lossy() })] {
                for key in keys {
                    let mut state = session.execute("preview.open", &open)?;
                    for key in first {
                        state = session.execute("preview.key", &json!({ "key": key }))?;
                    }
                    let place =
                        |state: &Value| ["location", "popup"].map(|name| state.get(name).cloned());
                    let before = place(&state);
                    assert_eq!(
                        before[1].as_ref().is_some_and(|popup| !popup.is_null()),
                        !first.is_empty(),
                        "{state}"
                    );
                    let after = place(&session.execute("preview.key", &json!({ "key": key }))?);
                    if after != before {
                        let from = if open.get("path").is_some() {
                            "disc"
                        } else {
                            "project"
                        };
                        wrong.push(format!("{index} {from} {key}"));
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:?}");
        Ok(())
    }

    /// The project of `session` built into `out`, and what opens the preview of the project and of that disc.
    fn project_and_disc(
        session: &Session,
        out: &std::path::Path,
    ) -> Result<[(&'static str, Value); 2], Box<dyn Error>> {
        let _ = disccraft_build::build(
            &session.project,
            &disccraft_build::BuildOptions {
                output: disccraft_build::OutputKind::Folder,
                path: out.to_owned(),
                cache: None,
                audio_language: None,
                project_cache: None,
            },
        )?;
        let disc = json!({ "path": out.to_string_lossy() });
        Ok([("project", json!({})), ("disc", disc)])
    }

    /// M6.1659: the chapter, audio and subtitle keys, and the Menu key that goes back to the title, do nothing where the
    /// disc prohibits them, in a project's preview as in its disc's, and the state tells what it prohibits; what the
    /// player does by itself still happens. Before, they all worked. (M6.1680: the Menu key in a menu goes back to the
    /// title in the project's preview only; a built DVD's does what its navigation does, [`the_menu_key_in_a_built_dvds_menu_is_the_discs`].)
    #[test]
    fn prohibited_chapters_and_streams_do_nothing_in_the_preview() -> Result<(), Box<dyn Error>> {
        use disccraft_project::{DiscKind, Link, Tick, UserOp};
        let videos = disccraft_test_support::TempDir::new("prohibited-keys-video")?;
        let video = videos.join("video.m2v");
        disccraft_test_support::made::video(&video)?;
        let dir = disccraft_test_support::TempDir::new("prohibited-keys")?;
        let keys = [
            ("preview.key", json!({ "key": "next" })),
            ("preview.key", json!({ "key": "previous" })),
            ("preview.chapter", json!({ "chapter": 3 })),
            ("preview.streams", json!({ "audio": 2 })),
            ("preview.streams", json!({ "subtitle": 2 })),
        ];
        let ops = [
            UserOp::NextChapter,
            UserOp::PreviousChapter,
            UserOp::ChapterPlay,
            UserOp::AudioChange,
            UserOp::SubtitleChange,
        ];
        let mut wrong = Vec::new();
        for kind in [DiscKind::Dvd, DiscKind::BluRay] {
            for prohibited in [false, true] {
                let mut session = Session::new();
                let p = &mut session.project;
                p.settings.kind = kind;
                let asset = p.add_asset(&video)?;
                let timeline = p.add_timeline(asset, None)?;
                for second in [2, 4] {
                    p.add_chapter(timeline, Tick(second * 254_016_000_000), None)?;
                }
                let menu = p.add_menu(Some("Menu".to_owned()))?;
                p.menus.get_mut(&menu).ok_or("menu")?.buttons.clear();
                let play = Link::Timeline {
                    id: timeline,
                    chapter: 1,
                };
                p.add_button(menu, "Play".to_owned(), None, play.clone())?;
                let to_menu = Link::Menu {
                    id: menu,
                    button: None,
                };
                p.settings.first_play = play;
                p.settings.title_remote = to_menu.clone();
                if kind == DiscKind::Dvd {
                    p.timeline_mut(timeline).ok_or("timeline")?.menu_remote = to_menu;
                }
                if prohibited {
                    p.timeline_mut(timeline).ok_or("timeline")?.prohibited_ops = ops.to_vec();
                    p.menus.get_mut(&menu).ok_or("menu")?.prohibited_ops = vec![UserOp::Resume];
                }
                let out = dir.join(format!("{kind:?}-{prohibited}"));
                for (from, open) in project_and_disc(&session, &out)? {
                    let place = |state: &Value| {
                        ["location", "audio", "subtitle"].map(|name| state.get(name).cloned())
                    };
                    let mut check = |what: String, moved: bool, expected: bool| {
                        if moved != expected {
                            wrong.push(format!("{kind:?} {from} prohibited={prohibited} {what}"));
                        }
                    };
                    for (command, params) in &keys {
                        let before = session.execute("preview.open", &open)?;
                        let named = before.get("prohibited").and_then(Value::as_array);
                        let named = named.is_some_and(|names| {
                            ops.iter().all(|op| names.contains(&json!(op.name())))
                        });
                        check("the state".to_owned(), named, prohibited);
                        let after = session.execute(command, params)?;
                        let moved = place(&after) != place(&before);
                        check(format!("{command} {params}"), moved, !prohibited);
                        if *command != "preview.key" {
                            let mut params = params.clone();
                            params["player"] = json!(true);
                            let after = session.execute(command, &params)?;
                            let moved = place(&after) != place(&before);
                            check(format!("{command} {params}"), moved, true);
                        }
                    }
                    if kind == DiscKind::Dvd {
                        let _ = session.execute("preview.open", &open)?;
                        let menu = session.execute("preview.key", &json!({ "key": "menu" }))?;
                        assert!(menu.pointer("/location/menu").is_some(), "{menu}");
                        let back = session.execute("preview.key", &json!({ "key": "menu" }))?;
                        let moved = place(&back) != place(&menu);
                        check(
                            "back to the title".to_owned(),
                            moved,
                            !prohibited && from == "project",
                        );
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
        Ok(())
    }

    /// M6.1659: a pop-up menu's own prohibition of selecting buttons is not on the disc (which has only the title's), and
    /// does not hold in a project's preview either: before, the arrows and Enter did nothing there.
    #[test]
    fn a_popup_menus_own_prohibition_is_not_the_discs() -> Result<(), Box<dyn Error>> {
        use disccraft_project::{DiscKind, Link, UserOp};
        let videos = disccraft_test_support::TempDir::new("popup-own-video")?;
        let video = videos.join("video.m2v");
        disccraft_test_support::made::video(&video)?;
        let dir = disccraft_test_support::TempDir::new("popup-own")?;
        let mut session = Session::new();
        let p = &mut session.project;
        p.settings.kind = DiscKind::BluRay;
        let asset = p.add_asset(&video)?;
        let timeline = p.add_timeline(asset, None)?;
        let play = Link::Timeline {
            id: timeline,
            chapter: 0,
        };
        let main = p.add_menu(Some("Main".to_owned()))?;
        let popup = p.add_menu(Some("Popup".to_owned()))?;
        let to = |id| Link::Menu { id, button: None };
        for (menu, buttons) in [
            (main, vec![play.clone()]),
            (popup, vec![to(main), to(main)]),
        ] {
            p.menus.get_mut(&menu).ok_or("menu")?.buttons.clear();
            for (index, link) in buttons.into_iter().enumerate() {
                p.add_button(menu, format!("Button {index}"), None, link)?;
            }
        }
        let menu = p.menus.get_mut(&popup).ok_or("menu")?;
        menu.popup = true;
        menu.prohibited_ops = vec![UserOp::ButtonSelect];
        p.timeline_mut(timeline).ok_or("timeline")?.menu_remote = to(popup);
        p.settings.first_play = play;
        p.settings.title_remote = to(main);
        for (from, open) in project_and_disc(&session, &dir.join("disc"))? {
            let _ = session.execute("preview.open", &open)?;
            let mut at = Vec::new();
            for key in ["popup", "down", "enter"] {
                let state = session.execute("preview.key", &json!({ "key": key }))?;
                at.push(state.pointer("/popup/button").and_then(Value::as_u64));
            }
            assert_eq!(at, [Some(1), Some(2), None], "{from}");
        }
        Ok(())
    }

    /// M6.1744: the Title key of a Blu-ray without a menu whose Title button names nothing does nothing, in a project's
    /// preview as in its disc's, and the state says it is prohibited. Before, the disc played its first title again from
    /// the start. A Title button that names the first title still plays it.
    #[test]
    fn a_blurays_title_key_without_a_place_to_go_does_nothing() -> Result<(), Box<dyn Error>> {
        use disccraft_project::{DiscKind, Link, Tick, UserOp};
        let videos = disccraft_test_support::TempDir::new("no-top-menu-video")?;
        let video = videos.join("video.m2v");
        disccraft_test_support::made::video(&video)?;
        let dir = disccraft_test_support::TempDir::new("no-top-menu")?;
        let mut session = Session::new();
        let p = &mut session.project;
        p.settings.kind = DiscKind::BluRay;
        let asset = p.add_asset(&video)?;
        let timeline = p.add_timeline(asset, None)?;
        p.add_chapter(timeline, Tick(3 * 254_016_000_000), None)?;
        p.settings.first_play = Link::Timeline {
            id: timeline,
            chapter: 1,
        };
        let empty = p.add_playlist(None)?;
        let whole = Link::Timeline {
            id: timeline,
            chapter: 0,
        };
        let cases = [
            (Link::NotSet, true),
            // Nothing in it, so no title of the disc.
            (Link::Playlist { id: empty }, true),
            (Link::Playlist { id: 99 }, true),
            (Link::Slideshow { id: 99 }, true),
            (whole, false),
        ];
        for (index, (title_remote, nowhere)) in cases.into_iter().enumerate() {
            session.project.settings.title_remote = title_remote;
            for (from, open) in project_and_disc(&session, &dir.join(format!("disc{index}")))? {
                let before = session.execute("preview.open", &open)?;
                let prohibited = before.get("prohibited").and_then(Value::as_array);
                let named = prohibited
                    .is_some_and(|names| names.contains(&json!(UserOp::TitleMenu.name())));
                assert_eq!(named, nowhere, "{index} {from}: {before}");
                let after = session.execute("preview.key", &json!({ "key": "title" }))?;
                let chapter = |state: &Value| state.pointer("/location/title/chapter").cloned();
                assert_eq!(chapter(&before), Some(json!(2)), "{index} {from}");
                let expected = if nowhere { 2 } else { 1 };
                assert_eq!(chapter(&after), Some(json!(expected)), "{index} {from}");
            }
        }
        Ok(())
    }

    /// M6.1746: a Blu-ray's links to a chapter playlist without an entry and to a playlist without an item, which make no
    /// title of the disc, go in the project's preview where they go on the disc: the Title key to the first menu (or
    /// nowhere), a button nowhere, and from the first play and an end action the disc stops; a playlist plays its other items.
    /// Before, a project with a chapter playlist without an entry did not open, and the Title key to an empty playlist
    /// stopped. A Title button that is not set goes to the first menu, on a DVD too.
    #[test]
    fn a_link_to_an_empty_list_goes_where_the_disc_does() -> Result<(), Box<dyn Error>> {
        use disccraft_project::{DiscKind, Link, PlaylistItem, Tick};
        let videos = disccraft_test_support::TempDir::new("empty-lists-video")?;
        let video = videos.join("video.m2v");
        disccraft_test_support::made::video(&video)?;
        let dir = disccraft_test_support::TempDir::new("empty-lists")?;
        let menu = |button: u64, pgcn: u64| json!({ "menu": { "button": button, "pgcn": pgcn } });
        let title =
            |title: u64, chapter: u64| json!({ "title": { "title": title, "chapter": chapter } });
        let mut wrong = Vec::new();
        for (kind, with_menus) in [
            (DiscKind::BluRay, false),
            (DiscKind::BluRay, true),
            (DiscKind::Dvd, true),
        ] {
            let blu_ray = kind == DiscKind::BluRay;
            let mut project = disccraft_project::Project::default();
            let p = &mut project;
            p.settings.kind = kind;
            let asset = p.add_asset(&video)?;
            let film = p.add_timeline(asset, None)?;
            p.add_chapter(film, Tick(3 * 254_016_000_000), None)?;
            let other = p.add_timeline(asset, None)?;
            let play = |id, chapter| Link::Timeline { id, chapter };
            p.settings.first_play = play(film, 1);
            let mut second = None;
            if with_menus {
                for name in ["First", "Second"] {
                    let id = p.add_menu(Some(name.to_owned()))?;
                    p.menus.get_mut(&id).ok_or("menu")?.buttons.clear();
                    p.add_button(id, "Play".to_owned(), None, play(other, 0))?;
                    second = Some(id);
                }
            }
            let mut links = vec![(Link::NotSet, None)];
            if blu_ray {
                let entries = p.add_chapter_playlist(film, None)?;
                let nothing = PlaylistItem::ChapterPlaylist(entries);
                links.push((Link::chapter_playlist(entries), None));
                for (items, goes) in [
                    (vec![], None),
                    (vec![nothing], Some(title(2, 1))),
                    (
                        vec![nothing, PlaylistItem::Timeline(other)],
                        Some(title(2, 1)),
                    ),
                ] {
                    let id = p.add_playlist(None)?;
                    let list = p.playlists.get_mut(&id).ok_or("playlist")?;
                    list.items = items;
                    list.end_action = play(other, 0);
                    links.push((Link::Playlist { id }, goes));
                }
            }
            for (number, (link, goes)) in links.into_iter().enumerate() {
                for place in ["title", "first", "end", "button"] {
                    // (What is not set there is another matter.)
                    if place != "title" && link == Link::NotSet || place == "button" && !with_menus
                    {
                        continue;
                    }
                    let mut session = Session::new();
                    session.project = project.clone();
                    let p = &mut session.project;
                    let (keys, nowhere): (&[&str], Value) = match (place, second) {
                        ("title", _) => {
                            p.settings.title_remote = link.clone();
                            let first = if with_menus { menu(1, 1) } else { title(1, 2) };
                            (&["title"], first)
                        }
                        ("button", Some(second)) => {
                            p.add_button(second, "Empty".to_owned(), None, link.clone())?;
                            p.settings.first_play = Link::Menu {
                                id: second,
                                button: None,
                            };
                            (&["2"], menu(2, 2))
                        }
                        ("end", _) => {
                            p.timeline_mut(film).ok_or("timeline")?.end_action = link.clone();
                            (&["finish"], json!("stopped"))
                        }
                        _ => {
                            p.settings.first_play = link.clone();
                            (&[], json!("stopped"))
                        }
                    };
                    let expected = goes.clone().unwrap_or(nowhere);
                    let out = dir.join(format!("{kind:?}{with_menus}{number}{place}"));
                    for (from, open) in project_and_disc(&session, &out)? {
                        let mut state = session.execute("preview.open", &open);
                        for key in keys {
                            if state.is_ok() {
                                state = session.execute("preview.key", &json!({ "key": key }));
                            }
                        }
                        let at = state.map(|state| state.get("location").cloned());
                        if at != Ok(Some(expected.clone())) {
                            wrong.push(format!(
                                "{kind:?}, menus {with_menus}, {link:?}, {place}, {from}: {at:?}, not {expected}"
                            ));
                        }
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
        Ok(())
    }

    /// M6.1659: where a Resume button goes after the Title key in a menu of a Blu-ray, in a project's preview as in its
    /// disc's, and as VLC plays the disc: back to that menu, on the button that was selected; a title that a link starts
    /// from its beginning makes the player forget it, and one that a link starts at a later chapter does not. M6.1680:
    /// the title's end calls the menu it goes to (one shown until a button is pressed), and Resume then plays the title
    /// from its start, whatever was left before (before, the menu stayed, or the Title key's menu came back).
    #[test]
    fn a_blurays_resume_goes_back_to_the_menu() -> Result<(), Box<dyn Error>> {
        use disccraft_project::{DiscKind, Link, Tick};
        let videos = disccraft_test_support::TempDir::new("resume-menu-video")?;
        let video = videos.join("video.m2v");
        disccraft_test_support::made::video(&video)?;
        let dir = disccraft_test_support::TempDir::new("resume-menu")?;
        let mut session = Session::new();
        let p = &mut session.project;
        p.settings.kind = DiscKind::BluRay;
        let asset = p.add_asset(&video)?;
        let timeline = p.add_timeline(asset, None)?;
        p.add_chapter(timeline, Tick(3 * 254_016_000_000), None)?;
        let play = |chapter| Link::Timeline {
            id: timeline,
            chapter,
        };
        let main = p.add_menu(Some("Main".to_owned()))?;
        let languages = p.add_menu(Some("Languages".to_owned()))?;
        let to = |id| Link::Menu { id, button: None };
        for (menu, buttons) in [
            (main, vec![play(0), to(languages), play(1)]),
            (languages, vec![Link::Resume, to(main)]),
        ] {
            p.menus.get_mut(&menu).ok_or("menu")?.buttons.clear();
            for (index, link) in buttons.into_iter().enumerate() {
                p.add_button(menu, format!("Button {index}"), None, link)?;
            }
        }
        p.settings.first_play = to(main);
        p.settings.title_remote = to(main);
        p.timeline_mut(timeline).ok_or("timeline")?.end_action = to(main);
        // The keys, and the menu and button (else the title and chapter) they lead to.
        let menu = |pgcn: u64, button: u64| json!({ "menu": { "pgcn": pgcn, "button": button } });
        let title = |chapter: u64| json!({ "title": { "title": 1, "chapter": chapter } });
        let cases: [(&[&str], Value); 10] = [
            (&["title", "2", "1"], menu(1, 1)),
            (&["down", "title", "2", "1"], menu(1, 2)),
            (&["1", "title", "2", "1"], title(1)),
            (&["1", "title", "2", "title", "2", "1"], menu(2, 1)),
            (&["1", "title", "2", "down", "title", "2", "1"], menu(2, 2)),
            (&["2", "title", "2", "1"], menu(2, 1)),
            // A title that plays to its end.
            (&["1", "title", "1", "finish", "2", "1"], title(1)),
            (&["title", "1", "finish", "2", "1"], title(1)),
            (&["1", "title", "3", "finish", "2", "1"], title(1)),
            (&["title", "3", "finish", "2", "1"], title(1)),
        ];
        let mut wrong = Vec::new();
        for (from, open) in project_and_disc(&session, &dir.join("disc"))? {
            for (keys, expected) in &cases {
                let mut state = session.execute("preview.open", &open)?;
                for key in *keys {
                    state = session.execute("preview.key", &json!({ "key": key }))?;
                }
                let at = state.get("location");
                if at != Some(expected) {
                    wrong.push(format!("{from} {keys:?}: {at:?}, not {expected}"));
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
        Ok(())
    }

    /// M6.1680: on a Blu-ray, a timeline's or a slideshow's end, or a chapter's, that goes to a menu shown until a button
    /// is pressed calls it, and Resume there plays the title again from its start, as on a DVD (M6.1668) and in Encore
    /// CS6's project preview (the user's choice of 2026-12-30), in a project's preview as in its disc's (as VLC plays the
    /// disc): also from a later chapter, through the last menu, and round and round. What does not change: Resume after
    /// the Title key goes on where it was left, also after another title's end called a menu and a button went on to
    /// that title; a menu that can end by itself, what replaces the title's end action (an override) and a project
    /// playlist's end are jumped to (Resume does nothing there). Before, Resume did nothing after a title's end.
    #[test]
    fn a_blurays_title_end_calls_its_menu() -> Result<(), Box<dyn Error>> {
        use disccraft_project::{DiscKind, Link, Tick};
        let videos = disccraft_test_support::TempDir::new("end-calls-video")?;
        let video = videos.join("video.m2v");
        disccraft_test_support::made::video(&video)?;
        let dir = disccraft_test_support::TempDir::new("end-calls")?;
        let menu = |pgcn: u64, button: u64| json!({ "menu": { "pgcn": pgcn, "button": button } });
        let title =
            |title: u64, chapter: u64| json!({ "title": { "title": title, "chapter": chapter } });
        let mut wrong = Vec::new();
        for chapter_end in [false, true] {
            let mut session = Session::new();
            let p = &mut session.project;
            p.settings.kind = DiscKind::BluRay;
            let asset = p.add_asset(&video)?;
            let [one, two, three] = [
                p.add_timeline(asset, None)?,
                p.add_timeline(asset, None)?,
                p.add_timeline(asset, None)?,
            ];
            p.add_chapter(one, Tick(3 * 254_016_000_000), None)?;
            let play = |id, chapter| Link::Timeline { id, chapter };
            let main = p.add_menu(Some("Main".to_owned()))?;
            let languages = p.add_menu(Some("Languages".to_owned()))?;
            let timed = p.add_menu(Some("Timed".to_owned()))?;
            let to = |id| Link::Menu { id, button: None };
            let list = p.add_playlist(Some("List".to_owned()))?;
            p.add_playlist_item(list, one)?;
            for (menu, buttons) in [
                (
                    main,
                    vec![
                        play(one, 0),
                        play(one, 1),
                        play(two, 0),
                        to(languages),
                        Link::Playlist { id: list },
                        play(three, 0),
                    ],
                ),
                (languages, vec![Link::Resume, to(main), play(three, 0)]),
                (timed, vec![Link::Resume, to(main)]),
            ] {
                p.menus.get_mut(&menu).ok_or("menu")?.buttons.clear();
                for (index, link) in buttons.into_iter().enumerate() {
                    p.add_button(menu, format!("Button {index}"), None, link)?;
                }
            }
            p.settings.first_play = to(main);
            p.settings.title_remote = to(main);
            p.playlists.get_mut(&list).ok_or("playlist")?.end_action = to(languages);
            if chapter_end {
                // The first chapter's end goes to the menu, the title's to the last menu (none ends by itself).
                p.timeline_mut(one).ok_or("timeline")?.chapters[0].end_action = to(languages);
                p.timeline_mut(one).ok_or("timeline")?.end_action = to(main);
                p.timeline_mut(three).ok_or("timeline")?.end_action = Link::LastMenu;
                // Button 3 of the main menu plays the second timeline with an override to the menu.
                let button = &mut p.menus.get_mut(&main).ok_or("menu")?.buttons[2];
                button.override_link = Some(to(languages));
            } else {
                p.timeline_mut(one).ok_or("timeline")?.end_action = to(languages);
                // A menu shown for a time that then stops: its object ends by itself.
                let found = p.menus.get_mut(&timed).ok_or("menu")?;
                (found.duration_seconds, found.end_action) = (Some(30), Link::Stop);
                p.timeline_mut(two).ok_or("timeline")?.end_action = to(timed);
            }
            let cases: Vec<(&[&str], Value)> = if chapter_end {
                vec![
                    // The first chapter's end, and the title's from its second chapter.
                    (&["1", "finish", "1"], title(1, 1)),
                    (&["2", "finish", "4", "1"], title(1, 1)),
                    (&["2", "title", "4", "1"], title(1, 2)),
                    // Through the last menu.
                    (&["4", "3", "finish", "1"], title(3, 1)),
                    (&["4", "3", "finish", "1", "finish", "1"], title(3, 1)),
                    // An override's menu, and a project playlist's end.
                    (&["3", "finish", "1"], menu(2, 1)),
                    (&["5", "finish", "1"], menu(2, 1)),
                ]
            } else {
                vec![
                    (&["1", "finish", "1"], title(1, 1)),
                    (&["2", "finish", "1"], title(1, 1)),
                    (
                        &["1", "finish", "1", "finish", "1", "finish", "1"],
                        title(1, 1),
                    ),
                    (&["1", "finish", "1", "finish", "1", "finish"], menu(2, 1)),
                    (&["1", "next", "finish", "1"], title(1, 1)),
                    // The Title key still goes on where it was left.
                    (&["2", "title", "4", "1"], title(1, 2)),
                    (&["1", "finish", "2", "3", "title", "4", "1"], title(2, 1)),
                    (&["1", "finish", "2", "2", "title", "4", "1"], title(1, 2)),
                    // A menu that can end by itself is jumped to.
                    (&["3", "finish", "1"], menu(3, 1)),
                    (&["1", "finish", "2", "3", "finish", "1"], menu(3, 1)),
                ]
            };
            for (from, open) in
                project_and_disc(&session, &dir.join(format!("disc-{chapter_end}")))?
            {
                for (keys, expected) in &cases {
                    let mut state = session.execute("preview.open", &open)?;
                    for key in *keys {
                        state = session.execute("preview.key", &json!({ "key": key }))?;
                    }
                    let at = state.get("location");
                    if at != Some(expected) {
                        wrong.push(format!(
                            "{from} chapter_end={chapter_end} {keys:?}: {at:?}, not {expected}"
                        ));
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
        Ok(())
    }

    /// M6.1680: the Menu key in a menu of a built DVD does what the disc's navigation does (the root menu of the title
    /// set of the title played last; DiscCraft's goes to the title's menu, which starts again, as VLC plays it:
    /// docs/encore-behavior.md 9.154, 9.156), and title 1's before a title has played, as with VLC; in a project's
    /// preview it goes back to the title, as Encore CS6's does, and does nothing before a title has played. Before, a
    /// built DVD's went back to the title too.
    #[test]
    fn the_menu_key_in_a_built_dvds_menu_is_the_discs() -> Result<(), Box<dyn Error>> {
        use disccraft_project::{DiscKind, Link};
        let videos = disccraft_test_support::TempDir::new("menu-key-video")?;
        let video = videos.join("video.m2v");
        disccraft_test_support::made::video(&video)?;
        let dir = disccraft_test_support::TempDir::new("menu-key")?;
        let mut session = Session::new();
        let p = &mut session.project;
        p.settings.kind = DiscKind::Dvd;
        let asset = p.add_asset(&video)?;
        let timeline = p.add_timeline(asset, None)?;
        let main = p.add_menu(Some("Main".to_owned()))?;
        let other = p.add_menu(Some("Other".to_owned()))?;
        let to = |id| Link::Menu { id, button: None };
        let play = Link::Timeline {
            id: timeline,
            chapter: 0,
        };
        for (menu, buttons) in [(main, vec![play, to(other)]), (other, vec![to(main)])] {
            p.menus.get_mut(&menu).ok_or("menu")?.buttons.clear();
            for (index, link) in buttons.into_iter().enumerate() {
                p.add_button(menu, format!("Button {index}"), None, link)?;
            }
        }
        p.settings.first_play = to(main);
        p.timeline_mut(timeline).ok_or("timeline")?.menu_remote = to(main);
        let menu = |pgcn: u64, button: u64| json!({ "menu": { "pgcn": pgcn, "button": button } });
        let title = json!({ "title": { "title": 1, "chapter": 1 } });
        let mut wrong = Vec::new();
        for (from, open) in project_and_disc(&session, &dir.join("disc"))? {
            let disc = from == "disc";
            let cases: [(&[&str], Value); 4] = [
                (
                    &["1", "menu", "menu"],
                    if disc { menu(1, 1) } else { title.clone() },
                ),
                (
                    &["1", "menu", "2", "menu"],
                    if disc { menu(1, 1) } else { title.clone() },
                ),
                // Nothing has played yet: on the disc, title 1's menu.
                (&["menu"], menu(1, 1)),
                (&["2", "menu"], if disc { menu(1, 1) } else { menu(2, 1) }),
            ];
            for (keys, expected) in &cases {
                let mut state = session.execute("preview.open", &open)?;
                for key in *keys {
                    state = session.execute("preview.key", &json!({ "key": key }))?;
                }
                let at = state.get("location");
                if at != Some(expected) {
                    wrong.push(format!("{from} {keys:?}: {at:?}, not {expected}"));
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
        Ok(())
    }

    /// A built Blu-ray opens in the preview through its own HDMV navigation, and reports where it is the way the
    /// screen draws it: the first menu (`pgcn` 1) with its buttons, the title (playlist 1) and its chapters, the
    /// title's pop-up menu (the second menu) over it. Uses the tests' video, made without ffmpeg (M6.1617: the one the
    /// Blu-ray tests make, when it was there).
    #[test]
    fn a_built_bluray_opens_in_the_preview() -> Result<(), Box<dyn Error>> {
        use disccraft_project::{DiscKind, Link, Tick};
        let videos = disccraft_test_support::TempDir::new("preview-video")?;
        let video = videos.join("video.m2v");
        disccraft_test_support::made::video(&video)?;
        let mut session = Session::new();
        let p = &mut session.project;
        p.settings.kind = DiscKind::BluRay;
        let asset = p.add_asset(&video)?;
        let timeline = p.add_timeline(asset, None)?;
        p.add_chapter(timeline, Tick(3 * 254_016_000_000), None)?;
        let top = p.add_menu(Some("Top".to_owned()))?;
        if let Some(menu) = p.menus.get_mut(&top) {
            menu.buttons.clear();
        }
        for chapter in [0, 1] {
            p.add_button(
                top,
                format!("Scene {chapter}"),
                None,
                Link::Timeline {
                    id: timeline,
                    chapter,
                },
            )?;
        }
        let popup = p.add_menu(Some("Popup".to_owned()))?;
        if let Some(menu) = p.menus.get_mut(&popup) {
            menu.buttons.clear();
            menu.popup = true;
        }
        p.add_button(
            popup,
            "Menu".to_owned(),
            None,
            Link::Menu {
                id: top,
                button: None,
            },
        )?;
        if let Some(found) = p.timeline_mut(timeline) {
            found.menu_remote = Link::Menu {
                id: popup,
                button: None,
            };
        }
        p.settings.first_play = Link::Menu {
            id: top,
            button: None,
        };
        p.settings.title_remote = Link::Menu {
            id: top,
            button: None,
        };
        // M6.631: the folder, and the image read in place, preview the same.
        let dir = disccraft_test_support::TempDir::new("preview-bd")?;
        for (output, out) in [
            (disccraft_build::OutputKind::Folder, dir.join("disc")),
            (disccraft_build::OutputKind::Iso, dir.join("disc.iso")),
        ] {
            let _ = disccraft_build::build(
                &session.project,
                &disccraft_build::BuildOptions {
                    output,
                    path: out.clone(),
                    cache: None,
                    audio_language: None,
                    project_cache: None,
                },
            )?;

            let state =
                session.execute("preview.open", &json!({ "path": out.to_string_lossy() }))?;
            assert_eq!(
                state.get("bluray").and_then(Value::as_bool),
                Some(true),
                "{output:?}"
            );
            assert_eq!(
                state.pointer("/location/menu/pgcn").and_then(Value::as_u64),
                Some(1)
            );
            assert_eq!(
                state
                    .pointer("/location/menu/button")
                    .and_then(Value::as_u64),
                Some(1)
            );
            let state = session.execute("preview.key", &json!({ "key": "down" }))?;
            assert_eq!(
                state
                    .pointer("/location/menu/button")
                    .and_then(Value::as_u64),
                Some(2)
            );
            let state = session.execute("preview.key", &json!({ "key": "enter" }))?;
            assert_eq!(
                state
                    .pointer("/location/title/title")
                    .and_then(Value::as_u64),
                Some(1)
            );
            assert_eq!(
                state
                    .pointer("/location/title/chapter")
                    .and_then(Value::as_u64),
                Some(2)
            );
            assert_eq!(
                state.get("popupAvailable").and_then(Value::as_bool),
                Some(true)
            );
            let state = session.execute("preview.key", &json!({ "key": "popup" }))?;
            assert_eq!(
                state.pointer("/popup/pgcn").and_then(Value::as_u64),
                Some(2)
            );
            assert_eq!(
                state.pointer("/popup/button").and_then(Value::as_u64),
                Some(1)
            );
            let state = session.execute("preview.key", &json!({ "key": "enter" }))?;
            assert_eq!(
                state.pointer("/location/menu/pgcn").and_then(Value::as_u64),
                Some(1)
            );
            assert_eq!(state.get("popup"), Some(&Value::Null));
            let state = session.execute("preview.chapter", &json!({ "chapter": 1 }));
            assert!(state.is_ok());
            let state = session.execute("preview.key", &json!({ "key": "title" }))?;
            assert_eq!(
                state.pointer("/location/menu/pgcn").and_then(Value::as_u64),
                Some(1)
            );
            // M6.1002: the digits: the menu's third button is not there, its second goes to the second chapter.
            let state = session.execute("preview.key", &json!({ "key": "3" }))?;
            assert_eq!(
                state.pointer("/location/menu/pgcn").and_then(Value::as_u64),
                Some(1)
            );
            let state = session.execute("preview.key", &json!({ "key": "2" }))?;
            assert_eq!(
                state
                    .pointer("/location/title/chapter")
                    .and_then(Value::as_u64),
                Some(2)
            );
        }
        Ok(())
    }

    /// M6.1621: the project of [`a_pop_up_closes_where_a_play_of_its_title_ends`]: a Blu-ray whose timeline (the tests' 6-second
    /// video, chapters at 2 and 4 seconds) plays first and has a pop-up menu (a button to each chapter) for its remote menu;
    /// the title key goes to the menu "Top" (a button to each of the first two chapters). `ends` sets the end actions, given
    /// that menu.
    fn pop_up_session(
        video: &std::path::Path,
        ends: fn(&mut disccraft_project::Timeline, disccraft_project::MenuId),
    ) -> Result<Session, Box<dyn Error>> {
        use disccraft_project::{DiscKind, Link, Tick};
        let mut session = Session::new();
        let p = &mut session.project;
        p.settings.kind = DiscKind::BluRay;
        let asset = p.add_asset(video)?;
        let timeline = p.add_timeline(asset, None)?;
        for seconds in [2, 4] {
            p.add_chapter(timeline, Tick(seconds * 254_016_000_000), None)?;
        }
        let top = p.add_menu(Some("Top".to_owned()))?;
        let popup = p.add_menu(Some("Scenes".to_owned()))?;
        for (menu, chapters) in [(top, 0..2), (popup, 0..3)] {
            if let Some(found) = p.menus.get_mut(&menu) {
                found.buttons.clear();
                found.popup = menu == popup;
            }
            for chapter in chapters {
                let to = Link::Timeline {
                    id: timeline,
                    chapter,
                };
                p.add_button(menu, format!("Scene {}", chapter + 1), None, to)?;
            }
        }
        if let Some(found) = p.timeline_mut(timeline) {
            found.menu_remote = Link::Menu {
                id: popup,
                button: None,
            };
            ends(found, top);
        }
        p.settings.first_play = Link::Timeline {
            id: timeline,
            chapter: 0,
        };
        p.settings.title_remote = Link::Menu {
            id: top,
            button: None,
        };
        Ok(session)
    }

    /// M6.1621: a Blu-ray's pop-up menu stays open over its title while the title plays on, by itself or by the chapter keys
    /// and the chapter number, and closes where a play of the title ends, as on the disc (a playlist begins with its pop-up
    /// menu closed): Next on the title's last chapter (its end action runs: the title again, or a menu), the end of a chapter
    /// with an end action of its own (the disc plays the title in parts), Finish. The preview of the project and that of the
    /// built disc alike. The project's kept it open there (from M6.849 and M6.1310): over the title played again, and on a
    /// menu, whose keys then went to the pop-up no longer shown (Down moved its highlight, not the menu's).
    #[test]
    fn a_pop_up_closes_where_a_play_of_its_title_ends() -> Result<(), Box<dyn Error>> {
        use disccraft_project::{Link, MenuId, Timeline};
        type Ends = fn(&mut Timeline, MenuId);
        let videos = disccraft_test_support::TempDir::new("preview-video")?;
        let video = videos.join("video.m2v");
        disccraft_test_support::made::video(&video)?;
        let dir = disccraft_test_support::TempDir::new("preview-pop-up-ends")?;
        let title = |chapter: u16| json!({ "title": { "title": 1, "chapter": chapter } });
        let menu = |button: u8| json!({ "menu": { "pgcn": 1, "button": button } });
        let key = |key: &str| ("preview.key", json!({ "key": key }));
        let to = |chapter: u16| ("preview.chapter", json!({ "chapter": chapter }));
        let into = |chapter: u16| {
            let params = json!({ "chapter": chapter, "played": true });
            ("preview.chapter", params)
        };
        let again: Ends = |timeline, _| {
            timeline.end_action = Link::Timeline {
                id: timeline.id,
                chapter: 0,
            };
        };
        let to_top: Ends = |timeline, top| {
            timeline.end_action = Link::Menu {
                id: top,
                button: None,
            };
        };
        let second_to_top: Ends = |timeline, top| {
            if let Some(chapter) = timeline.chapters.get_mut(1) {
                chapter.end_action = Link::Menu {
                    id: top,
                    button: None,
                };
            }
        };
        let second_again: Ends = |timeline, _| {
            let id = timeline.id;
            if let Some(chapter) = timeline.chapters.get_mut(1) {
                chapter.end_action = Link::Timeline { id, chapter: 0 };
            }
        };
        // (Each step: what is done, and then where the preview is and whether the pop-up is open.)
        let scenarios = [
            (
                "the title's end action plays it again",
                again,
                vec![
                    (key("popup"), title(1), true),
                    (key("next"), title(2), true),
                    (key("previous"), title(1), true),
                    (into(2), title(2), true),
                    (to(3), title(3), true),
                    (key("next"), title(1), false),
                    (key("popup"), title(1), true),
                    (into(3), title(3), true),
                    (key("finish"), title(1), false),
                ],
            ),
            (
                "the title's end action goes to a menu",
                to_top,
                vec![
                    (to(3), title(3), false),
                    (key("popup"), title(3), true),
                    (key("next"), menu(1), false),
                    (key("down"), menu(2), false),
                ],
            ),
            (
                "the second chapter's end action goes to a menu",
                second_to_top,
                vec![
                    (key("popup"), title(1), true),
                    (into(2), title(2), true),
                    (into(3), menu(1), false),
                    (key("down"), menu(2), false),
                ],
            ),
            (
                "the second chapter's end action plays the title again",
                second_again,
                vec![
                    (key("popup"), title(1), true),
                    (key("next"), title(2), true),
                    (into(3), title(1), false),
                    (key("popup"), title(1), true),
                ],
            ),
        ];
        let mut wrong = Vec::new();
        for (index, (name, ends, steps)) in scenarios.into_iter().enumerate() {
            let mut session = pop_up_session(&video, ends)?;
            let disc = dir.join(format!("disc-{index}"));
            let _ = disccraft_build::build(
                &session.project,
                &disccraft_build::BuildOptions {
                    output: disccraft_build::OutputKind::Folder,
                    path: disc.clone(),
                    cache: None,
                    audio_language: None,
                    project_cache: None,
                },
            )?;
            let built = json!({ "path": disc.to_string_lossy() });
            for (preview, opened) in [("the project", json!({})), ("the built disc", built)] {
                let state = session.execute("preview.open", &opened)?;
                assert_eq!(state.get("location"), Some(&title(1)), "{name}, {preview}");
                for (step, ((command, params), at, open)) in steps.iter().enumerate() {
                    let state = session.execute(command, params)?;
                    let popup = state.get("popup").is_some_and(|popup| !popup.is_null());
                    let location = state.get("location").cloned().unwrap_or_default();
                    if (&location, popup) != (at, *open) {
                        let how = if popup { "pop-up open" } else { "closed" };
                        wrong.push(format!(
                            "{name}, {preview}: step {step} ({command} {params}): {location} {how}"
                        ));
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
        Ok(())
    }

    /// M6.1651: on a built Blu-ray, Next on the last chapter of a part of a timeline that is not its last part (the
    /// disc plays the title in parts, after each chapter with an end action of its own: M6.1310) does nothing, as a
    /// player does (VLC, with Encore's disc as with DiscCraft's: encore-behavior.md 9.149); the title plays on in that
    /// chapter. Before, the part's playlist ended there and the chapter's end action ran (the title again from its
    /// start). On the title's last chapter Next still ends the title (M6.555: its end action, the menu). The project's
    /// preview goes on to the next chapter there, as a DVD does (the end action of a chapter is in the commands of its
    /// last cell). The project of [`a_pop_up_closes_where_a_play_of_its_title_ends`].
    #[test]
    fn next_on_a_parts_last_chapter_does_nothing_on_a_built_blu_ray() -> Result<(), Box<dyn Error>>
    {
        use disccraft_project::Link;
        let videos = disccraft_test_support::TempDir::new("preview-video")?;
        let video = videos.join("video.m2v");
        disccraft_test_support::made::video(&video)?;
        let dir = disccraft_test_support::TempDir::new("preview-part-next")?;
        let mut session = pop_up_session(&video, |timeline, top| {
            let id = timeline.id;
            if let Some(chapter) = timeline.chapters.get_mut(1) {
                chapter.end_action = Link::Timeline { id, chapter: 0 };
            }
            timeline.end_action = Link::Menu {
                id: top,
                button: None,
            };
        })?;
        let disc = dir.join("disc");
        let _ = disccraft_build::build(
            &session.project,
            &disccraft_build::BuildOptions {
                output: disccraft_build::OutputKind::Folder,
                path: disc.clone(),
                cache: None,
                audio_language: None,
                project_cache: None,
            },
        )?;
        let title = |chapter: u16| json!({ "title": { "title": 1, "chapter": chapter } });
        let menu = json!({ "menu": { "pgcn": 1, "button": 1 } });
        let built = json!({ "path": disc.to_string_lossy() });
        let mut wrong = Vec::new();
        for (preview, opened, after_the_part) in [
            ("the project", json!({}), title(3)),
            ("the built disc", built, title(2)),
        ] {
            let state = session.execute("preview.open", &opened)?;
            assert_eq!(state.get("location"), Some(&title(1)), "{preview}");
            // (The third chapter by the pop-up menu's third button: the built disc's chapter numbers stay in the part
            // that plays.)
            let steps = [
                ("next", title(2)),
                ("next", after_the_part.clone()),
                ("popup", after_the_part),
                ("3", title(3)),
                ("next", menu.clone()),
            ];
            for (step, (key, at)) in steps.iter().enumerate() {
                let state = session.execute("preview.key", &json!({ "key": key }))?;
                let location = state.get("location").cloned().unwrap_or_default();
                if &location != at {
                    wrong.push(format!("{preview}: step {step} ({key}): {location}"));
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
        Ok(())
    }

    /// M6.631: a built DVD image (an ISO, a DDP image's folder) opens in the preview read in place, as its folder
    /// does: the menu's first button, Down and Enter to the title's second chapter. Uses the tests' video, made without
    /// ffmpeg (M6.1617: the one the Blu-ray tests make, when it was there).
    #[test]
    fn a_built_dvd_image_opens_in_the_preview() -> Result<(), Box<dyn Error>> {
        use disccraft_project::{Link, Tick};
        let videos = disccraft_test_support::TempDir::new("preview-video")?;
        let video = videos.join("video.m2v");
        disccraft_test_support::made::video(&video)?;
        let mut session = Session::new();
        let p = &mut session.project;
        let asset = p.add_asset(&video)?;
        let timeline = p.add_timeline(asset, None)?;
        p.add_chapter(timeline, Tick(3 * 254_016_000_000), None)?;
        let top = p.add_menu(Some("Top".to_owned()))?;
        if let Some(menu) = p.menus.get_mut(&top) {
            menu.buttons.clear();
        }
        for chapter in [0, 1] {
            p.add_button(
                top,
                format!("Scene {chapter}"),
                None,
                Link::Timeline {
                    id: timeline,
                    chapter,
                },
            )?;
        }
        p.settings.first_play = Link::Menu {
            id: top,
            button: None,
        };
        let dir = disccraft_test_support::TempDir::new("preview-dvd-image")?;
        for (output, out) in [
            (disccraft_build::OutputKind::Folder, dir.join("disc")),
            (disccraft_build::OutputKind::Iso, dir.join("disc.iso")),
            (disccraft_build::OutputKind::Ddp, dir.join("ddp")),
        ] {
            let _ = disccraft_build::build(
                &session.project,
                &disccraft_build::BuildOptions {
                    output,
                    path: out.clone(),
                    cache: None,
                    audio_language: None,
                    project_cache: None,
                },
            )?;
            let state =
                session.execute("preview.open", &json!({ "path": out.to_string_lossy() }))?;
            assert_eq!(
                state.get("bluray").and_then(Value::as_bool),
                Some(false),
                "{output:?}"
            );
            assert_eq!(
                state
                    .pointer("/location/menu/button")
                    .and_then(Value::as_u64),
                Some(1),
                "{output:?}"
            );
            let _ = session.execute("preview.key", &json!({ "key": "down" }))?;
            let state = session.execute("preview.key", &json!({ "key": "enter" }))?;
            assert_eq!(
                state
                    .pointer("/location/title/title")
                    .and_then(Value::as_u64),
                Some(1),
                "{output:?}"
            );
            assert_eq!(
                state
                    .pointer("/location/title/chapter")
                    .and_then(Value::as_u64),
                Some(2),
                "{output:?}"
            );
        }
        // Not a disc: an error, not a crash.
        let noise = dir.join("noise.iso");
        std::fs::write(&noise, vec![7_u8; 2048 * 300])?;
        assert!(
            session
                .execute("preview.open", &json!({ "path": noise.to_string_lossy() }))
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn unknown_key_is_an_error() {
        let mut preview = Preview::default();
        assert!(preview.press("bogus").is_err());
    }

    #[test]
    fn close_resets_the_location() {
        let mut preview = Preview::default();
        preview.close();
        assert_eq!(preview.location(), Location::Stopped);
        assert!(!preview.is_open());
    }

    /// M6.1375: a button that leads to nothing and a menu without buttons do not stop the build, whose answer tells of the
    /// errors the disc has, and the preview plays them as the built disc does: on a DVD that button's menu comes up on its
    /// first button, on a Blu-ray it does nothing, and the Title Button leaves the menu without buttons.
    #[test]
    fn a_disc_with_errors_is_built_and_previews_the_same() -> Result<(), Box<dyn Error>> {
        use disccraft_project::{DiscKind, Link, Tick, TimelineId};
        let dir = disccraft_test_support::TempDir::new("preview-errors")?;
        let picture = dir.join("slide.png");
        {
            let mut encoder = png::Encoder::new(std::fs::File::create(&picture)?, 16, 16);
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            encoder
                .write_header()?
                .write_image_data(&[90; 16 * 16 * 3])?;
        }
        for kind in [DiscKind::Dvd, DiscKind::BluRay] {
            let mut session = Session::new();
            let project = &mut session.project;
            project.settings.kind = kind;
            let slide = project.add_asset(&picture)?;
            let show = project.add_slideshow(Some("Film".to_owned()))?;
            project.add_slide(show, slide, Tick(254_016_000_000))?;
            let main = project.add_menu(Some("Main".to_owned()))?;
            let bare = project.add_menu(Some("Bare".to_owned()))?;
            let to = |id| Link::Menu { id, button: None };
            let gone = Link::Timeline {
                id: TimelineId(99),
                chapter: 0,
            };
            for (label, link) in [
                ("Play", Link::Slideshow { id: show }),
                ("Gone", gone),
                ("Bare", to(bare)),
            ] {
                project.add_button(main, label.to_owned(), None, link)?;
            }
            project.settings.first_play = to(main);
            project.settings.title_remote = to(main);

            let out = dir.join(format!("{kind:?}"));
            let params = json!({ "output": "folder", "path": out.to_string_lossy() });
            let report = session.execute("build.start", &params)?;
            let problems = report.get("problems").and_then(Value::as_array);
            let codes: Vec<_> = problems
                .ok_or("problems")?
                .iter()
                .map(|problem| problem.get("code").and_then(Value::as_str))
                .collect();
            assert_eq!(codes, [Some("missingTarget")], "{kind:?}: {report}");

            let at =
                |pgcn: u16, button: u8| Some(json!({ "menu": { "pgcn": pgcn, "button": button } }));
            let after_gone = match kind {
                DiscKind::Dvd => at(1, 1),
                DiscKind::BluRay => at(1, 2),
            };
            for of in [json!({}), json!({ "path": out.to_string_lossy() })] {
                let press = |session: &mut Session, keys: &[&str]| {
                    let mut state = session.execute("preview.open", &of)?;
                    for key in keys {
                        state = session.execute("preview.key", &json!({ "key": key }))?;
                    }
                    Ok::<_, String>(state.get("location").cloned())
                };
                let place = press(&mut session, &["2"])?;
                assert_eq!(place, after_gone, "{kind:?} {of}");
                let place = press(&mut session, &["3"])?;
                let pgcn = place.as_ref().and_then(|at| at.pointer("/menu/pgcn"));
                assert_eq!(pgcn, Some(&json!(2)), "{kind:?} {of}: {place:?}");
                // Nothing to press there.
                let pressed = press(&mut session, &["3", "down", "enter"])?;
                assert_eq!(pressed, place, "{kind:?} {of}");
                let place = press(&mut session, &["3", "title"])?;
                assert_eq!(place, at(1, 1), "{kind:?} {of}");
            }
        }
        Ok(())
    }

    /// M6.1168: the preview opens a project with a slideshow whose picture is gone that nothing leads to (it refused it,
    /// though the disc is built without it): it counts the menus and the titles as they are on the disc, says what is left
    /// off, and starts at such an item when it is asked for. The built disc's numbers are the same ones (a built Blu-ray's
    /// menus were not found).
    #[test]
    fn what_is_left_off_the_disc_is_not_in_the_preview() -> Result<(), Box<dyn Error>> {
        use disccraft_project::{DiscKind, Link, Tick};
        let dir = disccraft_test_support::TempDir::new("preview-left-off")?;
        let picture = dir.join("slide.png");
        {
            let mut encoder = png::Encoder::new(std::fs::File::create(&picture)?, 16, 16);
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            encoder
                .write_header()?
                .write_image_data(&[90; 16 * 16 * 3])?;
        }
        for kind in [DiscKind::Dvd, DiscKind::BluRay] {
            let mut session = Session::new();
            session.project.settings.kind = kind;
            let gone = session.project.add_asset(&dir.join("gone.png"))?;
            let second = Tick(254_016_000_000);
            let unused = session.project.add_slideshow(Some("Unused".to_owned()))?;
            session.project.add_slide(unused, gone, second)?;
            let bare = session.project.add_menu(Some("Bare".to_owned()))?;
            let menu = session.project.menu_mut(bare).ok_or("menu")?;
            menu.background = disccraft_project::MenuBackground::image(gone);
            let main = session.project.add_menu(Some("Main".to_owned()))?;
            let slide = session.project.add_asset(&picture)?;
            let show = session.project.add_slideshow(Some("Film".to_owned()))?;
            session.project.add_slide(show, slide, second)?;
            let play = Link::Slideshow { id: show };
            session
                .project
                .add_button(main, "Play".to_owned(), None, play)?;
            session.project.settings.first_play = Link::Menu {
                id: main,
                button: None,
            };
            session.project.settings.title_remote = session.project.settings.first_play.clone();
            let first_menu = |session: &Session| {
                let disc = session.previewed()?;
                disc.menus.keys().next().copied()
            };
            let place = |state: &Value| state.get("location").cloned();
            let menu = Some(json!({ "menu": { "pgcn": 1, "button": 1 } }));
            let title = Some(json!({ "title": { "title": 1, "chapter": 1 } }));
            let left = json!([
                { "kind": "slideshow", "id": unused, "name": "Unused" },
                { "kind": "menu", "id": bare.0, "name": "Bare" },
            ]);

            let state = session.execute("preview.open", &json!({}))?;
            assert_eq!(state.get("leftOff"), Some(&left), "{kind:?}");
            assert_eq!(place(&state), menu, "{kind:?}");
            assert_eq!(first_menu(&session), Some(main));
            let state = session.execute("preview.key", &json!({ "key": "enter" }))?;
            assert_eq!(place(&state), title, "{kind:?}");
            assert_eq!(state.get("leftOff"), Some(&left));

            // From an item, by its id.
            let from = json!({ "from": { "slideshow": show } });
            assert_eq!(place(&session.execute("preview.open", &from)?), title);
            let from = json!({ "from": { "menu": main.0 } });
            assert_eq!(place(&session.execute("preview.open", &from)?), menu);
            // One that is left off the disc is there for it.
            let from = json!({ "from": { "menu": bare.0 } });
            let state = session.execute("preview.open", &from)?;
            assert_eq!(first_menu(&session), Some(bare), "{kind:?}");
            assert_eq!(
                state.pointer("/location/menu/pgcn"),
                Some(&json!(1)),
                "{kind:?}: {state}"
            );
            assert_eq!(state.get("leftOff"), Some(&left));
            let from = json!({ "from": { "slideshow": unused } });
            let state = session.execute("preview.open", &from)?;
            assert!(
                state.pointer("/location/title").is_some(),
                "{kind:?}: {state}"
            );
            for from in [json!({ "menu": 99 }), json!({ "disc": 1 }), json!(5)] {
                let open = session.execute("preview.open", &json!({ "from": from }));
                assert!(open.is_err(), "{from}");
            }

            let out = dir.join(format!("{kind:?}"));
            let _ = disccraft_build::build(
                &session.project,
                &disccraft_build::BuildOptions {
                    output: disccraft_build::OutputKind::Folder,
                    path: out.clone(),
                    cache: Some(dir.join("cache")),
                    audio_language: None,
                    project_cache: None,
                },
            )?;
            let _ = session.execute("preview.close", &json!({}))?;
            assert!(session.previewed().is_none());
            let path = json!({ "path": out.to_string_lossy() });
            let state = session.execute("preview.open", &path)?;
            assert_eq!(place(&state), menu, "{kind:?}: {state}");
            assert_eq!(first_menu(&session), Some(main));
            let state = session.execute("preview.key", &json!({ "key": "enter" }))?;
            assert_eq!(place(&state), title, "{kind:?}: {state}");
        }
        Ok(())
    }
}
