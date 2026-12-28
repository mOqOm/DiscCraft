//! The capacity estimate, the project check and the transcode status after an edit (M6.671), worked out on a
//! snapshot of the project on a thread of their own. On the window's thread they took a few hundred milliseconds
//! after every edit (the estimate alone twice: the check measures the capacity too), so each edit, chapter, trim or
//! undo held the window that long. The window keeps showing what it had until the answers come, and is drawn again
//! then; an edit made meanwhile is worked out after them, so what is shown once the edits stop is for the project as
//! it is. M6.1376: so is what the user asks for (Refresh Usage, Check Project), which was worked out at once and held the
//! window almost four seconds in a project of 2,000 clips; it is said in the status bar when it comes. (The check before a
//! build is still worked out at once: the build waits for it.)

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

use disccraft_project::Project;
use serde_json::{Value, json};

/// What a job works out: the estimate, the check, and the transcode status with its parameters.
#[derive(Clone, Default)]
pub(crate) struct Want {
    pub(crate) usage: bool,
    pub(crate) check: bool,
    pub(crate) transcode: Option<Value>,
    /// M6.1616: the lower rates a build again to fit gave the project are taken back first (`disc.forgetFit`).
    pub(crate) forget_fit: bool,
    /// The job starts once this is no longer set, or after a minute (a test holds it, to see that the window goes on).
    pub(crate) hold: Option<Arc<AtomicBool>>,
}

impl Want {
    pub(crate) fn any(&self) -> bool {
        self.usage || self.check || self.transcode.is_some() || self.forget_fit
    }
}

/// The answers of `disc.usage`, `project.check` and `asset.transcodeStatus`, for those asked.
#[derive(Default)]
pub(crate) struct Answers {
    pub(crate) usage: Option<Result<Value, String>>,
    pub(crate) check: Option<Result<Value, String>>,
    pub(crate) transcode: Option<Result<Value, String>>,
}

/// A job running.
pub(crate) struct Job {
    /// What it works out (asked again when it is given up).
    pub(crate) want: Want,
    answers: mpsc::Receiver<Answers>,
}

impl Job {
    /// The answers when they are ready (`block`: waits for them); `Some(None)` when the job ended without any.
    pub(crate) fn answers(&self, block: bool) -> Option<Option<Answers>> {
        if block {
            return Some(self.answers.recv().ok());
        }
        match self.answers.try_recv() {
            Ok(answers) => Some(Some(answers)),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(None),
        }
    }
}

/// Starts working out `want` for `project` (saved at `path`) on a thread of its own; the window is drawn again when
/// the answers are ready.
pub(crate) fn start(
    project: Project,
    path: Option<PathBuf>,
    want: Want,
    ctx: &egui::Context,
) -> Job {
    #[cfg(test)]
    STARTED.set(STARTED.get().saturating_add(1));
    let (send, answers) = mpsc::channel();
    let asked = want.clone();
    let ctx = ctx.clone();
    let spawned = std::thread::Builder::new()
        .name("disccraft-refresh".to_string())
        .spawn(move || {
            let started = std::time::Instant::now();
            let is_held = || (asked.hold.as_ref()).is_some_and(|hold| hold.load(Ordering::Acquire));
            while is_held() && started.elapsed().as_secs() < 60 {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            let _ = send.send(work(project, path, &asked));
            ctx.request_repaint();
        });
    if let Err(error) = spawned {
        // No thread: the answers say so, and the edit after the next asks again.
        let (send, answers) = mpsc::channel();
        let _ = send.send(failed(&want, &error.to_string()));
        return Job { want, answers };
    }
    Job { want, answers }
}

/// The answers for `want`, from a session of its own holding the snapshot (a panic is an answer that says so).
fn work(project: Project, path: Option<PathBuf>, want: &Want) -> Answers {
    let worked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        // M6.1431: one look at the files for the three, which ask the same of the project (what the build leaves off the
        // disc, found once): the estimate and the check each found it, 10 to 30 seconds for 1,000 timelines.
        let _look = disccraft_engine::OneLook::new();
        let mut session = disccraft_engine::Session::new();
        session.project = project;
        session.path = path;
        if want.forget_fit {
            let _ = session.execute("disc.forgetFit", &json!({}));
        }
        Answers {
            usage: want
                .usage
                .then(|| session.execute("disc.usage", &json!({}))),
            check: want
                .check
                .then(|| session.execute("project.check", &json!({}))),
            transcode: want
                .transcode
                .as_ref()
                .map(|params| session.execute("asset.transcodeStatus", params)),
        }
    }));
    worked.unwrap_or_else(|_| failed(want, "the check of the project stopped unexpectedly"))
}

#[cfg(test)]
thread_local! {
    /// M6.1441: how many jobs this thread (a window's) has started.
    static STARTED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// M6.1441, for tests: how many jobs this thread (a window's) has started ([`start`]).
#[cfg(test)]
pub(crate) fn started() -> u32 {
    STARTED.get()
}

/// Answers that all say `error`.
fn failed(want: &Want, error: &str) -> Answers {
    Answers {
        usage: want.usage.then(|| Err(error.to_string())),
        check: want.check.then(|| Err(error.to_string())),
        transcode: want.transcode.as_ref().map(|_| Err(error.to_string())),
    }
}
