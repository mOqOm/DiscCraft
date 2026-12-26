//! M6.1504: a save over the project's file that another program saved after this window opened it (or last saved it):
//! another DiscCraft with the same project, a sync tool, a copy. The window asks first (Save As…, the default; Replace
//! File; Cancel). The last save replaced the other's without a word, and its changes were lost.
//!
//! Not asked: when the file's bytes are as they were (its time alone moved, as a NAS or a sync tool leaves one), when the
//! file is gone (it is saved anew), for the autosave (a copy elsewhere), nor for Save As to another file (the system's
//! Save dialog asks whether to replace that one).

use crate::DiscCraftApp;
use crate::confirm::PendingAction;
use crate::file_dialogs::{Then, ask};
use crate::i18n::{tl, tlf};
use craft_dialogs::FileDialog;
use craft_ui::sections::DialogRole;
use std::path::PathBuf;

/// A save waiting on the question.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct OutsidePrompt {
    /// The project's file it saves to.
    pub(crate) target: PathBuf,
    /// What waits for the save: a close or an exit, another project opened, a build (M6.1506). A Cancel stops it too.
    pub(crate) after: Option<PendingAction>,
}

impl DiscCraftApp {
    /// Whether a save to `target` waits on the question (another program saved the project's file since): then it is
    /// asked, and `after` waits with it.
    pub(crate) fn asks_before_saving_over(
        &mut self,
        target: &std::path::Path,
        after: &mut Option<PendingAction>,
    ) -> bool {
        if self.session.outside_change(target).is_none() {
            return false;
        }
        self.outside_prompt = Some(OutsidePrompt {
            target: target.to_path_buf(),
            after: after.take(),
        });
        true
    }

    /// The question (only while a save waits on it).
    pub(crate) fn show_outside_prompt(&mut self, ui: &mut egui::Ui) {
        let Some(prompt) = &self.outside_prompt else {
            return;
        };
        let name = prompt.target.file_name().map_or_else(
            || prompt.target.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        );
        // The safe answer is the default: Enter keeps both.
        let answer = crate::widgets::dialog("saved_outside", "DiscCraft")
            .button(tl!("Save As…"), DialogRole::Accept)
            .button(tl!("Replace File"), DialogRole::Destructive)
            .button(tl!("Cancel"), DialogRole::Cancel)
            .show(ui, |ui| {
                ui.set_width(420.0);
                ui.label(tlf!(
                    "Another program saved {name} after DiscCraft opened it.",
                    name = name
                ));
                ui.label(tl!(
                    "Replace File puts the project in this window over that save, and its changes are lost. Save As… keeps both."
                ));
            });
        let choice = match answer {
            crate::widgets::DialogAnswer::Open => return,
            crate::widgets::DialogAnswer::Picked(0) => Some(true),
            crate::widgets::DialogAnswer::Picked(1) => Some(false),
            crate::widgets::DialogAnswer::Picked(_) | crate::widgets::DialogAnswer::Closed => None,
        };
        let Some(OutsidePrompt { target, after }) = self.outside_prompt.take() else {
            return;
        };
        match choice {
            // Save As…: where the Save dialog says, then what waited.
            Some(true) => ask(
                FileDialog::save().filter(tl!("DiscCraft project"), &["dcproj"]),
                Then::SaveProject {
                    save_as: true,
                    after,
                },
            ),
            Some(false) => {
                self.session.take_file_as_it_is();
                let ctx = ui.ctx().clone();
                self.save_project_to(&ctx, &target, false, after);
            }
            // Nothing is saved, and what waited does not happen (a close or exit stops).
            None => self.status = tl!("Save canceled").to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use crate::confirm::PendingAction;
    use crate::i18n::{tl, tlf};
    use crate::ui_test::Window;
    use craft_dialogs::{Answer, Request};
    use disccraft_test_support::TempDir;
    use serde_json::json;
    use std::path::Path;

    /// The project at `path` saved by another program: another DiscCraft's session with a timeline of its own.
    fn saved_by_another(path: &Path) {
        let mut other = disccraft_engine::Session::open(path).unwrap();
        let _ = other
            .execute("timeline.create", &json!({ "name": "Another's" }))
            .unwrap();
        let _ = other.save(None).unwrap();
    }

    /// The names of the timelines of the project file at `path`.
    fn timelines_in(path: &Path) -> Vec<String> {
        let project = disccraft_project::load(path).unwrap();
        let mut names: Vec<String> = project.timelines.values().map(|t| t.name.clone()).collect();
        names.sort();
        names
    }

    /// Whether the window asks about `path`.
    fn asks(window: &mut Window, path: &Path) -> bool {
        let _ = window.settle();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        window.shows(&tlf!(
            "Another program saved {name} after DiscCraft opened it.",
            name = name
        ))
    }

    /// M6.1504: File ▸ Save over another program's save of the project's file asks first, and writes nothing until it
    /// is answered: Cancel keeps the other's save and the window's changes; Replace File saves over it; Save As… (the
    /// default) saves where the Save dialog says and leaves the other's. A file whose time alone moved, one that is
    /// gone, and one saved over by this window itself are saved without a word. (Before, every save replaced the
    /// other's.)
    #[test]
    fn a_save_over_another_programs_save_asks_first() {
        let dir = TempDir::new("saved-outside").unwrap();
        let path = dir.join("Project.dcproj");
        let mut window = Window::new();
        let _ = window.run("file.saveAs", json!({ "path": &path }));
        let _ = window.run("timeline.create", json!({ "name": "Mine" }));
        saved_by_another(&path);

        // Cancel: nothing is written, the changes stay.
        window.app.save_project(false);
        assert!(asks(&mut window, &path), "{:?}", window.shown);
        assert_eq!(timelines_in(&path), ["Another's"]);
        let _ = window.click(tl!("Cancel"));
        assert!(!asks(&mut window, &path));
        assert!(window.app.session.dirty);
        assert_eq!(timelines_in(&path), ["Another's"]);
        assert_eq!(window.app.status, tl!("Save canceled"));

        // Save As… (Enter): where the Save dialog says; the other's save stays.
        let elsewhere = dir.join("Mine.dcproj");
        let chosen = elsewhere.clone();
        window.answer_dialogs(move |_request: &Request| Answer::Saved {
            path: chosen.clone(),
            filter: None,
        });
        window.app.save_project(false);
        assert!(asks(&mut window, &path));
        let _ = window.press(egui::Key::Enter, egui::Modifiers::NONE);
        assert!(!asks(&mut window, &path));
        assert_eq!(
            window.app.session.path.as_deref(),
            Some(elsewhere.as_path())
        );
        assert!(!window.app.session.dirty);
        assert_eq!(timelines_in(&elsewhere), ["Mine"]);
        assert_eq!(timelines_in(&path), ["Another's"]);

        // Replace File: over it.
        let _ = window.run("file.open", json!({ "path": &path }));
        let _ = window.run("timeline.create", json!({ "name": "Mine" }));
        saved_by_another(&path);
        window.app.save_project(false);
        assert!(asks(&mut window, &path));
        let _ = window.click(tl!("Replace File"));
        assert!(!asks(&mut window, &path));
        assert!(!window.app.session.dirty, "{}", window.app.status);
        assert_eq!(timelines_in(&path), ["Another's", "Mine"]);

        // Its own save, a time alone that moved, and a file that went: no question.
        let _ = window.run("timeline.create", json!({ "name": "Third" }));
        window.app.save_project(false);
        assert!(!asks(&mut window, &path));
        let _ = window.run("timeline.create", json!({ "name": "Fourth" }));
        let later = std::fs::metadata(&path).unwrap().modified().unwrap()
            + std::time::Duration::from_secs(60);
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(later)
            .unwrap();
        window.app.save_project(false);
        assert!(!asks(&mut window, &path));
        assert!(!window.app.session.dirty);
        let _ = window.run("timeline.create", json!({ "name": "Fifth" }));
        std::fs::remove_file(&path).unwrap();
        window.app.save_project(false);
        assert!(!asks(&mut window, &path));
        assert!(!window.app.session.dirty);
        assert_eq!(timelines_in(&path).len(), 5);
    }

    /// M6.1504: the Yes of "Save changes?" before an exit or another project asks too: Cancel stops the exit (and the
    /// project stays); Replace File saves and then exits. Save As to the project's own file asks as Save does.
    #[test]
    fn an_exit_that_waits_on_the_question_stops_with_cancel() {
        let dir = TempDir::new("saved-outside-exit").unwrap();
        let path = dir.join("Project.dcproj");
        let mut window = Window::new();
        let _ = window.run("file.saveAs", json!({ "path": &path }));
        let _ = window.run("timeline.create", json!({ "name": "Mine" }));
        saved_by_another(&path);
        let ctx = window.ctx.clone();

        window.app.confirm_or_run(&ctx, PendingAction::Exit);
        let _ = window.settle();
        let _ = window.click(tl!("Yes"));
        assert!(asks(&mut window, &path), "{:?}", window.shown);
        let _ = window.click(tl!("Cancel"));
        assert!(!asks(&mut window, &path));
        assert!(!window.app.allow_close);
        assert!(window.app.session.dirty);
        assert_eq!(timelines_in(&path), ["Another's"]);

        // Another project opened: Cancel leaves this one open.
        let other = dir.join("Other.dcproj");
        let _ = disccraft_engine::Session::new().save(Some(&other)).unwrap();
        window
            .app
            .confirm_or_run(&ctx, PendingAction::OpenRecent(other.clone()));
        let _ = window.settle();
        let _ = window.click(tl!("Yes"));
        assert!(asks(&mut window, &path));
        let _ = window.click(tl!("Cancel"));
        assert_eq!(window.app.session.path.as_deref(), Some(path.as_path()));

        // Save As… to the project's own file asks as Save does.
        let own = path.clone();
        window.answer_dialogs(move |_request: &Request| Answer::Saved {
            path: own.clone(),
            filter: None,
        });
        window.app.save_project(true);
        assert!(asks(&mut window, &path));
        let _ = window.click(tl!("Cancel"));
        assert_eq!(timelines_in(&path), ["Another's"]);

        window.app.confirm_or_run(&ctx, PendingAction::Exit);
        let _ = window.settle();
        let _ = window.click(tl!("Yes"));
        assert!(asks(&mut window, &path));
        let _ = window.click(tl!("Replace File"));
        assert!(window.app.allow_close, "{}", window.app.status);
        assert_eq!(timelines_in(&path), ["Mine"]);
    }

    /// Whether a build began: it runs, or it has ended.
    fn began(window: &Window) -> bool {
        window.app.build_job.is_running() || window.app.build_job.result.is_some()
    }

    /// Passes until the build (and the disc written from it) has ended, then OK in what it says; the next build is
    /// told from it.
    fn built(window: &mut Window) {
        let started = std::time::Instant::now();
        while window.app.job_running() || window.app.disc.is_busy() {
            assert!(started.elapsed() < disccraft_test_support::LONGEST_WAIT);
            let _ = window.pass(Vec::new());
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let _ = window.settle();
        let _ = window.click(tl!("OK"));
        window.app.build_job = crate::build_panel::BuildJob::default();
    }

    /// M6.1506: the save a build begins with asks too, and the build begins once the project is saved: over the file
    /// (Replace File) or elsewhere (Save As…), for a folder and for the disc in the recorder. Cancel builds nothing.
    /// (Before, no build began after the answer: Build had to be chosen again.)
    #[test]
    fn a_build_that_waits_on_the_question_begins_once_saved() {
        let dir = TempDir::new("saved-outside-build").unwrap();
        let path = dir.join("Project.dcproj");
        let mut window = Window::new();
        let _ = window.run("file.saveAs", json!({ "path": &path }));
        let _ = window.run("timeline.create", json!({ "name": "Mine" }));
        saved_by_another(&path);
        window.app.build_output = disccraft_build::OutputKind::Folder;
        window.app.build_path = dir.join("Out").display().to_string();

        window.app.start_build();
        assert!(asks(&mut window, &path), "{:?}", window.shown);
        assert!(!began(&window));
        let _ = window.click(tl!("Cancel"));
        assert!(!asks(&mut window, &path));
        assert!(!began(&window));
        assert_eq!(timelines_in(&path), ["Another's"]);

        window.app.start_build();
        assert!(asks(&mut window, &path));
        let _ = window.click(tl!("Replace File"));
        assert!(began(&window), "{}", window.app.status);
        assert_eq!(timelines_in(&path), ["Mine"]);
        built(&mut window);

        // The disc in the recorder: Save As… (Enter), then the build of its image beside the project saved.
        window.app.disc.drives = std::sync::Arc::new(crate::disc_writer_tests::MadeUp::default());
        window.app.refresh_recorders();
        window.app.disc.chosen = true;
        let _ = window.run("timeline.create", json!({ "name": "Second" }));
        saved_by_another(&path);
        let elsewhere = dir.join("Mine.dcproj");
        let chosen = elsewhere.clone();
        window.answer_dialogs(move |_request: &Request| Answer::Saved {
            path: chosen.clone(),
            filter: None,
        });
        window.app.start_build();
        assert!(asks(&mut window, &path));
        assert!(!began(&window) && !window.app.disc.building);
        let _ = window.press(egui::Key::Enter, egui::Modifiers::NONE);
        assert!(began(&window), "{}", window.app.status);
        assert_eq!(
            window.app.session.path.as_deref(),
            Some(elsewhere.as_path())
        );
        assert_eq!(
            window.app.build_job.output_kind,
            Some(disccraft_build::OutputKind::Iso)
        );
        let image = window.app.disc_image_path();
        assert!(
            image.starts_with(dir.path())
                && image
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("Mine"),
            "{image:?}"
        );
        built(&mut window);
        let second = "Second".to_owned();
        assert!(timelines_in(&elsewhere).contains(&second));
        assert!(!timelines_in(&path).contains(&second));
    }
}
