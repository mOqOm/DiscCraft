//! M6.1391: the notice that a menu just imported into a DVD project has more buttons than a DVD's menu page, as Encore's Too
//! Many Buttons (docs/encore-behavior.md 9.104): the menu is made with all of them, and the disc has the first 36. Once
//! Don't show again was ticked it is not said (until Preferences ▸ General ▸ Reset Warning Dialogs).

use crate::app::DiscCraftApp;
use crate::i18n::{tl, tlf};
use crate::widgets::CraftWidgets as _;
use craft_ui::sections::DialogRole;
use disccraft_project::{MAX_BUTTONS, MenuId};
use serde_json::Value;

/// The dialog's width.
const WIDTH: f32 = 440.0;
/// The menus that it names.
const NAMED: usize = 6;

/// The open notice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ManyButtons {
    /// The menus, each with the number of its buttons.
    pub(crate) menus: Vec<(String, u64)>,
    /// Don't show again.
    pub(crate) hide: bool,
}

impl DiscCraftApp {
    /// Says which menus of `answer` (of `menu.import` or `menu.replace`) have buttons that the disc's page cannot have.
    /// (With a notice already open, its menus are named there.)
    pub(crate) fn tell_of_buttons_past_the_disc(&mut self, answer: &Value) {
        let over = answer.get("buttonsNotOnDisc").and_then(Value::as_array);
        let named = over.into_iter().flatten().filter_map(|menu| {
            let id = menu.get("menu").and_then(Value::as_u64)?;
            let buttons = menu.get("buttons").and_then(Value::as_u64)?;
            let menu = self.session.project.menu(MenuId(id))?;
            Some((menu.name.clone(), buttons))
        });
        let menus: Vec<(String, u64)> = named.collect();
        if menus.is_empty() || crate::workspace::load_hide_many_buttons_warning() {
            return;
        }
        match &mut self.many_buttons {
            Some(open) => open.menus.extend(menus),
            None => self.many_buttons = Some(ManyButtons { menus, hide: false }),
        }
    }

    /// The dialog of [`Self::tell_of_buttons_past_the_disc`].
    pub(crate) fn show_many_buttons(&mut self, ui: &mut egui::Ui) {
        let Some(open) = &mut self.many_buttons else {
            return;
        };
        let answer = crate::widgets::dialog("many_buttons", tl!("Too Many Buttons"))
            .button(tl!("OK"), DialogRole::Accept)
            .show(ui, |ui| {
                ui.set_width(WIDTH);
                for (name, count) in open.menus.iter().take(NAMED) {
                    ui.label(tlf!(
                        "“{name}” has {count} buttons.",
                        name = name,
                        count = count
                    ));
                }
                let more = open.menus.len().saturating_sub(NAMED);
                if more > 0 {
                    ui.label(tlf!("and {n} more", n = more));
                }
                ui.add_space(crate::theme::GAP);
                ui.label(tlf!(
                    "A menu on a DVD has at most {most}. The others stay in its picture, but cannot be chosen on the disc.",
                    most = MAX_BUTTONS
                ));
                ui.add_space(crate::theme::GAP);
                let _ = ui.check(&mut open.hide, tl!("Don't show again"));
            });
        if answer == crate::widgets::DialogAnswer::Open {
            return;
        }
        // (Closed without OK, it is said again the next time.)
        let hide = open.hide && answer == crate::widgets::DialogAnswer::Picked(0);
        self.many_buttons = None;
        if hide && let Err(error) = crate::workspace::save_hide_many_buttons_warning(true) {
            self.status = error;
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use crate::i18n::Language;
    use crate::menu_commands::MenuImport;
    use crate::ui_test::Window;
    use disccraft_photo::PsdLayer;
    use std::path::{Path, PathBuf};

    /// A PSD of a frame of 720 x 480 with `count` button sets, eight in a row.
    fn psd(dir: &Path, name: &str, count: u32) -> PathBuf {
        let (width, height) = (720_u32, 480_u32);
        let picture = |(x, y): (u32, u32)| -> Vec<u8> {
            let mut rgba = Vec::new();
            for index in 0..width * height {
                let (column, row) = (index % width, index / width);
                let inside = (x..x + 60).contains(&column) && (y..y + 40).contains(&row);
                rgba.extend([200, 200, 200, if inside { 255 } else { 0 }]);
            }
            rgba
        };
        let sets = (0..count).map(|index| PsdLayer::Group {
            name: format!("(+) Button {}", index + 1),
            id: None,
            children: vec![PsdLayer::Raster {
                name: "art".to_owned(),
                rgba: picture((40 + index % 8 * 80, 40 + index / 8 * 60)),
                visible: true,
            }],
        });
        let path = dir.join(name);
        let layers: Vec<PsdLayer> = sets.collect();
        disccraft_photo::write_layered_psd(&path, width, height, &layers).unwrap();
        path
    }

    /// A PSD of 40 buttons becomes a menu of a DVD project with all of them, and a dialog says that the disc has 36
    /// (DiscCraft refused the PSD). With Don't show again it is not said until Reset Warning Dialogs; a menu of 36, and one of
    /// a Blu-ray project, are not told of. One more button can be added and pasted.
    #[test]
    fn a_psd_with_more_buttons_than_a_dvd_is_imported_and_told_of() {
        let dir = disccraft_test_support::TempDir::new("many-buttons").unwrap();
        let (many, fits) = (psd(&dir, "Many.psd", 40), psd(&dir, "Fits.psd", 36));
        let mut window = Window::new();
        window.app.language = Language::En;
        window.app.import_menu_path(MenuImport::Menu, &fits);
        assert_eq!(window.app.many_buttons, None, "{}", window.app.status);
        window.app.import_menu_path(MenuImport::Menu, &many);
        let _ = window.settle();
        assert!(window.shows("Too Many Buttons"), "{:?}", window.shown);
        assert!(window.shows("“Many” has 40 buttons."));
        let menus = window.app.session.project.menus.values();
        let counts: Vec<usize> = menus.map(|menu| menu.buttons.len()).collect();
        assert_eq!(counts, [36, 40]);

        // Its buttons can be chosen, added to and pasted, as in Encore.
        let menu = *window.app.session.project.menus.keys().last().unwrap();
        let add = serde_json::json!({ "menu": menu.0, "label": "More" });
        let _ = window.run("menu.addButton", add);
        let found = window.app.session.project.menu(menu).unwrap();
        assert_eq!(found.buttons.len(), 41);
        assert!(window.app.many_buttons.is_some());

        let _ = window.click("Don't show again");
        let _ = window.settle();
        let _ = window.click("OK");
        let _ = window.settle();
        assert_eq!(window.app.many_buttons, None);
        assert!(crate::workspace::load_hide_many_buttons_warning());
        window.app.import_menu_path(MenuImport::Menu, &many);
        assert_eq!(window.app.many_buttons, None);
        crate::workspace::save_hide_many_buttons_warning(false).unwrap();
        window.app.replace_menu_with(menu, &many);
        assert!(window.app.many_buttons.is_some(), "{}", window.app.status);
        window.app.many_buttons = None;

        window.app.session.project.settings.kind = disccraft_project::DiscKind::BluRay;
        window.app.import_menu_path(MenuImport::Menu, &many);
        assert_eq!(window.app.many_buttons, None);
        let menus = window.app.session.project.menus.values();
        assert_eq!(menus.last().map(|menu| menu.buttons.len()), Some(40));
    }
}
