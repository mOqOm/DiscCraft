//! Two of Encore's smaller panels (seen in Encore CS6 on 2026-11-18, docs/encore-behavior.md 10):
//!
//! - **Progress** (Window ▸ Progress, F10): a "Transcode" group (a progress bar, what is being transcoded, the
//!   list of what is still to transcode, and Stop) and a "Media" group (a progress bar for the media being read).
//! - **Character** (Window ▸ Character, F3): the font and character formatting of the text or the button
//!   selected in the Menu Viewer. The same rows are in the text's and the button's property sheets.

use crate::app::DiscCraftApp;
use crate::i18n::{tl, tlf};
use crate::widgets::CraftTips as _;
use crate::widgets::CraftWidgets as _;

use egui::Ui;

impl DiscCraftApp {
    /// The Progress panel.
    pub(crate) fn progress_panel(&mut self, ui: &mut Ui) {
        // What runs: a build, or Transcode Now.
        let running = if self.build_job.is_running() {
            let (step, fraction) = self.build_step();
            Some((step, fraction, self.build_job.elapsed_seconds()))
        } else if self.transcode_job.is_running() {
            let (step, fraction) = match self.transcode_job.current_progress() {
                Some((step, fraction)) => (tlf!("Transcoding {name}", name = step), fraction),
                None => (tl!("Preparing…").to_owned(), 0.0),
            };
            Some((step, fraction, self.transcode_job.elapsed_seconds()))
        } else {
            None
        };
        // M6.497: a bar for each transcode that runs (they run side by side), not only the last one heard.
        let steps = if self.build_job.is_running() {
            self.build_steps()
        } else if self.transcode_job.is_running() {
            self.transcode_steps()
        } else {
            Vec::new()
        };
        crate::theme::group_box(ui, "progress_transcode", tl!("Transcode"), |ui| {
            match &running {
                None => {
                    let _ = ui.progress(Some(0.0));
                    ui.label(tl!("Nothing is being transcoded"));
                }
                Some((_, _, seconds)) => {
                    crate::build_panel::step_bars(ui, &steps);
                    ui.weak(crate::build_panel::elapsed_text(*seconds));
                }
            }
            // Encore's list of the transcodes: what the job still has to transcode (M6.340).
            let waiting = self.transcode_list(running.is_some());
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.set_min_height(72.0);
                ui.set_width(ui.available_width());
                egui::ScrollArea::vertical()
                    .id_salt("progress_transcode_list")
                    .max_height(110.0)
                    .show(ui, |ui| {
                        for name in &waiting {
                            ui.label(name.as_str());
                        }
                    });
            });
            // Encore's Stop: the transcodes give up at their next picture.
            if ui
                .add_enabled(running.is_some(), crate::widgets::button(tl!("Stop")))
                .tip(tl!(
                    "Stops the transcodes of the build or of Transcode Now; what is already transcoded is kept"
                ))
                .clicked()
            {
                disccraft_build::request_stop();
                self.status = tl!("Stopping…").to_owned();
            }
        });
        ui.add_space(crate::theme::GAP);
        // The media files being opened in the background (their length, size and first picture).
        let opening: Vec<String> = self
            .run_query_quiet("asset.pending", serde_json::json!({}))
            .and_then(|value| {
                let ids = value.get("opening")?.as_array()?.clone();
                Some(
                    ids.iter()
                        .filter_map(serde_json::Value::as_u64)
                        .filter_map(|id| {
                            self.session
                                .project
                                .assets
                                .get(&disccraft_project::AssetId(id))
                                .map(|asset| asset.name.clone())
                        })
                        .collect(),
                )
            })
            .unwrap_or_default();
        crate::theme::group_box(ui, "progress_media", tl!("Media"), |ui| {
            // Reading has no known extent: a moving bar.
            let _ = ui.progress(opening.is_empty().then_some(0.0));
            if opening.is_empty() {
                ui.label(tl!("No media is being read"));
            } else {
                ui.label(tlf!("Reading {n} media files", n = opening.len()));
                for name in opening.iter().take(8) {
                    ui.weak(name);
                }
            }
        });
        if running.is_some() || !opening.is_empty() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(250));
        }
    }

    /// The names of the assets the running job still has to transcode; the transcode status is looked at again
    /// every two seconds while it runs. Nothing when no job runs.
    fn transcode_list(&mut self, running: bool) -> Vec<String> {
        if !running {
            self.transcode_queue.clear();
            self.transcode_queue_checked = None;
            return Vec::new();
        }
        let due = self
            .transcode_queue_checked
            .is_none_or(|checked| checked.elapsed() >= std::time::Duration::from_secs(2));
        if due {
            self.transcode_dirty = true;
            self.transcode_queue_checked = Some(std::time::Instant::now());
        }
        self.transcode_queue
            .iter()
            .filter(|id| {
                self.transcode.get(id) == Some(&crate::project_panel::TranscodeState::Untranscoded)
            })
            .filter_map(|id| {
                self.session
                    .project
                    .assets
                    .get(&disccraft_project::AssetId(*id))
                    .map(|asset| {
                        crate::project_panel::name_with_extension(&asset.name, &asset.path)
                    })
            })
            .collect()
    }

    /// The Character panel: the character rows of the text, or of the one button, selected in the menu shown in
    /// the Menu Viewer; with nothing selected, those of the next text typed (Encore's defaults).
    pub(crate) fn character_panel(&mut self, ui: &mut Ui) {
        crate::properties::begin_sheet(ui);
        let Some(menu) = self.viewer_menu() else {
            self.next_text_rows(ui);
            return;
        };
        if let Some(index) = self.selected_menu_text(menu) {
            self.text_character_rows(ui, menu, index);
            return;
        }
        let button = match self.selected_buttons.as_slice() {
            [index] if self.selection == crate::app::Selection::Menu(menu) => Some(*index),
            _ => None,
        };
        let found = button.and_then(|index| {
            let button = self.session.project.menu(menu)?.buttons.get(index)?.clone();
            Some((index, button))
        });
        match found {
            Some((index, button)) => self.button_character_rows(ui, menu, index, &button),
            None => self.next_text_rows(ui),
        }
    }

    /// Whether the Character panel shows Tsume, Mojikumi and Kinsoku (M6.1318: Encore's Show Asian Text Options, on
    /// in the Japanese interface until chosen).
    pub(crate) fn asian_text_shown(&self) -> bool {
        self.asian_text_options
            .unwrap_or(self.language == crate::i18n::Language::Ja)
    }

    /// M6.1318: the Character panel's own items of its panel menu, as Encore's: Show Asian Text Options (a check), the
    /// kinsoku methods (the one in use checked) and Burasagari (a check), each group after a separator. A method or
    /// Burasagari goes to what the panel shows (the text, its selected characters, the button, or the next text).
    /// Encore's Rotate Character, Tate-Chuu-Yoko and the leading kinds are not in DiscCraft.
    pub(crate) fn character_panel_menu(&mut self, ui: &mut Ui) {
        use crate::widgets::CraftMenuRows as _;
        let shown = self.asian_text_shown();
        if ui
            .menu_check(shown, tl!("Show Asian Text Options"))
            .clicked()
        {
            self.asian_text_options = Some(!shown);
        }
        ui.divider();
        let format = self.character_format.unwrap_or_default();
        use disccraft_project::TextKinsokuMethod;
        for (method, label) in [
            (TextKinsokuMethod::PushInFirst, tl!("Push In First")),
            (TextKinsokuMethod::PushOutFirst, tl!("Push Out First")),
            (TextKinsokuMethod::PushOutOnly, tl!("Push Out Only")),
        ] {
            if ui
                .menu_check(format.kinsoku_method == method, label)
                .tip(tl!(
                    "How a character that may not start a line is kept off it: taken into the line above, or the character before it taken down"
                ))
                .clicked()
            {
                self.character_change = Some(serde_json::json!({ "kinsokuMethod": method.as_str() }));
            }
        }
        ui.divider();
        if ui
            .menu_check(format.hanging_punctuation, tl!("Burasagari"))
            .tip(tl!(
                "A full-width comma or full stop that does not fit hangs past the end of the line"
            ))
            .clicked()
        {
            self.character_change =
                Some(serde_json::json!({ "hangingPunctuation": !format.hanging_punctuation }));
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use crate::app::DiscCraftApp;
    use crate::project_panel::TranscodeState;

    /// M6.1318: the Character panel's menu, as Encore's: Show Asian Text Options shows Tsume, Mojikumi and Kinsoku (on
    /// at first in Japanese, off in English), a kinsoku method and Burasagari chosen there go to the text the panel
    /// shows, and the panel no longer has their rows.
    #[test]
    fn the_character_menu_has_the_asian_options() {
        use crate::i18n::Language;
        use disccraft_project::{MenuId, TextKinsokuMethod};
        let mut window = crate::ui_test::Window::new();
        let made = window.run("menu.create", serde_json::json!({ "name": "Words" }));
        let menu = MenuId(made["menu"].as_u64().unwrap());
        let _ = window.run(
            "menu.addText",
            serde_json::json!({ "menu": menu.0, "text": "テキスト", "x": 100, "y": 100 }),
        );
        window.app.select_menu_text(menu, 0);
        window.app.show_panel(crate::workspace::Panel::Character);
        let _ = window.settle();
        window.app.language = Language::Ja;
        let _ = window.settle();
        assert!(window.app.asian_text_shown(), "on in Japanese");
        assert!(
            window.shows(Language::Ja.tr("Tsume:")),
            "{:?}",
            window.shown
        );
        window.app.language = Language::En;
        let _ = window.settle();
        assert!(!window.app.asian_text_shown(), "off in English");
        assert!(!window.shows("Tsume:"));
        window.app.asian_text_options = Some(true);
        let _ = window.settle();
        assert!(window.shows("Tsume:"));
        assert!(!window.shows("Kinsoku method:") && !window.shows("Hanging punctuation"));
        // A method and Burasagari from the menu go to the text.
        window.app.character_change =
            Some(serde_json::json!({ "kinsokuMethod": TextKinsokuMethod::PushOutOnly.as_str() }));
        let _ = window.settle();
        window.app.character_change = Some(serde_json::json!({ "hangingPunctuation": true }));
        let _ = window.settle();
        let format = window.app.session.project.menu(menu).unwrap().texts[0].format;
        assert_eq!(format.kinsoku_method, TextKinsokuMethod::PushOutOnly);
        assert!(format.hanging_punctuation);
        assert_eq!(window.app.character_format, Some(format));
        assert!(window.app.character_change.is_none());
    }

    /// M6.340: the Progress panel lists what the running job still has to transcode, asks for the status again now
    /// and then, and forgets the list when nothing runs.
    #[test]
    fn the_progress_list_is_what_is_left_to_transcode() -> Result<(), Box<dyn std::error::Error>> {
        let mut app = DiscCraftApp::new(&egui::Context::default());
        let first = app
            .session
            .project
            .add_asset(std::path::Path::new("first.mp4"))?;
        let second = app
            .session
            .project
            .add_asset(std::path::Path::new("second.mp4"))?;
        app.transcode.insert(first.0, TranscodeState::Untranscoded);
        app.transcode.insert(second.0, TranscodeState::Transcoded);
        app.transcode_queue = vec![first.0, second.0];
        app.transcode_dirty = false;
        assert_eq!(app.transcode_list(true), vec!["first.mp4".to_owned()]);
        assert!(app.transcode_dirty, "the status is looked at again");
        app.transcode.insert(first.0, TranscodeState::Transcoded);
        assert!(app.transcode_list(true).is_empty());
        assert!(app.transcode_list(false).is_empty());
        assert!(app.transcode_queue.is_empty());
        Ok(())
    }
}
