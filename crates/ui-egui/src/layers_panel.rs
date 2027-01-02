//! The Layers panel of the open menu, as Encore draws it: the menu's name, then one row per layer from the top
//! down — each button as a button set `(+) name` that opens to its own layers (its text, video thumbnail and
//! subpicture), the texts, the images and shapes, and the locked Background — with an eye (shown / hidden), a lock
//! and the button mark in columns at the left. A menu with pages shows them as Encore's `(#)` layer groups (GitHub
//! issue #13): the later pages' groups above the first page's layers, the last page on top, each opening to its
//! own layers; a click on one shows that page.

use crate::accessible::{Accessible as _, Item, folds, joined, listens, painted};
use crate::app::{DiscCraftApp, Selection};
use crate::i18n::{tl, tlf};
use crate::icons::Icon;
use crate::menu_tools::ButtonPart;
use crate::widgets::CraftTips as _;
use crate::workspace::Panel;
use disccraft_menu::{PsdSetOwner, PsdTreeNode};
use disccraft_project::{GraphicKind, Menu, MenuId, ShapeKind};
use egui::{Color32, Rect, Sense, Ui, pos2, vec2};
use serde_json::json;

/// The width of a group row's ▸ / ▾ opener.
const OPENER_WIDTH: f32 = 14.0;
/// The size of the opener's triangle.
const OPENER_TEXT: f32 = 9.0;
/// The room a press beside the opener still opens it.
const OPENER_SLACK: egui::Vec2 = egui::vec2(2.0, 0.0);
/// The width of the column of a row's kind icon.
const ICON_COLUMN: f32 = 18.0;
/// The size of a row's kind icon and of its eye.
const ICON_SIZE: egui::Vec2 = egui::vec2(13.0, 13.0);
/// The size of a row's name.
const NAME_TEXT: f32 = 12.0;
/// The gap before a layer's name, and the least one after it.
const NAME_GAP: f32 = 4.0;
/// The size of the faint mark drawn where a hidden layer's eye is.
const EYE_MARK: egui::Vec2 = egui::vec2(11.0, 8.0);
/// The rounding of that mark.
const EYE_RADIUS: f32 = 2.5;
/// A row's height.
const ROW: f32 = 20.0;
/// The width of the eye, lock and button-mark columns.
const COLUMN: f32 = 20.0;
/// How far a button set's own layers are indented.
const INDENT: f32 = 16.0;

/// A row of the Layers panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum LayerRow {
    /// A button set.
    Button(usize),
    /// The text layer of a button set.
    ButtonText(usize),
    /// The video thumbnail `(%)` of a button set.
    ButtonThumbnail(usize),
    /// The subpicture `(=1)` of a button set.
    ButtonSubpicture(usize),
    /// A text object.
    Text(usize),
    /// An image or a shape.
    Graphic(usize),
    /// The menu's background.
    Background,
}

/// What a click in the Layers panel asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LayerClick {
    Select(LayerRow, bool),
    ToggleHidden(LayerRow),
    ToggleLocked(LayerRow),
    ToggleOpen(usize),
    /// A page's `(#)` group: show the page.
    ShowPage,
    /// A page's `(#)` group's opener.
    TogglePage,
}

/// A row of a menu's Layers panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PanelRow {
    /// A later page of the menu as Encore's `(#)` layer group (its number, counted from 0 as Encore does).
    Page { page: MenuId, number: usize },
    /// A layer of `menu`: the first page's at the top level, a later page's inside its group (`nested`).
    Layer {
        menu: MenuId,
        row: LayerRow,
        nested: bool,
    },
}

/// The rows of the menu `root` (its first page) and its pages: each later page's `(#)` group, the last on top, with
/// its own layers (no background) when `open_page` says it is open, then the first page's layers. `open_button`
/// says which button sets are open.
pub(crate) fn panel_rows(
    project: &disccraft_project::Project,
    root: MenuId,
    open_page: impl Fn(MenuId) -> bool,
    open_button: impl Fn(MenuId, usize) -> bool,
) -> Vec<PanelRow> {
    let mut rows = Vec::new();
    for (number, page) in project
        .menu_pages(root)
        .into_iter()
        .enumerate()
        .skip(1)
        .rev()
    {
        let Some(menu) = project.menu(page) else {
            continue;
        };
        rows.push(PanelRow::Page { page, number });
        if !open_page(page) {
            continue;
        }
        rows.extend(
            layer_rows(menu, |index| open_button(page, index))
                .into_iter()
                .filter(|row| *row != LayerRow::Background)
                .map(|row| PanelRow::Layer {
                    menu: page,
                    row,
                    nested: true,
                }),
        );
    }
    if let Some(first) = project.menu(root) {
        rows.extend(
            layer_rows(first, |index| open_button(root, index))
                .into_iter()
                .map(|row| PanelRow::Layer {
                    menu: root,
                    row,
                    nested: false,
                }),
        );
    }
    rows
}

/// The rows of `menu` from the top layer down: the buttons (the last on top) each followed by its own layers when it
/// is open, the texts, the images and shapes, and the background.
pub(crate) fn layer_rows(menu: &Menu, open: impl Fn(usize) -> bool) -> Vec<LayerRow> {
    let mut rows = Vec::new();
    for (index, button) in menu.buttons.iter().enumerate().rev() {
        rows.push(LayerRow::Button(index));
        if !open(index) {
            continue;
        }
        if !button.label.is_empty() {
            rows.push(LayerRow::ButtonText(index));
        }
        if button.thumbnail.is_some() {
            rows.push(LayerRow::ButtonThumbnail(index));
        }
        if button.subpicture.is_some() {
            rows.push(LayerRow::ButtonSubpicture(index));
        }
    }
    rows.extend((0..menu.texts.len()).rev().map(LayerRow::Text));
    rows.extend((0..menu.graphics.len()).rev().map(LayerRow::Graphic));
    rows.push(LayerRow::Background);
    rows
}

/// The name of a text's row: its first line. M6.1593: its first line with something in it when the first is blank,
/// and **Text** when no line has anything (an empty frame of a threaded text, M6.766): the row showed no name, and
/// assistive technology read nothing for it.
fn text_layer_name(text: &str) -> String {
    text.lines()
        .find(|line| !line.trim().is_empty())
        .map_or_else(|| tl!("Text").to_owned(), str::to_owned)
}

impl DiscCraftApp {
    /// The Layers panel of the menu in the menu viewer.
    pub(crate) fn layers_panel(&mut self, ui: &mut Ui) {
        let Some(id) = self.viewer_menu() else {
            ui.label(tl!("Open a menu to see its layers."));
            return;
        };
        let root = self.session.project.menu_root(id);
        let Some(first) = self.session.project.menu(root) else {
            return;
        };
        ui.label(first.name.clone());
        // M10.47: a menu made from a PSD lists the PSD's own layers, as Encore does.
        if let Some((key, tree)) = self.psd_tree_of(root) {
            self.psd_layers_panel(ui, (id, root), &key, &tree);
            return;
        }
        let collapsed = self.collapsed_layers.clone();
        let toggled = self.toggled_pages.clone();
        // The page in the viewer has its group open; a click on the opener flips that.
        let rows = panel_rows(
            &self.session.project,
            root,
            |page| (page == id) != toggled.contains(&page),
            |menu, index| !collapsed.contains(&(menu, index)),
        );
        let mut clicked = None;
        // M6.1186: the rows as drawn, for the keys (a page's group row has no layer).
        let mut keys = crate::list_keys::Rows::new("layers_rows");
        let mut keyed: Vec<(MenuId, Option<LayerRow>)> = Vec::new();
        for row in rows {
            let click = match row {
                PanelRow::Page { page, number } => {
                    keyed.push((page, None));
                    self.page_row(
                        ui,
                        &mut keys,
                        (page, number),
                        (page == id) != toggled.contains(&page),
                        page == id,
                    )
                    .map(|click| (page, click))
                }
                PanelRow::Layer { menu, row, nested } => {
                    let Some(found) = self.session.project.menu(menu).cloned() else {
                        continue;
                    };
                    keyed.push((menu, Some(row)));
                    let nest = if nested { INDENT } else { 0.0 };
                    self.layer_row(ui, &mut keys, &found, row, nest)
                        .map(|click| (menu, click))
                }
            };
            if click.is_some() {
                clicked = click;
            }
        }
        if let Some(pressed) = keys.pressed(ui.ctx(), true)
            && let Some((menu, row)) = keyed.get(pressed.row()).copied()
        {
            use crate::list_keys::Pressed;
            let between = keyed.get(pressed.rows()).unwrap_or_default();
            let buttons = between.iter().map(|(other, row)| match row {
                Some(LayerRow::Button(index)) => Some((*other, *index)),
                _ => None,
            });
            if matches!(pressed, Pressed::Span { .. })
                && let Some((menu, others, index)) = span_buttons(buttons, pressed)
            {
                self.choose_buttons(menu, others, index);
                return;
            }
            clicked = Some(match (pressed, row) {
                (_, None) => (menu, LayerClick::ShowPage),
                (Pressed::Flip(_), Some(row @ LayerRow::Button(_))) => {
                    (menu, LayerClick::Select(row, true))
                }
                (_, Some(row)) => (menu, LayerClick::Select(row, false)),
            });
        }
        let Some((menu, click)) = clicked else {
            return;
        };
        let Some(found) = self.session.project.menu(menu).cloned() else {
            return;
        };
        match click {
            LayerClick::Select(row, add) => self.select_layer(menu, row, add),
            LayerClick::ToggleHidden(row) => self.toggle_layer(&found, row, true),
            LayerClick::ToggleLocked(row) => self.toggle_layer(&found, row, false),
            // Closed sets are kept; a closed one opens again.
            LayerClick::ToggleOpen(index) => {
                if !self.collapsed_layers.remove(&(menu, index)) {
                    let _ = self.collapsed_layers.insert((menu, index));
                }
            }
            LayerClick::ShowPage => {
                self.select(Selection::Menu(menu));
                self.show_panel(Panel::MenuViewer);
            }
            LayerClick::TogglePage => {
                if !self.toggled_pages.remove(&menu) {
                    let _ = self.toggled_pages.insert(menu);
                }
            }
        }
    }

    /// Draws a later page's `(#)` group row (`number` counted from 0, as Encore numbers pages): its opener, a folder
    /// and its name, marked when the viewer shows it; reports a click on it.
    fn page_row(
        &self,
        ui: &mut Ui,
        keys: &mut crate::list_keys::Rows,
        (page, number): (MenuId, usize),
        open: bool,
        shown: bool,
    ) -> Option<LayerClick> {
        let (rect, response) = row_space(ui, ("page", page));
        let visuals = ui.visuals().clone();
        let painter = ui.painter();
        if shown {
            painter.rect_filled(rect, 0.0, visuals.selection.bg_fill.gamma_multiply(0.35));
        } else if response.hovered() {
            painter.rect_filled(rect, 0.0, visuals.widgets.hovered.weak_bg_fill);
        }
        painter.line_segment(
            [rect.left_bottom(), rect.right_bottom()],
            visuals.widgets.noninteractive.bg_stroke,
        );
        let color = visuals.text_color();
        for column in 0..3 {
            let cell = Rect::from_min_size(
                pos2(rect.min.x + column as f32 * COLUMN, rect.min.y),
                vec2(COLUMN, ROW),
            );
            painter.rect_stroke(
                cell.shrink(2.0),
                crate::theme::FRAME_RADIUS,
                visuals.widgets.noninteractive.bg_stroke,
                egui::StrokeKind::Inside,
            );
        }
        let opener = Rect::from_min_size(
            pos2(rect.min.x + COLUMN * 3.0 + 2.0, rect.min.y),
            vec2(OPENER_WIDTH, ROW),
        );
        painter.text(
            opener.center(),
            egui::Align2::CENTER_CENTER,
            if open { "▼" } else { "▶" },
            egui::FontId::proportional(OPENER_TEXT),
            color,
        );
        let icon_rect =
            Rect::from_min_size(pos2(opener.max.x + 2.0, rect.min.y), vec2(ICON_COLUMN, ROW));
        crate::icons::paint(
            painter,
            Rect::from_center_size(icon_rect.center(), ICON_SIZE),
            Icon::Folder,
            color,
        );
        let name = format!("(#) {}", tlf!("Page {n}", n = number));
        let response = paint_name(ui, response, icon_rect.max.x, &name, color)
            .item(|| Item::branch(&name, "", shown, (0, Some(open))));
        keys.row(ui, &response, shown);
        if folds(&response, open) || pressed_on(&response, opener.expand2(OPENER_SLACK)) {
            return Some(LayerClick::TogglePage);
        }
        response.clicked().then_some(LayerClick::ShowPage)
    }

    /// Draws one row (indented by `nest` inside a page's group) and reports a click on it.
    fn layer_row(
        &self,
        ui: &mut Ui,
        keys: &mut crate::list_keys::Rows,
        menu: &Menu,
        row: LayerRow,
        nest: f32,
    ) -> Option<LayerClick> {
        let (rect, response) = row_space(ui, ("layer", menu.id, row));
        let visuals = ui.visuals().clone();
        let painter = ui.painter();
        let selected = self.layer_selected(menu, row);
        if selected {
            painter.rect_filled(rect, 0.0, visuals.selection.bg_fill.gamma_multiply(0.6));
        } else if response.hovered() {
            painter.rect_filled(rect, 0.0, visuals.widgets.hovered.weak_bg_fill);
        }
        painter.line_segment(
            [rect.left_bottom(), rect.right_bottom()],
            visuals.widgets.noninteractive.bg_stroke,
        );
        let color = visuals.text_color();
        let faint = color.gamma_multiply(0.45);
        let cell = |column: f32| {
            Rect::from_min_size(
                pos2(rect.min.x + column * COLUMN, rect.min.y),
                vec2(COLUMN, ROW),
            )
        };
        let glyph = |at: Rect, icon: Icon, tint: Color32| {
            crate::icons::paint(
                painter,
                Rect::from_center_size(at.center(), ICON_SIZE),
                icon,
                tint,
            );
        };
        let (hidden, locked, own) = layer_state(menu, row);
        // M6.1277: a button that draws a button set of the menu's PSD (a copy of one, M6.579) is a `(+)` set in Encore,
        // whose eye changes nothing; one hidden by it before can be shown again.
        let set_eye = matches!(row, LayerRow::Button(index)
            if disccraft_menu::draws_psd_set(&self.session.project, menu, index));
        // The eye (shown / hidden), the lock, and the button mark.
        let (eye, lock, mark) = (cell(0.0), cell(1.0), cell(2.0));
        for divider in [eye, lock, mark] {
            painter.rect_stroke(
                divider.shrink(2.0),
                crate::theme::FRAME_RADIUS,
                visuals.widgets.noninteractive.bg_stroke,
                egui::StrokeKind::Inside,
            );
        }
        if !hidden {
            glyph(eye, Icon::Eye, if own && !set_eye { color } else { faint });
        }
        if locked {
            glyph(lock, Icon::Lock, if own { color } else { faint });
        }
        if matches!(row, LayerRow::Button(_)) {
            let mark = Rect::from_center_size(mark.center(), EYE_MARK);
            painter.rect_filled(mark, EYE_RADIUS, faint);
        }
        // The name, after the opener of a button set and the layer's icon.
        let indent = nest
            + match row {
                LayerRow::ButtonText(_)
                | LayerRow::ButtonThumbnail(_)
                | LayerRow::ButtonSubpicture(_) => INDENT,
                _ => 0.0,
            };
        let opener = Rect::from_min_size(
            pos2(rect.min.x + COLUMN * 3.0 + 2.0 + indent, rect.min.y),
            vec2(OPENER_WIDTH, ROW),
        );
        // A button set, and whether it is open.
        let button = match row {
            LayerRow::Button(index) => {
                Some((index, !self.collapsed_layers.contains(&(menu.id, index))))
            }
            _ => None,
        };
        if let Some((_, open)) = button {
            painter.text(
                opener.center(),
                egui::Align2::CENTER_CENTER,
                if open { "▼" } else { "▶" },
                egui::FontId::proportional(OPENER_TEXT),
                color,
            );
        }
        let icon_rect =
            Rect::from_min_size(pos2(opener.max.x + 2.0, rect.min.y), vec2(ICON_COLUMN, ROW));
        glyph(icon_rect, layer_icon(menu, row), color);
        let name = self.layer_name(menu, row);
        let response = paint_name(ui, response, icon_rect.max.x, &name, color).item(|| {
            let level = usize::from(nest > 0.0) + usize::from(indent > nest);
            let marks = joined(
                if hidden { tl!("hidden") } else { "" },
                if locked { tl!("locked") } else { "" },
            );
            Item::branch(
                &name,
                &marks,
                selected,
                (level, button.map(|(_, open)| open)),
            )
        });
        keys.row(ui, &response, selected);
        if let Some((index, open)) = button
            && (folds(&response, open) || pressed_on(&response, opener.expand2(OPENER_SLACK)))
        {
            return Some(LayerClick::ToggleOpen(index));
        }
        let flip = |key: &str, part: Rect, name: &str, on: bool| {
            let told = own && painted(ui, &response, key, part, || Item::mark(name, on));
            told || pressed_on(&response, part)
        };
        if flip("eye", eye, tl!("hidden"), hidden) {
            return (own && (hidden || !set_eye)).then_some(LayerClick::ToggleHidden(row));
        }
        if flip("lock", lock, tl!("locked"), locked) {
            return own.then_some(LayerClick::ToggleLocked(row));
        }
        if !response.clicked() {
            return None;
        }
        let add = ui.input(|i| i.modifiers.shift || i.modifiers.command);
        Some(LayerClick::Select(row, add))
    }

    /// The name a row shows: `(+) name` for a button set, as Encore names them.
    fn layer_name(&self, menu: &Menu, row: LayerRow) -> String {
        let button_name = |index: usize| {
            menu.buttons.get(index).map_or_else(String::new, |button| {
                if button.label.is_empty() {
                    button.name.clone()
                } else {
                    button.label.clone()
                }
            })
        };
        match row {
            LayerRow::Button(index) => format!("(+) {}", button_name(index)),
            LayerRow::ButtonText(index) => menu
                .buttons
                .get(index)
                .map_or_else(String::new, |button| button.label.clone()),
            LayerRow::ButtonThumbnail(_) => format!("(%) {}", tl!("Video Thumbnail")),
            LayerRow::ButtonSubpicture(_) => format!("(=1) {}", tl!("Subpicture")),
            LayerRow::Text(index) => menu
                .texts
                .get(index)
                .map(|text| text_layer_name(&text.text))
                .unwrap_or_default(),
            LayerRow::Graphic(index) => menu
                .graphics
                .get(index)
                .map(|graphic| self.graphic_layer_name(graphic))
                .unwrap_or_default(),
            // The layer's name, as Encore (and the PSD) call it, not a word of the interface.
            LayerRow::Background => BACKGROUND.to_owned(),
        }
    }

    /// Whether the row is what is selected (a button set, or one of its own layers with the direct selection).
    fn layer_selected(&self, menu: &Menu, row: LayerRow) -> bool {
        let this_menu = self.selection == Selection::Menu(menu.id);
        let button = |index: usize, part: Option<ButtonPart>| {
            this_menu && self.button_selected(index) && self.selected_part == part
        };
        match row {
            LayerRow::Button(index) => button(index, None),
            LayerRow::ButtonText(index) => button(index, Some(ButtonPart::Label)),
            LayerRow::ButtonThumbnail(index) => button(index, Some(ButtonPart::Thumbnail)),
            LayerRow::ButtonSubpicture(_) => false,
            // M6.1496: each of several chosen together (the direct selection tool).
            LayerRow::Text(index) => self.chosen_menu_texts(menu.id).contains(&index),
            LayerRow::Graphic(index) => self.chosen_menu_graphics(menu.id).contains(&index),
            // The locked background is never shown as picked (Encore).
            LayerRow::Background => false,
        }
    }

    /// Selects a row's layer, as a click on it in the menu viewer would (a button set's own layer as with the
    /// direct selection tool; the background gives the menu's sheet).
    fn select_layer(&mut self, menu: MenuId, row: LayerRow, add: bool) {
        match row {
            LayerRow::Button(index) if add => self.toggle_button(menu, index),
            LayerRow::Button(index) | LayerRow::ButtonSubpicture(index) => {
                self.select_only_button(menu, index);
            }
            LayerRow::ButtonText(index) => {
                self.select_only_button(menu, index);
                self.selected_part = Some(ButtonPart::Label);
            }
            LayerRow::ButtonThumbnail(index) => {
                self.select_only_button(menu, index);
                self.selected_part = Some(ButtonPart::Thumbnail);
            }
            LayerRow::Text(index) => self.select_menu_text(menu, index),
            LayerRow::Graphic(index) => self.select_menu_graphic(menu, index),
            LayerRow::Background => self.select(Selection::Menu(menu)),
        }
        self.show_panel(Panel::MenuViewer);
    }

    /// Shift with the keys of the rows (M6.1186): the buttons `others` and `index` of `menu` chosen, `index` the one
    /// whose sheet shows, as a click on a button set's row shows the menu in the viewer.
    fn choose_buttons(&mut self, menu: MenuId, mut others: Vec<usize>, index: usize) {
        others.retain(|other| *other != index);
        others.sort_unstable();
        others.dedup();
        others.push(index);
        self.set_button_selection(menu, others);
        self.show_panel(Panel::MenuViewer);
    }

    /// M6.1181: the texts, images, shapes and buttons of the menu in the viewer for assistive technology, the back ones
    /// first (`to_screen`: where a place of the menu is). A press on one selects it, as a click in the viewer does; one
    /// that is hidden is not there, and one that is locked is not selected.
    pub(crate) fn tell_menu_objects(
        &mut self,
        ui: &Ui,
        menu: &Menu,
        canvas: &egui::Response,
        to_screen: impl Fn(disccraft_project::Rect) -> Rect,
    ) {
        if !listens(ui.ctx()) {
            return;
        }
        let graphics = self.graphic_rects(menu).into_iter().enumerate();
        let texts = self.text_rects(menu).into_iter().enumerate();
        let buttons = menu.buttons.iter().map(|button| button.rect).enumerate();
        let objects = graphics
            .map(|(index, rect)| (LayerRow::Graphic(index), rect))
            .chain(texts.map(|(index, rect)| (LayerRow::Text(index), rect)))
            .chain(buttons.map(|(index, rect)| (LayerRow::Button(index), rect)));
        let mut pressed = None;
        // M6.1702: a button of a locked button set of the menu's PSD is locked too.
        let held = self.locked_psd_buttons(menu);
        for (number, (row, rect)) in objects.enumerate() {
            let (hidden, locked, _) = layer_state(menu, row);
            let locked = locked || matches!(row, LayerRow::Button(index) if held.contains(&index));
            if hidden {
                continue;
            }
            let what = || {
                let (name, kind) = match row {
                    LayerRow::Button(index) => (
                        menu.buttons.get(index).map_or_else(String::new, |button| {
                            crate::flowchart::button_text(index, button)
                        }),
                        tl!("Button"),
                    ),
                    LayerRow::Text(_) => (self.layer_name(menu, row), tl!("Text")),
                    _ => (self.layer_name(menu, row), ""),
                };
                let kind = joined(kind, if locked { tl!("locked") } else { "" });
                Item::entry(&name, &kind, self.layer_selected(menu, row))
            };
            if painted(ui, canvas, number, to_screen(rect), what) && !locked {
                pressed = Some(row);
            }
        }
        if let Some(row) = pressed {
            self.select_layer(menu.id, row, false);
        }
    }

    /// Flips a layer's eye (`hidden`) or lock.
    fn toggle_layer(&mut self, menu: &Menu, row: LayerRow, hidden: bool) {
        let (is_hidden, is_locked, _) = layer_state(menu, row);
        let (kind, index) = match row {
            LayerRow::Button(index) => ("button", index),
            LayerRow::Text(index) => ("text", index),
            LayerRow::Graphic(index) => ("graphic", index),
            _ => return,
        };
        let params = if hidden {
            json!({"menu": menu.id.0, "kind": kind, "index": index, "hidden": !is_hidden})
        } else {
            json!({"menu": menu.id.0, "kind": kind, "index": index, "locked": !is_locked})
        };
        if self.run_command("menu.setLayer", params).is_some() {
            self.status = if hidden {
                tlf!(
                    "Layer {state}",
                    state = if is_hidden {
                        tl!("shown")
                    } else {
                        tl!("hidden")
                    }
                )
            } else {
                tlf!(
                    "Layer {state}",
                    state = if is_locked {
                        tl!("unlocked")
                    } else {
                        tl!("locked")
                    }
                )
            };
        }
    }
}

/// A row of a PSD menu's layer tree (M10.47): where its layer is (the indexes from the top, level by level) and how
/// deep.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PsdRow {
    pub(crate) path: Vec<usize>,
    pub(crate) depth: usize,
}

/// The rows of a PSD's layer tree, the top layer first; a group's layers follow it when `open` says it is open.
/// Whether `node` is a layer (no group) deleted from `menu` with the Direct Selection tool (M6.1505).
fn deleted_layer(menu: &Menu, node: &PsdTreeNode) -> bool {
    !node.group && node.id.is_some_and(|id| menu.psd_layer_deleted(id))
}

pub(crate) fn psd_rows(
    tree: &[PsdTreeNode],
    open: &dyn Fn(&[usize], &PsdTreeNode) -> bool,
) -> Vec<PsdRow> {
    fn walk(
        nodes: &[PsdTreeNode],
        (prefix, depth): (&mut Vec<usize>, usize),
        open: &dyn Fn(&[usize], &PsdTreeNode) -> bool,
        rows: &mut Vec<PsdRow>,
    ) {
        for (index, node) in nodes.iter().enumerate() {
            prefix.push(index);
            rows.push(PsdRow {
                path: prefix.clone(),
                depth,
            });
            if node.group && open(prefix, node) {
                walk(
                    &node.children,
                    (prefix, depth.saturating_add(1)),
                    open,
                    rows,
                );
            }
            let _ = prefix.pop();
        }
    }
    let mut rows = Vec::new();
    walk(tree, (&mut Vec::new(), 0), open, &mut rows);
    rows
}

/// The layer at `path` of a PSD's layer tree.
pub(crate) fn psd_node<'a>(tree: &'a [PsdTreeNode], path: &[usize]) -> Option<&'a PsdTreeNode> {
    let (first, rest) = path.split_first()?;
    let node = tree.get(*first)?;
    if rest.is_empty() {
        Some(node)
    } else {
        psd_node(&node.children, rest)
    }
}

/// A PSD's layer tree with the button sets `object` picks (by their page and number) as plain groups (M6.1259,
/// [`PsdTreeNode::as_object`]).
pub(crate) fn with_objects(
    tree: &[PsdTreeNode],
    object: &dyn Fn((usize, usize)) -> bool,
) -> Vec<PsdTreeNode> {
    tree.iter()
        .map(|node| match node.button {
            Some(set) if object(set) => node.as_object(),
            _ => PsdTreeNode {
                children: with_objects(&node.children, object),
                ..node.clone()
            },
        })
        .collect()
}

/// The button set the layer at `path` belongs to (its page and number): its own, or the nearest set it is inside.
pub(crate) fn psd_owning_button(tree: &[PsdTreeNode], path: &[usize]) -> Option<(usize, usize)> {
    (1..=path.len())
        .rev()
        .find_map(|length| psd_node(tree, path.get(..length)?)?.button)
}

/// What a click in a PSD menu's layer tree asks for (M10.47).
#[derive(Clone, Debug, PartialEq, Eq)]
enum PsdClick {
    /// A group's opener.
    Toggle(Vec<usize>),
    /// A page's `(#)` group: show the page.
    ShowPage(usize),
    /// A button set, or a layer inside one: select the button (adding to the selection).
    Button((usize, usize), bool),
    /// The eye of a button set whose button is hidden (M6.1277: by that eye before, M10.47): show the button. A shown
    /// set's eye changes nothing, as in Encore.
    ShowButton((usize, usize)),
    /// The eye of a layer that is no button set nor page (M6.1261): the layer's id, and whether it is to be hidden.
    LayerEye(u32, bool),
    /// M6.1702: the lock of a layer or group (no `(=n)` layer in a button set): the layer's id, and whether it is to be
    /// locked, as Encore's lock column flips it (docs/encore-behavior.md 9.159).
    LayerLock(u32, bool),
    /// M6.1702: a locked layer, or one in a locked group: nothing is chosen, as in Encore.
    Held,
    /// M6.1331: with the direct selection tool, a layer that is no group: choose it (adding it to the chosen layers, or
    /// taking it away), as Encore's Direct Selection does, with the button over the set it is in.
    Layer(u32, bool),
    /// Another layer: the page's menu.
    Menu,
}

impl DiscCraftApp {
    /// The layer tree of the PSD menu `root` is made from (its background, or the layers over its motion video), read
    /// again when the file changes; `None` for a menu not made from a PSD.
    pub(crate) fn psd_tree_of(
        &mut self,
        root: MenuId,
    ) -> Option<(String, std::sync::Arc<Vec<PsdTreeNode>>)> {
        let menu = self.session.project.menu(root)?;
        let asset = menu.background.document()?;
        let path = self.session.project.assets.get(&asset)?.path.clone();
        if !path.to_ascii_lowercase().ends_with(".psd") {
            return None;
        }
        // M6.1523: with the layers it made buttons in their sets.
        let tree = kept_psd_tree_with(&path, &disccraft_menu::layer_sets(menu))?;
        // M6.1524: and the replacement layers it made with their `(!)`, as Encore names them.
        let replacements = disccraft_menu::layer_replacements(menu);
        if replacements.is_empty() {
            return Some((path, tree));
        }
        let mut named = tree.as_ref().clone();
        name_replacement_layers(&mut named, &replacements);
        Some((path, std::sync::Arc::new(named)))
    }

    /// M6.1702: the buttons of `menu` whose button set of its PSD is locked (as the menu sets the locks, else as the PSD
    /// has them): Encore's Selection tool does not pick them, nor does Select All, though the Menus panel chooses them
    /// (docs/encore-behavior.md 9.159). M6.1706 (9.160): a locked group around the set, a `(#)` page, does not count.
    /// Empty for a menu not made from a PSD, or one that cannot be read.
    pub(crate) fn locked_psd_buttons(&self, menu: &Menu) -> Vec<usize> {
        let project = &self.session.project;
        let Some(path) = menu
            .background
            .document()
            .and_then(|asset| project.assets.get(&asset))
            .map(|asset| asset.path.as_str())
            .filter(|path| path.to_ascii_lowercase().ends_with(".psd"))
        else {
            return Vec::new();
        };
        let Some(tree) = kept_psd_tree_with(path, &disccraft_menu::layer_sets(menu)) else {
            return Vec::new();
        };
        let page = menu
            .psd_page
            .filter(|page| *page != disccraft_project::NO_PSD_PAGE)
            .map_or(0, usize::from);
        let mut sets = Vec::new();
        locked_sets(menu, &tree, (page, false), &mut sets);
        if sets.is_empty() {
            return Vec::new();
        }
        let owners = disccraft_menu::psd_set_owners(project, menu, page);
        sets.iter()
            .filter_map(|number| match owners.get(*number) {
                Some(PsdSetOwner::Button(index)) => Some(*index),
                _ => None,
            })
            .collect()
    }

    /// M6.1702: lets go of the layers of the PSD of `menu` chosen with the Direct Selection tool that are locked now, as
    /// the tool does not pick a locked layer, and of the buttons over the sets only they are in; what else is chosen stays.
    /// M6.1707: on every pass ([`DiscCraftApp::validate_selection`]), however they were locked (Edit ▸ Redo of a lock,
    /// Edit ▸ Undo of an unlock, a lock the control channel set, a PSD taken in again with its own locks): only a click on
    /// a lock in the Layers panel let go of them, and the arrow keys, a drag and Object ▸ Align or Distribute of all that
    /// was chosen then moved the texts, images and buttons chosen with them and not the layers, which the engine refuses.
    /// Locked as the engine refuses to move them: the locked bottom layer (the Layers panel's row chooses it) stays.
    pub(crate) fn let_go_of_locked_psd_layers(&mut self, menu: MenuId) {
        let chosen = self.chosen_psd_layers(menu);
        if chosen.is_empty() {
            return;
        }
        let Some(found) = self.session.project.menu(menu) else {
            return;
        };
        let Some(boxes) = crate::psd_layer_tool::layer_boxes(&self.session.project, found) else {
            return;
        };
        let locked = |id: u32| {
            boxes.find(id).is_some_and(|layer| {
                !disccraft_menu::psd_bottom_locked(found, layer)
                    && disccraft_menu::psd_locks_lock(found, &layer.locks)
            })
        };
        if !chosen.iter().any(|id| locked(*id)) {
            return;
        }
        let set_of = |id: u32| boxes.find(id).and_then(|layer| layer.set);
        let (gone, kept): (Vec<u32>, Vec<u32>) = chosen.iter().partition(|id| locked(**id));
        let kept_sets: Vec<u32> = kept.iter().filter_map(|id| set_of(*id)).collect();
        let gone_sets: Vec<u32> = (gone.iter())
            .filter_map(|id| set_of(*id))
            .filter(|set| !kept_sets.contains(set))
            .collect();
        let gone_buttons: Vec<usize> = (found.buttons.iter().enumerate())
            .filter(|(_, button)| button.psd_layer.is_some_and(|set| gone_sets.contains(&set)))
            .map(|(index, _)| index)
            .collect();
        self.selected_buttons
            .retain(|index| !gone_buttons.contains(index));
        self.selected_psd_layers = kept;
    }

    /// The Layers panel of a menu made from a PSD (M10.47): what DiscCraft added to the page in the viewer (its texts,
    /// images and the buttons the PSD has no set for), then the PSD's layer tree as Encore lists it: each layer's
    /// name and eye, the groups opening to their layers (the shown page's `(#)` group open at first), the button sets
    /// marked. A click on a `(#)` group shows its page; on a set (or a layer in one), selects its button.
    fn psd_layers_panel(
        &mut self,
        ui: &mut Ui,
        (viewed, root): (MenuId, MenuId),
        key: &str,
        tree: &[PsdTreeNode],
    ) {
        let project = &self.session.project;
        // Each page's menu by its number in the PSD (page 0: the top level's buttons).
        let pages: std::collections::HashMap<usize, MenuId> = project
            .menu_pages(root)
            .into_iter()
            .filter_map(|id| {
                let page = project.menu(id)?.psd_page;
                match page {
                    None => Some((0, id)),
                    Some(disccraft_project::NO_PSD_PAGE) => None,
                    Some(page) => Some((usize::from(page), id)),
                }
            })
            .collect();
        let viewed_page = project
            .menu(viewed)
            .and_then(|menu| menu.psd_page)
            .map_or(0, usize::from);
        let Some(menu) = project.menu(viewed).cloned() else {
            return;
        };
        // M6.1254: each button set's button (the n-th set was taken for the n-th button, wrong once one was
        // deleted), and the sets that went with their deleted buttons, which leave the panel as in Encore. A PSD that
        // cannot be read: the n-th set's the n-th button, as before.
        let owners: std::collections::HashMap<usize, Vec<PsdSetOwner>> = pages
            .iter()
            .filter_map(|(page, id)| {
                let owners = disccraft_menu::psd_set_owners(project, project.menu(*id)?, *page);
                (!owners.is_empty()).then_some((*page, owners))
            })
            .collect();
        let owner = |(page, number): (usize, usize)| match owners.get(&page) {
            Some(owners) => owners.get(number).copied().unwrap_or(PsdSetOwner::Picture),
            None => PsdSetOwner::Button(number),
        };
        let button_of_set = |set: (usize, usize)| match owner(set) {
            PsdSetOwner::Button(index) => Some(index),
            PsdSetOwner::Picture | PsdSetOwner::Object | PsdSetOwner::Deleted => None,
        };
        // M6.1259: a set whose button was converted to an object is a plain group, as in Encore's panel: its name
        // without the `(+)`, its `(=n)` layers shown, no button.
        let objects;
        let tree = if owners
            .values()
            .any(|owners| owners.contains(&PsdSetOwner::Object))
        {
            objects = with_objects(tree, &|set| owner(set) == PsdSetOwner::Object);
            objects.as_slice()
        } else {
            tree
        };
        // M6.1305: the bottom layer a motion video (or the black after it) takes the place of. M6.1512: the PSD's
        // Background, and the one a picture set under all the layers is (added below), are locked too.
        let replaced = project
            .menu(root)
            .is_some_and(|menu| menu.background.without_bottom_layer());
        // M6.1324: a picture set under all the PSD's layers is a locked Background layer of its own under them, as
        // Encore's Set Background adds it. M6.1687 (Encore CS6, docs/encore-behavior.md 9.157): so is the video's (or
        // the black's) when no layer is left at the bottom for it to take the place of, only groups (button sets).
        let gone = |node: &PsdTreeNode| deleted_layer(&menu, node);
        let under;
        let tree = if menu.background.picture_under_layers()
            || (replaced && kept_bottom(tree, &gone).is_none_or(|bottom| bottom.group))
        {
            let mut more = tree.to_vec();
            more.push(disccraft_photo::PsdTreeNode {
                id: None,
                name: BACKGROUND.to_owned(),
                visible: true,
                locked: false,
                group: false,
                page: None,
                button: None,
                children: Vec::new(),
            });
            under = more;
            under.as_slice()
        } else {
            tree
        };
        // DiscCraft's own layers of the page, above the PSD's: the buttons that draw none of its sets.
        let mut own: Vec<LayerRow> = match owners.get(&viewed_page) {
            Some(owners) => (0..menu.buttons.len())
                .rev()
                .filter(|index| !owners.contains(&PsdSetOwner::Button(*index)))
                .map(LayerRow::Button)
                .collect(),
            None => (count_page_buttons(tree, viewed_page)..menu.buttons.len())
                .rev()
                .map(LayerRow::Button)
                .collect(),
        };
        own.extend((0..menu.texts.len()).rev().map(LayerRow::Text));
        own.extend((0..menu.graphics.len()).rev().map(LayerRow::Graphic));
        let mut own_click = None;
        // M6.1186: the rows as drawn, for the keys.
        let mut keys = crate::list_keys::Rows::new("psd_layers_rows");
        let mut keyed: Vec<PsdKeyRow> = Vec::new();
        for row in own {
            keyed.push(PsdKeyRow::Own(row));
            if let Some(click) = self.layer_row(ui, &mut keys, &menu, row, 0.0) {
                own_click = Some(click);
            }
        }
        // A group the user opened or closed stays so, whichever page is shown (showing a page by a click on a button
        // of its group must not close the group); the others: the shown page's `(#)` group open.
        let chosen = self.psd_groups_open.clone();
        let open = |path: &[usize], node: &PsdTreeNode| {
            chosen
                .get(&(key.to_owned(), path.to_vec()))
                .copied()
                .unwrap_or(node.page == Some(viewed_page))
        };
        let mut clicked = None;
        let background = menu.background.picture_under_layers() || kept_psd_background(key);
        // M6.1687: once the PSD's bottom layer is deleted, the one left at the bottom (Encore's).
        let renamed = kept_bottom(tree, &gone)
            .filter(|bottom| replaced && !bottom.group)
            .map(|bottom| PsdTreeNode {
                name: BACKGROUND.to_owned(),
                ..bottom.clone()
            });
        for row in psd_rows(tree, &open) {
            // M6.1505: a layer deleted from the menu leaves the panel, as in Encore.
            let Some(mut node) =
                psd_node(tree, &row.path).filter(|node| !deleted_layer(&menu, node))
            else {
                continue;
            };
            let background = psd_background(tree, &row.path, (replaced, background), &gone);
            if background == Some(true)
                && let Some(renamed) = &renamed
            {
                node = renamed;
            }
            if psd_owning_button(tree, &row.path)
                .is_some_and(|set| owner(set) == PsdSetOwner::Deleted)
            {
                continue;
            }
            let button = node.button;
            let state = button.and_then(|(page, number)| {
                let index = button_of_set((page, number))?;
                let menu = self.session.project.menu(*pages.get(&page)?)?;
                let hidden = menu.buttons.get(index)?.hidden;
                let selected = self.selection == Selection::Menu(menu.id)
                    && self.button_selected(index)
                    && self.selected_part.is_none()
                    && self.selected_psd_layers.is_empty();
                Some((hidden, selected))
            });
            let shown = node.page == Some(viewed_page);
            // M6.1261: the eye of a layer that is no button set nor page is the menu's own, as in Encore, where a
            // button's highlight (a `(=n)` layer in its set) has none either.
            let highlight = node.is_highlight() && psd_owning_button(tree, &row.path).is_some();
            // M6.1702: the PSD's lock of a layer or group, as the menu sets it (Encore's lock column: none on a
            // button's highlight, nor on the layers of a locked group, which are locked with it).
            let psd_locked = !highlight && background.is_none() && node_locked(&menu, node);
            let held = psd_locked || in_locked_group(&menu, tree, &row.path);
            let eye = PsdEye {
                visible: node
                    .id
                    .and_then(|id| menu.psd_layer_hidden(id))
                    .map_or(node.visible, |hidden| !hidden),
                flips: node
                    .id
                    .filter(|_| node.button.is_none() && node.page.is_none() && !highlight),
                locked: background.is_some(),
                psd_locked,
                locks: node.id.filter(|_| !highlight && background.is_none()),
                held,
            };
            let direct = self.tool == crate::menu_text::Tool::DirectSelection;
            let choice = if held {
                PsdClick::Held
            } else {
                psd_row_choice(tree, &row.path, node, direct)
            };
            let chosen = node
                .id
                .is_some_and(|id| !node.group && self.chosen_psd_layers(viewed).contains(&id));
            keyed.push(PsdKeyRow::Tree(choice, node.button.filter(|_| !held)));
            if let Some(click) = self.psd_row(
                ui,
                &mut keys,
                (node, &row),
                (open(&row.path, node), eye),
                (state, shown, chosen),
            ) {
                clicked = Some(match click {
                    PsdClick::Menu => psd_owning_button(tree, &row.path)
                        .map_or(PsdClick::Menu, |button| PsdClick::Button(button, false)),
                    other => other,
                });
            }
        }
        if let Some(pressed) = keys.pressed(ui.ctx(), true)
            && let Some(row) = keyed.get(pressed.row())
        {
            use crate::list_keys::Pressed;
            // A button set's button: the menu of its page and its number there.
            let button_of = |row: &PsdKeyRow| match row {
                PsdKeyRow::Own(LayerRow::Button(index)) => Some((viewed, *index)),
                PsdKeyRow::Tree(_, Some((page, number))) => pages
                    .get(page)
                    .zip(button_of_set((*page, *number)))
                    .map(|(id, index)| (*id, index)),
                _ => None,
            };
            let between = keyed.get(pressed.rows()).unwrap_or_default();
            if matches!(pressed, Pressed::Span { .. })
                && let Some((menu, others, index)) =
                    span_buttons(between.iter().map(button_of), pressed)
            {
                self.choose_buttons(menu, others, index);
                return;
            }
            match (pressed, row) {
                (Pressed::Flip(_), PsdKeyRow::Own(row @ LayerRow::Button(_))) => {
                    own_click = Some(LayerClick::Select(*row, true));
                }
                (Pressed::Flip(_), PsdKeyRow::Tree(_, Some(button))) => {
                    clicked = Some(PsdClick::Button(*button, true));
                }
                (_, PsdKeyRow::Own(row)) => own_click = Some(LayerClick::Select(*row, false)),
                (_, PsdKeyRow::Tree(choice, _)) => clicked = Some(choice.clone()),
            }
        }
        if let Some(click) = own_click {
            match click {
                LayerClick::Select(row, add) => self.select_layer(viewed, row, add),
                LayerClick::ToggleHidden(row) => self.toggle_layer(&menu, row, true),
                LayerClick::ToggleLocked(row) => self.toggle_layer(&menu, row, false),
                LayerClick::ToggleOpen(_) | LayerClick::ShowPage | LayerClick::TogglePage => {}
            }
            return;
        }
        let Some(click) = clicked else {
            return;
        };
        match click {
            PsdClick::Toggle(path) => {
                let was_open = psd_node(tree, &path).is_some_and(|node| open(&path, node));
                let _ = self
                    .psd_groups_open
                    .insert((key.to_owned(), path), !was_open);
            }
            PsdClick::ShowPage(page) => {
                if let Some(id) = pages.get(&page) {
                    self.select(Selection::Menu(*id));
                    self.show_panel(Panel::MenuViewer);
                }
            }
            PsdClick::Button((page, number), add) => {
                match (pages.get(&page), button_of_set((page, number))) {
                    (Some(id), Some(index)) => self.select_layer(*id, LayerRow::Button(index), add),
                    // A set that is a picture now (its button converted to an object): the page's menu.
                    (Some(id), None) => {
                        self.select(Selection::Menu(*id));
                        self.show_panel(Panel::MenuViewer);
                    }
                    (None, _) => {}
                }
            }
            PsdClick::ShowButton((page, number)) => {
                if let Some(index) = button_of_set((page, number))
                    && let Some(found) = pages
                        .get(&page)
                        .and_then(|id| self.session.project.menu(*id))
                        .cloned()
                {
                    self.toggle_layer(&found, LayerRow::Button(index), true);
                }
            }
            PsdClick::Layer(layer, add) => {
                // The page whose button is over the layer's set, else the one in the viewer.
                let target = self.layer_set_page(&pages, viewed, layer).unwrap_or(viewed);
                let found = self.session.project.menu(target).cloned();
                if let Some(found) = found
                    && let Some(boxes) =
                        crate::psd_layer_tool::layer_boxes(&self.session.project, &found)
                {
                    let mut picked = if add {
                        self.chosen_psd_layers(target)
                    } else {
                        Vec::new()
                    };
                    match picked.iter().position(|known| *known == layer) {
                        Some(at) if add => {
                            let _ = picked.remove(at);
                        }
                        Some(_) => {}
                        None => picked.push(layer),
                    }
                    self.choose_psd_layers(&found, &boxes, picked);
                }
            }
            mark @ (PsdClick::LayerEye(..) | PsdClick::LayerLock(..)) => {
                self.psd_layer_mark(viewed, &mark);
            }
            PsdClick::Held => {}
            PsdClick::Menu => {
                self.select(Selection::Menu(viewed));
                self.show_panel(Panel::MenuViewer);
            }
        }
    }

    /// A click on the eye of a layer of the PSD of the menu `viewed` in its Layers panel, or (M6.1702) on its lock:
    /// shows or hides it, locks or unlocks it on that menu, and says so in the status bar.
    fn psd_layer_mark(&mut self, viewed: MenuId, mark: &PsdClick) {
        match *mark {
            PsdClick::LayerEye(layer, hide) => {
                let params = json!({"menu": viewed.0, "layer": layer, "hidden": hide});
                if self.run_command("menu.setPsdLayerHidden", params).is_some() {
                    self.status = tlf!(
                        "Layer {state}",
                        state = if hide { tl!("hidden") } else { tl!("shown") }
                    );
                }
            }
            PsdClick::LayerLock(layer, lock) => {
                let params = json!({"menu": viewed.0, "layer": layer, "locked": lock});
                if self.run_command("menu.setPsdLayerLocked", params).is_some() {
                    self.status = tlf!(
                        "Layer {state}",
                        state = if lock { tl!("locked") } else { tl!("unlocked") }
                    );
                    self.let_go_of_locked_psd_layers(viewed);
                }
            }
            _ => {}
        }
    }

    /// Draws one row of a PSD's layer tree: the eye (`eye`: the layer's as the menu shows it; a button set's also hidden
    /// when its button is, from before M6.1277), the button mark, the opener of a group, an icon and the name, indented
    /// by its depth; reports a click on it. `state`: a button set's button (hidden, selected); `shown`: a `(#)` group
    /// whose page is in the viewer.
    fn psd_row(
        &self,
        ui: &mut Ui,
        keys: &mut crate::list_keys::Rows,
        (node, row): (&PsdTreeNode, &PsdRow),
        (open, eye_state): (bool, PsdEye),
        (state, shown, chosen): (Option<(bool, bool)>, bool, bool),
    ) -> Option<PsdClick> {
        let (rect, response) = row_space(ui, ("psd", &row.path));
        let visuals = ui.visuals().clone();
        let painter = ui.painter();
        let selected = state.is_some_and(|(_, selected)| selected) || chosen;
        if selected {
            painter.rect_filled(rect, 0.0, visuals.selection.bg_fill.gamma_multiply(0.6));
        } else if shown {
            painter.rect_filled(rect, 0.0, visuals.selection.bg_fill.gamma_multiply(0.35));
        } else if response.hovered() {
            painter.rect_filled(rect, 0.0, visuals.widgets.hovered.weak_bg_fill);
        }
        painter.line_segment(
            [rect.left_bottom(), rect.right_bottom()],
            visuals.widgets.noninteractive.bg_stroke,
        );
        let color = visuals.text_color();
        let faint = color.gamma_multiply(0.45);
        let cell = |column: f32| {
            Rect::from_min_size(
                pos2(rect.min.x + column * COLUMN, rect.min.y),
                vec2(COLUMN, ROW),
            )
        };
        let (eye, lock, mark) = (cell(0.0), cell(1.0), cell(2.0));
        for divider in [eye, lock, mark] {
            painter.rect_stroke(
                divider.shrink(2.0),
                crate::theme::FRAME_RADIUS,
                visuals.widgets.noninteractive.bg_stroke,
                egui::StrokeKind::Inside,
            );
        }
        let glyph = |at: Rect, icon: Icon, tint: Color32| {
            crate::icons::paint(
                painter,
                Rect::from_center_size(at.center(), ICON_SIZE),
                icon,
                tint,
            );
        };
        let visible = eye_state.visible;
        let hidden = !visible || state.is_some_and(|(hidden, _)| hidden);
        if !hidden {
            // A layer's eye is the menu's (M6.1261: it can be flipped, as in Encore); a button set's changes nothing,
            // drawn darker as Encore draws it (M6.1277); a page's group's is the PSD's.
            let flips = eye_state.flips.is_some();
            glyph(eye, Icon::Eye, if flips { color } else { faint });
        }
        if eye_state.locked {
            // M6.1305: Encore's lock on the background's layer, which cannot be taken off.
            glyph(lock, Icon::Lock, faint);
        } else if eye_state.psd_locked {
            // M6.1702: the PSD's lock, or the menu's, which a click takes off (faint on a layer without an id, whose
            // lock no menu sets).
            let flips = eye_state.locks.is_some();
            glyph(lock, Icon::Lock, if flips { color } else { faint });
        }
        if node.button.is_some() {
            let mark = Rect::from_center_size(mark.center(), EYE_MARK);
            painter.rect_filled(mark, EYE_RADIUS, faint);
        }
        let indent = INDENT * row.depth as f32;
        let opener = Rect::from_min_size(
            pos2(rect.min.x + COLUMN * 3.0 + 2.0 + indent, rect.min.y),
            vec2(OPENER_WIDTH, ROW),
        );
        if node.group {
            painter.text(
                opener.center(),
                egui::Align2::CENTER_CENTER,
                if open { "▼" } else { "▶" },
                egui::FontId::proportional(OPENER_TEXT),
                color,
            );
        }
        let icon = if node.group {
            Icon::Folder
        } else if node.name.trim_start().starts_with("(%)") {
            Icon::Film
        } else if node.name.trim_start().starts_with("(=") {
            Icon::Square
        } else {
            Icon::Image
        };
        let icon_rect =
            Rect::from_min_size(pos2(opener.max.x + 2.0, rect.min.y), vec2(ICON_COLUMN, ROW));
        glyph(icon_rect, icon, if visible { color } else { faint });
        let tint = if visible { color } else { faint };
        let response = paint_name(ui, response, icon_rect.max.x, &node.name, tint).item(|| {
            let marks = joined(
                if hidden { tl!("hidden") } else { "" },
                if eye_state.locked || eye_state.psd_locked {
                    tl!("locked")
                } else {
                    ""
                },
            );
            let chosen = selected || shown;
            Item::branch(
                &node.name,
                &marks,
                chosen,
                (row.depth, node.group.then_some(open)),
            )
        });
        keys.row(ui, &response, selected || shown);
        if node.group
            && (folds(&response, open) || pressed_on(&response, opener.expand2(OPENER_SLACK)))
        {
            return Some(PsdClick::Toggle(row.path.clone()));
        }
        if !response.clicked() {
            return None;
        }
        // M6.1702: a click on the lock locks or unlocks the layer (Encore's lock column, both ways).
        if let Some(layer) = eye_state.locks
            && pressed_on(&response, lock)
        {
            return Some(PsdClick::LayerLock(layer, !eye_state.psd_locked));
        }
        if let Some(button) = node.button {
            if pressed_on(&response, eye) {
                // M6.1277: a click on a set's eye changes nothing, nor chooses the button, as in Encore; a button hidden
                // by it before shows again.
                let hidden = state.is_some_and(|(hidden, _)| hidden);
                return hidden.then_some(PsdClick::ShowButton(button));
            }
            // M6.1702: a locked set (or one in a locked group) chooses nothing.
            if eye_state.held {
                return None;
            }
            let add = ui.input(|i| i.modifiers.shift || i.modifiers.command);
            return Some(PsdClick::Button(button, add));
        }
        if let Some(layer) = eye_state.flips
            && pressed_on(&response, eye)
        {
            return Some(PsdClick::LayerEye(layer, visible));
        }
        if let Some(page) = node.page {
            return Some(PsdClick::ShowPage(page));
        }
        // M6.1702: a locked layer (or one in a locked group) chooses nothing, as in Encore (docs/encore-behavior.md
        // 9.158, 9.159).
        if eye_state.held {
            return None;
        }
        if let Some(id) = node
            .id
            .filter(|_| !node.group && self.tool == crate::menu_text::Tool::DirectSelection)
        {
            let add = ui.input(|i| i.modifiers.shift || i.modifiers.command);
            return Some(PsdClick::Layer(id, add));
        }
        Some(PsdClick::Menu)
    }

    /// M6.1331: the menu of the page whose button set holds the PSD layer `layer` (by the tool's boxes of the menu in
    /// the viewer, `viewed`), from `pages` (each page's menu by its number in the PSD).
    fn layer_set_page(
        &self,
        pages: &std::collections::HashMap<usize, MenuId>,
        viewed: MenuId,
        layer: u32,
    ) -> Option<MenuId> {
        let project = &self.session.project;
        let menu = project.menu(viewed)?;
        let boxes = crate::psd_layer_tool::layer_boxes(project, menu)?;
        let page = boxes.layers.iter().find(|found| found.id == layer)?.page?;
        pages.get(&page).copied()
    }
}

/// Where the eye of a row of a PSD's layer tree is, from where its name begins (`name`: the left of the name's text
/// and the row's middle) and how deep the row is (M6.1261, for the tests).
#[cfg(test)]
pub(crate) fn psd_eye_at(name: egui::Pos2, depth: usize) -> egui::Pos2 {
    let before_name =
        COLUMN * 3.0 + 2.0 + INDENT * depth as f32 + OPENER_WIDTH + 2.0 + ICON_COLUMN + NAME_GAP;
    pos2(name.x - before_name + COLUMN * 0.5, name.y)
}

/// M6.1702: where the lock of a row of a PSD's layer tree is, as [`psd_eye_at`] the eye (for the tests).
#[cfg(test)]
pub(crate) fn psd_lock_at(name: egui::Pos2, depth: usize) -> egui::Pos2 {
    let eye = psd_eye_at(name, depth);
    pos2(eye.x + COLUMN, eye.y)
}

/// The eye of a row of a PSD's layer tree (M6.1261): whether the menu shows the layer (its own eye, or the PSD's), and
/// the layer's id when a click flips it (a layer that is no button set nor page, and has an id). M6.1305: and whether
/// the row shows the background's lock ([`psd_background`]). M6.1702: whether it shows the PSD's lock as the menu sets
/// it ([`node_locked`]), the layer's id when a click on the lock flips it, and whether a click on the row chooses
/// nothing (the layer, or a group it is in, locked).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PsdEye {
    visible: bool,
    flips: Option<u32>,
    locked: bool,
    psd_locked: bool,
    locks: Option<u32>,
    held: bool,
}

/// M6.1702: whether `menu` locks the layer `node` of its PSD: as it sets the lock ([`Menu::psd_layer_lock`]), else as
/// the PSD has it (Encore's lock column, docs/encore-behavior.md 9.159).
pub(crate) fn node_locked(menu: &Menu, node: &PsdTreeNode) -> bool {
    node.id
        .and_then(|id| menu.psd_layer_lock(id))
        .unwrap_or(node.locked)
}

/// M6.1702: whether the row at `path` of `tree` is in a group `menu` locks ([`node_locked`]): its layers are locked with
/// it, as Encore's Direct Selection picks none (docs/encore-behavior.md 9.159), though they show no lock. M6.1706
/// (9.160): a button set, and a layer in one, only by the set's lock: a locked `(#)` page locks its other layers, while
/// Encore picks its sets and their layers all the same.
fn in_locked_group(menu: &Menu, tree: &[PsdTreeNode], path: &[usize]) -> bool {
    if psd_node(tree, path).is_some_and(|node| node.button.is_some()) {
        return false;
    }
    for length in (1..path.len()).rev() {
        let Some(outer) = path.get(..length).and_then(|outer| psd_node(tree, outer)) else {
            continue;
        };
        if node_locked(menu, outer) {
            return true;
        }
        if outer.button.is_some() {
            return false;
        }
    }
    false
}

/// M6.1702: the numbers of the button sets of page `page` (0: the top level's) among `nodes` that `menu` locks, or that
/// are in a group it locks (`held`: `nodes` are in one), onto `out`. M6.1706 (docs/encore-behavior.md 9.160): a set by
/// its own lock only (Encore picks the sets of a locked `(#)` page).
fn locked_sets(
    menu: &Menu,
    nodes: &[PsdTreeNode],
    (page, held): (usize, bool),
    out: &mut Vec<usize>,
) {
    for node in nodes {
        let locked = (held && node.button.is_none()) || node_locked(menu, node);
        if locked
            && let Some((found, number)) = node.button
            && found == page
        {
            out.push(number);
        }
        locked_sets(menu, &node.children, (page, locked), out);
    }
}

/// M6.1305: how Encore's Layers panel shows the bottom layer of a menu's PSD (docs/encore-behavior.md 9.18): the
/// row at `path` of `tree` when it is the bottom layer of the PSD (at its top level, and no group) and locked, and
/// whether the panel names it "Background" (the PSD does not). Once a motion video takes its place (`replaced`: or the
/// black left when the video was taken away), Encore renames it Background and locks it. M6.1512 (9.131): the PSD's
/// Background (`background`: without a transparency channel, as Photoshop keeps it) is locked from the start, and a
/// bottom layer with one is not, whatever its name (Encore's Direct Selection picks it and Delete takes it away). Only
/// the panel shows it so: the PSD and the menu stay as they are. `None`: not the bottom layer, or not locked.
/// M6.1687 (9.157): the bottom one of the layers the menu has not deleted (`gone`), as the video takes the place of the
/// next layer up once the PSD's bottom one is deleted (the menu draws it so, and Direct Selection does not pick it).
pub(crate) fn psd_background(
    tree: &[PsdTreeNode],
    path: &[usize],
    (replaced, background): (bool, bool),
    gone: &dyn Fn(&PsdTreeNode) -> bool,
) -> Option<bool> {
    let [index] = path else {
        return None;
    };
    let node = tree.get(*index)?;
    let bottom = tree.iter().rposition(|node| !gone(node)) == Some(*index) && !node.group;
    let named = node.name.trim() == BACKGROUND;
    (bottom && (replaced || background)).then_some(replaced && !named)
}

/// M6.1687: the bottom one of the top level of `tree` that the menu has not deleted (`gone`, Encore CS6: the next layer
/// up once the PSD's bottom one is deleted), a layer or a group; `None` when every one is deleted.
fn kept_bottom<'a>(
    tree: &'a [PsdTreeNode],
    gone: &dyn Fn(&PsdTreeNode) -> bool,
) -> Option<&'a PsdTreeNode> {
    tree.iter().rev().find(|node| !gone(node))
}

/// The name Encore gives the background's layer (the PSD's word, not one of the interface).
const BACKGROUND: &str = "Background";

/// A row of a PSD menu's Layers panel, for the keys (M6.1186): one of DiscCraft's own layers, or one of the PSD's
/// with what a click on its name does and the button set it is.
enum PsdKeyRow {
    Own(LayerRow),
    Tree(PsdClick, Option<(usize, usize)>),
}

/// Shift with the keys in the Layers panel (M6.1186): of the rows `between` that `pressed` spans (each its menu and
/// button where it is a button's set), the button sets of the menu of the one nearest the row the keys went to, and
/// that one. A layer that is not a button is not chosen with them; `None` when there is no button among them.
fn span_buttons(
    between: impl Iterator<Item = Option<(MenuId, usize)>>,
    pressed: crate::list_keys::Pressed,
) -> Option<(MenuId, Vec<usize>, usize)> {
    let first = *pressed.rows().start();
    let buttons: Vec<(usize, MenuId, usize)> = between
        .enumerate()
        .filter_map(|(at, button)| button.map(|(menu, index)| (first + at, menu, index)))
        .collect();
    let (_, menu, index) = buttons
        .iter()
        .min_by_key(|(at, ..)| at.abs_diff(pressed.row()))
        .copied()?;
    let others = buttons.iter().filter(|(_, other, _)| *other == menu);
    Some((menu, others.map(|(.., index)| *index).collect(), index))
}

/// The room of a row of the Layers panel and what it takes, under an id of its own (`key`): the same whichever rows
/// open or close above it, so that the keyboard stays on the row it chose when a page's group opens (M6.1186; a row
/// took its id from its place before).
fn row_space(ui: &mut Ui, key: impl std::hash::Hash + std::fmt::Debug) -> (Rect, egui::Response) {
    let width = ui.available_width().max(COLUMN * 6.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, ROW), Sense::hover());
    let id = egui::Id::unique("disccraft layers row").with(key);
    (rect, ui.interact(rect, id, Sense::click()))
}

/// Whether a row was clicked on its part `part` (the eye, the lock, the opener). A row pressed with the keyboard or by
/// assistive technology is pressed on its name: there is no pointer then (M6.1181: nothing came of such a press).
fn pressed_on(response: &egui::Response, part: Rect) -> bool {
    response.clicked()
        && response
            .interact_pointer_pos()
            .is_some_and(|at| part.contains(at))
}

/// A layer's name in what its row (`response`) has left after `icon_end`: one too long for the panel is shortened as the
/// lists' names are, and whole under the pointer (M6.1060: it ran out of the panel, its end nowhere to be read).
fn paint_name(
    ui: &Ui,
    response: egui::Response,
    icon_end: f32,
    name: &str,
    color: Color32,
) -> egui::Response {
    let rect = response.rect;
    let left = icon_end + NAME_GAP;
    let font = egui::FontId::proportional(NAME_TEXT);
    let right = rect.right().min(ui.clip_rect().right());
    let short = crate::theme::elided_in(ui, name, &font, right - left - NAME_GAP);
    let at = pos2(left, rect.center().y);
    let shown = short.as_deref().unwrap_or(name).to_owned();
    ui.painter()
        .text(at, egui::Align2::LEFT_CENTER, shown, font, color);
    match short {
        Some(_) => response.tip(name),
        None => response,
    }
}

/// The layer tree of the PSD at `path`, kept for the last 16 files by their path, length and time (M6.620; before, each
/// window kept its own, M10.47). Reading a large PSD takes seconds on a busy machine (a small one did too until M9.164,
/// photocraft#19880), and every new window, a project opened again or a test's, read it anew in its first pass. A file
/// saved again (PhotoCraft's round trip) is read again.
#[cfg(test)]
pub(crate) fn kept_psd_tree(path: &str) -> Option<std::sync::Arc<Vec<PsdTreeNode>>> {
    kept_psd_tree_with(path, &[])
}

/// [`kept_psd_tree`] with the layers `sets` names made button sets (M6.1523).
pub(crate) fn kept_psd_tree_with(
    path: &str,
    sets: &[disccraft_photo::LayerSet],
) -> Option<std::sync::Arc<Vec<PsdTreeNode>>> {
    kept_psd(path, sets).map(|(tree, _)| tree)
}

/// M6.1512: whether the bottom layer of the PSD at `path` is its Background (no transparency channel), which Encore's
/// Layers panel locks (docs/encore-behavior.md 9.131), read with the tree [`kept_psd_tree`] keeps.
pub(crate) fn kept_psd_background(path: &str) -> bool {
    kept_psd(path, &[]).is_some_and(|(_, background)| background)
}

/// [`kept_psd_tree`]'s tree and [`kept_psd_background`]'s Background of the PSD at `path`.
fn kept_psd(
    path: &str,
    sets: &[disccraft_photo::LayerSet],
) -> Option<(std::sync::Arc<Vec<PsdTreeNode>>, bool)> {
    type Kept = Vec<(
        (
            String,
            u64,
            Option<std::time::SystemTime>,
            Vec<disccraft_photo::LayerSet>,
        ),
        (std::sync::Arc<Vec<PsdTreeNode>>, bool),
    )>;
    static KEPT: std::sync::Mutex<Kept> = std::sync::Mutex::new(Vec::new());
    let metadata = std::fs::metadata(path).ok();
    let key = (
        path.to_owned(),
        metadata.as_ref().map_or(0, std::fs::Metadata::len),
        metadata.and_then(|metadata| metadata.modified().ok()),
        sets.to_vec(),
    );
    if let Ok(kept) = KEPT.lock()
        && let Some((_, (tree, background))) = kept.iter().find(|(known, _)| *known == key)
    {
        return Some((std::sync::Arc::clone(tree), *background));
    }
    let file = std::path::Path::new(path);
    let tree = std::sync::Arc::new(disccraft_photo::psd_layer_tree_with_sets(file, sets).ok()?);
    // (Read with the tree: the document is in the photo crate's cache then.)
    let background = disccraft_photo::bottom_is_background(file);
    if let Ok(mut kept) = KEPT.lock() {
        // (A menu with sets and one without, of one file, in turn: each keeps its own.)
        kept.retain(|(known, _)| known.0 != key.0 || known.3 != key.3);
        kept.push((key, (std::sync::Arc::clone(&tree), background)));
        // (Small: a tree is names and flags, no pixels.)
        if kept.len() > 16 {
            let _ = kept.remove(0);
        }
    }
    Some((tree, background))
}

/// M6.1524: puts `(!)` in front of the name of each layer of `tree` (and of its groups) whose PSD layer id `ids` has,
/// that is no group and whose name has none yet, as the menu's PSD is written ([`disccraft_menu::layer_replacements`];
/// M6.1535: in the place of a `(=n)` or `(%)` mark, [`disccraft_photo::replacement_layer_name`]).
pub(crate) fn name_replacement_layers(tree: &mut [PsdTreeNode], ids: &[u32]) {
    for node in tree {
        if node.group {
            name_replacement_layers(&mut node.children, ids);
        } else if node.id.is_some_and(|id| ids.contains(&id)) {
            node.name = disccraft_photo::replacement_layer_name(&node.name);
        }
    }
}

/// How many button sets page `page` of a PSD's layer tree has.
fn count_page_buttons(tree: &[PsdTreeNode], page: usize) -> usize {
    tree.iter()
        .map(|node| {
            usize::from(node.button.is_some_and(|(found, _)| found == page))
                + count_page_buttons(&node.children, page)
        })
        .sum()
}

/// A row's eye and lock (`hidden`, `locked`) and whether they are its own (a button set's own layers show the set's;
/// the background is always shown and locked).
fn layer_state(menu: &Menu, row: LayerRow) -> (bool, bool, bool) {
    let button = |index: usize| {
        menu.buttons
            .get(index)
            .map_or((false, false), |button| (button.hidden, button.locked))
    };
    match row {
        LayerRow::Button(index) => {
            let (hidden, locked) = button(index);
            (hidden, locked, true)
        }
        LayerRow::ButtonText(index)
        | LayerRow::ButtonThumbnail(index)
        | LayerRow::ButtonSubpicture(index) => {
            let (hidden, locked) = button(index);
            (hidden, locked, false)
        }
        LayerRow::Text(index) => menu.texts.get(index).map_or((false, false, true), |text| {
            (text.hidden, text.locked, true)
        }),
        LayerRow::Graphic(index) => menu
            .graphics
            .get(index)
            .map_or((false, false, true), |graphic| {
                (graphic.hidden, graphic.locked, true)
            }),
        LayerRow::Background => (false, true, false),
    }
}

/// The Craft icon of a row's layer.
fn layer_icon(menu: &Menu, row: LayerRow) -> Icon {
    match row {
        LayerRow::Button(_) => Icon::Folder,
        LayerRow::ButtonText(_) | LayerRow::Text(_) => Icon::Type,
        LayerRow::ButtonThumbnail(_) => Icon::Film,
        LayerRow::ButtonSubpicture(_) => Icon::Square,
        LayerRow::Graphic(index) => match menu.graphics.get(index).map(|graphic| graphic.kind) {
            Some(GraphicKind::Shape {
                shape: ShapeKind::Ellipse,
                ..
            }) => Icon::Ellipse,
            Some(GraphicKind::Shape { .. }) => Icon::Rectangle,
            _ => Icon::Image,
        },
        LayerRow::Background => Icon::Pen,
    }
}

/// What a click on the name of `node` (the PSD tree's row at `path`) does: a set selects its button, a page group shows
/// its page, a layer in a set selects the set's button, another selects the menu; M6.1331: with the direct selection
/// tool (`direct`), a layer that is no group is chosen itself.
fn psd_row_choice(
    tree: &[PsdTreeNode],
    path: &[usize],
    node: &PsdTreeNode,
    direct: bool,
) -> PsdClick {
    match (node.button, node.page, node.id) {
        (Some(button), _, _) => PsdClick::Button(button, false),
        (None, Some(page), _) => PsdClick::ShowPage(page),
        (None, None, Some(id)) if direct && !node.group => PsdClick::Layer(id, false),
        (None, None, _) => psd_owning_button(tree, path)
            .map_or(PsdClick::Menu, |button| PsdClick::Button(button, false)),
    }
}

#[cfg(test)]
mod tests {
    use super::{LayerRow, PanelRow, layer_rows, panel_rows};
    use super::{count_page_buttons, psd_node, psd_owning_button, psd_rows};
    use disccraft_menu::PsdTreeNode;

    fn node(name: &str, children: Vec<PsdTreeNode>) -> PsdTreeNode {
        PsdTreeNode {
            id: None,
            name: name.to_owned(),
            visible: true,
            locked: false,
            group: !children.is_empty(),
            page: None,
            button: None,
            children,
        }
    }

    /// M6.1305, as Encore's Layers panel shows a PSD menu (docs/encore-behavior.md 9.18): the bottom layer a motion
    /// video takes the place of is named Background there and locked. M6.1512 (9.131): the PSD's Background (no
    /// transparency channel) is locked from the start, under its own name; a bottom layer named Background with a
    /// transparency channel is not (Encore's Direct Selection picks it and Delete takes it away). Not a layer above it,
    /// nor one in a group, nor a group at the bottom.
    #[test]
    fn a_psds_bottom_layer_is_encores_background() {
        use super::{kept_bottom, psd_background};
        let kept = &|_: &PsdTreeNode| false;
        let tree = vec![
            node("(+) Play", vec![node("art", Vec::new())]),
            node("Deco", Vec::new()),
            node("Paper", Vec::new()),
        ];
        assert_eq!(psd_background(&tree, &[2], (true, false), kept), Some(true));
        assert_eq!(psd_background(&tree, &[2], (false, false), kept), None);
        assert_eq!(
            psd_background(&tree, &[2], (false, true), kept),
            Some(false)
        );
        assert_eq!(psd_background(&tree, &[1], (true, true), kept), None);
        assert_eq!(psd_background(&tree, &[0, 0], (true, true), kept), None);
        let named = vec![node("Deco", Vec::new()), node("Background", Vec::new())];
        assert_eq!(
            psd_background(&named, &[1], (false, true), kept),
            Some(false)
        );
        assert_eq!(
            psd_background(&named, &[1], (true, false), kept),
            Some(false)
        );
        // Named Background with a transparency channel: not locked (it was, by its name, before M6.1512).
        assert_eq!(psd_background(&named, &[1], (false, false), kept), None);
        let grouped = vec![
            node("Deco", Vec::new()),
            node("Back", vec![node("sky", Vec::new())]),
        ];
        assert_eq!(psd_background(&grouped, &[1], (true, true), kept), None);
        assert_eq!(psd_background(&grouped, &[1, 0], (true, true), kept), None);
        assert_eq!(psd_background(&[], &[0], (true, true), kept), None);
        // M6.1687 (Encore CS6, 9.157): once the bottom layer is deleted, the next one up is the bottom, locked.
        let paper_gone = &|node: &PsdTreeNode| node.name == "Paper";
        assert_eq!(
            psd_background(&tree, &[1], (true, false), paper_gone),
            Some(true)
        );
        assert_eq!(psd_background(&tree, &[2], (true, false), paper_gone), None);
        assert_eq!(
            psd_background(&tree, &[1], (false, false), paper_gone),
            None
        );
        assert_eq!(
            kept_bottom(&tree, paper_gone).map(|node| node.name.as_str()),
            Some("Deco")
        );
        // Only the button sets left: the bottom is a group (the video goes under them all, a Background of its own).
        let sets_kept = &|node: &PsdTreeNode| !node.group;
        assert!(kept_bottom(&tree, sets_kept).is_some_and(|node| node.group));
        assert_eq!(psd_background(&tree, &[0], (true, false), sets_kept), None);
        assert_eq!(
            kept_bottom(&tree, &|_: &PsdTreeNode| true).map(|node| node.name.as_str()),
            None
        );
    }

    /// M6.620: a PSD's layer tree is read once for every window while the file is as it was, and again once it is
    /// saved anew.
    #[test]
    fn a_psds_layer_tree_is_kept_until_the_file_changes() {
        #![allow(clippy::unwrap_used)]
        let dir = std::env::temp_dir().join(format!("disccraft-kept-tree-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = crate::sweep_tests::write_menu_psd(&dir);
        let text = path.to_string_lossy().into_owned();
        let first = super::kept_psd_tree(&text).unwrap();
        let again = super::kept_psd_tree(&text).unwrap();
        assert!(std::sync::Arc::ptr_eq(&first, &again), "kept");
        // Saved anew (another length): read again.
        disccraft_photo::write_layered_psd(
            &path,
            4,
            4,
            &[disccraft_photo::PsdLayer::Raster {
                name: "Only".to_owned(),
                rgba: vec![255; 4 * 4 * 4],
                visible: true,
            }],
        )
        .unwrap();
        let changed = super::kept_psd_tree(&text).unwrap();
        assert!(!std::sync::Arc::ptr_eq(&first, &changed));
        assert_eq!(changed.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// M10.47: a PSD menu's tree lists its layers from the top, a group's layers after it only while it is open;
    /// a layer inside a button set belongs to that set's button; each page counts its own sets.
    #[test]
    fn a_psd_tree_lists_its_open_groups_and_finds_each_layers_button() {
        let mut play = node(
            "(+) Play",
            vec![node("(=1)select", vec![]), node("Play", vec![])],
        );
        play.button = Some((0, 0));
        let mut back = node("(+) Back", vec![node("back", vec![])]);
        back.button = Some((1, 0));
        let mut page = node("(#) Page 1", vec![back]);
        page.page = Some(1);
        let tree = vec![node("Logo", vec![]), play, page, node("Background", vec![])];
        let names = |open: &dyn Fn(&[usize], &PsdTreeNode) -> bool| -> Vec<String> {
            psd_rows(&tree, open)
                .iter()
                .filter_map(|row| {
                    psd_node(&tree, &row.path)
                        .map(|node| format!("{}{}", "-".repeat(row.depth), node.name))
                })
                .collect()
        };
        assert_eq!(
            names(&|_, _| false),
            ["Logo", "(+) Play", "(#) Page 1", "Background"]
        );
        assert_eq!(
            names(&|_, node| node.page.is_some() || node.button.is_some()),
            [
                "Logo",
                "(+) Play",
                "-(=1)select",
                "-Play",
                "(#) Page 1",
                "-(+) Back",
                "--back",
                "Background"
            ]
        );
        assert_eq!(psd_owning_button(&tree, &[1, 1]), Some((0, 0)));
        assert_eq!(psd_owning_button(&tree, &[2, 0, 0]), Some((1, 0)));
        assert_eq!(psd_owning_button(&tree, &[0]), None);
        assert_eq!(
            (count_page_buttons(&tree, 0), count_page_buttons(&tree, 1)),
            (1, 1)
        );
    }

    /// M6.1259: the sets whose buttons were converted to objects are listed as plain groups, as in Encore's panel
    /// (docs/encore-behavior.md 9.43): named without the `(+)`, their `(=n)` layers shown, no button (a click selects
    /// the menu); on a page too, and only the sets picked.
    #[test]
    fn a_set_converted_to_an_object_is_listed_as_a_plain_group() {
        let hidden = |name: &str| PsdTreeNode {
            visible: false,
            ..node(name, vec![])
        };
        let mut play = node("(+) Play", vec![hidden("(=1)select"), node("Play", vec![])]);
        play.button = Some((0, 0));
        let mut next = node("(+) Next", vec![hidden("(=1) hl"), node("Next", vec![])]);
        next.button = Some((0, 1));
        let mut back = node("(+)Back", vec![node("in", vec![hidden("(=2) hl")])]);
        back.button = Some((1, 0));
        let mut page = node("(#) Page 1", vec![back]);
        page.page = Some(1);
        let tree = vec![play, next, page, node("Background", vec![])];
        let listed = super::with_objects(&tree, &|set| set == (0, 0) || set == (1, 0));
        let rows: Vec<(String, bool, Option<(usize, usize)>)> = psd_rows(&listed, &|_, _| true)
            .iter()
            .filter_map(|row| psd_node(&listed, &row.path))
            .map(|node| (node.name.clone(), node.visible, node.button))
            .collect();
        let row = |name: &str, visible: bool, button: Option<(usize, usize)>| {
            (name.to_owned(), visible, button)
        };
        assert_eq!(
            rows,
            [
                row("Play", true, None),
                row("(=1)select", true, None),
                row("Play", true, None),
                row("(+) Next", true, Some((0, 1))),
                row("(=1) hl", false, None),
                row("Next", true, None),
                row("(#) Page 1", true, None),
                row("Back", true, None),
                row("in", true, None),
                row("(=2) hl", true, None),
                row("Background", true, None),
            ]
        );
        assert_eq!(psd_owning_button(&listed, &[0, 1]), None);
        assert_eq!(count_page_buttons(&listed, 0), 1);
    }
    use disccraft_project::{Link, Project};

    /// A menu with pages lists them as Encore's `(#)` groups above the first page's layers, the last page on top
    /// (numbered from 0 as Encore does); an open group shows its page's own layers inside it, without a background.
    #[test]
    fn a_menus_pages_are_its_page_groups() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::default();
        let menu = project.add_menu(None)?;
        project.menu_mut(menu).ok_or("menu")?.buttons.clear();
        let _ = project.add_button(menu, "Play".to_owned(), None, Link::NotSet)?;
        let one = project.add_menu_page(menu)?;
        let two = project.add_menu_page(menu)?;
        let _ = project.add_button(one, "Back".to_owned(), None, Link::NotSet)?;
        let closed = panel_rows(&project, menu, |_| false, |_, _| false);
        assert_eq!(
            closed,
            vec![
                PanelRow::Page {
                    page: two,
                    number: 2
                },
                PanelRow::Page {
                    page: one,
                    number: 1
                },
                PanelRow::Layer {
                    menu,
                    row: LayerRow::Button(0),
                    nested: false
                },
                PanelRow::Layer {
                    menu,
                    row: LayerRow::Background,
                    nested: false
                },
            ]
        );
        let open = panel_rows(&project, menu, |page| page == one, |_, _| false);
        assert_eq!(
            open.get(2),
            Some(&PanelRow::Layer {
                menu: one,
                row: LayerRow::Button(0),
                nested: true
            })
        );
        assert_eq!(open.len(), closed.len() + 1);
        // A menu without pages lists its own layers only.
        let single = project.add_menu(None)?;
        assert!(
            panel_rows(&project, single, |_| true, |_, _| true)
                .iter()
                .all(|row| matches!(row, PanelRow::Layer { nested: false, .. }))
        );
        Ok(())
    }

    /// The rows go from the top layer down: the last button first, each button set with its text when it is open,
    /// then the texts and the background.
    #[test]
    fn layers_list_from_the_top_down() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::default();
        let menu = project.add_menu(None)?;
        let _ = project.add_button(menu, "One".to_owned(), None, Link::NotSet)?;
        let _ = project.add_button(menu, "Two".to_owned(), None, Link::NotSet)?;
        let mut menu = project.menu(menu).ok_or("menu")?.clone();
        menu.texts.push(disccraft_project::MenuText {
            frame_scale: None,
            effects: Default::default(),
            box_width: None,
            box_height: None,
            text: "Title".to_owned(),
            x: 0,
            y: 0,
            size: 30,
            color: None,
            font: None,
            font_style: None,
            format: Default::default(),
            shadow: None,
            orientation: Default::default(),
            vertical: false,
            hidden: false,
            locked: false,
            spans: Vec::new(),
            thread: None,
        });
        assert_eq!(
            layer_rows(&menu, |index| index == 1),
            vec![
                LayerRow::Button(1),
                LayerRow::ButtonText(1),
                LayerRow::Button(0),
                LayerRow::Text(0),
                LayerRow::Background
            ]
        );
        Ok(())
    }
}

#[cfg(test)]
mod bottom_left_tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use crate::app::Selection;
    use crate::ui_test::Window;
    use crate::workspace::Panel;
    use disccraft_photo::PsdLayer;
    use disccraft_project::MenuId;
    use serde_json::json;

    /// The rows the last pass told in the Layers panel, from the top: each one's name and marks (`locked`).
    fn told_rows(window: &Window) -> Vec<String> {
        let bodies = window.app.panel_bodies.iter();
        let mut bodies = bodies.filter(|(drawn, _)| *drawn == Panel::Layers);
        let (_, body) = *bodies.next().unwrap();
        let mut rows: Vec<(f32, String)> = (window.told().iter())
            .filter(|(_, node)| node.role() == egui::accesskit::Role::TreeItem)
            .filter_map(|(_, node)| {
                let at = node
                    .bounds()
                    .map(|b| egui::pos2(b.x0 as f32, b.y0 as f32))?;
                let name = node.label().unwrap_or("").to_owned();
                body.contains(at + egui::vec2(1.0, 1.0))
                    .then_some((at.y, name))
            })
            .collect();
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        rows.into_iter().map(|(_, name)| name).collect()
    }

    /// M6.1687, as Encore CS6 shows a PSD menu whose bottom layer was deleted before a video was set
    /// (docs/encore-behavior.md 9.157): the video takes the place of the layer left at the bottom, which the Layers panel
    /// calls Background and locks (it kept its own name, unlocked, and the deleted layer was taken for the bottom); with
    /// only button sets left, the video goes under them all, a locked Background row of its own (there was none).
    #[test]
    fn the_video_takes_the_place_of_the_bottom_layer_left() {
        let dir = disccraft_test_support::TempDir::new("layers-bottom-left").unwrap();
        let (w, h) = (720_u32, 480_u32);
        let fill = |(x0, y0, x1, y1): (u32, u32, u32, u32), colour: [u8; 4]| {
            let mut rgba = vec![0_u8; (w * h * 4) as usize];
            for y in y0..y1 {
                for x in x0..x1 {
                    let at = ((y * w + x) * 4) as usize;
                    rgba[at..at + 4].copy_from_slice(&colour);
                }
            }
            rgba
        };
        let raster = |name: &str, rgba: Vec<u8>| PsdLayer::Raster {
            name: name.to_owned(),
            rgba,
            visible: true,
        };
        let psd = dir.join("Left.psd");
        disccraft_photo::write_layered_psd(
            &psd,
            w,
            h,
            &[
                raster("Paper", fill((0, 0, 720, 480), [20, 30, 90, 255])),
                raster("Deco", fill((100, 220, 620, 240), [255, 255, 255, 255])),
                PsdLayer::Group {
                    name: "(+) One".to_owned(),
                    id: None,
                    children: vec![raster(
                        "art",
                        fill((100, 100, 300, 160), [220, 40, 40, 255]),
                    )],
                },
            ],
        )
        .unwrap();
        let bars = crate::sweep_tests::write_bars(&dir);
        let tree = disccraft_photo::psd_layer_tree(&psd).unwrap();
        let id_of = |name: &str| {
            let found = tree.iter().find(|node| node.name == name);
            found.and_then(|node| node.id).unwrap()
        };
        let (paper, deco) = (id_of("Paper"), id_of("Deco"));
        let mut seen = Vec::new();
        for deleted in [vec![paper], vec![paper, deco]] {
            let mut window = Window::new();
            window.ctx.enable_accesskit();
            window.app.language = crate::i18n::Language::En;
            let video = window.run("asset.import", json!({ "path": bars }))["asset"]
                .as_u64()
                .unwrap();
            let imported = window.run("menu.import", json!({ "path": psd.to_string_lossy() }));
            let menu = MenuId(imported["menu"].as_u64().unwrap());
            let _ = window.run(
                "menu.deletePsdLayers",
                json!({ "menu": menu.0, "layers": deleted }),
            );
            let _ = window.run(
                "menu.setBackground",
                json!({ "menu": menu.0, "video": video, "seconds": 4 }),
            );
            window.app.select(Selection::Menu(menu));
            window.app.show_panel(Panel::MenuViewer);
            window.app.show_panel(Panel::Layers);
            let _ = window.settle_media();
            let _ = window.settle();
            seen.push(told_rows(&window));
        }
        let locked = format!("Background, {}", crate::i18n::tl!("locked"));
        let deco_gone = &seen[0];
        assert!(
            deco_gone.last() == Some(&locked)
                && !deco_gone.iter().any(|row| row.starts_with("Deco")),
            "the bottom one deleted: {deco_gone:?}"
        );
        let sets_left = &seen[1];
        assert!(
            sets_left.last() == Some(&locked)
                && sets_left.iter().any(|row| row.starts_with("(+) One")),
            "only a set left: {sets_left:?}"
        );
    }
}
