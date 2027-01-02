//! Transcode supported media files to DVD-compliant MPEG-2 video and LPCM WAV audio.
//!
//! This milestone produces one MPEG-2 I-picture video elementary stream and one
//! 48 kHz 16-bit stereo WAV file from a decoded source.
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable,
    clippy::indexing_slicing,
    clippy::cognitive_complexity
)]

mod aac;
mod answers;
mod ask_ahead;
pub use answers::Answers;
mod arib_captions;
mod arib_symbols;
mod captions;
mod coded_words;
pub use coded_words::is_coded_wave;
mod cut_ends;
mod field_type;
mod flv;
mod flv_codings;
mod flv_mp4;
mod gpu_yuv;
mod kinds_seen;
mod leading;
mod listed;
mod long_groups;
pub use long_groups::{LongGroups, long_groups};
pub use machine::{memory_for_conversions, set_memory, threads};
mod lost_pictures;
pub use cut_ends::ends_in_a_picture;
pub use field_type::{
    FieldType, field_type, field_type_ready, fields_were_misread, fields_were_swapped,
};
pub use gpu_yuv::{GpuConverter, set_gpu_converter};
pub use leading::{starts_with_unshown_pictures, units_start_90k, video_start_90k};
pub use lost_pictures::{has_lost_pictures, is_joined_apart, was_counted_over_joints};
mod audio;
pub use audio::Fold;
mod avi;
mod avi_mpeg;
mod blend;
mod bright_film;
mod caf_packets;
pub use caf_packets::priming_was_heard;
mod changing_sound;
mod chroma_between;
mod container_fields;
mod decoded_room;
pub use decoded_room::conversions_now;
mod decoders;
mod deinterlace;
mod dts;
mod dv_decoder;
mod dv_source;
mod dvb_subtitles;
mod dvd_planes;
mod es_source;
mod field_pairs;
mod fields;
pub use es_source::{is_mpeg2_of_broken_frames, is_mpeg2_stream};
pub use field_pairs::{CodedFrame, coded_frames, codes_fields_apart};
pub use file_start::{
    first_picture_seconds, started_before_its_cut, starts_apart, starts_just_after_a_disc_picture,
};
pub use own_sound::sound_was_misread;
mod file_chapters;
mod file_start;
mod film_beat;
mod film_fields;
mod film_on_card;
mod film_pictures;
mod film_source;
mod fine_planes;
mod frame_grid;
pub mod front;
pub use file_chapters::file_chapters;
pub use film_pictures::{
    film_in_more_pictures, film_is_told_late, has_film_in_more_pictures, stored_pictures,
};
pub use film_source::{is_film, known_film};
pub use frame_grid::{
    film_is_pulled_down, film_says_times_too_soon, mp4_film_is_in_fields, times_are_rounded,
};
mod stream_languages;
pub use stream_languages::audio_stream_languages;
mod ac3_frames;
mod ac3_mend;
mod ac3_runs;
mod bd_ac3;
pub use ac3_frames::{Ac3Form, ac3_sound, write_ac3};
pub use ac3_mend::{AC3_INSIDE_RUN, AC3_INSIDE_SHARE, mend_ac3};
pub use ac3_runs::{
    AC3_CHANGE_NEAR, Ac3Damage, Ac3Runs, ac3_damage, ac3_runs, ac3_runs_found_for_tests,
    ac3_runs_played, look_at_ac3_runs, looking_at_ac3_runs, looking_at_any_ac3_runs,
    slow_ac3_runs_for_tests,
};
mod bd_audio;
mod bd_dts;
mod bd_subtitles;
mod coded_video;
mod colour_table;
mod container_colour;
mod cut_short;
pub use bd_ac3::extract_bd_ac3;
pub use bd_dts::extract_bd_dts;
pub use bd_subtitles::{BdSubtitlePart, extract_bd_subtitle};
pub use dts::{DtsSound, dts_seconds, dts_sound, is_plain_dts, write_dts};
mod embedded_subtitles;
pub use embedded_subtitles::{
    EmbeddedFormat, EmbeddedSubtitle, are_of_one_track, embedded_subtitles,
    extract_counting_unknown, extract_embedded_subtitle, taken_out_too, vobsub_files,
};
pub mod h264_hrd;
pub mod h264_in_point;
pub mod h264_joins;
pub mod h264_kept;
mod h264_refs;
mod h264_slice;
pub mod h264_sps;
pub mod h264_start;
pub mod hd;
mod late_sound;
pub use late_sound::starts_after_the_pictures;
mod machine;
mod media_cache;
mod menu_video;
pub use menu_video::{MenuRoom, MenuVideo, MenuVideoFrame};
mod mirrored;
mod mono_tracks;
pub use mono_tracks::{has_mono_groups, has_named_mono_groups, is_heard_with_another};
mod moved_sound;
pub use moved_sound::{
    JoinedSounds, has_moved_sound, is_heard_in_another, joined_streams, moved_sound_now,
    moved_streams,
};
mod mkv_probe;
mod mov_channels;
mod mpeg2_groups;
pub use mpeg2_groups::{
    Gops, Groups, groups, read_groups_ahead, reading_any_groups, reading_groups,
    slow_group_reads_for_tests,
};
mod no_wait;
pub use no_wait::{
    NoWait, PutOff, asked_unread, not_waited, note_not_waited, note_unread, puts_off, unread,
    waits_for_answers,
};
mod moving_slide;
mod near_units;
pub use near_units::{NearUnits, read_unit};
mod open_gops;
mod own_sound;
mod own_source;
mod own_video;
mod pack_ends;
mod parted_aac;
pub mod temp_cache;
pub use ask_ahead::{Ahead, ask_ahead, asked_ahead, asked_count, asking_ahead, wait_for_asked};
pub use media_cache::{
    CarriedLook, Cleaned, NoCacheWrites, OneLook, OpenedAgainTold, again_waits_for_tests,
    cached_blob, change_files_while_read_for_tests, clear_probe_cache, close_media, close_media_in,
    closed_since, closes_so_far, enable_probe_cache, few_files_stay_open_for_tests, file_stamp,
    file_stats, is_a_file, let_go_if_closed, look_at_files, may_be_remembered,
    media_holds_pictures, media_open, open_again, open_again_when_due, opened_again,
    probe_cache_dir, probe_ready, remember_answer, remembered_answer, slow_opens_for_tests,
    store_blob, warm, warm_to_show, warming,
};
mod picture;
mod picture_end;
mod picture_kinds;
pub use picture::TakePicture;
pub use picture_kinds::{
    Mpeg2Kind, look_at_kinds, looking_at_any_kinds, looking_at_kinds, other_kinds,
};
mod pixel_aspect;
mod placed_sound;
mod plane_colour;
mod programmes;
pub use programmes::{Programmes, head_reads, programmes, was_another_programme};
mod ps_streams;
mod pulldown;
mod rate;
mod raw_ac3;
mod raw_mpa;
mod read_otherwise;
mod read_trouble;
pub use read_otherwise::{channels_read_otherwise, colours_read_otherwise};
pub use read_trouble::{
    ReadsHere, TracedReads, count_reads_for_tests, reading_failed_since, reading_failures,
    reads_here_for_tests, trace_read_calls_for_tests, trace_reads_for_tests,
    traced_reads_for_tests, troubled_reads_for_tests, troubled_reads_here_for_tests,
};
mod readers;
pub use raw_ac3::surrounds_were_folded;
pub use readers::let_go_of_converted_pictures;
mod resample;
mod same_times;
mod sample_fields;
mod sample_sizes;
pub use sample_sizes::MOST_CODED;
mod session;
mod shown_order;
pub use picture::{ACTIVE_WIDTH, PAL_ACTIVE_WIDTH, place_on_a_dvd};
pub use pixel_aspect::{
    NamedPixels, chosen_pixel_aspect, drew_others_with_its_pixels, is_resized,
    moved_by_the_active_width, moved_on_an_sd_blu_ray, named_pixels, picture_size, pixel_aspect,
    placed_in_twos, set_pixel_aspects, still_own_aspect, still_pixel_aspect, was_drawn_narrow,
};
pub use session::{document_metadata, document_of, set_compositions};
mod flac_pcm;
pub mod slideshow;
pub use slideshow::slide_decodes;
mod sound_alone;
pub mod transitions;
pub use sound_alone::holds_sound_alone;
mod sound_codes;
mod sound_containers;
mod sound_end;
pub use sound_end::{
    PAST_PICTURES, held_seconds, look_at_sound_end, looking_at_sound_end, looking_at_sound_ends,
    sound_end_known, sound_past_pictures,
};
mod sound_file;
mod speakers;
pub use flac_pcm::{
    BluRayFlac, fail_flac_probes_for_tests, flac_probes_for_tests, is_flac, look_at_flac,
    looking_at_any_flac, looking_at_flac, slow_flac_probes_for_tests,
};
pub use speakers::channels_were_misplaced;
mod source;
pub use source::{
    files_opened, is_counted_by_its_fields, seconds_with_the_sound_after,
    seconds_without_the_last_pictures,
};
mod steady;
mod still;
pub use disccraft_photo::{is_bright_still, is_turned_png};
pub use still::has_own_colours;
#[cfg(test)]
mod pool_tests;
mod stream_fields;
mod stream_light;
mod taken_frames;
mod teletext;
pub use taken_frames::{SoundClip, SoundMoved};
#[cfg(test)]
mod test_mkv;
mod ts_audio;
pub use ts_audio::{sound_start_was_left_out, stream_was_misplayed};
mod true_hd_ac3;
mod ts_clock;
pub mod ts_index;
mod ts_probe;
mod ts_streams;
mod ts_subtitles;
pub use true_hd_ac3::{Ac3Inside, ac3_inside};
pub use ts_streams::{ts_sound_pids, ts_stream_types};
mod turned;
pub use turned::{card_left_it_unturned, is_mirrored, is_turned};
mod undecoded;
mod unusable_subtitles;
mod wide_film;
pub use chroma_between::has_chroma_between;
pub use undecoded::{
    is_dts_alone, is_dts_file, nothing_decodes, undecoded_alone, undecoded_file, undecoded_sound,
    undecoded_streams, unlisted_sound,
};
pub use unusable_subtitles::{UnusableSubtitle, unusable_subtitles};
pub use wide_film::{colours_known, has_wide_colours, has_wide_fields, is_bright_film};
mod wav;
#[cfg(target_arch = "x86_64")]
mod wide_sums;

use std::path::{Path, PathBuf};

pub use disccraft_mpeg2venc::Standard;

/// Error returned by the transcoder.
#[derive(Debug, thiserror::Error)]
pub enum TranscodeError {
    /// Filesystem or stream I/O failure.
    #[error("io error at {path}: {message}")]
    Io {
        /// Path associated with the failure.
        path: String,
        /// Human-readable I/O message.
        message: String,
    },
    /// Source decoding failure.
    #[error("decode error: {0}")]
    Decode(String),
    /// MPEG-2 encoding failure.
    #[error("encode error: {0}")]
    Encode(String),
    /// Unsupported input, output, or option.
    #[error("unsupported: {0}")]
    Unsupported(String),
    /// The transcode was stopped ([`request_stop`]): what it had written is not a transcode.
    #[error("{STOPPED}")]
    Stopped,
}

/// What a transcode that was stopped says of itself ([`TranscodeError::Stopped`]); a caller tells a stop from a
/// failure by it.
pub const STOPPED: &str = "the transcode was stopped";

/// Set while the transcodes are asked to stop.
static STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Asks every running transcode to stop (Encore's Progress panel ▸ Stop): each gives up at its next picture
/// with [`TranscodeError::Stopped`]. It stays asked until [`clear_stop`].
pub fn request_stop() {
    STOP.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Lets transcodes run again: called before a build or a Transcode Now starts, and (M6.1631) once the ones that run have
/// ended (`disccraft_build`'s request ends with its jobs).
pub fn clear_stop() {
    STOP.store(false, std::sync::atomic::Ordering::Relaxed);
}

/// Whether the transcodes are asked to stop, or (M6.1097) this thread's are given up ([`unless`]).
#[must_use]
pub fn stop_requested() -> bool {
    STOP.load(std::sync::atomic::Ordering::Relaxed)
        || GIVEN_UP.with_borrow(|given_up| {
            let given_up = given_up.as_ref();
            given_up.is_some_and(|given_up| given_up.load(std::sync::atomic::Ordering::Relaxed))
        })
}

/// What says that a thread's transcodes are given up.
type GivenUp = Option<std::sync::Arc<std::sync::atomic::AtomicBool>>;

thread_local! {
    static GIVEN_UP: std::cell::RefCell<GivenUp> = const { std::cell::RefCell::new(None) };
}

/// M6.1097: does `work`, whose transcodes on this thread stop as with [`request_stop`] once `given_up` says so: those beside
/// them failed, and what they make is not wanted any more.
pub fn unless<R>(
    given_up: &std::sync::Arc<std::sync::atomic::AtomicBool>,
    work: impl FnOnce() -> R,
) -> R {
    let before = GIVEN_UP.replace(Some(std::sync::Arc::clone(given_up)));
    let made = work();
    let _ = GIVEN_UP.replace(before);
    made
}

/// [`TranscodeError::Stopped`] when the transcodes are asked to stop: called once a picture by each of them.
pub(crate) fn check_stop() -> Result<(), TranscodeError> {
    if stop_requested() {
        Err(TranscodeError::Stopped)
    } else {
        Ok(())
    }
}

/// Options for transcoding one media file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranscodeOptions {
    /// Target broadcast standard.
    pub standard: Standard,
    /// Target video bitrate in bits per second.
    pub video_bitrate: u32,
    /// Maximum video bitrate in bits per second.
    pub max_bitrate: u32,
    /// 16:9 anamorphic output instead of 4:3.
    pub wide: bool,
    /// Output frames (at the standard's rate, from 0) where a closed GOP must start: the chapters and the layer
    /// break of the titles that play the video, so their DVD cells begin exactly there. Between them the GOPs keep
    /// their regular length.
    pub gop_starts: Vec<u64>,
    /// How the bit rate is kept: one-pass VBR, two-pass VBR or CBR.
    pub mode: RateMode,
    /// Film (NTSC only; Encore's 23.976 presets): the video is made of the source's pictures at 23.976 a second,
    /// progressive, shown by 3:2 pulldown in the DVD's 29.97 sequence (soft pulldown). `gop_starts` are then
    /// counted in those pictures.
    pub film: bool,
    /// How hard the encoder searches for motion: Encore's quality (1 to 5; its "Low quality" presets' 2, the
    /// others' 5). See [`disccraft_mpeg2venc::Encoder::set_quality`].
    pub quality: u8,
    /// How the pictures are made (Encore's rendering checkboxes).
    pub rendering: Rendering,
    /// M6.756: where one-pass VBR keeps its scan of the frames (M6.741), which depends on all the options but the bit
    /// rates: a scan kept there of as many frames is read instead of decoding the source once more to measure them, and
    /// a scan made is written there. `None`: the frames are measured every time.
    pub scan_file: Option<std::path::PathBuf>,
    /// M6.1316: which of the fields made of pictures of their own times ([`makes_its_fields`]) come first: woven and
    /// marked the bottom one first, the earlier picture is in the bottom field. Interlaced video at the disc's rate keeps
    /// its own order whatever it says.
    pub made_fields: MadeFields,
    /// M6.1322: the asset's own GOP (Encore's GOP Settings of a preset). Not set: as DiscCraft chooses.
    pub gop: GopShape,
    /// M6.1328: the least bit rate (bit/s) VBR keeps to (Encore's Minimum Bitrate of a preset;
    /// [`disccraft_mpeg2venc::Encoder::set_min_bitrate`]): no more than the target. 0: none.
    pub min_bitrate: u32,
    /// M6.1332: the asset's own field order (Encore's preset's "Field Order"); `None`: "Automatic (based on source)", as
    /// DiscCraft makes them ([`TranscodeOptions::made_fields`]; an interlaced source of the disc's rate in its own order).
    /// Upper or Lower: the fields come in that order; those of an interlaced source of the disc's rate in the other
    /// order are turned round as Encore's, each line of a field made of the two lines of the other field around it
    /// ([`turned_fields`]), and the frames of a progressive source of the disc's rate are only marked so. Progressive
    /// (Encore's "None (Progressive)", a DVD's): each frame one moment, an interlaced source's that of its field at the
    /// frame's time (made whole by [`crate::deinterlace`]), a faster source's picture at the frame's time. Nothing of film
    /// (made progressive either way).
    pub field_order: Option<disccraft_project::FieldOrder>,
    /// M6.1393: the time (ticks) the video is shown up to when that is after its pictures end: its last picture held there
    /// (a QuickTime movie whose sound plays on after its pictures, which Encore's clip of it holds: [`held_seconds`]).
    /// `None`: as long as its pictures, as before.
    pub held_to: Option<i64>,
}

impl TranscodeOptions {
    /// M6.1332: the order of the fields the asset's own field order chooses ([`TranscodeOptions::field_order`]): the top
    /// one first or not; `None` where it chooses none (Automatic, Progressive).
    pub(crate) fn chosen_top_first(&self) -> Option<bool> {
        self.field_order
            .and_then(disccraft_project::FieldOrder::top_first)
    }

    /// Whether the top field comes first in a stream whose fields come from the source as `from` says: the order chosen
    /// ([`TranscodeOptions::field_order`]), else as DiscCraft makes them ([`TranscodeOptions::made_fields`]).
    pub(crate) fn stream_top_first(&self, from: stream_fields::FieldsFrom) -> bool {
        self.chosen_top_first()
            .unwrap_or_else(|| self.made_fields.top_first(from))
    }

    /// M6.1332: whether the fields of an interlaced source of the disc's rate (`from`) are turned round
    /// ([`turned_fields`]): another order is chosen than their own.
    pub(crate) fn turns_fields(&self, from: Option<stream_fields::FieldsFrom>) -> bool {
        match from {
            Some(stream_fields::FieldsFrom::Fields(own)) => self
                .chosen_top_first()
                .is_some_and(|top_first| top_first != own),
            _ => false,
        }
    }
}

/// M6.1332: the frame of `y`, `cb` and `cr` (rows of `width` and `width / 2` samples, two fields woven) with its fields in
/// the other order, as Encore turns them (docs/encore-behavior.md 9.74): the field that came first goes to the other
/// lines, each made the mean of the two lines of that field around it, and so does the other; the last line of the
/// bottom field and the first of the top one take the one line next to them. Each plane's own field lines (4:2:0 of
/// fields: a chroma row of one field too). A plane of another size is left as it is.
#[must_use]
pub(crate) fn turned_fields(plane: &[u8], width: usize) -> Vec<u8> {
    let rows = plane.len().checked_div(width).unwrap_or(0);
    if rows < 2 || rows.saturating_mul(width) != plane.len() {
        return plane.to_vec();
    }
    let line = |row: usize| plane.get(row * width..(row + 1) * width).unwrap_or(&[]);
    let mut turned = Vec::with_capacity(plane.len());
    for row in 0..rows {
        // A top line (even) of the bottom field's two lines around it, a bottom one (odd) of the top field's.
        let (above, below) = match (
            row.checked_sub(1),
            Some(row + 1).filter(|next| *next < rows),
        ) {
            (Some(above), Some(below)) => (above, below),
            (Some(next), None) | (None, Some(next)) => (next, next),
            (None, None) => (row, row),
        };
        let (above, below) = (line(above), line(below));
        turned.extend(
            above
                .iter()
                .zip(below)
                .map(|(a, b)| (u16::from(*a) + u16::from(*b)).div_ceil(2) as u8),
        );
    }
    turned
}

/// M6.1316: which of a frame's two fields comes first where a transcode makes them of pictures of their own times
/// ([`makes_its_fields`]): progressive video of another rate, the moments of interlaced video of another rate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MadeFields {
    /// The top one, of both kinds: an HD or PAL Blu-ray's, and a DVD's before M6.1319.
    #[default]
    TopFirst,
    /// M6.1319: the bottom one where they are a progressive source's pictures, the top one where they are an interlaced
    /// one's moments: a DVD's, NTSC and PAL, as Encore makes them (docs/encore-behavior.md 9.65: 59.94p, 50p and 25p
    /// bottom first, 25i on NTSC top first).
    PicturesBottomFirst,
    /// The bottom one, of both kinds: an NTSC SD Blu-ray's, as Encore makes them (its presets' "Lower Field First").
    BottomFirst,
}

impl MadeFields {
    /// Whether the top field comes first in a stream whose fields come from the source as `from` says: an interlaced
    /// source's at the stream's rate in its own order.
    pub(crate) fn top_first(self, from: stream_fields::FieldsFrom) -> bool {
        let made_top_first = match (self, from) {
            (Self::TopFirst, _)
            | (Self::PicturesBottomFirst, stream_fields::FieldsFrom::Moments) => true,
            (Self::PicturesBottomFirst | Self::BottomFirst, _) => false,
        };
        from.top_first_made(made_top_first)
    }
}

/// M6.1322: an asset's own GOP for a DVD (Encore's preset's "M Frames" and "N Frames"): `m`, the distance from one
/// reference picture to the next (2: one B picture between them, 3: two), and `n`, the frames from one GOP's start to
/// the next. `None`: DiscCraft's own (M 3, N the longest the DVD takes: 18 for NTSC, 12 for film, 15 for PAL). A GOP
/// longer than the DVD takes is made as long as it may be (NTSC 18, film 14, PAL 15); a new scene and a chapter still
/// start one sooner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct GopShape {
    /// The distance between reference pictures: 2 or 3 (others are taken as the nearest of them).
    pub m: Option<u8>,
    /// The frames of a GOP: 1 (every picture an I picture) up to the DVD's longest.
    pub n: Option<u8>,
}

/// How a transcode makes its pictures: Encore's Transcode Settings checkboxes "Use Maximum Render Quality" and
/// "Use Frame Blending". Both off is how DiscCraft always made them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rendering {
    /// Scale with a Lanczos filter (scaling up, M6.648; down, stretched by the scale, M6.656; an interlaced picture's
    /// fields made smaller by an area filter) instead of sampling two by two pixels bilinearly: fine detail turns into
    /// what the smaller picture can hold instead of aliasing.
    pub max_quality: bool,
    /// Where an output picture falls between two of the source's (another frame rate), mix the two by how near
    /// it is to each instead of showing the one before it.
    pub frame_blend: bool,
}

/// The best quality (Encore's 5): the encoder's whole motion search. See [`TranscodeOptions::quality`].
pub const BEST_QUALITY: u8 = disccraft_mpeg2venc::encoder::BEST_QUALITY;

/// How a transcode keeps its video bit rate (Encore's quality presets: VBR 1 pass, VBR 2 pass, CBR 1 pass).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RateMode {
    /// Variable, in one pass: the rate averages the target, up to the maximum.
    #[default]
    Vbr,
    /// Variable, in two passes: a first pass measures every picture (writing nothing), the second shares the bits
    /// by what it measured. Twice the time.
    Vbr2Pass,
    /// Constant: the target is also the maximum.
    Cbr,
}

impl Default for TranscodeOptions {
    /// Default DVD-oriented transcode options.
    fn default() -> Self {
        Self {
            standard: Standard::Ntsc,
            video_bitrate: 6_000_000,
            max_bitrate: 9_800_000,
            wide: false,
            gop_starts: Vec::new(),
            mode: RateMode::Vbr,
            film: false,
            quality: BEST_QUALITY,
            rendering: Rendering::default(),
            scan_file: None,
            made_fields: MadeFields::TopFirst,
            gop: GopShape::default(),
            min_bitrate: 0,
            field_order: None,
            held_to: None,
        }
    }
}

/// Files produced by a successful transcode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranscodeOutput {
    /// MPEG-2 video elementary stream path.
    pub video: PathBuf,
    /// Optional LPCM WAV path: stereo, or 5.1 for a source of five to eight channels ([`Fold::FiveOne`]).
    pub audio: Option<PathBuf>,
    /// Number of encoded video frames.
    pub frames: u64,
}

pub(crate) const TICKS_PER_SECOND: i64 = 254_016_000_000;

/// Transcode `input` into DVD-compliant MPEG-2 video and optional LPCM WAV audio: [`transcode_video`] and
/// [`transcode_title_sound`].
pub fn transcode(
    input: &Path,
    video_out: &Path,
    audio_out: &Path,
    options: &TranscodeOptions,
    progress: &mut dyn FnMut(f32),
) -> Result<TranscodeOutput, TranscodeError> {
    let frames = transcode_video(input, video_out, options, progress)?;
    let audio = transcode_title_sound(input, audio_out, options)?;
    Ok(TranscodeOutput {
        video: video_out.to_path_buf(),
        audio,
        frames,
    })
}

/// The picture of [`transcode`] alone (M6.963): of a title that has other sound. Returns the number of encoded frames.
pub fn transcode_video(
    input: &Path,
    video_out: &Path,
    options: &TranscodeOptions,
    progress: &mut dyn FnMut(f32),
) -> Result<u64, TranscodeError> {
    if options.video_bitrate == 0 {
        return Err(TranscodeError::Unsupported(
            "video bitrate must be non-zero".to_string(),
        ));
    }

    let max_bitrate = if options.max_bitrate == 0 {
        options.video_bitrate
    } else {
        options.max_bitrate.max(options.video_bitrate)
    };

    let (source, _reading) = readers::to_convert(input)?;
    let (source, frames, _) = title_source(source, options)?;
    picture::encode_video(&source, video_out, options, max_bitrate, frames, progress)?;
    Ok(frames)
}

/// The pictures `range` of the video [`transcode_video`] makes of `input` with `options`, in the order they are shown in, as
/// a stream of their own (M6.1036): it starts with a closed GOP and has no sequence end code. `options.gop_starts` count
/// from the video's start, as there. It is coded in two passes, whatever `options.mode` says, to take its `video_bitrate`,
/// which may be more than its highest one for a few pictures that the buffer holds. `buffer`: how many bits of it can have
/// come to the player when the first picture is decoded, where what is shown before took the rest of the time (`None`: a
/// full buffer).
///
/// # Errors
///
/// As [`transcode_video`], when the video has no such pictures, or when they cannot be coded so small.
pub fn transcode_pictures(
    input: &Path,
    range: std::ops::Range<u64>,
    options: &TranscodeOptions,
    buffer: Option<u64>,
) -> Result<Vec<u8>, TranscodeError> {
    const SEQUENCE_END: &[u8] = &[0, 0, 1, 0xB7];
    let (source, _reading) = readers::to_convert(input)?;
    let (source, frames, _) = title_source(source, options)?;
    if options.video_bitrate == 0 || range.is_empty() || range.end > frames {
        return Err(TranscodeError::Unsupported(
            "the video has no such pictures".to_string(),
        ));
    }
    let inside = options.gop_starts.iter();
    let inside = inside.filter(|start| range.contains(start));
    let options = TranscodeOptions {
        gop_starts: inside
            .map(|start| start.saturating_sub(range.start))
            .collect(),
        mode: RateMode::Vbr2Pass,
        scan_file: None,
        ..options.clone()
    };
    let mut data = picture::encode_part(&source, range, &options, buffer)?;
    if data.ends_with(SEQUENCE_END) {
        data.truncate(data.len().saturating_sub(SEQUENCE_END.len()));
    }
    Ok(data)
}

/// The sound of [`transcode`] alone (M6.963), as long as the picture `options` make: `audio_out`, or `None` when the
/// file has none.
pub fn transcode_title_sound(
    input: &Path,
    audio_out: &Path,
    options: &TranscodeOptions,
) -> Result<Option<PathBuf>, TranscodeError> {
    let (source, frames, film) = title_source(source::Source::open(input)?, options)?;
    // A title's sound: 5.1 stays 5.1 (M6.725).
    audio::extract_audio(
        &source,
        frames,
        (options.standard, film),
        audio_out,
        Fold::FiveOne,
    )
}

/// `source` as a title of the disc of `options` plays it, how many pictures that has, and whether it stays film.
fn title_source(
    source: source::Source,
    options: &TranscodeOptions,
) -> Result<(source::Source, u64, bool), TranscodeError> {
    let film = options.film && options.standard == Standard::Ntsc;
    let rate = if film {
        (24_000, 1001)
    } else {
        picture::disc_rate(options.standard)
    };
    // (M6.1393: held after its pictures to the time asked.)
    let source = match options.held_to {
        Some(end) => source.held_to(filmcraft_time::Tick(end)),
        None => source,
    };
    let source = source.on_a_disc_of(rate).with_same_times();
    let duration = source.info().duration;
    let frames = picture::frame_count(duration, options.standard, film).ok_or_else(|| {
        TranscodeError::Unsupported("could not compute output frame count".to_string())
    })?;
    Ok((source, frames, film))
}

/// Transcode an audio-only input to a 48 kHz stereo 16-bit WAV file (a DVD menu's sound).
///
/// If `seconds` is `None`, the source duration is used. Returns the number of
/// seconds actually written.
pub fn transcode_audio(
    input: &Path,
    wav_out: &Path,
    seconds: Option<f64>,
) -> Result<f64, TranscodeError> {
    transcode_audio_stream(input, 0, wav_out, seconds, Fold::Stereo)
}

/// [`transcode_audio`] of sound stream `stream` of the file (M6.418: 0 the first), with as many channels as `fold`
/// says (M6.725: [`Fold::FiveOne`] keeps a source of five to eight channels 5.1).
///
/// # Errors
///
/// When the file cannot be read, has no sound, or the WAV cannot be written. (A file with fewer streams gives its first.)
pub fn transcode_audio_stream(
    input: &Path,
    stream: usize,
    wav_out: &Path,
    seconds: Option<f64>,
    fold: Fold,
) -> Result<f64, TranscodeError> {
    let source = source::Source::open_audio_or_extracted(input)?.with_stream(stream);

    let sample_frames = match seconds {
        Some(seconds) => audio::sample_frames_from_seconds(seconds).ok_or_else(|| {
            TranscodeError::Unsupported("audio duration out of range".to_string())
        })?,
        None => audio::sample_frames_from_ticks(source.info().duration.0).ok_or_else(|| {
            TranscodeError::Unsupported("audio duration out of range".to_string())
        })?,
    };

    let written = audio::extract_audio_samples(&source, sample_frames, wav_out, fold)?;
    Ok(written as f64 / f64::from(audio::SAMPLE_RATE))
}

/// The channels of the WAV [`transcode_audio_stream`] with [`Fold::FiveOne`] (and [`transcode`]) makes of sound stream
/// `stream` of `input` (M6.725): 6 (5.1) when the file says the stream has five to eight channels, else 2. 2 when the
/// file cannot be read or has no sound. What the file says is remembered in the probe cache, so a build's
/// bit-rate budget does not open the file again.
#[must_use]
pub fn converted_channels(input: &Path, stream: usize) -> u16 {
    // M6.1376: kept while the file stays as it is. The project check and the estimate ask it of each sound clip, and
    // each time opened the file three or four times: the check of a project of 2,000 clips held the window 3.8 seconds.
    static KNOWN: Answers<usize, u16> = Answers::new();
    KNOWN
        .of(input, stream, || channels_now(input, stream))
        .unwrap_or(2)
}

/// [`converted_channels`] from the file (or what the probe cache remembers of it); `None` when it cannot be read.
fn channels_now(input: &Path, stream: usize) -> Option<u16> {
    // M6.853: of Dolby Digital in a file of its own, and of some streams, two channels were remembered whatever they are.
    let is_stream = raw_ac3::is_raw_ac3(input)
        || ts_probe::looks_like_ts(input)
        || ts_probe::looks_like_ps(input);
    let kind = match is_stream {
        // (M6.1449: sound that moved, heard as one, has those of the one with the most.)
        true if moved_sound::is_joined_file(&std::path::absolute(input).unwrap_or_default()) => {
            format!("own channels{stream} joined")
        }
        true => format!("own channels{stream}"),
        false => {
            // (M6.1075: one was remembered of the first of several mono tracks that are one sound.)
            if let Some(group) = mono_tracks::heard_as(input, stream) {
                return Some(audio::wav_channels(group.speakers().len(), Fold::FiveOne));
            }
            format!("channels{stream}")
        }
    };
    let channels = match media_cache::fact(&kind, input).and_then(|text| text.parse().ok()) {
        Some(channels) => channels,
        None => {
            // M6.1431: a video without sound is told 2, as one that cannot be read, and that is kept: it was opened again
            // for each question (the estimate, the check and the transcode status of 200 such videos, 1,600 times).
            let Ok(source) = source::Source::open_audio_or_extracted(input) else {
                let mute = crate::probe_video(input).is_ok_and(|probe| !probe.has_audio);
                return mute.then_some(2);
            };
            let source = source.with_stream(stream);
            if !source.has_audio() {
                return Some(2);
            }
            let channels = source.audio_channels();
            media_cache::remember(&kind, input, &channels.to_string());
            channels
        }
    };
    Some(audio::wav_channels(channels, Fold::FiveOne))
}

pub(crate) fn io_error(path: &Path, error: std::io::Error) -> TranscodeError {
    TranscodeError::Io {
        path: path.display().to_string(),
        message: error.to_string(),
    }
}

/// Duration of a media file in seconds (opens it with the same FilmCraft openers as [`transcode`]).
pub fn probe_seconds(input: &Path) -> Result<f64, TranscodeError> {
    // Remembered from an earlier look at the file, when the application keeps a probe cache.
    if let Some(video) = remembered_facts(input, false) {
        return Ok(video.seconds);
    }
    probe_video(input).map(|probe| probe.seconds)
}

/// The facts of a video file remembered in the probe cache (`media_cache`), if any.
fn remembered_video(input: &Path) -> Option<VideoProbe> {
    remembered_facts(input, true)
}

/// [`remembered_video`]; without `sound`, `has_audio` is what was remembered, without asking again whether the sound
/// can be had (M6.1370: that read the head of the file each time, and the estimate of a project of 2,000 clips asks the
/// length of their files 10,000 times).
fn remembered_facts(input: &Path, sound: bool) -> Option<VideoProbe> {
    let text = media_cache::fact("video", input).or_else(|| told("video", input))?;
    let mut parts = text.split(',');
    let probe = VideoProbe {
        seconds: parts.next()?.parse().ok()?,
        width: parts.next()?.parse().ok()?,
        height: parts.next()?.parse().ok()?,
        fps: parts.next()?.parse().ok()?,
        wide: parts.next()? == "1",
        // (M6.1040: the DTS of a transport stream, which was not listed before, is sound too. M6.1072: and the Dolby
        // Digital beside its Dolby TrueHD. M6.1152: sound that does not decode is none.)
        has_audio: {
            let had = parts.next()? == "1";
            match sound {
                true => {
                    (had || !undecoded::listed_sound(input).is_empty())
                        && !undecoded::is_known_mute(input)
                }
                false => had,
            }
        },
    };
    // What was remembered before the length of a Matroska file became its picture's is measured again, and before a
    // transport stream of H.264 coded as fields was counted in frames (M6.772), or the frames of an MPEG-2 stream of
    // 23.976 or 59.94 a second were as long as they are (M6.773), or recordings joined end to end were as long as they
    // are together (M6.776; M6.783 in a program stream, M6.784 with times near each other), or the rate of a stream with pictures missing was that of the
    // others (M6.777), or one that stops in the middle of a picture ended with its last whole one (M6.783), or the
    // last pictures of an MP4 that holds them back were counted (M6.827), or a Matroska file turned on its side was as
    // wide as it is shown (M6.847), or an AVI or Ogg file was as long as its picture and not its sound (M6.859), or one
    // mirrored along a diagonal was as wide as it is shown (M6.959), or clips joined by copying over one another's last
    // pictures were as long as they are shown (M6.1191), or MPEG-2 video as long as the fields of its pictures
    // (M6.1199).
    let facts = parts.next()?;
    let since: u8 = facts.parse().ok()?;
    let known = since == VIDEO_FACTS
        || ((2..VIDEO_FACTS).contains(&since)
            && seconds_with_the_sound_after(input).is_none()
            && (since >= 15 || !source::is_counted_by_its_fields(input))
            && (since >= 14 || !lost_pictures::was_counted_over_joints(input))
            && (since >= 13 || !ts_index::was_read_as_clocked(input))
            && (since >= 12 || !turned::is_mirrored_on_its_side(input))
            && (since >= 10 || !turned::matroska_is_on_its_side(input))
            && (since >= 9 || seconds_without_the_last_pictures(input).is_none())
            && (since >= 8 || !ts_index::is_joined(input))
            && (since >= 7 || !(ends_in_a_picture(input) || ts_index::is_in_pieces(input)))
            && (since >= 6 || !sample_fields::are_in(input))
            && (since >= 5 || !has_lost_pictures(input))
            && (since >= 3
                || !(field_pairs::codes_fields_apart(input) || is_mpeg2_of_broken_frames(input))));
    (known && probe.seconds.is_finite() && probe.fps.is_finite()).then_some(probe)
}

/// The version of the video facts remembered of a file (M6.666: a Matroska file's length is its picture's, no longer
/// its segment's): the last field of what is remembered, so facts of an older version are measured again.
///
/// 2 to 14 are right but for some files: before 15 MPEG-2 video of program, transport and elementary streams that ends
/// on a picture shown for another number of fields than the one before it, or starts with an open GOP's leading
/// pictures (M6.1199, a field shorter or longer, or as much shorter as those are shown, than the fields of its
/// pictures), before 14 program and transport streams of clips joined by copying, one starting on the last picture of
/// the one before or less than a frame after it, that do not say the times of all pictures (M6.1191, up to a frame
/// longer at each such place), before 13 program streams of recordings joined end to end with DTS or LPCM of 24 bits
/// (M6.1124, as long as the longest of them), before 12 those shown mirrored along a diagonal (M6.959, as wide as they
/// are coded), before 11 AVI and Ogg files whose sound runs on after their picture (M6.859, as long as the sound),
/// before 10 Matroska files turned on their side (M6.847, as wide as they are coded), before 9 MP4 files whose last
/// pictures were left out (M6.827), before 8 recordings joined end to end whose times are near each other (M6.784),
/// before 7 streams that stop in the middle of a picture (with that one) and program streams of recordings joined end
/// to end (M6.783), before 6 those of H.264 with a field in each sample (M6.778, counted in fields), before 5 streams
/// with pictures missing or damaged (M6.777), before 4 transport streams of recordings joined end to end (M6.776), and
/// before 3 transport streams of H.264 coded as fields (M6.772, counted in fields) and MPEG-2 streams of 23.976 or
/// 59.94 frames a second (M6.773, whose length was rounded).
const VIDEO_FACTS: u8 = 15;

/// The GOPs of an MPEG-2 video elementary stream (`.m2v`), read without decoding: when each one's first picture is
/// shown, in seconds from the stream's first shown picture (soft pulldown counted), and whether it is closed. A DVD
/// cell, so a chapter, can start only at a closed GOP of video that is passed through. `None` when the stream cannot
/// be read so (not an elementary stream, field pictures, a progressive sequence, an unknown frame rate).
///
/// # Errors
///
/// When the file cannot be read.
pub fn mpeg2_gop_starts(input: &Path) -> Result<Option<Vec<(f64, bool)>>, TranscodeError> {
    let Some(scanned) = pulldown::scan(input).map_err(|error| io_error(input, error))? else {
        return Ok(None);
    };
    let Some(rate) = pulldown::frame_rate_of_code(scanned.frame_rate_code) else {
        return Ok(None);
    };
    Ok(Some(
        pulldown::gop_starts(&scanned.pictures, rate)
            .into_iter()
            .map(|(start, closed)| (start.0 as f64 / TICKS_PER_SECOND as f64, closed))
            .collect(),
    ))
}

/// Video stream facts for asset views: duration, dimensions and frame rate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VideoProbe {
    /// Duration in seconds.
    pub seconds: f64,
    /// Frame width in pixels.
    pub width: u32,
    /// Frame height in pixels.
    pub height: u32,
    /// Frames per second (0.0 when the file does not say).
    pub fps: f64,
    /// Whether the picture is wide: shown at 16:9 or wider (its frame size times its pixel aspect), not 4:3.
    pub wide: bool,
    /// Whether the file also has sound (at least one audio stream).
    pub has_audio: bool,
}

/// Whether a `width`×`height` picture with pixel aspect `par` is shown wide (16:9 or wider) rather than 4:3: its
/// display aspect is above 1.55, between 4:3 (1.33) and 16:9 (1.78). A 720×480 frame of square pixels (1.5) is
/// 4:3; a pixel aspect of 0 counts as square.
pub fn is_wide(width: u32, height: u32, par: (u32, u32)) -> bool {
    let par_num = if par.0 == 0 { 1 } else { par.0 };
    let par_den = if par.1 == 0 { 1 } else { par.1 };
    // width·par_num / (height·par_den) > 1.55, in integers: 100·width·par_num > 155·height·par_den.
    u128::from(width) * u128::from(par_num) * 100 > u128::from(height) * u128::from(par_den) * 155
}

/// Whether `path` is an MP4, QuickTime or Matroska file cut short (M6.732): a copy or a download that stopped, or a
/// recording whose writer stopped. Its coded pictures do not go on a Blu-ray as they are (they are read one after
/// another to the cut, where the reading fails); it is converted, as long as it holds.
#[must_use]
pub fn is_cut_short(path: &Path) -> bool {
    cut_short::is_cut_short(path)
}

/// Probe a video file: duration, dimensions and frame rate.
pub fn probe_video(input: &Path) -> Result<VideoProbe, TranscodeError> {
    let mut probe = probe_video_as_it_is(input)?;
    // Interpret Footage: whether the picture is wide follows the pixel aspect ratio chosen for the file.
    if let Some(aspect) = chosen_pixel_aspect(input) {
        probe.wide = is_wide(probe.width, probe.height, aspect);
    }
    Ok(probe)
}

/// The declared frame rate as a fraction, for choosing a fixed disc profile.
/// Reject sources the reader identifies as uneven, such as MPEG soft pulldown.
pub fn source_frame_rate(input: &Path) -> Result<(u32, u32), TranscodeError> {
    let source = source::Source::open(input)?;
    if source.has_uneven_video_timing() {
        return Err(TranscodeError::Unsupported(
            "source has uneven frame timing; select a fixed Blu-ray profile".to_string(),
        ));
    }
    let rate = source
        .info()
        .video
        .as_ref()
        .map(|video| video.frame_rate)
        .ok_or_else(|| TranscodeError::Unsupported("input has no video stream".to_string()))?;
    match (u32::try_from(rate.num), u32::try_from(rate.den)) {
        (Ok(num), Ok(den)) if num > 0 && den > 0 => Ok((num, den)),
        _ => Err(TranscodeError::Unsupported(
            "source has no usable frame rate; select a fixed Blu-ray profile".to_string(),
        )),
    }
}

/// [`probe_video`] as the file itself says (what is remembered of a file is the file's own).
fn probe_video_as_it_is(input: &Path) -> Result<VideoProbe, TranscodeError> {
    if let Some(probe) = remembered_video(input) {
        return Ok(probe);
    }
    // M6.1653: a file found not to open as media ([`warm`]) is not read again by a thread that does not wait, as opening it
    // is not: the edits of a timeline of it read its head on the window's thread (whether it is Matroska: 8 times for a
    // chapter and a trim), seconds on a network drive that was going (the opening failed when its reading did). A thread
    // that waits asks as before.
    if !waits_for_answers()
        && media_cache::FileKey::of(input).is_some_and(|file| media_cache::refused_file(&file))
    {
        return Err(TranscodeError::Decode(format!(
            "{}: cannot be read as media",
            input.display()
        )));
    }
    let probe = probe_video_now(input)?;
    media_cache::remember(
        "video",
        input,
        &format!(
            "{},{},{},{},{},{},{VIDEO_FACTS}",
            probe.seconds,
            probe.width,
            probe.height,
            probe.fps,
            u8::from(probe.wide),
            u8::from(probe.has_audio)
        ),
    );
    Ok(probe)
}

/// Remembers what video file `input` is as something other than the file tells it (M6.429: a Blu-ray's playlist and
/// clip information give a clip's length, picture size, rate and sound), so that [`probe_video`] answers without
/// reading the file through (indexing a transport stream reads all of it: minutes for a Blu-ray's clips). A file
/// already probed keeps what it said; what is remembered goes when the file changes.
pub fn tell_video(input: &Path, probe: &VideoProbe) {
    if remembered_video(input).is_some()
        || !probe.seconds.is_finite()
        || probe.seconds <= 0.0
        || !probe.fps.is_finite()
        || probe.fps <= 0.0
    {
        return;
    }
    let text = format!(
        "{},{},{},{},{},{},{VIDEO_FACTS}",
        probe.seconds,
        probe.width,
        probe.height,
        probe.fps,
        u8::from(probe.wide),
        u8::from(probe.has_audio)
    );
    tell("video", input, &text);
}

/// Remembers how long the sound of media file `input` is (seconds) as something other than the file tells it
/// (M6.429: a Blu-ray clip's presentation time), so that [`probe_audio_seconds`] answers without reading the file
/// through. A file already measured keeps what it said.
pub fn tell_audio_seconds(input: &Path, seconds: f64) {
    if !seconds.is_finite() || seconds <= 0.0 || told("audio", input).is_some() {
        return;
    }
    if media_cache::fact("audio", input).is_some() {
        return;
    }
    tell("audio", input, &seconds.to_string());
}

/// Whether the file `path` is what `look` finds out. The answer is remembered as `kind` with what else is known of the file
/// as it is now; `None`, for a file that cannot be read now, is no, and is not.
#[must_use]
pub fn remembered(kind: &str, path: &Path, look: impl FnOnce() -> Option<bool>) -> bool {
    if let Some(known) = media_cache::fact(kind, path) {
        return known == "1";
    }
    let Some(found) = look() else {
        return false;
    };
    media_cache::remember(kind, path, if found { "1" } else { "0" });
    found
}

/// Keeps fact `kind` of `input` for this run (whether or not the media cache keeps facts between runs) and in the
/// media cache.
fn tell(kind: &str, input: &Path, text: &str) {
    if let (Some(key), Ok(mut told)) = (told_key(kind, input), TOLD.lock()) {
        if told.len() >= MAX_TOLD {
            told.clear();
        }
        told.retain(|(known, _)| *known != key);
        told.push((key, text.to_owned()));
    }
    media_cache::remember(kind, input, text);
}

/// What [`tell_video`] and [`tell_audio_seconds`] were told in this run, by kind and file (its path, size and
/// modification time).
static TOLD: std::sync::Mutex<Vec<(String, String)>> = std::sync::Mutex::new(Vec::new());
/// The most files told of in one run.
const MAX_TOLD: usize = 1_000;

/// The key of fact `kind` of a file as it is now for [`TOLD`]. M6.1519: as the look this thread holds saw it ([`OneLook`]), as
/// the facts of the file are: the project check asked the system again here about each file not opened yet.
fn told_key(kind: &str, input: &Path) -> Option<String> {
    Some(format!(
        "{kind}\t{}",
        media_cache::FileKey::of(input)?.text()?
    ))
}

/// M6.1431: whether fact `kind` of `input` (as the file is now) was told in this run ([`tell_video`],
/// [`tell_audio_seconds`]), not found from the file.
pub(crate) fn is_told(kind: &str, input: &Path) -> bool {
    told(kind, input).is_some()
}

/// What was told of fact `kind` of `input` in this run, as the file is now.
fn told(kind: &str, input: &Path) -> Option<String> {
    let key = told_key(kind, input)?;
    TOLD.lock()
        .ok()?
        .iter()
        .find(|(told, _)| *told == key)
        .map(|(_, text)| text.clone())
}

/// [`probe_video`] by opening the file.
fn probe_video_now(input: &Path) -> Result<VideoProbe, TranscodeError> {
    // A Matroska file says it all in its header: it is not read through to be asked.
    if let Some(probe) = mkv_probe::quick(input) {
        return Ok(probe);
    }
    let source = match source::Source::open(input) {
        Ok(source) => source,
        // A transport stream the media reader refuses (H.264 coded as fields or MBAFF) still tells its length,
        // size and rate: enough to put it on a Blu-ray as it is.
        Err(error) => return ts_probe::quick(input).ok_or(error),
    };
    let info = source.info();
    let seconds = info.duration.0 as f64 / 254_016_000_000.0;
    let video = info
        .video
        .as_ref()
        .ok_or_else(|| TranscodeError::Unsupported("input has no video stream".to_string()))?;
    let fps = if video.frame_rate.den == 0 {
        0.0
    } else {
        video.frame_rate.num as f64 / video.frame_rate.den as f64
    };

    Ok(VideoProbe {
        seconds,
        width: video.width,
        height: video.height,
        fps,
        wide: is_wide(video.width, video.height, video.par),
        has_audio: source.has_audio(),
    })
}

/// Whether the pictures of the video file `input` can be decoded, when that is known without a wait: found out
/// before (and remembered with the file's other facts), or tried now on a file that is already open. `None`
/// while the file is not open yet. A file whose picture cannot be decoded cannot be converted either.
#[must_use]
pub fn picture_decodes(input: &Path) -> Option<bool> {
    // That it decodes stays true; that it does not is only this build's verdict (a later build's decoder may
    // read it), so it is remembered with the build and tried again by another.
    let not_by_this_build = format!("0:{}", build_tag());
    match media_cache::fact("picture", input) {
        Some(known) if known == "1" => return Some(true),
        Some(known) if known == not_by_this_build => return Some(false),
        _ => {}
    }
    if !media_open(input) {
        return None;
    }
    let decodes = first_frame(input).is_ok();
    media_cache::remember(
        "picture",
        input,
        if decodes { "1" } else { &not_by_this_build },
    );
    Some(decodes)
}

/// A name for this build of the program: its executable's size and modification time. What a build's decoders
/// could not read is remembered under it, so that a newer build tries again instead of trusting the old answer.
#[must_use]
pub fn build_tag() -> &'static str {
    static TAG: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    TAG.get_or_init(|| {
        let metadata = std::env::current_exe()
            .ok()
            .and_then(|exe| std::fs::metadata(exe).ok());
        let modified = metadata
            .as_ref()
            .and_then(|metadata| metadata.modified().ok())
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |since| since.as_secs());
        let len = metadata.map_or(0, |metadata| metadata.len());
        format!("{len:x}-{modified:x}")
    })
}

/// First frame of a video file as letterboxed RGB24 at the NTSC DVD frame size (for thumbnails).
pub fn first_frame(input: &Path) -> Result<(u32, u32, Vec<u8>), TranscodeError> {
    let source = source::Source::open(input)?;
    let rgb = picture::rgb_frame_at(&source, filmcraft_time::Tick(0))?;
    let expected = 720_usize.checked_mul(480).and_then(|n| n.checked_mul(3));
    if Some(rgb.len()) != expected {
        return Err(TranscodeError::Decode(
            "unexpected thumbnail frame size".to_string(),
        ));
    }
    Ok((720, 480, rgb))
}

/// The frame of a video file at `seconds` (clamped to the file) as letterboxed RGB24, 720 x 480 (monitor view).
pub fn frame_at(input: &Path, seconds: f64) -> Result<(u32, u32, Vec<u8>), TranscodeError> {
    FrameReader::open(input)?.frame(seconds)
}

/// How far apart [`FrameReader::first_bright_time`] looks.
pub const BRIGHT_STEP_SECONDS: f64 = 0.25;
/// How far [`FrameReader::first_bright_time`] looks.
pub const BRIGHT_SEARCH_SECONDS: f64 = 10.0;

/// How far apart [`FrameReader::first_chapter_poster`] looks: half a second, as Encore picks a new timeline's poster
/// frame (1;15 or 2;00 for clips that fade in from black).
pub const POSTER_STEP_SECONDS: f64 = 0.5;

/// Whether an RGB24 picture shows something to stand for a new timeline (Encore's first-chapter poster frame): more
/// than 0.1 % of its pixels have a channel above 180. Measured on Encore CS6's own picks (2026-11-23, a test
/// disc's clips): a fade from black whose brightest part has reached 165 is still passed over, one at 199 is taken,
/// whatever the average (a dim picture with a bright title counts; a mid-grey fade does not).
pub fn is_poster_lit(rgb: &[u8]) -> bool {
    const LEVEL: u8 = 180;
    let pixels = rgb.len() / 3;
    if pixels == 0 {
        return false;
    }
    let lit = rgb
        .as_chunks::<3>()
        .0
        .iter()
        .filter(|pixel| pixel.iter().any(|channel| *channel > LEVEL))
        .count();
    lit.saturating_mul(1000) > pixels
}

/// Whether an RGB24 picture is bright (not black): more than 2 % of its pixels have a channel above 40 (a fade from
/// black, letterbox bars and a dark scene with something in it are told apart from a black frame).
pub fn is_bright(rgb: &[u8]) -> bool {
    const LEVEL: u8 = 40;
    let pixels = rgb.len() / 3;
    if pixels == 0 {
        return false;
    }
    let lit = rgb
        .as_chunks::<3>()
        .0
        .iter()
        .filter(|pixel| pixel.iter().any(|channel| *channel > LEVEL))
        .count();
    lit.saturating_mul(50) > pixels
}

/// An audio file (or a video file's sound) held open for playback: read in order as interleaved stereo at the
/// output's rate.
pub struct AudioReader {
    source: source::Source,
    /// How its channels go into the stereo, once it is read.
    mix: std::sync::OnceLock<speakers::Mix>,
}

impl AudioReader {
    /// The most frames one read returns (ten seconds at 48 kHz), so a read's buffer is bounded.
    pub const MAX_READ_FRAMES: usize = 480_000;

    /// Opens a file with sound.
    ///
    /// # Errors
    ///
    /// When the file cannot be read or has no audio stream.
    pub fn open(input: &Path) -> Result<Self, TranscodeError> {
        Self::open_stream(input, 0)
    }

    /// Opens sound stream `stream` of a file (M6.418: 0 the first).
    ///
    /// # Errors
    ///
    /// When the file cannot be read or has no sound. (A file with fewer streams plays its first.)
    pub fn open_stream(input: &Path, stream: usize) -> Result<Self, TranscodeError> {
        let source = source::Source::open_audio_or_extracted(input)?.with_stream(stream);
        if !source.has_audio() {
            return Err(TranscodeError::Unsupported(format!(
                "{}: the file has no sound",
                input.display()
            )));
        }
        Ok(Self {
            source,
            mix: std::sync::OnceLock::new(),
        })
    }

    /// The length of the file in seconds.
    pub fn duration_seconds(&self) -> f64 {
        self.source.info().duration.0 as f64 / TICKS_PER_SECOND as f64
    }

    /// Up to `frames` stereo frames from frame `start` (counted at `rate`), interleaved left and right and
    /// downmixed as the disc's audio is; fewer (none) at the end.
    ///
    /// # Errors
    ///
    /// When the audio cannot be decoded.
    pub fn read_stereo(
        &self,
        start: u64,
        frames: usize,
        rate: u32,
    ) -> Result<Vec<f32>, TranscodeError> {
        let start = i64::try_from(start)
            .map_err(|_| TranscodeError::Unsupported("audio position too large".to_string()))?;
        let frames = frames.min(Self::MAX_READ_FRAMES);
        if frames == 0 || rate == 0 {
            return Ok(Vec::new());
        }
        let buffer = self.source.audio_to_the_end(start, frames, rate)?;
        let mix = self
            .mix
            .get_or_init(|| speakers::Mix::into(2, &self.source.speakers()));
        Ok(mix.interleaved(&buffer, buffer.frames().min(frames)))
    }

    /// [`Self::read_stereo`] after the file's end too (M6.1380: the sound of a video that goes on after its last picture,
    /// which the reader takes for the file's end, [`sound_past_pictures`]): `frames` frames, silent where there is no sound.
    ///
    /// # Errors
    ///
    /// When the audio cannot be decoded.
    pub fn read_stereo_on(
        &self,
        start: u64,
        frames: usize,
        rate: u32,
    ) -> Result<Vec<f32>, TranscodeError> {
        let start = i64::try_from(start)
            .map_err(|_| TranscodeError::Unsupported("audio position too large".to_string()))?;
        let frames = frames.min(Self::MAX_READ_FRAMES);
        if frames == 0 || rate == 0 {
            return Ok(Vec::new());
        }
        let buffer = self.source.audio(start, frames, rate)?;
        let mix = self
            .mix
            .get_or_init(|| speakers::Mix::into(2, &self.source.speakers()));
        Ok(mix.interleaved(&buffer, buffer.frames().min(frames)))
    }
}

/// How much later than asked a picture is taken (M6.449). A time carried in seconds (f64) can land a hair before
/// the frame it names: a test disc's chapter 7, tick 264 762 891 993 600 (frame 31 238 at 29.97), comes back as
/// tick …599.97, and the frame before a cut there was shown in its place (about 1 frame start in 40 at 29.97). A
/// microsecond is far past such error and far inside any frame.
pub const FRAME_SNAP_SECONDS: f64 = 1e-6;

/// The tick whose picture shows at `seconds` (0 for a bad or negative time): [`FRAME_SNAP_SECONDS`] later.
fn picture_tick(seconds: f64) -> i64 {
    if !seconds.is_finite() || seconds <= 0.0 {
        return 0;
    }
    // `as` saturates at the i64 range.
    ((seconds + FRAME_SNAP_SECONDS) * TICKS_PER_SECOND as f64) as i64
}

/// The widest frame [`FrameReader::frame_sized`] renders (UHD).
pub const MAX_FRAME_WIDTH: u32 = 3840;
/// The tallest frame [`FrameReader::frame_sized`] renders (UHD).
pub const MAX_FRAME_HEIGHT: u32 = 2160;

/// A video file held open for playback in the monitor: asking for the frames in order reuses the decoder, so the
/// next frame is cheap.
pub struct FrameReader {
    source: source::Source,
    /// The last frame [`FrameReader::field_sized`] decoded, for its other field.
    last_frame: std::sync::Mutex<
        Option<(
            filmcraft_time::Tick,
            std::sync::Arc<filmcraft_frame::VideoFrame>,
        )>,
    >,
    /// For [`FrameReader::pictures`] of an interlaced video, once it is known whether it is one.
    woven: std::sync::Mutex<Option<Option<deinterlace::Woven>>>,
    /// M6.1167: the pictures of a film in a progressive video of more ([`FrameReader::with_the_films_own_pictures`]).
    film: std::sync::Mutex<Option<film_pictures::FilmPictures>>,
    /// Where [`FrameReader::disc_field`]'s fields come from, once it is known.
    fields: std::sync::OnceLock<Option<stream_fields::FieldsFrom>>,
    /// M6.1282: the DVD title [`FrameReader::pictures`] are the whole frame of ([`FrameReader::as_a_dvd_title`]).
    dvd_title: Option<(Standard, bool)>,
    /// Keeps a conversion from using the same decoder while this one plays ([`FrameReader::open_to_show`]).
    _reading: Option<readers::Reading>,
}

/// The pictures [`FrameReader::pictures`] has decoded at once: each is made the size asked for on a thread of its own.
const DECODED_AT_ONCE: usize = 4;

impl FrameReader {
    /// Opens a video file.
    pub fn open(input: &Path) -> Result<Self, TranscodeError> {
        Ok(Self {
            source: source::Source::open(input)?,
            last_frame: std::sync::Mutex::new(None),
            woven: std::sync::Mutex::new(None),
            film: std::sync::Mutex::new(None),
            fields: std::sync::OnceLock::new(),
            dvd_title: None,
            _reading: None,
        })
    }

    /// Opens a video file to play it or to show one picture of it after another: with the decoder everything in the window
    /// shares, but not together with a conversion of the file (M6.1054).
    pub fn open_to_show(input: &Path) -> Result<Self, TranscodeError> {
        Ok(Self::shown(readers::to_show(input)?))
    }

    /// M6.1501: [`Self::open_to_show`] for what plays after what plays now, made ready meanwhile: when that is of the same file,
    /// with a decoder of its own.
    pub fn open_to_show_next(input: &Path) -> Result<Self, TranscodeError> {
        Ok(Self::shown(readers::to_show_next(input)?))
    }

    fn shown((source, reading): (source::Source, readers::Reading)) -> Self {
        Self {
            source,
            last_frame: std::sync::Mutex::new(None),
            woven: std::sync::Mutex::new(None),
            film: std::sync::Mutex::new(None),
            fields: std::sync::OnceLock::new(),
            dvd_title: None,
            _reading: Some(reading),
        }
    }

    /// Opens a video file with a decoder of its own, not the one shared with every other reader of the file
    /// (M6.486): asking it for pictures far apart does not move the shared decoder (the monitor's playback) away.
    pub fn open_own(input: &Path) -> Result<Self, TranscodeError> {
        Ok(Self {
            source: source::Source::open_own(input)?,
            last_frame: std::sync::Mutex::new(None),
            woven: std::sync::Mutex::new(None),
            film: std::sync::Mutex::new(None),
            fields: std::sync::OnceLock::new(),
            dvd_title: None,
            _reading: None,
        })
    }

    /// The same file for the pictures of a disc of `rate` (numerator, denominator) frames a second: each of them at the
    /// time it really has, as a title's conversion takes it (M6.828; M6.813 for times rounded to milliseconds, M6.814
    /// for film with 3:2 pulldown).
    #[must_use]
    pub fn on_a_disc_of(mut self, rate: (u32, u32)) -> Self {
        self.source = self.source.on_a_disc_of(rate);
        self
    }

    /// M6.1071: the same file for pictures that go on a disc, which has to come out the same each time: of two pictures
    /// that the file shows at the same time always the same one. The whole of a Matroska file is gone through for it once.
    #[must_use]
    pub fn with_same_times(mut self) -> Self {
        self.source = self.source.with_same_times();
        self
    }

    /// M6.1167: the same file for the [`FrameReader::pictures`] of a disc of `rate` (numerator, denominator) frames a second,
    /// `interlaced` or not, asked for one after the other: of a film that the file has in more pictures than the film's own,
    /// each picture in turn, as a title and a menu's background show them (M6.1148, M6.1154). Whether there is one takes some
    /// hundred pictures of the file, once.
    #[must_use]
    pub fn with_the_films_own_pictures(mut self, rate: (u32, u32), interlaced: bool) -> Self {
        let fields = interlaced
            .then(|| stream_fields::FieldsFrom::of(&self.source, rate))
            .flatten();
        let mut film = film_pictures::FilmPictures::of(&self.source, rate, fields);
        let woven = deinterlace::Woven::of(&self.source).map(|woven| woven.with_film(film.take()));
        self.woven = std::sync::Mutex::new(Some(woven));
        self.film = std::sync::Mutex::new(film);
        self
    }

    /// M6.846: [`FrameReader::on_a_disc_of`] when `fps` is how many frames a second a disc has, as the monitor and the
    /// Project Preview play it; the same reader for any other number.
    #[must_use]
    pub fn at_disc_fps(self, fps: f64) -> Self {
        const RATES: [(u32, u32); 6] = [
            (24_000, 1001),
            (24, 1),
            (25, 1),
            (30_000, 1001),
            (50, 1),
            (60_000, 1001),
        ];
        let rate = RATES
            .into_iter()
            .find(|(num, den)| (f64::from(*num) / f64::from(*den) - fps).abs() < 0.005);
        match rate {
            Some(rate) => self.on_a_disc_of(rate),
            None => self,
        }
    }

    /// The length of the video in seconds.
    pub fn duration_seconds(&self) -> f64 {
        self.source.info().duration.0 as f64 / TICKS_PER_SECOND as f64
    }

    /// When the first bright (non-black) picture from `seconds` is (Encore's still video thumbnail without a poster
    /// frame), looking every [`BRIGHT_STEP_SECONDS`] for up to [`BRIGHT_SEARCH_SECONDS`]; `seconds` when none is
    /// bright.
    pub fn first_bright_time(&self, seconds: f64) -> Result<f64, TranscodeError> {
        let start = if seconds.is_finite() {
            seconds.max(0.0)
        } else {
            0.0
        };
        let end = (start + BRIGHT_SEARCH_SECONDS).min(self.duration_seconds());
        let mut step = 0_u32;
        loop {
            let time = start + f64::from(step) * BRIGHT_STEP_SECONDS;
            if step > 0 && time >= end {
                return Ok(start);
            }
            if is_bright(&self.stored_picture(time)?) {
                return Ok(time);
            }
            step = step.saturating_add(1);
        }
    }

    /// The poster frame Encore gives a new timeline's first chapter: none when the picture at the start shows
    /// something ([`is_poster_lit`]); otherwise the first half second (0.5 s, 1 s, 1.5 s…, up to
    /// [`BRIGHT_SEARCH_SECONDS`] and the end of the file) that does, or none when nothing does.
    pub fn first_chapter_poster(&self) -> Result<Option<f64>, TranscodeError> {
        if is_poster_lit(&self.stored_picture(0.0)?) {
            return Ok(None);
        }
        let end = BRIGHT_SEARCH_SECONDS.min(self.duration_seconds());
        let mut step = 1_u32;
        loop {
            let time = f64::from(step) * POSTER_STEP_SECONDS;
            if time >= end {
                return Ok(None);
            }
            if is_poster_lit(&self.stored_picture(time)?) {
                return Ok(Some(time));
            }
            step = step.saturating_add(1);
        }
    }

    /// The picture at `seconds` (clamped to the file) without letterbox or pillarbox bars, as RGB24: (width,
    /// height, pixels). A video thumbnail stretches it over its area, as Encore shows the whole picture there.
    pub fn picture(&self, seconds: f64) -> Result<(u32, u32, Vec<u8>), TranscodeError> {
        self.pictures(&[seconds], (0, 0)).pop().unwrap_or_else(|| {
            Err(TranscodeError::Decode(
                "no picture was asked for".to_string(),
            ))
        })
    }

    /// M6.1282: [`FrameReader::pictures`] as the whole frame of a DVD's title of `standard` that is 16:9 when `wide`
    /// (720 pixels wide): the picture where the title has it, in the middle 704 of them, and the black bars beside it.
    /// Encore CS6's video thumbnail on a DVD's menu stretches that frame over its area, side bars and all.
    #[must_use]
    pub fn as_a_dvd_title(mut self, standard: Standard, wide: bool) -> Self {
        self.dvd_title = Some((standard, wide));
        self
    }

    /// M6.815: [`FrameReader::picture`] at each of the times `seconds`, in that order: each at least `least` pixels
    /// wide and tall where the video has them (the whole frame of [`FrameReader::as_a_dvd_title`]). An interlaced video's are each the moment of one field: the two fields of
    /// a frame were mixed. A video playing in a menu's button asks for a few frames at a time, so that they are made
    /// smaller beside each other.
    pub fn pictures(
        &self,
        seconds: &[f64],
        least: (u32, u32),
    ) -> Vec<Result<(u32, u32, Vec<u8>), TranscodeError>> {
        use rayon::prelude::*;
        let mut out = Vec::with_capacity(seconds.len());
        for times in seconds.chunks(DECODED_AT_ONCE) {
            let decoded = self.moments(times);
            let title = self.dvd_title;
            out.par_extend(decoded.into_par_iter().map(|moment| {
                let frame = moment?.frame();
                match title {
                    Some((standard, wide)) => picture::rgb_dvd_frame(&frame, standard, wide),
                    None => picture::rgb_picture(&frame, least),
                }
            }));
        }
        out
    }

    /// M6.1082: the picture at `seconds` (clamped to the file) as it is decoded, an interlaced one the moment of one field:
    /// for a video of a DVD's kind of pictures (8 bits, 4:2:0).
    #[must_use]
    pub fn planes(&self, seconds: f64) -> Option<disccraft_mpeg2venc::Frame420> {
        use filmcraft_frame::{Chroma, PixelData};
        let frame = self.moments(&[seconds]).pop()?.ok()?.frame();
        let PixelData::Yuv8 {
            planes: [y, cb, cr],
            chroma: Chroma::C420,
            ..
        } = &frame.data
        else {
            return None;
        };
        Some(disccraft_mpeg2venc::Frame420 {
            width: u16::try_from(frame.width).ok()?,
            height: u16::try_from(frame.height).ok()?,
            y: y.to_vec(),
            cb: cb.to_vec(),
            cr: cr.to_vec(),
        })
    }

    /// What the pictures at `times` (seconds) are made of.
    fn moments(&self, times: &[f64]) -> Vec<Result<deinterlace::Moment, TranscodeError>> {
        let mut woven = self
            .woven
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let woven = woven.get_or_insert_with(|| deinterlace::Woven::of(&self.source));
        let mut film = self
            .film
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        times
            .iter()
            .map(|seconds| {
                let time = self.tick_at(*seconds);
                match woven.as_mut() {
                    Some(woven) => woven.moment(&self.source, time),
                    None => film_pictures::picture_at(&self.source, film.as_mut(), time)
                        .map(deinterlace::Moment::whole),
                }
            })
            .collect()
    }

    /// The picture at `seconds` as it is stored, for a question about its brightness.
    fn stored_picture(&self, seconds: f64) -> Result<Vec<u8>, TranscodeError> {
        let frame = self.source.video_frame(self.tick_at(seconds))?;
        Ok(picture::rgb_picture(&frame, (0, 0))?.2)
    }

    /// `seconds` as a time inside the file.
    fn tick_at(&self, seconds: f64) -> filmcraft_time::Tick {
        let duration = self.source.info().duration.0;
        let last = duration.saturating_sub(1).max(0);
        filmcraft_time::Tick(picture_tick(seconds).clamp(0, last))
    }

    /// The frame at `seconds` (clamped to the file) as letterboxed RGB24, 720 x 480.
    pub fn frame(&self, seconds: f64) -> Result<(u32, u32, Vec<u8>), TranscodeError> {
        let rgb = picture::rgb_frame_at(&self.source, self.tick_at(seconds))?;
        Ok((720, 480, rgb))
    }

    /// The frame at `seconds` (clamped to the file) as RGB24 at `width` x `height` with square pixels, the picture
    /// fitted in with bars as the HD transcode renders it (a Blu-ray HD title in the preview): (width, height,
    /// pixels). The size is kept within 16 x 16 and [`MAX_FRAME_WIDTH`] x [`MAX_FRAME_HEIGHT`].
    pub fn frame_sized(
        &self,
        seconds: f64,
        width: u32,
        height: u32,
    ) -> Result<(u32, u32, Vec<u8>), TranscodeError> {
        let width = width.clamp(16, MAX_FRAME_WIDTH);
        let height = height.clamp(16, MAX_FRAME_HEIGHT);
        let frame = self.source.video_frame(self.tick_at(seconds))?;
        let rgb = hd::render_fit(&frame, width, height)?;
        Ok((width, height, rgb))
    }

    /// [`FrameReader::frame_sized`] of one field of the frame at `seconds`: its top field (`top`) or its bottom one,
    /// as a whole picture (M6.574: the Project Preview shows an interlaced disc's fields one after the other). The
    /// frame is decoded once for its two fields.
    pub fn field_sized(
        &self,
        seconds: f64,
        width: u32,
        height: u32,
        top: bool,
    ) -> Result<(u32, u32, Vec<u8>), TranscodeError> {
        let width = width.clamp(16, MAX_FRAME_WIDTH);
        let height = height.clamp(16, MAX_FRAME_HEIGHT);
        let time = self.tick_at(seconds);
        let mut last = self
            .last_frame
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let frame = match last.as_ref() {
            Some((at, frame)) if *at == time => frame.clone(),
            _ => {
                let frame = self.source.video_frame(time)?;
                *last = Some((time, frame.clone()));
                frame
            }
        };
        drop(last);
        let rgb = hd::render_fit(&fields::field_picture(&frame, top), width, height)?;
        Ok((width, height, rgb))
    }

    /// M6.955: how many seconds after a field's time its picture is to be asked for, as a title's are (one that starts
    /// that little later is the field's: a file's times are rounded).
    #[must_use]
    pub fn field_lateness(&self) -> f64 {
        let slack = if deinterlace::field_order(&self.source).is_some() {
            stream_fields::SLACK
        } else {
            self.source.field_slack()
        };
        slack as f64 / TICKS_PER_SECOND as f64
    }

    /// M6.958: whether the two fields of a frame of a disc interlaced at `rate` (numerator, denominator) frames a second
    /// show two moments of the video, each the one at its time ([`kept_fields`]).
    #[must_use]
    pub fn has_two_moments(&self, rate: (u32, u32)) -> bool {
        stream_fields::FieldsFrom::of(&self.source, rate).is_some()
    }

    /// Picture `index` of a disc interlaced at `fps` frames a second that shows the video with its fields two moments
    /// ([`kept_fields`], `top_first`), twice `fps` pictures a second: field `index` as a whole picture, the first or the
    /// second of frame `index / 2` ([`FrameReader::field_sized`]), or (M6.785) the source's frame that field is made
    /// from, when it is progressive of another rate (M6.955: film's pictures for three fields and two in turn), or
    /// (M6.956) the moment of the source's field, when it is interlaced of another rate.
    pub fn disc_field(
        &self,
        index: i64,
        (fps, top_first): (f64, bool),
        (width, height): (u32, u32),
    ) -> Result<(u32, u32, Vec<u8>), TranscodeError> {
        let from = *self.fields.get_or_init(|| {
            let rate = self.source.info().video.as_ref()?.frame_rate;
            let frames = rate.num as f64 / rate.den.max(1) as f64;
            stream_fields::FieldsFrom::at(self.source.path(), frames, fps)
        });
        let slack = if from == Some(stream_fields::FieldsFrom::Frames) {
            self.source.field_slack()
        } else {
            stream_fields::SLACK
        };
        let seconds = index as f64 / (2.0 * fps) + slack as f64 / TICKS_PER_SECOND as f64;
        match from {
            Some(stream_fields::FieldsFrom::Frames) => {
                return self.frame_sized(seconds, width, height);
            }
            Some(stream_fields::FieldsFrom::Moments) => {
                let width = width.clamp(16, MAX_FRAME_WIDTH);
                let height = height.clamp(16, MAX_FRAME_HEIGHT);
                let moment = self.moments(&[seconds]).pop().unwrap_or_else(|| {
                    let none = "no picture was asked for".to_string();
                    Err(TranscodeError::Decode(none))
                })?;
                let rgb = hd::render_fit(&moment.frame(), width, height)?;
                return Ok((width, height, rgb));
            }
            Some(stream_fields::FieldsFrom::Fields(_)) | None => {}
        }
        let second = index.rem_euclid(2) == 1;
        let frame = index.div_euclid(2) as f64 / fps;
        self.field_sized(frame, width, height, top_first != second)
    }
}

/// M6.574: whether the fields of a disc's frames, interlaced at `rate` (numerator, denominator) frames a second, are two
/// moments of the video at `input`, and which comes first (`true` the top one), as the DVD and HD encodes make them:
/// interlaced video (by its headers, [`field_type`]) at that rate keeps its fields, each scaled on its own, and video
/// of another rate gives each field the picture shown at its time ([`has_a_frame_a_field`], [`is_paced_by_fields`],
/// [`has_moments_of_another_rate`]). `None`: each of the disc's frames is one of the video's.
#[must_use]
pub fn kept_fields(input: &Path, rate: (u32, u32)) -> Option<bool> {
    fields_from(input, rate).map(|(from, _)| from.top_first())
}

/// [`kept_fields`] as a transcode that makes fields as `made` says codes them: the fields made of pictures of their own
/// times (a source of another rate) the bottom one first on a DVD (M6.1319) and an NTSC SD Blu-ray (M6.1316), as the
/// Project Preview must show them (it had shown them the top one first).
#[must_use]
pub fn made_fields_top_first(input: &Path, rate: (u32, u32), made: MadeFields) -> Option<bool> {
    fields_from(input, rate).map(|(from, _)| made.top_first(from))
}

/// M6.1332: [`made_fields_top_first`] of a transcode whose asset chooses its own field order (`chosen`,
/// [`TranscodeOptions::field_order`]): none where it is progressive (each frame one moment), the order chosen of the fields
/// made of pictures of their own times. An interlaced source's of the disc's rate keep their own: turned round to the
/// other order, its fields are still the same moments one after the other.
#[must_use]
pub fn chosen_fields_top_first(
    input: &Path,
    rate: (u32, u32),
    made: MadeFields,
    chosen: Option<disccraft_project::FieldOrder>,
) -> Option<bool> {
    if chosen == Some(disccraft_project::FieldOrder::Progressive) {
        return None;
    }
    let chosen = chosen.and_then(disccraft_project::FieldOrder::top_first);
    fields_from(input, rate).map(|(from, _)| match (from, chosen) {
        (
            stream_fields::FieldsFrom::Frames | stream_fields::FieldsFrom::Moments,
            Some(top_first),
        ) => top_first,
        _ => made.top_first(from),
    })
}

/// Where the fields of a disc interlaced at `rate` come from in the video at `input`, and the video's frames a second and
/// the disc's; `None`: each of the disc's frames is one of the video's.
fn fields_from(input: &Path, rate: (u32, u32)) -> Option<(stream_fields::FieldsFrom, (f64, f64))> {
    let disc = f64::from(rate.0) / f64::from(rate.1.max(1));
    let fps = probe_video(input).ok()?.fps;
    let from = stream_fields::FieldsFrom::at(input, fps, disc)?;
    Some((from, (fps, disc)))
}

/// M6.955: whether the pictures of the video at `input` are given to the fields of a disc interlaced at `rate` (numerator,
/// denominator) frames a second, each field the one shown at its time, though they are not about twice as many: film
/// (shown for three fields and two in turn on an NTSC disc), and other progressive video whose pictures fill no whole
/// number of the disc's frames. They had been given to whole frames, one in a few shown twice as long as the others (the
/// conversions' caches make those again).
#[must_use]
pub fn is_paced_by_fields(input: &Path, rate: (u32, u32)) -> bool {
    fields_from(input, rate).is_some_and(|(from, (fps, disc))| {
        from == stream_fields::FieldsFrom::Frames && !stream_fields::is_twice_as_fast(fps, disc)
    })
}

/// M6.1316: whether the fields of a disc's frames, interlaced at `rate` (numerator, denominator) frames a second, are made
/// of pictures of the video at `input` of their own times: progressive video of another rate ([`is_paced_by_fields`],
/// [`has_a_frame_a_field`]) or interlaced video of another rate, made the moments of its fields
/// ([`has_moments_of_another_rate`]); not those of interlaced video at the disc's rate, which keep their order. An NTSC
/// SD Blu-ray makes them the bottom field first ([`MadeFields::BottomFirst`]; the top one first before): the encodes'
/// caches make those again.
#[must_use]
pub fn makes_its_fields(input: &Path, rate: (u32, u32)) -> bool {
    fields_from(input, rate).is_some_and(|(from, _)| {
        matches!(
            from,
            stream_fields::FieldsFrom::Frames | stream_fields::FieldsFrom::Moments
        )
    })
}

/// M6.1319: whether a transcode that makes fields as `made` says makes those of the video at `input`, on a disc interlaced
/// at `rate` (numerator, denominator) frames a second, the bottom one first ([`makes_its_fields`]): the encodes' caches
/// make those again (they were the top one first).
#[must_use]
pub fn makes_its_fields_bottom_first(input: &Path, rate: (u32, u32), made: MadeFields) -> bool {
    fields_from(input, rate).is_some_and(|(from, _)| {
        matches!(
            from,
            stream_fields::FieldsFrom::Frames | stream_fields::FieldsFrom::Moments
        ) && !made.top_first(from)
    })
}

/// Whether the video at `input` is interlaced, each of its frames two fields of two moments ([`field_type`]).
#[must_use]
pub fn is_interlaced(input: &Path) -> bool {
    matches!(
        field_type(input),
        Some(FieldType::UpperFirst | FieldType::LowerFirst)
    )
}

/// M6.956: whether the video at `input` is interlaced at another rate than a disc's of `rate` (numerator, denominator)
/// frames a second, interlaced too: each of the disc's fields shows the moment of its field shown then. They had been
/// given one moment a frame, half of them left out (the conversions' caches make those again).
#[must_use]
pub fn has_moments_of_another_rate(input: &Path, rate: (u32, u32)) -> bool {
    fields_from(input, rate).is_some_and(|(from, (fps, disc))| match from {
        stream_fields::FieldsFrom::Moments => true,
        stream_fields::FieldsFrom::Fields(_) => (fps - disc).abs() >= 0.01,
        stream_fields::FieldsFrom::Frames => false,
    })
}

/// M6.785: whether each field of a disc interlaced at `rate` (numerator, denominator) frames a second is made from a
/// frame of its own of the video at `input`: progressive, with about twice as many frames (59.94p or 50p footage).
#[must_use]
pub fn has_a_frame_a_field(input: &Path, rate: (u32, u32)) -> bool {
    let wanted = f64::from(rate.0) / f64::from(rate.1.max(1));
    probe_video(input).is_ok_and(|video| stream_fields::is_twice_as_fast(video.fps, wanted))
        && matches!(field_type(input), Some(FieldType::Progressive) | None)
}

/// M6.790: whether the video at `input` is interlaced with more than 8-bit 4:2:0: chroma on every line (4:2:2, NTSC
/// DV's 4:1:1), whose two fields' colours were mixed, or shifted towards one another, when it was converted; or more
/// bits a sample, scaled a field at a time even where nothing moves (the conversions' caches make those again).
#[must_use]
pub fn is_interlaced_with_full_chroma(input: &Path) -> bool {
    if matches!(field_type(input), Some(FieldType::Progressive) | None) {
        return false;
    }
    if let Some(known) = media_cache::fact("full chroma", input) {
        return known == "1";
    }
    let Some(frame) = source::Source::open(input)
        .ok()
        .and_then(|source| source.video_frame(filmcraft_time::Tick(0)).ok())
    else {
        return false;
    };
    let found = plane_colour::has_full_chroma(&frame)
        || matches!(
            frame.data,
            filmcraft_frame::PixelData::Yuv16 {
                chroma: filmcraft_frame::Chroma::C420,
                ..
            }
        );
    media_cache::remember("full chroma", input, if found { "1" } else { "0" });
    found
}

/// How many sound streams the file at `input` has (M6.418): an MKV's languages, a camcorder's two stereo pairs, …;
/// 0 when it cannot be read as media (a raw AC-3 or DTS file, which has one, reads as 0 here too).
///
/// M6.1477: remembered while the file stays as it is, the same whether or not its sound that moved is heard as one
/// ([`JoinedSounds`]): an import asks for it on the window's thread, which read each such recording through to open it again.
#[must_use]
pub fn audio_stream_count(input: &Path) -> usize {
    static KNOWN: Answers<(), usize> = Answers::new();
    let count = || {
        source::Source::open(input)
            .or_else(|_| source::Source::open_audio_or_extracted(input))
            .ok()
            .map(|source| source.audio_streams())
    };
    // (What a Craft document sounds like may change with another file's.)
    let file = match session::is_document(input) {
        true => None,
        false => media_cache::FileKey::of(input).map(media_cache::FileKey::apart),
    };
    KNOWN.of_file(file, (), count).unwrap_or(0)
}

/// Duration of an audio-only media file in seconds. A raw AC-3 elementary stream (which the openers do not
/// read) is measured from its sync frames: 1536 samples each.
pub fn probe_audio_seconds(input: &Path) -> Result<f64, TranscodeError> {
    // A raw AC-3 file tells its length from a few of its frames and its size: it is not decoded for that.
    if raw_ac3::is_raw_ac3(input)
        && let Some(seconds) = raw_ac3::seconds(input)
    {
        return Ok(seconds);
    }
    if let Some(seconds) = media_cache::fact("audio", input)
        .or_else(|| told("audio", input))
        .and_then(|text| text.parse::<f64>().ok())
        // (M6.1115: 0 was told of a Blu-ray's clip of DTS alone.)
        .filter(|seconds| seconds.is_finite() && *seconds > 0.0)
        // M6.827: sound measured as long as the picture was without its last pictures.
        .filter(|seconds| Some(*seconds) != seconds_without_the_last_pictures(input))
        // M6.859: or as the sound that runs on after it.
        .filter(|seconds| Some(*seconds) != seconds_with_the_sound_after(input))
    {
        return Ok(seconds);
    }
    let seconds = match mkv_probe::quick(input).filter(|probe| probe.has_audio) {
        // A Matroska video's sound is as long as the file.
        Some(probe) => probe.seconds,
        None => match source::Source::open_audio(input) {
            Ok(source) => source.info().duration.0 as f64 / 254_016_000_000.0,
            Err(error) => match ac3_seconds(input) {
                Some(seconds) => seconds,
                // A transport stream whose video the media reader refuses: its sound is as long as the file.
                None => ts_probe::quick(input)
                    .filter(|probe| probe.has_audio)
                    .map(|probe| probe.seconds)
                    .ok_or(error)?,
            },
        },
    };
    media_cache::remember("audio", input, &seconds.to_string());
    Ok(seconds)
}

/// The length of a raw AC-3 file from its frame count, `None` when it is not AC-3. Files past 64 MiB are
/// not read (a sanity bound; DVD audio is far smaller).
///
/// M6.1724: one that does not start with an AC-3 frame's sync word is not read further, as its frames are read from its
/// first byte on (`parse_ac3`): all of a video file without sound (an MPEG-2 elementary stream) was read each time the
/// length of its sound was asked, on the window's thread too. Nothing is remembered of it: a head that could not be
/// read (a drive that went away) is read again next time.
fn ac3_seconds(input: &Path) -> Option<f64> {
    const MAX_AC3_BYTES: u64 = 64 * 1024 * 1024;
    let metadata = std::fs::metadata(input).ok()?;
    if metadata.len() > MAX_AC3_BYTES || !starts_as_ac3(input) {
        return None;
    }
    let data = crate::read_trouble::read_file(input).ok()?;
    let stream = disccraft_psmux::es::parse_ac3(&data, 0).ok()?;
    if stream.sample_rate == 0 || stream.frames.is_empty() {
        return None;
    }
    // Frame counts are small; the float holds them exactly.
    Some(stream.frames.len() as f64 * 1536.0 / f64::from(stream.sample_rate))
}

/// M6.1724: whether the file at `input` starts with an AC-3 frame's sync word (ATSC A/52, syncinfo: 0x0B77); `false`
/// also when its first two bytes cannot be read.
fn starts_as_ac3(input: &Path) -> bool {
    let mut sync = [0_u8; 2];
    crate::read_trouble::open_file(input)
        .and_then(|mut file| std::io::Read::read_exact(&mut file, &mut sync))
        .is_ok_and(|()| sync == [0x0B, 0x77])
}

/// Feeds the first `frames` frames of a video file (RGB24 at the DVD frame size and rate, letterboxed for a 16:9
/// screen when `wide`, M6.406, else a 4:3 one) to `f`: a motion menu's background ([`MenuVideo`]).
pub fn for_each_frame(
    input: &Path,
    standard: Standard,
    frames: u64,
    wide: bool,
    f: &mut dyn FnMut(u64, &[u8]) -> Result<(), String>,
) -> Result<(), TranscodeError> {
    let mut video = MenuVideo::dvd(input, standard, wide)?;
    (0..frames).try_for_each(|index| {
        let rgb = video.frame(index)?.rgb()?;
        f(index, &rgb).map_err(TranscodeError::Encode)
    })
}

/// M6.804: the `frames` frames `pictures` makes as a DVD's MPEG-2 video elementary stream with a sequence end, coded
/// as a title's video is ([`transcode`]: B pictures, the rate shared out by a first look at the frames, GOPs that start
/// on `options`' `gop_starts`). `pictures` gives its frames to what it is called with, and is called once for each time
/// they are gone over. `top_first`: of frames whose two fields are two moments, whether the top one comes first. For a
/// moving menu.
///
/// # Errors
///
/// When `options` are out of range, `pictures` fails or the transcodes are asked to stop.
pub fn encode_frames(
    frames: u64,
    pictures: &mut dyn FnMut(&mut TakePicture<'_>) -> Result<(), TranscodeError>,
    top_first: Option<bool>,
    options: &TranscodeOptions,
) -> Result<Vec<u8>, TranscodeError> {
    let mut data = Vec::new();
    encode_frames_to(
        &mut |piece| {
            data.extend_from_slice(piece);
            Ok(())
        },
        frames,
        pictures,
        top_first,
        options,
    )?;
    Ok(data)
}

/// M6.1401: [`encode_frames`], the stream given to `write` a picture at a time: a long menu's is not in memory whole.
///
/// # Errors
///
/// As [`encode_frames`], and when `write` fails.
pub fn encode_frames_to(
    write: &mut dyn FnMut(&[u8]) -> Result<(), TranscodeError>,
    frames: u64,
    pictures: &mut dyn FnMut(&mut TakePicture<'_>) -> Result<(), TranscodeError>,
    top_first: Option<bool>,
    options: &TranscodeOptions,
) -> Result<(), TranscodeError> {
    picture::encode_pictures_to(
        write,
        &mut |_, take| pictures(take),
        top_first,
        options,
        (options.max_bitrate.max(options.video_bitrate), None),
        frames,
        &mut |_| (),
    )
}

#[cfg(test)]
mod tests {
    use super::{TICKS_PER_SECOND, is_bright, is_poster_lit, is_wide, picture_tick};

    /// M6.1332: a frame's fields turned round as Encore's: each line of the other field's two around it averaged (rounded
    /// up), the first line of the top field and the last of the bottom one the one next to them; a plane of another
    /// size as it was.
    #[test]
    fn turned_fields_are_the_other_fields_lines_averaged() {
        // Six lines of two samples: the top field's lines 10, 30, 50, the bottom field's 20, 40, 61.
        let plane = [10, 10, 20, 20, 30, 30, 40, 40, 50, 50, 61, 61];
        let turned = super::turned_fields(&plane, 2);
        let lines: Vec<u8> = turned.iter().step_by(2).copied().collect();
        assert_eq!(lines, [20, 20, 30, 40, 51, 50]);
        assert!(turned.chunks(2).all(|line| line.first() == line.last()));
        // Twice turned: the same fields again, each moved back (softer).
        let back: Vec<u8> = super::turned_fields(&turned, 2)
            .iter()
            .step_by(2)
            .copied()
            .collect();
        assert_eq!(back, [20, 25, 30, 41, 45, 51]);
        // A plane that is not whole lines, or one line, stays as it was.
        assert_eq!(super::turned_fields(&plane[..11], 2), plane[..11]);
        assert_eq!(super::turned_fields(&plane[..2], 2), plane[..2]);
        assert_eq!(super::turned_fields(&plane, 0), plane);
    }

    #[test]
    fn a_frame_start_in_seconds_shows_that_frame() {
        // Every frame start of three hours at 29.97 and 23.976, carried as seconds, lands inside its own frame (a
        // test disc's chapter 7, frame 31 238, showed the frame before a cut).
        for (numerator, denominator) in [(30_000_i64, 1001_i64), (24_000, 1001)] {
            let frame_ticks = TICKS_PER_SECOND / numerator * denominator;
            for frame in 0..(3 * 3600 * numerator / denominator) {
                let start = frame * frame_ticks;
                let tick = picture_tick(start as f64 / TICKS_PER_SECOND as f64);
                assert!(
                    (start..start + frame_ticks).contains(&tick),
                    "frame {frame} at {numerator}/{denominator}: tick {tick}, frame from {start}"
                );
            }
        }
        assert_eq!(picture_tick(-1.0), 0);
        assert_eq!(picture_tick(f64::NAN), 0);
    }

    #[test]
    fn a_picture_is_wide_from_its_display_aspect() {
        // 16:9 in square pixels (HD), anamorphic DVD and HDV.
        assert!(is_wide(1280, 720, (1, 1)));
        assert!(is_wide(1920, 1080, (1, 1)));
        assert!(is_wide(720, 480, (32, 27)));
        assert!(is_wide(720, 576, (64, 45)));
        assert!(is_wide(1440, 1080, (4, 3)));
        // 4:3 DVD, and a 720×480 frame that does not say (1.5: not 16:9).
        assert!(!is_wide(720, 480, (8, 9)));
        assert!(!is_wide(720, 576, (16, 15)));
        assert!(!is_wide(720, 480, (1, 1)));
        assert!(!is_wide(720, 480, (0, 0)));
        assert!(!is_wide(640, 480, (1, 1)));
        // Hostile sizes do not overflow.
        assert!(is_wide(u32::MAX, 1, (u32::MAX, 1)));
        assert!(!is_wide(0, 0, (0, 0)));
    }

    #[test]
    fn a_black_frame_is_not_bright_but_a_dark_scene_with_something_in_it_is() {
        // 100 pixels: all black (video black may be a little above 0).
        let black = vec![16_u8; 300];
        assert!(!is_bright(&black));
        // One lit pixel in a hundred: still black (noise, a logo's corner).
        let mut speck = black.clone();
        if let Some(pixel) = speck.get_mut(0..3) {
            pixel.copy_from_slice(&[200, 200, 200]);
        }
        assert!(!is_bright(&speck));
        // Three lit pixels in a hundred: something is there.
        let mut lit = black.clone();
        for index in [0_usize, 30, 60] {
            if let Some(pixel) = lit.get_mut(index..index + 3) {
                pixel.copy_from_slice(&[0, 90, 0]);
            }
        }
        assert!(is_bright(&lit));
        assert!(!is_bright(&[]));
    }

    /// Encore's first-chapter poster takes a picture with something near white in it, not a dim one (a test disc's
    /// clips: brightest 165 passed over, 199 taken), and not a speck.
    #[test]
    fn a_poster_needs_something_near_white() {
        // 2000 pixels of video black.
        let black = vec![16_u8; 6000];
        assert!(!is_poster_lit(&black));
        // A fade whose brightest part is at 165 everywhere: still passed over.
        assert!(!is_poster_lit(&vec![165_u8; 6000]));
        // A dim picture with a bright title over 0.15 % of it: taken.
        let mut title = black.clone();
        for index in 0..3 {
            if let Some(pixel) = title.get_mut(index * 3..index * 3 + 3) {
                pixel.copy_from_slice(&[199, 199, 199]);
            }
        }
        assert!(is_poster_lit(&title));
        // Two bright pixels in 2000 (0.1 %): a speck, not taken.
        let mut speck = black;
        for index in 0..2 {
            if let Some(pixel) = speck.get_mut(index * 3..index * 3 + 3) {
                pixel.copy_from_slice(&[255, 255, 255]);
            }
        }
        assert!(!is_poster_lit(&speck));
        assert!(!is_poster_lit(&[]));
    }
}
