//! M6.1545: the memory a job let go is given back to the system in time, also when the program does nothing after it.
//! A program of its own, with the programs' allocator (mimalloc), so that nothing else here asks for memory meanwhile.
#![allow(unsafe_code, clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::ptr::null_mut;
use std::time::{Duration, Instant};

#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

unsafe extern "C" {
    /// mimalloc.h: `void mi_process_info(size_t* elapsed_msecs, size_t* user_msecs, size_t* system_msecs,
    /// size_t* current_rss, size_t* peak_rss, size_t* current_commit, size_t* peak_commit, size_t* page_faults)`;
    /// each of them may be null.
    fn mi_process_info(
        elapsed: *mut usize,
        user: *mut usize,
        system: *mut usize,
        rss: *mut usize,
        peak_rss: *mut usize,
        commit: *mut usize,
        peak_commit: *mut usize,
        faults: *mut usize,
    );
}

const MIB: usize = 1 << 20;

/// The memory the program has committed (on Windows the system's own count, elsewhere mimalloc's).
fn committed() -> usize {
    let mut commit = 0;
    // SAFETY: the one pointer that is not null points to a `usize` that lives through the call, which writes a
    // `size_t` there and keeps no pointer; the null ones mimalloc leaves alone.
    unsafe {
        mi_process_info(
            null_mut(),
            null_mut(),
            null_mut(),
            null_mut(),
            null_mut(),
            &raw mut commit,
            null_mut(),
            null_mut(),
        );
    }
    commit
}

#[test]
fn what_a_job_let_go_is_given_back() {
    disccraft_platform::give_back_memory_in_time();
    let before = committed();
    // As a build's drawn subtitles and a conversion's pictures: a gigabyte in blocks of 128 KiB and pictures of 8 MiB,
    // made and let go on a thread of the job's own, which then ends.
    std::thread::spawn(|| {
        let mut held: Vec<Vec<u8>> = (0..4096).map(|_| vec![1_u8; 128 * 1024]).collect();
        held.extend((0..64).map(|_| vec![1_u8; 8 * MIB]));
        assert_eq!(held.len(), 4160);
    })
    .join()
    .unwrap();
    // mimalloc holds it free for a while, in case it is asked for again...
    let held = committed();
    assert!(
        held > before + 768 * MIB,
        "{} MiB, then {} MiB",
        before / MIB,
        held / MIB
    );
    // ... and gives it back a second or two after, though nothing here asks it for anything more.
    let start = Instant::now();
    let mut now = held;
    while now > before + 256 * MIB && start.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(100));
        now = committed();
    }
    assert!(
        now < before + 256 * MIB,
        "{} MiB, then {} MiB, still {} MiB after {:?}",
        before / MIB,
        held / MIB,
        now / MIB,
        start.elapsed()
    );
}
