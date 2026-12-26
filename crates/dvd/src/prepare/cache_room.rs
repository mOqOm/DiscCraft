//! M6.1530: what a build writes into its cache and is not there yet, about, for the room it asks for before it begins
//! (`disccraft_build::room`). Each file is counted once, however many titles use it, and by the name the build gives it,
//! so that what is in the cache already counts nothing. Before, the room a build asked for left out what it makes of sound
//! that goes on the disc as it is (Dolby Digital and WAV files cut or moved along their tracks, the WAV decoded for that,
//! the Dolby Digital and DTS taken out of an MKV, an MP4 or a QuickTime file, DTS cut or moved), the video a DVD's title of
//! several clips (or trimmed, or with black after its video) is joined into, the whole file a DVD converts of a clip that
//! plays a part of it, and the moving menus; and counted a video that several timelines play once for each of them.
//! Four seconds of sound moved by two seconds on a DVD took 0.34 MB of Dolby Digital or 2 MB of WAV there that were not
//! counted, a title of two clips its video again, and a video in three timelines was counted three times.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use disccraft_project::{
    AssetId, AssetKind, AudioTrack, DiscKind, MenuId, Project, Timeline, TimelineId, VideoStandard,
};

use super::{
    AudioKind, Budget, CACHE_VERSION, DtsTrack, FNV_OFFSET, OneLook, TrackPart, TranscodeStatus,
    absolute_path_string, ac3_sequence, ac3_soundtrack_version, asset_path, audio_status,
    black_after_video, budget, budget_probe, chosen_ac3_kbps, clip_sizes, clip_sound_seconds,
    closed_up, converted_ac3_rate, converted_lpcm_bitrate, cut_ac3_name, cut_ticks, cut_wav_name,
    decoded_sound_key, delay_frames, delayed_ac3_name, dvd_mp2, fnv1a64, held_probe, is_joined,
    modified_time, sound_past_pictures, timeline_budget, track_converted_channels, track_kind,
    video_status, wants_pcm, with_clip_sounds,
};

/// The files a build makes in its cache, by their names, and their bytes, about: each once.
struct Made<'a> {
    cache_dir: &'a Path,
    files: BTreeMap<PathBuf, u64>,
}

impl<'a> Made<'a> {
    fn new(cache_dir: &'a Path) -> Self {
        Self {
            cache_dir,
            files: BTreeMap::new(),
        }
    }

    /// The file named `name` in the cache.
    fn file(&self, name: &str) -> PathBuf {
        crate::cache::file(self.cache_dir, name)
    }

    /// `bytes` of the file named `name`, unless it is there (with the file named `marker` beside it, when it has one).
    fn add(&mut self, name: &str, marker: Option<&str>, bytes: u64) {
        let path = self.file(name);
        let there = path.is_file() && marker.is_none_or(|marker| self.file(marker).is_file());
        if !there {
            let _ = self.files.entry(path).or_insert(bytes);
        }
    }

    /// `bytes` of a file the build makes that has no name to be looked for by, once for each `what`.
    fn add_unnamed(&mut self, what: &str, bytes: u64) {
        let path = self.cache_dir.join(format!("?{what}"));
        let _ = self.files.entry(path).or_insert(bytes);
    }

    fn total(&self) -> u64 {
        self.files
            .values()
            .fold(0_u64, |sum, bytes| sum.saturating_add(*bytes))
    }
}

/// Bytes of `seconds` at `rate` bits a second (none of what is not a number).
fn at_rate(seconds: f64, rate: u32) -> u64 {
    let bytes = (seconds.max(0.0) * f64::from(rate) / 8.0).round();
    // `as` saturates (and makes 0 of what is not a number); sound and video are far inside the range.
    bytes as u64
}

/// M6.1483: what the build of `project` writes into `cache_dir` for its sound and is not there yet, about (asked for the
/// room a build needs before it begins: it counted no sound, and a Blu-ray of three hours joined 605 MB of Dolby Digital
/// there): the Dolby Digital it joins by its frames, and the sound it converts, each clip's file decoded (a WAV of its
/// length) and what is made of them (Dolby Digital or LPCM, at the rate the estimate counts). M6.1530: and what it makes of
/// sound that goes on the disc as it is: the Dolby Digital and DTS taken out of their files (an MKV, an MP4, a QuickTime
/// file) and cut or moved, a Dolby Digital file's frames cut and moved, a WAV file's sound decoded, cut and moved; and the
/// sound it converts cut and moved. Each file once (two timelines with one sound track make it once). The sound taken out
/// with a DVD's video is [`super::taken_out_bytes`]'s.
#[must_use]
pub fn sound_made_bytes(project: &Project, cache_dir: &Path) -> u64 {
    let _look = OneLook::new();
    let counted = with_clip_sounds(project);
    let mut made = Made::new(cache_dir);
    for track in counted
        .timelines
        .values()
        .flat_map(|timeline| &timeline.audio)
    {
        track_made(&counted, track, &mut made);
    }
    made.total()
}

/// What the build makes in the cache of `track`, into `made`.
fn track_made(project: &Project, track: &AudioTrack, made: &mut Made<'_>) {
    if track.is_empty() {
        return;
    }
    // M6.1040: DTS goes on the disc as it is, taken out of its files but for one DTS file that plays whole.
    match crate::dts_track::of_track(project, track) {
        DtsTrack::All(sound) => {
            let plain = |files: &[PathBuf]| matches!(files, [path] if disccraft_transcode::is_plain_dts(path));
            let files = crate::dts_track::files(project, track).unwrap_or_default();
            if !(track.is_whole() && plain(&files)) {
                taken_out(
                    project,
                    track,
                    (crate::dts_track::DTS, sound.bit_rate()),
                    made,
                );
            }
            return;
        }
        DtsTrack::Part => return,
        DtsTrack::None => {}
    }
    // M6.1107: so does the Dolby Digital inside an MKV, an MP4 or a QuickTime file, taken out of it.
    if let Some(form) = crate::ac3_track::of_track(project, track) {
        let rate = form.kbps.saturating_mul(1000);
        taken_out(project, track, (crate::ac3_track::TAKEN_OUT, rate), made);
        return;
    }
    let Ok(path) = asset_path(project, track.asset) else {
        return;
    };
    let path: &Path = &path;
    let flac = super::checked_flac(project, track, path).ok().flatten();
    if !track.more.is_empty() || track.stream > 0 || flac.is_some() {
        converted_clips(project, track, made);
        return;
    }
    let kind = track_kind(project, path);
    if track.is_whole() && (kind != AudioKind::Transcode || dvd_mp2(path, project).is_some()) {
        return;
    }
    // (The Dolby Digital of a program or transport stream as it is, and the one a DVD's video is taken out with, are
    // counted with what is taken out of the video: [`super::taken_out_bytes`].)
    if track.is_whole() && super::container_ac3(project, path).is_some() {
        return;
    }
    one_clip(project, track, (path, kind), made);
}

/// What [`crate::dts_track::taken_out`] takes out of `track` (`named` so, at `rate` bits a second) into the cache: up to the
/// end of its last clip, the silence in front of each of them too.
fn taken_out(
    project: &Project,
    track: &AudioTrack,
    (named, rate): (crate::dts_track::Named, u32),
    made: &mut Made<'_>,
) {
    let Some(files) = crate::dts_track::files(project, track) else {
        return;
    };
    let Ok((_, [out, marker])) =
        crate::dts_track::taken_out_names(project, track, &files, made.cache_dir, named)
    else {
        return;
    };
    if crate::dts_track::taken_out_delay([&out, &marker]).is_some() {
        return;
    }
    // (A frame of the disc's standard, as the clips' times are told there.)
    let frame = match project.settings.standard {
        VideoStandard::Ntsc => 1001.0 / 30_000.0,
        VideoStandard::Pal => 1.0 / 25.0,
    };
    let end = track
        .clips()
        .iter()
        .zip(&files)
        .filter_map(|((_, clip), path)| {
            // A DTS file's length is not read (DiscCraft decodes no DTS): its frames at their rate.
            let by_size = || {
                let bytes = fs::metadata(path).ok()?.len();
                // `as`: a file's bytes are far inside the range.
                (rate > 0).then(|| bytes as f64 * 8.0 / f64::from(rate))
            };
            let whole = clip_sound_seconds(project, clip.asset).or_else(by_size)?;
            let from = f64::from(clip.trim_start) * frame;
            let to = clip
                .trim_end
                .map_or(whole, |end| (f64::from(end) * frame).min(whole));
            Some(f64::from(clip.start) * frame + (to - from).max(0.0))
        })
        .fold(0.0_f64, f64::max);
    let _ = made.files.entry(out).or_insert(at_rate(end, rate));
}

/// What the build makes in the cache of the one clip of `track`, of the file `path` (`kind`), moved along its track or
/// trimmed, or converted ([`super::prepare_audio_tracks`]).
fn one_clip(
    project: &Project,
    track: &AudioTrack,
    (path, kind): (&Path, AudioKind),
    made: &mut Made<'_>,
) {
    let Ok(key) = decoded_sound_key(path) else {
        return;
    };
    let Some(whole) = clip_sound_seconds(project, track.asset) else {
        return;
    };
    let TrackPart { samples, part } = TrackPart::of(track, project.settings.standard);
    // `as`: samples of a delay are far inside the range.
    let delay = samples as f64 / 48_000.0;
    let played = (part.1.map_or(whole, |end| end.min(whole)) - part.0).max(0.0);
    let trimmed = track.is_trimmed();
    match kind {
        // Dolby Digital stays as it is: its frames of the part, and silent frames of its own form in front.
        AudioKind::Ac3 => {
            let rate = disccraft_transcode::ac3_sound(path, 0)
                .map_or(0, |form| form.kbps.saturating_mul(1000));
            if trimmed {
                made.add(
                    &cut_ac3_name(&key, cut_ticks(part)),
                    None,
                    at_rate(played, rate),
                );
            }
            if track.start > 0 {
                // The first frame kept of a trimmed clip starts up to a frame after its in point, which adds a frame of
                // silence or not.
                let part_key = TrackPart::key(track, &key);
                let frames = delay_frames(samples);
                let names = [frames, frames.saturating_add(1)]
                    .map(|frames| delayed_ac3_name(&part_key, frames));
                let latest = if trimmed { &names[..] } else { &names[..1] };
                if !latest.iter().any(|name| made.file(name).is_file()) {
                    made.add(&names[0], None, at_rate(delay + played, rate));
                }
            }
        }
        // (DTS a disc carries is taken out above; other DTS is refused.)
        AudioKind::Dts => {}
        AudioKind::Wav | AudioKind::Transcode => {
            let channels = disccraft_transcode::converted_channels(path, 0);
            let lpcm = converted_lpcm_bitrate(channels);
            let mut key = match sound_past_pictures(project, track.asset) {
                Some(_) => format!("{key}.past"),
                None => key,
            };
            made.add(
                &format!("{key}.wav"),
                Some(&format!("{key}.ok")),
                at_rate(whole, lpcm),
            );
            if let Some(closed_up) = closed_up(project, path) {
                key = format!("{key}.beside-{}", closed_up.mark());
                made.add(&format!("{key}.wav"), None, at_rate(whole, lpcm));
            }
            let mut wav = key.clone();
            let mut seconds = whole;
            if trimmed {
                wav = cut_wav_name(&key, part);
                seconds = played;
                made.add(&format!("{wav}.wav"), None, at_rate(seconds, lpcm));
            }
            if track.start > 0 {
                wav = format!("{}.delay{samples}", TrackPart::key(track, &key));
                seconds += delay;
                made.add(&format!("{wav}.wav"), None, at_rate(seconds, lpcm));
            }
            // A WAV stays PCM; other sound is made Dolby Digital (or PCM, as its asset asks).
            if kind == AudioKind::Transcode && !wants_pcm(project, track.asset) {
                let version = ac3_soundtrack_version(chosen_ac3_kbps(project, track.asset));
                let rate = converted_ac3_rate(project, track.asset, channels);
                made.add(
                    &format!("{wav}.{version}.ac3"),
                    None,
                    at_rate(seconds, rate),
                );
            }
        }
    }
}

/// M6.1483's count of a track of several clips, of another sound stream than its file's first, or of FLAC: the Dolby
/// Digital joined by its frames, else each clip's file that is converted decoded, and what is made of them.
fn converted_clips(project: &Project, track: &AudioTrack, made: &mut Made<'_>) {
    if !track.more.is_empty() && track.stream == 0 {
        match ac3_sequence(project, track, made.cache_dir) {
            Ok(Some(joined)) if joined.out.is_file() => return,
            Ok(Some(joined)) => {
                let _ = made
                    .files
                    .entry(joined.out.clone())
                    .or_insert(joined.bytes());
                return;
            }
            Ok(None) => {}
            Err(_) => return,
        }
    }
    // The clips' files that are decoded, when that is not in the cache yet, and as long as they play.
    let seconds: f64 = track
        .clips()
        .iter()
        .filter(|(_, clip)| {
            asset_path(project, clip.asset).is_ok_and(|path| {
                audio_status(project, &path, Some(made.cache_dir)) == TranscodeStatus::Untranscoded
            })
        })
        .filter_map(|(_, clip)| clip_sound_seconds(project, clip.asset))
        .sum();
    let channels = track_converted_channels(project, track);
    let decoded = converted_lpcm_bitrate(channels);
    let rate = if wants_pcm(project, track.asset) {
        decoded
    } else {
        converted_ac3_rate(project, track.asset, channels)
    };
    made.add_unnamed(
        &format!("{track:?}"),
        at_rate(seconds, decoded.saturating_add(rate)),
    );
}

/// M6.1530: what a build of `project` (a DVD, or an SD Blu-ray's titles of MPEG-2) converts into `cache_dir` of the videos
/// that are not on the disc as they are and not in the cache yet, bytes, about: the whole of each file at the rate it is
/// converted at (a timeline that plays a part of it has all of it converted, and cuts the part out of that), once however
/// many timelines play it. The titles a Blu-ray encodes itself are counted by the room a build needs, each title's.
#[must_use]
pub fn converted_video_bytes(project: &Project, cache_dir: &Path) -> u64 {
    let _look = OneLook::new();
    let Ok(budget) = budget(project) else {
        return 0;
    };
    let probe = held_probe(project, &budget_probe);
    let mut made = Made::new(cache_dir);
    for timeline in project.timelines.values() {
        if crate::encodes_title(project, timeline) {
            continue;
        }
        let own = timeline_budget(project, timeline, &budget);
        for video in timeline.videos() {
            let found = project.assets.get(&video);
            let Some(asset) = found.filter(|asset| asset.kind == AssetKind::Video) else {
                continue;
            };
            let media = asset.media_file();
            let path: &Path = &media;
            let status = video_status(project, path, Some(cache_dir), Some(&budget));
            if status != TranscodeStatus::Untranscoded {
                continue;
            }
            let Ok(seconds) = probe(path) else {
                continue;
            };
            let fixed = super::fixed_video_bitrate(project, video);
            let rate = fixed.map_or(own.video_bitrate, |fixed| fixed.min(budget.max_average));
            let _ = made
                .files
                .entry(path.to_path_buf())
                .or_insert(at_rate(seconds, rate));
        }
    }
    made.total()
}

/// M6.1530: what a DVD's build of `project` (as the build is given it) joins into `cache_dir` of the videos of its titles,
/// bytes, about: a timeline of several clips, trimmed ones, gaps between them or black after them (its sound or its
/// subtitles going on past its video), or parental chapters is made one video file there, about as large as the title's
/// video ([`clip_sizes`]). Not what the build made last for the title as it is now ([`note_title_videos`]).
#[must_use]
pub fn joined_video_bytes(project: &Project, cache_dir: &Path) -> u64 {
    if project.settings.kind != DiscKind::Dvd {
        return 0;
    }
    let _look = OneLook::new();
    let Ok(budget) = budget(project) else {
        return 0;
    };
    let mut total = 0_u64;
    // (Two timelines that play the same are joined into one file: their notes are one.)
    let mut counted = std::collections::BTreeSet::new();
    for timeline in project.timelines.values() {
        let extended = crate::parental::with_alternatives(project, timeline);
        let played = extended.as_ref().unwrap_or(timeline);
        let joined = is_joined(played) || black_after_video(project, timeline).is_some();
        let note = title_note(project, timeline, (cache_dir, &budget));
        let noted = note.as_deref().is_some_and(noted_video);
        if !joined || noted || note.is_some_and(|note| !counted.insert(note)) {
            continue;
        }
        let videos = clip_sizes(project, played, budget.video_bitrate).videos;
        let bytes = videos
            .into_iter()
            .flatten()
            .fold(0_u64, u64::saturating_add);
        total = total.saturating_add(bytes);
    }
    total
}

/// The file in `cache_dir` that tells which video the last build made for the title of `timeline` of `project` (as the
/// build is given it), named by what that video is made of: the disc's kind and format, the timeline (but for its name),
/// the files it plays as they are now, and the rates the video is made at.
fn title_note(
    project: &Project,
    timeline: &Timeline,
    (cache_dir, budget): (&Path, &Budget),
) -> Option<PathBuf> {
    let settings = &project.settings;
    let mut seed = fnv1a64(b"title video note", FNV_OFFSET);
    seed = fnv1a64(CACHE_VERSION.as_bytes(), seed);
    let format = format!(
        "{:?} {:?} {} {:?}",
        settings.kind, settings.standard, settings.widescreen, settings.capacity
    );
    seed = fnv1a64(format.as_bytes(), seed);
    let mut played = timeline.clone();
    played.id = TimelineId(0);
    played.name.clear();
    // (The build gives a track that plays nothing, and a timeline with nothing on it, a moment of silence of its own.)
    let silent = |track: &AudioTrack| super::silent_tracks::is_silent(project, track);
    for track in played.audio.iter_mut().filter(|track| silent(track)) {
        *track = AudioTrack::empty();
    }
    while played.audio.last().is_some_and(AudioTrack::is_empty) {
        let _ = played.audio.pop();
    }
    seed = fnv1a64(format!("{played:?}").as_bytes(), seed);
    let audio = timeline
        .audio
        .iter()
        .filter(|track| !silent(track))
        .flat_map(|track| track.clips())
        .map(|(_, clip)| clip.asset);
    let assets: std::collections::BTreeSet<AssetId> =
        timeline.videos().into_iter().chain(audio).collect();
    let mut converted = false;
    for id in assets {
        let asset = project.assets.get(&id)?;
        seed = fnv1a64(format!("{asset:?}").as_bytes(), seed);
        let media = asset.media_file();
        let metadata = fs::metadata(&media).ok()?;
        let (secs, nanos) = modified_time(&metadata).ok()?;
        let file = format!(
            "{} {} {secs} {nanos}",
            absolute_path_string(&media),
            metadata.len()
        );
        seed = fnv1a64(file.as_bytes(), seed);
        converted |= asset.kind == AssetKind::Video && !super::passes_through(project, &media);
    }
    // The rate a converted clip is made at is the whole disc's; the video used as it is takes only its timeline's peak.
    let own = timeline_budget(project, timeline, budget);
    let rates = if converted {
        format!("{own:?}")
    } else {
        format!("{} {}", own.max_bitrate, own.mended)
    };
    seed = fnv1a64(rates.as_bytes(), seed);
    Some(crate::cache::file(
        cache_dir,
        &format!("{seed:016x}.title-note"),
    ))
}

/// Whether the video that `note` ([`title_note`]) names is there beside it.
fn noted_video(note: &Path) -> bool {
    let name = fs::read_to_string(note).unwrap_or_default();
    let name = name.trim();
    !name.is_empty() && note.with_file_name(name).is_file()
}

/// The notes of the timelines of `project` (as the build is given it) that a build into `cache_dir` makes ([`title_note`]),
/// worked out before it changes the project for itself.
pub(crate) fn title_notes(project: &Project, cache_dir: &Path) -> Vec<(u64, PathBuf)> {
    if project.settings.kind != DiscKind::Dvd {
        return Vec::new();
    }
    let _look = OneLook::new();
    let Ok(budget) = budget(project) else {
        return Vec::new();
    };
    let notes = project.timelines.values().filter_map(|timeline| {
        Some((
            timeline.id.0,
            title_note(project, timeline, (cache_dir, &budget))?,
        ))
    });
    notes.collect()
}

/// Writes each of `notes` whose title's video `video` (by its timeline's id) gives in `cache_dir`: the file's name. A note
/// that cannot be written is left out (the room asked for then counts the video again).
pub(crate) fn note_title_videos(
    notes: &[(u64, PathBuf)],
    video: impl Fn(u64) -> Option<PathBuf>,
    cache_dir: &Path,
) {
    for (timeline, note) in notes {
        let Some(path) = video(*timeline) else {
            continue;
        };
        let name = path.strip_prefix(cache_dir).ok().and_then(Path::to_str);
        // (Written only when it says another, so that a build that changes nothing leaves the cache as it was.)
        let said = fs::read_to_string(note).ok();
        let name =
            name.filter(|name| !name.contains(['/', '\\']) && said.as_deref() != Some(*name));
        if let Some(name) = name {
            let _ = fs::write(note, name);
        }
    }
}

/// M6.1530: what the moving menus of `project` that are not `rendered` yet take in the cache, bytes, about: one play of
/// each (the disc has a short loop several times), at the rate the disc's estimate counts.
#[must_use]
pub fn motion_menus_made_bytes(project: &Project, rendered: &dyn Fn(MenuId) -> bool) -> u64 {
    super::extras::motion_menus_bytes(project, &budget_probe, &|menu| !rendered(menu))
}
