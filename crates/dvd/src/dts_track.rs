//! M6.1040: the audio tracks that go on the disc as DTS. DiscCraft has no decoder for it, so a track is either DTS all
//! along, whose core frames are taken as they are out of its clips' files (a DTS file, or the sound of an MKV, an MP4,
//! a transport or a program stream), or it is converted and has none. Moved, trimmed and joined clips are cut between
//! frames, with silent frames between them ([`disccraft_transcode::write_dts`]). Before, only a whole DTS file went on a
//! disc, and the DTS of a video was left out.

use std::collections::HashMap;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

use disccraft_project::{AudioTrack, DiscKind, Project, VideoStandard};
use disccraft_transcode::{DtsSound, SoundClip, SoundMoved, dts_sound};

use crate::DvdError;
use crate::prepare::{PreparedAudio, audio_cache_key, part_tag};

/// What an audio track is for a disc that carries DTS as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DtsTrack {
    /// It has no DTS that a disc carries.
    None,
    /// All of it is, of one form: its first clip's.
    All(DtsSound),
    /// Some of it is, or of more than one form: it can be neither converted nor joined.
    Part,
}

/// The DTS of the sound stream `stream` of the file at `path` that a disc carries as it is; of its first stream when it
/// has fewer.
#[must_use]
pub fn disc_dts(path: &Path, stream: u32) -> Option<DtsSound> {
    let sound = dts_sound(path, clip_stream(path, stream))?;
    sound.problem().is_none().then_some(sound)
}

/// The sound stream that a clip of the file at `path` plays on a track of stream `stream`: a file with fewer streams
/// plays its first.
pub(crate) fn clip_stream(path: &Path, stream: u32) -> usize {
    let stream = stream as usize;
    if stream == 0 || disccraft_transcode::audio_stream_count(path) > stream {
        stream
    } else {
        0
    }
}

/// The files of `track`'s clips, in their order.
pub(crate) fn files(project: &Project, track: &AudioTrack) -> Option<Vec<PathBuf>> {
    let clips = track.clips();
    let files = clips.iter().map(|(_, clip)| {
        let asset = project.assets.get(&clip.asset)?;
        Some(asset.media_file().into_owned())
    });
    files.collect()
}

/// M6.1571: what `of` says of each of `files` (a track's clips', in their order), asked once of each file. The sound of
/// a title of 99 clips of one file asked the system about that file some 34 times for each clip (70,836 times, a
/// quarter of what a build again of a project of 2,079 such clips, with nothing changed, asked before it wrote).
pub(crate) fn of_each_file<T: Clone>(files: &[PathBuf], mut of: impl FnMut(&Path) -> T) -> Vec<T> {
    let mut known: HashMap<&Path, T> = HashMap::new();
    files
        .iter()
        .map(|path| known.entry(path).or_insert_with(|| of(path)).clone())
        .collect()
}

/// [`of_each_file`] of what may fail: the first failure, of the first clip whose file it is.
pub(crate) fn of_each_file_or<T: Clone, E>(
    files: &[PathBuf],
    mut of: impl FnMut(&Path) -> Result<T, E>,
) -> Result<Vec<T>, E> {
    let mut known: HashMap<&Path, T> = HashMap::new();
    let mut each = Vec::with_capacity(files.len());
    for path in files {
        let value = match known.get(path.as_path()) {
            Some(value) => value.clone(),
            None => {
                let value = of(path)?;
                let _ = known.insert(path, value.clone());
                value
            }
        };
        each.push(value);
    }
    Ok(each)
}

/// Whether `track` goes on a disc as DTS.
#[must_use]
pub fn of_track(project: &Project, track: &AudioTrack) -> DtsTrack {
    let sounds = files(project, track).unwrap_or_default();
    let sounds: Vec<Option<DtsSound>> = of_each_file(&sounds, |path| disc_dts(path, track.stream));
    let Some(first) = sounds.iter().copied().flatten().next() else {
        return DtsTrack::None;
    };
    let alike = |sound: &Option<DtsSound>| sound.is_some_and(|sound| sound.form == first.form);
    if sounds.iter().all(alike) {
        DtsTrack::All(first)
    } else {
        DtsTrack::Part
    }
}

/// The bits a second that DTS like `sound` takes on a disc of `kind` (a DVD's pack holds one frame).
pub(crate) fn bit_rate(sound: DtsSound, kind: DiscKind) -> u32 {
    match kind {
        DiscKind::Dvd => disccraft_psmux::mux::packed_dts_rate(sound.bit_rate(), sound.frame()),
        DiscKind::BluRay => sound.bit_rate(),
    }
}

/// `track`, all of which is DTS, for the multiplexer: a DTS file that is core frames and nothing else as it is, anything
/// else taken out into `cache_dir`, named by its clips.
///
/// # Errors
///
/// [`DvdError::Unsupported`] when the frames cannot be taken out, and I/O errors.
pub(crate) fn prepared(
    project: &Project,
    track: &AudioTrack,
    cache_dir: &Path,
) -> Result<PreparedAudio, DvdError> {
    let missing = || DvdError::Invalid("referenced asset does not exist".to_string());
    let files = files(project, track).ok_or_else(missing)?;
    if track.is_whole()
        && let [path] = files.as_slice()
        && disccraft_transcode::is_plain_dts(path)
    {
        return Ok(PreparedAudio::Dts(path.clone()));
    }
    let write = |clips: &[SoundClip<'_>], out: &Path| {
        disccraft_transcode::write_dts(clips, out)
            .map_err(|err| DvdError::Unsupported(format!("DTS sound: {err}")))
    };
    let (path, delay) = taken_out(project, track, &files, cache_dir, (DTS, &write))?;
    Ok(PreparedAudio::DelayedDts { path, delay })
}

/// How the sound that is taken out of its files is named in the cache: what its name is made of besides its clips, what it
/// starts with, and its extension.
pub(crate) type Named = (&'static str, &'static str, &'static str);

/// The DTS.
pub(crate) const DTS: Named = ("dts 3", "dtsseq", "dts");

/// Writes parts of sound ([`taken_out`]) to a file, and tells how long after the start the first frame is heard (90 kHz).
pub(crate) type WriteClips<'a> = &'a dyn Fn(&[SoundClip<'_>], &Path) -> Result<i64, DvdError>;

/// A frame of the disc of `project` in ticks of 90 kHz.
fn frame_ticks(project: &Project) -> i64 {
    match project.settings.standard {
        VideoStandard::Ntsc => 3003,
        VideoStandard::Pal => 3600,
    }
}

/// The name that [`taken_out`] gives what it takes out of `track`, whose clips are of `files`, and its files in `cache_dir`:
/// the frames, and the one that tells how long after the title's start the first is heard (90 kHz). M6.1530: also asked for
/// the room a build needs.
///
/// # Errors
///
/// When a file cannot be read.
pub(crate) fn taken_out_names(
    project: &Project,
    track: &AudioTrack,
    files: &[PathBuf],
    cache_dir: &Path,
    (mark, name, extension): Named,
) -> Result<(String, [PathBuf; 2]), DvdError> {
    let time = |frames: u32| i64::from(frames) * frame_ticks(project);
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    mark.hash(&mut hasher);
    // (M6.1571: each file asked once.)
    let closed_up = of_each_file(files, |path| crate::prepare::closed_up(project, path));
    for closed_up in closed_up.iter().flatten() {
        closed_up.mark().hash(&mut hasher);
    }
    let keys = of_each_file_or(files, |path| {
        Ok::<_, DvdError>((audio_cache_key(path)?, clip_stream(path, track.stream)))
    })?;
    for ((_, clip), (key, stream)) in track.clips().iter().zip(keys) {
        let at = (
            time(clip.start),
            time(clip.trim_start),
            clip.trim_end.map(time),
        );
        (key, stream, at.0, at.1, at.2).hash(&mut hasher);
    }
    let key = format!("{name}{:016x}", hasher.finish());
    let out = crate::cache::file(cache_dir, &format!("{key}.{extension}"));
    let marker = crate::cache::file(cache_dir, &format!("{key}.ok"));
    Ok((key, [out, marker]))
}

/// How long after the title's start the first frame of what [`taken_out`] took out into `out` is heard (90 kHz), as its
/// `marker` tells: `None` when it is not there.
pub(crate) fn taken_out_delay([out, marker]: [&Path; 2]) -> Option<i64> {
    let known = fs::read_to_string(marker).ok();
    let known = known.and_then(|delay| delay.trim().parse::<i64>().ok());
    known.filter(|_| out.is_file())
}

/// The frames of `track`, whose clips are of `files`, written by `write` into a file of `cache_dir` that its clips name (once:
/// a finished one is reused), and how long after the title's start the first is heard (27 MHz).
///
/// # Errors
///
/// What `write` says, and I/O errors.
pub(crate) fn taken_out(
    project: &Project,
    track: &AudioTrack,
    files: &[PathBuf],
    cache_dir: &Path,
    (named, write): (Named, WriteClips<'_>),
) -> Result<(PathBuf, i64), DvdError> {
    let time = |frames: u32| i64::from(frames) * frame_ticks(project);
    // M6.1070: beside pictures that close up on the disc, it is moved with them. (M6.1571: each file asked once.)
    let moved: Vec<_> = of_each_file(files, |path| crate::prepare::closed_up(project, path))
        .into_iter()
        .map(|closed_up| closed_up.map(|closed_up| move |time| closed_up.since_the_start(time)))
        .collect();
    let streams = of_each_file(files, |path| clip_stream(path, track.stream));
    let mut clips = Vec::with_capacity(files.len());
    let each = track
        .clips()
        .into_iter()
        .zip(files)
        .zip(&moved)
        .zip(streams);
    for ((((_, clip), path), moved), stream) in each {
        clips.push(SoundClip {
            path,
            stream,
            at: time(clip.start),
            from: time(clip.trim_start),
            to: clip.trim_end.map(time),
            moved: moved.as_ref().map(|moved| moved as SoundMoved<'_>),
        });
    }
    let (key, [out, marker]) = taken_out_names(project, track, files, cache_dir, named)?;
    let extension = named.2;
    // M6.1188: made once, however many titles want it at the same time.
    let lock = crate::cache::making(&out);
    let _alone = crate::cache::alone(&lock);
    let delay = match taken_out_delay([&out, &marker]) {
        Some(delay) => delay,
        None => {
            fs::create_dir_all(cache_dir).map_err(|err| crate::io_error(cache_dir, err))?;
            let part = format!("{key}.{}.{extension}.part", part_tag());
            let part = crate::cache::file(cache_dir, &part);
            let delay = write(&clips, &part).inspect_err(|_| {
                fs::remove_file(&part).unwrap_or(());
            })?;
            disccraft_project::finish_file(&part, &out)
                .map_err(|err| crate::io_error(&out, err))?;
            fs::write(&marker, delay.to_string()).map_err(|err| crate::io_error(&marker, err))?;
            delay
        }
    };
    Ok((out, delay.saturating_mul(300)))
}
