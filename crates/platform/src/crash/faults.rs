//! The ends of the program that are no panics, on Windows ([`record_faults`], [`Recording`]).
//!
//! A bad address, a full stack or an instruction the processor does not know ends a program without the panic hook: the
//! window is gone and no log says why. Windows asks the function set with `SetUnhandledExceptionFilter` first
//! (Windows API documentation, "Structured Exception Handling"). It runs in the thread that failed, with whatever is left
//! of its stack (Rust keeps 20 KB for that), so it only notes numbers in memory set aside and wakes a thread that is
//! there from the start. That one follows the calls of the first, which waits, and has the record written. Windows' own
//! report (the event log, Windows Error Reporting) follows as before.
//!
//! When there is no memory, Rust ends the program with a "fail fast", which no function in the program is asked about. So
//! the refused allocation itself is recorded: the program's allocator is wrapped in [`Recording`]. A few things ask for
//! memory they can do without; the record says what was refused, not that the program ended.

#![allow(unsafe_code)]

use super::Place;
use super::modules::place_of;
use std::alloc::{GlobalAlloc, Layout};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;
use windows::Win32::System::Diagnostics::Debug::{
    CONTEXT, EXCEPTION_POINTERS, LPTOP_LEVEL_EXCEPTION_FILTER, RtlCaptureContext,
    RtlLookupFunctionEntry, RtlVirtualUnwind, SetUnhandledExceptionFilter, UNW_FLAG_NHANDLER,
};
use windows::Win32::System::Threading::GetCurrentThreadStackLimits;

/// The most calls followed. (A function that calls itself until the stack is full: who called it first is at the end.)
const DEEPEST: usize = 200_000;
/// How long the thread that failed waits for the record. (Without an end, for the one case where the record needs what
/// that thread holds: the system's loader or its heap.)
const PATIENCE: Duration = Duration::from_secs(5);
/// How often a thread looks whether it is its turn.
const AGAIN: Duration = Duration::from_millis(10);
/// The refused allocations recorded in one run.
const REFUSALS: usize = 5;

const ACCESS_VIOLATION: u32 = 0xc000_0005;
const IN_PAGE_ERROR: u32 = 0xc000_0006;
/// Not one of Windows': a refused allocation.
const NO_MEMORY: u32 = 0;

/// The processor's registers as a thread had them. (Windows wants them at a multiple of 16; the type does not say so.)
#[derive(Clone, Copy)]
#[repr(align(16))]
pub(super) struct Registers(pub(super) CONTEXT);

/// Something other than a panic that ends the program, or is about to.
pub struct Fault {
    /// What happened, and where: `access violation (0xc0000005) at disccraft.exe+0x1a2b3c, reading 0x8`.
    pub what: String,
    registers: Option<Registers>,
    /// Where that thread's stack is.
    stack: std::ops::Range<usize>,
}

/// What the thread that failed notes, in memory set aside for it.
struct Noted {
    /// Someone is noting, or being written about.
    taken: AtomicBool,
    code: AtomicI32,
    address: AtomicUsize,
    /// The first two of the exception's parameters: for a bad address, what was wanted of it (0 to read, 1 to write, 8 to
    /// run it) and which it was; for a refused allocation, its size in the second.
    parameters: [AtomicUsize; 2],
    /// That thread's registers, on its own stack: there as long as it waits.
    registers: AtomicPtr<CONTEXT>,
    stack: [AtomicUsize; 2],
}

static NOTED: Noted = Noted {
    taken: AtomicBool::new(false),
    code: AtomicI32::new(0),
    address: AtomicUsize::new(0),
    parameters: [const { AtomicUsize::new(0) }; 2],
    registers: AtomicPtr::new(std::ptr::null_mut()),
    stack: [const { AtomicUsize::new(0) }; 2],
};

/// How far the record is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    /// Nothing to write.
    Idle,
    /// [`NOTED`] is to be written.
    Noted,
    /// It is written.
    Written,
}

static STEP: Mutex<Step> = Mutex::new(Step::Idle);
static CHANGED: Condvar = Condvar::new();
/// The function that was asked before this one.
static BEFORE: OnceLock<LPTOP_LEVEL_EXCEPTION_FILTER> = OnceLock::new();
static REFUSED: AtomicUsize = AtomicUsize::new(0);

fn step() -> MutexGuard<'static, Step> {
    STEP.lock().unwrap_or_else(PoisonError::into_inner)
}

thread_local! {
    /// This is the thread that writes: what fails here is not recorded, as nobody would write it.
    static WRITER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// From now on, `write` is told of what ends the program without a panic, before it does. `write` runs in a thread of its
/// own while the one that failed waits, at most five seconds. For the program's start; a second call changes nothing.
pub fn record_faults(write: impl Fn(&Fault) + Send + 'static) {
    if BEFORE.get().is_some() {
        return;
    }
    let writer = std::thread::Builder::new()
        .name("crash record".to_owned())
        .spawn(move || {
            WRITER.set(true);
            // Memory this thread keeps, for a record of there being none.
            drop(std::hint::black_box(vec![0_u8; 0x1_0000]));
            loop {
                let mut now = step();
                while *now != Step::Noted {
                    now = CHANGED.wait(now).unwrap_or_else(PoisonError::into_inner);
                }
                drop(now);
                write(&NOTED.read());
                *step() = Step::Written;
                CHANGED.notify_all();
            }
        });
    if writer.is_ok() {
        // SAFETY: `on_fault` is a function of the type asked for, there as long as the program.
        let before = unsafe { SetUnhandledExceptionFilter(Some(on_fault)) };
        let _ = BEFORE.set(before);
    }
}

unsafe extern "system" fn on_fault(pointers: *const EXCEPTION_POINTERS) -> i32 {
    // SAFETY: Windows calls this with the exception's two parts, valid during the call; `as_ref` looks for a null.
    let fault = unsafe { pointers.as_ref() };
    let registers = fault.map_or(std::ptr::null_mut(), |fault| fault.ContextRecord);
    // SAFETY: as above.
    let record = fault.and_then(|fault| unsafe { fault.ExceptionRecord.as_ref() });
    if let Some(record) = record {
        let [first, second, ..] = record.ExceptionInformation;
        NOTED.note(
            record.ExceptionCode.0,
            record.ExceptionAddress as usize,
            [first, second],
            registers,
        );
    }
    match BEFORE.get() {
        // SAFETY: the function Windows named as the one before, called as Windows would.
        Some(Some(before)) => unsafe { before(pointers) },
        // `EXCEPTION_CONTINUE_SEARCH`: what Windows does of its own.
        _ => 0,
    }
}

impl Noted {
    /// Notes what happened to this thread, whose registers were `registers`, and waits until it is written. (Little of the
    /// stack is used: it can be full.)
    fn note(&self, code: i32, address: usize, parameters: [usize; 2], registers: *mut CONTEXT) {
        if WRITER.try_with(std::cell::Cell::get).unwrap_or(false) {
            return;
        }
        // Another thread's is written first: the program is not to end before that.
        let mut left = PATIENCE;
        while self.taken.swap(true, Ordering::AcqRel) {
            let Some(less) = left.checked_sub(AGAIN) else {
                return;
            };
            left = less;
            std::thread::sleep(AGAIN);
        }
        self.code.store(code, Ordering::Relaxed);
        self.address.store(address, Ordering::Relaxed);
        self.registers.store(registers, Ordering::Relaxed);
        let mut stack = [0; 2];
        let [low, high] = &mut stack;
        // SAFETY: both are writable.
        unsafe { GetCurrentThreadStackLimits(low, high) };
        for (into, value) in self.parameters.iter().zip(parameters) {
            into.store(value, Ordering::Relaxed);
        }
        for (into, value) in self.stack.iter().zip(stack) {
            into.store(value, Ordering::Relaxed);
        }
        let mut now = step();
        *now = Step::Noted;
        CHANGED.notify_all();
        let waited = CHANGED.wait_timeout_while(now, PATIENCE, |now| *now != Step::Written);
        if let Ok((mut now, _)) = waited {
            *now = Step::Idle;
        }
        self.taken.store(false, Ordering::Release);
    }

    fn read(&self) -> Fault {
        let [first, second] = self
            .parameters
            .each_ref()
            .map(|n| n.load(Ordering::Relaxed));
        let what = match self.code.load(Ordering::Relaxed).cast_unsigned() {
            NO_MEMORY => format!("no memory: {second} bytes were asked for and refused"),
            code => {
                let place = place_of(self.address.load(Ordering::Relaxed));
                let mut what = format!("{} (0x{code:08x}) at {place}", name(code));
                if matches!(code, ACCESS_VIOLATION | IN_PAGE_ERROR) {
                    let how = match first {
                        0 => "reading",
                        1 => "writing",
                        _ => "running",
                    };
                    what.push_str(&format!(", {how} 0x{second:x}"));
                }
                what
            }
        };
        let [low, high] = self.stack.each_ref().map(|n| n.load(Ordering::Relaxed));
        // SAFETY: the thread that noted them waits for this record, and they are on its stack; `as_ref` looks for a null.
        let registers = unsafe { self.registers.load(Ordering::Relaxed).as_ref() };
        Fault {
            what,
            registers: registers.copied().map(Registers),
            stack: low..high,
        }
    }
}

impl Fault {
    /// The calls that led there, the innermost first. (Following them reads that thread's stack. One that was written over
    /// can end the program here, so the rest of the record goes first.)
    #[must_use]
    pub fn places(&self) -> Vec<Place> {
        let Some(mut registers) = self.registers else {
            return Vec::new();
        };
        let mut places = Vec::new();
        while places.len() < DEEPEST {
            let at = registers.at();
            if at == 0 {
                break;
            }
            // Where it failed; of the other calls, the call itself and not where it returns to.
            let inner = usize::from(!places.is_empty());
            places.push(place_of(at.saturating_sub(inner)));
            if !registers.go_to_the_caller(&self.stack) {
                break;
            }
        }
        places
    }
}

/// An address as the unwinding functions of this processor take it.
#[cfg(target_arch = "x86_64")]
type Address = u64;
#[cfg(target_arch = "aarch64")]
type Address = usize;

impl Registers {
    /// The instruction the thread is at.
    pub(super) fn at(&self) -> usize {
        #[cfg(target_arch = "x86_64")]
        let at = self.0.Rip;
        #[cfg(target_arch = "aarch64")]
        let at = self.0.Pc;
        usize::try_from(at).unwrap_or(0)
    }

    /// Where its stack is used up to.
    pub(super) fn stack(&self) -> usize {
        #[cfg(target_arch = "x86_64")]
        let at = self.0.Rsp;
        #[cfg(target_arch = "aarch64")]
        let at = self.0.Sp;
        usize::try_from(at).unwrap_or(0)
    }

    /// Goes on to the function that called this one, on a thread whose stack is `stack`; `false` when there is none, or it
    /// cannot be known. (Windows documentation, "x64 exception handling" and "Overview of ARM64 ABI conventions".)
    pub(super) fn go_to_the_caller(&mut self, stack: &std::ops::Range<usize>) -> bool {
        let (at, used) = (self.at(), self.stack());
        if !stack.contains(&used) || !used.is_multiple_of(8) {
            return false;
        }
        let Ok(pc) = Address::try_from(at) else {
            return false;
        };
        let mut start: Address = 0;
        // SAFETY: the address is only looked for in the loaded files' tables, and `start` is writable.
        let function = unsafe { RtlLookupFunctionEntry(pc, &raw mut start, None) };
        if function.is_null() {
            // A function that calls nothing and keeps nothing (or a jump to where no function is).
            self.back_from_a_leaf();
        } else {
            let (mut data, mut frame) = (std::ptr::null_mut(), 0);
            // SAFETY: the entry is the one Windows gave for this address and file; the registers are this copy, aligned as
            // they have to be; the stack they point into is another thread's, which waits and so does not change it, and
            // was looked at above.
            let _ = unsafe {
                RtlVirtualUnwind(
                    UNW_FLAG_NHANDLER,
                    start,
                    pc,
                    function,
                    &raw mut self.0,
                    &raw mut data,
                    &raw mut frame,
                    None,
                )
            };
        }
        // (Each caller has used less of the stack; on Arm a leaf's caller as much.)
        self.stack() > used || (self.stack() == used && self.at() != at)
    }

    #[cfg(target_arch = "x86_64")]
    fn back_from_a_leaf(&mut self) {
        // SAFETY: `go_to_the_caller` saw that this is in the stack and aligned; that thread waits.
        self.0.Rip = unsafe { std::ptr::with_exposed_provenance::<u64>(self.stack()).read() };
        self.0.Rsp = self.0.Rsp.saturating_add(8);
    }

    #[cfg(target_arch = "aarch64")]
    fn back_from_a_leaf(&mut self) {
        // SAFETY: the link register is a plain number in every variant of the union.
        self.0.Pc = unsafe { self.0.Anonymous.Anonymous.Lr };
    }
}

/// The exceptions a program ends with (`winnt.h`, `ntstatus.h`).
fn name(code: u32) -> &'static str {
    match code {
        ACCESS_VIOLATION => "access violation",
        IN_PAGE_ERROR => "a file mapped into memory could not be read",
        0xc000_00fd => "stack overflow",
        0xc000_001d => "illegal instruction",
        0xc000_0094 => "integer division by zero",
        0xc000_0409 => "fail fast",
        0xc000_041d => "exception in a window's procedure",
        0x8000_0003 => "breakpoint",
        0xe06d_7363 => "C++ exception",
        _ => "exception",
    }
}

/// An allocator that has a refused allocation recorded, [`record_faults`] once called: what an allocation that cannot be
/// refused ends the program with.
pub struct Recording<A>(pub A);

impl<A> Recording<A> {
    fn seen(memory: *mut u8, size: usize) -> *mut u8 {
        if memory.is_null() {
            refused(size);
        }
        memory
    }
}

#[cold]
#[inline(never)]
fn refused(size: usize) {
    if BEFORE.get().is_some() && REFUSED.fetch_add(1, Ordering::Relaxed) < REFUSALS {
        let mut registers = Registers(CONTEXT::default());
        // SAFETY: writes this thread's registers into the copy, which is aligned as they have to be.
        unsafe { RtlCaptureContext(&raw mut registers.0) };
        NOTED.note(0, 0, [0, size], &raw mut registers.0);
    }
}

// SAFETY: every call goes to `A` as it came, and its answer comes back as it is; `A` keeps `GlobalAlloc`'s promises.
unsafe impl<A: GlobalAlloc> GlobalAlloc for Recording<A> {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller's promises are `A`'s.
        Self::seen(unsafe { self.0.alloc(layout) }, layout.size())
    }

    unsafe fn dealloc(&self, memory: *mut u8, layout: Layout) {
        // SAFETY: the caller's promises are `A`'s, which gave `memory`.
        unsafe { self.0.dealloc(memory, layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller's promises are `A`'s.
        Self::seen(unsafe { self.0.alloc_zeroed(layout) }, layout.size())
    }

    unsafe fn realloc(&self, memory: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        // SAFETY: the caller's promises are `A`'s, which gave `memory`.
        Self::seen(unsafe { self.0.realloc(memory, layout, size) }, size)
    }
}
