//! M6.1335: timelines of sound only (Encore's timeline of a sound file, File ▸ Import ▸ Timeline…, or an empty timeline
//! given an audio track): they play black for as long as their longest audio track. A build makes that black as an
//! MPEG-2 video of the disc's standard in its cache, with a GOP at each chapter, and builds a copy of the project in
//! which it is the timeline's video; the project itself keeps no video on the timeline.
//!
//! M6.1344: and timelines whose sound goes on past their video: as in Encore CS6, the title lasts to the end of its
//! longest audio track, black after the video (docs/encore-behavior.md 9.84). A DVD's (and an SD Blu-ray's MPEG-2) black is
//! made the same way and put behind the last clip in the copy; a Blu-ray title the Blu-ray build encodes gets it there, in
//! the title's own format. M6.1348: behind a DVD's clip that goes on the disc as it is at a width other than 720, or as
//! MPEG-1, the black is made in that clip's shape ([`super::black_like`]), so every title plays its sound to the end.
//! And as Encore CS6 does (docs/encore-behavior.md 9.80 and 9.92), the title goes on past its video and its sound for
//! its subtitles that do, and for a chapter that an edit left past them, to 12 frames after it ([`title_end_frame`]).

use crate::DvdError;
use disccraft_project::{ClipTrim, Project, Timeline, VideoStandard};
use std::borrow::Cow;
use std::fs;
use std::path::Path;

/// How long sound-only `timeline` plays, in seconds: up to the end of its longest audio track (M6.1619: and the black its
/// clips keep after their sound, [`super::track_kept_end`]). `None` when the length of none of its tracks can be read, or
/// it has none.
#[must_use]
pub fn sound_only_seconds(project: &Project, timeline: &Timeline) -> Option<f64> {
    timeline
        .audio
        .iter()
        .filter_map(|track| super::track_kept_end(project, track))
        .filter(|end| end.is_finite() && *end > 0.0)
        .fold(None, |longest: Option<f64>, end| {
            Some(longest.map_or(end, |longest| longest.max(end)))
        })
}

/// The frames of black that sound of `seconds` plays over on a disc of `standard`: the whole frames of the sound, as
/// Encore CS6's DVD makes the title's cell (10.02 s of sound: 300 frames of NTSC, 10.5 s: 314; docs/encore-behavior.md
/// 9.84); at least one.
#[must_use]
pub fn sound_only_frames(seconds: f64, standard: VideoStandard) -> u32 {
    let per_second = match standard {
        VideoStandard::Ntsc => 30_000.0 / 1_001.0,
        VideoStandard::Pal => 25.0,
    };
    // (A thousandth of a frame short is the sound's rounding, not a frame less.)
    let frames = (seconds * per_second + 0.001).floor();
    if frames.is_finite() && frames >= 1.0 {
        // (Clamped: a frame count above u32 is no length a disc has.)
        frames.min(f64::from(u32::MAX)) as u32
    } else {
        1
    }
}

/// M6.1344: the frame of `timeline` its longest audio track ends at: the sound's whole frames ([`sound_only_frames`]), as
/// Encore CS6 makes the title last (docs/encore-behavior.md 9.84). `None` when it has no audio track, or the length of
/// none of them can be read.
#[must_use]
pub fn sound_end_frame(project: &Project, timeline: &Timeline) -> Option<u32> {
    let seconds = sound_only_seconds(project, timeline)?;
    Some(sound_only_frames(seconds, project.settings.standard))
}

/// M6.1348: how many frames of black a chapter past the end of the rest of a title gets: Encore CS6's DVD gave a chapter
/// left 1;29 past the end of the sound a cell of 12 frames, the title going on in black (docs/encore-behavior.md 9.92).
pub const CHAPTER_TAIL_FRAMES: u32 = 12;

/// M6.1348: the frame the subtitles of `timeline` end at, the last of them on the timeline: a subtitle past the end of
/// the video makes Encore CS6's title go on in black as long as it is shown (docs/encore-behavior.md 9.80; a frame it
/// shows a part of counts). M6.1354: a VobSub's or a PGS file's pictures too, from their times in the file
/// ([`crate::picture_subtitles_end`]). `None` without a subtitle (or when none can be read).
#[must_use]
pub fn subtitle_end_frame(project: &Project, timeline: &Timeline) -> Option<u32> {
    let rate = project.settings.frame_rate();
    timeline
        .subtitles
        .iter()
        .filter_map(|track| {
            let asset = project.assets.get(&track.asset)?;
            let path = Path::new(&asset.path);
            // M6.1354: a disc's own pictures (a VobSub, a `.sup`) from their times in the file.
            if crate::source::subtitle_file(path) != crate::source::SubtitleFile::Text {
                return crate::picture_subtitles_end(path, track);
            }
            let cues =
                disccraft_menu::subtitle_file::track_cues(track, asset, &project.settings).ok()?;
            cues.iter().map(|(_, cue)| cue.end).max()
        })
        .filter_map(|end| {
            let frames = rate.frame_at(end);
            // (A part of a frame is shown in it.)
            let frames = if rate.tick_of(frames) < end {
                frames.saturating_add(1)
            } else {
                frames
            };
            u32::try_from(frames).ok().filter(|frames| *frames > 0)
        })
        .max()
}

/// M6.1348: the frame what `timeline` plays besides its video ends at: its sound ([`sound_end_frame`]) and its subtitles
/// ([`subtitle_end_frame`]), the later of the two. `None` when it has neither (or their lengths cannot be read).
#[must_use]
pub fn content_end_frame(project: &Project, timeline: &Timeline) -> Option<u32> {
    let sound = if timeline.audio.is_empty() {
        None
    } else {
        sound_end_frame(project, timeline)
    };
    sound
        .into_iter()
        .chain(subtitle_end_frame(project, timeline))
        .max()
}

/// M6.1348: the frame the title of `timeline`, whose video plays `video` frames, ends at on the disc: the end of its
/// video, its sound and its subtitles ([`content_end_frame`]); a chapter at or past that (one an edit of the sound or the
/// subtitles left there: none can be put there) goes on [`CHAPTER_TAIL_FRAMES`] after it, as in Encore CS6
/// (docs/encore-behavior.md 9.92). M6.1605: the video ends after the black the timeline keeps after its last clip
/// ([`Timeline::end_gap`]), on a timeline of sound alone too (`video` 0).
#[must_use]
pub fn title_end_frame(project: &Project, timeline: &Timeline, video: u32) -> u32 {
    let rate = project.settings.frame_rate();
    let video = video.saturating_add(timeline.end_gap);
    let base = content_end_frame(project, timeline).map_or(video, |content| content.max(video));
    timeline
        .chapters
        .iter()
        .skip(1)
        .filter_map(|chapter| u32::try_from(rate.frame_at(rate.snap_nearest(chapter.time))).ok())
        .filter(|frame| *frame >= base)
        .map(|frame| frame.saturating_add(CHAPTER_TAIL_FRAMES))
        .fold(base, u32::max)
}

/// How many frames of the disc the video track of `timeline` plays: its clips as trimmed and the gaps in front of them.
/// `None` when a clip's length cannot be read.
pub(crate) fn video_end_frame(project: &Project, timeline: &Timeline) -> Option<i64> {
    let mut length = 0_i64;
    for (index, video) in timeline.videos().into_iter().enumerate() {
        let clip = super::clip_length(project, video, timeline.video_trim(index))?;
        length = length
            .saturating_add(i64::from(timeline.video_gap(index)))
            .saturating_add(clip);
    }
    Some(length)
}

/// M6.1344: the black that follows the video of `timeline` to the end of its sound, as Encore CS6's DVD plays it
/// (docs/encore-behavior.md 9.84): the frame its video ends at and the one its title ends at, when the sound's whole
/// frames go on past the video (sound less than a frame longer, such as the end of a Dolby Digital frame, adds none).
/// M6.1348: or its subtitles, or a chapter left past them ([`title_end_frame`]); M6.1605: or the black it keeps after its
/// last clip ([`Timeline::end_gap`]). `None` for a timeline without video (one
/// of sound only is all black: [`with_black_for_sound`]) or with nothing past it, or whose length cannot be read.
#[must_use]
pub fn black_after_video(project: &Project, timeline: &Timeline) -> Option<(u32, u32)> {
    if timeline.is_empty() {
        return None;
    }
    let video = u32::try_from(video_end_frame(project, timeline)?).ok()?;
    let end = title_end_frame(project, timeline, video);
    (end > video).then_some((video, end))
}

/// M6.1363: refuses a title of `timeline` that would last `end` frames, more than ten hours, with what makes it so long (a
/// subtitle or a chapter with a time that is wrong can ask for a hundred hours of black).
///
/// # Errors
///
/// When it would.
pub fn check_title_length(
    project: &Project,
    timeline: &Timeline,
    end: u32,
) -> Result<(), DvdError> {
    super::Long::Title.check(timeline, end, project.settings.standard)
}

/// `project` as a build makes it (M6.1344): each timeline of a DVD (or of an SD Blu-ray's MPEG-2) whose sound goes on
/// past its video with a black video after its last clip, as long as the sound goes on in whole frames (M6.1348: or its
/// subtitles, or a chapter left past them: [`black_after_video`]), with a GOP at each chapter in it (`cache_dir` keeps it, made once for each length, standard, shape and set of chapters). M6.1348: after a
/// clip that goes on the disc as it is at a width other than 720, or as MPEG-1, the black is of that clip's shape. A title
/// the Blu-ray build encodes is left as it is: the build makes its black itself. The project as it is when none has any.
///
/// # Errors
///
/// When a black video is too long or cannot be written to the cache, or the stream of the clip it is shaped as cannot be
/// read.
pub fn with_black_after_video<'a>(
    project: &'a Project,
    cache_dir: &Path,
) -> Result<Cow<'a, Project>, DvdError> {
    let mut made: Option<Project> = None;
    let standard = project.settings.standard;
    let rate = project.settings.frame_rate();
    for timeline in project.timelines.values() {
        if crate::encodes_title(project, timeline) {
            continue;
        }
        let Some((video, end)) = black_after_video(project, timeline) else {
            continue;
        };
        let mut chapters: Vec<u32> = timeline
            .chapters
            .iter()
            .filter_map(|chapter| {
                u32::try_from(rate.frame_at(rate.snap_nearest(chapter.time))).ok()
            })
            .filter(|frame| *frame > video && *frame < end)
            .map(|frame| frame - video)
            .collect();
        chapters.sort_unstable();
        chapters.dedup();
        let length = (end - video, chapters.as_slice());
        check_title_length(project, timeline, end)?;
        let path = match last_passed_through(project, timeline) {
            // M6.1348: in the shape of a clip that goes on as it is at another width, or as MPEG-1.
            Some(source) if super::joined_shape(project, &source) != (720, false) => {
                let es = super::passthrough_video(&source, standard, cache_dir)?;
                super::black_like::black_file_like(cache_dir, length, standard, &es)?
            }
            _ => black_file(
                cache_dir,
                length,
                standard,
                timeline.wide(&project.settings),
            )?,
        };
        let out = made.get_or_insert_with(|| project.clone());
        let asset = out
            .add_asset(&path)
            .map_err(|error| DvdError::Invalid(error.to_string()))?;
        if let Some(found) = out.timeline_mut(timeline.id) {
            let clip = found.videos().len();
            found.more_video.push(asset);
            // (The whole black, right behind the clip before it.)
            if let Some(trim) = found.video_trims.get_mut(clip) {
                *trim = ClipTrim::default();
            }
            if let Some(gap) = found.video_gaps.get_mut(clip) {
                *gap = 0;
            }
            // M6.1613: the black kept after the last clip is in this black now. (The copy kept it after the black as well,
            // and what reads the copy took the title for that much longer: the build's budget, and a second making of
            // the copy, which put as much black again behind this one.)
            found.end_gap = 0;
        }
    }
    Ok(made.map_or(Cow::Borrowed(project), Cow::Owned))
}

/// The file of the last clip of `timeline` when it goes on the disc as it is.
fn last_passed_through(project: &Project, timeline: &Timeline) -> Option<std::path::PathBuf> {
    let last = timeline.videos().last().copied()?;
    let path = super::asset_path(project, last).ok()?;
    super::passes_through(project, &path).then(|| path.to_path_buf())
}

/// `project` as a build makes it: each sound-only timeline with a black video of its length (M6.1348: to the end of its
/// subtitles, or after a chapter left past them, when they go on past its sound: [`title_end_frame`]; `cache_dir` keeps
/// the videos, made once for each length, standard, shape and set of chapters). The project as it is when it has none.
///
/// # Errors
///
/// When a black video is too long or cannot be written to the cache.
pub fn with_black_for_sound<'a>(
    project: &'a Project,
    cache_dir: &Path,
) -> Result<Cow<'a, Project>, DvdError> {
    if !project.timelines.values().any(Timeline::is_sound_only) {
        return Ok(Cow::Borrowed(project));
    }
    let mut made = project.clone();
    let standard = project.settings.standard;
    let rate = project.settings.frame_rate();
    for timeline in project
        .timelines
        .values()
        .filter(|found| found.is_sound_only())
    {
        if sound_only_seconds(project, timeline).is_none() {
            continue;
        }
        let frames = title_end_frame(project, timeline, 0).max(1);
        check_title_length(project, timeline, frames)?;
        let mut chapters: Vec<u32> = timeline
            .chapters
            .iter()
            .filter_map(|chapter| u32::try_from(rate.frame_at(chapter.time)).ok())
            .filter(|frame| *frame > 0 && *frame < frames)
            .collect();
        chapters.sort_unstable();
        chapters.dedup();
        let wide = timeline.wide(&project.settings);
        let path = black_file(cache_dir, (frames, &chapters), standard, wide)?;
        let asset = made
            .add_asset(&path)
            .map_err(|error| DvdError::Invalid(error.to_string()))?;
        // M6.1414: its title is in the disc's format, whatever the black is.
        if let Some(black) = made.assets.get_mut(&asset) {
            black.bluray_video = Some(project.settings.bd_video);
        }
        if let Some(found) = made.timeline_mut(timeline.id) {
            found.video = asset;
            // M6.1613: the black it keeps after its sound ([`Timeline::end_gap`], M6.1605) is in this black now. (The copy
            // kept it after the black as well: the title of a DVD and a Blu-ray Disc was that much longer, black.)
            found.end_gap = 0;
        }
    }
    Ok(Cow::Owned(made))
}

/// M6.1614: whether `path` is a black video that a build's [`super::as_built`] made in its cache: the one a timeline of sound
/// alone plays ([`with_black_for_sound`]), or the black after a DVD's video ([`with_black_after_video`]), as [`black_file`]
/// and the black in a clip's shape name them. An HD Blu-ray's title makes such black as it makes a gap's, and Keep Source
/// Video has nothing of the project's to copy in it.
#[must_use]
pub fn is_built_black(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_suffix(".black.m2v"))
        .is_some_and(|seed| seed.len() == 16 && seed.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

/// The black video of `frames` frames with a GOP at each of `chapters`, in `cache_dir`: made when it is not there yet.
fn black_file(
    cache_dir: &Path,
    (frames, chapters): (u32, &[u32]),
    standard: VideoStandard,
    wide: bool,
) -> Result<std::path::PathBuf, DvdError> {
    let mut seed = super::fnv1a64(b"sound-only-black", super::FNV_OFFSET);
    seed = super::fnv1a64(super::CACHE_VERSION.as_bytes(), seed);
    seed = super::fnv1a64(super::standard_tag(standard).as_bytes(), seed);
    seed = super::fnv1a64(if wide { b"wide" } else { b"full" }, seed);
    seed = super::fnv1a64(&frames.to_le_bytes(), seed);
    for chapter in chapters {
        seed = super::fnv1a64(&chapter.to_le_bytes(), seed);
    }
    let path = crate::cache::file(cache_dir, &format!("{seed:016x}.black.m2v"));
    if path.is_file() {
        return Ok(path);
    }
    fs::create_dir_all(cache_dir).map_err(|err| crate::io_error(cache_dir, err))?;
    let part = crate::cache::file(
        cache_dir,
        &format!("{seed:016x}.black.{}.part", super::part_tag()),
    );
    super::write_black(&part, &path, |out| {
        super::black_video((frames, chapters), standard, wide, (&part, out))
    })?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::{sound_only_frames, with_black_for_sound};
    use disccraft_project::{AudioTrack, Project, VideoStandard};

    /// The black lasts the sound's whole frames, as the cells of Encore CS6's DVD of sound-only timelines (measured
    /// for 1.001 s to 1.002 s and 10.02 s to 10.5 s of sound; docs/encore-behavior.md 9.84).
    #[test]
    fn the_black_lasts_as_long_as_the_sound() {
        for (seconds, frames) in [
            (48_048.0 / 48_000.0, 30),
            (48_096.0 / 48_000.0, 30),
            (10.02, 300),
            (10.05, 301),
            (10.1, 302),
            (10.2, 305),
            (10.3, 308),
            (10.4, 311),
            (10.5, 314),
            (20.0, 599),
        ] {
            assert_eq!(
                sound_only_frames(seconds, VideoStandard::Ntsc),
                frames,
                "{seconds}"
            );
        }
        assert_eq!(sound_only_frames(10.0, VideoStandard::Pal), 250);
        assert_eq!(sound_only_frames(10.03, VideoStandard::Pal), 250);
        assert_eq!(sound_only_frames(0.0, VideoStandard::Pal), 1);
        assert_eq!(sound_only_frames(f64::NAN, VideoStandard::Pal), 1);
    }

    /// M6.1605: the black a timeline keeps after its last clip (`endGap`) is in its title: black after the video for the
    /// build, the estimate and the end action, a chapter at its end going on 12 frames more, the sound past it taken when it
    /// is longer; on a timeline of sound alone, from its start.
    #[test]
    fn the_black_kept_after_the_last_clip_is_in_the_title() -> Result<(), Box<dyn std::error::Error>>
    {
        use disccraft_project::{Chapter, ClipTrim};
        let mut project = Project::default();
        let video = project.add_asset(std::path::Path::new("film.m2v"))?;
        let id = project.add_timeline(video, None)?;
        let rate = project.settings.frame_rate();
        let timeline = project.timelines.get_mut(&id).ok_or("timeline")?;
        timeline.video_trims = vec![ClipTrim {
            start: 0,
            end: Some(30),
        }];
        assert_eq!(
            super::black_after_video(&project, project.timeline(id).ok_or("timeline")?),
            None
        );
        let timeline = project.timelines.get_mut(&id).ok_or("timeline")?;
        timeline.end_gap = 20;
        let found = project.timeline(id).ok_or("timeline")?;
        assert_eq!(super::black_after_video(&project, found), Some((30, 50)));
        assert_eq!(super::title_end_frame(&project, found, 30), 50);
        let timeline = project.timelines.get_mut(&id).ok_or("timeline")?;
        timeline.chapters.push(Chapter {
            time: rate.tick_of(50),
            name: String::new(),
            ..Default::default()
        });
        let found = project.timeline(id).ok_or("timeline")?;
        assert_eq!(super::title_end_frame(&project, found, 30), 62);
        assert_eq!(super::title_end_frame(&project, found, 0), 62);
        let timeline = project.timelines.get_mut(&id).ok_or("timeline")?;
        let _ = timeline.chapters.pop();
        let found = project.timeline(id).ok_or("timeline")?;
        assert_eq!(super::title_end_frame(&project, found, 0), 20);
        Ok(())
    }

    /// A project without a sound-only timeline is built as it is; one with such a timeline gets a black video on it
    /// in the copy, as long as the sound, with a GOP at each chapter, and the project keeps none.
    #[test]
    fn a_sound_only_timeline_is_built_over_black() -> Result<(), Box<dyn std::error::Error>> {
        let dir = disccraft_test_support::TempDir::new("dvd-sound-only")?;
        let wav = dir.join("song.wav");
        let rate = 48_000_u32;
        let samples = rate * 2; // two seconds of mono silence
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + samples * 2).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16_u32.to_le_bytes());
        bytes.extend_from_slice(&1_u16.to_le_bytes());
        bytes.extend_from_slice(&1_u16.to_le_bytes());
        bytes.extend_from_slice(&rate.to_le_bytes());
        bytes.extend_from_slice(&(rate * 2).to_le_bytes());
        bytes.extend_from_slice(&2_u16.to_le_bytes());
        bytes.extend_from_slice(&16_u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&(samples * 2).to_le_bytes());
        bytes.resize(bytes.len() + (samples * 2) as usize, 0);
        std::fs::write(&wav, bytes)?;
        let mut project = Project::default();
        let cache = dir.join("cache");
        assert!(matches!(
            with_black_for_sound(&project, &cache)?,
            std::borrow::Cow::Borrowed(_)
        ));
        let timeline = project.add_empty_timeline(None)?;
        let sound = project.add_asset(&wav)?;
        let rate = project.settings.frame_rate();
        if let Some(found) = project.timeline_mut(timeline) {
            found.audio.push(AudioTrack::of(sound));
        }
        let _ = project.add_chapter(timeline, rate.tick_of(37), None)?;
        let built = with_black_for_sound(&project, &cache)?;
        let video = built.timeline(timeline).ok_or("timeline")?.video;
        let path = &built.assets.get(&video).ok_or("asset")?.path;
        // M6.1614: known for the build's own black, and not for the project's files.
        assert!(super::is_built_black(std::path::Path::new(path)), "{path}");
        assert!(!super::is_built_black(&wav));
        assert!(!super::is_built_black(
            &cache.join("0123456789abcdef.black.m2v.part")
        ));
        assert!(!super::is_built_black(&cache.join("film.black.m2v")));
        let stream = std::fs::read(path)?;
        let pictures = stream
            .windows(4)
            .filter(|code| *code == [0, 0, 1, 0])
            .count();
        assert_eq!(pictures, 59, "the whole frames of two seconds of NTSC");
        let gops: Vec<usize> = stream
            .windows(4)
            .enumerate()
            .filter(|(_, code)| *code == [0, 0, 1, 0xB8])
            .map(|(at, _)| {
                stream.get(..at).map_or(0, |before| {
                    before
                        .windows(4)
                        .filter(|code| *code == [0, 0, 1, 0])
                        .count()
                })
            })
            .collect();
        assert!(gops.contains(&37), "a GOP at the chapter: {gops:?}");
        assert!(project.timeline(timeline).ok_or("timeline")?.is_empty());
        // M6.1414: on an HD Blu-ray the title is HD, though the black is an SD file.
        let mut bluray = project.clone();
        bluray.settings.kind = disccraft_project::DiscKind::BluRay;
        bluray.settings.bd_video = disccraft_project::BdVideo::Hd1080p23;
        let built = with_black_for_sound(&bluray, &cache)?;
        let title = built.timeline(timeline).ok_or("timeline")?;
        assert!(!title.plays_nothing());
        assert_eq!(
            crate::title_bd_video(&built, title),
            disccraft_project::BdVideo::Hd1080p23
        );
        // M6.1368: a clip whose out point is past the end of its file ends with the file, as on the screen (it went on in
        // black and silence); one that starts there plays nothing; one of a file that is gone is as long as it says.
        let end = |start: u32, end: u32, wav: &std::path::Path| {
            let mut project = project.clone();
            if let Some(asset) = project.assets.get_mut(&sound) {
                asset.path = wav.to_string_lossy().into_owned();
            }
            let track = project
                .timeline_mut(timeline)
                .and_then(|found| found.audio.first_mut())?;
            (track.trim_start, track.trim_end) = (start, Some(end));
            super::sound_end_frame(&project, project.timeline(timeline)?)
        };
        assert_eq!(end(0, 30, &wav), Some(30));
        assert_eq!(end(0, 1_000_000, &wav), Some(59));
        assert_eq!(end(20, 1_000_000, &wav), Some(39));
        assert_eq!(end(500, 1_000_000, &wav), None);
        assert_eq!(end(0, 300, &dir.join("gone.wav")), Some(300));
        Ok(())
    }
}
