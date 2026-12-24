//! M6.1342: how long a thread has had a processor. The tests that press everything in the window (the UI sweep) are
//! limited by it: on a busy machine a thread waits for a processor longer than it has one, and the clock on the wall says
//! nothing of what the thread did.
//!
//! Windows: `GetThreadTimes` (kernel32, as the Windows API documentation describes it). Linux: the first number of
//! `/proc/thread-self/schedstat`, the nanoseconds the thread ran (the kernel's Documentation/scheduler/sched-stats). On
//! other systems it is not told.

use std::time::Duration;

/// The processor time of the calling thread since it started; `None` where the system does not say it.
pub fn of_this_thread() -> Option<Duration> {
    imp::of_this_thread()
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod imp {
    use std::time::Duration;

    /// `FILETIME`: 100 ns, in two halves.
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct FileTime {
        low: u32,
        high: u32,
    }

    impl FileTime {
        fn duration(self) -> Duration {
            let hundreds = (u64::from(self.high) << 32) | u64::from(self.low);
            Duration::from_nanos(hundreds.saturating_mul(100))
        }
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThread() -> isize;
        fn GetThreadTimes(
            thread: isize,
            created: *mut FileTime,
            ended: *mut FileTime,
            kernel: *mut FileTime,
            user: *mut FileTime,
        ) -> i32;
    }

    pub(super) fn of_this_thread() -> Option<Duration> {
        let mut times = [FileTime::default(); 4];
        let [created, ended, kernel, user] = &mut times;
        // SAFETY: the handle is a constant that stands for the calling thread and is not closed; the four pointers are to
        // FILETIMEs of this function's own, which the call fills in and does not keep.
        let told = unsafe { GetThreadTimes(GetCurrentThread(), created, ended, kernel, user) };
        let [_, _, kernel, user] = times;
        (told != 0).then(|| kernel.duration().saturating_add(user.duration()))
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use std::time::Duration;

    pub(super) fn of_this_thread() -> Option<Duration> {
        let text = std::fs::read_to_string("/proc/thread-self/schedstat").ok()?;
        let nanos = text.split_whitespace().next()?.parse().ok()?;
        Some(Duration::from_nanos(nanos))
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod imp {
    pub(super) fn of_this_thread() -> Option<std::time::Duration> {
        None
    }
}

#[cfg(all(test, any(windows, target_os = "linux")))]
mod tests {
    use super::of_this_thread;
    use std::time::{Duration, Instant};

    /// M6.1342: a thread that computes uses its time, one that waits does not.
    #[test]
    fn a_thread_that_waits_uses_no_time() {
        // (A kernel built without the scheduler's statistics does not say it.)
        let Some(before) = of_this_thread() else {
            return;
        };
        std::thread::sleep(Duration::from_millis(300));
        let waited = of_this_thread().map(|now| now.saturating_sub(before));
        assert!(
            waited.is_some_and(|waited| waited < Duration::from_millis(200)),
            "{waited:?}"
        );
        // Until it has computed for 100 ms, however long it waits for a processor.
        let started = Instant::now();
        let mut sum = 0_u64;
        while of_this_thread().is_some_and(|now| now < before + Duration::from_millis(100)) {
            for n in 0..10_000_u64 {
                sum = std::hint::black_box(sum.wrapping_add(n));
            }
            assert!(
                started.elapsed() < disccraft_test_support::LONGEST_WAIT,
                "it did not count"
            );
        }
        assert!(started.elapsed() >= Duration::from_millis(50));
    }
}
