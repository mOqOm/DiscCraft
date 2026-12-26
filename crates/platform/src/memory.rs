//! How much memory the computer has (Encore's Preferences ▸ Memory shows "Installed RAM").
//!
//! Windows: `GlobalMemoryStatusEx` (kernel32; the `MEMORYSTATUSEX` structure of the Windows API documentation).
//! Linux: `MemTotal` and `MemAvailable` of `/proc/meminfo`. macOS: `sysctl -n hw.memsize` and what `vm_stat` tells, asked of the
//! system's own tools so that no foreign function is called there.
//!
//! M6.1545: and what the programs' allocator gives back of it ([`give_back_memory_in_time`]).

use std::time::Duration;

/// The physical memory installed, in bytes; `None` when the system does not tell.
#[must_use]
pub fn installed_memory_bytes() -> Option<u64> {
    let (total, _) = imp::memory()?;
    (total > 0).then_some(total)
}

/// M6.1054: the physical memory installed and what is free of it now, in bytes; `None` when the system does not tell.
fn memory() -> Option<(u64, u64)> {
    imp::memory()
}

/// M6.1050, M6.1054: lets the conversions ask how much memory there is: those at a time are to leave enough of it, also of what
/// is free when they begin. So are the pictures decoded ahead for them (M6.1053).
pub fn bound_transcodes_by_memory() {
    disccraft_transcode::set_memory(memory);
}

/// M6.1545: how long the thread that has the allocator give back memory waits at first, and while the program's memory
/// changes.
const GIVE_BACK_FIRST: Duration = Duration::from_secs(1);

/// M6.1545: how long it waits at most, doubling the wait each time the memory has not changed since the last time.
const GIVE_BACK_LONGEST: Duration = Duration::from_secs(8);

/// M6.1545: changes of the memory smaller than this are taken for no change (on Windows the figure is the whole program's).
const GIVE_BACK_CHANGE: usize = 1 << 20;

/// M6.1545: has the programs' allocator (mimalloc, M6.500) give the system back the memory a job let go, a second or two
/// after, also when the program does nothing more. mimalloc keeps the memory freed for a second (its purge delay) in case
/// it is asked for again, and gives it back when it frees memory next after that: a program that did nothing after a build
/// or a check kept as much as the job had used at its most until the next job (on the PC it was measured on, 9.6 GB after
/// the build of a Blu-ray of ten titles with 4,500 subtitles each, now 0.12 GB). A thread asks it again and again: it gives
/// back only what has been free for that second, so the memory a job frees and asks for again goes on being reused as
/// before. It asks once a second ([`GIVE_BACK_FIRST`]) while the program's memory changes, and waits twice as long each
/// time it has not changed, up to [`GIVE_BACK_LONGEST`]: a program that waits asks it seldom. To ask takes a few
/// microseconds when there is nothing to give back (some 80 ms to give back a gigabyte, on this thread).
pub fn give_back_memory_in_time() {
    let _ = std::thread::Builder::new()
        .name("disccraft-give-back".to_owned())
        .spawn(|| {
            let mut wait = GIVE_BACK_FIRST;
            let mut held = allocator::committed();
            loop {
                std::thread::sleep(wait);
                allocator::collect();
                let now = allocator::committed();
                wait = if now.abs_diff(held) < GIVE_BACK_CHANGE {
                    wait.saturating_mul(2).min(GIVE_BACK_LONGEST)
                } else {
                    GIVE_BACK_FIRST
                };
                held = now;
            }
        });
}

/// mimalloc's own functions, of the library that `libmimalloc-sys` builds and links (mimalloc.h of its version 3).
#[allow(unsafe_code)]
mod allocator {
    use libmimalloc_sys as _;

    unsafe extern "C" {
        /// `void mi_collect(bool force)`: frees what the calling thread holds free, and gives the system back what the
        /// allocator has held free for its delay (`force` also the rest, at once).
        fn mi_collect(force: bool);

        /// `void mi_process_info(size_t* elapsed_msecs, size_t* user_msecs, size_t* system_msecs, size_t* current_rss,
        /// size_t* peak_rss, size_t* current_commit, size_t* peak_commit, size_t* page_faults)`: writes each figure
        /// whose pointer is not null.
        fn mi_process_info(
            elapsed_msecs: *mut usize,
            user_msecs: *mut usize,
            system_msecs: *mut usize,
            current_rss: *mut usize,
            peak_rss: *mut usize,
            current_commit: *mut usize,
            peak_commit: *mut usize,
            page_faults: *mut usize,
        );
    }

    pub(super) fn collect() {
        // SAFETY: `mi_collect` takes a plain `bool` and returns nothing; mimalloc lets any thread call it at any time,
        // also one that has asked it for nothing yet, and it reads and writes only its own state, under its own locks.
        unsafe { mi_collect(false) }
    }

    /// The memory the program has committed, in bytes (on Windows the system's figure for the whole program, elsewhere
    /// mimalloc's own count).
    pub(super) fn committed() -> usize {
        let mut commit = 0_usize;
        let none = std::ptr::null_mut();
        // SAFETY: `mi_process_info` writes a `size_t` through each pointer that is not null and keeps none of them; the one
        // given points at `commit`, a `usize` (the size of `size_t`) that lives until the call has returned, and no other
        // reference to it is held meanwhile. Any thread may call it at any time.
        unsafe { mi_process_info(none, none, none, none, none, &raw mut commit, none, none) };
        commit
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod imp {
    /// `MEMORYSTATUSEX`: the sizes are in bytes.
    #[repr(C)]
    struct MemoryStatusEx {
        length: u32,
        memory_load: u32,
        total_phys: u64,
        avail_phys: u64,
        total_page_file: u64,
        avail_page_file: u64,
        total_virtual: u64,
        avail_virtual: u64,
        avail_extended_virtual: u64,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalMemoryStatusEx(buffer: *mut MemoryStatusEx) -> i32;
    }

    pub(super) fn memory() -> Option<(u64, u64)> {
        let mut status = MemoryStatusEx {
            length: u32::try_from(std::mem::size_of::<MemoryStatusEx>()).ok()?,
            memory_load: 0,
            total_phys: 0,
            avail_phys: 0,
            total_page_file: 0,
            avail_page_file: 0,
            total_virtual: 0,
            avail_virtual: 0,
            avail_extended_virtual: 0,
        };
        // SAFETY: `status` is a valid, writable `MEMORYSTATUSEX` whose `dwLength` is its size, as the function
        // requires; the function writes only inside it and keeps no pointer to it.
        let ok = unsafe { GlobalMemoryStatusEx(&raw mut status) };
        (ok != 0).then_some((status.total_phys, status.avail_phys))
    }
}

#[cfg(target_os = "linux")]
mod imp {
    pub(super) fn memory() -> Option<(u64, u64)> {
        let text = std::fs::read_to_string("/proc/meminfo").ok()?;
        let of = |name: &str| {
            let line = text.lines().find(|line| line.starts_with(name))?;
            let kib: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
            kib.checked_mul(1024)
        };
        let total = of("MemTotal:")?;
        // (Not told by kernels before 3.14.)
        Some((total, of("MemAvailable:").unwrap_or(total)))
    }
}

#[cfg(target_os = "macos")]
mod imp {
    fn said(tool: &str, arguments: &[&str]) -> Option<String> {
        let output = std::process::Command::new(tool).args(arguments).output();
        Some(String::from_utf8_lossy(&output.ok()?.stdout).into_owned())
    }

    pub(super) fn memory() -> Option<(u64, u64)> {
        let total = said("/usr/sbin/sysctl", &["-n", "hw.memsize"])?;
        let total = total.trim().parse().ok()?;
        let free = said("/usr/bin/vm_stat", &[]).and_then(|text| super::free_of_vm_stat(&text));
        Some((total, free.unwrap_or(total)))
    }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
mod imp {
    pub(super) fn memory() -> Option<(u64, u64)> {
        None
    }
}

/// What macOS's `vm_stat` says is free, bytes: the pages that nothing is in, and those whose contents can go at once.
#[cfg(any(target_os = "macos", test))]
fn free_of_vm_stat(text: &str) -> Option<u64> {
    // "Mach Virtual Memory Statistics: (page size of 16384 bytes)", "Pages free:                               12345."
    let page = text.split("page size of ").nth(1)?;
    let page: u64 = page.split_whitespace().next()?.parse().ok()?;
    let of = |name: &str| {
        let line = text.lines().find_map(|line| line.strip_prefix(name))?;
        line.trim().trim_end_matches('.').parse::<u64>().ok()
    };
    let pages = of("Pages free:")?
        .saturating_add(of("Pages inactive:").unwrap_or(0))
        .saturating_add(of("Pages speculative:").unwrap_or(0));
    pages.checked_mul(page)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_computer_tells_its_memory() {
        // Every machine the tests run on has between 256 MiB and 64 TiB.
        let bytes = super::installed_memory_bytes();
        assert!(
            bytes.is_some_and(|bytes| (1 << 28..1 << 46).contains(&bytes)),
            "{bytes:?}"
        );
        let memory = super::memory();
        assert!(
            memory.is_some_and(
                |(installed, free)| Some(installed) == bytes && (1..=installed).contains(&free)
            ),
            "{memory:?}"
        );
    }

    /// As macOS's `vm_stat` says it, with numbers of our own.
    #[test]
    fn what_is_free_on_macos_is_read() {
        let text = "Mach Virtual Memory Statistics: (page size of 16384 bytes)\n\
                    Pages free:                               1000.\n\
                    Pages active:                           200000.\n\
                    Pages inactive:                           3000.\n\
                    Pages speculative:                         500.\n\
                    Pages throttled:                             0.\n\
                    Pages wired down:                        70000.\n\
                    Pages purgeable:                            24.\n";
        assert_eq!(super::free_of_vm_stat(text), Some(4500 * 16384));
        assert_eq!(super::free_of_vm_stat("nothing"), None);
    }
}
