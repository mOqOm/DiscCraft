use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use disccraft_project::{Capacity, DiscKind, MAX_AUDIO_TRACKS, Project, Timeline, VideoStandard};
use disccraft_psmux::es::{
    Ac3Stream, EsError, LpcmStream, VideoStream, WavSamples, open_wav, parse_ac3_from,
    parse_video_reader, parse_wav,
};

use crate::cue_layout::Drawn;
use crate::prepare::{PreparedAudio, PreparedTitle};
use crate::{DvdError, ticks_to_27m};
use disccraft_menu::subtitle::{Cue, CueStyle, cue_shows, render_any_cue};
use disccraft_project::Tick;
use disccraft_psmux::mux::{FileBytes, SubpictureUnit, VideoBytes};
use disccraft_spu::{Bitmap, SpuParams, encode_spu, spu_delay_from_90k};

/// The most bytes of a file of the project's own (an asset's) that a title is read from (M6.1701: [`input_bytes`]).
const MAX_INPUT_BYTES: u64 = 8_589_934_592;

#[cfg(test)]
thread_local! {
    /// M6.1701: in a test of this crate, the most bytes of a file of the project's own on this thread
    /// ([`max_input_bytes`]); `None` for [`MAX_INPUT_BYTES`].
    pub(crate) static SMALLER_INPUTS: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

/// M6.1701: [`MAX_INPUT_BYTES`] (in a test of this crate, what it sets: [`SMALLER_INPUTS`]).
pub(crate) fn max_input_bytes() -> u64 {
    #[cfg(test)]
    if let Some(bytes) = SMALLER_INPUTS.with(std::cell::Cell::get) {
        return bytes;
    }
    MAX_INPUT_BYTES
}

/// M6.1701: the most bytes of a file that a build of `project` wrote in its cache for a title, and that the title is read
/// from a part at a time as it is written (the video it converted, joined of clips, or whose GOPs or picture shape it changed,
/// and the sound it made): twice the disc (of no larger a disc than BDXL's 128 GB), and no fewer than a file of the
/// project's own may have ([`MAX_INPUT_BYTES`]). Such a file was refused past 8 GiB as a file of the project's own is: one
/// title of a Blu-ray Disc in SD that took 8 GiB or more (one title on most of a BD-25) stopped its build ("asset larger
/// than 8 GiB"), and so did sound of 5.1 LPCM of 24 bits of 2 hours 46 minutes or more.
pub(crate) fn built_input_bytes(project: &Project) -> u64 {
    let disc = project
        .settings
        .capacity
        .bytes()
        .min(Capacity::Bd128.bytes());
    disc.saturating_mul(2).max(max_input_bytes())
}

/// M6.1701: the most bytes the file at `path` that a title of `project` is read from may have: one of the project's own
/// (an asset's file) [`MAX_INPUT_BYTES`], and one its build wrote [`built_input_bytes`]. (Told apart by the project's
/// files, not by their names: a file of the project named as the cache's are is the project's.)
pub(crate) fn input_bytes(project: &Project, path: &Path) -> u64 {
    let theirs = project
        .assets
        .values()
        .any(|asset| Path::new(&asset.path) == path || asset.media_file().as_ref() == path);
    if theirs {
        max_input_bytes()
    } else {
        built_input_bytes(project)
    }
}
pub(crate) const START_DTS: i64 = 8_100_000;
const MAX_CELLS: usize = 255;

/// One title's parsed and validated inputs.
pub(crate) struct LoadedTitle {
    pub(crate) video: VideoStream,
    /// The video's bytes: read from its file as it is muxed (empty for a Blu-ray HD title's).
    pub(crate) video_data: Box<dyn VideoBytes + Send + Sync>,
    pub(crate) audio: Vec<LoadedAudio>,
    pub(crate) cell_starts: Vec<i64>,
    /// The cells (0-based) that start a program, a chapter: all of them but the layer break's own cell.
    pub(crate) program_cells: Vec<usize>,
    /// The cell (0-based) that starts at the manual layer break, when it is in this title.
    pub(crate) layer_break_cell: Option<usize>,
    pub(crate) first_pts: i64,
    pub(crate) ntsc: bool,
    pub(crate) wide: bool,
    /// One list of subpicture units per subtitle track, and the tracks' languages.
    pub(crate) subpictures: Vec<Vec<SubpictureUnit>>,
    pub(crate) subtitle_languages: Vec<Option<[u8; 2]>>,
    /// The title's palette (`00 Y Cr Cb`): the colours its subtitles draw with.
    pub(crate) palette: [u32; 16],
    /// Still time of each cell (`0xFF` holds a slide of a slideshow until the viewer goes on: every slide of a
    /// manual-advance show, or the slides that have their own Manual Advance). Cells past its end have none.
    pub(crate) cell_stills: Vec<u8>,
}

/// The bytes of a loaded sound: a DVD's in memory, a Blu-ray's still in their file until its clip is written (M6.1051: the
/// sound of all its titles was in memory before the first clip was).
pub(crate) enum SoundBytes {
    File(FileBytes),
    /// A DVD's, read whole from the file at `path` (`len` bytes). M6.1214: let go of (`None`) while its title waits for the
    /// disc image its VOBs are written into, and read again then.
    Read {
        bytes: Option<Vec<u8>>,
        path: PathBuf,
        len: usize,
    },
}

/// What a sound that was let go of has: nothing.
static NO_BYTES: Vec<u8> = Vec::new();

impl SoundBytes {
    /// M6.1701: of a Blu-ray Disc, read a part at a time, of at most `room` bytes ([`input_bytes`]).
    fn open(path: &Path, (kind, room): (DiscKind, u64)) -> Result<Self, DvdError> {
        match kind {
            DiscKind::Dvd => Self::read(path),
            DiscKind::BluRay => open_path(path, room).map(Self::File),
        }
    }

    /// The whole file at `path`, in memory.
    fn read(path: &Path) -> Result<Self, DvdError> {
        let bytes = read_path(path)?;
        Ok(Self::Read {
            len: bytes.len(),
            bytes: Some(bytes),
            path: path.to_path_buf(),
        })
    }

    /// A DVD's, for its multiplexer (nothing of one that is still in its file).
    pub(crate) fn in_memory(&self) -> &[u8] {
        match self {
            Self::Read { bytes, .. } => bytes.as_deref().unwrap_or_default(),
            Self::File(_) => &[],
        }
    }

    fn bytes(&self) -> &dyn VideoBytes {
        match self {
            Self::Read { bytes, .. } => bytes.as_ref().unwrap_or(&NO_BYTES),
            Self::File(file) => file,
        }
    }

    fn rest(self) -> Self {
        match self {
            Self::File(file) => Self::File(file.rest()),
            memory => memory,
        }
    }

    /// M6.1214: lets go of a DVD's bytes until [`SoundBytes::wake`].
    fn let_go(&mut self) {
        if let Self::Read { bytes, .. } = self {
            *bytes = None;
        }
    }

    /// Reads the bytes that were let go of again: they must be as many as they were.
    fn wake(&mut self) -> Result<(), DvdError> {
        if let Self::Read {
            bytes: bytes @ None,
            path,
            len,
        } = self
        {
            let read = read_path(path)?;
            if read.len() != *len {
                return Err(changed(path));
            }
            *bytes = Some(read);
        }
        Ok(())
    }

    pub(crate) fn shared(self) -> Arc<dyn VideoBytes + Send + Sync> {
        match self {
            Self::Read {
                bytes: Some(bytes), ..
            } => Arc::new(bytes),
            Self::Read { bytes: None, .. } => Arc::new(Vec::new()),
            Self::File(file) => Arc::new(file),
        }
    }
}

/// M6.1214: the WAV file a DVD's LPCM was read from, so that its samples can be let go of while its title waits for the
/// disc image its VOBs are written into, and read again then.
pub(crate) struct WavFile {
    path: PathBuf,
    /// How many bytes of samples were let go of (`None`: they are in memory).
    resting: Option<usize>,
}

/// The error of a sound file that is not what it was when its title was made.
fn changed(path: &Path) -> DvdError {
    DvdError::Invalid(format!(
        "{}: the sound changed while the disc was made",
        path.display()
    ))
}

/// One loaded audio stream.
pub(crate) enum LoadedAudio {
    /// AC-3 stream and its elementary bytes.
    Ac3 {
        /// Parsed AC-3 stream.
        stream: Ac3Stream,
        /// AC-3 elementary bytes.
        data: SoundBytes,
        /// Optional ISO 639-1 language.
        language: Option<[u8; 2]>,
    },
    /// DTS stream and its elementary bytes.
    Dts {
        /// Parsed DTS stream.
        stream: disccraft_psmux::es::DtsStream,
        /// DTS elementary bytes.
        data: SoundBytes,
        /// Optional ISO 639-1 language.
        language: Option<[u8; 2]>,
    },
    /// DVD LPCM stream parsed from WAV.
    Lpcm {
        /// Parsed LPCM stream.
        stream: LpcmStream,
        /// Its samples, when they are still in their file (a Blu-ray's) and not in `stream`.
        samples: Option<WavSamples>,
        /// A DVD's WAV file, which the samples in `stream` were read from.
        wav: Option<WavFile>,
        /// Optional ISO 639-1 language.
        language: Option<[u8; 2]>,
    },
    /// MPEG-1 Layer II stream and its elementary bytes.
    Mp2 {
        /// Parsed MPEG audio stream.
        stream: disccraft_psmux::es::MpaStream,
        /// MPEG audio elementary bytes.
        data: SoundBytes,
        /// Optional ISO 639-1 language.
        language: Option<[u8; 2]>,
    },
}

impl WavFile {
    /// The WAV file at `path` of a disc of `kind`: a DVD's (a Blu-ray's samples stay in it, M6.1051).
    fn of(path: &Path, kind: DiscKind) -> Option<Self> {
        (kind == DiscKind::Dvd).then(|| Self {
            path: path.to_path_buf(),
            resting: None,
        })
    }
}

impl LoadedAudio {
    /// M6.1214: lets go of a DVD's bytes until [`LoadedAudio::wake`] (its title waits for the disc image its VOBs are
    /// written into).
    fn let_go(&mut self) {
        match self {
            Self::Ac3 { data, .. } | Self::Dts { data, .. } | Self::Mp2 { data, .. } => {
                data.let_go();
            }
            Self::Lpcm {
                stream,
                wav: Some(wav),
                ..
            } => {
                wav.resting = Some(stream.data.len());
                stream.data = Vec::new();
            }
            Self::Lpcm { wav: None, .. } => {}
        }
    }

    /// Reads what was let go of again, as it was: an error when the file is no longer what it was.
    fn wake(&mut self) -> Result<(), DvdError> {
        match self {
            Self::Ac3 { data, .. } | Self::Dts { data, .. } | Self::Mp2 { data, .. } => data.wake(),
            Self::Lpcm {
                stream,
                wav: Some(wav),
                ..
            } => {
                let Some(kept) = wav.resting else {
                    return Ok(());
                };
                let mut read = parse_wav(&read_path(&wav.path)?)
                    .map_err(|err| DvdError::Invalid(format!("WAV parse error: {err}")))?;
                let same = (read.sample_rate, read.channels, read.bits, read.frame_bytes)
                    == (
                        stream.sample_rate,
                        stream.channels,
                        stream.bits,
                        stream.frame_bytes,
                    );
                if !same || read.data.len() < kept {
                    return Err(changed(&wav.path));
                }
                // (It ended with the video, M6.806.)
                read.data.truncate(kept);
                stream.data = read.data;
                wav.resting = None;
                Ok(())
            }
            Self::Lpcm { wav: None, .. } => Ok(()),
        }
    }
}

impl LoadedTitle {
    /// M6.1214: lets go of what a DVD's title holds of its files (its sound, what was read of its video) while it waits for
    /// the disc image its VOBs are written into, until [`LoadedTitle::wake`].
    pub(crate) fn let_go(&mut self) {
        self.audio.iter_mut().for_each(LoadedAudio::let_go);
        self.video_data.let_go();
    }

    /// Reads the sound that was let go of again (the video is read as it is muxed).
    pub(crate) fn wake(&mut self) -> Result<(), DvdError> {
        self.audio.iter_mut().try_for_each(LoadedAudio::wake)
    }
}

/// Load and validate one timeline.
pub(crate) fn load_title(
    project: &Project,
    timeline: &Timeline,
    standard: VideoStandard,
    prepared: &PreparedTitle,
) -> Result<LoadedTitle, DvdError> {
    load_title_breaking(project, timeline, standard, (prepared, None))
}

/// [`load_title`], with the layer break the build of a dual-layer image puts itself `at` (90 kHz from the title's start,
/// a VOBU's: M6.1483) when the project sets none by hand.
pub(crate) fn load_title_breaking(
    project: &Project,
    timeline: &Timeline,
    standard: VideoStandard,
    (prepared, at): (&PreparedTitle, Option<u64>),
) -> Result<LoadedTitle, DvdError> {
    let video_path = &prepared.video_path;
    let (video, video_data) = load_video(video_path, input_bytes(project, video_path))?;

    validate_video(&video, standard)?;
    let first_pts = first_pts(&video)?;
    let mut chapter_starts = cell_starts(timeline)?;
    let gops = gop_times(&video, first_pts);
    if project.settings.kind == disccraft_project::DiscKind::Dvd {
        // M6.1117: a GOP for each, also for two that are nearest to one.
        chapter_starts =
            crate::close_chapters::on_their_own(&gops, &chapter_starts).ok_or_else(|| {
                DvdError::Invalid(format!(
                    "timeline \"{}\" has {} chapters and its video only {} places where one can start: remove some",
                    timeline.name,
                    chapter_starts.len(),
                    gops.len()
                ))
            })?;
    }
    let layer_break = match crate::prepare::layer_break_time(project, timeline) {
        Some(time) => {
            // The frame's own time, where the transcode started a GOP for it.
            let frame = crate::prepare::frame_at(time.0, standard);
            let frames = frames(&video, standard);
            if frame >= frames {
                return Err(DvdError::Invalid(format!(
                    "the layer break (frame {frame}) is past the end of timeline \"{}\" ({frames} frames)",
                    timeline.name
                )));
            }
            Some(at_chapters_gop(
                &gops,
                &chapter_starts,
                frame_time_27m(frame, standard),
            ))
        }
        // (The GOP its VOBU starts, or a chapter's at it.)
        None => at.map(|time_90k| {
            let time = i64::try_from(time_90k.saturating_mul(300)).unwrap_or(i64::MAX);
            at_chapters_gop(&gops, &chapter_starts, time)
        }),
    };
    let (cell_starts, program_cells, layer_break_cell) =
        with_layer_break(&chapter_starts, layer_break, standard)?;
    let disc_language = audio_language(project);
    let mut audio = load_audio(
        timeline,
        first_pts,
        &prepared.audio_tracks,
        disc_language,
        project,
    )?;
    // The title is as long as its video: sound that goes on past the last picture (a longer file, a clip moved
    // along its track) is left off, so no cell ends in sound without pictures, and so are subtitles (M6.806).
    let end = video
        .pictures
        .iter()
        .map(|picture| picture.pts)
        .max()
        .map(|last| last.saturating_add(frame_time_27m(1, standard)));
    // (M6.1421: as Project Check drew them, where it did.)
    let subtitles = crate::subtitle_load::dvd_subtitles(
        project,
        timeline,
        (first_pts, end.unwrap_or(i64::MAX)),
        standard,
    )?;

    // A transcoded asset brings its own soundtrack (AC-3) when the timeline has no explicit audio tracks.
    if audio.is_empty()
        && let Some(path) = &prepared.transcoded_audio
    {
        audio.push(load_soundtrack(
            path,
            first_pts + prepared.soundtrack_delay,
            disc_language,
            project,
        )?);
    }
    if let Some(end) = end {
        for track in &mut audio {
            end_audio_at(track, first_pts, end);
        }
    }

    Ok(LoadedTitle {
        video,
        video_data,
        audio,
        cell_starts,
        program_cells,
        layer_break_cell,
        first_pts,
        ntsc: standard == VideoStandard::Ntsc,
        wide: timeline.wide(&project.settings),
        subpictures: subtitles.streams,
        subtitle_languages: subtitles.languages,
        palette: subtitles.palette,
        cell_stills: Vec::new(),
    })
}

/// A timeline's sound, chapters and timing without its video, for a Blu-ray title whose video is encoded in HD on
/// its own: the video is empty and starts at the time an I/P MPEG-2 title's would ([`START_DTS`]); the subtitles
/// are rendered at the HD size elsewhere.
pub(crate) fn load_title_without_video(
    project: &Project,
    timeline: &Timeline,
    standard: VideoStandard,
    prepared: &PreparedTitle,
) -> Result<LoadedTitle, DvdError> {
    let first_pts = START_DTS;
    let (cell_starts, program_cells, _) =
        with_layer_break(&cell_starts(timeline)?, None, standard)?;
    let disc_language = audio_language(project);
    let mut audio = load_audio(
        timeline,
        first_pts,
        &prepared.audio_tracks,
        disc_language,
        project,
    )?;
    if audio.is_empty()
        && let Some(path) = &prepared.transcoded_audio
    {
        audio.push(load_soundtrack(
            path,
            first_pts + prepared.soundtrack_delay,
            disc_language,
            project,
        )?);
    }
    Ok(LoadedTitle {
        video: VideoStream {
            sequence: disccraft_psmux::es::SequenceInfo {
                width: 0,
                height: 0,
                aspect_code: 0,
                frame_rate_code: 0,
                bit_rate_400: 0,
                vbv_buffer_size: 0,
                progressive_sequence: false,
                profile_level: 0,
            },
            pictures: Vec::new(),
            has_sequence_end: false,
        },
        video_data: Box::new(Vec::new()),
        audio,
        cell_starts,
        program_cells,
        layer_break_cell: None,
        first_pts,
        ntsc: standard == VideoStandard::Ntsc,
        wide: timeline.wide(&project.settings),
        subpictures: Vec::new(),
        subtitle_languages: Vec::new(),
        palette: text_palette(),
        cell_stills: Vec::new(),
    })
}

/// A title's subtitle streams (its subpicture units), their languages and the palette they draw with.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TitleSubtitles {
    pub(crate) streams: Vec<Vec<SubpictureUnit>>,
    pub(crate) languages: Vec<Option<[u8; 2]>>,
    pub(crate) palette: [u32; 16],
    /// M6.1421: the latest end of the drawn subtitles that show (from the timeline's start), before they are cut at the
    /// end of the video.
    pub(crate) latest: Tick,
}

impl TitleSubtitles {
    /// M6.1421: these subtitles, loaded from the timeline's start to no end (`load_subtitles` with 0 and `i64::MAX`), as
    /// `load_subtitles` loads them from `first_pts` to `end`: the same units later by `first_pts`, without those from `end`
    /// on. `None` where that may not be so: where a drawn subtitle would be cut at the end, or a time would overflow.
    pub(crate) fn from(&self, first_pts: i64, end: i64) -> Option<Self> {
        if self.latest > drawn_length(first_pts, end) {
            return None;
        }
        let mut streams = Vec::with_capacity(self.streams.len());
        for units in &self.streams {
            let mut moved = Vec::with_capacity(units.len());
            for unit in units {
                let pts = unit.pts.checked_add(first_pts)?;
                if pts < end {
                    moved.push(SubpictureUnit {
                        pts,
                        data: unit.data.clone(),
                    });
                }
            }
            streams.push(moved);
        }
        Some(Self {
            streams,
            languages: self.languages.clone(),
            palette: self.palette,
            latest: self.latest,
        })
    }

    /// What they hold, bytes.
    pub(crate) fn bytes(&self) -> usize {
        let units = self.streams.iter().flatten();
        units.fold(0, |bytes, unit| {
            bytes
                .saturating_add(unit.data.len())
                .saturating_add(std::mem::size_of::<SubpictureUnit>())
        })
    }
}

/// How long a title's drawn subtitles may be (from the timeline's start) when its video starts at `first_pts` and ends at
/// `end` (27 MHz): one that goes on longer is cut there.
fn drawn_length(first_pts: i64, end: i64) -> Tick {
    Tick(end.saturating_sub(first_pts).saturating_mul(9408))
}

/// The kind of a subtitle file, by its extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SubtitleFile {
    /// SRT, WebVTT or a timecoded text script: drawn.
    Text,
    /// VobSub (`.idx` + `.sub`): a DVD's subpictures, passed through.
    VobSub,
    /// PGS (`.sup`): a Blu-ray's subtitles, passed through.
    Pgs,
}

pub(crate) fn subtitle_file(path: &Path) -> SubtitleFile {
    match path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("idx") => SubtitleFile::VobSub,
        Some("sup") => SubtitleFile::Pgs,
        _ => SubtitleFile::Text,
    }
}

#[cfg(test)]
thread_local! {
    /// M6.1421: how many times this thread has loaded a title's subtitles ([`load_subtitles`]).
    pub(crate) static SUBTITLE_LOADS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// Load every subtitle track of the timeline as DVD subpicture units: text drawn (white text, black outline), a
/// VobSub's units as they are with their colours moved into the title's palette. What lies past `end` (27 MHz, the
/// end of the video) is left off: a unit there would be multiplexed behind the last picture, and a player would hold
/// that picture until the unit's time has come.
pub(crate) fn load_subtitles(
    project: &Project,
    timeline: &Timeline,
    first_pts: i64,
    end: i64,
    standard: VideoStandard,
) -> Result<TitleSubtitles, DvdError> {
    #[cfg(test)]
    SUBTITLE_LOADS.set(SUBTITLE_LOADS.get().saturating_add(1));
    if timeline.subtitles.len() > 32 {
        return Err(DvdError::Invalid(
            "a DVD title holds at most 32 subtitle tracks".to_string(),
        ));
    }
    let height = if standard == VideoStandard::Ntsc {
        480
    } else {
        576
    };
    let paths: Vec<&Path> = timeline
        .subtitles
        .iter()
        .map(|track| {
            project
                .assets
                .get(&track.asset)
                .map(|asset| Path::new(asset.path.as_str()))
                .ok_or_else(|| DvdError::Invalid("subtitle asset does not exist".to_string()))
        })
        .collect::<Result<_, _>>()?;
    // SRT, WebVTT or a timecoded text script, in UTF-8 / UTF-16 / Shift_JIS (or the subtitles edited in the project).
    let mut texts = timeline
        .subtitles
        .iter()
        .zip(&paths)
        .map(|(track, path)| match project.assets.get(&track.asset) {
            Some(asset) if subtitle_file(path) == SubtitleFile::Text => {
                disccraft_menu::subtitle_file::track_cues(track, asset, &project.settings)
                    .map_err(|e| DvdError::Invalid(e.to_string()))
            }
            _ => Ok(Vec::new()),
        })
        .collect::<Result<Vec<_>, _>>()?;
    // The subtitle's own colour group where it has one, else the track's.
    let mut groups = [false; 3];
    for (track, cues) in timeline.subtitles.iter().zip(&texts) {
        for (_, cue) in cues {
            let group = cue.look.group.unwrap_or(track.group).min(2);
            if let Some(used) = groups.get_mut(usize::from(group)) {
                *used = true;
            }
        }
    }
    let colors = project.subtitle_colors_or_default(timeline.subtitle_colors);
    // Drawn text takes the colour set's entries (0 to 9); a VobSub's colours follow them.
    let mut palette = crate::vobsub::PaletteBuilder::new(subtitle_palette(&colors), groups);
    let mut streams = Vec::new();
    let mut languages = Vec::new();
    let mut latest = Tick(0);
    for ((track, path), text) in timeline.subtitles.iter().zip(paths).zip(&mut texts) {
        let (mut units, file_language) = match subtitle_file(path) {
            // M6.1421: a Blu-ray's SD title draws its subtitles as presentation graphics (`streams::subtitle_tracks`), and
            // they were drawn here as well and left.
            SubtitleFile::Text if project.settings.kind == DiscKind::BluRay => (Vec::new(), None),
            SubtitleFile::Text => {
                let cues = std::mem::take(text).into_iter().map(|(_, cue)| cue);
                let mut drawn = Vec::new();
                // A subtitle added in the Monitor and not typed yet has nothing to show; a picture subtitle (an
                // image script's) is its picture.
                let length = drawn_length(first_pts, end);
                let mut shown = Vec::new();
                for mut cue in cues.filter(cue_shows) {
                    latest = latest.max(cue.end);
                    cue.end = cue.end.min(length);
                    if cue.start < cue.end {
                        shown.push(cue);
                    }
                }
                // (M6.1408: drawn on several threads.)
                let pictures = crate::parallel::each(&shown, |cue| {
                    // The subtitle's own group, stroke and place where it has them, else the track's (M6.1306:
                    // and its own text frame).
                    let style = CueStyle::of(&cue.look);
                    let look = spu_look(&colors, cue.look.group.unwrap_or(track.group));
                    draw_cue(cue, height, style, look)
                });
                for picture in pictures {
                    // M6.1303: a picture subtitle all of its background colour shows nothing.
                    if let Some(picture) = picture? {
                        drawn.push(picture);
                    }
                }
                // M6.805: a subpicture takes the place of the one before it, so subtitles that are on the screen at
                // the same time go in one.
                let units = crate::cue_layout::one_at_a_time(drawn, height)
                    .into_iter()
                    .map(|cue| subpicture_unit(cue, first_pts, height))
                    .collect::<Result<Vec<_>, _>>()?;
                (units, None)
            }
            // M6.546: a Blu-ray's SD title takes a VobSub as PGS (`streams::subtitle_tracks`), as a `.sup`.
            SubtitleFile::VobSub if project.settings.kind == DiscKind::BluRay => (Vec::new(), None),
            SubtitleFile::VobSub => {
                let vobsub = crate::vobsub::vobsub_for_dvd(path, (720, height), track)?;
                let mut units = Vec::with_capacity(vobsub.units.len());
                for (ms, mut spu) in vobsub.units {
                    palette.remap(&mut spu, &vobsub.palette);
                    let pts = first_pts.saturating_add(ms.saturating_mul(27_000));
                    units.push(SubpictureUnit { pts, data: spu });
                }
                (units, vobsub.language)
            }
            // M6.422: a Blu-ray's SD title takes the PGS segments themselves (`streams::subtitle_tracks`, which
            // replaces these units), so nothing is drawn for it here (this stopped such a build before).
            SubtitleFile::Pgs if project.settings.kind == DiscKind::BluRay => (Vec::new(), None),
            // M6.541: on a DVD, each picture drawn in the DVD's four colours (`pgs_spu`); M6.1282: where the title's
            // video lies.
            SubtitleFile::Pgs => {
                let fit = crate::pgs_spu::Fit {
                    frame: (720, height),
                    title_wide: Some(timeline.wide(&project.settings)),
                };
                let pgs = crate::pgs_spu::read_pgs_for_dvd(path, fit, track)?;
                let mut units = Vec::with_capacity(pgs.units.len());
                for (pts, mut spu) in pgs.units {
                    palette.remap(&mut spu, &pgs.palette);
                    let pts = first_pts.saturating_add(pts.saturating_mul(300));
                    units.push(SubpictureUnit { pts, data: spu });
                }
                (units, None)
            }
        };
        units.retain(|unit| unit.pts < end);
        streams.push(units);
        languages.push(parse_language(&track.language).or(file_language));
    }
    Ok(TitleSubtitles {
        streams,
        languages,
        palette: palette.palette(),
        latest,
    })
}

/// A title's colour table for a colour set: 0 black, then each group's letters, stroke and anti-alias colour (1 to 3
/// for group 1, 4 to 6 for group 2, 7 to 9 for group 3), the rest black. Entries are `00 Y Cr Cb`.
pub(crate) fn subtitle_palette(set: &disccraft_project::SubtitleColorSet) -> [u32; 16] {
    let black = disccraft_menu::ycrcb_entry([0, 0, 0]);
    let mut palette = [black; 16];
    for (index, group) in set.groups.iter().enumerate() {
        let base = index.saturating_mul(3);
        for (offset, color) in [
            (1, group.fill),
            (2, group.stroke),
            (3, group.antialias_color()),
        ] {
            if let Some(slot) = palette.get_mut(base.saturating_add(offset)) {
                *slot = disccraft_menu::ycrcb_entry(color.rgb);
            }
        }
    }
    palette
}

/// The colour numbers and contrasts of a subpicture of `group` (from 0): pixel 1 the letters, pixel 2 the stroke,
/// pixel 3 the anti-alias colour.
pub(crate) fn spu_look(set: &disccraft_project::SubtitleColorSet, group: u8) -> SpuLook {
    let group = group.min(2);
    let colors = set.group(group);
    let base = group.saturating_mul(3);
    // 0 to 100 percent as a contrast of 0 to 15.
    let contrast = |opacity: u8| {
        let scaled = (u16::from(opacity.min(100)) * 15 + 50) / 100;
        u8::try_from(scaled).unwrap_or(15)
    };
    (
        [
            0,
            base.saturating_add(1),
            base.saturating_add(2),
            base.saturating_add(3),
        ],
        [
            0,
            contrast(colors.fill.opacity),
            contrast(colors.stroke.opacity),
            contrast(colors.antialias_color().opacity),
        ],
    )
}

/// The look of a slide's subtitle: its stroke and its place.
pub(crate) fn slide_cue_style(slide: &disccraft_project::Slide) -> CueStyle {
    CueStyle {
        outline: slide.subtitle_stroke.pixels(),
        vertical: slide.subtitle_align,
        horizontal: disccraft_project::SubtitleJustify::Center,
        frame: None,
    }
}

/// One cue as a DVD subpicture unit, drawn in `style` with the colour numbers and contrasts of its group (`None` when
/// it draws nothing).
pub(crate) fn subtitle_unit_styled(
    cue: &Cue,
    first_pts: i64,
    height: u16,
    style: CueStyle,
    look: SpuLook,
) -> Result<Option<SubpictureUnit>, DvdError> {
    draw_cue(cue, height, style, look)?
        .map(|drawn| subpicture_unit(drawn, first_pts, height))
        .transpose()
}

/// The colour numbers and the contrasts of a subpicture's four pixel values.
type SpuLook = ([u8; 4], [u8; 4]);

/// One cue drawn in `style` for the DVD's frame (`None` for a picture subtitle with nothing to draw).
fn draw_cue(
    cue: &Cue,
    height: u16,
    style: CueStyle,
    look: SpuLook,
) -> Result<Option<Drawn<SpuLook>>, DvdError> {
    let Some(bitmap) = render_any_cue(cue, 720, height, style)
        .map_err(|e| DvdError::Invalid(format!("subtitle: {e}")))?
    else {
        return Ok(None);
    };
    Ok(Some(Drawn {
        start: cue.start,
        end: cue.end,
        bitmap,
        fixed: cue.image.is_some(),
        look,
        runs_on: false,
    }))
}

/// One picture of a subtitle track as a DVD subpicture unit.
fn subpicture_unit(
    cue: Drawn<SpuLook>,
    first_pts: i64,
    height: u16,
) -> Result<SubpictureUnit, DvdError> {
    let bitmap = cue.bitmap;
    let (colors, alpha) = cue.look;
    let mut duration_90k = ticks_to_27m(Tick(cue.end.0.saturating_sub(cue.start.0))) / 300;
    if cue.runs_on {
        // The stop command counts in steps of 1024 / 90000 seconds: the step after the next unit's start, so that
        // a subtitle both show does not blink.
        duration_90k = duration_90k.saturating_add(1023);
    }
    let params = SpuParams {
        x: bitmap.x,
        y: bitmap.y,
        colors,
        alpha,
        forced: false,
        stop_delay: Some(spu_delay_from_90k(
            u32::try_from(duration_90k).unwrap_or(u32::MAX),
        )),
    };
    let mut spu = Bitmap {
        width: bitmap.width,
        height: bitmap.height,
        pixels: bitmap.pixels,
    };
    crate::fit_subpicture(&mut spu, params.y, height);
    let data =
        encode_spu(&spu, &params).map_err(|e| DvdError::Invalid(format!("subtitle: {e}")))?;
    let pts = first_pts
        .checked_add(ticks_to_27m(cue.start))
        .ok_or_else(|| DvdError::Invalid("subtitle time overflow".to_string()))?;
    Ok(SubpictureUnit { pts, data })
}

/// Convert a channel count to the DVD byte range.
pub(crate) fn channels_u8<T: TryInto<u8>>(value: T) -> Result<u8, DvdError> {
    value
        .try_into()
        .map_err(|_| DvdError::Invalid("channel count out of range".to_string()))
}

/// The video elementary stream at `path`, parsed as it is read and then read again from the file as it is muxed:
/// a title's video is never in memory whole (M6.1701: its pictures' places and times are, 56 bytes a picture: 60 MB of 10
/// hours of NTSC). Of at most `room` bytes ([`input_bytes`]; [`MAX_INPUT_BYTES`] for a file of the project's own).
pub(crate) fn load_video(
    path: &Path,
    room: u64,
) -> Result<(VideoStream, Box<dyn VideoBytes + Send + Sync>), DvdError> {
    check_path(path, room)?;
    let file = fs::File::open(path).map_err(|err| crate::io_error(path, err))?;
    let video = parse_video_reader(std::io::BufReader::new(file), START_DTS)
        .map_err(|err| DvdError::Invalid(format!("video parse error: {err}")))?;
    let bytes = FileBytes::open(path).map_err(|err| crate::io_error(path, err))?;
    Ok((video, Box::new(bytes.rest())))
}

/// Opens an input file of at most `room` bytes ([`input_bytes`]) to read it a part at a time.
fn open_path(path: &Path, room: u64) -> Result<FileBytes, DvdError> {
    check_path(path, room)?;
    FileBytes::open(path).map_err(|err| crate::io_error(path, err))
}

/// Read a whole input file (bounded by [`MAX_INPUT_BYTES`]: M6.1701, whoever's it is, as it is read into memory whole).
fn read_path(path: &Path) -> Result<Vec<u8>, DvdError> {
    check_path(path, max_input_bytes())?;
    fs::read(path).map_err(|err| crate::io_error(path, err))
}

/// An input file is a file of at most `room` bytes.
fn check_path(path: &Path, room: u64) -> Result<(), DvdError> {
    let metadata = fs::metadata(path).map_err(|err| crate::io_error(path, err))?;

    if !metadata.is_file() {
        return Err(DvdError::Invalid(format!(
            "asset is not a file: {}",
            path.display()
        )));
    }
    if metadata.len() > room {
        return Err(DvdError::Unsupported(too_large(path, room)));
    }
    Ok(())
}

/// M6.1701: what is said of the file at `path`, larger than `room` bytes: of a file of the project's own as before ("asset
/// larger than 8 GiB"), of one the build wrote how large it may be.
fn too_large(path: &Path, room: u64) -> String {
    if room <= max_input_bytes() {
        return format!("asset larger than 8 GiB: {}", path.display());
    }
    // `as`: bytes of a disc.
    let gib = room as f64 / f64::from(1_u32 << 30);
    format!(
        "a file the build made is larger than {gib:.2} GiB ({room} bytes): {}",
        path.display()
    )
}

/// The fastest MPEG-1 video a DVD carries, bit/s.
pub(crate) const MPEG1_MAX_BITRATE: u64 = 1_856_000;

/// The bit rate field of an MPEG-1 sequence header whose stream's rate varies: all ones (ISO/IEC 11172-2
/// 2.4.3.2).
pub(crate) const MPEG1_VARIABLE_RATE: u32 = 0x3_FFFF;

/// The most bits a second of a stream of `standard` carries (M6.362): the largest of every run of a second's
/// pictures (30 at 29.97 a second, 25 at 25), given each picture's bytes in decode order, at the standard's frame
/// rate. What a stream marked variable is measured by.
pub(crate) fn peak_bit_rate(sizes: impl IntoIterator<Item = u64>, standard: VideoStandard) -> u64 {
    let per_second = match standard {
        VideoStandard::Ntsc => 30,
        VideoStandard::Pal => 25,
    };
    let mut window = std::collections::VecDeque::with_capacity(per_second);
    let (mut sum, mut most) = (0u64, 0u64);
    for size in sizes {
        window.push_back(size);
        sum = sum.saturating_add(size);
        if window.len() > per_second {
            sum = sum.saturating_sub(window.pop_front().unwrap_or(0));
        }
        most = most.max(sum);
    }
    let bits = most.saturating_mul(8);
    match standard {
        // 30 pictures take 30 × 1001 / 30000 s.
        VideoStandard::Ntsc => bits.saturating_mul(1000) / 1001,
        VideoStandard::Pal => bits,
    }
}

fn validate_video(video: &VideoStream, standard: VideoStandard) -> Result<(), DvdError> {
    let sequence = &video.sequence;
    let (ifo_standard, want_rate) = match standard {
        VideoStandard::Ntsc => (disccraft_ifo::Standard::Ntsc, 4u8),
        VideoStandard::Pal => (disccraft_ifo::Standard::Pal, 3u8),
    };

    // One of the DVD picture sizes: 720 or 704 wide at full height, 352 wide at full or half height.
    let Some(resolution) =
        disccraft_ifo::Resolution::of_picture(sequence.width, sequence.height, ifo_standard)
    else {
        return Err(DvdError::Unsupported(format!(
            "video size {}x{} is not a DVD size for {standard:?}",
            sequence.width, sequence.height
        )));
    };
    let small = matches!(
        resolution,
        disccraft_ifo::Resolution::Half | disccraft_ifo::Resolution::Quarter
    );
    // MPEG-1 video (M6.350): 352x240 / 352x288 at the standard's rate, up to 1.856 Mbit/s; its aspect code is a
    // pixel aspect ratio, and the title is 4:3.
    if sequence.is_mpeg1() {
        // A stream marked variable is measured (M6.362).
        let bit_rate = if sequence.bit_rate_400 == MPEG1_VARIABLE_RATE {
            peak_bit_rate(
                video
                    .pictures
                    .iter()
                    .map(|picture| u64::try_from(picture.len).unwrap_or(u64::MAX)),
                standard,
            )
        } else {
            u64::from(sequence.bit_rate_400).saturating_mul(400)
        };
        if resolution != disccraft_ifo::Resolution::Quarter
            || sequence.frame_rate_code != want_rate
            || bit_rate > MPEG1_MAX_BITRATE
        {
            return Err(DvdError::Unsupported(format!(
                "MPEG-1 video goes on a DVD at 352x{} and up to 1.856 Mbit/s ({}x{} at {bit_rate} bit/s)",
                if standard == VideoStandard::Ntsc {
                    240
                } else {
                    288
                },
                sequence.width,
                sequence.height
            )));
        }
        return Ok(());
    }
    if small && sequence.aspect_code == 3 {
        return Err(DvdError::Unsupported(
            "a 352-wide DVD video must be 4:3".to_string(),
        ));
    }
    if sequence.frame_rate_code != want_rate {
        return Err(DvdError::Unsupported(format!(
            "video frame_rate_code {} is not {want_rate} for {standard:?}",
            sequence.frame_rate_code
        )));
    }
    if sequence.aspect_code != 2 && sequence.aspect_code != 3 {
        return Err(DvdError::Unsupported(
            "DVD video must be 4:3 (aspect_code 2) or 16:9 (aspect_code 3)".to_string(),
        ));
    }

    let bit_rate = u64::from(sequence.bit_rate_400)
        .checked_mul(400)
        .ok_or_else(|| DvdError::Invalid("video bit rate overflow".to_string()))?;
    if bit_rate > 9_800_000 {
        return Err(DvdError::Unsupported(format!(
            "video bit rate {bit_rate} exceeds DVD maximum 9800000"
        )));
    }

    Ok(())
}

fn first_pts(video: &VideoStream) -> Result<i64, DvdError> {
    video
        .pictures
        .iter()
        .map(|picture| picture.pts)
        .min()
        .ok_or_else(|| DvdError::Invalid("video has no pictures".to_string()))
}

/// When the GOPs of `video` are shown, counted from `first_pts` (27 MHz).
fn gop_times(video: &VideoStream, first_pts: i64) -> Vec<i64> {
    let mut gops: Vec<i64> = Vec::new();
    for picture in &video.pictures {
        let time = picture.pts.saturating_sub(first_pts);
        match gops.last_mut() {
            Some(start) if !picture.gop_start => *start = time.min(*start),
            _ => gops.push(time),
        }
    }
    gops
}

/// The layer break at `time`, or the chapter it takes the GOP of (M6.867): video that goes on the disc as it is may have
/// no GOP of its own between the two (`gops`, [`gop_times`]), and two cells cannot start at one.
fn at_chapters_gop(gops: &[i64], chapters: &[i64], time: i64) -> i64 {
    // (The first of equally near ones, as the multiplexer picks it.)
    let nearest = |time: i64| {
        let away = |gop: &i64| gop.saturating_sub(time).abs();
        gops.iter().copied().min_by_key(away)
    };
    let taken = nearest(time);
    chapters
        .iter()
        .copied()
        .find(|chapter| nearest(*chapter) == taken)
        .unwrap_or(time)
}

fn cell_starts(timeline: &Timeline) -> Result<Vec<i64>, DvdError> {
    if timeline.chapters.is_empty() {
        return Err(DvdError::Invalid("timeline has no chapters".to_string()));
    }
    if timeline.chapters.len() > MAX_CELLS {
        return Err(DvdError::Unsupported("too many chapters".to_string()));
    }

    let mut starts = Vec::with_capacity(timeline.chapters.len());
    let mut previous: Option<i64> = None;

    for chapter in &timeline.chapters {
        let time = ticks_to_27m(chapter.time);
        if time < 0 {
            return Err(DvdError::Invalid(
                "chapter time must not be negative".to_string(),
            ));
        }
        if let Some(prev) = previous
            && prev >= time
        {
            return Err(DvdError::Invalid(
                "chapter times must be strictly increasing".to_string(),
            ));
        }
        previous = Some(time);
        starts.push(time);
    }

    if starts.first().copied() != Some(0) {
        return Err(DvdError::Invalid(
            "first chapter must start at zero".to_string(),
        ));
    }

    Ok(starts)
}

/// The time (27 MHz) of `frame` at the disc's rate.
/// How many frames of the disc the pictures of `video` are shown for (M6.812: film with pulldown has fewer pictures).
pub(crate) fn frames(video: &VideoStream, standard: VideoStandard) -> u64 {
    let length = video.pictures.iter().fold(0_i64, |length, picture| {
        length.saturating_add(picture.duration)
    });
    let frame = frame_time_27m(1, standard).max(1);
    u64::try_from(length.saturating_add(frame / 2) / frame).unwrap_or(0)
}

fn frame_time_27m(frame: u64, standard: VideoStandard) -> i64 {
    let per_frame: u64 = match standard {
        VideoStandard::Ntsc => 900_900,
        VideoStandard::Pal => 1_080_000,
    };
    i64::try_from(frame.saturating_mul(per_frame)).unwrap_or(i64::MAX)
}

/// The cells of a title: the chapters' starts and, when the manual layer break is in the title and not on a
/// chapter's frame, a cell of its own there that starts no program. Returns the cell starts (27 MHz), the cells that
/// start programs (0-based), and the layer break's cell.
pub(crate) fn with_layer_break(
    chapter_starts: &[i64],
    layer_break: Option<i64>,
    standard: VideoStandard,
) -> Result<(Vec<i64>, Vec<usize>, Option<usize>), DvdError> {
    let mut starts = chapter_starts.to_vec();
    let mut layer_cell = None;
    if let Some(at) = layer_break {
        // A chapter on the same frame is the break's cell already.
        let half_frame = frame_time_27m(1, standard) / 2;
        match starts
            .iter()
            .position(|start| (start - at).abs() <= half_frame)
        {
            Some(index) => layer_cell = Some(index),
            None => {
                let index = starts.partition_point(|start| *start < at);
                starts.insert(index, at);
                layer_cell = Some(index);
            }
        }
    }
    if starts.len() > MAX_CELLS {
        return Err(DvdError::Unsupported("too many chapters".to_string()));
    }
    let programs = (0..starts.len())
        .filter(|index| Some(*index) != layer_cell || chapter_starts.len() + 1 != starts.len())
        .collect();
    Ok((starts, programs, layer_cell))
}

/// The disc's language for audio without its own (`None` when it names none, or not as two letters).
pub(crate) fn audio_language(project: &Project) -> Option<[u8; 2]> {
    project
        .settings
        .audio_language
        .as_deref()
        .and_then(parse_language)
}

/// Leaves off what `audio` plays from `end` on (27 MHz; the stream starts at `start`): the frames that start at or
/// after it, or for LPCM the samples past it (whole 1/600 s frames).
fn end_audio_at(audio: &mut LoadedAudio, start: i64, end: i64) {
    match audio {
        LoadedAudio::Ac3 { stream, .. } => stream.frames.retain(|frame| frame.pts < end),
        LoadedAudio::Dts { stream, .. } => stream.frames.retain(|frame| frame.pts < end),
        LoadedAudio::Mp2 { stream, .. } => stream.frames.retain(|frame| frame.pts < end),
        LoadedAudio::Lpcm {
            stream, samples, ..
        } => {
            let bytes_per_second = u128::from(stream.sample_rate)
                * u128::from(stream.channels)
                * u128::from(stream.bits)
                / 8;
            let ticks = u128::try_from(end.saturating_sub(start).max(0)).unwrap_or(0);
            let keep = usize::try_from(ticks * bytes_per_second / 27_000_000).unwrap_or(usize::MAX);
            let frame = stream.frame_bytes.max(1);
            // Up to the frame the end falls in.
            let keep = keep.div_ceil(frame).saturating_mul(frame);
            stream.data.truncate(keep);
            if let Some(samples) = samples {
                samples.truncate(keep);
            }
        }
    }
}

/// The timeline's audio tracks; one without a language of its own takes `disc_language`. A WAV is read for the
/// LPCM of a disc of `kind`.
fn load_audio(
    timeline: &Timeline,
    first_pts: i64,
    prepared: &[PreparedAudio],
    disc_language: Option<[u8; 2]>,
    project: &Project,
) -> Result<Vec<LoadedAudio>, DvdError> {
    let kind = project.settings.kind;
    let reading = |path: &Path| (kind, input_bytes(project, path));
    if timeline.audio.len() != prepared.len() {
        return Err(DvdError::Invalid(
            "prepared audio track count mismatch".to_string(),
        ));
    }
    if timeline.audio.len() > MAX_AUDIO_TRACKS {
        return Err(DvdError::Unsupported("too many audio tracks".to_string()));
    }

    let mut out = Vec::with_capacity(prepared.len());

    for (track, prepared_audio) in timeline.audio.iter().zip(prepared) {
        let language = parse_language(&track.language).or(disc_language);

        let loaded = match prepared_audio {
            PreparedAudio::Ac3(path) | PreparedAudio::DelayedAc3 { path, .. } => {
                let delay = match prepared_audio {
                    PreparedAudio::DelayedAc3 { delay, .. } => *delay,
                    _ => 0,
                };
                let data = SoundBytes::open(path, reading(path))?;
                let stream = parse_ac3_from(data.bytes(), first_pts + delay)
                    .map_err(|err| DvdError::Invalid(format!("AC-3 parse error: {err}")))?;
                validate_ac3(&stream)?;
                LoadedAudio::Ac3 {
                    stream,
                    data: data.rest(),
                    language,
                }
            }
            PreparedAudio::Dts(path) | PreparedAudio::DelayedDts { path, .. } => {
                let delay = match prepared_audio {
                    PreparedAudio::DelayedDts { delay, .. } => *delay,
                    _ => 0,
                };
                let data = SoundBytes::open(path, reading(path))?;
                let stream = disccraft_psmux::es::parse_dts_from(data.bytes(), first_pts + delay)
                    .map_err(|err| DvdError::Invalid(format!("DTS parse error: {err}")))?;
                validate_dts(&stream)?;
                LoadedAudio::Dts {
                    stream,
                    data: data.rest(),
                    language,
                }
            }
            PreparedAudio::Wav(path) => {
                // A Blu-ray's LPCM is also 192 kHz and more than 6.144 Mbit/s (M6.347).
                let (stream, samples) = load_wav(path, reading(path), true)?
                    .map_err(|err| DvdError::Invalid(format!("WAV parse error: {err}")))?;
                validate_lpcm(&stream)?;
                LoadedAudio::Lpcm {
                    stream,
                    samples,
                    wav: WavFile::of(path, kind),
                    language,
                }
            }
            PreparedAudio::Mp2(path) => {
                let data = read_path(path)?;
                let stream = disccraft_psmux::es::parse_mpa(&data, first_pts)
                    .map_err(|err| DvdError::Invalid(format!("MPEG audio parse error: {err}")))?;
                if stream.sample_rate != 48_000 {
                    return Err(DvdError::Unsupported(format!(
                        "MPEG audio sample rate {} is not 48 kHz",
                        stream.sample_rate
                    )));
                }
                LoadedAudio::Mp2 {
                    stream,
                    data: SoundBytes::Read {
                        len: data.len(),
                        bytes: Some(data),
                        path: path.clone(),
                    },
                    language,
                }
            }
        };

        out.push(loaded);
    }

    Ok(out)
}

/// The LPCM of a WAV file for a disc of `kind`, and for a Blu-ray its samples, which stay in the file (with `its_own`, one
/// that a Blu-ray alone takes too).
fn load_wav(
    path: &Path,
    (kind, room): (DiscKind, u64),
    its_own: bool,
) -> Result<Result<(LpcmStream, Option<WavSamples>), EsError>, DvdError> {
    Ok(match kind {
        DiscKind::Dvd => parse_wav(&read_path(path)?).map(|stream| (stream, None)),
        DiscKind::BluRay => open_wav(open_path(path, room)?, its_own)
            .map(|(stream, samples)| (stream, Some(samples.rest()))),
    })
}

/// A transcoded soundtrack: AC-3 (`.ac3`, as the build makes them) or LPCM from a WAV, in `language`, for a disc of
/// `project`.
pub(crate) fn load_soundtrack(
    path: &Path,
    first_pts: i64,
    language: Option<[u8; 2]>,
    project: &Project,
) -> Result<LoadedAudio, DvdError> {
    let kind = project.settings.kind;
    let reading = (kind, input_bytes(project, path));
    let ac3 = path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("ac3"));
    if ac3 {
        let data = SoundBytes::open(path, reading)?;
        let stream = parse_ac3_from(data.bytes(), first_pts)
            .map_err(|err| DvdError::Invalid(format!("transcoded audio: {err}")))?;
        validate_ac3(&stream)?;
        Ok(LoadedAudio::Ac3 {
            stream,
            data: data.rest(),
            language,
        })
    } else {
        let (stream, samples) = load_wav(path, reading, false)?
            .map_err(|err| DvdError::Invalid(format!("transcoded audio: {err}")))?;
        validate_lpcm(&stream)?;
        Ok(LoadedAudio::Lpcm {
            stream,
            samples,
            wav: WavFile::of(path, kind),
            language,
        })
    }
}

pub(crate) fn parse_language(language: &str) -> Option<[u8; 2]> {
    let bytes = language.as_bytes();
    if bytes.len() != 2 {
        return None;
    }

    let first = *bytes.first()?;
    let second = *bytes.get(1)?;
    if !first.is_ascii_alphabetic() || !second.is_ascii_alphabetic() {
        return None;
    }

    Some([first.to_ascii_lowercase(), second.to_ascii_lowercase()])
}

fn validate_ac3(stream: &Ac3Stream) -> Result<(), DvdError> {
    if stream.sample_rate != 48_000 {
        return Err(DvdError::Unsupported(format!(
            "AC-3 sample rate {} is not 48 kHz",
            stream.sample_rate
        )));
    }

    let channels = channels_u8(stream.channels)?;
    if channels == 0 || channels > 8 {
        return Err(DvdError::Unsupported(
            "AC-3 channel count must be 1..=8".to_string(),
        ));
    }

    Ok(())
}

/// A DTS stream a disc carries as it is ([`disc_problem`](disccraft_psmux::es::dts::disc_problem) of its largest
/// frame).
fn validate_dts(stream: &disccraft_psmux::es::DtsStream) -> Result<(), DvdError> {
    let lengths = stream.frames.iter().map(|frame| frame.len);
    let frame = disccraft_psmux::es::DtsFrame {
        len: lengths.max().unwrap_or(0),
        sample_rate: stream.sample_rate,
        channels: stream.channels,
    };
    disccraft_psmux::es::dts::disc_problem(frame)
        .map_or(Ok(()), |problem| Err(DvdError::Unsupported(problem)))
}

fn validate_lpcm(stream: &LpcmStream) -> Result<(), DvdError> {
    // 192 kHz is a Blu-ray's only (its WAVs are read so).
    if !matches!(stream.sample_rate, 48_000 | 96_000 | 192_000) {
        return Err(DvdError::Unsupported(format!(
            "LPCM sample rate {} is not 48, 96 or 192 kHz",
            stream.sample_rate
        )));
    }
    if stream.bits != 16 && stream.bits != 24 {
        return Err(DvdError::Unsupported(
            "LPCM is 16 or 24 bits a sample".to_string(),
        ));
    }

    let channels = channels_u8(stream.channels)?;
    if channels == 0 || channels > 8 {
        return Err(DvdError::Unsupported(
            "LPCM channel count must be 1..=8".to_string(),
        ));
    }
    if stream.frame_bytes == 0 {
        return Err(DvdError::Invalid("LPCM frame size is zero".to_string()));
    }

    Ok(())
}

/// The palette of a title whose subtitles are all drawn text (and of one without subtitles).
pub(crate) fn text_palette() -> [u32; 16] {
    subtitle_palette(&disccraft_project::SubtitleColorSet::default())
}

#[cfg(test)]
mod subtitle_tests {
    use super::load_subtitles;
    use disccraft_project::{AssetKind, Project, SubtitleCue, SubtitleTrack, Tick, VideoStandard};
    use std::path::Path;

    /// Subtitles edited in the Monitor are built from the project, not the file (which need not exist), and one
    /// added but not typed yet is left off the disc.
    #[test]
    fn edited_subtitles_are_built_from_the_project() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::default();
        let video = project.add_asset(Path::new("movie.mp4"))?;
        let subs = project.add_asset(Path::new("no-such-file.srt"))?;
        let timeline = project.add_timeline(video, None)?;
        let cue = |start: i64, text: &str| SubtitleCue {
            start: Tick(start * 254_016_000_000),
            end: Tick((start + 1) * 254_016_000_000),
            text: text.to_owned(),
            look: disccraft_project::CueLook::default(),
            image: None,
        };
        let asset = project.assets.get_mut(&subs).ok_or("asset")?;
        assert_eq!(asset.kind, AssetKind::Subtitle);
        asset.cues = Some(vec![cue(1, "Hello"), cue(3, " "), cue(5, "World")]);
        let timeline = project.timeline_mut(timeline).ok_or("timeline")?;
        timeline.subtitles.push(SubtitleTrack {
            stream: 0,
            asset: subs,
            language: "en".to_owned(),
            group: 0,
            spans: Vec::new(),
        });
        let timeline = timeline.clone();
        let loaded = load_subtitles(&project, &timeline, 0, i64::MAX, VideoStandard::Ntsc)?;
        let (streams, languages) = (loaded.streams, loaded.languages);
        assert_eq!(streams.first().map(Vec::len), Some(2));
        assert_eq!(languages, vec![Some(*b"en")]);
        // Without edited cues the file is read, and a missing file is an error.
        if let Some(asset) = project.assets.get_mut(&subs) {
            asset.cues = None;
        }
        assert!(load_subtitles(&project, &timeline, 0, i64::MAX, VideoStandard::Ntsc).is_err());
        Ok(())
    }

    /// M6.805: a disc's subtitle stream holds one picture at a time, so a subtitle shown while another is still up
    /// used to take it off the screen (and stopped a Blu-ray build): each stretch has a picture of all it shows.
    #[test]
    fn subtitles_shown_together_share_a_picture() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::default();
        let video = project.add_asset(Path::new("movie.mp4"))?;
        let subs = project.add_asset(Path::new("subs.srt"))?;
        let timeline = project.add_timeline(video, None)?;
        let cue = |start: i64, end: i64, text: &str| SubtitleCue {
            start: Tick(start * 254_016_000_000),
            end: Tick(end * 254_016_000_000),
            text: text.to_owned(),
            look: disccraft_project::CueLook::default(),
            image: None,
        };
        let asset = project.assets.get_mut(&subs).ok_or("asset")?;
        asset.cues = Some(vec![cue(6, 12, "A long line"), cue(8, 9, "inside it")]);
        let timeline = project.timeline_mut(timeline).ok_or("timeline")?;
        timeline.subtitles.push(SubtitleTrack {
            stream: 0,
            asset: subs,
            language: "en".to_owned(),
            group: 0,
            spans: Vec::new(),
        });
        let timeline = timeline.clone();

        // The DVD: the times, and where each unit lies (its first and last line).
        let loaded = load_subtitles(&project, &timeline, 0, i64::MAX, VideoStandard::Ntsc)?;
        let units = loaded.streams.first().ok_or("stream")?;
        let decoded = units
            .iter()
            .map(|unit| {
                let spu = disccraft_spu::decode_spu(&unit.data)?;
                let lines = (spu.params.y, spu.params.y + spu.bitmap.height);
                Ok((unit.pts / 27_000, lines, spu.params.stop_delay))
            })
            .collect::<Result<Vec<_>, disccraft_spu::SpuError>>()?;
        let times: Vec<i64> = decoded.iter().map(|(ms, _, _)| *ms).collect();
        assert_eq!(times, [6000, 8000, 9000]);
        let (alone, both, again) = (decoded[0].1, decoded[1].1, decoded[2].1);
        assert_eq!(alone, again);
        assert!(both.0 < alone.0 && both.1 == alone.1, "{both:?} {alone:?}");
        // The long line does not go off before the next unit shows it again (180000 / 1024 is 175.8 steps).
        assert_eq!(decoded[0].2, Some(176));

        // The Blu-ray: the same pictures, one after the other.
        let tracks = crate::streams::subtitle_tracks_sized(&project, &timeline, 0, (720, 480))?;
        let cues: Vec<_> = tracks
            .iter()
            .flat_map(|track| &track.cues)
            .map(|cue| (cue.start / 27_000_000, cue.end / 27_000_000))
            .collect();
        assert_eq!(cues, [(6, 8), (8, 9), (9, 12)]);
        Ok(())
    }

    /// M6.806: what a subtitle shows past the end of the video is left off the disc, and so is one that starts there.
    #[test]
    fn subtitles_end_with_the_video() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::default();
        let video = project.add_asset(Path::new("movie.mp4"))?;
        let subs = project.add_asset(Path::new("subs.srt"))?;
        let timeline = project.add_timeline(video, None)?;
        let cue = |start: i64, end: i64, text: &str| SubtitleCue {
            start: Tick(start * 254_016_000_000),
            end: Tick(end * 254_016_000_000),
            text: text.to_owned(),
            look: disccraft_project::CueLook::default(),
            image: None,
        };
        let asset = project.assets.get_mut(&subs).ok_or("asset")?;
        asset.cues = Some(vec![
            cue(1, 3, "inside"),
            cue(8, 25, "past the end"),
            cue(10, 12, "at the end"),
            cue(30, 31, "after it"),
        ]);
        let timeline = project.timeline_mut(timeline).ok_or("timeline")?;
        timeline.subtitles.push(SubtitleTrack {
            stream: 0,
            asset: subs,
            language: "en".to_owned(),
            group: 0,
            spans: Vec::new(),
        });
        let timeline = timeline.clone();
        // A title of 10 seconds whose first picture is at 0.3 seconds.
        let (first, end) = (8_100_000, 278_100_000);
        let loaded = load_subtitles(&project, &timeline, first, end, VideoStandard::Ntsc)?;
        let shown = loaded
            .streams
            .iter()
            .flatten()
            .map(|unit| {
                let stop = disccraft_spu::decode_spu(&unit.data)?.params.stop_delay;
                Ok(((unit.pts - first) / 27_000_000, stop))
            })
            .collect::<Result<Vec<_>, disccraft_spu::SpuError>>()?;
        // 2 seconds each, in steps of 1024 / 90000 seconds.
        assert_eq!(shown, [(1, Some(175)), (8, Some(175))]);
        Ok(())
    }

    /// M6.1242: a subtitle track given a copy of its own (an edit on a duplicated timeline) goes on the DVD and the
    /// Blu-ray with the copy's subtitles; the other timeline's track keeps the file's.
    #[test]
    fn a_tracks_own_copy_goes_on_the_disc() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::default();
        let video = project.add_asset(Path::new("movie.mp4"))?;
        let subs = project.add_asset(Path::new("subs.srt"))?;
        let cue = |start: i64, text: &str| SubtitleCue {
            start: Tick(start * 254_016_000_000),
            end: Tick((start + 1) * 254_016_000_000),
            text: text.to_owned(),
            look: disccraft_project::CueLook::default(),
            image: None,
        };
        let three = vec![cue(1, "One"), cue(3, "Two"), cue(5, "Three")];
        project.assets.get_mut(&subs).ok_or("asset")?.cues = Some(three.clone());
        let mut timelines = Vec::new();
        for _ in 0..2 {
            let id = project.add_timeline(video, None)?;
            project
                .timeline_mut(id)
                .ok_or("timeline")?
                .subtitles
                .push(SubtitleTrack {
                    stream: 0,
                    asset: subs,
                    language: "en".to_owned(),
                    group: 0,
                    spans: Vec::new(),
                });
            timelines.push(id);
        }
        let (edited, other) = (timelines[0], timelines[1]);
        let copy = project.own_subtitle_asset((edited, 0), three[..1].to_vec())?;
        let timeline = |id| project.timeline(id).cloned().ok_or("timeline");
        let edited = timeline(edited)?;
        let other = timeline(other)?;
        assert_eq!(edited.subtitles[0].asset, copy);
        assert_eq!(other.subtitles[0].asset, subs);
        let units = |timeline| -> Result<usize, Box<dyn std::error::Error>> {
            let loaded = load_subtitles(&project, timeline, 0, i64::MAX, VideoStandard::Ntsc)?;
            Ok(loaded.streams.first().map_or(0, Vec::len))
        };
        assert_eq!((units(&edited)?, units(&other)?), (1, 3));
        let pictures = |timeline| -> Result<usize, Box<dyn std::error::Error>> {
            let tracks = crate::streams::subtitle_tracks_sized(&project, timeline, 0, (720, 480))?;
            Ok(tracks.iter().map(|track| track.cues.len()).sum())
        };
        assert_eq!((pictures(&edited)?, pictures(&other)?), (1, 3));
        Ok(())
    }

    /// A picture subtitle (an image script's) goes on the disc at its place in the frame, stretched to fill its
    /// area as Encore does (M6.1268), its fill colour in the fill. M6.1303: one whose every colour is nearest its
    /// background shows nothing, on a DVD and on a Blu-ray (Encore imports it and says nothing; it stopped the build).
    #[test]
    fn a_picture_subtitle_is_built_at_its_place() -> Result<(), Box<dyn std::error::Error>> {
        let temp = disccraft_test_support::TempDir::new("dvd-picture-subtitle")?;
        let dir = temp.path();
        // 30 x 10: blue, with a white box at columns 5..=24 and rows 2..=7.
        let picture = dir.join("001.png");
        let mut rgba = Vec::new();
        for y in 0..10 {
            for x in 0..30 {
                let white = (5..=24).contains(&x) && (2..=7).contains(&y);
                rgba.extend_from_slice(if white {
                    &[255, 255, 255, 255]
                } else {
                    &[0, 0, 255, 255]
                });
            }
        }
        {
            let file = std::fs::File::create(&picture)?;
            let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), 30, 10);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.write_header()?.write_image_data(&rgba)?;
        }
        let mut project = Project::default();
        let video = project.add_asset(Path::new("movie.mp4"))?;
        let subs = project.add_asset(&dir.join("script.txt"))?;
        let timeline = project.add_timeline(video, None)?;
        let image = disccraft_project::CueImage {
            path: picture.to_string_lossy().into_owned(),
            // Twice its size.
            area: [100, 400, 160, 420],
            colors: disccraft_project::ImageCueColors {
                background: [0, 0, 255],
                fill: [255, 255, 255],
                outline: [0, 0, 0],
            },
        };
        // The same picture mapped so that its blue and its white are both nearest the background (the blue mapped:
        // M6.1359, else it would take Encore's fourth colour).
        let blank = disccraft_project::CueImage {
            colors: disccraft_project::ImageCueColors {
                background: [0, 0, 255],
                fill: [0, 0, 0],
                outline: [0, 0, 0],
            },
            ..image.clone()
        };
        let second = 254_016_000_000;
        let cue = |start: i64, image: &disccraft_project::CueImage| SubtitleCue {
            start: Tick(start * second),
            end: Tick((start + 1) * second),
            text: String::new(),
            look: disccraft_project::CueLook::default(),
            image: Some(image.clone()),
        };
        let blank_cue = cue(3, &blank);
        let drawn_cue = disccraft_menu::subtitle::Cue {
            start: blank_cue.start,
            end: blank_cue.end,
            text: String::new(),
            look: blank_cue.look,
            image: blank_cue.image.clone(),
        };
        let shown = crate::cue_shown::draw(
            &drawn_cue,
            (&disccraft_project::SubtitleColorSet::default(), 0),
            (1920, 1080),
        )?;
        assert!(shown.is_none(), "nothing drawn for a Blu-ray");
        project.assets.get_mut(&subs).ok_or("asset")?.cues = Some(vec![cue(1, &image), blank_cue]);
        let timeline = project.timeline_mut(timeline).ok_or("timeline")?;
        timeline.subtitles.push(SubtitleTrack {
            stream: 0,
            asset: subs,
            language: "en".to_owned(),
            group: 0,
            spans: Vec::new(),
        });
        let timeline = timeline.clone();
        let loaded = load_subtitles(&project, &timeline, 0, i64::MAX, VideoStandard::Ntsc)?;
        let units = loaded.streams.first().ok_or("no stream")?;
        assert_eq!(units.len(), 1, "the blank picture has no subpicture");
        let unit = units.first().ok_or("no subpicture")?;
        let decoded = disccraft_spu::decode_spu(&unit.data)?;
        assert_eq!((decoded.params.x, decoded.params.y), (110, 404));
        assert_eq!((decoded.bitmap.width, decoded.bitmap.height), (40, 12));
        assert!(decoded.bitmap.pixels.iter().all(|value| *value == 1));
        Ok(())
    }

    /// M6.541: a Blu-ray's PGS subtitles (`.sup`) on a DVD: each picture a subpicture unit at its time, its white
    /// and black in the title's palette (they were refused before).
    #[test]
    fn a_blurays_pgs_subtitles_go_on_a_dvd() -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("disccraft-dvd-pgs-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let (width, height) = (120u16, 30u16);
        let pixels: Vec<u8> = (0..usize::from(width) * usize::from(height))
            .map(|at| {
                let (x, y) = (at % usize::from(width), at / usize::from(width));
                if x < 6 || y < 6 || x >= 114 || y >= 24 {
                    2
                } else {
                    1
                }
            })
            .collect();
        let subtitle = disccraft_pgs::Subtitle {
            forced: false,
            start: 90_000,
            end: 180_000,
            x: 900,
            y: 960,
            width,
            height,
            pixels,
            palette: vec![
                disccraft_pgs::rgba_to_entry(0, [0, 0, 0, 0], 480),
                disccraft_pgs::rgba_to_entry(1, [255, 255, 255, 255], 480),
                disccraft_pgs::rgba_to_entry(2, [0, 0, 0, 255], 480),
            ],
        };
        let sup = dir.join("movie.1.ja.sup");
        std::fs::write(
            &sup,
            disccraft_pgs::to_sup(&disccraft_pgs::encode_subtitles(&[subtitle], 1920, 1080)?),
        )?;
        let mut project = Project::default();
        let video = project.add_asset(Path::new("movie.mkv"))?;
        let subs = project.add_asset(&sup)?;
        let timeline = project.add_timeline(video, None)?;
        let timeline = project.timeline_mut(timeline).ok_or("timeline")?;
        timeline.subtitles.push(SubtitleTrack {
            stream: 0,
            asset: subs,
            language: "ja".to_owned(),
            group: 0,
            spans: Vec::new(),
        });
        let timeline = timeline.clone();
        let loaded = load_subtitles(&project, &timeline, 0, i64::MAX, VideoStandard::Ntsc)?;
        let units = loaded.streams.first().ok_or("no stream")?;
        assert_eq!(units.len(), 1);
        // One second (90 kHz in the file) on the 27 MHz clock.
        assert_eq!(units[0].pts, 27_000_000);
        let decoded = disccraft_spu::decode_spu(&units[0].data)?;
        // M6.1282: where the title's video lies: on this 4:3 title the 16:9 picture is 368 lines from line 56, so 900 ×
        // 0.375 and 56 + 960 × 368 / 1080 (960 × 4/9 = 426 before, over the whole frame).
        assert_eq!((decoded.params.x, decoded.params.y), (337, 383));
        // On a 16:9 title in the middle 704 pixels: 8 + 900 × 704 / 1920 = 338 and 960 × 4/9, and 2.2 % narrower.
        let mut wide = timeline.clone();
        wide.widescreen = Some(true);
        let on_wide = load_subtitles(&project, &wide, 0, i64::MAX, VideoStandard::Ntsc)?;
        let units_wide = on_wide.streams.first().ok_or("no stream")?;
        let decoded_wide = disccraft_spu::decode_spu(&units_wide.first().ok_or("no unit")?.data)?;
        assert!((337..=338).contains(&decoded_wide.params.x));
        assert_eq!(decoded_wide.params.y, 426);
        assert!(decoded_wide.bitmap.width < decoded.bitmap.width);
        let entry = |value: u8| {
            loaded.palette[usize::from(decoded.params.colors[usize::from(value)])] >> 16 & 0xFF
        };
        let middle = decoded.bitmap.pixels[usize::from(decoded.bitmap.height / 2)
            * usize::from(decoded.bitmap.width)
            + usize::from(decoded.bitmap.width / 2)];
        let corner = decoded.bitmap.pixels[0];
        // White (Y 235) in the middle, black (Y 16) at the edge.
        assert!(entry(middle) >= 230, "{:06x?}", loaded.palette);
        assert!(entry(corner) <= 20, "{:06x?}", loaded.palette);
        assert_eq!(loaded.languages, vec![Some(*b"ja")]);
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// M6.1522: the colours of an SRT file (`<font color>`, as the teletext of a recording is taken out in since M6.1522:
    /// a colour for each stretch of letters, the spaces between them outside the tags) change nothing of the disc: its
    /// subtitles, on a DVD and on a Blu-ray, are those of the same file without them, every one in the track's colour
    /// group. (The colours of a file that has more than one choosing the subtitles' groups was taken out again: a project
    /// of an earlier version would have built another disc.)
    #[test]
    fn an_srts_colours_leave_the_disc_as_it_was() -> Result<(), Box<dyn std::error::Error>> {
        let temp = disccraft_test_support::TempDir::new("dvd-srt-colours")?;
        let cues = [
            "<font color=\"#ffff00\">Who is it?</font>",
            "It's me, <font color=\"#00ffff\">Anna</font>",
            "<font color=\"#00ff00\">AB</font> <font color=\"#ff0000\">c</font> white <font color=\"#000000\">dark</font>",
            "<font color=\"#ffff00\">Gr\u{fc}\u{df}e aus K\u{f6}ln,</font>\n<font color=\"#ffff00\">\u{dc}ber den Caf\u{e9}</font>",
            "<font color=\"#00ffff\">Over here</font>",
            "<font color=yellow>- Who?</font>\n- Me",
            "Plain",
        ];
        let without_colours = |text: &str| {
            let mut plain = String::new();
            let mut rest = text;
            // (The first tag that opens or closes a colour, and what is before it.)
            while let Some(at) = rest
                .find("<font")
                .into_iter()
                .chain(rest.find("</font"))
                .min()
            {
                plain.push_str(rest.get(..at).unwrap_or_default());
                rest = rest
                    .get(at..)
                    .and_then(|tag| tag.split_once('>'))
                    .map_or("", |(_, after)| after);
            }
            plain.push_str(rest);
            plain
        };
        let file = |texts: &mut dyn Iterator<Item = String>| {
            texts
                .enumerate()
                .map(|(index, text)| {
                    let second = index * 3 + 1;
                    format!(
                        "{}\n00:00:{second:02},000 --> 00:00:{:02},500\n{text}\n\n",
                        index + 1,
                        second + 1
                    )
                })
                .collect::<String>()
        };
        let coloured = temp.path().join("coloured.srt");
        std::fs::write(
            &coloured,
            file(&mut cues.iter().map(|text| (*text).to_owned())),
        )?;
        let plain = temp.path().join("plain.srt");
        std::fs::write(
            &plain,
            file(&mut cues.iter().map(|text| without_colours(text))),
        )?;
        assert!(!std::fs::read_to_string(&plain)?.contains("font"));
        let built = |path: &Path| -> Result<_, Box<dyn std::error::Error>> {
            let mut project = Project::default();
            let video = project.add_asset(Path::new("movie.mp4"))?;
            let subs = project.add_asset(path)?;
            let timeline = project.add_timeline(video, None)?;
            let timeline = project.timeline_mut(timeline).ok_or("timeline")?;
            timeline.subtitles.push(SubtitleTrack {
                stream: 0,
                asset: subs,
                language: "en".to_owned(),
                group: 1,
                spans: Vec::new(),
            });
            let timeline = timeline.clone();
            let track = timeline.subtitles.first().ok_or("track")?;
            let asset = project.assets.get(&subs).ok_or("asset")?;
            let read = disccraft_menu::subtitle_file::track_cues(track, asset, &project.settings)?;
            let read: Vec<_> = read
                .into_iter()
                .map(|(number, cue)| (number, cue.start, cue.end, cue.text, cue.look))
                .collect();
            let dvd = load_subtitles(&project, &timeline, 0, i64::MAX, VideoStandard::Ntsc)?;
            let bluray =
                crate::streams::subtitle_tracks_sized(&project, &timeline, 0, (1920, 1080))?;
            Ok((read, dvd, bluray))
        };
        let (read, dvd, bluray) = built(&coloured)?;
        let (plain_read, plain_dvd, plain_bluray) = built(&plain)?;
        // The disc's subtitles (the DVD's units and palette, the Blu-ray's pictures and their colours).
        assert!(dvd == plain_dvd, "the DVD's subtitles");
        assert_eq!(dvd.streams.first().map(Vec::len), Some(cues.len()));
        assert!(bluray == plain_bluray, "the Blu-ray's subtitles");
        assert_eq!(
            bluray.first().map(|track| track.cues.len()),
            Some(cues.len())
        );
        // What the Monitor and the preview draw: the same subtitles, in the track's group, without the tags.
        assert_eq!(read, plain_read);
        assert!(
            read.iter().all(|(.., look)| look.group.is_none()),
            "{read:?}"
        );
        assert_eq!(
            read.first().map(|(_, _, _, text, _)| text.as_str()),
            Some("Who is it?")
        );
        Ok(())
    }
}

#[cfg(test)]
mod audio_end_tests {
    use super::{LoadedAudio, SoundBytes, end_audio_at, load_wav};
    use disccraft_project::DiscKind;
    use disccraft_psmux::es::{Ac3Frame, Ac3Stream, LpcmStream};
    use disccraft_psmux::mux::VideoBytes as _;

    /// Sound that goes on past the video is left off: AC-3 by frames, LPCM by its 1/600 s frames.
    #[test]
    fn sound_ends_with_the_video() {
        let frame = |index: i64| Ac3Frame {
            offset: 0,
            len: 768,
            pts: 1000 + index * 864_000,
        };
        let mut ac3 = LoadedAudio::Ac3 {
            stream: Ac3Stream {
                sample_rate: 48_000,
                bit_rate_kbps: 192,
                channels: 2,
                lfe: false,
                acmod: 2,
                frames: (0..10).map(frame).collect(),
            },
            data: SoundBytes::Read {
                bytes: Some(Vec::new()),
                path: std::path::PathBuf::new(),
                len: 0,
            },
            language: None,
        };
        // The video ends in the middle of the fourth frame: that frame stays, the rest go.
        end_audio_at(&mut ac3, 1000, 1000 + 3 * 864_000 + 5);
        let LoadedAudio::Ac3 { stream, .. } = &ac3 else {
            panic!("not AC-3");
        };
        assert_eq!(stream.frames.len(), 4);

        // One second of 48 kHz 16-bit stereo; the video is half a second.
        let mut lpcm = LoadedAudio::Lpcm {
            stream: LpcmStream {
                sample_rate: 48_000,
                channels: 2,
                bits: 16,
                data: vec![0; 192_000],
                frame_bytes: 320,
                channel_mask: 0,
            },
            samples: None,
            wav: None,
            language: None,
        };
        end_audio_at(&mut lpcm, 0, 13_500_000);
        let LoadedAudio::Lpcm { stream, .. } = &lpcm else {
            panic!("not LPCM");
        };
        assert_eq!(stream.data.len(), 96_000);
        // Sound shorter than the video is left as it is.
        end_audio_at(&mut lpcm, 0, 270_000_000);
        let LoadedAudio::Lpcm { stream, .. } = &lpcm else {
            panic!("not LPCM");
        };
        assert_eq!(stream.data.len(), 96_000);
    }

    /// M6.1051: a Blu-ray's LPCM stays in its file, and ends where a DVD's, which is in memory, does.
    #[test]
    fn the_sound_of_a_blu_ray_stays_in_its_file() -> Result<(), Box<dyn std::error::Error>> {
        let dir = disccraft_test_support::TempDir::new("sound-in-file")?;
        let path = dir.path().join("sound.wav");
        let samples: Vec<u8> = (0..192_000_u32).map(|byte| (byte % 251) as u8).collect();
        let mut wav = b"RIFF\x24\xEE\x02\0WAVEfmt \x10\0\0\0\x01\0\x02\0\x80\xBB\0\0\0\xEE\x02\0\x04\0\x10\0data\0\xEE\x02\0".to_vec();
        wav.extend_from_slice(&samples);
        std::fs::write(&path, &wav)?;

        let load = |kind| {
            let (stream, samples) = load_wav(&path, (kind, super::MAX_INPUT_BYTES), true)??;
            let mut audio = LoadedAudio::Lpcm {
                stream,
                samples,
                wav: super::WavFile::of(&path, kind),
                language: None,
            };
            end_audio_at(&mut audio, 0, 13_500_000);
            Ok::<_, Box<dyn std::error::Error>>(audio)
        };
        let LoadedAudio::Lpcm {
            stream: dvd,
            samples: None,
            ..
        } = load(DiscKind::Dvd)?
        else {
            panic!("a DVD's is in memory");
        };
        let LoadedAudio::Lpcm {
            stream,
            samples: Some(samples),
            ..
        } = load(DiscKind::BluRay)?
        else {
            panic!("a Blu-ray's is in its file");
        };
        assert_eq!((dvd.data.len(), stream.data.len()), (96_000, 0));
        assert_eq!(samples.len(), 96_000);
        assert!(samples.bytes(0..96_000)? == dvd.data);
        Ok(())
    }

    /// M6.1214: a DVD's sound is let go of while its title waits for the disc image its VOBs are written into, and read
    /// again then as it was (LPCM ended with the video); a file that changed meanwhile is an error.
    #[test]
    fn a_dvds_sound_is_let_go_of_and_read_again() -> Result<(), Box<dyn std::error::Error>> {
        let dir = disccraft_test_support::TempDir::new("sound-let-go")?;
        let path = dir.path().join("sound.wav");
        let samples: Vec<u8> = (0..192_000_u32).map(|byte| (byte % 251) as u8).collect();
        let mut wav = b"RIFF\x24\xEE\x02\0WAVEfmt \x10\0\0\0\x01\0\x02\0\x80\xBB\0\0\0\xEE\x02\0\x04\0\x10\0data\0\xEE\x02\0".to_vec();
        wav.extend_from_slice(&samples);
        std::fs::write(&path, &wav)?;
        let (stream, samples) = load_wav(&path, (DiscKind::Dvd, super::MAX_INPUT_BYTES), true)??;
        let mut lpcm = LoadedAudio::Lpcm {
            stream,
            samples,
            wav: super::WavFile::of(&path, DiscKind::Dvd),
            language: None,
        };
        end_audio_at(&mut lpcm, 0, 13_500_000);
        let data = |audio: &LoadedAudio| match audio {
            LoadedAudio::Lpcm { stream, .. } => stream.data.clone(),
            LoadedAudio::Ac3 { data, .. } => data.in_memory().to_vec(),
            _ => Vec::new(),
        };
        let kept = data(&lpcm);
        assert_eq!(kept.len(), 96_000);
        lpcm.let_go();
        assert!(data(&lpcm).is_empty());
        lpcm.wake()?;
        assert!(data(&lpcm) == kept);

        let ac3_path = dir.path().join("sound.ac3");
        std::fs::write(&ac3_path, [1_u8, 2, 3, 4])?;
        let mut ac3 = LoadedAudio::Ac3 {
            stream: Ac3Stream {
                sample_rate: 48_000,
                bit_rate_kbps: 192,
                channels: 2,
                lfe: false,
                acmod: 2,
                frames: Vec::new(),
            },
            data: SoundBytes::read(&ac3_path)?,
            language: None,
        };
        ac3.let_go();
        assert!(data(&ac3).is_empty());
        ac3.wake()?;
        assert_eq!(data(&ac3), [1, 2, 3, 4]);
        ac3.let_go();
        std::fs::write(&ac3_path, [1_u8, 2, 3])?;
        let changed = ac3.wake().err().ok_or("a changed file read")?;
        assert!(changed.to_string().contains("changed"), "{changed}");
        Ok(())
    }
}

#[cfg(test)]
mod layer_break_tests {
    use super::{START_DTS, at_chapters_gop, gop_times, with_layer_break};
    use disccraft_mpeg2venc::encoder::{Encoder, EncoderConfig, Format};
    use disccraft_project::VideoStandard;

    /// M6.867: in video that goes on the disc as it is, a layer break whose GOP a chapter has already is put on that
    /// chapter; two cells cannot start at one GOP, and the build stopped there.
    #[test]
    fn the_layer_break_takes_the_chapter_of_its_gop() -> Result<(), Box<dyn std::error::Error>> {
        let mut encoder = Encoder::new(EncoderConfig {
            standard: disccraft_mpeg2venc::Standard::Ntsc,
            gop_size: 15,
            bitrate: 2_000_000,
            max_bitrate: 8_000_000,
            wide: false,
            format: Format::Sd,
            pulldown: false,
        })?;
        let mut stream = Vec::new();
        for _ in 0..60 {
            stream.extend(encoder.encode_frame(&disccraft_mpeg2venc::Frame420 {
                width: 720,
                height: 480,
                y: vec![120; 720 * 480],
                cb: vec![128; 360 * 240],
                cr: vec![128; 360 * 240],
            })?);
        }
        stream.extend(encoder.finish());
        let video = disccraft_psmux::es::parse_video(&stream, START_DTS)?;
        let first = video.pictures.iter().map(|picture| picture.pts).min();
        let first = first.ok_or("no picture")?;
        let frame = |frame: i64| frame * 900_900;
        let chapters = [0, frame(13)];
        // The GOPs start at 0, 15, 30 and 45.
        let gops = gop_times(&video, first);
        let placed = |at: i64| at_chapters_gop(&gops, &chapters, frame(at)) / 900_900;
        assert_eq!([placed(2), placed(16), placed(22)], [0, 13, 13]);
        assert_eq!([placed(23), placed(30), placed(50)], [23, 30, 50]);
        Ok(())
    }

    /// The layer break between chapters gets a cell of its own that starts no program; on a chapter's frame it is
    /// that chapter's cell; without one every cell is a program.
    #[test]
    fn the_layer_break_cell_and_the_programs() -> Result<(), Box<dyn std::error::Error>> {
        let ntsc = VideoStandard::Ntsc;
        let chapters = [0, 37 * 900_900, 50 * 900_900];
        let (starts, programs, cell) = with_layer_break(&chapters, Some(40 * 900_900), ntsc)?;
        assert_eq!(starts, vec![0, 37 * 900_900, 40 * 900_900, 50 * 900_900]);
        assert_eq!(programs, vec![0, 1, 3]);
        assert_eq!(cell, Some(2));
        let (starts, programs, cell) = with_layer_break(&chapters, Some(37 * 900_900 + 10), ntsc)?;
        assert_eq!(starts, chapters.to_vec());
        assert_eq!(programs, vec![0, 1, 2]);
        assert_eq!(cell, Some(1));
        let (starts, programs, cell) = with_layer_break(&chapters, None, ntsc)?;
        assert_eq!((starts.len(), programs, cell), (3, vec![0, 1, 2], None));
        Ok(())
    }
}

#[cfg(test)]
mod color_tests {
    use super::{spu_look, subtitle_palette};
    use disccraft_project::{SubtitleColor, SubtitleColorSet};

    /// The default colour set is Encore's (group 1: pale yellow letters, near-black stroke, both opaque); the groups
    /// take the colour numbers 1 to 6 in turn, and an opacity becomes a contrast of 0 to 15.
    #[test]
    fn a_colour_set_becomes_the_titles_colour_table() {
        let mut set = SubtitleColorSet::default();
        let palette = subtitle_palette(&set);
        let entry = |rgb| Some(disccraft_menu::ycrcb_entry(rgb));
        assert_eq!(palette.first().copied(), Some(0x0010_8080));
        assert_eq!(palette.get(1).copied(), entry([234, 234, 176]));
        assert_eq!(palette.get(2).copied(), entry([16, 16, 16]));
        // The anti-alias colour is halfway between the two, as in Encore's default set.
        assert_eq!(palette.get(3).copied(), entry([125, 125, 96]));
        assert_eq!(palette.get(7).copied(), entry([196, 196, 233]));
        assert_eq!(spu_look(&set, 0), ([0, 1, 2, 3], [0, 15, 15, 15]));
        assert_eq!(spu_look(&set, 2), ([0, 7, 8, 9], [0, 15, 15, 15]));

        if let Some(group) = set.groups.get_mut(1) {
            group.fill = SubtitleColor {
                rgb: [255, 0, 0],
                opacity: 47,
            };
            group.stroke.opacity = 0;
            group.antialias = Some(SubtitleColor {
                rgb: [0, 0, 255],
                opacity: 100,
            });
        }
        let palette = subtitle_palette(&set);
        assert_eq!(palette.get(4).copied(), entry([255, 0, 0]));
        assert_eq!(palette.get(6).copied(), entry([0, 0, 255]));
        assert_eq!(spu_look(&set, 1), ([0, 4, 5, 6], [0, 7, 0, 15]));
    }
}

#[cfg(test)]
mod room_tests {
    use super::{MAX_INPUT_BYTES, input_bytes};
    use disccraft_project::{Capacity, Project};
    use std::path::Path;

    /// M6.1701: a file a build of a project wrote in its cache may be as large as twice the disc, of no larger a disc than
    /// BDXL's 128 GB (whatever capacity a project says), and no smaller than 8 GiB; a file of the project's own 8 GiB, also
    /// one named as the cache's are.
    #[test]
    fn a_file_the_build_wrote_may_be_twice_the_disc() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::default();
        let theirs = std::path::absolute(Path::new("cache").join("0123456789abcdef.joined.m2v"))?;
        let _ = project.add_asset(&theirs)?;
        let built = std::path::absolute(Path::new("cache").join("fedcba9876543210.joined.m2v"))?;
        for (capacity, bytes) in [
            (Capacity::Dvd5, 9_400_000_000),
            (Capacity::Dvd9, 17_080_000_000),
            (Capacity::Bd25, 50_050_629_632),
            (Capacity::Bd50, 100_101_259_264),
            (Capacity::Bd100, 200_206_712_832),
            (Capacity::Bd128, 256_003_538_944),
            (Capacity::Custom { bytes: u64::MAX }, 256_003_538_944),
            (Capacity::Custom { bytes: 1_000_000 }, MAX_INPUT_BYTES),
        ] {
            project.settings.capacity = capacity;
            assert_eq!(input_bytes(&project, &built), bytes, "{capacity:?}");
            assert_eq!(
                input_bytes(&project, &theirs),
                MAX_INPUT_BYTES,
                "{capacity:?}"
            );
        }
        Ok(())
    }
}
