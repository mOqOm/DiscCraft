//! The integration tests of `disccraft-dvd` as one program (M9.172): each file beside this one is a module
//! of it, so that a full test build links one program for the crate instead of one for each file (each takes
//! about 200 MB). A new test file goes here, with its `mod` line below (`cargo xtask layers` fails on a file
//! that no program declares).
//!
//! A test that changes what the whole process shares (a stop request, a setting or a count of the process's,
//! the working folder, the panic hook) is a program of its own instead: a file in `tests/`, beside this folder.

mod asked_once;
mod changing_ac3;
mod chapter_subtitles;
mod damaged_ac3;
mod ffmpeg_fixtures;
mod film_clips;
mod hd_in_time;
mod held_slides;
mod joined_by_copying;
mod menu_disc;
mod moved_sound;
mod moving_menus;
mod navigation_model;
mod near_units;
mod random_navigation;
mod read_together;
mod sound_only;
mod sound_past_video;
mod still_clips;
mod still_menus_kept;
mod transcode_disc;
