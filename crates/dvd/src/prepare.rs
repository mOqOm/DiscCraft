//! Prepare DVD title media by choosing passthrough or cached transcodes.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use disccraft_project::{
    AssetId, AssetKind, BdVideo, Capacity, ClipTrim, DiscKind, Project, Slideshow, Tick, Timeline,
    TimelineId, VideoStandard,
};
use disccraft_transcode::slideshow::{
    Motion, PieceCanvas, ShowCache, SlideFit, SlideInput, SlideTransition, Transition,
    render_slideshow, render_slideshow_audio, render_slideshow_hd,
};
use disccraft_transcode::{
    Answers, BluRayFlac, OneLook, Standard, TranscodeOptions, probe_seconds,
};

use crate::DvdError;
use crate::dts_track::DtsTrack;
use crate::project_look::{ProjectLook, remembered};
use disccraft_psmux::mux::{packed_lpcm_rate, packed_mpeg_rate, video_room};

mod anew;
mod as_it_is;
mod buffers;
#[cfg(test)]
mod built_room;
pub use buffers::{
    bd_big_buffer, bd_big_buffer_in, bd_player_misfit, bd_player_misfit_in, bd_player_misfits,
};
mod extras;
use extras::Extras;
mod fit;
pub use fit::{DiscFit, Watch as FitWatch, disc_fit, forget_fit};
mod looking;
pub(crate) use extras::subtitle_packs;
pub use looking::{any_still_looked_at, file_still_looked_at, still_looked_at};
mod gops;
pub use anew::frames_anew;
pub(crate) use gops::file_gops;
#[cfg(test)]
pub(crate) use gops::read_through;
pub use gops::{BdLongGop, LongGop, bd_long_gops, bd_mpeg2_long_gop, long_gop_cuts};
mod hd_budget;
mod image_room;
mod joined_pictures;
#[doc(hidden)]
pub use image_room::UncountedFileSystem;
mod joins;
pub use hd_budget::{
    HdBudget, hd_budget, hd_budgets, hd_default_kbps, hd_menu_kbps, hd_on_sd_title_bitrate,
};
mod paces;
pub use paces::{PaceMisfit, PlayedIn, pace_misfits};
mod black_like;
mod clip_sizes;
pub use clip_sizes::{ClipSizes, clip_sizes};
mod cache_room;
pub use cache_room::{
    TitleNotes, black_made_bytes, converted_video_bytes, joined_video_bytes,
    motion_menus_made_bytes, note_titles, sound_made_bytes, title_notes_of,
};
pub(crate) use cache_room::{note_title_videos, title_notes};
mod chapters_apart;
mod silent_tracks;
pub use silent_tracks::{SILENCE_SECONDS, with_silent_tracks};
mod hd_black;
#[cfg(test)]
mod looked_once;
mod over_room;
#[cfg(test)]
mod pinned;
#[cfg(test)]
mod shared_sound;
pub use hd_black::{hd_black_made_bytes, hd_black_notes_of, note_hd_blacks};
mod sound_only;
pub use sound_only::{
    CHAPTER_TAIL_FRAMES, black_after_video, built_black_seconds, check_title_length,
    content_end_frame, is_built_black, sound_end_frame, sound_file_frames, sound_frames_at,
    sound_only_frames, sound_only_seconds, title_end_frame, with_black_after_video,
    with_black_for_sound,
};
pub(crate) use sound_only::{black_files, built_black_bytes, video_end_frame};
mod still_clips;
pub use still_clips::{as_built, has_still_clips, is_still, still_frames, with_rendered_stills};
mod sound_room;
pub(crate) use over_room::tracks_past;
mod show_room;
pub use over_room::{ClipOverRoom, OverRoom, clips_over_room, title_room_kbps};
pub use show_room::ShowsIn;
pub use sound_room::{TooMuchSound, is_too_much_sound, too_much_sound};

/// LPCM stereo bitrate (a WAV audio track, used as it is).
pub(crate) const LPCM_STEREO_BITRATE: u32 = 1_536_000;
/// The bitrate of transcoded audio: AC-3 stereo at 192 kbit/s (Dolby Digital, as Encore transcodes a soundtrack).
pub(crate) const AC3_STEREO_BITRATE: u32 = disccraft_ac3enc::STEREO_KBPS * 1000;
/// The bitrate of transcoded 5.1 audio (M6.725): AC-3 3/2 + LFE at 448 kbit/s, a DVD's most.
pub(crate) const AC3_FIVE_ONE_BITRATE: u32 = disccraft_ac3enc::FIVE_ONE_KBPS * 1000;
/// The version of the AC-3 soundtracks in the cache (made from the cached WAVs). A new one whenever the encoder
/// makes other sound, so a project built before is encoded again from its WAVs (quick: the WAVs stay): `ac3-2` is
/// M9.124's encoder.
const AC3_CACHE_VERSION: &str = "ac3-2";
/// The versions before [`AC3_CACHE_VERSION`]: their soundtracks go when the new one is made.
const OLD_AC3_CACHE_VERSIONS: [&str; 1] = ["ac3-1"];

/// Maximum video bitrate accepted by the program stream muxer.
pub(crate) const MAX_MUX_VIDEO_BITRATE: u32 = 9_800_000;

pub(crate) const MIN_VIDEO_BITRATE: u32 = 2_000_000;
/// The lowest bit rate that the titles' videos are given to fit the disc.
const LOWEST_FITTED: f64 = 1_000_000.0;
/// M6.1712: what video converted at a constant rate takes of that rate (its target is its peak: a DVD's titles at the most
/// their sound leaves them, as beside two LPCM soundtracks, or a CBR preset's video). The rate control that keeps such a rate
/// (Test Model 5's) made 0.80 % to 1.23 % more at the best quality (6.536 Mbit/s, 60 and 120 s of noise and of a test pattern,
/// NTSC video for a PAL DVD) and up to 0.58 % more at a preset's (2 to 6.5 Mbit/s); the estimate counted the rate alone, and
/// a DVD of two such titles of a minute came out 0.91 MB larger than it. With some to spare. (One-pass VBR keeps to its
/// average: 0.03 % more at 4 Mbit/s.)
const CONSTANT_OVER: f64 = 1.015;
/// M6.1720: what an MPEG-2 conversion at a constant rate makes more than that besides [`CONSTANT_OVER`], however long it is,
/// bits: the buffer of the decoder that MP@ML's VBV has (1,835,008 bits, 229,376 bytes), which the rate control fills at the
/// start and leaves partly full at the end. Of 1 to 24 s of noise at 4 to 8 Mbit/s, CBR and at the peak, NTSC and PAL, a
/// conversion made 86 to 154 kB more than its rate, whatever its length (VBR: 0.06 % at most); so short ones were counted too
/// little (a PAL DVD of two titles of 6 s converted at the peak came out 45.5 kB larger than its estimate).
const CONSTANT_START_BITS: f64 = 1_835_008.0;
/// The part of a disc that [`capacity_bits`] keeps free for what multiplexing adds.
const RESERVE: f64 = 0.04;
const MAX_LPCM_AUDIO_BITRATE: u32 = 5 * LPCM_STEREO_BITRATE;
/// What a Blu-ray's transport stream carries of its elementary streams, bits a second: its 48 Mbit/s less the
/// packets' overhead (M6.347).
pub(crate) const BD_STREAMS_BITRATE: u32 = 46_000_000;

const HEAD_BYTES: usize = 65_536;
const SEQUENCE_HEADER_BYTES: usize = 11;
const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;
/// The version of what the cache keeps of the titles' videos and sounds (their conversions, the streams taken out of
/// them): another when the program makes another of the same source and settings, so that what it made before is not
/// taken. M6.1564: the test of `prepare/pinned.rs` fails when a DVD title's conversion makes another video and this was
/// not raised.
const CACHE_VERSION: &str = "disccraft-mpeg2venc-2";
/// The version of how a slideshow's video is drawn: a new one when its pictures change (13: M6.1347 Encore's Cube
/// Spin; 15: M6.1359 a narrow border's band whole pixels across an upright edge; 16: M6.1366 a Wipe's band across a
/// level or upright edge in Encore's steps; 17: M6.1372 those bands also on a Blu-ray (SD's fields, HD's square
/// pixels) and with Anti-Aliasing, none before the Wipe starts, their ends' pixels as Encore's, a narrow one at 16:9 as
/// wide as a wide one's).
const SLIDE_RENDER_VERSION: &str = "slides-17";
const TICKS_PER_SECOND: i64 = 254_016_000_000;

/// Bitrate budget for transcoded titles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Budget {
    /// Target video bitrate in bits per second.
    pub(crate) video_bitrate: u32,
    /// Maximum video bitrate in bits per second.
    pub(crate) max_bitrate: u32,
    /// The most a video's own average rate (M6.251) is taken for: `max_bitrate`, or less ([`Budget::with_peaks`]).
    pub(crate) max_average: u32,
    /// 16:9 anamorphic output (from the project settings).
    pub(crate) wide: bool,
    /// Largest audio bitrate among transcoded titles.
    pub(crate) audio_bitrate: u32,
    /// M6.1036: where clips meet, the pictures that cannot be sent in time are made smaller ([`joins`]).
    pub(crate) mended: bool,
}

impl Budget {
    /// This one, with the highest rate at `percent` of it, and the average one below that: at the highest rate all along,
    /// the encoder fills its buffer with the first pictures, which is what cannot be sent where clips meet.
    pub(crate) fn with_peaks(&self, percent: u32) -> Self {
        let max_bitrate = (self.max_bitrate / 100).saturating_mul(percent);
        let max_average = max_bitrate / 100 * 95;
        Self {
            max_bitrate,
            max_average,
            video_bitrate: self.video_bitrate.min(max_average),
            ..*self
        }
    }

    /// What `timeline`'s video is converted with, one after the other, when it cannot be sent beside its sound: first as it
    /// was but for the pictures where clips meet (M6.1036); then with the highest rate that the packs of the sound leave,
    /// where that is less (M6.1037: the packs of some PCM are far from full); then with lower peaks.
    pub(crate) fn after_late(&self, project: &Project, timeline: &Timeline) -> Vec<Self> {
        /// How much of the usual maximum bit rate it is then.
        const LOWER_PEAKS: [u32; 2] = [85, 70];
        let mended = Self {
            mended: true,
            ..*self
        };
        // (Less by half a percent is not what made it late. Whether the sound leaves too little for any video, only the
        // disc can tell: of a still picture it is enough.)
        let less = MIN_VIDEO_BITRATE..self.max_bitrate / 1000 * 995;
        let room = video_room_beside(project, timeline).filter(|room| less.contains(room));
        // (A little less again, for what is in whole packs on the disc and not here.)
        let room = room.map(|room| room / 100 * 99);
        let within = room.map(|room| Self {
            max_bitrate: room,
            max_average: self.max_average.min(room),
            video_bitrate: self.video_bitrate.min(room),
            ..mended
        });
        let lower = LOWER_PEAKS.map(|percent| mended.with_peaks(percent));
        let lower = lower
            .into_iter()
            .filter(|lower| room.is_none_or(|room| lower.max_bitrate < room));
        let joined = is_joined(timeline).then_some(mended);
        joined.into_iter().chain(within).chain(lower).collect()
    }
}

/// The highest bit rate the video of a DVD's `timeline` can have all along beside its sound (M6.1037). `None` when that
/// sound cannot be read.
fn video_room_beside(project: &Project, timeline: &Timeline) -> Option<u32> {
    let sound = title_sound(project, timeline, f64::INFINITY).ok()?;
    Some(video_room(sound.packed))
}

/// The DVD's timelines with video to convert whose sound leaves that hardly anything, and what (M6.1037): beside PCM of
/// seven or eight channels, only one frame of which goes in a pack, 200 kbit/s. Not those whose sound the build refuses
/// ([`too_much_sound`]).
#[must_use]
pub fn rooms_too_small(project: &Project) -> Vec<(TimelineId, u32)> {
    if project.settings.kind != DiscKind::Dvd {
        return Vec::new();
    }
    let timelines = project.timelines.values();
    let converted = timelines.filter(|timeline| converts_video(project, timeline));
    let rooms = converted.filter_map(|timeline| {
        let room = video_room_beside(project, timeline)?;
        Some((timeline.id, room))
    });
    let small: Vec<(TimelineId, u32)> = rooms
        .filter(|(_, room)| *room < MIN_VIDEO_BITRATE)
        .collect();
    if small.is_empty() {
        return small;
    }
    // (M6.1246: of sound that the build refuses beside them, that is told, with what to do.)
    let refused = too_much_sound(project);
    let told = |timeline: &TimelineId| refused.iter().any(|found| found.timeline == *timeline);
    small
        .into_iter()
        .filter(|(timeline, _)| !told(timeline))
        .collect()
}

/// Whether some of `timeline`'s video is converted.
pub(crate) fn converts_video(project: &Project, timeline: &Timeline) -> bool {
    let alternatives = timeline.parental_chapters.iter();
    timeline
        .videos()
        .into_iter()
        .chain(alternatives.map(|chapter| chapter.alternative))
        .any(|video| asset_path(project, video).is_ok_and(|path| !passes_through(project, &path)))
}

/// One prepared audio track for muxing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PreparedAudio {
    /// AC-3 elementary stream passed through.
    Ac3(PathBuf),
    /// DTS elementary stream passed through.
    Dts(PathBuf),
    /// DTS core frames taken out of their files ([`crate::dts_track`]), the first starting `delay` (27 MHz) after the
    /// title's first picture.
    DelayedDts { path: PathBuf, delay: i64 },
    /// MPEG-1 Layer II elementary stream passed through (a PAL DVD).
    Mp2(PathBuf),
    /// AC-3 demuxed from a program or transport stream, starting `delay` (27 MHz) after the title's first picture
    /// as it did there.
    DelayedAc3 { path: PathBuf, delay: i64 },
    /// LPCM WAV stream passed through or transcoded.
    Wav(PathBuf),
}

/// Prepared video and optional audio paths for one title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PreparedTitle {
    /// Path to the video elementary stream used for muxing.
    pub(crate) video_path: PathBuf,
    /// Optional path to transcoded LPCM audio.
    pub(crate) transcoded_audio: Option<PathBuf>,
    /// Whether the title was transcoded rather than passed through.
    pub(crate) transcoded: bool,
    /// How long after the first picture `transcoded_audio` starts (27 MHz): an AC-3 demuxed as it is keeps the delay
    /// it had in its program stream.
    pub(crate) soundtrack_delay: i64,
    /// Prepared explicit audio tracks, in timeline order.
    pub(crate) audio_tracks: Vec<PreparedAudio>,
}

impl PreparedTitle {
    /// The files it is muxed from (M6.1499).
    pub(crate) fn files(&self) -> Vec<&Path> {
        std::iter::once(self.video_path.as_path())
            .chain(self.sound_files())
            .collect()
    }

    /// M6.1514: the files its sound is muxed from (a Blu-ray's HD title has no video of its).
    pub(crate) fn sound_files(&self) -> Vec<&Path> {
        let audio = self.audio_tracks.iter().map(PreparedAudio::path);
        self.transcoded_audio
            .as_deref()
            .into_iter()
            .chain(audio)
            .collect()
    }
}

impl PreparedAudio {
    /// Its file.
    fn path(&self) -> &Path {
        match self {
            Self::Ac3(path)
            | Self::Dts(path)
            | Self::Mp2(path)
            | Self::Wav(path)
            | Self::DelayedDts { path, .. }
            | Self::DelayedAc3 { path, .. } => path,
        }
    }
}

/// Internal scan result used to allocate bitrate.
#[derive(Default)]
struct Scan {
    passthrough_bits: u64,
    transcode_seconds: f64,
    audio_bits: f64,
    transcode_count: usize,
    largest_audio_bitrate: u32,
    /// What the packs of a DVD's sound leave empty (M6.1037).
    empty_bits: f64,
    /// M6.1703: the bits of the titles' sounds, of them all (a DVD's multiplexing counts their packs apart: [`mux_bytes`]).
    sound_bits: f64,
    /// M6.1616: the files converted at the shared rate, their names, sizes and times ([`fit::with_file`]): the key of
    /// what is taken off for a disc that came out too large is another for other files of the same lengths.
    sources: u64,
    /// M6.1712: of `passthrough_bits`, those of video converted at a rate of its own that is kept constant (a CBR preset's),
    /// which come out more ([`CONSTANT_OVER`]).
    constant_bits: f64,
    /// M6.1720: the video converted at a rate of its own (M6.251) that is not in `passthrough_bits` yet: its seconds, that
    /// rate and whether it is kept constant. The build converts it at no more than the sound of the titles leaves the video
    /// ([`timeline_budget`]), which the whole scan tells ([`Scan::own_at_most`]).
    own: Vec<(f64, u32, bool)>,
    /// M6.1720: the videos converted at the shared rate, one for each title or clip that has its own (each goes on the disc
    /// as it is made: [`CONSTANT_START_BITS`]).
    shared_encodes: usize,
    /// M6.1720: those converted at a rate of their own that is kept constant (a CBR preset's, or at the peak).
    constant_encodes: usize,
}

impl Scan {
    /// M6.1720: the video converted at a rate of its own ([`Scan::own`]) in `passthrough_bits` (and `constant_bits`), at the
    /// rate the build converts it at: no more than `most` ([`Budget::max_average`], what the titles' sound leaves the video
    /// as [`timeline_budget`] takes it). It was counted at its own rate: a DVD of two titles of 6 s of a video at 8 Mbit/s
    /// of its own, kept constant, beside two PCM sounds (which leave the video 6.728 Mbit/s), was estimated 1.53 MB larger
    /// than it came out, and an SD Blu-ray's at 15 Mbit/s (its MPEG-2 takes 9.8) 5.6 MB a title of 6 s.
    fn own_at_most(&mut self, most: u32) {
        for (seconds, rate, constant) in std::mem::take(&mut self.own) {
            let bits = seconds * f64::from(rate.min(most));
            // `as` saturates; bits of a title.
            self.passthrough_bits = self.passthrough_bits.saturating_add(bits.ceil() as u64);
            // (Converted at the peak, it is at a constant rate too.)
            if constant || rate >= most {
                self.constant_bits += bits;
                self.constant_encodes = self.constant_encodes.saturating_add(1);
            }
        }
    }

    /// M6.1720: the most of a video's own rate that the build converts it at beside the sound of the titles scanned, as
    /// [`budget_with_probe`] works it out (none where the sound takes too much: the budget fails then).
    fn own_most(&self, kind: DiscKind) -> u32 {
        let audio = if self.transcode_count == 0 {
            LPCM_STEREO_BITRATE
        } else {
            self.largest_audio_bitrate
        };
        max_bitrate_for_audio_bitrate(audio, kind).unwrap_or(u32::MAX)
    }

    /// M6.1712: the bits of the video converted in it, at `budget`'s shared rate, more than its rates give it: of video at a
    /// constant rate ([`CONSTANT_OVER`]), the shared rate's where it is its peak, and that of a CBR preset. M6.1720: and what
    /// each such conversion makes more however long it is ([`CONSTANT_START_BITS`]).
    fn constant_more(&self, budget: &Budget) -> f64 {
        let (shared, encodes) =
            if budget.video_bitrate > 0 && budget.video_bitrate >= budget.max_bitrate {
                (
                    self.transcode_seconds * f64::from(budget.video_bitrate),
                    self.shared_encodes,
                )
            } else {
                (0.0, 0)
            };
        let encodes = encodes.saturating_add(self.constant_encodes) as f64;
        (shared + self.constant_bits) * (CONSTANT_OVER - 1.0) + encodes * CONSTANT_START_BITS
    }
}

/// Internal classification of an audio asset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AudioKind {
    Ac3,
    Dts,
    Wav,
    Transcode,
}

/// Return whether a video asset can be passed through unchanged: an MPEG-2 video elementary stream (`.m2v` /
/// `.mpv`) or the video of an MPEG-2 program stream (`.mpg`, `.vob` and the like, whatever the name) whose sequence
/// header fits the disc. Such a video is repackaged, not encoded again. M6.770: it must start as a title does, with a
/// closed GOP or (M6.771) an open one that is closed for the disc ([`crate::open_start`]); one cut out of a longer
/// recording in the middle of a GOP is encoded.
pub(crate) fn is_passthrough(path: &Path, standard: VideoStandard) -> bool {
    static KNOWN: Answers<bool, bool> = Answers::new();
    let look = || {
        let data = read_head(path)?;
        if disccraft_psmux::demux::is_program_stream(&data) {
            return Some(program_stream_fits(path, standard));
        }
        Some(
            has_passthrough_extension(path)
                && first_sequence_header_matches(&data, standard)
                && crate::open_start::starts_a_title(path, &data),
        )
    };
    KNOWN.of(path, is_ntsc(standard), look).unwrap_or(false)
}

/// The TV standard as the answers about a file are kept by.
fn is_ntsc(standard: VideoStandard) -> bool {
    standard == VideoStandard::Ntsc
}

/// Whether the file at `path` is an MPEG-2 program stream (a `.mpg` / `.vob`): video and sound packed together.
pub(crate) fn is_program_stream_file(path: &Path) -> bool {
    static KNOWN: Answers<(), bool> = Answers::new();
    let look = || Some(disccraft_psmux::demux::is_program_stream(&read_head(path)?));
    KNOWN.of(path, (), look).unwrap_or(false)
}

/// Whether `path` is an MPEG-1 system stream (a VCD's): a program stream whose pack header is MPEG-1's (M6.1442).
fn is_mpeg1_system_stream(path: &Path) -> bool {
    let mut head = [0_u8; 5];
    fs::File::open(path)
        .and_then(|mut file| file.read_exact(&mut head))
        .is_ok()
        && disccraft_psmux::demux::is_program_stream(&head)
        && head.get(4).is_some_and(|byte| byte & 0xF0 == 0x20)
}

/// Whether the program stream at `path` carries video that goes on a disc of `standard` as it is: the sequence
/// header of the start of its video is looked at, as for an elementary stream.
fn program_stream_fits(path: &Path, standard: VideoStandard) -> bool {
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let mut head = Vec::new();
    let limit = u64::try_from(HEAD_BYTES).unwrap_or(u64::MAX);
    disccraft_psmux::demux::demux(&mut file, Some(&mut head), None, Some(limit)).is_ok()
        && first_sequence_header_matches(&head, standard)
        && crate::open_start::starts_a_title(path, &head)
        // M6.783: what follows such a start is taken by the index, which knows where a recording ends.
        && !disccraft_transcode::ts_index::is_in_pieces(path)
        && !crate::demux::is_evened(path)
}

/// The key of what [`demuxed_streams`] takes out of `path` into `cache_dir`, and its files there: the video, the sound
/// and the one that tells they are whole.
fn demuxed_names(path: &Path, cache_dir: &Path) -> Result<(u64, [PathBuf; 3]), DvdError> {
    let metadata =
        disccraft_transcode::document_metadata(path).map_err(|err| crate::io_error(path, err))?;
    let (secs, nanos) = modified_time(&metadata)?;
    let mut seed = fnv1a64(absolute_path_string(path).as_bytes(), FNV_OFFSET);
    seed = fnv1a64(metadata.len().to_string().as_bytes(), seed);
    seed = fnv1a64(secs.to_string().as_bytes(), seed);
    seed = fnv1a64(nanos.to_string().as_bytes(), seed);
    seed = fnv1a64(b"demux", seed);
    // M6.771: the first GOP closed (one taken out before was not, and stopped the build).
    if crate::open_start::is_closed_for_disc(path) {
        seed = fnv1a64(b"closed", seed);
    }
    seed = fnv1a64(CACHE_VERSION.as_bytes(), seed);
    let name =
        |extension: &str| crate::cache::file(cache_dir, &format!("{seed:016x}.demux.{extension}"));
    Ok((seed, [name("m2v"), name("ac3"), name("ok")]))
}

/// The video elementary stream and the AC-3 sound (when it has any) of the program stream at `path`, taken out
/// once into the cache: the video goes on the disc as it is (repackaged, not encoded again), and so does the
/// sound. `None` for the sound when the stream has no AC-3.
fn demuxed_streams(path: &Path, cache_dir: &Path) -> Result<(PathBuf, Option<PathBuf>), DvdError> {
    let (seed, [video, sound, marker]) = demuxed_names(path, cache_dir)?;
    if !(marker.is_file() && video.is_file()) {
        fs::create_dir_all(cache_dir).map_err(|err| crate::io_error(cache_dir, err))?;
        let number = part_tag();
        let video_part =
            crate::cache::file(cache_dir, &format!("{seed:016x}.demux.{number}.m2v.part"));
        let sound_part =
            crate::cache::file(cache_dir, &format!("{seed:016x}.demux.{number}.ac3.part"));
        let taken = (|| -> Result<disccraft_psmux::demux::Demuxed, DvdError> {
            use std::io::Write;
            let input = fs::File::open(path).map_err(|err| crate::io_error(path, err))?;
            let mut input = std::io::BufReader::with_capacity(1 << 20, input);
            let create = |part: &Path| {
                fs::File::create(part)
                    .map(|file| std::io::BufWriter::with_capacity(1 << 20, file))
                    .map_err(|err| crate::io_error(part, err))
            };
            let (mut video_out, mut sound_out) = (create(&video_part)?, create(&sound_part)?);
            let found = disccraft_psmux::demux::demux(
                &mut input,
                Some(&mut video_out),
                Some(&mut sound_out),
                None,
            )
            .map_err(|err| crate::io_error(path, err))?;
            video_out
                .flush()
                .map_err(|err| crate::io_error(&video_part, err))?;
            sound_out
                .flush()
                .map_err(|err| crate::io_error(&sound_part, err))?;
            drop((video_out, sound_out));
            crate::open_start::close_in_place(&video_part)?;
            Ok(found)
        })();
        let found = match taken {
            Ok(found) if found.video_bytes > 0 => found,
            other => {
                let _ = fs::remove_file(&video_part);
                let _ = fs::remove_file(&sound_part);
                return Err(other.err().unwrap_or_else(|| {
                    DvdError::Unsupported(format!(
                        "{}: no video in the program stream",
                        path.display()
                    ))
                }));
            }
        };
        disccraft_project::finish_file(&video_part, &video)
            .map_err(|err| crate::io_error(&video, err))?;
        if found.ac3_bytes > 0 {
            disccraft_project::finish_file(&sound_part, &sound)
                .map_err(|err| crate::io_error(&sound, err))?;
        } else {
            let _ = fs::remove_file(&sound_part);
            let _ = fs::remove_file(&sound);
        }
        fs::write(&marker, b"ok").map_err(|err| crate::io_error(&marker, err))?;
    }
    Ok((video.clone(), sound.is_file().then_some(sound)))
}

/// The file whose bytes are the video elementary stream of a video that goes on the disc as it is: the file itself
/// (M6.771: a copy in the cache when its first GOP is an open one, closed there), or for a program or transport stream
/// its video taken out into the cache. M6.590: a transport stream (a Blu-ray's
/// `.m2ts` clip, imported trimmed to its play item) was given back as it was, and a timeline of trimmed or joined
/// clips took its packets for the video ("stream must start with sequence header").
fn passthrough_video(
    path: &Path,
    standard: VideoStandard,
    cache_dir: &Path,
) -> Result<PathBuf, DvdError> {
    // M6.780: a program stream that starts in the middle of a GOP is taken out by its index, which makes its start
    // (a Video CD's MPEG-1 has none).
    let by_index = || container_video(path, standard).is_some();
    if is_program_stream_file(path) && (program_stream_fits(path, standard) || !by_index()) {
        Ok(demuxed_streams(path, cache_dir)?.0)
    } else if by_index() {
        crate::demux::demux_to_cache(path, cache_dir, crate::demux::Part::Video, None)
    } else if crate::open_start::is_closed_for_disc(path) {
        crate::open_start::closed_copy(path, cache_dir)
    } else {
        Ok(path.to_path_buf())
    }
}

/// The source's own sound as AC-3, for a title whose video is not transcoded with its sound: a program stream's
/// AC-3 as it is, any other sound decoded and encoded (kept in the cache). `None` when the video has no sound.
fn own_sound(input: &Path, cache_dir: &Path) -> Result<Option<PathBuf>, DvdError> {
    if is_program_stream_file(input)
        && !crate::demux::starts_with_ac3(input)
        && let (_, Some(sound)) = demuxed_streams(input, cache_dir)?
    {
        return Ok(Some(sound));
    }
    let metadata =
        disccraft_transcode::document_metadata(input).map_err(|err| crate::io_error(input, err))?;
    let (secs, nanos) = modified_time(&metadata)?;
    let mut seed = fnv1a64(absolute_path_string(input).as_bytes(), FNV_OFFSET);
    seed = fnv1a64(metadata.len().to_string().as_bytes(), seed);
    seed = fnv1a64(secs.to_string().as_bytes(), seed);
    seed = fnv1a64(nanos.to_string().as_bytes(), seed);
    seed = misread_sound_seed(input, fnv1a64(b"own sound", seed));
    // M6.1442: that of an MPEG-1 system stream may have been taken out by our own demultiplexer (M6.350), and heard
    // from the start of the title whenever it starts in the file.
    if is_mpeg1_system_stream(input) {
        seed = fnv1a64(b"read sound", seed);
    }
    seed = fnv1a64(CACHE_VERSION.as_bytes(), seed);
    let wav = crate::cache::file(cache_dir, &format!("{seed:016x}.sound.wav"));
    // M6.1634: not the `.sound.none` of before, which was written for a sound that could not be read for a while (a file
    // another program held, the folder shared over a network not there, the cache's disc full, a stop before M6.1631) as
    // for one that has none: the next builds made the title without its sound for as long as the file stayed. A file
    // without sound is looked at once more.
    let silent = crate::cache::file(cache_dir, &format!("{seed:016x}.sound.none2"));
    // M6.1188: made once, however many titles want it at the same time.
    let lock = crate::cache::making(&wav);
    let _alone = crate::cache::alone(&lock);
    if wav.is_file() {
        return Ok(Some(ac3_soundtrack(&wav)?));
    }
    if silent.is_file() {
        return Ok(None);
    }
    fs::create_dir_all(cache_dir).map_err(|err| crate::io_error(cache_dir, err))?;
    let part = crate::cache::file(
        cache_dir,
        &format!("{seed:016x}.sound.{}.wav.part", part_tag()),
    );
    // M6.725: 5.1 stays 5.1. (M6.1442: a VCD's MPEG-1 system stream is read by the media readers too, since craft-libs
    // #7300; its MPEG audio is no longer taken out by our own demultiplexer, which knew nothing of when it starts.)
    let decoded = transcode_sound(input, &part);
    match decoded {
        Ok(_) => {
            disccraft_project::finish_cached(&part, &wav)
                .map_err(|err| crate::io_error(&wav, err))?;
            Ok(Some(ac3_soundtrack(&wav)?))
        }
        // M6.1631: one that was stopped (the build's or Transcode Now's Stop) is not remembered as silent: the next
        // builds made the title without its sound while the file stayed as it was.
        Err(err)
            if matches!(err, disccraft_transcode::TranscodeError::Stopped)
                || disccraft_transcode::stop_requested() =>
        {
            let _ = fs::remove_file(&part);
            Err(transcode_error(input, &err))
        }
        // A video without sound (or one whose sound cannot be read): the title has no soundtrack of its own, as
        // after a transcode of such a video. Remembered, so the next build does not look again: unless it could not be
        // read for a while (M6.1634: the file or the WAV could not be read or written, or the file cannot be read now;
        // M6.1640: or reading it failed on the way in this run).
        Err(err) => {
            let _ = fs::remove_file(&part);
            if !matches!(err, disccraft_transcode::TranscodeError::Io { .. })
                && disccraft_transcode::may_be_remembered(input)
            {
                fs::write(&silent, b"").map_err(|err| crate::io_error(&silent, err))?;
            }
            Ok(None)
        }
    }
}

/// The whole of the first sound stream of `input` as a title's WAV: 5.1 for a source of five to eight channels, else
/// stereo (M6.725).
fn transcode_sound(input: &Path, wav: &Path) -> Result<f64, disccraft_transcode::TranscodeError> {
    disccraft_transcode::transcode_audio_stream(
        input,
        0,
        wav,
        None,
        disccraft_transcode::Fold::FiveOne,
    )
}

/// Whether a video asset's video goes on the disc as it is: a raw elementary stream ([`is_passthrough`]), or the
/// MPEG-2 of a program or transport stream that fits the standard (demuxed, not transcoded).
pub(crate) fn video_passes_through(path: &Path, standard: VideoStandard) -> bool {
    is_passthrough(path, standard)
        || container(path, standard).is_some_and(|probe| probe.video.is_some())
}

/// The bytes and GOPs of a program or transport stream's MPEG-2 video that goes on the disc as it is.
pub(crate) fn container_video(
    path: &Path,
    standard: VideoStandard,
) -> Option<crate::demux::VideoPlan> {
    container(path, standard)?.video.clone()
}

/// What of a program or transport stream that may have MPEG-2 video goes on the disc as it is.
fn container(path: &Path, standard: VideoStandard) -> Option<std::sync::Arc<crate::demux::Probe>> {
    // A transport stream whose programme has no MPEG video (H.264 from a camcorder or a Blu-ray) cannot pass
    // through: it is answered from its tables, not read through to make its index (M6.429).
    if disccraft_transcode::ts_stream_types(path)
        .is_some_and(|types| !types.iter().any(|kind| matches!(kind, 0x01 | 0x02)))
    {
        return None;
    }
    crate::demux::probe(path, standard, DiscKind::Dvd)
}

/// Where the GOPs of the MPEG-2 video of the program or transport stream `path` start on a DVD of `standard` when it
/// goes there as it is (the frames shown before each), and how many frames it plays there (M6.780).
#[must_use]
pub fn container_gop_starts(path: &Path, standard: VideoStandard) -> Option<(Vec<i64>, i64)> {
    container_video(path, standard).map(|plan| (plan.starts, plan.frames))
}

/// M6.1082: whether the MPEG-2 pictures of the program or transport stream `path` are put at the file's times where they go on
/// a disc as they are (the recording was paused, or packets were lost): it plays for longer, or for less, than its pictures
/// make, and [`container_gop_starts`] tells where its GOPs are. It is remembered of the file.
#[must_use]
pub fn is_put_on_time(path: &Path) -> bool {
    crate::demux::is_evened(path)
}

/// A program or transport stream's AC-3 that goes on `project`'s disc as it is (M6.1072: also that beside Dolby TrueHD).
/// M6.1455: not that of a first sound that moved to another PID on the way and is heard as one: its stream is half of it (it
/// is taken out of both, [`crate::ac3_track`], or converted). M6.1769: nor one that changes its form (its channels, its bit
/// rate, its sampling frequency) in what a title plays of it ([`plays_ac3_changes`]): a disc's stream is of one form, and
/// it is converted into one.
pub(crate) fn container_ac3(project: &Project, path: &Path) -> Option<crate::demux::Ac3Plan> {
    let joined = disccraft_transcode::joined_streams(path);
    if joined.iter().flatten().any(|stream| *stream == 0) {
        return None;
    }
    let kind = project.settings.kind;
    if closed_up(project, path).is_some() {
        let probe = crate::demux::probe(path, project.settings.standard, kind)?;
        // (Moved with its pictures, its frames are at other times than the file's: of any change.)
        let changes = probe
            .ac3_stream
            .is_some_and(|stream| ac3_changes_in(path, stream, &[ALL_OF_IT]).is_some());
        return probe.moved_ac3.filter(|_| !changes);
    }
    let probe = crate::demux::probe(path, VideoStandard::Ntsc, kind);
    match probe
        .as_deref()
        .and_then(|probe| Some((probe.ac3?, probe.ac3_stream?)))
    {
        Some((own, stream)) => (!plays_ac3_changes(project, path, stream)).then_some(own),
        None => crate::demux::inside_plan(path, kind),
    }
}

/// M6.1769: all of a file, as the part played of it.
const ALL_OF_IT: (f64, f64) = (f64::NEG_INFINITY, f64::INFINITY);

/// M6.1769: whether the Dolby Digital of the stream `stream` (of the index) of the program or transport stream `path` changes
/// its form in what a track of `project` plays of it, or is played where it is not at 48 kHz ([`ac3_changes_in`]). As before
/// when that is not known (the window's thread, while all of its frames are found on another one).
fn plays_ac3_changes(project: &Project, path: &Path, stream: usize) -> bool {
    remembered(project, "playsAc3Changes", path, || {
        let tracks = ac3_played_tracks(project, path);
        (tracks.iter()).any(|parts| ac3_changes_in(path, stream, parts).is_some())
    })
}

/// M6.1769: the parts of the file `path` that each track of `project`'s titles plays, seconds of it: of a timeline without
/// audio tracks, its video clips' own sound as one track (and the sound of a parental alternative of it, all of it); of each
/// audio track, its clips of it. Tracks that play none of it are left out; all of it as one track when no title plays any of
/// the file (none when titles play only its pictures).
fn ac3_played_tracks(project: &Project, path: &Path) -> Vec<Vec<(f64, f64)>> {
    let rate = project.settings.frame_rate();
    let time = |frame: u32| rate.tick_of(i64::from(frame)).seconds();
    let is_it = |asset: &AssetId| {
        let asset = project.assets.get(asset);
        asset.is_some_and(|asset| asset.media_file().as_ref() == path)
    };
    let mut tracks = Vec::new();
    let mut pictures = false;
    for timeline in project.timelines.values() {
        pictures |= timeline.videos().iter().any(is_it);
        if timeline.audio.is_empty() {
            let videos = timeline.videos().into_iter().enumerate();
            let trims = videos.filter(|(_, video)| is_it(video));
            let trims = trims.map(|(clip, _)| timeline.video_trim(clip));
            let own: Vec<(f64, f64)> = trims
                .map(|trim| (time(trim.start), trim.end.map_or(f64::INFINITY, time)))
                .collect();
            if !own.is_empty() {
                tracks.push(own);
            }
        }
        let alternatives = timeline.parental_chapters.iter();
        let alternatives = alternatives.filter(|chapter| is_it(&chapter.alternative));
        tracks.extend(alternatives.map(|_| vec![ALL_OF_IT]));
        for track in &timeline.audio {
            let clips = track.clips().into_iter().map(|(_, clip)| clip);
            let parts: Vec<(f64, f64)> = (clips.filter(|clip| is_it(&clip.asset)))
                .map(|clip| {
                    (
                        time(clip.trim_start),
                        clip.trim_end.map_or(f64::INFINITY, time),
                    )
                })
                .collect();
            if !parts.is_empty() {
                tracks.push(parts);
            }
        }
    }
    if tracks.is_empty() && !pictures {
        tracks.push(vec![ALL_OF_IT]);
    }
    tracks
}

/// M6.1769: where the Dolby Digital of the stream `stream` (of the index; any of a raw AC-3 file) of the file `path` changes
/// its form in what one track plays of it, the parts `parts` of it (seconds): the runs it plays
/// ([`disccraft_transcode::ac3_runs_played`]) are not all of one form, or one after its first is not at 48 kHz. Its runs
/// ([`disccraft_transcode::ac3_runs`]) and the number of the first of them that is of another form than the first played.
/// `None` when it does not, or that is not known. (Parts of one form with another between them go on as they are.)
fn ac3_changes_in(
    path: &Path,
    stream: usize,
    parts: &[(f64, f64)],
) -> Option<(disccraft_transcode::Ac3Runs, usize)> {
    let runs = disccraft_transcode::ac3_runs(path, stream)?;
    if runs.len() < 2 {
        return None;
    }
    let played = disccraft_transcode::ac3_runs_played(&runs, parts);
    let (&first, rest) = played.split_first()?;
    let form = |run: usize| runs.get(run).map(|(_, form)| *form);
    let first_form = form(first)?;
    let other = |run: &&usize| {
        form(**run).is_some_and(|own| own != first_form || (**run > 0 && own.sample_rate != 48_000))
    };
    let changed = match first > 0 && first_form.sample_rate != 48_000 {
        true => first,
        false => *rest.iter().find(other)?,
    };
    Some((runs, changed))
}

/// M6.1769: the form of the Dolby Digital that `track` plays of the file `path` (its clips of it), where the file's frames
/// change their form: `Some(Some(…))` when the parts it plays are of one form at 48 kHz (their frames go on the disc as they
/// are), `Some(None)` when they are not (it is converted). `None` when that is not known, the file's frames are of one form,
/// or they are not looked at so (not the first sound of a program or transport stream, sound moved with pictures that close
/// up, or heard as one with another stream's): as before, by the file's frames ([`crate::ac3_track`]).
pub(crate) fn track_ac3_form(
    project: &Project,
    track: &disccraft_project::AudioTrack,
    path: &Path,
) -> Option<Option<disccraft_transcode::Ac3Form>> {
    let stream = match is_ac3_named(path) {
        true => 0,
        false => {
            let joined = disccraft_transcode::joined_streams(path);
            if crate::dts_track::clip_stream(path, track.stream) != 0
                || joined.iter().flatten().any(|stream| *stream == 0)
                || closed_up(project, path).is_some()
            {
                return None;
            }
            let probe = crate::demux::probe(path, VideoStandard::Ntsc, project.settings.kind)?;
            probe.ac3_stream?
        }
    };
    let runs = disccraft_transcode::ac3_runs(path, stream).filter(|runs| runs.len() > 1)?;
    let rate = project.settings.frame_rate();
    let time = |frame: u32| rate.tick_of(i64::from(frame)).seconds();
    let is_it = |clip: &disccraft_project::AudioClip| {
        let asset = project.assets.get(&clip.asset);
        asset.is_some_and(|asset| asset.media_file().as_ref() == path)
    };
    let clips = track.clips().into_iter().map(|(_, clip)| clip);
    let parts: Vec<(f64, f64)> = (clips.filter(is_it))
        .map(|clip| {
            (
                time(clip.trim_start),
                clip.trim_end.map_or(f64::INFINITY, time),
            )
        })
        .collect();
    let played = disccraft_transcode::ac3_runs_played(&runs, &parts);
    let mut forms = played
        .iter()
        .filter_map(|run| runs.get(*run))
        .map(|(_, form)| *form);
    let first = forms.next()?;
    Some((first.sample_rate == 48_000 && forms.all(|form| form == first)).then_some(first))
}

/// M6.1769: where the Dolby Digital of a file changes its form in what a disc plays of it, so that it is converted into one
/// ([`ac3_change`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ac3Change {
    /// When it changes: seconds of the file, after its first picture (of a raw AC-3 file, its start).
    pub seconds: f64,
    /// Its form before, and after.
    pub from: disccraft_transcode::Ac3Form,
    pub to: disccraft_transcode::Ac3Form,
}

/// M6.1769: why the Dolby Digital of the asset `asset`'s file is converted for `project`'s disc rather than going on it as it
/// is: it changes its form in what a track of a title plays of it (a video's program or transport stream, the first change
/// of any track), or anywhere (a raw AC-3 file). `None` when it does not, or that is not known yet.
#[must_use]
pub fn ac3_change(project: &Project, asset: AssetId) -> Option<Ac3Change> {
    let found = project.assets.get(&asset)?;
    let path = found.media_file();
    let kind = project.settings.kind;
    let (runs, changed) = match found.kind {
        AssetKind::Video => {
            if disccraft_transcode::joined_streams(&path)
                .iter()
                .flatten()
                .any(|stream| *stream == 0)
            {
                return None;
            }
            let (standard, all) = match closed_up(project, &path) {
                Some(_) => (project.settings.standard, true),
                None => (VideoStandard::Ntsc, false),
            };
            // (Also where its frames change their length, its bit rate with them, which was converted before too: M6.783.)
            let stream = crate::demux::probe(&path, standard, kind)?.ac3_stream?;
            let tracks = match all {
                true => vec![vec![ALL_OF_IT]],
                false => ac3_played_tracks(project, &path),
            };
            let changes = tracks
                .iter()
                .filter_map(|parts| ac3_changes_in(&path, stream, parts));
            changes.min_by_key(|(_, changed)| *changed)?
        }
        AssetKind::Audio if is_ac3_named(&path) && !is_foreign_at_its_start(&path, kind) => {
            ac3_changes_in(&path, 0, &[ALL_OF_IT])?
        }
        _ => return None,
    };
    let (seconds, to) = *runs.get(changed)?;
    let (_, from) = *runs.get(changed.checked_sub(1)?)?;
    Some(Ac3Change { seconds, from, to })
}

/// M6.1780: what is damaged in the Dolby Digital of a file that a title plays ([`damaged_sound`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DamagedSound {
    /// How many places, how long they play in all, and when the first starts (seconds of the file: of a program or
    /// transport stream, after its first picture).
    pub places: usize,
    pub seconds: f64,
    pub first: f64,
}

/// M6.1780: the Dolby Digital that titles play and that is damaged there (a recording made where the reception was bad, a
/// file read back from a damaged disk): of a raw AC-3 file that goes on the disc as it is, the places that are made silent
/// ([`disccraft_transcode::ac3_damage`]); of a program or transport stream, where frames are missing while its pictures go on,
/// which a disc has silence in place of ([`crate::demux::missing_ac3`]). Each asset once, with what is damaged in the parts
/// the titles play of it. (Frames of a program or transport stream that are damaged inside alone are made silent too, and not
/// told of.)
pub fn damaged_sound(project: &Project) -> Vec<(AssetId, DamagedSound)> {
    let mut damaged = Vec::new();
    let mut known: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
    for asset in project.assets.values() {
        let path = asset.media_file();
        let is_played = match asset.kind {
            AssetKind::Video => !played_parts(project, &path).is_empty(),
            AssetKind::Audio => is_ac3_named(&path),
            _ => false,
        };
        if !is_played || !known.insert(path.to_path_buf()) {
            continue;
        }
        let places = match asset.kind {
            AssetKind::Audio => match disccraft_transcode::ac3_damage(&path) {
                Some(disccraft_transcode::Ac3Damage::Places { first, .. }) => first,
                _ => continue,
            },
            _ => {
                // (A program or transport stream with Dolby Digital.)
                let probe = crate::demux::probe(&path, VideoStandard::Ntsc, project.settings.kind);
                if probe.and_then(|probe| probe.ac3_stream).is_none() {
                    continue;
                }
                match crate::demux::missing_ac3(&path) {
                    Some(places) => places,
                    None => continue,
                }
            }
        };
        let parts = ac3_played_tracks(project, &path).concat();
        let parts = if parts.is_empty() {
            vec![ALL_OF_IT]
        } else {
            parts
        };
        let played: Vec<(f64, f64)> = places
            .into_iter()
            .filter(|(start, long)| {
                parts
                    .iter()
                    .any(|(from, to)| *start < *to && *from < start + long)
            })
            .collect();
        let Some((first, _)) = played.first().copied() else {
            continue;
        };
        damaged.push((
            asset.id,
            DamagedSound {
                places: played.len(),
                seconds: played.iter().fold(0.0, |all, (_, long)| all + long),
                first,
            },
        ));
    }
    damaged.sort_by_key(|(asset, _)| asset.0);
    damaged
}

/// Whether the file at `path` is named as an AC-3 file.
fn is_ac3_named(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("ac3"))
}

/// Puts that AC-3 ([`container_ac3`]) into a file of its own in `cache_dir`.
fn ac3_to_cache(project: &Project, path: &Path, cache_dir: &Path) -> Result<PathBuf, DvdError> {
    let closed_up = closed_up(project, path);
    let kind = project.settings.kind;
    if closed_up.is_none()
        && crate::demux::probe(path, VideoStandard::Ntsc, kind).is_none_or(|own| own.ac3.is_none())
        && let Some(inside) = crate::demux::inside_to_cache(path, cache_dir, kind)?
    {
        return Ok(inside);
    }
    crate::demux::demux_to_cache(
        path,
        cache_dir,
        crate::demux::Part::Ac3,
        closed_up.as_deref(),
    )
}

/// M6.1055: how the pictures of the program or transport stream `path`, which go on `project`'s disc as they are, are moved
/// there as they are shown one after the other; `None` for most files, where that is at the file's own times. Its sound is
/// moved with them. (Pictures that are converted are shown at the file's times, and so are those of an HD Blu-ray.)
pub(crate) fn closed_up(
    project: &Project,
    path: &Path,
) -> Option<std::sync::Arc<crate::closed_up::ClosedUp>> {
    if crate::BdVideoFormat::of_path(project, path).is_some() {
        return None;
    }
    let found = container(path, project.settings.standard)?;
    let closed_up = found.video.as_ref()?.closed_up.clone()?;
    // (Sound laid under another video keeps its own times.)
    let is_played = !played_parts(project, path).is_empty() && passes_through(project, path);
    is_played.then_some(closed_up)
}

/// The decoded sound `wav` of the file `path`, whose name in `cache_dir` is `key`, and that name: moved with the file's
/// pictures where they are ([`closed_up`]).
fn beside_the_pictures(
    project: &Project,
    path: &Path,
    cache_dir: &Path,
    (wav, key): (PathBuf, String),
) -> Result<(PathBuf, String), DvdError> {
    let Some(closed_up) = closed_up(project, path) else {
        return Ok((wav, key));
    };
    let key = format!("{key}.beside-{}", closed_up.mark());
    let wav = reshaped_wav(&wav, cache_dir, &key, WavShape::Moved(&closed_up))?;
    Ok((wav, key))
}

/// Allocate a transcode bitrate budget for a project. M6.1571: with each of its files looked at once ([`OneLook`]:
/// 22,890 times for one file of 2,079 clips before).
///
/// # Errors
///
/// Returns [`DvdError::Invalid`] when durations or capacity are unusable, and
/// I/O errors when passthrough asset sizes cannot be read.
pub(crate) fn budget(project: &Project) -> Result<Budget, DvdError> {
    let _look = OneLook::new();
    budget_with_probe(project, &held_probe(project, &budget_probe))
}

/// How long the media at `path` plays, as the build's [`budget`] reads it.
fn budget_probe(path: &Path) -> Result<f64, DvdError> {
    probe_seconds(path).map_err(|err| DvdError::Invalid(format!("probe {}: {err}", path.display())))
}

/// Prepare one title for muxing, using the transcode cache when needed.
///
/// Transcodes every title that needs it (timelines and slideshows) into `cache_dir`, several at a time (one per
/// CPU core: the MPEG-2 encoder uses one core each), so the builds that follow find them in the cache. The output
/// is the same as transcoding them one by one. `progress` hears from every transcode, on the calling thread.
///
/// # Errors
///
/// The first title that cannot be prepared (in project order).
pub(crate) fn prepare_all(
    project: &Project,
    cache_dir: &Path,
    budget: &Budget,
    progress: &mut dyn FnMut(&str, f32),
) -> Result<(), DvdError> {
    prepare_all_of(project, cache_dir, budget, progress, true, None)
}

/// Whether `timeline` plays `asset`: as one of its video clips or on an audio track.
pub(crate) fn timeline_uses(timeline: &Timeline, asset: AssetId) -> bool {
    // (M6.1662: any clip of an audio track. It looked at their first clips alone: Transcode Now of a sound that a track
    // plays after another did nothing, as of a slideshow of sound alone after its first sound file.)
    timeline.videos().contains(&asset)
        || timeline
            .audio
            .iter()
            .any(|track| track.assets().any(|played| played == asset))
}

/// [`prepare_all`], the timelines' videos only when `timelines` (a Blu-ray in HD encodes them on its own). With
/// `only`, just the timelines that play that asset (Transcode Now of one asset), and no slideshows.
pub(crate) fn prepare_all_of(
    project: &Project,
    cache_dir: &Path,
    budget: &Budget,
    progress: &mut dyn FnMut(&str, f32),
    timelines: bool,
    only: Option<AssetId>,
) -> Result<(), DvdError> {
    if !timelines {
        return prepare_all_sound(project, cache_dir, progress, only);
    }
    // M6.495: the clips of the timelines of several clips first, side by side (each on a core of its own, as the
    // titles are); the timelines then join them from the cache. Before, a timeline's clips were made one after
    // another on one core (a Blu-ray's playlist of 7 clips imported took as long as all of them in a row).
    let clips = clips_to_transcode(project, budget, only);
    let results = crate::parallel::run(&clips, progress, |(one, outer), report| {
        let made = prepare_title_video(project, one, cache_dir, outer, report).map(|_| ());
        let_go_of_what_it_converted();
        made
    });
    for result in results {
        result?;
    }
    enum Job<'a> {
        Timeline(&'a Timeline),
        /// M6.1321: the sound of an HD title of an SD Blu-ray, whose video the Blu-ray build makes.
        Sound(&'a Timeline),
        Slideshow(&'a Slideshow),
    }
    // One job per video (timelines of the same video share its transcode) and per slideshow picture.
    let mut videos = std::collections::BTreeSet::new();
    let mut jobs: Vec<Job<'_>> = project
        .timelines
        .values()
        // Not the timelines when their video is made elsewhere (HD Blu-ray titles).
        .filter(|timeline| only.is_none_or(|asset| timeline_uses(timeline, asset)))
        .filter_map(|timeline| {
            if crate::hd_on_sd(project, timeline) {
                return Some(Job::Sound(timeline));
            }
            (timelines && videos.insert(timeline.video)).then_some(Job::Timeline(timeline))
        })
        .collect();
    let mut shows = std::collections::BTreeSet::new();
    for id in crate::slideshow_ids(project) {
        if let Some(slideshow) = project.slideshows.get(&id)
            && only.is_none()
            && slideshow_cache_key(project, slideshow, budget).map_or(true, |key| shows.insert(key))
        {
            jobs.push(Job::Slideshow(slideshow));
        }
    }
    let results = crate::parallel::run(&jobs, progress, |job, report| {
        let made = match job {
            Job::Timeline(timeline) => prepare_title(project, timeline, cache_dir, budget, report),
            Job::Sound(timeline) => prepare_title_sound(project, timeline, cache_dir),
            Job::Slideshow(slideshow) => {
                prepare_slideshow(project, slideshow, cache_dir, budget, report)
            }
        };
        let_go_of_what_it_converted();
        made
    });
    for result in results {
        result?;
    }
    Ok(())
}

/// M6.1762: as a conversion job of [`prepare_all_of`] ends, the readers of the files it went through are let go of, with the
/// pictures they decoded ahead, of those that nothing goes through now (as at the end of the build, M6.1563, and of each title
/// of a Blu-ray in HD, M6.1760): they were kept to the end, eight of them at most. On a computer of four threads, the build of a
/// DVD of ten 20-second 1080p H.264 files, four at a time, had 0.4 GB more at its peak (3.1 GB). One asked for again is opened
/// again.
fn let_go_of_what_it_converted() {
    disccraft_transcode::let_go_of_converted_pictures();
}

/// The sound of the timelines (with `only`, of those that play that asset) for titles whose video is made elsewhere (HD
/// Blu-ray titles: neither the timelines' nor the slideshows' DVD video is wanted), made side by side (M6.381), so the
/// titles loaded one by one afterwards find it in the cache. M6.1736: without the SD budget, which it does not take.
///
/// # Errors
///
/// The first timeline whose sound cannot be made (in project order).
pub(crate) fn prepare_all_sound(
    project: &Project,
    cache_dir: &Path,
    progress: &mut dyn FnMut(&str, f32),
    only: Option<AssetId>,
) -> Result<(), DvdError> {
    let jobs: Vec<&Timeline> = project
        .timelines
        .values()
        .filter(|timeline| only.is_none_or(|asset| timeline_uses(timeline, asset)))
        .collect();
    let results = crate::parallel::run(&jobs, progress, |timeline, _report| {
        prepare_title_sound(project, timeline, cache_dir).map(|_| ())
    });
    for result in results {
        result?;
    }
    Ok(())
}

/// The rate a timeline's video is made at: its first video's own transcode setting (M6.251) in the place of the rate
/// that fits the disc, as [`prepare_title_video`] takes it.
fn timeline_budget(project: &Project, timeline: &Timeline, budget: &Budget) -> Budget {
    match fixed_video_bitrate(project, timeline.video) {
        Some(fixed) => Budget {
            video_bitrate: fixed.min(budget.max_average),
            ..*budget
        },
        None => *budget,
    }
}

/// The clips [`joined_clips`] would transcode (M6.495), each as the timeline of that one video it transcodes it as,
/// with the rate it is given: every clip of a timeline of several clips (or trimmed, or after a gap) that is not used
/// as it is, each video and rate once. With `only`, that asset's clips.
fn clips_to_transcode(
    project: &Project,
    budget: &Budget,
    only: Option<AssetId>,
) -> Vec<(Timeline, Budget)> {
    let mut seen = std::collections::BTreeSet::new();
    let mut clips = Vec::new();
    for timeline in project.timelines.values() {
        // (M6.1321: an HD title of an SD Blu-ray is made by the Blu-ray build.)
        if !is_joined(timeline) || crate::hd_on_sd(project, timeline) {
            continue;
        }
        let outer = timeline_budget(project, timeline, budget);
        for video in timeline.videos() {
            if only.is_some_and(|asset| asset != video) {
                continue;
            }
            let Ok(source) = asset_path(project, video) else {
                continue;
            };
            if passes_through(project, &source) || !seen.insert((video, outer.video_bitrate)) {
                continue;
            }
            // As `joined_clips` makes it: the clip alone, without the timeline's other clips, trims and gaps.
            let mut one = timeline.clone();
            one.video = video;
            one.more_video.clear();
            one.video_trims.clear();
            one.video_gaps.clear();
            clips.push((one, outer));
        }
    }
    clips
}

/// File ▸ Render ▸ Slideshow: transcodes the slideshows (`only`: one of them) into `cache_dir` at the rate the
/// whole project gives them, as a build would. Returns how many.
///
/// # Errors
///
/// As [`prepare_slideshow`].
pub(crate) fn prepare_slideshows(
    project: &Project,
    cache_dir: &Path,
    budget: &Budget,
    progress: &mut dyn FnMut(&str, f32),
    only: Option<u64>,
) -> Result<usize, DvdError> {
    let shows: Vec<&Slideshow> = crate::slideshow_ids(project)
        .into_iter()
        .filter(|id| only.is_none_or(|wanted| *id == wanted))
        .filter_map(|id| project.slideshows.get(&id))
        .collect();
    let results = crate::parallel::run(&shows, progress, |slideshow, report| {
        prepare_slideshow(project, slideshow, cache_dir, budget, report)
    });
    for result in results {
        let _ = result?;
    }
    Ok(shows.len())
}

/// How a slide's pan and zoom (Encore's slide Effect) moves its picture in the build, and in the preview.
#[must_use]
pub fn slide_motion(effect: disccraft_project::SlideEffect) -> Motion {
    let (from, to) = effect.pan.ends();
    Motion {
        from,
        to,
        zoom: match effect.zoom {
            disccraft_project::SlideZoom::In => 1,
            disccraft_project::SlideZoom::Out => -1,
            disccraft_project::SlideZoom::None => 0,
        },
    }
}

/// Stops a rendering step that is not a transcode when the build or Transcode Now was asked to stop.
pub(crate) fn check_stop() -> Result<(), DvdError> {
    if disccraft_transcode::stop_requested() {
        return Err(DvdError::Unsupported(
            disccraft_transcode::STOPPED.to_string(),
        ));
    }
    Ok(())
}

/// What names a transcode's part files, so two transcodes running at once never write the same file (the one that
/// finishes last publishes its result; both are the same): M6.1188, also in two processes ([`disccraft_project::part_tag`]).
pub(crate) fn part_tag() -> String {
    disccraft_project::part_tag()
}

/// A short black MPEG-2 video in the cache: the DVD video of a title whose pictures are made elsewhere.
fn stand_in_video(
    cache_dir: &Path,
    standard: VideoStandard,
    wide: bool,
) -> Result<PathBuf, DvdError> {
    fs::create_dir_all(cache_dir).map_err(|err| crate::io_error(cache_dir, err))?;
    let stand_in = crate::cache::file(
        cache_dir,
        &format!(
            "stand-in.{CACHE_VERSION}.{}.{}.m2v",
            standard_tag(standard),
            if wide { "wide" } else { "full" }
        ),
    );
    if !stand_in.is_file() {
        let frames = match standard {
            VideoStandard::Ntsc => 15,
            VideoStandard::Pal => 12,
        };
        let part = crate::cache::file(cache_dir, &format!("stand-in.{}.part", part_tag()));
        write_black(&part, &stand_in, |out| {
            black_video((frames, &[]), standard, wide, (&part, out))
        })?;
    }
    Ok(stand_in)
}

/// The key of the sound of a slideshow whose pictures are made elsewhere ([`prepare_slideshow_without_video`]).
fn slideshow_sound_key(project: &Project, slideshow: &Slideshow) -> Result<u64, DvdError> {
    let mut seed = fnv1a64(b"slideshow-sound", FNV_OFFSET);
    seed = fnv1a64(CACHE_VERSION.as_bytes(), seed);
    seed = fnv1a64(standard_tag(project.settings.standard).as_bytes(), seed);
    slideshow_seed(project, slideshow, seed)
}

/// Where the sound of the show of key `seed` ([`slideshow_sound_key`]) is kept in `cache_dir`.
fn slideshow_sound_file(cache_dir: &Path, seed: u64) -> PathBuf {
    crate::cache::file(cache_dir, &format!("{seed:016x}.wav"))
}

/// Prepares a slideshow whose pictures are made elsewhere (an HD Blu-ray title is encoded from the slides as
/// H.264): its sound as usual, and in place of the DVD video a short black stand-in. No MPEG-2 encode of the slides runs, where [`prepare_slideshow`] would spend
/// the time on one that is thrown away.
///
/// # Errors
///
/// I/O or invalid-project errors when cache or asset access fails, [`DvdError::Unsupported`] when the sound
/// cannot be made.
pub(crate) fn prepare_slideshow_without_video(
    project: &Project,
    slideshow: &Slideshow,
    cache_dir: &Path,
) -> Result<PreparedTitle, DvdError> {
    let standard = project.settings.standard;
    let stand_in = stand_in_video(cache_dir, standard, project.settings.widescreen)?;

    let seed = slideshow_sound_key(project, slideshow)?;
    let audio_out = slideshow_sound_file(cache_dir, seed);
    if !audio_out.is_file() {
        let part = crate::cache::file(cache_dir, &format!("{seed:016x}.{}.wav.part", part_tag()));
        let slides = slideshow_inputs(project, slideshow)?;
        let audio = slideshow_audio_paths(project, slideshow)?;
        if let Err(err) = render_slideshow_audio(
            &slides,
            &audio,
            slideshow.loop_audio,
            &part,
            transcode_standard(standard),
        ) {
            let _ = fs::remove_file(&part);
            return Err(DvdError::Unsupported(format!(
                "slideshow {} audio: {err}",
                slideshow.name
            )));
        }
        disccraft_project::finish_cached(&part, &audio_out)
            .map_err(|err| crate::io_error(&audio_out, err))?;
    }
    Ok(PreparedTitle {
        video_path: stand_in,
        transcoded_audio: Some(ac3_soundtrack(&audio_out)?),
        transcoded: true,
        soundtrack_delay: 0,
        audio_tracks: Vec::new(),
    })
}

/// # Errors
///
/// Returns [`DvdError::Unsupported`] when transcoding fails, and I/O or
/// invalid-project errors when cache or asset access fails.
pub(crate) fn prepare_title(
    project: &Project,
    timeline: &Timeline,
    cache_dir: &Path,
    budget: &Budget,
    progress: &mut dyn FnMut(&str, f32),
) -> Result<PreparedTitle, DvdError> {
    let prepared = prepare_title_as_made(project, timeline, cache_dir, budget, progress)?;
    in_title_shape(project, timeline, prepared, cache_dir)
}

/// The `prepared` video of `timeline` as its title shows it. Video used as it is says the title's shape (M6.323): the
/// title is 16:9 or 4:3 (the timeline's, as Interpret Footage makes a new one), so its sequence headers say so too.
fn in_title_shape(
    project: &Project,
    timeline: &Timeline,
    mut prepared: PreparedTitle,
    cache_dir: &Path,
) -> Result<PreparedTitle, DvdError> {
    if !prepared.transcoded {
        prepared.video_path = with_display_aspect(
            &prepared.video_path,
            timeline.wide(&project.settings),
            cache_dir,
        )?;
    }
    Ok(prepared)
}

/// The aspect_ratio_information (ISO/IEC 13818-2 6.2.2.1: 2 is 4:3, 3 is 16:9) and the width of the first sequence
/// header of the MPEG-2 video `path`, when one is in its first megabyte.
fn first_display_aspect(path: &Path) -> Result<Option<(u8, u16)>, DvdError> {
    use std::io::Read;
    let file = fs::File::open(path).map_err(|err| crate::io_error(path, err))?;
    let mut head = Vec::new();
    let _ = file
        .take(1 << 20)
        .read_to_end(&mut head)
        .map_err(|err| crate::io_error(path, err))?;
    Ok(head
        .windows(8)
        .find(|bytes| bytes.starts_with(&[0, 0, 1, 0xB3]))
        .and_then(|bytes| {
            let width = (u16::from(*bytes.get(4)?) << 4) | u16::from(*bytes.get(5)? >> 4);
            Some((*bytes.get(7)? >> 4, width))
        }))
}

/// The MPEG-2 video `path` with every sequence header saying the title's display aspect (`wide`: 16:9, else 4:3):
/// the file itself when it already does (or says neither, or is narrower than a 16:9 DVD picture may be), else a copy
/// in `cache_dir` with those four bits of each sequence header changed, named after the file and the aspect.
fn with_display_aspect(path: &Path, wide: bool, cache_dir: &Path) -> Result<PathBuf, DvdError> {
    let wanted: u8 = if wide { 3 } else { 2 };
    let Some((said, width)) = first_display_aspect(path)? else {
        return Ok(path.to_path_buf());
    };
    // Only 4:3 and 16:9 are a DVD's; a 352-wide picture cannot be 16:9.
    if said == wanted || !matches!(said, 2 | 3) || (wide && width < 704) {
        return Ok(path.to_path_buf());
    }
    let metadata = fs::metadata(path).map_err(|err| crate::io_error(path, err))?;
    let (secs, nanos) = modified_time(&metadata)?;
    let mut seed = fnv1a64(absolute_path_string(path).as_bytes(), FNV_OFFSET);
    seed = fnv1a64(metadata.len().to_string().as_bytes(), seed);
    seed = fnv1a64(secs.to_string().as_bytes(), seed);
    seed = fnv1a64(nanos.to_string().as_bytes(), seed);
    seed = fnv1a64(format!("display aspect {wanted}").as_bytes(), seed);
    let out = crate::cache::file(cache_dir, &format!("{seed:016x}.aspect.m2v"));
    // M6.1188: made once, however many titles want it at the same time.
    let lock = crate::cache::making(&out);
    let _alone = crate::cache::alone(&lock);
    if out.is_file() {
        return Ok(out);
    }
    fs::create_dir_all(cache_dir).map_err(|err| crate::io_error(cache_dir, err))?;
    let part = crate::cache::file(
        cache_dir,
        &format!("{seed:016x}.{}.aspect.part", part_tag()),
    );
    let written = rewrite_display_aspect(path, &part, wanted);
    if let Err(error) = written {
        let _ = fs::remove_file(&part);
        return Err(error);
    }
    disccraft_project::finish_cached(&part, &out).map_err(|err| crate::io_error(&out, err))?;
    Ok(out)
}

/// Copies the MPEG-2 video `from` to `to` with the aspect_ratio_information of every sequence header set to
/// `aspect`, a megabyte at a time (a header split between two reads is carried over).
fn rewrite_display_aspect(from: &Path, to: &Path, aspect: u8) -> Result<(), DvdError> {
    use std::io::{Read, Write};
    // A sequence header's start code and the three bytes before its aspect: the fourth byte after them has it.
    const REACH: usize = 7;
    let mut input = fs::File::open(from).map_err(|err| crate::io_error(from, err))?;
    let mut output =
        std::io::BufWriter::new(fs::File::create(to).map_err(|err| crate::io_error(to, err))?);
    let mut window: Vec<u8> = Vec::new();
    let mut chunk = vec![0u8; 1 << 20];
    loop {
        let read = input
            .read(&mut chunk)
            .map_err(|err| crate::io_error(from, err))?;
        window.extend_from_slice(chunk.get(..read).unwrap_or_default());
        let done = read == 0;
        let mut at = 0;
        while at + REACH < window.len() {
            if window.get(at..at + 4) == Some(&[0, 0, 1, 0xB3])
                && let Some(byte) = window.get_mut(at + REACH)
            {
                *byte = (aspect << 4) | (*byte & 0x0F);
            }
            at += 1;
        }
        // Everything but the last few bytes (a header may begin there) is done.
        let keep = if done { 0 } else { REACH.min(window.len()) };
        let ready = window.len() - keep;
        output
            .write_all(window.get(..ready).unwrap_or_default())
            .map_err(|err| crate::io_error(to, err))?;
        let _ = window.drain(..ready);
        if done {
            break;
        }
    }
    output.flush().map_err(|err| crate::io_error(to, err))
}

/// [`prepare_title`] as the video is made: transcoded, joined or taken as it is. The audio tracks are made on a
/// thread of their own beside the video (M6.414): they share nothing with it, and a minute of sound takes seconds
/// to make into AC-3.
fn prepare_title_as_made(
    project: &Project,
    timeline: &Timeline,
    cache_dir: &Path,
    budget: &Budget,
    progress: &mut dyn FnMut(&str, f32),
) -> Result<PreparedTitle, DvdError> {
    std::thread::scope(|scope| {
        let tracks = scope.spawn(|| prepare_audio_tracks(project, timeline, cache_dir));
        let video = prepare_title_video(project, timeline, cache_dir, budget, progress);
        let audio_tracks = tracks
            .join()
            .map_err(|_| DvdError::Unsupported("the audio tracks' thread failed".to_string()))??;
        let mut prepared = video?;
        prepared.audio_tracks = audio_tracks;
        Ok(prepared)
    })
}

/// Whether the video of `timeline` is more than one whole clip.
fn is_joined(timeline: &Timeline) -> bool {
    !timeline.more_video.is_empty() || !timeline.video_trims.is_empty() || timeline.has_video_gaps()
}

/// [`prepare_title_as_made`]'s video (and the video's own sound), without the audio tracks.
fn prepare_title_video(
    project: &Project,
    timeline: &Timeline,
    cache_dir: &Path,
    budget: &Budget,
    progress: &mut dyn FnMut(&str, f32),
) -> Result<PreparedTitle, DvdError> {
    let asset = project
        .assets
        .get(&timeline.video)
        .ok_or_else(|| DvdError::Invalid("referenced asset does not exist".to_string()))?;
    // The asset's own transcode setting (M6.251) takes the place of the rate that fits the disc.
    let budget = &timeline_budget(project, timeline, budget);
    let media = asset.media_file();
    let input: &Path = &media;
    // Made beside this by `prepare_title_as_made`.
    let audio_tracks = Vec::new();

    if is_joined(timeline) {
        return Ok(PreparedTitle {
            video_path: joined_clips(project, timeline, cache_dir, budget, progress)?,
            transcoded_audio: None,
            transcoded: false,
            soundtrack_delay: 0,
            audio_tracks,
        });
    }

    // A program or transport stream (a DVD's own VOB, an .mpg) whose MPEG-2 fits the disc: demuxed, not transcoded
    // (unless a DVD preset of its own transcodes it all the same, M6.322). Its soundtrack (for a timeline without
    // audio tracks) is its AC-3 as it is when a DVD can carry it, else transcoded alone.
    if container_video(input, project.settings.standard).is_some() && passes_through(project, input)
    {
        let video_path =
            crate::demux::demux_to_cache(input, cache_dir, crate::demux::Part::Video, None)?;
        let video_path = gops_anew(
            project,
            timeline,
            (input, video_path),
            budget,
            cache_dir,
            progress,
        )?;
        let (transcoded_audio, soundtrack_delay) =
            match (timeline.audio.is_empty(), container_ac3(project, input)) {
                (false, _) => (None, 0),
                (true, Some(sound)) => {
                    (Some(ac3_to_cache(project, input, cache_dir)?), sound.delay)
                }
                (true, None) => (
                    prepare_title_sound(project, timeline, cache_dir)?.transcoded_audio,
                    0,
                ),
            };
        return Ok(PreparedTitle {
            video_path,
            transcoded_audio,
            transcoded: false,
            soundtrack_delay,
            audio_tracks,
        });
    }

    if passes_through(project, input) {
        // A program stream's video is taken out and used as it is; its sound comes along when the timeline has no
        // audio track of its own (as the sound of a transcoded video does).
        let transcoded_audio = if is_program_stream_file(input) && timeline.audio.is_empty() {
            own_sound(input, cache_dir)?
        } else {
            None
        };
        let video_path = passthrough_video(input, project.settings.standard, cache_dir)?;
        return Ok(PreparedTitle {
            video_path: gops_anew(
                project,
                timeline,
                (input, video_path),
                budget,
                cache_dir,
                progress,
            )?,
            transcoded_audio,
            transcoded: false,
            soundtrack_delay: 0,
            audio_tracks,
        });
    }

    let wide = timeline.wide(&project.settings);
    let gop_starts = asset_gop_starts(project, input);
    let key = cache_key(project, input, budget, (wide, &gop_starts))?;
    let video_out = crate::cache::file(cache_dir, &format!("{key}.m2v"));
    // (M6.963: its picture, with or without its sound.)
    let is_made = cached(cache_dir, &key, "m2v");
    let is_whole = crate::cache::file(cache_dir, &format!("{key}.ok")).is_file();
    // Named also when the transcode is kept, so that the scan stays for a transcode at another rate.
    let scan_file = scan_file(project, input, cache_dir, (wide, &gop_starts))?;

    // The video's own sound is the title's only when the timeline has no audio track of its own
    // (`source::load_title`): it is not made into AC-3 otherwise (M6.414).
    let own_sound = timeline.audio.is_empty();
    if is_made && (is_whole || !own_sound) {
        let audio_out = crate::cache::file(cache_dir, &format!("{key}.wav"));
        let transcoded_audio = match audio_out.is_file() && own_sound {
            true => Some(soundtrack_of(project, timeline.video, &audio_out)?),
            false => None,
        };
        return Ok(PreparedTitle {
            video_path: video_out,
            transcoded_audio,
            transcoded: true,
            soundtrack_delay: 0,
            audio_tracks,
        });
    }

    let options = TranscodeOptions {
        scan_file,
        ..title_options(project, input, budget, (wide, gop_starts))
    };
    if !is_made {
        let name = asset.name.as_str();
        transcode_to_cache(name, input, cache_dir, &key, &options, progress)?;
    }
    // (Of a picture made before for a title with other sound, the sound is made now.)
    let transcoded_audio = own_sound
        .then(|| title_sound_to_cache(input, cache_dir, &key, &options))
        .transpose()?
        .flatten()
        .map(|wav| soundtrack_of(project, timeline.video, &wav))
        .transpose()?;

    Ok(PreparedTitle {
        video_path: video_out,
        transcoded_audio,
        transcoded: true,
        soundtrack_delay: 0,
        audio_tracks,
    })
}

/// M6.1122: `video`, that of `input` as it goes on a DVD in `timeline`, with the few GOPs converted that are longer than a
/// DVD allows ([`anew`]).
fn gops_anew(
    project: &Project,
    timeline: &Timeline,
    (input, video): (&Path, PathBuf),
    budget: &Budget,
    cache_dir: &Path,
    progress: &mut dyn FnMut(&str, f32),
) -> Result<PathBuf, DvdError> {
    if project.settings.kind != DiscKind::Dvd {
        return Ok(video);
    }
    let sound = match timeline.audio.is_empty() {
        true => sound_brought(project, timeline).unwrap_or_default(),
        false => sound_beside(project, timeline),
    };
    let beside = joins::Beside {
        sound: sound.packed,
        subtitles: subtitle_packs(timeline),
    };
    let most = timeline_budget(project, timeline, budget).max_bitrate;
    let mut done = |fraction: f32| progress(&timeline.name, fraction);
    anew::converted(
        project,
        (input, video),
        (most, beside),
        cache_dir,
        &mut done,
    )
}

/// How the video `input` is converted for a title, `wide` or not, with GOPs starting on `gop_starts`.
fn title_options(
    project: &Project,
    input: &Path,
    budget: &Budget,
    (wide, gop_starts): (bool, Vec<u64>),
) -> TranscodeOptions {
    TranscodeOptions {
        standard: transcode_standard(project.settings.standard),
        video_bitrate: budget.video_bitrate,
        max_bitrate: budget.max_bitrate,
        wide,
        gop_starts,
        mode: rate_mode(project, input),
        film: film_of(project, input),
        quality: quality_of(project, input),
        rendering: rendering_of(project, input),
        scan_file: None,
        made_fields: made_fields(project),
        gop: gop_of(project, input),
        min_bitrate: min_rate_of(project, input),
        field_order: field_order_of(project, input),
        held_to: held_to(project, input),
    }
}

/// M6.1316: which of a title's fields made of pictures of their own times (a source of another rate) come first
/// ([`TranscodeOptions::made_fields`]), as Encore makes them ([`crate::title_format::made_fields_in`]) in the project's
/// format: the titles converted here are SD. The Project Preview shows the fields in this order (it had shown them the
/// top one first); M6.1321: in each title's format ([`crate::title_made_fields`]).
#[must_use]
pub fn made_fields(project: &Project) -> disccraft_transcode::MadeFields {
    crate::title_format::made_fields_in(project, project.settings.bd_video)
}

/// Whether asset `asset`'s converted sound goes on the disc as PCM (its transcode setting; a DVD's).
pub(crate) fn wants_pcm(project: &Project, asset: disccraft_project::AssetId) -> bool {
    project.settings.kind == DiscKind::Dvd
        && project
            .assets
            .get(&asset)
            .is_some_and(|asset| asset.transcode_audio == disccraft_project::TranscodeAudio::Pcm)
}

/// What [`ac3_clip_sequence`] joins of `track` (M6.1483: also asked for the room a build needs, [`sound_made_bytes`]):
/// `None` when its clips are not all AC-3 files of one form.
fn ac3_sequence(
    project: &Project,
    track: &disccraft_project::AudioTrack,
    cache_dir: &Path,
) -> Result<Option<Ac3Sequence>, DvdError> {
    use std::hash::{Hash, Hasher};
    let clips = track.clips();
    let mut files = Vec::with_capacity(clips.len());
    let mut form = None;
    for (_, clip) in &clips {
        let Some(asset) = project.assets.get(&clip.asset) else {
            return Ok(None);
        };
        let path = asset.media_file().to_path_buf();
        if audio_kind(&path, project.settings.kind) != AudioKind::Ac3 {
            return Ok(None);
        }
        let Some(own) =
            read_head(&path).and_then(|head| disccraft_psmux::es::ac3::first_frame_format(&head))
        else {
            return Ok(None);
        };
        if own.0 != 48_000 || form.is_some_and(|form| form != own) {
            return Ok(None);
        }
        form = Some(own);
        files.push((*clip, path));
    }
    let Some((_, kbps, acmod, lfe)) = form else {
        return Ok(None);
    };
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    "on the nearest grid".hash(&mut hasher);
    for (clip, path) in &files {
        (
            audio_cache_key(path)?,
            clip.start,
            clip.trim_start,
            clip.trim_end,
        )
            .hash(&mut hasher);
        // M6.1780: (and a file with damaged places is its copy with them silent.)
        if let Some(frames) = crate::mended_ac3::frames(path) {
            ("mended", frames).hash(&mut hasher);
        }
    }
    // Where each clip's first frame sounds, and how many frames it has (by the length of its file: frames of 48 kHz are
    // 32 ms, all of one size; M6.1780: of a file with damaged places, those of its copy with them silent).
    let mut pieces = Vec::with_capacity(files.len());
    for (clip, path) in &files {
        let length = fs::metadata(path)
            .map_err(|err| crate::io_error(path, err))?
            .len();
        let all = crate::mended_ac3::frames(path)
            .unwrap_or_else(|| length / u64::from(kbps).saturating_mul(4).max(1));
        pieces.push(ac3_piece(clip, project.settings.standard, all));
    }
    let delay = ac3_grid(&pieces);
    let out = crate::cache::file(cache_dir, &format!("ac3seq{:016x}.ac3", hasher.finish()));
    Ok(Some(Ac3Sequence {
        files,
        pieces,
        delay,
        form: (kbps, acmod, lfe),
        out,
    }))
}

/// The clips of a track joined as Dolby Digital by their frames ([`ac3_sequence`]).
struct Ac3Sequence {
    /// Each clip with its file.
    files: Vec<(disccraft_project::AudioClip, PathBuf)>,
    /// What is heard of each clip.
    pieces: Vec<Ac3Piece>,
    /// How long after the title's start the first frame starts (27 MHz; less than a frame).
    delay: i64,
    /// Their bit rate (kbit/s), channel layout and low-frequency channel.
    form: (u32, u8, bool),
    /// Where it is kept.
    out: PathBuf,
}

/// The frames of an AC-3 file that one clip of a track plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Ac3Piece {
    /// When the first of them sounds (27 MHz from the title's start; up to half a frame before it).
    start: i64,
    /// Its number in the file.
    first: u64,
    /// How many there are.
    frames: u64,
}

impl Ac3Sequence {
    /// The silent frames in front of each clip, and how many of its own are heard.
    fn laid(&self) -> Vec<(u64, u64)> {
        let mut at = self.delay;
        let next = self.pieces.iter().skip(1).map(|next| Some(next.start));
        self.pieces
            .iter()
            .zip(next.chain([None]))
            .map(|(piece, next)| next_ac3_piece(&mut at, piece, next))
            .collect()
    }

    /// Its bytes: its silent frames and the clips' frames heard, all of one size (48 kHz).
    fn bytes(&self) -> u64 {
        let frames = self.laid().into_iter().fold(0u64, |sum, (silence, heard)| {
            sum.saturating_add(silence).saturating_add(heard)
        });
        let (kbps, _, _) = self.form;
        frames.saturating_mul(u64::from(kbps).saturating_mul(4))
    }
}

/// The clips of `track` joined as Dolby Digital without decoding them, when they are all AC-3 files of one form
/// (48 kHz, one bit rate and channel layout): each clip's part of its file cut at its frames (a frame is in the part that
/// has its middle), placed where the clip starts by silent frames of the same form in between (to the nearest frame,
/// 32 ms). M6.844: a clip's last frame sounds on behind its end, so a clip ends at the frame nearest to where the next one
/// starts: every clip was up to a frame later than the one before it, 16 ms on average, and half a second behind its
/// picture after thirty. `None` when they are not all of one form (they are decoded and joined then). Kept in `cache_dir`,
/// named by the clips.
///
/// M6.1781: with how long after the title's start the first frame is heard ([`ac3_grid`]), and also for one clip that is
/// moved or trimmed, which is then exactly where it is on the timeline: its sound was up to half a frame off, and that
/// of one trimmed at its start up to a whole frame early, and its first 32 ms could be missing.
///
/// # Errors
///
/// [`DvdError::Unsupported`] when a file cannot be read as AC-3, and I/O errors.
fn ac3_clip_sequence(
    project: &Project,
    track: &disccraft_project::AudioTrack,
    cache_dir: &Path,
) -> Result<Option<PreparedAudio>, DvdError> {
    use std::io::Write;
    let Some(sequence) = ac3_sequence(project, track, cache_dir)? else {
        return Ok(None);
    };
    let laid = sequence.laid();
    let Ac3Sequence {
        files,
        pieces,
        delay,
        form: (kbps, acmod, lfe),
        out,
    } = sequence;
    let done = |path| Ok(Some(PreparedAudio::DelayedAc3 { path, delay }));
    fs::create_dir_all(cache_dir).map_err(|err| crate::io_error(cache_dir, err))?;
    // M6.1188: made once, however many titles want it at the same time.
    let lock = crate::cache::making(&out);
    let _alone = crate::cache::alone(&lock);
    if out.is_file() {
        return done(out);
    }
    let silent = disccraft_ac3enc::silent_frame(acmod, lfe, kbps)
        .map_err(|err| DvdError::Unsupported(err.to_string()))?;
    let part = crate::cache::file(cache_dir, &format!("ac3seq.{}.ac3.part", part_tag()));
    let mut writer = std::io::BufWriter::with_capacity(
        1 << 20,
        fs::File::create(&part).map_err(|err| crate::io_error(&part, err))?,
    );
    let write = |writer: &mut std::io::BufWriter<fs::File>| -> Result<(), DvdError> {
        // The file read last: the clips of a track are often parts of one.
        let mut read: Option<(&Path, Vec<u8>, Vec<disccraft_psmux::es::Ac3Frame>)> = None;
        for (((_, path), piece), (silence, heard)) in files.iter().zip(&pieces).zip(&laid) {
            if read.as_ref().is_none_or(|(known, ..)| known != path) {
                // M6.1780: with its damaged places silent.
                let mended = crate::mended_ac3::mended(path, cache_dir)?;
                let data = fs::read(&mended).map_err(|err| crate::io_error(&mended, err))?;
                let frames = disccraft_psmux::es::parse_ac3(&data, 0)
                    .map_err(|err| DvdError::Unsupported(format!("{}: {err}", path.display())))?
                    .frames;
                read = Some((path, data, frames));
            }
            for _ in 0..*silence {
                writer
                    .write_all(&silent)
                    .map_err(|err| crate::io_error(&part, err))?;
            }
            let Some((_, data, frames)) = &read else {
                continue;
            };
            let number = |count: u64| usize::try_from(count).unwrap_or(usize::MAX);
            let own = frames.iter().skip(number(piece.first));
            for frame in own.take(number(*heard)) {
                let end = frame.offset.saturating_add(frame.len);
                writer
                    .write_all(data.get(frame.offset..end).unwrap_or_default())
                    .map_err(|err| crate::io_error(&part, err))?;
            }
        }
        if laid.iter().all(|piece| *piece == (0, 0)) {
            // Nothing is heard: the track is there all the same.
            writer
                .write_all(&silent)
                .map_err(|err| crate::io_error(&part, err))?;
        }
        writer.flush().map_err(|err| crate::io_error(&part, err))
    };
    if let Err(err) = write(&mut writer) {
        drop(writer);
        fs::remove_file(&part).unwrap_or(());
        return Err(err);
    }
    drop(writer);
    disccraft_project::finish_cached(&part, &out).map_err(|err| crate::io_error(&out, err))?;
    done(out)
}

/// An AC-3 frame of 1536 samples at 48 kHz (27 MHz).
const AC3_FRAME: i64 = 864_000;

/// The frames of `clip`, of an AC-3 file of `all` frames, on a disc of `standard`: those whose middle is in the clip.
fn ac3_piece(clip: &disccraft_project::AudioClip, standard: VideoStandard, all: u64) -> Ac3Piece {
    let per = match standard {
        VideoStandard::Ntsc => 900_900,
        VideoStandard::Pal => 1_080_000,
    };
    let ticks = |frames: u32| i64::from(frames).saturating_mul(per);
    // The first frame whose middle is at `time` or after it.
    let from = |time: i64| {
        let after = time.saturating_sub(AC3_FRAME / 2).max(0);
        after.unsigned_abs().div_ceil(AC3_FRAME.unsigned_abs())
    };
    let first = from(ticks(clip.trim_start));
    let end = clip.trim_end.map_or(all, |end| from(ticks(end)).min(all));
    let late = i64::try_from(first)
        .unwrap_or(i64::MAX)
        .saturating_mul(AC3_FRAME)
        .saturating_sub(ticks(clip.trim_start));
    Ac3Piece {
        start: ticks(clip.start).saturating_add(late),
        first,
        frames: end.saturating_sub(first),
    }
}

/// How long after the title's start the first frame of an AC-3 stream starts (27 MHz, in whole ticks of 90 kHz; less than a
/// frame), for the frames of `pieces`, which are a whole number of frames behind it, to be near their times: the sum of the
/// squares is the least. The first piece is at most half a frame from its time, and not before the title's start.
/// M6.1781: as the sound taken out of other files is placed (M6.1119).
fn ac3_grid(pieces: &[Ac3Piece]) -> i64 {
    /// What the places tried are apart (the 256th part of a frame: 1/8 ms).
    const STEP: i64 = AC3_FRAME / 256;
    let Some(opening) = pieces.first() else {
        return 0;
    };
    let wrapped =
        |off: i64| off.saturating_add(AC3_FRAME / 2).rem_euclid(AC3_FRAME) - AC3_FRAME / 2;
    let cost = |grid: i64| -> i128 {
        let squares = pieces.iter().map(|piece| {
            let off = i128::from(wrapped(piece.start.saturating_sub(grid)));
            i128::from(piece.frames).saturating_mul(off * off)
        });
        squares.fold(0, i128::saturating_add)
    };
    let fits = |grid: &i64| {
        let behind =
            nearest_ac3_frame(opening.start.saturating_sub(*grid)).saturating_mul(AC3_FRAME);
        let off = grid.saturating_add(behind).saturating_sub(opening.start);
        off.saturating_abs() <= AC3_FRAME / 2
    };
    // (Where each piece would have it, first: one clip is then exactly at its time.)
    let own = pieces.iter().map(|piece| piece.start.rem_euclid(AC3_FRAME));
    let steps = (0..AC3_FRAME / STEP).map(|step| step * STEP);
    let found = own.chain(steps).filter(fits).min_by_key(|grid| cost(*grid));
    let found = found.unwrap_or(0);
    found - found % 300
}

/// How many whole AC-3 frames are nearest to `time` (27 MHz); none for one before the start.
fn nearest_ac3_frame(time: i64) -> i64 {
    (time.saturating_add(AC3_FRAME / 2) / AC3_FRAME).max(0)
}

/// How many silent frames go in front of the clip `piece`, and how many of its own are heard before the one that starts at
/// `next` (27 MHz), each to the nearest frame. `at` is where the stream has got to, and goes behind them.
fn next_ac3_piece(at: &mut i64, piece: &Ac3Piece, next: Option<i64>) -> (u64, u64) {
    let silence = nearest_ac3_frame(piece.start.saturating_sub(*at));
    let begins = at.saturating_add(silence.saturating_mul(AC3_FRAME));
    let heard = next.map_or(piece.frames, |next| {
        let room = nearest_ac3_frame(next.saturating_sub(begins));
        piece.frames.min(room.unsigned_abs())
    });
    let heard_ticks = i64::try_from(heard)
        .unwrap_or(i64::MAX)
        .saturating_mul(AC3_FRAME);
    *at = begins.saturating_add(heard_ticks);
    (silence.unsigned_abs(), heard)
}

/// Whether every clip of `track` is a WAV file: its sound then stays LPCM when it is moved, trimmed or joined.
fn all_wav(project: &Project, track: &disccraft_project::AudioTrack) -> bool {
    track.clips().iter().all(|(_, clip)| {
        project.assets.get(&clip.asset).is_some_and(|asset| {
            audio_kind(&asset.media_file(), project.settings.kind) == AudioKind::Wav
        })
    })
}

/// What names [`ac3_soundtrack_at`]'s file after its WAV's name: the encoder's version, and the bit rate `chosen`.
fn ac3_soundtrack_version(chosen: Option<u32>) -> String {
    match chosen {
        Some(kbps) => format!("{AC3_CACHE_VERSION}-{kbps}"),
        None => AC3_CACHE_VERSION.to_string(),
    }
}

/// An audio track made of the converted sound `wav` of asset `asset`: LPCM as it is when the asset asks for PCM
/// (and it is 48 kHz 16-bit), else Dolby Digital made from it.
fn converted_sound(
    project: &Project,
    asset: disccraft_project::AssetId,
    wav: PathBuf,
) -> Result<PreparedAudio, DvdError> {
    if wants_pcm(project, asset) && wav_is_disc_lpcm(&wav) {
        Ok(PreparedAudio::Wav(wav))
    } else {
        Ok(PreparedAudio::Ac3(ac3_soundtrack_at(
            &wav,
            chosen_ac3_kbps(project, asset),
        )?))
    }
}

/// M6.1322: the Dolby Digital bit rate (kbit/s) chosen for the converted sound of `asset` on a DVD: its own transcode
/// setting's (Encore's preset's audio bitrate), with a rate of its own, no more than a DVD's 448. M6.1328: on a Blu-ray its
/// own Blu-ray setting's, up to 640. `None`: by its channels ([`disccraft_ac3enc::kbps_for`]).
pub(crate) fn chosen_ac3_kbps(project: &Project, asset: disccraft_project::AssetId) -> Option<u32> {
    let asset = project.assets.get(&asset)?;
    match project.settings.kind {
        DiscKind::Dvd => asset
            .transcode_audio_kbps
            .filter(|_| asset.transcode_kbps.is_some())
            .map(|kbps| kbps.min(disccraft_ac3enc::FIVE_ONE_KBPS)),
        DiscKind::BluRay => asset
            .bluray_audio_kbps
            .filter(|_| asset.bluray_transcode.is_some())
            .map(|kbps| kbps.min(disccraft_ac3enc::BLURAY_MOST_KBPS)),
    }
}

/// M6.1322: the bit rate (bit/s) of the Dolby Digital that `asset`'s converted sound of `channels` channels is made
/// into: at the rate chosen for it on a DVD ([`chosen_ac3_kbps`]), else [`converted_ac3_bitrate`].
pub(crate) fn converted_ac3_rate(
    project: &Project,
    asset: disccraft_project::AssetId,
    channels: u16,
) -> u32 {
    match chosen_ac3_kbps(project, asset) {
        Some(kbps) => disccraft_ac3enc::rate_for(channels, Some(kbps)).saturating_mul(1000),
        None => converted_ac3_bitrate(channels),
    }
}

/// The soundtrack a title takes from the converted sound `wav` of video asset `video`: the WAV itself as LPCM when
/// the asset asks for PCM (and it is 48 kHz 16-bit), else Dolby Digital made from it.
fn soundtrack_of(
    project: &Project,
    video: disccraft_project::AssetId,
    wav: &Path,
) -> Result<PathBuf, DvdError> {
    if wants_pcm(project, video) && wav_is_disc_lpcm(wav) {
        Ok(wav.to_path_buf())
    } else {
        ac3_soundtrack_at(wav, chosen_ac3_kbps(project, video))
    }
}

/// Prepare one timeline's sound only, for a Blu-ray title whose video is encoded in HD on its own: its audio tracks
/// and, when it has none, the video asset's soundtrack (AC-3) that the SD transcode would have brought.
///
/// # Errors
///
/// [`DvdError::Unsupported`] when the audio cannot be transcoded, and I/O or invalid-project errors.
pub(crate) fn prepare_title_sound(
    project: &Project,
    timeline: &Timeline,
    cache_dir: &Path,
) -> Result<PreparedTitle, DvdError> {
    let asset = project
        .assets
        .get(&timeline.video)
        .ok_or_else(|| DvdError::Invalid("referenced asset does not exist".to_string()))?;
    let media = asset.media_file();
    let input: &Path = &media;
    let audio_tracks = prepare_audio_tracks(project, timeline, cache_dir)?;
    // The source's own sound, as a transcode of the whole title would bring it: only a timeline of one clip.
    let has_sound = || {
        timeline.more_video.is_empty()
            && disccraft_transcode::probe_video(input).is_ok_and(|probe| probe.has_audio)
    };
    // A trimmed clip's sound is the same part of the file's (M10.21): a program or transport stream's AC-3 by
    // its frames (M12.22), any other decoded, cut and made AC-3.
    let trim = timeline.video_trim(0);
    let trimmed = timeline.audio.is_empty()
        && timeline.more_video.is_empty()
        && trim != disccraft_project::ClipTrim::default();
    let frame = if project.settings.standard == VideoStandard::Ntsc {
        1001.0 / 30_000.0
    } else {
        1.0 / 25.0
    };
    let part = (
        f64::from(trim.start) * frame,
        trim.end.map(|end| f64::from(end) * frame),
    );
    if trimmed && let Some(sound) = container_ac3(project, input) {
        let ac3 = ac3_to_cache(project, input, cache_dir)?;
        let mark = crate::demux::mended_mark(&ac3);
        let key = format!("{}{mark}", audio_cache_key(input)?);
        let (cut, delay) = trimmed_ac3(&ac3, cache_dir, &key, sound.delay, part)?;
        return Ok(PreparedTitle {
            video_path: input.to_path_buf(),
            transcoded_audio: Some(cut),
            transcoded: false,
            soundtrack_delay: delay,
            audio_tracks,
        });
    }
    if trimmed && has_sound() {
        let key = format!("{}-soundtrack", decoded_sound_key(input)?);
        let wav = transcode_audio_to_cache(input, cache_dir, (&key, 0))?;
        let (wav, key) = beside_the_pictures(project, input, cache_dir, (wav, key))?;
        let cut = trimmed_wav(&wav, cache_dir, &key, part.0, part.1)?;
        return Ok(PreparedTitle {
            video_path: input.to_path_buf(),
            transcoded_audio: Some(soundtrack_of(project, timeline.video, &cut)?),
            transcoded: false,
            soundtrack_delay: 0,
            audio_tracks,
        });
    }
    // A program or transport stream's AC-3 the disc can carry goes on it as it is, keeping its delay.
    let container = container_ac3(project, input);
    let (transcoded_audio, soundtrack_delay) = match (timeline.audio.is_empty(), container) {
        (true, Some(sound)) => (Some(ac3_to_cache(project, input, cache_dir)?), sound.delay),
        (true, None) if has_sound() => {
            let key = format!("{}-soundtrack", decoded_sound_key(input)?);
            let wav = transcode_audio_to_cache(input, cache_dir, (&key, 0))?;
            let (wav, _) = beside_the_pictures(project, input, cache_dir, (wav, key))?;
            (Some(soundtrack_of(project, timeline.video, &wav)?), 0)
        }
        _ => (None, 0),
    };
    Ok(PreparedTitle {
        video_path: input.to_path_buf(),
        transcoded_audio,
        transcoded: false,
        soundtrack_delay,
        audio_tracks,
    })
}

/// Prepare one slideshow title for muxing, using the transcode cache when needed.
///
/// # Errors
///
/// Returns [`DvdError::Unsupported`] when transcoding fails, and I/O or
/// invalid-project errors when cache or asset access fails.
pub(crate) fn prepare_slideshow(
    project: &Project,
    slideshow: &Slideshow,
    cache_dir: &Path,
    budget: &Budget,
    progress: &mut dyn FnMut(&str, f32),
) -> Result<PreparedTitle, DvdError> {
    let key = slideshow_cache_key(project, slideshow, budget)?;
    let files = slideshow_files(cache_dir, &key);
    // M6.1300: the markers of its pieces, kept with it.
    name_show_parts(project, slideshow, cache_dir, disc_pieces(project, budget));
    if files.iter().all(|file| file.is_file()) {
        let [video_out, audio_out, _] = files;
        return Ok(PreparedTitle {
            video_path: video_out,
            transcoded_audio: Some(ac3_soundtrack(&audio_out)?),
            transcoded: true,
            soundtrack_delay: 0,
            audio_tracks: Vec::new(),
        });
    }

    let (video_path, transcoded_audio) =
        transcode_slideshow_to_cache(project, slideshow, cache_dir, &key, budget, progress)?;
    let transcoded_audio = transcoded_audio
        .map(|wav| ac3_soundtrack(&wav))
        .transpose()?;

    Ok(PreparedTitle {
        video_path,
        transcoded_audio,
        transcoded: true,
        soundtrack_delay: 0,
        audio_tracks: Vec::new(),
    })
}

/// The files a slideshow's DVD pictures are kept in, in `cache_dir` by its key ([`slideshow_cache_key`]): the MPEG-2
/// video, the sound, and the mark that both are whole. [`prepare_slideshow`] takes them as they are when all three are
/// there.
fn slideshow_files(cache_dir: &Path, key: &str) -> [PathBuf; 3] {
    ["m2v", "wav", "ok"]
        .map(|extension| crate::cache::file(cache_dir, &format!("{key}.{extension}")))
}

/// M6.1290: whether `slideshow` is rendered into `cache_dir` for the project as it is now (File ▸ Render ▸ Slideshow, or a
/// build that made it): the files [`prepare_slideshow`] would take as they are, found by the same key at `budget`'s
/// rates. Not when the key cannot be made (a slide's file is gone: the show cannot be rendered as it is). M6.1300: and
/// each slide's tile ([`slides_rendered`]).
pub(crate) fn slideshow_rendered(
    project: &Project,
    slideshow: &Slideshow,
    cache_dir: &Path,
    budget: &Budget,
) -> crate::RenderedShow {
    let whole = slideshow_cache_key(project, slideshow, budget).is_ok_and(|key| {
        slideshow_files(cache_dir, &key)
            .iter()
            .all(|file| file.is_file())
    });
    crate::RenderedShow {
        whole,
        slides: slides_rendered(project, slideshow, cache_dir, disc_pieces(project, budget)),
    }
}

/// M6.1300: what a DVD's slides (and an SD Blu-ray's of MPEG-2) are drawn on, at `budget`'s shape. M6.1313: an SD
/// Blu-ray's field by field.
fn disc_pieces(project: &Project, budget: &Budget) -> PieceCanvas<'static> {
    PieceCanvas::Disc {
        standard: transcode_standard(project.settings.standard),
        wide: budget.wide,
        fields: slides_in_fields(project),
    }
}

/// M6.1313: whether a disc's MPEG-2 slideshows are drawn field by field: an SD Blu-ray's are, as its H.264 ones and as
/// Encore's (the same pictures as its H.264's), an NTSC one's bottom field first; a DVD's are drawn as whole frames.
fn slides_in_fields(project: &Project) -> bool {
    project.settings.kind == DiscKind::BluRay
}

/// M6.1300: whether each slide's tile of `slideshow` on `canvas` is rendered into `cache_dir`: whether the markers of the
/// pieces it stands for are there (its pan and zoom, the transitions into and out of it: Encore's line over the tile,
/// docs/encore-behavior.md 9.10). A tile without pieces is (there is nothing to render); none is when the pieces cannot
/// be worked out (a slide's file is gone).
fn slides_rendered(
    project: &Project,
    slideshow: &Slideshow,
    cache_dir: &Path,
    canvas: PieceCanvas<'_>,
) -> Vec<bool> {
    let count = slideshow.slides.len();
    let Ok(pieces) = show_pieces(project, slideshow, canvas) else {
        return vec![false; count];
    };
    let mut tiles = vec![true; count];
    for piece in pieces {
        if !cache_dir
            .join(disccraft_transcode::slideshow::piece_name(piece.key))
            .is_file()
        {
            for tile in piece.tiles {
                if let Some(tile) = tiles.get_mut(tile) {
                    *tile = false;
                }
            }
        }
    }
    tiles
}

/// M6.1300: the pieces of `slideshow` on `canvas` ([`disccraft_transcode::slideshow::slideshow_pieces`]).
fn show_pieces(
    project: &Project,
    slideshow: &Slideshow,
    canvas: PieceCanvas<'_>,
) -> Result<Vec<disccraft_transcode::slideshow::SlidePiece>, DvdError> {
    let inputs = slideshow_inputs(project, slideshow)?;
    disccraft_transcode::slideshow::slideshow_pieces(&inputs, show_transition(slideshow), canvas)
        .map_err(|error| DvdError::Unsupported(error.to_string()))
}

/// M6.1300: names in the build's cache `cache_dir` the files a render of `slideshow` on `canvas` leaves there (the
/// markers of its pieces, an H.264 show's sections), so that a build keeps them (M6.630), also one that takes the show as
/// it is. Ones that cannot be worked out are not named (the show cannot be rendered as it is).
fn name_show_parts(
    project: &Project,
    slideshow: &Slideshow,
    cache_dir: &Path,
    canvas: PieceCanvas<'_>,
) {
    let Ok(inputs) = slideshow_inputs(project, slideshow) else {
        return;
    };
    let transition = show_transition(slideshow);
    if let Ok(names) = disccraft_transcode::slideshow::show_part_names(&inputs, transition, canvas)
    {
        for name in names {
            let _ = crate::cache::file(cache_dir, &name);
        }
    }
}

/// The transition of `slideshow` as the renderer takes it: the show's own, between slides that have none of their own.
fn show_transition(slideshow: &Slideshow) -> Transition {
    Transition {
        kind: transition_kind(slideshow.transition),
        seconds: transition_seconds(slideshow.transition_duration),
        options: transition_options(&slideshow.transition_options),
    }
}

/// Allocate bitrate using an injectable duration probe.
fn budget_with_probe(
    project: &Project,
    probe: &dyn Fn(&Path) -> Result<f64, DvdError>,
) -> Result<Budget, DvdError> {
    let extras = Extras::of(project, probe);
    let room = sd_room_bits(project, probe, extras)?;
    let scan = scan_with_hd_on_sd(project, probe)?;

    let audio_bitrate = if scan.transcode_count == 0 {
        LPCM_STEREO_BITRATE
    } else {
        scan.largest_audio_bitrate
    };

    let max_bitrate = max_bitrate_for_audio_bitrate(audio_bitrate, project.settings.kind)?;
    let shared = |video_bitrate| Budget {
        video_bitrate,
        max_bitrate,
        max_average: max_bitrate,
        wide: project.settings.widescreen,
        audio_bitrate,
        mended: false,
    };

    if scan.transcode_count == 0 {
        return Ok(Budget {
            video_bitrate: 0,
            max_bitrate,
            max_average: max_bitrate,
            wide: project.settings.widescreen,
            audio_bitrate,
            mended: false,
        });
    }

    // Every transcoded title has a bit rate of its own: nothing is left to share out.
    let video_bitrate = if scan.transcode_seconds > 0.0 {
        // M6.1616: less what was taken off for a disc that came out too large.
        let (capacity_bits, extras) = fitted_room(project, probe, (room, extras), &scan)?;
        let video_bitrate = allocate_video_bitrate(capacity_bits, &scan, max_bitrate)?;
        let video_bitrate = beside_empty_packs(
            project,
            probe,
            extras,
            (&scan, capacity_bits, video_bitrate),
        )?;
        // M6.1703: and where the disc then does not fit as the estimate counts it, a rate at which it does.
        within_estimate(project, probe, extras, (&scan, shared(video_bitrate)))?
    } else {
        0
    };

    Ok(shared(video_bitrate))
}

/// The video bit rate (bit/s) asset `video` is transcoded at by its own transcode setting for the disc's kind (the
/// DVD setting on a DVD, the Blu-ray one on a Blu-ray); `None`: the rate that fits the disc.
pub(crate) fn fixed_video_bitrate(
    project: &Project,
    video: disccraft_project::AssetId,
) -> Option<u32> {
    let asset = project.assets.get(&video)?;
    let kbps = match project.settings.kind {
        DiscKind::Dvd => asset.transcode_kbps?,
        DiscKind::BluRay => asset.bluray_transcode.as_ref()?.kbps,
    };
    kbps.clamp(
        disccraft_project::MIN_TRANSCODE_KBPS,
        disccraft_project::MAX_TRANSCODE_KBPS,
    )
    .checked_mul(1000)
}

/// How the video of `input` is transcoded: its asset's own setting (Encore's quality presets), one-pass VBR for
/// anything else.
pub(crate) fn rate_mode(project: &Project, input: &Path) -> disccraft_transcode::RateMode {
    use disccraft_project::TranscodeMode;
    use disccraft_transcode::RateMode;
    let asset = crate::project_look::first_asset_of(project, input);
    // A Blu-ray's: its own Blu-ray setting's (Encore's presets are one-pass VBR; a preset of the user's may take
    // two passes or keep the rate constant, M6.328).
    let mode = if project.settings.kind == DiscKind::BluRay {
        asset
            .and_then(|asset| asset.bluray_transcode.as_ref())
            .map(|setting| setting.mode)
    } else {
        asset.map(|asset| asset.transcode_mode)
    };
    match mode.unwrap_or_default() {
        TranscodeMode::Vbr => RateMode::Vbr,
        TranscodeMode::Vbr2Pass => RateMode::Vbr2Pass,
        TranscodeMode::Cbr => RateMode::Cbr,
    }
}

/// Whether the video of `input` is transcoded as film (Encore's NTSC DV 23.976 presets: 23.976 progressive pictures
/// shown by 3:2 pulldown), on an NTSC DVD: with one of those presets, whatever the video, and a video that is film
/// ([`disccraft_transcode::is_film`]) with any other setting (M6.883 Automatic: every fourth of its pictures had been on
/// the disc twice; M6.1359 another preset, as Encore's DVD of a 23.976 video with its NTSC DV High quality 7Mb VBR 2 Pass
/// preset, docs/encore-behavior.md 9.96: its pictures had been made into the fields of 29.97 frames). Not one whose
/// frames are to be blended, but with a film preset: they are for a disc of another rate than its own.
pub(crate) fn film_of(project: &Project, input: &Path) -> bool {
    project.settings.kind == DiscKind::Dvd
        && project.settings.standard == VideoStandard::Ntsc
        && crate::project_look::first_asset_of(project, input).is_some_and(|asset| {
            (asset.transcode_kbps.is_some() && asset.transcode_film)
                || (!asset.frame_blend && disccraft_transcode::is_film(input))
        })
}

/// M6.1359: whether the DVD makes the video of asset `asset` film ([`film_of`]; its GOP then at most 14 pictures,
/// [`disccraft_project::dvd_gop_most`]).
#[must_use]
pub fn asset_dvd_film(project: &Project, asset: disccraft_project::AssetId) -> bool {
    project
        .assets
        .get(&asset)
        .is_some_and(|found| film_of(project, &found.media_file()))
}

/// How hard the transcode of `input` searches for motion (M6.326, Encore's quality): its asset's DVD preset's on a
/// DVD (with a rate of its own), its Blu-ray preset's on a Blu-ray (an SD one's MPEG-2); else the best.
pub(crate) fn quality_of(project: &Project, input: &Path) -> u8 {
    use disccraft_project::{BEST_QUALITY, MIN_QUALITY};
    let asset = crate::project_look::first_asset_of(project, input);
    let quality = match project.settings.kind {
        DiscKind::Dvd => asset
            .filter(|asset| asset.transcode_kbps.is_some())
            .map(|asset| asset.transcode_quality),
        DiscKind::BluRay => asset
            .and_then(|asset| asset.bluray_transcode.as_ref())
            .map(|setting| setting.quality),
    };
    quality
        .unwrap_or(BEST_QUALITY)
        .clamp(MIN_QUALITY, BEST_QUALITY)
}

/// How the transcode of `input` makes its pictures (M6.327): its asset's Encore rendering checkboxes, for either
/// kind of disc.
pub(crate) fn rendering_of(project: &Project, input: &Path) -> disccraft_transcode::Rendering {
    crate::project_look::first_asset_of(project, input).map_or_else(Default::default, |asset| {
        disccraft_transcode::Rendering {
            max_quality: asset.max_render_quality,
            frame_blend: asset.frame_blend,
        }
    })
}

/// M6.1322: the GOP of the transcode of `input` for a DVD: its asset's own (Encore's preset's M and N Frames; with a rate
/// of its own), else DiscCraft's. M6.1328: for an SD Blu-ray's MPEG-2 (made here, to a DVD's GOP), its Blu-ray preset's.
pub(crate) fn gop_of(project: &Project, input: &Path) -> disccraft_transcode::GopShape {
    crate::project_look::first_asset_of(project, input).map_or_else(Default::default, |asset| {
        match project.settings.kind {
            // M6.1340: an M of 2 to 8 (one written outside DiscCraft to the nearest).
            DiscKind::Dvd if asset.transcode_kbps.is_some() => disccraft_transcode::GopShape {
                m: asset.transcode_gop_m.map(|m| m.clamp(2, 8)),
                n: asset.transcode_gop_n,
            },
            // M6.1328: an SD Blu-ray's MPEG-2 (made here) by its Blu-ray preset's. M6.1340: of an M of 2 or 3 still, as
            // the HD Blu-ray's ([`disccraft_project::BD_GOP_M_FRAMES`]).
            DiscKind::BluRay if asset.bluray_transcode.is_some() => disccraft_transcode::GopShape {
                m: asset.bluray_gop_m.map(|m| m.clamp(2, 3)),
                n: asset.bluray_gop_n,
            },
            DiscKind::Dvd | DiscKind::BluRay => Default::default(),
        }
    })
}

/// M6.1332: the field order the transcode of the video `input` is made in: its asset's own ([`chosen_field_order`]).
pub(crate) fn field_order_of(
    project: &Project,
    input: &Path,
) -> Option<disccraft_project::FieldOrder> {
    crate::project_look::first_asset_of(project, input)
        .and_then(|asset| chosen_field_order(project, asset))
}

/// M6.1332: the field order `asset`'s video is made in on the project's disc: that of its own quality preset (Encore's
/// Field Order), with a rate of its own on a DVD, of its Blu-ray preset on a Blu-ray (no progressive one there: its
/// interlaced formats'); `None`: "Automatic (based on source)", as DiscCraft makes them.
#[must_use]
pub fn chosen_field_order(
    project: &Project,
    asset: &disccraft_project::Asset,
) -> Option<disccraft_project::FieldOrder> {
    match project.settings.kind {
        DiscKind::Dvd => asset.transcode_kbps.and(asset.transcode_field_order),
        DiscKind::BluRay => asset
            .bluray_transcode
            .as_ref()
            .and(asset.bluray_field_order)
            .filter(|order| *order != disccraft_project::FieldOrder::Progressive),
    }
}

/// M6.1328: the least bit rate (bit/s) the transcode of the video `input` keeps to: its asset's own (Encore's Minimum
/// Bitrate of its preset), with a rate of its own on a DVD, of its Blu-ray preset on an SD Blu-ray (its MPEG-2 is made
/// here); 0: none.
pub(crate) fn min_rate_of(project: &Project, input: &Path) -> u32 {
    crate::project_look::first_asset_of(project, input)
        .and_then(|asset| match project.settings.kind {
            DiscKind::Dvd => asset.transcode_kbps.and(asset.transcode_min_kbps),
            DiscKind::BluRay => asset.bluray_transcode.as_ref().and(asset.bluray_min_kbps),
        })
        .map_or(0, |kbps| kbps.saturating_mul(1000))
}

/// The bits of the disc a DVD's titles, or a Blu-ray's in SD MPEG-2, may take ([`capacity_bits`]), on a Blu-ray as its
/// stream sends them ([`bd_stream_bits`]).
fn sd_room_bits(
    project: &Project,
    probe: &dyn Fn(&Path) -> Result<f64, DvdError>,
    extras: Extras,
) -> Result<u64, DvdError> {
    let bits = capacity_bits(project, extras)?;
    Ok(if project.settings.kind == DiscKind::BluRay {
        bd_stream_bits(bits, played_seconds(project, probe))
    } else {
        bits
    })
}

/// M6.1616: `room`, the bits of the disc the titles of `scan` may take with `extras`, less what was taken off for the
/// project as it is when its disc came out too large ([`fit`]), with what is taken off in the extras.
fn fitted_room(
    project: &Project,
    probe: &dyn Fn(&Path) -> Result<f64, DvdError>,
    (room, extras): (u64, Extras),
    scan: &Scan,
) -> Result<(u64, Extras), DvdError> {
    let capacity = project.settings.capacity.bytes();
    let fit_bytes = fit::taken_off(fit::sd_about(project, room, scan), capacity);
    if fit_bytes == 0 {
        return Ok((room, extras));
    }
    let extras = Extras {
        fit_bytes,
        ..extras
    };
    Ok((sd_room_bits(project, probe, extras)?, extras))
}

/// The bits of the disc the titles may take: its capacity less a 4 percent reserve, the ROM content (the files that go on
/// the disc beside the video) and what the menus and the subtitles take (M6.930). These are taken off in steps of half a
/// percent of the capacity (M6.936): the titles' rate is fitted to the rest, and a word corrected in a subtitle or a ROM
/// file a little larger would have every title transcoded again.
fn capacity_bits(project: &Project, extras: Extras) -> Result<u64, DvdError> {
    let capacity = project.settings.capacity.bytes();
    let room = capacity
        .checked_mul(96)
        .map(|bytes| bytes / 100)
        .filter(|bytes| *bytes <= u64::MAX / 8)
        .ok_or_else(|| DvdError::Invalid("disc capacity overflow".to_string()))?;
    let rom = rom_bytes(project)?;
    if rom > room {
        return Err(DvdError::Invalid(
            "the ROM content is larger than the disc capacity".to_string(),
        ));
    }
    let taken = rom.saturating_add(extras.off_the_titles(capacity));
    let stepped = taken
        .checked_next_multiple_of(capacity / 200)
        .filter(|stepped| *stepped <= room)
        .unwrap_or(taken);
    room.checked_sub(stepped)
        .map(|bytes| bytes.saturating_mul(8))
        .ok_or_else(|| {
            DvdError::Invalid(
                "the menus and the subtitles take more than the disc capacity leaves".to_string(),
            )
        })
}

/// The bytes the project's ROM content takes on the disc.
fn rom_bytes(project: &Project) -> Result<u64, DvdError> {
    let content = project.rom_content().map_err(DvdError::Invalid)?;
    Ok(disccraft_project::rom_disc_bytes(
        &content,
        project.settings.kind,
    ))
}

/// Return the muxer video bitrate ceiling after an audio bitrate: a DVD's 10.08 Mbit/s, or on a Blu-ray (M6.347)
/// what its transport stream leaves, at most the SD video's 9.8 Mbit/s.
fn max_bitrate_for_audio_bitrate(audio_bitrate: u32, kind: DiscKind) -> Result<u32, DvdError> {
    if kind == DiscKind::BluRay {
        return BD_STREAMS_BITRATE
            .checked_sub(audio_bitrate)
            .filter(|room| *room >= MIN_VIDEO_BITRATE)
            .map(|room| room.min(MAX_MUX_VIDEO_BITRATE))
            .ok_or_else(|| {
                DvdError::Invalid(format!(
                    "the sound ({audio_bitrate} bit/s) takes too much of the Blu-ray's stream"
                ))
            });
    }
    // (M6.1246: Project Check names the timelines, [`too_much_sound`].)
    let refusal = sound_room::REFUSAL;
    let max_bitrate = MAX_MUX_VIDEO_BITRATE
        .checked_sub(audio_bitrate)
        .ok_or_else(|| DvdError::Invalid(refusal.to_string()))?;

    if audio_bitrate >= MAX_LPCM_AUDIO_BITRATE || max_bitrate < MIN_VIDEO_BITRATE {
        return Err(DvdError::Invalid(format!(
            "{refusal} ({max_bitrate} bit/s video headroom)"
        )));
    }

    Ok(max_bitrate)
}

/// Scan all timelines and slideshows and accumulate bitrate requirements.
fn scan_project(
    project: &Project,
    probe: &dyn Fn(&Path) -> Result<f64, DvdError>,
) -> Result<Scan, DvdError> {
    let mut scan = scan_timelines(project, probe)?;
    scan_slideshows(project, &mut scan)?;
    scan.own_at_most(scan.own_most(project.settings.kind));
    Ok(scan)
}

/// Scan all timelines and accumulate passthrough and transcode requirements.
fn scan_timelines(
    project: &Project,
    probe: &dyn Fn(&Path) -> Result<f64, DvdError>,
) -> Result<Scan, DvdError> {
    let mut scan = Scan::default();

    for timeline in project.timelines.values() {
        scan_timeline(project, timeline, probe, &mut scan)?;
    }

    Ok(scan)
}

/// Scan one timeline as either passthrough or transcode.
fn scan_timeline(
    project: &Project,
    timeline: &Timeline,
    probe: &dyn Fn(&Path) -> Result<f64, DvdError>,
    scan: &mut Scan,
) -> Result<(), DvdError> {
    // M6.1321: an HD title of an SD Blu-ray is budgeted as HD ([`hd_budget::hd_on_sd_part`]).
    if crate::hd_on_sd(project, timeline) {
        return Ok(());
    }
    // M6.1647: the black its build makes (of sound alone, after its video, in front of its clips) goes on the disc too, of
    // the timeline as it is (the alternatives of its parental chapters follow it).
    let black = match project.settings.kind {
        DiscKind::Dvd => BlackAs::Packed,
        DiscKind::BluRay => BlackAs::File,
    };
    let black = built_black_bytes(project, timeline, black);
    scan.passthrough_bits = add_bits(scan.passthrough_bits, black)?;
    // M6.868: the videos that play in place of parental chapters are on the disc as well. Not counted, one beside video
    // that goes there as it is got no rate at all, which stopped the build, and the others took from the reserve.
    let extended = crate::parental::with_alternatives(project, timeline);
    let timeline = extended.as_ref().unwrap_or(timeline);
    // M6.1353: sound only, its sound over the black the build makes. M6.1387: and one with nothing on it, whose moment of
    // black and silence (M6.1358) takes next to nothing, as in the estimate. It stopped the rates of the project as it is
    // (the build's are of the project as it makes it, [`as_built`]) at its video, which it has not: File ▸ Render ▸
    // Slideshow said "referenced asset does not exist", and no slideshow was ever rendered for the line over its tiles.
    if timeline.is_sound_only() || timeline.plays_nothing() {
        return scan_passthrough(project, timeline, probe, scan);
    }
    let video_path = asset_path(project, timeline.video)?;
    let video_path: &Path = &video_path;

    // More than one clip: joined as they are (the build refuses clips that would need a transcode). (M6.1650: and the black a
    // timeline of sound alone was given, which a title the Blu-ray build encodes has not written.)
    if !timeline.more_video.is_empty()
        || !timeline.video_trims.is_empty()
        || timeline.has_video_gaps()
        || is_built_black(video_path)
        || passes_through(project, video_path)
    {
        scan_passthrough(project, timeline, probe, scan)
    } else {
        scan_transcode(project, timeline, video_path, probe, scan)
    }
}

/// Add passthrough video and audio file sizes to the scan.
fn scan_passthrough(
    project: &Project,
    timeline: &Timeline,
    probe: &dyn Fn(&Path) -> Result<f64, DvdError>,
    scan: &mut Scan,
) -> Result<(), DvdError> {
    // M6.1353: a timeline of sound only (M6.1335) has no video of its own: the build plays its sound over a black video
    // it makes ([`with_black_for_sound`]), whose pictures take next to nothing, so its sound is counted for as long as
    // its title plays ([`black_seconds`]). It was left out of the estimate.
    let video_path = if timeline.is_empty() {
        None
    } else {
        Some(asset_path(project, timeline.video)?)
    };
    let video_length = || match video_path.as_deref() {
        Some(path) => positive_seconds(probe(path)?),
        None => positive_seconds(0.0),
    };
    // M6.496: how long the timeline plays, for its sound.
    let timeline_seconds = timeline_play_seconds(project, timeline, probe);
    let mut transcodes = false;
    for (index, video) in timeline.videos().into_iter().enumerate() {
        let path = asset_path(project, video)?;
        let path: &Path = &path;
        // M6.1650: the black of sound alone of a title the Blu-ray build encodes is its own, made in the title's coding
        // (its HD budget counts it): the DVD's black it stands for is not written. Counted as a video to convert of its
        // length, it stopped the build of a full disc ("the timelines are too long for the disc capacity").
        if is_built_black(path) && crate::encodes_title(project, timeline) {
            continue;
        }
        if passes_through(project, path) {
            // A container's video is its MPEG-2 alone.
            let found = container(path, project.settings.standard);
            let video_bytes = match found.as_ref().and_then(|found| found.video.as_ref()) {
                Some(plan) => plan.bytes,
                // M6.1647: the black a build made of the project ([`as_built`], whose rates the build works out), as it
                // takes a DVD's packs: as the estimate counts it before it is made ([`built_black_bytes`]).
                None if project.settings.kind == DiscKind::Dvd && is_built_black(path) => {
                    match packed_black(path) {
                        Some(bytes) => bytes,
                        None => file_size(path)?,
                    }
                }
                None => file_size(path)?,
            };
            // M6.1122: more where GOPs of it are converted (M6.1233: up to 1.4 times what these take more).
            let anew = anew::part_anew(project, path) * anew::TAKE_MORE;
            // `as` saturates; no more than half of a file.
            let video_bytes = video_bytes.saturating_add((video_bytes as f64 * anew) as u64);
            scan.passthrough_bits = add_bits(scan.passthrough_bits, video_bytes)?;
        } else {
            // A clip of a joined timeline that needs a transcode: its picture takes part of the bitrate budget (the
            // part it is trimmed to: the rest of the transcode is not on the disc, M6.409). M6.496: one with a rate
            // of its own (or the timeline's first video's, as the join gives it to every clip) takes that much of the
            // disc, as a title of its own does; it was counted in the shared budget.
            let seconds = trimmed_seconds(
                positive_seconds(probe(path)?)?,
                timeline.video_trim(index),
                project.settings.standard,
            );
            match fixed_video_bitrate(project, video)
                .or_else(|| fixed_video_bitrate(project, timeline.video))
            {
                Some(fixed) => {
                    // (M6.1712: one kept constant comes out more. M6.1720: at no more than the sound leaves it.)
                    let constant = rate_mode(project, path) == disccraft_transcode::RateMode::Cbr;
                    scan.own.push((seconds, fixed, constant));
                }
                None => {
                    scan.transcode_seconds += seconds;
                    scan.shared_encodes = scan.shared_encodes.saturating_add(1);
                    scan.sources = fit::with_file(scan.sources, path);
                }
            }
            scan.transcode_count = scan
                .transcode_count
                .checked_add(1)
                .ok_or_else(|| DvdError::Invalid("too many timelines".to_string()))?;
            transcodes = true;
        }
    }

    // M6.502: transcoded clips share the mux rate with the timeline's sound, as a title of one video does: the
    // encoder's maximum leaves it room. Without it, the clips were made for 9.8 Mbit/s beside the sound, more than
    // the mux carries, and a long loud passage failed the build after the whole transcode.
    if transcodes {
        let secs = match timeline_seconds.filter(|secs| *secs > 0.0) {
            Some(secs) => secs,
            None => video_length()?,
        };
        let sound = title_sound(project, timeline, secs)?;
        scan.largest_audio_bitrate = scan.largest_audio_bitrate.max(sound.playing);
    }

    // The whole timeline's length (M6.496: it was its first clip's).
    let seconds = || match timeline_seconds.filter(|secs| *secs > 0.0) {
        Some(secs) => Ok(secs),
        None => video_length(),
    };
    // (M6.1357: a track left empty takes next to nothing.)
    for track in timeline.audio.iter().filter(|track| !track.is_empty()) {
        let audio_path = asset_path(project, track.asset)?;
        let audio_path: &Path = &audio_path;
        let kind = audio_kind(audio_path, project.settings.kind);
        // (DTS taken out of a video counts by its own rate, M6.1040; M6.1073: and out of a file of DTS-HD, whose size is
        // not its core's.)
        let is_dts_inside = !is_plain_dts(audio_path, kind)
            && crate::dts_track::disc_dts(audio_path, track.stream).is_some();
        let whole = track.is_whole() && track.stream == 0 && !is_dts_inside;
        let bits = match kind {
            AudioKind::Ac3 | AudioKind::Dts | AudioKind::Wav if whole => {
                let bytes = file_size(audio_path)?;
                bits_in_title(bytes, file_rate(project, audio_path), timeline_seconds)?
            }
            AudioKind::Transcode
                if whole && let Some(sound) = container_ac3(project, audio_path) =>
            {
                bits_in_title(sound.bytes, Some(sound.rate), timeline_seconds)?
            }
            // M6.868: every clip of the track, joined with silence between them (the first one's file alone was
            // counted). M6.985: and any sound that is converted, moved or trimmed as a converted title's: PCM and
            // MPEG audio by their own rates (they were counted as Dolby Digital), each to where it ends.
            _ => {
                let secs = seconds()?;
                bits_for_seconds(secs, track_sound(project, track, secs)?.average)?
            }
        };
        scan.passthrough_bits = scan.passthrough_bits.saturating_add(bits);
        scan.sound_bits += bits as f64;
        if let Ok(secs) = seconds()
            && let Ok(sound) = track_sound(project, track, secs)
        {
            scan.empty_bits += f64::from(sound.empty) * secs;
        }
    }
    // M6.985: one clip without an audio track plays its file's own sound, which was not counted.
    if timeline.audio.is_empty()
        && timeline.more_video.is_empty()
        && let Some(video_path) = video_path.as_deref()
    {
        let bits = match container_ac3(project, video_path) {
            Some(sound) => bits_in_title(sound.bytes, Some(sound.rate), timeline_seconds)?,
            None if disccraft_transcode::probe_video(video_path)
                .is_ok_and(|probe| probe.has_audio) =>
            {
                let secs = seconds()?;
                let sound = own_sound_rate(project, timeline, secs)?;
                scan.empty_bits += f64::from(sound.empty) * secs;
                bits_for_seconds(secs, sound.average)?
            }
            None => 0,
        };
        scan.passthrough_bits = scan.passthrough_bits.saturating_add(bits);
        scan.sound_bits += bits as f64;
    }

    Ok(())
}

/// How long `timeline` plays: its clips as trimmed and the gaps before them (M6.496), and (M6.1344) the black after them
/// up to the end of its sound (M6.1348: or its subtitles, or a chapter left past them: [`black_after_video`]); `None` when
/// a clip's length cannot be read.
fn timeline_play_seconds(
    project: &Project,
    timeline: &Timeline,
    probe: &dyn Fn(&Path) -> Result<f64, DvdError>,
) -> Option<f64> {
    let video = clip_spans(project, timeline, probe)
        .map(|spans| spans.last().map_or(0.0, |span| span.1 + span.2))?;
    Some(video + black_seconds(project, timeline))
}

/// M6.1344: how long the black after the video of `timeline` plays, to the end of its sound (M6.1348: or of what else goes
/// on past it: [`black_after_video`]): 0 when it has none. (Its pictures take next to nothing of the disc; the sound over
/// it is counted with the title's.) M6.1353: a timeline of sound only is all black, as long as the build makes it
/// ([`with_black_for_sound`]).
pub(super) fn black_seconds(project: &Project, timeline: &Timeline) -> f64 {
    let frame = frame_ticks(project.settings.standard) as f64 / 254_016_000_000.0;
    if timeline.is_sound_only() {
        return if sound_only_seconds(project, timeline).is_some() {
            f64::from(title_end_frame(project, timeline, 0).max(1)) * frame
        } else {
            0.0
        };
    }
    black_after_video(project, timeline).map_or(0.0, |(video, end)| f64::from(end - video) * frame)
}

/// M6.1408: where each clip of `timeline` starts to play (seconds), as the build's [`budget`] reads them ([`clip_spans`]).
pub(crate) fn clip_starts(project: &Project, timeline: &Timeline) -> Option<Vec<f64>> {
    let spans = clip_spans(project, timeline, &held_probe(project, &budget_probe))?;
    Some(spans.iter().map(|(_, start, _)| *start).collect())
}

/// Where each clip of `timeline` plays (M6.498): (the clip's video, its start on the timeline and its length, in
/// seconds), the gaps before them counted; `None` when a clip's length cannot be read.
fn clip_spans(
    project: &Project,
    timeline: &Timeline,
    probe: &dyn Fn(&Path) -> Result<f64, DvdError>,
) -> Option<Vec<(AssetId, f64, f64)>> {
    let frame_seconds = frame_ticks(project.settings.standard) as f64 / 254_016_000_000.0;
    let mut spans = Vec::new();
    let mut at = 0.0_f64;
    for (index, video) in timeline.videos().into_iter().enumerate() {
        let path = asset_path(project, video).ok()?;
        let seconds = probe(&path).ok().filter(|seconds| seconds.is_finite())?;
        let start = at + f64::from(timeline.video_gap(index)) * frame_seconds;
        let trim = timeline.video_trim(index);
        // (M6.1368: a still trimmed to nothing is a frame of its picture, as the build makes it.)
        let length = if is_still(project, video) {
            f64::from(still_frames(trim)) * frame_seconds
        } else {
            trimmed_seconds(seconds, trim, project.settings.standard)
        };
        spans.push((video, start, length));
        at = start + length;
    }
    Some(spans)
}

/// How long the part of a clip `seconds` long that `trim` keeps plays (its frames at the disc's rate).
fn trimmed_seconds(
    seconds: f64,
    trim: disccraft_project::ClipTrim,
    standard: VideoStandard,
) -> f64 {
    let frame = frame_ticks(standard) as f64 / 254_016_000_000.0;
    let start = f64::from(trim.start) * frame;
    let end = trim
        .end
        .map_or(seconds, |end| (f64::from(end) * frame).min(seconds));
    (end - start).max(0.0)
}

/// Add transcode duration and audio bitrate to the scan.
fn scan_transcode(
    project: &Project,
    timeline: &Timeline,
    video_path: &Path,
    probe: &dyn Fn(&Path) -> Result<f64, DvdError>,
    scan: &mut Scan,
) -> Result<(), DvdError> {
    let seconds = positive_seconds(probe(video_path)?)?;
    scan.transcode_count = scan
        .transcode_count
        .checked_add(1)
        .ok_or_else(|| DvdError::Invalid("too many timelines".to_string()))?;

    // M6.1344: the sound plays on over the black after the video, to its end.
    let played = seconds + black_seconds(project, timeline);
    let sound = title_sound(project, timeline, played)?;
    scan.largest_audio_bitrate = scan.largest_audio_bitrate.max(sound.playing);
    scan.empty_bits += f64::from(sound.empty) * played;
    let audio_bitrate = sound.average;
    scan.sound_bits += f64::from(audio_bitrate) * played;
    // A video with a bit rate of its own (M6.251) takes that much of the disc, whatever is left for the others.
    if let Some(fixed) = fixed_video_bitrate(project, timeline.video) {
        // `as` saturates; bits of a title's sound.
        let bits = (played * f64::from(audio_bitrate)).ceil() as u64;
        scan.passthrough_bits = scan.passthrough_bits.saturating_add(bits);
        // (M6.1712: one kept constant comes out more. M6.1720: its video at no more than the sound leaves it.)
        let constant = rate_mode(project, video_path) == disccraft_transcode::RateMode::Cbr;
        scan.own.push((seconds, fixed, constant));
        return Ok(());
    }
    scan.transcode_seconds += seconds;
    scan.shared_encodes = scan.shared_encodes.saturating_add(1);
    scan.audio_bits += f64::from(audio_bitrate) * played;
    scan.sources = fit::with_file(scan.sources, video_path);
    Ok(())
}

/// Add slideshow durations to the scan as transcoded material with one LPCM track.
fn scan_slideshows(project: &Project, scan: &mut Scan) -> Result<(), DvdError> {
    // (M6.1375: one without slides is a moment of black, counted as little as a timeline with nothing on it. M6.1656:
    // one with sound is a timeline of its sound on the disc, counted as one there:
    // `Project::with_faults_as_built_sounded`.)
    let shows = project.slideshows.values();
    for slideshow in shows.filter(|show| !show.slides.is_empty()) {
        let seconds = slideshow_seconds(project, slideshow)?;
        scan.transcode_seconds += seconds;
        if !scan.transcode_seconds.is_finite() {
            return Err(DvdError::Invalid("slideshow duration overflow".to_string()));
        }

        scan.transcode_count = scan
            .transcode_count
            .checked_add(1)
            .ok_or_else(|| DvdError::Invalid("too many slideshows".to_string()))?;

        scan.largest_audio_bitrate = scan.largest_audio_bitrate.max(AC3_STEREO_BITRATE);
        scan.audio_bits += f64::from(AC3_STEREO_BITRATE) * seconds;
        scan.sound_bits += f64::from(AC3_STEREO_BITRATE) * seconds;

        if !scan.audio_bits.is_finite() {
            return Err(DvdError::Invalid("audio bitrate overflow".to_string()));
        }
    }
    scan.sources = fit::with_slides(project, scan.sources);

    Ok(())
}

/// How long a slideshow plays: M6.874: as built, so that a few slides stretched to an hour of music count as the hour
/// (they had counted as their own lengths, and the titles were coded too big for the disc). Without its sound file it
/// is the slides' own. M6.1430: with the black after them to the end of the sound ([`show_black`]; its pictures are coded
/// with the slides', at the show's one rate, and counted so).
fn slideshow_seconds(project: &Project, slideshow: &Slideshow) -> Result<f64, DvdError> {
    let mut own = 0.0_f64;
    for slide in &slideshow.slides {
        own += slide_seconds(slide.duration)?;
    }
    let built = effective_slide_durations(project, slideshow).map(|durations| {
        durations
            .iter()
            .map(|duration| duration.0 as f64)
            .sum::<f64>()
    });
    let black = built_black(project, slideshow).0 as f64 / TICKS_PER_SECOND_F64;
    Ok(built.map_or(own, |ticks| ticks / TICKS_PER_SECOND_F64) + black)
}

/// Convert a slide duration to seconds.
fn slide_seconds(duration: Tick) -> Result<f64, DvdError> {
    if duration.0 < 0 {
        return Err(DvdError::Invalid("slide duration is negative".to_string()));
    }

    let seconds = duration.0 as f64 / TICKS_PER_SECOND as f64;
    if !seconds.is_finite() || seconds <= 0.0 {
        return Err(DvdError::Invalid("slide duration out of range".to_string()));
    }

    Ok(seconds)
}

/// The length of a transition as the renderer takes it. M6.1368: one of no length, or of a negative one, is a cut, as the
/// preview shows it (the build refused it: "slide duration out of range").
fn transition_seconds(duration: Tick) -> f64 {
    (duration.0 as f64 / TICKS_PER_SECOND as f64).max(0.0)
}

/// Reject non-positive or non-finite durations.
fn positive_seconds(seconds: f64) -> Result<f64, DvdError> {
    if seconds.is_finite() && seconds > 0.0 {
        Ok(seconds)
    } else {
        Err(DvdError::Invalid(
            "video duration must be positive".to_string(),
        ))
    }
}

/// The bits a second a title's sound takes (M6.868).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct SoundRate {
    /// While it plays: what the video beside it has to leave free.
    pub(crate) playing: u32,
    /// On the average of the whole title, where a sound that ends before the video leaves the rest to it.
    pub(crate) average: u32,
    /// M6.1037: while it plays, with what a DVD's packs leave empty beside its frames: what it takes of the mux rate.
    pub(crate) packed: u32,
    /// On the average of the whole title, what its packs leave empty.
    pub(crate) empty: u32,
    /// M6.1732: of DTS, the bytes of each of its frames, which a Blu-ray's transport stream carries in a PES packet of its own
    /// ([`hd_budget::sound_wrap`]); 0 of other sound, and of sounds together.
    pub(crate) frame: u32,
}

impl SoundRate {
    /// Of sound that goes on as long as the title, or is made to.
    fn steady(rate: u32) -> Self {
        Self::for_part(rate, 1.0)
    }

    /// Of sound of `rate` bits a second that fills `share` of the title ([`track_share`]).
    fn for_part(rate: u32, share: f64) -> Self {
        Self {
            playing: rate,
            // `as` saturates; no more than the rate.
            average: (f64::from(rate) * share).ceil() as u32,
            packed: rate,
            empty: 0,
            frame: 0,
        }
    }

    /// M6.1732: the same, of DTS whose frames are of `bytes` ([`SoundRate::frame`]).
    fn of_dts_frames(self, bytes: usize) -> Self {
        Self {
            frame: u32::try_from(bytes).unwrap_or(u32::MAX),
            ..self
        }
    }

    /// The same, of sound whose packs take as much of the mux rate as `packed` says of its own.
    fn packed_as(self, packed: fn(u32) -> u32) -> Self {
        self.in_packs_of(self.playing, packed(self.playing))
    }

    /// The same, of sound of `rate` bits a second whose packs take `packed` of the mux rate.
    fn in_packs_of(self, rate: u32, packed: u32) -> Self {
        let empty = u64::from(packed.saturating_sub(rate)).saturating_mul(u64::from(self.average));
        Self {
            packed,
            empty: u32::try_from(empty / u64::from(rate.max(1))).unwrap_or(u32::MAX),
            ..self
        }
    }

    /// Of `bytes` of sound whose frames are of `rate` bits a second, in a title of `seconds`. It was counted as its
    /// bytes over the title's time alone: the video beside a sound that ends early was coded at a rate the multiplexer
    /// cannot send with it, and a sound longer than the title, the rest of which is left off, took the video's room (or
    /// stopped the build).
    fn of_file(bytes: u64, rate: Option<u32>, seconds: f64) -> Result<Self, DvdError> {
        let bits = bits_in_title(bytes, rate, Some(seconds))?;
        let average = bits as f64 / seconds;
        if !average.is_finite() || average > f64::from(u32::MAX) {
            return Err(DvdError::Invalid("audio bitrate overflow".to_string()));
        }
        // Inside `u32` (checked above).
        let average = average as u32;
        // (One as long as the title keeps the rate it was always counted at: the video made beside it stays good.)
        let as_long = rate.is_none_or(|rate| f64::from(average) >= f64::from(rate) * AS_LONG);
        let playing = rate.filter(|_| !as_long).unwrap_or(average);
        Ok(Self {
            playing,
            average,
            packed: rate.unwrap_or(playing),
            empty: 0,
            frame: 0,
        })
    }
}

/// The share of the title a sound covers that is taken for as long as it.
const AS_LONG: f64 = 0.99;

/// The bits of `bytes` of sound, of `rate` bits a second, that go on the disc in a title of `seconds`: what plays past
/// its end is left off.
fn bits_in_title(bytes: u64, rate: Option<u32>, seconds: Option<f64>) -> Result<u64, DvdError> {
    let bits = bytes
        .checked_mul(8)
        .ok_or_else(|| DvdError::Invalid("audio size overflow".to_string()))?;
    let title = rate
        .zip(seconds.filter(|seconds| seconds.is_finite() && *seconds > 0.0))
        .map(|(rate, seconds)| f64::from(rate) * seconds)
        .filter(|title| bits as f64 * AS_LONG > *title);
    // `as` saturates; less than the file's own bits here.
    Ok(title.map_or(bits, |title| title.ceil() as u64))
}

/// The bit rate of a sound file that goes on the disc as it is, as its first frame or its header has it.
fn file_rate(project: &Project, path: &Path) -> Option<u32> {
    match audio_kind(path, project.settings.kind) {
        AudioKind::Ac3 => ac3_rate(path),
        AudioKind::Dts => {
            let (rate, packed, _) = dts_rates(path)?;
            Some(match project.settings.kind {
                DiscKind::Dvd => packed,
                DiscKind::BluRay => rate,
            })
        }
        AudioKind::Wav => wav_bitrate(path, project.settings.kind),
        AudioKind::Transcode => None,
    }
}

/// The bit rate of the DTS file `path`, as its first frame says, what it takes of a DVD's mux rate, and the bytes of its
/// frames. (M6.1732: to the bit: it was of whole kbit/s, 1,509 of the 1,509.75 of frames of 2,013 bytes.)
fn dts_rates(path: &Path) -> Option<(u32, u32, usize)> {
    use disccraft_psmux::es::dts;
    let head = read_head(path)?;
    let rate = dts::first_frame_bit_rate(&head)?;
    let frame = dts::first_frame(&head)?;
    Some((
        rate,
        disccraft_psmux::mux::packed_dts_rate(rate, frame),
        frame.len,
    ))
}

/// The bit rate of the Dolby Digital file `path`, as its first frame says.
fn ac3_rate(path: &Path) -> Option<u32> {
    static KNOWN: Answers<(), Option<u32>> = Answers::new();
    let look = || {
        let kbps = disccraft_psmux::es::ac3::first_frame_bit_rate_kbps(&read_head(path)?);
        Some(kbps.and_then(|kbps| kbps.checked_mul(1000)))
    };
    KNOWN.of(path, (), look).flatten()
}

/// What the sound of `timeline`, which plays for `seconds`, takes.
pub(crate) fn title_sound(
    project: &Project,
    timeline: &Timeline,
    seconds: f64,
) -> Result<SoundRate, DvdError> {
    let mut total = SoundRate::default();
    for sound in title_sounds(project, timeline, seconds)? {
        let add = |one: u32, other: u32| {
            one.checked_add(other)
                .ok_or_else(|| DvdError::Invalid("audio bitrate exceeds u32".to_string()))
        };
        total = SoundRate {
            playing: add(total.playing, sound.playing)?,
            average: add(total.average, sound.average)?,
            packed: add(total.packed, sound.packed)?,
            empty: add(total.empty, sound.empty)?,
            frame: 0,
        };
    }
    Ok(total)
}

/// What each sound of `timeline` ([`title_sound`] is all of them) takes: its tracks', or the video's own soundtrack
/// (transcoded to AC-3, or kept as PCM, as its asset asks).
pub(crate) fn title_sounds(
    project: &Project,
    timeline: &Timeline,
    seconds: f64,
) -> Result<Vec<SoundRate>, DvdError> {
    if timeline.audio.is_empty() {
        let own = own_sound_rate(project, timeline, seconds)?;
        // M6.1727: a title whose videos have no sound has none on the disc (the build writes no soundtrack for it), and
        // its sound was counted as a converted one's: 192 kbit/s of Dolby Digital (1.536 Mbit/s of LPCM where the video
        // asks for PCM) all along: 1.44 MB a minute (11.5 MB with PCM). What the video beside it leaves free while it
        // plays stays as it was.
        let own = if brings_no_sound(project, timeline) {
            SoundRate {
                average: 0,
                empty: 0,
                ..own
            }
        } else {
            own
        };
        return Ok(vec![own]);
    }
    timeline
        .audio
        .iter()
        .map(|track| track_sound(project, track, seconds))
        .collect()
}

/// M6.1727: whether no video of `timeline`, which has no audio track, has sound: each one read, without sound, nor
/// Dolby Digital the disc carries as it is. A title of clips joined gets an audio track of their sounds where one has
/// any ([`with_clip_sounds`]). `false` when a file cannot be read.
fn brings_no_sound(project: &Project, timeline: &Timeline) -> bool {
    timeline.videos().into_iter().all(|video| {
        asset_path(project, video).is_ok_and(|path| {
            disccraft_transcode::probe_video(&path).is_ok_and(|probe| !probe.has_audio)
                && container_ac3(project, &path).is_none()
        })
    })
}

/// The share of a title of `seconds` that the sound of `track` fills: up to the end of its last clip (the silence in
/// front of its clips is written). M6.985: PCM, sound that is converted and a track of several clips were counted to
/// the title's end, though nothing follows them on the disc: a short 5.1 WAV under a long title took the room of twice
/// the video. 1 when the sound is as long as the title, or a file's length cannot be read.
fn track_share(project: &Project, track: &disccraft_project::AudioTrack, seconds: f64) -> f64 {
    if !(seconds.is_finite() && seconds > 0.0) {
        return 1.0;
    }
    let Some(end) = track_end(project, track) else {
        return 1.0;
    };
    let share = end / seconds;
    if share < AS_LONG { share } else { 1.0 }
}

/// M6.1368: whether sound-only `timeline` has nothing left to play: every clip of its tracks is trimmed to nothing, or
/// starts at the end of its file or after it.
pub(crate) fn plays_no_sound(project: &Project, timeline: &Timeline) -> bool {
    let mut tracks = timeline.audio.iter().filter(|track| !track.is_empty());
    tracks.all(|track| track_end(project, track).is_some_and(|end| end <= 0.0))
}

/// When the last clip of `track` ends, in seconds of the title; `None` when a file's length cannot be read. (Its sound: the
/// black a clip keeps after it is not written, M6.1619, [`track_kept_end`].)
fn track_end(project: &Project, track: &disccraft_project::AudioTrack) -> Option<f64> {
    clips_end(project, track, false)
}

/// M6.1619: when the last clip of `track` ends with the black it keeps after its sound
/// ([`disccraft_project::AudioClip::end_gap`], Encore CS6's hatched end of an audio clip whose file was replaced by a
/// shorter one): where the title lasts to. `None` when a file's length cannot be read.
pub(crate) fn track_kept_end(
    project: &Project,
    track: &disccraft_project::AudioTrack,
) -> Option<f64> {
    clips_end(project, track, true)
}

/// [`track_end`], with the black each clip keeps after its sound (`kept`) or without.
fn clips_end(project: &Project, track: &disccraft_project::AudioTrack, kept: bool) -> Option<f64> {
    let mut end = 0.0_f64;
    for (_, clip) in track.clips() {
        end = end.max(clip_end_seconds(project, &clip, kept)?);
    }
    Some(end)
}

/// Where `clip` ends on the timeline, in seconds: its sound, and (`kept`) the black it keeps after it. `None` when its
/// file's length cannot be read.
fn clip_end_seconds(
    project: &Project,
    clip: &disccraft_project::AudioClip,
    kept: bool,
) -> Option<f64> {
    let standard = project.settings.standard;
    let frame = frame_ticks(standard) as f64 / 254_016_000_000.0;
    let file = clip_file_seconds(project, clip)?;
    let trim = disccraft_project::ClipTrim {
        start: clip.trim_start,
        end: clip.trim_end,
    };
    let start = f64::from(clip.start) * frame;
    let black = if kept {
        f64::from(clip.end_gap) * frame
    } else {
        0.0
    };
    Some(start + trimmed_seconds(file, trim, standard) + black)
}

/// M6.1619: the frame of the timeline `clip` ends at, with the black it keeps after its sound, in the title's frames
/// ([`sound_only_frames`], as the title lasts: [`sound_end_frame`]; M6.1661: as Encore counts them). `None` when its
/// file's length cannot be read.
#[must_use]
pub fn audio_clip_end_frame(project: &Project, clip: &disccraft_project::AudioClip) -> Option<u32> {
    let seconds = clip_end_seconds(project, clip, true)?;
    if !(seconds.is_finite() && seconds > 0.0) {
        return Some(0);
    }
    Some(sound_only_frames(seconds, project.settings.standard))
}

/// How long the sound of the file of `clip` plays, as [`trimmed_seconds`] takes it: an out point past its end is its end
/// (M6.1368: the title went on in black and silence up to that point, while the screen ended it with the sound). A file that
/// cannot be read is as long as the clip's out point; `None` when it has none.
fn clip_file_seconds(project: &Project, clip: &disccraft_project::AudioClip) -> Option<f64> {
    sound_seconds(project, clip.asset).or_else(|| clip.trim_end.map(|_| f64::INFINITY))
}

/// How long the sound of `asset` plays: a video's as long as its video, or (M6.1380) to its own end when it goes on after
/// its pictures ([`sound_past_pictures`]). Found once for each file while the project is looked at (M6.1370: the title's
/// end, the sound after the video and each clip's share ask it of every clip).
fn sound_seconds(project: &Project, asset: AssetId) -> Option<f64> {
    let path = asset_path(project, asset).ok()?;
    let found = project.assets.get(&asset)?;
    let video = found.kind == disccraft_project::AssetKind::Video;
    let question = match (video, found.sound_past_pictures) {
        (true, false) => "seconds of a video's sound",
        (true, true) => "seconds of a video's sound past its pictures",
        (false, _) => "seconds of a sound",
    };
    remembered(project, question, &path, || {
        let seconds = match video {
            true => sound_past_pictures(project, asset).map_or_else(|| probe_seconds(&path), Ok),
            // (M6.1073: DTS has no decoder to tell its length.)
            false => disccraft_transcode::dts_seconds(&path)
                .map_or_else(|| disccraft_transcode::probe_audio_seconds(&path), Ok),
        };
        seconds
            .ok()
            .filter(|seconds| seconds.is_finite() && *seconds > 0.0)
    })
}

/// M6.1380: how long the sound of the video `asset` plays when it goes on after its last picture, in seconds from its first
/// picture: a program stream's or a QuickTime movie's that goes on for a second or more after them
/// ([`disccraft_transcode::sound_past_pictures`]), of a video imported since ([`disccraft_project::Asset::sound_past_pictures`]).
/// `None` when its sound ends with its pictures, as every video's did before.
#[must_use]
pub fn sound_past_pictures(project: &Project, asset: AssetId) -> Option<f64> {
    let found = project.assets.get(&asset)?;
    let plays_on = found.kind == disccraft_project::AssetKind::Video && found.sound_past_pictures;
    plays_on
        .then(|| disccraft_transcode::sound_past_pictures(&found.media_file()))
        .flatten()
}

/// M6.1393: how long the video `asset` is shown, in seconds from its first picture, when its last picture is held after its
/// pictures: a QuickTime movie whose sound plays on after them ([`sound_past_pictures`]), whose clip Encore CS6 makes as long
/// as its sound ([`disccraft_transcode::held_seconds`]; docs/encore-behavior.md 9.103). `None` for every other video (a
/// program stream's title goes on in black after its pictures, as Encore's).
#[must_use]
pub fn held_seconds(project: &Project, asset: AssetId) -> Option<f64> {
    let found = project.assets.get(&asset)?;
    let held = found.kind == disccraft_project::AssetKind::Video && found.sound_past_pictures;
    held.then(|| disccraft_transcode::held_seconds(&found.media_file()))
        .flatten()
}

/// M6.1393: [`held_seconds`] of the video whose file is `path`.
pub(crate) fn held_at(project: &Project, path: &Path) -> Option<f64> {
    let (asset, _) = project
        .assets
        .iter()
        .find(|(_, asset)| asset.sound_past_pictures && asset.media_file().as_ref() == path)?;
    held_seconds(project, *asset)
}

/// M6.1393: `probe` with a video whose last picture is held as long as it is shown ([`held_at`]).
fn held_probe<'a>(
    project: &'a Project,
    probe: &'a dyn Fn(&Path) -> Result<f64, DvdError>,
) -> impl Fn(&Path) -> Result<f64, DvdError> + 'a {
    // (M6.1650: and the black a timeline of sound alone was given, as long as its black: one that a title the Blu-ray
    // build encodes plays is not written.)
    move |path| {
        built_black_seconds(path)
            .or_else(|| held_at(project, path))
            .map_or_else(|| probe(path), Ok)
    }
}

/// M6.1393: the time (ticks) the video `input` is converted up to when its last picture is held after its pictures
/// ([`held_at`]): the frames its clip has.
fn held_to(project: &Project, input: &Path) -> Option<i64> {
    let seconds = held_at(project, input)?;
    let rate = project.settings.frame_rate();
    // `as` saturates; a clip's length is far inside the range.
    let frames = (seconds * rate.as_f64()).round() as i64;
    Some(rate.tick_of(frames).0)
}

/// How long a clip of the sound of `asset` plays at most, in seconds: a sound file's length, a video's sound's (as long as
/// its pictures, or [`sound_past_pictures`]). `None` when the file cannot be read.
#[must_use]
pub fn clip_sound_seconds(project: &Project, asset: AssetId) -> Option<f64> {
    if let Some(seconds) = sound_past_pictures(project, asset) {
        return Some(seconds);
    }
    let found = project.assets.get(&asset)?;
    disccraft_transcode::probe_audio_seconds(&found.media_file()).ok()
}

/// What one audio track of a title that plays for `seconds` takes.
pub(crate) fn track_sound(
    project: &Project,
    track: &disccraft_project::AudioTrack,
    seconds: f64,
) -> Result<SoundRate, DvdError> {
    // M6.1357: a track whose clips were all taken off plays a moment of silent Dolby Digital ([`with_silent_tracks`]).
    if track.is_empty() {
        return Ok(SoundRate::for_part(AC3_STEREO_BITRATE, 0.0));
    }
    let path = asset_path(project, track.asset)?;
    let path: &Path = &path;
    let kind = audio_kind(path, project.settings.kind);
    // M6.1040: DTS keeps its rate, moved, trimmed, joined or out of a video (a whole DTS file counts below).
    // M6.1037: on a DVD at what its packs take all along, so that they leave nothing more to count.
    if let DtsTrack::All(sound) = crate::dts_track::of_track(project, track)
        && !(is_plain_dts(path, kind) && track.is_whole())
    {
        let rate = crate::dts_track::bit_rate(sound, project.settings.kind);
        let part = SoundRate::for_part(rate, track_share(project, track, seconds));
        return Ok(part.of_dts_frames(sound.frame_bytes));
    }
    if let Some(sound) = crate::ac3_track::of_track(project, track) {
        return Ok(SoundRate::for_part(
            sound.kbps.saturating_mul(1000),
            track_share(project, track, seconds),
        ));
    }
    let container = (kind == AudioKind::Transcode)
        .then(|| container_ac3(project, path))
        .flatten();
    // A moved clip is made Dolby Digital; 24-bit / 96 kHz PCM goes on a DVD as it is, at its own rate. A sound
    // that is converted is LPCM when its asset asks for PCM.
    let converted = !track.is_whole()
        || !track.more.is_empty()
        || (kind == AudioKind::Transcode
            && container.is_none()
            && wav_is_fine_lpcm(path, project.settings.kind).is_none());
    // A track of several clips that are not all WAV is joined as Dolby Digital (M6.308): it counts so
    // (M6.346), not as the LPCM of its first clip's WAV. M6.725: at 448 kbit/s when a clip is 5.1, or at a
    // Dolby Digital clip's own rate when it is more (clips of one form are joined by their frames).
    let mixed = !track.more.is_empty() && !all_wav(project, track);
    let as_it_is = blu_ray_flac(project, track, path)
        .map(BluRayFlac::bitrate)
        .or_else(|| wav_is_fine_lpcm(path, project.settings.kind))
        .map(|rate| (rate, packed_lpcm_rate as fn(u32) -> u32))
        .or_else(|| dvd_mp2(path, project).map(|rate| (rate, packed_mpeg_rate as _)));
    let for_its_part = |rate: u32| SoundRate::for_part(rate, track_share(project, track, seconds));
    let lpcm = |rate: u32| for_its_part(rate).packed_as(packed_lpcm_rate);
    Ok(match as_it_is {
        _ if converted && wants_pcm(project, track.asset) => lpcm(converted_lpcm_bitrate(
            track_converted_channels(project, track),
        )),
        _ if mixed => for_its_part(mixed_track_bitrate(project, track)),
        Some((bitrate, packed)) if track.is_whole() => for_its_part(bitrate).packed_as(packed),
        _ => match (kind, container) {
            // A program or transport stream's AC-3 that goes on the disc as it is counts at its own rate (M6.985: moved
            // or trimmed, it is converted).
            (AudioKind::Transcode, Some(sound)) if track.is_whole() && track.stream == 0 => {
                SoundRate::of_file(sound.bytes, Some(sound.rate), seconds)?
            }
            (AudioKind::Ac3 | AudioKind::Dts, _) => {
                let rate = file_rate(project, path);
                let file = SoundRate::of_file(file_size(path)?, rate, seconds)?;
                let dts = (kind == AudioKind::Dts).then(|| dts_rates(path)).flatten();
                let file = dts.map_or(file, |(rate, packed, _)| file.in_packs_of(rate, packed));
                let sound = match rate.filter(|_| !track.is_whole()).map(for_its_part) {
                    // M6.985: the silence in front of a moved one counts, what is cut off a trimmed one does not.
                    Some(part) if part.average < part.playing || file.average < file.playing => {
                        part
                    }
                    _ => file,
                };
                dts.map_or(sound, |(_, _, frame)| sound.of_dts_frames(frame))
            }
            // M6.725: a WAV used as it is at its own rate (its channels: it was counted as stereo); one moved or
            // trimmed is converted, 5.1 for five to eight channels.
            (AudioKind::Wav, _) if track.is_whole() && track.more.is_empty() => lpcm(
                wav_bitrate(path, project.settings.kind)
                    .unwrap_or(LPCM_STEREO_BITRATE)
                    .max(LPCM_STEREO_BITRATE),
            ),
            (AudioKind::Wav, _) => lpcm(converted_lpcm_bitrate(track_converted_channels(
                project, track,
            ))),
            (AudioKind::Transcode, _) => for_its_part(converted_ac3_rate(
                project,
                track.asset,
                track_converted_channels(project, track),
            )),
        },
    })
}

/// The bit rate of the Dolby Digital a conversion makes of sound of `channels` channels as
/// [`disccraft_transcode::converted_channels`] counts them (M6.725): 448 kbit/s for 5.1, else 192.
fn converted_ac3_bitrate(channels: u16) -> u32 {
    if channels > 2 {
        AC3_FIVE_ONE_BITRATE
    } else {
        AC3_STEREO_BITRATE
    }
}

/// The bit rate of the 48 kHz 16-bit LPCM a conversion of `channels` channels is (M6.725): 1.536 Mbit/s stereo,
/// 4.608 Mbit/s 5.1.
fn converted_lpcm_bitrate(channels: u16) -> u32 {
    LPCM_STEREO_BITRATE / 2 * u32::from(channels.max(2))
}

/// The channels the conversion of `track`'s sound has: its file's sound stream's ([`disccraft_transcode::
/// converted_channels`]), or of several clips the most of theirs (the joined sound has the most, M6.725).
fn track_converted_channels(project: &Project, track: &disccraft_project::AudioTrack) -> u16 {
    let stream = track.stream as usize;
    track
        .clips()
        .iter()
        .filter_map(|(_, clip)| asset_path(project, clip.asset).ok())
        .map(|path| {
            // A clip's file with fewer streams plays its first (`audio_clip_sequence`): both are counted.
            let channels = disccraft_transcode::converted_channels(&path, stream);
            if stream == 0 {
                channels
            } else {
                channels.max(disccraft_transcode::converted_channels(&path, 0))
            }
        })
        .max()
        .unwrap_or(2)
}

/// The bit rate of a track of several clips joined as Dolby Digital: the conversion's ([`converted_ac3_bitrate`] of
/// the most channels of the clips), or a Dolby Digital clip's own rate when it is more (clips of one form are joined
/// by their frames, `ac3_clip_sequence`).
fn mixed_track_bitrate(project: &Project, track: &disccraft_project::AudioTrack) -> u32 {
    let own = track
        .clips()
        .iter()
        .filter_map(|(_, clip)| asset_path(project, clip.asset).ok())
        .filter(|path| audio_kind(path, project.settings.kind) == AudioKind::Ac3)
        .filter_map(|path| ac3_rate(&path))
        .max()
        .unwrap_or(0);
    converted_ac3_rate(
        project,
        track.asset,
        track_converted_channels(project, track),
    )
    .max(own)
}

/// The bit rate of a timeline's own soundtrack (its video's sound, without audio tracks): the conversion's (M6.725:
/// 448 kbit/s for 5.1, else 192; LPCM as its asset asks), or for a Blu-ray title encoded in HD, which keeps a program or
/// transport stream's Dolby Digital as it is (`prepare_title_sound`), that one's own rate (its file is not opened to
/// count its channels: a Blu-ray's clip is read through to be opened).
fn own_sound_rate(
    project: &Project,
    timeline: &Timeline,
    seconds: f64,
) -> Result<SoundRate, DvdError> {
    let video = asset_path(project, timeline.video)?;
    if wants_pcm(project, timeline.video) {
        let channels = disccraft_transcode::converted_channels(&video, 0);
        let sound = SoundRate::steady(converted_lpcm_bitrate(channels));
        return Ok(sound.packed_as(packed_lpcm_rate));
    }
    if crate::encodes_title(project, timeline)
        && timeline.more_video.is_empty()
        && let Some(sound) = container_ac3(project, &video)
    {
        let own = SoundRate::of_file(sound.bytes, Some(sound.rate), seconds)?;
        return Ok(SoundRate {
            playing: own.playing.max(AC3_STEREO_BITRATE),
            average: own.average.max(AC3_STEREO_BITRATE),
            packed: own.packed.max(AC3_STEREO_BITRATE),
            empty: own.empty,
            frame: 0,
        });
    }
    let channels = disccraft_transcode::converted_channels(&video, 0);
    Ok(SoundRate::steady(converted_ac3_rate(
        project,
        timeline.video,
        channels,
    )))
}

/// The bits of sound at `bitrate` for a duration in seconds.
fn bits_for_seconds(seconds: f64, bitrate: u32) -> Result<u64, DvdError> {
    if !seconds.is_finite() || seconds < 0.0 {
        return Err(DvdError::Invalid(
            "audio duration must be finite".to_string(),
        ));
    }

    let bits = f64::from(bitrate) * seconds;
    if !bits.is_finite() || bits > u64::MAX as f64 {
        return Err(DvdError::Invalid("audio bitrate overflow".to_string()));
    }

    // Finite and within u64 (checked above), so the cast is exact up to rounding.
    Ok(bits.ceil() as u64)
}

/// The bit rate `video_bitrate` of a DVD's titles, or the lower one at which they fit it with what the packs of their sound
/// leave empty (M6.1038): the reserve of [`capacity_bits`] is for what multiplexing adds to full ones, and an hour with
/// 5.1 PCM, or two and a half with stereo, came out larger than the disc. What fits keeps its rate, and the videos made
/// at it. (M6.1703: as multiplexing was counted then, [`packs_and_navs`], so that the rates it gave stay as they were;
/// [`within_estimate`] looks at them as the estimate counts the disc now.)
fn beside_empty_packs(
    project: &Project,
    probe: &dyn Fn(&Path) -> Result<f64, DvdError>,
    extras: Extras,
    (scan, capacity_bits, video_bitrate): (&Scan, u64, u32),
) -> Result<u32, DvdError> {
    if project.settings.kind != DiscKind::Dvd || scan.empty_bits <= 0.0 {
        return Ok(video_bitrate);
    }
    let capacity = project.settings.capacity.bytes();
    let seconds = played_seconds(project, probe);
    // (Bits.)
    let sound = scan.passthrough_bits as f64 + scan.audio_bits;
    let full = sound + scan.empty_bits + scan.transcode_seconds * f64::from(video_bitrate);
    // `as` saturates; bytes of a disc.
    let full = (full / 8.0) as u64;
    // (M6.1616: and what was taken off for a disc that came out too large, as if the disc held that less.)
    // (M6.1694: and what the file system and the .IFO files take more than 0.2 % of the disc, on a disc of a few MB.)
    let file_system = image_room::image_bytes(project, probe);
    let share = capacity / 500;
    let disc = [packs_and_navs(full, seconds), extras.menu_bytes]
        .into_iter()
        .chain([extras.subtitle_bytes, rom_bytes(project)?, extras.fit_bytes])
        .chain([file_system.saturating_sub(share)])
        .fold(full, u64::saturating_add);
    if disc <= capacity {
        return Ok(video_bitrate);
    }
    // All the disc but the menus, the subtitles and the ROM content in their steps, and 0.2 % for the .IFO files and the
    // file system (M6.1694: or what they take, where that is more); less the NAV packs, in full packs.
    let room = capacity_bits as f64 + capacity as f64 * 8.0 * RESERVE
        - share.max(file_system) as f64 * 8.0;
    let streams = (room - packs_and_navs(0, seconds) as f64 * 8.0) / (1.0 + 32.0 / 2016.0);
    let video = (streams - sound - scan.empty_bits) / scan.transcode_seconds;
    // `as` saturates; no more than the rate. (Where even the lowest is too much, the Project Check says how much.)
    Ok(video_bitrate.min(video.max(LOWEST_FITTED) as u32))
}

/// Allocate the remaining bitrate to video after passthrough and audio.
fn allocate_video_bitrate(
    capacity_bits: u64,
    scan: &Scan,
    max_bitrate: u32,
) -> Result<u32, DvdError> {
    if !scan.transcode_seconds.is_finite() || scan.transcode_seconds <= 0.0 {
        return Err(DvdError::Invalid("transcode duration overflow".to_string()));
    }
    if !scan.audio_bits.is_finite() {
        return Err(DvdError::Invalid("audio bitrate overflow".to_string()));
    }

    let video_bitrate = fitted_bitrate(capacity_bits, scan)?;

    if !video_bitrate.is_finite() || video_bitrate < LOWEST_FITTED {
        // M6.1712: what is left for the video, never below nothing (the sound may take more than the disc leaves the titles:
        // it said a rate below 0), and the least that is needed, as the HD titles say it. (`as` saturates, and takes what
        // is no number as 0.)
        let left = (video_bitrate / 1_000.0).round() as u64;
        return Err(DvdError::Invalid(format!(
            "the timelines are too long for the disc capacity ({:.0} s at {left} kbit/s; at least {} kbit/s is needed)",
            scan.transcode_seconds,
            LOWEST_FITTED as u64 / 1_000
        )));
    }

    let capped = video_bitrate.min(f64::from(max_bitrate));

    if capped >= 8_000_000.0 {
        return Ok(8_000_000);
    }

    u32::try_from(capped as u64)
        .map_err(|_| DvdError::Invalid("video bitrate overflow".to_string()))
}

/// The video rate (bits a second) the titles of `scan` that are encoded take of `capacity_bits`, beside the rest of
/// `scan`, before any cap.
fn fitted_bitrate(capacity_bits: u64, scan: &Scan) -> Result<f64, DvdError> {
    let remaining_bits = capacity_bits
        .checked_sub(scan.passthrough_bits)
        .ok_or_else(|| DvdError::Invalid("passthrough media exceeds disc capacity".to_string()))?;
    let total_bits_per_second = remaining_bits as f64 / scan.transcode_seconds;
    let average_audio_bitrate = scan.audio_bits / scan.transcode_seconds;
    Ok(total_bits_per_second - average_audio_bitrate)
}

/// [`scan_project`] with (M6.1321) the HD titles of an SD Blu-ray in MPEG-2 ([`hd_budget::hd_on_sd_part`]): their sound
/// and the video they keep as it is beside the rest, and the video they encode as seconds of the SD titles' weighed for
/// HD ([`hd_budget::hd_on_sd_weight`]), so one budget shares the disc between both.
fn scan_with_hd_on_sd(
    project: &Project,
    probe: &dyn Fn(&Path) -> Result<f64, DvdError>,
) -> Result<Scan, DvdError> {
    let mut scan = scan_project(project, probe)?;
    if let Some(part) = hd_budget::hd_on_sd_part(project, probe)? {
        scan.transcode_seconds += part.encoded * hd_budget::hd_on_sd_weight(part.mpeg2);
        // `as` saturates; bits of a disc.
        scan.passthrough_bits = scan.passthrough_bits.saturating_add(part.kept_bits as u64);
        scan.audio_bits += part.sound_bits;
        scan.transcode_count += part.count;
        let kept = |path: &Path| hd_budget::kept_bytes(project, path);
        let encoded = fit::hd_sources(project, &kept, &|timeline| {
            crate::hd_on_sd(project, timeline)
        });
        scan.sources = fnv1a64(&encoded.to_le_bytes(), scan.sources);
    }
    Ok(scan)
}

/// M6.1321: the rate (bits a second) a second of an SD Blu-ray's MPEG-2 titles has, with its HD titles weighed in
/// ([`scan_with_hd_on_sd`]), before the SD titles' cap: the HD titles' budget weighs it for HD.
pub(super) fn hd_on_sd_fit(
    project: &Project,
    probe: &dyn Fn(&Path) -> Result<f64, DvdError>,
) -> Result<f64, DvdError> {
    let extras = Extras::of(project, probe);
    let room = sd_room_bits(project, probe, extras)?;
    let scan = scan_with_hd_on_sd(project, probe)?;
    if !scan.transcode_seconds.is_finite() || scan.transcode_seconds <= 0.0 {
        return Err(DvdError::Invalid("transcode duration overflow".to_string()));
    }
    // M6.1616: less what was taken off for a disc that came out too large, as the SD titles' budget.
    let (capacity_bits, _) = fitted_room(project, probe, (room, extras), &scan)?;
    fitted_bitrate(capacity_bits, &scan)
}

/// Add a byte size converted to bits with checked arithmetic.
fn add_bits(total: u64, bytes: u64) -> Result<u64, DvdError> {
    let bits = bytes
        .checked_mul(8)
        .ok_or_else(|| DvdError::Invalid("asset size overflow".to_string()))?;

    total
        .checked_add(bits)
        .ok_or_else(|| DvdError::Invalid("passthrough size overflow".to_string()))
}

/// The video of a timeline with more than one clip: the clips' elementary streams one after another, as one file
/// in the cache (a clip's sequence end code is left out, so the stream runs on into the next clip). Every clip
/// must be an MPEG-2 elementary stream of the disc's standard that is used as it is. M6.1036: as `budget` says, with the
/// pictures where they meet made small enough to be sent in time ([`joins`]).
///
/// # Errors
///
/// [`DvdError::Unsupported`] when a clip would need a transcode.
fn joined_clips(
    project: &Project,
    timeline: &Timeline,
    cache_dir: &Path,
    budget: &Budget,
    progress: &mut dyn FnMut(&str, f32),
) -> Result<PathBuf, DvdError> {
    let mut seed = fnv1a64(b"joined clips", FNV_OFFSET);
    let mut clips = Vec::new();
    let mut joined_size: Option<(u16, bool)> = None;
    let in_gaps = marks_in_gaps(project, timeline);
    // The clips that are part of the file with the one before them.
    let mut taken = 0;
    for (index, video) in timeline.videos().into_iter().enumerate() {
        if index < taken {
            continue;
        }
        let source = asset_path(project, video)?;
        let source: &Path = &source;
        let mut trim = timeline.video_trim(index);
        // M6.990: clips used as they are that are one part of their file are cut out of it as one: the GOP the cut is at,
        // an open one, stays as it is (it was closed, the I picture shown in place of those before it).
        if passes_through(project, source) {
            let (count, all) = timeline.video_stretch(index);
            trim = all;
            taken = index.saturating_add(count);
        }
        // The frames a clip of film with pulldown plays on the timeline (M6.811), and whether its trim counts pictures.
        let mut film_frames = None;
        let mut count = Count::Frames;
        let mut made = None;
        // A clip that needs a transcode is transcoded on its own (as a timeline of that one video would be), and
        // its result is joined. Its whole file is transcoded, with closed GOPs starting on the trim's frames
        // ([`asset_gop_starts`]), and the trim is cut out of it as out of a stream used as it is (M6.409).
        let path: PathBuf = if passes_through(project, source) {
            let path = passthrough_video(source, project.settings.standard, cache_dir)?;
            let path = gops_anew(
                project,
                timeline,
                (source, path),
                budget,
                cache_dir,
                progress,
            )?;
            // M6.812: the film of a stream used as it is (a film DVD's VOB) too.
            if let Some(frames) = pulldown_frames(&path)? {
                let end = trim.end.map_or(frames, |end| u64::from(end).min(frames));
                film_frames = Some(end.saturating_sub(u64::from(trim.start)));
            }
            path
        } else {
            // The clip alone, without the timeline's gaps (M6.409: kept, they made it a joined timeline again, which
            // came back here until the stack ran out).
            let mut one = timeline.clone();
            one.video = video;
            one.more_video.clear();
            one.video_trims.clear();
            one.video_gaps.clear();
            // The trim in the transcode's pictures (a film transcode's are 23.976 a second).
            if film_of(project, source) {
                film_frames = clip_frames(project, source, trim);
                trim = film_trim(trim);
                count = Count::Pictures;
            }
            if budget.mended {
                let budget = timeline_budget(project, &one, budget);
                let form = (
                    one.wide(&project.settings),
                    asset_gop_starts(project, source),
                );
                made = Some(joins::Made {
                    input: source.to_path_buf(),
                    options: title_options(project, source, &budget, form),
                    first: u64::from(trim.start),
                });
            }
            // M6.1183: its video only. The audio tracks are the title's, made beside its video: made here too, two
            // threads wrote the same cut of sound at once, and a build could end with "access denied".
            let video = prepare_title_video(project, &one, cache_dir, budget, progress)?;
            in_title_shape(project, &one, video, cache_dir)?.video_path
        };
        let metadata = fs::metadata(&path).map_err(|err| crate::io_error(&path, err))?;
        let (secs, nanos) = modified_time(&metadata)?;
        seed = fnv1a64(absolute_path_string(&path).as_bytes(), seed);
        seed = fnv1a64(metadata.len().to_string().as_bytes(), seed);
        seed = fnv1a64(secs.to_string().as_bytes(), seed);
        seed = fnv1a64(nanos.to_string().as_bytes(), seed);
        seed = fnv1a64(
            format!("trim:{}:{:?}", trim.start, trim.end).as_bytes(),
            seed,
        );
        // M6.780: an open GOP that starts a trimmed clip is closed.
        if trim.start > 0 {
            seed = fnv1a64(b"closed", seed);
        }
        // M6.811: the pulldown of a film clip is its own here (the keys of the others stay as they were).
        if let Some(frames) = film_frames {
            seed = fnv1a64(format!("film:{frames}").as_bytes(), seed);
            // M6.1405: and starts on the field the pieces before it end on, ending on the one the next starts on.
            seed = fnv1a64(b"paced in turn", seed);
            // M6.1217: converted film is shown three fields and two in turn from the clip's first picture on.
            if count == Count::Pictures {
                seed = fnv1a64(b"film as shown", seed);
            }
        }
        // The clips of one title share a picture size and coding (a title has one: MPEG-1 video is joined only to
        // MPEG-1, M6.350); a gap's black is made at full size.
        let (width, mpeg1) = joined_shape(project, source);
        let first_size = *joined_size.get_or_insert((width, mpeg1));
        if first_size != (width, mpeg1) || (timeline.has_video_gaps() && width != 720) {
            return Err(DvdError::Unsupported(format!(
                "timeline \"{}\": its video clips must have the same picture width and coding (MPEG-1 or \
                 MPEG-2; 720 wide when there are gaps between them)",
                timeline.name
            )));
        }
        let gap = timeline.video_gap(index);
        check_gap_length(project, timeline, gap)?;
        if gap > 0 {
            seed = fnv1a64(
                format!("gap:{gap}:{}", timeline.wide(&project.settings)).as_bytes(),
                seed,
            );
            // M6.837: the chapters in it (the keys of the others stay as they were).
            for mark in in_gaps.get(index).into_iter().flatten() {
                seed = fnv1a64(format!("mark:{mark}").as_bytes(), seed);
            }
        }
        clips.push((path, (trim, count), (index, gap), (film_frames, made)));
    }
    let mended = budget.mended.then(|| joins::Beside {
        sound: sound_beside(project, timeline).packed,
        subtitles: subtitle_packs(timeline),
    });
    if let Some(joins::Beside { sound, subtitles }) = mended {
        let mark = format!("mended beside {sound} and {subtitles}");
        seed = fnv1a64(mark.as_bytes(), seed);
    }
    seed = fnv1a64(CACHE_VERSION.as_bytes(), seed);
    let joined = crate::cache::file(cache_dir, &format!("{seed:016x}.joined.m2v"));
    // (M6.867: not one made before a clip of the last pictures of its file was closed, which no title starts with.)
    if joined.is_file()
        && disccraft_psmux::es::starts_whole(&read_head(&joined).unwrap_or_default())
    {
        return Ok(joined);
    }
    fs::create_dir_all(cache_dir).map_err(|err| crate::io_error(cache_dir, err))?;
    let part = crate::cache::file(
        cache_dir,
        &format!("{seed:016x}.joined.{}.part", part_tag()),
    );
    let again = crate::cache::file(
        cache_dir,
        &format!("{seed:016x}.joined.{}.part", part_tag()),
    );
    let last = clips.len().saturating_sub(1);
    let written = (|| -> Result<(), DvdError> {
        use std::io::Seek;
        let io = |err: std::io::Error| crate::io_error(&part, err);
        let file = fs::File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(&part)
            .map_err(io)?;
        let mut out = std::io::BufWriter::new(file);
        let mut pieces = Vec::new();
        for (index, (path, trim, (clip, gap), (film_frames, made))) in clips.into_iter().enumerate()
        {
            // The empty stretch in front of the clip plays black.
            let mut from = out.stream_position().map_err(io)?;
            if gap > 0 {
                let chapters = in_gaps.get(clip).map_or(&[][..], Vec::as_slice);
                black_video(
                    (gap, chapters),
                    project.settings.standard,
                    timeline.wide(&project.settings),
                    (&part, &mut out),
                )?;
                let start = std::mem::replace(&mut from, out.stream_position().map_err(io)?);
                pieces.push(joins::Piece {
                    bytes: start..from,
                    made: None,
                    film: None,
                });
            }
            write_clip(&path, trim, index == last, &mut out)?;
            let share = match trim.1 {
                Count::Frames => crate::film_pace::Share::AsTheyDo,
                Count::Pictures => crate::film_pace::Share::AsFilm,
            };
            pieces.push(joins::Piece {
                bytes: from..out.stream_position().map_err(io)?,
                made,
                film: film_frames.map(|frames| (frames, share)),
            });
        }
        let mut file = out
            .into_inner()
            .map_err(|error| crate::io_error(&part, error.into_error()))?;
        pace_film(&mut file, &mut pieces).map_err(io)?;
        if let Some(beside) = mended {
            drop(file);
            let mut done = |fraction: f32| progress(&timeline.name, fraction);
            let room = crate::source::built_input_bytes(project);
            joins::mend(&part, &mut pieces, (beside, room), &again, &mut done)?;
            disccraft_project::finish_file(&again, &part).map_err(io)?;
            let file = fs::File::options().read(true).write(true).open(&part);
            pace_film(&mut file.map_err(io)?, &mut pieces).map_err(io)?;
        }
        Ok(())
    })();
    if let Err(error) = written {
        let _ = fs::remove_file(&part);
        let _ = fs::remove_file(&again);
        return Err(error);
    }
    disccraft_project::finish_file(&part, &joined).map_err(|err| {
        let _ = fs::remove_file(&part);
        crate::io_error(&joined, err)
    })?;
    Ok(joined)
}

/// The picture width and coding (whether MPEG-1) the clip of the file `source` has in a title of several clips
/// ([`joined_clips`]): its own when it goes on the disc as it is, else a converted clip's (720 wide, MPEG-2), as the black
/// of a gap is.
pub(crate) fn joined_shape(project: &Project, source: &Path) -> (u16, bool) {
    if passes_through(project, source) {
        let standard = project.settings.standard;
        let size = dvd_picture_size(source, standard)
            .or_else(|| container_video(source, standard)?.size)
            .unwrap_or((720, 0));
        (size.0, is_mpeg1_video(source))
    } else {
        (720, false)
    }
}

/// Has the film among `pieces` of the joined video `file` shown for as long as its clips are ([`crate::film_pace`]). One
/// that is not stays as it was converted, whole.
fn pace_film(file: &mut fs::File, pieces: &mut [joins::Piece]) -> std::io::Result<()> {
    let stretches: Vec<crate::film_pace::Stretch> = pieces
        .iter()
        .map(|piece| crate::film_pace::Stretch {
            bytes: (piece.bytes.start, piece.bytes.end),
            film: piece.film,
        })
        .collect();
    let paced = crate::film_pace::pace_all(file, &stretches)?;
    for (piece, paced) in pieces.iter_mut().zip(paced) {
        if piece.film.is_some() && !paced {
            piece.made = None;
        }
    }
    Ok(())
}

/// What the sound tracks of `timeline` take while they play.
fn sound_beside(project: &Project, timeline: &Timeline) -> SoundRate {
    // (At their own rates, however long they play: those of a title without end.)
    let tracks = timeline.audio.iter();
    let sounds = tracks.filter_map(|track| track_sound(project, track, f64::INFINITY).ok());
    sounds.fold(SoundRate::default(), |sum, sound| SoundRate {
        playing: sum.playing.saturating_add(sound.playing),
        average: sum.average.saturating_add(sound.average),
        packed: sum.packed.saturating_add(sound.packed),
        empty: sum.empty.saturating_add(sound.empty),
        frame: 0,
    })
}

/// The longest that what a title plays may be, in seconds: the longest video that is read
/// (`disccraft_transcode`: "input duration exceeds 10 hours").
const MOST_SECONDS: u32 = 10 * 60 * 60;

/// What a title too long is made so long by (M6.1363). A subtitle or a chapter with a time that is wrong can ask for a
/// hundred hours of black, and a still clip of a damaged project for years of its picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Long {
    /// The black before a video clip.
    Gap,
    /// A still clip.
    Still,
    /// All of it, with its sound, its subtitles and its chapters.
    Title,
}

impl Long {
    /// What is wrong with a timeline of which this would play `frames` of `standard`, to follow its name: more than a title
    /// may have. Project Check says it (M6.1368), and the build refuses it.
    pub(crate) fn problem(self, frames: u32, standard: VideoStandard) -> Option<String> {
        // (A frame of NTSC is 1001 / 30000 of a second.)
        let seconds = match standard {
            VideoStandard::Ntsc => u64::from(frames).saturating_mul(1_001) / 30_000,
            VideoStandard::Pal => u64::from(frames) / 25,
        };
        if seconds < u64::from(MOST_SECONDS) {
            return None;
        }
        let what = match self {
            Self::Gap => "has a gap before a video clip that",
            Self::Still => "has a picture on its video track that",
            Self::Title => "with its sound, subtitles and chapters",
        };
        Some(format!(
            "{what} would last {} hours (a title has {} at most)",
            seconds / 3_600,
            MOST_SECONDS / 3_600
        ))
    }

    /// Refuses `timeline` when this would play `frames` of `standard` in it, too many ([`Self::problem`]).
    fn check(
        self,
        timeline: &Timeline,
        frames: u32,
        standard: VideoStandard,
    ) -> Result<(), DvdError> {
        self.problem(frames, standard).map_or(Ok(()), |problem| {
            let text = format!("timeline \"{}\" {problem}", timeline.name);
            Err(DvdError::Unsupported(text))
        })
    }
}

/// M6.1363: refuses a gap of `gap` frames before a video clip of `timeline` that is longer than a title may be, on a
/// Blu-ray as on a DVD.
///
/// # Errors
///
/// When it is.
pub fn check_gap_length(project: &Project, timeline: &Timeline, gap: u32) -> Result<(), DvdError> {
    Long::Gap.check(timeline, gap, project.settings.standard)
}

/// Writes a black video with `write` to `part`, which becomes `path` in the cache when all of it is there.
fn write_black(
    part: &Path,
    path: &Path,
    write: impl FnOnce(&mut std::io::BufWriter<fs::File>) -> Result<(), DvdError>,
) -> Result<(), DvdError> {
    use std::io::Write;
    let io = |err: std::io::Error| crate::io_error(part, err);
    let written = (|| -> Result<(), DvdError> {
        let mut out = std::io::BufWriter::new(fs::File::create(part).map_err(io)?);
        write(&mut out)?;
        out.flush().map_err(io)
    })();
    if let Err(error) = written {
        let _ = fs::remove_file(part);
        return Err(error);
    }
    disccraft_project::finish_cached(part, path).map_err(|err| crate::io_error(path, err))
}

/// Writes `frames` pictures of black to `out` (the file `path`) as an MPEG-2 elementary stream of the disc's standard
/// (closed GOPs, its own sequence header, no sequence end code): what plays in a gap between video clips. A GOP starts at
/// each of the frames `gop_starts` (a chapter in the gap, whose cell starts there). M6.1363: the pictures of one GOP are
/// encoded and written again for the others, each GOP with its own time code: hours of black take no time and no memory.
/// M6.1647: the GOP is encoded once for each standard and shape ([`black_gop`]), and [`black_bytes`] counts what this
/// writes.
fn black_video(
    (frames, gop_starts): (u32, &[u32]),
    standard: VideoStandard,
    wide: bool,
    (path, out): (&Path, &mut impl std::io::Write),
) -> Result<(), DvdError> {
    let gop = black_gop(standard, wide)?;
    let per_second = match standard {
        VideoStandard::Ntsc => 30_u32,
        VideoStandard::Pal => 25,
    };
    let mut pictures = gop.pictures.clone();
    let gop_size = pictures.len();
    let gop_starts: std::collections::HashSet<u32> = gop_starts.iter().copied().collect();
    // Counted from the last GOP's start, as the encoder counts them on its own.
    let mut in_gop = 0_usize;
    for frame in 0..frames {
        let starts = in_gop == 0 || in_gop >= gop_size || gop_starts.contains(&frame);
        in_gop = if starts { 1 } else { in_gop.saturating_add(1) };
        let Some(picture) = pictures.get_mut(in_gop - 1) else {
            continue;
        };
        if starts {
            check_stop()?;
            let header = black_like::gop_header(frame, per_second);
            if let Some(place) = picture.get_mut(gop.header_at..gop.header_at + header.len()) {
                place.copy_from_slice(&header);
            }
        }
        out.write_all(picture)
            .map_err(|err| crate::io_error(path, err))?;
    }
    Ok(())
}

/// M6.1647: the bytes [`black_video`] writes of `frames` pictures of black with a GOP at each of `gop_starts`: every GOP
/// its pictures' (a GOP header of the same length at each start), a GOP at most every 15 (NTSC) or 12 (PAL) pictures from
/// the last start. 0 when the black cannot be encoded (as the build then stops). What a build makes of a timeline of sound
/// alone, of the black after a video and of a gap between clips was counted for nothing: of a DVD's 60 seconds of sound
/// alone 1.37 MB (NTSC; PAL 1.58 MB), an hour and a half of black (80 minutes of sound) about 110 MB.
pub(crate) fn black_bytes(
    (frames, gop_starts): (u32, &[u32]),
    standard: VideoStandard,
    wide: bool,
    counted: BlackAs,
) -> u64 {
    let Ok(gop) = black_gop(standard, wide) else {
        return 0;
    };
    gop_bytes(&gop.sizes, (frames, gop_starts), counted)
}

/// M6.1647: how black is counted ([`black_bytes`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BlackAs {
    /// The bytes of its file: what the cache keeps, and the stream an SD Blu-ray's transport stream carries
    /// ([`bd_mux_bytes`] counts what that adds).
    File,
    /// What its GOPs take of a DVD's packs, as the bytes of a stream that [`mux_bytes`] counts the packs of: each GOP is a
    /// VOBU, whose last video pack is filled up with padding. A GOP of NTSC's black, 11,440 bytes, takes six packs
    /// (12,288 bytes), PAL's, 12,633 bytes, seven (14,336): a minute of sound alone came out at 84 kB (PAL 192 kB) more
    /// than its streams' packs.
    Packed,
}

/// What a DVD's pack carries of a video stream, bytes: 2048 less its pack header (14) and its PES packet's header (9),
/// and in the first pack of a GOP the picture's times (10). (The fewest packs a GOP can take: [`BlackAs::Packed`].)
const PACK_CARRIES: (u64, u64) = (2048 - 14 - 9 - 10, 2048 - 14 - 9);

/// The bytes of `frames` pictures in GOPs whose pictures are `sizes` bytes, by their place in the GOP, as `counted`: a GOP
/// as long as `sizes` from each start, and one at each of `gop_starts` (0 for none).
pub(super) fn gop_bytes(
    sizes: &[u64],
    (frames, gop_starts): (u32, &[u32]),
    counted: BlackAs,
) -> u64 {
    let as_counted = |bytes: u64| match counted {
        BlackAs::File => bytes,
        BlackAs::Packed if bytes == 0 => 0,
        BlackAs::Packed => {
            let (first, then) = PACK_CARRIES;
            let packs = 1 + bytes.saturating_sub(first).div_ceil(then);
            packs.saturating_mul(2016)
        }
    };
    let size = u32::try_from(sizes.len()).unwrap_or(u32::MAX);
    if size == 0 {
        return 0;
    }
    let whole = as_counted(sizes.iter().sum());
    let mut starts: Vec<u32> = gop_starts
        .iter()
        .copied()
        .filter(|start| *start > 0 && *start < frames)
        .collect();
    starts.sort_unstable();
    starts.dedup();
    let mut bytes = 0_u64;
    let mut from = 0_u32;
    for to in starts.into_iter().chain(std::iter::once(frames)) {
        let length = to.saturating_sub(from);
        let rest = usize::try_from(length % size).unwrap_or(0);
        let part = as_counted(sizes.get(..rest).unwrap_or_default().iter().sum());
        bytes = bytes
            .saturating_add(u64::from(length / size).saturating_mul(whole))
            .saturating_add(part);
        from = to;
    }
    bytes
}

/// M6.1703: the GOPs of `frames` pictures of black with a GOP at each of `gop_starts`, as [`black_video`] writes them (and
/// the black in a clip's shape: [`black_like::black_like_bytes`]): one at most every 15 (NTSC) or 12 (PAL) pictures from
/// the last start. Each is a VOBU of a DVD (or part of one: a VOBU is one GOP or more, M6.914).
pub(super) fn black_gops((frames, gop_starts): (u32, &[u32]), standard: VideoStandard) -> u64 {
    let size = match standard {
        VideoStandard::Ntsc => 15_u32,
        VideoStandard::Pal => 12,
    };
    let mut starts: Vec<u32> = gop_starts
        .iter()
        .copied()
        .filter(|start| *start > 0 && *start < frames)
        .collect();
    starts.sort_unstable();
    starts.dedup();
    let mut gops = 0_u64;
    let mut from = 0_u32;
    for to in starts.into_iter().chain(std::iter::once(frames)) {
        gops = gops.saturating_add(u64::from(to.saturating_sub(from).div_ceil(size)));
        from = to;
    }
    gops
}

/// M6.1647: what the black video at `path` that a build made ([`is_built_black`]) takes of a DVD's packs, as the bytes of a
/// stream ([`BlackAs::Packed`]): each of its GOPs (from its sequence header, or its GOP header when it has none) in whole
/// packs. `None` when it cannot be read.
fn packed_black(path: &Path) -> Option<u64> {
    static KNOWN: Answers<(), u64> = Answers::new();
    KNOWN.of(path, (), || {
        let mut file = std::io::BufReader::new(fs::File::open(path).ok()?);
        let mut gops = Vec::new();
        // Where the GOP being read started, a sequence header not yet followed by a picture, and the zero bytes before.
        let (mut start, mut header, mut zeros) = (0_u64, None, 0_u32);
        let (mut at, mut code_next) = (0_u64, false);
        let mut chunk = vec![0_u8; 1 << 20];
        loop {
            let read = file.read(&mut chunk).ok()?;
            if read == 0 {
                break;
            }
            for byte in chunk.get(..read).unwrap_or_default() {
                if std::mem::take(&mut code_next) {
                    let code_at = at.saturating_sub(3);
                    match byte {
                        0xB3 => header = Some(code_at),
                        0xB8 => {
                            let gop = header.take().unwrap_or(code_at);
                            if gop > start {
                                gops.push(gop - start);
                                start = gop;
                            }
                        }
                        0x00 => header = None,
                        _ => {}
                    }
                }
                match byte {
                    0 => zeros = zeros.saturating_add(1),
                    1 if zeros >= 2 => {
                        code_next = true;
                        zeros = 0;
                    }
                    _ => zeros = 0,
                }
                at = at.saturating_add(1);
            }
        }
        gops.push(at.saturating_sub(start));
        let sizes = gops.into_iter().filter(|bytes| *bytes > 0);
        Some(
            sizes
                .map(|bytes| gop_bytes(&[bytes], (1, &[]), BlackAs::Packed))
                .sum(),
        )
    })
}

/// A GOP of black pictures as [`black_video`] writes it: the pictures by their place in it, their sizes, and where the
/// first one's GOP header is.
struct BlackGop {
    pictures: Vec<Vec<u8>>,
    sizes: Vec<u64>,
    header_at: usize,
}

/// The GOP of black of `standard` and shape `wide` ([`BlackGop`]): encoded once (M6.1647: the estimate counts it, and a
/// build that makes several blacks encoded it for each).
fn black_gop(standard: VideoStandard, wide: bool) -> Result<&'static BlackGop, DvdError> {
    static MADE: [std::sync::OnceLock<Result<BlackGop, String>>; 4] = [
        std::sync::OnceLock::new(),
        std::sync::OnceLock::new(),
        std::sync::OnceLock::new(),
        std::sync::OnceLock::new(),
    ];
    let at = usize::from(standard == VideoStandard::Pal) * 2 + usize::from(wide);
    let made = MADE
        .get(at)
        .ok_or_else(|| DvdError::Invalid("black of no shape".to_string()))?;
    made.get_or_init(|| encode_black_gop(standard, wide))
        .as_ref()
        .map_err(|error| DvdError::Invalid(error.clone()))
}

/// Encodes [`black_gop`].
fn encode_black_gop(standard: VideoStandard, wide: bool) -> Result<BlackGop, String> {
    use disccraft_mpeg2venc::Frame420;
    use disccraft_mpeg2venc::encoder::{Encoder, EncoderConfig};
    let (standard, height, gop_size) = match standard {
        VideoStandard::Ntsc => (disccraft_mpeg2venc::Standard::Ntsc, 480_u16, 15_u16),
        VideoStandard::Pal => (disccraft_mpeg2venc::Standard::Pal, 576, 12),
    };
    let encode = |error: disccraft_mpeg2venc::EncodeError| error.0;
    let mut encoder = Encoder::new(EncoderConfig {
        standard,
        gop_size,
        bitrate: 1_000_000,
        max_bitrate: 8_000_000,
        wide,
        format: disccraft_mpeg2venc::encoder::Format::Sd,
        pulldown: false,
    })
    .map_err(encode)?;
    let (width, luma) = (720_u16, usize::from(height) * 720);
    let black = Frame420 {
        width,
        height,
        y: vec![16; luma],
        cb: vec![128; luma / 4],
        cr: vec![128; luma / 4],
    };
    // The pictures of a GOP, by their place in it, and where the first one's GOP header is.
    let mut pictures = Vec::with_capacity(usize::from(gop_size));
    for place in 0..gop_size {
        pictures.push(
            encoder
                .encode_frame_gop(&black, place == 0)
                .map_err(encode)?,
        );
    }
    let header_at = pictures
        .first()
        .and_then(|first| first.windows(4).position(|code| code == [0, 0, 1, 0xB8]))
        .ok_or_else(|| "black without a GOP header".to_string())?;
    let sizes = (pictures.iter())
        .map(|picture| u64::try_from(picture.len()).unwrap_or(u64::MAX))
        .collect();
    Ok(BlackGop {
        pictures,
        sizes,
        header_at,
    })
}

/// Writes the trimmed part of the MPEG-2 elementary stream at `path` to `out`: the headers before its first GOP
/// (every clip brings its own sequence header), then the GOPs from the trim's start up to its end. A sequence end
/// code is left out unless this is the last clip (it would end the stream there). An open GOP that starts a trimmed
/// clip is closed ([`crate::open_start`], M6.780: its leading B pictures need the GOP before it, which is gone, and a
/// title cannot start with one: the build stopped), or marked as a broken link when it cannot be.
fn write_clip(
    path: &Path,
    (trim, count): (disccraft_project::ClipTrim, Count),
    is_last: bool,
    out: &mut impl std::io::Write,
) -> Result<(), DvdError> {
    use std::io::{Seek, SeekFrom};
    let io = |err: std::io::Error| crate::io_error(path, err);
    let mut input = fs::File::open(path).map_err(io)?;
    let mut length = input.metadata().map_err(io)?.len();
    if length >= 4 {
        let mut tail = [0_u8; 4];
        let _ = input.seek(SeekFrom::End(-4)).map_err(io)?;
        input.read_exact(&mut tail).map_err(io)?;
        let ends = tail == [0, 0, 1, 0xB7];
        // The end code goes when another clip follows, or when the clip's end is trimmed off.
        if ends && (!is_last || trim.end.is_some()) {
            length = length.saturating_sub(4);
        }
    }
    let _ = input.seek(SeekFrom::Start(0)).map_err(io)?;
    if trim == disccraft_project::ClipTrim::default() {
        let _ = std::io::copy(&mut input.take(length), out).map_err(io)?;
        return Ok(());
    }

    let stream = stream_gops(path)?;
    let gops = &stream.gops;
    let place = |gop: &Gop| match count {
        Count::Frames => gop.frames,
        Count::Pictures => gop.pictures,
    };
    // The GOP that starts on the frame; of film used as it is, the nearest one (M6.812: the trims of a project made
    // when it was counted by its pictures are on other frames).
    let film = count == Count::Frames && stream.has_pulldown();
    let gop_at = |frame: u32| {
        let frame = u64::from(frame);
        gops.iter().find(|gop| place(gop) == frame).or_else(|| {
            gops.iter()
                .min_by_key(|gop| place(gop).abs_diff(frame))
                .filter(|_| film)
        })
    };
    let offset_of = |frame: u32| gop_at(frame).map(|gop| gop.offset);
    // Where the clip stops: in front of the headers of the GOP that starts on the end frame.
    let end_of = |frame: u32| {
        gop_at(frame)
            .filter(|gop| {
                // (Nearer to the stream's end than to a GOP.)
                let frame = u64::from(frame);
                place(gop).abs_diff(frame) <= stream.frames.abs_diff(frame)
            })
            .map(|gop| gop.headers)
    };
    let invalid = || {
        DvdError::Invalid(format!(
            "{}: the clip's trim is not on a GOP start",
            path.display()
        ))
    };
    let first = gops.first().map(|gop| gop.offset).ok_or_else(invalid)?;
    let from = offset_of(trim.start).ok_or_else(invalid)?;
    let to = match trim.end {
        Some(end) => end_of(end).unwrap_or(length).min(length),
        None => length,
    };
    if to <= from {
        return Err(invalid());
    }
    // The headers before the first GOP.
    let mut start = Vec::new();
    let _ = (&mut input)
        .take(first)
        .read_to_end(&mut start)
        .map_err(io)?;
    let headers = start.len();
    let _ = input.seek(SeekFrom::Start(from)).map_err(io)?;
    if trim.start > 0 {
        let length = to.saturating_sub(from);
        let read = length.min(crate::open_start::START_BYTES);
        let _ = (&mut input)
            .take(read)
            .read_to_end(&mut start)
            .map_err(io)?;
        if let Some(made) = crate::open_start::closed(&start, read == length)
            && let Some(rest) = start.get(made.len()..)
        {
            out.write_all(&made).map_err(io)?;
            out.write_all(rest).map_err(io)?;
            let _ = std::io::copy(&mut input.take(length.saturating_sub(read)), out).map_err(io)?;
            return Ok(());
        }
        start.truncate(headers);
        let _ = input.seek(SeekFrom::Start(from)).map_err(io)?;
    }
    out.write_all(&start).map_err(io)?;
    let mut head = [0_u8; 8];
    let head_len = usize::try_from(to.saturating_sub(from).min(8)).unwrap_or(8);
    let head = head.get_mut(..head_len).ok_or_else(invalid)?;
    input.read_exact(head).map_err(io)?;
    // Group header: start code, 25 bits of time code, closed_gop, broken_link.
    if trim.start > 0
        && let Some(flags) = head.get_mut(7)
        && *flags & 0x40 == 0
    {
        *flags |= 0x20;
    }
    out.write_all(head).map_err(io)?;
    let rest = to
        .saturating_sub(from)
        .saturating_sub(u64::try_from(head_len).unwrap_or(8));
    let _ = std::io::copy(&mut input.take(rest), out).map_err(io)?;
    Ok(())
}

/// What the frames of a clip's trim count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Count {
    /// The frames the pictures are shown for, which the timeline counts.
    Frames,
    /// The pictures of a film transcode ([`film_trim`]).
    Pictures,
}

/// A GOP of an MPEG-2 video elementary stream.
#[derive(Debug, PartialEq, Eq)]
struct Gop {
    /// The byte offset of its group start code.
    offset: u64,
    /// The pictures before it, and the frames they are shown for (the frame the GOP starts on, in display order).
    pictures: u64,
    frames: u64,
    /// Where its own headers begin: the sequence header in front of the group start code when there is one, else the
    /// group start code.
    headers: u64,
}

/// The GOPs of an MPEG-2 video elementary stream, its pictures and the frames they are shown for.
#[derive(Debug, Default, PartialEq, Eq)]
struct StreamGops {
    gops: Vec<Gop>,
    pictures: u64,
    frames: u64,
}

impl StreamGops {
    /// Whether pictures are shown for longer than a frame (film with soft pulldown).
    fn has_pulldown(&self) -> bool {
        self.frames > self.pictures
    }
}

/// The frames the pictures of the MPEG-2 video elementary stream `path` are shown for, when there are fewer pictures than
/// that (film with soft pulldown); `None` for other streams. Remembered on disk while the file stays as it is.
fn pulldown_frames(path: &Path) -> Result<Option<u64>, DvdError> {
    const BLOB: &str = "pulldown1";
    let known = disccraft_transcode::cached_blob(BLOB, path)
        .and_then(|bytes| Some(u64::from_le_bytes(bytes.try_into().ok()?)));
    let frames = match known {
        Some(frames) => frames,
        None => {
            let stream = stream_gops(path)?;
            let frames = if stream.has_pulldown() {
                stream.frames
            } else {
                0
            };
            disccraft_transcode::store_blob(BLOB, path, &frames.to_le_bytes());
            frames
        }
    };
    Ok((frames > 0).then_some(frames))
}

/// Whether a title can start with the GOP at `offset` of the MPEG-2 video elementary stream at `path`, whose first GOP is
/// at `first`: a closed one, or an open one that [`write_clip`] closes.
pub(crate) fn starts_a_title(path: &Path, first: u64, offset: u64) -> Option<bool> {
    use std::io::{Seek, SeekFrom};
    let mut file = fs::File::open(path).ok()?;
    let mut start = Vec::new();
    let _ = (&mut file).take(first).read_to_end(&mut start).ok()?;
    let _ = file.seek(SeekFrom::Start(offset)).ok()?;
    let length = crate::open_start::START_BYTES;
    let read = (&mut file).take(length).read_to_end(&mut start).ok()?;
    let whole = u64::try_from(read).is_ok_and(|read| read < length);
    Some(
        crate::open_start::closed(&start, whole).is_some()
            || disccraft_psmux::es::starts_whole(&start),
    )
}

/// The GOPs of the MPEG-2 video elementary stream at `path`.
fn stream_gops(path: &Path) -> Result<StreamGops, DvdError> {
    let io = |err: std::io::Error| crate::io_error(path, err);
    let mut input = fs::File::open(path).map_err(io)?;
    let mut reader = GopReader::default();
    let mut buffer = vec![0_u8; 1 << 20];
    loop {
        match input.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => reader.read(buffer.get(..read).unwrap_or_default()),
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => return Err(io(error)),
        }
    }
    Ok(StreamGops {
        frames: reader.counter.frames(),
        gops: reader.gops,
        pictures: reader.pictures,
    })
}

/// Finds the GOPs of an MPEG-2 video stream as its bytes come.
#[derive(Default)]
struct GopReader {
    gops: Vec<Gop>,
    pictures: u64,
    counter: disccraft_psmux::es::FrameCounter,
    /// The sequence header seen since the last picture began.
    header: Option<u64>,
    position: u64,
}

impl GopReader {
    fn read(&mut self, bytes: &[u8]) {
        let mut rest = bytes;
        while let Some((&byte, after)) = rest.split_first() {
            // M6.1448: the bytes between the start codes at once.
            let quiet = self.counter.quiet(rest);
            if let Some((passed, left)) = rest.split_at_checked(quiet).filter(|_| quiet > 0) {
                self.counter.pass(passed);
                let passed = u64::try_from(passed.len()).unwrap_or(u64::MAX);
                self.position = self.position.saturating_add(passed);
                rest = left;
                continue;
            }
            rest = after;
            match self.counter.feed(byte) {
                Some(0x00) => {
                    self.pictures = self.pictures.saturating_add(1);
                    self.header = None;
                }
                Some(0xB3) => {
                    self.header = self.header.or(Some(self.position.saturating_sub(3)));
                }
                // The start code began three bytes back.
                Some(0xB8) => {
                    let start = self.position.saturating_sub(3);
                    self.gops.push(Gop {
                        offset: start,
                        pictures: self.pictures,
                        frames: self.counter.frames(),
                        headers: self.header.take().unwrap_or(start),
                    });
                }
                _ => {}
            }
            self.position = self.position.saturating_add(1);
        }
    }
}

/// Return the file size in bytes.
fn file_size(path: &Path) -> Result<u64, DvdError> {
    fs::metadata(path)
        .map(|metadata| metadata.len())
        .map_err(|err| crate::io_error(path, err))
}

/// Borrow the filesystem path for an asset id.
fn asset_path(project: &Project, id: AssetId) -> Result<std::borrow::Cow<'_, Path>, DvdError> {
    project
        .assets
        .get(&id)
        .map(disccraft_project::Asset::media_file)
        .ok_or_else(|| DvdError::Invalid("referenced asset does not exist".to_string()))
}

/// Only an unedited standalone FLAC audio track can use the native LPCM path.
fn blu_ray_flac(
    project: &Project,
    track: &disccraft_project::AudioTrack,
    path: &Path,
) -> Option<BluRayFlac> {
    (project.settings.kind == DiscKind::BluRay
        && track.stream == 0
        && track.is_whole()
        && track.more.is_empty())
    .then(|| BluRayFlac::probe(path))
    .flatten()
}

/// [`blu_ray_flac`], or why a FLAC file of `track` would be made Dolby Digital on a Blu-ray that is to have FLAC as LPCM only
/// (M6.1089, GitHub PR #138): the same answer for Project Check and the build. Every clip counts: a track that starts with a
/// WAV and goes on with a FLAC is converted whole.
pub(crate) fn checked_flac(
    project: &Project,
    track: &disccraft_project::AudioTrack,
    path: &Path,
) -> Result<Option<BluRayFlac>, String> {
    let settings = &project.settings;
    let candidate = blu_ray_flac(project, track, path);
    if candidate.is_some() || settings.kind != DiscKind::BluRay || !settings.bd_require_flac_lpcm {
        return Ok(candidate);
    }
    let clips = track.clips();
    let mut assets = clips
        .iter()
        .filter_map(|(_, clip)| project.assets.get(&clip.asset));
    let flac = assets.find(|asset| {
        let media = asset.media_file();
        // (One that is not there, or cannot be read, has an error of its own.)
        disccraft_transcode::is_flac(&media) && sound_problem(&media, settings.kind).is_none()
    });
    let Some(flac) = flac else {
        return Ok(None);
    };
    let takes = if track.stream == 0 && track.is_whole() && track.more.is_empty() {
        FLAC_FORMATS
    } else {
        FLAC_WHOLE
    };
    Err(format!(
        "\"{}\" would be converted to Dolby Digital, and Require LPCM for FLAC is on: {takes}",
        flac.name
    ))
}

/// The FLAC files a Blu-ray's LPCM takes.
const FLAC_FORMATS: &str =
    "Blu-ray LPCM takes FLAC of 16 or 24 bits at 48, 96 or 192 kHz, in a speaker layout it has";
/// How a timeline has to use them.
const FLAC_WHOLE: &str =
    "Blu-ray LPCM takes a FLAC file used whole, not cut, moved or joined to another clip";

fn flac_to_cache(
    input: &Path,
    cache_dir: &Path,
    flac: BluRayFlac,
    require_lpcm: bool,
) -> Result<Option<PathBuf>, DvdError> {
    fs::create_dir_all(cache_dir).map_err(|error| crate::io_error(cache_dir, error))?;
    let key = audio_cache_key(input)?;
    let output = crate::cache::file(cache_dir, &format!("{key}.flac-lpcm.wav"));
    // M6.1188: made once, however many titles want it at the same time.
    let lock = crate::cache::making(&output);
    let _alone = crate::cache::alone(&lock);
    if output.is_file() {
        return Ok(Some(output));
    }
    let partial = crate::cache::file(cache_dir, &format!("{key}.flac-lpcm.{}.part", part_tag()));
    if let Err(error) = flac.write_wav(input, &partial) {
        let _ = fs::remove_file(&partial);
        return match error {
            // The existing converter can recover the usable frames of some damaged FLACs.
            disccraft_transcode::TranscodeError::Decode(_) if !require_lpcm => Ok(None),
            disccraft_transcode::TranscodeError::Decode(reason) => {
                Err(DvdError::Unsupported(format!(
                    "{}: Require LPCM for FLAC stopped Dolby Digital fallback after a decode error: {reason}. Check the source or clear Require LPCM for FLAC to allow conversion.",
                    input.display()
                )))
            }
            error => Err(DvdError::Unsupported(format!(
                "FLAC to LPCM {}: {error}",
                input.display()
            ))),
        };
    }
    disccraft_project::finish_cached(&partial, &output)
        .map_err(|error| crate::io_error(&output, error))?;
    Ok(Some(output))
}

/// Prepare explicit audio tracks, transcoding unsupported formats into cache.
fn prepare_audio_tracks(
    project: &Project,
    timeline: &Timeline,
    cache_dir: &Path,
) -> Result<Vec<PreparedAudio>, DvdError> {
    let mut out = Vec::with_capacity(timeline.audio.len());

    for track in &timeline.audio {
        let asset = project
            .assets
            .get(&track.asset)
            .ok_or_else(|| DvdError::Invalid("referenced asset does not exist".to_string()))?;
        let media = asset.media_file();
        let path: &Path = &media;

        // M6.1040: DTS goes on the disc as it is, whatever file it is in and however it is cut.
        match crate::dts_track::of_track(project, track) {
            DtsTrack::None => {}
            DtsTrack::All(_) => {
                out.push(crate::dts_track::prepared(project, track, cache_dir)?);
                continue;
            }
            DtsTrack::Part => {
                return Err(DvdError::Unsupported(format!(
                    "{}: DTS sound cannot be on one track with other sound (it goes on the disc as it is)",
                    path.display()
                )));
            }
        }
        // M6.1107: so does the Dolby Digital inside an MKV, an MP4 or a QuickTime file.
        if let Some(sound) = crate::ac3_track::prepared(project, track, cache_dir)? {
            out.push(sound);
            continue;
        }
        if let Some(flac) = checked_flac(project, track, path).map_err(DvdError::Unsupported)?
            && let Some(wav) =
                flac_to_cache(path, cache_dir, flac, project.settings.bd_require_flac_lpcm)?
        {
            out.push(PreparedAudio::Wav(wav));
            continue;
        }

        // Another sound stream of the file than its first (M6.418): decoded from that stream, cut, and made Dolby
        // Digital (or PCM, as its asset asks), whatever the file's first stream could go on the disc as.
        if track.stream > 0 && track.more.is_empty() {
            out.push(other_stream(project, track, path, cache_dir)?);
            continue;
        }
        // Several clips on the track (M6.269): each is decoded and cut, and they are written one after the
        // other with silence between, as one Dolby Digital stream.
        if !track.more.is_empty() {
            // Clips that are all Dolby Digital of one form are joined by their frames, not decoded (M6.309).
            if track.stream == 0
                && let Some(ac3) = ac3_clip_sequence(project, track, cache_dir)?
            {
                out.push(ac3);
                continue;
            }
            let wav = audio_clip_sequence(project, track, cache_dir)?;
            // Clips that are all PCM stay PCM, joined (M6.308).
            out.push(if all_wav(project, track) && wav_is_disc_lpcm(&wav) {
                PreparedAudio::Wav(wav)
            } else {
                converted_sound(project, track.asset, wav)?
            });
            continue;
        }

        let kind = track_kind(project, path);
        // MPEG-1 Layer II is a PAL DVD's own audio: the file goes on the disc as it is.
        if track.is_whole() && dvd_mp2(path, project).is_some() {
            out.push(PreparedAudio::Mp2(path.to_path_buf()));
            continue;
        }
        // A clip moved along its track starts with silence, and a trimmed one (M6.254) is a part of its file:
        // the sound is decoded, cut, the silence put in front, and the whole made Dolby Digital (whatever it was:
        // a stream used as it is cannot start late by minutes).
        if !track.is_whole() {
            let key = decoded_sound_key(path)?;
            let TrackPart { samples, part } = TrackPart::of(track, project.settings.standard);
            let part_key_of = |key: &str| TrackPart::key(track, key);
            let delayed = match kind {
                // Dolby Digital stays as it is: its frames of the part, and silent frames of its own form in
                // front.
                AudioKind::Ac3 => {
                    ac3_clip_sequence(project, track, cache_dir)?.ok_or_else(|| {
                        DvdError::Unsupported(format!("{}: not an AC-3 stream", path.display()))
                    })?
                }
                // (DTS a disc carries is cut above.)
                AudioKind::Dts => {
                    let problem = sound_problem(path, project.settings.kind);
                    return Err(DvdError::Unsupported(format!(
                        "{}: {}",
                        path.display(),
                        problem.unwrap_or_else(|| "its DTS cannot be cut".to_string())
                    )));
                }
                AudioKind::Wav | AudioKind::Transcode => {
                    let decoded = decoded_sound(project, track.asset, cache_dir, (key, 0))?;
                    let (mut wav, key) = beside_the_pictures(project, path, cache_dir, decoded)?;
                    let part_key = part_key_of(&key);
                    wav = match (track.is_trimmed(), track.start > 0) {
                        (true, true) => {
                            delayed_part_wav(&wav, cache_dir, &part_key, part, samples)?
                        }
                        (true, false) => trimmed_wav(&wav, cache_dir, &key, part.0, part.1)?,
                        (false, true) => delayed_wav(&wav, cache_dir, &part_key, samples)?,
                        (false, false) => wav,
                    };
                    // A WAV stays PCM, cut and with its silence in front (M6.308); other sound is made Dolby
                    // Digital (or PCM, as its asset asks).
                    if kind == AudioKind::Wav && wav_is_disc_lpcm(&wav) {
                        PreparedAudio::Wav(wav)
                    } else {
                        converted_sound(project, track.asset, wav)?
                    }
                }
            };
            out.push(delayed);
            continue;
        }
        let prepared = match kind {
            // M6.1780: with its damaged places silent.
            AudioKind::Ac3 => PreparedAudio::Ac3(crate::mended_ac3::mended(path, cache_dir)?),
            AudioKind::Dts => PreparedAudio::Dts(path.to_path_buf()),
            AudioKind::Wav => PreparedAudio::Wav(path.to_path_buf()),
            AudioKind::Transcode => match container_ac3(project, path) {
                // The AC-3 of a program or transport stream, as it is, when a DVD can carry it.
                Some(sound) => PreparedAudio::DelayedAc3 {
                    path: ac3_to_cache(project, path, cache_dir)?,
                    delay: sound.delay,
                },
                // The AC-3 sound of a program stream read by the muxer's own demuxer (M6.783: not one the index knows,
                // which cannot go on as it is: it has gaps, or starts late).
                None if is_program_stream_file(path)
                    && !crate::demux::starts_with_ac3(path)
                    && let (_, Some(sound)) = demuxed_streams(path, cache_dir)? =>
                {
                    PreparedAudio::Ac3(sound)
                }
                None => {
                    let key = decoded_sound_key(path)?;
                    let decoded = decoded_sound(project, track.asset, cache_dir, (key, 0))?;
                    let (wav, _) = beside_the_pictures(project, path, cache_dir, decoded)?;
                    converted_sound(project, track.asset, wav)?
                }
            },
        };

        out.push(prepared);
    }

    Ok(out)
}

/// What the one clip of a track of the file `path` is, as [`prepare_audio_tracks`] makes it (M6.1530: and the room a build
/// asks for counts it). A Blu-ray's LPCM takes more than two channels on the speakers of a channel assignment (M6.347): a
/// WAV of others is converted like other sound files.
fn track_kind(project: &Project, path: &Path) -> AudioKind {
    match audio_kind(path, project.settings.kind) {
        // A disc also carries 24-bit and 96 kHz PCM (a Blu-ray 192 kHz) as LPCM, as it is.
        AudioKind::Transcode if wav_is_fine_lpcm(path, project.settings.kind).is_some() => {
            AudioKind::Wav
        }
        AudioKind::Wav
            if project.settings.kind != DiscKind::Dvd
                && !wav_format_of(path)
                    .is_some_and(|(_, channels, _, _, mask)| bd_layout(channels, mask)) =>
        {
            AudioKind::Transcode
        }
        kind => kind,
    }
}

/// The part of its file that a one-clip track moved along it or trimmed plays (M6.254): the 48 kHz sample frames of silence
/// in front of it, and the seconds of the file from and up to (`None`: its end).
struct TrackPart {
    samples: u64,
    part: (f64, Option<f64>),
}

impl TrackPart {
    /// That of `track` on a disc of `standard`.
    fn of(track: &disccraft_project::AudioTrack, standard: VideoStandard) -> Self {
        let frame = if standard == VideoStandard::Ntsc {
            1001.0 / 30_000.0
        } else {
            1.0 / 25.0
        };
        Self {
            samples: delay_samples(track.start, standard),
            part: (
                f64::from(track.trim_start) * frame,
                track.trim_end.map(|end| f64::from(end) * frame),
            ),
        }
    }

    /// The name of what is made of `track`'s part of the file named `key`: the trim names it.
    fn key(track: &disccraft_project::AudioTrack, key: &str) -> String {
        match (track.is_trimmed(), track.trim_end) {
            (false, _) => key.to_string(),
            (true, Some(end)) => format!("{key}.t{}-{end}", track.trim_start),
            (true, None) => format!("{key}.t{}-", track.trim_start),
        }
    }
}

/// Sound stream `stream` of the file of `asset` decoded into `cache_dir` as `key` ([`decoded_sound_key`]), and the name it has
/// there: as long as the file's pictures, or (M6.1380) all of its sound when that goes on after them ([`sound_past_pictures`]),
/// named so.
fn decoded_sound(
    project: &Project,
    asset: AssetId,
    cache_dir: &Path,
    (key, stream): (String, usize),
) -> Result<(PathBuf, String), DvdError> {
    let path = asset_path(project, asset)?;
    let past = sound_past_pictures(project, asset);
    let key = match past {
        Some(_) => format!("{key}.past"),
        None => key,
    };
    let wav = decoded_to_cache(&path, cache_dir, (&key, stream), past)?;
    Ok((wav, key))
}

/// [`audio_cache_key`] for the sound of the file at `input` decoded: a name of its own when the sound under its last
/// pictures was left out with them before M6.827.
pub(crate) fn decoded_sound_key(input: &Path) -> Result<String, DvdError> {
    let mut key = audio_cache_key(input)?;
    if disccraft_transcode::seconds_without_the_last_pictures(input).is_some() {
        key.push_str(".whole");
    }
    // M6.859: or went on after the picture of an AVI.
    if disccraft_transcode::seconds_with_the_sound_after(input).is_some() {
        key.push_str(".end");
    }
    Ok(key)
}

/// `key` for sound stream `stream` of the file: the first stream's is the key itself (as before M6.418).
fn stream_key(key: String, stream: usize) -> String {
    if stream == 0 {
        key
    } else {
        format!("{key}.s{stream}")
    }
}

/// A one-clip track of sound stream `track.stream` (not the first) of the file at `path`: decoded, trimmed, with
/// its silence in front, and made Dolby Digital or PCM (M6.418).
fn other_stream(
    project: &Project,
    track: &disccraft_project::AudioTrack,
    path: &Path,
    cache_dir: &Path,
) -> Result<PreparedAudio, DvdError> {
    let stream = track.stream as usize;
    let key = stream_key(decoded_sound_key(path)?, stream);
    let decoded = decoded_sound(project, track.asset, cache_dir, (key, stream))?;
    let (mut wav, key) = beside_the_pictures(project, path, cache_dir, decoded)?;
    let frame = if project.settings.standard == VideoStandard::Ntsc {
        1001.0 / 30_000.0
    } else {
        1.0 / 25.0
    };
    let part = (
        f64::from(track.trim_start) * frame,
        track.trim_end.map(|end| f64::from(end) * frame),
    );
    let part_key = match (track.is_trimmed(), track.trim_end) {
        (false, _) => key.clone(),
        (true, Some(end)) => format!("{key}.t{}-{end}", track.trim_start),
        (true, None) => format!("{key}.t{}-", track.trim_start),
    };
    let samples = delay_samples(track.start, project.settings.standard);
    wav = match (track.is_trimmed(), track.start > 0) {
        (true, true) => delayed_part_wav(&wav, cache_dir, &part_key, part, samples)?,
        (true, false) => trimmed_wav(&wav, cache_dir, &key, part.0, part.1)?,
        (false, true) => delayed_wav(&wav, cache_dir, &part_key, samples)?,
        (false, false) => wav,
    };
    converted_sound(project, track.asset, wav)
}

/// The clips of `track` as one WAV file in `cache_dir`: each clip's part of its file where the clip is on the
/// timeline, silence where there is none. Where two clips overlap (the commands do not let them), the earlier
/// one sounds to its end.
fn audio_clip_sequence(
    project: &Project,
    track: &disccraft_project::AudioTrack,
    cache_dir: &Path,
) -> Result<PathBuf, DvdError> {
    use std::hash::{Hash, Hasher};
    let frame = if project.settings.standard == VideoStandard::Ntsc {
        1001.0 / 30_000.0
    } else {
        1.0 / 25.0
    };
    let mut parts = Vec::new();
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    let mut first_key = String::new();
    for (_, clip) in track.clips() {
        let asset = project
            .assets
            .get(&clip.asset)
            .ok_or_else(|| DvdError::Invalid("referenced asset does not exist".to_string()))?;
        let media = asset.media_file();
        let path: &Path = &media;
        // The track's sound stream (M6.418) of each of its clips' files (M6.429: a Blu-ray's commentary runs on
        // through its clips); a file with fewer streams plays its first.
        let stream = if track.stream == 0
            || clip.asset == track.asset
            || disccraft_transcode::audio_stream_count(path) > track.stream as usize
        {
            track.stream as usize
        } else {
            0
        };
        let key = stream_key(decoded_sound_key(path)?, stream);
        let decoded = decoded_sound(project, clip.asset, cache_dir, (key, stream))?;
        let (wav, key) = beside_the_pictures(project, path, cache_dir, decoded)?;
        let trimmed = clip.trim_start > 0 || clip.trim_end.is_some();
        // M6.1642: the part it plays goes with it, and is not written as a file of its own first ([`trimmed_wav`]): the
        // joined file was the second copy of each trimmed clip's sound.
        let part = trimmed.then(|| {
            (
                f64::from(clip.trim_start) * frame,
                clip.trim_end.map(|end| f64::from(end) * frame),
            )
        });
        let part_key = match (trimmed, clip.trim_end) {
            (false, _) => key.clone(),
            (true, Some(end)) => format!("{key}.t{}-{end}", clip.trim_start),
            (true, None) => format!("{key}.t{}-", clip.trim_start),
        };
        // M6.1626: with where it starts, and not as a file of its own with its silence in front: those were each as long
        // as the title up to the clip's end, and 80 clips of a minute took 37 GB of the cache.
        let samples = delay_samples(clip.start, project.settings.standard);
        parts.push(PlacedSound {
            wav,
            starts: samples,
            part,
        });
        (part_key.as_str(), samples).hash(&mut hasher);
        if first_key.is_empty() {
            first_key = key;
        }
    }
    joined_wav(
        &parts,
        cache_dir,
        &format!("{first_key}.seq{:016x}", hasher.finish()),
    )
}

/// One clip's sound for [`joined_wav`].
struct PlacedSound {
    /// Its WAV file.
    wav: PathBuf,
    /// The sample frames after the start that it starts at.
    starts: u64,
    /// The part of the file it plays (seconds from, and up to: `None`, its end), as [`trimmed_wav`] cuts it; `None`:
    /// all of it.
    part: Option<(f64, Option<f64>)>,
}

impl PlacedSound {
    #[cfg(test)]
    fn whole(wav: &Path, starts: u64) -> Self {
        Self {
            wav: wav.to_path_buf(),
            starts,
            part: None,
        }
    }
}

/// The bytes [`joined_wav`] copies or writes as silence between two looks at whether the build was asked to stop
/// (M6.1642: a title of 80 minutes of 5.1 is 2.8 GB).
const JOINED_STEP: u64 = 32 << 20;

/// WAV files, each with the sample frames after the start that it starts at, laid over one another as `{name}.wav` in
/// `cache_dir`: each sounds from where the ones before it have ended, with silence up to it (M6.1626: written here
/// only), the part of it that it plays read from where it is in its file (M6.1642). The build's stop is heeded as it
/// goes.
fn joined_wav(parts: &[PlacedSound], cache_dir: &Path, name: &str) -> Result<PathBuf, DvdError> {
    use std::io::{Read, Seek, SeekFrom, Write};
    let out = crate::cache::file(cache_dir, &format!("{name}.wav"));
    // M6.1188: made once, however many titles want it at the same time.
    let lock = crate::cache::making(&out);
    let _alone = crate::cache::alone(&lock);
    if out.is_file() {
        return Ok(out);
    }
    // The format of the first part, and of the part with the most channels (the joined sound's).
    let mut first: Option<[u8; 16]> = None;
    let mut format: Option<[u8; 16]> = None;
    // Each part's file, where it starts, and how its samples are stored (`data_start` and `frames` those of the part it
    // plays).
    let mut inputs = Vec::with_capacity(parts.len());
    for PlacedSound {
        wav: part,
        starts,
        part: played,
    } in parts
    {
        let unsupported = |what: &str| DvdError::Unsupported(format!("{}: {what}", part.display()));
        let mut input = PcmFile::open(part)?;
        if let Some(played) = *played {
            let (skip, keep) = part_frames(&input.format, input.frames, played);
            input.data_start = input
                .data_start
                .saturating_add(skip.saturating_mul(input.block));
            input.frames = keep;
        }
        let own = input.format;
        // The same samples (format tag, rate, bits) as the other clips'; the channels may differ (M6.725).
        let same = |a: &[u8; 16], b: &[u8; 16]| {
            a.get(0..2) == b.get(0..2)
                && a.get(4..8) == b.get(4..8)
                && a.get(14..16) == b.get(14..16)
        };
        if !same(first.get_or_insert(own), &own) {
            return Err(unsupported(
                "its samples are stored another way than the other clips'",
            ));
        }
        if format.is_none_or(|format| wav_channels(&format) < wav_channels(&own)) {
            format = Some(own);
        }
        inputs.push((part, *starts, input));
    }
    let format =
        format.ok_or_else(|| DvdError::Invalid("an audio track without clips".to_string()))?;
    let channels = wav_channels(&format);
    let block = u64::from(u16::from_le_bytes([format[12], format[13]])).max(1);
    // M6.725: a stereo clip among 5.1 ones is put on the front left and right, the other channels silent; parts of
    // other counts are not joined.
    let fits = |own: u16| own == channels || (own == 2 && channels == 6);
    if let Some((part, ..)) = inputs
        .iter()
        .find(|(.., input)| !fits(wav_channels(&input.format)))
    {
        return Err(DvdError::Unsupported(format!(
            "{}: its samples are stored another way than the other clips'",
            part.display()
        )));
    }
    let frames = inputs
        .iter()
        .map(|(_, starts, input)| starts.saturating_add(input.frames))
        .max()
        .unwrap_or(0);
    let total = frames.saturating_mul(block);
    // A WAV of 5.1 may pass 4 GiB (`0xFFFFFFFF` in its header: to the end of the file, as the cache's are).
    if channels <= 2 && total > u64::from(u32::MAX) - 36 {
        return Err(DvdError::Unsupported(
            "the track's sound is longer than a WAV file holds".to_string(),
        ));
    }
    let partial = crate::cache::file(cache_dir, &format!("{name}.{}.wav.part", part_tag()));
    let mut write = || -> std::io::Result<()> {
        let mut writer = std::io::BufWriter::with_capacity(1 << 20, fs::File::create(&partial)?);
        writer.write_all(b"RIFF")?;
        writer.write_all(
            &u32::try_from(total.saturating_add(36))
                .unwrap_or(u32::MAX)
                .to_le_bytes(),
        )?;
        writer.write_all(b"WAVEfmt ")?;
        writer.write_all(&16u32.to_le_bytes())?;
        writer.write_all(&format)?;
        writer.write_all(b"data")?;
        writer.write_all(&u32::try_from(total).unwrap_or(u32::MAX).to_le_bytes())?;
        // Sample frames written so far.
        let mut written = 0u64;
        for (_, starts, input) in &mut inputs {
            let ends = starts.saturating_add(input.frames);
            if ends <= written {
                continue;
            }
            let silence = starts.saturating_sub(written).saturating_mul(block);
            in_steps(silence, block, |bytes| {
                std::io::copy(&mut std::io::repeat(0).take(bytes), &mut writer)
            })?;
            // What of it the clips before it have sounded over is left out.
            let skip = written.saturating_sub(*starts);
            let own_block = input.block;
            let from = input
                .data_start
                .saturating_add(skip.saturating_mul(own_block));
            let more = input.frames.saturating_sub(skip).saturating_mul(own_block);
            let _ = input.file.seek(SeekFrom::Start(from))?;
            in_steps(more, own_block, |bytes| {
                let copied = if own_block == block {
                    std::io::copy(&mut (&mut input.file).take(bytes), &mut writer)?
                } else {
                    widened(
                        &mut (&mut input.file).take(bytes),
                        &mut writer,
                        own_block,
                        block,
                    )?
                };
                if copied != bytes {
                    return Err(std::io::Error::other("the sound ended early"));
                }
                Ok(copied)
            })?;
            written = ends;
        }
        writer.flush()
    };
    if let Err(err) = write() {
        fs::remove_file(&partial).unwrap_or(());
        check_stop()?;
        return Err(crate::io_error(&partial, err));
    }
    disccraft_project::finish_cached(&partial, &out).map_err(|err| crate::io_error(&out, err))?;
    Ok(out)
}

/// Does `step` for `bytes` in steps of [`JOINED_STEP`] at most (whole sample frames of `block` bytes each), and gives
/// up between them when the build is asked to stop.
fn in_steps(
    bytes: u64,
    block: u64,
    mut step: impl FnMut(u64) -> std::io::Result<u64>,
) -> std::io::Result<()> {
    let most = (JOINED_STEP - JOINED_STEP % block.max(1)).max(block.max(1));
    let mut left = bytes;
    while left > 0 {
        if check_stop().is_err() {
            return Err(std::io::Error::other(disccraft_transcode::STOPPED));
        }
        let done = step(left.min(most))?;
        left = left.saturating_sub(done.max(1));
    }
    Ok(())
}

/// The sample frames that the part `(start, end)` (seconds; `end` `None`: to its end) leaves out at the head of a WAV
/// of `whole` sample frames stored as `format` says, and how many it keeps: [`trimmed_wav`]'s part, which
/// [`joined_wav`] reads in place too.
fn part_frames(format: &[u8; 16], whole: u64, (start, end): (f64, Option<f64>)) -> (u64, u64) {
    let rate = f64::from(u32::from_le_bytes([
        format[4], format[5], format[6], format[7],
    ]));
    // `as` saturates; times are far inside the range.
    let at = |seconds: f64| ((seconds.max(0.0) * rate).round() as u64).min(whole);
    let skip = at(start);
    (skip, end.map_or(whole, at).saturating_sub(skip))
}

/// The channels a WAV's `fmt ` chunk (its first 16 bytes) says.
fn wav_channels(format: &[u8; 16]) -> u16 {
    u16::from_le_bytes([format[2], format[3]])
}

/// Copies the sample frames of `input` (`from` bytes each) to `output` as frames of `to` bytes, the rest of each
/// silent: stereo put on 5.1's front left and right (M6.725). The bytes read.
fn widened(
    input: &mut impl std::io::Read,
    output: &mut impl std::io::Write,
    from: u64,
    to: u64,
) -> std::io::Result<u64> {
    let (from, to) = (
        usize::try_from(from).unwrap_or(usize::MAX),
        usize::try_from(to).unwrap_or(0),
    );
    if from == 0 || to < from {
        return Err(std::io::Error::other(
            "the clips' channels cannot be joined",
        ));
    }
    let mut buffer = vec![0u8; from * 4096];
    let mut wide = Vec::with_capacity(to * 4096);
    let mut read = 0u64;
    loop {
        // Whole frames only: a read that ends inside one is filled up first.
        let mut filled = 0;
        while filled < buffer.len() {
            let got = input.read(buffer.get_mut(filled..).unwrap_or_default())?;
            if got == 0 {
                break;
            }
            filled += got;
        }
        if filled == 0 {
            return Ok(read);
        }
        read += filled as u64;
        wide.clear();
        for frame in buffer.get(..filled).unwrap_or_default().chunks(from) {
            wide.extend_from_slice(frame);
            wide.resize(wide.len() + (to - frame.len()), 0);
        }
        output.write_all(&wide)?;
    }
}

/// The 48 kHz samples of `frames` frames of the disc's standard rate, to the nearest sample.
pub(crate) fn delay_samples(frames: u32, standard: VideoStandard) -> u64 {
    let frames = u64::from(frames);
    match standard {
        // 48000 * 1001 / 30000 samples a frame.
        VideoStandard::Ntsc => (frames * 48_000 * 1001 + 15_000) / 30_000,
        VideoStandard::Pal => frames * 1920,
    }
}

/// `wav` (a cached transcode: 16-bit PCM) with `samples` sample frames of silence in front, kept next to it in
/// `cache_dir` as `{key}.delay{samples}.wav`.
///
/// # Errors
///
/// [`DvdError::Unsupported`] when the file is not a PCM WAV or would pass a WAV's 4 GiB, and I/O errors.
pub(crate) fn delayed_wav(
    wav: &Path,
    cache_dir: &Path,
    key: &str,
    samples: u64,
) -> Result<PathBuf, DvdError> {
    reshaped_wav(
        wav,
        cache_dir,
        &format!("{key}.delay{samples}"),
        WavShape::Delay(samples),
    )
}

/// M6.1639: the part of `wav` (a cached transcode: 16-bit PCM) from `start` up to `end` seconds ([`trimmed_wav`]'s) with
/// `samples` sample frames of silence in front, kept next to it in `cache_dir` as [`delayed_wav`] keeps it of that part
/// (`{key}.delay{samples}.wav`, the same bytes): read from where it is in `wav` ([`joined_wav`]), and not written as a file
/// of its own first. The sound of a clip trimmed and moved along its track was written twice, the part cut out and then
/// the part with its silence (as M6.1642 found of the clips of a track of several).
///
/// # Errors
///
/// As [`delayed_wav`].
fn delayed_part_wav(
    wav: &Path,
    cache_dir: &Path,
    key: &str,
    (start, end): (f64, Option<f64>),
    samples: u64,
) -> Result<PathBuf, DvdError> {
    let placed = PlacedSound {
        wav: wav.to_path_buf(),
        starts: samples,
        part: Some((start, end)),
    };
    joined_wav(&[placed], cache_dir, &format!("{key}.delay{samples}"))
}

/// The part of `wav` (a cached transcode: 16-bit PCM) from `start` seconds up to `end` seconds (`None`: its end),
/// kept next to it in `cache_dir`: the sound of a video clip trimmed to that part.
///
/// # Errors
///
/// As [`delayed_wav`].
pub(crate) fn trimmed_wav(
    wav: &Path,
    cache_dir: &Path,
    key: &str,
    start: f64,
    end: Option<f64>,
) -> Result<PathBuf, DvdError> {
    let name = cut_wav_name(key, (start, end));
    reshaped_wav(wav, cache_dir, &name, WavShape::Cut(start, end))
}

/// [`trimmed_wav`]'s name (without its extension) of the part of the WAV named `key` from `start` up to `end` seconds: the
/// times in milliseconds name the file.
fn cut_wav_name(key: &str, (start, end): (f64, Option<f64>)) -> String {
    // `as` saturates; times are far inside the range.
    let ms = |seconds: f64| (seconds * 1000.0).round() as u64;
    match end {
        Some(end) => format!("{key}.cut{}-{}", ms(start), ms(end)),
        None => format!("{key}.cut{}-", ms(start)),
    }
}

/// The frames of the AC-3 stream `ac3`, whose first frame sounds `delay` (27 MHz) after the file's first
/// picture, whose middle is from `start` seconds up to `end` seconds of the file (`None`: to its end): kept in
/// `cache_dir`, with how long after the trimmed clip's first picture the first of them starts (less than half a
/// frame: 16 ms; M6.1781: the one that starts before it is heard from it on. It was left out, and up to 32 ms of the
/// clip's sound with it).
///
/// # Errors
///
/// [`DvdError::Unsupported`] when the stream is not AC-3 or no frame is left, and I/O errors.
fn trimmed_ac3(
    ac3: &Path,
    cache_dir: &Path,
    key: &str,
    delay: i64,
    (start, end): (f64, Option<f64>),
) -> Result<(PathBuf, i64), DvdError> {
    let data = fs::read(ac3).map_err(|err| crate::io_error(ac3, err))?;
    let stream = disccraft_psmux::es::parse_ac3(&data, 0)
        .map_err(|err| DvdError::Unsupported(format!("{}: {err}", ac3.display())))?;
    let (from, to) = cut_ticks((start, end));
    let at = |frame: &disccraft_psmux::es::Ac3Frame| frame.pts.saturating_add(delay);
    let kept: Vec<&disccraft_psmux::es::Ac3Frame> = stream
        .frames
        .iter()
        .filter(|frame| {
            let middle = at(frame).saturating_add(AC3_FRAME / 2);
            middle >= from && to.is_none_or(|to| middle < to)
        })
        .collect();
    let first = kept.first().ok_or_else(|| {
        DvdError::Unsupported(format!(
            "{}: the trimmed clip has no sound left",
            ac3.display()
        ))
    })?;
    let new_delay = at(first).saturating_sub(from).max(0);
    let out = crate::cache::file(cache_dir, &cut_ac3_name(key, (from, to)));
    // M6.1188: made once, however many titles want it at the same time.
    let lock = crate::cache::making(&out);
    let _alone = crate::cache::alone(&lock);
    if out.is_file() {
        return Ok((out, new_delay));
    }
    let mut bytes = Vec::new();
    for frame in kept {
        let end = frame.offset.saturating_add(frame.len);
        bytes.extend_from_slice(data.get(frame.offset..end).unwrap_or_default());
    }
    // M6.1530: the cache may not be there yet. The sound is made beside the video, and a title of an elementary stream that
    // goes on the disc as it is writes nothing else there: its build stopped with "path not found" (os error 3).
    fs::create_dir_all(cache_dir).map_err(|err| crate::io_error(cache_dir, err))?;
    let part = crate::cache::file(cache_dir, &format!("{key}.cut.{}.ac3.part", part_tag()));
    fs::write(&part, &bytes).map_err(|err| crate::io_error(&part, err))?;
    disccraft_project::finish_cached(&part, &out).map_err(|err| crate::io_error(&out, err))?;
    Ok((out, new_delay))
}

/// The times (27 MHz) of the part of a file from `start` up to `end` seconds (`None`: its end) that [`trimmed_ac3`] keeps.
fn cut_ticks((start, end): (f64, Option<f64>)) -> (i64, Option<i64>) {
    const CLOCK: f64 = 27_000_000.0;
    // `as` saturates; times are far inside the range.
    let at = |seconds: f64| (seconds.max(0.0) * CLOCK).round() as i64;
    (at(start), end.map(at))
}

/// [`trimmed_ac3`]'s file of the frames of the AC-3 named `key` from `from` up to `to` (27 MHz; `None`: to its end): the
/// times in milliseconds name it.
fn cut_ac3_name(key: &str, (from, to): (i64, Option<i64>)) -> String {
    let ms = |ticks: i64| ticks / 27_000;
    match to {
        Some(to) => format!("{key}.cut{}-{}.mid.ac3", ms(from), ms(to)),
        None => format!("{key}.cut{}-.mid.ac3", ms(from)),
    }
}

/// What [`reshaped_wav`] makes of a WAV file.
#[derive(Clone, Copy)]
enum WavShape<'a> {
    /// Sample frames of silence in front.
    Delay(u64),
    /// Only the part between these seconds (to the end when `None`).
    Cut(f64, Option<f64>),
    /// Moved with the pictures of its file.
    Moved(&'a crate::closed_up::ClosedUp),
}

/// A WAV file of PCM, open to have its samples copied.
struct PcmFile {
    file: fs::File,
    /// The first 16 bytes of its `fmt ` chunk.
    format: [u8; 16],
    /// Where its samples start.
    data_start: u64,
    /// The whole sample frames there are.
    frames: u64,
    /// The bytes of one.
    block: u64,
}

impl PcmFile {
    fn open(wav: &Path) -> Result<Self, DvdError> {
        use std::io::Read;
        let unsupported = |what: &str| DvdError::Unsupported(format!("{}: {what}", wav.display()));
        let io = |err: std::io::Error| crate::io_error(wav, err);
        let mut input = fs::File::open(wav).map_err(io)?;
        let mut head = vec![0u8; 64 * 1024];
        let mut filled = 0usize;
        while filled < head.len() {
            let got = input
                .read(head.get_mut(filled..).unwrap_or_default())
                .map_err(io)?;
            if got == 0 {
                break;
            }
            filled += got;
        }
        head.truncate(filled);
        // The chunks of the RIFF file: "fmt " (how the samples are stored) and "data" (where they start).
        if head.get(0..4) != Some(b"RIFF") || head.get(8..12) != Some(b"WAVE") {
            return Err(unsupported("not a WAV file"));
        }
        let mut at = 12usize;
        let mut format: Option<[u8; 16]> = None;
        let (data_start, data_len) = loop {
            let name = head
                .get(at..at + 4)
                .ok_or_else(|| unsupported("no sound data"))?;
            let len = head
                .get(at + 4..at + 8)
                .and_then(|bytes| bytes.try_into().ok())
                .map(u32::from_le_bytes)
                .ok_or_else(|| unsupported("no sound data"))?;
            let body = at + 8;
            if name == b"data" {
                break (body as u64, u64::from(len));
            }
            if name == b"fmt " {
                format = head
                    .get(body..body + 16)
                    .and_then(|bytes| bytes.try_into().ok());
            }
            at = body
                .checked_add(len as usize)
                .and_then(|end| end.checked_add(len as usize & 1))
                .ok_or_else(|| unsupported("no sound data"))?;
        };
        let format = format.ok_or_else(|| unsupported("no format"))?;
        let block = u64::from(u16::from_le_bytes([format[12], format[13]]));
        if u16::from_le_bytes([format[0], format[1]]) != 1 || block == 0 {
            return Err(unsupported("not PCM"));
        }
        // What is really there (a file cut short has less than its header says; `0xFFFFFFFF`, a WAV of 5.1 past 4 GiB,
        // runs to the end of the file).
        let size = input.metadata().map_err(io)?.len();
        let rest = size.saturating_sub(data_start);
        let data_len = if data_len == u64::from(u32::MAX) {
            rest
        } else {
            data_len.min(rest)
        };
        let data_len = data_len - data_len % block;
        Ok(Self {
            file: input,
            format,
            data_start,
            frames: data_len / block,
            block,
        })
    }
}

/// `wav` reshaped ([`WavShape`]), kept in `cache_dir` as `{name}.wav`.
fn reshaped_wav(
    wav: &Path,
    cache_dir: &Path,
    name: &str,
    shape: WavShape<'_>,
) -> Result<PathBuf, DvdError> {
    use std::io::{Read, Seek, SeekFrom, Write};
    let out = crate::cache::file(cache_dir, &format!("{name}.wav"));
    // M6.1188: made once, however many titles want it at the same time.
    let lock = crate::cache::making(&out);
    let _alone = crate::cache::alone(&lock);
    if out.is_file() {
        return Ok(out);
    }
    let unsupported = |what: &str| DvdError::Unsupported(format!("{}: {what}", wav.display()));
    let PcmFile {
        file: mut input,
        format,
        data_start,
        frames: whole,
        block,
    } = PcmFile::open(wav)?;
    let rate = u32::from_le_bytes([format[4], format[5], format[6], format[7]]);
    // Sample frames left out at the head, how many are kept, and sample frames of silence after them.
    let pieces = match shape {
        WavShape::Delay(samples) => vec![(0, 0, samples), (0, whole, 0)],
        WavShape::Cut(start, end) => {
            let (skip, keep) = part_frames(&format, whole, (start, end));
            vec![(skip, keep, 0)]
        }
        // (The sound may end before the pictures do.)
        WavShape::Moved(closed_up) => closed_up
            .pieces(rate)
            .into_iter()
            .take_while(|piece| piece.from < whole)
            .map(|piece| {
                let rest = whole.saturating_sub(piece.from);
                let keep = piece.keep.map_or(rest, |keep| keep.min(rest));
                (piece.from, keep, piece.silence)
            })
            .collect(),
    };
    // A WAV of more than two channels (5.1, M6.725) may pass 4 GiB, as the cache's do: `0xFFFFFFFF` in its header.
    let total = pieces
        .iter()
        .try_fold(0_u64, |all, (_, keep, silence)| {
            all.checked_add(keep.checked_add(*silence)?)
        })
        .and_then(|samples| samples.checked_mul(block))
        .ok_or_else(|| unsupported("the clip is too far along"))?;
    let total = Some(total)
        .filter(|total| wav_channels(&format) > 2 || *total <= u64::from(u32::MAX) - 36)
        .ok_or_else(|| unsupported("the sound with its silence is longer than a WAV file holds"))?;

    let part = crate::cache::file(cache_dir, &format!("{name}.{}.wav.part", part_tag()));
    let mut write = || -> std::io::Result<()> {
        let mut writer = std::io::BufWriter::with_capacity(1 << 20, fs::File::create(&part)?);
        writer.write_all(b"RIFF")?;
        writer.write_all(
            &u32::try_from(total.saturating_add(36))
                .unwrap_or(u32::MAX)
                .to_le_bytes(),
        )?;
        writer.write_all(b"WAVEfmt ")?;
        writer.write_all(&16u32.to_le_bytes())?;
        writer.write_all(&format)?;
        writer.write_all(b"data")?;
        writer.write_all(&u32::try_from(total).unwrap_or(u32::MAX).to_le_bytes())?;
        for (skip, keep, silence) in &pieces {
            let from = data_start.saturating_add(skip.saturating_mul(block));
            let length = keep.saturating_mul(block);
            input.seek(SeekFrom::Start(from))?;
            let copied = std::io::copy(&mut (&mut input).take(length), &mut writer)?;
            if copied != length {
                return Err(std::io::Error::other("the sound ended early"));
            }
            let silence = silence.saturating_mul(block);
            let _ = std::io::copy(&mut std::io::repeat(0).take(silence), &mut writer)?;
        }
        writer.flush()
    };
    if let Err(err) = write() {
        fs::remove_file(&part).unwrap_or(());
        return Err(crate::io_error(&part, err));
    }
    disccraft_project::finish_cached(&part, &out).map_err(|err| crate::io_error(&out, err))?;
    Ok(out)
}

/// Whether the file at `path` starts with a frame a disc of `kind` does not carry: an E-AC-3 syncframe (Dolby Digital Plus:
/// `bsid` above 10, ATSC A/52 Annex E), an AC-3 one at 44.1 or 32 kHz (`fscod` 1 and 2, 5.3.2), or on a DVD one at more
/// than 448 kbit/s (`frmsizecod` from 32 on, M6.947).
/// M6.1769: or one whose frames change their form on the way ([`disccraft_transcode::ac3_runs`]: as before while that is not
/// known, on the window's thread): a disc's stream is of one form, and the multiplexer stopped at it.
fn is_foreign_ac3(path: &Path, kind: DiscKind) -> bool {
    is_foreign_at_its_start(path, kind)
        || disccraft_transcode::ac3_runs(path, 0).is_some_and(|runs| runs.len() > 1)
}

/// [`is_foreign_ac3`] of the file's first frame.
fn is_foreign_at_its_start(path: &Path, kind: DiscKind) -> bool {
    let mut head = [0u8; 6];
    let read =
        fs::File::open(path).and_then(|mut file| std::io::Read::read_exact(&mut file, &mut head));
    read.is_ok()
        && matches!(head, [0x0B, 0x77, _, _, rate, bsi] if bsi >> 3 > 10
            || matches!(rate >> 6, 1 | 2)
            || (kind == DiscKind::Dvd && rate & 0x3F >= 32))
}

/// Why the sound file at `path` cannot be put on a disc of `kind` at all (an empty file, one that is something else); `None` when
/// it can be read.
pub(crate) fn sound_problem(path: &Path, kind: DiscKind) -> Option<String> {
    let none = || "no frame of sound in it".to_string();
    let head = || read_head(path).unwrap_or_default();
    // M6.1073: DTS-HD and DTS in a WAV too, by the core frames that go on the disc.
    if disccraft_transcode::is_dts_alone(path) {
        return match disccraft_transcode::dts_sound(path, 0) {
            Some(sound) => sound.problem(),
            None => Some(none()),
        };
    }
    match audio_kind(path, kind) {
        AudioKind::Ac3 => disccraft_psmux::es::ac3::first_frame_bit_rate_kbps(&head())
            .is_none()
            .then(none),
        AudioKind::Dts => Some(none()),
        AudioKind::Wav => None,
        AudioKind::Transcode => disccraft_transcode::probe_audio_seconds(path)
            .err()
            .map(|error| error.to_string()),
    }
}

/// What the sound stream `stream` of the file at `path` is when a track of it has to be decoded for a disc of `kind` and cannot
/// be (M6.962). (M6.1073: of a file that is DTS alone, [`sound_problem`] says why no disc takes it.)
pub(crate) fn undecoded_track(path: &Path, stream: u32, kind: DiscKind) -> Option<String> {
    (audio_kind(path, kind) == AudioKind::Transcode
        && !disccraft_transcode::is_dts_alone(path)
        && crate::dts_track::disc_dts(path, stream).is_none())
    .then(|| disccraft_transcode::undecoded_sound(path, stream as usize))
    .flatten()
}

/// Whether the sound file at `path`, which a disc does `kind` with, is DTS that goes on it as the file is.
fn is_plain_dts(path: &Path, kind: AudioKind) -> bool {
    kind == AudioKind::Dts && disccraft_transcode::is_plain_dts(path)
}

/// What a disc of `kind` does with the sound file at `path`, by its extension.
fn audio_kind(path: &Path, kind: DiscKind) -> AudioKind {
    match path.extension().and_then(|ext| ext.to_str()) {
        // An E-AC-3 stream named .ac3 (M6.565), AC-3 at 44.1 or 32 kHz (M6.867), or on a DVD at a rate above its 448
        // kbit/s (M6.947, as AC-3 in a container) is converted like the other sound files (an .eac3 always is).
        Some(ext) if ext.eq_ignore_ascii_case("ac3") && !is_foreign_ac3(path, kind) => {
            AudioKind::Ac3
        }
        Some(ext) if ext.eq_ignore_ascii_case("dts") => AudioKind::Dts,
        // A WAV goes on the disc as LPCM only as 16-bit 48 kHz PCM; any other (44.1 kHz, 24-bit, float) is
        // converted like the other sound files.
        Some(ext) if ext.eq_ignore_ascii_case("wav") => {
            if !path.is_file() || wav_is_disc_lpcm(path) {
                AudioKind::Wav
            } else {
                AudioKind::Transcode
            }
        }
        _ => AudioKind::Transcode,
    }
}

/// The bitrate of a WAV file a disc carries as LPCM as it is although it is not 16-bit 48 kHz: integer PCM of 20
/// or 24 bits (20 carried as 24) or at 96 kHz (or both), with no more channels than a DVD stream's 6.144 Mbit/s
/// allow (96 kHz 24-bit is stereo). A Blu-ray's (M6.347) is also 192 kHz, up to 27.648 Mbit/s, on the speakers
/// of a channel assignment, an odd count of channels stored with one more. `None` for any other file.
pub(crate) fn wav_is_fine_lpcm(path: &Path, kind: DiscKind) -> Option<u32> {
    if !path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("wav"))
    {
        return None;
    }
    let (tag, channels, rate, bits, mask) = wav_format_of(path)?;
    let bits = if bits == 20 { 24 } else { bits };
    let rates: &[u32] = match kind {
        DiscKind::Dvd => &[48_000, 96_000],
        DiscKind::BluRay => &[48_000, 96_000, 192_000],
    };
    let hi_res = tag == 1
        && rates.contains(&rate)
        && matches!(bits, 16 | 24)
        && !(rate == 48_000 && bits == 16);
    let bitrate = match kind {
        DiscKind::Dvd => {
            let bitrate = u64::from(rate) * u64::from(bits) * u64::from(channels);
            ((1..=8).contains(&channels) && bitrate <= 6_144_000).then_some(bitrate)?
        }
        DiscKind::BluRay => {
            // M6.544: the channels the stream stores (2.1, 4.1, 6.1 … on a larger assignment).
            let stored = u8::try_from(channels)
                .ok()
                .and_then(|channels| disccraft_m2tsmux::bd_lpcm_stored(channels, mask))?;
            let bitrate = bd_lpcm_bitrate(u16::from(stored), rate, bits);
            (bitrate <= disccraft_psmux::es::BD_LPCM_MAX_BITRATE).then_some(bitrate)?
        }
    };
    hi_res.then(|| u32::try_from(bitrate).ok()).flatten()
}

/// Whether a Blu-ray's LPCM has a channel assignment for a WAV's `channels` on speakers `mask` (M6.347; M6.544: also
/// on a larger one).
fn bd_layout(channels: u16, mask: u32) -> bool {
    u8::try_from(channels)
        .ok()
        .and_then(|channels| disccraft_m2tsmux::bd_lpcm_layout(channels, mask))
        .is_some()
}

/// The bits a second of a Blu-ray's LPCM stream of `channels` (an odd count stored with one more, mono as two).
fn bd_lpcm_bitrate(channels: u16, rate: u32, bits: u16) -> u64 {
    u64::from(rate) * u64::from(bits) * u64::from(channels.max(2).next_multiple_of(2))
}

/// The bit rate of an MPEG-1 Layer II file (`.mp2`, `.mpa`) that goes on the disc as it is: on a PAL DVD (whose
/// players all decode MPEG audio; an NTSC disc's need not), at 48 kHz. `None` for any other file or disc: the
/// file is then converted like other sound.
pub(crate) fn dvd_mp2(path: &Path, project: &Project) -> Option<u32> {
    if project.settings.kind != DiscKind::Dvd
        || project.settings.standard != VideoStandard::Pal
        || !path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("mp2") || ext.eq_ignore_ascii_case("mpa"))
    {
        return None;
    }
    let (rate, kbps, _) = disccraft_psmux::es::mpa::first_frame_format(&read_head(path)?)?;
    (rate == 48_000).then(|| kbps.checked_mul(1000)).flatten()
}

/// The bitrate of a WAV file's PCM (sampling frequency x word length x channels), from its `fmt ` chunk; on a
/// Blu-ray, of the channels its stream stores (M6.544: mono as two, 2.1 and the like on a larger assignment).
fn wav_bitrate(path: &Path, kind: DiscKind) -> Option<u32> {
    let (_, channels, rate, bits, mask) = wav_format_of(path)?;
    let channels = match kind {
        DiscKind::Dvd => channels,
        DiscKind::BluRay => u8::try_from(channels)
            .ok()
            .and_then(|channels| disccraft_m2tsmux::bd_lpcm_stored(channels, mask))
            .map_or(channels, u16::from),
    };
    u32::try_from(u64::from(rate) * u64::from(bits) * u64::from(channels)).ok()
}

/// Whether a WAV file holds what a disc carries as LPCM without conversion: integer PCM, 16 bits, 48 kHz, up to
/// 8 channels (read from its `fmt ` chunk).
fn wav_is_disc_lpcm(path: &Path) -> bool {
    wav_format_of(path).is_some_and(|(tag, channels, rate, bits, _)| {
        tag == 1 && (1..=8).contains(&channels) && rate == 48_000 && bits == 16
    })
}

/// [`wav_format`] of the file `path`. M6.1073: of one whose samples are coded sound none, as it is no PCM.
fn wav_format_of(path: &Path) -> Option<WavFormat> {
    static KNOWN: Answers<(), Option<WavFormat>> = Answers::new();
    let look = || {
        let format = wav_format(&read_head(path)?);
        Some(format.filter(|_| !disccraft_transcode::is_coded_wave(path)))
    };
    KNOWN.of(path, (), look).flatten()
}

/// What [`wav_format`] tells.
type WavFormat = (u16, u16, u32, u16, u32);

/// The format tag (1 = integer PCM; the PCM sub-format of an extensible header counts as 1), channel count,
/// sample rate, bits per sample and speakers (an extensible header's channel mask, else 0) of a RIFF WAVE file's
/// `fmt ` chunk.
fn wav_format(data: &[u8]) -> Option<WavFormat> {
    if data.get(..4)? != b"RIFF" || data.get(8..12)? != b"WAVE" {
        return None;
    }
    let u16_at = |at: usize| -> Option<u16> {
        Some(u16::from_le_bytes(
            data.get(at..at.checked_add(2)?)?.try_into().ok()?,
        ))
    };
    let u32_at = |at: usize| -> Option<u32> {
        Some(u32::from_le_bytes(
            data.get(at..at.checked_add(4)?)?.try_into().ok()?,
        ))
    };
    let mut at = 12usize;
    loop {
        let id = data.get(at..at.checked_add(4)?)?;
        let size = usize::try_from(u32_at(at.checked_add(4)?)?).ok()?;
        let body = at.checked_add(8)?;
        if id == b"fmt " {
            let mut tag = u16_at(body)?;
            let mut mask = 0;
            // WAVE_FORMAT_EXTENSIBLE: the real format is the first two bytes of the sub-format.
            if tag == 0xFFFE && size >= 26 {
                tag = u16_at(body.checked_add(24)?)?;
                mask = u32_at(body.checked_add(20)?)?;
            }
            return Some((
                tag,
                u16_at(body.checked_add(2)?)?,
                u32_at(body.checked_add(4)?)?,
                u16_at(body.checked_add(14)?)?,
                mask,
            ));
        }
        // Chunks are padded to an even size.
        at = body.checked_add(size)?.checked_add(size % 2)?;
    }
}

/// Return whether the extension is an MPEG video elementary stream.
fn has_passthrough_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            ["m2v", "mpv", "m1v"]
                .iter()
                .any(|known| ext.eq_ignore_ascii_case(known))
        })
}

/// Read at most the first 64 KiB of a file.
fn read_head(path: &Path) -> Option<Vec<u8>> {
    let mut file = fs::File::open(path).ok()?;
    let mut buf = vec![0u8; HEAD_BYTES];
    let mut total = 0usize;

    while total < buf.len() {
        let (_, rest) = buf.split_at_mut(total);

        match file.read(rest) {
            Ok(0) => break,
            Ok(n) => {
                total = total.checked_add(n)?;
            }
            Err(_) => return None,
        }
    }

    buf.truncate(total);
    Some(buf)
}

/// Validate the first MPEG-2 sequence header in the buffer.
pub(crate) fn first_sequence_header_matches(data: &[u8], standard: VideoStandard) -> bool {
    let mut pos = 0usize;

    while let Some(slice) = data.get(pos..pos.saturating_add(SEQUENCE_HEADER_BYTES)) {
        if slice.starts_with(&[0x00, 0x00, 0x01, 0xB3]) {
            return sequence_header_matches(slice, standard);
        }

        pos = pos.saturating_add(1);
    }

    false
}

/// Check whether a sequence header matches DVD passthrough constraints.
fn sequence_header_matches(slice: &[u8], standard: VideoStandard) -> bool {
    sequence_header_size(slice, standard).is_some_and(|(width, _)| width == 720)
}

/// The picture size of a sequence header that goes on a DVD of `standard` as it is: one of the DVD sizes (720 or
/// 704 wide at full height; 352 wide at full or half height, 4:3 only), at the standard's frame rate, 4:3 or 16:9,
/// within the bit rate a DVD plays. `None` for anything else.
fn sequence_header_size(slice: &[u8], standard: VideoStandard) -> Option<(u16, u16)> {
    let (ifo_standard, want_rate) = match standard {
        VideoStandard::Ntsc => (disccraft_ifo::Standard::Ntsc, 4u8),
        VideoStandard::Pal => (disccraft_ifo::Standard::Pal, 3u8),
    };
    let byte = |index: usize| slice.get(index).copied();
    let (b0, b1, b2, b3) = (byte(4)?, byte(5)?, byte(6)?, byte(7)?);
    let (b4, b5, b6) = (byte(8)?, byte(9)?, byte(10)?);

    let width = (u16::from(b0) << 4) | (u16::from(b1) >> 4);
    let height = (u16::from(b1 & 0x0F) << 8) | u16::from(b2);
    let aspect = b3 >> 4;
    let rate = b3 & 0x0F;
    let bit_rate = (u32::from(b4) << 10) | (u32::from(b5) << 2) | (u32::from(b6) >> 6);

    let resolution = disccraft_ifo::Resolution::of_picture(width, height, ifo_standard)?;
    let small = matches!(
        resolution,
        disccraft_ifo::Resolution::Half | disccraft_ifo::Resolution::Quarter
    );
    let fits = (aspect == 2 || (aspect == 3 && !small))
        && rate == want_rate
        && bit_rate
            .checked_mul(400)
            .is_some_and(|bits| bits <= MAX_MUX_VIDEO_BITRATE);
    fits.then_some((width, height))
}

/// The picture size in the first sequence header of `data`, when it goes on a DVD as it is (MPEG-1 video too,
/// M6.350).
pub(crate) fn first_sequence_header_size(
    data: &[u8],
    standard: VideoStandard,
) -> Option<(u16, u16)> {
    let pos = data
        .windows(4)
        .position(|window| window == [0x00, 0x00, 0x01, 0xB3])?;
    let slice = data.get(pos..pos.saturating_add(SEQUENCE_HEADER_BYTES))?;
    if is_mpeg1_at(data, pos) {
        return mpeg1_header_size(slice, standard);
    }
    sequence_header_size(slice, standard)
}

/// Whether the sequence header at `pos` of `data` is MPEG-1's: MPEG-2's is followed at once by its sequence
/// extension (start code `00 00 01 B5`), MPEG-1's by anything else (ISO/IEC 13818-2 §6.2.2: a sequence header
/// without its extension is ISO/IEC 11172-2). Its quantiser matrices hold no zero byte, so the next start code is
/// the next `00 00 01`.
fn is_mpeg1_at(data: &[u8], pos: usize) -> bool {
    let after = pos.saturating_add(SEQUENCE_HEADER_BYTES + 1);
    data.get(after..)
        .and_then(|rest| {
            rest.windows(4)
                .find(|window| window.starts_with(&[0, 0, 1]))
        })
        .is_some_and(|code| code.get(3) != Some(&0xB5))
}

/// The picture size of an MPEG-1 sequence header that goes on a DVD of `standard` as it is (M6.350): 352x240 at
/// 29.97 or 352x288 at 25 frames a second, up to 1.856 Mbit/s (any pixel aspect ratio: the title is 4:3).
fn mpeg1_header_size(slice: &[u8], standard: VideoStandard) -> Option<(u16, u16)> {
    mpeg1_header(slice, standard)
        .filter(|(_, bit_rate)| u64::from(*bit_rate) * 400 <= crate::source::MPEG1_MAX_BITRATE)
        .map(|(size, _)| size)
}

/// The picture size and bit rate field (units of 400 bit/s) of an MPEG-1 sequence header whose picture goes on a
/// DVD of `standard` (352x240 at 29.97 or 352x288 at 25 frames a second), whatever its rate.
fn mpeg1_header(slice: &[u8], standard: VideoStandard) -> Option<((u16, u16), u32)> {
    let (height, want_rate) = match standard {
        VideoStandard::Ntsc => (240, 4u8),
        VideoStandard::Pal => (288, 3u8),
    };
    let byte = |index: usize| slice.get(index).copied();
    let (b0, b1, b2, b3) = (byte(4)?, byte(5)?, byte(6)?, byte(7)?);
    let (b4, b5, b6) = (byte(8)?, byte(9)?, byte(10)?);
    let size = (
        (u16::from(b0) << 4) | (u16::from(b1) >> 4),
        (u16::from(b1 & 0x0F) << 8) | u16::from(b2),
    );
    let bit_rate = (u32::from(b4) << 10) | (u32::from(b5) << 2) | (u32::from(b6) >> 6);
    let fits = size == (352, height) && b3 & 0x0F == want_rate && b3 >> 4 != 0;
    fits.then_some((size, bit_rate))
}

/// The picture size of an MPEG-1 video marked variable (M6.362) whose first sequence header in `head` (its head)
/// fits a DVD of `standard`: `None` for anything else. Whether its rate fits is measured over the whole stream
/// ([`measured_mpeg1_rate`]).
fn variable_mpeg1_size(head: &[u8], standard: VideoStandard) -> Option<(u16, u16)> {
    let pos = head
        .windows(4)
        .position(|window| window == [0x00, 0x00, 0x01, 0xB3])?;
    if !is_mpeg1_at(head, pos) {
        return None;
    }
    let slice = head.get(pos..pos.saturating_add(SEQUENCE_HEADER_BYTES))?;
    mpeg1_header(slice, standard)
        .filter(|(_, bit_rate)| *bit_rate == crate::source::MPEG1_VARIABLE_RATE)
        .map(|(size, _)| size)
}

/// Counts the bytes of each picture of an MPEG-1 / MPEG-2 video elementary stream written to it (from one picture
/// start code `00 00 01 00` to the next).
struct PictureMeter {
    /// The last four bytes seen.
    tail: u32,
    /// The bytes since the current picture's start code began.
    since: u64,
    started: bool,
    sizes: Vec<u64>,
}

impl PictureMeter {
    fn new() -> Self {
        Self {
            tail: u32::MAX,
            since: 0,
            started: false,
            sizes: Vec::new(),
        }
    }

    /// Each picture's bytes, once the whole stream is written.
    fn sizes(mut self) -> Vec<u64> {
        if self.started {
            self.sizes.push(self.since);
        }
        self.sizes
    }
}

impl std::io::Write for PictureMeter {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        for byte in data {
            self.since = self.since.saturating_add(1);
            self.tail = (self.tail << 8) | u32::from(*byte);
            if self.tail == 0x0000_0100 {
                if self.started {
                    self.sizes.push(self.since.saturating_sub(4));
                }
                self.started = true;
                self.since = 4;
            }
        }
        Ok(data.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The measured peak rate (bit/s) of the video at `path` (an elementary stream, or the video of a program
/// stream), read whole once and remembered by the file's path, size and time while the program runs.
fn measured_mpeg1_rate(path: &Path, standard: VideoStandard) -> Option<u64> {
    type Key = (PathBuf, u64, Option<std::time::SystemTime>, bool);
    static MEASURED: std::sync::Mutex<Option<std::collections::HashMap<Key, Option<u64>>>> =
        std::sync::Mutex::new(None);
    let metadata = fs::metadata(path).ok()?;
    let key = (
        path.to_path_buf(),
        metadata.len(),
        metadata.modified().ok(),
        standard == VideoStandard::Ntsc,
    );
    if let Some(known) = MEASURED
        .lock()
        .ok()
        .and_then(|cache| cache.as_ref().and_then(|cache| cache.get(&key).copied()))
    {
        return known;
    }
    let measure = || -> Option<u64> {
        let mut file = fs::File::open(path).ok()?;
        let mut meter = PictureMeter::new();
        let head = read_head(path)?;
        if disccraft_psmux::demux::is_program_stream(&head) {
            let _ = disccraft_psmux::demux::demux(&mut file, Some(&mut meter), None, None).ok()?;
        } else {
            let _ = std::io::copy(&mut std::io::BufReader::new(file), &mut meter).ok()?;
        }
        Some(crate::source::peak_bit_rate(meter.sizes(), standard))
    };
    let measured = measure();
    if let Ok(mut cache) = MEASURED.lock() {
        let cache = cache.get_or_insert_with(std::collections::HashMap::new);
        if cache.len() > 256 {
            cache.clear();
        }
        let _ = cache.insert(key, measured);
    }
    measured
}

/// Whether the video at `path` (an elementary stream, or the video of a program stream) is MPEG-1 (M6.350).
fn is_mpeg1_video(path: &Path) -> bool {
    let Some(mut data) = read_head(path) else {
        return false;
    };
    if disccraft_psmux::demux::is_program_stream(&data) {
        let Ok(mut file) = fs::File::open(path) else {
            return false;
        };
        let mut head = Vec::new();
        let limit = u64::try_from(HEAD_BYTES).unwrap_or(u64::MAX);
        if disccraft_psmux::demux::demux(&mut file, Some(&mut head), None, Some(limit)).is_err() {
            return false;
        }
        data = head;
    }
    data.windows(4)
        .position(|window| window == [0x00, 0x00, 0x01, 0xB3])
        .is_some_and(|pos| is_mpeg1_at(&data, pos))
}

/// The bit rate (bit/s) in the first sequence header of the video at `path` (an elementary stream, or the video of
/// a program stream): the most the stream says it uses. An MPEG-1 video marked variable is measured (M6.362).
fn header_bit_rate(path: &Path, standard: VideoStandard) -> Option<u32> {
    static KNOWN: Answers<bool, u32> = Answers::new();
    KNOWN.of(path, is_ntsc(standard), || stated_bit_rate(path, standard))
}

/// [`header_bit_rate`] from the file.
fn stated_bit_rate(path: &Path, standard: VideoStandard) -> Option<u32> {
    let mut data = read_head(path)?;
    if disccraft_psmux::demux::is_program_stream(&data) {
        let mut file = fs::File::open(path).ok()?;
        let mut head = Vec::new();
        let limit = u64::try_from(HEAD_BYTES).unwrap_or(u64::MAX);
        disccraft_psmux::demux::demux(&mut file, Some(&mut head), None, Some(limit)).ok()?;
        data = head;
    }
    let at = data
        .windows(4)
        .position(|window| window == [0x00, 0x00, 0x01, 0xB3])?;
    let byte = |index: usize| data.get(at.checked_add(index)?).copied().map(u32::from);
    let rate = (byte(8)? << 10) | (byte(9)? << 2) | (byte(10)? >> 6);
    if rate == crate::source::MPEG1_VARIABLE_RATE && is_mpeg1_at(&data, at) {
        return measured_mpeg1_rate(path, standard).and_then(|rate| u32::try_from(rate).ok());
    }
    rate.checked_mul(400)
}

/// What the streams of a timeline ask of a DVD each second, for a timeline whose video goes on the disc as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimelineRate {
    /// The timeline's id.
    pub timeline: u64,
    /// The video's bit rate (the highest of its clips' sequence headers), in bit/s.
    pub video: u32,
    /// The audio tracks' bit rates added up, in bit/s.
    pub audio: u32,
    /// What they take of the disc's bit rate with what their packs leave empty (M6.1037): PCM a twentieth more or, of an
    /// uneven number of channels, up to four fifths.
    pub packed: u32,
    /// M6.1408: whether its subtitles were counted with it, as they come (when they cannot be sent in time beside the
    /// video and the sound although the headers keep to the limit).
    pub subtitles: bool,
}

impl TimelineRate {
    /// The most a DVD's video, audio and subtitles may use together, in bit/s.
    pub const LIMIT: u32 = MAX_MUX_VIDEO_BITRATE;

    /// Video and audio together.
    #[must_use]
    pub fn total(&self) -> u32 {
        self.video.saturating_add(self.audio)
    }

    /// What Project Check says of a timeline over the [`TimelineRate::LIMIT`], or of one whose streams cannot be sent in
    /// time although the headers keep to it, to follow its name.
    #[must_use]
    pub fn problem(&self) -> String {
        if self.total() <= Self::LIMIT {
            let with = if self.subtitles {
                ", with the subtitles,"
            } else {
                ""
            };
            return format!(
                "has peaks of its bit rate that{with} leave the sound no room (video {}, audio {}, {} with its packs)",
                self.video, self.audio, self.packed
            );
        }
        let with = if self.subtitles {
            ", and, with the subtitles, it cannot be sent in time"
        } else {
            ""
        };
        format!(
            "bit rate {} exceeds {} bits per second (video {}, audio {}){with}",
            self.total(),
            Self::LIMIT,
            self.video,
            self.audio
        )
    }
}

/// The stream rates of the timelines whose video goes on a DVD as it is (the transcoded ones get a rate that
/// fits, from the disc's budget). Timelines whose files cannot be read are left out.
#[must_use]
pub fn timeline_rates(project: &Project) -> Vec<TimelineRate> {
    let _look = OneLook::new();
    // (With the clips' own sounds, which the build joins.)
    let project = &with_clip_sounds(project);
    let _same = ProjectLook::new(project);
    project
        .timelines
        .values()
        .filter_map(|timeline| {
            let video = timeline
                .videos()
                .iter()
                .filter_map(|id| {
                    let path = asset_path(project, *id).ok()?;
                    let path: &Path = &path;
                    passes_through(project, path)
                        .then(|| header_bit_rate(path, project.settings.standard))
                        .flatten()
                })
                .max()?;
            let sound = match timeline.audio.is_empty() {
                true if timeline.more_video.is_empty() => sound_brought(project, timeline)?,
                true => SoundRate::default(),
                false => sound_beside(project, timeline),
            };
            Some(TimelineRate {
                timeline: timeline.id.0,
                video,
                audio: sound.playing,
                packed: sound.packed,
                subtitles: false,
            })
        })
        .collect()
}

/// What the sound that the one clip of a DVD's `timeline`, whose video goes on it as it is, brings along takes while it
/// plays. M6.1037: converted, at what it is converted to (PCM when its asset asks for that, 5.1 for more than two
/// channels); it counted as stereo, and that of a transport stream not at all.
fn sound_brought(project: &Project, timeline: &Timeline) -> Option<SoundRate> {
    let path = asset_path(project, timeline.video).ok()?;
    if let Some(sound) = container_ac3(project, &path) {
        return Some(SoundRate::steady(sound.rate));
    }
    match disccraft_transcode::probe_video(&path) {
        Ok(probe) if probe.has_audio => own_sound_rate(project, timeline, f64::INFINITY).ok(),
        _ => Some(SoundRate::default()),
    }
}

/// The picture size of a video that goes on a DVD as it is (an elementary stream, or the video of a program
/// stream): 720 wide, or one of the smaller DVD sizes. `None` when the video would be transcoded; M6.770: also one
/// that does not start as a title does ([`is_passthrough`]).
fn dvd_picture_size(path: &Path, standard: VideoStandard) -> Option<(u16, u16)> {
    static KNOWN: Answers<bool, Option<(u16, u16)>> = Answers::new();
    let look = || Some(dvd_picture_size_in(path, read_head(path)?, standard));
    KNOWN.of(path, is_ntsc(standard), look).flatten()
}

/// [`dvd_picture_size`] of the file `path` that starts with `data`.
fn dvd_picture_size_in(
    path: &Path,
    mut data: Vec<u8>,
    standard: VideoStandard,
) -> Option<(u16, u16)> {
    if disccraft_psmux::demux::is_program_stream(&data) {
        let mut file = fs::File::open(path).ok()?;
        let mut head = Vec::new();
        let limit = u64::try_from(HEAD_BYTES).unwrap_or(u64::MAX);
        disccraft_psmux::demux::demux(&mut file, Some(&mut head), None, Some(limit)).ok()?;
        // M6.783: what its index would have to put together ([`container_video`]), M6.1082: or keep at its times.
        if disccraft_transcode::ts_index::is_in_pieces(path) || crate::demux::is_evened(path) {
            return None;
        }
        data = head;
    } else if !has_passthrough_extension(path) {
        return None;
    }
    if !crate::open_start::starts_a_title(path, &data) {
        return None;
    }
    first_sequence_header_size(&data, standard)
        .or_else(|| variable_mpeg1_fits(path, &data, standard))
}

/// The picture size of an MPEG-1 video marked variable ([`variable_mpeg1_size`]) whose measured rate a DVD
/// carries (M6.362).
fn variable_mpeg1_fits(path: &Path, head: &[u8], standard: VideoStandard) -> Option<(u16, u16)> {
    let size = variable_mpeg1_size(head, standard)?;
    measured_mpeg1_rate(path, standard)
        .filter(|rate| *rate <= crate::source::MPEG1_MAX_BITRATE)
        .map(|_| size)
}

/// Whether the video at `path` goes on the project's disc as it is: it fits ([`fits_as_is`]) and is not transcoded
/// all the same (a DVD quality preset of its own, as Encore transcodes a DVD-compliant asset a preset is picked for).
pub(crate) fn passes_through(project: &Project, path: &Path) -> bool {
    fits_as_is(project, path) && !transcode_forced(project, path)
}

/// Whether the video at `path` would go on the disc transcoded although it fits as it is, by its first pictures: its asset
/// has a setting of its own for the disc's kind (a DVD or a Blu-ray quality preset; Encore's "Don't Transcode" is no
/// setting), or M6.994: its pictures change where a title plays it ([`plays_other_kinds`]).
pub(crate) fn transcode_forced(project: &Project, path: &Path) -> bool {
    remembered(project, "transcodeForced", path, || {
        transcode_forced_now(project, path)
    })
}

/// [`transcode_forced`], found now.
fn transcode_forced_now(project: &Project, path: &Path) -> bool {
    let has_own = |asset: &disccraft_project::Asset| match project.settings.kind {
        DiscKind::Dvd => asset.transcode_kbps.is_some(),
        DiscKind::BluRay => asset.bluray_transcode.is_some(),
    };
    let has_preset = match crate::project_look::plays_of(project) {
        Some(plays) => {
            let mut assets = plays.assets(path).iter();
            assets.any(|asset| project.assets.get(asset).is_some_and(has_own))
        }
        None => project
            .assets
            .values()
            .any(|asset| asset.media_file().as_ref() == path && has_own(asset)),
    };
    has_preset || plays_other_kinds(project, path)
}

/// The parts of the video at `path` that the titles play: how each clip of it is trimmed, and all of it where it stands in
/// for a chapter (a parental alternative, M13.17).
fn played_parts(project: &Project, path: &Path) -> Vec<ClipTrim> {
    if let Some(plays) = crate::project_look::plays_of(project) {
        return plays.parts(path);
    }
    crate::project_look::walked();
    let is_it = |video: &AssetId| {
        let asset = project.assets.get(video);
        asset.is_some_and(|asset| asset.media_file().as_ref() == path)
    };
    let mut parts = Vec::new();
    for timeline in project.timelines.values() {
        for (clip, video) in timeline.videos().iter().enumerate() {
            if is_it(video) {
                parts.push(timeline.video_trim(clip));
            }
        }
        let alternatives = timeline.parental_chapters.iter();
        let alternatives = alternatives.filter(|chapter| is_it(&chapter.alternative));
        parts.extend(alternatives.map(|_| ClipTrim::default()));
    }
    parts
}

/// M6.994: whether a title plays pictures of the video at `path` that are of another size, shape, rate or scan than its first
/// ones ([`disccraft_transcode::other_kinds`]): a disc says what a title's pictures are once, for all of them. They are
/// transcoded then, each shown in its own shape. A title whose clip is trimmed to the first ones takes them as they are.
#[must_use]
pub fn plays_other_kinds(project: &Project, path: &Path) -> bool {
    remembered(project, "playsOtherKinds", path, || {
        plays_other_kinds_now(project, path)
    })
}

/// [`plays_other_kinds`], found now.
fn plays_other_kinds_now(project: &Project, path: &Path) -> bool {
    let parts = played_parts(project, path);
    // (The file is not looked into when no title plays it.)
    if parts.is_empty() {
        return false;
    }
    let others = disccraft_transcode::other_kinds(path);
    let rate = project.settings.frame_rate();
    let half = rate.tick_of(1).seconds() / 2.0;
    let time = |frame: u32| rate.tick_of(i64::from(frame)).seconds();
    parts.iter().any(|trim| {
        let end = trim.end.map_or(f64::INFINITY, time) - half;
        let start = time(trim.start) + half;
        others.iter().any(|(from, to)| *from < end && start < *to)
    })
}

/// M6.839: whether a 4:3 title plays the 16:9 video at `path`, or a 16:9 title the 4:3 one: it is transcoded with black
/// bars, as any other video is. As it is it would only say the title's shape ([`with_display_aspect`]) and fill its
/// frame, its picture too tall or too wide. The shape Interpret Footage gives the video is its shape here, so one whose
/// file says the wrong one goes on as it is once that is set. (Of SD video: on an HD Blu-ray the frame's size is the
/// shape.)
fn has_another_shape(project: &Project, path: &Path) -> bool {
    remembered(project, "hasAnotherShape", path, || {
        has_another_shape_now(project, path)
    })
}

/// [`has_another_shape`], found now.
fn has_another_shape_now(project: &Project, path: &Path) -> bool {
    let mut shapes = timelines_playing(project, path)
        .into_iter()
        .map(|timeline| timeline.wide(&project.settings))
        .peekable();
    // (The file is not looked into when no title plays it.)
    if shapes.peek().is_none() {
        return false;
    }
    disccraft_transcode::probe_video(path).is_ok_and(|video| shapes.any(|wide| wide != video.wide))
}

/// M6.1722: the timelines of `project` one of whose clips is the video at `path`, in their order: while the project is
/// looked at, those that the clips of each file found once say ([`crate::project_look::Plays::clip_timelines`]), else by
/// asking each timeline ([`plays`]). Each video asked each timeline (of 1,000 videos, a million times its path found among
/// the files of the clips: half the time of a DVD's transcode status).
fn timelines_playing<'p>(project: &'p Project, path: &Path) -> Vec<&'p Timeline> {
    match crate::project_look::plays_of(project) {
        Some(plays) => (plays.clip_timelines(path).into_iter())
            .filter_map(|id| project.timelines.get(&id))
            .collect(),
        None => (project.timelines.values())
            .filter(|timeline| plays(project, timeline, path))
            .collect(),
    }
}

#[cfg(test)]
thread_local! {
    /// M6.1722: how many times this thread asked whether a timeline plays a file ([`plays`]).
    static TIMELINES_ASKED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Whether one of `timeline`'s clips is the video at `path`.
fn plays(project: &Project, timeline: &Timeline, path: &Path) -> bool {
    #[cfg(test)]
    TIMELINES_ASKED.set(TIMELINES_ASKED.get().saturating_add(1));
    // (Of the project's own timeline.)
    let own = project.timelines.get(&timeline.id);
    if own.is_some_and(|own| std::ptr::eq(own, timeline))
        && let Some(plays) = crate::project_look::plays_of(project)
    {
        return plays.in_timeline(path, timeline.id);
    }
    crate::project_look::walked();
    timeline.videos().iter().any(|video| {
        project
            .assets
            .get(video)
            .is_some_and(|asset| asset.media_file().as_ref() == path)
    })
}

/// Whether the video of asset `asset` goes on the project's disc as it is: it fits ([`video_fits_as_is`]) and no preset
/// of its own transcodes it all the same; `false` for an asset that is not there.
#[must_use]
pub fn asset_goes_as_is(project: &Project, asset: AssetId) -> bool {
    project.assets.get(&asset).is_some_and(|found| {
        video_fits_as_is(project, asset) && !transcode_forced(project, &found.media_file())
    })
}

/// Whether video asset `asset` fits the project's disc as it is (so its setting may be "Don't Transcode", or a
/// preset that transcodes it all the same): an SD stream, or on an HD Blu-ray video of the disc's format.
#[must_use]
pub fn video_fits_as_is(project: &Project, asset: AssetId) -> bool {
    video_fits_disc(project, asset, project.settings.kind)
}

/// Whether video asset `asset` would fit a disc of `kind` as it is, with the project's TV standard and Blu-ray
/// format: on a DVD an MPEG-2 stream of a DVD picture size; on an HD Blu-ray video of its format; on an SD
/// Blu-ray a 720-wide MPEG-2 stream.
#[must_use]
pub fn video_fits_disc(project: &Project, asset: AssetId, kind: DiscKind) -> bool {
    let Some(found) = project
        .assets
        .get(&asset)
        .filter(|found| found.kind == AssetKind::Video)
    else {
        return false;
    };
    let media = found.media_file();
    let path: &Path = &media;
    let standard = project.settings.standard;
    match kind {
        DiscKind::Dvd => is_dvd_video(path, standard) && dvd_misfit(project, path).is_none(),
        // In the asset's own HD format (M6.325), else the project's (M6.1321: or the HD one it is kept in on an SD disc).
        DiscKind::BluRay => {
            video_fits_bluray_as(project, asset, crate::asset_bd_video(project, asset))
        }
    }
}

/// Whether video asset `asset` would fit a Blu-ray title in `video` as it is (the Transcode Settings dialog asks
/// for a format being chosen, M6.325): an SD format takes a 720-wide MPEG-2 stream of the TV standard.
#[must_use]
pub fn video_fits_bluray_as(project: &Project, asset: AssetId, video: BdVideo) -> bool {
    video_fits_bluray_but_for_kinds(project, asset, video)
        && project
            .assets
            .get(&asset)
            .is_some_and(|found| !plays_other_kinds(project, &found.media_file()))
}

/// M6.1674: [`video_fits_bluray_as`] but for whether a title plays pictures of the video that are of another kind than its
/// first ones ([`plays_other_kinds`]): a file is looked through for that (each key picture, M6.1503: a minute and more on a
/// slow drive) only when it would go on as it is otherwise. (It looked through MP4 and Matroska files that are converted
/// all the same, as the status's tooltip asked why.)
#[must_use]
pub fn video_fits_bluray_but_for_kinds(project: &Project, asset: AssetId, video: BdVideo) -> bool {
    let Some(found) = project
        .assets
        .get(&asset)
        .filter(|found| found.kind == AssetKind::Video)
    else {
        return false;
    };
    let media = found.media_file();
    match crate::BdVideoFormat::of_video(video) {
        Some(format) => fits_bd_title(project, &media, format),
        None => {
            video_passes_through(&media, project.settings.standard)
                && !has_another_shape(project, &media)
                && gops::bd_mpeg2_long_gop(project, &media).is_none()
                && buffers::bd_player_misfit(project, &media).is_none()
        }
    }
}

/// M6.1317: whether the video at `path` goes on a Blu-ray title of `format` as it is: H.264 that the disc carries, or MPEG-2 of
/// the format with no GOP longer than a second ([`gops::bd_mpeg2_long_gop`]); M6.1334: either asking a decoder for no more
/// than its level allows ([`buffers::bd_big_buffer`]; M6.1349: H.264 that needs no more than a player has goes on as it is).
/// M6.1361: and H.264 that plays right as it is ([`buffers::bd_player_misfit_in`]).
pub(crate) fn fits_bd_title(project: &Project, path: &Path, format: crate::BdVideoFormat) -> bool {
    (crate::h264_fits_bd(path, format)
        || (crate::mpeg2_fits_bd(path, format) && gops::bd_mpeg2_long_gop(project, path).is_none()))
        && buffers::bd_player_misfit_in(project, path, Some(format)).is_none()
}

/// Why video that a Blu-ray title in its format takes otherwise is converted for one ([`bd_misfit`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BdMisfit {
    /// M6.1317: MPEG-2 with a GOP longer than a second: its longest one, all of the file counted.
    LongGop(BdLongGop),
    /// M6.1334: its headers ask a decoder for more than its level allows.
    Buffer(crate::BdBuffer),
    /// M6.1361: H.264 of which a decoder keeps more frames than it says or its level allows ([`crate::H264Misfit::Frames`]).
    Frames {
        /// The frames kept, the first time there are too many.
        kept: u32,
        /// The most it may keep.
        room: u32,
    },
    /// M6.1361: H.264 whose own messages say times it cannot be decoded at, which DiscCraft cannot write anew
    /// ([`crate::H264Misfit::Times`]).
    Times,
}

/// Why video asset `asset`, which a Blu-ray title in its format takes otherwise, is converted for one: M6.1317, MPEG-2's GOP
/// longer than a second; M6.1334, MPEG-2's or H.264's buffer over its level's. `None` when it goes on as it is, or is other
/// video.
#[must_use]
pub fn bd_misfit(project: &Project, asset: AssetId) -> Option<BdMisfit> {
    let found = project.assets.get(&asset);
    let media = found
        .filter(|found| found.kind == AssetKind::Video)?
        .media_file();
    let format = crate::BdVideoFormat::of_video(crate::asset_bd_video(project, asset));
    let (fits, mpeg2) = match format {
        Some(format) => {
            let mpeg2 = crate::mpeg2_fits_bd(&media, format);
            (mpeg2 || crate::h264_fits_bd(&media, format), mpeg2)
        }
        None => (
            video_passes_through(&media, project.settings.standard),
            true,
        ),
    };
    if !fits {
        return None;
    }
    if let Some(gop) = mpeg2
        .then(|| gops::bd_mpeg2_long_gop(project, &media))
        .flatten()
    {
        return Some(BdMisfit::LongGop(gop));
    }
    buffers::bd_player_misfit_in(project, &media, format)
}

/// Whether the video at `path` is a DVD's by its first pictures: an elementary stream, or the MPEG-2 of a program or
/// transport stream, that fits `standard`. A DVD takes the smaller DVD picture sizes too (704x480, 352x480, 352x240 and
/// their 576 / 288 line counterparts); a Blu-ray's SD video is 720 wide only.
fn is_dvd_video(path: &Path, standard: VideoStandard) -> bool {
    video_passes_through(path, standard) || dvd_picture_size(path, standard).is_some()
}

/// M6.1122: whether the pictures of the video at `path`, which fits a DVD by its first ones, are 720 wide, as converted ones
/// are, and MPEG-2 frames, not fields coded as pictures: GOPs of it can be converted alone.
fn has_whole_frames(path: &Path, standard: VideoStandard) -> bool {
    static KNOWN: Answers<bool, bool> = Answers::new();
    let look = || {
        let mut data = read_head(path)?;
        if disccraft_psmux::demux::is_program_stream(&data) {
            let mut file = fs::File::open(path).ok()?;
            let mut head = Vec::new();
            let limit = u64::try_from(HEAD_BYTES).unwrap_or(u64::MAX);
            disccraft_psmux::demux::demux(&mut file, Some(&mut head), None, Some(limit)).ok()?;
            data = head;
        } else if !has_passthrough_extension(path) {
            // (Of a transport stream's index; it has frame pictures only.)
            return Some(container_video(path, standard)?.size?.0 == 720);
        }
        let (width, _) = first_sequence_header_size(&data, standard)?;
        Some(width == 720 && crate::demux::first_picture_structure(&data) == Some(3))
    };
    KNOWN.of(path, is_ntsc(standard), look).unwrap_or(false)
}

/// Why a video that is a DVD's by its first pictures is converted for the disc all the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DvdMisfit {
    /// It is 4:3 on a 16:9 title, or the other way round (M6.839).
    Shape,
    /// Its pictures change on the way ([`plays_other_kinds`], M6.994).
    Changes,
    /// It has a GOP longer than DVD-Video allows (M6.1033).
    LongGop(LongGop),
    /// Such a GOP no longer plays, but a clip was cut inside another one while the video was converted for it.
    Cut,
}

impl DvdMisfit {
    /// The reason in a word, for a program.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Shape => "shape",
            Self::Changes => "changes",
            Self::LongGop(_) => "longGop",
            Self::Cut => "cut",
        }
    }
}

/// Says what does not fit, to follow the video's name.
impl std::fmt::Display for DvdMisfit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Shape => write!(f, "has another shape than a timeline that plays it"),
            Self::Changes => write!(
                f,
                "changes its picture size, shape, frame rate or scanning on the way"
            ),
            Self::LongGop(gop) => write!(
                f,
                "has a GOP of {} frames at frame {}, more than the {} a DVD allows",
                gop.frames(),
                gop.start,
                gop.most_frames()
            ),
            Self::Cut => write!(f, "is cut inside a GOP"),
        }
    }
}

/// What keeps the video at `path`, a DVD's by its first pictures ([`is_dvd_video`]), from going on a DVD as it is in the
/// titles that play it.
fn dvd_misfit(project: &Project, path: &Path) -> Option<DvdMisfit> {
    remembered(project, "dvdMisfit", path, || dvd_misfit_now(project, path))
}

/// [`dvd_misfit`], found now.
fn dvd_misfit_now(project: &Project, path: &Path) -> Option<DvdMisfit> {
    if has_another_shape(project, path) {
        Some(DvdMisfit::Shape)
    } else if plays_other_kinds(project, path) {
        Some(DvdMisfit::Changes)
    } else {
        gops::misfit(project, path)
    }
}

/// Why video asset `asset`, MPEG-2 that a DVD would take by its first pictures, is converted for one; `None` when it goes
/// there as it is, or is other video. (A quality preset of its own converts it whatever it is.)
#[must_use]
pub fn dvd_mismatch(project: &Project, asset: AssetId) -> Option<DvdMisfit> {
    let found = project.assets.get(&asset);
    let media = found
        .filter(|found| found.kind == AssetKind::Video)?
        .media_file();
    is_dvd_video(&media, project.settings.standard)
        .then(|| dvd_misfit(project, &media))
        .flatten()
}

/// The videos of `project`'s titles that are converted for its DVD for nothing but a GOP longer than DVD-Video allows
/// (M6.1033), each with its longest one. One with a quality preset of its own is converted for that.
#[must_use]
pub fn long_gops(project: &Project) -> Vec<(AssetId, DvdMisfit)> {
    if project.settings.kind != DiscKind::Dvd {
        return Vec::new();
    }
    let videos = project.assets.values().filter(|asset| {
        let path = asset.media_file();
        asset.kind == AssetKind::Video
            && asset.transcode_kbps.is_none()
            && !played_parts(project, &path).is_empty()
    });
    videos
        .filter_map(|asset| Some((asset.id, dvd_mismatch(project, asset.id)?)))
        .filter(|(_, misfit)| matches!(misfit, DvdMisfit::LongGop(_)))
        .collect()
}

/// Whether the video at `path` fits the project's disc as it is.
pub(crate) fn fits_as_is(project: &Project, path: &Path) -> bool {
    let standard = project.settings.standard;
    match project.settings.kind {
        DiscKind::Dvd => is_dvd_video(path, standard) && dvd_misfit(project, path).is_none(),
        // In the titles that play it (M6.839). M6.1317: MPEG-2 with a GOP longer than a second is converted; M6.1334: and
        // video whose headers ask a decoder for more than its level allows.
        DiscKind::BluRay => {
            video_passes_through(path, standard)
                && !(project.settings.bd_video.is_sd() && has_another_shape(project, path))
                && gops::bd_mpeg2_long_gop(project, path).is_none()
                && buffers::bd_player_misfit(project, path).is_none()
        }
    }
}

/// Compute a 16 hex digit cache key for a transcode (`wide`: the title's aspect, and `gop_starts`: the frames its
/// GOPs must start at; both part of the output).
fn cache_key(
    project: &Project,
    input: &Path,
    budget: &Budget,
    (wide, gop_starts): (bool, &[u64]),
) -> Result<String, DvdError> {
    let seed = cache_seed(project, input, Some(budget), (wide, gop_starts))?;
    Ok(format!("{seed:016x}"))
}

#[cfg(test)]
thread_local! {
    /// M6.1722: how many keys of conversions (and their scans) this thread has made ([`cache_seed`]).
    static SEEDS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// M6.756: the cache file of one-pass VBR's scan of a transcode ([`TranscodeOptions::scan_file`]): `<`[`scan_key`]`>.scan`.
/// `None` for the other rate modes, which make no scan.
fn scan_file(
    project: &Project,
    input: &Path,
    cache_dir: &Path,
    (wide, gop_starts): (bool, &[u64]),
) -> Result<Option<PathBuf>, DvdError> {
    if rate_mode(project, input) != disccraft_transcode::RateMode::Vbr {
        return Ok(None);
    }
    let key = scan_key(project, input, (wide, gop_starts))?;
    Ok(Some(crate::cache::file(cache_dir, &format!("{key}.scan"))))
}

/// M6.756: the cache key of one-pass VBR's scan of a transcode: as the transcode's ([`cache_key`]) but for its bit
/// rates, so that a transcode at another rate reads the scan instead of decoding the source once more to make it.
fn scan_key(
    project: &Project,
    input: &Path,
    (wide, gop_starts): (bool, &[u64]),
) -> Result<String, DvdError> {
    let seed = cache_seed(project, input, None, (wide, gop_starts))?;
    Ok(format!("{:016x}", fnv1a64(b"scan", seed)))
}

/// `seed` with what converts clips joined by copying (`input`) otherwise than before (M6.1199: and MPEG-2 counted by
/// the fields of its pictures).
fn joined_seed(input: &Path, mut seed: u64) -> u64 {
    // M6.1019: clips joined by copying were converted with their pictures evenly spread over the file.
    if disccraft_transcode::is_joined_apart(input) {
        seed = fnv1a64(b"joined apart", seed);
    }
    // M6.1191: and where one starts on the last picture of the one before, a frame longer at each such place.
    if disccraft_transcode::was_counted_over_joints(input) {
        seed = fnv1a64(b"counted over joints", seed);
    }
    // M6.1199: MPEG-2 a field off the fields of its pictures, or without an open GOP's leading pictures.
    if disccraft_transcode::is_counted_by_its_fields(input) {
        seed = fnv1a64(b"counted by its fields", seed);
    }
    seed
}

/// What `cache_seed` adds to `seed` of how the video of `input` is coded: the way the rate is kept, film, quality,
/// rendering and (M6.1322) its own GOP. Each leaves the keys as they were at DiscCraft's own.
fn coding_seed(project: &Project, input: &Path, mut seed: u64) -> u64 {
    // Two passes or a constant rate make another stream (one-pass VBR leaves the older keys as they were).
    match rate_mode(project, input) {
        disccraft_transcode::RateMode::Vbr => {}
        disccraft_transcode::RateMode::Vbr2Pass => seed = fnv1a64(b"vbr2pass", seed),
        disccraft_transcode::RateMode::Cbr => seed = fnv1a64(b"cbr", seed),
    }
    // Film (23.976 by 3:2 pulldown) makes another stream (the keys of the others stay as they were).
    if film_of(project, input) {
        seed = fnv1a64(b"film", seed);
    }
    // A lower quality (Encore's "Low quality" presets) makes another stream (the best leaves the keys as they were).
    let quality = quality_of(project, input);
    if quality != disccraft_transcode::BEST_QUALITY {
        seed = fnv1a64(format!("quality:{quality}").as_bytes(), seed);
    }
    // So do Encore's rendering checkboxes (both off leaves the keys as they were).
    let rendering = rendering_of(project, input);
    if rendering.max_quality {
        seed = fnv1a64(b"max-render-quality", seed);
    }
    if rendering.frame_blend {
        seed = fnv1a64(b"frame-blend", seed);
    }
    // M6.1322: so do an asset's own GOP's M of 2 and its N (DiscCraft's own, M 3, leaves the keys as they were).
    // M6.1340: and its M of 4 to 8.
    let gop = gop_of(project, input);
    match gop.m {
        Some(m) if m < 3 => seed = fnv1a64(b"gop-m:2", seed),
        Some(m) if m > 3 => seed = fnv1a64(format!("gop-m:{m}").as_bytes(), seed),
        _ => {}
    }
    if let Some(n) = gop.n {
        seed = fnv1a64(format!("gop-n:{n}").as_bytes(), seed);
    }
    // M6.1332: so does an asset's own field order (Automatic, and any of film, leaves the keys as they were).
    if let Some(order) = field_order_of(project, input).filter(|_| !film_of(project, input)) {
        seed = fnv1a64(format!("fields:{}", order.id()).as_bytes(), seed);
    }
    // M6.1393: and the last picture held after the pictures (a movie as long as it is to the end leaves them as they were).
    if let Some(end) = held_to(project, input) {
        seed = fnv1a64(format!("held to:{end}").as_bytes(), seed);
    }
    seed
}

/// The hash of a transcode's source and settings ([`cache_key`]); without its bit rates when `budget` is `None`.
fn cache_seed(
    project: &Project,
    input: &Path,
    budget: Option<&Budget>,
    (wide, gop_starts): (bool, &[u64]),
) -> Result<u64, DvdError> {
    #[cfg(test)]
    SEEDS.set(SEEDS.get().saturating_add(1));
    // At the asset's own bit rate (M6.251), also when asked for the file alone (its transcode status).
    let budget = budget.map(|budget| {
        crate::project_look::assets_of(project, input)
            .into_iter()
            .find_map(|id| fixed_video_bitrate(project, id))
            .map_or(*budget, |fixed| Budget {
                video_bitrate: fixed.min(budget.max_average),
                ..*budget
            })
    });
    let metadata =
        disccraft_transcode::document_metadata(input).map_err(|err| crate::io_error(input, err))?;
    let (secs, nanos) = modified_time(&metadata)?;
    let path = absolute_path_string(input);

    let mut seed = fnv1a64(path.as_bytes(), FNV_OFFSET);
    seed = fnv1a64(metadata.len().to_string().as_bytes(), seed);
    seed = fnv1a64(secs.to_string().as_bytes(), seed);
    seed = fnv1a64(nanos.to_string().as_bytes(), seed);
    seed = fnv1a64(standard_tag(project.settings.standard).as_bytes(), seed);
    if let Some(budget) = budget {
        seed = fnv1a64(budget.video_bitrate.to_string().as_bytes(), seed);
        seed = fnv1a64(budget.max_bitrate.to_string().as_bytes(), seed);
        // M6.1328: so does a least rate of its own, at what the encoder keeps (no more than the target); not the scan's.
        let least = min_rate_of(project, input).min(budget.video_bitrate);
        if least > 0 && rate_mode(project, input) != disccraft_transcode::RateMode::Cbr {
            seed = fnv1a64(format!("min:{least}").as_bytes(), seed);
        }
    }
    seed = fnv1a64(if wide { b"16:9" } else { b"4:3" }, seed);
    seed = coding_seed(project, input, seed);
    // Interpret Footage: pixels of another shape make another picture (the keys of the others stay as they were).
    if let Some((width, height)) = disccraft_transcode::chosen_pixel_aspect(input) {
        seed = fnv1a64(format!("par:{width}:{height}").as_bytes(), seed);
    }
    // Only a video with chapters past its start has GOP starts: the keys of the others stay as they were.
    if !gop_starts.is_empty() {
        let frames: Vec<String> = gop_starts.iter().map(u64::to_string).collect();
        seed = fnv1a64(format!("gop:{}", frames.join(",")).as_bytes(), seed);
    }
    seed = misread_sound_seed(
        input,
        shown_otherwise_seed(input, leading_seed(input, seed)),
    );
    // M6.772: H.264 coded as fields was converted at the wrong speed before it was counted in frames.
    if disccraft_transcode::codes_fields_apart(input) {
        seed = fnv1a64(b"field pairs", seed);
    }
    // M6.773: an MPEG-2 stream of 23.976 or 59.94 frames a second was converted with its pictures at the wrong times.
    if disccraft_transcode::is_mpeg2_of_broken_frames(input) {
        seed = fnv1a64(b"broken frames", seed);
    }
    // M6.776: recordings joined end to end were converted with one's pictures between another's.
    if disccraft_transcode::ts_index::is_joined(input) {
        seed = fnv1a64(b"joined", seed);
    }
    // M6.777: a stream with pictures missing, or damaged, was converted with the others at the wrong times.
    if disccraft_transcode::has_lost_pictures(input) {
        seed = fnv1a64(b"lost pictures", seed);
    }
    seed = joined_seed(input, seed);
    // M6.783: one that stops in the middle of a picture was converted up to that one.
    if disccraft_transcode::ends_in_a_picture(input) {
        seed = fnv1a64(b"cut end", seed);
    }
    seed = fields_seed(project, input, seed);
    // M6.790: interlaced video with more than 8-bit 4:2:0 was converted with its two fields' colours moved towards one
    // another, or scaled a field at a time.
    if disccraft_transcode::is_interlaced_with_full_chroma(input) {
        seed = fnv1a64(b"full chroma", seed);
    }
    // M6.794: interlaced ProRes, DNxHD, FFV1, … was converted as progressive video, its two fields mixed, and some
    // progressive video (FFV1, HEVC, …) as interlaced video.
    if disccraft_transcode::fields_were_misread(input) {
        seed = fnv1a64(b"container fields", seed);
    }
    // M6.799: the fields of some H.264 (its order counts against its `pic_struct`) were taken the wrong way round.
    if disccraft_transcode::fields_were_swapped(input) {
        seed = fnv1a64(b"swapped fields", seed);
    }
    // M6.836: a picture between black bars at its left and right (4:3 on a 16:9 title, an upright one) was too narrow.
    if disccraft_transcode::was_drawn_narrow(
        input,
        transcode_standard(project.settings.standard),
        wide,
    ) {
        seed = fnv1a64(b"side bars", seed);
    }
    // M6.1279: the picture lies in the middle 704 of the frame's 720 pixels (it was drawn over all of them); M6.1282: in
    // the middle 702 on PAL.
    if disccraft_transcode::moved_by_the_active_width(
        input,
        transcode_standard(project.settings.standard),
        wide,
    ) {
        seed = fnv1a64(active_width_tag(project.settings.standard).as_bytes(), seed);
    }
    // M6.1307: the picture's width is to the nearest two pixels (a 4:3 one on PAL 702 from pixel 9, it was 704 from 8).
    if disccraft_transcode::placed_in_twos(
        input,
        transcode_standard(project.settings.standard),
        wide,
    ) {
        seed = fnv1a64(b"width in twos", seed);
    }
    // M6.1385: the pictures of another size than the first ones (HD after SD) were drawn with the first ones' pixels.
    if disccraft_transcode::drew_others_with_its_pixels(input) {
        seed = fnv1a64(b"others' own pixels", seed);
    }
    // M6.951: scaled without "Use Maximum Render Quality", the pictures came out a little dark.
    if !rendering_of(project, input).max_quality
        && disccraft_transcode::is_resized(
            input,
            transcode_standard(project.settings.standard),
            wide,
        )
    {
        seed = fnv1a64(b"whole levels", seed);
    }
    // M6.838: the first picture was the one before the file's cut.
    if disccraft_transcode::started_before_its_cut(input) {
        seed = fnv1a64(b"cut start", seed);
    }
    seed = wrong_times_seed(project, input, seed);
    seed = end_seed(project, input, seed);
    seed = fnv1a64(CACHE_VERSION.as_bytes(), seed);
    Ok(seed)
}

/// A video whose pictures were taken at the wrong times is made again (the keys of the others stay as they were).
fn wrong_times_seed(project: &Project, input: &Path, seed: u64) -> u64 {
    let mut seed = seed;
    // M6.813: the pictures of a Matroska file of nearly the disc's rate were chosen by their rounded times.
    let rate = if film_of(project, input) {
        (24_000, 1001)
    } else {
        disc_rate(project.settings.standard)
    };
    if disccraft_transcode::times_are_rounded(input, rate) {
        seed = fnv1a64(b"rounded times", seed);
    }
    // M6.1789: pictures that start just after the disc's were all shown one of its late.
    if disccraft_transcode::starts_just_after_a_disc_picture(input, rate) {
        seed = fnv1a64(b"nearest pictures", seed);
    }
    // M6.814: film with 3:2 pulldown was made with its pictures at the wrong times.
    if disccraft_transcode::film_is_pulled_down(input, rate) {
        seed = fnv1a64(b"pulled down", seed);
    }
    // M6.1184: and film whose stream says times of pictures a field before their own was made with those early.
    if disccraft_transcode::film_says_times_too_soon(input) {
        seed = fnv1a64(b"times too soon", seed);
    }
    // M6.1195: and so was that of an MP4 whose pictures are timed for two and three fields of 59.94.
    if disccraft_transcode::mp4_film_is_in_fields(input, rate) {
        seed = fnv1a64(b"film in fields", seed);
    }
    seed
}

/// A video whose pictures or fields are given to the disc's fields one by one is made again where they were given to its
/// frames.
fn fields_seed(project: &Project, input: &Path, seed: u64) -> u64 {
    let mut seed = seed;
    let is_film = film_of(project, input);
    let blends = rendering_of(project, input).frame_blend;
    let rate = if is_film {
        (24_000, 1001)
    } else {
        disc_rate(project.settings.standard)
    };
    // M6.1148: film in a file of more pictures (24p or 25p in 50p, …; M6.1154: in 59.94i) was converted with some of its
    // pictures twice and others left out.
    if !blends && disccraft_transcode::has_film_in_more_pictures(input, rate, !is_film) {
        seed = fnv1a64(b"film in more pictures", seed);
        // M6.1195: and some of its first pictures were the file's at their times.
        if disccraft_transcode::film_is_told_late(input) {
            seed = fnv1a64(b"film from its start", seed);
        }
    }
    if is_film {
        // M6.956: interlaced video made film was mixed whole frames at a time, two moments in each, with frame blending.
        if blends && disccraft_transcode::is_interlaced(input) {
            seed = fnv1a64(b"mixed moments", seed);
        }
        return seed;
    }
    // M6.785: progressive video of about twice the disc's frames was converted with every second one.
    if disccraft_transcode::has_a_frame_a_field(input, rate) {
        seed = fnv1a64(b"a frame a field", seed);
    }
    // M6.955: film and other progressive video of another rate was converted a whole frame at a time, one of its pictures
    // in a few shown twice as long as the others.
    if disccraft_transcode::is_paced_by_fields(input, rate) {
        seed = fnv1a64(b"by fields", seed);
    }
    // M6.956: interlaced video of another rate was converted one moment a frame, half of them left out.
    if disccraft_transcode::has_moments_of_another_rate(input, rate) {
        seed = fnv1a64(b"moments", seed);
    }
    // M6.1316: on an NTSC SD Blu-ray the fields made of pictures of their own times were the top one first; M6.1319: on
    // a DVD those made of a progressive source's pictures.
    if disccraft_transcode::makes_its_fields_bottom_first(input, rate, made_fields(project)) {
        seed = fnv1a64(b"made bottom first", seed);
    }
    seed
}

/// A video that ended at the wrong place is made again where it plays to its end.
fn end_seed(project: &Project, input: &Path, seed: u64) -> u64 {
    let mut seed = seed;
    if !plays_to_its_end(project, input) {
        return seed;
    }
    // M6.827: the last pictures of an MP4 that holds them back were left out, which a clip that does not stop before
    // them shows.
    if disccraft_transcode::seconds_without_the_last_pictures(input).is_some() {
        seed = fnv1a64(b"last pictures", seed);
    }
    // M6.859: the last picture of an AVI was held for as long as its sound ran on.
    if disccraft_transcode::seconds_with_the_sound_after(input).is_some() {
        seed = fnv1a64(b"held picture", seed);
    }
    seed
}

/// Whether the video at `path` plays to its end somewhere: a timeline's clip of it has no out point, or it is on no
/// timeline.
fn plays_to_its_end(project: &Project, path: &Path) -> bool {
    let mut ends = project.timelines.values().flat_map(|timeline| {
        timeline
            .videos()
            .into_iter()
            .enumerate()
            .filter(|(_, video)| {
                project
                    .assets
                    .get(video)
                    .is_some_and(|asset| asset.media_file().as_ref() == path)
            })
            .map(|(clip, _)| timeline.video_trim(clip).end)
            .collect::<Vec<_>>()
    });
    match ends.next() {
        None => true,
        Some(first) => first.is_none() || ends.any(|end| end.is_none()),
    }
}

/// M6.769: a file that starts with pictures that are not shown (an open GOP's leading ones) starts at their time, so
/// its picture and its sound are made again (the keys of the others stay as they were).
fn leading_seed(input: &Path, seed: u64) -> u64 {
    if disccraft_transcode::starts_with_unshown_pictures(input) {
        fnv1a64(b"leading", seed)
    } else {
        seed
    }
}

/// A video whose pictures are shown otherwise than by their numbers alone, which were converted as they are coded:
/// mirrored (M6.959), in HDR or wide colours (M6.1096), in HDR of more light than most (M6.1123), or MPEG-1 with its
/// chroma between two pixels (M6.1500).
fn shown_otherwise_seed(input: &Path, seed: u64) -> u64 {
    let mut seed = seed;
    if disccraft_transcode::is_mirrored(input) {
        seed = fnv1a64(b"mirrored", seed);
    }
    if disccraft_transcode::has_wide_colours(input) {
        seed = fnv1a64(b"wide colours", seed);
    }
    if disccraft_transcode::is_bright_film(input) {
        seed = fnv1a64(b"bright film", seed);
    }
    // M6.1513: the fields of an interlaced film of HDR or wide colours had their colours mixed.
    if disccraft_transcode::has_wide_fields(input) {
        seed = fnv1a64(b"wide fields", seed);
    }
    if disccraft_transcode::has_chroma_between(input) {
        seed = fnv1a64(b"chroma between", seed);
    }
    // M9.182: the media readers read a stream's full range over its box's studio range, and ProRes's own primaries.
    if disccraft_transcode::colours_read_otherwise(input) {
        seed = fnv1a64(b"colours read otherwise", seed);
    }
    seed
}

/// The sound of a file that was read wrong is made again (the keys of the others stay as they were).
fn misread_sound_seed(input: &Path, seed: u64) -> u64 {
    let mut seed = seed;
    // M6.825: that of an MP4 or M4A file above 65535 Hz was read at the wrong rate.
    if disccraft_transcode::sound_was_misread(input) {
        seed = fnv1a64(b"sound rate", seed);
    }
    // M9.182: AAC whose configuration lists other channels than its sample entry says was read with the entry's.
    if disccraft_transcode::channels_read_otherwise(input) {
        seed = fnv1a64(b"channels read otherwise", seed);
    }
    // M6.850: channels other than those of the common layouts went to other speakers than their own.
    if disccraft_transcode::channels_were_misplaced(input) {
        seed = fnv1a64(b"speakers", seed);
    }
    // M6.853: Dolby Digital of more than two channels decoded from a file of its own became stereo.
    if disccraft_transcode::surrounds_were_folded(input) {
        seed = fnv1a64(b"own surrounds", seed);
    }
    // M6.854: sound whose times waver was cut and stretched by them. M6.855: AAC that lists its channels was silent in a
    // transport stream. M6.856: what comes after a change of the channels had them in the wrong places, or was silent.
    if disccraft_transcode::stream_was_misplayed(input) {
        seed = fnv1a64(b"torn", seed);
    }
    // M6.1124: recordings joined end to end with DTS or LPCM of 24 bits were read as if they were one, their pictures too.
    if disccraft_transcode::ts_index::was_read_as_clocked(input) {
        seed = fnv1a64(b"as clocked", seed);
    }
    // M6.1151: that of another programme of the file was taken, and its picture.
    if disccraft_transcode::was_another_programme(input) {
        seed = fnv1a64(b"largest picture", seed);
    }
    // M6.964: that of a CAF file with AAC or MP3 started with the encoder's priming, and lost as much at its end.
    if disccraft_transcode::priming_was_heard(input) {
        seed = fnv1a64(b"primed", seed);
    }
    // M6.1075: that of a MOV with mono tracks had one side of each pair. M6.1108: of six that the file names speakers for, two.
    if disccraft_transcode::has_mono_groups(input) {
        seed = fnv1a64(b"mono pairs", seed);
    }
    if disccraft_transcode::has_named_mono_groups(input) {
        seed = fnv1a64(b"mono speakers", seed);
    }
    // M6.1455: sound that moved to another PID on the way is heard as one (each stream was heard alone).
    if !disccraft_transcode::joined_streams(input).is_empty() {
        seed = fnv1a64(b"moved sound", seed);
    }
    // M6.1792: sound taken out of a recording started with the frame after the one heard at its first picture.
    if disccraft_transcode::sound_start_was_left_out(input) {
        seed = fnv1a64(b"start left out", seed);
    }
    seed
}

/// The disc's frames a second (numerator, denominator).
pub(crate) fn disc_rate(standard: VideoStandard) -> (u32, u32) {
    match standard {
        VideoStandard::Ntsc => (30_000, 1001),
        VideoStandard::Pal => (25, 1),
    }
}

/// Ticks (254,016,000,000 a second) of one frame at the disc's rate: 1001/30000 s for NTSC, 1/25 s for PAL.
fn frame_ticks(standard: VideoStandard) -> u64 {
    match standard {
        VideoStandard::Ntsc => 8_475_667_200,
        VideoStandard::Pal => 10_160_640_000,
    }
}

/// The frame (at the disc's rate) nearest to `ticks` from the start of a title.
pub(crate) fn frame_at(ticks: i64, standard: VideoStandard) -> u64 {
    nearest_frame(ticks, frame_ticks(standard))
}

/// Ticks of one film picture (1001/24000 s), as a film transcode makes them.
const FILM_FRAME_TICKS: u64 = 10_594_584_000;

/// The frame `per_frame` ticks long nearest to `ticks`.
fn nearest_frame(ticks: i64, per_frame: u64) -> u64 {
    u64::try_from(ticks).map_or(0, |ticks| {
        ticks.saturating_add(per_frame / 2) / per_frame.max(1)
    })
}

/// The manual layer break's time in `timeline`, when the disc is a dual-layer DVD (DVD9) and the break is in it.
pub(crate) fn layer_break_time(project: &Project, timeline: &Timeline) -> Option<Tick> {
    project
        .settings
        .layer_break
        .filter(|point| point.timeline == timeline.id)
        .filter(|_| project.settings.capacity == Capacity::Dvd9)
        .map(|point| point.time)
}

/// The output frames where the transcode of video `path` must start a GOP: every chapter that falls in a clip of it on
/// a timeline, and the manual layer break of a dual-layer DVD there (it gets its own cell, so its own GOP), so each
/// chapter's cell begins exactly at its frame (the GOPs otherwise fall every 15 or 12 frames, and a cell would start
/// at the nearest of them); and the in and out points of every trimmed clip of it (M6.409: the clip is cut out of the
/// transcode there). M6.493: in every clip of a timeline, not only its first (a Blu-ray's playlist imported is a
/// timeline of several clips): where a clip starts on the timeline is the gaps and the trimmed lengths of the clips
/// before it, each clip's length as the timeline lays it out (its probe at the disc's rate). Past a clip whose length
/// cannot be read, the chapters fall on the nearest GOP.
fn asset_gop_starts(project: &Project, path: &Path) -> Vec<u64> {
    // A film transcode's pictures are 23.976 a second.
    let film = film_of(project, path);
    marked_frames(project, path, film, &|timeline| {
        cell_marks(project, timeline)
    })
}

/// M6.1122: the frames of the video at `path` where the titles cut it or have a chapter, when it goes on the disc as it is.
fn cut_frames(project: &Project, path: &Path) -> Vec<u64> {
    marked_frames(project, path, false, &|timeline| {
        timeline
            .chapters
            .iter()
            .map(|chapter| chapter.time)
            .collect()
    })
}

/// The frames (of `film`, its pictures) of the video at `path` where its clips are trimmed, and those at the times `marks`
/// says of a timeline that plays it.
fn marked_frames(
    project: &Project,
    path: &Path,
    film: bool,
    marks: &dyn Fn(&Timeline) -> Vec<Tick>,
) -> Vec<u64> {
    // M6.1717: of the timelines that play it, while the project is looked at as a whole (the transcode status of each
    // video went through all of them for the frames its GOPs start at).
    let playing = crate::project_look::plays_of(project).map(|plays| plays.timelines(path));
    if playing.is_none() {
        crate::project_look::walked();
    }
    let frame = frame_ticks(project.settings.standard);
    let per_frame = if film { FILM_FRAME_TICKS } else { frame };
    let ticks_of = |frames: i64| frames.saturating_mul(i64::try_from(frame).unwrap_or(i64::MAX));
    let plays = |video: &AssetId| {
        project
            .assets
            .get(video)
            .is_some_and(|asset| asset.media_file().as_ref() == path)
    };
    let mut frames: Vec<u64> = Vec::new();
    let timelines = project.timelines.values();
    for timeline in timelines.filter(|timeline| {
        playing
            .as_ref()
            .is_none_or(|playing| playing.contains(&timeline.id))
    }) {
        let videos = timeline.videos();
        // The clips up to the last that plays the file are walked (the ones after it do not move it).
        let Some(last) = videos.iter().rposition(plays) else {
            continue;
        };
        let marks = marks(timeline);
        // Where the clip starts on the timeline, in frames.
        let mut at: Option<i64> = Some(0);
        for (index, video) in videos.iter().enumerate().take(last + 1) {
            let trim = timeline.video_trim(index);
            let begin = at.map(|at| at.saturating_add(i64::from(timeline.video_gap(index))));
            let kept = clip_length(project, *video, trim);
            at = begin
                .zip(kept)
                .map(|(begin, kept)| begin.saturating_add(kept));
            if !plays(video) {
                continue;
            }
            let cuts = if film { film_trim(trim) } else { trim };
            frames.extend(
                [Some(cuts.start), cuts.end]
                    .into_iter()
                    .flatten()
                    .map(u64::from),
            );
            let Some(begin) = begin.map(ticks_of) else {
                continue;
            };
            // A time on the timeline is in the file the trimmed frames later, from where the clip starts. M6.1217: of film,
            // the pictures after the clip's first one that are shown up to then (each two fields and a half: film's pictures
            // are shown so from the clip's first one on, [`crate::film_pace`]).
            let end = kept.map(|kept| begin.saturating_add(ticks_of(kept)));
            let after =
                |ticks: i64| nearest_frame(ticks, per_frame).saturating_add(u64::from(cuts.start));
            let mut nearest: Vec<u64> = marks
                .iter()
                .filter(|time| time.0 >= begin && end.is_none_or(|end| time.0 < end))
                .map(|time| after(time.0 - begin))
                .collect();
            nearest.sort_unstable();
            // M6.1117: two chapters may be nearest to one picture: film has fewer than the disc has frames, and a file's own
            // chapters need not be a frame apart.
            let end = cuts
                .end
                .map(u64::from)
                .or_else(|| Some(after(ticks_of(kept?))));
            frames.extend(crate::close_chapters::more_pictures(&nearest, end));
            frames.extend(nearest);
        }
    }
    frames.retain(|frame| *frame > 0);
    frames.sort_unstable();
    frames.dedup();
    frames
}

/// The times on `timeline` where a DVD cell starts, in order: its chapters, and the manual layer break in it (which may be
/// at one of them).
fn cell_marks(project: &Project, timeline: &Timeline) -> Vec<Tick> {
    let chapters = timeline.chapters.iter().map(|chapter| chapter.time);
    let layer_break = layer_break_time(project, timeline);
    let mut marks: Vec<Tick> = chapters.chain(layer_break).collect();
    marks.sort_unstable();
    marks.dedup();
    marks
}

/// How many of the disc's frames the clip of `video` trimmed by `trim` plays, as the timeline lays it out (its probe at
/// the disc's rate). `None` when its length cannot be read.
pub(crate) fn clip_length(
    project: &Project,
    video: AssetId,
    trim: disccraft_project::ClipTrim,
) -> Option<i64> {
    let end = trim
        .end
        .map(i64::from)
        .or_else(|| video_frames(project, video))?;
    Some(end.saturating_sub(i64::from(trim.start)).max(0))
}

/// How many of the disc's frames the whole video `video` is shown for, as a timeline lays it out. `None` when its length
/// cannot be read.
pub(crate) fn video_frames(project: &Project, video: AssetId) -> Option<i64> {
    // (M6.1393: a movie whose last picture is held, as long as it is shown.)
    let seconds = match held_seconds(project, video) {
        Some(seconds) => seconds,
        None => {
            disccraft_transcode::probe_video(&asset_path(project, video).ok()?)
                .ok()?
                .seconds
        }
    };
    // `as` saturates; a clip's length is far inside the range.
    Some((seconds * project.settings.frame_rate().as_f64()).round() as i64)
}

/// M6.1647: the bytes of the black a build joins in front of the clips of `timeline` that have a gap before them
/// ([`black_video`], a GOP at each cell in it: [`marks_in_gaps`]).
pub(crate) fn gap_black_bytes(project: &Project, timeline: &Timeline, counted: BlackAs) -> u64 {
    if !timeline.has_video_gaps() {
        return 0;
    }
    let marks = marks_in_gaps(project, timeline);
    let (standard, wide) = (project.settings.standard, timeline.wide(&project.settings));
    (0..timeline.videos().len())
        .map(|index| (timeline.video_gap(index), marks.get(index)))
        .filter(|(gap, _)| *gap > 0)
        .map(|(gap, marks)| {
            let marks = marks.map_or(&[][..], Vec::as_slice);
            black_bytes((gap, marks), standard, wide, counted)
        })
        .fold(0_u64, u64::saturating_add)
}

/// M6.1703: the GOPs of the black [`gap_black_bytes`] counts ([`black_gops`]).
pub(crate) fn gap_black_gops(project: &Project, timeline: &Timeline) -> u64 {
    if !timeline.has_video_gaps() {
        return 0;
    }
    let marks = marks_in_gaps(project, timeline);
    let standard = project.settings.standard;
    (0..timeline.videos().len())
        .map(|index| (timeline.video_gap(index), marks.get(index)))
        .filter(|(gap, _)| *gap > 0)
        .map(|(gap, marks)| black_gops((gap, marks.map_or(&[][..], Vec::as_slice)), standard))
        .fold(0_u64, u64::saturating_add)
}

/// M6.837: for each clip of `timeline`, the frames of the black in front of it ([`Timeline::video_gap`]) where a cell
/// starts: a chapter there fell on the nearest of the black's GOPs, up to a quarter of a second away. None past a clip
/// whose length cannot be read.
fn marks_in_gaps(project: &Project, timeline: &Timeline) -> Vec<Vec<u32>> {
    if !timeline.has_video_gaps() {
        return Vec::new();
    }
    let standard = project.settings.standard;
    let marks: Vec<u64> = cell_marks(project, timeline)
        .into_iter()
        .map(|time| frame_at(time.0, standard))
        .collect();
    let mut at = Some(0_u64);
    let mut found = Vec::new();
    for (index, video) in timeline.videos().into_iter().enumerate() {
        let gap = u64::from(timeline.video_gap(index));
        let mut here: Vec<u32> = at.map_or_else(Vec::new, |at| {
            marks
                .iter()
                .filter_map(|mark| mark.checked_sub(at))
                .filter(|frame| *frame > 0 && *frame < gap)
                .filter_map(|frame| u32::try_from(frame).ok())
                .collect()
        });
        here.sort_unstable();
        here.dedup();
        found.push(here);
        at = at
            .zip(clip_length(project, video, timeline.video_trim(index)))
            .and_then(|(at, kept)| at.checked_add(gap)?.checked_add(u64::try_from(kept).ok()?));
    }
    found
}

/// The trim `trim` of a clip that is transcoded as film, in the film's pictures. M6.811: at least as many as its frames
/// can be made of (a picture is shown for two or three fields), so a clip of a frame or two is a picture or two.
fn film_trim(trim: disccraft_project::ClipTrim) -> disccraft_project::ClipTrim {
    let frame = frame_ticks(VideoStandard::Ntsc);
    let picture = |at: u32| {
        let ticks = u64::from(at).saturating_mul(frame);
        u32::try_from(nearest_frame(
            i64::try_from(ticks).unwrap_or(i64::MAX),
            FILM_FRAME_TICKS,
        ))
        .unwrap_or(u32::MAX)
    };
    let start = picture(trim.start);
    disccraft_project::ClipTrim {
        start,
        end: trim.end.map(|end| {
            let frames = end.saturating_sub(trim.start);
            let fewest = frames.saturating_mul(2).div_ceil(3);
            picture(end).clamp(
                start.saturating_add(fewest),
                start
                    .saturating_add(frames)
                    .max(start.saturating_add(fewest)),
            )
        }),
    }
}

/// The frames the part of the video `path` that `trim` keeps plays on a timeline: its length at the disc's rate, as the
/// timeline lays it out. `None` when its length cannot be read.
fn clip_frames(project: &Project, path: &Path, trim: disccraft_project::ClipTrim) -> Option<u64> {
    // (M6.1393: a movie whose last picture is held, as long as it is shown.)
    let seconds = match held_at(project, path) {
        Some(seconds) => seconds,
        None => disccraft_transcode::probe_video(path).ok()?.seconds,
    };
    // `as` saturates; a clip's length is far inside the range.
    let whole = (seconds * project.settings.frame_rate().as_f64()).round() as u64;
    let end = trim.end.map_or(whole, |end| u64::from(end).min(whole));
    Some(end.saturating_sub(u64::from(trim.start)))
}

/// The aspect a video asset is transcoded with: the first timeline that plays it (else the disc's).
fn asset_wide(project: &Project, path: &Path) -> bool {
    (timelines_playing(project, path).first()).map_or(project.settings.widescreen, |timeline| {
        timeline.wide(&project.settings)
    })
}

/// Compute a 16 hex digit cache key for an audio transcode.
pub(crate) fn audio_cache_key(input: &Path) -> Result<String, DvdError> {
    let metadata =
        disccraft_transcode::document_metadata(input).map_err(|err| crate::io_error(input, err))?;
    let (secs, nanos) = modified_time(&metadata)?;
    let path = absolute_path_string(input);

    let mut seed = fnv1a64(path.as_bytes(), FNV_OFFSET);
    seed = fnv1a64(metadata.len().to_string().as_bytes(), seed);
    seed = fnv1a64(secs.to_string().as_bytes(), seed);
    seed = fnv1a64(nanos.to_string().as_bytes(), seed);
    seed = fnv1a64(b"audio-lpcm", seed);
    seed = misread_sound_seed(input, leading_seed(input, seed));
    seed = fnv1a64(CACHE_VERSION.as_bytes(), seed);

    Ok(format!("{seed:016x}"))
}

/// Compute a 16 hex digit cache key for a slideshow transcode.
fn slideshow_cache_key(
    project: &Project,
    slideshow: &Slideshow,
    budget: &Budget,
) -> Result<String, DvdError> {
    let mut seed = fnv1a64(b"slideshow", FNV_OFFSET);
    seed = fnv1a64(CACHE_VERSION.as_bytes(), seed);
    // The slide renderer's version (2: M10.6 gave tall slides their right width; 3: M6.320 a DVD-sized still has SD
    // pixels; 4: M6.802 a GOP starts on each slide, and the slides start on the frames of their times; 5: M6.1282 a
    // DVD-sized still that does not say its pixels has square ones, as Encore's; 6: M6.1291 the transitions step as
    // Encore's, Iris Round reaches as far as Encore's, and bordered transitions are drawn on the screen as Encore's; 7:
    // M6.1292 an interlaced Blu-ray's transitions are drawn field by field, a PAL DVD's and a field's bands in Encore's
    // larger pixels, a placed frame's band on the screen, and the soft edges narrower, as Encore's; 8: M6.1294 the soft
    // edges blend in Encore's curve, without a border in the field's lines too, and an interlaced Blu-ray's slides pan
    // and zoom field by field; 9: M6.1300 a render leaves the markers of its pieces, and a show from before has none;
    // 10: M6.1302 an SD Blu-ray's slides lie in the middle 704 (702) of its frame, a pan goes 0.15 of the frame's whole
    // width, at 29.97 the moving slides keep Encore's time, and the bands are Encore's even lines; 11: M6.1329 PAL's soft
    // edges and pans as Encore's; 12: M6.1338 a DVD's moving frames drawn field by field and mixed, a Gradient Wipe's
    // grain, and at 24 frames a second the transitions and pans a frame ahead, as Encore's; 13: M6.1347 Encore's Cube
    // Spin; 14: M6.1351 a DVD's frames drawn whole again, each at one moment, as Encore's DVD project draws them).
    seed = fnv1a64(SLIDE_RENDER_VERSION.as_bytes(), seed);
    // M6.1279: a DVD's slides lie in the middle 704 of the frame's 720 pixels (an HD Blu-ray's stay as they were), 702
    // on PAL (M6.1282).
    seed = fnv1a64(active_width_tag(project.settings.standard).as_bytes(), seed);
    seed = fnv1a64(standard_tag(project.settings.standard).as_bytes(), seed);
    seed = fnv1a64(budget.video_bitrate.to_string().as_bytes(), seed);
    seed = fnv1a64(budget.max_bitrate.to_string().as_bytes(), seed);
    seed = fnv1a64(if budget.wide { b"16:9" } else { b"4:3" }, seed);
    // M6.1313: an SD Blu-ray's drawn field by field (a DVD's keys as they were).
    if slides_in_fields(project) {
        seed = fnv1a64(b"fields", seed);
    } else if !slideshow.audio_list().is_empty() {
        // M6.1588: a DVD's black after the slides while the sound goes on, held after them as a still in a title's
        // video, the slides coded as a stream of their own (they had been coded with the black, frame by frame). Only a
        // show with sound has one; the keys of the others stay as they were.
        seed = fnv1a64(b"black held", seed);
    }
    seed = slideshow_seed(project, slideshow, seed)?;

    Ok(format!("{seed:016x}"))
}

/// M6.1286: a transition's options as a key of the slideshow's cache.
fn transition_options_key(options: &disccraft_project::TransitionOptions) -> String {
    let [r, g, b] = options.border_color;
    let [x, y] = options.position;
    format!(
        "options {} {} {} {r},{g},{b} {} {x},{y}",
        options.direction.as_str(),
        options.reverse,
        options.border_width,
        options.anti_aliasing.as_str()
    )
}

/// `seed` with what a slideshow's pictures and audio are made of: the slides (files, lengths, fits, transitions),
/// the show's transition and its audio clips.
fn slideshow_seed(project: &Project, slideshow: &Slideshow, seed: u64) -> Result<u64, DvdError> {
    let mut seed = seed;
    seed = fnv1a64(slideshow.slides.len().to_string().as_bytes(), seed);
    seed = fnv1a64(slideshow.transition.as_str().as_bytes(), seed);
    seed = fnv1a64(slideshow.transition_duration.0.to_string().as_bytes(), seed);

    for (index, slide) in slideshow.slides.iter().enumerate() {
        if slide.duration.0 < 0 {
            return Err(DvdError::Invalid("slide duration is negative".to_string()));
        }

        let path = asset_path(project, slide.asset)?;

        let path: &Path = &path;
        let metadata = disccraft_transcode::document_metadata(path)
            .map_err(|err| crate::io_error(path, err))?;
        let (secs, nanos) = modified_time(&metadata)?;

        seed = fnv1a64(absolute_path_string(path).as_bytes(), seed);
        seed = fnv1a64(metadata.len().to_string().as_bytes(), seed);
        seed = fnv1a64(secs.to_string().as_bytes(), seed);
        seed = fnv1a64(nanos.to_string().as_bytes(), seed);
        seed = fnv1a64(slide.duration.0.to_string().as_bytes(), seed);
        seed = fnv1a64(slide.scale.as_str().as_bytes(), seed);
        // A picture whose alpha is ignored is another picture (none ignored leaves older keys as they were).
        if project
            .assets
            .get(&slide.asset)
            .is_some_and(|asset| asset.ignore_alpha)
        {
            seed = fnv1a64(b"opaque", seed);
        }
        // M6.797: a photo whose colours are not sRGB's was shown in the wrong colours.
        if disccraft_transcode::has_own_colours(path) {
            seed = fnv1a64(b"in srgb", seed);
            // M6.1513: a photo of PQ that says it is brighter than 1,000 cd/m² had its highlights white.
            if disccraft_transcode::is_bright_still(path) {
                seed = fnv1a64(b"bright", seed);
            }
        }
        // Interpret Footage: pixels of another shape make another picture (as a video's transcode key has it; the
        // keys of the others stay as they were).
        if let Some((width, height)) = disccraft_transcode::chosen_pixel_aspect(path) {
            seed = fnv1a64(format!("par:{width}:{height}").as_bytes(), seed);
        }
        // The transition at the cut into the slide: the own one out of the slide before (M6.1283; hashed here, where the
        // one into the slide was before, the keys of older builds stay as they were).
        let into = index
            .checked_sub(1)
            .and_then(|before| slideshow.slides.get(before))
            .and_then(|before| before.transition_out);
        match into {
            Some(own) => {
                seed = fnv1a64(own.kind.as_str().as_bytes(), seed);
                seed = fnv1a64(own.duration.0.to_string().as_bytes(), seed);
            }
            None => seed = fnv1a64(b"show", seed),
        }
        // M6.1286: the options of the transition at the cut (the slide before's own with its own transition, else the
        // show's; Encore's first settings leave the keys as they were), and an Iris Round, now round on the screen.
        if let Some(before) = index
            .checked_sub(1)
            .and_then(|before| slideshow.slides.get(before))
        {
            let (kind, options) = match before.transition_out {
                Some(own) => (own.kind, before.transition_options),
                None => (slideshow.transition, slideshow.transition_options),
            };
            if !options.is_default() {
                seed = fnv1a64(transition_options_key(&options).as_bytes(), seed);
            }
            if kind == disccraft_project::TransitionKind::IrisRound {
                seed = fnv1a64(b"iris round on the screen", seed);
            }
        }
    }
    // The pan and zoom each slide plays with (none at all leaves the keys of older builds as they were). M6.801: slides
    // that moved by an "effect" stood still in the transitions.
    for index in 0..slideshow.slides.len() {
        if let Some(effect) = slideshow.slide_effect(index) {
            seed = fnv1a64(format!("moving {index}").as_bytes(), seed);
            seed = fnv1a64(effect.pan.as_str().as_bytes(), seed);
            seed = fnv1a64(effect.zoom.as_str().as_bytes(), seed);
            // M6.1273: moved as Encore moves it (1.15 times, the picture's edges evenly from end to end).
            seed = fnv1a64(b"motion 2", seed);
        }
    }
    // M6.802: after a slide the disc waits on, the transition and its pan and zoom are timed otherwise.
    let held = slideshow.held_slides(project.most_chapters());
    for (index, held) in held.into_iter().enumerate() {
        if held {
            seed = fnv1a64(format!("held {index}").as_bytes(), seed);
        }
    }

    let clips = slideshow.audio_list();
    if clips.is_empty() {
        seed = fnv1a64(b"none", seed);
    }
    // M6.851: only the first sound was heard, once, though others follow it or it starts over.
    if let Some(first) = clips.first()
        && (slideshow.loop_audio || clips.len() > 1)
        && let Ok(first) = disccraft_transcode::probe_audio_seconds(&asset_path(project, *first)?)
    {
        let show: f64 = effective_slide_durations(project, slideshow)?
            .iter()
            .map(|duration| duration.0 as f64)
            .sum();
        if first + 0.05 < show / TICKS_PER_SECOND_F64 {
            seed = fnv1a64(b"all sounds", seed);
        }
    }
    for asset in clips {
        let path = asset_path(project, asset)?;
        let path: &Path = &path;
        let metadata = disccraft_transcode::document_metadata(path)
            .map_err(|err| crate::io_error(path, err))?;
        let (secs, nanos) = modified_time(&metadata)?;

        seed = fnv1a64(absolute_path_string(path).as_bytes(), seed);
        seed = fnv1a64(metadata.len().to_string().as_bytes(), seed);
        seed = fnv1a64(secs.to_string().as_bytes(), seed);
        seed = fnv1a64(nanos.to_string().as_bytes(), seed);
        seed = misread_sound_seed(path, seed);
    }
    // M6.1430: the black after the slides (none leaves the keys of older builds as they were).
    let black = built_black(project, slideshow);
    if black.0 > 0 {
        seed = fnv1a64(format!("black {}", black.0).as_bytes(), seed);
    }
    seed = fnv1a64(
        if slideshow.loop_audio {
            b"loop"
        } else {
            b"once"
        },
        seed,
    );
    seed = fnv1a64(
        if slideshow.fit_to_audio {
            b"fit"
        } else {
            b"own"
        },
        seed,
    );
    // M6.1047: slides of different lengths were fitted to the sound in proportion, not equally.
    if slideshow.fit_to_audio && !slideshow.audio_list().is_empty() && slideshow.lengths_differ() {
        seed = fnv1a64(b"equal lengths", seed);
    }
    // M6.1048: those of a show of more slides than its sound has room for were shorter.
    if slideshow.fit_to_audio
        && !slideshow.audio_list().is_empty()
        && effective_slide_durations(project, slideshow)?
            .first()
            .is_some_and(|length| *length == disccraft_project::SHORTEST_FITTED)
    {
        seed = fnv1a64(b"tenths", seed);
    }

    Ok(seed)
}

/// Return an absolute path string, falling back to the original path.
fn absolute_path_string(path: &Path) -> String {
    std::path::absolute(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

/// Return modified time as seconds and nanoseconds since the UNIX epoch.
fn modified_time(metadata: &fs::Metadata) -> Result<(u64, u64), DvdError> {
    let time = metadata
        .modified()
        .map_err(|err| DvdError::Invalid(format!("cannot read modified time: {err}")))?;
    let duration = time.duration_since(UNIX_EPOCH).unwrap_or_default();

    Ok((duration.as_secs(), u64::from(duration.subsec_nanos())))
}

/// Return the cache standard tag.
/// What a cache key takes for the width of the picture in a DVD's frame of `standard` (M6.1279): PAL's 702 since
/// M6.1282 (704 before).
pub(crate) fn active_width_tag(standard: VideoStandard) -> &'static str {
    match standard {
        VideoStandard::Ntsc => "active width",
        VideoStandard::Pal => "active width 702",
    }
}

fn standard_tag(standard: VideoStandard) -> &'static str {
    match standard {
        VideoStandard::Ntsc => "ntsc",
        VideoStandard::Pal => "pal",
    }
}

/// Convert the project standard to the transcode standard.
pub(crate) fn transcode_standard(standard: VideoStandard) -> Standard {
    match standard {
        VideoStandard::Ntsc => Standard::Ntsc,
        VideoStandard::Pal => Standard::Pal,
    }
}

/// The marker that only the picture of the transcode `key` is finished (M6.963), not its sound: the titles made of it
/// have other sound. A DiscCraft that does not know it finds no finished transcode (`{key}.ok`) and makes one.
fn picture_marker(key: &str) -> String {
    format!("{key}.video.ok")
}

/// Transcode the picture of `input` into a cache part file and publish it atomically as `{key}.m2v`. Its sound is made
/// apart ([`title_sound_to_cache`]), and only for a title that plays it (M6.963: it was made for every one, 1.4 GB for
/// two hours; and the build stopped at sound that does not decode though another track took its place).
fn transcode_to_cache(
    asset_name: &str,
    input: &Path,
    cache_dir: &Path,
    key: &str,
    options: &TranscodeOptions,
    progress: &mut dyn FnMut(&str, f32),
) -> Result<(), DvdError> {
    fs::create_dir_all(cache_dir).map_err(|err| crate::io_error(cache_dir, err))?;

    let video_part = crate::cache::file(cache_dir, &format!("{key}.{}.m2v.part", part_tag()));
    let mut progress_cb = |fraction: f32| progress(asset_name, fraction);

    if let Err(err) =
        disccraft_transcode::transcode_video(input, &video_part, options, &mut progress_cb)
    {
        let _ = fs::remove_file(&video_part);
        return Err(transcode_error(input, &err));
    }

    let video_out = crate::cache::file(cache_dir, &format!("{key}.m2v"));
    if let Err(err) = disccraft_project::finish_file(&video_part, &video_out) {
        let _ = fs::remove_file(&video_part);
        return Err(crate::io_error(&video_out, err));
    }
    let marker = crate::cache::file(cache_dir, &picture_marker(key));
    fs::write(&marker, b"ok").map_err(|err| {
        let _ = fs::remove_file(&video_out);
        crate::io_error(&marker, err)
    })
}

/// The sound of the transcode `key` of `input`, whose picture is made ([`transcode_to_cache`]), published as
/// `{key}.wav`: `None` when the file has none. The transcode is then a whole one (`{key}.ok`).
fn title_sound_to_cache(
    input: &Path,
    cache_dir: &Path,
    key: &str,
    options: &TranscodeOptions,
) -> Result<Option<PathBuf>, DvdError> {
    let audio_part = crate::cache::file(cache_dir, &format!("{key}.{}.wav.part", part_tag()));
    let audio_out = crate::cache::file(cache_dir, &format!("{key}.wav"));
    let made = disccraft_transcode::transcode_title_sound(input, &audio_part, options);
    let made = made.map_err(|err| {
        let _ = fs::remove_file(&audio_part);
        transcode_error(input, &err)
    })?;
    if made.is_some()
        && let Err(err) = disccraft_project::finish_file(&audio_part, &audio_out)
    {
        let _ = fs::remove_file(&audio_part);
        return Err(crate::io_error(&audio_out, err));
    }
    let marker = crate::cache::file(cache_dir, &format!("{key}.ok"));
    fs::write(&marker, b"ok").map_err(|err| crate::io_error(&marker, err))?;
    let _ = fs::remove_file(crate::cache::file(cache_dir, &picture_marker(key)));
    Ok(made.map(|_| audio_out))
}

fn transcode_error(input: &Path, err: &disccraft_transcode::TranscodeError) -> DvdError {
    DvdError::Unsupported(format!("transcode {}: {err}", input.display()))
}

/// The options a slideshow's pictures are encoded with on a DVD and an SD Blu-ray in MPEG-2, at `budget`'s rates
/// ([`transcode_slideshow_to_cache`]; M6.1658: and counted with, [`show_room::sd_shows_less`]).
fn slideshow_options(project: &Project, budget: &Budget) -> TranscodeOptions {
    TranscodeOptions {
        standard: transcode_standard(project.settings.standard),
        video_bitrate: budget.video_bitrate,
        max_bitrate: budget.max_bitrate,
        wide: budget.wide,
        gop_starts: Vec::new(),
        mode: disccraft_transcode::RateMode::Vbr,
        film: false,
        quality: disccraft_transcode::BEST_QUALITY,
        rendering: disccraft_transcode::Rendering::default(),
        scan_file: None,
        // (The slides' fields are drawn in the canvas's order: `slides_in_fields`.)
        made_fields: disccraft_transcode::MadeFields::TopFirst,
        gop: disccraft_transcode::GopShape::default(),
        min_bitrate: 0,
        field_order: None,
        held_to: None,
    }
}

/// Transcode one slideshow into cache part files and publish them atomically.
fn transcode_slideshow_to_cache(
    project: &Project,
    slideshow: &Slideshow,
    cache_dir: &Path,
    key: &str,
    budget: &Budget,
    progress: &mut dyn FnMut(&str, f32),
) -> Result<(PathBuf, Option<PathBuf>), DvdError> {
    fs::create_dir_all(cache_dir).map_err(|err| crate::io_error(cache_dir, err))?;

    let video_part = crate::cache::file(cache_dir, &format!("{key}.{}.m2v.part", part_tag()));
    let audio_part = crate::cache::file(cache_dir, &format!("{key}.{}.wav.part", part_tag()));
    let options = slideshow_options(project, budget);

    let slide_inputs = slideshow_inputs(project, slideshow)?;
    let audio_paths = slideshow_audio_paths(project, slideshow)?;
    let name = slideshow.name.as_str();
    let transition = show_transition(slideshow);

    let mut progress_cb = |fraction: f32| progress(name, fraction);
    // M6.1300: the markers of the pieces drawn, in the build's cache.
    let file = |name: &str| crate::cache::file(cache_dir, name);
    let kept = ShowCache { file: &file };

    if let Err(err) = render_slideshow(
        &slide_inputs,
        transition,
        &audio_paths,
        slideshow.loop_audio,
        (&video_part, &audio_part),
        (&options, slides_in_fields(project)),
        Some(&kept),
        &mut progress_cb,
    ) {
        remove_parts(&video_part, &audio_part);
        return Err(DvdError::Unsupported(format!(
            "transcode slideshow {name}: {err}"
        )));
    }

    let video_out = crate::cache::file(cache_dir, &format!("{key}.m2v"));
    let audio_out = crate::cache::file(cache_dir, &format!("{key}.wav"));
    let marker = crate::cache::file(cache_dir, &format!("{key}.ok"));

    if let Err(err) = disccraft_project::finish_file(&video_part, &video_out) {
        remove_parts(&video_part, &audio_part);
        return Err(crate::io_error(&video_out, err));
    }

    if !audio_part.is_file() {
        cleanup_outputs(&video_out, None);
        return Err(DvdError::Unsupported("slideshow audio missing".to_string()));
    }

    if let Err(err) = disccraft_project::finish_file(&audio_part, &audio_out) {
        remove_parts(&video_part, &audio_part);
        cleanup_outputs(&video_out, None);
        return Err(crate::io_error(&audio_out, err));
    }

    if let Err(err) = fs::write(&marker, b"ok") {
        cleanup_outputs(&video_out, Some(&audio_out));
        return Err(crate::io_error(&marker, err));
    }

    Ok((video_out, Some(audio_out)))
}

/// An HD Blu-ray disc's slideshow title: its pictures as H.264 of `options` (ROADMAP M10.6), encoded once and
/// kept in `cache_dir` (by the slides, the show's settings and the format). Returns the elementary stream's file
/// and its access-unit index's ([`disccraft_transcode::hd::read_h264_index`]).
///
/// # Errors
///
/// When a slide cannot be read or encoded, or the cache cannot be written.
pub fn encode_hd_slideshow(
    project: &Project,
    slideshow: &Slideshow,
    cache_dir: &Path,
    options: &disccraft_transcode::hd::HdOptions,
    progress: &mut dyn FnMut(&str, f32),
) -> Result<(PathBuf, PathBuf), DvdError> {
    let seed = hd_slideshow_key(project, slideshow, options)?;
    let (es, index) = hd_slideshow_files(cache_dir, seed);
    // M6.1300: the markers of its pieces and its sections, kept with it.
    name_show_parts(project, slideshow, cache_dir, PieceCanvas::Hd(options));
    if hd_slideshow_made(&es, &index, options) {
        return Ok((es, index));
    }

    fs::create_dir_all(cache_dir).map_err(|err| crate::io_error(cache_dir, err))?;
    let es_part = crate::cache::file(
        cache_dir,
        &format!("hd-{seed:016x}.{}.h264.part", part_tag()),
    );
    let index_part = crate::cache::file(
        cache_dir,
        &format!("hd-{seed:016x}.{}.idx.part", part_tag()),
    );
    let slides = slideshow_inputs(project, slideshow)?;
    let transition = show_transition(slideshow);
    let label = format!("HD: {}", slideshow.name);
    // M6.1300: the markers of the pieces drawn and the sections encoded, in the build's cache.
    let file = |name: &str| crate::cache::file(cache_dir, name);
    let kept = ShowCache { file: &file };
    if let Err(err) = render_slideshow_hd(
        &slides,
        transition,
        (&es_part, &index_part),
        options,
        Some(&kept),
        &mut |fraction| progress(&label, fraction),
    ) {
        remove_parts(&es_part, &index_part);
        return Err(DvdError::Unsupported(format!(
            "transcode slideshow {}: {err}",
            slideshow.name
        )));
    }
    // The index last: the stream is only taken with its index.
    if let Err(err) = disccraft_project::finish_file(&es_part, &es) {
        remove_parts(&es_part, &index_part);
        return Err(crate::io_error(&es, err));
    }
    if let Err(err) = disccraft_project::finish_file(&index_part, &index) {
        remove_parts(&es_part, &index_part);
        return Err(crate::io_error(&index, err));
    }
    Ok((es, index))
}

/// M6.1290: whether an HD Blu-ray's `slideshow` is rendered into `cache_dir` for the project as it is now (File ▸ Render ▸
/// Slideshow, or a build that made it): its sound as [`prepare_slideshow_without_video`] keeps it, and its pictures as
/// [`encode_hd_slideshow`] takes them as they are with `options`, found by the same keys.
#[must_use]
pub fn hd_slideshow_rendered(
    project: &Project,
    slideshow: &Slideshow,
    cache_dir: &Path,
    options: &disccraft_transcode::hd::HdOptions,
) -> crate::RenderedShow {
    let sound = slideshow_sound_key(project, slideshow)
        .is_ok_and(|seed| slideshow_sound_file(cache_dir, seed).is_file());
    let whole = sound
        && hd_slideshow_key(project, slideshow, options).is_ok_and(|seed| {
            let (es, index) = hd_slideshow_files(cache_dir, seed);
            hd_slideshow_made(&es, &index, options)
        });
    crate::RenderedShow {
        whole,
        slides: slides_rendered(project, slideshow, cache_dir, PieceCanvas::Hd(options)),
    }
}

/// Where the pictures of the HD show of key `seed` ([`hd_slideshow_key`]) are kept in `cache_dir`: the elementary
/// stream and its index.
fn hd_slideshow_files(cache_dir: &Path, seed: u64) -> (PathBuf, PathBuf) {
    (
        crate::cache::file(cache_dir, &format!("hd-{seed:016x}.h264")),
        crate::cache::file(cache_dir, &format!("hd-{seed:016x}.idx")),
    )
}

/// Whether an HD show's stream `es` and its `index` are made, and fit a player's buffer at `options`' rates (M6.1029:
/// one from before with pictures a Blu-ray player gets late is made again).
fn hd_slideshow_made(
    es: &Path,
    index: &Path,
    options: &disccraft_transcode::hd::HdOptions,
) -> bool {
    let late = || {
        disccraft_transcode::hd::read_h264_index(index)
            .is_ok_and(|units| !disccraft_transcode::hd::file_fits_the_buffer(es, &units, options))
    };
    es.is_file() && index.is_file() && !late()
}

/// The key of an HD Blu-ray slideshow's pictures in the cache: the slides, the show's settings and the format of
/// `options`.
fn hd_slideshow_key(
    project: &Project,
    slideshow: &Slideshow,
    options: &disccraft_transcode::hd::HdOptions,
) -> Result<u64, DvdError> {
    let mut seed = fnv1a64(b"hd-slideshow", FNV_OFFSET);
    seed = fnv1a64(SLIDE_RENDER_VERSION.as_bytes(), seed);
    let format = format!(
        "{}x{} {}/{} {} {}",
        options.width,
        options.height,
        options.fps_num,
        options.fps_den,
        options.target_kbps,
        options.max_kbps
    );
    seed = fnv1a64(format.as_bytes(), seed);
    // 1080i coded as H.264 (M12.28) is another stream than the format's MPEG-2, and so is a progressive format coded
    // as MPEG-2 (M10.39) than its H.264 (the keys of the others as they were).
    if options.interlaced {
        seed = fnv1a64(b"h264-interlaced", seed);
    }
    let progressive = !matches!((options.fps_num, options.fps_den), (30_000, 1001) | (25, 1));
    if options.codec == disccraft_transcode::hd::HdCodec::Mpeg2 && progressive {
        seed = fnv1a64(b"mpeg2-progressive", seed);
    }
    // An SD Blu-ray's H.264 shown 16:9 (M10.41): its pixels are another shape.
    if options.wide {
        seed = fnv1a64(b"wide", seed);
    }
    // M6.1215: an SD Blu-ray's H.264 in BT.601's colours (a show made in BT.709 before is made again). M6.1313: saying
    // the format's pixel shapes, an NTSC one's bottom field first (one made before is made again).
    if options.colours() != disccraft_transcode::hd::StreamColours::HD {
        seed = fnv1a64(b"bt601", seed);
        seed = fnv1a64(b"sd-bd-sar", seed);
    }
    // M6.875: a GOP starts on each slide of an H.264 show (as MPEG-2's did already).
    if options.codec != disccraft_transcode::hd::HdCodec::Mpeg2 && slideshow.slides.len() > 1 {
        seed = fnv1a64(b"a gop a slide", seed);
    }
    slideshow_seed(project, slideshow, seed)
}

/// The renderer's transition kind for the project's (the preview draws it from the renderer's parts too).
#[must_use]
pub fn transition_kind(kind: disccraft_project::TransitionKind) -> SlideTransition {
    use disccraft_project::TransitionKind;
    match kind {
        TransitionKind::None => SlideTransition::None,
        TransitionKind::CrossDissolve => SlideTransition::CrossDissolve,
        TransitionKind::DipToBlack => SlideTransition::DipToBlack,
        TransitionKind::Wipe => SlideTransition::Wipe,
        TransitionKind::GradientWipe => SlideTransition::GradientWipe,
        TransitionKind::ClockWipe => SlideTransition::ClockWipe,
        TransitionKind::Zoom => SlideTransition::Zoom,
        TransitionKind::Push => SlideTransition::Push,
        TransitionKind::Slide => SlideTransition::Slide,
        TransitionKind::PageTurn => SlideTransition::PageTurn,
        TransitionKind::CrossStretch => SlideTransition::CrossStretch,
        TransitionKind::Stretch => SlideTransition::Stretch,
        TransitionKind::StretchIn => SlideTransition::StretchIn,
        TransitionKind::StretchOut => SlideTransition::StretchOut,
        TransitionKind::StretchOver => SlideTransition::StretchOver,
        TransitionKind::CubeSpin => SlideTransition::CubeSpin,
        TransitionKind::TumbleAway => SlideTransition::TumbleAway,
        TransitionKind::IrisRound => SlideTransition::IrisRound,
    }
}

/// M6.1286: the renderer's options of a transition for the project's (the preview draws with them too).
#[must_use]
pub fn transition_options(
    options: &disccraft_project::TransitionOptions,
) -> disccraft_transcode::transitions::Options {
    use disccraft_project::{TransitionAntiAliasing, TransitionDirection};
    use disccraft_transcode::transitions::{AntiAliasing, Direction, Options};
    let direction = match options.direction {
        TransitionDirection::NorthwestToSoutheast => Direction::NorthwestToSoutheast,
        TransitionDirection::NorthToSouth => Direction::NorthToSouth,
        TransitionDirection::NortheastToSouthwest => Direction::NortheastToSouthwest,
        TransitionDirection::EastToWest => Direction::EastToWest,
        TransitionDirection::SoutheastToNorthwest => Direction::SoutheastToNorthwest,
        TransitionDirection::SouthToNorth => Direction::SouthToNorth,
        TransitionDirection::SouthwestToNortheast => Direction::SouthwestToNortheast,
        TransitionDirection::WestToEast => Direction::WestToEast,
    };
    let anti_aliasing = match options.anti_aliasing {
        TransitionAntiAliasing::Off => AntiAliasing::Off,
        TransitionAntiAliasing::Low => AntiAliasing::Low,
        TransitionAntiAliasing::Medium => AntiAliasing::Medium,
        TransitionAntiAliasing::High => AntiAliasing::High,
    };
    // `as` rounds the far numbers; they only move the edge farther out.
    let [x, y] = options.position.map(|value| value as f32);
    Options {
        direction,
        reverse: options.reverse,
        border_width: options.border_width as f32,
        border_color: options.border_color,
        anti_aliasing,
        position: [x, y],
    }
}

fn slideshow_inputs(project: &Project, slideshow: &Slideshow) -> Result<Vec<SlideInput>, DvdError> {
    let durations = effective_slide_durations(project, slideshow)?;
    let black = built_black(project, slideshow);
    slides_lasting(project, slideshow, (durations, black))
}

/// M6.1424: `slideshow` as the Monitor plays it: drawn as the build draws it, on the disc's frames, its slides as long as
/// `durations` and the black after them `black` (the window's own, [`Slideshow::lengths_shown`] and [`show_black`]: no
/// file is read here).
///
/// # Errors
///
/// When it has no slides, a slide's picture is not in the project, or a length is out of range.
pub fn viewed_slideshow(
    project: &Project,
    slideshow: &Slideshow,
    (durations, black): (Vec<Tick>, Tick),
) -> Result<disccraft_transcode::slideshow::ViewedShow, DvdError> {
    let settings = &project.settings;
    let on = disccraft_transcode::slideshow::ViewedOn {
        standard: transcode_standard(settings.standard),
        wide: settings.widescreen,
        hd: (settings.kind == DiscKind::BluRay)
            .then(|| settings.bd_video.hd())
            .flatten(),
    };
    let slides = slides_lasting(project, slideshow, (durations, black))?;
    disccraft_transcode::slideshow::ViewedShow::new(slides, show_transition(slideshow), on)
        .map_err(|error| DvdError::Unsupported(error.to_string()))
}

/// The slides of `slideshow` as the renderer takes them, `durations` long, and `black` after the last one.
fn slides_lasting(
    project: &Project,
    slideshow: &Slideshow,
    (durations, black): (Vec<Tick>, Tick),
) -> Result<Vec<SlideInput>, DvdError> {
    let mut inputs = Vec::with_capacity(slideshow.slides.len());

    let held = slideshow.held_slides(project.most_chapters());
    for (index, (slide, duration)) in slideshow.slides.iter().zip(durations).enumerate() {
        let path = asset_path(project, slide.asset)?;
        let path: &Path = &path;
        let seconds = slide_seconds(duration)?;
        inputs.push(SlideInput {
            image: path.to_path_buf(),
            seconds,
            fit: match slide.scale {
                disccraft_project::SlideScale::ScaleAndMatte => SlideFit::ScaleAndMatte,
                disccraft_project::SlideScale::ScaleAndCrop => SlideFit::ScaleAndCrop,
                disccraft_project::SlideScale::NoScale => SlideFit::NoScale,
            },
            // The slide's own transition out of it (M6.1283: as Encore's; the renderer passes over the last slide's).
            transition: slide.transition_out.map(|own| Transition {
                kind: transition_kind(own.kind),
                seconds: transition_seconds(own.duration),
                // M6.1286: the slide's own options (the show's go with the show's transition).
                options: transition_options(&slide.transition_options),
            }),
            // The slide's own pan and zoom, or a random one when the show asks for them.
            motion: slideshow.slide_effect(index).map(slide_motion),
            opaque: project
                .assets
                .get(&slide.asset)
                .is_some_and(|asset| asset.ignore_alpha),
            held: held.get(index).copied().unwrap_or(false),
        });
    }
    if black.0 > 0 && !inputs.is_empty() {
        inputs.push(SlideInput::black(slide_seconds(black)?));
    }

    Ok(inputs)
}

/// M6.1430: how long `slideshow` goes on in black after its slides, whose sounds together last `sound` seconds (`None` when
/// that is not known): to the sound's last whole frame, as Encore CS6 shows it and its DVD plays it
/// (docs/encore-behavior.md 9.105), and as a timeline's title does ([`sound_only_frames`]). Nothing for sound that ends with
/// the slides or before, a show fitted to its sound, and one whose last slide waits for the viewer, who ends the show from
/// it (Encore cannot build that one).
#[must_use]
pub fn show_black(project: &Project, slideshow: &Slideshow, sound: Option<f64>) -> Tick {
    let Some(sound) = sound.filter(|seconds| seconds.is_finite() && *seconds > 0.0) else {
        return Tick::ZERO;
    };
    let waits = slideshow
        .held_slides(project.most_chapters())
        .last()
        .is_none_or(|held| *held);
    if slideshow.fit_to_audio || waits {
        return Tick::ZERO;
    }
    let slides = slideshow
        .slides
        .iter()
        .fold(0_i64, |sum, slide| sum.saturating_add(slide.duration.0));
    let rate = project.settings.frame_rate();
    let end = i64::from(sound_only_frames(sound, project.settings.standard));
    if end <= rate.frame_at(rate.snap_nearest(Tick(slides))) {
        return Tick::ZERO;
    }
    Tick(rate.tick_of(end).0.saturating_sub(slides).max(0))
}

/// M6.1437: [`show_black`] as the panels and the Monitor show it: `slideshow` without slides is all black, for its
/// sound's frames as Encore counts them ([`sound_only_frames`]; M6.1661: whole frames before, 239 for 8 s of NTSC where
/// Encore's Total is 8;00), as in Encore CS6 (docs/encore-behavior.md 9.105, 9.151). (M6.1656: its disc has a title of
/// its sound over black, 9.151.)
#[must_use]
pub fn shown_black(project: &Project, slideshow: &Slideshow, sound: Option<f64>) -> Tick {
    if !slideshow.slides.is_empty() {
        return show_black(project, slideshow, sound);
    }
    let sound = sound.filter(|seconds| seconds.is_finite() && *seconds > 0.0);
    let settings = &project.settings;
    sound.map_or(Tick::ZERO, |seconds| {
        let frames = i64::from(sound_only_frames(seconds, settings.standard));
        settings.frame_rate().tick_of(frames)
    })
}

/// [`show_black`] as a build makes it, from the sound files; none when one cannot be read (what makes the sound tells it).
fn built_black(project: &Project, slideshow: &Slideshow) -> Tick {
    let clips = slideshow_audio_paths(project, slideshow).unwrap_or_default();
    let sound: Option<f64> = clips
        .iter()
        .map(|clip| disccraft_transcode::probe_audio_seconds(clip).ok())
        .sum();
    show_black(project, slideshow, sound)
}

fn slideshow_audio_paths(
    project: &Project,
    slideshow: &Slideshow,
) -> Result<Vec<PathBuf>, DvdError> {
    slideshow
        .audio_list()
        .into_iter()
        .map(|asset| asset_path(project, asset).map(std::borrow::Cow::into_owned))
        .collect()
}

/// The slides' durations as built: their own, or — with "Fit Slideshow to Audio Duration" — equal ones, so that the
/// show lasts as long as the audio clips together ([`Slideshow::lengths_shown`]).
pub(crate) fn effective_slide_durations(
    project: &Project,
    slideshow: &Slideshow,
) -> Result<Vec<Tick>, DvdError> {
    if !slideshow.fit_to_audio {
        return Ok(slideshow.lengths_shown(None));
    }
    let clips = slideshow_audio_paths(project, slideshow)?;
    let mut audio_seconds = 0.0_f64;
    for clip in &clips {
        // M6.852: files of sound alone (they were asked for their picture, and the build stopped).
        audio_seconds += disccraft_transcode::probe_audio_seconds(clip)
            .map_err(|err| DvdError::Invalid(format!("probe {}: {err}", clip.display())))?;
    }
    Ok(slideshow.lengths_shown(Some(audio_seconds)))
}

/// Ticks per second of [`Tick`], as a float for scaling.
const TICKS_PER_SECOND_F64: f64 = 254_016_000_000.0;

/// Transcode sound stream `stream` (0: the first) of one audio asset into cache part files and publish it
/// atomically.
fn transcode_audio_to_cache(
    input: &Path,
    cache_dir: &Path,
    (key, stream): (&str, usize),
) -> Result<PathBuf, DvdError> {
    decoded_to_cache(input, cache_dir, (key, stream), None)
}

/// [`transcode_audio_to_cache`] of `seconds` of the sound (`None`: as long as the file is).
fn decoded_to_cache(
    input: &Path,
    cache_dir: &Path,
    (key, stream): (&str, usize),
    seconds: Option<f64>,
) -> Result<PathBuf, DvdError> {
    fs::create_dir_all(cache_dir).map_err(|err| crate::io_error(cache_dir, err))?;

    let wav_out = crate::cache::file(cache_dir, &format!("{key}.wav"));
    let marker = crate::cache::file(cache_dir, &format!("{key}.ok"));

    // M6.1188: made once, however many titles want it at the same time.
    let lock = crate::cache::making(&wav_out);
    let _alone = crate::cache::alone(&lock);
    if marker.is_file() && wav_out.is_file() {
        return Ok(wav_out);
    }

    let part = crate::cache::file(cache_dir, &format!("{key}.{}.wav.part", part_tag()));

    if let Err(err) = disccraft_transcode::transcode_audio_stream(
        input,
        stream,
        &part,
        seconds,
        disccraft_transcode::Fold::FiveOne,
    ) {
        fs::remove_file(&part).unwrap_or(());
        return Err(DvdError::Unsupported(format!(
            "transcode audio {}: {err}",
            input.display()
        )));
    }

    if let Err(err) = disccraft_project::finish_file(&part, &wav_out) {
        fs::remove_file(&part).unwrap_or(());
        return Err(crate::io_error(&wav_out, err));
    }

    if let Err(err) = fs::write(&marker, b"ok") {
        fs::remove_file(&wav_out).unwrap_or(());
        return Err(crate::io_error(&marker, err));
    }

    Ok(wav_out)
}

/// The AC-3 soundtrack made from a cached transcode's WAV (Dolby Digital, as Encore transcodes audio), cached next to
/// it: `{wav stem}.ac3-2.ac3`, written through a part file so an interrupted encode is never taken for a finished one.
/// One made by an encoder before ([`OLD_AC3_CACHE_VERSIONS`]) is not used, and goes when the new one is there.
///
/// # Errors
///
/// [`DvdError::Unsupported`] when the WAV cannot be encoded, and I/O errors.
pub(crate) fn ac3_soundtrack(wav: &Path) -> Result<PathBuf, DvdError> {
    ac3_soundtrack_at(wav, None)
}

/// [`ac3_soundtrack`] at the bit rate `chosen` (kbit/s; M6.1322, an asset's own: [`disccraft_ac3enc::rate_for`]), named
/// `{wav stem}.ac3-2-{chosen}.ac3`. `None`: by its channels, as [`ac3_soundtrack`].
///
/// # Errors
///
/// [`DvdError::Unsupported`] when the WAV cannot be encoded, and I/O errors.
pub(crate) fn ac3_soundtrack_at(wav: &Path, chosen: Option<u32>) -> Result<PathBuf, DvdError> {
    let stem = wav
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    let version = ac3_soundtrack_version(chosen);
    let out = wav.with_file_name(format!("{stem}.{version}.ac3"));
    // M6.1188: made once, however many titles want it at the same time.
    let lock = crate::cache::making(&out);
    let _alone = crate::cache::alone(&lock);
    if out.is_file() {
        return Ok(out);
    }
    let part = wav.with_file_name(format!("{stem}.{version}.{}.ac3.part", part_tag()));
    if let Err(err) = disccraft_ac3enc::encode_wav_at(wav, &part, chosen) {
        fs::remove_file(&part).unwrap_or(());
        return Err(DvdError::Unsupported(format!(
            "AC-3 {}: {err}",
            wav.display()
        )));
    }
    disccraft_project::finish_cached(&part, &out).map_err(|err| crate::io_error(&out, err))?;
    for old in OLD_AC3_CACHE_VERSIONS {
        fs::remove_file(wav.with_file_name(format!("{stem}.{old}.ac3"))).unwrap_or(());
    }
    Ok(out)
}

/// Remove transcode part files, ignoring missing files.
fn remove_parts(video_part: &Path, audio_part: &Path) {
    fs::remove_file(video_part).unwrap_or(());
    fs::remove_file(audio_part).unwrap_or(());
}

/// Remove published cache outputs after a late failure.
fn cleanup_outputs(video_out: &Path, audio_out: Option<&Path>) {
    fs::remove_file(video_out).unwrap_or(());
    if let Some(path) = audio_out {
        fs::remove_file(path).unwrap_or(());
    }
}

/// Compute FNV-1a 64 over bytes starting from a seed.
fn fnv1a64(bytes: &[u8], seed: u64) -> u64 {
    let mut hash = seed;

    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }

    hash
}

#[cfg(test)]
mod tests {
    /// M6.837: a chapter in the empty place between two clips (or in front of the first) starts a GOP of the black there,
    /// so its DVD cell starts on its frame. It fell on the nearest of the black's own GOPs, up to a quarter of a second
    /// away.
    #[test]
    fn a_chapter_in_the_black_between_clips_starts_a_gop() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let first = project.add_asset(Path::new("first.m2v"))?;
        let second = project.add_asset(Path::new("second.m2v"))?;
        let id = project.add_timeline(first, Some("Gaps".to_string()))?;
        let frame = i64::try_from(super::frame_ticks(VideoStandard::Ntsc))?;
        let timeline = project.timeline_mut(id).ok_or("no timeline")?;
        timeline.more_video = vec![second];
        // 20 frames of black, 100 frames, 60 frames of black, 50 frames.
        timeline.video_gaps = vec![20, 60];
        timeline.video_trims = [(10, 110), (0, 50)]
            .map(|(start, end)| disccraft_project::ClipTrim {
                start,
                end: Some(end),
            })
            .to_vec();
        assert_eq!(
            super::marks_in_gaps(&project, timeline_of(&project, id)?),
            [[]; 2] as [[u32; 0]; 2]
        );
        // In the first black, in the first clip, at the start of the second black, twice in it (one of them between two
        // frames, as a chapter typed in seconds is), at the start of the second clip.
        for at in [
            7 * frame,
            70 * frame,
            120 * frame,
            127 * frame + frame / 3,
            163 * frame,
            180 * frame,
        ] {
            project.add_chapter(id, disccraft_project::Tick(at), None)?;
        }
        let marks = super::marks_in_gaps(&project, timeline_of(&project, id)?);
        assert_eq!(marks, [vec![7], vec![7, 43]]);

        // The GOPs of the second black: the chapters', and no GOP is longer than the 15 frames it had.
        let mut stream = Vec::new();
        let out = (std::path::Path::new("black"), &mut stream);
        super::black_video((60, &[7, 43]), VideoStandard::Ntsc, true, out)?;
        let (mut pictures, mut gops) = (0_u32, Vec::new());
        for code in stream.windows(4) {
            match code {
                [0, 0, 1, 0xB8] => gops.push(pictures),
                [0, 0, 1, 0] => pictures += 1,
                _ => {}
            }
        }
        assert_eq!(pictures, 60);
        assert_eq!(gops, [0, 7, 22, 37, 43, 58]);
        Ok(())
    }

    /// M6.1363: black of any length a title may have is made, and a longer one is refused by the timeline's name ("a gap
    /// between video clips is too long" was said of any black, of a title of sound only too).
    #[test]
    fn hours_of_black_are_made() -> Result<(), Box<dyn Error>> {
        /// Counts the bytes written, and keeps the last GOP header.
        #[derive(Default)]
        struct Counted {
            bytes: usize,
            gop: Vec<u8>,
        }
        impl std::io::Write for Counted {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                self.bytes += buf.len();
                let head = buf.get(..256).unwrap_or(buf);
                if let Some(at) = head.windows(4).position(|code| code == [0, 0, 1, 0xB8]) {
                    self.gop = head.get(at + 4..at + 8).unwrap_or_default().to_vec();
                }
                Ok(buf.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let mut counted = Counted::default();
        // Ten hours of PAL (three of any were the most): the last GOP starts 12 pictures before the end, at 9:59:59 and 13
        // pictures.
        let (frames, out) = (10 * 3600 * 25, std::path::Path::new("black"));
        super::black_video(
            (frames, &[]),
            VideoStandard::Pal,
            false,
            (out, &mut counted),
        )?;
        assert!(counted.bytes > 100_000_000, "{}", counted.bytes);
        let code = (9 << 19) | (59 << 13) | (1 << 12) | (59 << 6) | 13_u32;
        let bits = ((code << 7) | (1 << 6)).to_be_bytes();
        assert_eq!(counted.gop, bits);

        let mut project = Project::default();
        let id = project.add_empty_timeline(Some("Talk".to_string()))?;
        let timeline = timeline_of(&project, id)?;
        let check = |frames: u32| {
            super::Long::Title
                .check(timeline, frames, VideoStandard::Ntsc)
                .map_err(|error| error.to_string())
        };
        assert_eq!(check(1_078_921), Ok(()));
        let refused = "unsupported: timeline \"Talk\" with its sound, subtitles and chapters would last 100 hours (a title has 10 at most)";
        assert_eq!(check(10_789_211 + 30), Err(refused.to_string()));
        Ok(())
    }

    /// M6.1647: the black the estimate counts is the black made, byte for byte: of either standard and shape, a picture, a
    /// GOP and a picture short of and past one, chapters on GOPs and between them, at the start and past the end, and a
    /// minute. On a DVD, in whole packs: no fewer than its bytes fill, and no more than each GOP's bytes in packs of the
    /// least a pack carries. M6.1703: and its VOBUs, one for each of its GOPs.
    #[test]
    fn the_black_counted_is_the_black_made() -> Result<(), Box<dyn Error>> {
        use super::BlackAs::{File, Packed};
        /// The bytes of each GOP of `stream`, from the start of one (its sequence header, or its GOP header) to the next.
        fn gops_of(stream: &[u8]) -> Vec<u64> {
            let mut starts = Vec::new();
            let mut header = None;
            for (at, code) in stream.windows(4).enumerate() {
                match code {
                    [0, 0, 1, 0xB3] => header = Some(at),
                    [0, 0, 1, 0xB8] => starts.push(header.take().unwrap_or(at)),
                    [0, 0, 1, 0x00] => header = None,
                    _ => {}
                }
            }
            let ends = starts.iter().skip(1).copied().chain([stream.len()]);
            let gops = starts.iter().zip(ends).map(|(start, end)| end - start);
            gops.map(|bytes| u64::try_from(bytes).unwrap_or(u64::MAX))
                .collect()
        }
        for standard in [VideoStandard::Ntsc, VideoStandard::Pal] {
            for wide in [false, true] {
                for (frames, starts) in [
                    (1, &[][..]),
                    (11, &[]),
                    (12, &[]),
                    (13, &[]),
                    (14, &[]),
                    (15, &[]),
                    (16, &[]),
                    (60, &[7, 43]),
                    (31, &[0, 15, 16, 16, 30, 31, 99]),
                    (1798, &[900, 3]),
                ] {
                    let mut stream = Vec::new();
                    let out = (std::path::Path::new("black"), &mut stream);
                    super::black_video((frames, starts), standard, wide, out)?;
                    let counted = super::black_bytes((frames, starts), standard, wide, File);
                    let made = u64::try_from(stream.len())?;
                    assert_eq!(counted, made, "{standard:?} {wide} {frames} {starts:?}");
                    // On a DVD, whole packs: each GOP's, and as many as its bytes take.
                    let packed = super::black_bytes((frames, starts), standard, wide, Packed);
                    assert_eq!(packed % 2016, 0);
                    assert!(packed >= made * 2016 / 2025, "{packed} for {made}");
                    let gops = gops_of(&stream);
                    let most: u64 = gops.iter().map(|gop| gop.div_ceil(2015) * 2016).sum();
                    assert!(packed <= most, "{packed} for {gops:?}");
                    let counted = super::black_gops((frames, starts), standard);
                    assert_eq!(
                        counted,
                        u64::try_from(gops.len())?,
                        "{standard:?} {frames} {starts:?}"
                    );
                }
            }
        }
        Ok(())
    }

    fn timeline_of(
        project: &Project,
        id: disccraft_project::TimelineId,
    ) -> Result<&disccraft_project::Timeline, Box<dyn Error>> {
        Ok(project.timelines.get(&id).ok_or("no timeline")?)
    }

    /// M6.723: a soundtrack made by the AC-3 encoder before M9.124 (`ac3-1`) is not used again: the cached WAV is
    /// encoded anew, and the old soundtrack goes.
    #[test]
    fn an_older_encoders_soundtrack_is_made_again() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("ac3-again")?;
        // A tenth of a second of a 1 kHz tone, stereo, 48 kHz, 16 bits.
        let frames = 4_800_u32;
        let mut wav = b"RIFF".to_vec();
        wav.extend_from_slice(&(36 + frames * 4).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16_u32.to_le_bytes());
        wav.extend_from_slice(&[1, 0, 2, 0]);
        wav.extend_from_slice(&48_000_u32.to_le_bytes());
        wav.extend_from_slice(&192_000_u32.to_le_bytes());
        wav.extend_from_slice(&[4, 0, 16, 0]);
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(frames * 4).to_le_bytes());
        for frame in 0..frames {
            let phase = f64::from(frame) * std::f64::consts::TAU * 1_000.0 / 48_000.0;
            let sample = (phase.sin() * 8_000.0) as i16;
            wav.extend_from_slice(&sample.to_le_bytes());
            wav.extend_from_slice(&sample.to_le_bytes());
        }
        let source = dir.join("sound.wav");
        fs::write(&source, wav)?;
        let old = dir.join("sound.ac3-1.ac3");
        fs::write(&old, b"made by the encoder before")?;

        let made = super::ac3_soundtrack(&source)?;
        assert_eq!(made, dir.join("sound.ac3-2.ac3"));
        assert_eq!(
            fs::read(&made)?.get(..2),
            Some(&[0x0B, 0x77][..]),
            "an AC-3 frame"
        );
        assert!(!old.exists(), "the old soundtrack goes");
        // The next build takes the new one as it is.
        let stamp = fs::metadata(&made)?.modified()?;
        assert_eq!(super::ac3_soundtrack(&source)?, made);
        assert_eq!(fs::metadata(&made)?.modified()?, stamp);

        // M6.1322: at a rate chosen for it, a soundtrack of its own beside it, at that rate (the next rate AC-3 has).
        let rate = |path: &Path| -> Result<Option<u32>, Box<dyn Error>> {
            Ok(disccraft_psmux::es::ac3::first_frame_bit_rate_kbps(
                &fs::read(path)?,
            ))
        };
        assert_eq!(rate(&made)?, Some(192));
        for (chosen, kbps) in [(448, 448), (96, 96), (200, 224)] {
            let own = super::ac3_soundtrack_at(&source, Some(chosen))?;
            assert_eq!(own, dir.join(format!("sound.ac3-2-{chosen}.ac3")));
            assert_eq!(rate(&own)?, Some(kbps));
        }
        assert!(made.is_file());
        Ok(())
    }

    /// A clip moved along its track: its WAV gets that much silence in front, sample for sample.
    #[test]
    fn a_moved_audio_clip_starts_with_silence() {
        assert_eq!(super::delay_samples(0, VideoStandard::Ntsc), 0);
        // 30 NTSC frames are 1.001 s; 25 PAL frames one second.
        assert_eq!(super::delay_samples(30, VideoStandard::Ntsc), 48_048);
        assert_eq!(super::delay_samples(1, VideoStandard::Ntsc), 1602);
        assert_eq!(super::delay_samples(25, VideoStandard::Pal), 48_000);

        let dir = std::env::temp_dir().join(format!("disccraft-delay-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // A stereo WAV with a "LIST" chunk before its data, and a data length that says more than is there.
        let sound: Vec<u8> = (1..=40u8).collect();
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF\0\0\0\0WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&[1, 0, 2, 0, 0x80, 0xBB, 0, 0, 0, 0xEE, 2, 0, 4, 0, 16, 0]);
        wav.extend_from_slice(b"LIST");
        wav.extend_from_slice(&3u32.to_le_bytes());
        wav.extend_from_slice(b"abc\0");
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&1000u32.to_le_bytes());
        wav.extend_from_slice(&sound);
        // A torn last frame is left out.
        wav.extend_from_slice(&[9, 9]);
        let input = dir.join("in.wav");
        std::fs::write(&input, &wav).unwrap();
        let out = super::delayed_wav(&input, &dir, "key", 3).unwrap();
        assert_eq!(out.file_name().unwrap(), "key.delay3.wav");
        let made = std::fs::read(&out).unwrap();
        assert_eq!(&made[0..4], b"RIFF");
        assert_eq!(
            u32::from_le_bytes(made[4..8].try_into().unwrap()),
            36 + 12 + 40
        );
        assert_eq!(&made[20..36], &wav[20..36]);
        assert_eq!(&made[36..40], b"data");
        assert_eq!(
            u32::from_le_bytes(made[40..44].try_into().unwrap()),
            12 + 40
        );
        assert_eq!(&made[44..56], &[0u8; 12]);
        assert_eq!(&made[56..], &sound[..]);
        // Asked again, it is there already.
        std::fs::remove_file(&input).unwrap();
        assert_eq!(super::delayed_wav(&input, &dir, "key", 3).unwrap(), out);
        // Not a WAV: refused, nothing left behind.
        let junk = dir.join("junk.wav");
        std::fs::write(&junk, b"not a wave file at all").unwrap();
        assert!(super::delayed_wav(&junk, &dir, "junk", 3).is_err());
        assert!(!dir.join("junk.delay3.wav").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    use super::{
        AC3_STEREO_BITRATE, AudioKind, Budget, LPCM_STEREO_BITRATE, MAX_MUX_VIDEO_BITRATE,
        TICKS_PER_SECOND, TranscodeStatus, VideoStandard, audio_cache_key, audio_kind,
        budget_with_probe, clips_to_transcode, estimate_with_probe, fnv1a64, is_passthrough,
        max_bitrate_for_audio_bitrate, passes_through, slideshow_cache_key, transcode_status,
        video_fits_as_is,
    };
    use crate::DvdError;
    use disccraft_project::{Capacity, DiscKind, Project, Tick};
    use disccraft_test_support::TempDir;
    use std::error::Error;
    use std::fs;
    use std::io::Write;
    use std::path::{Path, PathBuf};

    const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;

    #[test]
    fn fnv1a64_known_values() {
        assert_eq!(fnv1a64(b"", FNV_OFFSET), FNV_OFFSET);
        assert_eq!(fnv1a64(b"a", FNV_OFFSET), 0xaf63dc4c8601ec8c);
    }

    #[test]
    fn is_passthrough_checks_sequence_header() -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new("prepare-sequence-header")?;
        let path = dir.join("video.m2v");
        write_sequence_header(&path)?;

        assert!(is_passthrough(&path, VideoStandard::Ntsc));
        assert!(!is_passthrough(&path, VideoStandard::Pal));
        // The smaller DVD picture sizes: sequence headers of 704x480, 352x480 and 352x240 at 29.97, 4:3, 4 Mbps;
        // 352 wide is 4:3 only, and other sizes are not DVD sizes.
        let header = |width: u16, height: u16, aspect: u8| {
            let [w_hi, w_lo] = (width << 4).to_be_bytes();
            let [h_hi, h_lo] = height.to_be_bytes();
            vec![
                0,
                0,
                1,
                0xB3,
                w_hi,
                w_lo | h_hi,
                h_lo,
                (aspect << 4) | 4,
                0x09,
                0xC4,
                0x20,
            ]
        };
        let size = |width, height, aspect| {
            super::first_sequence_header_size(&header(width, height, aspect), VideoStandard::Ntsc)
        };
        assert_eq!(size(720, 480, 2), Some((720, 480)));
        assert_eq!(size(704, 480, 3), Some((704, 480)));
        assert_eq!(size(352, 480, 2), Some((352, 480)));
        assert_eq!(size(352, 240, 2), Some((352, 240)));
        assert_eq!(size(352, 480, 3), None);
        assert_eq!(size(640, 480, 2), None);
        assert_eq!(size(352, 288, 2), None);

        let mp4 = dir.join("video.mp4");
        write_sequence_header(&mp4)?;

        assert!(!is_passthrough(&mp4, VideoStandard::Ntsc));

        Ok(())
    }

    /// M6.770: a DVD-sized stream goes on the disc as it is only when it starts with a closed GOP: one cut out of a
    /// longer recording at an open GOP, or in the middle of one, is transcoded (the build's parser refuses it).
    #[test]
    fn a_stream_cut_out_of_a_longer_one_is_transcoded() -> Result<(), Box<dyn Error>> {
        // 720x480, 4:3, 29.97: a sequence header and its extension, a GOP header, an I picture and its extension.
        let sequence = [
            0, 0, 1, 0xB3, 0x2D, 0x01, 0xE0, 0x24, 0x13, 0x88, 0x23, 0x80, 0, 0, 1, 0xB5, 0x14,
            0x8A, 0, 1, 0, 0,
        ];
        let gop = |closed: bool| [0, 0, 1, 0xB8, 0, 8, 0x0B, if closed { 0x40 } else { 0 }];
        let picture = [
            0, 0, 1, 0, 0, 0x8F, 0xFF, 0xF8, 0, 0, 1, 0xB5, 0x8F, 0xFF, 0xF3, 0x41, 0x80, 0, 0, 0,
            1, 1,
        ];
        let data = vec![0xFF; 4096];
        let dir = TempDir::new("prepare-cut-out")?;
        for (number, (name, bytes, whole)) in [
            (
                "a closed GOP",
                [&sequence[..], &gop(true), &picture, &data].concat(),
                true,
            ),
            (
                "an open GOP",
                [&sequence[..], &gop(false), &picture, &data].concat(),
                false,
            ),
            (
                "the middle of a GOP",
                [&picture[..], &data, &sequence, &gop(true), &picture, &data].concat(),
                false,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let path = dir.join(format!("{number}.m2v"));
            fs::write(&path, bytes)?;
            assert_eq!(is_passthrough(&path, VideoStandard::Ntsc), whole, "{name}");
            let size = super::dvd_picture_size(&path, VideoStandard::Ntsc);
            assert_eq!(size, whole.then_some((720, 480)), "{name}");
        }
        Ok(())
    }

    #[test]
    fn estimate_lists_the_size_of_each_timeline() -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new("prepare-estimate")?;
        let m2v = dir.join("video.m2v");
        write_sequence_header(&m2v)?;
        let size = fs::metadata(&m2v)?.len();

        let mut project = Project::default();
        let compliant = project.add_asset(&m2v)?;
        let movie = project.add_asset(Path::new("movie.mp4"))?;
        let as_is = project.add_timeline(compliant, None)?;
        let transcoded = project.add_timeline(movie, None)?;

        let probe = |_path: &Path| Ok::<f64, DvdError>(60.0);
        let estimate = estimate_with_probe(&project, &probe)?;

        let sizes: Vec<_> = estimate.timelines.clone();
        // M6.498: each with what multiplexing adds to it (M6.1703: its sound's packs apart, and in each of its VOBUs; of a
        // video whose GOPs cannot be read, as of this one, as many as there may be).
        let vobus = |id| {
            let timeline = project.timelines.get(&id);
            timeline.map_or((0, 0), |timeline| {
                super::timeline_vobus(&project, timeline, &probe)
            })
        };
        let muxed = |bytes: u64, sound: u64, id| {
            let sound = sound as f64 * 8.0;
            bytes + super::dvd_mux(bytes, (sound, 0.0), (60.0, vobus(id)), VideoStandard::Ntsc)
        };
        assert_eq!(sizes.first(), Some(&(as_is, muxed(size, 0, as_is))));
        // 60 seconds at the video bitrate plus its AC-3 soundtrack, in 150 VOBUs and one more for its chapter's cell and for a
        // layer break.
        assert_eq!((vobus(as_is), vobus(transcoded)), ((152, 0), (152, 0)));
        let sound = 60 * u64::from(AC3_STEREO_BITRATE) / 8;
        let expected = (60 * u64::from(estimate.video_bitrate)) / 8 + sound;
        assert_eq!(
            sizes.get(1),
            Some(&(transcoded, muxed(expected, sound, transcoded)))
        );
        Ok(())
    }

    /// M6.1703: a DVD's title of `stream_bytes`, `sound_bytes` of them sound, of one chapter playing `seconds` (NTSC), with
    /// what its multiplexing adds.
    fn muxed_title(stream_bytes: u64, sound_bytes: u64, seconds: f64) -> u64 {
        let vobus = super::most_vobus(seconds, 2);
        let sound = sound_bytes as f64 * 8.0;
        let standard = VideoStandard::Ntsc;
        stream_bytes + super::dvd_mux(stream_bytes, (sound, 0.0), (seconds, (vobus, 0)), standard)
    }

    /// M6.1712: a disc whose sound takes more than it leaves the converted video (of a small capacity of its own) says so
    /// without a rate below 0, and with the least that is needed: a DVD, and a Blu-ray Disc in SD as MPEG-2 (as H.264, its
    /// video is counted as HD video is, which said 0). It said "3600 s at -171 kbit/s" (alpha.31 too).
    #[test]
    fn a_disc_whose_sound_takes_it_all_tells_no_rate_below_nothing() -> Result<(), Box<dyn Error>> {
        let probe = |_path: &Path| Ok::<f64, DvdError>(3600.0);
        for kind in [DiscKind::Dvd, DiscKind::BluRay] {
            let mut project = Project::default();
            project.settings.kind = kind;
            project.settings.bd_video = disccraft_project::BdVideo::Sd;
            project.settings.bd_codec = disccraft_project::BdCodec::Mpeg2;
            project.settings.capacity = Capacity::Custom { bytes: 10_000_000 };
            let video = project.add_asset(Path::new("movie.mp4"))?;
            project.add_timeline(video, None)?;
            let told = estimate_with_probe(&project, &probe).err();
            assert_eq!(
                told.map(|error| error.to_string()).as_deref(),
                Some(
                    "invalid: the timelines are too long for the disc capacity (3600 s at 0 kbit/s; at least 1000 \
                     kbit/s is needed)"
                ),
                "{kind:?}"
            );
        }
        Ok(())
    }

    /// M6.1712: the estimate of an SD Blu-ray counts the titles it makes in another format (HD, or the other TV system's
    /// SD: [`crate::hd_on_sd`]) among what is converted, their seconds as they are and at the rates they are encoded at: a
    /// PAL disc of NTSC video, of which the build converts all at 8 Mbit/s, was said to convert nothing, and with SD titles
    /// beside them their seconds were left out. (The HD budget counts such a title as the part of a second of HD it takes.)
    #[test]
    fn an_sd_blu_rays_titles_of_another_format_are_counted_as_converted()
    -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("prepare-other-format")?;
        let (ntsc, sd) = (dir.join("ntsc.m2v"), dir.join("sd.m2v"));
        disccraft_test_support::made::video(&ntsc)?;
        // (Its 180 pictures of 30000/1001.)
        let seconds = f64::from(disccraft_test_support::made::VIDEO_FRAMES) * 1001.0 / 30000.0;
        let probe = |_path: &Path| Ok::<f64, DvdError>(seconds);
        let mut project = Project::default();
        project.settings.kind = DiscKind::BluRay;
        project.settings.standard = VideoStandard::Pal;
        project.settings.bd_video = disccraft_project::BdVideo::Sd;
        project.settings.bd_codec = disccraft_project::BdCodec::Mpeg2;
        // (NTSC video on a PAL disc: the build encodes it as it does HD, at the share of an SD title.)
        let other = project.add_asset(&ntsc)?;
        let id = project.add_timeline(other, None)?;
        let timeline = project.timelines.get(&id).ok_or("no timeline")?;
        assert!(crate::hd_on_sd(&project, timeline));
        let hd = super::hd_budget::hd_budget_with_probe(&project, &probe)?.ok_or("no HD budget")?;
        let hd_rate = hd.target_kbps * 1000;
        let own_rate = super::hd_on_sd_title_bitrate(&project, timeline, hd_rate);
        assert_eq!((hd_rate, own_rate), (25_000_000, 8_000_000));
        let estimate = estimate_with_probe(&project, &probe)?;
        let of = |estimate: &super::Estimate| {
            (
                (estimate.transcode_seconds * 1000.0).round() / 1000.0,
                estimate.video_bitrate,
                estimate.hd_on_sd_bitrate,
            )
        };
        assert_eq!(of(&estimate), (6.006, own_rate, hd_rate));
        // With an SD title beside it: the seconds of both, the SD titles' rate.
        let sd = project.add_asset(&sd)?;
        project.add_timeline(sd, None)?;
        let budget = budget_with_probe(&project, &probe)?;
        let hd = super::hd_budget::hd_budget_with_probe(&project, &probe)?.ok_or("no HD budget")?;
        let estimate = estimate_with_probe(&project, &probe)?;
        assert_eq!(
            of(&estimate),
            (12.012, budget.video_bitrate, hd.target_kbps * 1000)
        );
        Ok(())
    }

    /// M6.1703: a disc whose estimate fits at the rate fitted to 96 % of it keeps that rate, and so the videos made at it (a
    /// DVD-5 of two to four hours, one of two with PCM sound, a DVD-9 of six and of eight); one whose VOBUs, as many as a title
    /// may have, and what their last packs leave empty take more than the 4 % left them (a DVD-5 of five to eight hours, one
    /// of three with PCM sound, a DVD-9 of ten) has the highest rate at which its estimate fits, within 64 kB of the disc, and
    /// no more than 3 % lower. They kept the rate, and their estimates said up to 97 MB more than the disc.
    #[test]
    fn a_dvd_whose_estimate_does_not_fit_has_the_rate_at_which_it_does()
    -> Result<(), Box<dyn Error>> {
        let probe = |_path: &Path| Ok::<f64, DvdError>(3600.0);
        let rates = |capacity: Capacity, hours: usize, pcm: bool| -> Result<_, Box<dyn Error>> {
            let mut project = Project::default();
            project.settings.capacity = capacity;
            let video = project.add_asset(Path::new("movie.mp4"))?;
            if pcm {
                let asset = project.assets.get_mut(&video).ok_or("no asset")?;
                asset.transcode_audio = disccraft_project::TranscodeAudio::Pcm;
            }
            for _ in 0..hours {
                project.add_timeline(video, None)?;
            }
            // The rate fitted to 96 % of the disc (and to what the packs of PCM leave empty, M6.1038).
            let extras = super::Extras::of(&project, &probe);
            let room = super::sd_room_bits(&project, &probe, extras)?;
            let scan = super::scan_with_hd_on_sd(&project, &probe)?;
            let most = max_bitrate_for_audio_bitrate(scan.largest_audio_bitrate, DiscKind::Dvd)?;
            let fitted = super::allocate_video_bitrate(room, &scan, most)?;
            let fitted =
                super::beside_empty_packs(&project, &probe, extras, (&scan, room, fitted))?;
            let budget = budget_with_probe(&project, &probe)?;
            let estimate = estimate_with_probe(&project, &probe)?;
            assert_eq!(estimate.video_bitrate, budget.video_bitrate);
            Ok((fitted, budget.video_bitrate, estimate.estimated_bytes))
        };
        for (capacity, hours, pcm) in [
            (Capacity::Dvd5, 2, false),
            (Capacity::Dvd5, 3, false),
            (Capacity::Dvd5, 4, false),
            (Capacity::Dvd5, 2, true),
            (Capacity::Dvd9, 6, false),
            (Capacity::Dvd9, 8, false),
        ] {
            let (fitted, rate, estimated) = rates(capacity, hours, pcm)?;
            assert_eq!(rate, fitted, "{capacity:?} {hours} {pcm}");
            assert!(estimated <= capacity.bytes(), "{capacity:?} {hours} {pcm}");
        }
        for (capacity, hours, pcm) in [
            (Capacity::Dvd5, 5, false),
            (Capacity::Dvd5, 6, false),
            (Capacity::Dvd5, 8, false),
            (Capacity::Dvd5, 3, true),
            (Capacity::Dvd9, 10, false),
        ] {
            let (fitted, rate, estimated) = rates(capacity, hours, pcm)?;
            assert!(rate < fitted, "{capacity:?} {hours} {pcm}: {rate}");
            // (No more than 3 % lower.)
            assert!(
                u64::from(rate) * 100 > u64::from(fitted) * 97,
                "{capacity:?} {hours} {pcm}: {rate} of {fitted}"
            );
            let room = capacity.bytes().checked_sub(estimated);
            assert!(
                room.is_some_and(|room| room < 65_536),
                "{capacity:?} {hours} {pcm}: {estimated}"
            );
        }
        Ok(())
    }

    /// M6.1703: a title whose video goes on as it is has as many VOBUs as the GOPs it plays (a VOBU is one GOP or more, M6.914),
    /// and the multiplexing is counted of them: of 40 GOPs of 15 pictures 43 (for its chapter's cell and a layer break, and a
    /// part of one), of the 20 GOPs of half a second it is trimmed to 23. As of 2.5 VOBUs a second, the most there may be, they
    /// would be 53 and 28, and a DVD-5 of 75 minutes of video of 1.67 VOBUs a second counted 11.5 MB more than it takes (its
    /// estimate is 0.9 MB more than its image).
    #[test]
    fn a_kept_videos_vobus_are_its_gops() -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new("prepare-kept-vobus")?;
        let m2v = dir.join("kept.m2v");
        fs::write(
            &m2v,
            super::gops::tests::video(VideoStandard::Ntsc, &[15; 40], false)?,
        )?;
        let mut project = Project::default();
        let asset = project.add_asset(&m2v)?;
        let id = project.add_timeline(asset, None)?;
        let probe = |_path: &Path| Ok::<f64, DvdError>(600.0 * 1001.0 / 30_000.0);
        assert!(passes_through(&project, &m2v));
        let vobus = |project: &Project| -> Result<(u64, u64), Box<dyn Error>> {
            let timeline = project.timelines.get(&id).ok_or("no timeline")?;
            Ok(super::timeline_vobus(project, timeline, &probe))
        };
        assert_eq!(vobus(&project)?, (43, 0));
        let timeline = project.timeline_mut(id).ok_or("no timeline")?;
        timeline.video_trims = vec![disccraft_project::ClipTrim {
            start: 150,
            end: Some(450),
        }];
        assert_eq!(vobus(&project)?, (23, 0));
        Ok(())
    }

    /// M6.1717: the transcode status and the room a build asks for in the cache of many videos, each in a title of its own
    /// and each converted, go through the clips of the project a few times, not once for each video: the conversions of
    /// each (M6.1713) went through all the timelines (3,000 videos took 166 s to tell, in a test build).
    #[test]
    fn the_status_of_many_videos_goes_through_the_clips_a_few_times() -> Result<(), Box<dyn Error>>
    {
        let dir = TempDir::new("prepare-status-many")?;
        let first = dir.join("v0.m2v");
        disccraft_test_support::made::video(&first)?;
        let cache = dir.join("cache");
        fs::create_dir_all(&cache)?;
        let told = |videos: usize| -> Result<(u64, usize, u64), Box<dyn Error>> {
            let mut project = Project::default();
            for at in 0..videos {
                let path = dir.join(format!("v{at}.m2v"));
                if !path.is_file() {
                    fs::copy(&first, &path)?;
                }
                let asset = project.add_asset(&path)?;
                project.set_asset_transcode(asset, Some(4_000))?;
                let _ = project.add_timeline(asset, Some(format!("T{at}")))?;
            }
            let before = crate::clip_walks();
            let status = transcode_status(&project, Some(&cache));
            let room = super::cache_room::converted_video_bytes(&project, &cache);
            let walks = crate::clip_walks() - before;
            let unmade = status.values();
            let unmade = unmade.filter(|status| **status == TranscodeStatus::Untranscoded);
            Ok((walks, unmade.count(), room))
        };
        let (few, few_unmade, few_room) = told(3)?;
        let (many, many_unmade, many_room) = told(30)?;
        assert_eq!(
            (few_unmade, many_unmade, many_room),
            (3, 30, few_room * 10),
            "the room of 3 videos {few_room}"
        );
        assert!(
            many <= few,
            "{few} walks through the clips for 3 videos, {many} for 30"
        );
        Ok(())
    }

    /// M6.1722: the status of the videos that an HD Blu-ray's build encodes itself makes no key of a DVD's conversion of
    /// them, which that build does not make: it made one of each (its groups of pictures found, its settings worked out,
    /// its file asked what it is), and then the Blu-ray's status was asked in its place.
    #[test]
    fn the_status_of_an_hd_blu_rays_videos_makes_no_key_of_a_dvds_conversion()
    -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new("prepare-status-hd-keys")?;
        let cache = dir.join("cache");
        fs::create_dir_all(&cache)?;
        let mut project = Project::default();
        project.settings.kind = DiscKind::BluRay;
        project.settings.bd_video = disccraft_project::BdVideo::Hd720p23;
        for at in 0..3 {
            let path = dir.join(format!("v{at}.m2v"));
            disccraft_test_support::made::video(&path)?;
            let asset = project.add_asset(&path)?;
            // (Encoded by the build itself: a Blu-ray preset of its own.)
            let found = project.assets.get_mut(&asset).ok_or("no asset")?;
            found.bluray_transcode = Some(disccraft_project::BlurayTranscode {
                kbps: 8_000,
                max_kbps: 12_000,
                preset: String::new(),
                quality: disccraft_project::BEST_QUALITY,
                mode: disccraft_project::TranscodeMode::Vbr,
            });
            let _ = project.add_timeline(asset, Some(format!("T{at}")))?;
        }
        let before = super::SEEDS.get();
        let status = transcode_status(&project, Some(&cache));
        let keys = super::SEEDS.get() - before;
        let unmade = status.values();
        let unmade = unmade.filter(|status| **status == TranscodeStatus::Untranscoded);
        assert_eq!((keys, unmade.count()), (0, 3));
        Ok(())
    }

    /// M6.1722: the keys of the conversions of many videos find the asset of each file among the assets of each file, found
    /// once ([`crate::project_look::first_asset_of`]): each of some ten settings of each key went through all the assets
    /// for it (of 1,000 videos, some ten times a million paths compared).
    #[test]
    fn the_keys_of_many_videos_go_through_the_assets_a_few_times() -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new("prepare-status-asset-walks")?;
        let first = dir.join("v0.m2v");
        disccraft_test_support::made::video(&first)?;
        let cache = dir.join("cache");
        fs::create_dir_all(&cache)?;
        let told = |videos: usize| -> Result<(u64, usize), Box<dyn Error>> {
            let mut project = Project::default();
            for at in 0..videos {
                let path = dir.join(format!("v{at}.m2v"));
                if !path.is_file() {
                    fs::copy(&first, &path)?;
                }
                let asset = project.add_asset(&path)?;
                project.set_asset_transcode(asset, Some(4_000))?;
                let _ = project.add_timeline(asset, Some(format!("T{at}")))?;
            }
            let before = crate::project_look::asset_walks();
            let status = transcode_status(&project, Some(&cache));
            let _ = super::cache_room::converted_video_bytes(&project, &cache);
            let walks = crate::project_look::asset_walks() - before;
            let unmade = status.values();
            let unmade = unmade.filter(|status| **status == TranscodeStatus::Untranscoded);
            Ok((walks, unmade.count()))
        };
        let (few, few_unmade) = told(3)?;
        let (many, many_unmade) = told(30)?;
        assert_eq!((few_unmade, many_unmade), (3, 30));
        assert!(
            many <= few,
            "{few} walks through the assets for 3 videos, {many} for 30"
        );
        Ok(())
    }

    /// M6.1722: whether a title of another shape plays each of many videos finds the titles of each from the clips of each
    /// file, found once ([`super::timelines_playing`]): each video asked each timeline whether it plays it (of 1,000 videos
    /// in a title each, a million questions, half the time of a DVD's transcode status).
    #[test]
    fn the_shapes_of_many_videos_titles_are_found_without_asking_each_timeline()
    -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new("prepare-status-shapes")?;
        let first = dir.join("v0.m2v");
        disccraft_test_support::made::video(&first)?;
        let told = |videos: usize| -> Result<(u64, usize), Box<dyn Error>> {
            let mut project = Project::default();
            for at in 0..videos {
                let path = dir.join(format!("v{at}.m2v"));
                if !path.is_file() {
                    fs::copy(&first, &path)?;
                }
                let asset = project.add_asset(&path)?;
                let _ = project.add_timeline(asset, Some(format!("T{at}")))?;
            }
            let before = super::TIMELINES_ASKED.get();
            let status = transcode_status(&project, None);
            let asked = super::TIMELINES_ASKED.get() - before;
            let unneeded = status.values();
            let unneeded = unneeded.filter(|status| **status == TranscodeStatus::Unneeded);
            Ok((asked, unneeded.count()))
        };
        let (few, few_unneeded) = told(3)?;
        let (many, many_unneeded) = told(30)?;
        assert_eq!((few_unneeded, many_unneeded), (3, 30));
        assert!(
            many <= few * 10,
            "{few} timelines asked for 3 videos, {many} for 30"
        );
        Ok(())
    }

    /// M6.1722: the keys of a file's conversions (and of their scans) are the same while the project is looked at (the
    /// settings of the file found among the assets of each file, found once) as they were (found by going through all the
    /// assets), of a file that two assets are, the first without settings of its own and the second at a rate of its own,
    /// and of a file of one: what was made before is used as it is.
    #[test]
    fn the_keys_of_a_files_conversions_are_as_they_were_while_the_project_is_looked_at()
    -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new("prepare-keys-looked")?;
        let (twice, once) = (dir.join("twice.m2v"), dir.join("once.m2v"));
        disccraft_test_support::made::video(&twice)?;
        fs::copy(&twice, &once)?;
        let mut project = Project::default();
        for path in [&twice, &twice, &once] {
            let asset = project.add_asset(path)?;
            let _ = project.add_timeline(asset, None)?;
        }
        let rated = project.assets.keys().nth(1).copied().ok_or("no asset")?;
        project.set_asset_transcode(rated, Some(3_000))?;
        let budget = super::budget(&project)?;
        let keys = |project: &Project| -> Result<(Vec<String>, u64), DvdError> {
            let before = crate::project_look::asset_walks();
            let mut keys = Vec::new();
            for path in [&twice, &once] {
                for wide in [false, true] {
                    keys.push(super::cache_key(project, path, &budget, (wide, &[]))?);
                    keys.push(super::scan_key(project, path, (wide, &[]))?);
                }
            }
            Ok((keys, crate::project_look::asset_walks() - before))
        };
        let (were, walks) = keys(&project)?;
        let (are, looked_walks) = {
            let _look = crate::project_look::ProjectLook::new(&project);
            keys(&project)?
        };
        assert_eq!(
            (are, walks > 0, looked_walks),
            (were.clone(), true, 0),
            "the keys as they were {were:?}"
        );
        Ok(())
    }

    #[test]
    fn transcode_status_classifies_assets() -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new("prepare-status")?;
        let m2v = dir.join("video.m2v");
        write_sequence_header(&m2v)?;
        let mp3 = dir.join("music.mp3");
        fs::write(&mp3, b"not really mp3")?;
        let cache = dir.join("cache");
        fs::create_dir_all(&cache)?;

        let mut project = Project::default();
        let compliant = project.add_asset(&m2v)?;
        let other_video = project.add_asset(Path::new("missing-source.mp4"))?;
        let wav = project.add_asset(Path::new("narration.wav"))?;
        let music = project.add_asset(&mp3)?;
        let still = project.add_asset(Path::new("cover.png"))?;

        let status = transcode_status(&project, None);
        assert_eq!(status.get(&compliant), Some(&TranscodeStatus::Unneeded));
        assert_eq!(
            status.get(&other_video),
            Some(&TranscodeStatus::Untranscoded)
        );
        assert_eq!(status.get(&wav), Some(&TranscodeStatus::Unneeded));
        assert_eq!(status.get(&music), Some(&TranscodeStatus::Untranscoded));
        assert_eq!(status.get(&still), Some(&TranscodeStatus::NotApplicable));

        // M6.315: a DVD quality preset of its own transcodes a video that fits all the same (Encore's preset picked
        // for a DVD-compliant asset); it still fits, so "Don't Transcode" (no setting) puts it back.
        assert!(video_fits_as_is(&project, compliant));
        assert!(!video_fits_as_is(&project, other_video));
        assert!(!video_fits_as_is(&project, still));
        // M6.324: asked for each kind of disc, whatever the project's.
        assert!(super::video_fits_disc(
            &project,
            compliant,
            disccraft_project::DiscKind::Dvd
        ));
        assert!(!super::video_fits_disc(
            &project,
            other_video,
            disccraft_project::DiscKind::BluRay
        ));
        assert!(!super::video_fits_disc(
            &project,
            still,
            disccraft_project::DiscKind::Dvd
        ));
        // M6.325: and for a Blu-ray format being chosen: the SD MPEG-2 fits an SD title, not an HD one.
        assert!(super::video_fits_bluray_as(
            &project,
            compliant,
            super::BdVideo::Sd
        ));
        assert!(!super::video_fits_bluray_as(
            &project,
            compliant,
            super::BdVideo::Hd1080p23
        ));
        assert!(!super::video_fits_bluray_as(
            &project,
            still,
            super::BdVideo::Sd
        ));
        project.set_asset_transcode(compliant, Some(4_000))?;
        let status = transcode_status(&project, None);
        assert_eq!(status.get(&compliant), Some(&TranscodeStatus::Untranscoded));
        assert!(video_fits_as_is(&project, compliant));
        assert!(!passes_through(&project, &m2v));
        // On a Blu-ray the DVD setting does not count.
        project.settings.kind = disccraft_project::DiscKind::BluRay;
        assert!(passes_through(&project, &m2v));
        project.settings.kind = disccraft_project::DiscKind::Dvd;
        project.set_asset_transcode(compliant, None)?;
        assert!(passes_through(&project, &m2v));

        // A finished audio transcode (the file and its marker) in the cache.
        let key = audio_cache_key(&mp3)?;
        fs::write(cache.join(format!("{key}.wav")), b"")?;
        fs::write(cache.join(format!("{key}.ok")), b"")?;
        let status = transcode_status(&project, Some(&cache));
        assert_eq!(status.get(&music), Some(&TranscodeStatus::Transcoded));
        Ok(())
    }

    #[test]
    fn budget_clamps_single_long_timeline() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        project.settings.capacity = Capacity::Dvd5;

        let asset = project.add_asset(Path::new("fake.mp4"))?;
        project.add_timeline(asset, None)?;

        let budget = budget_with_probe(&project, &|_path: &Path| Ok::<f64, DvdError>(3600.0))?;

        assert_eq!(budget.video_bitrate, 8_000_000);
        assert_eq!(
            budget.max_bitrate,
            MAX_MUX_VIDEO_BITRATE - AC3_STEREO_BITRATE
        );

        Ok(())
    }

    /// M6.868: a video that plays in place of a chapter is converted too, and gets a rate: beside video that goes on the
    /// disc as it is it got none, and the build stopped; beside others it took from the reserve.
    #[test]
    fn a_chapters_alternative_is_in_the_budget() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("alternative-budget")?;
        let kept = dir.path().join("film.m2v");
        write_sequence_header(&kept)?;
        // Two hours each.
        let probe = |_path: &Path| Ok::<f64, DvdError>(7200.0);
        let mut rates = Vec::new();
        for first in [kept.as_path(), Path::new("film.mp4")] {
            let mut project = Project::default();
            project.settings.capacity = Capacity::Dvd9;
            let film = project.add_asset(first)?;
            let other = project.add_asset(Path::new("other.mp4"))?;
            let timeline = project.add_timeline(film, None)?;
            let before = budget_with_probe(&project, &probe)?;
            let found = project.timeline_mut(timeline).ok_or("timeline")?;
            found
                .parental_chapters
                .push(disccraft_project::ParentalChapter {
                    chapter: 0,
                    level: 5,
                    alternative: other,
                });
            let budget = budget_with_probe(&project, &probe)?;
            rates.push((before.video_bitrate, budget.video_bitrate));
            assert!(budget.max_bitrate < MAX_MUX_VIDEO_BITRATE);
        }
        let [(none, alone), (one, two)] = rates[..] else {
            return Err("rates".into());
        };
        assert_eq!(none, 0);
        assert!((7_000_000..=8_000_000).contains(&alone), "{alone}");
        assert_eq!(one, alone);
        assert!((4_000_000..=4_600_000).contains(&two), "{two}");
        Ok(())
    }

    /// M6.251: a video with a bit rate of its own is transcoded at it, and the others share what it leaves.
    #[test]
    fn an_assets_own_bit_rate_is_taken_off_the_budget() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        project.settings.capacity = Capacity::Dvd5;
        let first = project.add_asset(Path::new("first.mp4"))?;
        let second = project.add_asset(Path::new("second.mp4"))?;
        let one = project.add_timeline(first, None)?;
        let two = project.add_timeline(second, None)?;
        // Two titles of 80 minutes: 3.5 Mbit/s each fits.
        let probe = |_path: &Path| Ok::<f64, DvdError>(4800.0);
        let shared = budget_with_probe(&project, &probe)?.video_bitrate;
        assert!((3_400_000..3_700_000).contains(&shared), "{shared}");
        let even = estimate_with_probe(&project, &probe)?;

        // The first at 2 Mbit/s: the second gets what that leaves.
        project.set_asset_transcode(first, Some(2_000))?;
        assert_eq!(super::fixed_video_bitrate(&project, first), Some(2_000_000));
        assert_eq!(super::fixed_video_bitrate(&project, second), None);
        let budget = budget_with_probe(&project, &probe)?;
        assert!(
            (4_900_000..5_300_000).contains(&budget.video_bitrate),
            "{budget:?}"
        );
        let estimate = estimate_with_probe(&project, &probe)?;
        let bytes = |estimate: &super::Estimate, id| {
            estimate
                .timelines
                .iter()
                .find(|(timeline, _)| *timeline == id)
                .map_or(0, |(_, bytes)| *bytes)
        };
        // 80 minutes at 2 Mbit/s and 192 kbit/s of sound, multiplexed (M6.498).
        let expected = 4800 * (2_000_000 + u64::from(AC3_STEREO_BITRATE)) / 8;
        let expected = muxed_title(expected, 4800 * u64::from(AC3_STEREO_BITRATE) / 8, 4800.0);
        assert!(bytes(&estimate, one).abs_diff(expected) < 1_000);
        assert!(bytes(&estimate, one) < bytes(&even, one));
        assert!(bytes(&estimate, two) > bytes(&even, two));
        assert!(estimate.estimated_bytes.abs_diff(even.estimated_bytes) < 10_000_000);

        // Both with a rate of their own: nothing is left to share out, and the disc may overflow.
        project.set_asset_transcode(second, Some(8_000))?;
        let budget = budget_with_probe(&project, &probe)?;
        assert_eq!(budget.video_bitrate, 0);
        let estimate = estimate_with_probe(&project, &probe)?;
        assert!(estimate.estimated_bytes > Capacity::Dvd5.bytes());
        // A rate outside what a disc carries is refused.
        assert!(project.set_asset_transcode(first, Some(500)).is_err());
        assert!(project.set_asset_transcode(first, Some(50_000)).is_err());
        project.set_asset_transcode(first, None)?;
        assert_eq!(super::fixed_video_bitrate(&project, first), None);
        Ok(())
    }

    /// M6.496: the clips of a timeline of several clips are counted at their own rates (or the first clip's, as the
    /// join gives it), and the timeline's transcoded sound for the whole timeline, not its first clip.
    #[test]
    fn a_joined_timelines_own_rates_and_sound_are_counted() -> Result<(), Box<dyn Error>> {
        use disccraft_project::{AudioClip, AudioTrack};
        let mut project = Project::default();
        let first = project.add_asset(Path::new("first.mp4"))?;
        let second = project.add_asset(Path::new("second.mp4"))?;
        let timeline = project.add_timeline(first, None)?;
        let found = project.timelines.get_mut(&timeline).ok_or("no timeline")?;
        found.more_video = vec![second];
        found.audio.push(AudioTrack {
            more: vec![AudioClip {
                asset: second,
                start: 143_856,
                trim_start: 0,
                trim_end: None,
                end_gap: 0,
            }],
            ..AudioTrack::of(first)
        });
        // Two clips of 80 minutes: the first at 2 Mbit/s, the second at 3 Mbit/s.
        let probe = |_path: &Path| Ok::<f64, DvdError>(4800.0);
        project.set_asset_transcode(first, Some(2_000))?;
        project.set_asset_transcode(second, Some(3_000))?;
        let estimate = estimate_with_probe(&project, &probe)?;
        let expected = (4800 * (2_000_000 + 3_000_000) + 9600 * u64::from(AC3_STEREO_BITRATE)) / 8;
        let expected = muxed_title(expected, 9600 * u64::from(AC3_STEREO_BITRATE) / 8, 9600.0);
        let bytes = estimate.timelines.first().map_or(0, |(_, bytes)| *bytes);
        assert!(
            bytes.abs_diff(expected) < expected / 50,
            "{bytes} against {expected}"
        );
        let budget = budget_with_probe(&project, &probe)?;
        assert_eq!(budget.video_bitrate, 0);
        // M6.502: the clips' encoder leaves the timeline's sound its room in the mux (it was 9.8 Mbit/s).
        assert_eq!(
            budget.max_bitrate,
            MAX_MUX_VIDEO_BITRATE - AC3_STEREO_BITRATE
        );
        // The second without one: at the first clip's, as the join makes it.
        project.set_asset_transcode(second, None)?;
        let estimate = estimate_with_probe(&project, &probe)?;
        let expected = (9600 * (2_000_000 + u64::from(AC3_STEREO_BITRATE))) / 8;
        let expected = muxed_title(expected, 9600 * u64::from(AC3_STEREO_BITRATE) / 8, 9600.0);
        let bytes = estimate.timelines.first().map_or(0, |(_, bytes)| *bytes);
        assert!(
            bytes.abs_diff(expected) < expected / 50,
            "{bytes} against {expected}"
        );
        Ok(())
    }

    /// M6.498: a DVD9 with a manual layer break is estimated on each layer: its timeline up to the break (each clip
    /// at its rate, the sound evenly) on layer 0, the rest on layer 1; without a manual break, or on a single
    /// layer, there is no split.
    #[test]
    fn a_manual_layer_break_splits_the_estimate() -> Result<(), Box<dyn Error>> {
        use disccraft_project::{AudioTrack, LayerBreakPoint};
        let mut project = Project::default();
        project.settings.capacity = Capacity::Dvd9;
        let first = project.add_asset(Path::new("first.mp4"))?;
        let second = project.add_asset(Path::new("second.mp4"))?;
        let timeline = project.add_timeline(first, None)?;
        let found = project.timelines.get_mut(&timeline).ok_or("no timeline")?;
        found.more_video = vec![second];
        found.audio.push(AudioTrack::of(first));
        project.set_asset_transcode(first, Some(2_000))?;
        project.set_asset_transcode(second, Some(4_000))?;
        let probe = |_path: &Path| Ok::<f64, DvdError>(4800.0);
        assert_eq!(estimate_with_probe(&project, &probe)?.layers, None);
        // 20 minutes into the second clip.
        project.settings.layer_break = Some(LayerBreakPoint {
            timeline,
            time: Tick(6000 * TICKS_PER_SECOND),
        });
        let estimate = estimate_with_probe(&project, &probe)?;
        let layers = estimate.layers.ok_or("no layers")?;
        let whole = estimate.timelines.first().map_or(0, |(_, bytes)| *bytes);
        // Up to the break: 80 min at 2 Mbit/s and 20 at 4, and 100 min of sound, of the whole.
        let share = (2e6 * 4800.0 + 4e6 * 1200.0 + 192e3 * 6000.0)
            / (2e6 * 4800.0 + 4e6 * 4800.0 + 192e3 * 9600.0);
        // (M6.1694: and the file system and the navigation files, at the disc's start.)
        let expected = (whole as f64 * share) as u64 + estimate.file_system_bytes;
        assert!(layers.layer0_bytes.abs_diff(expected) < 1_000, "{layers:?}");
        assert_eq!(
            layers.layer0_bytes + layers.layer1_bytes,
            estimate.estimated_bytes
        );
        assert_eq!(layers.layer0_max, 2_086_912 * 2048);
        project.settings.capacity = Capacity::Dvd5;
        assert_eq!(estimate_with_probe(&project, &probe)?.layers, None);
        Ok(())
    }

    /// M6.1442: an MPEG-1 system stream (a VCD's) is told from an MPEG-2 program stream and from other files by its
    /// pack header, for the sound that our own demultiplexer may have made of it before to be made again.
    #[test]
    fn an_mpeg1_system_stream_is_told_by_its_pack_header() -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new("prepare-mpeg1-system")?;
        for (name, bytes, mpeg1) in [
            ("vcd.mpg", &[0, 0, 1, 0xBA, 0x21, 0, 1][..], true),
            ("dvd.mpg", &[0, 0, 1, 0xBA, 0x44, 0, 4][..], false),
            ("video.m1v", &[0, 0, 1, 0xB3, 0x16, 0, 0xF0][..], false),
            ("short.mpg", &[0, 0, 1, 0xBA][..], false),
        ] {
            let path = dir.join(name);
            fs::write(&path, bytes)?;
            assert_eq!(super::is_mpeg1_system_stream(&path), mpeg1, "{name}");
        }
        assert!(!super::is_mpeg1_system_stream(&dir.join("gone.mpg")));
        Ok(())
    }

    /// M6.350: an MPEG-1 sequence header (no sequence extension after it) fits a DVD at 352x240 / 352x288, the
    /// standard's rate and up to 1.856 Mbit/s; MPEG-2's is checked as before.
    #[test]
    fn mpeg1_video_fits_a_dvd_at_its_own_size() {
        // 352x240, pixel aspect 12, 29.97, 1150 kbit/s (2875 x 400), then a GOP header.
        let header = |width: u16, height: u16, rate: u8, bits_400: u32, next: u8| -> Vec<u8> {
            let mut data = vec![0, 0, 1, 0xB3];
            data.push((width >> 4) as u8);
            data.push((((width & 0x0F) << 4) as u8) | ((height >> 8) as u8));
            data.push((height & 0xFF) as u8);
            data.push(0xC0 | rate);
            data.push((bits_400 >> 10) as u8);
            data.push((bits_400 >> 2) as u8);
            data.push((((bits_400 & 0x03) << 6) as u8) | 0x20);
            data.extend_from_slice(&[0x10, 0x00]);
            data.extend_from_slice(&[0, 0, 1, next, 0, 0, 0, 0]);
            data
        };
        let ntsc = VideoStandard::Ntsc;
        let vcd = header(352, 240, 4, 2875, 0xB8);
        assert!(super::is_mpeg1_at(&vcd, 0));
        assert_eq!(
            super::first_sequence_header_size(&vcd, ntsc),
            Some((352, 240))
        );
        // On a PAL disc it is 352x288 at 25.
        assert_eq!(
            super::first_sequence_header_size(&vcd, VideoStandard::Pal),
            None
        );
        let pal = header(352, 288, 3, 2875, 0x00);
        assert_eq!(
            super::first_sequence_header_size(&pal, VideoStandard::Pal),
            Some((352, 288))
        );
        // Too fast (2 Mbit/s), marked variable (0x3FFFF), or full size: not as it is.
        assert_eq!(
            super::first_sequence_header_size(&header(352, 240, 4, 5000, 0xB8), ntsc),
            None
        );
        assert_eq!(
            super::first_sequence_header_size(&header(352, 240, 4, 0x3FFFF, 0xB8), ntsc),
            None
        );
        assert_eq!(
            super::first_sequence_header_size(&header(720, 480, 4, 2875, 0xB8), ntsc),
            None
        );
        // With its sequence extension it is MPEG-2 (whose 352x240 needs a 4:3 aspect code, which 12 is not).
        let mpeg2 = header(352, 240, 4, 2875, 0xB5);
        assert!(!super::is_mpeg1_at(&mpeg2, 0));
        assert_eq!(super::first_sequence_header_size(&mpeg2, ntsc), None);
        // M6.362: marked variable, its size is known from the head and its rate is measured.
        assert_eq!(
            super::variable_mpeg1_size(&header(352, 240, 4, 0x3FFFF, 0xB8), ntsc),
            Some((352, 240))
        );
        assert_eq!(super::variable_mpeg1_size(&vcd, ntsc), None);
        assert_eq!(
            super::variable_mpeg1_size(&header(352, 240, 4, 0x3FFFF, 0xB5), ntsc),
            None
        );
    }

    /// M6.362: the pictures of a stream are counted from one picture start code to the next, written in any
    /// pieces; the peak is the most of a second's run of them.
    #[test]
    fn a_streams_pictures_are_measured() -> Result<(), Box<dyn std::error::Error>> {
        use std::io::Write;
        let mut stream = vec![0, 0, 1, 0xB3, 9, 9, 9, 9];
        let mut sizes = Vec::new();
        for picture in 0..40u32 {
            // Pictures of 1000 bytes, and 4000 for ten of them.
            let size = if (10..20).contains(&picture) {
                4000
            } else {
                1000
            };
            stream.extend_from_slice(&[0, 0, 1, 0]);
            stream.resize(stream.len() + size - 4, 0x55);
            sizes.push(size as u64);
        }
        let mut meter = super::PictureMeter::new();
        for piece in stream.chunks(7) {
            meter.write_all(piece)?;
        }
        let measured = meter.sizes();
        // The header's bytes go with no picture; the first picture starts at its start code.
        assert_eq!(measured, sizes);
        // 30 pictures: 20 of 1000 and 10 of 4000 bytes at 29.97 a second.
        let peak = crate::source::peak_bit_rate(measured.iter().copied(), VideoStandard::Ntsc);
        assert_eq!(peak, 60_000 * 8 * 1000 / 1001);
        assert_eq!(
            crate::source::peak_bit_rate([1000; 25], VideoStandard::Pal),
            200_000
        );
        assert_eq!(crate::source::peak_bit_rate([], VideoStandard::Pal), 0);
        Ok(())
    }

    /// A WAV is taken as LPCM only as 16-bit 48 kHz integer PCM; the header is read, also an extensible one.
    #[test]
    fn a_wav_header_tells_whether_it_is_disc_lpcm() {
        fn wav(tag: u16, channels: u16, rate: u32, bits: u16, extensible: bool) -> Vec<u8> {
            let mut fmt = Vec::new();
            fmt.extend_from_slice(&(if extensible { 0xFFFE } else { tag }).to_le_bytes());
            fmt.extend_from_slice(&channels.to_le_bytes());
            fmt.extend_from_slice(&rate.to_le_bytes());
            fmt.extend_from_slice(&[0; 6]);
            fmt.extend_from_slice(&bits.to_le_bytes());
            if extensible {
                // 5.1 with side surrounds.
                fmt.extend_from_slice(&[22, 0, 0, 0, 0x0F, 0x06, 0, 0]);
                fmt.extend_from_slice(&tag.to_le_bytes());
                fmt.extend_from_slice(&[0; 14]);
            }
            let mut out = b"RIFF\0\0\0\0WAVE".to_vec();
            // An odd-sized chunk in front of the format, to check the padding.
            out.extend_from_slice(b"LIST\x03\0\0\0abc\0");
            out.extend_from_slice(b"fmt ");
            out.extend_from_slice(&u32::try_from(fmt.len()).unwrap_or(0).to_le_bytes());
            out.extend_from_slice(&fmt);
            out
        }
        assert_eq!(
            super::wav_format(&wav(1, 2, 48_000, 16, false)),
            Some((1, 2, 48_000, 16, 0))
        );
        assert_eq!(
            super::wav_format(&wav(1, 6, 48_000, 24, true)),
            Some((1, 6, 48_000, 24, 0x60F))
        );
        assert_eq!(
            super::wav_format(&wav(3, 2, 44_100, 32, false)),
            Some((3, 2, 44_100, 32, 0))
        );
        assert_eq!(super::wav_format(b"RIFF....AVI "), None);
        assert_eq!(super::wav_format(&[]), None);
    }

    #[test]
    fn prepared_audio_kind_by_extension() -> Result<(), Box<dyn Error>> {
        assert!(matches!(
            audio_kind(Path::new("track.ac3"), DiscKind::Dvd),
            AudioKind::Ac3
        ));
        // M6.565: Dolby Digital Plus is converted, also when it is named .ac3.
        assert!(matches!(
            audio_kind(Path::new("track.eac3"), DiscKind::Dvd),
            AudioKind::Transcode
        ));
        let dir = TempDir::new("prepare-audio-kind")?;
        let plus = dir.join("plus.ac3");
        fs::write(&plus, [0x0B, 0x77, 0x00, 0x5F, 0x3F, 0x80, 0x00, 0x00])?;
        assert!(matches!(
            audio_kind(&plus, DiscKind::Dvd),
            AudioKind::Transcode
        ));
        fs::write(&plus, [0x0B, 0x77, 0x00, 0x00, 0x14, 0x40, 0x00, 0x00])?;
        assert!(matches!(audio_kind(&plus, DiscKind::Dvd), AudioKind::Ac3));
        // M6.867: and Dolby Digital at 44.1 or 32 kHz (it stopped the build).
        for rate in [0x54, 0x94] {
            fs::write(&plus, [0x0B, 0x77, 0x00, 0x00, rate, 0x40, 0x00, 0x00])?;
            assert!(matches!(
                audio_kind(&plus, DiscKind::Dvd),
                AudioKind::Transcode
            ));
        }
        // M6.947: a DVD's Dolby Digital has 448 kbit/s at the most (it went there as it is), a Blu-ray's 640.
        for (rate, dvd) in [(0x1E, true), (0x1F, true), (0x20, false), (0x25, false)] {
            fs::write(&plus, [0x0B, 0x77, 0x00, 0x00, rate, 0x40, 0x00, 0x00])?;
            let as_it_is = |kind| matches!(audio_kind(&plus, kind), AudioKind::Ac3);
            assert_eq!(as_it_is(DiscKind::Dvd), dvd, "{rate:#x}");
            assert!(as_it_is(DiscKind::BluRay), "{rate:#x}");
        }
        assert!(matches!(
            audio_kind(Path::new("track.WAV"), DiscKind::Dvd),
            AudioKind::Wav
        ));
        assert!(matches!(
            audio_kind(Path::new("track.mp3"), DiscKind::Dvd),
            AudioKind::Transcode
        ));
        Ok(())
    }

    #[test]
    fn max_bitrate_two_lpcm_tracks() -> Result<(), Box<dyn Error>> {
        let audio_bitrate = 2 * LPCM_STEREO_BITRATE;
        assert_eq!(
            max_bitrate_for_audio_bitrate(audio_bitrate, DiscKind::Dvd)?,
            6_728_000
        );
        Ok(())
    }

    #[test]
    fn max_bitrate_five_lpcm_tracks_errors() {
        let audio_bitrate = 5 * LPCM_STEREO_BITRATE;
        assert!(max_bitrate_for_audio_bitrate(audio_bitrate, DiscKind::Dvd).is_err());
    }

    /// M6.347: a Blu-ray keeps as LPCM a WAV of 192 kHz, of 20 bits (as 24) and of more than two channels on the
    /// speakers of a channel assignment, up to 27.648 Mbit/s as stored; a DVD none of these past its 6.144.
    #[test]
    fn a_blu_ray_keeps_more_wavs_as_lpcm() -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new("prepare-fine-lpcm")?;
        let wav =
            |channels: u16, rate: u32, bits: u16, mask: Option<u32>| -> Result<_, Box<dyn Error>> {
                let mut fmt = Vec::new();
                fmt.extend_from_slice(&(if mask.is_some() { 0xFFFE_u16 } else { 1 }).to_le_bytes());
                fmt.extend_from_slice(&channels.to_le_bytes());
                fmt.extend_from_slice(&rate.to_le_bytes());
                fmt.extend_from_slice(&[0; 6]);
                fmt.extend_from_slice(&bits.to_le_bytes());
                if let Some(mask) = mask {
                    fmt.extend_from_slice(&22_u16.to_le_bytes());
                    fmt.extend_from_slice(&bits.to_le_bytes());
                    fmt.extend_from_slice(&mask.to_le_bytes());
                    fmt.extend_from_slice(&1_u16.to_le_bytes());
                    fmt.extend_from_slice(&[0; 14]);
                }
                let mut out = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
                out.extend_from_slice(&u32::try_from(fmt.len())?.to_le_bytes());
                out.extend_from_slice(&fmt);
                let path = dir.join(format!("{channels}-{rate}-{bits}.wav"));
                fs::write(&path, out)?;
                Ok(path)
            };
        let bd = |path: &Path| super::wav_is_fine_lpcm(path, DiscKind::BluRay);
        let dvd = |path: &Path| super::wav_is_fine_lpcm(path, DiscKind::Dvd);
        // 5.1 at 192 kHz, 24 bits: the Blu-ray's most.
        let most = wav(6, 192_000, 24, Some(0x60F))?;
        assert_eq!(bd(&most), Some(27_648_000));
        assert_eq!(dvd(&most), None);
        // Five channels are stored as six; seven of 24 bits at 192 kHz as eight, too many.
        let five = wav(5, 96_000, 24, None)?;
        assert_eq!(bd(&five), Some(13_824_000));
        let seven = wav(7, 192_000, 24, Some(0x637))?;
        assert_eq!(bd(&seven), None);
        // 20 bits count as 24.
        let twenty = wav(2, 48_000, 20, None)?;
        assert_eq!(bd(&twenty), Some(2_304_000));
        assert_eq!(dvd(&twenty), Some(2_304_000));
        // M6.544: 2.1 goes on 3/2 with LFE (six channels stored); seven channels that name no speakers are 6.1, on
        // 3/4 with LFE (eight).
        let two_one = wav(3, 96_000, 24, Some(0b1011))?;
        assert_eq!(bd(&two_one), Some(13_824_000));
        let unnamed = wav(7, 96_000, 16, None)?;
        assert_eq!(bd(&unnamed), Some(12_288_000));
        // The 16-bit 48 kHz ones are the disc's plain LPCM (not "fine"): 5.1 and 2.1 stay LPCM on a Blu-ray.
        let plain = wav(6, 48_000, 16, None)?;
        assert_eq!(bd(&plain), None);
        assert!(super::bd_layout(6, 0));
        assert!(super::bd_layout(3, 0b1011));
        // Speakers no assignment takes even so: converted.
        assert!(!super::bd_layout(3, 0b1_0000_1100));
        Ok(())
    }

    /// M6.347: a Blu-ray's stream leaves the SD video its 9.8 Mbit/s beside much more sound (six channels of 24-bit
    /// 192 kHz LPCM), and refuses only sound that leaves it too little.
    #[test]
    fn a_blu_ray_leaves_the_video_its_rate_beside_more_sound() -> Result<(), Box<dyn Error>> {
        let audio_bitrate = 27_648_000;
        assert!(max_bitrate_for_audio_bitrate(audio_bitrate, DiscKind::Dvd).is_err());
        assert_eq!(
            max_bitrate_for_audio_bitrate(audio_bitrate, DiscKind::BluRay)?,
            MAX_MUX_VIDEO_BITRATE
        );
        assert_eq!(
            max_bitrate_for_audio_bitrate(40_000_000, DiscKind::BluRay)?,
            6_000_000
        );
        assert!(max_bitrate_for_audio_bitrate(45_000_000, DiscKind::BluRay).is_err());
        Ok(())
    }

    #[test]
    fn slideshow_cache_key_changes_with_slide_duration() -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new("prepare-slide-key")?;
        let path = dir.join("slide.png");
        fs::write(&path, b"")?;

        let mut project = Project::default();
        let asset = project.add_asset(&path)?;
        let id = project.add_slideshow(None)?;
        project.add_slide(id, asset, Tick(2 * TICKS_PER_SECOND))?;

        let budget = Budget {
            video_bitrate: 6_000_000,
            max_bitrate: 9_800_000,
            max_average: 9_800_000,
            wide: false,
            audio_bitrate: LPCM_STEREO_BITRATE,
            mended: false,
        };

        let key1 = {
            let slideshow = project.slideshow(id).ok_or("missing slideshow")?;
            slideshow_cache_key(&project, slideshow, &budget)?
        };

        {
            let slideshow = project.slideshow_mut(id).ok_or("missing slideshow")?;
            let slide = slideshow.slides.first_mut().ok_or("missing slide")?;
            slide.duration = Tick(3 * TICKS_PER_SECOND);
        }

        let key2 = {
            let slideshow = project.slideshow(id).ok_or("missing slideshow")?;
            slideshow_cache_key(&project, slideshow, &budget)?
        };

        assert_ne!(key1, key2);

        Ok(())
    }

    /// M6.1286: a transition's options change the slideshow's cache key (Encore's first settings leave it as it was),
    /// and so does an Iris Round, now round on the screen.
    #[test]
    fn slideshow_cache_key_changes_with_transition_options() -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new("prepare-slide-options-key")?;
        let path = dir.join("slide.png");
        fs::write(&path, b"")?;
        let mut project = Project::default();
        let asset = project.add_asset(&path)?;
        let id = project.add_slideshow(None)?;
        for _ in 0..2 {
            project.add_slide(id, asset, Tick(2 * TICKS_PER_SECOND))?;
        }
        let budget = Budget {
            video_bitrate: 6_000_000,
            max_bitrate: 9_800_000,
            max_average: 9_800_000,
            wide: false,
            audio_bitrate: LPCM_STEREO_BITRATE,
            mended: false,
        };
        let key = |project: &Project| -> Result<String, Box<dyn Error>> {
            let slideshow = project.slideshow(id).ok_or("missing slideshow")?;
            Ok(slideshow_cache_key(project, slideshow, &budget)?)
        };
        let first = key(&project)?;
        // The first options set again: the same key.
        project.set_transition_options(id, disccraft_project::TransitionOptions::default())?;
        assert_eq!(key(&project)?, first);
        let reversed = disccraft_project::TransitionOptions {
            reverse: true,
            ..disccraft_project::TransitionOptions::default()
        };
        project.set_transition_options(id, reversed)?;
        let show_reversed = key(&project)?;
        assert_ne!(show_reversed, first);
        // A slide's own options play only with its own transition.
        project.set_slide_transition_options(id, 0, reversed)?;
        assert_eq!(key(&project)?, show_reversed);
        project.set_transition(
            id,
            disccraft_project::TransitionKind::IrisRound,
            Tick(TICKS_PER_SECOND),
        )?;
        let iris = key(&project)?;
        project.set_transition_options(id, disccraft_project::TransitionOptions::default())?;
        assert_ne!(key(&project)?, iris);
        Ok(())
    }

    /// M6.300: a video transcoded in two passes or at a constant rate is another stream: its cache key changes, and
    /// one-pass VBR keeps the key it had.
    #[test]
    fn the_cache_key_follows_the_encoding() -> Result<(), Box<dyn Error>> {
        use disccraft_project::TranscodeMode;
        let dir = TempDir::new("prepare-key-encoding")?;
        let path = dir.join("video.mpg");
        fs::write(&path, b"video")?;
        let mut project = Project::default();
        let asset = project.add_asset(&path)?;
        let budget = Budget {
            video_bitrate: 6_000_000,
            max_bitrate: 9_800_000,
            max_average: 9_800_000,
            wide: false,
            audio_bitrate: LPCM_STEREO_BITRATE,
            mended: false,
        };
        let key = |project: &Project| super::cache_key(project, &path, &budget, (false, &[]));
        let vbr = key(&project)?;
        let mut keys = vec![vbr.clone()];
        for mode in [TranscodeMode::Vbr2Pass, TranscodeMode::Cbr] {
            if let Some(found) = project.assets.get_mut(&asset) {
                found.transcode_mode = mode;
            }
            assert_eq!(
                super::rate_mode(&project, &path),
                match mode {
                    TranscodeMode::Vbr2Pass => disccraft_transcode::RateMode::Vbr2Pass,
                    _ => disccraft_transcode::RateMode::Cbr,
                }
            );
            keys.push(key(&project)?);
        }
        if let Some(found) = project.assets.get_mut(&asset) {
            found.transcode_mode = TranscodeMode::Vbr;
        }
        assert_eq!(key(&project)?, vbr);
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), 3);
        Ok(())
    }

    /// M6.326: the quality is the DVD preset's (with a rate of its own) on a DVD, the Blu-ray preset's on a Blu-ray,
    /// else the best; a lower one is another stream (another cache key), the best keeps the key it had.
    #[test]
    fn the_cache_key_follows_the_quality() -> Result<(), Box<dyn Error>> {
        use disccraft_project::BEST_QUALITY;
        let dir = TempDir::new("prepare-key-quality")?;
        let path = dir.join("video.mpg");
        fs::write(&path, b"video")?;
        let mut project = Project::default();
        let asset = project.add_asset(&path)?;
        let budget = Budget {
            video_bitrate: 6_000_000,
            max_bitrate: 9_800_000,
            max_average: 9_800_000,
            wide: false,
            audio_bitrate: LPCM_STEREO_BITRATE,
            mended: false,
        };
        let key = |project: &Project| super::cache_key(project, &path, &budget, (false, &[]));
        let best = key(&project)?;
        let set = |project: &mut Project, kbps: Option<u32>, quality: u8| {
            if let Some(found) = project.assets.get_mut(&asset) {
                found.transcode_kbps = kbps;
                found.transcode_quality = quality;
            }
        };
        // Automatic has no quality of its own.
        set(&mut project, None, 2);
        assert_eq!(super::quality_of(&project, &path), BEST_QUALITY);
        set(&mut project, Some(4_000), 2);
        assert_eq!(super::quality_of(&project, &path), 2);
        let low = key(&project)?;
        set(&mut project, Some(4_000), BEST_QUALITY);
        let own = key(&project)?;
        assert_ne!(low, own);
        set(&mut project, None, BEST_QUALITY);
        assert_eq!(key(&project)?, best);
        // On a Blu-ray, the Blu-ray preset's (an SD Blu-ray's MPEG-2).
        project.settings.kind = disccraft_project::DiscKind::BluRay;
        if let Some(found) = project.assets.get_mut(&asset) {
            found.transcode_kbps = Some(4_000);
            found.transcode_quality = 2;
            found.bluray_transcode = Some(disccraft_project::BlurayTranscode {
                kbps: 9_000,
                max_kbps: 11_000,
                preset: String::new(),
                quality: 3,
                mode: disccraft_project::TranscodeMode::Vbr,
            });
        }
        assert_eq!(super::quality_of(&project, &path), 3);
        Ok(())
    }

    /// M6.1322: an asset's own GOP (with a rate of its own, on a DVD) goes to its transcode and makes another stream
    /// (another cache key, and the scan's); M 3, DiscCraft's own, keeps the key it had. Its own Dolby Digital rate is the
    /// estimate's. M6.1340: an M of 4 to 8 too.
    #[test]
    fn the_cache_key_follows_an_assets_own_gop() -> Result<(), Box<dyn Error>> {
        use disccraft_transcode::GopShape;
        let dir = TempDir::new("prepare-key-gop")?;
        let path = dir.join("video.mpg");
        fs::write(&path, b"video")?;
        let mut project = Project::default();
        let asset = project.add_asset(&path)?;
        let budget = Budget {
            video_bitrate: 6_000_000,
            max_bitrate: 9_800_000,
            max_average: 9_800_000,
            wide: false,
            audio_bitrate: LPCM_STEREO_BITRATE,
            mended: false,
        };
        let keys = |project: &Project| -> Result<(String, String), DvdError> {
            Ok((
                super::cache_key(project, &path, &budget, (false, &[]))?,
                super::scan_key(project, &path, (false, &[]))?,
            ))
        };
        let set = |project: &mut Project, kbps: Option<u32>, (m, n): (Option<u8>, Option<u8>)| {
            if let Some(found) = project.assets.get_mut(&asset) {
                found.transcode_kbps = kbps;
                found.transcode_gop_m = m;
                found.transcode_gop_n = n;
            }
        };
        let automatic = keys(&project)?;
        set(&mut project, Some(4_000), (None, None));
        let own = keys(&project)?;
        assert_eq!(super::gop_of(&project, &path), GopShape::default());
        set(&mut project, Some(4_000), (Some(3), None));
        assert_eq!(keys(&project)?, own);
        set(&mut project, Some(4_000), (Some(2), None));
        let two = keys(&project)?;
        assert_eq!(
            super::gop_of(&project, &path),
            GopShape {
                m: Some(2),
                n: None
            }
        );
        set(&mut project, Some(4_000), (None, Some(6)));
        let six = keys(&project)?;
        let options = super::title_options(&project, &path, &budget, (false, Vec::new()));
        assert_eq!(
            options.gop,
            GopShape {
                m: None,
                n: Some(6)
            }
        );
        for (one, other) in [(&own, &two), (&own, &six), (&two, &six)] {
            assert_ne!(one.0, other.0);
            assert_ne!(one.1, other.1);
        }
        // M6.1340: an M of 4 to 8 makes a stream of each (one written as 9 the 8's), the keys of 2 and 3 as they were.
        let mut longer = Vec::new();
        for m in 4..=8 {
            set(&mut project, Some(4_000), (Some(m), None));
            assert_eq!(super::gop_of(&project, &path).m, Some(m));
            longer.push(keys(&project)?);
        }
        set(&mut project, Some(4_000), (Some(9), None));
        assert_eq!(super::gop_of(&project, &path).m, Some(8));
        assert_eq!(longer.last(), Some(&keys(&project)?));
        for (at, one) in longer.iter().enumerate() {
            for other in longer.iter().skip(at + 1).chain([&own, &two, &six]) {
                assert_ne!(one.0, other.0);
                assert_ne!(one.1, other.1);
            }
        }
        // Automatic: DiscCraft's own GOP, whatever the asset keeps.
        set(&mut project, None, (Some(2), Some(6)));
        assert_eq!(super::gop_of(&project, &path), GopShape::default());
        assert_eq!(keys(&project)?, automatic);

        // Its Dolby Digital rate: its own (the next AC-3 has, at least the least of its channels), else by its channels.
        let sound = |project: &mut Project, kbps: Option<u32>, audio: Option<u32>| {
            if let Some(found) = project.assets.get_mut(&asset) {
                found.transcode_kbps = kbps;
                found.transcode_audio_kbps = audio;
            }
        };
        sound(&mut project, Some(4_000), Some(448));
        assert_eq!(super::chosen_ac3_kbps(&project, asset), Some(448));
        assert_eq!(super::converted_ac3_rate(&project, asset, 2), 448_000);
        sound(&mut project, Some(4_000), Some(96));
        assert_eq!(super::converted_ac3_rate(&project, asset, 2), 96_000);
        assert_eq!(super::converted_ac3_rate(&project, asset, 6), 160_000);
        sound(&mut project, Some(4_000), None);
        assert_eq!(
            super::converted_ac3_rate(&project, asset, 2),
            AC3_STEREO_BITRATE
        );
        sound(&mut project, None, Some(448));
        assert_eq!(super::chosen_ac3_kbps(&project, asset), None);
        Ok(())
    }

    /// M6.1328: an asset's own least rate goes to its transcode and makes another cache key (not the scan's), at what the
    /// encoder keeps (no more than the target). On a Blu-ray its Blu-ray preset's sound (up to 640), GOP and least rate
    /// count, not its DVD preset's: an SD Blu-ray's MPEG-2 is made here.
    #[test]
    fn the_cache_key_follows_an_assets_least_rate_and_blu_ray_preset() -> Result<(), Box<dyn Error>>
    {
        use disccraft_transcode::GopShape;
        let dir = TempDir::new("prepare-key-least")?;
        let path = dir.join("video.mpg");
        fs::write(&path, b"video")?;
        let mut project = Project::default();
        let asset = project.add_asset(&path)?;
        let budget = Budget {
            video_bitrate: 6_000_000,
            max_bitrate: 9_800_000,
            max_average: 9_800_000,
            wide: false,
            audio_bitrate: LPCM_STEREO_BITRATE,
            mended: false,
        };
        let keys = |project: &Project| -> Result<(String, String), DvdError> {
            Ok((
                super::cache_key(project, &path, &budget, (false, &[]))?,
                super::scan_key(project, &path, (false, &[]))?,
            ))
        };
        let set = |project: &mut Project, kbps: Option<u32>, (m, n): (Option<u8>, Option<u8>)| {
            if let Some(found) = project.assets.get_mut(&asset) {
                found.transcode_kbps = kbps;
                found.transcode_gop_m = m;
                found.transcode_gop_n = n;
            }
        };
        let sound = |project: &mut Project, kbps: Option<u32>, audio: Option<u32>| {
            if let Some(found) = project.assets.get_mut(&asset) {
                found.transcode_kbps = kbps;
                found.transcode_audio_kbps = audio;
            }
        };
        let least = |project: &mut Project, min: Option<u32>| {
            if let Some(found) = project.assets.get_mut(&asset) {
                found.transcode_kbps = Some(4_000);
                found.transcode_min_kbps = min;
            }
        };
        least(&mut project, None);
        let none = keys(&project)?;
        least(&mut project, Some(2_000));
        let options = super::title_options(&project, &path, &budget, (false, Vec::new()));
        assert_eq!(options.min_bitrate, 2_000_000);
        let two = keys(&project)?;
        assert_ne!(two.0, none.0);
        assert_eq!(two.1, none.1);
        least(&mut project, Some(9_000));
        let over = keys(&project)?;
        assert_ne!(over.0, two.0);
        least(&mut project, Some(20_000));
        assert_eq!(keys(&project)?, over);

        // A Blu-ray's sound is not a DVD preset's: its Blu-ray setting's, up to 640.
        sound(&mut project, Some(4_000), Some(448));
        project.settings.kind = disccraft_project::DiscKind::BluRay;
        assert_eq!(super::chosen_ac3_kbps(&project, asset), None);
        if let Some(found) = project.assets.get_mut(&asset) {
            found.bluray_audio_kbps = Some(640);
        }
        assert_eq!(super::chosen_ac3_kbps(&project, asset), None);
        if let Some(found) = project.assets.get_mut(&asset) {
            found.bluray_transcode = Some(disccraft_project::BlurayTranscode {
                kbps: 20_000,
                max_kbps: 30_000,
                preset: String::new(),
                quality: disccraft_transcode::BEST_QUALITY,
                mode: disccraft_project::TranscodeMode::Vbr,
            });
        }
        assert_eq!(super::chosen_ac3_kbps(&project, asset), Some(640));
        assert_eq!(super::converted_ac3_rate(&project, asset, 6), 640_000);
        // The DVD preset's GOP and least rate are not a Blu-ray's; an SD Blu-ray's MPEG-2 (made here) takes its Blu-ray
        // preset's.
        assert_eq!(super::min_rate_of(&project, &path), 0);
        set(&mut project, Some(4_000), (Some(2), Some(6)));
        assert_eq!(super::gop_of(&project, &path), GopShape::default());
        let blu_ray = keys(&project)?;
        if let Some(found) = project.assets.get_mut(&asset) {
            found.bluray_gop_m = Some(2);
            found.bluray_gop_n = Some(9);
            found.bluray_min_kbps = Some(1_500);
        }
        assert_eq!(
            super::gop_of(&project, &path),
            GopShape {
                m: Some(2),
                n: Some(9)
            }
        );
        assert_eq!(super::min_rate_of(&project, &path), 1_500_000);
        assert_ne!(keys(&project)?.0, blu_ray.0);
        // M6.1340: a Blu-ray's M stays 2 or 3 (one written as 8 the 3's).
        if let Some(found) = project.assets.get_mut(&asset) {
            found.bluray_gop_m = Some(8);
        }
        assert_eq!(super::gop_of(&project, &path).m, Some(3));
        Ok(())
    }

    /// M6.328: on a Blu-ray the rate is kept as its Blu-ray setting says (one-pass VBR without one), not as the
    /// DVD setting does; another way is another cache key.
    #[test]
    fn a_blu_ray_keeps_its_rate_as_its_setting_says() -> Result<(), Box<dyn Error>> {
        use disccraft_project::TranscodeMode;
        use disccraft_transcode::RateMode;
        let dir = TempDir::new("prepare-bd-rate")?;
        let path = dir.join("video.mpg");
        fs::write(&path, b"video")?;
        let mut project = Project::default();
        project.settings.kind = disccraft_project::DiscKind::BluRay;
        let asset = project.add_asset(&path)?;
        let budget = Budget {
            video_bitrate: 6_000_000,
            max_bitrate: 9_800_000,
            max_average: 9_800_000,
            wide: false,
            audio_bitrate: LPCM_STEREO_BITRATE,
            mended: false,
        };
        if let Some(found) = project.assets.get_mut(&asset) {
            found.transcode_mode = TranscodeMode::Cbr;
        }
        assert_eq!(super::rate_mode(&project, &path), RateMode::Vbr);
        let one = super::cache_key(&project, &path, &budget, (false, &[]))?;
        if let Some(found) = project.assets.get_mut(&asset) {
            found.bluray_transcode = Some(disccraft_project::BlurayTranscode {
                kbps: 6_000,
                max_kbps: 9_000,
                preset: String::new(),
                quality: disccraft_project::BEST_QUALITY,
                mode: TranscodeMode::Vbr2Pass,
            });
        }
        assert_eq!(super::rate_mode(&project, &path), RateMode::Vbr2Pass);
        assert_ne!(
            super::cache_key(&project, &path, &budget, (false, &[]))?,
            one
        );
        Ok(())
    }

    /// M6.327: Encore's rendering checkboxes make another stream each (another cache key); both off keeps the key
    /// it had.
    #[test]
    fn the_cache_key_follows_the_rendering() -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new("prepare-key-rendering")?;
        let path = dir.join("video.mpg");
        fs::write(&path, b"video")?;
        let mut project = Project::default();
        let asset = project.add_asset(&path)?;
        let budget = Budget {
            video_bitrate: 6_000_000,
            max_bitrate: 9_800_000,
            max_average: 9_800_000,
            wide: false,
            audio_bitrate: LPCM_STEREO_BITRATE,
            mended: false,
        };
        let mut keys = Vec::new();
        for flags in [(false, false), (true, false), (false, true), (true, true)] {
            if let Some(found) = project.assets.get_mut(&asset) {
                (found.max_render_quality, found.frame_blend) = flags;
            }
            let rendering = super::rendering_of(&project, &path);
            assert_eq!((rendering.max_quality, rendering.frame_blend), flags);
            keys.push(super::cache_key(&project, &path, &budget, (false, &[]))?);
        }
        let plain = keys.first().cloned();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), 4);
        if let Some(found) = project.assets.get_mut(&asset) {
            (found.max_render_quality, found.frame_blend) = (false, false);
        }
        assert_eq!(
            Some(super::cache_key(&project, &path, &budget, (false, &[]))?),
            plain
        );
        Ok(())
    }

    /// M6.306: a DVD title whose video asks for PCM keeps its converted sound as LPCM (counted at 1.536 Mbit/s),
    /// Dolby Digital otherwise; a Blu-ray's stays Dolby Digital.
    #[test]
    fn a_pcm_soundtrack_is_counted_as_lpcm() -> Result<(), Box<dyn Error>> {
        use disccraft_project::TranscodeAudio;
        let dir = TempDir::new("prepare-pcm-sound")?;
        let path = dir.join("video.mp4");
        fs::write(&path, b"video")?;
        let mut project = Project::default();
        let video = project.add_asset(&path)?;
        let timeline_id = project.add_timeline(video, None)?;
        let rate = |project: &Project| -> Result<u32, crate::DvdError> {
            let timeline = project
                .timeline(timeline_id)
                .ok_or_else(|| crate::DvdError::Invalid("no timeline".to_string()))?;
            Ok(super::title_sound(project, timeline, 60.0)?.playing)
        };
        assert_eq!(rate(&project)?, AC3_STEREO_BITRATE);
        if let Some(asset) = project.assets.get_mut(&video) {
            asset.transcode_audio = TranscodeAudio::Pcm;
        }
        assert_eq!(rate(&project)?, LPCM_STEREO_BITRATE);
        assert!(super::wants_pcm(&project, video));
        project.settings.kind = disccraft_project::DiscKind::BluRay;
        assert!(!super::wants_pcm(&project, video));
        Ok(())
    }

    /// M6.1727: a title whose video has no sound, of one clip or of clips joined, counts none of it on the disc, where its
    /// sound was counted as a converted one's (192 kbit/s of Dolby Digital, 1.536 Mbit/s of LPCM where the video asks for
    /// PCM); what its video leaves free while it plays stays as it was. One whose file cannot be read counts it still.
    #[test]
    fn a_title_whose_video_has_no_sound_counts_none_on_the_disc() -> Result<(), Box<dyn Error>> {
        use disccraft_project::TranscodeAudio;
        let dir = TempDir::new("prepare-no-sound")?;
        let silent = dir.join("silent.m2v");
        disccraft_test_support::made::video(&silent)?;
        let unread = dir.join("unread.mp4");
        fs::write(&unread, b"video")?;
        let mut project = Project::default();
        let video = project.add_asset(&silent)?;
        let other = project.add_asset(&unread)?;
        let alone = project.add_timeline(video, None)?;
        let joined = project.add_timeline(video, None)?;
        if let Some(timeline) = project.timeline_mut(joined) {
            timeline.more_video = vec![video; 3];
        }
        let mixed = project.add_timeline(video, None)?;
        if let Some(timeline) = project.timeline_mut(mixed) {
            timeline.more_video = vec![other];
        }
        let not_read = project.add_timeline(other, None)?;
        let sound = |project: &Project, id| -> Result<(u32, u32, u32), Box<dyn Error>> {
            let timeline = project.timeline(id).ok_or("no timeline")?;
            let sound = super::title_sound(project, timeline, 60.0)?;
            let sounds = super::title_sounds(project, timeline, 60.0)?;
            assert_eq!(sounds, vec![sound]);
            Ok((sound.playing, sound.average, sound.empty))
        };
        let told = |project: &Project| -> Result<Vec<(u32, u32, u32)>, Box<dyn Error>> {
            [alone, joined, mixed, not_read]
                .into_iter()
                .map(|id| sound(project, id))
                .collect()
        };
        let ac3 = AC3_STEREO_BITRATE;
        assert_eq!(
            told(&project)?,
            [(ac3, 0, 0), (ac3, 0, 0), (ac3, ac3, 0), (ac3, ac3, 0)]
        );
        if let Some(asset) = project.assets.get_mut(&video) {
            asset.transcode_audio = TranscodeAudio::Pcm;
        }
        let pcm = LPCM_STEREO_BITRATE;
        let (alone_pcm, joined_pcm) = (sound(&project, alone)?, sound(&project, joined)?);
        assert_eq!(
            (alone_pcm.0, alone_pcm.1, joined_pcm.0, joined_pcm.1),
            (pcm, 0, pcm, 0)
        );
        Ok(())
    }

    /// M6.346: a track of WAV clips stays LPCM and counts so; one that mixes a WAV with a Dolby Digital clip is
    /// joined as Dolby Digital and counts as that.
    #[test]
    fn a_track_mixing_wav_and_dolby_digital_counts_as_dolby_digital() -> Result<(), Box<dyn Error>>
    {
        use disccraft_project::AudioClip;
        let dir = TempDir::new("prepare-mixed-track")?;
        let video_path = dir.join("video.mp4");
        fs::write(&video_path, b"video")?;
        let wav_path = dir.join("sound.wav");
        // A second of 48 kHz 16-bit stereo silence: a WAV that goes on the disc as LPCM.
        let samples = 48_000u32;
        let mut wav_bytes = Vec::new();
        wav_bytes.extend_from_slice(b"RIFF");
        wav_bytes.extend_from_slice(&(36 + samples * 4).to_le_bytes());
        wav_bytes.extend_from_slice(b"WAVEfmt ");
        wav_bytes.extend_from_slice(&16u32.to_le_bytes());
        wav_bytes.extend_from_slice(&1u16.to_le_bytes());
        wav_bytes.extend_from_slice(&2u16.to_le_bytes());
        wav_bytes.extend_from_slice(&48_000u32.to_le_bytes());
        wav_bytes.extend_from_slice(&(48_000u32 * 4).to_le_bytes());
        wav_bytes.extend_from_slice(&4u16.to_le_bytes());
        wav_bytes.extend_from_slice(&16u16.to_le_bytes());
        wav_bytes.extend_from_slice(b"data");
        wav_bytes.extend_from_slice(&(samples * 4).to_le_bytes());
        wav_bytes.resize(wav_bytes.len() + (samples * 4) as usize, 0);
        fs::write(&wav_path, &wav_bytes)?;
        let ac3_path = dir.join("sound.ac3");
        fs::write(&ac3_path, b"ac3")?;
        let mut project = Project::default();
        let video = project.add_asset(&video_path)?;
        let wav = project.add_asset(&wav_path)?;
        let ac3 = project.add_asset(&ac3_path)?;
        let timeline_id = project.add_timeline(video, None)?;
        let rate = |project: &Project| -> Result<u32, crate::DvdError> {
            let timeline = project
                .timeline(timeline_id)
                .ok_or_else(|| crate::DvdError::Invalid("no timeline".to_string()))?;
            Ok(super::title_sound(project, timeline, 60.0)?.playing)
        };
        let set_track = |project: &mut Project, more: Vec<AudioClip>| {
            if let Some(timeline) = project.timeline_mut(timeline_id) {
                let mut track = disccraft_project::AudioTrack::of(wav);
                track.more = more;
                timeline.audio = vec![track];
            }
        };
        let clip = |asset| AudioClip {
            asset,
            start: 3000,
            trim_start: 0,
            trim_end: None,
            end_gap: 0,
        };
        // Two WAV clips: LPCM.
        set_track(&mut project, vec![clip(wav)]);
        assert_eq!(rate(&project)?, LPCM_STEREO_BITRATE);
        // A WAV and a Dolby Digital clip: Dolby Digital.
        set_track(&mut project, vec![clip(ac3)]);
        assert_eq!(rate(&project)?, AC3_STEREO_BITRATE);
        Ok(())
    }

    /// M6.868: sound that goes on the disc as it is counts at its own rate beside the video, however much of the title it
    /// plays for (its bytes over the title's time were counted: the video made beside a sound that ends early could not
    /// be sent with it), and takes the bits that are on the disc: none past the video's end, which is left off, and all
    /// of a track's clips.
    #[test]
    fn a_sound_counts_at_its_own_rate_for_as_long_as_it_plays() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("sound-rate")?;
        let (video_path, sound_path) = (dir.path().join("a.mp4"), dir.path().join("a.ac3"));
        fs::write(&video_path, b"video")?;
        let mut project = Project::default();
        let video = project.add_asset(&video_path)?;
        // Dolby Digital of 192 kbit/s, `seconds` of it.
        let write = |seconds: usize| {
            let mut frame = vec![0x0B, 0x77, 0x00, 0x00, 0x14, 0x40, 0x00, 0x00];
            frame.resize(768, 0);
            let bytes: Vec<u8> = frame.into_iter().cycle().take(24_000 * seconds).collect();
            fs::write(&sound_path, bytes)
        };
        write(60)?;
        let sound = project.add_asset(&sound_path)?;
        let timeline = project.add_timeline(video, None)?;
        let found = project.timeline_mut(timeline).ok_or("no timeline")?;
        found.audio = vec![disccraft_project::AudioTrack::of(sound)];
        // A minute of video. (At 99 % and more of it the sound counts as it always did.)
        for (seconds, playing, average) in [
            (60, 192_000, 192_000),
            (30, 192_000, 96_000),
            (600, 192_000, 192_000),
        ] {
            write(seconds)?;
            let timeline = project.timeline(timeline).ok_or("no timeline")?;
            let rate = super::title_sound(&project, timeline, 60.0)?;
            assert_eq!((rate.playing, rate.average), (playing, average));
            let budget = budget_with_probe(&project, &|_| Ok(60.0))?;
            assert_eq!(budget.max_bitrate, MAX_MUX_VIDEO_BITRATE - 192_000);
        }

        // Beside video that goes on the disc as it is: the same bits, and those of every clip of a track.
        let m2v = dir.path().join("a.m2v");
        write_sequence_header(&m2v)?;
        let as_is = project.add_asset(&m2v)?;
        let found = project.timeline_mut(timeline).ok_or("no timeline")?;
        found.video = as_is;
        let video_bits = fs::metadata(&m2v)?.len() * 8;
        let passes = |project: &Project| {
            super::scan_project(project, &|_| Ok(60.0)).map(|scan| scan.passthrough_bits)
        };
        for (seconds, clips, sound_seconds) in [(30, 1, 30), (600, 1, 60), (15, 2, 60)] {
            write(seconds)?;
            let found = project.timeline_mut(timeline).ok_or("no timeline")?;
            let mut track = disccraft_project::AudioTrack::of(sound);
            let more = disccraft_project::AudioClip {
                asset: sound,
                start: 1_350,
                trim_start: 0,
                trim_end: None,
                end_gap: 0,
            };
            track.more = vec![more; clips - 1];
            found.audio = vec![track];
            assert_eq!(passes(&project)?, video_bits + 192_000 * sound_seconds);
        }
        Ok(())
    }

    /// M6.985: PCM (and any sound that is converted) beside a longer video counts to where it ends, with the silence in
    /// front of it and without what is trimmed off. It counted to the title's end: the video was coded at a lower rate
    /// than the disc has room for, or the build was refused as too long for the disc.
    #[test]
    fn a_sound_that_ends_early_counts_to_its_end() -> Result<(), Box<dyn Error>> {
        use disccraft_project::AudioTrack;
        let dir = disccraft_test_support::TempDir::new("prepare-short-pcm")?;
        let write = |name: &str, seconds: u32| -> Result<PathBuf, Box<dyn Error>> {
            let path = dir.path().join(name);
            let length = seconds * 48_000 * 4;
            let mut bytes = b"RIFF".to_vec();
            bytes.extend_from_slice(&(36 + length).to_le_bytes());
            bytes.extend_from_slice(b"WAVEfmt ");
            bytes.extend_from_slice(&16_u32.to_le_bytes());
            bytes.extend_from_slice(&1_u16.to_le_bytes());
            bytes.extend_from_slice(&2_u16.to_le_bytes());
            bytes.extend_from_slice(&48_000_u32.to_le_bytes());
            bytes.extend_from_slice(&192_000_u32.to_le_bytes());
            bytes.extend_from_slice(&4_u16.to_le_bytes());
            bytes.extend_from_slice(&16_u16.to_le_bytes());
            bytes.extend_from_slice(b"data");
            bytes.extend_from_slice(&length.to_le_bytes());
            bytes.resize(44 + usize::try_from(length)?, 0);
            fs::write(&path, bytes)?;
            Ok(path)
        };
        let m2v = dir.path().join("a.m2v");
        write_sequence_header(&m2v)?;
        let mut project = Project::default();
        let movie = project.add_asset(Path::new("movie.mp4"))?;
        let sound = project.add_asset(&write("a.wav", 6)?)?;
        let passing = project.add_asset(&m2v)?;
        let timeline = project.add_timeline(movie, None)?;
        let whole = AudioTrack::of(sound);
        // 60 seconds of video: the whole file, moved to 900 frames (30.03 s), and its first 60 frames (2.002 s).
        let moved = AudioTrack {
            start: 900,
            ..whole.clone()
        };
        let cut = AudioTrack {
            trim_end: Some(60),
            ..whole.clone()
        };
        for (track, seconds) in [(whole.clone(), 6.0), (moved, 36.03), (cut, 2.002)] {
            let found = project.timeline_mut(timeline).ok_or("no timeline")?;
            found.audio = vec![track];
            found.video = movie;
            let found = project.timeline(timeline).ok_or("no timeline")?;
            let rate = super::title_sound(&project, found, 60.0)?;
            assert_eq!(rate.playing, LPCM_STEREO_BITRATE);
            let bits = f64::from(LPCM_STEREO_BITRATE) * seconds;
            assert!((f64::from(rate.average) * 60.0 - bits).abs() < 100.0);
            // Beside video that goes on the disc as it is.
            let found = project.timeline_mut(timeline).ok_or("no timeline")?;
            found.video = passing;
            let scan = super::scan_project(&project, &|_| Ok(60.0))?;
            let sound_bits = scan.passthrough_bits - fs::metadata(&m2v)?.len() * 8;
            // (A whole file counts with its header.)
            assert!((sound_bits as f64 - bits).abs() < 400.0, "{sound_bits}");
        }
        // As long as the title, the rate is the sound's own.
        let found = project.timeline_mut(timeline).ok_or("no timeline")?;
        found.audio = vec![whole];
        let found = project.timeline(timeline).ok_or("no timeline")?;
        let rate = super::title_sound(&project, found, 6.03)?;
        assert_eq!(rate.average, LPCM_STEREO_BITRATE);
        Ok(())
    }

    /// A program stream of two seconds of video that goes on a DVD as it is, with a second of Dolby Digital of `kbps`; and
    /// the bytes of both without the packs.
    fn video_with_sound(kbps: u32) -> Result<(Vec<u8>, usize), Box<dyn Error>> {
        use disccraft_mpeg2venc::encoder::{Encoder, EncoderConfig, Format};
        let mut encoder = Encoder::new(EncoderConfig {
            standard: disccraft_mpeg2venc::Standard::Ntsc,
            gop_size: 15,
            bitrate: 2_000_000,
            max_bitrate: 8_000_000,
            wide: false,
            format: Format::Sd,
            pulldown: false,
        })?;
        let picture = disccraft_mpeg2venc::Frame420 {
            width: 720,
            height: 480,
            y: vec![120; 720 * 480],
            cb: vec![128; 360 * 240],
            cr: vec![128; 360 * 240],
        };
        // A program stream: a pack for each of 60 pictures and of 31 frames of Dolby Digital (a second).
        let sound =
            disccraft_ac3enc::silent_frame(2, false, kbps).map_err(|err| err.to_string())?;
        let mut packed = Vec::new();
        let mut pack = |id: u8, pts: u32, payload: &[u8]| -> Result<(), Box<dyn Error>> {
            packed.extend_from_slice(&[0, 0, 1, 0xBA, 0x44, 0, 4, 0, 4, 1, 1, 0x89, 0xC3, 0xF8]);
            packed.extend_from_slice(&[0, 0, 1, id]);
            packed.extend_from_slice(&u16::try_from(8 + payload.len())?.to_be_bytes());
            let time = [
                0x21 | u8::try_from(pts >> 30)? << 1,
                u8::try_from(pts >> 22 & 0xFF)?,
                u8::try_from(pts >> 14 & 0xFE)? | 1,
                u8::try_from(pts >> 7 & 0xFF)?,
                u8::try_from(pts << 1 & 0xFE)? | 1,
            ];
            packed.extend_from_slice(&[0x81, 0x80, 5]);
            packed.extend_from_slice(&time);
            packed.extend_from_slice(payload);
            Ok(())
        };
        let mut video_bytes = 0;
        for index in 0..60_u32 {
            let coded = encoder.encode_frame(&picture)?;
            video_bytes += coded.len();
            pack(0xE0, 90_000 + index * 3003, &coded)?;
            if index < 31 {
                let payload = [&[0x80, 1, 0, 1][..], &sound].concat();
                pack(0xBD, 90_000 + index * 2880, &payload)?;
            }
        }
        let bytes = video_bytes + 31 * sound.len();
        Ok((packed, bytes))
    }

    /// M6.1038: titles converted at the automatic rate fit the disc with what the packs of their PCM leave empty (an hour
    /// and a half with 5.1 was 1.4 % larger than a DVD-5); those that fitted keep their rate.
    #[test]
    fn the_automatic_rate_leaves_room_for_the_empty_part_of_pcms_packs()
    -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("prepare-packs-fit")?;
        for (channels, minutes, fitted) in [
            (2_u16, 100.0, true),
            (2, 170.0, false),
            (6, 55.0, true),
            (6, 90.0, false),
        ] {
            let path = dir.path().join(format!("{channels}.wav"));
            let block = channels * 2;
            let mut bytes = [b"RIFF", &[0xFF; 4][..], b"WAVEfmt ", &[16, 0, 0, 0, 1, 0]].concat();
            bytes.extend(channels.to_le_bytes());
            bytes.extend(48_000_u32.to_le_bytes());
            bytes.extend((48_000 * u32::from(block)).to_le_bytes());
            bytes.extend([block, 16].map(u16::to_le_bytes).as_flattened());
            bytes.extend([b"data", &4800_u32.to_le_bytes()[..], &[0; 4800]].concat());
            fs::write(&path, bytes)?;
            let mut project = Project::default();
            let movie = project.add_asset(Path::new("movie.mp4"))?;
            let sound = project.add_asset(&path)?;
            let timeline = project.add_timeline(movie, None)?;
            let found = project.timeline_mut(timeline).ok_or("no timeline")?;
            // (A twentieth of a second, moved to the end of the title: the track goes all along it.)
            let track = disccraft_project::AudioTrack {
                start: (minutes * 60.0 * 30_000.0 / 1001.0) as u32 - 2,
                ..disccraft_project::AudioTrack::of(sound)
            };
            found.audio = vec![track];
            let probe = |_: &Path| Ok(minutes * 60.0);
            let estimate = super::estimate_with_probe(&project, &probe)?;
            let scan = super::scan_project(&project, &probe)?;
            let max = super::budget_with_probe(&project, &probe)?.max_bitrate;
            let bits = super::capacity_bits(&project, super::Extras::of(&project, &probe))?;
            let before = super::allocate_video_bitrate(bits, &scan, max)?;
            let case = format!("{channels} channels, {minutes} min: {estimate:?}, was {before}");
            assert_eq!(estimate.video_bitrate == before, fitted, "{case}");
            let full = estimate.capacity_bytes;
            assert!(estimate.estimated_bytes <= full, "{case}");
            assert!(
                fitted || estimate.estimated_bytes > full / 100 * 99,
                "{case}"
            );
        }
        Ok(())
    }

    /// M6.985: a title whose video goes on the disc as it is and that has no audio track plays its file's own sound,
    /// which counted as nothing.
    #[test]
    fn a_titles_own_sound_counts_beside_video_used_as_it_is() -> Result<(), Box<dyn Error>> {
        let (packed, bytes) = video_with_sound(384)?;
        let dir = disccraft_test_support::TempDir::new("prepare-own-sound")?;
        let path = dir.path().join("a.mpg");
        fs::write(&path, packed)?;
        let mut project = Project::default();
        let video = project.add_asset(&path)?;
        let timeline = project.add_timeline(video, None)?;
        assert!(passes_through(&project, &path));
        assert_eq!(
            project.timeline(timeline).map(|found| found.audio.len()),
            Some(0)
        );
        let scan = super::scan_project(&project, &|_| Ok(2.002))?;
        assert_eq!(scan.passthrough_bits, u64::try_from(bytes)? * 8);
        Ok(())
    }

    /// M6.1037: the sound a clip brings along that is converted counts in the timeline's rate at what it is converted to,
    /// PCM when its asset asks for that, in its packs. It counted as 192 kbit/s of Dolby Digital: a video without the room
    /// for PCM was refused only at the end of the build.
    #[test]
    fn a_clips_own_sound_counts_at_what_it_is_converted_to() -> Result<(), Box<dyn Error>> {
        use disccraft_project::TranscodeAudio;
        let dir = disccraft_test_support::TempDir::new("prepare-brought-sound")?;
        let mut project = Project::default();
        // 640 kbit/s is more than a DVD has.
        for (kbps, sound, said) in [
            (384, TranscodeAudio::Pcm, (384_000, 384_000)),
            (640, TranscodeAudio::DolbyDigital, (192_000, 192_000)),
            (640, TranscodeAudio::Pcm, (1_536_000, 1_612_800)),
        ] {
            let path = dir.path().join(format!("{kbps}.mpg"));
            fs::write(&path, video_with_sound(kbps)?.0)?;
            project.timelines.clear();
            let video = project.add_asset(&path)?;
            let found = project.assets.get_mut(&video).ok_or("no asset")?;
            found.transcode_audio = sound;
            let timeline = project.add_timeline(video, None)?;
            let found = project.timeline_mut(timeline).ok_or("no timeline")?;
            found.audio.clear();
            let rates = super::timeline_rates(&project);
            let rates: Vec<_> = rates.iter().map(|rate| (rate.audio, rate.packed)).collect();
            assert_eq!(rates, [said], "{kbps} {sound:?}");
        }
        Ok(())
    }

    /// M6.309: Dolby Digital clips of one form on a track are joined by their frames: the first clip's frames as
    /// they are, silent frames of the same form up to where the second starts, then its frames as they are.
    #[test]
    fn dolby_digital_clips_are_joined_without_decoding() -> Result<(), Box<dyn Error>> {
        use disccraft_project::{AudioClip, AudioTrack};
        let dir = TempDir::new("prepare-ac3-join")?;
        // A second of a 440 Hz tone, encoded as AC-3.
        let wav = dir.join("tone.wav");
        let samples = 48_000u32;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + samples * 4).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&48_000u32.to_le_bytes());
        bytes.extend_from_slice(&(48_000u32 * 4).to_le_bytes());
        bytes.extend_from_slice(&4u16.to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&(samples * 4).to_le_bytes());
        for n in 0..samples {
            let value =
                ((f64::from(n) * 440.0 * std::f64::consts::TAU / 48_000.0).sin() * 8_000.0) as i16;
            for _ in 0..2 {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
        }
        fs::write(&wav, &bytes)?;
        let ac3 = dir.join("tone.ac3");
        disccraft_ac3enc::encode_wav(&wav, &ac3).map_err(|err| err.to_string())?;
        let source = fs::read(&ac3)?;
        let source_frames = disccraft_psmux::es::parse_ac3(&source, 0)
            .map_err(|err| err.to_string())?
            .frames
            .len();

        let mut project = Project::default();
        let sound = project.add_asset(&ac3)?;
        // The whole file at the start, and again 2 seconds (60 NTSC frames) in.
        let track = AudioTrack {
            more: vec![AudioClip {
                asset: sound,
                start: 60,
                trim_start: 0,
                trim_end: None,
                end_gap: 0,
            }],
            ..AudioTrack::of(sound)
        };
        let joined =
            super::ac3_clip_sequence(&project, &track, &dir.join("cache"))?.ok_or("not joined")?;
        let super::PreparedAudio::DelayedAc3 { path, delay } = joined else {
            return Err("not as it is".into());
        };
        let data = fs::read(&path)?;
        let stream = disccraft_psmux::es::parse_ac3(&data, 0).map_err(|err| err.to_string())?;
        // 2.002 s = 62.56 frames of 1536 samples. M6.1781: both clips are a quarter of a frame from their places, 9 ms (the
        // second one was 14 ms late).
        assert!((8_990..=9_010).contains(&(delay / 27)), "{delay}");
        let gap = 62usize.saturating_sub(source_frames);
        assert_eq!(stream.frames.len(), source_frames * 2 + gap);
        // The clips' frames are the file's own bytes.
        assert_eq!(data.get(..source.len()), Some(source.as_slice()));
        assert_eq!(
            data.get(data.len() - source.len()..),
            Some(source.as_slice())
        );
        // A WAV among them: not joined this way.
        let other = project.add_asset(&wav)?;
        let mixed = AudioTrack {
            more: vec![AudioClip {
                asset: other,
                start: 60,
                trim_start: 0,
                trim_end: None,
                end_gap: 0,
            }],
            ..AudioTrack::of(sound)
        };
        assert!(super::ac3_clip_sequence(&project, &mixed, &dir.join("cache"))?.is_none());
        Ok(())
    }

    /// M6.844: clips of Dolby Digital one after another each start within half a frame (16 ms) of their place, however
    /// many there are: 13 disc frames are 13.6 of its frames, and 14 of them sound in each.
    #[test]
    fn dolby_digital_clips_do_not_get_later_and_later() -> Result<(), Box<dyn Error>> {
        use disccraft_project::{AudioClip, AudioTrack};
        const CLIPS: u32 = 40;
        const LENGTH: u32 = 13;
        let dir = TempDir::new("prepare-ac3-late")?;
        // 32 frames, each telling which one it is: a whole second of them.
        let silent =
            disccraft_ac3enc::silent_frame(2, false, 192).map_err(|err| err.to_string())?;
        let frames: Vec<Vec<u8>> = (0..32_u8)
            .map(|number| {
                let mut frame = silent.clone();
                if let Some(last) = frame.iter_mut().rev().nth(20) {
                    *last = number;
                }
                frame
            })
            .collect();
        let ac3 = dir.join("counted.ac3");
        fs::write(&ac3, frames.concat())?;
        let mut project = Project::default();
        let sound = project.add_asset(&ac3)?;
        let clip = |index: u32, trim_start: u32| AudioClip {
            asset: sound,
            start: index * LENGTH,
            trim_start,
            trim_end: Some(trim_start + LENGTH),
            end_gap: 0,
        };
        let joined =
            |first: AudioClip, more: Vec<AudioClip>| -> Result<(i64, Vec<u8>), Box<dyn Error>> {
                let track = AudioTrack {
                    start: first.start,
                    trim_start: first.trim_start,
                    trim_end: first.trim_end,
                    more,
                    ..AudioTrack::of(sound)
                };
                let joined = super::ac3_clip_sequence(&project, &track, &dir.join("cache"))?
                    .ok_or("not joined")?;
                let super::PreparedAudio::DelayedAc3 { path, delay } = joined else {
                    return Err("not as it is".into());
                };
                let numbers = fs::read(path)?
                    .chunks(silent.len())
                    .map(|frame| frame.iter().rev().nth(20).copied().unwrap_or(255))
                    .collect();
                Ok((delay, numbers))
            };
        // Every clip the same part of the file, or from 2 frames (just behind the start of one of its own, which is in it with
        // the most of it: M6.1781) in.
        for from in [0, 2] {
            let more = (1..CLIPS).map(|index| clip(index, from)).collect();
            let (delay, heard) = joined(clip(0, from), more)?;
            let first = u8::try_from(from)?;
            let late = i64::from(first) * 1536 - i64::from(from) * 8008 / 5;
            let starts: Vec<i64> = (0_i64..)
                .zip(&heard)
                .filter(|(_, number)| **number == first)
                .map(|(place, _)| place * 1536 + delay * 48 / 27_000)
                .collect();
            assert_eq!(starts.len(), CLIPS as usize, "{heard:?}");
            for (index, start) in (0..CLIPS).zip(starts) {
                let wanted = i64::from(index * LENGTH) * 8008 / 5 + late;
                assert!(
                    start.abs_diff(wanted) <= 769,
                    "{index}: {start}, not {wanted}"
                );
            }
        }
        // A file cut in two and left where it was is the file.
        let heard = joined(clip(0, 0), vec![clip(1, LENGTH)])?;
        assert_eq!(heard, (0, (0..27).collect::<Vec<u8>>()));
        // M6.1781: one clip alone is at its very time, a frame that has its middle in it whole: moved, trimmed and where it
        // was, and trimmed and put at the start of the title, where the frame it starts in is heard from the title's start on
        // (at most half a frame late). Each: its start, in and out points, its first frame and how many there are.
        for (start, trim_start, trim_end, first, count) in [
            (51, 0, None, 0, 32),
            (7, 7, None, 7, 25),
            (14, 14, Some(21), 15, 7),
            (0, 14, None, 15, 17),
            (0, 7, None, 7, 25),
            (0, 0, Some(7), 0, 7),
        ] {
            let one = AudioClip {
                start,
                trim_end,
                ..clip(0, trim_start)
            };
            let (delay, heard) = joined(one, Vec::new())?;
            let silent = heard.iter().take_while(|number| **number == 0).count();
            let silent = if first == 0 {
                heard.len() - count
            } else {
                silent
            };
            let own: Vec<u8> = heard.iter().skip(silent).copied().collect();
            let wanted: Vec<u8> = (first..).take(count).collect();
            assert_eq!(own, wanted, "{start} {trim_start}: {heard:?}");
            let begins = i64::from(start) * 900_900 + i64::from(first) * 864_000
                - i64::from(trim_start) * 900_900;
            let placed = delay + i64::try_from(silent)? * 864_000;
            let off = placed - begins.max(0);
            assert!((-300..=0).contains(&off), "{start} {trim_start}: {off}");
            assert!((0..864_000).contains(&delay), "{delay}");
        }
        Ok(())
    }

    /// M6.495: the clips of a timeline of several clips are transcoded side by side before the timeline joins them,
    /// each video once, at the rate the join gives it (the first clip's own setting, else the disc's); a timeline of
    /// one whole clip is made as a title, not here; `only` keeps that asset's clips.
    #[test]
    fn the_clips_of_a_joined_timeline_are_listed_once_each() -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new("prepare-joined-clips")?;
        let (first, second) = (dir.join("first.mp4"), dir.join("second.mp4"));
        fs::write(&first, b"not a stream that goes on the disc as it is")?;
        fs::write(&second, b"nor this")?;
        let mut project = Project::default();
        let one = project.add_asset(&first)?;
        let two = project.add_asset(&second)?;
        let joined = project.add_timeline(one, Some("Joined".to_owned()))?;
        project
            .timelines
            .get_mut(&joined)
            .ok_or("no timeline")?
            .more_video = vec![two, one];
        let _alone = project.add_timeline(two, Some("Alone".to_owned()))?;
        let budget = Budget {
            video_bitrate: 5_000_000,
            max_bitrate: 9_000_000,
            max_average: 9_000_000,
            wide: false,
            audio_bitrate: AC3_STEREO_BITRATE,
            mended: false,
        };
        let listed = |project: &Project, only| -> Vec<(u64, u32)> {
            clips_to_transcode(project, &budget, only)
                .iter()
                .map(|(timeline, budget)| (timeline.video.0, budget.video_bitrate))
                .collect()
        };
        assert_eq!(
            listed(&project, None),
            [(one.0, 5_000_000), (two.0, 5_000_000)]
        );
        assert_eq!(listed(&project, Some(two)), [(two.0, 5_000_000)]);
        // Each listed as the timeline of that one clip.
        let clips = clips_to_transcode(&project, &budget, None);
        assert!(
            clips
                .iter()
                .all(|(timeline, _)| timeline.more_video.is_empty())
        );
        // The first clip's own rate is the joined timeline's, as the join gives it to every clip.
        project
            .assets
            .get_mut(&one)
            .ok_or("no asset")?
            .transcode_kbps = Some(4_000);
        assert_eq!(
            listed(&project, None),
            [(one.0, 4_000_000), (two.0, 4_000_000)]
        );
        Ok(())
    }

    /// M6.1183: the video of a timeline of several clips makes each clip's video, not the timeline's audio tracks
    /// again: those are the title's, made beside its video. (Made for each clip too, two threads wrote the same cut
    /// of sound at once, and a build ended with "access denied".) Here the track's asset is missing: the clip's own
    /// failure is the one met, not the track's.
    #[test]
    fn a_joined_timelines_video_leaves_the_audio_tracks_to_the_title() -> Result<(), Box<dyn Error>>
    {
        let dir = disccraft_test_support::TempDir::new("joined-video-only")?;
        let (first, second) = (dir.join("first.mp4"), dir.join("second.mp4"));
        fs::write(&first, b"not a stream that goes on the disc as it is")?;
        fs::write(&second, b"nor this")?;
        let mut project = Project::default();
        let one = project.add_asset(&first)?;
        let two = project.add_asset(&second)?;
        let joined = project.add_timeline(one, Some("Joined".to_owned()))?;
        let timeline = project.timelines.get_mut(&joined).ok_or("no timeline")?;
        timeline.more_video = vec![two];
        timeline.audio.push(disccraft_project::AudioTrack::of(
            disccraft_project::AssetId(u64::MAX),
        ));
        let timeline = project.timelines.get(&joined).ok_or("no timeline")?;
        let budget = Budget {
            video_bitrate: 5_000_000,
            max_bitrate: 9_000_000,
            max_average: 9_000_000,
            wide: false,
            audio_bitrate: AC3_STEREO_BITRATE,
            mended: false,
        };
        let failed = super::prepare_title_video(
            &project,
            timeline,
            &dir.join("cache"),
            &budget,
            &mut |_, _| {},
        )
        .err()
        .ok_or("a clip that is not a video was made")?;
        assert!(
            !matches!(&failed, DvdError::Invalid(message) if message.contains("referenced asset")),
            "{failed}"
        );
        Ok(())
    }

    fn write_sequence_header(path: &Path) -> Result<(), Box<dyn Error>> {
        let mut file = fs::File::create(path)?;
        file.write_all(&sequence_header_bytes())?;
        Ok(())
    }

    fn sequence_header_bytes() -> Vec<u8> {
        let mut bytes = vec![0x00, 0x00, 0x01, 0xB3];
        let width = 720u32;
        let height = 480u32;
        let aspect = 2u32;
        let rate = 4u32;
        let bit_rate = 24_500u32;

        push_u8(&mut bytes, width >> 4);
        push_u8(&mut bytes, ((width & 0x0F) << 4) | ((height >> 8) & 0x0F));
        push_u8(&mut bytes, height & 0xFF);
        push_u8(&mut bytes, (aspect << 4) | rate);
        push_u8(&mut bytes, bit_rate >> 10);
        push_u8(&mut bytes, (bit_rate >> 2) & 0xFF);
        push_u8(&mut bytes, (bit_rate & 0x03) << 6);

        bytes
    }

    fn push_u8(bytes: &mut Vec<u8>, value: u32) {
        bytes.push(u8::try_from(value).unwrap_or(0));
    }
}

/// Size estimate of a DVD build, without transcoding anything.
#[derive(Debug, Clone, PartialEq)]
pub struct Estimate {
    /// Disc capacity in bytes.
    pub capacity_bytes: u64,
    /// Bytes of material that is used as is (passthrough video and explicit audio files). M6.1712: with that of an SD
    /// Blu-ray's titles of another format ([`crate::hd_on_sd`]).
    pub passthrough_bytes: u64,
    /// Seconds of material that will be transcoded. M6.1712: with those of an SD Blu-ray's titles of another format.
    pub transcode_seconds: f64,
    /// Video bitrate the transcoder will use (0 when nothing is transcoded). M6.1712: of an SD Blu-ray whose SD titles
    /// convert nothing, that of its titles of another format ([`crate::hd_on_sd_title_bitrate`]; of their seconds on the
    /// average where they have several).
    pub video_bitrate: u32,
    /// M6.1712: the video bitrate an SD Blu-ray's titles of another format (HD, or the other TV system's SD:
    /// [`crate::hd_on_sd`]) are encoded at in HD, 0 where none is; one in the other TV system's SD is encoded at less
    /// ([`crate::hd_on_sd_title_bitrate`]). They were left out of the seconds, the rate and the bytes kept as they are: a PAL
    /// disc of NTSC video was said to convert nothing.
    pub hd_on_sd_bitrate: u32,
    /// Estimated bytes of the finished disc: the title VOBs (their streams and what multiplexing adds), the menus, the
    /// subtitles, the ROM content and (M6.1694) the file system and the navigation files.
    pub estimated_bytes: u64,
    /// M6.930: what the menus take of it (moving ones at their rate, still ones about what a photo takes).
    pub menu_bytes: u64,
    /// M6.930: what the subtitles take of it, about.
    pub subtitle_bytes: u64,
    /// M6.498: what multiplexing adds to the titles' streams, in `estimated_bytes` ([`mux_bytes`]); 0 on an HD Blu-ray,
    /// whose rates are counted with it.
    pub mux_bytes: u64,
    /// Bytes of the ROM content (the files beside the video; 0 without any).
    pub rom_bytes: u64,
    /// M6.1694: what the disc's file system and its navigation files take of `estimated_bytes`, at most (UDF and a DVD's
    /// ISO 9660; a DVD's `.IFO` and `.BUP` files, a Blu-ray's index, movie objects, playlists and clip information).
    pub file_system_bytes: u64,
    /// Estimated bytes of each timeline (video, audio and multiplexing), in timeline order.
    pub timelines: Vec<(TimelineId, u64)>,
    /// M6.498: on a DVD9 with a manual layer break, how the estimate falls on the two layers.
    pub layers: Option<LayerEstimate>,
    /// M6.1616: what the rates of the titles DiscCraft converts at a rate of its own are lowered to take off the disc,
    /// bytes, as a build of the project as it is came out larger than its capacity and a build again at lower rates was
    /// asked for ([`DiscFit`]); 0: the usual rates.
    pub fitted_bytes: u64,
}

/// How a DVD9's estimate falls on its layers at a manual layer break (M6.498): the titles before the break's timeline
/// and its timeline up to the break (at each clip's rate, its sound evenly) on layer 0, the rest on layer 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayerEstimate {
    /// Bytes on layer 0.
    pub layer0_bytes: u64,
    /// The most layer 0 of a dual-layer disc holds (2,086,912 sectors).
    pub layer0_max: u64,
    /// Bytes on layer 1, which holds no more than layer 0 (DVD+R DL / DVD-R DL, opposite track path).
    pub layer1_bytes: u64,
}

/// Sectors of the largest layer 0 of a DVD+R DL / DVD-R DL.
pub const LAYER0_MAX_SECTORS: u64 = 2_086_912;

/// What a DVD's multiplexing adds to `stream_bytes` of streams, `sound_bytes` of them sound, in `vobus` VOBUs of `pictures`
/// pictures (M6.498; M6.1703): the pack header (14 bytes) and the PES packet's header (9) of each video pack
/// ([`VIDEO_PACK_SHARE`]), and of a sound's ([`SOUND_PACK_SHARE`]), the times of each picture ([`PICTURE_TIMES`]), and in
/// each VOBU its NAV pack and what its last packs leave empty ([`VOBU_BYTES`]). M6.498 counted every stream as sound, and a
/// NAV pack every half a second: at a low rate a VOBU presents 0.4 s, and the 1 kB its last packs leave empty was not counted
/// (10 minutes of noise at 1.15 Mbit/s came out 1.77 MB larger than that, at 2.05 Mbit/s 1.51 MB, at 4.03 Mbit/s 0.91 MB),
/// at 8 Mbit/s it counted 0.44 MB more (a DVD-5 of 75 minutes 14 MB more), and the 1.6 % of a sound's packs for the video's
/// 1.1 %. Of those 10 minutes this counts 0.1 to 0.2 MB more than came out where a VOBU presents 0.4 s, 1.6 MB where it
/// presents 0.6 s (a GOP of 18 pictures, as of video whose scenes seldom change).
#[must_use]
pub fn mux_bytes(stream_bytes: u64, sound_bytes: u64, (vobus, pictures): (u64, f64)) -> u64 {
    let sound = sound_bytes.min(stream_bytes);
    let video = stream_bytes.saturating_sub(sound);
    // (Bytes.)
    let packs = video as f64 * VIDEO_PACK_SHARE
        + sound as f64 * SOUND_PACK_SHARE
        + pictures.max(0.0) * PICTURE_TIMES;
    // `as` saturates; bytes of a disc.
    (packs.ceil() as u64).saturating_add(vobus.saturating_mul(VOBU_BYTES))
}

/// M6.1703: what a DVD's video packs take beside the video they carry, as a share of it: a pack header (14 bytes) and a PES
/// packet's header (9) of each 2,048 bytes, with the packs that end a VOBU (10 minutes of noise: 1.147 % at 1.15 Mbit/s,
/// 1.139 % at 8).
const VIDEO_PACK_SHARE: f64 = 0.0115;

/// M6.1703: what a DVD's sound packs take beside what they carry: 32 bytes of 2,048 (the pack header, the PES packet's, its
/// time and the private stream's), of the 2,016 bytes a pack of Dolby Digital or DTS carries; of LPCM and MPEG audio, of
/// what their packs would carry filled ([`SoundRate::packed`], with what they leave empty).
const SOUND_PACK_SHARE: f64 = 32.0 / 2016.0;

/// M6.1703: what each picture's times (PTS and DTS) take of its first pack: 6.65 bytes a picture in NTSC, 6.96 in PAL, of
/// 10 minutes of noise at any rate.
const PICTURE_TIMES: f64 = 7.0;

/// M6.1703: what a VOBU takes beside its streams' packs: its NAV pack, and what its last packs leave empty (on average 897 to
/// 1,027 bytes of 10 minutes of noise at 1.1 to 8 Mbit/s in NTSC and PAL, 1,172 of a minute: the last pack of its video,
/// whose sound runs on into the next).
const VOBU_BYTES: u64 = 2048 + 1032;

/// M6.1703: what a VOBU of the black a build makes ([`sound_only::built_black_gops`]) takes beside its streams' packs: its
/// NAV pack. (What its last video pack leaves empty is counted with its video: [`BlackAs::Packed`].)
const BLACK_VOBU_BYTES: u64 = 2048;

/// M6.1703: the most VOBUs a second of a DVD's title has: in its cell, each presents 0.4 s or more (M6.914).
const VOBUS_A_SECOND: f64 = 2.5;

/// M6.1703: the most VOBUs a title playing `seconds` in `cells` cells has: [`VOBUS_A_SECOND`], and one more in each cell,
/// whose last one may present less.
fn most_vobus(seconds: f64, cells: u64) -> u64 {
    // `as` saturates; VOBUs of a disc.
    ((seconds.max(0.0) * VOBUS_A_SECOND).ceil() as u64).saturating_add(cells)
}

/// M6.1703: [`mux_bytes`] of DVD titles of `stream_bytes`, with `sound_bits` and `empty_bits` of their sounds (M6.1037: what
/// the packs of a sound leave empty is on the disc beside them), playing `seconds` in `vobus` VOBUs, and in `black` VOBUs
/// of the black their build makes ([`BLACK_VOBU_BYTES`]).
fn dvd_mux(
    stream_bytes: u64,
    (sound_bits, empty_bits): (f64, f64),
    (seconds, (vobus, black)): (f64, (u64, u64)),
    standard: VideoStandard,
) -> u64 {
    // `as` saturates; bytes of a disc.
    let empty = (empty_bits / 8.0) as u64;
    let sound = (sound_bits / 8.0) as u64;
    let frame = frame_ticks(standard) as f64 / 254_016_000_000.0;
    let pictures = seconds.max(0.0) / frame;
    let packs = mux_bytes(
        stream_bytes.saturating_add(empty),
        sound.saturating_add(empty),
        (vobus, pictures),
    );
    packs
        .saturating_add(black.saturating_mul(BLACK_VOBU_BYTES))
        .saturating_add(empty)
}

/// M6.1703: the most VOBUs the title of `timeline` has on a DVD ([`most_vobus`]: of its clips as they play, its alternatives
/// of parental chapters with them, in a cell for each chapter and one for a layer break); of a clip whose video goes on as
/// it is, the GOPs it plays where they are fewer (a VOBU is one GOP or more, M6.914), but where some of them are converted.
/// Apart, the VOBUs of the black its build makes (of sound alone, after its video, in the gaps in front of its clips): its
/// GOPs ([`sound_only::built_black_gops`]), as many before it is made as once it is (in the project as the build makes it,
/// [`as_built`]: clips of it, [`is_built_black`]), each with no more than its NAV pack ([`BLACK_VOBU_BYTES`]). Counted as
/// VOBUs of the time it plays, 2.5 a second with what their last packs leave empty, a minute of sound alone was estimated at
/// 3.41 MB of titles of 3.18.
fn timeline_vobus(
    project: &Project,
    timeline: &Timeline,
    probe: &dyn Fn(&Path) -> Result<f64, DvdError>,
) -> (u64, u64) {
    let mut black = sound_only::built_black_gops(project, timeline);
    let extended = crate::parental::with_alternatives(project, timeline);
    let timeline = extended.as_ref().unwrap_or(timeline);
    let cells = u64::try_from(timeline.chapters.len())
        .unwrap_or(u64::MAX)
        .saturating_add(1);
    let Some(spans) = clip_spans(project, timeline, probe) else {
        return (most_vobus(0.0, cells), black);
    };
    let standard = project.settings.standard;
    let (mut seconds, mut fewer) = (0.0_f64, 0_u64);
    for (index, (video, _, length)) in spans.iter().enumerate() {
        let path = asset_path(project, *video).ok();
        let trim = timeline.video_trim(index);
        let gops = |path: &Path| gops::played_gops(path, standard, trim);
        let built = path.as_deref().filter(|path| is_built_black(path));
        if let Some(gops) = built.and_then(gops) {
            black = black.saturating_add(gops);
            continue;
        }
        seconds += length.max(0.0);
        let Some(path) = path else {
            continue;
        };
        if !passes_through(project, &path) || anew::few(project, &path).is_some() {
            continue;
        }
        if let Some(gops) = gops(&path) {
            // `as` saturates; VOBUs of a clip. (Whole ones, as [`most_vobus`] counts more.)
            let counted = (length.max(0.0) * VOBUS_A_SECOND).floor() as u64;
            fewer = fewer.saturating_add(counted.saturating_sub(gops));
        }
    }
    (most_vobus(seconds, cells).saturating_sub(fewer), black)
}

/// M6.1703: the most VOBUs the titles of a DVD have: its timelines' ([`timeline_vobus`]) and its slideshows' (a cell for
/// each slide).
fn dvd_vobus(project: &Project, probe: &dyn Fn(&Path) -> Result<f64, DvdError>) -> (u64, u64) {
    let timelines = project.timelines.values();
    let timelines = timelines.map(|timeline| timeline_vobus(project, timeline, probe));
    let shows = project.slideshows.values().filter_map(|show| {
        let cells = u64::try_from(show.slides.len()).unwrap_or(u64::MAX);
        let seconds = slideshow_seconds(project, show).ok()?;
        Some((most_vobus(seconds, cells.saturating_add(1)), 0))
    });
    timelines
        .chain(shows)
        .fold((0, 0), |(vobus, black), (more, more_black)| {
            (vobus.saturating_add(more), black.saturating_add(more_black))
        })
}

/// M6.498's count of what a DVD's multiplexing adds to `stream_bytes` of streams playing `seconds`, which
/// [`beside_empty_packs`] keeps (M6.1703): each 2048-byte pack carries 2016 bytes of a stream, and a VOBU of half a second
/// begins with a NAV pack.
fn packs_and_navs(stream_bytes: u64, seconds: f64) -> u64 {
    let packs = stream_bytes.saturating_mul(32) / 2016;
    // `as` saturates; seconds of a disc.
    let navs = (seconds.max(0.0) * 2.0 * 2048.0) as u64;
    packs.saturating_add(navs)
}

/// What a Blu-ray's transport stream adds to `stream_bytes` of SD titles' streams playing `seconds` (M6.930, with a DVD's
/// multiplexing before, which came out 2 to 6 % too small): a 192-byte packet carries 184 bytes of a stream, and the
/// tables, the clock and what the last packet of each picture and sound frame leaves empty take 142 kbit/s (measured
/// at 1.8 to 5 Mbit/s).
#[must_use]
fn bd_mux_bytes(stream_bytes: u64, seconds: f64) -> u64 {
    let packets = stream_bytes.saturating_mul(8) / 184;
    // `as` saturates; seconds of a disc.
    packets.saturating_add((seconds.max(0.0) * BD_SD_TABLES_BITRATE / 8.0) as u64)
}

/// The bits a second of [`bd_mux_bytes`] that do not depend on the streams' size.
const BD_SD_TABLES_BITRATE: f64 = 142_000.0;

/// The bits that SD titles playing `seconds` may take of `capacity_bits` of a Blu-ray before they are multiplexed. The
/// transport stream comes out as large as [`bd_mux_bytes`] says: half of the reserve ([`capacity_bits`]) is enough.
fn bd_stream_bits(capacity_bits: u64, seconds: f64) -> u64 {
    let bits = capacity_bits as f64 * 1.02 - seconds * BD_SD_TABLES_BITRATE;
    // `as` saturates, and takes no negative number.
    (bits * 184.0 / 192.0) as u64
}

/// How long the project's timelines and slideshows play (one whose files cannot be read counts nothing).
fn played_seconds(project: &Project, probe: &dyn Fn(&Path) -> Result<f64, DvdError>) -> f64 {
    let timelines = project
        .timelines
        .values()
        .filter_map(|timeline| timeline_play_seconds(project, timeline, probe));
    let slideshows = project
        .slideshows
        .values()
        .filter_map(|slideshow| slideshow_seconds(project, slideshow).ok());
    timelines.chain(slideshows).sum()
}

/// M6.1655: [`played_seconds`] of the SD titles, whose transport stream the estimate counts ([`bd_mux_bytes`]): not of the HD
/// titles of an SD Blu-ray ([`crate::hd_on_sd`]), counted with their own (`HdBudget::timeline_bytes`). The estimate counted
/// the tables of an SD title's stream for them too, 142 kbit/s: of an SD Blu-ray of 24 MB with a title of HD clips of 10 and 6
/// seconds, 3 seconds of black between them and 10 after them, 0.52 MB more than the disc took, which made the estimate
/// larger than the disc (24.16 MB, its titles 23.52) and the check say that it did not fit, at the rate worked out to fit it.
fn sd_played_seconds(project: &Project, probe: &dyn Fn(&Path) -> Result<f64, DvdError>) -> f64 {
    let hd = project.timelines.values();
    let hd = hd.filter(|timeline| crate::hd_on_sd(project, timeline));
    let hd: f64 = hd
        .filter_map(|timeline| timeline_play_seconds(project, timeline, probe))
        .sum();
    (played_seconds(project, probe) - hd).max(0.0)
}

/// Estimate the disc usage of `project` (probes media durations; fails like a build would when the content cannot fit).
///
/// # Errors
///
/// Returns the same errors as the bitrate allocation of a build: unreadable or unsupported media, or content too long for the capacity.
pub fn estimate(project: &Project) -> Result<Estimate, DvdError> {
    // M6.1462: a file is read through more than once for it: by the media reader (opened for what the file is), for
    // DiscCraft's own index of a program or transport stream (whether its video goes on as it is) and, on a DVD, for its
    // MPEG-2 GOPs. One after the other they took half of a first build of a 30-minute clip that goes on as it is (M6.1468:
    // 4.7 of a DVD's 11.5 seconds). They read a file at the same time, one file after another: on a hard disk or a network
    // drive, readings of one file at once gather where the drive has got to and have it read once (the others take what
    // one has just read from the system's cache), where readings of two files at once would have the disk go to and fro
    // between them (M6.1462 indexed a Blu-ray's files in turn on a thread of its own, beside the estimate's openings).
    // M6.1477: and what the estimate asks of a file is asked right after ([`ask_ahead`]).
    {
        let _look = OneLook::new();
        let _same = ProjectLook::new(project);
        for (path, asset) in files_to_read(project) {
            if !disccraft_transcode::probe_ready(&path) {
                crate::demux::read_together(&path, project.settings.kind == DiscKind::Dvd);
            }
            ask_ahead(project, asset, &path);
        }
    }
    estimate_now(project)
}

/// M6.1477: asks of the video `asset`, whose file is `path`, all that the estimate asks of its index and of its opening, one
/// after the other (also of a file opened before, whose index may be gone); the answers are remembered. Only a few open files
/// and some of the indexes (M6.1480: as many as their room allows) are kept (`media_cache`, `ts_index`): of a project with
/// more files than that, each was gone by the time it was asked about, and was read through again for the estimate's sounds
/// and once more for its sizes.
fn ask_ahead(project: &Project, asset: AssetId, path: &Path) {
    let goes_as_is = asset_goes_as_is(project, asset);
    let _ = plays_its_dts(project, asset);
    let _ = crate::ac3_track::plays_its_ac3(project, asset);
    if goes_as_is {
        let _ = container(path, project.settings.standard);
    } else {
        let _ = disccraft_transcode::converted_channels(path, 0);
    }
    // (The Dolby Digital beside video that goes as it is, and that of a Blu-ray's encoded title: [`own_sound_rate`].)
    if goes_as_is || project.settings.kind == DiscKind::BluRay {
        let _ = container_ac3(project, path);
    }
}

/// M6.1462: the files the estimate of `project` reads through ([`estimate`]): the video files of its timelines, in their
/// order (M6.1468: on a DVD too), each with one of the assets that show it. None for a thread that does not wait for what is
/// read on a thread of its own (`disccraft_transcode::NoWait`, the window's).
fn files_to_read(project: &Project) -> Vec<(PathBuf, AssetId)> {
    if !disccraft_transcode::waits_for_answers() {
        return Vec::new();
    }
    let mut files: Vec<(PathBuf, AssetId)> = Vec::new();
    let mut known: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
    let videos = project.timelines.values().flat_map(Timeline::videos);
    for asset in videos.filter_map(|id| project.assets.get(&id)) {
        if asset.kind != AssetKind::Video {
            continue;
        }
        let path = asset.media_file().into_owned();
        if known.insert(path.clone()) {
            files.push((path, asset.id));
        }
    }
    files
}

/// M6.1720: what the moment of black and silence that a build makes of `timeline`, which has nothing on it (M6.1358:
/// 1.28 s of Dolby Digital at 128 kbit/s on each of its tracks, on one when it has none, over black), takes of the disc
/// besides its navigation files, bytes, at most: of a title with one track, measured, a DVD's 51.9 kB (NTSC) and 56.0 (PAL),
/// a Blu-ray Disc's in SD 36.2 kB, in HD 116 to 122 kB of MPEG-2's black (1080i) and 5.5 to 11.6 kB of H.264's; each other
/// track its 20,480 bytes of silence, multiplexed. They were counted as nothing: a DVD with four such timelines came out
/// 172 kB larger than its estimate, a Blu-ray Disc in SD 125 kB.
fn empty_title_bytes(project: &Project, timeline: &disccraft_project::Timeline) -> u64 {
    let settings = &project.settings;
    let first = match settings.kind {
        DiscKind::Dvd => 64 << 10,
        DiscKind::BluRay if settings.bd_video.is_sd() => 40 << 10,
        DiscKind::BluRay if settings.bd_codec.mpeg2(settings.bd_video) => 128 << 10,
        DiscKind::BluRay => 16 << 10,
    };
    let others = u64::try_from(timeline.audio.len().saturating_sub(1)).unwrap_or(u64::MAX);
    others.saturating_mul(24 << 10).saturating_add(first)
}

/// [`estimate`], once its files are read ([`files_to_read`]).
fn estimate_now(project: &Project) -> Result<Estimate, DvdError> {
    let _look = OneLook::new();
    let probe = |path: &Path| {
        probe_seconds(path)
            .map_err(|err| DvdError::Unsupported(format!("probe {}: {err}", path.display())))
    };
    // Counted as the build makes it: with the clips' own sound (M6.378). An empty timeline (M6.579: no video yet)
    // is left out (M6.1358: the build makes it a moment of black and silence, next to nothing: Encore CS6 counts 2 KB of
    // it). M6.1353: one of sound only plays its sound over black.
    let mut counted = with_clip_sounds(project);
    counted
        .timelines
        .retain(|_, timeline| !timeline.plays_nothing());
    let _same = ProjectLook::new(&counted);
    // M6.1616: and what its rates take off for a disc that came out too large.
    let watch = fit::Watch::new();
    let mut estimate = estimate_with_probe(&counted, &held_probe(&counted, &probe))?;
    // (M6.1694: the navigation of the empty timelines' titles too. M6.1720: and the moment each is built as.)
    if counted.timelines.len() < project.timelines.len() {
        let all = image_room::image_bytes(project, &held_probe(project, &probe));
        let moments = (project.timelines.values())
            .filter(|timeline| timeline.plays_nothing())
            .map(|timeline| empty_title_bytes(project, timeline))
            .fold(0, u64::saturating_add);
        estimate.estimated_bytes = (estimate.estimated_bytes)
            .saturating_sub(estimate.file_system_bytes)
            .saturating_add(all)
            .saturating_add(moments);
        estimate.file_system_bytes = all;
    }
    estimate.fitted_bytes = fit::Watch::taken_off();
    drop(watch);
    Ok(estimate)
}

/// The project as a build plays it (M6.378): a title of several clips (or with an empty stretch before a clip) and
/// no audio tracks gets an audio track of its clips' own sounds, each where its clip is on the timeline and cut as
/// its clip is, as the preview plays it. Clips without sound leave silence. A title of one clip keeps playing its
/// file's own sound as before (on an HD Blu-ray trimmed with it, M10.21); on a DVD or an SD Blu-ray a trimmed one
/// gets the track (M6.409: its video is cut out as a joined title's, which brings no sound of its own), and (M6.1613) so
/// does one with black after its video, joined with it ([`black_after_video`]). M6.1040: so does
/// one whose own sound is DTS, which goes on the disc as a track does, and (M6.1107) Dolby Digital that does. Titles whose
/// files cannot be read are left as they are.
///
/// M6.1726: with each of its files looked at once ([`OneLook`]): a file was asked about for each clip of it, and the Project
/// Preview asks for the project so at each join of a title's clips, on the window's thread (at a join of a title of 1,000
/// clips of one file, 63 to 198 ms before and 13 to 33 ms after, release builds; 0.6 to 1.0 s and 0.04 to 0.1 s on a busy
/// computer).
#[must_use]
pub fn with_clip_sounds(project: &Project) -> Project {
    let _look = OneLook::new();
    let mut out = project.clone();
    let rate = project.settings.frame_rate();
    for timeline in out.timelines.values_mut() {
        // (M6.1321: an HD title of an SD Blu-ray is an HD Blu-ray's.)
        let sd = !crate::encodes_title(project, timeline);
        let trimmed = timeline.video_trim(0) != disccraft_project::ClipTrim::default();
        let is_one_clip = timeline.more_video.is_empty() && !timeline.has_video_gaps();
        // M6.1613: and so does one with black after its video (M6.1605: kept after its clip; M6.1348: to the end of its
        // subtitles or after a chapter left past them), which the build puts behind the clip ([`with_black_after_video`]):
        // a title of clips joined too. It had no sound.
        let black = |timeline: &Timeline| black_after_video(project, timeline).is_some();
        if !timeline.audio.is_empty()
            || (is_one_clip
                && !(sd && (trimmed || black(timeline)))
                && !plays_its_dts(project, timeline.video)
                && !crate::ac3_track::plays_its_ac3(project, timeline.video))
        {
            continue;
        }
        let mut frames = 0_i64;
        let mut clips = Vec::new();
        let mut readable = true;
        for (index, video) in timeline.videos().into_iter().enumerate() {
            frames = frames.saturating_add(i64::from(timeline.video_gap(index)));
            let Some(probe) = asset_path(project, video)
                .ok()
                .and_then(|path| disccraft_transcode::probe_video(&path).ok())
            else {
                readable = false;
                break;
            };
            // (M6.1393: a movie whose last picture is held, as long as it is shown.)
            let seconds = held_seconds(project, video).unwrap_or(probe.seconds);
            // `as` saturates; a clip's length is far inside the range.
            let length = (seconds * rate.as_f64()).round() as i64;
            let trim = timeline.video_trim(index);
            let end = trim.end.map_or(length, |end| i64::from(end).min(length));
            let kept = end.saturating_sub(i64::from(trim.start)).max(0);
            if probe.has_audio
                && let (Ok(start), Ok(trim_end)) = (u32::try_from(frames), u32::try_from(end))
            {
                clips.push(disccraft_project::AudioClip {
                    asset: video,
                    start,
                    trim_start: trim.start,
                    trim_end: Some(trim_end),
                    end_gap: 0,
                });
            }
            frames = frames.saturating_add(kept);
        }
        if !readable {
            continue;
        }
        if let Some(first) = clips.first().copied() {
            timeline.audio.push(disccraft_project::AudioTrack {
                more: clips.get(1..).unwrap_or(&[]).to_vec(),
                asset: first.asset,
                stream: 0,
                language: String::new(),
                start: first.start,
                trim_start: first.trim_start,
                trim_end: first.trim_end,
                end_gap: 0,
            });
        }
    }
    out
}

/// Whether the own sound of the video `asset` is DTS that goes on the disc as it is. (A program stream's Dolby Digital is
/// taken before it.)
pub(crate) fn plays_its_dts(project: &Project, asset: AssetId) -> bool {
    asset_path(project, asset).is_ok_and(|path| {
        crate::dts_track::disc_dts(&path, 0).is_some() && container_ac3(project, &path).is_none()
    })
}

/// M6.1703: what the estimate counts of the SD titles of `project` (all of a DVD's) whose videos are converted at `budget`'s
/// rate: their streams, and what multiplexing adds to them.
fn sd_count(
    project: &Project,
    probe: &dyn Fn(&Path) -> Result<f64, DvdError>,
    scan: &Scan,
    budget: &Budget,
) -> (u64, u64) {
    let audio_bps = if scan.transcode_seconds > 0.0 {
        scan.audio_bits / scan.transcode_seconds
    } else {
        0.0
    };
    // (M6.1658: the slideshows as much as their pictures take. M6.1712: with what video at a constant rate makes more.)
    let transcode_bytes = ((scan.transcode_seconds * (f64::from(budget.video_bitrate) + audio_bps)
        + scan.constant_more(budget))
        / 8.0) as u64;
    let transcode_bytes =
        show_room::less_by(transcode_bytes, show_room::sd_shows_less(project, budget));
    let streams = (scan.passthrough_bits / 8).saturating_add(transcode_bytes);
    let seconds = sd_played_seconds(project, probe);
    let mux = match project.settings.kind {
        DiscKind::BluRay => {
            bd_mux_bytes(streams, seconds).saturating_add(sd_sounds_more(project, probe))
        }
        // M6.1037: with what the packs of a DVD's sound leave empty.
        DiscKind::Dvd => dvd_mux(
            streams,
            (scan.sound_bits, scan.empty_bits),
            (seconds, dvd_vobus(project, probe)),
            project.settings.standard,
        ),
    };
    (streams, mux)
}

/// M6.1694: what the transport streams of an SD Blu-ray's SD titles take besides what [`bd_mux_bytes`] counts: what their
/// sounds leave of their packets more than its tables count, and their clips' ends (the slideshows' too).
fn sd_sounds_more(project: &Project, probe: &dyn Fn(&Path) -> Result<f64, DvdError>) -> u64 {
    let timelines = project.timelines.values();
    let titles = timelines
        .filter(|timeline| !crate::hd_on_sd(project, timeline))
        .map(|timeline| {
            let seconds = timeline_play_seconds(project, timeline, probe).unwrap_or(0.0);
            hd_budget::sd_title_more(project, timeline, seconds)
        });
    let shows = u64::try_from(project.slideshows.len()).unwrap_or(u64::MAX);
    titles.fold(
        shows.saturating_mul(hd_budget::SD_CLIP_BYTES),
        u64::saturating_add,
    )
}

/// M6.1703: `budget`'s rate of the titles of a DVD, or of an SD Blu-ray without HD titles (M6.1321: those have a rate of
/// their own), or the highest below it at which the disc fits as the estimate counts it ([`sd_count`], with `extras` and the
/// file system and navigation files, M6.1694), never below [`LOWEST_FITTED`] (where even that is too much, the Project Check
/// says how much). The rate is fitted to 96 % of the disc with the 4 % left for what multiplexing adds ([`capacity_bits`]),
/// and more was added: of a DVD, at a low rate, its VOBUs of 0.4 s with what their last packs leave empty (four and a half
/// hours or more on a DVD-5 that changes as often as noise); of an SD Blu-ray, the packets of its sounds (ten hours of LPCM on
/// a BD-25, 900 MB) and its clips' ends. What fits keeps its rate, and the videos made at it.
fn within_estimate(
    project: &Project,
    probe: &dyn Fn(&Path) -> Result<f64, DvdError>,
    extras: Extras,
    (scan, budget): (&Scan, Budget),
) -> Result<u32, DvdError> {
    let hd_titles = project.settings.kind == DiscKind::BluRay
        && project
            .timelines
            .values()
            .any(|timeline| crate::hd_on_sd(project, timeline));
    if hd_titles || scan.transcode_seconds <= 0.0 {
        return Ok(budget.video_bitrate);
    }
    let capacity = project.settings.capacity.bytes();
    let others = [
        extras.menu_bytes,
        extras.subtitle_bytes,
        rom_bytes(project)?,
    ]
    .into_iter()
    .chain([extras.fit_bytes, image_room::image_bytes(project, probe)])
    .fold(0, u64::saturating_add);
    let disc = |rate: u32| {
        let at = Budget {
            video_bitrate: rate,
            ..budget
        };
        let (streams, mux) = sd_count(project, probe, scan, &at);
        streams.saturating_add(mux).saturating_add(others)
    };
    // What a bit a second of the video takes of the disc, bytes.
    let share = match project.settings.kind {
        DiscKind::Dvd => VIDEO_PACK_SHARE,
        DiscKind::BluRay => 8.0 / 184.0,
    };
    let per = scan.transcode_seconds / 8.0 * (1.0 + share);
    // (1 Mbit/s.)
    let lowest = LOWEST_FITTED as u32;
    let mut rate = budget.video_bitrate;
    let mut bytes = disc(rate);
    for _ in 0..FITTING_STEPS {
        if bytes <= capacity || rate <= lowest {
            break;
        }
        // `as` saturates; bits a second.
        let less = ((bytes.saturating_sub(capacity) as f64 / per).ceil() as u32).max(1);
        rate = rate.saturating_sub(less).max(lowest);
        bytes = disc(rate);
    }
    Ok(rate)
}

/// M6.1703: the most times [`within_estimate`] lowers the rate by what the disc is over (what the slideshows take does not go
/// with the rate alone: once is nearly always enough).
const FITTING_STEPS: usize = 8;

/// [`estimate`] with the media durations from `probe`.
fn estimate_with_probe(
    project: &Project,
    probe: &dyn Fn(&Path) -> Result<f64, DvdError>,
) -> Result<Estimate, DvdError> {
    let rom_bytes = rom_bytes(project)?;
    // M6.1694: with the file system and the navigation files.
    let file_system_bytes = image_room::image_bytes(project, probe);
    let hd = hd_budget::hd_budget_with_probe(project, probe)?;
    // A Blu-ray in HD encodes every title's video at the HD bitrate, whatever the sources are.
    if let Some(hd) = hd.as_ref().filter(|_| project.settings.bd_encodes_titles()) {
        // M6.1658: the slideshows as much as their pictures take (M6.1662: the packets of what they take more too).
        let less = show_room::hd_shows_less(project, hd);
        let packets = i64::try_from(hd_budget::packets_of(less.unsigned_abs())).unwrap_or(i64::MAX);
        // (M6.1694: and their transport streams' tables and pictures as they come out.)
        let shows_less = if less < 0 { -packets } else { packets }.saturating_sub(hd.titles_more());
        return Ok(Estimate {
            capacity_bytes: project.settings.capacity.bytes(),
            passthrough_bytes: (hd.passthrough_bits / 8.0) as u64,
            transcode_seconds: hd.video_seconds,
            video_bitrate: hd.target_kbps.saturating_mul(1000),
            estimated_bytes: show_room::less_by(hd.estimated_bytes(), shows_less)
                .saturating_add(rom_bytes)
                .saturating_add(file_system_bytes),
            menu_bytes: hd.extras.menu_bytes,
            subtitle_bytes: hd.extras.subtitle_bytes,
            mux_bytes: 0,
            rom_bytes,
            file_system_bytes,
            timelines: hd
                .timelines
                .iter()
                .map(|(id, seconds, other_bits, wrap)| {
                    let bytes = hd.timeline_bytes(*seconds, *other_bits, *wrap);
                    (*id, show_room::less_by(bytes, -hd.timeline_more(*id)))
                })
                .collect(),
            layers: None,
            fitted_bytes: 0,
            hd_on_sd_bitrate: 0,
        });
    }
    let scan = scan_project(project, probe)?;
    let budget = budget_with_probe(project, probe)?;
    let (streams, mux) = sd_count(project, probe, &scan, &budget);
    // M6.1321: and the HD titles of an SD Blu-ray, at their HD rate.
    let mut timelines = Vec::with_capacity(project.timelines.len());
    for timeline in project.timelines.values() {
        if let Some((hd, (_, seconds, other_bits, wrap))) = hd.as_ref().and_then(|hd| {
            let found = hd.timelines.iter().find(|(id, ..)| *id == timeline.id);
            found.map(|found| (hd, found))
        }) {
            let bytes = hd.timeline_bytes(*seconds, *other_bits, *wrap);
            timelines.push((
                timeline.id,
                show_room::less_by(bytes, -hd.timeline_more(timeline.id)),
            ));
            continue;
        }
        let mut one = Scan::default();
        scan_timeline(project, timeline, probe, &mut one)?;
        // (M6.1720: the video at a rate of its own at what the disc's sound leaves it.)
        one.own_at_most(budget.max_average);
        // (M6.1712: with what video at a constant rate makes more.)
        let transcoded = (one.transcode_seconds * f64::from(budget.video_bitrate)
            + one.constant_more(&budget)
            + one.audio_bits)
            / 8.0;
        let streams = (one.passthrough_bits / 8).saturating_add(transcoded as u64);
        // M6.498: with what multiplexing adds to them (as [`sd_count`] counts it).
        let seconds = timeline_play_seconds(project, timeline, probe).unwrap_or(0.0);
        let mux = match project.settings.kind {
            DiscKind::BluRay => bd_mux_bytes(streams, seconds)
                .saturating_add(hd_budget::sd_title_more(project, timeline, seconds)),
            DiscKind::Dvd => dvd_mux(
                streams,
                (one.sound_bits, one.empty_bits),
                (seconds, timeline_vobus(project, timeline, probe)),
                project.settings.standard,
            ),
        };
        timelines.push((timeline.id, streams.saturating_add(mux)));
    }
    let extras = Extras::of(project, probe);
    let hd_titles = hd.as_ref().map_or(0, |hd| {
        show_room::less_by(hd.titles_bytes(), -hd.titles_more())
    });
    let estimated_bytes = [
        mux,
        extras.menu_bytes,
        extras.subtitle_bytes,
        rom_bytes,
        hd_titles,
        file_system_bytes,
    ]
    .into_iter()
    .fold(streams, u64::saturating_add);
    // (M6.1694: the file system and the navigation files on layer 0, with the menus: they are at the disc's start, and each
    // title set's before it.)
    let layers = layer_estimate(
        (project, &budget, probe),
        &timelines,
        (
            extras.menu_bytes.saturating_add(file_system_bytes),
            estimated_bytes,
        ),
    );
    // M6.1712: and the titles of an SD Blu-ray in another format, at the rates they are encoded at.
    let ((hd_seconds, hd_bits), hd_kept) = hd.as_ref().map_or(((0.0, 0.0), 0), |hd| {
        // `as` saturates; bytes of a disc.
        (
            hd.encoded_seconds_and_bits(project),
            (hd.passthrough_bits / 8.0) as u64,
        )
    });
    let hd_on_sd_bitrate = hd
        .as_ref()
        .filter(|_| hd_seconds > 0.0)
        .map_or(0, |hd| hd.target_kbps.saturating_mul(1000));
    // (Their rate on the average, of the seconds of each: one rate where they have one. `as` saturates.)
    let hd_rate = (hd_bits / hd_seconds.max(f64::MIN_POSITIVE)).round() as u32;
    Ok(Estimate {
        capacity_bytes: project.settings.capacity.bytes(),
        passthrough_bytes: (scan.passthrough_bits / 8).saturating_add(hd_kept),
        transcode_seconds: scan.transcode_seconds + hd_seconds,
        video_bitrate: if scan.transcode_seconds > 0.0 || hd_on_sd_bitrate == 0 {
            budget.video_bitrate
        } else {
            hd_rate
        },
        hd_on_sd_bitrate,
        estimated_bytes,
        menu_bytes: extras.menu_bytes,
        subtitle_bytes: extras.subtitle_bytes,
        mux_bytes: mux,
        rom_bytes,
        file_system_bytes,
        timelines,
        layers,
        fitted_bytes: 0,
    })
}

/// How the estimate of a DVD9 with a manual layer break falls on its layers (M6.498; `None` otherwise, or when a
/// clip's length cannot be read): the menus, the titles before the break's timeline (they are laid out in timeline order)
/// and its timeline up to the break on layer 0, the rest on layer 1. Within the timeline its bytes are shared out by each
/// clip's video rate (its own, the first clip's, or the disc's) and its sound evenly; the encoder's own spread within
/// a clip is not known before it runs.
fn layer_estimate(
    (project, budget, probe): (&Project, &Budget, &dyn Fn(&Path) -> Result<f64, DvdError>),
    timelines: &[(TimelineId, u64)],
    (menus, total): (u64, u64),
) -> Option<LayerEstimate> {
    let point = project
        .settings
        .layer_break
        .filter(|_| project.settings.capacity == Capacity::Dvd9)?;
    let timeline = project.timelines.get(&point.timeline)?;
    let before: u64 = timelines
        .iter()
        .filter(|(id, _)| *id < point.timeline)
        .map(|(_, bytes)| *bytes)
        .sum();
    let whole = timelines.iter().find(|(id, _)| *id == point.timeline)?.1;
    let spans = clip_spans(project, timeline, probe)?;
    let length = spans.last().map_or(0.0, |span| span.1 + span.2);
    let at = point.time.0 as f64 / TICKS_PER_SECOND as f64;
    // The sound's rate is the same all along; the video's is each clip's.
    let sound = f64::from(AC3_STEREO_BITRATE) * timeline.audio.len().max(1) as f64;
    let rate = |video: AssetId| {
        f64::from(
            fixed_video_bitrate(project, video)
                .or_else(|| fixed_video_bitrate(project, timeline.video))
                .unwrap_or(budget.video_bitrate),
        )
    };
    let weight = |until: f64| -> f64 {
        let video: f64 = spans
            .iter()
            .map(|(video, start, seconds)| rate(*video) * (until - start).clamp(0.0, *seconds))
            .sum();
        video + sound * until.clamp(0.0, length)
    };
    let all = weight(length);
    if all <= 0.0 {
        return None;
    }
    // `as` saturates; bytes of a disc.
    let up_to = (whole as f64 * (weight(at) / all)) as u64;
    let layer0 = menus.saturating_add(before).saturating_add(up_to);
    Some(LayerEstimate {
        layer0_bytes: layer0,
        layer0_max: LAYER0_MAX_SECTORS * 2048,
        layer1_bytes: total.saturating_sub(layer0),
    })
}

/// Whether a build uses an asset as is, transcodes it, or already has its transcode in the cache.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TranscodeStatus {
    /// Not transcodable media (images, subtitles, other files).
    NotApplicable,
    /// Already DVD-compliant: used as is.
    Unneeded,
    /// The build will transcode it.
    Untranscoded,
    /// The transcode for the current settings is in the cache.
    Transcoded,
}

/// The transcode status of every asset in `project`. With `cache_dir` (the build's transcode cache), assets
/// whose transcode for the current bitrate budget is already cached are [`TranscodeStatus::Transcoded`].
#[must_use]
pub fn transcode_status(
    project: &Project,
    cache_dir: Option<&Path>,
) -> std::collections::BTreeMap<AssetId, TranscodeStatus> {
    let _look = OneLook::new();
    // M6.1717: what is found of the clips that play each file found once for all the assets (each went through all the
    // timelines: the status of 3,000 videos, each in a title of its own, took 166 s in a test build).
    let _same = ProjectLook::new(project);
    // The video cache key depends on the bitrate budget of the whole project; without it nothing is "cached".
    // (M6.1722: worked out when a status asks for it.)
    let rates = std::cell::OnceCell::new();
    let budget = || {
        rates
            .get_or_init(|| cache_dir.and_then(|_| budget(project).ok()))
            .as_ref()
    };
    project
        .assets
        .values()
        .map(|asset| {
            let media = asset.media_file();
            let path: &Path = &media;
            let status = match asset.kind {
                AssetKind::Video => {
                    let encoded = crate::encodes_asset(project, asset.id);
                    video_status(project, (path, encoded), cache_dir, &budget)
                }
                // 24-bit / 96 kHz PCM is a DVD's LPCM as it is.
                AssetKind::Audio
                    if wav_is_fine_lpcm(path, project.settings.kind).is_some()
                        || dvd_mp2(path, project).is_some() =>
                {
                    TranscodeStatus::Unneeded
                }
                AssetKind::Audio => match audio_status(project, path, cache_dir) {
                    // M6.1658: a sound that only slideshows play is made into each show's own.
                    TranscodeStatus::Untranscoded => {
                        shows_sound_status(project, asset.id, cache_dir, budget())
                            .unwrap_or(TranscodeStatus::Untranscoded)
                    }
                    status => status,
                },
                AssetKind::Image | AssetKind::Subtitle | AssetKind::Other => {
                    TranscodeStatus::NotApplicable
                }
            };
            (asset.id, status)
        })
        .collect()
}

/// M6.1478: what a DVD's build of `project` takes out into `cache_dir` of the videos that go on the disc as they are, bytes:
/// a program or transport stream's video and its sound, and an elementary stream whose first GOP is closed in a copy
/// ([`passthrough_video`]), each counted as large as its file (they come out a little smaller), but for those that are in
/// the cache already. Nothing for a Blu-ray. The room a build needs counted only the videos it converts: a DVD-9 of six
/// titles of program streams (8.2 GB) took 8.0 GB in the cache besides the disc's 8.5, and was told it needed 8.5.
#[must_use]
pub fn taken_out_bytes(project: &Project, cache_dir: &Path) -> u64 {
    if project.settings.kind != DiscKind::Dvd {
        return 0;
    }
    let _look = OneLook::new();
    let mut files = std::collections::BTreeSet::new();
    for timeline in project.timelines.values() {
        for asset in std::iter::once(&timeline.video).chain(&timeline.more_video) {
            let found = project.assets.get(asset);
            if let Some(asset) = found.filter(|asset| asset.kind == AssetKind::Video) {
                let media = asset.media_file();
                let path: &Path = &media;
                let _ = files.insert(path.to_path_buf());
            }
        }
    }
    let standard = project.settings.standard;
    files
        .iter()
        .filter(|path| passes_through(project, path) && !taken_out(path, standard, cache_dir))
        .map(|path| fs::metadata(path).map_or(0, |metadata| metadata.len()))
        .fold(0_u64, u64::saturating_add)
}

/// Whether what a DVD's build takes out of `path` into `cache_dir` is there, or it takes nothing out: the one video of a
/// title is taken out by its index when it can be ([`prepare_title_video`]), a clip of several as [`passthrough_video`]
/// takes it out (a program stream that fits a DVD by its packs, an elementary stream whose first GOP is closed in a copy).
/// Either one will do.
fn taken_out(path: &Path, standard: VideoStandard, cache_dir: &Path) -> bool {
    let by_index = container_video(path, standard).is_some();
    let program = is_program_stream_file(path);
    let closed = !program && crate::open_start::is_closed_for_disc(path);
    if !(by_index || program || closed) {
        return true;
    }
    let demuxed = || {
        demuxed_names(path, cache_dir)
            .is_ok_and(|(_, [video, _, marker])| marker.is_file() && video.is_file())
    };
    (by_index && crate::demux::video_in_cache(path, cache_dir))
        || (program && demuxed())
        || (closed && crate::open_start::closed_copy_in_cache(path, cache_dir))
}

/// Status of a video asset: passthrough, or the cached `<key>.m2v` with its `.ok` marker (M6.1713: of each conversion the
/// build makes of it, [`conversions_of`]). M6.1722: of one whose titles a Blu-ray encodes itself (`encoded`,
/// [`crate::encodes_asset`]), whether it goes on the disc as it is, else [`TranscodeStatus::Untranscoded`]: that build makes
/// no MPEG-2 of it, and what its cache has of the titles is looked for by the Blu-ray's own status
/// (`disccraft_build::transcode_states`). The key of its MPEG-2 was made all the same, of each video.
fn video_status<'a>(
    project: &Project,
    (path, encoded): (&Path, bool),
    cache_dir: Option<&Path>,
    budget: &dyn Fn() -> Option<&'a Budget>,
) -> TranscodeStatus {
    if passes_through(project, path) {
        return TranscodeStatus::Unneeded;
    }
    // On an HD Blu-ray, H.264 the disc carries goes on it as it is (unless a Blu-ray preset of its own transcodes
    // it all the same, M6.324), and MPEG-2 of its format without a GOP longer than a second (M6.1317).
    // (M6.1674: whether it is transcoded all the same only of one that fits: that its pictures change is looked for through
    // each of its key pictures.)
    let fits = crate::BdVideoFormat::of_path(project, path)
        .is_some_and(|format| fits_bd_title(project, path, format));
    if fits && !transcode_forced(project, path) {
        return TranscodeStatus::Unneeded;
    }
    if encoded {
        return TranscodeStatus::Untranscoded;
    }
    // M6.1713: every conversion the build makes of it, as each timeline converts it (a video in no title as before).
    let cached = cache_dir.zip(budget()).is_some_and(|(dir, budget)| {
        let made = conversions_of(project, path, budget);
        match made.is_empty() {
            true => cached_m2v(project, path, dir, budget).is_some(),
            false => made.iter().all(|made| cached(dir, &made.key, "m2v")),
        }
    });
    if cached {
        TranscodeStatus::Transcoded
    } else {
        TranscodeStatus::Untranscoded
    }
}

/// M6.1713: one conversion a DVD's build (or an SD Blu-ray's of its titles in MPEG-2) makes of a video ([`conversions_of`]).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Conversion {
    /// Its cache key ([`cache_key`]): its `<key>.m2v`.
    pub(crate) key: String,
    /// Its 16:9 (else 4:3), as its timeline's.
    pub(crate) wide: bool,
    /// The bit rate it is made at, bit/s.
    pub(crate) rate: u32,
}

/// M6.1713: the conversions a DVD's build (or an SD Blu-ray's of its titles in MPEG-2) makes of the video at `path` with the
/// rates of `budget`, each once, as each timeline that plays it converts it ([`prepare_title_video`]): at its 16:9 or 4:3,
/// and a clip of a timeline of several at its own transcode setting's rate, else the timeline's first video's
/// ([`joined_clips`]); of a DVD's timeline with parental chapters, also as it is converted with the videos in their place
/// ([`crate::parental::extended_timeline`]). None of a video that goes on the disc as it is. The transcode status, the
/// room a build asks for and Revert to Original took the first timeline's 16:9 or 4:3 alone, at the disc's rate: of a video
/// that two titles play at 4:3 and 16:9, it was "Transcoded" with the one conversion in the cache, and the room was asked
/// for one; of a clip of a timeline of several whose first video has a rate of its own, it stayed "Untranscoded" after the
/// build, and its room was asked for at each build.
pub(crate) fn conversions_of(project: &Project, path: &Path, budget: &Budget) -> Vec<Conversion> {
    let mut made = std::collections::BTreeSet::new();
    if passes_through(project, path) {
        return Vec::new();
    }
    let gop_starts = asset_gop_starts(project, path);
    let mut add = |timeline: &Timeline, budget: &Budget| {
        let wide = timeline.wide(&project.settings);
        if let Ok(key) = cache_key(project, path, budget, (wide, &gop_starts)) {
            let _ = made.insert(Conversion {
                key,
                wide,
                rate: budget.video_bitrate,
            });
        }
    };
    // M6.1717: of the timelines that play it, while the project is looked at as a whole (each asset's status went through
    // every timeline: 1,000 videos of a title each took 15 s of the 30 the status took, in a test build).
    let playing = crate::project_look::plays_of(project).map(|plays| plays.timelines(path));
    if playing.is_none() {
        crate::project_look::walked();
    }
    let timelines = project.timelines.values();
    for timeline in timelines.filter(|timeline| {
        playing
            .as_ref()
            .is_none_or(|playing| playing.contains(&timeline.id))
    }) {
        if crate::encodes_title(project, timeline) {
            continue;
        }
        conversions_in(project, timeline, (path, budget), &mut add);
        let Some(extended) = crate::parental::with_alternatives(project, timeline) else {
            continue;
        };
        // (Each alternative as a title of its own, then with the title's video, as the build makes them.)
        for parental in &timeline.parental_chapters {
            conversions_in(
                project,
                &alone_of(timeline, parental.alternative),
                (path, budget),
                &mut add,
            );
        }
        conversions_in(project, &extended, (path, budget), &mut add);
    }
    made.into_iter().collect()
}

/// `timeline` with `video` alone in it, as [`joined_clips`] converts a clip of several.
fn alone_of(timeline: &Timeline, video: AssetId) -> Timeline {
    let mut one = timeline.clone();
    one.video = video;
    one.more_video.clear();
    one.video_trims.clear();
    one.video_gaps.clear();
    one
}

/// [`conversions_of`] `path` that [`prepare_title_video`] makes of `timeline` with `budget` (`outer`), each given to `add`
/// with its timeline and rates.
fn conversions_in(
    project: &Project,
    timeline: &Timeline,
    (path, outer): (&Path, &Budget),
    add: &mut dyn FnMut(&Timeline, &Budget),
) {
    let budget = timeline_budget(project, timeline, outer);
    if is_joined(timeline) {
        for video in timeline.videos() {
            if asset_path(project, video).is_ok_and(|source| source.as_ref() == path) {
                conversions_in(project, &alone_of(timeline, video), (path, &budget), add);
            }
        }
    } else if asset_path(project, timeline.video).is_ok_and(|source| source.as_ref() == path) {
        add(timeline, &budget);
    }
}

/// The cached `<key>.m2v` of video file `path` in `dir`, when its transcode for the project as it is now (`budget`)
/// is there with its `.ok` marker.
fn cached_m2v(project: &Project, path: &Path, dir: &Path, budget: &Budget) -> Option<PathBuf> {
    let gop_starts = asset_gop_starts(project, path);
    let key = cache_key(
        project,
        path,
        budget,
        (asset_wide(project, path), &gop_starts),
    )
    .ok()?;
    cached(dir, &key, "m2v").then(|| dir.join(format!("{key}.m2v")))
}

/// M6.572: the disc's SD video of clip `clip` of timeline `timeline` (the whole of its file, from its start, as the disc
/// encodes it) in the build's transcode cache `cache_dir`, for the Project Preview to show the disc's picture: `None` when
/// it is not transcoded yet, or goes on the disc as it is (then its own file is the disc's picture).
/// M6.1716: the conversion that the build makes of it for that title ([`prepare_title_video`]): at the timeline's 16:9 or
/// 4:3, and a clip of a timeline of several at the rate of its own transcode setting, else of the timeline's first video's
/// ([`joined_clips`]). It was the one of the first timeline's 16:9 or 4:3 at the disc's rate: a 16:9 title of a video that
/// a 4:3 title plays too showed the 4:3 conversion, and a clip converted at its timeline's rate showed the footage, or the
/// conversion another title plays.
#[must_use]
pub fn transcoded_video(
    project: &Project,
    cache_dir: &Path,
    (timeline, clip): (TimelineId, usize),
) -> Option<PathBuf> {
    let timeline = project.timeline(timeline)?;
    let asset = *timeline.videos().get(clip)?;
    let media = project.assets.get(&asset)?.media_file();
    let path: &Path = &media;
    if passes_through(project, path) {
        return None;
    }
    let budget = budget(project).ok()?;
    let rates = timeline_budget(project, timeline, &budget);
    let rates = match is_joined(timeline) {
        true => timeline_budget(project, &alone_of(timeline, asset), &rates),
        false => rates,
    };
    let gop_starts = asset_gop_starts(project, path);
    let wide = timeline.wide(&project.settings);
    let key = cache_key(project, path, &rates, (wide, &gop_starts)).ok()?;
    cached(cache_dir, &key, "m2v").then(|| cache_dir.join(format!("{key}.m2v")))
}

/// The video assets the build would convert whose pictures are known not to decode (a codec form the decoder does
/// not read, such as interlaced H.264): the build would stop at them. Each as its asset id and name. Only what is
/// known without a wait is told (`disccraft_transcode::picture_decodes`).
#[must_use]
pub fn undecodable_videos(project: &Project) -> Vec<(AssetId, String)> {
    let mut found = Vec::new();
    for asset in project.assets.values() {
        if asset.kind != AssetKind::Video
            || !project
                .timelines
                .values()
                .any(|timeline| timeline.videos().contains(&asset.id))
        {
            continue;
        }
        let media = asset.media_file();
        let path: &Path = &media;
        if video_status(project, (path, false), None, &|| None) == TranscodeStatus::Untranscoded
            && disccraft_transcode::picture_decodes(path) == Some(false)
        {
            found.push((asset.id, asset.name.clone()));
        }
    }
    found
}

/// Encore's Revert to Original: removes what the cache in `cache_dir` holds of `asset`'s transcodes for a DVD (its
/// MPEG-2 video for the project's bitrates and its scan, its converted sound and what was made from them), so the next build
/// (or Transcode Now) makes them again. Returns how many files went.
///
/// # Errors
///
/// When the cache folder cannot be read.
pub fn revert_transcodes(
    project: &Project,
    cache_dir: &Path,
    asset: AssetId,
) -> Result<usize, DvdError> {
    revert_transcodes_of(project, cache_dir, &[asset])
}

/// M6.1722: [`revert_transcodes`] of each of `assets`, with the project's rates worked out once (Encore's Revert to Original
/// of the assets chosen): each went through the whole project for them.
///
/// # Errors
///
/// When an asset does not exist or the cache folder cannot be read.
pub fn revert_transcodes_of(
    project: &Project,
    cache_dir: &Path,
    assets: &[AssetId],
) -> Result<usize, DvdError> {
    let mut all = Vec::new();
    for asset in assets {
        let Some(found) = project.assets.get(asset) else {
            return Err(DvdError::Invalid("asset does not exist".to_string()));
        };
        all.push(found);
    }
    if !cache_dir.is_dir() {
        return Ok(0);
    }
    let _look = OneLook::new();
    let _same = ProjectLook::new(project);
    let rates = std::cell::OnceCell::new();
    // The names of its cache files start with its keys: the sound's, and the video's for the project's budget.
    let mut keys = Vec::new();
    for found in all {
        let media = found.media_file();
        let path: &Path = &media;
        if let Ok(key) = audio_cache_key(path) {
            keys.push(key);
        }
        if found.kind != AssetKind::Video {
            continue;
        }
        if let Some(budget) = rates.get_or_init(|| budget(project).ok()).as_ref() {
            video_keys(project, path, budget, &mut keys);
        }
    }
    let mut removed = 0usize;
    let entries = fs::read_dir(cache_dir).map_err(|err| crate::io_error(cache_dir, err))?;
    for entry in entries.filter_map(Result::ok) {
        let name = entry.file_name().to_string_lossy().into_owned();
        // M6.725: also the sound of a Blu-ray title's video made apart from its picture (`{key}-soundtrack…`), so a
        // 5.1 source's soundtrack converted to stereo before is made again, in 5.1.
        let ours = keys.iter().any(|key| {
            name.strip_prefix(key.as_str())
                .is_some_and(|rest| rest.starts_with('.') || rest.starts_with("-soundtrack."))
        });
        if ours && entry.path().is_file() && fs::remove_file(entry.path()).is_ok() {
            removed += 1;
        }
    }
    Ok(removed)
}

/// The keys of what [`revert_transcodes`] takes out of the cache of the video at `path`, at the rates of `budget`: its
/// conversion and its scan, each title's.
fn video_keys(project: &Project, path: &Path, budget: &Budget, keys: &mut Vec<String>) {
    let gop_starts = asset_gop_starts(project, path);
    let wide = asset_wide(project, path);
    if let Ok(key) = cache_key(project, path, budget, (wide, &gop_starts)) {
        keys.push(key);
    }
    // M6.1713: and each conversion the build makes of it (another title's 16:9 or 4:3, a clip's at its timeline's
    // rate): those of the first timeline alone went, and the others' stayed.
    let made = conversions_of(project, path, budget);
    let mut wides = vec![wide];
    for made in made {
        wides.push(made.wide);
        keys.push(made.key);
    }
    wides.sort_unstable();
    wides.dedup();
    // M6.756: and one-pass VBR's scan of it (made again with the transcode).
    for wide in wides {
        if let Ok(key) = scan_key(project, path, (wide, &gop_starts)) {
            keys.push(key);
        }
    }
}

/// Status of an audio asset: AC-3 and DTS (M6.1107: inside an MKV, an MP4 or a WAV too) and WAV are used as is, anything else
/// is converted to LPCM.
fn audio_status(project: &Project, path: &Path, cache_dir: Option<&Path>) -> TranscodeStatus {
    let is_made = audio_kind(path, project.settings.kind) == AudioKind::Transcode
        && container_ac3(project, path).is_none()
        && crate::ac3_track::disc_ac3(path, 0, project.settings.kind).is_none()
        && crate::dts_track::disc_dts(path, 0).is_none();
    if !is_made {
        return TranscodeStatus::Unneeded;
    }
    let cached = cache_dir
        .and_then(|dir| {
            let key = audio_cache_key(path).ok()?;
            Some(cached(dir, &key, "wav"))
        })
        .unwrap_or(false);
    if cached {
        TranscodeStatus::Transcoded
    } else {
        TranscodeStatus::Untranscoded
    }
}

/// M6.1658: the status of the sound `asset` that slideshows play and nothing else does (no timeline or menu): each show
/// makes its sound of it into a file of its own ([`prepare_slideshow`], and [`prepare_slideshow_without_video`] for a
/// Blu-ray whose titles it encodes), not the conversion of the asset that [`audio_status`] looks for: once the disc was
/// built, it said that the sound was not converted. Converted when every show that plays it has its sound in `cache_dir`
/// (at `budget`'s rates, of which a DVD's show is kept together with its pictures). `None` when something else plays it,
/// or no show does.
fn shows_sound_status(
    project: &Project,
    asset: AssetId,
    cache_dir: Option<&Path>,
    budget: Option<&Budget>,
) -> Option<TranscodeStatus> {
    let shows: Vec<&Slideshow> = project
        .slideshows
        .values()
        .filter(|show| show.audio_list().contains(&asset))
        .collect();
    let elsewhere = project.timelines.values().any(|timeline| {
        timeline.videos().contains(&asset)
            || timeline
                .audio
                .iter()
                .any(|track| track.assets().any(|played| played == asset))
    }) || project.menus.values().any(|menu| menu.audio == Some(asset));
    if shows.is_empty() || elsewhere {
        return None;
    }
    let made = |show: &Slideshow| {
        let Some(dir) = cache_dir else {
            return false;
        };
        if project.settings.kind == DiscKind::BluRay && project.settings.bd_encodes_titles() {
            return slideshow_sound_key(project, show)
                .is_ok_and(|seed| slideshow_sound_file(dir, seed).is_file());
        }
        budget
            .and_then(|budget| slideshow_cache_key(project, show, budget).ok())
            .is_some_and(|key| {
                let [_, sound, whole] = slideshow_files(dir, &key);
                sound.is_file() && whole.is_file()
            })
    };
    Some(if shows.iter().all(|show| made(show)) {
        TranscodeStatus::Transcoded
    } else {
        TranscodeStatus::Untranscoded
    })
}

/// Whether the cache holds a finished `<key>.<extension>` (written with its `<key>.ok` marker; M6.963: a picture also
/// with one of its own).
fn cached(dir: &Path, key: &str, extension: &str) -> bool {
    let is_finished = dir.join(format!("{key}.ok")).is_file()
        || (extension == "m2v" && dir.join(picture_marker(key)).is_file());
    is_finished && dir.join(format!("{key}.{extension}")).is_file()
}

#[cfg(test)]
mod clip_tests {
    use super::{Count, write_clip};
    use disccraft_project::ClipTrim;

    /// A clip whose end is trimmed stops before the sequence header that leads the cut-off GOP: left at the very
    /// end of a title, that header had nothing after it and the stream no longer parsed.
    #[test]
    fn a_trimmed_end_leaves_no_header_behind() -> Result<(), Box<dyn std::error::Error>> {
        let sequence = [0, 0, 1, 0xB3, 9, 9, 0, 0, 1, 0xB5, 8, 8];
        let group = [0, 0, 1, 0xB8, 0, 0, 0, 0x40];
        let picture = [0, 0, 1, 0x00, 7, 7, 0, 0, 1, 0x01, 6, 6];
        let mut stream = Vec::new();
        for _ in 0..3 {
            stream.extend_from_slice(&sequence);
            stream.extend_from_slice(&group);
            stream.extend_from_slice(&picture);
        }
        stream.extend_from_slice(&[0, 0, 1, 0xB7]);
        let path =
            std::env::temp_dir().join(format!("disccraft-clip-trim-{}.m2v", std::process::id()));
        std::fs::write(&path, &stream)?;
        let run = |trim: ClipTrim, is_last: bool| -> Result<Vec<u8>, Box<dyn std::error::Error>> {
            let mut out = Vec::new();
            write_clip(&path, (trim, Count::Frames), is_last, &mut out)?;
            Ok(out)
        };
        let one: Vec<u8> = [&sequence[..], &group[..], &picture[..]].concat();
        let result = (|| -> Result<(), Box<dyn std::error::Error>> {
            // The first GOP only.
            let trim = ClipTrim {
                start: 0,
                end: Some(1),
            };
            assert_eq!(run(trim, true)?, one);
            assert_eq!(run(trim, false)?, one);
            // The middle GOP: the file's headers, then the GOP (closed, so no broken link).
            let trim = ClipTrim {
                start: 1,
                end: Some(2),
            };
            assert_eq!(run(trim, true)?, one);
            // From the last GOP to the end: the end code stays on the last clip only.
            let trim = ClipTrim {
                start: 2,
                end: None,
            };
            let mut ended = one.clone();
            ended.extend_from_slice(&[0, 0, 1, 0xB7]);
            assert_eq!(run(trim, true)?, ended);
            assert_eq!(run(trim, false)?, one);
            Ok(())
        })();
        let _ = std::fs::remove_file(&path);
        result
    }
}

/// M6.725: sound of five to eight channels is converted to 5.1 and made Dolby Digital 3/2 + LFE at 448 kbit/s, and
/// counted so.
#[cfg(test)]
mod five_one {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )]

    use super::{
        AC3_FIVE_ONE_BITRATE, AC3_STEREO_BITRATE, LPCM_STEREO_BITRATE, MAX_MUX_VIDEO_BITRATE,
        PlacedSound, ac3_soundtrack, budget_with_probe, joined_wav, revert_transcodes, title_sound,
        transcode_audio_to_cache,
    };
    use disccraft_project::{AudioTrack, Project, TimelineId, TranscodeAudio};
    use disccraft_test_support::TempDir;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    /// M6.852: "Fit Slideshow to Audio Duration" with files of sound alone: the slides last as long as the sounds
    /// together, and the show's key is made. M6.1047: each for the same time, whatever its own length is (they had been
    /// stretched in proportion), and such a show has another key than before; one of equal lengths keeps its.
    #[test]
    fn a_slideshow_fits_its_sounds() {
        let dir = disccraft_test_support::TempDir::new("fit-show").unwrap();
        let mut project = disccraft_project::Project::default();
        let picture = dir.join("slide.png");
        std::fs::write(&picture, b"").unwrap();
        let picture = project.add_asset(&picture).unwrap();
        let show = project.add_slideshow(None).unwrap();
        for seconds in [2, 4] {
            let length = disccraft_project::Tick(seconds * super::TICKS_PER_SECOND);
            project.add_slide(show, picture, length).unwrap();
        }
        for (name, frames) in [("one.wav", 48_000), ("two.wav", 96_000)] {
            let sound = dir.join(name);
            std::fs::write(&sound, wav(2, 48_000, frames, |_, _| 0)).unwrap();
            let sound = project.add_asset(&sound).unwrap();
            project.add_slideshow_audio(show, sound).unwrap();
        }
        project.slideshow_mut(show).unwrap().fit_to_audio = true;
        let show = project.slideshow(show).unwrap();
        let lengths: Vec<i64> = super::effective_slide_durations(&project, show)
            .unwrap()
            .iter()
            .map(|length| length.0)
            .collect();
        let half = super::TICKS_PER_SECOND * 3 / 2;
        assert_eq!(lengths, [half, half]);
        assert!(super::slideshow_seed(&project, show, 0).is_ok());
        // M6.874: and the disc's room is counted with those lengths; with the slides' own without the sound file.
        let seconds = |project: &disccraft_project::Project| {
            let show = project.slideshows.values().next().unwrap();
            super::slideshow_seconds(project, show).unwrap()
        };
        assert!((seconds(&project) - 3.0).abs() < 0.01);
        std::fs::remove_file(dir.join("two.wav")).unwrap();
        assert!((seconds(&project) - 6.0).abs() < 0.01);
    }

    /// M6.1430: sound longer than the slides (each 2 s) makes the show go on in black to its last whole frame; not when it is
    /// less than a frame longer, the slides are fitted to it, or the last slide waits for the viewer. The show's key says so, and one
    /// without black keeps its key.
    #[test]
    fn a_slideshow_lasts_as_long_as_its_sound() {
        let dir = disccraft_test_support::TempDir::new("show-black").unwrap();
        let mut project = disccraft_project::Project::default();
        let picture = dir.join("slide.png");
        std::fs::write(&picture, b"").unwrap();
        let picture = project.add_asset(&picture).unwrap();
        let id = project.add_slideshow(None).unwrap();
        for _ in 0..2 {
            let length = disccraft_project::Tick(2 * super::TICKS_PER_SECOND);
            project.add_slide(id, picture, length).unwrap();
        }
        // 20.02 s of sound: 600 frames of 29.97; the slides are 120.
        let sound = dir.join("sound.wav");
        std::fs::write(&sound, wav(2, 8_000, 160_160, |_, _| 0)).unwrap();
        let sound = project.add_asset(&sound).unwrap();
        project.add_slideshow_audio(id, sound).unwrap();
        let frame = 1001.0 / 30_000.0;
        let seconds = |project: &disccraft_project::Project| {
            super::slideshow_seconds(project, project.slideshow(id).unwrap()).unwrap()
        };
        let inputs = |project: &disccraft_project::Project| {
            let show = project.slideshow(id).unwrap();
            super::slideshow_inputs(project, show).unwrap().len()
        };
        let key = |project: &disccraft_project::Project| {
            super::slideshow_seed(project, project.slideshow(id).unwrap(), 0).unwrap()
        };
        assert!((seconds(&project) - 600.0 * frame).abs() < 1e-6);
        assert_eq!(inputs(&project), 3);
        let lengths = super::effective_slide_durations(&project, project.slideshow(id).unwrap());
        assert_eq!(lengths.unwrap().len(), 2);
        let show = project.slideshow(id).unwrap();
        let black = |sound| super::show_black(&project, show, sound).0;
        assert_eq!(black(None), 0);
        assert_eq!(black(Some(3.0)), 0);
        assert_eq!(black(Some(4.02)), 0);
        assert!(black(Some(4.05)) > 0);
        assert_eq!(black(Some(f64::INFINITY)), 0);
        let with = key(&project);
        // (Encore's sound that starts over plays the show on to the end of its first time.)
        for (change, slides) in [("loop", 3), ("fit", 2), ("held", 2)] {
            let mut other = project.clone();
            let show = other.slideshow_mut(id).unwrap();
            match change {
                "loop" => show.loop_audio = true,
                "fit" => show.fit_to_audio = true,
                _ => show.slides[1].manual_advance = true,
            }
            assert_eq!(inputs(&other), slides, "{change}");
            assert_ne!(key(&other), with, "{change}");
        }
    }

    /// A RIFF WAVE file of 16-bit PCM: `frames` sample frames of `channels` channels at `rate`, sample `(frame,
    /// channel)` from `sample`.
    fn wav(channels: u16, rate: u32, frames: u32, sample: impl Fn(u32, u16) -> i16) -> Vec<u8> {
        let block = u32::from(channels) * 2;
        let mut out = b"RIFF".to_vec();
        out.extend_from_slice(&(36 + frames * block).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&channels.to_le_bytes());
        out.extend_from_slice(&rate.to_le_bytes());
        out.extend_from_slice(&(rate * block).to_le_bytes());
        out.extend_from_slice(&(block as u16).to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&(frames * block).to_le_bytes());
        for frame in 0..frames {
            for channel in 0..channels {
                out.extend_from_slice(&sample(frame, channel).to_le_bytes());
            }
        }
        out
    }

    /// A project of one timeline of a (fake) video, and the timeline.
    fn project(dir: &Path) -> (Project, TimelineId) {
        let video = dir.join("video.mp4");
        std::fs::write(&video, b"video").unwrap();
        let mut project = Project::default();
        let asset = project.add_asset(&video).unwrap();
        let timeline = project.add_timeline(asset, None).unwrap();
        (project, timeline)
    }

    fn rate(project: &Project, timeline: TimelineId) -> u32 {
        title_sound(project, project.timeline(timeline).unwrap(), 60.0)
            .unwrap()
            .playing
    }

    /// A converted sound of 5.1 counts at 448 kbit/s (it counted at 192), as LPCM at six channels' 4.608 Mbit/s
    /// when its asset asks for PCM (it counted as stereo's 1.536), and so does a 5.1 WAV used as it is; stereo stays
    /// at 192. The disc's budget leaves the 5.1 its room beside the video.
    #[test]
    fn a_five_one_conversion_is_counted_at_448_kbits() {
        let dir = TempDir::new("five-one-budget").unwrap();
        let (mut project, timeline) = project(&dir);
        let silent = |_, _| 0;
        // 44.1 kHz: converted. 48 kHz: a WAV a DVD carries as it is.
        let six = dir.join("six.wav");
        std::fs::write(&six, wav(6, 44_100, 4_410, silent)).unwrap();
        let stereo = dir.join("stereo.wav");
        std::fs::write(&stereo, wav(2, 44_100, 4_410, silent)).unwrap();
        let six_lpcm = dir.join("six48.wav");
        std::fs::write(&six_lpcm, wav(6, 48_000, 4_800, silent)).unwrap();
        let six_asset = project.add_asset(&six).unwrap();
        let stereo_asset = project.add_asset(&stereo).unwrap();
        let lpcm_asset = project.add_asset(&six_lpcm).unwrap();
        let set = |project: &mut Project, track: AudioTrack| {
            project.timeline_mut(timeline).unwrap().audio = vec![track];
        };

        set(&mut project, AudioTrack::of(six_asset));
        assert_eq!(rate(&project, timeline), AC3_FIVE_ONE_BITRATE);
        let budget = budget_with_probe(&project, &|_| Ok(60.0)).unwrap();
        assert_eq!(budget.audio_bitrate, AC3_FIVE_ONE_BITRATE);
        assert_eq!(
            budget.max_bitrate,
            MAX_MUX_VIDEO_BITRATE - AC3_FIVE_ONE_BITRATE
        );
        // Moved along its track: converted all the same.
        let mut moved = AudioTrack::of(six_asset);
        moved.start = 30;
        set(&mut project, moved);
        assert_eq!(rate(&project, timeline), AC3_FIVE_ONE_BITRATE);
        // PCM asked for: six channels of LPCM.
        set(&mut project, AudioTrack::of(six_asset));
        project.assets.get_mut(&six_asset).unwrap().transcode_audio = TranscodeAudio::Pcm;
        assert_eq!(rate(&project, timeline), 3 * LPCM_STEREO_BITRATE);

        set(&mut project, AudioTrack::of(stereo_asset));
        assert_eq!(rate(&project, timeline), AC3_STEREO_BITRATE);
        set(&mut project, AudioTrack::of(lpcm_asset));
        assert_eq!(rate(&project, timeline), 3 * LPCM_STEREO_BITRATE);
    }

    /// A stereo clip joined with 5.1 ones is put on the front left and right (the joining refused clips of other
    /// forms); clips of other counts are still refused.
    #[test]
    fn stereo_and_five_one_clips_join_as_five_one() {
        let dir = TempDir::new("five-one-join").unwrap();
        let stereo = dir.join("a.wav");
        std::fs::write(
            &stereo,
            wav(2, 48_000, 4, |frame, channel| {
                (frame as i16 + 1) * if channel == 0 { 1 } else { -1 }
            }),
        )
        .unwrap();
        let six = dir.join("b.wav");
        std::fs::write(
            &six,
            wav(6, 48_000, 6, |frame, channel| {
                100 * (frame as i16 + 1) + channel as i16
            }),
        )
        .unwrap();
        let joined = joined_wav(
            &[PlacedSound::whole(&stereo, 0), PlacedSound::whole(&six, 0)],
            &dir,
            "joined",
        )
        .unwrap();
        let bytes = std::fs::read(&joined).unwrap();
        assert_eq!(&bytes[22..24], &6u16.to_le_bytes());
        assert_eq!(&bytes[32..34], &12u16.to_le_bytes());
        assert_eq!(&bytes[40..44], &72u32.to_le_bytes());
        let samples: Vec<i16> = bytes[44..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| i16::from_le_bytes(*pair))
            .collect();
        let mut want = Vec::new();
        for frame in 0..4i16 {
            want.extend([frame + 1, -(frame + 1), 0, 0, 0, 0]);
        }
        for frame in 4..6i16 {
            want.extend((0..6).map(|channel| 100 * (frame + 1) + channel));
        }
        assert_eq!(samples, want);
        let mono = dir.join("c.wav");
        std::fs::write(&mono, wav(1, 48_000, 4, |_, _| 1)).unwrap();
        let refused = [PlacedSound::whole(&mono, 0), PlacedSound::whole(&six, 0)];
        assert!(joined_wav(&refused, &dir, "refused").is_err());
    }

    /// M6.1626: clips placed by where they start make the same file, byte for byte, as when each was first written with its
    /// silence in front and those were laid over one another: with a gap, one end to end, one that starts before the
    /// last has ended, one wholly under it, an empty one, and stereo ones among 5.1.
    #[test]
    fn clips_placed_by_their_start_join_as_with_their_silence_written() {
        let dir = TempDir::new("placed-join").unwrap();
        let sound = |name: &str, channels, frames, salt: i16| {
            let path = dir.join(name);
            let samples = wav(channels, 48_000, frames, |frame, channel| {
                (frame as i16) * 7 + channel as i16 + salt
            });
            std::fs::write(&path, samples).unwrap();
            path
        };
        let stereo = sound("a.wav", 2, 500, 1);
        let short = sound("b.wav", 2, 40, 5_000);
        let none = sound("c.wav", 2, 0, 0);
        let six = sound("d.wav", 6, 300, 9_000);
        let cases: [(&str, Vec<(&std::path::PathBuf, u64)>); 3] = [
            ("one", vec![(&stereo, 0)]),
            (
                "stereo",
                vec![
                    (&short, 77),
                    (&stereo, 1_000),
                    (&short, 1_500),
                    (&stereo, 1_520),
                    (&short, 1_600),
                    (&none, 2_345),
                    (&short, 70_000),
                    (&none, 70_100),
                ],
            ),
            ("wide", vec![(&stereo, 10), (&six, 400), (&short, 90_000)]),
        ];
        for (name, clips) in cases {
            let placed: Vec<_> = clips
                .iter()
                .map(|(path, starts)| PlacedSound::whole(path, *starts))
                .collect();
            let written: Vec<_> = placed
                .iter()
                .enumerate()
                .map(|(index, placed)| {
                    let key = format!("{name}{index}");
                    let delayed = super::delayed_wav(&placed.wav, &dir, &key, placed.starts);
                    PlacedSound::whole(&delayed.unwrap(), 0)
                })
                .collect();
            let placed = joined_wav(&placed, &dir, &format!("{name}-placed")).unwrap();
            let written = joined_wav(&written, &dir, &format!("{name}-written")).unwrap();
            assert!(
                std::fs::read(&placed).unwrap() == std::fs::read(&written).unwrap(),
                "{name}"
            );
        }
    }

    /// M6.1642: the parts of their files that clips play, read where they are in them, make the same file, byte for
    /// byte, as when each part was first cut out as a file of its own ([`super::trimmed_wav`]) and those were joined:
    /// parts from the start, to the end, inside, past the file's end, empty, after their own end, clips that overlap,
    /// and a trimmed stereo clip among 5.1 ones.
    #[test]
    fn parts_read_where_they_are_join_as_when_cut_out_first() {
        let dir = TempDir::new("parts-join").unwrap();
        let sound = |name: &str, channels, frames, salt: i16| {
            let path = dir.join(name);
            let samples = wav(channels, 48_000, frames, |frame, channel| {
                ((frame % 2000) as i16) * 7 + channel as i16 + salt
            });
            std::fs::write(&path, samples).unwrap();
            path
        };
        let stereo = sound("a.wav", 2, 48_000, 1);
        let six = sound("b.wav", 6, 24_000, 9_000);
        type Part = Option<(f64, Option<f64>)>;
        let cases: [(&str, Vec<(&std::path::PathBuf, u64, Part)>); 2] = [
            (
                "stereo",
                vec![
                    (&stereo, 0, Some((0.0, Some(0.25)))),
                    (&stereo, 12_000, Some((0.5, None))),
                    (&stereo, 40_000, Some((0.1001, Some(0.2002)))),
                    (&stereo, 44_000, Some((0.3, Some(5.0)))),
                    (&stereo, 70_000, Some((0.4, Some(0.4)))),
                    (&stereo, 70_500, Some((0.9, Some(0.2)))),
                    (&stereo, 71_000, Some((2.0, None))),
                    (&stereo, 72_000, None),
                    (&stereo, 90_000, Some((-1.0, Some(0.5)))),
                ],
            ),
            (
                "wide",
                vec![
                    (&six, 0, Some((0.1, Some(0.3)))),
                    (&stereo, 9_000, Some((0.25, Some(0.75)))),
                    (&six, 30_000, None),
                ],
            ),
        ];
        for (name, clips) in cases {
            let placed: Vec<_> = clips
                .iter()
                .map(|(path, starts, part)| PlacedSound {
                    wav: (*path).clone(),
                    starts: *starts,
                    part: *part,
                })
                .collect();
            let cut: Vec<_> = clips
                .iter()
                .enumerate()
                .map(|(index, (path, starts, part))| match part {
                    Some((from, to)) => {
                        let key = format!("{name}{index}");
                        let cut = super::trimmed_wav(path, &dir, &key, *from, *to).unwrap();
                        PlacedSound::whole(&cut, *starts)
                    }
                    None => PlacedSound::whole(path, *starts),
                })
                .collect();
            let placed = joined_wav(&placed, &dir, &format!("{name}-placed")).unwrap();
            let cut = joined_wav(&cut, &dir, &format!("{name}-cut")).unwrap();
            let (placed, cut) = (
                std::fs::read(&placed).unwrap(),
                std::fs::read(&cut).unwrap(),
            );
            assert!(placed.len() > 44, "{name}");
            assert!(placed == cut, "{name}");
        }
    }

    /// M6.1639: a part of a file moved along its track is written once, read from where it is in the file: the same bytes,
    /// under the same name, as the part cut out first ([`super::trimmed_wav`]) with its silence put in front of it
    /// ([`super::delayed_wav`]), as it was made; and nothing else is written. Parts from the start, to the end, past the
    /// end, empty, of 5.1.
    #[test]
    fn a_part_moved_is_written_once_as_when_cut_out_first() {
        let dir = TempDir::new("part-moved").unwrap();
        let (once, twice) = (dir.join("once"), dir.join("twice"));
        for folder in [&once, &twice] {
            std::fs::create_dir_all(folder).unwrap();
        }
        let sound = |name: &str, channels| {
            let path = dir.join(name);
            let samples = wav(channels, 48_000, 48_000, |frame, channel| {
                ((frame % 3000) as i16) * 5 + channel as i16
            });
            std::fs::write(&path, samples).unwrap();
            path
        };
        let (stereo, six) = (sound("a.wav", 2), sound("b.wav", 6));
        for (index, (path, part, samples)) in [
            (&stereo, (0.0, Some(0.25)), 12_000),
            (&stereo, (0.5, None), 1),
            (&stereo, (0.1001, Some(5.0)), 48_048),
            (&stereo, (0.9, Some(0.2)), 100),
            (&six, (0.25, Some(0.75)), 30_000),
        ]
        .into_iter()
        .enumerate()
        {
            let key = format!("k{index}");
            let made = super::delayed_part_wav(path, &once, &key, part, samples).unwrap();
            let cut = super::trimmed_wav(path, &twice, &key, part.0, part.1).unwrap();
            let before = super::delayed_wav(&cut, &twice, &key, samples).unwrap();
            assert_eq!(made.file_name(), before.file_name(), "{index}");
            let (made, before) = (
                std::fs::read(&made).unwrap(),
                std::fs::read(&before).unwrap(),
            );
            assert!(made.len() > 44, "{index}");
            assert!(made == before, "{index}");
        }
        let written: Vec<_> = std::fs::read_dir(&once)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(written.len(), 5, "{written:?}");
        assert!(
            written.iter().all(|name| name.contains(".delay")),
            "{written:?}"
        );
    }

    /// M6.1642: a join stops when the build is asked to (its parts are read in steps), and leaves neither the joined
    /// file nor its part file; the next one makes it.
    #[test]
    fn a_join_stops_when_asked() {
        let dir = TempDir::new("join-stop").unwrap();
        let path = dir.join("a.wav");
        std::fs::write(&path, wav(2, 48_000, 48_000, |frame, _| frame as i16)).unwrap();
        let parts = [PlacedSound::whole(&path, 1_000_000)];
        let asked = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let stopped = disccraft_transcode::unless(&asked, || joined_wav(&parts, &dir, "stopped"));
        let error = stopped
            .err()
            .map(|error| error.to_string())
            .unwrap_or_default();
        assert!(error.contains(disccraft_transcode::STOPPED), "{error}");
        let left: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(left, ["a.wav"]);
        let joined = joined_wav(&parts, &dir, "stopped").unwrap();
        let bytes = std::fs::metadata(joined).unwrap().len();
        assert_eq!(bytes, 44 + (1_000_000 + 48_000) * 4);
    }

    /// Revert to Original takes away the sound of a Blu-ray title's video made apart from its picture too
    /// (`{key}-soundtrack`, which stayed), so a 5.1 source converted to stereo before is converted again.
    #[test]
    fn revert_takes_a_video_titles_own_soundtrack_too() {
        let dir = TempDir::new("five-one-revert").unwrap();
        let source = dir.join("sound.wav");
        std::fs::write(&source, wav(6, 44_100, 441, |_, _| 0)).unwrap();
        let mut project = Project::default();
        let asset = project.add_asset(&source).unwrap();
        let cache = dir.join("cache");
        std::fs::create_dir_all(&cache).unwrap();
        let key = super::audio_cache_key(&source).unwrap();
        for name in [
            format!("{key}.wav"),
            format!("{key}-soundtrack.wav"),
            format!("{key}-soundtrack.ac3-2.ac3"),
            format!("{key}-other.wav"),
        ] {
            std::fs::write(cache.join(name), b"x").unwrap();
        }
        assert_eq!(revert_transcodes(&project, &cache, asset).unwrap(), 3);
        assert!(cache.join(format!("{key}-other.wav")).is_file());
    }

    /// The level of the tone at `freq` Hz in `samples` (48 kHz, full scale 1.0): its amplitude (Goertzel).
    fn level(samples: &[f32], freq: f64) -> f64 {
        let w = std::f64::consts::TAU * freq / 48_000.0;
        let c = 2.0 * w.cos();
        let (mut s1, mut s2) = (0.0_f64, 0.0_f64);
        for &x in samples {
            let s0 = f64::from(x) + c * s1 - s2;
            s2 = s1;
            s1 = s0;
        }
        (s1 * s1 + s2 * s2 - c * s1 * s2).sqrt() * 2.0 / samples.len() as f64
    }

    /// 5.1 sources and a 7.1 one made by ffmpeg (the oracle) go through the conversion and the AC-3 encoder as a
    /// build makes them: Dolby Digital 3/2 + LFE (acmod 7) at 448 kbit/s that ffprobe reads as six channels, and
    /// ffmpeg decodes with each channel's tone in that channel (7.1's back and side ones in its surrounds) and in no
    /// other. They became stereo at 192 kbit/s.
    #[test]
    fn a_five_one_source_becomes_five_one_dolby_digital() {
        let (Some(ffmpeg), Some(ffprobe)) = (
            disccraft_test_support::ffmpeg(),
            disccraft_test_support::ffprobe(),
        ) else {
            eprintln!("skipped: ffmpeg not found");
            return;
        };
        let dir = TempDir::new("five-one-ac3").unwrap();
        let tones = [300.0, 500.0, 700.0, 60.0, 1100.0, 1300.0, 1700.0, 1900.0];
        let source = |name: &str, layout: &str, count: usize, codec: &[&str]| {
            let expression: Vec<String> = tones[..count]
                .iter()
                .map(|freq| format!("0.3*sin(2*PI*{freq}*t)"))
                .collect();
            let path = dir.join(name);
            let made = Command::new(&ffmpeg)
                .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
                .arg(format!(
                    "aevalsrc={}:s=48000:d=3:c={layout}",
                    expression.join("|")
                ))
                .args(codec)
                .arg(&path)
                .status()
                .unwrap();
            made.success().then_some(path)
        };
        let five_one: [&[f64]; 6] = [&[300.0], &[500.0], &[700.0], &[60.0], &[1100.0], &[1300.0]];
        let seven_one: [&[f64]; 6] = [
            &[300.0],
            &[500.0],
            &[700.0],
            &[60.0],
            &[1100.0, 1700.0],
            &[1300.0, 1900.0],
        ];
        let cases = [
            (source("six.flac", "5.1", 6, &["-c:a", "flac"]), 6, five_one),
            (
                source("six.m4a", "5.1", 6, &["-c:a", "aac", "-b:a", "384k"]),
                6,
                five_one,
            ),
            (
                source("eight.flac", "7.1", 8, &["-c:a", "flac"]),
                8,
                seven_one,
            ),
        ];
        for (index, (path, count, wanted)) in cases.into_iter().enumerate() {
            let Some(path) = path else {
                eprintln!("skipped case {index}: ffmpeg could not make it");
                continue;
            };
            let name = path.display().to_string();
            let wav = transcode_audio_to_cache(&path, &dir, (&format!("k{index}"), 0)).unwrap();
            let ac3 = ac3_soundtrack(&wav).unwrap();
            let head = std::fs::read(&ac3).unwrap();
            assert_eq!(
                disccraft_psmux::es::ac3::first_frame_format(&head),
                Some((48_000, 448, 7, true)),
                "{name}"
            );
            let probe = Command::new(&ffprobe)
                .args(["-v", "error", "-show_entries", "stream=channels,bit_rate"])
                .args(["-of", "csv=p=0", "-f", "ac3"])
                .arg(&ac3)
                .output()
                .unwrap();
            assert_eq!(
                String::from_utf8_lossy(&probe.stdout).trim(),
                "6,448000",
                "{name}"
            );
            let decoded = Command::new(&ffmpeg)
                .args(["-v", "error", "-f", "ac3", "-i"])
                .arg(&ac3)
                .args(["-f", "s16le", "-c:a", "pcm_s16le", "-"])
                .output()
                .unwrap();
            assert!(decoded.status.success(), "{name}");
            let pcm: Vec<f32> = decoded
                .stdout
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| f32::from(i16::from_le_bytes(*pair)) / 32768.0)
                .collect();
            for (channel, has) in wanted.iter().enumerate() {
                let samples: Vec<f32> = pcm
                    .iter()
                    .skip(channel)
                    .step_by(6)
                    .skip(48_000)
                    .take(48_000)
                    .copied()
                    .collect();
                for &freq in &tones[..count] {
                    let found = level(&samples, freq);
                    if has.contains(&freq) {
                        assert!(found > 0.17, "{name} channel {channel} {freq} Hz: {found}");
                    } else {
                        assert!(
                            found < 0.01,
                            "{name} channel {channel} has {freq} Hz: {found}"
                        );
                    }
                }
            }
        }
    }

    /// M6.1631: the sound of a program stream that is decoded (MPEG audio) for a title whose video goes on as it is, when
    /// the decoding is stopped (the build's or Transcode Now's Stop), is not remembered as no sound: the next builds made
    /// the title without it while the file stayed as it was. Here this thread's transcodes are stopped
    /// ([`disccraft_transcode::unless`]: the other tests' are not).
    #[test]
    fn a_sound_that_was_stopped_is_not_taken_for_none() {
        let Some(ffmpeg) = disccraft_test_support::ffmpeg() else {
            eprintln!("skipped: ffmpeg not found");
            return;
        };
        let dir = TempDir::new("own-sound-stopped").unwrap();
        let path = mpeg_audio_stream(&ffmpeg, &dir);
        let cache = dir.join("cache");
        let stopped = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let first = disccraft_transcode::unless(&stopped, || super::own_sound(&path, &cache));
        let said = first
            .err()
            .map(|error| error.to_string())
            .unwrap_or_default();
        assert!(said.contains(disccraft_transcode::STOPPED), "{said:?}");
        let sound = super::own_sound(&path, &cache).unwrap();
        assert!(sound.is_some_and(|ac3| ac3.is_file()), "taken for none");
    }

    /// A program stream of MPEG-2 video and MPEG audio (MP2) in `dir`, made with `ffmpeg`.
    fn mpeg_audio_stream(ffmpeg: &Path, dir: &Path) -> PathBuf {
        let path = dir.join("mpeg-audio.mpg");
        let made = Command::new(ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg("testsrc=size=720x480:rate=30000/1001:d=2")
            .args([
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:sample_rate=48000:d=2",
            ])
            .args(["-c:v", "mpeg2video", "-c:a", "mp2", "-f", "dvd"])
            .arg(&path)
            .status()
            .unwrap();
        assert!(made.success());
        path
    }

    /// M6.1634: the mark of no sound that the versions before wrote (`.sound.none`) is not believed: they wrote it for a
    /// sound that could not be read for a while too, and the title stayed without its sound for as long as the file did.
    #[test]
    fn an_old_mark_of_no_sound_is_not_believed() {
        let Some(ffmpeg) = disccraft_test_support::ffmpeg() else {
            eprintln!("skipped: ffmpeg not found");
            return;
        };
        let dir = TempDir::new("own-sound-old-mark").unwrap();
        let path = mpeg_audio_stream(&ffmpeg, &dir);
        let cache = dir.join("cache");
        assert!(super::own_sound(&path, &cache).unwrap().is_some());
        // What a version before left for the same file: no WAV, and its mark of no sound.
        let wavs: Vec<PathBuf> = std::fs::read_dir(&cache)
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.to_string_lossy().ends_with(".sound.wav"))
            .collect();
        assert_eq!(wavs.len(), 1, "{wavs:?}");
        std::fs::remove_file(&wavs[0]).unwrap();
        std::fs::write(wavs[0].with_extension("none"), b"").unwrap();
        let sound = super::own_sound(&path, &cache).unwrap();
        assert!(
            sound.is_some_and(|ac3| ac3.is_file()),
            "the old mark was believed"
        );
    }

    /// M6.1634: the sound of a file another program holds (it cannot be opened) is not remembered as none: the next builds
    /// made the title without it once the file was let go.
    #[cfg(windows)]
    #[test]
    fn a_sound_that_cannot_be_read_for_a_while_is_not_taken_for_none() {
        use std::os::windows::fs::OpenOptionsExt;
        let Some(ffmpeg) = disccraft_test_support::ffmpeg() else {
            eprintln!("skipped: ffmpeg not found");
            return;
        };
        let dir = TempDir::new("own-sound-held").unwrap();
        let path = mpeg_audio_stream(&ffmpeg, &dir);
        let cache = dir.join("cache");
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)
            .unwrap();
        assert!(std::fs::File::open(&path).is_err(), "not held");
        let first = super::own_sound(&path, &cache);
        assert!(!matches!(first, Ok(Some(_))), "{first:?}");
        drop(held);
        let sound = super::own_sound(&path, &cache).unwrap();
        assert!(sound.is_some_and(|ac3| ac3.is_file()), "taken for none");
    }
}
