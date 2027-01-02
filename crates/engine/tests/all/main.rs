//! The integration tests of `disccraft-engine` as one program (M9.172): each file beside this one is a module
//! of it, so that a full test build links one program for the crate instead of one for each file (each takes
//! about 200 MB). A new test file goes here, with its `mod` line below (`cargo xtask layers` fails on a file
//! that no program declares).
//!
//! A test that changes what the whole process shares stays a program of its own in `tests/`, beside this
//! folder, where nothing else runs beside it:
//! - `command_sweep`: changes the working folder and the panic hook of the process
//! - `gops_of_other_files`: keeps facts about files in the process's media cache
//! - `pictures_of_many_files`: counts on which files the process's media cache keeps open
//! - `psd_reads`: counts the process's reads of PSD files

mod bluray_import;
mod bluray_menu_import;
mod bluray_streams;
mod bluray_truehd;
mod build_fit;
mod changing_ac3;
mod combined_discs;
mod editing;
mod embedded_subtitles;
mod film_streams;
mod first_chapter_poster;
mod hostile_project_files;
mod long_gops;
mod many_clips;
mod monitor_pictures;
mod moved_sound;
mod moved_streams;
mod old_lengths;
mod preview_fields;
mod put_off;
mod random_editing;
mod recorded_streams;
mod sound_past_pictures;
mod sound_streams;
mod source_chapters;
