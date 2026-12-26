//! スライドショービューア（Encore と同じ形。[docs/ui-parity.md](../../../docs/ui-parity.md) §3.5）。
//!
//! 左の「スライド」にスライドをタイルで並べ、右の「スライドショーオプション」でオーディオとスライドの
//! デュレーション、スライドの追加を扱う。下端に全体のデュレーションを出す。

use crate::accessible::{Accessible as _, Item};
use crate::app::DiscCraftApp;
use crate::i18n::{tl, tlf};
use crate::timeline_view::ticks_to_seconds;
use crate::widgets::CraftMenuRows as _;
use crate::widgets::CraftTips as _;
use crate::widgets::CraftWidgets as _;

use disccraft_project::{AssetId, AssetKind, TransitionKind, format_time};
use egui::{Rect, Sense, Ui, vec2};

/// Where a slide's number and length start in its picture.
const SLIDE_TEXT_AT: egui::Vec2 = egui::vec2(4.0, 2.0);
/// The size of a slide's words.
const SLIDE_TEXT: f32 = 11.0;

/// スライドのタイルの大きさ。
const TILE: egui::Vec2 = egui::Vec2::new(132.0, 92.0);

/// M6.1280: what the slide tiles' context menu (Encore's) asked for, done for the slides it was opened on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SlideMenu {
    /// Transition ▸: the slides' own transition (`None`: the show's, "Match slideshow setting").
    Transition(Option<TransitionKind>),
    /// Copy Attributes: the slide's transition and Pan & Zoom, for Paste Attributes.
    CopyAttributes,
    /// Paste Attributes: those copied, into the slides.
    PasteAttributes,
    /// Clear: the slides are taken away.
    Clear,
    /// Edit Original: the slide's picture in the app that edits it.
    EditOriginal,
    /// Include Subtitle Clip: the slides' Create Subtitle, on (off when all of them have it).
    Subtitle,
    /// Manual Advance: the slides' own, on (off when all of them have it).
    ManualAdvance,
    /// Preview from Here: the Project Preview from the slide.
    Preview,
}

/// M6.1273: slides dragged in the slideshow viewer: the show and the slides' indices, in the show's order.
#[derive(Clone, Debug, PartialEq, Eq)]
struct DragSlides {
    show: u64,
    slides: Vec<usize>,
}

/// M6.1526: what a slideshow's time field holds: the length of a slide, or of a transition.
#[derive(Clone, Copy, Debug)]
pub(crate) enum ShowTime {
    /// Slide duration (the slideshow's, and a slide's own Duration): 0.5 seconds to 40 minutes typed.
    Slide,
    /// Transition duration (the slideshow's, and a slide's own): 0.1 to 10 seconds.
    Transition,
}

/// 右のオプションの幅。
const OPTIONS_WIDTH: f32 = 290.0;
/// The room of an audio file's name in the options, beside its number, its length and the ×.
const AUDIO_NAME_WIDTH: f32 = 130.0;

impl DiscCraftApp {
    /// スライドショービューア。
    pub(crate) fn slideshow_view(&mut self, ui: &mut Ui, id: u64) {
        let Some(slideshow) = self.session.project.slideshow(id).cloned() else {
            ui.label(tl!("Slideshow not found"));
            return;
        };

        let total = self.slideshow_ticks(id);

        ui.horizontal_top(|ui| {
            let slides_width = (ui.available_width() - OPTIONS_WIDTH - 12.0).max(TILE.x + 16.0);
            ui.allocate_ui(vec2(slides_width, ui.available_height()), |ui| {
                ui.vertical(|ui| {
                    ui.strong(tl!("Slides"));
                    self.slide_tiles(ui, id, &slideshow.slides);
                });
            });
            ui.divider();
            ui.vertical(|ui| {
                ui.set_width(OPTIONS_WIDTH);
                self.slideshow_options(ui, id, slideshow.audio);
            });
        });

        ui.divider();
        ui.label(tlf!(
            "Total duration: {time}",
            time = self.duration_text(ticks_to_seconds(total))
        ));
    }

    /// スライドのタイル（番号、絵、Encore と同じくインポイント）。押すと選び、プロパティがスライドのシートになる。
    /// 右クリックの 消去 か Delete で外す。M6.1276: as in Encore, Ctrl+click adds a slide to the chosen ones or takes it
    /// away, Shift+click chooses every slide from the first chosen to the last (the clicked one among them), a click on
    /// a chosen slide keeps the others (to drag them together), and a click off the tiles chooses none.
    fn slide_tiles(&mut self, ui: &mut Ui, id: u64, slides: &[disccraft_project::Slide]) {
        if slides.is_empty() {
            ui.label(tl!("Add images from the options on the right."));
            // M6.1280: pictures dragged from the Project panel are added here too.
            let area = ui.max_rect().intersect(ui.clip_rect());
            if let Some(added) = self.drop_pictures(ui, id, &[], area)
                && let Some(first) = added.first().copied()
            {
                self.choose_slides(id, first, &added);
                self.go_to_slide(ui.ctx(), id, first);
                self.selection = crate::app::Selection::Slideshow(id);
            }
            return;
        }

        let settings = self.session.project.settings.clone();
        let mut start = disccraft_project::Tick::ZERO;
        let lengths = self.slide_ticks(id);
        // M6.1290: whether the show is rendered, as last worked out (none yet: no line); M6.1300: tile by tile.
        let rendered: Vec<Option<bool>> = (0..slides.len())
            .map(|index| self.render_lines.rendered(id, index))
            .collect();
        // M6.1294: the show's transition, which a slide that matches it marks too.
        let default = self
            .session
            .project
            .slideshow(id)
            .map_or(TransitionKind::None, |show| show.transition);
        let tiles: Vec<Tile> = slides
            .iter()
            .zip(lengths)
            .enumerate()
            .map(|(index, (slide, length))| {
                let tile = Tile {
                    name: self.asset_name(slide.asset),
                    in_point: format_time(start, &settings),
                    texture: self.asset_thumbnail(ui.ctx(), slide.asset),
                    moves: slide.effect.is_some(),
                    transition: transition_out_of(slides, index, default),
                    line: rendered
                        .get(index)
                        .copied()
                        .flatten()
                        .filter(|_| has_render_line(slides, index, default)),
                };
                start = disccraft_project::Tick(start.0.saturating_add(length));
                tile
            })
            .collect();

        let focused = self
            .slide_focus
            .filter(|(show, _)| *show == id)
            .map(|(_, index)| index);
        let chosen = self.chosen_slides(id);
        // M6.1273: the Slides area, where slides let go of off the tiles go to the end (as in Encore). M6.1276: a click
        // there off the tiles chooses no slide (the tiles over it take their own clicks).
        let area = ui.max_rect().intersect(ui.clip_rect());
        let off_tiles = ui
            .interact(
                area,
                egui::Id::unique("disccraft slide area").with(id),
                Sense::click(),
            )
            .item(|| Item::area(tl!("Slides"), ""));
        let mut remove = None;
        // M6.1280: what the context menu asked for, and the slide it was opened on.
        let mut asked: Option<(usize, SlideMenu)> = None;
        let menu_state = SlideMenuState {
            slides,
            paste: self.slide_attributes.is_some(),
            whole_show_manual: self
                .session
                .project
                .slideshow(id)
                .is_some_and(|show| show.manual_advance),
        };
        let mut focus = None;
        let mut picked = None;
        // M6.1424: the tile clicked, which the Monitor goes to.
        let mut clicked = None;
        let mut places = Vec::with_capacity(tiles.len());
        let mut ids = Vec::with_capacity(tiles.len());
        // M6.1186: the tile that has the keyboard, which the slide keys go from.
        let mut keyboard = None;
        ui.horizontal_wrapped(|ui| {
            for (index, tile) in tiles.iter().enumerate() {
                let is_chosen = chosen.contains(&index);
                let response = slide_tile(ui, index, tile, is_chosen).item(|| {
                    let number = tlf!("Slide {n}", n = index.saturating_add(1));
                    let kind = crate::accessible::joined(&number, &tile.in_point);
                    let kind = if tile.moves {
                        crate::accessible::joined(&kind, tl!("Pan & Zoom"))
                    } else {
                        kind
                    };
                    // M6.1286: the transition out of it, which the tile's mark stands for.
                    let kind = match tile.transition {
                        Some(own) => crate::accessible::joined(&kind, transition_label(own)),
                        None => kind,
                    };
                    // M6.1290: what the line over it says.
                    let kind = match tile.line {
                        Some(true) => crate::accessible::joined(&kind, tl!("Rendered")),
                        Some(false) => crate::accessible::joined(&kind, tl!("Not rendered")),
                        None => kind,
                    };
                    Item::entry(&tile.name, &kind, is_chosen)
                });
                // M6.1273: a slide is dragged to another place in the show; M6.1276: a chosen one with the others
                // chosen, in the show's order.
                let dragged = if is_chosen {
                    chosen.clone()
                } else {
                    vec![index]
                };
                response.dnd_set_drag_payload(DragSlides {
                    show: id,
                    slides: dragged,
                });
                places.push(response.rect);
                ids.push(response.id);
                if response.has_focus() {
                    keyboard = Some(index);
                    crate::panel_keys::hold_arrows(&response);
                }
                if response.clicked() {
                    let modifiers = ui.input(|input| input.modifiers);
                    picked = Some(picked_slides(&chosen, index, modifiers));
                    clicked = Some(index);
                } else if crate::widgets::asks_menu(&response) && !is_chosen {
                    focus = Some(index);
                }
                // M6.1280: Encore's menu, for the chosen slides when it is opened on one of them (else for this one,
                // which it chooses).
                crate::widgets::context_menu(ui, &response, tl!("Slideshow"), |ui| {
                    let targets = if is_chosen {
                        chosen.clone()
                    } else {
                        vec![index]
                    };
                    if let Some(pick) = slide_menu(ui, &menu_state, &targets) {
                        asked = Some((index, pick));
                    }
                });
            }
        });
        // M6.1187: the tiles are one stop of Tab, on the chosen slide.
        let stop = crate::list_keys::Stop {
            list: egui::Id::unique("disccraft slide tiles").with(id),
            rows: &ids,
            focused: keyboard,
            chosen: focused,
        };
        let arrows = egui::EventFilter {
            horizontal_arrows: true,
            vertical_arrows: true,
            ..Default::default()
        };
        if crate::list_keys::one_stop(ui.ctx(), &stop, arrows) {
            keyboard = None;
        }
        // M6.1002: the arrows, Home, End, Page Up and Page Down choose a slide, and the viewer scrolls to it. M6.1186:
        // also from the tile that has the keyboard, which goes along.
        if let Some(index) =
            self.slide_by_key(ui.ctx(), &places, keyboard.or(focused), keyboard.is_some())
        {
            if let Some(place) = places.get(index) {
                ui.scroll_to_rect(*place, None);
            }
            if keyboard.is_some()
                && let Some(tile) = ids.get(index)
            {
                crate::panel_keys::give_arrows(ui.ctx(), *tile);
            }
            focus = Some(index);
        }
        if let Some(index) = focus {
            picked = Some(Some((index, vec![index])));
        }
        if let Some(moved) = self.drop_slides(ui, id, &places, area) {
            // M6.1437: and the Monitor goes to the first of them, as in Encore (a playback goes on from there).
            clicked = moved.first().copied();
            picked = Some(moved.first().map(|first| (*first, moved.clone())));
        }
        // M6.1280: pictures from the Project panel go in at the gap, and are chosen (as in Encore).
        if let Some(added) = self.drop_pictures(ui, id, &places, area) {
            clicked = added.first().copied();
            picked = Some(added.first().map(|first| (*first, added.clone())));
        }
        if off_tiles.clicked() && picked.is_none() && self.slide_focus.is_some() {
            picked = Some(None);
        }
        match picked {
            Some(Some((index, slides))) => {
                self.choose_slides(id, index, &slides);
                // The Properties panel follows: a slide clicked in the viewer shows its sheet (as in Encore), also
                // when something else, such as an asset in the Project panel, was selected before.
                self.selection = crate::app::Selection::Slideshow(id);
            }
            Some(None) => {
                self.slide_focus = None;
                self.slide_picks.clear();
            }
            None => {}
        }
        if let Some(index) = clicked {
            self.go_to_slide(ui.ctx(), id, index);
        }
        // Delete で選んだスライドを外す（入力欄にフォーカスがないとき）。M6.1276: all the chosen ones, in one step.
        if focused.is_some()
            && (keyboard.is_some() || !ui.ctx().egui_wants_keyboard_input())
            && ui.input(|i| i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace))
        {
            self.remove_chosen_slides();
            return;
        }

        if let Some((index, pick)) = asked {
            let targets = if chosen.contains(&index) {
                chosen.clone()
            } else {
                vec![index]
            };
            if pick == SlideMenu::Clear {
                remove = Some(index);
            } else {
                self.slide_menu_pick(id, index, &targets, pick);
            }
        }
        if let Some(index) = remove {
            // M6.1276: Clear on a chosen slide takes all the chosen ones (Encore's Remove Slides).
            if chosen.contains(&index) {
                self.remove_chosen_slides();
            } else {
                self.remove_slide(id, index);
                self.slide_focus = None;
                self.slide_picks.clear();
                self.slides_removed(id, index);
            }
        }
    }

    /// M6.1280: does what the slide tiles' context menu asked for (`pick`), opened on the slide at `index`, for the
    /// slides `targets` (the chosen ones, or that slide alone), each command for each slide in the same pass: one undo
    /// step, as in Encore.
    fn slide_menu_pick(&mut self, id: u64, index: usize, targets: &[usize], pick: SlideMenu) {
        let Some(show) = self.session.project.slideshow(id).cloned() else {
            return;
        };
        let slide_at = |at: usize| show.slides.get(at);
        match pick {
            SlideMenu::Transition(kind) => {
                // M6.1283: a slide's transition is the cut out of it: the last slide has none.
                let count = show.slides.len();
                for at in targets
                    .iter()
                    .copied()
                    .filter(|at| at.saturating_add(1) < count)
                {
                    if slide_at(at)
                        .is_some_and(|slide| slide.transition_out.map(|own| own.kind) != kind)
                    {
                        let _ = self.run_command(
                            "slideshow.setSlideTransition",
                            serde_json::json!({
                                "slideshow": id,
                                "slide": at,
                                "kind": kind.map(TransitionKind::as_str),
                            }),
                        );
                    }
                }
            }
            SlideMenu::CopyAttributes => {
                if let Some(slide) = slide_at(index) {
                    self.slide_attributes = Some(slide.attributes());
                }
            }
            SlideMenu::PasteAttributes => {
                if let Some(attributes) = self.slide_attributes {
                    let transition = attributes.transition.map(|transition| {
                        serde_json::json!({
                            "kind": transition.kind.as_str(),
                            "time": transition.duration.0,
                        })
                    });
                    let _ = self.run_command(
                        "slideshow.pasteAttributes",
                        serde_json::json!({
                            "slideshow": id,
                            "slides": targets,
                            "transition": transition,
                            // M6.1286: the options too, as Encore pastes them (its colour as it was copied).
                            "transitionOptions": serde_json::to_value(attributes.options).ok(),
                            "panZoom": attributes.pan_zoom,
                            "pan": attributes.values.pan.as_str(),
                            "zoom": attributes.values.zoom.as_str(),
                        }),
                    );
                }
            }
            SlideMenu::Clear => {}
            SlideMenu::EditOriginal => {
                if let Some(slide) = slide_at(index) {
                    self.edit_original(slide.asset);
                }
            }
            SlideMenu::Subtitle => {
                let wanted = !targets
                    .iter()
                    .all(|at| slide_at(*at).is_some_and(|slide| slide.subtitle));
                for at in targets.iter().copied() {
                    if slide_at(at).is_some_and(|slide| slide.subtitle != wanted) {
                        let _ = self.run_command(
                            "slideshow.setSlideSubtitle",
                            serde_json::json!({ "slideshow": id, "slide": at, "on": wanted }),
                        );
                    }
                }
            }
            SlideMenu::ManualAdvance => {
                let wanted = !targets
                    .iter()
                    .all(|at| slide_at(*at).is_some_and(|slide| slide.manual_advance));
                for at in targets.iter().copied() {
                    if slide_at(at).is_some_and(|slide| slide.manual_advance != wanted) {
                        let _ = self.run_command(
                            "slideshow.setManualAdvance",
                            serde_json::json!({ "slideshow": id, "slide": at, "manual": wanted }),
                        );
                    }
                }
            }
            SlideMenu::Preview => {
                // The show from the slide's chapter (the slides past a title's chapters share its last).
                let most = self.session.project.most_chapters().max(1);
                let chapter = index.saturating_add(1).min(most);
                self.open_project_preview(serde_json::json!({
                    "from": { "slideshow": id },
                    "chapter": chapter,
                }));
            }
        }
    }

    /// M6.1280: pictures dragged from the Project panel over the Slides `area` of show `id` (tiles at `places`): as in
    /// Encore, a line marks the gap they go to (off the tiles, after the last; on an empty show, the area is outlined)
    /// and letting go adds a slide for each picture there, in one step (`slideshow.addSlides`). The rows chosen with the
    /// dragged one go too, in the order they were chosen, and only the pictures among them (Encore adds no slide for a
    /// video or a sound, and does nothing when there is no picture). Returns the new slides, to choose them.
    fn drop_pictures(
        &mut self,
        ui: &Ui,
        id: u64,
        places: &[Rect],
        area: Rect,
    ) -> Option<Vec<usize>> {
        let dragged = egui::DragAndDrop::payload::<crate::project_panel::DragRow>(ui.ctx())?;
        let pointer = ui.ctx().pointer_latest_pos()?;
        if !area.contains(pointer) || !crate::widgets::uncovered(ui.ctx(), ui.layer_id(), pointer) {
            return None;
        }
        let pictures = self.dragged_pictures(dragged.0);
        if pictures.is_empty() {
            return None;
        }
        let stroke = egui::Stroke::new(
            crate::theme::THICK_LINE,
            ui.visuals().selection.stroke.color,
        );
        let painter = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            ui.scope_id().with("picture drop"),
        ));
        let gap = match slide_gap(places, pointer, ui.spacing().item_spacing.x) {
            Some((gap, mark)) => {
                painter.line_segment([mark.min, mark.max], stroke);
                gap
            }
            None => {
                let _ =
                    painter.rect_stroke(area.shrink(2.0), 0.0, stroke, egui::StrokeKind::Inside);
                0
            }
        };
        if !ui.input(|input| input.pointer.primary_released()) {
            return None;
        }
        let _ = egui::DragAndDrop::take_payload::<crate::project_panel::DragRow>(ui.ctx());
        let added = self.run_command(
            "slideshow.addSlides",
            serde_json::json!({"slideshow": id, "assets": pictures, "before": gap}),
        )?;
        let slides = added.get("slides").and_then(serde_json::Value::as_array)?;
        Some(
            slides
                .iter()
                .filter_map(serde_json::Value::as_u64)
                .filter_map(|index| usize::try_from(index).ok())
                .collect(),
        )
    }

    /// M6.1280: the pictures a drag of the Project panel's row `row` brings: the rows chosen with it (in the order they
    /// were chosen) when it is one of them, else it alone; only the pictures among them.
    fn dragged_pictures(&self, row: u64) -> Vec<u64> {
        let chosen: Vec<u64> = self
            .project_chosen()
            .into_iter()
            .filter_map(crate::project_panel::selection_item_id)
            .collect();
        let rows = if chosen.len() > 1 && chosen.contains(&row) {
            chosen
        } else {
            vec![row]
        };
        rows.into_iter()
            .filter(|item| {
                self.session
                    .project
                    .assets
                    .get(&AssetId(*item))
                    .is_some_and(|asset| asset.kind == AssetKind::Image)
            })
            .collect()
    }

    /// M6.1276: the slides chosen in show `id` in the slideshow viewer (the one clicked last and those chosen with it),
    /// in the show's order.
    pub(crate) fn chosen_slides(&self, id: u64) -> Vec<usize> {
        let Some((_, focus)) = self.slide_focus.filter(|(show, _)| *show == id) else {
            return Vec::new();
        };
        let count = self
            .session
            .project
            .slideshow(id)
            .map_or(0, |show| show.slides.len());
        let mut chosen: Vec<usize> = std::iter::once(focus)
            .chain(self.slide_picks.iter().copied())
            .filter(|index| *index < count)
            .collect();
        chosen.sort_unstable();
        chosen.dedup();
        chosen
    }

    /// M6.1276: chooses `slides` of show `id`; `focus`, one of them, is the one the keys go from.
    pub(crate) fn choose_slides(&mut self, id: u64, focus: usize, slides: &[usize]) {
        self.slide_focus = Some((id, focus));
        self.slide_picks = slides
            .iter()
            .copied()
            .filter(|index| *index != focus)
            .collect();
    }

    /// M6.1276: removes the chosen slides in one step (`slideshow.removeSlides`, Encore's Remove Slides); none is
    /// chosen afterwards, as in Encore (M6.1437: while the show plays, the slide after them, [`Self::slides_removed`]).
    pub(crate) fn remove_chosen_slides(&mut self) {
        let Some((show, _)) = self.slide_focus else {
            return;
        };
        let slides = self.chosen_slides(show);
        self.slide_focus = None;
        self.slide_picks.clear();
        if let Some(first) = slides.first().copied() {
            let removed = self.run_command(
                "slideshow.removeSlides",
                serde_json::json!({ "slideshow": show, "slides": slides }),
            );
            if removed.is_some() {
                self.slides_removed(show, first);
            }
        }
    }

    /// M6.1276: Edit ▸ Select All (true) or Deselect All in the slideshow viewer: every slide of the show it shows, or
    /// none. Whether there was something to do.
    pub(crate) fn choose_all_slides(&mut self, all: bool) -> bool {
        let Some(show) = self.viewer_slideshow() else {
            return false;
        };
        let count = self
            .session
            .project
            .slideshow(show)
            .map_or(0, |found| found.slides.len());
        if all && count > 0 {
            let focus = self
                .slide_focus
                .filter(|(at, index)| *at == show && *index < count)
                .map_or(0, |(_, index)| index);
            let every: Vec<usize> = (0..count).collect();
            self.choose_slides(show, focus, &every);
            self.selection = crate::app::Selection::Slideshow(show);
            return true;
        }
        let had = self.slide_focus.is_some();
        self.slide_focus = None;
        self.slide_picks.clear();
        had
    }

    /// M6.1273: slides dragged over the tiles (`places`) of show `id`: a line marks the gap they go to, and letting
    /// go there moves them (`slideshow.moveSlides`); elsewhere in the Slides `area` they go to the end, as in Encore.
    /// Returns the indices of the dragged slides afterwards, to choose them (M6.1276: they stay chosen, as in Encore).
    fn drop_slides(&mut self, ui: &Ui, id: u64, places: &[Rect], area: Rect) -> Option<Vec<usize>> {
        let dragged = egui::DragAndDrop::payload::<DragSlides>(ui.ctx())?;
        if dragged.show != id {
            return None;
        }
        let pointer = ui.ctx().pointer_latest_pos()?;
        if !area.contains(pointer) || !crate::widgets::uncovered(ui.ctx(), ui.layer_id(), pointer) {
            return None;
        }
        let (gap, mark) = slide_gap(places, pointer, ui.spacing().item_spacing.x)?;
        let stroke = egui::Stroke::new(
            crate::theme::THICK_LINE,
            ui.visuals().selection.stroke.color,
        );
        ui.ctx()
            .layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                ui.scope_id().with("slide drop"),
            ))
            .line_segment([mark.min, mark.max], stroke);
        if !ui.input(|input| input.pointer.primary_released()) {
            return None;
        }
        let dragged = egui::DragAndDrop::take_payload::<DragSlides>(ui.ctx())?;
        let moved = self.run_command(
            "slideshow.moveSlides",
            serde_json::json!({"slideshow": id, "slides": dragged.slides, "before": gap}),
        )?;
        let slides = moved.get("slides").and_then(serde_json::Value::as_array)?;
        Some(
            slides
                .iter()
                .filter_map(serde_json::Value::as_u64)
                .filter_map(|index| usize::try_from(index).ok())
                .collect(),
        )
    }

    /// 右のスライドショーオプション。
    fn slideshow_options(&mut self, ui: &mut Ui, id: u64, audio: Option<AssetId>) {
        ui.strong(tl!("Slideshow Options"));
        ui.group(|ui| {
            ui.set_width(ui.available_width());
            ui.label(tl!("Audio"));
            let _ = audio;
            self.slideshow_audio_rows(ui, id, "viewer");
        });
        ui.add_space(crate::theme::TIGHT_GAP);
        ui.group(|ui| {
            ui.set_width(ui.available_width());
            self.slide_duration_row(ui, id, "options");
            ui.horizontal(|ui| {
                ui.label(tl!("Default transition:"));
                self.transition_combo(ui, id, "options");
            });
            self.manual_advance_row(ui, id);
            self.add_slide_row(ui, id);
        });
    }

    /// 「手動で進める」のチェック（Encore と同じ。DVD では各スライドが次へ / 決定まで止まる）。
    pub(crate) fn manual_advance_row(&mut self, ui: &mut Ui, id: u64) {
        let Some(current) = self
            .session
            .project
            .slideshow(id)
            .map(|slideshow| slideshow.manual_advance)
        else {
            return;
        };
        // M6.1270: slideshows chosen together that differ in it: the mixed mark.
        let shown = (!self.differs(|app, other| {
            app.session
                .project
                .slideshow(other)
                .map(|slideshow| slideshow.manual_advance)
        }))
        .then_some(current);
        let (response, picked) = crate::properties::sheet_check(ui, shown, tl!("Manual advance"));
        let _ = response.tip(tl!(
            "Each slide holds until the viewer presses Next or Enter (DVD)"
        ));
        if let Some(manual) = picked {
            let _ = self.run_command(
                "slideshow.setManualAdvance",
                serde_json::json!({ "slideshow": id, "manual": manual }),
            );
        }
        // ランダムにパンとズーム（Encore: すべてのスライドにランダムなパンとズームエフェクトを適用）。
        let random_of = |app: &Self, other: u64| {
            app.session
                .project
                .slideshow(other)
                .is_some_and(|slideshow| slideshow.random_pan_zoom)
        };
        let shown = (!self.differs(random_of)).then_some(random_of(self, id));
        let (response, picked) =
            crate::properties::sheet_check(ui, shown, tl!("Random Pan & Zoom"));
        let _ = response.tip(tl!("Apply a random pan and zoom effect to all slides"));
        if let Some(wanted) = picked {
            let _ = self.run_command(
                "slideshow.setRandomPanZoom",
                serde_json::json!({ "slideshow": id, "on": wanted }),
            );
        }
    }

    /// トランジションの種類のコンボ（Encore の「トランジションの初期設定」。`slideshow.setTransition`）。
    pub(crate) fn transition_combo(&mut self, ui: &mut Ui, id: u64, id_source: &str) {
        let Some(current) = self
            .session
            .project
            .slideshow(id)
            .map(|slideshow| slideshow.transition)
        else {
            return;
        };
        let mixed = self.differs(|app, other| {
            app.session
                .project
                .slideshow(other)
                .map(|slideshow| slideshow.transition)
        });
        let chosen = crate::select::Choice::new(tl!("Transition:"), current)
            .id_source((id_source, id))
            .options(TransitionKind::ALL.map(|kind| (kind, transition_label(kind))))
            .unlisted("")
            .mixed(mixed)
            .width(150.0)
            .show(ui)
            .picked;
        if let Some(kind) = chosen {
            let _ = self.run_command(
                "slideshow.setTransition",
                serde_json::json!({ "slideshow": id, "kind": kind.as_str() }),
            );
        }
    }

    /// トランジションの長さのタイムコードの欄。
    pub(crate) fn transition_duration_row(&mut self, ui: &mut Ui, id: u64, id_source: &str) {
        let Some(current) = self.session.project.slideshow(id).map(|slideshow| {
            format_time(
                slideshow.transition_duration,
                &self.session.project.settings,
            )
        }) else {
            return;
        };
        // M6.1270: empty for slideshows chosen together whose lengths differ.
        let current = if self.differs(|app, other| {
            app.session
                .project
                .slideshow(other)
                .map(|slideshow| slideshow.transition_duration)
        }) {
            String::new()
        } else {
            current
        };
        let typed = crate::properties::committed_text(
            ui,
            &format!("slideshow_transition_duration_{id_source}_{id}"),
            &current,
            false,
        )
        .1;
        if let Some(text) = typed.and_then(|text| self.show_time_typed(&text, ShowTime::Transition))
        {
            let _ = self.run_command(
                "slideshow.setTransition",
                serde_json::json!({ "slideshow": id, "timecode": text }),
            );
        }
    }

    /// 「スライドのデュレーション」のタイムコードの欄（Encore と同じ。変えると、同じ長さだったスライドも変わる）。
    pub(crate) fn slide_duration_row(&mut self, ui: &mut Ui, id: u64, id_source: &str) {
        let Some(current) =
            self.session.project.slideshow(id).map(|slideshow| {
                format_time(slideshow.slide_duration, &self.session.project.settings)
            })
        else {
            return;
        };
        let current = if self.differs(|app, other| {
            app.session
                .project
                .slideshow(other)
                .map(|slideshow| slideshow.slide_duration)
        }) {
            String::new()
        } else {
            current
        };
        let mut typed = None;
        ui.horizontal(|ui| {
            ui.label(tl!("Slide duration:"));
            // フォーカスが外れたとき（Enter でも）に確定する。
            typed = crate::properties::committed_text(
                ui,
                &format!("slideshow_slide_duration_{id_source}_{id}"),
                &current,
                false,
            )
            .1;
        });
        if let Some(text) = typed.and_then(|text| self.show_time_typed(&text, ShowTime::Slide)) {
            let _ = self.run_command(
                "slideshow.setDefaultDuration",
                serde_json::json!({ "slideshow": id, "timecode": text }),
            );
        }
    }

    /// オーディオの一覧（Encore と同じ 番号 / 名前 / デュレーション）、追加のコンボ、合わせる / ループのチェック。
    /// M6.1272: also the slideshow sheet's (Encore's Audio tab); in its combined sheet the list is empty and nothing
    /// is added, as Encore's, and the check boxes show the mixed mark where the slideshows differ.
    pub(crate) fn slideshow_audio_rows(&mut self, ui: &mut Ui, id: u64, id_source: &str) {
        let Some(slideshow) = self.session.project.slideshow(id).cloned() else {
            return;
        };
        let combined = self.combined.is_some();
        let clips = if combined {
            Vec::new()
        } else {
            slideshow.audio_list()
        };
        let mut remove = None;
        egui::Grid::new(("slideshow_audio_list", id_source, id))
            .num_columns(4)
            .spacing([8.0, 2.0])
            .show(ui, |ui| {
                ui.small(tl!("Number"));
                ui.small(tl!("Name"));
                ui.small(tl!("Duration"));
                ui.label("");
                ui.end_row();
                for (index, asset) in clips.iter().enumerate() {
                    ui.label(index.saturating_add(1).to_string());
                    // M6.1004: a long name put the length and the × out of sight.
                    let _ =
                        crate::theme::label_within(ui, &self.asset_name(*asset), AUDIO_NAME_WIDTH);
                    let probe = self.asset_probe(*asset);
                    match probe.seconds {
                        Some(seconds) => ui.label(self.duration_text_at(seconds, probe.fps)),
                        None => ui.label(""),
                    };
                    let close = crate::icons::Icon::Close;
                    if crate::icons::icon_button(ui, close, tl!("Remove"), false).clicked() {
                        remove = Some(index);
                    }
                    ui.end_row();
                }
            });
        if let Some(index) = remove {
            let _ = self.run_command(
                "slideshow.removeAudioClip",
                serde_json::json!({ "slideshow": id, "index": index }),
            );
        }
        // 追加: オーディオアセットを選ぶと末尾に足す。
        let assets = self.assets_of(AssetKind::Audio);
        let mut chosen = None;
        ui.add_enabled_ui(!combined, |ui| {
            ui.horizontal(|ui| {
                // M6.526 (Encore: a pick whip beside the audio list): an audio dropped from the Project panel is added.
                let slot = crate::pickwhip::AssetSlot::SlideshowAudio(id);
                self.asset_pick_whip(ui, slot);
                // A list that adds what is picked: it shows "Add audio…", never a pick.
                let field = crate::select::Choice::new(tl!("Add audio…"), None)
                    .id_source(("slideshow_add_audio", id_source, id))
                    .options(
                        assets
                            .iter()
                            .map(|(asset, name)| (Some(*asset), name.clone())),
                    )
                    .unlisted(tl!("Add audio…"))
                    .width(200.0)
                    .show(ui);
                chosen = field.picked.flatten();
                crate::pickwhip::mark_asset_source(ui, slot, field.response.rect);
            });
        });
        if let (Some(asset), false) = (chosen, combined) {
            let _ = self.run_command(
                "slideshow.addAudioClip",
                serde_json::json!({ "slideshow": id, "asset": asset.0 }),
            );
        }
        let fit_mixed = self.differs(|app, other| {
            app.session
                .project
                .slideshow(other)
                .map(|found| found.fit_to_audio)
        });
        let shown = (!fit_mixed).then_some(slideshow.fit_to_audio);
        let fit_label = tl!("Fit Slideshow to Audio Duration");
        if let (_, Some(fit)) = crate::properties::sheet_check(ui, shown, fit_label) {
            let _ = self.run_command(
                "slideshow.setAudioOptions",
                serde_json::json!({ "slideshow": id, "fit": fit }),
            );
        }
        let loop_mixed = self.differs(|app, other| {
            app.session
                .project
                .slideshow(other)
                .map(|found| found.loop_audio)
        });
        let shown = (!loop_mixed).then_some(slideshow.loop_audio);
        if let (_, Some(looped)) = crate::properties::sheet_check(ui, shown, tl!("Loop Audio")) {
            let _ = self.run_command(
                "slideshow.setAudioOptions",
                serde_json::json!({ "slideshow": id, "loop": looped }),
            );
        }
    }

    /// オーディオの選択（なし / オーディオアセット）。`slideshow.setAudio` を送る。
    #[allow(dead_code)]
    fn slideshow_audio_combo(&mut self, ui: &mut Ui, id: u64, audio: Option<AssetId>) {
        let assets = self.assets_of(AssetKind::Audio);
        let current = audio
            .and_then(|asset| assets.iter().find(|(id, _)| *id == asset))
            .map_or_else(|| tl!("None").to_owned(), |(_, name)| name.clone());

        let chosen: Option<Option<AssetId>> = crate::select::Choice::new(tl!("Audio:"), audio)
            .option(None, tl!("None"))
            .options(
                assets
                    .iter()
                    .map(|(asset, name)| (Some(*asset), name.clone())),
            )
            .unlisted(current)
            .show(ui)
            .picked;

        if let Some(asset) = chosen {
            let value = asset.map_or(serde_json::Value::Null, |asset| {
                serde_json::Value::from(asset.0)
            });
            let _ = self.run_command(
                "slideshow.setAudio",
                serde_json::json!({ "slideshow": id, "asset": value }),
            );
        }
    }

    /// 画像を選んでスライドを足す行。
    fn add_slide_row(&mut self, ui: &mut Ui, id: u64) {
        let images = self.assets_of(AssetKind::Image);
        let current = self
            .slide_asset
            .and_then(|asset| images.iter().find(|(id, _)| *id == asset))
            .map_or_else(|| tl!("Image asset").to_owned(), |(_, name)| name.clone());

        ui.horizontal(|ui| {
            if let Some(asset) = crate::select::Choice::new(tl!("Image asset"), self.slide_asset)
                .options(
                    images
                        .iter()
                        .map(|(asset, name)| (Some(*asset), name.clone())),
                )
                .unlisted(current)
                .width(150.0)
                .show(ui)
                .picked
            {
                self.slide_asset = asset;
            }
            let add = ui.add_enabled(
                self.slide_asset.is_some(),
                crate::widgets::button(tl!("Add Slide")),
            );
            if add.clicked()
                && let Some(asset) = self.slide_asset
            {
                self.add_slide(id, asset);
            }
        });
    }

    /// 種類が `kind` のアセット（ID と名前）。
    pub(crate) fn assets_of(&self, kind: AssetKind) -> Vec<(AssetId, String)> {
        self.session
            .project
            .assets
            .iter()
            .filter(|(_, asset)| asset.kind == kind)
            .map(|(id, asset)| (*id, asset.name.clone()))
            .collect()
    }

    /// M6.1526, M6.1536: `text` typed in one of a slideshow's time fields (the viewer's and the sheet's **Slide
    /// duration** and **Transition duration**, a slide's **Duration** and its own **Transition duration**), as the field
    /// sends it on, read as the commands read it (the disc's frames). As in Encore (docs/encore-behavior.md 9.134), what
    /// is no time is let go of without a word (the field shows what it held), and a time out of the field's range is
    /// taken as the nearest end of it, in whole frames: a slide is 0.5 seconds (Encore's: 12 frames) to 40 minutes
    /// ([`LONGEST_SLIDE_TYPED`]) long, a transition 0.1 (Encore's: none) to 10 seconds (Encore's: the slide's length).
    /// M6.1526 said why in the status bar instead and set nothing.
    pub(crate) fn show_time_typed(&self, text: &str, of: ShowTime) -> Option<String> {
        let rate = self.session.project.settings.frame_rate();
        let time = disccraft_project::parse_time_at(text, rate).ok()?;
        let (shortest, longest) = match of {
            ShowTime::Slide => (disccraft_project::MIN_SLIDE_DURATION, LONGEST_SLIDE_TYPED),
            ShowTime::Transition => (
                disccraft_project::MIN_TRANSITION_DURATION,
                disccraft_project::MAX_TRANSITION_DURATION,
            ),
        };
        if time < shortest {
            return Some(frame_inside(shortest, rate, true));
        }
        if time > longest {
            return Some(frame_inside(longest, rate, false));
        }
        Some(text.trim().to_owned())
    }
}

/// M6.1536: the longest slide a slideshow's time field takes typed, as Encore's (40 minutes: a longer one is taken as
/// that, docs/encore-behavior.md 9.134). The commands take one up to [`disccraft_project::MAX_SLIDE_DURATION`] (1 hour).
const LONGEST_SLIDE_TYPED: disccraft_project::Tick =
    disccraft_project::Tick(40 * 60 * 254_016_000_000);

/// M6.1536: the time of the frame of `rate` at `end` of a range, or the next one inside it (`up`: after the range's
/// start, else before its end), as a time field shows it: the commands read it back inside the range.
fn frame_inside(
    end: disccraft_project::Tick,
    rate: disccraft_project::FrameRate,
    up: bool,
) -> String {
    let frame = rate.frame_at(end);
    let at = rate.tick_of(frame);
    let frame = if up && at < end {
        frame + 1
    } else if !up && at > end {
        frame - 1
    } else {
        frame
    };
    disccraft_project::format_time_at(rate.tick_of(frame), rate)
}

/// トランジションの名前（Encore の一覧の名前。M6.1283: その 17 種類すべて）。
pub(crate) fn transition_label(kind: TransitionKind) -> &'static str {
    match kind {
        TransitionKind::None => tl!("None"),
        TransitionKind::CrossDissolve => tl!("Cross Dissolve"),
        TransitionKind::DipToBlack => tl!("Dip to Black"),
        TransitionKind::Wipe => tl!("Wipe"),
        TransitionKind::GradientWipe => tl!("Gradient Wipe"),
        TransitionKind::ClockWipe => tl!("Clock Wipe"),
        TransitionKind::Zoom => tl!("Zoom"),
        TransitionKind::Push => tl!("Push"),
        TransitionKind::Slide => tl!("Slide"),
        TransitionKind::PageTurn => tl!("Page Turn"),
        TransitionKind::CrossStretch => tl!("Cross Stretch"),
        TransitionKind::Stretch => tl!("Stretch"),
        TransitionKind::StretchIn => tl!("Stretch In"),
        TransitionKind::StretchOut => tl!("Stretch Out"),
        TransitionKind::StretchOver => tl!("Stretch Over"),
        TransitionKind::CubeSpin => tl!("Cube Spin"),
        TransitionKind::TumbleAway => tl!("Tumble Away"),
        TransitionKind::IrisRound => tl!("Iris Round"),
    }
}

/// M6.1273: the gap of the slide tiles `places` (in the show's order, wrapped in rows) that `pointer` points at:
/// before the first tile of its row whose middle is right of it, else after the row's last; off the tiles' rows, after
/// the last slide. Returns the gap (the index of the slide after it, the number of slides at the end) and the line that
/// marks it, or nothing without tiles.
fn slide_gap(places: &[Rect], pointer: egui::Pos2, spacing: f32) -> Option<(usize, Rect)> {
    let line = |x: f32, place: Rect| {
        Rect::from_min_max(egui::pos2(x, place.min.y), egui::pos2(x, place.max.y))
    };
    let all = places
        .iter()
        .copied()
        .reduce(|all, place| all.union(place))?
        .expand(spacing);
    let row: Vec<(usize, Rect)> = places
        .iter()
        .copied()
        .enumerate()
        .filter(|(_, place)| {
            (place.min.y - spacing / 2.0..=place.max.y + spacing / 2.0).contains(&pointer.y)
        })
        .collect();
    let end = || {
        let last = places.last().copied()?;
        Some((places.len(), line(last.max.x + spacing / 2.0, last)))
    };
    if !all.contains(pointer) {
        return end();
    }
    let Some((last, last_place)) = row.last().copied() else {
        return end();
    };
    match row.iter().find(|(_, place)| place.center().x > pointer.x) {
        Some((index, place)) => Some((*index, line(place.min.x - spacing / 2.0, *place))),
        None => Some((
            last.saturating_add(1),
            line(last_place.max.x + spacing / 2.0, last_place),
        )),
    }
}

/// M6.1280: what the slide tiles' context menu shows its rows from.
struct SlideMenuState<'a> {
    /// The show's slides.
    slides: &'a [disccraft_project::Slide],
    /// Whether Copy Attributes has taken a slide's (Paste Attributes can give them).
    paste: bool,
    /// Whether the show's own Manual Advance holds every slide (a slide's own does not count then).
    whole_show_manual: bool,
}

/// M6.1280: the rows of the slide tiles' context menu (Encore's: Transition ▸, Copy Attributes, Paste Attributes,
/// Clear, Edit Original, Include Subtitle Clip, Manual Advance, Preview from Here) for the slides `targets`, the chosen
/// ones. A check mark shows what all of them have; the last slide cannot have a transition (M6.1283: a slide's is the
/// cut out of it, as Encore's). Returns the row run.
fn slide_menu(ui: &mut Ui, state: &SlideMenuState<'_>, targets: &[usize]) -> Option<SlideMenu> {
    let slide_at = |at: usize| state.slides.get(at);
    let mut pick = None;
    // The slides that can have a transition (all but the last), and the transition they all have (`None` when they
    // differ).
    let count = state.slides.len();
    let cut_out: Vec<usize> = targets
        .iter()
        .copied()
        .filter(|at| at.saturating_add(1) < count)
        .collect();
    let kinds: Vec<Option<TransitionKind>> = cut_out
        .iter()
        .filter_map(|at| slide_at(*at))
        .map(|slide| slide.transition_out.map(|own| own.kind))
        .collect();
    let common = kinds
        .first()
        .copied()
        .filter(|first| kinds.iter().all(|kind| kind == first));
    crate::widgets::submenu(ui, tl!("Transition"), |ui| {
        if cut_out.is_empty() {
            ui.disable();
        }
        let rows = std::iter::once((None, tl!("Match slideshow setting"))).chain(
            TransitionKind::ALL
                .into_iter()
                .map(|kind| (Some(kind), transition_label(kind))),
        );
        for (kind, label) in rows {
            if ui.menu_check(common == Some(kind), label).clicked() {
                pick = Some(SlideMenu::Transition(kind));
            }
        }
    });
    let one = match targets {
        [only] => slide_at(*only),
        _ => None,
    };
    let can_copy = one.is_some_and(disccraft_project::Slide::has_attributes);
    if ui
        .menu_item_enabled(can_copy, tl!("Copy Attributes"))
        .clicked()
    {
        pick = Some(SlideMenu::CopyAttributes);
    }
    let can_paste = state.paste && !cut_out.is_empty();
    if ui
        .menu_item_enabled(can_paste, tl!("Paste Attributes"))
        .clicked()
    {
        pick = Some(SlideMenu::PasteAttributes);
    }
    if ui.menu_item(tl!("Clear")).clicked() {
        pick = Some(SlideMenu::Clear);
    }
    if ui
        .menu_item_enabled(one.is_some(), tl!("Edit Original"))
        .clicked()
    {
        pick = Some(SlideMenu::EditOriginal);
    }
    let all = |test: fn(&disccraft_project::Slide) -> bool| {
        targets.iter().all(|at| slide_at(*at).is_some_and(test))
    };
    if ui
        .menu_check(all(|slide| slide.subtitle), tl!("Include Subtitle Clip"))
        .clicked()
    {
        pick = Some(SlideMenu::Subtitle);
    }
    let manual = state.whole_show_manual || all(|slide| slide.manual_advance);
    let manual_row = ui.add_enabled_ui(!state.whole_show_manual, |ui| {
        ui.menu_check(manual, tl!("Manual Advance"))
    });
    if manual_row.inner.clicked() {
        pick = Some(SlideMenu::ManualAdvance);
    }
    if ui.menu_item(tl!("Preview from Here")).clicked() {
        pick = Some(SlideMenu::Preview);
    }
    pick
}

/// M6.1276: what a slide's tile shows.
struct Tile {
    /// The picture's name (shown without a picture).
    name: String,
    /// Where the slide starts in the show.
    in_point: String,
    /// The picture.
    texture: Option<egui::TextureHandle>,
    /// Whether the slide pans and zooms (the "fx" mark, as Encore's).
    moves: bool,
    /// M6.1286: the transition out of the slide (its mark at the top right, as Encore marks one; a mark of DiscCraft's
    /// own). M6.1294: its own or the show's, as [`transition_out_of`].
    transition: Option<TransitionKind>,
    /// M6.1290: the line of a slide with a transition out of it or Pan & Zoom ([`has_render_line`]), and whether its
    /// show is rendered (`None`: no line, or not known yet); M6.1300: whether the pieces it stands for are.
    line: Option<bool>,
}

/// M6.1294: the transition out of slide `index` of `slides` in a show whose transition is `default`, as Encore marks it
/// on the tile: the slide's own, or the show's where it matches the show (Match Slideshow); none at a hard cut (None)
/// and after the last slide, whose own is never played (docs/encore-behavior.md 9.10).
pub(crate) fn transition_out_of(
    slides: &[disccraft_project::Slide],
    index: usize,
    default: TransitionKind,
) -> Option<TransitionKind> {
    if index.saturating_add(1) >= slides.len() {
        return None;
    }
    let kind = slides
        .get(index)?
        .transition_out
        .map_or(default, |own| own.kind);
    (kind != TransitionKind::None).then_some(kind)
}

/// M6.1290: whether slide `index` of `slides` has the line over its tile that says whether its show is rendered, as
/// Encore draws one over a slide with Pan & Zoom on or a transition out of it: the parts of a show that take rendering.
/// A slide with neither has none (Encore's: docs/encore-behavior.md 9.10). M6.1294: the transition is the show's
/// (`default`) where the slide matches it, and none out of the last slide ([`transition_out_of`]), as Encore's lines.
pub(crate) fn has_render_line(
    slides: &[disccraft_project::Slide],
    index: usize,
    default: TransitionKind,
) -> bool {
    slides
        .get(index)
        .is_some_and(|slide| slide.effect.is_some())
        || transition_out_of(slides, index, default).is_some()
}

/// M6.1276: the slides chosen after a click on the slide at `index` with `modifiers`, when `chosen` were chosen (in the
/// show's order), as in Encore (docs/encore-behavior.md 9.7): Ctrl adds it or takes it away; Shift chooses every slide
/// from the first chosen to the last, the clicked one among them; a plain click on a chosen slide keeps them all (to
/// drag them together), on another chooses it alone. The slide the keys go from and the slides chosen, or none.
fn picked_slides(
    chosen: &[usize],
    index: usize,
    modifiers: egui::Modifiers,
) -> Option<(usize, Vec<usize>)> {
    if modifiers.command {
        let mut picked: Vec<usize> = chosen.iter().copied().filter(|at| *at != index).collect();
        if picked.len() == chosen.len() {
            picked.push(index);
            picked.sort_unstable();
            return Some((index, picked));
        }
        let focus = picked.last().copied()?;
        return Some((focus, picked));
    }
    if modifiers.shift {
        let first = chosen.iter().copied().chain([index]).min().unwrap_or(index);
        let last = chosen.iter().copied().chain([index]).max().unwrap_or(index);
        return Some((index, (first..=last).collect()));
    }
    if chosen.contains(&index) {
        return Some((index, chosen.to_vec()));
    }
    Some((index, vec![index]))
}

/// The mark of a slide that pans and zooms (Encore's tiles have the same two letters).
const MOVES_MARK: &str = "fx";

/// M6.1286: the side of the square that marks a slide with a transition out of it.
const TRANSITION_MARK: f32 = 9.0;

/// M6.1286: the mark of a slide with a transition out of it at the top right of its picture, as Encore marks one
/// (DiscCraft's own drawing: a small square half filled, one slide giving way to the next). M6.1294: its own or the
/// show's ([`transition_out_of`]).
fn transition_mark(painter: &egui::Painter, picture: Rect, visuals: &egui::Visuals) {
    let corner = egui::pos2(
        picture.max.x - SLIDE_TEXT_AT.x - TRANSITION_MARK,
        picture.min.y + SLIDE_TEXT_AT.y + crate::theme::HAIR_GAP,
    );
    let mark = Rect::from_min_size(corner, vec2(TRANSITION_MARK, TRANSITION_MARK));
    let ink = visuals.weak_text_color();
    painter.rect_filled(mark, 0.0, visuals.extreme_bg_color);
    let half = Rect::from_min_max(mark.min, egui::pos2(mark.center().x, mark.max.y));
    painter.rect_filled(half, 0.0, ink);
    painter.rect_stroke(
        mark,
        0.0,
        egui::Stroke::new(crate::theme::HAIRLINE, ink),
        egui::StrokeKind::Inside,
    );
}

/// M6.1290: the length of a dash, and of the room between two, of the line of a show that is not rendered yet.
const RENDER_DASH: f32 = 6.0;
const RENDER_DASH_GAP: f32 = 3.0;

/// M6.1290: the line along the foot of the picture of a slide with its own transition or Pan & Zoom: green once its show
/// is rendered, red until then, as Encore's (DiscCraft's own drawing: along the foot, where nothing else is drawn, and
/// the red one in dashes, so that it is not told by its colour alone).
fn render_line(painter: &egui::Painter, picture: Rect, rendered: bool) {
    let inside = picture.shrink(crate::theme::HAIRLINE);
    let y = inside.max.y - crate::theme::THICK_LINE / 2.0;
    let ends = [egui::pos2(inside.min.x, y), egui::pos2(inside.max.x, y)];
    if rendered {
        let stroke = egui::Stroke::new(crate::theme::THICK_LINE, crate::theme::RENDERED_LINE.get());
        painter.line_segment(ends, stroke);
    } else {
        let stroke = egui::Stroke::new(
            crate::theme::THICK_LINE,
            crate::theme::UNRENDERED_LINE.get(),
        );
        let _ = painter.add(egui::Shape::dashed_line(
            &ends,
            stroke,
            RENDER_DASH,
            RENDER_DASH_GAP,
        ));
    }
}

/// 1 枚のスライドのタイル（Encore と同じく番号、絵、下にインポイント。選んでいるものは明るい枠）。M6.1276: a slide that
/// pans and zooms has Encore's "fx" at the bottom right; M6.1286: one with its own transition a mark at the top right;
/// M6.1290: one of the two a line along the foot of its picture that says whether its show is rendered.
fn slide_tile(ui: &mut Ui, index: usize, tile: &Tile, selected: bool) -> egui::Response {
    let texture = tile.texture.as_ref();
    let (name, in_point) = (tile.name.as_str(), tile.in_point.as_str());
    let (rect, response) = ui.allocate_exact_size(TILE, Sense::click_and_drag());
    let visuals = ui.visuals();
    let painter = ui.painter();
    let picture = Rect::from_min_size(rect.min, vec2(TILE.x, TILE.y - 34.0));
    painter.rect_filled(
        picture,
        crate::theme::FRAME_RADIUS,
        visuals.extreme_bg_color,
    );
    if let Some(texture) = texture {
        crate::project_panel::draw_fitted(painter, picture.shrink(1.0), texture);
    }
    let frame_stroke = if selected {
        egui::Stroke::new(crate::theme::THICK_LINE, visuals.selection.stroke.color)
    } else if response.hovered() {
        visuals.widgets.hovered.bg_stroke
    } else {
        visuals.widgets.noninteractive.bg_stroke
    };
    painter.rect_stroke(
        rect,
        crate::theme::FRAME_RADIUS,
        frame_stroke,
        egui::StrokeKind::Inside,
    );
    painter.rect_stroke(
        picture,
        crate::theme::FRAME_RADIUS,
        visuals.widgets.noninteractive.bg_stroke,
        egui::StrokeKind::Inside,
    );
    painter.text(
        picture.left_top() + SLIDE_TEXT_AT,
        egui::Align2::LEFT_TOP,
        index.saturating_add(1).to_string(),
        egui::FontId::proportional(SLIDE_TEXT),
        visuals.weak_text_color(),
    );
    if texture.is_none() {
        // M6.1004: within its tile (a long name lay over the tiles beside it).
        let font = egui::FontId::proportional(SLIDE_TEXT);
        let mut text =
            egui::text::LayoutJob::simple_singleline(name.to_owned(), font, visuals.text_color());
        text.wrap = egui::text::TextWrapping::truncate_at_width(
            picture.width() - 2.0 * crate::theme::TIGHT_GAP,
        );
        let galley = painter.layout_job(text);
        let at = picture.center() - galley.size() / 2.0;
        painter.galley(at, galley, visuals.text_color());
    }
    painter.text(
        egui::pos2(rect.center().x, picture.max.y + 4.0),
        egui::Align2::CENTER_TOP,
        in_point,
        egui::FontId::proportional(SLIDE_TEXT),
        visuals.text_color(),
    );
    if tile.transition.is_some() {
        transition_mark(painter, picture, visuals);
    }
    if let Some(rendered) = tile.line {
        render_line(painter, picture, rendered);
    }
    if tile.moves {
        painter.text(
            rect.right_bottom() - SLIDE_TEXT_AT,
            egui::Align2::RIGHT_BOTTOM,
            MOVES_MARK,
            egui::FontId::proportional(SLIDE_TEXT),
            visuals.weak_text_color(),
        );
    }
    response
}

/// M6.874: a show fitted to its sound is shown as long as the disc plays it, M6.1047: each slide for the same time.
#[cfg(test)]
#[test]
fn a_fitted_show_is_as_long_as_its_sound() {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use serde_json::json;
    use std::path::Path;
    const SECOND: i64 = 254_016_000_000;
    let mut window = crate::ui_test::Window::new();
    let show = window.run("slideshow.create", json!({}))["slideshow"]
        .as_u64()
        .unwrap();
    let project = &mut window.app.session.project;
    let slide = project.add_asset(Path::new("slide.png")).unwrap();
    let sound = project.add_asset(Path::new("music.mp3")).unwrap();
    for seconds in [2, 4] {
        let length = disccraft_project::Tick(seconds * SECOND);
        project.add_slide(show, slide, length).unwrap();
    }
    project.add_slideshow_audio(show, sound).unwrap();
    let probe = crate::project_panel::ProbeInfo {
        seconds: Some(60.0),
        ..Default::default()
    };
    window.app.durations.insert(sound.0, probe);
    // M6.1430: not fitted, its slides' own lengths and then black to the last whole frame of its sound.
    assert_eq!(window.app.slide_ticks(show), [2 * SECOND, 4 * SECOND]);
    assert_eq!(
        window.app.slideshow_ticks(show),
        1798 * 1001 * SECOND / 30_000
    );
    let project = &mut window.app.session.project;
    project.slideshow_mut(show).unwrap().fit_to_audio = true;
    assert_eq!(window.app.slide_ticks(show), [30 * SECOND, 30 * SECOND]);
    assert_eq!(window.app.slideshow_ticks(show), 60 * SECOND);
}

/// M6.1526, M6.1536: a time typed in a slideshow's time fields (the viewer's and the sheet's Slide duration, the sheet's
/// Transition duration, a slide's Duration and its own Transition duration) that is not a time changes nothing and the
/// status bar says nothing, and one out of the field's range is set to the nearest end of it in whole frames, as in
/// Encore (docs/encore-behavior.md 9.134), each in one step of Undo. M6.1526 told both in the status bar and set
/// nothing.
#[cfg(test)]
#[test]
fn a_slideshow_time_is_taken_as_encore_takes_it() {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use crate::app::Selection;
    use crate::ui_test::Window;
    use crate::workspace::Panel::{self, Properties, SlideshowViewer as Viewer};
    use serde_json::json;
    use std::path::Path;
    const SECOND: i64 = 254_016_000_000;
    let mut window = Window::new();
    // Tall enough for the whole of the slideshow's and the slide's sheets in Properties (on the right).
    window.resize(egui::vec2(1600.0, 2400.0));
    let show = window.run("slideshow.create", json!({}))["slideshow"]
        .as_u64()
        .unwrap();
    let project = &mut window.app.session.project;
    for name in ["a.png", "b.png"] {
        let asset = project.add_asset(Path::new(name)).unwrap();
        let length = disccraft_project::Tick(5 * SECOND);
        project.add_slide(show, asset, length).unwrap();
    }
    let wipe = json!({"slideshow": show, "slide": 0, "kind": "wipe", "seconds": 1});
    let _ = window.run("slideshow.setSlideTransition", wipe);
    window.app.select(Selection::Slideshow(show));
    window.app.show_panel(Viewer);
    window.app.show_panel(Properties);
    let _ = window.settle();
    // Types `typed` over what the field showing `shown` in `panel` holds, and presses Enter.
    let type_in = |window: &mut Window, panel: Panel, shown: &str, typed: &str| {
        let body = window
            .app
            .panel_bodies
            .iter()
            .find(|(drawn, _)| *drawn == panel)
            .map(|(_, rect)| *rect)
            .unwrap_or_else(|| panic!("no {panel:?}"));
        let at = window
            .shown
            .iter()
            .find(|(painted, rect)| painted == shown && body.contains(rect.center()))
            .map(|(_, rect)| rect.center())
            .unwrap_or_else(|| panic!("no field showing {shown} in {panel:?}: {:?}", window.shown));
        let _ = window.click_at(at, egui::PointerButton::Primary);
        let _ = window.press(egui::Key::A, egui::Modifiers::COMMAND);
        let _ = window.pass(vec![egui::Event::Text(typed.to_owned())]);
        let _ = window.press(egui::Key::Enter, egui::Modifiers::NONE);
        let _ = window.settle();
    };
    let lengths = |window: &Window| {
        let found = window.app.session.project.slideshow(show).unwrap();
        let own = found.slides[0]
            .transition_out
            .map(|transition| transition.duration.0);
        (
            found.slide_duration.0,
            found.transition_duration.0,
            found.slides[0].duration.0,
            own.unwrap_or_default(),
        )
    };
    let settings = window.app.session.project.settings.clone();
    let shown = |ticks: i64| format_time(disccraft_project::Tick(ticks), &settings);
    // A frame of NTSC.
    const FRAME: i64 = SECOND * 1001 / 30_000;
    // Whether `ticks` is the first frame from `end` (`up`), or the last before it.
    let at_end = |ticks: i64, end: i64, up: bool| {
        if up {
            (end..end + FRAME).contains(&ticks)
        } else {
            (end - FRAME + 1..=end).contains(&ticks)
        }
    };
    let was = lengths(&window);
    let depth = window.app.session.undo_depth();
    // The slideshow's Slide duration, in the sheet and in the viewer; its Transition duration in the sheet.
    let six = shown(disccraft_project::DEFAULT_SLIDE_DURATION.0);
    let two = shown(disccraft_project::DEFAULT_TRANSITION_DURATION.0);
    let no_times = [
        (Properties, six.as_str(), "abc"),
        (Viewer, six.as_str(), "seven"),
        (Properties, two.as_str(), "x"),
    ];
    for (panel, shown, typed) in no_times {
        window.app.status = "before".to_owned();
        type_in(&mut window, panel, shown, typed);
        assert_eq!(window.app.status, "before", "{typed} in {shown}");
        assert_eq!(lengths(&window), was, "{typed} in {shown}");
        assert_eq!(window.app.session.undo_depth(), depth, "{typed} in {shown}");
    }
    type_in(&mut window, Properties, &six, "00;00;00;10");
    let now = lengths(&window).0;
    assert!(at_end(now, SECOND / 2, true), "{now}");
    type_in(&mut window, Viewer, &shown(now), "02;00;00;00");
    let now = lengths(&window).0;
    assert!(at_end(now, 40 * 60 * SECOND, false), "{now}");
    type_in(&mut window, Properties, &two, "00;00;00;01");
    let now = lengths(&window).1;
    assert!(at_end(now, SECOND / 10, true), "{now}");
    type_in(&mut window, Properties, &shown(now), "00;00;11;00");
    let now = lengths(&window).1;
    assert!(at_end(now, 10 * SECOND, false), "{now}");
    assert_eq!(window.app.session.undo_depth(), depth + 4);
    type_in(&mut window, Properties, &shown(now), "00;00;01;00");
    assert_eq!(lengths(&window).1, SECOND * 1001 / 1000);
    assert_eq!(window.app.session.undo_depth(), depth + 5);

    // A slide's own Duration and Transition duration.
    window.app.choose_slides(show, 0, &[0]);
    let _ = window.settle();
    let five = shown(5 * SECOND);
    let one = shown(SECOND);
    let was = lengths(&window);
    let depth = window.app.session.undo_depth();
    window.app.status = "before".to_owned();
    type_in(&mut window, Properties, &five, "five");
    assert_eq!(window.app.status, "before");
    assert_eq!(lengths(&window), was);
    assert_eq!(window.app.session.undo_depth(), depth);
    // (Encore keeps 14 frames: it takes a slide of 12.)
    type_in(&mut window, Properties, &five, "00;00;00;14");
    let now = lengths(&window).2;
    assert!(at_end(now, SECOND / 2, true), "{now}");
    type_in(&mut window, Properties, &one, "00;00;00;02");
    let now = lengths(&window).3;
    assert!(at_end(now, SECOND / 10, true), "{now}");
    assert_eq!(window.app.session.undo_depth(), depth + 2);
}

/// M6.1273: a slide dragged over another goes into the gap on the side of it the pointer is on, one let go below the
/// tiles goes to the end, and it stays chosen; one let go off the Slides area stays; one undo puts it back.
#[cfg(test)]
#[test]
fn a_dragged_slide_moves_to_the_gap() {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use serde_json::json;
    use std::path::Path;
    const SECOND: i64 = 254_016_000_000;
    let mut window = crate::ui_test::Window::new();
    let show = window.run("slideshow.create", json!({}))["slideshow"]
        .as_u64()
        .unwrap();
    let project = &mut window.app.session.project;
    let names = ["a.png", "b.png", "c.png", "d.png"];
    let assets = names.map(|name| project.add_asset(Path::new(name)).unwrap());
    for asset in assets {
        let length = disccraft_project::Tick(5 * SECOND);
        project.add_slide(show, asset, length).unwrap();
    }
    window.app.select(crate::app::Selection::Slideshow(show));
    window
        .app
        .show_panel(crate::workspace::Panel::SlideshowViewer);
    let _ = window.settle();
    let order = |window: &crate::ui_test::Window| -> Vec<&str> {
        let slides = &window.app.session.project.slideshow(show).unwrap().slides;
        slides
            .iter()
            .map(|slide| {
                names[assets
                    .iter()
                    .position(|asset| *asset == slide.asset)
                    .unwrap()]
            })
            .collect()
    };
    // Where the tile at `index` shows its in point (5 seconds a slide), in the viewer.
    let tile = |window: &mut crate::ui_test::Window, index: usize| -> egui::Pos2 {
        let shown = window.settle().to_vec();
        let viewer = crate::workspace::Panel::SlideshowViewer;
        let mut bodies = window.app.panel_bodies.iter();
        let (_, body) = *bodies.find(|(drawn, _)| *drawn == viewer).unwrap();
        let in_point = format!("00;00;{:02};00", index * 5);
        shown
            .iter()
            .find(|(text, at)| *text == in_point && body.contains(at.center()))
            .map(|(_, at)| at.center())
            .unwrap_or_else(|| panic!("no tile at {in_point}"))
    };
    let side = egui::vec2(TILE.x / 4.0, 0.0);

    // b onto the right half of d: after it, at the end.
    let (from, to) = (tile(&mut window, 1), tile(&mut window, 3) + side);
    let _ = window.drag(from, to);
    assert_eq!(order(&window), ["a.png", "c.png", "d.png", "b.png"]);
    assert_eq!(window.app.slide_focus, Some((show, 3)));
    // M6.1437: the Monitor goes to it, as in Encore.
    let on = crate::monitor_show::OnMonitor::Show(show);
    let playhead = window.app.monitor_playhead(&window.ctx, on);
    assert!((15.0..18.0).contains(&playhead), "{playhead}");
    // b onto the left half of a: before it, at the start.
    let (from, to) = (tile(&mut window, 3), tile(&mut window, 0) - side);
    let _ = window.drag(from, to);
    assert_eq!(order(&window), ["b.png", "a.png", "c.png", "d.png"]);
    assert_eq!(window.app.slide_focus, Some((show, 0)));
    // Let go in the Slides area below the tiles: to the end.
    let (from, to) = (
        tile(&mut window, 0),
        tile(&mut window, 0) + egui::vec2(0.0, 150.0),
    );
    let _ = window.drag(from, to);
    assert_eq!(order(&window), ["a.png", "c.png", "d.png", "b.png"]);
    assert_eq!(window.app.slide_focus, Some((show, 3)));
    // Let go over the options, off the Slides area: nothing moves.
    let from = tile(&mut window, 0);
    let viewer = crate::workspace::Panel::SlideshowViewer;
    let mut bodies = window.app.panel_bodies.iter();
    let (_, body) = *bodies.find(|(drawn, _)| *drawn == viewer).unwrap();
    let _ = window.drag(from, egui::pos2(body.max.x - 40.0, from.y));
    assert_eq!(order(&window), ["a.png", "c.png", "d.png", "b.png"]);

    let _ = window.run("edit.undo", json!({}));
    assert_eq!(order(&window), ["b.png", "a.png", "c.png", "d.png"]);
}

/// M6.1280, as in Encore: a picture dragged from the Project panel goes into the gap as a slide and is chosen, a sound
/// adds nothing, and rows chosen together go in the order chosen, in one step of Undo. The slides' context menu sets the
/// chosen slides' transition, copies one slide's attributes and pastes them into the chosen ones (the last slide, which
/// has no transition, left as it is: M6.1283) in one step, and turns Manual Advance on for them.
#[cfg(test)]
#[test]
fn pictures_are_dropped_in_and_the_slide_menu_works() {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use crate::app::Selection;
    use serde_json::json;
    const SECOND: i64 = 254_016_000_000;
    let dir = disccraft_test_support::TempDir::new("pictures-dropped").unwrap();
    let mut window = crate::ui_test::Window::new();
    let show = window.run("slideshow.create", json!({}))["slideshow"]
        .as_u64()
        .unwrap();
    let project = &mut window.app.session.project;
    let names = ["a.png", "b.png", "c.png", "d.png", "e.wav"];
    // Files that are there (an offline asset's row says so after its name).
    let assets = names.map(|name| {
        let file = dir.join(name);
        std::fs::write(&file, b"").unwrap();
        project.add_asset(&file).unwrap()
    });
    for asset in &assets[..2] {
        // The show's own length, as the slides dropped in get.
        let length = disccraft_project::Tick(6 * SECOND);
        project.add_slide(show, *asset, length).unwrap();
    }
    window.app.select(Selection::Slideshow(show));
    window
        .app
        .show_panel(crate::workspace::Panel::SlideshowViewer);
    let _ = window.settle();
    let order = |window: &crate::ui_test::Window| -> Vec<&str> {
        let slides = &window.app.session.project.slideshow(show).unwrap().slides;
        slides
            .iter()
            .map(|slide| {
                names[assets
                    .iter()
                    .position(|asset| *asset == slide.asset)
                    .unwrap()]
            })
            .collect()
    };
    // Where the tile at `index` shows its in point (6 seconds a slide), in the viewer.
    let tile = |window: &mut crate::ui_test::Window, index: usize| -> egui::Pos2 {
        let shown = window.settle().to_vec();
        let viewer = crate::workspace::Panel::SlideshowViewer;
        let mut bodies = window.app.panel_bodies.iter();
        let (_, body) = *bodies.find(|(drawn, _)| *drawn == viewer).unwrap();
        let in_point = format!("00;00;{:02};00", index * 6);
        shown
            .iter()
            .find(|(text, at)| *text == in_point && body.contains(at.center()))
            .map(|(_, at)| at.center())
            .unwrap_or_else(|| panic!("no tile at {in_point}"))
    };
    let side = egui::vec2(TILE.x / 4.0, 0.0);

    // c onto the left half of b: before it, and chosen.
    let (from, to) = (window.text_at("c.png"), tile(&mut window, 1) - side);
    let _ = window.drag(from, to);
    assert_eq!(order(&window), ["a.png", "c.png", "b.png"]);
    assert_eq!(window.app.chosen_slides(show), [1]);
    let on = crate::monitor_show::OnMonitor::Show(show);
    let playhead = window.app.monitor_playhead(&window.ctx, on);
    assert!((6.0..9.0).contains(&playhead), "{playhead}");
    // A sound adds nothing.
    let (from, to) = (window.text_at("e.wav"), tile(&mut window, 0));
    let _ = window.drag(from, to);
    assert_eq!(order(&window), ["a.png", "c.png", "b.png"]);
    // d and c chosen together (d first), let go below the tiles: both at the end, in that order, chosen; one undo.
    window.app.select(Selection::Asset(assets[3]));
    window.app.project_picks = vec![Selection::Asset(assets[3]), Selection::Asset(assets[2])];
    let _ = window.settle();
    let (from, to) = (
        window.text_at("d.png"),
        tile(&mut window, 0) + egui::vec2(0.0, 150.0),
    );
    let _ = window.drag(from, to);
    assert_eq!(
        order(&window),
        ["a.png", "c.png", "b.png", "d.png", "c.png"]
    );
    assert_eq!(window.app.chosen_slides(show), [3, 4]);
    assert_eq!(window.app.session.undo_label(), Some("Add Slides"));
    let _ = window.run("edit.undo", json!({}));
    assert_eq!(order(&window), ["a.png", "c.png", "b.png"]);

    let slide = |window: &crate::ui_test::Window, index: usize| {
        window.app.session.project.slideshow(show).unwrap().slides[index].clone()
    };
    let menu_on = |window: &mut crate::ui_test::Window, index: usize| {
        let at = tile(window, index);
        let _ = window.click_at(at, egui::PointerButton::Secondary);
    };
    // Transition ▸ Wipe on the slide alone.
    window.app.choose_slides(show, 1, &[1]);
    menu_on(&mut window, 1);
    let _ = window.click(tl!("Transition"));
    let _ = window.click(tl!("Wipe"));
    let wipe = slide(&window, 1).transition_out.map(|own| own.kind);
    assert_eq!(wipe, Some(TransitionKind::Wipe));
    // Copy Attributes, then Paste Attributes on the first and third slides: the third, the last, stays as it is.
    menu_on(&mut window, 1);
    let _ = window.click(tl!("Copy Attributes"));
    assert!(window.app.slide_attributes.is_some());
    window.app.choose_slides(show, 2, &[0, 2]);
    menu_on(&mut window, 2);
    let _ = window.click(tl!("Paste Attributes"));
    assert_eq!(slide(&window, 0).transition_out.map(|own| own.kind), wipe);
    assert_eq!(slide(&window, 2).transition_out, None);
    assert_eq!(window.app.session.undo_label(), Some("Paste Attributes"));
    // Manual Advance for both chosen slides, one undo.
    menu_on(&mut window, 2);
    let _ = window.click(tl!("Manual Advance"));
    assert!(slide(&window, 0).manual_advance && slide(&window, 2).manual_advance);
    let _ = window.run("edit.undo", json!({}));
    assert!(!slide(&window, 0).manual_advance && !slide(&window, 2).manual_advance);
}

/// M6.1276, as Encore chooses slides: Ctrl+click adds a slide or takes it away (none left: none chosen), Shift+click
/// chooses from the lowest chosen to the highest with the clicked one among them, a click on a chosen one keeps them.
#[cfg(test)]
#[test]
fn slides_are_picked_as_in_encore() {
    use egui::Modifiers;
    let pick = |chosen: &[usize], index, held| picked_slides(chosen, index, held);
    assert_eq!(pick(&[], 2, Modifiers::NONE), Some((2, vec![2])));
    assert_eq!(pick(&[2], 6, Modifiers::COMMAND), Some((6, vec![2, 6])));
    assert_eq!(
        pick(&[2, 6], 4, Modifiers::SHIFT),
        Some((4, vec![2, 3, 4, 5, 6]))
    );
    assert_eq!(
        pick(&[2, 9], 4, Modifiers::SHIFT),
        Some((4, (2..=9).collect()))
    );
    assert_eq!(pick(&[5], 3, Modifiers::SHIFT), Some((3, vec![3, 4, 5])));
    assert_eq!(
        pick(&[2, 4, 6], 4, Modifiers::COMMAND),
        Some((6, vec![2, 6]))
    );
    assert_eq!(pick(&[4], 4, Modifiers::COMMAND), None);
    assert_eq!(pick(&[2, 4], 4, Modifiers::NONE), Some((4, vec![2, 4])));
    assert_eq!(pick(&[2, 4], 5, Modifiers::NONE), Some((5, vec![5])));
}

/// M6.1294: as Encore's tiles, a slide has the mark and the line where a transition goes out of it, its own or the
/// show's where it matches the show, and the line where its Pan & Zoom is on; not after the last slide, at a hard cut
/// (None), or where Pan & Zoom is off with its values kept.
#[cfg(test)]
#[test]
fn the_line_and_the_mark_follow_encore_s_tiles() {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    let mut project = disccraft_project::Project::default();
    let show = project.add_slideshow(None).unwrap();
    let picture = project
        .add_asset(std::path::Path::new("slide.png"))
        .unwrap();
    for _ in 0..5 {
        project
            .add_slide(show, picture, disccraft_project::Tick(254_016_000_000))
            .unwrap();
    }
    let own = |kind| {
        Some(disccraft_project::SlideTransition {
            kind,
            duration: disccraft_project::Tick(254_016_000_000),
        })
    };
    let slides = &mut project.slideshow_mut(show).unwrap().slides;
    slides[1].transition_out = own(TransitionKind::None);
    slides[2].kept_effect = Some(disccraft_project::SlideEffect::default());
    slides[3].transition_out = own(TransitionKind::Wipe);
    slides[4].transition_out = own(TransitionKind::Push);
    let slides = slides.clone();
    let marks = |default| {
        (0..5)
            .map(|index| transition_out_of(&slides, index, default))
            .collect::<Vec<_>>()
    };
    let lines = |default| {
        (0..5)
            .map(|index| has_render_line(&slides, index, default))
            .collect::<Vec<_>>()
    };
    // The show's transition is None: only the slide with its own Wipe (the last one's own Push is never played).
    assert_eq!(
        marks(TransitionKind::None),
        [None, None, None, Some(TransitionKind::Wipe), None]
    );
    assert_eq!(
        lines(TransitionKind::None),
        [false, false, false, true, false]
    );
    // A Cross Dissolve for the show: the slides that match it too, not the one with its own None.
    let dissolve = Some(TransitionKind::CrossDissolve);
    assert_eq!(
        marks(TransitionKind::CrossDissolve),
        [dissolve, None, dissolve, Some(TransitionKind::Wipe), None]
    );
    assert_eq!(
        lines(TransitionKind::CrossDissolve),
        [true, false, true, true, false]
    );
    // Pan & Zoom on gives the last slide its line, without a mark.
    let mut slides = slides;
    slides[4].effect = Some(disccraft_project::SlideEffect::default());
    assert!(has_render_line(&slides, 4, TransitionKind::None));
    assert_eq!(transition_out_of(&slides, 4, TransitionKind::None), None);
    assert!(!has_render_line(&slides, 5, TransitionKind::CrossDissolve));
}

/// M6.1290: a slide with its own transition or Pan & Zoom says whether its show is rendered, as its line shows it; one
/// with neither has no line. M6.1300: each tile says its own.
#[cfg(test)]
#[test]
fn a_lined_slide_says_whether_its_show_is_rendered() {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use crate::app::Selection;
    use serde_json::json;
    const SECOND: i64 = 254_016_000_000;
    let dir = disccraft_test_support::TempDir::new("render-line").unwrap();
    let mut window = crate::ui_test::Window::new();
    window.ctx.enable_accesskit();
    let show = window.run("slideshow.create", json!({}))["slideshow"]
        .as_u64()
        .unwrap();
    let project = &mut window.app.session.project;
    for name in ["first", "second", "third"] {
        let file = dir.join(format!("{name}.png"));
        std::fs::write(&file, b"").unwrap();
        let asset = project.add_asset(&file).unwrap();
        let length = disccraft_project::Tick(SECOND);
        project.add_slide(show, asset, length).unwrap();
    }
    let slides = &mut project.slideshow_mut(show).unwrap().slides;
    slides[0].effect = Some(disccraft_project::SlideEffect::default());
    slides[1].transition_out = Some(disccraft_project::SlideTransition {
        kind: TransitionKind::Wipe,
        duration: disccraft_project::Tick(SECOND),
    });
    window.app.select(Selection::Slideshow(show));
    window
        .app
        .show_panel(crate::workspace::Panel::SlideshowViewer);
    window.app.mark_dirty();
    let _ = window.settle();
    // A tile is told as its picture's name, then its number and what it has.
    let said = |window: &crate::ui_test::Window, slide: usize| -> String {
        let name = ["first", "second", "third"][slide - 1];
        let number = tlf!("Slide {n}", n = slide);
        let told = window.told().iter().filter_map(|(_, node)| node.label());
        let mut tiles = told.filter(|label| label.starts_with(name) && label.contains(&number));
        let told = tiles.next_back().map(str::to_owned);
        told.unwrap_or_else(|| panic!("no tile for slide {slide}"))
    };
    // No build yet: not rendered.
    for slide in [1, 2] {
        assert!(
            said(&window, slide).ends_with(tl!("Not rendered")),
            "{}",
            said(&window, slide)
        );
    }
    let third = said(&window, 3);
    assert!(
        !third.contains(tl!("Not rendered")) && !third.contains(tl!("Rendered")),
        "{third}"
    );
    // Rendered, as an answer says: the first tile, not the second.
    window.app.render_lines.know(show, vec![true, false, true]);
    let _ = window.pass(Vec::new());
    assert!(said(&window, 1).ends_with(tl!("Rendered")));
    assert!(said(&window, 2).ends_with(tl!("Not rendered")));
    assert!(!said(&window, 3).contains(tl!("Rendered")));
}
