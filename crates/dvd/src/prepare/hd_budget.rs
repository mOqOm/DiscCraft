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
/// M6.1720: what HD MPEG-2 encoded at a constant rate (CBR, or a peak no higher than its target) makes more than its rate
/// however short it is: as much as its buffer holds at most (MP@HL's VBV, 9,781,248 bits). Of noise, a clip of 720p came out
/// 0.79 to 1.10 MB more than its rate at 15 and 25 Mbit/s, of 0.5 to 12 s (1.07 to 1.10 MB from 2 s; an SD title's MPEG-2
/// up to 0.18 MB more, at most its buffer's [`super::CONSTANT_START_BITS`]; at a peak above the target, both 0.2 % at most of
/// 2 s or more).
const HD_CONSTANT_START_BITS: f64 = 9_781_248.0;
/// M6.1737: what the groups of pictures that the build encodes again around a chapter of a title it encodes add to the
/// title (`disccraft_bd`'s chapter groups, M6.877: a group starts on the chapter, an I picture where there was a P or a B
/// picture, in a tenth more than they took), seconds of its video at its rate: of H.264 and of MPEG-2. Of 42 seconds of
/// natural footage (SVT's open clips) in 1080p, 0.44 to 0.50 seconds a chapter at 3 Mbit/s, 0.42 to 0.43 at 4.5, 0.35 to
/// 0.41 at 6, 0.33 to 0.35 at 9 and 0.32 to 0.36 at 15 (in the middle of a scene and on a cut); of its MPEG-2, 0.25 to 0.29
/// in 1080i (at 8.3 to 15.5 Mbit/s) and 0.15 to 0.21 in SD (at 2.5 and 4); of a little noise over a moving picture, 0.13 at
/// 3. Busy noise takes more (1.15 at 3 Mbit/s, 0.52 at 6). They were not counted: a disc its titles nearly filled came out
/// larger than its estimate, and a small one larger than the disc (those 42 seconds with five chapters, by 24 kB at 3
/// Mbit/s and 67 kB at 9).
const CHAPTER_SECONDS: (f64, f64) = (0.5, 0.3);
/// M6.1755: the same of a clip encoded at a constant rate of its own ([`constant_own`]), of H.264 and of MPEG-2: its encode
/// keeps to its rate, and the groups encoded again are given no more than a player's buffer leaves them, so they add little
/// or take less. Of the same natural footage (in 1080p, and made 720p59.94, 1080i and SD), four to ten chapters in the
/// middle of scenes and on cuts took -0.08 to 0.12 seconds each of H.264 at 4 to 40 Mbit/s (the most at 30 in 1080p; in SD,
/// 720p and 1080i no more than 0.04), and -0.63 to 0.04 of MPEG-2 at 4 to 25 (the most on cuts in SD at 4, and of a peak at
/// the target in 1080p at 15). They were counted as [`CHAPTER_SECONDS`]: a disc of such clips with chapters was estimated
/// larger than it came out by most of that, and the project check said that a disc that fits did not (M6.1754).
const CONSTANT_CHAPTER_SECONDS: (f64, f64) = (0.15, 0.05);
/// M6.1423: what the file system and the disc's navigation files are left of a Blu-ray besides the titles, the menus, the
/// subtitles and the ROM content, as a part of its capacity (as a DVD's, for its .IFO files and its file system).
const FILE_SYSTEM_SHARE: f64 = 0.002;
/// M6.1694: what the transport stream of a title takes besides what [`TABLES_BYTES`] and [`PICTURE_BYTES`] fit its rates
/// with, as its estimate counts it (the rates are fitted as before): its tables and its clock came out 48.4 packets a second
/// (11 of the PAT, 11 of the PMT and 26.4 of the PCR), 3.4 more than they count, and each picture's PES packet 107.9 bytes
/// of the stream, 17.3 less (720p59.94 and 1080p23.976, 1 to 126 clips). A 1080p23.976 title of 2 hours had an estimate 2.9
/// MB smaller than its stream; a 720p59.94 one 1 MB larger. Counted with some to spare: 4 packets more a second, 15 bytes
/// less a picture.
const TABLES_MORE: f64 = 4.0 * 192.0;
const PICTURE_LESS: f64 = 15.0;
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

/// A title's target, kilobits a second, of the `target` of its codec's HD titles, which it takes `share` parts in a thousand
/// of ([`share_per_mille`]).
fn shared_target(target: u32, share: u32, mpeg2: bool) -> u32 {
    if share == 1000 {
        return target;
    }
    let (floor, most, _) = if mpeg2 { SD_MPEG2_KBPS } else { SD_H264_KBPS };
    (target.saturating_mul(share) / 1000 / STEP_KBPS * STEP_KBPS).clamp(floor, most)
}

/// The target, kilobits a second, of a title of the disc's own kind of frame coded as `mpeg2` (else H.264), of a budget
/// whose titles are coded as `disc_mpeg2` at `target` beside `room_kbps` ([`HdBudget::room_kbps`]): that target, or for the
/// other codec its usual rate scaled as the budget's is, up to its codec's raised cap ([`HdBudget::full_rates_for`]).
fn full_target(target: u32, (disc_mpeg2, room_kbps): (bool, u32), mpeg2: bool) -> u32 {
    if mpeg2 == disc_mpeg2 {
        return target;
    }
    let (usual, _) = hd_default_kbps(mpeg2);
    let (disc_usual, _) = hd_default_kbps(disc_mpeg2);
    let floor = if mpeg2 {
        MPEG2_FLOOR_KBPS
    } else {
        H264_FLOOR_KBPS
    };
    let scaled = u64::from(target) * u64::from(usual) / u64::from(disc_usual.max(1));
    (u32::try_from(scaled).unwrap_or(usual) / STEP_KBPS * STEP_KBPS)
        .clamp(floor, raised_cap(mpeg2))
        .min(room_kbps.max(floor))
}

/// M6.1728: the target, kilobits a second, that the Blu-ray build encodes a title in `video` coded as `mpeg2` (else
/// H.264) at, of a budget whose titles of the disc's own kind of frame are coded as `disc.mpeg2` at `target`
/// ([`HdBudget::rates_for`]).
fn title_target(target: u32, disc: &DiscRates, (video, mpeg2): (BdVideo, bool)) -> u32 {
    let full = full_target(target, (disc.mpeg2, disc.room_kbps), mpeg2);
    let share = share_per_mille(disc.sd_disc, video, mpeg2);
    if share == 1000 {
        full
    } else {
        shared_target(full, share, mpeg2)
    }
}

/// M6.1728: what the rates of a Blu-ray's titles are worked out from besides its target ([`title_target`]).
struct DiscRates {
    /// The disc's own titles are coded as MPEG-2, else H.264.
    mpeg2: bool,
    /// Its own format is SD ([`HdBudget::sd_disc`]).
    sd_disc: bool,
    /// [`HdBudget::room_kbps`].
    room_kbps: u32,
    /// The highest its target goes.
    most_kbps: u32,
    /// M6.1735: and the lowest.
    least_kbps: u32,
}

/// M6.1728: a title whose rate is not the disc's own (a title of the other codec, or an SD title of an HD disc), which
/// [`hd_budget_with`] counts as `weight` of the disc's target for the `seconds` of video it encodes.
struct Shared {
    /// Where it is in [`HdBudget::timelines`].
    at: usize,
    seconds: f64,
    video: BdVideo,
    mpeg2: bool,
    weight: f64,
    /// M6.1758: what its codec's encoder makes of its rate, of what the disc's own codec's makes ([`HdBudget::over`]):
    /// its seconds and bits are counted so much more (or less).
    over: f64,
    /// The rate it is held at, kilobits a second ([`hold_shared`]).
    held: Option<u32>,
    /// M6.1737: what its chapters add, its own seconds ([`Played::chapters`]).
    chapters: f64,
}

/// M6.1728: how many times [`hold_shared`] works the target out again for the titles held at their highest rates.
const HOLD_PASSES: usize = 3;

/// M6.1735: what [`hold_shared`] works the target out again from: of the titles held, their seconds weighted as the disc's
/// own titles' ([`Shared::weight`]), their own seconds of video, and its bits at the rates they are held at.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Held {
    weighted: f64,
    seconds: f64,
    /// M6.1758: as much more (or less) as their encoder makes of their rates than the disc's own codec's
    /// ([`Shared::over`]), and as they are (`own_bits`).
    bits: f64,
    own_bits: f64,
    /// M6.1737: what their chapters add ([`Shared::chapters`]): seconds weighted as theirs, and bits at their rates.
    chapters: f64,
    chapter_bits: f64,
}

/// M6.1728: the target, kilobits a second, of a disc whose titles of `shared` take their weights of it (`target`, as
/// [`hd_budget_with`] first works it out), once those that the build encodes at their highest rate, less than it counts
/// them at, are held at it: `fit` works the target out from the titles held ([`Held`]; `None` where no title of the
/// disc's own rate is left), and for them the target is never less than it was (each held takes less than it was
/// counted at, and holds at a higher target: a title's rate goes up with the target, and stops at its highest). An SD
/// title of an HD disc in MPEG-2 is encoded at 9 Mbit/s at most (from a target of 28.5 Mbit/s of MPEG-2; on a disc of
/// H.264, 14 of it), and a title of the other codec at that codec's raised cap (1080i's MPEG-2 on a disc of 1080p, 32
/// Mbit/s from a target of 15.5 Mbit/s of H.264). A few times at most: one held stays so.
///
/// M6.1735: and those that the build encodes at their lowest rate, more than it counts them at, are held at that, and
/// the target comes down for the others: on a disc of H.264, 1080i's MPEG-2 is encoded at 8 Mbit/s at least (below a
/// target of 3.84 Mbit/s: it was counted at 2.08 times the target, 6.25 Mbit/s of 3, 790 MB an hour less than it takes)
/// and an SD title in MPEG-2 at 2.5 (below 3.75). As the target comes down, others may come to their lowest, and are
/// held too: each time one title more at least, and never one at its highest too (that is of a higher target), until
/// none comes to it. Where the others would be below their lowest (or none is left, and those held do not fit), the
/// titles are too long for the disc: as `fit` tells.
fn hold_shared(
    shared: &mut [Shared],
    disc: &DiscRates,
    target: u32,
    fit: &dyn Fn(Held) -> Result<Option<u32>, DvdError>,
) -> Result<u32, DvdError> {
    let mut target = target;
    let mut highest = 0;
    // (Each time holds a title more, or ends.)
    for _ in 0..=shared.len() {
        let (mut higher, mut lower) = (false, false);
        for title in shared.iter_mut().filter(|title| title.held.is_none()) {
            let of = |target| title_target(target, disc, (title.video, title.mpeg2));
            let (rate, counted) = (of(target), title.weight * f64::from(target));
            if highest < HOLD_PASSES && rate == of(disc.most_kbps) && counted > f64::from(rate) {
                title.held = Some(rate);
                higher = true;
            } else if rate == of(disc.least_kbps) && counted < f64::from(rate) {
                title.held = Some(rate);
                lower = true;
            }
        }
        if !(higher || lower) {
            break;
        }
        highest += usize::from(higher);
        let titles = shared.iter().filter_map(|title| Some((title, title.held?)));
        let held = titles.fold(Held::default(), |held, (title, rate)| {
            let bits = title.seconds * f64::from(rate) * 1000.0;
            Held {
                weighted: held.weighted + title.weight * title.over * title.seconds,
                seconds: held.seconds + title.seconds,
                bits: held.bits + bits * title.over,
                own_bits: held.own_bits + bits,
                chapters: held.chapters + title.weight * title.over * title.chapters,
                chapter_bits: held.chapter_bits
                    + title.chapters * f64::from(rate) * 1000.0 * title.over,
            }
        });
        if lower {
            if let Some(again) = fit(held)? {
                target = target.min(again);
            }
        } else if let Ok(Some(again)) = fit(held) {
            target = target.max(again);
        }
    }
    Ok(target)
}

/// M6.1745: how many steps at most [`raise_as_built`] raises the target. A title counted at its weight of the target takes
/// 0.66 Mbit/s more than the build encodes it at, at most (an SD title in MPEG-2 of a disc of H.264: a step of MPEG-2 at its
/// 32 %, and a step of its own), which raises the disc's own titles as many times as they have fewer seconds: 8 steps are
/// 4 Mbit/s, of six times as many seconds of such titles as of the disc's own (as far as it was measured to go: 6 steps, of
/// four SD titles beside one of HD on a BD-50). The disc's highest target stops it too.
const RAISE_STEPS: u32 = 8;

/// M6.1745: every title of `shared` held at the rate the build encodes it at of `target` ([`title_target`]), as
/// [`hold_shared`] holds some of them.
fn held_as_built(shared: &[Shared], disc: &DiscRates, target: u32) -> Held {
    shared.iter().fold(Held::default(), |held, title| {
        let rate = f64::from(title_target(target, disc, (title.video, title.mpeg2))) * 1000.0;
        Held {
            weighted: held.weighted + title.weight * title.over * title.seconds,
            seconds: held.seconds + title.seconds,
            bits: held.bits + title.seconds * rate * title.over,
            own_bits: held.own_bits + title.seconds * rate,
            chapters: held.chapters + title.weight * title.over * title.chapters,
            chapter_bits: held.chapter_bits + title.chapters * rate * title.over,
        }
    })
}

/// M6.1745: the target, kilobits a second, of a disc whose titles of `shared` (as [`hold_shared`] leaves them, at
/// `target`) are each counted at the rate the build encodes it at of the target ([`title_target`]), not at its weight of
/// it: the build rounds the rate of a title of the other codec down to a step of that codec, and an SD title's again, to a
/// step of its share (an SD title in MPEG-2 of a disc of 1080p at a target of 4.5 Mbit/s is encoded at 2.5: 9 of MPEG-2,
/// and 32 % of that; it was counted at 3), which left the disc's own titles less of a full disc (on a BD-25 with an hour
/// of HD and two of SD, 13.5 Mbit/s where 15 fits). Raised a step at a time, as the disc's target (so each title's rate
/// goes up with it, as the build makes them), while the titles fit so counted (`fit`), [`RAISE_STEPS`] steps at most: they
/// take more of the disc at each step (each title's rate goes up with the target or stays), so where a step does not fit,
/// no higher one does, and longer titles or a smaller disc raise it no higher (it never goes up as a title grows by a
/// frame). Every title of `shared` is then held at its rate at the target.
fn raise_as_built(
    shared: &mut [Shared],
    disc: &DiscRates,
    target: u32,
    fit: &dyn Fn(Held) -> Result<Option<u32>, DvdError>,
) -> u32 {
    if shared.is_empty() {
        return target;
    }
    let mut raised = target;
    for _ in 0..RAISE_STEPS {
        let next = raised.saturating_add(STEP_KBPS);
        if next > disc.most_kbps {
            break;
        }
        match fit(held_as_built(shared, disc, next)) {
            Ok(Some(fitted)) if fitted >= next => raised = next,
            _ => break,
        }
    }
    for title in shared.iter_mut() {
        title.held = Some(title_target(raised, disc, (title.video, title.mpeg2)));
    }
    raised
}

/// M6.1712: the bit rate, bit/s, that the Blu-ray build encodes the title of `timeline`, of an SD Blu-ray and in another
/// format ([`crate::hd_on_sd`]), at, of the `target` of its HD titles ([`crate::Estimate::hd_on_sd_bitrate`]): that
/// target for HD video, less for SD video of the other TV system ([`HdBudget::rates_for`]).
#[must_use]
pub fn hd_on_sd_title_bitrate(project: &Project, timeline: &Timeline, target: u32) -> u32 {
    let video = crate::title_bd_video(project, timeline);
    let mpeg2 = crate::title_bd_codec(project, timeline).mpeg2(video);
    let share = share_per_mille(false, video, mpeg2);
    shared_target(target / 1000, share, mpeg2).saturating_mul(1000)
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
    /// or less it takes at its codec's usual rate: M6.325; M6.1728: one held at its highest rate by what it takes at the
    /// target, [`hold_shared`]).
    pub video_seconds: f64,
    /// The titles' sound, bits, with the video that goes on the disc as it is (`passthrough_bits`).
    pub audio_bits: f64,
    /// The video that goes on the disc as it is, bits (its files' sizes).
    pub passthrough_bits: f64,
    /// M6.1423: what the titles' transport streams add to their streams' packets, bytes ([`title_wrap`]).
    pub wrap_bytes: f64,
    /// M6.1423: what the encoder's video takes of its target ([`SOFTWARE_OVER`], [`HARDWARE_OVER`]), of the disc's own
    /// codec (M6.1758: a title of the other codec is counted in `video_seconds` and `timelines` as much more or less as
    /// its own encoder makes).
    pub over: f64,
    /// What the menus and the subtitles take of the disc (M6.930), multiplexed, bytes.
    pub(crate) extras: Extras,
    /// Each timeline's encoded seconds (M6.1728: of a title held at its highest rate, as many as its video takes at the
    /// target: [`hold_shared`]), its other bits (sound, video kept as it is) and (M6.1423) what its transport stream adds,
    /// bytes, in timeline order.
    pub timelines: Vec<(TimelineId, f64, f64, f64)>,
    /// M6.1728: each timeline's seconds of video that the build encodes, its own ([`HdBudget::encoded_seconds`]), in
    /// timeline order.
    pub(crate) encoded: Vec<(TimelineId, f64)>,
    /// M6.1694: what the estimate counts of each timeline's transport stream besides `timelines` ([`counted_more`]), bytes,
    /// and of the slideshows'.
    pub(crate) counted_more: Vec<(TimelineId, f64)>,
    pub(crate) shows_more: f64,
    /// M6.1737: what the groups of pictures that the build encodes again around each timeline's chapters add to it, as the
    /// estimate counts it (in [`HdBudget::counted_more`]), bytes, in timeline order.
    pub(crate) chapters: Vec<(TimelineId, f64)>,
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
        let (_, _, most_peak) = if mpeg2 { SD_MPEG2_KBPS } else { SD_H264_KBPS };
        let target = shared_target(target, share, mpeg2);
        let peak = (peak.saturating_mul(share) / 1000).clamp(target, most_peak);
        (target, peak)
    }

    /// M6.1728: the seconds of video that the build encodes of the title of `timeline`, its own: [`HdBudget::timelines`]
    /// counts a title by what it takes of the target (a title of the other codec by how much more or less it takes at its
    /// codec's usual rate, an SD title of an HD disc by its part of it, one held at its highest rate by what it takes at
    /// the target). `None` for a timeline the budget does not have.
    #[must_use]
    pub fn encoded_seconds(&self, timeline: TimelineId) -> Option<f64> {
        let mut found = self.encoded.iter().filter(|(of, _)| *of == timeline);
        found.next().map(|(_, seconds)| *seconds)
    }

    /// M6.1712: of an SD Blu-ray's titles of another format ([`crate::hd_on_sd`]), the seconds of video they encode and its
    /// bits at the rates they are encoded at ([`hd_on_sd_title_bitrate`]). [`HdBudget::video_seconds`] counts a title in
    /// the other TV system's SD as the part of a second of HD that it takes.
    pub(crate) fn encoded_seconds_and_bits(&self, project: &Project) -> (f64, f64) {
        let target = self.target_kbps.saturating_mul(1000);
        let titles = self.timelines.iter();
        titles.fold((0.0, 0.0), |(seconds, bits), (id, encoded, ..)| {
            let Some(timeline) = project.timelines.get(id) else {
                return (seconds, bits);
            };
            let share = title_share(project, timeline, self.sd_disc);
            let own = if share > 0.0 { encoded / share } else { 0.0 };
            let rate = f64::from(hd_on_sd_title_bitrate(project, timeline, target));
            (seconds + own, bits + own * rate)
        })
    }

    /// The rates of a title of the disc's own kind of frame ([`HdBudget::rates_for`]).
    fn full_rates_for(&self, mpeg2: bool) -> (u32, u32) {
        if mpeg2 == self.mpeg2 {
            return (self.target_kbps, self.max_kbps);
        }
        let target = full_target(self.target_kbps, (self.mpeg2, self.room_kbps), mpeg2);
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

    /// M6.1694: what the estimate counts of the titles' transport streams besides [`HdBudget::titles_bytes`] (and the
    /// slideshows'), bytes; less than none where they take less ([`counted_more`]).
    pub(crate) fn titles_more(&self) -> i64 {
        let timelines: f64 = self.counted_more.iter().map(|(_, more)| *more).sum();
        whole_bytes(timelines + self.shows_more)
    }

    /// M6.1737: what the groups of pictures that the build encodes again around the chapters of the title of `timeline` add to
    /// it, as its estimate counts it, bytes: of what a build writes into its cache, they are counted with the groups.
    #[must_use]
    pub fn chapter_bytes(&self, timeline: TimelineId) -> u64 {
        let found = self.chapters.iter().find(|(id, _)| *id == timeline);
        // `as` saturates; bytes of a title.
        found.map_or(0, |(_, bytes)| bytes.max(0.0).round() as u64)
    }

    /// M6.1694: [`HdBudget::titles_more`] of the title of `timeline`.
    pub(crate) fn timeline_more(&self, timeline: TimelineId) -> i64 {
        let more = self.counted_more.iter().find(|(id, _)| *id == timeline);
        whole_bytes(more.map_or(0.0, |(_, more)| *more))
    }
}

/// `bytes`, whole (0 when it is not a number).
fn whole_bytes(bytes: f64) -> i64 {
    // `as` saturates; bytes of a disc.
    if bytes.is_finite() {
        bytes.round() as i64
    } else {
        0
    }
}

/// M6.1694: what the estimate counts of the transport stream of the title of `timeline` that plays as `played` besides
/// [`played_wrap`] ([`TABLES_MORE`] all along, [`PICTURE_LESS`] for each picture but its black ones, which
/// [`super::hd_black`] counts as they are).
fn counted_more(project: &Project, timeline: &Timeline, played: &Played) -> f64 {
    let video = crate::asset_bd_video(project, timeline.video);
    let black: f64 = played
        .black
        .iter()
        .map(|(from, to)| (to - from).max(0.0))
        .sum();
    let pictures = (played.seconds - black).max(0.0) * pictures_of(project, video);
    // (M6.1712: and the tables of its MPEG-2 that goes on the disc as it is, by its groups of pictures.)
    played.seconds * TABLES_MORE - pictures * PICTURE_LESS + played.tables_more
}

/// M6.1712: what the tables of a clip of MPEG-2 that goes on the disc as it is take of its transport stream more than
/// [`TABLES_BYTES`] and [`TABLES_MORE`] count for its seconds, bytes, by its groups of pictures of `groups` seconds each: the
/// multiplexer sends a PAT and a PMT every 100 ms and a PCR every 40 ms, and the three again in front of each group's first
/// picture, counting anew from there (with null packets for them to be in one aligned unit: 3 of its 32 places, 0.1875
/// packets a group on the average), and the clip's map has an entry for each group. A file of 1080p23.976 of three pictures
/// a group (eight a second) sent 63.5 such packets a second, 49 counted: each minute of it made a disc 117 to 185 kB larger
/// than its estimate (now 38 to 148 kB smaller). Groups of a second take no more than counted. (Groups just over a multiple of 100 ms, as three pictures
/// of 29.97, are counted a PAT and a PMT more than the multiplexer sends about half of them, which the packets' times
/// decide: a minute of such groups is counted 141 kB more than the disc.)
fn entry_tables_more(groups: &[f64]) -> f64 {
    let packets = |group: f64, every: f64| (group / every).ceil().max(1.0);
    let sent: f64 = groups
        .iter()
        .map(|group| (2.0 * packets(*group, 0.1) + packets(*group, 0.04) + 0.1875) * 192.0 + 16.0)
        .sum();
    let seconds: f64 = groups.iter().sum();
    (sent - seconds * (TABLES_BYTES + TABLES_MORE)).max(0.0)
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
/// kB a second more than it takes (38 % more than its own bits), 4 % of a title of six seconds with its video. M6.1732: DTS
/// by its own frames ([`SoundRate::frame`]: 93.75 a second at 48 kHz). It was counted as LPCM (200 frames a second), or
/// below 640 kbit/s as Dolby Digital: of 1,884 bytes (1,411.2 kbit/s), 11 packets each, 6 kB a second less than it takes
/// (the clips came out larger than the estimate, by 27 kB of eight seconds); of 2,016, 14 kB more.
fn sound_wrap(sound: SoundRate, seconds: f64) -> f64 {
    if sound.playing == 0 {
        return 0.0;
    }
    let dts = sound.frame > 0;
    let dolby = !dts && (1..=AC3_MOST_BITRATE).contains(&sound.packed);
    let rate = f64::from(if dolby { sound.packed } else { sound.playing });
    let (frames, frame) = if dts {
        let frame = f64::from(sound.frame);
        (rate / 8.0 / frame, frame)
    } else if dolby {
        (31.25, rate / 250.0)
    } else {
        (200.0, rate / 1600.0 + 4.0)
    };
    let packets = ((frame + SOUND_PES_HEADER) / 184.0).ceil();
    let a_second = frames * packets * 192.0 - rate / 8.0 * PACKET_SHARE;
    let share = f64::from(sound.average) / rate;
    a_second.max(0.0) * seconds * share
}

/// M6.1694: what the transport stream of an SD title of `timeline` on an SD Blu-ray, playing `seconds`, takes besides what
/// [`super::bd_mux_bytes`] counts, bytes: that holds what a Dolby Digital stereo soundtrack of 192 kbit/s leaves of its
/// packets ([`sound_wrap`]), and each other sound leaves its own (LPCM stereo 30 kB a second, Dolby Digital of 192 kbit/s 5),
/// and what the clip takes besides its seconds ([`CLIP_BYTES`]). Four titles of a minute, each with two WAV soundtracks,
/// came out 14.6 MB larger than their estimate (13.2 MB of their sounds, 1.4 MB of the disc's file system and navigation
/// files); with these counted, the estimate is 70 kB more than the disc.
pub(super) fn sd_title_more(project: &Project, timeline: &Timeline, seconds: f64) -> u64 {
    let Ok(sounds) = title_sounds(project, timeline, seconds) else {
        return SD_CLIP_BYTES;
    };
    let wrap: f64 = sounds.iter().map(|sound| sound_wrap(*sound, seconds)).sum();
    let more = wrap - sound_wrap(SoundRate::steady(AC3_STEREO_BITRATE), seconds);
    // `as` saturates; bytes of a title.
    let more = if more.is_finite() && more > 0.0 {
        more.ceil() as u64
    } else {
        0
    };
    more.saturating_add(SD_CLIP_BYTES)
}

/// M6.1694: [`CLIP_BYTES`] for an SD title's clip of an SD Blu-ray.
pub(super) const SD_CLIP_BYTES: u64 = CLIP_BYTES as u64;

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
    if !mpeg2 && on_hardware() {
        HARDWARE_OVER
    } else {
        SOFTWARE_OVER
    }
}

/// Whether the build encodes H.264 on the hardware encoder ([`disccraft_transcode::hd::encodes_on_hardware`]).
#[cfg(not(test))]
fn on_hardware() -> bool {
    disccraft_transcode::hd::encodes_on_hardware()
}

/// [`on_hardware`], or what a test of this thread says ([`tests::ON_HARDWARE`]).
#[cfg(test)]
fn on_hardware() -> bool {
    tests::ON_HARDWARE
        .with(std::cell::Cell::get)
        .unwrap_or_else(disccraft_transcode::hd::encodes_on_hardware)
}

/// M6.1423: `target` (kilobits a second), or the highest step below it at which titles of `seconds` of encoded video (as
/// much more as the encoder makes: [`HdBudget::over`]), `other_bits` and `wrap_bytes` ([`on_disc_bytes`]) fit `room`, bytes:
/// what the disc leaves them ([`room_for_titles`]; M6.1745: less what the estimate counts of their transport streams
/// besides, [`counted_more`]); never below `floor` (where even that is too much, the Project Check says how much). The
/// rate is fitted to 96 % of the disc with 4 % more for the streams ([`capacity_bits`]), and the transport stream adds more
/// to a title at a low rate or with many sounds: at the lowest rate with a Dolby Digital soundtrack, or at 6 Mbit/s with
/// five, or with the hardware encoder, a full disc came out larger than its blank. What fits keeps its rate, and the
/// videos made at it.
fn within_disc(
    room: f64,
    (seconds, other_bits, wrap_bytes): (f64, f64, f64),
    (target, floor): (u32, u32),
) -> u32 {
    let titles = |kbps: u32| on_disc_bytes((seconds, other_bits, wrap_bytes), kbps);
    let per_kbps = titles(1) - titles(0);
    if !(per_kbps.is_finite() && per_kbps > 0.0) || titles(target) <= room {
        return target;
    }
    let most = (room - titles(0)) / per_kbps;
    // `as` saturates, and takes no negative number.
    let steps = (most as u32) / STEP_KBPS;
    steps.saturating_mul(STEP_KBPS).min(target).max(floor)
}

/// What `project`'s disc has for its titles, bytes, besides its menus and subtitles (`extras`), its ROM content and
/// [`FILE_SYSTEM_SHARE`] of it (M6.1694: or `file_system`, what its file system and navigation files take, where that is
/// more: [`super::image_room`]).
fn room_for_titles(project: &Project, extras: Extras, file_system: u64) -> Result<f64, DvdError> {
    let capacity = project.settings.capacity.bytes() as f64;
    // (M6.1616: and what was taken off for a disc that came out too large.)
    let besides = rom_bytes(project)?
        .saturating_add(extras.menu_bytes)
        .saturating_add(extras.subtitle_bytes)
        .saturating_add(extras.fit_bytes) as f64;
    // M6.1694: or what the file system and the navigation files take where that is more (a disc of a few MB).
    Ok(capacity - (capacity * FILE_SYSTEM_SHARE).max(file_system as f64) - besides)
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

thread_local! {
    /// M6.1717: how many times this thread has worked out the HD bit rates of a project ([`hd_budgets`]).
    static HD_BUDGETS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// M6.1717: how many times this thread has worked out the HD bit rates of a project ([`hd_budget`]), for tests: a question
/// about all the videos of a project works them out a few times, not once for each video (each looks at every file).
#[must_use]
pub fn hd_budgets() -> u64 {
    HD_BUDGETS.get()
}

/// The bitrates of `project`'s HD video: the format's usual ones, or a lower target when the titles would not fit the
/// disc at it. `None` when the project is not a Blu-ray in an HD format. M6.1571: with each of its files looked at once
/// ([`disccraft_transcode::OneLook`]: 29,107 times for one file of 2,079 clips before).
///
/// # Errors
///
/// Unreadable media, and [`DvdError::Invalid`] when the titles do not fit the disc even at the lowest bitrate.
pub fn hd_budget(project: &Project) -> Result<Option<HdBudget>, DvdError> {
    HD_BUDGETS.set(HD_BUDGETS.get().saturating_add(1));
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
    // M6.1721: what each file's video takes as it is ([`kept_bytes`]: of the file alone), asked once for the budget: it was
    // asked again of each clip, three or four times (its timeline's clips, [`cut_out`], the sources of the fit:
    // [`super::fit::hd_sources`]), 0.1 ms each of a transport stream of H.264: 0.23 s a budget of a title of 1,000 clips of
    // an hour's, which the window's thread works out as the Project Preview goes on to each clip (5 to 8 ms so).
    let known = std::cell::RefCell::new(std::collections::HashMap::new());
    let kept = |path: &Path| {
        if let Some(bytes) = known.borrow().get(path) {
            return *bytes;
        }
        let bytes = kept_bytes(project, path);
        let _ = known.borrow_mut().insert(path.to_path_buf(), bytes);
        bytes
    };
    hd_budget_with(project, probe, &kept)
}

/// The bytes of the video of a file that goes on the disc as it is (in its title's format, [`goes_as_it_is`]): M6.1478: its
/// pictures alone ([`crate::demux::kept_video_bytes`]; it was the file's size); `None` for one that is encoded (one a
/// Blu-ray preset of its own transcodes is).
pub(super) fn kept_bytes(project: &Project, path: &Path) -> Option<u64> {
    #[cfg(test)]
    KEPT_ASKED.set(KEPT_ASKED.get().saturating_add(1));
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
    /// M6.1728: each one's own seconds of video that are encoded ([`HdBudget::encoded`]).
    pub(super) seconds: Vec<(TimelineId, f64)>,
    /// M6.1694: what the estimate counts of each one's transport stream besides ([`counted_more`]).
    pub(super) counted_more: Vec<(TimelineId, f64)>,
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
        seconds: Vec::new(),
        counted_more: Vec::new(),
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
        // (M6.1700: its target is no more than its codec's usual one.)
        let usual = hd_default_kbps(part.mpeg2).0;
        let kept_bits = played.kept_with_put_in(usual) as f64 * 8.0;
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
        part.seconds.push((timeline.id, played.encoded));
        part.counted_more
            .push((timeline.id, counted_more(project, timeline, &played)));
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
        encoded: part.seconds,
        counted_more: part.counted_more,
        chapters: Vec::new(),
        shows_more: 0.0,
        room_kbps,
    }))
}

/// Whether the video of `path` goes as it is on a title in its own format, or else `format` (M6.1317: not MPEG-2 with a GOP
/// longer than a second).
pub(super) fn goes_as_it_is(project: &Project, format: crate::BdVideoFormat, path: &Path) -> bool {
    let format = crate::BdVideoFormat::of_path(project, path).unwrap_or(format);
    super::fits_bd_title(project, path, format) && !super::transcode_forced(project, path)
}

#[cfg(test)]
thread_local! {
    /// M6.1721: how many times this thread asked [`kept_bytes`].
    pub(super) static KEPT_ASKED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    /// M6.1726: and [`Title::keeps`].
    pub(super) static KEEPS_ASKED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// [`hd_budget_with_probe`] with the size of a file whose video goes on the disc as it is from `kept`.
pub(super) fn hd_budget_with(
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
    let mut more = Vec::with_capacity(project.timelines.len());
    let mut own_seconds = Vec::with_capacity(project.timelines.len());
    let mut shows_more = 0.0_f64;
    let mut shared = Vec::new();
    // M6.1737: what each title's chapters add (its seconds weighted as the others are, and its clips' at their own rates,
    // bits), in timeline order: counted by the estimate, and the rates lowered for them where the disc would be too small.
    let mut chapters = Vec::with_capacity(project.timelines.len());
    // (M6.1353: an empty timeline is left out, as in the estimate: M6.1358: the build makes it a moment of silence first.
    // It stopped the budget as a video of no length. One of sound only is its sound over black: [`super::black_seconds`].)
    let played_all = project
        .timelines
        .values()
        .filter(|timeline| !timeline.plays_nothing())
        .map(|timeline| Ok((timeline, timeline_seconds(project, timeline, probe, kept)?)))
        .collect::<Result<Vec<_>, DvdError>>()?;
    // M6.1700: a title's target is raised only on a disc that encodes video; else it is its codec's usual one at most (what is
    // encoded after the clips that go on the disc as they are is coded at it, or more).
    let encodes =
        !project.slideshows.is_empty() || played_all.iter().any(|(_, played)| played.encoded > 0.0);
    let over = encoder_over(mpeg2);
    for (timeline, played) in played_all {
        // A title of the other codec (its format, M6.325, or its own codec, M10.39) counts as it takes at that
        // codec's usual rate.
        let title_mpeg2 = crate::asset_bd_mpeg2(project, timeline.video);
        let weight = f64::from(hd_default_kbps(title_mpeg2).0)
            / f64::from(hd_default_kbps(mpeg2).0)
            * title_share(project, timeline, sd_disc);
        // M6.1758: and as much more (or less) as its codec's encoder makes of its rate than the disc's own codec's: on a
        // disc of 1080i's MPEG-2, the hardware encoder's H.264 of a title of 1080p (up to 1 % more, where it was counted as
        // MPEG-2's 0.5 %), and on one of H.264 made so, a title's MPEG-2 (0.5 %, not 1 %).
        let title_over = encoder_over(title_mpeg2) / over;
        let encoded = played.encoded * weight * title_over;
        let most_kbps = if encodes {
            raised_cap(title_mpeg2)
        } else {
            hd_default_kbps(title_mpeg2).0
        };
        let kept_bits = played.kept_with_put_in(most_kbps) as f64 * 8.0;
        let sound_seconds = sound_seconds(timeline, &played);
        let sounds = title_sounds(project, timeline, sound_seconds)?;
        let sound = title_sound(project, timeline, sound_seconds)?;
        most_sound = most_sound.max(sound_in_stream(timeline, sound));
        let peak = super::over_room::stream_peak_kbps(project, timeline, buffer(title_mpeg2));
        least_room = least_room.min(peak);
        let bits = f64::from(sound.average) * sound_seconds + kept_bits;
        let wrap = played_wrap(project, timeline, &played, (sound_seconds, &sounds));
        if played.encoded > 0.0 && (weight - 1.0).abs() > f64::EPSILON {
            shared.push(Shared {
                at: timelines.len(),
                seconds: played.encoded,
                video: crate::asset_bd_video(project, timeline.video),
                mpeg2: title_mpeg2,
                weight,
                over: title_over,
                held: None,
                chapters: played.chapters,
            });
        }
        video_seconds += encoded;
        audio_bits += bits;
        passthrough_bits += kept_bits;
        wrap_bytes += wrap;
        chapters.push((played.chapters * weight * title_over, played.chapter_bits));
        timelines.push((timeline.id, encoded, bits, wrap));
        own_seconds.push((timeline.id, played.encoded));
        more.push((timeline.id, counted_more(project, timeline, &played)));
    }
    for slideshow in project.slideshows.values() {
        let seconds = slideshow_seconds(project, slideshow)?;
        video_seconds += seconds;
        audio_bits += f64::from(AC3_STEREO_BITRATE) * seconds;
        let pictures = pictures_of(project, project.settings.bd_video);
        wrap_bytes += title_wrap(seconds, pictures, &[SoundRate::steady(AC3_STEREO_BITRATE)]);
        shows_more += seconds * (TABLES_MORE - pictures * PICTURE_LESS);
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
        let file_system = super::image_room::image_bytes(project, probe);
        let limits = (mpeg2, usual, floor, room_kbps);
        // M6.1748: titles too long for 96 % of the disc with 4 % more for the streams ([`capacity_bits`]) are made at their
        // lowest rates all the same where they fit the disc so, as the estimate counts them (`more` too): those of a high
        // lowest rate (1080i's MPEG-2, 8 Mbit/s) take less for their streams, and discs that hold them were refused.
        // M6.1745: and the rates fit what the disc leaves them so ([`within_disc`]): without `more`, the estimate of a small
        // disc of HD clips kept as they are (their tables) could be a little larger than the disc (35 kB of 95.6 MB).
        let more_bytes = more.iter().map(|(_, bytes)| *bytes).sum::<f64>() + shows_more;
        let room = room_for_titles(project, extras, file_system)? - more_bytes.max(0.0);
        // What is left for the video once the sound is on the disc, both multiplexed (`held` seconds and bits: M6.1728).
        // M6.1737: what the chapters add, of the titles that are not held (the held ones' in their bits), only where the disc
        // would be too small for it: it is not what the target is fitted to (so the rates of a disc with room to spare stay).
        let (chapter_seconds, chapter_bits) = chapters
            .iter()
            .fold((0.0, 0.0), |(seconds, bits), (more, own)| {
                (seconds + more, bits + own)
            });
        let sizes = |held: Held| {
            let seconds = video_seconds - held.weighted + chapter_seconds - held.chapters;
            let other = audio_bits + (held.bits + held.chapter_bits) * over + chapter_bits;
            (seconds * over, other, wrap_bytes)
        };
        // M6.1728: a title whose rate stops at its highest as the target goes up is counted at that rate, and the target is
        // worked out again for the others: such titles were counted at their weights of it all the same (an SD title of a
        // 1080i disc at 32 % of it, of a 1080p disc at 67 %; 1080i on a 1080p disc at 2.08 times), which left the other
        // titles less of a full disc than it had.
        let disc = DiscRates {
            mpeg2,
            sd_disc,
            room_kbps,
            most_kbps: raised_cap(mpeg2)
                .min(room_kbps / STEP_KBPS * STEP_KBPS)
                .max(usual),
            least_kbps: floor,
        };
        // M6.1745: (M6.1748's) with each title of `shared` at the rate the build encodes it at of the lowest target, as the
        // titles held and raised are counted ([`raise_as_built`]), not at its weight of it, which is less than some take
        // (1080i's MPEG-2 is encoded at 8 Mbit/s of 3 of H.264, its weight 6.25) and more than others (on a disc of 1080i,
        // 1080p's H.264 at 3.5 Mbit/s of 8 of MPEG-2, its weight 3.84; an SD title at 2.5, its weight 2.56).
        let fits_at_lowest =
            on_disc_bytes(sizes(held_as_built(&shared, &disc, floor)), floor) <= room;
        let fit = |held: Held| {
            let seconds = video_seconds - held.weighted;
            let target = match fitted_target(capacity, limits, (seconds, audio_bits + held.bits)) {
                Err(_) if fits_at_lowest => floor,
                target => target?,
            };
            Ok(within_disc(room, sizes(held), (target, floor)))
        };
        let target = fit(Held::default())?;
        let again = |held: Held| {
            if video_seconds - held.weighted > 0.0 {
                return fit(held).map(Some);
            }
            // (M6.1735: every title that is encoded is held: they fit as they are, or not at all.)
            let left = capacity * 1000.0 / MUX_OVERHEAD_PER_MILLE - audio_bits;
            let other = audio_bits + (held.bits + held.chapter_bits) * over + chapter_bits;
            let fits = on_disc_bytes((0.0, other, wrap_bytes), 0) <= room;
            if left >= held.bits || fits {
                return Ok(None);
            }
            Err(DvdError::Invalid(format!(
                "the titles are too long for the disc capacity in HD ({:.0} s at {:.0} kbit/s; at least {:.0} kbit/s \
                 is needed)",
                held.seconds,
                left.max(0.0) / held.seconds / 1000.0,
                held.own_bits / held.seconds / 1000.0
            )))
        };
        let held = hold_shared(&mut shared, &disc, target, &again)?;
        // M6.1745: and each of them at the rate the build encodes it at, not at its weight of the target.
        raise_as_built(&mut shared, &disc, held, &again)
    } else {
        usual
    };
    // (M6.1728: and the titles held, as many seconds as their video takes at the target.)
    for title in &shared {
        let (Some(rate), Some(counted)) = (title.held, timelines.get_mut(title.at)) else {
            continue;
        };
        let seconds = title.seconds * f64::from(rate) / f64::from(target_kbps.max(1)) * title.over;
        video_seconds += seconds - counted.1;
        counted.1 = seconds;
        // (M6.1737: and its chapters, at its rate.)
        if let Some(found) = chapters.get_mut(title.at) {
            found.0 = title.chapters * f64::from(rate) / f64::from(target_kbps.max(1)) * title.over;
        }
    }
    // M6.1737: what each title's chapters add, as the estimate counts it (besides its seconds: the target is fitted to the
    // titles without them).
    let mut chapter_bytes = Vec::with_capacity(chapters.len());
    for ((id, counted), (seconds, bits)) in more.iter_mut().zip(&chapters) {
        let bytes = on_disc_bytes((seconds * over, *bits, 0.0), target_kbps);
        *counted += bytes;
        chapter_bytes.push((*id, bytes));
    }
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
        encoded: own_seconds,
        counted_more: more,
        chapters: chapter_bytes,
        shows_more,
        room_kbps,
    }))
}

/// The target, kilobits a second, of titles of `video_seconds` of encoded video beside `audio_bits` on a Blu-ray whose room
/// is `capacity` bits ([`capacity_bits`]), coded as MPEG-2 (`limits.0`, else H.264) with `limits.1` its usual target,
/// `limits.2` its floor and `limits.3` the room the sound leaves: what is left for the video once the sound is on the disc,
/// both multiplexed, rounded down to a step; raised (M6.377) where that is more than the usual target.
fn fitted_target(
    capacity: f64,
    (mpeg2, usual, floor, room_kbps): (bool, u32, u32, u32),
    (video_seconds, audio_bits): (f64, f64),
) -> Result<u32, DvdError> {
    let fit_kbps =
        (capacity * 1000.0 / MUX_OVERHEAD_PER_MILLE - audio_bits) / video_seconds / 1000.0;
    if !fit_kbps.is_finite() || fit_kbps < f64::from(floor) {
        return Err(DvdError::Invalid(format!(
            "the titles are too long for the disc capacity in HD ({video_seconds:.0} s at {:.0} kbit/s; \
             at least {floor} kbit/s is needed)",
            fit_kbps.max(0.0)
        )));
    }
    Ok(if fit_kbps >= f64::from(usual) {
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
    })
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
        #[cfg(test)]
        KEEPS_ASKED.set(KEEPS_ASKED.get().saturating_add(1));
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
    /// M6.1737: what the build encodes again around its chapters adds to that, seconds of it ([`regrouped_seconds`]), and to
    /// its clips at rates of their own, bits.
    chapters: f64,
    chapter_bits: f64,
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
    /// M6.1700: the pictures the build encodes after its clips that go on the disc as they are
    /// ([`super::joined_pictures`]).
    put_in: Vec<super::joined_pictures::PutIn>,
    /// M6.1712: what the tables of its MPEG-2 that goes on the disc as it is take more than its seconds count, bytes
    /// ([`entry_tables_more`]).
    tables_more: f64,
}

impl Played {
    /// M6.1700: the bytes of the video that goes on the disc as it is, with what is encoded after it
    /// ([`Played::put_in`]) in a title whose target is no more than `title_kbps`.
    fn kept_with_put_in(&self, title_kbps: u32) -> u64 {
        self.put_in
            .iter()
            .map(|put_in| put_in.bytes(title_kbps))
            .fold(self.kept_bytes, u64::saturating_add)
    }
}

/// M6.1712: of each clip of `timeline`, whether the build converts it although its file goes on the disc as it is (`kept`):
/// it cannot be cut as it is trimmed ([`super::as_it_is::cannot_be_cut`]), with the clips after it that are one part of the
/// file with it (M6.990) or by itself, as the build tries it. The estimate counted such a clip as its part of the file:
/// ten clips of a minute of 1080p23.976, each the first 1,700 frames, were said to take 1.87 GB of a disc they took 0.91 GB
/// of, and their title's rate was not raised for what they took converted.
pub(super) fn cut_out(
    project: &Project,
    timeline: &Timeline,
    kept: &dyn Fn(&Path) -> bool,
) -> Vec<bool> {
    let rate = super::joined_pictures::standard_rate(project);
    let videos = timeline.videos();
    let mut out = vec![false; videos.len()];
    // M6.1721: whether a file's video is kept, asked once for each file: it was asked again of each clip, and [`Title::keeps`]
    // asks of its file's format (a third of a budget of a title of 1,000 clips of one file).
    let mut known = std::collections::HashMap::new();
    let mut clip = 0;
    while let Some(video) = videos.get(clip) {
        let path = known
            .entry(*video)
            .or_insert_with(|| asset_path(project, *video).ok().filter(|path| kept(path)))
            .clone();
        let Some(path) = path else {
            clip += 1;
            continue;
        };
        let (together, part) = timeline.video_stretch(clip);
        let cut = |trim| !super::as_it_is::cannot_be_cut(&path, trim, rate);
        if cut(part) {
            clip += together.max(1);
            continue;
        }
        if (together <= 1 || !cut(timeline.video_trim(clip)))
            && let Some(out) = out.get_mut(clip)
        {
            *out = true;
        }
        clip += 1;
    }
    out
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
    let mut tables_more = 0.0_f64;
    // (The frames of the title so far as the build counts them, each clip's whole: a gap's black is from there, and the
    // black after the video from where the last clip's pictures end.)
    let mut frames = 0.0_f64;
    let title = Title::of(project, timeline);
    let sd_mpeg2 = title.mpeg2 && crate::title_bd_video(project, timeline).is_sd();
    // M6.1737: what its chapters in its clips that are encoded add ([`regrouped_seconds`]).
    let mut chapters = 0.0_f64;
    let mut chapter_bits = 0.0_f64;
    let standard = super::joined_pictures::standard_rate(project);
    // M6.1712: the clips the build cannot cut as they are trimmed, which it converts.
    let cut_out = cut_out(project, timeline, &|path| {
        kept(path).is_some() && title.keeps(project, path)
    });
    // M6.1700: each clip as the build lays it out ([`super::joined_pictures`]).
    let mut placed = Vec::new();
    // M6.1726: what is asked of a clip's file alone (whether the title has its video as it is, whether that is MPEG-2 that fits
    // the disc), asked once for each file: it was asked again of each clip (a budget of a title of 1,000 clips of one file
    // that goes on the disc as it is took 17 to 21 ms, now 7.6 to 8.9 ms, release builds).
    let mut keeps = std::collections::HashMap::new();
    let mut mpeg2 = std::collections::HashMap::new();
    let mut mended = std::collections::HashMap::new();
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
        placed.push(super::joined_pictures::Clip {
            seconds: whole,
            still: super::is_still(project, video).then(|| u64::from(super::still_frames(trim))),
            kept: None,
            held: super::held_seconds(project, video).is_some(),
        });
        if super::is_built_black(path) {
            black.push((from + gap, seconds));
            continue;
        }
        // A clip encoded at a bit rate of its own (M6.251) takes that much, whatever is left for the others. (M6.1720: an SD
        // title's MPEG-2 at no more than 9.8 Mbit/s, as the encoder takes it: one of 15 was counted at 15 and came out 9.95.)
        let fixed = super::fixed_video_bitrate(project, video).map(|rate| {
            if sd_mpeg2 {
                rate.min(super::MAX_MUX_VIDEO_BITRATE)
            } else {
                rate
            }
        });
        let goes = !cut_out.get(clip).copied().unwrap_or(false)
            && *keeps
                .entry(video)
                .or_insert_with(|| title.keeps(project, path));
        match (kept(path).filter(|_| goes), fixed) {
            (None, Some(rate)) => {
                // M6.1758: as much more as its encoder makes of its rate, as the other titles' video ([`encoder_over`]): it was
                // counted at its rate, and H.264 of 720p59.94 at a constant 15 Mbit/s came out 0.37 % more (117 kB of 1,000
                // pictures; a disc made the size of its estimate, 79 kB larger than it), and SD MPEG-2 at 4 not kept
                // constant 28 kB more than counted. (MPEG-2 at a constant rate is counted with its buffer, below.)
                let made = if title.mpeg2 && constant_own(project, video, sd_mpeg2) {
                    1.0
                } else {
                    encoder_over(title.mpeg2)
                };
                let rate = f64::from(rate) * made;
                // `as` saturates; the bytes of a clip.
                let bytes = ((end - start) * rate / 8.0).round() as u64;
                kept_bytes = kept_bytes.saturating_add(bytes);
                // M6.1737: and what its chapters add, at its rate (M6.1755: less at a constant rate).
                let each = if constant_own(project, video, sd_mpeg2) {
                    CONSTANT_CHAPTER_SECONDS
                } else {
                    CHAPTER_SECONDS
                };
                let again = regrouped_seconds(timeline, (from + gap, seconds), (title.mpeg2, each));
                chapter_bits += again * rate;
                // M6.1720: and of MPEG-2 at a constant rate, what the encoder makes more however short the clip is.
                if title.mpeg2 && constant_own(project, video, sd_mpeg2) {
                    let buffer = if sd_mpeg2 {
                        super::CONSTANT_START_BITS
                    } else {
                        HD_CONSTANT_START_BITS
                    };
                    // `as` saturates; a buffer's bytes.
                    kept_bytes = kept_bytes.saturating_add((buffer / 8.0) as u64);
                }
            }
            (Some(bytes), _) => {
                // A trimmed clip keeps its part of the file, cut at key pictures: M6.1712 its pictures' bytes, where the file
                // tells them. It was counted as its share of the file's bytes, which the start of a file may take more of
                // than its end: the first 92 pictures of 239 of a film of noise took 5.12 MB of 10.55, and were counted as
                // 4.06 (ten such clips made a disc 10.95 MB larger than its estimate).
                let share = ((end - start) / whole).clamp(0.0, 1.0);
                // `as` saturates; a share of a file's size.
                let shared = (bytes as f64 * share).round() as u64;
                let own = (trim != disccraft_project::ClipTrim::default())
                    .then(|| super::as_it_is::part_bytes(path, trim, standard))
                    .flatten();
                kept_bytes = kept_bytes.saturating_add(own.unwrap_or(shared));
                // M6.1734: and what DiscCraft's HRD may add to it, written or not (the same before and after it is known).
                let units = *mended
                    .entry(video)
                    .or_insert_with(|| crate::kept_hrd::mended_units(path));
                // `as` saturates; the frames of a clip.
                let frames = ((end - start) / frame).round() as u64;
                kept_bytes =
                    kept_bytes.saturating_add(crate::kept_hrd::most_added_bytes(units, frames));
                // M6.1712: and what the tables in front of its groups of pictures take more than its seconds count.
                if let Some(groups) = super::as_it_is::mpeg2_groups(path, trim, standard) {
                    tables_more += entry_tables_more(&groups);
                }
                let fits = mpeg2.entry(video).or_insert_with(|| {
                    let format = crate::BdVideoFormat::of_path(project, path);
                    format.is_some_and(|format| crate::mpeg2_fits_bd(path, format))
                });
                kept_mpeg2 = Some(*fits);
                if let Some(placed) = placed.last_mut() {
                    placed.kept = Some(path.to_path_buf());
                }
            }
            (None, None) => {
                encoded += end - start;
                chapters += regrouped_seconds(
                    timeline,
                    (from + gap, seconds),
                    (title.mpeg2, CHAPTER_SECONDS),
                );
            }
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
    let put_in = title.format.map_or_else(Vec::new, |format| {
        super::joined_pictures::put_in(project, timeline, &placed, format)
    });
    Ok(Played {
        seconds: positive_seconds(seconds)?,
        encoded,
        chapters,
        chapter_bits,
        kept_bytes,
        black,
        after,
        kept_mpeg2,
        put_in,
        tables_more,
    })
}

/// M6.1737: what the groups of pictures that the build encodes again around the chapters of `timeline` in its clip that
/// plays `from` `to` (seconds of the title) add, seconds of the clip's video at its rate (`each`: H.264's and MPEG-2's, of
/// MPEG-2 where `mpeg2`, [`CHAPTER_SECONDS`] or [`CONSTANT_CHAPTER_SECONDS`]): nothing of a chapter on the clip's first
/// picture (its encode starts a group there).
fn regrouped_seconds(
    timeline: &Timeline,
    (from, to): (f64, f64),
    (mpeg2, each): (bool, (f64, f64)),
) -> f64 {
    // (Half a picture of the disc's shortest, from either end: the first picture's chapter is the clip's start.)
    let near = 0.5 / 60.0;
    let inside = timeline.chapters.iter().filter(|chapter| {
        // `as`: a chapter's tick within a title.
        let at = chapter.time.0 as f64 / crate::h264_cut::TICKS_PER_SECOND as f64;
        at > from + near && at < to - near
    });
    // `as`: a title has a few hundred chapters at most.
    let each = if mpeg2 { each.1 } else { each.0 };
    inside.count() as f64 * each
}

/// M6.1720: whether the clips of `video`, at a rate of its own, are encoded at a constant rate: CBR, or a peak no higher than
/// its target (as the Blu-ray build has them, its `clip_rates`; an SD title's MPEG-2, `sd_mpeg2`, at no more than 9.8 Mbit/s
/// both, as the encoder takes them).
fn constant_own(project: &Project, video: disccraft_project::AssetId, sd_mpeg2: bool) -> bool {
    use disccraft_project::{MAX_TRANSCODE_KBPS, MIN_TRANSCODE_KBPS, TranscodeMode};
    let Some(setting) =
        (project.assets.get(&video)).and_then(|asset| asset.bluray_transcode.as_ref())
    else {
        return false;
    };
    let most = |kbps: u32| {
        if sd_mpeg2 {
            kbps.min(super::MAX_MUX_VIDEO_BITRATE / 1000)
        } else {
            kbps
        }
    };
    let kbps = setting.kbps.clamp(MIN_TRANSCODE_KBPS, MAX_TRANSCODE_KBPS);
    let peak = setting.max_kbps.clamp(kbps, MAX_TRANSCODE_KBPS);
    setting.mode == TranscodeMode::Cbr || most(peak) <= most(kbps)
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::clips_over_room;
    use super::{HdBudget, hd_budget_with_probe};
    use crate::DvdError;
    use disccraft_project::{BdCodec, BdVideo, Capacity, ClipTrim, DiscKind, Project};
    use std::path::Path;

    thread_local! {
        /// M6.1758: whether the build encodes H.264 on the hardware encoder, as a test of this thread has it
        /// ([`super::on_hardware`]); `None`: as the build does.
        pub(super) static ON_HARDWARE: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
    }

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
        // An hour at 30 Mbit/s (M6.1758: as much more as its encoder makes).
        let bits = 108e9 * super::encoder_over(false);
        assert!((budget.passthrough_bits - bits).abs() < 1e6, "{budget:?}");
        assert!(budget.target_kbps <= both.target_kbps, "{budget:?}");
        Ok(())
    }

    /// M6.1758: a title of the other codec is counted as much more as its own encoder makes of its rate: with the hardware
    /// encoder, 1080p's H.264 on a disc of 1080i's MPEG-2 1 % more (it was counted as MPEG-2's, 0.5 %), and 1080i's MPEG-2
    /// on a disc of 1080p's H.264 0.5 % more (it was 1 %); without it, both 0.5 %. And a clip at a rate of its own as much
    /// more as its encoder makes (it was counted at its rate), but MPEG-2 at a constant rate, at its rate and its buffer
    /// as before.
    #[test]
    fn each_title_is_counted_as_its_own_encoder_makes_it() -> Result<(), Box<dyn std::error::Error>>
    {
        let probe = |_path: &Path| Ok::<f64, DvdError>(600.0);
        let size = |_path: &Path| None::<u64>;
        let mut wrong = Vec::new();
        for hardware in [false, true] {
            ON_HARDWARE.with(|on| on.set(Some(hardware)));
            for (disc, other, own_mpeg2) in [
                (BdVideo::Hd1080i59, BdVideo::Hd1080p23, true),
                (BdVideo::Hd1080p23, BdVideo::Hd1080i59, false),
            ] {
                let mut project = project(disc)?;
                let asset = project.add_asset(Path::new("other.mp4"))?;
                let _ = project.add_timeline(asset, None)?;
                project
                    .assets
                    .get_mut(&asset)
                    .ok_or("no asset")?
                    .bluray_video = Some(other);
                // (And a clip at 15 Mbit/s of its own, in the disc's codec.)
                let own = project.add_asset(Path::new("own.mp4"))?;
                let _ = project.add_timeline(own, None)?;
                project
                    .assets
                    .get_mut(&own)
                    .ok_or("no asset")?
                    .bluray_transcode = Some(disccraft_project::BlurayTranscode {
                    kbps: 15_000,
                    max_kbps: 15_000,
                    preset: String::new(),
                    quality: disccraft_project::BEST_QUALITY,
                    mode: disccraft_project::TranscodeMode::Cbr,
                });
                let budget = super::hd_budget_with(&project, &probe, &size)?.ok_or("no budget")?;
                let other_mpeg2 = !own_mpeg2;
                let made = |mpeg2: bool| if hardware && !mpeg2 { 1.01 } else { 1.005 };
                // (And that clip at a peak above its rate.)
                let mut varied = project.clone();
                if let Some(setting) =
                    (varied.assets.get_mut(&own)).and_then(|asset| asset.bluray_transcode.as_mut())
                {
                    setting.max_kbps = 22_500;
                    setting.mode = disccraft_project::TranscodeMode::Vbr;
                }
                let varied = super::hd_budget_with(&varied, &probe, &size)?.ok_or("no budget")?;
                let varied_over = varied.passthrough_bits / (600.0 * 15e6);
                // The other title's video, bits: its seconds counted of the target, as much as the disc's encoder makes.
                let (_, counted, ..) = budget.timelines.get(1).ok_or("no title")?;
                let bits = counted * budget.over * f64::from(budget.target_kbps) * 1000.0;
                let rate = f64::from(budget.rates_for(other, other_mpeg2).0) * 1000.0;
                let other_over = bits / (600.0 * rate);
                // The clip at a rate of its own: of MPEG-2, its buffer besides.
                let buffer = if own_mpeg2 {
                    super::HD_CONSTANT_START_BITS
                } else {
                    0.0
                };
                let own_over = (budget.passthrough_bits - buffer) / (600.0 * 15e6);
                let own_made = if own_mpeg2 { 1.0 } else { made(false) };
                if (other_over - made(other_mpeg2)).abs() > 1e-9
                    || (own_over - own_made).abs() > 1e-6
                    || (varied_over - made(own_mpeg2)).abs() > 1e-6
                {
                    wrong.push(format!(
                        "{hardware} {disc:?}: the other {other_over} (not {}), its own {own_over} (not {own_made}), \
                         not kept constant {varied_over} (not {})",
                        made(other_mpeg2),
                        made(own_mpeg2)
                    ));
                }
            }
        }
        ON_HARDWARE.with(|on| on.set(None));
        assert!(wrong.is_empty(), "{wrong:#?}");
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
        // The MPEG-2 hour counts as 25/12 of an hour of H.264; M6.1728: or, where that is more than MPEG-2's highest rate
        // (of the BD-25, its 32 Mbit/s), as much as that takes of the target.
        assert_eq!(mixed.rates_for(BdVideo::Hd1080i59, true).0, 32_000);
        let held = 32_000.0 / f64::from(mixed.target_kbps);
        assert!(held < 25.0 / 12.0, "{mixed:?}");
        assert!(
            (mixed.video_seconds - 3600.0 * (1.0 + held)).abs() < 1e-6,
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
        // One hour of H.264 and one of MPEG-2 (25/12 of an hour of H.264; M6.1728: on the BD-25, at MPEG-2's highest rate,
        // 32 Mbit/s, which takes less of the target).
        assert_eq!(budget.rates_for(BdVideo::Hd720p59, true).0, 32_000);
        let held = 32_000.0 / f64::from(budget.target_kbps);
        assert!(held < 25.0 / 12.0, "{budget:?}");
        assert!(
            (budget.video_seconds - 3600.0 * (1.0 + held)).abs() < 1e-6,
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
        // M6.1694: with what the estimate counts besides (4 packets more a second, 15 bytes less a picture) and the
        // file system and the navigation files.
        let more = 3600.0 * (4.0 * 192.0 - 30_000.0 / 1001.0 * 15.0);
        // `as` saturates; bytes of a disc.
        let title = hour_of_1080i_bytes(32_000.0) + more as u64;
        assert!(
            (1_000_000..2_000_000).contains(&estimate.file_system_bytes),
            "{estimate:?}"
        );
        assert!(
            estimate
                .estimated_bytes
                .abs_diff(title + estimate.file_system_bytes)
                <= 2,
            "{estimate:?}"
        );
        assert_eq!(
            estimate.timelines.first().map(|(_, bytes)| *bytes),
            Some(estimate.estimated_bytes - estimate.file_system_bytes)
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
            frame: 0,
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
        let room = super::room_for_titles(&project, Default::default(), 0)?;
        let fit = |sizes, target| super::within_disc(room, sizes, (target, 3_000));
        assert_eq!(
            fit(sizes(15_800.0, 1, super::SOFTWARE_OVER), 11_500),
            11_500
        );
        assert_eq!(
            fit(sizes(15_800.0, 1, super::HARDWARE_OVER), 11_500),
            11_500
        );
        assert_eq!(fit(sizes(29_845.0, 1, super::SOFTWARE_OVER), 6_000), 6_000);
        // (Five soundtracks of 192 kbit/s fit the 96 % with 4 % more at 6 Mbit/s for 7 h 22 min.)
        assert_eq!(fit(sizes(26_552.0, 5, super::SOFTWARE_OVER), 6_000), 5_500);
        let lowest = budget(&project, 57_895.0)?.ok_or("no budget")?;
        assert_eq!(lowest.target_kbps, 3_000, "{lowest:?}");
        assert!(lowest.estimated_bytes() > capacity, "{lowest:?}");
        Ok(())
    }

    /// M6.1694: the rates of a full disc of a real size leave 0.2 % of it for its file system and its navigation files, as
    /// before (what they take is less than that: `image_room`); a disc of a few MB leaves what they take. A disc of 6.6 MB of
    /// 720p59.94 titles whose rate took all of it but the 0.2 % came out 1.3 MB larger (M6.1665's measure).
    #[test]
    fn the_rates_leave_the_file_system_its_room() -> Result<(), Box<dyn std::error::Error>> {
        let pictures = 60_000.0 / 1001.0;
        let sound = super::SoundRate::steady(super::AC3_STEREO_BITRATE);
        let sizes = |seconds: f64| {
            let wrap = super::title_wrap(seconds, pictures, &[sound]);
            let bits = f64::from(super::AC3_STEREO_BITRATE) * seconds;
            (seconds * super::SOFTWARE_OVER, bits, wrap)
        };
        let mut real = project(BdVideo::Hd720p59)?;
        for (capacity, seconds, target) in [
            (Capacity::Bd25, 15_800.0, 11_500),
            (Capacity::Bd25, 29_845.0, 6_000),
            (Capacity::Bd50, 31_600.0, 11_500),
        ] {
            real.settings.capacity = capacity;
            let room = super::super::image_room::image_bytes(&real, &|_: &Path| Ok(seconds));
            assert!(room < capacity.bytes() / 500, "{room}");
            let fit = |file_system| {
                super::room_for_titles(&real, Default::default(), file_system)
                    .map(|room| super::within_disc(room, sizes(seconds), (target, 3_000)))
            };
            assert_eq!(fit(room)?, fit(0)?, "{capacity:?}, {seconds} s");
        }
        let mut small = project(BdVideo::Hd720p59)?;
        small.settings.capacity = Capacity::Custom { bytes: 12_000_000 };
        let room = super::super::image_room::image_bytes(&small, &|_: &Path| Ok(10.0));
        assert!(room > 1_390_000, "{room}");
        let fit = |file_system| {
            super::room_for_titles(&small, Default::default(), file_system)
                .map(|room| super::within_disc(room, sizes(10.0), (12_000, 3_000)))
        };
        let (before, now) = (fit(0)?, fit(room)?);
        assert!(now < before, "{now} against {before}");
        let titles = super::on_disc_bytes(sizes(10.0), now);
        assert!(titles + room as f64 <= 12_000_000.0, "{titles}");
        Ok(())
    }

    /// M6.1728: a Blu-ray in 1080p (H.264) of `capacity` with `movie.mp4` and a title of video of each of `others`, a format
    /// of its own: an SD one of a video DiscCraft makes (in `dir`: its file tells its format), another of its own format.
    fn with_others(
        dir: &Path,
        capacity: Capacity,
        others: &[BdVideo],
    ) -> Result<Project, Box<dyn std::error::Error>> {
        let mut project = project(BdVideo::Hd1080p23)?;
        project.settings.capacity = capacity;
        for (at, video) in others.iter().enumerate() {
            let path = if video.is_sd() {
                let path = dir.join(format!("other-{at}.m2v"));
                disccraft_test_support::made::video(&path)?;
                path
            } else {
                dir.join(format!("other-{at}.mp4"))
            };
            let asset = project.add_asset(&path)?;
            let _ = project.add_timeline(asset, None)?;
            if !video.is_sd() {
                let found = project.assets.get_mut(&asset).ok_or("no asset")?;
                found.bluray_video = Some(*video);
            }
            assert_eq!(crate::asset_bd_video(&project, asset), *video);
        }
        Ok(project)
    }

    /// M6.1728: the budget of `project` whose videos are each an hour, all of them encoded.
    fn encoded_hours(project: &Project) -> Result<Option<HdBudget>, DvdError> {
        let probe = |_path: &Path| Ok::<f64, DvdError>(3600.0);
        super::hd_budget_with(project, &probe, &|_path: &Path| None)
    }

    /// M6.1728: of `budget` of `project`, each title's video as it is counted (its seconds of [`HdBudget::timelines`] at the
    /// target) and as the build encodes it (its own seconds at its rate: [`HdBudget::rates_for`]), bits.
    fn counted_and_built(
        project: &Project,
        budget: &HdBudget,
    ) -> Result<Vec<(f64, f64)>, Box<dyn std::error::Error>> {
        let titles = budget.timelines.iter();
        titles
            .map(|(id, counted, ..)| {
                let timeline = project.timelines.get(id).ok_or("no timeline")?;
                let video = crate::asset_bd_video(project, timeline.video);
                let mpeg2 = crate::asset_bd_mpeg2(project, timeline.video);
                let (rate, _) = budget.rates_for(video, mpeg2);
                let seconds = budget.encoded_seconds(*id).ok_or("no seconds")?;
                let target = f64::from(budget.target_kbps) * 1000.0;
                Ok((counted * target, seconds * f64::from(rate) * 1000.0))
            })
            .collect()
    }

    /// M6.1728: whether each title of `budget` of `project` is counted at what the build encodes it at. (M6.1745: to a few
    /// bits; it was counted up to 1.1 Mbit/s more, as the build rounds the rate of a title of the other codec down to a
    /// step, and an SD title's again, of its share of the target.)
    fn counted_as_built(
        project: &Project,
        budget: &HdBudget,
    ) -> Result<(), Box<dyn std::error::Error>> {
        for (counted, built) in counted_and_built(project, budget)? {
            if (counted - built).abs() > 1000.0 {
                return Err(format!("{counted} bits counted of {built}: {budget:?}").into());
            }
        }
        Ok(())
    }

    /// M6.1728: a title that the build encodes at its highest rate before its share of the target (an SD title of an HD
    /// disc in MPEG-2 at 9 Mbit/s, 1080i's MPEG-2 on a disc of 1080p at 32) is counted at that rate, and the disc's own
    /// titles get the rest of it: they were all counted at their shares of the target (an SD title of a 1080p disc at 67 %
    /// of it, 1080i at 2.08 times), which left them the less of a full disc. (M6.1745: and the others at the steps the build
    /// encodes them at: all three's was 12.5 Mbit/s, the 1080i at 26 and the SD at 8 counted at 26.04 and 8.33.)
    #[test]
    fn titles_at_their_highest_rates_leave_the_rest_of_the_disc_to_the_others()
    -> Result<(), Box<dyn std::error::Error>> {
        use BdVideo::{Hd1080i59, Hd1080p23, Sd480i};
        let dir = disccraft_test_support::TempDir::new("hd-budget-held")?;
        // (The targets it had: 20.5 Mbit/s, 14.5, 15.5, 18.5, 12.5 and 25.)
        for (name, capacity, others, target) in [
            ("SD", Capacity::Bd25, &[Sd480i, Sd480i][..], 25_000),
            (
                "SD beside more HD",
                Capacity::Bd25,
                &[Hd1080p23, Sd480i, Sd480i][..],
                15_500,
            ),
            ("1080i", Capacity::Bd25, &[Hd1080i59][..], 18_000),
            (
                "1080i twice",
                Capacity::Bd50,
                &[Hd1080i59, Hd1080i59][..],
                25_000,
            ),
            (
                "all three",
                Capacity::Bd25,
                &[Hd1080i59, Sd480i][..],
                13_500,
            ),
            (
                "all three on a BD-50",
                Capacity::Bd50,
                &[Hd1080i59, Sd480i][..],
                25_000,
            ),
        ] {
            let project = with_others(dir.path(), capacity, others)?;
            let found = encoded_hours(&project)?.ok_or("no budget")?;
            counted_as_built(&project, &found).map_err(|error| format!("{name}: {error}"))?;
            assert_eq!(found.target_kbps, target, "{name}: {found:?}");
            assert!(
                found.estimated_bytes() <= capacity.bytes(),
                "{name}: {found:?}"
            );
            // And the same each time.
            assert_eq!(encoded_hours(&project)?, Some(found), "{name}");
        }
        Ok(())
    }

    /// M6.1728: as the disc grows, the target of a Blu-ray in 1080p with titles of 1080i, SD and SD at a rate of its own
    /// (whose video is converted at that, as far as the format's highest) beside its own never comes down, each title is
    /// counted at what the build encodes it at, and the estimate is within the disc: the titles held at their highest rates
    /// as the target goes up stay so.
    #[test]
    fn the_target_only_goes_up_with_the_room_where_titles_are_held()
    -> Result<(), Box<dyn std::error::Error>> {
        use BdVideo::{Hd1080i59, Sd480i};
        let dir = disccraft_test_support::TempDir::new("hd-budget-held-up")?;
        let mut project = with_others(dir.path(), Capacity::Bd25, &[Hd1080i59, Sd480i, Sd480i])?;
        let own = *project.assets.keys().last().ok_or("no asset")?;
        project
            .assets
            .get_mut(&own)
            .ok_or("no asset")?
            .bluray_transcode = Some(disccraft_project::BlurayTranscode {
            kbps: 15_000,
            max_kbps: 15_000,
            preset: String::new(),
            quality: disccraft_project::BEST_QUALITY,
            mode: disccraft_project::TranscodeMode::Cbr,
        });
        let mut last = 0;
        // (From where the target is at least 3.84 Mbit/s: below it, 1080i's MPEG-2 is encoded at its floor, more than its
        // share of the target.)
        for gigabytes in 16..=60 {
            let bytes = gigabytes * 1_000_000_000;
            project.settings.capacity = Capacity::Custom { bytes };
            let found = encoded_hours(&project)?.ok_or("no budget")?;
            let at = format!("{gigabytes} GB: {found:?}");
            assert!(found.target_kbps >= last, "{last} before {at}");
            assert!(found.estimated_bytes() <= bytes, "{at}");
            counted_as_built(&project, &found)
                .map_err(|error| format!("{gigabytes} GB: {error}"))?;
            last = found.target_kbps;
        }
        assert_eq!(last, 25_000);
        Ok(())
    }

    /// M6.1735: a title that the build encodes at its lowest rate, more than its share of the target, on a Blu-ray in 1080p
    /// with titles of an hour (1080i's MPEG-2 at 8 Mbit/s below a target of 3.84, an SD title's MPEG-2 at 2.5 below 3.75)
    /// is counted at that rate, and the disc's own titles get less of the disc for it; where they would be below their
    /// lowest, the titles are too long for the disc. They were counted at their shares of the target (1080i at 2.08 times
    /// it, 6.25 Mbit/s of 3; SD at 67 %, 2 of 3), which left the disc larger than its estimate: by 319 MB with a title of
    /// 1080i on 5.6 GB (at 3.5 Mbit/s, now 3), by 225 MB with three of SD on 5.3 GB.
    #[test]
    fn titles_at_their_lowest_rates_take_more_of_the_disc_from_the_others()
    -> Result<(), Box<dyn std::error::Error>> {
        use BdVideo::{Hd1080i59, Sd480i};
        let dir = disccraft_test_support::TempDir::new("hd-budget-lowest")?;
        // (The targets they had: 3.5 Mbit/s, 3.5, 3.5 and 3.5.)
        for (name, tenths, others, own) in [
            ("1080i", 56, &[Hd1080i59][..], false),
            ("SD", 53, &[Sd480i, Sd480i, Sd480i][..], false),
            ("all three", 80, &[Hd1080i59, Sd480i, Sd480i][..], false),
            (
                "with a rate of its own",
                116,
                &[Hd1080i59, Sd480i, Sd480i][..],
                true,
            ),
        ] {
            let mut project = with_others(dir.path(), Capacity::Bd25, others)?;
            if own {
                let last = *project.assets.keys().last().ok_or("no asset")?;
                let found = project.assets.get_mut(&last).ok_or("no asset")?;
                found.bluray_transcode = Some(disccraft_project::BlurayTranscode {
                    kbps: 15_000,
                    max_kbps: 15_000,
                    preset: String::new(),
                    quality: disccraft_project::BEST_QUALITY,
                    mode: disccraft_project::TranscodeMode::Cbr,
                });
            }
            let bytes = tenths * 100_000_000;
            project.settings.capacity = Capacity::Custom { bytes };
            let found = encoded_hours(&project)?.ok_or("no budget")?;
            counted_as_built(&project, &found).map_err(|error| format!("{name}: {error}"))?;
            assert_eq!(found.target_kbps, 3_000, "{name}: {found:?}");
            assert!(found.estimated_bytes() <= bytes, "{name}: {found:?}");
            // (Three tenths of a GB less, and the disc's own titles would be below 3 Mbit/s. Two less holds the last of
            // these at it: M6.1748.)
            project.settings.capacity = Capacity::Custom {
                bytes: bytes - 300_000_000,
            };
            let told = format!("{:?}", encoded_hours(&project));
            assert!(
                told.contains("too long for the disc capacity in HD")
                    && told.contains("at least 3000 kbit/s"),
                "{name}: {told}"
            );
        }
        // A disc whose titles that are encoded are all of 1080i (at a target of 3.5 Mbit/s): they fit at 8 Mbit/s, or not at
        // all (they were counted at 7.29).
        let mut project = with_others(dir.path(), Capacity::Bd25, &[Hd1080i59, Hd1080i59])?;
        let movie = *project.timelines.keys().next().ok_or("no timeline")?;
        let _ = project.timelines.remove(&movie);
        project.settings.capacity = Capacity::Custom {
            bytes: 8_000_000_000,
        };
        let found = encoded_hours(&project)?.ok_or("no budget")?;
        counted_as_built(&project, &found)?;
        assert_eq!(found.target_kbps, 3_500, "{found:?}");
        assert!(found.estimated_bytes() <= 8_000_000_000, "{found:?}");
        project.settings.capacity = Capacity::Custom {
            bytes: 7_800_000_000,
        };
        let told = format!("{:?}", encoded_hours(&project));
        assert!(
            told.contains("(7200 s at 7808 kbit/s; at least 8000 kbit/s is needed)"),
            "{told}"
        );
        Ok(())
    }

    /// M6.1748: a disc is refused where its titles do not fit it at their lowest rates, and not before: from the smallest
    /// disc of titles of 1080i (alone, beside one of the disc's own, and on a disc in 1080i) that is not, what they take as
    /// the estimate counts it leaves less than 0.25 % of the disc, its file system's share. (1.6 % of it was left: a disc
    /// that held them was refused.)
    #[test]
    fn a_disc_that_holds_its_titles_at_their_lowest_rates_is_not_refused()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = disccraft_test_support::TempDir::new("hd-budget-lowest-fits")?;
        let interlaced = [BdVideo::Hd1080i59; 5];
        // (On a disc in 1080p all of them held at their lowest rate, and beside one of the disc's own; and its own ones.)
        for (video, own) in [
            (BdVideo::Hd1080p23, false),
            (BdVideo::Hd1080p23, true),
            (BdVideo::Hd1080i59, false),
        ] {
            let at = |bytes: u64| -> Result<_, Box<dyn std::error::Error>> {
                let mut project = with_others(dir.path(), Capacity::Custom { bytes }, &interlaced)?;
                project.settings.bd_video = video;
                if !own {
                    let _ = project.timelines.pop_first();
                }
                Ok(encoded_hours(&project))
            };
            let roomy = at(100_000_000_000)??.ok_or("no budget")?;
            let rate = |mpeg2, video| f64::from(roomy.rates_for(video, mpeg2).0);
            assert!(rate(true, BdVideo::Hd1080i59) > 8_000.0, "room to spare");
            let (mut refused, mut taken) = (1_000_000_000_u64, 100_000_000_000_u64);
            while taken - refused > 1_000_000 {
                let bytes = taken.midpoint(refused);
                match at(bytes)? {
                    Ok(_) => taken = bytes,
                    Err(_) => refused = bytes,
                }
            }
            let budget = at(taken)??.ok_or("no budget")?;
            assert_eq!(budget.rates_for(BdVideo::Hd1080i59, true).0, 8_000);
            // What they take at those rates, and what the disc has left beside them.
            let titles = budget
                .titles_bytes()
                .saturating_add_signed(budget.titles_more());
            let left = (taken as f64 - titles as f64) / taken as f64;
            assert!(
                (0.0..0.0025).contains(&left),
                "{video:?}, own {own}: from {taken} bytes, of titles of {titles}: {left:.4} left"
            );
        }
        Ok(())
    }

    /// M6.1745: (M6.1748's) a disc is refused where its titles do not fit it at their lowest rates as the build encodes them,
    /// and not before, where the build rounds the rates of some down to steps there: on a disc of 1080i (MPEG-2, 8 Mbit/s at
    /// the lowest), 1080p's H.264 at 3.5 (counted at its weight, 3.84) and SD at 2.5 (2.56); on a disc of 1080p, beside 1080i
    /// and SD held at their lowest. From the smallest disc of an hour each of them that is not, what they take as the
    /// estimate counts it leaves less than 0.25 % of the disc. (Counted at their shares of the target, 3.84 and 2.56, a disc of
    /// 1080i with two of 1080p and two of SD was refused below 10.39 GB, 3.8 % more than they take, from 10.01; with three of
    /// SD, below 7.71 GB, 1.3 % more, from 7.62.)
    #[test]
    fn a_disc_is_refused_as_its_titles_are_built_at_their_lowest_rates()
    -> Result<(), Box<dyn std::error::Error>> {
        use BdVideo::{Hd1080i59, Hd1080p23, Sd480i};
        let dir = disccraft_test_support::TempDir::new("hd-budget-lowest-as-built")?;
        for (name, video, others) in [
            (
                "1080p and SD",
                Hd1080i59,
                &[Hd1080p23, Hd1080p23, Sd480i, Sd480i][..],
            ),
            ("SD", Hd1080i59, &[Sd480i, Sd480i, Sd480i][..]),
            ("1080i and SD", Hd1080p23, &[Hd1080i59, Sd480i, Sd480i][..]),
        ] {
            let mut project = as_built(dir.path(), video == Hd1080i59, others)?;
            let (mut refused, mut taken) = (1_000_000_000_u64, 100_000_000_000_u64);
            while taken - refused > 1_000_000 {
                let bytes = taken.midpoint(refused);
                project.settings.capacity = Capacity::Custom { bytes };
                match encoded_hours(&project) {
                    Ok(_) => taken = bytes,
                    Err(_) => refused = bytes,
                }
            }
            project.settings.capacity = Capacity::Custom { bytes: taken };
            let budget = encoded_hours(&project)?.ok_or("no budget")?;
            let lowest = if video == Hd1080i59 { 8_000 } else { 3_000 };
            assert_eq!(budget.target_kbps, lowest, "{name}: {budget:?}");
            counted_as_built(&project, &budget).map_err(|error| format!("{name}: {error}"))?;
            let titles = budget
                .titles_bytes()
                .saturating_add_signed(budget.titles_more());
            let left = (taken as f64 - titles as f64) / taken as f64;
            assert!(
                (0.0..0.0025).contains(&left),
                "{name}: from {taken} bytes, of titles of {titles}: {left:.4} left"
            );
        }
        Ok(())
    }

    /// M6.1735: as the disc grows from where it holds them, the target of a Blu-ray in 1080p with titles of 1080i, SD and SD
    /// at a rate of its own beside its own never comes down, each title is counted at what the build encodes it at (at its
    /// lowest, at its share of the target, or at its highest: M6.1728), and the estimate is within the disc; below it, the
    /// titles are too long for the disc. (From titles held at their lowest rates, below a target of 3.84 Mbit/s, to titles
    /// held at their highest, from 13.5: none is held at both ends at once.)
    #[test]
    fn the_target_only_goes_up_with_the_room_from_the_lowest_rates()
    -> Result<(), Box<dyn std::error::Error>> {
        use BdVideo::{Hd1080i59, Sd480i};
        let dir = disccraft_test_support::TempDir::new("hd-budget-lowest-up")?;
        let mut project = with_others(dir.path(), Capacity::Bd25, &[Hd1080i59, Sd480i, Sd480i])?;
        let own = *project.assets.keys().last().ok_or("no asset")?;
        project
            .assets
            .get_mut(&own)
            .ok_or("no asset")?
            .bluray_transcode = Some(disccraft_project::BlurayTranscode {
            kbps: 15_000,
            max_kbps: 15_000,
            preset: String::new(),
            quality: disccraft_project::BEST_QUALITY,
            mode: disccraft_project::TranscodeMode::Cbr,
        });
        let mut last = None;
        for tenths in 100..=600 {
            let bytes = tenths * 100_000_000;
            project.settings.capacity = Capacity::Custom { bytes };
            let at = format!("{tenths} tenths of a GB");
            let Some(found) = encoded_hours(&project).ok().flatten() else {
                assert_eq!(last, None, "refused at {at}");
                continue;
            };
            let before = last.unwrap_or(0);
            assert!(
                found.target_kbps >= before,
                "{before} before {at}: {found:?}"
            );
            assert!(found.estimated_bytes() <= bytes, "{at}: {found:?}");
            counted_as_built(&project, &found).map_err(|error| format!("{at}: {error}"))?;
            last = Some(found.target_kbps);
        }
        // (As far as the highest, as in the M6.1728 test.)
        assert_eq!(last, Some(25_000));
        Ok(())
    }

    /// M6.1737: the groups of pictures the build encodes again around a chapter of a title it encodes (an I picture on the
    /// chapter, where there was a P or B picture) are counted, as [`super::CHAPTER_SECONDS`] (H.264's) of the title's video at its rate
    /// each: by the estimate (`counted_more`), not by the seconds the target is fitted to. Not a chapter on the first
    /// picture of a clip (its encode starts a group there), in the black of a gap, or in a clip that goes on the disc as
    /// it is; one in a clip at a rate of its own at that rate (M6.1755: [`super::CONSTANT_CHAPTER_SECONDS`] of it at a constant
    /// rate).
    #[test]
    fn what_the_chapters_of_an_encoded_title_add_is_counted()
    -> Result<(), Box<dyn std::error::Error>> {
        use disccraft_project::Tick;
        let second = crate::h264_cut::TICKS_PER_SECOND;
        let probe = |_path: &Path| Ok::<f64, DvdError>(3600.0);
        let none = |_path: &Path| None::<u64>;
        let mut project = project(BdVideo::Hd1080p23)?;
        let id = *project.timelines.keys().next().ok_or("no timeline")?;
        let without = super::hd_budget_with(&project, &probe, &none)?.ok_or("no budget")?;
        for minute in 1..=10 {
            project.add_chapter(id, Tick(second * 60 * minute), None)?;
        }
        let with = super::hd_budget_with(&project, &probe, &none)?.ok_or("no budget")?;
        let counted = |budget: &HdBudget| -> Result<f64, Box<dyn std::error::Error>> {
            let target = budget.target_kbps;
            let over = budget.over;
            let bytes = super::on_disc_bytes((super::CHAPTER_SECONDS.0 * over, 0.0, 0.0), target);
            let found = budget.chapter_bytes(id);
            // `as`: bytes of a test's title.
            Ok(found as f64 / bytes)
        };
        // (A BD-25 of an hour: room to spare, the highest rate either way.)
        assert_eq!(
            (with.target_kbps, with.video_seconds, &with.timelines),
            (
                without.target_kbps,
                without.video_seconds,
                &without.timelines
            )
        );
        assert!((counted(&with)? - 10.0).abs() < 1e-3, "{with:?}");
        assert_eq!(counted(&without)?, 0.0);
        // (Each rounded to a byte.)
        let more = with.titles_more() - without.titles_more();
        let chapters = i64::try_from(with.chapter_bytes(id))?;
        assert!(more.abs_diff(chapters) <= 1, "{more} {chapters}: {with:?}");

        // A second clip (the file again), after a minute of black: a chapter in the black and one on its first picture
        // count nothing, one after it does.
        let asset = project.timelines.get(&id).ok_or("no timeline")?.video;
        let timeline = project.timeline_mut(id).ok_or("no timeline")?;
        timeline.more_video = vec![asset];
        // (Frames of 29.97 a second: the first clip plays 0 to 3600 s.)
        timeline.video_gaps = vec![0, 1798];
        let black = 3600.0 + 30.0;
        let first = 3600.0 + 1798.0 * 1001.0 / 30_000.0;
        for at in [black, first, first + 30.0] {
            // `as`: a tick of a test's title.
            project.add_chapter(id, Tick((at * second as f64).round() as i64), None)?;
        }
        let two = super::hd_budget_with(&project, &probe, &none)?.ok_or("no budget")?;
        assert!((counted(&two)? - 11.0).abs() < 1e-3, "{two:?}");

        // At a rate of its own (15 Mbit/s), at that rate: M6.1755, [`super::CONSTANT_CHAPTER_SECONDS`] of it at a constant
        // rate (CBR, or a peak no higher), H.264's and MPEG-2's; none of a file that goes on the disc as it is. (M6.1758: as
        // much more as its encoder makes of that rate, but MPEG-2 at a constant rate.)
        let own = |max_kbps: u32, mode: disccraft_project::TranscodeMode| {
            Some(disccraft_project::BlurayTranscode {
                kbps: 15_000,
                max_kbps,
                preset: String::new(),
                quality: disccraft_project::BEST_QUALITY,
                mode,
            })
        };
        use disccraft_project::TranscodeMode::{Cbr, Vbr};
        for (max_kbps, mode, codec, each) in [
            (15_000, Cbr, None, super::CONSTANT_CHAPTER_SECONDS.0),
            (15_000, Vbr, None, super::CONSTANT_CHAPTER_SECONDS.0),
            (22_500, Vbr, None, super::CHAPTER_SECONDS.0),
            (
                15_000,
                Cbr,
                Some(BdCodec::Mpeg2),
                super::CONSTANT_CHAPTER_SECONDS.1,
            ),
            (22_500, Vbr, Some(BdCodec::Mpeg2), super::CHAPTER_SECONDS.1),
        ] {
            let found = project.assets.get_mut(&asset).ok_or("no asset")?;
            found.bluray_transcode = own(max_kbps, mode);
            found.bluray_codec = codec;
            let at_own = super::hd_budget_with(&project, &probe, &none)?.ok_or("no budget")?;
            let mpeg2 = codec == Some(BdCodec::Mpeg2);
            let made = if mpeg2 && max_kbps <= 15_000 {
                1.0
            } else {
                super::encoder_over(mpeg2)
            };
            let bits = 11.0 * each * 15e6 * made;
            let bytes = super::on_disc_bytes((0.0, bits, 0.0), at_own.target_kbps);
            // `as`: bytes of a test's title.
            let found = at_own.chapter_bytes(id) as f64;
            let case = format!("{max_kbps} {mode:?} {codec:?}");
            assert!(
                (found - bytes).abs() <= 1.0,
                "{case}: {found} {bytes}: {at_own:?}"
            );
        }
        let found = project.assets.get_mut(&asset).ok_or("no asset")?;
        found.bluray_codec = None;
        project
            .assets
            .get_mut(&asset)
            .ok_or("no asset")?
            .bluray_transcode = None;
        let kept = |path: &Path| path.ends_with("movie.mp4").then_some(1_000_000_000_u64);
        let as_it_is = super::hd_budget_with(&project, &probe, &kept)?.ok_or("no budget")?;
        assert_eq!(as_it_is.chapter_bytes(id), 0, "{as_it_is:?}");
        assert!(as_it_is.passthrough_bits > 0.0, "{as_it_is:?}");
        Ok(())
    }

    /// M6.1737: what the chapters add lowers the target only where the disc would be too small for it (it is not what the
    /// target is fitted to), and only as far as they fit: of an hour of 1080p with a chapter every 6 seconds (599, which add
    /// 5 minutes of its video at its rate, 8.3 % of it), on discs of 1.6 to 11 GB every 100 MB, the target is lower only where
    /// the title and its chapters at the target without them do not fit the disc, and then the highest step they fit at; the
    /// others keep their targets, at which they fit (or which are the lowest). Of discs of 3 to 9 hours of 1080p on a BD-25
    /// with a chapter every 2 minutes (0.4 % of the video), every 10 MB less, none is lower.
    #[test]
    fn the_chapters_lower_the_target_only_where_the_disc_is_too_small_for_them()
    -> Result<(), Box<dyn std::error::Error>> {
        use disccraft_project::Tick;
        let second = crate::h264_cut::TICKS_PER_SECOND;
        let none = |_path: &Path| None::<u64>;
        // What the title of `budget` and `chapters` of its chapters take at `kbps`.
        let taken = |budget: &HdBudget, chapters: f64, kbps: u32| {
            let seconds =
                (budget.video_seconds + chapters * super::CHAPTER_SECONDS.0) * budget.over;
            super::on_disc_bytes((seconds, budget.audio_bits, budget.wrap_bytes), kbps)
        };
        // What the disc leaves its titles (as `within_disc`: no ROM content here; M6.1745: less what the estimate counts of
        // their streams besides, but their chapters).
        let room = |project: &Project,
                    budget: &HdBudget,
                    probe: &dyn Fn(&Path) -> Result<f64, DvdError>| {
            // `as`: bytes of a test's disc.
            let capacity = project.settings.capacity.bytes() as f64;
            let file_system = super::super::image_room::image_bytes(project, probe) as f64;
            let extras = budget.extras;
            let besides = (extras.menu_bytes + extras.subtitle_bytes + extras.fit_bytes) as f64;
            let chapters: u64 = (project.timelines.keys())
                .map(|id| budget.chapter_bytes(*id))
                .sum();
            let more = budget.titles_more() - i64::try_from(chapters).unwrap_or(i64::MAX);
            capacity
                - (capacity * super::FILE_SYSTEM_SHARE).max(file_system)
                - besides
                - more.max(0) as f64
        };
        let mut lowered = Vec::new();
        let mut kept = 0;
        let probe = |_path: &Path| Ok::<f64, DvdError>(3600.0);
        for tenths in 16..=110_u64 {
            let mut project = project(BdVideo::Hd1080p23)?;
            let capacity = tenths * 100_000_000;
            project.settings.capacity = Capacity::Custom { bytes: capacity };
            let id = *project.timelines.keys().next().ok_or("no timeline")?;
            let without = super::hd_budget_with(&project, &probe, &none)?.ok_or("no budget")?;
            for at in 1..600 {
                project.add_chapter(id, Tick(second * 6 * at), None)?;
            }
            let with = super::hd_budget_with(&project, &probe, &none)?.ok_or("no budget")?;
            let room = room(&project, &with, &probe);
            let at = format!(
                "{capacity}: {} of {}",
                with.target_kbps, without.target_kbps
            );
            assert!(with.target_kbps <= without.target_kbps, "{at}");
            assert!(
                with.target_kbps == super::H264_FLOOR_KBPS
                    || taken(&with, 599.0, with.target_kbps) <= room,
                "{at}: {with:?}"
            );
            if with.target_kbps == without.target_kbps {
                kept += 1;
                continue;
            }
            assert!(
                taken(&without, 599.0, without.target_kbps) > room,
                "{at}: {without:?}"
            );
            assert!(
                taken(&with, 599.0, with.target_kbps + super::STEP_KBPS) > room,
                "{at}: {with:?}"
            );
            lowered.push((capacity, without.target_kbps, with.target_kbps));
        }
        eprintln!("kept {kept}, lowered {lowered:?}");
        assert!(
            kept > 0 && !lowered.is_empty(),
            "kept {kept}, lowered {lowered:?}"
        );

        for hours in [3_u32, 5, 9] {
            let seconds = f64::from(hours) * 3600.0;
            let probe = move |_path: &Path| Ok::<f64, DvdError>(seconds);
            for step in 0..12_u64 {
                let mut project = project(BdVideo::Hd1080p23)?;
                // (Of a BD-25, less 10 MB a step.)
                let capacity = Capacity::Bd25.bytes() - step * 10_000_000;
                project.settings.capacity = Capacity::Custom { bytes: capacity };
                let id = *project.timelines.keys().next().ok_or("no timeline")?;
                let without = super::hd_budget_with(&project, &probe, &none)?.ok_or("no budget")?;
                for at in 1..(hours * 30) {
                    project.add_chapter(id, Tick(second * 120 * i64::from(at)), None)?;
                }
                let with = super::hd_budget_with(&project, &probe, &none)?.ok_or("no budget")?;
                assert_eq!(
                    with.target_kbps, without.target_kbps,
                    "{hours} h, {capacity}"
                );
            }
        }
        Ok(())
    }

    /// M6.1745: the shapes of the M6.1745 tests: a Blu-ray in 1080p (else, where `true`, in 1080i) of HD of its own beside
    /// titles of the others ([`with_others`]).
    const AS_BUILT: [(&str, bool, &[BdVideo]); 10] = {
        use BdVideo::{Hd1080i59, Hd1080p23, Sd480i};
        [
            ("SD", false, &[Sd480i]),
            ("two of SD", false, &[Sd480i, Sd480i]),
            ("four of SD", false, &[Sd480i, Sd480i, Sd480i, Sd480i]),
            ("two of HD and SD", false, &[Hd1080p23, Sd480i]),
            (
                "two of HD and two of SD",
                false,
                &[Hd1080p23, Sd480i, Sd480i],
            ),
            (
                "three of HD and three of SD",
                false,
                &[Hd1080p23, Hd1080p23, Sd480i, Sd480i, Sd480i],
            ),
            ("1080i", false, &[Hd1080i59]),
            ("1080i and SD", false, &[Hd1080i59, Sd480i]),
            ("two of SD of a disc of 1080i", true, &[Sd480i, Sd480i]),
            (
                "1080p and SD of a disc of 1080i",
                true,
                &[Hd1080p23, Sd480i],
            ),
        ]
    };

    /// M6.1745: the rates of a small disc, whose file system and navigation files take more than [`FILE_SYSTEM_SHARE`] of
    /// it, leave room for what the estimate counts of the titles' transport streams besides (`counted_more`: 408 bytes a
    /// second of 1080p23.976), and the estimate is within the disc: of ten minutes of 1080p in ten titles, on the smallest
    /// disc of each target from 3.5 to 6 Mbit/s. They were fitted to the room without it, and the estimate of the first,
    /// 302.1 MB, was 244 kB larger than it (the project check said so; of a disc of 95.6 MB of the random test, with clips
    /// kept as they are, 35 kB).
    #[test]
    fn a_small_disc_leaves_room_for_the_tables_of_its_streams()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut project = project(BdVideo::Hd1080p23)?;
        let movie = *project.assets.keys().next().ok_or("no asset")?;
        for _ in 1..10 {
            let _ = project.add_timeline(movie, None)?;
        }
        let probe = |_path: &Path| Ok::<f64, DvdError>(60.0);
        let target = |project: &mut Project, bytes: u64| {
            project.settings.capacity = Capacity::Custom { bytes };
            super::hd_budget_with_probe(project, &probe)
                .ok()
                .flatten()
                .map_or(0, |budget| budget.target_kbps)
        };
        for least in [3_500, 4_000, 4_500, 5_000, 5_500, 6_000] {
            let (mut below, mut at) = (1_000_000_u64, 1_000_000_000_u64);
            while at - below > 1 << 10 {
                let half = below.midpoint(at);
                if target(&mut project, half) >= least {
                    at = half;
                } else {
                    below = half;
                }
            }
            assert_eq!(target(&mut project, at), least, "{at}");
            let budget = super::hd_budget_with_probe(&project, &probe)?.ok_or("no budget")?;
            let file_system = super::super::image_room::image_bytes(&project, &probe);
            assert!(
                file_system > at / 500,
                "{least}: the file system {file_system} of {at}"
            );
            assert!(budget.titles_more() > 200_000, "{budget:?}");
            let estimate = super::super::estimate_with_probe(&project, &probe)?;
            assert!(
                estimate.estimated_bytes <= at,
                "{least}: on {at}, {} estimated: {budget:?}",
                estimate.estimated_bytes
            );
        }
        Ok(())
    }

    /// M6.1745: [`with_others`] of `others` on a BD-25, in 1080i where `interlaced`.
    fn as_built(
        dir: &Path,
        interlaced: bool,
        others: &[BdVideo],
    ) -> Result<Project, Box<dyn std::error::Error>> {
        let mut project = with_others(dir, Capacity::Bd25, others)?;
        if interlaced {
            project.settings.bd_video = BdVideo::Hd1080i59;
        }
        Ok(project)
    }

    /// M6.1745: each title of a Blu-ray of HD beside titles of SD (in MPEG-2, of a disc of H.264: its rate rounded down to
    /// a step of MPEG-2, then of that's 32 %) and of 1080i (MPEG-2: to a step), of 22 minutes to 2 hours each, on a BD-25
    /// and a BD-50, is counted at the rate the build encodes it at, and the estimate is within the disc. They were counted
    /// at their weights of the target (an SD title at 67 % of it, 1080i at 2.08 times), up to 0.66 Mbit/s more than they
    /// take (on a BD-25, up to 1.65 GB, 6.6 % of it), which the disc's own titles went without: on 16 % of 1,000 such discs
    /// (each 2 minutes longer), the target is higher for it, by a step mostly and by 6 at most. As: of an hour and a half each
    /// of HD and two of SD on a BD-25, 15 Mbit/s (was 13.5, the SD titles at 8.5 counted at 9); of 58 minutes each of HD
    /// and four of SD, 16 (13.5); of 114 minutes each of them on a BD-50, 16.5 (13.5); of 62 minutes each of HD and 1080i
    /// on a BD-25, 16 (15, the 1080i at 31 counted at 31.25); of 66 minutes each of 1080i and two of SD on a disc of 1080i
    /// (MPEG-2), 28 (26.5, the SD titles at 8 counted at 8.48).
    #[test]
    fn each_title_is_counted_at_the_step_the_build_encodes_it_at()
    -> Result<(), Box<dyn std::error::Error>> {
        use BdVideo::{Hd1080i59, Sd480i};
        let dir = disccraft_test_support::TempDir::new("hd-budget-as-built")?;
        let none = |_path: &Path| None::<u64>;
        for (name, interlaced, others) in AS_BUILT {
            let mut project = as_built(dir.path(), interlaced, others)?;
            for capacity in [Capacity::Bd25, Capacity::Bd50] {
                project.settings.capacity = capacity;
                for minutes in (22..=120_u32).step_by(7) {
                    let seconds = f64::from(minutes) * 60.0;
                    let probe = move |_path: &Path| Ok::<f64, DvdError>(seconds);
                    let found =
                        super::hd_budget_with(&project, &probe, &none)?.ok_or("no budget")?;
                    let at = format!("{name}, {capacity:?}, {minutes} min");
                    counted_as_built(&project, &found).map_err(|error| format!("{at}: {error}"))?;
                    assert!(
                        found.estimated_bytes() <= capacity.bytes(),
                        "{at}: {found:?}"
                    );
                }
            }
        }
        let four = [Sd480i; 4];
        for (name, (capacity, minutes), (interlaced, others), target) in [
            (
                "two of SD",
                (Capacity::Bd25, 90),
                (false, &four[..2]),
                15_000,
            ),
            (
                "four of SD",
                (Capacity::Bd25, 58),
                (false, &four[..]),
                16_000,
            ),
            (
                "four of SD",
                (Capacity::Bd50, 114),
                (false, &four[..]),
                16_500,
            ),
            (
                "1080i",
                (Capacity::Bd25, 62),
                (false, &[Hd1080i59][..]),
                16_000,
            ),
            (
                "SD of 1080i",
                (Capacity::Bd25, 66),
                (true, &four[..2]),
                28_000,
            ),
        ] {
            let mut project = as_built(dir.path(), interlaced, others)?;
            project.settings.capacity = capacity;
            let seconds = f64::from(minutes) * 60.0;
            let probe = move |_path: &Path| Ok::<f64, DvdError>(seconds);
            let found = super::hd_budget_with(&project, &probe, &none)?.ok_or("no budget")?;
            assert_eq!(found.target_kbps, target, "{name}, {capacity:?}: {found:?}");
            counted_as_built(&project, &found).map_err(|error| format!("{name}: {error}"))?;
        }
        Ok(())
    }

    /// M6.1745: the target of a Blu-ray whose titles are counted at the steps the build encodes them at (raised from what
    /// they were counted at: [`super::raise_as_built`]) never goes up as a title grows, by a frame (the disc's HD, or the
    /// first title beside it) or by a minute, from 50 minutes to 2 hours each, of HD beside two and four of SD, 1080i and
    /// SD, and SD of a disc of 1080i, on a BD-25: as a project is edited, its rates do not go up and down.
    #[test]
    fn the_target_counted_as_built_never_goes_up_as_a_title_grows()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = disccraft_test_support::TempDir::new("hd-budget-as-built-grows")?;
        let none = |_path: &Path| None::<u64>;
        let frame = 1001.0 / 24000.0;
        for at in [1, 2, 7, 8] {
            let (name, interlaced, others) = AS_BUILT.get(at).ok_or("no shape")?;
            let project = as_built(dir.path(), *interlaced, others)?;
            // (Of `seconds` each, the HD title and the first beside it `more` longer.)
            let target = |seconds: f64, (hd, first): (f64, f64)| -> Result<u32, DvdError> {
                let probe = move |path: &Path| {
                    Ok::<f64, DvdError>(match path.file_stem().and_then(|stem| stem.to_str()) {
                        Some("movie") => seconds + hd,
                        Some("other-0") => seconds + first,
                        _ => seconds,
                    })
                };
                let found = super::hd_budget_with(&project, &probe, &none)?;
                Ok(found.map_or(0, |found| found.target_kbps))
            };
            let mut last = u32::MAX;
            for minutes in 50..=120_u32 {
                let seconds = f64::from(minutes) * 60.0;
                let now = target(seconds, (0.0, 0.0))?;
                let at = format!("{name}, {minutes} min");
                assert!(now <= last, "{at}: {now} after {last}");
                for (more, of) in [((frame, 0.0), "HD"), ((0.0, frame), "the first beside it")] {
                    let longer = target(seconds, more)?;
                    assert!(
                        longer <= now,
                        "{at}, a frame more of {of}: {longer} of {now}"
                    );
                }
                last = now;
            }
        }
        Ok(())
    }
}
