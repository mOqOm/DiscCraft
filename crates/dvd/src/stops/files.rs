//! The files a disc is made of that are not there, or that cannot be read (M6.867).

use super::{BuildStop, StopItem};
use crate::dts_track::DtsTrack;
use crate::prepare;
use crate::project_look::remembered;
use crate::source::{SubtitleFile, subtitle_file};
use disccraft_project::GraphicKind;
use disccraft_project::{
    AssetId, DiscKind, MenuBackground, Project, SubtitleTrack, Timeline, TimelineId,
};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// What the disc takes from a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Part {
    /// Its video.
    Video,
    /// Its sound stream of this number, for a track of a timeline (some kinds of it go on the disc as they are).
    Track(u32),
    /// The sound of a video, for the title it plays in without an audio track (M6.962).
    Title,
    /// The sound of a video that stands in for a part of a title.
    Own,
    /// Its sound, to be decoded for a menu or a slideshow.
    Sound,
    /// Its picture, for a menu.
    Picture,
    /// Its picture, for a slide.
    Slide,
    /// Its subtitles.
    Subtitles,
}

/// What the disc takes from the project's files.
fn parts(project: &Project) -> BTreeMap<AssetId, BTreeSet<Part>> {
    let mut parts: BTreeMap<AssetId, BTreeSet<Part>> = BTreeMap::new();
    let mut takes = |asset: AssetId, part| {
        let _ = parts.entry(asset).or_default().insert(part);
    };
    for timeline in project.timelines.values() {
        let alternatives = timeline.parental_chapters.iter();
        for asset in alternatives.map(|chapter| chapter.alternative) {
            takes(asset, Part::Video);
            takes(asset, Part::Own);
        }
        for asset in timeline.videos() {
            // M6.1336: a still clip's picture is read as a slide's.
            if prepare::is_still(project, asset) {
                takes(asset, Part::Slide);
                continue;
            }
            takes(asset, Part::Video);
            if timeline.audio.is_empty() {
                takes(asset, Part::Title);
            }
        }
        for track in &timeline.audio {
            let sounds = track.assets();
            sounds.for_each(|asset| takes(asset, Part::Track(track.stream)));
        }
        let subtitles = timeline.subtitles.iter().map(|track| track.asset);
        subtitles.for_each(|asset| takes(asset, Part::Subtitles));
    }
    for slideshow in project.slideshows.values() {
        let slides = slideshow.slides.iter().map(|slide| slide.asset);
        slides.for_each(|asset| takes(asset, Part::Slide));
        let sounds = slideshow.audio_list().into_iter();
        sounds.for_each(|asset| takes(asset, Part::Sound));
    }
    for menu in project.menus.values() {
        match &menu.background {
            MenuBackground::Color { .. } => {}
            MenuBackground::Image { asset, bottom, .. } => {
                takes(*asset, Part::Picture);
                // M6.1293: the picture in the place of its bottom layer.
                bottom.iter().for_each(|asset| takes(*asset, Part::Picture));
            }
            MenuBackground::Video { asset, layers, .. } => {
                takes(*asset, Part::Video);
                layers.iter().for_each(|asset| takes(*asset, Part::Picture));
            }
        }
        if let Some(asset) = menu.audio {
            takes(asset, Part::Sound);
        }
        for graphic in &menu.graphics {
            if let GraphicKind::Image { asset } = graphic.kind {
                takes(asset, Part::Picture);
            }
        }
        for button in &menu.buttons {
            if let Some(asset) = button.transition {
                takes(asset, Part::Video);
            }
        }
    }
    parts
}

/// The files the disc is made of that are not there ("is offline", as the project's own check has it for one that was
/// gone when the project was opened), or that cannot be read at all: an empty file, one cut short, one that is something
/// else than its name says.
pub(super) fn check(project: &Project, stops: &mut Vec<BuildStop>) {
    // (One after another: a reader may share its work out among the threads of the pool and wait for it, holding the
    // file another check on that thread would wait for.)
    for (id, parts) in &parts(project) {
        if let Some((code, text)) = problem(project, *id, parts) {
            stops.push(BuildStop {
                code,
                item: StopItem::Asset(*id),
                text,
            });
        }
    }
}

/// The code and the words of what is wrong with the file of `id`, of which the disc takes `parts`.
fn problem(
    project: &Project,
    id: AssetId,
    parts: &BTreeSet<Part>,
) -> Option<(&'static str, String)> {
    let asset = project.assets.get(&id)?;
    let media = asset.media_file();
    // (M6.1650: the black the build gave a timeline of sound alone is its own, and not written for a title the Blu-ray
    // build encodes.)
    if prepare::built_black_seconds(&media).is_some() {
        return None;
    }
    // Subtitles edited here are the project's own: their file is not read.
    let edited = asset.cues.is_some() && subtitle_file(&media) == SubtitleFile::Text;
    let file_needed = !edited || parts.iter().any(|part| *part != Part::Subtitles);
    // (M6.1539: as the check's look first saw it.)
    if file_needed && !disccraft_transcode::is_a_file(&media) {
        return Some(("assetOffline", "is offline".to_owned()));
    }
    parts.iter().find_map(|part| {
        // M6.962: sound that has to be decoded and cannot be: said as what it is.
        let undecoded = match part {
            Part::Track(stream) => prepare::undecoded_track(&media, *stream, project.settings.kind),
            Part::Sound => disccraft_transcode::undecoded_sound(&media, 0),
            // M6.1040: DTS goes on the disc as it is.
            Part::Title if prepare::plays_its_dts(project, id) => None,
            // (M6.1152: a video of which no sound decodes is silent, and the warning names it: `sound_left_out`.)
            Part::Title | Part::Own if disccraft_transcode::nothing_decodes(&media) => None,
            Part::Title | Part::Own => disccraft_transcode::probe_video(&media)
                .is_ok_and(|video| video.has_audio)
                .then(|| disccraft_transcode::undecoded_sound(&media, 0))
                .flatten(),
            _ => None,
        };
        if let Some(kind) = undecoded {
            let text = format!("has {kind} sound, which DiscCraft cannot decode");
            return Some(("undecodedSound", text));
        }
        let reason = match part {
            Part::Video => {
                let probed = disccraft_transcode::probe_video(&media);
                probed.err().map(|error| error.to_string())
            }
            Part::Track(stream) if crate::dts_track::disc_dts(&media, *stream).is_some() => None,
            Part::Track(_) => prepare::sound_problem(&media, project.settings.kind),
            Part::Sound => {
                let probed = disccraft_transcode::probe_audio_seconds(&media);
                probed.err().map(|error| error.to_string())
            }
            // (That the video can be read is asked beside.)
            Part::Title | Part::Own => None,
            Part::Picture => picture_problem(&media, "menupicture1", || {
                match disccraft_menu::image_rgb(project, id) {
                    Some(_) => Ok(()),
                    None => Err("no picture in it".to_owned()),
                }
            }),
            Part::Slide => picture_problem(&media, "slidepicture1", || {
                disccraft_transcode::slide_decodes(&media).map_err(|error| error.to_string())
            }),
            Part::Subtitles => subtitles_problem(project, id),
        }?;
        Some(("unreadableFile", format!("cannot be read: {reason}")))
    })
}

/// The titles' videos larger than HD on a Blu-ray that keeps the source video (M6.763, GitHub PR #122): they cannot go
/// there as they are, and nothing but a transcode preset of their own converts them.
pub(super) fn too_large(project: &Project, stops: &mut Vec<BuildStop>) {
    let settings = &project.settings;
    if settings.kind != DiscKind::BluRay
        || !settings.bd_source_video_only
        || settings.bd_video.hd().is_none()
    {
        return;
    }
    let timelines = project.timelines.values();
    let mut videos: BTreeSet<AssetId> = timelines
        .flat_map(|timeline| {
            let alternatives = timeline.parental_chapters.iter();
            let alternatives = alternatives.map(|chapter| chapter.alternative);
            timeline.videos().into_iter().chain(alternatives)
        })
        .collect();
    let buttons = project.menus.values().flat_map(|menu| menu.buttons.iter());
    videos.extend(buttons.filter_map(|button| button.transition));
    for asset in videos.iter().filter_map(|id| project.assets.get(id)) {
        if asset.bluray_transcode.is_none()
            && let Ok(source) = disccraft_transcode::probe_video(&asset.media_file())
            && (source.width > 1920 || source.height > 1080)
        {
            stops.push(BuildStop {
                code: "sourceTooLarge",
                item: StopItem::Asset(asset.id),
                text: format!(
                    "is too large: a {}x{} source cannot be copied to an HD Blu-ray profile without a transcode preset \
                     to convert it",
                    source.width, source.height
                ),
            });
        }
    }
}

/// M6.1368: the clips of `timeline` that a Blu-ray that keeps the source video ([`too_large`]) cannot copy: of another frame
/// rate than its title, of a coding or a size the disc does not take, or from a frame no picture of theirs can be decoded at
/// alone. The build found the first of them once the clips before it were on the disc.
pub(super) fn not_copied(project: &Project, timeline: &Timeline, stops: &mut Vec<BuildStop>) {
    let settings = &project.settings;
    if settings.kind != DiscKind::BluRay
        || !settings.bd_source_video_only
        || settings.bd_video.hd().is_none()
    {
        return;
    }
    let video = crate::title_bd_video(project, timeline);
    let Some(format) = crate::BdVideoFormat::of_video(video) else {
        return;
    };
    let mpeg2 = crate::title_bd_codec(project, timeline).mpeg2(video);
    let videos = timeline.videos();
    let mut clip = 0;
    while let Some(id) = videos.get(clip) {
        // (The clips of one part of a file are copied as one.)
        let (count, part) = timeline.video_stretch(clip);
        let first = clip;
        clip = clip.saturating_add(count.max(1));
        let Some(asset) = project.assets.get(id) else {
            continue;
        };
        if asset.bluray_transcode.is_some() || prepare::is_still(project, *id) {
            continue;
        }
        let media = asset.media_file();
        // M6.1614: nor the black the build plays for a timeline of sound alone, which has nothing of the project's in it and
        // is made as a gap's black is. (It stopped such a timeline's build, as a "clip 1" of another frame rate that the
        // timeline does not have.)
        if prepare::is_built_black(&media) {
            continue;
        }
        let Ok(probed) = disccraft_transcode::probe_video(&media) else {
            continue;
        };
        if probed.width > 1920 || probed.height > 1080 {
            // (Told by [`too_large`].)
            continue;
        }
        let alone = count >= videos.len() && timeline.video_gap(first) == 0;
        let start = timeline.video_trim(first).start;
        let problem = uncopied(project, &media, (format, mpeg2, alone))
            .or_else(|| cut_between(project, &media, start))
            .or_else(|| held_after(project, *id, part, probed.seconds));
        stops.extend(problem.map(|text| BuildStop {
            code: "sourceNotCopied",
            item: StopItem::Timeline(timeline.id),
            text: format!(
                "clip {} {text}, and Keep Source Video is on: turn it off, or choose a transcode preset for the clip",
                first + 1
            ),
        }));
    }
}

/// Why the video at `path` is not copied to a title of `format` (coded as MPEG-2 or H.264, `alone` in it): `None` when it is.
fn uncopied(
    project: &Project,
    path: &Path,
    (format, mpeg2, alone): (crate::BdVideoFormat, bool, bool),
) -> Option<String> {
    let own = remembered(project, "source frame rate", path, || {
        disccraft_transcode::source_frame_rate(path).ok()
    });
    let Some((num, den)) = own else {
        return Some("has frames of uneven lengths".to_owned());
    };
    let rate = |(num, den): (u32, u32)| f64::from(num) / f64::from(den.max(1));
    if !crate::same_bd_rate(rate((num, den)), format.rate) {
        return Some(format!(
            "plays at {:.3} frames a second, not at its title's {:.3}",
            rate((num, den)),
            rate(format.rate)
        ));
    }
    let fits =
        prepare::fits_bd_title(project, path, format) && !prepare::plays_other_kinds(project, path);
    if !fits {
        return Some("cannot go on the disc as it is".to_owned());
    }
    // (H.264 and MPEG-2 do not join into one stream.)
    let joins = alone || crate::mpeg2_fits_bd(path, format) == mpeg2;
    (!joins).then(|| "is of another coding than its title".to_owned())
}

/// Why a clip that starts on the frame `start` of the video at `path` is not copied: nothing of it is decoded from there on.
/// (The start of a file is a place to cut it at, unless an MP4's or a MOV's own edit starts it inside a group of pictures,
/// or M6.1381 its pictures start more than a second after its sound: the frames before them are encoded.)
fn cut_between(project: &Project, path: &Path, start: u32) -> Option<String> {
    if start == 0 && !disccraft_transcode::starts_apart(path) {
        return None;
    }
    let cuts = remembered(project, "Blu-ray cut points", path, || {
        let cuts = crate::bd_cut_points(project, path, &crate::cut_index_dir());
        std::rc::Rc::new(cuts.ok().flatten())
    });
    let cuts = cuts.as_ref().as_ref()?;
    let at = i64::from(start);
    let whole = if start == 0 {
        cuts.starts_whole()
    } else {
        cuts.nearest(at, true, &|_| true) == Some(at)
    };
    if whole {
        return None;
    }
    match disccraft_transcode::first_picture_seconds(path).filter(|late| start == 0 && *late > 0.0)
    {
        Some(late) => Some(format!(
            "shows its first picture {late:.1} seconds after its sound"
        )),
        None => Some("starts on a frame that cannot be decoded without those before it".to_owned()),
    }
}

/// M6.1393: why a QuickTime movie whose last picture is held after its pictures, to the end of its sound
/// ([`prepare::held_seconds`]), is not copied: the pictures after its own are encoded. `trim` is the part of the file its
/// clips play ([`Timeline::video_stretch`]), and `pictures` how long its own pictures play (seconds).
fn held_after(
    project: &Project,
    asset: AssetId,
    trim: disccraft_project::ClipTrim,
    pictures: f64,
) -> Option<String> {
    let held = prepare::held_seconds(project, asset)?;
    let frame = 1.0 / project.settings.frame_rate().as_f64();
    let end = trim
        .end
        .map_or(held, |end| (f64::from(end) * frame).min(held));
    let more = end - pictures;
    (more >= frame).then(|| {
        format!("holds its last picture {more:.1} seconds after it, to the end of its sound")
    })
}

/// The audio tracks of `timeline` with clips of DTS beside clips of other sound (M6.962), or of DTS of another form: it
/// goes on the disc as it is, so such a track can be neither converted nor joined. The same of the own sound of a title's
/// videos, which is one track on the disc.
pub(super) fn parts_of_dts(project: &Project, timeline: &Timeline, stops: &mut Vec<BuildStop>) {
    let has_own_dts = || {
        let mut videos = timeline.videos().into_iter();
        videos.any(|video| prepare::plays_its_dts(project, video))
    };
    if timeline.audio.is_empty() && !timeline.more_video.is_empty() && has_own_dts() {
        let project = prepare::with_clip_sounds(project);
        let timeline = project.timelines.get(&timeline.id);
        let mut tracks = timeline.into_iter().flat_map(|timeline| &timeline.audio);
        if tracks.any(|track| crate::dts_track::of_track(&project, track) == DtsTrack::Part)
            && let Some(timeline) = timeline
        {
            stops.push(BuildStop {
                code: "partOfDts",
                item: StopItem::Timeline(timeline.id),
                text: "some of its videos have DTS sound and others sound of another kind; DTS goes on the disc as it is, \
                       so it cannot play on with other sound"
                    .to_owned(),
            });
        }
        return;
    }
    for (index, track) in timeline.audio.iter().enumerate() {
        if crate::dts_track::of_track(project, track) == DtsTrack::Part {
            stops.push(BuildStop {
                code: "partOfDts",
                item: StopItem::Timeline(timeline.id),
                text: format!(
                    "audio track {} has DTS sound beside sound of another kind; DTS goes on the disc as it is, and only \
                     clips of the same DTS can be on one track",
                    index + 1
                ),
            });
        }
    }
}

/// The audio tracks of `timeline` with a FLAC file that would be made Dolby Digital, on a Blu-ray that is to have FLAC as
/// LPCM only (M6.1089, GitHub PR #138).
pub(super) fn flac_not_lpcm(project: &Project, timeline: &Timeline, stops: &mut Vec<BuildStop>) {
    for (index, track) in timeline.audio.iter().enumerate() {
        let Some(asset) = project.assets.get(&track.asset) else {
            continue;
        };
        if let Err(problem) = prepare::checked_flac(project, track, &asset.media_file()) {
            stops.push(BuildStop {
                code: "flacLpcm",
                item: StopItem::Timeline(timeline.id),
                text: format!("audio track {}: {problem}", index + 1),
            });
        }
    }
}

/// The timelines that play without sound their videos have (M6.962), each with what it is: Dolby TrueHD or DTS that no
/// disc carries, which DiscCraft cannot decode, and which a timeline made from a video therefore has no track of (a
/// transport stream's is not even listed). M6.1152: also where that is all the sound there is (a telephone's AMR), and the
/// title is silent. Not those that have another file's sound.
#[must_use]
pub fn sound_left_out(project: &Project) -> Vec<(TimelineId, Vec<String>)> {
    let left_out = |timeline: &Timeline| {
        let videos = timeline.videos();
        let mut tracks = timeline.audio.iter().flat_map(|track| track.assets());
        if tracks.any(|asset| !videos.contains(&asset)) {
            return BTreeSet::new();
        }
        let mut kinds = BTreeSet::new();
        for asset in videos.iter().filter_map(|video| project.assets.get(video)) {
            let media = asset.media_file();
            kinds.extend(disccraft_transcode::unlisted_sound(&media).map(str::to_owned));
            // (Without a track, the video's own sound is an error when others of it decode: "undecodedSound".)
            if !timeline.audio.is_empty() || disccraft_transcode::nothing_decodes(&media) {
                let streams = disccraft_transcode::undecoded_streams(&media);
                let streams = (0..).zip(streams).filter(|(stream, _)| {
                    let dts = disccraft_transcode::dts_sound(&media, *stream);
                    dts.is_none_or(|sound| sound.problem().is_some())
                });
                kinds.extend(streams.filter_map(|(_, kind)| kind));
            }
        }
        kinds
    };
    let timelines = project.timelines.values();
    timelines
        .map(|timeline| (timeline.id, left_out(timeline)))
        .filter(|(_, kinds)| !kinds.is_empty())
        .map(|(id, kinds)| (id, kinds.into_iter().collect()))
        .collect()
}

/// Why the picture file at `path` cannot be shown. Most are known to be whole by their first and last bytes; the others
/// are decoded with `decode`, and that one decodes is remembered as `blob`.
fn picture_problem(
    path: &Path,
    blob: &str,
    decode: impl Fn() -> Result<(), String>,
) -> Option<String> {
    if looks_whole(path) || disccraft_transcode::cached_blob(blob, path).is_some() {
        return None;
    }
    match decode() {
        Ok(()) => {
            disccraft_transcode::store_blob(blob, path, b"1");
            None
        }
        Err(reason) => Some(reason),
    }
}

/// Whether the file at `path` starts as a JPEG (one cut short still shows what there is of it), or starts and ends as a
/// PNG (one cut short does not).
fn looks_whole(path: &Path) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let ends = || -> std::io::Result<([u8; 8], [u8; 12])> {
        let mut file = std::fs::File::open(path)?;
        let (mut head, mut tail) = ([0; 8], [0; 12]);
        file.read_exact(&mut head)?;
        let _ = file.seek(SeekFrom::End(-12))?;
        file.read_exact(&mut tail)?;
        Ok((head, tail))
    };
    ends().is_ok_and(|(head, tail)| {
        head.starts_with(&[0xFF, 0xD8, 0xFF])
            || (head == *b"\x89PNG\r\n\x1A\n" && tail.get(4..8) == Some(b"IEND"))
    })
}

/// Why a disc's own subtitles, the stream `stream` of the VobSub or the PGS file `path`, cannot be read (M6.907). That
/// they can is remembered: they are read whole, and Project Check asks after every change.
fn disc_subtitles_problem(path: &Path, kind: SubtitleFile, stream: u8) -> Option<String> {
    let blob = format!("discsubtitles1s{stream}");
    // A VobSub's subtitles are in the file beside the one the asset names.
    let beside = (kind == SubtitleFile::VobSub).then(|| path.with_extension("sub"));
    let files = || std::iter::once(path).chain(beside.as_deref());
    if files().all(|file| disccraft_transcode::cached_blob(&blob, file).is_some()) {
        return None;
    }
    let read = match kind {
        SubtitleFile::VobSub => crate::vobsub::read_vobsub(path, stream).map(drop),
        _ => crate::sup::read_sup(path).map(drop),
    };
    match read {
        Ok(()) => {
            files().for_each(|file| disccraft_transcode::store_blob(&blob, file, b"1"));
            None
        }
        Err(reason) => Some(reason.to_string()),
    }
}

/// Why the subtitles of the asset `id` cannot be drawn: their file is no text, or a picture one shows is not there; or
/// it is no VobSub or PGS file though its name says so.
fn subtitles_problem(project: &Project, id: AssetId) -> Option<String> {
    let asset = project.assets.get(&id)?;
    let of_it = |track: &&SubtitleTrack| track.asset == id;
    let timelines = project.timelines.values();
    let mut tracks = timelines
        .flat_map(|timeline| timeline.subtitles.iter())
        .filter(of_it);
    let media = asset.media_file();
    let kind = subtitle_file(&media);
    if kind != SubtitleFile::Text {
        return tracks.find_map(|track| disc_subtitles_problem(&media, kind, track.stream));
    }
    tracks.find_map(|track| {
        let cues = disccraft_menu::subtitle_file::track_cues(track, asset, &project.settings);
        match cues {
            Err(error) => Some(error.to_string()),
            Ok(cues) => cues
                .into_iter()
                .filter_map(|(_, cue)| cue.image)
                .find(|image| !Path::new(&image.path).is_file())
                .map(|image| format!("its picture {} is not there", image.path)),
        }
    })
}
