//! M6.1576: where each of the program's other threads is ([`other_threads`]), for a test that has waited too long for something
//! that does not come: whether a thread waits for a lock, for another thread, or for a file, and where.
//!
//! A thread of its own goes over them. Each in turn is suspended (`SuspendThread`; `GetThreadContext` returns once it is), its
//! calls are followed as for a fault ([`super::faults`]), and it goes on (`ResumeThread`). Windows API documentation: "Taking a
//! Snapshot and Viewing Processes" (Tool Help), `SuspendThread`, `GetThreadContext`, `VirtualQuery`, `GetThreadDescription`.
//! While one is suspended, nothing there asks for memory: it may hold the lock of the heap. Following the calls looks them up
//! in the system's tables of the loaded files' functions, which a thread that loads a file holds for a moment: when the one
//! suspended does, the following waits for it, so the thread that asks lets it go on after [`PATIENCE`].

#![allow(unsafe_code)]

use super::Place;
use super::faults::Registers;
use super::modules::place_of;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree};
use windows::Win32::System::Diagnostics::Debug::{CONTEXT, CONTEXT_FLAGS, GetThreadContext};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows::Win32::System::Memory::{MEM_COMMIT, MEMORY_BASIC_INFORMATION, VirtualQuery};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, GetCurrentThreadId, GetThreadDescription, OpenThread, ResumeThread,
    SuspendThread, THREAD_GET_CONTEXT, THREAD_QUERY_LIMITED_INFORMATION, THREAD_SUSPEND_RESUME,
};

/// The most calls followed in a thread.
const DEEPEST: usize = 256;
/// How long the calls of one thread may take to be followed before it is let go on (a moment, unless it holds what following
/// them needs), and how many times that is done before the rest is not waited for.
const PATIENCE: Duration = Duration::from_secs(2);
const RESCUES: usize = 3;

/// The thread that is suspended now (0: none).
static SUSPENDED: AtomicU32 = AtomicU32::new(0);
/// Held while the calls are followed: of one asker at a time.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// The registers asked of a thread: those the calls are followed by.
#[cfg(target_arch = "x86_64")]
const FULL: CONTEXT_FLAGS = windows::Win32::System::Diagnostics::Debug::CONTEXT_FULL_AMD64;
#[cfg(target_arch = "aarch64")]
const FULL: CONTEXT_FLAGS = windows::Win32::System::Diagnostics::Debug::CONTEXT_FULL_ARM64;

/// The calls under way in one thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadCalls {
    /// The system's number of the thread.
    pub id: u32,
    /// Its name, when it has one.
    pub name: Option<String>,
    /// Its calls, the innermost first: where it is, then for each the call itself, not where it returns to. Empty when the
    /// thread could not be looked at.
    pub places: Vec<Place>,
}

/// The calls under way in each of the program's threads but the one that asks (and the one that follows them), in the system's
/// order of the threads. Each is held for as long as its calls are followed (a moment): one that is stuck stays where it is,
/// and one that is not goes on. Of one let go on before they were followed ([`PATIENCE`]), those found by then.
#[must_use]
pub fn other_threads() -> Vec<ThreadCalls> {
    let _alone = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    // SAFETY: takes nothing.
    let asks = unsafe { GetCurrentThreadId() };
    let (send, found) = channel();
    let follows = std::thread::Builder::new()
        .name("disccraft-threads".to_owned())
        .spawn(move || {
            // SAFETY: neither takes anything.
            let (me, program) = unsafe { (GetCurrentThreadId(), GetCurrentProcessId()) };
            for id in thread_ids(program) {
                if id != me && id != asks && send.send(calls_of(id)).is_err() {
                    break;
                }
            }
        });
    if follows.is_err() {
        return Vec::new();
    }
    let mut all = Vec::new();
    let mut rescues = 0;
    loop {
        match found.recv_timeout(PATIENCE) {
            Ok(calls) => all.push(calls),
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) if rescues < RESCUES => {
                rescues += 1;
                let_go_on(SUSPENDED.load(Ordering::Acquire));
            }
            // (The thread that follows them is left to end on its own.)
            Err(RecvTimeoutError::Timeout) => break,
        }
    }
    all
}

/// M6.1683: the names of the program's threads that have one, for a test: each thread is only asked its name (none is
/// suspended).
#[doc(hidden)]
#[must_use]
pub fn thread_names_for_tests() -> Vec<String> {
    // SAFETY: takes nothing.
    let program = unsafe { GetCurrentProcessId() };
    thread_ids(program)
        .into_iter()
        .filter_map(|id| {
            // SAFETY: opens a thread by its number, for that right; closed when dropped.
            let thread = unsafe { OpenThread(THREAD_QUERY_LIMITED_INFORMATION, false, id) }.ok()?;
            name_of(&Handle(thread))
        })
        .collect()
}

/// Lets the thread `id` go on, which [`followed_suspended`] suspended, while its calls are followed (0: none is suspended).
/// (Resumed when it was not suspended, nothing changes.)
fn let_go_on(id: u32) {
    if id == 0 {
        return;
    }
    // SAFETY: opens a thread by its number, for that right; closed when dropped.
    if let Ok(thread) = unsafe { OpenThread(THREAD_SUSPEND_RESUME, false, id) } {
        let thread = Handle(thread);
        // SAFETY: a thread of this program that the thread that follows the calls suspended once.
        let _ = unsafe { ResumeThread(thread.0) };
    }
}

/// A handle of the system's, closed when dropped.
struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: opened by this module and closed once, here.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// The numbers of the threads of the program `program`.
fn thread_ids(program: u32) -> Vec<u32> {
    // SAFETY: takes a snapshot of the system's threads (the program's number is not looked at for those); closed when dropped.
    let Ok(snapshot) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) }) else {
        return Vec::new();
    };
    let snapshot = Handle(snapshot);
    let mut entry = THREADENTRY32 {
        dwSize: u32::try_from(size_of::<THREADENTRY32>()).unwrap_or(0),
        ..THREADENTRY32::default()
    };
    let mut ids = Vec::new();
    // SAFETY: the entry is writable and says its size, as both ask.
    let mut more = unsafe { Thread32First(snapshot.0, &raw mut entry) }.is_ok();
    while more {
        if entry.th32OwnerProcessID == program {
            ids.push(entry.th32ThreadID);
        }
        // SAFETY: as above.
        more = unsafe { Thread32Next(snapshot.0, &raw mut entry) }.is_ok();
    }
    ids
}

/// The calls of the thread `id` (none when it cannot be opened, or has ended).
fn calls_of(id: u32) -> ThreadCalls {
    let rights = THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_LIMITED_INFORMATION;
    // SAFETY: opens a thread by its number, for those rights; closed when dropped.
    let Ok(thread) = (unsafe { OpenThread(rights, false, id) }) else {
        return ThreadCalls {
            id,
            name: None,
            places: Vec::new(),
        };
    };
    let thread = Handle(thread);
    let name = name_of(&thread);
    let mut found = [0_usize; DEEPEST];
    let count = followed_suspended((id, &thread), &mut found);
    let places = found
        .get(..count)
        .unwrap_or_default()
        .iter()
        .enumerate()
        // (Of the calls, the call itself: the address before the one returned to.)
        .map(|(n, at)| place_of(at.saturating_sub(usize::from(n > 0))))
        .collect();
    ThreadCalls { id, name, places }
}

/// The name the thread was given (`SetThreadDescription`, as Rust names its threads).
fn name_of(thread: &Handle) -> Option<String> {
    // SAFETY: the thread was opened with the right to be asked this; the words are freed below.
    let words = unsafe { GetThreadDescription(thread.0) }.ok()?;
    if words.is_null() {
        return None;
    }
    // SAFETY: Windows gave words that end with a zero.
    let name = unsafe { words.to_string() }.ok();
    // SAFETY: freed once, with the function its documentation says.
    let _ = unsafe { LocalFree(Some(HLOCAL(words.0.cast()))) };
    name.filter(|name| !name.is_empty())
}

/// Suspends the thread `id`, has its calls followed into `found` (the addresses of where it is and of where each call returns
/// to), and lets it go on: how many there are.
fn followed_suspended((id, thread): (u32, &Handle), found: &mut [usize]) -> usize {
    SUSPENDED.store(id, Ordering::Release);
    // SAFETY: a thread of this program other than this one, opened with the right to suspend it; resumed below.
    let count = if unsafe { SuspendThread(thread.0) } == u32::MAX {
        0
    } else {
        let count = followed(thread, found);
        // SAFETY: suspended above, once.
        let _ = unsafe { ResumeThread(thread.0) };
        count
    };
    SUSPENDED.store(0, Ordering::Release);
    count
}

/// The calls of a suspended thread into `found`: nothing here asks for memory.
fn followed(thread: &Handle, found: &mut [usize]) -> usize {
    let mut registers = Registers(CONTEXT {
        ContextFlags: FULL,
        ..CONTEXT::default()
    });
    // SAFETY: the thread was opened with the right to be asked this, and is suspended (this returns once it is); the copy is
    // aligned as it has to be, and says which registers are wanted.
    if unsafe { GetThreadContext(thread.0, &raw mut registers.0) }.is_err() {
        return 0;
    }
    let Some(stack) = stack_of(registers.stack()) else {
        return 0;
    };
    let mut count = 0;
    for into in found.iter_mut() {
        let at = registers.at();
        if at == 0 {
            break;
        }
        *into = at;
        count += 1;
        if !registers.go_to_the_caller(&stack) {
            break;
        }
    }
    count
}

/// Where the stack whose used part goes down to `used` can be read: the memory there that is in use, which goes up to where
/// the stack starts (the part of a stack in use is one stretch of pages of the same kind, those below it are not in use yet).
fn stack_of(used: usize) -> Option<std::ops::Range<usize>> {
    let mut region = MEMORY_BASIC_INFORMATION::default();
    let size = size_of::<MEMORY_BASIC_INFORMATION>();
    // SAFETY: only asks what memory there is at the address, into `region`, of the size told.
    let told = unsafe {
        VirtualQuery(
            Some(std::ptr::with_exposed_provenance(used)),
            &raw mut region,
            size,
        )
    };
    if told == 0 || region.State != MEM_COMMIT {
        return None;
    }
    let low = region.BaseAddress.expose_provenance();
    Some(low..low.saturating_add(region.RegionSize))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::other_threads;
    use std::sync::{Arc, Barrier, Mutex};
    use std::time::Duration;

    /// Waits on `held` (which the test holds), in a function of its own that the calls are found in.
    #[inline(never)]
    fn waits_for_the_lock(held: &Mutex<()>) {
        drop(std::hint::black_box(held.lock()));
    }

    /// A thread that waits for a lock is found by its name, with its calls; the one that asks is not there, and the threads go
    /// on afterwards.
    #[test]
    fn a_thread_that_waits_is_found_where_it_waits() {
        let held = Arc::new(Mutex::new(()));
        let holding = held.lock().unwrap();
        let started = Arc::new(Barrier::new(2));
        let waiter = std::thread::Builder::new()
            .name("disccraft-waits-for-a-lock".to_owned())
            .spawn({
                let (held, started) = (Arc::clone(&held), Arc::clone(&started));
                move || {
                    started.wait();
                    waits_for_the_lock(&held);
                }
            })
            .unwrap();
        started.wait();
        // (Until it waits in the system.)
        std::thread::sleep(Duration::from_millis(200));
        let threads = other_threads();
        let found = threads
            .iter()
            .find(|thread| thread.name.as_deref() == Some("disccraft-waits-for-a-lock"))
            .expect("the thread that waits");
        assert!(found.places.len() >= 3, "{found:?}");
        let program = std::env::current_exe().unwrap();
        let program = program.file_name().unwrap().to_string_lossy().into_owned();
        // In the system's functions first, then in this program's.
        let at_first = found.places.first().and_then(|place| place.file.clone());
        assert!(at_first.is_some_and(|file| file != program), "{found:?}");
        assert!(
            found
                .places
                .iter()
                .any(|place| place.file.as_deref() == Some(program.as_str())),
            "{found:?}"
        );
        // (The thread that asks is not among them.)
        let me = std::thread::current();
        assert!(
            threads
                .iter()
                .all(|thread| thread.name.as_deref() != me.name()),
            "{threads:?}"
        );
        drop(holding);
        waiter.join().unwrap();
    }
}
