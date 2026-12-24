//! The calls under way as places in the files they are in ([`places`]).

use std::fmt;

/// The most calls told of. (A pass of the window is some 100 deep.)
const DEEPEST: usize = 256;

/// A place in one of the files the program is made of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// The file's name, without its folder. `None`: in no file (code made while the program runs, a jump into nowhere).
    pub file: Option<String>,
    /// How far from where the file starts in memory; without a file, the address.
    pub offset: usize,
}

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let file = self.file.as_deref().unwrap_or("?");
        write!(f, "{file}+0x{:x}", self.offset)
    }
}

/// The calls under way in this thread, the innermost first: for each the call itself, not where it returns to (that is
/// the next instruction, which can belong to another line).
#[must_use]
pub fn places() -> Vec<Place> {
    imp::returns()
        .into_iter()
        .filter_map(|address| address.checked_sub(1))
        .map(place_of)
        .collect()
}

/// The file `address` is in, and how far into it.
pub(super) fn place_of(address: usize) -> Place {
    match imp::file_of(address) {
        Some((path, start)) => Place {
            // The file's name only: the folder can be the user's.
            file: Some(
                path.rsplit(['/', '\\'])
                    .next()
                    .unwrap_or_default()
                    .to_owned(),
            ),
            offset: address.saturating_sub(start),
        },
        None => Place {
            file: None,
            offset: address,
        },
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod imp {
    use super::DEEPEST;
    use std::ffi::c_void;

    /// `GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT` and `GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS`.
    const FROM_ADDRESS: u32 = 0x2 | 0x4;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn RtlCaptureStackBackTrace(
            skip: u32,
            capture: u32,
            trace: *mut *mut c_void,
            hash: *mut u32,
        ) -> u16;
        fn GetModuleHandleExW(flags: u32, address: *const c_void, module: *mut *mut c_void) -> i32;
        fn GetModuleFileNameW(module: *mut c_void, name: *mut u16, size: u32) -> u32;
    }

    pub(super) fn returns() -> Vec<usize> {
        let mut trace = [std::ptr::null_mut(); DEEPEST];
        let room = u32::try_from(trace.len()).unwrap_or(0);
        // SAFETY: `trace` is writable for the number of addresses told, and the hash may be left out.
        let count =
            unsafe { RtlCaptureStackBackTrace(0, room, trace.as_mut_ptr(), std::ptr::null_mut()) };
        trace
            .iter()
            .take(usize::from(count))
            .map(|at| *at as usize)
            .collect()
    }

    pub(super) fn file_of(address: usize) -> Option<(String, usize)> {
        let mut module = std::ptr::null_mut();
        // SAFETY: with `FROM_ADDRESS` the second argument is only looked for among the loaded files, never read; `module`
        // is writable. The file is not kept loaded, and its handle is used below as a number and for its name.
        let found = unsafe {
            GetModuleHandleExW(
                FROM_ADDRESS,
                std::ptr::without_provenance(address),
                &raw mut module,
            )
        };
        if found == 0 || module.is_null() {
            return None;
        }
        let mut name = [0_u16; 1024];
        // SAFETY: `name` is writable for the number of characters told; a handle of a file unloaded since makes the
        // function fail.
        let length = unsafe { GetModuleFileNameW(module, name.as_mut_ptr(), 1024) };
        let name = name.get(..usize::try_from(length).ok()?)?;
        Some((String::from_utf16_lossy(name), module as usize))
    }
}

#[cfg(unix)]
#[allow(unsafe_code)]
mod imp {
    use super::DEEPEST;
    use std::ffi::{CStr, c_char, c_int, c_void};

    /// `Dl_info` of `dlfcn.h`.
    #[repr(C)]
    struct DlInfo {
        file: *const c_char,
        start: *mut c_void,
        symbol: *const c_char,
        address: *mut c_void,
    }

    unsafe extern "C" {
        fn dladdr(address: *const c_void, info: *mut DlInfo) -> c_int;
    }

    type Step = extern "C" fn(*mut c_void, *mut c_void) -> c_int;

    // The unwinder every Rust program has (Itanium C++ ABI, exception handling, 1.6).
    unsafe extern "C" {
        fn _Unwind_Backtrace(step: Step, argument: *mut c_void) -> c_int;
        fn _Unwind_GetIP(context: *mut c_void) -> usize;
    }

    /// `_URC_NO_REASON` (go on) and `_URC_END_OF_STACK`.
    const GO_ON: c_int = 0;
    const ENOUGH: c_int = 5;

    extern "C" fn step(context: *mut c_void, argument: *mut c_void) -> c_int {
        // SAFETY: `argument` is the vector `returns` gave `_Unwind_Backtrace`, which nothing else uses meanwhile.
        let into = unsafe { &mut *argument.cast::<Vec<usize>>() };
        if into.len() == DEEPEST {
            return ENOUGH;
        }
        // SAFETY: `context` is the unwinder's own, valid during this call.
        into.push(unsafe { _Unwind_GetIP(context) });
        GO_ON
    }

    pub(super) fn returns() -> Vec<usize> {
        // (Room for all of them, so that the walk itself asks for no memory.)
        let mut into: Vec<usize> = Vec::with_capacity(DEEPEST);
        // SAFETY: `step` takes `into` back as the type given here, and is called only until the function returns.
        let _ = unsafe { _Unwind_Backtrace(step, (&raw mut into).cast()) };
        into
    }

    pub(super) fn file_of(address: usize) -> Option<(String, usize)> {
        let mut info = DlInfo {
            file: std::ptr::null(),
            start: std::ptr::null_mut(),
            symbol: std::ptr::null(),
            address: std::ptr::null_mut(),
        };
        // SAFETY: the address is only looked for among the loaded files, never read; `info` is writable.
        let found = unsafe { dladdr(std::ptr::without_provenance(address), &raw mut info) };
        if found == 0 || info.file.is_null() || info.start.is_null() {
            return None;
        }
        // SAFETY: `dladdr` answered with the file's name, a C string that stays while the file is loaded; this program
        // unloads none.
        let file = unsafe { CStr::from_ptr(info.file) };
        Some((file.to_string_lossy().into_owned(), info.start as usize))
    }
}

#[cfg(not(any(windows, unix)))]
mod imp {
    pub(super) fn returns() -> Vec<usize> {
        Vec::new()
    }

    pub(super) fn file_of(_: usize) -> Option<(String, usize)> {
        None
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::{Place, place_of, places};

    #[test]
    fn a_place_is_a_file_and_how_far_into_it() {
        let place = Place {
            file: Some("disccraft.exe".to_owned()),
            offset: 0x1a_2b3c,
        };
        assert_eq!(place.to_string(), "disccraft.exe+0x1a2b3c");
        assert_eq!(place_of(8).to_string(), "?+0x8");
    }

    /// This test's calls are in its own program, wherever it is loaded; a function is as far into it each time.
    #[test]
    fn the_calls_under_way_are_places_in_this_program() {
        let program = std::env::current_exe().unwrap();
        let program = program.file_name().unwrap().to_str().unwrap();
        let places = places();
        assert!(places.len() > 3, "{places:?}");
        let first = places.first().unwrap();
        assert_eq!(first.file.as_deref(), Some(program), "{places:?}");
        let here = the_calls_under_way_are_places_in_this_program as fn() as usize;
        assert_eq!(place_of(here).file.as_deref(), Some(program));
        // The innermost calls are in this crate's code, near this function.
        assert!(
            places
                .iter()
                .any(|place| place.offset.abs_diff(place_of(here).offset) < 0x1_0000)
        );
        // No folder.
        assert!(places.iter().all(|place| {
            place
                .file
                .as_deref()
                .is_none_or(|file| !file.contains(['/', '\\']))
        }));
    }
}
