//! The integration tests of `disccraft-build` as one program (M9.172): each file beside this one is a module
//! of it, so that a full test build links one program for the crate instead of one for each file (each takes
//! about 200 MB). A new test file goes here, with its `mod` line below (`cargo xtask layers` fails on a file
//! that no program declares).
//!
//! A test that changes what the whole process shares stays a program of its own in `tests/`, beside this
//! folder, where nothing else runs beside it:
//! - `interpret_footage`: chooses pixel aspect ratios for the whole process (Interpret Footage)
//! - `interruptions`: asks every running build of the process to stop
//! - `kept_over`: says how much room the drives have for the whole process
//! - `passthrough_aspect`: chooses a pixel aspect ratio for the whole process, which every other build replaces
//! - `stop`: asks every running build of the process to stop
//! - `ts_index_once`: counts the process's readings of transport streams

mod audio_trim;
mod avi_mpeg;
mod bd_iso;
mod black_room;
mod build_source;
mod button_transition_sound;
mod cache_let_go;
mod cache_prune;
mod cache_sound_room;
mod cell_end_sound;
mod chapter_frames;
mod checked_at_random;
mod ddp;
mod disc_fit;
mod disc_video;
mod dv_sources;
mod dvd_iso;
mod each_conversion;
mod embedded_pgs;
mod faults;
mod fine_lpcm;
mod hidden_title_rates;
mod layer_break;
mod left_off;
mod located;
mod long_gops;
mod long_menus;
mod many_statuses;
mod menu_plays;
mod mp2_passthrough;
mod part_in_use;
mod preview_finds_built_menus;
mod render;
mod render_status;
mod rom_content;
mod slideshow_room;
mod sound_only_show;
mod sound_streams;
mod taken_out_room;
mod titles_let_go;
mod transcode_now;
mod transcode_setting;
mod transcoded_clips;
mod ts_lpcm_build;
mod verify_disc;
mod video_sound_track;
