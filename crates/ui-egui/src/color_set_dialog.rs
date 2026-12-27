//! Encore's Menu ▸ Edit Menu Color Set… dialog: the menu's colour set (automatic, the project's Menu Default, one of
//! its named sets, or the menu's own), with the normal group and each highlight group's selected / activated colour
//! and opacity, and a live preview. M6.1298: Encore's highlight groups 1 and 2; group 3 too on a menu that has a button
//! in it (made before).

use crate::app::{DiscCraftApp, rgb_from_f32, rgb_to_f32};
use crate::i18n::{tl, tlf};
use crate::widgets::CraftWidgets as _;
use craft_ui::sections::DialogRole;
use disccraft_project::{ColorSet, DEFAULT_NORMAL_MORE, Menu, MenuColorSetKind, MenuId};
use egui::Ui;
use serde_json::json;

/// The open dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ColorSetDialog {
    pub(crate) menu: MenuId,
    /// The set the menu takes on OK: the automatic one, the project's Menu Default (M6.1275: its colours changed here
    /// change every menu on it, as in Encore), the named set `named` (M6.1377: the same), or one of the menu's own
    /// (Custom).
    pub(crate) kind: MenuColorSetKind,
    /// The set being edited (the automatic one while `kind` is automatic).
    pub(crate) draft: ColorSet,
    /// Whether the viewer shows the draft.
    pub(crate) preview: bool,
    /// The project's named set chosen, if any (Delete removes it). On OK the draft becomes that set, and every menu on
    /// it changes (M6.1377, as in Encore).
    pub(crate) named: Option<String>,
}

/// M6.1562: the colours New keeps (the set New Color Set adds to).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NewSetOf {
    /// The Menu Color Set dialog's draft, as a set of the project's menus (`menucolorset.save`).
    Menu,
    /// The colours of the timeline or the slideshow (`owner`: "timeline" or "slideshow") `id`, as a set of the
    /// project's timelines and slideshows (`colorset.save`).
    Subtitles { owner: &'static str, id: u64 },
}

/// M6.1562: Encore's New Color Set dialog (docs/encore-behavior.md 9.136), of the Menu Color Set dialog and of a
/// timeline's or slideshow's colour set: "New color set name:", at first "Copy of" the set shown, chosen to be typed
/// over. OK (not while the name is empty) keeps the colours under it, chosen, in one Edit ▸ Undo; a name a set of the
/// list has (also Timeline Default, Menu Default and Automatic; letter case counts) is refused by Encore's box, and
/// the dialog comes back with the name chosen. Cancel keeps nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct NewColorSet {
    pub(crate) of: NewSetOf,
    /// The name typed.
    pub(crate) name: String,
    /// M6.1318: what Import has to say (Encore's message when the file's name is a set's already; the set read is the
    /// colours New keeps).
    pub(crate) notice: Option<String>,
    /// The box that says the name is taken is up (the dialog is hidden under it, as Encore's).
    pub(crate) taken: bool,
}

impl DiscCraftApp {
    /// Opens the dialog for the menu being edited (a status message when no menu is open).
    pub(crate) fn open_color_set_dialog(&mut self) {
        let Some(menu) = self
            .viewer_menu()
            .and_then(|id| self.session.project.menu(id))
        else {
            self.status = tl!("Open a menu first").to_string();
            return;
        };
        self.color_set_dialog = Some(ColorSetDialog {
            menu: menu.id,
            kind: menu.color_set_kind(),
            draft: menu.color_set_or_default(),
            preview: false,
            named: menu.named_color_set().map(str::to_owned),
        });
    }

    /// `menu` with the dialog's draft, when the dialog previews this menu (any of its pages: M6.1267, a menu's pages
    /// have one colour set, as in Encore).
    pub(crate) fn color_set_preview(&self, menu: &Menu) -> Option<Menu> {
        let dialog = self.color_set_dialog.as_ref()?;
        let project = &self.session.project;
        if !dialog.preview || project.menu_root(dialog.menu) != project.menu_root(menu.id) {
            return None;
        }
        let mut shown = menu.clone();
        shown.color_set = (dialog.kind != MenuColorSetKind::Automatic).then_some(dialog.draft);
        Some(shown)
    }

    /// Draws the dialog while it is open.
    pub(crate) fn color_set_window(&mut self, ui: &mut Ui) {
        let Some(mut state) = self.color_set_dialog.clone() else {
            return;
        };
        let Some(menu) = self.session.project.menu(state.menu).cloned() else {
            self.color_set_dialog = None;
            return;
        };
        // M6.1298: Encore's two highlight groups; a third on a menu that has a button in it (made before).
        let groups = self.session.project.highlight_groups(state.menu);
        // As Encore's: OK, Cancel and Preview in a column beside the fields.
        let mut preview = state.preview;
        let answer = crate::widgets::dialog("color_set_dialog", tl!("Menu Color Set"))
            .button(tl!("OK"), DialogRole::Accept)
            .button(tl!("Cancel"), DialogRole::Cancel)
            .side_buttons()
            .footer(|ui| {
                let _ = ui.check(&mut preview, tl!("Preview"));
            })
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_max_width(440.0);
                        ui.horizontal(|ui| {
                            crate::properties::prop_label(ui, tl!("Menu:"));
                            ui.label(&menu.name);
                        });
                        ui.horizontal(|ui| {
                            crate::properties::prop_label(ui, tl!("Color Set:"));
                            let shown = menu_set_shown(&state);
                            // (kind, named): Automatic, Menu Default, or a named set of the project.
                            let picked = crate::select::Choice::new(
                                tl!("Color Set:"),
                                (state.kind, state.named.clone()),
                            )
                            .option((MenuColorSetKind::Automatic, None), tl!("Automatic"))
                            .option((MenuColorSetKind::MenuDefault, None), tl!("Menu Default"))
                            .options(self.session.project.menu_color_sets.keys().map(|name| {
                                ((MenuColorSetKind::Named, Some(name.clone())), name.clone())
                            }))
                            .unlisted(shown)
                            .width(200.0)
                            .show(ui)
                            .picked;
                            match picked {
                                Some((MenuColorSetKind::Automatic, _)) => {
                                    state.kind = MenuColorSetKind::Automatic;
                                    state.named = None;
                                    // The automatic set is made from the highlight colour.
                                    let mut automatic = menu.clone();
                                    automatic.color_set = None;
                                    state.draft = automatic.color_set_or_default();
                                }
                                Some((MenuColorSetKind::MenuDefault, _)) => {
                                    // M6.1275: the project's one Menu Default; the colours shown start it when the
                                    // project has none yet.
                                    state.kind = MenuColorSetKind::MenuDefault;
                                    state.named = None;
                                    if let Some(set) = self.session.project.menu_default_color_set {
                                        state.draft = set;
                                    }
                                }
                                Some((MenuColorSetKind::Named, Some(name))) => {
                                    // The project's named sets (New, Import…): M6.1377, the menu goes on the one
                                    // chosen, which its menus share, as in Encore.
                                    if let Some(set) =
                                        self.session.project.menu_color_sets.get(&name)
                                    {
                                        state.kind = MenuColorSetKind::Named;
                                        state.draft = *set;
                                        state.named = Some(name);
                                    }
                                }
                                Some((MenuColorSetKind::Custom | MenuColorSetKind::Named, _))
                                | None => {}
                            }
                        });
                        // Encore's New / Delete (the colour sets kept in the project) and Import / Export (files).
                        // M6.1562: New asks the name in Encore's New Color Set dialog (it was a Name field here).
                        let mut action = None;
                        ui.horizontal(|ui| {
                            crate::properties::prop_label(ui, "");
                            if ui.add(crate::theme::dialog_button(tl!("New…"))).clicked() {
                                action = Some(SetAction::New);
                            }
                            if ui
                                .add_enabled(
                                    state.named.is_some(),
                                    crate::theme::dialog_button(tl!("Delete")),
                                )
                                .clicked()
                            {
                                action = Some(SetAction::Delete);
                            }
                        });
                        ui.horizontal(|ui| {
                            crate::properties::prop_label(ui, "");
                            if ui
                                .add(crate::theme::dialog_button(tl!("Import…")))
                                .clicked()
                            {
                                action = Some(SetAction::Import);
                            }
                            if ui
                                .add(crate::theme::dialog_button(tl!("Export…")))
                                .clicked()
                            {
                                action = Some(SetAction::Export);
                            }
                        });
                        if let Some(action) = action {
                            self.color_set_action(&mut state, action, groups);
                        }
                        crate::theme::dialog_body(ui, "color_set_dialog_body", 230.0, |ui| {
                            ui.add_enabled_ui(state.kind != MenuColorSetKind::Automatic, |ui| {
                                color_set_fields(ui, &mut state.draft, groups)
                            });
                        });
                    });
                });
            });
        state.preview = preview;
        match answer.accepted() {
            Some(true) => {
                self.color_set_dialog = None;
                // M6.1275: on Menu Default the draft becomes the project's Menu Default, every menu's on it (one
                // step to undo); M6.1377: on a named set, that set.
                let set = set_value(&state.draft, groups);
                let params = match (state.kind, &state.named) {
                    (MenuColorSetKind::Automatic, _) => {
                        json!({ "menu": state.menu.0, "colorSet": null })
                    }
                    (MenuColorSetKind::MenuDefault, _) => {
                        json!({ "menu": state.menu.0, "colorSet": set, "menuDefault": true })
                    }
                    (MenuColorSetKind::Named, Some(name)) => {
                        json!({ "menu": state.menu.0, "colorSet": set, "colorSetName": name })
                    }
                    (MenuColorSetKind::Custom | MenuColorSetKind::Named, _) => {
                        json!({ "menu": state.menu.0, "colorSet": set })
                    }
                };
                let _ = self.run_command("menu.replaceColorSet", params);
            }
            Some(false) => self.color_set_dialog = None,
            None => self.color_set_dialog = Some(state),
        }
    }
}

/// The name the Menu Color Set dialog `state` shows its set by (the name of the set chosen, Custom, Menu Default or
/// Automatic).
fn menu_set_shown(state: &ColorSetDialog) -> String {
    match (&state.named, state.kind) {
        (Some(name), _) => name.clone(),
        (None, MenuColorSetKind::Custom | MenuColorSetKind::Named) => tl!("Custom").to_owned(),
        (None, MenuColorSetKind::MenuDefault) => tl!("Menu Default").to_owned(),
        (None, MenuColorSetKind::Automatic) => tl!("Automatic").to_owned(),
    }
}

/// M6.1318: Encore's message when the name of a colour set file imported is a set's already.
pub(crate) fn taken_notice(name: &str) -> String {
    tlf!(
        "Color set name “{name}” is already used. Assign a new name for the imported color set.",
        name = name
    )
}

/// A button of the dialog that acts on the project or a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SetAction {
    New,
    Delete,
    Import,
    Export,
}

impl DiscCraftApp {
    /// New (M6.1562: Encore's New Color Set dialog, which keeps the draft in the project under the name typed, then
    /// chosen), Delete (the named set chosen; M6.1377: its menus go to Menu Default, which the dialog then shows, as
    /// Encore's), Import (a file's set joins the named sets and is chosen) and Export (the draft to a file).
    fn color_set_action(&mut self, state: &mut ColorSetDialog, action: SetAction, groups: u8) {
        let set = set_value(&state.draft, groups);
        match action {
            SetAction::New => {
                let shown = menu_set_shown(state);
                self.ask_new_color_set(NewSetOf::Menu, &shown, None);
            }
            // M6.1374: as in Encore, after its question (Yes / No); the dialog shows Menu Default once it has gone
            // ([`DiscCraftApp::show_set_removal_prompt`], M6.1377).
            SetAction::Delete => {
                if let Some(name) = state.named.clone() {
                    self.pending_set_removal = Some(crate::confirm::PendingSetRemoval {
                        command: "menucolorset.delete",
                        name,
                    });
                }
            }
            // M6.1318: Encore's colour set files (.cs); DiscCraft's own from before (.dcmenucolors) are read too.
            SetAction::Import => crate::file_dialogs::ask(
                craft_dialogs::FileDialog::open()
                    .filter(tl!("Color Set Files"), &["cs", "dcmenucolors"]),
                crate::file_dialogs::Then::MenuColorsImport,
            ),
            SetAction::Export => {
                // Encore writes the name of the set chosen into the file, none for Automatic.
                let name = match (&state.named, state.kind) {
                    (Some(name), _) => name.clone(),
                    (None, MenuColorSetKind::MenuDefault) => tl!("Menu Default").to_owned(),
                    (None, _) => String::new(),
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
                    crate::file_dialogs::Then::MenuColorsExport(Box::new(
                        json!({ "colorSet": set, "name": name }),
                    )),
                );
            }
        }
    }

    /// The colour set file chosen for Import…: as in Encore (M6.1318), its set joins the project's named sets under the
    /// file's name (not the name in the file) and is chosen. When a set has that name already, the set is the draft,
    /// and M6.1562: New Color Set asks for a name, at first "Copy of" the file's, under Encore's message (Encore says it
    /// in a box of its own before).
    pub(crate) fn menu_colors_import(&mut self, path: &std::path::Path) {
        let Some(read) = self.run_query(
            "menucolorset.read",
            json!({ "path": path.to_string_lossy() }),
        ) else {
            return;
        };
        let Some(set) = read
            .get("colorSet")
            .and_then(|set| serde_json::from_value::<ColorSet>(set.clone()).ok())
        else {
            return;
        };
        let name = read
            .get("name")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_owned();
        let Some(dialog_menu) = self.color_set_dialog.as_ref().map(|state| state.menu) else {
            return;
        };
        // (M6.1570: Automatic and Menu Default too, as New has them: the file Export… offers for the Menu Default joined
        // the list as a second "Menu Default" that could not be told from it.)
        let taken = self.color_set_name_taken(NewSetOf::Menu, &name);
        let groups = self.session.project.highlight_groups(dialog_menu);
        let saved = !name.is_empty()
            && !taken
            && self
                .run_command(
                    "menucolorset.save",
                    json!({ "name": name, "colorSet": set_value(&set, groups) }),
                )
                .is_some();
        if let Some(state) = self.color_set_dialog.as_mut() {
            state.draft = set;
            if saved {
                state.kind = MenuColorSetKind::Named;
                state.named = Some(name);
            } else {
                state.kind = MenuColorSetKind::Custom;
                state.named = None;
                if taken {
                    let notice = taken_notice(&name);
                    self.ask_new_color_set(NewSetOf::Menu, &name, Some(notice));
                }
            }
        }
    }

    /// M6.1562: opens New Color Set for `of`, the name at first "Copy of `shown`" (cut to the longest name a set has),
    /// under `notice`.
    pub(crate) fn ask_new_color_set(&mut self, of: NewSetOf, shown: &str, notice: Option<String>) {
        let name = tlf!("Copy of {name}", name = shown)
            .chars()
            .take(disccraft_project::MAX_COLOR_SET_NAME)
            .collect();
        self.new_color_set = Some(NewColorSet {
            of,
            name,
            notice,
            taken: false,
        });
    }

    /// M6.1562: whether `name` is a set's of the list New Color Set adds to, as Encore's (letter case counts): one of
    /// the project's named sets, or the defaults by the names the list shows them by.
    fn color_set_name_taken(&self, of: NewSetOf, name: &str) -> bool {
        let project = &self.session.project;
        match of {
            NewSetOf::Menu => {
                name == tl!("Automatic")
                    || name == tl!("Menu Default")
                    || project.menu_color_sets.contains_key(name)
            }
            NewSetOf::Subtitles { .. } => {
                name == tl!("Timeline Default") || project.subtitle_color_sets.contains_key(name)
            }
        }
    }

    /// Draws New Color Set while it is open (M6.1562), or the box that says its name is taken.
    pub(crate) fn new_color_set_window(&mut self, ui: &mut Ui) {
        let Some(mut state) = self.new_color_set.clone() else {
            return;
        };
        if state.taken {
            // Encore's box, without the dialog; OK brings the dialog back.
            let answer = crate::widgets::dialog("new_color_set_taken", tl!("New Color Set"))
                .button(tl!("OK"), DialogRole::Accept)
                .show(ui, |ui| {
                    ui.set_width(360.0);
                    ui.label(tl!(
                        "The color set name you have entered is already in use."
                    ));
                });
            if answer.accepted().is_some() {
                state.taken = false;
            }
            self.new_color_set = Some(state);
            return;
        }
        let named = !state.name.trim().is_empty();
        let mut submitted = false;
        let answer = crate::widgets::dialog("new_color_set_dialog", tl!("New Color Set"))
            .button_if(tl!("OK"), DialogRole::Accept, named)
            .button(tl!("Cancel"), DialogRole::Cancel)
            .show(ui, |ui| {
                ui.set_width(300.0);
                if let Some(notice) = &state.notice {
                    ui.label(notice);
                }
                ui.label(tl!("New color set name:"));
                let field = crate::widgets::Text::singleline(&mut state.name)
                    .label(tl!("New color set name:"))
                    .desired_width(300.0)
                    .char_limit(disccraft_project::MAX_COLOR_SET_NAME)
                    .focus_when_none()
                    .select_on_focus()
                    .show(ui);
                submitted |= field.submitted();
            });
        let done = match answer {
            crate::widgets::DialogAnswer::Picked(0) => Some(true),
            crate::widgets::DialogAnswer::Picked(_) | crate::widgets::DialogAnswer::Closed => {
                Some(false)
            }
            crate::widgets::DialogAnswer::Open => (submitted && named).then_some(true),
        };
        match done {
            Some(true) => {
                // (The project keeps a set's name without the spaces around it.)
                let name = state.name.trim().to_owned();
                if name.is_empty() {
                    self.new_color_set = Some(state);
                } else if self.color_set_name_taken(state.of, &name) {
                    state.taken = true;
                    self.new_color_set = Some(state);
                } else {
                    self.new_color_set = None;
                    self.keep_new_color_set(state.of, &name);
                }
            }
            Some(false) => self.new_color_set = None,
            None => self.new_color_set = Some(state),
        }
    }

    /// New Color Set's OK: the colours of `of` kept under `name`, which is chosen (M6.1562).
    fn keep_new_color_set(&mut self, of: NewSetOf, name: &str) {
        match of {
            NewSetOf::Menu => {
                let Some(mut state) = self.color_set_dialog.clone() else {
                    return;
                };
                let groups = self.session.project.highlight_groups(state.menu);
                let set = set_value(&state.draft, groups);
                if self
                    .run_command(
                        "menucolorset.save",
                        json!({ "name": name, "colorSet": set }),
                    )
                    .is_some()
                {
                    state.kind = MenuColorSetKind::Named;
                    state.named = Some(name.to_owned());
                    self.color_set_dialog = Some(state);
                }
            }
            NewSetOf::Subtitles { owner, id } => {
                let _ = self.run_command("colorset.save", json!({ owner: id, "name": name }));
            }
        }
    }

    /// Writes the set (`{"colorSet", "name"}`) to the file chosen for Export….
    pub(crate) fn menu_colors_export(&mut self, set: &serde_json::Value, path: &std::path::Path) {
        let mut params = set.clone();
        if let Some(object) = params.as_object_mut() {
            let _ = object.insert("path".to_owned(), json!(path.to_string_lossy()));
        }
        if self.run_query("menucolorset.export", params).is_some() {
            self.status = tlf!("Exported: {path}", path = path.display());
        }
    }
}

/// `set` as the commands take it, with its first `groups` highlight groups (M6.1298: Encore's two; the menu keeps its
/// third, unless it has a button in it and the dialog shows it).
fn set_value(set: &ColorSet, groups: u8) -> serde_json::Value {
    let mut value = serde_json::to_value(set).unwrap_or(serde_json::Value::Null);
    if let Some(list) = value
        .get_mut("groups")
        .and_then(serde_json::Value::as_array_mut)
    {
        list.truncate(usize::from(groups));
    }
    value
}

/// The normal group and the first `groups` highlight groups (M6.1298: Encore's two, or three on a menu that has a
/// button in the third), in Encore's layout.
fn color_set_fields(ui: &mut Ui, set: &mut ColorSet, groups: u8) {
    ui.group(|ui| {
        ui.label(tl!("Normal Group"));
        egui::Grid::new("color_set_normal")
            .num_columns(3)
            .show(ui, |ui| {
                ui.label("");
                ui.label(tl!("Color"));
                ui.label(tl!("Opacity"));
                ui.end_row();
                ui.label("1:");
                color_button(ui, &mut set.normal.color);
                opacity_value(ui, &mut set.normal.opacity);
                ui.end_row();
                // Colours 2 and 3 (a subpicture's `(=2)` / `(=3)` layers).
                let mut more = set.normal_more.unwrap_or(DEFAULT_NORMAL_MORE);
                for (n, color) in (2..).zip(more.iter_mut()) {
                    ui.label(format!("{n}:"));
                    color_button(ui, &mut color.color);
                    opacity_value(ui, &mut color.opacity);
                    ui.end_row();
                }
                if more != set.normal_more.unwrap_or(DEFAULT_NORMAL_MORE) {
                    set.normal_more = Some(more);
                }
            });
    });
    for (index, group) in set.groups.iter_mut().enumerate().take(usize::from(groups)) {
        ui.group(|ui| {
            ui.label(tlf!("Highlight Group {n}", n = index.saturating_add(1)));
            egui::Grid::new(("color_set_group", index))
                .num_columns(5)
                .show(ui, |ui| {
                    ui.label("");
                    ui.label(tl!("Selected Color"));
                    ui.label("");
                    ui.label(tl!("Activated Color"));
                    ui.label("");
                    ui.end_row();
                    ui.label("1:");
                    color_button(ui, &mut group.selected);
                    opacity_value(ui, &mut group.selected_opacity);
                    ui.add_enabled_ui(!group.same_activated, |ui| {
                        color_button(ui, &mut group.activated);
                    });
                    ui.add_enabled_ui(!group.same_activated, |ui| {
                        opacity_value(ui, &mut group.activated_opacity);
                    });
                    ui.end_row();
                    // Colours 2 and 3 (a subpicture's `(=2)` / `(=3)` layers): tints of colour 1 until changed.
                    let before = group.more_colors();
                    let mut more = before;
                    for (n, color) in (2..).zip(more.iter_mut()) {
                        ui.label(format!("{n}:"));
                        color_button(ui, &mut color.selected);
                        opacity_value(ui, &mut color.selected_opacity);
                        ui.add_enabled_ui(!group.same_activated, |ui| {
                            color_button(ui, &mut color.activated);
                        });
                        ui.add_enabled_ui(!group.same_activated, |ui| {
                            opacity_value(ui, &mut color.activated_opacity);
                        });
                        ui.end_row();
                    }
                    if more != before {
                        group.more = Some(more);
                    }
                });
            ui.check(
                &mut group.same_activated,
                tl!("Use Selected Colors as Activated Colors"),
            );
        });
    }
}

fn color_button(ui: &mut Ui, color: &mut [u8; 3]) {
    let mut rgb = rgb_to_f32(*color);
    if ui.color_well(tl!("Color:"), &mut rgb).changed() {
        *color = rgb_from_f32(rgb);
    }
}

fn opacity_value(ui: &mut Ui, opacity: &mut u8) {
    let mut value = u16::from(*opacity);
    ui.add(
        crate::widgets::Number::new(&mut value)
            .range(0..=100)
            .suffix(" %"),
    );
    *opacity = u8::try_from(value).unwrap_or(100);
}

#[cfg(test)]
pub(crate) mod dialog_tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use crate::app::Selection;
    use crate::i18n::{tl, tlf};
    use craft_dialogs::{Answer, Kind, Request};
    use disccraft_project::{MenuColorSetKind, MenuId};
    use serde_json::json;

    /// M6.623: the Menu Color Set dialog (Encore's): New keeps the draft in the project under the name typed and
    /// chooses it (M6.1377: the menu goes on it on OK, shared); Export writes the draft to a file and Import reads one
    /// back; Delete takes the named set away (M6.1377: the dialog shows Menu Default then, as Encore's); Automatic and
    /// OK takes the menu's set away. M6.1318: the file is Encore's (.cs); Import keeps its set under the file's name
    /// and chooses it, and when that name is taken says so and offers "Copy of" it for New (M6.1562: in New Color
    /// Set). M6.1374: Delete asks first, as Encore does: No keeps the set, Yes deletes it.
    #[test]
    fn color_sets_are_kept_exported_imported_deleted_and_given_to_the_menu() {
        let dir = disccraft_test_support::TempDir::new("color-sets").unwrap();
        let file = dir.join("Warm.cs");
        let mut window = crate::ui_test::Window::new();
        let answer = file.clone();
        window.answer_dialogs(move |request: &Request| match request {
            Request::File(dialog) if matches!(dialog.kind, Kind::Save) => Answer::Saved {
                path: answer.clone(),
                filter: None,
            },
            Request::File(_) => Answer::Paths(vec![answer.clone()]),
            Request::Message(_) => Answer::Cancelled,
        });
        let made = window.run("menu.create", json!({ "name": "Coloured" }));
        let menu = MenuId(made["menu"].as_u64().unwrap());
        window.app.select(Selection::Menu(menu));
        window.app.open_color_set_dialog();
        let _ = window.settle();

        let _ = window.click(tl!("Automatic"));
        let _ = window.click(tl!("Menu Default"));
        assert_eq!(
            window.app.color_set_dialog.as_ref().unwrap().kind,
            MenuColorSetKind::MenuDefault
        );
        name_new_set(&mut window, "Studio");
        assert!(
            window
                .app
                .session
                .project
                .menu_color_sets
                .contains_key("Studio")
        );
        delete_asks_first(&mut window, "Studio", |window| {
            let sets = &window.app.session.project.menu_color_sets;
            sets.contains_key("Studio")
        });
        let state = window.app.color_set_dialog.as_ref().unwrap();
        assert_eq!(state.named, None);
        assert_eq!(state.kind, MenuColorSetKind::MenuDefault);

        let _ = window.click(tl!("Export…"));
        let _ = window.settle();
        assert!(file.is_file(), "{}", window.app.status);
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(
            text.contains("<ustring>adobe_dvd_color_set</ustring>"),
            "{text}"
        );
        assert!(
            !text.contains("<string></string>"),
            "the name of the set chosen, Menu Default: {text}"
        );
        let _ = window.click(tl!("Import…"));
        let _ = window.settle();
        let state = window.app.color_set_dialog.as_ref().unwrap();
        assert_eq!(state.kind, MenuColorSetKind::Named);
        assert_eq!(state.named.as_deref(), Some("Warm"), "named after the file");
        let imported = state.draft;
        assert_eq!(
            window.app.session.project.menu_color_sets.get("Warm"),
            Some(&imported)
        );
        // The name is taken now: Encore's message, and the set to keep under another name.
        let _ = window.click(tl!("Import…"));
        let _ = window.settle();
        let state = window.app.color_set_dialog.as_ref().unwrap();
        let notice = tlf!(
            "Color set name “{name}” is already used. Assign a new name for the imported color set.",
            name = "Warm"
        );
        assert!(window.shows(&notice));
        assert_eq!(
            (state.kind, &state.named),
            (MenuColorSetKind::Custom, &None)
        );
        assert_eq!(state.draft, imported);
        let copy = tlf!("Copy of {name}", name = "Warm");
        let asked = window.app.new_color_set.as_ref().unwrap();
        assert_eq!(asked.name, copy);
        assert_eq!(asked.notice.as_deref(), Some(notice.as_str()));
        let _ = window.click(tl!("OK"));
        assert!(window.app.new_color_set.is_none());
        assert!(!window.shows(&notice));
        let state = window.app.color_set_dialog.as_ref().unwrap();
        assert_eq!(state.named.as_deref(), Some(copy.as_str()));
        assert_eq!(window.app.session.project.menu_color_sets.len(), 2);

        let _ = window.click(tl!("OK"));
        assert!(window.app.color_set_dialog.is_none());
        let made = window.app.session.project.menu(menu).unwrap();
        assert_eq!(made.color_set_kind(), MenuColorSetKind::Named);
        assert_eq!(made.named_color_set(), Some(copy.as_str()));

        window.app.open_color_set_dialog();
        let _ = window.settle();
        let _ = window.click(&copy);
        let _ = window.click(tl!("Automatic"));
        let _ = window.click(tl!("OK"));
        assert!(
            window
                .app
                .session
                .project
                .menu(menu)
                .unwrap()
                .color_set
                .is_none()
        );
    }

    /// M6.1329: the Timeline Color Set dialog's Export… writes Encore's file (.cs) named after the set chosen, and
    /// Import… reads one: as in Encore (and its Menu Color Set dialog), the set joins the named sets under the file's
    /// name and the timeline takes it; when that name is taken, Encore's message, and "Copy of" the name for New.
    #[test]
    fn timeline_color_sets_go_to_encore_files_and_back() {
        let dir = disccraft_test_support::TempDir::new("timeline-color-sets").unwrap();
        let file = dir.join("Warm.cs");
        let mut window = crate::ui_test::Window::new();
        let asked = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let seen = asked.clone();
        let answer = file.clone();
        window.answer_dialogs(move |request: &Request| match request {
            Request::File(dialog) => {
                seen.borrow_mut().push(dialog.file_name.clone());
                if matches!(dialog.kind, Kind::Save) {
                    Answer::Saved {
                        path: answer.clone(),
                        filter: None,
                    }
                } else {
                    Answer::Paths(vec![answer.clone()])
                }
            }
            Request::Message(_) => Answer::Cancelled,
        });
        let timeline = window.timeline_with_video();
        let group = |fill: [u8; 3]| json!({ "fill": fill, "stroke": [0, 0, 0] });
        let _ = window.run(
            "timeline.setSubtitleColors",
            json!({ "timeline": timeline, "groups": [group([250, 200, 0]), group([0, 200, 250]), group([9, 9, 9])] }),
        );
        let _ = window.run(
            "colorset.save",
            json!({ "timeline": timeline, "name": "Warm" }),
        );
        let colors = |window: &crate::ui_test::Window| {
            window
                .app
                .session
                .project
                .timeline(disccraft_project::TimelineId(timeline))
                .unwrap()
                .subtitle_colors
        };
        let warm = colors(&window);
        assert!(warm.is_some());
        window.app.timeline_color_set_dialog = Some(disccraft_project::TimelineId(timeline));
        let _ = window.settle();
        let _ = window.click(tl!("Export…"));
        let _ = window.settle();
        assert_eq!(asked.borrow().clone(), [Some("Warm.cs".to_owned())]);
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("<string>Warm</string>"), "{text}");
        assert_eq!(
            window.app.status,
            tlf!("Exported: {path}", path = file.display())
        );
        // The name is taken: the colours, Encore's message, and the set to keep under another name.
        let _ = window.click(tl!("Import…"));
        let _ = window.settle();
        let notice = tlf!(
            "Color set name “{name}” is already used. Assign a new name for the imported color set.",
            name = "Warm"
        );
        assert!(window.shows(&notice));
        assert_eq!(colors(&window), warm);
        // M6.1562: in New Color Set, its name at first "Copy of" the file's.
        assert!(window.shows(tl!("New color set name:")));
        let _ = window.click(tl!("OK"));
        let _ = window.settle();
        let copy = tlf!("Copy of {name}", name = "Warm");
        let sets = &window.app.session.project.subtitle_color_sets;
        assert_eq!(sets.get(&copy).copied(), warm, "{sets:?}");
        assert!(!window.shows(&notice));
        // A free name: the set read joins the named sets under it, and the timeline shows it.
        let _ = window.run("colorset.delete", json!({ "name": "Warm" }));
        let _ = window.run(
            "timeline.setSubtitleColors",
            json!({ "timeline": timeline, "groups": null }),
        );
        let _ = window.settle();
        let _ = window.click(tl!("Import…"));
        let _ = window.settle();
        assert_eq!(
            window
                .app
                .session
                .project
                .subtitle_color_sets
                .get("Warm")
                .copied(),
            warm
        );
        assert_eq!(colors(&window), warm);
        assert!(!window.shows(&notice));
    }

    /// M6.1570: the file Export… offers for a set the list shows as the default ("Menu Default.cs", "Timeline Default.cs"),
    /// imported: its name is taken, as it is in New Color Set (M6.1562), which asks for another. It joined the list under
    /// the default's name, twice there with nothing to tell them apart, a name New itself refuses.
    #[test]
    fn a_file_named_as_the_default_is_imported_under_another_name() {
        let dir = disccraft_test_support::TempDir::new("color-sets-default").unwrap();
        let offered = std::rc::Rc::new(std::cell::RefCell::new(dir.join("none.cs")));
        let mut window = crate::ui_test::Window::new();
        let (file, folder) = (offered.clone(), dir.to_path_buf());
        window.answer_dialogs(move |request: &Request| match request {
            Request::File(dialog) if matches!(dialog.kind, Kind::Save) => {
                *file.borrow_mut() = folder.join(dialog.file_name.clone().unwrap());
                Answer::Saved {
                    path: file.borrow().clone(),
                    filter: None,
                }
            }
            Request::File(_) => Answer::Paths(vec![file.borrow().clone()]),
            Request::Message(_) => Answer::Cancelled,
        });
        let timeline = window.timeline_with_video();
        let made = window.run("menu.create", json!({ "name": "Coloured" }));
        for (default, menus) in [
            (tl!("Menu Default"), true),
            (tl!("Timeline Default"), false),
        ] {
            if menus {
                let menu = MenuId(made["menu"].as_u64().unwrap());
                window.app.select(Selection::Menu(menu));
                window.app.open_color_set_dialog();
                let _ = window.settle();
                let _ = window.click(tl!("Automatic"));
                let _ = window.click(default);
                // (Escape closes New Color Set alone, not the dialog it was opened from.)
                let _ = window.click(tl!("New…"));
                assert!(window.app.new_color_set.is_some());
                let _ = window.press(egui::Key::Escape, egui::Modifiers::NONE);
                assert!(window.app.new_color_set.is_none());
                assert!(window.app.color_set_dialog.is_some());
            } else {
                window.app.color_set_dialog = None;
                window.app.timeline_color_set_dialog =
                    Some(disccraft_project::TimelineId(timeline));
                let _ = window.settle();
            }
            let _ = window.click(tl!("Export…"));
            let _ = window.settle();
            let written = offered.borrow().clone();
            assert_eq!(written, dir.join(format!("{default}.cs")));
            assert!(written.is_file());
            let _ = window.click(tl!("Import…"));
            let _ = window.settle();
            let sets = |window: &crate::ui_test::Window| -> Vec<String> {
                let project = &window.app.session.project;
                if menus {
                    project.menu_color_sets.keys().cloned().collect()
                } else {
                    project.subtitle_color_sets.keys().cloned().collect()
                }
            };
            assert_eq!(sets(&window), Vec::<String>::new());
            assert!(window.shows(&super::taken_notice(default)));
            let _ = window.click(tl!("OK"));
            assert_eq!(sets(&window), [tlf!("Copy of {name}", name = default)]);
        }
    }

    /// M6.1562, as Encore's (docs/encore-behavior.md 9.136): New of a timeline's colour set (here in Timeline ▸ Edit
    /// Timeline Color Set…) asks the name in New Color Set: "New color set name:", at first "Copy of" the set shown. OK
    /// (Enter) keeps the colours under it, which the timeline goes on, one Edit ▸ Undo each. A name a set of the list
    /// has (Timeline Default too, and with spaces around it) is refused by Encore's box, without the dialog, whose OK
    /// brings the dialog back with the name; letter case counts. OK and Enter do nothing while the name is empty, and
    /// Cancel keeps nothing. (New took the name from a Name field beside it, and kept a set under a name taken.)
    #[test]
    fn new_asks_the_name_in_new_color_set() {
        let mut window = crate::ui_test::Window::new();
        window.app.language = crate::i18n::Language::En;
        let timeline = disccraft_project::TimelineId(window.timeline_with_video());
        window.app.timeline_color_set_dialog = Some(timeline);
        let _ = window.settle();
        let sets = |window: &crate::ui_test::Window| -> Vec<String> {
            let mut names: Vec<String> = window
                .app
                .session
                .project
                .subtitle_color_sets
                .keys()
                .cloned()
                .collect();
            names.sort();
            names
        };
        let on = |window: &crate::ui_test::Window| {
            let project = &window.app.session.project;
            project
                .named_subtitle_set_of(disccraft_project::SubtitleSetHolder::Timeline(timeline))
                .map(str::to_owned)
        };
        let taken = "The color set name you have entered is already in use.";
        let asked = "New color set name:";

        let _ = window.click("New…");
        assert!(window.shows("New Color Set") && window.shows(asked));
        assert!(
            window.shows("Copy of Timeline Default"),
            "{:?}",
            window.shown
        );
        let _ = window.press(egui::Key::Enter, egui::Modifiers::NONE);
        assert!(window.app.new_color_set.is_none() && !window.shows(asked));
        assert_eq!(sets(&window), ["Copy of Timeline Default"]);
        assert_eq!(on(&window).as_deref(), Some("Copy of Timeline Default"));

        // Names taken: the box alone, and its OK brings the dialog back with the name.
        let _ = window.click("New…");
        assert!(window.shows("Copy of Copy of Timeline Default"));
        for name in [
            "Timeline Default",
            "Copy of Timeline Default",
            " Copy of Timeline Default ",
        ] {
            offer_name(&mut window, name);
            assert!(window.shows(taken), "{name}");
            assert!(!window.shows(asked), "{name}: the dialog waits hidden");
            let _ = window.click("OK");
            assert!(!window.shows(taken) && window.shows(asked));
            assert_eq!(window.app.new_color_set.as_ref().unwrap().name, name);
            assert_eq!(sets(&window), ["Copy of Timeline Default"]);
        }
        // Another letter case is another name.
        offer_name(&mut window, "timeline default");
        assert!(window.app.new_color_set.is_none());
        assert_eq!(
            sets(&window),
            ["Copy of Timeline Default", "timeline default"]
        );
        assert_eq!(on(&window).as_deref(), Some("timeline default"));

        // An empty name: OK and Enter do nothing. Cancel keeps nothing.
        let _ = window.click("New…");
        offer_name(&mut window, "  ");
        let _ = window.press(egui::Key::Enter, egui::Modifiers::NONE);
        assert!(window.shows(asked) && !window.shows(taken));
        let _ = window.click("Cancel");
        assert!(window.app.new_color_set.is_none());
        assert_eq!(sets(&window).len(), 2);

        // One Edit ▸ Undo takes one New away.
        window.app.undo();
        let _ = window.settle();
        assert_eq!(sets(&window), ["Copy of Timeline Default"]);
        assert_eq!(on(&window).as_deref(), Some("Copy of Timeline Default"));
    }

    /// M6.1562: `name` typed in New Color Set, and its OK.
    fn offer_name(window: &mut crate::ui_test::Window, name: &str) {
        window.app.new_color_set.as_mut().unwrap().name = name.to_owned();
        let _ = window.settle();
        let _ = window.click("OK");
    }

    /// M6.1562, as Encore's (docs/encore-behavior.md 9.136): the Menu Color Set dialog's New asks in the same New Color
    /// Set, at first "Copy of Menu Default" (of the set shown); Automatic and Menu Default are taken, as the project's
    /// named sets are; OK keeps the draft under the name, chosen in the dialog. (The name was typed in a field beside
    /// New, and a set's name kept the draft under it in its place.)
    #[test]
    fn new_of_the_menu_color_set_dialog_asks_the_same() {
        let taken = "The color set name you have entered is already in use.";
        let mut window = crate::ui_test::Window::new();
        window.app.language = crate::i18n::Language::En;
        let made = window.run("menu.create", json!({ "name": "Coloured" }));
        let menu = MenuId(made["menu"].as_u64().unwrap());
        window.app.select(Selection::Menu(menu));
        window.app.open_color_set_dialog();
        let _ = window.settle();
        let _ = window.click("Automatic");
        let _ = window.click("Menu Default");
        let _ = window.click("New…");
        assert!(window.shows("Copy of Menu Default"), "{:?}", window.shown);
        for name in ["Automatic", "Menu Default"] {
            offer_name(&mut window, name);
            assert!(window.shows(taken), "{name}");
            let _ = window.click("OK");
            assert!(!window.shows(taken));
        }
        offer_name(&mut window, "Studio");
        assert!(window.app.new_color_set.is_none());
        let state = window.app.color_set_dialog.as_ref().unwrap();
        assert_eq!(
            (state.kind, state.named.as_deref()),
            (MenuColorSetKind::Named, Some("Studio"))
        );
        assert!(
            window
                .app
                .session
                .project
                .menu_color_sets
                .contains_key("Studio")
        );
        let _ = window.click("New…");
        assert!(window.shows("Copy of Studio"));
        offer_name(&mut window, "Studio");
        assert!(window.shows(taken));
    }

    /// M6.1562: New… of the colour set dialog open, and `name` typed in New Color Set and OK.
    pub(crate) fn name_new_set(window: &mut crate::ui_test::Window, name: &str) {
        let _ = window.click(tl!("New…"));
        assert!(
            window.shows(tl!("New color set name:")),
            "{:?}",
            window.shown
        );
        window.app.new_color_set.as_mut().unwrap().name = name.to_owned();
        let _ = window.settle();
        let _ = window.click(tl!("OK"));
        assert!(window.app.new_color_set.is_none(), "{name} is taken");
    }

    /// M6.1374: Delete of the set `name` asks first, as Encore does: No keeps the set (`kept`, the dialog it was asked
    /// from still open), Yes deletes it.
    fn delete_asks_first(
        window: &mut crate::ui_test::Window,
        name: &str,
        kept: impl Fn(&crate::ui_test::Window) -> bool,
    ) {
        let question = tlf!("Delete the color set “{name}”?", name = name);
        let _ = window.click(tl!("Delete"));
        assert!(window.shows(&question), "{:?}", window.shown);
        assert!(window.shows(tl!("Delete Color Set")));
        let _ = window.click(tl!("No"));
        assert!(!window.shows(&question));
        assert!(kept(window), "No keeps it");
        let _ = window.click(tl!("Delete"));
        let _ = window.click(tl!("Yes"));
        assert!(!window.shows(&question));
        assert!(!kept(window), "Yes deletes it");
        assert!(window.app.pending_set_removal.is_none());
    }

    /// M6.1374: a timeline's colour set's Delete asks first too, as Encore does (in its Color Set dialog; DiscCraft's
    /// is in Properties and in Timeline ▸ Edit Timeline Color Set…): No keeps the set, Yes deletes it.
    #[test]
    fn deleting_a_timeline_color_set_asks_first() {
        let mut window = crate::ui_test::Window::new();
        let made = window.run("timeline.create", json!({ "name": "Main" }));
        let timeline = made["timeline"].as_u64().unwrap();
        let group = |fill: [u8; 3]| json!({ "fill": fill, "stroke": [0, 0, 0] });
        let groups = [group([250, 200, 0]), group([0, 200, 250]), group([9, 9, 9])];
        let _ = window.run(
            "timeline.setSubtitleColors",
            json!({ "timeline": timeline, "groups": groups }),
        );
        let _ = window.run(
            "colorset.save",
            json!({ "timeline": timeline, "name": "Warm" }),
        );
        window.app.timeline_color_set_dialog = Some(disccraft_project::TimelineId(timeline));
        let _ = window.settle();
        delete_asks_first(&mut window, "Warm", |window| {
            let sets = &window.app.session.project.subtitle_color_sets;
            sets.contains_key("Warm")
        });
    }

    /// M6.1298: the dialog of a new menu shows Encore's highlight groups 1 and 2 and leaves the menu's third as it
    /// was; on a menu made before with a button in group 3 it shows that group too, and OK gives its colours.
    #[test]
    fn the_dialog_shows_a_third_group_only_where_a_button_is_in_it() {
        let mut window = crate::ui_test::Window::new();
        let made = window.run("menu.create", json!({ "name": "Groups" }));
        let menu = MenuId(made["menu"].as_u64().unwrap());
        let _ = window.run("menu.addButton", json!({ "menu": menu.0, "label": "Play" }));
        let _ = window.run(
            "menu.replaceColorSet",
            json!({ "menu": menu.0, "menuDefault": true }),
        );
        let third = |window: &crate::ui_test::Window| {
            window
                .app
                .session
                .project
                .menu(menu)
                .unwrap()
                .color_set_or_default()
                .groups[2]
        };
        let group = |n: u8| tlf!("Highlight Group {n}", n = n);
        let before = third(&window);
        for (in_group_3, shown) in [
            (false, before),
            (true, {
                let mut green = before;
                green.selected = [0, 255, 0];
                green
            }),
        ] {
            if in_group_3 {
                window.app.session.project.menu_mut(menu).unwrap().buttons[0].highlight_group = 3;
            }
            window.app.select(Selection::Menu(menu));
            window.app.open_color_set_dialog();
            let _ = window.settle();
            assert!(window.shows(&group(2)));
            assert_eq!(window.shows(&group(3)), in_group_3);
            window.app.color_set_dialog.as_mut().unwrap().draft.groups[2].selected = [0, 255, 0];
            let _ = window.click(tl!("OK"));
            assert_eq!(third(&window), shown, "{in_group_3}");
        }
    }

    /// M6.1275: Encore's Menu Default is one set of the project: its colours changed in one menu's dialog change every
    /// menu on it (one step to undo), and a menu of its own or automatic keeps its colours.
    #[test]
    fn menu_default_changed_in_one_menu_changes_every_menu_on_it() {
        let mut window = crate::ui_test::Window::new();
        let [one, two, own, automatic] = ["One", "Two", "Own", "Automatic"].map(|name| {
            let made = window.run("menu.create", json!({ "name": name }));
            MenuId(made["menu"].as_u64().unwrap())
        });
        for id in [one, two] {
            let _ = window.run(
                "menu.replaceColorSet",
                json!({ "menu": id.0, "menuDefault": true }),
            );
        }
        let mut blue = window
            .app
            .session
            .project
            .menu(one)
            .unwrap()
            .color_set_or_default();
        blue.groups[0].selected = [0, 0, 255];
        let _ = window.run(
            "menu.replaceColorSet",
            json!({ "menu": own.0, "colorSet": serde_json::to_value(blue).unwrap() }),
        );
        window.app.select(Selection::Menu(one));
        window.app.open_color_set_dialog();
        let _ = window.settle();
        let state = window.app.color_set_dialog.as_mut().unwrap();
        assert_eq!(state.kind, MenuColorSetKind::MenuDefault);
        state.draft.groups[0].selected_opacity = 80;
        let wanted = state.draft;
        let steps = window.app.session.undo_depth();
        let _ = window.click(tl!("OK"));
        let project = &window.app.session.project;
        assert_eq!(project.menu_default_color_set, Some(wanted));
        for id in [one, two] {
            assert_eq!(project.menu(id).unwrap().color_set, Some(wanted), "{id:?}");
        }
        assert_eq!(project.menu(own).unwrap().color_set, Some(blue));
        assert_eq!(project.menu(automatic).unwrap().color_set, None);
        assert_eq!(window.app.session.undo_depth(), steps + 1, "one step");
        window.app.undo();
        let _ = window.settle();
        let project = &window.app.session.project;
        assert_ne!(project.menu(two).unwrap().color_set, Some(wanted));
    }
}
