//! M6.1360: where DiscCraft was when it crashed, in words that mean something on another computer.
//!
//! - [`places`]: the calls under way as places in the program's files, `disccraft.exe+0x1a2b3c`: the file, and how far
//!   into it as it is loaded. Neither where the system happened to load it nor the symbols are needed for that, so a
//!   record from a copy without them (`disccraft.pdb` not beside the program, Linux, macOS) still leads to the line:
//!   `cargo xtask symbolicate` looks the places up in the symbols kept with the release.
//! - [`symbols_id`]: which build that was, as its symbols say it too.
//! - [`record_faults`] and [`Recording`]: the ends that are no panics (a bad address, a stack that is full, no memory),
//!   which the panic hook does not see. On Windows only.
//! - [`other_threads`] (M6.1576): where each of the program's other threads is, for a test that has waited too long. On
//!   Windows only.

mod build_id;
#[cfg(windows)]
mod faults;
mod modules;
#[cfg(windows)]
mod threads;
mod trial;

pub use build_id::symbols_id;
#[cfg(windows)]
pub use faults::{Fault, Recording, record_faults};
pub use modules::{Place, places};
#[cfg(windows)]
pub use threads::{ThreadCalls, other_threads, thread_names_for_tests};
pub use trial::Trial;
