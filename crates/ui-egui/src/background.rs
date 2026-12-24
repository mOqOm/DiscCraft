//! M6.753: work done on a thread of its own, then finished on the window's thread.
//!
//! PhotoCraft's PSD writer takes some 30 ms a file on a quiet machine but seconds while a build keeps every processor
//! busy (M6.750), so files written for something the user does (a Library layer set's layers, each a PSD of its own)
//! are written here, and what uses them goes on once they are written.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

use crate::app::DiscCraftApp;

/// How soon the window looks again while work runs on its thread.
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// Work running on a thread of its own: its result to come, and what the window does then.
pub(crate) struct BackgroundJob {
    result: Receiver<Result<(), String>>,
    then: Box<dyn FnOnce(&mut DiscCraftApp)>,
    /// The files it writes (not all there until it is done): new file names pass over them.
    pub(crate) writes: Vec<PathBuf>,
}

impl DiscCraftApp {
    /// Runs `work` (which writes the files `writes`) on a thread of its own, under `catch_unwind`, and `then` on the
    /// window's thread once it is done ([`Self::poll_background`]); a failure is said in the status bar instead. The
    /// headless test window, which waits for reads ([`DiscCraftApp::wait_reads`]), does both at once.
    pub(crate) fn in_background(
        &mut self,
        writes: Vec<PathBuf>,
        work: impl FnOnce() -> Result<(), String> + Send + 'static,
        then: impl FnOnce(&mut Self) + 'static,
    ) {
        if self.wait_reads {
            match work() {
                Ok(()) => then(self),
                Err(error) => self.status = crate::undecoded::error_words(&error),
            }
            return;
        }
        self.on_a_thread(writes, work, then);
    }

    /// As [`Self::in_background`], on a thread of its own in the headless test window too: work that would keep the
    /// window's pass waiting for long there as well (M6.1342: a disc label).
    pub(crate) fn on_a_thread(
        &mut self,
        writes: Vec<PathBuf>,
        work: impl FnOnce() -> Result<(), String> + Send + 'static,
        then: impl FnOnce(&mut Self) + 'static,
    ) {
        let (send, result) = std::sync::mpsc::channel();
        let started = std::thread::Builder::new()
            .name("background".to_owned())
            .spawn(move || {
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work))
                    .unwrap_or_else(|_| Err("internal error while writing files".to_owned()));
                let _ = send.send(outcome);
            });
        match started {
            Ok(_) => self.background.push(BackgroundJob {
                result,
                then: Box::new(then),
                writes,
            }),
            Err(error) => self.status = error.to_string(),
        }
    }

    /// Whether work of the window's runs on threads of its own ([`Self::on_a_thread`], a menu's PSD being written).
    #[cfg(test)]
    pub(crate) fn has_background_work(&self) -> bool {
        !self.background.is_empty() || !self.psd_writes.is_empty()
    }

    /// Finishes the work [`Self::in_background`] started that is done.
    pub(crate) fn poll_background(&mut self, ctx: &egui::Context) {
        if self.background.is_empty() {
            return;
        }
        ctx.request_repaint_after(LOOK_AGAIN);
        let mut done = Vec::new();
        for job in std::mem::take(&mut self.background) {
            match job.result.try_recv() {
                Ok(outcome) => done.push((outcome, job.then)),
                Err(TryRecvError::Empty) => self.background.push(job),
                Err(TryRecvError::Disconnected) => done.push((
                    Err("internal error while writing files".to_owned()),
                    job.then,
                )),
            }
        }
        for (outcome, then) in done {
            match outcome {
                Ok(()) => then(self),
                // (M6.1439: one of DiscCraft's own in the window's language.)
                Err(error) => self.status = crate::undecoded::error_words(&error),
            }
        }
    }
}
