//! M6.1357: audio tracks whose clips were all taken off (Encore CS6 keeps such a track, and so does DiscCraft since then:
//! `AudioTrack::is_empty`). A build gives each one a moment of silence, so that the track is still a sound stream of the
//! title, in its place among the others (a button's or an end action's audio stream numbers stay right) and with its
//! language, and plays nothing. M6.1358: as Encore CS6's DVD has it (docs/encore-behavior.md 9.97), the silence is 1.28
//! seconds (40 frames) of stereo Dolby Digital at 128 kbit/s from the start of the title, made once in the build's cache:
//! it goes on the disc as it is (a DVD's and a Blu-ray Disc's). And a timeline with nothing on it (no video and no sound:
//! Encore CS6 builds it) plays that silence on each of its tracks, on one when it has none (Encore's timeline has its
//! Audio 1): it is then a timeline of sound, a title of black as long as the silence (1;08 of NTSC) as Encore's.

use std::borrow::Cow;
use std::io::Write;
use std::path::{Path, PathBuf};

use disccraft_project::{AudioTrack, Project};

use crate::DvdError;

/// The silence's file in the cache.
const NAME: &str = "silence-40-frames-128k.ac3";

/// Sample frames a second.
const RATE: u32 = 48_000;

/// The silence's sample frames: 40 frames of Dolby Digital (Encore's, 1.28 seconds).
const SAMPLES: u32 = 40 * 1_536;

/// Its rate, kbit/s (Encore's).
const KBPS: u32 = 128;

/// How long the silence plays, in seconds: 1.28, and so the title of a timeline with nothing on it (the Project Preview
/// plays it as long).
pub const SILENCE_SECONDS: f64 = SAMPLES as f64 / RATE as f64;

/// `project` with each of its empty audio tracks playing the silence made in `cache_dir`, and a timeline with nothing on it
/// and no audio track given one that does; the project itself when it has none of them.
///
/// # Errors
///
/// When the silence cannot be written to the cache.
pub fn with_silent_tracks<'a>(
    project: &'a Project,
    cache_dir: &Path,
) -> Result<Cow<'a, Project>, DvdError> {
    let empty = |project: &Project| {
        project.timelines.values().any(|timeline| {
            timeline.audio.iter().any(AudioTrack::is_empty)
                || (timeline.plays_nothing() && timeline.audio.is_empty())
        })
    };
    if !empty(project) {
        return Ok(Cow::Borrowed(project));
    }
    let path = silence(cache_dir)?;
    let mut out = project.clone();
    let silence = out
        .add_asset(&path)
        .map_err(|error| DvdError::Invalid(error.to_string()))?;
    for timeline in out.timelines.values_mut() {
        if timeline.plays_nothing() && timeline.audio.is_empty() {
            timeline.audio.push(AudioTrack::empty());
        }
        for track in timeline.audio.iter_mut().filter(|track| track.is_empty()) {
            *track = AudioTrack {
                language: std::mem::take(&mut track.language),
                ..AudioTrack::of(silence)
            };
        }
    }
    Ok(Cow::Owned(out))
}

/// The stereo Dolby Digital silence in `cache_dir`, made when it is not there (from a WAV of 16-bit 48 kHz silence beside
/// it).
fn silence(cache_dir: &Path) -> Result<PathBuf, DvdError> {
    let path = crate::cache::file(cache_dir, NAME);
    if path.is_file() {
        return Ok(path);
    }
    std::fs::create_dir_all(cache_dir).map_err(|error| crate::io_error(cache_dir, error))?;
    let bytes = SAMPLES * 4;
    let mut wav = Vec::with_capacity(44 + bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16_u32.to_le_bytes());
    // PCM, two channels.
    wav.extend_from_slice(&1_u16.to_le_bytes());
    wav.extend_from_slice(&2_u16.to_le_bytes());
    wav.extend_from_slice(&RATE.to_le_bytes());
    wav.extend_from_slice(&(RATE * 4).to_le_bytes());
    wav.extend_from_slice(&4_u16.to_le_bytes());
    wav.extend_from_slice(&16_u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&bytes.to_le_bytes());
    wav.resize(44 + bytes as usize, 0);
    let tag = super::part_tag();
    let source = crate::cache::file(cache_dir, &format!("{NAME}.{tag}.wav.part"));
    let part = crate::cache::file(cache_dir, &format!("{NAME}.{tag}.part"));
    let written = std::fs::File::create(&source)
        .and_then(|mut file| file.write_all(&wav))
        .map_err(|error| crate::io_error(&source, error))
        .and_then(|()| {
            disccraft_ac3enc::encode_wav_at(&source, &part, Some(KBPS))
                .map(|_| ())
                .map_err(|error| DvdError::Unsupported(format!("silence: {error}")))
        });
    let _ = std::fs::remove_file(&source);
    if let Err(error) = written {
        let _ = std::fs::remove_file(&part);
        return Err(error);
    }
    disccraft_project::finish_cached(&part, &path)
        .map_err(|error| crate::io_error(&path, error))?;
    Ok(path)
}

/// M6.1530: whether `track` of `project` plays nothing, or the silence [`with_silent_tracks`] gives such a track (which is
/// not in the project the build is given).
pub(super) fn is_silent(project: &Project, track: &AudioTrack) -> bool {
    let silence = || {
        let found = project.assets.get(&track.asset);
        found
            .is_some_and(|asset| asset.media_file().file_name() == Some(std::ffi::OsStr::new(NAME)))
    };
    track.is_empty() || (track.more.is_empty() && silence())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    /// An empty track gets the silence, with its language; the others and a project without one stay. M6.1358: 40 frames
    /// at 128 kbit/s; a timeline with nothing on it and no track gets one.
    #[test]
    fn an_empty_track_plays_a_moment_of_silence() {
        let dir = disccraft_test_support::TempDir::new("silent-tracks").unwrap();
        let mut project = Project::default();
        let video = project.add_asset(&dir.join("movie.mpg")).unwrap();
        let sound = project.add_asset(&dir.join("sound.wav")).unwrap();
        let id = project.add_timeline(video, None).unwrap();
        assert!(matches!(
            with_silent_tracks(&project, &dir).unwrap(),
            Cow::Borrowed(_)
        ));
        let timeline = project.timelines.get_mut(&id).unwrap();
        timeline.audio.push(AudioTrack::of(sound));
        let mut empty = AudioTrack::empty();
        empty.language = "ja".to_owned();
        timeline.audio.push(empty);

        let built = with_silent_tracks(&project, &dir).unwrap();
        let tracks = &built.timeline(id).unwrap().audio;
        assert_eq!(tracks[0], AudioTrack::of(sound));
        assert!(tracks[1].is_whole());
        assert_eq!(tracks[1].language, "ja");
        // 40 frames of 128 kbit/s Dolby Digital: 32 ms frames of 512 bytes.
        let file = built.assets.get(&tracks[1].asset).unwrap().media_file();
        let bytes = std::fs::read(&*file).unwrap();
        assert_eq!(bytes.len(), 40 * 512);
        assert_eq!(bytes[..2], [0x0B, 0x77]);
        // Once made, the file is taken again.
        let again = with_silent_tracks(&project, &dir).unwrap();
        let path = |project: &Project, track: &AudioTrack| {
            project.assets.get(&track.asset).unwrap().path.clone()
        };
        assert_eq!(
            path(&again, &again.timeline(id).unwrap().audio[1]),
            path(&built, &tracks[1])
        );
        // A timeline with nothing on it: its track plays the silence; with no track, one is given it.
        let mut project = Project::default();
        let bare = project.add_empty_timeline(None).unwrap();
        let cleared = project.add_empty_timeline(None).unwrap();
        project
            .timelines
            .get_mut(&cleared)
            .unwrap()
            .audio
            .push(AudioTrack::empty());
        let built = with_silent_tracks(&project, &dir).unwrap();
        for id in [bare, cleared] {
            let timeline = built.timeline(id).unwrap();
            assert_eq!(timeline.audio.len(), 1);
            assert!(timeline.is_sound_only());
        }
    }
}
