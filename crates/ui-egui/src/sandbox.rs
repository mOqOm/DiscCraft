//! M6.602: the sandbox of the UI sweep (tests that press everything in the window). While it is on, what the app
//! would do outside its own process is not done: no other program is started (Explorer, a Craft app or its command
//! line, the system's default app for a file), no disc is written, no sound is played and GitHub is not asked for
//! updates. What would have happened is noted instead, for the sweep's report. The app never turns it on.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

/// How many sandboxes are open (tests run side by side; each sweep opens its own).
static OPEN: AtomicUsize = AtomicUsize::new(0);
/// What was kept from happening while a sandbox was open, and on which thread (M6.1491: a test's window is drawn on a
/// thread of its own, and tests run side by side).
static NOTED: Mutex<Vec<(std::thread::ThreadId, String)>> = Mutex::new(Vec::new());

/// Whether `what` (a few words: "start PhotoCraft") may go ahead: always in the app; in a sweep it is noted and kept
/// from happening.
pub(crate) fn allows(what: &str) -> bool {
    if OPEN.load(Ordering::SeqCst) == 0 {
        return true;
    }
    if let Ok(mut noted) = NOTED.lock() {
        noted.push((std::thread::current().id(), what.to_owned()));
    }
    false
}

/// An open sandbox: on from [`Sandbox::open`] until it is dropped.
#[cfg(test)]
pub(crate) struct Sandbox(());

#[cfg(test)]
impl Sandbox {
    pub(crate) fn open() -> Self {
        let _ = OPEN.fetch_add(1, Ordering::SeqCst);
        Self(())
    }

    /// What was kept from happening so far (by any open sandbox).
    pub(crate) fn noted() -> Vec<String> {
        let noted = NOTED.lock();
        let noted = noted.iter().flat_map(|noted| noted.iter());
        noted.map(|(_, what)| what.clone()).collect()
    }

    /// M6.1491: how many of [`Self::noted`] were noted on this thread: what this test's window kept from happening,
    /// not another test's beside it.
    pub(crate) fn noted_here() -> usize {
        let here = std::thread::current().id();
        let noted = NOTED.lock();
        let noted = noted.iter().flat_map(|noted| noted.iter());
        noted.filter(|(on, _)| *on == here).count()
    }
}

#[cfg(test)]
impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = OPEN.fetch_sub(1, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::{Sandbox, allows};

    /// M6.602: nothing is kept from happening in the app; in a sandbox it is, and noted.
    #[test]
    fn a_sandbox_keeps_what_it_notes_from_happening() {
        {
            let _sandbox = Sandbox::open();
            assert!(!allows("start the sandbox test's program"));
        }
        assert!(
            Sandbox::noted()
                .iter()
                .any(|what| what == "start the sandbox test's program")
        );
    }
}
