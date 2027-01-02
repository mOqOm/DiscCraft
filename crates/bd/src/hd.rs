//! HD titles (ROADMAP M10): a timeline's video, or a slideshow's pictures (M10.6), encoded to H.264 at the disc's
//! HD format (`BdVideo`), or to MPEG-2 for the interlaced formats (1080i, M10.14), in place of its SD MPEG-2 video. The audio, chapters and timing stay those of the title's SD streams; subtitles are drawn
//! again at the HD size.

use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

use disccraft_bdmv::StreamCoding;
use disccraft_dvd::{SubtitleTracks, TitleSource, TitleStreams};
use disccraft_m2tsmux::{Graphic, StreamKind};
use disccraft_project::Tick;
use disccraft_project::{BdCodec, BdVideo};
use disccraft_project::{Project, TimelineId};
use disccraft_transcode::h264_hrd::{self, Hrd, Made, Unfixed};
use disccraft_transcode::h264_joins::{self, Joint};
use disccraft_transcode::hd::{
    AccessUnit, HdCodec, HdOptions, HdPart, HdStep, file_fits_the_buffer, keep_h264_to_the_buffer,
    made_over_its_target, read_h264_index, room_to_make_again, room_to_make_again_bytes,
    transcode_h264_part_told,
};

/// M6.1671: what follows a step's name (a file's, [`clips_encoded`]) while its video is encoded again to keep to its bit
/// rate (`disccraft_transcode::hd::HdStep::Again`): the window says so ("Transcoding … again to keep to its bit rate").
pub const STEP_AGAIN: &str = "\u{1f}again";

/// M6.1739: what follows a step's name (a file's, [`kept_clips`]) while its H.264, which goes on the disc as it is, is read
/// for whether DiscCraft's HRD messages are written in place of its own (`disccraft_dvd::h264_mended`: all of its pictures,
/// a minute or more of a long recording on a hard disk): the window says so ("Reading …").
pub const STEP_READ: &str = "\u{1f}read";

/// Ticks in a second (the project's time base).
const TICKS_PER_SECOND: i64 = 254_016_000_000;

/// The version of the HD encodes the cache keeps ([`cached_paths`]; 2: frame counts round to the nearest frame): another when
/// the encoder makes another stream of the same source and settings, so that one made before is not taken. M6.1564: the
/// test of `hd/pinned.rs` fails when a title's H.264 is another and this was not raised.
const ENCODE_VERSION: u8 = 2;

use crate::at_a_time;
use crate::at_pictures::{Places, Start};
use crate::chapter_gops::{Encode, Title as ChapterTitle, on_chapters};
use crate::clip_joins::in_time;
use crate::one_rate;
use crate::over_room::{self, chosen_rates};
use crate::own_times::as_they_say;
use crate::shown_again::shown_again;
use crate::{BdError, invalid, io_error};

/// The bitrates of the disc's HD menus (a still ignores them: it is coded at a fixed quantiser).
pub(crate) fn menu_rates(choice: BdCodec, video: BdVideo) -> (u32, u32) {
    // ([`codec`] makes no HEVC: an Ultra HD disc is not built, M12.43.)
    disccraft_dvd::hd_menu_kbps(codec(choice, video) == HdCodec::Mpeg2)
}

/// How the disc's HD video in format `video` is coded on a disc whose codec is `choice` (M12.28): MPEG-2 for the
/// interlaced formats unless the disc asks for H.264 (then coded as interlaced frames), else H.264.
pub(crate) fn codec(choice: BdCodec, video: BdVideo) -> HdCodec {
    if choice.mpeg2(video) {
        HdCodec::Mpeg2
    } else {
        HdCodec::H264
    }
}

/// The multiplexer's stream kind of the disc's HD video.
pub(crate) fn kind(choice: BdCodec, video: BdVideo) -> StreamKind {
    kind_of(codec(choice, video))
}

/// The multiplexer's stream kind of HD video coded as `codec`.
pub(crate) fn kind_of(codec: HdCodec) -> StreamKind {
    match codec {
        HdCodec::Mpeg2 => StreamKind::Mpeg2Video,
        // HEVC is never multiplexed onto a disc yet (M12.43: no Ultra HD Blu-ray), [`codec`] makes none.
        HdCodec::H264 | HdCodec::Hevc => StreamKind::H264Video,
    }
}

/// The clip and playlist attributes of video in the HD format `video` (`None` for SD): the format code (4 for
/// 1080i, 5 for 720p, 6 for 1080p), the frame rate code (1 23.976, 2 24, 3 25, 4 29.97, 6 50, 7 59.94; an
/// interlaced format has its frames' rate) and 16:9 (a 4:3 source is pillarboxed in the HD frame).
pub(crate) fn coding(choice: BdCodec, video: BdVideo) -> Option<StreamCoding> {
    coding_of(video, codec(choice, video))
}

/// [`coding`] of video in the format `video` that is coded as `codec` (a title whose own H.264 went on the disc as
/// it is, on a disc whose encoded video is MPEG-2).
pub(crate) fn coding_of(video: BdVideo, codec: HdCodec) -> Option<StreamCoding> {
    let (_, height, num, den) = video.hd()?;
    let video_format = if video.interlaced() {
        4
    } else if height >= 1080 {
        6
    } else {
        5
    };
    let frame_rate = match (num, den) {
        (24_000, 1001) => 1,
        (24, 1) => 2,
        (25, 1) => 3,
        (50, 1) => 6,
        (60_000, 1001) => 7,
        _ => 4,
    };
    Some(match codec {
        HdCodec::Mpeg2 => StreamCoding::Mpeg2Video {
            video_format,
            frame_rate,
            aspect: 3,
        },
        // As in [`kind_of`]: no HEVC on a disc yet.
        HdCodec::H264 | HdCodec::Hevc => StreamCoding::H264Video {
            video_format,
            frame_rate,
            aspect: 3,
        },
    })
}

/// The encoder's settings for the disc's HD format at a target and peak bitrate in kilobits per second; `None`
/// for SD.
pub(crate) fn options(
    choice: BdCodec,
    video: BdVideo,
    (target_kbps, max_kbps): (u32, u32),
) -> Option<HdOptions> {
    let (width, height, fps_num, fps_den) = video.hd()?;
    let codec = codec(choice, video);
    Some(HdOptions {
        width,
        height,
        fps_num,
        fps_den,
        target_kbps,
        max_kbps,
        codec,
        quality: disccraft_transcode::BEST_QUALITY,
        rendering: disccraft_transcode::Rendering::default(),
        mode: disccraft_transcode::RateMode::Vbr,
        // H.264 of a 1080i format: coded as interlaced frames (M12.28).
        interlaced: codec == HdCodec::H264 && video.interlaced(),
        wide: false,
        preset: Default::default(),
    })
}

/// M6.1336: the format a still clip of `timeline` is made in when its title is made in HD: the title's, as MPEG-2 (which
/// a disc of H.264 converts as it converts a video of MPEG-2). `None` for a title made as a DVD's, and for an HD format
/// MPEG-2 does not have (its stills are made as a DVD's and converted).
pub(crate) fn still_format(
    project: &Project,
    timeline: &disccraft_project::Timeline,
) -> Option<HdOptions> {
    if !disccraft_dvd::encodes_title(project, timeline) {
        return None;
    }
    let format = disccraft_dvd::title_bd_video(project, timeline);
    BdCodec::Mpeg2
        .mpeg2(format)
        .then(|| options(BdCodec::Mpeg2, format, (0, 0)))
        .flatten()
}

/// The encoder's settings for an SD title coded as `choice` says: an SD Blu-ray's H.264 (M10.41), and (M6.1414) one in an
/// SD format of its own `video` on another disc ([`BdVideo::Sd480i`]), in either codec. 720 x 480 at 29.97 or 720 x 576 at
/// 25 frames a second, coded as interlaced frames, shown 16:9 when `wide` (else 4:3), at a target and peak bitrate in
/// kilobits per second; `None` for HD, and for an SD disc's own MPEG-2 (a DVD's).
pub(crate) fn sd_options(
    project: &Project,
    (choice, video): (BdCodec, BdVideo),
    wide: bool,
    (target_kbps, max_kbps): (u32, u32),
) -> Option<HdOptions> {
    if !video.is_sd() || (video == BdVideo::Sd && !project.settings.bd_sd_h264()) {
        return None;
    }
    let ((width, height), (fps_num, fps_den)) = video.coded(project.settings.standard);
    let codec = codec(choice, video);
    Some(HdOptions {
        width,
        height,
        fps_num,
        fps_den,
        target_kbps,
        max_kbps,
        codec,
        quality: disccraft_transcode::BEST_QUALITY,
        rendering: disccraft_transcode::Rendering::default(),
        mode: disccraft_transcode::RateMode::Vbr,
        interlaced: codec == HdCodec::H264,
        wide,
        preset: Default::default(),
    })
}

/// What the cache's file names say of an SD Blu-ray's H.264 besides [`format_key`] (M10.41): its lines and whether it
/// is shown 16:9, and (M6.1215) that its colours are BT.601's (one made in BT.709 before is made again), and (M6.1313)
/// that it says the format's pixel shapes, an NTSC one its bottom field first where the pictures have no order of their
/// own (one made before is made again).
pub(crate) fn sd_key(options: &HdOptions) -> String {
    let bt601 = options.colours() != disccraft_transcode::hd::StreamColours::HD;
    format!(
        "-{}{}{}",
        options.height,
        if options.wide { "w" } else { "" },
        if bt601 { "-601-sar" } else { "" }
    )
}

/// The cache's name for the coding of `timeline`'s title in format `format` and `codec`, as [`hd_title`] names it (M6.1388:
/// with the narrower width of a title made at HDV's, `narrow`: [`title_narrow`]).
fn title_key(
    project: &Project,
    timeline: &disccraft_project::Timeline,
    (format, codec): (BdVideo, HdCodec),
    narrow: Option<u32>,
) -> String {
    let mut key = format_key(format, codec, narrow);
    let choice = if codec == HdCodec::Mpeg2 {
        BdCodec::Mpeg2
    } else {
        BdCodec::H264
    };
    if let Some(options) = sd_options(
        project,
        (choice, format),
        timeline.wide(&project.settings),
        (0, 0),
    ) {
        key.push_str(&sd_key(&options));
    }
    key
}

/// M6.1388: the narrower width `timeline`'s title in format `format` and `codec` is made at, as [`hd_title`] makes it
/// (M6.393, M6.1388: HDV's 1440, when most of its clips that go on as they are are that wide). A title's status, the Project
/// Preview's picture of a clip and Revert to Original look for its encodes there: they looked for them at the disc's width.
fn title_narrow(
    project: &Project,
    timeline: &disccraft_project::Timeline,
    format: BdVideo,
    codec: HdCodec,
) -> Option<u32> {
    let video = disccraft_dvd::BdVideoFormat::of_video(format)?;
    match codec {
        HdCodec::Mpeg2 => disccraft_dvd::narrow_mpeg2_width(project, timeline, video),
        HdCodec::H264 => disccraft_dvd::narrow_h264_width(project, timeline, video),
        HdCodec::Hevc => None,
    }
}

/// Whether a title of the coding `format` ([`format_key`], [`sd_key`]) is coded at `size`: pictures of another are scaled.
/// An SD one counts as of another size whatever it is: how its frame is shown depends on the title.
fn is_coded_at(format: &str, (width, height): (u32, u32)) -> bool {
    BdVideo::ALL
        .into_iter()
        .find(|video| format.starts_with(video.id()))
        .and_then(|video| Some((video.video_width()?, video.hd()?.1)))
        .is_some_and(|(own, lines)| {
            let own = if format.ends_with("-1440") { 1440 } else { own };
            (width, height) == (own, lines)
        })
}

/// The frames a second (numerator, denominator) of a title in format `format`, and whether it is interlaced.
fn title_rate(project: &Project, format: BdVideo) -> ((u32, u32), bool) {
    match format.hd().filter(|_| !format.is_sd()) {
        Some((_, _, num, den)) => ((num, den), format.interlaced()),
        None => (format.coded(project.settings.standard).1, format.is_sd()),
    }
}

/// Reads an HD title's access units from its cached streams one at a time, as the multiplexer writes them.
pub(crate) struct HdReader {
    /// The title's files, each with the offset its first byte and the number its first unit have in the title's
    /// stream.
    files: Vec<(u64, usize, HdSource)>,
    /// The one that is read now, by its place among them (M6.877: a title has hundreds, and a disc many titles; their
    /// units are asked for one after the other).
    open: std::sync::Mutex<Option<(usize, std::fs::File)>>,
    /// Each unit's offset and length.
    units: Vec<(u64, u32)>,
    /// M6.931: what its units say of a player's buffer ([`HdTitle::hrd`]).
    hrd: Option<Hrd>,
    /// M6.1158: the units that start a recording behind another one ([`HdTitle::joints`]).
    joints: Vec<(usize, Joint)>,
    /// M6.1159: the rate and the buffer the sequence headers of its MPEG-2 clips say ([`HdTitle::one_rate`]).
    rate: Option<one_rate::Said>,
    /// M6.1402: the units of recordings whose parameter set says no fixed frame rate ([`HdTitle::unfixed`]).
    unfixed: Vec<(std::ops::Range<usize>, Unfixed)>,
}

impl disccraft_m2tsmux::UnitData for HdReader {
    fn read(&self, unit: usize) -> std::io::Result<Vec<u8>> {
        let mut data = self.read_coded(unit)?;
        if let Some(unfixed) = self.unfixed(unit)
            && let Some(written) = unfixed.write(&data)
        {
            data = written;
        }
        if let Some(rate) = self.rate {
            one_rate::say(&mut data, rate);
            one_rate::say_no_delay(&mut data);
        }
        if let Some(joint) = self.joint(unit) {
            return Ok(joint.write(&data).unwrap_or(data));
        }
        Ok(match &self.hrd {
            // (One that is not made like the others stays as it is.)
            Some(hrd) => hrd.write(unit, &data).unwrap_or(data),
            None => data,
        })
    }

    fn len(&self, unit: usize) -> usize {
        let added = self.hrd.as_ref().map_or(0, |hrd| hrd.added(unit));
        let added = added + self.joint(unit).map_or(0, |_| h264_joins::MOST_ADDED);
        let added = added + self.unfixed(unit).map_or(0, Unfixed::added);
        self.units
            .get(unit)
            .map_or(0, |(_, len)| (*len as usize).saturating_add(added))
    }

    /// What is read as it was coded is as long as its index says; else it is read to know.
    fn size(&self, unit: usize) -> std::io::Result<usize> {
        let (offset, len) = self.units.get(unit).copied().unwrap_or_default();
        let file = self.files.partition_point(|(base, ..)| *base <= offset);
        let source = file.checked_sub(1).and_then(|file| self.files.get(file));
        match source {
            Some((_, _, HdSource::Encoded(_) | HdSource::File(_)))
                if self.hrd.is_none()
                    && self.joint(unit).is_none()
                    && self.unfixed(unit).is_none() =>
            {
                Ok(len as usize)
            }
            _ => disccraft_m2tsmux::UnitData::read(self, unit).map(|data| data.len()),
        }
    }
}

impl HdReader {
    /// What reads `units` out of `files` ([`HdTitle::streams`]) as they were coded.
    pub(crate) fn of(files: Vec<(u64, usize, HdSource)>, units: &[AccessUnit]) -> Self {
        Self {
            files,
            open: std::sync::Mutex::new(None),
            units: units.iter().map(|unit| (unit.offset, unit.len)).collect(),
            hrd: None,
            joints: Vec::new(),
            rate: None,
            unfixed: Vec::new(),
        }
    }

    /// M6.1402: what says no fixed frame rate in unit `unit`, if it is a recording's that does ([`HdTitle::unfixed`]).
    fn unfixed(&self, unit: usize) -> Option<&Unfixed> {
        let found = self.unfixed.iter().find(|(units, _)| units.contains(&unit));
        found.map(|(_, unfixed)| unfixed)
    }

    fn joint(&self, unit: usize) -> Option<&Joint> {
        let at = self
            .joints
            .binary_search_by_key(&unit, |(unit, _)| *unit)
            .ok()?;
        self.joints.get(at).map(|(_, joint)| joint)
    }

    /// Unit `unit` as it was coded.
    pub(crate) fn read_coded(&self, unit: usize) -> std::io::Result<Vec<u8>> {
        let (offset, len) = self.units.get(unit).copied().ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidInput, format!("no unit {unit}"))
        })?;
        // The file the unit is in: the last that starts at or before it (a unit lies in one file).
        let at = self
            .files
            .partition_point(|(base, ..)| *base <= offset)
            .checked_sub(1);
        let (at, (base, first, source)) = at
            .and_then(|at| Some((at, self.files.get(at)?)))
            .ok_or_else(|| {
                std::io::Error::new(std::io::ErrorKind::InvalidInput, format!("no unit {unit}"))
            })?;
        let mut open = self
            .open
            .lock()
            .map_err(|_| std::io::Error::other("the HD stream reader was poisoned"))?;
        let file = match open.take() {
            Some((opened, file)) if opened == at => file,
            _ => {
                let path = source.path();
                std::fs::File::open(path).map_err(|error| {
                    std::io::Error::new(error.kind(), format!("{}: {error}", path.display()))
                })?
            }
        };
        let file = &mut open.insert((at, file)).1;
        // Pictures left in their own file are read from it as access units.
        match source {
            HdSource::Samples(samples) => {
                return samples.read(file, unit.saturating_sub(*first));
            }
            HdSource::Transport(ts) => return ts.read(file, unit.saturating_sub(*first)),
            HdSource::Encoded(_) | HdSource::File(_) => {}
        }
        disccraft_transcode::hd::read_unit(file, offset.saturating_sub(*base), len)
    }
}

/// Where a part of a title's HD video is read from.
#[derive(Debug, Clone)]
pub(crate) enum HdSource {
    /// A cached elementary stream DiscCraft encoded.
    Encoded(PathBuf),
    /// A cached elementary stream that goes on the disc as it is, taken out of a file.
    File(PathBuf),
    /// The pictures of a Matroska or MP4 file whose H.264 goes on the disc as it is, left in that file.
    Samples(std::sync::Arc<disccraft_dvd::H264Samples>),
    /// The pictures of a transport stream whose H.264 goes on the disc as it is, left in that file (M6.367).
    Transport(std::sync::Arc<disccraft_dvd::TsUnits>),
}

impl HdSource {
    /// M6.1499: the file of the project its pictures are read from as the clip is written, where they are left in it.
    pub(crate) fn left_in_its_file(&self) -> Option<&Path> {
        matches!(self, Self::Samples(_) | Self::Transport(_)).then(|| self.path())
    }

    fn path(&self) -> &Path {
        match self {
            Self::Encoded(path) | Self::File(path) => path,
            Self::Samples(samples) => samples.path(),
            Self::Transport(ts) => ts.path(),
        }
    }

    /// M6.1349: the sequence parameter set of H.264 that goes on the disc as it is, whose HRD parameters and messages ask for
    /// more of a buffer than a player has, though it needs no more: DiscCraft's are written in their place
    /// ([`disccraft_dvd::hrd_rewritten`]).
    pub(crate) fn told(&self) -> Option<&[u8]> {
        match self {
            Self::Samples(samples) => samples.told(),
            Self::Transport(ts) => ts.told(),
            Self::Encoded(_) | Self::File(_) => None,
        }
    }

    /// M6.1778: [`Self::told`] part by part, where the recording's own sequence parameter set changes on the way
    /// ([`disccraft_dvd::h264_mended`]): the first of its access units each part has, and the set DiscCraft's HRD is written
    /// into there. Empty where its own stay.
    fn told_parts(&self) -> Vec<(usize, Vec<u8>)> {
        let parts = match self {
            Self::Samples(samples) => samples.told_parts(),
            Self::Transport(ts) => ts.told_parts(),
            Self::Encoded(_) | Self::File(_) => Vec::new(),
        };
        parts
            .into_iter()
            .map(|(from, set)| (from, set.to_vec()))
            .collect()
    }
}

/// A title's HD video.
pub(crate) struct HdTitle {
    /// The disc's HD format.
    pub(crate) video: BdVideo,
    /// How this title's video is coded: the disc's coding, or H.264 that went on the disc as it is.
    pub(crate) codec: HdCodec,
    /// The cached elementary streams (H.264 Annex B, or MPEG-2) that make the title's stream one after another
    /// (one for each clip and gap), each with the offset of its first byte in that stream. Read a unit at a time
    /// as the clip is written.
    pub(crate) streams: Vec<(u64, usize, HdSource)>,
    /// Its access units (offsets in the title's stream), time stamps in 90 kHz from 0.
    pub(crate) units: Vec<AccessUnit>,
    /// Frame size.
    pub(crate) width: u16,
    /// Frame height.
    pub(crate) height: u16,
    /// Frame rate (numerator, denominator).
    pub(crate) rate: (u32, u32),
    /// Subtitle tracks drawn at the HD size (and moved by `places`). M6.1545: kept until its clip is written, packed past
    /// what may be kept as drawn ([`SubtitleTracks`]).
    pub(crate) subtitles: SubtitleTracks,
    /// M6.1545: the units of the presentation graphics of `subtitles` from its video's start on, for
    /// [`over_room::check`]: worked out as they are drawn, as they are not kept so.
    pub(crate) graphics: Vec<Graphic>,
    /// M6.829: where its clips start, when that is not where the timeline has them.
    pub(crate) places: Option<Places>,
    /// When the first picture of each of its clips is shown (90 kHz from 0); none of a slideshow.
    pub(crate) clips: Vec<i64>,
    /// M6.1396: which of `streams` have pictures decoded at other times than they had in their own clip, for the clip
    /// behind them ([`join_hd_clips_moved`]); none where it is not known.
    pub(crate) moved: Vec<bool>,
    /// M6.1650: the files of its black in the cache (each stream and its index: [`black_part`]).
    pub(crate) black: Vec<PathBuf>,
    /// M6.1679: its clips whose video came out over its bit rate and was not encoded again to keep to it, the cache's drive
    /// having no room for it ([`encoded_told`]), each with its stream in the cache (M6.1711: one that several clips play is
    /// told once).
    pub(crate) kept_over: Vec<(PathBuf, crate::KeptOver)>,
}

impl HdTitle {
    /// A reader of its access units for the multiplexer.
    pub(crate) fn reader(&self) -> Result<HdReader, BdError> {
        for (_, _, source) in &self.streams {
            let path = source.path();
            let _ = std::fs::metadata(path).map_err(|error| io_error(path, error))?;
        }
        let mut reader = HdReader::of(self.streams.clone(), &self.units);
        let (hrd, together) = match self.together(&reader)? {
            Some(hrd) => (Some(hrd), true),
            None => (self.hrd(&reader)?, false),
        };
        reader.unfixed = self.unfixed(&reader, hrd.as_ref())?;
        reader.hrd = hrd;
        // (M6.1384: one buffer goes on through the title; a recording's first picture says its times like the others.)
        if !together {
            reader.joints = self.joints(&reader)?;
        }
        reader.rate = self.one_rate(&reader)?;
        Ok(reader)
    }

    /// M6.1159: the rate and the size of the buffer the sequence headers of its MPEG-2 clips say: the most any has, when they
    /// do not all say the same. M6.1171: those that go on the disc as they are as well.
    fn one_rate(&self, reader: &HdReader) -> Result<Option<one_rate::Said>, BdError> {
        if self.codec != HdCodec::Mpeg2 {
            return Ok(None);
        }
        let mut headers = Vec::new();
        for (_, first, source) in &self.streams {
            let unit = reader.read_coded(*first);
            let unit = unit.map_err(|error| io_error(source.path(), error))?;
            headers.extend(one_rate::said(&unit));
        }
        let most = headers.iter().copied().reduce(one_rate::Said::both);
        Ok(most.filter(|most| headers.iter().any(|own| own != most)))
    }

    /// M6.1402: its recordings that go on the disc as they are, say no buffer (nor are given DiscCraft's: `hrd`, which does
    /// not write into them) and say a fixed frame rate, with pictures missing here and there on the disc (M6.1398's
    /// [`disccraft_dvd::sei_times::pictures_missing`]: an MP4 or Matroska file's within M6.1158's span): their parameter set
    /// says no fixed rate ([`Unfixed`]), that one bit; not a bit of their pictures changes. (It said each picture is shown
    /// a frame after the one before, E.2.1, and the disc's check found that not so where one is missing.) Each with the
    /// title's access units it is.
    fn unfixed(
        &self,
        reader: &HdReader,
        hrd: Option<&Hrd>,
    ) -> Result<Vec<(std::ops::Range<usize>, Unfixed)>, BdError> {
        let mut found = Vec::new();
        if self.codec != HdCodec::H264 {
            return Ok(found);
        }
        let ends = self.streams.iter().skip(1).map(|(_, first, _)| *first);
        let ends = ends.chain(std::iter::once(self.units.len()));
        for ((_, first, source), end) in self.streams.iter().zip(ends) {
            let recorded = !matches!(source, HdSource::Encoded(_)) && source.told().is_none();
            if !recorded || hrd.is_some_and(|hrd| hrd.covers(*first)) {
                continue;
            }
            let units = self.units.get(*first..end).unwrap_or_default();
            let times: Vec<(i64, i64)> = units.iter().map(|unit| (unit.dts, unit.pts)).collect();
            if !disccraft_dvd::sei_times::pictures_missing(&times, self.rate) {
                continue;
            }
            let unit = reader.read_coded(*first);
            let unit = unit.map_err(|error| io_error(source.path(), error))?;
            found.extend(Unfixed::of(&unit).map(|unfixed| (*first..end, unfixed)));
        }
        Ok(found)
    }

    /// M6.1158: what the first pictures of its recordings say of a player's buffer where they go on the disc as they are behind
    /// another one, when that is not what they say themselves.
    fn joints(&self, reader: &HdReader) -> Result<Vec<(usize, Joint)>, BdError> {
        let mut found = Vec::new();
        if self.codec != HdCodec::H264 {
            return Ok(found);
        }
        for [(_, before, own), (_, first, next)] in self.streams.array_windows() {
            // (M6.1349: nor where DiscCraft's HRD is written in place of a recording's own.)
            let encoded = |source: &HdSource| {
                matches!(source, HdSource::Encoded(_)) || source.told().is_some()
            };
            let units = self.units.get(*before..*first).unwrap_or_default();
            let Some(period) = units.iter().rposition(|unit| unit.keyframe) else {
                continue;
            };
            if encoded(own) || encoded(next) {
                continue;
            }
            let read = |unit: usize, source: &HdSource| {
                let data = reader.read_coded(unit);
                data.map_err(|error| io_error(source.path(), error))
            };
            let (start, unit) = (read(before + period, own)?, read(*first, next)?);
            let time = self.units.get(*first).map_or(0, |unit| unit.dts);
            let last = units.get(period..).unwrap_or_default();
            let joint = Joint::new((&start, last), (&unit, time));
            found.extend(joint.map(|joint| (*first, joint)));
        }
        Ok(found)
    }

    /// M6.1384: the one buffer of a title of H.264 that mixes recordings that go on the disc as they are and say their buffer
    /// with parts that say DiscCraft's (its encodes: another clip, black, the pictures before a late first one, those between
    /// recordings; or a recording with DiscCraft's HRD, M6.1349), when DiscCraft's HRD parameters and messages can be written
    /// in the recordings' too ([`Hrd::together`]): the times and the buffer go on through the title, and every parameter set
    /// says that a decoder keeps as many frames. Each recording's pictures are read for it once: each is written as its first
    /// one is, and no longer than the multiplexer plans for (as M6.1349 reads a recording whose HRD it writes anew). Not a bit
    /// of a picture changes. M6.1388: a title of recordings alone has it too where they do not say alike whether they say
    /// a buffer, or how many frames a decoder keeps (where that changes at an IDR picture, a decoder that goes by H.264
    /// Annex C drops the pictures it has not shown yet: C.4.4); and a recording at level 3.2 says 4.1 then, which takes
    /// all it may be ([`Hrd::together`]). M6.1771: and where they say other buffers (their rates or sizes,
    /// [`h264_hrd::buffers_said`]): H.264 lets those change where the parameter set does (C.1.1), but what is published of
    /// a Blu-ray's does not say that they may within a clip, and the delays of the one after the other need not go on from
    /// it (C.3: at 40 Mbit/s and then 8, the second's first delay was longer than the time from when the picture before it
    /// was in); `check-disc --streams` goes by the first one's buffer all through. `None` otherwise, and in a
    /// title of one kind: [`HdTitle::hrd`] (as before: the parts say their own buffer, or those DiscCraft made say none;
    /// recordings that say alike, M6.1158). M6.1778: a recording with DiscCraft's HRD whose own sequence parameter set
    /// changes on the way is a part of it for each of its sets ([`HdSource::told_parts`]).
    fn together(&self, reader: &HdReader) -> Result<Option<Hrd>, BdError> {
        if self.codec != HdCodec::H264 {
            return Ok(None);
        }
        let mut parts = Vec::with_capacity(self.streams.len());
        let mut made = Vec::with_capacity(self.streams.len());
        // (Which of the streams each part is of.)
        let mut of_stream = Vec::with_capacity(self.streams.len());
        let mut says = false;
        // M6.1388: what each recording says of its buffer (whether it says one; M6.1771: which) and of the frames a decoder
        // keeps.
        let mut recorded = Vec::with_capacity(self.streams.len());
        // M6.1396: and whether one that says a buffer is decoded at other times than its own messages say.
        let mut moved = false;
        for (at, (_, first, source)) in self.streams.iter().enumerate() {
            let told = source.told_parts();
            if !told.is_empty() {
                for (from, set) in told {
                    parts.push((first.saturating_add(from), Some(set)));
                    made.push(Made::Told);
                    of_stream.push(at);
                }
                continue;
            }
            let (set, own) = match source {
                HdSource::Encoded(_) => {
                    let unit = reader.read_coded(*first);
                    let unit = unit.map_err(|error| io_error(source.path(), error))?;
                    (h264_hrd::parameter_set(&unit), Made::Encoded)
                }
                _ => {
                    let unit = reader.read_coded(*first);
                    let unit = unit.map_err(|error| io_error(source.path(), error))?;
                    let set = h264_hrd::parameter_set(&unit);
                    // (M6.1771: and which buffers it says.)
                    let buffers = set.as_deref().map(h264_hrd::buffers_said);
                    let buffers = buffers.unwrap_or_default();
                    let said = buffers.iter().any(Option::is_some);
                    says |= said;
                    moved |= said && self.moved.get(at).copied().unwrap_or(false);
                    let kept = h264_hrd::kept_by(&unit).map(|keeps| keeps.frames());
                    recorded.push((buffers, kept));
                    (set, Made::Recorded)
                }
            };
            parts.push((*first, set));
            made.push(own);
            of_stream.push(at);
        }
        let ours = made.iter().any(|made| *made != Made::Recorded);
        let alike = recorded.iter().all(|said| Some(said) == recorded.first());
        if !says || (!ours && alike && !moved) {
            return Ok(None);
        }
        let Some(hrd) = Hrd::together(&parts, &made, &self.units) else {
            return Ok(None);
        };
        let ends = parts.iter().skip(1).map(|(first, _)| *first);
        let ends = ends.chain(std::iter::once(self.units.len()));
        for ((((from, _), made), end), at) in parts.iter().zip(&made).zip(ends).zip(&of_stream) {
            if *made != Made::Recorded {
                continue;
            }
            let Some((base, _, source)) = self.streams.get(*at) else {
                return Ok(None);
            };
            if !self.written_whole(reader, &hrd, (*from, end), (*base, source))? {
                return Ok(None);
            }
        }
        Ok(Some(hrd))
    }

    /// Whether `hrd`'s parameters and messages are written into each of the title's access units `from..end`, a recording's
    /// (`source`, whose first byte is `base` in the title's stream), as into its first one, and no longer than the
    /// multiplexer plans for ([`Hrd::added`]; [`HdTitle::together`]). M6.1388: told once, then remembered in the media cache
    /// by the file (its path, size and time), which of its pictures they are and what is written into its first one (the
    /// parameter set: what is written into the others does not depend on the rest of the title but for that and where
    /// the periods start, at its key pictures), so that a build again does not read the recording again for it.
    fn written_whole(
        &self,
        reader: &HdReader,
        hrd: &Hrd,
        (from, end): (usize, usize),
        (base, source): (u64, &HdSource),
    ) -> Result<bool, BdError> {
        use std::hash::{Hash, Hasher};
        let read = |unit: usize| {
            reader
                .read_coded(unit)
                .map_err(|error| io_error(source.path(), error))
        };
        let first = read(from)?;
        let Some(written) = hrd.write(from, &first) else {
            return Ok(false);
        };
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        written.hash(&mut hasher);
        for unit in self.units.get(from..end).unwrap_or_default() {
            (unit.offset.saturating_sub(base), unit.len, unit.keyframe).hash(&mut hasher);
        }
        let kind = format!("h264together1{:016x}", hasher.finish());
        if let Some(known) = disccraft_transcode::cached_blob(&kind, source.path()) {
            return Ok(known == [1]);
        }
        let mut whole = true;
        for unit in from..end {
            let data = read(unit)?;
            let written = hrd.write(unit, &data);
            let longest = data.len().saturating_add(hrd.added(unit));
            if written.is_none_or(|written| written.len() > longest) {
                whole = false;
                break;
            }
        }
        disccraft_transcode::store_blob(&kind, source.path(), &[u8::from(whole)]);
        for_tests::read_through(source.path());
        Ok(whole)
    }

    /// M6.931: what the title's units (read by `reader`) say of a player's buffer: those of H.264 that DiscCraft encoded,
    /// all of it (M6.934: whichever encoder made each of its files). M6.933: in another title, what NVIDIA's encoder said of
    /// its own in the encodes of earlier versions is taken out (M6.1165: and they say that a decoder keeps as many frames as
    /// the clips do that go on the disc as they are). M6.1349: and those that go on as they are with DiscCraft's HRD in place
    /// of their own ([`HdSource::told`]), as they are DiscCraft's (M6.1778: part by part, [`HdSource::told_parts`]). `None`:
    /// they go on the disc as they are.
    fn hrd(&self, reader: &HdReader) -> Result<Option<Hrd>, BdError> {
        if self.codec != HdCodec::H264 {
            return Ok(None);
        }
        let mut recorded = Vec::new();
        let mut parts = Vec::with_capacity(self.streams.len());
        for (_, first, source) in &self.streams {
            let told = source.told_parts();
            if !told.is_empty() {
                let told = told.into_iter();
                parts.extend(told.map(|(from, set)| (first.saturating_add(from), Some(set))));
                continue;
            }
            let unit = reader
                .read_coded(*first)
                .map_err(|error| io_error(source.path(), error))?;
            let encoded = matches!(source, HdSource::Encoded(_));
            if !encoded {
                recorded.extend(h264_hrd::kept_by(&unit));
            }
            let set = encoded.then(|| h264_hrd::parameter_set(&unit)).flatten();
            parts.push((*first, set));
        }
        Ok(Hrd::beside(&parts, &recorded, &self.units))
    }

    /// One frame in 90 kHz units.
    pub(crate) fn frame_90k(&self) -> i64 {
        let (num, den) = self.rate;
        i64::from(den)
            .saturating_mul(90_000)
            .checked_div(i64::from(num.max(1)))
            .unwrap_or(3003)
    }
}

/// M6.931: the buffer of a menu's video coded as `codec` ([`HdTitle::hrd`]): its access units are `units`, `first` the first
/// one's bytes.
pub(crate) fn menu_hrd(codec: HdCodec, first: &[u8], units: &[AccessUnit]) -> Option<Hrd> {
    if codec != HdCodec::H264 {
        return None;
    }
    Hrd::new(&h264_hrd::parameter_set(first)?, units)
}

/// The HD format `title` is made in: a timeline's its video's own (M6.325) or the project's, a slideshow's the
/// project's.
pub(crate) fn title_video(project: &Project, title: &TitleStreams) -> BdVideo {
    source_video(project, title.source)
}

/// [`title_video`] of the title from `source`.
fn source_video(project: &Project, source: TitleSource) -> BdVideo {
    match source {
        TitleSource::Timeline(id) => project
            .timelines
            .get(&TimelineId(id))
            .map_or(project.settings.bd_video, |timeline| {
                disccraft_dvd::title_bd_video(project, timeline)
            }),
        TitleSource::Slideshow(_) => project.settings.bd_video,
    }
}

/// The codec choice the title from `source` is made with: a timeline's its video's own (M10.39) or the project's, a
/// slideshow's the project's.
fn source_codec(project: &Project, source: TitleSource) -> BdCodec {
    match source {
        TitleSource::Timeline(id) => project
            .timelines
            .get(&TimelineId(id))
            .map_or(project.settings.bd_codec, |timeline| {
                disccraft_dvd::title_bd_codec(project, timeline)
            }),
        TitleSource::Slideshow(_) => project.settings.bd_codec,
    }
}

/// The rates (target and peak, kilobits per second) `title` is encoded at from the project's `budget`: those of
/// its codec ([`disccraft_dvd::HdBudget::rates_for`]); nothing without a budget.
pub(crate) fn title_rates(
    project: &Project,
    title: &TitleStreams,
    budget: Option<&disccraft_dvd::HdBudget>,
) -> (u32, u32) {
    source_rates(project, title.source, budget)
}

/// [`title_rates`] of the title from `source`.
fn source_rates(
    project: &Project,
    source: TitleSource,
    budget: Option<&disccraft_dvd::HdBudget>,
) -> (u32, u32) {
    budget.map_or((0, 0), |budget| {
        let video = source_video(project, source);
        budget.rates_for(video, source_codec(project, source).mpeg2(video))
    })
}

/// The options a title from `source`, shown 16:9 when `wide`, is encoded with at `rates`: in its HD format, an SD
/// Blu-ray's H.264 (M10.41), or (M6.1414) an SD format of its own. `None` when the disc's titles are not encoded for the
/// Blu-ray.
fn title_options(
    project: &Project,
    source: TitleSource,
    wide: bool,
    rates: (u32, u32),
) -> Option<HdOptions> {
    let (choice, video) = (source_codec(project, source), source_video(project, source));
    options(choice, video, rates).or_else(|| sd_options(project, (choice, video), wide, rates))
}

/// The options a slideshow's pictures are encoded with: `options` at the width the format `video` is coded at (M10.40:
/// 1440 for the 1440 x 1080 formats; the graphics stay the frame's 1920).
fn slideshow_options(options: &HdOptions, video: BdVideo) -> HdOptions {
    HdOptions {
        width: video.video_width().unwrap_or(options.width),
        ..options.clone()
    }
}

/// M6.1290: whether slideshow `id` is rendered into `cache_dir` as [`hd_title`] encodes it at the rates of `budget`, and
/// with the sound it is built with. A show's title is shown in the project's shape (as `disccraft_dvd` loads it).
/// M6.1300: and each slide's tile.
pub(crate) fn slideshow_rendered(
    project: &Project,
    id: u64,
    cache_dir: &Path,
    budget: Option<&disccraft_dvd::HdBudget>,
) -> disccraft_dvd::RenderedShow {
    let source = TitleSource::Slideshow(id);
    let rates = source_rates(project, source, budget);
    let video = source_video(project, source);
    let Some(slideshow) = project.slideshows.get(&id) else {
        return disccraft_dvd::RenderedShow::default();
    };
    let Some(options) = title_options(project, source, project.settings.widescreen, rates) else {
        return disccraft_dvd::RenderedShow::not(slideshow);
    };
    disccraft_dvd::hd_slideshow_rendered(
        project,
        slideshow,
        cache_dir,
        &slideshow_options(&options, video),
    )
}

/// The part of the cache's file names that says how a title's video is coded: the format's id, then the coding
/// when it is not the format's automatic one (1080i as H.264, M12.28; a progressive format as MPEG-2, M10.39), then
/// HDV's narrower width (M6.388; M6.1388: of H.264 too).
pub(crate) fn format_key(video: BdVideo, codec: HdCodec, narrow: Option<u32>) -> String {
    let mut key = video.id().to_owned();
    let mpeg2 = codec == HdCodec::Mpeg2;
    if mpeg2 != BdCodec::Auto.mpeg2(video) {
        key.push_str(if mpeg2 { "-mpeg2" } else { "-h264" });
    }
    if let Some(narrow) = narrow {
        key.push_str(&format!("-{narrow}"));
    }
    key
}

/// The most titles made side by side ([`hd_titles`]).
const MOST_TITLES_AT_ONCE: usize = 4;

/// The HD video of every title (see [`hd_title`]), several made side by side (M6.368): the MPEG-2 encoder of a
/// 1080i title works on one core, so titles made one after another left most of the machine idle (long H.264 is encoded in
/// several stretches at a time by itself, M6.1050, and short clips are several at a time, M6.1097: no more of them for all the
/// titles together than for one). One title for every eight cores, up to [`MOST_TITLES_AT_ONCE`]; the progress of each comes
/// back here. The first failure is returned: no further title is started after it, and those being made are given up.
/// M6.1398: with what of the titles' video DiscCraft converted at a rate it worked out itself is not in time, which does
/// not stop the build ([`over_room::check`]).
pub(crate) fn hd_titles(
    project: &Project,
    titles: &[TitleStreams],
    cache_dir: &Path,
    budget: Option<&disccraft_dvd::HdBudget>,
    progress: &mut dyn FnMut(&str, f32),
) -> Result<(Vec<Option<HdTitle>>, Vec<disccraft_dvd::ClipOverRoom>), BdError> {
    let made = |title: &TitleStreams, progress: &mut dyn FnMut(&str, f32)| {
        let rates = title_rates(project, title, budget);
        let made = hd_title(project, title, cache_dir, rates, progress)?;
        let late = match &made {
            Some(made) => over_room::check(project, title, made)?,
            None => None,
        };
        Ok((made, late))
    };
    let made = several_titles(project, titles, &made, progress)?;
    let (made, late): (Vec<_>, Vec<_>) = made.into_iter().unzip();
    Ok((made, late.into_iter().flatten().collect()))
}

/// M6.1097: the HD video of every title is made, several side by side as in a build, for the build that finds it in the cache.
/// M6.1655: each title's, as [`hd_titles`] (for the notes of its black).
pub(crate) fn encode_titles(
    project: &Project,
    titles: &[TitleStreams],
    cache_dir: &Path,
    budget: Option<&disccraft_dvd::HdBudget>,
    progress: &mut dyn FnMut(&str, f32),
) -> Result<Vec<Option<HdTitle>>, BdError> {
    let made = |title: &TitleStreams, progress: &mut dyn FnMut(&str, f32)| {
        let rates = title_rates(project, title, budget);
        hd_title(project, title, cache_dir, rates, progress)
    };
    several_titles(project, titles, &made, progress)
}

/// What `made` makes of each of the `titles`, several at a time.
fn several_titles<R: Send>(
    project: &Project,
    titles: &[TitleStreams],
    made: &(dyn Fn(&TitleStreams, &mut dyn FnMut(&str, f32)) -> Result<R, BdError> + Sync),
    progress: &mut dyn FnMut(&str, f32),
) -> Result<Vec<R>, BdError> {
    let workers = disccraft_transcode::threads()
        .div_euclid(8)
        .clamp(1, MOST_TITLES_AT_ONCE)
        .min(titles.len());
    // M6.1031: a title that a player would not have in time stops the build as soon as its video is made, and those that may
    // be one are made first.
    let sources: Vec<TitleSource> = titles.iter().map(|title| title.source).collect();
    let order = over_room::order(project, &sources);
    let build = disccraft_dvd::FoundForABuild::current();
    at_a_time::each(
        (titles, &order),
        workers,
        &|title, report| {
            // M6.1571: what each file's clips make of it found once on each thread too, as on the build's own
            // (M6.1243): a title of 99 clips of one file went through every clip of the project for each of its clips.
            // And what is found of a file's H.264 that goes on as it is, kept for the build's clips.
            let _same = disccraft_dvd::ProjectLook::new(project);
            let _found = disccraft_dvd::FoundForABuild::joined(build);
            let made = made(title, &mut |label, fraction| {
                report((label.to_owned(), fraction));
            });
            // M6.1760: the readers of the files its conversions went through are let go of as it ends, with the pictures
            // they decoded ahead, of those that nothing goes through now (as at the end of the build, M6.1563): they were
            // kept to the build's end, eight of them at most, and the build of ten 20-second 1080p H.264 files, four titles
            // at a time, had 1.2 GB more at its peak (4.7 GB) from the fifth title on. One asked for again is opened again.
            disccraft_dvd::let_go_of_converted_pictures();
            made
        },
        &mut |_, (label, fraction)| progress(&label, fraction),
    )
}

/// The lock of the cache file `path` while it is made (M6.368): titles made side by side may play the same clip,
/// whose encode the second waits for and then finds made. (The cache's, M6.1188: sound made side by side shares it.)
pub(crate) use disccraft_dvd::cache::making;

/// The HD video of `title` when the disc's titles are HD: a timeline's video or a slideshow's pictures, encoded
/// once at `rates` (target and peak, kilobits per second: [`title_rates`]) in its format ([`title_video`]) and kept
/// in `cache_dir` (a timeline's by the video file, its size and time, the format and the rates).
pub(crate) fn hd_title(
    project: &Project,
    title: &TitleStreams,
    cache_dir: &Path,
    rates: (u32, u32),
    progress: &mut dyn FnMut(&str, f32),
) -> Result<Option<HdTitle>, BdError> {
    let video = title_video(project, title);
    let video_format = video;
    // An HD title, an SD Blu-ray's H.264 one (M10.41), or an SD one of a format of its own (M6.1414).
    let Some(options) = title_options(project, title.source, title.wide, rates) else {
        return Ok(None);
    };
    let (width, height, fps_num, fps_den) = (
        options.width,
        options.height,
        options.fps_num,
        options.fps_den,
    );
    let size = |value: u32| u16::try_from(value).map_err(|_| invalid("HD size too large"));
    // The width the format's video is coded at (M10.40: 1440 for the 1440 x 1080 formats; the graphics stay the
    // frame's 1920).
    let coded_width = video.video_width().unwrap_or(width);
    let id = match title.source {
        TitleSource::Timeline(id) => id,
        TitleSource::Slideshow(id) => {
            let slideshow = project
                .slideshows
                .get(&id)
                .ok_or_else(|| invalid("slideshow does not exist"))?;
            let encode = slideshow_options(&options, video);
            let (es, index) = disccraft_dvd::encode_hd_slideshow(
                project, slideshow, cache_dir, &encode, progress,
            )
            .map_err(|error| BdError::Prepare(error.to_string()))?;
            let units =
                read_h264_index(&index).map_err(|error| BdError::Prepare(error.to_string()))?;
            // The slides' subtitles (Create Subtitle), drawn for the HD frame.
            let subtitles = disccraft_dvd::slide_subtitles_sized(
                project,
                slideshow,
                title,
                Some((size(width)?, size(height)?)),
            )
            .map_err(|error| BdError::Prepare(error.to_string()))?;
            return Ok(Some(HdTitle {
                video,
                codec: options.codec,
                streams: vec![(0, 0, HdSource::Encoded(es))],
                units,
                width: size(width)?,
                height: size(height)?,
                rate: (fps_num, fps_den),
                subtitles: SubtitleTracks::of(subtitles),
                graphics: Vec::new(),
                places: None,
                clips: Vec::new(),
                moved: Vec::new(),
                black: Vec::new(),
                kept_over: Vec::new(),
            }));
        }
    };
    let timeline = project
        .timelines
        .get(&TimelineId(id))
        .ok_or_else(|| invalid("timeline does not exist"))?;
    // Each video clip is encoded by itself (its trimmed part only) and kept in the cache; the title is the clips
    // one after another. Every encode starts with an IDR picture and its parameter sets, so the join decodes.
    let standard_rate = standard_rate(project);
    let videos = timeline.videos();
    let plans = clip_pictures(project, timeline, (fps_num, fps_den));
    let format = disccraft_dvd::BdVideoFormat {
        width: coded_width,
        height,
        rate: (fps_num, fps_den),
        interlaced: video_format.is_sd() || video_format.interlaced(),
    };
    // M6.388 / M6.393: a title whose clips that go on as they are are mostly HDV's 1440 x 1080 is made at 1440: those
    // join as they are, and its other clips and gaps are encoded at 1440 (shown 16:9). The disc's graphics stay
    // 1920 x 1080. (A 1440 x 1080 format's title is that wide anyway: M10.40.) M6.1388: an H.264 title too (a camcorder's
    // AVCHD, a broadcast recording), whose frame then stays one size from part to part; its 1920 x 1080 clips that go on as
    // they are stay so.
    let narrow = match options.codec {
        _ if coded_width != width => None,
        HdCodec::Mpeg2 => disccraft_dvd::narrow_mpeg2_width(project, timeline, format),
        HdCodec::H264 => disccraft_dvd::narrow_h264_width(project, timeline, format),
        HdCodec::Hevc => None,
    };
    let title_width = narrow.unwrap_or(coded_width);
    let options = HdOptions {
        width: title_width,
        ..options
    };
    // Another coding of the format is another stream: another cache file.
    let mut key = format_key(video, options.codec, narrow);
    if video.is_sd() {
        key.push_str(&sd_key(&options));
    }
    let format_id = key.as_str();
    // Which of the parts is each clip's first own one, and which picture of it is the clip's first (M6.990: not its first
    // when the clip goes on from the one before). M6.1165: and how many of the clip's are not shown before that.
    let mut firsts: Vec<(usize, u64, u64)> = Vec::with_capacity(videos.len());
    // M6.1165: the picture of the title that what comes next starts with.
    let mut at = 0_u64;
    // How each part that was encoded was made (M6.877; `None`: the black of a gap).
    let mut encodes = std::collections::BTreeMap::new();
    // M6.1620: how many pictures each part of black is (a gap's, a timeline of sound alone's, the black after the video:
    // `None` in `encodes`). [`on_chapters`] makes it, once, with a group of pictures at each chapter in it: it was made whole
    // here first, and made again in pieces when a chapter was in it.
    let mut blacks = std::collections::BTreeMap::new();
    let (parts, title_codec, kept_over) = {
        let mut parts = Vec::with_capacity(videos.len());
        let mut to_encode = Vec::new();
        let mut title_codec = options.codec;
        for (clip, video) in videos.iter().enumerate() {
            if firsts.len() > clip {
                // (Part of the file with the one before it.)
                continue;
            }
            let asset = project
                .assets
                .get(video)
                .ok_or_else(|| invalid("timeline video does not exist"))?;
            let media = asset.media_file();
            let source: &Path = &media;
            let trim = timeline.video_trim(clip);
            // The empty stretch in front of the clip plays black.
            let gap = timeline.video_gap(clip);
            let pictures = plans.get(clip).copied().unwrap_or_default();
            if gap > 0 {
                disccraft_dvd::check_gap_length(project, timeline, gap)
                    .map_err(|error| BdError::Prepare(error.to_string()))?;
                let _ = encodes.insert(parts.len(), None);
                let black = pictures.start.saturating_sub(at).max(1);
                let _ = blacks.insert(parts.len(), black);
                parts.push(to_be_black());
                at = at.saturating_add(black);
            }
            // M6.1614: the black a timeline of sound alone plays (`disccraft_dvd::as_built` gives it a DVD's black video) is
            // made as a gap's black is, in the title's coding and in seconds, a group of pictures at each chapter in it; Keep
            // Source Video has nothing to copy in it. It was converted picture by picture: on an HD disc, five minutes of
            // sound took half a minute, a quarter of an hour of the processor's time and 2.4 GB.
            if disccraft_dvd::is_built_black(source) {
                let (own, _) = pictures.starting(at, (standard_rate, (fps_num, fps_den)));
                let black = own.unwrap_or(pictures.natural).max(1);
                firsts.push((parts.len(), 0, 0));
                let _ = encodes.insert(parts.len(), None);
                let _ = blacks.insert(parts.len(), black);
                parts.push(to_be_black());
                at = at.saturating_add(black);
                continue;
            }
            // Video that fits the disc goes on it as it is ([`kept_clips`]); anything else is encoded. A Blu-ray preset of
            // its own transcodes it all the same (Encore's preset picked for a compliant asset).
            let forced = asset.bluray_transcode.is_some();
            // The legacy mux may accept nearby rates. In source-only mode we must not silently retime them.
            if project.settings.bd_source_video_only && !forced {
                let (num, den) = disccraft_transcode::source_frame_rate(source)
                    .map_err(|error| BdError::Prepare(format!("{}: {error}", asset.name)))?;
                // M6.738: as near as a clip that goes on as it is must be (M6.737: 24 is not 23.976), so a rate
                // a file gives only rounded is not refused.
                let fps = f64::from(num) / f64::from(den.max(1));
                if !disccraft_dvd::same_bd_rate(fps, (fps_num, fps_den)) {
                    return Err(BdError::Prepare(format!(
                        "{}: clip {} has source frame rate {num}/{den}, not the selected {fps_num}/{fps_den}; choose a matching profile or select an explicit transcode preset",
                        asset.name,
                        clip.saturating_add(1)
                    )));
                }
            }
            // M6.990: with the clips after it that are one part of the file with it, if that can be; else by itself.
            let (count, stretch) = timeline.video_stretch(clip);
            let mut tried = vec![(count, stretch)];
            if count > 1 {
                tried.push((1, trim));
            }
            let mut kept = None;
            for (count, trim) in tried.into_iter().filter(|_| !forced) {
                let starts: Vec<u32> = (clip..clip.saturating_add(count))
                    .skip(1)
                    .map(|clip| timeline.video_trim(clip).start)
                    .collect();
                kept = kept_clips(
                    project,
                    (cache_dir, source, asset),
                    (trim, &starts),
                    (video_format, format, &options),
                    Room {
                        // The only clip of its title.
                        alone: count == videos.len() && gap == 0,
                        held: plans
                            .get(clip.saturating_add(count).saturating_sub(1))
                            .is_some_and(|plan| plan.held),
                        start: at,
                        until: plans
                            .get(clip.saturating_add(count).saturating_sub(1))
                            .and_then(|plan| plan.until),
                        last: clip.saturating_add(count) >= videos.len(),
                    },
                    progress,
                )?;
                if kept.is_some() {
                    break;
                }
            }
            if let Some(kept) = kept {
                firsts.push((parts.len(), 0, 0));
                firsts.extend(kept.later.iter().map(|into| (parts.len(), *into, 0)));
                let pictures = |part: &(_, Vec<_>)| frames_of(&part.1, (fps_num, fps_den));
                at = at.saturating_add(kept.parts.iter().map(pictures).sum());
                parts.extend(kept.parts);
                title_codec = kept.codec;
                continue;
            }
            if project.settings.bd_source_video_only && !forced {
                return Err(BdError::Prepare(format!(
                    "{}: clip {} cannot be copied to the selected HD Blu-ray profile as edited; choose a compatible profile or select an explicit transcode preset",
                    asset.name,
                    clip.saturating_add(1)
                )));
            }
            let (own, hidden) = pictures.starting(at, (standard_rate, (fps_num, fps_den)));
            firsts.push((parts.len(), 0, hidden));
            at = at.saturating_add(own.unwrap_or(pictures.natural));
            // The clip's own bit rate (M6.251), when its asset has one.
            let chosen = chosen_rates(project, timeline, asset, clip_rates(asset, rates));
            let (es, index, scan) = cached_paths(
                cache_dir,
                source,
                (
                    (format_id, title_rate(project, video_format)),
                    chosen,
                    clip_coding(asset),
                ),
                Stretch::Clip(trim, own, hidden),
            )?;
            let options = clip_options(&options, asset, chosen);
            let hidden = u32::try_from(hidden).map_err(|_| invalid("trim point out of range"))?;
            let range = (
                Tick(
                    trim_tick(trim.start, standard_rate)?
                        .0
                        .saturating_add(trim_tick(hidden, (fps_num, fps_den))?.0),
                ),
                trim.end
                    .map(|end| trim_tick(end, standard_rate))
                    .transpose()?,
            );
            let encode = Encode {
                source: source.to_path_buf(),
                from: range.0,
                options,
                coding: clip_coding(asset),
                label: format!("HD: {}", asset.name),
            };
            // (What it is made of, once the title's other clips are known.)
            to_encode.push(ToEncode {
                part: parts.len(),
                name: asset.name.clone(),
                encode: encode.clone(),
                files: (es.clone(), index, scan),
                own: HdPart {
                    range,
                    pictures: own,
                    between: false,
                    like: None,
                    like_pictures: None,
                },
            });
            let _ = encodes.insert(parts.len(), Some(encode));
            parts.push((HdSource::Encoded(es), Vec::new()));
        }
        // M6.1344: black after the video, up to the end of the sound (Encore CS6 makes a title as long as its longest audio
        // track; M6.1348: or its subtitles, or a chapter left past them), in the title's coding: that of a clip that goes
        // on as it is alone, too (as all its black is made, in [`on_chapters`]).
        if let Some((_, title_end)) = disccraft_dvd::black_after_video(project, timeline) {
            disccraft_dvd::check_title_length(project, timeline, title_end)
                .map_err(|error| BdError::Prepare(error.to_string()))?;
            let end = hd_pictures(u64::from(title_end), standard_rate, (fps_num, fps_den));
            let black = end.saturating_sub(at);
            if black > 0 {
                let _ = encodes.insert(parts.len(), None);
                let _ = blacks.insert(parts.len(), black);
                parts.push(to_be_black());
            }
        }
        let mut kept_over = Vec::new();
        for (clip, (units, over)) in to_encode.iter().zip(clips_encoded(&to_encode, progress)?) {
            // M6.1679: what came out over its rate and was not made again, for want of room.
            if over {
                kept_over.push((
                    clip.files.0.clone(),
                    kept_over_of(TimelineId(id), clip, &units),
                ));
            }
            if let Some((_, made)) = parts.get_mut(clip.part) {
                *made = units;
            }
        }
        (parts, title_codec, kept_over)
    };
    // The clips and gaps one after another. Each is read from its own cache file as the clip is written: hours
    // of video are never held in memory, nor written a second time as one file.
    let mut before = 0_u64;
    let starts: Vec<u64> = parts
        .iter()
        .enumerate()
        .map(|(number, (_, units))| {
            let start = before;
            let pictures = blacks
                .get(&number)
                .copied()
                .unwrap_or_else(|| frames_of(units, (fps_num, fps_den)));
            before = before.saturating_add(pictures);
            start
        })
        .collect();
    // (A clip always has a part.)
    let first_pictures: Vec<u64> = firsts
        .iter()
        .map(|(first, into, _)| {
            let first = starts.get(*first).copied().unwrap_or(before);
            first.saturating_add(*into)
        })
        .collect();
    let places = {
        let clips = plans.iter().zip(&first_pictures).zip(&firsts);
        let clips = clips.map(|((clip, first), (_, into, hidden))| Start {
            frame: clip.frame,
            picture: *first,
            hidden: *hidden,
            goes_on: *into > 0,
        });
        Places::of(clips, standard_rate, (fps_num, fps_den))
    };
    let clips = first_pictures
        .iter()
        .map(|first| {
            let first = i64::try_from(*first).ok()?;
            frame_to_90k(first, (fps_num, fps_den))
        })
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| invalid("HD video too long"))?;
    // M6.877: a group of pictures on each chapter, where its clip was encoded.
    let chapters: Vec<i64> = title
        .chapter_starts
        .iter()
        .map(|time| places.as_ref().map_or(*time, |places| places.time(*time)))
        .collect();
    // (The black of a chapter in the black after the video is in the title's coding, M6.1344.)
    let (made_key, made_options) = in_coding(video, narrow, &options, title_codec);
    let made = ChapterTitle {
        cache_dir,
        format: &made_key,
        rate: title_rate(project, video_format),
        options: &made_options,
    };
    let mut black = Vec::new();
    let pieces = on_chapters(
        parts,
        (&encodes, &starts, &blacks),
        &chapters,
        &made,
        (progress, &mut black),
    )?;
    // M6.1030: and the joins in the player's buffer in time.
    let parts = in_time(pieces, &made, progress)?;
    let parts = if title_codec == HdCodec::H264 {
        // M6.1383: a picture alone (a chapter's group of one, a gap of one) apart from the IDR pictures beside it.
        let parts = crate::alone::told_apart(parts)?;
        as_they_say(parts, (fps_num, fps_den))
    } else {
        parts
    };
    let (streams, units, moved) = join_hd_clips_moved(parts, (fps_num, fps_den))?;
    // M6.1488: as they were drawn for the build's check of the project. M6.1545: one track at a time, its graphics worked
    // out as it is moved where its pictures are.
    let frame = (size(width)?, size(height)?);
    let start = crate::clip::to_90k(title.first_pts)?;
    let mut graphics = Vec::new();
    let subtitles =
        disccraft_dvd::bd_subtitles(project, timeline, title.first_pts, frame, &mut |track| {
            if let Some(places) = &places {
                places.move_subtitles(track, title.first_pts);
            }
            graphics.extend(disccraft_dvd::subtitle_graphics(
                std::slice::from_ref(track),
                frame,
                start,
            ));
        })
        .map_err(|error| BdError::Prepare(error.to_string()))?;
    // (As `subtitle_graphics` has those of all the tracks.)
    graphics.sort_by_key(|unit| unit.decoded);
    Ok(Some(HdTitle {
        video: video_format,
        codec: title_codec,
        streams,
        units,
        width: size(width)?,
        height: size(height)?,
        rate: (fps_num, fps_den),
        subtitles,
        graphics,
        places,
        clips,
        moved,
        black,
        kept_over,
    }))
}

/// The key of the format `video` (`narrow`: a narrower title's width, M6.393 / M6.1388) in `codec`, and `options` in it: a title's
/// own (M6.1344: a clip that goes on the disc as it is alone may be of the other coding than the disc's).
fn in_coding(
    video: BdVideo,
    narrow: Option<u32>,
    options: &HdOptions,
    codec: HdCodec,
) -> (String, HdOptions) {
    let options = HdOptions {
        codec,
        ..options.clone()
    };
    let mut key = format_key(video, codec, narrow);
    if video.is_sd() {
        key.push_str(&sd_key(&options));
    }
    (key, options)
}

/// A clip of a title that is encoded.
struct ToEncode {
    /// Which of the title's parts it is.
    part: usize,
    /// M6.1679: the clip's name.
    name: String,
    encode: Encode,
    /// The cache files: the stream, its index, and where its scan is kept.
    files: (PathBuf, PathBuf, Option<PathBuf>),
    /// What of its source it is.
    own: HdPart,
}

/// The access units of the `clips` of a title, each encoded unless it is in the cache. M6.1097: several at a time, but for
/// those that fill the computer by themselves: these are made one after the other (a build that is stopped then has most of
/// them in the cache). M6.1679: with whether each came out over its bit rate and was not encoded again to keep to it, the
/// drive having no room for it ([`encoded_told`]).
fn clips_encoded(
    clips: &[ToEncode],
    progress: &mut dyn FnMut(&str, f32),
) -> Result<Vec<(Vec<AccessUnit>, bool)>, BdError> {
    let alone = |clip: &ToEncode| {
        let (es, index, _) = &clip.files;
        !(es.is_file() && index.is_file())
            && disccraft_transcode::hd::fills_the_computer(
                &clip.encode.source,
                &clip.encode.options,
                &clip.own,
            )
    };
    let (long, short): (Vec<usize>, Vec<usize>) =
        (0..clips.len()).partition(|clip| clips.get(*clip).is_some_and(alone));
    // How far each is, as a share of those with its label: clips of one file are one step of the build.
    let mut steps = Steps::of(clips);
    let mut made: Vec<(Vec<AccessUnit>, bool)> =
        clips.iter().map(|_| (Vec::new(), false)).collect();
    for (numbers, at_a_time) in [
        (short, disccraft_transcode::hd::encodes_at_a_time()),
        (long, 1),
    ] {
        let some: Vec<&ToEncode> = numbers.iter().filter_map(|clip| clips.get(*clip)).collect();
        let order: Vec<usize> = (0..some.len()).collect();
        let units = at_a_time::each(
            (&some, &order),
            at_a_time,
            &|clip, report| {
                let (es, index, scan) = &clip.files;
                let mut told = false;
                let made = encoded_told(
                    &clip.encode.source,
                    (es, index, scan.as_deref()),
                    (&clip.encode.options, &clip.own),
                    &mut |fraction, step| {
                        told = true;
                        report((fraction, true, step == HdStep::Again));
                    },
                )?;
                report((1.0, told, false));
                Ok(made)
            },
            &mut |clip, (fraction, told, again)| {
                if let Some(clip) = numbers.get(clip)
                    && let Some((label, fraction, again)) =
                        steps.told(*clip, (fraction, again), told)
                {
                    if again {
                        progress(&format!("{label}{STEP_AGAIN}"), fraction);
                    } else {
                        progress(label, fraction);
                    }
                }
            },
        )?;
        for (clip, units) in numbers.iter().zip(units) {
            if let Some(made) = made.get_mut(*clip) {
                *made = units;
            }
        }
    }
    Ok(made)
}

/// How far the clips of a title are that are encoded at a time.
struct Steps<'a> {
    /// Of each: its label, how many pictures it is of, and how far it is.
    clips: Vec<(&'a str, f64, f64)>,
    /// The labels that something was told of.
    begun: std::collections::BTreeSet<&'a str>,
    /// M6.1671: the clips that are being encoded again to keep to their bit rate.
    again: std::collections::BTreeSet<usize>,
}

impl<'a> Steps<'a> {
    fn of(clips: &'a [ToEncode]) -> Self {
        // (`as` is exact enough for a share.)
        let pictures = |clip: &ToEncode| {
            let (from, to) = clip.own.range;
            let options = &clip.encode.options;
            let rate = f64::from(options.fps_num) / f64::from(options.fps_den.max(1));
            let seconds = |to: Tick| to.0.saturating_sub(from.0) as f64 / TICKS_PER_SECOND as f64;
            let counted = clip.own.pictures.map(|pictures| pictures as f64);
            let counted = counted.or_else(|| to.map(|to| seconds(to) * rate));
            counted.unwrap_or(1.0).max(1.0)
        };
        let clips = clips
            .iter()
            .map(|clip| (clip.encode.label.as_str(), pictures(clip), 0.0));
        Self {
            clips: clips.collect(),
            begun: std::collections::BTreeSet::new(),
            again: std::collections::BTreeSet::new(),
        }
    }

    /// Clip number `clip` is so far (`fraction`), and is being encoded `again` to keep to its bit rate or not: what there
    /// is to say of it, its label, how far all the clips with it are and whether one of them is being encoded again.
    /// Nothing of a clip that was in the cache (not `told`), when nothing was said of the others.
    fn told(
        &mut self,
        clip: usize,
        (fraction, again): (f32, bool),
        told: bool,
    ) -> Option<(&'a str, f32, bool)> {
        let (label, _, done) = self.clips.get_mut(clip)?;
        *done = done.max(f64::from(fraction));
        let label = *label;
        if again {
            let _ = self.again.insert(clip);
        } else {
            let _ = self.again.remove(&clip);
        }
        if told {
            let _ = self.begun.insert(label);
        } else if !self.begun.contains(label) {
            return None;
        }
        let same = || self.clips.iter().filter(|(other, ..)| *other == label);
        let done: f64 = same().map(|(_, pictures, done)| pictures * done).sum();
        let all: f64 = same().map(|(_, pictures, _)| pictures).sum();
        let again = self.again.iter().any(|clip| {
            self.clips
                .get(*clip)
                .is_some_and(|(other, ..)| *other == label)
        });
        Some((label, (done / all.max(1.0)) as f32, again))
    }
}

/// The video of clips of one part of a file that goes on the disc as it is ([`kept_clips`]).
struct KeptClips {
    /// Where its units are read from, and they.
    parts: Vec<(HdSource, Vec<AccessUnit>)>,
    codec: HdCodec,
    /// How many of its pictures are shown before the first one of each clip but the first.
    later: Vec<u64>,
}

/// The video of the part `trim` of `source` (the file of `asset`) as it goes on the disc without being encoded, or but for a
/// few pictures at its ends; `None` when it cannot. The part is a clip's, or (M6.990) that of several, of which the later
/// ones start on the frames `starts` of the file. M6.1165: as long as the `room` for it in the title, if it can be.
fn kept_clips(
    project: &Project,
    (cache_dir, source, asset): (&Path, &Path, &disccraft_project::Asset),
    (trim, starts): (disccraft_project::ClipTrim, &[u32]),
    (video, format, options): (BdVideo, disccraft_dvd::BdVideoFormat, &HdOptions),
    room: Room,
    progress: &mut dyn FnMut(&str, f32),
) -> Result<Option<KeptClips>, BdError> {
    use disccraft_dvd::Passthrough;
    let alone = room.alone;
    // M6.994: one whose pictures change on the way is encoded. M6.1334: and one whose headers ask a decoder for a buffer
    // larger than its level allows (Encore CS6 converts such MPEG-2). M6.1349: H.264 that needs no more than a player has
    // goes on as it is, with DiscCraft's HRD ([`HdSource::told`]). M6.1361: and H.264 that would not play right as it is.
    if disccraft_dvd::plays_other_kinds(project, source)
        || disccraft_dvd::bd_player_misfit_in(project, source, Some(format)).is_some()
    {
        return Ok(None);
    }
    let prepare = |error: disccraft_dvd::DvdError| BdError::Prepare(error.to_string());
    let label = format!("HD: {}", asset.name);
    // A Blu-ray's own H.264 (in an .m2ts, .mkv or .mp4) that fits the disc goes on it as it is: a clip used
    // whole, or trimmed at its key pictures. On a disc whose encoded video is MPEG-2 (1080i), only a title of that one
    // clip: H.264 and MPEG-2 do not join into one stream.
    let passthrough = if options.codec == HdCodec::H264 || alone {
        disccraft_dvd::demux_h264_for_bd(source, cache_dir, format, &mut |fraction| {
            progress(&label, fraction);
        })
        .map_err(prepare)?
    } else {
        None
    };
    // HD MPEG-2 (HDV, a broadcast recording: M10.22; an .m2v: M6.370) goes on the disc as it is too: as the
    // only clip of its title, or (M6.385) beside the title's other clips when the title's video is MPEG-2 and
    // the file's pictures are the title's width (the disc's 1920, or HDV's 1440: M6.388 / M6.393). Trimmed,
    // it is cut at its GOPs. M6.1317: not with a GOP longer than a second (Encore CS6 converts it).
    let joins = options.codec == HdCodec::Mpeg2
        && disccraft_transcode::probe_video(source).is_ok_and(|probe| probe.width == options.width);
    let passthrough = match passthrough {
        None if (alone || joins) && disccraft_dvd::bd_mpeg2_long_gop(project, source).is_none() => {
            disccraft_dvd::demux_mpeg2_for_bd(source, cache_dir, format).map_err(prepare)?
        }
        other => other,
    };
    let Some(found) = passthrough else {
        return Ok(None);
    };
    // M6.1734: H.264 whose own HRD parameters and messages the disc's check would find wrong gets DiscCraft's in their place,
    // where they can be written (all of its pictures are read for it once: it is remembered). M6.1739: told as a step of its
    // own while it is read, which the build's stop ends.
    let reading = format!("{label}{STEP_READ}");
    let found = disccraft_dvd::h264_mended(source, format, found, &mut |fraction| {
        progress(&reading, fraction);
    })
    .map_err(prepare)?;
    let standard = standard_rate(project);
    let hd = (options.fps_num, options.fps_den);
    let mut later = Vec::with_capacity(starts.len());
    if !starts.is_empty() {
        let times = found.times_within(trim.start, starts, standard);
        for time in times.map_err(prepare)? {
            let picture = time.and_then(|time| frame_of_90k(time, hd));
            let Some(picture) = picture.and_then(|picture| u64::try_from(picture).ok()) else {
                return Ok(None);
            };
            later.push(picture);
        }
    }
    // M6.1165: a picture more or fewer, for the clip after it to start where the timeline has it: what the clip is then, or
    // `None` when it stays as it is.
    let encodes = !project.settings.bd_source_video_only;
    let fitted = |natural: u64, progress: &mut dyn FnMut(&str, f32)| {
        let wanted = room.pictures(natural, (standard, hd));
        if wanted == natural {
            return Ok(None);
        }
        // One that is as short as what is encoded of another is encoded, all of it (it may be a single group of pictures).
        let second = u64::from(hd.0.div_ceil(hd.1.max(1)));
        let short = wanted <= second.saturating_mul(disccraft_dvd::LONGEST_AGAIN);
        let other = (encodes && starts.is_empty() && short).then_some(None);
        let clip = found
            .trimmed_to((trim, standard), (hd, wanted), encodes, &mut |fraction| {
                progress(&label, fraction)
            })
            .map_err(prepare)?;
        let Some(clip) = clip else {
            return Ok(other);
        };
        let codec = codec_of(&clip);
        let parts = own_clip(
            project,
            (cache_dir, source, asset),
            clip,
            (video, options),
            &mut |fraction| progress(&label, fraction),
        )?;
        // (Not when a player's buffer does not hold what is encoded, or the file does not have it.)
        let long = |parts: &Vec<(_, Vec<_>)>| {
            parts.iter().map(|part| frames_of(&part.1, hd)).sum::<u64>() == wanted
        };
        let Some(parts) = parts.filter(long) else {
            return Ok(other);
        };
        let inside = |into: &u64| (*into).min(wanted.saturating_sub(1));
        Ok::<_, BdError>(Some(Some(KeptClips {
            parts,
            codec,
            later: later.iter().map(inside).collect(),
        })))
    };
    // A trimmed clip: the pictures between its in and out points, when the stream can be cut there. M6.788: and
    // one whose file starts in the middle of a group of pictures, the ones before the next group encoded.
    if trim != disccraft_project::ClipTrim::default() || found.encoded_start().is_some() {
        let found = found
            .trimmed(trim, standard, &mut |fraction| progress(&label, fraction))
            .map_err(prepare)?
            .filter(|clip| clip.before.is_none() || encodes)
            .map(|clip| disccraft_dvd::TrimmedClip {
                // (Nothing is encoded then: the last picture stays on screen instead.)
                after: clip.after.filter(|_| encodes),
                ..clip
            });
        let Some(clip) = found else {
            return Ok(None);
        };
        if let Some(kept) = fitted(pictures_of(&clip, hd), progress)? {
            return Ok(kept);
        }
        let codec = codec_of(&clip);
        let parts = own_clip(
            project,
            (cache_dir, source, asset),
            clip,
            (video, options),
            &mut |fraction| progress(&label, fraction),
        )?;
        return Ok(parts.map(|parts| KeptClips {
            parts,
            codec,
            later,
        }));
    }
    if room.until.is_some() && (!alone || room.held) {
        let units = found.units().map_err(prepare)?;
        if let Some(kept) = fitted(frames_of(&units, hd), progress)? {
            return Ok(kept);
        }
    }
    let codec = match &found {
        Passthrough::Mpeg2 { .. } | Passthrough::TransportMpeg2(_) => HdCodec::Mpeg2,
        _ => HdCodec::H264,
    };
    let part = match found {
        Passthrough::Samples(samples) => {
            let units = samples.units().to_vec();
            (HdSource::Samples(std::sync::Arc::new(samples)), units)
        }
        Passthrough::Transport(ts) | Passthrough::TransportMpeg2(ts) => {
            let units = ts.units().to_vec();
            (HdSource::Transport(std::sync::Arc::new(ts)), units)
        }
        Passthrough::Stream { es, index } | Passthrough::Mpeg2 { es, index } => {
            let units =
                read_h264_index(&index).map_err(|error| BdError::Prepare(error.to_string()))?;
            (HdSource::File(es), units)
        }
    };
    Ok(Some(KeptClips {
        parts: vec![part],
        codec,
        later,
    }))
}

/// Where in a title a clip, or several of one part of a file, go on the disc as they are (M6.1165).
#[derive(Debug, Clone, Copy)]
struct Room {
    /// They are all the title has.
    alone: bool,
    /// M6.1393: the last of them holds its last picture after its pictures: as long as the timeline has it, alone too.
    held: bool,
    /// The picture of the title they start with.
    start: u64,
    /// The frame of the timeline they end at, if it is known.
    until: Option<u64>,
    /// None comes after them.
    last: bool,
}

impl Room {
    /// How many pictures clips of `natural` ones are to be (of a disc that counts `standard` frames a second, and shows `hd`
    /// pictures): up to the one nearest their end on the timeline. The last ones are as they are, unless the title would be
    /// more than a picture from its length on the timeline.
    fn pictures(&self, natural: u64, (standard, hd): ((u32, u32), (u32, u32))) -> u64 {
        let Some(until) = self.until.filter(|_| !self.alone || self.held) else {
            return natural;
        };
        // (Times the two rates: whole numbers.)
        let picture = u128::from(hd.1) * u128::from(standard.0);
        let end = u128::from(self.start.saturating_add(natural)) * picture;
        let wanted = u128::from(until) * u128::from(standard.1) * u128::from(hd.0);
        if self.last && end.abs_diff(wanted) <= picture {
            return natural;
        }
        hd_pictures(until, standard, hd)
            .saturating_sub(self.start)
            .max(1)
    }
}

/// How a clip that goes on the disc as it is is coded.
fn codec_of(clip: &disccraft_dvd::TrimmedClip) -> HdCodec {
    if clip.own.is_mpeg2() {
        HdCodec::Mpeg2
    } else {
        HdCodec::H264
    }
}

/// The pictures (of `rate` a second) `clip` is shown for, with those that are encoded beside its own.
fn pictures_of(clip: &disccraft_dvd::TrimmedClip, rate: (u32, u32)) -> u64 {
    let beside = |pictures: Option<disccraft_dvd::Encoded>| {
        pictures.map_or(0, |pictures| u64::from(pictures.frames))
    };
    beside(clip.before)
        .saturating_add(frames_of(clip.own.units(), rate))
        .saturating_add(beside(clip.after))
}

/// Encodes the part `part` of `source` into the cache files `es` and `index` (`scan`: where its scan is kept), unless they
/// are there: its access units.
pub(crate) fn encoded(
    source: &Path,
    files: (&Path, &Path, Option<&Path>),
    with: (&HdOptions, &HdPart),
    progress: &mut dyn FnMut(f32),
) -> Result<Vec<AccessUnit>, BdError> {
    encoded_told(source, files, with, &mut |fraction, _| progress(fraction)).map(|(units, _)| units)
}

/// [`encoded`], telling with how far it is what the encode does (M6.1671: [`HdStep::Again`] while it is made again to keep
/// to its bit rate). M6.1679: and whether its video came out over its bit rate and was not made again to keep to it, as
/// the drive had no room for it ([`HdStep::KeptOver`]): marked so beside it ([`kept_over_mark`]), it is made again by a
/// later build once the drive has the room ([`room_to_make_again`]), and told by each build until then (it was kept in
/// the cache as it came out, and no build made it again or told of it).
fn encoded_told(
    source: &Path,
    (es, index, scan): (&Path, &Path, Option<&Path>),
    (options, part): (&HdOptions, &HdPart),
    progress: &mut dyn FnMut(f32, HdStep),
) -> Result<(Vec<AccessUnit>, bool), BdError> {
    let lock = making(es);
    let _made_alone = lock
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (es_part, index_part) = (
        disccraft_project::part_of(es),
        disccraft_project::part_of(index),
    );
    let out: (&Path, &Path) = (&es_part, &index_part);
    let in_place = || {
        disccraft_project::finish_file(&es_part, es).map_err(|error| io_error(es, error))?;
        disccraft_project::finish_file(&index_part, index).map_err(|error| io_error(index, error))
    };
    let units = || read_h264_index(index).map_err(|error| BdError::Prepare(error.to_string()));
    let mark = kept_over_mark(es);
    let tried = made_over_mark(es);
    // M6.1711: as the transcode status has it ([`in_cache`]), its index read once.
    let (made, kept_over) = match in_cache(es, index, (options, part)) {
        InCache::Used { units, kept } => (units, kept),
        found => {
            // M6.1679: kept over its rate for want of room before, and the drive has the room now (M6.1709: or one an
            // earlier version made over its rate, as this one makes one again: M6.1665): made again, the one kept taken
            // away first (as it would have been, so the drive is asked for the room of one more stream, as then).
            // (M6.1689: as large as it came out first, where that was made again smaller and over still: so it is encoded
            // again.)
            if found == InCache::Again {
                let _ = std::fs::remove_file(es);
                let _ = std::fs::remove_file(index);
            }
            if let Some(cache_dir) = es.parent() {
                std::fs::create_dir_all(cache_dir).map_err(|error| io_error(cache_dir, error))?;
            }
            let _ = std::fs::remove_file(&mark);
            let _ = std::fs::remove_file(&tried);
            // M6.1671: an encode that failed or was stopped leaves no part of its own behind (a stop in a pass made again
            // for coming out over the bit rate left the whole first one, the size of the video, until a build a minute
            // later). M6.1689: and how large it came out where it was first found over its rate: told as made again (or
            // kept over) while that is the stream there.
            let (mut kept_over, mut first) = (false, None);
            let made = transcode_h264_part_told(
                source,
                out,
                options,
                part,
                scan,
                &mut |fraction, step| {
                    if step != HdStep::Encoding && first.is_none() {
                        first = std::fs::metadata(&es_part).ok().map(|meta| meta.len());
                    }
                    if step == HdStep::KeptOver {
                        kept_over = true;
                    } else {
                        progress(fraction, step);
                    }
                },
            )
            .map_err(|error| BdError::Prepare(error.to_string()))
            .and_then(|_| in_place());
            if let Err(error) = made {
                let _ = std::fs::remove_file(&es_part);
                let _ = std::fs::remove_file(&index_part);
                return Err(error);
            }
            let made = units()?;
            // (Told by this build without the mark, if it cannot be written.) M6.1689: with how large it came out first.
            if kept_over {
                let _ = std::fs::write(
                    &mark,
                    first.map(|bytes| bytes.to_string()).unwrap_or_default(),
                );
            } else if over_as_made(es, &made, (options, part)).is_some() {
                // M6.1709: made over its rate by this version all the same (made again, or by a hardware encoder): not
                // made again by the next build for that.
                let _ = std::fs::write(&tried, "");
            }
            return Ok((made, kept_over));
        }
    };
    // M6.1709: an earlier version's over its rate, without the room to make it again: kept over and so marked, as one of
    // this version's is (it was used as it was, without a word, and the disc came out larger than its estimate). (Told
    // without the mark, if it cannot be written.)
    if kept_over == Kept::Earlier {
        let _ = std::fs::write(&mark, "");
    }
    let kept_over = kept_over != Kept::Within;
    let made = match made {
        Some(made) => made,
        None => units()?,
    };
    if file_fits_the_buffer(es, &made, options) {
        return Ok((made, kept_over));
    }
    // M6.1028: an encode from before M6.1027 with pictures a player gets late: those are encoded again. Under other names
    // meanwhile: a build that ends there leaves no half of one in the cache.
    disccraft_project::finish_file(index, &index_part).map_err(|error| io_error(index, error))?;
    disccraft_project::finish_file(es, &es_part).map_err(|error| io_error(es, error))?;
    let kept = keep_h264_to_the_buffer(source, out, options, part);
    in_place()?;
    match kept {
        // (Any other error leaves the encode as good as it was.)
        Err(error) if disccraft_transcode::stop_requested() => {
            Err(BdError::Prepare(error.to_string()))
        }
        Ok(false) => Ok((made, kept_over)),
        Ok(true) | Err(_) => Ok((units()?, kept_over)),
    }
}

/// M6.1711: what a build does with what the cache has of a clip's video ([`in_cache`]): what [`encoded_told`] does, and
/// what the transcode status says ([`hd_cached`]).
#[derive(Debug, PartialEq, Eq)]
enum InCache {
    /// Not there (its stream or its index): encoded.
    Missing,
    /// Over its bit rate, and the drive has the room to make it again now: taken away and encoded again in its place.
    /// M6.1679: one kept over for want of room before (marked so); M6.1709: one an earlier version made over its rate, as
    /// this one makes one again (M6.1665), marked neither as kept over nor as made over by this version.
    Again,
    /// M6.933: one NVIDIA's encoder made for a larger buffer than a Blu-ray player's ([`fills_a_larger_buffer`]): encoded
    /// again, beside it until it is made.
    Larger,
    /// Used as it is, with its access units.
    Used {
        /// Its access units, as its index has them (`None`: its index cannot be read, which the build says; or not read,
        /// for the transcode status, [`in_cache_known`]).
        units: Option<Vec<AccessUnit>>,
        /// Whether it is kept over its bit rate.
        kept: Kept,
    },
}

/// Whether a clip's video in the cache, used as it is ([`InCache::Used`]), is kept over its bit rate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kept {
    /// Not (made within it, or by this version over it all the same: [`made_over_mark`]).
    Within,
    /// M6.1679: kept over for want of room, as marked beside it ([`kept_over_mark`]).
    Marked,
    /// M6.1709: one an earlier version made over its rate (unmarked), and the drive has no room to make it again: it is
    /// marked as kept over by the build.
    Earlier,
}

/// M6.1711: [`InCache`] of the cache's stream `es` and its index `index` of a part `part` made with `options`: from their
/// sizes, the marks beside them and the index alone (read once; the stream only as [`fills_a_larger_buffer`] reads its
/// first picture). The build asks it, and the transcode status as [`in_cache_known`]: the status said "Transcoded" of a
/// stream the next build made again (one kept over its rate whose drive had the room by then, one an earlier version made
/// over its rate), and Transcode Now was not offered for it.
fn in_cache(es: &Path, index: &Path, (options, part): (&HdOptions, &HdPart)) -> InCache {
    if !(es.is_file() && index.is_file()) {
        return InCache::Missing;
    }
    let Ok(units) = read_h264_index(index) else {
        return InCache::Used {
            units: None,
            kept: Kept::Within,
        };
    };
    let found = found_in(es, &units, (options, part));
    as_found(es, found, options, Some(units))
}

/// M6.1711: [`in_cache`] for the transcode status, without the access units: what it found of the stream before when it
/// is as it was then ([`FOUND`]), as the window asks for the status after each edit (two hours of 720p 59.94 have an index
/// of 12.5 MB, read in 10 ms).
fn in_cache_known(es: &Path, index: &Path, (options, part): (&HdOptions, &HdPart)) -> InCache {
    in_cache_known_in(&FOUND, es, index, (options, part))
}

/// [`in_cache_known`] with what is found kept in `founds`.
fn in_cache_known_in(
    founds: &std::sync::Mutex<Founds>,
    es: &Path,
    index: &Path,
    (options, part): (&HdOptions, &HdPart),
) -> InCache {
    if !(es.is_file() && index.is_file()) {
        return InCache::Missing;
    }
    let stamp = |path: &Path| {
        let meta = std::fs::metadata(path).ok()?;
        Some((meta.len(), meta.modified().ok()))
    };
    let made = (
        options.target_kbps,
        (options.fps_num, options.fps_den),
        options.codec == HdCodec::H264,
        part.between,
    );
    let key = stamp(es)
        .zip(stamp(index))
        .map(|(stream, of_index)| (es.to_path_buf(), stream, of_index, made));
    let look = disccraft_transcode::OneLook::current();
    let held = || {
        founds
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    };
    let known = || key.as_ref().and_then(|key| held().get(key, look));
    let found = known().or_else(|| {
        let units = read_h264_index(index).ok()?;
        let found = found_in(es, &units, (options, part));
        if let Some(key) = key {
            held().put(key, found, look);
        }
        Some(found)
    });
    match found {
        Some(found) => as_found(es, found, options, None),
        // (The build says it cannot read it.)
        None => InCache::Used {
            units: None,
            kept: Kept::Within,
        },
    }
}

/// M6.1711: what [`in_cache_known`] found of the streams in the caches, by each stream, its size and time and its index's,
/// and what it was made with (its target, its pictures a second, whether it is H.264, whether it is of pictures between
/// others).
type FoundKey = (
    PathBuf,
    (u64, Option<std::time::SystemTime>),
    (u64, Option<std::time::SystemTime>),
    (u32, (u32, u32), bool, bool),
);

/// M6.1711: [`in_cache_known`]'s [`Found`] of each stream ([`FoundKey`]), [`MOST_FOUND`] at most.
static FOUND: std::sync::Mutex<Founds> = std::sync::Mutex::new(Founds::new(MOST_FOUND));

/// M6.1711: the most streams [`FOUND`] holds (some 100 bytes each).
const MOST_FOUND: usize = 4_096;

/// M6.1722: what [`in_cache_known`] found of each stream ([`FoundKey`]), `most` of them at most, each with the look
/// (`disccraft_transcode::OneLook::current`) that asked for it last. Once there are `most`, a stream found is kept in the
/// place of those that no question of the look it is found in asked for (the window's status after each edit is asked in a
/// look of its own); none goes while all were, and it is not kept. All were forgotten at once: of a project of more
/// streams, the index of each was read again at each status, and the window asked it after each edit.
#[derive(Debug)]
struct Founds {
    known: std::collections::BTreeMap<FoundKey, (Found, Option<u64>)>,
    most: usize,
    /// How many streams were found from their indexes ([`Founds::put`]), for tests.
    #[cfg(test)]
    put: usize,
}

impl Founds {
    const fn new(most: usize) -> Self {
        Self {
            known: std::collections::BTreeMap::new(),
            most,
            #[cfg(test)]
            put: 0,
        }
    }

    /// What was found of the stream `key`, now asked for in `look`.
    fn get(&mut self, key: &FoundKey, look: Option<u64>) -> Option<Found> {
        let (found, asked) = self.known.get_mut(key)?;
        *asked = look;
        Some(*found)
    }

    /// Keeps what was found of the stream `key` in `look`.
    fn put(&mut self, key: FoundKey, found: Found, look: Option<u64>) {
        #[cfg(test)]
        {
            self.put = self.put.saturating_add(1);
        }
        if self.known.len() >= self.most && !self.known.contains_key(&key) {
            // (Not of a look: none is kept of an earlier one.)
            self.known
                .retain(|_, (_, asked)| look.is_some() && *asked == look);
            if self.known.len() >= self.most {
                return;
            }
        }
        self.known.insert(key, (found, look));
    }
}

/// M6.1711: what [`in_cache`] finds of a stream in the cache from its index (and its first picture).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Found {
    /// Its pictures.
    frames: u64,
    /// M6.1709: whether it came out over its bit rate as this version makes one again for ([`over_as_made`]).
    over: bool,
    /// M6.933: whether it was made for a larger buffer than a player's ([`fills_a_larger_buffer`]).
    larger: bool,
}

/// [`Found`] of the cache's stream `es` of the access units `units`, made with `options` for `part`.
fn found_in(es: &Path, units: &[AccessUnit], (options, part): (&HdOptions, &HdPart)) -> Found {
    Found {
        frames: frames_of(units, (options.fps_num, options.fps_den)),
        over: over_as_made(es, units, (options, part)).is_some(),
        larger: fills_a_larger_buffer(es, units),
    }
}

/// [`InCache`] of the cache's stream `es`, made with `options`, of which `found` was found (and `units`, its access units),
/// with the marks beside it and the room its drive has now.
fn as_found(
    es: &Path,
    found: Found,
    options: &HdOptions,
    units: Option<Vec<AccessUnit>>,
) -> InCache {
    let mark = kept_over_mark(es);
    let kept = if mark.is_file() {
        if room_to_make_again(es, first_of(&mark), found.frames, options) {
            return InCache::Again;
        }
        Kept::Marked
    } else if made_over_mark(es).is_file() {
        Kept::Within
    } else if found.over {
        if room_to_make_again(es, None, found.frames, options) {
            return InCache::Again;
        }
        Kept::Earlier
    } else {
        Kept::Within
    };
    if found.larger {
        return InCache::Larger;
    }
    InCache::Used { units, kept }
}

/// M6.1679: the mark beside the cache's stream `es` of a video kept over its bit rate for want of room
/// ([`encoded_told`]): named as the stream up to its first `.`, so the cache keeps it while the stream is used and takes
/// it away with it. M6.1689: it holds the bytes the stream came out as where it was first found over its rate
/// ([`first_of`]).
fn kept_over_mark(es: &Path) -> PathBuf {
    es.with_extension("over")
}

/// M6.1709: the mark beside the cache's stream `es` that this version made it and it came out over its bit rate all the
/// same (made again for that and over still, or by a hardware encoder, which makes it again lower twice at most): a later
/// build uses it as it is ([`over_as_made`] would make it again, as one an earlier version made over its rate, and again).
fn made_over_mark(es: &Path) -> PathBuf {
    es.with_extension("made-over")
}

/// M6.1709: the pictures of the cache's stream `es` of the access units `units` (its index's), made with `options` for
/// `part`, when it came out over its bit rate as the processor's encode makes one again for ([`made_over_its_target`]): of
/// a part that this version would make again for that (not one between pictures that are there already), from the
/// stream's size and its index alone. `None` when it did not, or its size cannot be read.
fn over_as_made(
    es: &Path,
    units: &[AccessUnit],
    (options, part): (&HdOptions, &HdPart),
) -> Option<u64> {
    if part.between {
        return None;
    }
    let frames = frames_of(units, (options.fps_num, options.fps_den));
    let written = std::fs::metadata(es).ok()?.len();
    made_over_its_target(written, (units, frames), options).then_some(frames)
}

/// M6.1689: the bytes the stream of the mark `mark` ([`kept_over_mark`]) came out as where it was first found over its rate,
/// before a pass made it again (`disccraft_transcode::hd::room_to_make_again_bytes`); `None` without (an empty mark, of
/// M6.1679: the stream as it is).
fn first_of(mark: &Path) -> Option<u64> {
    std::fs::read_to_string(mark)
        .ok()
        .and_then(|text| text.trim().parse().ok())
}

/// M6.1679: what is said of `clip`, of `timeline`, whose video of `units` was kept over its bit rate.
fn kept_over_of(timeline: TimelineId, clip: &ToEncode, units: &[AccessUnit]) -> crate::KeptOver {
    let options = &clip.encode.options;
    let bytes = std::fs::metadata(&clip.files.0).map_or(0, |meta| meta.len());
    let frames = frames_of(units, (options.fps_num, options.fps_den));
    let seconds = frames as f64 * f64::from(options.fps_den) / f64::from(options.fps_num.max(1));
    // `as` saturates.
    let made_kbps = if seconds > 0.0 {
        (bytes as f64 * 8.0 / seconds / 1000.0).round() as u32
    } else {
        0
    };
    crate::KeptOver {
        timeline,
        clip: clip.name.clone(),
        made_kbps,
        target_kbps: options.target_kbps,
        room: room_to_make_again_bytes(
            &clip.files.0,
            first_of(&kept_over_mark(&clip.files.0)),
            frames,
            options,
        ),
    }
}

/// M6.933: whether the encode in the cache file `es` of the access units `units` (its index's) is one NVIDIA's encoder made
/// for a buffer of a second at its peak rate (up to 40 Mbit, before this version) and needs more of it than a Blu-ray player
/// has.
fn fills_a_larger_buffer(es: &Path, units: &[AccessUnit]) -> bool {
    use std::io::Read;
    if disccraft_dvd::fits_the_buffer(units) {
        return false;
    }
    let mut first = Vec::new();
    let length = units.first().map_or(0, |unit| unit.len);
    std::fs::File::open(es)
        .and_then(|file| file.take(length.into()).read_to_end(&mut first))
        .ok()
        .and_then(|_| h264_hrd::buffer_said(&h264_hrd::parameter_set(&first)?))
        .is_some_and(|bits| bits > h264_hrd::CPB_SIZE.into())
}

/// The most kilobits a second (on average, and at its peak) of the pictures encoded beside a clip's own ones.
const MOST_BESIDE_KBPS: (u32, u32) = (30_000, 38_000);

/// M6.788: the streams of a clip of `asset` (its file `source`) that goes on a title of format `video` as it is: `clip`'s
/// own pictures, and in front of them (M6.789: and after them) the ones that have to be encoded, in the codec and size of
/// its own and at half as much again of their rate, if that is more than `options` ask for (there are few of them). `None`
/// when a player's buffer would not hold those in front and its own one after the other; those after them are left out then
/// (the last picture stays on screen).
fn own_clip(
    project: &Project,
    (cache_dir, source, asset): (&Path, &Path, &disccraft_project::Asset),
    clip: disccraft_dvd::TrimmedClip,
    (video, options): (BdVideo, &HdOptions),
    progress: &mut dyn FnMut(f32),
) -> Result<Option<Vec<(HdSource, Vec<AccessUnit>)>>, BdError> {
    use disccraft_dvd::TrimmedPassthrough;
    let codec = codec_of(&clip);
    let (own, units) = match clip.own {
        TrimmedPassthrough::Samples(samples) => {
            let units = samples.units().to_vec();
            (HdSource::Samples(std::sync::Arc::new(samples)), units)
        }
        TrimmedPassthrough::Transport(ts) | TrimmedPassthrough::Mpeg2Transport(ts) => {
            let units = ts.units().to_vec();
            (HdSource::Transport(std::sync::Arc::new(ts)), units)
        }
        TrimmedPassthrough::Stream { es, units }
        | TrimmedPassthrough::Mpeg2Stream { es, units } => (HdSource::File(es), units),
    };
    if clip.before.is_none() && clip.after.is_none() {
        return Ok(Some(vec![(own, units)]));
    }
    let rate = (options.fps_num, options.fps_den);
    let interlaced = video.is_sd() || video.interlaced();
    // Its own pictures' size (1440 x 1080 goes on a 1920 x 1080 title), so a decoder keeps its buffers.
    let width = disccraft_transcode::probe_video(source).map_or(options.width, |probe| probe.width);
    let kbps = {
        let bits = units
            .iter()
            .map(|unit| f64::from(unit.len) * 8.0)
            .sum::<f64>();
        let seconds = units.len().max(1) as f64 * f64::from(rate.1) / f64::from(rate.0.max(1));
        let (target, peak) = clip_rates(asset, (options.target_kbps, options.max_kbps));
        // `as` saturates.
        let target = target
            .max((bits / seconds / 1000.0 * 1.5) as u32)
            .min(MOST_BESIDE_KBPS.0.max(target));
        (
            target,
            peak.max(target.saturating_mul(3) / 2)
                .min(MOST_BESIDE_KBPS.1.max(peak)),
        )
    };
    let options = HdOptions {
        width,
        codec,
        interlaced: codec == HdCodec::H264 && (options.interlaced || video.interlaced()),
        target_kbps: kbps.0,
        max_kbps: kbps.1,
        quality: clip_quality(asset),
        // (A picture for each of the file's: none is between two.)
        rendering: disccraft_transcode::Rendering {
            frame_blend: false,
            ..clip_rendering(asset)
        },
        mode: clip_mode(asset),
        preset: clip_preset(asset),
        ..options.clone()
    };
    let mut key = format_key(
        video,
        codec,
        (video.video_width() != Some(width)).then_some(width),
    );
    if video.is_sd() {
        key.push_str(&sd_key(&options));
    }
    // Those pictures encoded; nothing when the file does not have them all.
    let mut made = |pictures: disccraft_dvd::Encoded| {
        let (es, index, scan) = cached_paths(
            cache_dir,
            source,
            ((&key, title_rate(project, video)), kbps, clip_coding(asset)),
            Stretch::Pictures(pictures, None, None),
        )?;
        let end = pictures
            .from
            .0
            .checked_add(trim_tick(pictures.frames, rate)?.0)
            .ok_or_else(|| invalid("trim point out of range"))?;
        let made = encoded(
            source,
            (&es, &index, scan.as_deref()),
            (
                &options,
                &HdPart {
                    range: (pictures.from, Some(Tick(end))),
                    pictures: pictures.held.then_some(pictures.frames.into()),
                    between: true,
                    like: None,
                    like_pictures: None,
                },
            ),
            &mut *progress,
        )?;
        let made = told_apart((&es, &index), codec, made)?;
        let all = made.len() == pictures.frames as usize;
        Ok::<_, BdError>(all.then_some((HdSource::Encoded(es), made)))
    };
    // (What a player's buffer does not hold of its own pictures alone is not for this to tell.)
    let held = disccraft_dvd::fits_the_buffer;
    let alone = held(&units);
    let fit = |parts: &[(HdSource, Vec<AccessUnit>)]| -> Result<bool, BdError> {
        let (_, joined) = join_hd_clips(parts.to_vec(), rate)?;
        Ok(!alone || held(&joined))
    };
    let mut parts = vec![(own, units)];
    if let Some(before) = clip.before {
        let Some(before) = made(before)? else {
            return Ok(None);
        };
        parts.insert(0, before);
        if !fit(&parts)? {
            return Ok(None);
        }
    }
    let after = match (clip.after, parts.last()) {
        // M6.1173: one that is no new picture of a progressive recording is not encoded, when that can be.
        (Some(after), Some(own)) if clip.shown_again && codec == HdCodec::Mpeg2 && !interlaced => {
            let (es, ..) = cached_paths(
                cache_dir,
                source,
                ((&key, title_rate(project, video)), kbps, clip_coding(asset)),
                Stretch::Pictures(after, None, None),
            )?;
            let again = shown_again(own, (after.frames, rate), &es.with_extension("again"))?;
            again.map_or_else(|| made(after), |again| Ok(Some(again)))?
        }
        (after, _) => after.map(&mut made).transpose()?.flatten(),
    };
    if let Some(after) = after {
        parts.push(after);
        if !fit(&parts)? {
            let _ = parts.pop();
        }
    }
    Ok(Some(parts))
}

/// The number (`idr_pic_id`) of a picture that is encoded alone: not one that encoders count from 0 on give the next one.
const ALONE: u16 = 0x8000;

/// M6.1165: the access units `units` of the encode in the cache files `es` and `index`, a single picture told apart from the one
/// after it, which starts a group of pictures as it does ([`disccraft_transcode::h264_start::numbered`]).
fn told_apart(
    (es, index): (&Path, &Path),
    codec: HdCodec,
    units: Vec<AccessUnit>,
) -> Result<Vec<AccessUnit>, BdError> {
    let [unit] = units.as_slice() else {
        return Ok(units);
    };
    if codec != HdCodec::H264 {
        return Ok(units);
    }
    let lock = making(es);
    let _made_alone = lock
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let bytes = std::fs::read(es).map_err(|error| io_error(es, error))?;
    let Some(numbered) = disccraft_transcode::h264_start::numbered(&bytes, ALONE) else {
        return Ok(units);
    };
    let len = u32::try_from(numbered.len()).map_err(|_| invalid("HD unit too large"))?;
    let units = vec![AccessUnit {
        offset: 0,
        len,
        ..unit.clone()
    }];
    if numbered != bytes {
        // (Without its index it is not taken, whenever that ends.)
        let (es_part, index_part) = (
            disccraft_project::part_of(es),
            disccraft_project::part_of(index),
        );
        std::fs::write(&es_part, &numbered).map_err(|error| io_error(&es_part, error))?;
        disccraft_transcode::hd::write_h264_index(&index_part, &units)
            .map_err(|error| BdError::Prepare(error.to_string()))?;
        std::fs::remove_file(index).map_err(|error| io_error(index, error))?;
        disccraft_project::finish_file(&es_part, es).map_err(|error| io_error(es, error))?;
        disccraft_project::finish_file(&index_part, index)
            .map_err(|error| io_error(index, error))?;
    }
    Ok(units)
}

/// The options a clip of `asset` is encoded with on a title encoded with `title`, at the rates `chosen` (target and peak,
/// kilobits a second: its own, M6.251, where its asset has them): its own Blu-ray setting's quality, rendering, way of
/// keeping the rate and preset.
fn clip_options(
    title: &HdOptions,
    asset: &disccraft_project::Asset,
    chosen: (u32, u32),
) -> HdOptions {
    HdOptions {
        target_kbps: chosen.0,
        max_kbps: chosen.1,
        quality: clip_quality(asset),
        rendering: clip_rendering(asset),
        mode: clip_mode(asset),
        preset: clip_preset(asset),
        ..title.clone()
    }
}

/// How hard a clip of `asset` is searched for motion when it is encoded as MPEG-2 (M6.326): its own Blu-ray
/// preset's quality (Encore's "Long Form" MPEG-2's 3), else the best.
fn clip_quality(asset: &disccraft_project::Asset) -> u8 {
    asset
        .bluray_transcode
        .as_ref()
        .map_or(disccraft_transcode::BEST_QUALITY, |setting| {
            setting.quality.clamp(
                disccraft_project::MIN_QUALITY,
                disccraft_project::BEST_QUALITY,
            )
        })
}

/// How a clip of `asset` makes its pictures (M6.327): Encore's rendering checkboxes.
fn clip_rendering(asset: &disccraft_project::Asset) -> disccraft_transcode::Rendering {
    disccraft_transcode::Rendering {
        max_quality: asset.max_render_quality,
        frame_blend: asset.frame_blend,
    }
}

/// How a clip of `asset` keeps its rate (M6.328): its own Blu-ray setting's way (Encore's presets: one-pass VBR).
fn clip_mode(asset: &disccraft_project::Asset) -> disccraft_transcode::RateMode {
    use disccraft_project::TranscodeMode;
    use disccraft_transcode::RateMode;
    match asset
        .bluray_transcode
        .as_ref()
        .map(|setting| setting.mode)
        .unwrap_or_default()
    {
        TranscodeMode::Vbr => RateMode::Vbr,
        TranscodeMode::Vbr2Pass => RateMode::Vbr2Pass,
        TranscodeMode::Cbr => RateMode::Cbr,
    }
}

/// M6.1328: what a clip of `asset` is encoded with of its own Blu-ray setting besides its rates (its preset's GOP and least
/// rate; M6.1332, its field order); DiscCraft's without one.
fn clip_preset(asset: &disccraft_project::Asset) -> disccraft_transcode::hd::HdPreset {
    if asset.bluray_transcode.is_none() {
        return disccraft_transcode::hd::HdPreset::default();
    }
    disccraft_transcode::hd::HdPreset {
        gop: disccraft_transcode::GopShape {
            m: asset.bluray_gop_m,
            n: asset.bluray_gop_n,
        },
        min_kbps: asset.bluray_min_kbps.unwrap_or(0),
        field_top_first: asset
            .bluray_field_order
            .and_then(disccraft_project::FieldOrder::top_first),
    }
}

/// What besides the format and rates makes a clip's encode another one: its quality, rendering, way of keeping the rate
/// and (M6.1328) its own GOP and least rate.
fn clip_coding(asset: &disccraft_project::Asset) -> ClipCoding {
    (
        clip_quality(asset),
        clip_rendering(asset),
        clip_mode(asset),
        clip_preset(asset),
    )
}

/// A clip's quality, rendering, way of keeping the rate and own GOP and least rate ([`clip_coding`]).
pub(crate) type ClipCoding = (
    u8,
    disccraft_transcode::Rendering,
    disccraft_transcode::RateMode,
    disccraft_transcode::hd::HdPreset,
);

/// The target and peak bit rates (kbit/s) a clip of `asset` is encoded at: the asset's own Blu-ray transcode
/// setting (Encore's Blu-ray quality preset: its target and peak), else the disc's `rates`.
pub(crate) fn clip_rates(asset: &disccraft_project::Asset, rates: (u32, u32)) -> (u32, u32) {
    match &asset.bluray_transcode {
        Some(setting) => {
            let kbps = setting.kbps.clamp(
                disccraft_project::MIN_TRANSCODE_KBPS,
                disccraft_project::MAX_TRANSCODE_KBPS,
            );
            let peak = setting
                .max_kbps
                .clamp(kbps, disccraft_project::MAX_TRANSCODE_KBPS);
            (kbps, peak)
        }
        None => rates,
    }
}

/// The frames a second (numerator, denominator) of the disc's standard: what timelines and trims count.
fn standard_rate(project: &Project) -> (u32, u32) {
    match project.settings.standard {
        disccraft_project::VideoStandard::Ntsc => (30_000, 1001),
        disccraft_project::VideoStandard::Pal => (25, 1),
    }
}

/// How many pictures of the title's HD rate a clip of a timeline and the gap in front of it take (M6.810).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct ClipPictures {
    /// The frame of the timeline the clip starts at, behind the gap.
    frame: u64,
    /// The picture it starts with: the one nearest to that (at least one after the gap's start, when there is a gap).
    start: u64,
    /// The clip's, when they are not the number its own length makes ([`transcode_h264_range`]).
    own: Option<u64>,
    /// The number its own length makes; 0 when that is not known.
    natural: u64,
    /// The frame of the timeline it ends at, if it is known.
    until: Option<u64>,
    /// Another clip comes after it.
    followed: bool,
    /// M6.1393: its last picture is held after its pictures ([`disccraft_dvd::held_seconds`]).
    held: bool,
}

impl ClipPictures {
    /// How many pictures the clip is encoded as (`None`: what its own length makes) when it starts with the picture `at` of
    /// the title, and how many of its own are not shown before that. M6.1165: a clip before it that goes on the disc as it is
    /// may end later than it should, when it cannot be cut there; this one then starts later, and ends where it would have.
    /// (`standard`, `hd`: the timeline's frames and the title's pictures a second.)
    fn starting(&self, at: u64, (standard, hd): ((u32, u32), (u32, u32))) -> (Option<u64>, u64) {
        if at == self.start {
            return (self.own, 0);
        }
        let until = self
            .until
            .map_or(u64::MAX, |until| hd_pictures(until, standard, hd));
        let pictures = until.saturating_sub(at).max(1);
        let own = until.saturating_sub(self.start).max(1);
        let hidden = at.saturating_sub(self.start).min(own.saturating_sub(1));
        (self.followed.then_some(pictures), hidden)
    }
}

/// How many HD pictures (`hd`: their rate) each clip of `timeline` and the gap in front of it take when they are encoded.
///
/// M6.810: the timeline, its sounds, chapters and subtitles are counted in frames of the disc's standard rate, of which
/// five are four pictures of 23.976p. Every clip made as many pictures as are nearest to its own length moved the ones
/// after it by up to half a picture, one clip after another: seconds on a timeline of many short ones. So each ends at
/// the picture nearest its end on the timeline instead. The last clip has none after it: it keeps its own number.
/// M6.1571: each file looked at once ([`disccraft_transcode::OneLook`]: a title of 99 clips of one file asked about it
/// for each).
fn clip_pictures(
    project: &Project,
    timeline: &disccraft_project::Timeline,
    hd: (u32, u32),
) -> Vec<ClipPictures> {
    let _look = disccraft_transcode::OneLook::new();
    let standard = standard_rate(project);
    let videos = timeline.videos();
    let mut found: Vec<ClipPictures> = Vec::with_capacity(videos.len());
    // Where the clip starts: in the timeline's frames, and in pictures.
    let (mut frames, mut pictures) = (0_u64, 0_u64);
    for (clip, video) in videos.iter().enumerate() {
        let gap = u64::from(timeline.video_gap(clip));
        frames = frames.saturating_add(gap);
        let gap = if gap == 0 {
            0
        } else {
            hd_pictures(frames, standard, hd)
                .saturating_sub(pictures)
                .max(1)
        };
        pictures = pictures.saturating_add(gap);
        let mut plan = ClipPictures {
            frame: frames,
            start: pictures,
            followed: clip.saturating_add(1) < videos.len(),
            ..ClipPictures::default()
        };
        // (M6.1650: the black a timeline of sound alone was given is as long as its black, and is not written.)
        let pictures_seconds = project.assets.get(video).and_then(|asset| {
            let media = asset.media_file();
            disccraft_dvd::built_black_seconds(&media)
                .or_else(|| Some(disccraft_transcode::probe_video(&media).ok()?.seconds))
        });
        // M6.1393: a QuickTime movie whose sound plays on after its pictures is shown as long as its sound, its last
        // picture held (as Encore CS6's clip of it is): its encode makes as many pictures, and one that goes on the disc as
        // it is has those after its own encoded ([`Room::held`]).
        let held = disccraft_dvd::held_seconds(project, *video);
        plan.held = held.is_some();
        let seconds = pictures_seconds.map(|pictures| held.unwrap_or(pictures));
        if let Some((seconds, pictures_seconds)) = seconds.zip(pictures_seconds) {
            // `as` saturates, and takes what is no number as 0.
            let whole = (seconds * f64::from(standard.0) / f64::from(standard.1)).round() as u64;
            let trim = timeline.video_trim(clip);
            let start = u64::from(trim.start);
            let end = trim.end.map_or(whole, |end| u64::from(end).min(whole));
            frames = frames.saturating_add(end.saturating_sub(start));
            let count = hd_pictures(frames, standard, hd)
                .saturating_sub(pictures)
                .max(1);
            pictures = pictures.saturating_add(count);
            // What the encode of its part of the file would make of itself.
            let second = |frame: u64| frame as f64 * f64::from(standard.1) / f64::from(standard.0);
            let end = trim
                .end
                .map_or(seconds, |end| second(u64::from(end)).min(seconds))
                .min(pictures_seconds);
            let natural = ((end - second(start)).max(0.0) * f64::from(hd.0)
                / f64::from(hd.1.max(1)))
            .round()
            .max(1.0) as u64;
            plan.own = (count != natural && (plan.followed || plan.held)).then_some(count);
            plan.natural = natural;
            plan.until = Some(frames);
        }
        found.push(plan);
    }
    found
}

/// The picture of the HD rate `hd` nearest the start of frame `frame` of the rate `standard`.
fn hd_pictures(frame: u64, standard: (u32, u32), hd: (u32, u32)) -> u64 {
    let numerator = u128::from(frame) * u128::from(standard.1) * u128::from(hd.0);
    let denominator = (u128::from(standard.0) * u128::from(hd.1)).max(1);
    u64::try_from((numerator + denominator / 2) / denominator).unwrap_or(u64::MAX)
}

/// M6.1620: the place in a title's parts of black that [`on_chapters`] makes ([`black_part`]): nothing of it is made or read
/// before then.
fn to_be_black() -> (HdSource, Vec<AccessUnit>) {
    (HdSource::Encoded(PathBuf::new()), Vec::new())
}

/// `frames` black pictures in the HD format, encoded once and kept in the cache (by their number and the format).
pub(crate) fn black_part(
    cache_dir: &Path,
    frames: u64,
    format: &str,
    options: &HdOptions,
) -> Result<(HdSource, Vec<AccessUnit>), BdError> {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    "black".hash(&mut hasher);
    frames.hash(&mut hasher);
    format.hash(&mut hasher);
    options.target_kbps.hash(&mut hasher);
    options.max_kbps.hash(&mut hasher);
    let key = hasher.finish();
    let es = disccraft_dvd::cache::file(cache_dir, &format!("hd-{key:016x}.h264"));
    let index = disccraft_dvd::cache::file(cache_dir, &format!("hd-{key:016x}.idx"));
    // (Titles made side by side may have gaps of the same length.)
    let lock = making(&es);
    let _made_alone = lock
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if !(es.is_file() && index.is_file()) {
        std::fs::create_dir_all(cache_dir).map_err(|error| io_error(cache_dir, error))?;
        let (es_part, index_part) = (
            disccraft_project::part_of(&es),
            disccraft_project::part_of(&index),
        );
        let _ = disccraft_transcode::hd::encode_h264_black(frames, &es_part, &index_part, options)
            .map_err(|error| BdError::Prepare(error.to_string()))?;
        disccraft_project::finish_file(&es_part, &es).map_err(|error| io_error(&es, error))?;
        disccraft_project::finish_file(&index_part, &index)
            .map_err(|error| io_error(&index, error))?;
    }
    let units = read_h264_index(&index).map_err(|error| BdError::Prepare(error.to_string()))?;
    Ok((HdSource::Encoded(es), units))
}

/// The time of a trim point: `frame` frames of the disc's standard rate (a clip's trims count those).
pub(crate) fn trim_tick(frame: u32, rate: (u32, u32)) -> Result<Tick, BdError> {
    if rate.0 == 0 {
        return Err(invalid("frame rate is zero"));
    }
    let ticks = i128::from(frame)
        .checked_mul(i128::from(TICKS_PER_SECOND))
        .and_then(|value| value.checked_mul(i128::from(rate.1)))
        .map(|value| value / i128::from(rate.0))
        .and_then(|value| i64::try_from(value).ok())
        .ok_or_else(|| invalid("trim point out of range"))?;
    Ok(Tick(ticks))
}

/// The frame number of a 90 kHz time at `rate`, rounded to the nearest frame (times are whole frames rounded down).
pub(crate) fn frame_of_90k(time: i64, rate: (u32, u32)) -> Option<i64> {
    let denominator = i128::from(rate.1).checked_mul(90_000)?;
    if denominator == 0 {
        return None;
    }
    let numerator = i128::from(time).checked_mul(i128::from(rate.0))?;
    let frame = numerator
        .checked_mul(2)?
        .checked_add(denominator)?
        .div_euclid(denominator.checked_mul(2)?);
    i64::try_from(frame).ok()
}

/// The 90 kHz time of a frame number at `rate`, rounded down.
pub(crate) fn frame_to_90k(frame: i64, rate: (u32, u32)) -> Option<i64> {
    if rate.0 == 0 {
        return None;
    }
    let value = i128::from(frame)
        .checked_mul(90_000)?
        .checked_mul(i128::from(rate.1))?
        .div_euclid(i128::from(rate.0));
    i64::try_from(value).ok()
}

/// M6.788: gives the clip that starts at `first` of `units` and what is before it decoding times one after the other, in
/// frames of `rate`. A clip whose pictures wait for fewer others to be shown than this one's do (an encode, in front of a
/// camcorder's) has its last ones decoded with this one's first: those, and as many before them as it takes, are decoded
/// earlier. M6.1396: the units whose decoding times it changed, if any.
fn decoded_in_turn(
    units: &mut [AccessUnit],
    first: usize,
    rate: (u32, u32),
) -> Result<Option<std::ops::RangeInclusive<usize>>, BdError> {
    let out_of_range = || invalid("HD time stamp out of range");
    let frame = |time: i64| frame_of_90k(time, rate).ok_or_else(out_of_range);
    let time = |frame: i64| frame_to_90k(frame, rate).ok_or_else(out_of_range);
    if first == 0 {
        return Ok(None);
    }
    // (M6.1396: the units it moves.)
    let mut moved: Option<std::ops::RangeInclusive<usize>> = None;
    // The I picture of an open group whose leading pictures are not of the clip: decoded where the last of those would be,
    // not before them, so the clip before it keeps its times.
    if let Some([key, next]) = units
        .get_mut(first..)
        .and_then(<[AccessUnit]>::first_chunk_mut::<2>)
    {
        let latest = frame(next.dts)?.saturating_sub(1).min(frame(key.pts)?);
        if frame(key.dts)? < latest {
            key.dts = time(latest)?;
            moved = Some(first..=first);
        }
    }
    for at in (1..=first).rev() {
        let Some([before, after]) = units
            .get_mut(at - 1..)
            .and_then(<[AccessUnit]>::first_chunk_mut::<2>)
        else {
            continue;
        };
        let latest = frame(after.dts)?.saturating_sub(1);
        if frame(before.dts)? <= latest {
            break;
        }
        before.dts = time(latest)?;
        let end = moved.as_ref().map_or(at - 1, |moved| *moved.end());
        moved = Some(at - 1..=end);
    }
    Ok(moved)
}

/// The frames (of `rate`) a clip of `units` lasts: to the end of the last picture it shows, though one before it is
/// missing (M6.810).
pub(crate) fn frames_of(units: &[AccessUnit], rate: (u32, u32)) -> u64 {
    let shown = units
        .iter()
        .filter_map(|unit| frame_of_90k(unit.pts, rate))
        .max()
        .map_or(0, |last| last.saturating_add(1));
    u64::try_from(shown)
        .unwrap_or(0)
        .max(u64::try_from(units.len()).unwrap_or(u64::MAX))
}

/// Encoded clips one after another as one stream: each clip's file with the offset it starts at, and its access
/// units moved behind the bytes and the pictures before it (times stay on the frame grid of `rate`). M6.810: a clip that
/// goes on as it is and has a picture missing here and there lasts until after its last one: counted by its pictures, it
/// was too short for that, and the next one's first pictures had the times of its last.
pub(crate) fn join_hd_clips(
    parts: Vec<(HdSource, Vec<AccessUnit>)>,
    rate: (u32, u32),
) -> Result<(Vec<(u64, usize, HdSource)>, Vec<AccessUnit>), BdError> {
    join_hd_clips_moved(parts, rate).map(|(streams, units, _)| (streams, units))
}

/// The streams and the units of [`join_hd_clips`], and which of the streams have pictures decoded at other times than in
/// their own clip ([`decoded_in_turn`]: M6.1396).
pub(crate) type Joined = (Vec<(u64, usize, HdSource)>, Vec<AccessUnit>, Vec<bool>);

/// [`join_hd_clips`], and which of the streams have pictures decoded at other times than in their own clip (M6.1396:
/// [`decoded_in_turn`]): the times their own messages say are not the disc's.
pub(crate) fn join_hd_clips_moved(
    parts: Vec<(HdSource, Vec<AccessUnit>)>,
    rate: (u32, u32),
) -> Result<Joined, BdError> {
    let mut streams: Vec<(u64, usize, HdSource)> = Vec::with_capacity(parts.len());
    let mut retimed: Vec<bool> = Vec::with_capacity(parts.len());
    let mut units = Vec::new();
    let mut base = 0_u64;
    let mut frames_before = 0_i64;
    for (path, clip_units) in parts {
        let moved = |time: i64| {
            frame_of_90k(time, rate)
                .and_then(|frame| frame.checked_add(frames_before))
                .and_then(|frame| frame_to_90k(frame, rate))
                .ok_or_else(|| invalid("HD time stamp out of range"))
        };
        // The clip takes the bytes its units reach to, and the frames its last picture is shown in.
        let first = units.len();
        let mut end = base;
        let frames = i64::try_from(frames_of(&clip_units, rate)).unwrap_or(i64::MAX);
        for unit in &clip_units {
            let offset = unit
                .offset
                .checked_add(base)
                .ok_or_else(|| invalid("HD unit offset too large"))?;
            end = end.max(
                offset
                    .checked_add(u64::from(unit.len))
                    .ok_or_else(|| invalid("HD unit offset too large"))?,
            );
            units.push(AccessUnit {
                offset,
                len: unit.len,
                pts: moved(unit.pts)?,
                dts: moved(unit.dts)?,
                keyframe: unit.keyframe,
            });
        }
        let changed = decoded_in_turn(&mut units, first, rate)?;
        if let Some(changed) = &changed {
            // (Each stream before it whose units reach into those it moved.)
            let starts = streams.iter().map(|(_, start, _)| *start);
            let ends = starts.clone().skip(1).chain(std::iter::once(first));
            for ((start, end), retimed) in starts.zip(ends).zip(retimed.iter_mut()) {
                *retimed |= start <= *changed.end() && *changed.start() < end;
            }
        }
        frames_before = frames_before
            .checked_add(frames)
            .ok_or_else(|| invalid("too many HD pictures"))?;
        // A clip without pictures has no bytes to find.
        if end > base {
            streams.push((base, first, path));
            retimed.push(changed.is_some_and(|changed| *changed.end() >= first));
        }
        base = end;
    }
    Ok((streams, units, retimed))
}

/// What `cache_dir` has of the HD video of every timeline clip that plays `asset`, encoded for the project as it is now
/// (its format, its bitrates, the clips' trims): [`crate::HdCached::Made`] when a build would encode none of it again,
/// [`crate::HdCached::Unmade`] for an asset no timeline plays as video, and for a project that is not an HD Blu-ray.
/// M6.1711: as the build finds each clip's ([`in_cache`]): one there that the build makes again (over its bit rate, where
/// the drive has the room now; for a larger buffer than a player's) is not made.
pub(crate) fn hd_cached(
    project: &Project,
    cache_dir: &Path,
    asset: disccraft_project::AssetId,
) -> crate::HdCached {
    let mut found = hd_cached_of(
        project,
        cache_dir,
        &std::collections::BTreeSet::from([asset]),
    );
    found.remove(&asset).unwrap_or(crate::HdCached::Unmade)
}

/// M6.1717: [`hd_cached`] of each of `assets`, with the project's bit rates worked out once and its titles gone through once:
/// the transcode status asked it of each video, which worked them out and went through the titles for each (2,000 videos
/// of a title each took 88 s to work out the rates once in a test build, and so for each of them).
pub(crate) fn hd_cached_of(
    project: &Project,
    cache_dir: &Path,
    assets: &std::collections::BTreeSet<disccraft_project::AssetId>,
) -> std::collections::BTreeMap<disccraft_project::AssetId, crate::HdCached> {
    use crate::HdCached;
    let Ok(Some(budget)) = disccraft_dvd::hd_budget(project) else {
        return assets
            .iter()
            .map(|asset| (*asset, HdCached::Unmade))
            .collect();
    };
    // Of each asset: how many clips play it, whether some is made again, and whether some is not there.
    #[derive(Default)]
    struct Found {
        clips: usize,
        again: bool,
        unmade: bool,
    }
    let mut found = std::collections::BTreeMap::<_, Found>::new();
    // (The stream of clips that the build encodes once, of one file and trim, looked at once.)
    let mut seen = std::collections::BTreeSet::new();
    // (M6.1321: on an SD Blu-ray, its HD titles: the others' video is a DVD's.)
    let titles = project.timelines.values();
    for timeline in titles.filter(|timeline| disccraft_dvd::encodes_title(project, timeline)) {
        // (M6.1388: worked out once a title.)
        let mut narrow = None;
        let mut encodes = std::collections::BTreeMap::new();
        for (clip, video) in timeline.videos().into_iter().enumerate() {
            if !assets.contains(&video) {
                continue;
            }
            let state = found.entry(video).or_default();
            if state.unmade {
                continue;
            }
            state.clips += 1;
            let Some(asset) = project.assets.get(&video) else {
                state.unmade = true;
                continue;
            };
            let narrow = *narrow.get_or_insert_with(|| narrow_of(project, timeline));
            let encode = encodes
                .entry(video)
                .or_insert_with(|| clip_encode_options(project, &budget, (timeline, asset)));
            let (Some((es, index, _)), Some(options)) = (
                clip_paths(project, cache_dir, &budget, (timeline, clip, video), narrow),
                encode.as_ref(),
            ) else {
                state.unmade = true;
                continue;
            };
            if !seen.insert((video, es.clone())) {
                continue;
            }
            match in_cache_known(&es, &index, (options, &HdPart::default())) {
                InCache::Used { .. } => {}
                InCache::Again => state.again = true,
                InCache::Missing | InCache::Larger => state.unmade = true,
            }
        }
    }
    assets
        .iter()
        .map(|asset| {
            let cached = match found.get(asset) {
                Some(found) if found.clips > 0 && !found.unmade => match found.again {
                    true => HdCached::MadeAgain,
                    false => HdCached::Made,
                },
                _ => HdCached::Unmade,
            };
            (*asset, cached)
        })
        .collect()
}

/// M6.1713: of each clip of `timeline` (a title the build of `project` encodes, with `budget`), the stream the build encodes
/// it into in `cache_dir` and whether it is there to be used, as [`hd_cached`] finds it (made again in its place too, which
/// the room a build asks for counts none of); `None` for a clip whose stream cannot be named.
pub(crate) fn clip_streams(
    project: &Project,
    cache_dir: &Path,
    (timeline, budget): (&disccraft_project::Timeline, &disccraft_dvd::HdBudget),
) -> Vec<Option<(PathBuf, bool)>> {
    let narrow = narrow_of(project, timeline);
    let videos = timeline.videos();
    let mut encodes = std::collections::BTreeMap::new();
    let mut streams = Vec::with_capacity(videos.len());
    for (clip, asset) in videos.into_iter().enumerate() {
        let Some(found) = project.assets.get(&asset) else {
            streams.push(None);
            continue;
        };
        let options = encodes
            .entry(asset)
            .or_insert_with(|| clip_encode_options(project, budget, (timeline, found)));
        let paths = clip_paths(project, cache_dir, budget, (timeline, clip, asset), narrow);
        streams.push(
            paths
                .zip(options.as_ref())
                .map(|((es, index, _), options)| {
                    let there = match in_cache_known(&es, &index, (options, &HdPart::default())) {
                        InCache::Used { .. } | InCache::Again => true,
                        InCache::Missing | InCache::Larger => false,
                    };
                    (es, there)
                }),
        );
    }
    streams
}

/// M6.1711: the options a clip of `asset` on `timeline` is encoded with, as [`hd_title`] has them (its title's format and
/// codec, at that codec's rates of `budget`, or its asset's own: [`clip_options`]); `None` when the title is not encoded
/// for the Blu-ray.
fn clip_encode_options(
    project: &Project,
    budget: &disccraft_dvd::HdBudget,
    (timeline, asset): (&disccraft_project::Timeline, &disccraft_project::Asset),
) -> Option<HdOptions> {
    let format = disccraft_dvd::title_bd_video(project, timeline);
    let choice = disccraft_dvd::title_bd_codec(project, timeline);
    let rates = budget.rates_for(format, codec(choice, format) == HdCodec::Mpeg2);
    let wide = timeline.wide(&project.settings);
    let title = options(choice, format, rates)
        .or_else(|| sd_options(project, (choice, format), wide, rates))?;
    let chosen = chosen_rates(project, timeline, asset, clip_rates(asset, rates));
    Some(clip_options(&title, asset, chosen))
}

/// Where the HD video of clip `clip` (playing `asset`) of `timeline` is kept in `cache_dir`: the ES, its index and
/// its scan ([`cached_paths`]), for the project as it is now (the asset's format and codec, at its rates and coding, of
/// the clip's trim).
fn clip_paths(
    project: &Project,
    cache_dir: &Path,
    budget: &disccraft_dvd::HdBudget,
    (timeline, clip, asset): (
        &disccraft_project::Timeline,
        usize,
        disccraft_project::AssetId,
    ),
    narrow: Option<u32>,
) -> Option<(PathBuf, PathBuf, Option<PathBuf>)> {
    // In its title's format (its video's own, M6.325, or M6.1321 the HD one it is kept in on an SD disc) and codec (M10.39),
    // at that codec's rates, as [`hd_title`] makes it.
    let format = disccraft_dvd::title_bd_video(project, timeline);
    let codec = codec(disccraft_dvd::title_bd_codec(project, timeline), format);
    let rates = budget.rates_for(format, codec == HdCodec::Mpeg2);
    let found = project.assets.get(&asset)?;
    // At the asset's own bit rate, when it has one.
    let rates = chosen_rates(project, timeline, found, clip_rates(found, rates));
    let coding = clip_coding(found);
    // As many pictures as a build makes of it (M6.810).
    let (_, rate) = format.coded(project.settings.standard);
    let pictures = clip_pictures(project, timeline, rate)
        .get(clip)
        .and_then(|pictures| pictures.own);
    let media = found.media_file();
    cached_paths(
        cache_dir,
        &media,
        (
            (
                title_key(project, timeline, (format, codec), narrow).as_str(),
                title_rate(project, format),
            ),
            rates,
            coding,
        ),
        Stretch::Clip(timeline.video_trim(clip), pictures, 0),
    )
    .ok()
}

/// M6.1388: [`title_narrow`] of `timeline`'s title in its format and codec, as [`clip_paths`] takes them.
fn narrow_of(project: &Project, timeline: &disccraft_project::Timeline) -> Option<u32> {
    let format = disccraft_dvd::title_bd_video(project, timeline);
    let codec = codec(disccraft_dvd::title_bd_codec(project, timeline), format);
    title_narrow(project, timeline, format, codec)
}

/// M6.572: the HD video (an elementary stream) of clip `clip` of timeline `timeline` in `cache_dir`, as the disc
/// carries it, when it is there: the clip's trimmed stretch of its file, from the clip's in point. `None` for a
/// project that is not an HD Blu-ray, a clip that is not there, or one not encoded yet.
pub(crate) fn hd_clip_video(
    project: &Project,
    cache_dir: &Path,
    timeline: disccraft_project::TimelineId,
    clip: usize,
) -> Option<PathBuf> {
    let budget = disccraft_dvd::hd_budget(project).ok()??;
    let timeline = project.timeline(timeline)?;
    let asset = *timeline.videos().get(clip)?;
    let narrow = narrow_of(project, timeline);
    let (es, index, _) = clip_paths(project, cache_dir, &budget, (timeline, clip, asset), narrow)?;
    (es.is_file() && index.is_file()).then_some(es)
}

/// Removes from `cache_dir` the HD video of every timeline clip that plays one of `assets` (see [`hd_cached`]), and its
/// scan (M6.760); returns how many files went.
pub(crate) fn revert_hd(
    project: &Project,
    cache_dir: &Path,
    assets: &[disccraft_project::AssetId],
) -> usize {
    let Ok(Some(budget)) = disccraft_dvd::hd_budget(project) else {
        return 0;
    };
    let mut removed = 0usize;
    let titles = project.timelines.values();
    for timeline in titles.filter(|timeline| disccraft_dvd::encodes_title(project, timeline)) {
        let mut narrow = None;
        for (clip, video) in timeline.videos().into_iter().enumerate() {
            if !assets.contains(&video) {
                continue;
            }
            let narrow = *narrow.get_or_insert_with(|| narrow_of(project, timeline));
            let Some((es, index, scan)) =
                clip_paths(project, cache_dir, &budget, (timeline, clip, video), narrow)
            else {
                continue;
            };
            for file in [Some(es), Some(index), scan].into_iter().flatten() {
                if file.is_file() && std::fs::remove_file(&file).is_ok() {
                    removed += 1;
                }
            }
        }
    }
    removed
}

/// What of a file is encoded: a clip's trimmed part (M6.810: as so many pictures; M6.1165: without so many of its first
/// ones), or (M6.788) the pictures of a clip that cannot go on as they are (M6.1257: with the bits of MPEG-2's second pass
/// shared between the picture types as those sizes say, [`HdPart::like`]).
#[derive(Debug, Clone, Copy)]
pub(crate) enum Stretch {
    Clip(disccraft_project::ClipTrim, Option<u64>, u64),
    /// The pictures, the sizes they were made like (M6.1250) and a fingerprint of the pictures they were coded as
    /// (M6.1260, [`HdPart::like_pictures`]).
    Pictures(disccraft_dvd::Encoded, Option<[u32; 3]>, Option<u64>),
}

/// What of [`cached_paths`]' key says that the pictures of `source` on a title of `rate` frames a second were not the right
/// ones before (the keys of the others stay as they were).
fn hash_wrong_pictures(
    source: &Path,
    rate: (u32, u32),
    stretch: Stretch,
    hasher: &mut std::collections::hash_map::DefaultHasher,
) {
    // M6.813: the pictures of a Matroska file of nearly the disc's rate were chosen by their rounded times.
    if disccraft_transcode::times_are_rounded(source, rate) {
        "rounded times".hash(hasher);
    }
    // M6.1789: pictures that start just after the disc's were all shown one of its late.
    if disccraft_transcode::starts_just_after_a_disc_picture(source, rate) {
        "nearest pictures".hash(hasher);
    }
    // M6.814: film with 3:2 pulldown was made with its pictures at the wrong times.
    if disccraft_transcode::film_is_pulled_down(source, rate) {
        "pulled down".hash(hasher);
    }
    // M6.1184: and film whose stream says times of pictures a field before their own was made with those early.
    if disccraft_transcode::film_says_times_too_soon(source) {
        "times too soon".hash(hasher);
    }
    // M6.1195: and so was that of an MP4 whose pictures are timed for two and three fields of 59.94.
    if disccraft_transcode::mp4_film_is_in_fields(source, rate) {
        "film in fields".hash(hasher);
    }
    // M6.838: the first picture was the one before the file's cut.
    if disccraft_transcode::started_before_its_cut(source) {
        "cut start".hash(hasher);
    }
    // M6.827: the last pictures of an MP4 that holds them back were left out of a clip that plays to its end.
    if matches!(stretch, Stretch::Clip(trim, ..) if trim.end.is_none())
        && disccraft_transcode::seconds_without_the_last_pictures(source).is_some()
    {
        "last pictures".hash(hasher);
    }
    // M6.859: the last picture of an AVI was held for as long as its sound ran on.
    if matches!(stretch, Stretch::Clip(trim, ..) if trim.end.is_none())
        && disccraft_transcode::seconds_with_the_sound_after(source).is_some()
    {
        "held picture".hash(hasher);
    }
}

/// Adds to an encode's name that the pictures of `source`, a transport or program stream, were not all read, or not one after
/// the other (the keys of the others stay as they were).
fn hash_misread_streams(source: &Path, hasher: &mut std::collections::hash_map::DefaultHasher) {
    // M6.776: recordings joined end to end were encoded with one's pictures between another's.
    if disccraft_transcode::ts_index::is_joined(source) {
        "joined".hash(hasher);
    }
    // M6.1124: and those with DTS or LPCM of 24 bits were after that, too.
    if disccraft_transcode::ts_index::was_read_as_clocked(source) {
        "as clocked".hash(hasher);
    }
    // M6.1151: of a stream of several programmes another one was encoded, the first.
    if disccraft_transcode::was_another_programme(source) {
        "largest picture".hash(hasher);
    }
    // M6.777: a stream with pictures missing, or damaged, was encoded with the others at the wrong times.
    if disccraft_transcode::has_lost_pictures(source) {
        "lost pictures".hash(hasher);
    }
    // M6.783: one that stops in the middle of a picture was encoded up to that one.
    if disccraft_transcode::ends_in_a_picture(source) {
        "cut end".hash(hasher);
    }
}

/// Adds to an encode's name that the pictures of `source` were encoded another way round, at other times (M6.1019), or in
/// other colours (M6.1096; M6.1500: MPEG-1's half a pixel aside), than its file says they are shown.
fn hash_shown_otherwise(source: &Path, hasher: &mut std::collections::hash_map::DefaultHasher) {
    use std::hash::Hash;
    // M6.847: the graphics card did not turn a Matroska file's pictures, when they are coded in the size they are shown in.
    if disccraft_transcode::card_left_it_unturned(source) {
        "turned".hash(hasher);
    }
    // M6.959: pictures shown mirrored were encoded as they are coded.
    if disccraft_transcode::is_mirrored(source) {
        "mirrored".hash(hasher);
    }
    // M6.1096: HDR and wide colours were encoded as if they were an ordinary film's.
    if disccraft_transcode::has_wide_colours(source) {
        "wide colours".hash(hasher);
    }
    // M6.1123: the brightest parts of an HDR film of more light than most were white.
    if disccraft_transcode::is_bright_film(source) {
        "bright film".hash(hasher);
    }
    // M6.1513: and the fields of an interlaced one had their colours mixed.
    if disccraft_transcode::has_wide_fields(source) {
        "wide fields".hash(hasher);
    }
    // M6.1500: MPEG-1's chroma, between two pixels, was taken for chroma on the first: its colours half a pixel aside.
    if disccraft_transcode::has_chroma_between(source) {
        "chroma between".hash(hasher);
    }
    // M9.182: a stream's full range was taken for its box's studio range, and ProRes's own primaries for BT.709's.
    if disccraft_transcode::colours_read_otherwise(source) {
        "colours read otherwise".hash(hasher);
    }
    // M6.1019: clips joined by copying were encoded with their pictures evenly spread over the file.
    if disccraft_transcode::is_joined_apart(source) {
        "joined apart".hash(hasher);
    }
    // M6.1191: and where one starts on the last picture of the one before, a frame longer at each such place.
    if disccraft_transcode::was_counted_over_joints(source) {
        "counted over joints".hash(hasher);
    }
    // M6.1199: MPEG-2 a field off the fields of its pictures, or without an open GOP's leading pictures.
    if disccraft_transcode::is_counted_by_its_fields(source) {
        "counted by its fields".hash(hasher);
    }
}

/// M6.1316: adds to the name of an SD Blu-ray's H.264 encode (`format`, [`sd_key`]) of `source` what it makes otherwise than
/// before: the picture in the middle of the frame as on a DVD (it was fitted into all 720 pixels), and on an NTSC one
/// (`rate` frames a second, `interlaced`) fields made of pictures of their own times the bottom one first. Other encodes'
/// names stay as they were.
fn hash_sd_frame(
    source: &Path,
    (format, rate, interlaced): (&str, (u32, u32), bool),
    hasher: &mut std::collections::hash_map::DefaultHasher,
) {
    use std::hash::Hash;
    let Some((standard, wide)) = sd_frame(format) else {
        return;
    };
    if disccraft_transcode::moved_on_an_sd_blu_ray(source, standard, wide) {
        "active width".hash(hasher);
    }
    if interlaced
        && standard == disccraft_transcode::Standard::Ntsc
        && disccraft_transcode::makes_its_fields(source, rate)
    {
        "made bottom first".hash(hasher);
    }
}

/// M6.1316: the TV standard of an SD Blu-ray's H.264 coded as `format` says ([`format_key`] and [`sd_key`]: its lines,
/// and `w` when it is shown 16:9), and whether it is 16:9; `None` for an HD format's.
fn sd_frame(format: &str) -> Option<(disccraft_transcode::Standard, bool)> {
    let rest = format.strip_prefix(BdVideo::Sd.id())?;
    rest.split('-').find_map(|part| match part {
        "480" => Some((disccraft_transcode::Standard::Ntsc, false)),
        "480w" => Some((disccraft_transcode::Standard::Ntsc, true)),
        "576" => Some((disccraft_transcode::Standard::Pal, false)),
        "576w" => Some((disccraft_transcode::Standard::Pal, true)),
        _ => None,
    })
}

/// Adds to an encode's name what makes its pictures move otherwise than they did before, for `source` in a format of `rate`
/// (numerator, denominator) frames a second, `interlaced` or not, with Encore's frame blending (`blends`) or without.
fn hash_pace(
    source: &Path,
    rate: (u32, u32),
    (interlaced, blends): (bool, bool),
    hasher: &mut std::collections::hash_map::DefaultHasher,
) {
    use std::hash::Hash;
    // M6.785: progressive video of about twice an interlaced format's frames was encoded with every second one.
    if interlaced && disccraft_transcode::has_a_frame_a_field(source, rate) {
        "a frame a field".hash(hasher);
    }
    // M6.955: film and other progressive video of another rate was encoded a whole frame at a time, one of its pictures
    // in a few shown twice as long as the others.
    if interlaced && disccraft_transcode::is_paced_by_fields(source, rate) {
        "by fields".hash(hasher);
    }
    // M6.956: interlaced video of another rate was encoded one moment a frame, half of them left out.
    if interlaced && disccraft_transcode::has_moments_of_another_rate(source, rate) {
        "moments".hash(hasher);
    }
    // M6.956: and for a progressive format it was mixed whole frames at a time, two moments in each, with frame blending.
    if !interlaced && blends && disccraft_transcode::is_interlaced(source) {
        "mixed moments".hash(hasher);
    }
    // M6.1148: film in a file of more pictures (24p or 25p in 59.94p, …; M6.1154: in 59.94i) was encoded with some of its
    // pictures twice and others left out.
    if !blends && disccraft_transcode::has_film_in_more_pictures(source, rate, interlaced) {
        "film in more pictures".hash(hasher);
        // M6.1195: and some of its first pictures were the file's at their times.
        if disccraft_transcode::film_is_told_late(source) {
            "film from its start".hash(hasher);
        }
    }
}

/// M6.1328: what an own Blu-ray preset adds to an encode's keys: its GOP's M of 2 and its N (DiscCraft's own, M 3, leaves
/// the keys as they were); M6.1332, its field order in an `interlaced` format (Automatic leaves them as they were).
fn hash_preset(
    preset: &disccraft_transcode::hd::HdPreset,
    interlaced: bool,
    hasher: &mut std::collections::hash_map::DefaultHasher,
) {
    if preset.gop.m.is_some_and(|m| m < 3) {
        "gop-m:2".hash(hasher);
    }
    if let Some(n) = preset.gop.n {
        "gop-n".hash(hasher);
        n.hash(hasher);
    }
    if let Some(top_first) = preset.field_top_first.filter(|_| interlaced) {
        (if top_first {
            "fields:upper"
        } else {
            "fields:lower"
        })
        .hash(hasher);
    }
}

/// Where the HD encode of `source` in `format` (of `rate` frames a second, `interlaced` or not) is kept, of the part of it
/// that `stretch` names: the ES, its index and, for one-pass VBR, the scan of its frames (M6.760: `hd-<key>.scan`, the key
/// without the rates, so an encode at only another rate reads it; [`transcode_h264_range`]).
pub(crate) fn cached_paths(
    cache_dir: &Path,
    source: &Path,
    ((format, (rate, interlaced)), rates, (quality, rendering, mode, preset)): (
        (&str, ((u32, u32), bool)),
        (u32, u32),
        ClipCoding,
    ),
    stretch: Stretch,
) -> Result<(PathBuf, PathBuf, Option<PathBuf>), BdError> {
    let metadata =
        disccraft_transcode::document_metadata(source).map_err(|error| io_error(source, error))?;
    let modified = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_secs());
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    source.hash(&mut hasher);
    metadata.len().hash(&mut hasher);
    modified.hash(&mut hasher);
    format.hash(&mut hasher);
    match stretch {
        Stretch::Clip(trim, pictures, hidden) => {
            if trim != disccraft_project::ClipTrim::default() {
                trim.start.hash(&mut hasher);
                trim.end.hash(&mut hasher);
            }
            // M6.810: not the number its own length makes (the keys of the others stay as they were).
            if let Some(pictures) = pictures {
                "as pictures".hash(&mut hasher);
                pictures.hash(&mut hasher);
            }
            if hidden > 0 {
                "without".hash(&mut hasher);
                hidden.hash(&mut hasher);
            }
        }
        Stretch::Pictures(pictures, like, as_those) => {
            "pictures".hash(&mut hasher);
            pictures.from.0.hash(&mut hasher);
            pictures.frames.hash(&mut hasher);
            if pictures.held {
                "held".hash(&mut hasher);
            }
            // M6.1257: pictures made like other groups (M6.1250) are other pictures (the keys of the others stay as they
            // were). Without it a chapter's groups were taken from a build where the same pictures at the same rate had
            // been made like the groups of the clip in another place.
            if let Some(like) = like {
                "like".hash(&mut hasher);
                like.hash(&mut hasher);
            }
            // M6.1260: and so are pictures coded as those of the long encode were (2-pass VBR), which another place of the
            // clip in the long encode makes others.
            if let Some(as_those) = as_those {
                "as those".hash(&mut hasher);
                as_those.hash(&mut hasher);
            }
        }
    }
    // Interpret Footage: pixels of another shape make another picture.
    if let Some(aspect) = disccraft_transcode::chosen_pixel_aspect(source) {
        "par".hash(&mut hasher);
        aspect.hash(&mut hasher);
    }
    ENCODE_VERSION.hash(&mut hasher);
    // M6.769: pictures that are not shown at the head of the file: the encode starts at their time (the keys of the
    // others stay as they were).
    if disccraft_transcode::starts_with_unshown_pictures(source) {
        "leading".hash(&mut hasher);
    }
    // M6.772: H.264 coded as fields was encoded at the wrong speed before it was counted in frames.
    if disccraft_transcode::codes_fields_apart(source) {
        "field pairs".hash(&mut hasher);
    }
    // M6.773: an MPEG-2 stream of 23.976 or 59.94 frames a second was encoded with its pictures at the wrong times.
    if disccraft_transcode::is_mpeg2_of_broken_frames(source) {
        "broken frames".hash(&mut hasher);
    }
    hash_misread_streams(source, &mut hasher);
    // M6.779: the graphics card showed pictures that start after the file's sound too early.
    if disccraft_transcode::starts_apart(source) {
        "starts apart".hash(&mut hasher);
    }
    hash_shown_otherwise(source, &mut hasher);
    hash_pace(
        source,
        rate,
        (interlaced, rendering.frame_blend),
        &mut hasher,
    );
    hash_sd_frame(source, (format, rate, interlaced), &mut hasher);
    // M6.790: interlaced video with more than 8-bit 4:2:0 was encoded with its two fields' colours mixed, or scaled a
    // field at a time.
    if disccraft_transcode::is_interlaced_with_full_chroma(source) {
        "full chroma".hash(&mut hasher);
    }
    // M6.794: interlaced ProRes, DNxHD, FFV1, … was encoded as progressive video, its two fields mixed, and some
    // progressive video (FFV1, HEVC, …) as interlaced video.
    if disccraft_transcode::fields_were_misread(source) {
        "container fields".hash(&mut hasher);
    }
    // M6.799: the fields of some H.264 (its order counts against its `pic_struct`) were taken the wrong way round.
    if disccraft_transcode::fields_were_swapped(source) {
        "swapped fields".hash(&mut hasher);
    }
    // M6.1385: the pictures of another size than the first ones (HD after SD) were drawn with the first ones' pixels.
    if disccraft_transcode::drew_others_with_its_pixels(source) {
        "others' own pixels".hash(&mut hasher);
    }
    hash_wrong_pictures(source, rate, stretch, &mut hasher);
    let resized = !rendering.max_quality
        && disccraft_transcode::picture_size(source).is_some_and(|size| !is_coded_at(format, size));
    // M6.760: the scan's key is the encode's without the rates.
    let mut scan = hasher.clone();
    "scan".hash(&mut scan);
    rates.0.hash(&mut hasher);
    rates.1.hash(&mut hasher);
    for hasher in [&mut hasher, &mut scan] {
        // A lower quality makes another MPEG-2 stream (the best leaves the keys as they were).
        if quality != disccraft_transcode::BEST_QUALITY {
            "quality".hash(hasher);
            quality.hash(hasher);
        }
        // So do Encore's rendering checkboxes (both off leaves the keys as they were).
        if rendering.max_quality {
            "max-render-quality".hash(hasher);
        } else if resized {
            // M6.951: scaled without it, the pictures came out a little dark.
            "whole levels".hash(hasher);
        }
        if rendering.frame_blend {
            "frame-blend".hash(hasher);
        }
        // So do two passes or a constant rate (one-pass VBR leaves the keys as they were).
        match mode {
            disccraft_transcode::RateMode::Vbr => {}
            disccraft_transcode::RateMode::Vbr2Pass => "vbr2pass".hash(hasher),
            disccraft_transcode::RateMode::Cbr => "cbr".hash(hasher),
        }
        hash_preset(&preset, interlaced, hasher);
    }
    // M6.1328: and a least rate of its own in VBR (not the scan's).
    if preset.min_kbps > 0 && mode != disccraft_transcode::RateMode::Cbr {
        "min".hash(&mut hasher);
        preset.min_kbps.min(rates.0).hash(&mut hasher);
    }
    let key = hasher.finish();
    let scan = scan.finish();
    Ok((
        disccraft_dvd::cache::file(cache_dir, &format!("hd-{key:016x}.h264")),
        disccraft_dvd::cache::file(cache_dir, &format!("hd-{key:016x}.idx")),
        (mode == disccraft_transcode::RateMode::Vbr)
            .then(|| disccraft_dvd::cache::file(cache_dir, &format!("hd-{scan:016x}.scan"))),
    ))
}

/// M6.1388: what tests count of [`HdTitle::together`].
pub(crate) mod for_tests {
    use std::path::Path;
    use std::sync::{Mutex, PoisonError};

    /// The marks whose recordings are counted, and how many times they were read through.
    static COUNTED: Mutex<Vec<(String, u64)>> = Mutex::new(Vec::new());

    /// A recording at `path` was read through for [`super::HdTitle::together`].
    pub(super) fn read_through(path: &Path) {
        let path = path.to_string_lossy();
        let mut counted = COUNTED.lock().unwrap_or_else(PoisonError::into_inner);
        for (mark, count) in counted.iter_mut() {
            if path.contains(mark.as_str()) {
                *count = count.saturating_add(1);
            }
        }
    }

    /// How many times a recording whose path has `mark` in it was read through for it, since the first time this was asked of
    /// `mark` (which counts none).
    pub(crate) fn reads(mark: &str) -> u64 {
        let mut counted = COUNTED.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, count)) = counted.iter().find(|(known, _)| known == mark) {
            return *count;
        }
        counted.push((mark.to_owned(), 0));
        0
    }
}

#[cfg(test)]
mod looked_once;
#[cfg(test)]
mod pinned;

#[cfg(test)]
mod tests {
    use super::{
        ClipPictures, HdSource, HdTitle, Room, Steps, coding, coding_of, kind, kind_of, options,
    };
    use disccraft_bdmv::StreamCoding;
    use disccraft_m2tsmux::StreamKind;
    use disccraft_project::{BdCodec, BdVideo};
    use disccraft_transcode::hd::HdCodec;

    /// M6.1671: a file's step says it is encoded again while one of its clips is, and no longer once that clip is done,
    /// how far it is counted as before (the clips' pictures).
    #[test]
    fn a_step_says_it_is_encoded_again_while_a_clip_of_it_is() {
        let mut steps = Steps {
            clips: vec![
                ("HD: a", 300.0, 0.0),
                ("HD: a", 100.0, 0.0),
                ("HD: b", 50.0, 0.0),
            ],
            begun: std::collections::BTreeSet::new(),
            again: std::collections::BTreeSet::new(),
        };
        assert_eq!(
            steps.told(0, (0.5, false), true),
            Some(("HD: a", 0.375, false))
        );
        assert_eq!(
            steps.told(0, (0.75, true), true),
            Some(("HD: a", 0.5625, true))
        );
        // The other clip of the file, and another file's, while it is.
        assert_eq!(
            steps.told(1, (0.5, false), true),
            Some(("HD: a", 0.6875, true))
        );
        assert_eq!(
            steps.told(2, (0.5, false), true),
            Some(("HD: b", 0.5, false))
        );
        assert_eq!(
            steps.told(0, (1.0, false), true),
            Some(("HD: a", 0.875, false))
        );
        assert_eq!(
            steps.told(1, (1.0, false), true),
            Some(("HD: a", 1.0, false))
        );
    }

    #[test]
    fn h264_that_went_on_a_1080i_disc_as_it_is_is_declared_h264() {
        assert_eq!(
            coding_of(BdVideo::Hd1080i59, HdCodec::H264),
            Some(StreamCoding::H264Video {
                video_format: 4,
                frame_rate: 4,
                aspect: 3,
            })
        );
        assert_eq!(kind_of(HdCodec::H264), StreamKind::H264Video);
        assert_eq!(
            kind(BdCodec::Auto, BdVideo::Hd1080i59),
            StreamKind::Mpeg2Video
        );
    }

    fn title(rate: (u32, u32), height: u16) -> HdTitle {
        HdTitle {
            video: BdVideo::Hd1080p23,
            codec: HdCodec::H264,
            streams: Vec::new(),
            units: Vec::new(),
            width: 1920,
            height,
            rate,
            subtitles: disccraft_dvd::SubtitleTracks::default(),
            graphics: Vec::new(),
            places: None,
            clips: Vec::new(),
            moved: Vec::new(),
            black: Vec::new(),
            kept_over: Vec::new(),
        }
    }

    #[test]
    fn every_hd_format_has_its_codes() {
        assert_eq!(coding(BdCodec::Auto, BdVideo::Sd), None);
        for video in BdVideo::ALL {
            let Some((_, height, num, den)) = video.hd() else {
                continue;
            };
            let expected_rate = match (num, den) {
                (24_000, 1001) => 1,
                (24, 1) => 2,
                (25, 1) => 3,
                (30_000, 1001) => 4,
                (50, 1) => 6,
                _ => 7,
            };
            let expected_format = match (video.interlaced(), height) {
                (true, _) => 4,
                (false, 1080) => 6,
                _ => 5,
            };
            // An interlaced format is MPEG-2 everywhere (encoder, multiplexer, clip attributes); the others H.264.
            let (format, rate, mpeg2) = match coding(BdCodec::Auto, video) {
                Some(StreamCoding::Mpeg2Video {
                    video_format,
                    frame_rate,
                    aspect: 3,
                }) => (video_format, frame_rate, true),
                Some(StreamCoding::H264Video {
                    video_format,
                    frame_rate,
                    aspect: 3,
                }) => (video_format, frame_rate, false),
                other => panic!("{video:?}: {other:?}"),
            };
            assert_eq!(
                (format, rate),
                (expected_format, expected_rate),
                "{video:?}"
            );
            assert_eq!(mpeg2, video.interlaced(), "{video:?}");
            assert_eq!(
                kind(BdCodec::Auto, video) == StreamKind::Mpeg2Video,
                video.interlaced(),
                "{video:?}"
            );
            let rates = disccraft_dvd::hd_default_kbps(video.interlaced());
            let options = options(BdCodec::Auto, video, rates).unwrap();
            assert_eq!(options.codec == HdCodec::Mpeg2, video.interlaced());
            // Within a Blu-ray's 40 Mbps of video, the menus too.
            for (target, max) in [rates, super::menu_rates(BdCodec::Auto, video)] {
                assert!(target <= max && max <= 40_000, "{video:?}");
            }
        }
    }

    /// M6.1420: the DVD crate codes the start of a still menu's video as the build codes its menus, to count it.
    #[test]
    fn the_still_menus_are_counted_as_they_are_coded() {
        for video in BdVideo::ALL {
            for codec in BdCodec::ALL {
                let settings = disccraft_project::DiscSettings {
                    kind: disccraft_project::DiscKind::BluRay,
                    bd_video: video,
                    bd_codec: codec,
                    ..Default::default()
                };
                assert_eq!(
                    disccraft_dvd::hd_menu_options(&settings),
                    options(codec, video, super::menu_rates(codec, video)),
                    "{video:?} {codec:?}"
                );
            }
        }
    }

    #[test]
    fn interlaced_formats_are_1080i_mpeg2() {
        assert_eq!(
            coding(BdCodec::Auto, BdVideo::Hd1080i59),
            Some(StreamCoding::Mpeg2Video {
                video_format: 4,
                frame_rate: 4,
                aspect: 3
            })
        );
        assert_eq!(
            coding(BdCodec::Auto, BdVideo::Hd1080i50),
            Some(StreamCoding::Mpeg2Video {
                video_format: 4,
                frame_rate: 3,
                aspect: 3
            })
        );
        assert_eq!(
            super::menu_rates(BdCodec::Auto, BdVideo::Hd1080i59),
            (25_000, 35_000)
        );
        assert_eq!(
            super::menu_rates(BdCodec::Auto, BdVideo::Hd1080p23),
            (15_000, 30_000)
        );
    }

    /// M12.28: with the disc's codec set to H.264, 1080i is H.264 coded as interlaced frames (the clip says H.264,
    /// 1080i); MPEG-2 and the automatic choice keep MPEG-2 for 1080i. M10.39: the progressive formats are H.264
    /// unless MPEG-2 is chosen, then MPEG-2 (the clip says MPEG-2, 1080p or 720p, at the format's rate), each kept in
    /// a cache file of its own.
    #[test]
    fn the_disc_codec_chooses_1080i_h264_or_mpeg2() {
        let h264 = options(BdCodec::H264, BdVideo::Hd1080i59, (20_000, 30_000)).unwrap();
        assert_eq!(h264.codec, HdCodec::H264);
        assert!(h264.interlaced);
        assert_eq!(
            kind(BdCodec::H264, BdVideo::Hd1080i50),
            StreamKind::H264Video
        );
        assert_eq!(
            coding(BdCodec::H264, BdVideo::Hd1080i59),
            Some(StreamCoding::H264Video {
                video_format: 4,
                frame_rate: 4,
                aspect: 3
            })
        );
        assert_eq!(
            super::menu_rates(BdCodec::H264, BdVideo::Hd1080i59),
            disccraft_dvd::hd_menu_kbps(false)
        );
        for choice in [BdCodec::Auto, BdCodec::Mpeg2] {
            let mpeg2 = options(choice, BdVideo::Hd1080i59, (20_000, 30_000)).unwrap();
            assert_eq!(mpeg2.codec, HdCodec::Mpeg2);
            assert!(!mpeg2.interlaced);
        }
        for (choice, codec) in [
            (BdCodec::Auto, HdCodec::H264),
            (BdCodec::H264, HdCodec::H264),
            (BdCodec::Mpeg2, HdCodec::Mpeg2),
        ] {
            let progressive = options(choice, BdVideo::Hd1080p23, (20_000, 30_000)).unwrap();
            assert_eq!((progressive.codec, progressive.interlaced), (codec, false));
        }
        assert_eq!(
            coding(BdCodec::Mpeg2, BdVideo::Hd720p59),
            Some(StreamCoding::Mpeg2Video {
                video_format: 5,
                frame_rate: 7,
                aspect: 3
            })
        );
        assert_eq!(
            coding(BdCodec::Mpeg2, BdVideo::Hd1080p24),
            Some(StreamCoding::Mpeg2Video {
                video_format: 6,
                frame_rate: 2,
                aspect: 3
            })
        );
        // The automatic coding keeps the format's name; another is another file.
        assert_eq!(
            super::format_key(BdVideo::Hd1080p23, HdCodec::H264, None),
            "1080p23.976"
        );
        assert_eq!(
            super::format_key(BdVideo::Hd1080p23, HdCodec::Mpeg2, None),
            "1080p23.976-mpeg2"
        );
        assert_eq!(
            super::format_key(BdVideo::Hd1080i59, HdCodec::H264, None),
            "1080i59.94-h264"
        );
        assert_eq!(
            super::format_key(BdVideo::Hd1080i59, HdCodec::Mpeg2, Some(1440)),
            "1080i59.94-1440"
        );
    }

    /// M6.951: which pictures are scaled for a title, for its cache's name.
    #[test]
    fn pictures_of_another_size_than_the_title_are_scaled() {
        let at = |format: &str, size| super::is_coded_at(format, size);
        assert!(at("1080p23.976", (1920, 1080)));
        assert!(at("1080p24-mpeg2", (1920, 1080)));
        assert!(!at("1080p24", (1280, 720)));
        assert!(at("720p59.94", (1280, 720)));
        assert!(!at("720p59.94", (1920, 1080)));
        assert!(at("1440i50", (1440, 1080)));
        assert!(!at("1440i50", (1920, 1080)));
        assert!(at("1080i59.94-1440", (1440, 1080)));
        assert!(!at("1080i59.94-1440", (1920, 1080)));
        assert!(!at("1080i59.94", (1440, 1080)));
        assert!(!at("sd-480w", (720, 480)));
    }

    /// Clips are joined without being copied: each unit is read from its own clip's file, and the second clip's
    /// times follow the first's pictures.
    #[test]
    fn joined_clips_are_read_from_their_own_files() {
        use disccraft_m2tsmux::UnitData;
        use disccraft_transcode::hd::AccessUnit;
        let dir = std::env::temp_dir().join(format!("disccraft-hd-join-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (first, second) = (dir.join("a.h264"), dir.join("b.h264"));
        std::fs::write(&first, b"AAAABBB").unwrap();
        std::fs::write(&second, b"CCDDDDD").unwrap();
        let unit = |offset, len, frame: i64, keyframe| AccessUnit {
            offset,
            len,
            pts: frame * 3003,
            dts: frame * 3003,
            keyframe,
        };
        let parts = vec![
            (
                HdSource::File(first),
                vec![unit(0, 4, 0, true), unit(4, 3, 1, false)],
            ),
            (HdSource::File(dir.join("empty.h264")), Vec::new()),
            (
                HdSource::File(second),
                vec![unit(0, 2, 0, true), unit(2, 5, 1, false)],
            ),
        ];
        let (streams, units) = super::join_hd_clips(parts, (30_000, 1001)).unwrap();
        assert_eq!(
            streams
                .iter()
                .map(|(base, first, _)| (*base, *first))
                .collect::<Vec<_>>(),
            [(0, 0), (7, 2)]
        );
        assert_eq!(
            units.iter().map(|u| (u.offset, u.pts)).collect::<Vec<_>>(),
            [(0, 0), (4, 3003), (7, 6006), (9, 9009)]
        );
        let mut hd = title((30_000, 1001), 1080);
        hd.streams = streams;
        hd.units = units;
        let reader = hd.reader().unwrap();
        let read: Vec<Vec<u8>> = (0..4).map(|unit| reader.read(unit).unwrap()).collect();
        assert!(reader.read(4).is_err());
        drop(reader);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(read, [&b"AAAA"[..], b"BBB", b"CC", b"DDDDD"]);
    }

    /// M6.931: a title says what buffer it needs when DiscCraft encoded all of it with the same parameters; one with a clip
    /// that goes on as it is, or coded otherwise, stays as it was coded.
    #[test]
    fn only_what_was_encoded_says_its_buffer() {
        use disccraft_m2tsmux::UnitData;
        use disccraft_transcode::{h264_sps, hd::AccessUnit};
        // Parameter sets of the encoder's 1080p 23.976 (`level` 4.1 or another; `tick`: its clock, or another) and an IDR
        // picture.
        let coded = |level: u8, tick: u8| {
            let mut unit = vec![0, 0, 0, 1, 9, 0x10, 0, 0, 0, 1];
            unit.extend([0x67, 0x64, 0, level, 0xac, 0x2c, 0xa4, 1, 0xe0, 8, 0x9f]);
            unit.extend([0x97, 1, 0x6a, 2, 2, 2, 0x80, 0, 1, 0xf4, tick, 0, 0x5d]);
            unit.extend([
                0xc0, 0x47, 0x8c, 0x18, 0x89, 0, 0, 0, 1, 0x68, 0xee, 0xbc, 0xb0,
            ]);
            unit.extend([0, 0, 0, 1, 0x65, 0xb8, 0x22, 0x33]);
            unit
        };
        let dir = disccraft_test_support::TempDir::new("bd-hd-buffer").unwrap();
        let files = [
            ("a", 41, 0x80),
            ("b", 41, 0x80),
            ("c", 40, 0x80),
            ("d", 41, 0),
        ];
        let [first, same, another, other] = files.map(|(name, level, tick)| {
            let path = dir.join(name);
            std::fs::write(&path, coded(level, tick)).unwrap();
            path
        });
        let encoded = |path: &std::path::PathBuf| HdSource::Encoded(path.clone());
        let read = |sources: Vec<HdSource>, codec: HdCodec| {
            let parts = sources.into_iter().map(|source| {
                let unit = AccessUnit {
                    offset: 0,
                    len: coded(41, 0x80).len() as u32,
                    pts: 0,
                    dts: 0,
                    keyframe: true,
                };
                (source, vec![unit])
            });
            let (streams, units) = super::join_hd_clips(parts.collect(), (24_000, 1001)).unwrap();
            let hd = HdTitle {
                streams,
                units,
                codec,
                ..title((24_000, 1001), 1080)
            };
            let reader = hd.reader().unwrap();
            let units: Vec<Vec<u8>> = (0..2).map(|unit| reader.read(unit).unwrap()).collect();
            assert!((0..2).all(|unit| reader.len(unit) >= units[unit].len()));
            units
        };
        // M6.934: (what another encoder made, too)
        for second in [&same, &another] {
            let said = read(vec![encoded(&first), encoded(second)], HdCodec::H264);
            for unit in &said {
                let sps = h264_sps::first_in_annex_b(unit).unwrap();
                assert_eq!(sps.pic_timing, Some((18, 18)));
                assert!(unit.len() > coded(41, 0x80).len() + 40, "{}", unit.len());
            }
        }
        for (sources, codec, tick) in [
            (vec![encoded(&first), encoded(&other)], HdCodec::H264, 0),
            (
                vec![encoded(&first), HdSource::File(same.clone())],
                HdCodec::H264,
                0x80,
            ),
            (vec![encoded(&first), encoded(&same)], HdCodec::Mpeg2, 0x80),
        ] {
            assert_eq!(read(sources, codec), [coded(41, 0x80), coded(41, tick)]);
        }
    }

    /// The room of the drive of the folders named so, as the test says; the others' is not told (nothing is held back there).
    static FREE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

    /// M6.1709: (the room of the folders of [`an_earlier_versions_video_over_its_rate_is_made_again_or_kept_over_and_told`]).
    static EARLIER_FREE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

    fn free(folder: &std::path::Path) -> Option<u64> {
        let room = if folder.ends_with("kept-over-first") {
            &FREE
        } else if folder.ends_with("earlier-over") {
            &EARLIER_FREE
        } else {
            return None;
        };
        Some(room.load(std::sync::atomic::Ordering::Relaxed))
    }

    /// M6.1689: a video kept over its bit rate for want of room after a pass made it again smaller, over still (the drive's
    /// room fell meanwhile: other clips converted beside it), is encoded again from its start only once the drive has the
    /// room for it as large as it came out first, and what that is larger than the one in the cache, and that is what is
    /// said. Before, the room of the one in the cache was said and asked for: a drive given it took that one away, encoded
    /// it as large as it came out first, had no room to make it again, and kept it so, larger than the one taken away.
    #[test]
    fn video_kept_over_after_it_was_made_again_asks_for_the_room_to_encode_it_from_its_start() {
        use disccraft_transcode::hd::{AccessUnit, HdPart, write_h264_index};
        disccraft_transcode::hd::set_free_room(free);
        let dir = disccraft_test_support::TempDir::new("bd-hd-kept-over-first").unwrap();
        let cache = dir.join("kept-over-first");
        std::fs::create_dir_all(&cache).unwrap();
        let (es, index) = (cache.join("clip.h264"), cache.join("clip.idx"));
        let options = super::options(BdCodec::H264, BdVideo::Hd720p59, (3_500, 24_000)).unwrap();
        // A second of 720p 59.94 at 3.5 Mbit/s: 437,937 bytes (the cache's stream 1.3 times that, the first pass 1.6).
        let frames = 60_u64;
        let target = frames * 3_500_000 * 1001 / 60_000 / 8;
        let (now, first) = (target * 13 / 10, target * 16 / 10);
        let len = u32::try_from(now / frames).unwrap();
        let units: Vec<AccessUnit> = (0..frames)
            .map(|at| AccessUnit {
                offset: at * u64::from(len),
                len,
                pts: 0,
                dts: 0,
                keyframe: at % 30 == 0,
            })
            .collect();
        let cached = || {
            std::fs::write(&es, vec![0_u8; (u64::from(len) * frames) as usize]).unwrap();
            write_h264_index(&index, &units).unwrap();
            std::fs::write(super::kept_over_mark(&es), first.to_string()).unwrap();
        };
        cached();
        let clip = super::ToEncode {
            part: 0,
            name: "noise.mp4".to_owned(),
            encode: crate::chapter_gops::Encode {
                // (Not there: what is encoded again fails.)
                source: dir.join("noise.mp4"),
                from: disccraft_project::Tick(0),
                options: options.clone(),
                coding: (
                    0,
                    disccraft_transcode::Rendering::default(),
                    disccraft_transcode::RateMode::Vbr,
                    disccraft_transcode::hd::HdPreset::default(),
                ),
                label: String::new(),
            },
            files: (es.clone(), index.clone(), None),
            own: HdPart::default(),
        };
        // As large as it came out first, and the 0.3 of the target it is larger than the one in the cache.
        let room = super::kept_over_of(disccraft_project::TimelineId(1), &clip, &units).room;
        assert_eq!(room, first + (first - u64::from(len) * frames), "{target}");
        let encode = || {
            super::encoded_told(
                &clip.encode.source,
                (&es, &index, None),
                (&options, &HdPart::default()),
                &mut |_, _| {},
            )
        };
        // A byte less: used as it is, and kept over still.
        FREE.store(room - 1, std::sync::atomic::Ordering::Relaxed);
        let used = encode().map(|(made, over)| (made.len(), over));
        assert_eq!(
            used.ok(),
            Some((units.len(), true)),
            "encoded again with less room than it needs"
        );
        assert!(es.is_file() && super::kept_over_mark(&es).is_file());
        // With it: taken away and encoded again (which fails here, the source not being there). (And a petabyte more: what
        // the other tests' passes made again hold meanwhile is held back too.)
        FREE.store(room + (1 << 50), std::sync::atomic::Ordering::Relaxed);
        assert!(encode().is_err());
        assert!(!es.exists() && !index.exists());
        // A mark of M6.1679 (empty): the room of the stream as it is.
        cached();
        std::fs::write(super::kept_over_mark(&es), b"").unwrap();
        let room = super::kept_over_of(disccraft_project::TimelineId(1), &clip, &units).room;
        assert_eq!(room, u64::from(len) * frames);
    }

    /// M6.1709: a video in the cache over its bit rate as this version converts one again for (M6.1665), with no mark beside
    /// it (as 0.1.0-alpha.31 and the versions before it kept one), is taken away and converted again where the drive has the
    /// room for that, and kept, told as over its rate and so marked where it has not, as one of this version's is. Before,
    /// it was used as it was, without a word. One within its rate is used as it is, as are one this version made over its
    /// rate all the same ([`super::made_over_mark`]) and one of pictures between others (which this version does not make
    /// again for its rate).
    #[test]
    fn an_earlier_versions_video_over_its_rate_is_made_again_or_kept_over_and_told() {
        use disccraft_transcode::hd::{AccessUnit, HdPart, write_h264_index};
        use std::sync::atomic::Ordering::Relaxed;
        disccraft_transcode::hd::set_free_room(free);
        let dir = disccraft_test_support::TempDir::new("bd-hd-earlier-over").unwrap();
        let cache = dir.join("earlier-over");
        std::fs::create_dir_all(&cache).unwrap();
        let (es, index) = (cache.join("clip.h264"), cache.join("clip.idx"));
        let options = super::options(BdCodec::H264, BdVideo::Hd720p59, (3_500, 24_000)).unwrap();
        // Three seconds of 720p 59.94 at 3.5 Mbit/s: 1,313,812 bytes, a group of pictures each half second.
        let frames = 180_u64;
        let target = frames * 3_500_000 * 1001 / 60_000 / 8;
        // A stream of `share` of its target, and no mark beside it: its bytes and its pictures.
        let cached = |share: f64| {
            let len = (target as f64 * share / frames as f64) as u32;
            let units: Vec<AccessUnit> = (0..frames)
                .map(|at| AccessUnit {
                    offset: at * u64::from(len),
                    len,
                    pts: 0,
                    dts: 0,
                    keyframe: at % 30 == 0,
                })
                .collect();
            std::fs::write(&es, vec![0_u8; (u64::from(len) * frames) as usize]).unwrap();
            write_h264_index(&index, &units).unwrap();
            for mark in [super::kept_over_mark(&es), super::made_over_mark(&es)] {
                let _ = std::fs::remove_file(mark);
            }
            (u64::from(len) * frames, units.len())
        };
        let encode = |part: &HdPart| {
            super::encoded_told(
                // (Not there: what is encoded again fails.)
                &dir.join("noise.mp4"),
                (&es, &index, None),
                (&options, part),
                &mut |_, _| {},
            )
            .map(|(made, over)| (made.len(), over))
        };
        let whole = HdPart::default();
        // 1.3 times its rate, and the drive with a byte less free than the stream as it is: used as it is, told as kept over
        // and marked so. (M6.1711: as the transcode status finds it first, which writes nothing: used, or with the room made
        // again in its place.)
        let (bytes, units) = cached(1.3);
        // (As the build finds it, and as the status does, which remembers what it found.)
        let found = || {
            (
                super::in_cache(&es, &index, (&options, &whole)),
                super::in_cache_known(&es, &index, (&options, &whole)),
            )
        };
        EARLIER_FREE.store(bytes + (1 << 50), Relaxed);
        let status_with_room = found() == (super::InCache::Again, super::InCache::Again);
        EARLIER_FREE.store(bytes - 1, Relaxed);
        let status = (
            status_with_room,
            matches!(
                found(),
                (
                    super::InCache::Used {
                        units: Some(_),
                        kept: super::Kept::Earlier
                    },
                    super::InCache::Used {
                        units: None,
                        kept: super::Kept::Earlier
                    }
                )
            ),
            super::kept_over_mark(&es).exists() || !es.is_file(),
        );
        assert_eq!(status, (true, true, false));
        let without_room = (
            encode(&whole).ok(),
            super::kept_over_mark(&es).is_file(),
            es.is_file(),
        );
        // With the room (and a petabyte more: what the other tests' passes made again hold meanwhile is held back too): taken
        // away and encoded again (which fails here, the source not being there).
        cached(1.3);
        EARLIER_FREE.store(bytes + (1 << 50), Relaxed);
        let with_room = (encode(&whole).is_err(), es.exists() || index.exists());
        assert_eq!(
            (without_room, with_room),
            ((Some((units, true)), true, true), (true, false))
        );
        // Used as it is: within its rate (less than a hundredth over it); made over its rate by this version; of pictures
        // between others.
        cached(1.009);
        assert_eq!(encode(&whole).ok(), Some((units, false)), "within its rate");
        cached(1.3);
        std::fs::write(super::made_over_mark(&es), b"").unwrap();
        assert_eq!(encode(&whole).ok(), Some((units, false)), "made over");
        cached(1.3);
        let between = HdPart {
            between: true,
            ..HdPart::default()
        };
        assert_eq!(encode(&between).ok(), Some((units, false)), "between");
        assert!(es.is_file() && !super::kept_over_mark(&es).exists());
    }

    /// M6.1722: what the status finds of more streams than it keeps is kept for those its look asked first, and those of an
    /// earlier look go for the streams of a new one: all were forgotten once there were more, and the index of each was read
    /// again at each status.
    #[test]
    fn what_is_found_of_more_streams_than_are_kept_is_kept_for_the_first() {
        use disccraft_transcode::hd::{AccessUnit, HdPart, write_h264_index};
        let dir = disccraft_test_support::TempDir::new("bd-hd-founds").unwrap();
        let options = super::options(BdCodec::H264, BdVideo::Hd720p59, (3_500, 24_000)).unwrap();
        let units: Vec<AccessUnit> = (0..30_u64)
            .map(|at| AccessUnit {
                offset: at * 1_000,
                len: 1_000,
                pts: 0,
                dts: 0,
                keyframe: at == 0,
            })
            .collect();
        let streams: Vec<_> = (0..6)
            .map(|at| {
                let (es, index) = (
                    dir.join(format!("{at}.h264")),
                    dir.join(format!("{at}.idx")),
                );
                std::fs::write(&es, vec![0_u8; 30_000]).unwrap();
                write_h264_index(&index, &units).unwrap();
                (es, index)
            })
            .collect();
        let founds = std::sync::Mutex::new(super::Founds::new(4));
        // How many of `streams` had their indexes read.
        let read = |streams: &[(std::path::PathBuf, std::path::PathBuf)]| {
            let before = founds.lock().unwrap().put;
            for (es, index) in streams {
                let _ =
                    super::in_cache_known_in(&founds, es, index, (&options, &HdPart::default()));
            }
            founds.lock().unwrap().put - before
        };
        let first_look = {
            let _look = disccraft_transcode::OneLook::new();
            (read(&streams), read(&streams))
        };
        let new_look = {
            let _look = disccraft_transcode::OneLook::new();
            let others = streams.get(4..).unwrap();
            (read(others), read(others), read(streams.get(..1).unwrap()))
        };
        assert_eq!((first_look, new_look), ((6, 2), (2, 0, 1)));
    }

    /// M6.933: an encode in the cache that NVIDIA's encoder made for a buffer of 40 Mbit (its 1080p 23.976 at a constant
    /// 40 Mbps) is made again only if it needs more than a player's 30.
    #[test]
    fn an_encode_for_a_larger_buffer_is_made_again() {
        use disccraft_transcode::hd::{AccessUnit, HdPart, write_h264_index};
        let dir = disccraft_test_support::TempDir::new("bd-hd-larger-buffer").unwrap();
        let (es, index) = (dir.join("a.h264"), dir.join("a.idx"));
        // Parameter sets, the first one's end with its buffer or without, and an IDR picture.
        let card = |buffer: &[u8]| {
            let mut unit = vec![0, 0, 0, 1, 9, 0x10, 0, 0, 0, 1];
            unit.extend([
                0x67, 0x64, 0, 0x29, 0xac, 0x2b, 0x20, 0x0f, 0, 0x44, 0xfc, 0xb8,
            ]);
            unit.extend([0x0b, 0x50, 0x10, 0x10, 0x14, 0, 0, 0x0f, 0xa4, 0, 2, 0xee]);
            unit.extend(buffer);
            unit.extend([0, 0, 0, 1, 0x68, 0xeb, 0x8f, 0x2c, 0, 0, 0, 1]);
            unit.extend([0x65, 0xb8, 4, 4, 0x7f]);
            unit
        };
        let large = [
            3, 0x80, 0, 0, 9, 0x89, 0x68, 0, 0, 4, 0xc4, 0xb4, 0x1b, 0xbc, 0xb8, 0x28,
        ];
        let again = |coded: &[u8], bytes: [u32; 2]| {
            let mut offset = 0;
            let units = [(0, coded.len() as u32), (1, bytes[0]), (2, bytes[1])].map(|(at, len)| {
                offset += u64::from(len);
                AccessUnit {
                    offset: offset - u64::from(len),
                    len,
                    pts: at * 15_015 / 4,
                    dts: at * 15_015 / 4,
                    keyframe: at == 0,
                }
            });
            std::fs::write(&es, coded).unwrap();
            write_h264_index(&index, &units).unwrap();
            // (M6.1711: as the build and the transcode status find it.)
            let options =
                super::options(BdCodec::H264, BdVideo::Hd1080p23, (40_000, 40_000)).unwrap();
            super::in_cache(&es, &index, (&options, &HdPart::default())) == super::InCache::Larger
        };
        // Two pictures of 12 Mbit, and of 20.
        assert!(!again(&card(&large), [1_500_000; 2]));
        assert!(again(&card(&large), [2_500_000; 2]));
        // What was not made for a buffer, and what is not an encode, is not.
        assert!(!again(&card(&[2, 0x10]), [2_500_000; 2]));
        assert!(!again(&[], [2_500_000; 2]));
        assert!(!super::fills_a_larger_buffer(&dir.join("none"), &[]));
    }

    /// M6.810: a clip with a picture missing lasts until its last one has been shown.
    #[test]
    fn a_clip_with_a_picture_missing_is_as_long_as_it_is_shown() {
        use disccraft_transcode::hd::AccessUnit;
        let clip = |frames: &[i64]| {
            let units = frames
                .iter()
                .map(|&frame| AccessUnit {
                    offset: frame as u64 * 10,
                    len: 10,
                    pts: frame * 3003 / 2,
                    dts: frame * 3003 / 2,
                    keyframe: frame == 0,
                })
                .collect::<Vec<_>>();
            (HdSource::File("none.h264".into()), units)
        };
        let parts = vec![clip(&[0, 1, 3, 4]), clip(&[0, 1, 2]), clip(&[0, 1])];
        let (_, units) = super::join_hd_clips(parts, (60_000, 1001)).unwrap();
        assert_eq!(
            units
                .iter()
                .map(|unit| super::frame_of_90k(unit.pts, (60_000, 1001)).unwrap())
                .collect::<Vec<_>>(),
            [0, 1, 3, 4, 5, 6, 7, 8, 9]
        );
    }

    /// M6.788: a clip whose pictures wait for one other to be shown, before one whose pictures wait for two, is decoded a
    /// frame earlier (and the clip before it one more, when that has none to wait for): no two are decoded together.
    #[test]
    fn joined_clips_are_decoded_one_picture_after_the_other() {
        use disccraft_transcode::hd::AccessUnit;
        // (Shown in this order, as many frames after the decoding of the first one as `delay` says.)
        let clip = |delay: i64| {
            let units = (0..6)
                .map(|frame| AccessUnit {
                    offset: frame as u64 * 10,
                    len: 10,
                    pts: frame * 3003,
                    dts: (frame - delay) * 3003,
                    keyframe: frame == 0,
                })
                .collect::<Vec<_>>();
            (HdSource::File("none.h264".into()), units)
        };
        for delays in [[0, 1, 2], [1, 0, 2], [2, 2, 0], [0, 0, 0]] {
            let parts = delays.map(clip).to_vec();
            let (_, units) = super::join_hd_clips(parts, (30_000, 1001)).unwrap();
            assert!(
                units.array_windows().all(|[a, b]| a.dts < b.dts),
                "{delays:?}: {units:?}"
            );
            assert!(units.iter().all(|unit| unit.dts <= unit.pts));
            assert_eq!(
                units.iter().map(|unit| unit.pts / 3003).collect::<Vec<_>>(),
                (0..18).collect::<Vec<_>>()
            );
            // The last clip as it is, and nothing earlier than it has to be.
            assert_eq!(units[12].dts, (12 - delays[2]) * 3003);
            let most = *delays.iter().max().unwrap();
            assert_eq!(units[0].dts, -most * 3003, "{delays:?}");
        }
    }

    /// M6.1165: a clip that goes on the disc as it is is to end at the picture nearest its end on the timeline.
    #[test]
    fn a_clip_is_as_long_as_there_is_room_for_it() {
        const FILM: ((u32, u32), (u32, u32)) = ((30_000, 1001), (24_000, 1001));
        // 226 frames from picture 290 on: to 470.4.
        let room = Room {
            alone: false,
            held: false,
            start: 290,
            until: Some(588),
            last: false,
        };
        assert_eq!(
            [180, 181, 182].map(|own| room.pictures(own, FILM)),
            [180; 3]
        );
        // The last one only when the title would be more than a picture from the timeline's length.
        let last = Room { last: true, ..room };
        let lengths = [178, 179, 180, 181, 182].map(|own| last.pictures(own, FILM));
        assert_eq!(lengths, [180, 180, 180, 181, 180]);
        // Where the timeline has nothing to say of it.
        let alone = Room {
            alone: true,
            ..last
        };
        assert_eq!(alone.pictures(999, FILM), 999);
        // M6.1393: alone too, one whose last picture is held after its own is as long as the timeline has it.
        let held = Room {
            held: true,
            ..alone
        };
        assert_eq!(held.pictures(120, FILM), 180);
        let unknown = Room {
            until: None,
            ..room
        };
        assert_eq!(unknown.pictures(999, FILM), 999);
        // One whose place is taken has a picture left.
        let late = Room { start: 480, ..room };
        assert_eq!(late.pictures(40, FILM), 1);
        assert_eq!(
            room.pictures(u64::MAX, ((1, 1), (u32::MAX, 1))),
            588 * 4_294_967_295 - 290
        );
    }

    /// M6.1165: a clip that is encoded ends where it would have, whatever picture it starts with.
    #[test]
    fn an_encoded_clip_starts_where_the_one_before_it_ends() {
        const FILM: ((u32, u32), (u32, u32)) = ((30_000, 1001), (24_000, 1001));
        // Frames 588 to 688: pictures 470 to 550.
        let clip = ClipPictures {
            frame: 588,
            start: 470,
            own: None,
            natural: 80,
            until: Some(688),
            followed: true,
            held: false,
        };
        assert_eq!(clip.starting(470, FILM), (None, 0));
        let planned = ClipPictures {
            own: Some(81),
            ..clip
        };
        assert_eq!(planned.starting(470, FILM), (Some(81), 0));
        assert_eq!(clip.starting(471, FILM), (Some(79), 1));
        assert_eq!(clip.starting(468, FILM), (Some(82), 0));
        assert_eq!(clip.starting(560, FILM), (Some(1), 79));
        let last = ClipPictures {
            followed: false,
            ..clip
        };
        assert_eq!(last.starting(471, FILM), (None, 1));
    }

    /// M6.788: clips that start at an open group's I picture, whose three leading pictures are not of the clip (there is
    /// nothing to decode for that long after it): however many there are, none moves the ones before it.
    #[test]
    fn many_clips_cut_at_open_groups_keep_their_decoding_times() {
        use disccraft_transcode::hd::AccessUnit;
        let clip = || {
            let units = (0..12)
                .map(|frame| AccessUnit {
                    offset: frame as u64 * 10,
                    len: 10,
                    pts: frame * 3003,
                    dts: if frame == 0 {
                        -5 * 3003
                    } else {
                        (frame - 2) * 3003
                    },
                    keyframe: frame == 0,
                })
                .collect::<Vec<_>>();
            (HdSource::File("none.h264".into()), units)
        };
        let parts = (0..50).map(|_| clip()).collect();
        let (_, units) = super::join_hd_clips(parts, (30_000, 1001)).unwrap();
        // (The first clip is as it was cut.)
        assert_eq!(units[0].dts, -5 * 3003);
        for (at, unit) in units.iter().enumerate().skip(1) {
            assert_eq!(unit.dts, (at as i64 - 2) * 3003, "{at}");
        }
    }

    #[test]
    fn frames_have_their_length() {
        assert_eq!(title((24_000, 1001), 1080).frame_90k(), 3753);
        assert_eq!(title((30_000, 1001), 1080).frame_90k(), 3003);
        assert_eq!(title((24, 1), 1080).frame_90k(), 3750);
    }
}
