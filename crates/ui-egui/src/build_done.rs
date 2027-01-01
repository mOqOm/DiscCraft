//! The end of a build or of a disc writing (M6.1144): the Build Progress dialog stays, says what was made and where, and is
//! closed with OK, as Encore's; and the system's sound is heard, unless Preferences ▸ General has it off. (The dialog went
//! and only the status bar said that the build was done.) A build run by the command line or over the control channel has
//! no dialog.

use crate::app::DiscCraftApp;
use crate::i18n::{tl, tlf};
use crate::widgets::CraftWidgets as _;
use disccraft_build::BuildReport;
use std::path::PathBuf;

/// What was made, for the dialog.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct BuildDone {
    /// What ended: "The disc folder is ready."
    text: String,
    /// Where it is (not for a written disc).
    place: Option<PathBuf>,
    /// How much it is: titles, chapters, size.
    summary: Option<String>,
    /// How long it took, seconds.
    seconds: Option<u64>,
    /// The names of the items left off the disc (M6.1143).
    left_off: Vec<String>,
    /// M6.1398: what the build found that a player may not play right, the disc made all the same, by item (a clip DiscCraft
    /// converted at a bit rate of its own that a Blu-ray player may not have in time).
    late: Vec<crate::check_window::CheckRow>,
    /// M6.1569: that the disc came out larger than the one the project is for ([`too_large_words`]).
    too_large: Option<String>,
    /// M6.1679: that video came out over its bit rate and was not converted again for want of room ([`kept_over_words`]).
    kept_over: Option<String>,
    /// M6.1532: what is said of the other kind's disc left in the folder ([`other_disc_words`]).
    other_disc: Option<String>,
    /// M6.1616: lower rates that make a disc that came out too large fit: Build Again to Fit ([`fit_words`]).
    fit: Option<disccraft_build::DiscFit>,
}

impl BuildDone {
    /// A disc folder, an image or a DDP image, of `project`.
    pub(crate) fn built(report: &BuildReport, project: &disccraft_project::Project) -> Self {
        // (M6.1679: what was kept over its bit rate is said by itself, as the disc's size is.)
        let found: Vec<crate::build_panel::ProblemView> = (report.warnings.iter())
            .filter(|problem| {
                problem.code != disccraft_build::DISC_TOO_LARGE
                    && problem.code != disccraft_build::VIDEO_KEPT_OVER
            })
            .map(warning_view)
            .collect();
        Self {
            text: tl!("The build is done.").to_owned(),
            place: Some(report.output.clone()),
            summary: Some(summary_of(report)),
            // `as` saturates.
            seconds: Some(report.seconds as u64),
            left_off: report
                .left_off
                .iter()
                .map(|left| left.name.clone())
                .collect(),
            late: crate::check_window::check_rows(project, &found.iter().collect::<Vec<_>>()),
            too_large: too_large_words(report),
            kept_over: kept_over_words(report),
            other_disc: other_disc_words(&report.other_discs),
            fit: report.fit.clone(),
        }
    }

    /// A disc, or several: `text` says which.
    pub(crate) fn written(text: String) -> Self {
        Self {
            text,
            ..Self::default()
        }
    }
}

/// What a build found, as the window's lists have a problem.
fn warning_view(problem: &disccraft_project::Problem) -> crate::build_panel::ProblemView {
    crate::build_panel::ProblemView {
        severity: "warning".to_owned(),
        code: problem.code.clone(),
        message: problem.message.clone(),
    }
}

/// M6.1569: what to say of a disc that came out larger than the one the project is for, in the dialog and the status bar.
pub(crate) fn too_large_words(report: &BuildReport) -> Option<String> {
    let mut found = report.warnings.iter();
    let problem = found.find(|problem| problem.code == disccraft_build::DISC_TOO_LARGE)?;
    Some(crate::check_window::problem_text(&warning_view(problem)))
}

/// M6.1679: what to say, in the dialog and the status bar, of the clips whose video came out over its bit rate and was not
/// converted again to keep to it, as the cache's drive had no room for another copy of it: their names (from the
/// warnings' `timeline N "clip" came out at …`), that the disc may be larger than estimated, and what to do.
pub(crate) fn kept_over_words(report: &BuildReport) -> Option<String> {
    let kept: Vec<&str> = (report.warnings.iter())
        .filter(|problem| problem.code == disccraft_build::VIDEO_KEPT_OVER)
        .map(|problem| problem.message.as_str())
        .collect();
    if kept.is_empty() {
        return None;
    }
    let names: Vec<String> = (kept.iter())
        .map(|message| {
            let name = message
                .split_once('"')
                .and_then(|(_, rest)| rest.rsplit_once("\" came out at "))
                .map_or(*message, |(name, _)| name);
            format!("“{name}”")
        })
        .collect();
    // M6.1689: what they all need: the next build may convert them again side by side (titles, and short clips of a title),
    // each holding its own room while it is. The most any of them needed was said: on a drive given that, the next build
    // took them all away to convert them again, and those that found the room held by the others were kept over again.
    let room = (kept.iter()).filter_map(|message| {
        let (before, _) = message.rsplit_once(" bytes free needed)")?;
        before.rsplit_once('(')?.1.parse::<u64>().ok()
    });
    let room = room.fold(0, u64::saturating_add);
    Some(tlf!(
        "The video of {names} came out over its bit rate and was not converted again to keep to it, as the cache's drive had no room for another copy of it: the disc may be larger than estimated. Free some space on that drive, so that it has {room} free, and build again.",
        names = crate::build_panel::names_text(&names),
        room = crate::build_panel::format_bytes(room)
    ))
}

/// M6.1616: what is said of the lower rates of `fit`, beside Build Again to Fit: what the rate goes from and to, and that the
/// disc made now stays until the video has been converted again (as any build leaves the disc made before: a folder is
/// written again once the conversions are done, an image is put in the place of the one before at the end). M6.1633: not
/// `made` (a DVD image larger than two layers, which is not made), the rates alone.
pub(crate) fn fit_words(fit: &disccraft_build::DiscFit, made: bool) -> String {
    let (before, after) = (fit.bitrate_before, fit.bitrate_after);
    if before == 0 || after == 0 || after >= before {
        return if made {
            tl!(
                "DiscCraft can lower the bit rate it chose for the video and build the disc again so that it fits. The disc made now is replaced once the video has been converted again: if that build is stopped or fails before then, this one stays."
            )
        } else {
            tl!(
                "DiscCraft can lower the bit rate it chose for the video and build the disc again so that it fits."
            )
        }
        .to_owned();
    }
    let rate = |bits: u32| crate::transcode_settings::mbps_text(bits / 1000);
    let (mut from, mut to) = (rate(before), rate(after));
    if from == to {
        let exact = |bits: u32| format!("{:.2} Mbps", f64::from(bits) / 1_000_000.0);
        (from, to) = (exact(before), exact(after));
    }
    if !made {
        return tlf!(
            "DiscCraft can lower the bit rate it chose for the video from {before} to {after} and build the disc again so that it fits.",
            before = from,
            after = to
        );
    }
    tlf!(
        "DiscCraft can lower the bit rate it chose for the video from {before} to {after} and build the disc again so that it fits. The disc made now is replaced once the video has been converted again: if that build is stopped or fails before then, this one stays.",
        before = from,
        after = to
    )
}

/// M6.1532: what to say of the other kind's disc made before that the folder a disc was built in holds, `folders`
/// ([`disccraft_build::other_discs`]: a Blu-ray's `BDMV` and `CERTIFICATE`, or a DVD's `VIDEO_TS` and `AUDIO_TS`): the
/// build left it as it is (it may be the only copy of it), and a player may play that one. `None` without any.
pub(crate) fn other_disc_words(folders: &[PathBuf]) -> Option<String> {
    let first = folders.first()?;
    let place = first.parent()?.display().to_string();
    let blu_ray = first.file_name().is_some_and(|name| {
        (disccraft_project::BD_ROOT_NAMES.iter()).any(|bd| name.eq_ignore_ascii_case(bd))
    });
    let names: Vec<String> = (folders.iter())
        .filter_map(|folder| folder.file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .collect();
    let names = names.join(", ");
    Some(if blu_ray {
        tlf!(
            "{place} also holds a Blu-ray made before ({names}): it is left as it is, and a player may play that one. Build into another folder, or delete it yourself.",
            place = place,
            names = names
        )
    } else {
        tlf!(
            "{place} also holds a DVD made before ({names}): it is left as it is, and a player may play that one. Build into another folder, or delete it yourself.",
            place = place,
            names = names
        )
    })
}

/// Titles, chapters and size, as the Build panel's Result has them.
pub(crate) fn summary_of(report: &BuildReport) -> String {
    let size = crate::build_panel::format_bytes(report.total_bytes);
    // M6.754: a build from a disc made before counts no titles (the project's are not that disc's).
    if report.titles == 0 {
        return size;
    }
    tlf!(
        "Titles {titles} / chapters {chapters} / {size}",
        titles = report.titles,
        chapters = report.chapters,
        size = size
    )
}

impl DiscCraftApp {
    /// Says that a build or a writing has ended: `done` in the dialog (not while the manual's pictures are taken: the
    /// window behind it is their subject).
    pub(crate) fn say_done(&mut self, done: BuildDone) {
        if self.doc_capture.is_none() {
            self.build_done = Some(done);
        }
    }

    /// M6.1616: Build Again to Fit: the lower rates of `fit` are kept for the project as it is (the Build panel's Disc Info
    /// says so, with Use the Usual Bit Rate), and the disc is built again as it was asked for. They stay when that build
    /// is stopped or fails: the next build goes on from the video converted at them so far.
    pub(crate) fn build_again_to_fit(&mut self, fit: &disccraft_build::DiscFit) {
        fit.remember();
        self.build_done = None;
        self.usage_dirty = true;
        self.check_dirty = true;
        self.transcode_dirty = true;
        self.request_build();
    }

    /// The system's sound at the end of a job that went `well` or not, when the preference has it on.
    ///
    /// M6.1786: never in the tests, in a window's sandbox or out of one (where a test with no window of its own would have
    /// played it; the sandbox still notes it), and not where the sound is heard by nobody
    /// ([`crate::audio_out::heard_by_nobody`]).
    pub(crate) fn sound_the_end(&mut self, well: bool) {
        if crate::workspace::load_sound_at_end() {
            self.progress_watch.sounded = Some(well);
            #[cfg(not(test))]
            if crate::sandbox::allows("play a system sound") && !crate::audio_out::heard_by_nobody()
            {
                disccraft_platform::alert::job_ended(well);
            }
            #[cfg(test)]
            let _ = crate::sandbox::allows("play a system sound");
        }
    }

    /// The dialog of the end, until OK. Open Folder shows what was made in the system's file manager.
    pub(crate) fn show_build_done(&mut self, ui: &mut egui::Ui) {
        if self.job_running() {
            self.build_done = None;
            return;
        }
        let Some(done) = self.build_done.clone() else {
            return;
        };
        let mut open_folder = false;
        let mut again = false;
        let answer = crate::widgets::dialog("build_done", tl!("Build Progress"))
            .button(tl!("OK"), craft_ui::sections::DialogRole::Accept)
            .footer(|ui| {
                if done.place.is_some() {
                    open_folder = ui.push_button(tl!("Open Folder")).clicked();
                }
                // M6.1616.
                if done.fit.is_some() {
                    again = ui.push_button(tl!("Build Again to Fit")).clicked();
                }
            })
            .show(ui, |ui| {
                ui.set_width(480.0);
                crate::theme::status_label(ui, crate::theme::Status::Good, done.text.as_str());
                let _ = ui.progress(Some(1.0));
                if let Some(place) = &done.place {
                    ui.add_space(crate::theme::TIGHT_GAP);
                    ui.add(egui::Label::new(place.display().to_string()).wrap());
                }
                if let Some(summary) = &done.summary {
                    ui.label(summary.as_str());
                }
                if let Some(seconds) = done.seconds {
                    ui.label(tlf!(
                        "Elapsed: {time}",
                        time = crate::build_panel::elapsed_text(seconds)
                    ));
                }
                if !done.left_off.is_empty() {
                    ui.add_space(crate::theme::GAP);
                    crate::theme::status_label(
                        ui,
                        crate::theme::Status::Warning,
                        tlf!(
                            "Left off the disc, as nothing leads there and it would stop the build: {names}",
                            names = crate::build_panel::names_text(&done.left_off)
                        ),
                    );
                }
                if !done.late.is_empty() {
                    ui.add_space(crate::theme::GAP);
                    ui.label(tl!("The disc was made, but a player may not play it right here:"));
                    crate::build_panel::warning_rows(ui, &done.late);
                }
                for words in (done.too_large.iter())
                    .chain(&done.kept_over)
                    .chain(&done.other_disc)
                {
                    ui.add_space(crate::theme::GAP);
                    crate::theme::status_label(ui, crate::theme::Status::Warning, words.as_str());
                }
                if let Some(fit) = &done.fit {
                    ui.add_space(crate::theme::TIGHT_GAP);
                    ui.add(egui::Label::new(fit_words(fit, true)).wrap());
                }
            });
        if open_folder && let Some(place) = &done.place {
            self.reveal_in_file_manager(place);
        }
        if again && let Some(fit) = &done.fit {
            self.build_again_to_fit(fit);
            return;
        }
        if answer.accepted().is_some() {
            self.build_done = None;
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use crate::build_source::SourceKind;
    use crate::i18n::{Language, tlf};
    use crate::ui_test::Window;
    use disccraft_test_support::TempDir;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    /// Passes until no job runs (at most [`disccraft_test_support::LONGEST_WAIT`], only against a hang).
    fn until_done(window: &mut Window) {
        let started = Instant::now();
        while window.app.job_running() {
            assert!(
                started.elapsed() < disccraft_test_support::LONGEST_WAIT,
                "{}",
                window.app.status
            );
            let _ = window.pass(Vec::new());
            std::thread::sleep(Duration::from_millis(5));
        }
        let _ = window.settle();
    }

    /// A window that makes a disc folder from a disc made before.
    fn window(dir: &Path) -> Window {
        let video_ts = dir.join("made").join("VIDEO_TS");
        std::fs::create_dir_all(&video_ts).unwrap();
        for (name, bytes) in disccraft_test_support::dvd_files() {
            std::fs::write(video_ts.join(name), bytes).unwrap();
        }
        let mut window = Window::new();
        window.app.language = Language::En;
        window.app.build_source.kind = SourceKind::Folder;
        window.app.build_source.folder = video_ts.display().to_string();
        window.app.build_path = dir.join("disc.iso").display().to_string();
        window.app.build_output = disccraft_build::OutputKind::Iso;
        window
    }

    /// M6.1144: at its end a build says so in the dialog, with where the disc is, until OK (only the status bar said it);
    /// Open Folder shows it, and the next build starts with the dialog gone.
    #[test]
    fn a_finished_build_stays_on_the_screen_until_ok() {
        let dir = TempDir::new("build-done").unwrap();
        let mut window = window(dir.path());
        window.app.request_build();
        assert!(window.app.build_job.is_running(), "{}", window.app.status);
        until_done(&mut window);
        let place = dir.join("disc.iso");
        assert!(place.is_file(), "{}", window.app.status);
        for _ in 0..40 {
            let _ = window.pass(Vec::new());
        }
        for text in [
            "Build Progress",
            "The build is done.",
            place.to_str().unwrap(),
            "Open Folder",
        ] {
            assert!(window.shows(text), "{text}: {:?}", window.shown);
        }
        assert_eq!(window.app.progress_watch.sounded, Some(true));
        let _ = window.click("Open Folder");
        let shown = "show a file in the file manager";
        assert!(
            crate::sandbox::Sandbox::noted()
                .iter()
                .any(|what| what == shown)
        );
        assert!(window.shows("The build is done."), "it stays until OK");
        let _ = window.click("OK");
        assert!(!window.shows("The build is done."), "{:?}", window.shown);

        // A build that fails sounds too, also when it ends before a frame has seen it run, and has its own dialog.
        window.app.build_source.folder = dir.join("not there").display().to_string();
        window.app.request_build();
        std::thread::sleep(Duration::from_millis(500));
        until_done(&mut window);
        assert!(window.shows("Build Failed") && !window.shows("The build is done."));
        assert_eq!(window.app.progress_watch.sounded, Some(false));

        // One the user stops ends without a sound.
        window.app.progress_watch.sounded = None;
        window.app.build_failure = None;
        window.app.build_job.begin();
        let _ = window.pass(Vec::new());
        window
            .app
            .build_job
            .finish(Err("the transcode was stopped".to_owned()));
        until_done(&mut window);
        assert_eq!(window.app.progress_watch.sounded, None);
    }

    /// M6.1398: what the build found that a player may not have in time (a clip DiscCraft converted at a bit rate of its own)
    /// is named in the dialog with its title, in the window's words, under what says the disc was made.
    #[test]
    fn a_clip_a_player_may_not_have_in_time_is_named_at_the_end() {
        let mut window = Window::new();
        window.app.language = Language::En;
        let _ = window.settle();
        let project = &mut window.app.session.project;
        let video = project.add_asset(Path::new("clip.mp4")).unwrap();
        let timeline = project
            .add_timeline(video, Some("Main".to_owned()))
            .unwrap();
        // (As `disccraft_dvd::ClipOverRoom` says it.)
        let message = format!(
            "timeline {} may not send \"clip\" in time at 00;00;07;00: converted at the bit rate DiscCraft worked out for \
             it, it takes 34210 kbit/s, and beside 13824 kbit/s of sound a Blu-ray's stream has room for 31618 kbit/s; the \
             disc was made all the same, and a player may stop there; choose a lower bit rate for the clip, use Dolby \
             Digital in place of LPCM, or fewer sounds",
            timeline.0
        );
        let report = disccraft_build::BuildReport {
            output: PathBuf::from("disc"),
            titles: 1,
            chapters: 1,
            total_bytes: 0,
            seconds: 0.0,
            layer_break: None,
            left_off: Vec::new(),
            warnings: vec![disccraft_project::Problem {
                severity: disccraft_project::Severity::Warning,
                code: "timelineBitrateTooHigh".to_owned(),
                message,
            }],
            other_discs: Vec::new(),
            over_bytes: 0,
            fit: None,
            fitted_bytes: 0,
        };
        let done = super::BuildDone::built(&report, &window.app.session.project);
        window.app.say_done(done);
        for _ in 0..40 {
            let _ = window.pass(Vec::new());
        }
        for text in [
            "The build is done.",
            "The disc was made, but a player may not play it right here:",
            "Main: “clip”, converted at a bit rate DiscCraft worked out for it, cannot be sent in time at 00;00;07;00",
            "it takes 34.3 Mbps, and a Blu-ray has room for 31.6 Mbps. The disc was made all the same",
        ] {
            assert!(
                window.shown.iter().any(|(shown, _)| shown.contains(text)),
                "{text}: {:?}",
                window.shown
            );
        }
        // (Nothing of it without it.)
        let report = disccraft_build::BuildReport {
            warnings: Vec::new(),
            ..report
        };
        let done = super::BuildDone::built(&report, &window.app.session.project);
        window.app.say_done(done);
        for _ in 0..40 {
            let _ = window.pass(Vec::new());
        }
        assert!(window.shows("The build is done."), "{:?}", window.shown);
        assert!(!window.shows("The disc was made, but a player may not play it right here:"));
    }

    /// M6.1569: a disc that came out larger than the project's is said to be, in the dialog under what was made and in the
    /// status bar, with what it takes, what is too much and what the disc holds, in the window's language; the build is
    /// done all the same.
    #[test]
    fn a_disc_that_does_not_fit_is_told_of_at_the_end() {
        let mut window = Window::new();
        window.app.language = Language::En;
        let _ = window.settle();
        let report = disccraft_build::BuildReport {
            output: PathBuf::from("disc"),
            titles: 1,
            chapters: 1,
            total_bytes: 4_704_194_304,
            seconds: 0.0,
            layer_break: None,
            left_off: Vec::new(),
            warnings: vec![disccraft_project::Problem {
                severity: disccraft_project::Severity::Warning,
                code: disccraft_build::DISC_TOO_LARGE.to_owned(),
                // (As the build says it.)
                message: "the disc was made, but takes 4704194304 bytes, more than the 4700000000 bytes of the disc \
                          chosen: lower the video's bit rate, take something off the disc, or choose a larger one"
                    .to_owned(),
            }],
            other_discs: Vec::new(),
            over_bytes: 0,
            fit: None,
            fitted_bytes: 0,
        };
        window.app.handle_build_result(Ok(report.clone()));
        for _ in 0..40 {
            let _ = window.pass(Vec::new());
        }
        let words = "The disc was made, but does not fit on the disc chosen: it takes 4.38 GiB, 4.00 MiB more than the 4.38 GiB the disc holds. Lower the video's bit rate, take something off the disc, or choose a larger one.";
        assert!(window.shows("The build is done."), "{:?}", window.shown);
        assert!(window.shows(words), "{:?}", window.shown);
        assert_eq!(window.app.status, format!("Build finished: disc / {words}"));
        assert!(!window.shows("The disc was made, but a player may not play it right here:"));
        assert!(window.app.last_build.is_some());

        let fits = disccraft_build::BuildReport {
            warnings: Vec::new(),
            ..report
        };
        window.app.handle_build_result(Ok(fits));
        for _ in 0..40 {
            let _ = window.pass(Vec::new());
        }
        assert_eq!(window.app.status, "Build finished: disc");
        assert!(!window.shows(words), "{:?}", window.shown);
    }

    /// M6.1679: the video of clips that came out over its bit rate and was not converted again to keep to it, for want of
    /// room on the cache's drive, is said to be, by the clips' names, in the dialog under what was made and in the status
    /// bar (not among what a player may not play right), with what to do; the build is done all the same. M6.1689: with the
    /// room they all need (the next build converts them again side by side).
    #[test]
    fn video_kept_over_its_rate_for_want_of_room_is_told_of_at_the_end() {
        let mut window = Window::new();
        window.app.language = Language::En;
        let _ = window.settle();
        // (As the build says it: `disccraft_bd::KeptOver`.)
        let kept = |clip: &str, room: u64| disccraft_project::Problem {
            severity: disccraft_project::Severity::Warning,
            code: disccraft_build::VIDEO_KEPT_OVER.to_owned(),
            message: format!(
                "timeline 1 \"{clip}\" came out at 4930 kbit/s, over the 3500 kbit/s it was converted at, and was not \
                 converted again to keep to it: the cache's drive had no room for another copy of it ({room} bytes free \
                 needed), and the disc may be larger than estimated; free some space on that drive and build again"
            ),
        };
        let report = disccraft_build::BuildReport {
            output: PathBuf::from("disc"),
            titles: 1,
            chapters: 1,
            total_bytes: 1_000_000,
            seconds: 0.0,
            layer_break: None,
            left_off: Vec::new(),
            warnings: vec![
                kept("noise.mp4", 3 << 20),
                kept("a \"quoted\" (1 bytes free needed) one.mp4", 2_000_000),
            ],
            other_discs: Vec::new(),
            over_bytes: 0,
            fit: None,
            fitted_bytes: 0,
        };
        window.app.handle_build_result(Ok(report.clone()));
        for _ in 0..40 {
            let _ = window.pass(Vec::new());
        }
        // (M6.1689: the room they all need, 3 MiB and 2,000,000 bytes. It was the one that needs most: 3.00 MiB.)
        let words = "The video of “noise.mp4”, “a \"quoted\" (1 bytes free needed) one.mp4” came out over its bit rate and was not converted again to keep to it, as the cache's drive had no room for another copy of it: the disc may be larger than estimated. Free some space on that drive, so that it has 4.91 MiB free, and build again.";
        assert!(window.shows("The build is done."), "{:?}", window.shown);
        assert!(window.shows(words), "{:?}", window.shown);
        assert_eq!(window.app.status, format!("Build finished: disc / {words}"));
        assert!(!window.shows("The disc was made, but a player may not play it right here:"));

        let made_again = disccraft_build::BuildReport {
            warnings: Vec::new(),
            ..report
        };
        window.app.handle_build_result(Ok(made_again));
        for _ in 0..40 {
            let _ = window.pass(Vec::new());
        }
        assert_eq!(window.app.status, "Build finished: disc");
        assert!(!window.shows(words), "{:?}", window.shown);
    }

    /// M6.1616: with lower rates that make the disc fit, the dialog says what the rate goes from and to, and that the disc
    /// made now stays until the video has been converted again, beside Build Again to Fit, which builds the disc again;
    /// without them neither is there.
    #[test]
    fn a_disc_that_does_not_fit_can_be_built_again_to_fit() {
        let dir = TempDir::new("build-again-to-fit").unwrap();
        let mut window = window(dir.path());
        let _ = window.settle();
        let fit = disccraft_build::DiscFit::for_tests(447_424, 492_424, 6_740_000, 6_340_000);
        let report = disccraft_build::BuildReport {
            output: dir.join("disc.iso"),
            titles: 1,
            chapters: 1,
            total_bytes: 9_447_424,
            seconds: 0.0,
            layer_break: None,
            left_off: Vec::new(),
            warnings: Vec::new(),
            other_discs: Vec::new(),
            over_bytes: 447_424,
            fit: Some(fit),
            fitted_bytes: 0,
        };
        window.app.handle_build_result(Ok(report));
        for _ in 0..40 {
            let _ = window.pass(Vec::new());
        }
        let words = "DiscCraft can lower the bit rate it chose for the video from 6.7 Mbps to 6.3 Mbps and build the disc again so that it fits. The disc made now is replaced once the video has been converted again: if that build is stopped or fails before then, this one stays.";
        assert!(window.shows(words), "{:?}", window.shown);
        assert!(window.shows("Build Again to Fit"), "{:?}", window.shown);
        assert!(!dir.join("disc.iso").exists());
        let _ = window.click("Build Again to Fit");
        until_done(&mut window);
        assert!(dir.join("disc.iso").is_file(), "{}", window.app.status);
        for _ in 0..40 {
            let _ = window.pass(Vec::new());
        }
        // (A disc made from the one before has no rates to lower.)
        assert!(window.shows("The build is done."), "{:?}", window.shown);
        assert!(!window.shows("Build Again to Fit") && !window.shows(words));

        // Rates too near to tell apart in tenths are said in hundredths; without them, only what is done.
        let near = disccraft_build::DiscFit::for_tests(1, 2, 6_340_000, 6_320_000);
        assert!(super::fit_words(&near, true).contains("from 6.34 Mbps to 6.32 Mbps"));
        let unknown = disccraft_build::DiscFit::for_tests(1, 2, 0, 0);
        assert!(super::fit_words(&unknown, true).starts_with(
            "DiscCraft can lower the bit rate it chose for the video and build the disc again so that it fits."
        ));
    }

    /// M6.1616: while a build again to fit has lowered the rates of the project as it is, the Build panel's Disc Info says
    /// what they take off the disc, with Use the Usual Bit Rate, which takes them back: the estimate has the usual rate
    /// again.
    #[test]
    fn lowered_rates_are_said_in_the_build_panel_until_taken_back() {
        let dir = TempDir::new("fitted-rates").unwrap();
        let mut window = Window::new();
        window.app.language = Language::En;
        let picture = dir.join("slide.png");
        let png = disccraft_test_support::pictures::stored_png(16, 16, [10, 20, 30]);
        std::fs::write(&picture, png).unwrap();
        let project = &mut window.app.session.project;
        let show = project.add_slideshow(None).unwrap();
        let asset = project.add_asset(&picture).unwrap();
        let minute = disccraft_project::Tick(254_016_000_000 * 60);
        project.add_slide(show, asset, minute).unwrap();
        project.settings.capacity = disccraft_project::Capacity::Custom { bytes: 30_000_000 };
        let usual = window.run("disc.usage", serde_json::json!({}));
        let fit = disccraft_build::disc_fit(&window.app.session.project, 100_000);
        let fit = fit.expect("lower rates for the slideshow");
        fit.remember();
        window.app.usage_dirty = true;
        window.app.show_build_tab();
        let _ = window.settle();
        let size = crate::build_panel::format_bytes(fit.taken_off);
        let words = format!(
            "The bit rate DiscCraft chose for the video is lowered to take {size} off the disc, as a build came out larger than the disc."
        );
        assert!(window.shows(&words), "{:?}", window.shown);
        let _ = window.click("Use the Usual Bit Rate");
        let _ = window.settle();
        assert!(!window.shows(&words), "{:?}", window.shown);
        assert!(!window.shows("Use the Usual Bit Rate"));
        let usage = window.run("disc.usage", serde_json::json!({}));
        let of = |value: &serde_json::Value, key| value.get(key).cloned();
        assert_eq!(
            of(&usage, "fittedBytes"),
            Some(serde_json::json!(0)),
            "{usage}"
        );
        assert_eq!(
            of(&usage, "videoBitrate"),
            of(&usual, "videoBitrate"),
            "{usage}"
        );
        assert!(!disccraft_build::forget_fit(&window.app.session.project));
    }

    /// M6.1673: Save As after a build in the window takes the project's transcodes along. The build kept the black it
    /// made for a sound alone open, Windows renames no folder with a file open in it, and Save As left the cache under
    /// the old name without a word (the window stood still for the 3.3 seconds the move was tried again, and the next
    /// build made everything again).
    #[test]
    fn save_as_after_a_build_takes_the_transcodes_along() {
        use disccraft_project::{AudioTrack, DiscKind, Link};
        let dir = TempDir::new("save-as-after-build").unwrap();
        let (video, tone) = (dir.join("video.m2v"), dir.join("tone.wav"));
        disccraft_test_support::made::video(&video).unwrap();
        disccraft_test_support::made::tone(&tone).unwrap();
        let mut window = Window::new();
        window.app.language = Language::En;
        let _ = window.settle();
        let project = &mut window.app.session.project;
        project.settings.kind = DiscKind::Dvd;
        let video = project.add_asset(&video).unwrap();
        let sound = project.add_asset(&tone).unwrap();
        let title = project
            .add_timeline(video, Some("Main".to_owned()))
            .unwrap();
        let alone = project.add_empty_timeline(Some("Tone".to_owned())).unwrap();
        project
            .timeline_mut(alone)
            .unwrap()
            .audio
            .push(AudioTrack::of(sound));
        project.timeline_mut(title).unwrap().end_action = Link::Timeline {
            id: alone,
            chapter: 0,
        };
        project.settings.first_play = Link::Timeline {
            id: title,
            chapter: 0,
        };
        let _ = window.run(
            "file.saveAs",
            serde_json::json!({ "path": dir.join("first.dcproj") }),
        );
        window.app.build_output = disccraft_build::OutputKind::Folder;
        window.app.build_path = dir.join("disc").display().to_string();
        window.app.request_build();
        // (The check's warnings about a disc without a menu are let be. M6.1710: this small build may be over by the end of
        // the passes of the click: once in a whole run of the tests, on a busy computer.)
        let finished = tlf!(
            "Build finished: {path}",
            path = dir.join("disc").join("VIDEO_TS").display()
        );
        let _ = window.settle();
        if !window.app.build_job.is_running() && window.app.status != finished {
            assert!(window.shows("Ignore and Continue"), "{}", window.app.status);
            let _ = window.click("Ignore and Continue");
        }
        assert!(
            window.app.build_job.is_running() || window.app.status == finished,
            "{}",
            window.app.status
        );
        until_done(&mut window);
        let first = dir.join("first.cache").join("DVD");
        assert!(first.is_dir(), "{}", window.app.status);
        let made: Vec<_> = std::fs::read_dir(&first)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert!(
            made.iter()
                .any(|name| name.to_string_lossy().ends_with(".black.m2v")),
            "{made:?}"
        );

        let ctx = window.ctx.clone();
        window
            .app
            .save_project_to(&ctx, &dir.join("second.dcproj"), true, None);
        assert!(
            window.app.status.starts_with("Saved: "),
            "{}",
            window.app.status
        );
        let second = dir.join("second.cache").join("DVD");
        assert!(
            second.is_dir() && !dir.join("first.cache").exists(),
            "the transcodes stayed under the old name"
        );
        for name in &made {
            assert!(second.join(name).is_file(), "{name:?}");
        }
    }
}
