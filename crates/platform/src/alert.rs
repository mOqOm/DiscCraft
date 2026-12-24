//! The system's own sound for "this is done" (M6.1144): a long job has ended while nobody looked.
//!
//! Windows: `MessageBeep` (user32), which plays the sound the user's sound scheme has for a notice or an error, and
//! returns before it is heard, as the Windows API documentation describes it. macOS: the alert sound chosen in System
//! Settings, by AppleScript's `beep`. Linux: the desktop's sound theme by `canberra-gtk-play`, where the desktop has that
//! program. Elsewhere, and where the program is missing, nothing is heard.
//!
//! M6.1355: and the system's own question box ([`try_again`]), for when DiscCraft has no window left to ask in (its
//! graphics card stopped and none could be made again).
//! Windows: `MessageBoxW` (user32). macOS: AppleScript's `display alert`. Linux: `zenity`, else `kdialog`, whichever the
//! desktop has.

/// Plays the system's sound for a job that ended: `well`, or with an error. Does not wait for it, and whether anything is
/// heard is not known.
pub fn job_ended(well: bool) {
    imp::play(well);
}

/// Shows `text` in a box of the system's own under `title`, with a button to try again and one to close, and waits for the
/// answer: whether to try again. `None` when the system has no such box (then nobody was asked). `buttons`: what the two
/// say where the system lets a program choose (try again, close); Windows writes its own Retry and Cancel.
pub fn try_again(title: &str, text: &str, buttons: (&str, &str)) -> Option<bool> {
    imp::try_again(title, text, buttons)
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod imp {
    use windows::Win32::System::Diagnostics::Debug::MessageBeep;
    use windows::Win32::UI::WindowsAndMessaging::{
        IDCANCEL, IDRETRY, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONWARNING, MB_RETRYCANCEL,
        MB_SETFOREGROUND, MessageBoxW,
    };
    use windows::core::HSTRING;

    pub(super) fn play(well: bool) {
        let sound = if well {
            MB_ICONINFORMATION
        } else {
            MB_ICONERROR
        };
        // SAFETY: a call without pointers; `sound` is one of the values it documents.
        let _ = unsafe { MessageBeep(sound) };
    }

    pub(super) fn try_again(title: &str, text: &str, _buttons: (&str, &str)) -> Option<bool> {
        let (title, text) = (HSTRING::from(title), HSTRING::from(text));
        // SAFETY: the two strings end with a zero and live until the box is closed, when the call returns; no owner
        // window is given.
        let answer = unsafe {
            MessageBoxW(
                None,
                &text,
                &title,
                MB_RETRYCANCEL | MB_ICONWARNING | MB_SETFOREGROUND,
            )
        };
        // (0: no box could be shown.)
        [(IDRETRY, true), (IDCANCEL, false)]
            .into_iter()
            .find_map(|(button, again)| (answer == button).then_some(again))
    }
}

#[cfg(target_os = "macos")]
mod imp {
    pub(super) fn play(_well: bool) {
        super::run("/usr/bin/osascript", &["-e", "beep"]);
    }

    pub(super) fn try_again(title: &str, text: &str, (again, close): (&str, &str)) -> Option<bool> {
        // (The words are arguments, not part of the script.)
        let output = std::process::Command::new("/usr/bin/osascript")
            .args([
                "-e",
                "on run argv",
                "-e",
                "display alert (item 1 of argv) message (item 2 of argv) as warning buttons {item 4 of argv, item 3 of argv} default button 2",
                "-e",
                "return button returned of result is item 3 of argv",
                "-e",
                "end run",
                title,
                text,
                again,
                close,
            ])
            .stderr(std::process::Stdio::null())
            .output()
            .ok()?;
        match String::from_utf8_lossy(&output.stdout).trim() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        }
    }
}

#[cfg(target_os = "linux")]
mod imp {
    pub(super) fn play(well: bool) {
        // (Names of the freedesktop.org sound theme.)
        let sound: &[&str] = if well {
            &["-i", "complete"]
        } else {
            &["-i", "dialog-error"]
        };
        super::run("canberra-gtk-play", sound);
    }

    pub(super) fn try_again(title: &str, text: &str, (again, close): (&str, &str)) -> Option<bool> {
        let zenity = [
            "--question",
            "--no-markup",
            "--title",
            title,
            "--text",
            text,
            "--ok-label",
            again,
            "--cancel-label",
            close,
        ];
        let kdialog = [
            "--title",
            title,
            "--warningyesno",
            text,
            "--yes-label",
            again,
            "--no-label",
            close,
        ];
        [("zenity", &zenity[..]), ("kdialog", &kdialog[..])]
            .into_iter()
            .find_map(|(program, arguments)| {
                let status = std::process::Command::new(program)
                    .args(arguments)
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status()
                    .ok()?;
                // Both programs: 0 for the first button, 1 for the second and for the box closed; another number when no
                // box could be shown.
                match status.code() {
                    Some(0) => Some(true),
                    Some(1) => Some(false),
                    _ => None,
                }
            })
    }
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
mod imp {
    pub(super) fn play(_well: bool) {}

    pub(super) fn try_again(_title: &str, _text: &str, _buttons: (&str, &str)) -> Option<bool> {
        None
    }
}

/// Runs a program of the system that plays a sound, on a thread that waits for its end. One that is not there is silent.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn run(program: &'static str, arguments: &'static [&'static str]) {
    use std::process::{Command, Stdio};
    let _ = std::thread::spawn(move || {
        let _ = Command::new(program)
            .args(arguments)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    });
}
