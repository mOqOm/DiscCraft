//! The bitrate of a Blu-ray project's HD video (ROADMAP M10.15): the format's usual rate, or less when the titles
//! would not fit the disc at it, or more (up to a cap) when the disc has room to spare (M6.377). Every title's video is encoded in HD (a timeline's clips with their trims and
//! gaps, a slideshow's slides), so the video's time is the titles' time; the sound keeps its own size. A clip
//! whose own H.264 goes on the disc as it is (M10.16) is not encoded: it takes its file's size.

use std::path::Path;

use disccraft_project::{BdVideo, Project, Timeline, TimelineId, VideoStandard};

use super::{
    AC3_STEREO_BITRATE, BD_STREAMS_BITRATE, DvdError, Extras, SoundRate, asset_path, capacity_bits,
    positive_seconds, rom_bytes, slideshow_seconds, title_sound, title_sounds,
};

/// The usual target and peak bitrate of H.264 HD video, kilobits per second (Encore's default A/V maximum is
/// 15 Mbps; a Blu-ray's video may go to 40).
const H264_KBPS: (u32, u32) = (12_000, 24_000);
/// The usual target and peak bitrate of MPEG-2 HD video (1080i; I and P pictures), kilobits per second: MPEG-2
/// needs about twice H.264's rate. A BD-25 holds a little over two hours at the target.
const MPEG2_KBPS: (u32, u32) = (25_000, 35_000);
/// The target and the peak of an H.264 HD motion menu, kilobits per second.
const MENU_H264_KBPS: (u32, u32) = (15_000, 30_000);
/// The lowest target an HD title is encoded at, kilobits per second: below it the titles are too long for the
/// disc.
const H264_FLOOR_KBPS: u32 = 3_000;
/// The lowest target of MPEG-2 HD video, kilobits per second.
const MPEG2_FLOOR_KBPS: u32 = 8_000;
/// What the rates are fitted with for what a transport stream adds to its elementary streams (the 192-byte source packets,
/// PES headers, tables), as parts in a thousand. M6.1423: it adds more (4.4 to 5 % to the video, a quarter to a Dolby
/// Digital stereo soundtrack, 69 kbit/s of tables), which the 4 % reserve of [`capacity_bits`] holds but for a full disc at a
/// low rate or with many sounds ([`within_disc`]); the sizes are counted as they come out ([`on_disc_bytes`]).
pub(crate) const MUX_OVERHEAD_PER_MILLE: f64 = 1040.0;
/// M6.1423: what a source packet of a Blu-ray's transport stream takes for the 184 bytes of PES packets it carries: 192 (a
/// 4-byte arrival time and a 4-byte TS header).
const PACKET_SHARE: f64 = 192.0 / 184.0;
/// M6.1423: what each picture's PES packet takes besides its picture, bytes: its header (16, at most 19) and the room its last
/// packet leaves (half of one, on the average); measured 107 to 112 a picture, here with some to spare.
const PICTURE_BYTES: f64 = 120.0;
/// M6.1423: the header of each sound frame's PES packet (with its time), and what Dolby Digital's frames are, bit rates up to
/// 640 kbit/s: 32 ms. A sound at a higher rate is counted as LPCM, in 5 ms units with a 4-byte header of their own (a DTS
/// frame, of 512 samples, takes less of the stream).
const SOUND_PES_HEADER: f64 = 14.0;
const AC3_MOST_BITRATE: u32 = 640_000;
/// M6.1423: the tables and the clock a clip's transport stream sends, bytes a second: a PAT and a PMT every 100 ms and a PCR
/// every 40 ms (45 packets), and the entries of its map in its CLPI and the copy of that (two of 4 bytes for each GOP).
const TABLES_BYTES: f64 = 45.0 * 192.0 + 16.0;
/// M6.1423: what a clip takes besides, bytes: the tables sent ahead of its first picture (up to a second and a half of
/// them), the null packets that end it on a whole aligned unit (up to 31), its playlist and its clip files.
const CLIP_BYTES: f64 = 24_000.0;
/// M6.1423: what the video an encoder makes takes of its target (measured, 12 and 36 s titles of 1080p23.976, 1080i59.94
/// and 720p59.94 at 6 to 25 Mbit/s, detailed and natural pictures): the CPU's H.264 up to 0.3 % over (its MPEG-2 on it).
/// M6.1425: the hardware encoder's H.264 no more than 1 % over: one further over is made again lower
/// (`disccraft_transcode::hd`; NVIDIA's one pass had come out 2 % to 16 % over in 12 seconds, and up to 0.9 % in 60).
const SOFTWARE_OVER: f64 = 1.005;
const HARDWARE_OVER: f64 = 1.01;
/// M6.1423: what the file system and the disc's navigation files are left of a Blu-ray besides the titles, the menus, the
/// subtitles and the ROM content, as a part of its capacity (as a DVD's, for its .IFO files and its file system).
const FILE_SYSTEM_SHARE: f64 = 0.002;
/// Targets are whole multiples of this, kilobits per second, so a small change of a title's length keeps the
/// cached encodes.
const STEP_KBPS: u32 = 500;
/// The highest target an HD title is raised to when the disc has room (M6.377), kilobits per second: H.264.
const H264_RAISED_KBPS: u32 = 25_000;
/// The highest raised target of MPEG-2 HD video, kilobits per second.
const MPEG2_RAISED_KBPS: u32 = 32_000;
/// What else than its streams takes a part of a transport stream (M6.857), bits a second: the tables, the clock and the
/// headers of the video, and for each sound the room its packets leave empty (a sixth of 48 kHz stereo LPCM).
const TABLES_BITRATE: u32 = 300_000;
const PER_SOUND_BITRATE: u32 = 250_000;
/// The share of the disc's room a raised target plans with: the rate control lands near the target, not on it.
const RAISE_SHARE: f64 = 0.95;
/// The fastest a Blu-ray's video peaks, kilobits per second.
const BD_PEAK_KBPS: u32 = 40_000;

/// M6.1414: what an SD title of an HD disc takes of the rate its codec takes in HD, as parts in a thousand: MPEG-2 (8 Mbit/s
/// where HD takes its usual 25, a DVD's best) and H.264 (6 where HD takes 12: SD has a fifth of the pixels, and as much
/// detail in each as the source).
const SD_PER_MILLE: (u32, u32) = (320, 500);
/// The lowest and the highest target and the highest peak of such a title, kilobits per second: MPEG-2 (what the encoder
/// makes of SD: a DVD's 9.8 Mbit/s) and H.264.
const SD_MPEG2_KBPS: (u32, u32, u32) = (2_500, 9_000, 9_800);
const SD_H264_KBPS: (u32, u32, u32) = (1_500, 12_500, 25_000);

/// What a title in `video` coded as `mpeg2` (else H.264) takes of the rate of its codec's HD titles, as parts in a thousand,
/// on a disc whose own format is SD (`sd_disc`, budgeted as its titles take) or HD ([`SD_PER_MILLE`]).
fn share_per_mille(sd_disc: bool, video: BdVideo, mpeg2: bool) -> u32 {
    match (sd_disc || !video.is_sd(), mpeg2) {
        (true, _) => 1000,
        (false, true) => SD_PER_MILLE.0,
        (false, false) => SD_PER_MILLE.1,
    }
}

/// The highest target of `mpeg2` (else H.264) HD video when the disc has room.
fn raised_cap(mpeg2: bool) -> u32 {
    if mpeg2 {
        MPEG2_RAISED_KBPS
    } else {
        H264_RAISED_KBPS
    }
}

/// The peak of `mpeg2` (else H.264) HD video at `target`: the usual peak up to the usual target, twice a raised
/// target (no more than a Blu-ray's 40 Mbit/s), and never more than `room` nor less than the target.
fn peak_for(mpeg2: bool, target: u32, room: u32) -> u32 {
    let (usual_target, usual_peak) = hd_default_kbps(mpeg2);
    let peak = if target <= usual_target {
        usual_peak
    } else {
        target.saturating_mul(2).min(BD_PEAK_KBPS).max(usual_peak)
    };
    peak.min(room).max(target)
}

/// The bitrates of a Blu-ray project's HD video and what they were worked out from.
#[derive(Debug, Clone, PartialEq)]
pub struct HdBudget {
    /// Target (average) video bitrate, kilobits per second, of the project's format's codec.
    pub target_kbps: u32,
    /// Peak video bitrate, kilobits per second.
    pub max_kbps: u32,
    /// The project's format is coded as MPEG-2 (the rates above are MPEG-2's), else H.264.
    pub mpeg2: bool,
    /// The disc's codec setting, which chooses each title's codec from its format (M12.28).
    pub codec: disccraft_project::BdCodec,
    /// M6.1414: the rates above are an SD disc's own titles' (coded as H.264: M10.41), not HD's.
    pub(crate) sd_disc: bool,
    /// The titles' video that is encoded, seconds (a title in a format of the other codec counted by how much more
    /// or less it takes at its codec's usual rate: M6.325).
    pub video_seconds: f64,
    /// The titles' sound, bits, with the video that goes on the disc as it is (`passthrough_bits`).
    pub audio_bits: f64,
    /// The video that goes on the disc as it is, bits (its files' sizes).
    pub passthrough_bits: f64,
    /// M6.1423: what the titles' transport streams add to their streams' packets, bytes ([`title_wrap`]).
    pub wrap_bytes: f64,
    /// M6.1423: what the encoder's video takes of its target ([`SOFTWARE_OVER`], [`HARDWARE_OVER`]).
    pub over: f64,
    /// What the menus and the subtitles take of the disc (M6.930), multiplexed, bytes.
    pub(crate) extras: Extras,
    /// Each timeline's encoded seconds, its other bits (sound, video kept as it is) and (M6.1423) what its transport
    /// stream adds, bytes, in timeline order.
    pub timelines: Vec<(TimelineId, f64, f64, f64)>,
    /// What the transport stream leaves the video beside the sound of the title with the most, kilobits per
    /// second (M6.347): no peak goes over it. M6.1402: as the multiplexer sends it too, less what the pictures' packets take
    /// ([`peak_room_kbps`]).
    pub room_kbps: u32,
}

impl HdBudget {
    /// The target and peak bitrates (kilobits per second) of a title coded as MPEG-2 (`mpeg2`) or H.264: the
    /// budget's, or for the other codec its usual rates scaled as the budget's are (a title's own HD format,
    /// M6.325, or codec, M10.39: [`disccraft_project::Project::asset_bd_mpeg2`]). M6.1414: less of them for an SD title of an
    /// HD disc (`video`).
    #[must_use]
    pub fn rates_for(&self, video: BdVideo, mpeg2: bool) -> (u32, u32) {
        let (target, peak) = self.full_rates_for(mpeg2);
        let share = share_per_mille(self.sd_disc, video, mpeg2);
        if share == 1000 {
            return (target, peak);
        }
        let (floor, most, most_peak) = if mpeg2 { SD_MPEG2_KBPS } else { SD_H264_KBPS };
        let target =
            (target.saturating_mul(share) / 1000 / STEP_KBPS * STEP_KBPS).clamp(floor, most);
        let peak = (peak.saturating_mul(share) / 1000).clamp(target, most_peak);
        (target, peak)
    }

    /// The rates of a title of the disc's own kind of frame ([`HdBudget::rates_for`]).
    fn full_rates_for(&self, mpeg2: bool) -> (u32, u32) {
        if mpeg2 == self.mpeg2 {
            return (self.target_kbps, self.max_kbps);
        }
        let (usual, _) = hd_default_kbps(mpeg2);
        let (disc_usual, _) = hd_default_kbps(self.mpeg2);
        let floor = if mpeg2 {
            MPEG2_FLOOR_KBPS
        } else {
            H264_FLOOR_KBPS
        };
        let scaled = u64::from(self.target_kbps) * u64::from(usual) / u64::from(disc_usual.max(1));
        let target = (u32::try_from(scaled).unwrap_or(usual) / STEP_KBPS * STEP_KBPS)
            .clamp(floor, raised_cap(mpeg2))
            .min(self.room_kbps.max(floor));
        (target, peak_for(mpeg2, target, self.room_kbps))
    }

    /// The bytes the titles take on the disc at the target bitrate (video and sound, multiplexed), with the menus and the
    /// subtitles.
    #[must_use]
    pub fn estimated_bytes(&self) -> u64 {
        self.titles_bytes()
            .saturating_add(self.extras.menu_bytes)
            .saturating_add(self.extras.subtitle_bytes)
    }

    /// The bytes the titles take on the disc at the target bitrate (M6.1321: of an SD Blu-ray, its HD titles).
    #[must_use]
    pub fn titles_bytes(&self) -> u64 {
        self.timeline_bytes(self.video_seconds, self.audio_bits, self.wrap_bytes)
    }

    /// The bytes one timeline of `seconds` encoded, `other_bits` and `wrap_bytes` of its transport stream
    /// ([`HdBudget::timelines`]) takes.
    #[must_use]
    pub fn timeline_bytes(&self, seconds: f64, other_bits: f64, wrap_bytes: f64) -> u64 {
        let bytes = on_disc_bytes(
            (seconds * self.over, other_bits, wrap_bytes),
            self.target_kbps,
        );
        // `as` saturates; bytes of a disc.
        if bytes.is_finite() && bytes > 0.0 {
            bytes as u64
        } else {
            0
        }
    }
}

/// M6.1658: `bytes` of a title's streams, in the transport stream's packets ([`PACKET_SHARE`]).
pub(super) fn packets_of(bytes: u64) -> u64 {
    // `as` saturates; bytes of a disc.
    (bytes as f64 * PACKET_SHARE) as u64
}

/// M6.1423: the bytes on a Blu-ray of titles with `seconds` of video encoded at `target_kbps` (as much more as the encoder
/// makes of it: [`HdBudget::over`]), `other_bits` of sound and of video kept as it is, and `wrap_bytes` that their transport
/// streams add besides their packets ([`title_wrap`]): each 192-byte source packet carries 184 bytes of them. They were
/// counted as 4 % more than the streams, which left out a fifth of a Dolby Digital stereo soundtrack, the pictures' PES
/// packets and the tables: a title at 3 Mbit/s came out 5 % larger, at 6 Mbit/s 2.7 % (with the hardware encoder 3.2 to
/// 5.1 %), at 18 Mbit/s 1.3 % (4.8 %), 1080i MPEG-2 at 25 Mbit/s 0.9 %.
fn on_disc_bytes((seconds, other_bits, wrap_bytes): (f64, f64, f64), target_kbps: u32) -> f64 {
    let bits = seconds * f64::from(target_kbps) * 1000.0 + other_bits;
    bits / 8.0 * PACKET_SHARE + wrap_bytes
}

/// M6.1423: what the transport stream of a title of `seconds` with `pictures` a second and `sounds` adds to its streams'
/// packets ([`on_disc_bytes`]), bytes: the tables and the clock, what each picture's PES packet takes besides it, what each
/// sound's frames leave of their packets, and what the clip takes besides ([`CLIP_BYTES`]).
fn title_wrap(seconds: f64, pictures: f64, sounds: &[SoundRate]) -> f64 {
    let sound: f64 = sounds.iter().map(|sound| sound_wrap(*sound, seconds)).sum();
    seconds * (TABLES_BYTES + pictures * PICTURE_BYTES * PACKET_SHARE) + sound + CLIP_BYTES
}

/// M6.1650: where the title of `timeline` of `project` plays black and the coding of its last clip that goes on the disc as
/// it is ([`Played`]), as its budget reads them; `None` when a clip's length cannot be read.
pub(super) fn black_spans(
    project: &Project,
    timeline: &Timeline,
) -> Option<(Vec<(f64, f64)>, Option<bool>)> {
    let probe = |path: &Path| {
        super::probe_seconds(path)
            .map_err(|err| DvdError::Unsupported(format!("probe {}: {err}", path.display())))
    };
    let kept = |path: &Path| kept_bytes(project, path);
    let played = timeline_seconds(
        project,
        timeline,
        &super::held_probe(project, &probe),
        &kept,
    );
    played.ok().map(|played| (played.black, played.kept_mpeg2))
}

/// M6.1650: how long the sound of the title of `timeline` that plays as `played` goes on, seconds: all of it, but the
/// video's own sound (a timeline without audio tracks), which ends with the video, before the black after it. It was
/// counted to the end of the title: 50 seconds of black a timeline kept after a clip of 10, 1.5 MB more than its title of 34.
fn sound_seconds(timeline: &Timeline, played: &Played) -> f64 {
    let own = played.seconds - played.after;
    if timeline.audio.is_empty() && played.after > 0.0 && own > 0.0 {
        own
    } else {
        played.seconds
    }
}

/// M6.1650: [`title_wrap`] of the title of `timeline` that plays as `played`, with `sounds` for `seconds` of it: each of
/// its black pictures, which a transport packet or so carries (with the PES packet's header: [`super::hd_black`]), for the
/// bytes it takes instead of a picture of the title's rate (whose bits the black has none of).
fn played_wrap(
    project: &Project,
    timeline: &Timeline,
    played: &Played,
    (seconds, sounds): (f64, &[SoundRate]),
) -> f64 {
    let video = crate::asset_bd_video(project, timeline.video);
    let pictures = pictures_of(project, video);
    let sound: f64 = sounds.iter().map(|sound| sound_wrap(*sound, seconds)).sum();
    let wrap = played.seconds * (TABLES_BYTES + pictures * PICTURE_BYTES * PACKET_SHARE)
        + sound
        + CLIP_BYTES;
    if played.black.is_empty() {
        return wrap;
    }
    let black = super::hd_black::black_of(project, timeline, &played.black, played.kept_mpeg2);
    // `as`: pictures and bytes of a title, far inside an `f64`'s whole numbers.
    let instead = black.pictures as f64 * PICTURE_BYTES * PACKET_SHARE;
    (wrap - instead).max(0.0) + black.packets as f64
}

/// M6.1423: what the transport stream adds for `sound` in a title of `seconds`, bytes, beside its bits' packets: each frame
/// goes in a PES packet of its own and so in whole packets (a Dolby Digital stereo frame of 192 kbit/s, 768 bytes, takes
/// five: 960). For as much of the title as it plays. M6.1478: Dolby Digital by the rate of its frames (`packed`): a file of
/// 640 kbit/s a frame longer than its title plays at a little more (645,548 for six seconds), and was counted as LPCM, 31
/// kB a second more than it takes (38 % more than its own bits), 4 % of a title of six seconds with its video.
fn sound_wrap(sound: SoundRate, seconds: f64) -> f64 {
    if sound.playing == 0 {
        return 0.0;
    }
    let dolby = (1..=AC3_MOST_BITRATE).contains(&sound.packed);
    let rate = f64::from(if dolby { sound.packed } else { sound.playing });
    let (frames, frame) = if dolby {
        (31.25, rate / 250.0)
    } else {
        (200.0, rate / 1600.0 + 4.0)
    };
    let packets = ((frame + SOUND_PES_HEADER) / 184.0).ceil();
    let a_second = frames * packets * 192.0 - rate / 8.0 * PACKET_SHARE;
    let share = f64::from(sound.average) / rate;
    a_second.max(0.0) * seconds * share
}

/// M6.1423: the pictures a second of a title of `video` (a frame of an interlaced one goes as one PES packet).
fn pictures_of(project: &Project, video: BdVideo) -> f64 {
    video.hd().map_or_else(
        || 1.0 / frame_seconds(project),
        |(_, _, num, den)| f64::from(num) / f64::from(den.max(1)),
    )
}

/// M6.1423: what the encoder of `mpeg2` (else H.264) HD video makes of its target: the hardware encoder's, when the build
/// uses it ([`disccraft_transcode::hd::encodes_on_hardware`]), goes further over.
fn encoder_over(mpeg2: bool) -> f64 {
    if !mpeg2 && disccraft_transcode::hd::encodes_on_hardware() {
        HARDWARE_OVER
    } else {
        SOFTWARE_OVER
    }
}

/// M6.1423: `target` (kilobits a second), or the highest step below it at which titles of `seconds` of encoded video (as
/// much more as the encoder makes: [`HdBudget::over`]), `other_bits` and `wrap_bytes` ([`on_disc_bytes`]) fit `project`'s
/// disc with its menus and subtitles (`extras`), its ROM content and [`FILE_SYSTEM_SHARE`]; never below `floor` (where even
/// that is too much, the Project Check says how much). The rate is fitted to 96 % of the disc with 4 % more for the
/// streams ([`capacity_bits`]), and the transport stream adds more to a title at a low rate or with many sounds: at the
/// lowest rate with a Dolby Digital soundtrack, or at 6 Mbit/s with five, or with the hardware encoder, a full disc
/// came out larger than its blank. What fits keeps its rate, and the videos made at it.
fn within_disc(
    project: &Project,
    extras: Extras,
    (seconds, other_bits, wrap_bytes): (f64, f64, f64),
    (target, floor): (u32, u32),
) -> Result<u32, DvdError> {
    let capacity = project.settings.capacity.bytes() as f64;
    // (M6.1616: and what was taken off for a disc that came out too large.)
    let besides = rom_bytes(project)?
        .saturating_add(extras.menu_bytes)
        .saturating_add(extras.subtitle_bytes)
        .saturating_add(extras.fit_bytes) as f64;
    let room = capacity * (1.0 - FILE_SYSTEM_SHARE) - besides;
    let titles = |kbps: u32| on_disc_bytes((seconds, other_bits, wrap_bytes), kbps);
    let per_kbps = titles(1) - titles(0);
    if !(per_kbps.is_finite() && per_kbps > 0.0) || titles(target) <= room {
        return Ok(target);
    }
    let most = (room - titles(0)) / per_kbps;
    // `as` saturates, and takes no negative number.
    let steps = (most as u32) / STEP_KBPS;
    Ok(steps.saturating_mul(STEP_KBPS).min(target).max(floor))
}

/// The usual target and peak bitrate (kilobits per second) of HD video: MPEG-2 (`mpeg2`, the interlaced formats)
/// or H.264.
#[must_use]
pub fn hd_default_kbps(mpeg2: bool) -> (u32, u32) {
    if mpeg2 { MPEG2_KBPS } else { H264_KBPS }
}

/// The target and peak bitrate (kilobits per second) of an HD motion menu: MPEG-2's usual ones, less for H.264 than a
/// title's (menus are short and have text).
#[must_use]
pub fn hd_menu_kbps(mpeg2: bool) -> (u32, u32) {
    if mpeg2 { MPEG2_KBPS } else { MENU_H264_KBPS }
}

/// The bitrates of `project`'s HD video: the format's usual ones, or a lower target when the titles would not fit the
/// disc at it. `None` when the project is not a Blu-ray in an HD format. M6.1571: with each of its files looked at once
/// ([`disccraft_transcode::OneLook`]: 29,107 times for one file of 2,079 clips before).
///
/// # Errors
///
/// Unreadable media, and [`DvdError::Invalid`] when the titles do not fit the disc even at the lowest bitrate.
pub fn hd_budget(project: &Project) -> Result<Option<HdBudget>, DvdError> {
    let _look = disccraft_transcode::OneLook::new();
    let probe = |path: &Path| {
        super::probe_seconds(path)
            .map_err(|err| DvdError::Unsupported(format!("probe {}: {err}", path.display())))
    };
    hd_budget_with_probe(project, &super::held_probe(project, &probe))
}

/// [`hd_budget`] with the media durations from `probe`.
pub(crate) fn hd_budget_with_probe(
    project: &Project,
    probe: &dyn Fn(&Path) -> Result<f64, DvdError>,
) -> Result<Option<HdBudget>, DvdError> {
    if project.settings.kind == disccraft_project::DiscKind::BluRay
        && !project.settings.bd_encodes_titles()
    {
        // M6.1321: an SD Blu-ray in MPEG-2 budgets its HD titles with its SD ones.
        return hd_on_sd_budget(project, probe);
    }
    if crate::BdVideoFormat::of(project).is_none() {
        return Ok(None);
    }
    let kept = |path: &Path| kept_bytes(project, path);
    hd_budget_with(project, probe, &kept)
}

/// The bytes of the video of a file that goes on the disc as it is (in its title's format, [`goes_as_it_is`]): M6.1478: its
/// pictures alone ([`crate::demux::kept_video_bytes`]; it was the file's size); `None` for one that is encoded (one a
/// Blu-ray preset of its own transcodes is).
pub(super) fn kept_bytes(project: &Project, path: &Path) -> Option<u64> {
    let format = crate::BdVideoFormat::of_file(project, path)?;
    goes_as_it_is(project, format, path)
        .then(|| crate::demux::kept_video_bytes(path))
        .flatten()
}

/// M6.1321: what the HD titles of an SD Blu-ray whose SD titles are MPEG-2 (a DVD's) take ([`crate::hd_on_sd`]).
pub(super) struct HdOnSd {
    /// How many there are.
    pub(super) count: usize,
    /// Their video is MPEG-2 (else H.264).
    pub(super) mpeg2: bool,
    /// Their video that is encoded, seconds.
    pub(super) encoded: f64,
    /// Their video that goes on the disc as it is, bits.
    pub(super) kept_bits: f64,
    /// Their sound, bits.
    pub(super) sound_bits: f64,
    /// What the sound of the one with the most takes of the stream, bits a second ([`sound_in_stream`]).
    pub(super) most_sound: u32,
    /// M6.1402: what the sound of the one with the least leaves the video as the multiplexer sends it, kilobits a second,
    /// less what a peak is to leave (M6.1408: also for its subtitles: [`super::over_room::stream_peak_kbps`]).
    pub(super) least_room: u32,
    /// M6.1423: what their transport streams add, bytes ([`title_wrap`]).
    pub(super) wrap_bytes: f64,
    /// Each one's encoded seconds, its other bits (sound, video kept as it is) and what its transport stream adds, in
    /// timeline order.
    pub(super) timelines: Vec<(TimelineId, f64, f64, f64)>,
}

/// The rate an SD Blu-ray's MPEG-2 titles are made at when the disc has room, bits a second (a DVD's: the SD budget's
/// cap). An HD title there is weighed as its codec's usual rate takes against it ([`hd_on_sd_weight`]).
const SD_USUAL_BITRATE: f64 = 8_000_000.0;

/// M6.1321: how many seconds of an SD Blu-ray's MPEG-2 a second of its HD titles in `mpeg2` (else H.264) takes, at the
/// usual rates of both: the SD budget shares its room by these, so the HD titles get their part of what the disc holds.
pub(super) fn hd_on_sd_weight(mpeg2: bool) -> f64 {
    f64::from(hd_default_kbps(mpeg2).0) * 1000.0 / SD_USUAL_BITRATE
}

/// M6.1321: what the HD titles of an SD Blu-ray in MPEG-2 take ([`HdOnSd`]); `None` when it has none.
pub(super) fn hd_on_sd_part(
    project: &Project,
    probe: &dyn Fn(&Path) -> Result<f64, DvdError>,
) -> Result<Option<HdOnSd>, DvdError> {
    if project.settings.kind != disccraft_project::DiscKind::BluRay
        || project.settings.bd_encodes_titles()
    {
        return Ok(None);
    }
    let kept = |path: &Path| kept_bytes(project, path);
    let mut part = HdOnSd {
        count: 0,
        mpeg2: true,
        encoded: 0.0,
        kept_bits: 0.0,
        sound_bits: 0.0,
        most_sound: 0,
        least_room: u32::MAX,
        wrap_bytes: 0.0,
        timelines: Vec::new(),
    };
    for timeline in project
        .timelines
        .values()
        .filter(|timeline| crate::hd_on_sd(project, timeline))
    {
        part.count += 1;
        part.mpeg2 = crate::asset_bd_mpeg2(project, timeline.video);
        let played = timeline_seconds(project, timeline, probe, &kept)?;
        // (M6.1414: a title in the other TV standard's SD takes as much of the disc as one of its own SD titles.)
        let encoded = played.encoded * title_share(project, timeline, false);
        let kept_bits = played.kept_bytes as f64 * 8.0;
        let sound_seconds = sound_seconds(timeline, &played);
        let sounds = title_sounds(project, timeline, sound_seconds)?;
        let sound = title_sound(project, timeline, sound_seconds)?;
        part.most_sound = part.most_sound.max(sound_in_stream(timeline, sound));
        let room = super::over_room::stream_peak_kbps(project, timeline, buffer(part.mpeg2));
        part.least_room = part.least_room.min(room);
        let sound_bits = f64::from(sound.average) * sound_seconds;
        let wrap = played_wrap(project, timeline, &played, (sound_seconds, &sounds));
        part.encoded += encoded;
        part.kept_bits += kept_bits;
        part.sound_bits += sound_bits;
        part.wrap_bytes += wrap;
        part.timelines
            .push((timeline.id, encoded, sound_bits + kept_bits, wrap));
    }
    if !(part.encoded.is_finite() && part.sound_bits.is_finite()) {
        return Err(DvdError::Invalid("title duration overflow".to_string()));
    }
    Ok((part.count > 0).then_some(part))
}

/// M6.1321: the bitrates of the HD titles of an SD Blu-ray in MPEG-2, from one budget with its SD titles: the room the
/// SD budget finds a second of its titles ([`super::hd_on_sd_fit`], before its cap), weighed for HD ([`hd_on_sd_weight`]),
/// up to the HD codec's usual rate. `None` when it has no HD title.
fn hd_on_sd_budget(
    project: &Project,
    probe: &dyn Fn(&Path) -> Result<f64, DvdError>,
) -> Result<Option<HdBudget>, DvdError> {
    let Some(part) = hd_on_sd_part(project, probe)? else {
        return Ok(None);
    };
    let mpeg2 = part.mpeg2;
    let (usual, _) = hd_default_kbps(mpeg2);
    let floor = if mpeg2 {
        MPEG2_FLOOR_KBPS
    } else {
        H264_FLOOR_KBPS
    };
    let room_kbps = peak_room_kbps(part.most_sound, part.least_room);
    if room_kbps < floor {
        return Err(DvdError::Invalid(format!(
            "the sound ({} bit/s) leaves the HD video too little of the Blu-ray's stream ({room_kbps} kbit/s; at \
             least {floor} kbit/s is needed)",
            part.most_sound
        )));
    }
    let target_kbps = if part.encoded > 0.0 {
        let fit = super::hd_on_sd_fit(project, probe)? * hd_on_sd_weight(mpeg2) / 1000.0;
        if !fit.is_finite() || fit < f64::from(floor) {
            return Err(DvdError::Invalid(format!(
                "the titles are too long for the disc capacity with HD titles ({:.0} s of HD at {:.0} kbit/s; at \
                 least {floor} kbit/s is needed)",
                part.encoded,
                fit.max(0.0)
            )));
        }
        // Inside `u32` once capped; rounded down to a step.
        let capped = fit.min(f64::from(usual)) as u32;
        (capped / STEP_KBPS * STEP_KBPS)
            .min(room_kbps / STEP_KBPS * STEP_KBPS)
            .max(floor)
    } else {
        usual.min(room_kbps / STEP_KBPS * STEP_KBPS).max(floor)
    };
    Ok(Some(HdBudget {
        target_kbps,
        max_kbps: peak_for(mpeg2, target_kbps, room_kbps),
        mpeg2,
        codec: if mpeg2 {
            disccraft_project::BdCodec::Mpeg2
        } else {
            disccraft_project::BdCodec::H264
        },
        sd_disc: false,
        video_seconds: part.encoded,
        audio_bits: part.sound_bits + part.kept_bits,
        passthrough_bits: part.kept_bits,
        wrap_bytes: part.wrap_bytes,
        over: encoder_over(mpeg2),
        extras: Extras::of(project, probe),
        timelines: part.timelines,
        room_kbps,
    }))
}

/// Whether the video of `path` goes as it is on a title in its own format, or else `format` (M6.1317: not MPEG-2 with a GOP
/// longer than a second).
pub(super) fn goes_as_it_is(project: &Project, format: crate::BdVideoFormat, path: &Path) -> bool {
    let format = crate::BdVideoFormat::of_path(project, path).unwrap_or(format);
    super::fits_bd_title(project, path, format) && !super::transcode_forced(project, path)
}

/// [`hd_budget_with_probe`] with the size of a file whose video goes on the disc as it is from `kept`.
fn hd_budget_with(
    project: &Project,
    probe: &dyn Fn(&Path) -> Result<f64, DvdError>,
    kept: &dyn Fn(&Path) -> Option<u64>,
) -> Result<Option<HdBudget>, DvdError> {
    // HD, or SD coded as H.264 (M10.41: budgeted as H.264).
    if !project.settings.bd_encodes_titles() {
        return Ok(None);
    }
    // MPEG-2 or H.264 as the disc's codec setting gives it (M12.28: 1080i may be H.264).
    let codec = project.settings.bd_codec;
    let mpeg2 = codec.mpeg2(project.settings.bd_video);
    let sd_disc = project.settings.bd_video.is_sd();
    let mut video_seconds = 0.0_f64;
    let mut audio_bits = 0.0_f64;
    let mut passthrough_bits = 0.0_f64;
    let mut wrap_bytes = 0.0_f64;
    let mut most_sound = 0_u32;
    let mut least_room = u32::MAX;
    let mut timelines = Vec::with_capacity(project.timelines.len());
    // (M6.1353: an empty timeline is left out, as in the estimate: M6.1358: the build makes it a moment of silence first.
    // It stopped the budget as a video of no length. One of sound only is its sound over black: [`super::black_seconds`].)
    for timeline in project
        .timelines
        .values()
        .filter(|timeline| !timeline.plays_nothing())
    {
        // A title of the other codec (its format, M6.325, or its own codec, M10.39) counts as it takes at that
        // codec's usual rate.
        let title_mpeg2 = crate::asset_bd_mpeg2(project, timeline.video);
        let weight = f64::from(hd_default_kbps(title_mpeg2).0)
            / f64::from(hd_default_kbps(mpeg2).0)
            * title_share(project, timeline, sd_disc);
        let played = timeline_seconds(project, timeline, probe, kept)?;
        let encoded = played.encoded * weight;
        let kept_bits = played.kept_bytes as f64 * 8.0;
        let sound_seconds = sound_seconds(timeline, &played);
        let sounds = title_sounds(project, timeline, sound_seconds)?;
        let sound = title_sound(project, timeline, sound_seconds)?;
        most_sound = most_sound.max(sound_in_stream(timeline, sound));
        let peak = super::over_room::stream_peak_kbps(project, timeline, buffer(title_mpeg2));
        least_room = least_room.min(peak);
        let bits = f64::from(sound.average) * sound_seconds + kept_bits;
        let wrap = played_wrap(project, timeline, &played, (sound_seconds, &sounds));
        video_seconds += encoded;
        audio_bits += bits;
        passthrough_bits += kept_bits;
        wrap_bytes += wrap;
        timelines.push((timeline.id, encoded, bits, wrap));
    }
    for slideshow in project.slideshows.values() {
        let seconds = slideshow_seconds(project, slideshow)?;
        video_seconds += seconds;
        audio_bits += f64::from(AC3_STEREO_BITRATE) * seconds;
        let pictures = pictures_of(project, project.settings.bd_video);
        wrap_bytes += title_wrap(seconds, pictures, &[SoundRate::steady(AC3_STEREO_BITRATE)]);
    }
    if !(video_seconds.is_finite() && audio_bits.is_finite() && wrap_bytes.is_finite()) {
        return Err(DvdError::Invalid("title duration overflow".to_string()));
    }

    let (usual, _) = hd_default_kbps(mpeg2);
    let floor = if mpeg2 {
        MPEG2_FLOOR_KBPS
    } else {
        H264_FLOOR_KBPS
    };
    // The video's peak and the sound go in the transport stream together (M6.347): much sound (many channels of
    // 24-bit 192 kHz LPCM) leaves the video less.
    let room_kbps = peak_room_kbps(most_sound, least_room);
    if room_kbps < floor {
        return Err(DvdError::Invalid(format!(
            "the sound ({most_sound} bit/s) leaves the HD video too little of the Blu-ray's stream ({room_kbps} \
             kbit/s; at least {floor} kbit/s is needed)"
        )));
    }
    let usual = usual.min(room_kbps / STEP_KBPS * STEP_KBPS).max(floor);
    let mut extras = Extras::of(project, probe);
    let over = encoder_over(mpeg2);
    let target_kbps = if video_seconds > 0.0 {
        let room = capacity_bits(project, extras)?;
        // M6.1616: less what was taken off for a disc that came out too large.
        let sums = super::fit::HdSums {
            video_seconds,
            audio_bits,
            passthrough_bits,
            wrap_bytes,
            room_kbps,
            sources: super::fit::hd_sources(project, kept, &|timeline| !timeline.plays_nothing()),
        };
        let about = super::fit::hd_about(project, room, &sums);
        extras.fit_bytes = super::fit::taken_off(about, project.settings.capacity.bytes());
        let capacity = match extras.fit_bytes {
            0 => room,
            _ => capacity_bits(project, extras)?,
        } as f64;
        // What is left for the video once the sound is on the disc, both multiplexed.
        let fit_kbps =
            (capacity * 1000.0 / MUX_OVERHEAD_PER_MILLE - audio_bits) / video_seconds / 1000.0;
        if !fit_kbps.is_finite() || fit_kbps < f64::from(floor) {
            return Err(DvdError::Invalid(format!(
                "the titles are too long for the disc capacity in HD ({video_seconds:.0} s at {:.0} kbit/s; \
                 at least {floor} kbit/s is needed)",
                fit_kbps.max(0.0)
            )));
        }
        if fit_kbps >= f64::from(usual) {
            // Room to spare (M6.377): the rate goes up to use it, planning with a share of it, as far as the
            // codec's cap and the stream's room.
            let share = fit_kbps * RAISE_SHARE;
            // Inside `u32` once capped.
            let raised = (share.min(f64::from(raised_cap(mpeg2))) as u32) / STEP_KBPS * STEP_KBPS;
            raised.min(room_kbps / STEP_KBPS * STEP_KBPS).max(usual)
        } else {
            // Rounded down to a step, never below the floor.
            let steps = (fit_kbps as u32) / STEP_KBPS;
            steps.saturating_mul(STEP_KBPS).max(floor)
        }
    } else {
        usual
    };
    let target_kbps = if video_seconds > 0.0 {
        let sizes = (video_seconds * over, audio_bits, wrap_bytes);
        within_disc(project, extras, sizes, (target_kbps, floor))?
    } else {
        target_kbps
    };
    Ok(Some(HdBudget {
        target_kbps,
        max_kbps: peak_for(mpeg2, target_kbps, room_kbps),
        mpeg2,
        codec,
        sd_disc,
        video_seconds,
        audio_bits,
        passthrough_bits,
        wrap_bytes,
        over,
        extras,
        timelines,
        room_kbps,
    }))
}

/// What the title of `timeline` takes of the rate of its codec's titles of the disc's own kind of frame
/// ([`share_per_mille`]), as a part of one.
fn title_share(project: &Project, timeline: &Timeline, sd_disc: bool) -> f64 {
    let video = crate::asset_bd_video(project, timeline.video);
    let mpeg2 = crate::asset_bd_mpeg2(project, timeline.video);
    f64::from(share_per_mille(sd_disc, video, mpeg2)) / 1000.0
}

/// What the `sound` of `timeline` takes of a Blu-ray's stream with the room its packets leave empty, bits a second.
pub(super) fn sound_in_stream(timeline: &Timeline, sound: SoundRate) -> u32 {
    let sounds = u32::try_from(timeline.audio.len().max(1)).unwrap_or(u32::MAX);
    sound
        .playing
        .saturating_add(PER_SOUND_BITRATE.saturating_mul(sounds))
}

/// M6.1402: the most that a title's video encoded at a rate DiscCraft works out peaks at, kilobits a second, beside sound that
/// takes `sound` bits a second of a Blu-ray's stream ([`sound_in_stream`]) and leaves the video what the multiplexer sends
/// ([`super::over_room::stream_room_kbps`]): no more than either, less a hundredth, which is what a picture's PES header
/// and its last packet take of the stream and the encoder does not count (as for a peak chosen for a clip:
/// `disccraft_bd`'s `chosen_rates`). The peak was the first, which may be more than the second (5.1 LPCM at 96 kHz and 24
/// bits: 31,626 against 31,618), and an encoder that kept to it for long (a busy stretch after a calm one, at the end of its
/// buffer) was more than the stream sent in time: the build told of it, and the disc's check found the packets too many for
/// a player's buffers there. Now 31,302. M6.1408: `peak` is the second less its hundredth already, or less what the
/// subtitles take where they take more ([`super::over_room::stream_peak_kbps`]).
fn peak_room_kbps(sound: u32, peak: u32) -> u32 {
    let room = video_room_kbps(sound);
    (room - room / 100).min(peak)
}

/// M6.1408: what a player has of a title's video in `mpeg2` (HD MPEG-2) or else H.264, for what its subtitles may take of
/// the stream for a while ([`super::over_room::stream_peak_kbps`]).
fn buffer(mpeg2: bool) -> disccraft_m2tsmux::Buffer {
    if mpeg2 {
        disccraft_m2tsmux::Buffer::HighLevel
    } else {
        disccraft_m2tsmux::Buffer::H264
    }
}

/// What sound that takes `sound` bits a second of a Blu-ray's stream leaves the video, kilobits a second.
pub(super) fn video_room_kbps(sound: u32) -> u32 {
    BD_STREAMS_BITRATE
        .saturating_sub(TABLES_BITRATE)
        .saturating_sub(sound)
        / 1000
}

/// What decides whether a title's clips stay as they are, when they may ([`goes_as_it_is`]).
pub(super) struct Title {
    /// Its encoded video is MPEG-2.
    mpeg2: bool,
    /// M6.388 / M6.393: one made at HDV's 1440 keeps its 1440 clips (and encodes the others).
    narrow: Option<u32>,
    /// It has one clip (M6.990: one cut in two is one), and nothing else.
    alone: bool,
    /// M6.1326: the video it is made in ([`crate::BdVideoFormat::of_asset`] of its first clip's).
    format: Option<crate::BdVideoFormat>,
}

impl Title {
    pub(super) fn of(project: &Project, timeline: &Timeline) -> Self {
        let mpeg2 = crate::asset_bd_mpeg2(project, timeline.video);
        let format = crate::BdVideoFormat::of_asset(project, timeline.video).filter(|_| mpeg2);
        Self {
            mpeg2,
            narrow: format.and_then(|format| crate::narrow_mpeg2_width(project, timeline, format)),
            alone: timeline.video_stretch(0).0 == timeline.videos().len()
                && timeline.video_gap(0) == 0,
            format: crate::BdVideoFormat::of_asset(project, timeline.video),
        }
    }

    /// Whether the title has the video of `path` as it is.
    pub(super) fn keeps(&self, project: &Project, path: &Path) -> bool {
        // M6.1326: the video of a file whose titles are made in another format (its own, or the one its frame and rate
        // keep) is encoded in this one's, as the build does (it goes as it is only where it fits the title's format).
        if crate::BdVideoFormat::of_file(project, path) != self.format {
            return false;
        }
        // HD MPEG-2 kept as it is (M10.22) is its title's only clip, as H.264 is on a disc that encodes MPEG-2.
        let format = crate::BdVideoFormat::of_path(project, path);
        let own_mpeg2 = format.is_some_and(|format| crate::mpeg2_fits_bd(path, format));
        if !(self.mpeg2 || own_mpeg2) || self.alone {
            return true;
        }
        // M6.385: HD MPEG-2 of the disc's size is kept beside the other clips of an MPEG-2 title.
        self.mpeg2
            && own_mpeg2
            && format.is_some_and(|format| {
                disccraft_transcode::probe_video(path)
                    .is_ok_and(|probe| probe.width == self.narrow.unwrap_or(format.width))
            })
    }
}

/// A frame of the disc's standard rate, in seconds.
pub(super) fn frame_seconds(project: &Project) -> f64 {
    if project.settings.standard == VideoStandard::Ntsc {
        1001.0 / 30_000.0
    } else {
        1.0 / 25.0
    }
}

/// What the title of a timeline plays ([`timeline_seconds`]).
struct Played {
    /// How long it plays, seconds.
    seconds: f64,
    /// How much of that is video that is encoded.
    encoded: f64,
    /// The bytes of the video that goes on the disc as it is.
    kept_bytes: u64,
    /// M6.1650: where it plays black (seconds from its start, from and to): the gaps in front of its clips, the black a
    /// timeline of sound alone was given ([`super::is_built_black`]) and the black after its video.
    black: Vec<(f64, f64)>,
    /// M6.1650: how long the black after its video plays, seconds (the video's own sound does not go on over it).
    after: f64,
    /// M6.1650: whether the last of its clips that goes on the disc as it is is MPEG-2 (else H.264), when it has one: the
    /// black the build makes for the title is in its coding (`disccraft_bd`'s `title_codec`).
    kept_mpeg2: Option<bool>,
}

/// How long `timeline` plays (its clips, each with its trim in frames of the disc's standard rate, and the empty
/// stretches in front of them), how much of that is encoded, and the bytes of the clips whose video goes on the
/// disc as it is: a clip that `kept` knows and its title keeps ([`Title::keeps`]). M6.1650: and where it plays black, which
/// the build makes in the title's coding and which takes next to nothing ([`super::hd_black`]): a gap was counted as
/// video encoded at the title's rate (50 seconds between two clips of 10 and 6 seconds on a 720p disc: an estimate of 185 MB
/// for a title of 48, and a rate lowered for it on a full disc), and a timeline of sound alone that a build was given a
/// black video for was counted as that much video, though the estimate of the project counts none: the build's rates were
/// lower than the estimate's.
fn timeline_seconds(
    project: &Project,
    timeline: &Timeline,
    probe: &dyn Fn(&Path) -> Result<f64, DvdError>,
    kept: &dyn Fn(&Path) -> Option<u64>,
) -> Result<Played, DvdError> {
    let frame = frame_seconds(project);
    let mut seconds = 0.0_f64;
    let mut encoded = 0.0_f64;
    let mut kept_bytes = 0u64;
    let mut black = Vec::new();
    let mut kept_mpeg2 = None;
    // (The frames of the title so far as the build counts them, each clip's whole: a gap's black is from there, and the
    // black after the video from where the last clip's pictures end.)
    let mut frames = 0.0_f64;
    let title = Title::of(project, timeline);
    for (clip, video) in timeline.videos().into_iter().enumerate() {
        let path = asset_path(project, video)?;
        let path: &Path = &path;
        // (M6.1650: the black of sound alone that a title the Blu-ray build encodes was given is not written.)
        let whole = match super::built_black_seconds(path) {
            Some(seconds) => seconds,
            None => positive_seconds(probe(path)?)?,
        };
        let trim = timeline.video_trim(clip);
        let start = (f64::from(trim.start) * frame).min(whole);
        let end = trim
            .end
            .map_or(whole, |end| (f64::from(end) * frame).clamp(start, whole));
        // (M6.1368: a still trimmed to nothing is a frame of its picture, as the build makes it.)
        let end = if super::is_still(project, video) {
            start + f64::from(super::still_frames(trim)) * frame
        } else {
            end
        };
        let gap = f64::from(timeline.video_gap(clip)) * frame;
        let from = seconds;
        seconds += end - start + gap;
        let before = frames;
        frames += f64::from(timeline.video_gap(clip));
        if gap > 0.0 {
            black.push((before * frame, frames * frame));
        }
        frames += ((end - start) / frame).round();
        if super::is_built_black(path) {
            black.push((from + gap, seconds));
            continue;
        }
        // A clip encoded at a bit rate of its own (M6.251) takes that much, whatever is left for the others.
        let fixed = super::fixed_video_bitrate(project, video);
        match (kept(path).filter(|_| title.keeps(project, path)), fixed) {
            (None, Some(rate)) => {
                // `as` saturates; the bytes of a clip.
                let bytes = ((end - start) * f64::from(rate) / 8.0).round() as u64;
                kept_bytes = kept_bytes.saturating_add(bytes);
            }
            (Some(bytes), _) => {
                // A trimmed clip keeps its part of the file (cut at key pictures: about this much).
                let share = ((end - start) / whole).clamp(0.0, 1.0);
                // `as` saturates; a share of a file's size.
                let bytes = (bytes as f64 * share).round() as u64;
                kept_bytes = kept_bytes.saturating_add(bytes);
                let format = crate::BdVideoFormat::of_path(project, path);
                kept_mpeg2 = Some(format.is_some_and(|format| crate::mpeg2_fits_bd(path, format)));
            }
            (None, None) => encoded += end - start,
        }
    }
    // M6.1344: and the black after its video, to the end of its sound (the frame the title ends at).
    let after = super::black_seconds(project, timeline);
    if timeline.is_sound_only() && after > 0.0 {
        black.push((0.0, after));
    } else if let Some((_, end)) = super::black_after_video(project, timeline) {
        black.push((seconds, f64::from(end) * frame));
    }
    seconds += after;
    Ok(Played {
        seconds: positive_seconds(seconds)?,
        encoded,
        kept_bytes,
        black,
        after,
        kept_mpeg2,
    })
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::clips_over_room;
    use super::{HdBudget, hd_budget_with_probe};
    use crate::DvdError;
    use disccraft_project::{BdCodec, BdVideo, Capacity, ClipTrim, DiscKind, Project};
    use std::path::Path;

    /// A Blu-ray project in `video` with one timeline of `movie.mp4`.
    fn project(video: BdVideo) -> Result<Project, Box<dyn std::error::Error>> {
        let mut project = Project::default();
        project.settings.kind = DiscKind::BluRay;
        project.settings.capacity = Capacity::Bd25;
        project.settings.bd_video = video;
        let movie = project.add_asset(Path::new("movie.mp4"))?;
        let _ = project.add_timeline(movie, None)?;
        Ok(project)
    }

    /// A title whose own H.264 goes on the disc is not encoded: it takes its file's size, and the rest of the
    /// disc is what the other titles' bitrate is fitted to.
    #[test]
    fn video_kept_as_it_is_counts_by_its_size() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = project(BdVideo::Hd1080i59)?;
        let kept = project.add_asset(Path::new("kept.mkv"))?;
        let _ = project.add_timeline(kept, None)?;
        let probe = |_path: &Path| Ok::<f64, DvdError>(3600.0);
        let size = |path: &Path| path.ends_with("kept.mkv").then_some(15_000_000_000_u64);
        let budget = super::hd_budget_with(&project, &probe, &size)?.ok_or("no budget")?;
        // Only movie.mp4's hour is encoded.
        assert!((budget.video_seconds - 3600.0).abs() < 1e-6, "{budget:?}");
        assert!((budget.passthrough_bits - 120e9).abs() < 1.0);
        // 15 GB of the 25 are taken: the other hour no longer gets the usual 25 Mbps.
        assert!(
            budget.target_kbps < 25_000 && budget.target_kbps >= 15_000,
            "{budget:?}"
        );
        assert!(budget.estimated_bytes() > 15_000_000_000);
        assert!(budget.estimated_bytes() <= Capacity::Bd25.bytes());
        // A trimmed clip keeps its part of the file (M10.21): the second half hour is half the bytes.
        let second = *project.timelines.keys().nth(1).ok_or("no timeline")?;
        let timeline = project.timelines.get_mut(&second).ok_or("no timeline")?;
        timeline.video_trims = vec![ClipTrim {
            start: 53_946,
            end: None,
        }];
        let budget = super::hd_budget_with(&project, &probe, &size)?.ok_or("no budget")?;
        assert!(
            (budget.passthrough_bits - 60e9).abs() < 60e9 * 1e-4,
            "{budget:?}"
        );
        // M6.990: cut in two it is still all the title has, and both parts are kept; with a minute left out between
        // them they are two clips, and H.264 does not join the MPEG-2 of a 1080i title.
        let timeline = project.timelines.get_mut(&second).ok_or("no timeline")?;
        timeline.more_video = vec![kept];
        for (from, bits) in [(53_946, 120e9), (55_744, 0.0)] {
            let timeline = project.timelines.get_mut(&second).ok_or("no timeline")?;
            timeline.video_trims = vec![
                ClipTrim {
                    start: 0,
                    end: Some(53_946),
                },
                ClipTrim {
                    start: from,
                    end: None,
                },
            ];
            let budget = super::hd_budget_with(&project, &probe, &size)?.ok_or("no budget")?;
            assert!(
                (budget.passthrough_bits - bits).abs() < 1e6,
                "{from}: {budget:?}"
            );
        }
        Ok(())
    }

    /// M6.1368: a still trimmed to nothing is a frame of its picture on the disc, not a title of no length.
    #[test]
    fn a_still_trimmed_to_nothing_is_a_frame() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = project(BdVideo::Hd1080p23)?;
        for asset in project.assets.values_mut() {
            asset.kind = disccraft_project::AssetKind::Image;
        }
        let trims = [((9, 3), 1.0), ((0, 90), 90.0), ((10, 90), 80.0)];
        for ((start, end), frames) in trims {
            for timeline in project.timelines.values_mut() {
                let end = Some(end);
                timeline.video_trims = vec![ClipTrim { start, end }];
            }
            let probe = |_path: &Path| Ok::<f64, DvdError>(3600.0);
            let budget = super::hd_budget_with(&project, &probe, &|_| None)?.ok_or("no budget")?;
            let seconds = frames * 1001.0 / 30_000.0;
            assert!((budget.video_seconds - seconds).abs() < 1e-6, "{budget:?}");
        }
        Ok(())
    }

    /// M6.251: a clip encoded at a bit rate of its own takes that much of the disc, and is not shared out.
    #[test]
    fn an_assets_own_bit_rate_counts_as_bytes() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = project(BdVideo::Hd1080p23)?;
        let own = project.add_asset(Path::new("own.mp4"))?;
        let _ = project.add_timeline(own, None)?;
        let probe = |_path: &Path| Ok::<f64, DvdError>(3600.0);
        let size = |_path: &Path| None::<u64>;
        let both = super::hd_budget_with(&project, &probe, &size)?.ok_or("no budget")?;
        assert!((both.video_seconds - 7200.0).abs() < 1e-6, "{both:?}");
        // M6.307: a Blu-ray's own setting (the DVD one does not count on a Blu-ray).
        project.set_asset_transcode(own, Some(9_000))?;
        let dvd_only = super::hd_budget_with(&project, &probe, &size)?.ok_or("no budget")?;
        assert!(
            (dvd_only.video_seconds - 7200.0).abs() < 1e-6,
            "{dvd_only:?}"
        );
        if let Some(asset) = project.assets.get_mut(&own) {
            asset.bluray_transcode = Some(disccraft_project::BlurayTranscode {
                kbps: 30_000,
                max_kbps: 30_000,
                preset: String::new(),
                quality: disccraft_project::BEST_QUALITY,
                mode: disccraft_project::TranscodeMode::Vbr,
            });
        }
        let budget = super::hd_budget_with(&project, &probe, &size)?.ok_or("no budget")?;
        assert!((budget.video_seconds - 3600.0).abs() < 1e-6, "{budget:?}");
        // An hour at 30 Mbit/s.
        assert!((budget.passthrough_bits - 108e9).abs() < 1e6, "{budget:?}");
        assert!(budget.target_kbps <= both.target_kbps, "{budget:?}");
        Ok(())
    }

    fn budget(project: &Project, seconds: f64) -> Result<Option<HdBudget>, DvdError> {
        hd_budget_with_probe(project, &|_path: &Path| Ok::<f64, DvdError>(seconds))
    }

    /// M6.325: a title in a format of its own of the other codec (1080i MPEG-2 on a 1080p H.264 disc) counts as
    /// it takes at that codec's usual rate, and its rates are that codec's scaled as the budget's are.
    #[test]
    fn a_title_in_another_codec_counts_at_its_rate() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = project(BdVideo::Hd1080p23)?;
        let probe = |_path: &Path| Ok::<f64, DvdError>(3600.0);
        let size = |_path: &Path| None::<u64>;
        let alone = super::hd_budget_with(&project, &probe, &size)?.ok_or("no budget")?;
        // An hour alone on a BD-25 has room: raised to the caps (M6.377).
        let own = BdVideo::Hd1080p23;
        assert_eq!(alone.rates_for(own, false), (25_000, 40_000));
        assert_eq!(alone.rates_for(own, true), (32_000, 40_000));
        // M6.1414: an SD title of the disc takes less of it.
        let sd = BdVideo::Sd576i;
        assert_eq!(alone.rates_for(sd, false), (12_500, 20_000));
        assert_eq!(alone.rates_for(sd, true), (9_000, 9_800));
        let interlaced = project.add_asset(Path::new("interlaced.mp4"))?;
        let _ = project.add_timeline(interlaced, None)?;
        if let Some(asset) = project.assets.get_mut(&interlaced) {
            asset.bluray_video = Some(BdVideo::Hd1080i59);
        }
        let mixed = super::hd_budget_with(&project, &probe, &size)?.ok_or("no budget")?;
        // The MPEG-2 hour counts as 25/12 of an hour of H.264.
        assert!(
            (mixed.video_seconds - 3600.0 * (1.0 + 25.0 / 12.0)).abs() < 1e-6,
            "{mixed:?}"
        );
        assert!(!mixed.mpeg2);
        // Fitted: both codecs' rates come down together.
        let mut tight = project.clone();
        tight.settings.capacity = Capacity::Bd25;
        let long = |_path: &Path| Ok::<f64, DvdError>(3.0 * 3600.0);
        let fitted = super::hd_budget_with(&tight, &long, &size)?.ok_or("no budget")?;
        let (h264, _) = fitted.rates_for(own, false);
        let (mpeg2, peak) = fitted.rates_for(own, true);
        assert!(h264 < 12_000 && mpeg2 < 25_000, "{fitted:?}");
        assert!(mpeg2 >= h264 * 2 - super::STEP_KBPS, "{h264} {mpeg2}");
        assert_eq!(mpeg2 % super::STEP_KBPS, 0);
        assert!(peak >= mpeg2);
        Ok(())
    }

    /// M12.28: with the disc's codec set to H.264, 1080i is budgeted at H.264's rates (and a 1080i title on a
    /// 1080p disc counts as H.264, not at MPEG-2's rate).
    #[test]
    fn the_disc_codec_chooses_the_rates_of_1080i() -> Result<(), Box<dyn std::error::Error>> {
        let mut interlaced = project(BdVideo::Hd1080i59)?;
        interlaced.settings.bd_codec = disccraft_project::BdCodec::H264;
        let h264 = budget(&interlaced, 3600.0)?.ok_or("no budget")?;
        assert!(!h264.mpeg2, "{h264:?}");
        assert_eq!((h264.target_kbps, h264.max_kbps), (25_000, 40_000));
        assert_eq!(h264.rates_for(BdVideo::Hd1080i59, false), (25_000, 40_000));
        assert!((h264.video_seconds - 3600.0).abs() < 1e-6, "{h264:?}");
        // The same hour as MPEG-2 (the automatic choice) takes MPEG-2's rate.
        let mpeg2 = budget(&project(BdVideo::Hd1080i59)?, 3600.0)?.ok_or("no budget")?;
        assert!(mpeg2.mpeg2);
        let mut mixed = project(BdVideo::Hd1080p23)?;
        mixed.settings.bd_codec = disccraft_project::BdCodec::H264;
        let asset = mixed.add_asset(Path::new("interlaced.mp4"))?;
        let _ = mixed.add_timeline(asset, None)?;
        if let Some(asset) = mixed.assets.get_mut(&asset) {
            asset.bluray_video = Some(BdVideo::Hd1080i59);
        }
        let size = |_path: &Path| None::<u64>;
        let probe = |_path: &Path| Ok::<f64, DvdError>(3600.0);
        let budget = super::hd_budget_with(&mixed, &probe, &size)?.ok_or("no budget")?;
        // Two hours of H.264, not one and 25/12.
        assert!(
            (budget.video_seconds - 2.0 * 3600.0).abs() < 1e-6,
            "{budget:?}"
        );
        Ok(())
    }

    /// M10.39: MPEG-2 for the progressive formats too: the disc's codec set to MPEG-2 budgets 1080p at MPEG-2's
    /// rates, and a title whose video has a codec of its own counts at that codec's rate.
    #[test]
    fn mpeg2_is_budgeted_for_any_format() -> Result<(), Box<dyn std::error::Error>> {
        let mut progressive = project(BdVideo::Hd1080p23)?;
        progressive.settings.bd_codec = disccraft_project::BdCodec::Mpeg2;
        let mpeg2 = budget(&progressive, 3600.0)?.ok_or("no budget")?;
        assert!(mpeg2.mpeg2, "{mpeg2:?}");
        let rates = mpeg2.rates_for(BdVideo::Hd1080p23, true);
        assert_eq!(rates, (mpeg2.target_kbps, mpeg2.max_kbps));
        let mut mixed = project(BdVideo::Hd720p59)?;
        let asset = mixed.add_asset(Path::new("own.mp4"))?;
        let _ = mixed.add_timeline(asset, None)?;
        if let Some(asset) = mixed.assets.get_mut(&asset) {
            asset.bluray_codec = Some(disccraft_project::BdCodec::Mpeg2);
        }
        assert!(mixed.asset_bd_mpeg2(asset));
        let size = |_path: &Path| None::<u64>;
        let probe = |_path: &Path| Ok::<f64, DvdError>(3600.0);
        let budget = super::hd_budget_with(&mixed, &probe, &size)?.ok_or("no budget")?;
        assert!(!budget.mpeg2);
        // One hour of H.264 and one of MPEG-2 (25/12 of an hour of H.264).
        assert!(
            (budget.video_seconds - 3600.0 * (1.0 + 25.0 / 12.0)).abs() < 1e-6,
            "{budget:?}"
        );
        Ok(())
    }

    #[test]
    fn only_an_hd_blu_ray_has_an_hd_budget() -> Result<(), Box<dyn std::error::Error>> {
        assert_eq!(budget(&project(BdVideo::Sd)?, 60.0)?, None);
        let mut dvd = project(BdVideo::Hd1080p23)?;
        dvd.settings.kind = DiscKind::Dvd;
        assert_eq!(budget(&dvd, 60.0)?, None);
        Ok(())
    }

    /// M6.377: titles with room to spare are raised, up to the codec's cap (the peak twice the target, at most
    /// 40 Mbit/s), planning with 95 % of the room; between the usual rate and the cap, as far as the room goes.
    #[test]
    fn titles_with_room_get_a_raised_bitrate() -> Result<(), Box<dyn std::error::Error>> {
        // An hour on a BD-25: room for about 51 Mbps.
        let h264 = budget(&project(BdVideo::Hd1080p23)?, 3600.0)?.ok_or("no budget")?;
        assert_eq!((h264.target_kbps, h264.max_kbps), (25_000, 40_000));
        let mpeg2 = budget(&project(BdVideo::Hd1080i59)?, 3600.0)?.ok_or("no budget")?;
        assert_eq!((mpeg2.target_kbps, mpeg2.max_kbps), (32_000, 40_000));
        // Video and the AC-3 soundtrack (192 kbit/s), with the transport stream's overhead.
        let expected = hour_of_1080i_bytes(32_000.0);
        assert!(mpeg2.estimated_bytes().abs_diff(expected) <= 1, "{mpeg2:?}");
        assert!(mpeg2.estimated_bytes() < Capacity::Bd25.bytes());
        // Three and a half hours of 1080i on a BD-50: room for about 29 Mbps, 95 % of it.
        let mut bd50 = project(BdVideo::Hd1080i59)?;
        bd50.settings.capacity = Capacity::Bd50;
        let between = budget(&bd50, 3.5 * 3600.0)?.ok_or("no budget")?;
        assert!(
            (25_500..32_000).contains(&between.target_kbps),
            "{between:?}"
        );
        assert_eq!(between.target_kbps % 500, 0);
        assert!(between.estimated_bytes() <= Capacity::Bd50.bytes() / 100 * 96);
        Ok(())
    }

    /// `seconds` of silence at `path`: LPCM of 24 bits.
    pub(in crate::prepare) fn wav(
        path: &Path,
        (channels, rate): (u16, u32),
        seconds: u32,
    ) -> std::io::Result<std::path::PathBuf> {
        let block = channels * 3;
        let mut head = [b"RIFF", &[0xFF; 4][..], b"WAVEfmt "].concat();
        head.extend(40_u32.to_le_bytes());
        head.extend([0xFFFE, channels].map(u16::to_le_bytes).as_flattened());
        head.extend(
            [rate, rate * u32::from(block)]
                .map(u32::to_le_bytes)
                .as_flattened(),
        );
        head.extend([block, 24, 22, 24].map(u16::to_le_bytes).as_flattened());
        head.extend(if channels == 6 { 0x3F_u32 } else { 3 }.to_le_bytes());
        head.extend([
            1, 0, 0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0xAA, 0, 0x38, 0x9B, 0x71,
        ]);
        head.extend(
            [
                b"data",
                &(u32::from(block) * rate * seconds).to_le_bytes()[..],
            ]
            .concat(),
        );
        head.resize(
            head.len() + usize::from(block) * (rate * seconds) as usize,
            0,
        );
        std::fs::write(path, head)?;
        Ok(path.to_path_buf())
    }

    /// M6.857: the video's peak and the sound go into the transport stream with what their packets leave empty: 5.1 at 96
    /// kHz and 24 bits took the stream's whole rate with a peak of 32.2 Mbit/s, and the build stopped at late packets.
    /// M6.1402: and the peak is no more than the multiplexer leaves, less a hundredth for the pictures' packets: it was the
    /// first of the two (31,626 and 17,802), and the first of them is more than the multiplexer has (31,618).
    #[test]
    fn much_sound_leaves_the_video_what_its_packets_do() -> Result<(), Box<dyn std::error::Error>> {
        let dir = disccraft_test_support::TempDir::new("hd-budget-sound")?;
        let wav = |channels: u16, rate: u32, name: &str| wav(&dir.join(name), (channels, rate), 1);
        // (What is said to have room is what the multiplexer counts with: here 8 kbit/s less than the encoder's own room, and
        // 4 more. A chosen rate up to the encoder's own is not said, M6.1059.)
        for (channels, rate, (peak, own), room) in [
            (6, 96_000, (31_302, 31_626), Some(31_618)),
            (6, 192_000, (17_624, 17_802), Some(17_806)),
            (2, 48_000, (40_000, 40_000), None),
        ] {
            let mut project = project(BdVideo::Hd1080i59)?;
            let sound =
                project.add_asset(&wav(channels, rate, &format!("{channels}-{rate}.wav"))?)?;
            let movie = project.add_asset(Path::new("with-sound.mp4"))?;
            let title = project.add_timeline(movie, None)?;
            let title = project.timeline_mut(title).ok_or("no timeline")?;
            title.audio.push(disccraft_project::AudioTrack::of(sound));
            let budget = budget(&project, 600.0)?.ok_or("no budget")?;
            assert_eq!(budget.max_kbps, peak, "{channels} {rate}: {budget:?}");
            assert!(budget.target_kbps <= peak, "{budget:?}");
            // M6.909: a bit rate chosen for the clip is not lowered, so one over that room is said.
            assert_eq!(clips_over_room(&project), []);
            if let Some(room) = room {
                assert_eq!(peak, room.min(own) - room.min(own) / 100);
            }
            let most = own.max(room.unwrap_or(0));
            for (kbps, over) in [(peak, None), (most, None), (most + 1, room)] {
                let movie = project.assets.get_mut(&movie).ok_or("no movie")?;
                movie.bluray_transcode = Some(disccraft_project::BlurayTranscode {
                    kbps,
                    max_kbps: 40_000,
                    preset: String::new(),
                    quality: disccraft_project::BEST_QUALITY,
                    mode: disccraft_project::TranscodeMode::Vbr,
                });
                let found = clips_over_room(&project);
                let rooms: Vec<u32> = found.iter().map(|found| found.room_kbps).collect();
                assert_eq!(rooms, Vec::from_iter(over), "{kbps}");
            }
        }
        Ok(())
    }

    /// M6.1408: the peak of what DiscCraft converts at a rate it works out leaves room for subtitles that come thick and fast
    /// for long (four tracks every half second: 2.6 Mbit/s of 1080's), as the multiplexer sends them; subtitles now and then
    /// (and one track every half second for a few seconds) leave it as it was beside the sound. A title of 1080i MPEG-2, and
    /// of H.264, whose player has three times the buffer.
    #[test]
    fn subtitles_that_come_thick_and_fast_lower_the_peak() -> Result<(), Box<dyn std::error::Error>>
    {
        let dir = disccraft_test_support::TempDir::new("hd-budget-subtitles")?;
        let wav = wav(&dir.join("large.wav"), (6, 96_000), 1)?;
        for (codec, most) in [(BdCodec::Mpeg2, 29_500), (BdCodec::H264, 29_800)] {
            let mut peaks = Vec::new();
            for (tracks, count, every) in [(0, 0, 1), (1, 10, 6), (1, 10, 1), (4, 40, 1)] {
                let mut project = project(BdVideo::Hd1080i59)?;
                project.settings.bd_codec = codec;
                let sound = project.add_asset(&wav)?;
                let movie = project.add_asset(Path::new("with-sound.mp4"))?;
                let title = project.add_timeline(movie, None)?;
                let timeline = project.timeline_mut(title).ok_or("no timeline")?;
                timeline
                    .audio
                    .push(disccraft_project::AudioTrack::of(sound));
                crate::subtitle_load::give_subtitles(&mut project, title, tracks, (count, every))?;
                peaks.push(budget(&project, 600.0)?.ok_or("no budget")?.max_kbps);
            }
            let [none, now_and_then, few, thick] = peaks[..] else {
                return Err("four".into());
            };
            assert_eq!(
                [none, now_and_then, few],
                [31_302; 3],
                "{codec:?} {peaks:?}"
            );
            assert!((20_000..most).contains(&thick), "{codec:?} {peaks:?}");
        }
        Ok(())
    }

    #[test]
    fn long_titles_get_a_bitrate_that_fits() -> Result<(), Box<dyn std::error::Error>> {
        // Three hours of 1080i would be 35 GB at 25 Mbps: more than a BD-25.
        let project_1080i = project(BdVideo::Hd1080i59)?;
        let fitted = budget(&project_1080i, 3.0 * 3600.0)?.ok_or("no budget")?;
        assert!(
            fitted.target_kbps < 25_000 && fitted.target_kbps >= 16_000,
            "{fitted:?}"
        );
        assert_eq!(fitted.target_kbps % 500, 0);
        assert!(fitted.max_kbps >= fitted.target_kbps);
        // Inside the 96 % of the disc the budget plans with.
        assert!(fitted.estimated_bytes() <= Capacity::Bd25.bytes() / 100 * 96);
        // The same three hours fit a BD-50 above the usual rate (M6.377: raised to the cap).
        let mut bd50 = project_1080i;
        bd50.settings.capacity = Capacity::Bd50;
        assert_eq!(
            budget(&bd50, 3.0 * 3600.0)?.map(|budget| budget.target_kbps),
            Some(32_000)
        );
        Ok(())
    }

    #[test]
    fn titles_too_long_for_the_disc_are_refused() -> Result<(), Box<dyn std::error::Error>> {
        // Eight hours of 1080i on a BD-25 would need less than 8 Mbps.
        let error = budget(&project(BdVideo::Hd1080i59)?, 8.0 * 3600.0);
        assert!(
            matches!(&error, Err(DvdError::Invalid(text)) if text.contains("too long")),
            "{error:?}"
        );
        // H.264 goes lower: the same eight hours fit.
        let h264 = budget(&project(BdVideo::Hd1080p23)?, 8.0 * 3600.0)?.ok_or("no budget")?;
        assert!((3_000..12_000).contains(&h264.target_kbps), "{h264:?}");
        Ok(())
    }

    /// M6.1650: the gap is black, which the build makes in the title's coding and which takes far less than video at
    /// the title's rate: it was counted as that (30 frames of 1080i: 4 MB at 32 Mbit/s).
    #[test]
    fn trims_and_gaps_count() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = project(BdVideo::Hd1080i59)?;
        let id = *project.timelines.keys().next().ok_or("no timeline")?;
        // 100 s of the 3600 s clip (frames 300 to 3297 of 29.97), after 30 frames of black.
        let timeline = project.timeline_mut(id).ok_or("no timeline")?;
        timeline.video_trims = vec![ClipTrim {
            start: 300,
            end: Some(3297),
        }];
        timeline.video_gaps = vec![30];
        let with_gap = budget(&project, 3600.0)?.ok_or("no budget")?;
        let expected = f64::from(3297 - 300) * 1001.0 / 30_000.0;
        assert!(
            (with_gap.video_seconds - expected).abs() < 1e-6,
            "{with_gap:?}"
        );
        assert_eq!(with_gap.timelines.len(), 1);
        project.timeline_mut(id).ok_or("no timeline")?.video_gaps = Vec::new();
        let without = budget(&project, 3600.0)?.ok_or("no budget")?;
        assert!(
            (without.video_seconds - expected).abs() < 1e-6,
            "{without:?}"
        );
        // (Its black, two I pictures of 43 KB (a group is 28 pictures) and 28 of less than a kilobyte, each in packets of
        // its own, and a second of the tables and of the sound's packets.)
        let black = with_gap.wrap_bytes - without.wrap_bytes;
        assert!((60_000.0..160_000.0).contains(&black), "{black}");
        Ok(())
    }

    /// The disc usage of an HD Blu-ray is its HD video's, whatever the sources would take on a DVD.
    #[test]
    fn the_estimate_of_an_hd_blu_ray_uses_the_hd_bitrate() -> Result<(), Box<dyn std::error::Error>>
    {
        let project = project(BdVideo::Hd1080i59)?;
        let probe = |_path: &Path| Ok::<f64, DvdError>(3600.0);
        let estimate = crate::prepare::estimate_with_probe(&project, &probe)?;
        assert_eq!(estimate.video_bitrate, 32_000_000);
        assert_eq!(estimate.capacity_bytes, Capacity::Bd25.bytes());
        let expected = hour_of_1080i_bytes(32_000.0);
        assert!(
            estimate.estimated_bytes.abs_diff(expected) <= 1,
            "{estimate:?}"
        );
        assert_eq!(
            estimate.timelines.first().map(|(_, bytes)| *bytes),
            Some(estimate.estimated_bytes)
        );
        Ok(())
    }

    /// What an hour of 1080i59.94 MPEG-2 at `kbps` with an AC-3 stereo soundtrack takes (M6.1423): the video as the encoder
    /// makes it (0.5 % more) and the sound in 192-byte packets of 184 bytes, the tables and the clock (45 packets a second
    /// and the clip's map), each picture's PES packet, each Dolby Digital frame in five packets (960 bytes for 768), and
    /// what the clip takes besides.
    fn hour_of_1080i_bytes(kbps: f64) -> u64 {
        let streams = 3600.0 * (kbps * 1000.0 * 1.005 + 192_000.0) / 8.0 * 192.0 / 184.0;
        let pictures = 30_000.0 / 1001.0 * 120.0 * 192.0 / 184.0;
        let sound = 31.25 * 960.0 - 24_000.0 * 192.0 / 184.0;
        let wrap = 3600.0 * (45.0 * 192.0 + 16.0 + pictures + sound) + 24_000.0;
        // `as` saturates; bytes of a disc.
        (streams + wrap) as u64
    }

    /// M6.1423: the titles' transport streams are counted as they came out (the CLI's discs of 12 and 36 seconds of
    /// 1080p23.976, 1080i59.94 and 720p59.94 H.264 of noise, of a crowd and of soft colours, and of 1080i59.94 MPEG-2, with a
    /// Dolby Digital stereo soundtrack; with the hardware encoder in one pass too): no less, and no more than 2 % over (the
    /// soft colours, which the encoder makes under its target, 2.5 %; M6.1425: the hardware encoder, whose stream made
    /// again for being over comes out up to 3 % under its target, 4.5 %). They were counted as 4 % more than the streams:
    /// 0.6 to 4.9 % too few (at 3 Mbit/s, 4.8 %). M6.1425: the hardware encoder's discs as they come out since its
    /// streams over their targets are made again (the first, third and fourth 2.7 %, 3.8 % and 3.3 % over before, its
    /// stream of five clips one after another 16 %).
    #[test]
    fn a_titles_transport_stream_is_counted_as_it_came_out() {
        let p24 = 24_000.0 / 1001.0;
        let i60 = 30_000.0 / 1001.0;
        let p60 = 60_000.0 / 1001.0;
        // Seconds, pictures a second, kbit/s, the encoder's share, the bytes of the disc's BDMV folder, and how far over
        // they may be counted.
        let (soft, card) = (super::SOFTWARE_OVER, super::HARDWARE_OVER);
        let came_out = [
            (11.970, p24, 3_000, soft, 5_218_200, 1.02),
            (11.970, p24, 6_000, soft, 9_906_072, 1.02),
            (35.994, p24, 6_000, soft, 29_763_984, 1.02),
            (11.970, p24, 18_000, soft, 28_676_008, 1.02),
            (8.342, p24, 12_000, soft, 13_451_000, 1.02),
            (11.979, i60, 12_000, soft, 19_263_376, 1.02),
            (11.995, p60, 8_000, soft, 13_082_488, 1.02),
            (11.979, i60, 25_000, soft, 39_581_664, 1.02),
            (11.970, p24, 6_000, soft, 9_697_040, 1.025),
            (11.970, p24, 6_000, card, 9_801_488, 1.045),
            (35.994, p24, 6_000, card, 29_898_800, 1.045),
            (11.970, p24, 18_000, card, 28_049_184, 1.045),
            (11.979, i60, 12_000, card, 19_035_920, 1.045),
            (11.979, i60, 12_000, card, 18_710_288, 1.045),
        ];
        for (seconds, pictures, kbps, over, real, most) in came_out {
            let sound = super::SoundRate::steady(super::AC3_STEREO_BITRATE);
            let wrap = super::title_wrap(seconds, pictures, &[sound]);
            let sound_bits = f64::from(super::AC3_STEREO_BITRATE) * seconds;
            let counted = super::on_disc_bytes((seconds * over, sound_bits, wrap), kbps);
            let before = (seconds * f64::from(kbps) * 1000.0 + sound_bits) / 8.0 * 1.04;
            let real = real as f64;
            // (The hardware encoder's streams made again come out under their targets: as few or more.)
            assert!(before < real || over == card, "{seconds} {kbps}: {before}");
            assert!(
                counted >= real,
                "{seconds} {kbps} {over}: {counted} < {real}"
            );
            assert!(
                counted <= real * most,
                "{seconds} {kbps} {over}: {counted} > {real}"
            );
        }
    }

    /// M6.1478: Dolby Digital whose file is a frame longer than its title (as `SoundRate::of_file` counts six seconds of 640
    /// kbit/s) is wrapped as Dolby Digital: it was counted as LPCM, 31 kB a second (184,873 bytes in all) where its frames
    /// take 522 bytes a second. LPCM stays LPCM.
    #[test]
    fn dolby_digital_a_little_longer_than_its_title_is_wrapped_as_dolby_digital() {
        let seconds = 5.964;
        let steady = super::sound_wrap(super::SoundRate::steady(640_000), seconds);
        assert!((3_000.0..3_200.0).contains(&steady), "{steady}");
        let longer = super::SoundRate {
            playing: 645_548,
            average: 645_548,
            packed: 640_000,
            empty: 0,
        };
        let wrap = super::sound_wrap(longer, seconds);
        assert!(
            wrap >= steady && wrap < steady * 1.01,
            "{wrap} against {steady}"
        );
        let lpcm = super::sound_wrap(super::SoundRate::steady(768_000), seconds);
        assert!(lpcm > 50_000.0, "{lpcm}");
    }

    /// M6.1423: a full disc keeps the rate it was fitted with where its titles fit it as their transport streams come out:
    /// 8 h 17 min of 1080p23.976 at 6 Mbit/s with a Dolby Digital soundtrack on a BD-25, and 4 h 23 min at 11.5 (M6.1425: with
    /// the hardware encoder too, whose streams are no more than 1 % over: M6.1423 lowered it to 11). With five
    /// soundtracks the rate is lowered to the step at which they fit, and at the lowest
    /// rate (16 hours) the estimate says the disc is too small: they came out larger than the blank.
    #[test]
    fn a_full_disc_keeps_its_rate_where_its_streams_fit() -> Result<(), Box<dyn std::error::Error>>
    {
        let project = project(BdVideo::Hd1080p23)?;
        let capacity = Capacity::Bd25.bytes();
        for (seconds, kbps) in [(29_845.0, 6_000), (15_800.0, 11_500)] {
            let fitted = budget(&project, seconds)?.ok_or("no budget")?;
            assert_eq!(fitted.target_kbps, kbps, "{fitted:?}");
            assert!(fitted.estimated_bytes() <= capacity, "{fitted:?}");
            assert!(fitted.estimated_bytes() > capacity / 100 * 97, "{fitted:?}");
        }
        let pictures = 24_000.0 / 1001.0;
        let sound = super::SoundRate::steady(super::AC3_STEREO_BITRATE);
        let sizes = |seconds: f64, sounds: usize, over: f64| {
            let wrap = super::title_wrap(seconds, pictures, &vec![sound; sounds]);
            let bits = f64::from(super::AC3_STEREO_BITRATE) * seconds * sounds as f64;
            (seconds * over, bits, wrap)
        };
        let fit = |sizes, target| {
            super::within_disc(&project, Default::default(), sizes, (target, 3_000))
        };
        assert_eq!(
            fit(sizes(15_800.0, 1, super::SOFTWARE_OVER), 11_500)?,
            11_500
        );
        assert_eq!(
            fit(sizes(15_800.0, 1, super::HARDWARE_OVER), 11_500)?,
            11_500
        );
        assert_eq!(fit(sizes(29_845.0, 1, super::SOFTWARE_OVER), 6_000)?, 6_000);
        // (Five soundtracks of 192 kbit/s fit the 96 % with 4 % more at 6 Mbit/s for 7 h 22 min.)
        assert_eq!(fit(sizes(26_552.0, 5, super::SOFTWARE_OVER), 6_000)?, 5_500);
        let lowest = budget(&project, 57_895.0)?.ok_or("no budget")?;
        assert_eq!(lowest.target_kbps, 3_000, "{lowest:?}");
        assert!(lowest.estimated_bytes() > capacity, "{lowest:?}");
        Ok(())
    }
}
