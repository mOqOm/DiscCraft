//! M6.1701: a file a build wrote in its cache for a title (the video it joined of clips, the sound it made) is read
//! up to twice the disc, not the 8 GiB a file of the project's own may be. One title of a Blu-ray Disc in SD of 8 GiB or
//! more, joined of clips (most of a BD-25), stopped its build ("asset larger than 8 GiB"). Here the 8 GiB is made small
//! ([`crate::source::SMALLER_INPUTS`]), no file is large.

use std::error::Error;
use std::path::{Path, PathBuf};

use disccraft_project::{
    AudioClip, AudioTrack, BdVideo, Capacity, DiscKind, Project, VideoStandard,
};
use disccraft_test_support::TempDir;

use crate::source::SMALLER_INPUTS;

/// The most bytes of a file of the project's own, for as long as it is held: `bytes` in place of 8 GiB.
struct Smaller;

impl Smaller {
    fn to(bytes: u64) -> Self {
        SMALLER_INPUTS.with(|room| room.set(Some(bytes)));
        Self
    }
}

impl Drop for Smaller {
    fn drop(&mut self) {
        SMALLER_INPUTS.with(|room| room.set(None));
    }
}

/// Ten seconds (300 frames of 29.97) of silent 16-bit stereo at 48 kHz.
fn wav() -> Vec<u8> {
    const FRAMES: u32 = 480_480;
    let bytes = FRAMES * 4;
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&(36 + bytes).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16_u32.to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes());
    out.extend_from_slice(&2_u16.to_le_bytes());
    out.extend_from_slice(&48_000_u32.to_le_bytes());
    out.extend_from_slice(&192_000_u32.to_le_bytes());
    out.extend_from_slice(&4_u16.to_le_bytes());
    out.extend_from_slice(&16_u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&bytes.to_le_bytes());
    out.resize(out.len() + 1_921_920, 0);
    out
}

/// A Blu-ray Disc in SD (BD-25) whose one title plays `clips` one after another, with an audio track of `sounds` one
/// after another (each ten seconds) if there are any.
fn project(clips: &[&Path], sounds: &[&Path]) -> Result<Project, Box<dyn Error>> {
    let mut project = Project::default();
    project.settings.kind = DiscKind::BluRay;
    project.settings.bd_video = BdVideo::Sd;
    project.settings.capacity = Capacity::Bd25;
    project.settings.standard = VideoStandard::Ntsc;
    let (first, more) = clips.split_first().ok_or("no clips")?;
    let first = project.add_asset(first)?;
    let more = more
        .iter()
        .map(|clip| project.add_asset(clip))
        .collect::<Result<Vec<_>, _>>()?;
    let id = project.add_timeline(first, None)?;
    let mut track = None;
    for (index, sound) in sounds.iter().enumerate() {
        let asset = project.add_asset(sound)?;
        match track.as_mut() {
            None => track = Some(AudioTrack::of(asset)),
            Some(track) => track.more.push(AudioClip {
                asset,
                start: 300 * u32::try_from(index)?,
                trim_start: 0,
                trim_end: None,
                end_gap: 0,
            }),
        }
    }
    let timeline = project.timelines.get_mut(&id).ok_or("no timeline")?;
    timeline.more_video = more;
    timeline.audio.extend(track);
    Ok(project)
}

/// The largest file of the cache at `cache` that the title is read from, of `kind`, and its bytes.
fn largest_made(files: &[PathBuf], cache: &Path, kind: &str) -> Option<(PathBuf, u64)> {
    files
        .iter()
        .filter(|file| file.starts_with(cache) && file.extension().is_some_and(|its| its == kind))
        .filter_map(|file| Some((file.clone(), std::fs::metadata(file).ok()?.len())))
        .max_by_key(|(_, bytes)| *bytes)
}

/// Two clips of ten seconds of MPEG-2 video that go on the disc as they are, in `dir`, and their bytes.
fn clips(dir: &Path) -> Result<([PathBuf; 2], u64), Box<dyn Error>> {
    let stream = super::gops::tests::video(VideoStandard::Ntsc, &[15; 20], false)?;
    let clips = [dir.join("one.m2v"), dir.join("two.m2v")];
    for clip in &clips {
        std::fs::write(clip, &stream)?;
    }
    Ok((clips, u64::try_from(stream.len())?))
}

/// The video a build joined of two clips, larger than a file of the project's own may be, is read as it was made.
#[test]
fn a_video_the_build_joined_may_be_larger_than_its_clips() -> Result<(), Box<dyn Error>> {
    let dir = TempDir::new("built-room-video")?;
    let ([one, two], video) = clips(&dir)?;
    // Twice a clip, more than half again of it as the most of one.
    let room = video * 3 / 2;
    let cache = dir.join("cache");
    let titles = {
        let _smaller = Smaller::to(room);
        crate::streams::load_title_streams(&project(&[&one, &two], &[])?, &cache, &mut |_, _| {})?
    };
    let title = titles.first().ok_or("no title")?;
    assert_eq!(title.video.pictures.len(), 600);
    let (joined, bytes) = largest_made(&title.files, &cache, "m2v").ok_or("nothing joined")?;
    assert!(bytes > room, "{} of {bytes} bytes", joined.display());
    Ok(())
}

/// The sound a build joined of two WAV files, larger than a file of the project's own may be, is read as it was made.
#[test]
fn a_sound_the_build_joined_may_be_larger_than_its_clips() -> Result<(), Box<dyn Error>> {
    let dir = TempDir::new("built-room-sound")?;
    let ([one, two], video) = clips(&dir)?;
    let sound = wav();
    let (first, second) = (dir.join("first.wav"), dir.join("second.wav"));
    std::fs::write(&first, &sound)?;
    std::fs::write(&second, &sound)?;
    let room = u64::try_from(sound.len())? * 3 / 2;
    // (Only the sound is larger.)
    assert!(2 * video < room, "{video}");
    let cache = dir.join("cache");
    let titles = {
        let _smaller = Smaller::to(room);
        let project = project(&[&one, &two], &[&first, &second])?;
        crate::streams::load_title_streams(&project, &cache, &mut |_, _| {})?
    };
    let title = titles.first().ok_or("no title")?;
    assert_eq!(title.audio.len(), 1);
    let (joined, bytes) = largest_made(&title.files, &cache, "wav").ok_or("nothing joined")?;
    assert!(bytes > room, "{} of {bytes} bytes", joined.display());
    Ok(())
}

/// A file of the project's own larger than it may be is refused as before.
#[test]
fn a_file_of_the_projects_own_is_not_read_past_its_room() -> Result<(), Box<dyn Error>> {
    let dir = TempDir::new("built-room-own")?;
    let ([one, _], video) = clips(&dir)?;
    let refused = {
        let _smaller = Smaller::to(video - 1);
        crate::streams::load_title_streams(
            &project(&[&one], &[])?,
            &dir.join("cache"),
            &mut |_, _| {},
        )
    };
    let refused = refused
        .err()
        .ok_or("a file larger than it may be was read")?;
    assert!(
        refused.to_string().contains("asset larger than 8 GiB"),
        "{refused}"
    );
    Ok(())
}
