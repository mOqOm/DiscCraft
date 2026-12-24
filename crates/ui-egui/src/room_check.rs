//! Before a build begins, whether what it writes fits on the drives it writes to (M6.1064). A Blu-ray takes hours, and
//! one that ran out of room told so at the end. Before that, as Encore's, a DVD of a project with features a DVD does
//! not support says so (M6.1304).

use crate::app::DiscCraftApp;
use crate::build_panel::format_bytes;
use crate::i18n::{tl, tlf};
use crate::project_panel::TranscodeState;
use crate::widgets::CraftWidgets as _;
use craft_ui::sections::DialogRole;
use disccraft_build::room::{Sizes, short_of_room, writes_of};
use disccraft_build::{BuildOptions, OutputKind};
use std::path::PathBuf;

/// The dialog's width.
const WIDTH: f32 = 440.0;

impl DiscCraftApp {
    /// What a build started now writes: the disc, and the transcodes it has yet to make.
    fn build_writes(&self) -> Vec<(PathBuf, u64)> {
        let (Some(options), Some(usage)) = (self.cache_options(), &self.usage) else {
            return Vec::new();
        };
        // (A disc is written from an image.)
        let output = if self.disc.chosen {
            BuildOptions {
                output: OutputKind::Iso,
                path: self.disc_image_path(),
                ..options.clone()
            }
        } else {
            options.clone()
        };
        let sizes = Sizes {
            disc: usage.estimated_bytes,
            menus: usage.menu_bytes,
            timeline: &|id| usage.timelines.get(&id.0).copied().unwrap_or(0),
            made_anew: &|asset| self.transcode.get(&asset.0) == Some(&TranscodeState::Untranscoded),
        };
        let cache = disccraft_build::cache_dir(&options);
        writes_of(&self.session.project, &output, &cache, &sizes)
    }

    /// The Build button, the project checked: the build begins, unless a drive has too little room for it, which a dialog
    /// says first. M6.1304: before that, as Encore's warning at the start of its build, a DVD of a project with features a
    /// DVD does not support (its pop-up menus) says so in a dialog, unless Don't show again was ticked in it.
    pub(crate) fn begin_build(&mut self) {
        if !self.session.project.popups_a_dvd_lacks().is_empty()
            && !crate::workspace::load_hide_dvd_features_warning()
        {
            self.dvd_features_prompt = Some(false);
            return;
        }
        self.check_room();
    }

    /// The dialog of [`Self::begin_build`] for a DVD without some of the project's features (M6.1304, Encore's): OK goes
    /// on with the build (and with Don't show again ticked, the dialog is not shown again until Preferences ▸ General ▸
    /// Reset Warning Dialogs), Cancel does not build. (The words are DiscCraft's: Encore's English ones were not seen.)
    pub(crate) fn show_dvd_features_prompt(&mut self, ui: &mut egui::Ui) {
        let Some(mut hide) = self.dvd_features_prompt else {
            return;
        };
        let answer = crate::widgets::dialog("dvd_features_prompt", tl!("Features Not Supported on DVD"))
            .button(tl!("OK"), DialogRole::Accept)
            .button(tl!("Cancel"), DialogRole::Cancel)
            .show(ui, |ui| {
                ui.set_width(WIDTH);
                ui.label(tl!(
                    "Some features of this project are not supported on DVD, so the DVD is built without them: a menu set as a Blu-ray pop-up menu becomes an ordinary menu, and no title opens it over itself."
                ));
                ui.add_space(crate::theme::GAP);
                let _ = ui.check(&mut hide, tl!("Don't show again"));
            });
        match answer {
            crate::widgets::DialogAnswer::Open => self.dvd_features_prompt = Some(hide),
            crate::widgets::DialogAnswer::Picked(0) => {
                self.dvd_features_prompt = None;
                if hide && let Err(error) = crate::workspace::save_hide_dvd_features_warning(true) {
                    self.status = error;
                }
                self.check_room();
            }
            _ => self.dvd_features_prompt = None,
        }
    }

    /// The build begins, unless a drive has too little room for it, which a dialog says first.
    fn check_room(&mut self) {
        let short = short_of_room(
            &self.build_writes(),
            disccraft_platform::disk_room::same_drive,
            disccraft_platform::disk_room::free_bytes,
        );
        match short {
            Some(short) => self.room_prompt = Some(short),
            None => self.start_build(),
        }
    }

    /// The dialog of [`Self::begin_build`]: the estimate may be above what the disc takes, so the build can go on.
    pub(crate) fn show_room_prompt(&mut self, ui: &mut egui::Ui) {
        let Some(short) = &self.room_prompt else {
            return;
        };
        let words = tlf!(
            "The build needs about {needed}, and there is {free} free where it writes ({folder}). It would stop when the drive is full.",
            needed = format_bytes(short.needed),
            free = format_bytes(short.free),
            folder = short.folder.display()
        );
        let answer = crate::widgets::dialog("room_prompt", tl!("Not Enough Free Space"))
            .button(tl!("Cancel"), DialogRole::Cancel)
            .button(tl!("Ignore and Continue"), DialogRole::Alternate)
            .show(ui, |ui| {
                ui.set_width(WIDTH);
                ui.label(words.as_str());
            });
        match answer {
            crate::widgets::DialogAnswer::Open => {}
            crate::widgets::DialogAnswer::Picked(1) => {
                self.room_prompt = None;
                self.start_build();
            }
            _ => self.room_prompt = None,
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use crate::i18n::Language;
    use crate::ui_test::Window;

    /// M6.1064: a build larger than the room there is asks first, and begins only when told to go on.
    #[test]
    fn a_build_without_room_asks_first() {
        let dir = disccraft_test_support::TempDir::new("no-room").unwrap();
        let path = dir.join("film.m2v");
        crate::evening_tests::video(&path, 2);
        let mut window = Window::new();
        window.app.language = Language::En;
        let _ = crate::evening_tests::film(&mut window, &path, 0);
        window.app.build_path = dir.join("Out").to_string_lossy().into_owned();
        window.app.usage.as_mut().unwrap().estimated_bytes = 1 << 60;
        window.app.begin_build();
        let _ = window.settle();
        assert!(!window.app.build_job.is_running());
        assert!(window.shows("Not Enough Free Space"), "{:?}", window.shown);
        let _ = window.click("Cancel");
        let _ = window.settle();
        assert_eq!(window.app.room_prompt, None);
        assert!(!window.app.build_job.is_running());

        window.app.usage.as_mut().unwrap().estimated_bytes = 1;
        window.app.begin_build();
        assert_eq!(window.app.room_prompt, None);
        assert!(window.app.build_job.is_running(), "{}", window.app.status);
        while window.app.build_job.is_running() {
            let _ = window.pass(Vec::new());
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    /// M6.1304: as Encore's, a DVD build of a project with a pop-up menu first says the DVD is built without it; Cancel
    /// builds nothing, OK builds, and with Don't show again ticked it is not said again until Preferences ▸ General ▸
    /// Reset Warning Dialogs. A Blu-ray, and a DVD without pop-up menus, are not asked.
    #[test]
    fn a_dvd_with_a_popup_menu_says_so_first() {
        let dir = disccraft_test_support::TempDir::new("dvd-popup").unwrap();
        let path = dir.join("film.m2v");
        crate::evening_tests::video(&path, 2);
        let mut window = Window::new();
        window.app.language = Language::En;
        let (_, timeline) = crate::evening_tests::film(&mut window, &path, 0);
        window.app.build_path = dir.join("Out").to_string_lossy().into_owned();
        window.app.usage.as_mut().unwrap().estimated_bytes = 1;
        let made = window.run("menu.create", serde_json::json!({ "name": "Scenes" }));
        let menu = made
            .get("menu")
            .and_then(serde_json::Value::as_u64)
            .unwrap();
        let _ = window.run(
            "menu.addButton",
            serde_json::json!({
                "menu": menu,
                "label": "Play",
                "target": { "timeline": timeline.0, "chapter": 0 },
            }),
        );
        let _ = window.run(
            "menu.setPopup",
            serde_json::json!({ "menu": menu, "on": true }),
        );
        assert!(!crate::workspace::load_hide_dvd_features_warning());

        window.app.begin_build();
        let _ = window.settle();
        assert!(
            window.shows("Features Not Supported on DVD"),
            "{:?}",
            window.shown
        );
        assert!(!window.app.build_job.is_running());
        let _ = window.click("Cancel");
        let _ = window.settle();
        assert_eq!(window.app.dvd_features_prompt, None);
        assert!(!window.app.build_job.is_running());

        window.app.begin_build();
        let _ = window.settle();
        let _ = window.click("Don't show again");
        let _ = window.settle();
        assert_eq!(window.app.dvd_features_prompt, Some(true));
        let _ = window.click("OK");
        assert_eq!(window.app.dvd_features_prompt, None);
        assert!(window.app.build_job.is_running(), "{}", window.app.status);
        assert!(crate::workspace::load_hide_dvd_features_warning());
        while window.app.build_job.is_running() {
            let _ = window.pass(Vec::new());
            std::thread::sleep(std::time::Duration::from_millis(20));
        }

        // Reset Warning Dialogs: it is said again.
        crate::workspace::save_hide_dvd_features_warning(false).unwrap();
        window.app.begin_build();
        assert_eq!(window.app.dvd_features_prompt, Some(false));
        window.app.dvd_features_prompt = None;
        // Not on a Blu-ray, nor without the pop-up menu.
        window.app.session.project.settings.kind = disccraft_project::DiscKind::BluRay;
        assert!(window.app.session.project.popups_a_dvd_lacks().is_empty());
        window.app.session.project.settings.kind = disccraft_project::DiscKind::Dvd;
        let _ = window.run(
            "menu.setPopup",
            serde_json::json!({ "menu": menu, "on": false }),
        );
        assert!(window.app.session.project.popups_a_dvd_lacks().is_empty());
    }
}
