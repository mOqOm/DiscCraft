//! The integration tests of `disccraft-mpeg2venc` as one program (M9.172): each file beside this one is a module
//! of it, so that a full test build links one program for the crate instead of one for each file (each takes
//! about 200 MB). A new test file goes here, with its `mod` line below (`cargo xtask layers` fails on a file
//! that no program declares).
//!
//! A test that changes what the whole process shares (a stop request, a setting or a count of the process's,
//! the working folder, the panic hook) is a program of its own instead: a file in `tests/`, beside this folder.

mod b_frames;
mod b_skips;
mod constant_rate;
mod dc_precision;
mod decode;
mod field_pictures;
mod field_prediction;
mod last_resort;
mod look_ahead;
mod minimum_rate;
mod open_gops;
mod progressive;
mod quality;
mod rate;
mod sequence;
mod two_pass;
