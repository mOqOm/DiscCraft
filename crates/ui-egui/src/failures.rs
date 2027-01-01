//! M6.966: a project that could not be opened or saved says so in a dialog, with the file and why, until OK, and in the
//! status bar. From File ▸ Open and the command line nothing said it at all, and the status bar's line, which the recent
//! projects and a failed save had, is out of sight under the start screen or replaced by the next thing done.

use crate::app::DiscCraftApp;
use crate::build_failure::SystemError;
use crate::i18n::{tl, tlf};

use craft_ui::sections::DialogRole;
use disccraft_project::ProjectError;
use std::path::{Path, PathBuf};

/// The dialog's width.
const WIDTH: f32 = 480.0;
/// The most of it an error takes before it scrolls.
const REASON_HEIGHT: f32 = 160.0;

/// What the dialog says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ProjectFailure {
    title: String,
    path: PathBuf,
    reason: String,
    /// What the user can do now.
    advice: Option<String>,
}

/// Why the project at `path` could not be opened, for the user; `error` is the engine's word for it.
fn why_not_opened(path: &Path, error: &str) -> String {
    match disccraft_project::load(path) {
        Err(ProjectError::Io { .. }) if !path.exists() => tl!(
            "The file is not there. It was moved, renamed or deleted, or its drive is not connected."
        )
        .to_owned(),
        // M6.1212: with the version that saved it, when the file says so.
        Err(ProjectError::UnsupportedVersion {
            saved_by: Some(saved_by),
            ..
        }) => tlf!(
            "The project was saved by DiscCraft {version}, which is newer than this one. Update DiscCraft to open it.",
            version = saved_by
        ),
        Err(ProjectError::UnsupportedVersion { saved_by: None, .. }) => {
            tl!("The project was saved by a newer DiscCraft. Update DiscCraft to open it.")
                .to_owned()
        }
        Err(ProjectError::WrongFormat(_) | ProjectError::Json(_)) => tlf!(
            "The file is not a DiscCraft project, or it is damaged ({error}).",
            error = error
        ),
        // M6.1502: opened again to leave the changes (the saved version), it may be held by another program.
        _ if SystemError::of(error) == Some(SystemError::InUse) => tl!(
            "Another program has the file open and does not let it be read. Close it there and open the project again."
        )
        .to_owned(),
        _ => error.to_owned(),
    }
}

/// M6.1502: why the project could not be saved to `path`, and what the user can do then, for the user; `error` is the
/// engine's word for it (the system's, which named the file and not what was wrong with it: a read-only file and a
/// folder that may not be written were both "access denied"). Told from what is at `path` now, then by the system's
/// error. M6.1597: a drive that did not answer, or whose connection was lost, by the system's error before the look at
/// its folder, which cannot be seen then either (the system's words were said, or that the folder is not there).
fn why_not_saved(path: &Path, error: &str) -> (String, String) {
    let save_as = tl!(
        "The changes are still in the window. File ▸ Save As… saves them under another name or in another folder."
    );
    let found = std::fs::metadata(path);
    let folder_gone = path
        .parent()
        .is_some_and(|folder| !folder.as_os_str().is_empty() && !folder.is_dir());
    let (reason, advice) = match found {
        Ok(found) if found.is_dir() => (tl!("A folder has the project's file name."), save_as),
        Ok(found) if found.permissions().readonly() => (
            tl!("The file is read-only."),
            tl!(
                "The changes are still in the window. Clear the file's read-only setting and save again; File ▸ Save As… saves them under another name."
            ),
        ),
        _ if SystemError::of(error) == Some(SystemError::Network) => (
            tl!("The drive did not answer, or the connection to it was lost."),
            tl!(
                "The changes are still in the window. Connect the drive and save again; File ▸ Save As… saves them on another drive."
            ),
        ),
        _ if folder_gone => (
            tl!(
                "The folder is not there. It was moved, renamed or deleted, or its drive is not connected."
            ),
            tl!(
                "The changes are still in the window. Connect the drive and save again; File ▸ Save As… saves them in another folder."
            ),
        ),
        _ => match SystemError::of(error) {
            Some(SystemError::InUse) => (
                tl!("Another program has the file open and does not let it be replaced."),
                tl!(
                    "The changes are still in the window. Close the file in that program and save again; File ▸ Save As… saves them under another name."
                ),
            ),
            Some(SystemError::Denied) => (
                tl!("DiscCraft may not write the file or in its folder."),
                save_as,
            ),
            Some(SystemError::Full) => (
                tl!("The drive is full."),
                tl!(
                    "The changes are still in the window. Make room on the drive and save again; File ▸ Save As… saves them on another drive."
                ),
            ),
            _ => return (error.to_owned(), save_as.to_owned()),
        },
    };
    (reason.to_owned(), advice.to_owned())
}

impl DiscCraftApp {
    /// Opens the project at `path` (File ▸ Open, a recent or dropped one, the command line's, a later launch's); when
    /// it cannot be opened, the open project stays and a dialog says why.
    pub fn open_or_tell(&mut self, path: &Path) {
        let Err(error) = self.open_path(path) else {
            return;
        };
        let reason = why_not_opened(path, &error);
        self.status = tlf!(
            "Could not open {path}: {reason}",
            path = path.display(),
            reason = reason
        );
        self.project_failure = Some(ProjectFailure {
            title: tl!("Project Not Opened").to_owned(),
            path: path.to_path_buf(),
            reason,
            advice: None,
        });
    }

    /// Says that the project could not be saved to `path`.
    pub(crate) fn tell_not_saved(&mut self, path: &Path, error: &str) {
        let (reason, advice) = why_not_saved(path, error);
        self.status = tlf!(
            "Could not save {path}: {reason}",
            path = path.display(),
            reason = reason
        );
        self.project_failure = Some(ProjectFailure {
            title: tl!("Project Not Saved").to_owned(),
            path: path.to_path_buf(),
            reason,
            advice: Some(advice),
        });
    }

    /// M6.968: says which of the files made for the project before it had a file could not be put beside it at the save
    /// to `path`.
    pub(crate) fn tell_left_behind(&mut self, path: &Path) {
        let names: Vec<String> = self
            .session
            .left_behind()
            .iter()
            .filter_map(|file| file.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .collect();
        if names.is_empty() {
            return;
        }
        self.project_failure = Some(ProjectFailure {
            title: tl!("Files Not Beside the Project").to_owned(),
            path: path.to_path_buf(),
            reason: tlf!(
                "The project is saved, but files made for it could not be put beside it. They are still in the temporary folder, which the system may empty: {names}",
                names = names.join(", ")
            ),
            advice: Some(
                tl!("Make room on the drive, or allow writing in the project's folder, and save again.")
                    .to_owned(),
            ),
        });
    }

    /// The dialog, until OK; after the build or the disc writing that may run meanwhile, and after what that says when it
    /// failed (its own dialogs are over the window).
    pub(crate) fn show_project_failure(&mut self, ui: &mut egui::Ui) {
        if self.job_running() || self.build_failure.is_some() {
            return;
        }
        let Some(failure) = self.project_failure.clone() else {
            return;
        };
        let answer = crate::widgets::dialog("project_failure", failure.title.as_str())
            .button(tl!("OK"), DialogRole::Accept)
            .show(ui, |ui| {
                ui.set_width(WIDTH);
                ui.label(failure.path.display().to_string());
                ui.add_space(crate::theme::GAP);
                egui::ScrollArea::vertical()
                    .max_height(REASON_HEIGHT)
                    .show(ui, |ui| {
                        crate::theme::status_label(
                            ui,
                            crate::theme::Status::Error,
                            failure.reason.as_str(),
                        );
                    });
                if let Some(advice) = &failure.advice {
                    ui.add_space(crate::theme::GAP);
                    ui.label(advice.as_str());
                }
            });
        if answer.accepted().is_some() {
            self.project_failure = None;
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use crate::i18n::{tl, tlf};
    use crate::ui_test::Window;
    use craft_dialogs::{Answer, Request};
    use disccraft_test_support::TempDir;
    use serde_json::json;
    use std::path::Path;
    use std::sync::Arc;

    /// Whether the window says that `path` was not opened, and `reason`; then OK, and it is gone.
    fn told(window: &mut Window, path: &Path, reason: &str) {
        let _ = window.settle();
        for text in [tl!("Project Not Opened"), reason] {
            assert!(window.shows(text), "{text}: {:?}", window.shown);
        }
        assert_eq!(
            window.app.status,
            tlf!(
                "Could not open {path}: {reason}",
                path = path.display(),
                reason = reason
            )
        );
        let _ = window.click(tl!("OK"));
        assert!(!window.shows(tl!("Project Not Opened")));
        // The project that was open is still there.
        assert_eq!(window.app.session.project.timelines.len(), 1);
    }

    /// M6.968: a file taken out of a disc for a project not saved yet that cannot be put beside it is told at the save.
    #[test]
    fn a_file_left_in_the_temporary_folder_is_told() {
        let dir = TempDir::new("failures-left").unwrap();
        let mut window = Window::new();
        let folder = window.app.session.subtitle_folder();
        std::fs::create_dir_all(&folder).unwrap();
        let sound = folder.join("film.wav");
        std::fs::write(&sound, "sound").unwrap();
        window.run("asset.import", json!({ "path": &sound }));
        // A file stands where the folder would go.
        std::fs::write(dir.join("disc.subtitles"), "in the way").unwrap();
        let project = dir.join("disc.dcproj");
        let ctx = window.ctx.clone();
        window.app.save_project_to(&ctx, &project, false, None);
        let _ = window.settle();
        assert!(window.shows(tl!("Files Not Beside the Project")));
        assert!(
            window
                .shown
                .iter()
                .any(|(text, _)| text.contains("film.wav")),
            "{:?}",
            window.shown
        );
        let _ = window.click(tl!("OK"));
        std::fs::remove_file(dir.join("disc.subtitles")).unwrap();
        window.app.save_project_to(&ctx, &project, false, None);
        let _ = window.settle();
        assert!(!window.shows(tl!("Files Not Beside the Project")));
        assert!(dir.join("disc.subtitles/film.wav").is_file());
        let run = folder.parent().unwrap().to_path_buf();
        drop(window);
        // It was needed there for a while, so it was left: the test takes it away.
        std::fs::remove_dir_all(run).unwrap();
    }

    /// M6.966: a project that cannot be opened says why, whichever way it was opened, and the open project stays.
    #[test]
    fn a_project_that_cannot_be_opened_says_why() {
        let dir = TempDir::new("failures-open").unwrap();
        let newer = dir.join("Newer.dcproj");
        std::fs::write(
            &newer,
            json!({ "format": "disccraft-project", "version": 999, "project": {} }).to_string(),
        )
        .unwrap();
        let gone = dir.join("Gone.dcproj");
        let mut window = Window::new();
        let _ = window.run("timeline.create", json!({ "name": "Kept" }));
        window.app.session.dirty = false;

        // File ▸ Open Project….
        let chosen = newer.clone();
        window.answer_dialogs(move |_request: &Request| Answer::Paths(vec![chosen.clone()]));
        window.app.open_project();
        let _ = window.settle();
        told(
            &mut window,
            &newer,
            tl!("The project was saved by a newer DiscCraft. Update DiscCraft to open it."),
        );
        // A recent one, as a later launch opens its too; over the start screen.
        let missing = tl!(
            "The file is not there. It was moved, renamed or deleted, or its drive is not connected."
        );
        for welcome in [false, true] {
            window.app.welcome.open = welcome;
            let ctx = window.ctx.clone();
            window.app.confirm_or_run(
                &ctx,
                crate::confirm::PendingAction::OpenRecent(gone.clone()),
            );
            told(&mut window, &gone, missing);
        }
        window.app.welcome.open = false;

        // Dropped on the window: opened as a project, not left out as no media.
        let _ = window.hover_files(std::slice::from_ref(&newer));
        assert!(
            window.shows(tl!("Drop to open this project")),
            "{:?}",
            window.shown
        );
        let _ = window.drop_files(std::slice::from_ref(&newer));
        told(
            &mut window,
            &newer,
            tl!("The project was saved by a newer DiscCraft. Update DiscCraft to open it."),
        );
        // M6.1212: one that says which DiscCraft saved it is told with that version.
        let named = dir.join("Named.dcproj");
        let file = json!({
            "format": "disccraft-project", "version": 5, "savedBy": "0.1.0-alpha.33", "project": {}
        });
        std::fs::write(&named, file.to_string()).unwrap();
        let ctx = window.ctx.clone();
        window.app.confirm_or_run(
            &ctx,
            crate::confirm::PendingAction::OpenRecent(named.clone()),
        );
        told(
            &mut window,
            &named,
            &tlf!(
                "The project was saved by DiscCraft {version}, which is newer than this one. Update DiscCraft to open it.",
                version = "0.1.0-alpha.33"
            ),
        );
        let good = dir.join("Good.dcproj");
        let _ = disccraft_engine::Session::new().save(Some(&good)).unwrap();
        let _ = window.drop_files(std::slice::from_ref(&good));
        assert_eq!(window.app.session.path.as_deref(), Some(good.as_path()));
    }

    /// M6.966: a save that fails says so in a dialog, also the one a build begins with (the status bar went on to
    /// "Build started"). M6.1000: no build begins then, for a folder or for a disc in the recorder.
    #[test]
    fn a_project_that_cannot_be_saved_says_so() {
        let dir = TempDir::new("failures-save").unwrap();
        let path = dir.join("Project.dcproj");
        let mut window = Window::new();
        let _ = window.run("file.saveAs", json!({ "path": &path }));
        let _ = window.run("timeline.create", json!({ "name": "New" }));
        // A folder in the file's place: nothing can be written there.
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir_all(path.join("inside")).unwrap();
        let title = tl!("Project Not Saved");

        window.app.save_project(false);
        let _ = window.settle();
        assert!(window.shows(title), "{:?}", window.shown);
        assert!(window.app.session.dirty);
        let _ = window.click(tl!("OK"));
        assert!(!window.shows(title));

        window.app.disc.drives = Arc::new(crate::disc_writer_tests::MadeUp::default());
        window.app.refresh_recorders();
        window.app.build_path = dir.join("Out").to_string_lossy().into_owned();
        for disc in [false, true] {
            window.app.disc.chosen = disc;
            window.app.build_output = disccraft_build::OutputKind::Folder;
            window.app.start_build();
            assert!(!window.app.build_job.is_running());
            assert!(!window.app.disc.building && window.app.disc.image.is_none());
            let _ = window.settle();
            assert!(window.shows(title), "{:?}", window.shown);
            assert!(!window.shows(tl!("Build Failed")));
            assert!(
                window.app.status.contains("Project.dcproj"),
                "{}",
                window.app.status
            );
            let _ = window.click(tl!("OK"));
            assert!(!window.shows(title));
        }
        assert!(!dir.join("Out").exists());

        // One dialog after another: what a build that failed meanwhile says comes first.
        window.app.tell_not_saved(&path, "no room");
        window.app.build_failure = Some("no video".to_owned());
        let _ = window.settle();
        assert!(window.shows(tl!("Build Failed")) && !window.shows(title));
        let _ = window.click(tl!("OK"));
        assert!(window.shows(title) && !window.shows(tl!("Build Failed")));
    }

    /// Whether the window says that the project was not saved to `path`, `reason` and `advice`, and keeps the changes;
    /// then OK.
    fn not_saved(window: &mut Window, path: &Path, reason: &str, advice: &str) {
        let _ = window.run("timeline.create", json!({ "name": "New" }));
        window.app.save_project(false);
        let _ = window.settle();
        for text in [tl!("Project Not Saved"), reason, advice] {
            assert!(window.shows(text), "{text}: {:?}", window.shown);
        }
        assert!(window.app.session.dirty);
        assert_eq!(
            window.app.status,
            tlf!(
                "Could not save {path}: {reason}",
                path = path.display(),
                reason = reason
            )
        );
        let _ = window.click(tl!("OK"));
    }

    /// M6.1502: a save that fails says why and what to do now, from what is at the file's place: a read-only file, a
    /// folder that went, a file another program holds, a folder of the file's name; by the system's error a folder that
    /// may not be written and a full drive. All were the system's words ("access denied" for the first and the
    /// fourth), of the temporary file's name for a folder that went. A project held by another program says so when it
    /// is opened again too (to leave the changes).
    #[test]
    fn why_a_save_failed_is_told() {
        let dir = TempDir::new("failures-why-save").unwrap();
        let folder = dir.join("Folder");
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("Project.dcproj");
        let mut window = Window::new();
        let _ = window.run("file.saveAs", json!({ "path": &path }));
        let save_as = tl!(
            "The changes are still in the window. File ▸ Save As… saves them under another name or in another folder."
        );

        let mut permissions = std::fs::metadata(&path).unwrap().permissions();
        permissions.set_readonly(true);
        std::fs::set_permissions(&path, permissions.clone()).unwrap();
        not_saved(
            &mut window,
            &path,
            tl!("The file is read-only."),
            tl!(
                "The changes are still in the window. Clear the file's read-only setting and save again; File ▸ Save As… saves them under another name."
            ),
        );
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(false);
        std::fs::set_permissions(&path, permissions).unwrap();

        let moved = dir.join("Moved");
        std::fs::rename(&folder, &moved).unwrap();
        not_saved(
            &mut window,
            &path,
            tl!(
                "The folder is not there. It was moved, renamed or deleted, or its drive is not connected."
            ),
            tl!(
                "The changes are still in the window. Connect the drive and save again; File ▸ Save As… saves them in another folder."
            ),
        );
        std::fs::rename(&moved, &folder).unwrap();

        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt as _;
            let held = std::fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(&path)
                .unwrap();
            not_saved(
                &mut window,
                &path,
                tl!("Another program has the file open and does not let it be replaced."),
                tl!(
                    "The changes are still in the window. Close the file in that program and save again; File ▸ Save As… saves them under another name."
                ),
            );
            window.app.session.dirty = false;
            window.app.open_or_tell(&path);
            let _ = window.settle();
            assert!(
                window.shows(tl!(
                    "Another program has the file open and does not let it be read. Close it there and open the project again."
                )),
                "{:?}",
                window.shown
            );
            let _ = window.click(tl!("OK"));
            drop(held);
        }

        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        not_saved(
            &mut window,
            &path,
            tl!("A folder has the project's file name."),
            save_as,
        );
        std::fs::remove_dir(&path).unwrap();

        // The system's errors where nothing at the file's place tells more.
        let (denied, full, other) = if cfg!(windows) {
            ("5", "112", "1117")
        } else {
            ("13", "28", "5")
        };
        let error =
            |number: &str| format!("io error at {}: no (os error {number})", path.display());
        assert_eq!(
            super::why_not_saved(&path, &error(denied)),
            (
                tl!("DiscCraft may not write the file or in its folder.").to_owned(),
                save_as.to_owned()
            )
        );
        assert_eq!(
            super::why_not_saved(&path, &error(full)).0,
            tl!("The drive is full.")
        );
        assert_eq!(
            super::why_not_saved(&path, &error(other)),
            (error(other), save_as.to_owned())
        );
    }

    /// M6.1597: a save to a drive that did not answer, or whose connection was lost (a network drive's), says so and
    /// what to do, also when its folder cannot be seen then. It said the system's words ("The specified network name is
    /// no longer available"), or that the folder is not there.
    #[test]
    fn a_save_to_a_drive_that_did_not_answer_says_so() {
        let dir = TempDir::new("failures-why-network").unwrap();
        // ERROR_BAD_NETPATH, ERROR_UNEXP_NET_ERR, ERROR_NETNAME_DELETED, ERROR_SEM_TIMEOUT; ETIMEDOUT, EHOSTDOWN, ESTALE.
        let numbers: &[u32] = if cfg!(windows) {
            &[53, 59, 64, 121]
        } else {
            &[110, 112, 116]
        };
        let told = (
            tl!("The drive did not answer, or the connection to it was lost.").to_owned(),
            tl!(
                "The changes are still in the window. Connect the drive and save again; File ▸ Save As… saves them on another drive."
            )
            .to_owned(),
        );
        for path in [
            dir.join("Project.dcproj"),
            dir.join("Gone").join("Project.dcproj"),
        ] {
            for number in numbers {
                let error = format!("io error at {}: lost (os error {number})", path.display());
                assert_eq!(super::why_not_saved(&path, &error), told, "{error}");
            }
        }
    }
}
