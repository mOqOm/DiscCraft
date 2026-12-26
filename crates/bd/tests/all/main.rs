//! The integration tests of `disccraft-bd` as one program (M9.172): each file beside this one is a module
//! of it, so that a full test build links one program for the crate instead of one for each file (each takes
//! about 200 MB). A new test file goes here, with its `mod` line below (`cargo xtask layers` fails on a file
//! that no program declares).
//!
//! A test that changes what the whole process shares (a stop request, a setting or a count of the process's,
//! the working folder, the panic hook) is a program of its own instead: a file in `tests/`, beside this folder.

mod asset_format;
mod auto_rate_room;
mod bd_forced;
mod big_buffers;
mod bluray_folder;
mod changing_pictures;
mod chapters_start_groups;
mod clip_joins;
mod clips_keep_their_times;
mod cut_by_edit;
mod cut_recordings;
mod dts_inside;
mod field_pairs;
mod field_pictures;
mod fitted_size;
mod h264_buffer;
mod hd_1440;
mod hd_held_pictures;
mod hd_on_sd;
mod hd_project_formats;
mod joined_recordings;
mod kept_frames;
mod kept_size;
mod kept_source;
mod late_pictures;
mod long_mpeg2_gops;
mod loops_keep_the_button;
mod many_clips;
mod many_slides;
mod mixed_buffers;
mod mpeg2_progressive;
mod open_gop_out;
mod over_room;
mod passthrough_keeps_its_sound;
mod preview_vm;
mod random_navigation;
mod sd_h264;
mod sd_on_hd;
mod short_loops;
mod sound_past_video;
mod still_clips;
mod streams_checked;
mod subtitle_gaps;
mod subtitles_at_chapters;
mod told_buffers;
mod trimmed_passthrough;
mod turned_video;
mod whole_menus;
mod wide_colours;
