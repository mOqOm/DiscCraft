//! A crash made to happen, to see what is recorded of it ([`Trial`]; docs/testing.md).

/// The ends DiscCraft can be made to come to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trial {
    /// A panic.
    Panic,
    /// A read from an address where nothing is.
    Address,
    /// A function that calls itself until the stack is full.
    Stack,
    /// An allocation no computer has the memory for.
    Memory,
}

impl Trial {
    /// `panic`, `address`, `stack` or `memory`.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        Some(match name {
            "panic" => Self::Panic,
            "address" => Self::Address,
            "stack" => Self::Stack,
            "memory" => Self::Memory,
            _ => return None,
        })
    }

    /// [`Self::happen`] without what Windows does of its own afterwards (a report, a file with the program's memory): for the
    /// tests, which would leave some on the computer each time.
    pub fn happen_quietly(self) {
        #[cfg(windows)]
        no_report();
        self.happen();
    }

    /// Ends the program.
    #[inline(never)]
    pub fn happen(self) {
        match self {
            // (One of the standard library's own: "mid > len".)
            Self::Panic => {
                let _ = std::hint::black_box([0_u8; 0]).split_at(1);
            }
            Self::Address => {
                read_nowhere();
            }
            Self::Stack => {
                fill_the_stack(0);
            }
            Self::Memory => {
                drop(std::hint::black_box(Vec::<u8>::with_capacity(
                    usize::MAX / 4,
                )));
            }
        }
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn no_report() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetErrorMode(mode: u32) -> u32;
    }
    // SAFETY: takes a number, `SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX`, and keeps nothing of the program's.
    let _ = unsafe { SetErrorMode(0x1 | 0x2) };
}

#[allow(unsafe_code)]
#[inline(never)]
fn read_nowhere() -> u8 {
    let nowhere: *const u8 = std::ptr::without_provenance(std::hint::black_box(8));
    // SAFETY: there is none: no program has memory at address 8, and the system ends the one that reads there. That is what
    // this is for; only `Trial::happen` calls it, when `DISCCRAFT_CRASH` asks for it.
    unsafe { nowhere.read_volatile() }
}

#[allow(unconditional_recursion)]
#[inline(never)]
fn fill_the_stack(depth: usize) -> usize {
    let some = std::hint::black_box([depth; 64]);
    fill_the_stack(depth.wrapping_add(1)).wrapping_add(some.len())
}
