//! Encore's Menu ▸ Edit Menu Color Set… dialog: the menu's colour set (automatic, the project's Menu Default, or the
//! menu's own), with the normal group and each highlight group's selected / activated colour and opacity, and a live
//! preview.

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
    /// change every menu on it, as in Encore), or one of the menu's own (Custom).
    pub(crate) kind: MenuColorSetKind,
    /// The set being edited (the automatic one while `kind` is automatic).
    pub(crate) draft: ColorSet,
    /// Whether the viewer shows the draft.
    pub(crate) preview: bool,
    /// The project's named set the draft was taken from, if any (Delete removes it). The menu takes a copy of it, a
    /// set of its own.
    pub(crate) named: Option<String>,
    /// The name typed for New.
    pub(crate) new_name: String,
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
            named: None,
            new_name: String::new(),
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
                            let shown = match (&state.named, state.kind) {
                                (Some(name), _) => name.clone(),
                                (None, MenuColorSetKind::Custom) => tl!("Custom").to_owned(),
                                (None, MenuColorSetKind::MenuDefault) => {
                                    tl!("Menu Default").to_owned()
                                }
                                (None, MenuColorSetKind::Automatic) => tl!("Automatic").to_owned(),
                            };
                            // (kind, named): Automatic, Menu Default, or a named set of the project (Custom).
                            let picked = crate::select::Choice::new(
                                tl!("Color Set:"),
                                (state.kind, state.named.clone()),
                            )
                            .option((MenuColorSetKind::Automatic, None), tl!("Automatic"))
                            .option((MenuColorSetKind::MenuDefault, None), tl!("Menu Default"))
                            .options(self.session.project.menu_color_sets.keys().map(|name| {
                                ((MenuColorSetKind::Custom, Some(name.clone())), name.clone())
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
                                Some((MenuColorSetKind::Custom, Some(name))) => {
                                    // The project's named sets (New): the menu takes a copy of the one chosen.
                                    if let Some(set) =
                                        self.session.project.menu_color_sets.get(&name)
                                    {
                                        state.kind = MenuColorSetKind::Custom;
                                        state.draft = *set;
                                        state.named = Some(name);
                                    }
                                }
                                Some((MenuColorSetKind::Custom, None)) | None => {}
                            }
                        });
                        // Encore's New / Delete (the colour sets kept in the project) and Import / Export (files).
                        let mut action = None;
                        ui.horizontal(|ui| {
                            crate::properties::prop_label(ui, tl!("Name:"));
                            let _ = ui.add(
                                crate::widgets::Text::singleline(&mut state.new_name)
                                    .desired_width(140.0),
                            );
                            if ui
                                .add_enabled(
                                    !state.new_name.trim().is_empty(),
                                    crate::theme::dialog_button(tl!("New")),
                                )
                                .clicked()
                            {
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
                            self.color_set_action(&mut state, action);
                        }
                        crate::theme::dialog_body(ui, "color_set_dialog_body", 230.0, |ui| {
                            ui.add_enabled_ui(state.kind != MenuColorSetKind::Automatic, |ui| {
                                color_set_fields(ui, &mut state.draft)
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
                // step to undo).
                let set = serde_json::to_value(state.draft).unwrap_or(serde_json::Value::Null);
                let params = match state.kind {
                    MenuColorSetKind::Automatic => {
                        json!({ "menu": state.menu.0, "colorSet": null })
                    }
                    MenuColorSetKind::MenuDefault => {
                        json!({ "menu": state.menu.0, "colorSet": set, "menuDefault": true })
                    }
                    MenuColorSetKind::Custom => json!({ "menu": state.menu.0, "colorSet": set }),
                };
                let _ = self.run_command("menu.replaceColorSet", params);
            }
            Some(false) => self.color_set_dialog = None,
            None => self.color_set_dialog = Some(state),
        }
    }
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
    /// New (keeps the draft in the project under the typed name, which the menu then takes a copy of), Delete (the
    /// named set chosen; the draft stays, the menu's own), Import (a file's set becomes the draft: of the Menu Default
    /// when that is chosen, else the menu's own) and Export (the draft to a file).
    fn color_set_action(&mut self, state: &mut ColorSetDialog, action: SetAction) {
        let set = serde_json::to_value(state.draft).unwrap_or(serde_json::Value::Null);
        match action {
            SetAction::New => {
                let name = state.new_name.trim().to_owned();
                if self
                    .run_command(
                        "menucolorset.save",
                        json!({ "name": name, "colorSet": set }),
                    )
                    .is_some()
                {
                    state.kind = MenuColorSetKind::Custom;
                    state.named = Some(name);
                    state.new_name.clear();
                }
            }
            SetAction::Delete => {
                if let Some(name) = state.named.take() {
                    let _ = self.run_command("menucolorset.delete", json!({ "name": name }));
                }
            }
            SetAction::Import => crate::file_dialogs::ask(
                craft_dialogs::FileDialog::open().filter(tl!("Menu Color Set"), &["dcmenucolors"]),
                crate::file_dialogs::Then::MenuColorsImport,
            ),
            SetAction::Export => crate::file_dialogs::ask(
                craft_dialogs::FileDialog::save()
                    .filter(tl!("Menu Color Set"), &["dcmenucolors"])
                    .file_name("colors.dcmenucolors"),
                crate::file_dialogs::Then::MenuColorsExport(Box::new(set)),
            ),
        }
    }

    /// The menu colour set file chosen for Import…: its set becomes the dialog's draft (the Menu Default's when that is
    /// chosen, else the menu's own).
    pub(crate) fn menu_colors_import(&mut self, path: &std::path::Path) {
        let read = self.run_query(
            "menucolorset.read",
            json!({ "path": path.to_string_lossy() }),
        );
        if let Some(read) = read
            .and_then(|read| serde_json::from_value::<ColorSet>(read.get("colorSet")?.clone()).ok())
            && let Some(state) = self.color_set_dialog.as_mut()
        {
            if state.kind != MenuColorSetKind::MenuDefault {
                state.kind = MenuColorSetKind::Custom;
            }
            state.named = None;
            state.draft = read;
        }
    }

    /// Writes `set` to the file chosen for Export….
    pub(crate) fn menu_colors_export(&mut self, set: &serde_json::Value, path: &std::path::Path) {
        if self
            .run_query(
                "menucolorset.export",
                json!({ "path": path.to_string_lossy(), "colorSet": set }),
            )
            .is_some()
        {
            self.status = tlf!("Exported: {path}", path = path.display());
        }
    }
}

/// The normal group and the highlight groups, in Encore's layout.
fn color_set_fields(ui: &mut Ui, set: &mut ColorSet) {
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
    for (index, group) in set.groups.iter_mut().enumerate() {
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
mod dialog_tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use crate::app::Selection;
    use crate::i18n::tl;
    use craft_dialogs::{Answer, Kind, Request};
    use disccraft_project::{MenuColorSetKind, MenuId};
    use serde_json::json;

    /// M6.623: the Menu Color Set dialog (Encore's): New keeps the draft in the project under the name typed and the
    /// menu takes a copy of it (Custom); Export writes the draft to a file and Import reads one back; Delete takes the
    /// named set away; OK gives the menu its own set, Automatic and OK takes it away again.
    #[test]
    fn color_sets_are_kept_exported_imported_deleted_and_given_to_the_menu() {
        let dir = disccraft_test_support::TempDir::new("color-sets").unwrap();
        let file = dir.join("colors.dcmenucolors");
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
        window.app.color_set_dialog.as_mut().unwrap().new_name = "Studio".to_owned();
        let _ = window.settle();
        let _ = window.click(tl!("New"));
        assert!(
            window
                .app
                .session
                .project
                .menu_color_sets
                .contains_key("Studio")
        );
        let _ = window.click(tl!("Delete"));
        let sets = &window.app.session.project.menu_color_sets;
        assert!(!sets.contains_key("Studio"), "{sets:?}");

        let _ = window.click(tl!("Export…"));
        let _ = window.settle();
        assert!(file.is_file(), "{}", window.app.status);
        let _ = window.click(tl!("Import…"));
        let _ = window.settle();
        let state = window.app.color_set_dialog.as_ref().unwrap();
        assert!(
            state.kind == MenuColorSetKind::Custom && state.named.is_none(),
            "an imported set is the menu's own"
        );

        let _ = window.click(tl!("OK"));
        assert!(window.app.color_set_dialog.is_none());
        let made = window.app.session.project.menu(menu).unwrap();
        assert_eq!(made.color_set_kind(), MenuColorSetKind::Custom);

        window.app.open_color_set_dialog();
        let _ = window.settle();
        let _ = window.click(tl!("Custom"));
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
