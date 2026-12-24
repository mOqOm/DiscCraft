//! M6.1357: about what each clip of a timeline takes on the disc, for the Encoded row of the clip's sheet in Properties
//! (Encore CS6's Video Clip, Still Clip and Audio Clip sheets, docs/encore-behavior.md 9.94).
//!
//! A video clip that goes on the disc as it is takes its part of its file's video; one that is converted, its length
//! at the rate it is converted at (its own, its timeline's first clip's, else the disc's estimate). A still clip is made
//! a video of its picture, so it takes its length at the rate that video is made at (Encore's is the same however long
//! it is: it makes a still a picture that is shown again). An audio clip takes its length at the rate its track goes on
//! the disc at.

use disccraft_project::{AssetId, AudioTrack, ClipTrim, Project, Timeline};
use disccraft_transcode::probe_seconds;

use super::{
    asset_path, clip_file_seconds, container, file_size, fixed_video_bitrate, frame_ticks,
    is_still, passes_through, still_frames, track_sound, trimmed_seconds,
};

/// What the clips of a timeline take on the disc, in bytes; `None` for one whose file cannot be read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClipSizes {
    /// The video clips, in their order on the track.
    pub videos: Vec<Option<u64>>,
    /// Each audio track's clips, by their numbers on it ([`AudioTrack::clip`]; none on an empty track).
    pub sounds: Vec<Vec<Option<u64>>>,
}

/// About what each clip of `timeline` takes on the disc, a converted video at `video_bitrate` bits a second unless it
/// has a rate of its own (the disc's estimate, [`crate::Estimate::video_bitrate`]).
#[must_use]
pub fn clip_sizes(project: &Project, timeline: &Timeline, video_bitrate: u32) -> ClipSizes {
    let _same = crate::ProjectLook::new(project);
    let videos = timeline
        .videos()
        .into_iter()
        .enumerate()
        .map(|(index, video)| video_size(project, timeline, (index, video), video_bitrate))
        .collect();
    let sounds = timeline
        .audio
        .iter()
        .map(|track| track_sizes(project, track))
        .collect();
    ClipSizes { videos, sounds }
}

/// Bytes of `seconds` at `rate` bits a second.
fn at_rate(seconds: f64, rate: u32) -> Option<u64> {
    let bytes = (seconds * f64::from(rate) / 8.0).round();
    // `as` saturates; a clip's bytes are far inside the range.
    (bytes.is_finite() && bytes >= 0.0).then_some(bytes as u64)
}

/// Video clip `index` (of the file `video`) of `timeline`.
fn video_size(
    project: &Project,
    timeline: &Timeline,
    (index, video): (usize, AssetId),
    video_bitrate: u32,
) -> Option<u64> {
    let standard = project.settings.standard;
    let trim = timeline.video_trim(index);
    let rate = fixed_video_bitrate(project, video)
        .or_else(|| fixed_video_bitrate(project, timeline.video))
        .unwrap_or(video_bitrate);
    if is_still(project, video) {
        let frame = frame_ticks(standard) as f64 / 254_016_000_000.0;
        let rate = super::still_clips::still_rate(crate::encodes_title(project, timeline));
        return at_rate(f64::from(still_frames(trim)) * frame, rate);
    }
    let path = asset_path(project, video).ok()?;
    // (M6.1393: a movie whose last picture is held, as long as it is shown.)
    let file = super::held_at(project, &path)
        .map_or_else(|| probe_seconds(&path).ok(), Some)
        .filter(|seconds| seconds.is_finite() && *seconds > 0.0)?;
    let seconds = trimmed_seconds(file, trim, standard);
    if !passes_through(project, &path) {
        return at_rate(seconds, rate);
    }
    // A container's video is its MPEG-2 alone.
    let bytes = match container(&path, standard)
        .and_then(|found| found.video.as_ref().map(|plan| plan.bytes))
    {
        Some(bytes) => bytes,
        None => file_size(&path).ok()?,
    };
    // `as` saturates; the part of a file.
    Some((bytes as f64 * (seconds / file).clamp(0.0, 1.0)).round() as u64)
}

/// The clips of audio `track`, by their numbers.
fn track_sizes(project: &Project, track: &AudioTrack) -> Vec<Option<u64>> {
    if track.is_empty() {
        return Vec::new();
    }
    let standard = project.settings.standard;
    // The rate the track plays at (a track of several clips goes on the disc as one stream).
    let rate = track_sound(project, track, f64::INFINITY)
        .ok()
        .map(|sound| sound.playing);
    (0..=track.more.len())
        .map(|number| {
            let clip = track.clip(number)?;
            let file = clip_file_seconds(project, &clip)?;
            let trim = ClipTrim {
                start: clip.trim_start,
                end: clip.trim_end,
            };
            at_rate(trimmed_seconds(file, trim, standard), rate?)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use disccraft_project::DiscKind;
    use std::path::{Path, PathBuf};

    /// Two seconds of 48 kHz 16-bit stereo silence.
    fn wav(dir: &Path) -> PathBuf {
        let bytes = 48_000_u32 * 4 * 2;
        let mut out = [b"RIFF", &[0xFF; 4][..], b"WAVEfmt ", &[16, 0, 0, 0, 1, 0]].concat();
        out.extend(2_u16.to_le_bytes());
        out.extend(48_000_u32.to_le_bytes());
        out.extend((48_000_u32 * 4).to_le_bytes());
        out.extend([4_u16, 16].map(u16::to_le_bytes).as_flattened());
        out.extend([b"data", &bytes.to_le_bytes()[..]].concat());
        out.resize(out.len() + bytes as usize, 0);
        let path = dir.join("two.wav");
        std::fs::write(&path, out).unwrap();
        path
    }

    /// A grey picture.
    fn picture(dir: &Path) -> PathBuf {
        let path = dir.join("still.png");
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, 64, 48);
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&[128; 64 * 48 * 3]).unwrap();
        }
        std::fs::write(&path, bytes).unwrap();
        path
    }

    /// A still clip takes its length at the rate its video is made at, an audio clip its length at its track's rate, an
    /// empty track none, and a clip whose file cannot be read is not known.
    #[test]
    fn each_clip_takes_its_length_at_its_rate() {
        let dir = disccraft_test_support::TempDir::new("clip-sizes").unwrap();
        let mut project = Project::default();
        project.settings.kind = DiscKind::Dvd;
        let still = project.add_asset(&picture(&dir)).unwrap();
        let sound = project.add_asset(&wav(&dir)).unwrap();
        let gone = project.add_asset(&dir.join("gone.mpg")).unwrap();
        let id = project.add_timeline(still, None).unwrap();
        let timeline = project.timelines.get_mut(&id).unwrap();
        timeline.video_trims = vec![ClipTrim {
            start: 0,
            end: Some(60),
        }];
        timeline.more_video.push(gone);
        timeline.audio.push(AudioTrack::of(sound));
        timeline.audio.push(AudioTrack::empty());
        let timeline = project.timeline(id).unwrap().clone();

        let sizes = clip_sizes(&project, &timeline, 5_000_000);
        // 60 frames of NTSC at 6 Mbit/s.
        assert_eq!(sizes.videos, [Some(1_501_500), None]);
        let played = track_sound(&project, &AudioTrack::of(sound), f64::INFINITY)
            .unwrap()
            .playing;
        assert_eq!(
            sizes.sounds,
            [vec![Some(u64::from(played) / 4)], Vec::new()]
        );
    }
}
