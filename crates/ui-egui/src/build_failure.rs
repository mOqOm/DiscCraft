//! Why a build failed, in the window's language (M6.1146): the errors a user can meet and do something about. The engine's
//! own words for them, which are English (and the system's), stay below for the details, and are what Copy takes.

use crate::app::DiscCraftApp;
use crate::build_panel::stop_rows;
use crate::check_window::CheckRow;
use crate::i18n::{tl, tlf};
use crate::widgets::CraftWidgets as _;

/// The dialog's width, and the most of it the reasons take before they scroll.
const WIDTH: f32 = 480.0;
const REASON_HEIGHT: f32 = 160.0;

/// Why a build failed, for the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Reason {
    /// In words.
    Words(String),
    /// Items of the project that cannot go on a disc as they are.
    Items(Vec<CheckRow>),
}

/// What an error of the system, by the number it has here, means for a build (and, M6.1502, for a save or an open of the
/// project).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SystemError {
    Full,
    Denied,
    InUse,
    Missing,
    TooLong,
    /// M6.1597: a drive that did not answer, or whose connection was lost (a network drive's, for example).
    Network,
}

impl SystemError {
    /// The one in `error`: "… (os error 112)", as the standard library writes it.
    pub(crate) fn of(error: &str) -> Option<Self> {
        let (_, number) = error.rsplit_once("(os error ")?;
        let (number, _) = number.split_once(')')?;
        Self::numbered(number.parse().ok()?, cfg!(windows))
    }

    fn numbered(number: i32, windows: bool) -> Option<Self> {
        Some(match (windows, number) {
            // Windows: ERROR_HANDLE_DISK_FULL and ERROR_DISK_FULL. Elsewhere ENOSPC, and EDQUOT of Linux and macOS.
            (true, 39 | 112) | (false, 28 | 69 | 122) => Self::Full,
            // ERROR_ACCESS_DENIED, ERROR_WRITE_PROTECT; EPERM, EACCES, EROFS.
            (true, 5 | 19) | (false, 1 | 13 | 30) => Self::Denied,
            // ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION; EBUSY, ETXTBSY.
            (true, 32 | 33) | (false, 16 | 26) => Self::InUse,
            // ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_NOT_READY; ENOENT.
            (true, 2 | 3 | 21) | (false, 2) => Self::Missing,
            // ERROR_FILENAME_EXCED_RANGE; ENAMETOOLONG of Linux and macOS.
            (true, 206) | (false, 36 | 63) => Self::TooLong,
            // M6.1597: ERROR_REM_NOT_LIST, ERROR_BAD_NETPATH, ERROR_NETWORK_BUSY, ERROR_DEV_NOT_EXIST, ERROR_UNEXP_NET_ERR,
            // ERROR_NETNAME_DELETED, ERROR_BAD_NET_NAME, ERROR_SEM_TIMEOUT, ERROR_NO_NETWORK, ERROR_NETWORK_UNREACHABLE,
            // ERROR_HOST_UNREACHABLE, ERROR_NOT_CONNECTED. Elsewhere ENETDOWN, ENETUNREACH, ENOTCONN, ETIMEDOUT,
            // EHOSTDOWN, EHOSTUNREACH and ESTALE, as Linux numbers them, then as macOS does.
            (true, 51 | 53 | 54 | 55 | 59 | 64 | 67 | 121 | 1222 | 1231 | 1232 | 2250)
            | (false, 100 | 101 | 107 | 110 | 112 | 113 | 116 | 50 | 51 | 57 | 60 | 64 | 65 | 70) => {
                Self::Network
            }
            _ => return None,
        })
    }

    fn words(self) -> &'static str {
        match self {
            Self::Full => tl!(
                "The drive the build writes to is full. Make room on it, or choose a Location on another drive."
            ),
            Self::Denied => tl!(
                "DiscCraft may not write there, or may not read a file it needs. Choose another Location, or allow it in the folder."
            ),
            Self::InUse => tl!(
                "Another program has a file of the build open, a player that plays the disc built before for example. Close it and build again."
            ),
            Self::Missing => tl!(
                "A file or folder the build needs is not there any more: it was moved, renamed or deleted, or its drive is not connected."
            ),
            Self::TooLong => {
                tl!(
                    "The path of a file is too long for the system. Choose a Location with a shorter path."
                )
            }
            Self::Network => tl!(
                "The drive the build reads or writes did not answer, or the connection to it was lost. Connect it and build again, or choose a Location on another drive."
            ),
        }
    }
}

/// `error`, the engine's, in the window's language, when it is one of those a user can meet.
pub(crate) fn words_of(error: &str) -> Option<String> {
    let timeline = || {
        let (_, rest) = error.split_once("timeline \"")?;
        let (name, _) =
            rest.split_once("\": its video and sound are more than a DVD plays in time")?;
        Some(tlf!(
            "The video and the sound of “{name}” together are more than a DVD plays in time. Lower the video's bit rate in Transcode Settings, or use fewer or smaller audio tracks.",
            name = name
        ))
    };
    if let Some(words) = timeline() {
        return Some(words);
    }
    // M6.1712: no room, or too little, for the video the build converts.
    if let Some(words) = crate::check_window::too_long_words(error) {
        return Some(words);
    }
    let known = [
        (
            ": a folder of that name is there; choose a file name",
            tl!("A folder has the name chosen for the image: choose another file name."),
        ),
        (
            ": a file of that name is there; choose a folder",
            tl!("A file has the name chosen for the folder: choose another folder."),
        ),
        (
            "ends with a dot or a space, which Windows does not keep",
            tl!(
                "A name in the Location ends with a dot or a space, which Windows does not keep: choose another name."
            ),
        ),
        (
            "a DDP image is made for a DVD only",
            tl!("A DDP image is made for a DVD only: build a Blu-ray folder or a Blu-ray image."),
        ),
        (
            "a name is too long for a disc's file system",
            tl!("A name in the ROM content is too long for a disc: shorten it."),
        ),
        // M6.1499: a file the build reads that went or changed while it ran, and another build of the same disc.
        (
            disccraft_build::GONE_WHILE_BUILDING,
            tl!(
                "A file the build reads was moved, renamed or deleted while the build ran. Put it back and build again."
            ),
        ),
        (
            disccraft_build::CHANGED_WHILE_BUILDING,
            tl!(
                "A file the build reads changed while the build ran. Build again once it is as it should be."
            ),
        ),
        (
            disccraft_build::WRITES_THERE,
            tl!(
                "Another build writes the disc to the same Location now. Wait until it ends, or choose another Location."
            ),
        ),
        // M6.1579: the image an earlier build made is read-only (it was "may not write there", which says nothing of it).
        (
            disccraft_build::READ_ONLY_IMAGE,
            tl!(
                "The image built before at the Location is read-only, so the build cannot replace it. Clear its read-only setting, or choose another file name."
            ),
        ),
        // M6.1800: an image of the other kind's disc at the Location, which is not built over.
        (
            disccraft_build::DVD_IMAGE_THERE,
            tl!(
                "The image at the Location is a DVD's, which a Blu-ray Disc build does not replace: it may be the only copy of that disc. Choose another file name, or move or delete that image first."
            ),
        ),
        (
            disccraft_build::BLU_RAY_IMAGE_THERE,
            tl!(
                "The image at the Location is a Blu-ray Disc's, which a DVD build does not replace: it may be the only copy of that disc. Choose another file name, or move or delete that image first."
            ),
        ),
        // M6.1633: a DVD image larger than two layers, which is not made (M6.1569).
        (
            "more than a dual-layer DVD holds",
            tl!(
                "The disc came out larger than a dual-layer DVD holds, so no image of it can be made. Lower the video's bit rate, or take something off the disc."
            ),
        ),
        (
            "internal error during build",
            tl!(
                "DiscCraft met an error of its own. Please report it with the log files (Help ▸ Reveal Log Files…)."
            ),
        ),
    ];
    let found = known.iter().find(|(words, _)| error.contains(words));
    found
        .map(|(_, words)| *words)
        .or_else(|| SystemError::of(error).map(SystemError::words))
        .map(str::to_owned)
}

impl DiscCraftApp {
    /// A build ended with `error`: said in the dialog and in the status bar.
    pub(crate) fn tell_build_failure(&mut self, error: String) {
        let reason = words_of(&error).map(Reason::Words).or_else(|| {
            // What the build refused at its start, by item. (A build from a disc made before has none.)
            if self.source_kind() != crate::build_source::SourceKind::Project {
                return None;
            }
            let stops = crate::check_window::stops_named_in(&self.session.project, &error);
            (!stops.is_empty()).then_some(Reason::Items(stops))
        });
        // M6.1439: a Blu-ray clip the build found was not in time once it was made (no item the check names stops it).
        let reason =
            reason.or_else(|| crate::check_window::over_room_words(&error).map(Reason::Words));
        self.status = match &reason {
            Some(Reason::Words(words)) => words.clone(),
            Some(Reason::Items(items)) => {
                let names: Vec<String> = items.iter().map(|item| item.name.clone()).collect();
                tlf!(
                    "The disc cannot be built as it is: {names}",
                    names = crate::build_panel::names_text(&names)
                )
            }
            None => error.clone(),
        };
        self.build_reason = reason;
        // M6.1633: an image larger than a dual-layer DVD, which is not made, may fit at lower rates.
        self.build_fit = disccraft_build::fit_after(&error);
        self.build_failure = Some(error);
    }

    /// The dialog of a build that failed (M6.503): why, until **OK**; **Copy** puts the error on the clipboard. A
    /// build that was stopped does not show it.
    pub(crate) fn show_build_failure(&mut self, ui: &mut egui::Ui) {
        let Some(error) = self.build_failure.clone() else {
            self.build_reason = None;
            self.build_fit = None;
            return;
        };
        let reason = self.build_reason.clone();
        let fit = self.build_fit.clone();
        let mut again = false;
        let answer = crate::widgets::dialog("build_failure", tl!("Build Failed"))
            .button(tl!("OK"), craft_ui::sections::DialogRole::Accept)
            .footer(|ui| {
                if ui.push_button(tl!("Copy")).clicked() {
                    ui.ctx().copy_text(error.clone());
                }
                // M6.1633.
                if fit.is_some() {
                    again = ui.push_button(tl!("Build Again to Fit")).clicked();
                }
            })
            .show(ui, |ui| {
                ui.set_width(WIDTH);
                ui.label(match &reason {
                    Some(Reason::Items(_)) => {
                        tl!("The disc cannot be built until this is put right:")
                    }
                    _ => tl!(
                        "The build stopped with this error. What was already transcoded stays for the next build."
                    ),
                });
                ui.add_space(crate::theme::GAP);
                egui::ScrollArea::vertical()
                    .max_height(REASON_HEIGHT)
                    .show(ui, |ui| {
                        let told = match &reason {
                            Some(Reason::Items(items)) => {
                                stop_rows(ui, items);
                                true
                            }
                            Some(Reason::Words(words)) => {
                                crate::theme::status_label(
                                    ui,
                                    crate::theme::Status::Error,
                                    words.as_str(),
                                );
                                true
                            }
                            None => false,
                        };
                        if told {
                            ui.add_space(crate::theme::GAP);
                            ui.weak(error.as_str());
                        } else {
                            crate::theme::status_label(
                                ui,
                                crate::theme::Status::Error,
                                error.as_str(),
                            );
                        }
                    });
                // M6.1633: as at the end of a build whose disc came out larger than the one chosen.
                if let Some(fit) = &fit {
                    ui.add_space(crate::theme::GAP);
                    ui.add(egui::Label::new(crate::build_done::fit_words(fit, false)).wrap());
                }
            });
        if again && let Some(fit) = &fit {
            self.build_failure = None;
            self.build_reason = None;
            self.build_fit = None;
            self.build_again_to_fit(fit);
            return;
        }
        if answer.accepted().is_some() {
            self.build_failure = None;
            self.build_reason = None;
            self.build_fit = None;
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::{SystemError, words_of};
    use crate::i18n::{Language, tl};
    use crate::ui_test::Window;

    /// The system's numbers on each system, and what is none of them.
    #[test]
    fn the_systems_errors_are_told_by_number() {
        let of = SystemError::numbered;
        assert_eq!(of(112, true), Some(SystemError::Full));
        assert_eq!(of(28, false), Some(SystemError::Full));
        assert_eq!(of(5, true), Some(SystemError::Denied));
        assert_eq!(of(13, false), Some(SystemError::Denied));
        assert_eq!(of(32, true), Some(SystemError::InUse));
        assert_eq!(of(3, true), Some(SystemError::Missing));
        assert_eq!(of(206, true), Some(SystemError::TooLong));
        // M6.1597: ERROR_NETNAME_DELETED and ERROR_SEM_TIMEOUT; ETIMEDOUT and ESTALE of Linux and of macOS.
        for (number, windows) in [
            (64, true),
            (121, true),
            (110, false),
            (116, false),
            (60, false),
            (70, false),
        ] {
            assert_eq!(of(number, windows), Some(SystemError::Network), "{number}");
        }
        // (28 is "the printer is out of paper" on Windows, 112 "the host is down" on Linux.)
        assert_eq!(
            (of(28, true), of(112, false)),
            (None, Some(SystemError::Network))
        );
        let lost = if cfg!(windows) { 64 } else { 110 };
        assert_eq!(
            words_of(&format!(
                "I/O error for \\\\nas\\disc: gone (os error {lost})"
            ))
            .as_deref(),
            Some(tl!(
                "The drive the build reads or writes did not answer, or the connection to it was lost. Connect it and build again, or choose a Location on another drive."
            ))
        );
        assert_eq!(words_of("mux error: mux rate exceeded at 2.5 s"), None);
        assert_eq!(words_of("I/O error for D:/x: something (os error x)"), None);
    }

    /// M6.1499: a file the build reads that went or changed while it ran is told as that (before a file gone was told as
    /// one not there at all, one cut short as nothing), and so is another build of the same disc.
    #[test]
    fn a_file_that_went_or_changed_while_the_build_ran_is_told() {
        let gone = format!(
            "D:\\clip.mp4: {}: put it back and build again (io error at \"D:\\clip.mp4\": not found (os error 2))",
            disccraft_build::GONE_WHILE_BUILDING
        );
        let changed = format!(
            "D:\\clip.m2ts: {} (it was 9 bytes, now 4): build again once it is as it should be (mux: truncated)",
            disccraft_build::CHANGED_WHILE_BUILDING
        );
        let writes = format!(
            "D:\\Disc: {}: wait until it ends, or choose another place",
            disccraft_build::WRITES_THERE
        );
        assert_eq!(
            words_of(&gone).as_deref(),
            Some(tl!(
                "A file the build reads was moved, renamed or deleted while the build ran. Put it back and build again."
            ))
        );
        assert_eq!(
            words_of(&changed).as_deref(),
            Some(tl!(
                "A file the build reads changed while the build ran. Build again once it is as it should be."
            ))
        );
        assert_eq!(
            words_of(&writes).as_deref(),
            Some(tl!(
                "Another build writes the disc to the same Location now. Wait until it ends, or choose another Location."
            ))
        );
    }

    /// M6.1579: an image built before that is read-only is told as that, not as a place DiscCraft may not write to (the
    /// system's "access is denied", os error 5, is in the engine's words of one made read-only while the build ran).
    #[test]
    fn a_read_only_image_is_told() {
        let words = tl!(
            "The image built before at the Location is read-only, so the build cannot replace it. Clear its read-only setting, or choose another file name."
        );
        for error in [
            format!(
                "ISO: D:\\disc.iso: {}, so the build cannot replace it: clear its read-only setting, or choose another file name",
                disccraft_build::READ_ONLY_IMAGE
            ),
            format!(
                "ISO: D:\\disc.iso: {} (os error 5)",
                disccraft_build::READ_ONLY_IMAGE
            ),
        ] {
            assert_eq!(words_of(&error).as_deref(), Some(words), "{error}");
        }
    }

    /// M6.1800: an image of the other kind's disc at the Location, which a build does not replace, is told as that, with
    /// what to do.
    #[test]
    fn an_image_of_the_other_disc_is_told() {
        for (there, built, words) in [
            (
                disccraft_build::DVD_IMAGE_THERE,
                "Blu-ray Disc",
                tl!(
                    "The image at the Location is a DVD's, which a Blu-ray Disc build does not replace: it may be the only copy of that disc. Choose another file name, or move or delete that image first."
                ),
            ),
            (
                disccraft_build::BLU_RAY_IMAGE_THERE,
                "DVD",
                tl!(
                    "The image at the Location is a Blu-ray Disc's, which a DVD build does not replace: it may be the only copy of that disc. Choose another file name, or move or delete that image first."
                ),
            ),
        ] {
            let error = format!(
                "ISO: D:\\movie.iso: {there}, which a {built} build does not replace (it may be the only copy of that disc): choose another file name, or move or delete that image first"
            );
            assert_eq!(words_of(&error).as_deref(), Some(words), "{error}");
        }
    }

    /// M6.1146: a build that fails for something a user can meet says it in the window's language (the dialog had the
    /// engine's English words alone), the engine's words below it.
    #[test]
    fn a_failed_build_is_told_in_the_windows_language() {
        let mut window = Window::new();
        window.app.language = Language::Ja;
        let _ = window.settle();
        let full = if cfg!(windows) { 112 } else { 28 };
        let error = format!("I/O error for D:/Disc/VIDEO_TS/VTS_01_1.VOB: full (os error {full})");
        window.app.handle_build_result(Err(error.clone()));
        let _ = window.settle();
        let words = tl!(
            "The drive the build writes to is full. Make room on it, or choose a Location on another drive."
        );
        assert!(!words.is_ascii(), "not in Japanese: {words}");
        assert!(
            window.shows(words) && window.shows(&error),
            "{:?}",
            window.shown
        );
        assert_eq!(window.app.status, words);
        let _ = window.click("OK");
        assert!(window.app.build_failure.is_none() && !window.shows(tl!("Build Failed")));

        // What the build refuses at its start: the item by its name, with Check Project's words.
        let project = &mut window.app.session.project;
        let gone = std::path::Path::new("nowhere/Extras.png");
        let gone = project.add_asset(gone).unwrap();
        let show = project.add_slideshow(None).unwrap();
        let second = disccraft_project::Tick(254_016_000_000);
        project.add_slide(show, gone, second).unwrap();
        project.settings.first_play = disccraft_project::Link::Slideshow { id: show };
        let refused = disccraft_build::build(
            &window.app.session.project,
            &disccraft_build::BuildOptions {
                output: disccraft_build::OutputKind::Folder,
                path: std::path::PathBuf::from("nowhere"),
                cache: None,
                audio_language: None,
                project_cache: None,
            },
        );
        window.app.handle_build_result(refused);
        let _ = window.settle();
        let row = format!("Extras: {}", tl!("The file is offline."));
        assert!(window.shows(&row), "{:?}", window.shown);
    }

    /// M6.1633: a build that stopped as its DVD image is larger than two layers says so in the window's language and,
    /// where lower rates make the disc fit, what the rate goes from and to, beside Build Again to Fit, which builds the disc
    /// again at them (the dialog had neither: a folder's build, which is made, had them at its end). Another error has no
    /// Build Again to Fit.
    #[test]
    fn an_image_larger_than_two_layers_can_be_built_again_to_fit() {
        let dir = disccraft_test_support::TempDir::new("failed-to-fit").unwrap();
        let mut window = Window::new();
        window.app.language = Language::En;
        // (A build of a disc made before, which is quick, is what Build Again to Fit starts here.)
        let video_ts = dir.join("made").join("VIDEO_TS");
        std::fs::create_dir_all(&video_ts).unwrap();
        for (name, bytes) in disccraft_test_support::dvd_files() {
            std::fs::write(video_ts.join(name), bytes).unwrap();
        }
        window.app.build_source.kind = crate::build_source::SourceKind::Folder;
        window.app.build_source.folder = video_ts.display().to_string();
        window.app.build_path = dir.join("disc.iso").display().to_string();
        window.app.build_output = disccraft_build::OutputKind::Iso;
        let _ = window.settle();
        let error = "the disc came out at 8547993600 bytes, more than a dual-layer DVD holds (8547991552 bytes), so no \
                     image of it can be made: lower the video's bit rate or take something off the disc (what was \
                     converted stays for the next build)";
        let fit = disccraft_build::DiscFit::for_tests(2048, 44_000_000, 7_330_000, 7_240_000);
        disccraft_build::keep_fit_for_tests(error, fit);
        window.app.handle_build_result(Err(error.to_owned()));
        let _ = window.settle();
        let words = "The disc came out larger than a dual-layer DVD holds, so no image of it can be made. Lower the video's bit rate, or take something off the disc.";
        let plan = "DiscCraft can lower the bit rate it chose for the video from 7.3 Mbps to 7.2 Mbps and build the disc again so that it fits.";
        for text in [words, plan, error, "Build Again to Fit"] {
            assert!(window.shows(text), "{text}: {:?}", window.shown);
        }
        assert!(!window.shows("The disc made now"), "{:?}", window.shown);
        assert!(!dir.join("disc.iso").exists());
        let _ = window.click("Build Again to Fit");
        assert!(
            window.app.build_failure.is_none(),
            "{:?}",
            window.app.build_failure
        );
        // (The build it started, which may be done already.)
        let started = std::time::Instant::now();
        while window.app.job_running() {
            assert!(started.elapsed() < disccraft_test_support::LONGEST_WAIT);
            let _ = window.pass(Vec::new());
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(dir.join("disc.iso").is_file(), "{}", window.app.status);

        let other = "mux error: invalid input: mux rate exceeded at 7302.428 s";
        window.app.handle_build_result(Err(other.to_owned()));
        let _ = window.settle();
        assert!(window.shows(other), "{:?}", window.shown);
        assert!(!window.shows("Build Again to Fit") && !window.shows(plan));
    }

    /// M6.1439: a Blu-ray clip the build finds is not in time once it is made (`disccraft_dvd::ClipOverRoom`, the build's
    /// own check: no item of the project's check stops it) is told in the window's language, as the check window tells it,
    /// with the build's English below. The dialog and the status bar had the English alone.
    #[test]
    fn a_clip_not_in_time_is_told_in_the_windows_language() {
        let mut window = Window::new();
        window.app.language = Language::Ja;
        let _ = window.settle();
        let error = "invalid project: \"Movie\" cannot send \"movie\" in time at 00;00;07;00: converted at the bit \
                     rate chosen for it, it takes 34210 kbit/s, and beside 13824 kbit/s of sound a Blu-ray's stream has \
                     room for 31626 kbit/s; choose a lower bit rate, use Dolby Digital in place of LPCM, or fewer sounds";
        assert_eq!(words_of(error), None);
        window.app.handle_build_result(Err(error.to_owned()));
        let _ = window.settle();
        let words = crate::check_window::over_room_words(error).unwrap();
        assert!(
            !words.is_ascii() && words.contains("movie"),
            "not in Japanese: {words}"
        );
        assert_eq!(window.app.status, words);
        assert!(
            window.shows(&words) && window.shows(error),
            "{:?}",
            window.shown
        );
        assert_eq!(
            crate::check_window::over_room_words("mux error: mux rate exceeded"),
            None
        );
    }
}
