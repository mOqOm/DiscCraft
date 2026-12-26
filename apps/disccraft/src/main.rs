#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable,
    clippy::indexing_slicing
)]

mod window;

use disccraft_platform::crash::Trial as Crash;
use disccraft_ui_egui::graphics::KeptPictures;
use disccraft_ui_egui::{
    DiscCraftApp, ResetQuestion, apply_theme, enable_media_cache, framework, install_crash_log,
    install_fonts, log_the_end,
};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

/// M6.500: mimalloc as the allocator. A transcode asks for pictures of megabytes many times a second; the system's
/// allocator gave each fresh pages (half a million page faults a second), on which several transcodes side by side
/// waited for one another. mimalloc reuses its own pages: five clips at once went 1.8 times as fast.
#[cfg(not(windows))]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;
/// M6.1360: on Windows, what it refuses is in the crash log. (The program ends then, and no panic says so.)
#[cfg(windows)]
#[global_allocator]
static GLOBAL: disccraft_platform::crash::Recording<mimalloc::MiMalloc> =
    disccraft_platform::crash::Recording(mimalloc::MiMalloc);

struct AppWrapper {
    /// DiscCraft, once it has started.
    app: Option<DiscCraftApp>,
    /// M6.1198: Ctrl and Shift were held as DiscCraft started: the question whether to reset the preferences, with the
    /// launch it holds back until it is answered (and then whether they were reset).
    asking: Option<(ResetQuestion, Launch, Option<bool>)>,
}

impl AppWrapper {
    fn new(cc: &eframe::CreationContext<'_>, launch: Launch) -> Self {
        // M6.1355: the pictures given to the window's renderer, for another one.
        KeptPictures::keep(&cc.egui_ctx);
        // The UI runtime the panels' docking and the menu bar are built on (M9.54), before the fonts, which it notes.
        framework::install(&cc.egui_ctx);
        install_fonts(&cc.egui_ctx);
        apply_theme(&cc.egui_ctx);
        // M6.1194: Ctrl and Shift held while DiscCraft starts (until its window opens) reset the preferences, as
        // Encore's do. M6.1198: after a question, before DiscCraft starts and reads them (on Windows Ctrl+Shift with a
        // click on the icon in the taskbar or Start runs a program as administrator). A launch that handed its project
        // to a running DiscCraft ended before.
        if let Some(question) = ResetQuestion::if_held() {
            return Self {
                app: None,
                asking: Some((question, launch, None)),
            };
        }
        Self {
            app: Some(start(&cc.egui_ctx, launch, false)),
            asking: None,
        }
    }
}

/// DiscCraft starts in the window of `ctx` with `launch`; `reset`: the preferences were just reset (M6.1198: the
/// language and the theme are read again, and the status bar says so).
fn start(ctx: &eframe::egui::Context, launch: Launch, reset: bool) -> DiscCraftApp {
    if reset {
        install_fonts(ctx);
        apply_theme(ctx);
    }
    enable_media_cache();
    let mut app = DiscCraftApp::new(ctx);
    if reset {
        app.tell_preferences_reset();
    }
    // M9.72: a project double-clicked while this DiscCraft runs comes here instead of to a second window.
    app.serve_later_launches(ctx);
    // On macOS the menus go to the system's menu bar (nothing happens elsewhere).
    app.install_native_menu(ctx);

    if let Some(path) = launch.path {
        app.open_or_tell(&path);
    }
    // M6.968: what a DiscCraft that crashed left in the temporary folder.
    app.clean_up_left_files();
    // M9.74: the control channel, only when it was asked for (`--control <PORT>`, with DISCCRAFT_CONTROL_TOKEN).
    if let Some(port) = launch.control
        && let Err(error) = app.start_control(ctx, port)
    {
        use std::io::Write;
        let _ = writeln!(std::io::stderr(), "DiscCraft: no control channel: {error}");
    }
    app
}

impl eframe::App for AppWrapper {
    fn logic(&mut self, ctx: &eframe::egui::Context, _frame: &mut eframe::Frame) {
        // M6.1198: the question answered, DiscCraft starts.
        if self
            .asking
            .as_ref()
            .is_some_and(|(_, _, answer)| answer.is_some())
            && let Some((_, launch, Some(reset))) = self.asking.take()
        {
            self.app = Some(start(ctx, launch, reset));
            ctx.request_repaint();
        }
        let Some(app) = self.app.as_mut() else {
            // While the question is asked, the window's close closes it: nothing has started, nothing is reset.
            if let Some((question, _, _)) = &self.asking {
                framework::close_path(ctx, || question.close_decision());
            }
            return;
        };
        // The window's close goes through the UI runtime, which asks whether it may close (unsaved work, a disc being
        // written).
        framework::close_path(ctx, || app.close_decision());
        // M6.1000: a minimized window has no `ui`: its job goes on here, and what asks for it brings it back.
        app.while_hidden(ctx);
    }

    fn ui(&mut self, ui: &mut eframe::egui::Ui, frame: &mut eframe::Frame) {
        framework::before_ui(ui.ctx(), frame);
        if let Some(app) = self.app.as_mut() {
            app.ui(ui);
            // M9.64: the file dialog asked for this frame shows now, over the window.
            app.show_dialogs(frame);
        } else if let Some((question, _, answer)) = self.asking.as_mut()
            && answer.is_none()
        {
            *answer = question.ui(ui);
            if answer.is_some() {
                ui.ctx().request_repaint();
            }
        }
    }

    fn raw_input_hook(
        &mut self,
        ctx: &eframe::egui::Context,
        raw_input: &mut eframe::egui::RawInput,
    ) {
        if let Some(app) = self.app.as_mut() {
            app.native_menu_input(ctx);
            app.capture_input(raw_input);
            app.framework_input(ctx);
        } else if let Some((question, _, _)) = &self.asking {
            question.input(ctx);
        }
    }
}

/// M9.65: a ready update starts its helper once DiscCraft is going (craft-update; dropping its updater would too, this
/// makes it independent of when eframe drops the app).
impl Drop for AppWrapper {
    fn drop(&mut self) {
        if let Some(app) = self.app.as_mut() {
            app.exiting();
        }
    }
}

/// What the command line asks for: a project (or media file) to open, and the control channel's port (M9.74).
#[derive(Debug, Default, PartialEq, Eq)]
struct Launch {
    path: Option<PathBuf>,
    control: Option<u16>,
}

impl Launch {
    /// `[PROJECT] [--control <PORT>]`, in any order.
    fn parse(args: impl IntoIterator<Item = std::ffi::OsString>) -> Result<Self, String> {
        let mut launch = Self::default();
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            if arg == "--control" {
                let port = args
                    .next()
                    .and_then(|port| port.to_str().and_then(|port| port.parse::<u16>().ok()))
                    .filter(|port| *port != 0)
                    .ok_or_else(|| "--control needs a port number (1 to 65535)".to_owned())?;
                launch.control = Some(port);
            } else if launch.path.is_none() {
                launch.path = Some(PathBuf::from(arg));
            }
        }
        Ok(launch)
    }
}

/// A crash made to happen, to see what is recorded of it (M6.1360, docs/testing.md): `DISCCRAFT_CRASH`, `panic`, `address`,
/// `stack` or `memory`, and with `panic@5` five seconds after the window opened instead of before it.
fn crash_asked_for(asked: &str) -> Option<(Crash, Option<Duration>)> {
    let (crash, seconds) = match asked.split_once('@') {
        Some((crash, seconds)) => (crash, Some(seconds.trim().parse().ok()?)),
        None => (asked, None),
    };
    Some((
        Crash::named(crash.trim())?,
        seconds.map(Duration::from_secs),
    ))
}

/// What `DISCCRAFT_CRASH` asks for.
fn crash_in_the_environment() -> Option<(Crash, Option<Duration>)> {
    crash_asked_for(&std::env::var("DISCCRAFT_CRASH").ok()?)
}

fn main() -> ExitCode {
    // M9.65: on Windows the update helper is a copy of this program started with `--finish-update`: it waits for
    // DiscCraft to exit, installs the update and starts the new DiscCraft.
    #[cfg(windows)]
    {
        let arguments: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
        if let Some(result) =
            craft_update::self_update::finish(&disccraft_ui_egui::UPDATE_APP, &arguments)
        {
            return if result.is_ok() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            };
        }
    }
    // M6.1554: the log of a lost graphics device says how long after the start it was.
    let _ = disccraft_ui_egui::graphics::started();
    // A crash leaves the session log behind (Help ▸ Reveal Log Files… shows the folder).
    install_crash_log();
    if let Some((crash, None)) = crash_in_the_environment() {
        crash.happen();
    }
    let launch = match Launch::parse(std::env::args_os().skip(1)) {
        Ok(launch) => launch,
        Err(error) => {
            use std::io::Write;
            let _ = writeln!(
                std::io::stderr(),
                "DiscCraft: {error}
usage: disccraft [PROJECT] [--control <PORT>]"
            );
            return ExitCode::from(2);
        }
    };
    // M9.72: a DiscCraft already running takes the project (or, without one, just comes to the front); this launch ends.
    // A launch with a control channel (M9.74) keeps its own window: an agent asked for this one.
    if launch.control.is_none() && disccraft_ui_egui::instance::hand_off(launch.path.as_deref()) {
        return ExitCode::SUCCESS;
    }

    // M6.1091: what the window is opened with is looked for first. Without it winit panics, or names no package.
    #[cfg(target_os = "linux")]
    if let Some(missing) = disccraft_platform::window_libraries::missing_for_a_window() {
        use std::io::Write;
        let _ = writeln!(
            std::io::stderr(),
            "DiscCraft cannot open its window.\n{missing}"
        );
        return ExitCode::FAILURE;
    }

    // M6.1545: what a build or a check let go is given back to the system a second or two after, also while the window waits.
    disccraft_platform::give_back_memory_in_time();
    let code = window::run(launch);
    log_the_end();
    code
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::{Crash, Launch, crash_asked_for, crash_in_the_environment};
    use disccraft_ui_egui::install_crash_log;
    use std::path::PathBuf;
    use std::process::{Command, Stdio};
    use std::time::Duration;

    fn parse(args: &[&str]) -> Result<Launch, String> {
        Launch::parse(args.iter().map(std::ffi::OsString::from))
    }

    #[test]
    fn the_command_line_names_a_project_and_a_control_port() {
        assert_eq!(parse(&[]).unwrap(), Launch::default());
        let launch = parse(&["disc.dcproj", "--control", "9886"]).unwrap();
        assert_eq!(launch.path, Some(PathBuf::from("disc.dcproj")));
        assert_eq!(launch.control, Some(9886));
        assert_eq!(parse(&["--control", "9886"]).unwrap().path, None);
        for bad in [
            &["--control"][..],
            &["--control", "0"],
            &["--control", "port"],
            &["--control", "70000"],
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_crash_is_asked_for_by_name() {
        let five = Some(Duration::from_secs(5));
        assert_eq!(crash_asked_for("panic"), Some((Crash::Panic, None)));
        assert_eq!(crash_asked_for("stack@5"), Some((Crash::Stack, five)));
        assert_eq!(crash_asked_for(" memory @ 5"), Some((Crash::Memory, five)));
        for nothing in ["", "1", "panic@", "panic@soon", "@5"] {
            assert_eq!(crash_asked_for(nothing), None, "{nothing:?}");
        }
    }

    /// Not a test of its own: the program that [`crash_record`] starts, which crashes as `DISCCRAFT_CRASH` says.
    #[test]
    fn the_program_that_crashes() {
        if std::env::var_os("DISCCRAFT_CRASH_TRIAL").is_some() {
            install_crash_log();
            crash_in_the_environment().unwrap().0.happen_quietly();
        }
    }

    /// What is in the crash log after a DiscCraft with settings of its own crashed as `crash` says.
    fn crash_record(crash: &str) -> String {
        let home = disccraft_test_support::TempDir::new("crash-log").unwrap();
        let ended = Command::new(std::env::current_exe().unwrap())
            .args(["tests::the_program_that_crashes", "--exact", "--nocapture"])
            .env("DISCCRAFT_CRASH", crash)
            .env("DISCCRAFT_CRASH_TRIAL", "1")
            .envs(
                [
                    "APPDATA",
                    "LOCALAPPDATA",
                    "HOME",
                    "XDG_CONFIG_HOME",
                    "XDG_DATA_HOME",
                ]
                .map(|name| (name, home.path())),
            )
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap();
        assert!(!ended.success(), "{crash}: {ended}");
        crash_logs(home.path())
    }

    fn crash_logs(folder: &std::path::Path) -> String {
        std::fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .map(|path| {
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                if path.is_dir() {
                    crash_logs(&path)
                } else if name.starts_with("crash-") {
                    std::fs::read_to_string(&path).unwrap()
                } else {
                    String::new()
                }
            })
            .collect()
    }

    /// M6.1360: a crash record says which build it is of and where it was, whatever ended the program, and not who used it.
    #[test]
    fn a_crash_leaves_its_places_and_not_the_user() {
        let ends: &[(&str, &str)] = &[
            ("panic", "mid > len (at crates"),
            #[cfg(windows)]
            ("address", "access violation (0xc0000005) at "),
            #[cfg(windows)]
            ("stack", "stack overflow (0xc00000fd) at "),
            #[cfg(windows)]
            ("memory", "no memory: "),
        ];
        let program = std::env::current_exe().unwrap();
        let program = program.file_name().unwrap().to_str().unwrap();
        for (crash, said) in ends {
            let record = crash_record(crash);
            assert_eq!(record.matches("=== DiscCraft ").count(), 1, "{record}");
            assert_eq!(record.matches("\nbuild: DiscCraft ").count(), 1, "{record}");
            assert!(record.contains(said), "{crash}: {record}");
            let places = record.matches(&format!("\n  {program}+0x")).count();
            assert!(places > 3, "{crash}: {record}");
            // (The backtrace names source files in the folder of who built this.)
            if let Some(user) = std::env::var_os(if cfg!(windows) { "USERNAME" } else { "USER" }) {
                let folder = format!("Users\\{}\\", user.to_string_lossy());
                assert!(!record.contains(&folder), "{crash}: {record}");
            }
        }
    }
}
