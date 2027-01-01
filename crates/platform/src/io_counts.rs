//! M6.1723, for tests: how much the program (all of its threads) has read so far, as the system counts it: the bytes and
//! the readings of files (from its memory of them too), and of devices and pipes. A test that finds what the window's
//! thread reads, also by readers it does not count itself, looks at what one pass of the window adds, once the other
//! threads have settled.
//!
//! Windows: `GetProcessIoCounters` (kernel32, as the Windows API documentation describes it: `ReadTransferCount` and
//! `ReadOperationCount` of its `IO_COUNTERS`). Linux: `rchar` and `syscr` of `/proc/self/io` (the kernel's
//! Documentation/filesystems/proc.rst). On other systems it is not told.

/// What the program has read so far: the bytes, and how many readings; `None` where the system does not say it.
#[doc(hidden)]
#[must_use]
pub fn read_so_far() -> Option<(u64, u64)> {
    imp::read_so_far()
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod imp {
    /// `IO_COUNTERS`.
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct IoCounters {
        read_operations: u64,
        write_operations: u64,
        other_operations: u64,
        read_bytes: u64,
        write_bytes: u64,
        other_bytes: u64,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> isize;
        fn GetProcessIoCounters(process: isize, counters: *mut IoCounters) -> i32;
    }

    pub(super) fn read_so_far() -> Option<(u64, u64)> {
        let mut counters = IoCounters::default();
        // SAFETY: the handle is a constant that stands for this process and is not closed; the pointer is to an
        // IO_COUNTERS of this function's own, which the call fills in and does not keep.
        let told = unsafe { GetProcessIoCounters(GetCurrentProcess(), &raw mut counters) };
        (told != 0).then_some((counters.read_bytes, counters.read_operations))
    }
}

#[cfg(target_os = "linux")]
mod imp {
    pub(super) fn read_so_far() -> Option<(u64, u64)> {
        let text = std::fs::read_to_string("/proc/self/io").ok()?;
        let field = |name: &str| {
            text.lines()
                .find_map(|line| line.strip_prefix(name)?.trim().parse::<u64>().ok())
        };
        Some((field("rchar:")?, field("syscr:")?))
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod imp {
    pub(super) fn read_so_far() -> Option<(u64, u64)> {
        None
    }
}

#[cfg(all(test, any(windows, target_os = "linux")))]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::read_so_far;

    /// M6.1723: a file this program reads adds its bytes and a reading at least.
    #[test]
    fn what_is_read_is_counted() {
        let dir = disccraft_test_support::TempDir::new("io-counts").unwrap();
        let path = dir.join("bytes.bin");
        std::fs::write(&path, vec![7_u8; 3 << 20]).unwrap();
        let before = read_so_far().unwrap();
        let read = std::fs::read(&path).unwrap();
        let after = read_so_far().unwrap();
        assert_eq!(read.len(), 3 << 20);
        assert!(
            after.0 - before.0 >= 3 << 20 && after.1 > before.1,
            "{before:?} {after:?}"
        );
    }
}
