//! M6.1336: still clips (Encore's still clip: a picture on a timeline's video track, shown for as long as its clip is
//! trimmed to, scaled as its Scale says). A build renders each into a video of its title's format in the cache, as a
//! slideshow of the one picture with a GOP at each chapter inside the clip, and builds a copy of the project in which
//! the clip plays that video; the project keeps the picture.

use crate::DvdError;
use disccraft_project::{AssetId, AssetKind, ClipTrim, Project, SlideScale, Timeline};
use disccraft_transcode::hd::HdOptions;
use disccraft_transcode::slideshow::{SlideFit, SlideInput, Transition};
use std::borrow::Cow;
use std::fs;
use std::path::{Path, PathBuf};

/// The rates a still clip's SD video is made at, in bits a second: a picture that does not move takes little of them.
const SD_RATES: (u32, u32) = (6_000_000, 8_000_000);

/// The rates a still clip's HD video is made at, in kilobits a second (MPEG-2, which a Blu-ray of H.264 converts).
const HD_KBPS: (u32, u32) = (18_000, 24_000);

/// M6.1357: the rate, in bits a second, a still clip's video is made at: `hd` in an HD title's format, else a DVD's.
pub(crate) fn still_rate(hd: bool) -> u32 {
    if hd {
        HD_KBPS.0.saturating_mul(1000)
    } else {
        SD_RATES.0
    }
}

/// Whether `asset` of `project` is a picture, which a timeline's video track shows as a still clip.
#[must_use]
pub fn is_still(project: &Project, asset: AssetId) -> bool {
    project
        .assets
        .get(&asset)
        .is_some_and(|found| found.kind == AssetKind::Image)
}

/// Whether any timeline of `project` has a still clip.
#[must_use]
pub fn has_still_clips(project: &Project) -> bool {
    project.timelines.values().any(|timeline| {
        timeline
            .videos()
            .into_iter()
            .any(|video| is_still(project, video))
    })
}

/// `project` as a build makes it: each still clip playing a video of its picture made in `cache_dir` (once for each
/// picture, length, scale, set of chapters and format). `hd` gives the format of a title made in HD (a Blu-ray's), at
/// whose size and rate its stills are made; the others' are made as a DVD's. The project as it is when it has none.
///
/// # Errors
///
/// When a picture cannot be read or its video cannot be made or written to the cache.
pub fn with_rendered_stills<'a>(
    project: &'a Project,
    cache_dir: &Path,
    hd: &dyn Fn(&Project, &Timeline) -> Option<HdOptions>,
) -> Result<Cow<'a, Project>, DvdError> {
    if !has_still_clips(project) {
        return Ok(Cow::Borrowed(project));
    }
    let mut made = project.clone();
    let rate = project.settings.frame_rate();
    for timeline in project.timelines.values() {
        let videos = timeline.videos();
        if !videos.iter().any(|video| is_still(project, *video)) {
            continue;
        }
        let format = hd(project, timeline);
        let marks: Vec<i64> = timeline
            .chapters
            .iter()
            .map(|chapter| rate.frame_at(rate.snap_nearest(chapter.time)))
            .collect();
        let mut at = Some(0_i64);
        for (clip, video) in videos.iter().copied().enumerate() {
            at = at.map(|at| at.saturating_add(i64::from(timeline.video_gap(clip))));
            let trim = timeline.video_trim(clip);
            let length = super::clip_length(project, video, trim);
            if is_still(project, video) {
                let frames = still_frames(trim);
                super::Long::Still.check(timeline, frames, project.settings.standard)?;
                let start = at.unwrap_or(i64::MAX);
                let inside: Vec<u32> = marks
                    .iter()
                    .filter_map(|mark| mark.checked_sub(start))
                    .filter(|frame| *frame > 0 && *frame < i64::from(frames))
                    .filter_map(|frame| u32::try_from(frame).ok())
                    .collect();
                let path = still_file(
                    project,
                    (timeline, clip, video),
                    (frames, &inside),
                    format.as_ref(),
                    cache_dir,
                )?;
                let rendered = made
                    .add_asset(&path)
                    .map_err(|error| DvdError::Invalid(error.to_string()))?;
                if let Some(found) = made.timeline_mut(timeline.id) {
                    set_clip(found, clip, rendered);
                }
            }
            at = at.zip(length).map(|(at, length)| at.saturating_add(length));
        }
    }
    Ok(Cow::Owned(made))
}

/// `project` as a build makes it (M6.1335, M6.1336, M6.1344): its sound-only timelines over black
/// ([`super::with_black_for_sound`]), its still clips playing videos of their pictures ([`with_rendered_stills`]), and
/// black after the video of a DVD's timeline whose sound goes on past it ([`super::with_black_after_video`]). M6.1368: and no
/// two chapters in one frame ([`super::chapters_apart`]). M6.1375: links that lead to nothing go where the disc goes in
/// their place ([`Project::with_faults_as_built`]).
///
/// # Errors
///
/// When a black video or a still clip's video cannot be made.
pub fn as_built<'a>(
    project: &'a Project,
    cache_dir: &Path,
    hd: &dyn Fn(&Project, &Timeline) -> Option<HdOptions>,
) -> Result<Cow<'a, Project>, DvdError> {
    let whole = project.with_faults_as_built();
    let apart = then(whole, |project| {
        Ok(super::chapters_apart::with_chapters_apart(project))
    })?;
    let sounded = then(apart, |project| {
        super::with_black_for_sound(project, cache_dir)
    })?;
    let stilled = then(sounded, |project| {
        with_rendered_stills(project, cache_dir, hd)
    })?;
    then(stilled, |project| {
        super::with_black_after_video(project, cache_dir)
    })
}

/// `done`, made by `step` next.
fn then<'a>(
    done: Cow<'a, Project>,
    step: impl for<'b> Fn(&'b Project) -> Result<Cow<'b, Project>, DvdError>,
) -> Result<Cow<'a, Project>, DvdError> {
    match done {
        Cow::Borrowed(project) => step(project),
        Cow::Owned(project) => Ok(Cow::Owned(step(&project)?.into_owned())),
    }
}

/// The frames still clip `trim` shows its picture for: as long as it is trimmed to (at least one).
#[must_use]
pub fn still_frames(trim: ClipTrim) -> u32 {
    trim.end
        .map_or(1, |end| end.saturating_sub(trim.start))
        .max(1)
}

/// Puts `video` in the place of clip `clip` of `timeline`, the whole of it (the video is as long as the still was).
fn set_clip(timeline: &mut Timeline, clip: usize, video: AssetId) {
    if clip == 0 {
        timeline.video = video;
    } else if let Some(found) = timeline.more_video.get_mut(clip - 1) {
        *found = video;
    }
    if let Some(trim) = timeline.video_trims.get_mut(clip) {
        *trim = ClipTrim::default();
    }
}

/// How a still clip's scale fills the frame.
fn fit_of(scale: SlideScale) -> SlideFit {
    match scale {
        SlideScale::ScaleAndMatte => SlideFit::ScaleAndMatte,
        SlideScale::ScaleAndCrop => SlideFit::ScaleAndCrop,
        SlideScale::NoScale => SlideFit::NoScale,
    }
}

/// The video of still clip `clip` (of `video`) of `timeline`, `frames` long with a GOP at each of `chapters` (frames
/// from its start), in `cache_dir`: made when it is not there yet. In the HD `format`, else a DVD's.
fn still_file(
    project: &Project,
    (timeline, clip, video): (&Timeline, usize, AssetId),
    (frames, chapters): (u32, &[u32]),
    format: Option<&HdOptions>,
    cache_dir: &Path,
) -> Result<PathBuf, DvdError> {
    let path = super::asset_path(project, video)?.into_owned();
    let metadata =
        disccraft_transcode::document_metadata(&path).map_err(|err| crate::io_error(&path, err))?;
    let (secs, nanos) = super::modified_time(&metadata)?;
    let scale = timeline.still_scale(clip);
    let opaque = project
        .assets
        .get(&video)
        .is_some_and(|asset| asset.ignore_alpha);
    let wide = timeline.wide(&project.settings);
    let standard = project.settings.standard;
    let mut seed = super::fnv1a64(b"still-clip", super::FNV_OFFSET);
    seed = super::fnv1a64(super::CACHE_VERSION.as_bytes(), seed);
    seed = super::fnv1a64(super::SLIDE_RENDER_VERSION.as_bytes(), seed);
    seed = super::fnv1a64(super::absolute_path_string(&path).as_bytes(), seed);
    seed = super::fnv1a64(&metadata.len().to_le_bytes(), seed);
    seed = super::fnv1a64(&secs.to_le_bytes(), seed);
    seed = super::fnv1a64(&nanos.to_le_bytes(), seed);
    seed = super::fnv1a64(scale.as_str().as_bytes(), seed);
    seed = super::fnv1a64(if opaque { b"opaque" } else { b"alpha" }, seed);
    // M6.1513: a picture of PQ that says it is brighter than 1,000 cd/m² had its highlights white, and an AVIF picture of
    // HDR that gives its colours in its picture data alone was taken for one of other light. (The names of the others
    // stay as they were; those of HEIF pictures of other light that were made right are made again once: such pictures
    // are few, and a still clip is quick to make.)
    if disccraft_transcode::is_bright_still(&path) {
        seed = super::fnv1a64(b"bright", seed);
    }
    if disccraft_photo::is_heif_of_other_light(&path) {
        seed = super::fnv1a64(b"heif light", seed);
    }
    seed = super::fnv1a64(&frames.to_le_bytes(), seed);
    for chapter in chapters {
        seed = super::fnv1a64(&chapter.to_le_bytes(), seed);
    }
    seed = match format {
        Some(format) => super::fnv1a64(
            format!(
                "hd {}x{} {}/{} {} {}",
                format.width,
                format.height,
                format.fps_num,
                format.fps_den,
                format.interlaced,
                format.target_kbps
            )
            .as_bytes(),
            seed,
        ),
        None => {
            let seed = super::fnv1a64(super::active_width_tag(standard).as_bytes(), seed);
            let seed = super::fnv1a64(super::standard_tag(standard).as_bytes(), seed);
            let seed = super::fnv1a64(if wide { b"16:9" } else { b"4:3" }, seed);
            super::fnv1a64(
                if super::slides_in_fields(project) {
                    b"fields"
                } else {
                    b"frames"
                },
                seed,
            )
        }
    };
    let out = crate::cache::file(cache_dir, &format!("{seed:016x}.still.m2v"));
    if out.is_file() {
        return Ok(out);
    }
    fs::create_dir_all(cache_dir).map_err(|err| crate::io_error(cache_dir, err))?;
    let rate = project.settings.frame_rate();
    let seconds = |frames: u32| rate.tick_of(i64::from(frames)).seconds();
    let mut starts = vec![0_u32];
    starts.extend(chapters.iter().copied());
    starts.push(frames);
    let slides: Vec<SlideInput> = starts
        .windows(2)
        .filter_map(|pair| match pair {
            [from, to] if to > from => Some(SlideInput {
                image: path.clone(),
                seconds: seconds(to - from),
                fit: fit_of(scale),
                transition: None,
                motion: None,
                opaque,
                held: false,
            }),
            _ => None,
        })
        .collect();
    let tag = super::part_tag();
    let part = crate::cache::file(cache_dir, &format!("{seed:016x}.still.{tag}.part"));
    let made = match format {
        Some(format) => {
            let mut options = format.clone();
            options.codec = disccraft_transcode::hd::HdCodec::Mpeg2;
            (options.target_kbps, options.max_kbps) = HD_KBPS;
            let index = crate::cache::file(cache_dir, &format!("{seed:016x}.still.{tag}.idx.part"));
            let made = disccraft_transcode::slideshow::render_slideshow_hd(
                &slides,
                Transition::NONE,
                (&part, &index),
                &options,
                None,
                &mut |_| {},
            )
            .map(|_| ());
            let _ = fs::remove_file(&index);
            made
        }
        None => {
            let sound = crate::cache::file(cache_dir, &format!("{seed:016x}.still.{tag}.wav.part"));
            let options = disccraft_transcode::TranscodeOptions {
                standard: super::transcode_standard(standard),
                video_bitrate: SD_RATES.0,
                max_bitrate: SD_RATES.1,
                wide,
                gop_starts: Vec::new(),
                mode: disccraft_transcode::RateMode::Vbr,
                film: false,
                quality: disccraft_transcode::BEST_QUALITY,
                rendering: disccraft_transcode::Rendering::default(),
                scan_file: None,
                made_fields: disccraft_transcode::MadeFields::TopFirst,
                gop: disccraft_transcode::GopShape::default(),
                min_bitrate: 0,
                field_order: None,
                held_to: None,
            };
            let made = disccraft_transcode::slideshow::render_slideshow(
                &slides,
                Transition::NONE,
                &[],
                false,
                (&part, &sound),
                (&options, super::slides_in_fields(project)),
                None,
                &mut |_| {},
            )
            .map(|_| ());
            let _ = fs::remove_file(&sound);
            made
        }
    };
    if let Err(error) = made {
        let _ = fs::remove_file(&part);
        return Err(DvdError::Unsupported(format!(
            "still clip {}: {error}",
            path.display()
        )));
    }
    disccraft_project::finish_cached(&part, &out).map_err(|err| crate::io_error(&out, err))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::{has_still_clips, still_frames, with_rendered_stills};
    use disccraft_project::{ClipTrim, Project, SlideScale};
    use std::borrow::Cow;
    use std::error::Error;

    /// A picture of 64 x 48 as a PNG: a bright half over a dark one.
    fn picture() -> Result<Vec<u8>, Box<dyn Error>> {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, 64, 48);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let pixels: Vec<u8> = (0..64_u32 * 48)
            .flat_map(|index| {
                let level = if index / 64 < 24 { 230 } else { 30 };
                [level, level, level]
            })
            .collect();
        encoder.write_header()?.write_image_data(&pixels)?;
        Ok(bytes)
    }

    /// M6.1336: a still clip is as long as its trim, one frame at least.
    #[test]
    fn a_still_lasts_its_trim() {
        let trim = |start, end| ClipTrim { start, end };
        assert_eq!(still_frames(trim(0, Some(180))), 180);
        assert_eq!(still_frames(trim(30, Some(180))), 150);
        assert_eq!(still_frames(trim(0, None)), 1);
        assert_eq!(still_frames(trim(9, Some(3))), 1);
    }

    /// M6.1363: a still clip whose trim says years (a project file may say anything) is refused at once with its timeline's
    /// name: the picture was rendered for as long before.
    #[test]
    fn a_still_clip_of_years_is_refused_at_once() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("dvd-still-of-years")?;
        let png = dir.join("still.png");
        std::fs::write(&png, picture()?)?;
        let mut project = Project::default();
        let still = project.add_asset(&png)?;
        let timeline = project.add_empty_timeline(None)?;
        let start = project.settings.frame_rate().tick_of(0);
        let _ = project.append_still_clip(timeline, still, start, 45)?;
        if let Some(found) = project.timeline_mut(timeline) {
            found.name = "talk".to_owned();
            for trim in &mut found.video_trims {
                trim.end = Some(u32::MAX);
            }
        }
        let said = with_rendered_stills(&project, &dir.join("cache"), &|_, _| None)
            .err()
            .map(|error| error.to_string())
            .unwrap_or_default();
        assert!(
            said.contains("\"talk\"") && said.contains("10 at most"),
            "{said}"
        );
        Ok(())
    }

    /// M6.1336: a timeline of a picture is built over a video of it as long as its still clip, with a GOP at each chapter
    /// inside it, made once in the cache; the project keeps the picture, and a project without stills is built as it is.
    #[test]
    fn a_still_clip_is_built_as_a_video_of_its_picture() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("dvd-still-clip")?;
        let png = dir.join("still.png");
        std::fs::write(&png, picture()?)?;
        let cache = dir.join("cache");
        let mut project = Project::default();
        assert!(matches!(
            with_rendered_stills(&project, &cache, &|_, _| None)?,
            Cow::Borrowed(_)
        ));
        let still = project.add_asset(&png)?;
        let timeline = project.add_empty_timeline(None)?;
        let rate = project.settings.frame_rate();
        let _ = project.append_still_clip(timeline, still, rate.tick_of(0), 45)?;
        let _ = project.add_chapter(timeline, rate.tick_of(20), None)?;
        if let Some(found) = project.timeline_mut(timeline) {
            found.still_scales = vec![SlideScale::ScaleAndCrop];
        }
        assert!(has_still_clips(&project));
        assert!(
            project
                .check()
                .iter()
                .all(|problem| problem.severity != disccraft_project::Severity::Error),
            "{:?}",
            project.check()
        );
        let built = with_rendered_stills(&project, &cache, &|_, _| None)?;
        let found = built.timeline(timeline).ok_or("timeline")?;
        assert_eq!(found.video_trim(0), ClipTrim::default());
        let path = &built.assets.get(&found.video).ok_or("asset")?.path;
        let stream = std::fs::read(path)?;
        let pictures = stream
            .windows(4)
            .filter(|code| *code == [0, 0, 1, 0])
            .count();
        assert_eq!(pictures, 45);
        let gops = stream
            .windows(4)
            .filter(|code| *code == [0, 0, 1, 0xB8])
            .count();
        assert!(gops >= 2, "a GOP at the chapter: {gops}");
        let probe = disccraft_transcode::probe_video(std::path::Path::new(path))?;
        assert_eq!((probe.width, probe.height), (720, 480));
        // Made once: the same file again.
        let again = with_rendered_stills(&project, &cache, &|_, _| None)?;
        let video = again.timeline(timeline).ok_or("timeline")?.video;
        assert_eq!(&again.assets.get(&video).ok_or("asset")?.path, path);
        assert_eq!(project.timeline(timeline).ok_or("timeline")?.video, still);
        assert!(!has_still_clips(&built));
        Ok(())
    }
}
