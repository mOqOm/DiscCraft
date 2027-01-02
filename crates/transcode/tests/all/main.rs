//! The integration tests of `disccraft-transcode` as one program (M9.172): each file beside this one is a module
//! of it, so that a full test build links one program for the crate instead of one for each file (each takes
//! about 200 MB). A new test file goes here, with its `mod` line below (`cargo xtask layers` fails on a file
//! that no program declares).
//!
//! A test that changes what the whole process shares, or whose result depends on it, stays a program of its own
//! in `tests/`, beside this folder, where nothing else runs beside it:
//! - `decoded_room`: sets how many conversions run at a time and asks running ones to stop (both the process's)
//! - `hd_hardware`: puts a fake hardware encoder in place of the card's for every H.264 conversion of the process
//! - `hd_room`: tells every HD conversion of the process how much room its drive has
//! - `hd_stop`: asks every running conversion of the process to stop
//! - `media_cache`: turns on the process's media cache in a folder of its own
//! - `mkv_index`: turns on the process's media cache and index store
//! - `programmes`: turns on the process's media cache
//! - `ts_index_once`: counts the process's readings of transport streams
//! - `ts_index_store`: turns on the process's media cache and index store
//!
//! `joined_recordings`, `lost_pictures`, `open_gops` and `recorded_streams`, which compare the pictures of cut,
//! joined and damaged recordings to the bit, were kept apart after M9.172 and are modules again: the leading
//! pictures of open GOPs are read right (M6.1239, M9.173), and craft-video's HEVC decoder gives the same pictures of
//! damaged input while other files are decoded at the same time (M6.1244, M6.1248, M9.175).

mod ac3_asked_ahead;
mod asked_again;
mod audio_oracle;
mod av_sync_oracle;
mod bd_truehd;
mod changing_channels;
mod changing_rate;
mod cut_ends;
mod cut_files;
mod dv_mxf;
mod dvb_subtitles;
mod dvcpro_hd;
mod eac3;
mod ffmpeg_input;
mod field_type;
mod file_start;
mod film_in_more_pictures;
mod flac_pcm;
mod frame_a_field;
mod hd_fields;
mod hd_hevc;
mod hd_player_buffer;
mod hd_rate_mode;
mod hostile_files;
mod interlaced_colour;
mod joined_recordings;
mod kept_scan;
mod last_pictures;
mod leading_pictures;
mod listed_channels;
mod lost_pictures;
mod lpcm_gaps;
mod moved_sound;
mod moved_streams;
mod noisy_h264;
mod open_gops;
mod own_gops;
mod own_video;
mod picture_length;
mod preview_fields;
mod raw_ac3;
mod recorded_streams;
mod recording_captions;
mod rendering;
mod rounded_times;
mod sample_sizes;
mod scene_cuts;
mod sd_colours;
mod slideshow_sound;
mod small_computer;
mod soft_pulldown;
mod some_pictures;
mod speakers;
mod taken_out_start;
mod ten_bit;
mod ts_audio;
mod video_oracle;
mod wavering_times;
mod wide_colours;
