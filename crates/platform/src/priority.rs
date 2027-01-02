//! M6.1054: conversions that use all of the processor leave the rest of the computer usable: while they run, DiscCraft's
//! threads come after the other programs', and those of its window and of what plays in it before its own others.
//!
//! Windows: `SetPriorityClass` with `BELOW_NORMAL_PRIORITY_CLASS`, and `SetThreadPriority` with `THREAD_PRIORITY_HIGHEST`, which
//! in a program of that class is as high as another program's usual one (kernel32, as the Windows API documentation describes
//! them). Elsewhere nothing is done: a program there may lower its priority but not raise it again.
//!
//! M6.1342: Windows also judges by itself which programs to slow down to save power, unless a program says; one that is slowed
//! down gets only the slower processors of a computer that has two kinds. [`full_speed`] says for a program that it is not to
//! be (`SetProcessInformation` with `ProcessPowerThrottling`, the execution speed's throttling turned off: the "HighQoS" of
//! the documentation).
//!
//! M6.1350: DiscCraft itself is one of them as soon as its window, or the console it runs in, is minimized or behind
//! another: measured on Windows 11, on mains power, hardly any of a build's work ran on the faster processors then, and it
//! took from 1.3 to over 3 times as long. [`at_full_speed`] says so for DiscCraft while something runs that the user started
//! and waits for, on battery too: it is over sooner, and a disc being written must not run out of data. What DiscCraft
//! prepares by itself is left to Windows, and so is everything when nothing runs.

use std::sync::{Mutex, PoisonError};

/// Lets the program's threads come after other programs' from now on, or no longer: whether the system took it. A priority
/// that somebody gave the program, in the Task Manager, stays.
pub fn give_way(yes: bool) -> bool {
    imp::give_way(yes)
}

/// Has the calling thread, the window's, come before the program's others from now on, or no longer.
pub fn raise_this_thread(yes: bool) {
    imp::raise_this_thread(yes);
}

/// Has the threads that decode what plays in the window ([`disccraft_transcode::front`]) come before the program's others. To
/// be called before anything plays.
pub fn decode_what_is_shown_first() {
    disccraft_transcode::front::set_raise(|| raise_this_thread(true));
    disccraft_transcode::front::set_raise_started(raise_thread);
}

/// M6.1698: has `thread`, which plays or shows, come before the program's others from now on, from another thread: before
/// it first runs, when it was just started.
fn raise_thread(thread: &std::thread::JoinHandle<()>) {
    imp::raise_thread(thread);
}

/// Has the system not slow the program with the number `process` (the system's process id) down to save power from now on:
/// whether it took it (Windows). The programs that program starts are not included.
pub fn full_speed(process: u32) -> bool {
    imp::full_speed(process)
}

/// How many [`FullSpeed`]s there are, and whether the first of them turned the throttling off.
static AT_FULL_SPEED: Mutex<(usize, bool)> = Mutex::new((0, false));

/// While one is there the system does not slow DiscCraft down to save power: [`at_full_speed`].
#[derive(Debug)]
#[must_use = "it lasts as long as this is kept"]
pub struct FullSpeed(());

/// Has the system not slow DiscCraft down to save power until what this gives, and every other one there is, is dropped
/// (Windows; however the work ends: a panic drops it too); then the system judges by itself again. To be held by the work
/// itself, on its thread. What somebody chose for the program, the Task Manager's efficiency mode, stays.
pub fn at_full_speed() -> FullSpeed {
    let mut held = AT_FULL_SPEED.lock().unwrap_or_else(PoisonError::into_inner);
    if held.0 == 0 {
        held.1 = imp::own_full_speed(true);
    }
    held.0 = held.0.saturating_add(1);
    FullSpeed(())
}

impl Drop for FullSpeed {
    fn drop(&mut self) {
        let mut held = AT_FULL_SPEED.lock().unwrap_or_else(PoisonError::into_inner);
        held.0 = held.0.saturating_sub(1);
        if held.0 == 0 && std::mem::take(&mut held.1) {
            let _ = imp::own_full_speed(false);
        }
    }
}

/// Whether something holds a [`FullSpeed`] now.
pub fn is_at_full_speed() -> bool {
    AT_FULL_SPEED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .0
        > 0
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod imp {
    /// `NORMAL_PRIORITY_CLASS`.
    pub(super) const NORMAL: u32 = 0x0000_0020;
    /// `BELOW_NORMAL_PRIORITY_CLASS`.
    pub(super) const BELOW: u32 = 0x0000_4000;
    /// `THREAD_PRIORITY_NORMAL` and `THREAD_PRIORITY_HIGHEST`.
    pub(super) const USUAL: i32 = 0;
    pub(super) const HIGHEST: i32 = 2;

    /// `PROCESS_SET_INFORMATION`.
    const SET_INFORMATION: u32 = 0x0200;
    /// `ProcessPowerThrottling` of `PROCESS_INFORMATION_CLASS`.
    pub(super) const POWER_THROTTLING: i32 = 4;

    /// `PROCESS_POWER_THROTTLING_STATE`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub(super) struct PowerThrottling {
        /// `PROCESS_POWER_THROTTLING_CURRENT_VERSION`: 1.
        pub(super) version: u32,
        /// What the program decides itself: `PROCESS_POWER_THROTTLING_EXECUTION_SPEED` is 1,
        /// `PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION` (since Windows 11) 4.
        pub(super) control: u32,
        /// Which of those are on.
        pub(super) state: u32,
    }

    /// The execution speed is not to be throttled.
    pub(super) const NOT_THROTTLED: PowerThrottling = PowerThrottling {
        version: 1,
        control: 1,
        state: 0,
    };

    /// The same, said of another program: its timers are not made coarser either. That tells it from what a DiscCraft holds for
    /// itself, which ends sooner: `cargo xtask test` says this of a test program while its first tests run already.
    pub(super) const TOLD_FROM_OUTSIDE: PowerThrottling = PowerThrottling {
        version: 1,
        control: 1 | 4,
        state: 0,
    };

    /// The system judges by itself (as it does until a program says something).
    pub(super) const AS_THE_SYSTEM_JUDGES: PowerThrottling = PowerThrottling {
        version: 1,
        control: 0,
        state: 0,
    };

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, process: u32) -> isize;
        fn CloseHandle(handle: isize) -> i32;
        fn SetProcessInformation(
            process: isize,
            class: i32,
            information: *const PowerThrottling,
            size: u32,
        ) -> i32;
        fn GetProcessInformation(
            process: isize,
            class: i32,
            information: *mut PowerThrottling,
            size: u32,
        ) -> i32;
        fn GetCurrentProcess() -> isize;
        fn GetPriorityClass(process: isize) -> u32;
        fn SetPriorityClass(process: isize, class: u32) -> i32;
        fn GetCurrentThread() -> isize;
        #[cfg(test)]
        fn GetThreadPriority(thread: isize) -> i32;
        fn SetThreadPriority(thread: isize, priority: i32) -> i32;
    }

    pub(super) fn give_way(yes: bool) -> bool {
        let (from, to) = if yes {
            (NORMAL, BELOW)
        } else {
            (BELOW, NORMAL)
        };
        // SAFETY: the handle is a constant that stands for the calling process and is not closed; the functions take it and a
        // documented number by value, and touch nothing of this program's memory.
        unsafe {
            let process = GetCurrentProcess();
            GetPriorityClass(process) == from && SetPriorityClass(process, to) != 0
        }
    }

    pub(super) fn raise_this_thread(yes: bool) {
        // SAFETY: the handle is a constant that stands for the calling thread and is not closed; nothing else is passed but
        // a documented number.
        unsafe {
            SetThreadPriority(GetCurrentThread(), if yes { HIGHEST } else { USUAL });
        }
    }

    pub(super) fn raise_thread(thread: &std::thread::JoinHandle<()>) {
        use std::os::windows::io::AsRawHandle;
        let handle = thread.as_raw_handle() as isize;
        // SAFETY: the handle is the thread's own, which `thread` keeps open while it is borrowed here (also after the thread
        // ended); nothing else is passed but a documented number.
        unsafe {
            SetThreadPriority(handle, HIGHEST);
        }
    }

    /// The priority of `thread` (`THREAD_PRIORITY_*`).
    #[cfg(test)]
    pub(super) fn priority_of(thread: &std::thread::JoinHandle<()>) -> i32 {
        use std::os::windows::io::AsRawHandle;
        let handle = thread.as_raw_handle() as isize;
        // SAFETY: as in `raise_thread`; the function only reads the thread's priority.
        unsafe { GetThreadPriority(handle) }
    }

    /// The size of a [`PowerThrottling`], as the functions take it.
    const SIZE: u32 = size_of::<PowerThrottling>() as u32;

    pub(super) fn full_speed(process: u32) -> bool {
        // SAFETY: the handle is the one just opened (0 when it could not be) and is closed once; the structures are
        // constants of the size given, and only read during the calls.
        unsafe {
            let handle = OpenProcess(SET_INFORMATION, 0, process);
            if handle == 0 {
                return false;
            }
            // (Windows 10 does not know of the timers.)
            let set = [TOLD_FROM_OUTSIDE, NOT_THROTTLED]
                .iter()
                .any(|told| SetProcessInformation(handle, POWER_THROTTLING, told, SIZE) != 0);
            CloseHandle(handle);
            set
        }
    }

    /// Turns this program's throttling off, or leaves it to the system again: whether it did. Only from the other of the two:
    /// what somebody else chose stays.
    pub(super) fn own_full_speed(yes: bool) -> bool {
        let (from, to) = if yes {
            (AS_THE_SYSTEM_JUDGES, NOT_THROTTLED)
        } else {
            (NOT_THROTTLED, AS_THE_SYSTEM_JUDGES)
        };
        // SAFETY: the handle is a constant that stands for the calling process and is not closed; the structure is a constant
        // of the size given, and only read during the call.
        throttling() == from
            && unsafe {
                SetProcessInformation(GetCurrentProcess(), POWER_THROTTLING, &to, SIZE) != 0
            }
    }

    /// What was decided of this program's power throttling.
    pub(super) fn throttling() -> PowerThrottling {
        let mut state = PowerThrottling {
            version: 1,
            ..PowerThrottling::default()
        };
        // SAFETY: the handle is a constant that stands for the calling process; the structure is this function's own, of the
        // size given, and filled in during the call.
        unsafe {
            GetProcessInformation(GetCurrentProcess(), POWER_THROTTLING, &mut state, SIZE);
        }
        state
    }

    /// The program's class and the calling thread's priority in it.
    #[cfg(test)]
    pub(super) fn now() -> (u32, i32) {
        // SAFETY: as in `give_way`.
        unsafe {
            (
                GetPriorityClass(GetCurrentProcess()),
                GetThreadPriority(GetCurrentThread()),
            )
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub(super) fn give_way(_yes: bool) -> bool {
        false
    }

    pub(super) fn raise_this_thread(_yes: bool) {}

    pub(super) fn raise_thread(_thread: &std::thread::JoinHandle<()>) {}

    pub(super) fn full_speed(_process: u32) -> bool {
        false
    }

    pub(super) fn own_full_speed(_yes: bool) -> bool {
        false
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::{
        at_full_speed, full_speed, give_way, imp, is_at_full_speed, raise_this_thread, raise_thread,
    };

    /// M6.1342: the execution speed's throttling is turned off for the program asked for; there is none with the number 0.
    #[test]
    fn a_program_is_not_throttled_any_more() {
        assert!(full_speed(std::process::id()));
        let told = imp::throttling();
        assert!(told.control & 1 == 1 && told.state == 0, "{told:?}");
        assert!(!full_speed(0));
    }

    /// M6.1350: DiscCraft's own throttling is off while any work holds it off, and the system's to judge after the last, also
    /// when that ends with a panic; what somebody chose for the program before stays. In a program of its own: the state is
    /// the whole program's, the other tests hold it too, and `cargo xtask test` turns it off from outside.
    #[test]
    fn the_throttling_is_off_while_something_asks_for_full_speed() {
        const ALONE: &str = "DISCCRAFT_TEST_FULL_SPEED";
        if std::env::var_os(ALONE).is_none() {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "--nocapture"])
                .arg("priority::tests::the_throttling_is_off_while_something_asks_for_full_speed")
                .env(ALONE, "1")
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&output.stdout).into_owned();
            assert!(output.status.success(), "{said}");
            assert!(said.contains("1 passed"), "{said}");
            return;
        }
        assert_eq!(imp::throttling().control, 0);
        let first = at_full_speed();
        assert_eq!(imp::throttling(), imp::NOT_THROTTLED);
        let second = std::thread::spawn(at_full_speed).join().unwrap();
        drop(first);
        assert_eq!(imp::throttling(), imp::NOT_THROTTLED);
        assert!(is_at_full_speed());
        drop(second);
        assert_eq!(imp::throttling(), imp::AS_THE_SYSTEM_JUDGES);
        assert!(!is_at_full_speed());

        let failed = std::panic::catch_unwind(|| {
            let _held = at_full_speed();
            assert_eq!(imp::throttling(), imp::AS_THE_SYSTEM_JUDGES, "on purpose");
        });
        assert!(failed.is_err());
        assert_eq!(imp::throttling(), imp::AS_THE_SYSTEM_JUDGES);

        // Turned off from outside, while the work goes on (as `cargo xtask test` does) or before it: it stays off after it.
        let held = at_full_speed();
        assert!(full_speed(std::process::id()));
        let told = imp::throttling();
        drop(held);
        if told == imp::TOLD_FROM_OUTSIDE {
            assert_eq!(imp::throttling(), told);
        }
        assert!(full_speed(std::process::id()));
        drop(at_full_speed());
        assert_eq!(imp::throttling(), told);
    }

    #[test]
    fn the_program_gives_way_and_its_window_does_not() {
        if imp::now().0 != imp::NORMAL {
            return;
        }
        assert!(!give_way(false), "it did not give way before");
        raise_this_thread(true);
        assert!(give_way(true));
        assert_eq!(imp::now(), (imp::BELOW, imp::HIGHEST));
        let other = std::thread::spawn(imp::now).join().ok();
        assert_eq!(other, Some((imp::BELOW, imp::USUAL)));
        assert!(!give_way(true), "once");
        raise_this_thread(false);
        assert!(give_way(false));
        assert_eq!(imp::now(), (imp::NORMAL, imp::USUAL));
    }

    /// M6.1698: a thread that was just started comes first, raised by the thread that started it.
    #[test]
    fn a_thread_is_raised_by_the_one_that_started_it() {
        let (go, wait) = std::sync::mpsc::channel::<()>();
        let (tell, told) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || {
            let _ = wait.recv();
            let _ = tell.send(imp::now().1);
        });
        assert_eq!(imp::priority_of(&thread), imp::USUAL);
        raise_thread(&thread);
        assert_eq!(imp::priority_of(&thread), imp::HIGHEST);
        go.send(()).unwrap();
        assert_eq!(told.recv().unwrap(), imp::HIGHEST);
        thread.join().unwrap();
    }
}
