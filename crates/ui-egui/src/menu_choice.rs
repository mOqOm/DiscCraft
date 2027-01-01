//! M6.1497 (docs/encore-behavior.md 9.126): what the direct selection tool chose on a menu together (layers of its PSD,
//! buttons, texts and images) taken as one, as Encore takes its mixed selection: Edit ▸ Clear takes all of it away in one
//! step and chooses nothing after (Encore chooses another button then: not copied, encore-behavior.md 10), the arrow keys
//! and a drag move all of it (presses one after another are one step), and Object ▸ Align and Distribute line it up on its
//! bounds or the safe area.

use crate::DiscCraftApp;
use crate::app::Selection;
use disccraft_project::{Align, Axis, Menu, MenuId, Rect};
use serde_json::json;

/// The arrow keys' step with Shift (frame pixels; the PSD's for its layers).
const BIG_STEP: i32 = 10;

/// One of the things chosen on a menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Chosen {
    /// A layer of the menu's PSD (its button, when the layer is in a set, follows it).
    Layer(u32),
    /// A button moved by its rectangle: one of DiscCraft's, or any when no layer is chosen.
    Button(usize),
    /// A text.
    Text(usize),
    /// An image or a shape.
    Graphic(usize),
}

/// A drag of all that is chosen: where it began on the screen, and how far it has gone (frame pixels, and the PSD's).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ChoiceDrag {
    pub(crate) menu: MenuId,
    pub(crate) origin: egui::Pos2,
    pub(crate) frame_delta: (i32, i32),
    pub(crate) psd_delta: (i64, i64),
}

/// The arrow-key moves made one after another: what they moved, and the history as the last left it. M6.1506: of the
/// project they moved it in ([`disccraft_engine::Session::document`]): a press in another project opened since, with as
/// many steps made there and the same things chosen on a menu of the same number, went into the last of its steps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct NudgeRun {
    document: u64,
    menu: MenuId,
    chosen: Vec<Chosen>,
    steps: u64,
    depth: usize,
}

/// An arrow-key press [`DiscCraftApp::begin_nudge`] began, for [`DiscCraftApp::end_nudge`]: the run it is of, and the
/// project's revision before it (M6.1612: a press that changed nothing leaves the run as the press before it left it).
pub(crate) struct NudgePress {
    run: NudgeRun,
    revision: u64,
    /// M6.1611, for the sweep's check of undo: whether it went into the last step.
    #[cfg(test)]
    joined: bool,
}

/// M6.1611, for the sweep's check of undo (`DISCCRAFT_SWEEP_ROUNDTRIP`): how many presses of the arrow keys went into
/// the last step ([`DiscCraftApp::end_nudge`]; M6.1612: those that changed the project), and the step the last press that made one made (its project's
/// [`disccraft_engine::Session::document`] and [`disccraft_engine::Session::steps_made`]): a change that made no step of
/// its own, told from one that made none.
#[cfg(test)]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Nudges {
    pub(crate) joined: u64,
    pub(crate) stepped: Option<(u64, u64)>,
}

/// Whether `chosen` is taken as one here: a text or an image is in it, or layers with buttons of DiscCraft's.
fn taken_as_one(chosen: &[Chosen]) -> bool {
    let has = |kind: fn(&Chosen) -> bool| chosen.iter().any(kind);
    has(|one| matches!(one, Chosen::Text(_) | Chosen::Graphic(_)))
        || (has(|one| matches!(one, Chosen::Layer(_)))
            && has(|one| matches!(one, Chosen::Button(_))))
}

/// `delta` held so that `rects` stay in the frame together (as a group of buttons moves).
fn kept_in_frame(rects: &[Rect], (dx, dy): (i32, i32), frame: (u16, u16)) -> (i32, i32) {
    let Some(group) = disccraft_project::bounds(rects) else {
        return (dx, dy);
    };
    let dx = dx.clamp(
        -i32::from(group.x),
        (i32::from(frame.0) - i32::from(group.x) - i32::from(group.w)).max(0),
    );
    let dy = dy.clamp(
        -i32::from(group.y),
        (i32::from(frame.1) - i32::from(group.y) - i32::from(group.h)).max(0),
    );
    (dx, dy)
}

/// `at` moved by `by`, kept on the frame's pixels (`size` of them).
fn shifted(at: u16, by: i32, size: u16) -> u16 {
    let moved = (i32::from(at) + by).clamp(0, i32::from(size.saturating_sub(1)));
    u16::try_from(moved).unwrap_or(at)
}

/// `rect` moved by (`dx`, `dy`) frame pixels, its size kept.
fn moved_rect(rect: Rect, (dx, dy): (i32, i32), frame: (u16, u16)) -> Rect {
    Rect {
        x: shifted(rect.x, dx, frame.0),
        y: shifted(rect.y, dy, frame.1),
        ..rect
    }
}

/// How far the arrow keys pressed in this pass go: a pixel each (Shift: [`BIG_STEP`]).
fn arrow_steps(ctx: &egui::Context) -> (i32, i32) {
    let (mut dx, mut dy) = (0_i32, 0_i32);
    ctx.input_mut(|input| {
        for (key, x, y) in [
            (egui::Key::ArrowLeft, -1, 0),
            (egui::Key::ArrowRight, 1, 0),
            (egui::Key::ArrowUp, 0, -1),
            (egui::Key::ArrowDown, 0, 1),
        ] {
            // The key with Shift first (as the key itself says it), then without.
            for (held, step) in [
                (egui::Modifiers::SHIFT, BIG_STEP),
                (egui::Modifiers::NONE, 1),
            ] {
                // (M6.1742: as many as presses.)
                let times = crate::panel_keys::presses(input, held, key);
                let times = i32::try_from(times).unwrap_or(0);
                dx += x * step * times;
                dy += y * step * times;
            }
        }
    });
    (dx, dy)
}

/// M6.1498: Encore's copies lie about 20 pixels right of and below what was copied (docs/encore-behavior.md 9.126).
const PASTE_STEP: u16 = 20;

/// What Edit ▸ Copy kept of what was chosen on a menu together (M6.1498): copies of its texts and graphics (in the
/// menu's order), its PSD's layers (by the menu and the PSD layer id) and its buttons.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct CopiedChoice {
    /// The menu it was copied from (M6.1505: pasted there, it goes a little right of and below; elsewhere it stays).
    from: Option<MenuId>,
    /// M6.1512: whether that menu is 16:9 (pasted on a DVD's menu of the other shape, it is made as wide on the screen),
    /// and the project's frame then (a frame of another size since, and it is pasted as it is): its shape when it was
    /// copied, which a menu deleted since (or made of another shape since) does not tell.
    widescreen: bool,
    frame: (u16, u16),
    texts: Vec<disccraft_project::MenuText>,
    graphics: Vec<disccraft_project::MenuGraphic>,
    layers: Vec<(MenuId, u32)>,
    buttons: Vec<crate::button_edit::ClipButton>,
    /// M6.1512: the left edge of the top button (the last of the menu's), and whether it is one of DiscCraft's own,
    /// drawn over the texts and images (one over a set of the PSD is drawn among its layers, under them).
    top_button: Option<(u16, bool)>,
}

/// The indexes `value` lists under `key`.
fn indexes_of(value: &serde_json::Value, key: &str) -> Vec<usize> {
    value
        .get(key)
        .and_then(serde_json::Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|index| index.as_u64().and_then(|index| usize::try_from(index).ok()))
                .collect()
        })
        .unwrap_or_default()
}

impl DiscCraftApp {
    /// What is chosen on `menu`, each once: its PSD's layers, the buttons that do not follow them (DiscCraft's own when
    /// a layer is chosen, else all), its texts and its images.
    pub(crate) fn menu_choice(&self, menu: &Menu) -> Vec<Chosen> {
        if self.selection != Selection::Menu(menu.id) {
            return Vec::new();
        }
        let layers = self.chosen_psd_layers(menu.id);
        let mut chosen: Vec<Chosen> = layers.iter().copied().map(Chosen::Layer).collect();
        chosen.extend(
            self.selected_buttons
                .iter()
                .copied()
                .filter(|index| *index < menu.buttons.len())
                .filter(|index| {
                    layers.is_empty()
                        || !disccraft_menu::draws_psd_set(&self.session.project, menu, *index)
                })
                .map(Chosen::Button),
        );
        chosen.extend(
            self.chosen_menu_texts(menu.id)
                .into_iter()
                .map(Chosen::Text),
        );
        chosen.extend(
            self.chosen_menu_graphics(menu.id)
                .into_iter()
                .map(Chosen::Graphic),
        );
        chosen
    }

    /// M6.1487 (docs/encore-behavior.md 9.130): whether `point` is on one of the things chosen on `menu` (a button, a
    /// text, an image, or a layer of its PSD), where Encore's right-click keeps all that is chosen.
    pub(crate) fn on_menu_choice(
        &self,
        menu: &Menu,
        frame: (u16, u16),
        canvas: egui::Rect,
        point: egui::Pos2,
    ) -> bool {
        use crate::menu_tools::MenuObject;
        if self.selection != Selection::Menu(menu.id) {
            return false;
        }
        let own = match self.object_under(menu, frame, canvas, point) {
            Some(MenuObject::Button(index)) => self.button_selected(index),
            Some(MenuObject::Text(index)) => self.chosen_menu_texts(menu.id).contains(&index),
            Some(MenuObject::Graphic(index)) => self.chosen_menu_graphics(menu.id).contains(&index),
            None => false,
        };
        own || self
            .psd_layer_at(menu, frame, canvas, point)
            .is_some_and(|id| self.chosen_psd_layers(menu.id).contains(&id))
    }

    /// M6.1487: whether Edit ▸ Clear and the Menu Viewer's Clear have something to take away on `menu`: a button, a
    /// text or an image chosen, alone or together (as Delete takes it away). Before, Edit ▸ Clear was grey with a text
    /// or an image chosen alone, and the viewer's Clear with texts and images chosen together. M6.1512: a layer of its
    /// PSD that Clear deletes (or whose button it deletes, [`Self::layers_cleared`]): not the locked bottom layer alone
    /// (the PSD's Background, which Encore's Delete leaves), which the Layers panel's row still chooses.
    pub(crate) fn has_menu_object_chosen(&self, menu: MenuId) -> bool {
        self.selection == Selection::Menu(menu)
            && (!self.selected_buttons.is_empty()
                || !self.chosen_menu_texts(menu).is_empty()
                || !self.chosen_menu_graphics(menu).is_empty()
                || self.psd_layers_clearable(menu))
    }

    /// M6.1512: whether Clear takes away a layer of `menu`'s PSD chosen, or the button over a set of them.
    fn psd_layers_clearable(&self, menu: MenuId) -> bool {
        let layers = self.chosen_psd_layers(menu);
        !layers.is_empty()
            && self.session.project.menu(menu).is_some_and(|shown| {
                let (gone, buttons) = self.layers_cleared(shown, &layers);
                !gone.is_empty() || !buttons.is_empty()
            })
    }

    /// The frame rectangles of DiscCraft's own things in `chosen` (the buttons, texts and images; not the layers, which
    /// may go past the frame).
    fn own_rects(menu: &Menu, chosen: &[Chosen]) -> Vec<Rect> {
        chosen
            .iter()
            .filter_map(|one| match one {
                Chosen::Layer(_) => None,
                Chosen::Button(index) => menu.buttons.get(*index).map(|button| button.rect),
                Chosen::Text(index) => menu
                    .texts
                    .get(*index)
                    .map(|text| disccraft_menu::text_bounds(menu, text)),
                Chosen::Graphic(index) => menu.graphics.get(*index).map(|graphic| {
                    disccraft_project::rotated_bounds(graphic.rect, graphic.orientation.angle)
                }),
            })
            .collect()
    }

    /// The frame rectangle `one` covers on `menu` (as drawn: a text's lines, a turned image's bounds).
    fn choice_rect(&self, menu: &Menu, frame: (u16, u16), one: Chosen) -> Option<Rect> {
        match one {
            Chosen::Layer(id) => self.psd_layer_frame_rect(menu, frame, id),
            own => Self::own_rects(menu, &[own]).first().copied(),
        }
    }

    /// Moves each of `moves` by its own frame pixels (a layer by the PSD's ones `psd` says, else by those the frame's
    /// come to), as one step: the layers in one command, the buttons in one, each text and image in its own.
    /// What is chosen stays chosen.
    fn move_choice(
        &mut self,
        menu: &Menu,
        frame: (u16, u16),
        moves: &[(Chosen, (i32, i32))],
        psd: Option<(i64, i64)>,
    ) {
        let kept = (
            self.selected_psd_layers.clone(),
            self.selected_buttons.clone(),
            self.selected_texts.clone(),
            self.selected_graphics.clone(),
        );
        let layers: Vec<(u32, (i64, i64))> = moves
            .iter()
            .filter_map(|(one, delta)| match one {
                Chosen::Layer(id) => Some((
                    *id,
                    psd.unwrap_or_else(|| self.frame_to_psd_delta(menu, frame, *delta)),
                )),
                _ => None,
            })
            .filter(|(_, delta)| *delta != (0, 0))
            .collect();
        self.move_psd_layers_by(menu, &layers);
        let buttons: Vec<(usize, Rect)> = moves
            .iter()
            .filter(|(_, delta)| *delta != (0, 0))
            .filter_map(|(one, delta)| match one {
                Chosen::Button(index) => menu
                    .buttons
                    .get(*index)
                    .map(|button| (*index, moved_rect(button.rect, *delta, frame))),
                _ => None,
            })
            .collect();
        if !buttons.is_empty() {
            self.commit_button_rects(menu.id, &buttons);
        }
        for (one, delta) in moves.iter().filter(|(_, delta)| *delta != (0, 0)) {
            self.move_text_or_image(menu, frame, *one, *delta);
        }
        if self.selection == Selection::Menu(menu.id) {
            (
                self.selected_psd_layers,
                self.selected_buttons,
                self.selected_texts,
                self.selected_graphics,
            ) = kept;
        }
    }

    /// Moves `one`, when it is a text or an image, by (`dx`, `dy`) frame pixels (kept on the frame).
    fn move_text_or_image(
        &mut self,
        menu: &Menu,
        frame: (u16, u16),
        one: Chosen,
        (dx, dy): (i32, i32),
    ) {
        match one {
            Chosen::Text(index) => {
                if let Some(text) = menu.texts.get(index) {
                    let (x, y) = (shifted(text.x, dx, frame.0), shifted(text.y, dy, frame.1));
                    let _ = self.run_command(
                        "menu.setText",
                        json!({"menu": menu.id.0, "index": index, "x": x, "y": y}),
                    );
                }
            }
            Chosen::Graphic(index) => {
                if let Some(graphic) = menu.graphics.get(index) {
                    let rect = moved_rect(graphic.rect, (dx, dy), frame);
                    let _ = self.run_command(
                        "menu.setGraphic",
                        json!({"menu": menu.id.0, "index": index,
                            "x": rect.x, "y": rect.y, "w": rect.w, "h": rect.h}),
                    );
                }
            }
            Chosen::Layer(_) | Chosen::Button(_) => {}
        }
    }

    /// Moves all of `chosen` by `delta` frame pixels (the layers by `psd` of the PSD's), DiscCraft's own things kept in
    /// the frame together.
    fn move_all_chosen(
        &mut self,
        menu: &Menu,
        frame: (u16, u16),
        chosen: &[Chosen],
        (delta, psd): ((i32, i32), (i64, i64)),
    ) {
        let delta = kept_in_frame(&Self::own_rects(menu, chosen), delta, frame);
        let moves: Vec<(Chosen, (i32, i32))> = chosen.iter().map(|one| (*one, delta)).collect();
        self.move_choice(menu, frame, &moves, Some(psd));
    }

    /// The arrow keys with a text or an image chosen (alone too), or layers with buttons of DiscCraft's: move all that
    /// is chosen a pixel (Shift: ten), the layers a pixel of the PSD as [`Self::nudge_psd_layers`] does and the rest a
    /// pixel of the frame, as Encore moves its text with its layers. Presses one after another with nothing done between
    /// are one step, as Encore's one Ctrl+Z takes them back. Whether it took the keys.
    pub(crate) fn nudge_menu_choice(
        &mut self,
        ctx: &egui::Context,
        menu: &Menu,
        frame: (u16, u16),
    ) -> bool {
        let chosen = self.menu_choice(menu);
        if !taken_as_one(&chosen)
            || crate::panel_keys::keys_taken(ctx)
            || egui::Popup::is_any_open(ctx)
        {
            return false;
        }
        let (dx, dy) = arrow_steps(ctx);
        if (dx, dy) == (0, 0) {
            return true;
        }
        let run = self.begin_nudge(menu.id, chosen.clone());
        self.move_all_chosen(
            menu,
            frame,
            &chosen,
            ((dx, dy), (i64::from(dx), i64::from(dy))),
        );
        self.end_nudge(run);
        true
    }

    /// Before an arrow-key move of `chosen` on `menu`: when the last step is the arrow keys' move of the same, with
    /// nothing done or taken back since, what this one changes goes into it, as Encore's one Ctrl+Z takes presses one
    /// after another back (M6.1497; M6.1505: buttons alone and layers alone too, docs/encore-behavior.md 9.128). Give
    /// what it returns to [`Self::end_nudge`] after the move.
    pub(crate) fn begin_nudge(&mut self, menu: MenuId, chosen: Vec<Chosen>) -> NudgePress {
        let run = NudgeRun {
            document: self.session.document(),
            menu,
            chosen,
            steps: self.session.steps_made(),
            depth: self.session.undo_depth(),
        };
        let joins = self.nudge_run.as_ref() == Some(&run) && !self.session.can_redo();
        if joins {
            self.session.join_last_step();
        }
        NudgePress {
            run,
            revision: self.session.revision,
            #[cfg(test)]
            joined: joins,
        }
    }

    /// After the arrow-key move [`Self::begin_nudge`] began: the history as it left it, for the next press. M6.1612: a
    /// press that changed nothing (what is chosen against the frame's edge) made no step and went into none: the run
    /// goes on from the press before it when that was of the same things with nothing done since, and else there is
    /// none. (It was taken with the history as it was, and the next press, which moved, went into the step of the edit
    /// made before, which one Undo then took back with it.)
    pub(crate) fn end_nudge(&mut self, press: NudgePress) {
        let run = press.run;
        if self.session.revision == press.revision {
            if self.nudge_run.as_ref() != Some(&run) {
                self.nudge_run = None;
            }
            return;
        }
        #[cfg(test)]
        {
            if press.joined {
                self.nudges.joined += 1;
            }
            if self.session.steps_made() != run.steps {
                self.nudges.stepped = Some((self.session.document(), self.session.steps_made()));
            }
        }
        self.nudge_run = Some(NudgeRun {
            steps: self.session.steps_made(),
            depth: self.session.undo_depth(),
            ..run
        });
    }

    /// A press of the direct selection tool on one of the things chosen (`anywhere`, the move tool's: on anything but
    /// a text, image or button of DiscCraft's not chosen), with more than one thing chosen taken as one: starts a drag
    /// of all of it ([`Self::continue_choice_drag`]). Whether it did.
    pub(crate) fn start_choice_drag(
        &mut self,
        menu: &Menu,
        (frame, canvas): ((u16, u16), egui::Rect),
        point: egui::Pos2,
        anywhere: bool,
    ) -> bool {
        let chosen = self.menu_choice(menu);
        if chosen.len() < 2 || !taken_as_one(&chosen) {
            return false;
        }
        if self.on_chosen_layer_handle(menu, frame, canvas, point) {
            return false;
        }
        let own = match self.object_under(menu, frame, canvas, point) {
            Some(crate::menu_tools::MenuObject::Text(index)) => Some(Chosen::Text(index)),
            Some(crate::menu_tools::MenuObject::Graphic(index)) => Some(Chosen::Graphic(index)),
            Some(crate::menu_tools::MenuObject::Button(index))
                if !disccraft_menu::draws_psd_set(&self.session.project, menu, index) =>
            {
                Some(Chosen::Button(index))
            }
            _ => None,
        };
        let on_choice = match own {
            Some(one) => chosen.contains(&one),
            None => {
                anywhere
                    || self
                        .psd_layer_at(menu, frame, canvas, point)
                        .is_some_and(|id| chosen.contains(&Chosen::Layer(id)))
            }
        };
        if !on_choice {
            return false;
        }
        self.choice_drag = Some(ChoiceDrag {
            menu: menu.id,
            origin: point,
            frame_delta: (0, 0),
            psd_delta: (0, 0),
        });
        true
    }

    /// Follows a drag of all that is chosen (its outlines go with the pointer); on release moves all of it, one step.
    pub(crate) fn continue_choice_drag(
        &mut self,
        ui: &egui::Ui,
        menu: &Menu,
        frame: (u16, u16),
        canvas: egui::Rect,
    ) {
        let Some(mut drag) = self.choice_drag else {
            return;
        };
        if drag.menu != menu.id {
            self.choice_drag = None;
            return;
        }
        let chosen = self.menu_choice(menu);
        if let Some(point) = ui.input(|i| i.pointer.interact_pos()) {
            let (x0, y0) = crate::menu_editor::to_frame_point(drag.origin, frame, canvas);
            let (x1, y1) = crate::menu_editor::to_frame_point(point, frame, canvas);
            drag.frame_delta =
                kept_in_frame(&Self::own_rects(menu, &chosen), (x1 - x0, y1 - y0), frame);
            drag.psd_delta = self.screen_to_psd_delta(menu, frame, canvas, point - drag.origin);
        }
        if !ui.input(|i| i.pointer.any_released()) {
            self.choice_drag = Some(drag);
            return;
        }
        self.choice_drag = None;
        self.move_all_chosen(menu, frame, &chosen, (drag.frame_delta, drag.psd_delta));
    }

    /// While all that is chosen on `menu` is dragged: how far it has gone in the frame.
    pub(crate) fn choice_dragged(&self, menu: MenuId) -> Option<(i32, i32)> {
        self.choice_drag
            .filter(|drag| drag.menu == menu)
            .map(|drag| drag.frame_delta)
    }

    /// While all that is chosen on `menu` is dragged: how far its PSD's layers have gone (the PSD's pixels).
    pub(crate) fn choice_dragged_layers(&self, menu: MenuId) -> Option<(i64, i64)> {
        self.choice_drag
            .filter(|drag| drag.menu == menu)
            .map(|drag| drag.psd_delta)
    }

    /// Where button `index` of `menu` is drawn while all that is chosen is dragged, when it goes with it.
    pub(crate) fn choice_drag_rect(
        &self,
        menu: &Menu,
        index: usize,
        frame: (u16, u16),
    ) -> Option<Rect> {
        let delta = self.choice_dragged(menu.id)?;
        if !self.menu_choice(menu).contains(&Chosen::Button(index)) {
            return None;
        }
        menu.buttons
            .get(index)
            .map(|button| moved_rect(button.rect, delta, frame))
    }

    /// Edit ▸ Clear with texts or images chosen (alone or with other things), or layers of the menu's PSD (M6.1505): takes
    /// all that is chosen away in one step, as Encore's Delete (the buttons with their sets, as Clear takes a button
    /// away; a layer alone, its set's button kept: [`Self::layers_cleared`]), and chooses nothing after (Encore chooses
    /// another button: not copied, docs/encore-behavior.md 10). Whether it took the Clear.
    pub(crate) fn remove_menu_choice(&mut self) -> bool {
        let Some(menu) = self
            .edit_menu_target()
            .and_then(|id| self.session.project.menu(id))
            .cloned()
        else {
            return false;
        };
        let id = menu.id;
        let mut texts = self.chosen_menu_texts(id);
        let mut graphics = self.chosen_menu_graphics(id);
        let layers = self.chosen_psd_layers(id);
        if texts.is_empty() && graphics.is_empty() && layers.is_empty() {
            return false;
        }
        texts.sort_unstable();
        texts.dedup();
        graphics.sort_unstable();
        graphics.dedup();
        // The buttons chosen that do not follow the layers (all of them when no layer is chosen), and those over the sets
        // whose every layer is chosen.
        let (gone, emptied) = self.layers_cleared(&menu, &layers);
        let mut buttons: Vec<usize> = if layers.is_empty() {
            std::mem::take(&mut self.selected_buttons)
        } else {
            self.menu_choice(&menu)
                .into_iter()
                .filter_map(|one| match one {
                    Chosen::Button(index) => Some(index),
                    _ => None,
                })
                .collect()
        };
        buttons.extend(emptied);
        buttons.sort_unstable();
        buttons.dedup();
        for index in texts.iter().rev() {
            let _ = self.run_command("menu.removeText", json!({"menu": id.0, "index": index}));
        }
        for index in graphics.iter().rev() {
            let _ = self.run_command("menu.removeGraphic", json!({"menu": id.0, "index": index}));
        }
        if !gone.is_empty() {
            let _ = self.run_command(
                "menu.deletePsdLayers",
                json!({"menu": id.0, "layers": gone}),
            );
        }
        if !buttons.is_empty() {
            let _ = self.run_command(
                "menu.removeButtons",
                crate::gui_params::button_indexes(id.0, &buttons),
            );
        }
        self.select(Selection::Menu(id));
        true
    }

    /// M6.1505 (docs/encore-behavior.md 9.128): of the layers of `menu`'s PSD chosen (`layers`), those Clear deletes, as
    /// Encore's Clear takes a layer away and leaves its set's button over the layers left; and the buttons it deletes
    /// instead, those over sets whose every layer is chosen (Encore leaves such a button, drawing nothing and picked
    /// nowhere: not copied, encore-behavior.md 10). The PSD's bottom layer stays when it is locked (M6.1512: its
    /// Background, or a motion menu's video takes its place), and so do the layers of a set no button draws that are all
    /// its layers.
    fn layers_cleared(&self, menu: &Menu, layers: &[u32]) -> (Vec<u32>, Vec<usize>) {
        let (mut gone, mut buttons) = (Vec::new(), Vec::new());
        if layers.is_empty() {
            return (gone, buttons);
        }
        let Some(boxes) = crate::psd_layer_tool::layer_boxes(&self.session.project, menu) else {
            return (gone, buttons);
        };
        for id in layers {
            let Some(found) = boxes.layers.iter().find(|found| found.id == *id) else {
                continue;
            };
            if disccraft_menu::psd_layer_locked(menu, found) || gone.contains(id) {
                continue;
            }
            let Some(set) = found.set else {
                gone.push(*id);
                continue;
            };
            let emptied = boxes
                .layers
                .iter()
                .filter(|other| other.set == Some(set))
                .all(|other| layers.contains(&other.id));
            if !emptied {
                gone.push(*id);
            } else if let Some(index) =
                menu.buttons.iter().enumerate().position(|(index, button)| {
                    button.psd_layer == Some(set)
                        && disccraft_menu::draws_psd_set(&self.session.project, menu, index)
                })
            {
                buttons.push(index);
            }
        }
        (gone, buttons)
    }

    /// Object ▸ Align with more than one thing chosen taken as one: lines all of it up on its bounds (or the safe
    /// area), as Encore lines its text and layers up (each by the frame rectangle it covers). Whether it took it.
    pub(crate) fn align_menu_choice(&mut self, align: Align) -> bool {
        let to_safe_area = self.align_to_safe_area;
        self.arrange_menu_choice(to_safe_area, |rects, area| {
            disccraft_project::align_rects(rects, align, area)
        })
    }

    /// Object ▸ Distribute the same way: equal gaps between all that is chosen.
    pub(crate) fn distribute_menu_choice(&mut self, axis: Axis) -> bool {
        let to_safe_area = self.distribute_to_safe_area;
        self.arrange_menu_choice(to_safe_area, |rects, area| {
            disccraft_project::distribute_rects(rects, axis, area)
        })
    }

    /// Whether Object ▸ Align or Distribute can line up what is chosen taken as one (two things, or one to the safe
    /// area).
    pub(crate) fn can_arrange_choice(&self, to_safe_area: bool) -> bool {
        let needed = if to_safe_area { 1 } else { 2 };
        self.edit_menu_target()
            .and_then(|id| self.session.project.menu(id))
            .is_some_and(|menu| {
                let chosen = self.menu_choice(menu);
                chosen.len() >= needed && taken_as_one(&chosen)
            })
    }

    fn arrange_menu_choice(
        &mut self,
        to_safe_area: bool,
        layout: impl Fn(&[Rect], Option<Rect>) -> Vec<Rect>,
    ) -> bool {
        if !self.can_arrange_choice(to_safe_area) {
            return false;
        }
        let Some(menu) = self
            .edit_menu_target()
            .and_then(|id| self.session.project.menu(id))
            .cloned()
        else {
            return false;
        };
        let frame = disccraft_project::frame_size(&self.session.project.settings);
        let placed: Vec<(Chosen, Rect)> = self
            .menu_choice(&menu)
            .into_iter()
            .filter_map(|one| Some((one, self.choice_rect(&menu, frame, one)?)))
            .collect();
        let rects: Vec<Rect> = placed.iter().map(|(_, rect)| *rect).collect();
        let area = to_safe_area.then(|| disccraft_project::safe_area(frame));
        let laid = layout(&rects, area);
        let moves: Vec<(Chosen, (i32, i32))> = placed
            .iter()
            .zip(&laid)
            .map(|((one, was), now)| {
                (
                    *one,
                    (
                        i32::from(now.x) - i32::from(was.x),
                        i32::from(now.y) - i32::from(was.y),
                    ),
                )
            })
            .collect();
        self.move_choice(&menu, frame, &moves, None);
        self.explain_overlap();
        true
    }

    /// M6.1498: whether Edit ▸ Copy keeps what is chosen on the menu in use for Edit ▸ Paste: a text or an image (alone
    /// too), or layers of its PSD with buttons of DiscCraft's ([`taken_as_one`]).
    pub(crate) fn can_copy_menu_choice(&self) -> bool {
        self.edit_menu_target()
            .and_then(|id| self.session.project.menu(id))
            .is_some_and(|menu| taken_as_one(&self.menu_choice(menu)))
    }

    /// M6.1498: Edit ▸ Copy (and Cut) when [`Self::can_copy_menu_choice`]: keeps copies of all that is chosen for Edit ▸
    /// Paste, as Encore copies its layers; on the system's clipboard a note of it, so that buttons copied in another
    /// DiscCraft after it are what Paste makes here. Whether it did.
    pub(crate) fn copy_menu_choice(&mut self, ctx: &egui::Context) -> bool {
        let Some(copied) = self.copied_choice() else {
            return false;
        };
        let note = json!({ "disccraftMenuObjects": {
            "texts": copied.texts.len(),
            "graphics": copied.graphics.len(),
            "psdLayers": copied.layers.len(),
            "buttons": copied.buttons.len(),
        }});
        ctx.copy_text(note.to_string());
        self.choice_clipboard = Some(copied);
        // What was copied last is what Paste makes (M6.1230).
        self.cue_clipboard = None;
        self.project_clipboard = Selection::None;
        true
    }

    /// Copies of all that is chosen on the menu in use when [`Self::can_copy_menu_choice`]: its texts and images (in the
    /// menu's order), its PSD's layers and its buttons.
    fn copied_choice(&self) -> Option<CopiedChoice> {
        let menu = self
            .edit_menu_target()
            .and_then(|id| self.session.project.menu(id))?;
        let chosen = self.menu_choice(menu);
        if !taken_as_one(&chosen) {
            return None;
        }
        let mut copied = CopiedChoice {
            from: Some(menu.id),
            widescreen: menu.widescreen,
            frame: disccraft_project::frame_size(&self.session.project.settings),
            ..CopiedChoice::default()
        };
        let (mut texts, mut graphics) = (Vec::new(), Vec::new());
        let mut top_button = None;
        for one in chosen {
            match one {
                Chosen::Layer(layer) => copied.layers.push((menu.id, layer)),
                Chosen::Button(index) => {
                    if let Some(button) = menu.buttons.get(index) {
                        copied
                            .buttons
                            .push(crate::button_edit::ClipButton::of(button));
                        if top_button.is_none_or(|(top, _)| index > top) {
                            top_button = Some((index, button.rect.x));
                        }
                    }
                }
                Chosen::Text(index) => texts.push(index),
                Chosen::Graphic(index) => graphics.push(index),
            }
        }
        copied.top_button = top_button.map(|(index, left)| {
            let own = !disccraft_menu::draws_psd_set(&self.session.project, menu, index);
            (left, own)
        });
        // In the menu's order (the lowest first), as they are drawn.
        texts.sort_unstable();
        graphics.sort_unstable();
        copied.texts = texts
            .iter()
            .filter_map(|index| menu.texts.get(*index).cloned())
            .collect();
        copied.graphics = graphics
            .iter()
            .filter_map(|index| menu.graphics.get(*index).cloned())
            .collect();
        Some(copied)
    }

    /// M6.1498: Edit ▸ Paste of what [`Self::copy_menu_choice`] kept, on the menu in use, as Encore pastes its layers:
    /// copies in no button set, the PSD's layers as images; the buttons where there is room for them, as Paste puts
    /// buttons. M6.1505 (docs/encore-behavior.md 9.128): on the menu they were copied from 20 pixels right of and below
    /// where they were (kept in the frame together; pasted again, there again), on another menu where they were, on a
    /// DVD's menu of the other shape as wide on the screen (M6.1512, docs/encore-behavior.md 9.131: their places across
    /// from the left edge of the top one, which stays, and their widths 3/4 onto 16:9, 4/3 onto 4:3; the buttons too).
    /// All of them chosen after, in one step. Whether it pasted.
    pub(crate) fn paste_menu_choice(&mut self) -> bool {
        let (Some(id), Some(copied)) = (self.edit_menu_target(), self.choice_clipboard.clone())
        else {
            return false;
        };
        let step = if copied.from == Some(id) {
            PASTE_STEP
        } else {
            0
        };
        self.paste_copied_choice(id, &copied, step)
    }

    /// M6.1505 (docs/encore-behavior.md 9.128): Edit ▸ Duplicate when [`Self::can_copy_menu_choice`]: copies of all that
    /// is chosen 20 pixels right of and below it, chosen after, in one step, as Encore duplicates its layers; what Copy
    /// kept stays. Whether it did.
    pub(crate) fn duplicate_menu_choice(&mut self) -> bool {
        let (Some(id), Some(copied)) = (self.edit_menu_target(), self.copied_choice()) else {
            return false;
        };
        self.paste_copied_choice(id, &copied, PASTE_STEP)
    }

    /// Pastes `copied` on menu `id`, `step` pixels right of and below where it was, and chooses all of it.
    fn paste_copied_choice(&mut self, id: MenuId, copied: &CopiedChoice, step: u16) -> bool {
        let (mut texts, mut graphics) = (Vec::new(), Vec::new());
        // M6.1512 (docs/encore-behavior.md 9.131): on a DVD's menu of the other shape all is made as wide on the screen
        // about the left edge of the top one: a button of DiscCraft's own (over the texts and images), else what the
        // engine takes (the last text, image or layer), else the top button.
        let own_top = copied
            .top_button
            .filter(|(_, own)| *own)
            .map(|(left, _)| left);
        let mut left = own_top;
        let frame = disccraft_project::frame_size(&self.session.project.settings);
        let copied_shape = (copied.frame == frame).then_some(copied.widescreen);
        if !(copied.texts.is_empty() && copied.graphics.is_empty() && copied.layers.is_empty()) {
            let layers: Vec<serde_json::Value> = copied
                .layers
                .iter()
                .map(|(menu, layer)| json!({ "menu": menu.0, "layer": layer }))
                .collect();
            // (For the places on a menu of the other shape: the shape of the menu it was copied on then, in the same frame.
            // M6.1514 left out the menu it was copied on when it was gone since, which the paste refused, and nothing was
            // pasted; M6.1512: then nothing was made as wide on the screen, the buttons were.)
            let params = json!({
                "menu": id.0,
                "texts": copied.texts,
                "graphics": copied.graphics,
                "psdLayers": layers,
                "dx": step,
                "dy": step,
                "fromWidescreen": copied_shape,
                "left": own_top,
            });
            let Some(pasted) = self.run_command("menu.pasteObjects", params) else {
                return false;
            };
            texts = indexes_of(&pasted, "texts");
            graphics = indexes_of(&pasted, "graphics");
            left = left.or_else(|| {
                pasted
                    .get("left")
                    .and_then(serde_json::Value::as_u64)
                    .and_then(|left| u16::try_from(left).ok())
            });
        }
        let buttons = if copied.buttons.is_empty() {
            Vec::new()
        } else {
            let scale = copied_shape
                .zip(self.session.project.menu(id))
                .and_then(|(from, menu)| {
                    disccraft_project::pasted_width_scale(frame, from, menu.widescreen)
                });
            let widened: Vec<crate::button_edit::ClipButton> =
                match (scale, left.or(copied.top_button.map(|(left, _)| left))) {
                    (Some(scale), Some(left)) => copied
                        .buttons
                        .iter()
                        .map(|button| button.widened((scale, left), frame.0, copied.widescreen))
                        .collect(),
                    _ => copied.buttons.clone(),
                };
            let rects: Vec<Rect> = widened.iter().map(|button| button.rect).collect();
            let along = kept_in_frame(&rects, (i32::from(step), i32::from(step)), frame);
            let moved: Vec<crate::button_edit::ClipButton> = widened
                .iter()
                .map(|button| crate::button_edit::ClipButton {
                    rect: moved_rect(button.rect, along, frame),
                    ..button.clone()
                })
                .collect();
            self.paste_button_copies(id, &moved)
        };
        if buttons.is_empty() {
            self.select(Selection::Menu(id));
        } else {
            self.set_button_selection(id, buttons);
        }
        self.selected_texts = texts;
        self.selected_graphics = graphics;
        true
    }
}

#[cfg(test)]
mod tests {
    use crate::app::Selection;
    use crate::menu_text::Tool;
    use crate::ui_test::Window;
    use disccraft_project::{MenuId, Rect};
    use egui::{Key, Modifiers, PointerButton};
    use serde_json::{Value, json};

    /// The screen point of the menu's frame pixel (`x`, `y`) in the Menu Viewer.
    fn on_frame(window: &Window, x: u16, y: u16) -> egui::Pos2 {
        window.on_menu_canvas(Rect { x, y, w: 1, h: 1 }).min
    }

    /// The viewer's ground on the right of the menu, across from frame row `y`.
    fn ground(window: &Window, y: u16) -> egui::Pos2 {
        egui::pos2(on_frame(window, 719, 0).x + 30.0, on_frame(window, 0, y).y)
    }

    /// Where `menu`'s buttons, texts and images are: their corners, in that order.
    fn places(window: &Window, menu: MenuId) -> Vec<(u16, u16)> {
        #![allow(clippy::unwrap_used)]
        let menu = window.app.session.project.menu(menu).unwrap();
        let buttons = menu
            .buttons
            .iter()
            .map(|button| (button.rect.x, button.rect.y));
        let texts = menu.texts.iter().map(|text| (text.x, text.y));
        let graphics = (menu.graphics.iter()).map(|graphic| (graphic.rect.x, graphic.rect.y));
        buttons.chain(texts).chain(graphics).collect()
    }

    /// `places` moved by (`dx`, `dy`).
    fn moved(places: &[(u16, u16)], dx: i32, dy: i32) -> Vec<(u16, u16)> {
        let by = |at: u16, delta: i32| u16::try_from(i32::from(at) + delta).unwrap_or(0);
        places
            .iter()
            .map(|(x, y)| (by(*x, dx), by(*y, dy)))
            .collect()
    }

    /// Whether the window has `buttons` buttons, a text and an image chosen, and nothing else.
    fn all_chosen(window: &Window, buttons: usize) -> bool {
        window.app.selected_buttons.len() == buttons
            && window.app.selected_texts == [0]
            && window.app.selected_graphics == [0]
            && window.app.selected_psd_layers.is_empty()
    }

    /// A menu not made from a PSD with the buttons One (100, 100) and Two (100, 300), the text TX at (400, 100) and a
    /// rectangle at (400, 300, 80 x 60), in the Menu Viewer at 25 % with the direct selection tool; all four chosen by two
    /// marquees from the ground (the second with Shift).
    fn four_chosen() -> (Window, MenuId) {
        #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
        let mut window = Window::new();
        let made = window.run("menu.create", json!({ "name": "Plain" }));
        let menu = MenuId(made["menu"].as_u64().unwrap());
        let _ = window.run("menu.clearGuides", json!({ "menu": menu.0 }));
        for (label, y) in [("One", 100), ("Two", 300)] {
            let _ = window.run(
                "menu.addButton",
                json!({ "menu": menu.0, "label": label, "rect": { "x": 100, "y": y, "w": 100, "h": 40 } }),
            );
        }
        let _ = window.run(
            "menu.addText",
            json!({ "menu": menu.0, "text": "TX", "x": 400, "y": 100 }),
        );
        let _ = window.run(
            "menu.addShape",
            json!({ "menu": menu.0, "shape": "rectangle", "color": "#3080ff", "x": 400, "y": 300, "w": 80, "h": 60 }),
        );
        choose_four(&mut window, menu);
        (window, menu)
    }

    /// The four things of [`four_chosen`]'s `menu` chosen as it chooses them.
    fn choose_four(window: &mut Window, menu: MenuId) {
        #![allow(clippy::unwrap_used)]
        window.app.select(Selection::Menu(menu));
        window.app.show_panel(crate::workspace::Panel::MenuViewer);
        window.app.menu_zoom = crate::monitor::MonitorZoom::Percent(25);
        let _ = window.settle();
        window.app.tool = Tool::DirectSelection;
        let _ = window.drag(ground(window, 110), on_frame(window, 150, 120));
        let _ = window.drag_with_keys(
            ground(window, 330),
            on_frame(window, 150, 332),
            Modifiers::SHIFT,
        );
        assert_eq!(
            window.app.session.project.menu(menu).unwrap().buttons.len(),
            2
        );
        assert!(all_chosen(window, 2));
    }

    /// M6.1506: a press in another project opened since is a step of its own there, also after as many steps made there
    /// as the last press left, with the same things chosen on a menu of the same number. (It went into the last of those
    /// steps, and one Undo took that back with it.)
    #[test]
    fn a_press_in_another_project_opened_since_is_a_step_of_its_own() {
        #![allow(clippy::unwrap_used)]
        let dir = disccraft_test_support::TempDir::new("menu-choice-opened").unwrap();
        let path = dir.join("Plain.dcproj");
        let (mut window, menu) = four_chosen();
        let _ = window.run("file.saveAs", json!({ "path": &path }));
        let _ = window.press(Key::ArrowRight, Modifiers::NONE);
        let run = window.app.nudge_run.clone().unwrap();
        assert_eq!(usize::try_from(run.steps).unwrap(), run.depth);

        assert_eq!(window.app.open_path(&path), Ok(()));
        let mut made = 0;
        while window.app.session.steps_made() < run.steps {
            made += 1;
            let _ = window.run("timeline.create", json!({ "name": format!("T{made}") }));
        }
        assert_eq!(window.app.session.undo_depth(), run.depth);
        choose_four(&mut window, menu);
        let start = places(&window, menu);
        let _ = window.press(Key::ArrowRight, Modifiers::NONE);
        assert_eq!(places(&window, menu), moved(&start, 1, 0));
        assert_eq!(
            window.app.session.undo_depth(),
            run.depth + 1,
            "a step of its own"
        );
        window.app.undo();
        assert_eq!(places(&window, menu), start);
        assert_eq!(window.app.session.project.timelines.len(), made);
    }

    /// M6.1612: a menu not made from a PSD with the button One at (0, 200, 100 x 40), the text TX at (0, 100) and a
    /// rectangle at (0, 300, 80 x 60), on the frame's left edge, in the Menu Viewer with the direct selection tool and
    /// `chosen` chosen (the buttons by number, then whether the text and the rectangle are).
    fn on_the_edge(chosen: (&[usize], bool, bool)) -> (Window, MenuId) {
        #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
        let mut window = Window::new();
        let made = window.run("menu.create", json!({ "name": "Edge" }));
        let menu = MenuId(made["menu"].as_u64().unwrap());
        let _ = window.run("menu.clearGuides", json!({ "menu": menu.0 }));
        let _ = window.run(
            "menu.addButton",
            json!({ "menu": menu.0, "label": "One", "rect": { "x": 0, "y": 200, "w": 100, "h": 40 } }),
        );
        let _ = window.run(
            "menu.addText",
            json!({ "menu": menu.0, "text": "TX", "x": 0, "y": 100 }),
        );
        let _ = window.run(
            "menu.addShape",
            json!({ "menu": menu.0, "shape": "rectangle", "color": "#3080ff", "x": 0, "y": 300, "w": 80, "h": 60 }),
        );
        window.app.select(Selection::Menu(menu));
        window.app.show_panel(crate::workspace::Panel::MenuViewer);
        window.app.menu_zoom = crate::monitor::MonitorZoom::Percent(25);
        let _ = window.settle();
        window.app.tool = Tool::DirectSelection;
        choose(&mut window, chosen);
        (window, menu)
    }

    /// `chosen` chosen as [`on_the_edge`] says.
    fn choose(window: &mut Window, (buttons, text, graphic): (&[usize], bool, bool)) {
        window.app.selected_buttons = buttons.to_vec();
        window.app.selected_texts = if text { vec![0] } else { Vec::new() };
        window.app.selected_graphics = if graphic { vec![0] } else { Vec::new() };
        let _ = window.settle();
    }

    /// The timelines of the window's project.
    fn timelines(window: &Window) -> usize {
        window.app.session.project.timelines.len()
    }

    /// M6.1612: a press of the arrow keys that moves nothing (all that is chosen on the frame's edge, Shift too) leaves
    /// the edit made before it a step of its own: the next press, which moves, is a step of its own, and one Undo takes
    /// back that press alone. Of a text, an image, and a button with a text. (The press that moved nothing was taken as
    /// the run's, with the history as it was, and the next one went into the step of the edit before: one Undo took the
    /// timeline made away with the move.)
    #[test]
    fn a_press_that_moves_nothing_leaves_the_edit_before_a_step_of_its_own() {
        let chosen: [(&[usize], bool, bool); 3] =
            [(&[], true, false), (&[], false, true), (&[0], true, false)];
        for chosen in chosen {
            for held in [Modifiers::NONE, Modifiers::SHIFT] {
                let (mut window, menu) = on_the_edge(chosen);
                let start = places(&window, menu);
                let _ = window.run("timeline.create", json!({ "name": "Made" }));
                let steps = window.app.session.undo_depth();
                let made = timelines(&window);
                let _ = window.press(Key::ArrowLeft, held);
                assert_eq!(
                    places(&window, menu),
                    start,
                    "{chosen:?} {held:?}: on the edge"
                );
                assert_eq!(window.app.session.undo_depth(), steps);
                let _ = window.press(Key::ArrowRight, held);
                let by = if held.shift { 10 } else { 1 };
                let after = places(&window, menu);
                assert_ne!(after, start, "{chosen:?} {held:?}: moved");
                assert_eq!(
                    (window.app.session.undo_depth(), timelines(&window)),
                    (steps + 1, made),
                    "{chosen:?} {held:?}: a step of its own"
                );
                window.app.undo();
                assert_eq!(
                    (places(&window, menu), timelines(&window)),
                    (start, made),
                    "{chosen:?} {held:?}: one undo takes the press back, and only it"
                );
                window.app.redo();
                assert_eq!(places(&window, menu), after, "{chosen:?} {held:?}: by {by}");
            }
        }
    }

    /// M6.1612: presses that move with one that moves nothing between them are still one step (as Encore's one Ctrl+Z
    /// takes them back); a press of other things chosen that moved nothing, or an undo, ends the run as before.
    #[test]
    fn a_press_that_moves_nothing_between_others_keeps_them_one_step() {
        let mixed: (&[usize], bool, bool) = (&[0], true, true);
        let (mut window, menu) = on_the_edge(mixed);
        let start = places(&window, menu);
        let steps = window.app.session.undo_depth();
        let _ = window.press(Key::ArrowRight, Modifiers::SHIFT);
        let _ = window.press(Key::ArrowLeft, Modifiers::SHIFT);
        assert_eq!(places(&window, menu), start, "back on the edge");
        let _ = window.press(Key::ArrowLeft, Modifiers::NONE);
        let _ = window.press(Key::ArrowRight, Modifiers::NONE);
        assert_eq!(places(&window, menu), moved(&start, 1, 0));
        assert_eq!(window.app.session.undo_depth(), steps + 1, "one step");
        window.app.undo();
        assert_eq!(places(&window, menu), start);
        assert_eq!(window.app.session.undo_depth(), steps);

        // A press of the text alone moving nothing between two of all three: two steps (other things chosen).
        let _ = window.press(Key::ArrowDown, Modifiers::NONE);
        choose(&mut window, (&[], true, false));
        let _ = window.press(Key::ArrowLeft, Modifiers::NONE);
        choose(&mut window, mixed);
        let _ = window.press(Key::ArrowDown, Modifiers::NONE);
        assert_eq!(places(&window, menu), moved(&start, 0, 2));
        assert_eq!(window.app.session.undo_depth(), steps + 2, "two steps");
        window.app.undo();
        assert_eq!(places(&window, menu), moved(&start, 0, 1));

        // After an undo and a press that moves nothing, a press is a step of its own; after a redo too.
        let _ = window.press(Key::ArrowLeft, Modifiers::NONE);
        let _ = window.press(Key::ArrowDown, Modifiers::NONE);
        assert_eq!(places(&window, menu), moved(&start, 0, 2));
        assert_eq!(window.app.session.undo_depth(), steps + 2);
        window.app.undo();
        window.app.redo();
        let _ = window.press(Key::ArrowLeft, Modifiers::NONE);
        let _ = window.press(Key::ArrowDown, Modifiers::NONE);
        assert_eq!(places(&window, menu), moved(&start, 0, 3));
        assert_eq!(
            window.app.session.undo_depth(),
            steps + 2,
            "into the step redone"
        );
        window.app.undo();
        assert_eq!(places(&window, menu), moved(&start, 0, 1));
    }

    /// M6.1497 (docs/encore-behavior.md 9.126): the arrow keys move all that is chosen together (a pixel, Shift ten), as
    /// Encore's, and one Undo takes back the presses made one after another, as Encore's one Ctrl+Z; after it a press is
    /// a step of its own.
    #[test]
    fn the_arrow_keys_move_all_that_is_chosen_in_one_step() {
        let (mut window, menu) = four_chosen();
        let start = places(&window, menu);
        let steps = window.app.session.undo_depth();
        for _ in 0..3 {
            let _ = window.press(Key::ArrowRight, Modifiers::NONE);
        }
        assert_eq!(places(&window, menu), moved(&start, 3, 0));
        let _ = window.press(Key::ArrowDown, Modifiers::SHIFT);
        assert_eq!(places(&window, menu), moved(&start, 3, 10));
        assert_eq!(window.app.session.undo_depth(), steps + 1, "one step");
        assert!(all_chosen(&window, 2), "still chosen");
        window.app.undo();
        assert_eq!(places(&window, menu), start);
        let _ = window.press(Key::ArrowLeft, Modifiers::NONE);
        assert_eq!(places(&window, menu), moved(&start, -1, 0));
        assert_eq!(window.app.session.undo_depth(), steps + 1);
    }

    /// M6.1497 (9.126): a drag from one of the things chosen moves all of them, in one step; a click on one keeps them
    /// all chosen.
    #[test]
    fn a_drag_from_one_moves_all_that_is_chosen() {
        let (mut window, menu) = four_chosen();
        let start = places(&window, menu);
        let steps = window.app.session.undo_depth();
        // From the rectangle, 40 frame pixels right and 20 down.
        let _ = window.drag(on_frame(&window, 440, 330), on_frame(&window, 480, 350));
        assert_eq!(places(&window, menu), moved(&start, 40, 20));
        assert_eq!(window.app.session.undo_depth(), steps + 1, "one step");
        assert!(all_chosen(&window, 2));
        let _ = window.click_at(on_frame(&window, 190, 140), egui::PointerButton::Primary);
        assert!(all_chosen(&window, 2), "a click on One keeps them");
        window.app.undo();
        assert_eq!(places(&window, menu), start);
    }

    /// M6.1497 (9.126): Object ▸ Align ▸ Left lines all four up on the left edge of their bounds (Encore's art went to
    /// its text's left edge), each by what it covers (the text by its lines), in one step; Distribute is taken too.
    #[test]
    fn align_lines_up_all_that_is_chosen() {
        #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
        let (mut window, menu) = four_chosen();
        let steps = window.app.session.undo_depth();
        assert!(window.app.can_arrange(false));
        // (As a row of the Object menu: one pass, one undo group.)
        window.app.session.begin_undo_group();
        window.app.align_selected(disccraft_project::Align::Left);
        window.app.session.end_undo_group();
        let shown = window.app.session.project.menu(menu).unwrap().clone();
        assert_eq!(disccraft_menu::text_bounds(&shown, &shown.texts[0]).x, 100);
        assert_eq!(shown.graphics[0].rect.x, 100);
        assert!(shown.buttons.iter().all(|button| button.rect.x == 100));
        assert_eq!(window.app.session.undo_depth(), steps + 1, "one step");
        assert!(all_chosen(&window, 2));
        window.app.session.begin_undo_group();
        window
            .app
            .distribute_selected(disccraft_project::Axis::Vertical);
        window.app.session.end_undo_group();
        assert_eq!(window.app.session.undo_depth(), steps + 2);
    }

    /// M6.1497 (9.126): Delete takes all four away in one step, as Encore's, and nothing is chosen after (Encore chooses
    /// another button then: not copied, docs/encore-behavior.md 10); one Undo brings them all back.
    #[test]
    fn delete_takes_all_that_is_chosen_away_and_chooses_nothing() {
        #![allow(clippy::unwrap_used)]
        let (mut window, menu) = four_chosen();
        let steps = window.app.session.undo_depth();
        let _ = window.press(Key::Delete, Modifiers::NONE);
        let after = window.app.session.project.menu(menu).unwrap();
        assert!(after.buttons.is_empty() && after.texts.is_empty() && after.graphics.is_empty());
        assert_eq!(window.app.session.undo_depth(), steps + 1, "one step");
        assert_eq!(window.app.selection, Selection::Menu(menu));
        assert!(window.app.menu_choice(after).is_empty(), "nothing chosen");
        window.app.undo();
        let back = window.app.session.project.menu(menu).unwrap();
        assert_eq!(
            (back.buttons.len(), back.texts.len(), back.graphics.len()),
            (2, 1, 1)
        );
    }

    /// M6.1487 (docs/encore-behavior.md 9.130): a right-click on one of the things chosen together keeps them all chosen,
    /// as Encore's, and its Clear can be chosen; elsewhere it chooses what a click of the tool there does: the direct
    /// selection tool's nothing on an empty place of the menu and the text alone on the text, the selection tool's the
    /// rectangle, whose Clear takes it away. Before, a right-click chose only a button, else the menu (nothing on it).
    #[test]
    fn a_right_click_keeps_what_is_chosen_and_chooses_as_the_tool() {
        #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
        let (mut window, menu) = four_chosen();
        window.app.language = crate::i18n::Language::En;
        window.ctx.enable_accesskit();
        let _ = window.settle();
        let shown = window.app.session.project.menu(menu).unwrap().clone();
        let text = disccraft_menu::text_bounds(&shown, &shown.texts[0]);
        let on_text = (text.x + text.w / 2, text.y + text.h / 2);
        let right_click = |window: &mut Window, (x, y): (u16, u16)| {
            let at = on_frame(window, x, y);
            let _ = window.click_at(at, PointerButton::Secondary);
        };
        let close = |window: &mut Window| {
            let _ = window.press(Key::Escape, Modifiers::NONE);
        };
        // (Whether the menu's Clear is grey.)
        let clear_greyed = |window: &Window| window.told_as("Clear").map(|node| node.is_disabled());
        let chosen = |window: &Window| {
            (
                window.app.selected_buttons.len(),
                window.app.selected_texts.clone(),
                window.app.selected_graphics.clone(),
            )
        };
        // On the rectangle, the text and a button.
        for at in [(440, 330), on_text, (150, 120)] {
            right_click(&mut window, at);
            assert!(all_chosen(&window, 2), "{at:?}: {:?}", chosen(&window));
            assert_eq!(clear_greyed(&window), Some(false), "{at:?}");
            close(&mut window);
        }
        // An empty place of the menu: nothing.
        right_click(&mut window, (600, 200));
        assert_eq!(window.app.selection, Selection::Menu(menu));
        assert_eq!(chosen(&window), (0, vec![], vec![]));
        close(&mut window);
        // The text, alone.
        right_click(&mut window, on_text);
        assert_eq!(chosen(&window), (0, vec![0], vec![]));
        assert_eq!(clear_greyed(&window), Some(false));
        close(&mut window);
        // The selection tool: the rectangle, alone, and its Clear takes it away.
        window.app.tool = Tool::Selection;
        right_click(&mut window, (440, 330));
        assert_eq!(chosen(&window), (0, vec![], vec![0]));
        let _ = window.click("Clear");
        assert!(
            window
                .app
                .session
                .project
                .menu(menu)
                .unwrap()
                .graphics
                .is_empty()
        );
    }

    /// M6.1487 (docs/encore-behavior.md 9.130): a Mixed Selection (buttons with a text and an image) is not one button's
    /// to rename or link, as in Encore: its right-click menu has **Rename…**, **Convert to Object**, **Specify Link…**
    /// and **Link** grey, and so are the menu bar's **Edit ▸ Rename…**, **Object ▸ Convert to Object** and **Specify
    /// Link…** (Properties shows no name for it). For a button chosen alone they can be chosen.
    #[test]
    fn a_mixed_choice_is_not_one_buttons_to_rename_or_link() {
        #![allow(clippy::unwrap_used)]
        let (mut window, menu) = four_chosen();
        window.app.language = crate::i18n::Language::En;
        window.ctx.enable_accesskit();
        let _ = window.settle();
        assert!(window.app.menu_choice_mixed(menu));
        let bar_row = |window: &Window, title: &str, label: &str| {
            fn find(nodes: &[craft_menu::Node], label: &str) -> Option<bool> {
                nodes.iter().find_map(|node| match node {
                    craft_menu::Node::Item(item) if item.label == label => Some(item.enabled),
                    craft_menu::Node::Submenu { children, .. } => find(children, label),
                    _ => None,
                })
            }
            let menu = window
                .app
                .menu_bar_model
                .menus
                .iter()
                .find(|menu| menu.title == title)?;
            find(&menu.children, label)
        };
        // The right-click menu's row of that name (M9.183): the Properties panel has a Link field and two ▶ buttons
        // named Link too, one of them grey, and which of them a pass tells last follows egui's ids, which the
        // revisions of craft-libs changed (before, the last was a ▶ button, not the row).
        let greyed = |window: &Window, label: &str| {
            (window.told().iter().rev())
                .map(|(_, node)| node)
                .find(|node| {
                    node.role() == egui::accesskit::Role::MenuItem && node.label() == Some(label)
                })
                .map(|node| node.is_disabled())
        };
        let rows = ["Rename…", "Convert to Object", "Specify Link…", "Link"];
        for (alone, at) in [(false, (440, 330)), (true, (150, 120))] {
            if alone {
                window.app.select_only_button(menu, 0);
                let _ = window.settle();
                assert!(!window.app.menu_choice_mixed(menu));
            }
            assert_eq!(
                bar_row(&window, "Edit", "Rename…"),
                Some(alone),
                "alone {alone}"
            );
            assert_eq!(
                bar_row(&window, "Object", "Convert to Object"),
                Some(alone),
                "alone {alone}"
            );
            assert_eq!(
                bar_row(&window, "Object", "Specify Link…"),
                Some(alone),
                "alone {alone}"
            );
            let at = on_frame(&window, at.0, at.1);
            let _ = window.click_at(at, PointerButton::Secondary);
            assert_eq!(
                window.app.menu_choice_mixed(menu),
                !alone,
                "the right-click keeps the choice"
            );
            for row in rows {
                assert_eq!(greyed(&window, row), Some(!alone), "{row}, alone {alone}");
            }
            // The rows that are for all of it are not.
            for row in ["Cut", "Copy", "Duplicate", "Clear"] {
                assert_eq!(greyed(&window, row), Some(false), "{row}, alone {alone}");
            }
            let _ = window.press(Key::Escape, Modifiers::NONE);
        }
    }

    /// Whether the row `label` of the menu bar's menu `title` can be chosen (`None`: there is no such row).
    fn bar_row(window: &Window, title: &str, label: &str) -> Option<bool> {
        fn find(nodes: &[craft_menu::Node], label: &str) -> Option<bool> {
            nodes.iter().find_map(|node| match node {
                craft_menu::Node::Item(item) if item.label == label => Some(item.enabled),
                craft_menu::Node::Submenu { children, .. } => find(children, label),
                _ => None,
            })
        }
        let menu = (window.app.menu_bar_model.menus.iter()).find(|menu| menu.title == title)?;
        find(&menu.children, label)
    }

    /// M6.1518 (docs/encore-behavior.md 9.132): a Mixed Selection's **Convert to Replacement Layer** and **Convert to
    /// Button** (its right-click's and the menu bar's Object ▸), as Encore's: the first makes every image chosen a
    /// replacement layer and keeps what is chosen; the second makes every text and image chosen a button of its own
    /// (the buttons chosen with them stay as they are) and chooses the new buttons, in one step. Both were grey.
    #[test]
    fn a_mixed_choice_converts_its_texts_and_images() {
        #![allow(clippy::unwrap_used)]
        let (mut window, menu) = four_chosen();
        window.app.language = crate::i18n::Language::En;
        window.ctx.enable_accesskit();
        let _ = window.settle();
        assert!(window.app.menu_choice_mixed(menu));
        let greyed =
            |window: &Window, label: &str| window.told_as(label).map(|node| node.is_disabled());
        for row in ["Convert to Button", "Convert to Replacement Layer"] {
            assert_eq!(bar_row(&window, "Object", row), Some(true), "{row}");
        }
        let depth = window.app.session.undo_depth();
        let at = on_frame(&window, 440, 330);
        let _ = window.click_at(at, PointerButton::Secondary);
        assert_eq!(greyed(&window, "Convert to Button"), Some(false));
        assert_eq!(greyed(&window, "Convert to Replacement Layer"), Some(false));
        let _ = window.click("Convert to Replacement Layer");
        let _ = window.settle();
        let shown = window.app.session.project.menu(menu).unwrap().clone();
        assert!(shown.graphics.first().unwrap().replacement);
        assert!(all_chosen(&window, 2), "what is chosen stays");
        assert_eq!(window.app.session.undo_depth(), depth + 1);
        // An image that is one already: its row is grey.
        assert_eq!(
            bar_row(&window, "Object", "Convert to Replacement Layer"),
            Some(false)
        );

        let _ = window.click_at(at, PointerButton::Secondary);
        let _ = window.click("Convert to Button");
        let _ = window.settle();
        let shown = window.app.session.project.menu(menu).unwrap().clone();
        let labels: Vec<&str> = (shown.buttons.iter())
            .map(|button| button.label.as_str())
            .collect();
        assert_eq!(labels, ["One", "Two", "", "TX"]);
        assert!(shown.texts.is_empty(), "the text is a button");
        assert_eq!(
            shown.graphics.len(),
            1,
            "the image is the new button's picture"
        );
        assert_eq!(window.app.selected_buttons, [2, 3]);
        assert!(window.app.selected_texts.is_empty() && window.app.selected_graphics.is_empty());
        assert_eq!(window.app.session.undo_depth(), depth + 2, "one step");
        assert!(!window.app.menu_choice_mixed(menu));
    }

    /// M6.1523, Encore CS6 2026-12-25 (docs/encore-behavior.md 9.133): a layer of the menu's PSD in no button set chosen
    /// with the Direct Selection tool, **Object ▸ Convert to Button** (the menu bar's and the right-click's) can be
    /// chosen: it makes the layer a set and a button, named as the layer and chosen after, in one step, and the Layers
    /// panel shows the set. A layer of a set chosen (with it, its button), it is grey. Before, it was grey for a layer.
    #[test]
    fn a_psd_layer_chosen_is_converted_to_a_button() {
        #![allow(clippy::unwrap_used)]
        let dir = disccraft_test_support::TempDir::new("menu-choice-layer-button").unwrap();
        let (mut window, menu, [art, ..]) = psd_menu(&dir);
        window.app.language = crate::i18n::Language::En;
        window.ctx.enable_accesskit();
        let _ = window.settle();
        let star = on_frame(&window, 60, 60);
        let _ = window.click_at(star, PointerButton::Primary);
        let _ = window.settle();
        assert_eq!(window.app.selected_psd_layers.len(), 1, "Star chosen");
        assert_eq!(bar_row(&window, "Object", "Convert to Button"), Some(true));
        let start = window.app.session.project.menu(menu).unwrap().clone();
        let depth = window.app.session.undo_depth();
        let _ = window.click_at(star, PointerButton::Secondary);
        assert_eq!(
            window
                .told_as("Convert to Button")
                .map(|node| node.is_disabled()),
            Some(false)
        );
        let _ = window.click("Convert to Button");
        let _ = window.settle();
        let shown = window.app.session.project.menu(menu).unwrap().clone();
        assert_eq!(shown.buttons.len(), start.buttons.len() + 1);
        assert_eq!(
            shown.buttons.last().map(|button| button.name.as_str()),
            Some("Star")
        );
        assert_eq!(window.app.selected_buttons, [start.buttons.len()]);
        assert!(window.app.selected_psd_layers.is_empty());
        assert_eq!(window.app.session.undo_depth(), depth + 1, "one step");
        let path = crate::sweep_tests::write_menu_psd(&dir);
        let tree = crate::layers_panel::kept_psd_tree_with(
            &path.to_string_lossy(),
            &disccraft_menu::layer_sets(&shown),
        )
        .unwrap();
        let decor = tree.iter().find(|node| node.name == "Decor").unwrap();
        assert_eq!(
            decor
                .children
                .iter()
                .map(|node| (node.name.as_str(), node.button.is_some()))
                .collect::<Vec<_>>(),
            [("(+) Star", true)]
        );
        // A layer of a set: grey.
        let at = on_frame(&window, 100, 330);
        let _ = window.click_at(at, PointerButton::Primary);
        let _ = window.settle();
        assert_eq!(window.app.selected_psd_layers, [art]);
        assert_eq!(bar_row(&window, "Object", "Convert to Button"), Some(false));
    }

    /// M6.1535, Encore CS6 2026-12-25 (docs/encore-behavior.md 9.134): **Convert to Button** can be chosen for a layer of
    /// a set chosen with one in no set (Encore's Mixed Selection) and makes the one in no set a button alone, the set's
    /// layer staying in its set, in one step; and for a hidden layer in no set (chosen in the Layers panel). Before, it
    /// was grey for both.
    #[test]
    fn psd_layers_chosen_with_a_sets_or_hidden_are_converted_to_buttons() {
        #![allow(clippy::unwrap_used)]
        let dir = disccraft_test_support::TempDir::new("menu-choice-layer-mixed").unwrap();
        let (mut window, menu, [art, _, hidden, _]) = psd_menu(&dir);
        window.app.language = crate::i18n::Language::En;
        window.ctx.enable_accesskit();
        let _ = window.settle();
        let star = on_frame(&window, 60, 60);
        let _ = window.click_at(on_frame(&window, 100, 330), PointerButton::Primary);
        let _ = window.click_with_keys(star, Modifiers::SHIFT);
        let _ = window.settle();
        assert_eq!(
            window.app.selected_psd_layers.len(),
            2,
            "Play's art and the Star"
        );
        assert!(window.app.selected_psd_layers.contains(&art));
        assert_eq!(bar_row(&window, "Object", "Convert to Button"), Some(true));
        let start = window.app.session.project.menu(menu).unwrap().clone();
        let depth = window.app.session.undo_depth();
        let _ = window.click_at(star, PointerButton::Secondary);
        let _ = window.click("Convert to Button");
        let _ = window.settle();
        let shown = window.app.session.project.menu(menu).unwrap().clone();
        assert_eq!(shown.buttons.len(), start.buttons.len() + 1);
        assert_eq!(
            shown.buttons.last().map(|button| button.name.as_str()),
            Some("Star")
        );
        assert_eq!(shown.psd_layer_sets.len(), 1, "the Star's set alone");
        assert!(shown.psd_layer_sets.iter().all(|set| set.layer != art));
        assert_eq!(window.app.session.undo_depth(), depth + 1, "one step");

        // A hidden layer in no set, as the Layers panel chooses it.
        window.app.selected_buttons.clear();
        window.app.selected_psd_layers = vec![hidden];
        let _ = window.settle();
        assert_eq!(window.app.psd_layers_to_convert(menu), [hidden]);
        assert_eq!(bar_row(&window, "Object", "Convert to Button"), Some(true));
    }

    /// M6.1524, Encore CS6 2026-12-25 (docs/encore-behavior.md 9.132, 9.133): with a layer of the menu's PSD chosen with
    /// the Direct Selection tool, in a button set or not, **Object ▸ Convert to Replacement Layer** (the menu bar's and
    /// the right-click's) can be chosen: it puts `(!)` in front of the layer's name in the Layers panel, in one step, what
    /// is chosen staying; then it is grey for that layer. Before, it was grey for a layer of the PSD.
    #[test]
    fn a_psd_layer_chosen_is_converted_to_a_replacement_layer() {
        #![allow(clippy::unwrap_used)]
        let dir = disccraft_test_support::TempDir::new("menu-choice-layer-replacement").unwrap();
        let (mut window, menu, [art, ..]) = psd_menu(&dir);
        window.app.language = crate::i18n::Language::En;
        window.ctx.enable_accesskit();
        let _ = window.settle();
        let star = on_frame(&window, 60, 60);
        let _ = window.click_at(star, PointerButton::Primary);
        let _ = window.settle();
        let [chosen] = window.app.selected_psd_layers[..] else {
            panic!("Star chosen: {:?}", window.app.selected_psd_layers);
        };
        assert_eq!(
            bar_row(&window, "Object", "Convert to Replacement Layer"),
            Some(true)
        );
        let depth = window.app.session.undo_depth();
        let _ = window.click_at(star, PointerButton::Secondary);
        assert_eq!(
            window
                .told_as("Convert to Replacement Layer")
                .map(|node| node.is_disabled()),
            Some(false)
        );
        let _ = window.click("Convert to Replacement Layer");
        let _ = window.settle();
        let shown = window.app.session.project.menu(menu).unwrap().clone();
        assert_eq!(shown.psd_replacement_layers, [chosen]);
        assert_eq!(
            window.app.selected_psd_layers,
            [chosen],
            "what is chosen stays"
        );
        assert_eq!(window.app.session.undo_depth(), depth + 1, "one step");
        let names = |window: &mut Window| {
            let (_, tree) = window.app.psd_tree_of(menu).unwrap();
            let decor = tree.iter().find(|node| node.name == "Decor").unwrap();
            (decor.children.iter())
                .map(|node| node.name.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(&mut window), ["(!) Star"]);
        assert_eq!(
            bar_row(&window, "Object", "Convert to Replacement Layer"),
            Some(false),
            "made already"
        );
        // A layer of a set (its button chosen with it): so too.
        let at = on_frame(&window, 100, 330);
        let _ = window.click_at(at, PointerButton::Primary);
        let _ = window.settle();
        assert_eq!(window.app.selected_psd_layers, [art]);
        assert_eq!(
            bar_row(&window, "Object", "Convert to Replacement Layer"),
            Some(true)
        );
        let _ = window.click_at(at, PointerButton::Secondary);
        let _ = window.click("Convert to Replacement Layer");
        let _ = window.settle();
        let shown = window.app.session.project.menu(menu).unwrap().clone();
        assert_eq!(shown.psd_replacement_layers, [chosen, art]);
        window.app.session.undo().unwrap();
        assert_eq!(names(&mut window), ["(!) Star"]);
        window.app.session.undo().unwrap();
        assert_eq!(names(&mut window), ["Star"]);
    }

    /// M6.1525, Encore CS6 2026-12-25 (docs/encore-behavior.md 9.133): a still dropped from the Project panel on the menu
    /// goes into the replacement layer of the menu's PSD there (the top layer the Direct Selection tool picks, made one
    /// with Object ▸ Convert to Replacement Layer), fitted in its box, in one step ("Replace"); on a layer that is none,
    /// or one hidden, there is none and the still is placed as a new image. Before, a still dropped on a PSD's layer was
    /// always placed as a new image.
    #[test]
    fn a_still_dropped_on_a_psds_replacement_layer_goes_into_it() {
        #![allow(clippy::unwrap_used)]
        let dir = disccraft_test_support::TempDir::new("menu-choice-layer-replace").unwrap();
        let (mut window, menu, [_, _, hidden, _]) = psd_menu(&dir);
        let frame = disccraft_project::frame_size(&window.app.session.project.settings);
        let shown = window.app.session.project.menu(menu).unwrap().clone();
        let boxes =
            crate::psd_layer_tool::layer_boxes(&window.app.session.project, &shown).unwrap();
        let star = (boxes.layers.iter())
            .find(|layer| layer.own == [40, 40, 50, 50])
            .unwrap()
            .id;
        let found = |window: &Window, (x, y): (u16, u16)| {
            let shown = window.app.session.project.menu(menu).unwrap();
            window.app.psd_replacement_layer_at(shown, frame, (x, y))
        };
        assert_eq!(found(&window, (60, 60)), None, "no replacement layer yet");
        let _ = window.run(
            "menu.convertPsdLayersToReplacementLayers",
            json!({ "menu": menu.0, "layers": [star, hidden] }),
        );
        assert_eq!(found(&window, (60, 60)), Some(star));
        assert_eq!(found(&window, (40, 40)), Some(star), "its corner");
        assert_eq!(found(&window, (95, 60)), None, "beside it");
        assert_eq!(found(&window, (650, 50)), None, "hidden");
        assert_eq!(found(&window, (150, 335)), None, "a layer of a set");

        let still = dir.join("square.png");
        let mut encoder = png::Encoder::new(std::fs::File::create(&still).unwrap(), 100, 100);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&[250, 250, 0].repeat(100 * 100))
            .unwrap();
        let imported = window.run("asset.import", json!({ "path": still }));
        let asset =
            disccraft_project::AssetId(imported.get("asset").and_then(Value::as_u64).unwrap());
        let depth = window.app.session.undo_depth();
        window.app.replace_psd_layer(menu, star, asset);
        assert_eq!(window.app.session.undo_depth(), depth + 1, "one step");
        assert_eq!(window.app.session.undo_label(), Some("Replace"));
        let after = window.app.session.project.menu(menu).unwrap().clone();
        assert_ne!(after.background.document(), shown.background.document());
        assert_eq!(after.graphics, shown.graphics, "no image placed");
        let boxes =
            crate::psd_layer_tool::layer_boxes(&window.app.session.project, &after).unwrap();
        let replaced = boxes.layers.iter().find(|layer| layer.id == star).unwrap();
        // M6.1535 (9.134): as high as the box, as Encore fits it.
        assert_eq!(replaced.own, [37, 40, 55, 50], "fitted in its box");
        assert_eq!(found(&window, (60, 60)), Some(star), "still one");
        let _ = window.settle();
    }

    /// M6.1535, Encore CS6 2026-12-25 (docs/encore-behavior.md 9.134): a still dropped goes into the top replacement layer
    /// whose box is there, as Encore finds it: under a layer that is none (Encore's placed image over it), and in a
    /// transparent part of its box. Before, the top layer pressed there was taken, and none was found.
    #[test]
    fn a_still_dropped_goes_into_a_replacement_layers_box() {
        #![allow(clippy::unwrap_used)]
        let dir = disccraft_test_support::TempDir::new("menu-choice-layer-box").unwrap();
        let (mut window, menu, [art, _, _, _]) = psd_menu(&dir);
        let frame = disccraft_project::frame_size(&window.app.session.project.settings);
        let shown = window.app.session.project.menu(menu).unwrap().clone();
        let boxes =
            crate::psd_layer_tool::layer_boxes(&window.app.session.project, &shown).unwrap();
        let star = (boxes.layers.iter())
            .find(|layer| layer.own == [40, 40, 50, 50])
            .unwrap()
            .id;
        let found = |window: &Window, (x, y): (u16, u16)| {
            let shown = window.app.session.project.menu(menu).unwrap();
            window.app.psd_replacement_layer_at(shown, frame, (x, y))
        };
        // Play's art (80, 320 to 240, 360) a replacement layer, the Star (in no set, over it) moved onto it.
        let _ = window.run(
            "menu.convertPsdLayersToReplacementLayers",
            json!({ "menu": menu.0, "layers": [art] }),
        );
        let moved = json!({"layer": star, "x": 100, "y": 315, "width": 50, "height": 50});
        let _ = window.run(
            "menu.movePsdLayers",
            json!({ "menu": menu.0, "layers": [moved] }),
        );
        assert_eq!(found(&window, (120, 340)), Some(art), "under the Star");
        assert_eq!(found(&window, (120, 362)), None, "the Star alone");

        // A ring put in it: as wide as the box (160 x 145 from 80, 267), its hole (112 to 208, 296 to 383) its own.
        let ring = dir.join("ring.png");
        let mut encoder = png::Encoder::new(std::fs::File::create(&ring).unwrap(), 100, 100);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let pixels: Vec<u8> = (0..100 * 100)
            .flat_map(|at| {
                let (x, y) = (at % 100, at / 100);
                let hole = (20..80).contains(&x) && (20..80).contains(&y);
                if hole {
                    [0, 0, 0, 0]
                } else {
                    [250, 250, 0, 255]
                }
            })
            .collect();
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&pixels)
            .unwrap();
        let imported = window.run("asset.import", json!({ "path": ring }));
        let asset =
            disccraft_project::AssetId(imported.get("asset").and_then(Value::as_u64).unwrap());
        window.app.replace_psd_layer(menu, art, asset);
        assert_eq!(window.app.session.undo_label(), Some("Replace"));
        let after = window.app.session.project.menu(menu).unwrap().clone();
        let boxes =
            crate::psd_layer_tool::layer_boxes(&window.app.session.project, &after).unwrap();
        let replaced = boxes.layers.iter().find(|layer| layer.id == art).unwrap();
        assert_eq!(replaced.own, [80, 267, 160, 145]);
        assert!(!replaced.pressed_at(180, 340), "a hole");
        assert_eq!(found(&window, (180, 340)), Some(art), "in its hole");
        assert_eq!(found(&window, (250, 340)), None, "beside it");
        let _ = window.settle();
    }

    /// M6.1537: a still dropped on a replacement layer of a menu's PSD is read on a thread of its own before it goes in,
    /// as one dropped on DiscCraft's replacement layer is: with a still that takes 6 s to read, the drop is answered at
    /// once, the status bar says it is reading the still, the window goes on, and the layer takes the still once it is
    /// read, once, in one step. Before, the window's pass read it.
    #[test]
    fn a_still_dropped_on_a_psds_replacement_layer_is_read_first() {
        #![allow(clippy::unwrap_used)]
        use std::time::{Duration, Instant};
        const MARK: &str = "Slow replacing still";
        const READ: Duration = Duration::from_secs(6);
        let dir = disccraft_test_support::TempDir::new("menu-choice-slow-replace").unwrap();
        let (mut window, menu, _) = psd_menu(&dir);
        let shown = window.app.session.project.menu(menu).unwrap().clone();
        let boxes =
            crate::psd_layer_tool::layer_boxes(&window.app.session.project, &shown).unwrap();
        let star = (boxes.layers.iter())
            .find(|layer| layer.own == [40, 40, 50, 50])
            .unwrap()
            .id;
        let _ = window.run(
            "menu.convertPsdLayersToReplacementLayers",
            json!({ "menu": menu.0, "layers": [star] }),
        );
        let still = dir.join(format!("{MARK}.png"));
        let mut encoder = png::Encoder::new(std::fs::File::create(&still).unwrap(), 100, 100);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&[250, 250, 0].repeat(100 * 100))
            .unwrap();
        let asset = window.app.session.project.add_asset(&still).unwrap();
        disccraft_photo::let_go_for_tests(MARK);
        window.app.wait_reads = false;
        disccraft_photo::slow_reads_for_tests(MARK, READ);
        let depth = window.app.session.undo_depth();
        let asked = Instant::now();
        window.app.replace_psd_layer(menu, star, asset);
        let asking = asked.elapsed();
        let told = window.app.status.clone();
        let waited = window.app.session.undo_depth() == depth;
        let started = Instant::now();
        while window.app.session.undo_depth() == depth
            && started.elapsed() < disccraft_test_support::LONGEST_WAIT
        {
            let _ = window.pass(Vec::new());
            std::thread::sleep(Duration::from_millis(20));
        }
        disccraft_photo::slow_reads_for_tests(MARK, Duration::ZERO);
        assert!(
            asking < READ,
            "the drop did not wait for the read: {asking:?}"
        );
        assert!(waited && told.contains(MARK), "{told}");
        assert_eq!(window.app.session.undo_depth(), depth + 1, "one step");
        assert_eq!(window.app.session.undo_label(), Some("Replace"));
        for _ in 0..3 {
            let _ = window.pass(Vec::new());
        }
        assert_eq!(window.app.session.undo_depth(), depth + 1, "once");
    }

    /// M6.1518 (docs/encore-behavior.md 9.132): with nothing chosen, the Menu Viewer's right-click **Rename…** is the
    /// menu's, as Encore's (its Rename Menu dialog): the Properties panel's Name field of the menu has the keyboard, as
    /// after Edit ▸ Rename…. It was grey.
    #[test]
    fn rename_with_nothing_chosen_is_the_menus() {
        #![allow(clippy::unwrap_used)]
        let (mut window, menu) = four_chosen();
        window.app.language = crate::i18n::Language::En;
        window.ctx.enable_accesskit();
        let _ = window.settle();
        let _ = window.click_at(on_frame(&window, 600, 200), PointerButton::Secondary);
        assert_eq!(window.app.selection, Selection::Menu(menu));
        assert!(
            window
                .app
                .menu_choice(window.app.session.project.menu(menu).unwrap())
                .is_empty()
        );
        assert_eq!(
            window.told_as("Rename…").map(|node| node.is_disabled()),
            Some(false)
        );
        let _ = window.click("Rename…");
        let _ = window.settle();
        assert!(window.app.panel_front(crate::workspace::Panel::Properties));
        let _ = window.pass(vec![egui::Event::Text("Z".to_owned())]);
        let _ = window.press(Key::Enter, Modifiers::NONE);
        let _ = window.settle();
        let name = window.app.session.project.menu(menu).unwrap().name.clone();
        assert_eq!(name, "PlainZ");
    }

    /// M6.1520: the keys of the rows grey for a Mixed Selection do nothing, as the rows (and the control channel's
    /// `ui.action` neither): before, Ctrl+L opened the link dialog of the two buttons chosen with the text and the
    /// rectangle, and Ctrl+Alt+R asked the Properties panel for a Name field it does not show (the ask was left over
    /// for the next text chosen). With one button chosen alone they work as before.
    #[test]
    fn the_keys_of_a_mixed_choices_grey_rows_do_nothing() {
        #![allow(clippy::unwrap_used)]
        let (mut window, menu) = four_chosen();
        assert!(window.app.menu_choice_mixed(menu));
        let links = |window: &Window| {
            let found = window.app.session.project.menu(menu).unwrap();
            found
                .buttons
                .iter()
                .map(|button| format!("{:?}", button.link))
                .collect::<Vec<_>>()
        };
        let before = links(&window);
        let _ = window.press(Key::L, Modifiers::COMMAND);
        assert!(
            window.app.link_dialog.is_none(),
            "Ctrl+L opened the link dialog"
        );
        let _ = window.press(Key::R, Modifiers::COMMAND.plus(Modifiers::ALT));
        assert!(
            !window.app.focus_rename,
            "Ctrl+Alt+R asked for a Name field"
        );
        window
            .app
            .queued_actions
            .push(crate::actions::Action::ConvertToObject);
        let _ = window.settle();
        let found = window.app.session.project.menu(menu).unwrap();
        assert_eq!(found.buttons.len(), 2, "Convert to Object took the buttons");
        assert_eq!(links(&window), before);
        assert!(window.app.menu_choice_mixed(menu));
        // One button alone: its keys work.
        window.app.select_only_button(menu, 0);
        let _ = window.settle();
        let _ = window.press(Key::L, Modifiers::COMMAND);
        assert!(window.app.link_dialog.is_some(), "Ctrl+L for one button");
    }

    /// M6.1497: on a PSD's menu, the arrow keys move the chosen layers a pixel of the PSD with the text (in one step),
    /// and Delete takes the text and the chosen art away (M6.1505: as Encore's, the art alone, Play's button kept over
    /// its highlight; M6.1512, docs/encore-behavior.md 9.131: the bottom layer chosen with them too, as it has a
    /// transparency channel).
    #[test]
    fn on_a_psds_menu_the_layers_go_with_the_text() {
        #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
        let dir = disccraft_test_support::TempDir::new("menu-choice-psd").unwrap();
        let psd = crate::sweep_tests::write_menu_psd(&dir);
        let mut window = Window::new();
        let imported = window.run("menu.import", json!({ "path": psd.to_string_lossy() }));
        let menu = MenuId(imported["menu"].as_u64().unwrap());
        let _ = window.run(
            "menu.addText",
            json!({ "menu": menu.0, "text": "TX", "x": 100, "y": 100 }),
        );
        window.app.select(Selection::Menu(menu));
        window.app.show_panel(crate::workspace::Panel::MenuViewer);
        window.app.menu_zoom = crate::monitor::MonitorZoom::Percent(25);
        let _ = window.settle();
        window.app.tool = Tool::DirectSelection;
        let shown = window.app.session.project.menu(menu).unwrap().clone();
        let boxes =
            crate::psd_layer_tool::layer_boxes(&window.app.session.project, &shown).unwrap();
        let layer_at = |own: [i64; 4]| {
            boxes
                .layers
                .iter()
                .find(|layer| layer.own == own)
                .unwrap()
                .id
        };
        let (background, art) = (layer_at([0, 0, 720, 480]), layer_at([80, 320, 160, 40]));
        let text = disccraft_menu::text_bounds(&shown, &shown.texts[0]);
        let (text_x, text_y) = (text.x + text.w / 2, text.y + text.h / 2);
        let _ = window.drag(
            ground(&window, text_y),
            on_frame(&window, text_x, text_y + 2),
        );
        let _ = window.click_with_keys(on_frame(&window, 150, 335), Modifiers::SHIFT);
        assert_eq!(window.app.selected_texts, [0]);
        assert_eq!(window.app.selected_psd_layers, [background, art]);
        assert_eq!(window.app.selected_buttons.len(), 1);
        let play = window.app.selected_buttons[0];

        let steps = window.app.session.undo_depth();
        for _ in 0..2 {
            let _ = window.press(Key::ArrowRight, Modifiers::NONE);
        }
        let now = window.app.session.project.menu(menu).unwrap().clone();
        let place = |layer: u32| now.psd_layer_place(layer).map(|place| (place.x, place.y));
        assert_eq!(now.texts[0].x, 102);
        assert_eq!(place(background), Some((2, 0)));
        assert_eq!(place(art), Some((82, 320)));
        assert_eq!(window.app.session.undo_depth(), steps + 1, "one step");

        let buttons = now.buttons.len();
        let _ = window.press(Key::Delete, Modifiers::NONE);
        let after = window.app.session.project.menu(menu).unwrap();
        assert!(after.texts.is_empty());
        assert_eq!(after.buttons.len(), buttons);
        assert_eq!(after.buttons[play].name, now.buttons[play].name);
        // (The bottom layer stayed before M6.1512: [art].)
        assert_eq!(after.deleted_psd_layers, [background, art]);
        assert!(window.app.selected_psd_layers.is_empty());
        assert_eq!(window.app.session.undo_depth(), steps + 2);
    }

    /// M6.1707: a layer of a PSD's menu chosen with the Direct Selection tool is let go once it is locked, however that
    /// is (a lock the control channel sets, Edit ▸ Undo of its unlock, Edit ▸ Redo of its lock), as the Layers panel's
    /// click on its lock lets go of it (M6.1702), with the button over its set; the text and the layer chosen with it stay
    /// chosen, and the arrow keys move them, in one step. It stayed chosen, and the keys moved the text alone: the engine
    /// refused to move the locked layer, and the other layer chosen with it with it.
    #[test]
    fn a_layer_locked_while_it_is_chosen_is_let_go_however_it_is_locked() {
        #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
        let dir = disccraft_test_support::TempDir::new("menu-choice-locked-layer").unwrap();
        let psd = crate::sweep_tests::write_menu_psd(&dir);
        let mut window = Window::new();
        let imported = window.run("menu.import", json!({ "path": psd.to_string_lossy() }));
        let menu = MenuId(imported["menu"].as_u64().unwrap());
        let _ = window.run(
            "menu.addText",
            json!({ "menu": menu.0, "text": "TX", "x": 100, "y": 100 }),
        );
        window.app.select(Selection::Menu(menu));
        window.app.show_panel(crate::workspace::Panel::MenuViewer);
        window.app.menu_zoom = crate::monitor::MonitorZoom::Percent(25);
        let _ = window.settle();
        window.app.tool = Tool::DirectSelection;
        let shown = window.app.session.project.menu(menu).unwrap().clone();
        let boxes =
            crate::psd_layer_tool::layer_boxes(&window.app.session.project, &shown).unwrap();
        let layer_at = |own: [i64; 4]| {
            boxes
                .layers
                .iter()
                .find(|layer| layer.own == own)
                .unwrap()
                .id
        };
        let (background, art) = (layer_at([0, 0, 720, 480]), layer_at([80, 320, 160, 40]));
        // The text and the bottom layer by a marquee, Play's art (and its button) by a Shift+click.
        let text = disccraft_menu::text_bounds(&shown, &shown.texts[0]);
        let (text_x, text_y) = (text.x + text.w / 2, text.y + text.h / 2);
        let _ = window.drag(
            ground(&window, text_y),
            on_frame(&window, text_x, text_y + 2),
        );
        let add_art = |window: &mut Window| {
            let _ = window.click_with_keys(on_frame(window, 150, 335), Modifiers::SHIFT);
            assert_eq!(window.app.selected_psd_layers, [background, art]);
            assert_eq!(window.app.selected_buttons.len(), 1, "Play's button");
        };
        add_art(&mut window);
        assert_eq!(window.app.selected_texts, [0]);
        let lock = |window: &mut Window, locked: bool| {
            let _ = window.run(
                "menu.setPsdLayerLocked",
                json!({ "menu": menu.0, "layer": art, "locked": locked }),
            );
        };
        // Where the text, the bottom layer and the art are after a press of the right arrow, what is chosen then, and
        // whether the press was one step.
        let pressed = |window: &mut Window| {
            let steps = window.app.session.undo_depth();
            let _ = window.press(Key::ArrowRight, Modifiers::NONE);
            let now = window.app.session.project.menu(menu).unwrap().clone();
            let place = |layer: u32| now.psd_layer_place(layer).map(|place| (place.x, place.y));
            (
                (now.texts[0].x, place(background), place(art)),
                (
                    window.app.selected_texts.clone(),
                    window.app.selected_psd_layers.clone(),
                    window.app.selected_buttons.clone(),
                ),
                window.app.session.undo_depth() == steps + 1,
            )
        };
        let let_go = (vec![0], vec![background], Vec::new());

        // Locked by the control channel's command.
        lock(&mut window, true);
        assert_eq!(
            pressed(&mut window),
            ((101, Some((1, 0)), None), let_go.clone(), true),
            "locked by a command"
        );
        // Unlocked, chosen again, and Undo locks it.
        lock(&mut window, false);
        add_art(&mut window);
        window.app.undo();
        assert_eq!(
            pressed(&mut window),
            ((102, Some((2, 0)), None), let_go.clone(), true),
            "locked by Undo"
        );
        // Undo of the press and of the press and the lock before it: unlocked; chosen again, and Redo locks it.
        for _ in 0..3 {
            window.app.undo();
        }
        assert_eq!(
            window
                .app
                .session
                .project
                .menu(menu)
                .unwrap()
                .psd_layer_lock(art),
            None
        );
        add_art(&mut window);
        window.app.redo();
        assert_eq!(
            pressed(&mut window),
            ((101, Some((1, 0)), None), let_go, true),
            "locked by Redo"
        );
    }

    /// The window with [`crate::sweep_tests::write_menu_psd`]'s menu (Play: its art at 80, 320, 160 x 40 and its `(=1)`
    /// highlight on the art's last 4 rows; Next: its art alone; the hidden layer Hidden in no set) in the Menu Viewer at
    /// 25 % with the direct selection tool: the menu, and the ids of Play's art, Play's highlight, Hidden and the
    /// background.
    fn psd_menu(dir: &std::path::Path) -> (Window, MenuId, [u32; 4]) {
        #![allow(clippy::unwrap_used)]
        let psd = crate::sweep_tests::write_menu_psd(dir);
        let mut window = Window::new();
        let imported = window.run("menu.import", json!({ "path": psd.to_string_lossy() }));
        let menu = MenuId(imported.get("menu").and_then(Value::as_u64).unwrap());
        window.app.select(Selection::Menu(menu));
        window.app.show_panel(crate::workspace::Panel::MenuViewer);
        window.app.menu_zoom = crate::monitor::MonitorZoom::Percent(25);
        let _ = window.settle();
        window.app.tool = Tool::DirectSelection;
        let shown = window.app.session.project.menu(menu).unwrap().clone();
        let boxes =
            crate::psd_layer_tool::layer_boxes(&window.app.session.project, &shown).unwrap();
        let layer_at = |own: [i64; 4]| {
            boxes
                .layers
                .iter()
                .find(|layer| layer.own == own)
                .unwrap()
                .id
        };
        let ids = [
            layer_at([80, 320, 160, 40]),
            layer_at([80, 356, 160, 4]),
            layer_at([600, 20, 100, 60]),
            layer_at([0, 0, 720, 480]),
        ];
        (window, menu, ids)
    }

    /// M6.1505, Encore CS6 2026-12-25 (docs/encore-behavior.md 9.128): Delete with a layer of a set chosen takes that
    /// layer away and keeps the set's button over the layers left, in one step, nothing chosen after; one Undo brings it
    /// back. With every layer of a set chosen the button goes with its set (Encore keeps it, drawing nothing: not copied,
    /// encore-behavior.md 10); a layer in no set goes too (Clear can be chosen for it); M6.1512 (9.131): so does the
    /// bottom layer with a transparency channel.
    #[test]
    fn delete_takes_a_layer_away_and_keeps_its_button() {
        #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
        let dir = disccraft_test_support::TempDir::new("menu-choice-delete-layer").unwrap();
        let (mut window, menu, [art, highlight, hidden, background]) = psd_menu(&dir);
        let start = window.app.session.project.menu(menu).unwrap().clone();
        let play = start
            .buttons
            .iter()
            .position(|button| button.name == "Play")
            .unwrap();
        assert_eq!(
            start.buttons[play].rect,
            Rect {
                x: 80,
                y: 320,
                w: 160,
                h: 40
            }
        );
        let _ = window.click_at(on_frame(&window, 150, 335), egui::PointerButton::Primary);
        assert_eq!(window.app.selected_psd_layers, [art]);
        let steps = window.app.session.undo_depth();
        let _ = window.press(Key::Delete, Modifiers::NONE);
        let after = window.app.session.project.menu(menu).unwrap().clone();
        assert_eq!(after.buttons.len(), start.buttons.len(), "Play stays");
        assert_eq!(
            after.buttons[play].rect,
            Rect {
                x: 80,
                y: 356,
                w: 160,
                h: 8
            },
            "over its highlight (4 rows, made 8 as every PSD button is)"
        );
        assert_eq!(after.buttons[play].link, start.buttons[play].link);
        assert_eq!(after.deleted_psd_layers, [art]);
        assert_eq!(window.app.session.undo_depth(), steps + 1, "one step");
        assert!(window.app.menu_choice(&after).is_empty(), "nothing chosen");
        let boxes =
            crate::psd_layer_tool::layer_boxes(&window.app.session.project, &after).unwrap();
        assert!(
            !boxes.layers.iter().any(|layer| layer.id == art),
            "picked nowhere"
        );
        window.app.undo();
        assert_eq!(*window.app.session.project.menu(menu).unwrap(), start);

        // Play's art and highlight: its button goes with its set.
        let shown = start.clone();
        let boxes =
            crate::psd_layer_tool::layer_boxes(&window.app.session.project, &shown).unwrap();
        window
            .app
            .choose_psd_layers(&shown, &boxes, vec![art, highlight]);
        let _ = window.press(Key::Delete, Modifiers::NONE);
        let after = window.app.session.project.menu(menu).unwrap().clone();
        assert_eq!(after.buttons.len(), start.buttons.len() - 1);
        assert!(!after.buttons.iter().any(|button| button.name == "Play"));
        assert!(after.deleted_psd_layers.is_empty());
        assert_eq!(window.app.session.undo_depth(), steps + 1, "one step");
        window.app.undo();

        // Hidden, in no set (no button chosen with it): Clear can be chosen, and takes it away.
        window.app.choose_psd_layers(&shown, &boxes, vec![hidden]);
        assert!(window.app.selected_buttons.is_empty());
        assert!(window.app.can_clear());
        let _ = window.press(Key::Delete, Modifiers::NONE);
        let after = window.app.session.project.menu(menu).unwrap().clone();
        assert_eq!(after.deleted_psd_layers, [hidden]);
        assert_eq!(after.buttons, start.buttons);
        window.app.undo();

        // M6.1512 (docs/encore-behavior.md 9.131): the bottom layer, which has a transparency channel, goes too, as
        // Encore's Delete takes it away (it stayed before; the PSD's Background stays:
        // a_psds_background_is_neither_picked_nor_deleted).
        window
            .app
            .choose_psd_layers(&shown, &boxes, vec![background]);
        let _ = window.press(Key::Delete, Modifiers::NONE);
        let after = window.app.session.project.menu(menu).unwrap().clone();
        assert_eq!(after.deleted_psd_layers, [background]);
        assert_eq!(after.buttons, start.buttons);
        assert_eq!(window.app.session.undo_depth(), steps + 1, "one step");
        window.app.undo();
        assert_eq!(*window.app.session.project.menu(menu).unwrap(), start);
        assert_eq!(window.app.session.undo_depth(), steps);
    }

    /// M6.1505, Encore CS6 2026-12-25 (docs/encore-behavior.md 9.128): the arrow keys' presses one after another on
    /// buttons alone (the selection tool) and on a PSD's layers alone (the direct selection tool) are one step, as
    /// Encore's one Ctrl+Z takes them back; other buttons chosen between make a step of their own.
    #[test]
    fn the_arrow_keys_on_buttons_or_layers_alone_are_one_step() {
        #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
        let (mut window, menu) = four_chosen();
        window.app.tool = Tool::Selection;
        window.app.select(Selection::Menu(menu));
        window.app.set_button_selection(menu, vec![0, 1]);
        let start = places(&window, menu);
        let steps = window.app.session.undo_depth();
        for _ in 0..3 {
            let _ = window.press(Key::ArrowRight, Modifiers::NONE);
        }
        let now = places(&window, menu);
        assert_eq!(&now[..2], &moved(&start[..2], 3, 0)[..]);
        assert_eq!(window.app.session.undo_depth(), steps + 1, "one step");
        window.app.set_button_selection(menu, vec![1]);
        for _ in 0..2 {
            let _ = window.press(Key::ArrowDown, Modifiers::NONE);
        }
        assert_eq!(
            window.app.session.undo_depth(),
            steps + 2,
            "Two alone: a step"
        );
        window.app.undo();
        window.app.undo();
        assert_eq!(places(&window, menu), start);

        let dir = disccraft_test_support::TempDir::new("menu-choice-nudge-layer").unwrap();
        let (mut window, menu, [art, ..]) = psd_menu(&dir);
        let _ = window.click_at(on_frame(&window, 150, 335), egui::PointerButton::Primary);
        assert_eq!(window.app.selected_psd_layers, [art]);
        let steps = window.app.session.undo_depth();
        for _ in 0..3 {
            let _ = window.press(Key::ArrowRight, Modifiers::NONE);
        }
        let place = window
            .app
            .session
            .project
            .menu(menu)
            .unwrap()
            .psd_layer_place(art)
            .map(|place| (place.x, place.y));
        assert_eq!(place, Some((83, 320)));
        assert_eq!(window.app.session.undo_depth(), steps + 1, "one step");
        window.app.undo();
        assert!(
            window
                .app
                .session
                .project
                .menu(menu)
                .unwrap()
                .psd_layer_places
                .is_empty()
        );
    }

    /// M6.1742: the arrow keys pressed several times in one pass (quickly one after another, which a busy window gets in one
    /// pass) move as far as pressed one by one, a pixel each or ten with Shift: all that is chosen together, buttons alone
    /// and a PSD's layer alone; and Ctrl+] twice takes a button two places forward. (Each went once.)
    #[test]
    fn the_arrow_keys_pressed_again_in_a_pass_move_as_far() {
        #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
        let (mut window, menu) = four_chosen();
        let start = places(&window, menu);
        let _ = window.press_times(Key::ArrowRight, Modifiers::NONE, 3);
        let _ = window.press_times(Key::ArrowDown, Modifiers::SHIFT, 2);
        assert_eq!(places(&window, menu), moved(&start, 3, 20), "all four");
        // Buttons alone (a third beside them).
        let _ = window.run(
            "menu.addButton",
            json!({ "menu": menu.0, "label": "Three", "rect": { "x": 300, "y": 300, "w": 100, "h": 40 } }),
        );
        window.app.tool = Tool::Selection;
        window.app.select(Selection::Menu(menu));
        window.app.set_button_selection(menu, vec![0, 1]);
        let start = places(&window, menu);
        let _ = window.press_times(Key::ArrowLeft, Modifiers::NONE, 2);
        // (Shift held down over the pass: buttons alone go by the keys held, not by those the presses say.)
        let shift = Modifiers::SHIFT;
        let up = |pressed| egui::Event::Key {
            key: Key::ArrowUp,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: shift,
        };
        let mut events = vec![egui::Event::ModifiersChanged(shift)];
        for _ in 0..3 {
            events.extend([up(true), up(false)]);
        }
        let _ = window.pass(events);
        let _ = window.pass(vec![egui::Event::ModifiersChanged(Modifiers::NONE)]);
        let _ = window.settle();
        let now = places(&window, menu);
        let mut wanted = moved(&start[..2], -2, -30);
        wanted.push(start[2]);
        assert_eq!(&now[..3], &wanted[..], "the buttons");
        // Ctrl+] twice: One, the first of three, to the last place.
        window.app.set_button_selection(menu, vec![0]);
        let _ = window.press_times(Key::CloseBracket, Modifiers::COMMAND, 2);
        let labels: Vec<String> = (window.app.session.project.menu(menu).unwrap().buttons)
            .iter()
            .map(|button| button.label.clone())
            .collect();
        assert_eq!(labels, ["Two", "Three", "One"], "Bring Forward twice");

        let dir = disccraft_test_support::TempDir::new("menu-choice-presses-layer").unwrap();
        let (mut window, menu, [art, ..]) = psd_menu(&dir);
        let _ = window.click_at(on_frame(&window, 150, 335), egui::PointerButton::Primary);
        assert_eq!(window.app.selected_psd_layers, [art]);
        let _ = window.press_times(Key::ArrowRight, Modifiers::NONE, 3);
        let _ = window.press_times(Key::ArrowDown, Modifiers::SHIFT, 2);
        let place = window
            .app
            .session
            .project
            .menu(menu)
            .unwrap()
            .psd_layer_place(art)
            .map(|place| (place.x, place.y));
        assert_eq!(place, Some((83, 340)), "the layer");
    }

    /// M6.1514: what was copied from a menu that is gone since is pasted all the same, where it was. M6.1505 gave the
    /// paste the menu it was copied from (for the places on a menu of the other shape), which refused it then: nothing
    /// was pasted, and the status bar said the menu did not exist.
    #[test]
    fn what_was_copied_from_a_menu_gone_since_is_pasted() {
        #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
        let (mut window, menu) = four_chosen();
        let _ = window.pass(vec![egui::Event::Copy]);
        let _ = window.settle();
        let other = MenuId(
            window.run("menu.create", json!({ "name": "Other" }))["menu"]
                .as_u64()
                .unwrap(),
        );
        let _ = window.run("project.remove", json!({ "kind": "menu", "id": menu.0 }));
        assert!(window.app.session.project.menu(menu).is_none());
        window.app.select(Selection::Menu(other));
        window.app.show_panel(crate::workspace::Panel::MenuViewer);
        let _ = window.settle();
        let _ = window.pass(vec![egui::Event::Paste(String::new())]);
        let _ = window.settle();
        let pasted = window.app.session.project.menu(other).unwrap();
        assert_eq!(
            (
                pasted.texts.len(),
                pasted.graphics.len(),
                pasted.buttons.len()
            ),
            (1, 1, 2),
            "{}",
            window.app.status
        );
        let texts: Vec<(u16, u16)> = pasted.texts.iter().map(|text| (text.x, text.y)).collect();
        assert_eq!(texts, [(400, 100)], "where it was");
    }

    /// M6.1512: what was copied on a 4:3 menu is as wide on the screen on a 16:9 one by the shape it had when it was
    /// copied: after that menu was made 16:9 too, and after it was deleted. (Before, the paste took the shape it had
    /// then: made 16:9, nothing was narrowed; deleted, the texts and images were not, and the buttons were.)
    #[test]
    fn what_was_copied_is_as_wide_by_the_shape_it_was_copied_on() {
        #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
        let (mut window, menu) = four_chosen();
        let _ = window.pass(vec![egui::Event::Copy]);
        let _ = window.settle();
        let mut wide = Vec::new();
        for name in ["Wide", "Wider"] {
            let made = MenuId(
                window.run("menu.create", json!({ "name": name }))["menu"]
                    .as_u64()
                    .unwrap(),
            );
            let _ = window.run(
                "menu.setAspect",
                json!({ "menu": made.0, "aspect": "16:9" }),
            );
            wide.push(made);
        }
        let paste_on = |window: &mut Window, onto: MenuId| {
            window.app.select(Selection::Menu(onto));
            window.app.show_panel(crate::workspace::Panel::MenuViewer);
            let _ = window.settle();
            let _ = window.pass(vec![egui::Event::Paste(String::new())]);
            let _ = window.settle();
            let pasted = window.app.session.project.menu(onto).unwrap();
            let buttons: Vec<(u16, u16)> = (pasted.buttons.iter())
                .map(|button| (button.rect.x, button.rect.w))
                .collect();
            (
                (pasted.graphics.iter())
                    .map(|graphic| (graphic.rect.x, graphic.rect.w))
                    .collect::<Vec<_>>(),
                (pasted.texts.iter())
                    .map(|text| disccraft_menu::text_bounds(pasted, text).x)
                    .collect::<Vec<_>>(),
                buttons,
            )
        };
        // As `paste_on_another_menu_keeps_the_places_and_duplicate_makes_copies` pastes it on a 16:9 menu.
        let as_wide = (vec![(325, 60)], vec![325], vec![(100, 75), (100, 75)]);
        let _ = window.run(
            "menu.setAspect",
            json!({ "menu": menu.0, "aspect": "16:9" }),
        );
        assert_eq!(paste_on(&mut window, wide[0]), as_wide, "made 16:9 since");
        let _ = window.run("project.remove", json!({ "kind": "menu", "id": menu.0 }));
        assert!(window.app.session.project.menu(menu).is_none());
        assert_eq!(paste_on(&mut window, wide[1]), as_wide, "deleted since");
    }

    /// M6.1505, Encore CS6 2026-12-25 (docs/encore-behavior.md 9.128): what was copied is pasted on another menu where it
    /// was (again there when pasted again), and on a 16:9 menu as wide on the screen (the rectangle 3/4 as wide); Edit ▸
    /// Duplicate makes copies 20 pixels right and down, chosen, in one step, and leaves what Copy kept.
    #[test]
    fn paste_on_another_menu_keeps_the_places_and_duplicate_makes_copies() {
        #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
        let (mut window, menu) = four_chosen();
        let _ = window.pass(vec![egui::Event::Copy]);
        let _ = window.settle();
        let kept = window.app.choice_clipboard.clone();
        assert!(kept.is_some());
        let other = MenuId(
            window.run("menu.create", json!({ "name": "Other" }))["menu"]
                .as_u64()
                .unwrap(),
        );
        let wide = MenuId(
            window.run("menu.create", json!({ "name": "Wide" }))["menu"]
                .as_u64()
                .unwrap(),
        );
        let _ = window.run(
            "menu.setAspect",
            json!({ "menu": wide.0, "aspect": "16:9" }),
        );
        let paste_on = |window: &mut Window, onto: MenuId| {
            window.app.select(Selection::Menu(onto));
            window.app.show_panel(crate::workspace::Panel::MenuViewer);
            let _ = window.settle();
            let _ = window.pass(vec![egui::Event::Paste(String::new())]);
            let _ = window.settle();
        };
        paste_on(&mut window, other);
        paste_on(&mut window, other);
        let pasted = window.app.session.project.menu(other).unwrap().clone();
        let texts: Vec<(u16, u16)> = pasted.texts.iter().map(|text| (text.x, text.y)).collect();
        assert_eq!(texts, [(400, 100), (400, 100)], "where they were, twice");
        assert_eq!(
            pasted.graphics[1].rect,
            Rect {
                x: 400,
                y: 300,
                w: 80,
                h: 60
            }
        );
        assert_eq!(
            (pasted.buttons[0].rect.x, pasted.buttons[0].rect.y),
            (100, 100)
        );
        paste_on(&mut window, wide);
        let pasted = window.app.session.project.menu(wide).unwrap().clone();
        // M6.1512 (docs/encore-behavior.md 9.131): across from the left edge of the top one, button Two (DiscCraft's own,
        // drawn over the texts and images), which stays at 100, and the buttons 3/4 as wide too. (Before, the rest went
        // across from the leftmost text or image, at 400, and the buttons kept their size.)
        assert_eq!(
            pasted.graphics[0].rect,
            Rect {
                x: 325,
                y: 300,
                w: 60,
                h: 60
            },
            "as wide on the screen"
        );
        assert_eq!(
            disccraft_menu::text_bounds(&pasted, &pasted.texts[0]).x,
            325
        );
        let buttons: Vec<Rect> = pasted.buttons.iter().map(|button| button.rect).collect();
        assert_eq!(
            buttons,
            [
                Rect {
                    x: 100,
                    y: 100,
                    w: 75,
                    h: 40
                },
                Rect {
                    x: 100,
                    y: 300,
                    w: 75,
                    h: 40
                }
            ]
        );

        // Duplicate on the first menu.
        window.app.select(Selection::Menu(menu));
        let _ = window.settle();
        window.app.tool = Tool::DirectSelection;
        let _ = window.drag(ground(&window, 110), on_frame(&window, 150, 120));
        let _ = window.drag_with_keys(
            ground(&window, 330),
            on_frame(&window, 150, 332),
            Modifiers::SHIFT,
        );
        assert!(all_chosen(&window, 2));
        let steps = window.app.session.undo_depth();
        window
            .app
            .queued_actions
            .push(crate::actions::Action::Duplicate);
        let _ = window.settle();
        let now = window.app.session.project.menu(menu).unwrap().clone();
        assert_eq!(
            (now.buttons.len(), now.texts.len(), now.graphics.len()),
            (4, 2, 2)
        );
        assert_eq!((now.texts[1].x, now.texts[1].y), (420, 120));
        assert_eq!((now.graphics[1].rect.x, now.graphics[1].rect.y), (420, 320));
        assert_eq!(window.app.session.undo_depth(), steps + 1, "one step");
        assert_eq!(
            (
                window.app.selected_texts.clone(),
                window.app.selected_graphics.clone()
            ),
            (vec![1], vec![1])
        );
        assert_eq!(window.app.choice_clipboard, kept, "what Copy kept stays");
    }

    /// M6.1512, Encore CS6 2026-12-25 (docs/encore-behavior.md 9.131): a button copied with the selection tool and pasted
    /// on a DVD's menu of the other shape is as wide on the screen, as Encore's (220 pixels across from a 4:3 menu are
    /// 164 on a 16:9 one): 3/4 as wide onto 16:9 and its text's characters with it, 4/3 as wide back onto 4:3, its left
    /// edge and its height as they were. On a menu of the same shape it keeps its size. Before, it kept its size.
    #[test]
    fn a_button_pasted_on_a_menu_of_the_other_shape_is_as_wide_on_the_screen() {
        #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
        let mut window = Window::new();
        let mut menus = Vec::new();
        for name in ["Four", "Wide", "Other"] {
            let made = window.run("menu.create", json!({ "name": name }));
            menus.push(MenuId(made["menu"].as_u64().unwrap()));
        }
        let (four, wide, other) = (menus[0], menus[1], menus[2]);
        let _ = window.run(
            "menu.setAspect",
            json!({ "menu": wide.0, "aspect": "16:9" }),
        );
        let _ = window.run(
            "menu.addButton",
            json!({ "menu": four.0, "label": "B", "rect": { "x": 400, "y": 40, "w": 220, "h": 70 } }),
        );
        window.app.tool = Tool::Selection;
        let copy_from = |window: &mut Window, menu: MenuId| {
            window.app.select(Selection::Menu(menu));
            window.app.show_panel(crate::workspace::Panel::MenuViewer);
            let _ = window.settle();
            window.app.set_button_selection(menu, vec![0]);
            let _ = window.pass(vec![egui::Event::Copy]);
            let _ = window.settle();
        };
        let paste_on = |window: &mut Window, menu: MenuId| {
            window.app.select(Selection::Menu(menu));
            let _ = window.settle();
            let _ = window.pass(vec![egui::Event::Paste(String::new())]);
            let _ = window.settle();
            window.app.session.project.menu(menu).unwrap().buttons[0].clone()
        };
        let source = window.app.session.project.menu(four).unwrap().buttons[0].clone();
        copy_from(&mut window, four);
        assert!(window.app.choice_clipboard.is_none());
        let pasted = paste_on(&mut window, wide);
        assert_eq!(
            pasted.rect,
            Rect {
                x: 400,
                y: 40,
                w: 165,
                h: 70
            }
        );
        let drawn = disccraft_project::drawn_frame_scale;
        let ratio = drawn(pasted.label_frame_scale, true) / drawn(source.label_frame_scale, false);
        assert!((ratio - 0.75).abs() < 1e-3, "{ratio}");
        copy_from(&mut window, wide);
        let back = paste_on(&mut window, other);
        assert_eq!(
            back.rect,
            Rect {
                x: 400,
                y: 40,
                w: 220,
                h: 70
            }
        );
        // On a menu of the same shape: its size.
        copy_from(&mut window, other);
        let _ = window.run(
            "menu.removeButtons",
            json!({ "menu": four.0, "buttons": [0] }),
        );
        let same = paste_on(&mut window, four);
        assert_eq!(same.rect, back.rect);
    }

    /// M6.1512, Encore CS6 2026-12-25 (docs/encore-behavior.md 9.131): the PSD's Background (no transparency channel) is
    /// locked as Encore's: the direct selection tool does not pick it, Delete does not take it away, and the Layers panel
    /// shows it locked; a bottom layer with a transparency channel (named Background) is picked and is not locked there.
    /// Before, a click picked the Background (its name locked the other in the panel).
    #[test]
    fn a_psds_background_is_neither_picked_nor_deleted() {
        #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
        use disccraft_photo::PsdLayer;
        let dir = disccraft_test_support::TempDir::new("menu-choice-background").unwrap();
        let path = dir.join("flat.psd");
        let mut deco = vec![0_u8; 720 * 480 * 4];
        for y in 220..240 {
            for x in 100..620 {
                let at = (y * 720 + x) * 4;
                deco[at..at + 4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
        disccraft_photo::write_layered_psd(
            &path,
            720,
            480,
            &[
                PsdLayer::Background {
                    rgba: [20, 30, 90, 255].repeat(720 * 480),
                },
                PsdLayer::Raster {
                    name: "Deco".to_owned(),
                    rgba: deco,
                    visible: true,
                },
            ],
        )
        .unwrap();
        disccraft_photo::state_pixel_aspect(&path, (10, 11)).unwrap();
        let mut window = Window::new();
        let imported = window.run("menu.import", json!({ "path": path.to_string_lossy() }));
        let menu = MenuId(imported.get("menu").and_then(Value::as_u64).unwrap());
        window.app.select(Selection::Menu(menu));
        window.app.show_panel(crate::workspace::Panel::MenuViewer);
        window.app.menu_zoom = crate::monitor::MonitorZoom::Percent(25);
        let _ = window.settle();
        window.app.tool = Tool::DirectSelection;
        let start = window.app.session.project.menu(menu).unwrap().clone();
        let boxes =
            crate::psd_layer_tool::layer_boxes(&window.app.session.project, &start).unwrap();
        let background = boxes.layers.iter().find(|layer| layer.bottom).unwrap().id;
        let _ = window.click_at(on_frame(&window, 40, 300), egui::PointerButton::Primary);
        assert!(window.app.selected_psd_layers.is_empty(), "not picked");
        let _ = window.click_at(on_frame(&window, 300, 230), egui::PointerButton::Primary);
        assert_eq!(window.app.selected_psd_layers.len(), 1, "Deco is");
        let deco = window.app.selected_psd_layers[0];
        assert_ne!(deco, background);
        let steps = window.app.session.undo_depth();
        // Edit ▸ Clear and the viewer's Clear are grey with it alone (the Layers panel's row chooses it), not with Deco
        // too. (Before, M6.1487's Clear was there with any layer chosen, and did nothing with this one.)
        window
            .app
            .choose_psd_layers(&start, &boxes, vec![background, deco]);
        assert!(window.app.has_menu_object_chosen(menu) && window.app.can_clear());
        window
            .app
            .choose_psd_layers(&start, &boxes, vec![background]);
        assert!(
            !window.app.has_menu_object_chosen(menu),
            "the viewer's Clear"
        );
        assert!(!window.app.can_clear(), "Edit ▸ Clear");
        let _ = window.press(Key::Delete, Modifiers::NONE);
        assert_eq!(*window.app.session.project.menu(menu).unwrap(), start);
        assert_eq!(window.app.session.undo_depth(), steps);
        assert!(crate::layers_panel::kept_psd_background(
            &path.to_string_lossy()
        ));

        // A bottom layer with a transparency channel, named Background: picked, and not locked in the Layers panel.
        let other = dir.join("other");
        std::fs::create_dir_all(&other).unwrap();
        let (mut window, _, [.., background]) = psd_menu(&other);
        let _ = window.click_at(on_frame(&window, 40, 300), egui::PointerButton::Primary);
        assert_eq!(window.app.selected_psd_layers, [background]);
        let psd = crate::sweep_tests::write_menu_psd(&other);
        assert!(!crate::layers_panel::kept_psd_background(
            &psd.to_string_lossy()
        ));
    }

    /// M6.1498 (docs/encore-behavior.md 9.126): Copy and Paste of all four make copies of them, the text and the
    /// rectangle 20 pixels right and down (as Encore's), the buttons where there is room for them, all chosen after, in
    /// one step; one Undo takes them away.
    #[test]
    fn copy_and_paste_make_copies_of_all_that_is_chosen() {
        #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
        let (mut window, menu) = four_chosen();
        let _ = window.pass(vec![egui::Event::Copy]);
        let _ = window.settle();
        assert!(window.app.choice_clipboard.is_some());
        let steps = window.app.session.undo_depth();
        let _ = window.pass(vec![egui::Event::Paste(String::new())]);
        let _ = window.settle();
        let now = window.app.session.project.menu(menu).unwrap().clone();
        assert_eq!(
            (now.buttons.len(), now.texts.len(), now.graphics.len()),
            (4, 2, 2)
        );
        assert_eq!(
            (now.texts[1].text.as_str(), now.texts[1].x, now.texts[1].y),
            ("TX", 420, 120)
        );
        assert_eq!(
            now.graphics[1].rect,
            Rect {
                x: 420,
                y: 320,
                w: 80,
                h: 60
            }
        );
        assert_eq!(window.app.session.undo_depth(), steps + 1, "one step");
        assert_eq!(window.app.selected_texts, [1]);
        assert_eq!(window.app.selected_graphics, [1]);
        let mut buttons = window.app.selected_buttons.clone();
        buttons.sort_unstable();
        assert_eq!(buttons, [2, 3]);
        window.app.undo();
        let back = window.app.session.project.menu(menu).unwrap();
        assert_eq!(
            (back.buttons.len(), back.texts.len(), back.graphics.len()),
            (2, 1, 1)
        );
    }

    /// M6.1506: a menu copied in the Menus panel after the things chosen together were copied is what Paste makes: a copy
    /// of the menu. (Paste made copies of the things copied before.) M6.1687: pasted in the Menus panel in use; with the
    /// Menu Viewer in use, Paste puts a button that shows the menu on it, as Encore CS6's (docs/encore-behavior.md 9.157,
    /// `menu_bar_tests::a_row_copied_is_pasted_on_the_menu_in_the_menu_viewer`).
    #[test]
    fn a_menu_copied_after_the_things_chosen_is_what_paste_makes() {
        #![allow(clippy::unwrap_used)]
        let (mut window, menu) = four_chosen();
        let _ = window.pass(vec![egui::Event::Copy]);
        let _ = window.settle();
        assert!(window.app.choice_clipboard.is_some());
        let ctx = window.ctx.clone();
        window.app.copy_item(&ctx, Selection::Menu(menu));
        window.app.show_panel(crate::workspace::Panel::Menus);
        window.app.active_panel = Some(crate::workspace::Panel::Menus);
        let menus = window.app.session.project.menus.len();
        let _ = window.pass(vec![egui::Event::Paste("Plain".to_owned())]);
        let _ = window.settle();
        let now = window.app.session.project.menu(menu).unwrap();
        assert_eq!(
            (now.buttons.len(), now.texts.len(), now.graphics.len()),
            (2, 1, 1),
            "no copies of the things chosen before"
        );
        assert_eq!(window.app.session.project.menus.len(), menus + 1);
    }

    /// M6.1498 (9.126): on a PSD's menu, the copy of a layer chosen with a text is pasted as an image of what the layer
    /// draws (in no set: no button is made), 20 pixels right and down, with the text's copy, both chosen after, in one
    /// step. Cut takes the copies away again in one step and keeps them for Paste.
    #[test]
    fn a_psd_layer_chosen_with_a_text_is_pasted_as_an_image() {
        #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
        let dir = disccraft_test_support::TempDir::new("menu-choice-paste").unwrap();
        let psd = crate::sweep_tests::write_menu_psd(&dir);
        let mut window = Window::new();
        let imported = window.run("menu.import", json!({ "path": psd.to_string_lossy() }));
        let menu = MenuId(imported["menu"].as_u64().unwrap());
        let _ = window.run(
            "menu.addText",
            json!({ "menu": menu.0, "text": "TX", "x": 100, "y": 100 }),
        );
        window.app.select(Selection::Menu(menu));
        window.app.show_panel(crate::workspace::Panel::MenuViewer);
        window.app.menu_zoom = crate::monitor::MonitorZoom::Percent(25);
        let _ = window.settle();
        window.app.tool = Tool::DirectSelection;
        let shown = window.app.session.project.menu(menu).unwrap().clone();
        let boxes =
            crate::psd_layer_tool::layer_boxes(&window.app.session.project, &shown).unwrap();
        let art = boxes
            .layers
            .iter()
            .find(|layer| layer.own == [80, 320, 160, 40])
            .unwrap()
            .id;
        let text = disccraft_menu::text_bounds(&shown, &shown.texts[0]);
        let _ = window.click_at(
            on_frame(&window, text.x + text.w / 2, text.y + text.h / 2),
            egui::PointerButton::Primary,
        );
        let _ = window.click_with_keys(on_frame(&window, 150, 335), Modifiers::SHIFT);
        assert_eq!(window.app.selected_texts, [0]);
        assert_eq!(window.app.selected_psd_layers, [art]);
        let (buttons, graphics) = (shown.buttons.len(), shown.graphics.len());

        let _ = window.pass(vec![egui::Event::Copy]);
        let _ = window.settle();
        let steps = window.app.session.undo_depth();
        let _ = window.pass(vec![egui::Event::Paste(String::new())]);
        let _ = window.settle();
        let now = window.app.session.project.menu(menu).unwrap().clone();
        assert_eq!(now.buttons.len(), buttons, "no button made");
        assert_eq!(now.texts.len(), 2);
        assert_eq!((now.texts[1].x, now.texts[1].y), (120, 120));
        assert_eq!(now.graphics.len(), graphics + 1);
        let image = &now.graphics[graphics];
        assert_eq!(
            (image.rect.x, image.rect.y, image.rect.w, image.rect.h),
            (100, 340, 160, 40)
        );
        let asset = if let disccraft_project::GraphicKind::Image { asset } = image.kind {
            Some(asset)
        } else {
            None
        };
        assert!(window.app.session.project.assets[&asset.unwrap()].menu_file);
        assert_eq!(window.app.session.undo_depth(), steps + 1, "one step");
        assert_eq!(window.app.selected_texts, [1]);
        assert_eq!(window.app.selected_graphics, [graphics]);
        assert!(window.app.selected_psd_layers.is_empty());
        assert!(window.app.selected_buttons.is_empty());

        let _ = window.pass(vec![egui::Event::Cut]);
        let _ = window.settle();
        let cut = window.app.session.project.menu(menu).unwrap();
        assert_eq!((cut.texts.len(), cut.graphics.len()), (1, graphics));
        assert_eq!(window.app.session.undo_depth(), steps + 2, "one step");
        let kept = window.app.choice_clipboard.clone().unwrap();
        assert_eq!((kept.texts.len(), kept.graphics.len()), (1, 1));
    }
}
